//! CAL-02 — types and conversions of the calculation engine.
//!
//! - [`Number`]: exact decimal arithmetic, the D/S precision model of
//!   inexact operations and `SetPrecision` ([`Context`]), the decimal and
//!   double transcendental families, number → text and text → number;
//! - [`Value`]: the value types, their conversions (§2.10), boolean
//!   conversion (§2.8), comparisons (§2.9) and the operators' implicit
//!   conversions (§2.5).
//!
//! Dates, times, timestamps and containers are **minimal stand-ins** (CAL-15,
//! REC-08): just enough to run the CAL-02 vectors.

mod biguint;
mod decimal;
mod fold;
mod number;
pub mod standin;

pub use decimal::Decimal;
pub use fold::base_letter;
pub use number::{Context, Number, decimal_to_text, text_to_number};

use std::cmp::Ordering;

/// The parts of a file locale that CAL-02 needs (LOC-01).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locale {
    /// `Num.Decimal`: the decimal separator of numbers, literals and texts.
    pub decimal: char,
    /// Stand-in for the date/time text forms (CAL-15): `false` is the fr-FR
    /// form (`DD/MM/YYYY`, 24-hour), `true` the en-US one (`M/D/YYYY`,
    /// 12-hour timestamps).
    pub month_first: bool,
}

impl Locale {
    pub const FR_FR: Locale = Locale {
        decimal: ',',
        month_first: false,
    };
    pub const EN_US: Locale = Locale {
        decimal: '.',
        month_first: true,
    };
}

/// An evaluation error: the result is `?` and `EvaluationError` gives [`code`](CalcError::code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcError {
    /// `?` with error code 0 (an out-of-range text, §2.1; undefined results).
    Undefined,
    /// Error 14 "Out of range".
    OutOfRange,
    /// Error 15 "Can't divide by zero".
    DivisionByZero,
    /// Any other code (500, 1218, …).
    Code(u32),
}

impl CalcError {
    pub fn code(self) -> u32 {
        match self {
            CalcError::Undefined => 0,
            CalcError::OutOfRange => 14,
            CalcError::DivisionByZero => 15,
            CalcError::Code(c) => c,
        }
    }
}

/// A calculation value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    /// A number; `None` is the empty result of a numeric operation (`"" + ""`,
    /// `GetAsNumber("abc")`).
    Number(Option<Number>),
    /// Stand-in: the day number (CAL-15 §2.1).
    Date(i64),
    /// Stand-in: signed seconds.
    Time(Number),
    /// Stand-in: seconds since 0001-01-01 00:00:00.
    Timestamp(Number),
    /// Stand-in: a container with its file name and bytes.
    Container {
        name: String,
        data: Vec<u8>,
    },
}

impl Value {
    pub fn number(n: Number) -> Self {
        Value::Number(Some(n))
    }

    pub fn boolean(b: bool) -> Self {
        Value::number(Number::from_i64(i64::from(b)))
    }

    /// `IsEmpty`.
    pub fn is_empty(&self) -> bool {
        matches!(self, Value::Number(None)) || matches!(self, Value::Text(t) if t.is_empty())
    }

    fn is_numeric(&self) -> bool {
        matches!(
            self,
            Value::Number(_) | Value::Date(_) | Value::Time(_) | Value::Timestamp(_)
        )
    }

    /// `GetAsText` and every number → text conversion (§2.3, §2.10).
    pub fn to_text(&self, locale: &Locale) -> String {
        match self {
            Value::Text(t) => t.clone(),
            Value::Number(None) => String::new(),
            Value::Number(Some(n)) => n.to_text(locale),
            Value::Date(d) => standin::date_text(*d, locale),
            Value::Time(t) => standin::time_text(t.value(), locale),
            Value::Timestamp(t) => standin::timestamp_text(t.value(), locale),
            Value::Container { name, .. } => name.clone(),
        }
    }

    /// `GetAsNumber` and every implicit conversion to a number (§2.4, §2.10).
    /// `Ok(None)` is empty.
    pub fn to_number(&self, locale: &Locale) -> Result<Option<Number>, CalcError> {
        Ok(match self {
            Value::Text(t) => return text_to_number(t, locale),
            Value::Number(n) => n.clone(),
            Value::Date(d) => Some(Number::from_i64(*d)),
            Value::Time(t) | Value::Timestamp(t) => Some(t.clone()),
            Value::Container { .. } => Some(Number::zero()),
        })
    }

    /// Boolean conversion (§2.8): true when the value converts to a non-zero
    /// number. The stored value is tested, before any rounding to D (§2.2).
    pub fn to_boolean(&self, locale: &Locale) -> Result<bool, CalcError> {
        Ok(self.to_number(locale)?.is_some_and(|n| !n.is_zero()))
    }
}

/// Text comparison (§2.9): case and accents ignored, nothing else. This is
/// the operators' own key, not the index key: no field's index language
/// changes it.
///
/// Each character is lower-cased and an accented letter folded to its base
/// letter ([`base_letter`]), a combining accent left out; the sequences are
/// then compared by code point. 🔸 Only `é` was observed: `й` is `и` by
/// the same rule, `ł` and `đ`, which have no accent, are letters of their
/// own. v1.5:
/// no expansion — æ, œ and ß are letters of their own, each just after
/// every `a`, `o`, `s` + letter (`ae` < `æ` < `b`, `st` < `ß` < `t`): the
/// key of such a letter is its base letter with a rank above any other.
pub fn compare_text(a: &str, b: &str) -> Ordering {
    fn fold(c: char) -> impl Iterator<Item = (char, bool)> {
        c.to_lowercase()
            .filter(|c| !('\u{300}'..='\u{36F}').contains(c))
            .map(|c| match base_letter(c) {
                'æ' => ('a', true),
                'œ' => ('o', true),
                'ß' => ('s', true),
                c => (c, false),
            })
    }
    a.chars().flat_map(fold).cmp(b.chars().flat_map(fold))
}

/// Comparison of two values (§2.9): numeric when both are numeric (empty
/// numbers count as 0), text comparison as soon as one is not.
pub fn compare(a: &Value, b: &Value, locale: &Locale) -> Result<Ordering, CalcError> {
    if a.is_numeric() && b.is_numeric() {
        let n = |v: &Value| v.to_number(locale).map(|n| n.unwrap_or_else(Number::zero));
        return Ok(n(a)?.compare(&n(b)?));
    }
    Ok(compare_text(&a.to_text(locale), &b.to_text(locale)))
}

/// The arithmetic operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArithOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

/// A binary arithmetic operator with the implicit conversions of §2.5: each
/// operand becomes a number, one that converts to empty counts as 0, and the
/// result is empty only when every operand is empty (`"" + ""`; but
/// `"abc" * "abc"` = 0).
///
/// Stand-in: date, time and timestamp operands are taken as their numbers
/// and the result is a number (the typed rules are CAL-15 §2.4).
pub fn arithmetic(
    a: &Value,
    op: ArithOp,
    b: &Value,
    ctx: &Context,
    locale: &Locale,
) -> Result<Value, CalcError> {
    let (x, y) = (a.to_number(locale)?, b.to_number(locale)?);
    if a.is_empty() && b.is_empty() {
        return Ok(Value::Number(None));
    }
    let (x, y) = (
        x.unwrap_or_else(Number::zero),
        y.unwrap_or_else(Number::zero),
    );
    let r = match op {
        ArithOp::Add => x.add(&y),
        ArithOp::Sub => x.sub(&y),
        ArithOp::Mul => x.mul(&y),
        ArithOp::Div => x.div(&y, ctx),
        ArithOp::Pow => x.pow(&y, ctx),
    }?;
    Ok(Value::number(r))
}

/// Unary minus (§2.5): empty stays empty, any other operand that converts to
/// empty counts as 0 (`-"abc"` = 0).
pub fn negate(a: &Value, locale: &Locale) -> Result<Value, CalcError> {
    if a.is_empty() {
        return Ok(Value::Number(None));
    }
    let n = a.to_number(locale)?.unwrap_or_else(Number::zero);
    Ok(Value::number(n.neg()))
}

/// `&` (§2.5): both operands as text.
pub fn concat(a: &Value, b: &Value, locale: &Locale) -> Value {
    Value::Text(a.to_text(locale) + &b.to_text(locale))
}
