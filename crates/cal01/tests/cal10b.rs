//! Runs every CAL-10b §3 vector of `cal10b.tsv` (made by `extract_cal10b.py`
//! from the spec), in fr-FR and en-US, and prints a per-function summary.
//!
//! Each expression is evaluated as by `Evaluate` (§3 *Method*): the visible
//! text of the result and its `EvaluationError` are compared.

use cal01::{MemoryContext, evaluate};
use std::collections::BTreeMap;

/// The visible text, with the spec's marks for return, line feed and tab;
/// a lone surrogate shows as `�`.
fn visible(t: &str) -> String {
    t.chars()
        .map(|c| match c {
            '\r' => '⏎',
            '\n' => '␊',
            '\t' => '⇥',
            c if (0x10_F800..=0x10_FFFF).contains(&(c as u32)) => '\u{FFFD}',
            c => c,
        })
        .collect()
}

fn check(locale: &str, src: &str, text: &str, error: &str) -> Result<(), String> {
    let loc = if locale == "fr" {
        fmlocale::fr_fr()
    } else {
        fmlocale::en_us()
    };
    let mut ctx = MemoryContext {
        current_year: 2026,
        ..MemoryContext::default()
    };
    let out = evaluate(src, loc, &mut ctx);
    let got = (visible(&out.text(loc)), out.error.to_string());
    if got.0 == text && got.1 == error {
        Ok(())
    } else {
        Err(format!("got {got:?}"))
    }
}

#[test]
fn cal10b_vectors() {
    let tsv = include_str!("cal10b.tsv");
    let mut summary: BTreeMap<&str, [u32; 2]> = BTreeMap::new();
    let mut failures = Vec::new();
    for line in tsv.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        let entry = summary.entry(f[0]).or_default();
        match check(f[2], f[3], f[4], f[5]) {
            Ok(()) => entry[0] += 1,
            Err(why) => {
                entry[1] += 1;
                failures.push(format!(
                    "{} {} {:?}: expected {:?} err {}, {why}",
                    f[1], f[2], f[3], f[4], f[5]
                ));
            }
        }
    }
    println!("CAL-10b vectors, fr-FR and en-US (function: passed / failed)");
    for (g, [p, fl]) in &summary {
        println!("  {g}: {p} / {fl}");
    }
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} vectors failed", failures.len());
}
