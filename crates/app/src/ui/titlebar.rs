use egui::{
    Color32, CursorIcon, Frame, Margin, Order, Painter, PointerButton, Pos2, Rect, ResizeDirection,
    Rounding, Sense, Stroke, Vec2, ViewportCommand,
};

use crate::theme;

const RESIZE_MARGIN: f32 = 5.0;
const WIN_BTN_SIZE: Vec2 = Vec2::new(30.0, 24.0);

pub(super) fn handle_window_resize_and_border(ctx: &egui::Context) {
    let (is_maximized, is_fullscreen) = ctx.input(|i| {
        (
            i.viewport().maximized.unwrap_or(false),
            i.viewport().fullscreen.unwrap_or(false),
        )
    });
    if is_maximized || is_fullscreen {
        return;
    }

    let screen = ctx.screen_rect();
    if !crate::adapters::has_native_rounded_border() {
        let layer_id = egui::LayerId::new(Order::Foreground, egui::Id::new("mivio_window_border"));
        ctx.layer_painter(layer_id).rect_stroke(
            screen.shrink(0.5),
            Rounding::same(8.0),
            Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
        );
    }

    let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
    let Some(pos) = pointer_pos else {
        return;
    };

    let left = pos.x <= screen.left() + RESIZE_MARGIN;
    let right = pos.x >= screen.right() - RESIZE_MARGIN;
    let top = pos.y <= screen.top() + RESIZE_MARGIN;
    let bottom = pos.y >= screen.bottom() - RESIZE_MARGIN;

    let direction = match (left, right, top, bottom) {
        (true, _, true, _) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe)),
        (_, true, true, _) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw)),
        (true, _, _, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw)),
        (_, true, _, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe)),
        (true, _, _, _) => Some((ResizeDirection::West, CursorIcon::ResizeHorizontal)),
        (_, true, _, _) => Some((ResizeDirection::East, CursorIcon::ResizeHorizontal)),
        (_, _, true, _) => Some((ResizeDirection::North, CursorIcon::ResizeVertical)),
        (_, _, _, true) => Some((ResizeDirection::South, CursorIcon::ResizeVertical)),
        _ => None,
    };

    if let Some((dir, cursor)) = direction {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.button_pressed(PointerButton::Primary)) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

pub(super) fn render_boot_titlebar(ctx: &egui::Context, is_ja: bool) {
    let is_fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
    if is_fullscreen {
        return;
    }

    egui::TopBottomPanel::top("mivio_boot_titlebar")
        .exact_height(theme::TOP_BAR_HEIGHT)
        .frame(
            Frame::none()
                .fill(theme::BG_CANVAS)
                .inner_margin(Margin::symmetric(12.0, 0.0)),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.horizontal_centered(|ui| {
                paint_titlebar_brand(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    render_window_controls(ui, ctx, is_ja);
                    let rem = ui.available_size();
                    if rem.x > 8.0 {
                        let (_, resp) = ui.allocate_exact_size(
                            Vec2::new(rem.x, ui.available_height()),
                            Sense::click_and_drag(),
                        );
                        handle_drag_response(ctx, &resp);
                    }
                });
            });
        });
}

pub(super) fn paint_titlebar_brand(ui: &mut egui::Ui) {
    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
    paint_mini_cat_icon(ui.painter(), icon_rect);
    let brand_id = super::components::resolve_font(ui.ctx(), theme::brand_font_id(14.5));
    let text_w = ui.fonts(|f| {
        f.layout_no_wrap("mivio".to_owned(), brand_id.clone(), theme::TEXT_PRIMARY)
            .size()
            .x
    });
    let (word_rect, _) = ui.allocate_exact_size(Vec2::new(text_w + 2.0, 20.0), Sense::hover());
    super::components::draw_centered_label(
        ui.painter(),
        word_rect,
        "mivio",
        brand_id,
        theme::TEXT_PRIMARY,
        true,
    );
}

pub(super) fn handle_drag_response(ctx: &egui::Context, response: &egui::Response) {
    if response.double_clicked() {
        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
    } else if response.drag_started_by(PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

pub(super) fn render_window_controls(ui: &mut egui::Ui, ctx: &egui::Context, is_ja: bool) {
    let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;

        if window_control_button(ui, WindowButtonKind::Close, false)
            .on_hover_text(if is_ja { "閉じる" } else { "Close" })
            .clicked()
        {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }

        if window_control_button(ui, WindowButtonKind::Maximize, is_maximized)
            .on_hover_text(if is_maximized {
                if is_ja {
                    "元に戻す"
                } else {
                    "Restore"
                }
            } else if is_ja {
                "最大化"
            } else {
                "Maximize"
            })
            .clicked()
        {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
        }

        if window_control_button(ui, WindowButtonKind::Minimize, false)
            .on_hover_text(if is_ja { "最小化" } else { "Minimize" })
            .clicked()
        {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowButtonKind {
    Minimize,
    Maximize,
    Close,
}

fn window_control_button(
    ui: &mut egui::Ui,
    kind: WindowButtonKind,
    is_maximized: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(WIN_BTN_SIZE, Sense::click());
    let hovered = response.hovered();
    let fill = if hovered {
        if kind == WindowButtonKind::Close {
            theme::WINDOW_CLOSE_HOVER
        } else {
            theme::BG_CONTROL
        }
    } else {
        Color32::TRANSPARENT
    };
    let fg = if hovered {
        theme::TEXT_PURE_WHITE
    } else {
        theme::TEXT_SECONDARY
    };

    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, Rounding::same(6.0), fill);
    }

    let c = rect.center();
    let stroke = Stroke::new(1.3_f32, fg);
    match kind {
        WindowButtonKind::Minimize => {
            painter.line_segment(
                [Pos2::new(c.x - 4.5, c.y), Pos2::new(c.x + 4.5, c.y)],
                stroke,
            );
        }
        WindowButtonKind::Maximize => {
            if is_maximized {
                let back =
                    Rect::from_center_size(Pos2::new(c.x + 1.5, c.y - 1.5), Vec2::splat(7.0));
                let front =
                    Rect::from_center_size(Pos2::new(c.x - 1.5, c.y + 1.5), Vec2::splat(7.0));
                painter.rect_stroke(back, Rounding::same(1.0), stroke);
                painter.rect_filled(front, Rounding::same(1.0), theme::BG_CANVAS);
                painter.rect_stroke(front, Rounding::same(1.0), stroke);
            } else {
                let box_rect = Rect::from_center_size(c, Vec2::splat(8.5));
                painter.rect_stroke(box_rect, Rounding::same(1.2), stroke);
            }
        }
        WindowButtonKind::Close => {
            let d = 4.2;
            painter.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                stroke,
            );
        }
    }

    response
}

fn paint_mini_cat_icon(painter: &Painter, rect: Rect) {
    let s = rect.width() / 24.0;
    let p = |x: f32, y: f32| Pos2::new(rect.left() + x * s, rect.top() + y * s);

    painter.rect_filled(rect, Rounding::same(4.5 * s), theme::BG_PANEL);
    painter.rect_stroke(
        rect,
        Rounding::same(4.5 * s),
        Stroke::new(0.8 * s, theme::BG_HOVER),
    );

    painter.add(egui::Shape::convex_polygon(
        vec![p(6.4, 9.6), p(7.4, 5.4), p(10.4, 8.6)],
        theme::ICON_EAR_OUTER,
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![p(7.1, 9.0), p(7.7, 6.8), p(9.5, 8.6)],
        theme::ICON_EAR_ACCENT,
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![p(17.6, 9.6), p(16.6, 5.4), p(13.6, 8.6)],
        theme::ICON_EAR_OUTER,
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![p(16.9, 9.0), p(16.3, 6.8), p(14.5, 8.6)],
        theme::ICON_EAR_ACCENT,
        Stroke::NONE,
    ));

    let m_stroke = Stroke::new(2.2 * s, theme::TEXT_PURE_WHITE);
    painter.line_segment([p(7.2, 17.6), p(7.2, 11.4)], m_stroke);
    painter.line_segment([p(7.2, 11.4), p(9.6, 9.8)], m_stroke);
    painter.line_segment([p(9.6, 9.8), p(12.0, 11.4)], m_stroke);
    painter.line_segment([p(12.0, 11.4), p(12.0, 17.6)], m_stroke);
    painter.line_segment([p(12.0, 11.4), p(14.4, 9.8)], m_stroke);
    painter.line_segment([p(14.4, 9.8), p(16.8, 11.4)], m_stroke);
    painter.line_segment([p(16.8, 11.4), p(16.8, 14.2)], m_stroke);
    painter.circle_filled(p(16.8, 17.5), 1.3 * s, theme::ICON_TAIL_ACCENT);
}
