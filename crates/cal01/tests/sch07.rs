//! SCH-07 §3 evaluation vectors K01–K11: the custom functions of the test
//! file `cf`, given as text through [`Context::custom_function`], each
//! vector its own test, and `sch07_summary` printing them all
//! (`--nocapture`). The fields `kA` and `kB` are calculation fields whose
//! formulas call `cfA` (renamed `cfZ`) and `cfB`.
//!
//! Every evaluation runs on a 1.5 GiB stack: `cfR ( 20000 )` nests 20 000
//! calls, and the depth limit test 50 000 (about 17 KiB each unoptimised).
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
        let functions = if n == 1 {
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

/// Runs `f` on a 1.5 GiB stack.
fn big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    match std::thread::Builder::new()
        .stack_size(3 << 29)
        .spawn(f)
        .map(|h| h.join())
    {
        Ok(Ok(v)) => v,
        _ => panic!("evaluation thread failed"),
    }
}

/// The Data Viewer text of `expr` in file state `session`.
fn view(session: u8, expr: &'static str) -> String {
    big_stack(move || data_viewer(expr, loc(), &mut Cf::session(session)))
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

/// One call past [`MAX_CUSTOM_DEPTH`] fails the whole expression.
#[test]
fn depth_limit() {
    let n = MAX_CUSTOM_DEPTH;
    let r = big_stack(move || {
        let mut c = Cf::session(1);
        (
            evaluate(&format!("cfR ( {} )", n - 1), loc(), &mut c).text(loc()),
            evaluate(&format!("cfR ( {n} )"), loc(), &mut c),
        )
    });
    let m = u64::from(n - 1);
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
