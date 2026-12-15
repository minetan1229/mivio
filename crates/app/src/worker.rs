use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};

use mivio_core::index::FrameIndexTable;
use mivio_core::ports::{DecodeError, FrameDecoder};
use mivio_core::state::{BgEvent, LoadPhase, WorkerAction};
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
    Shutdown,
}

pub struct WorkerHandle {
    tx: mpsc::Sender<WorkerCommand>,
    rx: mpsc::Receiver<BgEvent>,
    join: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<BgEvent>();

        let join = thread::spawn(move || {
            worker_loop(cmd_rx, evt_tx, ctx);
        });

        let _ = cmd_tx.send(WorkerCommand::BootInit);

        Self {
            tx: cmd_tx,
            rx: evt_rx,
            join: Some(join),
        }
    }

    pub fn dispatch(&self, action: WorkerAction) {
        let cmd = match action {
            WorkerAction::StartLoad {
                generation_id,
                path,
                cancel_token,
            } => WorkerCommand::Load {
                generation_id,
                path,
                cancel_token,
            },
            WorkerAction::DecodeTarget {
                generation_id,
                keyframe_index,
                target_index,
                cancel_token,
            } => WorkerCommand::Decode {
                generation_id,
                keyframe_index,
                target_index,
                cancel_token,
            },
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
        let _ = self.tx.send(WorkerCommand::Shutdown);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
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
    let mut active_decoder: Option<(u64, FfmpegDecoder, FrameIndexTable)> = None;

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            WorkerCommand::BootInit => {
                send_event(&evt_tx, &ctx, BgEvent::ConfigLoaded);
                init_ffmpeg();
                send_event(&evt_tx, &ctx, BgEvent::FfmpegInitOk);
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

                let index_for_ui = index.clone();
                active_decoder = Some((generation_id, decoder, index));
                send_event(
                    &evt_tx,
                    &ctx,
                    BgEvent::LoadComplete {
                        generation_id,
                        metadata: Box::new(metadata),
                        index: Box::new(index_for_ui),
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
            WorkerCommand::Shutdown => break,
        }
    }
}
