//! Runs every CAL-12 §3 vector of `cal12.tsv` (made by `extract_cal12.py`
//! from the spec), in fr-FR and en-US, and prints a per-function summary.
//!
//! Each expression is evaluated as by `Evaluate`: the visible text of the
//! result and its `EvaluationError` are compared. `Random` is seeded; the
//! vectors whose values vary between runs (RN04, RN05, RN07) check
//! properties: the range, the mean and the digit counts.

use cal01::{MemoryContext, evaluate};
use std::collections::BTreeMap;

/// A number text of either locale as `f64`.
fn num(s: &str) -> f64 {
    s.replace(',', ".").parse().unwrap_or(f64::NAN)
}

/// The property a varying `Random` vector must have.
fn property(id: &str, got: &str) -> bool {
    match id {
        "RN04" => {
            let f: BTreeMap<&str, &str> =
                got.split(' ').filter_map(|kv| kv.split_once('=')).collect();
            let (mn, mx) = (num(f["min"]), num(f["max"]));
            let ml: usize = f["maxlen"].parse().unwrap_or(0);
            mn > 0.0
                && mn < 0.01
                && mx > 0.99
                && mx < 1.0
                && (21..=26).contains(&ml)
                && f["bad"] == "0"
        }
        "RN05" => (0.45..=0.55).contains(&num(got)),
        _ => matches!(got, "20" | "21"),
    }
}

fn check(id: &str, locale: &str, src: &str, text: &str, error: &str) -> Result<(), String> {
    let loc = if locale == "fr" {
        fmlocale::fr_fr()
    } else {
        fmlocale::en_us()
    };
    let mut ctx = MemoryContext {
        current_year: 2026,
        seed: Some(12),
        ..MemoryContext::default()
    };
    let out = evaluate(src, loc, &mut ctx);
    let got = (out.text(loc), out.error.to_string());
    let ok = if matches!(id, "RN04" | "RN05" | "RN07") {
        got.1 == "0" && property(id, &got.0)
    } else {
        got.0 == text && got.1 == error
    };
    if ok {
        Ok(())
    } else {
        Err(format!("got {got:?}"))
    }
}

#[test]
fn cal12_vectors() {
    let tsv = include_str!("cal12.tsv");
    let mut summary: BTreeMap<&str, [u32; 2]> = BTreeMap::new();
    let mut failures = Vec::new();
    for line in tsv.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        let entry = summary.entry(f[0]).or_default();
        match check(f[1], f[2], f[3], f[4], f[5]) {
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
    println!("CAL-12 vectors, fr-FR and en-US (function: passed / failed)");
    for (g, [p, fl]) in &summary {
        println!("  {g}: {p} / {fl}");
    }
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} vectors failed", failures.len());
}

/// Unseeded draws differ, and a seed repeats its sequence.
#[test]
fn random_seeding() {
    let loc = fmlocale::fr_fr();
    let draw = |seed| {
        let mut ctx = MemoryContext {
            seed,
            ..MemoryContext::default()
        };
        evaluate("Random", loc, &mut ctx).text(loc)
    };
    assert_eq!(draw(Some(7)), draw(Some(7)));
    assert_ne!(draw(None), draw(None));
}
