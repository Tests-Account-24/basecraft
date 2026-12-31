//! Per-record state of a layout object, shared by Browse mode, Preview mode
//! and PDF output: "hide object when", conditional formatting and data
//! formatting. Also where a tab control's tabs and a slide control's dots
//! are.

use calc::Value;
use engine::Database;
use fmp12::layouts::{Condition, Layout, LayoutObject, op};
use fmp12::schema::{DataType, FieldKind};
use fmp12::theme::{self, prop};
use fmstore::layouts::{CondStyle, Effects};

/// The height of a tab, at the top of its control.
pub const TAB_HEIGHT: f64 = 30.0;

/// The tabs of tab control `o` of `layout`: each one's panel, its left edge
/// from the control's and its width. In the order and at the place of their
/// tabs (offset, width); a panel without them after the others.
pub fn tabs<'a>(layout: &'a Layout, o: &LayoutObject) -> Vec<(&'a LayoutObject, f64, f64)> {
    let of = |p: &&LayoutObject| p.parent == Some(o.id);
    let mut panels: Vec<_> = layout.objects.iter().filter(of).collect();
    panels.sort_by_key(|p| (p.tab.is_none(), p.tab.map(|t| t.0), p.id));
    let mut next = 0.0;
    let place = |p: &'a LayoutObject| {
        let name = p.text.as_deref().unwrap_or_default();
        let (left, width) = match p.tab {
            Some((left, width)) if width > 0 => (left as f64, width as f64),
            _ => (next, (name.chars().count() as f64 * 8.0 + 32.0).max(60.0)),
        };
        next = left + width;
        (p, left, width)
    };
    panels.into_iter().map(place).collect()
}

/// The grays of a tab, the front one (`on`) or another: its fill, its edge
/// and its name.
pub fn tab_grays(on: bool) -> [u8; 3] {
    if on { [255, 200, 20] } else { [232, 200, 110] }
}

/// The centres of `n` navigation dots of size `size` along the bottom of a
/// slide control `width` × `height`, from its top left corner.
pub fn dots(width: f64, height: f64, size: f64, n: usize) -> impl Iterator<Item = (f64, f64)> {
    let gap = size * 1.6;
    let first = (width - gap * (n as f64 - 1.0)) / 2.0;
    (0..n).map(move |i| (first + gap * i as f64, height - size.max(8.0)))
}

/// The gray of a navigation dot, the front panel's (`on`) or another's.
pub fn dot_gray(on: bool) -> u8 {
    if on { 60 } else { 190 }
}

/// A concealed edit box: an edit box that shows bullets, not its text.
pub fn concealed(o: &LayoutObject) -> bool {
    o.display == 0 && o.field_flags & fmp12::layouts::field_flags::CONCEALED != 0
}

/// What a [`concealed`] field shows for `text`: eight bullets, whatever its
/// length, as in FileMaker; nothing when it is empty.
pub fn bullets(text: &str) -> &'static str {
    match text {
        "" => "",
        _ => "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}",
    }
}

/// Where a calculation of the object is evaluated: table, layout
/// occurrence, record, and the window's found set (what a summary field
/// and GetSummary summarise).
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub table: u32,
    pub to: u32,
    pub record: Option<usize>,
    pub found: Option<engine::FoundSet<'a>>,
}

/// "Hide object when": the calculation is true for the record (`Self`:
/// the object's value).
pub fn hidden(db: &Database, o: &LayoutObject, c: Context) -> bool {
    o.hide.as_ref().is_some_and(|h| {
        db.eval_with_self(h, c.table, c.to, c.record, &self_value(db, o, c), c.found)
            .truth()
    })
}

/// [`hidden`], or what holds `o` among its layout's `objects` is.
pub fn hidden_within(
    db: &Database,
    objects: &[LayoutObject],
    o: &LayoutObject,
    c: Context,
) -> bool {
    let up = |x: &&LayoutObject| objects.iter().find(|p| Some(p.id) == x.parent);
    std::iter::successors(Some(o), up).any(|x| hidden(db, x, c))
}

/// `Self` of an object: the value its field shows for the record (a field
/// of another occurrence: the related record's), else its text.
fn self_value(db: &Database, o: &LayoutObject, c: Context) -> Value {
    match (o.field, c.record) {
        (Some((to, f, rep)), Some(r)) => {
            let to = (to & 0xFFF) as u32;
            let Some(t) = db.table_of(to).map(|t| t.id) else {
                return Value::empty();
            };
            let show = |r, found| db.shown_value(t, r, f as u32, rep.max(1) as u32, found);
            // (Without a context occurrence, the table says it is its own.)
            if t == c.table && (c.to == 0 || db.same_record(c.to, to)) {
                return show(r, c.found).unwrap_or_else(Value::empty);
            }
            let (from, r) = db.drawn_from(c.to, r, to);
            let related = db.related(from, r, to);
            let set = engine::FoundSet {
                table: t,
                records: &related,
                sort: &[],
            };
            let first = related.first().and_then(|&r| show(r, Some(set)));
            first.unwrap_or_else(Value::empty)
        }
        (Some(_), None) => Value::empty(),
        _ => Value::text(o.text.clone().unwrap_or_default()),
    }
}

/// Whether condition `k` holds for the object's `value` (LAY-05 §2.2): a
/// formula, or a value condition testing `Self` against its stored
/// operand (key `05`) through [`value_test`]. A failed evaluation is false;
/// so is a condition without `05` (pasted as XML, LAY-05 v1.3 §2.6).
/// `ty`: the type of the object's field, which the values typed are read by.
pub fn holds(
    db: &Database,
    k: &Condition,
    value: &Value,
    ty: Option<DataType>,
    c: Context,
) -> bool {
    let Some(calc) = &k.calc else {
        return false;
    };
    let src = match k.op {
        // LAY-05 v1.4: operators 13–20 store their whole test, as a formula.
        op::FORMULA | op::EMPTY..=op::LESS_DAYS_BEFORE => {
            return db
                .eval_with_self(calc, c.table, c.to, c.record, value, c.found)
                .truth();
        }
        _ => {
            let x = db
                .calc_source(calc, c.to)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| typed(&k.value1, ty));
            // A whole test on `Self`: value conditions BaseCraft wrote
            // before LAY-05 (FileMaker stores the operand only).
            if x.contains("Self") {
                Some(x)
            } else {
                value_test(k.op, &x, &typed(&k.value2, ty))
            }
        }
    };
    let scope = engine::Scope {
        found: c.found,
        self_value: Some(value.clone()),
    };
    src.and_then(|s| {
        db.eval_layout_source(&s, c.table, c.to, c.record, &scope, None)
            .ok()
    })
    .is_some_and(|v| v.truth())
}

/// A stored value (`01`, `06`) as an operand for a field of type `ty`
/// (LAY-05 §2.2): read in the file's formats, as `fmformula::script_calc`
/// builds it; a date is stored as month/day/year (§2.4).
fn typed(s: &str, ty: Option<DataType>) -> String {
    let number = s.bytes().any(|b| b.is_ascii_digit());
    let read = match ty {
        Some(DataType::Text) => return quoted(s),
        Some(DataType::Number) if number => "GetAsNumber",
        Some(DataType::Time) if number => "GetAsTime",
        Some(DataType::Timestamp) if number => "GetAsTimestamp",
        _ => return literal(s),
    };
    format!("{read} ( {} )", quoted(s))
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// [`typed`] without a type: a month/day/year date as `Date`, a number as
/// it is, else quoted text.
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
    quoted(t)
}

/// LAY-05 §2.2: « Value is » operator `op` between `Self` and `x` (`y`:
/// the second value of 1 and 2), as `fmformula::script_calc` builds it:
/// 1 with both bounds included, 9–10 `PatternCount`, 11–12 `Left` /
/// `Right`, 2 the negation of 1 (v1.2; the tests of 1 and 2 are 🔸 there
/// too). 13–20 store their test (LAY-05 v1.4).
fn value_test(op: u64, x: &str, y: &str) -> Option<String> {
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
        _ => return None,
    })
}

/// LAY-05 §2.3: the object's style with what its true conditions set
/// (`fmstore::layouts::Effects::style`, in list order, a later condition
/// winning per property; v1.2: the fill under mask bit 4, a condition
/// whose checkbox is off skipped) as local properties over its own. The
/// icon colour is never applied (🔸).
pub fn conditional_style(db: &Database, o: &LayoutObject, value: &Value, c: Context) -> Vec<u8> {
    let mut style = CondStyle::default();
    let ty = o.field.and_then(|(to, f, _)| {
        let f = db.table_of((to & 0xFFF) as u32)?.field(f as u32)?;
        // (A summary's is not known.)
        (f.kind != FieldKind::Summary).then_some(f.data_type)
    });
    for k in &o.conditions {
        let Some(fx) = Effects::decode(&k.format).filter(Effects::is_on) else {
            continue;
        };
        if holds(db, k, value, ty, c) {
            style = style.then(fx.style());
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
        (prop::BACKGROUND_COLOR, style.fill.map(rgba)),
        // The fill shows: it takes the place of the style's gradient, which
        // is drawn over a colour.
        (
            prop::BACKGROUND_IMAGE,
            style.fill.map(|_| theme::Value::None),
        ),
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
        assert!(value_test(op::EMPTY, "", "").is_none());
    }

    /// LAY-05 §2.5: a condition's fill shows on an object whose style has
    /// a gradient; without one the gradient stays.
    #[test]
    fn conditional_fill_replaces_the_gradient() {
        use fmp12::layouts::Condition;
        let blue = theme::Value::Color(theme::Rgba {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        });
        let fill = theme::with_local_prop(
            &[],
            theme::SELF,
            theme::NORMAL,
            prop::BACKGROUND_COLOR,
            Some(&blue),
        );
        let file = include_bytes!("../../fmp12/assets/blank.fmp12").to_vec();
        let file = fmp12::File::from_bytes(file).unwrap();
        let db = Database::load(&file).unwrap();
        let one = fmp12::calc::compile("1", 0, &crate::tests::NoNames).unwrap();
        let k = Condition {
            op: op::FORMULA,
            calc: Some(one.tokens),
            ..Default::default()
        };
        let o = LayoutObject {
            conditions: vec![Condition {
                format: k.with_style(&fill, 5),
                ..k
            }],
            ..Default::default()
        };
        let c = Context {
            table: 0,
            to: 0,
            record: None,
            found: None,
        };
        let style = theme::ObjectStyle::parse(&conditional_style(&db, &o, &Value::empty(), c));
        let own = &style.local[&(theme::SELF, theme::NORMAL)];
        assert_eq!(own[&prop::BACKGROUND_COLOR], blue);
        assert_eq!(own[&prop::BACKGROUND_IMAGE], theme::Value::None);
    }
}
