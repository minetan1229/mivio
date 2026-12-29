use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use egui::{Event, Key, Modifiers, RawInput, Rect};
use mivio_app::adapters::PersistedPrefs;
use mivio_app::ui::{pixel_to_screen, screen_to_pixel, MivioUi, ToolMode, ZoomMode};
use mivio_core::cache::DecodedFrame;
use mivio_core::index::{FrameIndexTable, PictureType, RawPacketMeta};
use mivio_core::ports::{ClipboardPort, FileDialogPort, VideoMetadata};
use mivio_core::state::{AppPhase, BgEvent, ErrorKind, WorkerAction, MIN_SPLASH_MS, TRANSITION_MS};
use mivio_core::time::Rational;

#[derive(Default)]
struct MockClipboard {
    last_text: Option<String>,
    last_image: Option<(u32, u32, Vec<u8>)>,
}

impl ClipboardPort for MockClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), String> {
        self.last_text = Some(text.to_string());
        Ok(())
    }

    fn set_image_rgba(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
        self.last_image = Some((width, height, rgba.to_vec()));
        Ok(())
    }
}

#[derive(Default)]
struct MockDialog {
    video_to_pick: Option<PathBuf>,
    png_to_save: Option<PathBuf>,
    last_default_png_name: Option<String>,
    json_to_save: Option<PathBuf>,
    last_default_json_name: Option<String>,
}

impl FileDialogPort for MockDialog {
    fn pick_video_file(&mut self, _initial_dir: Option<&Path>) -> Option<PathBuf> {
        self.video_to_pick.take()
    }

    fn pick_save_png_path(
        &mut self,
        _initial_dir: Option<&Path>,
        default_name: &str,
    ) -> Option<PathBuf> {
        self.last_default_png_name = Some(default_name.to_string());
        self.png_to_save.take()
    }

    fn pick_save_json_path(
        &mut self,
        _initial_dir: Option<&Path>,
        default_name: &str,
    ) -> Option<PathBuf> {
        self.last_default_json_name = Some(default_name.to_string());
        self.json_to_save.take()
    }

    fn pick_export_bundle_path(
        &mut self,
        _initial_dir: Option<&Path>,
        default_stem: &str,
    ) -> Option<(PathBuf, mivio_core::ports::TableFormat)> {
        self.last_default_json_name = Some(default_stem.to_string());
        self.json_to_save
            .take()
            .map(|p| (p, mivio_core::ports::TableFormat::Tsv))
    }
}

struct Harness {
    ctx: egui::Context,
    ui: MivioUi,
    clipboard: MockClipboard,
    dialog: MockDialog,
}

impl Harness {
    fn new(cli_path: Option<PathBuf>) -> Self {
        Self {
            ctx: egui::Context::default(),
            ui: MivioUi::new(0, cli_path, PersistedPrefs::default()),
            clipboard: MockClipboard::default(),
            dialog: MockDialog::default(),
        }
    }

    fn step(
        &mut self,
        now_ms: u64,
        size: [f32; 2],
        events: Vec<Event>,
        bg_events: Vec<BgEvent>,
    ) -> (egui::FullOutput, Vec<WorkerAction>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(size[0], size[1]),
            )),
            events,
            ..Default::default()
        };
        let mut pending_bg = Some(bg_events);
        let mut actions = Vec::new();
        let output = self.ctx.run(raw, |c| {
            actions = self.ui.update(
                c,
                now_ms,
                pending_bg.take().unwrap_or_default(),
                &mut self.clipboard,
                &mut self.dialog,
            );
        });
        (output, actions)
    }

    fn boot_to_ready() -> Self {
        let mut h = Self::new(Some(PathBuf::from("clip_01.mp4")));
        let (_, a1) = h.step(
            50,
            [1280.0, 760.0],
            vec![],
            vec![BgEvent::ConfigLoaded, BgEvent::FfmpegInitOk],
        );
        assert_eq!(a1.len(), 1);
        let gen_id = h.ui.state.active_generation_id;
        let _ = h.step(
            MIN_SPLASH_MS,
            [1280.0, 760.0],
            vec![],
            vec![BgEvent::LoadComplete {
                generation_id: gen_id,
                metadata: Box::new(sample_metadata()),
                index: Arc::new(sample_index(20)),
                frame0: make_frame(0),
            }],
        );
        let _ = h.step(
            MIN_SPLASH_MS + TRANSITION_MS + 10,
            [1280.0, 760.0],
            vec![],
            vec![],
        );
        assert!(matches!(h.ui.state.phase, AppPhase::Ready { .. }));
        h
    }
}

fn sample_metadata() -> VideoMetadata {
    VideoMetadata {
        file_name: "clip_01.mp4".to_string(),
        path: PathBuf::from("clip_01.mp4"),
        width: 16,
        height: 12,
        sar_num: 1,
        sar_den: 1,
        sar_status: mivio_core::ports::SarStatus::Explicit,
        rotation_degrees: 0,
        codec_name: "h264".to_string(),
        pixel_format: "yuv420p".to_string(),
        is_hdr: false,
        avg_frame_rate: Rational::new(30, 1),
        r_frame_rate: Rational::new(30, 1),
    }
}

fn sample_index(count: usize) -> FrameIndexTable {
    let tb = Rational::new(1, 1000).unwrap();
    let packets: Vec<RawPacketMeta> = (0..count)
        .map(|i| RawPacketMeta {
            pts: Some(i as i64 * 33),
            dts: Some(i as i64 * 33),
            duration: Some(33),
            is_keyframe: i % 10 == 0,
            pkt_pos: Some(0),
            pkt_size: 128,
        })
        .collect();
    FrameIndexTable::from_packets(tb, &packets).unwrap()
}

fn make_frame(index: usize) -> Arc<DecodedFrame> {
    let mut rgba = vec![0u8; 16 * 12 * 4];
    for px in rgba.as_chunks_mut::<4>().0 {
        px[0] = (index * 17) as u8;
        px[1] = 80;
        px[2] = 160;
        px[3] = 255;
    }
    Arc::new(DecodedFrame {
        index,
        pts: index as i64 * 33,
        width: 16,
        height: 12,
        picture_type: PictureType::I,
        rgba,
    })
}

fn key_event(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn boot_transitions_to_idle_with_zero_repaint_polling() {
    let mut h = Harness::new(None);

    let (out_boot, _) = h.step(
        10,
        [1280.0, 760.0],
        vec![],
        vec![BgEvent::ConfigLoaded, BgEvent::FfmpegInitOk],
    );
    assert!(h.ui.state.needs_repaint());
    let boot_delay = out_boot
        .viewport_output
        .values()
        .next()
        .map(|v| v.repaint_delay)
        .unwrap();
    assert!(boot_delay <= Duration::from_millis(32));

    let _ = h.step(MIN_SPLASH_MS, [1280.0, 760.0], vec![], vec![]);
    assert!(matches!(h.ui.state.phase, AppPhase::Transitioning { .. }));

    let (out_idle, _) = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 10,
        [1280.0, 760.0],
        vec![],
        vec![],
    );
    assert!(matches!(h.ui.state.phase, AppPhase::Idle));
    assert!(!h.ui.state.needs_repaint());
    let idle_delay = out_idle
        .viewport_output
        .values()
        .next()
        .map(|v| v.repaint_delay)
        .unwrap();
    assert_eq!(idle_delay, Duration::MAX);
}

#[test]
fn shortcuts_t0_zoom_clipboard_and_png_export_work_headlessly() {
    let mut h = Harness::boot_to_ready();

    let _ = h.step(
        600,
        [1280.0, 760.0],
        vec![
            key_event(Key::H, Modifiers::NONE),
            key_event(Key::Tab, Modifiers::NONE),
            key_event(Key::Num1, Modifiers::NONE),
            key_event(Key::T, Modifiers::NONE),
        ],
        vec![],
    );
    assert!(!h.ui.state.hud_visible);
    assert!(!h.ui.prefs.hud_visible);
    assert!(h.ui.state.detail_panel_open);
    assert_eq!(h.ui.zoom_mode, ZoomMode::Scale(1.0));
    if let AppPhase::Ready { session, .. } = &h.ui.state.phase {
        assert_eq!(session.t0_frame, Some(0));
    } else {
        panic!("expected Ready");
    }

    let _ = h.step(
        650,
        [1280.0, 760.0],
        vec![Event::Text("+".to_string())],
        vec![],
    );
    assert!(
        matches!(h.ui.zoom_mode, ZoomMode::Scale(s) if s > 1.1),
        "zoom_mode={:?}, wants_kb={}",
        h.ui.zoom_mode,
        h.ctx.wants_keyboard_input()
    );

    let _ = h.step(
        700,
        [1280.0, 760.0],
        vec![key_event(Key::C, Modifiers::COMMAND)],
        vec![],
    );
    let tsv = h.clipboard.last_text.clone().expect("TSV copied");
    assert_eq!(tsv.trim_end_matches('\n').split('\t').count(), 11);
    assert!(tsv.starts_with("clip_01.mp4\t0\t20\t"));

    let _ = h.step(
        750,
        [1280.0, 760.0],
        vec![key_event(Key::C, Modifiers::COMMAND | Modifiers::SHIFT)],
        vec![],
    );
    let (w, h_px, rgba) = h.clipboard.last_image.clone().expect("RGBA image copied");
    assert_eq!((w, h_px), (16, 12));
    assert_eq!(rgba.len(), 16 * 12 * 4);

    let out_png = std::env::temp_dir().join("mivio_headless_export_f000000.png");
    let _ = std::fs::remove_file(&out_png);
    h.dialog.png_to_save = Some(out_png.clone());
    let (_, save_actions) = h.step(
        800,
        [1280.0, 760.0],
        vec![key_event(Key::S, Modifiers::COMMAND)],
        vec![],
    );
    assert_eq!(
        h.dialog.last_default_png_name.as_deref(),
        Some("clip_01_f000000.png")
    );
    let Some(WorkerAction::SavePng { path, frame }) = save_actions.into_iter().next() else {
        panic!("expected WorkerAction::SavePng");
    };
    assert_eq!(path, out_png);
    mivio_app::adapters::save_frame_png(&path, &frame).expect("save_frame_png should succeed");
    assert!(out_png.exists());
    let _ = std::fs::remove_file(&out_png);
}

#[test]
fn jump_modal_blocks_global_shortcuts_and_narrow_overlay_renders() {
    let mut h = Harness::boot_to_ready();

    let _ = h.step(
        600,
        [720.0, 540.0],
        vec![key_event(Key::I, Modifiers::NONE)],
        vec![],
    );
    let _ = h.step(
        620,
        [720.0, 540.0],
        vec![key_event(Key::G, Modifiers::NONE)],
        vec![],
    );
    assert!(h.ui.state.detail_panel_open);
    assert!(h.ui.jump_modal_open);

    let _ = h.step(
        650,
        [720.0, 540.0],
        vec![
            key_event(Key::C, Modifiers::COMMAND),
            key_event(Key::Space, Modifiers::NONE),
        ],
        vec![],
    );
    assert!(h.clipboard.last_text.is_none());
    if let AppPhase::Ready { session, .. } = &h.ui.state.phase {
        assert!(!session.is_playing);
    }

    let _ = h.step(
        700,
        [720.0, 540.0],
        vec![key_event(Key::Escape, Modifiers::NONE)],
        vec![],
    );
    assert!(!h.ui.jump_modal_open);
}

#[test]
fn ready_paused_is_zero_repaint_and_navigation_csv_shortcuts_work() {
    let mut h = Harness::boot_to_ready();

    let (out_paused, _) = h.step(600, [1280.0, 760.0], vec![], vec![]);
    assert!(!h.ui.state.needs_repaint());
    let paused_delay = out_paused
        .viewport_output
        .values()
        .next()
        .map(|v| v.repaint_delay)
        .unwrap();
    assert_eq!(paused_delay, Duration::MAX);

    let (_, act_step) = h.step(
        650,
        [1280.0, 760.0],
        vec![key_event(Key::ArrowRight, Modifiers::NONE)],
        vec![],
    );
    assert!(matches!(
        act_step.as_slice(),
        [WorkerAction::DecodeTarget {
            target_index: 1,
            ..
        }]
    ));

    let gen_id = h.ui.state.active_generation_id;
    let _ = h.step(
        680,
        [1280.0, 760.0],
        vec![],
        vec![BgEvent::FrameDecoded {
            generation_id: gen_id,
            target_index: 1,
            frames: vec![make_frame(1)],
        }],
    );

    let _ = h.step(
        700,
        [1280.0, 760.0],
        vec![key_event(Key::D, Modifiers::NONE)],
        vec![],
    );
    assert!(h.ui.state.detail_panel_open);

    let _ = h.step(
        720,
        [1280.0, 760.0],
        vec![key_event(Key::C, Modifiers::COMMAND | Modifiers::ALT)],
        vec![],
    );
    let csv = h.clipboard.last_text.clone().expect("CSV copied");
    assert_eq!(csv.trim_end_matches('\n').split(',').count(), 11);

    let _ = h.step(
        740,
        [1280.0, 760.0],
        vec![key_event(Key::Num1, Modifiers::NONE)],
        vec![],
    );
    assert_eq!(h.ui.zoom_mode, ZoomMode::Scale(1.0));
    let _ = h.step(
        760,
        [1280.0, 760.0],
        vec![key_event(Key::F, Modifiers::NONE)],
        vec![],
    );
    assert_eq!(h.ui.zoom_mode, ZoomMode::Fit);

    let _ = h.step(
        780,
        [1280.0, 760.0],
        vec![key_event(Key::Space, Modifiers::NONE)],
        vec![],
    );
    assert!(h.ui.state.needs_repaint());
    let _ = h.step(
        800,
        [1280.0, 760.0],
        vec![key_event(Key::Space, Modifiers::NONE)],
        vec![],
    );
    assert!(!h.ui.state.needs_repaint());
}

#[test]
fn dropped_file_during_boot_opens_after_transition_and_esc_cancels_loading() {
    let mut h = Harness::new(None);
    let raw_drop = RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 760.0),
        )),
        dropped_files: vec![egui::DroppedFile {
            path: Some(PathBuf::from("dropped.mp4")),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut pending_bg = Some(vec![BgEvent::ConfigLoaded, BgEvent::FfmpegInitOk]);
    let _ = h.ctx.run(raw_drop, |c| {
        let _ = h.ui.update(
            c,
            10,
            pending_bg.take().unwrap_or_default(),
            &mut h.clipboard,
            &mut h.dialog,
        );
    });

    let _ = h.step(MIN_SPLASH_MS, [1280.0, 760.0], vec![], vec![]);
    let (out_loading, actions) = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 10,
        [1280.0, 760.0],
        vec![],
        vec![],
    );
    assert!(matches!(
        actions.as_slice(),
        [WorkerAction::StartLoad { .. }]
    ));
    assert!(matches!(h.ui.state.phase, AppPhase::LoadingVideo { .. }));
    assert!(h.ui.state.needs_repaint());
    let loading_delay = out_loading
        .viewport_output
        .values()
        .next()
        .map(|v| v.repaint_delay)
        .unwrap();
    assert!(loading_delay <= Duration::from_millis(32));

    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 30,
        [1280.0, 760.0],
        vec![key_event(Key::Escape, Modifiers::NONE)],
        vec![],
    );
    assert!(matches!(h.ui.state.phase, AppPhase::Idle));
}

#[test]
fn ffmpeg_init_error_renders_unrecoverable_error_phase() {
    let mut h = Harness::new(None);
    let _ = h.step(
        20,
        [1280.0, 760.0],
        vec![],
        vec![BgEvent::FfmpegInitFailed("missing avcodec".to_string())],
    );
    assert!(matches!(
        h.ui.state.phase,
        AppPhase::Error {
            kind: ErrorKind::FfmpegInit,
            recoverable: false,
            ..
        }
    ));
}

#[test]
fn dar_preserved_at_scale_and_pan_is_clamped() {
    let size = mivio_app::ui::compute_video_draw_size(
        egui::vec2(1000.0, 600.0),
        720,
        480,
        (16, 9),
        ZoomMode::Scale(1.0),
        1.0,
    );
    let ratio = size.x / size.y;
    assert!((ratio - (16.0 / 9.0)).abs() < 0.01);

    let fit_scale =
        mivio_app::ui::compute_fit_scale(egui::vec2(640.0, 360.0), 3840, 2160, (16, 9), 1.0);
    assert!(fit_scale < 0.5);

    let clamped = mivio_app::ui::clamp_pan_offset(
        egui::vec2(50_000.0, -50_000.0),
        egui::vec2(400.0, 300.0),
        egui::vec2(800.0, 600.0),
    );
    assert!(clamped.x <= 400.0);
    assert!(clamped.y >= -300.0);
}

#[test]
fn screen_pixel_coordinate_roundtrip_is_exact() {
    let draw_rect = Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(640.0, 360.0));
    let px = mivio_core::tracking::Point2D::new(480.0, 270.0);
    let screen = pixel_to_screen(px, draw_rect, 1920, 1080);
    let back = screen_to_pixel(screen, draw_rect, 1920, 1080);
    assert!((back.x - px.x).abs() < 1e-3);
    assert!((back.y - px.y).abs() < 1e-3);
}

#[test]
fn semi_auto_snap_proposes_unconfirmed_candidate_and_escape_exits_mode() {
    let mut h = Harness::boot_to_ready();
    h.ui.tool_mode = ToolMode::TrackCenter;

    if let AppPhase::Ready { session, .. } = &mut h.ui.state.phase {
        session
            .tracking
            .confirm_center(0, 0, 0.0, mivio_core::tracking::Point2D::new(100.0, 80.0));
    }

    let gen_id = h.ui.state.active_generation_id;
    let (_, _) = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 100,
        [1280.0, 760.0],
        vec![Event::Key {
            key: Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        vec![],
    );
    let (_, _) = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 120,
        [1280.0, 760.0],
        vec![],
        vec![BgEvent::FrameDecoded {
            generation_id: gen_id,
            target_index: 1,
            frames: vec![make_frame(1)],
        }],
    );

    if let AppPhase::Ready { session, .. } = &h.ui.state.phase {
        let s1 = session.tracking.sample(1).expect("candidate proposed");
        assert!(!s1.confirmed);
        assert!(s1.center_px.is_none());
        assert!(s1.candidate_px.is_some());
    } else {
        panic!("expected Ready phase");
    }

    let (_, _) = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 140,
        [1280.0, 760.0],
        vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        vec![],
    );

    if let AppPhase::Ready { session, .. } = &h.ui.state.phase {
        let s1 = session.tracking.sample(1).unwrap();
        assert!(s1.confirmed);
        assert!(s1.center_px.is_some());
    } else {
        panic!("expected Ready phase");
    }

    let (_, _) = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 160,
        [1280.0, 760.0],
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        vec![],
    );
    assert_eq!(h.ui.tool_mode, ToolMode::Inspect);
    assert!(matches!(h.ui.state.phase, AppPhase::Ready { .. }));
}

#[test]
fn export_tracking_json_emits_worker_action_with_full_schema() {
    let mut h = Harness::boot_to_ready();
    h.ui.utc_secs_override = Some(1_798_000_000);
    h.dialog.json_to_save = Some(PathBuf::from("clip_01_tracking.json"));

    if let AppPhase::Ready { session, .. } = &mut h.ui.state.phase {
        session.tracking.calibration_p1 = Some(mivio_core::tracking::Point2D::new(0.0, 200.0));
        session.tracking.calibration_p2 = Some(mivio_core::tracking::Point2D::new(200.0, 200.0));
        session.tracking.calibration_length_m = 1.0;
        session.tracking.floor_p1 = Some(mivio_core::tracking::Point2D::new(0.0, 300.0));
        for i in 0..5usize {
            let entry = session.index.entry(i).unwrap();
            let tb = session.index.time_base();
            let pts_sec = ((i128::from(entry.pts) - i128::from(session.index.first_pts())) as f64)
                * (tb.num() as f64)
                / (tb.den() as f64);
            session.tracking.confirm_center(
                i,
                entry.pts,
                pts_sec,
                mivio_core::tracking::Point2D::new(50.0 + i as f64 * 20.0, 150.0 - i as f64 * 5.0),
            );
        }
        session
            .tracking
            .set_nose(0, 0, 0.0, mivio_core::tracking::Point2D::new(65.0, 145.0));
        session
            .tracking
            .set_tail(0, 0, 0.0, mivio_core::tracking::Point2D::new(35.0, 155.0));
    }

    let mut actions = Vec::new();
    h.ui.export_tracking_json(&mut h.dialog, &mut actions);
    assert_eq!(
        h.dialog.last_default_json_name.as_deref(),
        Some("clip_01_tracking.json")
    );
    assert_eq!(actions.len(), 1);
    match &actions[0] {
        WorkerAction::SaveTrackingJson { content, .. } => {
            assert!(content.contains("\"schema_version\": \"1.1.0\""));
            assert!(content.contains("\"exported_at\": \"2026-12-23T04:26:40Z\""));
            assert!(content.contains("\"scale_px_per_m\": 200.000000"));
            assert!(content.contains("\"v0_mps\":"));
            assert!(content.contains("\"gamma0_deg\":"));
            assert!(content.contains("\"theta0_deg\":"));
            assert!(content.contains("\"alpha0_deg\":"));
            assert!(content.contains("\"h0_m\":"));
            assert!(content.contains("\"fit_residual_px\":"));
        }
        other => panic!("expected SaveTrackingJson, got {other:?}"),
    }
}

#[test]
fn update_available_event_populates_ui_and_handles_failure() {
    let mut h = Harness::new(None);
    let _ = h.step(
        10,
        [1280.0, 760.0],
        vec![],
        vec![BgEvent::ConfigLoaded, BgEvent::FfmpegInitOk],
    );
    let _ = h.step(MIN_SPLASH_MS, [1280.0, 760.0], vec![], vec![]);
    let info = mivio_core::update::UpdateReleaseInfo {
        tag: "v1.2.1".to_string(),
        version: "1.2.1".to_string(),
        installer_url: "https://github.com/minetan1229/mivio/releases/download/v1.2.1/mivio-windows-x64-setup.exe".to_string(),
        checksums_url: "https://github.com/minetan1229/mivio/releases/download/v1.2.1/SHA256SUMS.txt".to_string(),
        release_url: "https://github.com/minetan1229/mivio/releases/tag/v1.2.1".to_string(),
    };
    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 10,
        [1280.0, 760.0],
        vec![],
        vec![BgEvent::UpdateAvailable(info.clone())],
    );
    assert_eq!(h.ui.available_update, Some(info));
    h.ui.update_modal_open = true;
    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 20,
        [1280.0, 760.0],
        vec![],
        vec![BgEvent::UpdateFailed("network timeout".to_string())],
    );
    assert!(!h.ui.update_downloading);
    assert_eq!(h.ui.update_error.as_deref(), Some("network timeout"));
}

#[test]
fn language_toggle_switches_between_en_and_ja_cleanly() {
    let mut h = Harness::new(None);
    assert_eq!(h.ui.prefs.language, mivio_app::adapters::UiLanguage::En);
    assert_eq!(h.ui.prefs.language.button_label(), "EN");
    h.ui.prefs.language = h.ui.prefs.language.toggle();
    assert_eq!(h.ui.prefs.language, mivio_app::adapters::UiLanguage::Ja);
    assert_eq!(h.ui.prefs.language.button_label(), "日本語");

    let _ = h.step(
        10,
        [1280.0, 760.0],
        vec![],
        vec![BgEvent::ConfigLoaded, BgEvent::FfmpegInitOk],
    );
    let _ = h.step(MIN_SPLASH_MS, [1280.0, 760.0], vec![], vec![]);
    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 10,
        [1280.0, 760.0],
        vec![],
        vec![],
    );
    assert!(matches!(h.ui.state.phase, AppPhase::Idle));
    assert_eq!(h.ui.prefs.language.toggle().button_label(), "EN");
}

#[test]
fn workspace_mode_switch_opens_tracking_tab_and_selects_smart_tool() {
    let mut h = Harness::boot_to_ready();
    h.ui.prefs.language = mivio_app::adapters::UiLanguage::Ja;
    assert!(!h.ui.state.detail_panel_open);
    assert_eq!(h.ui.tool_mode, ToolMode::Inspect);

    h.ui.enter_tracking_workspace();
    assert!(h.ui.state.detail_panel_open);
    assert_eq!(h.ui.right_tab, mivio_app::ui::RightPanelTab::Tracking);
    assert_eq!(h.ui.tool_mode, ToolMode::Calibrate);

    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 100,
        [1280.0, 720.0],
        vec![],
        vec![],
    );
    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 120,
        [800.0, 600.0],
        vec![],
        vec![],
    );

    if let AppPhase::Ready { session, .. } = &mut h.ui.state.phase {
        session.tracking.calibration_p1 = Some(mivio_core::tracking::Point2D::new(0.0, 0.0));
        session.tracking.calibration_p2 = Some(mivio_core::tracking::Point2D::new(100.0, 0.0));
        session.tracking.calibration_length_m = 1.0;
    }
    h.ui.tool_mode = ToolMode::Inspect;
    h.ui.enter_tracking_workspace();
    assert_eq!(h.ui.tool_mode, ToolMode::TrackCenter);
}

#[test]
fn tracking_panel_auto_snap_toggle_disables_candidate_proposal() {
    let mut h = Harness::boot_to_ready();
    h.ui.tool_mode = ToolMode::TrackCenter;
    h.ui.auto_snap_assist = false;

    if let AppPhase::Ready { session, .. } = &mut h.ui.state.phase {
        session
            .tracking
            .confirm_center(0, 0, 0.0, mivio_core::tracking::Point2D::new(100.0, 80.0));
    }

    let gen_id = h.ui.state.active_generation_id;
    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 100,
        [1280.0, 720.0],
        vec![Event::Key {
            key: Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        vec![],
    );
    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 120,
        [1280.0, 720.0],
        vec![],
        vec![BgEvent::FrameDecoded {
            generation_id: gen_id,
            target_index: 1,
            frames: vec![make_frame(1)],
        }],
    );

    if let AppPhase::Ready { session, .. } = &h.ui.state.phase {
        assert!(session.tracking.sample(1).is_none());
    } else {
        panic!("expected Ready phase");
    }
}

#[test]
fn playback_speed_shortcuts_adjust_and_reset_cleanly() {
    let mut h = Harness::boot_to_ready();
    assert_eq!(
        h.ui.state.playback_speed,
        mivio_core::state::PlaybackSpeed::X1
    );

    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 100,
        [1280.0, 760.0],
        vec![Event::Key {
            key: Key::OpenBracket,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        vec![],
    );
    assert_eq!(
        h.ui.state.playback_speed,
        mivio_core::state::PlaybackSpeed::X0_75
    );

    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 120,
        [1280.0, 760.0],
        vec![Event::Key {
            key: Key::CloseBracket,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        vec![],
    );
    assert_eq!(
        h.ui.state.playback_speed,
        mivio_core::state::PlaybackSpeed::X1
    );

    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 140,
        [1280.0, 760.0],
        vec![Event::Key {
            key: Key::CloseBracket,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        vec![],
    );
    assert_eq!(
        h.ui.state.playback_speed,
        mivio_core::state::PlaybackSpeed::X1_5
    );

    let _ = h.step(
        MIN_SPLASH_MS + TRANSITION_MS + 160,
        [1280.0, 760.0],
        vec![Event::Key {
            key: Key::Backslash,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        vec![],
    );
    assert_eq!(
        h.ui.state.playback_speed,
        mivio_core::state::PlaybackSpeed::X1
    );
}

#[test]
fn ctrl_z_undoes_last_point_with_1500ms_toast_and_returns_to_zero_repaint() {
    let mut h = Harness::boot_to_ready();
    if let AppPhase::Ready { session, .. } = &mut h.ui.state.phase {
        session.record_undo_point(0, "point #0");
        session
            .tracking
            .confirm_center(0, 0, 0.0, mivio_core::tracking::Point2D::new(8.0, 6.0));
    }

    let t0 = MIN_SPLASH_MS + TRANSITION_MS + 100;
    let _ = h.step(
        t0,
        [1280.0, 760.0],
        vec![key_event(Key::Z, Modifiers::COMMAND)],
        vec![],
    );

    if let AppPhase::Ready { session, .. } = &h.ui.state.phase {
        assert_eq!(session.tracking.confirmed_samples().len(), 0);
    }
    assert!(h.ui.state.status_notice.is_some());
    assert_eq!(
        h.ui.state.next_repaint_delay_ms(t0),
        Some(mivio_core::state::UNDO_TOAST_DURATION_MS)
    );

    let after = t0 + mivio_core::state::UNDO_TOAST_DURATION_MS;
    let _ = h.step(after, [1280.0, 760.0], vec![], vec![]);
    assert!(h.ui.state.status_notice.is_none());
    assert_eq!(h.ui.state.next_repaint_delay_ms(after), None);
}

#[test]
fn export_bundle_soft_blocks_on_warnings_and_dispatches_when_clean() {
    let mut h = Harness::boot_to_ready();
    let mut actions = Vec::new();
    h.ui.start_export_bundle(&mut h.dialog, &mut actions);
    assert!(h.ui.export_modal_report.is_some());
    assert!(actions.is_empty());

    h.ui.export_modal_report = None;
    h.ui.session_id_input = "EXP_01".to_string();
    h.ui.slate_alias_input = "CLIP_01".to_string();
    h.dialog.json_to_save = Some(PathBuf::from("clip_01_measurement.tsv"));
    if let AppPhase::Ready { session, .. } = &mut h.ui.state.phase {
        session.session_id = Some("EXP_01".to_string());
        session.slate_alias = Some("CLIP_01".to_string());
        session.video_sha256 = mivio_core::state::VideoSha256Status::Ready("a".repeat(64));
        session.tracking.calibration_p1 = Some(mivio_core::tracking::Point2D::new(0.0, 100.0));
        session.tracking.calibration_p2 = Some(mivio_core::tracking::Point2D::new(100.0, 100.0));
        session.tracking.calibration_length_m = 1.0;
        for i in 0..7usize {
            let entry = session.index.entry(i).unwrap();
            session.tracking.confirm_center(
                i,
                entry.pts,
                i as f64 * 0.033,
                mivio_core::tracking::Point2D::new(10.0 + i as f64 * 10.0, 50.0),
            );
        }
        session.recompute_cfr_report();
    }
    h.ui.start_export_bundle(&mut h.dialog, &mut actions);
    assert!(h.ui.export_modal_report.is_none());
    assert_eq!(actions.len(), 1);
    assert!(matches!(actions[0], WorkerAction::ExportBundle(_)));
}
