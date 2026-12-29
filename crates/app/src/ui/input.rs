use std::path::PathBuf;

use egui::{Event, Key, Vec2};
use mivio_core::ports::{ClipboardPort, FileDialogPort};
use mivio_core::state::{AppPhase, PlaybackSpeed, WorkerAction};

use super::{MivioUi, ToolMode, ZoomMode, ZOOM_MAX, ZOOM_MIN, ZOOM_STEP_FACTOR};

impl MivioUi {
    pub(super) fn handle_dropped_files(
        &mut self,
        ctx: &egui::Context,
        actions: &mut Vec<WorkerAction>,
    ) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
            if let Some(action) = self.state.open_file(path) {
                actions.push(action);
            }
        }
    }

    pub(super) fn handle_keyboard(
        &mut self,
        ctx: &egui::Context,
        now_ms: u64,
        clipboard: &mut dyn ClipboardPort,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        if matches!(self.state.phase, AppPhase::Booting { .. }) {
            let skip = ctx.input(|i| {
                i.pointer.any_pressed()
                    || i.events
                        .iter()
                        .any(|e| matches!(e, Event::Key { pressed: true, .. }))
            });
            if skip {
                actions.extend(self.state.skip_boot_anim(now_ms));
            }
            return;
        }

        if self.jump_modal_open {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.jump_modal_open = false;
            }
            return;
        }

        let has_blocking_modal = self.export_modal_report.is_some()
            || self.update_modal_open
            || self.debug_modal_open
            || matches!(
                &self.state.phase,
                AppPhase::Ready { session, .. } if session.slate_alias_guard.is_some()
            );
        if has_blocking_modal {
            return;
        }

        if self.calibration_input_focused || self.identifier_input_focused {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            }
            return;
        }

        let ctrl_o = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::O));
        if ctrl_o {
            self.trigger_open_dialog(dialog, actions);
            return;
        }

        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if escape {
            if self.tool_mode != ToolMode::Inspect {
                self.tool_mode = ToolMode::Inspect;
                self.drag_target = None;
                self.state.status_notice = Some("Exited measurement mode".to_string());
            } else {
                self.state.cancel_current();
            }
            return;
        }

        if !matches!(self.state.phase, AppPhase::Ready { .. }) {
            return;
        }

        let ctrl_shift_c = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::C)
        });
        if ctrl_shift_c {
            self.copy_current_image(clipboard);
            return;
        }

        let ctrl_alt_c = ctx
            .input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::ALT, Key::C));
        if ctrl_alt_c {
            self.copy_current_csv(clipboard);
            return;
        }

        let ctrl_c = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::C));
        if ctrl_c {
            self.copy_current_tsv(clipboard);
            return;
        }

        let ctrl_z = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z));
        if ctrl_z {
            let _ = self.state.undo_last_action(now_ms);
            return;
        }

        let ctrl_e = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::E));
        if ctrl_e {
            self.start_export_bundle(dialog, actions);
            return;
        }

        let ctrl_s = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S));
        if ctrl_s {
            self.export_current_png(dialog, actions);
            return;
        }

        let open_jump = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND, Key::G)
                || i.consume_key(egui::Modifiers::NONE, Key::G)
        });
        if open_jump {
            self.open_jump_modal();
            return;
        }

        if self.tool_mode == ToolMode::TrackCenter
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter))
        {
            if let AppPhase::Ready { session, .. } = &mut self.state.phase {
                let frame_idx = session.displayed_frame;
                let has_candidate = session
                    .tracking
                    .sample(frame_idx)
                    .is_some_and(|s| s.candidate_px.is_some());
                if has_candidate {
                    session.record_undo_point(frame_idx, format!("point #{frame_idx}"));
                    if session.tracking.confirm_candidate(frame_idx) {
                        session.recompute_cfr_report();
                        self.last_confirmed_frame_for_snap = session.current_frame.clone();
                        self.state.status_notice = Some(format!(
                            "Confirmed center at frame #{}",
                            session.displayed_frame
                        ));
                    }
                }
            }
            return;
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Space)) {
            if let Some(action) = self.state.toggle_play(now_ms) {
                actions.push(action);
            }
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::OpenBracket)) {
            let next = self.state.step_playback_speed(false, now_ms);
            let prefix = self.tr("Speed", "再生速度");
            self.state.status_notice = Some(format!("{prefix}: {}", next.label()));
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::CloseBracket)) {
            let next = self.state.step_playback_speed(true, now_ms);
            let prefix = self.tr("Speed", "再生速度");
            self.state.status_notice = Some(format!("{prefix}: {}", next.label()));
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backslash)) {
            self.state.set_playback_speed(PlaybackSpeed::X1, now_ms);
            let prefix = self.tr("Speed", "再生速度");
            self.state.status_notice = Some(format!("{prefix}: {}", PlaybackSpeed::X1.label()));
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab))
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::D))
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::I))
        {
            self.state.detail_panel_open = !self.state.detail_panel_open;
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::H)) {
            self.state.hud_visible = !self.state.hud_visible;
            self.prefs.hud_visible = self.state.hud_visible;
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::T)) {
            self.state.clear_t0();
            self.state.status_notice = Some("Cleared T0 reference".to_string());
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::T)) {
            self.state.set_t0();
            if let AppPhase::Ready { session, .. } = &self.state.phase {
                self.state.status_notice = Some(format!("Set T0 = #{}", session.displayed_frame));
            }
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::T))
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::J))
        {
            if let Some(action) = self.state.jump_t0() {
                actions.push(action);
            }
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Home)) {
            if let Some(action) = self.state.jump_to(0) {
                actions.push(action);
            }
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::End)) {
            let last = match &self.state.phase {
                AppPhase::Ready { session, .. } => session.total_frames().saturating_sub(1),
                _ => 0,
            };
            if let Some(action) = self.state.jump_to(last) {
                actions.push(action);
            }
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::ArrowRight)) {
            if let Some(action) = self.state.step(10) {
                actions.push(action);
            }
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::ArrowLeft)) {
            if let Some(action) = self.state.step(-10) {
                actions.push(action);
            }
        } else {
            let (right_pressed, left_pressed, right_down, left_down) = ctx.input(|i| {
                if i.modifiers.any() {
                    return (false, false, false, false);
                }
                let rp = i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::Period);
                let lp = i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::Comma);
                let rd = i.key_down(Key::ArrowRight) || i.key_down(Key::Period);
                let ld = i.key_down(Key::ArrowLeft) || i.key_down(Key::Comma);
                (rp, lp, rd, ld)
            });

            if right_pressed {
                if let Some(action) = self.state.step(1) {
                    actions.push(action);
                }
            } else if left_pressed {
                if let Some(action) = self.state.step(-1) {
                    actions.push(action);
                }
            } else if right_down {
                if let Some(action) = self.state.step_hold_repeat(1, now_ms) {
                    actions.push(action);
                }
            } else if left_down {
                if let Some(action) = self.state.step_hold_repeat(-1, now_ms) {
                    actions.push(action);
                }
            } else {
                self.state.release_key_hold();
            }
        }

        let (zoom_fit, zoom_one, zoom_in, zoom_out) = ctx.input(|i| {
            let no_mods = !i.modifiers.any();
            let cmd_only = i.modifiers.command && !i.modifiers.alt && !i.modifiers.shift;
            let plus_text = i
                .events
                .iter()
                .any(|e| matches!(e, Event::Text(t) if t == "+"));
            let minus_text = i
                .events
                .iter()
                .any(|e| matches!(e, Event::Text(t) if t == "-"));
            (
                (no_mods && (i.key_pressed(Key::F) || i.key_pressed(Key::Num0)))
                    || (cmd_only && i.key_pressed(Key::Num0)),
                (no_mods || cmd_only) && i.key_pressed(Key::Num1),
                (no_mods && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals))) || plus_text,
                (no_mods && i.key_pressed(Key::Minus)) || minus_text,
            )
        });

        if zoom_fit {
            self.zoom_mode = ZoomMode::Fit;
            self.pan_offset = Vec2::ZERO;
        } else if zoom_one {
            self.zoom_mode = ZoomMode::Scale(1.0);
            self.pan_offset = Vec2::ZERO;
        } else if zoom_in {
            self.adjust_zoom(ZOOM_STEP_FACTOR);
        } else if zoom_out {
            self.adjust_zoom(1.0 / ZOOM_STEP_FACTOR);
        }
    }

    fn adjust_zoom(&mut self, factor: f32) {
        let base = match self.zoom_mode {
            ZoomMode::Fit => 1.0,
            ZoomMode::Scale(s) => s,
        };
        let next = (base * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        self.zoom_mode = ZoomMode::Scale(next);
    }

    pub(super) fn open_jump_modal(&mut self) {
        if let AppPhase::Ready { session, .. } = &self.state.phase {
            self.jump_input = session.displayed_frame.to_string();
            self.jump_modal_open = true;
            self.jump_focus_pending = true;
        }
    }
}
