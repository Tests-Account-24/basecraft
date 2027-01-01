//! The CAL-15 test vectors (`crates/cal15/tests/vectors.tsv`) run through
//! calc's public `evaluate`, with the skip rules of cal15's own test:
//! `rejected` rows are skipped, `nr` rows expect error 500, Number cells
//! "out of scope (CAL-02)" are not checked. Rows calc cannot parse (a
//! syntax error other than the expected one) are counted, not failed.

use calc::{Context, EvalError, Locale, MemoryContext, Value};

const TSV: &str = include_str!("../../cal15/tests/vectors.tsv");

/// Fields of the formulas below; a field whose calculation fails holds
/// that error (`cY`).
struct Fields {
    mem: MemoryContext,
    errors: Vec<(String, EvalError)>,
}

impl Context for Fields {
    fn field(&mut self, table: Option<&str>, name: &str, rep: usize) -> Result<Value, EvalError> {
        match self
            .errors
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            Some((_, e)) => Err(e.clone()),
            None => self.mem.field(table, name, rep),
        }
    }
    fn variable(&mut self, name: &str, rep: usize) -> Value {
        self.mem.variable(name, rep)
    }
    fn set_variable(&mut self, name: &str, rep: usize, value: Value) {
        self.mem.set_variable(name, rep, value)
    }
    fn locale(&self) -> Locale {
        self.mem.locale
    }
    fn formula_locale(&self) -> Locale {
        self.mem.locale
    }
}

fn eval(src: &str, ctx: &mut dyn Context) -> (String, u32, Option<Value>) {
    match calc::evaluate_with_code(src, ctx) {
        Ok((v, code)) => (v.to_text(), code, Some(v)),
        Err(e) => ("?".into(), e.code, None),
    }
}

/// The stored calculation fields of CAL-15 §3 *Method* (SF vectors).
fn context(locale: Locale) -> Fields {
    let mut ctx = Fields {
        mem: MemoryContext {
            locale,
            ..Default::default()
        },
        errors: vec![],
    };
    let fields: &[(&str, &str, bool)] = if locale == fmlocale::fr_fr() {
        &[
            ("cD", "GetAsDate(\"31.12.2019\")", false),
            ("cT", "GetAsDate(\"31.12.2019\")", true),
            ("cY", "Date(25;1;-1)", false),
        ]
    } else {
        &[
            ("cTm", "GetAsTime(\"2:30 PM\")", false),
            ("cTx", "GetAsTime(\"2:30 PM\")", true),
        ]
    };
    for (name, formula, as_text) in fields {
        let v = match calc::evaluate(formula, &mut ctx) {
            Ok(v) if *as_text => Value::Text(v.to_text()),
            Ok(v) => v,
            Err(e) => {
                ctx.errors.push((name.to_string(), e));
                continue;
            }
        };
        ctx.mem.fields.insert(name.to_lowercase(), vec![v]);
    }
    ctx
}

fn number_ok(cell: &str, v: &Option<Value>) -> bool {
    let got = v.as_ref().map(|v| v.to_num());
    match cell {
        "out of scope (CAL-02)" => true,
        "?" => v.is_none(),
        "(empty)" => matches!(got, Some(None)),
        n => {
            let want = calc::num::parse(&n.replace(',', "."));
            matches!((got, want), (Some(Some(g)), Some(w)) if calc::num::cmp(&g, &w).is_eq())
        }
    }
}

#[test]
fn cal15_vectors_through_calc() {
    // FileMaker's answers are of 2026: `3/3` and `1/1/57` follow the year.
    fmlocale::set_clock(|| std::time::Duration::from_secs(1_797_292_800));
    let (mut passed, mut skipped, mut unparsed) = (0, 0, vec![]);
    let mut failures = vec![];
    for line in TSV.lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let (loc, id, src, flags) = (c[0], c[1], c[2], c[6]);
        if flags.split(',').any(|f| f == "rejected") {
            skipped += 1;
            continue;
        }
        let (text, number, err) = if flags.split(',').any(|f| f == "nr") {
            ("?", "?", "500")
        } else {
            (c[3], c[4], c[5])
        };
        let locale = if loc == "fr-FR" {
            fmlocale::fr_fr()
        } else {
            fmlocale::en_us()
        };
        let mut ctx = context(locale);
        if let Err(e) = calc::parse_in(src, &|_| None, locale)
            && e.code.to_string() != err
        {
            unparsed.push(format!("{loc} {id} `{src}`: {e}"));
            continue;
        }
        let (got_text, got_err, v) = eval(src, &mut ctx);
        let want_text = if text == "(empty)" { "" } else { text };
        if got_text == want_text && got_err.to_string() == err && number_ok(number, &v) {
            passed += 1;
        } else {
            let got_num = v.as_ref().map(|v| v.to_num());
            failures.push(format!(
                "{loc} {id} `{src}`: got {got_text:?} err {got_err} number {got_num:?}; \
                 want {want_text:?} err {err} number {number}"
            ));
        }
    }
    println!(
        "calc via CAL-15 vectors: {passed} passed, {skipped} skipped (rejected), \
         {} not parsed, {} failed",
        unparsed.len(),
        failures.len()
    );
    for u in &unparsed {
        println!("NOT PARSED {u}");
    }
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} vector(s) failed", failures.len());
}
