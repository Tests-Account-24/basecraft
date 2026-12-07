//! Numbers are CAL-02's ([`cal02::Number`]): exact decimals, the
//! inexact-operation model, `SetPrecision` ([`Precision`]), the text forms
//! and the range and division errors. This module is the glue calc needs
//! around it: constructors (plain text, machine numbers) and error codes.

use crate::error::{EvalError, code};
pub use cal02::{CalcError, Context as Precision, Decimal, Locale as NumLocale, Number as Num};
use std::cmp::Ordering;

/// The error of a failed CAL-02 operation (`?` with its code).
pub fn err(e: CalcError) -> EvalError {
    let what = match e {
        CalcError::DivisionByZero => "division by zero",
        CalcError::OutOfRange => "number out of range",
        _ => "undefined number",
    };
    EvalError::new(e.code(), what)
}

pub fn int(i: i64) -> Num {
    Num::from_i64(i)
}

/// Plain en-US number text (`-12.5`, `.5`, `1e-3`) as an exact number;
/// `None` for any other text or out of range.
pub fn parse(s: &str) -> Option<Num> {
    let b = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (m, e) = b.split_once(['e', 'E']).unwrap_or((b, "0"));
    let e = e.strip_prefix(['-', '+']).unwrap_or(e);
    let digits = |t: &str| t.bytes().all(|c| c.is_ascii_digit());
    let (i, f) = m.split_once('.').unwrap_or((m, ""));
    if i.len() + f.len() == 0 || !digits(i) || !digits(f) || e.is_empty() || !digits(e) {
        return None;
    }
    cal02::text_to_number(s, &cal02::Locale::EN_US)
        .ok()
        .flatten()
}

pub fn add(a: &Num, b: &Num) -> Result<Num, EvalError> {
    a.add(b).map_err(err)
}

pub fn sub(a: &Num, b: &Num) -> Result<Num, EvalError> {
    a.sub(b).map_err(err)
}

pub fn mul(a: &Num, b: &Num) -> Result<Num, EvalError> {
    a.mul(b).map_err(err)
}

pub fn div(a: &Num, b: &Num, p: &Precision) -> Result<Num, EvalError> {
    a.div(b, p).map_err(err)
}

pub fn sum<'a>(n: impl IntoIterator<Item = &'a Num>) -> Result<Num, EvalError> {
    n.into_iter().try_fold(int(0), |a, b| add(&a, b))
}

/// Numeric order (CAL-02 §2.9).
pub fn cmp(a: &Num, b: &Num) -> Ordering {
    a.compare(b)
}

/// The shown value as an exact number.
pub fn shown(n: &Num) -> Num {
    Num::exact(n.visible()).unwrap_or_else(|_| n.clone())
}

/// A result computed at a wider precision, back at `p`: rounded to
/// S = D + 2 decimals, shown with D.
pub fn finish(n: &Num, p: &Precision) -> Num {
    let d = p.text_decimals.max(16);
    Num::new_inexact(n.value().clone(), d, d + 2)
}

/// Mod: the sign of the divisor; `Mod ( x ; 0 )` is x (CAL-02 §2.2).
pub fn modulo(a: &Num, b: &Num) -> Result<Num, EvalError> {
    a.modulo(b).map_err(err)
}

/// Div: Floor ( a / b ) at `p`, Div ( -7 ; 2 ) = -4; error 15 for a zero
/// divisor (CAL-02 §2.2).
pub fn floor_div(a: &Num, b: &Num, p: &Precision) -> Result<Num, EvalError> {
    a.div_int(b, p).map_err(err)
}

/// The floor of the exact stored value, if it fits: no rounding to D, so a
/// time just below midnight stays on its day.
pub fn floor_stored(n: &Num) -> Option<i64> {
    Num::exact(n.value().floor()).ok()?.to_i64()
}

/// The shown value truncated to a whole number, if it fits.
pub fn to_i64(n: &Num) -> Option<i64> {
    shown(n).to_i64()
}

/// The decimal nearest `f` (shortest round-trip digits).
pub fn from_f64(f: f64) -> Option<Num> {
    f.is_finite().then(|| parse(&f.to_string())).flatten()
}

/// Plain decimal text: no exponent, leading 0 before the decimal point.
pub fn plain(d: &Decimal) -> String {
    if d.is_zero() {
        return "0".into();
    }
    let (digits, e) = d.digits();
    let sign = if d.is_negative() { "-" } else { "" };
    if e >= 0 {
        return format!("{sign}{digits}{}", "0".repeat(e as usize));
    }
    let frac = (-e) as usize;
    let digits = format!(
        "{}{digits}",
        "0".repeat((frac + 1).saturating_sub(digits.len()))
    );
    let (i, f) = digits.split_at(digits.len() - frac);
    format!("{sign}{i}.{f}")
}

/// A number as an en-US file shows it (CAL-02 §2.3): `.5`, `1.0E+9`.
pub fn format(n: &Num) -> String {
    n.to_text(&cal02::Locale::EN_US)
}

/// Integer argument helper: whole, non-negative, at most `max`.
pub fn whole(n: &Num, max: i64) -> Result<i64, EvalError> {
    let v = n.visible();
    match to_i64(n) {
        Some(i) if v.is_integer() && (0..=max).contains(&i) => Ok(i),
        _ => Err(EvalError::new(code::NUMBER_DOMAIN, "invalid argument")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Num {
        parse(s).unwrap()
    }

    #[test]
    fn glue() {
        assert_eq!(parse("1.2.3"), None);
        assert_eq!(parse("abc"), None);
        assert_eq!(format(&n("-0.05")), "-.05");
        assert_eq!(plain(n("-0.05").value()), "-0.05");
        assert_eq!(plain(n("1200").value()), "1200");
        assert_eq!(format(&modulo(&n("-7"), &n("3")).unwrap()), "2");
        assert_eq!(format(&modulo(&n("7"), &n("-3")).unwrap()), "-2");
        assert_eq!(format(&modulo(&n("5.5"), &n("2")).unwrap()), "1.5");
        let p = Precision::default();
        assert_eq!(format(&floor_div(&n("-7"), &n("3"), &p).unwrap()), "-3");
        assert_eq!(format(&floor_div(&n("7"), &n("-2"), &p).unwrap()), "-4");
        assert!(floor_div(&n("7"), &int(0), &p).is_err());
        // 1e-18 s before midnight: shown as 86400, still the first day.
        let t = Num::new_inexact(n("86399.999999999999999999").value().clone(), 16, 18);
        assert_eq!(format(&t), "86400");
        assert_eq!(floor_stored(&t), Some(86399));
        assert_eq!(crate::value::ts_date(&t), 1);
        assert_eq!(floor_stored(&n("-0.5")), Some(-1));
        assert_eq!(format(&from_f64(0.1).unwrap()), ".1");
    }
}
