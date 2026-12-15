use egui::{
    Color32, FontFamily, FontId, Margin, Rounding, Shadow, Stroke, Style, TextStyle, Visuals,
};

pub const BG_CANVAS: Color32 = Color32::from_rgb(0x0D, 0x0E, 0x10);
pub const BG_PANEL: Color32 = Color32::from_rgb(0x16, 0x18, 0x1C);
pub const BG_CONTROL: Color32 = Color32::from_rgb(0x1F, 0x22, 0x28);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x28, 0x2C, 0x34);
pub const BG_ACTIVE: Color32 = Color32::from_rgb(0x32, 0x37, 0x41);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x2A, 0x2E, 0x37);
pub const BORDER_FOCUS: Color32 = Color32::from_rgb(0x46, 0x4C, 0x59);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xE8, 0xEA, 0xEE);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x94, 0x9B, 0xA8);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x5C, 0x63, 0x70);
pub const ACCENT_PRIMARY: Color32 = Color32::from_rgb(0xD4, 0xF2, 0x38);
pub const TEXT_ON_ACCENT: Color32 = Color32::from_rgb(0x0D, 0x0E, 0x10);
pub const ACCENT_TINT: Color32 = Color32::from_rgba_premultiplied(0x20, 0x24, 0x08, 0x26);
pub const ACCENT_T0_TICK: Color32 = Color32::from_rgba_premultiplied(0x6A, 0x79, 0x1C, 0x80);
pub const HUD_BACKING: Color32 = Color32::from_rgba_premultiplied(0x0A, 0x0A, 0x0C, 0xBF);
pub const STATUS_WARN: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
pub const STATUS_ERR: Color32 = Color32::from_rgb(0xEF, 0x44, 0x44);
pub const SHADOW_COLOR: Color32 = Color32::from_rgba_premultiplied(0x00, 0x00, 0x00, 0x66);

pub const TOP_BAR_HEIGHT: f32 = 28.0;
pub const TIMELINE_HEIGHT: f32 = 36.0;
pub const TRANSPORT_HEIGHT: f32 = 36.0;
pub const DETAIL_PANEL_WIDTH: f32 = 320.0;
pub const VIEWPORT_SAFE_MARGIN: f32 = 8.0;
pub const COMPACT_WIDTH_THRESHOLD: f32 = 800.0;
pub const OVERLAY_PANEL_THRESHOLD: f32 = 960.0;

pub fn with_alpha(color: Color32, alpha_factor: f32) -> Color32 {
    let clamped = alpha_factor.clamp(0.0, 1.0);
    color.linear_multiply(clamped)
}

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.extreme_bg_color = BG_CANVAS;
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_PANEL;
    visuals.faint_bg_color = BG_CONTROL;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.warn_fg_color = STATUS_WARN;
    visuals.error_fg_color = STATUS_ERR;

    visuals.window_rounding = Rounding::same(4.0);
    visuals.menu_rounding = Rounding::same(4.0);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.window_shadow = Shadow {
        offset: egui::vec2(0.0, 4.0),
        blur: 12.0,
        spread: 0.0,
        color: SHADOW_COLOR,
    };
    visuals.popup_shadow = visuals.window_shadow;

    visuals.selection.bg_fill = ACCENT_TINT;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_PRIMARY);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(3.0);

    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(3.0);

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_FOCUS);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.rounding = Rounding::same(3.0);

    visuals.widgets.active.bg_fill = BG_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_PRIMARY);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.rounding = Rounding::same(3.0);

    let mut style = Style {
        visuals,
        ..Style::default()
    };

    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.window_margin = Margin::same(8.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.interact_size = egui::vec2(32.0, 24.0);
    style.spacing.slider_width = 120.0;

    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(18.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(12.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.0, FontFamily::Proportional),
    );

    ctx.set_style(style);
}
