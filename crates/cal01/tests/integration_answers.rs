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
        table.eq_ignore_ascii_case("C") || table.eq_ignore_ascii_case("D")
    }
    fn record_count(&self, table: Option<&str>) -> Result<usize, u32> {
        match table.map(str::to_lowercase).as_deref() {
            None | Some("fnd") => Ok(50),
            Some("c") => Ok(10),
            Some("d") => Ok(0),
            Some("tasks") => Ok(1),
            _ => Err(106),
        }
    }
    /// `D` has no related record; a lower key gives `x` (LK14).
    fn lookup_next(&self, _table: &str, _name: &str, higher: bool) -> Result<Value, u32> {
        if higher {
            Err(401)
        } else {
            Ok(Value::Text("x".into()))
        }
    }
    /// `rp`: a repeating text field, `10`, `9`, empty (MM06).
    fn repetitions(&self, _table: Option<&str>, name: &str) -> usize {
        if name.eq_ignore_ascii_case("rp") {
            3
        } else {
            1
        }
    }
    fn field_rep(&self, table: Option<&str>, name: &str, rep: i64) -> Result<Value, u32> {
        if name.eq_ignore_ascii_case("rp") {
            let r = ["10", "9", ""];
            return Ok(Value::Text(
                r.get(rep as usize - 1).unwrap_or(&"").to_string(),
            ));
        }
        self.record_field(table, name, 1, rep)
    }
    /// IDs 1–33 and 52–68 (CAL-21 §2.3).
    fn found_ids(&self) -> Vec<u64> {
        (1..=33).chain(52..=68).collect()
    }
    fn occurrence_ids(&self, name: &str) -> Option<Vec<u64>> {
        match name.to_lowercase().as_str() {
            "fnd" => Some(self.found_ids()),
            "c" => Some((10..=19).collect()),
            _ => None,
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
            (None | Some("fnd"), "rp") => self.field_rep(None, "rp", 1),
            (Some("d"), "t") => Ok(Value::empty()),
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
            fail.push(format!(
                "{src}\n    want {text:?} ({code})\n    got  {got:?}"
            ));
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
            (
                &ev("Substitute ( \"a\" ; \"b\" ; \"c\" ; \"d\" )"),
                "1202",
                0,
            ),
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
        &[
            (&ev(src), "102", 0),
            ("Let ( Amount = 5 ; Amount )", "5", 0),
        ],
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
        (
            format!("cfa ( 1 ) + cfa ( 1 ) + {cf01}"),
            "?",
            cal01::UNCATCHABLE,
        ),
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
        (
            "While ( [ i = 0 ] ; i < 50000 ; [ i = i + 1 ] ; i )".into(),
            "50000",
            0,
        ),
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
                (
                    "Code ( Trim ( Char ( 8194 ) & \"a\" & Char ( 8195 ) ) )",
                    "97",
                    0,
                ),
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
                (
                    "SortValues ( \"2¶1¶x¶1/1/2003\" ; -3 )",
                    "x\r1/1/2003\r2\r1\r",
                    0,
                ),
                (
                    "SortValues ( \"x¶1/1/2003¶2¶1\" ; -3 )",
                    "x\r1/1/2003\r2\r1\r",
                    0,
                ),
                (
                    "SortValues ( \"1/1/2003¶2¶x\" ; -3 )",
                    "x\r1/1/2003\r2\r",
                    0,
                ),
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
            (
                "GetAsText ( GetAsDate ( \"31.12.2019\" ) )",
                "31.12.2019",
                0,
            ),
            ("GetAsNumber ( GetAsDate ( \"31.12.2019\" ) )", "737424", 0),
            ("GetAsText ( GetAsDate ( \"1/15/2024\" ) )", "?", 500),
            ("GetAsText ( GetAsDate ( \"15-1-2024\" ) )", "15-01-2024", 0),
            (
                "GetAsText ( GetAsDate ( \"015/01/2024\" ) )",
                "15/01/2024",
                0,
            ),
            (
                "GetAsText ( GetAsDate ( \"15/01/2024\" ) + 0 )",
                "15/01/2024",
                0,
            ),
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
        (
            "Max ( Date ( 1 ; 1 ; 2001 ) ; Date ( 1 ; 1 ; 2000 ) )".into(),
            "1/1/2001".into(),
            0,
        ),
        (
            "GetAsNumber ( Max ( Date ( 1 ; 1 ; 2001 ) ; Date ( 1 ; 1 ; 2000 ) ) )".into(),
            "730486".into(),
            0,
        ),
        (
            "Max ( Date ( 1 ; 1 ; 2001 ) ; Date ( 1 ; 1 ; 2000 ) ) + 1".into(),
            "1/2/2001".into(),
            0,
        ),
        (
            "Max ( Time ( 1 ; 0 ; 0 ) ; Time ( 2 ; 0 ; 0 ) )".into(),
            "2:00:00".into(),
            0,
        ),
        (
            "Max ( Time ( 1 ; 0 ; 0 ) ; Time ( 2 ; 0 ; 0 ) ) + 1".into(),
            "2:00:01".into(),
            0,
        ),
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
            (
                "Max ( Date ( 1 ; 1 ; 2001 ) ; Date ( 1 ; 1 ; 2000 ) )",
                "01/01/2001",
                0,
            ),
            (
                "Max ( Date ( 1 ; 1 ; 2001 ) ; Date ( 1 ; 1 ; 2000 ) ) + 1",
                "02/01/2001",
                0,
            ),
            (
                "Max ( Time ( 1 ; 0 ; 0 ) ; Time ( 2 ; 0 ; 0 ) )",
                "02:00:00",
                0,
            ),
            (
                "Max ( Time ( 1 ; 0 ; 0 ) ; Time ( 2 ; 0 ; 0 ) ) + 1",
                "02:00:01",
                0,
            ),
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
        check(
            loc,
            &[("Length ( HexDecode ( \"414243\" ; \"x.bin\" ) )", "3", 0)],
        );
    }
}

// ---------------------------------------------------------------- round 2
// The round-2 answers (2026-12-05): CAL-10a v1.2 (IC07–IC09), CAL-10b
// v1.0.4 (SC05–SC17), CAL-16 v1.6 (MM05, MM06), CAL-17 v1.4 (LK14),
// CAL-18 v1.4 §2.8 (J), CAL-21 v1.1.2 (R01, V21).

/// CAL-17 v1.4 §2.12 (LK14): no related record, no fail expression.
#[test]
fn lk14_no_related_record() {
    check(
        en(),
        &[
            ("Lookup ( D::t )", "?", 401),
            (&ev("Lookup ( D::t )"), "401", 0),
            ("Lookup ( D::t ; \"none\" )", "none", 0),
            ("LookupNext ( D::t ; Higher )", "?", 401),
            ("LookupNext ( D::t ; Lower )", "x", 0),
        ],
    );
}

/// CAL-10b v1.0.4 §2.3.1 (SC05–SC17): integers are not dates.
#[test]
fn sc05_sc17_integers_are_not_dates() {
    let s = |v: &str, k: i32| format!("SortValues ( \"{v}\" ; {k} )");
    let rows = [
        (s("2¶1¶x¶1/1/2003", 3), "1/1/2003\r2\r1\rx\r"),
        (s("x¶1/1/2003¶2¶1", 3), "1/1/2003\rx\r2\r1\r"),
        (s("1/1/2003¶2¶x", 3), "1/1/2003\r2\rx\r"),
        (s("2¶x¶1", 3), "2\rx\r1\r"),
        (s("800000¶2¶1/1/2003", 3), "1/1/2003\r800000\r2\r"),
        (s("2¶1", 3), "2\r1\r"),
        (s("2¶1", -3), "2\r1\r"),
        (s("1¶2", 3), "1\r2\r"),
        (s("1¶2", -3), "1\r2\r"),
        (s("2¶x", 3), "2\rx\r"),
        (s("2¶x", -3), "x\r2\r"),
        (s("x¶1/1/2003", 3), "1/1/2003\rx\r"),
        (s("x¶1/1/2003", -3), "x\r1/1/2003\r"),
        (s("3¶1/1/2003", 3), "1/1/2003\r3\r"),
        (s("3¶1/1/2003", -3), "1/1/2003\r3\r"),
        (s("y¶x", 3), "y\rx\r"),
        (s("y¶x", -3), "y\rx\r"),
        (s("2¶x¶1/1/2003¶1¶y", 3), "1/1/2003\r2\rx\r1\ry\r"),
        (s("2¶x¶1/1/2003¶1¶y", -3), "x\ry\r1/1/2003\r2\r1\r"),
        (s("5/1/2003¶1/1/2003", 3), "1/1/2003\r5/1/2003\r"),
        (s("5/1/2003¶1/1/2003", -3), "5/1/2003\r1/1/2003\r"),
        (s("800000¶1/1/2003", 3), "1/1/2003\r800000\r"),
        (s("800000¶1/1/2003", -3), "1/1/2003\r800000\r"),
    ];
    let rows: Vec<(&str, &str, u32)> = rows.iter().map(|(e, t)| (e.as_str(), *t, 0)).collect();
    check(fr(), &rows);
}

/// CAL-16 v1.6 §2.8 (MM05, MM06): a left-to-right pass; a repeating text
/// field compares as text.
#[test]
fn mm05_mm06_mixed_and_repeating_text() {
    check(
        fr(),
        &[
            ("Max ( \"10\" ; \"9\" ; 5 )", "9", 0),
            ("Max ( \"10\" ; 5 ; \"9\" )", "9", 0),
            ("Max ( 5 ; \"10\" ; \"9\" )", "9", 0),
            ("Max ( \"abc\" ; 5 ; \"9\" )", "9", 0),
            ("Max ( fnd::rp )", "9", 0),
            ("Min ( fnd::rp )", "10", 0),
        ],
    );
}

/// CAL-10a v1.2 §2.15 (IC07–IC09).
#[test]
fn ic07_ic09() {
    check(
        fr(),
        &[
            ("Code ( Proper ( Char ( 160 ) & \"a\" ) )", "9700160", 0),
            (
                "Code ( Proper ( Char ( 160 ) & \"ab\" ) )",
                "980009700160",
                0,
            ),
            ("TrimAll ( \"漢字.\" ; 0 ; 1 )", "漢字 .", 0),
            ("TrimAll ( \"a.漢字\" ; 0 ; 1 )", "a. 漢字", 0),
            ("TrimAll ( \"a .\" ; 0 ; 1 )", "a .", 0),
            (
                "Code ( Trim ( Char ( 8239 ) & \"a\" & Char ( 8239 ) ) )",
                "82390009708239",
                0,
            ),
            (
                "Code ( Trim ( Char ( 8192 ) & \"a\" & Char ( 8202 ) ) )",
                "97",
                0,
            ),
            (
                "Code ( Trim ( Char ( 8287 ) & \"a\" & Char ( 8197 ) ) )",
                "97",
                0,
            ),
        ],
    );
}

/// CAL-21 v1.1.2 §2.3 (R01): the second parameter is a table occurrence
/// name; the type constants.
#[test]
fn r01_record_ids_of_an_occurrence() {
    check(
        en(),
        &[
            ("GetRecordIDsFromFoundSet ( 3 )", "1-33\r52-68", 0),
            ("GetRecordIDsFromFoundSet ( 3 ; \"fnd\" )", "1-33\r52-68", 0),
            (
                "GetRecordIDsFromFoundSet ( 2 ; \"C\" )",
                "[10,11,12,13,14,15,16,17,18,19]",
                0,
            ),
            ("GetRecordIDsFromFoundSet ( 2 ; \"zz\" )", "?", 10),
            ("GetRecordIDsFromFoundSet ( 2 ; \"\" )", "?", 10),
            ("GetRecordIDsFromFoundSet ( 2 ; 2 )", "?", 10),
            (&ev("GetRecordIDsFromFoundSet ( 2 ; \"C\" ; 1 )"), "1202", 0),
            (
                "ValueNumber & ROWID & ValueNumberRanges & JSONStringRanges & \"/\" & ROWMODID",
                "0134/33",
                0,
            ),
            (
                "Left ( GetRecordIDsFromFoundSet ( ROWID ) ; 8 )",
                "[\"1\",\"2\"",
                0,
            ),
            ("GetRecordIDsFromFoundSet ( ROWMODID )", "?", 1708),
        ],
    );
}

/// CAL-21 v1.1.2 §2.2, CAL-42b v1.3 §2.7 (V21): `GetFieldName` of a
/// non-field is accepted and is 102.
#[test]
fn v21_get_field_name_of_a_non_field() {
    check(
        en(),
        &[
            ("GetFieldName ( 1 )", "?", 102),
            (&ev("GetFieldName ( 1 )"), "102", 0),
            (&ev("GetFieldName ( \"fnd::t\" )"), "102", 0),
        ],
    );
    let mut f = File::new();
    assert_eq!(
        cal01::data_viewer("GetFieldName ( 1 )", fr(), &mut f),
        "<Rubrique manquante>"
    );
}

/// CAL-42b v1.3 §2.7 (V20): `WindowNames` alone is accepted.
#[test]
fn v20_window_names_alone() {
    assert!(cal01::parse("WindowNames", en(), &File::new()).is_ok());
}

/// CAL-18 v1.4 §2.8: JSONValueExists, JSONAnyValuesExist, JSONUniqueValues.
#[test]
fn json_unlisted_functions() {
    check(
        en(),
        &[
            ("JSONValueExists ( \"[1,2,3]\" ; \"\" ; 2 )", "1", 0),
            ("JSONValueExists ( \"[1,2,3]\" ; \"\" ; \"2\" )", "1", 0),
            (
                "JSONValueExists ( \"{\\\"a\\\":[1,2]}\" ; \"a\" ; 2 )",
                "1",
                0,
            ),
            (
                "JSONValueExists ( \"{\\\"a\\\":[1,2]}\" ; \"a\" ; 5 )",
                "0",
                0,
            ),
            (
                "JSONValueExists ( \"[\\\"x\\\",\\\"y\\\"]\" ; \"\" ; \"y\" )",
                "1",
                0,
            ),
            ("JSONValueExists ( \"{\\\"a\\\":1}\" ; \"a\" ; 1 )", "0", 0),
            (
                "JSONValueExists ( \"{\\\"a\\\":1}\" ; \"a\" ; JSONNumber )",
                "0",
                0,
            ),
            (
                "JSONValueExists ( \"{\\\"a\\\":{\\\"b\\\":1}}\" ; \"a.b\" ; JSONNumber )",
                "0",
                0,
            ),
            (
                "JSONAnyValuesExist ( \"[1,2,3]\" ; \"\" ; \"[5,2]\" )",
                "1",
                0,
            ),
            (
                "JSONAnyValuesExist ( \"[1,2,3]\" ; \"\" ; \"[5,6]\" )",
                "0",
                0,
            ),
            (
                "JSONAnyValuesExist ( \"{\\\"a\\\":[1,2]}\" ; \"a\" ; \"[2]\" )",
                "1",
                0,
            ),
            ("JSONUniqueValues ( \"[1,2,2,3,1]\" ; \"\" )", "[1,2,3]", 0),
            (
                "JSONUniqueValues ( \"[\\\"b\\\",\\\"a\\\",\\\"b\\\"]\" ; \"\" )",
                "[\"b\",\"a\"]",
                0,
            ),
            (
                "JSONUniqueValues ( \"{\\\"a\\\":[1,1,2]}\" ; \"a\" )",
                "[1,2]",
                0,
            ),
            (
                "JSONUniqueValues ( \"[1,\\\"1\\\",1.0,true]\" ; \"\" )",
                "[1,1.0,true]",
                0,
            ),
            (
                "JSONUniqueValues ( \"[{\\\"a\\\":1},{\\\"a\\\":2}]\" ; \"a\" )",
                "",
                0,
            ),
        ],
    );
    let text = |src: &str| evaluate(src, en(), &mut File::new()).text(en());
    for (src, start) in [
        (
            "JSONValueExists ( \"nope\" ; \"a\" ; JSONString )",
            "? * Line 1, Column 1",
        ),
        (
            "JSONAnyValuesExist ( \"[1,2,3]\" ; \"5¶2\" ; JSONNumber )",
            "? * Line 1, Column 1",
        ),
        (
            "JSONAnyValuesExist ( \"[1,2,3]\" ; \"[5,2]\" ; \"[5]\" )",
            "? * Offset 2 in \"[5,2]\"",
        ),
    ] {
        assert!(text(src).starts_with(start), "{src}: {}", text(src));
    }
}

// ---------------------------------------------------------------- round 3
// The round-3 answers (2026-12-06): CAL-16 v1.7 (MM07), CAL-18 v1.5 §2.9
// (J40–J44). CAL-17 v1.5 (LK15) is in `cal17.rs`'s host.

/// CAL-16 v1.7 §2.8 (MM07): `Min` is the same pass as `Max`; a text with
/// no number compares as 0 against a number.
#[test]
fn mm07_min_and_text_as_zero() {
    let rows: Vec<(&str, &str, u32)> = [
        (r#"Min ( "10" ; "9" ; 5 )"#, "5"),
        (r#"Min ( 5 ; "10" ; "9" )"#, "5"),
        (r#"Min ( "abc" ; 5 ; "9" )"#, "9"),
        (r#"Min ( 5 ; "abc" )"#, "abc"),
        (r#"Min ( "abc" ; 5 )"#, "abc"),
        (r#"Max ( 5 ; "abc" )"#, "5"),
        (r#"Min ( "abc" ; -5 )"#, "-5"),
        (r#"Max ( "abc" ; -5 )"#, "abc"),
        (r#"Min ( "abc" ; "b" )"#, "abc"),
        (r#"Min ( "9" ; 10 )"#, "9"),
        (r#"Max ( "9" ; 10 )"#, "10"),
        (r#"Min ( "x" ; "abc" ; 5 )"#, "abc"),
        (r#"Max ( "abc" ; "x" ; 5 )"#, "5"),
        (r#"Min ( 5 ; "x" ; "abc" )"#, "abc"),
    ]
    .iter()
    .map(|&(s, t)| (s, t, 0))
    .collect();
    check(fr(), &rows);
}

/// CAL-18 v1.5 §2.9: case ignored (J40), JSONValueCount (J41),
/// JSONRemoveValues (J42), the extra arguments (J43), an object as
/// JSONAnyValuesExist's values (J44).
#[test]
fn json_unlisted_functions_continued() {
    let m1 = cal01::MINUS_ONE;
    check(
        en(),
        &[
            (
                r#"JSONUniqueValues ( "[\"a\",\"A\",\"a\"]" ; "" )"#,
                r#"["a"]"#,
                0,
            ),
            (
                r#"JSONUniqueValues ( "[\"A\",\"a\",\"b\",\"B\"]" ; "" )"#,
                r#"["A","b"]"#,
                0,
            ),
            (r#"JSONValueExists ( "[\"a\",\"b\"]" ; "" ; "A" )"#, "1", 0),
            (r#"JSONValueExists ( "[\"A\"]" ; "" ; "a" )"#, "1", 0),
            (
                r#"JSONAnyValuesExist ( "[\"a\"]" ; "" ; "[\"A\"]" )"#,
                "1",
                0,
            ),
            (r#"JSONValueCount ( "[1,2,2,3]" ; "" ; 2 )"#, "2", 0),
            (r#"JSONValueCount ( "[1,2,2,3]" ; "" ; 5 )"#, "0", 0),
            (r#"JSONValueCount ( "{\"a\":[1,1,2]}" ; "a" ; 1 )"#, "2", 0),
            (
                r#"JSONValueCount ( "[\"x\",\"X\",\"x\"]" ; "" ; "x" )"#,
                "3",
                0,
            ),
            (r#"JSONValueCount ( "[1,\"\",2]" ; "" ; "" )"#, "1", 0),
            (r#"JSONValueCount ( "[1,\"1\",1.0]" ; "" ; "1" )"#, "2", 0),
            (
                r#"JSONValueCount ( "[1,\"1\",1.0,true]" ; "" ; 1 )"#,
                "2",
                0,
            ),
            (r#"JSONValueCount ( "{\"a\":1}" ; "a" ; 1 )"#, "0", 0),
            (r#"JSONValueCount ( "{\"a\":1,\"b\":1}" ; "" ; 1 )"#, "0", 0),
            (r#"JSONRemoveValues ( "[1,2,3]" ; "" ; "[1,3]" )"#, "[2]", 0),
            (
                r#"JSONRemoveValues ( "[\"a\",\"A\",\"b\"]" ; "" ; "[\"a\"]" )"#,
                r#"["b"]"#,
                0,
            ),
            (
                r#"JSONRemoveValues ( "[1,\"1\",1.0]" ; "" ; "[1]" )"#,
                "[1.0]",
                0,
            ),
            (
                r#"JSONRemoveValues ( "{\"a\":[1,2,1],\"b\":1}" ; "a" ; "[1]" )"#,
                "[2]",
                0,
            ),
            (
                r#"JSONRemoveValues ( "{\"a\":1,\"b\":2}" ; "" ; "[1]" )"#,
                r#"{"a":1,"b":2}"#,
                0,
            ),
            (
                r#"JSONRemoveValues ( "[1,2,3]" ; "" ; "[2]" ; 1 )"#,
                "?",
                m1,
            ),
            (r#"JSONUniqueValues ( "[1,1]" ; "" ; 1 )"#, "?", m1),
            (r#"JSONUniqueValues ( "[]" ; "" ; JSONString )"#, "?", m1),
            (&ev(r#"JSONUniqueValues ( "[1,1]" ; "" ; 0 )"#), "-1", 0),
            (
                &ev(r#"JSONRemoveValues ( "[1,2,3]" ; "" ; "[2]" ; "x" )"#),
                "-1",
                0,
            ),
            (
                r#"JSONAnyValuesExist ( "[1,2]" ; "" ; "{\"x\":2}" )"#,
                "0",
                0,
            ),
            (r#"JSONAnyValuesExist ( "[1,2]" ; "" ; "{}" )"#, "0", 0),
            (r#"JSONAnyValuesExist ( "[1,2]" ; "" ; "[]" )"#, "0", 0),
            (
                r#"JSONAnyValuesExist ( "{\"k\":[1,2]}" ; "k" ; "{\"k\":2}" )"#,
                "0",
                0,
            ),
        ],
    );
    let text = |src: &str| evaluate(src, en(), &mut File::new()).text(en());
    for src in [
        r#"JSONRemoveValues ( "[1,2,3]" ; "" ; 2 )"#,
        r#"JSONRemoveValues ( "[1,2,3]" ; "" ; "a" )"#,
    ] {
        let t = text(src);
        assert!(
            t.starts_with("? ")
                && t.contains("A valid JSON document must be either an array or an object value."),
            "{src}: {t}"
        );
    }
    assert!(text(r#"JSONValueCount ( "nope" ; "" ; 1 )"#).starts_with("? * Line 1, Column 1"));
}

// ---------------------------------------------------------------- round 4
// The round-4 answers (2026-12-06): CAL-16 v1.8 (MM08), CAL-18 v1.6
// §2.10 (J45, J46).

/// CAL-16 v1.8 §2.8 (MM08): on a tie the first argument is kept.
#[test]
fn mm08_ties_keep_the_first() {
    check(
        fr(),
        &[
            (r#"Max ( "abc" ; 0 )"#, "abc", 0),
            (r#"Min ( "abc" ; 0 )"#, "abc", 0),
            (r#"Max ( 0 ; "abc" )"#, "0", 0),
            (r#"Min ( 0 ; "abc" )"#, "0", 0),
            (r#"Max ( "abc" ; "0" )"#, "abc", 0),
            (r#"Min ( "" ; 0 )"#, "0", 0),
            (r#"Max ( "abc" ; "def" ; 0 )"#, "def", 0),
        ],
    );
}

/// CAL-18 v1.6 §2.10: object or array elements make JSONUniqueValues,
/// JSONValueExists and JSONValueCount fail past `Let` and
/// `EvaluationError` (J45); JSONRemoveValues at paths that are not
/// arrays (J46).
#[test]
fn json_object_elements_and_remove_values_paths() {
    let u = cal01::UNCATCHABLE;
    let j45 = r#"JSONUniqueValues ( "[{\"a\":1},{\"a\":1}]" ; "" )"#;
    check(
        en(),
        &[
            (j45, "?", u),
            (&format!("Let ( x = {j45} ; Length ( x ) )"), "?", u),
            (&format!("EvaluationError ( {j45} )"), "?", u),
            (r#"JSONUniqueValues ( "[[1],[1]]" ; "" )"#, "?", u),
            (r#"JSONValueExists ( "[[1]]" ; "" ; "[1]" )"#, "?", u),
            (r#"JSONValueCount ( "[1,{\"a\":1}]" ; "" ; 1 )"#, "?", u),
            (
                r#"JSONGetElement ( "[{\"a\":1}]" ; "[0]" )"#,
                r#"{"a":1}"#,
                0,
            ),
            (
                r#"JSONRemoveValues ( "{\"a\":[1,2]}" ; "zz" ; "[1]" )"#,
                "",
                0,
            ),
            (r#"JSONRemoveValues ( "[1,2]" ; "[5]" ; "[1]" )"#, "", 0),
            (r#"JSONRemoveValues ( "{\"a\":5}" ; "a" ; "[5]" )"#, "5", 0),
            (
                r#"JSONRemoveValues ( "{\"a\":\"t\"}" ; "a" ; "[1]" )"#,
                "t",
                0,
            ),
            (
                r#"JSONRemoveValues ( "{\"a\":null}" ; "a" ; "[1]" )"#,
                "",
                0,
            ),
            (
                r#"JSONRemoveValues ( "{\"a\":{\"k\":1}}" ; "a" ; "[1]" )"#,
                r#"{"k":1}"#,
                0,
            ),
            (
                r#"JSONRemoveValues ( "[[1,2],3]" ; "[0]" ; "[1]" )"#,
                "[2]",
                0,
            ),
        ],
    );
}

/// CAL-18 v1.7 §2.10 (J47): the failure on object and array elements goes
/// through `Evaluate`, and JSONAnyValuesExist, JSONRemoveValues and
/// JSONValueCount fail on them in the array or among the values.
#[test]
fn json_object_elements_through_evaluate_and_other_functions() {
    let u = cal01::UNCATCHABLE;
    let j = r#"JSONUniqueValues ( "[{\"a\":1},{\"a\":1}]" ; "" )"#;
    let q = format!("\"{}\"", j.replace('\\', "\\\\").replace('"', "\\\""));
    check(
        en(),
        &[
            (&format!("Evaluate ( {q} )"), "?", u),
            (&format!("EvaluationError ( Evaluate ( {q} ) )"), "?", u),
            (&format!("\"x\" & Evaluate ( {q} ) & \"y\""), "?", u),
            (r#"JSONAnyValuesExist ( "[[1],2]" ; "" ; "[2]" )"#, "?", u),
            (
                r#"JSONRemoveValues ( "[{\"a\":1},2]" ; "" ; "[2]" )"#,
                "?",
                u,
            ),
            (r#"JSONValueCount ( "[[1],2]" ; "" ; 2 )"#, "?", u),
            (r#"JSONAnyValuesExist ( "[1,2]" ; "" ; "[[1]]" )"#, "?", u),
            (
                r#"JSONRemoveValues ( "[1,2]" ; "" ; "[{\"a\":1}]" )"#,
                "?",
                u,
            ),
            (r#"JSONAnyValuesExist ( "[1,2]" ; "" ; "[2]" )"#, "1", 0),
        ],
    );
}

/// CAL-18 v1.8 §2.10 (J57–J60): invalid JSON, then a path syntax error
/// (an ordinary text), then a path to nothing or to a non-array, and
/// only then an object among the values fails the whole expression.
#[test]
fn json_check_order_with_object_values() {
    let bad_path = "<? * Offset 1 in \"[-1]\"\r  JSON path syntax error.>";
    let wrap = |e: &str| format!("\"<\" & {e} & \">\"");
    let j57: Vec<String> = [
        r#"JSONRemoveValues ( "[1,2]" ; "[-1]" ; "[{\"a\":1}]" )"#,
        r#"JSONRemoveValues ( "[1,2]" ; "[-1]" ; "[2]" )"#,
        r#"JSONRemoveValues ( "[1,2]" ; "[-1]" ; "5¶2" )"#,
        r#"JSONAnyValuesExist ( "[1,2]" ; "[-1]" ; "[[1]]" )"#,
        r#"JSONAnyValuesExist ( "[1,2]" ; "[-1]" ; "[1]" )"#,
    ]
    .iter()
    .map(|e| wrap(e))
    .collect();
    let mut rows: Vec<(&str, &str, u32)> = j57.iter().map(|e| (e.as_str(), bad_path, 0)).collect();
    let rest = [
        wrap(r#"JSONRemoveValues ( "{\"a\":[1,2]}" ; "zz" ; "[{\"a\":1}]" )"#),
        wrap(r#"JSONAnyValuesExist ( "{\"a\":[1,2]}" ; "zz" ; "[[1]]" )"#),
        wrap(r#"JSONAnyValuesExist ( "{\"a\":[1,2]}" ; "zz" ; "[1]" )"#),
        wrap(r#"JSONRemoveValues ( "{\"a\":5}" ; "a" ; "[{\"a\":1}]" )"#),
        wrap(r#"JSONRemoveValues ( "[1,2" ; "" ; "[{\"a\":1}]" )"#),
    ];
    let wants = [
        "<>",
        "<0>",
        "<0>",
        "<5>",
        "<? * Line 1, Column 5\r  Missing ',' or ']' in array declaration>",
    ];
    rows.extend(rest.iter().zip(wants).map(|(e, w)| (e.as_str(), w, 0)));
    check(en(), &rows);
}

/// CAL-18 v1.9 §2.10 step 2b (J61–J64): an unreadable values text gives
/// its own parse error after invalid JSON and a path syntax error, ahead
/// of every path outcome; values that are an object count as no values.
#[test]
fn json_unreadable_values_order() {
    let wrap = |e: &str| format!("\"<\" & {e} & \">\"");
    let extra = "<? * Line 2, Column 1\r  Extra non-whitespace after JSON value.>";
    let open = "<? * Line 1, Column 3\r  Missing ',' or ']' in array declaration>";
    let scalar = "<? * Line 1, Column 1\r  A valid JSON document must be either an array or an object value.>";
    let mut rows: Vec<(String, String)> = Vec::new();
    for f in ["JSONAnyValuesExist", "JSONRemoveValues"] {
        // J61: a path to an array, to nothing, to a value, to an object,
        // to an array holding an array.
        for (doc, path) in [
            (r"[1,2,3]", ""),
            (r#"{\"a\":[1,2]}"#, "zz"),
            (r#"{\"a\":5}"#, "a"),
            (r#"{\"a\":{\"k\":1}}"#, "a"),
            (r"[[1],2]", ""),
        ] {
            rows.push((
                format!(r#"{f} ( "{doc}" ; "{path}" ; "5¶2" )"#),
                extra.into(),
            ));
        }
        // J62: the path error, and the JSON error, come first.
        rows.push((
            format!(r#"{f} ( "[1,2]" ; "[-1]" ; "5¶2" )"#),
            "<? * Offset 1 in \"[-1]\"\r  JSON path syntax error.>".into(),
        ));
        rows.push((
            format!(r#"{f} ( "[1,2" ; "" ; "5¶2" )"#),
            "<? * Line 1, Column 5\r  Missing ',' or ']' in array declaration>".into(),
        ));
        // J63.
        rows.push((format!(r#"{f} ( "[1,2,3]" ; "" ; "[1" )"#), open.into()));
        rows.push((
            format!(r#"{f} ( "{{\"a\":[1,2]}}" ; "zz" ; "[1" )"#),
            open.into(),
        ));
        rows.push((format!(r#"{f} ( "[1,2,3]" ; "" ; "3" )"#), scalar.into()));
    }
    // J64.
    rows.push((
        r#"JSONAnyValuesExist ( "[1,2,3]" ; "" ; "{\"a\":3}" )"#.into(),
        "<0>".into(),
    ));
    rows.push((
        r#"JSONRemoveValues ( "[1,2,3]" ; "" ; "{\"a\":3}" )"#.into(),
        "<[1,2,3]>".into(),
    ));
    let exprs: Vec<String> = rows.iter().map(|(e, _)| wrap(e)).collect();
    let rows: Vec<(&str, &str, u32)> = exprs
        .iter()
        .zip(&rows)
        .map(|(e, (_, w))| (e.as_str(), w.as_str(), 0))
        .collect();
    check(en(), &rows);
}
