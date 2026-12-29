use egui::{
    Align, Align2, Frame, Key, Layout, Margin, Order, Pos2, RichText, Rounding, Stroke, Vec2,
};
use mivio_core::format::build_hud_readout;
use mivio_core::ports::{ClipboardPort, FileDialogPort};
use mivio_core::state::{AppPhase, WorkerAction};

use crate::theme;

use super::components::{segmented_tabs, studio_button, studio_card, ButtonKind};
use super::{MivioUi, RightPanelTab};

pub(super) fn section_header(ui: &mut egui::Ui, title: &str, with_divider: bool) {
    if with_divider {
        ui.add_space(6.0);
    }
    ui.label(
        RichText::new(title)
            .font(theme::ui_bold_font_id(11.5))
            .color(theme::TEXT_SECONDARY),
    );
    ui.add_space(4.0);
}

pub(super) fn kv_row(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.label(RichText::new(key).small().color(theme::TEXT_MUTED));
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
    ui.label(RichText::new(key).small().color(theme::TEXT_MUTED));
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(RichText::new(value).monospace().small().color(color));
    });
    ui.end_row();
}

impl MivioUi {
    pub(super) fn render_detail_overlay(
        &mut self,
        ctx: &egui::Context,
        now_ms: u64,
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
                    .inner_margin(Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.set_width(theme::DETAIL_PANEL_WIDTH - 24.0);
                        ui.set_max_height(
                            (screen.height()
                                - theme::TOP_BAR_HEIGHT
                                - dock_total_h
                                - theme::DETAIL_CARD_MARGIN * 2.0)
                                .max(120.0),
                        );
                        self.render_detail_contents(ui, now_ms, clipboard, dialog, actions);
                    });
            });
    }

    pub(super) fn render_detail_contents(
        &mut self,
        ui: &mut egui::Ui,
        now_ms: u64,
        clipboard: &mut dyn ClipboardPort,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let content_w = ui.available_width().max(180.0);
        let tab_labels = [
            self.tr("2D Tracking", "2D 追尾"),
            self.tr("Video Info", "動画情報"),
        ];
        let active_idx = match self.right_tab {
            RightPanelTab::Tracking => 0,
            RightPanelTab::Info => 1,
        };
        if let Some(clicked) = segmented_tabs(
            ui,
            &tab_labels,
            active_idx,
            Some(content_w),
            theme::RIGHT_PANEL_TAB_HEIGHT,
        ) {
            self.right_tab = if clicked == 0 {
                RightPanelTab::Tracking
            } else {
                RightPanelTab::Info
            };
        }
        ui.add_space(8.0);

        match self.right_tab {
            RightPanelTab::Tracking => {
                egui::ScrollArea::vertical()
                    .id_salt("mivio_tracking_scroll")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                        let inner_w = (ui.available_width() - 4.0).max(160.0);
                        ui.set_width(inner_w);
                        self.render_tracking_section(ui, now_ms, dialog, actions);
                    });
            }
            RightPanelTab::Info => {
                self.calibration_input_focused = false;
                self.render_video_info_tab(ui, clipboard, dialog, actions);
            }
        }
    }

    fn render_video_info_tab(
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
            .id_salt("mivio_info_scroll")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let content_w = (ui.available_width() - 4.0).max(160.0);
                ui.set_width(content_w);

                let AppPhase::Ready { session, .. } = &self.state.phase else {
                    return;
                };

                studio_card(ui, |ui| {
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
                    let card_w = ui.available_width();
                    let btn_w = ((card_w - 6.0) * 0.5).max(72.0);
                    let btn_size = Vec2::new(btn_w, 26.0);
                    egui::Grid::new("mivio_copy_grid")
                        .num_columns(2)
                        .spacing([6.0, 6.0])
                        .show(ui, |ui| {
                            if studio_button(
                                ui,
                                self.tr("Copy TSV", "TSV コピー"),
                                ButtonKind::Secondary,
                                btn_size,
                            )
                            .on_hover_text("Ctrl+C")
                            .clicked()
                            {
                                do_copy_tsv = true;
                            }
                            if studio_button(
                                ui,
                                self.tr("Copy CSV", "CSV コピー"),
                                ButtonKind::Secondary,
                                btn_size,
                            )
                            .clicked()
                            {
                                do_copy_csv = true;
                            }
                            ui.end_row();
                            if studio_button(
                                ui,
                                self.tr("TSV Header", "TSV ヘッダ"),
                                ButtonKind::Secondary,
                                btn_size,
                            )
                            .clicked()
                            {
                                do_copy_header_tsv = true;
                            }
                            if studio_button(
                                ui,
                                self.tr("CSV Header", "CSV ヘッダ"),
                                ButtonKind::Secondary,
                                btn_size,
                            )
                            .clicked()
                            {
                                do_copy_header_csv = true;
                            }
                            ui.end_row();
                        });
                });

                ui.add_space(6.0);
                studio_card(ui, |ui| {
                    section_header(ui, self.tr("Stream", "ストリーム情報"), false);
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
                });

                ui.add_space(6.0);
                studio_card(ui, |ui| {
                    section_header(ui, self.tr("Frame Cache", "フレームキャッシュ"), false);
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
                });

                ui.add_space(6.0);
                studio_card(ui, |ui| {
                    section_header(ui, self.tr("Export", "書き出し"), false);
                    let card_w = ui.available_width();
                    let btn_w = ((card_w - 6.0) * 0.5).max(72.0);
                    let btn_size = Vec2::new(btn_w, 28.0);
                    egui::Grid::new("mivio_export_grid")
                        .num_columns(2)
                        .spacing([6.0, 6.0])
                        .show(ui, |ui| {
                            if studio_button(
                                ui,
                                self.tr("Save PNG", "PNG 保存"),
                                ButtonKind::Secondary,
                                btn_size,
                            )
                            .on_hover_text("Ctrl+S")
                            .clicked()
                            {
                                do_save_png = true;
                            }
                            if studio_button(
                                ui,
                                self.tr("Copy Image", "画像コピー"),
                                ButtonKind::Secondary,
                                btn_size,
                            )
                            .on_hover_text("Ctrl+Shift+C")
                            .clicked()
                            {
                                do_copy_img = true;
                            }
                            ui.end_row();
                        });
                    ui.add_space(4.0);
                    if studio_button(
                        ui,
                        self.tr("Open File", "ファイルを開く"),
                        ButtonKind::Secondary,
                        Vec2::new(card_w, 28.0),
                    )
                    .on_hover_text("Ctrl+O")
                    .clicked()
                    {
                        do_open = true;
                    }
                });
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
                if studio_button(
                    ui,
                    if is_ja { "移動" } else { "Jump" },
                    ButtonKind::Primary,
                    Vec2::new(82.0, 28.0),
                )
                .clicked()
                {
                    submit = true;
                }
                if studio_button(
                    ui,
                    if is_ja { "キャンセル" } else { "Cancel" },
                    ButtonKind::Ghost,
                    Vec2::new(82.0, 28.0),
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
