use super::{AppPhase, AppState, ErrorKind, LoadPhase, WorkerAction, MIN_SPLASH_MS};

impl AppState {
    pub fn skip_boot_anim(&mut self, now_ms: u64) -> Vec<WorkerAction> {
        if let AppPhase::Booting { skip_requested, .. } = &mut self.phase {
            *skip_requested = true;
        }
        let mut actions = Vec::new();
        self.try_advance_boot(now_ms, &mut actions);
        actions
    }

    pub(super) fn try_advance_boot(&mut self, now_ms: u64, _actions: &mut Vec<WorkerAction>) {
        let should_transition = match &self.phase {
            AppPhase::Booting {
                started_ms,
                config_loaded,
                ffmpeg_ready,
                skip_requested,
                ..
            } => {
                let core_ready = *config_loaded && *ffmpeg_ready;
                let splash_done =
                    *skip_requested || now_ms.saturating_sub(*started_ms) >= MIN_SPLASH_MS;
                core_ready && splash_done
            }
            _ => false,
        };

        if !should_transition {
            return;
        }

        let old = std::mem::replace(&mut self.phase, AppPhase::Idle);
        if let AppPhase::Booting {
            cli_path,
            cli_generation,
            cli_load_phase,
            cli_scanned_packets,
            cli_progress,
            cli_ready,
            cli_error,
            ..
        } = old
        {
            let next_phase = if let Some(session) = cli_ready {
                AppPhase::Ready {
                    generation_id: cli_generation.unwrap_or(self.active_generation_id),
                    session,
                }
            } else if let Some(err) = cli_error {
                AppPhase::Error {
                    generation_id: cli_generation.unwrap_or(self.active_generation_id),
                    kind: ErrorKind::LoadFailed,
                    message: err.to_string(),
                    recoverable: true,
                }
            } else if let (Some(path), Some(gen_id)) = (cli_path, cli_generation) {
                AppPhase::LoadingVideo {
                    generation_id: gen_id,
                    path,
                    phase: cli_load_phase.unwrap_or(LoadPhase::OpeningContainer),
                    scanned_packets: cli_scanned_packets,
                    progress: cli_progress,
                    previous: None,
                }
            } else {
                AppPhase::Idle
            };

            self.phase = AppPhase::Transitioning {
                started_ms: now_ms,
                next: Box::new(next_phase),
            };
        }
    }
}
