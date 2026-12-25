use egui::{
    Color32, FontId, Frame, Margin, Painter, Pos2, Rect, Response, Rounding, Sense, Stroke, Vec2,
};

use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    ActiveToggle,
    Success,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TransportIcon {
    SkipStart,
    StepBack10,
    StepBack1,
    Play,
    Pause,
    StepFwd1,
    StepFwd10,
    SkipEnd,
}

pub(super) fn snap_px(v: f32, ppp: f32) -> f32 {
    (v * ppp).round() / ppp
}

pub(super) fn resolve_font(ctx: &egui::Context, font: FontId) -> FontId {
    let available = ctx.fonts(|f| f.families().contains(&font.family));
    if available {
        font
    } else {
        FontId::new(font.size, egui::FontFamily::Proportional)
    }
}

pub(super) fn optical_center_offset_y(painter: &Painter, font: &FontId) -> f32 {
    let resolved = resolve_font(painter.ctx(), font.clone());
    let ref_galley = painter.layout_no_wrap("H漢".to_owned(), resolved, theme::TEXT_PRIMARY);
    if ref_galley.mesh_bounds.is_positive() {
        ref_galley.mesh_bounds.center().y
    } else {
        ref_galley.size().y * 0.5
    }
}

pub(super) fn draw_centered_label(
    painter: &Painter,
    rect: Rect,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    per_glyph_bounds: bool,
) {
    let resolved = resolve_font(painter.ctx(), font);
    let galley = painter.layout_no_wrap(text.into(), resolved.clone(), color);
    let center_y = if per_glyph_bounds && galley.mesh_bounds.is_positive() {
        galley.mesh_bounds.center().y
    } else {
        optical_center_offset_y(painter, &resolved)
    };
    let ppp = painter.ctx().pixels_per_point();
    let x = snap_px(rect.center().x - galley.size().x * 0.5, ppp);
    let y = snap_px(rect.center().y - center_y, ppp);
    painter.galley(Pos2::new(x, y), galley, color);
}

pub(super) fn studio_button(
    ui: &mut egui::Ui,
    text: &str,
    kind: ButtonKind,
    size: Vec2,
) -> Response {
    let font = match kind {
        ButtonKind::Primary | ButtonKind::Success | ButtonKind::ActiveToggle => {
            theme::ui_bold_font_id(12.5)
        }
        ButtonKind::Secondary | ButtonKind::Ghost => {
            FontId::new(12.5, egui::FontFamily::Proportional)
        }
    };
    let resolved = resolve_font(ui.ctx(), font);
    let pad_x = 12.0;
    let width = if size.x > 0.0 {
        size.x
    } else {
        let text_w = ui.fonts(|f| {
            f.layout_no_wrap(text.to_owned(), resolved.clone(), theme::TEXT_PRIMARY)
                .size()
                .x
        });
        (text_w + pad_x * 2.0).max(36.0)
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, size.y), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let down = response.is_pointer_button_down_on();
        let (fill, stroke, text_color) = match kind {
            ButtonKind::Primary => {
                let bg = if down {
                    theme::TEXT_SECONDARY
                } else if hovered {
                    theme::TEXT_PURE_WHITE
                } else {
                    theme::ACCENT_INTERACTIVE
                };
                (bg, Stroke::NONE, theme::TEXT_ON_INTERACTIVE)
            }
            ButtonKind::Success => {
                let bg = if down {
                    theme::with_alpha(theme::ACCENT_PRIMARY, 0.80)
                } else if hovered {
                    theme::with_alpha(theme::ACCENT_PRIMARY, 0.92)
                } else {
                    theme::ACCENT_PRIMARY
                };
                (bg, Stroke::NONE, theme::TEXT_ON_ACCENT)
            }
            ButtonKind::Secondary => {
                let bg = if down {
                    theme::BG_ACTIVE
                } else if hovered {
                    theme::BG_HOVER
                } else {
                    theme::BG_CONTROL
                };
                let rim = if hovered {
                    theme::BORDER_STRONG
                } else {
                    theme::BORDER_SUBTLE
                };
                (bg, Stroke::new(1.0_f32, rim), theme::TEXT_PRIMARY)
            }
            ButtonKind::ActiveToggle => {
                let bg = if down {
                    theme::BG_ACTIVE
                } else if hovered {
                    theme::BG_HOVER
                } else {
                    theme::BG_ACTIVE
                };
                (
                    bg,
                    Stroke::new(1.0_f32, theme::BORDER_STRONG),
                    theme::TEXT_PRIMARY,
                )
            }
            ButtonKind::Ghost => {
                let bg = if down {
                    theme::BG_ACTIVE
                } else if hovered {
                    theme::BG_HOVER
                } else {
                    Color32::TRANSPARENT
                };
                let fg = if hovered || down {
                    theme::TEXT_PRIMARY
                } else {
                    theme::TEXT_SECONDARY
                };
                (bg, Stroke::NONE, fg)
            }
        };
        let painter = ui.painter();
        painter.rect(rect, Rounding::same(theme::RADIUS_CONTROL), fill, stroke);
        draw_centered_label(painter, rect, text, resolved, text_color, false);
    }
    response
}

pub(super) fn segmented_tabs(
    ui: &mut egui::Ui,
    items: &[&str],
    active_idx: usize,
    total_width: Option<f32>,
    height: f32,
) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let font_regular = resolve_font(ui.ctx(), FontId::new(12.0, egui::FontFamily::Proportional));
    let font_bold = resolve_font(ui.ctx(), theme::ui_bold_font_id(12.0));
    let pad = 3.0;
    let item_widths: Vec<f32> = if let Some(w) = total_width {
        let inner = (w - pad * 2.0).max(40.0);
        vec![inner / items.len() as f32; items.len()]
    } else {
        items
            .iter()
            .map(|label| {
                let tw = ui.fonts(|f| {
                    f.layout_no_wrap((*label).to_owned(), font_bold.clone(), theme::TEXT_PRIMARY)
                        .size()
                        .x
                });
                (tw + 22.0).max(68.0)
            })
            .collect()
    };
    let outer_w = total_width.unwrap_or_else(|| item_widths.iter().sum::<f32>() + pad * 2.0);
    let (outer_rect, _) = ui.allocate_exact_size(Vec2::new(outer_w, height), Sense::hover());

    let mut clicked = None;
    let painter = ui.painter();
    painter.rect(
        outer_rect,
        Rounding::same(theme::RADIUS_CONTROL + 2.0),
        theme::BG_PANEL,
        Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
    );

    let mut x = outer_rect.left() + pad;
    let inner_h = (height - pad * 2.0).max(16.0);
    for (idx, (label, seg_w)) in items.iter().zip(item_widths.iter()).enumerate() {
        let seg_rect = Rect::from_min_size(
            Pos2::new(x, outer_rect.top() + pad),
            Vec2::new(*seg_w, inner_h),
        );
        let resp = ui.interact(
            seg_rect,
            ui.id().with(("mivio_seg", idx, *label)),
            Sense::click(),
        );
        if resp.clicked() {
            clicked = Some(idx);
        }
        let is_active = idx == active_idx;
        let fill = if is_active {
            theme::BG_CONTROL
        } else if resp.hovered() {
            theme::BG_CARD
        } else {
            Color32::TRANSPARENT
        };
        let stroke = if is_active {
            Stroke::new(1.0_f32, theme::BORDER_STRONG)
        } else {
            Stroke::NONE
        };
        let fg = if is_active || resp.hovered() {
            theme::TEXT_PRIMARY
        } else {
            theme::TEXT_SECONDARY
        };
        let font = if is_active {
            font_bold.clone()
        } else {
            font_regular.clone()
        };
        let painter = ui.painter();
        if fill != Color32::TRANSPARENT {
            painter.rect(
                seg_rect,
                Rounding::same(theme::RADIUS_CONTROL),
                fill,
                stroke,
            );
        }
        draw_centered_label(painter, seg_rect, *label, font, fg, false);
        x += *seg_w;
    }
    clicked
}

pub(super) fn status_pill(
    ui: &mut egui::Ui,
    text: &str,
    fg: Color32,
    bg: Color32,
    border: Color32,
    height: f32,
) {
    let font = resolve_font(ui.ctx(), theme::ui_bold_font_id(11.0));
    let text_w = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font.clone(), fg).size().x);
    let width = (text_w + 16.0).max(28.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            Rounding::same(height * 0.5),
            bg,
            Stroke::new(1.0_f32, border),
        );
        draw_centered_label(painter, rect, text, font, fg, false);
    }
}

pub(super) fn studio_card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::none()
        .fill(theme::BG_CARD)
        .rounding(Rounding::same(theme::RADIUS_CARD))
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .inner_margin(Margin::same(10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

pub(super) fn transport_icon_button(
    ui: &mut egui::Ui,
    icon: TransportIcon,
    primary: bool,
    size: Vec2,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let down = response.is_pointer_button_down_on();
        let (fill, fg, rounding) = if primary {
            let bg = if down {
                theme::TEXT_SECONDARY
            } else if hovered {
                theme::TEXT_PURE_WHITE
            } else {
                theme::ACCENT_INTERACTIVE
            };
            (bg, theme::TEXT_ON_INTERACTIVE, Rounding::same(size.y * 0.5))
        } else {
            let bg = if down {
                theme::BG_ACTIVE
            } else if hovered {
                theme::BG_HOVER
            } else {
                Color32::TRANSPARENT
            };
            let color = if hovered || down {
                theme::TEXT_PRIMARY
            } else {
                theme::TEXT_SECONDARY
            };
            (bg, color, Rounding::same(theme::RADIUS_CONTROL))
        };
        let painter = ui.painter();
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(rect, rounding, fill);
        }
        paint_transport_icon(painter, rect.center(), icon, fg);
    }
    response
}

fn paint_transport_icon(painter: &Painter, c: Pos2, icon: TransportIcon, color: Color32) {
    let stroke = Stroke::new(1.6_f32, color);
    match icon {
        TransportIcon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - 4.0, c.y - 6.0),
                    Pos2::new(c.x + 6.0, c.y),
                    Pos2::new(c.x - 4.0, c.y + 6.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        TransportIcon::Pause => {
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - 3.5, c.y), Vec2::new(3.0, 11.0)),
                Rounding::same(1.0),
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + 3.5, c.y), Vec2::new(3.0, 11.0)),
                Rounding::same(1.0),
                color,
            );
        }
        TransportIcon::StepBack1 => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x + 3.5, c.y - 5.0),
                    Pos2::new(c.x - 3.5, c.y),
                    Pos2::new(c.x + 3.5, c.y + 5.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        TransportIcon::StepFwd1 => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - 3.5, c.y - 5.0),
                    Pos2::new(c.x + 3.5, c.y),
                    Pos2::new(c.x - 3.5, c.y + 5.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        TransportIcon::StepBack10 => {
            for dx in [-3.0_f32, 3.0_f32] {
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        Pos2::new(c.x + dx + 2.5, c.y - 4.5),
                        Pos2::new(c.x + dx - 3.0, c.y),
                        Pos2::new(c.x + dx + 2.5, c.y + 4.5),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        TransportIcon::StepFwd10 => {
            for dx in [-3.0_f32, 3.0_f32] {
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        Pos2::new(c.x + dx - 2.5, c.y - 4.5),
                        Pos2::new(c.x + dx + 3.0, c.y),
                        Pos2::new(c.x + dx - 2.5, c.y + 4.5),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        TransportIcon::SkipStart => {
            painter.line_segment(
                [
                    Pos2::new(c.x - 4.5, c.y - 5.0),
                    Pos2::new(c.x - 4.5, c.y + 5.0),
                ],
                stroke,
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x + 4.5, c.y - 5.0),
                    Pos2::new(c.x - 2.5, c.y),
                    Pos2::new(c.x + 4.5, c.y + 5.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        TransportIcon::SkipEnd => {
            painter.line_segment(
                [
                    Pos2::new(c.x + 4.5, c.y - 5.0),
                    Pos2::new(c.x + 4.5, c.y + 5.0),
                ],
                stroke,
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(c.x - 4.5, c.y - 5.0),
                    Pos2::new(c.x + 2.5, c.y),
                    Pos2::new(c.x - 4.5, c.y + 5.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
    }
}
