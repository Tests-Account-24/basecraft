//! CAL-40 v1.0 through calc: custom functions run on cal01's evaluator
//! ([`calc::evaluate`] and its bridge), with calc's variables, fields and
//! `Get`. The §3 vectors U01–U09 and the §2 examples, in one session of
//! the file `c40` (variables persist from one expression to the next).
#![allow(clippy::unwrap_used, clippy::panic)]

use calc::{CustomFunction, MemoryContext, Value};
use std::sync::Arc;

/// The 11 functions of §3, on layout `fnd` whose record has an empty `t`.
fn c40() -> MemoryContext {
    let mut c = MemoryContext::default().with_field("fnd::t", vec![Value::empty()]);
    c.flags.insert("layouttablename".into(), Value::text("fnd"));
    for (name, params, body) in [
        ("vL", "", "Let ( $v = $v + 1 ; $v )"),
        ("vG", "", "Let ( $$g = $$g + 1 ; $$g )"),
        ("pSh", "x", "Let ( x = x * 10 ; x )"),
        ("eP", "x", "Evaluate ( \"x\" )"),
        ("eA", "", "Evaluate ( \"aa\" )"),
        ("lz", "x", "1"),
        ("lzIf", "x", "If ( 0 ; x ; \"n\" )"),
        ("eDiv", "", "1 / 0"),
        ("eLE", "", "Evaluate ( \"1 +\" )"),
        ("twice", "x", "x & x"),
        ("fld", "", "fnd::t & \"|\" & Get ( LayoutTableName )"),
    ] {
        let params = params
            .split(';')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect();
        let f = CustomFunction::new(name, params, body, &|_| None);
        c.custom.insert(name.to_lowercase(), Arc::new(f));
    }
    c
}

/// Error 102 as the Data Viewer shows it (§2.4): the whole result, also
/// when the error sits inside `&` (the code `EvaluationError` reads).
const MISSING: &str = "<102>";

fn run(ctx: &mut MemoryContext, src: &str) -> String {
    match calc::evaluate_with_code(src, ctx) {
        Ok((_, 102)) => MISSING.into(),
        Ok((v, _)) => v.to_text(),
        Err(e) if e.code == 102 => MISSING.into(),
        Err(e) => format!("<{}>", e.code),
    }
}

#[test]
fn cal40_vectors() {
    let vectors = [
        (
            "U01",
            "Let ( $$s = 0 ; \"\" ) & lz ( Let ( $$s = 1 ; 0 ) ) & \"/\" & $$s",
            "1/1",
        ),
        (
            "U02",
            "Let ( $$c = 0 ; \"\" ) & twice ( Let ( $$c = $$c + 1 ; $$c ) ) & \"/\" & $$c",
            "11/1",
        ),
        ("U03", "Let ( x = 99 ; pSh ( 2 ) & \"/\" & x )", "20/99"),
        ("U04", "Let ( $v = 10 ; vL & \"/\" & $v )", "11/11"),
        ("U05", "EvaluationError ( eP ( 7 ) )", "102"),
        ("U06", "Let ( $aa = 5 ; Evaluate ( \"$aa\" ) )", "5"),
        (
            "U07",
            "EvaluationError ( eLE ) & \"/\" & EvaluationError ( eDiv )",
            "1204/15",
        ),
        ("U08", "twice ( eDiv )", "??"),
        ("U09", "fld", "|fnd"),
        (
            "2.1 lzIf",
            "Let ( $$s2 = 0 ; \"\" ) & lzIf ( Let ( $$s2 = 1 ; 0 ) ) & \"/\" & $$s2",
            "n/1",
        ),
        (
            "2.1 empty",
            "twice ( \"\" ) & \"|\" & IsEmpty ( twice ( \"\" ) )",
            "|1",
        ),
        ("2.1 untyped", "pSh ( \"a\" )", "0"),
        ("2.2 rebind", "pSh ( 3 )", "30"),
        ("2.4 eP", "eP ( 7 )", MISSING),
        ("2.4 eP &", "eP ( 7 ) & \"+\"", MISSING),
        (
            "2.4 Let",
            "EvaluationError ( Let ( x = 7 ; Evaluate ( \"x\" ) ) )",
            "102",
        ),
        ("2.4 eA", "EvaluationError ( Let ( aa = 5 ; eA ) )", "102"),
        ("2.4 eA view", "Let ( aa = 5 ; eA )", MISSING),
        ("2.6 values", "eLE & \"/\" & eDiv", "?/?"),
    ];
    let mut ctx = c40();
    let fails: Vec<String> = vectors
        .iter()
        .filter_map(|(id, src, want)| {
            let got = run(&mut ctx, src);
            (got != *want).then(|| format!("{id}: {src}: want {want:?}, got {got:?}"))
        })
        .collect();
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

/// §2.3: `$` and `$$` variables are the caller's, and persist.
#[test]
fn cal40_variables() {
    let mut ctx = c40();
    for (src, want) in [
        ("vL & \"/\" & vL & \"/\" & $v", "1/2/2"),
        ("Let ( $v = 10 ; vL & \"/\" & $v )", "11/11"),
        ("vG & \"/\" & vG & \"/\" & $$g", "1/2/2"),
        ("$v & \"/\" & $$g", "11/2"),
    ] {
        assert_eq!(run(&mut ctx, src), want, "{src}");
    }
}
