//! CAL-42b v1.0 vectors on synthetic buffers: the §2 examples, every row of
//! the §4 tables (generated verbatim from the spec into `data/`), and a
//! round-trip property test over every function of the table.

#[path = "data/cal42b_rows.rs"]
mod rows;

use cal01::{Expr, Target, Value};
use fmformula::*;
use rows::{FUNCTION_ROWS, GET_ROWS};

type R = Result<(), Error>;

const CTX: u32 = 1_065_089; // D00001
const REL: u32 = 1_065_090; // D00002

fn names() -> NameTable {
    NameTable {
        context: CTX,
        occurrences: vec![(CTX, "cal03_test".into()), (REL, "rel".into())],
        fields: vec![
            (CTX, 6, "a".into()),
            (CTX, 7, "fN".into()),
            (CTX, 8, "fT".into()),
            (CTX, 9, "fS".into()),
            (REL, 7, "v".into()),
        ],
        ..Default::default()
    }
}

fn loc() -> &'static cal01::LocaleElements {
    fmlocale::fr_fr()
}

/// Hex with any spacing; `N`k the number k (followed by `0020` when
/// `src`), `_` one space, `fN` `fT` `fS` the context fields 7, 8, 9 and
/// `fN*`… their whole-field references.
fn h(s: &str, src: bool) -> Vec<u8> {
    let mut hex = String::new();
    for w in s.split_whitespace() {
        let field = |k: u32, whole: bool| {
            let t = if whole { 17 } else { 16 };
            format!("{t} 00 04 03D00001 0201 {k:02X} 0001")
        };
        hex += &match w {
            "_" => "0C13017A00".into(),
            "fN" | "fN*" => field(7, w.ends_with('*')),
            "fT" | "fT*" => field(8, w.ends_with('*')),
            "fS" | "fS*" => field(9, w.ends_with('*')),
            _ => match w.strip_prefix('N').and_then(|k| k.parse::<u32>().ok()) {
                Some(k) => {
                    let mut n = format!("1002 0001 0010 {k:08X} 00000000 00000000");
                    if src {
                        n += "0020";
                    }
                    n
                }
                None => w.into(),
            },
        };
    }
    let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn roundtrip(bytes: &[u8], form: Form) -> Result<Vec<Tok>, Error> {
    let toks = decode(bytes, form)?;
    assert_eq!(encode(&toks, form)?, bytes, "{form:?} re-encode");
    Ok(toks)
}

/// `06` → Expr, with the Let names of `05`.
fn exec_expr(exec: &[u8], source: &[u8]) -> Result<Expr, Error> {
    let src = decode(source, Form::Source)?;
    let node = parse_exec(exec, &arity_hints(&src))?;
    assert_eq!(node.encode()?, exec);
    to_expr(&node, &names(), &let_names(&src))
}

/// A formula cal01 parses: compiled to both forms as given, both decode,
/// re-encode and display back, and `06` reads back as cal01's parse.
fn check(text: &str, exec: &[u8]) -> R {
    let n = names();
    let c = compile(text, loc(), &n)?;
    assert_eq!(c.exec, exec, "{text} 06");
    let src = roundtrip(&c.source, Form::Source)?;
    roundtrip(exec, Form::Exec)?;
    assert_eq!(source_text(&src, loc(), &n)?, text, "{text} display");
    let e = exec_expr(exec, &c.source)?;
    assert_eq!(e, source_expr(&src, loc(), &n)?, "{text} Expr");
    assert_eq!(encode(&exec_tokens(&e, &n)?, Form::Exec)?, exec, "{text}");
    Ok(())
}

/// §2.1 variable counts, `If`, nested `Let`.
#[test]
fn structure() -> R {
    check("Case ( fN ; 1 ; fT ; 2 )", &h("4C 0002 fN N1 fT N2", false))?;
    check(
        "Case ( fN ; 1 ; fT ; 2 ; 3 )",
        &h("4C 0003 fN N1 fT N2 N1 N3", false),
    )?;
    check(
        "Choose ( 2 ; 10 ; 20 ; 30 )",
        &h("4D 0003 N2 N10 N20 N30", false),
    )?;
    check("List ( 1 ; 2 ; 3 )", &h("87 0003 N3 N2 N1", false))?;
    check("If ( 1 ; 2 )", &h("4B N1 N2 00", false))?;
    check("If ( 1 ; 2 ; 3 )", &h("4B N1 N2 N3", false))?;
    // Nested Ifs: two absent elses in a row.
    check("If ( 1 ; If ( 2 ; 3 ) )", &h("4B N1 4B N2 N3 00 00", false))?;
    check(
        "Let ( x = 5 ; Let ( y = 6 ; x + y ) )",
        &h("DF 0001 N5 DF 0001 N6 25 180000 180001", false),
    )?;
    check(
        "Sum ( rel::v )",
        &h("85 0001 17 04 04 03 D00002 02 01 07 0001", false),
    )?;
    check("Sum ( fN ; fT )", &h("85 0002 fT* fN*", false))?;
    check("Evaluate ( 1 )", &h("DC 0001 0000 N1", false))?;
    // While, as §4.1's row (v1.2).
    check(
        "While ( [ i = 0 ] ; i < 3 ; [ i = i + 1 ] ; i )",
        &h(
            "F8 00 00 01 N0 41 18 00 00 N3 00 01 E3 25 18 00 00 N1 N1 18 00 00 18 00 00",
            false,
        ),
    )?;
    Ok(())
}

/// §2.3 references qualified by an occurrence.
#[test]
fn qualified_references() -> R {
    check("fN", &h("16 00 04 03 D00001 02 01 07 0001", false))?;
    check(
        "cal03_test::a",
        &h("16 04 04 03 D00001 02 01 06 0001", false),
    )?;
    check("rel::v", &h("16 04 04 03 D00002 02 01 07 0001", false))?;
    // rel::v[2]: cal01 has no field repetition; GetRepetition by hand.
    let n = names();
    let x = h("89 17 04 04 03 D00002 02 01 07 0001 N2", false);
    roundtrip(&x, Form::Exec)?;
    let s = encode(&lex_source("rel::v[2]", loc(), &n)?, Form::Source)?;
    assert_eq!(s, h("16 04 04 03 D00002 02 01 07 0001 06 N2 07", true));
    let src = roundtrip(&s, Form::Source)?;
    assert_eq!(source_text(&src, loc(), &n)?, "rel::v[2]");
    let e = exec_expr(&x, &s)?;
    let v = Expr::Field {
        table: Some("rel".into()),
        name: "v".into(),
    };
    let two = Expr::Lit(Value::number(cal02::Number::from_i64(2)));
    assert_eq!(e, Expr::Call("GetRepetition", vec![v, two]));
    assert_eq!(encode(&exec_tokens(&e, &n)?, Form::Exec)?, x);
    Ok(())
}

/// CAL-D3 R7: the flag's other bits say which names were written `${…}`;
/// a name that needs it now (renamed since) gets it too.
#[test]
fn names_in_braces() -> R {
    let mut n = names();
    n.fields.push((REL, 9, "Prix-HT".into()));
    n.fields.push((CTX, 10, "Random".into()));
    for (flag, occurrence, field, shown) in [
        ("00", "D00001", "07", "fN"),
        ("01", "D00001", "07", "${fN}"),
        ("05", "D00002", "07", "rel::${v}"),
        ("06", "D00002", "07", "${rel}::v"),
        ("07", "D00002", "07", "${rel}::${v}"),
        ("02", "D00001", "07", "fN"),
        ("0F", "D00002", "07", "${rel}::${v}"),
        ("04", "D00002", "09", "rel::${Prix-HT}"),
        ("00", "D00001", "0A", "${Random}"),
    ] {
        let reference = |flag: &str| {
            h(
                &format!("16 {flag} 04 03 {occurrence} 02 01 {field} 0001"),
                true,
            )
        };
        for form in [Form::Source, Form::Exec] {
            roundtrip(&reference(flag), form)?;
        }
        let toks = decode(&reference(flag), Form::Source)?;
        assert_eq!(source_text(&toks, loc(), &n)?, shown);
        // Typed again, it names the same field.
        let again = encode(&lex_source(shown, loc(), &n)?, Form::Source)?;
        // The flag says how the names stand in the text.
        let written = (shown.contains("${") && shown.ends_with('}')) as u8
            + 2 * shown.contains("}::") as u8
            + 4 * shown.contains("::") as u8;
        assert_eq!(again, reference(&format!("0{written}")), "{shown}");
        source_expr(&toks, loc(), &n)?;
    }
    Ok(())
}

/// §2.4 texts of 128 characters or more.
#[test]
fn long_texts() -> R {
    for (len, count) in [(127, "7F"), (128, "8080"), (300, "812C")] {
        let text = format!("\"{}\"", "a".repeat(len));
        // `a` masked with 5A is 3B.
        let x = h(&format!("13 {count} {} 00", "3B".repeat(len)), false);
        check(&text, &x)?;
    }
    // The short form only below 128: `8005` for 5 is refused.
    assert!(decode(&h("13 8005 3B3B3B3B3B 00", false), Form::Exec).is_err());
    Ok(())
}

/// §2.5 the scale field.
#[test]
fn scale() -> R {
    let one = |s: &str| h(&format!("10 02 0001 {s}"), false);
    check("1", &one("0010 00000001 00000000 00000000"))?;
    check("1,5", &one("0010 00000001 1DCD6500 00000000"))?;
    check("123456789,5", &one("0010 075BCD15 1DCD6500 00000000"))?;
    check(
        ",1234567890123456789",
        &one("0013 00000000 075BCD15 00BC614E 35A4E900"),
    )?;
    check(
        ",00000000000000000001",
        &one("0014 00000000 00000000 00000000 00989680"),
    )?;
    check(
        ",12345678901234567890123456789",
        &one("001D 00000000 075BCD15 00BC614E 35B7BF87 350C5280"),
    )?;
    check(
        "-,5",
        &h("2C 10 02 0001 0010 00000000 1DCD6500 00000000", false),
    )?;
    // The spec writes the leading zero; FileMaker shows `,5` (CAL-42a §2.1).
    let c = compile("-0,5", loc(), &names())?;
    assert_eq!(
        c.exec,
        h("2C 10 02 0001 0010 00000000 1DCD6500 00000000", false)
    );
    Ok(())
}

/// §4.1: every function row. The code column decodes to the function's
/// code; the `06` column decodes, re-encodes, reads back as a call of that
/// function and encodes back from it; the accepted form lexes to `05`,
/// which re-encodes and displays as written.
#[test]
fn function_table() -> R {
    let n = names();
    assert_eq!(FUNCTION_ROWS.len(), 230);
    assert_eq!(codes::FUNCS.len(), 230);
    for &(name, form, code, exec) in FUNCTION_ROWS {
        let f = codes::function_named(name).ok_or(Error::Unresolved(name.into()))?;
        assert_eq!(f.name, name);
        // `While`'s code column (`F8 00 00 01`) is not whole: its count
        // announces bindings; its `06` column starts with it.
        let c = roundtrip(
            &h(if name == "While" { exec } else { code }, false),
            Form::Exec,
        )?;
        // `Pi` is the constant token 97 (CAL-42a §2.3).
        assert!(
            matches!(c[0], Tok::Function { code, .. } if code == f.code)
                || (name == "Pi" && c[0] == Tok::Const(0x97)),
            "{name} code {c:?}"
        );
        // 05 from the accepted form.
        let s = encode(&lex_source(form, loc(), &n)?, Form::Source)?;
        let src = roundtrip(&s, Form::Source)?;
        assert_eq!(source_text(&src, loc(), &n)?, form, "{name} display");
        // 06 from the spec.
        let x = h(exec, false);
        roundtrip(&x, Form::Exec)?;
        if name == "While" {
            continue;
        }
        let e = exec_expr(&x, &s)?;
        let ok = match (&e, name) {
            (Expr::Call(g, _), _) => *g == name,
            (Expr::Let(..), "Let") | (Expr::Lit(_), "Pi") => true,
            _ => false,
        };
        assert!(ok, "{name}: {e:?}");
        assert_eq!(encode(&exec_tokens(&e, &n)?, Form::Exec)?, x, "{name} 06");
        let back = source_text(&source_tokens(&e, &n)?, loc(), &n)?;
        assert_eq!(back, form.replace(' ', ""), "{name} 05 from Expr");
    }
    Ok(())
}

/// §4.2: every `Get` parameter, in both forms.
#[test]
fn get_table() -> R {
    let n = names();
    assert_eq!(GET_ROWS.len(), 138);
    assert_eq!(codes::GET_PARAMS.len(), 138);
    for &(param, code) in GET_ROWS {
        let x = h(&format!("9B {code}"), false);
        roundtrip(&x, Form::Exec)?;
        let text = format!("Get ( {param} )");
        let s = encode(&lex_source(&text, loc(), &n)?, Form::Source)?;
        assert_eq!(s, h(&format!("9B _ 04 _ 9C {code} _ 05"), true));
        let src = roundtrip(&s, Form::Source)?;
        assert_eq!(source_text(&src, loc(), &n)?, text);
        let e = exec_expr(&x, &s)?;
        assert_eq!(e, Expr::Get(param));
        assert_eq!(encode(&exec_tokens(&e, &n)?, Form::Exec)?, x);
    }
    // Not a parameter in this version (§2.2).
    assert!(lex_source("Get ( SortOrder )", loc(), &n).is_err());
    Ok(())
}

/// The cal01 mapping: whenever cal01 parses a call of a table function,
/// it holds it under the same canonical name. Prints those it lacks.
#[test]
fn cal01_names() -> R {
    let n = names();
    let mut missing = Vec::new();
    for &(name, form, ..) in FUNCTION_ROWS {
        // Numbers for every argument, so field-taking functions parse too.
        let k = codes::function_named(name).map_or(0, |f| f.arity);
        let call = match (name, k) {
            ("Let" | "While", _) => continue,
            (_, 0) => name.to_string(),
            _ => format!(
                "{name}({})",
                (1..=k).map(|i| i.to_string()).collect::<Vec<_>>().join(";")
            ),
        };
        let parsed = cal01::parse(&call, loc(), &EmptyCtx).or_else(|_| {
            // A field-taking form, as the spec wrote it.
            cal01::parse(form, loc(), &Fields(&n))
        });
        match parsed {
            Ok(Expr::Call(g, _)) => assert_eq!(g, name),
            Ok(Expr::Lit(_)) if name == "Pi" => {}
            _ => missing.push(name),
        }
    }
    let gets: Vec<_> = codes::GET_PARAMS
        .iter()
        .filter(|(_, p)| {
            let t = format!("Get({p})");
            !matches!(cal01::parse(&t, loc(), &EmptyCtx), Ok(Expr::Get(g)) if g == *p)
        })
        .map(|p| p.1)
        .collect();
    eprintln!("cal01 lacks {} functions: {missing:?}", missing.len());
    eprintln!("cal01 lacks {} Get parameters: {gets:?}", gets.len());
    Ok(())
}

struct EmptyCtx;
impl cal01::Context for EmptyCtx {
    fn field(&self, _: Option<&str>, _: &str) -> Result<Value, u32> {
        Err(102)
    }
    fn variable(&self, _: &str, _: i64) -> Value {
        Value::empty()
    }
    fn set_variable(&mut self, _: &str, _: i64, _: Value) {}
    fn get(&self, _: &str) -> Value {
        Value::empty()
    }
    fn current_year(&self) -> i32 {
        2026
    }
}

struct Fields<'a>(&'a NameTable);
impl cal01::Context for Fields<'_> {
    fn field(&self, t: Option<&str>, f: &str) -> Result<Value, u32> {
        self.0.field_id(t, f).map(|_| Value::empty()).ok_or(102)
    }
    fn variable(&self, _: &str, _: i64) -> Value {
        Value::empty()
    }
    fn set_variable(&mut self, _: &str, _: i64, _: Value) {}
    fn get(&self, _: &str) -> Value {
        Value::empty()
    }
    fn current_year(&self) -> i32 {
        2026
    }
}

/// xorshift64.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn leaf(r: &mut Rng, scope: &[String]) -> Expr {
    let field = |table: Option<&str>, name: &str| Expr::Field {
        table: table.map(Into::into),
        name: name.into(),
    };
    match r.below(if scope.is_empty() { 4 } else { 5 }) {
        0 => {
            let t = [
                "7",
                "0.5",
                "123456789.25",
                "0.1234567890123456789",
                "0.00000000000000000001",
                "3.12345678901234567890123456789",
            ][r.below(6)];
            let n = cal02::text_to_number(t, &cal02::Locale::EN_US)
                .ok()
                .flatten();
            Expr::Lit(Value::Number(n))
        }
        1 => {
            let t = ["", "abc", "é€", &"x".repeat(200)][r.below(4)].to_string();
            Expr::Lit(Value::Text(t))
        }
        2 => [
            field(None, "fN"),
            field(Some("cal03_test"), "a"),
            field(Some("rel"), "v"),
        ][r.below(3)]
        .clone(),
        3 => Expr::Get(codes::GET_PARAMS[r.below(codes::GET_PARAMS.len())].1),
        _ => Expr::LetRef(scope[r.below(scope.len())].clone()),
    }
}

/// A random call of any table function (but `While` and `Case`, whose
/// constant-1 test is ambiguous), `Let`s and operators around.
fn random_expr(r: &mut Rng, depth: usize, scope: &mut Vec<String>) -> Expr {
    if depth == 0 || r.below(3) == 0 {
        return leaf(r, scope);
    }
    let sub = |r: &mut Rng, scope: &mut Vec<String>| random_expr(r, depth - 1, scope);
    match r.below(5) {
        0 => {
            let a = Box::new(sub(r, scope));
            Expr::Binary(cal01::BinOp::Add, a, Box::new(sub(r, scope)))
        }
        1 => {
            let mark = scope.len();
            let mut defs = Vec::new();
            for _ in 0..=r.below(2) {
                let name = ["a1", "b1"][r.below(2)].to_string();
                defs.push((Target::Local(name.clone()), sub(r, scope)));
                scope.push(name);
            }
            let body = sub(r, scope);
            scope.truncate(mark);
            Expr::Let(defs, Box::new(body))
        }
        _ => {
            let f = loop {
                let f = &codes::FUNCS[r.below(codes::FUNCS.len())];
                if !matches!(f.name, "While" | "Case" | "Let" | "Pi") {
                    break f;
                }
            };
            let n = match (f.shape, f.name) {
                (_, "If") => 2 + r.below(2),
                (Shape::A | Shape::C, _) => f.arity,
                _ => f.arity + r.below(3),
            };
            Expr::Call(f.name, (0..n).map(|_| sub(r, scope)).collect())
        }
    }
}

/// AST → `05` → text → `05`, and AST → `06` → AST, for every shape.
#[test]
fn property_all_forms() -> R {
    let n = names();
    let mut r = Rng(0x2545_F491_4F6C_DD1D);
    for i in 0..3000 {
        let e = random_expr(&mut r, 3, &mut Vec::new());
        let s = encode(&source_tokens(&e, &n)?, Form::Source)?;
        let src = roundtrip(&s, Form::Source)?;
        let text = source_text(&src, loc(), &n)?;
        let again = encode(&lex_source(&text, loc(), &n)?, Form::Source)?;
        assert_eq!(again, s, "#{i} 05 {text}");
        let x = encode(&exec_tokens(&e, &n)?, Form::Exec)?;
        roundtrip(&x, Form::Exec)?;
        assert_eq!(exec_expr(&x, &s)?, e, "#{i} 06 {text}");
    }
    Ok(())
}
