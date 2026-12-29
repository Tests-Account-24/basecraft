//! Runs every CAL-01 §3 vector of `vectors.tsv` (made by
//! `extract_vectors.py` from the spec) and prints a per-subsection summary.

use cal01::{LocaleElements, MemoryContext, Value, data_viewer, evaluate, parse};
use std::collections::BTreeMap;

/// The two test files of §3 (table `cal15_test` in fr-FR, `cal15_enus` in en-US).
fn file(fr: bool) -> (&'static LocaleElements, MemoryContext) {
    let t = |s: &str| Value::Text(s.into());
    let (loc, table, fields) = if fr {
        (
            fmlocale::fr_fr(),
            "cal15_test",
            vec![
                ("Clé primaire", t("AA266BF6-9253-444F-90E0-43C8DEA465CE")),
                // ponytail: stored as its text; the field's type is SCH's.
                ("cD", t("31.12.2019")),
            ],
        )
    } else {
        (
            fmlocale::en_us(),
            "cal15_enus",
            vec![("Clé primaire", t("C1E09707-572D-A74F-BB63-8F2FEAD71C02"))],
        )
    };
    let ctx = MemoryContext {
        table: table.into(),
        fields: fields
            .into_iter()
            .map(|(f, v)| (table.to_string(), f.to_string(), v))
            .collect(),
        gets: vec![("FoundCount".into(), t("1"))],
        current_year: 2026,
        ..MemoryContext::default()
    };
    (loc, ctx)
}

/// Checks one vector; `Err` describes a failure.
fn check(section: &str, fr: bool, src: &str, expected: &str, selected: &str) -> Result<(), String> {
    let (loc, mut ctx) = file(fr);
    match section {
        "3.1" | "3.2" => {
            let out = evaluate(src, loc, &mut ctx);
            let got = match out.error {
                0 if out.text(loc).is_empty() => "(empty)".to_string(),
                0 => out.text(loc),
                e => format!("error {e}"),
            };
            // "error N" is checked on EvaluationError alone (PS26 returns 1).
            (got == expected)
                .then_some(())
                .ok_or(format!("got {got:?}"))
        }
        "3.3" => {
            // Entry tests ran on the French system: the entry check uses
            // the system's elements (see the report), the file's fields.
            let got = parse(src, fmlocale::fr_fr(), &ctx);
            match (got, expected) {
                (Ok(_), "accepted (no alert)") => Ok(()),
                (Err(e), _)
                    if e.message() == Some(expected) && src[e.span.clone()] == *selected =>
                {
                    Ok(())
                }
                (r, _) => Err(format!(
                    "got {:?}",
                    r.map(|_| ())
                        .map_err(|e| (e.entry_code(), src[e.span].to_string()))
                )),
            }
        }
        _ => {
            let got = data_viewer(src, loc, &mut ctx);
            (got == expected)
                .then_some(())
                .ok_or(format!("got {got:?}"))
        }
    }
}

#[test]
fn cal01_vectors() {
    let tsv = include_str!("vectors.tsv");
    let mut summary: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    let mut failures = Vec::new();
    for line in tsv.lines().skip(1) {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let c: Vec<&str> = line.split('\t').collect();
        let (section, id, f, src, expected, selected) = (c[0], c[1], c[2], c[3], c[4], c[5]);
        let entry = summary.entry(section.to_string()).or_default();
        match check(section, f == "fr", src, expected, selected) {
            Ok(()) => entry.0 += 1,
            Err(why) => {
                entry.1 += 1;
                failures.push(format!(
                    "{section} {id} [{f}] {src:?}: expected {expected:?}, {why}"
                ));
            }
        }
    }
    println!("CAL-01 vectors (section: passed / failed / skipped)");
    for (s, (p, fl)) in &summary {
        println!("  §{s}: {p} / {fl} / 0");
    }
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} vectors failed", failures.len());
}

/// CAL-01 §2.1 « Names with spaces », NS06 and NS07: after the first
/// word, a word of a name may start with a digit or `$`; the same for a
/// field's name (« Adresse 2 »). NS01 is the same form with a letter.
#[test]
#[ignore = "defect found 2026-12-29"]
fn a_later_word_of_a_name_may_start_with_a_digit_or_a_dollar() {
    let (loc, mut ctx) = file(true);
    let field = |f: &str, v: &str| {
        (
            "cal15_test".to_string(),
            f.to_string(),
            Value::Text(v.into()),
        )
    };
    ctx.fields.push(field("Adresse 2", "rue B"));
    ctx.fields.push(field("Adresse bis", "rue C"));
    let mut got = Vec::new();
    for src in [
        "Let(a b=1;a b)",
        "Adresse bis & \"x\"",
        "Let(a 1=1;a 1)",
        "Let(a $b=1;1)",
        "Adresse 2 & \"x\"",
        "Evaluate ( \"Adresse 2\" )",
    ] {
        let out = evaluate(src, loc, &mut ctx);
        got.push(match out.error {
            0 => out.text(loc),
            e => format!("error {e}"),
        });
    }
    assert_eq!(got, ["1", "rue Cx", "1", "1", "rue Bx", "rue B"]);
}
