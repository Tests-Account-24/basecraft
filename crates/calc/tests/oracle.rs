//! Expressions evaluated by FileMaker Pro 26 (tools/oracle/calc_oracle.ps1)
//! and checked against `calc`. oracle.tsv: expression TAB result [TAB
//! EvaluationError when not 0, `?` when EvaluationError itself failed];
//! results escape \\ \t \r \n. The results come from a copy of the English
//! Tasks starter template (en_US formats). Rows after the "# known
//! differences" line are reported, not failed.

/// What FileMaker Pro 26.0.1 gives on a Mac, where the last digit differs
/// from its result on Windows. `calc` takes `Tan`, `Asin` and `Acos` from the
/// system, and on a Mac they give these digits too.
const ON_A_MAC: [(&str, &str); 5] = [
    ("Tan ( 1 )", "1.5574077246549021"),
    ("Acos ( 0.5 )", "1.0471975511965976"),
    ("Asin ( 0.5 )", ".5235987755982988"),
    ("Tan ( 0.7 )", ".8422883804630793"),
    ("Tan ( Pi / 6 )", ".5773502691896256"),
];

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

#[test]
fn filemaker_oracle() {
    // FileMaker's answers are of 2026: `3/3` and `1/1/57` follow the year.
    fmlocale::set_clock(|| std::time::Duration::from_secs(1_797_292_800));
    let tsv = include_str!("oracle.tsv");
    let (mut n, mut known, mut failures, mut still_differ) = (0, false, vec![], 0);
    for line in tsv.lines() {
        if line.starts_with("# known differences") {
            known = true;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut cols = line.split('\t');
        let src = cols.next().unwrap();
        let mut want = unescape(cols.next().unwrap_or(""));
        if cfg!(target_os = "macos")
            && let Some((_, mac)) = ON_A_MAC.iter().find(|(s, _)| *s == src)
        {
            want = (*mac).to_string();
        }
        let want_err = cols.next().unwrap_or("0");
        n += 1;
        let mut ctx = calc::MemoryContext::default();
        let (got, err) = match calc::evaluate_with_code(src, &mut ctx) {
            Ok((v, code)) => (v.to_text(), code),
            Err(e) => ("?".to_string(), e.code),
        };
        let err_ok = err.to_string() == want_err || (want_err == "?" && err != 0);
        if got == want && err_ok {
            if known {
                println!("known row now passes: {src}");
            }
            continue;
        }
        if known {
            still_differ += 1;
            println!(
                "known: {src}\n    FileMaker {want:?} ({want_err})\n    calc      {got:?} ({err})"
            );
        } else {
            failures.push(format!(
                "{src}\n    FileMaker {want:?} (error {want_err})\n    calc      {got:?} (error {err})"
            ));
        }
    }
    println!("{n} oracle rows; {still_differ} known differences");
    assert!(
        failures.is_empty(),
        "{} of {n} oracle rows differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
