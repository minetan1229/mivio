# DESIGN.md — mivio Design System

- **App**: `mivio` (Windows / Rust + `egui` / `eframe` + FFmpeg)
- **Philosophy**: Effortless Modern Video Player / KISS / YAGNI
- **Primary Priority**: Comfortable, distraction-free video playback with smooth, approachable frame-accurate inspection.

## 1. Visual Theme & Atmosphere

- **Concept**: A calm, approachable modern desktop media player. The video frame remains the focus, framed by soft dark surfaces, generous rounding, and tactile floating controls rather than rigid toolbars.
- **Surface Language**: Softly layered dark surfaces separated by gentle tone steps, generous padding, and subtle shadows on floating elements. Avoid heavy wireframe borders; use faint hairline rims only where needed to separate overlapping layers.
- **Accent Discipline**: `Soft Mint (#34D399)` highlights interactive focus—timeline progress, scrubber knob, primary Play/Pause state, `T0` marker, and primary CTA. Keep accents balanced and easy on the eyes for long viewing sessions.
- **Color-Neutral Video Area**: Keep the canvas immediately surrounding the video (`#111216`) neutral and uncluttered so playback colors remain natural without needing rigid visual framing.

## 2. Color Palette & Roles (`egui::Visuals` 1-to-1 Mapping)

| Role | Token | Hex | `egui::Visuals` Target | Usage |
| :--- | :--- | :--- | :--- | :--- |
| Video Canvas | `bg_canvas` | `#111216` | `extreme_bg_color` | Video viewport, letterbox area, boot background |
| Panel Surface | `bg_panel` | `#1A1C22` | `panel_fill`, `window_fill` | Floating bottom dock, top bar, detail card |
| Control Surface | `bg_control` | `#242730` | `widgets.inactive.bg_fill`, `faint_bg_color` | Buttons, timeline track, inputs |
| Hover Surface | `bg_hover` | `#2E323D` | `widgets.hovered.bg_fill` | Hovered buttons and list items |
| Active Surface | `bg_active` | `#393E4B` | `widgets.active.bg_fill` | Pressed buttons, cached timeline range |
| Subtle Rim | `border_subtle` | `#FFFFFF14` | `window_stroke` | Faint 8% white rim on floating panels/menus |
| Focus Ring | `border_focus` | `#34D39980` | `widgets.hovered.bg_stroke` | Soft focus outline on keyboard navigation |
| Primary Text | `text_primary` | `#F1F3F5` | `override_text_color` | File name, timecodes, primary labels |
| Secondary Text | `text_secondary` | `#9CA3AF` | `RichText::color` | Metadata, resolution, shortcut hints |
| Muted Text | `text_muted` | `#636976` | Disabled widget text | Disabled actions, empty-state helper text |
| Primary Accent | `accent_primary` | `#34D399` | Scrubber, progress fill, `T0` marker, CTA | Primary interactive highlight |
| Text on Accent | `text_on_accent` | `#0E1114` | Primary button foreground | High-contrast label on `#34D399` (>10:1 AAA) |
| Accent Tint | `accent_tint` | `#34D39924` | `selection.bg_fill` (14% alpha) | Soft active toggle fill (borderless) |
| Warning | `status_warn` | `#FBBF24` | `warn_fg_color` | `VFR` / `DROP` / `DUP` soft status pills |
| Error | `status_err` | `#F87171` | `error_fg_color` | Decode errors, missing stream, clipboard failure |
| Overlay Calibration | `overlay_calibration` | `#38BDF8` | Viewport painter | 2-point scale calibration line and handles |
| Overlay Floor | `overlay_floor` | `#A78BFA` | Viewport painter | Optional floor reference line |
| Overlay Track Confirmed | `overlay_track_confirmed` | `#34D399` | Viewport painter | Confirmed tracking points and polyline |
| Overlay Track Candidate | `overlay_track_candidate` | `#FBBF24` | Viewport painter | Unconfirmed ROI snap candidate reticle |
| Overlay Nose/Tail | `overlay_nose_tail` | `#FB7185` | Viewport painter | Pitch attitude nose-to-tail vector |
| Overlay Fit Curve | `overlay_fit_curve` | `#34D399BF` | Viewport painter | OLS fitted launch trajectory curve |

## 3. Typography Rules (`egui::TextStyle` Mapping)

- **Proportional Font (UI Chrome)**: Windows system sans-serif (`Segoe UI` with `Yu Gothic UI` / `Meiryo` Japanese fallback).
- **Monospace Font (Dynamic Numeric Readouts)**: `Cascadia Mono` / `JetBrains Mono` / `Consolas` fallback. Used for changing frame numbers, timecodes, `Δt`, and zoom % so digits stay aligned without horizontal jitter during playback or stepping.

| `egui::TextStyle` | Size (`px`) | Family | Usage |
| :--- | :--- | :--- | :--- |
| `Heading` | `20.0` | Proportional | Boot wordmark / dialog titles |
| `Body` | `13.5` | Proportional | Labels, menus, tooltips, detail panel text |
| `Button` | `13.0` | Proportional | Transport and toolbar buttons |
| `Monospace` | `13.0` | Monospace | Timecodes, frame indices, `Δt`, `dt` |
| `Small` | `11.5` | Proportional / Mono | Secondary metadata, pill badges, shortcut hints |

## 4. Component Stylings (`egui::style::Widgets` & Custom `Painter`)

- **Corner Radii (Rounded & Tactile)**:
  - Floating Bottom Dock: `14.0 px`
  - Detail Panel / Dialogs / Menus: `12.0 px`
  - HUD Pill Overlay: `10.0 px`
  - Buttons / Inputs / Status Badges: `8.0 px` (Primary Play/Pause button: circular `18.0 px`)
  - Timeline Track & Progress Bar: pill-rounded (`3.0–4.0 px`, half of track height)
- **Strokes**: Prefer borderless surfaces (`Stroke::NONE`) for permanent controls and active toggles. Use `1.0 px #FFFFFF14` sparingly on floating layers (dock, menus, dialogs).
- **Button Variants**:
  - **Ghost** (toolbar/transport default): Transparent fill, `#2E323D` rounded hover fill (`8.0 px`).
  - **Toggle Active** (HUD, Detail Panel, active mode): `#34D39924` soft tint fill + `#34D399` icon/text (no harsh border).
  - **Primary CTA** (empty state Open File / Play accent): `#34D399` fill + `#0E1114` text, `8.0 px` radius (or pill `18.0 px`).
- **Modern Rounded Timeline** (custom `egui::Painter`):
  - Total height `36 px`, track height `6 px` (grows softly to `8 px` on hover), interactive hit height `28 px`.
  - Pill-rounded track `#242730`, cached-range fill `#393E4B`, elapsed progress fill `#34D399`.
  - Scrubber handle: `12 px` circular knob (`#F1F3F5` with `2 px #34D399` ring, expanding to `14 px` on hover/drag), with a subtle `1 px` guide tick during frame stepping.
  - `T0` reference marker: compact `6 px` rounded pill/dot (`#34D399B3`) anchored along the track.
- **Compact Pill HUD** (top-left overlay, toggled by `H`):
  - Borderless floating capsule `#14161ACC` (80% alpha), `10.0 px` corner radius, padding `[10, 6]`, subtle shadow (`blur: 10, color: #00000040`), `Monospace 13 px` for numbers.

## 5. Layout Principles (`egui::Spacing` Mapping)

- **Grid**: `4 px` base unit with breathing room (`8 px` tight, `12 px` standard, `16 px` section gap).
- **4-Region Modern Player Frame** (video viewport remains dominant):
  1. **Top Info Bar (`34 px`)**: Clean, low-noise header with file name on the left and compact rounded metadata pills (resolution, FPS, CFR/VFR) on the right. No hard bottom border.
  2. **Center Video Viewport (remaining area)**: `#111216` background, aspect-ratio/DAR-corrected centered video.
  3. **Floating Bottom Control Dock (`76 px` + `10 px` outer margin)**: Rounded floating card (`14.0 px` radius) housing the Rounded Timeline (`36 px`) and spacious Transport Bar (`40 px`) with a prominent circular Play/Pause button.
  4. **Right Collapsible Detail Card (`320 px`, default closed, toggled by `D` / `Tab`)**: Rounded card (`12.0 px` radius, `8 px` margin) with grouped sections for frame info, stream details, cache usage, and copy actions.
- **`egui::Spacing` Tokens**: `item_spacing = [10.0, 8.0]`, `window_margin = 10.0`, `button_padding = [12.0, 6.0]`, `interact_size = [36.0, 30.0]`, `slider_width = 132.0`.

## 6. Depth & Elevation

- **Flat Base**: Video viewport and top bar stay flat (`Shadow::NONE`).
- **Floating Chrome** (Bottom Control Dock, Detail Card): Soft ambient shadow (`offset: [0, 6]`, `blur: 20`, `spread: 0`, `color: #00000055`) + faint `1 px #FFFFFF14` rim to lift controls cleanly above the canvas.
- **Transient Layers** (context menus, jump-to-frame dialog, tooltips): Elevated soft shadow (`offset: [0, 8]`, `blur: 24`, `spread: 0`, `color: #00000066`).

## 7. Startup Sequence (Background-Loaded Async Boot)

The startup sequence remains an asynchronous loader backed by real background work—never an artificial blocking sleep.

- **Frame 1**: Immediately paint `#111216` canvas to eliminate Windows white-window flash.
- **Background Thread**: Concurrently runs `ConfigLoad` -> `FfmpegInit` -> (if CLI path provided) `PacketScan` + `DecodeFrame0`.
- **Visual Spec (`egui::Painter` only, zero raster assets)**:
  - Centered `220 px` block: clean `mivio` wordmark (`26 px #F1F3F5`) paired with a soft circular `#34D399` play-dot (`8 px` diameter). No brackets or crosshair graphics.
  - Below (`16 px` gap): `200 x 4 px` pill-rounded progress bar (`2.0 px` radius, `#242730` track, `#34D399` fill; `56 px` smooth sliding pill during indeterminate stages).
  - Below (`10 px` gap): single-line `Small 11.5 px #9CA3AF` friendly status text (`Starting up...`, `Opening video...`, `Loading first frame...`).
- **Transition Rules**:
  - `Booting` transitions to `Transitioning` (`160 ms` cubic ease-out crossfade) once `ConfigLoad + FfmpegInit` finish AND `min_splash >= 350 ms` (skippable via click/`Esc` after core init).
  - If a CLI video finished loading during `Booting`, crossfade directly into `Ready` (frame `#0` already uploaded). If still scanning, crossfade cleanly into `LoadingVideo` without stalling the splash.
  - Files dropped during `Booting` / `Transitioning` are queued in `pending_drop` and opened immediately after transition.
- **Idle CPU 0% Contract**: Worker threads hold a cloned `egui::Context` and call `ctx.request_repaint()` exactly once after sending each event. Once `Transitioning` finishes into `Ready` (paused) or `Idle`, repaint requests stop completely.

## 8. Do's and Don'ts & Responsive Behavior

- **Do**:
  - Keep all colors, radii, shadows, and spacing in a single `theme.rs` module.
  - Use physical pixel 1:1 for `100%` zoom (`pt = video_px / ctx.pixels_per_point()`).
  - Use `Monospace` with fixed padding for every dynamically updating number.
- **Don't**:
  - Never hardcode `Color32::from_rgb(...)` inside UI widgets.
  - Never call `thread::sleep` for UI animation or poll `request_repaint()` when idle.
  - Never use sharp `0 px` corners on interactive controls or reintroduce heavy box borders around panels.
- **Responsive Breakpoints**:
  - Minimum window size: `640 x 420 px` (DPI scaling delegated to `eframe`).
  - Width `< 800 px`: Compact Top Info Bar (file name + resolution pill only); collapse secondary transport buttons into a clean overflow or icon-only row.
  - Width `< 960 px` with Detail Card open: Float Detail Card (`320 px`) over the right edge of the viewport instead of shrinking the video canvas.
  - Width `>= 1600 px`: Cap the Floating Bottom Control Dock width at `960 px` centered beneath the video so controls stay comfortably within reach.

## 9. Agent Prompt Guide

1. Read `theme.rs` first; map every `egui::Visuals`, `egui::Style`, and `CornerRadius` / `Shadow` token directly from Sections 2–6 of this file.
2. Keep all UI code strictly comment-free (enforced by `tools/check_no_comments.py`).
3. Verify headless UI rendering and key-routing invariants via `egui::Context::run(RawInput, ...)` without requiring a live Windows GPU window.
