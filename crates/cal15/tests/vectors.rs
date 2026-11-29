//! Runs every test vector of CAL-15 §3 (transcribed in `vectors.tsv`).
//!
//! Columns follow the spec's method: Text = GetAsText(E), Number =
//! GetAsNumber(E), Err = EvaluationError(E). Vectors flagged `rejected`
//! ("formula rejected") are skipped; vectors flagged `nr` ("not
//! reproduced") are checked against the prescribed behaviour, error 500.

use cal15::eval::evaluate;
use cal15::{Ctx, Locale, Num, Value, call};
use std::collections::BTreeMap;

const TSV: &str = include_str!("vectors.tsv");

fn ctx(locale: Locale) -> Ctx {
    Ctx {
        locale,
        current_year: 2026,
    }
}

/// Stored calculation fields of §3 *Method* (SF vectors).
fn field(locale: Locale, name: &str) -> Option<Value> {
    let (formula, as_text) = match (locale, name) {
        (Locale::FrFr, "cD") => ("GetAsDate(\"31.12.2019\")", false),
        (Locale::FrFr, "cT") => ("GetAsDate(\"31.12.2019\")", true),
        (Locale::FrFr, "cY") => ("Date(25;1;-1)", false),
        (Locale::EnUs, "cTm") => ("GetAsTime(\"2:30 PM\")", false),
        (Locale::EnUs, "cTx") => ("GetAsTime(\"2:30 PM\")", true),
        _ => return None,
    };
    let c = ctx(locale);
    let v = evaluate(formula, &c, &|_| None).ok()?;
    // A field of the formula's own type keeps the value (and its display
    // attribute, §2.1); a text field holds its text form.
    Some(if as_text {
        call("GetAsText", &[v], &c)
    } else {
        v
    })
}

fn parse_num(cell: &str) -> Option<Num> {
    let sep = if cell.contains(',') { ',' } else { '.' };
    Num::parse_exact(cell, sep)
}

/// Returns `Ok(true)` if passed, `Ok(false)` if skipped, `Err` on failure.
fn check(cols: &[&str]) -> Result<bool, String> {
    let (loc, expr, flags) = (cols[0], cols[2], cols[6]);
    let flags: Vec<&str> = flags.split(',').collect();
    if flags.contains(&"rejected") {
        return Ok(false);
    }
    let (text, number, err) = if flags.contains(&"nr") {
        ("?", "?", "500")
    } else {
        (cols[3], cols[4], cols[5])
    };
    let locale = if loc == "fr-FR" {
        Locale::FrFr
    } else {
        Locale::EnUs
    };
    let c = ctx(locale);
    let v = evaluate(expr, &c, &|name| field(locale, name)).map_err(|e| format!("{e:?}"))?;

    let got_text = match &v {
        Value::Error(_) => "?".to_string(),
        v => v.to_text(locale),
    };
    let want_text = if text == "(empty)" { "" } else { text };
    let got_err = match v {
        Value::Error(e) => e.to_string(),
        _ => "0".to_string(),
    };
    let got_num = call("GetAsNumber", &[v], &c);
    let num_ok = match number {
        "out of scope (CAL-02)" => true,
        "?" => matches!(got_num, Value::Error(_)),
        "(empty)" => got_num == Value::empty(),
        n => matches!((&got_num, parse_num(n)), (Value::Number(g), Some(w)) if *g == w),
    };
    if got_text == want_text && got_err == err && num_ok {
        Ok(true)
    } else {
        Err(format!(
            "got text {got_text:?} number {got_num:?} err {got_err}; want {want_text:?} / {number} / {err}"
        ))
    }
}

#[test]
fn spec_vectors() {
    // subsection -> (passed, skipped, failed)
    let mut summary: BTreeMap<String, (u32, u32, u32)> = BTreeMap::new();
    let mut failures = Vec::new();
    for line in TSV.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 7, "bad TSV line {line}");
        let sec = cols[6].split(',').next().unwrap_or("?");
        let origin = if cols[6].contains("inherited") {
            " inherited"
        } else {
            ""
        };
        let key = format!("{} {}{origin}", sec.trim_start_matches('s'), cols[0]);
        let e = summary.entry(key).or_default();
        match check(&cols) {
            Ok(true) => e.0 += 1,
            Ok(false) => e.1 += 1,
            Err(msg) => {
                e.2 += 1;
                failures.push(format!("{} {} `{}`: {msg}", cols[0], cols[1], cols[2]));
            }
        }
    }
    let mut keys: Vec<&String> = summary.keys().collect();
    keys.sort_by_key(|k| {
        let n = k.trim_start_matches("3.").split(' ').next().unwrap_or("");
        (n.parse::<u32>().unwrap_or(0), (*k).clone())
    });
    let (mut tp, mut ts, mut tf) = (0, 0, 0);
    println!(
        "{:<24} {:>6} {:>7} {:>6}",
        "section", "passed", "skipped", "failed"
    );
    for k in keys {
        let (p, s, f) = summary[k];
        println!("{k:<24} {p:>6} {s:>7} {f:>6}");
        (tp, ts, tf) = (tp + p, ts + s, tf + f);
    }
    println!("{:<24} {tp:>6} {ts:>7} {tf:>6}", "total");
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} vector(s) failed", failures.len());
}
