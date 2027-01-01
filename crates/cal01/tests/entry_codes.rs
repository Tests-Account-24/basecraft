//! CAL-01 §2.3 and §2.5: unfinished formulas, `Evaluate`'s trigger list,
//! an empty definition list, quoted names.

use cal01::{Expr, MemoryContext, Value, evaluate, parse};

fn ctx() -> MemoryContext {
    let v = || Value::Text("x".into());
    MemoryContext {
        table: "T".into(),
        fields: vec![
            ("T".into(), "a".into(), v()),
            ("Big-T".into(), "Clé primaire".into(), v()),
            ("T".into(), "p::q".into(), v()),
        ],
        current_year: 2026,
        ..MemoryContext::default()
    }
}

/// EC01–EC06, EC11, EC12, EC16–EC18, PC11.
#[test]
fn codes() {
    let loc = fmlocale::en_us();
    for (src, code) in [
        ("1 -", 1204),
        ("-", 1203),
        ("+", 1203),
        ("(", 1203),
        ("- (", 1203),
        ("(;", 1204),
        ("()", 1204),
        ("Abs(", 1204),
        ("not not", 1203),
        ("1 *", 1204),
        ("Let([];1)", 0),
        ("Let([;];1)", 1204),
        ("1 &", 1204),
        ("1 <", 1204),
        ("Evaluate(\"1\";2;3)", 1204),
        ("Evaluate(\"1\";[a;2])", 1204),
        ("Evaluate(\"1\";[a;a])", 0),
        ("Evaluate(\"1\";a)", 0),
        // LK06 read by Evaluate: a FileMaker code, not an internal marker.
        ("Evaluate(\"Lookup ( T::a )\")", 103),
        ("Evaluate(\"Lookup ( a )\")", 103),
    ] {
        assert_eq!(evaluate(src, loc, &mut ctx()).error, code, "{src}");
    }
}

/// §2.1: a quoted part runs to its `}`, whatever it holds; what follows a
/// quoted occurrence is a name as any other.
#[test]
fn quoted_names() {
    let loc = fmlocale::en_us();
    for (src, t, n) in [
        ("${Big-T}::Clé primaire", Some("Big-T"), "Clé primaire"),
        ("${Big-T}::${Clé primaire}", Some("Big-T"), "Clé primaire"),
        ("${p::q}", None, "p::q"),
        ("T::${p::q}", Some("T"), "p::q"),
    ] {
        let want = Expr::Field {
            table: t.map(Into::into),
            name: n.into(),
        };
        assert_eq!(parse(src, loc, &ctx()), Ok(want), "{src}");
    }
}
