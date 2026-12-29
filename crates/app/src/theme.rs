use std::sync::Arc;

use egui::{
    Color32, FontFamily, FontId, Margin, Rounding, Shadow, Stroke, Style, TextStyle, Visuals,
};

const BRAND_FONT_NAME: &str = "mivio_brand_rubik";
const BRAND_FONT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Rubik-Bold.ttf");
const UI_REGULAR_NAME: &str = "mivio_biz_udpgothic_regular";
const UI_REGULAR_BYTES: &[u8] = include_bytes!("../../../assets/fonts/BIZUDPGothic-Regular.ttf");
const UI_BOLD_NAME: &str = "mivio_biz_udpgothic_bold";
const UI_BOLD_BYTES: &[u8] = include_bytes!("../../../assets/fonts/BIZUDPGothic-Bold.ttf");
const MONO_REGULAR_NAME: &str = "mivio_jetbrains_mono_regular";
const MONO_REGULAR_BYTES: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");
const MONO_BOLD_NAME: &str = "mivio_jetbrains_mono_bold";
const MONO_BOLD_BYTES: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf");

pub const BG_CANVAS: Color32 = Color32::from_rgb(0x0F, 0x11, 0x15);
pub const BG_PANEL: Color32 = Color32::from_rgb(0x18, 0x1A, 0x20);
pub const BG_CARD: Color32 = Color32::from_rgb(0x20, 0x23, 0x2B);
pub const BG_CONTROL: Color32 = Color32::from_rgb(0x2A, 0x2E, 0x38);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x34, 0x39, 0x46);
pub const BG_ACTIVE: Color32 = Color32::from_rgb(0x40, 0x46, 0x54);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgba_premultiplied(0x1A, 0x1A, 0x1A, 0x1A);
pub const BORDER_STRONG: Color32 = Color32::from_rgba_premultiplied(0x33, 0x33, 0x33, 0x33);
pub const BORDER_FOCUS: Color32 = Color32::from_rgba_premultiplied(0x8A, 0x8C, 0x8E, 0x99);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF1, 0xF3, 0xF5);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x9C, 0xA3, 0xAF);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x7E, 0x85, 0x94);
pub const ACCENT_INTERACTIVE: Color32 = Color32::from_rgb(0xE5, 0xE7, 0xEB);
pub const TEXT_ON_INTERACTIVE: Color32 = Color32::from_rgb(0x0E, 0x11, 0x14);
pub const ACCENT_PRIMARY: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
pub const TEXT_ON_ACCENT: Color32 = Color32::from_rgb(0x0E, 0x11, 0x14);
pub const ACCENT_TINT: Color32 = Color32::from_rgba_premultiplied(0x07, 0x1E, 0x16, 0x24);
pub const ACCENT_T0_MARKER: Color32 = Color32::from_rgba_premultiplied(0x25, 0x94, 0x6B, 0xB3);
pub const SURFACE_TINT_ACTIVE: Color32 = Color32::from_rgba_premultiplied(0x28, 0x2A, 0x2E, 0x40);
pub const HUD_BACKING: Color32 = Color32::from_rgba_premultiplied(0x10, 0x12, 0x15, 0xD4);
pub const STATUS_WARN: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
pub const STATUS_WARN_TINT: Color32 = Color32::from_rgba_premultiplied(0x28, 0x1E, 0x06, 0x28);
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
pub const OVERLAY_FIT_CURVE: Color32 = Color32::from_rgba_premultiplied(0x27, 0x9E, 0x73, 0xBF);
pub const OVERLAY_ROI_CIRCLE: Color32 = Color32::from_rgba_premultiplied(0x64, 0x4C, 0x0E, 0x66);

pub const RADIUS_DOCK: f32 = 14.0;
pub const RADIUS_CARD: f32 = 10.0;
pub const RADIUS_HUD: f32 = 10.0;
pub const RADIUS_CONTROL: f32 = 7.0;
pub const RADIUS_PILL: f32 = 16.0;

pub const TOP_BAR_HEIGHT: f32 = 42.0;
pub const TOP_BAR_CONTROL_HEIGHT: f32 = 26.0;
pub const TOP_BAR_PILL_HEIGHT: f32 = 22.0;
pub const RIGHT_PANEL_TAB_HEIGHT: f32 = 30.0;
pub const TIMELINE_HEIGHT: f32 = 36.0;
pub const TRANSPORT_HEIGHT: f32 = 40.0;
pub const STATUS_BAR_HEIGHT: f32 = 26.0;
pub const DOCK_OUTER_MARGIN: f32 = 10.0;
pub const DOCK_MAX_WIDTH: f32 = 960.0;
pub const DETAIL_PANEL_WIDTH: f32 = 328.0;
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
    visuals.faint_bg_color = BG_CARD;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.warn_fg_color = STATUS_WARN;
    visuals.error_fg_color = STATUS_ERR;

    visuals.window_rounding = Rounding::same(RADIUS_CARD);
    visuals.menu_rounding = Rounding::same(RADIUS_CARD);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.window_shadow = transient_shadow();
    visuals.popup_shadow = transient_shadow();

    visuals.selection.bg_fill = SURFACE_TINT_ACTIVE;
    visuals.selection.stroke = Stroke::new(1.0_f32, BORDER_FOCUS);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.rounding = Rounding::same(RADIUS_CONTROL);

    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = Rounding::same(RADIUS_CONTROL);

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.rounding = Rounding::same(RADIUS_CONTROL);

    visuals.widgets.active.bg_fill = BG_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, BORDER_FOCUS);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.rounding = Rounding::same(RADIUS_CONTROL);

    let mut style = Style {
        visuals,
        ..Style::default()
    };

    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.window_margin = Margin::same(12.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size = egui::vec2(32.0, 28.0);
    style.spacing.slider_width = 132.0;

    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(18.0, FontFamily::Name(Arc::from("ui_bold"))),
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
        FontId::new(12.5, FontFamily::Monospace),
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

pub fn ui_bold_font_id(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("ui_bold")))
}

pub fn mono_bold_font_id(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("mono_bold")))
}

fn build_font_definitions(extra: Option<(String, Vec<u8>)>) -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::empty();
    fonts.font_data.insert(
        BRAND_FONT_NAME.to_string(),
        egui::FontData::from_static(BRAND_FONT_BYTES),
    );
    fonts.font_data.insert(
        UI_REGULAR_NAME.to_string(),
        egui::FontData::from_static(UI_REGULAR_BYTES),
    );
    fonts.font_data.insert(
        UI_BOLD_NAME.to_string(),
        egui::FontData::from_static(UI_BOLD_BYTES),
    );
    fonts.font_data.insert(
        MONO_REGULAR_NAME.to_string(),
        egui::FontData::from_static(MONO_REGULAR_BYTES),
    );
    fonts.font_data.insert(
        MONO_BOLD_NAME.to_string(),
        egui::FontData::from_static(MONO_BOLD_BYTES),
    );

    let mut proportional = vec![UI_REGULAR_NAME.to_string()];
    let mut ui_bold = vec![UI_BOLD_NAME.to_string(), UI_REGULAR_NAME.to_string()];
    let mut monospace = vec![MONO_REGULAR_NAME.to_string(), UI_REGULAR_NAME.to_string()];
    let mut mono_bold = vec![MONO_BOLD_NAME.to_string(), UI_BOLD_NAME.to_string()];

    if let Some((name, bytes)) = extra {
        fonts
            .font_data
            .insert(name.clone(), egui::FontData::from_owned(bytes));
        proportional.push(name.clone());
        ui_bold.push(name.clone());
        monospace.push(name.clone());
        mono_bold.push(name);
    }

    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("ui_bold")), ui_bold);
    fonts.families.insert(FontFamily::Monospace, monospace);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("mono_bold")), mono_bold);
    fonts.families.insert(
        FontFamily::Name(Arc::from("brand")),
        vec![BRAND_FONT_NAME.to_string()],
    );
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
    let ear_outer = ICON_EAR_OUTER.to_srgba_unmultiplied();
    let ear_inner = ICON_EAR_ACCENT.to_srgba_unmultiplied();
    let tail = ICON_TAIL_ACCENT.to_srgba_unmultiplied();
    let white = TEXT_PURE_WHITE.to_srgba_unmultiplied();

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;

            let corner_r = 14.0_f32;
            let dx = if fx < corner_r {
                corner_r - fx
            } else if fx > size as f32 - corner_r {
                fx - (size as f32 - corner_r)
            } else {
                0.0
            };
            let dy = if fy < corner_r {
                corner_r - fy
            } else if fy > size as f32 - corner_r {
                fy - (size as f32 - corner_r)
            } else {
                0.0
            };
            let in_card = dx * dx + dy * dy <= corner_r * corner_r;
            let mut px = [0u8; 4];
            if in_card {
                px = bg;
                if point_in_triangle(fx, fy, (13.0, 27.0), (19.0, 11.0), (30.0, 21.0))
                    || point_in_triangle(fx, fy, (51.0, 27.0), (45.0, 11.0), (34.0, 21.0))
                {
                    px = ear_outer;
                }
                if point_in_triangle(fx, fy, (16.5, 24.5), (20.2, 15.0), (27.0, 21.5))
                    || point_in_triangle(fx, fy, (47.5, 24.5), (43.8, 15.0), (37.0, 21.5))
                {
                    px = ear_inner;
                }

                let in_left_leg = (15.0..=21.5).contains(&fx) && (27.0..=48.0).contains(&fy);
                let in_mid_leg = (29.0..=35.0).contains(&fx) && (30.0..=48.0).contains(&fy);
                let in_right_leg = (42.5..=49.0).contains(&fx) && (27.0..=48.0).contains(&fy);
                let in_arch_left = (15.0..=35.0).contains(&fx) && (25.0..=31.0).contains(&fy);
                let in_arch_right = (29.0..=49.0).contains(&fx) && (25.0..=31.0).contains(&fy);
                if in_left_leg || in_mid_leg || in_right_leg || in_arch_left || in_arch_right {
                    px = white;
                }

                let tdx = fx - 50.5;
                let tdy = fy - 48.0;
                if tdx * tdx + tdy * tdy <= 14.5 {
                    px = tail;
                }
            }

            let offset = ((y * size + x) * 4) as usize;
            rgba[offset..offset + 4].copy_from_slice(&px);
        }
    }
    (size, size, rgba)
}
