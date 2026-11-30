//! CAL-02 v1.5 §3.13: the text comparison key of `= ≠ < > ≤ ≥`, through
//! the cal01 evaluator (French file). Results separated by `; ` are from
//! one spec cell.
#![allow(clippy::unwrap_used)]

use cal01::{MemoryContext, Value};

fn dv(srcs: &[&str]) -> String {
    let loc = fmlocale::fr_fr();
    let t = |s: &str| Value::Text(s.into());
    // T18/T19: field values. The index language of `t` (Français) and
    // `tU` (Unicode) is not part of the comparison, so it is not modelled.
    let fields = [
        ("t1", "Marie"),
        ("t2", "MARIE"),
        ("tU1", "Marie"),
        ("tU2", "MARIE"),
        ("s1", "Straße"),
        ("s2", "strasse"),
        ("e1", "élève"),
        ("e2", "Eleve"),
    ];
    let mut ctx = MemoryContext {
        table: "sum".into(),
        fields: fields
            .iter()
            .map(|(f, v)| ("sum".to_string(), f.to_string(), t(v)))
            .collect(),
        ..MemoryContext::default()
    };
    srcs.iter()
        .map(|s| cal01::evaluate(s, loc, &mut ctx).text(loc))
        .collect::<Vec<_>>()
        .join("; ")
}

#[test]
fn text_comparison_key() {
    let vectors: &[(&str, &[&str], &str)] = &[
        ("T01", &[r#""æ" = "ae""#], "0"),
        ("T02", &[r#""Æ" = "AE""#], "0"),
        ("T03", &[r#""œ" = "oe""#], "0"),
        ("T04", &[r#""ß" = "ss""#], "0"),
        ("T05", &[r#""a" = "A""#], "1"),
        ("T06", &[r#""é" = "e""#], "1"),
        ("T07", &[r#""e" < "é""#], "0"),
        ("T08", &[r#""ae" < "æ""#], "1"),
        ("T09", &[r#""æ" < "af""#], "0"),
        ("T10", &[r#""æ" ≠ "ae""#], "1"),
        ("T11", &[r#""æ" > "ad""#], "1"),
        ("T12", &[r#""ß" < "st""#], "0"),
        ("T13", &[r#""ss" < "ß""#], "1"),
        (
            "T14",
            &[r#""MARIE" = "Marie""#, r#""Marie" = "marié""#],
            "1; 1",
        ),
        (
            "T15",
            &[
                r#""a" < "B""#,
                r#""B" < "a""#,
                r#""a" < "A""#,
                r#""A" < "a""#,
            ],
            "1; 0; 0; 0",
        ),
        (
            "T16",
            &[
                r#""æ" < "b""#,
                r#""æ" < "z""#,
                r#""z" < "æ""#,
                r#""æ" = "Æ""#,
            ],
            "1; 1; 0; 1",
        ),
        ("T17", &[r#""ß" < "t""#, r#""œ" < "p""#], "1; 1"),
        ("T18", &["t1 = t2", "tU1 = tU2"], "1; 1"),
        ("T19", &["s1 = s2", "e1 = e2"], "0; 1"),
        // §2.9: `æ ≥ af`, `ß ≥ st`, `æ ≥ ae`, `Straße` = `strasse` false.
        (
            "§2.9",
            &[
                r#""æ" ≥ "af""#,
                r#""ß" ≥ "st""#,
                r#""Straße" = "strasse""#,
                r#""ẞ" = "ß""#,
            ],
            "1; 1; 0; 1",
        ),
        // §2.9 precedence trap: `&` binds tighter, so "æ" is compared with
        // "ae#" (false), not ("æ" = "ae") & "#" (`0#`).
        (
            "precedence",
            &[r##""æ" = "ae" & "#""##, r##""ae#" = "ae" & "#""##],
            "0; 1",
        ),
    ];
    let mut failures = Vec::new();
    for (id, srcs, want) in vectors {
        let got = dv(srcs);
        if got != *want {
            failures.push(format!("{id}: expected {want}, got {got}"));
        }
    }
    println!(
        "CAL-02 §3.13: {}/{} pass",
        vectors.len() - failures.len(),
        vectors.len()
    );
    assert!(failures.is_empty(), "{failures:#?}");
}
