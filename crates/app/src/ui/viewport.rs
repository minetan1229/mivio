use egui::{Color32, FontId, Painter, PointerButton, Pos2, Rect, Rounding, Sense, Vec2};
use mivio_core::format::build_hud_readout;
use mivio_core::state::{AppPhase, VideoSession};

use crate::theme;

use super::{MivioUi, ZoomMode, ZOOM_MAX, ZOOM_MIN, ZOOM_STEP_FACTOR};

impl MivioUi {
    pub(super) fn render_video_viewport(&mut self, ui: &mut egui::Ui) {
        let full_rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(full_rect, Sense::click_and_drag());

        if response.double_clicked() {
            self.zoom_mode = match self.zoom_mode {
                ZoomMode::Fit => ZoomMode::Scale(1.0),
                ZoomMode::Scale(_) => ZoomMode::Fit,
            };
            self.pan_offset = Vec2::ZERO;
        }

        let safe_rect = full_rect.shrink(theme::VIEWPORT_SAFE_MARGIN);
        let ppp = ui.ctx().pixels_per_point();
        let frame_dims = match &self.state.phase {
            AppPhase::Ready { session, .. } => session
                .current_frame
                .as_ref()
                .map(|f| (f.width, f.height, session.metadata.display_aspect_ratio())),
            _ => None,
        };

        if (response.dragged_by(PointerButton::Primary)
            || response.dragged_by(PointerButton::Middle))
            && !matches!(self.zoom_mode, ZoomMode::Fit)
        {
            self.pan_offset += response.drag_delta();
        }

        if response.hovered() {
            let scroll_y = ui.ctx().input(|i| i.raw_scroll_delta.y);
            if scroll_y != 0.0 {
                let factor = if scroll_y > 0.0 {
                    ZOOM_STEP_FACTOR
                } else {
                    1.0 / ZOOM_STEP_FACTOR
                };
                let old_scale = match self.zoom_mode {
                    ZoomMode::Fit => frame_dims
                        .map(|(w, h, dar)| compute_fit_scale(safe_rect.size(), w, h, dar, ppp))
                        .unwrap_or(1.0),
                    ZoomMode::Scale(s) => s,
                };
                let new_scale = (old_scale * factor).clamp(ZOOM_MIN, ZOOM_MAX);
                self.zoom_mode = ZoomMode::Scale(new_scale);
                if let Some(hover_pos) = response.hover_pos() {
                    let rel = hover_pos - safe_rect.center() - self.pan_offset;
                    let ratio = new_scale / old_scale.max(0.01);
                    self.pan_offset -= rel * (ratio - 1.0);
                }
            }
        }

        if let Some((fw, fh, dar)) = frame_dims {
            let draw_size =
                compute_video_draw_size(safe_rect.size(), fw, fh, dar, self.zoom_mode, ppp);
            self.pan_offset = clamp_pan_offset(self.pan_offset, draw_size, safe_rect.size());
        }

        let painter = ui.painter_at(full_rect);
        painter.rect_filled(full_rect, 0.0, theme::BG_CANVAS);

        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };

        if let (Some(tex), Some(frame)) =
            (self.frame_texture.as_ref(), session.current_frame.as_ref())
        {
            let target_size = compute_video_draw_size(
                safe_rect.size(),
                frame.width,
                frame.height,
                session.metadata.display_aspect_ratio(),
                self.zoom_mode,
                ppp,
            );
            let center = safe_rect.center() + self.pan_offset;
            let draw_rect = Rect::from_center_size(center, target_size);
            let clipped = ui.painter_at(safe_rect);
            clipped.image(
                tex.id(),
                draw_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        if self.state.hud_visible {
            self.paint_minimal_hud(&painter, safe_rect, session);
        }

        if ui.ctx().screen_rect().width() < theme::COMPACT_WIDTH_THRESHOLD {
            if let Some(notice) = &self.state.status_notice {
                paint_compact_notice(&painter, safe_rect, notice);
            }
        }
    }

    fn paint_minimal_hud(&self, painter: &Painter, safe_rect: Rect, session: &VideoSession) {
        let Some(hud) =
            build_hud_readout(&session.index, session.displayed_frame, session.t0_frame)
        else {
            return;
        };

        let mut lines = vec![
            (
                format!("{}   {}", hud.frame_position, hud.timecode),
                theme::TEXT_PRIMARY,
            ),
            (
                format!(
                    "{}   {}   {}",
                    hud.t0_label, hud.delta_frames_label, hud.delta_time_label
                ),
                theme::TEXT_SECONDARY,
            ),
            (hud.dt_prev_label, theme::TEXT_SECONDARY),
        ];
        if !hud.anomalies.is_empty() {
            let flags: Vec<&str> = hud.anomalies.iter().map(|a| a.as_str()).collect();
            lines.push((
                format!("ANOMALY: {}", flags.join(" · ")),
                theme::STATUS_WARN,
            ));
        }

        let font = FontId::monospace(13.0);
        let pad_x = 10.0;
        let pad_y = 6.0;
        let line_gap = 2.0;

        let galleys: Vec<_> = lines
            .into_iter()
            .map(|(text, color)| (painter.layout_no_wrap(text, font.clone(), color), color))
            .collect();

        let max_text_w = galleys
            .iter()
            .map(|(g, _)| g.size().x)
            .fold(0.0_f32, f32::max);
        let total_text_h: f32 = galleys.iter().map(|(g, _)| g.size().y).sum::<f32>()
            + line_gap * galleys.len().saturating_sub(1) as f32;

        let box_w = (max_text_w + pad_x * 2.0).min(safe_rect.width().max(40.0));
        let box_h = total_text_h + pad_y * 2.0;

        let hud_rect = Rect::from_min_size(
            Pos2::new(safe_rect.left() + 8.0, safe_rect.top() + 8.0),
            Vec2::new(box_w, box_h),
        );
        let rounding = Rounding::same(theme::RADIUS_HUD);
        painter.add(theme::hud_shadow().as_shape(hud_rect, rounding));
        painter.rect_filled(hud_rect, rounding, theme::HUD_BACKING);

        let mut y = hud_rect.top() + pad_y;
        for (galley, color) in galleys {
            let h = galley.size().y;
            painter.galley(Pos2::new(hud_rect.left() + pad_x, y), galley, color);
            y += h + line_gap;
        }
    }
}

fn paint_compact_notice(painter: &Painter, safe_rect: Rect, notice: &str) {
    let font = FontId::proportional(11.5);
    let galley = painter.layout_no_wrap(notice.to_string(), font, theme::ACCENT_PRIMARY);
    let pad = Vec2::new(10.0, 5.0);
    let size = Vec2::new(
        (galley.size().x + pad.x * 2.0).min(safe_rect.width().max(40.0)),
        galley.size().y + pad.y * 2.0,
    );
    let rect = Rect::from_min_size(
        Pos2::new(safe_rect.left() + 8.0, safe_rect.bottom() - size.y - 8.0),
        size,
    );
    let rounding = Rounding::same(theme::RADIUS_CONTROL);
    painter.rect_filled(rect, rounding, theme::HUD_BACKING);
    painter.galley(rect.min + pad, galley, theme::ACCENT_PRIMARY);
}

pub fn compute_fit_scale(
    avail: Vec2,
    width: u32,
    height: u32,
    dar: (u64, u64),
    pixels_per_point: f32,
) -> f32 {
    let fit_size =
        compute_video_draw_size(avail, width, height, dar, ZoomMode::Fit, pixels_per_point);
    let h = height.max(1) as f32;
    let ppp = pixels_per_point.max(0.5);
    ((fit_size.y * ppp) / h).clamp(ZOOM_MIN, ZOOM_MAX)
}

pub fn clamp_pan_offset(pan: Vec2, draw_size: Vec2, safe_size: Vec2) -> Vec2 {
    let max_x = (draw_size.x * 0.5).max(0.0);
    let max_y = (draw_size.y * 0.5).max(0.0);
    let limit_x = (max_x + safe_size.x * 0.25).max(0.0);
    let limit_y = (max_y + safe_size.y * 0.25).max(0.0);
    Vec2::new(
        pan.x.clamp(-limit_x, limit_x),
        pan.y.clamp(-limit_y, limit_y),
    )
}

pub fn compute_video_draw_size(
    avail: Vec2,
    width: u32,
    height: u32,
    dar: (u64, u64),
    zoom_mode: ZoomMode,
    pixels_per_point: f32,
) -> Vec2 {
    let w = width.max(1) as f32;
    let h = height.max(1) as f32;
    let dar_ratio = if dar.0 > 0 && dar.1 > 0 {
        (dar.0 as f32) / (dar.1 as f32)
    } else {
        w / h
    };
    match zoom_mode {
        ZoomMode::Fit => {
            let avail_w = avail.x.max(1.0);
            let avail_h = avail.y.max(1.0);
            if avail_w / avail_h > dar_ratio {
                Vec2::new(avail_h * dar_ratio, avail_h)
            } else {
                Vec2::new(avail_w, avail_w / dar_ratio)
            }
        }
        ZoomMode::Scale(s) => {
            let ppp = pixels_per_point.max(0.5);
            let draw_h = h * s / ppp;
            Vec2::new(draw_h * dar_ratio, draw_h)
        }
    }
}
