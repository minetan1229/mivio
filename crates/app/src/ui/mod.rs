mod boot;
mod components;
mod export_modal;
mod i18n;
mod input;
mod inspector;
mod status_bar;
mod timeline;
mod titlebar;
mod tracking_panel;
mod viewport;
mod viewport_primitives;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use egui::{
    Align, Color32, ColorImage, Frame, Layout, Margin, RichText, Rounding, Sense, Stroke,
    TextureFilter, TextureHandle, TextureOptions, Vec2,
};
use mivio_core::cache::DecodedFrame;
use mivio_core::format::{
    format_header_csv, format_header_tsv, format_measurement_csv, format_measurement_table_csv,
    format_measurement_table_tsv, format_measurement_tsv,
};
use mivio_core::index::StreamRateKind;
use mivio_core::ports::{ClipboardPort, DecodeError, FileDialogPort};
use mivio_core::sidecar_json::{
    compute_video_relative_path, format_tracking_sidecar_json, unix_secs_to_iso8601_utc,
    ProducerInfo, SidecarExportPayload, VideoSidecarInfo, PRODUCER_NAME,
};
use mivio_core::snap::{suggest_next_center, DEFAULT_SNAP_ROI_RADIUS_PX};
use mivio_core::state::{
    AppPhase, AppState, BgEvent, ExportBundleRequest, ExportValidationReport, VideoSha256Status,
    WorkerAction,
};
use mivio_core::update::{UpdateCheckStatus, UpdateReleaseInfo};

use crate::adapters::PersistedPrefs;
use crate::theme;

pub use viewport::{
    clamp_pan_offset, compute_fit_scale, compute_video_draw_size, pixel_to_screen, screen_to_pixel,
};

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
        self.label_localized(false)
    }

    pub fn label_localized(self, ja: bool) -> String {
        match self {
            Self::Fit => {
                if ja {
                    "全体".to_string()
                } else {
                    "Fit".to_string()
                }
            }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolMode {
    #[default]
    Inspect,
    Calibrate,
    FloorLine,
    TrackCenter,
    TrackNoseTail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RightPanelTab {
    #[default]
    Tracking,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    SessionId,
    SlateAlias,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DragTarget {
    CalP1,
    CalP2,
    FloorP1,
    FloorP2,
    TrackCenter,
    TrackNose,
    TrackTail,
}

struct TimelineBucketCache {
    generation_id: u64,
    buckets: usize,
    keyframes: Vec<bool>,
    anomalies: Vec<bool>,
}

struct CachedSpanCache {
    generation_id: u64,
    revision: u64,
    spans: Vec<(usize, usize)>,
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
    timeline_buckets: Option<TimelineBucketCache>,
    cached_spans: Option<CachedSpanCache>,
    theme_applied: bool,
    ime_allowed: Option<bool>,
    last_notice_text: Option<String>,
    notice_expires_ms: Option<u64>,
    pub tool_mode: ToolMode,
    pub right_tab: RightPanelTab,
    pub calibration_length_input: String,
    calibration_input_focused: bool,
    identifier_input_focused: bool,
    ime_composing: bool,
    pub session_id_input: String,
    pub slate_alias_input: String,
    pub export_modal_report: Option<ExportValidationReport>,
    pub pending_focus: Option<FocusTarget>,
    pub auto_snap_assist: bool,
    pub utc_secs_override: Option<u64>,
    drag_target: Option<DragTarget>,
    last_snap_frame_key: Option<(u64, usize)>,
    last_confirmed_frame_for_snap: Option<Arc<DecodedFrame>>,
    pub available_update: Option<UpdateReleaseInfo>,
    pub update_modal_open: bool,
    pub update_downloading: bool,
    pub update_error: Option<String>,
    pub debug_mode: bool,
    pub debug_modal_open: bool,
    pub update_check_in_progress: bool,
    pub last_update_check: Option<UpdateCheckStatus>,
}

impl MivioUi {
    pub(super) fn tr<'a>(&self, en: &'a str, ja: &'a str) -> &'a str {
        if self.prefs.language.is_ja() {
            ja
        } else {
            en
        }
    }

    pub(super) fn tk(&self, key: i18n::TextKey) -> &'static str {
        key.text(self.prefs.language.is_ja())
    }

    pub fn enter_tracking_workspace(&mut self) {
        self.state.detail_panel_open = true;
        self.right_tab = RightPanelTab::Tracking;
        if let AppPhase::Ready { session, .. } = &self.state.phase {
            if self.tool_mode == ToolMode::Inspect {
                let calibrated = session
                    .tracking
                    .scale_px_per_m(session.metadata.sar_num, session.metadata.sar_den)
                    .is_some();
                if !calibrated {
                    self.tool_mode = ToolMode::Calibrate;
                } else if session.tracking.confirmed_samples().len() < 4 {
                    self.tool_mode = ToolMode::TrackCenter;
                }
            }
        }
    }

    pub fn new(started_ms: u64, cli_path: Option<PathBuf>, prefs: PersistedPrefs) -> Self {
        Self::new_with_cache_budget(
            started_ms,
            cli_path,
            prefs,
            mivio_core::cache::DEFAULT_CACHE_BUDGET_BYTES,
        )
    }

    pub fn new_with_cache_budget(
        started_ms: u64,
        cli_path: Option<PathBuf>,
        prefs: PersistedPrefs,
        cache_budget_bytes: usize,
    ) -> Self {
        let mut state = AppState::with_cache_budget(started_ms, cli_path, cache_budget_bytes);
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
            timeline_buckets: None,
            cached_spans: None,
            theme_applied: false,
            ime_allowed: None,
            last_notice_text: None,
            notice_expires_ms: None,
            tool_mode: ToolMode::Inspect,
            right_tab: RightPanelTab::Tracking,
            calibration_length_input: "1.00".to_string(),
            calibration_input_focused: false,
            identifier_input_focused: false,
            ime_composing: false,
            session_id_input: String::new(),
            slate_alias_input: String::new(),
            export_modal_report: None,
            pending_focus: None,
            auto_snap_assist: true,
            utc_secs_override: None,
            drag_target: None,
            last_snap_frame_key: None,
            last_confirmed_frame_for_snap: None,
            available_update: None,
            update_modal_open: false,
            update_downloading: false,
            update_error: None,
            debug_mode: false,
            debug_modal_open: false,
            update_check_in_progress: false,
            last_update_check: None,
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
            match evt {
                BgEvent::FontsLoaded(font) => {
                    if let Some((name, bytes)) = font {
                        theme::install_font_bytes(ctx, name, bytes);
                    }
                    continue;
                }
                BgEvent::UpdateAvailable(info) => {
                    self.available_update = Some(info);
                    continue;
                }
                BgEvent::UpdateCheckFinished(status) => {
                    self.update_check_in_progress = false;
                    if let Some(info) = status.available.clone() {
                        self.available_update = Some(info);
                    }
                    self.last_update_check = Some(status);
                    continue;
                }
                BgEvent::UpdateLaunched(path) => {
                    self.update_downloading = false;
                    self.update_modal_open = false;
                    self.update_error = None;
                    if cfg!(target_os = "windows") {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    } else {
                        self.state.status_notice =
                            Some(format!("Verified installer saved: {}", path.display()));
                    }
                    continue;
                }
                BgEvent::UpdateFailed(err) => {
                    self.update_downloading = false;
                    self.update_error = Some(err);
                    continue;
                }
                evt => {
                    match &evt {
                        BgEvent::LoadComplete {
                            generation_id,
                            metadata,
                            ..
                        } if *generation_id == self.state.active_generation_id => {
                            self.prefs.record_opened_file(&metadata.path);
                            self.zoom_mode = ZoomMode::Fit;
                            self.pan_offset = Vec2::ZERO;
                            self.timeline_buckets = None;
                            self.cached_spans = None;
                            self.tool_mode = ToolMode::Inspect;
                            self.calibration_length_input = "1.00".to_string();
                            self.calibration_input_focused = false;
                            self.identifier_input_focused = false;
                            self.session_id_input.clear();
                            self.slate_alias_input.clear();
                            self.export_modal_report = None;
                            self.pending_focus = None;
                            self.drag_target = None;
                            self.last_snap_frame_key = None;
                            self.last_confirmed_frame_for_snap = None;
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
            }
        }
        actions.extend(self.state.tick(now_ms));

        if !self.state.detail_panel_open {
            self.identifier_input_focused = false;
        }
        self.handle_dropped_files(ctx, &mut actions);
        self.handle_keyboard(ctx, now_ms, clipboard, dialog, &mut actions);
        self.sync_frame_texture(ctx);
        self.maybe_propose_snap_candidate();

        titlebar::handle_window_resize_and_border(ctx);

        let transition_alpha = self.state.transition_alpha(now_ms);
        match &self.state.phase {
            AppPhase::Booting { .. } => {
                titlebar::render_boot_titlebar(ctx, self.prefs.language.is_ja());
                self.render_boot_screen(ctx, 1.0, now_ms);
            }
            AppPhase::Transitioning { next, .. } => {
                titlebar::render_boot_titlebar(ctx, self.prefs.language.is_ja());
                self.render_phase_preview(ctx, next);
                if let Some(alpha) = transition_alpha {
                    self.render_boot_overlay(ctx, alpha, now_ms);
                }
            }
            _ => {
                self.render_workspace(ctx, now_ms, clipboard, dialog, &mut actions);
            }
        }

        if self.jump_modal_open {
            self.render_jump_modal(ctx, &mut actions);
        }
        if self.update_modal_open {
            self.render_update_modal(ctx, &mut actions);
        }
        if self.debug_modal_open {
            self.render_debug_modal(ctx, &mut actions, clipboard);
        }
        self.render_export_and_guard_modals(ctx, dialog, &mut actions);

        if self.state.status_notice != self.last_notice_text {
            self.last_notice_text = self.state.status_notice.clone();
            self.notice_expires_ms = if self.state.notice_expires_ms.is_some() {
                self.state.notice_expires_ms
            } else {
                self.state
                    .status_notice
                    .as_ref()
                    .map(|_| now_ms.saturating_add(4_000))
            };
        }
        if let Some(exp) = self.notice_expires_ms {
            if now_ms >= exp {
                self.state.clear_notice();
                self.last_notice_text = None;
                self.notice_expires_ms = None;
            }
        }

        let want_ime =
            self.jump_modal_open || self.calibration_input_focused || self.identifier_input_focused;
        if self.ime_allowed != Some(want_ime) {
            ctx.send_viewport_cmd(egui::ViewportCommand::IMEAllowed(want_ime));
            self.ime_allowed = Some(want_ime);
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

    fn export_current_png(
        &mut self,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };
        let Some(frame) = session.current_frame.as_ref().map(Arc::clone) else {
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
            let display_name = out_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("frame.png")
                .to_string();
            actions.push(WorkerAction::SavePng {
                path: out_path,
                frame,
            });
            self.state.status_notice = Some(format!("Saving {display_name}..."));
        }
    }

    pub fn start_export_bundle(
        &mut self,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let sid_nfc = crate::adapters::normalize_nfc(&self.session_id_input);
        let alias_nfc = crate::adapters::normalize_nfc(&self.slate_alias_input);
        let report = match &self.state.phase {
            AppPhase::Ready { session, .. } => session.validate_for_export(&sid_nfc, &alias_nfc),
            _ => return,
        };
        if !report.is_clean() {
            self.export_modal_report = Some(report);
        } else {
            self.execute_export_bundle_dialog(dialog, actions);
        }
    }

    pub(super) fn execute_export_bundle_dialog(
        &mut self,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };
        let stem = session
            .metadata
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("clip");
        let default_stem = format!("{stem}_measurement");
        let initial_dir = self
            .prefs
            .last_folder
            .as_deref()
            .or_else(|| session.metadata.path.parent());
        let Some((table_path, table_format)) =
            dialog.pick_export_bundle_path(initial_dir, &default_stem)
        else {
            return;
        };
        let json_path = table_path.with_extension("json");
        let utc_secs = self
            .utc_secs_override
            .unwrap_or_else(crate::adapters::current_utc_secs);
        let exported_at_utc = unix_secs_to_iso8601_utc(utc_secs);
        let video_relative_path = compute_video_relative_path(&session.metadata.path, &json_path);
        let scale_px_per_m = session
            .tracking
            .scale_px_per_m(session.metadata.sar_num, session.metadata.sar_den);
        let confirmed = session.tracking.confirmed_samples();
        let kinematics = tracking_panel::session_kinematics(session);
        let t0 = mivio_core::tracking::resolve_t0(&session.index, session.t0_frame, &confirmed);
        let tb = session.index.time_base();
        let nominal_fps = session
            .metadata
            .avg_frame_rate
            .or(session.metadata.r_frame_rate)
            .map(|r| r.num() as f64 / r.den() as f64)
            .unwrap_or(0.0);

        let frame_indices: Vec<usize> = if confirmed.is_empty() {
            vec![session.displayed_frame]
        } else {
            confirmed.iter().map(|p| p.frame_index).collect()
        };
        let table_content = match table_format {
            mivio_core::ports::TableFormat::Tsv => format_measurement_table_tsv(
                &session.metadata.file_name,
                &session.index,
                &frame_indices,
                session.t0_frame,
            ),
            mivio_core::ports::TableFormat::Csv => format_measurement_table_csv(
                &session.metadata.file_name,
                &session.index,
                &frame_indices,
                session.t0_frame,
            ),
        };
        let cached_video_sha256 = match &session.video_sha256 {
            VideoSha256Status::Ready(h) => Some(h.clone()),
            _ => None,
        };
        let nfc_sid = crate::adapters::normalize_nfc(&self.session_id_input);
        let nfc_alias = crate::adapters::normalize_nfc(&self.slate_alias_input);
        let session_id = mivio_core::identifier::validate_identifier(&nfc_sid)
            .ok()
            .flatten();
        let slate_alias = mivio_core::identifier::validate_identifier(&nfc_alias)
            .ok()
            .flatten();

        let req = ExportBundleRequest {
            table_path: table_path.clone(),
            json_path,
            video_path: session.metadata.path.clone(),
            table_format,
            table_content,
            exported_at_utc,
            producer_version: env!("CARGO_PKG_VERSION").to_string(),
            video_relative_path,
            width_px: session.metadata.width,
            height_px: session.metadata.height,
            rotation_deg: session.metadata.rotation_degrees,
            time_base_num: tb.num() as i64,
            time_base_den: tb.den() as i64,
            first_pts_ticks: session.index.first_pts(),
            nominal_fps,
            cached_video_sha256,
            sar_num: session.metadata.sar_num,
            sar_den: session.metadata.sar_den,
            sar_status: session.metadata.sar_status,
            rotation_applied_to_points: true,
            session_id,
            slate_alias,
            t0,
            cfr_report: session.cfr_report.clone(),
            calibration: session.tracking.calibration_spec(),
            scale_px_per_m,
            floor_line: session.tracking.floor_line(),
            tracking_points: confirmed.into_iter().cloned().collect(),
            kinematics,
        };
        actions.push(WorkerAction::ExportBundle(Box::new(req)));
        let display_name = table_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("bundle")
            .to_string();
        self.state.status_notice = Some(format!("Exporting {display_name} + JSON..."));
        self.state.notice_expires_ms = None;
    }

    pub fn export_tracking_json(
        &mut self,
        dialog: &mut dyn FileDialogPort,
        actions: &mut Vec<WorkerAction>,
    ) {
        let AppPhase::Ready { session, .. } = &self.state.phase else {
            return;
        };
        let stem = Path::new(&session.metadata.file_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("tracking");
        let default_name = format!("{stem}_tracking.json");
        let initial_dir = self
            .prefs
            .last_folder
            .as_deref()
            .or_else(|| session.metadata.path.parent());
        let Some(out_path) = dialog.pick_save_json_path(initial_dir, &default_name) else {
            return;
        };

        let utc_secs = self
            .utc_secs_override
            .unwrap_or_else(crate::adapters::current_utc_secs);
        let exported_at = unix_secs_to_iso8601_utc(utc_secs);
        let video_rel = compute_video_relative_path(&session.metadata.path, &out_path);
        let scale = session
            .tracking
            .scale_px_per_m(session.metadata.sar_num, session.metadata.sar_den);
        let confirmed = session.tracking.confirmed_samples();
        let kin = tracking_panel::session_kinematics(session);
        let tb = session.index.time_base();
        let nominal_fps = session
            .metadata
            .avg_frame_rate
            .or(session.metadata.r_frame_rate)
            .map(|r| r.num() as f64 / r.den() as f64)
            .unwrap_or(0.0);
        let t0 = mivio_core::tracking::resolve_t0(&session.index, session.t0_frame, &confirmed);
        let video_sha256 = match &session.video_sha256 {
            VideoSha256Status::Ready(h) => h.clone(),
            _ => {
                let never_cancel = std::sync::atomic::AtomicBool::new(false);
                crate::adapters::compute_file_sha256(&session.metadata.path, &never_cancel)
                    .unwrap_or_else(|_| "0".repeat(64))
            }
        };
        let nfc_sid = crate::adapters::normalize_nfc(&self.session_id_input);
        let nfc_alias = crate::adapters::normalize_nfc(&self.slate_alias_input);
        let session_id = mivio_core::identifier::validate_identifier(&nfc_sid)
            .ok()
            .flatten();
        let slate_alias = mivio_core::identifier::validate_identifier(&nfc_alias)
            .ok()
            .flatten();
        let payload = SidecarExportPayload {
            exported_at_utc: &exported_at,
            producer: ProducerInfo {
                name: PRODUCER_NAME,
                version: env!("CARGO_PKG_VERSION"),
            },
            video: VideoSidecarInfo {
                relative_path: &video_rel,
                width_px: session.metadata.width,
                height_px: session.metadata.height,
                rotation_deg: session.metadata.rotation_degrees,
                time_base_num: tb.num() as i64,
                time_base_den: tb.den() as i64,
                first_pts_ticks: session.index.first_pts(),
                nominal_fps,
                sha256: &video_sha256,
            },
            sar_num: session.metadata.sar_num,
            sar_den: session.metadata.sar_den,
            sar_status: session.metadata.sar_status,
            rotation_applied_to_points: true,
            session_id: session_id.as_deref(),
            slate_alias: slate_alias.as_deref(),
            t0,
            cfr_report: &session.cfr_report,
            calibration: session.tracking.calibration_spec(),
            scale_px_per_m: scale,
            floor_line: session.tracking.floor_line(),
            tracking_points: &confirmed,
            kinematics: kin.as_ref(),
            source_table: None,
        };
        let content = match format_tracking_sidecar_json(&payload) {
            Ok(json) => json,
            Err(e) => {
                self.state.status_notice = Some(format!("Export failed: {e}"));
                return;
            }
        };
        let display_name = out_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("tracking.json")
            .to_string();
        actions.push(WorkerAction::SaveTrackingJson {
            path: out_path,
            content,
        });
        self.state.status_notice = Some(format!("Saving {display_name}..."));
    }

    fn maybe_propose_snap_candidate(&mut self) {
        if self.tool_mode != ToolMode::TrackCenter || !self.auto_snap_assist {
            return;
        }
        let AppPhase::Ready {
            generation_id,
            session,
        } = &mut self.state.phase
        else {
            return;
        };
        let frame_idx = session.displayed_frame;
        let key = (*generation_id, frame_idx);
        if self.last_snap_frame_key == Some(key) {
            return;
        }
        if let Some(existing) = session.tracking.sample(frame_idx) {
            if existing.confirmed || existing.candidate_px.is_some() {
                self.last_snap_frame_key = Some(key);
                return;
            }
        }
        let Some(predicted) = session.tracking.predict_next_center(frame_idx) else {
            return;
        };
        let Some(curr_frame) = session.current_frame.clone() else {
            return;
        };
        let Some(entry) = session.index.entry(frame_idx) else {
            return;
        };
        let pts_ticks = entry.pts;
        let tb = session.index.time_base();
        let pts_sec = ((i128::from(pts_ticks) - i128::from(session.index.first_pts())) as f64)
            * (tb.num() as f64)
            / (tb.den() as f64);

        let prev_frame = frame_idx
            .checked_sub(1)
            .and_then(|prev_idx| session.cache.get(prev_idx))
            .or_else(|| self.last_confirmed_frame_for_snap.clone());

        let candidate = match prev_frame {
            Some(ref prev) if prev.index != curr_frame.index => {
                suggest_next_center(prev, &curr_frame, predicted, DEFAULT_SNAP_ROI_RADIUS_PX)
                    .unwrap_or(predicted)
            }
            _ => predicted,
        };
        session
            .tracking
            .set_candidate(frame_idx, pts_ticks, pts_sec, candidate);
        self.last_snap_frame_key = Some(key);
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
            self.render_status_bar(ctx, dialog, actions);
            self.render_bottom_dock(ctx, now_ms, actions);
            let screen_w = ctx.screen_rect().width();
            if self.state.detail_panel_open {
                if screen_w < theme::OVERLAY_PANEL_THRESHOLD {
                    self.render_detail_overlay(ctx, now_ms, clipboard, dialog, actions);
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
                                    self.render_detail_contents(
                                        ui, now_ms, clipboard, dialog, actions,
                                    );
                                });
                        });
                }
            }
        }

        egui::CentralPanel::default()
            .frame(Frame::none().fill(theme::BG_CANVAS))
            .show(ctx, |ui| match &self.state.phase {
                AppPhase::Idle => self.render_idle_dropzone(ui, dialog, actions),
                AppPhase::LoadingVideo { .. } => self.render_loading_state(ui, now_ms),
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
        let is_fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let is_ja = self.prefs.language.is_ja();
        let is_ready = matches!(self.state.phase, AppPhase::Ready { .. });
        let in_tracking_mode = self.tool_mode != ToolMode::Inspect
            || (self.state.detail_panel_open && self.right_tab == RightPanelTab::Tracking);

        let mut switch_to_playback = false;
        let mut switch_to_tracking = false;

        egui::TopBottomPanel::top("mivio_top_bar")
            .exact_height(theme::TOP_BAR_HEIGHT)
            .frame(
                Frame::none()
                    .fill(theme::BG_CANVAS)
                    .inner_margin(Margin::symmetric(12.0, 0.0)),
            )
            .show(ctx, |ui| {
                let screen_rect = ctx.screen_rect();
                let divider_y = ui.max_rect().bottom() - 0.5;
                ui.painter().line_segment(
                    [
                        egui::Pos2::new(screen_rect.left(), divider_y),
                        egui::Pos2::new(screen_rect.right(), divider_y),
                    ],
                    Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                );
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.horizontal_centered(|ui| {
                    titlebar::paint_titlebar_brand(ui);
                    ui.add_space(4.0);

                    if components::studio_button(
                        ui,
                        self.tr("Open", "開く"),
                        components::ButtonKind::Ghost,
                        Vec2::new(0.0, theme::TOP_BAR_CONTROL_HEIGHT),
                    )
                    .on_hover_text("Ctrl+O")
                    .clicked()
                    {
                        self.trigger_open_dialog(dialog, actions);
                    }

                    if let AppPhase::Ready { session, .. } = &self.state.phase {
                        ui.add_space(2.0);
                        let name_max_w = if compact { 120.0 } else { 190.0 };
                        let font_id = components::resolve_font(ctx, theme::ui_bold_font_id(13.0));
                        let name_w = (ui.fonts(|f| {
                            f.layout_no_wrap(
                                session.metadata.file_name.clone(),
                                font_id.clone(),
                                theme::TEXT_PRIMARY,
                            )
                            .size()
                            .x
                        }) + 6.0)
                            .min(name_max_w)
                            .max(40.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(name_w, ui.available_height()),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&session.metadata.file_name)
                                            .font(font_id)
                                            .color(theme::TEXT_PRIMARY),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&session.metadata.file_name);
                            },
                        );

                        if !compact {
                            if session.index.rate_kind() == StreamRateKind::Vfr
                                || !session.cfr_report.cfr_valid
                            {
                                components::status_pill(
                                    ui,
                                    if session.index.rate_kind() == StreamRateKind::Vfr {
                                        "VFR"
                                    } else {
                                        "CFR >1ms"
                                    },
                                    theme::STATUS_WARN,
                                    theme::STATUS_WARN_TINT,
                                    theme::BORDER_SUBTLE,
                                    theme::TOP_BAR_PILL_HEIGHT,
                                );
                            } else if session.metadata.is_hdr {
                                components::status_pill(
                                    ui,
                                    "HDR",
                                    theme::STATUS_WARN,
                                    theme::STATUS_WARN_TINT,
                                    theme::BORDER_SUBTLE,
                                    theme::TOP_BAR_PILL_HEIGHT,
                                );
                            }
                        }
                    }

                    if is_ready {
                        ui.add_space(6.0);
                        let badge_n = if !self.state.detail_panel_open {
                            if let AppPhase::Ready { session, .. } = &self.state.phase {
                                status_bar::warning_badge_count(
                                    session,
                                    &self.session_id_input,
                                    &self.slate_alias_input,
                                )
                            } else {
                                0
                            }
                        } else {
                            0
                        };
                        let track_label = if badge_n > 0 {
                            format!("{} ({badge_n})", self.tr("2D Track", "2D 追尾"))
                        } else {
                            self.tr("2D Track", "2D 追尾").to_string()
                        };
                        let mode_labels = [self.tr("Playback", "再生"), track_label.as_str()];
                        let active_mode = if in_tracking_mode { 1 } else { 0 };
                        if let Some(clicked) = components::segmented_tabs(
                            ui,
                            &mode_labels,
                            active_mode,
                            None,
                            theme::TOP_BAR_CONTROL_HEIGHT,
                        ) {
                            if clicked == 0 {
                                switch_to_playback = true;
                            } else {
                                switch_to_tracking = true;
                            }
                        }
                    }

                    if let Some(notice) = &self.state.status_notice {
                        if !compact {
                            ui.allocate_ui_with_layout(
                                Vec2::new(160.0, ui.available_height()),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(notice)
                                                .small()
                                                .color(theme::TEXT_SECONDARY),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !is_fullscreen {
                            titlebar::render_window_controls(ui, ctx, is_ja);
                            ui.add_space(4.0);
                        }

                        if components::studio_button(
                            ui,
                            self.prefs.language.button_label(),
                            components::ButtonKind::Ghost,
                            Vec2::new(56.0, theme::TOP_BAR_CONTROL_HEIGHT),
                        )
                        .on_hover_text(
                            self.tr("Switch language (EN / 日本語)", "言語切替 (EN / 日本語)"),
                        )
                        .clicked()
                        {
                            self.prefs.language = self.prefs.language.toggle();
                        }

                        if self.debug_mode {
                            let dbg_kind = if self.debug_modal_open {
                                components::ButtonKind::ActiveToggle
                            } else {
                                components::ButtonKind::Secondary
                            };
                            if components::studio_button(
                                ui,
                                "Debug",
                                dbg_kind,
                                Vec2::new(0.0, theme::TOP_BAR_CONTROL_HEIGHT),
                            )
                            .on_hover_text(self.tr(
                                "Open Debug & Update Diagnostics",
                                "デバッグ・更新診断パネルを開く",
                            ))
                            .clicked()
                            {
                                self.debug_modal_open = !self.debug_modal_open;
                            }
                        }

                        if let Some(info) = &self.available_update {
                            let label = if self.update_downloading {
                                self.tr("Updating...", "更新中...").to_string()
                            } else if is_ja {
                                format!("更新 v{}", info.version)
                            } else {
                                format!("Update v{}", info.version)
                            };
                            if components::studio_button(
                                ui,
                                &label,
                                components::ButtonKind::Primary,
                                Vec2::new(0.0, theme::TOP_BAR_CONTROL_HEIGHT),
                            )
                            .on_hover_text(self.tr(
                                "Review and install new version",
                                "新しいバージョンを確認・更新",
                            ))
                            .clicked()
                            {
                                self.update_error = None;
                                self.update_modal_open = true;
                            }
                        }

                        let info_active =
                            self.state.detail_panel_open && self.right_tab == RightPanelTab::Info;
                        if components::studio_button(
                            ui,
                            self.tr("Info", "動画情報"),
                            if info_active {
                                components::ButtonKind::ActiveToggle
                            } else {
                                components::ButtonKind::Ghost
                            },
                            Vec2::new(0.0, theme::TOP_BAR_CONTROL_HEIGHT),
                        )
                        .on_hover_text(self.tr(
                            "Toggle Video Info (D / Tab)",
                            "動画情報パネル切替 (D / Tab)",
                        ))
                        .clicked()
                        {
                            if info_active {
                                self.state.detail_panel_open = false;
                            } else {
                                self.state.detail_panel_open = true;
                                self.right_tab = RightPanelTab::Info;
                            }
                        }

                        if components::studio_button(
                            ui,
                            "HUD",
                            if self.state.hud_visible {
                                components::ButtonKind::ActiveToggle
                            } else {
                                components::ButtonKind::Ghost
                            },
                            Vec2::new(0.0, theme::TOP_BAR_CONTROL_HEIGHT),
                        )
                        .on_hover_text(self.tr("Toggle Pill HUD (H)", "HUD 表示切替 (H)"))
                        .clicked()
                        {
                            self.state.hud_visible = !self.state.hud_visible;
                            self.prefs.hud_visible = self.state.hud_visible;
                        }

                        if is_ready
                            && components::studio_button(
                                ui,
                                &self.zoom_mode.label_localized(is_ja),
                                components::ButtonKind::Ghost,
                                Vec2::new(54.0, theme::TOP_BAR_CONTROL_HEIGHT),
                            )
                            .on_hover_text(self.tr(
                                "Click to toggle Fit / 100% (F / 1)",
                                "クリックで 全体 / 100% 切替 (F / 1)",
                            ))
                            .clicked()
                        {
                            self.zoom_mode = match self.zoom_mode {
                                ZoomMode::Fit => ZoomMode::Scale(1.0),
                                ZoomMode::Scale(_) => ZoomMode::Fit,
                            };
                            self.pan_offset = Vec2::ZERO;
                        }

                        let rem = ui.available_size();
                        if rem.x > 8.0 {
                            let (_, drag_resp) = ui.allocate_exact_size(
                                Vec2::new(rem.x, ui.available_height()),
                                Sense::click_and_drag(),
                            );
                            titlebar::handle_drag_response(ctx, &drag_resp);
                        }
                    });
                });
            });

        if switch_to_tracking {
            self.enter_tracking_workspace();
        } else if switch_to_playback {
            self.tool_mode = ToolMode::Inspect;
            if self.right_tab == RightPanelTab::Tracking {
                self.state.detail_panel_open = false;
            }
        }
    }
    fn render_debug_modal(
        &mut self,
        ctx: &egui::Context,
        actions: &mut Vec<WorkerAction>,
        clipboard: &mut dyn ClipboardPort,
    ) {
        let mut open = self.debug_modal_open;
        let mut recheck_clicked = false;
        let mut copy_clicked = false;
        let is_ja = self.prefs.language.is_ja();
        let title = if is_ja {
            "デバッグ診断"
        } else {
            "Debug Diagnostics"
        };
        let log_lines = crate::debug_log::recent_lines();
        let cache_mib = self.state.cache_budget_bytes / (1024 * 1024);
        let log_path = crate::debug_log::log_file_path();

        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "mivio v{}  ·  TLS: {}  ·  Cache: {} MiB",
                        env!("CARGO_PKG_VERSION"),
                        crate::updater::TLS_BACKEND_LABEL,
                        cache_mib
                    ))
                    .monospace()
                    .small()
                    .color(theme::TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new(format!("Log: {}", log_path.display()))
                        .monospace()
                        .small()
                        .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(if is_ja {
                            "アップデート確認 (GitHub Releases)"
                        } else {
                            "Update Check (GitHub Releases)"
                        })
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let btn_label = if self.update_check_in_progress {
                            if is_ja {
                                "確認中..."
                            } else {
                                "Checking..."
                            }
                        } else if is_ja {
                            "今すぐ再確認"
                        } else {
                            "Check Now"
                        };
                        if ui
                            .add_enabled(
                                !self.update_check_in_progress,
                                egui::Button::new(btn_label),
                            )
                            .clicked()
                        {
                            recheck_clicked = true;
                        }
                    });
                });

                ui.add_space(4.0);
                if let Some(status) = &self.last_update_check {
                    let http_str = status
                        .http_status
                        .map(|c| format!("HTTP {c}"))
                        .unwrap_or_else(|| "HTTP --".to_string());
                    let tag_str = status.latest_tag.as_deref().unwrap_or("--");
                    ui.label(
                        RichText::new(format!(
                            "{http_str}  ·  {} ms  ·  latest: {tag_str}",
                            status.elapsed_ms
                        ))
                        .monospace()
                        .small()
                        .color(theme::TEXT_SECONDARY),
                    );
                    if let Some(err) = &status.error {
                        ui.label(
                            RichText::new(format!("ERROR: {err}"))
                                .monospace()
                                .small()
                                .color(theme::STATUS_ERR),
                        );
                    } else if let Some(info) = &status.available {
                        ui.label(
                            RichText::new(if is_ja {
                                format!("新バージョン検知: {}", info.tag)
                            } else {
                                format!("Update detected: {}", info.tag)
                            })
                            .small()
                            .color(theme::ACCENT_PRIMARY),
                        );
                    } else {
                        ui.label(
                            RichText::new(if is_ja {
                                "最新バージョンです (fetch 成功)"
                            } else {
                                "Up to date (fetch succeeded)"
                            })
                            .small()
                            .color(theme::TEXT_SECONDARY),
                        );
                    }
                } else {
                    ui.label(
                        RichText::new(if is_ja { "確認中..." } else { "Checking..." })
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if is_ja {
                            "デバッグログ"
                        } else {
                            "Debug Log"
                        })
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(if is_ja {
                                "ログをコピー"
                            } else {
                                "Copy Log"
                            })
                            .clicked()
                        {
                            copy_clicked = true;
                        }
                    });
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &log_lines {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(line)
                                        .monospace()
                                        .small()
                                        .color(theme::TEXT_SECONDARY),
                                )
                                .wrap(),
                            );
                        }
                    });
            });

        self.debug_modal_open = open;
        if recheck_clicked {
            self.update_check_in_progress = true;
            actions.push(WorkerAction::CheckForUpdates);
        }
        if copy_clicked {
            let joined = log_lines.join(
                "
",
            );
            let _ = clipboard.set_text(&joined);
            self.state.status_notice = Some(
                if is_ja {
                    "デバッグログをコピーしました"
                } else {
                    "Copied debug log"
                }
                .to_string(),
            );
        }
    }

    fn render_update_modal(&mut self, ctx: &egui::Context, actions: &mut Vec<WorkerAction>) {
        let Some(info) = self.available_update.clone() else {
            self.update_modal_open = false;
            return;
        };

        let mut close_clicked = false;
        let mut install_clicked = false;

        let is_ja = self.prefs.language.is_ja();
        let modal_title = if is_ja {
            "アップデート"
        } else {
            "Update Available"
        };
        let heading = if is_ja {
            format!("新しいバージョン {} が利用可能です", info.tag)
        } else {
            format!("Version {} is available", info.tag)
        };
        let detail = if is_ja {
            format!(
                "現在 v{} → 最新 v{}。SHA-256 を検証してバックグラウンドで更新し、自動で再起動します。",
                env!("CARGO_PKG_VERSION"),
                info.version
            )
        } else {
            format!(
                "Current v{} -> Latest v{}. Verifies SHA-256, updates silently in the background, and restarts automatically.",
                env!("CARGO_PKG_VERSION"),
                info.version
            )
        };
        egui::Window::new(modal_title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .max_width(380.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(heading)
                        .strong()
                        .size(15.0)
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                ui.label(RichText::new(detail).small().color(theme::TEXT_SECONDARY));

                if self.update_downloading {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(self.tr(
                            "Downloading, verifying SHA-256, and applying update...",
                            "アップデートを取得・検証して適用中...",
                        ))
                        .small()
                        .color(theme::ACCENT_PRIMARY),
                    );
                }

                if let Some(err) = &self.update_error {
                    ui.add_space(10.0);
                    ui.label(RichText::new(err).small().color(theme::STATUS_ERR));
                }

                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let update_label = if self.update_downloading {
                        self.tr("Updating...", "更新中...")
                    } else {
                        self.tr("Update Now", "今すぐ更新")
                    };
                    if ui
                        .add_enabled_ui(!self.update_downloading, |ui| {
                            components::studio_button(
                                ui,
                                update_label,
                                components::ButtonKind::Primary,
                                Vec2::new(108.0, 28.0),
                            )
                        })
                        .inner
                        .clicked()
                    {
                        install_clicked = true;
                    }

                    if ui
                        .add_enabled(
                            !self.update_downloading,
                            egui::Button::new(self.tr("Later", "あとで")),
                        )
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });

        if install_clicked {
            self.update_downloading = true;
            self.update_error = None;
            actions.push(WorkerAction::InstallUpdate(info));
        } else if close_clicked {
            self.update_modal_open = false;
        }
    }
}

fn ghost_button_rich(text: RichText) -> egui::Button<'static> {
    egui::Button::new(text)
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(theme::RADIUS_CONTROL))
}

fn frame_to_color_image(frame: &DecodedFrame) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([frame.width as usize, frame.height as usize], &frame.rgba)
}
