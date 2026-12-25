use std::path::PathBuf;

use egui::{
    Align2, FontId, Frame, Margin, Order, Painter, Pos2, Rect, RichText, Rounding, Sense, Shape,
    Stroke, Vec2,
};
use mivio_core::ports::FileDialogPort;
use mivio_core::state::{AppPhase, ErrorKind, WorkerAction, MIN_SPLASH_MS};

use crate::theme;

use super::{ghost_button_rich, MivioUi};

struct BounceSample {
    y: f32,
    scale_y: f32,
    alpha: f32,
}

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
        let mut rect = ctx.screen_rect();
        let is_fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        if !is_fullscreen {
            rect.min.y += theme::TOP_BAR_HEIGHT;
        }
        let layer_id = egui::LayerId::new(Order::Foreground, egui::Id::new("mivio_boot_overlay"));
        let painter = ctx.layer_painter(layer_id);
        painter.rect_filled(rect, 0.0, theme::with_alpha(theme::BG_CANVAS, alpha));
        self.paint_boot_visuals(&painter, rect, alpha, now_ms);
    }

    fn boot_anim_progress(&self, now_ms: u64) -> f32 {
        match &self.state.phase {
            AppPhase::Booting { started_ms, .. } => {
                let elapsed = now_ms.saturating_sub(*started_ms) as f32;
                (elapsed / (MIN_SPLASH_MS as f32)).clamp(0.0, 1.0)
            }
            _ => 1.0,
        }
    }

    fn paint_boot_visuals(&self, painter: &Painter, rect: Rect, alpha: f32, now_ms: u64) {
        let center = rect.center();
        let u = self.boot_anim_progress(now_ms);

        let lockup_baseline_y = center.y + 4.0;
        let emblem_w = 88.0_f32;
        let emblem_h = 72.0_f32;
        let brand_size = 64.0_f32;
        let letters = ["i", "v", "i", "o"];

        let use_brand = painter.ctx().fonts(|f| {
            f.families()
                .iter()
                .any(|fam| *fam == theme::brand_font_id(brand_size).family)
        });
        let make_font = |sz: f32| {
            if use_brand {
                theme::brand_font_id(sz)
            } else {
                FontId::proportional(sz)
            }
        };
        let mut letter_widths = [0.0_f32; 4];
        let mut letter_heights = [0.0_f32; 4];
        let mut ref_baseline_from_top = brand_size * 0.78;
        for (idx, ch) in letters.iter().enumerate() {
            let galley = painter.layout_no_wrap(
                (*ch).to_string(),
                make_font(brand_size),
                theme::TEXT_PURE_WHITE,
            );
            letter_widths[idx] = galley.size().x;
            letter_heights[idx] = galley.size().y;
            if *ch == "v" && galley.mesh_bounds.is_positive() {
                ref_baseline_from_top = galley.mesh_bounds.bottom();
            }
        }
        let ivio_w: f32 = letter_widths.iter().sum::<f32>() + 3.0;
        let gap = 2.0_f32;
        let total_w = emblem_w + gap + ivio_w;
        let start_x = center.x - total_w * 0.5;

        let emblem_scale = emblem_w / 176.0;
        let m_bottom_offset = (180.0 - 52.0 + 12.5) * emblem_scale;
        let emblem_rect = Rect::from_min_size(
            Pos2::new(start_x, lockup_baseline_y - m_bottom_offset),
            Vec2::new(emblem_w, emblem_h),
        );
        paint_animated_cat_m(painter, emblem_rect, u, alpha);

        let mut cursor_x = start_x + emblem_w + gap;
        for (idx, ch) in letters.iter().enumerate() {
            let start = 0.24 + (idx as f32) * 0.065;
            let raw = clamp01((u - start) / 0.38);
            let sample = lively_bounce(raw, 28.0, 26.0);
            let ch_alpha = alpha * sample.alpha;
            if ch_alpha > 0.01 {
                let effective_size =
                    (brand_size * (0.94 + 0.06 * sample.scale_y)).clamp(48.0, 74.0);
                let size_ratio = effective_size / brand_size;
                let galley = painter.layout_no_wrap(
                    (*ch).to_string(),
                    make_font(effective_size),
                    theme::with_alpha(theme::TEXT_PURE_WHITE, ch_alpha),
                );
                let gx = cursor_x + (letter_widths[idx] - galley.size().x) * 0.5;
                let gy = lockup_baseline_y - ref_baseline_from_top * size_ratio + sample.y;
                painter.galley(
                    Pos2::new(gx, gy),
                    galley,
                    theme::with_alpha(theme::TEXT_PURE_WHITE, ch_alpha),
                );
            }
            cursor_x += letter_widths[idx] + 1.0;
        }

        let sparks_origin = Pos2::new(
            start_x + emblem_w + gap,
            lockup_baseline_y - letter_heights[0] - 8.0,
        );
        paint_boot_sparks(painter, sparks_origin, ivio_w, u, alpha);

        let (progress, status_text) = self.boot_progress_info(u);
        let bar_rect =
            Rect::from_center_size(Pos2::new(center.x, center.y + 42.0), Vec2::new(196.0, 3.5));
        paint_progress_bar(painter, bar_rect, progress, alpha, now_ms);

        painter.text(
            Pos2::new(center.x, center.y + 62.0),
            Align2::CENTER_CENTER,
            status_text,
            FontId::proportional(11.5),
            theme::with_alpha(theme::TEXT_SECONDARY, alpha),
        );
    }

    fn boot_progress_info(&self, anim_u: f32) -> (Option<f32>, String) {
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
                    return (
                        Some(anim_u.max(0.1)),
                        self.tr("Ready", "準備完了").to_string(),
                    );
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
                let status = if *config_loaded && *ffmpeg_ready {
                    if anim_u < 0.45 {
                        self.tr("Initializing FFmpeg...", "FFmpeg を初期化中...")
                    } else if anim_u < 0.82 {
                        self.tr("Preparing workspace...", "ワークスペースを準備中...")
                    } else {
                        self.tr("Ready", "準備完了")
                    }
                } else {
                    self.tr("Initializing FFmpeg...", "FFmpeg を初期化中...")
                };
                (Some(anim_u.clamp(0.06, 1.0)), status.to_string())
            }
            AppPhase::Transitioning { .. } => (Some(1.0), self.tr("Ready", "準備完了").to_string()),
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
                            RichText::new(self.tr(
                                "Drop a video file or press Ctrl+O",
                                "動画ファイルをドロップするか Ctrl+O で開く",
                            ))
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
                            RichText::new(self.tr(
                                "Drop a video file to play",
                                "動画ファイルをドロップして再生",
                            ))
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
                            RichText::new(self.tr("Open Video (Ctrl+O)", "動画を開く (Ctrl+O)"))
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
                                RichText::new(self.tr("Recent Files", "最近開いたファイル"))
                                    .small()
                                    .color(theme::TEXT_MUTED),
                            );
                            ui.add_space(6.0);
                            for path in &self.prefs.recent_files {
                                let name =
                                    path.file_name().and_then(|s| s.to_str()).unwrap_or("video");
                                if ui
                                    .add(
                                        ghost_button_rich(
                                            RichText::new(name)
                                                .small()
                                                .color(theme::TEXT_SECONDARY),
                                        )
                                        .wrap_mode(egui::TextWrapMode::Truncate),
                                    )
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
                        if ui
                            .button(self.tr("Cancel (Esc)", "キャンセル (Esc)"))
                            .clicked()
                        {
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
            ErrorKind::FfmpegInit => self.tr(
                "FFmpeg initialization failed",
                "FFmpeg の初期化に失敗しました",
            ),
            ErrorKind::LoadFailed => self.tr("Unable to open video", "動画を開けませんでした"),
            ErrorKind::DecodeFailed => self.tr(
                "Unable to decode frame",
                "フレームをデコードできませんでした",
            ),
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
                            ui.allocate_ui_with_layout(
                                Vec2::new(ui.available_width(), 32.0),
                                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                                |ui| {
                                    ui.horizontal_centered(|ui| {
                                        if ui
                                            .button(self.tr(
                                                "Open Another (Ctrl+O)",
                                                "別の動画を開く (Ctrl+O)",
                                            ))
                                            .clicked()
                                        {
                                            open_clicked = true;
                                        }
                                        if ui
                                            .button(self.tr("Dismiss (Esc)", "閉じる (Esc)"))
                                            .clicked()
                                        {
                                            dismiss_clicked = true;
                                        }
                                    });
                                },
                            );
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

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn ease_out_expo(t: f32) -> f32 {
    let x = clamp01(t);
    if x >= 1.0 {
        1.0
    } else {
        1.0 - 2.0_f32.powf(-10.0 * x)
    }
}

fn ease_out_quint(t: f32) -> f32 {
    let u = 1.0 - clamp01(t);
    1.0 - u * u * u * u * u
}

fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.85_f32;
    let c3 = c1 + 1.0;
    let u = clamp01(t) - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

fn lively_bounce(raw: f32, start_y: f32, apex: f32) -> BounceSample {
    let t = clamp01(raw);
    if t <= 0.0 {
        return BounceSample {
            y: start_y,
            scale_y: 1.14,
            alpha: 0.0,
        };
    }
    if t >= 1.0 {
        return BounceSample {
            y: 0.0,
            scale_y: 1.0,
            alpha: 1.0,
        };
    }

    let alpha = clamp01(t * 10.0);
    let (y, scale_y) = if t < 0.36 {
        let p = ease_out_expo(t / 0.36);
        let stretch = (p * std::f32::consts::PI).sin() * 0.12;
        (lerp(start_y, -apex, p), 1.0 + stretch)
    } else if t < 0.62 {
        let p = (t - 0.36) / 0.26;
        let impact = ((p - 0.7) / 0.3).max(0.0);
        (lerp(-apex, 0.0, p * p), 1.0 - impact * 0.12)
    } else if t < 0.84 {
        let p = (t - 0.62) / 0.22;
        let arc = (p * std::f32::consts::PI).sin();
        (-apex * 0.28 * arc, lerp(0.88, 1.04, p))
    } else {
        let p = ease_out_quint((t - 0.84) / 0.16);
        (0.0, lerp(1.04, 1.0, p))
    };

    BounceSample { y, scale_y, alpha }
}

fn rotate_around(pt: Pos2, pivot: Pos2, radians: f32) -> Pos2 {
    let (s, c) = radians.sin_cos();
    let dx = pt.x - pivot.x;
    let dy = pt.y - pivot.y;
    Pos2::new(pivot.x + dx * c - dy * s, pivot.y + dx * s + dy * c)
}

fn scale_around(pt: Pos2, pivot: Pos2, factor: f32) -> Pos2 {
    Pos2::new(
        pivot.x + (pt.x - pivot.x) * factor,
        pivot.y + (pt.y - pivot.y) * factor,
    )
}

fn cubic_bezier(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    let x = uu * u * p0.x + 3.0 * uu * t * p1.x + 3.0 * u * tt * p2.x + tt * t * p3.x;
    let y = uu * u * p0.y + 3.0 * uu * t * p1.y + 3.0 * u * tt * p2.y + tt * t * p3.y;
    Pos2::new(x, y)
}

fn paint_animated_cat_m(painter: &Painter, rect: Rect, u: f32, layer_alpha: f32) {
    let b = lively_bounce(clamp01((u - 0.02) / 0.38), 20.0, 18.0);
    if b.alpha <= 0.01 || layer_alpha <= 0.01 {
        return;
    }
    let tint = |c: egui::Color32| theme::blend_over_canvas(c, b.alpha, layer_alpha);

    let scale = rect.width() / 176.0;
    let map = |vx: f32, vy: f32| {
        Pos2::new(
            rect.left() + (vx - 22.0) * scale,
            rect.top() + (vy - 52.0) * scale + b.y,
        )
    };

    let tail_p = clamp01((u - 0.27) / 0.15);
    if tail_p > 0.01 {
        let tail_s = ease_out_back(tail_p).max(0.01);
        let tail_wag = (u * std::f32::consts::PI * 5.2).sin() * 11.0_f32.to_radians();
        let pivot = map(72.0, 182.0);
        let mut pts = Vec::with_capacity(21);
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let raw = cubic_bezier(
                map(72.0, 182.0),
                map(47.0, 184.0),
                map(39.0, 170.0),
                map(46.0, 155.0),
                t,
            );
            pts.push(rotate_around(
                scale_around(raw, pivot, tail_s),
                pivot,
                tail_wag,
            ));
        }
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            let raw = cubic_bezier(
                map(46.0, 155.0),
                map(51.0, 144.0),
                map(43.0, 137.0),
                map(36.0, 146.0),
                t,
            );
            pts.push(rotate_around(
                scale_around(raw, pivot, tail_s),
                pivot,
                tail_wag,
            ));
        }
        let tail_w = 11.0 * scale;
        painter.add(Shape::line(
            pts.clone(),
            Stroke::new(tail_w, tint(theme::ICON_EAR_OUTER)),
        ));
        if let Some(&tip) = pts.last() {
            painter.circle_filled(tip, tail_w * 0.55, tint(theme::ICON_TAIL_ACCENT));
        }
    }

    let ear_p = clamp01((u - 0.24) / 0.15);
    if ear_p > 0.01 {
        let ear_s = ease_out_back(ear_p).max(0.01);
        let wiggle = if u > 0.56 {
            (((u - 0.56) / 0.44) * std::f32::consts::PI * 2.5).sin() * 6.5_f32.to_radians()
        } else {
            0.0
        };
        let paint_ear =
            |outer: [(f32, f32); 3], inner: [(f32, f32); 3], pv: (f32, f32), rot: f32| {
                let pivot = map(pv.0, pv.1);
                let tf = |pt: (f32, f32)| {
                    rotate_around(scale_around(map(pt.0, pt.1), pivot, ear_s), pivot, rot)
                };
                painter.add(Shape::convex_polygon(
                    outer.into_iter().map(tf).collect(),
                    tint(theme::ICON_EAR_OUTER),
                    Stroke::NONE,
                ));
                painter.add(Shape::convex_polygon(
                    inner.into_iter().map(tf).collect(),
                    tint(theme::ICON_EAR_ACCENT),
                    Stroke::NONE,
                ));
            };
        paint_ear(
            [(71.0, 96.0), (76.0, 60.0), (105.0, 86.0)],
            [(77.0, 90.0), (80.0, 71.0), (97.0, 87.0)],
            (88.0, 94.0),
            -wiggle,
        );
        paint_ear(
            [(185.0, 96.0), (180.0, 60.0), (151.0, 86.0)],
            [(179.0, 90.0), (176.0, 71.0), (159.0, 87.0)],
            (168.0, 94.0),
            wiggle,
        );
    }

    let mut stroke1 = Vec::with_capacity(20);
    stroke1.push(map(76.0, 180.0));
    stroke1.push(map(76.0, 114.0));
    for i in 1..=16 {
        let ang = std::f32::consts::PI * (1.0 - i as f32 / 16.0);
        stroke1.push(map(102.0 + 26.0 * ang.cos(), 114.0 - 26.0 * ang.sin()));
    }
    stroke1.push(map(128.0, 180.0));

    let mut stroke2 = Vec::with_capacity(20);
    stroke2.push(map(128.0, 114.0));
    for i in 1..=16 {
        let ang = std::f32::consts::PI * (1.0 - i as f32 / 16.0);
        stroke2.push(map(154.0 + 26.0 * ang.cos(), 114.0 - 26.0 * ang.sin()));
    }
    stroke2.push(map(180.0, 144.0));

    let len1 = polyline_len(&stroke1);
    let len2 = polyline_len(&stroke2);
    let m_frac = ease_out_expo(clamp01((u - 0.02) / 0.26));
    let target_len = (len1 + len2) * m_frac;

    let stroke_w = 25.0 * scale;
    let stroke_col = tint(theme::TEXT_PURE_WHITE);

    let drawn1 = trim_polyline_to_len(&stroke1, target_len.min(len1));
    if drawn1.len() >= 2 {
        painter.add(Shape::line(
            drawn1.clone(),
            Stroke::new(stroke_w, stroke_col),
        ));
        if let Some(&first) = drawn1.first() {
            painter.circle_filled(first, stroke_w * 0.5, stroke_col);
        }
        if let Some(&last) = drawn1.last() {
            painter.circle_filled(last, stroke_w * 0.5, stroke_col);
        }
    }

    if target_len > len1 {
        let drawn2 = trim_polyline_to_len(&stroke2, target_len - len1);
        if drawn2.len() >= 2 {
            painter.add(Shape::line(
                drawn2.clone(),
                Stroke::new(stroke_w, stroke_col),
            ));
            if let Some(&last) = drawn2.last() {
                painter.circle_filled(last, stroke_w * 0.5, stroke_col);
            }
        }
    }

    let dot_p = clamp01((u - 0.22) / 0.16);
    if dot_p > 0.01 {
        let dot_b = lively_bounce(dot_p, -22.0 * scale, 8.0 * scale);
        let dot_s = ease_out_back(dot_p).max(0.01);
        let dot_center = Pos2::new(map(180.0, 180.0).x, map(180.0, 180.0).y + dot_b.y);
        painter.circle_filled(
            dot_center,
            12.5 * scale * dot_s,
            tint(theme::ICON_TAIL_ACCENT),
        );
    }
}

fn polyline_len(pts: &[Pos2]) -> f32 {
    pts.windows(2).map(|pair| pair[0].distance(pair[1])).sum()
}

fn trim_polyline_to_len(pts: &[Pos2], target: f32) -> Vec<Pos2> {
    if pts.len() < 2 || target <= 0.0 {
        return Vec::new();
    }
    let mut out = vec![pts[0]];
    let mut acc = 0.0_f32;
    for pair in pts.windows(2) {
        let seg = pair[0].distance(pair[1]);
        if acc + seg >= target {
            let rem = (target - acc).max(0.0);
            let t = if seg > 1e-4 { rem / seg } else { 0.0 };
            out.push(Pos2::new(
                lerp(pair[0].x, pair[1].x, t),
                lerp(pair[0].y, pair[1].y, t),
            ));
            return out;
        }
        acc += seg;
        out.push(pair[1]);
    }
    out
}

fn paint_boot_sparks(painter: &Painter, origin: Pos2, width: f32, u: f32, layer_alpha: f32) {
    let sp_raw = clamp01((u - 0.36) / 0.34);
    if sp_raw <= 0.0 || sp_raw >= 1.0 {
        return;
    }
    let specs = [
        (0.10_f32, 6.0_f32, 3.2_f32, theme::ACCENT_PRIMARY),
        (0.38, 0.0, 2.8, theme::ICON_TAIL_ACCENT),
        (0.68, 5.0, 3.2, theme::ICON_EAR_ACCENT),
        (0.96, 16.0, 3.4, theme::ACCENT_PRIMARY),
    ];
    for (idx, (rx, dy, radius, color)) in specs.into_iter().enumerate() {
        let local = clamp01((sp_raw - idx as f32 * 0.06) / 0.62);
        if local <= 0.0 || local >= 1.0 {
            continue;
        }
        let pop = (local * std::f32::consts::PI).sin();
        let a = (pop * 1.4).min(1.0) * layer_alpha;
        let lift = -12.0 * ease_out_expo(local);
        painter.circle_filled(
            Pos2::new(origin.x + width * rx, origin.y + dy + lift),
            radius,
            theme::with_alpha(color, a),
        );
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
