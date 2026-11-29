//! Calculation values, coercions and text formatting.
//!
//! Dates are day numbers (1/1/0001 = 1); times are seconds (fractional and
//! negative allowed); timestamps are seconds since 1/1/0001 00:00:00.
//! Their behaviour (calendar, text forms both ways, coercions, arithmetic)
//! is the `cal15` crate's: [`to_cal`] and [`from_cal`] convert. Plain text
//! forms are those of an en-US file; a calculation in another file locale
//! shows its dates as [`Value::Shown`].

use crate::num::{self, Num};
use bigdecimal::{Signed, ToPrimitive, Zero};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(Num),
    Date(i64),
    Time(Num),
    Timestamp(Num),
    Container(Container),
    /// Text that JSONParse or JSONSetElement produced. It behaves as text;
    /// `state` is what JSONParsedState reports: -1 invalid, or the JSON type
    /// (1 string ... 6 null).
    Json {
        text: String,
        state: i64,
    },
    /// A date, time or timestamp shown in the form it was read in:
    /// FileMaker keeps a date's separator (`GetAsDate ( "1.15.2024" )`) and
    /// the 12-hour form of a time read with AM/PM or from a timestamp. It
    /// behaves as `value`; only its text differs. Calculations make it; the
    /// engine stores fields as [`Value::plain`].
    Shown {
        value: Box<Value>,
        text: String,
    },
}

/// A container value: a file name and its bytes, or a file stored by
/// reference (`path`, e.g. `imagewin:/C:/photo.jpg`, with no bytes).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Container {
    pub name: String,
    pub data: Vec<u8>,
    /// Path of a file stored by reference; empty for embedded data.
    pub path: String,
}

impl Value {
    pub fn empty() -> Value {
        Value::Text(String::new())
    }

    pub fn text(s: impl Into<String>) -> Value {
        Value::Text(s.into())
    }

    pub fn int(i: i64) -> Value {
        Value::Number(num::int(i))
    }

    pub fn num(n: Num) -> Value {
        Value::Number(num::fix(n))
    }

    pub fn bool(b: bool) -> Value {
        Value::int(b as i64)
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Value::Text(s) | Value::Json { text: s, .. } => s.is_empty(),
            Value::Container(c) => c.data.is_empty() && c.name.is_empty() && c.path.is_empty(),
            Value::Shown { value, .. } => value.is_empty(),
            _ => false,
        }
    }

    /// The value as FileMaker displays it in a calculation result.
    pub fn to_text(&self) -> String {
        match self {
            Value::Text(s) | Value::Json { text: s, .. } => s.clone(),
            Value::Number(n) => num::format(n),
            Value::Date(_) | Value::Time(_) | Value::Timestamp(_) => {
                to_cal(self).to_text(Locale::EnUs)
            }
            // GetAsText: the path of a reference, else the file name.
            Value::Container(c) if !c.path.is_empty() => c.path.clone(),
            Value::Container(c) => c.name.clone(),
            Value::Shown { text, .. } => text.clone(),
        }
    }

    /// Numeric interpretation; `None` when there is no number at all
    /// (empty text, text without digits, containers).
    pub fn to_num(&self) -> Option<Num> {
        match self {
            Value::Number(n) => Some(n.clone()),
            Value::Date(d) => Some(num::int(*d)),
            Value::Time(t) | Value::Timestamp(t) => Some(t.clone()),
            Value::Text(s) | Value::Json { text: s, .. } => text_to_num(s),
            Value::Container(_) => None,
            Value::Shown { value, .. } => value.to_num(),
        }
    }

    /// Numeric interpretation with empty treated as 0, as arithmetic does.
    pub fn num_or_zero(&self) -> Num {
        self.to_num().unwrap_or_else(|| num::int(0))
    }

    pub fn truth(&self) -> bool {
        match self {
            Value::Container(c) => !c.data.is_empty() || !c.name.is_empty() || !c.path.is_empty(),
            _ => self.to_num().is_some_and(|n| !n.is_zero()),
        }
    }

    /// Date interpretation (CAL-15 coercion, en-US text): the day number,
    /// `None` when empty or not a date.
    pub fn to_date(&self) -> Option<i64> {
        cal15::as_date(&to_cal(self), &cal_ctx(Locale::EnUs))
            .ok()
            .flatten()
    }

    /// The value without its shown form ([`Value::Shown`]).
    pub fn plain(self) -> Value {
        match self {
            Value::Shown { value, .. } => *value,
            v => v,
        }
    }

    /// [`Value::plain`] by reference.
    pub fn plain_ref(&self) -> &Value {
        match self {
            Value::Shown { value, .. } => value,
            v => v,
        }
    }
}

/// FileMaker's text-to-number rule: keep the digits (full-width ones too)
/// and the first decimal point, drop everything else; a minus sign or an
/// opening parenthesis before the first digit makes the number negative,
/// and `e` after a digit starts an exponent. GetAsNumber("abc12d3.4") =
/// 123.4, GetAsNumber("(5)") = -5, GetAsNumber("1e3") = 1000.
pub fn text_to_num(s: &str) -> Option<Num> {
    sci_text(s).or_else(|| gather_digits(s))
}

/// `1e3`, `-1.5E-2`, `.e3`: a number with one exponent and nothing else.
/// Otherwise an `e` is just another non-digit ("1e3e4" -> 134).
fn sci_text(s: &str) -> Option<Num> {
    let s = s.trim();
    let (m, e) = s.split_once(['e', 'E'])?;
    let e = e.strip_prefix('+').unwrap_or(e);
    let e_digits = e.strip_prefix('-').unwrap_or(e);
    let m_body = m.strip_prefix(['-', '+']).unwrap_or(m);
    let m_ok = !m_body.is_empty()
        && m_body.chars().all(|c| c.is_ascii_digit() || c == '.')
        && m_body.matches('.').count() <= 1;
    if !m_ok || e_digits.is_empty() || !e_digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut mb = format!("0{m_body}");
    if mb.ends_with('.') {
        mb.push('0');
    }
    num::parse(&format!(
        "{}{mb}e{e}",
        if m.starts_with('-') { "-" } else { "" }
    ))
}

fn gather_digits(s: &str) -> Option<Num> {
    let s: Vec<char> = s
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            c => c,
        })
        .collect();
    let mut out = String::new();
    let mut seen_digit = false;
    let mut seen_point = false;
    let mut neg = false;
    for c in s {
        if c.is_ascii_digit() {
            seen_digit = true;
            out.push(c);
        } else if c == '.' && !seen_point {
            seen_point = true;
            out.push('.');
        } else if (c == '-' || c == '(') && !seen_digit {
            neg = true;
        }
    }
    if !seen_digit {
        return None;
    }
    let n = num::parse(&format!("0{out}"))?;
    Some(if neg { -n } else { n })
}
// ---- dates and times: the cal15 bridge -----------------------------------

pub use cal15::Locale;

const DAY: i64 = 86400;

/// CAL-15 context of a calculation in file locale `loc`.
pub fn cal_ctx(loc: Locale) -> cal15::Ctx {
    cal15::Ctx {
        locale: loc,
        current_year: current_year(),
    }
}

fn current_year() -> i32 {
    // The wasm32-unknown-unknown target has no clock.
    if cfg!(target_arch = "wasm32") {
        return 2026;
    }
    match crate::functions::builtin_get("CurrentDate") {
        Some(Value::Date(d)) => civil(d).0 as i32,
        _ => 2026,
    }
}

// ponytail: cal15 numbers are i128 fixed-point; magnitudes are capped at
// 10^15 (far past any date or time) so its arithmetic cannot overflow.
const CAP: i128 = 1_000_000_000_000_000;

/// `n * 10^places`, truncated toward zero and capped at ±10^15 units.
fn scaled(n: &Num, places: u32) -> i128 {
    let (int, _) = num::shown(n)
        .with_scale_round(i64::from(places), bigdecimal::RoundingMode::Down)
        .into_bigint_and_exponent();
    let cap = CAP * 10i128.pow(places);
    int.to_i128()
        .unwrap_or(if int.is_negative() { -cap } else { cap })
        .clamp(-cap, cap)
}

/// Whole microseconds of `secs` seconds (CAL-15 precision).
pub fn micros(secs: &Num) -> i128 {
    scaled(secs, 6)
}

/// Seconds of `us` microseconds.
pub fn seconds(us: i128) -> Num {
    num::fix(Num::new(us.into(), 6))
}

/// A calc value as a cal15 value.
pub fn to_cal(v: &Value) -> cal15::Value {
    use cal15::Value as C;
    match v {
        Value::Text(s) | Value::Json { text: s, .. } => C::Text(s.clone()),
        Value::Number(n) => C::Number(cal15::Num(scaled(n, 12))),
        Value::Date(d) => C::Date {
            serial: *d,
            sep: None,
        },
        Value::Time(t) => C::Time {
            micros: micros(t),
            twelve_hour: false,
            hour_only: false,
        },
        Value::Timestamp(t) => C::Timestamp(micros(t), None),
        Value::Container(_) => C::Text(v.to_text()),
        // The shown form carries what cal15 keeps: a date's separator and
        // a time's 12-hour form.
        Value::Shown { value, text } => match to_cal(value) {
            C::Date { serial, .. } => C::Date {
                serial,
                sep: text
                    .chars()
                    .find(|c| !c.is_ascii_digit())
                    .filter(|c| *c != '/'),
            },
            C::Time { micros, .. } => C::Time {
                micros,
                twelve_hour: text.ends_with('M'),
                hour_only: text.ends_with('M') && !text.contains(':'),
            },
            c => c,
        },
    }
}

/// A cal15 result as a calc value, shown as file locale `loc` shows it.
pub fn from_cal(v: cal15::Value, loc: Locale) -> Result<Value, crate::EvalError> {
    use cal15::Value as C;
    let plain = match &v {
        C::Text(s) => return Ok(Value::Text(s.clone())),
        C::Number(n) => return Ok(Value::num(Num::new(n.0.into(), 12))),
        C::Error(code) => {
            let code = if *code == cal15::ERR_UNSPECIFIED {
                crate::error::code::GENERIC
            } else {
                *code
            };
            return Err(crate::EvalError::new(code, "invalid date or time"));
        }
        C::Date { serial, .. } => Value::Date(*serial),
        C::Time { micros, .. } => Value::Time(seconds(*micros)),
        C::Timestamp(us, _) => Value::Timestamp(seconds(*us)),
    };
    let text = v.to_text(loc);
    Ok(if text == plain.to_text() {
        plain
    } else {
        Value::Shown {
            value: Box::new(plain),
            text,
        }
    })
}

impl Value {
    /// A date, time or timestamp shown as file locale `loc` shows it;
    /// other values are returned as they are.
    pub fn localized(self, loc: Locale) -> Value {
        match self {
            Value::Date(_) | Value::Time(_) | Value::Timestamp(_) if loc != Locale::EnUs => {
                let c = to_cal(&self);
                from_cal(c, loc).unwrap_or(self)
            }
            v => v,
        }
    }
}

/// Day number of a date; months outside 1..12 and days outside the month
/// roll over.
pub fn day_number(year: i64, month: i64, day: i64) -> i64 {
    let y = year + (month - 1).div_euclid(12);
    let m = (month - 1).rem_euclid(12) + 1;
    cal15::cal::serial(y, m, 1) + day - 1
}

/// (year, month, day) of a day number.
pub fn civil(day: i64) -> (i64, i64, i64) {
    cal15::cal::ymd(day)
}

/// Sunday = 1 ... Saturday = 7.
pub fn day_of_week(day: i64) -> i64 {
    cal15::cal::day_of_week(day)
}

pub fn ts_date(t: &Num) -> i64 {
    num::floor_div(t, &num::int(DAY))
        .and_then(|d| d.to_i64())
        .unwrap_or(0)
        .saturating_add(1)
}

pub fn ts_time(t: &Num) -> Num {
    num::modulo(t, &num::int(DAY)).unwrap_or_default()
}

pub fn make_ts(day: i64, time: &Num) -> Num {
    num::fix(num::int((day - 1) * DAY) + time)
}

/// `H:MM:SS[.ffffff]`, as an en-US file shows a time.
pub fn format_time(t: &Num) -> String {
    Value::Time(t.clone()).to_text()
}

/// An en-US date text (`M/D/YYYY`).
pub fn parse_date(s: &str) -> Option<i64> {
    cal15::text::parse_date(s, &cal_ctx(Locale::EnUs)).map(|(d, _)| d)
}

/// An en-US time text, in seconds.
pub fn parse_time(s: &str) -> Option<Num> {
    cal15::text::parse_time(s, &cal_ctx(Locale::EnUs)).map(|(us, _)| seconds(us))
}

/// An en-US timestamp text, in seconds since 1/1/0001.
pub fn parse_timestamp(s: &str) -> Option<Num> {
    cal15::text::parse_timestamp(s, &cal_ctx(Locale::EnUs)).map(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_round_trip() {
        assert_eq!(day_number(1, 1, 1), 1);
        assert_eq!(civil(1), (1, 1, 1));
        assert_eq!(day_of_week(1), 2); // Monday
        for d in [1, 59, 60, 61, 365, 366, 730_000, 738_000, 1_460_000] {
            let (y, m, dd) = civil(d);
            assert_eq!(day_number(y, m, dd), d);
        }
        assert_eq!(Value::Date(day_number(2024, 1, 15)).to_text(), "1/15/2024");
        assert_eq!(day_number(2023, 13, 1), day_number(2024, 1, 1));
        assert_eq!(day_number(2024, 3, 0), day_number(2024, 2, 29));
    }

    #[test]
    fn parsing() {
        assert_eq!(parse_date("1/15/2024"), Some(day_number(2024, 1, 15)));
        assert_eq!(parse_date("2024-01-15"), None);
        assert_eq!(parse_date("1-15-2024"), Some(day_number(2024, 1, 15)));
        assert_eq!(parse_date("2/30/2024"), None);
        assert_eq!(parse_date("abc"), None);
        assert_eq!(parse_time("1:30 PM"), num::parse("48600"));
        assert_eq!(parse_time("12:00 AM"), num::parse("0"));
        assert_eq!(parse_time("10:00:01.5"), num::parse("36001.5"));
        assert_eq!(format_time(&num::parse("36001.5").unwrap()), "10:00:01.5");
        assert_eq!(format_time(&num::parse("-3600").unwrap()), "-1:00:00");
        assert_eq!(format_time(&num::parse("90000").unwrap()), "25:00:00");
        assert_eq!(text_to_num("abc12d3.4"), num::parse("123.4"));
        assert_eq!(text_to_num("-5"), num::parse("-5"));
        assert_eq!(text_to_num("abc"), None);
        assert_eq!(text_to_num(".5"), num::parse("0.5"));
        assert_eq!(text_to_num("1e3"), num::parse("1000"));
        assert_eq!(text_to_num("1e3e4"), num::parse("134"));
        assert_eq!(text_to_num("(5)"), num::parse("-5"));
        assert_eq!(text_to_num("１２"), num::parse("12"));
    }
}
