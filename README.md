# Miku D4 Filter

Desktop GUI tool written in pure **Rust** (`egui` / `eframe` + `wgpu`) for creating, editing, decoding, and converting **Diablo 4** official in-game Loot Filter share codes.

## Features
- **Official Diablo 4 Protobuf Codec**: Generates and decodes native Diablo 4 in-game Base64 + Protobuf loot filter codes (explicit zero fields, unpacked `fixed32` SNO IDs, exact rule count & version).
- **Visual Rule Editor**:
  - Manage up to 25 priority-ordered rules (enable/disable, reorder, duplicate, delete).
  - Visibility actions: `Show`, `Hide Text Label`, `Recolor` (RGB picker + D4 color presets), `Hide All`.
  - Conditions: Item Rarity, Item Power Range, Greater Affixes (GA), Ancestral Properties, Codex Upgrade, and categorized Item Types.
  - Preserves advanced conditions (`HasRequiredAffixes`, `HasOptionalAffixes`, `IsSpecificUnique`, `TalismanSetBonus`) when importing existing codes.
- **Maxroll → D4 Filter Converter**: Paste a Maxroll Planner URL, Build Guide URL, Planner ID, or raw JSON to automatically generate a ≤25-rule Diablo 4 filter.
- **Error Log Console**: Structured `[HH:MM:SS] [LEVEL] [CODE]` log viewer with clipboard copy and `.log` file export.
- **Built-in Updater**: Check GitHub Releases for newer versions and download/apply `.exe` updates.

## Build from Source
```powershell
cargo test
cargo build --release
```
The compiled executable will be at `target/release/d4-loot-filter-builder.exe`.
