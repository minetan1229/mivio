use egui::{
    Color32, FontFamily, FontId, Margin, Rounding, Shadow, Stroke, Style, TextStyle, Visuals,
};

pub const BG_CANVAS: Color32 = Color32::from_rgb(0x11, 0x12, 0x16);
pub const BG_PANEL: Color32 = Color32::from_rgb(0x1A, 0x1C, 0x22);
pub const BG_CONTROL: Color32 = Color32::from_rgb(0x24, 0x27, 0x30);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x2E, 0x32, 0x3D);
pub const BG_ACTIVE: Color32 = Color32::from_rgb(0x39, 0x3E, 0x4B);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgba_premultiplied(0x14, 0x14, 0x14, 0x14);
pub const BORDER_FOCUS: Color32 = Color32::from_rgba_premultiplied(0x1A, 0x6A, 0x4D, 0x80);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF1, 0xF3, 0xF5);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x9C, 0xA3, 0xAF);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x63, 0x69, 0x76);
pub const ACCENT_PRIMARY: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
pub const TEXT_ON_ACCENT: Color32 = Color32::from_rgb(0x0E, 0x11, 0x14);
pub const ACCENT_TINT: Color32 = Color32::from_rgba_premultiplied(0x07, 0x1E, 0x16, 0x24);
pub const ACCENT_T0_MARKER: Color32 = Color32::from_rgba_premultiplied(0x24, 0x94, 0x6B, 0xB3);
pub const HUD_BACKING: Color32 = Color32::from_rgba_premultiplied(0x10, 0x12, 0x15, 0xCC);
pub const STATUS_WARN: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
pub const STATUS_ERR: Color32 = Color32::from_rgb(0xF8, 0x71, 0x71);
pub const SHADOW_FLOATING: Color32 = Color32::from_rgba_premultiplied(0x00, 0x00, 0x00, 0x55);
pub const SHADOW_TRANSIENT: Color32 = Color32::from_rgba_premultiplied(0x00, 0x00, 0x00, 0x66);
pub const SHADOW_HUD: Color32 = Color32::from_rgba_premultiplied(0x00, 0x00, 0x00, 0x40);

pub const RADIUS_DOCK: f32 = 14.0;
pub const RADIUS_CARD: f32 = 12.0;
pub const RADIUS_HUD: f32 = 10.0;
pub const RADIUS_CONTROL: f32 = 8.0;
pub const RADIUS_PILL: f32 = 18.0;

pub const TOP_BAR_HEIGHT: f32 = 34.0;
pub const TIMELINE_HEIGHT: f32 = 36.0;
pub const TRANSPORT_HEIGHT: f32 = 40.0;
pub const DOCK_OUTER_MARGIN: f32 = 10.0;
pub const DOCK_MAX_WIDTH: f32 = 960.0;
pub const DETAIL_PANEL_WIDTH: f32 = 320.0;
pub const DETAIL_CARD_MARGIN: f32 = 8.0;
pub const VIEWPORT_SAFE_MARGIN: f32 = 8.0;
pub const COMPACT_WIDTH_THRESHOLD: f32 = 800.0;
pub const OVERLAY_PANEL_THRESHOLD: f32 = 960.0;
pub const WIDE_LAYOUT_THRESHOLD: f32 = 1600.0;

pub fn floating_shadow() -> Shadow {
    Shadow {
        offset: egui::vec2(0.0, 6.0),
        blur: 20.0,
        spread: 0.0,
        color: SHADOW_FLOATING,
    }
}

pub fn transient_shadow() -> Shadow {
    Shadow {
        offset: egui::vec2(0.0, 8.0),
        blur: 24.0,
        spread: 0.0,
        color: SHADOW_TRANSIENT,
    }
}

pub fn hud_shadow() -> Shadow {
    Shadow {
        offset: egui::vec2(0.0, 3.0),
        blur: 10.0,
        spread: 0.0,
        color: SHADOW_HUD,
    }
}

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

    visuals.window_rounding = Rounding::same(RADIUS_CARD);
    visuals.menu_rounding = Rounding::same(RADIUS_CARD);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.window_shadow = transient_shadow();
    visuals.popup_shadow = transient_shadow();

    visuals.selection.bg_fill = ACCENT_TINT;
    visuals.selection.stroke = Stroke::NONE;

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(RADIUS_CONTROL);

    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(RADIUS_CONTROL);

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_FOCUS);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.rounding = Rounding::same(RADIUS_CONTROL);

    visuals.widgets.active.bg_fill = BG_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::NONE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.rounding = Rounding::same(RADIUS_CONTROL);

    let mut style = Style {
        visuals,
        ..Style::default()
    };

    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.window_margin = Margin::same(10.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(36.0, 30.0);
    style.spacing.slider_width = 132.0;

    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(20.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );

    ctx.set_style(style);
    install_system_fonts(ctx);
}
pub fn install_system_fonts(ctx: &egui::Context) {
    let candidates: &[(&str, &str)] = if cfg!(target_os = "windows") {
        &[
            ("cjk_yugothic_m", r"C:\Windows\Fonts\YuGothM.ttc"),
            ("cjk_yugothic_r", r"C:\Windows\Fonts\YuGothR.ttc"),
            ("cjk_meiryo", r"C:\Windows\Fonts\meiryo.ttc"),
            ("cjk_msgothic", r"C:\Windows\Fonts\msgothic.ttc"),
        ]
    } else {
        &[
            (
                "cjk_noto_jp",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            ),
            (
                "cjk_noto_cjk",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            ),
        ]
    };

    for &(name, path) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert(name.to_string(), egui::FontData::from_owned(bytes));
            if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
                list.push(name.to_string());
            }
            if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
                list.push(name.to_string());
            }
            ctx.set_fonts(fonts);
            return;
        }
    }
}

pub fn app_icon_rgba() -> (u32, u32, Vec<u8>) {
    let size = 32u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let bg = BG_PANEL.to_srgba_unmultiplied();
    let accent = ACCENT_PRIMARY.to_srgba_unmultiplied();
    let fg = TEXT_PRIMARY.to_srgba_unmultiplied();
    for y in 0..size {
        for x in 0..size {
            let off = ((y * size + x) * 4) as usize;
            let dx = x as f32 - 15.5;
            let dy = y as f32 - 15.5;
            let corner_x = (dx.abs() - 9.5).max(0.0);
            let corner_y = (dy.abs() - 9.5).max(0.0);
            if corner_x * corner_x + corner_y * corner_y <= 36.0 {
                rgba[off..off + 4].copy_from_slice(&bg);
            }
            let dot_dx = x as f32 - 22.0;
            let dot_dy = y as f32 - 21.0;
            if dot_dx * dot_dx + dot_dy * dot_dy <= 14.0 {
                rgba[off..off + 4].copy_from_slice(&accent);
            }
            let in_m_left = (7..=9).contains(&x) && (10..=22).contains(&y);
            let in_m_mid = (13..=15).contains(&x) && (12..=22).contains(&y);
            let in_m_top = (7..=15).contains(&x) && (10..=12).contains(&y);
            if in_m_left || in_m_mid || in_m_top {
                rgba[off..off + 4].copy_from_slice(&fg);
            }
        }
    }
    (size, size, rgba)
}
