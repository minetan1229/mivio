use egui::{
    Align, Align2, Frame, Key, Layout, Margin, Order, Pos2, RichText, Rounding, Stroke, Vec2,
};
use mivio_core::format::build_hud_readout;
use mivio_core::ports::{ClipboardPort, FileDialogPort};
use mivio_core::state::{AppPhase, WorkerAction};

use crate::theme;

use super::{ghost_button, MivioUi};

pub(super) fn section_header(ui: &mut egui::Ui, title: &str, with_divider: bool) {
    if with_divider {
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
    }
    ui.label(
        RichText::new(title)
            .small()
            .strong()
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(4.0);
}

pub(super) fn kv_row(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.label(RichText::new(key).small().color(theme::TEXT_SECONDARY));
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(
            RichText::new(value)
                .monospace()
                .small()
                .color(theme::TEXT_PRIMARY),
        );
    });
    ui.end_row();
}

pub(super) fn kv_row_colored(ui: &mut egui::Ui, key: &str, value: &str, color: egui::Color32) {
    ui.label(RichText::new(key).small().color(theme::TEXT_SECONDARY));
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(RichText::new(value).monospace().small().color(color));
    });
    ui.end_row();
}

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

        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                ui.spacing_mut().button_padding = egui::vec2(8.0, 4.0);
                let content_w = (ui.available_width() - 6.0).max(160.0);
                ui.set_width(content_w);

                let AppPhase::Ready { session, .. } = &self.state.phase else {
                    return;
                };

                section_header(ui, self.tr("Frame & Timing", "フレーム・時間"), false);
                if let Some(hud) =
                    build_hud_readout(&session.index, session.displayed_frame, session.t0_frame)
                {
                    egui::Grid::new("mivio_frame_timing_grid")
                        .num_columns(2)
                        .spacing([8.0, 4.0])
                        .min_col_width(72.0)
                        .show(ui, |ui| {
                            kv_row(ui, self.tr("Frame", "フレーム"), &hud.frame_position);
                            kv_row(ui, self.tr("Timecode", "タイムコード"), &hud.timecode);
                            kv_row(
                                ui,
                                "T0 / Δf",
                                &format!("{} · {}", hud.t0_label, hud.delta_frames_label),
                            );
                            kv_row(
                                ui,
                                "Δt / dt",
                                &format!("{} · {}", hud.delta_time_label, hud.dt_prev_label),
                            );
                            if let Some(entry) = session.index.entry(session.displayed_frame) {
                                kv_row(
                                    ui,
                                    "PTS",
                                    &format!("{} ({})", entry.pts, session.index.time_base()),
                                );
                            }
                        });
                }

                ui.add_space(6.0);
                let btn_w = ((content_w - 6.0) * 0.5).max(76.0);
                let btn_size = Vec2::new(btn_w, 28.0);
                egui::Grid::new("mivio_copy_grid")
                    .num_columns(2)
                    .spacing([6.0, 6.0])
                    .show(ui, |ui| {
                        if ui
                            .add_sized(
                                btn_size,
                                egui::Button::new(self.tr("Copy TSV", "TSV コピー")),
                            )
                            .on_hover_text("Ctrl+C")
                            .clicked()
                        {
                            do_copy_tsv = true;
                        }
                        if ui
                            .add_sized(
                                btn_size,
                                egui::Button::new(self.tr("Copy CSV", "CSV コピー")),
                            )
                            .clicked()
                        {
                            do_copy_csv = true;
                        }
                        ui.end_row();
                        if ui
                            .add_sized(
                                btn_size,
                                egui::Button::new(self.tr("TSV Header", "TSV ヘッダ")),
                            )
                            .clicked()
                        {
                            do_copy_header_tsv = true;
                        }
                        if ui
                            .add_sized(
                                btn_size,
                                egui::Button::new(self.tr("CSV Header", "CSV ヘッダ")),
                            )
                            .clicked()
                        {
                            do_copy_header_csv = true;
                        }
                        ui.end_row();
                    });

                section_header(ui, self.tr("Stream", "ストリーム情報"), true);
                let meta = &session.metadata;
                let fps_str = meta
                    .avg_frame_rate
                    .map(|r| r.to_string())
                    .unwrap_or_else(|| "--".to_string());
                egui::Grid::new("mivio_stream_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .min_col_width(72.0)
                    .show(ui, |ui| {
                        kv_row(
                            ui,
                            self.tr("Codec", "コーデック"),
                            &format!("{} ({})", meta.codec_name, meta.pixel_format),
                        );
                        kv_row(
                            ui,
                            self.tr("Size", "解像度"),
                            &format!("{}×{}", meta.width, meta.height),
                        );
                        kv_row(
                            ui,
                            "SAR / Rot",
                            &format!(
                                "{}:{} · {}°",
                                meta.sar_num, meta.sar_den, meta.rotation_degrees
                            ),
                        );
                        kv_row(
                            ui,
                            self.tr("Rate", "レート"),
                            &format!("{} ({fps_str})", session.index.rate_kind()),
                        );
                        kv_row(
                            ui,
                            self.tr("Drops", "ドロップ"),
                            &session.index.drop_count().to_string(),
                        );
                        if meta.is_hdr {
                            kv_row_colored(
                                ui,
                                self.tr("Color", "色空間"),
                                self.tr("HDR (SDR preview)", "HDR (SDR表示)"),
                                theme::STATUS_WARN,
                            );
                        }
                    });

                section_header(ui, self.tr("Frame Cache", "フレームキャッシュ"), true);
                let used_mib = session.cache.used_bytes() as f64 / (1024.0 * 1024.0);
                let budget_mib = session.cache.budget_bytes() as f64 / (1024.0 * 1024.0);
                egui::Grid::new("mivio_cache_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .min_col_width(72.0)
                    .show(ui, |ui| {
                        kv_row(
                            ui,
                            self.tr("Entries", "保持フレーム"),
                            &format!(
                                "{} ({used_mib:.1} / {budget_mib:.0} MiB)",
                                session.cache.len()
                            ),
                        );
                    });

                section_header(ui, self.tr("Export", "書き出し"), true);
                egui::Grid::new("mivio_export_grid")
                    .num_columns(2)
                    .spacing([6.0, 6.0])
                    .show(ui, |ui| {
                        if ui
                            .add_sized(btn_size, egui::Button::new(self.tr("Save PNG", "PNG 保存")))
                            .on_hover_text("Ctrl+S")
                            .clicked()
                        {
                            do_save_png = true;
                        }
                        if ui
                            .add_sized(
                                btn_size,
                                egui::Button::new(self.tr("Copy Image", "画像コピー")),
                            )
                            .on_hover_text("Ctrl+Shift+C")
                            .clicked()
                        {
                            do_copy_img = true;
                        }
                        ui.end_row();
                    });
                ui.add_space(2.0);
                if ui
                    .add_sized(
                        Vec2::new(content_w, 28.0),
                        egui::Button::new(self.tr("Open File", "ファイルを開く")),
                    )
                    .on_hover_text("Ctrl+O")
                    .clicked()
                {
                    do_open = true;
                }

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
            ui.add_space(4.0);
            let resp = ui.add_sized(
                Vec2::new(220.0, 28.0),
                egui::TextEdit::singleline(&mut self.jump_input).vertical_align(Align::Center),
            );
            if self.jump_focus_pending {
                resp.request_focus();
                self.jump_focus_pending = false;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let jump_btn = egui::Button::new(
                    RichText::new(if is_ja { "移動" } else { "Jump" })
                        .strong()
                        .color(theme::TEXT_ON_ACCENT),
                )
                .fill(theme::ACCENT_PRIMARY)
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(theme::RADIUS_CONTROL))
                .min_size(Vec2::new(80.0, 28.0));
                if ui.add(jump_btn).clicked() {
                    submit = true;
                }
                if ui
                    .add(
                        ghost_button(if is_ja { "キャンセル" } else { "Cancel" })
                            .min_size(Vec2::new(80.0, 28.0)),
                    )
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
