//! SCH-07 v1.4: the stored formula forms of custom functions and of their
//! calls (§2.2–§2.5, §3 table, G03, G05, H03–H08, K08, Q01, Q30), each vector
//! its own test, and `sch07_summary` printing them all (`--nocapture`).
//!
//! Every stored sample is decoded and re-encoded byte for byte. Where the
//! spec gives a form typed from text, [`compile`] must give the same
//! bytes: `1C` for a call in final position, `1B` elsewhere, and the
//! operator token of the spelling typed (CAL-42a §2.4 v1.1).
#![allow(clippy::panic, clippy::type_complexity)]

use cal01::{Context, CustomFunction, Expr, LocaleElements, MemoryContext, Value};
use fmformula::*;

type R = Result<(), String>;

const FND: u32 = 1_065_089;

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

/// Hex with any spacing; `N<k>` the number constant `k` (`06` form, plus
/// `0020` in `05` when `src`), `_` one space.
fn h(s: &str, src: bool) -> Vec<u8> {
    let mut hex = String::new();
    for w in s.split_whitespace() {
        if let Some(k) = w.strip_prefix('N') {
            let k: u32 = k.parse().unwrap_or(0);
            hex += &format!("1002 0001 0010 {k:08X} 00000000 00000000");
            if src {
                hex += "0020";
            }
        } else if w == "_" {
            hex += "0C13017A00";
        } else {
            hex += w;
        }
    }
    let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

/// The text `t` as stored (SCSU, XOR `5A`), in hex.
fn st(t: &str) -> String {
    x(&fmstore::text::encode_text(t))
}

/// (id, name, parameters, formula), session 1 then session 2.
type Def = (u32, &'static str, &'static [&'static str], &'static str);
const SESSION1: &[Def] = &[
    (1, "cfA", &[], "1 + 2"),
    (2, "cfB", &["x", "y"], "x & \"-\" & y"),
    (3, "cfR", &["n"], "If ( n <= 0 ; 0 ; n + cfR ( n - 1 ) )"),
    (4, "cfC", &[], "cfA * 10"),
    (5, "Écho", &["élément"], "élément // commentaire"),
];
const SESSION2: &[Def] = &[
    (1, "cfZ", &[], "1 + 2"),
    (2, "cfB", &["p", "y"], "p & \"-\" & y"),
    (3, "cfR", &["n"], "If ( n <= 0 ; 0 ; n + cfR ( n - 1 ) )"),
    (5, "Écho", &["élément"], "élément // commentaire"),
    (6, "cfD", &[], "cfB ( \"a\" ; \"b\" )"),
    (7, "cfE", &[], "\"e\""),
];
/// The v1.1 and v1.2 sessions (H03–H08). 🔸 The ids of `cfF`, `cfI`,
/// `cfJ` and `cfK` are not given; `cfH` is 9 (H04) and `cfT` 19 (H08).
const SESSION3: &[Def] = &[
    (2, "cfB", &["x", "y"], "x & \"-\" & y"),
    (3, "cfR", &["n"], "If ( n <= 0 ; 0 ; n + cfR ( n - 1 ) )"),
    (8, "cfF", &["n"], "cfR ( n )"),
    (9, "cfH", &[], "7"),
    (10, "cfI", &[], "cfH + 2"),
    (11, "cfJ", &[], "cfB ( \"a\" ; \"b\" ) & \"!\""),
    (12, "cfK", &[], "Let ( v = 1 ; cfB ( \"a\" ; \"b\" ) )"),
    (
        19,
        "cfT",
        &["n", "acc"],
        "If ( n ≤ 0 ; acc ; cfT ( n - 1 ; acc + n ) )",
    ),
];

/// The v1.3 session (Q30): session 2 plus cfU, cfV, cfW (ids 20, 21, 22,
/// v1.4).
const SESSION4: &[Def] = &[
    (1, "cfZ", &[], "1 + 2"),
    (2, "cfB", &["p", "y"], "p & \"-\" & y"),
    (7, "cfE", &[], "\"e\""),
    (
        20,
        "cfU",
        &["n"],
        "Case ( n > 0 ; cfE ; n < 0 ; cfZ ; cfB ( \"a\" ; \"b\" ) )",
    ),
    (21, "cfV", &["n"], "Choose ( n ; cfE ; cfZ )"),
    (22, "cfW", &[], "Abs ( cfZ )"),
];

/// The names of file `cf` in a session; `params` those of the function
/// whose formula is converted (empty for a field).
fn names(session: &[Def], params: &[&str]) -> NameTable {
    NameTable {
        context: FND,
        occurrences: vec![(FND, "fnd".into())],
        fields: vec![(FND, 20, "kA".into()), (FND, 21, "kB".into())],
        functions: session
            .iter()
            .map(|d| (d.0, d.1.to_string(), d.2.len()))
            .collect(),
        parameters: params.iter().map(|p| p.to_string()).collect(),
    }
}

fn def(session: &[Def], name: &str) -> Result<Def, String> {
    session
        .iter()
        .find(|d| d.1 == name)
        .copied()
        .ok_or(format!("no function {name}"))
}

fn e<T, E: std::fmt::Debug>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{e:?}"))
}

fn eq(what: &str, got: &[u8], want: &[u8]) -> R {
    match got == want {
        true => Ok(()),
        false => Err(format!("{what}: {} want {}", x(got), x(want))),
    }
}

/// Decodes and re-encodes `bytes` in `form`.
fn roundtrip(bytes: &[u8], form: Form) -> Result<Vec<Tok>, String> {
    let toks = e(decode(bytes, form))?;
    eq(
        &format!("{form:?} re-encode"),
        &e(encode(&toks, form))?,
        bytes,
    )?;
    Ok(toks)
}

/// `06` as cal01's expression, through the tree.
fn exec_expr(exec: &[u8], n: &NameTable) -> Result<Expr, String> {
    let node = e(parse_exec(exec, &Default::default()))?;
    eq("tree re-encode", &e(node.encode())?, exec)?;
    e(to_expr(&node, n, &[]))
}

/// The stored forms of function `name` (or of a field formula when `name`
/// is not a function): `05` (when the spec gives it) and `06`. Checks the
/// round trips, [`compile`], the text shown for `05`, and that `06` read
/// as an expression writes the same `06`.
fn forms(session: &[Def], name: &str, formula: &str, src: Option<&[u8]>, exec: &[u8]) -> R {
    let params = def(session, name).map(|d| d.2).unwrap_or(&[]);
    let n = names(session, params);
    let c = e(compile(formula, loc(), &n))?;
    if let Some(src) = src {
        roundtrip(src, Form::Source)?;
        eq("05 compiled", &c.source, src)?;
        let text = e(source_text(&e(decode(src, Form::Source))?, loc(), &n))?;
        if text != formula {
            return Err(format!("05 shown as {text:?}"));
        }
    }
    roundtrip(exec, Form::Exec)?;
    eq("06 compiled", &c.exec, exec)?;
    // 06 read back as an expression writes the same 06.
    let decoded = exec_expr(exec, &n)?;
    eq(
        "06 → expression → 06",
        &e(encode(&e(exec_tokens(&decoded, &n))?, Form::Exec))?,
        exec,
    )
}

/// File `cf` as cal01 sees it: the functions' formulas as `05` shows them
/// (compiled, then decoded through [`source_text`]).
struct Cf(&'static [Def]);

impl Context for Cf {
    fn field(&self, _: Option<&str>, name: &str) -> Result<Value, u32> {
        // The stored formulas of kA and kB (§2.3), read by id.
        let exec = match name.to_lowercase().as_str() {
            "ka" => h("1C 0000 14020101", false),
            "kb" => h("1C 0002 14020102 13013800 13013B00", false),
            _ => return Err(102),
        };
        let expr = exec_expr(&exec, &names(self.0, &[])).map_err(|_| 1208u32)?;
        cal01::eval(&expr, loc(), &mut Cf(self.0)).result
    }
    fn variable(&self, _: &str, _: i64) -> Value {
        Value::empty()
    }
    fn set_variable(&mut self, _: &str, _: i64, _: Value) {}
    fn get(&self, p: &str) -> Value {
        MemoryContext::default().get(p)
    }
    fn current_year(&self) -> i32 {
        2026
    }
    fn custom_function(&self, name: &str) -> Option<CustomFunction> {
        let d = self
            .0
            .iter()
            .find(|d| d.1.to_lowercase() == name.to_lowercase())?;
        let n = names(self.0, d.2);
        let c = compile(d.3, loc(), &n).ok()?;
        let body = source_text(&decode(&c.source, Form::Source).ok()?, loc(), &n).ok()?;
        Some(CustomFunction {
            name: d.1.into(),
            params: d.2.iter().map(|p| p.to_string()).collect(),
            body,
        })
    }
}

fn run(session: &'static [Def], formula: &str) -> Result<String, String> {
    let n = names(session, &[]);
    let c = e(compile(formula, loc(), &n))?;
    let expr = exec_expr(&c.exec, &n)?;
    Ok(cal01::eval(&expr, loc(), &mut Cf(session)).text(loc()))
}

// ---------------------------------------------------------------- vectors

/// §3 cfA: `1 + 2`, `06` = `25` and two number constants.
fn t_cfa() -> R {
    forms(SESSION1, "cfA", "1 + 2", None, &h("25 N1 N2", false))
}

/// §2.2 cfB ( x ; y ) = `x & "-" & y`, both forms.
fn t_cfb() -> R {
    let src = h("0B01220000 _ 50 _ 13017700 _ 50 _ 0B01230000", true);
    forms(
        SESSION1,
        "cfB",
        "x & \"-\" & y",
        Some(&src),
        &h("50 50 180000 13017700 180001", false),
    )
}

/// §3 cfR: recursive, `1B 0001` call, `42` for `<=`.
fn t_cfr() -> R {
    forms(
        SESSION1,
        "cfR",
        "If ( n <= 0 ; 0 ; n + cfR ( n - 1 ) )",
        None,
        &h(
            "4B 42 180000 N0 N0 25 180000 1B 0001 14020103 26 180000 N1",
            false,
        ),
    )
}

/// §3 cfC = `cfA * 10`: `27 1B 0000 14020101 <10>`.
fn t_cfc() -> R {
    forms(
        SESSION1,
        "cfC",
        "cfA * 10",
        None,
        &h("27 1B 0000 14020101 N10", false),
    )
}

/// §2.4 Écho ( élément ) = `élément // commentaire`: the comment in `05`
/// only.
fn t_echo() -> R {
    let src = h(
        &format!(
            "0B 07 {} 0000 _ 0E 13 0C {} 00",
            st("élément"),
            st(" commentaire")
        ),
        true,
    );
    eq(
        "élément",
        &h(&st("élément"), false),
        &h("B336B3373F342E", false),
    )?;
    forms(
        SESSION1,
        "Écho",
        "élément // commentaire",
        Some(&src),
        &h("180000", false),
    )
}

/// §2.3 cfD = `cfB ( "a" ; "b" )`: arguments last first in `06`.
fn t_cfd() -> R {
    let src = h("1B 14020102 _ 04 _ 13013B00 _ 03 _ 13013800 _ 05", true);
    forms(
        SESSION2,
        "cfD",
        "cfB ( \"a\" ; \"b\" )",
        Some(&src),
        &h("1C 0002 14020102 13013800 13013B00", false),
    )
}

/// §3 cfE = `"e"`.
fn t_cfe() -> R {
    forms(
        SESSION2,
        "cfE",
        "\"e\"",
        Some(&h("13013F00", true)),
        &h("13013F00", false),
    )
}

/// §2.3 the field kA = `cfA`.
fn t_ka() -> R {
    forms(
        SESSION1,
        "kA",
        "cfA",
        Some(&h("1B 14020101", true)),
        &h("1C 0000 14020101", false),
    )
}

/// §2.3 the field kB = `cfB ( "a" ; "b" )`: the same bytes as cfD.
fn t_kb() -> R {
    let src = h("1B 14020102 _ 04 _ 13013B00 _ 03 _ 13013800 _ 05", true);
    forms(
        SESSION1,
        "kB",
        "cfB ( \"a\" ; \"b\" )",
        Some(&src),
        &h("1C 0002 14020102 13013800 13013B00", false),
    )
}

/// G03: parameter `x` renamed `p`, formula corrected: `05` starts
/// `0B 01 2A 00 00`, `06` unchanged; the old name no longer resolves.
fn t_g03() -> R {
    let old = e(compile(
        "x & \"-\" & y",
        loc(),
        &names(SESSION1, &["x", "y"]),
    ))?;
    let n = names(SESSION2, &["p", "y"]);
    let new = e(compile("p & \"-\" & y", loc(), &n))?;
    eq("06 unchanged", &new.exec, &old.exec)?;
    eq("05 start", &new.source[..5], &h("0B012A0000", false))?;
    eq("05 rest", &new.source[5..], &old.source[5..])?;
    match compile("x & \"-\" & y", loc(), &n) {
        Err(_) => Ok(()),
        Ok(_) => Err("the old parameter name still compiles".into()),
    }
}

/// G05: kA and kB after G01 (cfA renamed cfZ): same bytes, now shown
/// with the new name; typing the new name gives the same bytes.
fn t_g05() -> R {
    let n = names(SESSION2, &[]);
    for (text, src, exec) in [
        ("cfZ", "1B 14020101", "1C 0000 14020101"),
        (
            "cfB ( \"a\" ; \"b\" )",
            "1B 14020102 _ 04 _ 13013B00 _ 03 _ 13013800 _ 05",
            "1C 0002 14020102 13013800 13013B00",
        ),
    ] {
        let (src, exec) = (h(src, true), h(exec, false));
        let shown = e(source_text(&roundtrip(&src, Form::Source)?, loc(), &n))?;
        if shown != text {
            return Err(format!("shown {shown:?}"));
        }
        let c = e(compile(text, loc(), &n))?;
        eq("05", &c.source, &src)?;
        eq("06", &c.exec, &exec)?;
    }
    Ok(())
}

/// K08 from the stored bytes: `fnd::kA & "|" & fnd::kB` = `3|a-b` after
/// G01–G04.
fn t_k08() -> R {
    match run(SESSION2, "fnd::kA & \"|\" & fnd::kB")?.as_str() {
        "3|a-b" => Ok(()),
        got => Err(format!("got {got}")),
    }
}

/// K01–K11 (K08 above) through compiled formulas and functions whose
/// formulas went through `05`.
fn t_evaluations() -> R {
    let k: &[(&str, &'static [Def], &str, &str)] = &[
        ("K01", SESSION1, "cfA", "3"),
        ("K02", SESSION1, "cfB ( \"a\" ; \"b\" )", "a-b"),
        ("K03", SESSION1, "cfR ( 4 )", "10"),
        ("K04", SESSION1, "cfC", "30"),
        ("K05", SESSION1, "Écho ( \"z\" )", "z"),
        ("K06", SESSION1, "cfa", "3"),
        ("K09", SESSION2, "cfZ", "3"),
        ("K10", SESSION2, "cfD", "a-b"),
        ("K11", SESSION2, "cfB ( 1 ; 2 )", "1-2"),
    ];
    for &(id, s, f, want) in k {
        let got = run(s, f)?;
        if got != want {
            return Err(format!("{id}: {f} = {got}, want {want}"));
        }
    }
    Ok(())
}

/// H03 cfF = `cfR ( n )`: the whole formula, `1C`.
fn t_h03() -> R {
    forms(
        SESSION3,
        "cfF",
        "cfR ( n )",
        None,
        &h("1C 0001 14020103 180000", false),
    )
}

/// H04/H05 cfI = `cfH + 2`: an operand, `1B`.
fn t_h05() -> R {
    forms(
        SESSION3,
        "cfI",
        "cfH + 2",
        None,
        &h("25 1B 0000 14020109 N2", false),
    )
}

/// H06 cfJ = `cfB ( "a" ; "b" ) & "!"`: `1B`, arguments last first.
fn t_h06() -> R {
    forms(
        SESSION3,
        "cfJ",
        "cfB ( \"a\" ; \"b\" ) & \"!\"",
        None,
        &h("50 1B 0002 14020102 13013800 13013B00 13017B00", false),
    )
}

/// H07 cfK = `Let ( v = 1 ; cfB ( "a" ; "b" ) )`: the Let result, `1C`.
fn t_h07() -> R {
    forms(
        SESSION3,
        "cfK",
        "Let ( v = 1 ; cfB ( \"a\" ; \"b\" ) )",
        None,
        &h("DF 0001 N1 1C 0002 14020102 13013800 13013B00", false),
    )
}

/// H08 cfT: a branch of `If`, `1C`; `≤` is `43`.
fn t_h08() -> R {
    forms(
        SESSION3,
        "cfT",
        "If ( n ≤ 0 ; acc ; cfT ( n - 1 ; acc + n ) )",
        None,
        &h(
            "4B 43 180000 N0 180001 1C 0002 14020113 25 180001 180000 26 180000 N1",
            false,
        ),
    )
}

/// v1.4 cfU (id 20): the full `06`. `4C 0003` counts three test–result
/// pairs, the default being a third pair whose test is the constant 1;
/// every result is a `1C` call.
fn t_cfu() -> R {
    forms(
        SESSION4,
        "cfU",
        "Case ( n > 0 ; cfE ; n < 0 ; cfZ ; cfB ( \"a\" ; \"b\" ) )",
        None,
        &h(
            "4C 0003 49 180000 N0 1C 0000 14020107 41 180000 N0 1C 0000 14020101              N1 1C 0002 14020102 13013800 13013B00",
            false,
        ),
    )
}

/// v1.3 cfV = `Choose ( n ; cfE ; cfZ )`: both results `1C`.
fn t_cfv() -> R {
    forms(
        SESSION4,
        "cfV",
        "Choose ( n ; cfE ; cfZ )",
        None,
        &h("4D 0002 180000 1C 0000 14020107 1C 0000 14020101", false),
    )
}

/// v1.3 cfW = `Abs ( cfZ )`: an argument of a built-in, `1B`.
fn t_cfw() -> R {
    forms(
        SESSION4,
        "cfW",
        "Abs ( cfZ )",
        None,
        &h("2D 1B 0000 14020101", false),
    )
}

/// Q30: `e3a-b|e3|3` from the compiled formulas.
fn t_q30() -> R {
    let f = "cfU ( 1 ) & cfU ( -1 ) & cfU ( 0 ) & \"|\" & cfV ( 0 ) & cfV ( 1 ) & \"|\" & cfW";
    match run(SESSION4, f)?.as_str() {
        "e3a-b|e3|3" => Ok(()),
        got => Err(format!("got {got}")),
    }
}

/// §2.5 Q01: `≤ <= ≥ >= ≠ <>` are `43 42 48 47 46 45`, typed back as
/// written, and evaluate to `1 1 0 0 1 1`.
fn t_q01() -> R {
    let n = names(SESSION1, &[]);
    let mut results = String::new();
    for (text, op) in [
        ("1 ≤ 2", 0x43),
        ("1 <= 2", 0x42),
        ("1 ≥ 2", 0x48),
        ("1 >= 2", 0x47),
        ("1 ≠ 2", 0x46),
        ("1 <> 2", 0x45),
    ] {
        let c = e(compile(text, loc(), &n))?;
        eq(text, &c.exec, &h(&format!("{op:02X} N1 N2"), false))?;
        eq(text, &c.source, &h(&format!("N1 _ {op:02X} _ N2"), true))?;
        let shown = e(source_text(&e(decode(&c.source, Form::Source))?, loc(), &n))?;
        if shown != text {
            return Err(format!("{text} shown {shown:?}"));
        }
        let expr = exec_expr(&c.exec, &n)?;
        eq(
            "06 → expression → 06",
            &e(encode(&e(exec_tokens(&expr, &n))?, Form::Exec))?,
            &c.exec,
        )?;
        results += &cal01::eval(&expr, loc(), &mut Cf(SESSION1)).text(loc());
    }
    match results.as_str() {
        "110011" => Ok(()),
        r => Err(format!("Q01 {r}")),
    }
}

/// Wider identifiers: the key's own length stands before it, 2 from 128
/// on (CAL-42b §2.3), for a field too. BaseCraft up to 0.1.4 wrote 1 there.
fn t_wide_id() -> R {
    let t = [Tok::Custom {
        flag: codes::CALL,
        count: Some(0),
        id: 300,
    }];
    let b = e(encode(&t, Form::Exec))?;
    eq("id 300", &b, &h("1C 0000 1403 02 80AC", false))?;
    roundtrip(&b, Form::Exec)?;
    let again = |old: &str| {
        let t = e(decode(&h(old, false), Form::Exec))?;
        e(encode(&t, Form::Exec))
    };
    eq("id 300 of old", &again("1C 0000 1403 01 80AC")?, &b)?;
    let field = h("16 00 04 03 D00001 03 02 8005 0001", false);
    let t = e(decode(&field, Form::Exec))?;
    if !matches!(t[..], [Tok::Field { r, .. }] if r.field == 133) {
        return Err(format!("field 133: {t:?}"));
    }
    let old = again("16 00 04 03 D00001 03 01 8005 0001")?;
    eq("field 133 of old", &old, &field)?;
    roundtrip(&field, Form::Exec).map(|_| ())
}

const ALL: &[(&str, fn() -> R)] = &[
    ("cfA", t_cfa),
    ("cfB", t_cfb),
    ("cfR", t_cfr),
    ("cfC", t_cfc),
    ("Écho", t_echo),
    ("cfD", t_cfd),
    ("cfE", t_cfe),
    ("kA", t_ka),
    ("kB", t_kb),
    ("G03", t_g03),
    ("G05", t_g05),
    ("K08", t_k08),
    ("K01-K11", t_evaluations),
    ("H03", t_h03),
    ("H05", t_h05),
    ("H06", t_h06),
    ("H07", t_h07),
    ("H08", t_h08),
    ("Q01", t_q01),
    ("wide id", t_wide_id),
    ("cfU", t_cfu),
    ("cfV", t_cfv),
    ("cfW", t_cfw),
    ("Q30", t_q30),
];

fn check(id: &str) {
    match ALL.iter().find(|a| a.0 == id).map(|a| a.1()) {
        Some(Ok(())) => {}
        Some(Err(m)) => panic!("{id}: {m}"),
        None => panic!("no vector {id}"),
    }
}

#[test]
fn cfa() {
    check("cfA");
}
#[test]
fn cfb() {
    check("cfB");
}
#[test]
fn cfr() {
    check("cfR");
}
#[test]
fn cfc() {
    check("cfC");
}
#[test]
fn echo() {
    check("Écho");
}
#[test]
fn cfd() {
    check("cfD");
}
#[test]
fn cfe() {
    check("cfE");
}
#[test]
fn ka() {
    check("kA");
}
#[test]
fn kb() {
    check("kB");
}
#[test]
fn g03() {
    check("G03");
}
#[test]
fn g05() {
    check("G05");
}
#[test]
fn k08() {
    check("K08");
}
#[test]
fn evaluations() {
    check("K01-K11");
}
#[test]
fn h03() {
    check("H03");
}
#[test]
fn h05() {
    check("H05");
}
#[test]
fn h06() {
    check("H06");
}
#[test]
fn h07() {
    check("H07");
}
#[test]
fn h08() {
    check("H08");
}
#[test]
fn q01() {
    check("Q01");
}
#[test]
fn wide_id() {
    check("wide id");
}

#[test]
fn cfu() {
    check("cfU");
}
#[test]
fn cfv() {
    check("cfV");
}
#[test]
fn cfw() {
    check("cfW");
}
#[test]
fn q30() {
    check("Q30");
}

#[test]
fn sch07_summary() {
    let mut fail = Vec::new();
    for (id, f) in ALL {
        if let Err(m) = f() {
            fail.push(format!("{id}: {m}"));
        }
    }
    println!(
        "SCH-07 formula vectors: {} passed, {} failed",
        ALL.len() - fail.len(),
        fail.len()
    );
    for f in &fail {
        println!("  FAILED: {f}");
    }
    assert!(fail.is_empty());
}
