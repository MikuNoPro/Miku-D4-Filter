//! Desktop GUI application built with `eframe` / `egui`.

use std::sync::mpsc;

use eframe::egui;

use crate::codec::{
    decode_filter_code, encode_filter_code, format_filter_report, starter_filter,
    summarize_condition, trace_of_echoes_rule, MAX_IN_GAME_RULES,
};
use crate::data::{ItemCategory, COLOR_PRESETS, ITEM_TYPES};
use crate::logger::{ErrorLogger, LogLevel};
use crate::maxroll::{
    convert_profile_to_filter, fetch_maxroll_planner, MaxrollConvertOptions, MaxrollPlanner,
};
use crate::preview::{draw_sanctuary_preview, PreviewMode};
use crate::profiles::{
    delete_profile, list_profiles, load_profile, save_profile, BuiltinPreset,
};
use crate::proto::{
    argb_to_rgb, property_mask, rarity_mask, rgb_to_argb, Condition, ConditionType, Filter, Rule,
    Visibility,
};
use crate::updater::{
    check_latest_release, download_and_schedule_replace, ReleaseInfo, UpdaterConfig,
    CURRENT_VERSION,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Export,
    ImportDecode,
    MaxrollImport,
    ReadableReport,
    ErrorLog,
}

pub struct D4FilterApp {
    filter: Filter,
    undo_stack: Vec<Filter>,
    selected_rule: Option<usize>,
    preview_mode: PreviewMode,
    rule_search: String,
    item_type_search: String,
    saved_profiles: Vec<String>,
    selected_profile: Option<String>,
    import_input: String,
    maxroll_input: String,
    maxroll_planner: Option<MaxrollPlanner>,
    maxroll_selected_profile: usize,
    maxroll_opts: MaxrollConvertOptions,
    maxroll_rx: Option<mpsc::Receiver<Result<MaxrollPlanner, String>>>,
    logger: ErrorLogger,
    log_errors_only: bool,
    show_updater_window: bool,
    updater_cfg: UpdaterConfig,
    update_check_rx: Option<mpsc::Receiver<Result<ReleaseInfo, (String, String)>>>,
    update_dl_rx: Option<mpsc::Receiver<Result<std::path::PathBuf, (String, String)>>>,
    latest_release: Option<ReleaseInfo>,
    bottom_tab: BottomTab,
    status_msg: Option<(String, bool)>, // (message, is_error)
}

impl D4FilterApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_fonts_and_style(&cc.egui_ctx);
        let filter = starter_filter();
        let saved_profiles = list_profiles();
        let mut logger = ErrorLogger::new(300);
        logger.info(
            "APP-START",
            format!("Khởi động Miku D4 Filter v{CURRENT_VERSION} (renderer: wgpu)."),
        );
        Self {
            selected_rule: if filter.rules.is_empty() { None } else { Some(0) },
            filter,
            undo_stack: Vec::new(),
            preview_mode: PreviewMode::MultiDropComparison,
            rule_search: String::new(),
            item_type_search: String::new(),
            saved_profiles,
            selected_profile: None,
            import_input: String::new(),
            maxroll_input: String::new(),
            maxroll_planner: None,
            maxroll_selected_profile: 0,
            maxroll_opts: MaxrollConvertOptions::default(),
            maxroll_rx: None,
            logger,
            log_errors_only: false,
            show_updater_window: false,
            updater_cfg: UpdaterConfig::load(),
            update_check_rx: None,
            update_dl_rx: None,
            latest_release: None,
            bottom_tab: BottomTab::Export,
            status_msg: None,
        }
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= 30 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.filter.clone());
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo_stack.pop() {
            self.filter = prev;
            self.selected_rule = if self.filter.rules.is_empty() {
                None
            } else {
                Some(
                    self.selected_rule
                        .unwrap_or(0)
                        .min(self.filter.rules.len() - 1),
                )
            };
            self.set_status("Đã hoàn tác (Undo) thao tác gần nhất.", false);
        }
    }

    fn save_current_profile(&mut self) {
        match save_profile(&self.filter) {
            Ok((stem, path)) => {
                self.saved_profiles = list_profiles();
                self.selected_profile = Some(stem.clone());
                let msg = format!("Đã lưu profile \"{stem}\" tại {}", path.display());
                self.logger.info("PROF-SAVE", msg.clone());
                self.set_status(msg, false);
            }
            Err(err) => {
                self.logger.error("ERR-PROF-SAVE", err.clone());
                self.set_status(err, true);
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let undo_pressed = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z));
        let save_pressed = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S));
        let new_pressed = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::N));

        if undo_pressed {
            self.undo();
        } else if save_pressed {
            self.save_current_profile();
        } else if new_pressed {
            self.add_new_rule();
        }
    }

    fn start_update_check(&mut self, ctx: &egui::Context) {
        if let Err(err) = self.updater_cfg.save() {
            self.logger.warn("WARN-UPD-CFG", err);
        }
        let repo = self.updater_cfg.github_repo.clone();
        let (tx, rx) = mpsc::channel();
        let repaint_ctx = ctx.clone();
        self.update_check_rx = Some(rx);
        self.latest_release = None;
        self.logger
            .info("UPD-CHECK", format!("Đang kiểm tra bản cập nhật từ GitHub ({repo})..."));
        self.set_status("Đang kiểm tra bản cập nhật...", false);

        std::thread::spawn(move || {
            let res = check_latest_release(&repo);
            let _ = tx.send(res);
            repaint_ctx.request_repaint();
        });
    }

    fn start_update_download(&mut self, ctx: &egui::Context, url: String) {
        let (tx, rx) = mpsc::channel();
        let repaint_ctx = ctx.clone();
        self.update_dl_rx = Some(rx);
        self.logger
            .info("UPD-DL", format!("Đang tải bản cập nhật mới từ {url}..."));
        self.set_status("Đang tải file .exe cập nhật...", false);

        std::thread::spawn(move || {
            let res = download_and_schedule_replace(&url);
            let _ = tx.send(res);
            repaint_ctx.request_repaint();
        });
    }

    fn poll_updater(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.update_check_rx {
            match rx.try_recv() {
                Ok(Ok(rel)) => {
                    self.update_check_rx = None;
                    if rel.is_newer {
                        let msg = format!(
                            "Đã tìm thấy phiên bản mới: {} (hiện tại: v{CURRENT_VERSION}).",
                            rel.tag_name
                        );
                        self.logger.info("UPD-FOUND", msg.clone());
                        self.set_status(msg, false);
                    } else {
                        let msg = format!(
                            "Bạn đang dùng phiên bản mới nhất (v{CURRENT_VERSION}, release mới nhất: {}).",
                            rel.tag_name
                        );
                        self.logger.info("UPD-LATEST", msg.clone());
                        self.set_status(msg, false);
                    }
                    self.latest_release = Some(rel);
                }
                Ok(Err((code, msg))) => {
                    self.update_check_rx = None;
                    self.logger.error(code, msg.clone());
                    self.set_status(msg, true);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_check_rx = None;
                    self.logger
                        .error("ERR-UPD-THREAD", "Tiến trình kiểm tra cập nhật bị ngắt.");
                }
            }
        }

        if let Some(rx) = &self.update_dl_rx {
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    self.update_dl_rx = None;
                    self.logger.info(
                        "UPD-APPLY",
                        format!(
                            "Đã tải bản mới về {}. Ứng dụng sẽ tự đóng và khởi động lại.",
                            path.display()
                        ),
                    );
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Ok(Err((code, msg))) => {
                    self.update_dl_rx = None;
                    self.logger.error(code, msg.clone());
                    self.set_status(msg, true);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_dl_rx = None;
                    self.logger
                        .error("ERR-UPD-THREAD", "Tiến trình tải cập nhật bị ngắt.");
                }
            }
        }
    }

    fn start_maxroll_fetch(&mut self, ctx: &egui::Context) {
        let input = self.maxroll_input.clone();
        let (tx, rx) = mpsc::channel();
        let repaint_ctx = ctx.clone();
        self.maxroll_rx = Some(rx);
        self.set_status("Đang tải dữ liệu build từ Maxroll...", false);

        std::thread::spawn(move || {
            let result = fetch_maxroll_planner(&input);
            let _ = tx.send(result);
            repaint_ctx.request_repaint();
        });
    }

    fn poll_maxroll_fetch(&mut self) {
        let Some(rx) = &self.maxroll_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(planner)) => {
                let default_idx = planner.active_profile;
                let profile_count = planner.profiles.len();
                let title = planner.title.clone();
                self.maxroll_selected_profile = default_idx;
                self.maxroll_planner = Some(planner);
                self.maxroll_rx = None;

                // Automatically convert the active profile right away.
                self.apply_maxroll_conversion(&title, profile_count);
            }
            Ok(Err(err)) => {
                self.maxroll_rx = None;
                self.logger.error("ERR-MAXROLL-FETCH", err.clone());
                self.set_status(err, true);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.maxroll_rx = None;
                let msg = "Tác vụ tải Maxroll bị ngắt đột ngột.".to_string();
                self.logger.error("ERR-MAXROLL-THREAD", msg.clone());
                self.set_status(msg, true);
            }
        }
    }

    fn apply_maxroll_conversion(&mut self, title: &str, profile_count: usize) {
        let Some(planner) = &self.maxroll_planner else {
            return;
        };
        match convert_profile_to_filter(planner, self.maxroll_selected_profile, &self.maxroll_opts) {
            Ok((filter, summary)) => {
                self.selected_rule = if filter.rules.is_empty() { None } else { Some(0) };
                self.filter = filter;
                let mut msg = format!(
                    "Đã chuyển Maxroll \"{title}\" ({}) → {} rules ({} Uniques, {} nhóm slot, {profile_count} variants).",
                    summary.profile_name,
                    summary.rule_count,
                    summary.unique_count,
                    summary.slot_group_count
                );
                if !summary.dropped_bis.is_empty() {
                    msg.push_str(&format!(
                        " Đã rút gọn BiS ({}) để giữ ≤25 rules.",
                        summary.dropped_bis.join(", ")
                    ));
                }
                self.logger.info("MAXROLL-OK", msg.clone());
                self.set_status(msg, false);
            }
            Err(err) => {
                self.logger.error("ERR-MAXROLL-CONV", err.clone());
                self.set_status(err, true);
            }
        }
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_msg = Some((msg.into(), is_error));
    }

    fn add_new_rule(&mut self) {
        self.push_undo();
        let next_idx = self.filter.rules.len() + 1;
        self.filter.rules.push(Rule {
            name: format!("Rule #{}", next_idx),
            enabled: true,
            visibility: Visibility::Recolor as i32,
            color: Some(0xFF37DCFF),
            conditions: vec![],
        });
        self.selected_rule = Some(self.filter.rules.len() - 1);
    }

    fn draw_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bar")
            .frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(12.0, 6.0)))
            .show(ctx, |ui| {
                // Row 1: Title, Filter Name, Quick Copy, Undo, Update
                ui.horizontal_wrapped(|ui| {
                    ui.heading(
                        egui::RichText::new("⚔ Miku D4 Filter")
                            .color(egui::Color32::from_rgb(235, 185, 100))
                            .strong(),
                    );
                    ui.separator();

                    ui.label("Tên Filter:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter.name)
                            .desired_width(190.0)
                            .hint_text("Nhập tên bộ lọc..."),
                    );

                    let count = self.filter.rules.len();
                    let count_color = if count > MAX_IN_GAME_RULES {
                        egui::Color32::from_rgb(255, 90, 90)
                    } else if count == MAX_IN_GAME_RULES {
                        egui::Color32::from_rgb(255, 200, 80)
                    } else {
                        egui::Color32::from_rgb(150, 220, 150)
                    };
                    ui.label(
                        egui::RichText::new(format!("{count} / {MAX_IN_GAME_RULES} rules"))
                            .color(count_color)
                            .strong(),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(format!("🔄 Cập nhật (v{CURRENT_VERSION})"))
                            .on_hover_text("Kiểm tra và tải phiên bản mới từ GitHub Releases")
                            .clicked()
                        {
                            self.show_updater_window = true;
                        }
                        if ui
                            .button("📋 Copy Code D4")
                            .on_hover_text("Copy ngay mã Import Diablo 4 vào clipboard")
                            .clicked()
                        {
                            let code = encode_filter_code(&self.filter);
                            let len = code.len();
                            ui.output_mut(|o| o.copied_text = code);
                            self.set_status(
                                format!("Đã copy mã Import Diablo 4 ({len} ký tự) vào clipboard!"),
                                false,
                            );
                        }
                        let can_undo = !self.undo_stack.is_empty();
                        if ui
                            .add_enabled(
                                can_undo,
                                egui::Button::new(format!("↩ Undo ({})", self.undo_stack.len())),
                            )
                            .on_hover_text("Hoàn tác thao tác gần nhất (Ctrl+Z)")
                            .clicked()
                        {
                            self.undo();
                        }
                    });
                });

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);

                // Row 2: Local Profiles, Quick Presets, Maxroll, Clear
                ui.horizontal_wrapped(|ui| {
                    ui.label("📁 Profile:");
                    let current_prof = self
                        .selected_profile
                        .as_deref()
                        .unwrap_or("-- Chọn Profile đã lưu --");
                    let mut profile_to_load: Option<String> = None;
                    egui::ComboBox::from_id_salt("saved_profiles_combo")
                        .selected_text(current_prof)
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            if self.saved_profiles.is_empty() {
                                ui.label(egui::RichText::new("(Chưa có profile nào)").weak());
                            } else {
                                for name in &self.saved_profiles {
                                    let is_sel = self.selected_profile.as_deref() == Some(name.as_str());
                                    if ui.selectable_label(is_sel, name).clicked() {
                                        profile_to_load = Some(name.clone());
                                    }
                                }
                            }
                        });
                    if let Some(stem) = profile_to_load {
                        match load_profile(&stem) {
                            Ok(loaded) => {
                                self.push_undo();
                                self.selected_rule = if loaded.rules.is_empty() { None } else { Some(0) };
                                self.filter = loaded;
                                self.selected_profile = Some(stem.clone());
                                let msg = format!("Đã mở profile \"{stem}\".");
                                self.logger.info("PROF-LOAD", msg.clone());
                                self.set_status(msg, false);
                            }
                            Err(err) => {
                                self.logger.error("ERR-PROF-LOAD", err.clone());
                                self.set_status(err, true);
                            }
                        }
                    }
                    if ui
                        .button("💾 Lưu Profile")
                        .on_hover_text("Lưu bộ lọc hiện tại vào thư mục profiles/ (Ctrl+S)")
                        .clicked()
                    {
                        self.save_current_profile();
                    }
                    if let Some(sel) = self.selected_profile.clone() {
                        if ui
                            .button("🗑 Xóa Profile")
                            .on_hover_text("Xóa profile đang chọn khỏi ổ đĩa")
                            .clicked()
                        {
                            match delete_profile(&sel) {
                                Ok(()) => {
                                    self.saved_profiles = list_profiles();
                                    self.selected_profile = None;
                                    self.logger.info("PROF-DEL", format!("Đã xóa profile \"{sel}\"."));
                                    self.set_status(format!("Đã xóa profile \"{sel}\"."), false);
                                }
                                Err(err) => {
                                    self.logger.error("ERR-PROF-DEL", err.clone());
                                    self.set_status(err, true);
                                }
                            }
                        }
                    }

                    ui.separator();

                    // Quick Builtin Presets menu
                    ui.menu_button("✨ Mẫu nhanh (Presets) ▾", |ui| {
                        for preset in BuiltinPreset::ALL {
                            if ui.button(preset.label()).clicked() {
                                self.push_undo();
                                self.filter = preset.build();
                                self.selected_rule = Some(0);
                                let msg = format!("Đã nạp mẫu: {}", preset.label());
                                self.logger.info("PRESET-LOAD", msg.clone());
                                self.set_status(msg, false);
                                ui.close_menu();
                            }
                        }
                    });

                    if ui.button("🔥 Nhập từ Maxroll").clicked() {
                        self.bottom_tab = BottomTab::MaxrollImport;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("🗑 Xóa tất cả Rules").clicked() {
                            self.push_undo();
                            self.filter.rules.clear();
                            self.selected_rule = None;
                            self.logger.info("FILTER-CLEAR", "Đã xóa toàn bộ rules.");
                            self.set_status("Đã xóa toàn bộ rules (nhấn Ctrl+Z để hoàn tác).", false);
                        }
                    });
                });
            });
    }

    fn draw_rules_sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("rules_panel")
            .default_width(290.0)
            .min_width(230.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.heading("Danh sách Rules");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("➕ Thêm Rule").clicked() {
                            self.add_new_rule();
                        }
                    });
                });
                if ui
                    .button("🌟 Thêm Rule nổi bật Trace of Echoes / Keys")
                    .on_hover_text(
                        "Chèn rule ưu tiên hàng đầu màu Neon Hồng (#FF00FF) cho Quest / Dungeon Key / Collectible",
                    )
                    .clicked()
                {
                    self.push_undo();
                    self.filter.rules.insert(0, trace_of_echoes_rule());
                    self.selected_rule = Some(0);
                    self.logger.info(
                        "RULE-ECHO",
                        "Đã chèn rule nổi bật Trace of Echoes / Keys (màu #FF00FF) lên vị trí #1.",
                    );
                    self.set_status(
                        "Đã thêm rule nổi bật Trace of Echoes / Keys lên đầu danh sách!",
                        false,
                    );
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.rule_search)
                            .desired_width(135.0)
                            .hint_text("🔍 Tìm rule..."),
                    );
                    if ui.small_button("☑ Bật hết").clicked() {
                        self.push_undo();
                        for r in &mut self.filter.rules {
                            r.enabled = true;
                        }
                    }
                    if ui.small_button("☐ Tắt hết").clicked() {
                        self.push_undo();
                        for r in &mut self.filter.rules {
                            r.enabled = false;
                        }
                    }
                });
                ui.label(
                    egui::RichText::new("Thứ tự ưu tiên từ trên xuống • Phím tắt: Ctrl+N / Ctrl+S / Ctrl+Z")
                        .small()
                        .weak(),
                );
                ui.separator();

                let mut move_up: Option<usize> = None;
                let mut move_down: Option<usize> = None;
                let mut duplicate: Option<usize> = None;
                let mut delete: Option<usize> = None;

                let rule_count = self.filter.rules.len();
                let search_q = self.rule_search.trim().to_lowercase();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    for idx in 0..rule_count {
                        if !search_q.is_empty()
                            && !self.filter.rules[idx].name.to_lowercase().contains(&search_q)
                        {
                            continue;
                        }
                        let is_selected = self.selected_rule == Some(idx);
                        let rule = &mut self.filter.rules[idx];
                        let vis = Visibility::try_from(rule.visibility).unwrap_or(Visibility::Show);

                        let fill = if is_selected {
                            egui::Color32::from_rgb(52, 42, 34)
                        } else {
                            egui::Color32::from_rgb(30, 30, 34)
                        };
                        let stroke = if is_selected {
                            egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(225, 165, 85))
                        } else {
                            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(55, 55, 62))
                        };

                        egui::Frame::none()
                            .fill(fill)
                            .stroke(stroke)
                            .rounding(6.0)
                            .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut rule.enabled, "");

                                    let badge_color = match vis {
                                        Visibility::Show => egui::Color32::from_rgb(120, 210, 140),
                                        Visibility::HideTextLabel => egui::Color32::from_rgb(170, 170, 190),
                                        Visibility::Recolor => {
                                            let [r, g, b] = argb_to_rgb(rule.color.unwrap_or(0xFFFFFFFF));
                                            egui::Color32::from_rgb(r, g, b)
                                        }
                                        Visibility::HideAll => egui::Color32::from_rgb(230, 95, 95),
                                    };

                                    ui.label(
                                        egui::RichText::new(format!("[{}]", vis.short_label()))
                                            .color(badge_color)
                                            .small()
                                            .strong(),
                                    );

                                    let title = if rule.name.is_empty() {
                                        format!("Rule #{}", idx + 1)
                                    } else {
                                        rule.name.clone()
                                    };
                                    if ui
                                        .selectable_label(
                                            is_selected,
                                            egui::RichText::new(title).strong(),
                                        )
                                        .clicked()
                                    {
                                        self.selected_rule = Some(idx);
                                    }
                                });

                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "#{} • {} điều kiện",
                                            idx + 1,
                                            rule.conditions.len()
                                        ))
                                        .small()
                                        .weak(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("✖").on_hover_text("Xóa rule").clicked() {
                                                delete = Some(idx);
                                            }
                                            if ui.small_button("📋").on_hover_text("Nhân bản").clicked() {
                                                duplicate = Some(idx);
                                            }
                                            if ui
                                                .add_enabled(
                                                    idx + 1 < rule_count,
                                                    egui::Button::new("▼").small(),
                                                )
                                                .on_hover_text("Chuyển xuống")
                                                .clicked()
                                            {
                                                move_down = Some(idx);
                                            }
                                            if ui
                                                .add_enabled(idx > 0, egui::Button::new("▲").small())
                                                .on_hover_text("Chuyển lên")
                                                .clicked()
                                            {
                                                move_up = Some(idx);
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(4.0);
                    }
                });

                if let Some(i) = move_up {
                    self.push_undo();
                    self.filter.rules.swap(i, i - 1);
                    if self.selected_rule == Some(i) {
                        self.selected_rule = Some(i - 1);
                    }
                } else if let Some(i) = move_down {
                    self.push_undo();
                    self.filter.rules.swap(i, i + 1);
                    if self.selected_rule == Some(i) {
                        self.selected_rule = Some(i + 1);
                    }
                } else if let Some(i) = duplicate {
                    self.push_undo();
                    let mut cloned = self.filter.rules[i].clone();
                    cloned.name = format!("{} (Copy)", cloned.name);
                    self.filter.rules.insert(i + 1, cloned);
                    self.selected_rule = Some(i + 1);
                } else if let Some(i) = delete {
                    self.push_undo();
                    self.filter.rules.remove(i);
                    self.selected_rule = if self.filter.rules.is_empty() {
                        None
                    } else {
                        Some(i.min(self.filter.rules.len() - 1))
                    };
                }
            });
    }

    fn draw_bottom_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("codec_panel")
            .resizable(true)
            .default_height(190.0)
            .min_height(140.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.bottom_tab,
                        BottomTab::Export,
                        "📤 Export Code (Dán vào game)",
                    );
                    ui.selectable_value(
                        &mut self.bottom_tab,
                        BottomTab::ImportDecode,
                        "📥 Import & Giải mã Code",
                    );
                    ui.selectable_value(
                        &mut self.bottom_tab,
                        BottomTab::MaxrollImport,
                        "🔥 Maxroll → D4 Filter",
                    );
                    ui.selectable_value(
                        &mut self.bottom_tab,
                        BottomTab::ReadableReport,
                        "📄 Báo cáo chi tiết",
                    );
                    let err_count = self.logger.error_count();
                    let log_label = if err_count > 0 {
                        egui::RichText::new(format!("🪵 Error Log ({err_count})"))
                            .color(egui::Color32::from_rgb(255, 110, 110))
                            .strong()
                    } else {
                        egui::RichText::new(format!("🪵 Error Log ({})", self.logger.entries().len()))
                    };
                    ui.selectable_value(&mut self.bottom_tab, BottomTab::ErrorLog, log_label);

                    if let Some((msg, is_err)) = &self.status_msg {
                        ui.separator();
                        let color = if *is_err {
                            egui::Color32::from_rgb(255, 110, 110)
                        } else {
                            egui::Color32::from_rgb(120, 230, 140)
                        };
                        ui.label(egui::RichText::new(msg).color(color));
                    }
                });
                ui.separator();

                match self.bottom_tab {
                    BottomTab::Export => {
                        let code = encode_filter_code(&self.filter);
                        ui.horizontal(|ui| {
                            if ui.button("📋 Copy Import Code").clicked() {
                                ui.output_mut(|o| o.copied_text = code.clone());
                                self.set_status(
                                    format!("Đã copy mã ({} ký tự) vào clipboard!", code.len()),
                                    false,
                                );
                            }
                            ui.label(
                                egui::RichText::new(format!(
                                    "Độ dài: {} ký tự • Dán vào Options → Gameplay → Loot Filter → Import trong Diablo 4",
                                    code.len()
                                ))
                                .small()
                                .weak(),
                            );
                        });
                        ui.add_space(4.0);
                        let mut readonly_code = code;
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut readonly_code)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(4)
                                    .interactive(true),
                            );
                        });
                    }
                    BottomTab::ImportDecode => {
                        ui.horizontal(|ui| {
                            if ui.button("🔓 Giải mã & Nạp vào Editor").clicked() {
                                match decode_filter_code(&self.import_input) {
                                    Ok(decoded) => {
                                        let n = decoded.rules.len();
                                        self.filter = decoded;
                                        self.selected_rule = if n > 0 { Some(0) } else { None };
                                        let msg = format!(
                                            "Giải mã thành công! Đã nạp {n} rules vào editor."
                                        );
                                        self.logger.info("CODEC-DEC", msg.clone());
                                        self.set_status(msg, false);
                                    }
                                    Err(err) => {
                                        self.logger.error("ERR-CODEC-DEC", err.clone());
                                        self.set_status(err, true);
                                    }
                                }
                            }
                            if ui.button("🧹 Xóa ô nhập").clicked() {
                                self.import_input.clear();
                            }
                            ui.label(
                                egui::RichText::new("Dán mã Base64 từ game Diablo 4, Maxroll hoặc Mobalytics.")
                                    .small()
                                    .weak(),
                            );
                        });
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut self.import_input)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(4)
                                    .hint_text("Dán chuỗi mã Loot Filter (ví dụ: CiwKB1VuaXF1ZXM...) vào đây..."),
                            );
                        });
                    }
                    BottomTab::MaxrollImport => {
                        let is_loading = self.maxroll_rx.is_some();
                        ui.horizontal(|ui| {
                            ui.label("Link / Mã Maxroll:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.maxroll_input)
                                    .desired_width(420.0)
                                    .hint_text("https://maxroll.gg/d4/planner/abc123#1 hoặc link build-guides hoặc Planner ID..."),
                            );
                            if ui
                                .add_enabled(!is_loading, egui::Button::new("🌐 Tải & Chuyển đổi"))
                                .clicked()
                            {
                                self.start_maxroll_fetch(ctx);
                            }
                            if is_loading {
                                ui.spinner();
                            }
                            if ui.button("📤 Xem Code Export").clicked() {
                                self.bottom_tab = BottomTab::Export;
                            }
                        });

                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("GA tối thiểu:");
                            ui.add(egui::DragValue::new(&mut self.maxroll_opts.min_ga).range(1..=4));
                            ui.checkbox(&mut self.maxroll_opts.hide_junk, "Ẩn đồ rác (Hide Junk)");
                            ui.checkbox(&mut self.maxroll_opts.ancestral_gear, "Chỉ Ancestral Gear");
                            ui.checkbox(
                                &mut self.maxroll_opts.ancestral_uniques,
                                "Chỉ Ancestral Uniques",
                            );
                            ui.checkbox(
                                &mut self.maxroll_opts.include_tempering,
                                "Gồm Tempered Affix",
                            );
                        });

                        if let Some(planner) = self.maxroll_planner.clone() {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Build: {} ({})",
                                        planner.title,
                                        if planner.class_name.is_empty() {
                                            "D4"
                                        } else {
                                            &planner.class_name
                                        }
                                    ))
                                    .strong()
                                    .color(egui::Color32::from_rgb(235, 185, 100)),
                                );
                                ui.separator();
                                ui.label("Biến thể (Variant):");
                                let current_label = planner
                                    .profiles
                                    .get(self.maxroll_selected_profile)
                                    .map(|p| p.name.as_str())
                                    .unwrap_or("Default");
                                egui::ComboBox::from_id_salt("maxroll_variant_combo")
                                    .selected_text(current_label)
                                    .width(220.0)
                                    .show_ui(ui, |ui| {
                                        for (i, p) in planner.profiles.iter().enumerate() {
                                            ui.selectable_value(
                                                &mut self.maxroll_selected_profile,
                                                i,
                                                &p.name,
                                            );
                                        }
                                    });
                                if ui.button("⚡ Áp dụng lại tùy chọn").clicked() {
                                    self.apply_maxroll_conversion(
                                        &planner.title,
                                        planner.profiles.len(),
                                    );
                                }
                            });
                        } else {
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(
                                    "Hỗ trợ: URL Maxroll Planner (maxroll.gg/d4/planner/...), URL Build Guide (maxroll.gg/d4/build-guides/...), mã Planner ID, hoặc dán trực tiếp JSON từ Maxroll.",
                                )
                                .small()
                                .weak(),
                            );
                        }
                    }
                    BottomTab::ReadableReport => {
                        let report = format_filter_report(&self.filter);
                        ui.horizontal(|ui| {
                            if ui.button("📋 Copy báo cáo").clicked() {
                                ui.output_mut(|o| o.copied_text = report.clone());
                                self.set_status("Đã copy báo cáo chi tiết vào clipboard!", false);
                            }
                            ui.label(
                                egui::RichText::new("Bản tóm tắt dễ đọc của toàn bộ rules (hữu ích khi chia sẻ hoặc nhập tay trên Console).")
                                    .small()
                                    .weak(),
                            );
                        });
                        ui.add_space(4.0);
                        let mut readonly_report = report;
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut readonly_report)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(5),
                            );
                        });
                    }
                    BottomTab::ErrorLog => {
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut self.log_errors_only, "Chỉ hiện ERROR / WARN");
                            if ui.button("📋 Copy toàn bộ Log").clicked() {
                                let all = self.logger.format_all();
                                ui.output_mut(|o| o.copied_text = all);
                                self.set_status("Đã copy toàn bộ Error Log vào clipboard!", false);
                            }
                            if ui.button("💾 Lưu ra file .log").clicked() {
                                match self.logger.save_to_file() {
                                    Ok(path) => {
                                        let msg = format!("Đã lưu log tại: {}", path.display());
                                        self.logger.info("LOG-SAVED", msg.clone());
                                        self.set_status(msg, false);
                                    }
                                    Err(err) => {
                                        self.logger.error("ERR-LOG-SAVE", err.clone());
                                        self.set_status(err, true);
                                    }
                                }
                            }
                            if ui.button("🧹 Xóa Log").clicked() {
                                self.logger.clear();
                                self.set_status("Đã xóa nhật ký lỗi.", false);
                            }
                        });
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical()
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                let mut shown = 0usize;
                                for entry in self.logger.entries() {
                                    if self.log_errors_only && entry.level == LogLevel::Info {
                                        continue;
                                    }
                                    shown += 1;
                                    let color = match entry.level {
                                        LogLevel::Error => egui::Color32::from_rgb(255, 105, 105),
                                        LogLevel::Warn => egui::Color32::from_rgb(255, 200, 90),
                                        LogLevel::Info => egui::Color32::from_rgb(175, 195, 215),
                                    };
                                    ui.label(
                                        egui::RichText::new(entry.to_string())
                                            .monospace()
                                            .color(color)
                                            .small(),
                                    );
                                }
                                if shown == 0 {
                                    ui.label(
                                        egui::RichText::new("Chưa có dòng log nào khớp bộ lọc.")
                                            .small()
                                            .weak(),
                                    );
                                }
                            });
                    }
                }
            });
    }

    fn draw_updater_window(&mut self, ctx: &egui::Context) {
        if !self.show_updater_window {
            return;
        }
        let mut open = self.show_updater_window;
        egui::Window::new("🔄 Cập nhật phiên bản")
            .open(&mut open)
            .resizable(true)
            .default_width(480.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Phiên bản hiện tại:");
                    ui.label(
                        egui::RichText::new(format!("v{CURRENT_VERSION}"))
                            .strong()
                            .color(egui::Color32::from_rgb(235, 185, 100)),
                    );
                });
                ui.add_space(6.0);

                let is_busy = self.update_check_rx.is_some() || self.update_dl_rx.is_some();
                ui.horizontal(|ui| {
                    ui.label("GitHub Repo:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.updater_cfg.github_repo)
                            .desired_width(240.0)
                            .hint_text("ten-user/d4-loot-filter-builder"),
                    );
                    if ui
                        .add_enabled(!is_busy, egui::Button::new("🔍 Kiểm tra ngay"))
                        .clicked()
                    {
                        self.start_update_check(ctx);
                    }
                    if is_busy {
                        ui.spinner();
                    }
                });
                ui.label(
                    egui::RichText::new(
                        "Nhập GitHub repo chứa Releases của app (lưu tự động vào updater_config.json).",
                    )
                    .small()
                    .weak(),
                );
                ui.separator();

                if let Some(rel) = self.latest_release.clone() {
                    if rel.is_newer {
                        ui.label(
                            egui::RichText::new(format!(
                                "🎉 Đã có phiên bản mới: {}",
                                rel.tag_name
                            ))
                            .color(egui::Color32::from_rgb(120, 235, 145))
                            .strong(),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(format!(
                                "✅ Bạn đang dùng bản mới nhất ({}).",
                                rel.tag_name
                            ))
                            .color(egui::Color32::from_rgb(150, 210, 255)),
                        );
                    }

                    if !rel.notes.trim().is_empty() {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("Ghi chú phát hành (Changelog):").strong());
                        egui::ScrollArea::vertical()
                            .max_height(140.0)
                            .show(ui, |ui| {
                                ui.label(&rel.notes);
                            });
                    }

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("🌐 Mở trang Release").clicked() {
                            ctx.open_url(egui::OpenUrl::new_tab(&rel.html_url));
                        }
                        if rel.is_newer {
                            if let Some(dl_url) = rel.exe_download_url {
                                if ui
                                    .add_enabled(
                                        !is_busy,
                                        egui::Button::new("⬇ Tải & Tự cập nhật .exe"),
                                    )
                                    .clicked()
                                {
                                    self.start_update_download(ctx, dl_url);
                                }
                            } else {
                                ui.label(
                                    egui::RichText::new(
                                        "Release chưa đính kèm file .exe — hãy tải thủ công từ trang Release.",
                                    )
                                    .small()
                                    .weak(),
                                );
                            }
                        }
                    });
                }
            });
        self.show_updater_window = open;
    }

    fn draw_rule_editor(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(rule_idx) = self.selected_rule else {
                ui.centered_and_justified(|ui| {
                    ui.label("Chọn một Rule ở cột trái hoặc bấm \"➕ Thêm Rule\" để bắt đầu.");
                });
                return;
            };

            if rule_idx >= self.filter.rules.len() {
                self.selected_rule = None;
                return;
            }

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading(format!("Chỉnh sửa Rule #{}", rule_idx + 1));
                ui.separator();

                // Realistic Sanctuary Ground Drop Preview (Beams + GA Stars + Multi-Drop)
                let rule_snapshot = self.filter.rules[rule_idx].clone();
                draw_sanctuary_preview(ui, &self.filter, &rule_snapshot, &mut self.preview_mode);
                ui.add_space(10.0);

                let rule = &mut self.filter.rules[rule_idx];

                // --- General settings ---
                egui::Grid::new("rule_general_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Tên Rule:");
                        ui.add(
                            egui::TextEdit::singleline(&mut rule.name)
                                .desired_width(320.0)
                                .hint_text("VD: Highlight 2+ GA Weapons"),
                        );
                        ui.end_row();

                        ui.label("Trạng thái:");
                        ui.checkbox(&mut rule.enabled, "Bật (Enabled)");
                        ui.end_row();

                        ui.label("Hành động hiển thị:");
                        let mut current_vis =
                            Visibility::try_from(rule.visibility).unwrap_or(Visibility::Show);
                        egui::ComboBox::from_id_salt("visibility_combo")
                            .selected_text(current_vis.label())
                            .width(260.0)
                            .show_ui(ui, |ui| {
                                for vis in Visibility::ALL {
                                    ui.selectable_value(&mut current_vis, vis, vis.label());
                                }
                            });
                        rule.visibility = current_vis as i32;
                        ui.end_row();

                        if current_vis == Visibility::Recolor {
                            ui.label("Màu hiển thị:");
                            ui.vertical(|ui| {
                                let mut rgb = argb_to_rgb(rule.color.unwrap_or(0xFF37DCFF));
                                ui.horizontal(|ui| {
                                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                                        rule.color = Some(rgb_to_argb(rgb));
                                    } else if rule.color.is_none() {
                                        rule.color = Some(rgb_to_argb(rgb));
                                    }
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "#{:02X}{:02X}{:02X}",
                                            rgb[0], rgb[1], rgb[2]
                                        ))
                                        .monospace(),
                                    );
                                });
                                ui.horizontal_wrapped(|ui| {
                                    for &(label, preset_rgb) in COLOR_PRESETS {
                                        let color32 = egui::Color32::from_rgb(
                                            preset_rgb[0],
                                            preset_rgb[1],
                                            preset_rgb[2],
                                        );
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(label)
                                                        .color(egui::Color32::BLACK)
                                                        .small(),
                                                )
                                                .fill(color32),
                                            )
                                            .clicked()
                                        {
                                            rule.color = Some(rgb_to_argb(preset_rgb));
                                        }
                                    }
                                });
                            });
                            ui.end_row();
                        } else {
                            rule.color = None;
                        }
                    });

                ui.add_space(12.0);
                ui.heading("Điều kiện lọc (Conditions)");
                ui.label(
                    egui::RichText::new("Tất cả điều kiện được bật bên dưới phải cùng thỏa mãn (AND).")
                        .small()
                        .weak(),
                );
                ui.separator();

                // 1. Item Rarity
                draw_rarity_section(ui, rule);
                ui.add_space(8.0);

                // 2. Item Power Range
                draw_item_power_section(ui, rule);
                ui.add_space(8.0);

                // 3. Greater Affix Check
                draw_greater_affix_section(ui, rule);
                ui.add_space(8.0);

                // 4. Ancestral & Codex Upgrade (lightweight extra native conditions)
                draw_properties_and_codex_section(ui, rule);
                ui.add_space(8.0);

                // 5. Item Type Match
                draw_item_type_section(ui, rule, &mut self.item_type_search);
                ui.add_space(8.0);

                // 6. Preserved advanced conditions (Affixes, Specific Uniques, Talisman Sets)
                draw_preserved_conditions_section(ui, rule);
            });
        });
    }
}

impl eframe::App for D4FilterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_shortcuts(ctx);
        self.poll_maxroll_fetch();
        self.poll_updater(ctx);
        self.draw_top_bar(ctx);
        self.draw_bottom_panel(ctx);
        self.draw_rules_sidebar(ctx);
        self.draw_rule_editor(ctx);
        self.draw_updater_window(ctx);
    }
}

fn find_condition_mut(rule: &mut Rule, ctype: ConditionType) -> Option<&mut Condition> {
    let target = ctype as i32;
    rule.conditions.iter_mut().find(|c| c.r#type == target)
}

fn has_condition(rule: &Rule, ctype: ConditionType) -> bool {
    let target = ctype as i32;
    rule.conditions.iter().any(|c| c.r#type == target)
}

fn remove_condition(rule: &mut Rule, ctype: ConditionType) {
    let target = ctype as i32;
    rule.conditions.retain(|c| c.r#type != target);
}

fn section_frame(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(egui::Color32::from_rgb(28, 29, 34))
        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(55, 57, 66)))
        .rounding(6.0)
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, add_contents);
}

fn draw_rarity_section(ui: &mut egui::Ui, rule: &mut Rule) {
    section_frame(ui, |ui| {
        let mut enabled = has_condition(rule, ConditionType::ItemRarityMatch);
        if ui
            .checkbox(
                &mut enabled,
                egui::RichText::new("1. Lọc theo độ hiếm (Item Rarity)").strong(),
            )
            .changed()
        {
            if enabled {
                rule.conditions.push(Condition {
                    r#type: ConditionType::ItemRarityMatch as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(rarity_mask::LEGENDARY | rarity_mask::UNIQUE),
                    value2: None,
                    value3: None,
                });
            } else {
                remove_condition(rule, ConditionType::ItemRarityMatch);
            }
        }

        if let Some(cond) = find_condition_mut(rule, ConditionType::ItemRarityMatch) {
            let mut mask = cond.value1.unwrap_or(0);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for &(bit, name, rgb) in &rarity_mask::ALL {
                    let mut checked = (mask & bit) != 0;
                    let text = egui::RichText::new(name)
                        .color(egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                    if ui.checkbox(&mut checked, text).changed() {
                        if checked {
                            mask |= bit;
                        } else {
                            mask &= !bit;
                        }
                    }
                }
            });
            cond.value1 = Some(mask);
        }
    });
}

fn draw_item_power_section(ui: &mut egui::Ui, rule: &mut Rule) {
    section_frame(ui, |ui| {
        let mut enabled = has_condition(rule, ConditionType::ItemPowerRange);
        if ui
            .checkbox(
                &mut enabled,
                egui::RichText::new("2. Lọc theo Item Power (Min – Max)").strong(),
            )
            .changed()
        {
            if enabled {
                rule.conditions.push(Condition {
                    r#type: ConditionType::ItemPowerRange as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(750),
                    value2: Some(800),
                    value3: None,
                });
            } else {
                remove_condition(rule, ConditionType::ItemPowerRange);
            }
        }

        if let Some(cond) = find_condition_mut(rule, ConditionType::ItemPowerRange) {
            let mut min_p = cond.value1.unwrap_or(0);
            let mut max_p = cond.value2.unwrap_or(800);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Min:");
                ui.add(egui::DragValue::new(&mut min_p).range(0..=1000).speed(5));
                ui.label("Max:");
                ui.add(egui::DragValue::new(&mut max_p).range(0..=1000).speed(5));

                if min_p > max_p {
                    max_p = min_p;
                }

                ui.separator();
                if ui.small_button("≤ 749 (Rác)").clicked() {
                    min_p = 0;
                    max_p = 749;
                }
                if ui.small_button("750 – 800").clicked() {
                    min_p = 750;
                    max_p = 800;
                }
                if ui.small_button("800+ (Ancestral)").clicked() {
                    min_p = 800;
                    max_p = 925;
                }
            });
            cond.value1 = Some(min_p);
            cond.value2 = Some(max_p);
        }
    });
}

fn draw_greater_affix_section(ui: &mut egui::Ui, rule: &mut Rule) {
    section_frame(ui, |ui| {
        let mut enabled = has_condition(rule, ConditionType::GreaterAffixCheck);
        if ui
            .checkbox(
                &mut enabled,
                egui::RichText::new("3. Lọc theo số Greater Affix (GA)").strong(),
            )
            .changed()
        {
            if enabled {
                rule.conditions.push(Condition {
                    r#type: ConditionType::GreaterAffixCheck as i32,
                    params1: vec![],
                    params2: vec![],
                    value1: Some(1),
                    value2: None,
                    value3: Some(1),
                });
            } else {
                remove_condition(rule, ConditionType::GreaterAffixCheck);
            }
        }

        if let Some(cond) = find_condition_mut(rule, ConditionType::GreaterAffixCheck) {
            let mut ga = cond.value1.unwrap_or(1);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Số Greater Affix tối thiểu:");
                for n in 1..=4 {
                    ui.selectable_value(&mut ga, n, format!("{n}+ GA"));
                }
                ui.add(egui::DragValue::new(&mut ga).range(0..=4));
            });
            cond.value1 = Some(ga);
            if cond.value3.is_none() {
                cond.value3 = Some(1);
            }
        }
    });
}

fn draw_properties_and_codex_section(ui: &mut egui::Ui, rule: &mut Rule) {
    section_frame(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            // Ancestral property
            let mut prop_enabled = has_condition(rule, ConditionType::ItemProperties);
            if ui
                .checkbox(
                    &mut prop_enabled,
                    egui::RichText::new("Thuộc tính Ancestral").strong(),
                )
                .changed()
            {
                if prop_enabled {
                    rule.conditions.push(Condition {
                        r#type: ConditionType::ItemProperties as i32,
                        params1: vec![],
                        params2: vec![],
                        value1: Some(property_mask::ANCESTRAL),
                        value2: None,
                        value3: None,
                    });
                } else {
                    remove_condition(rule, ConditionType::ItemProperties);
                }
            }
            if let Some(cond) = find_condition_mut(rule, ConditionType::ItemProperties) {
                let mut mask = cond.value1.unwrap_or(property_mask::ANCESTRAL);
                let mut is_anc = (mask & property_mask::ANCESTRAL) != 0;
                let mut is_non = (mask & property_mask::NONE) != 0;
                if ui.checkbox(&mut is_anc, "Ancestral").changed() {
                    if is_anc {
                        mask |= property_mask::ANCESTRAL;
                    } else {
                        mask &= !property_mask::ANCESTRAL;
                    }
                }
                if ui.checkbox(&mut is_non, "Non-Ancestral").changed() {
                    if is_non {
                        mask |= property_mask::NONE;
                    } else {
                        mask &= !property_mask::NONE;
                    }
                }
                cond.value1 = Some(mask);
            }

            ui.separator();

            // Codex Upgrade
            let mut codex_enabled = has_condition(rule, ConditionType::CodexUpgradeCheck);
            if ui
                .checkbox(
                    &mut codex_enabled,
                    egui::RichText::new("Chỉ Codex Upgrade").strong(),
                )
                .changed()
            {
                if codex_enabled {
                    rule.conditions.push(Condition {
                        r#type: ConditionType::CodexUpgradeCheck as i32,
                        params1: vec![],
                        params2: vec![],
                        value1: None,
                        value2: None,
                        value3: Some(1),
                    });
                } else {
                    remove_condition(rule, ConditionType::CodexUpgradeCheck);
                }
            }
        });
    });
}

fn draw_item_type_section(ui: &mut egui::Ui, rule: &mut Rule, search: &mut String) {
    section_frame(ui, |ui| {
        let mut enabled = has_condition(rule, ConditionType::ItemTypeMatch);
        let selected_count = find_condition_mut(rule, ConditionType::ItemTypeMatch)
            .map(|c| c.params1.len())
            .unwrap_or(0);

        ui.horizontal(|ui| {
            let label = if enabled {
                format!("4. Lọc theo loại trang bị (Item Type — đã chọn {selected_count})")
            } else {
                "4. Lọc theo loại trang bị (Item Type)".to_string()
            };
            if ui
                .checkbox(&mut enabled, egui::RichText::new(label).strong())
                .changed()
            {
                if enabled {
                    rule.conditions.push(Condition {
                        r#type: ConditionType::ItemTypeMatch as i32,
                        params1: vec![],
                        params2: vec![],
                        value1: None,
                        value2: None,
                        value3: None,
                    });
                } else {
                    remove_condition(rule, ConditionType::ItemTypeMatch);
                }
            }
        });

        if let Some(cond) = find_condition_mut(rule, ConditionType::ItemTypeMatch) {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Tìm nhanh:");
                ui.add(
                    egui::TextEdit::singleline(search)
                        .desired_width(180.0)
                        .hint_text("Helm, Bow, Ring..."),
                );
                if ui.small_button("Bỏ chọn tất cả").clicked() {
                    cond.params1.clear();
                }
            });
            ui.add_space(4.0);

            let query = search.trim().to_lowercase();
            for category in ItemCategory::ALL {
                let items: Vec<_> = ITEM_TYPES
                    .iter()
                    .filter(|e| e.category == category)
                    .filter(|e| query.is_empty() || e.name.to_lowercase().contains(&query))
                    .collect();

                if items.is_empty() {
                    continue;
                }

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(category.label())
                            .color(egui::Color32::from_rgb(220, 190, 130))
                            .small()
                            .strong(),
                    );
                    if ui.small_button("Chọn nhóm").clicked() {
                        for item in &items {
                            if !cond.params1.contains(&item.id) {
                                cond.params1.push(item.id);
                            }
                        }
                    }
                    if ui.small_button("Bỏ nhóm").clicked() {
                        cond.params1.retain(|id| !items.iter().any(|it| it.id == *id));
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    for item in items {
                        let mut checked = cond.params1.contains(&item.id);
                        if ui.checkbox(&mut checked, item.name).changed() {
                            if checked {
                                if !cond.params1.contains(&item.id) {
                                    cond.params1.push(item.id);
                                }
                            } else {
                                cond.params1.retain(|&id| id != item.id);
                            }
                        }
                    }
                });
                ui.add_space(4.0);
            }
        }
    });
}

fn draw_preserved_conditions_section(ui: &mut egui::Ui, rule: &mut Rule) {
    let advanced_indices: Vec<usize> = rule
        .conditions
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            matches!(
                ConditionType::try_from(c.r#type),
                Ok(ConditionType::HasRequiredAffixes
                    | ConditionType::HasOptionalAffixes
                    | ConditionType::IsSpecificUnique
                    | ConditionType::TalismanSetBonus)
                    | Err(_)
            )
        })
        .map(|(i, _)| i)
        .collect();

    if advanced_indices.is_empty() {
        return;
    }

    section_frame(ui, |ui| {
        ui.label(
            egui::RichText::new("Điều kiện nâng cao từ mã Import (được bảo toàn khi Export)")
                .color(egui::Color32::from_rgb(130, 200, 255))
                .strong(),
        );
        ui.add_space(4.0);

        let mut remove_idx: Option<usize> = None;
        for idx in advanced_indices {
            let summary = summarize_condition(&rule.conditions[idx]);
            ui.horizontal(|ui| {
                ui.label(format!("• {summary}"));
                if ui.small_button("✖").on_hover_text("Xóa điều kiện này").clicked() {
                    remove_idx = Some(idx);
                }
            });
        }
        if let Some(idx) = remove_idx {
            rule.conditions.remove(idx);
        }
    });
}

/// Configure dark Diablo-inspired theme and load a system font with full Vietnamese glyph support.
fn configure_fonts_and_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(20, 20, 24);
    visuals.panel_fill = egui::Color32::from_rgb(24, 24, 28);
    visuals.extreme_bg_color = egui::Color32::from_rgb(14, 14, 18);
    visuals.override_text_color = Some(egui::Color32::from_rgb(236, 236, 242));

    // Lock egui 0.29 to Dark theme so Windows Light Mode does not override it.
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals(visuals);

    // Try Windows system fonts for crisp Vietnamese diacritics.
    let font_candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
    ];
    for path in font_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "vietnamese_ui".to_owned(),
                egui::FontData::from_owned(bytes),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "vietnamese_ui".to_owned());
            ctx.set_fonts(fonts);
            break;
        }
    }
}
