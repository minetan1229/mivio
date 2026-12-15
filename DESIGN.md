# DESIGN.md — mivio Design System

- **App**: `mivio` (Windows / Rust + `egui` / `eframe` + FFmpeg)
- **Philosophy**: Precision Optical Instrument / KISS / YAGNI
- **Primary Priority**: Unobstructed, color-accurate video frame inspection and deterministic time measurement.

## 1. Visual Theme & Atmosphere

- **Concept**: Quiet, clinical precision of an optical measurement instrument. The decoded video frame is always the hero; UI chrome recedes into achromatic dark neutrals.
- **Surface Language**: Completely flat surfaces separated by luminance steps and `1 px` hairline borders. No decorative gradients, glass blur, or ambient glow.
- **Accent Discipline**: `Optic Volt (#D4F238)` is restricted strictly to high-signal indicators: playhead position, reference marker `T0`, active toggle borders, focused control outlines, and at most one primary CTA. Total colored area must remain **under 5%** of the viewport.
- **Color-Safe Buffer Zone**: Maintain at least an `8 px` achromatic margin (`#0D0E10`) around the video frame with zero accent-colored elements inside that margin to prevent simultaneous contrast color shifts.

## 2. Color Palette & Roles (`egui::Visuals` 1-to-1 Mapping)

| Role | Token | Hex | `egui::Visuals` Target | Usage |
| :--- | :--- | :--- | :--- | :--- |
| Video Canvas | `bg_canvas` | `#0D0E10` | `extreme_bg_color` | Video viewport, letterbox bars, boot background |
| Panel Surface | `bg_panel` | `#16181C` | `panel_fill`, `window_fill` | Top info bar, bottom dock, collapsible detail panel |
| Control Surface | `bg_control` | `#1F2228` | `widgets.inactive.bg_fill`, `faint_bg_color` | Default buttons, timeline track, inputs |
| Hover Surface | `bg_hover` | `#282C34` | `widgets.hovered.bg_fill` | Hovered buttons and list items |
| Active Surface | `bg_active` | `#323741` | `widgets.active.bg_fill` | Pressed buttons, cached/indexed timeline fill |
| Subtle Border | `border_subtle` | `#2A2E37` | `widgets.noninteractive.bg_stroke`, `window_stroke` | `1 px` panel dividers, input borders |
| Focus Border | `border_focus` | `#464C59` | `widgets.hovered.bg_stroke` | Hovered control outline |
| Primary Text | `text_primary` | `#E8EAEE` | `override_text_color` | Timecodes, frame indices, file name, primary labels |
| Secondary Text | `text_secondary` | `#949BA8` | `RichText::color` | FPS, resolution, codec, shortcut hints |
| Muted Text | `text_muted` | `#5C6370` | Disabled widget text | Disabled actions, empty-state secondary copy |
| Primary Accent | `accent_primary` | `#D4F238` | Playhead, `T0` marker, active focus stroke | Current frame indicator, primary CTA |
| Text on Accent | `text_on_accent` | `#0D0E10` | Primary button foreground | High-contrast label on `#D4F238` (~14:1 AAA) |
| Accent Tint | `accent_tint` | `#D4F23826` | `selection.bg_fill` (15% alpha) | Active toggle fill, selection tint |
| Warning | `status_warn` | `#F59E0B` | `warn_fg_color` | `[VFR]` / `[DROP]` / `[DUP]` anomaly badges |
| Error | `status_err` | `#EF4444` | `error_fg_color` | Decode errors, missing stream, clipboard failure |

## 3. Typography Rules (`egui::TextStyle` Mapping)

- **Proportional Font (UI Chrome)**: Windows system sans-serif (`Segoe UI` with `Yu Gothic UI` / `Meiryo` Japanese fallback).
- **Monospace Font (All Numeric & Measurement Data)**: `Cascadia Mono` / `JetBrains Mono` / `Consolas` fallback. Mandatory for all frame indices, timecodes, PTS, `Δt`, `dt`, zoom %, and cache counters to eliminate horizontal jitter during frame stepping.

| `egui::TextStyle` | Size (`px`) | Family | Usage |
| :--- | :--- | :--- | :--- |
| `Heading` | `18.0` | Proportional | Boot wordmark / dialog headers |
| `Body` | `13.0` | Proportional | Labels, menus, tooltips, error text |
| `Button` | `12.5` | Proportional | Transport and toolbar buttons |
| `Monospace` | `13.0` | Monospace | HUD numbers (`#000124 / 001799`), timecode, `Δt`, `dt` |
| `Small` | `11.0` | Proportional / Mono | Top bar metadata, status line, keybinding hints |

## 4. Component Stylings (`egui::style::Widgets` & Custom `Painter`)

- **Corner Radii**: Panels/windows `4.0 px`, buttons/inputs `3.0 px`, menus/tooltips `4.0 px`, playhead/timeline/progress bar `0.0 px` (strictly square for 1px visual accuracy).
- **Strokes**: Uniform `1.0 px`. Focused or active toggle controls use `1.0 px #D4F238`.
- **Button Variants**:
  - **Ghost** (toolbar/transport default): Transparent background, `#282C34` on hover.
  - **Toggle Active** (HUD, Detail Panel, active mode): `#D4F23826` fill + `1.0 px #D4F238` border + `#D4F238` icon/text.
  - **Primary CTA** (empty state Open File): `#D4F238` fill + `#0D0E10` text (maximum 1 on screen).
- **Precision Frame Timeline** (custom `egui::Painter`):
  - Total height `36 px`, track height `6 px`, interactive hit height `24 px`.
  - Track `#1F2228`, cached-range indicators `#323741`, `T0` tick `#D4F23880`, current playhead `2 px` vertical bar `#D4F238` with `6x6 px` square cap.
- **Minimal Measurement HUD** (top-left overlay, **default ON**, toggled by `H`):
  - Semi-transparent dark backing `#0D0E10BF` (75% alpha) with `1 px #2A2E37` border, `8 px` padding, `Monospace 13 px`.

## 5. Layout Principles (`egui::Spacing` Mapping)

- **Grid**: `4 px` base unit (`4 px` tight, `8 px` standard, `12 px` section break).
- **Fixed 4-Region Frame** (video viewport >= 85% of area):
  1. **Top Info Bar (`28 px`)**: File name, resolution, codec, pixel format, SAR (if != 1:1), CFR/VFR badge.
  2. **Center Video Viewport (remaining area)**: `#0D0E10` background, aspect-ratio/DAR-corrected centered video with >= `8 px` achromatic margin.
  3. **Bottom Control Dock (`72 px`)**: Precision Timeline (`36 px`) + Transport & Measurement Bar (`36 px`).
  4. **Right Collapsible Detail Panel (`320 px`, default closed, toggled by `D` / `Tab`)**: Current frame details, stream stats, cache usage, TSV/CSV header copy buttons.
- **`egui::Spacing` Tokens**: `item_spacing = [8.0, 6.0]`, `window_margin = 8.0`, `button_padding = [8.0, 4.0]`, `interact_size = [32.0, 24.0]`, `slider_width = 120.0`.

## 6. Depth & Elevation

- Permanent chrome (Top Bar, Bottom Dock, Detail Panel) uses `Shadow::NONE`; hierarchy is communicated solely by surface luminance (`#0D0E10` -> `#16181C` -> `#1F2228`) and `1 px #2A2E37` dividers.
- Transient floating layers (context menus, jump-to-frame dialog, tooltips) allow minimal elevation: `offset: [0, 4]`, `blur: 12`, `spread: 0`, `color: #00000066`.

## 7. Startup Sequence (Background-Loaded Async Boot)

The startup sequence is an asynchronous loader backed by real background work—never an artificial blocking sleep.

- **Frame 1**: Immediately paint `#0D0E10` canvas to eliminate Windows white-window flash.
- **Background Thread**: Concurrently runs `ConfigLoad` -> `FfmpegInit` -> (if CLI path provided) `PacketScan` + `DecodeFrame0`.
- **Visual Spec (`egui::Painter` only, zero raster assets)**:
  - Centered `240 px` block: geometric `mivio` viewfinder bracket mark + `mivio` (`24 px #E8EAEE`) + `4x4 px #D4F238` square dot.
  - Below (`16 px` gap): `240 x 2 px` square progress line (`#1F2228` track, `#D4F238` fill; `48 px` sliding bar during indeterminate stages).
  - Below (`10 px` gap): single-line `Monospace 11 px #949BA8` status (`Initializing FFmpeg...`, `Scanning packets...`, `Decoding frame #0...`).
- **Transition Rules**:
  - `Booting` transitions to `Transitioning` (`140 ms` cubic ease-out crossfade) once `ConfigLoad + FfmpegInit` finish AND `min_splash >= 350 ms` (skippable via click/`Esc` after core init).
  - If a CLI video finished loading during `Booting`, crossfade directly into `Ready` (frame `#0` already uploaded). If still scanning, crossfade cleanly into `LoadingVideo` without stalling the splash.
  - Files dropped during `Booting` / `Transitioning` are queued in `pending_drop` and opened immediately after transition.
- **Idle CPU 0% Contract**: Worker threads hold a cloned `egui::Context` and call `ctx.request_repaint()` exactly once after sending each event. Once `Transitioning` finishes into `Ready` (paused) or `Idle`, repaint requests stop completely.

## 8. Do's and Don'ts & Responsive Behavior

- **Do**:
  - Keep all colors, radii, and spacing in a single `theme.rs` module.
  - Use physical pixel 1:1 for `100%` zoom (`pt = video_px / ctx.pixels_per_point()`).
  - Format every changing numeric readout with `Monospace` and fixed padding.
- **Don't**:
  - Never hardcode `Color32::from_rgb(...)` inside UI widgets.
  - Never call `thread::sleep` for UI animation or poll `request_repaint()` when idle.
  - Never add drop shadows, blurs, gradients, or decorative animations to permanent panels.
- **Responsive Breakpoints**:
  - Minimum window size: `640 x 420 px` (DPI scaling delegated to `eframe`).
  - Width `< 800 px`: Compact Top Info Bar (file name + resolution only); collapse secondary transport buttons.
  - Width `< 960 px` with Detail Panel open: Render Detail Panel (`320 px`) as an overlay over the right viewport edge instead of crushing the video canvas.
  - Width `>= 1600 px`: Keep transport controls centered, timecode left-aligned, zoom/view controls right-aligned.

## 9. Agent Prompt Guide

1. Read `theme.rs` first; map every `egui::Visuals` and `egui::Style` field directly from Sections 2–6 of this file.
2. Keep all UI code strictly comment-free (enforced by `tools/check_no_comments.py`).
3. Verify headless UI rendering and key-routing invariants via `egui::Context::run(RawInput, ...)` without requiring a live Windows GPU window.
