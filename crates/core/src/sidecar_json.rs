use std::fmt::Write;
use std::path::{Component, Path};

use crate::cfr_quality::CfrQualityReport;
use crate::kinematics::KinematicsResult;
use crate::tracking::{CalibrationSpec, FloorLine, Point2D, TrackingPoint};

pub const SIDECAR_SCHEMA_VERSION: &str = "1.0.0";

#[derive(Debug, Clone)]
pub struct SidecarExportPayload<'a> {
    pub exported_at_utc: &'a str,
    pub video_relative_path: &'a str,
    pub cfr_report: &'a CfrQualityReport,
    pub calibration: Option<CalibrationSpec>,
    pub scale_px_per_m: Option<f64>,
    pub floor_line: Option<FloorLine>,
    pub tracking_points: &'a [&'a TrackingPoint],
    pub kinematics: Option<&'a KinematicsResult>,
}

pub fn unix_secs_to_iso8601_utc(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let secs_of_day = unix_secs % 86_400;
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

pub fn compute_video_relative_path(video_path: &Path, json_path: &Path) -> String {
    let base_dir = json_path.parent().unwrap_or_else(|| Path::new(""));
    let v_comps: Vec<Component<'_>> = video_path.components().collect();
    let b_comps: Vec<Component<'_>> = base_dir.components().collect();

    let mut common = 0usize;
    while common < v_comps.len() && common < b_comps.len() && v_comps[common] == b_comps[common] {
        common += 1;
    }

    let same_root = common > 0
        || (!matches!(
            v_comps.first(),
            Some(Component::Prefix(_) | Component::RootDir)
        ) && !matches!(
            b_comps.first(),
            Some(Component::Prefix(_) | Component::RootDir)
        ));

    if !same_root {
        return video_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| video_path.to_string_lossy().to_string());
    }

    let mut parts: Vec<String> = Vec::new();
    for comp in &b_comps[common..] {
        if matches!(comp, Component::Normal(_)) {
            parts.push("..".to_string());
        }
    }
    for comp in &v_comps[common..] {
        match comp {
            Component::Normal(s) => parts.push(s.to_string_lossy().to_string()),
            Component::ParentDir => parts.push("..".to_string()),
            _ => {}
        }
    }

    if parts.is_empty() {
        video_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    } else {
        parts.join("/")
    }
}

pub fn format_tracking_sidecar_json(payload: &SidecarExportPayload<'_>) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n");

    write_key_str(&mut out, 2, "schema_version", SIDECAR_SCHEMA_VERSION, true);
    write_key_str(&mut out, 2, "exported_at", payload.exported_at_utc, true);
    write_key_str(
        &mut out,
        2,
        "video_relative_path",
        payload.video_relative_path,
        true,
    );
    write_key_opt_f64(
        &mut out,
        2,
        "nominal_fps",
        payload.cfr_report.nominal_fps,
        true,
    );
    write_key_bool(&mut out, 2, "cfr_valid", payload.cfr_report.cfr_valid, true);

    out.push_str("  \"pts_anomaly_frames\": [");
    if payload.cfr_report.pts_anomaly_frames.is_empty() {
        out.push_str("],\n");
    } else {
        out.push('\n');
        let last = payload.cfr_report.pts_anomaly_frames.len() - 1;
        for (idx, a) in payload.cfr_report.pts_anomaly_frames.iter().enumerate() {
            out.push_str("    {\n");
            let _ = writeln!(out, "      \"frame_index\": {},", a.frame_index);
            let _ = writeln!(out, "      \"pts_delta_ticks\": {},", a.pts_delta_ticks);
            write_key_f64(&mut out, 6, "dt_ms", a.dt_ms, true);
            write_key_f64(&mut out, 6, "deviation_ms", a.deviation_ms, true);
            out.push_str("      \"flags\": [");
            for (fi, f) in a.flags.iter().enumerate() {
                if fi > 0 {
                    out.push_str(", ");
                }
                push_json_string(&mut out, f.as_str());
            }
            out.push_str("]\n");
            out.push_str(if idx == last { "    }\n" } else { "    },\n" });
        }
        out.push_str("  ],\n");
    }

    write_key_opt_f64(&mut out, 2, "scale_px_per_m", payload.scale_px_per_m, true);

    match payload.calibration {
        Some(cal) => {
            out.push_str("  \"calibration_points_px\": {\n");
            write_key_point(&mut out, 4, "p1", Some(cal.p1_px), true);
            write_key_point(&mut out, 4, "p2", Some(cal.p2_px), true);
            write_key_f64(&mut out, 4, "calibration_length_m", cal.length_m, false);
            out.push_str("  },\n");
            write_key_f64(&mut out, 2, "calibration_length_m", cal.length_m, true);
        }
        None => {
            out.push_str("  \"calibration_points_px\": null,\n");
            out.push_str("  \"calibration_length_m\": null,\n");
        }
    }

    match payload.floor_line {
        Some(FloorLine::Horizontal { y_px }) => {
            out.push_str("  \"floor_line_px\": {\n");
            write_key_str(&mut out, 4, "kind", "horizontal", true);
            write_key_f64(&mut out, 4, "y_px", y_px, false);
            out.push_str("  },\n");
        }
        Some(FloorLine::TwoPoint { p1_px, p2_px }) => {
            out.push_str("  \"floor_line_px\": {\n");
            write_key_str(&mut out, 4, "kind", "two_point", true);
            write_key_point(&mut out, 4, "p1", Some(p1_px), true);
            write_key_point(&mut out, 4, "p2", Some(p2_px), false);
            out.push_str("  },\n");
        }
        None => {
            out.push_str("  \"floor_line_px\": null,\n");
        }
    }

    out.push_str("  \"tracking_points\": [");
    if payload.tracking_points.is_empty() {
        out.push_str("],\n");
    } else {
        out.push('\n');
        let last = payload.tracking_points.len() - 1;
        for (idx, pt) in payload.tracking_points.iter().enumerate() {
            out.push_str("    {\n");
            let _ = writeln!(out, "      \"frame_index\": {},", pt.frame_index);
            write_key_f64(&mut out, 6, "pts_sec", pt.pts_sec, true);
            write_key_point(&mut out, 6, "center_px", pt.center_px, true);
            write_key_point(&mut out, 6, "nose_px", pt.nose_px, true);
            write_key_point(&mut out, 6, "tail_px", pt.tail_px, false);
            out.push_str(if idx == last { "    }\n" } else { "    },\n" });
        }
        out.push_str("  ],\n");
    }

    match payload.kinematics {
        Some(k) => {
            let _ = writeln!(out, "  \"t0_frame_index\": {},", k.t0_frame_index);
            write_key_f64(&mut out, 2, "t0_pts_sec", k.t0_pts_sec, true);
            write_key_str(&mut out, 2, "flight_direction", k.flight_direction, true);
            write_key_f64(&mut out, 2, "v0_mps", k.v0_mps, true);
            write_key_f64(&mut out, 2, "gamma0_deg", k.gamma0_deg, true);
            write_key_opt_f64(&mut out, 2, "theta0_deg", k.theta0_deg, true);
            write_key_opt_f64(&mut out, 2, "alpha0_deg", k.alpha0_deg, true);
            write_key_opt_f64(&mut out, 2, "h0_m", k.h0_m, true);
            write_key_f64(&mut out, 2, "ay_mps2", k.ay_mps2, true);
            write_key_f64(&mut out, 2, "fit_residual_px", k.fit_residual_px, false);
        }
        None => {
            out.push_str("  \"t0_frame_index\": null,\n");
            out.push_str("  \"t0_pts_sec\": null,\n");
            out.push_str("  \"flight_direction\": null,\n");
            out.push_str("  \"v0_mps\": null,\n");
            out.push_str("  \"gamma0_deg\": null,\n");
            out.push_str("  \"theta0_deg\": null,\n");
            out.push_str("  \"alpha0_deg\": null,\n");
            out.push_str("  \"h0_m\": null,\n");
            out.push_str("  \"ay_mps2\": null,\n");
            out.push_str("  \"fit_residual_px\": null\n");
        }
    }

    out.push_str("}\n");
    out
}

fn push_indent(out: &mut String, indent: usize) {
    for _ in 0..indent {
        out.push(' ');
    }
}

fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

fn push_json_f64(out: &mut String, value: f64) {
    if value.is_finite() {
        let normalized = if value == 0.0 { 0.0 } else { value };
        let _ = write!(out, "{normalized:.6}");
    } else {
        out.push_str("null");
    }
}

fn write_key_str(out: &mut String, indent: usize, key: &str, value: &str, comma: bool) {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(": ");
    push_json_string(out, value);
    out.push_str(if comma { ",\n" } else { "\n" });
}

fn write_key_bool(out: &mut String, indent: usize, key: &str, value: bool, comma: bool) {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(if value { ": true" } else { ": false" });
    out.push_str(if comma { ",\n" } else { "\n" });
}

fn write_key_f64(out: &mut String, indent: usize, key: &str, value: f64, comma: bool) {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(": ");
    push_json_f64(out, value);
    out.push_str(if comma { ",\n" } else { "\n" });
}

fn write_key_opt_f64(out: &mut String, indent: usize, key: &str, value: Option<f64>, comma: bool) {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(": ");
    match value {
        Some(v) => push_json_f64(out, v),
        None => out.push_str("null"),
    }
    out.push_str(if comma { ",\n" } else { "\n" });
}

fn write_key_point(
    out: &mut String,
    indent: usize,
    key: &str,
    point: Option<Point2D>,
    comma: bool,
) {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(": ");
    match point {
        Some(p) if p.is_finite() => {
            out.push('[');
            push_json_f64(out, p.x);
            out.push_str(", ");
            push_json_f64(out, p.y);
            out.push(']');
        }
        _ => out.push_str("null"),
    }
    out.push_str(if comma { ",\n" } else { "\n" });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cfr_quality::{evaluate_cfr_quality, DEFAULT_CFR_TOLERANCE_US};
    use crate::index::{FrameIndexTable, RawPacketMeta};
    use crate::kinematics::solve_kinematics;
    use crate::time::Rational;
    use crate::tracking::FlightDirection;

    #[test]
    fn formats_iso8601_utc_for_known_timestamps() {
        assert_eq!(unix_secs_to_iso8601_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(
            unix_secs_to_iso8601_utc(1_709_164_800),
            "2024-02-29T00:00:00Z"
        );
        assert_eq!(
            unix_secs_to_iso8601_utc(1_798_000_000),
            "2026-12-23T04:26:40Z"
        );
    }

    #[test]
    fn computes_relative_path_cleanly() {
        assert_eq!(
            compute_video_relative_path(
                Path::new("/data/flights/run1.mp4"),
                Path::new("/data/flights/run1_tracking.json")
            ),
            "run1.mp4"
        );
        assert_eq!(
            compute_video_relative_path(
                Path::new("/data/videos/run1.mp4"),
                Path::new("/data/out/run1_tracking.json")
            ),
            "../videos/run1.mp4"
        );
    }

    #[test]
    fn serializes_complete_sidecar_json_with_escaping() {
        let tb = Rational::new(1, 90_000).unwrap();
        let packets: Vec<RawPacketMeta> = (0..6)
            .map(|i| RawPacketMeta {
                pts: Some(i * 1500),
                dts: Some(i * 1500),
                duration: Some(1500),
                is_keyframe: i == 0,
                pkt_pos: Some(0),
                pkt_size: 100,
            })
            .collect();
        let table = FrameIndexTable::from_packets(tb, &packets).unwrap();
        let cfr = evaluate_cfr_quality(&table, None, DEFAULT_CFR_TOLERANCE_US);
        let pts: Vec<TrackingPoint> = (0..5)
            .map(|i| {
                let tau = (i as f64) / 60.0;
                TrackingPoint {
                    frame_index: i,
                    pts_ticks: (i as i64) * 1500,
                    pts_sec: tau,
                    center_px: Some(Point2D::new(100.0 + 2000.0 * tau, 500.0 - 500.0 * tau)),
                    candidate_px: None,
                    nose_px: if i == 0 {
                        Some(Point2D::new(120.0, 495.0))
                    } else {
                        None
                    },
                    tail_px: if i == 0 {
                        Some(Point2D::new(80.0, 505.0))
                    } else {
                        None
                    },
                    confirmed: true,
                }
            })
            .collect();
        let refs: Vec<&TrackingPoint> = pts.iter().collect();
        let kin = solve_kinematics(
            &table,
            &refs,
            400.0,
            Some(FloorLine::Horizontal { y_px: 900.0 }),
            1,
            1,
            FlightDirection::Auto,
        )
        .unwrap();

        let payload = SidecarExportPayload {
            exported_at_utc: "2026-12-23T00:00:00Z",
            video_relative_path: "clips/\"test\"\\flight.mp4",
            cfr_report: &cfr,
            calibration: Some(CalibrationSpec {
                p1_px: Point2D::new(0.0, 900.0),
                p2_px: Point2D::new(400.0, 900.0),
                length_m: 1.0,
            }),
            scale_px_per_m: Some(400.0),
            floor_line: Some(FloorLine::Horizontal { y_px: 900.0 }),
            tracking_points: &refs,
            kinematics: Some(&kin),
        };

        let json = format_tracking_sidecar_json(&payload);
        assert!(json.contains("\"schema_version\": \"1.0.0\""));
        assert!(json.contains("\"exported_at\": \"2026-12-23T00:00:00Z\""));
        assert!(json.contains("\"video_relative_path\": \"clips/\\\"test\\\"\\\\flight.mp4\""));
        assert!(json.contains("\"cfr_valid\": true"));
        assert!(json.contains("\"pts_anomaly_frames\": []"));
        assert!(json.contains("\"scale_px_per_m\": 400.000000"));
        assert!(json.contains("\"calibration_points_px\": {"));
        assert!(json.contains("\"floor_line_px\": {"));
        assert!(json.contains("\"tracking_points\": ["));
        assert!(json.contains("\"v0_mps\":"));
        assert!(json.contains("\"gamma0_deg\":"));
        assert!(json.contains("\"theta0_deg\":"));
        assert!(json.contains("\"alpha0_deg\":"));
        assert!(json.contains("\"h0_m\": 1.000000"));
        assert!(json.contains("\"fit_residual_px\": 0.000000"));
    }
}
