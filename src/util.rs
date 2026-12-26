//! Clock, calendar dates and input clean-up.
use crate::error::{fail, Res};
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since 1970, UTC.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// This computer's local time, in minutes since 1970 as if it were UTC, like the
/// times of shifts.
pub fn local_now() -> Res<i64> {
    let t = jiff::ZonedDateTime::now();
    Ok(day_number(&t.date().to_string())? * 1440 + t.hour() as i64 * 60 + t.minute() as i64)
}

/// Days since 1970-01-01 for a `YYYY-MM-DD` date.
pub fn day_number(date: &str) -> Res<i64> {
    let bad = || fail(400, format!("“{date}” is not a valid date."));
    let b = date.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) {
        return Err(bad());
    }
    let n = |r: std::ops::Range<usize>| date[r].parse::<i64>().unwrap_or(0);
    let (y, m, d) = (n(0..4), n(5..7), n(8..10));
    if !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 {
        return Err(bad());
    }
    // Howard Hinnant's days_from_civil.
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let day = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    if date_string(day) != date {
        return Err(bad()); // e.g. 30 February
    }
    Ok(day)
}

pub fn date_string(day: i64) -> String {
    let z = day + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Minutes after midnight for `HH:MM`.
pub fn minutes(time: &str) -> Res<i64> {
    let ok = time.len() == 5 && time.is_ascii() && time.as_bytes()[2] == b':';
    let parsed = ok.then(|| Some((time[..2].parse::<u8>().ok()?, time[3..].parse::<u8>().ok()?))).flatten();
    match parsed {
        Some((h, m)) if h < 24 && m < 60 && !time.contains('+') => Ok(h as i64 * 60 + m as i64),
        _ => Err(fail(400, format!("“{time}” is not a valid time."))),
    }
}

pub fn hours_text(minutes: i64) -> String {
    format!("{} h", (minutes as f64 / 60.0 * 100.0).round() / 100.0)
}

/// Trims, turns control characters into spaces and limits the length, so a value
/// is safe to put in a mail header.
pub fn line(s: &str, max: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.trim().chars().take(max).collect()
}

pub fn required(s: &str, max: usize, what: &str) -> Res<String> {
    let s = line(s, max);
    if s.is_empty() {
        return Err(fail(400, format!("{what} is missing.")));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip_and_reject_nonsense() {
        assert_eq!(day_number("1970-01-01").unwrap(), 0);
        assert_eq!(day_number("2026-12-25").unwrap(), 20812);
        for d in 0..60_000 {
            assert_eq!(day_number(&date_string(d)).unwrap(), d);
        }
        for bad in ["2026-02-29", "2026-13-01", "2026-1-01", "", "2026-00-10", "2026-04-31", "2026/04/30", "éééé-1"] {
            assert!(day_number(bad).is_err(), "{bad}");
        }
        assert!(day_number("2028-02-29").is_ok());
    }

    #[test]
    fn times() {
        assert_eq!(minutes("06:30").unwrap(), 390);
        for bad in ["24:00", "6:30", "06:60", "", "ab:cd", "+6:30", "é6:3"] {
            assert!(minutes(bad).is_err(), "{bad}");
        }
    }
}
