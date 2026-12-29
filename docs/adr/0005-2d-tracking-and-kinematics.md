# ADR 0005: 60fps 2D Semi-Automatic Tracking, Kinematics & Sidecar JSON

## Status

Accepted

## Context

`mivio` provides frame-accurate, PTS-ascending time measurement and fixed 11-column TSV/CSV export. Users analyzing 60fps+ constant frame rate (CFR) videos of flying objects (such as paper airplanes) also need initial launch velocity (`v0_mps`), flight path angle (`gamma0_deg`), pitch attitude angle (`theta0_deg`), angle of attack (`alpha0_deg`), and initial reference height (`h0_m`) while keeping `mivio` lightweight, zero-runtime-dependency, and 100% backward-compatible.

## Decisions

### 1. Layered CFR `±1 ms` Quality Check (`crates/core/src/cfr_quality.rs`)
- `crates/core/src/index.rs` (`FrameIndexTable`) and `crates/core/src/format.rs` (11-column TSV/CSV) remain completely unchanged for strict backward compatibility.
- A dedicated pure-integer (`i128`) evaluator checks every adjacent PTS delta `d_i` against nominal interval `d_nom` using `|d_i - d_nom| * tb_num * 1000 > tb_den` (exact `±1 ms` threshold, zero floating-point timestamp math).
- Both full-stream and tracked-window intervals are evaluated so users receive immediate UI warnings and exact `cfr_valid` / `pts_anomaly_frames` export metadata.

### 2. Coordinate System, SAR & Sign Conventions (`crates/core/src/tracking.rs`, `kinematics.rs`)
- All calibration, floor, and tracking coordinates are stored in upright source-pixel space (`DecodedFrame` coordinates after `DisplayMatrix` rotation, `(0..width, 0..height)`).
- Non-square SAR (`sar_num != sar_den`) scales horizontal pixel coordinates by `sar_num / sar_den` during physical distance/kinematics calculations so a single scalar `scale_px_per_m` remains geometrically accurate; UI also warns when SAR is non-square.
- Physics vertical axis `+y` points upward (`y_phys = -y_px / scale_px_per_m`).
- Horizontal flight direction sign `d_x = sign(vx_img)` (auto-inferred with optional manual flip) is applied consistently to both horizontal displacement and the nose-to-tail vector `(x_nose - x_tail)` so both left-to-right and right-to-left flights yield intuitive elevation angles `gamma0_deg`, `theta0_deg` in `(-90°, +90°)` and `alpha0_deg = theta0_deg - gamma0_deg` (positive nose-up).
- Optional floor reference line supports either a single horizontal line (`y = y_floor`) or a 2-point tilted line segment; `h0_m` is the signed perpendicular distance from the fitted `t0` position above the floor line.

### 3. OLS Kinematics over 4–6 Consecutive Frames
- Relative timestamps `tau_i = (pts[i] - pts[t0]) * tb_num / tb_den` are derived from exact `i128` PTS deltas and shifted so `tau_0 = 0`, preventing Vandermonde ill-conditioning.
- Horizontal motion uses linear OLS: `x(tau) = x0 + vx0 * tau`.
- Vertical motion uses free quadratic OLS: `y(tau) = y0 + vy0 * tau + 0.5 * ay * tau^2` (`ay` is NOT fixed to `-g` because aerodynamic lift and gravity act simultaneously).
- 3×3 normal equations are solved via Gaussian elimination with partial pivoting and singularity checks (never emitting `NaN`/`Inf`).
- `fit_residual_px` reports the 2D RMS pixel residual across all tracked points.

### 4. Semi-Automatic ROI Snap Assist (`crates/core/src/snap.rs`)
- Zero AI/ONNX/OpenCV dependencies.
- When advancing frames, a lightweight pure-Rust ROI search around the constant-velocity predicted position combines frame-to-frame luminance difference (`|Y_curr - Y_prev|`) with border-ring background-subtracted luminance centroid estimation.
- The suggested position is rendered only as an unconfirmed dashed candidate marker (`candidate_px`); human verification/adjustment and explicit confirmation are mandatory on every frame. Nose/tail placement is always manual.

### 5. Zero-Dependency Sidecar JSON & UTC Formatting (`crates/core/src/sidecar_json.rs`)
- `crates/core` retains zero external dependencies (`[dependencies]` empty) via a deterministic hand-written JSON serializer (`snake_case`, full string escaping, `null` for optional/non-finite fields).
- `exported_at` uses ISO8601 UTC (`YYYY-MM-DDTHH:MM:SSZ`) computed from Unix epoch seconds via Howard Hinnant's `civil_from_days` algorithm (zero `chrono`/`time` dependency).
- Sidecar JSON is written off the UI thread via `WorkerAction::SaveTrackingJson` to preserve the 0% idle CPU contract.

## Consequences

- Zero new external crates or license/notice changes.
- All existing 11-column TSV/CSV outputs, `FrameIndexTable` semantics, and CI guardrails remain intact.
- Full raw inputs (calibration points, floor line, per-frame pixel coordinates and PTS) are exported alongside computed kinematics for independent external verification.

## v1.2.12 Addendum: Sidecar JSON "1.1.0" Contract & Single-Clip Measurement UX

- **Schema `"1.1.0"` & Explicit `null` Policy**: `SIDECAR_SCHEMA_VERSION` is bumped to `"1.1.0"`. Every non-nullable and nullable required key is always emitted (no `skip_serializing_if`) so downstream consumers (`milcy_alg_v2`) can distinguish schema bugs from valid missing values and Fail Fast on version mismatch.
- **Rational Time & Nanosecond Precision (`:.9`)**: `video.time_base_num`, `video.time_base_den`, `video.first_pts_ticks`, and `tracking_points[].pts_ticks` are the primary rational truth; `pts_sec` and `t0.pts_sec` are derived via exact `i128` rational arithmetic to 9 decimal places (`:.9`), preventing microsecond rounding flips near `Δt_ols ∈ [0.10 - 1e-6, 0.20 + 1e-6] s`.
- **Coordinate Responsibility Boundary**: `mivio` exports upright raw pixel coordinates (`origin: "top_left"`, `y_axis: "down"`, `pixel_center_convention: "pixel_center_half_integer"`, `sar_applied_to_raw_points: false`, `sar_applied_to_scale: true`, `sar_normalization: "scale_x_by_sar"`, `rotation_applied_to_points: true`) along with `sar_status: "explicit" | "assumed_square"` (safe `1:1` fallback when FFmpeg reports missing/invalid SAR). Downstream `milcy_alg_v2` applies isotropic SAR scaling to raw points once at ingestion and flips Y upward.
- **Independent Top-Level `t0` & `7..=13` Point Convention**: Top-level `t0` (`frame_index`, `pts_ticks`, `pts_sec`, `source: "detected" | "manual" | "unset"`) is emitted even when `kinematics` is `null`. Recommended window is `7..=13` points (`4..=6` emits `low_dof_warning`; `14+` points are exported uncapped for downstream `t0`-anchored windowing).
- **Non-Blocking Export Bundle & Idle CPU 0%**: Video SHA-256 and atomic TSV/CSV + JSON `"1.1.0"` bundle writes run on dedicated `mivio-sha256` and `mivio-export` threads so the decoder worker and UI thread never block. The 1-step Undo toast expires via an idempotent 1500ms `request_repaint_after` timer and returns to zero polling once cleared.
