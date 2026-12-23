# mivio Roadmap & Scope Boundaries

## v1 (MVP — Measurement Foundation)

- PTS-ascending 0-based frame indexing (`FrameIndexTable`) with missing-PTS fallback, `ATTACHED_PIC` filtering, and `DisplayMatrix` upright rotation.
- Exact `i128` rational timestamp formatting (adaptive ms/µs), reference marker `T0` (`Δf`, `Δt`), per-frame `dt`, and `CFR`/`VFR`/`DROP`/`DUP` detection.
- Single `512 MiB` byte-budgeted LRU cache + separate `current_frame` + GPU texture & `SwsContext` reuse.
- `Soft Mint (#34D399)` Modern Rounded UI (`DESIGN.md`), background-loaded async startup sequence settling to 0% idle CPU, Windows IME/JIS/focus hygiene.
- Lossless PNG save, opaque RGBA clipboard copy (with Windows lock retry), 11-column TSV/CSV copy.
- Full automated verification: comment-ban checker, `rustfmt`, `clippy -D warnings`, headless core/UI tests, synthetic FFmpeg color-code oracle suite, and Windows CI portable ZIP build.

## v1.1 (2D Kinematics Tracking & Windows Installer)

- Pure-integer (`i128`) `±1 ms` CFR quality verification (`cfr_quality.rs`) for full stream and tracked span.
- Semi-automatic 60fps 2D tracking (`tracking.rs`, `snap.rs`): 2-point scale calibration with SAR correction, optional 1-pt/2-pt floor reference, human-confirmed ROI snap assist, and optional nose/tail attitude marking.
- 4–6 frame linear-X + free-quadratic-Y OLS kinematics (`kinematics.rs`) and zero-dependency `snake_case` sidecar JSON export (`sidecar_json.rs`, see `docs/adr/0005-2d-tracking-and-kinematics.md`).
- Inno Setup 6 Windows installer (`mivio-windows-x64-setup.exe`) alongside the portable ZIP distribution.

## v1 Explicit Non-Goals (YAGNI)

- Audio playback, audio waveform display, or multi-track switching (see `docs/adr/0001-defer-audio-in-v1.md`).
- Video editing, trimming, transcoding, or re-encoding.
- Hardware decoding (`D3D11VA`/`NVDEC`) as default path (software decoding is the deterministic golden reference).
- Disk sidecar index caches (`.idx`), project files, playlists, URL streaming, subtitle rendering, light theme, or dockable window layouts.

## v2+ Candidate Extensions

- Audio-master playback via `AudioClock` implementing `ClockSource`.
- A-B loop playback and variable playback speed (`0.25x` / `0.5x`).
- Frame-to-frame difference / flicker comparison and range PNG export.
- Two-point timebase calibration factor to compensate camera crystal clock drift.
- Opt-in hardware decoding backend and optional disk index cache for multi-hour captures.
- Color-neutral lock toggle (temporary achromatic mode for strict color grading).
- HDR10 (PQ) / HLG to SDR tonemapping pipeline for high-bit-depth captures.
