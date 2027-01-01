//! Text forms of dates, times and timestamps, both directions (§2.2).

use crate::cal::{self, DAY_MICROS, MAX_TS_MICROS};
use crate::{AsLocale, Ctx};
use fmlocale::DateOrder;

const SEC: i128 = 1_000_000;

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn trim(s: &str) -> &str {
    s.trim_matches(is_ws)
}

/// Empty, or only spaces, tabs and returns.
pub fn is_blank(s: &str) -> bool {
    trim(s).is_empty()
}

// ---------------------------------------------------------------- output
//
// Every form is driven by the locale elements (LOC-01 §2.6).

/// A number zero-padded to `width` digits when `pad` is set.
fn padded(n: impl std::fmt::Display, pad: bool, width: usize) -> String {
    if pad {
        format!("{n:0width$}")
    } else {
        n.to_string()
    }
}

/// Date in `Date.DateOrderName` order, with `sep` (or `Date.Sep`), day
/// and month padded by `0d`/`0m`, a 4-digit padded year when `YYyy`.
/// 🔸 `YYyy` false (not observed) writes the year unpadded.
pub fn format_date(serial: i64, sep: Option<char>, loc: impl AsLocale) -> String {
    let e = loc.elements();
    // LAY-03 v1.13 V70: with no date order a date's text is empty.
    if e.no_dates {
        return String::new();
    }
    let (y, m, d) = cal::ymd(serial);
    let sep = sep.unwrap_or(e.date_sep);
    let (d, m, y) = (
        padded(d, e.pad_day, 2),
        padded(m, e.pad_month, 2),
        padded(y, e.four_digit_year, 4),
    );
    match e.date_order {
        DateOrder::Dmy => format!("{d}{sep}{m}{sep}{y}"),
        DateOrder::Mdy => format!("{m}{sep}{d}{sep}{y}"),
        DateOrder::Ymd => format!("{y}{sep}{m}{sep}{d}"),
    }
}

/// `,ffffff` / `.ffffff` with trailing zeros removed, or "" when zero.
fn fraction(us: i128, loc: impl AsLocale) -> String {
    if us == 0 {
        return String::new();
    }
    let digits = format!("{us:06}");
    format!("{}{}", loc.decimal_sep(), digits.trim_end_matches('0'))
}

/// `(12-hour hour, marker)` for an hour of the day; the marker keeps its
/// leading space (`" PM"`).
fn twelve(h: i128, loc: impl AsLocale) -> (i128, &'static str) {
    let e = loc.elements();
    (
        if h % 12 == 0 { 12 } else { h % 12 },
        if h < 12 { &e.am } else { &e.pm },
    )
}

/// Time of day as the time part of a timestamp (LOC-01 §2.6): hour padded
/// by `0h`, `Time.Sep`, `:SS` omitted when 0; with `Time.12h` the 12-hour
/// hour and the marker after the time. 🔸 `0h` with 12-hour time (not
/// observed) pads the 12-hour hour.
fn time_of_day(tod: i128, loc: impl AsLocale) -> String {
    let e = loc.elements();
    let (h, mi, s_us) = (tod / (3600 * SEC), tod / (60 * SEC) % 60, tod % (60 * SEC));
    let ts = e.time_sep;
    let (h, mark) = if e.twelve_hour {
        twelve(h, loc)
    } else {
        (h, "")
    };
    let mut out = format!("{}{ts}{mi:02}", padded(h, e.pad_hour, 2));
    if s_us != 0 {
        out += &format!("{ts}{:02}{}", s_us / SEC, fraction(s_us % SEC, loc));
    }
    out + mark
}

/// `twelve` is the time's display flag (§2.1): the 12-hour flag of an
/// AM/PM text or the timestamp-time flag. Both are written as the time
/// part of a timestamp of the locale (12-hour only when `Time.12h`).
pub fn format_time(us: i128, twelve: bool, loc: impl AsLocale) -> String {
    if twelve && (0..DAY_MICROS).contains(&us) {
        return time_of_day(us, loc);
    }
    let e = loc.elements();
    let ts = e.time_sep;
    let sign = if us < 0 { "-" } else { "" };
    let a = us.abs();
    let (h, mi, s, f) = (a / (3600 * SEC), a / (60 * SEC) % 60, a / SEC % 60, a % SEC);
    let f = fraction(f, loc);
    let h = padded(h, e.pad_hour, 2);
    format!("{sign}{h}{ts}{mi:02}{ts}{s:02}{f}")
}

/// As [`format_time`], plus the hour-only flag (§2.2.3): with `Time.12h`
/// a whole hour of the day is then written `h AM|PM` (`1 PM`, `12 AM`).
pub fn format_time_form(
    us: i128,
    twelve_flag: bool,
    hour_only: bool,
    loc: impl AsLocale,
) -> String {
    let hour = 3600 * SEC;
    if twelve_flag
        && hour_only
        && loc.elements().twelve_hour
        && (0..DAY_MICROS).contains(&us)
        && us % hour == 0
    {
        let (h12, mark) = twelve(us / hour, loc);
        return format!("{h12}{mark}");
    }
    format_time(us, twelve_flag, loc)
}

pub fn format_timestamp(us: i128, loc: impl AsLocale) -> String {
    format_timestamp_sep(us, None, loc)
}

/// As [`format_timestamp`], with the date separator kept from parsed text.
pub fn format_timestamp_sep(us: i128, sep: Option<char>, loc: impl AsLocale) -> String {
    let serial = us.div_euclid(DAY_MICROS) as i64 + 1;
    let tod = us.rem_euclid(DAY_MICROS);
    format!(
        "{} {}",
        format_date(serial, sep, loc),
        time_of_day(tod, loc)
    )
}

// ----------------------------------------------------------------- input

fn digits(s: &str) -> Option<i128> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.bytes().try_fold(0i128, |v, b| {
        v.checked_mul(10)?.checked_add(i128::from(b - b'0'))
    })
}

/// Splits `date[WS rest]` into the date (serial, separator) and the
/// trimmed rest, which may be empty.
fn split_date<'a>(text: &'a str, ctx: &Ctx<impl AsLocale>) -> Option<(i64, char, &'a str)> {
    let t = trim(text);
    let (t, rest) = match t.find(is_ws) {
        Some(i) => (&t[..i], trim(&t[i..])),
        None => (t, ""),
    };
    let e = ctx.locale.elements();
    // LAY-03 v1.13 V70: a file with no date order reads no date.
    if e.no_dates {
        return None;
    }
    let sep = t.chars().find(|c| !c.is_ascii_digit())?;
    // `Date.Sep`, and `/`, `-`, `.` but not `Time.Sep` (LOC-01 §2.6 🔸,
    // fr-custom refuses `.`). 🔸 Where they are the same (fi-FI: `4.3.2026
    // 13.04.05`) a date is still read as it is written.
    if sep != e.date_sep && (!matches!(sep, '/' | '.' | '-') || sep == e.time_sep) {
        return None;
    }
    let parts: Vec<&str> = t.split(sep).collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let year = |ys: &str| -> Option<i128> {
        let y = digits(ys)?;
        match ys.len() {
            1 | 2 => {
                // Window [C-69, C+30] (rule 3).
                let lo = i128::from(ctx.current_year) - 69;
                Some(lo + (y - lo).rem_euclid(100))
            }
            3 | 4 => Some(y),
            _ => None,
        }
    };
    let current = i128::from(ctx.current_year);
    let (a, b) = (parts[0], parts[1]);
    // A missing year is the current year (rule 4); 🔸 in YMD the two
    // parts are then month and day.
    let (y, m, d) = match (e.date_order, parts.get(2)) {
        (DateOrder::Dmy, c) => (
            c.map_or(Some(current), |c| year(c))?,
            digits(b)?,
            digits(a)?,
        ),
        (DateOrder::Mdy, c) => (
            c.map_or(Some(current), |c| year(c))?,
            digits(a)?,
            digits(b)?,
        ),
        (DateOrder::Ymd, Some(c)) => (year(a)?, digits(b)?, digits(c)?),
        (DateOrder::Ymd, None) => (current, digits(a)?, digits(b)?),
    };
    if !(1..=4000).contains(&y) || !(1..=12).contains(&m) {
        return None;
    }
    let (y, m, d) = (y as i64, m as i64, i64::try_from(d).ok()?);
    if d < 1 || d > cal::days_in_month(y, m) {
        return None;
    }
    Some((cal::serial(y, m, d), sep, rest))
}

/// Text → date. Returns (serial, separator). `None` means error 500.
pub fn parse_date(text: &str, ctx: &Ctx<impl AsLocale>) -> Option<(i64, char)> {
    let (serial, sep, rest) = split_date(text, ctx)?;
    // Rule 6: a time after the date is ignored, anything else is an error.
    if !rest.is_empty() && parse_time(rest, ctx).is_none() {
        return None;
    }
    Some((serial, sep))
}

/// A parsed time text.
struct TimeText {
    micros: i128,
    /// Had an AM/PM marker.
    twelve_hour: bool,
    /// Had an AM/PM marker and no minutes (`1 PM`).
    hour_only: bool,
}

/// `t` without a trailing AM/PM `marker` (case-insensitive, its leading
/// space optional) and the spaces before it. `None` for an empty marker.
fn strip_marker<'a>(t: &'a str, marker: &str) -> Option<&'a str> {
    let m = marker.trim_start_matches(' ');
    let n = m.chars().count();
    if n == 0 {
        return None;
    }
    let cut = t.char_indices().rev().nth(n - 1)?.0;
    (t[cut..].to_lowercase() == m.to_lowercase()).then(|| t[..cut].trim_end_matches(' '))
}

fn parse_time_text(text: &str, ctx: &Ctx<impl AsLocale>) -> Option<TimeText> {
    let t = trim(text);
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r.trim_start_matches(' ')),
        None => (false, t),
    };
    let e = ctx.locale.elements();
    let sep = e.decimal_sep;
    // 🔸 LOC-01 §2.7: when `Time.Sep` is the decimal separator, no time
    // text is accepted.
    if e.time_sep == sep {
        return None;
    }
    // Optional AM/PM marker: the file's `amStr`/`pmStr` at the end.
    let (t, pm) = if let Some(r) = strip_marker(t, &e.am) {
        (r, Some(false))
    } else if let Some(r) = strip_marker(t, &e.pm) {
        (r, Some(true))
    } else {
        (t, None)
    };
    let parts: Vec<&str> = t.split(e.time_sep).collect();
    if parts.len() > 3 {
        return None;
    }
    // A lone decimal number is seconds (rule 1).
    let lone_decimal = parts.len() == 1 && pm.is_none() && t.contains(sep);
    let mut frac_us = 0i128;
    let mut comps = [0i128; 3];
    for (i, p) in parts.iter().enumerate() {
        let p = if i == 2 || lone_decimal {
            match p.split_once(sep) {
                Some((s, f)) => {
                    let f6: String = f.chars().chain("000000".chars()).take(6).collect();
                    digits(f)?;
                    frac_us = digits(&f6)?;
                    s
                }
                None => p,
            }
        } else {
            p
        };
        comps[if lone_decimal { 2 } else { i }] = digits(p)?;
    }
    let [mut h, m, s] = comps;
    if let Some(pm) = pm {
        if neg || h > 12 {
            return None;
        }
        h = match (h, pm) {
            (12, false) => 0,
            (12, true) => 12,
            (h, true) => h + 12,
            (h, false) => h,
        };
    }
    let total = h
        .checked_mul(3600)?
        .checked_add(m.checked_mul(60)?)?
        .checked_add(s)?
        .checked_mul(SEC)?
        .checked_add(frac_us)?;
    Some(TimeText {
        micros: if neg { -total } else { total },
        twelve_hour: pm.is_some(),
        hour_only: pm.is_some() && parts.len() == 1,
    })
}

/// Text → time in microseconds, plus the 12-hour flag. `None` means 501.
pub fn parse_time(text: &str, ctx: &Ctx<impl AsLocale>) -> Option<(i128, bool)> {
    parse_time_text(text, ctx).map(|t| (t.micros, t.twelve_hour))
}

/// A text where a time is expected (§2.2.2, text → time rules 5 and 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeArg {
    /// A time text: microseconds, 12-hour flag, hour-only flag.
    Time(i128, bool, bool),
    /// A date + time text: the time of day of that timestamp.
    OfTimestamp(i128),
    /// A date-only text.
    DateOnly,
}

/// Parses a text where a time is expected. `None` means error 501.
pub fn parse_time_arg(text: &str, ctx: &Ctx<impl AsLocale>) -> Option<TimeArg> {
    if let Some(t) = parse_time_text(text, ctx) {
        return Some(TimeArg::Time(t.micros, t.twelve_hour, t.hour_only));
    }
    let (_, _, rest) = split_date(text, ctx)?;
    if rest.is_empty() {
        return Some(TimeArg::DateOnly);
    }
    parse_timestamp(text, ctx).map(|us| TimeArg::OfTimestamp(us.rem_euclid(DAY_MICROS)))
}

/// Text → timestamp in microseconds. `None` means error 500.
pub fn parse_timestamp(text: &str, ctx: &Ctx<impl AsLocale>) -> Option<i128> {
    parse_timestamp_sep(text, ctx).map(|(us, _)| us)
}

/// As [`parse_timestamp`], plus the date's separator (the locale's for a
/// time alone).
pub fn parse_timestamp_sep(text: &str, ctx: &Ctx<impl AsLocale>) -> Option<(i128, char)> {
    // An hour-only time (`1 PM`) is not accepted in a timestamp (§2.2.3).
    let time = |t: &str| parse_time_text(t, ctx).filter(|t| !t.hour_only);
    let (us, sep) = if let Some(t) = time(text) {
        // A time alone: that time on 01/01/0001.
        (t.micros, ctx.locale.elements().date_sep)
    } else {
        let (serial, sep, rest) = split_date(text, ctx)?;
        let tod = if rest.is_empty() {
            0
        } else {
            let us = time(rest)?.micros;
            if !(0..DAY_MICROS).contains(&us) {
                return None;
            }
            us
        };
        (i128::from(serial - 1) * DAY_MICROS + tod, sep)
    };
    (0..=MAX_TS_MICROS).contains(&us).then_some((us, sep))
}
