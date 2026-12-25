mod boot;
mod events;
mod playback;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::cache::{DecodedFrame, FrameCache, DEFAULT_CACHE_BUDGET_BYTES};
use crate::cfr_quality::{evaluate_cfr_quality, CfrQualityReport, DEFAULT_CFR_TOLERANCE_US};
use crate::index::FrameIndexTable;
use crate::ports::{DecodeError, VideoMetadata};
use crate::tracking::TrackingSession;
use crate::update::{UpdateCheckStatus, UpdateReleaseInfo};

pub const MIN_SPLASH_MS: u64 = 2000;
pub const TRANSITION_MS: u64 = 160;
pub const REPEAT_INTERVAL_MS: u64 = 33;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackSpeed {
    X0_1,
    X0_25,
    X0_5,
    X0_75,
    #[default]
    X1,
    X1_5,
    X2,
    X4,
}

impl PlaybackSpeed {
    pub const ALL: [Self; 8] = [
        Self::X0_1,
        Self::X0_25,
        Self::X0_5,
        Self::X0_75,
        Self::X1,
        Self::X1_5,
        Self::X2,
        Self::X4,
    ];

    pub const fn ratio(self) -> (u32, u32) {
        match self {
            Self::X0_1 => (1, 10),
            Self::X0_25 => (1, 4),
            Self::X0_5 => (1, 2),
            Self::X0_75 => (3, 4),
            Self::X1 => (1, 1),
            Self::X1_5 => (3, 2),
            Self::X2 => (2, 1),
            Self::X4 => (4, 1),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::X0_1 => "0.1x",
            Self::X0_25 => "0.25x",
            Self::X0_5 => "0.5x",
            Self::X0_75 => "0.75x",
            Self::X1 => "1x",
            Self::X1_5 => "1.5x",
            Self::X2 => "2x",
            Self::X4 => "4x",
        }
    }

    pub const fn is_normal(self) -> bool {
        matches!(self, Self::X1)
    }

    pub const fn slower(self) -> Self {
        match self {
            Self::X0_1 => Self::X0_1,
            Self::X0_25 => Self::X0_1,
            Self::X0_5 => Self::X0_25,
            Self::X0_75 => Self::X0_5,
            Self::X1 => Self::X0_75,
            Self::X1_5 => Self::X1,
            Self::X2 => Self::X1_5,
            Self::X4 => Self::X2,
        }
    }

    pub const fn faster(self) -> Self {
        match self {
            Self::X0_1 => Self::X0_25,
            Self::X0_25 => Self::X0_5,
            Self::X0_5 => Self::X0_75,
            Self::X0_75 => Self::X1,
            Self::X1 => Self::X1_5,
            Self::X1_5 => Self::X2,
            Self::X2 => Self::X4,
            Self::X4 => Self::X4,
        }
    }

    pub fn due_wall_ms(self, delta_pts: i64, time_base: crate::time::Rational) -> Option<i128> {
        let (speed_num, speed_den) = self.ratio();
        let media_s = crate::time::Rational::from_pts_delta(delta_pts, time_base)?;
        let num = media_s.num().checked_mul(i128::from(speed_den))?;
        let den = media_s.den().checked_mul(i128::from(speed_num))?;
        crate::time::Rational::new(num, den)?.scale_round_half_away(1_000)
    }
}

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
    FontsLoaded(Option<(String, Vec<u8>)>),
    StatusNotice(String),
    UpdateAvailable(UpdateReleaseInfo),
    UpdateCheckFinished(UpdateCheckStatus),
    UpdateLaunched(PathBuf),
    UpdateFailed(String),
    LoadProgress {
        generation_id: u64,
        phase: LoadPhase,
        scanned_packets: u64,
        progress: Option<f32>,
    },
    LoadComplete {
        generation_id: u64,
        metadata: Box<VideoMetadata>,
        index: Arc<FrameIndexTable>,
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
    SavePng {
        path: PathBuf,
        frame: Arc<DecodedFrame>,
    },
    SaveTrackingJson {
        path: PathBuf,
        content: String,
    },
    CheckForUpdates,
    InstallUpdate(UpdateReleaseInfo),
}

#[derive(Debug)]
pub struct VideoSession {
    pub metadata: VideoMetadata,
    pub index: Arc<FrameIndexTable>,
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
    pub cfr_report: CfrQualityReport,
    pub tracking: TrackingSession,
}

impl VideoSession {
    pub fn new(
        metadata: VideoMetadata,
        index: Arc<FrameIndexTable>,
        frame0: Arc<DecodedFrame>,
        budget_bytes: usize,
    ) -> Self {
        let mut cache = FrameCache::new(budget_bytes);
        cache.insert(frame0.clone());
        let cfr_report = evaluate_cfr_quality(&index, None, DEFAULT_CFR_TOLERANCE_US);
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
            cfr_report,
            tracking: TrackingSession::default(),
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
    pub playback_speed: PlaybackSpeed,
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
            playback_speed: PlaybackSpeed::X1,
        }
    }

    pub fn needs_repaint(&self) -> bool {
        match &self.phase {
            AppPhase::Booting { .. } | AppPhase::Transitioning { .. } => true,
            AppPhase::LoadingVideo { progress: None, .. } => true,
            AppPhase::LoadingVideo { .. } => false,
            AppPhase::Ready { session, .. } => session.is_playing,
            AppPhase::Idle | AppPhase::Error { .. } => false,
        }
    }

    pub fn next_repaint_delay_ms(&self, now_ms: u64) -> Option<u64> {
        match &self.phase {
            AppPhase::Booting { .. }
            | AppPhase::Transitioning { .. }
            | AppPhase::LoadingVideo { progress: None, .. } => Some(16),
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
                let due_ms = self
                    .playback_speed
                    .due_wall_ms(delta_pts, session.index.time_base())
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
}

#[cfg(test)]
mod tests;
