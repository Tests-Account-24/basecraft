//! The number model (CAL-02 §2.1, §2.2, §2.7), number → text (§2.3) and
//! text → number (§2.4).

use crate::decimal::{self, Decimal};
use crate::{CalcError, Locale};
use std::cmp::Ordering;

/// Largest and smallest magnitudes: a non-zero value must satisfy
/// `10^-1000 <= |x| < 10^1000` (`10^1000` gives error 14, §2.1). The lower
/// bound is a choice: the spec observed no limit there.
const MAX_MAGNITUDE: i64 = 1000;
const MIN_MAGNITUDE: i64 = -999;

/// Precision of inexact operations (§2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    /// Decimals kept by an inexact operation.
    pub op_decimals: u32,
    /// Decimals of the text form and of comparisons of the results.
    pub text_decimals: u32,
}

impl Default for Context {
    /// 18 stored decimals, text and comparisons at 16.
    fn default() -> Self {
        Context {
            op_decimals: 18,
            text_decimals: 16,
        }
    }
}

impl Context {
    /// The context of `SetPrecision(expression; n)`: `n` decimals for both,
    /// with no guard digits, `n` clamped to 16 … 400.
    pub fn set_precision(n: i64) -> Self {
        let n = n.clamp(16, 400) as u32;
        Context {
            op_decimals: n,
            text_decimals: n,
        }
    }
}

/// A calculation number: an exact decimal plus, for an inexact value, the
/// number of decimals its text form and comparisons use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Number {
    value: Decimal,
    inexact: Option<u32>,
}

fn checked(value: Decimal, inexact: Option<u32>) -> Result<Number, CalcError> {
    let m = value.magnitude();
    if !value.is_zero() && !(MIN_MAGNITUDE..=MAX_MAGNITUDE).contains(&m) {
        return Err(CalcError::OutOfRange);
    }
    Ok(Number { value, inexact })
}

impl Number {
    /// An exact number.
    pub fn exact(value: Decimal) -> Result<Self, CalcError> {
        checked(value, None)
    }

    pub fn from_i64(v: i64) -> Self {
        Number {
            value: Decimal::from_i64(v),
            inexact: None,
        }
    }

    pub fn zero() -> Self {
        Self::from_i64(0)
    }

    /// The stored value (for an inexact value, with its 18 stored decimals).
    pub fn value(&self) -> &Decimal {
        &self.value
    }

    /// `None` for an exact value, else the decimals of its text form.
    pub fn inexact_decimals(&self) -> Option<u32> {
        self.inexact
    }

    pub fn is_zero(&self) -> bool {
        self.value.is_zero()
    }

    fn joined(&self, o: &Self) -> Option<u32> {
        self.inexact.max(o.inexact)
    }

    fn inexact_result(&self, o: Option<&Self>, ctx: &Context) -> Option<u32> {
        Some(ctx.text_decimals)
            .max(self.inexact)
            .max(o.and_then(|o| o.inexact))
    }

    pub fn add(&self, o: &Self) -> Result<Self, CalcError> {
        checked(self.value.add(&o.value), self.joined(o))
    }

    pub fn sub(&self, o: &Self) -> Result<Self, CalcError> {
        checked(self.value.sub(&o.value), self.joined(o))
    }

    pub fn mul(&self, o: &Self) -> Result<Self, CalcError> {
        checked(self.value.mul(&o.value), self.joined(o))
    }

    pub fn neg(&self) -> Self {
        Number {
            value: self.value.neg(),
            inexact: self.inexact,
        }
    }

    pub fn abs(&self) -> Self {
        Number {
            value: self.value.abs(),
            inexact: self.inexact,
        }
    }

    /// `/`: inexact, error 15 for a zero divisor.
    pub fn div(&self, o: &Self, ctx: &Context) -> Result<Self, CalcError> {
        if o.is_zero() {
            return Err(CalcError::DivisionByZero);
        }
        let q = self.value.div(&o.value, i64::from(ctx.op_decimals), true);
        checked(q, self.inexact_result(Some(o), ctx))
    }

    /// `Div(x; y)`: the quotient truncated toward zero (CAL-12 detail; only
    /// the zero divisor, error 15, is specified here).
    pub fn div_int(&self, o: &Self) -> Result<Self, CalcError> {
        if o.is_zero() {
            return Err(CalcError::DivisionByZero);
        }
        checked(self.value.div(&o.value, 0, false), self.joined(o))
    }

    /// `Mod(x; y)` = `x − y·Div(x; y)`; `Mod(x; 0)` = `x`.
    pub fn modulo(&self, o: &Self) -> Result<Self, CalcError> {
        if o.is_zero() {
            return Ok(self.clone());
        }
        self.sub(&o.mul(&self.div_int(o)?)?)
    }

    /// `^`. A non-negative integer exponent is exact; any other is inexact.
    pub fn pow(&self, o: &Self, ctx: &Context) -> Result<Self, CalcError> {
        let (x, y) = (&self.value, &o.value);
        if y.is_zero() {
            return Ok(Number {
                value: Decimal::from_i64(1),
                inexact: self.joined(o),
            });
        }
        let d = i64::from(ctx.op_decimals);
        let inexact = self.inexact_result(Some(o), ctx);
        if x.is_zero() {
            return if y.is_negative() {
                Err(CalcError::DivisionByZero)
            } else {
                Ok(self.clone())
            };
        }
        // log10 of the result, for the range checks.
        let est = y.to_f64() * x.log10_approx();
        if y.is_integer() {
            if x.abs() == Decimal::from_i64(1) {
                let neg = x.is_negative() && y.is_odd_integer();
                let value = Decimal::from_i64(if neg { -1 } else { 1 });
                let inexact = if y.is_negative() {
                    inexact
                } else {
                    self.joined(o)
                };
                return Ok(Number { value, inexact });
            }
            if est > (MAX_MAGNITUDE + 1) as f64 {
                return Err(CalcError::OutOfRange);
            }
            if !y.is_negative() {
                if est < (MIN_MAGNITUDE - 2) as f64 {
                    return Err(CalcError::OutOfRange);
                }
                let n = y.to_u64().ok_or(CalcError::OutOfRange)?;
                // ponytail: exact powers with more than ~10^6 digits are refused
                // as out of range rather than computed; no vector comes close.
                if (x.digits().0.len() as u64).saturating_mul(n) > 1_000_000 {
                    return Err(CalcError::OutOfRange);
                }
                return checked(x.powi(n), self.joined(o));
            }
            if est < -(d + 3) as f64 {
                return checked(Decimal::zero(), inexact);
            }
            let n = y.neg().to_u64().ok_or(CalcError::OutOfRange)?;
            if (x.digits().0.len() as u64).saturating_mul(n) > 1_000_000 {
                return Err(CalcError::OutOfRange);
            }
            let q = Decimal::from_i64(1).div(&x.powi(n), d, true);
            return checked(q, inexact);
        }
        // Non-integer exponent: e^(y · ln x), x > 0.
        if x.is_negative() {
            // ponytail: undefined in the reals; reported as "?" (error 0), unobserved.
            return Err(CalcError::Undefined);
        }
        if est > (MAX_MAGNITUDE + 1) as f64 {
            return Err(CalcError::OutOfRange);
        }
        if est < -(d + 3) as f64 {
            return checked(Decimal::zero(), inexact);
        }
        let y_digits = y.magnitude().max(1);
        let w = d + est.max(0.0).ceil() as i64 + y_digits + 12;
        let z = y.mul(&decimal::ln(x, w));
        let r = decimal::exp(&z, d).ok_or(CalcError::OutOfRange)?;
        checked(r, inexact)
    }

    /// `Sqrt`: inexact. A negative argument gives "?" (error 0), unobserved.
    pub fn sqrt(&self, ctx: &Context) -> Result<Self, CalcError> {
        if self.value.is_negative() {
            return Err(CalcError::Undefined);
        }
        let r = decimal::sqrt(&self.value, i64::from(ctx.op_decimals));
        checked(r, self.inexact_result(None, ctx))
    }

    /// `Exp`: inexact.
    pub fn exp(&self, ctx: &Context) -> Result<Self, CalcError> {
        let r =
            decimal::exp(&self.value, i64::from(ctx.op_decimals)).ok_or(CalcError::OutOfRange)?;
        checked(r, self.inexact_result(None, ctx))
    }

    /// `Pi`: inexact.
    pub fn pi(ctx: &Context) -> Self {
        Number {
            value: decimal::pi(i64::from(ctx.op_decimals)),
            inexact: Some(ctx.text_decimals),
        }
    }

    /// The value as shown and compared: inexact values rounded to their decimals.
    pub fn visible(&self) -> Decimal {
        match self.inexact {
            Some(p) => self.value.round(i64::from(p)),
            None => self.value.clone(),
        }
    }

    /// Numeric comparison (§2.9). If either side is inexact, both are rounded
    /// to the larger text precision first (§2.2, 🔸).
    pub fn compare(&self, o: &Self) -> Ordering {
        match self.joined(o) {
            Some(p) => self
                .value
                .round(i64::from(p))
                .cmp(&o.value.round(i64::from(p))),
            None => self.value.cmp(&o.value),
        }
    }

    /// Number → text (§2.3).
    pub fn to_text(&self, locale: &Locale) -> String {
        decimal_to_text(&self.visible(), locale.decimal)
    }
}

/// §2.3 steps 2–4 for an already rounded value.
pub fn decimal_to_text(x: &Decimal, dec: char) -> String {
    if x.is_zero() {
        return "0".to_string();
    }
    let (digits, e) = x.digits();
    let n = digits.len() as i64;
    let point = n + e; // digits before the decimal point (may be <= 0)
    let sign = if x.is_negative() { "-" } else { "" };
    let int_part: String = if e >= 0 {
        format!("{digits}{}", "0".repeat(e as usize))
    } else if point > 0 {
        digits[..point as usize].to_string()
    } else {
        String::new()
    };
    let big_round = int_part.len() >= 10 && int_part.ends_with("000000000");
    let tiny = point <= -9;
    if big_round || tiny {
        let mantissa = if n == 1 {
            format!("{digits}{dec}0")
        } else {
            format!("{}{dec}{}", &digits[..1], &digits[1..])
        };
        let exp = point - 1;
        let es = if exp < 0 { '-' } else { '+' };
        return format!("{sign}{mantissa}E{es}{}", exp.unsigned_abs());
    }
    if e >= 0 {
        return format!("{sign}{int_part}");
    }
    let frac = if point > 0 {
        digits[point as usize..].to_string()
    } else {
        format!("{}{digits}", "0".repeat((-point) as usize))
    };
    format!("{sign}{int_part}{dec}{frac}")
}

fn digit_value(c: char) -> Option<u8> {
    match c {
        '0'..='9' => Some(c as u8 - b'0'),
        '\u{FF10}'..='\u{FF19}' => Some((c as u32 - 0xFF10) as u8),
        _ => None,
    }
}

/// Text → number (§2.4). `Ok(None)` is empty (no digit at all); an
/// out-of-range value is `Err(CalcError::Undefined)` ("?" with error 0).
pub fn text_to_number(text: &str, locale: &Locale) -> Result<Option<Number>, CalcError> {
    let value = match scientific(text.trim()) {
        Some(v) => Some(v),
        None => scan(text, locale.decimal),
    };
    match value {
        None => Ok(None),
        Some(v) => Number::exact(v).map(Some).map_err(|_| CalcError::Undefined),
    }
}

/// §2.4 rule 1. Both `.` and `,` are accepted as the mantissa's decimal point
/// in either locale (vectors TS03 and TS12 in en-US, and §4).
fn scientific(t: &str) -> Option<Decimal> {
    let b = t.as_bytes();
    let mut i = 0;
    let sign = |i: &mut usize| match b.get(*i) {
        Some(b'-') => {
            *i += 1;
            true
        }
        Some(b'+') => {
            *i += 1;
            false
        }
        _ => false,
    };
    let digits = |i: &mut usize| {
        let s = *i;
        while b.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        &t[s..*i]
    };
    let neg = sign(&mut i);
    let int = digits(&mut i);
    let mut frac = "";
    if matches!(b.get(i), Some(b'.' | b',')) {
        i += 1;
        frac = digits(&mut i);
    }
    if (int.is_empty() && frac.is_empty()) || !matches!(b.get(i), Some(b'e' | b'E')) {
        return None;
    }
    i += 1;
    let eneg = sign(&mut i);
    let ed = digits(&mut i);
    if ed.is_empty() || i != b.len() {
        return None;
    }
    // Saturate huge exponents: they are out of range anyway.
    let mut e: i64 =
        ed.trim_start_matches('0')
            .parse()
            .unwrap_or(if ed.trim_start_matches('0').is_empty() {
                0
            } else {
                1 << 40
            });
    if eneg {
        e = -e;
    }
    Some(Decimal::from_digits(
        neg,
        &format!("{int}{frac}"),
        e - frac.len() as i64,
    ))
}

/// §2.4 rule 2: the character scan.
fn scan(t: &str, dec: char) -> Option<Decimal> {
    let mut digits = String::new();
    let mut frac_len: i64 = 0;
    let mut seen_dec = false;
    let mut sign: Option<bool> = None; // first + or - before the first digit
    let mut open_before = false;
    let mut last_digit = None;
    let mut last_close = None;
    for (idx, c) in t.chars().enumerate() {
        if let Some(d) = digit_value(c) {
            digits.push(char::from(b'0' + d));
            if seen_dec {
                frac_len += 1;
            }
            last_digit = Some(idx);
        } else if c == dec {
            seen_dec = true;
        } else if digits.is_empty() && (c == '+' || c == '-') {
            sign.get_or_insert(c == '-');
        } else if digits.is_empty() && c == '(' {
            open_before = true;
        } else if c == ')' {
            last_close = Some(idx);
        }
    }
    last_digit?;
    let parens = open_before && last_close > last_digit;
    Some(Decimal::from_digits(
        sign == Some(true) || parens,
        &digits,
        -frac_len,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notation() {
        let en = Locale::EN_US;
        let t = |s: &str| text_to_number(s, &en).map(|n| n.map(|n| n.to_text(&en)));
        assert_eq!(
            t("5000000000.000000001"),
            Ok(Some("5.000000000000000001E+9".into()))
        );
        assert_eq!(t("0.000000001"), Ok(Some(".000000001".into())));
        assert_eq!(t("-1e-10"), Ok(Some("-1.0E-10".into())));
        assert_eq!(t("1e999999"), Err(CalcError::Undefined));
    }
}
