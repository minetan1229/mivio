# Testing, Quality Gates & Verification Strategy

`mivio` is designed for autonomous, test-driven development with zero reliance on manual visual spot-checks for correctness.

## 1. Synthetic Color-Code Oracle Testing (`crates/decoder-ffmpeg`)

To mathematically prove 0-frame drift across codecs, B-frames, Long-GOP seeks, and VFR:
- **Oracle Encoding**: Integration tests dynamically generate minimal (`32x32`–`64x64`) synthetic test videos in `tempdir` via `ffmpeg`, encoding each frame index `n` as a binary luminance block pattern (`Y=235` / `Y=16`, with parity bit) that survives lossy YUV420 compression with 0% misread rate.
- **Required Synthetic Corpus**:
  1. Standard CFR H.264 (`yuv420p`, B-frames enabled, GOP=30)
  2. Long-GOP H.264 (GOP=120+, B-pyramid) for backward-step LRU & seek verification
  3. VFR MP4/MKV (mixed intervals: `10ms` / `33ms` / `100ms` / `16ms`) + `DROP` / `DUP` cases
  4. MKV `1/1000` 30fps (`33/33/34ms`) verifying CFR non-false-positive
  5. Non-zero start PTS (`start_time > 0`) and Edit List (`elst`)
  6. 90° / 180° / 270° rotated smartphone MP4 (`DisplayMatrix`) with asymmetric quadrant orientation verification
  7. Odd-width resolution (`33x25`) and non-square `SAR 2:1`
  8. Container with `AV_DISPOSITION_ATTACHED_PIC` cover art + main video stream
  9. Edge / negative fixtures: 1-frame video, audio-only file, 0-byte file, truncated/corrupt file, mid-scan cancellation, Japanese UTF-8 filename
- **Mandatory Oracle Assertions**:
  - **Forward / Backward Reversibility**: Stepping `0 -> N-1` and `N-1 -> 0` yields identical decoded oracle indices and PTS lists with zero skips or duplicates.
  - **Path Independence (Property-Based)**: Random action sequences (`Seek(k)`, `StepForward`, `StepBackward`, out-of-bounds clamps) must produce bit-identical RGBA pixel hashes for the same frame `k` regardless of navigation path.
  - **PNG Round-Trip**: Saved PNG reloaded from disk matches `current_frame` RGBA pixels bit-for-bit.

## 2. Headless Core & UI Testing (`crates/core` & `crates/app`)

- **Core Determinism**: All 7 state-machine invariants (`Generation Isolation`, `Strict 512 MiB Cap`, `PTS Bounds`, `Playback Exclusivity`, `Bounded Repeat Backpressure`, `Deterministic Formatting`, `Boot & Cancel Liveness`) are verified with mock `FrameDecoder`, `ClockSource`, `ClipboardPort`, and `FileDialogPort`.
- **Headless UI**: `crates/app` input routing, IME/focus rules (`Tab`, `Space`, `Ctrl+C` during text selection, JIS `+`), `Booting -> Transitioning -> Ready` repaint termination, and responsive layout are tested headlessly via `egui::Context::run(RawInput, ...)`.
- **Resource Leak Loop**: Open -> random seek -> close repeated 30 times without unbounded memory or FFmpeg context growth.

## 3. Automated CI & Mechanical Guardrails

| Gate | Command / Mechanism | Failure Policy |
| :--- | :--- | :--- |
| Comment Ban | `python3 tools/check_no_comments.py` | Fail on any comment in `crates/` or `tools/` (`.rs`, `.py`, `.c`, `.h`) |
| Architectural Guardrails | `python3 tools/check_guardrails.py` | Fail on hardcoded `Color32::from_*` outside `theme.rs`, `thread::sleep` in UI, or floats in core time/index/format |
| Format | `cargo fmt --all -- --check` | Zero diff required |
| Strict Lint | `cargo clippy --workspace --all-targets -- -D warnings` | Zero warnings allowed |
| Core & Oracle Tests (Linux) | `cargo test --workspace` | 100% pass with real FFmpeg fixtures |
| Windows Build & Test | `windows-latest` CI with `+crt-static` + LGPL FFmpeg DLLs | Clean build, full tests, portable ZIP & Inno Setup installer smoke checks |

## 4. Definition of Done (Multi-Agent Independent Audit)

Work is complete only when:
1. All automated gates above pass cleanly with zero warnings and zero skipped tests.
2. Three independent specialist subagents (**Architecture/SOLID Auditor**, **Media/Measurement Red-Team**, **QA/CI/Docs Auditor**) inspect the repository with zero trust and report **zero remaining actionable defects**.
