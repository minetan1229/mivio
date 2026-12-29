# Changelog

All notable changes to `mivio` are documented in this file.

## [1.2.12] - 2026-12-29

### Added
- **Sidecar JSON `"1.1.0"` Data Contract (`REQ-MIV-001` / `002` / `003`)**:
  - Updated `SIDECAR_SCHEMA_VERSION` to `"1.1.0"` with full fixed-key serialization (no key omission; explicit `null` for optional/absent values).
  - Added `producer.{name,version}`, `video.{width_px,height_px,rotation_deg,time_base_num,time_base_den,first_pts_ticks,nominal_fps,sha256}`, `sar_status` (`"explicit"` | `"assumed_square"`), structured `coordinate_space` (`pixel_center_half_integer`, `sar_normalization: "scale_x_by_sar"`), `cfr_scope`, independent top-level `t0.{frame_index,pts_ticks,pts_sec,source}`, and `source_table.{format,sha256}`.
  - Upgraded `pts_sec` and `t0.pts_sec` to rational nanosecond precision (`:.9`) using pure `i128` arithmetic, with integer `pts_ticks` strict-monotonicity verification.
  - Updated recommended tracking window to `7..=13` points (`low_dof_warning` for `4..=6` points; `14+` exported uncapped for downstream `t0`-window trimming).
- **Single-Clip Measurement UX (`REQ-MIV-004` / `005` / `006`)**:
  - Added slim 1-row 26px bottom status bar with 5 clickable chips (ID, Scale, Points, CFR/SAR, Export) and Canvas-First top-bar warning badge count when the right dock is closed.
  - Added pure egui-free 2D direction visualization (`viewport_primitives.rs`): fading trail, midpoint chevrons, clamped velocity arrow, angle/speed inline pill tag, and fixed screen-space compass with visual-only `Y↓`/`Y↑` toggle.
  - Added 1-step Undo (`Ctrl+Z` / button) with a 1500ms non-modal toast preserving Idle CPU 0%.
  - Added `session_id` / `slate_alias` inputs with ICU4X Unicode NFC normalization, control/bidi/invisible character validation, and `slate_alias` 3-way guard modal (Keep Data / Reset Clip / Cancel).
  - Added non-destructive video switch recovery (preserves active session on load failure or cancel) and Export Bundle (`Ctrl+E`) with pre-export soft-block validation modal and dedicated non-blocking `mivio-sha256` / `mivio-export` threads with atomic temp-file writes.
- **Guardrails & Maintainability**:
  - Added `crates/core/src/format_metrics.rs` and exhaustive `crates/app/src/ui/i18n.rs`.
  - Strengthened `tools/check_guardrails.py` to enforce zero dependencies in `crates/core/Cargo.toml` and zero `egui`/`eframe` imports in `viewport_primitives.rs`.

## [1.2.11] - 2026-12-25

### Changed
- **Seamless background auto-update**: In-app updates now invoke the Windows installer with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /CLOSEAPPLICATIONS`, skipping all wizard pages and automatically relaunching `mivio` once the update completes (`CloseApplications=yes`, `RestartApplications=no`, and `skipifnotsilent` `[Run]` entry in `tools/mivio.iss` and `tools/mivio-debug.iss`).

## [1.2.10] - 2026-12-25

### Added
- **Playback speed control**: Added 8 exact rational playback speed presets (`0.1x`, `0.25x`, `0.5x`, `0.75x`, `1x`, `1.5x`, `2x`, `4x`) with mid-playback re-anchoring, a transport-bar speed selector popup (right-click to reset to `1x`), and keyboard shortcuts (`[` slower, `]` faster, `\` reset).

## [1.2.9] - 2026-12-25

### Changed
- **Neutral Studio Chrome color system**: Primary interactive CTAs now use high-contrast silver (`#E5E7EB` + `#0E1114` ink, 15.3:1 AAA), reserving emerald (`#34D399`) strictly for confirmed tracking data, fit curves, `OK` status pills, and `T0` diamond markers. Removed emerald hover outline flash and introduced a 4-tier neutral surface elevation (`#0F1115` / `#181A20` / `#20232B` / `#2A2E38`) with WCAG AA `TEXT_MUTED` (`#7E8594`).
- **Fixed bundled fonts & optical centering**: Embedded static OFL-1.1 `BIZ UDPGothic` (Regular/Bold) and `JetBrains Mono` (Regular/Bold) via `include_bytes!` and built `ui/components.rs` for optical baseline centering, pixel-snapped pills/tabs, studio cards, and vector transport icons.
- **Layout B workspace & 2D tracking discoverability**: Slimmed the top bar with a centered `Playback` / `2D Track` (`再生` / `2D 追尾`) mode switcher, split the right panel into `2D Tracking` and `Video Info` tabs, added a guided 3-step tracking flow with a prominent `Auto-Snap Tracking (ROI ±40px)` ON/OFF card and Hero KPI readouts (`v0`, `γ0`, `α0`), plus viewport `±40px` ROI search circle, crosshair cursor, and colorblind-safe overlay geometry.

## [1.2.8] - 2026-12-25

### Fixed

- **Windows CJK Font Baseline & Weight Alignment**: Preferred `YuGothR.ttc` before `YuGothM.ttc` and calibrated per-font `egui::FontTweak` (`scale` and `y_offset_factor`) so mixed Japanese + Latin strings share one crisp baseline.
- **Top Bar, HUD, Timeline & Modal Alignment**: Unified top-bar height (`40px`) and control heights (`24px` buttons, `20px` pills), stabilized `EN`/`日本語` and zoom button widths, applied `Rubik-Bold` brand font to the titlebar wordmark, pixel-snapped and clipped the viewport HUD card with uniform row height, added backing pills to calibration/snap overlays, aligned timeline transport controls and zero-padded the frame counter, and centered modal headers and error card buttons.
- **Inspector & 2D Tracking Panel Grid Layout**: Replaced ragged inline readouts with aligned 2-column `egui::Grid` key-value tables, unified 2-column and 3-column button grids, fixed the dark-on-dark `Confirm Snap` / `候補を確定` button fill, aligned calibration/floor/direction rows, deduplicated sample row status columns, and localized remaining English strings.

### Added

- **Direct Debug `.exe` Downloads on GitHub Releases**: Published both `mivio-windows-x64-debug-setup.exe` (standalone Windows debug installer launching `mivio-debug.exe`) and raw `mivio-debug.exe` directly as GitHub Release assets with SHA-256 checksums.

## [1.2.7] - 2026-12-25

### Fixed

- **Auto-Update HTTPS TLS Backend (`native-tls`)**: Explicitly configured `native_tls::TlsConnector` on `ureq::AgentBuilder` in `crates/app/src/updater.rs`. Previously, `ureq` with `default-features = false, features = ["native-tls"]` fell back to `NoTlsConfig` and failed every HTTPS request silently with `UnknownScheme`.

### Added

- **Debug Mode & Console-Attached `mivio-debug.exe`**: Added a dedicated `mivio-debug.exe` binary (bundled in both `mivio-windows-x64-setup.exe` with a Start Menu shortcut and `mivio-windows-x64.zip`) plus `--debug` and `--check-update` CLI flags. Debug mode streams live update/TLS/boot logs to stdout/stderr and `%LOCALAPPDATA%\mivio\debug.log`, and adds an in-app **Debug** diagnostics modal with HTTP status, latency, exact error reporting, manual **Check Now** trigger, and 1-click log copy.

## [1.2.6] - 2026-12-24

### Fixed

- **Headless UI Language Test**: Fixed `Harness::new(None)` arity in `language_toggle_switches_between_en_and_ja_cleanly` so CI and release workflows build cleanly.

## [1.2.5] - 2026-12-24

### Added

- **EN / Japanese UI Language Switcher**: Added persisted `UiLanguage` (`En` / `Ja`) preference in `PersistedPrefs` and a 1-click `EN` / `日本語` toggle button in the top bar that localizes all menus, buttons, tooltips, modals, Inspector sections, and 2D Tracking controls immediately.

## [1.2.4] - 2026-12-24

### Fixed

- **Top Bar Filename Vertical Alignment & Visual Consistency**: Replaced the vertical `ui.scope` wrapper around the top-bar filename with a centered `left_to_right(Align::Center)` layout so filenames align on the exact centerline with controls and pills. Unified top-bar meta pills (`RADIUS_PILL` + `1px` `BORDER_SUBTLE` stroke, `6px` item spacing) and added a matching `1px` `BORDER_SUBTLE` frame with refined padding to the viewport HUD card.

## [1.2.3] - 2026-12-24

### Fixed

- **Native Windows 11 Rounded Corners**: Applied `DwmSetWindowAttribute` (`DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND` and `DWMWA_BORDER_COLOR`) to the frameless window so it keeps crisp rounded corners and a subtle border on Windows 11.
- **Titlebar & Boot Lockup Alignment**: Fixed the right-edge clipping of window controls in the boot titlebar (`right_to_left` layout with remaining drag width), tightened window control spacing, raised `TOP_BAR_HEIGHT` to `38.0` for clean vertical centering, and aligned the boot `ivio` lettering baseline directly to the bottom of the cat-`m` emblem using glyph `mesh_bounds`.

## [1.2.2] - 2026-12-24

### Fixed

- **Boot Logo `m` Stroke Overlap**: Split the animated cat-`m` splash mark in `crates/app/src/ui/boot.rs` into two separate non-reversing subpaths matching `assets/icon.svg` (removing the 180° center-stem reversal and redundant interior joint circles) and blended fade-in colors over `BG_CANVAS` so the `m` renders cleanly without overlapping miter or alpha seams.

## [1.2.1] - 2026-12-24

### Fixed

- **Block Uninstall While Running & Clean App Data**: Added a Win32 named mutex (`mivio_app_mutex`) in `crates/app` paired with `AppMutex=mivio_app_mutex` and `CloseApplications=no` in `tools/mivio.iss` so uninstalling or overwriting is blocked while `mivio.exe` is running (while releasing the mutex cleanly right before launching an in-app update installer). Added `[UninstallDelete]` for `{userappdata}\mivio` and `{localappdata}\mivio`, and automatic startup cleanup of stale `%TEMP%\mivio-update-*-setup.exe` installers.

### Changed

- **Automatic Frame Cache Management**: Replaced the fixed 512 MiB frame cache budget with automatic system RAM detection (10% of physical RAM, clamped to 256–1024 MiB in 64 MiB steps) and switched decoded-frame insertion to playhead-aware eviction (`FrameCache::insert_near`) so frames farthest from the current playhead are evicted first.

## [1.2.0] - 2026-12-24

### Added

- **Windows Icon Resource Embedding**: Generated multi-size `assets/mivio.ico` (16–256px) from `assets/icon.svg`, embedded it into `mivio.exe` via `crates/app/build.rs` (`winresource`), and configured `SetupIconFile` in `tools/mivio.iss`.
- **Seamless Dark Custom Titlebar**: Enabled frameless window mode (`.with_decorations(false)`) with a custom dark titlebar (`titlebar.rs`) supporting drag-to-move, double-click maximize, 8-direction resize handles, fullscreen auto-hide, and native-style Minimize/Maximize/Close controls.
- **2.0s Playful Boot Animation**: Embedded OFL-1.1 `Rubik-Bold` (`assets/fonts/Rubik-Bold.ttf`, `licenses/OFL-Rubik.txt`) and upgraded `boot.rs` (`MIN_SPLASH_MS = 2000`) to animate the cat-`m` emblem followed by bouncy `ivio` lettering and subtle mini-sparks while preserving 0% idle CPU after transition.
- **GitHub Releases Auto-Update Checker & Verified Installer Launch**: Added zero-dependency SemVer / `SHA256SUMS.txt` / trusted-URL validation in `crates/core/src/update.rs`, non-blocking background release polling in `crates/app/src/updater.rs`, a titlebar `Update vX.Y.Z` notification pill, and a confirmation modal that downloads, verifies SHA-256 against `SHA256SUMS.txt`, and launches the Windows installer.

## [1.1.0] - 2026-12-23

### Added

- **60fps 2D Semi-Automatic Tracking, Kinematics & Sidecar JSON (`ADR 0005`)**:
  - Pure-integer (`i128`) `±1 ms` CFR quality evaluator (`cfr_quality.rs`) for both full-stream and tracked-window intervals without altering the existing `FrameIndexTable` or 11-column TSV/CSV export.
  - 2-point physical scale calibration with non-square SAR correction and optional 1-point horizontal or 2-point tilted floor reference line (`tracking.rs`).
  - 4–6 consecutive frame OLS kinematics solver (`kinematics.rs`) combining linear-X and free-quadratic-Y regression (`v0_mps`, `gamma0_deg`, `theta0_deg`, `alpha0_deg`, `h0_m`, `ay_mps2`, `fit_residual_px`) with flight-direction auto-detection and manual override.
  - Zero-dependency lightweight ROI snap assist (`snap.rs`) using frame-difference and border-ring background subtraction, rendered as an unconfirmed dashed candidate requiring explicit `Enter` / button confirmation.
  - Zero-dependency `snake_case` sidecar JSON serializer (`sidecar_json.rs`) with ISO8601 UTC `exported_at`, `pts_ticks`, and async worker export (`WorkerAction::SaveTrackingJson`).
  - Interactive viewport overlays (`viewport.rs`), Inspector **2D Tracking (60fps)** panel (`tracking_panel.rs`), and 6 overlay color tokens in `theme.rs` and `DESIGN.md`.
- **Windows Installer & Unified Packaging**:
  - Added Inno Setup 6 Windows installer (`tools/mivio.iss` -> `mivio-windows-x64-setup.exe`) to CI and GitHub Release workflows alongside the portable ZIP (`tools/package_windows.ps1`), release tag vs. `Cargo.toml` version verification, and Wayland support on Linux.

### Changed

- Added seek-free sequential forward decoding, `Arc`-shared `FrameIndexTable`, cached timeline buckets/spans, measured HUD galleys, and off-UI-thread font/PNG I/O.
- Split `crates/core/src/state/mod.rs` into cohesive submodules (`mod`, `boot`, `events`, `playback`, `tests`).

## [1.0.2] - 2026-12-16

### Fixed

- **CI, Packaging & Dependencies**:
  - Bundled `swresample-*.dll` alongside FFmpeg shared libraries in Windows CI/release packages, pinned SHA-256 checksum verification for the FFmpeg LGPL archive, and added clean-`PATH` `mivio.exe --check-ffmpeg` DLL smoke verification.
  - Added `--version` (`-V`) and `--check-ffmpeg` CLI flags and `std::sync::Once` FFmpeg initialization.
  - Scoped Linux-only `eframe` `x11` and `rfd` `xdg-portal`/`tokio` features to `[target.'cfg(target_os = "linux")'.dependencies]`.
- **Core & Decoder Robustness**:
  - Upgraded `FrameCache` to an `O(1)` doubly-linked LRU with zero extra dependencies.
  - Bounded intermediate decode buffers (`DecodeCollector`) to the memory budget, added graduated keyframe seek backoff before frame-0 fallback, added near-PTS matching tolerance, guarded against extreme frame dimensions, and added a zero-copy RGBA fast path when stride matches row width.
- **Playback & Timeline**:
  - Replaced tick-interval playback with `i128` anchor-synced PTS timing and adaptive 2–16 ms repaint scheduling for smooth 60fps playback without half-speed drift while preserving 0% idle CPU.
  - Replaced strided timeline marker sampling with lossless bucket aggregation (`<= 600` buckets) and rendered cached frame ranges on the timeline track.
- **UI & Usability**:
  - Preserved Display Aspect Ratio (DAR) in `Scale` zoom mode, smoothed `Fit` -> wheel zoom transitions, and clamped pan offsets to keep the video reachable.
  - Added system CJK fallback fonts (Windows Yu Gothic/Meiryo/MS Gothic and Linux Noto) and an embedded window icon.
  - Enforced `IMEAllowed(false)` consistently, auto-expired status notices after 4 seconds (with compact `< 800px` overlay), pruned missing files from Recent Files, and added formatted `Rate`, `Drops` count, and `TSV Header` / `CSV Header` copy buttons to the Inspector.

### Changed

- Split `crates/app/src/ui.rs` into cohesive submodules (`mod`, `input`, `boot`, `viewport`, `timeline`, `inspector`).

## [1.0.1] - 2026-12-15

### Changed

- Refreshed visual design to the Modern Rounded UI (`#111216` canvas, `#1A1C22` surfaces, `#34D399` Soft Mint accent) and updated `assets/logo.svg` / `assets/icon.svg`.
- Hardened Linux CI FFmpeg `apt-get` installation with `--no-install-recommends` and retries.

## [1.0.0] - 2026-12-15

### Added

- **Pure Measurement Core (`mivio-core`)**:
  - `i128` rational time arithmetic with half-away-from-zero rounding and adaptive ms/µs precision based on stream `time_base`.
  - PTS-ascending 0-based `FrameIndexTable` with B-frame reordering support, CFR/VFR classification (including MKV `1/1000` 33/33/34ms tolerance), and `DROP` / `DUP` anomaly flags.
  - Strict byte-budgeted (`<= 512 MiB`) single LRU `FrameCache` with separate `current_frame` ownership and opaque RGBA enforcement.
  - 11-column TSV/CSV measurement exporter and minimal HUD readout formatter with `T0` (`Δf`, `Δt`) and `dt` calculations.
  - Generation-isolated async `AppState` machine with `Booting -> Transitioning -> Idle/LoadingVideo/Ready/Error` lifecycle, key-hold backpressure, and 0% idle repaint contract.
- **FFmpeg Decoder Adapter (`mivio-decoder-ffmpeg`)**:
  - Thin C shim compiled via `cc` with RAII resource management, atomic cancel callback, `SwsContext` reuse, BT.709/BT.601 color-space conversion, DisplayMatrix rotation (`0/90/180/270°`, FFmpeg 5/6/7/8 compatible), `ATTACHED_PIC` cover-art skipping, odd-width stride safety, and 3-tier seek fallback.
  - Synthetic color-code oracle test suite covering CFR/VFR/DROP, Long-GOP backward stepping, non-zero PTS MPEG-TS, quadrant-verified rotation, SAR, UTF-8 paths, negative/corrupt inputs, cancellation, and 30x open/seek/close leak loop.
- **Optical-Dark GUI (`mivio`)**:
  - `egui` / `eframe` shell adhering to `DESIGN.md` (`#0D0E10` canvas, `#16181C` panels, `#D4F238` Optic Volt accent, 0px panel rounding, compact `< 800px` transport bar).
  - Background-loaded viewfinder boot sequence transitioning smoothly into Idle or CLI-opened video with 0% idle CPU.
  - Custom `Painter` precision timeline with keyframe ticks, anomaly markers, `T0` tick, and exact frame scrubbing.
  - Minimal HUD (`H`), collapsible 320px Inspector (`D` / `I` / `Tab`, overlay below 960px), Jump-to-frame modal (`G` / `Ctrl+G`), lossless opaque RGBA PNG export (`Ctrl+S`), and opaque RGBA / TSV / CSV clipboard copy (`Ctrl+Shift+C` / `Ctrl+C` / `Ctrl+Alt+C`).
  - Headless `egui` UI integration test suite.
- **Guardrails, CI & Documentation**:
  - Lexer-aware zero-comment checker covering Rust, Python, and C/header files (`tools/check_no_comments.py`), architectural guardrail checker (`tools/check_guardrails.py`), and unified verification runner (`tools/verify.py`) wired to `.git/hooks/pre-commit` and GitHub Actions CI (including Windows LGPL FFmpeg portable ZIP build & smoke check).
  - `DESIGN.md`, `AGENTS.md`, `README.md`, `THIRD_PARTY_NOTICES`, `assets/logo.svg`, architecture/testing/roadmap docs, and ADRs `0001`–`0004`.
