use std::path::PathBuf;

use egui::{
    Align2, FontId, Frame, Margin, Order, Painter, Pos2, Rect, RichText, Rounding, Sense, Stroke,
    Vec2,
};
use mivio_core::ports::FileDialogPort;
use mivio_core::state::{AppPhase, ErrorKind, WorkerAction};

use crate::theme;

use super::{ghost_button_rich, MivioUi};

impl MivioUi {
    pub(super) fn render_boot_screen(&self, ctx: &egui::Context, alpha: f32, now_ms: u64) {
        egui::CentralPanel::default()
            .frame(Frame::none().fill(theme::BG_CANVAS))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                self.paint_boot_visuals(ui.painter(), rect, alpha, now_ms);
            });
    }

    pub(super) fn render_boot_overlay(&self, ctx: &egui::Context, alpha: f32, now_ms: u64) {
        let rect = ctx.screen_rect();
        let layer_id = egui::LayerId::new(Order::Foreground, egui::Id::new("mivio_boot_overlay"));
        let painter = ctx.layer_painter(layer_id);
        painter.rect_filled(rect, 0.0, theme::with_alpha(theme::BG_CANVAS, alpha));
        self.paint_boot_visuals(&painter, rect, alpha, now_ms);
    }

    fn paint_boot_visuals(&self, painter: &Painter, rect: Rect, alpha: f32, now_ms: u64) {
        let center = rect.center();
        let wordmark_font = FontId::proportional(26.0);
        let wordmark_pos = Pos2::new(center.x - 6.0, center.y - 16.0);
        let galley = painter.layout_no_wrap(
            "mivio".to_string(),
            wordmark_font,
            theme::with_alpha(theme::TEXT_PRIMARY, alpha),
        );
        let text_half_w = galley.size().x * 0.5;
        painter.galley(
            Pos2::new(
                wordmark_pos.x - text_half_w,
                wordmark_pos.y - galley.size().y * 0.5,
            ),
            galley,
            theme::with_alpha(theme::TEXT_PRIMARY, alpha),
        );
        painter.circle_filled(
            Pos2::new(wordmark_pos.x + text_half_w + 10.0, wordmark_pos.y + 3.0),
            4.0,
            theme::with_alpha(theme::ACCENT_PRIMARY, alpha),
        );

        let (progress, status_text) = self.boot_progress_info();
        let bar_rect =
            Rect::from_center_size(Pos2::new(center.x, center.y + 14.0), Vec2::new(200.0, 4.0));
        paint_progress_bar(painter, bar_rect, progress, alpha, now_ms);

        painter.text(
            Pos2::new(center.x, center.y + 34.0),
            Align2::CENTER_CENTER,
            status_text,
            FontId::proportional(11.5),
            theme::with_alpha(theme::TEXT_SECONDARY, alpha),
        );
    }

    fn boot_progress_info(&self) -> (Option<f32>, String) {
        match &self.state.phase {
            AppPhase::Booting {
                config_loaded,
                ffmpeg_ready,
                cli_load_phase,
                cli_scanned_packets,
                cli_progress,
                cli_ready,
                ..
            } => {
                if cli_ready.is_some() {
                    return (Some(1.0), "Ready".to_string());
                }
                if let Some(phase) = cli_load_phase {
                    let pct = cli_progress.map(|frac| 0.5 + frac * 0.5);
                    let text = if *cli_scanned_packets > 0 {
                        format!("{} ({} frames)", phase.label(), cli_scanned_packets)
                    } else {
                        phase.label().to_string()
                    };
                    return (pct, text);
                }
                match (*config_loaded, *ffmpeg_ready) {
                    (false, false) => (Some(0.2), "Starting up...".to_string()),
                    (true, false) => (Some(0.5), "Starting up...".to_string()),
                    (false, true) => (Some(0.7), "Starting up...".to_string()),
                    (true, true) => (Some(1.0), "Ready".to_string()),
                }
            }
            AppPhase::Transitioning { .. } => (Some(1.0), "Ready".to_string()),
            _ => (Some(1.0), String::new()),
        }
    }

    pub(super) fn render_phase_preview(&self, ctx: &egui::Context, next: &AppPhase) {
        egui::CentralPanel::default()
            .frame(Frame::none().fill(theme::BG_CANVAS))
            .show(ctx, |ui| match next {
                AppPhase::Idle => {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new("Drop a video file or press Ctrl+O")
                                .color(theme::TEXT_SECONDARY),
                        );
                    });
                }
                _ => {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new("mivio").color(theme::TEXT_PRIMARY));
                    });
                }
            });
    }

    pub(super) fn render_idle_dropzone(
        &mut self,
        ui: &mut egui::Ui,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let mut open_clicked = false;
        let mut recent_clicked: Option<PathBuf> = None;

        ui.centered_and_justified(|ui| {
            Frame::none()
                .fill(theme::BG_PANEL)
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .rounding(Rounding::same(theme::RADIUS_CARD))
                .shadow(theme::floating_shadow())
                .inner_margin(Margin::same(28.0))
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Drop a video file to play")
                                .size(18.0)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("MP4 · MKV · MOV · WebM · AVI · MPEG-TS")
                                .small()
                                .color(theme::TEXT_SECONDARY),
                        );
                        ui.add_space(16.0);
                        let btn = egui::Button::new(
                            RichText::new("Open Video (Ctrl+O)")
                                .strong()
                                .color(theme::TEXT_ON_ACCENT),
                        )
                        .fill(theme::ACCENT_PRIMARY)
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(theme::RADIUS_CONTROL));
                        if ui.add(btn).clicked() {
                            open_clicked = true;
                        }

                        if !self.prefs.recent_files.is_empty() {
                            ui.add_space(20.0);
                            ui.label(
                                RichText::new("Recent Files")
                                    .small()
                                    .color(theme::TEXT_MUTED),
                            );
                            ui.add_space(6.0);
                            for path in &self.prefs.recent_files {
                                let name =
                                    path.file_name().and_then(|s| s.to_str()).unwrap_or("video");
                                if ui
                                    .add(ghost_button_rich(
                                        RichText::new(name).small().color(theme::TEXT_SECONDARY),
                                    ))
                                    .on_hover_text(path.display().to_string())
                                    .clicked()
                                {
                                    recent_clicked = Some(path.clone());
                                }
                            }
                        }
                    });
                });
        });

        if open_clicked {
            self.trigger_open_dialog(dialog, actions);
        } else if let Some(path) = recent_clicked {
            if let Some(action) = self.state.open_file(path) {
                actions.push(action);
            }
        }
    }

    pub(super) fn render_loading_state(&mut self, ui: &mut egui::Ui, now_ms: u64) {
        let (file_label, phase_label, scanned, progress) = match &self.state.phase {
            AppPhase::LoadingVideo {
                path,
                phase,
                scanned_packets,
                progress,
                ..
            } => (
                path.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("video")
                    .to_string(),
                phase.label().to_string(),
                *scanned_packets,
                *progress,
            ),
            _ => return,
        };

        let mut cancel_clicked = false;
        ui.centered_and_justified(|ui| {
            Frame::none()
                .fill(theme::BG_PANEL)
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .rounding(Rounding::same(theme::RADIUS_CARD))
                .shadow(theme::floating_shadow())
                .inner_margin(Margin::same(24.0))
                .show(ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(&file_label)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.add_space(12.0);
                        let (bar_rect, _) =
                            ui.allocate_exact_size(Vec2::new(240.0, 4.0), Sense::hover());
                        paint_progress_bar(ui.painter(), bar_rect, progress, 1.0, now_ms);

                        ui.add_space(10.0);
                        let detail = if scanned > 0 {
                            format!("{phase_label} ({scanned} frames)")
                        } else {
                            phase_label
                        };
                        ui.label(RichText::new(detail).small().color(theme::TEXT_SECONDARY));
                        ui.add_space(14.0);
                        if ui.button("Cancel (Esc)").clicked() {
                            cancel_clicked = true;
                        }
                    });
                });
        });

        if cancel_clicked {
            self.state.cancel_current();
        }
    }

    pub(super) fn render_error_state(
        &mut self,
        ui: &mut egui::Ui,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let (kind, message, recoverable) = match &self.state.phase {
            AppPhase::Error {
                kind,
                message,
                recoverable,
                ..
            } => (kind.clone(), message.clone(), *recoverable),
            _ => return,
        };

        let heading = match kind {
            ErrorKind::FfmpegInit => "FFmpeg initialization failed",
            ErrorKind::LoadFailed => "Unable to open video",
            ErrorKind::DecodeFailed => "Unable to decode frame",
        };

        let mut open_clicked = false;
        let mut dismiss_clicked = false;
        ui.centered_and_justified(|ui| {
            Frame::none()
                .fill(theme::BG_PANEL)
                .stroke(Stroke::new(1.0_f32, theme::STATUS_ERR))
                .rounding(Rounding::same(theme::RADIUS_CARD))
                .shadow(theme::floating_shadow())
                .inner_margin(Margin::same(24.0))
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(heading)
                                .strong()
                                .size(16.0)
                                .color(theme::STATUS_ERR),
                        );
                        ui.add_space(8.0);
                        ui.label(RichText::new(&message).small().color(theme::TEXT_PRIMARY));
                        if recoverable {
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                if ui.button("Open Another (Ctrl+O)").clicked() {
                                    open_clicked = true;
                                }
                                if ui.button("Dismiss (Esc)").clicked() {
                                    dismiss_clicked = true;
                                }
                            });
                        }
                    });
                });
        });

        if open_clicked {
            self.trigger_open_dialog(dialog, actions);
        } else if dismiss_clicked {
            self.state.cancel_current();
        }
    }
}

fn paint_progress_bar(
    painter: &Painter,
    bar_rect: Rect,
    progress: Option<f32>,
    alpha: f32,
    now_ms: u64,
) {
    let bar_h = bar_rect.height();
    let rounding = Rounding::same(bar_h * 0.5);
    painter.rect_filled(
        bar_rect,
        rounding,
        theme::with_alpha(theme::BG_CONTROL, alpha),
    );
    let accent = theme::with_alpha(theme::ACCENT_PRIMARY, alpha);
    match progress {
        Some(p) => {
            let fill_w = (bar_rect.width() * p.clamp(0.08, 1.0)).max(bar_h);
            let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_h));
            painter.rect_filled(fill_rect, rounding, accent);
        }
        None => {
            let pill_w = 56.0_f32.min(bar_rect.width() * 0.4);
            let travel = (bar_rect.width() - pill_w).max(0.0);
            let phase = ((now_ms % 1200) as f32) / 1200.0;
            let eased = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
            let fill_rect = Rect::from_min_size(
                Pos2::new(bar_rect.left() + travel * eased, bar_rect.top()),
                Vec2::new(pill_w, bar_h),
            );
            painter.rect_filled(fill_rect, rounding, accent);
        }
    }
}
