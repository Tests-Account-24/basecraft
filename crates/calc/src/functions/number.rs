//! Number functions. Arithmetic, the transcendental functions, rounding,
//! Factorial and the precision model are CAL-02's ([`cal02::Number`]); the
//! other functions are built on its operations.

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
    on_num(a, |n| Some(num::shown(&n).truncate(0)), "Int")
}

/// Int, Floor, Ceiling and Truncate work on the shown value, as FileMaker
/// does (Floor ( 1/3 * 3 ) = 1); CAL-02's work on the stored one.
pub fn floor(_: &mut Evaluator, a: &[Value]) -> R {
    on_num(a, |n| Some(num::shown(&n).floor()), "Floor")
}

pub fn ceiling(_: &mut Evaluator, a: &[Value]) -> R {
    on_num(a, |n| Some(num::shown(&n).ceiling()), "Ceiling")
}

/// An inexact number stays inexact: Round ( 1/3 ; 17 ) * 3 = 1.
pub fn round(_: &mut Evaluator, a: &[Value]) -> R {
    let p = int(a, 1)?.clamp(-400, 400);
    on_num(a, |n| Some(n.round(p)), "Round")
}

/// Truncate ( 1/3 ; 20 ) * 3 = .9999999999999999.
pub fn truncate(_: &mut Evaluator, a: &[Value]) -> R {
    let p = int(a, 1)?.clamp(-400, 400);
    on_num(a, |n| Some(num::shown(&n).truncate(p)), "Truncate")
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
    let p = ev.prec;
    on_num02(a, |n| n.ln(&p))
}

pub fn log(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.log10(&p))
}

/// Log ( x ) / Log ( 2 ): CAL-02 has no base-2 logarithm.
pub fn lg(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.log10(&p)?.div(&num::int(2).log10(&p)?, &p))
}

pub fn sin(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.sin(&p))
}

pub fn cos(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.cos(&p))
}

pub fn tan(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.tan(&p))
}

pub fn asin(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.asin(&p))
}

pub fn acos(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.acos(&p))
}

pub fn atan(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.atan(&p))
}

pub fn pi(ev: &mut Evaluator, _: &[Value]) -> R {
    Ok(Value::Number(Num::pi(&ev.prec)))
}

pub fn degrees(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.mul(&num::int(180))?.div(&Num::pi(&p), &p))
}

pub fn radians(ev: &mut Evaluator, a: &[Value]) -> R {
    let p = ev.prec;
    on_num02(a, |n| n.mul(&Num::pi(&p))?.div(&num::int(180), &p))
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
        num::from_f64(f).unwrap_or_else(|| num::int(0)),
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
    if k == n {
        return number(a, 0).factorial().map(Value::num).map_err(num::err);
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

/// (1 + rate)^periods.
fn growth(rate: &Num, periods: &Num, p: &Precision) -> Result<Num, EvalError> {
    num::add(&num::int(1), rate)?
        .pow(periods, p)
        .map_err(num::err)
}

/// An argument's stored value as an exact number, so that `1 + rate` keeps
/// every stored decimal (PMT ( 10000 ; 0.05/12 ; 36 )).
fn stored(a: &[Value], i: usize) -> Num {
    let n = number(a, i);
    Num::exact(n.value().clone()).unwrap_or(n)
}

/// FV, PV and PMT: `f` at 30 extra decimals, finished at the precision.
fn finance(ev: &Evaluator, f: impl FnOnce(&Precision) -> Result<Num, EvalError>) -> R {
    let w = Precision::set_precision(i64::from(ev.prec.text_decimals) + 30);
    Ok(Value::Number(num::finish(&f(&w)?, &ev.prec)?))
}

pub fn fv(ev: &mut Evaluator, a: &[Value]) -> R {
    let (p, r, n) = (stored(a, 0), stored(a, 1), stored(a, 2));
    if r.is_zero() {
        return Ok(Value::num(num::mul(&p, &n)?));
    }
    finance(ev, |w| {
        let g = growth(&r, &n, w)?;
        num::div(&num::mul(&p, &num::sub(&g, &num::int(1))?)?, &r, w)
    })
}

pub fn pv(ev: &mut Evaluator, a: &[Value]) -> R {
    let (p, r, n) = (stored(a, 0), stored(a, 1), stored(a, 2));
    if r.is_zero() {
        return Ok(Value::num(num::mul(&p, &n)?));
    }
    finance(ev, |w| {
        let g = growth(&r, &n.neg(), w)?;
        num::div(&num::mul(&p, &num::sub(&num::int(1), &g)?)?, &r, w)
    })
}

pub fn pmt(ev: &mut Evaluator, a: &[Value]) -> R {
    let (p, r, n) = (stored(a, 0), stored(a, 1), stored(a, 2));
    if r.is_zero() {
        return Ok(Value::Number(num::div(&p, &n, &ev.prec)?));
    }
    finance(ev, |w| {
        let g = growth(&r, &n.neg(), w)?;
        num::div(&num::mul(&p, &r)?, &num::sub(&num::int(1), &g)?, w)
    })
}

/// red * 65536 + green * 256 + blue, unclamped (RGB ( 300 ; 0 ; 0 ) = 19660800).
pub fn rgb(_: &mut Evaluator, a: &[Value]) -> R {
    let c = |i, m| num::mul(&number(a, i), &num::int(m));
    Ok(Value::num(num::add(
        &num::add(&c(0, 65536)?, &c(1, 256)?)?,
        &number(a, 2),
    )?))
}
