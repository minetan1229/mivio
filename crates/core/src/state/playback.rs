use super::{AppPhase, AppState, PlaybackSpeed, WorkerAction, REPEAT_INTERVAL_MS};

impl AppState {
    pub fn step(&mut self, delta: i64) -> Option<WorkerAction> {
        let target = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            session.is_playing = false;
            session.play_anchor_wall_ms = None;
            session.play_anchor_pts = None;
            let max_idx = session.total_frames().saturating_sub(1);
            let next = (session.target_frame as i64 + delta).clamp(0, max_idx as i64) as usize;
            session.target_frame = next;
            next
        };
        self.request_frame_internal(target)
    }

    pub fn step_hold_repeat(&mut self, delta: i64, now_ms: u64) -> Option<WorkerAction> {
        let can_step = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            if session.in_flight || session.displayed_frame != session.target_frame {
                return None;
            }
            if let Some(last) = session.last_repeat_ms {
                if now_ms.saturating_sub(last) < REPEAT_INTERVAL_MS {
                    return None;
                }
            }
            session.last_repeat_ms = Some(now_ms);
            true
        };
        if can_step {
            self.step(delta)
        } else {
            None
        }
    }

    pub fn release_key_hold(&mut self) {
        if let AppPhase::Ready { session, .. } = &mut self.phase {
            session.last_repeat_ms = None;
        }
    }

    pub fn jump_to(&mut self, frame_index: usize) -> Option<WorkerAction> {
        let target = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            session.is_playing = false;
            session.play_anchor_wall_ms = None;
            session.play_anchor_pts = None;
            let clamped = frame_index.min(session.total_frames().saturating_sub(1));
            session.target_frame = clamped;
            clamped
        };
        self.request_frame_internal(target)
    }

    pub fn toggle_play(&mut self, now_ms: u64) -> Option<WorkerAction> {
        let restart_zero = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            if session.is_playing {
                session.is_playing = false;
                session.play_anchor_wall_ms = None;
                session.play_anchor_pts = None;
                return None;
            }
            let max_idx = session.total_frames().saturating_sub(1);
            if session.displayed_frame >= max_idx && max_idx > 0 {
                session.target_frame = 0;
                session.is_playing = true;
                session.play_anchor_wall_ms = Some(now_ms);
                session.play_anchor_pts = Some(session.index.first_pts());
                true
            } else if max_idx > 0 {
                session.is_playing = true;
                session.play_anchor_wall_ms = Some(now_ms);
                session.play_anchor_pts =
                    session.index.entry(session.displayed_frame).map(|e| e.pts);
                false
            } else {
                false
            }
        };

        if restart_zero {
            self.request_frame_internal(0)
        } else {
            None
        }
    }

    pub fn set_playback_speed(&mut self, speed: PlaybackSpeed, now_ms: u64) {
        self.playback_speed = speed;
        if let AppPhase::Ready { session, .. } = &mut self.phase {
            if session.is_playing {
                session.play_anchor_wall_ms = Some(now_ms);
                session.play_anchor_pts = session
                    .index
                    .entry(session.displayed_frame)
                    .map(|e| e.pts)
                    .or_else(|| Some(session.index.first_pts()));
            }
        }
    }

    pub fn step_playback_speed(&mut self, faster: bool, now_ms: u64) -> PlaybackSpeed {
        let next = if faster {
            self.playback_speed.faster()
        } else {
            self.playback_speed.slower()
        };
        self.set_playback_speed(next, now_ms);
        next
    }

    pub fn set_t0(&mut self) {
        if let AppPhase::Ready { session, .. } = &mut self.phase {
            session.record_undo_t0("t0");
            session.t0_frame = Some(session.displayed_frame);
        }
    }

    pub fn clear_t0(&mut self) {
        if let AppPhase::Ready { session, .. } = &mut self.phase {
            session.record_undo_t0("t0");
            session.t0_frame = None;
        }
    }

    pub fn set_t1(&mut self) {
        if let AppPhase::Ready { session, .. } = &mut self.phase {
            session.record_undo_t1("t1");
            session.t1_frame = Some(session.displayed_frame);
        }
    }

    pub fn clear_t1(&mut self) {
        if let AppPhase::Ready { session, .. } = &mut self.phase {
            session.record_undo_t1("t1");
            session.t1_frame = None;
        }
    }

    pub fn undo_last_action(&mut self, now_ms: u64) -> Option<String> {
        let label = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            session.apply_undo()?
        };
        self.set_timed_notice(
            format!("Undid {label}"),
            now_ms,
            super::UNDO_TOAST_DURATION_MS,
        );
        Some(label)
    }

    pub fn jump_t0(&mut self) -> Option<WorkerAction> {
        let t0 = match &self.phase {
            AppPhase::Ready { session, .. } => session.t0_frame?,
            _ => return None,
        };
        self.jump_to(t0)
    }

    pub(super) fn advance_playback(&mut self, now_ms: u64) -> Option<WorkerAction> {
        let next_target = {
            let AppPhase::Ready { session, .. } = &mut self.phase else {
                return None;
            };
            if !session.is_playing || session.in_flight {
                return None;
            }
            let max_idx = session.total_frames().saturating_sub(1);
            if session.displayed_frame >= max_idx {
                session.is_playing = false;
                session.play_anchor_wall_ms = None;
                session.play_anchor_pts = None;
                return None;
            }
            let anchor_wall = match session.play_anchor_wall_ms {
                Some(w) => w,
                None => {
                    session.play_anchor_wall_ms = Some(now_ms);
                    now_ms
                }
            };
            let anchor_pts = match session.play_anchor_pts {
                Some(p) => p,
                None => {
                    let p = session
                        .index
                        .entry(session.displayed_frame)
                        .map(|e| e.pts)
                        .unwrap_or_else(|| session.index.first_pts());
                    session.play_anchor_pts = Some(p);
                    p
                }
            };
            let elapsed_ms = i128::from(now_ms.saturating_sub(anchor_wall));
            let tb = session.index.time_base();
            let mut due_idx = session.displayed_frame;
            for idx in (session.displayed_frame + 1)..=max_idx {
                let Some(entry) = session.index.entry(idx) else {
                    break;
                };
                let delta_pts = entry.pts.saturating_sub(anchor_pts);
                let frame_due_ms = self.playback_speed.due_wall_ms(delta_pts, tb).unwrap_or(0);
                if frame_due_ms <= elapsed_ms {
                    due_idx = idx;
                } else {
                    break;
                }
            }
            if due_idx == session.displayed_frame {
                return None;
            }
            session.target_frame = due_idx;
            due_idx
        };
        self.request_frame_internal(next_target)
    }

    pub(super) fn request_frame_internal(&mut self, target_index: usize) -> Option<WorkerAction> {
        let AppPhase::Ready {
            generation_id,
            session,
        } = &mut self.phase
        else {
            return None;
        };

        if let Some(cached) = session.cache.get(target_index) {
            session.displayed_frame = target_index;
            session.current_frame = Some(cached);
            session.pending_target = None;
            return None;
        }

        if session.in_flight {
            session.pending_target = Some(target_index);
            return None;
        }

        session.in_flight = true;
        let keyframe_index = session.index.nearest_keyframe_at_or_before(target_index);
        Some(WorkerAction::DecodeTarget {
            generation_id: *generation_id,
            keyframe_index,
            target_index,
            cancel_token: self.cancel_token.clone(),
        })
    }
}
