//! Base64 + Protobuf encoder/decoder and human-readable summary for Diablo 4 Loot Filters.

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use prost::Message;

use crate::data::resolve_sno_name;
use crate::proto::{
    argb_to_rgb, property_mask, rarity_mask, Condition, ConditionType, Filter, Rule, Visibility,
};

/// Maximum number of rules supported in Diablo 4's in-game Loot Filter UI.
pub const MAX_IN_GAME_RULES: usize = 25;

/// Decode a Diablo 4 in-game loot filter share code (Base64-encoded Protobuf).
pub fn decode_filter_code(input: &str) -> Result<Filter, String> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return Err("Mã loot filter đang trống.".to_string());
    }

    let bytes = STANDARD
        .decode(&cleaned)
        .or_else(|_| STANDARD_NO_PAD.decode(&cleaned))
        .or_else(|_| URL_SAFE.decode(&cleaned))
        .or_else(|_| URL_SAFE_NO_PAD.decode(&cleaned))
        .map_err(|e| format!("Lỗi giải mã Base64: {e}"))?;

    let mut filter =
        Filter::decode(bytes.as_slice()).map_err(|e| format!("Lỗi giải mã Protobuf: {e}"))?;

    if filter.unknown1 == 0 {
        filter.unknown1 = filter.rules.len() as i32;
    }
    if filter.unknown2 == 0 {
        filter.unknown2 = 1;
    }

    Ok(filter)
}

/// Write a protobuf base-128 varint.
fn write_varint(buf: &mut Vec<u8>, mut value: u64) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn write_varint_field(buf: &mut Vec<u8>, field: u32, value: u64) {
    write_varint(buf, ((field as u64) << 3) | 0);
    write_varint(buf, value);
}

fn write_fixed32_field(buf: &mut Vec<u8>, field: u32, value: u32) {
    write_varint(buf, ((field as u64) << 3) | 5);
    buf.extend_from_slice(&value.to_le_bytes());
}

fn write_len_field(buf: &mut Vec<u8>, field: u32, data: &[u8]) {
    write_varint(buf, ((field as u64) << 3) | 2);
    write_varint(buf, data.len() as u64);
    buf.extend_from_slice(data);
}

fn encode_condition_bytes(cond: &Condition) -> Vec<u8> {
    let mut buf = Vec::new();

    // Always emit ConditionType (tag 1), even when 0 (ItemPowerRange).
    write_varint_field(&mut buf, 1, cond.r#type.max(0) as u64);

    // Emit params1 as UNPACKED fixed32 (tag 2, wire type 5 => 0x15), as required by D4.
    for &id in &cond.params1 {
        write_fixed32_field(&mut buf, 2, id);
    }

    // Emit params2 pairs (tag 3).
    for pair in &cond.params2 {
        let mut inner = Vec::with_capacity(10);
        write_fixed32_field(&mut inner, 1, pair.value1);
        write_fixed32_field(&mut inner, 2, pair.value2);
        write_len_field(&mut buf, 3, &inner);
    }

    match ConditionType::try_from(cond.r#type) {
        Ok(ConditionType::ItemPowerRange) => {
            write_varint_field(&mut buf, 4, cond.value1.unwrap_or(0).max(0) as u64);
            if let Some(max_p) = cond.value2 {
                if max_p > 0 {
                    write_varint_field(&mut buf, 5, max_p as u64);
                }
            }
        }
        Ok(ConditionType::CodexUpgradeCheck) => {
            write_varint_field(&mut buf, 6, cond.value3.unwrap_or(1).max(0) as u64);
        }
        Ok(ConditionType::GreaterAffixCheck) => {
            write_varint_field(&mut buf, 4, cond.value1.unwrap_or(1).max(0) as u64);
            write_varint_field(&mut buf, 6, cond.value3.unwrap_or(1).max(0) as u64);
        }
        _ => {
            if let Some(v1) = cond.value1 {
                write_varint_field(&mut buf, 4, v1.max(0) as u64);
            }
            if let Some(v2) = cond.value2 {
                if v2 != 0 {
                    write_varint_field(&mut buf, 5, v2.max(0) as u64);
                }
            }
            if let Some(v3) = cond.value3 {
                write_varint_field(&mut buf, 6, v3.max(0) as u64);
            }
        }
    }

    buf
}

fn encode_rule_bytes(rule: &Rule) -> Vec<u8> {
    let mut buf = Vec::new();
    write_len_field(&mut buf, 1, rule.name.as_bytes());

    // Always emit visibility (tag 2), even when 0 (SHOW).
    write_varint_field(&mut buf, 2, rule.visibility.max(0) as u64);

    if rule.visibility == Visibility::Recolor as i32 {
        if let Some(color) = rule.color {
            if color != 0 {
                write_fixed32_field(&mut buf, 3, color);
            }
        }
    }

    for cond in &rule.conditions {
        let cbytes = encode_condition_bytes(cond);
        write_len_field(&mut buf, 4, &cbytes);
    }

    // Always emit enabled (tag 5), even when false (0).
    write_varint_field(&mut buf, 5, if rule.enabled { 1 } else { 0 });
    buf
}

/// Encode a `Filter` into a Diablo 4 in-game loot filter share code (Standard Base64).
///
/// Uses an explicit wire encoder matching Diablo 4's hand-rolled protobuf parser:
/// - Explicit zero/false fields (`SHOW=0`, `ItemPowerRange=0`, `enabled=false`)
/// - Unpacked `fixed32` tags (`0x15`) for SNO ID lists
/// - Field 3 = `rules.len()`, Field 4 = `1` (format version)
pub fn encode_filter_code(filter: &Filter) -> String {
    let mut buf = Vec::new();

    for rule in &filter.rules {
        let rbytes = encode_rule_bytes(rule);
        write_len_field(&mut buf, 1, &rbytes);
    }

    let name = if filter.name.trim().is_empty() {
        "My Filter"
    } else {
        filter.name.trim()
    };
    write_len_field(&mut buf, 2, name.as_bytes());
    write_varint_field(&mut buf, 3, filter.rules.len() as u64);
    write_varint_field(&mut buf, 4, 1);

    STANDARD.encode(buf)
}

/// Produce a readable summary of a single `Condition` for display in rule cards or decoder view.
pub fn summarize_condition(cond: &Condition) -> String {
    match ConditionType::try_from(cond.r#type) {
        Ok(ConditionType::ItemPowerRange) => {
            let min = cond.value1.unwrap_or(0);
            let max = cond.value2.unwrap_or(800);
            format!("Item Power: {} – {}", min, max)
        }
        Ok(ConditionType::ItemRarityMatch) => {
            let mask = cond.value1.unwrap_or(0);
            let names: Vec<&str> = rarity_mask::ALL
                .iter()
                .filter(|(bit, _, _)| (mask & *bit) != 0)
                .map(|(_, name, _)| *name)
                .collect();
            if names.is_empty() {
                format!("Rarity: (mask {})", mask)
            } else {
                format!("Rarity: {}", names.join(", "))
            }
        }
        Ok(ConditionType::ItemProperties) => {
            let mask = cond.value1.unwrap_or(0);
            let mut parts = Vec::new();
            if (mask & property_mask::ANCESTRAL) != 0 {
                parts.push("Ancestral");
            }
            if (mask & property_mask::NONE) != 0 {
                parts.push("Non-Ancestral");
            }
            if parts.is_empty() {
                format!("Properties: (mask {})", mask)
            } else {
                format!("Properties: {}", parts.join(", "))
            }
        }
        Ok(ConditionType::CodexUpgradeCheck) => {
            let enabled = cond.value3.unwrap_or(0) != 0;
            format!("Codex Upgrade: {}", if enabled { "Yes" } else { "No" })
        }
        Ok(ConditionType::GreaterAffixCheck) => {
            let count = cond.value1.unwrap_or(1);
            format!("Greater Affixes: ≥ {} GA", count)
        }
        Ok(ConditionType::ItemTypeMatch) => {
            if cond.params1.is_empty() {
                "Item Types: (trống)".to_string()
            } else {
                let names: Vec<String> = cond.params1.iter().map(|&id| resolve_sno_name(id)).collect();
                if names.len() <= 4 {
                    format!("Item Types: {}", names.join(", "))
                } else {
                    format!(
                        "Item Types ({}): {}, ...",
                        names.len(),
                        names[..4].join(", ")
                    )
                }
            }
        }
        Ok(ConditionType::HasRequiredAffixes) => {
            let req = cond.value1.unwrap_or(1);
            let names: Vec<String> = cond.params1.iter().map(|&id| resolve_sno_name(id)).collect();
            format!(
                "Required Affixes (≥{}): {} (+{} GA pairs)",
                req,
                if names.is_empty() {
                    "(none)".to_string()
                } else {
                    names.join(", ")
                },
                cond.params2.len()
            )
        }
        Ok(ConditionType::HasOptionalAffixes) => {
            let req = cond.value1.unwrap_or(1);
            let names: Vec<String> = cond.params1.iter().map(|&id| resolve_sno_name(id)).collect();
            format!(
                "Optional Affixes (≥{}): {} (+{} GA pairs)",
                req,
                if names.is_empty() {
                    "(none)".to_string()
                } else {
                    names.join(", ")
                },
                cond.params2.len()
            )
        }
        Ok(ConditionType::IsSpecificUnique) => {
            let names: Vec<String> = cond.params1.iter().map(|&id| resolve_sno_name(id)).collect();
            format!("Specific Unique: {}", names.join(", "))
        }
        Ok(ConditionType::TalismanSetBonus) => {
            let sets: Vec<String> = cond.params1.iter().map(|&id| resolve_sno_name(id)).collect();
            format!("Talisman Set: {}", sets.join(", "))
        }
        Err(_) => format!("Unknown Condition (type={})", cond.r#type),
    }
}

/// Produce a multi-line human-readable report of an entire `Filter`.
pub fn format_filter_report(filter: &Filter) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Filter: {} ({} / {} rules)\n",
        if filter.name.is_empty() {
            "(Unnamed)"
        } else {
            &filter.name
        },
        filter.rules.len(),
        MAX_IN_GAME_RULES
    ));
    out.push_str("========================================\n");

    for (idx, rule) in filter.rules.iter().enumerate() {
        let vis = Visibility::try_from(rule.visibility)
            .map(|v| v.short_label())
            .unwrap_or("UNKNOWN");
        let status = if rule.enabled { "ON" } else { "OFF" };
        let color_str = rule
            .color
            .map(|c| {
                let [r, g, b] = argb_to_rgb(c);
                format!(" #{:02X}{:02X}{:02X}", r, g, b)
            })
            .unwrap_or_default();

        out.push_str(&format!(
            "{:02}. [{}] [{}]{} {}\n",
            idx + 1,
            status,
            vis,
            color_str,
            rule.name
        ));

        if rule.conditions.is_empty() {
            out.push_str("    - (Không có điều kiện — khớp mọi item)\n");
        } else {
            for cond in &rule.conditions {
                out.push_str(&format!("    - {}\n", summarize_condition(cond)));
            }
        }
    }

    out
}

/// High-priority highlight rule for Trace of Echoes / Quest / Dungeon Key / Collectible drops.
///
/// Uses bright Neon Magenta (`#FF00FF`) so rare key drops stand out against ground clutter.
pub fn trace_of_echoes_rule() -> Rule {
    Rule {
        name: "Highlight Trace of Echoes / Keys".to_string(),
        enabled: true,
        visibility: Visibility::Recolor as i32,
        color: Some(0xFFFF00FF),
        conditions: vec![Condition {
            r#type: ConditionType::ItemTypeMatch as i32,
            params1: vec![
                446851, // Quest
                446859, // DungeonKey
                446847, // Collectible
            ],
            params2: vec![],
            value1: None,
            value2: None,
            value3: None,
        }],
    }
}

/// Build a starter preset filter so new users can immediately test & export.
pub fn starter_filter() -> Filter {
    Filter {
        name: "Endgame Starter".to_string(),
        unknown1: 4,
        unknown2: 1,
        rules: vec![
            trace_of_echoes_rule(),
            Rule {
                name: "Highlight Mythic Uniques".to_string(),
                enabled: true,
                visibility: Visibility::Recolor as i32,
                color: Some(0xFFC34BFF),
                conditions: vec![Condition {
                    r#type: ConditionType::ItemRarityMatch as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(rarity_mask::MYTHIC),
                    value2: None,
                    value3: None,
                }],
            },
            Rule {
                name: "Highlight 2+ GA Ancestral".to_string(),
                enabled: true,
                visibility: Visibility::Recolor as i32,
                color: Some(0xFFFF4646),
                conditions: vec![
                    Condition {
                        r#type: ConditionType::ItemRarityMatch as i32,
                        params1: vec![],
                        params2: vec![],
                        value1: Some(rarity_mask::LEGENDARY | rarity_mask::UNIQUE),
                        value2: None,
                        value3: None,
                    },
                    Condition {
                        r#type: ConditionType::GreaterAffixCheck as i32,
                        params1: vec![],
                        params2: vec![],
                        value1: Some(2),
                        value2: None,
                        value3: Some(1),
                    },
                ],
            },
            Rule {
                name: "Hide Common / Magic / Rare".to_string(),
                enabled: true,
                visibility: Visibility::HideAll as i32,
                color: None,
                conditions: vec![Condition {
                    r#type: ConditionType::ItemRarityMatch as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(rarity_mask::COMMON | rarity_mask::MAGIC | rarity_mask::RARE),
                    value2: None,
                    value3: None,
                }],
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::rgb_to_argb;

    #[test]
    fn roundtrip_starter_filter() {
        let original = starter_filter();
        let code = encode_filter_code(&original);
        assert!(!code.is_empty());

        let decoded = decode_filter_code(&code).expect("should decode generated code");
        assert_eq!(original, decoded);
    }

    #[test]
    fn decode_real_d4_rule_snippet() {
        // Authentic Diablo 4 single-rule export snippet:
        // Rule "Uniques", Visibility=Recolor, Color=0xFF683828, Rarity=Unique(16),
        // ItemPower=850..900, enabled=true
        let sample = "CiwKB1VuaXF1ZXMQAh0oOGj/IgIICCIECAYgAiIECAEgECIICAAg0gYohAcoAQ==";
        let filter = decode_filter_code(sample).expect("should decode real D4 snippet");
        assert_eq!(filter.rules.len(), 1);

        let rule = &filter.rules[0];
        assert_eq!(rule.name, "Uniques");
        assert_eq!(rule.visibility, Visibility::Recolor as i32);
        assert_eq!(rule.color, Some(0xFF683828));
        assert!(rule.enabled);

        let rarity = rule
            .conditions
            .iter()
            .find(|c| c.r#type == ConditionType::ItemRarityMatch as i32)
            .expect("should have rarity condition");
        assert_eq!(rarity.value1, Some(rarity_mask::UNIQUE));

        let power = rule
            .conditions
            .iter()
            .find(|c| c.r#type == ConditionType::ItemPowerRange as i32)
            .expect("should have item power condition");
        assert_eq!(power.value1, Some(850));
        assert_eq!(power.value2, Some(900));
    }

    #[test]
    fn color_conversion_preserves_alpha() {
        let argb = rgb_to_argb([0xAB, 0xCD, 0xEF]);
        assert_eq!(argb, 0xFFAB_CDEF);
        assert_eq!(argb_to_rgb(argb), [0xAB, 0xCD, 0xEF]);
    }

    #[test]
    fn wire_format_emits_explicit_zeros_and_unpacked_item_types() {
        let filter = Filter {
            name: "Test".to_string(),
            unknown1: 1,
            unknown2: 1,
            rules: vec![Rule {
                name: "Show Axes".to_string(),
                enabled: true,
                visibility: Visibility::Show as i32,
                color: None,
                conditions: vec![
                    Condition {
                        r#type: ConditionType::ItemPowerRange as i32,
                        params1: vec![],
                        params2: vec![],
                        value1: Some(750),
                        value2: Some(800),
                        value3: None,
                    },
                    Condition {
                        r#type: ConditionType::ItemTypeMatch as i32,
                        params1: vec![446801, 446823], // Axe, Bow
                        params2: vec![],
                        value1: None,
                        value2: None,
                        value3: None,
                    },
                ],
            }],
        };

        let code = encode_filter_code(&filter);
        let raw = STANDARD.decode(&code).unwrap();

        // Trailing bytes must be: 0x12 0x04 "Test" 0x18 0x01 (count=1) 0x20 0x01 (version=1)
        assert!(raw.ends_with(&[0x12, 0x04, b'T', b'e', b's', b't', 0x18, 0x01, 0x20, 0x01]));
        // Visibility::Show (tag 2 = 0x10, val 0x00) must be explicitly emitted
        assert!(raw.windows(2).any(|w| w == [0x10, 0x00]));
        // ConditionType::ItemPowerRange (tag 1 = 0x08, val 0x00) must be explicitly emitted
        assert!(raw.windows(2).any(|w| w == [0x08, 0x00]));
        // Unpacked fixed32 for Axe (446801 = 0x0006D151 -> 0x15 51 D1 06 00)
        assert!(raw.windows(5).any(|w| w == [0x15, 0x51, 0xD1, 0x06, 0x00]));

        // Must round-trip cleanly
        let decoded = decode_filter_code(&code).unwrap();
        assert_eq!(filter, decoded);
    }
}
