use crate::cache::DecodedFrame;
use crate::tracking::Point2D;

pub const DEFAULT_SNAP_ROI_RADIUS_PX: u32 = 40;
const MIN_CONTRAST_SCORE: f64 = 18.0;

pub fn suggest_next_center(
    prev: &DecodedFrame,
    curr: &DecodedFrame,
    predicted_px: Point2D,
    roi_radius_px: u32,
) -> Option<Point2D> {
    if prev.width != curr.width
        || prev.height != curr.height
        || curr.width == 0
        || curr.height == 0
        || !predicted_px.is_finite()
    {
        return None;
    }
    let expected_len = (curr.width as usize)
        .checked_mul(curr.height as usize)?
        .checked_mul(4)?;
    if prev.rgba.len() < expected_len || curr.rgba.len() < expected_len {
        return None;
    }

    let radius = roi_radius_px.clamp(8, 128) as i64;
    let cx = predicted_px.x.round() as i64;
    let cy = predicted_px.y.round() as i64;
    let x_min = (cx - radius).max(0) as u32;
    let x_max = (cx + radius).min(curr.width as i64 - 1).max(0) as u32;
    let y_min = (cy - radius).max(0) as u32;
    let y_max = (cy + radius).min(curr.height as i64 - 1).max(0) as u32;
    if x_min >= x_max || y_min >= y_max {
        return None;
    }

    let bg_luma = estimate_border_luma(curr, x_min, x_max, y_min, y_max);
    let roi_w = (x_max - x_min + 1) as usize;
    let roi_h = (y_max - y_min + 1) as usize;
    let mut scores = vec![0.0_f64; roi_w * roi_h];
    let mut max_score = 0.0_f64;

    let inv_r2 = 1.0 / ((radius as f64) * (radius as f64) * 2.0);
    for y in y_min..=y_max {
        let dy = f64::from(y) - predicted_px.y;
        let row_off = (y - y_min) as usize * roi_w;
        for x in x_min..=x_max {
            let y_curr = luma_at(curr, x, y);
            let y_prev = luma_at(prev, x, y);
            let diff = (y_curr - y_prev).abs();
            let fg = (y_curr - bg_luma).abs();
            let dx = f64::from(x) - predicted_px.x;
            let prox = (-(dx * dx + dy * dy) * inv_r2).exp();
            let score = (diff * fg).sqrt() * (0.5 + 0.5 * prox);
            scores[row_off + (x - x_min) as usize] = score;
            if score > max_score {
                max_score = score;
            }
        }
    }

    if max_score < MIN_CONTRAST_SCORE {
        return None;
    }

    let threshold = max_score * 0.5;
    let mut sum_w = 0.0;
    let mut sum_x = 0.0;
    let mut sum_y = 0.0;
    for y in y_min..=y_max {
        let row_off = (y - y_min) as usize * roi_w;
        for x in x_min..=x_max {
            let s = scores[row_off + (x - x_min) as usize];
            if s >= threshold {
                sum_w += s;
                sum_x += s * f64::from(x);
                sum_y += s * f64::from(y);
            }
        }
    }

    if sum_w <= 0.0 {
        return None;
    }
    let out = Point2D::new(sum_x / sum_w, sum_y / sum_w);
    if out.is_finite() {
        Some(out)
    } else {
        None
    }
}

fn estimate_border_luma(
    frame: &DecodedFrame,
    x_min: u32,
    x_max: u32,
    y_min: u32,
    y_max: u32,
) -> f64 {
    let mut samples = Vec::new();
    for x in x_min..=x_max {
        samples.push(luma_at(frame, x, y_min));
        samples.push(luma_at(frame, x, y_max));
    }
    for y in (y_min + 1)..y_max {
        samples.push(luma_at(frame, x_min, y));
        samples.push(luma_at(frame, x_max, y));
    }
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    samples[samples.len() / 2]
}

fn luma_at(frame: &DecodedFrame, x: u32, y: u32) -> f64 {
    let off = ((y as usize) * (frame.width as usize) + (x as usize)) * 4;
    let r = f64::from(frame.rgba[off]);
    let g = f64::from(frame.rgba[off + 1]);
    let b = f64::from(frame.rgba[off + 2]);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::PictureType;

    fn solid_frame(index: usize, w: u32, h: u32, bg: u8) -> DecodedFrame {
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for px in rgba.as_chunks_mut::<4>().0 {
            px[0] = bg;
            px[1] = bg;
            px[2] = bg;
            px[3] = 255;
        }
        DecodedFrame {
            index,
            pts: index as i64 * 1500,
            width: w,
            height: h,
            picture_type: PictureType::P,
            rgba,
        }
    }

    fn paint_blob(frame: &mut DecodedFrame, cx: i32, cy: i32, half_w: i32, half_h: i32, val: u8) {
        for y in (cy - half_h).max(0)..=(cy + half_h).min(frame.height as i32 - 1) {
            for x in (cx - half_w).max(0)..=(cx + half_w).min(frame.width as i32 - 1) {
                let off = ((y as u32 * frame.width + x as u32) * 4) as usize;
                frame.rgba[off] = val;
                frame.rgba[off + 1] = val;
                frame.rgba[off + 2] = val;
            }
        }
    }

    #[test]
    fn snaps_to_moving_white_blur_blob_inside_roi() {
        let mut prev = solid_frame(0, 200, 120, 60);
        let mut curr = solid_frame(1, 200, 120, 60);
        paint_blob(&mut prev, 60, 50, 5, 2, 235);
        paint_blob(&mut curr, 82, 48, 6, 2, 235);

        let snapped = suggest_next_center(
            &prev,
            &curr,
            Point2D::new(78.0, 50.0),
            DEFAULT_SNAP_ROI_RADIUS_PX,
        )
        .unwrap();
        assert!((snapped.x - 82.0).abs() < 2.0);
        assert!((snapped.y - 48.0).abs() < 2.0);
    }

    #[test]
    fn returns_none_on_uniform_blank_frames() {
        let prev = solid_frame(0, 100, 100, 120);
        let curr = solid_frame(1, 100, 100, 120);
        assert!(suggest_next_center(
            &prev,
            &curr,
            Point2D::new(50.0, 50.0),
            DEFAULT_SNAP_ROI_RADIUS_PX
        )
        .is_none());
    }
}
