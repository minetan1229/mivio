<p align="center">
  <img src="assets/logo.svg" alt="mivio" width="240" />
</p>

<p align="center">
  <strong>Deterministic frame-by-frame video measurement player for Windows</strong>
</p>

<p align="center">
  <a href="https://github.com/minetan1229/mivio/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/minetan1229/mivio/ci.yml?label=CI&style=flat" alt="CI" /></a>
  <a href="https://github.com/minetan1229/mivio/releases"><img src="https://img.shields.io/github/v/release/minetan1229/mivio?style=flat&color=34D399" alt="Release" /></a>
  <img src="https://img.shields.io/badge/platform-Windows-1A1C22?style=flat" alt="Platform: Windows" />
  <img src="https://img.shields.io/badge/built%20with-Rust-1A1C22?style=flat&logo=rust" alt="Built with Rust" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-1A1C22?style=flat" alt="License" /></a>
</p>

`mivio` is a lightweight, zero-runtime-dependency Windows desktop application for inspecting and measuring video frames with exact PTS-ordered indexing and integer rational time math.

## Features

- **Exact Frame Stepping**: PTS-ascending 0-based indexing across CFR, VFR, B-frame, Long-GOP, and rotated smartphone videos with `O(1)` backward stepping inside a 512 MiB byte-budgeted LRU cache.
- **Precision Time Measurement**: `i128` rational timestamp math (no floating-point drift), adaptive ms/µs precision, custom reference marker `T0` (`Δf` / `Δt`), per-frame interval `dt`, and automatic `CFR` / `VFR` / `DROP` / `DUP` detection.
- **Modern Rounded UI**: Soft dark workspace (`#111216`) with `Soft Mint (#34D399)` accents, floating rounded controls, pill-rounded timeline scrubber, physical 1:1 pixel zoom, cursor-centered zoom/pan, and background-loaded startup that settles to 0% idle CPU.
- **One-Key Evidence Export**: Lossless PNG frame save, opaque RGBA clipboard copy, and 11-column TSV/CSV measurement row copy.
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

## Keybindings

| Action | Primary | Secondary / Mouse |
| :--- | :--- | :--- |
| Step ±1 frame | `Right` / `Left` | `.` / `,` |
| Step ±10 frames | `Shift+Right` / `Shift+Left` | — |
| First / Last frame | `Home` / `End` | — |
| Jump to frame | `Ctrl+G` | `G` |
| Play / Pause | `Space` | — |
| Set / Clear / Jump `T0` | `T` / `Shift+T` / `Ctrl+T` (`J`) | — |
| Zoom In / Out | `+` (`=`) / `-` | Mouse wheel (cursor-centered) |
| Pan | — | Left / Middle drag |
| Fit / 100% Physical | `F` (`0` / `Ctrl+0`) / `1` (`Ctrl+1`) | — |
| Save PNG | `Ctrl+S` | — |
| Copy TSV / CSV / Image | `Ctrl+C` / `Ctrl+Alt+C` / `Ctrl+Shift+C` | — |
| Toggle HUD / Detail Panel | `H` / `D` (`I` / `Tab`) | — |
| Open File / Cancel | `Ctrl+O` (D&D) / `Esc` | — |

## Documentation

- [Design System (`DESIGN.md`)](DESIGN.md)
- [Architecture & Specification (`docs/architecture.md`)](docs/architecture.md)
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
