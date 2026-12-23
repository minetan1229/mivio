<p align="center">
  <img src="assets/logo.svg" alt="mivio" width="240" />
</p>

<p align="center">
  <strong>Deterministic frame-by-frame video measurement player &amp; 60fps 2D kinematics tracker for Windows</strong>
</p>

<p align="center">
  <a href="https://github.com/minetan1229/mivio/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/minetan1229/mivio/ci.yml?label=CI&style=flat" alt="CI" /></a>
  <a href="https://github.com/minetan1229/mivio/releases"><img src="https://img.shields.io/github/v/release/minetan1229/mivio?style=flat&color=34D399" alt="Release" /></a>
  <img src="https://img.shields.io/badge/platform-Windows-1A1C22?style=flat" alt="Platform: Windows" />
  <img src="https://img.shields.io/badge/built%20with-Rust-1A1C22?style=flat&logo=rust" alt="Built with Rust" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-1A1C22?style=flat" alt="License" /></a>
</p>

`mivio` is a lightweight, zero-runtime-dependency Windows desktop application for inspecting and measuring video frames with exact PTS-ordered indexing, integer rational time math, and semi-automatic 2D kinematics tracking.

## Features

- **Exact Frame Stepping**: PTS-ascending 0-based indexing across CFR, VFR, B-frame, Long-GOP, and rotated smartphone videos with `O(1)` backward stepping inside a 512 MiB byte-budgeted LRU cache.
- **Precision Time Measurement**: `i128` rational timestamp math (no floating-point drift), adaptive ms/µs precision, custom reference marker `T0` (`Δf` / `Δt`), per-frame interval `dt`, and automatic `CFR` / `VFR` / `DROP` / `DUP` detection.
- **60fps 2D Semi-Auto Tracking & Kinematics**: `±1 ms` pure-integer CFR quality check, 2-point physical scale calibration (with non-square SAR correction), optional 1-point or 2-point tilted floor reference, lightweight ROI snap assist (always human-confirmed), 4–6 frame linear-X + free-quadratic-Y OLS kinematics (`v0_mps`, `gamma0_deg`, `theta0_deg`, `alpha0_deg`, `h0_m`, `ay_mps2`, `fit_residual_px`), and zero-dependency `snake_case` sidecar JSON export.
- **Modern Rounded UI**: Soft dark workspace (`#111216`) with `Soft Mint (#34D399)` accents, floating rounded controls, pill-rounded timeline scrubber, physical 1:1 pixel zoom, cursor-centered zoom/pan, viewport tracking overlays, and background-loaded startup that settles to 0% idle CPU.
- **One-Key Evidence Export**: Lossless PNG frame save, opaque RGBA clipboard copy, fixed 11-column TSV/CSV measurement row copy, and async sidecar tracking JSON export.
- **Windows Installer & Portable Distribution**: Statically linked CRT (`+crt-static`) with bundled UCRT-only LGPL v3.0 FFmpeg DLLs—available as both an Inno Setup installer (`mivio-windows-x64-setup.exe`) and a portable ZIP (`mivio-windows-x64.zip`) with no VC++ Redistributable required.

## Quick Start

1. Download either `mivio-windows-x64-setup.exe` (installer) or `mivio-windows-x64.zip` (portable) from [Releases](https://github.com/minetan1229/mivio/releases).
2. Run the installer, or extract all ZIP files into a folder (keeping the bundled FFmpeg `.dll` files next to `mivio.exe`).
3. Launch `mivio`, drag and drop a video, or start directly from the command line:

```powershell
mivio.exe path\to\capture.mp4
mivio.exe --version
mivio.exe --check-ffmpeg
```

> **Verification & Windows SmartScreen**: Release packages include `SHA256SUMS.txt` so you can verify downloads with `Get-FileHash mivio-windows-x64-setup.exe -Algorithm SHA256` (or `mivio-windows-x64.zip`). Because the binaries are unsigned, Windows SmartScreen may show a warning on first launch—verify the checksum, then choose **More info -> Run anyway**.

## 2D Tracking & Kinematics Workflow

Open the Inspector (`D` / `I` / `Tab`) to access the **2D Tracking (60fps)** panel:

1. **CFR Check**: Inspect the `CFR ±1ms` status badge for both the full stream and tracked span.
2. **Calibrate**: Select `Calibrate`, enter the known physical length (m), and click 2 reference points on the frame.
3. **Floor (Optional)**: Select `Floor` and click 1 point (horizontal line) or 2 points (tilted reference line) to compute initial height `h0_m`.
4. **Track Center & Nose/Tail**: Select `Center` and click the object across 4–6 consecutive frames; when stepping to the next frame, press `Enter` (or click `Confirm Snap`) to accept the suggested ROI snap candidate or click to adjust manually. Optionally switch to `Nose/Tail` to mark pitch attitude (`theta0_deg`, `alpha0_deg`).
5. **Export Sidecar JSON**: Click `Export Tracking JSON` to write a `snake_case` JSON sidecar off the UI thread with calibration, per-frame coordinates (`pts_ticks`), CFR anomaly metadata, and OLS kinematics.

For coordinate conventions, SAR handling, and OLS math details, see [ADR 0005 (`docs/adr/0005-2d-tracking-and-kinematics.md`)](docs/adr/0005-2d-tracking-and-kinematics.md).

## Keybindings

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
| Save PNG | `Ctrl+S` | — |
| Copy TSV / CSV / Image | `Ctrl+C` / `Ctrl+Alt+C` / `Ctrl+Shift+C` | — |
| Toggle HUD / Detail Panel | `H` / `D` (`I` / `Tab`) | — |
| Open File / Cancel / Exit Mode | `Ctrl+O` (D&D) / `Esc` | — |

## Documentation

- [Design System (`DESIGN.md`)](DESIGN.md)
- [Architecture & Specification (`docs/architecture.md`)](docs/architecture.md)
- [2D Tracking & Kinematics ADR (`docs/adr/0005-2d-tracking-and-kinematics.md`)](docs/adr/0005-2d-tracking-and-kinematics.md)
- [Testing & CI Strategy (`docs/testing-and-ci.md`)](docs/testing-and-ci.md)
- [Roadmap & Non-Goals (`docs/roadmap.md`)](docs/roadmap.md)
- [Architecture Decision Records (`docs/adr/`)](docs/adr/)

## Build from Source

Requires Rust (stable), a C compiler, `pkg-config` (or `FFMPEG_DIR` on Windows), and FFmpeg LGPL development libraries (`libavformat`, `libavcodec`, `libavutil`, `libswscale`), plus `ffmpeg` on `PATH` for the synthetic oracle test suite.

```bash
python3 tools/verify.py
cargo build --release -p mivio
```

## License

`mivio` source code is licensed under the [MIT License](LICENSE).

Prebuilt Windows packages use code of [FFmpeg](https://ffmpeg.org/) licensed under the [LGPLv3](licenses/COPYING.LGPLv3) (with [GPLv3](licenses/COPYING.GPLv3)), and its corresponding source code for the pinned release (`945159fc5b`) can be downloaded [here](https://github.com/FFmpeg/FFmpeg/archive/945159fc5b.tar.gz). Full third-party notices for FFmpeg, embedded fonts, and all linked Rust crates are documented in [`THIRD_PARTY_NOTICES`](THIRD_PARTY_NOTICES) and bundled inside the `licenses/` directory of both the Windows installer and portable ZIP archive.
