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

pub fn format_time(us: i128, twelve: bool, loc: Locale) -> String {
    if twelve && (0..DAY_MICROS).contains(&us) {
        return twelve_hour(us, loc);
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

pub fn format_timestamp(us: i128, loc: Locale) -> String {
    let serial = us.div_euclid(DAY_MICROS) as i64 + 1;
    let tod = us.rem_euclid(DAY_MICROS);
    let date = format_date(serial, None, loc);
    match loc {
        Locale::EnUs => format!("{date} {}", twelve_hour(tod, loc)),
        Locale::FrFr => {
            let (h, mi, s_us) = (tod / (3600 * SEC), tod / (60 * SEC) % 60, tod % (60 * SEC));
            let mut out = format!("{date} {h:02}:{mi:02}");
            if s_us != 0 {
                out += &format!(":{:02}{}", s_us / SEC, fraction(s_us % SEC, loc));
            }
            out
        }
    }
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

/// Text → date. Returns (serial, separator). `None` means error 500.
pub fn parse_date(text: &str, ctx: &Ctx) -> Option<(i64, char)> {
    let t = trim(text);
    // Rule 6: anything after the first whitespace (a time) is ignored.
    let t = t.split(is_ws).next().unwrap_or("");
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
    Some((cal::serial(y, m, d), sep))
}

/// Text → time in microseconds, plus the 12-hour flag. `None` means 501.
pub fn parse_time(text: &str, ctx: &Ctx) -> Option<(i128, bool)> {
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
    let mut frac_us = 0i128;
    let mut comps = [0i128; 3];
    for (i, p) in parts.iter().enumerate() {
        let p = if i == 2 {
            match p.split_once(ctx.locale.decimal_sep()) {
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
        comps[i] = digits(p)?;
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
    Some((if neg { -total } else { total }, pm.is_some()))
}

/// Text → timestamp in microseconds. `None` means error 500.
pub fn parse_timestamp(text: &str, ctx: &Ctx) -> Option<i128> {
    let t = trim(text);
    let us = if let Some((us, _)) = parse_time(t, ctx) {
        // A time alone: that time on 01/01/0001.
        us
    } else {
        let (d, rest) = match t.find(is_ws) {
            Some(i) => (&t[..i], trim(&t[i..])),
            None => (t, ""),
        };
        let (serial, _) = parse_date(d, ctx)?;
        let tod = if rest.is_empty() {
            0
        } else {
            let (us, _) = parse_time(rest, ctx)?;
            if !(0..DAY_MICROS).contains(&us) {
                return None;
            }
            us
        };
        i128::from(serial - 1) * DAY_MICROS + tod
    };
    (0..=MAX_TS_MICROS).contains(&us).then_some(us)
}
