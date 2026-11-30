//! SCH-07 v1.3 §3 evaluation vectors K01–K14, Q01–Q20 and Q30: the custom
//! functions of the test file `cf`, given as text through
//! [`Context::custom_function`], each vector its own test, and
//! `sch07_summary` printing them all (`--nocapture`). The fields `kA` and
//! `kB` are calculation fields whose formulas call `cfA` (renamed `cfZ`)
//! and `cfB`.
//!
//! Every evaluation runs on an ordinary thread (2 MiB of stack): calls run
//! on a heap work stack, so `cfR ( 49998 )`, 49 999 nested calls, needs no
//! large native stack, optimised or not.
#![allow(clippy::panic)]

use cal01::{
    Context, CustomFunction, LocaleElements, MAX_CUSTOM_DEPTH, MemoryContext, UNCATCHABLE, Value,
    data_viewer, evaluate,
};

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

fn cf(name: &str, params: &[&str], body: &str) -> CustomFunction {
    CustomFunction {
        name: name.into(),
        params: params.iter().map(|p| p.to_string()).collect(),
        body: body.into(),
    }
}

/// The file `cf`: the functions after session 1, or after session 2
/// (G01–G04: `cfA` → `cfZ`, `x` → `p` in `cfB`, `cfC` deleted, `cfD`
/// and `cfE` added).
struct Cf {
    mem: MemoryContext,
    functions: Vec<CustomFunction>,
}

impl Cf {
    fn session(n: u8) -> Self {
        let r = cf("cfR", &["n"], "If ( n <= 0 ; 0 ; n + cfR ( n - 1 ) )");
        let echo = cf("Écho", &["élément"], "élément // commentaire");
        let mut functions = if n != 2 && n != 4 {
            vec![
                cf("cfA", &[], "1 + 2"),
                cf("cfB", &["x", "y"], "x & \"-\" & y"),
                r,
                cf("cfC", &[], "cfA * 10"),
                echo,
            ]
        } else {
            vec![
                cf("cfZ", &[], "1 + 2"),
                cf("cfB", &["p", "y"], "p & \"-\" & y"),
                r,
                echo,
                cf("cfD", &[], "cfB ( \"a\" ; \"b\" )"),
                cf("cfE", &[], "\"e\""),
            ]
        };
        if n == 3 {
            // The v1.1 and v1.2 sessions (H03–H08, Q01).
            functions.extend([
                cf("cfH", &[], "7"),
                cf("cfI", &[], "cfH + 2"),
                cf("cfJ", &[], "cfB ( \"a\" ; \"b\" ) & \"!\""),
                cf("cfK", &[], "Let ( v = 1 ; cfB ( \"a\" ; \"b\" ) )"),
                cf(
                    "cfT",
                    &["n", "acc"],
                    "If ( n ≤ 0 ; acc ; cfT ( n - 1 ; acc + n ) )",
                ),
                cf("oLE1", &[], "1 ≤ 2"),
                cf("oLE2", &[], "1 <= 2"),
                cf("oGE1", &[], "1 ≥ 2"),
                cf("oGE2", &[], "1 >= 2"),
                cf("oNE1", &[], "1 ≠ 2"),
                cf("oNE2", &[], "1 <> 2"),
            ]);
        }
        if n == 4 {
            // The v1.3 session (Q30): session 2 plus cfU, cfV and cfW.
            functions.extend([
                cf(
                    "cfU",
                    &["n"],
                    "Case ( n > 0 ; cfE ; n < 0 ; cfZ ; cfB ( \"a\" ; \"b\" ) )",
                ),
                cf("cfV", &["n"], "Choose ( n ; cfE ; cfZ )"),
                cf("cfW", &[], "Abs ( cfZ )"),
            ]);
        }
        Cf {
            mem: MemoryContext {
                table: "fnd".into(),
                ..MemoryContext::default()
            },
            functions,
        }
    }
}

impl Context for Cf {
    /// `kA` = `cfA` and `kB` = `cfB ( "a" ; "b" )`: the formulas hold the
    /// functions by id, so they call the renamed `cfZ` after G01.
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        if table.is_some_and(|t| !t.eq_ignore_ascii_case("fnd")) {
            return Err(106);
        }
        let formula = match name.to_lowercase().as_str() {
            "ka" if self.functions[0].name == "cfZ" => "cfZ",
            "ka" => "cfA",
            "kb" => "cfB ( \"a\" ; \"b\" )",
            _ => return Err(102),
        };
        let mut f = Cf {
            mem: self.mem.clone(),
            functions: self.functions.clone(),
        };
        evaluate(formula, loc(), &mut f).result
    }
    fn variable(&self, name: &str, rep: i64) -> Value {
        self.mem.variable(name, rep)
    }
    fn set_variable(&mut self, name: &str, rep: i64, value: Value) {
        self.mem.set_variable(name, rep, value);
    }
    fn get(&self, param: &str) -> Value {
        self.mem.get(param)
    }
    fn current_year(&self) -> i32 {
        2026
    }
    fn custom_function(&self, name: &str) -> Option<CustomFunction> {
        let key = name.to_lowercase();
        self.functions
            .iter()
            .find(|f| f.name.to_lowercase() == key)
            .cloned()
    }
}

/// Runs `f` on an ordinary thread (the default 2 MiB of stack).
fn thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    match std::thread::spawn(f).join() {
        Ok(v) => v,
        _ => panic!("evaluation thread failed"),
    }
}

/// The Data Viewer text of `expr` in file state `session`.
fn view(session: u8, expr: &'static str) -> String {
    thread(move || data_viewer(expr, loc(), &mut Cf::session(session)))
}

/// (id, session, expression, expected).
const VECTORS: &[(&str, u8, &str, &str)] = &[
    ("K01", 1, "cfA", "3"),
    ("K02", 1, "cfB ( \"a\" ; \"b\" )", "a-b"),
    ("K03", 1, "cfR ( 4 )", "10"),
    ("K04", 1, "cfC", "30"),
    ("K05", 1, "Écho ( \"z\" )", "z"),
    ("K06", 1, "cfa", "3"),
    ("K07", 1, "cfR ( 20000 )", "200010000"),
    ("K08", 2, "fnd::kA & \"|\" & fnd::kB", "3|a-b"),
    ("K09", 2, "cfZ", "3"),
    ("K10", 2, "cfD", "a-b"),
    ("K11", 2, "cfB ( 1 ; 2 )", "1-2"),
    ("K12", 3, "cfJ", "a-b!"),
    ("K13", 3, "cfK", "a-b"),
    ("K14", 3, "cfI", "9"),
    (
        "Q01",
        3,
        "oLE1 & oLE2 & oGE1 & oGE2 & oNE1 & oNE2",
        "110011",
    ),
    ("Q02", 3, "cfR ( 30000 )", "450015000"),
    ("Q09", 3, "cfR ( 40000 )", "800020000"),
    ("Q10", 3, "cfR ( 45000 )", "1012522500"),
    ("Q11", 3, "cfR ( 49998 )", "1249925001"),
    ("Q12", 3, "cfR ( 49999 )", "?"),
    ("Q13", 3, "cfR ( 50000 )", "?"),
    ("Q14", 3, "cfT ( 20000 ; 0 )", "200010000"),
    ("Q15", 3, "cfT ( 30000 ; 0 )", "450015000"),
    ("Q16", 3, "cfT ( 40000 ; 0 )", "800020000"),
    ("Q19", 3, "cfT ( 49998 ; 0 )", "1249925001"),
    ("Q17", 3, "cfT ( 49999 ; 0 )", "?"),
    ("Q20", 3, "EvaluationError ( cfR ( 49999 ) )", "?"),
    (
        "Q06",
        3,
        "cfR ( 49998 ) & \"|\" & cfR ( 49999 ) & \"|\" & cfR ( 50000 )",
        "?",
    ),
    (
        "Q30",
        4,
        "cfU ( 1 ) & cfU ( -1 ) & cfU ( 0 ) & \"|\" & cfV ( 0 ) & cfV ( 1 ) & \"|\" & cfW",
        "e3a-b|e3|3",
    ),
];

fn check(id: &str) {
    let Some(&(_, s, e, want)) = VECTORS.iter().find(|v| v.0 == id) else {
        panic!("no vector {id}");
    };
    assert_eq!(view(s, e), want, "{id}: {e}");
}

#[test]
fn k01() {
    check("K01");
}
#[test]
fn k02() {
    check("K02");
}
#[test]
fn k03() {
    check("K03");
}
#[test]
fn k04() {
    check("K04");
}
#[test]
fn k05() {
    check("K05");
}
#[test]
fn k06() {
    check("K06");
}
#[test]
fn k07() {
    check("K07");
}
#[test]
fn k08() {
    check("K08");
}
#[test]
fn k09() {
    check("K09");
}
#[test]
fn k10() {
    check("K10");
}
#[test]
fn k11() {
    check("K11");
}
#[test]
fn k12() {
    check("K12");
}
#[test]
fn k13() {
    check("K13");
}
#[test]
fn k14() {
    check("K14");
}
#[test]
fn q01() {
    check("Q01");
}
#[test]
fn q02() {
    check("Q02");
}
#[test]
fn q09() {
    check("Q09");
}
#[test]
fn q10() {
    check("Q10");
}
#[test]
fn q11() {
    check("Q11");
}
#[test]
fn q12() {
    check("Q12");
}
#[test]
fn q13() {
    check("Q13");
}
#[test]
fn q14() {
    check("Q14");
}
#[test]
fn q15() {
    check("Q15");
}
#[test]
fn q16() {
    check("Q16");
}
#[test]
fn q19() {
    check("Q19");
}
#[test]
fn q17() {
    check("Q17");
}
#[test]
fn q20() {
    check("Q20");
}
#[test]
fn q06() {
    check("Q06");
}
#[test]
fn q30() {
    check("Q30");
}

#[test]
fn sch07_summary() {
    let mut fail = Vec::new();
    for &(id, s, e, want) in VECTORS {
        let got = view(s, e);
        if got != want {
            fail.push(format!("{id}: {e} = {got:?}, want {want:?}"));
        }
    }
    println!(
        "SCH-07 evaluation vectors: {} passed, {} failed",
        VECTORS.len() - fail.len(),
        fail.len()
    );
    for f in &fail {
        println!("  FAILED: {f}");
    }
    assert!(fail.is_empty());
}

// ------------------------------------------------ beyond the vectors

/// The [`MAX_CUSTOM_DEPTH`]th nested call fails the whole expression:
/// `cfR ( n )` makes n + 1 calls.
#[test]
fn depth_limit() {
    let n = MAX_CUSTOM_DEPTH;
    let r = thread(move || {
        let mut c = Cf::session(1);
        (
            evaluate(&format!("cfR ( {} )", n - 2), loc(), &mut c).text(loc()),
            evaluate(&format!("cfR ( {} )", n - 1), loc(), &mut c),
        )
    });
    let m = u64::from(n - 2);
    assert_eq!(r.0, (m * (m + 1) / 2).to_string());
    assert_eq!(r.1.result, Err(UNCATCHABLE));
    assert_eq!(r.1.error, UNCATCHABLE);
}

/// Parameter counts, unknown names, and scope.
#[test]
fn calls() {
    let cases: &[(&str, &str)] = &[
        // A call checks its parameter count like a built-in function.
        ("IsValidExpression ( \"cfB ( 1 )\" )", "0"),
        ("IsValidExpression ( \"cfB ( 1 ; 2 ; 3 )\" )", "0"),
        ("IsValidExpression ( \"cfB\" )", "0"),
        ("IsValidExpression ( \"cfA ( 1 )\" )", "0"),
        ("cfA ( )", "3"),
        // A function does not see its caller's Let names.
        ("Let ( n = 5 ; cfB ( n ; n ) )", "5-5"),
        ("Let ( y = 9 ; cfB ( 1 ; 2 ) & y )", "1-29"),
        // Arguments in order, errors bound as values.
        ("cfB ( 1/0 ; 2 )", "?-2"),
        ("CFB ( \"u\" ; \"v\" )", "u-v"),
    ];
    for &(e, want) in cases {
        assert_eq!(view(1, e), want, "{e}");
    }
}

/// The native stack one nested custom function level takes: the distance
/// between a local at the top and one in `Get` at the bottom of `cfP ( N )`,
/// over N (`--nocapture` prints it; run with `--release` for the
/// optimised figure).
#[test]
fn stack_per_level() {
    use std::cell::Cell;
    struct Probe {
        inner: Cf,
        low: Cell<usize>,
    }
    impl Context for Probe {
        fn field(&self, t: Option<&str>, n: &str) -> Result<Value, u32> {
            self.inner.field(t, n)
        }
        fn variable(&self, n: &str, r: i64) -> Value {
            self.inner.variable(n, r)
        }
        fn set_variable(&mut self, n: &str, r: i64, v: Value) {
            self.inner.set_variable(n, r, v);
        }
        fn get(&self, _: &str) -> Value {
            let here = 0u8;
            self.low.set(std::ptr::addr_of!(here) as usize);
            Value::Text("0".into())
        }
        fn current_year(&self) -> i32 {
            2026
        }
        fn custom_function(&self, name: &str) -> Option<CustomFunction> {
            name.eq_ignore_ascii_case("cfP").then(|| {
                cf(
                    "cfP",
                    &["n"],
                    "If ( n <= 0 ; Get ( FoundCount ) ; n + cfP ( n - 1 ) )",
                )
            })
        }
    }
    const N: usize = 2000;
    let per = thread(|| {
        let mut p = Probe {
            inner: Cf::session(1),
            low: Cell::new(0),
        };
        let top = 0u8;
        let top = std::ptr::addr_of!(top) as usize;
        let r = evaluate(&format!("cfP ( {N} )"), loc(), &mut p).text(loc());
        assert_eq!(r, (N * (N + 1) / 2).to_string());
        top.abs_diff(p.low.get()) / N
    });
    println!("custom function level: {per} bytes of stack");
}
