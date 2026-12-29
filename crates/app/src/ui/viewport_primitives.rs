use mivio_core::state::YAxisDisplayMode;
use mivio_core::time::Rational;
use mivio_core::tracking::{sar_ratio, TrackingPoint};

pub const MIN_CHEVRON_SEGMENT_LEN_PT: f32 = 14.0;
pub const CHEVRON_WING_LEN_PT: f32 = 5.5;
pub const VELOCITY_ARROW_MIN_PT: f32 = 28.0;
pub const VELOCITY_ARROW_MAX_PT: f32 = 84.0;
pub const VELOCITY_HEAD_LEN_PT: f32 = 8.5;
pub const COMPASS_SIZE_PT: f32 = 52.0;
pub const COMPASS_MARGIN_PT: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenPt {
    pub x: f32,
    pub y: f32,
}

impl ScreenPt {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl ScreenRect {
    pub const fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    pub fn width(self) -> f32 {
        (self.max_x - self.min_x).max(0.0)
    }

    pub fn height(self) -> f32 {
        (self.max_y - self.min_y).max(0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrailSegment {
    pub start: ScreenPt,
    pub end: ScreenPt,
    pub alpha: f32,
    pub width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChevronMark {
    pub tip: ScreenPt,
    pub left_wing: ScreenPt,
    pub right_wing: ScreenPt,
    pub alpha: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VelocityArrow {
    pub origin: ScreenPt,
    pub tip: ScreenPt,
    pub left_wing: ScreenPt,
    pub right_wing: ScreenPt,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirectionPillTag {
    pub anchor: ScreenPt,
    pub text: String,
    pub angle_deg: f64,
    pub speed_mps: Option<f64>,
    pub speed_px_per_s: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompassOverlay {
    pub box_rect: ScreenRect,
    pub origin: ScreenPt,
    pub x_tip: ScreenPt,
    pub y_tip: ScreenPt,
    pub x_label: &'static str,
    pub y_label: &'static str,
    pub mode_tag: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirectionOverlayPlan {
    pub trail: Vec<TrailSegment>,
    pub chevrons: Vec<ChevronMark>,
    pub velocity_arrow: Option<VelocityArrow>,
    pub pill_tag: Option<DirectionPillTag>,
    pub compass: CompassOverlay,
}

#[derive(Debug, Clone, Copy)]
pub struct DirectionOverlayInput {
    pub draw_rect: ScreenRect,
    pub safe_rect: ScreenRect,
    pub frame_width: u32,
    pub frame_height: u32,
    pub sar_num: u32,
    pub sar_den: u32,
    pub time_base: Rational,
    pub scale_px_per_m: Option<f64>,
    pub y_axis_mode: YAxisDisplayMode,
    pub active_frame: usize,
}

pub fn project_pixel_to_screen(
    px_x: f64,
    px_y: f64,
    draw_rect: ScreenRect,
    frame_width: u32,
    frame_height: u32,
) -> Option<ScreenPt> {
    if !px_x.is_finite() || !px_y.is_finite() || frame_width == 0 || frame_height == 0 {
        return None;
    }
    let sx = draw_rect.min_x + (px_x as f32 / frame_width as f32) * draw_rect.width();
    let sy = draw_rect.min_y + (px_y as f32 / frame_height as f32) * draw_rect.height();
    if sx.is_finite() && sy.is_finite() {
        Some(ScreenPt::new(sx, sy))
    } else {
        None
    }
}

pub fn build_compass_overlay(
    safe_rect: ScreenRect,
    y_axis_mode: YAxisDisplayMode,
) -> CompassOverlay {
    let max_x = safe_rect.max_x - COMPASS_MARGIN_PT;
    let max_y = safe_rect.max_y - COMPASS_MARGIN_PT;
    let min_x = max_x - COMPASS_SIZE_PT;
    let min_y = max_y - COMPASS_SIZE_PT;
    let box_rect = ScreenRect::new(min_x, min_y, max_x, max_y);

    match y_axis_mode {
        YAxisDisplayMode::ImageDown => {
            let origin = ScreenPt::new(min_x + 14.0, min_y + 14.0);
            CompassOverlay {
                box_rect,
                origin,
                x_tip: ScreenPt::new(origin.x + 22.0, origin.y),
                y_tip: ScreenPt::new(origin.x, origin.y + 22.0),
                x_label: "+X",
                y_label: "+Y",
                mode_tag: "Y↓",
            }
        }
        YAxisDisplayMode::PhysicsUp => {
            let origin = ScreenPt::new(min_x + 14.0, max_y - 14.0);
            CompassOverlay {
                box_rect,
                origin,
                x_tip: ScreenPt::new(origin.x + 22.0, origin.y),
                y_tip: ScreenPt::new(origin.x, origin.y - 22.0),
                x_label: "+X",
                y_label: "+Y",
                mode_tag: "Y↑",
            }
        }
    }
}

fn chevron_wings(mid: ScreenPt, ux: f32, uy: f32, wing_len: f32) -> (ScreenPt, ScreenPt) {
    let cos_a = 0.866_025_4_f32;
    let sin_a = 0.5_f32;
    let bx = -ux;
    let by = -uy;
    let lx = mid.x + (bx * cos_a - by * sin_a) * wing_len;
    let ly = mid.y + (bx * sin_a + by * cos_a) * wing_len;
    let rx = mid.x + (bx * cos_a + by * sin_a) * wing_len;
    let ry = mid.y + (-bx * sin_a + by * cos_a) * wing_len;
    (ScreenPt::new(lx, ly), ScreenPt::new(rx, ry))
}

fn compute_dt_sec(prev_pts: i64, curr_pts: i64, time_base: Rational) -> Option<f64> {
    if time_base.num() <= 0 || time_base.den() <= 0 {
        return None;
    }
    let diff = i128::from(curr_pts).checked_sub(i128::from(prev_pts))?;
    if diff <= 0 {
        return None;
    }
    let dt = (diff as f64) * (time_base.num() as f64) / (time_base.den() as f64);
    if dt.is_finite() && dt > 0.0 {
        Some(dt)
    } else {
        None
    }
}

pub fn build_direction_overlay(
    confirmed: &[&TrackingPoint],
    input: DirectionOverlayInput,
) -> DirectionOverlayPlan {
    let compass = build_compass_overlay(input.safe_rect, input.y_axis_mode);

    let mut projected: Vec<(&TrackingPoint, ScreenPt)> = Vec::with_capacity(confirmed.len());
    for pt in confirmed {
        let Some(c) = pt.center_px else {
            continue;
        };
        if let Some(sp) = project_pixel_to_screen(
            c.x,
            c.y,
            input.draw_rect,
            input.frame_width,
            input.frame_height,
        ) {
            projected.push((*pt, sp));
        }
    }

    if projected.len() < 2 {
        return DirectionOverlayPlan {
            trail: Vec::new(),
            chevrons: Vec::new(),
            velocity_arrow: None,
            pill_tag: None,
            compass,
        };
    }

    let seg_count = projected.len() - 1;
    let mut trail = Vec::with_capacity(seg_count);
    let mut chevrons = Vec::new();

    for i in 0..seg_count {
        let (_, a) = projected[i];
        let (_, b) = projected[i + 1];
        let t = if seg_count == 1 {
            1.0
        } else {
            i as f32 / (seg_count - 1) as f32
        };
        let alpha = 0.25 + 0.75 * t;
        let width = 1.8 + 1.0 * t;
        trail.push(TrailSegment {
            start: a,
            end: b,
            alpha,
            width,
        });

        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let seg_len = dx.hypot(dy);
        if seg_len.is_finite() && seg_len >= MIN_CHEVRON_SEGMENT_LEN_PT {
            let ux = dx / seg_len;
            let uy = dy / seg_len;
            let mid = ScreenPt::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            let (left_wing, right_wing) = chevron_wings(mid, ux, uy, CHEVRON_WING_LEN_PT);
            chevrons.push(ChevronMark {
                tip: mid,
                left_wing,
                right_wing,
                alpha,
            });
        }
    }

    let active_idx = projected
        .iter()
        .position(|(p, _)| p.frame_index == input.active_frame)
        .filter(|&idx| idx >= 1)
        .unwrap_or(projected.len() - 1);

    let (prev_pt, prev_sp) = projected[active_idx - 1];
    let (curr_pt, curr_sp) = projected[active_idx];

    let mut velocity_arrow = None;
    let mut pill_tag = None;

    if let (Some(prev_c), Some(curr_c)) = (prev_pt.center_px, curr_pt.center_px) {
        if let Some(dt_sec) = compute_dt_sec(prev_pt.pts_ticks, curr_pt.pts_ticks, input.time_base)
        {
            let sar = sar_ratio(input.sar_num, input.sar_den);
            let dx_iso = (curr_c.x - prev_c.x) * sar;
            let dy_iso = curr_c.y - prev_c.y;
            let disp_iso = dx_iso.hypot(dy_iso);

            let sdx = curr_sp.x - prev_sp.x;
            let sdy = curr_sp.y - prev_sp.y;
            let slen = sdx.hypot(sdy);

            if disp_iso.is_finite() && disp_iso > 1e-9 && slen.is_finite() && slen > 1e-5 {
                let ux = sdx / slen;
                let uy = sdy / slen;
                let arrow_len = (slen * 1.15).clamp(VELOCITY_ARROW_MIN_PT, VELOCITY_ARROW_MAX_PT);
                let tip = ScreenPt::new(curr_sp.x + ux * arrow_len, curr_sp.y + uy * arrow_len);
                let (left_wing, right_wing) = chevron_wings(tip, ux, uy, VELOCITY_HEAD_LEN_PT);
                velocity_arrow = Some(VelocityArrow {
                    origin: curr_sp,
                    tip,
                    left_wing,
                    right_wing,
                });

                let angle_rad = match input.y_axis_mode {
                    YAxisDisplayMode::ImageDown => dy_iso.atan2(dx_iso),
                    YAxisDisplayMode::PhysicsUp => (-dy_iso).atan2(dx_iso),
                };
                let angle_deg = angle_rad.to_degrees();
                let speed_px_per_s = disp_iso / dt_sec;
                let speed_mps = input
                    .scale_px_per_m
                    .filter(|s| s.is_finite() && *s > 0.0)
                    .map(|s| speed_px_per_s / s);

                if angle_deg.is_finite() && speed_px_per_s.is_finite() {
                    let angle_s = mivio_core::format_metrics::format_angle_deg(angle_deg);
                    let speed_s = match speed_mps {
                        Some(v) if v.is_finite() => mivio_core::format_metrics::format_speed_mps(v),
                        _ => mivio_core::format_metrics::format_speed_px_per_s(speed_px_per_s),
                    };
                    let text = format!("{angle_s}  {speed_s}");
                    pill_tag = Some(DirectionPillTag {
                        anchor: ScreenPt::new(tip.x + 8.0, tip.y - 8.0),
                        text,
                        angle_deg,
                        speed_mps,
                        speed_px_per_s,
                    });
                }
            }
        }
    }

    DirectionOverlayPlan {
        trail,
        chevrons,
        velocity_arrow,
        pill_tag,
        compass,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mivio_core::tracking::Point2D;

    fn pt(frame: usize, pts: i64, x: f64, y: f64) -> TrackingPoint {
        TrackingPoint {
            frame_index: frame,
            pts_ticks: pts,
            pts_sec: pts as f64 / 1000.0,
            center_px: Some(Point2D::new(x, y)),
            candidate_px: None,
            nose_px: None,
            tail_px: None,
            confirmed: true,
        }
    }

    fn base_input(y_axis_mode: YAxisDisplayMode) -> DirectionOverlayInput {
        DirectionOverlayInput {
            draw_rect: ScreenRect::new(0.0, 0.0, 640.0, 480.0),
            safe_rect: ScreenRect::new(0.0, 0.0, 800.0, 600.0),
            frame_width: 640,
            frame_height: 480,
            sar_num: 1,
            sar_den: 1,
            time_base: Rational::new(1, 1000).unwrap(),
            scale_px_per_m: Some(100.0),
            y_axis_mode,
            active_frame: 2,
        }
    }

    #[test]
    fn builds_five_elements_and_flips_angle_sign_for_y_axis_modes() {
        let p0 = pt(0, 0, 100.0, 200.0);
        let p1 = pt(1, 100, 150.0, 150.0);
        let p2 = pt(2, 200, 200.0, 100.0);
        let refs = [&p0, &p1, &p2];

        let img = build_direction_overlay(&refs, base_input(YAxisDisplayMode::ImageDown));
        assert_eq!(img.trail.len(), 2);
        assert!(img.trail[0].alpha < img.trail[1].alpha);
        assert_eq!(img.chevrons.len(), 2);
        assert!(img.velocity_arrow.is_some());
        let tag_img = img.pill_tag.expect("pill tag");
        assert!((tag_img.angle_deg - (-45.0)).abs() < 1e-6);
        assert_eq!(img.compass.mode_tag, "Y↓");

        let phys = build_direction_overlay(&refs, base_input(YAxisDisplayMode::PhysicsUp));
        let tag_phys = phys.pill_tag.expect("pill tag");
        assert!((tag_phys.angle_deg - 45.0).abs() < 1e-6);
        assert_eq!(phys.compass.mode_tag, "Y↑");
    }

    #[test]
    fn suppresses_arrow_and_pill_on_degeneration_and_non_monotonic_pts() {
        let p0 = pt(0, 0, 100.0, 100.0);
        let single = build_direction_overlay(&[&p0], base_input(YAxisDisplayMode::ImageDown));
        assert!(single.trail.is_empty());
        assert!(single.velocity_arrow.is_none());
        assert!(single.pill_tag.is_none());

        let p1_same = pt(1, 100, 100.0, 100.0);
        let zero_disp =
            build_direction_overlay(&[&p0, &p1_same], base_input(YAxisDisplayMode::ImageDown));
        assert!(zero_disp.velocity_arrow.is_none());
        assert!(zero_disp.pill_tag.is_none());

        let p1_bad_dt = pt(1, 0, 200.0, 100.0);
        let bad_dt =
            build_direction_overlay(&[&p0, &p1_bad_dt], base_input(YAxisDisplayMode::ImageDown));
        assert!(bad_dt.velocity_arrow.is_none());
        assert!(bad_dt.pill_tag.is_none());
    }

    #[test]
    fn accounts_for_sar_in_physical_angle_without_double_applying_screen_projection() {
        let p0 = pt(0, 0, 100.0, 100.0);
        let p1 = pt(1, 100, 150.0, 200.0);
        let mut inp = base_input(YAxisDisplayMode::ImageDown);
        inp.draw_rect = ScreenRect::new(0.0, 0.0, 1280.0, 480.0);
        inp.sar_num = 2;
        inp.sar_den = 1;
        inp.active_frame = 1;

        let plan = build_direction_overlay(&[&p0, &p1], inp);
        let tag = plan.pill_tag.expect("pill");
        assert!((tag.angle_deg - 45.0).abs() < 1e-6);
    }
}
