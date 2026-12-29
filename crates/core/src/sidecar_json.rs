use std::fmt::{self, Write};
use std::path::{Component, Path};

use crate::cfr_quality::CfrQualityReport;
use crate::kinematics::KinematicsResult;
use crate::ports::{SarStatus, TableFormat};
use crate::time::{format_seconds_nanos, Rational};
use crate::tracking::{CalibrationSpec, FloorLine, Point2D, ResolvedT0, TrackingPoint};

pub const SIDECAR_SCHEMA_VERSION: &str = "1.1.0";
pub const PRODUCER_NAME: &str = "mivio";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidecarError {
    NonFiniteRequiredValue(&'static str),
    MissingRequiredCenterPx(usize),
    InvalidTimeBase,
    InvalidSha256(&'static str),
}

impl fmt::Display for SidecarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteRequiredValue(field) => {
                write!(f, "Required field '{field}' must be a finite number")
            }
            Self::MissingRequiredCenterPx(frame) => {
                write!(f, "Tracking point at frame #{frame} is missing center_px")
            }
            Self::InvalidTimeBase => write!(f, "video time_base must have positive num and den"),
            Self::InvalidSha256(field) => {
                write!(f, "Field '{field}' must be 64 lowercase hex characters")
            }
        }
    }
}

impl std::error::Error for SidecarError {}

#[derive(Debug, Clone, Copy)]
pub struct ProducerInfo<'a> {
    pub name: &'a str,
    pub version: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct VideoSidecarInfo<'a> {
    pub relative_path: &'a str,
    pub width_px: u32,
    pub height_px: u32,
    pub rotation_deg: i32,
    pub time_base_num: i64,
    pub time_base_den: i64,
    pub first_pts_ticks: i64,
    pub nominal_fps: f64,
    pub sha256: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct SourceTableRef<'a> {
    pub format: TableFormat,
    pub sha256: &'a str,
}

#[derive(Debug, Clone)]
pub struct SidecarExportPayload<'a> {
    pub exported_at_utc: &'a str,
    pub producer: ProducerInfo<'a>,
    pub video: VideoSidecarInfo<'a>,
    pub sar_num: u32,
    pub sar_den: u32,
    pub sar_status: SarStatus,
    pub rotation_applied_to_points: bool,
    pub session_id: Option<&'a str>,
    pub slate_alias: Option<&'a str>,
    pub t0: ResolvedT0,
    pub cfr_report: &'a CfrQualityReport,
    pub calibration: Option<CalibrationSpec>,
    pub scale_px_per_m: Option<f64>,
    pub floor_line: Option<FloorLine>,
    pub tracking_points: &'a [&'a TrackingPoint],
    pub kinematics: Option<&'a KinematicsResult>,
    pub source_table: Option<SourceTableRef<'a>>,
}

pub fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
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

pub fn format_tracking_sidecar_json(
    payload: &SidecarExportPayload<'_>,
) -> Result<String, SidecarError> {
    if payload.video.time_base_num <= 0 || payload.video.time_base_den <= 0 {
        return Err(SidecarError::InvalidTimeBase);
    }
    let Some(tb) = Rational::new(
        i128::from(payload.video.time_base_num),
        i128::from(payload.video.time_base_den),
    ) else {
        return Err(SidecarError::InvalidTimeBase);
    };
    if !payload.video.nominal_fps.is_finite() {
        return Err(SidecarError::NonFiniteRequiredValue("video.nominal_fps"));
    }
    if !is_valid_sha256_hex(payload.video.sha256) {
        return Err(SidecarError::InvalidSha256("video.sha256"));
    }
    if let Some(st) = payload.source_table {
        if !is_valid_sha256_hex(st.sha256) {
            return Err(SidecarError::InvalidSha256("source_table.sha256"));
        }
    }

    let mut out = String::with_capacity(4096);
    out.push_str("{\n");

    write_key_str(&mut out, 2, "schema_version", SIDECAR_SCHEMA_VERSION, true);
    write_key_str(&mut out, 2, "exported_at", payload.exported_at_utc, true);

    out.push_str("  \"producer\": {\n");
    write_key_str(&mut out, 4, "name", payload.producer.name, true);
    write_key_str(&mut out, 4, "version", payload.producer.version, false);
    out.push_str("  },\n");

    write_key_opt_str(&mut out, 2, "session_id", payload.session_id, true);
    write_key_opt_str(&mut out, 2, "slate_alias", payload.slate_alias, true);

    out.push_str("  \"video\": {\n");
    write_key_str(
        &mut out,
        4,
        "relative_path",
        payload.video.relative_path,
        true,
    );
    let _ = writeln!(out, "    \"width_px\": {},", payload.video.width_px);
    let _ = writeln!(out, "    \"height_px\": {},", payload.video.height_px);
    let _ = writeln!(
        out,
        "    \"rotation_deg\": {},",
        payload.video.rotation_deg.rem_euclid(360)
    );
    let _ = writeln!(
        out,
        "    \"time_base_num\": {},",
        payload.video.time_base_num
    );
    let _ = writeln!(
        out,
        "    \"time_base_den\": {},",
        payload.video.time_base_den
    );
    let _ = writeln!(
        out,
        "    \"first_pts_ticks\": {},",
        payload.video.first_pts_ticks
    );
    write_key_finite_f64(
        &mut out,
        4,
        "nominal_fps",
        payload.video.nominal_fps,
        "video.nominal_fps",
        true,
    )?;
    write_key_str(&mut out, 4, "sha256", payload.video.sha256, false);
    out.push_str("  },\n");

    let _ = writeln!(out, "  \"sar_num\": {},", payload.sar_num.max(1));
    let _ = writeln!(out, "  \"sar_den\": {},", payload.sar_den.max(1));
    write_key_str(&mut out, 2, "sar_status", payload.sar_status.as_str(), true);

    out.push_str("  \"coordinate_space\": {\n");
    write_key_str(&mut out, 4, "unit", "px", true);
    write_key_str(&mut out, 4, "origin", "top_left", true);
    write_key_str(&mut out, 4, "y_axis", "down", true);
    write_key_bool(&mut out, 4, "sar_applied_to_raw_points", false, true);
    write_key_bool(&mut out, 4, "sar_applied_to_scale", true, true);
    write_key_str(&mut out, 4, "sar_normalization", "scale_x_by_sar", true);
    write_key_bool(
        &mut out,
        4,
        "rotation_applied_to_points",
        payload.rotation_applied_to_points,
        true,
    );
    write_key_str(
        &mut out,
        4,
        "pixel_center_convention",
        "pixel_center_half_integer",
        false,
    );
    out.push_str("  },\n");

    write_key_bool(&mut out, 2, "cfr_valid", payload.cfr_report.cfr_valid, true);
    write_key_str(
        &mut out,
        2,
        "cfr_scope",
        payload.cfr_report.scope.as_str(),
        true,
    );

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
            write_key_opt_f64(&mut out, 6, "dt_ms", Some(a.dt_ms), true);
            write_key_opt_f64(&mut out, 6, "deviation_ms", Some(a.deviation_ms), true);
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

    out.push_str("  \"t0\": {\n");
    match payload.t0.frame_index {
        Some(fi) => {
            let _ = writeln!(out, "    \"frame_index\": {fi},");
        }
        None => out.push_str("    \"frame_index\": null,\n"),
    }
    match payload.t0.pts_ticks {
        Some(ticks) => {
            let _ = writeln!(out, "    \"pts_ticks\": {ticks},");
            let sec_str =
                format_pts_sec_nanos(ticks, payload.video.first_pts_ticks, tb, payload.t0.pts_sec)?;
            let _ = writeln!(out, "    \"pts_sec\": {sec_str},");
        }
        None => {
            out.push_str("    \"pts_ticks\": null,\n");
            out.push_str("    \"pts_sec\": null,\n");
        }
    }
    write_key_str(&mut out, 4, "source", payload.t0.source.as_str(), false);
    out.push_str("  },\n");

    write_key_opt_f64(&mut out, 2, "scale_px_per_m", payload.scale_px_per_m, true);

    match payload.calibration {
        Some(cal) => {
            out.push_str("  \"calibration_points_px\": {\n");
            write_key_opt_point(&mut out, 4, "p1", Some(cal.p1_px), true);
            write_key_opt_point(&mut out, 4, "p2", Some(cal.p2_px), false);
            out.push_str("  },\n");
            write_key_opt_f64(
                &mut out,
                2,
                "calibration_length_m",
                Some(cal.length_m),
                true,
            );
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
            write_key_opt_f64(&mut out, 4, "y_px", Some(y_px), false);
            out.push_str("  },\n");
        }
        Some(FloorLine::TwoPoint { p1_px, p2_px }) => {
            out.push_str("  \"floor_line_px\": {\n");
            write_key_str(&mut out, 4, "kind", "two_point", true);
            write_key_opt_point(&mut out, 4, "p1", Some(p1_px), true);
            write_key_opt_point(&mut out, 4, "p2", Some(p2_px), false);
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
            let Some(center) = pt.center_px else {
                return Err(SidecarError::MissingRequiredCenterPx(pt.frame_index));
            };
            if !center.is_finite() {
                return Err(SidecarError::NonFiniteRequiredValue(
                    "tracking_points[].center_px",
                ));
            }
            let sec_str = format_pts_sec_nanos(
                pt.pts_ticks,
                payload.video.first_pts_ticks,
                tb,
                Some(pt.pts_sec),
            )?;
            out.push_str("    {\n");
            let _ = writeln!(out, "      \"frame_index\": {},", pt.frame_index);
            let _ = writeln!(out, "      \"pts_ticks\": {},", pt.pts_ticks);
            let _ = writeln!(out, "      \"pts_sec\": {sec_str},");
            write_key_required_point(
                &mut out,
                6,
                "center_px",
                center,
                "tracking_points[].center_px",
                true,
            )?;
            write_key_opt_point(&mut out, 6, "nose_px", pt.nose_px, true);
            write_key_opt_point(&mut out, 6, "tail_px", pt.tail_px, false);
            out.push_str(if idx == last { "    }\n" } else { "    },\n" });
        }
        out.push_str("  ],\n");
    }

    match payload.kinematics {
        Some(k) => {
            out.push_str("  \"kinematics\": {\n");
            let _ = writeln!(out, "    \"t0_frame_index\": {},", k.t0_frame_index);
            let kin_t0_ticks = if payload.t0.frame_index == Some(k.t0_frame_index) {
                payload.t0.pts_ticks
            } else {
                payload
                    .tracking_points
                    .iter()
                    .find(|pt| pt.frame_index == k.t0_frame_index)
                    .map(|pt| pt.pts_ticks)
            };
            if let Some(ticks) = kin_t0_ticks {
                let s = format_pts_sec_nanos(
                    ticks,
                    payload.video.first_pts_ticks,
                    tb,
                    Some(k.t0_pts_sec),
                )?;
                let _ = writeln!(out, "    \"t0_pts_sec\": {s},");
            } else {
                write_key_f64_nanos(&mut out, 4, "t0_pts_sec", k.t0_pts_sec, true);
            }
            let _ = writeln!(out, "    \"n_points\": {},", k.n_points);
            write_key_str(&mut out, 4, "flight_direction", k.flight_direction, true);
            write_key_opt_f64(&mut out, 4, "v0_mps", Some(k.v0_mps), true);
            write_key_opt_f64(&mut out, 4, "gamma0_deg", Some(k.gamma0_deg), true);
            write_key_opt_f64(&mut out, 4, "theta0_deg", k.theta0_deg, true);
            write_key_opt_f64(&mut out, 4, "alpha0_deg", k.alpha0_deg, true);
            write_key_opt_f64(&mut out, 4, "h0_m", k.h0_m, true);
            write_key_opt_f64(&mut out, 4, "ay_mps2", Some(k.ay_mps2), true);
            write_key_opt_f64(
                &mut out,
                4,
                "fit_residual_px",
                Some(k.fit_residual_px),
                true,
            );
            write_key_bool(&mut out, 4, "low_dof_warning", k.low_dof_warning, true);
            write_key_bool(&mut out, 4, "pitch_warning", k.pitch_warning, false);
            out.push_str("  },\n");
        }
        None => {
            out.push_str("  \"kinematics\": null,\n");
        }
    }

    match payload.source_table {
        Some(st) => {
            out.push_str("  \"source_table\": {\n");
            write_key_str(&mut out, 4, "format", st.format.as_str(), true);
            write_key_str(&mut out, 4, "sha256", st.sha256, false);
            out.push_str("  }\n");
        }
        None => {
            out.push_str("  \"source_table\": null\n");
        }
    }

    out.push_str("}\n");
    Ok(out)
}

fn format_pts_sec_nanos(
    pts_ticks: i64,
    first_pts_ticks: i64,
    tb: Rational,
    fallback_sec: Option<f64>,
) -> Result<String, SidecarError> {
    if let Some(diff) = i128::from(pts_ticks).checked_sub(i128::from(first_pts_ticks)) {
        if let Some(rat) = Rational::from_pts_diff_i128(diff, tb) {
            if let Some(s) = format_seconds_nanos(rat) {
                return Ok(s);
            }
        }
    }
    if let Some(v) = fallback_sec {
        if v.is_finite() {
            let normalized = if v == 0.0 { 0.0 } else { v };
            return Ok(format!("{normalized:.9}"));
        }
    }
    Err(SidecarError::NonFiniteRequiredValue("pts_sec"))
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
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

fn push_json_f64_opt(out: &mut String, value: f64) {
    if value.is_finite() {
        let normalized = if value == 0.0 { 0.0 } else { value };
        let _ = write!(out, "{normalized:.6}");
    } else {
        out.push_str("null");
    }
}

fn push_json_finite_f64(
    out: &mut String,
    value: f64,
    field: &'static str,
) -> Result<(), SidecarError> {
    if !value.is_finite() {
        return Err(SidecarError::NonFiniteRequiredValue(field));
    }
    let normalized = if value == 0.0 { 0.0 } else { value };
    let _ = write!(out, "{normalized:.6}");
    Ok(())
}

fn write_key_str(out: &mut String, indent: usize, key: &str, value: &str, comma: bool) {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(": ");
    push_json_string(out, value);
    out.push_str(if comma { ",\n" } else { "\n" });
}

fn write_key_opt_str(out: &mut String, indent: usize, key: &str, value: Option<&str>, comma: bool) {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(": ");
    match value {
        Some(v) => push_json_string(out, v),
        None => out.push_str("null"),
    }
    out.push_str(if comma { ",\n" } else { "\n" });
}

fn write_key_bool(out: &mut String, indent: usize, key: &str, value: bool, comma: bool) {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(if value { ": true" } else { ": false" });
    out.push_str(if comma { ",\n" } else { "\n" });
}

fn write_key_finite_f64(
    out: &mut String,
    indent: usize,
    key: &str,
    value: f64,
    field: &'static str,
    comma: bool,
) -> Result<(), SidecarError> {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(": ");
    push_json_finite_f64(out, value, field)?;
    out.push_str(if comma { ",\n" } else { "\n" });
    Ok(())
}

fn write_key_f64_nanos(out: &mut String, indent: usize, key: &str, value: f64, comma: bool) {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(": ");
    if value.is_finite() {
        let normalized = if value == 0.0 { 0.0 } else { value };
        let _ = write!(out, "{normalized:.9}");
    } else {
        out.push_str("null");
    }
    out.push_str(if comma { ",\n" } else { "\n" });
}

fn write_key_opt_f64(out: &mut String, indent: usize, key: &str, value: Option<f64>, comma: bool) {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(": ");
    match value {
        Some(v) => push_json_f64_opt(out, v),
        None => out.push_str("null"),
    }
    out.push_str(if comma { ",\n" } else { "\n" });
}

fn write_key_required_point(
    out: &mut String,
    indent: usize,
    key: &str,
    point: Point2D,
    field: &'static str,
    comma: bool,
) -> Result<(), SidecarError> {
    push_indent(out, indent);
    push_json_string(out, key);
    out.push_str(": [");
    push_json_finite_f64(out, point.x, field)?;
    out.push_str(", ");
    push_json_finite_f64(out, point.y, field)?;
    out.push(']');
    out.push_str(if comma { ",\n" } else { "\n" });
    Ok(())
}

fn write_key_opt_point(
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
            push_json_f64_opt(out, p.x);
            out.push_str(", ");
            push_json_f64_opt(out, p.y);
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
    use crate::tracking::{resolve_t0, FlightDirection};

    const DUMMY_SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn sample_table(first_pts: i64) -> FrameIndexTable {
        let tb = Rational::new(1, 90_000).unwrap();
        let packets: Vec<RawPacketMeta> = (0..10)
            .map(|i| RawPacketMeta {
                pts: Some(first_pts + i * 1_500),
                dts: Some(first_pts + i * 1_500),
                duration: Some(1_500),
                is_keyframe: i == 0,
                pkt_pos: Some(0),
                pkt_size: 100,
            })
            .collect();
        FrameIndexTable::from_packets(tb, &packets).unwrap()
    }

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
    fn serializes_complete_v1_1_0_sidecar_json_with_all_fixed_keys() {
        let table = sample_table(9_000);
        let cfr = evaluate_cfr_quality(&table, Some(0..=6), DEFAULT_CFR_TOLERANCE_US);
        let pts: Vec<TrackingPoint> = (0..7)
            .map(|i| {
                let tau = (i as f64) / 60.0;
                TrackingPoint {
                    frame_index: i,
                    pts_ticks: 9_000 + (i as i64) * 1_500,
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
        let t0 = resolve_t0(&table, Some(0), &refs);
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
            exported_at_utc: "2026-12-29T00:00:00Z",
            producer: ProducerInfo {
                name: PRODUCER_NAME,
                version: "1.2.12",
            },
            video: VideoSidecarInfo {
                relative_path: "clips/\"test\"\\flight.mp4",
                width_px: 1920,
                height_px: 1080,
                rotation_deg: 0,
                time_base_num: 1,
                time_base_den: 90_000,
                first_pts_ticks: 9_000,
                nominal_fps: 60.0,
                sha256: DUMMY_SHA256,
            },
            sar_num: 1,
            sar_den: 1,
            sar_status: SarStatus::Explicit,
            rotation_applied_to_points: true,
            session_id: Some("S2026-01"),
            slate_alias: Some("A01"),
            t0,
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
            source_table: Some(SourceTableRef {
                format: TableFormat::Tsv,
                sha256: DUMMY_SHA256,
            }),
        };

        let json = format_tracking_sidecar_json(&payload).unwrap();
        assert!(json.contains("\"schema_version\": \"1.1.0\""));
        assert!(json.contains("\"producer\": {"));
        assert!(json.contains("\"first_pts_ticks\": 9000"));
        assert!(json.contains("\"sar_status\": \"explicit\""));
        assert!(json.contains("\"sar_normalization\": \"scale_x_by_sar\""));
        assert!(json.contains("\"pixel_center_convention\": \"pixel_center_half_integer\""));
        assert!(json.contains("\"cfr_scope\": \"tracked_window\""));
        assert!(json.contains("\"source\": \"manual\""));
        assert!(json.contains("\"pts_sec\": 0.016666667"));
        assert!(json.contains("\"source_table\": {"));
        assert!(json.contains("\"kinematics\": {"));
    }

    #[test]
    fn emits_all_nullable_keys_explicitly_and_preserves_t0_when_kinematics_is_null() {
        let table = sample_table(0);
        let cfr = evaluate_cfr_quality(&table, None, DEFAULT_CFR_TOLERANCE_US);
        let t0 = resolve_t0(&table, Some(2), &[]);
        let payload = SidecarExportPayload {
            exported_at_utc: "2026-12-29T00:00:00Z",
            producer: ProducerInfo {
                name: PRODUCER_NAME,
                version: "1.2.12",
            },
            video: VideoSidecarInfo {
                relative_path: "clip.mp4",
                width_px: 1280,
                height_px: 720,
                rotation_deg: 90,
                time_base_num: 1,
                time_base_den: 90_000,
                first_pts_ticks: 0,
                nominal_fps: 60.0,
                sha256: DUMMY_SHA256,
            },
            sar_num: 1,
            sar_den: 1,
            sar_status: SarStatus::AssumedSquare,
            rotation_applied_to_points: true,
            session_id: None,
            slate_alias: None,
            t0,
            cfr_report: &cfr,
            calibration: None,
            scale_px_per_m: None,
            floor_line: None,
            tracking_points: &[],
            kinematics: None,
            source_table: None,
        };

        let json = format_tracking_sidecar_json(&payload).unwrap();
        assert!(json.contains("\"session_id\": null"));
        assert!(json.contains("\"slate_alias\": null"));
        assert!(json.contains("\"frame_index\": 2"));
        assert!(json.contains("\"pts_ticks\": 3000"));
        assert!(json.contains("\"pts_sec\": 0.033333333"));
        assert!(json.contains("\"source\": \"manual\""));
        assert!(json.contains("\"scale_px_per_m\": null"));
        assert!(json.contains("\"calibration_points_px\": null"));
        assert!(json.contains("\"calibration_length_m\": null"));
        assert!(json.contains("\"floor_line_px\": null"));
        assert!(json.contains("\"kinematics\": null"));
        assert!(json.contains("\"source_table\": null"));
    }

    #[test]
    fn rejects_non_finite_required_center_px() {
        let table = sample_table(0);
        let cfr = evaluate_cfr_quality(&table, None, DEFAULT_CFR_TOLERANCE_US);
        let bad_pt = TrackingPoint {
            frame_index: 0,
            pts_ticks: 0,
            pts_sec: 0.0,
            center_px: Some(Point2D::new(f64::NAN, 10.0)),
            candidate_px: None,
            nose_px: None,
            tail_px: None,
            confirmed: true,
        };
        let refs = [&bad_pt];
        let payload = SidecarExportPayload {
            exported_at_utc: "2026-12-29T00:00:00Z",
            producer: ProducerInfo {
                name: PRODUCER_NAME,
                version: "1.2.12",
            },
            video: VideoSidecarInfo {
                relative_path: "clip.mp4",
                width_px: 1280,
                height_px: 720,
                rotation_deg: 0,
                time_base_num: 1,
                time_base_den: 90_000,
                first_pts_ticks: 0,
                nominal_fps: 60.0,
                sha256: DUMMY_SHA256,
            },
            sar_num: 1,
            sar_den: 1,
            sar_status: SarStatus::Explicit,
            rotation_applied_to_points: true,
            session_id: None,
            slate_alias: None,
            t0: ResolvedT0::unset(),
            cfr_report: &cfr,
            calibration: None,
            scale_px_per_m: None,
            floor_line: None,
            tracking_points: &refs,
            kinematics: None,
            source_table: None,
        };
        assert_eq!(
            format_tracking_sidecar_json(&payload),
            Err(SidecarError::NonFiniteRequiredValue(
                "tracking_points[].center_px"
            ))
        );
    }
}
