use egui::{RichText, Rounding, Stroke};
use mivio_core::cfr_quality::{evaluate_cfr_quality, DEFAULT_CFR_TOLERANCE_US};
use mivio_core::kinematics::{solve_kinematics, KinematicsResult};
use mivio_core::ports::FileDialogPort;
use mivio_core::state::{AppPhase, VideoSession, WorkerAction};
use mivio_core::tracking::FlightDirection;

use crate::theme;

use super::{toggle_button, MivioUi, ToolMode};

impl MivioUi {
    pub(super) fn render_tracking_section(
        &mut self,
        ui: &mut egui::Ui,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let mut jump_target: Option<usize> = None;
        let mut remove_idx: Option<usize> = None;
        let mut do_confirm_snap = false;
        let mut do_clear_points = false;
        let mut do_clear_cal = false;
        let mut do_clear_floor = false;
        let mut do_export_json = false;
        let mut new_cal_len: Option<f64> = None;
        let mut toggle_floor_horiz: Option<bool> = None;
        let mut new_dir_override: Option<FlightDirection> = None;

        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };

        let cfr_full = &session.cfr_report;
        let range = session.tracking.tracked_frame_range();
        let cfr_range =
            range.map(|r| evaluate_cfr_quality(&session.index, Some(r), DEFAULT_CFR_TOLERANCE_US));
        let scale = session
            .tracking
            .scale_px_per_m(session.metadata.sar_num, session.metadata.sar_den);
        let confirmed = session.tracking.confirmed_samples();
        let kin_res = scale.map(|s| {
            solve_kinematics(
                &session.index,
                &confirmed,
                s,
                session.tracking.floor_line(),
                session.metadata.sar_num,
                session.metadata.sar_den,
                session.tracking.direction_override,
            )
        });
        let current_has_candidate = session
            .tracking
            .sample(session.displayed_frame)
            .is_some_and(|s| !s.confirmed && s.candidate_px.is_some());
        let floor_horizontal = session.tracking.floor_horizontal_only;
        let dir_override = session.tracking.direction_override;
        let non_square_sar = session.metadata.has_non_square_sar();
        let sample_rows: Vec<(usize, bool, bool, bool)> = session
            .tracking
            .samples
            .iter()
            .map(|s| {
                (
                    s.frame_index,
                    s.confirmed,
                    s.candidate_px.is_some(),
                    s.nose_px.is_some() && s.tail_px.is_some(),
                )
            })
            .collect();
        let displayed_frame = session.displayed_frame;

        let is_ja = self.prefs.language.is_ja();
        ui.add_space(14.0);
        ui.label(
            RichText::new(if is_ja {
                "2D トラッキング (60fps)"
            } else {
                "2D Tracking (60fps)"
            })
            .small()
            .strong()
            .color(theme::TEXT_MUTED),
        );
        ui.add_space(4.0);

        let cfr_summary = if cfr_full.cfr_valid {
            let fps_txt = cfr_full
                .nominal_fps
                .map(|f| format!("{f:.2} fps"))
                .unwrap_or_else(|| "--".to_string());
            (format!("CFR ±1ms: OK ({fps_txt})"), theme::ACCENT_PRIMARY)
        } else {
            (
                format!(
                    "CFR ±1ms WARN: {} frame(s)",
                    cfr_full.pts_anomaly_frames.len()
                ),
                theme::STATUS_WARN,
            )
        };
        ui.label(
            RichText::new(cfr_summary.0)
                .monospace()
                .small()
                .color(cfr_summary.1),
        );

        if let Some(ref cr) = cfr_range {
            if !cr.cfr_valid {
                ui.label(
                    RichText::new(format!(
                        "Tracked span WARN: {} anomaly frame(s)",
                        cr.pts_anomaly_frames.len()
                    ))
                    .monospace()
                    .small()
                    .color(theme::STATUS_WARN),
                );
            }
        }

        if non_square_sar {
            ui.label(
                RichText::new("SAR != 1:1 (X scaled by SAR)")
                    .small()
                    .color(theme::STATUS_WARN),
            );
        }

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for (mode, en, ja) in [
                (ToolMode::Inspect, "Inspect", "閲覧"),
                (ToolMode::Calibrate, "Calibrate", "縮尺校正"),
                (ToolMode::FloorLine, "Floor", "床基準線"),
                (ToolMode::TrackCenter, "Center", "中心追跡"),
                (ToolMode::TrackNoseTail, "Nose/Tail", "機首/尾部"),
            ] {
                let label = if is_ja { ja } else { en };
                if ui
                    .add(toggle_button(label, self.tool_mode == mode))
                    .clicked()
                {
                    self.tool_mode = mode;
                    self.drag_target = None;
                }
            }
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if is_ja { "基準長 (m):" } else { "Ref (m):" })
                    .small()
                    .color(theme::TEXT_SECONDARY),
            );
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.calibration_length_input).desired_width(64.0),
            );
            self.calibration_input_focused = resp.has_focus();
            if resp.changed() {
                if let Ok(val) = self.calibration_length_input.trim().parse::<f64>() {
                    if val.is_finite() && val > 0.0 {
                        new_cal_len = Some(val);
                    }
                }
            }
            if ui
                .small_button(if is_ja {
                    "校正クリア"
                } else {
                    "Clear Cal"
                })
                .clicked()
            {
                do_clear_cal = true;
            }
        });

        let scale_text = match scale {
            Some(s) => {
                if is_ja {
                    format!("縮尺: {s:.2} px/m")
                } else {
                    format!("Scale: {s:.2} px/m")
                }
            }
            None => if is_ja {
                "縮尺: 縮尺校正モードで2点クリック"
            } else {
                "Scale: click 2 points in Calibrate mode"
            }
            .to_string(),
        };
        ui.label(
            RichText::new(scale_text)
                .monospace()
                .small()
                .color(theme::TEXT_SECONDARY),
        );

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut horiz = floor_horizontal;
            if ui
                .checkbox(&mut horiz, if is_ja { "水平床線" } else { "Horiz floor" })
                .changed()
            {
                toggle_floor_horiz = Some(horiz);
            }
            if ui
                .small_button(if is_ja {
                    "床線クリア"
                } else {
                    "Clear Floor"
                })
                .clicked()
            {
                do_clear_floor = true;
            }
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut self.auto_snap_assist,
                if is_ja {
                    "自動スナップ補助"
                } else {
                    "ROI snap assist"
                },
            );
            if current_has_candidate
                && ui
                    .button(
                        RichText::new(if is_ja {
                            "候補を確定"
                        } else {
                            "Confirm Snap"
                        })
                        .color(theme::TEXT_ON_ACCENT),
                    )
                    .clicked()
            {
                do_confirm_snap = true;
            }
        });

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if is_ja { "進行方向:" } else { "Dir:" })
                    .small()
                    .color(theme::TEXT_SECONDARY),
            );
            for (dir, label) in [
                (FlightDirection::Auto, if is_ja { "自動" } else { "Auto" }),
                (FlightDirection::LeftToRight, "L->R"),
                (FlightDirection::RightToLeft, "R->L"),
            ] {
                if ui.add(toggle_button(label, dir_override == dir)).clicked() {
                    new_dir_override = Some(dir);
                }
            }
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if is_ja {
                    format!("計測点: {} 点確定 (推奨 4〜6 点)", confirmed.len())
                } else {
                    format!("Points: {} confirmed (target 4-6)", confirmed.len())
                })
                .small()
                .color(theme::TEXT_SECONDARY),
            );
            if !sample_rows.is_empty()
                && ui
                    .small_button(if is_ja { "全消去" } else { "Clear" })
                    .clicked()
            {
                do_clear_points = true;
            }
        });

        for (idx, is_confirmed, has_cand, has_nt) in sample_rows {
            ui.horizontal(|ui| {
                let marker = if idx == displayed_frame { ">" } else { " " };
                let status = if is_confirmed {
                    "OK"
                } else if has_cand {
                    "SNAP"
                } else {
                    ".."
                };
                let nt = if has_nt { " NT" } else { "" };
                let color = if is_confirmed {
                    theme::ACCENT_PRIMARY
                } else {
                    theme::STATUS_WARN
                };
                if ui
                    .small_button(format!("{marker}#{idx} [{status}{nt}]"))
                    .clicked()
                {
                    jump_target = Some(idx);
                }
                ui.label(RichText::new(status).monospace().small().color(color));
                if ui.small_button("x").clicked() {
                    remove_idx = Some(idx);
                }
            });
        }

        ui.add_space(6.0);
        render_kinematics_readout(ui, kin_res.as_ref(), is_ja);

        ui.add_space(8.0);
        let export_btn = egui::Button::new(
            RichText::new(if is_ja {
                "トラッキング JSON 保存"
            } else {
                "Export Tracking JSON"
            })
            .strong()
            .color(theme::TEXT_ON_ACCENT),
        )
        .fill(theme::ACCENT_PRIMARY)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(theme::RADIUS_CONTROL));
        if ui.add(export_btn).clicked() {
            do_export_json = true;
        }

        if let AppPhase::Ready { session, .. } = &mut self.state.phase {
            if let Some(len) = new_cal_len {
                session.tracking.calibration_length_m = len;
            }
            if let Some(h) = toggle_floor_horiz {
                session.tracking.floor_horizontal_only = h;
                if h {
                    session.tracking.floor_p2 = None;
                }
            }
            if let Some(dir) = new_dir_override {
                session.tracking.direction_override = dir;
            }
            if do_clear_cal {
                session.tracking.clear_calibration();
            }
            if do_clear_floor {
                session.tracking.clear_floor();
            }
            if do_clear_points {
                session.tracking.clear_samples();
                self.last_snap_frame_key = None;
            }
            if let Some(idx) = remove_idx {
                session.tracking.remove_sample(idx);
            }
            if do_confirm_snap && session.tracking.confirm_candidate(session.displayed_frame) {
                self.last_confirmed_frame_for_snap = session.current_frame.clone();
                self.state.status_notice = Some(format!(
                    "Confirmed center at frame #{}",
                    session.displayed_frame
                ));
            }
        }

        if let Some(idx) = jump_target {
            if let Some(action) = self.state.jump_to(idx) {
                actions.push(action);
            }
        }

        if do_export_json {
            self.export_tracking_json(dialog, actions);
        }
    }
}

fn render_kinematics_readout(
    ui: &mut egui::Ui,
    kin_res: Option<&Result<KinematicsResult, mivio_core::kinematics::KinematicsError>>,
    is_ja: bool,
) {
    match kin_res {
        Some(Ok(k)) => {
            ui.label(
                RichText::new(format!("v0: {:.3} m/s ({})", k.v0_mps, k.flight_direction))
                    .monospace()
                    .color(theme::TEXT_PRIMARY),
            );
            ui.label(
                RichText::new(format!("gamma0: {:+.2} deg", k.gamma0_deg))
                    .monospace()
                    .color(theme::TEXT_SECONDARY),
            );
            let theta_str = k
                .theta0_deg
                .map(|v| format!("{v:+.2} deg"))
                .unwrap_or_else(|| "--".to_string());
            let alpha_str = k
                .alpha0_deg
                .map(|v| format!("{v:+.2} deg"))
                .unwrap_or_else(|| "--".to_string());
            ui.label(
                RichText::new(format!("theta0: {theta_str}  alpha0: {alpha_str}"))
                    .monospace()
                    .small()
                    .color(theme::TEXT_SECONDARY),
            );
            let h0_str = k
                .h0_m
                .map(|v| format!("{v:.3} m"))
                .unwrap_or_else(|| "--".to_string());
            ui.label(
                RichText::new(format!(
                    "h0: {h0_str}  ay: {:+.2} m/s^2  rms: {:.2} px",
                    k.ay_mps2, k.fit_residual_px
                ))
                .monospace()
                .small()
                .color(theme::TEXT_SECONDARY),
            );
            if k.low_dof_warning {
                ui.label(
                    RichText::new(if is_ja {
                        "注意: 4点では自由度が低いため 5〜6 点の確定を推奨"
                    } else {
                        "Note: N=4 has 1 DoF for quadratic y; 5-6 frames recommended"
                    })
                    .small()
                    .color(theme::STATUS_WARN),
                );
            }
            if k.pitch_warning {
                ui.label(
                    RichText::new(if is_ja {
                        "警告: |alpha0| > 45° (機首/尾部の順を確認)"
                    } else {
                        "Warn: |alpha0| > 45 deg (check nose/tail order)"
                    })
                    .small()
                    .color(theme::STATUS_WARN),
                );
            }
        }
        Some(Err(err)) => {
            ui.label(
                RichText::new(err.to_string())
                    .small()
                    .color(theme::TEXT_MUTED),
            );
        }
        None => {
            ui.label(
                RichText::new(if is_ja {
                    "2点校正と 4〜6 フレームの確定が必要です"
                } else {
                    "Calibrate 2 points & confirm 4-6 frames"
                })
                .small()
                .color(theme::TEXT_MUTED),
            );
        }
    }
}

pub(super) fn session_kinematics(session: &VideoSession) -> Option<KinematicsResult> {
    let scale = session
        .tracking
        .scale_px_per_m(session.metadata.sar_num, session.metadata.sar_den)?;
    let confirmed = session.tracking.confirmed_samples();
    solve_kinematics(
        &session.index,
        &confirmed,
        scale,
        session.tracking.floor_line(),
        session.metadata.sar_num,
        session.metadata.sar_den,
        session.tracking.direction_override,
    )
    .ok()
}
