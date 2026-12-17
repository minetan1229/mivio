use std::fmt;

use crate::time::{select_precision, Rational, TimePrecision};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureType {
    I,
    P,
    B,
    Unknown,
}

impl fmt::Display for PictureType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::I => "I",
            Self::P => "P",
            Self::B => "B",
            Self::Unknown => "?",
        };
        f.write_str(label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AnomalyFlag {
    Drop,
    Dup,
    Vfr,
}

impl AnomalyFlag {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Drop => "DROP",
            Self::Dup => "DUP",
            Self::Vfr => "VFR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamRateKind {
    Cfr,
    Vfr,
    NotApplicable,
}

impl fmt::Display for StreamRateKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Cfr => "CFR",
            Self::Vfr => "VFR",
            Self::NotApplicable => "N/A",
        };
        f.write_str(label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawPacketMeta {
    pub pts: Option<i64>,
    pub dts: Option<i64>,
    pub duration: Option<i64>,
    pub is_keyframe: bool,
    pub pkt_pos: Option<i64>,
    pub pkt_size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameEntry {
    pub index: usize,
    pub pts: i64,
    pub pts_delta_prev: Option<i64>,
    pub is_keyframe: bool,
    pub pkt_pos: Option<i64>,
    pub pkt_size: u32,
    pub anomalies: Vec<AnomalyFlag>,
    pub estimated_dropped: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameIndexTable {
    time_base: Rational,
    precision: TimePrecision,
    entries: Vec<FrameEntry>,
    nominal_delta_ticks: Option<i64>,
    rate_kind: StreamRateKind,
    drop_count: usize,
    dup_count: usize,
}

impl FrameIndexTable {
    pub fn from_packets(time_base: Rational, packets: &[RawPacketMeta]) -> Option<Self> {
        if packets.is_empty() || time_base.num() <= 0 || time_base.den() <= 0 {
            return None;
        }

        let mut resolved: Vec<(i64, usize, RawPacketMeta)> = Vec::with_capacity(packets.len());
        let mut last_pts: Option<i64> = None;
        let mut last_duration: i64 = infer_initial_duration(packets);

        for (order, pkt) in packets.iter().copied().enumerate() {
            let pts = pkt.pts.or(pkt.dts).unwrap_or_else(|| match last_pts {
                Some(prev) => prev.saturating_add(last_duration),
                None => 0,
            });
            if let Some(dur) = pkt.duration {
                if dur > 0 {
                    last_duration = dur;
                }
            }
            last_pts = Some(pts);
            resolved.push((pts, order, pkt));
        }

        resolved.sort_by_key(|(pts, order, _)| (*pts, *order));

        let mut deltas: Vec<i64> = Vec::with_capacity(resolved.len().saturating_sub(1));
        for pair in resolved.windows(2) {
            deltas.push(pair[1].0.saturating_sub(pair[0].0));
        }

        let (nominal_delta_ticks, rate_kind, tol_ticks) = classify_stream_rate(&deltas);

        let mut entries: Vec<FrameEntry> = Vec::with_capacity(resolved.len());
        let mut drop_count = 0usize;
        let mut dup_count = 0usize;

        for (index, (pts, _, pkt)) in resolved.into_iter().enumerate() {
            let pts_delta_prev = if index == 0 {
                None
            } else {
                Some(deltas[index - 1])
            };

            let (anomalies, estimated_dropped) = match (pts_delta_prev, nominal_delta_ticks) {
                (Some(delta), Some(d_nom)) if deltas.len() >= 2 => {
                    classify_frame_delta(delta, d_nom, tol_ticks)
                }
                _ => (Vec::new(), 0),
            };

            if anomalies.contains(&AnomalyFlag::Drop) {
                drop_count += 1;
            }
            if anomalies.contains(&AnomalyFlag::Dup) {
                dup_count += 1;
            }

            entries.push(FrameEntry {
                index,
                pts,
                pts_delta_prev,
                is_keyframe: pkt.is_keyframe,
                pkt_pos: pkt.pkt_pos,
                pkt_size: pkt.pkt_size,
                anomalies,
                estimated_dropped,
            });
        }

        Some(Self {
            time_base,
            precision: select_precision(time_base),
            entries,
            nominal_delta_ticks,
            rate_kind,
            drop_count,
            dup_count,
        })
    }

    pub const fn time_base(&self) -> Rational {
        self.time_base
    }

    pub const fn precision(&self) -> TimePrecision {
        self.precision
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn first_pts(&self) -> i64 {
        self.entries[0].pts
    }

    pub fn entry(&self, index: usize) -> Option<&FrameEntry> {
        self.entries.get(index)
    }

    pub fn entries(&self) -> &[FrameEntry] {
        &self.entries
    }

    pub const fn nominal_delta_ticks(&self) -> Option<i64> {
        self.nominal_delta_ticks
    }

    pub const fn rate_kind(&self) -> StreamRateKind {
        self.rate_kind
    }

    pub const fn drop_count(&self) -> usize {
        self.drop_count
    }

    pub const fn dup_count(&self) -> usize {
        self.dup_count
    }

    pub fn relative_time(&self, index: usize) -> Option<Rational> {
        let entry = self.entry(index)?;
        let delta = entry.pts.checked_sub(self.first_pts())?;
        Rational::from_pts_delta(delta, self.time_base)
    }

    pub fn total_duration(&self) -> Option<Rational> {
        let last = self.entries.last()?;
        let base_delta = last.pts.checked_sub(self.first_pts())?;
        let extra = self.nominal_delta_ticks.unwrap_or(0);
        let total_ticks = base_delta.checked_add(extra)?;
        Rational::from_pts_delta(total_ticks, self.time_base)
    }

    pub fn nearest_keyframe_at_or_before(&self, target_index: usize) -> usize {
        let clamped = target_index.min(self.entries.len().saturating_sub(1));
        for i in (0..=clamped).rev() {
            if self.entries[i].is_keyframe {
                return i;
            }
        }
        0
    }
}

fn infer_initial_duration(packets: &[RawPacketMeta]) -> i64 {
    if let Some(dur) = packets.iter().filter_map(|p| p.duration).find(|&d| d > 0) {
        return dur;
    }
    let mut prev: Option<i64> = None;
    for pkt in packets {
        if let Some(ts) = pkt.pts.or(pkt.dts) {
            if let Some(p) = prev {
                let diff = ts.saturating_sub(p);
                if diff > 0 {
                    return diff;
                }
            }
            prev = Some(ts);
        }
    }
    1
}

fn classify_stream_rate(deltas: &[i64]) -> (Option<i64>, StreamRateKind, i128) {
    if deltas.is_empty() {
        return (None, StreamRateKind::NotApplicable, 1);
    }
    let mut sorted = deltas.to_vec();
    sorted.sort_unstable();
    let d_nom = sorted[(sorted.len() - 1) / 2];
    if d_nom <= 0 {
        return (Some(d_nom), StreamRateKind::Vfr, 1);
    }
    let d_nom_128 = i128::from(d_nom);
    let ceil_two_pct = (d_nom_128 * 2 + 99) / 100;
    let tol_ticks = ceil_two_pct.max(1);
    let all_within_tol = deltas
        .iter()
        .all(|&d| (i128::from(d) - d_nom_128).abs() <= tol_ticks);
    let rate_kind = if all_within_tol {
        StreamRateKind::Cfr
    } else {
        StreamRateKind::Vfr
    };
    (Some(d_nom), rate_kind, tol_ticks)
}

fn classify_frame_delta(delta: i64, d_nom: i64, tol_ticks: i128) -> (Vec<AnomalyFlag>, u64) {
    if d_nom <= 0 {
        return if delta <= 0 {
            (vec![AnomalyFlag::Dup], 0)
        } else {
            (vec![AnomalyFlag::Vfr], 0)
        };
    }
    let d = i128::from(delta);
    let nom = i128::from(d_nom);

    if d <= 0 || d * 100 < nom * 50 {
        return (vec![AnomalyFlag::Dup], 0);
    }
    if d * 100 > nom * 150 {
        let ratio_rounded = (2 * d + nom) / (2 * nom);
        let dropped = ratio_rounded.saturating_sub(1).max(1) as u64;
        return (vec![AnomalyFlag::Drop], dropped);
    }
    if (d - nom).abs() > tol_ticks && (d * 100 < nom * 95 || d * 100 > nom * 105) {
        return (vec![AnomalyFlag::Vfr], 0);
    }
    (Vec::new(), 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkt(pts: Option<i64>, dts: Option<i64>, is_keyframe: bool) -> RawPacketMeta {
        RawPacketMeta {
            pts,
            dts,
            duration: Some(3000),
            is_keyframe,
            pkt_pos: Some(0),
            pkt_size: 1000,
        }
    }

    #[test]
    fn sorts_b_frame_reordered_packets_by_pts_ascending() {
        let tb = Rational::new(1, 90000).unwrap();
        let packets = vec![
            pkt(Some(10_000), Some(10_000), true),
            pkt(Some(19_000), Some(13_000), false),
            pkt(Some(13_000), Some(16_000), false),
            pkt(Some(16_000), Some(19_000), false),
        ];
        let table = FrameIndexTable::from_packets(tb, &packets).unwrap();
        assert_eq!(table.len(), 4);
        let pts_seq: Vec<i64> = table.entries().iter().map(|e| e.pts).collect();
        assert_eq!(pts_seq, vec![10_000, 13_000, 16_000, 19_000]);
        assert_eq!(table.relative_time(0), Rational::new(0, 1));
        assert_eq!(table.rate_kind(), StreamRateKind::Cfr);
    }

    #[test]
    fn resolves_missing_pts_from_dts_or_previous_duration() {
        let tb = Rational::new(1, 90000).unwrap();
        let packets = vec![
            pkt(Some(0), Some(0), true),
            pkt(None, Some(3000), false),
            pkt(None, None, false),
        ];
        let table = FrameIndexTable::from_packets(tb, &packets).unwrap();
        let pts_seq: Vec<i64> = table.entries().iter().map(|e| e.pts).collect();
        assert_eq!(pts_seq, vec![0, 3000, 6000]);
    }

    #[test]
    fn mkv_33_33_34_ms_pattern_is_classified_as_cfr() {
        let tb = Rational::new(1, 1000).unwrap();
        let mut pts = 0i64;
        let intervals = [33, 33, 34, 33, 33, 34, 33, 33, 34];
        let mut packets = vec![pkt(Some(pts), Some(pts), true)];
        for &dt in &intervals {
            pts += dt;
            packets.push(pkt(Some(pts), Some(pts), false));
        }
        let table = FrameIndexTable::from_packets(tb, &packets).unwrap();
        assert_eq!(table.rate_kind(), StreamRateKind::Cfr);
        assert_eq!(table.drop_count(), 0);
        assert_eq!(table.dup_count(), 0);
        assert!(table.entries().iter().all(|e| e.anomalies.is_empty()));
    }

    #[test]
    fn detects_drop_dup_and_vfr_anomalies() {
        let tb = Rational::new(1, 1000).unwrap();
        let pts_list = [0, 33, 66, 66, 99, 132, 231, 275];
        let packets: Vec<RawPacketMeta> = pts_list
            .iter()
            .enumerate()
            .map(|(i, &p)| pkt(Some(p), Some(p), i == 0))
            .collect();
        let table = FrameIndexTable::from_packets(tb, &packets).unwrap();
        assert_eq!(table.rate_kind(), StreamRateKind::Vfr);
        assert_eq!(table.entry(3).unwrap().anomalies, vec![AnomalyFlag::Dup]);
        assert_eq!(table.entry(6).unwrap().anomalies, vec![AnomalyFlag::Drop]);
        assert_eq!(table.entry(6).unwrap().estimated_dropped, 2);
        assert_eq!(table.entry(7).unwrap().anomalies, vec![AnomalyFlag::Vfr]);
    }

    #[test]
    fn single_frame_stream_is_not_applicable_and_safe() {
        let tb = Rational::new(1, 90000).unwrap();
        let table = FrameIndexTable::from_packets(tb, &[pkt(Some(500), Some(500), true)]).unwrap();
        assert_eq!(table.len(), 1);
        assert_eq!(table.rate_kind(), StreamRateKind::NotApplicable);
        assert_eq!(table.nearest_keyframe_at_or_before(0), 0);
    }

    #[test]
    fn nearest_keyframe_lookup_finds_preceding_keyframe() {
        let tb = Rational::new(1, 1000).unwrap();
        let packets = vec![
            pkt(Some(0), Some(0), true),
            pkt(Some(33), Some(33), false),
            pkt(Some(66), Some(66), false),
            pkt(Some(99), Some(99), true),
            pkt(Some(132), Some(132), false),
        ];
        let table = FrameIndexTable::from_packets(tb, &packets).unwrap();
        assert_eq!(table.nearest_keyframe_at_or_before(2), 0);
        assert_eq!(table.nearest_keyframe_at_or_before(3), 3);
        assert_eq!(table.nearest_keyframe_at_or_before(4), 3);
    }

    #[test]
    fn zero_nominal_delta_only_flags_non_positive_deltas_as_dup() {
        let tb = Rational::new(1, 1000).unwrap();
        let packets = [0, 0, 0, 33, 66]
            .iter()
            .enumerate()
            .map(|(i, &pts)| RawPacketMeta {
                pts: Some(pts),
                dts: Some(pts),
                duration: Some(33),
                is_keyframe: i == 0,
                pkt_pos: Some(0),
                pkt_size: 128,
            })
            .collect::<Vec<_>>();
        let table = FrameIndexTable::from_packets(tb, &packets).unwrap();
        assert_eq!(table.entry(1).unwrap().anomalies, vec![AnomalyFlag::Dup]);
        assert_eq!(table.entry(2).unwrap().anomalies, vec![AnomalyFlag::Dup]);
        assert_eq!(table.entry(3).unwrap().anomalies, vec![AnomalyFlag::Vfr]);
        assert_eq!(table.entry(4).unwrap().anomalies, vec![AnomalyFlag::Vfr]);
    }

    #[test]
    fn infers_initial_duration_when_leading_packets_lack_pts_and_duration() {
        let tb = Rational::new(1, 1000).unwrap();
        let packets = vec![
            RawPacketMeta {
                pts: None,
                dts: None,
                duration: None,
                is_keyframe: true,
                pkt_pos: Some(0),
                pkt_size: 100,
            },
            RawPacketMeta {
                pts: None,
                dts: None,
                duration: None,
                is_keyframe: false,
                pkt_pos: Some(100),
                pkt_size: 100,
            },
            RawPacketMeta {
                pts: Some(66),
                dts: Some(66),
                duration: Some(33),
                is_keyframe: false,
                pkt_pos: Some(200),
                pkt_size: 100,
            },
            RawPacketMeta {
                pts: Some(99),
                dts: Some(99),
                duration: Some(33),
                is_keyframe: false,
                pkt_pos: Some(300),
                pkt_size: 100,
            },
        ];
        let table = FrameIndexTable::from_packets(tb, &packets).unwrap();
        let pts_seq: Vec<i64> = table.entries().iter().map(|e| e.pts).collect();
        assert_eq!(pts_seq, vec![0, 33, 66, 99]);
        assert_eq!(table.dup_count(), 0);
    }
}
