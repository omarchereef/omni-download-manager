//! Sizes, speeds and dates as people read them.
use chrono::{Local, TimeZone};
use odm_core::View;

pub fn bytes(mut n: f64) -> String {
    if n == 0.0 {
        return "0 B".into();
    }
    if n.is_nan() || n < 0.0 {
        return "—".into();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut i = 0;
    while n >= 1024.0 && i < units.len() - 1 {
        n /= 1024.0;
        i += 1;
    }
    let digits = match n {
        _ if i == 0 || n >= 100.0 => 0,
        _ if n >= 10.0 => 1,
        _ => 2,
    };
    format!("{n:.digits$} {}", units[i])
}

pub fn speed(b: f64) -> String {
    if b > 0.0 {
        format!("{}/s", bytes(b))
    } else {
        String::new()
    }
}

pub fn eta(s: f64) -> String {
    if !s.is_finite() || s <= 0.0 {
        return String::new();
    }
    let s = s.round() as u64;
    match s {
        0..60 => format!("{s} sec"),
        60..3600 => format!("{} min {:02} sec", s / 60, s % 60),
        _ => format!("{} h {:02} min", s / 3600, s % 3600 / 60),
    }
}

pub fn date(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(d) if ms > 0 => d.format("%d %b %Y, %H:%M").to_string(),
        _ => String::new(),
    }
}

/// "7:5" and "07:05" are the same time. None = not a time.
pub fn time_of_day(s: &str) -> Option<String> {
    let (h, m) = s.split_once(':')?;
    let (h, m) = (h.trim().parse::<u8>().ok()?, m.trim().parse::<u8>().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

pub fn is_date(s: &str) -> bool {
    s.len() == 10 && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

pub fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn percent(v: &View) -> f64 {
    if v.size > 0.0 {
        (v.downloaded / v.size * 100.0).min(100.0)
    } else {
        0.0
    }
}

/// Arabic names keep their ending at the right, as in File Explorer.
pub fn name(file: &str) -> String {
    let arabic = |c: &char| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fefc}');
    match file.chars().find(|c| c.is_alphabetic()) {
        Some(c) if arabic(&c) => format!("\u{200e}{file}"),
        _ => file.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_like_before() {
        assert_eq!(bytes(0.0), "0 B");
        assert_eq!(bytes(-1.0), "—");
        assert_eq!(bytes(1023.0), "1023 B");
        assert_eq!(bytes(1536.0), "1.50 KB");
        assert_eq!(bytes(25.0 * 1048576.0), "25.0 MB");
        assert_eq!(bytes(300.0 * 1048576.0), "300 MB");
        assert_eq!(speed(0.0), "");
        assert_eq!(eta(59.0), "59 sec");
        assert_eq!(eta(125.0), "2 min 05 sec");
        assert_eq!(eta(3720.0), "1 h 02 min");
        assert_eq!(eta(f64::INFINITY), "");
        assert_eq!(name("a ملف.pdf"), "a ملف.pdf");
        assert_eq!(name("1 ملف.pdf"), "\u{200e}1 ملف.pdf");
        assert_eq!(date(0), "");
        assert_eq!(time_of_day("7:5").as_deref(), Some("07:05"));
        assert_eq!(time_of_day("24:00"), None);
        assert!(is_date("2026-12-31") && !is_date("2026-13-01") && !is_date("31"));
    }
}
