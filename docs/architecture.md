# mivio Architecture & Behavioral Specification

## 1. Workspace & Dependency Structure (SOLID / DIP)

```text
mivio/
├── crates/
│   ├── core/             # Pure Rust (zero deps, zero FFI, zero GUI): Rational time, FrameIndexTable, LRU FrameCache, MeasurementFormatter, CFR quality, 2D tracking/kinematics/snap/sidecar JSON, modular AppState machine, Ports
│   ├── decoder-ffmpeg/   # FFmpeg Adapter: libav* wrapper, DisplayMatrix rotation, swscale color fidelity, synthetic oracle integration tests
│   └── app/              # Thin UI: eframe/egui, theme.rs, Painter timeline & boot loader, OS adapters (Clipboard/FileDialog/Clock)
├── docs/
│   ├── architecture.md   # This document
│   ├── testing-and-ci.md # Oracle tests, invariants, CI gates
│   ├── roadmap.md        # v1 scope, Non-Goals, v2+ candidates
│   └── adr/              # Architecture Decision Records
├── assets/
│   └── logo.svg          # Unified geometric mark (README, icon, boot motif)
├── tools/
│   ├── check_no_comments.py
│   ├── check_guardrails.py
│   └── verify.py
├── THIRD_PARTY_NOTICES
└── .github/workflows/ci.yml
```

Dependencies always point inward toward `crates/core`:
- `crates/core` defines four Port traits: `FrameDecoder`, `ClockSource`, `ClipboardPort`, `FileDialogPort`.
- `crates/decoder-ffmpeg` implements `FrameDecoder` only.
- `crates/app` composes `core` + `decoder-ffmpeg` + OS adapters and owns zero timing, indexing, or caching logic.

## 2. Frame Indexing, Exact Time & Anomaly Detection

### 2.1 PTS-Ascending 0-Based Index (`FrameIndexTable`)
- On file open, scan all packets of the primary video stream without decoding pixels.
- **Stream Selection**: Ignore streams with `AV_DISPOSITION_ATTACHED_PIC` (cover art). If no video stream remains, return `ErrorKind::NoVideoStream`.
- **Missing PTS (`AV_NOPTS_VALUE`) Fallback**: Use `packet.pts`, else `packet.dts`, else `prev_pts + prev_duration`.
- **Ordering**: Stable sort by `(pts, original_packet_order)` to assign 0-based frame indices `0..N-1` and record keyframe flags and byte offsets. Empty streams (`N == 0`) return `ErrorKind::EmptyVideoStream`.

### 2.2 Exact `i128` Rational Time
- All time math uses `i128` integer rationals (`num / den`); floating-point (`f32`/`f64`) is forbidden for timestamps.
- Relative frame time: `t_i = (pts[i] - pts[0]) * tb_num / tb_den` seconds (`pts[0]` normalizes frame `#0` to `0.000`).
- **Adaptive Precision**:
  - **ms mode (3 decimals)**: `(tb_num * 1000) % tb_den == 0` and `tb_num * 1000 >= tb_den` (e.g., MKV `1/1000`).
  - **µs mode (6 decimals)**: All other time bases (e.g., `1/90000`, `1001/30000`).
- Rounding uses integer Half-Away-From-Zero: `sign(p) * ((2 * |p| * S + q) / (2 * q))`.

### 2.3 VFR / DROP / DUP Classification
Given adjacent PTS deltas `d_i = pts[i] - pts[i-1]` for `i = 1..N-1`:
- `N < 2`: Stream rate is `N/A`; all frame badges off.
- Nominal interval `d_nom`: Lower median of sorted `d_i`.
- **Stream-level CFR vs VFR**: `tol_ticks = max(1, ceil(d_nom * 2 / 100))`. If every `|d_i - d_nom| <= tol_ticks`, stream is `CFR` (prevents false VFR on MKV `33/33/34 ms`); otherwise `VFR`.
- **Frame-level Badges** (`N >= 3`, `d_nom > 0`):
  - `DUP`: `d_i == 0` or `d_i * 100 < d_nom * 50`.
  - `DROP`: `d_i * 100 > d_nom * 150`.
  - `VFR`: Neither `DUP` nor `DROP`, `|d_i - d_nom| > tol_ticks`, and outside `[95%, 105%]` of `d_nom`.

## 3. Caching & Data Reuse Architecture

1. **Current Frame (`current_frame: Option<Arc<DecodedFrame>>`)**: Held outside the LRU cache as the single source of truth for viewport rendering, PNG export, and clipboard copy.
2. **Decoded Frame LRU Cache**: Single byte-budgeted LRU keyed by `FrameIndex`, **strict `<= 512 MiB` (`536,870,912` bytes) cap**. If a single frame exceeds `512 MiB`, it renders via `current_frame` without entering the LRU. During keyframe-to-target seeks, all intermediate decoded frames are inserted into the LRU so backward stepping within the current GOP hits in `O(1)`.
3. **GPU Texture & Scaler Reuse**: `crates/app` caches `(generation_id, FrameIndex)` alongside `egui::TextureHandle`. Zoom/pan never triggers decoding or GPU upload. Same-resolution frame changes call `TextureHandle::set` in place. `crates/decoder-ffmpeg` caches `SwsContext` by `(src_w, src_h, src_fmt, dst_w, dst_h)`.
4. **Index Table**: Kept in memory for the active session only (disk sidecar cache deferred per YAGNI).
5. **App Persistence**: `eframe` persistence stores only window geometry, last opened folder, and recent files (MRU max 8). Zoom, pan, `T0`, and frame index reset cleanly on every new video open to prevent measurement errors.

## 4. FFmpeg Edge-Case Guarantees

- **EOF Drain**: Always flush the decoder with `avcodec_send_packet(NULL)` so trailing B-frame reordered frames are never dropped.
- **Rotation (`AV_PKT_DATA_DISPLAYMATRIX`)**: Apply 90°/180°/270° upright rotation immediately after RGBA conversion so display, cache, PNG save, and clipboard copy share one upright representation.
- **Color Space & Stride**: Propagate `color_space` and `color_range` via `sws_setColorspaceDetails` (defaulting `UNSPECIFIED` height `>= 720` to BT.709 Limited, `< 720` to BT.601 Limited). Copy RGBA row-by-row using `width * 4` bytes to handle odd-width `linesize` padding.
- **SAR != 1:1**: Viewport renders DAR-corrected aspect ratio; PNG export and clipboard copy preserve stored pixels; HUD displays the SAR ratio.
- **Windows Paths & File Locks**: Pre-check file readability and non-zero size via `std::fs::File::open`. Pass UTF-8 paths to FFmpeg without `std::fs::canonicalize`'s `\\?\` prefix. Wire `AtomicBool` cancel flag into FFmpeg's `interrupt_callback` for instant `Esc` / D&D cancellation.

## 5. Keybindings, IME/Focus Rules & TSV/CSV Output

### 5.1 Shortcuts & Input Hygiene
- **IME**: Disable IME (`set_ime_allowed(false)`) outside text inputs so single-key shortcuts work with Japanese IME enabled on Windows.
- **Focus**: When `ctx.wants_keyboard_input()` is `true`, only `Esc` (cancel input) is intercepted; `Ctrl+C` falls through to standard text selection copy. Otherwise `consume_key` captures `Tab` and `Space` at frame start, and toolbar buttons drop focus after clicks.
- **JIS Zoom**: Map `Key::Plus`, `Key::Equals`, Numpad `+`, and `Event::Text("+")` to zoom-in.
- **Key-Hold Backpressure**: Drive continuous stepping via `key_down` + internal `33 ms` timer + `!in_flight` + single-slot `pending_target` coalescing (ignoring OS repeat queue buildup). Any step/seek/jump immediately pauses playback.
- **Clipboard Reliability**: Retry Windows `OpenClipboard` up to 5 times (`10 ms` interval), reporting final failure in the status bar. Flatten copied images to opaque `alpha = 255`.

### 5.2 Keybinding Table
| Action | Primary | Secondary / Mouse |
| :--- | :--- | :--- |
| Step ±1 frame | `Right` / `Left` | `.` / `,` |
| Step ±10 frames | `Shift+Right` / `Shift+Left` | — |
| First / Last frame | `Home` / `End` | — |
| Jump to frame | `Ctrl+G` | `G` |
| Play / Pause | `Space` | — |
| Set / Clear / Jump `T0` | `T` / `Shift+T` / `Ctrl+T` (`J`) | — |
| Confirm ROI Snap (Center mode) | `Enter` | `Confirm Snap` button |
| Zoom In / Out | `+` (`=`) / `-` | Mouse wheel (cursor-centered) |
| Pan | — | Left / Middle drag |
| Fit / 100% Physical | `F` (`0` / `Ctrl+0`) / `1` (`Ctrl+1`) | — |
| Save PNG (`<stem>_f<idx:06>.png`) | `Ctrl+S` | — |
| Copy Image / TSV / CSV | `Ctrl+Shift+C` / `Ctrl+C` / `Ctrl+Alt+C` | — |
| Toggle HUD / Detail Panel | `H` / `D` (`I` / `Tab`) | — |
| Open File / Cancel | `Ctrl+O` (D&D) / `Esc` | — |

### 5.3 TSV / CSV Measurement Row (Fixed 11 Columns, No Header, `\n` Terminated)
`file_name`, `frame_index`, `total_frames`, `pts`, `time_base`, `time_sec`, `t0_frame_index`, `delta_frames`, `delta_time_sec`, `dt_prev_ms`, `anomaly_flags`

## 6. Async State Machine & Generation Isolation

- **States**: `Booting` -> `Transitioning` -> `Idle` | `LoadingVideo(gen, phase, progress)` | `Ready(gen, session)` | `Error(gen, kind, recoverable)`.
- **Single-Writer Generation Guard**: UI thread owns monotonic `active_generation_id: u64`. Every `OpenFile` or `Esc` cancel increments `active_generation_id`, sets the previous task's `cancel_token` (`AtomicBool`), drops the previous session/cache, and rejects any incoming `BgEvent` where `event.generation_id != active_generation_id`.
- **Core Invariants (CI-Enforced)**:
  1. Generation Isolation (stale `BgEvent` is a total no-op).
  2. Strict `<= 512 MiB` LRU Cap.
  3. Frame & PTS Bounds (`total_frames >= 1`, `pts[i] <= pts[i+1]`).
  4. Playback Exclusivity (`is_playing == false` outside `Ready` or after any step/seek/end).
  5. Bounded Repeat Backpressure (`!in_flight` + `33 ms` gate + immediate stop on release).
  6. Deterministic Rational Formatting & VFR/DROP/DUP classification.
  7. Boot & Cancel Liveness (no deadlock across all boot paths; `Esc` cancels immediately).

## 7. 60fps 2D Tracking, Kinematics & Sidecar JSON (`ADR 0005`)

- **Strict Backward Compatibility**: `FrameIndexTable` (`index.rs`) and the fixed 11-column TSV/CSV format (`format.rs`) remain untouched; 2D tracking layers cleanly on top inside `crates/core` with zero added crate dependencies.
- **CFR `±1 ms` Quality (`cfr_quality.rs`)**: Evaluates adjacent PTS deltas via `i128` integer arithmetic for both the full stream and tracked span.
- **Coordinate System & OLS Kinematics (`tracking.rs`, `kinematics.rs`, `snap.rs`)**: Stores coordinates in upright source-pixel space (`DecodedFrame`), applies SAR scaling for non-square pixels, assists frame-to-frame placement with an unconfirmed ROI snap candidate, and solves 4–6 frame linear-X + free-quadratic-Y OLS (`v0_mps`, `gamma0_deg`, `theta0_deg`, `alpha0_deg`, `h0_m`, `ay_mps2`, `fit_residual_px`).
- **Async Sidecar JSON (`sidecar_json.rs`)**: Hand-written `snake_case` serializer with ISO8601 UTC timestamps (`civil_from_days`) written off the UI thread via `WorkerAction::SaveTrackingJson`. See `docs/adr/0005-2d-tracking-and-kinematics.md` for full sign conventions and mathematical formulas.
