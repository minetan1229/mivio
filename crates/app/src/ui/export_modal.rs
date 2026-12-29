use egui::{Align2, Frame, Key, Margin, RichText, Rounding, Stroke, Vec2};
use mivio_core::ports::FileDialogPort;
use mivio_core::state::{
    AppPhase, ExportValidationIssue, ExportValidationSeverity, SlateAliasChangeChoice, WorkerAction,
};

use crate::theme;

use super::components::{studio_button, ButtonKind};
use super::{FocusTarget, MivioUi, RightPanelTab};

impl MivioUi {
    pub(super) fn render_export_and_guard_modals(
        &mut self,
        ctx: &egui::Context,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        self.render_slate_alias_guard_modal(ctx);
        self.render_export_validation_modal(ctx, dialog, actions);
    }

    fn render_slate_alias_guard_modal(&mut self, ctx: &egui::Context) {
        let guard_info = match &self.state.phase {
            AppPhase::Ready { session, .. } => session
                .slate_alias_guard
                .as_ref()
                .map(|g| (g.previous_value.clone(), g.pending_new_value.clone())),
            _ => None,
        };
        let Some((prev_val, next_val)) = guard_info else {
            return;
        };

        let mut choice: Option<SlateAliasChangeChoice> = None;
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            choice = Some(SlateAliasChangeChoice::Cancel);
        }

        let title = self
            .tr(
                "Slate Alias Changed on Measured Clip",
                "計測済みクリップの slate_alias が変更されました",
            )
            .to_string();
        let prev_label = prev_val.as_deref().unwrap_or("(none)");
        let next_label = next_val.as_deref().unwrap_or("(none)");
        let desc = format!(
            "{}: \"{prev_label}\" → \"{next_label}\"",
            self.tr("Change", "変更内容")
        );

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::window(&ctx.style())
                    .fill(theme::BG_PANEL)
                    .rounding(Rounding::same(theme::RADIUS_CARD))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_STRONG))
                    .inner_margin(Margin::same(16.0)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.label(
                    RichText::new(desc)
                        .font(egui::FontId::proportional(12.5))
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(self.tr(
                        "Choose whether to keep existing tracking points or reset clip measurements.",
                        "既存のトラッキング・校正データを保持するか、このクリップの計測をリセットするか選択してください。",
                    ))
                    .font(egui::FontId::proportional(11.5))
                    .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if studio_button(
                        ui,
                        self.tr("Keep Data", "データを保持"),
                        ButtonKind::Primary,
                        Vec2::new(96.0, 28.0),
                    )
                    .clicked()
                    {
                        choice = Some(SlateAliasChangeChoice::KeepData);
                    }
                    if studio_button(
                        ui,
                        self.tr("Reset Clip", "計測をリセット"),
                        ButtonKind::Secondary,
                        Vec2::new(96.0, 28.0),
                    )
                    .clicked()
                    {
                        choice = Some(SlateAliasChangeChoice::ResetClip);
                    }
                    if studio_button(
                        ui,
                        self.tr("Cancel", "キャンセル"),
                        ButtonKind::Ghost,
                        Vec2::new(80.0, 28.0),
                    )
                        .clicked()
                    {
                        choice = Some(SlateAliasChangeChoice::Cancel);
                    }
                });
            });

        if let Some(selected) = choice {
            if let AppPhase::Ready { session, .. } = &mut self.state.phase {
                session.resolve_slate_alias_guard(selected);
                self.slate_alias_input = session.slate_alias.clone().unwrap_or_default();
            }
        }
    }

    fn render_export_validation_modal(
        &mut self,
        ctx: &egui::Context,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let Some(report) = self.export_modal_report.clone() else {
            return;
        };

        let mut return_to_fix = false;
        let mut export_anyway = false;

        if ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, Key::Escape)
                || i.consume_key(egui::Modifiers::NONE, Key::Enter)
        }) {
            return_to_fix = true;
        }

        let has_blocking = report.has_blocking();
        let title = if has_blocking {
            self.tr(
                "Export Blocked — Fix Required",
                "エクスポート不可 — 修正が必要",
            )
        } else {
            self.tr("Export Warnings", "エクスポート前の確認事項")
        };

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::window(&ctx.style())
                    .fill(theme::BG_PANEL)
                    .rounding(Rounding::same(theme::RADIUS_CARD))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_STRONG))
                    .inner_margin(Margin::same(16.0)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                for issue in &report.issues {
                    let color = match issue.severity() {
                        ExportValidationSeverity::Blocking => theme::STATUS_ERR,
                        ExportValidationSeverity::SoftWarning => theme::STATUS_WARN,
                    };
                    let msg = format_issue_message(issue, self.prefs.language.is_ja());
                    ui.label(
                        RichText::new(format!("• {msg}"))
                            .font(egui::FontId::proportional(12.0))
                            .color(color),
                    );
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if studio_button(
                        ui,
                        self.tr("Return to Fix (Enter)", "修正に戻る (Enter)"),
                        ButtonKind::Primary,
                        Vec2::new(140.0, 28.0),
                    )
                    .clicked()
                    {
                        return_to_fix = true;
                    }
                    if !has_blocking
                        && studio_button(
                            ui,
                            self.tr("Export Anyway", "このまま出力"),
                            ButtonKind::Secondary,
                            Vec2::new(120.0, 28.0),
                        )
                        .clicked()
                    {
                        export_anyway = true;
                    }
                });
            });

        if return_to_fix {
            self.export_modal_report = None;
            self.state.detail_panel_open = true;
            self.right_tab = RightPanelTab::Tracking;
            if report.issues.iter().any(|i| {
                matches!(
                    i,
                    ExportValidationIssue::MissingSessionId
                        | ExportValidationIssue::InvalidSessionId(_)
                )
            }) {
                self.pending_focus = Some(FocusTarget::SessionId);
            } else if report.issues.iter().any(|i| {
                matches!(
                    i,
                    ExportValidationIssue::MissingSlateAlias
                        | ExportValidationIssue::InvalidSlateAlias(_)
                )
            }) {
                self.pending_focus = Some(FocusTarget::SlateAlias);
            }
        } else if export_anyway {
            self.export_modal_report = None;
            self.execute_export_bundle_dialog(dialog, actions);
        }
    }
}

fn format_issue_message(issue: &ExportValidationIssue, is_ja: bool) -> String {
    match issue {
        ExportValidationIssue::MissingSessionId => {
            if is_ja {
                "session_id が未入力です（下流取込で必須）".to_string()
            } else {
                "session_id is empty (required by downstream import)".to_string()
            }
        }
        ExportValidationIssue::MissingSlateAlias => {
            if is_ja {
                "slate_alias が未入力です（下流取込で必須）".to_string()
            } else {
                "slate_alias is empty (required by downstream import)".to_string()
            }
        }
        ExportValidationIssue::InvalidSessionId(e) => {
            if is_ja {
                format!("session_id が不正です: {e}")
            } else {
                format!("Invalid session_id: {e}")
            }
        }
        ExportValidationIssue::InvalidSlateAlias(e) => {
            if is_ja {
                format!("slate_alias が不正です: {e}")
            } else {
                format!("Invalid slate_alias: {e}")
            }
        }
        ExportValidationIssue::InsufficientTrackingPoints { count } => {
            if is_ja {
                format!("トラッキング点が不足しています（{count} 点 / 最低 4 点・推奨 7〜13 点）")
            } else {
                format!("Insufficient tracking points ({count}; min 4, recommended 7-13)")
            }
        }
        ExportValidationIssue::LowDofTrackingPoints { count } => {
            if is_ja {
                format!("低自由度警告（{count} 点 / 推奨 7〜13 点）")
            } else {
                format!("Low DOF warning ({count} points; recommended 7-13)")
            }
        }
        ExportValidationIssue::OverWindowTrackingPoints { count } => {
            if is_ja {
                format!("{count} 点（14 点以上：下流で t0 起点窓へ切り出し再評価）")
            } else {
                format!("{count} points (14+: downstream trims from t0 window)")
            }
        }
        ExportValidationIssue::OutsideRecommendedDtWindow => {
            if is_ja {
                "トラッキング時間幅 Δt_ols が推奨範囲 [0.10, 0.20] s の範囲外です".to_string()
            } else {
                "Tracking span Δt_ols is outside recommended [0.10, 0.20] s".to_string()
            }
        }
        ExportValidationIssue::NonMonotonicPts => {
            if is_ja {
                "PTS が狭義単調増加ではありません（出力不可）".to_string()
            } else {
                "PTS ticks are not strictly increasing (blocking)".to_string()
            }
        }
        ExportValidationIssue::MissingCalibration => {
            if is_ja {
                "縮尺校正が未設定です（scale_px_per_m が null になります）".to_string()
            } else {
                "Scale calibration is not set (scale_px_per_m will be null)".to_string()
            }
        }
        ExportValidationIssue::SarAssumedSquare => {
            if is_ja {
                "動画の SAR が未指定/無効のため 1:1 仮定（assumed_square）です".to_string()
            } else {
                "Video SAR missing/invalid; assumed 1:1 (assumed_square)".to_string()
            }
        }
        ExportValidationIssue::CfrAnomaly { count } => {
            if is_ja {
                format!("CFR 異常フレームを {count} 件検出しました")
            } else {
                format!("Detected {count} CFR anomaly frame(s)")
            }
        }
        ExportValidationIssue::VideoHashPending => {
            if is_ja {
                "動画 SHA-256 算出中（エクスポート時に同期算出されます）".to_string()
            } else {
                "Video SHA-256 still pending (will finish on export thread)".to_string()
            }
        }
    }
}
