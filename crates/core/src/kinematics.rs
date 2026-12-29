use std::fmt;

use crate::index::FrameIndexTable;
use crate::tracking::{sar_ratio, FlightDirection, FloorLine, Point2D, TrackingPoint};

pub const MIN_TRACKING_POINTS: usize = 4;
pub const RECOMMENDED_MIN_POINTS: usize = 7;
pub const RECOMMENDED_MAX_POINTS: usize = 13;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KinematicsError {
    InsufficientPoints { found: usize, required: usize },
    InvalidScale,
    NonFiniteInput,
    NonMonotonicTimestamps,
    MissingFrameIndex(usize),
    SingularMatrix,
}

impl fmt::Display for KinematicsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InsufficientPoints { found, required } => {
                write!(
                    f,
                    "Need at least {required} confirmed frames (have {found})"
                )
            }
            Self::InvalidScale => write!(f, "Valid 2-point scale calibration is required"),
            Self::NonFiniteInput => write!(f, "Non-finite coordinate or timestamp"),
            Self::NonMonotonicTimestamps => {
                write!(f, "Tracked frames must have strictly increasing PTS")
            }
            Self::MissingFrameIndex(idx) => write!(f, "Frame #{idx} not found in index table"),
            Self::SingularMatrix => write!(f, "Regression matrix is singular"),
        }
    }
}

impl std::error::Error for KinematicsError {}

#[derive(Debug, Clone, PartialEq)]
pub struct KinematicsResult {
    pub t0_frame_index: usize,
    pub t0_pts_sec: f64,
    pub n_points: usize,
    pub flight_direction: &'static str,
    pub v0_mps: f64,
    pub vx0_mps: f64,
    pub vy0_mps: f64,
    pub ay_mps2: f64,
    pub gamma0_deg: f64,
    pub theta0_deg: Option<f64>,
    pub alpha0_deg: Option<f64>,
    pub h0_m: Option<f64>,
    pub fit_residual_px: f64,
    pub fit_x0_px: f64,
    pub fit_vx_px_per_s: f64,
    pub fit_y0_px: f64,
    pub fit_vy_px_per_s: f64,
    pub fit_ay_px_per_s2: f64,
    pub low_dof_warning: bool,
    pub pitch_warning: bool,
}

pub fn solve_kinematics(
    table: &FrameIndexTable,
    confirmed_points: &[&TrackingPoint],
    scale_px_per_m: f64,
    floor: Option<FloorLine>,
    sar_num: u32,
    sar_den: u32,
    direction_override: FlightDirection,
) -> Result<KinematicsResult, KinematicsError> {
    if !scale_px_per_m.is_finite() || scale_px_per_m <= 0.0 {
        return Err(KinematicsError::InvalidScale);
    }

    let mut ordered: Vec<&TrackingPoint> = confirmed_points
        .iter()
        .copied()
        .filter(|p| p.confirmed && p.center_px.is_some())
        .collect();
    ordered.sort_by_key(|p| p.frame_index);

    if ordered.len() < MIN_TRACKING_POINTS {
        return Err(KinematicsError::InsufficientPoints {
            found: ordered.len(),
            required: MIN_TRACKING_POINTS,
        });
    }

    let tb = table.time_base();
    let tb_num = tb.num() as f64;
    let tb_den = tb.den() as f64;
    if tb.num() <= 0 || tb.den() <= 0 || !tb_num.is_finite() || !tb_den.is_finite() {
        return Err(KinematicsError::NonFiniteInput);
    }

    let t0_point = ordered[0];
    let t0_entry = table
        .entry(t0_point.frame_index)
        .ok_or(KinematicsError::MissingFrameIndex(t0_point.frame_index))?;
    let t0_pts = t0_entry.pts;
    let t0_pts_sec =
        ((i128::from(t0_pts) - i128::from(table.first_pts())) as f64) * tb_num / tb_den;

    let mut taus = Vec::with_capacity(ordered.len());
    let mut xs = Vec::with_capacity(ordered.len());
    let mut ys = Vec::with_capacity(ordered.len());
    let mut prev_pts: Option<i64> = None;

    for point in &ordered {
        let entry = table
            .entry(point.frame_index)
            .ok_or(KinematicsError::MissingFrameIndex(point.frame_index))?;
        let center = point.center_px.ok_or(KinematicsError::NonFiniteInput)?;
        if !center.is_finite() {
            return Err(KinematicsError::NonFiniteInput);
        }
        if let Some(prev) = prev_pts {
            if entry.pts <= prev {
                return Err(KinematicsError::NonMonotonicTimestamps);
            }
        }
        prev_pts = Some(entry.pts);
        let dt_ticks = i128::from(entry.pts) - i128::from(t0_pts);
        let tau = (dt_ticks as f64) * tb_num / tb_den;
        if !tau.is_finite() {
            return Err(KinematicsError::NonFiniteInput);
        }
        taus.push(tau);
        xs.push(center.x);
        ys.push(center.y);
    }

    let (fit_x0_px, fit_vx_px_per_s) = fit_linear_ols(&taus, &xs)?;
    let (fit_y0_px, fit_vy_px_per_s, c2_y_px) = fit_quadratic_ols(&taus, &ys)?;
    let fit_ay_px_per_s2 = 2.0 * c2_y_px;

    let sar = sar_ratio(sar_num, sar_den);
    let mut sq_err_sum = 0.0;
    for i in 0..taus.len() {
        let t = taus[i];
        let x_hat = fit_x0_px + fit_vx_px_per_s * t;
        let y_hat = fit_y0_px + fit_vy_px_per_s * t + c2_y_px * t * t;
        let ex = (x_hat - xs[i]) * sar;
        let ey = y_hat - ys[i];
        sq_err_sum += ex * ex + ey * ey;
    }
    let fit_residual_px = (sq_err_sum / (taus.len() as f64)).sqrt();
    let vx_img_eff = fit_vx_px_per_s * sar;
    let dir_sign = match direction_override {
        FlightDirection::LeftToRight => 1.0,
        FlightDirection::RightToLeft => -1.0,
        FlightDirection::Auto => {
            if vx_img_eff < 0.0 {
                -1.0
            } else {
                1.0
            }
        }
    };
    let flight_direction = if dir_sign < 0.0 {
        "right_to_left"
    } else {
        "left_to_right"
    };

    let vx0_mps = (dir_sign * vx_img_eff) / scale_px_per_m;
    let vy0_mps = (-fit_vy_px_per_s) / scale_px_per_m;
    let ay_mps2 = (-fit_ay_px_per_s2) / scale_px_per_m;
    let v0_mps = vx0_mps.hypot(vy0_mps);
    let gamma0_deg = vy0_mps.atan2(vx0_mps).to_degrees();

    let theta0_deg = match (t0_point.nose_px, t0_point.tail_px) {
        (Some(nose), Some(tail)) if nose.is_finite() && tail.is_finite() => {
            let dx_nt = dir_sign * (nose.x - tail.x) * sar;
            let dy_nt = -(nose.y - tail.y);
            if dx_nt.hypot(dy_nt) > 1e-6 {
                Some(dy_nt.atan2(dx_nt).to_degrees())
            } else {
                None
            }
        }
        _ => None,
    };

    let alpha0_deg = theta0_deg.map(|theta| wrap_angle_deg(theta - gamma0_deg));
    let pitch_warning = alpha0_deg.is_some_and(|a| a.abs() > 45.0);

    let h0_m = floor
        .and_then(|f| f.height_above_px(Point2D::new(fit_x0_px, fit_y0_px), sar_num, sar_den))
        .map(|h_px| h_px / scale_px_per_m);

    if !t0_pts_sec.is_finite()
        || !v0_mps.is_finite()
        || !vx0_mps.is_finite()
        || !vy0_mps.is_finite()
        || !ay_mps2.is_finite()
        || !gamma0_deg.is_finite()
        || !fit_residual_px.is_finite()
        || theta0_deg.is_some_and(|v| !v.is_finite())
        || alpha0_deg.is_some_and(|v| !v.is_finite())
        || h0_m.is_some_and(|v| !v.is_finite())
    {
        return Err(KinematicsError::NonFiniteInput);
    }

    Ok(KinematicsResult {
        t0_frame_index: t0_point.frame_index,
        t0_pts_sec,
        n_points: ordered.len(),
        flight_direction,
        v0_mps,
        vx0_mps,
        vy0_mps,
        ay_mps2,
        gamma0_deg,
        theta0_deg,
        alpha0_deg,
        h0_m,
        fit_residual_px,
        fit_x0_px,
        fit_vx_px_per_s,
        fit_y0_px,
        fit_vy_px_per_s,
        fit_ay_px_per_s2,
        low_dof_warning: (MIN_TRACKING_POINTS..RECOMMENDED_MIN_POINTS).contains(&ordered.len()),
        pitch_warning,
    })
}

fn fit_linear_ols(t: &[f64], v: &[f64]) -> Result<(f64, f64), KinematicsError> {
    let n = t.len() as f64;
    let mut s1 = 0.0;
    let mut s2 = 0.0;
    let mut sv = 0.0;
    let mut stv = 0.0;
    for (&ti, &vi) in t.iter().zip(v.iter()) {
        s1 += ti;
        s2 += ti * ti;
        sv += vi;
        stv += ti * vi;
    }
    let det = n * s2 - s1 * s1;
    if !det.is_finite() || det.abs() < 1e-18 {
        return Err(KinematicsError::SingularMatrix);
    }
    let a0 = (s2 * sv - s1 * stv) / det;
    let a1 = (n * stv - s1 * sv) / det;
    if !a0.is_finite() || !a1.is_finite() {
        return Err(KinematicsError::SingularMatrix);
    }
    Ok((a0, a1))
}

fn fit_quadratic_ols(t: &[f64], v: &[f64]) -> Result<(f64, f64, f64), KinematicsError> {
    let n = t.len() as f64;
    let mut s1 = 0.0;
    let mut s2 = 0.0;
    let mut s3 = 0.0;
    let mut s4 = 0.0;
    let mut sv0 = 0.0;
    let mut sv1 = 0.0;
    let mut sv2 = 0.0;
    for (&ti, &vi) in t.iter().zip(v.iter()) {
        let t2 = ti * ti;
        let t3 = t2 * ti;
        let t4 = t2 * t2;
        s1 += ti;
        s2 += t2;
        s3 += t3;
        s4 += t4;
        sv0 += vi;
        sv1 += ti * vi;
        sv2 += t2 * vi;
    }
    let mut aug = [[n, s1, s2, sv0], [s1, s2, s3, sv1], [s2, s3, s4, sv2]];
    solve_3x3(&mut aug)
}

fn solve_3x3(aug: &mut [[f64; 4]; 3]) -> Result<(f64, f64, f64), KinematicsError> {
    for col in 0..3 {
        let mut pivot_row = col;
        let mut pivot_abs = aug[col][col].abs();
        for (row, r_vals) in aug.iter().enumerate().skip(col + 1) {
            let cand = r_vals[col].abs();
            if cand > pivot_abs {
                pivot_abs = cand;
                pivot_row = row;
            }
        }
        if !pivot_abs.is_finite() || pivot_abs < 1e-18 {
            return Err(KinematicsError::SingularMatrix);
        }
        if pivot_row != col {
            aug.swap(col, pivot_row);
        }
        let pivot = aug[col][col];
        for row in (col + 1)..3 {
            let factor = aug[row][col] / pivot;
            for c in col..4 {
                aug[row][c] -= factor * aug[col][c];
            }
        }
    }
    let mut sol = [0.0; 3];
    for row in (0..3).rev() {
        let mut rhs = aug[row][3];
        for col in (row + 1)..3 {
            rhs -= aug[row][col] * sol[col];
        }
        let val = rhs / aug[row][row];
        if !val.is_finite() {
            return Err(KinematicsError::SingularMatrix);
        }
        sol[row] = val;
    }
    Ok((sol[0], sol[1], sol[2]))
}

fn wrap_angle_deg(deg: f64) -> f64 {
    let mut a = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if a <= -180.0 {
        a += 360.0;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::RawPacketMeta;
    use crate::time::Rational;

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

    #[allow(clippy::too_many_arguments)]
    fn build_synthetic_points(
        table: &FrameIndexTable,
        start_idx: usize,
        count: usize,
        scale: f64,
        dir_sign: f64,
        v0: f64,
        gamma0_deg: f64,
        ay: f64,
        theta0_deg: Option<f64>,
        x0_px: f64,
        y0_px: f64,
    ) -> Vec<TrackingPoint> {
        let gamma_rad = gamma0_deg.to_radians();
        let vx0 = dir_sign * v0 * gamma_rad.cos();
        let vy0 = v0 * gamma_rad.sin();
        let tb = table.time_base();
        let t0_pts = table.entry(start_idx).unwrap().pts;
        let first_pts = table.first_pts();

        (0..count)
            .map(|k| {
                let idx = start_idx + k;
                let pts = table.entry(idx).unwrap().pts;
                let tau = ((pts - t0_pts) as f64) * (tb.num() as f64) / (tb.den() as f64);
                let pts_sec = ((pts - first_pts) as f64) * (tb.num() as f64) / (tb.den() as f64);
                let x_px = x0_px + (vx0 * tau) * scale;
                let y_px = y0_px - (vy0 * tau + 0.5 * ay * tau * tau) * scale;
                let (nose_px, tail_px) = if k == 0 {
                    if let Some(th) = theta0_deg {
                        let th_rad = th.to_radians();
                        let half_len = 25.0;
                        let dx = dir_sign * half_len * th_rad.cos();
                        let dy = -half_len * th_rad.sin();
                        (
                            Some(Point2D::new(x_px + dx, y_px + dy)),
                            Some(Point2D::new(x_px - dx, y_px - dy)),
                        )
                    } else {
                        (None, None)
                    }
                } else {
                    (None, None)
                };
                TrackingPoint {
                    frame_index: idx,
                    pts_ticks: pts,
                    pts_sec,
                    center_px: Some(Point2D::new(x_px, y_px)),
                    candidate_px: None,
                    nose_px,
                    tail_px,
                    confirmed: true,
                }
            })
            .collect()
    }

    #[test]
    fn recovers_exact_synthetic_trajectory_with_lift_non_gravity_ay() {
        let table = make_60fps_table(20);
        let scale = 400.0;
        let points = build_synthetic_points(
            &table,
            5,
            7,
            scale,
            1.0,
            8.5,
            15.0,
            -3.2,
            Some(21.5),
            200.0,
            600.0,
        );
        let refs: Vec<&TrackingPoint> = points.iter().collect();
        let floor = Some(FloorLine::Horizontal { y_px: 1000.0 });
        let res =
            solve_kinematics(&table, &refs, scale, floor, 1, 1, FlightDirection::Auto).unwrap();

        assert_eq!(res.t0_frame_index, 5);
        assert_eq!(res.flight_direction, "left_to_right");
        assert!((res.v0_mps - 8.5).abs() < 1e-6);
        assert!((res.gamma0_deg - 15.0).abs() < 1e-6);
        assert!((res.ay_mps2 - (-3.2)).abs() < 1e-5);
        assert!((res.theta0_deg.unwrap() - 21.5).abs() < 1e-6);
        assert!((res.alpha0_deg.unwrap() - 6.5).abs() < 1e-6);
        assert!((res.h0_m.unwrap() - 1.0).abs() < 1e-6);
        assert!(res.fit_residual_px < 1e-9);
        assert!(!res.low_dof_warning);
        assert!(!res.pitch_warning);
    }

    #[test]
    fn recovers_right_to_left_flight_angles_consistently() {
        let table = make_60fps_table(20);
        let scale = 500.0;
        let points = build_synthetic_points(
            &table,
            2,
            7,
            scale,
            -1.0,
            6.2,
            -8.0,
            -5.0,
            Some(-2.5),
            1200.0,
            400.0,
        );
        let refs: Vec<&TrackingPoint> = points.iter().collect();
        let res =
            solve_kinematics(&table, &refs, scale, None, 1, 1, FlightDirection::Auto).unwrap();

        assert_eq!(res.flight_direction, "right_to_left");
        assert!((res.v0_mps - 6.2).abs() < 1e-6);
        assert!((res.gamma0_deg - (-8.0)).abs() < 1e-6);
        assert!((res.theta0_deg.unwrap() - (-2.5)).abs() < 1e-6);
        assert!((res.alpha0_deg.unwrap() - 5.5).abs() < 1e-6);
        assert!(res.h0_m.is_none());
    }

    #[test]
    fn rejects_insufficient_points_and_duplicate_pts() {
        let table = make_60fps_table(10);
        let points =
            build_synthetic_points(&table, 0, 3, 400.0, 1.0, 5.0, 0.0, -9.8, None, 100.0, 300.0);
        let refs: Vec<&TrackingPoint> = points.iter().collect();
        assert_eq!(
            solve_kinematics(&table, &refs, 400.0, None, 1, 1, FlightDirection::Auto),
            Err(KinematicsError::InsufficientPoints {
                found: 3,
                required: 4
            })
        );

        let tb = Rational::new(1, 90_000).unwrap();
        let dup_packets = [0, 1500, 1500, 3000]
            .iter()
            .enumerate()
            .map(|(i, &pts)| RawPacketMeta {
                pts: Some(pts),
                dts: Some(pts),
                duration: Some(1500),
                is_keyframe: i == 0,
                pkt_pos: Some(0),
                pkt_size: 100,
            })
            .collect::<Vec<_>>();
        let dup_table = FrameIndexTable::from_packets(tb, &dup_packets).unwrap();
        let dup_pts: Vec<TrackingPoint> = (0..4)
            .map(|i| TrackingPoint {
                frame_index: i,
                pts_ticks: dup_table.entry(i).unwrap().pts,
                pts_sec: 0.0,
                center_px: Some(Point2D::new(100.0 + i as f64 * 10.0, 200.0)),
                candidate_px: None,
                nose_px: None,
                tail_px: None,
                confirmed: true,
            })
            .collect();
        let dup_refs: Vec<&TrackingPoint> = dup_pts.iter().collect();
        assert_eq!(
            solve_kinematics(
                &dup_table,
                &dup_refs,
                400.0,
                None,
                1,
                1,
                FlightDirection::Auto
            ),
            Err(KinematicsError::NonMonotonicTimestamps)
        );
    }

    #[test]
    fn flags_low_dof_across_four_to_six_points_and_clears_at_seven() {
        let table = make_60fps_table(20);
        for count in 4..=6 {
            let points = build_synthetic_points(
                &table,
                1,
                count,
                300.0,
                1.0,
                7.0,
                10.0,
                -4.0,
                Some(-170.0),
                100.0,
                400.0,
            );
            let refs: Vec<&TrackingPoint> = points.iter().collect();
            let res =
                solve_kinematics(&table, &refs, 300.0, None, 1, 1, FlightDirection::Auto).unwrap();
            assert!(res.low_dof_warning);
            assert!(res.pitch_warning);
        }

        let points7 = build_synthetic_points(
            &table, 1, 7, 300.0, 1.0, 7.0, 10.0, -4.0, None, 100.0, 400.0,
        );
        let refs7: Vec<&TrackingPoint> = points7.iter().collect();
        let res7 =
            solve_kinematics(&table, &refs7, 300.0, None, 1, 1, FlightDirection::Auto).unwrap();
        assert!(!res7.low_dof_warning);
    }
}
