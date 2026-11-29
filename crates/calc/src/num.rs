//! Numbers are CAL-02's ([`cal02::Number`]): exact decimals, the
//! inexact-operation model, `SetPrecision` ([`Precision`]), the text forms
//! and the range and division errors. This module is the glue calc needs
//! around it: constructors (plain text, machine numbers), error codes, and
//! the functions CAL-02 does not specify (Ln, rounding, Floor, Div's
//! floor), built on CAL-02's public operations.

use crate::error::{EvalError, code};
pub use cal02::{CalcError, Context as Precision, Decimal, Number as Num};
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

/// An exact number; `None` out of range.
fn exact(d: Decimal) -> Option<Num> {
    Num::exact(d).ok()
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

/// `d` as the result of an inexact operation: shown and compared with
/// `text_decimals` decimals (CAL-02 §2.2).
pub fn inexact(d: Decimal, text_decimals: u32) -> Option<Num> {
    let places = (-d.digits().1).max(0) as u32;
    let keep = Precision {
        op_decimals: places,
        text_decimals,
    };
    exact(d)?.div(&int(1), &keep).ok()
}

/// The result of an inexact function computed exactly enough: rounded to
/// the precision's decimals, inexact.
pub fn finish(d: &Decimal, p: &Precision) -> Option<Num> {
    inexact(d.round(i64::from(p.op_decimals)), p.text_decimals)
}

/// A wider precision for intermediate results.
pub fn wider(p: &Precision, extra: u32) -> Precision {
    Precision {
        op_decimals: p.op_decimals + extra,
        text_decimals: p.text_decimals + extra,
    }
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

/// Rounded half away from zero to `places` decimals, exact.
pub fn round(n: &Num, places: i64) -> Num {
    exact(n.value().round(places)).unwrap_or_else(|| n.clone())
}

/// The shown value truncated toward zero to `places` decimals, exact.
pub fn trunc(n: &Num, places: i64) -> Num {
    exact(n.visible().trunc(places)).unwrap_or_else(|| n.clone())
}

fn floor_dec(d: &Decimal) -> Decimal {
    let t = d.trunc(0);
    if d.is_negative() && t != *d {
        t.sub(&Decimal::from_i64(1))
    } else {
        t
    }
}

/// Floor of the shown value.
pub fn floor(n: &Num) -> Num {
    exact(floor_dec(&n.visible())).unwrap_or_else(|| n.clone())
}

/// Ceiling of the shown value.
pub fn ceil(n: &Num) -> Num {
    exact(floor_dec(&n.visible().neg()).neg()).unwrap_or_else(|| n.clone())
}

/// floor(a / b) of the shown values, exact; error 15 for a zero divisor.
pub fn floor_div(a: &Num, b: &Num) -> Result<Num, EvalError> {
    let (a, b) = (shown(a), shown(b));
    let q = a.div_int(&b).map_err(err)?;
    let r = sub(&a, &mul(&b, &q)?)?;
    if !r.is_zero() && r.value().is_negative() != b.value().is_negative() {
        sub(&q, &int(1))
    } else {
        Ok(q)
    }
}

/// FileMaker Mod: the result has the sign of the divisor; `Mod(x; 0)` is x.
pub fn modulo(a: &Num, b: &Num) -> Result<Num, EvalError> {
    if b.is_zero() {
        return Ok(a.clone());
    }
    sub(a, &mul(b, &floor_div(a, b)?)?)
}

/// The shown value truncated to a whole number, if it fits.
pub fn to_i64(n: &Num) -> Option<i64> {
    plain(&n.visible().trunc(0)).parse().ok()
}

/// The nearest f64.
// ponytail: FileMaker's trigonometry differs from this conversion plus the
// platform libm in the last digit for about 1 argument in 5 (oracle:
// Sin ( Pi / 6 ) = .4999999999999999 where we get .5); no simple decimal
// -> double rule reproduces all of them.
pub fn to_f64(n: &Num) -> f64 {
    plain(n.value()).parse().unwrap_or(f64::NAN)
}

/// The exact binary value of `f` to 20 significant digits.
fn f64_decimal(f: f64) -> Option<Decimal> {
    f.is_finite()
        .then(|| parse(&format!("{f:.19e}")))
        .flatten()
        .map(|n| n.value().clone())
}

/// A double result (trigonometry) as an inexact number: at the default
/// precision its 20 significant digits cut to the stored decimals
/// (Sin ( 1 ) is .841470984807896504 in FileMaker), else rounded.
pub fn from_f64(f: f64, p: &Precision) -> Option<Num> {
    let d = f64_decimal(f)?;
    let places = i64::from(p.op_decimals);
    let d = if *p == Precision::default() {
        d.trunc(places)
    } else {
        d.round(places)
    };
    inexact(d, p.text_decimals)
}

/// `f` rounded to `places` decimals, exact.
pub fn rounded_f64(f: f64, places: i64) -> Option<Num> {
    exact(f64_decimal(f)?.round(places))
}

/// ln(x) for x > 0 to `w` decimals (not CAL-02): x = m · 10^k with m in
/// [1, 10), ln m by Newton's method on CAL-02's Exp.
fn ln_dec(x: &Decimal, w: u32) -> Option<Decimal> {
    let near = |m: &Decimal| -> Option<Decimal> {
        let ctx = Precision {
            op_decimals: w,
            text_decimals: w,
        };
        let one = Decimal::from_i64(1);
        let mut y = f64_decimal(to_f64(&exact(m.clone())?).ln())?.round(17);
        for _ in 0..40 {
            let e = exact(y.neg())?.exp(&ctx).ok()?;
            let delta = m.mul(e.value()).sub(&one).round(i64::from(w));
            y = y.add(&delta);
            let (d, e) = delta.digits();
            if delta.is_zero() || d.len() as i64 + e < 3 - i64::from(w) {
                return Some(y);
            }
        }
        Some(y)
    };
    if x.is_negative() || x.is_zero() {
        return None;
    }
    let (digits, e) = x.digits();
    let k = digits.len() as i64 - 1 + e;
    let m = parse(&format!("{digits}e-{}", digits.len() - 1))?;
    let r = near(m.value())?;
    if k == 0 {
        return Some(r);
    }
    Some(r.add(&near(&Decimal::from_i64(10))?.mul(&Decimal::from_i64(k))))
}

/// Ln: inexact; `None` for x <= 0.
pub fn ln(x: &Num, p: &Precision) -> Option<Num> {
    finish(&ln_dec(x.value(), p.op_decimals + 10)?, p)
}

/// log_base(x): inexact; `None` for x <= 0.
pub fn log(x: &Num, base: i64, p: &Precision) -> Option<Num> {
    let w = p.op_decimals + 10;
    let l = exact(ln_dec(x.value(), w)?)?;
    let b = exact(ln_dec(&Decimal::from_i64(base), w)?)?;
    l.div(&b, p).ok()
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
        let p = Precision::default();
        assert_eq!(parse("1.2.3"), None);
        assert_eq!(parse("abc"), None);
        assert_eq!(format(&n("-0.05")), "-.05");
        assert_eq!(plain(n("-0.05").value()), "-0.05");
        assert_eq!(plain(n("1200").value()), "1200");
        assert_eq!(format(&modulo(&n("-7"), &n("3")).unwrap()), "2");
        assert_eq!(format(&modulo(&n("7"), &n("-3")).unwrap()), "-2");
        assert_eq!(format(&modulo(&n("5.5"), &n("2")).unwrap()), "1.5");
        assert_eq!(format(&floor_div(&n("-7"), &n("3")).unwrap()), "-3");
        assert_eq!(format(&floor(&n("-1.5"))), "-2");
        assert_eq!(format(&ceil(&n("-1.5"))), "-1");
        assert_eq!(format(&ceil(&n("1.2"))), "2");
        assert_eq!(format(&ln(&n("1"), &p).unwrap()), "0");
        assert_eq!(format(&ln(&n("10"), &p).unwrap()), "2.3025850929940457");
        assert_eq!(format(&log(&n("1000"), 10, &p).unwrap()), "3");
        let third = inexact(n("0.333333333333333333").value().clone(), 16).unwrap();
        assert_eq!(format(&third), ".3333333333333333");
        assert_eq!(format(&mul(&third, &int(3)).unwrap()), "1");
        assert_eq!(
            format(&from_f64(1f64.sin(), &p).unwrap()),
            ".8414709848078965"
        );
    }
}
