use std::path::PathBuf;
use std::sync::atomic::Ordering;

use eframe::egui;
use mivio_core::ports::ClockSource;
use mivio_decoder_ffmpeg::smoke_check_ffmpeg;

use crate::adapters::{OsClipboard, OsFileDialog, PersistedPrefs, SystemClock};
use crate::debug_log;
use crate::ui::MivioUi;
use crate::worker::WorkerHandle;

const PREFS_STORAGE_KEY: &str = "mivio_prefs_v1";

struct MivioApp {
    ui: MivioUi,
    worker: WorkerHandle,
    clock: SystemClock,
    clipboard: OsClipboard,
    dialog: OsFileDialog,
}

impl MivioApp {
    fn new(cc: &eframe::CreationContext<'_>, cli_path: Option<PathBuf>, debug_mode: bool) -> Self {
        let prefs: PersistedPrefs = cc
            .storage
            .and_then(|s| eframe::get_value(s, PREFS_STORAGE_KEY))
            .unwrap_or_default();
        let clock = SystemClock::new();
        let now_ms = clock.now_ms();
        let worker = WorkerHandle::spawn(cc.egui_ctx.clone());
        crate::theme::apply_theme(&cc.egui_ctx);
        let cache_budget = crate::adapters::detect_auto_cache_budget_bytes();
        debug_log::log_line(
            "boot",
            &format!(
                "version=v{} debug={} cache_budget_mib={}",
                env!("CARGO_PKG_VERSION"),
                debug_mode,
                cache_budget / (1024 * 1024)
            ),
        );
        let mut ui = MivioUi::new_with_cache_budget(now_ms, cli_path, prefs, cache_budget);
        ui.debug_mode = debug_mode;
        ui.update_check_in_progress = true;
        Self {
            ui,
            worker,
            clock,
            clipboard: OsClipboard,
            dialog: OsFileDialog,
        }
    }
}

impl eframe::App for MivioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::adapters::apply_windows_rounded_corners();
        let now_ms = self.clock.now_ms();
        let events = self.worker.drain_events();
        let actions = self
            .ui
            .update(ctx, now_ms, events, &mut self.clipboard, &mut self.dialog);
        for action in actions {
            self.worker.dispatch(action);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, PREFS_STORAGE_KEY, &self.ui.prefs);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.ui.state.cancel_token.store(true, Ordering::Release);
        crate::adapters::release_instance_mutex();
    }
}

pub fn run_app(default_debug: bool) -> eframe::Result<()> {
    let mut debug_mode = default_debug;
    let mut check_update_only = false;
    let mut cli_path: Option<PathBuf> = None;

    for raw in std::env::args_os().skip(1) {
        if let Some(arg) = raw.to_str() {
            match arg {
                "--version" | "-V" => {
                    println!("mivio {}", env!("CARGO_PKG_VERSION"));
                    return Ok(());
                }
                "--check-ffmpeg" => {
                    let versions = smoke_check_ffmpeg();
                    println!(
                        "ok avformat={} avcodec={} avutil={} swscale={}",
                        versions[0], versions[1], versions[2], versions[3]
                    );
                    return Ok(());
                }
                "--check-update" => {
                    check_update_only = true;
                    debug_mode = true;
                }
                "--debug" => {
                    debug_mode = true;
                }
                _ if !arg.starts_with('-') && cli_path.is_none() => {
                    cli_path = Some(PathBuf::from(raw));
                }
                _ => {}
            }
        } else if cli_path.is_none() {
            cli_path = Some(PathBuf::from(raw));
        }
    }

    if debug_mode {
        debug_log::enable_debug_mode();
        debug_log::log_line(
            "boot",
            &format!(
                "debug mode active log_file={}",
                debug_log::log_file_path().display()
            ),
        );
    }

    if check_update_only {
        let status = crate::updater::check_latest_release_detailed(env!("CARGO_PKG_VERSION"));
        println!("current_version: v{}", status.current_version);
        println!("api_url: {}", status.api_url);
        println!("tls_backend: {}", status.tls_backend);
        println!(
            "http_status: {}",
            status
                .http_status
                .map(|c| c.to_string())
                .unwrap_or_else(|| "none".to_string())
        );
        println!("elapsed_ms: {}", status.elapsed_ms);
        println!(
            "latest_tag: {}",
            status.latest_tag.as_deref().unwrap_or("none")
        );
        println!(
            "update_available: {}",
            status
                .available
                .as_ref()
                .map(|i| i.tag.as_str())
                .unwrap_or("no")
        );
        if let Some(err) = &status.error {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    crate::adapters::acquire_instance_mutex();
    let (icon_w, icon_h, icon_rgba) = crate::theme::app_icon_rgba();
    let window_title = if debug_mode { "mivio (Debug)" } else { "mivio" };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(window_title)
            .with_decorations(false)
            .with_icon(egui::IconData {
                rgba: icon_rgba,
                width: icon_w,
                height: icon_h,
            })
            .with_inner_size([1280.0, 760.0])
            .with_min_inner_size([640.0, 420.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        window_title,
        options,
        Box::new(move |cc| Ok(Box::new(MivioApp::new(cc, cli_path.clone(), debug_mode)))),
    )
}
