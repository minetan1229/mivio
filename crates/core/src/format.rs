use crate::index::{AnomalyFlag, FrameIndexTable};
use crate::time::{
    format_interval_ms, format_seconds_signed, format_seconds_unsigned, format_timecode, Rational,
};

pub const MEASUREMENT_HEADERS: [&str; 11] = [
    "file_name",
    "frame_index",
    "total_frames",
    "pts",
    "time_base",
    "time_sec",
    "t0_frame_index",
    "delta_frames",
    "delta_time_sec",
    "dt_prev_ms",
    "anomaly_flags",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudReadout {
    pub frame_position: String,
    pub timecode: String,
    pub t0_label: String,
    pub delta_frames_label: String,
    pub delta_time_label: String,
    pub dt_prev_label: String,
    pub anomalies: Vec<AnomalyFlag>,
}

pub fn build_hud_readout(
    table: &FrameIndexTable,
    frame_index: usize,
    t0_frame: Option<usize>,
) -> Option<HudReadout> {
    let entry = table.entry(frame_index)?;
    let precision = table.precision();
    let total = table.len();
    let max_idx = total.saturating_sub(1);
    let width = max_idx.to_string().len().max(1);

    let frame_position = format!("#{frame_index:0width$} / {max_idx:0width$} (N={total})");
    let rel_time = table.relative_time(frame_index)?;
    let timecode = format_timecode(rel_time, precision);

    let (t0_label, delta_frames_label, delta_time_label) = match t0_frame.and_then(|t0| {
        let t0_entry = table.entry(t0)?;
        let pts_diff = entry.pts.checked_sub(t0_entry.pts)?;
        let dt_rat = Rational::from_pts_delta(pts_diff, table.time_base())?;
        let df = i128::try_from(frame_index)
            .ok()?
            .checked_sub(i128::try_from(t0).ok()?)?;
        Some((t0, df, dt_rat))
    }) {
        Some((t0, df, dt_rat)) => {
            let df_str = if df >= 0 {
                format!("+{df}f")
            } else {
                format!("{df}f")
            };
            (
                format!("T0: #{t0}"),
                format!("Δf: {df_str}"),
                format!("Δt: {} s", format_seconds_signed(dt_rat, precision)),
            )
        }
        None => (
            "T0: --".to_string(),
            "Δf: --".to_string(),
            "Δt: --".to_string(),
        ),
    };

    let dt_prev_label = match entry
        .pts_delta_prev
        .and_then(|d| Rational::from_pts_delta(d, table.time_base()))
    {
        Some(dt_rat) => format!("dt: {} ms", format_interval_ms(dt_rat, precision)),
        None => "dt: --".to_string(),
    };

    Some(HudReadout {
        frame_position,
        timecode,
        t0_label,
        delta_frames_label,
        delta_time_label,
        dt_prev_label,
        anomalies: entry.anomalies.clone(),
    })
}

pub fn format_measurement_tsv(
    file_name: &str,
    table: &FrameIndexTable,
    frame_index: usize,
    t0_frame: Option<usize>,
) -> Option<String> {
    let fields = build_row_fields(file_name, table, frame_index, t0_frame)?;
    let sanitized: Vec<String> = fields.into_iter().map(sanitize_tsv_field).collect();
    Some(format!("{}\n", sanitized.join("\t")))
}

pub fn format_measurement_csv(
    file_name: &str,
    table: &FrameIndexTable,
    frame_index: usize,
    t0_frame: Option<usize>,
) -> Option<String> {
    let fields = build_row_fields(file_name, table, frame_index, t0_frame)?;
    let escaped: Vec<String> = fields.into_iter().map(escape_csv_field).collect();
    Some(format!("{}\n", escaped.join(",")))
}

pub fn format_header_tsv() -> String {
    format!("{}\n", MEASUREMENT_HEADERS.join("\t"))
}

pub fn format_header_csv() -> String {
    format!("{}\n", MEASUREMENT_HEADERS.join(","))
}

pub fn format_measurement_table_tsv(
    file_name: &str,
    table: &FrameIndexTable,
    frame_indices: &[usize],
    t0_frame: Option<usize>,
) -> String {
    let mut out = format_header_tsv();
    for &idx in frame_indices {
        if let Some(row) = format_measurement_tsv(file_name, table, idx, t0_frame) {
            out.push_str(&row);
        }
    }
    out
}

pub fn format_measurement_table_csv(
    file_name: &str,
    table: &FrameIndexTable,
    frame_indices: &[usize],
    t0_frame: Option<usize>,
) -> String {
    let mut out = format_header_csv();
    for &idx in frame_indices {
        if let Some(row) = format_measurement_csv(file_name, table, idx, t0_frame) {
            out.push_str(&row);
        }
    }
    out
}

fn build_row_fields(
    file_name: &str,
    table: &FrameIndexTable,
    frame_index: usize,
    t0_frame: Option<usize>,
) -> Option<[String; 11]> {
    let entry = table.entry(frame_index)?;
    let precision = table.precision();
    let rel_time = table.relative_time(frame_index)?;

    let (t0_str, df_str, dt_str) = match t0_frame.and_then(|t0| {
        let t0_entry = table.entry(t0)?;
        let pts_diff = entry.pts.checked_sub(t0_entry.pts)?;
        let dt_rat = Rational::from_pts_delta(pts_diff, table.time_base())?;
        let df = i128::try_from(frame_index)
            .ok()?
            .checked_sub(i128::try_from(t0).ok()?)?;
        Some((t0, df, dt_rat))
    }) {
        Some((t0, df, dt_rat)) => (
            t0.to_string(),
            df.to_string(),
            format_seconds_signed(dt_rat, precision),
        ),
        None => (String::new(), String::new(), String::new()),
    };

    let dt_prev_ms = entry
        .pts_delta_prev
        .and_then(|d| Rational::from_pts_delta(d, table.time_base()))
        .map(|r| format_interval_ms(r, precision))
        .unwrap_or_default();

    let mut flags = entry.anomalies.clone();
    flags.sort();
    let anomaly_str = flags
        .iter()
        .map(|f| f.as_str())
        .collect::<Vec<_>>()
        .join("|");

    Some([
        neutralize_formula_prefix(file_name),
        frame_index.to_string(),
        table.len().to_string(),
        entry.pts.to_string(),
        table.time_base().to_string(),
        format_seconds_unsigned(rel_time, precision),
        t0_str,
        df_str,
        dt_str,
        dt_prev_ms,
        anomaly_str,
    ])
}

fn neutralize_formula_prefix(field: &str) -> String {
    let trimmed = field.trim_start_matches([' ', '\t', '\r', '\n']);
    if trimmed.starts_with(['=', '+', '-', '@']) || field.starts_with(['\t', '\r']) {
        format!("'{field}")
    } else {
        field.to_string()
    }
}

fn sanitize_tsv_field(field: String) -> String {
    field
        .chars()
        .map(|ch| match ch {
            '\t' | '\r' | '\n' => ' ',
            other => other,
        })
        .collect()
}

fn escape_csv_field(field: String) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let doubled = field.replace('"', "\"\"");
        format!("\"{doubled}\"")
    } else {
        field
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::RawPacketMeta;

    fn sample_table() -> FrameIndexTable {
        let tb = Rational::new(1, 1000).unwrap();
        let packets = [0, 33, 66, 165]
            .iter()
            .enumerate()
            .map(|(i, &pts)| RawPacketMeta {
                pts: Some(pts),
                dts: Some(pts),
                duration: Some(33),
                is_keyframe: i == 0,
                pkt_pos: Some(0),
                pkt_size: 500,
            })
            .collect::<Vec<_>>();
        FrameIndexTable::from_packets(tb, &packets).unwrap()
    }

    #[test]
    fn formats_11_column_tsv_and_csv_with_escaping() {
        let table = sample_table();
        let tsv = format_measurement_tsv("a\tb.mp4", &table, 3, Some(1)).unwrap();
        assert_eq!(
            tsv,
            "a b.mp4\t3\t4\t165\t1/1000\t0.165\t1\t2\t+0.132\t99\tDROP\n"
        );
        let csv = format_measurement_csv("clip,\"1\".mp4", &table, 0, None).unwrap();
        assert_eq!(csv, "\"clip,\"\"1\"\".mp4\",0,4,0,1/1000,0.000,,,,,\n");
    }

    #[test]
    fn formats_multi_row_11_column_tables_preserving_header_order() {
        let table = sample_table();
        let tsv_table = format_measurement_table_tsv("clip.mp4", &table, &[1, 3], Some(1));
        let lines: Vec<&str> = tsv_table.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].split('\t').count(), 11);
        assert_eq!(lines[0], MEASUREMENT_HEADERS.join("\t"));
        assert!(tsv_table.ends_with('\n'));
        assert!(!tsv_table.contains('\r'));

        let csv_table = format_measurement_table_csv("clip.mp4", &table, &[0, 2], None);
        let csv_lines: Vec<&str> = csv_table.lines().collect();
        assert_eq!(csv_lines.len(), 3);
        assert_eq!(csv_lines[0], MEASUREMENT_HEADERS.join(","));
    }

    #[test]
    fn hud_readout_renders_t0_and_missing_t0() {
        let table = sample_table();
        let hud0 = build_hud_readout(&table, 0, None).unwrap();
        assert_eq!(hud0.frame_position, "#0 / 3 (N=4)");
        assert_eq!(hud0.t0_label, "T0: --");
        assert_eq!(hud0.dt_prev_label, "dt: --");

        let hud3 = build_hud_readout(&table, 3, Some(1)).unwrap();
        assert_eq!(hud3.t0_label, "T0: #1");
        assert_eq!(hud3.delta_frames_label, "Δf: +2f");
        assert_eq!(hud3.delta_time_label, "Δt: +0.132 s");
        assert_eq!(hud3.dt_prev_label, "dt: 99 ms");
        assert_eq!(hud3.anomalies, vec![AnomalyFlag::Drop]);
    }

    #[test]
    fn neutralizes_spreadsheet_formula_prefix_in_file_name() {
        let table = sample_table();
        let tsv = format_measurement_tsv("=cmd|' /C calc'!A0.mp4", &table, 0, None).unwrap();
        assert!(tsv.starts_with("'=cmd|' /C calc'!A0.mp4\t"));
        let csv = format_measurement_csv("+1+1.mp4", &table, 0, None).unwrap();
        assert!(csv.starts_with("'+1+1.mp4,"));
    }
}
