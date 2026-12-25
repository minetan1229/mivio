use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const MAX_LOG_LINES: usize = 200;

static DEBUG_ENABLED: AtomicBool = AtomicBool::new(false);
static START_INSTANT: OnceLock<Instant> = OnceLock::new();
static LOG_BUFFER: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();

fn start_instant() -> Instant {
    *START_INSTANT.get_or_init(Instant::now)
}

fn log_buffer() -> &'static Mutex<VecDeque<String>> {
    LOG_BUFFER.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_LOG_LINES)))
}

pub fn enable_debug_mode() {
    let _ = start_instant();
    DEBUG_ENABLED.store(true, Ordering::Release);
}

pub fn is_debug_enabled() -> bool {
    DEBUG_ENABLED.load(Ordering::Acquire)
}

pub fn log_file_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("mivio").join("debug.log");
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            return PathBuf::from(xdg).join("mivio").join("debug.log");
        }
    }
    std::env::temp_dir().join("mivio-debug.log")
}

pub fn log_line(tag: &str, msg: &str) {
    let elapsed_ms = start_instant().elapsed().as_millis();
    let line = format!("[+{elapsed_ms:>6}ms] [{tag}] {msg}");
    if let Ok(mut buf) = log_buffer().lock() {
        if buf.len() >= MAX_LOG_LINES {
            buf.pop_front();
        }
        buf.push_back(line.clone());
    }
    if is_debug_enabled() {
        eprintln!("[mivio-debug] {line}");
        let path = log_file_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }
}

pub fn recent_lines() -> Vec<String> {
    match log_buffer().lock() {
        Ok(buf) => buf.iter().cloned().collect(),
        Err(_) => Vec::new(),
    }
}
