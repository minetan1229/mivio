use egui::{
    Color32, FontId, Key, Painter, PointerButton, Pos2, Rect, Rounding, Sense, Stroke, Vec2,
};
use mivio_core::format::build_hud_readout;
use mivio_core::state::{AppPhase, VideoSession};
use mivio_core::tracking::{FloorLine, Point2D};

use crate::theme;

use super::tracking_panel::session_kinematics;
use super::viewport_primitives::{
    build_direction_overlay, DirectionOverlayInput, DirectionOverlayPlan, ScreenPt, ScreenRect,
};
use super::{DragTarget, MivioUi, ToolMode, ZoomMode, ZOOM_MAX, ZOOM_MIN, ZOOM_STEP_FACTOR};

const HANDLE_HIT_RADIUS_PT: f32 = 10.0;

impl MivioUi {
    pub(super) fn render_video_viewport(&mut self, ui: &mut egui::Ui) {
        let full_rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(full_rect, Sense::click_and_drag());

        if self.tool_mode == ToolMode::Inspect && response.double_clicked() {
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

        let space_held = ui.ctx().input(|i| i.key_down(Key::Space));
        let pan_requested = response.dragged_by(PointerButton::Middle)
            || (response.dragged_by(PointerButton::Primary)
                && (self.tool_mode == ToolMode::Inspect || space_held));

        if pan_requested && !matches!(self.zoom_mode, ZoomMode::Fit) {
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

        let draw_rect_opt = frame_dims.map(|(fw, fh, dar)| {
            let target_size =
                compute_video_draw_size(safe_rect.size(), fw, fh, dar, self.zoom_mode, ppp);
            let center = safe_rect.center() + self.pan_offset;
            (Rect::from_center_size(center, target_size), fw, fh)
        });

        if self.tool_mode != ToolMode::Inspect && !space_held {
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if let Some((draw_rect, fw, fh)) = draw_rect_opt {
                self.handle_viewport_measurement_pointer(&response, draw_rect, fw, fh);
            }
        }

        let painter = ui.painter_at(full_rect);
        painter.rect_filled(full_rect, 0.0, theme::BG_CANVAS);

        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };

        if let (Some(tex), Some((draw_rect, fw, fh))) = (self.frame_texture.as_ref(), draw_rect_opt)
        {
            let clipped = ui.painter_at(safe_rect);
            clipped.image(
                tex.id(),
                draw_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            let confirmed = session.tracking.confirmed_samples();
            let dir_plan = build_direction_overlay(
                &confirmed,
                DirectionOverlayInput {
                    draw_rect: ScreenRect::new(
                        draw_rect.min.x,
                        draw_rect.min.y,
                        draw_rect.max.x,
                        draw_rect.max.y,
                    ),
                    safe_rect: ScreenRect::new(
                        safe_rect.min.x,
                        safe_rect.min.y,
                        safe_rect.max.x,
                        safe_rect.max.y,
                    ),
                    frame_width: fw,
                    frame_height: fh,
                    sar_num: session.metadata.sar_num,
                    sar_den: session.metadata.sar_den,
                    time_base: session.index.time_base(),
                    scale_px_per_m: session
                        .tracking
                        .scale_px_per_m(session.metadata.sar_num, session.metadata.sar_den),
                    y_axis_mode: self.state.y_axis_mode,
                    active_frame: session.displayed_frame,
                },
            );
            paint_tracking_overlays(
                &clipped,
                draw_rect,
                fw,
                fh,
                session,
                self.tool_mode,
                self.auto_snap_assist,
                self.prefs.language.is_ja(),
                &dir_plan,
            );
            let compass_rect = Rect::from_min_max(
                Pos2::new(
                    dir_plan.compass.box_rect.min_x,
                    dir_plan.compass.box_rect.min_y,
                ),
                Pos2::new(
                    dir_plan.compass.box_rect.max_x,
                    dir_plan.compass.box_rect.max_y,
                ),
            );
            paint_compass_overlay(&painter, &dir_plan);
            let compass_resp = ui.interact(
                compass_rect,
                ui.make_persistent_id("mivio_compass_toggle"),
                Sense::click(),
            );
            if compass_resp.clicked() {
                self.state.y_axis_mode = self.state.y_axis_mode.toggle();
            }
            if compass_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }

        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };

        if self.state.hud_visible {
            self.paint_minimal_hud(&painter, safe_rect, session);
        }

        if ui.ctx().screen_rect().width() < theme::COMPACT_WIDTH_THRESHOLD {
            if let Some(notice) = &self.state.status_notice {
                paint_compact_notice(&painter, safe_rect, notice);
            }
        }
    }

    fn handle_viewport_measurement_pointer(
        &mut self,
        response: &egui::Response,
        draw_rect: Rect,
        fw: u32,
        fh: u32,
    ) {
        let AppPhase::Ready { session, .. } = &mut self.state.phase else {
            return;
        };
        let frame_idx = session.displayed_frame;
        let Some(entry) = session.index.entry(frame_idx) else {
            return;
        };
        let pts_ticks = entry.pts;
        let tb = session.index.time_base();
        let pts_sec = ((i128::from(pts_ticks) - i128::from(session.index.first_pts())) as f64)
            * (tb.num() as f64)
            / (tb.den() as f64);

        if response.drag_started_by(PointerButton::Primary) {
            if let Some(pos) = response.interact_pointer_pos() {
                self.drag_target = hit_test_handle(pos, draw_rect, fw, fh, session, self.tool_mode);
            }
        }

        if response.dragged_by(PointerButton::Primary) {
            if let (Some(target), Some(pos)) = (self.drag_target, response.interact_pointer_pos()) {
                let px = screen_to_pixel(pos, draw_rect, fw, fh);
                apply_drag_target(session, target, frame_idx, pts_ticks, pts_sec, px);
                if matches!(target, DragTarget::TrackCenter) {
                    self.last_confirmed_frame_for_snap = session.current_frame.clone();
                }
            }
        }

        if response.drag_stopped_by(PointerButton::Primary) {
            self.drag_target = None;
        }

        if response.clicked_by(PointerButton::Primary) {
            if let Some(pos) = response.interact_pointer_pos() {
                let px = screen_to_pixel(pos, draw_rect, fw, fh);
                match self.tool_mode {
                    ToolMode::Inspect => {}
                    ToolMode::Calibrate => {
                        if session.tracking.calibration_p1.is_none()
                            || session.tracking.calibration_p2.is_some()
                        {
                            session.tracking.calibration_p1 = Some(px);
                            session.tracking.calibration_p2 = None;
                            self.state.status_notice =
                                Some("Calibration P1 set; click P2".to_string());
                        } else {
                            session.tracking.calibration_p2 = Some(px);
                            self.state.status_notice = Some("Calibration P2 set".to_string());
                        }
                    }
                    ToolMode::FloorLine => {
                        if session.tracking.floor_horizontal_only {
                            session.tracking.floor_p1 = Some(px);
                            session.tracking.floor_p2 = None;
                            self.state.status_notice =
                                Some(format!("Floor line set at y={:.1} px", px.y));
                        } else if session.tracking.floor_p1.is_none()
                            || session.tracking.floor_p2.is_some()
                        {
                            session.tracking.floor_p1 = Some(px);
                            session.tracking.floor_p2 = None;
                            self.state.status_notice =
                                Some("Floor P1 set; click Floor P2".to_string());
                        } else {
                            session.tracking.floor_p2 = Some(px);
                            self.state.status_notice = Some("Floor P2 set".to_string());
                        }
                    }
                    ToolMode::TrackCenter => {
                        session.record_undo_point(frame_idx, format!("point #{frame_idx}"));
                        session
                            .tracking
                            .confirm_center(frame_idx, pts_ticks, pts_sec, px);
                        session.recompute_cfr_report();
                        self.last_confirmed_frame_for_snap = session.current_frame.clone();
                        self.state.status_notice =
                            Some(format!("Confirmed center at frame #{frame_idx}"));
                        self.state.notice_expires_ms = None;
                    }
                    ToolMode::TrackNoseTail => {
                        let has_nose = session
                            .tracking
                            .sample(frame_idx)
                            .is_some_and(|s| s.nose_px.is_some());
                        let has_tail = session
                            .tracking
                            .sample(frame_idx)
                            .is_some_and(|s| s.tail_px.is_some());
                        if !has_nose || has_tail {
                            session.tracking.set_nose(frame_idx, pts_ticks, pts_sec, px);
                            if let Some(slot) = session
                                .tracking
                                .samples
                                .iter_mut()
                                .find(|s| s.frame_index == frame_idx)
                            {
                                slot.tail_px = None;
                            }
                            self.state.status_notice =
                                Some(format!("Nose set on #{frame_idx}; click tail"));
                        } else {
                            session.tracking.set_tail(frame_idx, pts_ticks, pts_sec, px);
                            self.state.status_notice = Some(format!("Tail set on #{frame_idx}"));
                        }
                    }
                }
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
        if !session.cfr_report.cfr_valid {
            lines.push((
                format!(
                    "CFR ±1ms WARN: {} frame(s)",
                    session.cfr_report.pts_anomaly_frames.len()
                ),
                theme::STATUS_WARN,
            ));
        }

        let font = FontId::monospace(13.0);
        let pad_x = 12.0;
        let pad_y = 8.0;
        let row_h = font.size + 4.0;
        let line_gap = 2.0;

        let galleys: Vec<_> = lines
            .into_iter()
            .map(|(text, color)| (painter.layout_no_wrap(text, font.clone(), color), color))
            .collect();

        let max_text_w = galleys
            .iter()
            .map(|(g, _)| g.size().x)
            .fold(0.0_f32, f32::max);
        let total_text_h =
            row_h * galleys.len() as f32 + line_gap * galleys.len().saturating_sub(1) as f32;

        let max_box_w = (safe_rect.width() - 16.0).max(40.0);
        let box_w = (max_text_w + pad_x * 2.0).min(max_box_w);
        let box_h = total_text_h + pad_y * 2.0;

        let hud_min = snap_pos(
            painter,
            Pos2::new(safe_rect.left() + 8.0, safe_rect.top() + 8.0),
        );
        let hud_size = snap_vec(painter, Vec2::new(box_w, box_h));
        let hud_rect = Rect::from_min_size(hud_min, hud_size);
        let rounding = Rounding::same(theme::RADIUS_HUD);
        painter.add(theme::hud_shadow().as_shape(hud_rect, rounding));
        painter.rect_filled(hud_rect, rounding, theme::HUD_BACKING);
        painter.rect_stroke(
            hud_rect,
            rounding,
            Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
        );

        let hud_painter = painter.with_clip_rect(hud_rect.shrink2(Vec2::new(pad_x * 0.5, 0.0)));
        let mut y = hud_rect.top() + pad_y;
        for (galley, color) in galleys {
            let y_centered = y + ((row_h - galley.size().y) * 0.5).max(0.0);
            hud_painter.galley(
                Pos2::new(hud_rect.left() + pad_x, y_centered),
                galley,
                color,
            );
            y += row_h + line_gap;
        }
    }
}

fn hit_test_handle(
    pos: Pos2,
    draw_rect: Rect,
    fw: u32,
    fh: u32,
    session: &VideoSession,
    mode: ToolMode,
) -> Option<DragTarget> {
    let within =
        |pt: Point2D| pixel_to_screen(pt, draw_rect, fw, fh).distance(pos) <= HANDLE_HIT_RADIUS_PT;
    match mode {
        ToolMode::Inspect => None,
        ToolMode::Calibrate => {
            if session.tracking.calibration_p1.is_some_and(within) {
                Some(DragTarget::CalP1)
            } else if session.tracking.calibration_p2.is_some_and(within) {
                Some(DragTarget::CalP2)
            } else {
                None
            }
        }
        ToolMode::FloorLine => {
            if session.tracking.floor_p1.is_some_and(within) {
                Some(DragTarget::FloorP1)
            } else if session.tracking.floor_p2.is_some_and(within) {
                Some(DragTarget::FloorP2)
            } else {
                None
            }
        }
        ToolMode::TrackCenter => {
            let s = session.tracking.sample(session.displayed_frame)?;
            if s.center_px.is_some_and(within) || s.candidate_px.is_some_and(within) {
                Some(DragTarget::TrackCenter)
            } else {
                None
            }
        }
        ToolMode::TrackNoseTail => {
            let s = session.tracking.sample(session.displayed_frame)?;
            if s.nose_px.is_some_and(within) {
                Some(DragTarget::TrackNose)
            } else if s.tail_px.is_some_and(within) {
                Some(DragTarget::TrackTail)
            } else {
                None
            }
        }
    }
}

fn apply_drag_target(
    session: &mut VideoSession,
    target: DragTarget,
    frame_idx: usize,
    pts_ticks: i64,
    pts_sec: f64,
    px: Point2D,
) {
    match target {
        DragTarget::CalP1 => session.tracking.calibration_p1 = Some(px),
        DragTarget::CalP2 => session.tracking.calibration_p2 = Some(px),
        DragTarget::FloorP1 => session.tracking.floor_p1 = Some(px),
        DragTarget::FloorP2 => session.tracking.floor_p2 = Some(px),
        DragTarget::TrackCenter => {
            session
                .tracking
                .confirm_center(frame_idx, pts_ticks, pts_sec, px);
        }
        DragTarget::TrackNose => {
            session.tracking.set_nose(frame_idx, pts_ticks, pts_sec, px);
        }
        DragTarget::TrackTail => {
            session.tracking.set_tail(frame_idx, pts_ticks, pts_sec, px);
        }
    }
}

fn draw_dashed_line(painter: &Painter, a: Pos2, b: Pos2, stroke: Stroke, dash: f32, gap: f32) {
    let delta = b - a;
    let total = delta.length();
    if !total.is_finite() || total <= 1e-3 || dash <= 0.0 || gap < 0.0 {
        return;
    }
    let dir = delta / total;
    let mut t = 0.0_f32;
    while t < total {
        let end = (t + dash).min(total);
        painter.line_segment([a + dir * t, a + dir * end], stroke);
        t += dash + gap;
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_tracking_overlays(
    painter: &Painter,
    draw_rect: Rect,
    fw: u32,
    fh: u32,
    session: &VideoSession,
    tool_mode: ToolMode,
    auto_snap_assist: bool,
    is_ja: bool,
    dir_plan: &DirectionOverlayPlan,
) {
    let to_screen = |pt: Point2D| pixel_to_screen(pt, draw_rect, fw, fh);

    if let Some(p1) = session.tracking.calibration_p1 {
        let s1 = to_screen(p1);
        painter.rect_filled(
            Rect::from_center_size(s1, Vec2::splat(7.0)),
            Rounding::same(1.5),
            theme::OVERLAY_CALIBRATION,
        );
        if let Some(p2) = session.tracking.calibration_p2 {
            let s2 = to_screen(p2);
            painter.line_segment([s1, s2], Stroke::new(2.0_f32, theme::OVERLAY_CALIBRATION));
            painter.rect_filled(
                Rect::from_center_size(s2, Vec2::splat(7.0)),
                Rounding::same(1.5),
                theme::OVERLAY_CALIBRATION,
            );
            let mid = Pos2::new((s1.x + s2.x) * 0.5, (s1.y + s2.y) * 0.5 - 10.0);
            paint_overlay_badge(
                painter,
                mid,
                egui::Align2::CENTER_BOTTOM,
                format!("{:.2} m", session.tracking.calibration_length_m),
                FontId::monospace(11.5),
                theme::OVERLAY_CALIBRATION,
            );
        }
    }

    if let Some(floor) = session.tracking.floor_line() {
        match floor {
            FloorLine::Horizontal { y_px } => {
                let s_l = to_screen(Point2D::new(0.0, y_px));
                let s_r = to_screen(Point2D::new(f64::from(fw), y_px));
                draw_dashed_line(
                    painter,
                    s_l,
                    s_r,
                    Stroke::new(1.5_f32, theme::OVERLAY_FLOOR),
                    8.0,
                    5.0,
                );
                if let Some(p1) = session.tracking.floor_p1 {
                    painter.circle_filled(to_screen(p1), 4.0, theme::OVERLAY_FLOOR);
                }
            }
            FloorLine::TwoPoint { p1_px, p2_px } => {
                let s1 = to_screen(p1_px);
                let s2 = to_screen(p2_px);
                draw_dashed_line(
                    painter,
                    s1,
                    s2,
                    Stroke::new(1.5_f32, theme::OVERLAY_FLOOR),
                    8.0,
                    5.0,
                );
                painter.circle_filled(s1, 4.0, theme::OVERLAY_FLOOR);
                painter.circle_filled(s2, 4.0, theme::OVERLAY_FLOOR);
            }
        }
    } else if let Some(p1) = session.tracking.floor_p1 {
        painter.circle_filled(to_screen(p1), 4.0, theme::OVERLAY_FLOOR);
    }

    if let Some(kin) = session_kinematics(session) {
        let confirmed = session.tracking.confirmed_samples();
        if let (Some(first), Some(last)) = (confirmed.first(), confirmed.last()) {
            let total_dt = (last.pts_sec - first.pts_sec).max(0.0);
            if total_dt > 0.0 {
                let steps = 24usize;
                let mut curve = Vec::with_capacity(steps + 1);
                for i in 0..=steps {
                    let tau = total_dt * (i as f64) / (steps as f64);
                    let x = kin.fit_x0_px + kin.fit_vx_px_per_s * tau;
                    let y = kin.fit_y0_px
                        + kin.fit_vy_px_per_s * tau
                        + 0.5 * kin.fit_ay_px_per_s2 * tau * tau;
                    curve.push(to_screen(Point2D::new(x, y)));
                }
                painter.add(egui::Shape::line(
                    curve,
                    Stroke::new(2.0_f32, theme::OVERLAY_FIT_CURVE),
                ));
            }
        }
    }

    let confirmed = session.tracking.confirmed_samples();
    let to_pos = |p: ScreenPt| Pos2::new(p.x, p.y);
    for seg in &dir_plan.trail {
        painter.line_segment(
            [to_pos(seg.start), to_pos(seg.end)],
            Stroke::new(
                seg.width,
                theme::with_alpha(theme::OVERLAY_TRACK_CONFIRMED, seg.alpha),
            ),
        );
    }
    for chev in &dir_plan.chevrons {
        let color = theme::with_alpha(theme::OVERLAY_TRACK_CONFIRMED, chev.alpha);
        painter.line_segment(
            [to_pos(chev.left_wing), to_pos(chev.tip)],
            Stroke::new(1.5_f32, color),
        );
        painter.line_segment(
            [to_pos(chev.right_wing), to_pos(chev.tip)],
            Stroke::new(1.5_f32, color),
        );
    }
    if let Some(arrow) = &dir_plan.velocity_arrow {
        let stroke = Stroke::new(2.2_f32, theme::ACCENT_PRIMARY);
        painter.line_segment([to_pos(arrow.origin), to_pos(arrow.tip)], stroke);
        painter.line_segment([to_pos(arrow.left_wing), to_pos(arrow.tip)], stroke);
        painter.line_segment([to_pos(arrow.right_wing), to_pos(arrow.tip)], stroke);
    }
    if let Some(tag) = &dir_plan.pill_tag {
        paint_overlay_badge(
            painter,
            to_pos(tag.anchor),
            egui::Align2::LEFT_BOTTOM,
            tag.text.clone(),
            FontId::monospace(11.0),
            theme::TEXT_PRIMARY,
        );
    }

    let mut has_current_candidate = false;
    for sample in &session.tracking.samples {
        let is_current = sample.frame_index == session.displayed_frame;
        if let Some(center) = sample.center_px {
            let sc = to_screen(center);
            let r = if is_current { 5.5 } else { 3.5 };
            painter.circle_filled(sc, r, theme::OVERLAY_TRACK_CONFIRMED);
            if is_current {
                painter.circle_stroke(sc, 8.5, Stroke::new(1.5_f32, theme::TEXT_PRIMARY));
            }
        }
        if is_current {
            if let Some(cand) = sample.candidate_px {
                has_current_candidate = true;
                let sc = to_screen(cand);
                if tool_mode == ToolMode::TrackCenter && auto_snap_assist {
                    let roi_screen_r = (mivio_core::snap::DEFAULT_SNAP_ROI_RADIUS_PX as f32)
                        * (draw_rect.width() / fw.max(1) as f32);
                    if roi_screen_r >= 10.0 {
                        painter.circle_stroke(
                            sc,
                            roi_screen_r,
                            Stroke::new(1.25_f32, theme::OVERLAY_ROI_CIRCLE),
                        );
                    }
                }
                painter.circle_stroke(
                    sc,
                    7.0,
                    Stroke::new(1.5_f32, theme::OVERLAY_TRACK_CANDIDATE),
                );
                painter.line_segment(
                    [Pos2::new(sc.x - 10.0, sc.y), Pos2::new(sc.x + 10.0, sc.y)],
                    Stroke::new(1.0_f32, theme::OVERLAY_TRACK_CANDIDATE),
                );
                painter.line_segment(
                    [Pos2::new(sc.x, sc.y - 10.0), Pos2::new(sc.x, sc.y + 10.0)],
                    Stroke::new(1.0_f32, theme::OVERLAY_TRACK_CANDIDATE),
                );
                let snap_label = if is_ja {
                    "候補 (Enter/クリック)".to_string()
                } else {
                    "SNAP (Enter/Click)".to_string()
                };
                paint_overlay_badge(
                    painter,
                    Pos2::new(sc.x + 10.0, sc.y - 10.0),
                    egui::Align2::LEFT_BOTTOM,
                    snap_label,
                    FontId::proportional(11.0),
                    theme::OVERLAY_TRACK_CANDIDATE,
                );
            }
            if let Some(nose) = sample.nose_px {
                let sn = to_screen(nose);
                painter.circle_filled(sn, 4.5, theme::OVERLAY_NOSE_TAIL);
                if let Some(tail) = sample.tail_px {
                    let st = to_screen(tail);
                    painter.line_segment([st, sn], Stroke::new(2.0_f32, theme::OVERLAY_NOSE_TAIL));
                    painter.circle_stroke(st, 4.5, Stroke::new(1.5_f32, theme::OVERLAY_NOSE_TAIL));
                }
            } else if let Some(tail) = sample.tail_px {
                let st = to_screen(tail);
                painter.circle_stroke(st, 4.5, Stroke::new(1.5_f32, theme::OVERLAY_NOSE_TAIL));
            }
        }
    }

    if tool_mode == ToolMode::TrackCenter && confirmed.is_empty() && !has_current_candidate {
        let prompt = if is_ja {
            "物体の中心をクリックして追尾を開始".to_string()
        } else {
            "Click object center to start tracking".to_string()
        };
        paint_overlay_badge(
            painter,
            Pos2::new(draw_rect.center().x, draw_rect.top() + 18.0),
            egui::Align2::CENTER_TOP,
            prompt,
            FontId::proportional(12.0),
            theme::TEXT_PRIMARY,
        );
    }
}

pub fn screen_to_pixel(screen_pos: Pos2, draw_rect: Rect, frame_w: u32, frame_h: u32) -> Point2D {
    let w = f64::from(frame_w.max(1));
    let h = f64::from(frame_h.max(1));
    let rw = f64::from(draw_rect.width().max(1e-3));
    let rh = f64::from(draw_rect.height().max(1e-3));
    let nx = (f64::from(screen_pos.x - draw_rect.left()) / rw).clamp(0.0, 1.0);
    let ny = (f64::from(screen_pos.y - draw_rect.top()) / rh).clamp(0.0, 1.0);
    Point2D::new(nx * w, ny * h)
}

pub fn pixel_to_screen(pixel: Point2D, draw_rect: Rect, frame_w: u32, frame_h: u32) -> Pos2 {
    let w = f64::from(frame_w.max(1));
    let h = f64::from(frame_h.max(1));
    let nx = (pixel.x / w) as f32;
    let ny = (pixel.y / h) as f32;
    Pos2::new(
        draw_rect.left() + nx * draw_rect.width(),
        draw_rect.top() + ny * draw_rect.height(),
    )
}

fn paint_overlay_badge(
    painter: &Painter,
    anchor: Pos2,
    align: egui::Align2,
    text: String,
    font: FontId,
    color: egui::Color32,
) {
    let galley = painter.layout_no_wrap(text, font, color);
    let pad = Vec2::new(6.0, 2.0);
    let size = galley.size() + pad * 2.0;
    let raw_rect = align.anchor_size(anchor, size);
    let bounds = painter.clip_rect().shrink(4.0);
    let clamped_min = Pos2::new(
        raw_rect
            .min
            .x
            .clamp(bounds.left(), (bounds.right() - size.x).max(bounds.left())),
        raw_rect
            .min
            .y
            .clamp(bounds.top(), (bounds.bottom() - size.y).max(bounds.top())),
    );
    let rect = Rect::from_min_size(snap_pos(painter, clamped_min), snap_vec(painter, size));
    let rounding = Rounding::same(theme::RADIUS_CONTROL);
    painter.rect_filled(rect, rounding, theme::HUD_BACKING);
    painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, theme::BORDER_SUBTLE));
    painter.galley(rect.min + pad, galley, color);
}

fn paint_compact_notice(painter: &Painter, safe_rect: Rect, notice: &str) {
    let font = FontId::proportional(11.5);
    let pad = Vec2::new(10.0, 5.0);
    let max_w = (safe_rect.width() - 16.0).max(40.0);
    let galley = painter.layout(
        notice.to_string(),
        font,
        theme::ACCENT_PRIMARY,
        (max_w - pad.x * 2.0).max(20.0),
    );
    let size = Vec2::new(
        (galley.size().x + pad.x * 2.0).min(max_w),
        galley.size().y + pad.y * 2.0,
    );
    let min = snap_pos(
        painter,
        Pos2::new(safe_rect.left() + 8.0, safe_rect.bottom() - size.y - 8.0),
    );
    let rect = Rect::from_min_size(min, snap_vec(painter, size));
    let rounding = Rounding::same(theme::RADIUS_CONTROL);
    painter.rect_filled(rect, rounding, theme::HUD_BACKING);
    painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, theme::BORDER_SUBTLE));
    painter
        .with_clip_rect(rect)
        .galley(rect.min + pad, galley, theme::ACCENT_PRIMARY);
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

fn snap_pos(painter: &Painter, pos: Pos2) -> Pos2 {
    let ppp = painter.ctx().pixels_per_point().max(1.0);
    Pos2::new((pos.x * ppp).round() / ppp, (pos.y * ppp).round() / ppp)
}

fn snap_vec(painter: &Painter, vec: Vec2) -> Vec2 {
    let ppp = painter.ctx().pixels_per_point().max(1.0);
    Vec2::new((vec.x * ppp).round() / ppp, (vec.y * ppp).round() / ppp)
}

fn paint_compass_overlay(painter: &Painter, dir_plan: &DirectionOverlayPlan) {
    let c = &dir_plan.compass;
    let rect = Rect::from_min_max(
        Pos2::new(c.box_rect.min_x, c.box_rect.min_y),
        Pos2::new(c.box_rect.max_x, c.box_rect.max_y),
    );
    painter.rect(
        rect,
        Rounding::same(theme::RADIUS_CONTROL),
        theme::HUD_BACKING,
        Stroke::new(1.0_f32, theme::BORDER_STRONG),
    );
    let o = Pos2::new(c.origin.x, c.origin.y);
    let x_tip = Pos2::new(c.x_tip.x, c.x_tip.y);
    let y_tip = Pos2::new(c.y_tip.x, c.y_tip.y);
    painter.line_segment([o, x_tip], Stroke::new(1.5_f32, theme::OVERLAY_CALIBRATION));
    painter.line_segment([o, y_tip], Stroke::new(1.5_f32, theme::ACCENT_PRIMARY));
    painter.text(
        Pos2::new(rect.right() - 4.0, rect.top() + 3.0),
        egui::Align2::RIGHT_TOP,
        c.mode_tag,
        FontId::monospace(10.0),
        theme::TEXT_PRIMARY,
    );
}
