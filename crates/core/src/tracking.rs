use std::ops::RangeInclusive;

use crate::index::FrameIndexTable;
use crate::time::Rational;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum T0Source {
    Detected,
    Manual,
    Unset,
}

impl T0Source {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Detected => "detected",
            Self::Manual => "manual",
            Self::Unset => "unset",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedT0 {
    pub frame_index: Option<usize>,
    pub pts_ticks: Option<i64>,
    pub pts_sec: Option<f64>,
    pub source: T0Source,
}

impl ResolvedT0 {
    pub const fn unset() -> Self {
        Self {
            frame_index: None,
            pts_ticks: None,
            pts_sec: None,
            source: T0Source::Unset,
        }
    }

    pub const fn is_set(&self) -> bool {
        self.frame_index.is_some()
    }
}

pub fn resolve_t0(
    table: &FrameIndexTable,
    manual_t0_frame: Option<usize>,
    confirmed_points: &[&TrackingPoint],
) -> ResolvedT0 {
    let tb = table.time_base();
    let first_pts = table.first_pts();
    if let Some(frame_idx) = manual_t0_frame {
        if let Some(entry) = table.entry(frame_idx) {
            let pts_sec = ((i128::from(entry.pts) - i128::from(first_pts)) as f64)
                * (tb.num() as f64)
                / (tb.den() as f64);
            return ResolvedT0 {
                frame_index: Some(frame_idx),
                pts_ticks: Some(entry.pts),
                pts_sec: if pts_sec.is_finite() {
                    Some(pts_sec)
                } else {
                    None
                },
                source: T0Source::Manual,
            };
        }
    }

    if let Some(first_pt) = confirmed_points.iter().min_by_key(|p| p.frame_index) {
        if let Some(entry) = table.entry(first_pt.frame_index) {
            let pts_sec = ((i128::from(entry.pts) - i128::from(first_pts)) as f64)
                * (tb.num() as f64)
                / (tb.den() as f64);
            return ResolvedT0 {
                frame_index: Some(first_pt.frame_index),
                pts_ticks: Some(entry.pts),
                pts_sec: if pts_sec.is_finite() {
                    Some(pts_sec)
                } else {
                    None
                },
                source: T0Source::Detected,
            };
        }
    }

    ResolvedT0::unset()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackingWindowStatus {
    Insufficient {
        count: usize,
    },
    LowDof {
        count: usize,
    },
    Recommended {
        count: usize,
    },
    WindowOutOfRange {
        count: usize,
        dt_ols_sec: Option<f64>,
    },
    ExtendedForDownstream {
        count: usize,
    },
}

impl TrackingWindowStatus {
    pub const fn is_recommended(self) -> bool {
        matches!(self, Self::Recommended { .. })
    }

    pub const fn needs_warning(self) -> bool {
        matches!(
            self,
            Self::Insufficient { .. } | Self::LowDof { .. } | Self::WindowOutOfRange { .. }
        )
    }
}

pub fn is_dt_ols_in_recommended_window(first_pts: i64, last_pts: i64, time_base: Rational) -> bool {
    if time_base.num() <= 0 || time_base.den() <= 0 {
        return false;
    }
    let Some(diff) = i128::from(last_pts).checked_sub(i128::from(first_pts)) else {
        return false;
    };
    if diff <= 0 {
        return false;
    }
    let Some(dt) = Rational::from_pts_diff_i128(diff, time_base) else {
        return false;
    };
    let Some(lhs) = dt.num().checked_mul(1_000_000) else {
        return false;
    };
    let Some(min_rhs) = dt.den().checked_mul(99_999) else {
        return false;
    };
    let Some(max_rhs) = dt.den().checked_mul(200_001) else {
        return false;
    };
    lhs >= min_rhs && lhs <= max_rhs
}

pub fn are_pts_ticks_strictly_increasing(points: &[&TrackingPoint]) -> bool {
    let mut ordered: Vec<&TrackingPoint> = points.to_vec();
    ordered.sort_by_key(|p| p.frame_index);
    for pair in ordered.windows(2) {
        if pair[1].pts_ticks <= pair[0].pts_ticks {
            return false;
        }
    }
    true
}

pub fn evaluate_tracking_window_status(
    table: &FrameIndexTable,
    confirmed_points: &[&TrackingPoint],
) -> TrackingWindowStatus {
    let mut ordered: Vec<&TrackingPoint> = confirmed_points
        .iter()
        .copied()
        .filter(|p| p.confirmed && p.center_px.is_some())
        .collect();
    ordered.sort_by_key(|p| p.frame_index);
    let count = ordered.len();

    if count < crate::kinematics::MIN_TRACKING_POINTS {
        return TrackingWindowStatus::Insufficient { count };
    }
    if count < crate::kinematics::RECOMMENDED_MIN_POINTS {
        return TrackingWindowStatus::LowDof { count };
    }
    if count > crate::kinematics::RECOMMENDED_MAX_POINTS {
        return TrackingWindowStatus::ExtendedForDownstream { count };
    }

    let first_pts = ordered[0].pts_ticks;
    let last_pts = ordered[count - 1].pts_ticks;
    let tb = table.time_base();
    if is_dt_ols_in_recommended_window(first_pts, last_pts, tb) {
        TrackingWindowStatus::Recommended { count }
    } else {
        let dt_sec = if tb.num() > 0 && tb.den() > 0 {
            let v = ((i128::from(last_pts) - i128::from(first_pts)) as f64) * (tb.num() as f64)
                / (tb.den() as f64);
            if v.is_finite() {
                Some(v)
            } else {
                None
            }
        } else {
            None
        };
        TrackingWindowStatus::WindowOutOfRange {
            count,
            dt_ols_sec: dt_sec,
        }
    }
}

pub fn compute_direction_unit_vector(
    prev: Point2D,
    curr: Point2D,
    sar_num: u32,
    sar_den: u32,
) -> Option<(f64, f64)> {
    if !prev.is_finite() || !curr.is_finite() {
        return None;
    }
    let sar = sar_ratio(sar_num, sar_den);
    let dx = (curr.x - prev.x) * sar;
    let dy = curr.y - prev.y;
    let norm = dx.hypot(dy);
    if !norm.is_finite() || norm <= 1e-12 {
        return None;
    }
    let ux = dx / norm;
    let uy = dy / norm;
    if ux.is_finite() && uy.is_finite() {
        Some((ux, uy))
    } else {
        None
    }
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
    use crate::index::RawPacketMeta;

    fn make_60fps_table(count: usize) -> FrameIndexTable {
        let tb = Rational::new(1, 90_000).unwrap();
        let packets: Vec<RawPacketMeta> = (0..count)
            .map(|i| RawPacketMeta {
                pts: Some((i as i64) * 1_500),
                dts: Some((i as i64) * 1_500),
                duration: Some(1_500),
                is_keyframe: i == 0,
                pkt_pos: Some(0),
                pkt_size: 100,
            })
            .collect();
        FrameIndexTable::from_packets(tb, &packets).unwrap()
    }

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

    #[test]
    fn evaluates_dt_ols_window_boundaries_and_4_tier_status() {
        let table = make_60fps_table(20);
        let tb = table.time_base();
        assert!(is_dt_ols_in_recommended_window(0, 9_000, tb));
        assert!(is_dt_ols_in_recommended_window(0, 18_000, tb));
        assert!(!is_dt_ols_in_recommended_window(0, 7_500, tb));
        assert!(!is_dt_ols_in_recommended_window(0, 19_500, tb));

        let make_pts = |n: usize| -> Vec<TrackingPoint> {
            (0..n)
                .map(|i| TrackingPoint {
                    frame_index: i,
                    pts_ticks: (i as i64) * 1_500,
                    pts_sec: (i as f64) / 60.0,
                    center_px: Some(Point2D::new(100.0 + i as f64 * 10.0, 200.0)),
                    candidate_px: None,
                    nose_px: None,
                    tail_px: None,
                    confirmed: true,
                })
                .collect()
        };

        let p3 = make_pts(3);
        let r3: Vec<&TrackingPoint> = p3.iter().collect();
        assert_eq!(
            evaluate_tracking_window_status(&table, &r3),
            TrackingWindowStatus::Insufficient { count: 3 }
        );

        let p6 = make_pts(6);
        let r6: Vec<&TrackingPoint> = p6.iter().collect();
        assert_eq!(
            evaluate_tracking_window_status(&table, &r6),
            TrackingWindowStatus::LowDof { count: 6 }
        );

        let p7 = make_pts(7);
        let r7: Vec<&TrackingPoint> = p7.iter().collect();
        assert_eq!(
            evaluate_tracking_window_status(&table, &r7),
            TrackingWindowStatus::Recommended { count: 7 }
        );

        let p13 = make_pts(13);
        let r13: Vec<&TrackingPoint> = p13.iter().collect();
        assert_eq!(
            evaluate_tracking_window_status(&table, &r13),
            TrackingWindowStatus::Recommended { count: 13 }
        );

        let p14 = make_pts(14);
        let r14: Vec<&TrackingPoint> = p14.iter().collect();
        assert_eq!(
            evaluate_tracking_window_status(&table, &r14),
            TrackingWindowStatus::ExtendedForDownstream { count: 14 }
        );
    }

    #[test]
    fn direction_unit_vector_handles_zero_and_non_finite_and_sar() {
        assert_eq!(
            compute_direction_unit_vector(Point2D::new(10.0, 20.0), Point2D::new(10.0, 20.0), 1, 1),
            None
        );
        assert_eq!(
            compute_direction_unit_vector(
                Point2D::new(f64::NAN, 0.0),
                Point2D::new(1.0, 0.0),
                1,
                1
            ),
            None
        );
        let (ux, uy) =
            compute_direction_unit_vector(Point2D::new(0.0, 0.0), Point2D::new(3.0, 4.0), 4, 3)
                .unwrap();
        assert!((ux - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-9);
        assert!((uy - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-9);
    }
}
