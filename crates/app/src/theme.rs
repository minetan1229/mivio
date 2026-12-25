use std::sync::Arc;

use egui::{
    Color32, FontFamily, FontId, Margin, Rounding, Shadow, Stroke, Style, TextStyle, Visuals,
};

const BRAND_FONT_NAME: &str = "mivio_brand_rubik";
const BRAND_FONT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Rubik-Bold.ttf");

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
pub const ICON_TAIL_ACCENT: Color32 = Color32::from_rgb(0xD4, 0xF2, 0x38);
pub const ICON_EAR_ACCENT: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x8B);
pub const TEXT_PURE_WHITE: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const ICON_EAR_OUTER: Color32 = Color32::from_rgb(0x2E, 0x33, 0x40);
pub const WINDOW_CLOSE_HOVER: Color32 = Color32::from_rgb(0xE1, 0x1D, 0x48);
pub const OVERLAY_CALIBRATION: Color32 = Color32::from_rgb(0x38, 0xBD, 0xF8);
pub const OVERLAY_FLOOR: Color32 = Color32::from_rgb(0xA7, 0x8B, 0xFA);
pub const OVERLAY_TRACK_CONFIRMED: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
pub const OVERLAY_TRACK_CANDIDATE: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
pub const OVERLAY_NOSE_TAIL: Color32 = Color32::from_rgb(0xFB, 0x71, 0x85);
pub const OVERLAY_FIT_CURVE: Color32 = Color32::from_rgba_premultiplied(0x28, 0x9E, 0x73, 0xBF);

pub const RADIUS_DOCK: f32 = 14.0;
pub const RADIUS_CARD: f32 = 12.0;
pub const RADIUS_HUD: f32 = 10.0;
pub const RADIUS_CONTROL: f32 = 8.0;
pub const RADIUS_PILL: f32 = 18.0;

pub const TOP_BAR_HEIGHT: f32 = 40.0;
pub const TOP_BAR_CONTROL_HEIGHT: f32 = 24.0;
pub const TOP_BAR_PILL_HEIGHT: f32 = 20.0;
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

pub fn blend_over_canvas(color: Color32, t: f32, layer_alpha: f32) -> Color32 {
    let f = t.clamp(0.0, 1.0);
    let mix = |bg: u8, fg: u8| -> u8 {
        (bg as f32 + (fg as f32 - bg as f32) * f)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    let blended = Color32::from_rgb(
        mix(BG_CANVAS.r(), color.r()),
        mix(BG_CANVAS.g(), color.g()),
        mix(BG_CANVAS.b(), color.b()),
    );
    if layer_alpha >= 0.999 {
        blended
    } else {
        with_alpha(blended, layer_alpha)
    }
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
    ctx.set_fonts(build_font_definitions(None));
}

pub fn brand_font_id(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("brand")))
}

fn cjk_font_tweak(name: &str) -> egui::FontTweak {
    match name {
        "cjk_yugothic_r" | "cjk_yugothic_m" => egui::FontTweak {
            scale: 0.96,
            y_offset_factor: -0.06,
            y_offset: 0.0,
            baseline_offset_factor: 0.0,
        },
        "cjk_meiryo" => egui::FontTweak {
            scale: 0.92,
            y_offset_factor: -0.04,
            y_offset: 0.0,
            baseline_offset_factor: 0.0,
        },
        "cjk_msgothic" => egui::FontTweak {
            scale: 0.96,
            y_offset_factor: -0.02,
            y_offset: 0.0,
            baseline_offset_factor: 0.0,
        },
        _ => egui::FontTweak {
            scale: 0.95,
            y_offset_factor: -0.04,
            y_offset: 0.0,
            baseline_offset_factor: 0.0,
        },
    }
}

fn build_font_definitions(extra: Option<(String, Vec<u8>)>) -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        BRAND_FONT_NAME.to_string(),
        egui::FontData::from_static(BRAND_FONT_BYTES),
    );
    fonts.families.insert(
        FontFamily::Name(Arc::from("brand")),
        vec![BRAND_FONT_NAME.to_string()],
    );
    if let Some((name, bytes)) = extra {
        let mut data = egui::FontData::from_owned(bytes);
        data.tweak = cjk_font_tweak(&name);
        fonts.font_data.insert(name.clone(), data);
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.push(name.clone());
        }
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.push(name);
        }
    }
    fonts
}

pub fn install_font_bytes(ctx: &egui::Context, name: String, bytes: Vec<u8>) {
    ctx.set_fonts(build_font_definitions(Some((name, bytes))));
}

fn point_in_triangle(px: f32, py: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let d1 = (px - b.0) * (a.1 - b.1) - (a.0 - b.0) * (py - b.1);
    let d2 = (px - c.0) * (b.1 - c.1) - (b.0 - c.0) * (py - c.1);
    let d3 = (px - a.0) * (c.1 - a.1) - (c.0 - a.0) * (py - a.1);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

pub fn app_icon_rgba() -> (u32, u32, Vec<u8>) {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let bg = BG_PANEL.to_srgba_unmultiplied();
    let fg = TEXT_PRIMARY.to_srgba_unmultiplied();
    let tail = ICON_TAIL_ACCENT.to_srgba_unmultiplied();
    let ear = ICON_EAR_ACCENT.to_srgba_unmultiplied();

    for y in 0..size {
        for x in 0..size {
            let off = ((y * size + x) * 4) as usize;
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let dx = px - 32.0;
            let dy = py - 32.0;
            let corner_x = (dx.abs() - 18.0).max(0.0);
            let corner_y = (dy.abs() - 18.0).max(0.0);
            if corner_x * corner_x + corner_y * corner_y <= 144.0 {
                rgba[off..off + 4].copy_from_slice(&bg);
            } else {
                continue;
            }

            let left_ear_outer =
                point_in_triangle(px, py, (14.0, 23.0), (17.0, 12.0), (25.0, 20.0));
            let right_ear_outer =
                point_in_triangle(px, py, (39.0, 20.0), (47.0, 12.0), (50.0, 23.0));
            let left_ear_inner =
                point_in_triangle(px, py, (16.5, 21.5), (18.0, 15.0), (23.0, 20.0));
            let right_ear_inner =
                point_in_triangle(px, py, (41.0, 20.0), (46.0, 15.0), (47.5, 21.5));

            if left_ear_outer || right_ear_outer {
                rgba[off..off + 4].copy_from_slice(&fg);
            }
            if left_ear_inner || right_ear_inner {
                rgba[off..off + 4].copy_from_slice(&ear);
            }

            let in_m_left = (15..=20).contains(&x) && (22..=46).contains(&y);
            let in_m_mid = (29..=34).contains(&x) && (24..=46).contains(&y);
            let in_m_right = (43..=48).contains(&x) && (24..=44).contains(&y);
            let in_m_arch_l = (17..=33).contains(&x) && (21..=26).contains(&y);
            let in_m_arch_r = (31..=47).contains(&x) && (21..=26).contains(&y);
            if in_m_left || in_m_mid || in_m_right || in_m_arch_l || in_m_arch_r {
                rgba[off..off + 4].copy_from_slice(&fg);
            }

            let tail_dx = px - 47.0;
            let tail_dy = py - 44.0;
            if tail_dx * tail_dx + tail_dy * tail_dy <= 30.0 {
                rgba[off..off + 4].copy_from_slice(&tail);
            }
        }
    }
    (size, size, rgba)
}
