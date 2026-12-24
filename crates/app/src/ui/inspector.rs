use egui::{Align2, Frame, Key, Margin, Order, Pos2, RichText, Rounding, Stroke, Vec2};
use mivio_core::format::build_hud_readout;
use mivio_core::ports::{ClipboardPort, FileDialogPort};
use mivio_core::state::{AppPhase, WorkerAction};

use crate::theme;

use super::{ghost_button, MivioUi};

impl MivioUi {
    pub(super) fn render_detail_overlay(
        &mut self,
        ctx: &egui::Context,
        clipboard: &mut dyn ClipboardPort,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let screen = ctx.screen_rect();
        let dock_total_h = theme::TIMELINE_HEIGHT
            + theme::TRANSPORT_HEIGHT
            + 16.0
            + theme::DOCK_OUTER_MARGIN * 2.0;
        egui::Area::new(egui::Id::new("mivio_detail_overlay"))
            .order(Order::Foreground)
            .fixed_pos(Pos2::new(
                (screen.right() - theme::DETAIL_PANEL_WIDTH - theme::DETAIL_CARD_MARGIN).max(8.0),
                theme::TOP_BAR_HEIGHT + theme::DETAIL_CARD_MARGIN,
            ))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(theme::BG_PANEL)
                    .rounding(Rounding::same(theme::RADIUS_CARD))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .shadow(theme::floating_shadow())
                    .inner_margin(Margin::same(14.0))
                    .show(ui, |ui| {
                        ui.set_width(theme::DETAIL_PANEL_WIDTH - 28.0);
                        ui.set_max_height(
                            (screen.height()
                                - theme::TOP_BAR_HEIGHT
                                - dock_total_h
                                - theme::DETAIL_CARD_MARGIN * 2.0)
                                .max(120.0),
                        );
                        self.render_detail_contents(ui, clipboard, dialog, actions);
                    });
            });
    }

    pub(super) fn render_detail_contents(
        &mut self,
        ui: &mut egui::Ui,
        clipboard: &mut dyn ClipboardPort,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let mut do_copy_tsv = false;
        let mut do_copy_csv = false;
        let mut do_copy_header_tsv = false;
        let mut do_copy_header_csv = false;
        let mut do_copy_img = false;
        let mut do_save_png = false;
        let mut do_open = false;

        egui::ScrollArea::vertical().show(ui, |ui| {
            let AppPhase::Ready { session, .. } = &self.state.phase else {
                return;
            };

            ui.label(
                RichText::new(self.tr("Frame & Timing", "フレーム・時間"))
                    .small()
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            ui.add_space(4.0);
            if let Some(hud) =
                build_hud_readout(&session.index, session.displayed_frame, session.t0_frame)
            {
                ui.label(RichText::new(&hud.frame_position).monospace());
                ui.label(RichText::new(&hud.timecode).monospace());
                ui.label(
                    RichText::new(format!(
                        "{} · {} · {}",
                        hud.t0_label, hud.delta_frames_label, hud.delta_time_label
                    ))
                    .monospace()
                    .color(theme::TEXT_SECONDARY),
                );
                ui.label(
                    RichText::new(&hud.dt_prev_label)
                        .monospace()
                        .color(theme::TEXT_SECONDARY),
                );
                if let Some(entry) = session.index.entry(session.displayed_frame) {
                    ui.label(
                        RichText::new(format!(
                            "PTS: {}  (tb: {})",
                            entry.pts,
                            session.index.time_base()
                        ))
                        .monospace()
                        .small()
                        .color(theme::TEXT_SECONDARY),
                    );
                }
            }

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(self.tr("Copy TSV", "TSV コピー"))
                    .on_hover_text("Ctrl+C")
                    .clicked()
                {
                    do_copy_tsv = true;
                }
                if ui.button(self.tr("Copy CSV", "CSV コピー")).clicked() {
                    do_copy_csv = true;
                }
                if ui.button(self.tr("TSV Header", "TSV ヘッダ")).clicked() {
                    do_copy_header_tsv = true;
                }
                if ui.button(self.tr("CSV Header", "CSV ヘッダ")).clicked() {
                    do_copy_header_csv = true;
                }
            });

            ui.add_space(14.0);
            ui.label(
                RichText::new(self.tr("Stream", "ストリーム情報"))
                    .small()
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            ui.add_space(4.0);
            let meta = &session.metadata;
            ui.label(
                RichText::new(format!(
                    "Codec: {} ({})",
                    meta.codec_name, meta.pixel_format
                ))
                .monospace()
                .small(),
            );
            ui.label(
                RichText::new(format!(
                    "Size: {}x{}  SAR {}:{}  Rot {}°",
                    meta.width, meta.height, meta.sar_num, meta.sar_den, meta.rotation_degrees
                ))
                .monospace()
                .small(),
            );
            let fps_str = meta
                .avg_frame_rate
                .map(|r| r.to_string())
                .unwrap_or_else(|| "--".to_string());
            ui.label(
                RichText::new(format!(
                    "Rate: {}  avg_fps: {}  Drops: {}",
                    session.index.rate_kind(),
                    fps_str,
                    session.index.drop_count()
                ))
                .monospace()
                .small(),
            );
            if meta.is_hdr {
                ui.label(
                    RichText::new("Color: HDR (SDR preview)")
                        .monospace()
                        .small()
                        .color(theme::STATUS_WARN),
                );
            }

            ui.add_space(14.0);
            ui.label(
                RichText::new(self.tr("Frame Cache", "フレームキャッシュ"))
                    .small()
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            ui.add_space(4.0);
            let used_mib = session.cache.used_bytes() as f64 / (1024.0 * 1024.0);
            let budget_mib = session.cache.budget_bytes() as f64 / (1024.0 * 1024.0);
            ui.label(
                RichText::new(format!(
                    "Entries: {}  ({used_mib:.1} / {budget_mib:.0} MiB)",
                    session.cache.len()
                ))
                .monospace()
                .small(),
            );

            ui.add_space(14.0);
            ui.label(
                RichText::new(self.tr("Export", "書き出し"))
                    .small()
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(self.tr("Save PNG", "PNG 保存"))
                    .on_hover_text("Ctrl+S")
                    .clicked()
                {
                    do_save_png = true;
                }
                if ui
                    .button(self.tr("Copy Image", "画像コピー"))
                    .on_hover_text("Ctrl+Shift+C")
                    .clicked()
                {
                    do_copy_img = true;
                }
                if ui
                    .button(self.tr("Open File", "ファイルを開く"))
                    .on_hover_text("Ctrl+O")
                    .clicked()
                {
                    do_open = true;
                }
            });

            self.render_tracking_section(ui, dialog, actions);
        });

        if do_copy_tsv {
            self.copy_current_tsv(clipboard);
        }
        if do_copy_csv {
            self.copy_current_csv(clipboard);
        }
        if do_copy_header_tsv {
            self.copy_header_tsv(clipboard);
        }
        if do_copy_header_csv {
            self.copy_header_csv(clipboard);
        }
        if do_copy_img {
            self.copy_current_image(clipboard);
        }
        if do_save_png {
            self.export_current_png(dialog, actions);
        }
        if do_open {
            self.trigger_open_dialog(dialog, actions);
        }
    }

    pub(super) fn render_jump_modal(
        &mut self,
        ctx: &egui::Context,
        actions: &mut Vec<WorkerAction>,
    ) {
        let max_idx = match &self.state.phase {
            AppPhase::Ready { session, .. } => session.total_frames().saturating_sub(1),
            _ => {
                self.jump_modal_open = false;
                return;
            }
        };

        let mut submit = false;
        let mut close = false;
        let is_ja = self.prefs.language.is_ja();
        egui::Window::new(if is_ja {
            "フレームへ移動"
        } else {
            "Jump to Frame"
        })
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(if is_ja {
                    format!("0始まりのフレーム番号を入力 (0 .. {max_idx})")
                } else {
                    format!("Enter 0-based frame index (0 .. {max_idx})")
                })
                .small()
                .color(theme::TEXT_SECONDARY),
            );
            let resp = ui.text_edit_singleline(&mut self.jump_input);
            if self.jump_focus_pending {
                resp.request_focus();
                self.jump_focus_pending = false;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let jump_btn = egui::Button::new(
                    RichText::new(if is_ja { "移動" } else { "Jump" })
                        .strong()
                        .color(theme::TEXT_ON_ACCENT),
                )
                .fill(theme::ACCENT_PRIMARY)
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(theme::RADIUS_CONTROL));
                if ui.add(jump_btn).clicked() {
                    submit = true;
                }
                if ui
                    .add(ghost_button(if is_ja {
                        "キャンセル"
                    } else {
                        "Cancel"
                    }))
                    .clicked()
                {
                    close = true;
                }
            });
        });

        if submit {
            if let Ok(idx) = self.jump_input.trim().parse::<usize>() {
                if let Some(action) = self.state.jump_to(idx) {
                    actions.push(action);
                }
                self.jump_modal_open = false;
            } else {
                self.state.status_notice = Some(
                    self.tr(
                        "Enter a valid 0-based frame index",
                        "0始まりの有効なフレーム番号を入力してください",
                    )
                    .to_string(),
                );
            }
        } else if close {
            self.jump_modal_open = false;
        }
    }
}
