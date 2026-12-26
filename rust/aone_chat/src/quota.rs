//! How long a quota error (HTTP 429) should keep a route out of rotation (OPT-090).
//! Pure functions over injected time so the policy is testable without a clock.
use crate::retry::{ProviderError, QuotaWindow};
use std::time::Duration;

/// Lower and upper bounds for a provider-supplied wait: a missing or absurd `Retry-After`
/// must neither spin on the route nor park it for hours.
const MIN_WAIT: Duration = Duration::from_secs(1);
const MAX_MINUTE_WAIT: Duration = Duration::from_secs(10 * 60);
/// Safety margin after the daily reset so the first retry does not land on a stale counter.
const RESET_MARGIN: Duration = Duration::from_secs(30);

/// Days since 1970-01-01 -> (year, month 1..=12, day 1..=31), proleptic Gregorian.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if month > 2 { month - 3 } else { month + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The n-th (1-based) Sunday of a month, as days since the epoch.
fn nth_sunday(year: i64, month: u32, n: i64) -> i64 {
    let first = days_from_civil(year, month, 1);
    // 1970-01-01 was a Thursday; 0 = Sunday.
    let weekday = (first + 4).rem_euclid(7);
    first + (7 - weekday) % 7 + 7 * (n - 1)
}

/// US Pacific offset from UTC in seconds at a UTC instant: -7 h during daylight saving
/// (2nd Sunday of March 02:00 local to 1st Sunday of November 02:00 local), else -8 h.
fn pacific_offset_secs(unix: i64) -> i64 {
    let (year, _, _) = civil(unix.div_euclid(86_400));
    let dst_start = nth_sunday(year, 3, 2) * 86_400 + 2 * 3_600 + 8 * 3_600; // 02:00 PST in UTC
    let dst_end = nth_sunday(year, 11, 1) * 86_400 + 2 * 3_600 + 7 * 3_600; // 02:00 PDT in UTC
    if unix >= dst_start && unix < dst_end {
        -7 * 3_600
    } else {
        -8 * 3_600
    }
}

/// Time from `unix_now` (seconds, UTC) to the next midnight in US Pacific time, the daily
/// quota reset for Gemini API projects.
pub fn until_pacific_midnight(unix_now: i64) -> Duration {
    let offset_now = pacific_offset_secs(unix_now);
    let next_local_midnight = ((unix_now + offset_now).div_euclid(86_400) + 1) * 86_400;
    // A DST change can sit between now and that midnight, so use the offset in force at the
    // reset, not the current one.
    let offset_then = pacific_offset_secs(next_local_midnight - offset_now);
    let wait = (next_local_midnight - offset_then - unix_now).max(1);
    Duration::from_secs(wait as u64)
}

/// How long to block a route after `error` (a quota error). `default` is the old fixed backoff,
/// still used when the provider reported nothing usable.
pub fn quota_block_duration(error: &ProviderError, default: Duration, unix_now: i64) -> Duration {
    match error.quota_window {
        QuotaWindow::Day => until_pacific_midnight(unix_now) + RESET_MARGIN,
        QuotaWindow::Minute => error
            .retry_after
            .map(|wait| wait.clamp(MIN_WAIT, MAX_MINUTE_WAIT))
            .unwrap_or_else(|| default.min(Duration::from_secs(60))),
        QuotaWindow::Unknown => error
            .retry_after
            .map(|wait| wait.clamp(MIN_WAIT, MAX_MINUTE_WAIT))
            .unwrap_or(default),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unix(y: i64, m: u32, d: u32, h: i64, min: i64) -> i64 {
        days_from_civil(y, m, d) * 86_400 + h * 3_600 + min * 60
    }

    #[test]
    fn civil_round_trips() {
        assert_eq!(civil(days_from_civil(2026, 12, 20)), (2026, 12, 20));
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(days_from_civil(2028, 2, 29)), (2028, 2, 29));
    }

    #[test]
    fn winter_reset_is_midnight_pst() {
        // 2026-12-20 19:14 Tehran (UTC+3:30) = 15:44 UTC = 07:44 PST -> 16 h 16 min to midnight.
        let now = unix(2026, 12, 20, 15, 44);
        assert_eq!(until_pacific_midnight(now), Duration::from_secs(16 * 3_600 + 16 * 60));
    }

    #[test]
    fn summer_reset_is_midnight_pdt() {
        // 2026-07-01 12:00 UTC = 05:00 PDT -> 19 h to midnight.
        assert_eq!(until_pacific_midnight(unix(2026, 7, 1, 12, 0)), Duration::from_secs(19 * 3_600));
    }

    #[test]
    fn dst_boundaries_use_the_right_offset() {
        // 2026: DST starts Sunday 8 March, ends Sunday 1 November.
        assert_eq!(nth_sunday(2026, 3, 2), days_from_civil(2026, 3, 8));
        assert_eq!(nth_sunday(2026, 11, 1), days_from_civil(2026, 11, 1));
        assert_eq!(pacific_offset_secs(unix(2026, 3, 8, 9, 59)), -8 * 3_600);
        assert_eq!(pacific_offset_secs(unix(2026, 3, 8, 10, 0)), -7 * 3_600);
        assert_eq!(pacific_offset_secs(unix(2026, 11, 1, 8, 59)), -7 * 3_600);
        assert_eq!(pacific_offset_secs(unix(2026, 11, 1, 9, 0)), -8 * 3_600);
    }

    #[test]
    fn midnight_wait_is_real_time_across_dst_changes() {
        let hours = |h: u64| Duration::from_secs(h * 3_600);
        // 01:00 PST on 8 March 2026: the clock skips an hour before midnight.
        assert_eq!(until_pacific_midnight(unix(2026, 3, 8, 9, 0)), hours(22));
        // 00:30 PDT on 1 November 2026: one hour is repeated before midnight.
        assert_eq!(until_pacific_midnight(unix(2026, 11, 1, 7, 30)), Duration::from_secs(24 * 3_600 + 1_800));
    }

    #[test]
    fn block_duration_follows_the_reported_window() {
        let default = Duration::from_secs(300);
        let now = unix(2026, 12, 20, 15, 44);
        let plain = ProviderError::new("quota", "x", true);
        assert_eq!(quota_block_duration(&plain, default, now), default);

        let minute = ProviderError::new("quota", "x", true)
            .with_quota_hint(QuotaWindow::Minute, Some(Duration::from_secs(35)));
        assert_eq!(quota_block_duration(&minute, default, now), Duration::from_secs(35));

        let absurd = ProviderError::new("quota", "x", true)
            .with_quota_hint(QuotaWindow::Minute, Some(Duration::from_secs(86_400)));
        assert_eq!(quota_block_duration(&absurd, default, now), MAX_MINUTE_WAIT);

        let minute_no_delay = ProviderError::new("quota", "x", true).with_quota_hint(QuotaWindow::Minute, None);
        assert_eq!(quota_block_duration(&minute_no_delay, default, now), Duration::from_secs(60));

        let day = ProviderError::new("quota", "x", true)
            .with_quota_hint(QuotaWindow::Day, Some(Duration::from_secs(5)));
        assert_eq!(
            quota_block_duration(&day, default, now),
            Duration::from_secs(16 * 3_600 + 16 * 60) + RESET_MARGIN
        );
    }
}
