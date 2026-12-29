use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};

use mivio_core::cache::DecodedFrame;
use mivio_core::index::FrameIndexTable;
use mivio_core::ports::{DecodeError, FrameDecoder};
use mivio_core::state::{BgEvent, LoadPhase, WorkerAction};
use mivio_core::update::UpdateReleaseInfo;
use mivio_decoder_ffmpeg::{init_ffmpeg, FfmpegDecoder};

enum WorkerCommand {
    BootInit,
    Load {
        generation_id: u64,
        path: PathBuf,
        cancel_token: Arc<AtomicBool>,
    },
    Decode {
        generation_id: u64,
        keyframe_index: usize,
        target_index: usize,
        cancel_token: Arc<AtomicBool>,
    },
    SavePng {
        path: PathBuf,
        frame: Arc<DecodedFrame>,
    },
    SaveTrackingJson {
        path: PathBuf,
        content: String,
    },
    CheckForUpdates,
    InstallUpdate(UpdateReleaseInfo),
    Shutdown,
}

pub struct WorkerHandle {
    tx: mpsc::Sender<WorkerCommand>,
    rx: mpsc::Receiver<BgEvent>,
    active_cancel: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    join: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<BgEvent>();
        let active_cancel = Arc::new(Mutex::new(None));

        let join = thread::spawn(move || {
            worker_loop(cmd_rx, evt_tx, ctx);
        });

        let _ = cmd_tx.send(WorkerCommand::BootInit);

        Self {
            tx: cmd_tx,
            rx: evt_rx,
            active_cancel,
            join: Some(join),
        }
    }

    pub fn dispatch(&self, action: WorkerAction) {
        let cmd = match action {
            WorkerAction::StartLoad {
                generation_id,
                path,
                cancel_token,
            } => {
                if let Ok(mut guard) = self.active_cancel.lock() {
                    *guard = Some(cancel_token.clone());
                }
                WorkerCommand::Load {
                    generation_id,
                    path,
                    cancel_token,
                }
            }
            WorkerAction::DecodeTarget {
                generation_id,
                keyframe_index,
                target_index,
                cancel_token,
            } => {
                if let Ok(mut guard) = self.active_cancel.lock() {
                    *guard = Some(cancel_token.clone());
                }
                WorkerCommand::Decode {
                    generation_id,
                    keyframe_index,
                    target_index,
                    cancel_token,
                }
            }
            WorkerAction::SavePng { path, frame } => WorkerCommand::SavePng { path, frame },
            WorkerAction::SaveTrackingJson { path, content } => {
                WorkerCommand::SaveTrackingJson { path, content }
            }
            WorkerAction::ComputeVideoSha256 { .. } | WorkerAction::ExportBundle(_) => return,
            WorkerAction::CheckForUpdates => WorkerCommand::CheckForUpdates,
            WorkerAction::InstallUpdate(info) => WorkerCommand::InstallUpdate(info),
        };
        let _ = self.tx.send(cmd);
    }

    pub fn drain_events(&self) -> Vec<BgEvent> {
        let mut out = Vec::new();
        while let Ok(evt) = self.rx.try_recv() {
            out.push(evt);
        }
        out
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        if let Ok(guard) = self.active_cancel.lock() {
            if let Some(token) = guard.as_ref() {
                token.store(true, Ordering::Release);
            }
        }
        let _ = self.tx.send(WorkerCommand::Shutdown);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_update_check(upd_tx: mpsc::Sender<BgEvent>, upd_ctx: egui::Context, cleanup_stale: bool) {
    let _ = thread::Builder::new()
        .name("mivio-update-check".to_string())
        .spawn(move || {
            if cleanup_stale {
                crate::updater::cleanup_stale_installers();
            }
            let status = crate::updater::check_latest_release_detailed(env!("CARGO_PKG_VERSION"));
            if let Some(info) = status.available.clone() {
                send_event(&upd_tx, &upd_ctx, BgEvent::UpdateAvailable(info));
            }
            send_event(&upd_tx, &upd_ctx, BgEvent::UpdateCheckFinished(status));
        });
}

fn send_event(tx: &mpsc::Sender<BgEvent>, ctx: &egui::Context, event: BgEvent) {
    let _ = tx.send(event);
    ctx.request_repaint();
}

fn worker_loop(
    cmd_rx: mpsc::Receiver<WorkerCommand>,
    evt_tx: mpsc::Sender<BgEvent>,
    ctx: egui::Context,
) {
    let mut active_decoder: Option<(u64, FfmpegDecoder, Arc<FrameIndexTable>)> = None;

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            WorkerCommand::BootInit => {
                send_event(&evt_tx, &ctx, BgEvent::ConfigLoaded);
                init_ffmpeg();
                send_event(&evt_tx, &ctx, BgEvent::FfmpegInitOk);
                let font = crate::adapters::load_system_cjk_font();
                send_event(&evt_tx, &ctx, BgEvent::FontsLoaded(font));
                spawn_update_check(evt_tx.clone(), ctx.clone(), true);
            }
            WorkerCommand::CheckForUpdates => {
                spawn_update_check(evt_tx.clone(), ctx.clone(), false);
            }
            WorkerCommand::InstallUpdate(info) => {
                let upd_tx = evt_tx.clone();
                let upd_ctx = ctx.clone();
                let _ = thread::Builder::new()
                    .name("mivio-update-download".to_string())
                    .spawn(
                        move || match crate::updater::download_verify_and_launch(&info) {
                            Ok(path) => {
                                send_event(&upd_tx, &upd_ctx, BgEvent::UpdateLaunched(path));
                            }
                            Err(err) => {
                                send_event(&upd_tx, &upd_ctx, BgEvent::UpdateFailed(err));
                            }
                        },
                    );
            }
            WorkerCommand::Load {
                generation_id,
                path,
                cancel_token,
            } => {
                active_decoder = None;
                if cancel_token.load(Ordering::Acquire) {
                    continue;
                }
                send_event(
                    &evt_tx,
                    &ctx,
                    BgEvent::LoadProgress {
                        generation_id,
                        phase: LoadPhase::OpeningContainer,
                        scanned_packets: 0,
                        progress: None,
                    },
                );
                let mut decoder = match FfmpegDecoder::open(&path) {
                    Ok(d) => d,
                    Err(error) => {
                        send_event(
                            &evt_tx,
                            &ctx,
                            BgEvent::LoadFailed {
                                generation_id,
                                error,
                            },
                        );
                        continue;
                    }
                };

                let scan_res = decoder.scan_index(&cancel_token, &mut |scanned, progress| {
                    send_event(
                        &evt_tx,
                        &ctx,
                        BgEvent::LoadProgress {
                            generation_id,
                            phase: LoadPhase::ScanningPackets,
                            scanned_packets: scanned,
                            progress,
                        },
                    );
                });

                let (metadata, index) = match scan_res {
                    Ok(pair) => pair,
                    Err(error) => {
                        send_event(
                            &evt_tx,
                            &ctx,
                            BgEvent::LoadFailed {
                                generation_id,
                                error,
                            },
                        );
                        continue;
                    }
                };

                send_event(
                    &evt_tx,
                    &ctx,
                    BgEvent::LoadProgress {
                        generation_id,
                        phase: LoadPhase::DecodingFrame0,
                        scanned_packets: index.len() as u64,
                        progress: Some(0.9),
                    },
                );

                let frame0 = match decoder.decode_range(0, 0, &index, &cancel_token) {
                    Ok(frames) => match frames.into_iter().find(|f| f.index == 0) {
                        Some(f) => Arc::new(f),
                        None => {
                            send_event(
                                &evt_tx,
                                &ctx,
                                BgEvent::LoadFailed {
                                    generation_id,
                                    error: DecodeError::EmptyVideoStream,
                                },
                            );
                            continue;
                        }
                    },
                    Err(error) => {
                        send_event(
                            &evt_tx,
                            &ctx,
                            BgEvent::LoadFailed {
                                generation_id,
                                error,
                            },
                        );
                        continue;
                    }
                };

                let index = Arc::new(index);
                active_decoder = Some((generation_id, decoder, Arc::clone(&index)));
                send_event(
                    &evt_tx,
                    &ctx,
                    BgEvent::LoadComplete {
                        generation_id,
                        metadata: Box::new(metadata),
                        index,
                        frame0,
                    },
                );
            }
            WorkerCommand::Decode {
                generation_id,
                keyframe_index,
                target_index,
                cancel_token,
            } => {
                if cancel_token.load(Ordering::Acquire) {
                    continue;
                }
                if let Some((active_gen, decoder, index)) = active_decoder.as_mut() {
                    if *active_gen != generation_id {
                        continue;
                    }
                    match decoder.decode_range(keyframe_index, target_index, index, &cancel_token) {
                        Ok(frames) => {
                            let arc_frames = frames.into_iter().map(Arc::new).collect();
                            send_event(
                                &evt_tx,
                                &ctx,
                                BgEvent::FrameDecoded {
                                    generation_id,
                                    target_index,
                                    frames: arc_frames,
                                },
                            );
                        }
                        Err(DecodeError::Cancelled) => {}
                        Err(error) => {
                            send_event(
                                &evt_tx,
                                &ctx,
                                BgEvent::DecodeFailed {
                                    generation_id,
                                    target_index,
                                    error,
                                },
                            );
                        }
                    }
                }
            }
            WorkerCommand::SavePng { path, frame } => {
                let notice = match crate::adapters::save_frame_png(&path, &frame) {
                    Ok(()) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        format!("Saved {name}")
                    }
                    Err(err) => err,
                };
                send_event(&evt_tx, &ctx, BgEvent::StatusNotice(notice));
            }
            WorkerCommand::SaveTrackingJson { path, content } => {
                let notice = match crate::adapters::save_text_file(&path, &content) {
                    Ok(()) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        format!("Saved {name}")
                    }
                    Err(err) => err,
                };
                send_event(&evt_tx, &ctx, BgEvent::StatusNotice(notice));
            }
            WorkerCommand::Shutdown => break,
        }
    }
}
