//! The CAL-02 test vectors (`crates/cal02/tests/vectors.tsv`) run through
//! calc's public `evaluate_with_code` in fr-FR and en-US, with the rules of
//! cal02's own test: `not run` cells are skipped; the result cell is the
//! text of the result, `error n` when EvaluationError is n ≠ 0, `?` for
//! error 0; the en-US expression is its own column when given, else the
//! fr-FR form with `,` swapped for `.` outside quotes; decimal-family
//! results (`Exp`, `Ln`, `Log`, `Sqrt`, non-integer `^`, `Pi`) compare to
//! 28 significant digits, shortened results (`… (n digits)`) by their
//! prefix and digit count.

use cal02::{Decimal, Locale, text_to_number};
use calc::MemoryContext;

const TSV: &str = include_str!("../../cal02/tests/vectors.tsv");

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

fn decimal_family(expr: &str) -> bool {
    let e = expr.to_ascii_lowercase().replace(' ', "");
    ["exp", "ln(", "log", "sqrt", "pi", "^0", "^(1/"]
        .iter()
        .any(|f| e.contains(f))
}

/// The significant digits of a number's text (mantissa only).
fn sig_digits(t: &str) -> String {
    let m = t.split(['E', 'e']).next().unwrap_or("");
    let d: String = m.chars().filter(char::is_ascii_digit).collect();
    d.trim_start_matches('0').to_string()
}

fn parse_number(t: &str, loc: &Locale) -> Option<Decimal> {
    Some(text_to_number(t, loc).ok()??.value().clone())
}

/// `got` within one unit of the 28th significant digit of `expected`.
fn close_28(expected: &str, got: &str, loc: &Locale) -> bool {
    let (Some(a), Some(b)) = (parse_number(expected, loc), parse_number(got, loc)) else {
        return false;
    };
    let (digits, e) = a.digits();
    let unit = digits.len() as i64 + e - 28;
    let Some(bound) = parse_number(&format!("1e{unit}"), loc) else {
        return false;
    };
    a.sub(&b).abs() <= bound
}

/// cal02's own comparison of a result cell.
fn matches(expr: &str, expected: &str, got: &str, loc: &Locale) -> bool {
    if expected == got {
        return true;
    }
    let dec = decimal_family(expr);
    if let Some((prefix, rest)) = expected.split_once('…') {
        let (p, g) = (sig_digits(prefix), sig_digits(got));
        if dec {
            return g.len() >= 28 && p.get(..28) == g.get(..28);
        }
        let n: usize = rest
            .trim()
            .trim_start_matches('(')
            .trim_end_matches(" digits)")
            .parse()
            .unwrap_or(0);
        let all = got.chars().filter(char::is_ascii_digit).count();
        return g.starts_with(&p) && all == n;
    }
    dec && sig_digits(expected).len() > 28 && close_28(expected, got, loc)
}

/// CAL-02 §2.10: a container is the number 0, whatever its name's digits.
#[test]
fn a_containers_name_is_no_number() {
    let us = fmlocale::en_us();
    let file = "Base64Decode ( \"aGk=\" ; \"IMG_1234.jpg\" )";
    assert_eq!(run(&format!("GetAsNumber ( {file} )"), us), "0");
    assert_eq!(run(&format!("{file} + 5"), us), "5");
    assert_eq!(run(&format!("GetAsText ( {file} )"), us), "IMG_1234.jpg");
}

#[test]
fn cal02_vectors_through_calc() {
    let (mut passed, mut skipped, mut failures) = (0, 0, vec![]);
    for line in TSV.lines().skip(1) {
        let [_, id, expr, fr, en, en_expr] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("malformed line: {line}");
        };
        let en_src = if en_expr.is_empty() {
            en_us_form(expr)
        } else {
            en_expr.to_string()
        };
        for (loc, locale, l02, src, want) in [
            (
                "fr-FR",
                fmlocale::fr_fr(),
                Locale::FR_FR,
                expr.to_string(),
                fr,
            ),
            ("en-US", fmlocale::en_us(), Locale::EN_US, en_src, en),
        ] {
            if want == "not run" {
                skipped += 1;
                continue;
            }
            let want = if want == "(empty)" { "" } else { want };
            // On a Mac `Asin` ends in another digit, in FileMaker too.
            let mac = want.replace("8926E+29", "8815E+29");
            let want = if cfg!(target_os = "macos") && id == "QC18" {
                &mac
            } else {
                want
            };
            let got = run(&src, locale);
            let line = format!("{id} [{loc}] {src}: want {want:?}, got {got:?}");
            if matches(&src, want, &got, &l02) {
                passed += 1;
            } else {
                failures.push(line);
            }
        }
    }
    println!(
        "calc via CAL-02 vectors: {passed} passed, {skipped} skipped, {} failed",
        failures.len()
    );
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} vector(s) failed", failures.len());
}
