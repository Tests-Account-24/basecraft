//! Number functions. Arithmetic, Sqrt, Exp, Pi, `^` and the precision
//! model are CAL-02's ([`cal02::Number`]); the other functions are built
//! on its operations.

use super::{int, number};
use crate::error::{EvalError, code};
use crate::eval::{Evaluator, R};
use crate::num::{self, Num, Precision};
use crate::value::Value;

fn bad(what: &str) -> EvalError {
    EvalError::new(code::NUMBER_DOMAIN, format!("{what}: invalid argument"))
}

/// Applies `f` to the first argument; empty input gives empty, text without
/// a number counts as 0 (Abs ( "x" ) = 0).
fn on_num(a: &[Value], f: impl FnOnce(Num) -> Option<Num>, what: &str) -> R {
    if a[0].is_empty() {
        return Ok(Value::empty());
    }
    f(a[0].num_or_zero())
        .map(Value::num)
        .ok_or_else(|| bad(what))
}

/// As [`on_num`] for a CAL-02 operation, with its error.
fn on_num02(a: &[Value], f: impl FnOnce(Num) -> Result<Num, cal02::CalcError>) -> R {
    if a[0].is_empty() {
        return Ok(Value::empty());
    }
    f(a[0].num_or_zero()).map(Value::num).map_err(num::err)
}

pub fn abs(_: &mut Evaluator, a: &[Value]) -> R {
    on_num(a, |n| Some(n.abs()), "Abs")
}

pub fn sign(_: &mut Evaluator, a: &[Value]) -> R {
    on_num(
        a,
        |n| {
            Some(num::int(match (n.is_zero(), n.value().is_negative()) {
                (true, _) => 0,
                (_, true) => -1,
                _ => 1,
            }))
        },
        "Sign",
    )
}

pub fn int_(_: &mut Evaluator, a: &[Value]) -> R {
    on_num(a, |n| Some(num::trunc(&n, 0)), "Int")
}

pub fn floor(_: &mut Evaluator, a: &[Value]) -> R {
    on_num(a, |n| Some(num::floor(&n)), "Floor")
}

pub fn ceiling(_: &mut Evaluator, a: &[Value]) -> R {
    on_num(a, |n| Some(num::ceil(&n)), "Ceiling")
}

/// An inexact number stays inexact: Round ( 1/3 ; 17 ) * 3 = 1.
pub fn round(_: &mut Evaluator, a: &[Value]) -> R {
    let p = int(a, 1)?.clamp(-400, 400);
    on_num(
        a,
        |n| match n.inexact_decimals() {
            Some(t) => num::inexact(n.value().round(p), t),
            None => Some(num::round(&n, p)),
        },
        "Round",
    )
}

/// Works on the shown value: Truncate ( 1/3 ; 20 ) = .3333333333333333.
pub fn truncate(_: &mut Evaluator, a: &[Value]) -> R {
    let p = int(a, 1)?.clamp(-400, 400);
    on_num(a, |n| Some(num::trunc(&n, p)), "Truncate")
}

fn divide_by_zero() -> EvalError {
    num::err(cal02::CalcError::DivisionByZero)
}

/// Mod ( n ; 0 ) is n, but an empty divisor is a division by zero.
pub fn modulo(_: &mut Evaluator, a: &[Value]) -> R {
    if a[1].is_empty() {
        return Err(divide_by_zero());
    }
    Ok(Value::num(num::modulo(&number(a, 0), &number(a, 1))?))
}

pub fn div(_: &mut Evaluator, a: &[Value]) -> R {
    let d = number(a, 1);
    if a[0].is_empty() {
        return Ok(Value::empty());
    }
    num::floor_div(&number(a, 0), &d).map(Value::num)
}

pub fn sqrt(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.sqrt(&p))
}

pub fn exp(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.exp(&p))
}

pub fn ln(ev: &mut Evaluator, a: &[Value]) -> R {
    on_num(a, |n| num::ln(&n, &ev.prec), "Ln")
}

pub fn log(ev: &mut Evaluator, a: &[Value]) -> R {
    on_num(a, |n| num::log(&n, 10, &ev.prec), "Log")
}

pub fn lg(ev: &mut Evaluator, a: &[Value]) -> R {
    on_num(a, |n| num::log(&n, 2, &ev.prec), "Lg")
}

/// Trigonometry runs on f64, as in FileMaker (Sin ( Pi ) = 1.0E-16).
/// Outside the domain (Asin ( 2 )) the number cannot be evaluated: 1218.
fn trig(ev: &Evaluator, a: &[Value], f: fn(f64) -> f64, what: &str) -> R {
    if a[0].is_empty() {
        return Ok(Value::empty());
    }
    num::from_f64(f(num::to_f64(&a[0].num_or_zero())), &ev.prec)
        .map(Value::Number)
        .ok_or_else(|| {
            EvalError::new(
                code::CANNOT_EVALUATE_NUMBER,
                format!("{what}: out of range"),
            )
        })
}

pub fn sin(ev: &mut Evaluator, a: &[Value]) -> R {
    trig(ev, a, f64::sin, "Sin")
}

pub fn cos(ev: &mut Evaluator, a: &[Value]) -> R {
    trig(ev, a, f64::cos, "Cos")
}

pub fn tan(ev: &mut Evaluator, a: &[Value]) -> R {
    trig(ev, a, f64::tan, "Tan")
}

pub fn asin(ev: &mut Evaluator, a: &[Value]) -> R {
    trig(ev, a, f64::asin, "Asin")
}

pub fn acos(ev: &mut Evaluator, a: &[Value]) -> R {
    trig(ev, a, f64::acos, "Acos")
}

pub fn atan(ev: &mut Evaluator, a: &[Value]) -> R {
    trig(ev, a, f64::atan, "Atan")
}

pub fn pi(ev: &mut Evaluator, _: &[Value]) -> R {
    Ok(Value::Number(Num::pi(&ev.prec)))
}

/// `n * by / per`, computed 5 decimals wider and finished at `p`.
fn scaled(n: &Num, by: &Num, per: &Num, p: &Precision) -> Option<Num> {
    let w = num::wider(p, 5);
    let q = n.mul(by).ok()?.div(per, &w).ok()?;
    num::finish(q.value(), p)
}

pub fn degrees(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    let pi = Num::pi(&num::wider(&p, 5));
    on_num(a, |n| scaled(&n, &num::int(180), &pi, &p), "Degrees")
}

pub fn radians(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    let pi = Num::pi(&num::wider(&p, 5));
    on_num(a, |n| scaled(&n, &pi, &num::int(180), &p), "Radians")
}

/// A random u64 from std's per-process random hasher keys.
// ponytail: not cryptographic; fine for Random and Get(UUID).
pub fn random_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    h.finish()
}

pub fn random(_: &mut Evaluator, _: &[Value]) -> R {
    let f = (random_u64() >> 11) as f64 / (1u64 << 53) as f64;
    Ok(Value::Number(
        num::rounded_f64(f, 20).unwrap_or_else(|| num::int(0)),
    ))
}

/// Non-negative whole number argument up to 10,000; anything else is error 14.
fn whole(a: &[Value], i: usize, what: &str) -> Result<i64, EvalError> {
    num::whole(&number(a, i), 10_000).map_err(|_| bad(what))
}

pub fn factorial(_: &mut Evaluator, a: &[Value]) -> R {
    let n = whole(a, 0, "Factorial")?;
    let k = if a.len() > 1 {
        whole(a, 1, "Factorial")?
    } else {
        n
    };
    if k > n {
        return Err(bad("Factorial"));
    }
    // n * (n-1) * ... (k factors)
    let mut acc = num::int(1);
    for i in 0..k {
        acc = num::mul(&acc, &num::int(n - i))?;
    }
    Ok(Value::num(acc))
}

pub fn combination(_: &mut Evaluator, a: &[Value]) -> R {
    let (n, k) = (whole(a, 0, "Combination")?, whole(a, 1, "Combination")?);
    if k > n {
        return Err(bad("Combination"));
    }
    // C(n, i) = C(n, i-1) * (n-k+i) / i, each step a whole number.
    let k = k.min(n - k);
    let mut acc = num::int(1);
    for i in 1..=k {
        acc = num::mul(&acc, &num::int(n - k + i))?
            .div_int(&num::int(i))
            .map_err(num::err)?;
    }
    Ok(Value::num(acc))
}

/// (1 + rate)^periods, exact (rounded to 30 extra decimals for a negative
/// or fractional number of periods).
fn growth(rate: &Num, periods: &Num, p: &Precision) -> Result<Num, EvalError> {
    let w = num::wider(p, 30);
    let base = num::add(&num::int(1), rate)?;
    let g = if periods.value().is_integer() && periods.value().is_negative() {
        let up = base.pow(&periods.neg(), &w).map_err(num::err)?;
        num::div(&num::int(1), &up, &w)?
    } else {
        base.pow(periods, &w).map_err(num::err)?
    };
    Ok(num::round(&g, i64::from(w.op_decimals)))
}

pub fn fv(ev: &mut Evaluator, a: &[Value]) -> R {
    let (p, r, n) = (number(a, 0), number(a, 1), number(a, 2));
    if r.is_zero() {
        return Ok(Value::num(num::mul(&p, &n)?));
    }
    let g = growth(&r, &n, &ev.prec)?;
    let top = num::mul(&p, &num::sub(&g, &num::int(1))?)?;
    Ok(Value::Number(num::div(&top, &r, &ev.prec)?))
}

pub fn pv(ev: &mut Evaluator, a: &[Value]) -> R {
    let (p, r, n) = (number(a, 0), number(a, 1), number(a, 2));
    if r.is_zero() {
        return Ok(Value::num(num::mul(&p, &n)?));
    }
    let g = growth(&r, &n.neg(), &ev.prec)?;
    let top = num::mul(&p, &num::sub(&num::int(1), &g)?)?;
    Ok(Value::Number(num::div(&top, &r, &ev.prec)?))
}

pub fn pmt(ev: &mut Evaluator, a: &[Value]) -> R {
    let (p, r, n) = (number(a, 0), number(a, 1), number(a, 2));
    if r.is_zero() {
        return Ok(Value::Number(num::div(&p, &n, &ev.prec)?));
    }
    let g = growth(&r, &n.neg(), &ev.prec)?;
    let bottom = num::sub(&num::int(1), &g)?;
    Ok(Value::Number(num::div(
        &num::mul(&p, &r)?,
        &bottom,
        &ev.prec,
    )?))
}

/// red * 65536 + green * 256 + blue, unclamped (RGB ( 300 ; 0 ; 0 ) = 19660800).
pub fn rgb(_: &mut Evaluator, a: &[Value]) -> R {
    let c = |i, m| num::mul(&number(a, i), &num::int(m));
    Ok(Value::num(num::add(
        &num::add(&c(0, 65536)?, &c(1, 256)?)?,
        &number(a, 2),
    )?))
}
