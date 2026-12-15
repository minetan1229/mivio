# Changelog

All notable changes to `mivio` are documented in this file.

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
