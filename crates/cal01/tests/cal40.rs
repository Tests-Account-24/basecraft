//! CAL-40 v1.0: evaluation of custom functions. The §3 vectors U01–U09
//! and the §2 examples, read in one Data Viewer session of the file `c40`
//! (variables persist from one expression to the next), with
//! `cal40_summary` printing them all (`--nocapture`).
#![allow(clippy::panic)]

use cal01::{
    Context, CustomFunction, FIELD_MISSING, LocaleElements, MemoryContext, Value, data_viewer,
};

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

/// The file `c40`: the 11 functions of §3, on layout `fnd` whose record
/// has an empty `t`.
struct C40 {
    mem: MemoryContext,
    functions: Vec<CustomFunction>,
}

impl C40 {
    fn new() -> Self {
        let cf = |name: &str, params: &[&str], body: &str| CustomFunction {
            name: name.into(),
            params: params.iter().map(|p| p.to_string()).collect(),
            body: body.into(),
        };
        C40 {
            mem: MemoryContext {
                table: "fnd".into(),
                fields: vec![("fnd".into(), "t".into(), Value::empty())],
                gets: vec![("LayoutTableName".into(), Value::Text("fnd".into()))],
                ..MemoryContext::default()
            },
            functions: vec![
                cf("vL", &[], "Let ( $v = $v + 1 ; $v )"),
                cf("vG", &[], "Let ( $$g = $$g + 1 ; $$g )"),
                cf("pSh", &["x"], "Let ( x = x * 10 ; x )"),
                cf("eP", &["x"], "Evaluate ( \"x\" )"),
                cf("eA", &[], "Evaluate ( \"aa\" )"),
                cf("lz", &["x"], "1"),
                cf("lzIf", &["x"], "If ( 0 ; x ; \"n\" )"),
                cf("eDiv", &[], "1 / 0"),
                cf("eLE", &[], "Evaluate ( \"1 +\" )"),
                cf("twice", &["x"], "x & x"),
                cf("fld", &[], "fnd::t & \"|\" & Get ( LayoutTableName )"),
            ],
        }
    }
}

impl Context for C40 {
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        self.mem.field(table, name)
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
        self.functions
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(name))
            .cloned()
    }
}

/// (id, expression, expected Data Viewer text), in reading order.
const VECTORS: &[(&str, &str, &str)] = &[
    // §3
    (
        "U01",
        "Let ( $$s = 0 ; \"\" ) & lz ( Let ( $$s = 1 ; 0 ) ) & \"/\" & $$s",
        "1/1",
    ),
    (
        "U02",
        "Let ( $$c = 0 ; \"\" ) & twice ( Let ( $$c = $$c + 1 ; $$c ) ) & \"/\" & $$c",
        "11/1",
    ),
    ("U03", "Let ( x = 99 ; pSh ( 2 ) & \"/\" & x )", "20/99"),
    ("U04", "Let ( $v = 10 ; vL & \"/\" & $v )", "11/11"),
    ("U05", "EvaluationError ( eP ( 7 ) )", "102"),
    ("U06", "Let ( $aa = 5 ; Evaluate ( \"$aa\" ) )", "5"),
    (
        "U07",
        "EvaluationError ( eLE ) & \"/\" & EvaluationError ( eDiv )",
        "1204/15",
    ),
    ("U08", "twice ( eDiv )", "??"),
    ("U09", "fld", "|fnd"),
    // §2.1
    (
        "2.1 lzIf",
        "Let ( $$s2 = 0 ; \"\" ) & lzIf ( Let ( $$s2 = 1 ; 0 ) ) & \"/\" & $$s2",
        "n/1",
    ),
    (
        "2.1 empty",
        "twice ( \"\" ) & \"|\" & IsEmpty ( twice ( \"\" ) )",
        "|1",
    ),
    ("2.1 untyped", "pSh ( \"a\" )", "0"),
    // §2.2
    ("2.2 rebind", "pSh ( 3 )", "30"),
    // §2.3, from fresh `$v` and `$$g` (run before U04 in its own session)
    // §2.4
    ("2.4 eP", "eP ( 7 )", FIELD_MISSING),
    ("2.4 eP &", "eP ( 7 ) & \"+\"", FIELD_MISSING),
    ("2.4 Length", "Length ( eP ( 7 ) )", FIELD_MISSING),
    ("2.4 IsValid", "IsValid ( eP ( 7 ) )", FIELD_MISSING),
    (
        "2.4 Let",
        "EvaluationError ( Let ( x = 7 ; Evaluate ( \"x\" ) ) )",
        "102",
    ),
    ("2.4 eA", "EvaluationError ( Let ( aa = 5 ; eA ) )", "102"),
    ("2.4 eA view", "Let ( aa = 5 ; eA )", FIELD_MISSING),
    // §2.6
    ("2.6 values", "eLE & \"/\" & eDiv", "?/?"),
    ("2.6 LastError", "eDiv & Get ( LastError )", "?0"),
];

/// §2.3: the variable table, in order, in one session.
const VARIABLES: &[(&str, &str, &str)] = &[
    ("2.3 vL", "vL & \"/\" & vL & \"/\" & $v", "1/2/2"),
    ("2.3 Let $v", "Let ( $v = 10 ; vL & \"/\" & $v )", "11/11"),
    ("2.3 vG", "vG & \"/\" & vG & \"/\" & $$g", "1/2/2"),
    ("2.3 later", "$v & \"/\" & $$g", "11/2"),
];

fn session(vectors: &[(&'static str, &'static str, &'static str)]) -> Vec<(String, bool)> {
    let mut f = C40::new();
    vectors
        .iter()
        .map(|(id, expr, want)| {
            let got = data_viewer(expr, loc(), &mut f);
            let ok = got == *want;
            (format!("{id}: {expr} => {got} (want {want})"), ok)
        })
        .collect()
}

fn check(vectors: &[(&'static str, &'static str, &'static str)]) {
    let bad: Vec<_> = session(vectors)
        .into_iter()
        .filter(|(_, ok)| !ok)
        .map(|(l, _)| l)
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn cal40_vectors() {
    check(VECTORS);
}

#[test]
fn cal40_variables() {
    check(VARIABLES);
}

#[test]
fn cal40_summary() {
    let all: Vec<_> = session(VECTORS)
        .into_iter()
        .chain(session(VARIABLES))
        .collect();
    let pass = all.iter().filter(|(_, ok)| *ok).count();
    for (line, ok) in &all {
        println!("{} {line}", if *ok { "PASS" } else { "FAIL" });
    }
    println!("CAL-40: {pass}/{} pass", all.len());
}
