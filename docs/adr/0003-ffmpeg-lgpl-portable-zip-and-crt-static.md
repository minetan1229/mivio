# ADR-0003: Portable Windows ZIP with `+crt-static` and LGPL FFmpeg DLLs

- **Status**: Accepted
- **Date**: 2026-12-15

## Context

`mivio` must run on Windows PCs without requiring users to install Python, .NET, or the Visual C++ Redistributable, while remaining lightweight and legally compliant with FFmpeg's licensing terms.

## Decision

1. Compile `mivio.exe` with Rust `-C target-feature=+crt-static` to eliminate VC++ Redistributable dependency.
2. Dynamically link UCRT-only LGPL v2.1+ FFmpeg DLLs (`avformat`, `avcodec`, `avutil`, `swscale`) and bundle them alongside `mivio.exe` in a portable ZIP archive with `THIRD_PARTY_NOTICES`.

## Consequences

- Users extract the ZIP and run `mivio.exe` immediately with zero installers or system runtimes.
- `mivio` source code remains MIT-licensed without triggering GPL copyleft obligations.
- Distribution is a multi-file portable folder/ZIP rather than a single `.exe` (a GPL static single-`.exe` build profile remains possible later if desired).
