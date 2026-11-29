//! Text forms of dates, times and timestamps, both directions (§2.2).

use crate::cal::{self, DAY_MICROS, MAX_TS_MICROS};
use crate::{Ctx, Locale};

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

pub fn format_date(serial: i64, sep: Option<char>, loc: Locale) -> String {
    let (y, m, d) = cal::ymd(serial);
    let sep = sep.unwrap_or('/');
    match loc {
        Locale::FrFr => format!("{d:02}{sep}{m:02}{sep}{y:04}"),
        Locale::EnUs => format!("{m}{sep}{d}{sep}{y:04}"),
    }
}

/// `,ffffff` / `.ffffff` with trailing zeros removed, or "" when zero.
fn fraction(us: i128, loc: Locale) -> String {
    if us == 0 {
        return String::new();
    }
    let digits = format!("{us:06}");
    format!("{}{}", loc.decimal_sep(), digits.trim_end_matches('0'))
}

/// 12-hour form `h:MM[:SS[.f]] AM|PM`, `:SS` omitted when the seconds are 0.
fn twelve_hour(us_of_day: i128, loc: Locale) -> String {
    let h = us_of_day / (3600 * SEC);
    let mi = us_of_day / (60 * SEC) % 60;
    let s_us = us_of_day % (60 * SEC);
    let (h12, mark) = (
        if h % 12 == 0 { 12 } else { h % 12 },
        if h < 12 { "AM" } else { "PM" },
    );
    let mut out = format!("{h12}:{mi:02}");
    if s_us != 0 {
        out += &format!(":{:02}{}", s_us / SEC, fraction(s_us % SEC, loc));
    }
    out + " " + mark
}

/// Time of day as in a timestamp of the locale (§2.2.2, §2.2.3): fr-FR
/// `HH:MM[:SS[,f]]`, en-US `h:MM[:SS[.f]] AM|PM`, `:SS` omitted when 0.
fn time_of_day(tod: i128, loc: Locale) -> String {
    match loc {
        Locale::EnUs => twelve_hour(tod, loc),
        Locale::FrFr => {
            let (h, mi, s_us) = (tod / (3600 * SEC), tod / (60 * SEC) % 60, tod % (60 * SEC));
            let mut out = format!("{h:02}:{mi:02}");
            if s_us != 0 {
                out += &format!(":{:02}{}", s_us / SEC, fraction(s_us % SEC, loc));
            }
            out
        }
    }
}

/// `twelve` is the time's display flag (§2.1): the 12-hour flag of an
/// AM/PM text or the timestamp-time flag. Both are written as the time
/// part of a timestamp of the locale; in en-US that is the 12-hour form.
pub fn format_time(us: i128, twelve: bool, loc: Locale) -> String {
    if twelve && (0..DAY_MICROS).contains(&us) {
        return time_of_day(us, loc);
    }
    let sign = if us < 0 { "-" } else { "" };
    let a = us.abs();
    let (h, mi, s, f) = (a / (3600 * SEC), a / (60 * SEC) % 60, a / SEC % 60, a % SEC);
    let f = fraction(f, loc);
    match loc {
        Locale::FrFr => format!("{sign}{h:02}:{mi:02}:{s:02}{f}"),
        Locale::EnUs => format!("{sign}{h}:{mi:02}:{s:02}{f}"),
    }
}

/// As [`format_time`], plus the hour-only flag (§2.2.3): a whole hour of
/// the day is then written `h AM|PM` (`1 PM`, `12 AM`).
pub fn format_time_form(us: i128, twelve: bool, hour_only: bool, loc: Locale) -> String {
    let hour = 3600 * SEC;
    if twelve && hour_only && (0..DAY_MICROS).contains(&us) && us % hour == 0 {
        let h = us / hour;
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        return format!("{h12} {}", if h < 12 { "AM" } else { "PM" });
    }
    format_time(us, twelve, loc)
}

pub fn format_timestamp(us: i128, loc: Locale) -> String {
    format_timestamp_sep(us, None, loc)
}

/// As [`format_timestamp`], with the date separator kept from parsed text.
pub fn format_timestamp_sep(us: i128, sep: Option<char>, loc: Locale) -> String {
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
fn split_date<'a>(text: &'a str, ctx: &Ctx) -> Option<(i64, char, &'a str)> {
    let t = trim(text);
    let (t, rest) = match t.find(is_ws) {
        Some(i) => (&t[..i], trim(&t[i..])),
        None => (t, ""),
    };
    let sep = t.chars().find(|c| !c.is_ascii_digit())?;
    if !matches!(sep, '/' | '.' | '-') {
        return None;
    }
    let parts: Vec<&str> = t.split(sep).collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let (a, b) = (digits(parts[0])?, digits(parts[1])?);
    let (d, m) = match ctx.locale {
        Locale::FrFr => (a, b),
        Locale::EnUs => (b, a),
    };
    let y = match parts.get(2) {
        None => i128::from(ctx.current_year),
        Some(ys) => {
            let y = digits(ys)?;
            match ys.len() {
                1 | 2 => {
                    // Window [C-69, C+30] (rule 3).
                    let lo = i128::from(ctx.current_year) - 69;
                    lo + (y - lo).rem_euclid(100)
                }
                3 | 4 => y,
                _ => return None,
            }
        }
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
pub fn parse_date(text: &str, ctx: &Ctx) -> Option<(i64, char)> {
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

fn parse_time_text(text: &str, ctx: &Ctx) -> Option<TimeText> {
    let t = trim(text);
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r.trim_start_matches(' ')),
        None => (false, t),
    };
    // Optional AM/PM marker (en-US only).
    let (t, pm) = match ctx.locale {
        Locale::EnUs => {
            let up = t.to_ascii_uppercase();
            if let Some(r) = up.strip_suffix("AM") {
                (t[..r.len()].trim_end_matches(' '), Some(false))
            } else if let Some(r) = up.strip_suffix("PM") {
                (t[..r.len()].trim_end_matches(' '), Some(true))
            } else {
                (t, None)
            }
        }
        Locale::FrFr => (t, None),
    };
    let parts: Vec<&str> = t.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    let sep = ctx.locale.decimal_sep();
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
pub fn parse_time(text: &str, ctx: &Ctx) -> Option<(i128, bool)> {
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
pub fn parse_time_arg(text: &str, ctx: &Ctx) -> Option<TimeArg> {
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
pub fn parse_timestamp(text: &str, ctx: &Ctx) -> Option<i128> {
    parse_timestamp_sep(text, ctx).map(|(us, _)| us)
}

/// As [`parse_timestamp`], plus the date's separator (`/` for a time
/// alone).
pub fn parse_timestamp_sep(text: &str, ctx: &Ctx) -> Option<(i128, char)> {
    // An hour-only time (`1 PM`) is not accepted in a timestamp (§2.2.3).
    let time = |t: &str| parse_time_text(t, ctx).filter(|t| !t.hour_only);
    let (us, sep) = if let Some(t) = time(text) {
        // A time alone: that time on 01/01/0001.
        (t.micros, '/')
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
