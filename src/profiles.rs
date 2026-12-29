//! Local profile storage (`profiles/*.json`) and built-in Diablo 4 filter presets.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::codec::{decode_filter_code, encode_filter_code, starter_filter, trace_of_echoes_rule};
use crate::data::ItemCategory;
use crate::data::ITEM_TYPES;
use crate::proto::{
    property_mask, rarity_mask, rgb_to_argb, Condition, ConditionType, Filter, Rule, Visibility,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedProfile {
    pub name: String,
    pub code: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinPreset {
    Leveling,
    EndgameStarter,
    StrictPitFarm,
}

impl BuiltinPreset {
    pub const ALL: [BuiltinPreset; 3] = [
        BuiltinPreset::Leveling,
        BuiltinPreset::EndgameStarter,
        BuiltinPreset::StrictPitFarm,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BuiltinPreset::Leveling => "🌱 Leveling (1–60)",
            BuiltinPreset::EndgameStarter => "⚔ Endgame Starter (T1–T3)",
            BuiltinPreset::StrictPitFarm => "🔥 Strict Pit / Boss Farm (T4+)",
        }
    }

    pub fn build(self) -> Filter {
        match self {
            BuiltinPreset::Leveling => leveling_preset(),
            BuiltinPreset::EndgameStarter => starter_filter(),
            BuiltinPreset::StrictPitFarm => strict_pit_preset(),
        }
    }
}

fn all_equipment_ids() -> Vec<u32> {
    ITEM_TYPES
        .iter()
        .filter(|e| !matches!(e.category, ItemCategory::Other))
        .map(|e| e.id)
        .collect()
}

fn leveling_preset() -> Filter {
    let rules = vec![
        trace_of_echoes_rule(),
        Rule {
            name: "Highlight Mythic & Unique".to_string(),
            enabled: true,
            visibility: Visibility::Recolor as i32,
            color: Some(rgb_to_argb([235, 180, 95])),
            conditions: vec![Condition {
                r#type: ConditionType::ItemRarityMatch as i32,
                params1: vec![],
                params2: vec![],
                value1: Some(rarity_mask::UNIQUE | rarity_mask::MYTHIC),
                value2: None,
                value3: None,
            }],
        },
        Rule {
            name: "Highlight Codex Upgrades".to_string(),
            enabled: true,
            visibility: Visibility::Recolor as i32,
            color: Some(rgb_to_argb([65, 225, 115])),
            conditions: vec![Condition {
                r#type: ConditionType::CodexUpgradeCheck as i32,
                params1: vec![],
                params2: vec![],
                value1: None,
                value2: None,
                value3: Some(1),
            }],
        },
        Rule {
            name: "Show Legendaries & Rares".to_string(),
            enabled: true,
            visibility: Visibility::Show as i32,
            color: None,
            conditions: vec![Condition {
                r#type: ConditionType::ItemRarityMatch as i32,
                params1: vec![],
                params2: vec![],
                value1: Some(rarity_mask::RARE | rarity_mask::LEGENDARY),
                value2: None,
                value3: None,
            }],
        },
        Rule {
            name: "Hide Common & Magic Gear".to_string(),
            enabled: true,
            visibility: Visibility::HideAll as i32,
            color: None,
            conditions: vec![
                Condition {
                    r#type: ConditionType::ItemRarityMatch as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(rarity_mask::COMMON | rarity_mask::MAGIC),
                    value2: None,
                    value3: None,
                },
                Condition {
                    r#type: ConditionType::ItemTypeMatch as i32,
                    params1: all_equipment_ids(),
                    params2: vec![],
                    value1: None,
                    value2: None,
                    value3: None,
                },
            ],
        },
    ];
    Filter {
        name: "Leveling 1-60".to_string(),
        unknown1: rules.len() as i32,
        unknown2: 1,
        rules,
    }
}

fn strict_pit_preset() -> Filter {
    let rules = vec![
        trace_of_echoes_rule(),
        Rule {
            name: "Mythic Uniques (Beam)".to_string(),
            enabled: true,
            visibility: Visibility::Recolor as i32,
            color: Some(rgb_to_argb([195, 75, 255])),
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
            name: "3+ GA God Rolls".to_string(),
            enabled: true,
            visibility: Visibility::Recolor as i32,
            color: Some(rgb_to_argb([255, 65, 65])),
            conditions: vec![Condition {
                r#type: ConditionType::GreaterAffixCheck as i32,
                params1: vec![],
                params2: vec![],
                value1: Some(3),
                value2: None,
                value3: Some(1),
            }],
        },
        Rule {
            name: "2+ GA Ancestral Gear".to_string(),
            enabled: true,
            visibility: Visibility::Recolor as i32,
            color: Some(rgb_to_argb([55, 220, 255])),
            conditions: vec![
                Condition {
                    r#type: ConditionType::ItemProperties as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(property_mask::ANCESTRAL),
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
            name: "Ancestral Uniques".to_string(),
            enabled: true,
            visibility: Visibility::Recolor as i32,
            color: Some(rgb_to_argb([235, 180, 95])),
            conditions: vec![
                Condition {
                    r#type: ConditionType::ItemRarityMatch as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(rarity_mask::UNIQUE),
                    value2: None,
                    value3: None,
                },
                Condition {
                    r#type: ConditionType::ItemProperties as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(property_mask::ANCESTRAL),
                    value2: None,
                    value3: None,
                },
            ],
        },
        Rule {
            name: "Codex Upgrades".to_string(),
            enabled: true,
            visibility: Visibility::Recolor as i32,
            color: Some(rgb_to_argb([65, 225, 115])),
            conditions: vec![Condition {
                r#type: ConditionType::CodexUpgradeCheck as i32,
                params1: vec![],
                params2: vec![],
                value1: None,
                value2: None,
                value3: Some(1),
            }],
        },
        Rule {
            name: "Hide All Other Equipment".to_string(),
            enabled: true,
            visibility: Visibility::HideAll as i32,
            color: None,
            conditions: vec![
                Condition {
                    r#type: ConditionType::ItemRarityMatch as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(
                        rarity_mask::COMMON
                            | rarity_mask::MAGIC
                            | rarity_mask::RARE
                            | rarity_mask::LEGENDARY
                            | rarity_mask::UNIQUE,
                    ),
                    value2: None,
                    value3: None,
                },
                Condition {
                    r#type: ConditionType::ItemTypeMatch as i32,
                    params1: all_equipment_ids(),
                    params2: vec![],
                    value1: None,
                    value2: None,
                    value3: None,
                },
            ],
        },
    ];
    Filter {
        name: "Strict T4+ Pit Farm".to_string(),
        unknown1: rules.len() as i32,
        unknown2: 1,
        rules,
    }
}

/// Directory storing saved local profiles (`profiles/` next to the `.exe`).
pub fn profiles_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("profiles")
}

fn sanitize_filename(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        "unnamed_profile".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// List all saved profile names sorted alphabetically.
pub fn list_profiles() -> Vec<String> {
    let dir = profiles_dir();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json") {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        })
        .collect();
    names.sort();
    names
}

/// Save a `Filter` as a named profile in `profiles/<name>.json`.
pub fn save_profile(filter: &Filter) -> Result<(String, PathBuf), String> {
    let dir = profiles_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Không tạo được thư mục profiles: {e}"))?;

    let stem = sanitize_filename(&filter.name);
    let path = dir.join(format!("{stem}.json"));
    let payload = SavedProfile {
        name: filter.name.clone(),
        code: encode_filter_code(filter),
    };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Lỗi tuần tự hóa profile: {e}"))?;
    std::fs::write(&path, json).map_err(|e| format!("Không lưu được profile: {e}"))?;
    Ok((stem, path))
}

/// Load a saved profile by its filename stem.
pub fn load_profile(stem: &str) -> Result<Filter, String> {
    let path = profiles_dir().join(format!("{stem}.json"));
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Không đọc được profile {stem}: {e}"))?;
    let saved: SavedProfile = serde_json::from_str(&raw)
        .map_err(|e| format!("File profile {stem} bị hỏng: {e}"))?;
    let mut filter = decode_filter_code(&saved.code)?;
    if filter.name.trim().is_empty() && !saved.name.trim().is_empty() {
        filter.name = saved.name;
    }
    Ok(filter)
}

/// Delete a saved profile by its filename stem.
pub fn delete_profile(stem: &str) -> Result<(), String> {
    let path = profiles_dir().join(format!("{stem}.json"));
    std::fs::remove_file(&path).map_err(|e| format!("Không xóa được profile {stem}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::MAX_IN_GAME_RULES;

    #[test]
    fn all_builtin_presets_encode_and_roundtrip() {
        for preset in BuiltinPreset::ALL {
            let filter = preset.build();
            assert!(!filter.rules.is_empty());
            assert!(filter.rules.len() <= MAX_IN_GAME_RULES);
            let code = encode_filter_code(&filter);
            let decoded = decode_filter_code(&code).expect("preset must round-trip");
            assert_eq!(filter, decoded);
        }
    }
}
