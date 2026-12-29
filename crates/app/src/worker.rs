use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};

use mivio_core::cache::DecodedFrame;
use mivio_core::index::FrameIndexTable;
use mivio_core::ports::{DecodeError, FrameDecoder};
use mivio_core::sidecar_json::{
    format_tracking_sidecar_json, ProducerInfo, SidecarExportPayload, SourceTableRef,
    VideoSidecarInfo, PRODUCER_NAME,
};
use mivio_core::state::{BgEvent, ExportBundleRequest, LoadPhase, WorkerAction};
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
    ComputeVideoSha256 {
        generation_id: u64,
        path: PathBuf,
        cancel_token: Arc<AtomicBool>,
    },
    ExportBundle(Box<ExportBundleRequest>),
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
            WorkerAction::ComputeVideoSha256 {
                generation_id,
                path,
                cancel_token,
            } => WorkerCommand::ComputeVideoSha256 {
                generation_id,
                path,
                cancel_token,
            },
            WorkerAction::ExportBundle(req) => WorkerCommand::ExportBundle(req),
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
            WorkerCommand::ComputeVideoSha256 {
                generation_id,
                path,
                cancel_token,
            } => {
                let hash_tx = evt_tx.clone();
                let hash_ctx = ctx.clone();
                if let Err(e) = thread::Builder::new()
                    .name("mivio-sha256".to_string())
                    .spawn(move || {
                        match crate::adapters::compute_file_sha256(&path, &cancel_token) {
                            Ok(sha256) => {
                                send_event(
                                    &hash_tx,
                                    &hash_ctx,
                                    BgEvent::VideoSha256Ready {
                                        generation_id,
                                        sha256,
                                    },
                                );
                            }
                            Err(error) => {
                                if !cancel_token.load(Ordering::Acquire) {
                                    send_event(
                                        &hash_tx,
                                        &hash_ctx,
                                        BgEvent::VideoSha256Failed {
                                            generation_id,
                                            error,
                                        },
                                    );
                                }
                            }
                        }
                    })
                {
                    send_event(
                        &evt_tx,
                        &ctx,
                        BgEvent::VideoSha256Failed {
                            generation_id,
                            error: format!("Failed to spawn SHA-256 worker: {e}"),
                        },
                    );
                }
            }
            WorkerCommand::ExportBundle(req) => {
                let exp_tx = evt_tx.clone();
                let exp_ctx = ctx.clone();
                if let Err(e) = thread::Builder::new()
                    .name("mivio-export".to_string())
                    .spawn(move || match execute_export_bundle(&req) {
                        Ok(()) => {
                            send_event(
                                &exp_tx,
                                &exp_ctx,
                                BgEvent::ExportBundleComplete {
                                    table_path: req.table_path,
                                    json_path: req.json_path,
                                },
                            );
                        }
                        Err(err) => {
                            send_event(&exp_tx, &exp_ctx, BgEvent::ExportBundleFailed(err));
                        }
                    })
                {
                    send_event(
                        &evt_tx,
                        &ctx,
                        BgEvent::ExportBundleFailed(format!("Failed to spawn export worker: {e}")),
                    );
                }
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

fn execute_export_bundle(req: &ExportBundleRequest) -> Result<(), String> {
    let never_cancel = AtomicBool::new(false);
    let video_sha256 = match &req.cached_video_sha256 {
        Some(sha) => sha.clone(),
        None => crate::adapters::compute_file_sha256(&req.video_path, &never_cancel)?,
    };
    let table_bytes = req.table_content.as_bytes();
    let table_sha256 = crate::adapters::compute_bytes_sha256(table_bytes);
    let point_refs: Vec<&mivio_core::tracking::TrackingPoint> =
        req.tracking_points.iter().collect();

    let payload = SidecarExportPayload {
        exported_at_utc: &req.exported_at_utc,
        producer: ProducerInfo {
            name: PRODUCER_NAME,
            version: &req.producer_version,
        },
        video: VideoSidecarInfo {
            relative_path: &req.video_relative_path,
            width_px: req.width_px,
            height_px: req.height_px,
            rotation_deg: req.rotation_deg,
            time_base_num: req.time_base_num,
            time_base_den: req.time_base_den,
            first_pts_ticks: req.first_pts_ticks,
            nominal_fps: req.nominal_fps,
            sha256: &video_sha256,
        },
        sar_num: req.sar_num,
        sar_den: req.sar_den,
        sar_status: req.sar_status,
        rotation_applied_to_points: req.rotation_applied_to_points,
        session_id: req.session_id.as_deref(),
        slate_alias: req.slate_alias.as_deref(),
        t0: req.t0,
        cfr_report: &req.cfr_report,
        calibration: req.calibration,
        scale_px_per_m: req.scale_px_per_m,
        floor_line: req.floor_line,
        tracking_points: &point_refs,
        kinematics: req.kinematics.as_ref(),
        source_table: Some(SourceTableRef {
            format: req.table_format,
            sha256: &table_sha256,
        }),
    };

    let json_content = format_tracking_sidecar_json(&payload)
        .map_err(|e| format!("JSON serialization error: {e}"))?;
    crate::adapters::write_atomic_pair(
        &req.table_path,
        table_bytes,
        &req.json_path,
        json_content.as_bytes(),
    )?;
    Ok(())
}
