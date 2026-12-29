use egui::{Align, Frame, Layout, Margin, Rounding, Sense, Stroke, Vec2};
use mivio_core::ports::{FileDialogPort, SarStatus};
use mivio_core::state::{AppPhase, WorkerAction};
use mivio_core::tracking::{evaluate_tracking_window_status, TrackingWindowStatus};

use crate::theme;

use super::{FocusTarget, MivioUi, RightPanelTab, ToolMode};

impl MivioUi {
    pub(super) fn render_status_bar(
        &mut self,
        ctx: &egui::Context,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };

        let has_id = session.session_id.is_some() && session.slate_alias.is_some();
        let id_text = match (&session.session_id, &session.slate_alias) {
            (Some(s), Some(a)) => format!("{s} / {a}"),
            (Some(s), None) => format!("{s} / --"),
            (None, Some(a)) => format!("-- / {a}"),
            (None, None) => self.tk(super::i18n::TextKey::StatusIdUnset).to_string(),
        };

        let scale_opt = session
            .tracking
            .scale_px_per_m(session.metadata.sar_num, session.metadata.sar_den);
        let scale_text = match scale_opt {
            Some(px_m) => mivio_core::format_metrics::format_scale_px_per_m(px_m),
            None => self.tk(super::i18n::TextKey::StatusScaleUnset).to_string(),
        };

        let confirmed = session.tracking.confirmed_samples();
        let win_status = evaluate_tracking_window_status(&session.index, &confirmed);
        let (pts_text, pts_color) = match win_status {
            TrackingWindowStatus::Insufficient { count } => (
                format!("{count} pts"),
                if count == 0 {
                    theme::TEXT_SECONDARY
                } else {
                    theme::STATUS_WARN
                },
            ),
            TrackingWindowStatus::LowDof { count } => {
                (format!("{count} pts (Low DOF)"), theme::STATUS_WARN)
            }
            TrackingWindowStatus::Recommended { count } => {
                (format!("{count} pts (OK)"), theme::ACCENT_PRIMARY)
            }
            TrackingWindowStatus::WindowOutOfRange { count, .. } => {
                (format!("{count} pts (Δt)"), theme::STATUS_WARN)
            }
            TrackingWindowStatus::ExtendedForDownstream { count } => {
                (format!("{count} pts (14+)"), theme::OVERLAY_CALIBRATION)
            }
        };

        let cfr_ok = session.cfr_report.cfr_valid;
        let sar_assumed = session.metadata.sar_status == SarStatus::AssumedSquare;
        let cfr_text = match (cfr_ok, sar_assumed) {
            (true, false) => "CFR OK".to_string(),
            (true, true) => "CFR OK · SAR 1:1?".to_string(),
            (false, false) => "CFR WARN".to_string(),
            (false, true) => "CFR WARN · SAR 1:1?".to_string(),
        };
        let cfr_color = if cfr_ok && !sar_assumed {
            theme::ACCENT_PRIMARY
        } else {
            theme::STATUS_WARN
        };

        let sid_nfc = crate::adapters::normalize_nfc(&self.session_id_input);
        let alias_nfc = crate::adapters::normalize_nfc(&self.slate_alias_input);
        let report = session.validate_for_export(&sid_nfc, &alias_nfc);
        let (export_text, export_color) = if report.has_blocking() {
            (
                self.tk(super::i18n::TextKey::StatusExportBlocked)
                    .to_string(),
                theme::STATUS_ERR,
            )
        } else if report.has_warnings() {
            (
                format!(
                    "{} ({})",
                    self.tr("Export", "一括出力"),
                    report.issues.len()
                ),
                theme::STATUS_WARN,
            )
        } else {
            (
                self.tk(super::i18n::TextKey::StatusExportReady).to_string(),
                theme::ACCENT_PRIMARY,
            )
        };

        let notice_text = self.state.status_notice.clone();

        let mut click_id = false;
        let mut click_scale = false;
        let mut click_points = false;
        let mut click_cfr = false;
        let mut click_export = false;
        let mut dismiss_notice = false;

        egui::TopBottomPanel::bottom("mivio_status_bar")
            .exact_height(theme::STATUS_BAR_HEIGHT)
            .frame(
                Frame::none()
                    .fill(theme::BG_PANEL)
                    .inner_margin(Margin::symmetric(10.0, 3.0))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 0.0);

                    if status_chip(
                        ui,
                        &id_text,
                        if has_id {
                            theme::ACCENT_PRIMARY
                        } else {
                            theme::STATUS_WARN
                        },
                    )
                    .clicked()
                    {
                        click_id = true;
                    }

                    if status_chip(
                        ui,
                        &scale_text,
                        if scale_opt.is_some() {
                            theme::OVERLAY_CALIBRATION
                        } else {
                            theme::TEXT_SECONDARY
                        },
                    )
                    .clicked()
                    {
                        click_scale = true;
                    }

                    if status_chip(ui, &pts_text, pts_color).clicked() {
                        click_points = true;
                    }

                    if status_chip(ui, &cfr_text, cfr_color).clicked() {
                        click_cfr = true;
                    }

                    if status_chip(ui, &export_text, export_color).clicked() {
                        click_export = true;
                    }

                    if let Some(notice) = &notice_text {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if status_chip(ui, notice, theme::TEXT_PRIMARY).clicked() {
                                dismiss_notice = true;
                            }
                        });
                    }
                });
            });

        if dismiss_notice {
            self.state.clear_notice();
        }
        if click_id {
            self.state.detail_panel_open = true;
            self.right_tab = RightPanelTab::Tracking;
            self.pending_focus = Some(FocusTarget::SessionId);
        }
        if click_scale {
            self.state.detail_panel_open = true;
            self.right_tab = RightPanelTab::Tracking;
            self.tool_mode = ToolMode::Calibrate;
        }
        if click_points || click_cfr {
            self.state.detail_panel_open = true;
            self.right_tab = RightPanelTab::Tracking;
        }
        if click_export {
            self.start_export_bundle(dialog, actions);
        }
    }
}

fn status_chip(ui: &mut egui::Ui, text: &str, dot_color: egui::Color32) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::monospace(10.5),
        theme::TEXT_PRIMARY,
    );
    let desired = Vec2::new(galley.size().x + 20.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let bg = if resp.hovered() {
        theme::BG_HOVER
    } else {
        theme::BG_CONTROL
    };
    ui.painter().rect(
        rect,
        Rounding::same(theme::RADIUS_CONTROL),
        bg,
        Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
    );
    let dot_pos = egui::pos2(rect.left() + 7.0, rect.center().y);
    ui.painter().circle_filled(dot_pos, 3.0, dot_color);
    let text_pos = egui::pos2(rect.left() + 14.0, rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(text_pos, galley, theme::TEXT_PRIMARY);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub(super) fn warning_badge_count(
    session: &mivio_core::state::VideoSession,
    session_id_raw: &str,
    slate_alias_raw: &str,
) -> usize {
    let sid_nfc = crate::adapters::normalize_nfc(session_id_raw);
    let alias_nfc = crate::adapters::normalize_nfc(slate_alias_raw);
    let report = session.validate_for_export(&sid_nfc, &alias_nfc);
    report.issues.len()
}
