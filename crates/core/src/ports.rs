use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::cache::DecodedFrame;
use crate::index::FrameIndexTable;
use crate::time::Rational;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SarStatus {
    #[default]
    Explicit,
    AssumedSquare,
}

impl SarStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::AssumedSquare => "assumed_square",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableFormat {
    #[default]
    Tsv,
    Csv,
}

impl TableFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tsv => "tsv",
            Self::Csv => "csv",
        }
    }

    pub const fn extension(self) -> &'static str {
        self.as_str()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoMetadata {
    pub file_name: String,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub sar_num: u32,
    pub sar_den: u32,
    pub sar_status: SarStatus,
    pub rotation_degrees: i32,
    pub codec_name: String,
    pub pixel_format: String,
    pub avg_frame_rate: Option<Rational>,
    pub r_frame_rate: Option<Rational>,
    pub is_hdr: bool,
}

impl VideoMetadata {
    pub fn display_aspect_ratio(&self) -> (u64, u64) {
        let sar_n = u64::from(self.sar_num.max(1));
        let sar_d = u64::from(self.sar_den.max(1));
        (
            u64::from(self.width.max(1)).saturating_mul(sar_n),
            u64::from(self.height.max(1)).saturating_mul(sar_d),
        )
    }

    pub fn has_non_square_sar(&self) -> bool {
        self.sar_num > 0 && self.sar_den > 0 && self.sar_num != self.sar_den
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    FileNotFound(String),
    PermissionOrLock(String),
    EmptyFile(String),
    NoVideoStream,
    EmptyVideoStream,
    UnsupportedCodec(String),
    DecodeFailed(String),
    Cancelled,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FileNotFound(p) => write!(f, "File not found: {p}"),
            Self::PermissionOrLock(msg) => write!(f, "Cannot access file: {msg}"),
            Self::EmptyFile(p) => write!(f, "File is empty (0 bytes): {p}"),
            Self::NoVideoStream => write!(f, "No playable video stream found"),
            Self::EmptyVideoStream => write!(f, "Video stream contains 0 frames"),
            Self::UnsupportedCodec(c) => write!(f, "Unsupported codec: {c}"),
            Self::DecodeFailed(msg) => write!(f, "Decode failed: {msg}"),
            Self::Cancelled => write!(f, "Operation cancelled"),
        }
    }
}

impl std::error::Error for DecodeError {}

pub trait FrameDecoder: Send {
    fn scan_index(
        &mut self,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(u64, Option<f32>),
    ) -> Result<(VideoMetadata, FrameIndexTable), DecodeError>;

    fn decode_range(
        &mut self,
        keyframe_index: usize,
        target_index: usize,
        index: &FrameIndexTable,
        cancel: &AtomicBool,
    ) -> Result<Vec<DecodedFrame>, DecodeError>;
}

pub trait ClockSource: Send + Sync {
    fn now_ms(&self) -> u64;

    fn now_utc_secs(&self) -> u64 {
        0
    }
}

pub trait ClipboardPort {
    fn set_text(&mut self, text: &str) -> Result<(), String>;
    fn set_image_rgba(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<(), String>;
}

pub trait FileDialogPort {
    fn pick_video_file(&mut self, initial_dir: Option<&Path>) -> Option<PathBuf>;
    fn pick_save_png_path(
        &mut self,
        initial_dir: Option<&Path>,
        default_name: &str,
    ) -> Option<PathBuf>;
    fn pick_save_json_path(
        &mut self,
        initial_dir: Option<&Path>,
        default_name: &str,
    ) -> Option<PathBuf>;
    fn pick_export_bundle_path(
        &mut self,
        _initial_dir: Option<&Path>,
        _default_base_name: &str,
    ) -> Option<(PathBuf, TableFormat)> {
        None
    }
}
