//! The text functions calc still answers itself: Substitute (its
//! `[search ; replace]` lists, for cal01), RomanHankaku and RomanZenkaku.
//! The other CAL-10a/10b functions are cal01's.

use super::txt;
use crate::ast::Expr;
use crate::error::{EvalError, code};
use crate::eval::{Evaluator, R};
use crate::value::Value;

/// Substitute ( text ; search ; replace ) or with `[search ; replace]` lists,
/// flattened into pairs for cal01 (CAL-10a).
pub fn substitute(ev: &mut Evaluator, a: &[Expr]) -> R {
    let s = ev.eval(&a[0])?;
    let pairs: Vec<(&Expr, &Expr)> = if matches!(a[1], Expr::List(_)) {
        a[1..]
            .iter()
            .map(|e| match e {
                Expr::List(p) if p.len() == 2 => Ok((&p[0], &p[1])),
                _ => Err(EvalError::new(
                    code::TOO_FEW_PARAMS,
                    "Substitute lists need [search ; replace]",
                )),
            })
            .collect::<Result<_, _>>()?
    } else if a.len() == 3 {
        vec![(&a[1], &a[2])]
    } else {
        return Err(EvalError::new(
            code::TOO_FEW_PARAMS,
            "Substitute needs search and replace",
        ));
    };
    let mut vals = vec![s];
    for (from, to) in pairs {
        vals.push(ev.eval(from)?);
        vals.push(ev.eval(to)?);
    }
    super::cal01(ev, "Substitute", &vals)
}

// ---- Japanese width / kana -------------------------------------------------------

fn shift(c: char, from: std::ops::RangeInclusive<u32>, delta: i64) -> char {
    if from.contains(&(c as u32)) {
        char::from_u32((c as i64 + delta) as u32).unwrap_or(c)
    } else {
        c
    }
}

pub fn roman_zenkaku(_: &mut Evaluator, a: &[Value]) -> R {
    map_chars(a, |c| {
        if c == ' ' {
            '\u{3000}'
        } else {
            shift(c, 0x21..=0x7E, 0xFEE0)
        }
    })
}

pub fn roman_hankaku(_: &mut Evaluator, a: &[Value]) -> R {
    map_chars(a, |c| {
        if c == '\u{3000}' {
            ' '
        } else {
            shift(c, 0xFF01..=0xFF5E, -0xFEE0)
        }
    })
}

fn map_chars(a: &[Value], f: impl FnMut(char) -> char) -> R {
    Ok(Value::Text(txt(a, 0).chars().map(f).collect()))
}
