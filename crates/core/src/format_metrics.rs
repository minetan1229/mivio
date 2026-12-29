pub fn format_angle_deg(deg: f64) -> String {
    if deg.is_finite() {
        format!("{deg:+.1}°")
    } else {
        "--".to_string()
    }
}

pub fn format_speed_mps(mps: f64) -> String {
    if mps.is_finite() {
        format!("{mps:.2} m/s")
    } else {
        "--".to_string()
    }
}

pub fn format_speed_px_per_s(px_per_s: f64) -> String {
    if px_per_s.is_finite() {
        format!("{px_per_s:.0} px/s")
    } else {
        "--".to_string()
    }
}

pub fn format_scale_px_per_m(px_per_m: f64) -> String {
    if px_per_m.is_finite() && px_per_m > 0.0 {
        format!("{px_per_m:.1} px/m")
    } else {
        "--".to_string()
    }
}

pub fn format_residual_px(rms_px: f64) -> String {
    if rms_px.is_finite() && rms_px >= 0.0 {
        format!("{rms_px:.2} px")
    } else {
        "--".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_finite_metrics_and_sanitizes_non_finite() {
        assert_eq!(format_angle_deg(12.34), "+12.3°");
        assert_eq!(format_angle_deg(-4.56), "-4.6°");
        assert_eq!(format_angle_deg(f64::NAN), "--");
        assert_eq!(format_speed_mps(8.5), "8.50 m/s");
        assert_eq!(format_speed_mps(f64::INFINITY), "--");
        assert_eq!(format_speed_px_per_s(1420.4), "1420 px/s");
        assert_eq!(format_scale_px_per_m(200.0), "200.0 px/m");
        assert_eq!(format_scale_px_per_m(0.0), "--");
        assert_eq!(format_residual_px(0.42), "0.42 px");
        assert_eq!(format_residual_px(-1.0), "--");
    }
}
