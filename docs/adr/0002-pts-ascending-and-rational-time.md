# ADR-0002: PTS-Ascending 0-Based Indexing and `i128` Rational Time

- **Status**: Accepted
- **Date**: 2026-12-15

## Context

Real-world captures (smartphones, screen recorders, trimmed MP4s) frequently use Variable Frame Rate (VFR), B-frame reordering (DTS != PTS), and non-zero start PTS. Computing `frame / avg_fps` in floating point causes frame drift and rounding errors.

## Decision

1. On file open, scan packets without decoding pixels, resolve missing PTS (`pts -> dts -> prev + duration`), and stable-sort by `(pts, packet_order)` into a 0-based `FrameIndexTable`.
2. Perform all timestamp, relative `T0`, `dt`, and anomaly-threshold math in exact `i128` integer rationals.
3. Display relative time (`pts - pts[0]`) in ms (3 decimals) when `time_base` divides integer milliseconds, and in µs (6 decimals) otherwise, preventing false precision on `1/1000` MKV containers.

## Consequences

- Every `±1` step maps 1-to-1 to an actual recorded frame with zero skips or duplicates.
- Frame numbers do not necessarily match external CFR editor SMPTE timecodes on VFR clips; UI mitigates this by always showing dual readouts (`#N / Total` + exact time + `dt` + VFR/DROP/DUP badges).
- Displayed timestamps represent container-recorded PTS and do not correct hardware crystal drift (typically 20–100 ppm).
