use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{
    Align, Align2, Color32, ColorImage, Event, FontId, Frame, Key, Layout, Margin, Order, Painter,
    PointerButton, Pos2, Rect, RichText, Rounding, Sense, Stroke, TextureFilter, TextureHandle,
    TextureOptions, Vec2,
};
use mivio_core::cache::DecodedFrame;
use mivio_core::format::{
    build_hud_readout, format_header_csv, format_header_tsv, format_measurement_csv,
    format_measurement_tsv,
};
use mivio_core::index::{AnomalyFlag, StreamRateKind};
use mivio_core::ports::{ClipboardPort, DecodeError, FileDialogPort};
use mivio_core::state::{AppPhase, AppState, BgEvent, VideoSession, WorkerAction};

use crate::adapters::{save_frame_png, PersistedPrefs};
use crate::theme;

const ZOOM_MIN: f32 = 0.25;
const ZOOM_MAX: f32 = 16.0;
const ZOOM_STEP_FACTOR: f32 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ZoomMode {
    Fit,
    Scale(f32),
}

impl ZoomMode {
    pub fn label(self) -> String {
        match self {
            Self::Fit => "Fit".to_string(),
            Self::Scale(s) => format!("{}%", (s * 100.0).round() as i32),
        }
    }

    pub fn uses_nearest_filter(self) -> bool {
        match self {
            Self::Fit => false,
            Self::Scale(s) => (s - 1.0).abs() < 0.01 || s >= 2.0,
        }
    }
}

pub struct MivioUi {
    pub state: AppState,
    pub prefs: PersistedPrefs,
    pub zoom_mode: ZoomMode,
    pub pan_offset: Vec2,
    pub jump_modal_open: bool,
    pub jump_input: String,
    pub jump_focus_pending: bool,
    frame_texture: Option<TextureHandle>,
    uploaded_key: Option<(u64, usize, bool)>,
    theme_applied: bool,
    ime_allowed: Option<bool>,
    last_notice_text: Option<String>,
    notice_expires_ms: Option<u64>,
}

impl MivioUi {
    pub fn new(started_ms: u64, cli_path: Option<PathBuf>, prefs: PersistedPrefs) -> Self {
        let mut state = AppState::new(started_ms, cli_path);
        state.hud_visible = prefs.hud_visible;
        Self {
            state,
            prefs,
            zoom_mode: ZoomMode::Fit,
            pan_offset: Vec2::ZERO,
            jump_modal_open: false,
            jump_input: String::new(),
            jump_focus_pending: false,
            frame_texture: None,
            uploaded_key: None,
            theme_applied: false,
            ime_allowed: None,
            last_notice_text: None,
            notice_expires_ms: None,
        }
    }

    pub fn update(
        &mut self,
        ctx: &egui::Context,
        now_ms: u64,
        bg_events: Vec<BgEvent>,
        clipboard: &mut dyn ClipboardPort,
        dialog: &mut dyn FileDialogPort,
    ) -> Vec<WorkerAction> {
        if !self.theme_applied {
            theme::apply_theme(ctx);
            self.theme_applied = true;
        }

        let mut actions = Vec::new();
        for evt in bg_events {
            match &evt {
                BgEvent::LoadComplete {
                    generation_id,
                    metadata,
                    ..
                } if *generation_id == self.state.active_generation_id => {
                    self.prefs.record_opened_file(&metadata.path);
                    self.zoom_mode = ZoomMode::Fit;
                    self.pan_offset = Vec2::ZERO;
                }
                BgEvent::LoadFailed {
                    generation_id,
                    error: DecodeError::FileNotFound(missing),
                } if *generation_id == self.state.active_generation_id => {
                    self.prefs.remove_recent_file(Path::new(missing));
                }
                _ => {}
            }
            actions.extend(self.state.handle_bg_event(evt, now_ms));
        }
        actions.extend(self.state.tick(now_ms));

        self.handle_dropped_files(ctx, &mut actions);
        self.handle_keyboard(ctx, now_ms, clipboard, dialog, &mut actions);
        self.sync_frame_texture(ctx);

        let transition_alpha = self.state.transition_alpha(now_ms);
        match &self.state.phase {
            AppPhase::Booting { .. } => {
                self.render_boot_screen(ctx, 1.0);
            }
            AppPhase::Transitioning { next, .. } => {
                self.render_phase_preview(ctx, next);
                if let Some(alpha) = transition_alpha {
                    self.render_boot_overlay(ctx, alpha);
                }
            }
            _ => {
                self.render_workspace(ctx, now_ms, clipboard, dialog, &mut actions);
            }
        }

        if self.jump_modal_open {
            self.render_jump_modal(ctx, &mut actions);
        }

        if self.state.status_notice != self.last_notice_text {
            self.last_notice_text = self.state.status_notice.clone();
            self.notice_expires_ms = self
                .state
                .status_notice
                .as_ref()
                .map(|_| now_ms.saturating_add(4_000));
        }
        if let Some(exp) = self.notice_expires_ms {
            if now_ms >= exp {
                self.state.status_notice = None;
                self.last_notice_text = None;
                self.notice_expires_ms = None;
            }
        }

        if self.ime_allowed != Some(false) {
            ctx.send_viewport_cmd(egui::ViewportCommand::IMEAllowed(false));
            self.ime_allowed = Some(false);
        }

        let mut repaint_ms = self.state.next_repaint_delay_ms(now_ms);
        if let Some(exp) = self.notice_expires_ms {
            let rem = exp.saturating_sub(now_ms).max(16);
            repaint_ms = Some(repaint_ms.map_or(rem, |cur| cur.min(rem)));
        }
        if let Some(delay_ms) = repaint_ms {
            ctx.request_repaint_after(Duration::from_millis(delay_ms));
        }

        actions
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context, actions: &mut Vec<WorkerAction>) {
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

    fn handle_keyboard(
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

        let ctrl_o = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::O));
        if ctrl_o {
            self.trigger_open_dialog(dialog, actions);
            return;
        }

        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if escape {
            self.state.cancel_current();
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

        let ctrl_s = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S));
        if ctrl_s {
            self.export_current_png(dialog);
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

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Space)) {
            if let Some(action) = self.state.toggle_play(now_ms) {
                actions.push(action);
            }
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

    fn open_jump_modal(&mut self) {
        if let AppPhase::Ready { session, .. } = &self.state.phase {
            self.jump_input = session.displayed_frame.to_string();
            self.jump_modal_open = true;
            self.jump_focus_pending = true;
        }
    }

    fn trigger_open_dialog(
        &mut self,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let initial_dir = self.prefs.last_folder.as_deref();
        if let Some(path) = dialog.pick_video_file(initial_dir) {
            if let Some(action) = self.state.open_file(path) {
                actions.push(action);
            }
        }
    }

    fn copy_current_tsv(&mut self, clipboard: &mut dyn ClipboardPort) {
        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };
        if let Some(tsv) = format_measurement_tsv(
            &session.metadata.file_name,
            &session.index,
            session.displayed_frame,
            session.t0_frame,
        ) {
            match clipboard.set_text(&tsv) {
                Ok(()) => {
                    self.state.status_notice =
                        Some(format!("Copied TSV row for #{}", session.displayed_frame));
                }
                Err(err) => {
                    self.state.status_notice = Some(err);
                }
            }
        }
    }

    fn copy_current_csv(&mut self, clipboard: &mut dyn ClipboardPort) {
        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };
        if let Some(csv) = format_measurement_csv(
            &session.metadata.file_name,
            &session.index,
            session.displayed_frame,
            session.t0_frame,
        ) {
            match clipboard.set_text(&csv) {
                Ok(()) => {
                    self.state.status_notice =
                        Some(format!("Copied CSV row for #{}", session.displayed_frame));
                }
                Err(err) => {
                    self.state.status_notice = Some(err);
                }
            }
        }
    }

    fn copy_header_tsv(&mut self, clipboard: &mut dyn ClipboardPort) {
        let header = format_header_tsv();
        match clipboard.set_text(&header) {
            Ok(()) => {
                self.state.status_notice = Some("Copied 11-column TSV header".to_string());
            }
            Err(err) => {
                self.state.status_notice = Some(err);
            }
        }
    }

    fn copy_header_csv(&mut self, clipboard: &mut dyn ClipboardPort) {
        let header = format_header_csv();
        match clipboard.set_text(&header) {
            Ok(()) => {
                self.state.status_notice = Some("Copied 11-column CSV header".to_string());
            }
            Err(err) => {
                self.state.status_notice = Some(err);
            }
        }
    }

    fn copy_current_image(&mut self, clipboard: &mut dyn ClipboardPort) {
        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };
        let Some(frame) = session.current_frame.as_ref() else {
            return;
        };
        match clipboard.set_image_rgba(frame.width, frame.height, &frame.rgba) {
            Ok(()) => {
                self.state.status_notice = Some(format!(
                    "Copied frame #{} ({}x{}) to clipboard",
                    frame.index, frame.width, frame.height
                ));
            }
            Err(err) => {
                self.state.status_notice = Some(err);
            }
        }
    }

    fn export_current_png(&mut self, dialog: &mut dyn FileDialogPort) {
        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };
        let Some(frame) = session.current_frame.as_ref() else {
            return;
        };
        let stem = Path::new(&session.metadata.file_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("frame");
        let default_name = format!("{stem}_f{:06}.png", frame.index);
        let initial_dir = self
            .prefs
            .last_folder
            .as_deref()
            .or_else(|| session.metadata.path.parent());
        if let Some(out_path) = dialog.pick_save_png_path(initial_dir, &default_name) {
            match save_frame_png(&out_path, frame) {
                Ok(()) => {
                    self.state.status_notice = Some(format!(
                        "Saved PNG: {}",
                        out_path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("frame.png")
                    ));
                }
                Err(err) => {
                    self.state.status_notice = Some(err);
                }
            }
        }
    }

    fn sync_frame_texture(&mut self, ctx: &egui::Context) {
        let AppPhase::Ready {
            generation_id,
            session,
        } = &self.state.phase
        else {
            return;
        };
        let Some(frame) = session.current_frame.as_ref() else {
            return;
        };
        let nearest = self.zoom_mode.uses_nearest_filter();
        let key = (*generation_id, frame.index, nearest);
        if self.uploaded_key == Some(key) {
            return;
        }

        let options = TextureOptions {
            magnification: if nearest {
                TextureFilter::Nearest
            } else {
                TextureFilter::Linear
            },
            minification: TextureFilter::Linear,
            ..TextureOptions::default()
        };
        let image = frame_to_color_image(frame);
        match self.frame_texture.as_mut() {
            Some(handle) => {
                handle.set(image, options);
            }
            None => {
                let handle = ctx.load_texture("mivio_frame", image, options);
                self.frame_texture = Some(handle);
            }
        }
        self.uploaded_key = Some(key);
    }

    fn render_boot_screen(&self, ctx: &egui::Context, alpha: f32) {
        egui::CentralPanel::default()
            .frame(Frame::none().fill(theme::BG_CANVAS))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                self.paint_boot_visuals(ui.painter(), rect, alpha);
            });
    }

    fn render_boot_overlay(&self, ctx: &egui::Context, alpha: f32) {
        let rect = ctx.screen_rect();
        let layer_id = egui::LayerId::new(Order::Foreground, egui::Id::new("mivio_boot_overlay"));
        let painter = ctx.layer_painter(layer_id);
        painter.rect_filled(rect, 0.0, theme::with_alpha(theme::BG_CANVAS, alpha));
        self.paint_boot_visuals(&painter, rect, alpha);
    }

    fn paint_boot_visuals(&self, painter: &Painter, rect: Rect, alpha: f32) {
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
        let bar_width = 200.0;
        let bar_height = 4.0;
        let bar_rect = Rect::from_center_size(
            Pos2::new(center.x, center.y + 14.0),
            Vec2::new(bar_width, bar_height),
        );
        painter.rect_filled(
            bar_rect,
            Rounding::same(bar_height * 0.5),
            theme::with_alpha(theme::BG_CONTROL, alpha),
        );
        let fill_w = (bar_width * progress.clamp(0.08, 1.0)).max(bar_height);
        let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_height));
        painter.rect_filled(
            fill_rect,
            Rounding::same(bar_height * 0.5),
            theme::with_alpha(theme::ACCENT_PRIMARY, alpha),
        );

        painter.text(
            Pos2::new(center.x, center.y + 34.0),
            Align2::CENTER_CENTER,
            status_text,
            FontId::proportional(11.5),
            theme::with_alpha(theme::TEXT_SECONDARY, alpha),
        );
    }

    fn boot_progress_info(&self) -> (f32, String) {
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
                    return (1.0, "Ready".to_string());
                }
                if let Some(phase) = cli_load_phase {
                    let frac = cli_progress.unwrap_or(0.5);
                    let pct = 0.5 + frac * 0.5;
                    let text = if *cli_scanned_packets > 0 {
                        format!("{} ({} frames)", phase.label(), cli_scanned_packets)
                    } else {
                        phase.label().to_string()
                    };
                    return (pct, text);
                }
                match (*config_loaded, *ffmpeg_ready) {
                    (false, false) => (0.2, "Starting up...".to_string()),
                    (true, false) => (0.5, "Starting up...".to_string()),
                    (false, true) => (0.7, "Starting up...".to_string()),
                    (true, true) => (1.0, "Ready".to_string()),
                }
            }
            AppPhase::Transitioning { .. } => (1.0, "Ready".to_string()),
            _ => (1.0, String::new()),
        }
    }

    fn render_phase_preview(&self, ctx: &egui::Context, next: &AppPhase) {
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

    fn render_workspace(
        &mut self,
        ctx: &egui::Context,
        now_ms: u64,
        clipboard: &mut dyn ClipboardPort,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        self.render_top_bar(ctx, dialog, actions);

        if matches!(self.state.phase, AppPhase::Ready { .. }) {
            self.render_bottom_dock(ctx, now_ms, actions);
            let screen_w = ctx.screen_rect().width();
            if self.state.detail_panel_open {
                if screen_w < theme::OVERLAY_PANEL_THRESHOLD {
                    self.render_detail_overlay(ctx, clipboard, dialog, actions);
                } else {
                    egui::SidePanel::right("mivio_detail_panel")
                        .exact_width(theme::DETAIL_PANEL_WIDTH + theme::DETAIL_CARD_MARGIN * 2.0)
                        .resizable(false)
                        .frame(
                            Frame::none()
                                .fill(theme::BG_CANVAS)
                                .inner_margin(Margin::same(theme::DETAIL_CARD_MARGIN)),
                        )
                        .show(ctx, |ui| {
                            Frame::none()
                                .fill(theme::BG_PANEL)
                                .rounding(Rounding::same(theme::RADIUS_CARD))
                                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                .shadow(theme::floating_shadow())
                                .inner_margin(Margin::same(14.0))
                                .show(ui, |ui| {
                                    ui.set_min_height(ui.available_height());
                                    self.render_detail_contents(ui, clipboard, dialog, actions);
                                });
                        });
                }
            }
        }

        egui::CentralPanel::default()
            .frame(Frame::none().fill(theme::BG_CANVAS))
            .show(ctx, |ui| match &self.state.phase {
                AppPhase::Idle => self.render_idle_dropzone(ui, dialog, actions),
                AppPhase::LoadingVideo { .. } => self.render_loading_state(ui),
                AppPhase::Error { .. } => self.render_error_state(ui, dialog, actions),
                AppPhase::Ready { .. } => self.render_video_viewport(ui),
                AppPhase::Booting { .. } | AppPhase::Transitioning { .. } => {}
            });
    }

    fn render_top_bar(
        &mut self,
        ctx: &egui::Context,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let compact = ctx.screen_rect().width() < theme::COMPACT_WIDTH_THRESHOLD;
        egui::TopBottomPanel::top("mivio_top_bar")
            .exact_height(theme::TOP_BAR_HEIGHT)
            .frame(
                Frame::none()
                    .fill(theme::BG_PANEL)
                    .inner_margin(Margin::symmetric(14.0, 4.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("mivio")
                            .strong()
                            .size(14.5)
                            .color(theme::TEXT_PRIMARY),
                    );
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter()
                        .circle_filled(dot_rect.center(), 3.5, theme::ACCENT_PRIMARY);

                    ui.add_space(4.0);

                    if ui
                        .add(ghost_button("Open"))
                        .on_hover_text("Ctrl+O")
                        .clicked()
                    {
                        self.trigger_open_dialog(dialog, actions);
                    }

                    if let AppPhase::Ready { session, .. } = &self.state.phase {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(&session.metadata.file_name)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        let res = format!("{}x{}", session.metadata.width, session.metadata.height);
                        render_meta_pill(ui, &res, theme::TEXT_SECONDARY);
                        if !compact {
                            let codec_info = format!(
                                "{} · {}",
                                session.metadata.codec_name, session.metadata.pixel_format
                            );
                            render_meta_pill(ui, &codec_info, theme::TEXT_SECONDARY);
                            if session.metadata.has_non_square_sar() {
                                let sar = format!(
                                    "SAR {}:{}",
                                    session.metadata.sar_num, session.metadata.sar_den
                                );
                                render_meta_pill(ui, &sar, theme::STATUS_WARN);
                            }
                            let rate_badge = match session.index.rate_kind() {
                                StreamRateKind::Cfr => "CFR",
                                StreamRateKind::Vfr => "VFR",
                                StreamRateKind::NotApplicable => "N/A",
                            };
                            let badge_color = match session.index.rate_kind() {
                                StreamRateKind::Vfr => theme::STATUS_WARN,
                                _ => theme::TEXT_SECONDARY,
                            };
                            render_meta_pill(ui, rate_badge, badge_color);
                        }
                    }

                    if let Some(notice) = &self.state.status_notice {
                        if !compact {
                            ui.add_space(6.0);
                            ui.label(RichText::new(notice).small().color(theme::ACCENT_PRIMARY));
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let inspector_btn = ui
                            .add(toggle_button("Inspector", self.state.detail_panel_open))
                            .on_hover_text("Toggle Detail Card (D / Tab)");
                        if inspector_btn.clicked() {
                            self.state.detail_panel_open = !self.state.detail_panel_open;
                        }

                        let hud_btn = ui
                            .add(toggle_button("HUD", self.state.hud_visible))
                            .on_hover_text("Toggle Pill HUD (H)");
                        if hud_btn.clicked() {
                            self.state.hud_visible = !self.state.hud_visible;
                            self.prefs.hud_visible = self.state.hud_visible;
                        }

                        if matches!(self.state.phase, AppPhase::Ready { .. })
                            && ui
                                .add(ghost_button_rich(
                                    RichText::new(self.zoom_mode.label())
                                        .monospace()
                                        .color(theme::TEXT_PRIMARY),
                                ))
                                .on_hover_text("Click to toggle Fit / 100% (F / 1)")
                                .clicked()
                        {
                            self.zoom_mode = match self.zoom_mode {
                                ZoomMode::Fit => ZoomMode::Scale(1.0),
                                ZoomMode::Scale(_) => ZoomMode::Fit,
                            };
                            self.pan_offset = Vec2::ZERO;
                        }
                    });
                });
            });
    }

    fn render_idle_dropzone(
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

    fn render_loading_state(&mut self, ui: &mut egui::Ui) {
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
                        let bar_h = 4.0;
                        let (bar_rect, _) =
                            ui.allocate_exact_size(Vec2::new(240.0, bar_h), Sense::hover());
                        ui.painter().rect_filled(
                            bar_rect,
                            Rounding::same(bar_h * 0.5),
                            theme::BG_CONTROL,
                        );
                        let frac = progress.unwrap_or(0.35).clamp(0.08, 1.0);
                        let fill = Rect::from_min_size(
                            bar_rect.min,
                            Vec2::new((bar_rect.width() * frac).max(bar_h), bar_h),
                        );
                        ui.painter().rect_filled(
                            fill,
                            Rounding::same(bar_h * 0.5),
                            theme::ACCENT_PRIMARY,
                        );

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

    fn render_error_state(
        &mut self,
        ui: &mut egui::Ui,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let (message, recoverable) = match &self.state.phase {
            AppPhase::Error {
                message,
                recoverable,
                ..
            } => (message.clone(), *recoverable),
            _ => return,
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
                            RichText::new("Unable to open video")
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

    fn render_video_viewport(&mut self, ui: &mut egui::Ui) {
        let full_rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(full_rect, Sense::click_and_drag());

        if response.double_clicked() {
            self.zoom_mode = match self.zoom_mode {
                ZoomMode::Fit => ZoomMode::Scale(1.0),
                ZoomMode::Scale(_) => ZoomMode::Fit,
            };
            self.pan_offset = Vec2::ZERO;
        }

        let safe_rect = full_rect.shrink(theme::VIEWPORT_SAFE_MARGIN);
        let ppp = ui.ctx().pixels_per_point();
        let frame_dims = match &self.state.phase {
            AppPhase::Ready { session, .. } => session
                .current_frame
                .as_ref()
                .map(|f| (f.width, f.height, session.metadata.display_aspect_ratio())),
            _ => None,
        };

        if (response.dragged_by(PointerButton::Primary)
            || response.dragged_by(PointerButton::Middle))
            && !matches!(self.zoom_mode, ZoomMode::Fit)
        {
            self.pan_offset += response.drag_delta();
        }

        if response.hovered() {
            let scroll_y = ui.ctx().input(|i| i.raw_scroll_delta.y);
            if scroll_y != 0.0 {
                let factor = if scroll_y > 0.0 {
                    ZOOM_STEP_FACTOR
                } else {
                    1.0 / ZOOM_STEP_FACTOR
                };
                let old_scale = match self.zoom_mode {
                    ZoomMode::Fit => frame_dims
                        .map(|(w, h, dar)| compute_fit_scale(safe_rect.size(), w, h, dar, ppp))
                        .unwrap_or(1.0),
                    ZoomMode::Scale(s) => s,
                };
                let new_scale = (old_scale * factor).clamp(ZOOM_MIN, ZOOM_MAX);
                self.zoom_mode = ZoomMode::Scale(new_scale);
                if let Some(hover_pos) = response.hover_pos() {
                    let rel = hover_pos - safe_rect.center() - self.pan_offset;
                    let ratio = new_scale / old_scale.max(0.01);
                    self.pan_offset -= rel * (ratio - 1.0);
                }
            }
        }

        if let Some((fw, fh, dar)) = frame_dims {
            let draw_size =
                compute_video_draw_size(safe_rect.size(), fw, fh, dar, self.zoom_mode, ppp);
            self.pan_offset = clamp_pan_offset(self.pan_offset, draw_size, safe_rect.size());
        }

        let painter = ui.painter_at(full_rect);
        painter.rect_filled(full_rect, 0.0, theme::BG_CANVAS);

        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };

        if let (Some(tex), Some(frame)) =
            (self.frame_texture.as_ref(), session.current_frame.as_ref())
        {
            let target_size = compute_video_draw_size(
                safe_rect.size(),
                frame.width,
                frame.height,
                session.metadata.display_aspect_ratio(),
                self.zoom_mode,
                ppp,
            );
            let center = safe_rect.center() + self.pan_offset;
            let draw_rect = Rect::from_center_size(center, target_size);
            let clipped = ui.painter_at(safe_rect);
            clipped.image(
                tex.id(),
                draw_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        if self.state.hud_visible {
            self.paint_minimal_hud(&painter, safe_rect, session);
        }

        if ui.ctx().screen_rect().width() < theme::COMPACT_WIDTH_THRESHOLD {
            if let Some(notice) = &self.state.status_notice {
                paint_compact_notice(&painter, safe_rect, notice);
            }
        }
    }

    fn paint_minimal_hud(&self, painter: &Painter, safe_rect: Rect, session: &VideoSession) {
        let Some(hud) =
            build_hud_readout(&session.index, session.displayed_frame, session.t0_frame)
        else {
            return;
        };

        let mut lines = vec![
            format!("{}   {}", hud.frame_position, hud.timecode),
            format!(
                "{}   {}   {}",
                hud.t0_label, hud.delta_frames_label, hud.delta_time_label
            ),
            hud.dt_prev_label,
        ];
        if !hud.anomalies.is_empty() {
            let flags: Vec<&str> = hud.anomalies.iter().map(|a| a.as_str()).collect();
            lines.push(format!("ANOMALY: {}", flags.join(" · ")));
        }

        let font = FontId::monospace(13.0);
        let line_h = 18.0;
        let pad_x = 10.0;
        let pad_y = 6.0;
        let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(20);
        let box_w = (max_chars as f32 * 8.0 + pad_x * 2.0).min(safe_rect.width());
        let box_h = lines.len() as f32 * line_h + pad_y * 2.0;

        let hud_rect = Rect::from_min_size(
            Pos2::new(safe_rect.left() + 8.0, safe_rect.top() + 8.0),
            Vec2::new(box_w, box_h),
        );
        let rounding = Rounding::same(theme::RADIUS_HUD);
        painter.add(theme::hud_shadow().as_shape(hud_rect, rounding));
        painter.rect_filled(hud_rect, rounding, theme::HUD_BACKING);

        for (i, line) in lines.iter().enumerate() {
            let color = if i == 3 {
                theme::STATUS_WARN
            } else if i == 0 {
                theme::TEXT_PRIMARY
            } else {
                theme::TEXT_SECONDARY
            };
            painter.text(
                Pos2::new(
                    hud_rect.left() + pad_x,
                    hud_rect.top() + pad_y + i as f32 * line_h,
                ),
                Align2::LEFT_TOP,
                line,
                font.clone(),
                color,
            );
        }
    }

    fn render_bottom_dock(
        &mut self,
        ctx: &egui::Context,
        now_ms: u64,
        actions: &mut Vec<WorkerAction>,
    ) {
        let screen_w = ctx.screen_rect().width();
        let inner_h = theme::TIMELINE_HEIGHT + theme::TRANSPORT_HEIGHT + 16.0;
        let total_h = inner_h + theme::DOCK_OUTER_MARGIN * 2.0;
        egui::TopBottomPanel::bottom("mivio_bottom_dock")
            .exact_height(total_h)
            .frame(
                Frame::none()
                    .fill(theme::BG_CANVAS)
                    .inner_margin(Margin::symmetric(
                        theme::DOCK_OUTER_MARGIN,
                        theme::DOCK_OUTER_MARGIN,
                    )),
            )
            .show(ctx, |ui| {
                let avail_w = ui.available_width();
                let dock_w = if screen_w >= theme::WIDE_LAYOUT_THRESHOLD {
                    avail_w.min(theme::DOCK_MAX_WIDTH)
                } else {
                    avail_w
                };
                let side_pad = ((avail_w - dock_w) * 0.5).max(0.0);
                ui.horizontal(|ui| {
                    if side_pad > 0.0 {
                        ui.add_space(side_pad);
                    }
                    ui.allocate_ui_with_layout(
                        Vec2::new(dock_w, inner_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            Frame::none()
                                .fill(theme::BG_PANEL)
                                .rounding(Rounding::same(theme::RADIUS_DOCK))
                                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                .shadow(theme::floating_shadow())
                                .inner_margin(Margin::symmetric(14.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_width((dock_w - 28.0).max(120.0));
                                    self.render_timeline(ui, actions);
                                    ui.add_space(4.0);
                                    self.render_transport(ui, now_ms, actions);
                                });
                        },
                    );
                });
            });
    }

    fn render_timeline(&mut self, ui: &mut egui::Ui, actions: &mut Vec<WorkerAction>) {
        let desired = Vec2::new(ui.available_width(), theme::TIMELINE_HEIGHT - 8.0);
        let (rect, response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
        let painter = ui.painter_at(rect);

        let hovered_or_dragged = response.hovered() || response.dragged();
        let track_h = if hovered_or_dragged { 8.0 } else { 6.0 };
        let track_radius = track_h * 0.5;
        let track_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 8.0, rect.center().y - track_radius),
            Pos2::new(rect.right() - 8.0, rect.center().y + track_radius),
        );
        painter.rect_filled(track_rect, Rounding::same(track_radius), theme::BG_CONTROL);

        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };

        let total = session.total_frames();
        let denom = total.saturating_sub(1).max(1) as f32;
        let x_for = |idx: usize| -> f32 {
            let frac = (idx as f32 / denom).clamp(0.0, 1.0);
            track_rect.left() + track_rect.width() * frac
        };

        let cached = session.cache.cached_indices();
        let mut span_idx = 0usize;
        while span_idx < cached.len() {
            let start = cached[span_idx];
            let mut end = start;
            while span_idx + 1 < cached.len() && cached[span_idx + 1] == end + 1 {
                span_idx += 1;
                end = cached[span_idx];
            }
            let x0 = x_for(start);
            let x1 = x_for(end).max(x0 + 2.0).min(track_rect.right());
            let cached_rect = Rect::from_min_max(
                Pos2::new(x0, track_rect.top()),
                Pos2::new(x1, track_rect.bottom()),
            );
            painter.rect_filled(cached_rect, Rounding::same(track_radius), theme::BG_ACTIVE);
            span_idx += 1;
        }

        let playhead_x = x_for(session.displayed_frame);
        if playhead_x > track_rect.left() {
            let played_rect = Rect::from_min_max(
                track_rect.min,
                Pos2::new(
                    playhead_x.max(track_rect.left() + track_h),
                    track_rect.bottom(),
                ),
            );
            painter.rect_filled(
                played_rect,
                Rounding::same(track_radius),
                theme::ACCENT_PRIMARY,
            );
        }

        let buckets = (track_rect.width().round() as usize).clamp(1, 600);
        let mut bucket_keyframe = vec![false; buckets];
        let mut bucket_anomaly = vec![false; buckets];
        for entry in session.index.entries() {
            let b = if total <= 1 {
                0
            } else {
                ((entry.index * (buckets - 1)) / (total - 1)).min(buckets - 1)
            };
            if entry.is_keyframe {
                bucket_keyframe[b] = true;
            }
            if entry
                .anomalies
                .iter()
                .any(|a| matches!(a, AnomalyFlag::Drop | AnomalyFlag::Dup))
            {
                bucket_anomaly[b] = true;
            }
        }
        for b in 0..buckets {
            if !bucket_keyframe[b] && !bucket_anomaly[b] {
                continue;
            }
            let frac = if buckets <= 1 {
                0.0
            } else {
                b as f32 / (buckets - 1) as f32
            };
            let x = track_rect.left() + track_rect.width() * frac;
            if bucket_keyframe[b] {
                painter.line_segment(
                    [
                        Pos2::new(x, track_rect.bottom() + 3.0),
                        Pos2::new(x, track_rect.bottom() + 6.0),
                    ],
                    Stroke::new(1.0_f32, theme::BG_ACTIVE),
                );
            }
            if bucket_anomaly[b] {
                painter.circle_filled(
                    Pos2::new(x, track_rect.top() - 4.0),
                    2.0,
                    theme::STATUS_WARN,
                );
            }
        }

        if let Some(t0) = session.t0_frame {
            let t0_x = x_for(t0);
            painter.circle_filled(
                Pos2::new(t0_x, track_rect.bottom() + 5.0),
                3.0,
                theme::ACCENT_T0_MARKER,
            );
        }

        if response.dragged() {
            painter.line_segment(
                [
                    Pos2::new(playhead_x, rect.top() + 1.0),
                    Pos2::new(playhead_x, rect.bottom() - 1.0),
                ],
                Stroke::new(1.0_f32, theme::BORDER_FOCUS),
            );
        }

        let knob_radius = if hovered_or_dragged { 7.0 } else { 6.0 };
        let knob_center = Pos2::new(playhead_x, rect.center().y);
        painter.circle(
            knob_center,
            knob_radius,
            theme::TEXT_PRIMARY,
            Stroke::new(2.0_f32, theme::ACCENT_PRIMARY),
        );

        let scrub_pos = if response.clicked() || response.dragged() {
            response.interact_pointer_pos()
        } else {
            None
        };
        if let Some(pos) = scrub_pos {
            let frac = ((pos.x - track_rect.left()) / track_rect.width().max(1.0)).clamp(0.0, 1.0);
            let target = (frac * denom).round() as usize;
            if let Some(action) = self.state.jump_to(target) {
                actions.push(action);
            }
        }
    }

    fn render_transport(
        &mut self,
        ui: &mut egui::Ui,
        now_ms: u64,
        actions: &mut Vec<WorkerAction>,
    ) {
        let (is_playing, displayed, total, has_t0) = match &self.state.phase {
            AppPhase::Ready { session, .. } => (
                session.is_playing,
                session.displayed_frame,
                session.total_frames(),
                session.t0_frame.is_some(),
            ),
            _ => return,
        };

        let mut step_delta: Option<i64> = None;
        let mut jump_target: Option<usize> = None;
        let mut toggle_play = false;
        let mut set_t0 = false;
        let mut clear_t0 = false;
        let mut jump_t0 = false;
        let mut open_jump = false;

        let compact = ui.ctx().screen_rect().width() < theme::COMPACT_WIDTH_THRESHOLD;
        ui.horizontal_centered(|ui| {
            if !compact
                && ui
                    .add(ghost_button("|<"))
                    .on_hover_text("First frame (Home)")
                    .clicked()
            {
                jump_target = Some(0);
            }
            if !compact
                && ui
                    .add(ghost_button("-10"))
                    .on_hover_text("Shift+Left")
                    .clicked()
            {
                step_delta = Some(-10);
            }
            if ui
                .add(ghost_button("-1"))
                .on_hover_text("Left / ,")
                .clicked()
            {
                step_delta = Some(-1);
            }
            let play_label = if is_playing { "Pause" } else { "Play" };
            let play_btn = egui::Button::new(
                RichText::new(play_label)
                    .strong()
                    .color(theme::TEXT_ON_ACCENT),
            )
            .fill(theme::ACCENT_PRIMARY)
            .stroke(Stroke::NONE)
            .rounding(Rounding::same(theme::RADIUS_PILL));
            if ui.add(play_btn).on_hover_text("Space").clicked() {
                toggle_play = true;
            }
            if ui
                .add(ghost_button("+1"))
                .on_hover_text("Right / .")
                .clicked()
            {
                step_delta = Some(1);
            }
            if !compact
                && ui
                    .add(ghost_button("+10"))
                    .on_hover_text("Shift+Right")
                    .clicked()
            {
                step_delta = Some(10);
            }
            if !compact
                && ui
                    .add(ghost_button(">|"))
                    .on_hover_text("Last frame (End)")
                    .clicked()
            {
                jump_target = Some(total.saturating_sub(1));
            }

            ui.add_space(6.0);

            if ui
                .add(ghost_button("Set T0"))
                .on_hover_text("Mark reference (T)")
                .clicked()
            {
                set_t0 = true;
            }
            if !compact
                && ui
                    .add_enabled(has_t0, ghost_button("Jump T0"))
                    .on_hover_text("Jump to T0 (Ctrl+T)")
                    .clicked()
            {
                jump_t0 = true;
            }
            if !compact
                && ui
                    .add_enabled(has_t0, ghost_button("Clear T0"))
                    .on_hover_text("Shift+T")
                    .clicked()
            {
                clear_t0 = true;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let pos_text = format!("#{displayed} / {}", total.saturating_sub(1));
                if ui
                    .button(RichText::new(pos_text).monospace())
                    .on_hover_text("Jump to frame (G / Ctrl+G)")
                    .clicked()
                {
                    open_jump = true;
                }
            });
        });

        if let Some(d) = step_delta {
            if let Some(action) = self.state.step(d) {
                actions.push(action);
            }
        }
        if let Some(idx) = jump_target {
            if let Some(action) = self.state.jump_to(idx) {
                actions.push(action);
            }
        }
        if toggle_play {
            if let Some(action) = self.state.toggle_play(now_ms) {
                actions.push(action);
            }
        }
        if set_t0 {
            self.state.set_t0();
        }
        if clear_t0 {
            self.state.clear_t0();
        }
        if jump_t0 {
            if let Some(action) = self.state.jump_t0() {
                actions.push(action);
            }
        }
        if open_jump {
            self.open_jump_modal();
        }
    }

    fn render_detail_overlay(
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

    fn render_detail_contents(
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
                RichText::new("Frame & Timing")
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
                if ui.button("Copy TSV").on_hover_text("Ctrl+C").clicked() {
                    do_copy_tsv = true;
                }
                if ui.button("Copy CSV").clicked() {
                    do_copy_csv = true;
                }
                if ui.button("TSV Header").clicked() {
                    do_copy_header_tsv = true;
                }
                if ui.button("CSV Header").clicked() {
                    do_copy_header_csv = true;
                }
            });

            ui.add_space(14.0);
            ui.label(
                RichText::new("Stream")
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

            ui.add_space(14.0);
            ui.label(
                RichText::new("Frame Cache")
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
                RichText::new("Export")
                    .small()
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Save PNG").on_hover_text("Ctrl+S").clicked() {
                    do_save_png = true;
                }
                if ui
                    .button("Copy Image")
                    .on_hover_text("Ctrl+Shift+C")
                    .clicked()
                {
                    do_copy_img = true;
                }
                if ui.button("Open File").on_hover_text("Ctrl+O").clicked() {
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
            self.export_current_png(dialog);
        }
        if do_open {
            self.trigger_open_dialog(dialog, actions);
        }
    }

    fn render_jump_modal(&mut self, ctx: &egui::Context, actions: &mut Vec<WorkerAction>) {
        let max_idx = match &self.state.phase {
            AppPhase::Ready { session, .. } => session.total_frames().saturating_sub(1),
            _ => {
                self.jump_modal_open = false;
                return;
            }
        };

        let mut submit = false;
        let mut close = false;
        egui::Window::new("Jump to Frame")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!("Enter 0-based frame index (0 .. {max_idx})"))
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
                        RichText::new("Jump").strong().color(theme::TEXT_ON_ACCENT),
                    )
                    .fill(theme::ACCENT_PRIMARY)
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(theme::RADIUS_CONTROL));
                    if ui.add(jump_btn).clicked() {
                        submit = true;
                    }
                    if ui.add(ghost_button("Cancel")).clicked() {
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
                self.state.status_notice = Some("Enter a valid 0-based frame index".to_string());
            }
        } else if close {
            self.jump_modal_open = false;
        }
    }
}

fn ghost_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(theme::TEXT_PRIMARY))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(theme::RADIUS_CONTROL))
}

fn ghost_button_rich(text: RichText) -> egui::Button<'static> {
    egui::Button::new(text)
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(theme::RADIUS_CONTROL))
}

fn toggle_button(label: &str, active: bool) -> egui::Button<'_> {
    let (fill, text_color) = if active {
        (theme::ACCENT_TINT, theme::ACCENT_PRIMARY)
    } else {
        (Color32::TRANSPARENT, theme::TEXT_SECONDARY)
    };
    egui::Button::new(RichText::new(label).color(text_color))
        .fill(fill)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(theme::RADIUS_CONTROL))
}

fn render_meta_pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    Frame::none()
        .fill(theme::BG_CONTROL)
        .rounding(Rounding::same(theme::RADIUS_CONTROL))
        .inner_margin(Margin::symmetric(8.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().color(color));
        });
}

fn frame_to_color_image(frame: &DecodedFrame) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([frame.width as usize, frame.height as usize], &frame.rgba)
}

fn paint_compact_notice(painter: &Painter, safe_rect: Rect, notice: &str) {
    let font = FontId::proportional(11.5);
    let galley = painter.layout_no_wrap(notice.to_string(), font, theme::ACCENT_PRIMARY);
    let pad = Vec2::new(10.0, 5.0);
    let size = Vec2::new(
        (galley.size().x + pad.x * 2.0).min(safe_rect.width().max(40.0)),
        galley.size().y + pad.y * 2.0,
    );
    let rect = Rect::from_min_size(
        Pos2::new(safe_rect.left() + 8.0, safe_rect.bottom() - size.y - 8.0),
        size,
    );
    let rounding = Rounding::same(theme::RADIUS_CONTROL);
    painter.rect_filled(rect, rounding, theme::HUD_BACKING);
    painter.galley(rect.min + pad, galley, theme::ACCENT_PRIMARY);
}

pub fn compute_fit_scale(
    avail: Vec2,
    width: u32,
    height: u32,
    dar: (u64, u64),
    pixels_per_point: f32,
) -> f32 {
    let fit_size =
        compute_video_draw_size(avail, width, height, dar, ZoomMode::Fit, pixels_per_point);
    let h = height.max(1) as f32;
    let ppp = pixels_per_point.max(0.5);
    ((fit_size.y * ppp) / h).clamp(ZOOM_MIN, ZOOM_MAX)
}

pub fn clamp_pan_offset(pan: Vec2, draw_size: Vec2, safe_size: Vec2) -> Vec2 {
    let max_x = (draw_size.x * 0.5).max(0.0);
    let max_y = (draw_size.y * 0.5).max(0.0);
    let limit_x = (max_x + safe_size.x * 0.25).max(0.0);
    let limit_y = (max_y + safe_size.y * 0.25).max(0.0);
    Vec2::new(
        pan.x.clamp(-limit_x, limit_x),
        pan.y.clamp(-limit_y, limit_y),
    )
}

pub fn compute_video_draw_size(
    avail: Vec2,
    width: u32,
    height: u32,
    dar: (u64, u64),
    zoom_mode: ZoomMode,
    pixels_per_point: f32,
) -> Vec2 {
    let w = width.max(1) as f32;
    let h = height.max(1) as f32;
    let dar_ratio = if dar.0 > 0 && dar.1 > 0 {
        (dar.0 as f32) / (dar.1 as f32)
    } else {
        w / h
    };
    match zoom_mode {
        ZoomMode::Fit => {
            let avail_w = avail.x.max(1.0);
            let avail_h = avail.y.max(1.0);
            if avail_w / avail_h > dar_ratio {
                Vec2::new(avail_h * dar_ratio, avail_h)
            } else {
                Vec2::new(avail_w, avail_w / dar_ratio)
            }
        }
        ZoomMode::Scale(s) => {
            let ppp = pixels_per_point.max(0.5);
            let draw_h = h * s / ppp;
            Vec2::new(draw_h * dar_ratio, draw_h)
        }
    }
}
