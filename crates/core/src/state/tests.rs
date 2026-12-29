use super::*;
use crate::index::{PictureType, RawPacketMeta};
use crate::time::Rational;

fn sample_meta() -> VideoMetadata {
    VideoMetadata {
        file_name: "sample.mp4".to_string(),
        path: PathBuf::from("sample.mp4"),
        width: 16,
        height: 16,
        sar_num: 1,
        sar_den: 1,
        sar_status: crate::ports::SarStatus::Explicit,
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
            pkt_size: 256,
        })
        .collect();
    FrameIndexTable::from_packets(tb, &packets).unwrap()
}

fn frame(index: usize, bytes: usize) -> Arc<DecodedFrame> {
    Arc::new(DecodedFrame {
        index,
        pts: index as i64 * 33,
        width: 16,
        height: 16,
        picture_type: PictureType::I,
        rgba: vec![index as u8; bytes],
    })
}

fn boot_to_ready(count: usize, budget: usize) -> AppState {
    let mut state = AppState::with_cache_budget(0, Some(PathBuf::from("a.mp4")), budget);
    let _ = state.handle_bg_event(BgEvent::ConfigLoaded, 50);
    let actions = state.handle_bg_event(BgEvent::FfmpegInitOk, 100);
    assert_eq!(actions.len(), 1);
    let gen_id = state.active_generation_id;
    let _ = state.handle_bg_event(
        BgEvent::LoadComplete {
            generation_id: gen_id,
            metadata: Box::new(sample_meta()),
            index: Arc::new(sample_index(count)),
            frame0: frame(0, 64),
        },
        200,
    );
    let _ = state.tick(MIN_SPLASH_MS);
    let _ = state.tick(MIN_SPLASH_MS + TRANSITION_MS);
    assert!(matches!(state.phase, AppPhase::Ready { .. }));
    state
}

#[test]
fn invariant_generation_isolation_drops_stale_events() {
    let mut state = boot_to_ready(10, 4096);
    let stale_gen = state.active_generation_id.wrapping_add(99);
    let _ = state.handle_bg_event(
        BgEvent::FrameDecoded {
            generation_id: stale_gen,
            target_index: 5,
            frames: vec![frame(5, 64)],
        },
        600,
    );
    let _ = state.handle_bg_event(
        BgEvent::LoadFailed {
            generation_id: stale_gen,
            error: DecodeError::NoVideoStream,
        },
        601,
    );
    if let AppPhase::Ready { session, .. } = &state.phase {
        assert_eq!(session.displayed_frame, 0);
        assert!(!session.cache.contains(5));
    } else {
        panic!("stale events corrupted Ready phase");
    }
}

#[test]
fn invariant_strict_cache_cap_and_oversized_frame_handling() {
    let mut state = boot_to_ready(20, 200);
    let gen_id = state.active_generation_id;
    for idx in 1..20 {
        let _ = state.jump_to(idx);
        let bytes = if idx == 10 { 500 } else { 64 };
        let _ = state.handle_bg_event(
            BgEvent::FrameDecoded {
                generation_id: gen_id,
                target_index: idx,
                frames: vec![frame(idx, bytes)],
            },
            600 + idx as u64,
        );
        if let AppPhase::Ready { session, .. } = &state.phase {
            assert!(session.cache.used_bytes() <= 200);
            assert_eq!(session.displayed_frame, idx);
            assert_eq!(session.current_frame.as_ref().unwrap().index, idx);
        }
    }
}

#[test]
fn invariant_playback_exclusivity_and_bounded_repeat_backpressure() {
    let mut state = boot_to_ready(30, 4096);
    let _ = state.toggle_play(600);
    if let AppPhase::Ready { session, .. } = &state.phase {
        assert!(session.is_playing);
    }
    let action = state.step(1);
    assert!(action.is_some());
    if let AppPhase::Ready { session, .. } = &state.phase {
        assert!(!session.is_playing);
        assert!(session.in_flight);
    }
    for k in 0..100 {
        assert!(state.step_hold_repeat(1, 700 + k * 40).is_none());
    }
    if let AppPhase::Ready { session, .. } = &state.phase {
        assert_eq!(session.target_frame, 1);
    }
    state.release_key_hold();
}

#[test]
fn invariant_boot_liveness_and_cancel_with_pending_drop() {
    let mut state = AppState::new(0, None);
    let _ = state.open_file(PathBuf::from("dropped.mp4"));
    let _ = state.handle_bg_event(BgEvent::ConfigLoaded, 10);
    let _ = state.handle_bg_event(BgEvent::FfmpegInitOk, 20);
    let _ = state.tick(MIN_SPLASH_MS);
    let actions = state.tick(MIN_SPLASH_MS + TRANSITION_MS);
    assert_eq!(actions.len(), 1);
    assert!(matches!(state.phase, AppPhase::LoadingVideo { .. }));
    assert!(state.needs_repaint());
    assert_eq!(
        state.next_repaint_delay_ms(MIN_SPLASH_MS + TRANSITION_MS),
        Some(16)
    );
    let token = state.cancel_token.clone();
    state.cancel_current();
    assert!(token.load(Ordering::Acquire));
    assert!(matches!(state.phase, AppPhase::Idle));
    assert!(!state.needs_repaint());
}

#[test]
fn property_random_navigation_preserves_all_core_invariants() {
    let mut state = boot_to_ready(40, 256);
    let mut seed: u64 = 0x5EED_CAFE_1234_5678;
    let gen_id = state.active_generation_id;

    for step_i in 0..200u64 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let op = seed % 6;
        let arg = ((seed >> 16) % 50) as usize;
        let action = match op {
            0 => state.step(1),
            1 => state.step(-1),
            2 => state.step(10),
            3 => state.jump_to(arg),
            4 => {
                state.set_t0();
                None
            }
            _ => state.jump_t0(),
        };
        if let Some(WorkerAction::DecodeTarget {
            generation_id,
            keyframe_index,
            target_index,
            ..
        }) = action
        {
            let decoded: Vec<Arc<DecodedFrame>> = (keyframe_index..=target_index)
                .map(|i| frame(i, 64))
                .collect();
            let _ = state.handle_bg_event(
                BgEvent::FrameDecoded {
                    generation_id,
                    target_index,
                    frames: decoded,
                },
                1000 + step_i,
            );
        }
        if let AppPhase::Ready { session, .. } = &state.phase {
            assert!(session.cache.used_bytes() <= 256);
            assert!(session.displayed_frame < session.total_frames());
            assert!(session.target_frame < session.total_frames());
            assert!(session.t0_frame.is_none_or(|t| t < session.total_frames()));
            assert!(!session.is_playing);
            assert_eq!(gen_id, state.active_generation_id);
        }
    }
}

#[test]
fn load_complete_during_transitioning_promotes_next_phase() {
    let mut state = AppState::with_cache_budget(0, Some(PathBuf::from("a.mp4")), 1024);
    let _ = state.handle_bg_event(BgEvent::ConfigLoaded, 50);
    let _ = state.handle_bg_event(BgEvent::FfmpegInitOk, 100);
    let gen_id = state.active_generation_id;
    let _ = state.tick(MIN_SPLASH_MS);
    assert!(matches!(state.phase, AppPhase::Transitioning { .. }));

    let _ = state.handle_bg_event(
        BgEvent::LoadComplete {
            generation_id: gen_id,
            metadata: Box::new(sample_meta()),
            index: Arc::new(sample_index(5)),
            frame0: frame(0, 64),
        },
        MIN_SPLASH_MS + 50,
    );
    let _ = state.tick(MIN_SPLASH_MS + TRANSITION_MS + 10);
    assert!(matches!(state.phase, AppPhase::Ready { .. }));
}

#[test]
fn decode_failure_and_missing_target_recover_ready_session() {
    let mut state = boot_to_ready(10, 4096);
    let gen_id = state.active_generation_id;

    let act = state.step(1);
    assert!(act.is_some());
    let _ = state.handle_bg_event(
        BgEvent::DecodeFailed {
            generation_id: gen_id,
            target_index: 1,
            error: DecodeError::DecodeFailed("corrupt packet".to_string()),
        },
        600,
    );
    if let AppPhase::Ready { session, .. } = &state.phase {
        assert!(!session.in_flight);
        assert_eq!(session.target_frame, 0);
        assert!(!session.is_playing);
    } else {
        panic!("expected Ready");
    }
    assert!(state.status_notice.is_some());

    let act2 = state.step(2);
    assert!(act2.is_some());
    let _ = state.handle_bg_event(
        BgEvent::FrameDecoded {
            generation_id: gen_id,
            target_index: 2,
            frames: vec![frame(1, 64)],
        },
        650,
    );
    if let AppPhase::Ready { session, .. } = &state.phase {
        assert!(!session.in_flight);
        assert_eq!(session.target_frame, session.displayed_frame);
        assert!(!session.is_playing);
    } else {
        panic!("expected Ready");
    }
}

#[test]
fn playback_60fps_anchor_sync_avoids_half_speed_drift() {
    let tb = Rational::new(1, 60000).unwrap();
    let packets: Vec<RawPacketMeta> = (0..70)
        .map(|i| RawPacketMeta {
            pts: Some(i * 1000),
            dts: Some(i * 1000),
            duration: Some(1000),
            is_keyframe: i % 10 == 0,
            pkt_pos: Some(0),
            pkt_size: 256,
        })
        .collect();
    let index = FrameIndexTable::from_packets(tb, &packets).unwrap();
    let mut state = AppState::with_cache_budget(0, Some(PathBuf::from("60fps.mp4")), 65536);
    let _ = state.handle_bg_event(BgEvent::ConfigLoaded, 10);
    let _ = state.handle_bg_event(BgEvent::FfmpegInitOk, 20);
    let gen_id = state.active_generation_id;
    let _ = state.handle_bg_event(
        BgEvent::LoadComplete {
            generation_id: gen_id,
            metadata: Box::new(sample_meta()),
            index: Arc::new(index),
            frame0: frame(0, 64),
        },
        30,
    );
    let _ = state.tick(MIN_SPLASH_MS);
    let _ = state.tick(MIN_SPLASH_MS + TRANSITION_MS);
    let start_ms = MIN_SPLASH_MS + TRANSITION_MS + 100;
    let _ = state.toggle_play(start_ms);
    for tick_i in 1..=63u64 {
        let now = start_ms + tick_i * 16;
        let actions = state.tick(now);
        for act in actions {
            if let WorkerAction::DecodeTarget {
                generation_id,
                target_index,
                ..
            } = act
            {
                let _ = state.handle_bg_event(
                    BgEvent::FrameDecoded {
                        generation_id,
                        target_index,
                        frames: vec![frame(target_index, 64)],
                    },
                    now,
                );
            }
        }
    }
    if let AppPhase::Ready { session, .. } = &state.phase {
        assert!(
            session.displayed_frame >= 58,
            "expected ~60fps progress near frame 60, got {}",
            session.displayed_frame
        );
    } else {
        panic!("expected Ready");
    }
}

#[test]
fn playback_speed_scales_progression_and_reanchors_mid_play() {
    let tb = Rational::new(1, 60000).unwrap();
    let packets: Vec<RawPacketMeta> = (0..120)
        .map(|i| RawPacketMeta {
            pts: Some(i * 1000),
            dts: Some(i * 1000),
            duration: Some(1000),
            is_keyframe: i % 10 == 0,
            pkt_pos: Some(0),
            pkt_size: 256,
        })
        .collect();
    let index = Arc::new(FrameIndexTable::from_packets(tb, &packets).unwrap());

    let run_at_speed = |speed: super::PlaybackSpeed, ticks: u64| -> usize {
        let mut state = AppState::with_cache_budget(0, Some(PathBuf::from("60fps.mp4")), 65536);
        let _ = state.handle_bg_event(BgEvent::ConfigLoaded, 10);
        let _ = state.handle_bg_event(BgEvent::FfmpegInitOk, 20);
        let gen_id = state.active_generation_id;
        let _ = state.handle_bg_event(
            BgEvent::LoadComplete {
                generation_id: gen_id,
                metadata: Box::new(sample_meta()),
                index: index.clone(),
                frame0: frame(0, 64),
            },
            30,
        );
        let _ = state.tick(MIN_SPLASH_MS);
        let _ = state.tick(MIN_SPLASH_MS + TRANSITION_MS);
        let start_ms = MIN_SPLASH_MS + TRANSITION_MS + 100;
        state.set_playback_speed(speed, start_ms);
        let _ = state.toggle_play(start_ms);
        for tick_i in 1..=ticks {
            let now = start_ms + tick_i * 16;
            let actions = state.tick(now);
            for act in actions {
                if let WorkerAction::DecodeTarget {
                    generation_id,
                    target_index,
                    ..
                } = act
                {
                    let _ = state.handle_bg_event(
                        BgEvent::FrameDecoded {
                            generation_id,
                            target_index,
                            frames: vec![frame(target_index, 64)],
                        },
                        now,
                    );
                }
            }
        }
        match &state.phase {
            AppPhase::Ready { session, .. } => session.displayed_frame,
            _ => panic!("expected Ready"),
        }
    };

    let half_frames = run_at_speed(super::PlaybackSpeed::X0_5, 62);
    assert!(
        (28..=32).contains(&half_frames),
        "expected ~30 frames at 0.5x over ~1s, got {half_frames}"
    );

    let double_frames = run_at_speed(super::PlaybackSpeed::X2, 31);
    assert!(
        (56..=62).contains(&double_frames),
        "expected ~60 frames at 2x over ~0.5s, got {double_frames}"
    );

    let mut state = AppState::with_cache_budget(0, Some(PathBuf::from("60fps.mp4")), 65536);
    let _ = state.handle_bg_event(BgEvent::ConfigLoaded, 10);
    let _ = state.handle_bg_event(BgEvent::FfmpegInitOk, 20);
    let gen_id = state.active_generation_id;
    let _ = state.handle_bg_event(
        BgEvent::LoadComplete {
            generation_id: gen_id,
            metadata: Box::new(sample_meta()),
            index,
            frame0: frame(0, 64),
        },
        30,
    );
    let _ = state.tick(MIN_SPLASH_MS);
    let _ = state.tick(MIN_SPLASH_MS + TRANSITION_MS);
    let t0 = MIN_SPLASH_MS + TRANSITION_MS + 100;
    let _ = state.toggle_play(t0);
    for tick_i in 1..=30u64 {
        let now = t0 + tick_i * 16;
        for act in state.tick(now) {
            if let WorkerAction::DecodeTarget {
                generation_id,
                target_index,
                ..
            } = act
            {
                let _ = state.handle_bg_event(
                    BgEvent::FrameDecoded {
                        generation_id,
                        target_index,
                        frames: vec![frame(target_index, 64)],
                    },
                    now,
                );
            }
        }
    }
    let mid_time = t0 + 30 * 16;
    let frame_at_switch = match &state.phase {
        AppPhase::Ready { session, .. } => session.displayed_frame,
        _ => panic!("expected Ready"),
    };
    state.set_playback_speed(super::PlaybackSpeed::X0_25, mid_time);
    let _ = state.tick(mid_time + 16);
    if let AppPhase::Ready { session, .. } = &state.phase {
        assert_eq!(session.displayed_frame, frame_at_switch);
        assert_eq!(session.play_anchor_wall_ms, Some(mid_time));
    } else {
        panic!("expected Ready");
    }

    assert_eq!(
        super::PlaybackSpeed::X0_1.slower(),
        super::PlaybackSpeed::X0_1
    );
    assert_eq!(super::PlaybackSpeed::X4.faster(), super::PlaybackSpeed::X4);
}

#[test]
fn non_destructive_reload_restores_previous_session_on_failure_and_cancel() {
    let mut state = boot_to_ready(15, 1024);
    let prev_gen = state.active_generation_id;
    if let AppPhase::Ready { session, .. } = &mut state.phase {
        session.session_id = Some("S01".to_string());
        session.slate_alias = Some("A01".to_string());
        session.t0_frame = Some(2);
        session
            .tracking
            .confirm_center(2, 66, 0.066, crate::tracking::Point2D::new(100.0, 120.0));
    }

    let action = state.open_file(PathBuf::from("broken.mp4"));
    assert!(matches!(action, Some(WorkerAction::StartLoad { .. })));
    let load_gen = state.active_generation_id;
    assert_ne!(load_gen, prev_gen);

    let _ = state.handle_bg_event(
        BgEvent::LoadFailed {
            generation_id: load_gen,
            error: DecodeError::DecodeFailed("corrupt".to_string()),
        },
        3000,
    );

    assert_eq!(state.active_generation_id, prev_gen);
    match &state.phase {
        AppPhase::Ready { session, .. } => {
            assert_eq!(session.session_id.as_deref(), Some("S01"));
            assert_eq!(session.slate_alias.as_deref(), Some("A01"));
            assert_eq!(session.t0_frame, Some(2));
            assert_eq!(session.tracking.confirmed_samples().len(), 1);
        }
        other => panic!("expected previous Ready session restored, got {other:?}"),
    }
    assert!(state.status_notice.is_some());

    let _ = state.open_file(PathBuf::from("cancel_me.mp4"));
    state.cancel_current();
    assert!(matches!(state.phase, AppPhase::Ready { .. }));
}

#[test]
fn single_step_undo_and_toast_timer_preserve_idle_cpu_zero() {
    let mut state = boot_to_ready(15, 1024);
    assert_eq!(state.next_repaint_delay_ms(3000), None);

    if let AppPhase::Ready { session, .. } = &mut state.phase {
        session.record_undo_point(1, "point #1");
        session
            .tracking
            .confirm_center(1, 33, 0.033, crate::tracking::Point2D::new(40.0, 50.0));
    }
    let undone = state.undo_last_action(3000);
    assert_eq!(undone.as_deref(), Some("point #1"));
    assert_eq!(
        state.next_repaint_delay_ms(3000),
        Some(UNDO_TOAST_DURATION_MS)
    );
    assert_eq!(state.next_repaint_delay_ms(4000), Some(500));

    let _ = state.tick(3000 + UNDO_TOAST_DURATION_MS);
    assert!(state.status_notice.is_none());
    assert_eq!(
        state.next_repaint_delay_ms(3000 + UNDO_TOAST_DURATION_MS),
        None
    );

    assert!(state.undo_last_action(5000).is_none());

    state.set_t0();
    state.set_t1();
    assert_eq!(state.undo_last_action(5100).as_deref(), Some("t1"));
    if let AppPhase::Ready { session, .. } = &state.phase {
        assert_eq!(session.t0_frame, Some(0));
        assert_eq!(session.t1_frame, None);
    }
}

#[test]
fn slate_alias_three_way_guard_handles_keep_reset_and_cancel() {
    let mut state = boot_to_ready(15, 1024);
    let AppPhase::Ready { session, .. } = &mut state.phase else {
        panic!("expected Ready");
    };
    assert!(!session.request_slate_alias_change(Some("CLIP_A".to_string())));
    assert_eq!(session.slate_alias.as_deref(), Some("CLIP_A"));

    session.t0_frame = Some(1);
    session
        .tracking
        .confirm_center(1, 33, 0.033, crate::tracking::Point2D::new(10.0, 20.0));

    assert!(session.request_slate_alias_change(Some("CLIP_B".to_string())));
    assert!(session.slate_alias_guard.is_some());
    session.resolve_slate_alias_guard(SlateAliasChangeChoice::Cancel);
    assert_eq!(session.slate_alias.as_deref(), Some("CLIP_A"));
    assert_eq!(session.tracking.confirmed_samples().len(), 1);

    assert!(session.request_slate_alias_change(Some("CLIP_B".to_string())));
    session.resolve_slate_alias_guard(SlateAliasChangeChoice::KeepData);
    assert_eq!(session.slate_alias.as_deref(), Some("CLIP_B"));
    assert_eq!(session.tracking.confirmed_samples().len(), 1);

    assert!(session.request_slate_alias_change(Some("CLIP_C".to_string())));
    session.resolve_slate_alias_guard(SlateAliasChangeChoice::ResetClip);
    assert_eq!(session.slate_alias.as_deref(), Some("CLIP_C"));
    assert_eq!(session.tracking.confirmed_samples().len(), 0);
    assert_eq!(session.t0_frame, None);
}

#[test]
fn export_validation_separates_blocking_errors_from_soft_warnings() {
    let mut state = boot_to_ready(20, 1024);
    let gen_id = state.active_generation_id;
    let _ = state.handle_bg_event(
        BgEvent::VideoSha256Ready {
            generation_id: gen_id + 99,
            sha256: "f".repeat(64),
        },
        3100,
    );
    let AppPhase::Ready { session, .. } = &mut state.phase else {
        panic!("expected Ready");
    };
    assert_eq!(session.video_sha256, VideoSha256Status::Pending);

    let report = session.validate_for_export("", "bad\x07alias");
    assert!(report.has_blocking());
    assert!(report.has_warnings());
    assert!(report
        .issues
        .contains(&ExportValidationIssue::MissingSessionId));
    assert!(report
        .issues
        .iter()
        .any(|i| matches!(i, ExportValidationIssue::InvalidSlateAlias(_))));

    session.video_sha256 = VideoSha256Status::Ready("a".repeat(64));
    session.tracking.calibration_p1 = Some(crate::tracking::Point2D::new(0.0, 0.0));
    session.tracking.calibration_p2 = Some(crate::tracking::Point2D::new(100.0, 0.0));
    session.tracking.calibration_length_m = 1.0;
    for i in 0..7usize {
        session.tracking.confirm_center(
            i,
            i as i64 * 33,
            i as f64 * 0.033,
            crate::tracking::Point2D::new(10.0 + i as f64 * 5.0, 20.0),
        );
    }
    session.recompute_cfr_report();
    let clean = session.validate_for_export("S01", "A01");
    assert!(
        clean.is_clean(),
        "expected clean report, got {:?}",
        clean.issues
    );
}
