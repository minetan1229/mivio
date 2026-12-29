use egui::{Align, Frame, Layout, Margin, RichText, Rounding, Sense, Stroke, Vec2};
use mivio_core::cfr_quality::{evaluate_cfr_quality, DEFAULT_CFR_TOLERANCE_US};
use mivio_core::kinematics::{solve_kinematics, KinematicsResult};
use mivio_core::ports::FileDialogPort;
use mivio_core::snap::DEFAULT_SNAP_ROI_RADIUS_PX;
use mivio_core::state::{AppPhase, VideoSession, WorkerAction};
use mivio_core::tracking::FlightDirection;

use crate::theme;

use super::components::{status_pill, studio_button, studio_card, ButtonKind};
use super::inspector::{kv_row, kv_row_colored, section_header};
use super::{MivioUi, ToolMode};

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

impl MivioUi {
    pub(super) fn render_tracking_section(
        &mut self,
        ui: &mut egui::Ui,
        now_ms: u64,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let is_ja = self.prefs.language.is_ja();
        let (
            cfr_ok,
            cfr_nominal_fps,
            cfr_range_invalid,
            cal_scale,
            has_floor,
            floor_horizontal,
            direction,
            confirmed_count,
            sample_rows,
            has_current_candidate,
            kinematics,
            displayed_frame,
        ) = match &self.state.phase {
            AppPhase::Ready { session, .. } => {
                let confirmed = session.tracking.confirmed_samples();
                let range_invalid = session
                    .tracking
                    .tracked_frame_range()
                    .map(|r| {
                        !evaluate_cfr_quality(&session.index, Some(r), DEFAULT_CFR_TOLERANCE_US)
                            .cfr_valid
                    })
                    .unwrap_or(false);
                let rows: Vec<(usize, bool, bool, bool)> = session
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
                let cand = session
                    .tracking
                    .sample(session.displayed_frame)
                    .and_then(|s| s.candidate_px)
                    .is_some();
                (
                    session.cfr_report.cfr_valid,
                    session.cfr_report.nominal_fps,
                    range_invalid,
                    session
                        .tracking
                        .scale_px_per_m(session.metadata.sar_num, session.metadata.sar_den),
                    session.tracking.floor_line().is_some(),
                    session.tracking.floor_horizontal_only,
                    session.tracking.direction_override,
                    confirmed.len(),
                    rows,
                    cand,
                    session_kinematics(session),
                    session.displayed_frame,
                )
            }
            _ => return,
        };

        let mut clear_cal = false;
        let mut clear_floor = false;
        let mut set_floor_horiz: Option<bool> = None;
        let mut set_dir: Option<FlightDirection> = None;
        let mut confirm_cand = false;
        let mut jump_to_frame: Option<usize> = None;
        let mut remove_sample: Option<usize> = None;
        let mut clear_all_samples = false;
        let mut do_export_json = false;
        let mut do_export_bundle = false;
        let mut do_undo = false;
        let mut cal_length_update: Option<f64> = None;

        let can_undo = matches!(
            &self.state.phase,
            AppPhase::Ready { session, .. } if session.last_undo.is_some()
        );

        studio_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(self.tk(super::i18n::TextKey::ClipIdentifiersTitle))
                        .font(theme::ui_bold_font_id(12.0))
                        .color(theme::TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if can_undo
                        && studio_button(
                            ui,
                            self.tk(super::i18n::TextKey::UndoShortcutLabel),
                            ButtonKind::Ghost,
                            Vec2::new(0.0, 22.0),
                        )
                        .clicked()
                    {
                        do_undo = true;
                    }
                });
            });
            ui.add_space(4.0);
            let mut id_focused = false;
            ui.ctx().input(|i| {
                for e in &i.events {
                    if let egui::Event::Ime(ime_ev) = e {
                        match ime_ev {
                            egui::ImeEvent::Preedit(s) => self.ime_composing = !s.is_empty(),
                            egui::ImeEvent::Commit(_) | egui::ImeEvent::Disabled => {
                                self.ime_composing = false;
                            }
                            egui::ImeEvent::Enabled => {}
                        }
                    }
                }
            });
            let ime_active = self.ime_composing;

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("session_id")
                        .font(egui::FontId::monospace(11.0))
                        .color(theme::TEXT_SECONDARY),
                );
                let sid_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.session_id_input)
                        .desired_width(ui.available_width())
                        .hint_text("e.g. EXP_2026_01"),
                );
                if self.pending_focus == Some(super::FocusTarget::SessionId) {
                    sid_resp.request_focus();
                    self.pending_focus = None;
                }
                if sid_resp.has_focus() {
                    id_focused = true;
                }
                if !ime_active && (sid_resp.lost_focus() || sid_resp.changed()) {
                    let nfc = crate::adapters::normalize_nfc(&self.session_id_input);
                    if let Ok(norm) = mivio_core::identifier::validate_identifier(&nfc) {
                        if let AppPhase::Ready { session, .. } = &mut self.state.phase {
                            session.session_id = norm;
                        }
                    }
                }
            });
            let sid_nfc = crate::adapters::normalize_nfc(&self.session_id_input);
            if let Err(err) = mivio_core::identifier::validate_identifier(&sid_nfc) {
                ui.label(
                    RichText::new(err.to_string())
                        .small()
                        .color(theme::STATUS_ERR),
                );
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("slate_alias")
                        .font(egui::FontId::monospace(11.0))
                        .color(theme::TEXT_SECONDARY),
                );
                let alias_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.slate_alias_input)
                        .desired_width(ui.available_width())
                        .hint_text("e.g. CLIP_001"),
                );
                if self.pending_focus == Some(super::FocusTarget::SlateAlias) {
                    alias_resp.request_focus();
                    self.pending_focus = None;
                }
                if alias_resp.has_focus() {
                    id_focused = true;
                }
                let committed = !ime_active
                    && (alias_resp.lost_focus()
                        || (alias_resp.has_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))));
                if committed {
                    let nfc = crate::adapters::normalize_nfc(&self.slate_alias_input);
                    if let Ok(norm) = mivio_core::identifier::validate_identifier(&nfc) {
                        if let AppPhase::Ready { session, .. } = &mut self.state.phase {
                            let _ = session.request_slate_alias_change(norm);
                        }
                    }
                }
            });
            let alias_nfc = crate::adapters::normalize_nfc(&self.slate_alias_input);
            if let Err(err) = mivio_core::identifier::validate_identifier(&alias_nfc) {
                ui.label(
                    RichText::new(err.to_string())
                        .small()
                        .color(theme::STATUS_ERR),
                );
            }

            self.identifier_input_focused = id_focused;
            ui.add_space(6.0);
            if studio_button(
                ui,
                self.tk(super::i18n::TextKey::ExportBundlePrimary),
                ButtonKind::Primary,
                Vec2::new(ui.available_width(), 28.0),
            )
            .on_hover_text("Ctrl+E")
            .clicked()
            {
                do_export_bundle = true;
            }
        });
        ui.add_space(8.0);

        studio_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(self.tr("1. Scale Calibration", "1. 縮尺校正"))
                        .font(theme::ui_bold_font_id(12.0))
                        .color(theme::TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(scale) = cal_scale {
                        status_pill(
                            ui,
                            &mivio_core::format_metrics::format_scale_px_per_m(scale),
                            theme::ACCENT_PRIMARY,
                            theme::ACCENT_TINT,
                            theme::BORDER_SUBTLE,
                            20.0,
                        );
                    } else {
                        status_pill(
                            ui,
                            self.tr("Required", "必須"),
                            theme::STATUS_WARN,
                            theme::STATUS_WARN_TINT,
                            theme::BORDER_SUBTLE,
                            20.0,
                        );
                    }
                });
            });
            ui.add_space(6.0);
            let card_w = ui.available_width();
            let cal_active = self.tool_mode == ToolMode::Calibrate;
            if studio_button(
                ui,
                if cal_active {
                    self.tr(
                        "Calibrating (Click 2 points)",
                        "校正中（映像上の2点をクリック）",
                    )
                } else if cal_scale.is_some() {
                    self.tr("Recalibrate Scale", "縮尺を再設定")
                } else {
                    self.tr("Start Scale Calibration", "2点クリックで縮尺を校正")
                },
                if cal_active {
                    ButtonKind::ActiveToggle
                } else if cal_scale.is_none() {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                },
                Vec2::new(card_w, 28.0),
            )
            .clicked()
            {
                self.tool_mode = if cal_active {
                    ToolMode::Inspect
                } else {
                    ToolMode::Calibrate
                };
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(self.tr("Ref length (m)", "基準長 (m)"))
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
                let resp = ui.add_sized(
                    Vec2::new(68.0, 24.0),
                    egui::TextEdit::singleline(&mut self.calibration_length_input)
                        .vertical_align(Align::Center),
                );
                self.calibration_input_focused = resp.has_focus();
                if resp.changed() {
                    if let Ok(v) = self.calibration_length_input.trim().parse::<f64>() {
                        if v.is_finite() && v > 0.0 {
                            cal_length_update = Some(v);
                        }
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if cal_scale.is_some()
                        && studio_button(
                            ui,
                            self.tr("Clear", "クリア"),
                            ButtonKind::Ghost,
                            Vec2::new(0.0, 24.0),
                        )
                        .clicked()
                    {
                        clear_cal = true;
                    }
                });
            });
        });

        ui.add_space(6.0);
        studio_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(self.tr("2. Object Tracking", "2. 物体中心の追尾"))
                        .font(theme::ui_bold_font_id(12.0))
                        .color(theme::TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let count_text = if confirmed_count >= 4 {
                        format!("{confirmed_count} pt OK")
                    } else {
                        format!("{confirmed_count} / 4")
                    };
                    let (fg, bg) = if confirmed_count >= 4 {
                        (theme::ACCENT_PRIMARY, theme::ACCENT_TINT)
                    } else {
                        (theme::TEXT_SECONDARY, theme::BG_CONTROL)
                    };
                    status_pill(ui, &count_text, fg, bg, theme::BORDER_SUBTLE, 20.0);
                });
            });
            ui.add_space(6.0);
            let card_w = ui.available_width();
            let track_active = self.tool_mode == ToolMode::TrackCenter;
            if studio_button(
                ui,
                if track_active {
                    self.tr(
                        "Tracking Active (Click object)",
                        "追尾中（物体の中心をクリック）",
                    )
                } else {
                    self.tr("Track Object Center", "物体中心の追尾を開始")
                },
                if track_active {
                    ButtonKind::ActiveToggle
                } else if cal_scale.is_some() && confirmed_count < 4 {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                },
                Vec2::new(card_w, 28.0),
            )
            .clicked()
            {
                self.tool_mode = if track_active {
                    ToolMode::Inspect
                } else {
                    ToolMode::TrackCenter
                };
            }

            ui.add_space(6.0);
            let snap_border = if self.auto_snap_assist {
                theme::BORDER_STRONG
            } else {
                theme::BORDER_SUBTLE
            };
            let snap_resp = Frame::none()
                .fill(theme::BG_PANEL)
                .rounding(Rounding::same(theme::RADIUS_CONTROL))
                .stroke(Stroke::new(1.0_f32, snap_border))
                .inner_margin(Margin::symmetric(8.0, 6.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(self.tr("Auto-Snap Tracking", "自動スナップ追尾"))
                                    .font(theme::ui_bold_font_id(11.5))
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.label(
                                RichText::new(if is_ja {
                                    format!(
                                        "動き差＋コントラスト補正 (ROI ±{}px)",
                                        DEFAULT_SNAP_ROI_RADIUS_PX
                                    )
                                } else {
                                    format!(
                                        "Motion + contrast ROI (±{}px)",
                                        DEFAULT_SNAP_ROI_RADIUS_PX
                                    )
                                })
                                .small()
                                .color(theme::TEXT_MUTED),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (label, fg, bg) = if self.auto_snap_assist {
                                ("ON", theme::ACCENT_PRIMARY, theme::ACCENT_TINT)
                            } else {
                                ("OFF", theme::TEXT_MUTED, theme::BG_CONTROL)
                            };
                            status_pill(ui, label, fg, bg, theme::BORDER_SUBTLE, 20.0);
                        });
                    });
                })
                .response
                .interact(Sense::click());
            if snap_resp
                .on_hover_text(self.tr(
                    "Click to toggle automatic next-frame candidate snap",
                    "クリックで次フレーム候補の自動スナップを切替",
                ))
                .clicked()
            {
                self.auto_snap_assist = !self.auto_snap_assist;
            }

            if has_current_candidate {
                ui.add_space(6.0);
                if studio_button(
                    ui,
                    self.tr("Confirm Candidate (Enter)", "スナップ候補を確定 (Enter)"),
                    ButtonKind::Success,
                    Vec2::new(card_w, 30.0),
                )
                .clicked()
                {
                    confirm_cand = true;
                }
            } else if confirmed_count == 0 {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(self.tr(
                        "Click object center on start frame, then press Right/. to step and Enter to confirm.",
                        "開始フレームで物体中心をクリック後、→/. で進むと次フレーム候補が自動表示されます（Enter で確定）。",
                    ))
                    .small()
                    .color(theme::TEXT_MUTED),
                );
            }

            if !sample_rows.is_empty() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.tr("Samples", "サンプル一覧"))
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if studio_button(
                            ui,
                            self.tr("Clear All", "全消去"),
                            ButtonKind::Ghost,
                            Vec2::new(0.0, 22.0),
                        )
                        .clicked()
                        {
                            clear_all_samples = true;
                        }
                    });
                });
                ui.add_space(2.0);
                egui::Grid::new("mivio_tracking_samples_grid")
                    .num_columns(4)
                    .spacing([6.0, 3.0])
                    .show(ui, |ui| {
                        for (idx, confirmed, has_cand, has_nt) in &sample_rows {
                            let is_cur = *idx == displayed_frame;
                            let marker = if is_cur { "▸" } else { " " };
                            let frame_lbl = format!("{marker} #{idx:04}");
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(frame_lbl).monospace().small().color(
                                            if is_cur {
                                                theme::TEXT_PURE_WHITE
                                            } else {
                                                theme::TEXT_PRIMARY
                                            },
                                        ),
                                    )
                                    .fill(if is_cur {
                                        theme::BG_ACTIVE
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    })
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(72.0, 22.0)),
                                )
                                .clicked()
                            {
                                jump_to_frame = Some(*idx);
                            }
                            let (status_txt, status_col) = if *confirmed {
                                ("OK", theme::ACCENT_PRIMARY)
                            } else if *has_cand {
                                ("SNAP", theme::OVERLAY_TRACK_CANDIDATE)
                            } else {
                                ("--", theme::TEXT_MUTED)
                            };
                            ui.label(
                                RichText::new(status_txt)
                                    .monospace()
                                    .small()
                                    .color(status_col),
                            );
                            ui.label(
                                RichText::new(if *has_nt { "NT" } else { "" })
                                    .monospace()
                                    .small()
                                    .color(theme::OVERLAY_NOSE_TAIL),
                            );
                            if studio_button(ui, "×", ButtonKind::Ghost, Vec2::new(22.0, 22.0))
                                .clicked()
                            {
                                remove_sample = Some(*idx);
                            }
                            ui.end_row();
                        }
                    });
            }
        });

        ui.add_space(6.0);
        studio_card(ui, |ui| {
            section_header(
                ui,
                self.tr("3. Kinematics Results", "3. 運動解析結果"),
                false,
            );
            if let Some(kin) = &kinematics {
                render_kinematics_hero(ui, kin, is_ja);
            } else {
                ui.label(
                    RichText::new(if cal_scale.is_none() {
                        self.tr(
                            "Complete Step 1 (Scale) and 4+ points in Step 2.",
                            "ステップ1（縮尺校正）とステップ2（4点以上の追尾）で自動計算します。",
                        )
                    } else {
                        self.tr(
                            "Track at least 4 confirmed frames to compute launch speed & angle.",
                            "あと4点以上確定すると初速・発射角・近似曲線を自動計算します。",
                        )
                    })
                    .small()
                    .color(theme::TEXT_MUTED),
                );
            }

            if !cfr_ok || cfr_range_invalid {
                ui.add_space(6.0);
                let fps_txt = cfr_nominal_fps
                    .map(|f| format!("{f:.2} fps"))
                    .unwrap_or_else(|| "--".to_string());
                ui.label(
                    RichText::new(if is_ja {
                        format!("注意: CFR ±1ms 許容外 ({fps_txt})")
                    } else {
                        format!("Warning: CFR >1ms jitter ({fps_txt})")
                    })
                    .small()
                    .color(theme::STATUS_WARN),
                );
            }

            ui.add_space(8.0);
            let card_w = ui.available_width();
            let export_kind = if !has_current_candidate && kinematics.is_some() {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            if studio_button(
                ui,
                self.tr("Export Tracking JSON", "トラッキング JSON 保存"),
                export_kind,
                Vec2::new(card_w, 30.0),
            )
            .clicked()
            {
                do_export_json = true;
            }
        });

        ui.add_space(6.0);
        studio_card(ui, |ui| {
            section_header(
                ui,
                self.tr(
                    "Optional: Floor / Attitude / Direction",
                    "任意設定: 床線・姿勢・進行方向",
                ),
                false,
            );
            let card_w = ui.available_width();
            let half_w = ((card_w - 6.0) * 0.5).max(70.0);
            let floor_active = self.tool_mode == ToolMode::FloorLine;
            let nt_active = self.tool_mode == ToolMode::TrackNoseTail;
            egui::Grid::new("mivio_optional_tools_grid")
                .num_columns(2)
                .spacing([6.0, 6.0])
                .show(ui, |ui| {
                    if studio_button(
                        ui,
                        if has_floor {
                            self.tr("Floor Line ✓", "床基準線 ✓")
                        } else {
                            self.tr("Floor Line", "床基準線")
                        },
                        if floor_active {
                            ButtonKind::ActiveToggle
                        } else {
                            ButtonKind::Secondary
                        },
                        Vec2::new(half_w, 26.0),
                    )
                    .clicked()
                    {
                        self.tool_mode = if floor_active {
                            ToolMode::Inspect
                        } else {
                            ToolMode::FloorLine
                        };
                    }
                    if studio_button(
                        ui,
                        self.tr("Nose / Tail", "機首 / 尾部"),
                        if nt_active {
                            ButtonKind::ActiveToggle
                        } else {
                            ButtonKind::Secondary
                        },
                        Vec2::new(half_w, 26.0),
                    )
                    .clicked()
                    {
                        self.tool_mode = if nt_active {
                            ToolMode::Inspect
                        } else {
                            ToolMode::TrackNoseTail
                        };
                    }
                    ui.end_row();
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let mut horiz = floor_horizontal;
                if ui
                    .checkbox(&mut horiz, self.tr("Horizontal floor", "水平床線"))
                    .changed()
                {
                    set_floor_horiz = Some(horiz);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if has_floor
                        && studio_button(
                            ui,
                            self.tr("Clear Floor", "床線クリア"),
                            ButtonKind::Ghost,
                            Vec2::new(0.0, 22.0),
                        )
                        .clicked()
                    {
                        clear_floor = true;
                    }
                });
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(self.tr("Direction", "進行方向"))
                        .small()
                        .color(theme::TEXT_MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (pref, label) in [
                        (FlightDirection::RightToLeft, "R→L"),
                        (FlightDirection::LeftToRight, "L→R"),
                        (FlightDirection::Auto, self.tr("Auto", "自動")),
                    ] {
                        if studio_button(
                            ui,
                            label,
                            if direction == pref {
                                ButtonKind::ActiveToggle
                            } else {
                                ButtonKind::Ghost
                            },
                            Vec2::new(42.0, 22.0),
                        )
                        .clicked()
                        {
                            set_dir = Some(pref);
                        }
                    }
                });
            });
        });

        if let AppPhase::Ready { session, .. } = &mut self.state.phase {
            if let Some(len) = cal_length_update {
                session.tracking.calibration_length_m = len;
            }
            if clear_cal {
                session.tracking.clear_calibration();
                session.last_undo = None;
            }
            if clear_floor {
                session.tracking.clear_floor();
                session.last_undo = None;
            }
            if let Some(h) = set_floor_horiz {
                session.tracking.floor_horizontal_only = h;
                if h {
                    session.tracking.floor_p2 = None;
                }
            }
            if let Some(d) = set_dir {
                session.tracking.direction_override = d;
            }
            if confirm_cand {
                let idx = session.displayed_frame;
                let has_candidate = session
                    .tracking
                    .sample(idx)
                    .is_some_and(|s| s.candidate_px.is_some());
                if has_candidate {
                    session.record_undo_point(idx, format!("point #{idx}"));
                    if session.tracking.confirm_candidate(idx) {
                        session.recompute_cfr_report();
                        if let Some(frame) = session.current_frame.clone() {
                            self.last_confirmed_frame_for_snap = Some(frame);
                        }
                    }
                }
            }
            if let Some(idx) = remove_sample {
                session.tracking.remove_sample(idx);
                session.last_undo = None;
            }
            if clear_all_samples {
                session.tracking.clear_samples();
                session.last_undo = None;
                self.last_snap_frame_key = None;
                self.last_confirmed_frame_for_snap = None;
            }
        }
        if let Some(idx) = jump_to_frame {
            if let Some(action) = self.state.jump_to(idx) {
                actions.push(action);
            }
        }
        if do_undo {
            let _ = self.state.undo_last_action(now_ms);
        }
        if do_export_bundle {
            self.start_export_bundle(dialog, actions);
        }
        if do_export_json {
            self.export_tracking_json(dialog, actions);
        }
    }
}

fn render_kinematics_hero(ui: &mut egui::Ui, kin: &KinematicsResult, is_ja: bool) {
    Frame::none()
        .fill(theme::BG_PANEL)
        .rounding(Rounding::same(theme::RADIUS_CONTROL))
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(if is_ja {
                    "初速 v0"
                } else {
                    "Launch Speed v0"
                })
                .small()
                .color(theme::TEXT_SECONDARY),
            );
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{:.2}", kin.v0_mps))
                        .font(theme::mono_bold_font_id(22.0))
                        .color(theme::TEXT_PURE_WHITE),
                );
                ui.label(
                    RichText::new("m/s")
                        .monospace()
                        .color(theme::TEXT_SECONDARY),
                );
            });
            ui.add_space(4.0);
            let card_w = ui.available_width();
            let col_w = ((card_w - 8.0) * 0.5).max(80.0);
            egui::Grid::new("mivio_kpi_sub_grid")
                .num_columns(2)
                .spacing([8.0, 2.0])
                .min_col_width(col_w)
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(if is_ja { "発射角 γ0" } else { "Flight γ0" })
                                .small()
                                .color(theme::TEXT_MUTED),
                        );
                        ui.label(
                            RichText::new(format!("{:+.1}°", kin.gamma0_deg))
                                .font(theme::mono_bold_font_id(15.0))
                                .color(theme::TEXT_PRIMARY),
                        );
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(if is_ja { "迎角 α0" } else { "AoA α0" })
                                .small()
                                .color(theme::TEXT_MUTED),
                        );
                        let aoa = kin
                            .alpha0_deg
                            .map(|v| format!("{v:+.1}°"))
                            .unwrap_or_else(|| "--".to_string());
                        ui.label(
                            RichText::new(aoa)
                                .font(theme::mono_bold_font_id(15.0))
                                .color(theme::TEXT_PRIMARY),
                        );
                    });
                    ui.end_row();
                });
        });

    ui.add_space(6.0);
    egui::Grid::new("mivio_kinematics_detail_grid")
        .num_columns(2)
        .spacing([8.0, 3.0])
        .min_col_width(72.0)
        .show(ui, |ui| {
            let h0_str = kin
                .h0_m
                .map(|h| format!("{h:.3} m"))
                .unwrap_or_else(|| "--".to_string());
            kv_row(
                ui,
                "h0 / ay",
                &format!("{h0_str} · {:.2} m/s²", kin.ay_mps2),
            );
            kv_row_colored(
                ui,
                "RMS",
                &mivio_core::format_metrics::format_residual_px(kin.fit_residual_px),
                if kin.fit_residual_px <= 2.0 {
                    theme::ACCENT_PRIMARY
                } else {
                    theme::STATUS_WARN
                },
            );
        });

    if kin.low_dof_warning {
        ui.add_space(4.0);
        ui.label(
            RichText::new(super::i18n::TextKey::LowDofWarningBanner.text(is_ja))
                .small()
                .color(theme::STATUS_WARN),
        );
    }
    if kin.pitch_warning {
        ui.add_space(2.0);
        ui.label(
            RichText::new(if is_ja {
                "警告: 機首/尾部が逆転している可能性があります"
            } else {
                "Warning: Nose/Tail may be swapped"
            })
            .small()
            .color(theme::STATUS_WARN),
        );
    }
}
