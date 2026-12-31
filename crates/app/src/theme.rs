//! 深色主题、调色板与基础 UI 组件（卡片、分区标题、图例、统计项）。

use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke, Ui, Vec2};

// ---- 调色板 ----
pub const BG: Color32 = Color32::from_rgb(0x0e, 0x10, 0x15);
pub const PANEL: Color32 = Color32::from_rgb(0x13, 0x16, 0x1d);
pub const CARD: Color32 = Color32::from_rgb(0x19, 0x1d, 0x26);
pub const CARD_HI: Color32 = Color32::from_rgb(0x21, 0x26, 0x33);
pub const BORDER: Color32 = Color32::from_rgb(0x2a, 0x30, 0x40);
pub const TEXT: Color32 = Color32::from_rgb(0xe3, 0xe7, 0xf1);
pub const MUTED: Color32 = Color32::from_rgb(0x90, 0x98, 0xac);
pub const FAINT: Color32 = Color32::from_rgb(0x5d, 0x65, 0x79);
/// 原声（A）
pub const ORIG: Color32 = Color32::from_rgb(0x53, 0xc2, 0xff);
/// 合成（B）
pub const SYNTH: Color32 = Color32::from_rgb(0xff, 0xb4, 0x54);
pub const GOOD: Color32 = Color32::from_rgb(0x7e, 0xd9, 0x8a);
pub const BAD: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);
pub const LOSS: Color32 = Color32::from_rgb(0xb4, 0x8c, 0xff);
pub const ACCENT: Color32 = Color32::from_rgb(0x3d, 0x7e, 0xc9);
pub const ACCENT_HI: Color32 = Color32::from_rgb(0x4a, 0x93, 0xe4);

pub fn setup(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = PANEL;
    visuals.panel_fill = BG;
    visuals.extreme_bg_color = Color32::from_rgb(0x0a, 0x0c, 0x10);
    visuals.code_bg_color = CARD;
    visuals.selection.bg_fill = Color32::from_rgb(0x2c, 0x5c, 0x94);
    visuals.selection.stroke = Stroke::new(1.0, ORIG);
    visuals.hyperlink_color = ORIG;
    visuals.warn_fg_color = SYNTH;
    visuals.error_fg_color = BAD;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.inactive.bg_fill = CARD_HI;
    visuals.widgets.inactive.weak_bg_fill = CARD_HI;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x2a, 0x31, 0x42);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x2a, 0x31, 0x42);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, FAINT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, TEXT);
    visuals.widgets.active.bg_fill = Color32::from_rgb(0x33, 0x3c, 0x52);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x33, 0x3c, 0x52);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ORIG);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, TEXT);
    visuals.widgets.open.bg_fill = CARD_HI;
    visuals.widgets.open.weak_bg_fill = CARD_HI;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);

    let mut style = egui::Style {
        visuals,
        ..Default::default()
    };
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.scroll.floating = true;
    ctx.set_style_of(egui::Theme::Dark, style);
}

/// 卡片容器。
pub fn card_frame() -> Frame {
    Frame::new()
        .fill(CARD)
        .inner_margin(Margin::same(10))
        .corner_radius(CornerRadius::same(8))
        .stroke(Stroke::new(1.0, BORDER))
}

/// 分区标题：左侧色条 + 大写小字。
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(3.0, 11.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(1), ACCENT_HI);
        ui.label(
            RichText::new(title.to_uppercase())
                .size(11.0)
                .color(MUTED)
                .strong(),
        );
    });
    ui.add_space(2.0);
}

/// 图例色块 + 标签。
pub fn legend(ui: &mut Ui, color: Color32, label: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 3.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(1), color);
        ui.label(RichText::new(label).size(11.5).color(MUTED));
    });
}

/// 统计项：上标签下数值。
pub fn stat(ui: &mut Ui, label: &str, value: &str, value_color: Color32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(RichText::new(label.to_uppercase()).size(9.5).color(FAINT));
        ui.label(
            RichText::new(value)
                .monospace()
                .size(12.0)
                .color(value_color),
        );
    });
}

/// 次要提示文字。
pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).color(FAINT));
}

/// 主操作按钮。
pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    let fill = if enabled { ACCENT } else { CARD_HI };
    let text_color = if enabled { Color32::WHITE } else { FAINT };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(12.5).color(text_color).strong())
            .fill(fill)
            .min_size(Vec2::new(0.0, 26.0)),
    )
}

/// 危险操作按钮（停止）。
pub fn danger_button(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    let fill = if enabled {
        Color32::from_rgb(0x8a, 0x3a, 0x3a)
    } else {
        CARD_HI
    };
    let text_color = if enabled { Color32::WHITE } else { FAINT };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(12.5).color(text_color).strong())
            .fill(fill)
            .min_size(Vec2::new(0.0, 26.0)),
    )
}

/// 小型开关式按钮（Loop / A-B 等）。
pub fn toggle_button(ui: &mut Ui, text: &str, on: bool, enabled: bool) -> egui::Response {
    let fill = if on {
        Color32::from_rgb(0x2c, 0x5c, 0x94)
    } else {
        CARD_HI
    };
    let stroke = if on {
        Stroke::new(1.0, ORIG)
    } else {
        Stroke::new(1.0, BORDER)
    };
    let text_color = if !enabled {
        FAINT
    } else if on {
        ORIG
    } else {
        TEXT
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(12.0).color(text_color))
            .fill(fill)
            .stroke(stroke)
            .min_size(Vec2::new(0.0, 24.0)),
    )
}
