//! CAL-15: FileMaker-compatible date and time calculation functions.
//!
//! Clean-room implementation of specification CAL-15 v1.3. Value model
//! (§2.1), text forms (§2.2), coercion (§2.3), arithmetic and comparisons
//! (§2.4), errors (§2.5) and the 18 functions (§2.6). [`eval`] is a minimal
//! expression evaluator used to run the spec's test vectors.

pub mod cal;
pub mod eval;
pub mod num;
pub mod text;

use cal::{DAY_MICROS, MAX_TS_MICROS};
pub use fmlocale::LocaleElements;
pub use num::Num;
use std::cmp::Ordering;
use text::TimeArg;

/// Error 500: invalid date or timestamp.
pub const ERR_DATE: u32 = 500;
/// Error 501: invalid time.
pub const ERR_TIME: u32 = 501;
/// Not an observed code: marks a behaviour CAL-15 does not specify
/// (division by zero, wrong function arity, unknown function).
pub const ERR_UNSPECIFIED: u32 = u32::MAX;

const SEC: i128 = 1_000_000;

/// The two locales of CAL-15 (§2.2.1). This enum stays closed so that
/// existing exhaustive matches keep compiling; any other locale is a
/// `&'static LocaleElements` (see [`AsLocale`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    FrFr,
    #[default]
    EnUs,
}

impl Locale {
    /// The LOC-01 elements of this file (the fr-FR / en-US presets).
    pub fn elements(self) -> &'static LocaleElements {
        match self {
            Locale::FrFr => fmlocale::fr_fr(),
            Locale::EnUs => fmlocale::en_us(),
        }
    }
    pub fn decimal_sep(self) -> char {
        self.elements().decimal_sep
    }
}

/// A file locale: anything that yields LOC-01 elements, which drive every
/// text form (LOC-01 §2.6). Implemented by [`Locale`] and by
/// `&'static LocaleElements` (a preset, or the result of
/// [`fmlocale::from_windows`] leaked with `Box::leak`).
pub trait AsLocale: Copy {
    fn elements(self) -> &'static LocaleElements;
    fn decimal_sep(self) -> char {
        self.elements().decimal_sep
    }
}

impl AsLocale for Locale {
    fn elements(self) -> &'static LocaleElements {
        Locale::elements(self)
    }
}

impl AsLocale for &'static LocaleElements {
    fn elements(self) -> &'static LocaleElements {
        self
    }
}

/// Evaluation context: file locale and current calendar year (for
/// two-digit and missing years). `L` defaults to [`Locale`]; use
/// `Ctx<&'static LocaleElements>` for any other locale.
#[derive(Debug, Clone, Copy)]
pub struct Ctx<L = Locale> {
    pub locale: L,
    pub current_year: i32,
}

/// A calculation value. The empty value is `Text("")` (§1: "Empty means
/// the empty text").
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(Num),
    /// Day serial plus the separator kept from parsed text (`None` = the
    /// locale's `Date.Sep`).
    Date {
        serial: i64,
        sep: Option<char>,
    },
    /// Signed microseconds plus the display flag: `twelve_hour` is set by
    /// an AM/PM text (12-hour flag) and by a time taken from a timestamp
    /// (timestamp-time flag); both are written as the time part of a
    /// timestamp (§2.1, §2.2.2 *Time of a timestamp*). `hour_only` marks
    /// an AM/PM text with no minutes (`1 PM`), written `h AM|PM`.
    Time {
        micros: i128,
        twelve_hour: bool,
        hour_only: bool,
    },
    /// Microseconds since 0001-01-01 00:00:00, plus the date separator
    /// kept from parsed text (`None` = the locale's `Date.Sep`, §2.2.3
    /// *Text → timestamp*).
    Timestamp(i128, Option<char>),
    Error(u32),
}

impl Value {
    pub fn empty() -> Value {
        Value::Text(String::new())
    }
    pub fn num(i: i128) -> Value {
        Value::Number(Num::from_int(i))
    }
    fn date(serial: i64) -> Value {
        if cal::in_range(serial) {
            Value::Date { serial, sep: None }
        } else {
            Value::Error(ERR_DATE)
        }
    }
    /// 🔸 The spec knows no longest time: past [`num::LIMIT`] seconds, 501.
    fn time(micros: i128) -> Value {
        if micros.abs() >= num::LIMIT / SEC {
            return Value::Error(ERR_TIME);
        }
        Value::Time {
            micros,
            twelve_hour: false,
            hour_only: false,
        }
    }
    fn timestamp(us: i128) -> Value {
        if (0..=MAX_TS_MICROS).contains(&us) {
            Value::Timestamp(us, None)
        } else {
            Value::Error(ERR_DATE)
        }
    }
    fn is_empty(&self) -> bool {
        matches!(self, Value::Text(t) if t.is_empty())
    }

    /// Text form in the file's locale (§2.2). Errors have no text form;
    /// callers handle them first (shown as `?`).
    pub fn to_text(&self, loc: impl AsLocale) -> String {
        match self {
            Value::Text(t) => t.clone(),
            Value::Number(n) => n.render(loc),
            Value::Date { serial, sep } => text::format_date(*serial, *sep, loc),
            Value::Time {
                micros,
                twelve_hour,
                hour_only,
            } => text::format_time_form(*micros, *twelve_hour, *hour_only, loc),
            Value::Timestamp(us, sep) => text::format_timestamp_sep(*us, *sep, loc),
            Value::Error(_) => "?".to_string(),
        }
    }

    /// Numeric value: day serial, seconds, or text → number (CAL-02,
    /// see [`Num::from_text`]); `None` for a non-numeric text.
    fn number(&self, loc: impl AsLocale) -> Option<Num> {
        match self {
            Value::Number(n) => Some(*n),
            Value::Date { serial, .. } => Some(Num::from_int(i128::from(*serial))),
            Value::Time { micros, .. } | Value::Timestamp(micros, _) => {
                Some(Num::from_micros(*micros))
            }
            Value::Text(t) => Num::from_text(t, loc),
            Value::Error(_) => None,
        }
    }
    /// As [`Value::number`], with non-numeric text and `""` as 0.
    fn number_or_zero(&self, loc: impl AsLocale) -> Num {
        self.number(loc).unwrap_or(Num::ZERO)
    }
}

fn first_error(args: &[&Value]) -> Option<Value> {
    args.iter()
        .find(|v| matches!(v, Value::Error(_)))
        .map(|v| (*v).clone())
}

// ------------------------------------------------------------- coercion

/// Where a date is expected (§2.3): `Ok(None)` = empty result.
pub fn as_date(v: &Value, ctx: &Ctx<impl AsLocale>) -> Result<Option<i64>, u32> {
    match v {
        Value::Error(e) => Err(*e),
        Value::Text(t) if t.is_empty() => Ok(None),
        Value::Date { serial, .. } => Ok(Some(*serial)),
        Value::Timestamp(us, _) => Ok(Some(us.div_euclid(DAY_MICROS) as i64 + 1)),
        Value::Number(n) => {
            let s = n.trunc();
            if (1..=i128::from(cal::MAX_SERIAL)).contains(&s) {
                Ok(Some(s as i64))
            } else {
                Err(ERR_DATE)
            }
        }
        Value::Text(t) => text::parse_date(t, ctx)
            .map(|(s, _)| Some(s))
            .ok_or(ERR_DATE),
        // 🔸 §2.3: `Day(Time(25;0;0))` is empty.
        Value::Time { .. } => Ok(None),
    }
}

/// Where a time is expected (§2.3), in microseconds: `Ok(None)` = empty.
pub fn as_time(v: &Value, ctx: &Ctx<impl AsLocale>) -> Result<Option<i128>, u32> {
    match v {
        Value::Error(e) => Err(*e),
        Value::Text(t) if t.is_empty() => Ok(None),
        Value::Time { micros, .. } => Ok(Some(*micros)),
        Value::Timestamp(us, _) => Ok(Some(us.rem_euclid(DAY_MICROS))),
        Value::Number(n) if n.out_of_range() => Err(ERR_TIME),
        Value::Number(n) => Ok(Some(n.to_micros())),
        Value::Text(t) => match text::parse_time_arg(t, ctx) {
            Some(TimeArg::Time(us, ..) | TimeArg::OfTimestamp(us)) => Ok(Some(us)),
            // 🔸 §2.2.2 text → time rule 6: observed for `Hour` only.
            Some(TimeArg::DateOnly) => Ok(Some(0)),
            None => Err(ERR_TIME),
        },
        // 🔸 §2.3: the seconds of its midnight timestamp.
        Value::Date { serial, .. } => Ok(Some(i128::from(*serial - 1) * DAY_MICROS)),
    }
}

fn date_result(r: Result<Option<i64>, u32>, f: impl Fn(i64) -> Value) -> Value {
    match r {
        Err(e) => Value::Error(e),
        Ok(None) => Value::empty(),
        Ok(Some(s)) => f(s),
    }
}

fn time_result(r: Result<Option<i128>, u32>, f: impl Fn(i128) -> Value) -> Value {
    match r {
        Err(e) => Value::Error(e),
        Ok(None) => Value::empty(),
        Ok(Some(t)) => f(t),
    }
}

// ------------------------------------------------------------ functions

/// Number of parameters of each supported function, `None` if unknown.
pub fn arity(name: &str) -> Option<usize> {
    Some(match name {
        "Date" | "Time" => 3,
        "Timestamp" | "WeekOfYearFiscal" => 2,
        "Day" | "DayName" | "DayOfWeek" | "DayOfYear" | "Month" | "MonthName" | "WeekOfYear"
        | "Year" | "Hour" | "Minute" | "Seconds" | "GetAsDate" | "GetAsTime" | "GetAsTimestamp"
        | "GetAsText" | "GetAsNumber" | "Char" => 1,
        _ => return None,
    })
}

pub const DAYS_FR: [&str; 7] = [
    "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
];
pub const DAYS_EN: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
pub const MONTHS_FR: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];
pub const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Calls one function with already-evaluated arguments. The caller has
/// checked the name and the arity with [`arity`].
pub fn call(name: &str, args: &[Value], ctx: &Ctx<impl AsLocale>) -> Value {
    if arity(name) != Some(args.len()) {
        return Value::Error(ERR_UNSPECIFIED);
    }
    let loc = ctx.locale;
    let a0 = args.first().cloned().unwrap_or_else(Value::empty);
    let date = |f: &dyn Fn(i64) -> i128| date_result(as_date(&a0, ctx), |s| Value::num(f(s)));
    let time = |f: &dyn Fn(i128) -> Value| time_result(as_time(&a0, ctx), f);
    match name {
        "Date" => fn_date(args, loc),
        "Time" => fn_time(args, loc),
        "Timestamp" => fn_timestamp(args, ctx),
        "Day" => date(&|s| i128::from(cal::ymd(s).2)),
        "Month" => date(&|s| i128::from(cal::ymd(s).1)),
        "Year" => date(&|s| i128::from(cal::ymd(s).0)),
        "DayOfWeek" => date(&|s| i128::from(cal::day_of_week(s))),
        "DayOfYear" => date(&|s| i128::from(cal::day_of_year(s))),
        "WeekOfYear" => date(&|s| i128::from(cal::week_of_year(s))),
        "DayName" => date_result(as_date(&a0, ctx), |s| {
            Value::Text(loc.elements().day_names[(cal::day_of_week(s) - 1) as usize].clone())
        }),
        "MonthName" => date_result(as_date(&a0, ctx), |s| {
            Value::Text(loc.elements().month_names[(cal::ymd(s).1 - 1) as usize].clone())
        }),
        "WeekOfYearFiscal" => {
            let a1 = args.get(1).cloned().unwrap_or_else(Value::empty);
            if let Some(e) = first_error(&[&a0, &a1]) {
                return e;
            }
            let start = a1.number_or_zero(loc).trunc().clamp(1, 7) as i64;
            date(&|s| i128::from(cal::week_of_year_fiscal(s, start)))
        }
        "Hour" => time(&|t| Value::num(t / (3600 * SEC))),
        "Minute" => time(&|t| Value::num(t.signum() * (t.abs() / (60 * SEC) % 60))),
        "Seconds" => {
            time(&|t| Value::Number(Num::from_micros(t.signum() * (t.abs() % (60 * SEC)))))
        }
        "GetAsDate" => match &a0 {
            Value::Time { .. } => Value::Error(ERR_DATE), // 🔸 §2.6
            Value::Date { .. } => a0.clone(),             // keeps its separator (§4, unobserved)
            Value::Text(t) if !t.is_empty() => match text::parse_date(t, ctx) {
                Some((serial, sep)) => Value::Date {
                    serial,
                    sep: (sep != loc.elements().date_sep).then_some(sep),
                },
                None => Value::Error(ERR_DATE),
            },
            _ => date_result(as_date(&a0, ctx), Value::date),
        },
        // The timestamp-time attribute (§2.1) shares the `twelve_hour` flag:
        // both are written as the time part of a timestamp.
        "GetAsTime" => match &a0 {
            Value::Time { .. } => a0.clone(), // keeps its flag (§4, unobserved)
            Value::Timestamp(us, _) => Value::Time {
                micros: us.rem_euclid(DAY_MICROS),
                twelve_hour: true,
                hour_only: false,
            },
            Value::Text(t) if !t.is_empty() => match text::parse_time_arg(t, ctx) {
                Some(TimeArg::Time(micros, twelve_hour, hour_only)) => Value::Time {
                    micros,
                    twelve_hour,
                    hour_only,
                },
                Some(TimeArg::OfTimestamp(micros)) => Value::Time {
                    micros,
                    twelve_hour: true,
                    hour_only: false,
                },
                Some(TimeArg::DateOnly) | None => Value::Error(ERR_TIME),
            },
            _ => time_result(as_time(&a0, ctx), Value::time),
        },
        "GetAsTimestamp" => match &a0 {
            Value::Error(_) => a0.clone(),
            Value::Text(t) if t.is_empty() => Value::empty(),
            Value::Text(t) => text::parse_timestamp_sep(t, ctx)
                .map_or(Value::Error(ERR_DATE), |(us, sep)| {
                    Value::Timestamp(us, (sep != loc.elements().date_sep).then_some(sep))
                }),
            Value::Timestamp(..) => a0.clone(),
            Value::Date { serial, .. } => Value::timestamp(i128::from(*serial - 1) * DAY_MICROS),
            Value::Time { micros, .. } => Value::timestamp(*micros),
            Value::Number(n) => Value::timestamp(n.to_micros()),
        },
        "GetAsText" => match &a0 {
            Value::Error(_) => a0.clone(),
            v => Value::Text(v.to_text(loc)),
        },
        "GetAsNumber" => match &a0 {
            Value::Error(_) => a0.clone(),
            v => v.number(loc).map_or_else(Value::empty, Value::Number),
        },
        // Outside CAL-15; needed by vector WS07 only.
        "Char" => Value::Text(
            char::from_u32(a0.number_or_zero(loc).trunc() as u32)
                .map_or_else(String::new, String::from),
        ),
        _ => Value::Error(ERR_UNSPECIFIED),
    }
}

fn fn_date(args: &[Value], loc: impl AsLocale) -> Value {
    let refs: Vec<&Value> = args.iter().collect();
    if let Some(e) = first_error(&refs) {
        return e;
    }
    // An empty or blank text argument is error 500 (rule 1).
    if args
        .iter()
        .any(|a| matches!(a, Value::Text(t) if text::is_blank(t)))
    {
        return Value::Error(ERR_DATE);
    }
    let n: Vec<i128> = args.iter().map(|a| a.number_or_zero(loc).trunc()).collect();
    let (month, day, year) = (n[0], n[1], n[2]);
    if year < 1 {
        return Value::Error(ERR_DATE);
    }
    let total = year * 12 + (month - 1);
    let (y, m) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    if !(1..=4000).contains(&y) {
        return Value::Error(ERR_DATE);
    }
    let r = i128::from(cal::serial(y as i64, m as i64, 1)) + day - 1;
    match i64::try_from(r) {
        Ok(r) => Value::date(r),
        Err(_) => Value::Error(ERR_DATE),
    }
}

fn fn_time(args: &[Value], loc: impl AsLocale) -> Value {
    let refs: Vec<&Value> = args.iter().collect();
    if let Some(e) = first_error(&refs) {
        return e;
    }
    let n: Vec<Num> = args.iter().map(|a| a.number_or_zero(loc)).collect();
    if n.iter().any(|x| x.out_of_range()) {
        return Value::Error(ERR_TIME);
    }
    let t = n[0]
        .times(Num::from_int(3600))
        .plus(n[1].times(Num::from_int(60)))
        .plus(n[2]);
    Value::time(t.to_micros())
}

fn fn_timestamp(args: &[Value], ctx: &Ctx<impl AsLocale>) -> Value {
    if let Some(e) = first_error(&[&args[0], &args[1]]) {
        return e;
    }
    // Rule 5: an empty time gives empty; an empty date then gives 500.
    if args[1].is_empty() {
        return Value::empty();
    }
    if args[0].is_empty() {
        return Value::Error(ERR_DATE);
    }
    match (as_date(&args[0], ctx), as_time(&args[1], ctx)) {
        (Err(e), _) | (_, Err(e)) => Value::Error(e),
        (Ok(Some(s)), Ok(Some(t))) => Value::timestamp(i128::from(s - 1) * DAY_MICROS + t),
        _ => Value::empty(),
    }
}

// ------------------------------------------------------------ operators

/// Binary operators of the evaluator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Concat,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

/// `date ± n` (§2.4 *Date ± number*).
fn date_plus(serial: i64, n: Num) -> Value {
    let r = Num::from_int(i128::from(serial)).plus(n);
    if r > Num::ZERO {
        match i64::try_from(r.floor()) {
            Ok(f) => Value::date(f),
            Err(_) => Value::Error(ERR_DATE),
        }
    } else {
        Value::Number(r)
    }
}

fn midnight(serial: i64) -> i128 {
    i128::from(serial - 1) * DAY_MICROS
}

/// Applies a binary operator (§2.4). Errors propagate, left first.
pub fn binary(op: Op, a: &Value, b: &Value, loc: impl AsLocale) -> Value {
    if let Some(e) = first_error(&[a, b]) {
        return e;
    }
    use Value::{Date, Number, Text, Time, Timestamp as Ts};
    let n = |v: &Value| v.number_or_zero(loc);
    let us = |v: &Value| n(v).to_micros();
    let numeric = |v: &Value| matches!(v, Number(_) | Text(_));
    let big = |v: &Value| matches!(v, Number(n) if n.out_of_range());
    if matches!(op, Op::Add | Op::Sub) && (big(a) || big(b)) {
        return Value::Error(match (a, b) {
            (Time { .. }, _) | (_, Time { .. }) => ERR_TIME,
            _ => ERR_DATE,
        });
    }
    match op {
        Op::Concat => Text(a.to_text(loc) + &b.to_text(loc)),
        Op::Add => match (a, b) {
            (Date { serial: d, .. }, Time { micros: t, .. })
            | (Time { micros: t, .. }, Date { serial: d, .. }) => {
                Value::timestamp(midnight(*d) + t)
            }
            (Date { serial, .. }, x) | (x, Date { serial, .. }) if numeric(x) => {
                date_plus(*serial, n(x))
            }
            (Time { micros: t, .. }, x) | (x, Time { micros: t, .. })
                if numeric(x) || matches!(x, Time { .. }) =>
            {
                Value::time(t + us(x))
            }
            (Ts(t, _), x) | (x, Ts(t, _)) if numeric(x) || matches!(x, Time { .. }) => {
                Value::timestamp(t + us(x))
            }
            _ => Number(n(a).plus(n(b))),
        },
        Op::Sub => match (a, b) {
            (Date { serial: d, .. }, Time { micros: t, .. }) => Value::timestamp(midnight(*d) - t),
            (Date { serial, .. }, x) if numeric(x) => date_plus(*serial, n(x).negated()),
            (Time { micros: t, .. }, x) if numeric(x) || matches!(x, Time { .. }) => {
                Value::time(t - us(x))
            }
            (Ts(t, _), Ts(u, _)) => Value::time(t - u),
            (Ts(t, _), Date { serial, .. }) => Value::time(t - midnight(*serial)),
            (Ts(t, _), x) if numeric(x) || matches!(x, Time { .. }) => Value::timestamp(t - us(x)),
            _ => Number(n(a).minus(n(b))),
        },
        Op::Mul => Number(n(a).times(n(b))),
        Op::Div => n(a)
            .divided(n(b))
            .map_or(Value::Error(ERR_UNSPECIFIED), Number),
        _ => compare(op, a, b, loc),
    }
}

/// Comparisons (§2.4 *Comparisons*); result 1 or 0.
fn compare(op: Op, a: &Value, b: &Value, loc: impl AsLocale) -> Value {
    let ord = ordering(a, b, loc);
    let r = match op {
        Op::Eq => ord == Ordering::Equal,
        Op::Ne => ord != Ordering::Equal,
        Op::Lt => ord == Ordering::Less,
        Op::Gt => ord == Ordering::Greater,
        Op::Le => ord != Ordering::Greater,
        _ => ord != Ordering::Less,
    };
    Value::num(i128::from(r))
}

/// The order of two non-error values that comparisons use (§2.4).
pub fn ordering(a: &Value, b: &Value, loc: impl AsLocale) -> Ordering {
    use Value::{Date, Text, Time, Timestamp as Ts};
    let secs = |v: &Value| match v {
        Date { serial, .. } => Num::from_micros(midnight(*serial)),
        v => v.number_or_zero(loc),
    };
    match (a, b) {
        (Text(_), _) | (_, Text(_)) => a.to_text(loc).cmp(&b.to_text(loc)),
        (Date { .. }, Time { .. } | Ts(..)) | (Time { .. } | Ts(..), Date { .. }) => {
            secs(a).cmp(&secs(b))
        }
        _ => a.number_or_zero(loc).cmp(&b.number_or_zero(loc)),
    }
}

/// Unary minus: the negated number (`-Date(…)` is a number, §2.4).
pub fn negate(v: &Value, loc: impl AsLocale) -> Value {
    match v {
        Value::Error(_) => v.clone(),
        v => Value::Number(v.number_or_zero(loc).negated()),
    }
}
