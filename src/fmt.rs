//! Number formatting helpers.

pub fn money(v: f64) -> String {
    if v > 0.0 && v < 0.005 {
        return "<$0.01".into();
    }
    let neg = v < 0.0;
    let cents = (v.abs() * 100.0).round() as u128;
    let dollars = cents / 100;
    let rem = cents % 100;
    let s = group(dollars);
    format!("{}${s}.{rem:02}", if neg { "-" } else { "" })
}

/// Compact money for axis labels: $30, $2.5, $1.2K.
pub fn money_short(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v >= 1000.0 {
        return format!("${}", trim(v / 1000.0, 1) + "K");
    }
    if v >= 10.0 {
        return format!("${:.0}", v);
    }
    if v >= 1.0 {
        return format!("${}", trim(v, 1));
    }
    format!("${}", trim(v, 2))
}

fn trim(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn group(n: u128) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 3 significant digits: 570M, 13.4M, 1.42M, 238K, 926.
pub fn tokens(n: u64) -> String {
    let v = n as f64;
    let (val, unit) = if v >= 1e12 {
        (v / 1e12, "T")
    } else if v >= 1e9 {
        (v / 1e9, "B")
    } else if v >= 1e6 {
        (v / 1e6, "M")
    } else if v >= 1e3 {
        (v / 1e3, "K")
    } else {
        return n.to_string();
    };
    let s = if val >= 99.95 {
        format!("{val:.0}")
    } else if val >= 9.995 {
        format!("{val:.1}")
    } else {
        format!("{val:.2}")
    };
    format!("{s}{unit}")
}

pub fn pct(share: f64) -> String {
    let p = share * 100.0;
    if p > 0.0 && p < 0.1 {
        "<0.1%".into()
    } else {
        format!("{p:.1}%")
    }
}

/// Round `max` up to a "nice" axis maximum and return (max, step).
pub fn nice_axis(max: f64, ticks: usize) -> (f64, f64) {
    if max <= 0.0 || !max.is_finite() {
        return (1.0, 1.0 / ticks as f64);
    }
    let raw = max / ticks as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let nice = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .find(|n| *n >= norm - 1e-9)
        .unwrap_or(10.0);
    let step = nice * mag;
    let top = (max / step).ceil() * step;
    (top, step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(money(1569.734), "$1,569.73");
        assert_eq!(money(0.0), "$0.00");
        assert_eq!(money(0.001), "<$0.01");
        assert_eq!(tokens(570_123_456), "570M");
        assert_eq!(tokens(13_400_000), "13.4M");
        assert_eq!(tokens(1_420_000), "1.42M");
        assert_eq!(tokens(238_000), "238K");
        assert_eq!(tokens(926), "926");
        assert_eq!(pct(0.0004), "<0.1%");
        assert_eq!(nice_axis(24.0, 3), (30.0, 10.0));
    }
}
