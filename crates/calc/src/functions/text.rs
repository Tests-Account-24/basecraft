//! The text function calc still answers itself: Substitute (its
//! `[search ; replace]` lists, for cal01). The other CAL-10a/10b functions
//! and the Japanese ones (CAL-23) are cal01's.

use crate::ast::Expr;
use crate::error::{EvalError, code};
use crate::eval::{Evaluator, R};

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
