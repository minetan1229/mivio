# ADR-0003: Portable Windows ZIP with `+crt-static` and LGPL FFmpeg DLLs

- **Status**: Accepted
- **Date**: 2026-12-15

## Context

`mivio` must run on Windows PCs without requiring users to install Python, .NET, or the Visual C++ Redistributable, while remaining lightweight and legally compliant with FFmpeg's licensing terms and all statically linked third-party crates and fonts.

## Decision

1. Compile `mivio.exe` with Rust `-C target-feature=+crt-static` to eliminate VC++ Redistributable dependency.
2. Dynamically link pinned UCRT-only LGPL v3.0 FFmpeg DLLs (`avformat`, `avcodec`, `avutil`, `swscale`) from `FFmpeg-Builds` (`BtbN`, built with `--enable-version3`) and bundle them alongside `mivio.exe` in a portable ZIP archive with `LICENSE`, `THIRD_PARTY_NOTICES`, and `licenses/` (containing `COPYING.LGPLv3`, `COPYING.GPLv3`, `FFMPEG_BTBN_LICENSE.txt`, `FFMPEG_BUILD_INFO.txt`, embedded font licenses, and `cargo-about`-generated `THIRD_PARTY_RUST_LICENSES.txt`).
3. Pin the FFmpeg build tag and commit hash so the exact Corresponding Source archive can always be retrieved and attached alongside GitHub Releases.

## Consequences

- Users extract the ZIP and run `mivio.exe` immediately with zero installers or system runtimes.
- `mivio` source code remains MIT-licensed without triggering GPL copyleft obligations, while meeting LGPL v3.0, MIT, Apache-2.0, UFL, and OFL redistribution notice requirements.
- Distribution is a multi-file portable folder/ZIP rather than a single `.exe` (a GPL static single-`.exe` build profile remains possible later if desired).
