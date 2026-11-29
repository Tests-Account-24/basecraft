//! The CAL-02 test vectors (`crates/cal02/tests/vectors.tsv`) run through
//! calc's public `evaluate_with_code` in fr-FR and en-US, with the skip
//! rules of cal02's own test: `not run` cells and the two en-US cells it
//! skips (TS24, TS25). The result cell is the text of the result, `error n`
//! when EvaluationError is n ≠ 0, `?` for error 0; the en-US expression
//! swaps `,` for `.` outside quotes.

use calc::MemoryContext;

const TSV: &str = include_str!("../../cal02/tests/vectors.tsv");

/// cal02's own skips: the cells contradict §2.4 and TN04.
const SKIPS: [(&str, &str); 2] = [("TS24", "en-US"), ("TS25", "en-US")];

/// Reported, not failed (both locales):
/// - CT02, CT08: containers are CAL-02 stand-ins (REC-08); calc keeps its
///   own container rules (no number, not a date: error 500).
/// - XT23 `GetAsNumber("abc") = 0`: calc has one empty value, the empty
///   text, so this compares as text; CAL-02's empty number compares as 0.
const KNOWN: [&str; 3] = ["CT02", "CT08", "XT23"];

fn run(src: &str, locale: calc::Locale) -> String {
    let mut ctx = MemoryContext {
        locale,
        ..Default::default()
    };
    match calc::evaluate_with_code(src, &mut ctx) {
        Ok((_, code)) if code != 0 => format!("error {code}"),
        Ok((v, _)) => v.to_text(),
        Err(e) if e.code == 0 => "?".into(),
        Err(e) => format!("error {}", e.code),
    }
}

fn en_us_form(fr: &str) -> String {
    let mut quoted = false;
    fr.chars()
        .map(|c| {
            if c == '"' {
                quoted = !quoted;
            }
            if c == ',' && !quoted { '.' } else { c }
        })
        .collect()
}

#[test]
fn cal02_vectors_through_calc() {
    let (mut passed, mut skipped, mut failures, mut known) = (0, 0, vec![], vec![]);
    for line in TSV.lines().skip(1) {
        let [_, id, expr, fr, en] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("malformed line: {line}");
        };
        for (loc, locale, src, want) in [
            ("fr-FR", fmlocale::fr_fr(), expr.to_string(), fr),
            ("en-US", fmlocale::en_us(), en_us_form(expr), en),
        ] {
            if want == "not run" || SKIPS.contains(&(id, loc)) {
                skipped += 1;
                continue;
            }
            let want = if want == "(empty)" { "" } else { want };
            let got = run(&src, locale);
            let line = format!("{id} [{loc}] {src}: want {want:?}, got {got:?}");
            if got == want {
                passed += 1;
            } else if KNOWN.contains(&id) {
                known.push(line);
            } else {
                failures.push(line);
            }
        }
    }
    println!(
        "calc via CAL-02 vectors: {passed} passed, {skipped} skipped, {} known differences, {} failed",
        known.len(),
        failures.len()
    );
    for k in &known {
        println!("KNOWN {k}");
    }
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} vector(s) failed", failures.len());
}
