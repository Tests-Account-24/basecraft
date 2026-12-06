//! Runs every CAL-04 §3 vector of `cal04.tsv` (made by `extract_cal04.py`
//! from the spec) and prints a per-section summary.

use cal01::{
    Context, LocaleElements, MemoryContext, Outcome, UNCATCHABLE, Value, data_viewer, evaluate,
};
use std::collections::BTreeMap;

/// The fr-FR test file of §3, with the stored calculation fields `cE1`
/// (Number, `1/0`) and `cE2` (Date, `Date(1;1;0)`) in error.
fn file() -> (&'static LocaleElements, MemoryContext) {
    let table = "cal15_test";
    let fields = [
        (
            "Clé primaire",
            Value::Text("AA266BF6-9253-444F-90E0-43C8DEA465CE".into()),
        ),
        (
            "cE1",
            Value::Invalid {
                temporal: false,
                text: None,
            },
        ),
        (
            "cE2",
            Value::Invalid {
                temporal: true,
                text: None,
            },
        ),
    ];
    let ctx = MemoryContext {
        table: table.into(),
        fields: fields
            .into_iter()
            .map(|(f, v)| (table.to_string(), f.to_string(), v))
            .collect(),
        current_year: 2026,
        ..MemoryContext::default()
    };
    (fmlocale::fr_fr(), ctx)
}

fn text(t: String) -> String {
    match t.replace('\r', "¶") {
        t if t.is_empty() => "(empty)".into(),
        t => t,
    }
}

/// §3.1 notation: the text, then the code; `?` alone for a failure of the
/// whole expression.
fn wrapped(src: &str) -> String {
    let (loc, mut ctx) = file();
    let out = evaluate(src, loc, &mut ctx);
    match (&out.result, out.error) {
        (Err(_), UNCATCHABLE) => "?".into(),
        (Err(_), c) => format!("? (error {c})"),
        (Ok(_), 0) => text(out.text(loc)),
        (Ok(_), c) => format!("{} (code {c})", text(out.text(loc))),
    }
}

/// The Data Viewer display, with `$n` afterwards.
fn shown(src: &str) -> (String, String) {
    let (loc, mut ctx) = file();
    let s = data_viewer(src, loc, &mut ctx);
    (text(s), ctx.variable("$n", 1).to_text(loc))
}

fn outcome(src: &str) -> Outcome {
    let (loc, mut ctx) = file();
    evaluate(src, loc, &mut ctx)
}

fn expect(got: String, expected: &str) -> Result<(), String> {
    (got == expected)
        .then_some(())
        .ok_or(format!("got {got:?}"))
}

/// Checks one vector: `Ok(false)` when skipped.
fn check(section: &str, id: &str, src: &str, a: &str, b: &str, c: &str) -> Result<bool, String> {
    let loc = fmlocale::fr_fr();
    match section {
        // Exp(1000): FileMaker's digits are right to about 43 significant
        // digits only, its Exp kernel being less precise than cal02's exact
        // one (CAL-02). Checked: no error, 435 integer digits, the first 40.
        "3.1" if id == "EP55" => {
            let got = wrapped(src);
            let int = |t: &str| t.split(',').next().unwrap_or("").len();
            if int(&got) != int(a) || got[..40] != a[..40] {
                return Err(format!("got {got:?}"));
            }
        }
        "3.1" => expect(wrapped(src), a)?,
        "3.2" => {
            if a != "—" {
                expect(wrapped(src), a)?;
            }
            if b != "—" {
                let (shown_value, err) = match b.split_once(" (EvaluationError: ") {
                    Some((v, e)) => (v, Some(e.trim_end_matches(')'))),
                    None => (b, None),
                };
                expect(shown(src).0, shown_value)?;
                if let Some(e) = err {
                    let got = match outcome(src).error {
                        UNCATCHABLE => "?".to_string(),
                        c => c.to_string(),
                    };
                    expect(got, e)?;
                }
            }
        }
        "3.2r" => {
            let (s, n) = shown(src);
            expect(s, a)?;
            expect(n, b)?;
        }
        "3.3" => {
            let num = outcome(&format!("GetAsNumber({src})"));
            let out = outcome(src);
            expect(text(out.text(loc)), a)?;
            expect(text(num.text(loc)), b)?;
            expect(out.error.to_string(), c)?;
        }
        // Find requests are FND's, layout display LAY's.
        _ if src.starts_with("Find mode") || src.starts_with("Layout") => return Ok(false),
        _ => expect(shown(src).0, a)?,
    }
    Ok(true)
}

fn run() {
    let tsv = include_str!("cal04.tsv");
    let mut summary: BTreeMap<String, [u32; 3]> = BTreeMap::new();
    let mut failures = Vec::new();
    for line in tsv.lines().skip(1) {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let f: Vec<&str> = line.split('\t').collect();
        let entry = summary.entry(f[0].to_string()).or_default();
        match check(f[0], f[1], f[2], f[3], f[4], f[5]) {
            Ok(true) => entry[0] += 1,
            Ok(false) => entry[2] += 1,
            Err(why) => {
                entry[1] += 1;
                failures.push(format!(
                    "{} {} {:?}: expected {:?}, {why}",
                    f[0],
                    f[1],
                    f[2],
                    &f[3..]
                ));
            }
        }
    }
    println!("CAL-04 vectors (section: passed / failed / skipped)");
    for (s, [p, fl, sk]) in &summary {
        println!("  §{s}: {p} / {fl} / {sk}");
    }
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} vectors failed", failures.len());
}

#[test]
fn cal04_vectors() {
    // 283 nested `Evaluate`s need about 4 MB of stack in a debug build.
    std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}
