//! Per-record state of a layout object, shared by Browse mode, Preview mode
//! and PDF output: "hide object when", conditional formatting and data
//! formatting.

use calc::Value;
use engine::Database;
use fmp12::layouts::{Condition, LayoutObject, MASK_FILL, op};
use fmp12::theme::{self, prop};
use fmstore::layouts::{CondStyle, Effects, PROP_FILL, Prop};

/// Where a calculation of the object is evaluated: table, layout
/// occurrence, record.
#[derive(Clone, Copy)]
pub struct Context {
    pub table: u32,
    pub to: u32,
    pub record: Option<usize>,
}

/// "Hide object when": the calculation is true for the record (`Self`:
/// the object's value).
pub fn hidden(db: &Database, o: &LayoutObject, c: Context) -> bool {
    o.hide.as_ref().is_some_and(|h| {
        db.eval_with_self(h, c.table, c.to, c.record, &self_value(db, o, c), None)
            .truth()
    })
}

/// `Self` of an object: its field's value for the record, else its text.
/// ponytail: a related field (another table) reads as empty; callers that
/// know the related record pass the value to [`conditional_style`].
fn self_value(db: &Database, o: &LayoutObject, c: Context) -> Value {
    match (o.field, c.record) {
        (Some((to, f, rep)), Some(r)) => {
            if db.table_of((to & 0xFFF) as u32).map(|t| t.id) == Some(c.table) {
                db.value_rep(c.table, r, f as u32, rep.max(1) as u32)
            } else {
                Value::empty()
            }
        }
        (Some(_), None) => Value::empty(),
        _ => Value::text(o.text.clone().unwrap_or_default()),
    }
}

/// Whether condition `k` holds for the object's `value` (LAY-05 §2.2): a
/// formula, or a value condition testing `Self` against its stored
/// operand (key `05`) through [`value_test`]. A failed evaluation is false.
pub fn holds(db: &Database, k: &Condition, value: &Value, c: Context) -> bool {
    let src = match k.op {
        op::FORMULA => {
            return k.calc.as_ref().is_some_and(|t| {
                db.eval_with_self(t, c.table, c.to, c.record, value, None)
                    .truth()
            });
        }
        op::EMPTY..=op::AFTER_TODAY => value_test(k.op, "", ""),
        _ => {
            let x = k
                .calc
                .as_ref()
                .and_then(|t| db.calc_source(t, c.to).ok())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| literal(&k.value1));
            // A whole test on `Self`: value conditions BaseCraft wrote
            // before LAY-05 (FileMaker stores the operand only).
            if x.contains("Self") {
                Some(x)
            } else {
                value_test(k.op, &x, &literal(&k.value2))
            }
        }
    };
    let scope = engine::Scope {
        found: None,
        self_value: Some(value.clone()),
    };
    src.and_then(|s| db.eval_source_in(&s, c.table, c.to, c.record, &scope).ok())
        .is_some_and(|v| v.truth())
}

/// A stored value (`01`, `06`) as an operand: a month/day/year date as
/// `Date`, a number as it is, else quoted text.
fn literal(s: &str) -> String {
    let t = s.trim();
    let digits = |p: &&str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    if let [m, d, y] = t.split('/').collect::<Vec<_>>()[..]
        && [m, d, y].iter().all(digits)
    {
        return format!("Date ( {m} ; {d} ; {y} )");
    }
    if !t.is_empty() && t.parse::<f64>().is_ok() {
        return t.to_string();
    }
    format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
}

/// LAY-05 §2.2: « Value is » operator `op` between `Self` and `x` (`y`:
/// the second value of 1 and 2), as `fmformula::script_calc` builds it:
/// 1 with both bounds included, 9–10 `PatternCount`, 11–12 `Left` /
/// `Right`, 13 `IsEmpty`, 14–16 against `Get ( CurrentDate )`, 17 `Self >
/// today + x`. 2 and 18–20 have no known storage in LAY-05 (never true in
/// fmformula): BaseCraft's own tests are kept for them.
fn value_test(op: u64, x: &str, y: &str) -> Option<String> {
    let today = "Get ( CurrentDate )";
    Some(match op {
        op::BETWEEN => format!("Self >= ( {x} ) and Self <= ( {y} )"),
        op::NOT_BETWEEN => format!("Self < ( {x} ) or Self > ( {y} )"),
        op::EQUAL => format!("Self = ( {x} )"),
        op::NOT_EQUAL => format!("Self <> ( {x} )"),
        op::GREATER => format!("Self > ( {x} )"),
        op::LESS => format!("Self < ( {x} )"),
        op::GREATER_EQUAL => format!("Self >= ( {x} )"),
        op::LESS_EQUAL => format!("Self <= ( {x} )"),
        op::CONTAINING => format!("PatternCount ( Self ; {x} )"),
        op::NOT_CONTAINING => format!("not PatternCount ( Self ; {x} )"),
        op::BEGINNING => format!("Left ( Self ; Length ( {x} ) ) = ( {x} )"),
        op::ENDING => format!("Right ( Self ; Length ( {x} ) ) = ( {x} )"),
        op::EMPTY => "IsEmpty ( Self )".into(),
        op::BEFORE_TODAY => format!("Self < {today}"),
        op::TODAY => format!("Self = {today}"),
        op::AFTER_TODAY => format!("Self > {today}"),
        op::MORE_DAYS_AFTER => format!("Self > {today} + ( {x} )"),
        op::MORE_DAYS_BEFORE => format!("Self < {today} - ( {x} )"),
        op::LESS_DAYS_AFTER => format!("Self < {today} + ( {x} )"),
        op::LESS_DAYS_BEFORE => format!("Self > {today} - ( {x} )"),
        _ => return None,
    })
}

/// LAY-05 §2.3: the object's style with what its true conditions set
/// (`fmstore::layouts::Effects::style`, in list order, a later condition
/// winning per property) as local properties over its own. The fill
/// colour is applied under [`MASK_FILL`] (🔸, not in fmstore's
/// `CondStyle`); the icon colour never.
pub fn conditional_style(db: &Database, o: &LayoutObject, value: &Value, c: Context) -> Vec<u8> {
    let mut style = CondStyle::default();
    let mut fill = None;
    for k in &o.conditions {
        let Some(fx) = Effects::decode(&k.format) else {
            continue;
        };
        if !holds(db, k, value, c) {
            continue;
        }
        style = style.then(fx.style());
        if fx.mask & MASK_FILL != 0
            && let Some(Prop::Color(f)) = fx.prop(PROP_FILL)
        {
            fill = Some(f);
        }
    }
    let rgba = |c: [f64; 4]| {
        theme::Value::Color(theme::Rgba {
            r: c[0] as f32,
            g: c[1] as f32,
            b: c[2] as f32,
            a: c[3] as f32,
        })
    };
    let on = |b: Option<bool>, v: i64| b.map(|_| theme::Value::Enum(v));
    let set = [
        (prop::FONT_WEIGHT, on(style.bold, 2)),
        (prop::FONT_STYLE, on(style.italic, 2)),
        (prop::COLOR, style.text_color.map(rgba)),
        (prop::STRIKETHROUGH, on(style.strike, 1)),
        (prop::UNDERLINE, on(style.underline, 1)),
        (prop::BACKGROUND_COLOR, fill.map(rgba)),
    ];
    let mut out = o.style_raw.clone();
    for (id, v) in set {
        if let Some(v) = v {
            out = theme::with_local_prop(&out, theme::SELF, theme::NORMAL, id, Some(&v));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_tests() {
        assert_eq!(literal("01/10/2020"), "Date ( 01 ; 10 ; 2020 )");
        assert_eq!(literal("12.5"), "12.5");
        assert_eq!(literal("a\"b"), "\"a\\\"b\"");
        assert_eq!(value_test(op::EQUAL, "0", "").unwrap(), "Self = ( 0 )");
        assert_eq!(value_test(op::EMPTY, "", "").unwrap(), "IsEmpty ( Self )");
        assert!(value_test(21, "", "").is_none());
    }
}
