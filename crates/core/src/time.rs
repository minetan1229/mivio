use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rational {
    num: i128,
    den: i128,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimePrecision {
    Millis,
    Micros,
}

impl Rational {
    pub fn new(num: i128, den: i128) -> Option<Self> {
        if den == 0 {
            return None;
        }
        let (n, d) = if den < 0 {
            (num.checked_neg()?, den.checked_neg()?)
        } else {
            (num, den)
        };
        if n == 0 {
            return Some(Self { num: 0, den: 1 });
        }
        let g = gcd(n.unsigned_abs(), d.unsigned_abs()) as i128;
        Some(Self {
            num: n / g,
            den: d / g,
        })
    }

    pub const fn num(self) -> i128 {
        self.num
    }

    pub const fn den(self) -> i128 {
        self.den
    }

    pub fn from_pts_delta(pts_delta: i64, time_base: Self) -> Option<Self> {
        let product = i128::from(pts_delta).checked_mul(time_base.num)?;
        Self::new(product, time_base.den)
    }

    pub fn from_pts_diff_i128(pts_diff: i128, time_base: Self) -> Option<Self> {
        let product = pts_diff.checked_mul(time_base.num)?;
        Self::new(product, time_base.den)
    }

    pub fn scale_round_half_away(self, scale: i128) -> Option<i128> {
        if scale <= 0 {
            return None;
        }
        let sign = if self.num < 0 { -1 } else { 1 };
        let abs_num = self.num.checked_abs()?;
        let scaled_twice = abs_num.checked_mul(scale)?.checked_mul(2)?;
        let denom_twice = self.den.checked_mul(2)?;
        let rounded = scaled_twice.checked_add(self.den)? / denom_twice;
        rounded.checked_mul(sign)
    }
}

impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.num, self.den)
    }
}

pub fn select_precision(time_base: Rational) -> TimePrecision {
    let tb_num = time_base.num();
    let tb_den = time_base.den();
    if tb_num > 0 && tb_den > 0 {
        if let Some(ms_scaled) = tb_num.checked_mul(1000) {
            if ms_scaled >= tb_den && ms_scaled % tb_den == 0 {
                return TimePrecision::Millis;
            }
        }
    }
    TimePrecision::Micros
}

pub fn format_timecode(seconds: Rational, precision: TimePrecision) -> String {
    let clamped = if seconds.num() < 0 {
        Rational { num: 0, den: 1 }
    } else {
        seconds
    };
    match precision {
        TimePrecision::Millis => {
            let Some(total_ms) = clamped.scale_round_half_away(1_000) else {
                return "OVERFLOW".to_string();
            };
            let ms = total_ms % 1_000;
            let total_s = total_ms / 1_000;
            let s = total_s % 60;
            let total_m = total_s / 60;
            let m = total_m % 60;
            let h = total_m / 60;
            format!("{h:02}:{m:02}:{s:02}.{ms:03}")
        }
        TimePrecision::Micros => {
            let Some(total_us) = clamped.scale_round_half_away(1_000_000) else {
                return "OVERFLOW".to_string();
            };
            let us = total_us % 1_000_000;
            let total_s = total_us / 1_000_000;
            let s = total_s % 60;
            let total_m = total_s / 60;
            let m = total_m % 60;
            let h = total_m / 60;
            format!("{h:02}:{m:02}:{s:02}.{us:06}")
        }
    }
}

pub fn format_seconds_unsigned(seconds: Rational, precision: TimePrecision) -> String {
    let clamped = if seconds.num() < 0 {
        Rational { num: 0, den: 1 }
    } else {
        seconds
    };
    match precision {
        TimePrecision::Millis => {
            let Some(total_ms) = clamped.scale_round_half_away(1_000) else {
                return "OVERFLOW".to_string();
            };
            let whole = total_ms / 1_000;
            let frac = total_ms % 1_000;
            format!("{whole}.{frac:03}")
        }
        TimePrecision::Micros => {
            let Some(total_us) = clamped.scale_round_half_away(1_000_000) else {
                return "OVERFLOW".to_string();
            };
            let whole = total_us / 1_000_000;
            let frac = total_us % 1_000_000;
            format!("{whole}.{frac:06}")
        }
    }
}

pub fn format_seconds_signed(seconds: Rational, precision: TimePrecision) -> String {
    match precision {
        TimePrecision::Millis => {
            let Some(total_ms) = seconds.scale_round_half_away(1_000) else {
                return "OVERFLOW".to_string();
            };
            let sign = if total_ms < 0 { '-' } else { '+' };
            let abs_ms = total_ms.abs();
            let whole = abs_ms / 1_000;
            let frac = abs_ms % 1_000;
            format!("{sign}{whole}.{frac:03}")
        }
        TimePrecision::Micros => {
            let Some(total_us) = seconds.scale_round_half_away(1_000_000) else {
                return "OVERFLOW".to_string();
            };
            let sign = if total_us < 0 { '-' } else { '+' };
            let abs_us = total_us.abs();
            let whole = abs_us / 1_000_000;
            let frac = abs_us % 1_000_000;
            format!("{sign}{whole}.{frac:06}")
        }
    }
}

pub fn format_seconds_nanos(seconds: Rational) -> Option<String> {
    let total_ns = seconds.scale_round_half_away(1_000_000_000)?;
    if total_ns == 0 {
        return Some("0.000000000".to_string());
    }
    let sign = if total_ns < 0 { "-" } else { "" };
    let abs_ns = total_ns.unsigned_abs();
    let whole = abs_ns / 1_000_000_000;
    let frac = abs_ns % 1_000_000_000;
    Some(format!("{sign}{whole}.{frac:09}"))
}

pub fn format_interval_ms(seconds: Rational, precision: TimePrecision) -> String {
    match precision {
        TimePrecision::Millis => {
            let Some(ms) = seconds.scale_round_half_away(1_000) else {
                return "OVERFLOW".to_string();
            };
            format!("{ms}")
        }
        TimePrecision::Micros => {
            let Some(total_us) = seconds.scale_round_half_away(1_000_000) else {
                return "OVERFLOW".to_string();
            };
            let sign = if total_us < 0 { "-" } else { "" };
            let abs_us = total_us.abs();
            let whole_ms = abs_us / 1_000;
            let frac_us = abs_us % 1_000;
            format!("{sign}{whole_ms}.{frac_us:03}")
        }
    }
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_reduces_and_normalizes_sign() {
        assert_eq!(Rational::new(2, 4), Rational::new(1, 2));
        assert_eq!(Rational::new(3, -9), Rational::new(-1, 3));
        assert_eq!(Rational::new(0, 90000), Rational::new(0, 1));
        assert_eq!(Rational::new(1, 0), None);
    }

    #[test]
    fn precision_selection_matches_time_base_contract() {
        assert_eq!(
            select_precision(Rational::new(1, 1000).unwrap()),
            TimePrecision::Millis
        );
        assert_eq!(
            select_precision(Rational::new(1, 25).unwrap()),
            TimePrecision::Millis
        );
        assert_eq!(
            select_precision(Rational::new(1, 90000).unwrap()),
            TimePrecision::Micros
        );
        assert_eq!(
            select_precision(Rational::new(1001, 30000).unwrap()),
            TimePrecision::Micros
        );
    }

    #[test]
    fn rounding_is_half_away_from_zero() {
        let half_pos = Rational::new(1, 2000).unwrap();
        assert_eq!(half_pos.scale_round_half_away(1000), Some(1));
        let half_neg = Rational::new(-1, 2000).unwrap();
        assert_eq!(half_neg.scale_round_half_away(1000), Some(-1));
    }

    #[test]
    fn ntsc_29_97_timecode_and_interval_formatting() {
        let tb = Rational::new(1001, 30000).unwrap();
        let prec = select_precision(tb);
        assert_eq!(prec, TimePrecision::Micros);
        let one_frame = Rational::from_pts_delta(1, tb).unwrap();
        assert_eq!(format_timecode(one_frame, prec), "00:00:00.033367");
        assert_eq!(format_seconds_signed(one_frame, prec), "+0.033367");
        assert_eq!(format_interval_ms(one_frame, prec), "33.367");
        let neg_frame = Rational::from_pts_delta(-1, tb).unwrap();
        assert_eq!(format_seconds_signed(neg_frame, prec), "-0.033367");
    }

    #[test]
    fn formats_seconds_to_nanosecond_precision_with_rational_math() {
        let tb = Rational::new(1, 60).unwrap();
        let one_frame = Rational::from_pts_delta(1, tb).unwrap();
        assert_eq!(
            format_seconds_nanos(one_frame).as_deref(),
            Some("0.016666667")
        );
        let zero = Rational::new(0, 1).unwrap();
        assert_eq!(format_seconds_nanos(zero).as_deref(), Some("0.000000000"));
        let neg = Rational::new(-1, 60).unwrap();
        assert_eq!(format_seconds_nanos(neg).as_deref(), Some("-0.016666667"));
    }

    #[test]
    fn mkv_millis_formatting() {
        let tb = Rational::new(1, 1000).unwrap();
        let prec = select_precision(tb);
        assert_eq!(prec, TimePrecision::Millis);
        let t = Rational::from_pts_delta(3_661_042, tb).unwrap();
        assert_eq!(format_timecode(t, prec), "01:01:01.042");
        assert_eq!(format_seconds_unsigned(t, prec), "3661.042");
        let dt = Rational::from_pts_delta(33, tb).unwrap();
        assert_eq!(format_interval_ms(dt, prec), "33");
    }

    #[test]
    fn overflow_returns_explicit_marker_instead_of_zero() {
        let huge = Rational::new(i128::MAX / 2, 1).unwrap();
        assert_eq!(format_timecode(huge, TimePrecision::Micros), "OVERFLOW");
        assert_eq!(
            format_seconds_unsigned(huge, TimePrecision::Micros),
            "OVERFLOW"
        );
        assert_eq!(
            format_seconds_signed(huge, TimePrecision::Micros),
            "OVERFLOW"
        );
        assert_eq!(format_interval_ms(huge, TimePrecision::Micros), "OVERFLOW");
    }
}
