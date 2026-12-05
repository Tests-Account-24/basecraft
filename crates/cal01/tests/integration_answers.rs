//! The integration checks that answered the CAL-10/12 oracle conflicts
//! (2026-12-04/05): CAL-01 v1.4 §2.8 (SY), CAL-02 v1.6 §2.11 (MI), CAL-04
//! v1.2 §2.7 (CF), CAL-10a v1.1 §2.15 (IC), CAL-10b v1.0.3 §2.3.1 (SC),
//! CAL-15 v1.4 §2.7 (DS), CAL-16 v1.5 §2.8 (MM), CAL-17 v1.3 §2.12 (LK),
//! CAL-19 v1.2 §2.8 (HX). Each row: the expression, then its text and its
//! `EvaluationError`, `?` text for an error value.
#![allow(clippy::panic, clippy::unwrap_used)]

use cal01::{Context, CustomFunction, LocaleElements, MemoryContext, Value, evaluate};

fn en() -> &'static LocaleElements {
    fmlocale::en_us()
}

fn fr() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

/// A file with `fnd` (the current table, 50 records, `t` and `id`), `C`
/// related with 10 records (`t` = c, empty, x, b, a, y, c, empty, x, b;
/// `id` 10…19), `Tasks` (no field `NoSuch`) and the custom function
/// `cfa ( x ) = x`.
struct File {
    mem: MemoryContext,
}

impl File {
    fn new() -> Self {
        File {
            mem: MemoryContext {
                table: "fnd".into(),
                ..MemoryContext::default()
            },
        }
    }
}

const C_T: [&str; 10] = ["c", "", "x", "b", "a", "y", "c", "", "x", "b"];

impl Context for File {
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        self.record_field(table, name, 1, 1)
    }
    fn variable(&self, name: &str, rep: i64) -> Value {
        self.mem.variable(name, rep)
    }
    fn set_variable(&mut self, name: &str, rep: i64, value: Value) {
        self.mem.set_variable(name, rep, value);
    }
    fn current_year(&self) -> i32 {
        2026
    }
    fn custom_function(&self, name: &str) -> Option<CustomFunction> {
        name.eq_ignore_ascii_case("cfa").then(|| CustomFunction {
            name: "cfa".into(),
            params: vec!["x".into()],
            body: "x".into(),
        })
    }
    fn is_related(&self, table: &str) -> bool {
        table.eq_ignore_ascii_case("C")
    }
    fn record_count(&self, table: Option<&str>) -> Result<usize, u32> {
        match table.map(str::to_lowercase).as_deref() {
            None | Some("fnd") => Ok(50),
            Some("c") => Ok(10),
            Some("tasks") => Ok(1),
            _ => Err(106),
        }
    }
    fn record_field(
        &self,
        table: Option<&str>,
        name: &str,
        n: usize,
        _rep: i64,
    ) -> Result<Value, u32> {
        let t = table.map(str::to_lowercase);
        let name = name.to_lowercase();
        match (t.as_deref(), name.as_str()) {
            (Some("c"), "t") => Ok(Value::Text(C_T[n - 1].into())),
            (Some("c"), "id") => Ok(Value::number(cal02::Number::from_i64(9 + n as i64))),
            (None | Some("fnd"), "t") => Ok(Value::Text("f".into())),
            (None | Some("fnd"), "id") => Ok(Value::number(cal02::Number::from_i64(n as i64))),
            (None | Some("fnd" | "c" | "tasks"), _) => Err(102),
            _ => Err(106),
        }
    }
}

/// `(expression, text, EvaluationError)` in `loc`.
fn check(loc: &'static LocaleElements, rows: &[(&str, &str, u32)]) {
    let mut fail = Vec::new();
    for &(src, text, code) in rows {
        let out = evaluate(src, loc, &mut File::new());
        let got = (out.text(loc), out.error);
        if got != (text.to_string(), code) {
            fail.push(format!("{src}\n    want {text:?} ({code})\n    got  {got:?}"));
        }
    }
    assert!(fail.is_empty(), "{}", fail.join("\n"));
}

/// `EvaluationError ( Evaluate ( src ) )`.
fn ev(src: &str) -> String {
    format!(
        "EvaluationError ( Evaluate ( \"{}\" ) )",
        src.replace('"', "\\\"")
    )
}

/// CAL-01 v1.4 §2.8: an empty last `Case` argument (SY01, SY02).
#[test]
fn sy01_sy02_empty_argument() {
    check(
        en(),
        &[
            ("Case ( 1 ; 2 ; )", "2", 0),
            ("Case ( 0 ; 2 ; )", "", 0),
            (&ev("Case ( 1 ; 2 ; )"), "0", 0),
            (&ev("Case ( 1 ; )"), "1204", 0),
            (&ev("Case ( 1 ; 2 ; 3 ; )"), "1204", 0),
            (&ev("If ( 1 ; 2 ; )"), "1204", 0),
            (&ev("Left ( \"abc\" ; )"), "1204", 0),
        ],
    );
    assert!(cal01::parse("Case ( 1 ; 2 ; 3 ; )", en(), &File::new()).is_err());
}

/// Optional last arguments (SY03).
#[test]
fn sy03_optional_last_arguments() {
    check(
        en(),
        &[
            (&ev("Location ( 1 )"), "0", 0),
            (&ev("Location ( 1 ; 2 )"), "0", 0),
            (&ev("LocationValues ( 1 )"), "0", 0),
            (&ev("LocationValues ( 1 ; 2 )"), "0", 0),
            (&ev("Furigana ( \"a\" )"), "0", 0),
            (&ev("Furigana ( \"a\" ; 1 )"), "0", 0),
            (&ev("GetRecordIDsFromFoundSet ( 1 )"), "0", 0),
            (&ev("GetRecordIDsFromFoundSet ( 1 ; 2 )"), "10", 0),
            (&ev("Location ( )"), "1204", 0),
        ],
    );
    assert!(cal01::parse("Location ( 1 )", en(), &File::new()).is_ok());
}

/// `Get` with something that is not a parameter name (SY04).
#[test]
fn sy04_get_not_a_name() {
    check(
        en(),
        &[
            (&ev("Get ( 1 )"), "1215", 0),
            (&ev("Get ( Foo )"), "1215", 0),
            (&ev("Get ( \"FoundCount\" )"), "1215", 0),
        ],
    );
    assert!(cal01::parse("Get ( 1 )", en(), &File::new()).is_err());
}

/// A table with no field (SY05).
#[test]
fn sy05_table_with_no_field() {
    check(
        en(),
        &[
            (&ev("x::"), "106", 0),
            (&ev("x::y"), "106", 0),
            (&ev("Tasks::NoSuch"), "102", 0),
        ],
    );
}

/// Argument counts refused at entry (SY06).
#[test]
fn sy06_argument_counts() {
    check(
        en(),
        &[
            (&ev("Substitute ( \"a\" ; \"b\" )"), "1201", 0),
            (&ev("Substitute ( \"a\" ; \"b\" ; \"c\" ; \"d\" )"), "1202", 0),
            (
                "Substitute ( \"a\" ; [ \"a\" ; \"b\" ] ; [ \"b\" ; \"c\" ] )",
                "c",
                0,
            ),
            (&ev("JSONSetElement ( \"{}\" ; \"a\" ; 1 )"), "1201", 0),
            (&ev("If ( 1 )"), "1201", 0),
        ],
    );
}

/// A Let name where a field is required (SY07): 102 through `Evaluate`,
/// accepted typed and shown « <Rubrique manquante> », saved in a stored
/// calculation (whose value is then `?`).
#[test]
fn sy07_let_name_in_aggregate() {
    let src = "Let ( Amount = 5 ; Sum ( Amount ) )";
    check(
        en(),
        &[(&ev(src), "102", 0), ("Let ( Amount = 5 ; Amount )", "5", 0)],
    );
    let mut f = File::new();
    assert!(cal01::parse(src, fr(), &f).is_ok());
    assert_eq!(
        cal01::data_viewer(src, fr(), &mut f.mem),
        "<Rubrique manquante>"
    );
    assert!(evaluate(src, en(), &mut f).result.is_err());
}

/// CAL-02 v1.6 §2.11 (MI01–MI04).
#[test]
fn mi01_mi04() {
    for loc in [en(), fr()] {
        check(
            loc,
            &[
                ("Mod ( 5 ; \"\" )", "?", 15),
                ("GetAsBoolean ( 1/10^16 )", "1", 0),
                ("GetAsBoolean ( 1/10^17 )", "1", 0),
                ("GetAsBoolean ( 1/10^400 )", "0", 0),
            ],
        );
    }
}

/// While `W(n; b)` of CAL-04 §3.3.
fn w(n: u32, b: &str) -> String {
    format!("While ( [ i = 0 ; s = 0 ] ; i < {n} ; [ i = i + 1 ; s = s + {b} ] ; s )")
}

/// CAL-04 v1.2 §2.7: at most 49 999 custom function calls per evaluation,
/// counted over the whole of it (CF01–CF06).
#[test]
fn cf01_cf06_custom_call_limit() {
    let three = "cfa ( 1 ) + cfa ( 1 ) + cfa ( 1 )";
    let cf01 = w(16666, three);
    let w2 = w(25000, "cfa ( 1 ) + cfa ( 1 )");
    let joined = |n| {
        let x = w(n, "cfa ( 1 )");
        format!("{x} & \" \" & EvaluationError ( {x} )")
    };
    let rows: Vec<(String, &str, u32)> = vec![
        (cf01.clone(), "49998", 0),
        (format!("cfa ( 1 ) + {cf01}"), "49999", 0),
        (format!("cfa ( 1 ) + cfa ( 1 ) + {cf01}"), "?", cal01::UNCATCHABLE),
        (w(16667, three), "?", cal01::UNCATCHABLE),
        (w2.clone(), "?", cal01::UNCATCHABLE),
        (joined(24999), "24999 0", 0),
        (joined(25000), "?", cal01::UNCATCHABLE),
        (ev(&w2), "?", cal01::UNCATCHABLE),
        (ev(&cf01), "0", 0),
        (
            "Evaluate ( \"While ( [ i = 0 ] ; i < 50001 ; [ i = i + 1 ] ; i )\" )".into(),
            "?",
            cal01::UNCATCHABLE,
        ),
        // The While limit alone: 50 000 iterations work.
        ("While ( [ i = 0 ] ; i < 50000 ; [ i = i + 1 ] ; i )".into(), "50000", 0),
    ];
    let rows: Vec<(&str, &str, u32)> = rows.iter().map(|(s, t, c)| (s.as_str(), *t, *c)).collect();
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn_scoped(s, || check(en(), &rows))
            .unwrap()
            .join()
            .unwrap();
    });
}

/// CAL-10a v1.1 §2.15 (IC01–IC06), in both files.
#[test]
fn ic01_ic06() {
    for loc in [en(), fr()] {
        check(
            loc,
            &[
                ("Proper ( \"a\" & Char ( 160 ) & \"b\" )", "A\u{a0}b", 0),
                ("Code ( Trim ( Char ( 8203 ) & \"a\" ) )", "97", 0),
                ("Code ( Trim ( Char ( 8194 ) & \"a\" & Char ( 8195 ) ) )", "97", 0),
                ("TrimAll ( \"a、b\" ; 0 ; 1 )", "a 、 b", 0),
                ("TrimAll ( \"Ａ a\" ; 0 ; 0 )", "Ａa", 0),
                ("TrimAll ( \"漢字 .\" ; 0 ; 0 )", "漢字.", 0),
            ],
        );
    }
}

/// CAL-10b v1.0.3 §2.3.1 (SC01–SC04), in both files.
#[test]
fn sc01_sc04() {
    for loc in [en(), fr()] {
        check(
            loc,
            &[
                ("SortValues ( \"2¶1¶x¶1/1/2003\" ; -3 )", "x\r1/1/2003\r2\r1\r", 0),
                ("SortValues ( \"x¶1/1/2003¶2¶1\" ; -3 )", "x\r1/1/2003\r2\r1\r", 0),
                ("SortValues ( \"1/1/2003¶2¶x\" ; -3 )", "x\r1/1/2003\r2\r", 0),
                ("SortValues ( \"2¶x¶1\" ; -3 )", "x\r2\r1\r", 0),
            ],
        );
    }
}

/// CAL-15 v1.4 §2.7 (DS01–DS07).
#[test]
fn ds01_ds07() {
    check(
        en(),
        &[
            ("GetAsText ( GetAsDate ( \"1.15.2024\" ) )", "1.15.2024", 0),
            ("GetAsNumber ( GetAsDate ( \"1.15.2024\" ) )", "738900", 0),
            ("GetAsDate ( \"1.15.2024\" ) + 1", "1/16/2024", 0),
            ("GetAsText ( GetAsDate ( \"31.12.2019\" ) )", "?", 500),
            ("GetAsNumber ( GetAsDate ( \"31.12.2019\" ) )", "?", 500),
            ("GetAsText ( GetAsDate ( \"1/15/2024\" ) )", "1/15/2024", 0),
            ("GetAsNumber ( GetAsDate ( \"1-15-2024\" ) )", "738900", 0),
            ("GetAsNumber ( GetAsDate ( \"1/15/2024\" ) )", "738900", 0),
        ],
    );
    check(
        fr(),
        &[
            ("GetAsText ( GetAsDate ( \"1.15.2024\" ) )", "?", 500),
            ("GetAsText ( GetAsDate ( \"31.12.2019\" ) )", "31.12.2019", 0),
            ("GetAsNumber ( GetAsDate ( \"31.12.2019\" ) )", "737424", 0),
            ("GetAsText ( GetAsDate ( \"1/15/2024\" ) )", "?", 500),
            ("GetAsText ( GetAsDate ( \"15-1-2024\" ) )", "15-01-2024", 0),
            ("GetAsText ( GetAsDate ( \"015/01/2024\" ) )", "15/01/2024", 0),
            ("GetAsText ( GetAsDate ( \"15/01/2024\" ) + 0 )", "15/01/2024", 0),
        ],
    );
}

/// CAL-16 v1.5 §2.8 (MM01–MM04).
#[test]
fn mm01_mm04() {
    let mut rows: Vec<(String, String, u32)> = vec![
        ("Max ( \"10\" ; \"9\" )".into(), "9".into(), 0),
        ("Min ( \"10\" ; \"9\" )".into(), "10".into(), 0),
        ("Max ( \"abc\" ; \"9\" )".into(), "abc".into(), 0),
        ("Max ( Date ( 1 ; 1 ; 2001 ) ; Date ( 1 ; 1 ; 2000 ) )".into(), "1/1/2001".into(), 0),
        (
            "GetAsNumber ( Max ( Date ( 1 ; 1 ; 2001 ) ; Date ( 1 ; 1 ; 2000 ) ) )".into(),
            "730486".into(),
            0,
        ),
        ("Max ( Date ( 1 ; 1 ; 2001 ) ; Date ( 1 ; 1 ; 2000 ) ) + 1".into(), "1/2/2001".into(), 0),
        ("Max ( Time ( 1 ; 0 ; 0 ) ; Time ( 2 ; 0 ; 0 ) )".into(), "2:00:00".into(), 0),
        ("Max ( Time ( 1 ; 0 ; 0 ) ; Time ( 2 ; 0 ; 0 ) ) + 1".into(), "2:00:01".into(), 0),
        ("Count ( C::t )".into(), "8".into(), 0),
        ("GetNthRecord ( fnd::t ; 99 )".into(), "?".into(), 14),
    ];
    for n in 0..=12usize {
        let (t, id, code) = match n {
            1..=10 => (C_T[n - 1].to_string(), (9 + n).to_string(), 0),
            _ => ("?".into(), "?".into(), 14),
        };
        rows.push((format!("GetNthRecord ( C::t ; {n} )"), t, code));
        rows.push((format!("GetNthRecord ( C::id ; {n} )"), id, code));
    }
    let rows: Vec<(&str, &str, u32)> = rows
        .iter()
        .map(|(s, t, c)| (s.as_str(), t.as_str(), *c))
        .collect();
    check(en(), &rows);
    check(
        fr(),
        &[
            ("Max ( Date ( 1 ; 1 ; 2001 ) ; Date ( 1 ; 1 ; 2000 ) )", "01/01/2001", 0),
            ("Max ( Date ( 1 ; 1 ; 2001 ) ; Date ( 1 ; 1 ; 2000 ) ) + 1", "02/01/2001", 0),
            ("Max ( Time ( 1 ; 0 ; 0 ) ; Time ( 2 ; 0 ; 0 ) )", "02:00:00", 0),
            ("Max ( Time ( 1 ; 0 ; 0 ) ; Time ( 2 ; 0 ; 0 ) ) + 1", "02:00:01", 0),
        ],
    );
}

/// CAL-17 v1.3 §2.12 (LK10, LK12). LK11 (no related record) is not
/// checked: see the integration notes.
#[test]
fn lk10_lk12() {
    check(
        en(),
        &[
            ("Lookup ( C::t )", "c", 0),
            ("LookupNext ( C::t ; Higher )", "c", 0),
            ("LookupNext ( C::t ; Lower )", "c", 0),
            ("Evaluate ( \"IsEmpty ( NoSuchField )\" )", "?", 102),
            (&ev("NoSuchField"), "102", 0),
        ],
    );
}

/// CAL-19 v1.2 §2.8 (HX01), in both files.
#[test]
fn hx01() {
    for loc in [en(), fr()] {
        check(loc, &[("Length ( HexDecode ( \"414243\" ; \"x.bin\" ) )", "3", 0)]);
    }
}
