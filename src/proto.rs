//! Protobuf definitions matching Diablo 4's official in-game Loot Filter format.
//!
//! Schema reference: `diablo4-loot-filter.proto` (Base64-encoded Protobuf).

/// Top-level message for Diablo 4 loot filter share codes.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Filter {
    /// The list of rules in the filter (in-game limit is 25 rules, evaluated top to bottom).
    #[prost(message, repeated, tag = "1")]
    pub rules: Vec<Rule>,

    /// The name of the filter as shown in the in-game UI.
    #[prost(string, tag = "2")]
    pub name: String,

    /// Format/version field (observed as 3 in-game).
    #[prost(int32, tag = "3")]
    pub unknown1: i32,

    /// Format/version field (observed as 3 in-game).
    #[prost(int32, tag = "4")]
    pub unknown2: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, prost::Enumeration)]
#[repr(i32)]
pub enum Visibility {
    Show = 0,
    HideTextLabel = 1,
    Recolor = 2,
    HideAll = 3,
}

impl Visibility {
    pub const ALL: [Visibility; 4] = [
        Visibility::Show,
        Visibility::HideTextLabel,
        Visibility::Recolor,
        Visibility::HideAll,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Visibility::Show => "Show (Hiện bình thường)",
            Visibility::HideTextLabel => "Hide Text Label (Ẩn nhãn chữ)",
            Visibility::Recolor => "Recolor (Đổi màu nổi bật)",
            Visibility::HideAll => "Hide All (Ẩn hoàn toàn)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Visibility::Show => "SHOW",
            Visibility::HideTextLabel => "HIDE LABEL",
            Visibility::Recolor => "RECOLOR",
            Visibility::HideAll => "HIDE ALL",
        }
    }
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Rule {
    /// The display name of the rule as shown in the in-game UI.
    #[prost(string, tag = "1")]
    pub name: String,

    /// The visibility action of this rule (`Visibility` enum).
    #[prost(enumeration = "Visibility", tag = "2")]
    pub visibility: i32,

    /// Color as ARGB (`0xFFRRGGBB`, highest byte is always `0xFF`).
    #[prost(fixed32, optional, tag = "3")]
    pub color: Option<u32>,

    /// The list of conditions in the rule (in-game UI allows at most one per `ConditionType`).
    #[prost(message, repeated, tag = "4")]
    pub conditions: Vec<Condition>,

    /// Whether the rule is enabled.
    #[prost(bool, tag = "5")]
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, prost::Enumeration)]
#[repr(i32)]
pub enum ConditionType {
    ItemPowerRange = 0,
    ItemRarityMatch = 1,
    ItemProperties = 2,
    CodexUpgradeCheck = 3,
    GreaterAffixCheck = 4,
    ItemTypeMatch = 5,
    HasRequiredAffixes = 6,
    HasOptionalAffixes = 7,
    IsSpecificUnique = 8,
    TalismanSetBonus = 9,
}

impl ConditionType {
    pub fn label(self) -> &'static str {
        match self {
            ConditionType::ItemPowerRange => "Item Power Range",
            ConditionType::ItemRarityMatch => "Item Rarity",
            ConditionType::ItemProperties => "Item Properties (Ancestral)",
            ConditionType::CodexUpgradeCheck => "Codex Upgrade",
            ConditionType::GreaterAffixCheck => "Greater Affixes (GA)",
            ConditionType::ItemTypeMatch => "Item Type",
            ConditionType::HasRequiredAffixes => "Has Required Affixes",
            ConditionType::HasOptionalAffixes => "Has Optional Affixes",
            ConditionType::IsSpecificUnique => "Specific Unique",
            ConditionType::TalismanSetBonus => "Talisman Set Bonus",
        }
    }
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct Condition {
    /// Condition type (`ConditionType` enum).
    #[prost(enumeration = "ConditionType", tag = "1")]
    pub r#type: i32,

    /// Primary SNO ID list (item types, affixes, uniques, set IDs).
    /// Diablo 4 uses unpacked fixed32 (`0x15`) rather than proto3 packed (`0x12`).
    #[prost(fixed32, repeated, packed = "false", tag = "2")]
    pub params1: Vec<u32>,

    /// Paired SNO ID list (greater affixes, set item pairs).
    #[prost(message, repeated, tag = "3")]
    pub params2: Vec<ConditionParameter>,

    /// Meaning depends on `type` (min power, rarity bitmask, property bitmask, GA count, etc.).
    #[prost(int32, optional, tag = "4")]
    pub value1: Option<i32>,

    /// Meaning depends on `type` (max power).
    #[prost(int32, optional, tag = "5")]
    pub value2: Option<i32>,

    /// Meaning depends on `type` (codex upgrade enabled, GA flag = 1).
    #[prost(int32, optional, tag = "6")]
    pub value3: Option<i32>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct ConditionParameter {
    #[prost(fixed32, tag = "1")]
    pub value1: u32,
    #[prost(fixed32, tag = "2")]
    pub value2: u32,
}

/// Bitmask constants for `ConditionType::ItemRarityMatch` (`value1`).
pub mod rarity_mask {
    pub const COMMON: i32 = 1;
    pub const MAGIC: i32 = 2;
    pub const RARE: i32 = 4;
    pub const LEGENDARY: i32 = 8;
    pub const UNIQUE: i32 = 16;
    pub const MYTHIC: i32 = 32;
    pub const TALISMAN_SET: i32 = 64;

    pub const ALL: [(i32, &str, [u8; 3]); 7] = [
        (COMMON, "Common", [210, 210, 210]),
        (MAGIC, "Magic", [105, 145, 255]),
        (RARE, "Rare", [255, 235, 90]),
        (LEGENDARY, "Legendary", [255, 140, 40]),
        (UNIQUE, "Unique", [218, 165, 110]),
        (MYTHIC, "Mythic Unique", [195, 90, 255]),
        (TALISMAN_SET, "Talisman Set", [70, 220, 110]),
    ];
}

/// Bitmask constants for `ConditionType::ItemProperties` (`value1`).
pub mod property_mask {
    pub const NONE: i32 = 1;
    pub const ANCESTRAL: i32 = 4;
}

/// Convert ARGB `u32` (`0xFFRRGGBB`) to `[r, g, b]`.
pub fn argb_to_rgb(argb: u32) -> [u8; 3] {
    [
        ((argb >> 16) & 0xFF) as u8,
        ((argb >> 8) & 0xFF) as u8,
        (argb & 0xFF) as u8,
    ]
}

/// Convert `[r, g, b]` to ARGB `u32` (`0xFFRRGGBB`).
pub fn rgb_to_argb(rgb: [u8; 3]) -> u32 {
    0xFF00_0000 | ((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | (rgb[2] as u32)
}
