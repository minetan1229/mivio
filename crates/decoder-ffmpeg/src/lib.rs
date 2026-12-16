use std::borrow::Cow;
pub mod rotate;

use std::ffi::{c_char, c_void, CStr, CString};
use std::fs::File;
use std::io::ErrorKind as IoErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use mivio_core::cache::DecodedFrame;
use mivio_core::index::{FrameIndexTable, PictureType, RawPacketMeta};
use mivio_core::ports::{DecodeError, FrameDecoder, VideoMetadata};
use mivio_core::time::Rational;

use crate::rotate::rotate_rgba_upright;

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
    rotation_degrees: i32,
    tb_num: i32,
    tb_den: i32,
    avg_fps_num: i32,
    avg_fps_den: i32,
    r_fps_num: i32,
    r_fps_den: i32,
    codec_name: [c_char; 64],
    pixel_format: [c_char; 64],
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

        let (upright_w, upright_h, upright_sar_n, upright_sar_d) =
            if info.rotation_degrees == 90 || info.rotation_degrees == 270 {
                (info.height, info.width, info.sar_den, info.sar_num)
            } else {
                (info.width, info.height, info.sar_num, info.sar_den)
            };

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
            sar_num: upright_sar_n.max(1),
            sar_den: upright_sar_d.max(1),
            rotation_degrees: info.rotation_degrees,
            codec_name: c_buf_to_string(&info.codec_name),
            pixel_format: c_buf_to_string(&info.pixel_format),
            avg_frame_rate: rational_from_i32(info.avg_fps_num, info.avg_fps_den),
            r_frame_rate: rational_from_i32(info.r_fps_num, info.r_fps_den),
        };

        Ok(Self {
            handle,
            metadata,
            time_base,
        })
    }

    pub fn metadata(&self) -> &VideoMetadata {
        &self.metadata
    }
}

struct ProgressBridge<'a> {
    cb: &'a mut dyn FnMut(u64, Option<f32>),
}

extern "C" fn progress_trampoline(scanned: u64, progress: f64, user_data: *mut c_void) {
    if user_data.is_null() {
        return;
    }
    let bridge = unsafe { &mut *(user_data as *mut ProgressBridge<'_>) };
    let prog = if progress >= 0.0 {
        Some(progress as f32)
    } else {
        None
    };
    (bridge.cb)(scanned, prog);
}

struct DecodeCollector<'a> {
    index: &'a FrameIndexTable,
    target_index: usize,
    target_pts: i64,
    rotation_degrees: i32,
    next_cursor: usize,
    collected: Vec<DecodedFrame>,
    reached_target: bool,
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
    let collector = unsafe { &mut *(user_data as *mut DecodeCollector<'_>) };
    let raw_slice = unsafe { std::slice::from_raw_parts(rgba_ptr, rgba_len) };

    let matched_idx = if has_pts != 0 {
        find_matching_index(collector.index, pts, collector.next_cursor)
    } else if collector.next_cursor < collector.index.len() {
        Some(collector.next_cursor)
    } else {
        None
    };

    if let Some(frame_idx) = matched_idx {
        collector.next_cursor = frame_idx + 1;
        let (final_w, final_h, rgba) =
            rotate_rgba_upright(raw_slice, width, height, collector.rotation_degrees);
        let entry_pts = collector
            .index
            .entry(frame_idx)
            .map(|e| e.pts)
            .unwrap_or(pts);
        collector.collected.push(DecodedFrame {
            index: frame_idx,
            pts: entry_pts,
            width: final_w,
            height: final_h,
            picture_type: decode_pict_type(pict_type),
            rgba,
        });
        if frame_idx == collector.target_index {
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
}

impl FrameDecoder for FfmpegDecoder {
    fn scan_index(
        &mut self,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(u64, Option<f32>),
    ) -> Result<(VideoMetadata, FrameIndexTable), DecodeError> {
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

        let mut attempt_kf = keyframe_index.min(target_index);
        for attempt in 0..3 {
            if cancel.load(Ordering::Acquire) {
                return Err(DecodeError::Cancelled);
            }
            let seek_entry = index.entry(attempt_kf).ok_or_else(|| {
                DecodeError::DecodeFailed("Keyframe index out of bounds".to_string())
            })?;
            let seek_to_start = match attempt {
                0 => i32::from(attempt_kf == 0),
                1 => 1,
                _ => 2,
            };

            let mut collector = DecodeCollector {
                index,
                target_index,
                target_pts: target_entry.pts,
                rotation_degrees: self.metadata.rotation_degrees,
                next_cursor: 0,
                collected: Vec::new(),
                reached_target: false,
            };

            let cancel_ctx = (cancel as *const AtomicBool).cast::<c_void>();
            let rc = unsafe {
                mivio_ff_decode_from_seek(
                    self.handle,
                    seek_entry.pts,
                    seek_to_start,
                    cancel_trampoline,
                    cancel_ctx,
                    frame_trampoline,
                    (&mut collector as *mut DecodeCollector<'_>).cast::<c_void>(),
                )
            };

            if rc == -99 {
                return Err(DecodeError::Cancelled);
            }
            if rc < 0 {
                return Err(DecodeError::DecodeFailed(format!(
                    "FFmpeg decode error code {rc}"
                )));
            }
            if collector.reached_target {
                return Ok(collector.collected);
            }
            if attempt == 2 && !collector.collected.is_empty() {
                return Ok(collector.collected);
            }
            attempt_kf = 0;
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
    None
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
    let flag = unsafe { &*(cancel_ctx.cast::<AtomicBool>()) };
    i32::from(flag.load(Ordering::Acquire))
}

pub fn strip_windows_verbatim_prefix(path: &str) -> Cow<'_, str> {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        Cow::Owned(format!(r"\\{rest}"))
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        Cow::Borrowed(rest)
    } else {
        Cow::Borrowed(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_windows_verbatim_prefix_cleanly() {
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
    }
}
