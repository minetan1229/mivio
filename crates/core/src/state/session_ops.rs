use std::path::PathBuf;

use crate::cfr_quality::{evaluate_cfr_quality, DEFAULT_CFR_TOLERANCE_US};
use crate::identifier::{validate_identifier, IdentifierError};
use crate::ports::{SarStatus, TableFormat};
use crate::tracking::{
    are_pts_ticks_strictly_increasing, evaluate_tracking_window_status, TrackingPoint,
    TrackingWindowStatus,
};

use super::VideoSession;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YAxisDisplayMode {
    #[default]
    ImageDown,
    PhysicsUp,
}

impl YAxisDisplayMode {
    pub const fn toggle(self) -> Self {
        match self {
            Self::ImageDown => Self::PhysicsUp,
            Self::PhysicsUp => Self::ImageDown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoSha256Status {
    Pending,
    Ready(String),
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlateAliasChangeChoice {
    KeepData,
    ResetClip,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlateAliasGuardState {
    pub previous_value: Option<String>,
    pub pending_new_value: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UndoTarget {
    TrackingPoint {
        frame_index: usize,
        previous: Option<TrackingPoint>,
    },
    T0Frame {
        previous: Option<usize>,
    },
    T1Frame {
        previous: Option<usize>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct UndoSnapshot {
    pub target: UndoTarget,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportValidationSeverity {
    Blocking,
    SoftWarning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportValidationIssue {
    MissingSessionId,
    MissingSlateAlias,
    InvalidSessionId(IdentifierError),
    InvalidSlateAlias(IdentifierError),
    InsufficientTrackingPoints { count: usize },
    LowDofTrackingPoints { count: usize },
    OverWindowTrackingPoints { count: usize },
    OutsideRecommendedDtWindow,
    NonMonotonicPts,
    MissingCalibration,
    SarAssumedSquare,
    CfrAnomaly { count: usize },
    VideoHashPending,
}

impl ExportValidationIssue {
    pub const fn severity(&self) -> ExportValidationSeverity {
        match self {
            Self::InvalidSessionId(_) | Self::InvalidSlateAlias(_) | Self::NonMonotonicPts => {
                ExportValidationSeverity::Blocking
            }
            Self::MissingSessionId
            | Self::MissingSlateAlias
            | Self::InsufficientTrackingPoints { .. }
            | Self::LowDofTrackingPoints { .. }
            | Self::OverWindowTrackingPoints { .. }
            | Self::OutsideRecommendedDtWindow
            | Self::MissingCalibration
            | Self::SarAssumedSquare
            | Self::CfrAnomaly { .. }
            | Self::VideoHashPending => ExportValidationSeverity::SoftWarning,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportValidationReport {
    pub issues: Vec<ExportValidationIssue>,
}

impl ExportValidationReport {
    pub fn has_blocking(&self) -> bool {
        self.issues
            .iter()
            .any(|i| i.severity() == ExportValidationSeverity::Blocking)
    }

    pub fn has_warnings(&self) -> bool {
        self.issues
            .iter()
            .any(|i| i.severity() == ExportValidationSeverity::SoftWarning)
    }

    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct ExportBundleRequest {
    pub table_path: PathBuf,
    pub json_path: PathBuf,
    pub video_path: PathBuf,
    pub table_format: TableFormat,
    pub table_content: String,
    pub exported_at_utc: String,
    pub producer_version: String,
    pub video_relative_path: String,
    pub width_px: u32,
    pub height_px: u32,
    pub rotation_deg: i32,
    pub time_base_num: i64,
    pub time_base_den: i64,
    pub first_pts_ticks: i64,
    pub nominal_fps: f64,
    pub cached_video_sha256: Option<String>,
    pub sar_num: u32,
    pub sar_den: u32,
    pub sar_status: SarStatus,
    pub rotation_applied_to_points: bool,
    pub session_id: Option<String>,
    pub slate_alias: Option<String>,
    pub t0: crate::tracking::ResolvedT0,
    pub cfr_report: crate::cfr_quality::CfrQualityReport,
    pub calibration: Option<crate::tracking::CalibrationSpec>,
    pub scale_px_per_m: Option<f64>,
    pub floor_line: Option<crate::tracking::FloorLine>,
    pub tracking_points: Vec<TrackingPoint>,
    pub kinematics: Option<crate::kinematics::KinematicsResult>,
}

impl VideoSession {
    pub fn has_measurement_data(&self) -> bool {
        !self.tracking.samples.is_empty()
            || self.t0_frame.is_some()
            || self.t1_frame.is_some()
            || self.tracking.calibration_p1.is_some()
            || self.tracking.calibration_p2.is_some()
            || self.tracking.floor_p1.is_some()
            || self.tracking.floor_p2.is_some()
    }

    pub fn record_undo_point(&mut self, frame_index: usize, label: impl Into<String>) {
        let previous = self.tracking.sample(frame_index).cloned();
        self.last_undo = Some(UndoSnapshot {
            target: UndoTarget::TrackingPoint {
                frame_index,
                previous,
            },
            label: label.into(),
        });
    }

    pub fn record_undo_t0(&mut self, label: impl Into<String>) {
        self.last_undo = Some(UndoSnapshot {
            target: UndoTarget::T0Frame {
                previous: self.t0_frame,
            },
            label: label.into(),
        });
    }

    pub fn record_undo_t1(&mut self, label: impl Into<String>) {
        self.last_undo = Some(UndoSnapshot {
            target: UndoTarget::T1Frame {
                previous: self.t1_frame,
            },
            label: label.into(),
        });
    }

    pub fn apply_undo(&mut self) -> Option<String> {
        let snapshot = self.last_undo.take()?;
        match snapshot.target {
            UndoTarget::TrackingPoint {
                frame_index,
                previous,
            } => {
                self.tracking
                    .samples
                    .retain(|p| p.frame_index != frame_index);
                if let Some(prev) = previous {
                    self.tracking.samples.push(prev);
                    self.tracking.samples.sort_by_key(|p| p.frame_index);
                }
                self.recompute_cfr_report();
            }
            UndoTarget::T0Frame { previous } => {
                self.t0_frame = previous;
            }
            UndoTarget::T1Frame { previous } => {
                self.t1_frame = previous;
            }
        }
        Some(snapshot.label)
    }

    pub fn reset_clip_measurements(&mut self) {
        self.tracking = crate::tracking::TrackingSession::default();
        self.t0_frame = None;
        self.t1_frame = None;
        self.last_undo = None;
        self.recompute_cfr_report();
    }

    pub fn request_slate_alias_change(&mut self, new_value: Option<String>) -> bool {
        if self.slate_alias == new_value {
            return false;
        }
        if self.has_measurement_data() {
            self.slate_alias_guard = Some(SlateAliasGuardState {
                previous_value: self.slate_alias.clone(),
                pending_new_value: new_value,
            });
            true
        } else {
            self.slate_alias = new_value;
            self.slate_alias_guard = None;
            false
        }
    }

    pub fn resolve_slate_alias_guard(&mut self, choice: SlateAliasChangeChoice) {
        let Some(guard) = self.slate_alias_guard.take() else {
            return;
        };
        match choice {
            SlateAliasChangeChoice::KeepData => {
                self.slate_alias = guard.pending_new_value;
            }
            SlateAliasChangeChoice::ResetClip => {
                self.slate_alias = guard.pending_new_value;
                self.reset_clip_measurements();
            }
            SlateAliasChangeChoice::Cancel => {
                self.slate_alias = guard.previous_value;
            }
        }
    }

    pub fn recompute_cfr_report(&mut self) {
        let confirmed = self.tracking.confirmed_samples();
        let range = if confirmed.len() >= 2 {
            let min_f = confirmed.iter().map(|p| p.frame_index).min().unwrap_or(0);
            let max_f = confirmed.iter().map(|p| p.frame_index).max().unwrap_or(0);
            Some(min_f..=max_f)
        } else {
            None
        };
        self.cfr_report = evaluate_cfr_quality(&self.index, range, DEFAULT_CFR_TOLERANCE_US);
    }

    pub fn validate_for_export(
        &self,
        session_id_raw: &str,
        slate_alias_raw: &str,
    ) -> ExportValidationReport {
        let mut issues = Vec::new();

        match validate_identifier(session_id_raw) {
            Ok(None) => issues.push(ExportValidationIssue::MissingSessionId),
            Ok(Some(_)) => {}
            Err(err) => issues.push(ExportValidationIssue::InvalidSessionId(err)),
        }

        match validate_identifier(slate_alias_raw) {
            Ok(None) => issues.push(ExportValidationIssue::MissingSlateAlias),
            Ok(Some(_)) => {}
            Err(err) => issues.push(ExportValidationIssue::InvalidSlateAlias(err)),
        }

        let confirmed = self.tracking.confirmed_samples();
        if !are_pts_ticks_strictly_increasing(&confirmed) {
            issues.push(ExportValidationIssue::NonMonotonicPts);
        }

        let status = evaluate_tracking_window_status(&self.index, &confirmed);
        match status {
            TrackingWindowStatus::Insufficient { count } => {
                issues.push(ExportValidationIssue::InsufficientTrackingPoints { count });
            }
            TrackingWindowStatus::LowDof { count } => {
                issues.push(ExportValidationIssue::LowDofTrackingPoints { count });
            }
            TrackingWindowStatus::WindowOutOfRange { .. } => {
                issues.push(ExportValidationIssue::OutsideRecommendedDtWindow);
            }
            TrackingWindowStatus::ExtendedForDownstream { count } => {
                issues.push(ExportValidationIssue::OverWindowTrackingPoints { count });
            }
            TrackingWindowStatus::Recommended { .. } => {}
        }

        if self
            .tracking
            .scale_px_per_m(self.metadata.sar_num, self.metadata.sar_den)
            .is_none()
        {
            issues.push(ExportValidationIssue::MissingCalibration);
        }

        if self.metadata.sar_status == SarStatus::AssumedSquare {
            issues.push(ExportValidationIssue::SarAssumedSquare);
        }

        if !self.cfr_report.cfr_valid {
            issues.push(ExportValidationIssue::CfrAnomaly {
                count: self.cfr_report.pts_anomaly_frames.len(),
            });
        }

        if matches!(
            self.video_sha256,
            VideoSha256Status::Pending | VideoSha256Status::Failed(_)
        ) {
            issues.push(ExportValidationIssue::VideoHashPending);
        }

        ExportValidationReport { issues }
    }
}
