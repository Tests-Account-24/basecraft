//! The text function calc still answers itself: Substitute (its
//! `[search ; replace]` lists, for cal01). The other CAL-10a/10b functions
//! and the Japanese ones (CAL-23) are cal01's.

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

// ---- Japanese: cal01's (CAL-23), but where FileMaker's rows differ ----------

/// NumToJText on cal01, with two rows of FileMaker 26 (oracle.tsv) that
/// cal01 answers otherwise (questions to the analyst): daiji 6–9 are
/// 六七八九 (`NumToJText ( 9 ; 0 ; 3 )` = 九), and separator 3 in type 0
/// leaves out a leading 1 before 千百十 as type 2 does (`1234 ; 3 ; 0` =
/// 千2百3十4).
pub fn num_to_j_text(ev: &mut Evaluator, a: &[Value]) -> R {
    let v = super::cal01(ev, "NumToJText", a)?;
    let opt = |i: usize| a[i].to_num().and_then(|n| crate::num::to_i64(&n));
    let (sep, ty) = (opt(1), opt(2));
    let s = v.to_text();
    let s: String = match ty {
        Some(3) => s
            .chars()
            .map(|c| match c {
                '陸' => '六',
                '漆' => '七',
                '捌' => '八',
                '玖' => '九',
                c => c,
            })
            .collect(),
        Some(0) if sep == Some(3) => {
            let c: Vec<char> = s.chars().collect();
            let unit = |i: usize| matches!(c.get(i), Some('千' | '百' | '十'));
            (0..c.len())
                .filter(|&i| !(c[i] == '1' && unit(i + 1)))
                .map(|i| c[i])
                .collect()
        }
        _ => return Ok(v),
    };
    Ok(Value::Text(s))
}

/// KanaHankaku on cal01, with FileMaker 26's half-width middle dot
/// (`KanaHankaku ( "ヴァ・ヵ" )` = ｳﾞｧ･ヵ, oracle.tsv; a question to the
/// analyst).
pub fn kana_hankaku(ev: &mut Evaluator, a: &[Value]) -> R {
    let v = super::cal01(ev, "KanaHankaku", a)?;
    Ok(Value::Text(v.to_text().replace('・', "･")))
}
