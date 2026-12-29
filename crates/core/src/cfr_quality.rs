use std::ops::RangeInclusive;

use crate::index::{AnomalyFlag, FrameIndexTable};

pub const DEFAULT_CFR_TOLERANCE_US: i128 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CfrScope {
    FullStream,
    TrackedWindow,
}

impl CfrScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FullStream => "full_stream",
            Self::TrackedWindow => "tracked_window",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PtsAnomalyFrame {
    pub frame_index: usize,
    pub pts_delta_ticks: i64,
    pub dt_ms: f64,
    pub deviation_ms: f64,
    pub flags: Vec<AnomalyFlag>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CfrQualityReport {
    pub scope: CfrScope,
    pub nominal_fps: Option<f64>,
    pub nominal_interval_ms: Option<f64>,
    pub tolerance_ms: f64,
    pub cfr_valid: bool,
    pub pts_anomaly_frames: Vec<PtsAnomalyFrame>,
}

pub fn evaluate_cfr_quality(
    table: &FrameIndexTable,
    range: Option<RangeInclusive<usize>>,
    tolerance_us: i128,
) -> CfrQualityReport {
    let scope = if range.is_some() {
        CfrScope::TrackedWindow
    } else {
        CfrScope::FullStream
    };
    let tol_us = tolerance_us.max(0);
    let tolerance_ms = tol_us as f64 / 1_000.0;
    let tb = table.time_base();
    let tb_num = tb.num();
    let tb_den = tb.den();

    let Some(d_nom) = table.nominal_delta_ticks().filter(|&d| d > 0) else {
        return CfrQualityReport {
            scope,
            nominal_fps: None,
            nominal_interval_ms: None,
            tolerance_ms,
            cfr_valid: false,
            pts_anomaly_frames: Vec::new(),
        };
    };

    if tb_num <= 0 || tb_den <= 0 || table.len() < 2 {
        return CfrQualityReport {
            scope,
            nominal_fps: None,
            nominal_interval_ms: None,
            tolerance_ms,
            cfr_valid: false,
            pts_anomaly_frames: Vec::new(),
        };
    }

    let d_nom_128 = i128::from(d_nom);
    let nominal_interval_ms = (d_nom_128 as f64) * (tb_num as f64) * 1_000.0 / (tb_den as f64);
    let nominal_fps = (tb_den as f64) / ((d_nom_128 as f64) * (tb_num as f64));

    let max_idx = table.len().saturating_sub(1);
    let (start_idx, end_idx) = match range {
        Some(r) => {
            if *r.start() >= *r.end() {
                return CfrQualityReport {
                    scope,
                    nominal_fps: Some(nominal_fps),
                    nominal_interval_ms: Some(nominal_interval_ms),
                    tolerance_ms,
                    cfr_valid: false,
                    pts_anomaly_frames: Vec::new(),
                };
            }
            let s = r.start().saturating_add(1).min(table.len());
            let e = (*r.end()).min(max_idx);
            (s, e)
        }
        None => (1, max_idx),
    };

    let mut anomalies = Vec::new();
    let mut evaluated_intervals = 0usize;
    if start_idx <= end_idx {
        for idx in start_idx..=end_idx {
            let Some(entry) = table.entry(idx) else {
                continue;
            };
            let Some(delta) = entry.pts_delta_prev else {
                continue;
            };
            evaluated_intervals += 1;
            let diff_ticks = i128::from(delta) - d_nom_128;
            if exceeds_tolerance_us(diff_ticks, tb_num, tb_den, tol_us) {
                let dt_ms =
                    (i128::from(delta) as f64) * (tb_num as f64) * 1_000.0 / (tb_den as f64);
                let deviation_ms =
                    (diff_ticks as f64) * (tb_num as f64) * 1_000.0 / (tb_den as f64);
                let mut flags = entry.anomalies.clone();
                if flags.is_empty() {
                    if delta <= 0 {
                        flags.push(AnomalyFlag::Dup);
                    } else if i128::from(delta) * 100 > d_nom_128 * 150 {
                        flags.push(AnomalyFlag::Drop);
                    } else {
                        flags.push(AnomalyFlag::Vfr);
                    }
                }
                flags.sort();
                flags.dedup();
                anomalies.push(PtsAnomalyFrame {
                    frame_index: idx,
                    pts_delta_ticks: delta,
                    dt_ms,
                    deviation_ms,
                    flags,
                });
            }
        }
    }

    CfrQualityReport {
        scope,
        nominal_fps: Some(nominal_fps),
        nominal_interval_ms: Some(nominal_interval_ms),
        tolerance_ms,
        cfr_valid: evaluated_intervals > 0 && anomalies.is_empty(),
        pts_anomaly_frames: anomalies,
    }
}

fn exceeds_tolerance_us(diff_ticks: i128, tb_num: i128, tb_den: i128, tol_us: i128) -> bool {
    let abs_diff = diff_ticks.unsigned_abs();
    let num = tb_num.unsigned_abs();
    let den = tb_den.unsigned_abs();
    let tol = tol_us.unsigned_abs();
    match (
        abs_diff
            .checked_mul(num)
            .and_then(|v| v.checked_mul(1_000_000)),
        tol.checked_mul(den),
    ) {
        (Some(lhs), Some(rhs)) => lhs > rhs,
        _ => {
            let dev_us = (abs_diff as f64) * (num as f64) * 1_000_000.0 / (den as f64);
            dev_us > tol as f64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::RawPacketMeta;
    use crate::time::Rational;

    fn make_table(tb: Rational, pts_list: &[i64]) -> FrameIndexTable {
        let packets: Vec<RawPacketMeta> = pts_list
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
            .collect();
        FrameIndexTable::from_packets(tb, &packets).unwrap()
    }

    #[test]
    fn clean_60fps_cfr_passes_1ms_tolerance() {
        let tb = Rational::new(1, 90_000).unwrap();
        let pts: Vec<i64> = (0..10).map(|i| i * 1_500).collect();
        let table = make_table(tb, &pts);
        let report = evaluate_cfr_quality(&table, None, DEFAULT_CFR_TOLERANCE_US);
        assert_eq!(report.scope, CfrScope::FullStream);
        assert!(report.cfr_valid);
        assert!(report.pts_anomaly_frames.is_empty());
        assert!((report.nominal_fps.unwrap() - 60.0).abs() < 1e-6);
        assert!((report.nominal_interval_ms.unwrap() - 16.6666667).abs() < 1e-4);
    }

    #[test]
    fn mkv_60fps_16_17_17_pattern_is_within_1ms_boundary() {
        let tb = Rational::new(1, 1_000).unwrap();
        let pts = [0, 17, 34, 50, 67, 84, 100, 117, 134, 150];
        let table = make_table(tb, &pts);
        let report = evaluate_cfr_quality(&table, None, DEFAULT_CFR_TOLERANCE_US);
        assert!(report.cfr_valid);
        assert!(report.pts_anomaly_frames.is_empty());
    }

    #[test]
    fn detects_vfr_jitter_over_1ms_and_frame_drop() {
        let tb = Rational::new(1, 90_000).unwrap();
        let pts = [0, 1_500, 3_000, 4_635, 6_135, 9_135, 10_635];
        let table = make_table(tb, &pts);
        let report = evaluate_cfr_quality(&table, None, DEFAULT_CFR_TOLERANCE_US);
        assert!(!report.cfr_valid);
        assert_eq!(report.pts_anomaly_frames.len(), 2);
        assert_eq!(report.pts_anomaly_frames[0].frame_index, 3);
        assert!((report.pts_anomaly_frames[0].deviation_ms - 1.5).abs() < 1e-6);
        assert_eq!(report.pts_anomaly_frames[1].frame_index, 5);
        assert!(report.pts_anomaly_frames[1]
            .flags
            .contains(&AnomalyFlag::Drop));
    }

    #[test]
    fn range_check_only_flags_anomalies_inside_measurement_window() {
        let tb = Rational::new(1, 90_000).unwrap();
        let pts = [0, 3_000, 4_500, 6_000, 7_500, 9_000, 10_500];
        let table = make_table(tb, &pts);
        let full = evaluate_cfr_quality(&table, None, DEFAULT_CFR_TOLERANCE_US);
        assert_eq!(full.scope, CfrScope::FullStream);
        assert!(!full.cfr_valid);
        assert_eq!(full.pts_anomaly_frames[0].frame_index, 1);

        let clean_window = evaluate_cfr_quality(&table, Some(1..=6), DEFAULT_CFR_TOLERANCE_US);
        assert_eq!(clean_window.scope, CfrScope::TrackedWindow);
        assert!(clean_window.cfr_valid);
        assert!(clean_window.pts_anomaly_frames.is_empty());

        let dirty_window = evaluate_cfr_quality(&table, Some(0..=5), DEFAULT_CFR_TOLERANCE_US);
        assert!(!dirty_window.cfr_valid);
        assert_eq!(dirty_window.pts_anomaly_frames.len(), 1);

        let single_point_window =
            evaluate_cfr_quality(&table, Some(2..=2), DEFAULT_CFR_TOLERANCE_US);
        assert_eq!(single_point_window.scope, CfrScope::TrackedWindow);
        assert!(!single_point_window.cfr_valid);
    }

    #[test]
    fn single_frame_stream_reports_invalid_cfr() {
        let tb = Rational::new(1, 90_000).unwrap();
        let table = make_table(tb, &[0]);
        let report = evaluate_cfr_quality(&table, None, DEFAULT_CFR_TOLERANCE_US);
        assert!(!report.cfr_valid);
        assert!(report.nominal_fps.is_none());
    }
}
