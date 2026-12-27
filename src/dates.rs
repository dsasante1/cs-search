//! Date specifications for `--since` and `--until`.
//!
//! A cutoff is only useful if you can name it, and nobody remembers the date
//! they debugged something — they remember that it was last week. Everything
//! here resolves to the same `YYYY-MM-DD` string the filters already compare
//! against, so the engine keeps doing a string comparison and the picker's
//! state file keeps holding a plain date rather than a spec that would drift
//! under it as the session ran past midnight.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

/// What a date spec may look like, for error messages and the usage text.
pub const FORMS: &str = "YYYY-MM-DD, today, yesterday, 7d, 2w, 3m, 1y, last-week, last-month";

/// Resolve a spec against today's date in the local zone.
pub fn resolve(spec: &str) -> Result<String, String> {
    against(spec, today())
}

/// Today's date in the local zone.
pub fn today() -> Date {
    Timestamp::now().to_zoned_datetime(local_zone()).date()
}

/// A moment as the listings print it: local time, to the minute.
pub fn local_minute(t: Timestamp) -> String {
    t.to_zoned_datetime(local_zone()).strftime("%Y-%m-%d %H:%M").to_string()
}

/// The local zone, resolved once. A `TZ` that names no zone falls back to the
/// system's own (`/etc/localtime`), as chrono did; jiff alone would fall back
/// to UTC, and every time a listing prints would shift on a non-UTC machine.
fn local_zone() -> TimeZone {
    static ZONE: std::sync::OnceLock<TimeZone> = std::sync::OnceLock::new();
    ZONE.get_or_init(|| zone_for(std::env::var_os("TZ").as_deref().map(|v| v.as_encoded_bytes())))
        .clone()
}

fn zone_for(tz: Option<&[u8]>) -> TimeZone {
    TimeZone::try_system_with_tz_env(tz)
        .or_else(|_| TimeZone::try_system_with_tz_env(None))
        .unwrap_or(TimeZone::UTC)
}

/// A file time as the listings print it; empty if it cannot be represented.
pub fn local_minute_of(t: std::time::SystemTime) -> String {
    Timestamp::try_from(t).map(local_minute).unwrap_or_default()
}

/// The resolver proper, with "today" passed in so it can be tested without
/// waiting for the clock to move.
fn against(spec: &str, today: Date) -> Result<String, String> {
    let s = spec.trim().to_lowercase();
    let back = |span: Span| today.checked_sub(span).ok();
    let out = match s.as_str() {
        "today" => Some(today),
        "yesterday" => back(Span::new().days(1)),
        "last-week" => back(Span::new().weeks(1)),
        "last-month" => back(Span::new().months(1)),
        "last-year" => back(Span::new().years(1)),
        _ => relative(&s, today).or_else(|| absolute(&s)),
    };
    out.map(|d| d.strftime("%Y-%m-%d").to_string())
        .ok_or_else(|| format!("bad date '{spec}' — want {FORMS}"))
}

/// `7d`, `2w`, `3m`, `1y` — a count and a unit, counted back from today.
///
/// Months and years step by calendar rather than by a fixed number of days, so
/// `1m` on the 31st lands on the last day of the previous month instead of
/// somewhere in the middle of it.
fn relative(s: &str, today: Date) -> Option<Date> {
    let (digits, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit())?);
    let n: i64 = digits.parse().ok()?;
    // The `try_` forms: a count too large for a span is a bad spec, not a panic.
    let span = match unit {
        "d" => Span::new().try_days(n),
        "w" => Span::new().try_weeks(n),
        "m" => Span::new().try_months(n),
        "y" => Span::new().try_years(n),
        _ => return None,
    };
    // Further back than the calendar reaches is "since the beginning", which
    // is what chrono's far-past answer meant too: it sorts before every stamp.
    Some(span.ok().and_then(|s| today.checked_sub(s).ok()).unwrap_or(Date::MIN))
}

fn absolute(s: &str) -> Option<Date> {
    Date::strptime("%Y-%m-%d", s).ok()
}

/// The date part of a timestamp, for comparing against a resolved cutoff.
///
/// Transcripts carry `2026-08-24T09:31:00Z` and the prompt history renders
/// `2026-08-24 09:31`; the first ten characters are the date in both.
pub fn day_of(ts: &str) -> &str {
    crate::record::take_chars(ts, 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(spec: &str) -> String {
        against(spec, jiff::civil::date(2026, 8, 24)).unwrap()
    }

    #[test]
    fn an_explicit_date_passes_through() {
        assert_eq!(day("2026-01-05"), "2026-01-05");
    }

    #[test]
    fn the_named_days_are_relative_to_today() {
        assert_eq!(day("today"), "2026-08-24");
        assert_eq!(day("yesterday"), "2026-08-23");
        assert_eq!(day("last-week"), "2026-08-17");
        assert_eq!(day("last-month"), "2026-07-24");
    }

    #[test]
    fn counted_units_step_back_from_today() {
        assert_eq!(day("7d"), "2026-08-17");
        assert_eq!(day("2w"), "2026-08-10");
        assert_eq!(day("3m"), "2026-05-24");
        assert_eq!(day("1y"), "2025-08-24");
    }

    #[test]
    fn zero_is_today_rather_than_an_error() {
        assert_eq!(day("0d"), "2026-08-24");
    }

    /// A month is a calendar step, so subtracting one from the 31st cannot land
    /// on a day September does not have.
    #[test]
    fn a_span_past_the_calendar_means_since_the_beginning() {
        for spec in ["20000y", "99999999d", "4294967296d", "200000m"] {
            let d = day(spec);
            assert!(d.as_str() < "0000", "{spec} → {d}: must sort before every real stamp");
        }
    }

    /// An unresolvable TZ uses the system zone, not UTC.
    #[test]
    fn an_unknown_tz_falls_back_to_the_system_zone() {
        let at = Timestamp::from_second(1_800_000_000).unwrap();
        let offset = |z: TimeZone| z.to_offset(at);
        assert_eq!(offset(zone_for(Some(b"Bogus/Zone"))), offset(zone_for(None)));
        assert_eq!(offset(zone_for(Some(b"garbage!!"))), offset(zone_for(None)));
        // A valid TZ still wins over the system zone.
        assert_eq!(offset(zone_for(Some(b"Asia/Kolkata"))).seconds(), 19_800);
    }

    #[test]
    fn months_land_on_a_real_date() {
        let halloween = jiff::civil::date(2026, 10, 31);
        assert_eq!(against("1m", halloween).unwrap(), "2026-09-30");
    }

    #[test]
    fn specs_are_case_and_space_insensitive() {
        assert_eq!(day(" Yesterday "), "2026-08-23");
        assert_eq!(day("7D"), "2026-08-17");
    }

    #[test]
    fn nonsense_is_rejected_with_the_forms_it_would_accept() {
        let e = against("soonish", jiff::civil::date(2026, 8, 24)).unwrap_err();
        assert!(e.contains("soonish"), "{e}");
        assert!(e.contains("yesterday"), "the error should say what is allowed: {e}");
    }

    /// A date that looks right but names no real day is not silently accepted:
    /// as a raw string compare it would have quietly matched nothing.
    #[test]
    fn an_impossible_date_is_rejected() {
        assert!(against("2026-02-30", jiff::civil::date(2026, 8, 24)).is_err());
        assert!(against("2026-13-01", jiff::civil::date(2026, 8, 24)).is_err());
    }

    #[test]
    fn a_day_is_the_first_ten_characters_of_either_stamp_format() {
        assert_eq!(day_of("2026-08-24T09:31:00.000Z"), "2026-08-24");
        assert_eq!(day_of("2026-08-24 09:31"), "2026-08-24");
        assert_eq!(day_of(""), "");
    }
}
