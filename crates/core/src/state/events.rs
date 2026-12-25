use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::cache::DecodedFrame;
use crate::ports::DecodeError;

use super::{AppPhase, AppState, BgEvent, ErrorKind, LoadPhase, VideoSession, WorkerAction};

impl AppState {
    pub fn handle_bg_event(&mut self, event: BgEvent, now_ms: u64) -> Vec<WorkerAction> {
        let mut actions = Vec::new();
        match event {
            BgEvent::ConfigLoaded => {
                if let AppPhase::Booting { config_loaded, .. } = &mut self.phase {
                    *config_loaded = true;
                }
                self.try_advance_boot(now_ms, &mut actions);
            }
            BgEvent::FfmpegInitOk => {
                let cli_to_start = if let AppPhase::Booting {
                    ffmpeg_ready,
                    cli_path,
                    cli_generation,
                    cli_load_phase,
                    ..
                } = &mut self.phase
                {
                    *ffmpeg_ready = true;
                    if let Some(path) = cli_path.clone() {
                        self.active_generation_id += 1;
                        self.cancel_token = Arc::new(AtomicBool::new(false));
                        *cli_generation = Some(self.active_generation_id);
                        *cli_load_phase = Some(LoadPhase::OpeningContainer);
                        Some((self.active_generation_id, path, self.cancel_token.clone()))
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some((generation_id, path, cancel_token)) = cli_to_start {
                    actions.push(WorkerAction::StartLoad {
                        generation_id,
                        path,
                        cancel_token,
                    });
                }
                self.try_advance_boot(now_ms, &mut actions);
            }
            BgEvent::FfmpegInitFailed(msg) => {
                self.phase = AppPhase::Error {
                    generation_id: self.active_generation_id,
                    kind: ErrorKind::FfmpegInit,
                    message: msg,
                    recoverable: false,
                };
            }
            BgEvent::FontsLoaded(_)
            | BgEvent::UpdateAvailable(_)
            | BgEvent::UpdateCheckFinished(_)
            | BgEvent::UpdateLaunched(_)
            | BgEvent::UpdateFailed(_) => {}
            BgEvent::StatusNotice(msg) => {
                self.status_notice = Some(msg);
            }
            BgEvent::LoadProgress {
                generation_id,
                phase,
                scanned_packets,
                progress,
            } => {
                if generation_id != self.active_generation_id {
                    return actions;
                }
                match &mut self.phase {
                    AppPhase::Booting {
                        cli_load_phase,
                        cli_scanned_packets,
                        cli_progress,
                        ..
                    } => {
                        *cli_load_phase = Some(phase);
                        *cli_scanned_packets = scanned_packets;
                        *cli_progress = progress;
                    }
                    AppPhase::LoadingVideo {
                        phase: p,
                        scanned_packets: s,
                        progress: pr,
                        ..
                    } => {
                        *p = phase;
                        *s = scanned_packets;
                        *pr = progress;
                    }
                    AppPhase::Transitioning { next, .. } => {
                        if let AppPhase::LoadingVideo {
                            phase: p,
                            scanned_packets: s,
                            progress: pr,
                            ..
                        } = next.as_mut()
                        {
                            *p = phase;
                            *s = scanned_packets;
                            *pr = progress;
                        }
                    }
                    _ => {}
                }
            }
            BgEvent::LoadComplete {
                generation_id,
                metadata,
                index,
                frame0,
            } => {
                if generation_id != self.active_generation_id {
                    return actions;
                }
                let session = Box::new(VideoSession::new(
                    *metadata,
                    index,
                    frame0,
                    self.cache_budget_bytes,
                ));
                match &mut self.phase {
                    AppPhase::Booting { cli_ready, .. } => {
                        *cli_ready = Some(session);
                        self.try_advance_boot(now_ms, &mut actions);
                    }
                    AppPhase::LoadingVideo { .. } => {
                        self.phase = AppPhase::Ready {
                            generation_id,
                            session,
                        };
                    }
                    AppPhase::Transitioning { next, .. } => {
                        if matches!(next.as_ref(), AppPhase::LoadingVideo { .. }) {
                            **next = AppPhase::Ready {
                                generation_id,
                                session,
                            };
                        }
                    }
                    _ => {}
                }
            }
            BgEvent::LoadFailed {
                generation_id,
                error,
            } => {
                if generation_id != self.active_generation_id {
                    return actions;
                }
                if matches!(error, DecodeError::Cancelled) {
                    return actions;
                }
                match &mut self.phase {
                    AppPhase::Booting { cli_error, .. } => {
                        *cli_error = Some(error);
                        self.try_advance_boot(now_ms, &mut actions);
                    }
                    AppPhase::LoadingVideo { .. } => {
                        self.phase = AppPhase::Error {
                            generation_id,
                            kind: ErrorKind::LoadFailed,
                            message: error.to_string(),
                            recoverable: true,
                        };
                    }
                    AppPhase::Transitioning { next, .. } => {
                        if matches!(next.as_ref(), AppPhase::LoadingVideo { .. }) {
                            **next = AppPhase::Error {
                                generation_id,
                                kind: ErrorKind::LoadFailed,
                                message: error.to_string(),
                                recoverable: true,
                            };
                        }
                    }
                    AppPhase::Ready { session, .. } => {
                        session.in_flight = false;
                        session.target_frame = session.displayed_frame;
                        session.is_playing = false;
                        session.play_anchor_wall_ms = None;
                        session.play_anchor_pts = None;
                        session.pending_target = None;
                        self.status_notice = Some(error.to_string());
                    }
                    _ => {}
                }
            }
            BgEvent::DecodeFailed {
                generation_id,
                target_index,
                error,
            } => {
                if generation_id != self.active_generation_id {
                    return actions;
                }
                if matches!(error, DecodeError::Cancelled) {
                    return actions;
                }
                if let AppPhase::Ready { session, .. } = &mut self.phase {
                    session.in_flight = false;
                    session.target_frame = session.displayed_frame;
                    session.is_playing = false;
                    session.play_anchor_wall_ms = None;
                    session.play_anchor_pts = None;
                    session.pending_target = None;
                    self.status_notice =
                        Some(format!("Decode failed at frame #{target_index}: {error}"));
                }
            }
            BgEvent::FrameDecoded {
                generation_id,
                target_index,
                frames,
            } => {
                if generation_id != self.active_generation_id {
                    return actions;
                }
                if let AppPhase::Ready { session, .. } = &mut self.phase {
                    session.in_flight = false;
                    let mut chosen: Option<Arc<DecodedFrame>> = None;
                    for frame in frames {
                        if frame.index == target_index {
                            chosen = Some(frame.clone());
                        }
                        session.cache.insert_near(frame, target_index);
                    }
                    if let Some(frame) = chosen {
                        session.displayed_frame = frame.index;
                        session.current_frame = Some(frame);
                    } else {
                        session.target_frame = session.displayed_frame;
                        session.is_playing = false;
                        session.play_anchor_wall_ms = None;
                        session.play_anchor_pts = None;
                        self.status_notice =
                            Some(format!("Frame #{target_index} could not be decoded"));
                    }
                    if let Some(next_target) = session.pending_target.take() {
                        if next_target != session.displayed_frame {
                            if let Some(action) = self.request_frame_internal(next_target) {
                                actions.push(action);
                            }
                        }
                    }
                }
            }
        }
        actions
    }
}
