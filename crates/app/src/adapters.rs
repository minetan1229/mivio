use std::borrow::Cow;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mivio_core::cache::DecodedFrame;
use mivio_core::ports::{ClipboardPort, ClockSource, FileDialogPort};
use serde::{Deserialize, Serialize};

pub const MAX_RECENT_FILES: usize = 8;
const CLIPBOARD_MAX_RETRIES: usize = 5;
const CLIPBOARD_RETRY_DELAY_MS: u64 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedPrefs {
    pub last_folder: Option<PathBuf>,
    pub recent_files: Vec<PathBuf>,
    pub hud_visible: bool,
}

impl Default for PersistedPrefs {
    fn default() -> Self {
        Self {
            last_folder: None,
            recent_files: Vec::new(),
            hud_visible: true,
        }
    }
}

impl PersistedPrefs {
    pub fn record_opened_file(&mut self, path: &Path) {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                self.last_folder = Some(parent.to_path_buf());
            }
        }
        self.recent_files.retain(|p| p != path);
        self.recent_files.insert(0, path.to_path_buf());
        self.recent_files.truncate(MAX_RECENT_FILES);
    }

    pub fn remove_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
    }
}

pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl ClockSource for SystemClock {
    fn now_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }

    fn now_utc_secs(&self) -> u64 {
        current_utc_secs()
    }
}

pub fn current_utc_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct OsClipboard;

impl OsClipboard {
    fn with_retry<F>(mut op: F) -> Result<(), String>
    where
        F: FnMut(&mut arboard::Clipboard) -> Result<(), arboard::Error>,
    {
        let mut last_err = String::new();
        for attempt in 0..CLIPBOARD_MAX_RETRIES {
            match arboard::Clipboard::new().and_then(|mut cb| op(&mut cb)) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_err = e.to_string();
                    if attempt + 1 < CLIPBOARD_MAX_RETRIES {
                        std::thread::sleep(Duration::from_millis(CLIPBOARD_RETRY_DELAY_MS));
                    }
                }
            }
        }
        Err(format!("Clipboard unavailable: {last_err}"))
    }
}

impl ClipboardPort for OsClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), String> {
        let owned = text.to_string();
        Self::with_retry(|cb| cb.set_text(owned.clone()))
    }

    fn set_image_rgba(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
        let mut opaque = rgba.to_vec();
        for px in opaque.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Self::with_retry(|cb| {
            let img = arboard::ImageData {
                width: width as usize,
                height: height as usize,
                bytes: Cow::Borrowed(&opaque),
            };
            cb.set_image(img)
        })
    }
}

pub struct OsFileDialog;

impl FileDialogPort for OsFileDialog {
    fn pick_video_file(&mut self, initial_dir: Option<&Path>) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new().add_filter(
            "Video Files",
            &["mp4", "mkv", "mov", "avi", "webm", "ts", "m2ts", "m4v"],
        );
        if let Some(dir) = initial_dir {
            if dir.exists() {
                dialog = dialog.set_directory(dir);
            }
        }
        dialog.pick_file()
    }

    fn pick_save_png_path(
        &mut self,
        initial_dir: Option<&Path>,
        default_name: &str,
    ) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("PNG Image", &["png"])
            .set_file_name(default_name);
        if let Some(dir) = initial_dir {
            if dir.exists() {
                dialog = dialog.set_directory(dir);
            }
        }
        dialog.save_file()
    }

    fn pick_save_json_path(
        &mut self,
        initial_dir: Option<&Path>,
        default_name: &str,
    ) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("JSON Sidecar", &["json"])
            .set_file_name(default_name);
        if let Some(dir) = initial_dir {
            if dir.exists() {
                dialog = dialog.set_directory(dir);
            }
        }
        dialog.save_file()
    }
}

pub fn save_text_file(path: &Path, content: &str) -> Result<(), String> {
    std::fs::write(path, content).map_err(|e| format!("Failed to save file: {e}"))
}

pub fn save_frame_png(path: &Path, frame: &DecodedFrame) -> Result<(), String> {
    let file = File::create(path).map_err(|e| format!("Failed to create PNG: {e}"))?;
    let mut encoder = png::Encoder::new(file, frame.width, frame.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("Failed to write PNG header: {e}"))?;
    writer
        .write_image_data(&frame.rgba)
        .map_err(|e| format!("Failed to write PNG pixels: {e}"))
}

pub fn load_system_cjk_font() -> Option<(String, Vec<u8>)> {
    let candidates: &[(&str, &str)] = if cfg!(target_os = "windows") {
        &[
            ("cjk_yugothic_m", r"C:\Windows\Fonts\YuGothM.ttc"),
            ("cjk_yugothic_r", r"C:\Windows\Fonts\YuGothR.ttc"),
            ("cjk_meiryo", r"C:\Windows\Fonts\meiryo.ttc"),
            ("cjk_msgothic", r"C:\Windows\Fonts\msgothic.ttc"),
        ]
    } else {
        &[
            (
                "cjk_noto_jp",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            ),
            (
                "cjk_noto_cjk",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            ),
        ]
    };

    for &(name, path) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            return Some((name.to_string(), bytes));
        }
    }
    None
}

#[cfg(target_os = "windows")]
mod win_instance_lock {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicIsize, Ordering};

    static INSTANCE_MUTEX: AtomicIsize = AtomicIsize::new(0);

    extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *const c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> isize;
        fn CloseHandle(h_object: isize) -> i32;
    }

    pub fn acquire() {
        if INSTANCE_MUTEX.load(Ordering::Acquire) != 0 {
            return;
        }
        let name: Vec<u16> = "mivio_app_mutex"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle != 0 {
            let prev = INSTANCE_MUTEX.swap(handle, Ordering::AcqRel);
            if prev != 0 {
                unsafe {
                    CloseHandle(prev);
                }
            }
        }
    }

    pub fn release() {
        let handle = INSTANCE_MUTEX.swap(0, Ordering::AcqRel);
        if handle != 0 {
            unsafe {
                CloseHandle(handle);
            }
        }
    }
}

pub fn acquire_instance_mutex() {
    #[cfg(target_os = "windows")]
    win_instance_lock::acquire();
}

pub fn release_instance_mutex() {
    #[cfg(target_os = "windows")]
    win_instance_lock::release();
}

#[cfg(target_os = "windows")]
mod win_system_memory {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }

    pub fn total_ram_bytes() -> Option<u64> {
        let mut status = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        if ok != 0 && status.ull_total_phys > 0 {
            Some(status.ull_total_phys)
        } else {
            None
        }
    }
}

#[cfg(target_os = "linux")]
fn detect_total_system_ram_bytes() -> Option<u64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kib: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return kib.checked_mul(1024);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn detect_total_system_ram_bytes() -> Option<u64> {
    win_system_memory::total_ram_bytes()
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn detect_total_system_ram_bytes() -> Option<u64> {
    None
}

pub fn detect_auto_cache_budget_bytes() -> usize {
    mivio_core::cache::compute_auto_cache_budget(detect_total_system_ram_bytes())
}
