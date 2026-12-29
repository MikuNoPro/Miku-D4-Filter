//! Diablo 4 SNO ID catalog for Item Types and general SNO name lookup.

use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemCategory {
    Armor,
    Jewelry,
    OneHandWeapon,
    TwoHandWeapon,
    Offhand,
    Other,
}

impl ItemCategory {
    pub const ALL: [ItemCategory; 6] = [
        ItemCategory::Armor,
        ItemCategory::Jewelry,
        ItemCategory::OneHandWeapon,
        ItemCategory::TwoHandWeapon,
        ItemCategory::Offhand,
        ItemCategory::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ItemCategory::Armor => "Armor (Giáp)",
            ItemCategory::Jewelry => "Jewelry (Trang sức)",
            ItemCategory::OneHandWeapon => "1H Weapons (Vũ khí 1 tay)",
            ItemCategory::TwoHandWeapon => "2H Weapons (Vũ khí 2 tay)",
            ItemCategory::Offhand => "Offhand (Tay phụ)",
            ItemCategory::Other => "Other / Consumables (Khác)",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ItemTypeEntry {
    pub id: u32,
    pub name: &'static str,
    pub category: ItemCategory,
}

/// Known Diablo 4 Item Type SNO IDs used in `ConditionType::ItemTypeMatch`.
pub const ITEM_TYPES: &[ItemTypeEntry] = &[
    // Armor
    ItemTypeEntry { id: 446830, name: "Helm", category: ItemCategory::Armor },
    ItemTypeEntry { id: 446829, name: "Chest Armor", category: ItemCategory::Armor },
    ItemTypeEntry { id: 446833, name: "Gloves", category: ItemCategory::Armor },
    ItemTypeEntry { id: 446831, name: "Pants (Legs)", category: ItemCategory::Armor },
    ItemTypeEntry { id: 446832, name: "Boots", category: ItemCategory::Armor },
    // Jewelry
    ItemTypeEntry { id: 446837, name: "Amulet", category: ItemCategory::Jewelry },
    ItemTypeEntry { id: 446836, name: "Ring", category: ItemCategory::Jewelry },
    ItemTypeEntry { id: 2288901, name: "Charm", category: ItemCategory::Jewelry },
    // 1H Weapons
    ItemTypeEntry { id: 446801, name: "1H Axe", category: ItemCategory::OneHandWeapon },
    ItemTypeEntry { id: 446796, name: "1H Sword", category: ItemCategory::OneHandWeapon },
    ItemTypeEntry { id: 446778, name: "1H Mace", category: ItemCategory::OneHandWeapon },
    ItemTypeEntry { id: 446809, name: "Dagger", category: ItemCategory::OneHandWeapon },
    ItemTypeEntry { id: 446804, name: "1H Scythe", category: ItemCategory::OneHandWeapon },
    ItemTypeEntry { id: 446819, name: "Wand", category: ItemCategory::OneHandWeapon },
    ItemTypeEntry { id: 2312856, name: "Flail", category: ItemCategory::OneHandWeapon },
    // 2H Weapons
    ItemTypeEntry { id: 446802, name: "2H Axe", category: ItemCategory::TwoHandWeapon },
    ItemTypeEntry { id: 446799, name: "2H Sword", category: ItemCategory::TwoHandWeapon },
    ItemTypeEntry { id: 446788, name: "2H Mace", category: ItemCategory::TwoHandWeapon },
    ItemTypeEntry { id: 446813, name: "Polearm", category: ItemCategory::TwoHandWeapon },
    ItemTypeEntry { id: 446803, name: "Staff", category: ItemCategory::TwoHandWeapon },
    ItemTypeEntry { id: 446805, name: "2H Scythe", category: ItemCategory::TwoHandWeapon },
    ItemTypeEntry { id: 446823, name: "Bow", category: ItemCategory::TwoHandWeapon },
    ItemTypeEntry { id: 446825, name: "Crossbow", category: ItemCategory::TwoHandWeapon },
    ItemTypeEntry { id: 1462897, name: "Glaive", category: ItemCategory::TwoHandWeapon },
    ItemTypeEntry { id: 1495597, name: "Quarterstaff", category: ItemCategory::TwoHandWeapon },
    // Offhand
    ItemTypeEntry { id: 446834, name: "Shield", category: ItemCategory::Offhand },
    ItemTypeEntry { id: 446826, name: "Focus", category: ItemCategory::Offhand },
    ItemTypeEntry { id: 446827, name: "Totem", category: ItemCategory::Offhand },
    // Other / Keys & Quest
    ItemTypeEntry { id: 446851, name: "Quest (Trace of Echoes / Quest)", category: ItemCategory::Other },
    ItemTypeEntry { id: 446859, name: "Dungeon Key (Sigil / Key)", category: ItemCategory::Other },
    ItemTypeEntry { id: 446847, name: "Collectible", category: ItemCategory::Other },
    ItemTypeEntry { id: 446843, name: "Consumable", category: ItemCategory::Other },
    ItemTypeEntry { id: 446858, name: "Demon Scroll", category: ItemCategory::Other },
    ItemTypeEntry { id: 446839, name: "Gem", category: ItemCategory::Other },
    ItemTypeEntry { id: 446840, name: "Rune", category: ItemCategory::Other },
    ItemTypeEntry { id: 446841, name: "Rune of Ritual", category: ItemCategory::Other },
    ItemTypeEntry { id: 446842, name: "Rune of Invocation", category: ItemCategory::Other },
    ItemTypeEntry { id: 446860, name: "Elixir", category: ItemCategory::Other },
];

static SNO_NAMES: OnceLock<HashMap<u32, String>> = OnceLock::new();

fn sno_map() -> &'static HashMap<u32, String> {
    SNO_NAMES.get_or_init(|| {
        let raw = include_str!("../assets/names.json");
        let parsed: HashMap<String, String> = serde_json::from_str(raw).unwrap_or_default();
        parsed
            .into_iter()
            .filter_map(|(k, v)| k.parse::<u32>().ok().map(|id| (id, v)))
            .collect()
    })
}

/// Resolve an SNO ID (Item Type, Affix, Unique, or Talisman Set) to a human-readable label.
pub fn resolve_sno_name(id: u32) -> String {
    if let Some(entry) = ITEM_TYPES.iter().find(|e| e.id == id) {
        return entry.name.to_string();
    }
    if let Some(name) = sno_map().get(&id) {
        return name.clone();
    }
    format!("SNO #{}", id)
}

/// Preset highlight colors commonly used in Diablo 4 loot filters.
pub const COLOR_PRESETS: &[(&str, [u8; 3])] = &[
    ("Mythic Purple", [195, 75, 255]),
    ("Unique Gold", [235, 180, 95]),
    ("Ancestral Red", [255, 70, 70]),
    ("Emerald Green", [65, 225, 115]),
    ("Cyan Beam", [55, 220, 255]),
    ("Bright Yellow", [255, 235, 65]),
    ("Hot Pink", [255, 95, 195]),
    ("White", [245, 245, 245]),
];
