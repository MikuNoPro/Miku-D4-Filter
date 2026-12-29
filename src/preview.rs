//! Realistic Diablo 4 Sanctuary Ground Drop Preview with vertical light beams,
//! Greater Affix star icons, and multi-item loot pile comparison.

use eframe::egui;

use crate::data::resolve_sno_name;
use crate::proto::{
    argb_to_rgb, property_mask, rarity_mask, ConditionType, Filter, Rule, Visibility,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewMode {
    CurrentRule,
    MultiDropComparison,
}

struct SampleDrop {
    name: &'static str,
    rarity_bit: i32,
    default_rgb: [u8; 3],
    item_power: i32,
    ga_count: i32,
    is_ancestral: bool,
    is_codex_upgrade: bool,
    item_type_id: u32,
}

const SAMPLE_DROPS: &[SampleDrop] = &[
    SampleDrop {
        name: "Trace of Echoes",
        rarity_bit: rarity_mask::RARE,
        default_rgb: [190, 145, 255],
        item_power: 800,
        ga_count: 0,
        is_ancestral: false,
        is_codex_upgrade: false,
        item_type_id: 446851, // Quest
    },
    SampleDrop {
        name: "Harlequin Crest",
        rarity_bit: rarity_mask::MYTHIC,
        default_rgb: [195, 75, 255],
        item_power: 800,
        ga_count: 2,
        is_ancestral: true,
        is_codex_upgrade: false,
        item_type_id: 446830, // Helm
    },
    SampleDrop {
        name: "Ancestral Helm",
        rarity_bit: rarity_mask::LEGENDARY,
        default_rgb: [255, 140, 40],
        item_power: 800,
        ga_count: 3,
        is_ancestral: true,
        is_codex_upgrade: true,
        item_type_id: 446830, // Helm
    },
    SampleDrop {
        name: "Fists of Fate",
        rarity_bit: rarity_mask::UNIQUE,
        default_rgb: [218, 165, 110],
        item_power: 800,
        ga_count: 1,
        is_ancestral: true,
        is_codex_upgrade: false,
        item_type_id: 446833, // Gloves
    },
    SampleDrop {
        name: "Rusty Rare Sword",
        rarity_bit: rarity_mask::RARE,
        default_rgb: [255, 235, 90],
        item_power: 720,
        ga_count: 0,
        is_ancestral: false,
        is_codex_upgrade: false,
        item_type_id: 446796, // 1H Sword
    },
];

struct RenderedDrop {
    label: String,
    subtitle: String,
    ga_count: i32,
    visibility: Visibility,
    color: egui::Color32,
    has_beam: bool,
    disabled_rule: bool,
}

fn rule_matches_drop(rule: &Rule, drop: &SampleDrop) -> bool {
    if !rule.enabled {
        return false;
    }
    for cond in &rule.conditions {
        match ConditionType::try_from(cond.r#type) {
            Ok(ConditionType::ItemPowerRange) => {
                let min_p = cond.value1.unwrap_or(0);
                let max_p = cond.value2.unwrap_or(1000);
                if drop.item_power < min_p || (max_p > 0 && drop.item_power > max_p) {
                    return false;
                }
            }
            Ok(ConditionType::ItemRarityMatch) => {
                let mask = cond.value1.unwrap_or(0);
                if (mask & drop.rarity_bit) == 0 {
                    return false;
                }
            }
            Ok(ConditionType::ItemProperties) => {
                let mask = cond.value1.unwrap_or(0);
                let prop_bit = if drop.is_ancestral {
                    property_mask::ANCESTRAL
                } else {
                    property_mask::NONE
                };
                if (mask & prop_bit) == 0 {
                    return false;
                }
            }
            Ok(ConditionType::CodexUpgradeCheck) => {
                let required = cond.value3.unwrap_or(1) != 0;
                if required && !drop.is_codex_upgrade {
                    return false;
                }
            }
            Ok(ConditionType::GreaterAffixCheck) => {
                let min_ga = cond.value1.unwrap_or(1);
                if drop.ga_count < min_ga {
                    return false;
                }
            }
            Ok(ConditionType::ItemTypeMatch) => {
                if !cond.params1.is_empty() && !cond.params1.contains(&drop.item_type_id) {
                    return false;
                }
            }
            // Advanced affix/unique/set conditions cannot be simulated against generic sample drops
            _ => return false,
        }
    }
    true
}

fn evaluate_drop_against_filter(filter: &Filter, drop: &SampleDrop) -> RenderedDrop {
    let default_col =
        egui::Color32::from_rgb(drop.default_rgb[0], drop.default_rgb[1], drop.default_rgb[2]);
    let default_beam = matches!(
        drop.rarity_bit,
        rarity_mask::LEGENDARY | rarity_mask::UNIQUE | rarity_mask::MYTHIC
    ) || drop.item_type_id == 446851;

    for (idx, rule) in filter.rules.iter().enumerate() {
        if rule_matches_drop(rule, drop) {
            let vis = Visibility::try_from(rule.visibility).unwrap_or(Visibility::Show);
            let col = match vis {
                Visibility::Recolor => {
                    let [r, g, b] = argb_to_rgb(rule.color.unwrap_or(0xFFFFFFFF));
                    egui::Color32::from_rgb(r, g, b)
                }
                _ => default_col,
            };
            let rule_tag = format!("Khớp Rule #{}", idx + 1);
            return RenderedDrop {
                label: drop.name.to_string(),
                subtitle: rule_tag,
                ga_count: drop.ga_count,
                visibility: vis,
                color: col,
                has_beam: matches!(vis, Visibility::Recolor) || default_beam,
                disabled_rule: false,
            };
        }
    }

    RenderedDrop {
        label: drop.name.to_string(),
        subtitle: "Mặc định game".to_string(),
        ga_count: drop.ga_count,
        visibility: Visibility::Show,
        color: default_col,
        has_beam: default_beam,
        disabled_rule: false,
    }
}

fn build_drop_for_single_rule(rule: &Rule) -> RenderedDrop {
    let vis = Visibility::try_from(rule.visibility).unwrap_or(Visibility::Show);

    // Infer GA count, rarity color, and sample item type from the rule's own conditions.
    let mut ga_count = 0i32;
    let mut default_rgb = [255u8, 140, 40]; // Legendary orange default
    let mut sample_item = "Ancestral Helm".to_string();
    let mut is_ancestral = false;

    for cond in &rule.conditions {
        match ConditionType::try_from(cond.r#type) {
            Ok(ConditionType::GreaterAffixCheck) => {
                ga_count = cond.value1.unwrap_or(1).clamp(1, 4);
                is_ancestral = true;
            }
            Ok(ConditionType::ItemProperties) => {
                if (cond.value1.unwrap_or(0) & property_mask::ANCESTRAL) != 0 {
                    is_ancestral = true;
                }
            }
            Ok(ConditionType::ItemRarityMatch) => {
                let mask = cond.value1.unwrap_or(0);
                for &(bit, _, rgb) in rarity_mask::ALL.iter().rev() {
                    if (mask & bit) != 0 {
                        default_rgb = rgb;
                        break;
                    }
                }
            }
            Ok(ConditionType::ItemTypeMatch) => {
                if let Some(&first_id) = cond.params1.first() {
                    sample_item = resolve_sno_name(first_id);
                }
            }
            _ => {}
        }
    }

    let color = match vis {
        Visibility::Recolor => {
            let [r, g, b] = argb_to_rgb(rule.color.unwrap_or(0xFFFFFFFF));
            egui::Color32::from_rgb(r, g, b)
        }
        _ => egui::Color32::from_rgb(default_rgb[0], default_rgb[1], default_rgb[2]),
    };

    let display_name = if !rule.name.trim().is_empty() {
        rule.name.clone()
    } else if is_ancestral {
        format!("Ancestral {sample_item}")
    } else {
        sample_item
    };

    let subtitle = if !rule.enabled {
        "Rule đang TẮT".to_string()
    } else {
        match vis {
            Visibility::Show => "Hiện bình thường".to_string(),
            Visibility::Recolor => {
                let [r, g, b] = argb_to_rgb(rule.color.unwrap_or(0xFFFFFFFF));
                format!("Recolor #{r:02X}{g:02X}{b:02X}")
            }
            Visibility::HideTextLabel => "Ẩn nhãn chữ".to_string(),
            Visibility::HideAll => "Ẩn hoàn toàn".to_string(),
        }
    };

    RenderedDrop {
        label: display_name,
        subtitle,
        ga_count,
        visibility: vis,
        color,
        has_beam: rule.enabled && matches!(vis, Visibility::Show | Visibility::Recolor),
        disabled_rule: !rule.enabled,
    }
}

/// Draw the Sanctuary Ground Drop Preview panel with mode toggle, light beams, and GA stars.
pub fn draw_sanctuary_preview(
    ui: &mut egui::Ui,
    filter: &Filter,
    selected_rule: &Rule,
    mode: &mut PreviewMode,
) {
    egui::Frame::none()
        .fill(egui::Color32::from_rgb(16, 16, 21))
        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(58, 52, 46)))
        .rounding(8.0)
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("✨ Xem trước rớt đồ (Sanctuary Preview)")
                        .color(egui::Color32::from_rgb(235, 190, 110))
                        .strong(),
                );
                ui.separator();
                ui.selectable_value(mode, PreviewMode::CurrentRule, "🎯 Rule đang chọn");
                ui.selectable_value(
                    mode,
                    PreviewMode::MultiDropComparison,
                    "⚔ So sánh 5 món rớt cùng lúc",
                );
            });

            ui.add_space(6.0);

            let drops: Vec<RenderedDrop> = match *mode {
                PreviewMode::CurrentRule => vec![build_drop_for_single_rule(selected_rule)],
                PreviewMode::MultiDropComparison => SAMPLE_DROPS
                    .iter()
                    .map(|d| evaluate_drop_against_filter(filter, d))
                    .collect(),
            };

            let canvas_height = 132.0_f32;
            let desired = egui::vec2(ui.available_width().max(320.0), canvas_height);
            let (rect, _resp) = ui.allocate_exact_size(desired, egui::Sense::hover());
            let painter = ui.painter_at(rect);

            // Dark Sanctuary floor gradient bands
            painter.rect_filled(rect, 6.0, egui::Color32::from_rgb(9, 10, 14));
            let floor_rect = egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.bottom() - 34.0),
                rect.max,
            );
            painter.rect_filled(floor_rect, 0.0, egui::Color32::from_rgb(15, 14, 18));
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 8.0, rect.bottom() - 34.0),
                    egui::pos2(rect.right() - 8.0, rect.bottom() - 34.0),
                ],
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(38, 34, 34)),
            );

            let count = drops.len().max(1);
            let slot_w = rect.width() / count as f32;

            for (i, drop) in drops.iter().enumerate() {
                let cx = rect.left() + slot_w * (i as f32 + 0.5);
                let ground_y = rect.bottom() - 22.0;

                // 1. Vertical Light Beam + ground halo for visible items
                if drop.has_beam && !drop.disabled_rule {
                    let c = drop.color;
                    let layers: &[(f32, u8)] = &[
                        (26.0, 18),
                        (14.0, 38),
                        (6.0, 85),
                        (2.0, 175),
                    ];
                    for &(half_w, alpha) in layers {
                        let beam_col = egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha);
                        let beam_rect = egui::Rect::from_min_max(
                            egui::pos2(cx - half_w, rect.top() + 4.0),
                            egui::pos2(cx + half_w, ground_y),
                        );
                        painter.rect_filled(beam_rect, 2.0, beam_col);
                    }
                    // Ground impact glow
                    painter.circle_filled(
                        egui::pos2(cx, ground_y),
                        10.0,
                        egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 65),
                    );
                    painter.circle_filled(
                        egui::pos2(cx, ground_y),
                        3.5,
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 200),
                    );
                } else {
                    // Dim dot on ground for hidden items
                    painter.circle_filled(
                        egui::pos2(cx, ground_y),
                        3.0,
                        egui::Color32::from_rgb(55, 55, 62),
                    );
                }

                // 2. Diablo 4 Ground Drop Label Pill
                let stars = if drop.ga_count > 0 {
                    format!(" {}", "✦".repeat(drop.ga_count.clamp(1, 4) as usize))
                } else {
                    String::new()
                };

                let (plate_fill, plate_border, text_col, display_text) = if drop.disabled_rule {
                    (
                        egui::Color32::from_rgba_unmultiplied(24, 24, 28, 220),
                        egui::Color32::from_rgb(75, 75, 85),
                        egui::Color32::from_rgb(130, 130, 140),
                        format!("(TẮT) {}", drop.label),
                    )
                } else {
                    match drop.visibility {
                        Visibility::HideAll => (
                            egui::Color32::from_rgba_unmultiplied(22, 16, 18, 170),
                            egui::Color32::from_rgb(120, 50, 50),
                            egui::Color32::from_rgb(140, 85, 85),
                            format!("🚫 {}", drop.label),
                        ),
                        Visibility::HideTextLabel => (
                            egui::Color32::from_rgba_unmultiplied(20, 20, 26, 150),
                            egui::Color32::from_rgb(85, 85, 100),
                            egui::Color32::from_rgb(145, 145, 160),
                            format!("◌ {}", drop.label),
                        ),
                        Visibility::Show | Visibility::Recolor => (
                            egui::Color32::from_rgba_unmultiplied(12, 11, 15, 235),
                            drop.color,
                            drop.color,
                            drop.label.clone(),
                        ),
                    }
                };

                let font_size = if count == 1 { 14.0 } else { 11.5 };
                let label_galley = painter.layout_no_wrap(
                    display_text,
                    egui::FontId::proportional(font_size),
                    text_col,
                );
                let star_galley = if !stars.is_empty() && !matches!(drop.visibility, Visibility::HideAll) {
                    Some(painter.layout_no_wrap(
                        stars,
                        egui::FontId::proportional(font_size),
                        egui::Color32::from_rgb(255, 65, 65),
                    ))
                } else {
                    None
                };

                let total_text_w = label_galley.size().x
                    + star_galley.as_ref().map(|g| g.size().x).unwrap_or(0.0);
                let pad_x = 8.0_f32;
                let pad_y = 4.0_f32;
                let max_plate_w = (slot_w - 10.0).max(80.0);
                let plate_w = (total_text_w + pad_x * 2.0).min(max_plate_w);
                let plate_h = label_galley.size().y + pad_y * 2.0;

                // Stagger vertical height slightly in multi-drop mode so labels feel like a loot pile
                let stagger_y = if count > 1 && i % 2 == 1 { -18.0 } else { 0.0 };
                let plate_center_y = rect.center().y - 6.0 + stagger_y;
                let plate_rect = egui::Rect::from_center_size(
                    egui::pos2(cx, plate_center_y),
                    egui::vec2(plate_w, plate_h),
                );

                painter.rect(
                    plate_rect,
                    3.0,
                    plate_fill,
                    egui::Stroke::new(1.2_f32, plate_border),
                );

                let text_start_x = plate_rect.center().x - total_text_w * 0.5;
                let text_y = plate_rect.center().y - label_galley.size().y * 0.5;
                let label_w = label_galley.size().x;
                painter.galley(egui::pos2(text_start_x, text_y), label_galley, text_col);
                if let Some(sg) = star_galley {
                    painter.galley(
                        egui::pos2(text_start_x + label_w, text_y),
                        sg,
                        egui::Color32::from_rgb(255, 65, 65),
                    );
                }

                // Subtitle tag below ground line
                let sub_galley = painter.layout_no_wrap(
                    drop.subtitle.clone(),
                    egui::FontId::proportional(10.0),
                    egui::Color32::from_rgb(150, 150, 165),
                );
                painter.galley(
                    egui::pos2(cx - sub_galley.size().x * 0.5, rect.bottom() - 14.0),
                    sub_galley,
                    egui::Color32::from_rgb(150, 150, 165),
                );
            }
        });
}
