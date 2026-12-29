use std::borrow::Cow;
use std::collections::VecDeque;
pub mod rotate;

use std::ffi::{c_char, c_void, CStr, CString};
use std::fs::File;
use std::io::ErrorKind as IoErrorKind;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use mivio_core::cache::DecodedFrame;
use mivio_core::index::{FrameIndexTable, PictureType, RawPacketMeta};
use mivio_core::ports::{DecodeError, FrameDecoder, SarStatus, VideoMetadata};
use mivio_core::time::Rational;

use crate::rotate::rotate_rgba_upright;

const SEEK_MODE_KEYFRAME: i32 = 0;
const SEEK_MODE_FILE: i32 = 1;
const SEEK_MODE_BYTE_START: i32 = 2;
const DEFAULT_DECODE_BUFFER_BYTES: usize = 128 * 1024 * 1024;
const MAX_CONTINUE_FORWARD_GAP: usize = 64;
const WINDOWS_MAX_PATH_WITHOUT_PREFIX: usize = 259;

#[repr(C)]
struct MivioHandle {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MivioPacketMeta {
    pts: i64,
    dts: i64,
    duration: i64,
    pkt_pos: i64,
    pkt_size: u32,
    has_pts: u8,
    has_dts: u8,
    has_duration: u8,
    is_keyframe: u8,
}

#[repr(C)]
struct MivioStreamInfo {
    width: u32,
    height: u32,
    sar_num: u32,
    sar_den: u32,
    raw_sar_num: i32,
    raw_sar_den: i32,
    rotation_degrees: i32,
    tb_num: i32,
    tb_den: i32,
    avg_fps_num: i32,
    avg_fps_den: i32,
    r_fps_num: i32,
    r_fps_den: i32,
    is_hdr: u8,
    codec_name: [c_char; 64],
    pixel_format: [c_char; 64],
}

const _: () = assert!(std::mem::size_of::<MivioStreamInfo>() == 184);

pub(crate) fn resolve_sar(
    raw_sar_num: i32,
    raw_sar_den: i32,
    rotation_degrees: i32,
) -> (u32, u32, SarStatus) {
    if raw_sar_num > 0 && raw_sar_den > 0 {
        let n = raw_sar_num as u32;
        let d = raw_sar_den as u32;
        if rotation_degrees == 90 || rotation_degrees == 270 {
            (d, n, SarStatus::Explicit)
        } else {
            (n, d, SarStatus::Explicit)
        }
    } else {
        (1, 1, SarStatus::AssumedSquare)
    }
}

type MivioCancelFn = extern "C" fn(*const c_void) -> i32;
type MivioProgressFn = extern "C" fn(u64, f64, *mut c_void);
type MivioFrameFn = extern "C" fn(i64, i32, u32, u32, u8, *const u8, usize, *mut c_void) -> i32;

extern "C" {
    fn mivio_ff_init();
    fn mivio_ff_smoke_check(out_versions: *mut u32);
    fn mivio_ff_open(
        path: *const c_char,
        out_handle: *mut *mut MivioHandle,
        out_info: *mut MivioStreamInfo,
    ) -> i32;
    fn mivio_ff_scan_packets(
        h: *mut MivioHandle,
        cancel_fn: MivioCancelFn,
        cancel_ctx: *const c_void,
        progress_fn: Option<MivioProgressFn>,
        user_data: *mut c_void,
        out_packets: *mut *mut MivioPacketMeta,
        out_count: *mut usize,
    ) -> i32;
    fn mivio_ff_free_packets(packets: *mut MivioPacketMeta);
    fn mivio_ff_decode_from_seek(
        h: *mut MivioHandle,
        seek_pts: i64,
        seek_to_start: i32,
        cancel_fn: MivioCancelFn,
        cancel_ctx: *const c_void,
        frame_fn: MivioFrameFn,
        user_data: *mut c_void,
        out_eof: *mut i32,
    ) -> i32;
    fn mivio_ff_decode_continue(
        h: *mut MivioHandle,
        cancel_fn: MivioCancelFn,
        cancel_ctx: *const c_void,
        frame_fn: MivioFrameFn,
        user_data: *mut c_void,
        out_eof: *mut i32,
    ) -> i32;
    fn mivio_ff_close(h: *mut MivioHandle);
}

pub fn init_ffmpeg() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| unsafe {
        mivio_ff_init();
    });
}

pub fn smoke_check_ffmpeg() -> [u32; 4] {
    init_ffmpeg();
    let mut versions = [0u32; 4];
    unsafe {
        mivio_ff_smoke_check(versions.as_mut_ptr());
    }
    versions
}

pub struct FfmpegDecoder {
    handle: *mut MivioHandle,
    metadata: VideoMetadata,
    time_base: Rational,
    max_decode_buffer_bytes: usize,
    last_decoded_index: Option<usize>,
    stream_eof: bool,
    seek_count: u64,
}

unsafe impl Send for FfmpegDecoder {}

impl Drop for FfmpegDecoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                mivio_ff_close(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

impl FfmpegDecoder {
    pub fn open(path: &Path) -> Result<Self, DecodeError> {
        init_ffmpeg();
        let file = File::open(path).map_err(|e| match e.kind() {
            IoErrorKind::NotFound => DecodeError::FileNotFound(path.display().to_string()),
            _ => DecodeError::PermissionOrLock(e.to_string()),
        })?;
        let meta = file
            .metadata()
            .map_err(|e| DecodeError::PermissionOrLock(e.to_string()))?;
        if meta.len() == 0 {
            return Err(DecodeError::EmptyFile(path.display().to_string()));
        }
        drop(file);

        let raw_str = path
            .to_str()
            .ok_or_else(|| DecodeError::DecodeFailed("Non-UTF-8 file path".to_string()))?;
        let clean_str = strip_windows_verbatim_prefix(raw_str);
        let c_path = CString::new(clean_str.as_ref()).map_err(|_| {
            DecodeError::DecodeFailed("Path contains interior NUL byte".to_string())
        })?;

        let mut handle: *mut MivioHandle = std::ptr::null_mut();
        let mut info = std::mem::MaybeUninit::<MivioStreamInfo>::zeroed();
        let rc = unsafe { mivio_ff_open(c_path.as_ptr(), &mut handle, info.as_mut_ptr()) };
        if rc != 0 || handle.is_null() {
            return Err(match rc {
                -5 => DecodeError::NoVideoStream,
                -6 => DecodeError::UnsupportedCodec("decoder unavailable".to_string()),
                _ => DecodeError::DecodeFailed(format!("FFmpeg open error code {rc}")),
            });
        }
        let info = unsafe { info.assume_init() };
        let time_base = if info.tb_num <= 0 || info.tb_den <= 0 {
            unsafe { mivio_ff_close(handle) };
            return Err(DecodeError::DecodeFailed(
                "Invalid stream time_base".to_string(),
            ));
        } else {
            match Rational::new(i128::from(info.tb_num), i128::from(info.tb_den)) {
                Some(tb) => tb,
                None => {
                    unsafe { mivio_ff_close(handle) };
                    return Err(DecodeError::DecodeFailed(
                        "Invalid stream time_base".to_string(),
                    ));
                }
            }
        };

        let (upright_w, upright_h) = if info.rotation_degrees == 90 || info.rotation_degrees == 270
        {
            (info.height, info.width)
        } else {
            (info.width, info.height)
        };
        let (upright_sar_n, upright_sar_d, sar_status) =
            resolve_sar(info.raw_sar_num, info.raw_sar_den, info.rotation_degrees);

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();

        let metadata = VideoMetadata {
            file_name,
            path: PathBuf::from(clean_str.as_ref()),
            width: upright_w,
            height: upright_h,
            sar_num: upright_sar_n,
            sar_den: upright_sar_d,
            sar_status,
            rotation_degrees: info.rotation_degrees,
            codec_name: c_buf_to_string(&info.codec_name),
            pixel_format: c_buf_to_string(&info.pixel_format),
            avg_frame_rate: rational_from_i32(info.avg_fps_num, info.avg_fps_den),
            r_frame_rate: rational_from_i32(info.r_fps_num, info.r_fps_den),
            is_hdr: info.is_hdr != 0,
        };

        Ok(Self {
            handle,
            metadata,
            time_base,
            max_decode_buffer_bytes: DEFAULT_DECODE_BUFFER_BYTES,
            last_decoded_index: None,
            stream_eof: false,
            seek_count: 0,
        })
    }

    pub fn metadata(&self) -> &VideoMetadata {
        &self.metadata
    }

    pub fn set_max_decode_buffer_bytes(&mut self, bytes: usize) {
        self.max_decode_buffer_bytes = bytes;
    }

    pub fn seek_count(&self) -> u64 {
        self.seek_count
    }
}

struct ProgressBridge<'a> {
    cb: &'a mut dyn FnMut(u64, Option<f32>),
}

extern "C" fn progress_trampoline(scanned: u64, progress: f64, user_data: *mut c_void) {
    if user_data.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let bridge = unsafe { &mut *(user_data as *mut ProgressBridge<'_>) };
        let prog = if progress >= 0.0 {
            Some(progress as f32)
        } else {
            None
        };
        (bridge.cb)(scanned, prog);
    }));
}

struct DecodeCollector<'a> {
    index: &'a FrameIndexTable,
    target_index: usize,
    target_pts: i64,
    rotation_degrees: i32,
    next_cursor: usize,
    allow_nopts_cursor: bool,
    collected: VecDeque<DecodedFrame>,
    collected_bytes: usize,
    max_buffer_bytes: usize,
    reached_target: bool,
    last_matched: Option<usize>,
}

impl DecodeCollector<'_> {
    fn push_bounded(&mut self, frame: DecodedFrame, is_target: bool) {
        let frame_bytes = frame.byte_len();
        if !is_target && frame_bytes > self.max_buffer_bytes {
            return;
        }
        while self.collected_bytes.saturating_add(frame_bytes) > self.max_buffer_bytes {
            let Some(oldest) = self.collected.pop_front() else {
                break;
            };
            self.collected_bytes = self.collected_bytes.saturating_sub(oldest.byte_len());
        }
        self.collected_bytes = self.collected_bytes.saturating_add(frame_bytes);
        self.collected.push_back(frame);
    }
}

extern "C" fn frame_trampoline(
    pts: i64,
    has_pts: i32,
    width: u32,
    height: u32,
    pict_type: u8,
    rgba_ptr: *const u8,
    rgba_len: usize,
    user_data: *mut c_void,
) -> i32 {
    if user_data.is_null() || rgba_ptr.is_null() {
        return -1;
    }
    let res = catch_unwind(AssertUnwindSafe(|| {
        let collector = unsafe { &mut *(user_data as *mut DecodeCollector<'_>) };
        let raw_slice = unsafe { std::slice::from_raw_parts(rgba_ptr, rgba_len) };

        let matched_idx = if has_pts != 0 {
            find_matching_index(collector.index, pts, collector.next_cursor)
        } else if collector.allow_nopts_cursor && collector.next_cursor < collector.index.len() {
            Some(collector.next_cursor)
        } else {
            None
        };

        if let Some(frame_idx) = matched_idx {
            collector.next_cursor = frame_idx + 1;
            collector.allow_nopts_cursor = true;
            collector.last_matched = Some(frame_idx);
            let is_target = frame_idx == collector.target_index;
            let (final_w, final_h, rgba) =
                rotate_rgba_upright(raw_slice, width, height, collector.rotation_degrees);
            let entry_pts = collector
                .index
                .entry(frame_idx)
                .map(|e| e.pts)
                .unwrap_or(pts);
            collector.push_bounded(
                DecodedFrame {
                    index: frame_idx,
                    pts: entry_pts,
                    width: final_w,
                    height: final_h,
                    picture_type: decode_pict_type(pict_type),
                    rgba,
                },
                is_target,
            );
            if is_target {
                collector.reached_target = true;
                return 1;
            }
            if frame_idx > collector.target_index {
                return 1;
            }
        } else if has_pts != 0 && pts > collector.target_pts {
            return 1;
        }
        0
    }));
    res.unwrap_or(-1)
}

impl FrameDecoder for FfmpegDecoder {
    fn scan_index(
        &mut self,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(u64, Option<f32>),
    ) -> Result<(VideoMetadata, FrameIndexTable), DecodeError> {
        self.last_decoded_index = None;
        self.stream_eof = false;
        let mut raw_ptr: *mut MivioPacketMeta = std::ptr::null_mut();
        let mut count: usize = 0;
        let mut bridge = ProgressBridge { cb: on_progress };
        let cancel_ctx = (cancel as *const AtomicBool).cast::<c_void>();
        let rc = unsafe {
            mivio_ff_scan_packets(
                self.handle,
                cancel_trampoline,
                cancel_ctx,
                Some(progress_trampoline),
                (&mut bridge as *mut ProgressBridge<'_>).cast::<c_void>(),
                &mut raw_ptr,
                &mut count,
            )
        };
        if rc == -99 {
            return Err(DecodeError::Cancelled);
        }
        if rc != 0 {
            return Err(DecodeError::DecodeFailed(format!(
                "FFmpeg packet scan error code {rc}"
            )));
        }

        let packets: Vec<RawPacketMeta> = if raw_ptr.is_null() || count == 0 {
            Vec::new()
        } else {
            let slice = unsafe { std::slice::from_raw_parts(raw_ptr, count) };
            slice
                .iter()
                .map(|p| RawPacketMeta {
                    pts: (p.has_pts != 0).then_some(p.pts),
                    dts: (p.has_dts != 0).then_some(p.dts),
                    duration: (p.has_duration != 0).then_some(p.duration),
                    is_keyframe: p.is_keyframe != 0,
                    pkt_pos: (p.pkt_pos >= 0).then_some(p.pkt_pos),
                    pkt_size: p.pkt_size,
                })
                .collect()
        };

        if !raw_ptr.is_null() {
            unsafe {
                mivio_ff_free_packets(raw_ptr);
            }
        }

        let table = FrameIndexTable::from_packets(self.time_base, &packets)
            .ok_or(DecodeError::EmptyVideoStream)?;
        Ok((self.metadata.clone(), table))
    }

    fn decode_range(
        &mut self,
        keyframe_index: usize,
        target_index: usize,
        index: &FrameIndexTable,
        cancel: &AtomicBool,
    ) -> Result<Vec<DecodedFrame>, DecodeError> {
        let target_entry = index
            .entry(target_index)
            .ok_or_else(|| DecodeError::DecodeFailed("Target frame out of bounds".to_string()))?;

        if !self.stream_eof {
            if let Some(last_idx) = self.last_decoded_index {
                let gap = target_index.saturating_sub(last_idx);
                if target_index > last_idx && gap <= MAX_CONTINUE_FORWARD_GAP {
                    if cancel.load(Ordering::Acquire) {
                        return Err(DecodeError::Cancelled);
                    }
                    let mut collector = DecodeCollector {
                        index,
                        target_index,
                        target_pts: target_entry.pts,
                        rotation_degrees: self.metadata.rotation_degrees,
                        next_cursor: last_idx + 1,
                        allow_nopts_cursor: true,
                        collected: VecDeque::new(),
                        collected_bytes: 0,
                        max_buffer_bytes: self.max_decode_buffer_bytes,
                        reached_target: false,
                        last_matched: None,
                    };
                    let mut hit_eof: i32 = 0;
                    let cancel_ctx = (cancel as *const AtomicBool).cast::<c_void>();
                    let rc = unsafe {
                        mivio_ff_decode_continue(
                            self.handle,
                            cancel_trampoline,
                            cancel_ctx,
                            frame_trampoline,
                            (&mut collector as *mut DecodeCollector<'_>).cast::<c_void>(),
                            &mut hit_eof,
                        )
                    };
                    if rc == -99 {
                        self.last_decoded_index = None;
                        return Err(DecodeError::Cancelled);
                    }
                    self.stream_eof = hit_eof != 0;
                    if rc == 0 && collector.reached_target {
                        self.last_decoded_index = collector.last_matched;
                        return Ok(collector.collected.into_iter().collect());
                    }
                    self.last_decoded_index = None;
                }
            }
        }

        let mut attempt_kf = keyframe_index.min(target_index);
        for attempt in 0..3 {
            if cancel.load(Ordering::Acquire) {
                return Err(DecodeError::Cancelled);
            }
            let seek_entry = index.entry(attempt_kf).ok_or_else(|| {
                DecodeError::DecodeFailed("Keyframe index out of bounds".to_string())
            })?;
            let seek_mode = match attempt {
                0 => {
                    if attempt_kf == 0 {
                        SEEK_MODE_FILE
                    } else {
                        SEEK_MODE_KEYFRAME
                    }
                }
                1 => SEEK_MODE_FILE,
                _ => SEEK_MODE_BYTE_START,
            };

            let mut collector = DecodeCollector {
                index,
                target_index,
                target_pts: target_entry.pts,
                rotation_degrees: self.metadata.rotation_degrees,
                next_cursor: attempt_kf,
                allow_nopts_cursor: attempt_kf == 0,
                collected: VecDeque::new(),
                collected_bytes: 0,
                max_buffer_bytes: self.max_decode_buffer_bytes,
                reached_target: false,
                last_matched: None,
            };

            let mut hit_eof: i32 = 0;
            let cancel_ctx = (cancel as *const AtomicBool).cast::<c_void>();
            self.seek_count += 1;
            let rc = unsafe {
                mivio_ff_decode_from_seek(
                    self.handle,
                    seek_entry.pts,
                    seek_mode,
                    cancel_trampoline,
                    cancel_ctx,
                    frame_trampoline,
                    (&mut collector as *mut DecodeCollector<'_>).cast::<c_void>(),
                    &mut hit_eof,
                )
            };

            if rc == -99 {
                self.last_decoded_index = None;
                return Err(DecodeError::Cancelled);
            }
            if rc < 0 {
                self.last_decoded_index = None;
                return Err(DecodeError::DecodeFailed(format!(
                    "FFmpeg decode error code {rc}"
                )));
            }
            self.stream_eof = hit_eof != 0;
            if collector.reached_target {
                self.last_decoded_index = collector.last_matched;
                return Ok(collector.collected.into_iter().collect());
            }
            if attempt == 2 && !collector.collected.is_empty() {
                self.last_decoded_index = collector.last_matched;
                return Ok(collector.collected.into_iter().collect());
            }
            self.last_decoded_index = None;
            attempt_kf = if attempt == 0 && attempt_kf > 0 {
                index.nearest_keyframe_at_or_before(attempt_kf.saturating_sub(1))
            } else {
                0
            };
        }

        Err(DecodeError::DecodeFailed(format!(
            "Failed to decode target frame #{target_index}"
        )))
    }
}

fn find_matching_index(index: &FrameIndexTable, pts: i64, start_cursor: usize) -> Option<usize> {
    let entries = index.entries();
    let mut pos = entries.partition_point(|e| e.pts < pts);
    if pos < start_cursor {
        pos = start_cursor;
    }
    if pos < entries.len() && entries[pos].pts == pts {
        return Some(pos);
    }
    let tol = index
        .nominal_delta_ticks()
        .filter(|&d| d > 0)
        .map(|d| (d / 2).max(1))
        .unwrap_or(1);
    let mut best: Option<(usize, i128)> = None;
    let lo = pos.saturating_sub(1).max(start_cursor);
    let hi = (pos + 1).min(entries.len());
    for (idx, entry) in entries.iter().enumerate().take(hi).skip(lo) {
        let diff = (i128::from(entry.pts) - i128::from(pts)).abs();
        if diff <= i128::from(tol) && best.is_none_or(|(_, b)| diff < b) {
            best = Some((idx, diff));
        }
    }
    best.map(|(idx, _)| idx)
}

fn decode_pict_type(code: u8) -> PictureType {
    match code {
        1 => PictureType::I,
        2 => PictureType::P,
        3 => PictureType::B,
        _ => PictureType::Unknown,
    }
}

fn rational_from_i32(num: i32, den: i32) -> Option<Rational> {
    if num > 0 && den > 0 {
        Rational::new(i128::from(num), i128::from(den))
    } else {
        None
    }
}

fn c_buf_to_string(buf: &[c_char; 64]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

extern "C" fn cancel_trampoline(cancel_ctx: *const c_void) -> i32 {
    if cancel_ctx.is_null() {
        return 0;
    }
    let res = catch_unwind(AssertUnwindSafe(|| {
        let flag = unsafe { &*(cancel_ctx.cast::<AtomicBool>()) };
        i32::from(flag.load(Ordering::Acquire))
    }));
    res.unwrap_or(1)
}

pub fn strip_windows_verbatim_prefix(path: &str) -> Cow<'_, str> {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        let candidate = format!(r"\\{rest}");
        if candidate.chars().count() <= WINDOWS_MAX_PATH_WITHOUT_PREFIX {
            Cow::Owned(candidate)
        } else {
            Cow::Borrowed(path)
        }
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        if rest.chars().count() <= WINDOWS_MAX_PATH_WITHOUT_PREFIX {
            Cow::Borrowed(rest)
        } else {
            Cow::Borrowed(path)
        }
    } else {
        Cow::Borrowed(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_windows_verbatim_prefix_cleanly_and_preserves_long_paths() {
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\C:\videos\clip.mp4").as_ref(),
            r"C:\videos\clip.mp4"
        );
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\UNC\server\share\clip.mp4").as_ref(),
            r"\\server\share\clip.mp4"
        );
        assert_eq!(
            strip_windows_verbatim_prefix("/tmp/a.mp4").as_ref(),
            "/tmp/a.mp4"
        );
        let long_path = format!(r"\\?\C:\{}\clip.mp4", "a".repeat(260));
        assert_eq!(
            strip_windows_verbatim_prefix(&long_path).as_ref(),
            long_path.as_str()
        );
    }

    #[test]
    fn find_matching_index_handles_exact_and_near_pts_tolerance() {
        let tb = Rational::new(1, 1000).unwrap();
        let packets: Vec<RawPacketMeta> = [0, 33, 66, 100]
            .iter()
            .enumerate()
            .map(|(i, &pts)| RawPacketMeta {
                pts: Some(pts),
                dts: Some(pts),
                duration: Some(33),
                is_keyframe: i == 0,
                pkt_pos: Some(0),
                pkt_size: 100,
            })
            .collect();
        let table = FrameIndexTable::from_packets(tb, &packets).unwrap();
        assert_eq!(find_matching_index(&table, 33, 0), Some(1));
        assert_eq!(find_matching_index(&table, 35, 1), Some(1));
        assert_eq!(find_matching_index(&table, 64, 2), Some(2));
        assert_eq!(find_matching_index(&table, 250, 0), None);
    }

    #[test]
    fn bounded_collector_evicts_old_intermediates_and_keeps_target() {
        let tb = Rational::new(1, 1000).unwrap();
        let packets: Vec<RawPacketMeta> = (0..5)
            .map(|i| RawPacketMeta {
                pts: Some(i * 33),
                dts: Some(i * 33),
                duration: Some(33),
                is_keyframe: i == 0,
                pkt_pos: Some(0),
                pkt_size: 100,
            })
            .collect();
        let table = FrameIndexTable::from_packets(tb, &packets).unwrap();
        let mut collector = DecodeCollector {
            index: &table,
            target_index: 4,
            target_pts: 132,
            rotation_degrees: 0,
            next_cursor: 0,
            allow_nopts_cursor: true,
            collected: VecDeque::new(),
            collected_bytes: 0,
            max_buffer_bytes: 128,
            reached_target: false,
            last_matched: None,
        };
        for i in 0..5 {
            collector.push_bounded(
                DecodedFrame {
                    index: i,
                    pts: i as i64 * 33,
                    width: 4,
                    height: 4,
                    picture_type: PictureType::P,
                    rgba: vec![i as u8; 64],
                },
                i == 4,
            );
        }
        assert!(collector.collected_bytes <= 128);
        let indices: Vec<usize> = collector.collected.iter().map(|f| f.index).collect();
        assert_eq!(indices, vec![3, 4]);
    }

    #[test]
    fn resolve_sar_marks_invalid_values_assumed_square_and_swaps_rotated_explicit() {
        assert_eq!(resolve_sar(1, 1, 0), (1, 1, SarStatus::Explicit));
        assert_eq!(resolve_sar(4, 3, 90), (3, 4, SarStatus::Explicit));
        assert_eq!(resolve_sar(4, 3, 270), (3, 4, SarStatus::Explicit));
        assert_eq!(resolve_sar(4, 3, 180), (4, 3, SarStatus::Explicit));
        assert_eq!(resolve_sar(0, 1, 0), (1, 1, SarStatus::AssumedSquare));
        assert_eq!(resolve_sar(0, 0, 90), (1, 1, SarStatus::AssumedSquare));
        assert_eq!(resolve_sar(-1, 2, 0), (1, 1, SarStatus::AssumedSquare));
        assert_eq!(resolve_sar(2, -1, 0), (1, 1, SarStatus::AssumedSquare));
    }
}
