use egui::{Align, Frame, Layout, Margin, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
use mivio_core::index::AnomalyFlag;
use mivio_core::state::{AppPhase, PlaybackSpeed, WorkerAction};

use crate::theme;

use super::components::{
    draw_centered_label, studio_button, transport_icon_button, ButtonKind, TransportIcon,
};
use super::{CachedSpanCache, MivioUi, TimelineBucketCache};

impl MivioUi {
    pub(super) fn render_bottom_dock(
        &mut self,
        ctx: &egui::Context,
        now_ms: u64,
        actions: &mut Vec<WorkerAction>,
    ) {
        let screen_w = ctx.screen_rect().width();
        let inner_h = theme::TIMELINE_HEIGHT + theme::TRANSPORT_HEIGHT + 16.0;
        let total_h = inner_h + theme::DOCK_OUTER_MARGIN * 2.0;
        egui::TopBottomPanel::bottom("mivio_bottom_dock")
            .exact_height(total_h)
            .frame(
                Frame::none()
                    .fill(theme::BG_CANVAS)
                    .inner_margin(Margin::symmetric(
                        theme::DOCK_OUTER_MARGIN,
                        theme::DOCK_OUTER_MARGIN,
                    )),
            )
            .show(ctx, |ui| {
                let avail_w = ui.available_width();
                let dock_w = if screen_w >= theme::WIDE_LAYOUT_THRESHOLD {
                    avail_w.min(theme::DOCK_MAX_WIDTH)
                } else {
                    avail_w
                };
                let side_pad = ((avail_w - dock_w) * 0.5).max(0.0);
                ui.horizontal(|ui| {
                    if side_pad > 0.0 {
                        ui.add_space(side_pad);
                    }
                    ui.allocate_ui_with_layout(
                        Vec2::new(dock_w, inner_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            Frame::none()
                                .fill(theme::BG_PANEL)
                                .rounding(Rounding::same(theme::RADIUS_DOCK))
                                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                .shadow(theme::floating_shadow())
                                .inner_margin(Margin::symmetric(14.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_width((dock_w - 28.0).max(120.0));
                                    self.render_timeline(ui, actions);
                                    ui.add_space(4.0);
                                    self.render_transport(ui, now_ms, actions);
                                });
                        },
                    );
                });
            });
    }

    fn render_timeline(&mut self, ui: &mut egui::Ui, actions: &mut Vec<WorkerAction>) {
        let desired = Vec2::new(ui.available_width(), theme::TIMELINE_HEIGHT - 8.0);
        let (rect, response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
        let painter = ui.painter_at(rect);

        let hovered_or_dragged = response.hovered() || response.dragged();
        let track_h = if hovered_or_dragged { 8.0 } else { 6.0 };
        let track_radius = track_h * 0.5;
        let track_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 8.0, rect.center().y - track_radius),
            Pos2::new(rect.right() - 8.0, rect.center().y + track_radius),
        );
        painter.rect_filled(track_rect, Rounding::same(track_radius), theme::BG_CONTROL);

        let buckets = (track_rect.width().round() as usize).clamp(1, 600);
        let (generation_id, total, displayed_frame, t0_frame, cache_revision) =
            match &self.state.phase {
                AppPhase::Ready {
                    generation_id,
                    session,
                } => (
                    *generation_id,
                    session.total_frames(),
                    session.displayed_frame,
                    session.t0_frame,
                    session.cache.revision(),
                ),
                _ => return,
            };

        let needs_span_rebuild = self
            .cached_spans
            .as_ref()
            .is_none_or(|c| c.generation_id != generation_id || c.revision != cache_revision);
        if needs_span_rebuild {
            if let AppPhase::Ready { session, .. } = &self.state.phase {
                let cached = session.cache.cached_indices();
                let mut spans = Vec::new();
                let mut span_idx = 0usize;
                while span_idx < cached.len() {
                    let start = cached[span_idx];
                    let mut end = start;
                    while span_idx + 1 < cached.len() && cached[span_idx + 1] == end + 1 {
                        span_idx += 1;
                        end = cached[span_idx];
                    }
                    spans.push((start, end));
                    span_idx += 1;
                }
                self.cached_spans = Some(CachedSpanCache {
                    generation_id,
                    revision: cache_revision,
                    spans,
                });
            }
        }

        let needs_bucket_rebuild = self
            .timeline_buckets
            .as_ref()
            .is_none_or(|c| c.generation_id != generation_id || c.buckets != buckets);
        if needs_bucket_rebuild {
            if let AppPhase::Ready { session, .. } = &self.state.phase {
                let mut keyframes = vec![false; buckets];
                let mut anomalies = vec![false; buckets];
                for entry in session.index.entries() {
                    let b = if total <= 1 {
                        0
                    } else {
                        ((entry.index * (buckets - 1)) / (total - 1)).min(buckets - 1)
                    };
                    if entry.is_keyframe {
                        keyframes[b] = true;
                    }
                    if entry
                        .anomalies
                        .iter()
                        .any(|a| matches!(a, AnomalyFlag::Drop | AnomalyFlag::Dup))
                    {
                        anomalies[b] = true;
                    }
                }
                self.timeline_buckets = Some(TimelineBucketCache {
                    generation_id,
                    buckets,
                    keyframes,
                    anomalies,
                });
            }
        }

        let denom = total.saturating_sub(1).max(1) as f32;
        let x_for = |idx: usize| -> f32 {
            let frac = (idx as f32 / denom).clamp(0.0, 1.0);
            track_rect.left() + track_rect.width() * frac
        };

        if let Some(span_cache) = &self.cached_spans {
            for &(start, end) in &span_cache.spans {
                let x0 = x_for(start);
                let x1 = x_for(end).max(x0 + 2.0).min(track_rect.right());
                let cached_rect = Rect::from_min_max(
                    Pos2::new(x0, track_rect.top()),
                    Pos2::new(x1, track_rect.bottom()),
                );
                painter.rect_filled(cached_rect, Rounding::same(track_radius), theme::BG_ACTIVE);
            }
        }

        let playhead_x = x_for(displayed_frame);
        if playhead_x > track_rect.left() {
            let played_rect = Rect::from_min_max(
                track_rect.min,
                Pos2::new(
                    playhead_x.max(track_rect.left() + track_h),
                    track_rect.bottom(),
                ),
            );
            painter.rect_filled(
                played_rect,
                Rounding::same(track_radius),
                theme::ACCENT_INTERACTIVE,
            );
        }

        if let Some(bucket_cache) = &self.timeline_buckets {
            for b in 0..bucket_cache.buckets {
                let has_kf = bucket_cache.keyframes[b];
                let has_anom = bucket_cache.anomalies[b];
                if !has_kf && !has_anom {
                    continue;
                }
                let frac = if bucket_cache.buckets <= 1 {
                    0.0
                } else {
                    b as f32 / (bucket_cache.buckets - 1) as f32
                };
                let x = track_rect.left() + track_rect.width() * frac;
                if has_kf {
                    painter.line_segment(
                        [
                            Pos2::new(x, track_rect.bottom() + 3.0),
                            Pos2::new(x, track_rect.bottom() + 6.0),
                        ],
                        Stroke::new(1.0_f32, theme::BG_ACTIVE),
                    );
                }
                if has_anom {
                    painter.circle_filled(
                        Pos2::new(x, track_rect.top() - 4.0),
                        2.0,
                        theme::STATUS_WARN,
                    );
                }
            }
        }

        if let Some(t0) = t0_frame {
            let t0_x = x_for(t0);
            let cy = track_rect.top() - 5.0;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(t0_x, cy - 3.5),
                    Pos2::new(t0_x + 3.5, cy),
                    Pos2::new(t0_x, cy + 3.5),
                    Pos2::new(t0_x - 3.5, cy),
                ],
                theme::ACCENT_T0_MARKER,
                Stroke::NONE,
            ));
        }

        if response.dragged() {
            painter.line_segment(
                [
                    Pos2::new(playhead_x, rect.top() + 1.0),
                    Pos2::new(playhead_x, rect.bottom() - 1.0),
                ],
                Stroke::new(1.0_f32, theme::BORDER_FOCUS),
            );
        }

        let knob_radius = if hovered_or_dragged { 7.0 } else { 6.0 };
        let knob_center = Pos2::new(playhead_x, rect.center().y);
        painter.circle(
            knob_center,
            knob_radius,
            theme::TEXT_PURE_WHITE,
            Stroke::new(2.0_f32, theme::BG_CANVAS),
        );

        let scrub_pos = if response.clicked() || response.dragged() {
            response.interact_pointer_pos()
        } else {
            None
        };
        if let Some(pos) = scrub_pos {
            let frac = ((pos.x - track_rect.left()) / track_rect.width().max(1.0)).clamp(0.0, 1.0);
            let target = (frac * denom).round() as usize;
            if let Some(action) = self.state.jump_to(target) {
                actions.push(action);
            }
        }
    }

    fn render_transport(
        &mut self,
        ui: &mut egui::Ui,
        now_ms: u64,
        actions: &mut Vec<WorkerAction>,
    ) {
        let (is_playing, displayed, total, has_t0) = match &self.state.phase {
            AppPhase::Ready { session, .. } => (
                session.is_playing,
                session.displayed_frame,
                session.total_frames(),
                session.t0_frame.is_some(),
            ),
            _ => return,
        };

        let mut step_delta: Option<i64> = None;
        let mut jump_target: Option<usize> = None;
        let mut toggle_play = false;
        let mut set_t0 = false;
        let mut clear_t0 = false;
        let mut jump_t0 = false;
        let mut open_jump = false;
        let current_speed = self.state.playback_speed;
        let mut selected_speed: Option<PlaybackSpeed> = None;

        let compact = ui.ctx().screen_rect().width() < theme::COMPACT_WIDTH_THRESHOLD;
        let icon_btn_size = Vec2::new(30.0, 28.0);
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), theme::TRANSPORT_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if !compact
                    && transport_icon_button(ui, TransportIcon::SkipStart, false, icon_btn_size)
                        .on_hover_text(self.tr("First frame (Home)", "最初のフレーム (Home)"))
                        .clicked()
                {
                    jump_target = Some(0);
                }
                if !compact
                    && transport_icon_button(ui, TransportIcon::StepBack10, false, icon_btn_size)
                        .on_hover_text(self.tr("-10 frames (Shift+Left)", "-10 フレーム (Shift+←)"))
                        .clicked()
                {
                    step_delta = Some(-10);
                }
                if transport_icon_button(ui, TransportIcon::StepBack1, false, icon_btn_size)
                    .on_hover_text(self.tr("-1 frame (Left / ,)", "-1 フレーム (← / ,)"))
                    .clicked()
                {
                    step_delta = Some(-1);
                }

                ui.add_space(2.0);
                let play_icon = if is_playing {
                    TransportIcon::Pause
                } else {
                    TransportIcon::Play
                };
                if transport_icon_button(ui, play_icon, true, Vec2::new(42.0, 30.0))
                    .on_hover_text(if is_playing {
                        self.tr("Pause (Space)", "一時停止 (Space)")
                    } else {
                        self.tr("Play (Space)", "再生 (Space)")
                    })
                    .clicked()
                {
                    toggle_play = true;
                }
                ui.add_space(2.0);

                if transport_icon_button(ui, TransportIcon::StepFwd1, false, icon_btn_size)
                    .on_hover_text(self.tr("+1 frame (Right / .)", "+1 フレーム (→ / .)"))
                    .clicked()
                {
                    step_delta = Some(1);
                }
                if !compact
                    && transport_icon_button(ui, TransportIcon::StepFwd10, false, icon_btn_size)
                        .on_hover_text(
                            self.tr("+10 frames (Shift+Right)", "+10 フレーム (Shift+→)"),
                        )
                        .clicked()
                {
                    step_delta = Some(10);
                }
                if !compact
                    && transport_icon_button(ui, TransportIcon::SkipEnd, false, icon_btn_size)
                        .on_hover_text(self.tr("Last frame (End)", "最後のフレーム (End)"))
                        .clicked()
                {
                    jump_target = Some(total.saturating_sub(1));
                }

                ui.add_space(8.0);

                if studio_button(
                    ui,
                    self.tr("Set T0", "T0 設定"),
                    if has_t0 {
                        ButtonKind::ActiveToggle
                    } else {
                        ButtonKind::Ghost
                    },
                    Vec2::new(0.0, 26.0),
                )
                .on_hover_text(self.tr("Mark reference (T)", "基準フレーム設定 (T)"))
                .clicked()
                {
                    set_t0 = true;
                }
                if !compact && has_t0 {
                    if studio_button(
                        ui,
                        self.tr("Jump T0", "T0 移動"),
                        ButtonKind::Ghost,
                        Vec2::new(0.0, 26.0),
                    )
                    .on_hover_text(self.tr("Jump to T0 (Ctrl+T)", "T0 へ移動 (Ctrl+T)"))
                    .clicked()
                    {
                        jump_t0 = true;
                    }
                    if studio_button(
                        ui,
                        self.tr("Clear", "解除"),
                        ButtonKind::Ghost,
                        Vec2::new(0.0, 26.0),
                    )
                    .on_hover_text("Shift+T")
                    .clicked()
                    {
                        clear_t0 = true;
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let max_idx = total.saturating_sub(1);
                    let digits = max_idx.to_string().len().max(1);
                    let cur_text = format!("#{displayed:0digits$}");
                    let tot_text = format!(" / {max_idx:0digits$}");
                    let bold_font =
                        super::components::resolve_font(ui.ctx(), theme::mono_bold_font_id(13.5));
                    let reg_font = egui::FontId::new(12.0, egui::FontFamily::Monospace);
                    let cur_w = ui.fonts(|f| {
                        f.layout_no_wrap(cur_text.clone(), bold_font.clone(), theme::TEXT_PRIMARY)
                            .size()
                            .x
                    });
                    let tot_w = ui.fonts(|f| {
                        f.layout_no_wrap(tot_text.clone(), reg_font.clone(), theme::TEXT_MUTED)
                            .size()
                            .x
                    });
                    let btn_w = (cur_w + tot_w + 20.0).max(88.0);
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(btn_w, 28.0), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let fill = if resp.hovered() {
                            theme::BG_HOVER
                        } else {
                            theme::BG_CONTROL
                        };
                        let stroke = if resp.hovered() {
                            Stroke::new(1.0_f32, theme::BORDER_STRONG)
                        } else {
                            Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                        };
                        ui.painter().rect(
                            rect,
                            Rounding::same(theme::RADIUS_CONTROL),
                            fill,
                            stroke,
                        );
                        let cur_rect = Rect::from_min_size(
                            Pos2::new(rect.left() + 10.0, rect.top()),
                            Vec2::new(cur_w, rect.height()),
                        );
                        let tot_rect = Rect::from_min_size(
                            Pos2::new(cur_rect.right(), rect.top()),
                            Vec2::new(tot_w, rect.height()),
                        );
                        draw_centered_label(
                            ui.painter(),
                            cur_rect,
                            cur_text,
                            bold_font,
                            theme::TEXT_PURE_WHITE,
                            false,
                        );
                        draw_centered_label(
                            ui.painter(),
                            tot_rect,
                            tot_text,
                            reg_font,
                            theme::TEXT_MUTED,
                            false,
                        );
                    }
                    if resp
                        .on_hover_text(
                            self.tr("Jump to frame (G / Ctrl+G)", "フレームへ移動 (G / Ctrl+G)"),
                        )
                        .clicked()
                    {
                        open_jump = true;
                    }

                    ui.add_space(6.0);

                    let speed_label = current_speed.label();
                    let speed_is_custom = !current_speed.is_normal();
                    let speed_font = if speed_is_custom {
                        super::components::resolve_font(ui.ctx(), theme::mono_bold_font_id(12.0))
                    } else {
                        egui::FontId::new(12.0, egui::FontFamily::Monospace)
                    };
                    let speed_text_w = ui.fonts(|f| {
                        f.layout_no_wrap(
                            speed_label.to_owned(),
                            speed_font.clone(),
                            theme::TEXT_PRIMARY,
                        )
                        .size()
                        .x
                    });
                    let speed_btn_w = (speed_text_w + 18.0).max(48.0);
                    let (speed_rect, speed_resp) =
                        ui.allocate_exact_size(Vec2::new(speed_btn_w, 28.0), Sense::click());
                    let popup_id = ui.make_persistent_id("mivio_playback_speed_popup");
                    let popup_open = ui.memory(|m| m.is_popup_open(popup_id));
                    if ui.is_rect_visible(speed_rect) {
                        let fill = if speed_is_custom || popup_open {
                            theme::BG_ACTIVE
                        } else if speed_resp.hovered() {
                            theme::BG_HOVER
                        } else {
                            theme::BG_CONTROL
                        };
                        let stroke = if speed_is_custom || popup_open || speed_resp.hovered() {
                            Stroke::new(1.0_f32, theme::BORDER_STRONG)
                        } else {
                            Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                        };
                        let fg = if speed_is_custom || popup_open || speed_resp.hovered() {
                            theme::TEXT_PURE_WHITE
                        } else {
                            theme::TEXT_PRIMARY
                        };
                        ui.painter().rect(
                            speed_rect,
                            Rounding::same(theme::RADIUS_CONTROL),
                            fill,
                            stroke,
                        );
                        draw_centered_label(
                            ui.painter(),
                            speed_rect,
                            speed_label,
                            speed_font,
                            fg,
                            false,
                        );
                    }
                    let speed_resp = speed_resp.on_hover_text(self.tr(
                        "Playback speed ([ / ] to adjust, \\ to reset, right-click for 1x)",
                        "再生速度 ([ / ] で変更・\\ または右クリックで 1x)",
                    ));
                    if speed_resp.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(popup_id));
                    } else if speed_resp.secondary_clicked() {
                        selected_speed = Some(PlaybackSpeed::X1);
                    }
                    egui::popup::popup_above_or_below_widget(
                        ui,
                        popup_id,
                        &speed_resp,
                        egui::AboveOrBelow::Above,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            ui.set_min_width(76.0);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for preset in PlaybackSpeed::ALL.into_iter().rev() {
                                let kind = if preset == current_speed {
                                    ButtonKind::ActiveToggle
                                } else {
                                    ButtonKind::Ghost
                                };
                                if studio_button(ui, preset.label(), kind, Vec2::new(76.0, 24.0))
                                    .clicked()
                                {
                                    selected_speed = Some(preset);
                                }
                            }
                        },
                    );
                });
            },
        );

        if let Some(d) = step_delta {
            if let Some(action) = self.state.step(d) {
                actions.push(action);
            }
        }
        if let Some(idx) = jump_target {
            if let Some(action) = self.state.jump_to(idx) {
                actions.push(action);
            }
        }
        if toggle_play {
            if let Some(action) = self.state.toggle_play(now_ms) {
                actions.push(action);
            }
        }
        if set_t0 {
            self.state.set_t0();
        }
        if clear_t0 {
            self.state.clear_t0();
        }
        if jump_t0 {
            if let Some(action) = self.state.jump_t0() {
                actions.push(action);
            }
        }
        if open_jump {
            self.open_jump_modal();
        }
        if let Some(speed) = selected_speed {
            self.state.set_playback_speed(speed, now_ms);
        }
    }
}
