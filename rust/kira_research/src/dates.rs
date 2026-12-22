//! Publication-date parsing (port of the date half of `kira/webintel/extract.py`).
//!
//! Pure functions: no clock is read, the caller passes `today`. Recognises ISO, English month
//! names and Persian/Jalali dates (Persian digits are folded first). Future dates are rejected.
//! Note: the Python original truncates two-digit days in ISO/Jalali numeric dates to one digit
//! (`2026-03-14` -> day 1, alternation order); this port reads the full day.
//! The result feeds `rank` as `age_days`.
use regex::Regex;
use std::sync::OnceLock;
use url::Url;

/// A valid proleptic Gregorian calendar date.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn month_len(y: i32, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

impl Date {
    pub fn new(year: i32, month: u8, day: u8) -> Option<Date> {
        if !(1..=9999).contains(&year) || day == 0 || day > month_len(year, month) {
            return None;
        }
        Some(Date { year, month, day })
    }
    pub fn year(&self) -> i32 {
        self.year
    }
    pub fn month(&self) -> u8 {
        self.month
    }
    pub fn day(&self) -> u8 {
        self.day
    }
    /// Days since 1970-01-01 (negative before).
    pub fn days(&self) -> i64 {
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }
    /// Whole days from `self` to `today` (0 when `self` is not before today).
    pub fn age_days(&self, today: Date) -> u32 {
        u32::try_from((today.days() - self.days()).max(0)).unwrap_or(u32::MAX)
    }
}

fn fold_digits(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            other => other,
        })
        .collect()
}

const EN_MONTH: &str = "(jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)";
const FA_MONTH: &str = "(فروردین|اردیبهشت|خرداد|تیر|مرداد|شهریور|مهر|آبان|آذر|دی|بهمن|اسفند)";

fn rx(slot: &'static OnceLock<Option<Regex>>, pattern: String) -> Option<&'static Regex> {
    slot.get_or_init(|| Regex::new(&pattern).ok()).as_ref()
}

fn num<T: std::str::FromStr>(s: &str) -> Option<T> {
    s.parse().ok()
}

fn month_number(name: &str) -> u8 {
    match name.to_lowercase().get(..3).unwrap_or("") {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => 1,
    }
}

fn jalali_month(name: &str) -> u8 {
    const NAMES: [&str; 12] = [
        "فروردین",
        "اردیبهشت",
        "خرداد",
        "تیر",
        "مرداد",
        "شهریور",
        "مهر",
        "آبان",
        "آذر",
        "دی",
        "بهمن",
        "اسفند",
    ];
    NAMES
        .iter()
        .position(|n| *n == name)
        .map_or(1, |i| (i + 1) as u8)
}

/// Standard arithmetic Jalali -> Gregorian conversion (same algorithm as the Python port).
pub fn jalali_to_gregorian(jy: i32, jm: u8, jd: u8) -> Option<Date> {
    if !(1..=12).contains(&jm) || jd == 0 {
        return None;
    }
    let jy = i64::from(jy) - 979;
    let jm = i64::from(jm) - 1;
    let jd = i64::from(jd) - 1;
    const JM: [i64; 12] = [31, 31, 31, 31, 31, 31, 30, 30, 30, 30, 30, 29];
    let mut j_days = 365 * jy + (jy.div_euclid(33)) * 8 + (jy.rem_euclid(33) + 3) / 4;
    j_days += JM.iter().take(jm as usize).sum::<i64>() + jd;
    let mut g_days = j_days + 79;
    let mut gy = 1600 + 400 * g_days.div_euclid(146_097);
    g_days = g_days.rem_euclid(146_097);
    let mut leap = true;
    if g_days >= 36_525 {
        g_days -= 1;
        gy += 100 * (g_days / 36_524);
        g_days %= 36_524;
        if g_days >= 365 {
            g_days += 1;
        } else {
            leap = false;
        }
    }
    gy += 4 * (g_days / 1461);
    g_days %= 1461;
    if g_days >= 366 {
        leap = false;
        g_days -= 1;
        gy += g_days / 365;
        g_days %= 365;
    }
    let lens: [i64; 12] = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut gm = 0usize;
    while gm < 12 && g_days >= lens[gm] {
        g_days -= lens[gm];
        gm += 1;
    }
    Date::new(
        i32::try_from(gy).ok()?,
        u8::try_from(gm + 1).ok()?,
        u8::try_from(g_days + 1).ok()?,
    )
}

fn iso(t: &str) -> Option<Date> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    let c = rx(
        &R,
        r"(20\d{2}|19\d{2})[-/.](0?[1-9]|1[0-2])[-/.](3[01]|[12]\d|0?[1-9])".into(),
    )?
    .captures(t)?;
    Date::new(num(&c[1])?, num(&c[2])?, num(&c[3])?)
}

fn en_dmy(t: &str) -> Option<Date> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    let p = format!(
        r"(?i)\b(0?[1-9]|[12]\d|3[01])(?:st|nd|rd|th)?\s+{EN_MONTH}\.?,?\s+(20\d{{2}}|19\d{{2}})\b"
    );
    let c = rx(&R, p)?.captures(t)?;
    Date::new(num(&c[3])?, month_number(&c[2]), num(&c[1])?)
}

fn en_mdy(t: &str) -> Option<Date> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    let p = format!(
        r"(?i)\b{EN_MONTH}\.?\s+(0?[1-9]|[12]\d|3[01])(?:st|nd|rd|th)?,?\s+(20\d{{2}}|19\d{{2}})\b"
    );
    let c = rx(&R, p)?.captures(t)?;
    Date::new(num(&c[3])?, month_number(&c[1]), num(&c[2])?)
}

fn jalali_text(t: &str) -> Option<Date> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    let p = format!(r"(0?[1-9]|[12]\d|3[01])\s+{FA_MONTH}\s+(13\d{{2}}|14\d{{2}})");
    let c = rx(&R, p)?.captures(t)?;
    jalali_to_gregorian(num(&c[3])?, jalali_month(&c[2]), num(&c[1])?)
}

fn jalali_num(t: &str) -> Option<Date> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    let c = rx(
        &R,
        r"(13\d{2}|14\d{2})[/-](0?[1-9]|1[0-2])[/-](3[01]|[12]\d|0?[1-9])".into(),
    )?
    .captures(t)?;
    jalali_to_gregorian(num(&c[1])?, num(&c[2])?, num(&c[3])?)
}

/// First plausible publication date inside `text`. Dates after `today` are rejected.
pub fn parse_date(text: &str, today: Date) -> Option<Date> {
    let t = fold_digits(text);
    let found = iso(&t)
        .or_else(|| en_dmy(&t))
        .or_else(|| en_mdy(&t))
        .or_else(|| jalali_text(&t))
        .or_else(|| jalali_num(&t))?;
    (found <= today).then_some(found)
}

/// Date embedded in a URL path such as `/2026/03/14/slug` (day defaults to 1).
pub fn date_from_url(url: &str, today: Date) -> Option<Date> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    let path = format!("{}/", Url::parse(url).ok()?.path());
    let c = rx(
        &R,
        r"/(20\d{2})[/-](0?[1-9]|1[0-2])(?:[/-](0?[1-9]|[12]\d|3[01]))?(?:/|-|$)".into(),
    )?
    .captures(&path)?;
    let day = c.get(3).map_or(Some(1), |m| num(m.as_str()))?;
    let d = Date::new(num(&c[1])?, num(&c[2])?, day)?;
    (d <= today).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> Date {
        Date::new(2026, 12, 12).unwrap()
    }
    fn d(y: i32, m: u8, dd: u8) -> Date {
        Date::new(y, m, dd).unwrap()
    }

    #[test]
    fn rejects_invalid_dates() {
        assert!(Date::new(2026, 2, 29).is_none());
        assert!(Date::new(2024, 2, 29).is_some());
        assert!(Date::new(2026, 13, 1).is_none());
        assert!(Date::new(2026, 4, 31).is_none());
    }

    #[test]
    fn day_arithmetic() {
        assert_eq!(d(1970, 1, 1).days(), 0);
        assert_eq!(d(2000, 3, 1).days(), 11_017);
        assert_eq!(d(2026, 12, 2).age_days(today()), 10);
        assert_eq!(d(2027, 1, 1).age_days(today()), 0);
        assert_eq!(d(2025, 12, 12).age_days(today()), 365);
    }

    #[test]
    fn iso_and_english() {
        assert_eq!(
            parse_date("Published 2026-03-14T10:00Z", today()),
            Some(d(2026, 3, 14))
        );
        assert_eq!(
            parse_date("on 5th March, 2026", today()),
            Some(d(2026, 3, 5))
        );
        assert_eq!(parse_date("Sept 9, 2025", today()), Some(d(2025, 9, 9)));
        assert_eq!(parse_date("no date here", today()), None);
    }

    #[test]
    fn rejects_future() {
        assert_eq!(parse_date("2027-01-01", today()), None);
        assert_eq!(parse_date("2026-12-12", today()), Some(today()));
    }

    #[test]
    fn invalid_first_match_falls_through() {
        // ISO match 2026-02-30 is invalid, the English date after it is used.
        assert_eq!(
            parse_date("2026-02-30 then 3 Jan 2025", today()),
            Some(d(2025, 1, 3))
        );
    }

    #[test]
    fn jalali_known_values() {
        assert_eq!(jalali_to_gregorian(1403, 1, 1), Some(d(2024, 3, 20)));
        assert_eq!(jalali_to_gregorian(1400, 1, 1), Some(d(2021, 3, 21)));
        assert_eq!(parse_date("۱۴۰۴/۰۷/۱۵", today()), Some(d(2025, 10, 7)));
        assert_eq!(parse_date("۱۲ بهمن ۱۴۰۳", today()), Some(d(2025, 1, 31)));
        assert_eq!(jalali_to_gregorian(1403, 13, 1), None);
    }

    #[test]
    fn url_dates() {
        assert_eq!(
            date_from_url("https://x.example/2026/03/14/slug", today()),
            Some(d(2026, 3, 14))
        );
        assert_eq!(
            date_from_url("https://x.example/news/2025-07/a", today()),
            Some(d(2025, 7, 1))
        );
        assert_eq!(
            date_from_url("https://x.example/2027/01/01/a", today()),
            None
        );
        assert_eq!(date_from_url("https://x.example/about", today()), None);
        assert_eq!(date_from_url("not a url", today()), None);
    }
}
