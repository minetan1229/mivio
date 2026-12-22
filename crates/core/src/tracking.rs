use std::ops::RangeInclusive;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
}

impl Point2D {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlightDirection {
    #[default]
    Auto,
    LeftToRight,
    RightToLeft,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalibrationSpec {
    pub p1_px: Point2D,
    pub p2_px: Point2D,
    pub length_m: f64,
}

impl CalibrationSpec {
    pub fn scale_px_per_m(&self, sar_num: u32, sar_den: u32) -> Option<f64> {
        if !self.p1_px.is_finite()
            || !self.p2_px.is_finite()
            || !self.length_m.is_finite()
            || self.length_m <= 0.0
        {
            return None;
        }
        let sar = sar_ratio(sar_num, sar_den);
        let dx = (self.p2_px.x - self.p1_px.x) * sar;
        let dy = self.p2_px.y - self.p1_px.y;
        let pixel_dist = dx.hypot(dy);
        if !pixel_dist.is_finite() || pixel_dist < 1e-6 {
            return None;
        }
        Some(pixel_dist / self.length_m)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FloorLine {
    Horizontal { y_px: f64 },
    TwoPoint { p1_px: Point2D, p2_px: Point2D },
}

impl FloorLine {
    pub fn height_above_px(&self, point: Point2D, sar_num: u32, sar_den: u32) -> Option<f64> {
        if !point.is_finite() {
            return None;
        }
        match *self {
            Self::Horizontal { y_px } => {
                if !y_px.is_finite() {
                    return None;
                }
                Some(y_px - point.y)
            }
            Self::TwoPoint { p1_px, p2_px } => {
                if !p1_px.is_finite() || !p2_px.is_finite() {
                    return None;
                }
                let sar = sar_ratio(sar_num, sar_den);
                let mut ax = p1_px.x * sar;
                let mut ay = p1_px.y;
                let mut bx = p2_px.x * sar;
                let mut by = p2_px.y;
                if bx < ax {
                    std::mem::swap(&mut ax, &mut bx);
                    std::mem::swap(&mut ay, &mut by);
                }
                let dx = bx - ax;
                let dy = by - ay;
                if dx.abs() < 1e-6 {
                    return None;
                }
                let len = dx.hypot(dy);
                if !len.is_finite() || len < 1e-6 {
                    return None;
                }
                let px = point.x * sar;
                let py = point.y;
                let height_px = ((px - ax) * dy - (py - ay) * dx) / len;
                if height_px.is_finite() {
                    Some(height_px)
                } else {
                    None
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackingPoint {
    pub frame_index: usize,
    pub pts_ticks: i64,
    pub pts_sec: f64,
    pub center_px: Option<Point2D>,
    pub candidate_px: Option<Point2D>,
    pub nose_px: Option<Point2D>,
    pub tail_px: Option<Point2D>,
    pub confirmed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackingSession {
    pub calibration_p1: Option<Point2D>,
    pub calibration_p2: Option<Point2D>,
    pub calibration_length_m: f64,
    pub floor_p1: Option<Point2D>,
    pub floor_p2: Option<Point2D>,
    pub floor_horizontal_only: bool,
    pub direction_override: FlightDirection,
    pub samples: Vec<TrackingPoint>,
}

impl Default for TrackingSession {
    fn default() -> Self {
        Self {
            calibration_p1: None,
            calibration_p2: None,
            calibration_length_m: 1.0,
            floor_p1: None,
            floor_p2: None,
            floor_horizontal_only: true,
            direction_override: FlightDirection::Auto,
            samples: Vec::new(),
        }
    }
}

impl TrackingSession {
    pub fn calibration_spec(&self) -> Option<CalibrationSpec> {
        Some(CalibrationSpec {
            p1_px: self.calibration_p1?,
            p2_px: self.calibration_p2?,
            length_m: self.calibration_length_m,
        })
    }

    pub fn scale_px_per_m(&self, sar_num: u32, sar_den: u32) -> Option<f64> {
        self.calibration_spec()?.scale_px_per_m(sar_num, sar_den)
    }

    pub fn floor_line(&self) -> Option<FloorLine> {
        if self.floor_horizontal_only {
            self.floor_p1.map(|p| FloorLine::Horizontal { y_px: p.y })
        } else {
            match (self.floor_p1, self.floor_p2) {
                (Some(p1_px), Some(p2_px)) => Some(FloorLine::TwoPoint { p1_px, p2_px }),
                _ => None,
            }
        }
    }

    pub fn sample(&self, frame_index: usize) -> Option<&TrackingPoint> {
        self.samples.iter().find(|s| s.frame_index == frame_index)
    }

    pub fn confirmed_samples(&self) -> Vec<&TrackingPoint> {
        self.samples
            .iter()
            .filter(|s| s.confirmed && s.center_px.is_some())
            .collect()
    }

    pub fn tracked_frame_range(&self) -> Option<RangeInclusive<usize>> {
        let confirmed = self.confirmed_samples();
        let first = confirmed.first()?.frame_index;
        let last = confirmed.last()?.frame_index;
        Some(first..=last)
    }

    pub fn set_candidate(
        &mut self,
        frame_index: usize,
        pts_ticks: i64,
        pts_sec: f64,
        candidate: Point2D,
    ) {
        let slot = self.get_or_insert_sample(frame_index, pts_ticks, pts_sec);
        if !slot.confirmed {
            slot.candidate_px = Some(candidate);
        }
    }

    pub fn confirm_center(
        &mut self,
        frame_index: usize,
        pts_ticks: i64,
        pts_sec: f64,
        center: Point2D,
    ) {
        let slot = self.get_or_insert_sample(frame_index, pts_ticks, pts_sec);
        slot.center_px = Some(center);
        slot.candidate_px = None;
        slot.confirmed = true;
    }

    pub fn confirm_candidate(&mut self, frame_index: usize) -> bool {
        if let Some(slot) = self
            .samples
            .iter_mut()
            .find(|s| s.frame_index == frame_index)
        {
            if let Some(cand) = slot.candidate_px.take() {
                slot.center_px = Some(cand);
                slot.confirmed = true;
                return true;
            }
        }
        false
    }

    pub fn set_nose(&mut self, frame_index: usize, pts_ticks: i64, pts_sec: f64, nose: Point2D) {
        let slot = self.get_or_insert_sample(frame_index, pts_ticks, pts_sec);
        slot.nose_px = Some(nose);
    }

    pub fn set_tail(&mut self, frame_index: usize, pts_ticks: i64, pts_sec: f64, tail: Point2D) {
        let slot = self.get_or_insert_sample(frame_index, pts_ticks, pts_sec);
        slot.tail_px = Some(tail);
    }

    pub fn remove_sample(&mut self, frame_index: usize) {
        self.samples.retain(|s| s.frame_index != frame_index);
    }

    pub fn clear_samples(&mut self) {
        self.samples.clear();
    }

    pub fn clear_calibration(&mut self) {
        self.calibration_p1 = None;
        self.calibration_p2 = None;
    }

    pub fn clear_floor(&mut self) {
        self.floor_p1 = None;
        self.floor_p2 = None;
    }

    pub fn reset_all(&mut self) {
        *self = Self::default();
    }

    pub fn predict_next_center(&self, target_frame_index: usize) -> Option<Point2D> {
        let confirmed = self.confirmed_samples();
        let before: Vec<&TrackingPoint> = confirmed
            .into_iter()
            .filter(|s| s.frame_index < target_frame_index)
            .collect();
        match before.as_slice() {
            [] => None,
            [only] => only.center_px,
            [.., prev, last] => {
                let p_prev = prev.center_px?;
                let p_last = last.center_px?;
                let df_base = last.frame_index.saturating_sub(prev.frame_index) as f64;
                let df_step = target_frame_index.saturating_sub(last.frame_index) as f64;
                if df_base <= 0.0 {
                    return Some(p_last);
                }
                let vx = (p_last.x - p_prev.x) / df_base;
                let vy = (p_last.y - p_prev.y) / df_base;
                Some(Point2D::new(
                    p_last.x + vx * df_step,
                    p_last.y + vy * df_step,
                ))
            }
        }
    }

    fn get_or_insert_sample(
        &mut self,
        frame_index: usize,
        pts_ticks: i64,
        pts_sec: f64,
    ) -> &mut TrackingPoint {
        if let Some(pos) = self
            .samples
            .iter()
            .position(|s| s.frame_index == frame_index)
        {
            self.samples[pos].pts_ticks = pts_ticks;
            self.samples[pos].pts_sec = pts_sec;
            return &mut self.samples[pos];
        }
        self.samples.push(TrackingPoint {
            frame_index,
            pts_ticks,
            pts_sec,
            center_px: None,
            candidate_px: None,
            nose_px: None,
            tail_px: None,
            confirmed: false,
        });
        self.samples.sort_by_key(|s| s.frame_index);
        let pos = self
            .samples
            .iter()
            .position(|s| s.frame_index == frame_index)
            .unwrap();
        &mut self.samples[pos]
    }
}

pub fn sar_ratio(sar_num: u32, sar_den: u32) -> f64 {
    f64::from(sar_num.max(1)) / f64::from(sar_den.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_computes_scale_with_sar() {
        let cal = CalibrationSpec {
            p1_px: Point2D::new(100.0, 200.0),
            p2_px: Point2D::new(200.0, 200.0),
            length_m: 1.0,
        };
        assert!((cal.scale_px_per_m(1, 1).unwrap() - 100.0).abs() < 1e-9);
        assert!((cal.scale_px_per_m(2, 1).unwrap() - 200.0).abs() < 1e-9);
    }

    #[test]
    fn floor_line_height_handles_horizontal_and_tilted_lines() {
        let horiz = FloorLine::Horizontal { y_px: 500.0 };
        assert!(
            (horiz
                .height_above_px(Point2D::new(100.0, 350.0), 1, 1)
                .unwrap()
                - 150.0)
                .abs()
                < 1e-9
        );

        let tilted = FloorLine::TwoPoint {
            p1_px: Point2D::new(0.0, 500.0),
            p2_px: Point2D::new(100.0, 500.0),
        };
        assert!(
            (tilted
                .height_above_px(Point2D::new(50.0, 400.0), 1, 1)
                .unwrap()
                - 100.0)
                .abs()
                < 1e-9
        );

        let reversed = FloorLine::TwoPoint {
            p1_px: Point2D::new(100.0, 500.0),
            p2_px: Point2D::new(0.0, 500.0),
        };
        assert!(
            (reversed
                .height_above_px(Point2D::new(50.0, 400.0), 1, 1)
                .unwrap()
                - 100.0)
                .abs()
                < 1e-9
        );
    }

    #[test]
    fn candidate_never_auto_confirms() {
        let mut session = TrackingSession::default();
        session.set_candidate(10, 15_000, 0.166667, Point2D::new(120.0, 200.0));
        let sample = session.sample(10).unwrap();
        assert!(!sample.confirmed);
        assert!(sample.center_px.is_none());
        assert_eq!(sample.candidate_px, Some(Point2D::new(120.0, 200.0)));
        assert!(session.confirmed_samples().is_empty());

        assert!(session.confirm_candidate(10));
        let confirmed = session.sample(10).unwrap();
        assert!(confirmed.confirmed);
        assert_eq!(confirmed.center_px, Some(Point2D::new(120.0, 200.0)));
        assert!(confirmed.candidate_px.is_none());
    }
}
