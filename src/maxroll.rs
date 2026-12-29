//! Maxroll Diablo 4 Planner / Build Guide -> Official Diablo 4 Loot Filter converter.
//!
//! Supports:
//! - Maxroll Planner URLs: `https://maxroll.gg/d4/planner/<id>` or `.../<id>#<variant>`
//! - Maxroll Build Guide URLs: `https://maxroll.gg/d4/build-guides/...`
//! - Bare Maxroll Planner IDs: `<id>` or `<id>#<variant>`
//! - Raw Maxroll planner JSON pasted directly (offline)

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::Deserialize;

use crate::codec::MAX_IN_GAME_RULES;
use crate::data::ITEM_TYPES;
use crate::proto::{
    property_mask, rarity_mask, rgb_to_argb, Condition, ConditionParameter, ConditionType, Filter,
    Rule, Visibility,
};

const MAXROLL_PROFILE_URL: &str = "https://planners.maxroll.gg/profiles/load/d4/";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

/// Options controlling how a Maxroll build is turned into Diablo 4 filter rules.
#[derive(Clone, Debug)]
pub struct MaxrollConvertOptions {
    /// Minimum Greater Affix count for the catch-all GA highlight rule (1..=4).
    pub min_ga: i32,
    /// Add a "Hide Junk Gear" rule at the bottom (scoped to equipment types).
    pub hide_junk: bool,
    /// Restrict legendary gear rules to Ancestral items only.
    pub ancestral_gear: bool,
    /// Restrict unique rules to Ancestral uniques only.
    pub ancestral_uniques: bool,
    /// Include tempered affixes in addition to explicit dropped affixes.
    pub include_tempering: bool,
}

impl Default for MaxrollConvertOptions {
    fn default() -> Self {
        Self {
            min_ga: 2,
            hide_junk: true,
            ancestral_gear: false,
            ancestral_uniques: false,
            include_tempering: false,
        }
    }
}

/// A fetched Maxroll planner containing one or more build variants (profiles).
#[derive(Clone, Debug)]
pub struct MaxrollPlanner {
    pub title: String,
    pub class_name: String,
    pub active_profile: usize,
    pub profiles: Vec<MaxrollProfile>,
    pub items: HashMap<String, MaxrollItem>,
}

#[derive(Clone, Debug)]
pub struct MaxrollProfile {
    pub name: String,
    pub item_ids: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MaxrollItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub explicits: Vec<MaxrollAffixRoll>,
    #[serde(default)]
    pub tempered: Vec<MaxrollAffixRoll>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MaxrollAffixRoll {
    pub nid: Option<u32>,
    #[serde(default)]
    pub greater: bool,
}

/// Summary returned alongside the generated `Filter`.
#[derive(Clone, Debug)]
pub struct ConversionSummary {
    pub profile_name: String,
    pub rule_count: usize,
    pub unique_count: usize,
    pub slot_group_count: usize,
    pub dropped_bis: Vec<String>,
}

// ---------------------------------------------------------------------------
// Embedded D4 mapping database (affixes, uniques, talisman sets, names)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct AffixFile {
    affixes: Vec<AffixEntry>,
}

#[derive(Deserialize)]
struct AffixEntry {
    hash: String,
    #[serde(default)]
    sno: String,
    #[serde(default)]
    keys: Vec<String>,
}

#[derive(Deserialize)]
struct UniqueFile {
    uniques: Vec<UniqueEntry>,
}

#[derive(Deserialize)]
struct UniqueEntry {
    hash: String,
    name: String,
    #[serde(default)]
    internal: String,
}

#[derive(Deserialize)]
struct TalismanFile {
    #[serde(rename = "talismanSets")]
    talisman_sets: Vec<TalismanEntry>,
}

#[derive(Deserialize)]
struct TalismanEntry {
    hash: String,
    #[serde(default)]
    internal: String,
}

struct MaxrollDb {
    /// Direct affix SNO ID -> canonical affix SNO ID
    valid_affixes: HashSet<u32>,
    /// Normalized SNO name (e.g. "s04-armor") -> canonical affix SNO ID
    sno_to_affix: HashMap<String, u32>,
    /// Stemmed SNO name (e.g. "armor", "life") -> canonical affix SNO ID
    stem_to_affix: HashMap<String, u32>,
    /// Numeric SNO ID -> raw SNO name from `assets/names.json`
    nid_to_sno_name: HashMap<u32, String>,
    /// Normalized unique internal name -> all variant SNO IDs for that unique
    unique_internal_to_ids: HashMap<String, Vec<u32>>,
    /// Normalized talisman set internal name (e.g. "talisman-barb-01") -> set SNO ID
    talisman_internal_to_id: HashMap<String, u32>,
}

static DB: OnceLock<MaxrollDb> = OnceLock::new();

fn parse_hex_u32(s: &str) -> Option<u32> {
    let trimmed = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    u32::from_str_radix(trimmed, 16).ok()
}

fn norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_dash = true;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

fn strip_season_prefix(mut s: &str) -> &str {
    loop {
        let bytes = s.as_bytes();
        if bytes.len() >= 3
            && (bytes[0] == b's' || bytes[0] == b'x')
            && bytes[1].is_ascii_digit()
        {
            if let Some(dash) = s.find('-') {
                if s[1..dash].bytes().all(|b| b.is_ascii_digit()) {
                    s = &s[dash + 1..];
                    continue;
                }
            }
        }
        break;
    }
    s
}

fn sno_stem(sno: &str) -> String {
    let n = norm(sno);
    let mut s = n.as_str();
    for suffix in ["-greater", "-lesser", "-weapon", "-shields", "-2h", "jewelry"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim_end_matches('-');
            break;
        }
    }
    strip_season_prefix(s).to_string()
}

fn db() -> &'static MaxrollDb {
    DB.get_or_init(|| {
        let mut valid_affixes = HashSet::new();
        let mut sno_to_affix = HashMap::new();
        let mut stem_to_affix = HashMap::new();

        if let Ok(af) = serde_json::from_str::<AffixFile>(include_str!("../assets/affixes.json")) {
            for e in af.affixes {
                if let Some(id) = parse_hex_u32(&e.hash) {
                    valid_affixes.insert(id);
                    if !e.sno.is_empty() {
                        let nsno = norm(&e.sno);
                        sno_to_affix.entry(nsno).or_insert(id);
                        let stem = sno_stem(&e.sno);
                        if !stem.is_empty() {
                            stem_to_affix.entry(stem).or_insert(id);
                        }
                    }
                    for k in e.keys {
                        stem_to_affix.entry(norm(&k)).or_insert(id);
                    }
                }
            }
        }

        let nid_to_sno_name: HashMap<u32, String> =
            serde_json::from_str::<HashMap<String, String>>(include_str!("../assets/names.json"))
                .unwrap_or_default()
                .into_iter()
                .filter_map(|(k, v)| k.parse::<u32>().ok().map(|id| (id, v)))
                .collect();

        let mut unique_name_to_ids: HashMap<String, Vec<u32>> = HashMap::new();
        let mut unique_internal_to_name: HashMap<String, String> = HashMap::new();
        if let Ok(uf) = serde_json::from_str::<UniqueFile>(include_str!("../assets/uniques.json")) {
            for e in uf.uniques {
                if let Some(id) = parse_hex_u32(&e.hash) {
                    let nname = norm(&e.name);
                    let list = unique_name_to_ids.entry(nname.clone()).or_default();
                    if !list.contains(&id) {
                        list.push(id);
                    }
                    if !e.internal.is_empty() {
                        unique_internal_to_name.insert(norm(&e.internal), nname);
                    }
                }
            }
        }
        let mut unique_internal_to_ids = HashMap::new();
        for (internal, nname) in unique_internal_to_name {
            if let Some(ids) = unique_name_to_ids.get(&nname) {
                unique_internal_to_ids.insert(internal, ids.clone());
            }
        }

        let mut talisman_internal_to_id = HashMap::new();
        if let Ok(tf) =
            serde_json::from_str::<TalismanFile>(include_str!("../assets/talisman_sets.json"))
        {
            for e in tf.talisman_sets {
                if let Some(id) = parse_hex_u32(&e.hash) {
                    if !e.internal.is_empty() {
                        talisman_internal_to_id.insert(norm(&e.internal), id);
                    }
                }
            }
        }

        MaxrollDb {
            valid_affixes,
            sno_to_affix,
            stem_to_affix,
            nid_to_sno_name,
            unique_internal_to_ids,
            talisman_internal_to_id,
        }
    })
}

impl MaxrollDb {
    fn resolve_affix_nid(&self, nid: u32) -> Option<u32> {
        if self.valid_affixes.contains(&nid) {
            return Some(nid);
        }
        if let Some(sno_name) = self.nid_to_sno_name.get(&nid) {
            let n = norm(sno_name);
            if n.contains("uberunique")
                || n.contains("transfiguration")
                || n.contains("weapon-damage")
                || n.contains("gempower")
            {
                return None;
            }
            if let Some(&id) = self.sno_to_affix.get(&n) {
                return Some(id);
            }
            let stem = sno_stem(sno_name);
            if let Some(&id) = self.stem_to_affix.get(&stem) {
                return Some(id);
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Input parsing & HTTP fetching
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
pub enum MaxrollTarget {
    PlannerId {
        id: String,
        variant_index: Option<usize>,
    },
    GuideUrl(String),
    RawJson(String),
}

/// Parse user input (Maxroll planner URL, build guide URL, bare planner ID, or raw JSON).
pub fn parse_maxroll_input(input: &str) -> Result<MaxrollTarget, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Vui lòng nhập link Maxroll Planner, link Build Guide hoặc mã Planner ID.".to_string());
    }
    if trimmed.starts_with('{') {
        return Ok(MaxrollTarget::RawJson(trimmed.to_string()));
    }

    // Check for `/d4/planner/<id>` anywhere in URL
    if let Some(pos) = trimmed.find("/d4/planner/") {
        let rest = &trimmed[pos + "/d4/planner/".len()..];
        let (id_part, variant) = split_id_and_hash(rest);
        if !id_part.is_empty() && id_part != "builds" {
            return Ok(MaxrollTarget::PlannerId {
                id: id_part,
                variant_index: variant,
            });
        }
    }

    // Build guide URL on maxroll.gg
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        if trimmed.contains("maxroll.gg") {
            return Ok(MaxrollTarget::GuideUrl(trimmed.to_string()));
        }
        return Err("URL không thuộc maxroll.gg.".to_string());
    }

    // Bare planner ID (e.g. `abc12345` or `abc12345#2`)
    let (id_part, variant) = split_id_and_hash(trimmed);
    if !id_part.is_empty() && id_part.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Ok(MaxrollTarget::PlannerId {
            id: id_part,
            variant_index: variant,
        });
    }

    Err("Không nhận diện được link hoặc mã Maxroll. Ví dụ hợp lệ: https://maxroll.gg/d4/planner/abc12345#1".to_string())
}

fn split_id_and_hash(s: &str) -> (String, Option<usize>) {
    let without_query = s.split('?').next().unwrap_or(s);
    let mut parts = without_query.splitn(2, '#');
    let raw_id = parts
        .next()
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("")
        .trim();
    let variant = parts.next().and_then(|h| {
        let num = h.trim().parse::<usize>().ok()?;
        // Maxroll URL `#1`, `#2` are 1-based profile indices.
        num.checked_sub(1)
    });
    (raw_id.to_string(), variant)
}

fn http_get_text(url: &str) -> Result<String, String> {
    let resp = ureq::get(url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| format!("Lỗi tải dữ liệu từ Maxroll ({url}): {e}"))?;
    resp.into_string()
        .map_err(|e| format!("Lỗi đọc phản hồi HTTP từ Maxroll: {e}"))
}

fn extract_planner_id_from_guide_html(html: &str) -> Option<String> {
    let needle = "maxroll.gg/d4/planner/";
    let mut search_start = 0;
    while let Some(rel) = html[search_start..].find(needle) {
        let id_start = search_start + rel + needle.len();
        let id: String = html[id_start..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if !id.is_empty() && id != "builds" {
            return Some(id);
        }
        search_start = id_start;
    }
    None
}

/// Fetch and parse a Maxroll planner from URL, ID, or raw JSON.
pub fn fetch_maxroll_planner(input: &str) -> Result<MaxrollPlanner, String> {
    let (json_text, requested_variant) = match parse_maxroll_input(input)? {
        MaxrollTarget::RawJson(raw) => (raw, None),
        MaxrollTarget::PlannerId { id, variant_index } => {
            let url = format!("{MAXROLL_PROFILE_URL}{id}");
            (http_get_text(&url)?, variant_index)
        }
        MaxrollTarget::GuideUrl(url) => {
            let html = http_get_text(&url)?;
            let id = extract_planner_id_from_guide_html(&html).ok_or_else(|| {
                "Không tìm thấy liên kết D4 Planner nhúng trong trang Build Guide này.".to_string()
            })?;
            let api_url = format!("{MAXROLL_PROFILE_URL}{id}");
            (http_get_text(&api_url)?, None)
        }
    };

    parse_maxroll_planner_json(&json_text, requested_variant)
}

#[derive(Deserialize)]
struct PlannerEnvelope {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "class")]
    class_name: String,
    data: serde_json::Value,
}

#[derive(Deserialize)]
struct PlannerData {
    #[serde(default)]
    profiles: Vec<RawProfile>,
    #[serde(default)]
    items: HashMap<String, MaxrollItem>,
    #[serde(default, rename = "activeProfile")]
    active_profile: Option<usize>,
}

#[derive(Deserialize)]
struct RawProfile {
    #[serde(default)]
    name: String,
    #[serde(default)]
    items: HashMap<String, serde_json::Value>,
}

/// Parse the JSON returned by `https://planners.maxroll.gg/profiles/load/d4/<id>`
/// (or a direct `PlannerData` object).
pub fn parse_maxroll_planner_json(
    json_text: &str,
    requested_variant: Option<usize>,
) -> Result<MaxrollPlanner, String> {
    let value: serde_json::Value =
        serde_json::from_str(json_text).map_err(|e| format!("JSON Maxroll không hợp lệ: {e}"))?;

    let (title, class_name, inner_data) = if value.get("data").is_some() {
        let env: PlannerEnvelope = serde_json::from_value(value)
            .map_err(|e| format!("Không đọc được cấu trúc Maxroll Planner: {e}"))?;
        let data: PlannerData = match env.data {
            serde_json::Value::String(s) => serde_json::from_str(&s)
                .map_err(|e| format!("Không giải mã được trường `data` của Maxroll: {e}"))?,
            other => serde_json::from_value(other)
                .map_err(|e| format!("Không đọc được trường `data` của Maxroll: {e}"))?,
        };
        (env.name, env.class_name.to_lowercase(), data)
    } else {
        let data: PlannerData = serde_json::from_value(value)
            .map_err(|e| format!("Không đọc được dữ liệu profile Maxroll: {e}"))?;
        ("Maxroll Filter".to_string(), String::new(), data)
    };

    if inner_data.profiles.is_empty() {
        return Err("Planner này không có biến thể (profile) nào.".to_string());
    }

    let profiles: Vec<MaxrollProfile> = inner_data
        .profiles
        .into_iter()
        .enumerate()
        .map(|(idx, p)| {
            let mut slot_pairs: Vec<(i64, String)> = p
                .items
                .into_iter()
                .filter_map(|(slot_k, v)| {
                    let slot_num = slot_k.parse::<i64>().unwrap_or(999);
                    let iid = match v {
                        serde_json::Value::Number(n) => n.to_string(),
                        serde_json::Value::String(s) => s,
                        _ => return None,
                    };
                    Some((slot_num, iid))
                })
                .collect();
            slot_pairs.sort_by_key(|(s, _)| *s);
            MaxrollProfile {
                name: if p.name.trim().is_empty() {
                    format!("Variant #{}", idx + 1)
                } else {
                    p.name
                },
                item_ids: slot_pairs.into_iter().map(|(_, id)| id).collect(),
            }
        })
        .collect();

    let active_profile = requested_variant
        .filter(|&i| i < profiles.len())
        .or_else(|| inner_data.active_profile.filter(|&i| i < profiles.len()))
        .unwrap_or(0);

    Ok(MaxrollPlanner {
        title: if title.trim().is_empty() {
            "Maxroll Filter".to_string()
        } else {
            title
        },
        class_name,
        active_profile,
        profiles,
        items: inner_data.items,
    })
}

// ---------------------------------------------------------------------------
// Conversion from MaxrollProfile -> Official Diablo 4 Filter
// ---------------------------------------------------------------------------

fn slot_from_item_id(item_id: &str) -> Option<(&'static str, Vec<u32>)> {
    let n = norm(item_id);
    for token in n.split('-') {
        match token {
            "helm" => return Some(("Helm", vec![446830])),
            "chest" => return Some(("Chest", vec![446829])),
            "gloves" => return Some(("Gloves", vec![446833])),
            "pants" | "legs" => return Some(("Pants", vec![446831])),
            "boots" => return Some(("Boots", vec![446832])),
            "amulet" => return Some(("Amulet", vec![446837])),
            "ring" => return Some(("Ring", vec![446836])),
            "2hbow" | "bow" | "2hcrossbow" | "crossbow" => {
                return Some(("Ranged", vec![446823, 446825]));
            }
            "1hfocus" | "focus" | "1hshield" | "shield" | "1htotem" | "totem" => {
                return Some(("Offhand", vec![446826, 446834, 446827]));
            }
            "2hsword" | "2haxe" | "2hmace" | "2hscythe" | "2hstaff" | "2hpolearm"
            | "2hglaive" | "glaive" | "2hquarterstaff" | "quarterstaff" => {
                return Some((
                    "2H Weapon",
                    vec![
                        446799, 446802, 446788, 446805, 446803, 446813, 1462897, 1495597,
                    ],
                ));
            }
            "1hsword" | "sword" | "1haxe" | "axe" | "1hmace" | "mace" | "1hdagger"
            | "dagger" | "1hwand" | "wand" | "1hscythe" | "scythe" | "1hflail" | "flail" => {
                return Some((
                    "1H Weapon",
                    vec![446796, 446801, 446778, 446809, 446819, 446804, 2312856],
                ));
            }
            _ => {}
        }
    }
    None
}

fn equipment_item_type_ids() -> Vec<u32> {
    use crate::data::ItemCategory;
    ITEM_TYPES
        .iter()
        .filter(|e| !matches!(e.category, ItemCategory::Other))
        .map(|e| e.id)
        .collect()
}

struct SlotGroup {
    label: String,
    type_ids: Vec<u32>,
    affix_ids: Vec<u32>,
    ga_ids: Vec<u32>,
}

/// Convert a selected Maxroll profile into an official Diablo 4 `Filter`.
pub fn convert_profile_to_filter(
    planner: &MaxrollPlanner,
    profile_idx: usize,
    opts: &MaxrollConvertOptions,
) -> Result<(Filter, ConversionSummary), String> {
    let profile = planner
        .profiles
        .get(profile_idx)
        .ok_or_else(|| "Biến thể (profile) không tồn tại.".to_string())?;

    let mapping = db();
    let mut unique_ids: Vec<u32> = Vec::new();
    let mut talisman_set_ids: Vec<u32> = Vec::new();
    let mut slot_groups: Vec<SlotGroup> = Vec::new();
    let mut slot_index: HashMap<String, usize> = HashMap::new();

    for iid in &profile.item_ids {
        let Some(item) = planner.items.get(iid) else {
            continue;
        };
        let core = norm(&item.id);
        if core.is_empty() {
            continue;
        }

        // Talisman Charm Set
        if let Some(rest) = core.strip_prefix("talisman-charm-set-") {
            let parts: Vec<&str> = rest.split('-').collect();
            if parts.len() >= 3 {
                let set_key = format!("talisman-{}", parts[..parts.len() - 1].join("-"));
                if let Some(&sid) = mapping.talisman_internal_to_id.get(&set_key) {
                    if !talisman_set_ids.contains(&sid) {
                        talisman_set_ids.push(sid);
                    }
                }
            }
            continue;
        }

        // Specific Unique / Mythic Unique
        if core.contains("unique") {
            let lookup_key = core
                .strip_prefix("talisman-charm-unique-")
                .unwrap_or(&core);
            if let Some(ids) = mapping.unique_internal_to_ids.get(lookup_key) {
                for &uid in ids {
                    if !unique_ids.contains(&uid) {
                        unique_ids.push(uid);
                    }
                }
            }
            continue;
        }

        // Regular / Legendary gear slot
        let Some((slot_label, type_ids)) = slot_from_item_id(&item.id) else {
            continue;
        };

        let mut rolls: Vec<&MaxrollAffixRoll> = item.explicits.iter().collect();
        if opts.include_tempering {
            rolls.extend(item.tempered.iter());
        }

        let mut resolved_affixes = Vec::new();
        let mut resolved_ga = Vec::new();
        for roll in rolls {
            if let Some(nid) = roll.nid {
                if let Some(affix_id) = mapping.resolve_affix_nid(nid) {
                    if !resolved_affixes.contains(&affix_id) {
                        resolved_affixes.push(affix_id);
                    }
                    if roll.greater && !resolved_ga.contains(&affix_id) {
                        resolved_ga.push(affix_id);
                    }
                }
            }
        }

        if resolved_affixes.is_empty() {
            continue;
        }

        let group_idx = if let Some(&existing) = slot_index.get(slot_label) {
            existing
        } else {
            let idx = slot_groups.len();
            slot_index.insert(slot_label.to_string(), idx);
            slot_groups.push(SlotGroup {
                label: slot_label.to_string(),
                type_ids,
                affix_ids: Vec::new(),
                ga_ids: Vec::new(),
            });
            idx
        };

        let grp = &mut slot_groups[group_idx];
        for id in resolved_affixes {
            if !grp.affix_ids.contains(&id) {
                grp.affix_ids.push(id);
            }
        }
        for id in resolved_ga {
            if !grp.ga_ids.contains(&id) {
                grp.ga_ids.push(id);
            }
        }
    }

    let make_slot_conditions = |grp: &SlotGroup, min_count: i32, ga_ids: &[u32]| -> Vec<Condition> {
        let mut conds = vec![Condition {
            r#type: ConditionType::ItemRarityMatch as i32,
            params1: vec![],
            params2: vec![],
            value1: Some(rarity_mask::RARE | rarity_mask::LEGENDARY),
            value2: None,
            value3: None,
        }];
        if opts.ancestral_gear {
            conds.push(Condition {
                r#type: ConditionType::ItemProperties as i32,
                params1: vec![],
                params2: vec![],
                value1: Some(property_mask::ANCESTRAL),
                value2: None,
                value3: None,
            });
        }
        conds.push(Condition {
            r#type: ConditionType::ItemTypeMatch as i32,
            params1: grp.type_ids.clone(),
            params2: vec![],
            value1: None,
            value2: None,
            value3: None,
        });
        conds.push(Condition {
            r#type: ConditionType::HasRequiredAffixes as i32,
            params1: grp.affix_ids.clone(),
            params2: ga_ids
                .iter()
                .map(|&id| ConditionParameter {
                    value1: id,
                    value2: id,
                })
                .collect(),
            value1: Some(min_count.max(1)),
            value2: None,
            value3: None,
        });
        conds
    };

    let assemble = |bis_indices: &[usize]| -> Vec<Rule> {
        let mut rules = Vec::new();

        // 1. Build Uniques (Light Red)
        if !unique_ids.is_empty() {
            let mut uconds = vec![Condition {
                r#type: ConditionType::IsSpecificUnique as i32,
                params1: unique_ids.clone(),
                params2: vec![],
                value1: None,
                value2: None,
                value3: None,
            }];
            if opts.ancestral_uniques {
                uconds.push(Condition {
                    r#type: ConditionType::ItemProperties as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(property_mask::ANCESTRAL),
                    value2: None,
                    value3: None,
                });
            }
            rules.push(Rule {
                name: "Build Uniques".to_string(),
                enabled: true,
                visibility: Visibility::Recolor as i32,
                color: Some(rgb_to_argb([255, 80, 80])),
                conditions: uconds,
            });
        }

        // 2. Talisman Set Charms (Purple)
        if !talisman_set_ids.is_empty() {
            rules.push(Rule {
                name: "Set Charms".to_string(),
                enabled: true,
                visibility: Visibility::Recolor as i32,
                color: Some(rgb_to_argb([190, 130, 255])),
                conditions: vec![Condition {
                    r#type: ConditionType::TalismanSetBonus as i32,
                    params1: talisman_set_ids.clone(),
                    params2: vec![],
                    value1: None,
                    value2: None,
                    value3: None,
                }],
            });
        }

        // 3. Codex Upgrades (Green)
        rules.push(Rule {
            name: "Codex Upgrade".to_string(),
            enabled: true,
            visibility: Visibility::Recolor as i32,
            color: Some(rgb_to_argb([0, 200, 0])),
            conditions: vec![Condition {
                r#type: ConditionType::CodexUpgradeCheck as i32,
                params1: vec![],
                params2: vec![],
                value1: None,
                value2: None,
                value3: Some(1),
            }],
        });

        // 4. Per-slot BiS (White) — with GA requirement
        for &idx in bis_indices {
            let grp = &slot_groups[idx];
            let n_bis = (grp.affix_ids.len() as i32).min(3).max(1);
            rules.push(Rule {
                name: format!("BiS: {}", grp.label),
                enabled: true,
                visibility: Visibility::Recolor as i32,
                color: Some(rgb_to_argb([255, 255, 255])),
                conditions: make_slot_conditions(grp, n_bis, &grp.ga_ids),
            });
        }

        // 5. Per-slot Gear (Sky Blue) — matching 2+ desired affixes
        for grp in &slot_groups {
            let n_fix = if grp.affix_ids.len() >= 2 { 2 } else { 1 };
            rules.push(Rule {
                name: format!("Gear: {}", grp.label),
                enabled: true,
                visibility: Visibility::Recolor as i32,
                color: Some(rgb_to_argb([0, 150, 255])),
                conditions: make_slot_conditions(grp, n_fix, &[]),
            });
        }

        // 6. Catch-all Greater Affixes (Cyan)
        rules.push(Rule {
            name: format!("{}+ Greater Affix", opts.min_ga),
            enabled: true,
            visibility: Visibility::Recolor as i32,
            color: Some(rgb_to_argb([0, 255, 255])),
            conditions: vec![Condition {
                r#type: ConditionType::GreaterAffixCheck as i32,
                params1: vec![],
                params2: vec![],
                value1: Some(opts.min_ga.clamp(1, 4)),
                value2: None,
                value3: Some(1),
            }],
        });

        // 7. Keep Uniques / Mythics (Show)
        let mut keep_conds = vec![Condition {
            r#type: ConditionType::ItemRarityMatch as i32,
            params1: vec![],
            params2: vec![],
            value1: Some(rarity_mask::UNIQUE | rarity_mask::MYTHIC),
            value2: None,
            value3: None,
        }];
        if opts.ancestral_uniques {
            keep_conds.push(Condition {
                r#type: ConditionType::ItemProperties as i32,
                params1: vec![],
                params2: vec![],
                value1: Some(property_mask::ANCESTRAL),
                value2: None,
                value3: None,
            });
        }
        rules.push(Rule {
            name: if opts.ancestral_uniques {
                "Keep Ancestral Uniques".to_string()
            } else {
                "Keep Uniques & Mythics".to_string()
            },
            enabled: true,
            visibility: Visibility::Show as i32,
            color: None,
            conditions: keep_conds,
        });

        // 8. Hide Junk Gear (scoped to equipment types)
        if opts.hide_junk {
            let mut junk_mask =
                rarity_mask::COMMON | rarity_mask::MAGIC | rarity_mask::RARE | rarity_mask::LEGENDARY;
            if opts.ancestral_uniques {
                junk_mask |= rarity_mask::UNIQUE;
            }
            rules.push(Rule {
                name: "Hide Junk Gear".to_string(),
                enabled: true,
                visibility: Visibility::HideAll as i32,
                color: None,
                conditions: vec![
                    Condition {
                        r#type: ConditionType::ItemRarityMatch as i32,
                        params1: vec![],
                        params2: vec![],
                        value1: Some(junk_mask),
                        value2: None,
                        value3: None,
                    },
                    Condition {
                        r#type: ConditionType::ItemTypeMatch as i32,
                        params1: equipment_item_type_ids(),
                        params2: vec![],
                        value1: None,
                        value2: None,
                        value3: None,
                    },
                ],
            });
        }

        rules
    };

    // Fit within Diablo 4's 25-rule in-game limit by trimming BiS rules from the back if needed.
    let mut bis_indices: Vec<usize> = slot_groups
        .iter()
        .enumerate()
        .filter(|(_, g)| !g.ga_ids.is_empty())
        .map(|(i, _)| i)
        .collect();
    let mut dropped_bis = Vec::new();
    let mut rules = assemble(&bis_indices);
    while rules.len() > MAX_IN_GAME_RULES && !bis_indices.is_empty() {
        let removed = bis_indices.pop().unwrap();
        dropped_bis.push(slot_groups[removed].label.clone());
        rules = assemble(&bis_indices);
    }

    let filter_name: String = format!("{} - {}", planner.title, profile.name)
        .chars()
        .take(30)
        .collect();

    let rule_count = rules.len();
    let filter = Filter {
        name: filter_name,
        unknown1: rule_count as i32,
        unknown2: 1,
        rules,
    };

    let summary = ConversionSummary {
        profile_name: profile.name.clone(),
        rule_count,
        unique_count: unique_ids.len(),
        slot_group_count: slot_groups.len(),
        dropped_bis,
    };

    Ok((filter, summary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{decode_filter_code, encode_filter_code};

    #[test]
    fn parse_various_maxroll_inputs() {
        assert_eq!(
            parse_maxroll_input("https://maxroll.gg/d4/planner/abc12345#2").unwrap(),
            MaxrollTarget::PlannerId {
                id: "abc12345".to_string(),
                variant_index: Some(1),
            }
        );
        assert_eq!(
            parse_maxroll_input("xyz98765").unwrap(),
            MaxrollTarget::PlannerId {
                id: "xyz98765".to_string(),
                variant_index: None,
            }
        );
        assert_eq!(
            parse_maxroll_input("https://maxroll.gg/d4/build-guides/whirlwind-barbarian-guide")
                .unwrap(),
            MaxrollTarget::GuideUrl(
                "https://maxroll.gg/d4/build-guides/whirlwind-barbarian-guide".to_string()
            )
        );
    }

    #[test]
    fn convert_synthetic_maxroll_json_to_valid_d4_filter() {
        // SNO 1829554 = 0x001BEAB2 (Armor)
        let sample_json = r#"{
            "name": "Test Barb",
            "class": "barbarian",
            "data": "{\"activeProfile\":0,\"profiles\":[{\"name\":\"Endgame\",\"items\":{\"0\":1,\"1\":2}}],\"items\":{\"1\":{\"id\":\"Helm_Legendary_001\",\"explicits\":[{\"nid\":1829554,\"greater\":true}]},\"2\":{\"id\":\"Gloves_Unique_Generic_002\",\"explicits\":[]}}}"
        }"#;

        let planner = parse_maxroll_planner_json(sample_json, None).unwrap();
        let (filter, summary) =
            convert_profile_to_filter(&planner, 0, &MaxrollConvertOptions::default()).unwrap();

        assert!(summary.unique_count > 0);
        assert_eq!(summary.slot_group_count, 1);
        assert!(filter.rules.len() <= MAX_IN_GAME_RULES);

        let code = encode_filter_code(&filter);
        let decoded = decode_filter_code(&code).unwrap();
        assert_eq!(filter, decoded);
    }
}
