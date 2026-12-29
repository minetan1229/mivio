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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiLanguage {
    #[default]
    En,
    Ja,
}

impl UiLanguage {
    pub const fn toggle(self) -> Self {
        match self {
            Self::En => Self::Ja,
            Self::Ja => Self::En,
        }
    }

    pub const fn button_label(self) -> &'static str {
        match self {
            Self::En => "EN",
            Self::Ja => "日本語",
        }
    }

    pub const fn is_ja(self) -> bool {
        matches!(self, Self::Ja)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedPrefs {
    pub last_folder: Option<PathBuf>,
    pub recent_files: Vec<PathBuf>,
    pub hud_visible: bool,
    pub language: UiLanguage,
}

impl Default for PersistedPrefs {
    fn default() -> Self {
        Self {
            last_folder: None,
            recent_files: Vec::new(),
            hud_visible: true,
            language: UiLanguage::En,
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

    fn pick_export_bundle_path(
        &mut self,
        initial_dir: Option<&Path>,
        default_stem: &str,
    ) -> Option<(PathBuf, mivio_core::ports::TableFormat)> {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("TSV Table + JSON Sidecar", &["tsv"])
            .add_filter("CSV Table + JSON Sidecar", &["csv"])
            .set_file_name(format!("{default_stem}.tsv"));
        if let Some(dir) = initial_dir {
            if dir.exists() {
                dialog = dialog.set_directory(dir);
            }
        }
        let path = dialog.save_file()?;
        let format = match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("csv") => mivio_core::ports::TableFormat::Csv,
            _ => mivio_core::ports::TableFormat::Tsv,
        };
        Some((path, format))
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
            ("cjk_yugothic_r", r"C:\Windows\Fonts\YuGothR.ttc"),
            ("cjk_yugothic_m", r"C:\Windows\Fonts\YuGothM.ttc"),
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

#[cfg(target_os = "windows")]
mod win_dwm_chrome {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWCP_ROUND: u32 = 2;
    const BORDER_COLORREF: u32 = 0x0036_2B27;

    static APPLIED: AtomicBool = AtomicBool::new(false);

    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumThreadWindows(
            dw_thread_id: u32,
            lpfn: unsafe extern "system" fn(isize, isize) -> i32,
            lparam: isize,
        ) -> i32;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    unsafe extern "system" fn apply_to_hwnd(hwnd: isize, _lparam: isize) -> i32 {
        let pref = DWMWCP_ROUND;
        let hr = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
        if hr == 0 {
            let border = BORDER_COLORREF;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&border as *const u32).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
            );
            APPLIED.store(true, Ordering::Release);
        }
        1
    }

    pub fn apply() -> bool {
        if APPLIED.load(Ordering::Acquire) {
            return true;
        }
        unsafe {
            let tid = GetCurrentThreadId();
            EnumThreadWindows(tid, apply_to_hwnd, 0);
        }
        APPLIED.load(Ordering::Acquire)
    }

    pub fn is_active() -> bool {
        APPLIED.load(Ordering::Acquire)
    }
}

pub fn apply_windows_rounded_corners() -> bool {
    #[cfg(target_os = "windows")]
    {
        win_dwm_chrome::apply()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub fn has_native_rounded_border() -> bool {
    #[cfg(target_os = "windows")]
    {
        win_dwm_chrome::is_active()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub fn normalize_nfc(input: &str) -> String {
    let normalizer = icu_normalizer::ComposingNormalizer::new_nfc();
    normalizer.normalize(input).into_owned()
}

pub fn compute_bytes_sha256(bytes: &[u8]) -> String {
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn compute_file_sha256(
    path: &Path,
    cancel_token: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    use sha2::Digest;
    use std::io::Read;
    use std::sync::atomic::Ordering;

    let mut file = File::open(path).map_err(|e| format!("Failed to open file for SHA-256: {e}"))?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if cancel_token.load(Ordering::Acquire) {
            return Err("SHA-256 calculation cancelled".to_string());
        }
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read file for SHA-256: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

fn stage_temp_file(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("export");
    let pid = std::process::id();

    let mut tmp_path = None;
    let mut file = None;
    for _ in 0..32 {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.mivio_tmp_{pid}_{seq}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(f) => {
                tmp_path = Some(candidate);
                file = Some(f);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Failed to create temporary export file: {e}")),
        }
    }
    let (Some(tmp_path), Some(mut f)) = (tmp_path, file) else {
        return Err("Failed to allocate unique temporary export file".to_string());
    };
    let write_res = f
        .write_all(bytes)
        .map_err(|e| format!("Failed to write export data: {e}"))
        .and_then(|()| {
            f.sync_all()
                .map_err(|e| format!("Failed to flush export file: {e}"))
        });
    drop(f);
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(tmp_path)
}

pub fn write_atomic_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp_path = stage_temp_file(path, bytes)?;
    if let Err(e) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Failed to finalize export file: {e}"));
    }
    Ok(())
}

pub fn write_atomic_pair(
    first_path: &Path,
    first_bytes: &[u8],
    second_path: &Path,
    second_bytes: &[u8],
) -> Result<(), String> {
    let first_tmp = stage_temp_file(first_path, first_bytes)?;
    let second_tmp = match stage_temp_file(second_path, second_bytes) {
        Ok(p) => p,
        Err(err) => {
            let _ = std::fs::remove_file(&first_tmp);
            return Err(err);
        }
    };
    if let Err(e) = std::fs::rename(&first_tmp, first_path) {
        let _ = std::fs::remove_file(&first_tmp);
        let _ = std::fs::remove_file(&second_tmp);
        return Err(format!("Failed to finalize {}: {e}", first_path.display()));
    }
    if let Err(e) = std::fs::rename(&second_tmp, second_path) {
        let _ = std::fs::remove_file(&second_tmp);
        return Err(format!(
            "Partial export: wrote {} but failed to finalize {}: {e}",
            first_path.display(),
            second_path.display()
        ));
    }
    Ok(())
}
