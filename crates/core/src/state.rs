use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::cache::{DecodedFrame, FrameCache, DEFAULT_CACHE_BUDGET_BYTES};
use crate::index::FrameIndexTable;
use crate::ports::{DecodeError, VideoMetadata};

pub const MIN_SPLASH_MS: u64 = 350;
pub const TRANSITION_MS: u64 = 160;
pub const REPEAT_INTERVAL_MS: u64 = 33;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadPhase {
    OpeningContainer,
    ScanningPackets,
    DecodingFrame0,
}

impl LoadPhase {
    pub const fn label(self) -> &'static str {
        match self {
            Self::OpeningContainer => "Opening video...",
            Self::ScanningPackets => "Preparing timeline...",
            Self::DecodingFrame0 => "Loading first frame...",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    FfmpegInit,
    LoadFailed,
    DecodeFailed,
}

#[derive(Debug, Clone)]
pub enum BgEvent {
    ConfigLoaded,
    FfmpegInitOk,
    FfmpegInitFailed(String),
    LoadProgress {
        generation_id: u64,
        phase: LoadPhase,
        scanned_packets: u64,
        progress: Option<f32>,
    },
    LoadComplete {
        generation_id: u64,
        metadata: Box<VideoMetadata>,
        index: Box<FrameIndexTable>,
        frame0: Arc<DecodedFrame>,
    },
    LoadFailed {
        generation_id: u64,
        error: DecodeError,
    },
    FrameDecoded {
        generation_id: u64,
        target_index: usize,
        frames: Vec<Arc<DecodedFrame>>,
    },
    DecodeFailed {
        generation_id: u64,
        target_index: usize,
        error: DecodeError,
    },
}

#[derive(Debug, Clone)]
pub enum WorkerAction {
    StartLoad {
        generation_id: u64,
        path: PathBuf,
        cancel_token: Arc<AtomicBool>,
    },
    DecodeTarget {
        generation_id: u64,
        keyframe_index: usize,
        target_index: usize,
        cancel_token: Arc<AtomicBool>,
    },
}

#[derive(Debug)]
pub struct VideoSession {
    pub metadata: VideoMetadata,
    pub index: FrameIndexTable,
    pub cache: FrameCache,
    pub current_frame: Option<Arc<DecodedFrame>>,
    pub displayed_frame: usize,
    pub target_frame: usize,
    pub t0_frame: Option<usize>,
    pub is_playing: bool,
    pub play_anchor_wall_ms: Option<u64>,
    pub play_anchor_pts: Option<i64>,
    pub in_flight: bool,
    pub pending_target: Option<usize>,
    pub last_repeat_ms: Option<u64>,
}

impl VideoSession {
    pub fn new(
        metadata: VideoMetadata,
        index: FrameIndexTable,
        frame0: Arc<DecodedFrame>,
        budget_bytes: usize,
    ) -> Self {
        let mut cache = FrameCache::new(budget_bytes);
        cache.insert(frame0.clone());
        Self {
            metadata,
            index,
            cache,
            current_frame: Some(frame0),
            displayed_frame: 0,
            target_frame: 0,
            t0_frame: None,
            is_playing: false,
            play_anchor_wall_ms: None,
            play_anchor_pts: None,
            in_flight: false,
            pending_target: None,
            last_repeat_ms: None,
        }
    }

    pub fn total_frames(&self) -> usize {
        self.index.len()
    }
}

#[derive(Debug)]
pub enum AppPhase {
    Booting {
        started_ms: u64,
        config_loaded: bool,
        ffmpeg_ready: bool,
        skip_requested: bool,
        cli_path: Option<PathBuf>,
        cli_generation: Option<u64>,
        cli_load_phase: Option<LoadPhase>,
        cli_scanned_packets: u64,
        cli_progress: Option<f32>,
        cli_ready: Option<Box<VideoSession>>,
        cli_error: Option<DecodeError>,
    },
    Transitioning {
        started_ms: u64,
        next: Box<AppPhase>,
    },
    Idle,
    LoadingVideo {
        generation_id: u64,
        path: PathBuf,
        phase: LoadPhase,
        scanned_packets: u64,
        progress: Option<f32>,
    },
    Ready {
        generation_id: u64,
        session: Box<VideoSession>,
    },
    Error {
        generation_id: u64,
        kind: ErrorKind,
        message: String,
        recoverable: bool,
    },
}

#[derive(Debug)]
pub struct AppState {
    pub phase: AppPhase,
    pub active_generation_id: u64,
    pub cancel_token: Arc<AtomicBool>,
    pub pending_drop: Option<PathBuf>,
    pub hud_visible: bool,
    pub detail_panel_open: bool,
    pub status_notice: Option<String>,
    pub cache_budget_bytes: usize,
}

impl AppState {
    pub fn new(started_ms: u64, cli_path: Option<PathBuf>) -> Self {
        Self::with_cache_budget(started_ms, cli_path, DEFAULT_CACHE_BUDGET_BYTES)
    }

    pub fn with_cache_budget(
        started_ms: u64,
        cli_path: Option<PathBuf>,
        cache_budget_bytes: usize,
    ) -> Self {
        Self {
            phase: AppPhase::Booting {
                started_ms,
                config_loaded: false,
                ffmpeg_ready: false,
                skip_requested: false,
                cli_path,
                cli_generation: None,
                cli_load_phase: None,
                cli_scanned_packets: 0,
                cli_progress: None,
                cli_ready: None,
                cli_error: None,
            },
            active_generation_id: 0,
            cancel_token: Arc::new(AtomicBool::new(false)),
            pending_drop: None,
            hud_visible: true,
            detail_panel_open: false,
            status_notice: None,
            cache_budget_bytes,
        }
    }

    pub fn needs_repaint(&self) -> bool {
        match &self.phase {
            AppPhase::Booting { .. } | AppPhase::Transitioning { .. } => true,
            AppPhase::LoadingVideo { .. } => false,
            AppPhase::Ready { session, .. } => session.is_playing,
            AppPhase::Idle | AppPhase::Error { .. } => false,
        }
    }

    pub fn next_repaint_delay_ms(&self, now_ms: u64) -> Option<u64> {
        match &self.phase {
            AppPhase::Booting { .. } | AppPhase::Transitioning { .. } => Some(16),
            AppPhase::Ready { session, .. } if session.is_playing => {
                let next_idx = session.displayed_frame + 1;
                if next_idx >= session.total_frames() {
                    return Some(16);
                }
                let (Some(anchor_wall), Some(anchor_pts)) =
                    (session.play_anchor_wall_ms, session.play_anchor_pts)
                else {
                    return Some(16);
                };
                let next_pts = session.index.entry(next_idx).map(|e| e.pts)?;
                let delta_pts = next_pts.saturating_sub(anchor_pts);
                let due_ms =
                    crate::time::Rational::from_pts_delta(delta_pts, session.index.time_base())
                        .and_then(|r| r.scale_round_half_away(1_000))
                        .map(|ms| ms.max(0) as u64)
                        .unwrap_or(16);
                let elapsed = now_ms.saturating_sub(anchor_wall);
                let rem = due_ms.saturating_sub(elapsed);
                Some(rem.clamp(2, 16))
            }
            _ => None,
        }
    }

    pub fn transition_alpha(&self, now_ms: u64) -> Option<f32> {
        if let AppPhase::Transitioning { started_ms, .. } = &self.phase {
            let elapsed = now_ms.saturating_sub(*started_ms);
            let t = (elapsed as f32 / TRANSITION_MS as f32).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            Some(1.0 - eased)
        } else {
            None
        }
    }

    pub fn handle_bg_event(&mut self, event: BgEvent, now_ms: u64) -> Vec<WorkerAction> {
        let mut actions = Vec::new();
        match event {
            BgEvent::ConfigLoaded => {
                if let AppPhase::Booting { config_loaded, .. } = &mut self.phase {
                    *config_loaded = true;
                }
                self.try_advance_boot(now_ms, &mut actions);
            }
            BgEvent::FfmpegInitOk => {
                let cli_to_start = if let AppPhase::Booting {
                    ffmpeg_ready,
                    cli_path,
                    cli_generation,
                    cli_load_phase,
                    ..
                } = &mut self.phase
                {
                    *ffmpeg_ready = true;
                    if let Some(path) = cli_path.clone() {
                        self.active_generation_id += 1;
                        self.cancel_token = Arc::new(AtomicBool::new(false));
                        *cli_generation = Some(self.active_generation_id);
                        *cli_load_phase = Some(LoadPhase::OpeningContainer);
                        Some((self.active_generation_id, path, self.cancel_token.clone()))
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some((generation_id, path, cancel_token)) = cli_to_start {
                    actions.push(WorkerAction::StartLoad {
                        generation_id,
                        path,
                        cancel_token,
                    });
                }
                self.try_advance_boot(now_ms, &mut actions);
            }
            BgEvent::FfmpegInitFailed(msg) => {
                self.phase = AppPhase::Error {
                    generation_id: self.active_generation_id,
                    kind: ErrorKind::FfmpegInit,
                    message: msg,
                    recoverable: false,
                };
            }
            BgEvent::LoadProgress {
                generation_id,
                phase,
                scanned_packets,
                progress,
            } => {
                if generation_id != self.active_generation_id {
                    return actions;
                }
                match &mut self.phase {
                    AppPhase::Booting {
                        cli_load_phase,
                        cli_scanned_packets,
                        cli_progress,
                        ..
                    } => {
                        *cli_load_phase = Some(phase);
                        *cli_scanned_packets = scanned_packets;
                        *cli_progress = progress;
                    }
                    AppPhase::LoadingVideo {
                        phase: p,
                        scanned_packets: s,
                        progress: pr,
                        ..
                    } => {
                        *p = phase;
                        *s = scanned_packets;
                        *pr = progress;
                    }
                    AppPhase::Transitioning { next, .. } => {
                        if let AppPhase::LoadingVideo {
                            phase: p,
                            scanned_packets: s,
                            progress: pr,
                            ..
                        } = next.as_mut()
                        {
                            *p = phase;
                            *s = scanned_packets;
                            *pr = progress;
                        }
                    }
                    _ => {}
                }
            }
            BgEvent::LoadComplete {
                generation_id,
                metadata,
                index,
                frame0,
            } => {
                if generation_id != self.active_generation_id {
                    return actions;
                }
                let session = Box::new(VideoSession::new(
                    *metadata,
                    *index,
                    frame0,
                    self.cache_budget_bytes,
                ));
                match &mut self.phase {
                    AppPhase::Booting { cli_ready, .. } => {
                        *cli_ready = Some(session);
                        self.try_advance_boot(now_ms, &mut actions);
                    }
                    AppPhase::LoadingVideo { .. } => {
                        self.phase = AppPhase::Ready {
                            generation_id,
                            session,
                        };
                    }
                    AppPhase::Transitioning { next, .. } => {
                        if matches!(next.as_ref(), AppPhase::LoadingVideo { .. }) {
                            **next = AppPhase::Ready {
                                generation_id,
                                session,
                            };
                        }
                    }
                    _ => {}
                }
            }
            BgEvent::LoadFailed {
                generation_id,
                error,
            } => {
                if generation_id != self.active_generation_id {
                    return actions;
                }
                if matches!(error, DecodeError::Cancelled) {
                    return actions;
                }
                match &mut self.phase {
                    AppPhase::Booting { cli_error, .. } => {
                        *cli_error = Some(error);
                        self.try_advance_boot(now_ms, &mut actions);
                    }
                    AppPhase::LoadingVideo { .. } => {
                        self.phase = AppPhase::Error {
                            generation_id,
                            kind: ErrorKind::LoadFailed,
                            message: error.to_string(),
                            recoverable: true,
                        };
                    }
                    AppPhase::Transitioning { next, .. } => {
                        if matches!(next.as_ref(), AppPhase::LoadingVideo { .. }) {
                            **next = AppPhase::Error {
                                generation_id,
                                kind: ErrorKind::LoadFailed,
                                message: error.to_string(),
                                recoverable: true,
                            };
                        }
                    }
                    AppPhase::Ready { session, .. } => {
                        session.in_flight = false;
                        session.target_frame = session.displayed_frame;
                        session.is_playing = false;
                        session.play_anchor_wall_ms = None;
                        session.play_anchor_pts = None;
                        session.pending_target = None;
                        self.status_notice = Some(error.to_string());
                    }
                    _ => {}
                }
            }
            BgEvent::DecodeFailed {
                generation_id,
                target_index,
                error,
            } => {
                if generation_id != self.active_generation_id {
                    return actions;
                }
                if matches!(error, DecodeError::Cancelled) {
                    return actions;
                }
                if let AppPhase::Ready { session, .. } = &mut self.phase {
                    session.in_flight = false;
                    session.target_frame = session.displayed_frame;
                    session.is_playing = false;
                    session.play_anchor_wall_ms = None;
                    session.play_anchor_pts = None;
                    session.pending_target = None;
                    self.status_notice =
                        Some(format!("Decode failed at frame #{target_index}: {error}"));
                }
            }
            BgEvent::FrameDecoded {
                generation_id,
                target_index,
                frames,
            } => {
                if generation_id != self.active_generation_id {
                    return actions;
                }
                if let AppPhase::Ready { session, .. } = &mut self.phase {
                    session.in_flight = false;
                    let mut chosen: Option<Arc<DecodedFrame>> = None;
                    for frame in frames {
                        if frame.index == target_index {
                            chosen = Some(frame.clone());
                        }
                        session.cache.insert(frame);
                    }
                    if let Some(frame) = chosen {
                        session.displayed_frame = frame.index;
                        session.current_frame = Some(frame);
                    } else {
                        session.target_frame = session.displayed_frame;
                        session.is_playing = false;
                        session.play_anchor_wall_ms = None;
                        session.play_anchor_pts = None;
                        self.status_notice =
                            Some(format!("Frame #{target_index} could not be decoded"));
                    }
                    if let Some(next_target) = session.pending_target.take() {
                        if next_target != session.displayed_frame {
                            if let Some(action) = self.request_frame_internal(next_target) {
                                actions.push(action);
                            }
                        }
                    }
                }
            }
        }
        actions
    }

    pub fn tick(&mut self, now_ms: u64) -> Vec<WorkerAction> {
        let mut actions = Vec::new();
        self.try_advance_boot(now_ms, &mut actions);

        let finish_transition = if let AppPhase::Transitioning { started_ms, .. } = &self.phase {
            now_ms.saturating_sub(*started_ms) >= TRANSITION_MS
        } else {
            false
        };

        if finish_transition {
            let old = std::mem::replace(&mut self.phase, AppPhase::Idle);
            if let AppPhase::Transitioning { next, .. } = old {
                self.phase = *next;
            }
            if let Some(path) = self.pending_drop.take() {
                if let Some(action) = self.open_file(path) {
                    actions.push(action);
                }
            }
        }

        if let Some(action) = self.advance_playback(now_ms) {
            actions.push(action);
        }

        actions
    }

    pub fn skip_boot_anim(&mut self, now_ms: u64) -> Vec<WorkerAction> {
        if let AppPhase::Booting { skip_requested, .. } = &mut self.phase {
            *skip_requested = true;
        }
        let mut actions = Vec::new();
        self.try_advance_boot(now_ms, &mut actions);
        actions
    }

    pub fn open_file(&mut self, path: PathBuf) -> Option<WorkerAction> {
        match &self.phase {
            AppPhase::Booting { .. } | AppPhase::Transitioning { .. } => {
                self.pending_drop = Some(path);
                return None;
            }
            AppPhase::Error {
                recoverable: false, ..
            } => {
                return None;
            }
            _ => {}
        }

        self.cancel_token.store(true, Ordering::Release);
        self.active_generation_id += 1;
        let cancel_token = Arc::new(AtomicBool::new(false));
        self.cancel_token = cancel_token.clone();
        self.status_notice = None;

        self.phase = AppPhase::LoadingVideo {
            generation_id: self.active_generation_id,
            path: path.clone(),
            phase: LoadPhase::OpeningContainer,
            scanned_packets: 0,
            progress: None,
        };

        Some(WorkerAction::StartLoad {
            generation_id: self.active_generation_id,
            path,
            cancel_token,
        })
    }

    pub fn cancel_current(&mut self) {
        match &self.phase {
            AppPhase::LoadingVideo { .. } => {
                self.cancel_token.store(true, Ordering::Release);
                self.active_generation_id += 1;
                self.cancel_token = Arc::new(AtomicBool::new(false));
                self.phase = AppPhase::Idle;
            }
            AppPhase::Error {
                recoverable: true, ..
            } => {
                self.phase = AppPhase::Idle;
            }
            _ => {}
        }
    }

    pub fn step(&mut self, delta: i64) -> Option<WorkerAction> {
        let target = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            session.is_playing = false;
            session.play_anchor_wall_ms = None;
            session.play_anchor_pts = None;
            let max_idx = session.total_frames().saturating_sub(1);
            let next = (session.target_frame as i64 + delta).clamp(0, max_idx as i64) as usize;
            session.target_frame = next;
            next
        };
        self.request_frame_internal(target)
    }

    pub fn step_hold_repeat(&mut self, delta: i64, now_ms: u64) -> Option<WorkerAction> {
        let can_step = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            if session.in_flight || session.displayed_frame != session.target_frame {
                return None;
            }
            if let Some(last) = session.last_repeat_ms {
                if now_ms.saturating_sub(last) < REPEAT_INTERVAL_MS {
                    return None;
                }
            }
            session.last_repeat_ms = Some(now_ms);
            true
        };
        if can_step {
            self.step(delta)
        } else {
            None
        }
    }

    pub fn release_key_hold(&mut self) {
        if let AppPhase::Ready { session, .. } = &mut self.phase {
            session.last_repeat_ms = None;
        }
    }

    pub fn jump_to(&mut self, frame_index: usize) -> Option<WorkerAction> {
        let target = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            session.is_playing = false;
            session.play_anchor_wall_ms = None;
            session.play_anchor_pts = None;
            let clamped = frame_index.min(session.total_frames().saturating_sub(1));
            session.target_frame = clamped;
            clamped
        };
        self.request_frame_internal(target)
    }

    pub fn toggle_play(&mut self, now_ms: u64) -> Option<WorkerAction> {
        let restart_zero = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            if session.is_playing {
                session.is_playing = false;
                session.play_anchor_wall_ms = None;
                session.play_anchor_pts = None;
                return None;
            }
            let max_idx = session.total_frames().saturating_sub(1);
            if session.displayed_frame >= max_idx && max_idx > 0 {
                session.target_frame = 0;
                session.is_playing = true;
                session.play_anchor_wall_ms = Some(now_ms);
                session.play_anchor_pts = Some(session.index.first_pts());
                true
            } else if max_idx > 0 {
                session.is_playing = true;
                session.play_anchor_wall_ms = Some(now_ms);
                session.play_anchor_pts =
                    session.index.entry(session.displayed_frame).map(|e| e.pts);
                false
            } else {
                false
            }
        };

        if restart_zero {
            self.request_frame_internal(0)
        } else {
            None
        }
    }

    pub fn set_t0(&mut self) {
        if let AppPhase::Ready { session, .. } = &mut self.phase {
            session.t0_frame = Some(session.displayed_frame);
        }
    }

    pub fn clear_t0(&mut self) {
        if let AppPhase::Ready { session, .. } = &mut self.phase {
            session.t0_frame = None;
        }
    }

    pub fn jump_t0(&mut self) -> Option<WorkerAction> {
        let t0 = match &self.phase {
            AppPhase::Ready { session, .. } => session.t0_frame?,
            _ => return None,
        };
        self.jump_to(t0)
    }

    fn try_advance_boot(&mut self, now_ms: u64, _actions: &mut Vec<WorkerAction>) {
        let should_transition = match &self.phase {
            AppPhase::Booting {
                started_ms,
                config_loaded,
                ffmpeg_ready,
                skip_requested,
                ..
            } => {
                let core_ready = *config_loaded && *ffmpeg_ready;
                let splash_done =
                    *skip_requested || now_ms.saturating_sub(*started_ms) >= MIN_SPLASH_MS;
                core_ready && splash_done
            }
            _ => false,
        };

        if !should_transition {
            return;
        }

        let old = std::mem::replace(&mut self.phase, AppPhase::Idle);
        if let AppPhase::Booting {
            cli_path,
            cli_generation,
            cli_load_phase,
            cli_scanned_packets,
            cli_progress,
            cli_ready,
            cli_error,
            ..
        } = old
        {
            let next_phase = if let Some(session) = cli_ready {
                AppPhase::Ready {
                    generation_id: cli_generation.unwrap_or(self.active_generation_id),
                    session,
                }
            } else if let Some(err) = cli_error {
                AppPhase::Error {
                    generation_id: cli_generation.unwrap_or(self.active_generation_id),
                    kind: ErrorKind::LoadFailed,
                    message: err.to_string(),
                    recoverable: true,
                }
            } else if let (Some(path), Some(gen_id)) = (cli_path, cli_generation) {
                AppPhase::LoadingVideo {
                    generation_id: gen_id,
                    path,
                    phase: cli_load_phase.unwrap_or(LoadPhase::OpeningContainer),
                    scanned_packets: cli_scanned_packets,
                    progress: cli_progress,
                }
            } else {
                AppPhase::Idle
            };

            self.phase = AppPhase::Transitioning {
                started_ms: now_ms,
                next: Box::new(next_phase),
            };
        }
    }

    fn advance_playback(&mut self, now_ms: u64) -> Option<WorkerAction> {
        let next_target = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            if !session.is_playing || session.in_flight {
                return None;
            }
            let max_idx = session.total_frames().saturating_sub(1);
            if session.displayed_frame >= max_idx {
                session.is_playing = false;
                session.play_anchor_wall_ms = None;
                session.play_anchor_pts = None;
                return None;
            }
            let anchor_wall = match session.play_anchor_wall_ms {
                Some(w) => w,
                None => {
                    session.play_anchor_wall_ms = Some(now_ms);
                    now_ms
                }
            };
            let anchor_pts = match session.play_anchor_pts {
                Some(p) => p,
                None => {
                    let p = session
                        .index
                        .entry(session.displayed_frame)
                        .map(|e| e.pts)
                        .unwrap_or_else(|| session.index.first_pts());
                    session.play_anchor_pts = Some(p);
                    p
                }
            };
            let elapsed_ms = i128::from(now_ms.saturating_sub(anchor_wall));
            let tb = session.index.time_base();
            let mut due_idx = session.displayed_frame;
            for idx in (session.displayed_frame + 1)..=max_idx {
                let Some(entry) = session.index.entry(idx) else {
                    break;
                };
                let delta_pts = entry.pts.saturating_sub(anchor_pts);
                let frame_due_ms = crate::time::Rational::from_pts_delta(delta_pts, tb)
                    .and_then(|r| r.scale_round_half_away(1_000))
                    .unwrap_or(0);
                if frame_due_ms <= elapsed_ms {
                    due_idx = idx;
                } else {
                    break;
                }
            }
            if due_idx == session.displayed_frame {
                return None;
            }
            session.target_frame = due_idx;
            due_idx
        };
        self.request_frame_internal(next_target)
    }

    fn request_frame_internal(&mut self, target_index: usize) -> Option<WorkerAction> {
        let AppPhase::Ready {
            generation_id,
            session,
        } = &mut self.phase
        else {
            return None;
        };

        if let Some(cached) = session.cache.get(target_index) {
            session.displayed_frame = target_index;
            session.current_frame = Some(cached);
            session.pending_target = None;
            return None;
        }

        if session.in_flight {
            session.pending_target = Some(target_index);
            return None;
        }

        session.in_flight = true;
        let keyframe_index = session.index.nearest_keyframe_at_or_before(target_index);
        Some(WorkerAction::DecodeTarget {
            generation_id: *generation_id,
            keyframe_index,
            target_index,
            cancel_token: self.cancel_token.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{PictureType, RawPacketMeta};
    use crate::time::Rational;

    fn sample_meta() -> VideoMetadata {
        VideoMetadata {
            file_name: "sample.mp4".to_string(),
            path: PathBuf::from("sample.mp4"),
            width: 16,
            height: 16,
            sar_num: 1,
            sar_den: 1,
            rotation_degrees: 0,
            codec_name: "h264".to_string(),
            pixel_format: "yuv420p".to_string(),
            avg_frame_rate: Rational::new(30, 1),
            r_frame_rate: Rational::new(30, 1),
        }
    }

    fn sample_index(count: usize) -> FrameIndexTable {
        let tb = Rational::new(1, 1000).unwrap();
        let packets: Vec<RawPacketMeta> = (0..count)
            .map(|i| RawPacketMeta {
                pts: Some(i as i64 * 33),
                dts: Some(i as i64 * 33),
                duration: Some(33),
                is_keyframe: i % 10 == 0,
                pkt_pos: Some(0),
                pkt_size: 256,
            })
            .collect();
        FrameIndexTable::from_packets(tb, &packets).unwrap()
    }

    fn frame(index: usize, bytes: usize) -> Arc<DecodedFrame> {
        Arc::new(DecodedFrame {
            index,
            pts: index as i64 * 33,
            width: 16,
            height: 16,
            picture_type: PictureType::I,
            rgba: vec![index as u8; bytes],
        })
    }

    fn boot_to_ready(count: usize, budget: usize) -> AppState {
        let mut state = AppState::with_cache_budget(0, Some(PathBuf::from("a.mp4")), budget);
        let _ = state.handle_bg_event(BgEvent::ConfigLoaded, 50);
        let actions = state.handle_bg_event(BgEvent::FfmpegInitOk, 100);
        assert_eq!(actions.len(), 1);
        let gen_id = state.active_generation_id;
        let _ = state.handle_bg_event(
            BgEvent::LoadComplete {
                generation_id: gen_id,
                metadata: Box::new(sample_meta()),
                index: Box::new(sample_index(count)),
                frame0: frame(0, 64),
            },
            200,
        );
        let _ = state.tick(MIN_SPLASH_MS);
        let _ = state.tick(MIN_SPLASH_MS + TRANSITION_MS);
        assert!(matches!(state.phase, AppPhase::Ready { .. }));
        state
    }

    #[test]
    fn invariant_generation_isolation_drops_stale_events() {
        let mut state = boot_to_ready(10, 4096);
        let stale_gen = state.active_generation_id.wrapping_add(99);
        let _ = state.handle_bg_event(
            BgEvent::FrameDecoded {
                generation_id: stale_gen,
                target_index: 5,
                frames: vec![frame(5, 64)],
            },
            600,
        );
        let _ = state.handle_bg_event(
            BgEvent::LoadFailed {
                generation_id: stale_gen,
                error: DecodeError::NoVideoStream,
            },
            601,
        );
        if let AppPhase::Ready { session, .. } = &state.phase {
            assert_eq!(session.displayed_frame, 0);
            assert!(!session.cache.contains(5));
        } else {
            panic!("stale events corrupted Ready phase");
        }
    }

    #[test]
    fn invariant_strict_cache_cap_and_oversized_frame_handling() {
        let mut state = boot_to_ready(20, 200);
        let gen_id = state.active_generation_id;
        for idx in 1..20 {
            let _ = state.jump_to(idx);
            let bytes = if idx == 10 { 500 } else { 64 };
            let _ = state.handle_bg_event(
                BgEvent::FrameDecoded {
                    generation_id: gen_id,
                    target_index: idx,
                    frames: vec![frame(idx, bytes)],
                },
                600 + idx as u64,
            );
            if let AppPhase::Ready { session, .. } = &state.phase {
                assert!(session.cache.used_bytes() <= 200);
                assert_eq!(session.displayed_frame, idx);
                assert_eq!(session.current_frame.as_ref().unwrap().index, idx);
            }
        }
    }

    #[test]
    fn invariant_playback_exclusivity_and_bounded_repeat_backpressure() {
        let mut state = boot_to_ready(30, 4096);
        let _ = state.toggle_play(600);
        if let AppPhase::Ready { session, .. } = &state.phase {
            assert!(session.is_playing);
        }
        let action = state.step(1);
        assert!(action.is_some());
        if let AppPhase::Ready { session, .. } = &state.phase {
            assert!(!session.is_playing);
            assert!(session.in_flight);
        }
        for k in 0..100 {
            assert!(state.step_hold_repeat(1, 700 + k * 40).is_none());
        }
        if let AppPhase::Ready { session, .. } = &state.phase {
            assert_eq!(session.target_frame, 1);
        }
        state.release_key_hold();
    }

    #[test]
    fn invariant_boot_liveness_and_cancel_with_pending_drop() {
        let mut state = AppState::new(0, None);
        let _ = state.open_file(PathBuf::from("dropped.mp4"));
        let _ = state.handle_bg_event(BgEvent::ConfigLoaded, 10);
        let _ = state.handle_bg_event(BgEvent::FfmpegInitOk, 20);
        let _ = state.tick(MIN_SPLASH_MS);
        let actions = state.tick(MIN_SPLASH_MS + TRANSITION_MS);
        assert_eq!(actions.len(), 1);
        assert!(matches!(state.phase, AppPhase::LoadingVideo { .. }));
        let token = state.cancel_token.clone();
        state.cancel_current();
        assert!(token.load(Ordering::Acquire));
        assert!(matches!(state.phase, AppPhase::Idle));
        assert!(!state.needs_repaint());
    }

    #[test]
    fn property_random_navigation_preserves_all_core_invariants() {
        let mut state = boot_to_ready(40, 256);
        let mut seed: u64 = 0x5EED_CAFE_1234_5678;
        let gen_id = state.active_generation_id;

        for step_i in 0..200u64 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let op = seed % 6;
            let arg = ((seed >> 16) % 50) as usize;
            let action = match op {
                0 => state.step(1),
                1 => state.step(-1),
                2 => state.step(10),
                3 => state.jump_to(arg),
                4 => {
                    state.set_t0();
                    None
                }
                _ => state.jump_t0(),
            };
            if let Some(WorkerAction::DecodeTarget {
                generation_id,
                keyframe_index,
                target_index,
                ..
            }) = action
            {
                let decoded: Vec<Arc<DecodedFrame>> = (keyframe_index..=target_index)
                    .map(|i| frame(i, 64))
                    .collect();
                let _ = state.handle_bg_event(
                    BgEvent::FrameDecoded {
                        generation_id,
                        target_index,
                        frames: decoded,
                    },
                    1000 + step_i,
                );
            }
            if let AppPhase::Ready { session, .. } = &state.phase {
                assert!(session.cache.used_bytes() <= 256);
                assert!(session.displayed_frame < session.total_frames());
                assert!(session.target_frame < session.total_frames());
                assert!(session.t0_frame.is_none_or(|t| t < session.total_frames()));
                assert!(!session.is_playing);
                assert_eq!(gen_id, state.active_generation_id);
            }
        }
    }

    #[test]
    fn load_complete_during_transitioning_promotes_next_phase() {
        let mut state = AppState::with_cache_budget(0, Some(PathBuf::from("a.mp4")), 1024);
        let _ = state.handle_bg_event(BgEvent::ConfigLoaded, 50);
        let _ = state.handle_bg_event(BgEvent::FfmpegInitOk, 100);
        let gen_id = state.active_generation_id;
        let _ = state.tick(MIN_SPLASH_MS);
        assert!(matches!(state.phase, AppPhase::Transitioning { .. }));

        let _ = state.handle_bg_event(
            BgEvent::LoadComplete {
                generation_id: gen_id,
                metadata: Box::new(sample_meta()),
                index: Box::new(sample_index(5)),
                frame0: frame(0, 64),
            },
            MIN_SPLASH_MS + 50,
        );
        let _ = state.tick(MIN_SPLASH_MS + TRANSITION_MS + 10);
        assert!(matches!(state.phase, AppPhase::Ready { .. }));
    }

    #[test]
    fn decode_failure_and_missing_target_recover_ready_session() {
        let mut state = boot_to_ready(10, 4096);
        let gen_id = state.active_generation_id;

        let act = state.step(1);
        assert!(act.is_some());
        let _ = state.handle_bg_event(
            BgEvent::DecodeFailed {
                generation_id: gen_id,
                target_index: 1,
                error: DecodeError::DecodeFailed("corrupt packet".to_string()),
            },
            600,
        );
        if let AppPhase::Ready { session, .. } = &state.phase {
            assert!(!session.in_flight);
            assert_eq!(session.target_frame, 0);
            assert!(!session.is_playing);
        } else {
            panic!("expected Ready");
        }
        assert!(state.status_notice.is_some());

        let act2 = state.step(2);
        assert!(act2.is_some());
        let _ = state.handle_bg_event(
            BgEvent::FrameDecoded {
                generation_id: gen_id,
                target_index: 2,
                frames: vec![frame(1, 64)],
            },
            650,
        );
        if let AppPhase::Ready { session, .. } = &state.phase {
            assert!(!session.in_flight);
            assert_eq!(session.target_frame, session.displayed_frame);
            assert!(!session.is_playing);
        } else {
            panic!("expected Ready");
        }
    }

    #[test]
    fn playback_60fps_anchor_sync_avoids_half_speed_drift() {
        let tb = Rational::new(1, 60000).unwrap();
        let packets: Vec<RawPacketMeta> = (0..70)
            .map(|i| RawPacketMeta {
                pts: Some(i * 1000),
                dts: Some(i * 1000),
                duration: Some(1000),
                is_keyframe: i % 10 == 0,
                pkt_pos: Some(0),
                pkt_size: 256,
            })
            .collect();
        let index = FrameIndexTable::from_packets(tb, &packets).unwrap();
        let mut state = AppState::with_cache_budget(0, Some(PathBuf::from("60fps.mp4")), 65536);
        let _ = state.handle_bg_event(BgEvent::ConfigLoaded, 10);
        let _ = state.handle_bg_event(BgEvent::FfmpegInitOk, 20);
        let gen_id = state.active_generation_id;
        let _ = state.handle_bg_event(
            BgEvent::LoadComplete {
                generation_id: gen_id,
                metadata: Box::new(sample_meta()),
                index: Box::new(index),
                frame0: frame(0, 64),
            },
            30,
        );
        let _ = state.tick(MIN_SPLASH_MS);
        let _ = state.tick(MIN_SPLASH_MS + TRANSITION_MS);
        let start_ms = 1000;
        let _ = state.toggle_play(start_ms);
        for tick_i in 1..=63u64 {
            let now = start_ms + tick_i * 16;
            let actions = state.tick(now);
            for act in actions {
                if let WorkerAction::DecodeTarget {
                    generation_id,
                    target_index,
                    ..
                } = act
                {
                    let _ = state.handle_bg_event(
                        BgEvent::FrameDecoded {
                            generation_id,
                            target_index,
                            frames: vec![frame(target_index, 64)],
                        },
                        now,
                    );
                }
            }
        }
        if let AppPhase::Ready { session, .. } = &state.phase {
            assert!(
                session.displayed_frame >= 58,
                "expected ~60fps progress near frame 60, got {}",
                session.displayed_frame
            );
        } else {
            panic!("expected Ready");
        }
    }
}
