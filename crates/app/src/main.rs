#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use eframe::egui;
use mivio_app::adapters::{OsClipboard, OsFileDialog, PersistedPrefs, SystemClock};
use mivio_app::ui::MivioUi;
use mivio_app::worker::WorkerHandle;
use mivio_core::ports::ClockSource;
use mivio_decoder_ffmpeg::smoke_check_ffmpeg;

const PREFS_STORAGE_KEY: &str = "mivio_prefs_v1";

struct MivioApp {
    ui: MivioUi,
    worker: WorkerHandle,
    clock: SystemClock,
    clipboard: OsClipboard,
    dialog: OsFileDialog,
}

impl MivioApp {
    fn new(cc: &eframe::CreationContext<'_>, cli_path: Option<PathBuf>) -> Self {
        let prefs: PersistedPrefs = cc
            .storage
            .and_then(|s| eframe::get_value(s, PREFS_STORAGE_KEY))
            .unwrap_or_default();
        let clock = SystemClock::new();
        let now_ms = clock.now_ms();
        let worker = WorkerHandle::spawn(cc.egui_ctx.clone());
        mivio_app::theme::apply_theme(&cc.egui_ctx);
        let cache_budget = mivio_app::adapters::detect_auto_cache_budget_bytes();
        let ui = MivioUi::new_with_cache_budget(now_ms, cli_path, prefs, cache_budget);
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
        mivio_app::adapters::apply_windows_rounded_corners();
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
        mivio_app::adapters::release_instance_mutex();
    }
}

fn main() -> eframe::Result<()> {
    let first_arg = std::env::args_os().nth(1);
    if let Some(arg) = first_arg.as_deref().and_then(|a| a.to_str()) {
        if arg == "--version" || arg == "-V" {
            println!("mivio {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        if arg == "--check-ffmpeg" {
            let versions = smoke_check_ffmpeg();
            println!(
                "ok avformat={} avcodec={} avutil={} swscale={}",
                versions[0], versions[1], versions[2], versions[3]
            );
            return Ok(());
        }
    }
    mivio_app::adapters::acquire_instance_mutex();
    let cli_path = first_arg.map(PathBuf::from);
    let (icon_w, icon_h, icon_rgba) = mivio_app::theme::app_icon_rgba();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("mivio")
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
        "mivio",
        options,
        Box::new(move |cc| Ok(Box::new(MivioApp::new(cc, cli_path.clone())))),
    )
}
