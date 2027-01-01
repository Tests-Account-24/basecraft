//! Calculation values, coercions and text formatting.
//!
//! Dates are day numbers (1/1/0001 = 1); times are seconds (fractional and
//! negative allowed); timestamps are seconds since 1/1/0001 00:00:00.
//! Their behaviour (calendar, text forms both ways, coercions, arithmetic)
//! is the `cal15` crate's: [`to_cal`] and [`from_cal`] convert. Plain text
//! forms are those of an en-US file; a calculation in another file locale
//! shows its dates as [`Value::Shown`].

use crate::num::{self, Num};
use std::cell::Cell;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(Num),
    Date(i64),
    Time(Num),
    Timestamp(Num),
    Container(Container),
    /// CAL-11 styled text: `text` is its characters, `runs` their formats
    /// (cal01's). It behaves as text; GetAsCSS / GetAsSVG and the Text*
    /// functions read the runs.
    Styled {
        text: String,
        runs: Vec<cal01::Run>,
    },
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
    /// The picture FileMaker keeps to show a file that is not one itself (a
    /// PDF, a TIFF…); empty otherwise. Only for drawing and its size.
    pub preview: Vec<u8>,
    /// Path of a file stored by reference; empty for embedded data.
    pub path: String,
    /// `GetAsText` of a file kept in open external storage (REC-08 §2.6,
    /// `remote:…`); empty otherwise.
    pub remote: String,
}

impl Container {
    /// What to draw: the preview if there is one, else the content.
    pub fn picture(&self) -> &[u8] {
        match &self.preview[..] {
            [] => &self.data,
            p => p,
        }
    }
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
        Value::Number(n)
    }

    pub fn bool(b: bool) -> Value {
        Value::int(b as i64)
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Value::Text(s) | Value::Json { text: s, .. } | Value::Styled { text: s, .. } => {
                s.is_empty()
            }
            Value::Container(c) => c.data.is_empty() && c.name.is_empty() && c.path.is_empty(),
            Value::Shown { value, .. } => value.is_empty(),
            _ => false,
        }
    }

    /// The value as FileMaker displays it in a calculation result.
    pub fn to_text(&self) -> String {
        match self {
            Value::Text(s) | Value::Json { text: s, .. } | Value::Styled { text: s, .. } => {
                s.clone()
            }
            Value::Number(n) => n.to_text(&cal02_locale(current_locale())),
            Value::Date(_) | Value::Time(_) | Value::Timestamp(_) => {
                to_cal(self).to_text(fmlocale::en_us())
            }
            // GetAsText: the path of a reference, else the file name.
            Value::Container(c) if !c.path.is_empty() => c.path.clone(),
            Value::Container(c) if !c.remote.is_empty() => c.remote.clone(),
            Value::Container(c) => c.name.clone(),
            Value::Shown { text, .. } => text.clone(),
        }
    }

    /// Numeric interpretation (CAL-02 §2.4, text in the locale of the
    /// running calculation); `Ok(None)` when there is no number at all
    /// (empty text, text without digits, containers), an error for a text
    /// out of range.
    pub fn try_num(&self) -> Result<Option<Num>, crate::EvalError> {
        Ok(match self {
            Value::Number(n) => Some(n.clone()),
            Value::Date(d) => Some(num::int(*d)),
            Value::Time(t) | Value::Timestamp(t) => Some(t.clone()),
            Value::Text(s) | Value::Json { text: s, .. } | Value::Styled { text: s, .. } => {
                cal02::text_to_number(s, &cal02_locale(current_locale())).map_err(num::err)?
            }
            Value::Container(_) => None,
            Value::Shown { value, .. } => return value.try_num(),
        })
    }

    /// [`Value::try_num`], a text out of range counting as no number.
    pub fn to_num(&self) -> Option<Num> {
        self.try_num().ok().flatten()
    }

    /// Numeric interpretation with empty treated as 0, as arithmetic does.
    pub fn num_or_zero(&self) -> Num {
        self.to_num().unwrap_or_else(|| num::int(0))
    }

    /// Boolean conversion (CAL-02 §2.8): a stored number that is not zero
    /// (1/10^17 is true); a container when it holds something.
    pub fn truth(&self) -> bool {
        match self {
            Value::Container(c) => !c.data.is_empty() || !c.name.is_empty() || !c.path.is_empty(),
            _ => self.to_num().is_some_and(|n| !n.is_zero()),
        }
    }

    /// Date interpretation (CAL-15 coercion, en-US text): the day number,
    /// `None` when empty or not a date.
    pub fn to_date(&self) -> Option<i64> {
        cal15::as_date(&to_cal(self), &cal_ctx(fmlocale::en_us()))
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

/// Text → number in an en-US file (CAL-02 §2.4); `None` when empty, without
/// a digit, or out of range. Calculations read text in the file locale
/// ([`Value::to_num`]).
pub fn text_to_num(s: &str) -> Option<Num> {
    cal02::text_to_number(s, &cal02::Locale::EN_US)
        .ok()
        .flatten()
}

// ---- dates and times: the cal15 bridge -----------------------------------

/// A file locale: its LOC-01 elements. They drive the text forms of
/// numbers (`Num.Decimal`, CAL-02) and of dates and times (CAL-15).
pub type Locale = &'static fmlocale::LocaleElements;

/// The nearest LOC-01 preset of a file's language number (24 French, 25
/// German, 31 Japanese, any other en-US).
// A file's own names, quarters and long-date separators replace the
// preset's when it holds them (`engine::format::elements`, LAY-03 v1.5
// §2.11); the rest of a file's elements are still the preset's.
pub fn preset(language: u32) -> Locale {
    match language {
        24 => fmlocale::fr_fr(),
        25 => fmlocale::de_de(),
        31 => fmlocale::ja_jp(),
        _ => fmlocale::en_us(),
    }
}

/// The parts of a locale CAL-02 reads.
pub fn cal02_locale(loc: Locale) -> cal02::Locale {
    cal02::Locale {
        decimal: loc.decimal_sep,
        month_first: loc.date_order == fmlocale::DateOrder::Mdy,
    }
}

thread_local! {
    /// File locale of the calculation running on this thread (`None`:
    /// en-US): number ↔ text conversions of [`Value`] follow it.
    static CURRENT: Cell<Option<Locale>> = const { Cell::new(None) };
}

/// The locale stored formulas are written in.
pub use fmlocale::en_us;

/// The file locale of the running calculation (en-US outside one).
pub fn current_locale() -> Locale {
    CURRENT.with(Cell::get).unwrap_or_else(fmlocale::en_us)
}

/// While alive, [`current_locale`] is the given locale ([`crate::Evaluator`]
/// holds one); dropping it restores the previous one.
#[derive(Debug)]
pub struct LocaleScope(Option<Locale>);

impl LocaleScope {
    pub fn enter(loc: Locale) -> Self {
        LocaleScope(CURRENT.with(|c| c.replace(Some(loc))))
    }
}

impl Drop for LocaleScope {
    fn drop(&mut self) {
        CURRENT.with(|c| c.set(self.0));
    }
}

const DAY: i64 = 86400;

/// CAL-15 context of a calculation in file locale `loc`.
pub fn cal_ctx(loc: Locale) -> cal15::Ctx<Locale> {
    cal15::Ctx {
        locale: loc,
        current_year: current_year(),
    }
}

pub(crate) fn current_year() -> i32 {
    match crate::functions::builtin_get("CurrentDate") {
        Some(Value::Date(d)) => civil(d).0 as i32,
        _ => 2026,
    }
}

// ponytail: cal15 numbers are i128 fixed-point; magnitudes are capped at
// 10^22, where it refuses them ([`cal15::num::LIMIT`]).
const CAP: i128 = cal15::num::LIMIT / 1_000_000_000_000;

/// `n * 10^places`, truncated toward zero and capped at ±10^22 units.
fn scaled(n: &Num, places: u32) -> i128 {
    let cap = CAP * 10i128.pow(places);
    let v = n.visible().trunc(i64::from(places));
    let (digits, e) = v.digits();
    let shift = e + i64::from(places);
    let units = if digits.len() as i64 + shift > 40 {
        None
    } else {
        digits
            .parse::<i128>()
            .ok()
            .and_then(|d| d.checked_mul(10i128.checked_pow(shift as u32)?))
    };
    let units = units.unwrap_or(cap);
    (if v.is_negative() { -units } else { units }).clamp(-cap, cap)
}

/// `units * 10^-places` as an exact number.
fn unscaled(units: i128, places: u32) -> Num {
    num::parse(&format!("{units}e-{places}")).unwrap_or_else(|| num::int(0))
}

/// Whole microseconds of `secs` seconds (CAL-15 precision).
pub fn micros(secs: &Num) -> i128 {
    scaled(secs, 6)
}

/// Seconds of `us` microseconds.
pub fn seconds(us: i128) -> Num {
    unscaled(us, 6)
}

/// A calc value as a cal15 value.
pub fn to_cal(v: &Value) -> cal15::Value {
    use cal15::Value as C;
    match v {
        Value::Text(s) | Value::Json { text: s, .. } | Value::Styled { text: s, .. } => {
            C::Text(s.clone())
        }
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
        // Neither a date nor an error (CAL-02 §2.10, CT08).
        Value::Container(_) => C::empty(),
        // The shown form carries what cal15 keeps: a date's separator and
        // a time's 12-hour form.
        Value::Shown { value, text } => match to_cal(value) {
            C::Date { serial, .. } => C::Date {
                serial,
                sep: other_sep(text),
            },
            // 12-hour, or the time of a timestamp (written without its
            // seconds in fr-FR: `01:30`).
            C::Time { micros, .. } => {
                let l = current_locale();
                let marked = [&l.am, &l.pm]
                    .iter()
                    .any(|m| !m.is_empty() && text.ends_with(m.as_str()));
                let seps = text.matches(l.time_sep).count();
                C::Time {
                    micros,
                    twelve_hour: marked || seps == 1,
                    hour_only: marked && seps == 0,
                }
            }
            C::Timestamp(us, _) => C::Timestamp(us, other_sep(text)),
            c => c,
        },
    }
}

/// The separator of a shown date when it is not the file locale's.
fn other_sep(text: &str) -> Option<char> {
    text.chars()
        .find(|c| !c.is_ascii_digit())
        .filter(|c| *c != current_locale().date_sep)
}

/// A cal15 result as a calc value, shown as file locale `loc` shows it.
pub fn from_cal(v: cal15::Value, loc: Locale) -> Result<Value, crate::EvalError> {
    use cal15::Value as C;
    let plain = match &v {
        C::Text(s) => return Ok(Value::Text(s.clone())),
        C::Number(n) => return Ok(Value::num(unscaled(n.0, 12))),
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
            Value::Date(_) | Value::Time(_) | Value::Timestamp(_) if *loc != *fmlocale::en_us() => {
                let c = to_cal(&self);
                from_cal(c, loc).unwrap_or(self)
            }
            v => v,
        }
    }
}

impl Value {
    /// A number shown as file locale `loc` writes it (`1,5` with a decimal
    /// comma), for a result leaving the calculation; other values are
    /// returned as they are.
    pub fn number_shown(self, loc: Locale) -> Value {
        match &self {
            Value::Number(n) if loc.decimal_sep != '.' => {
                let text = n.to_text(&cal02_locale(loc));
                if text.contains(loc.decimal_sep) {
                    return Value::Shown {
                        value: Box::new(self),
                        text,
                    };
                }
                self
            }
            _ => self,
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

/// Exact: ⌊t / DAY⌋ = ⌊⌊t⌋ / DAY⌋ for a whole DAY.
pub fn ts_date(t: &Num) -> i64 {
    num::floor_stored(t)
        .map_or(0, |s| s.div_euclid(DAY))
        .saturating_add(1)
}

pub fn ts_time(t: &Num) -> Num {
    num::modulo(t, &num::int(DAY)).unwrap_or_else(|_| num::int(0))
}

pub fn make_ts(day: i64, time: &Num) -> Num {
    num::add(&num::int((day - 1) * DAY), time).unwrap_or_else(|_| time.clone())
}

/// `H:MM:SS[.ffffff]`, as an en-US file shows a time.
pub fn format_time(t: &Num) -> String {
    Value::Time(t.clone()).to_text()
}

/// An en-US date text (`M/D/YYYY`).
pub fn parse_date(s: &str) -> Option<i64> {
    cal15::text::parse_date(s, &cal_ctx(fmlocale::en_us())).map(|(d, _)| d)
}

/// An en-US time text, in seconds.
pub fn parse_time(s: &str) -> Option<Num> {
    cal15::text::parse_time(s, &cal_ctx(fmlocale::en_us())).map(|(us, _)| seconds(us))
}

/// An en-US timestamp text, in seconds since 1/1/0001.
pub fn parse_timestamp(s: &str) -> Option<Num> {
    cal15::text::parse_timestamp(s, &cal_ctx(fmlocale::en_us())).map(seconds)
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
