# Changelog

All notable changes to `mivio` are documented in this file.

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
