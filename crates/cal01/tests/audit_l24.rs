//! Behaviour the audit of the specs against the code found missing, one
//! test per rule.
#![allow(clippy::panic)]

use cal01::{Context, LocaleElements, MemoryContext, SqlTable, Value, evaluate};

fn ctx() -> MemoryContext {
    MemoryContext {
        table: "t".into(),
        current_year: 2026,
        ..MemoryContext::default()
    }
}

/// The result in a file of locale `loc`, `#` and the error code.
fn in_locale(src: &str, loc: &'static LocaleElements) -> String {
    let out = evaluate(src, loc, &mut ctx());
    format!("{}#{}", out.text(loc), out.error)
}

#[track_caller]
fn check(cases: &[(&str, &str)]) {
    for (src, want) in cases {
        assert_eq!(in_locale(src, fmlocale::en_us()), *want, "{src}");
    }
}

/// CAL-01 §2.4 (VC04, VC05).
#[test]
fn a_variable_keeps_its_error() {
    check(&[
        ("Let ( [ $e = 1/0 ] ; 1 ) & \"|\" & $e", "1|?#15"),
        ("Let ( [ $e2 = 1/0 ] ; $e2 )", "?#15"),
        ("Let ( [ $x = 5 ; $x = 1/0 ] ; $x )", "?#15"),
        // The code stays recorded, as for any other use of the error.
        ("Let ( [ $x = 1/0 ; $x = 5 ] ; $x )", "5#15"),
    ]);
    let mut c = ctx();
    evaluate("Let ( [ $e = 1/0 ] ; 1 )", fmlocale::en_us(), &mut c);
    assert_eq!(c.variable("$e", 1), Value::Text("?".into()));
}

/// CAL-18 §2.4, §2.8: the digits of a whole number past 10^15.
#[test]
fn json_searches_keep_every_digit() {
    let a = "\"[1234567890123456789,2]\"";
    check(&[
        (
            &format!("JSONValueExists ( {a} ; \"\" ; 1234567890123456789 )"),
            "1#0",
        ),
        (
            &format!("JSONValueExists ( {a} ; \"\" ; 1234567890123456788 )"),
            "0#0",
        ),
        (
            "JSONValueExists ( \"[10000000000]\" ; \"\" ; 10^10 )",
            "1#0",
        ),
        ("JSONValueExists ( \"[0.5]\" ; \"\" ; .5 )", "1#0"),
        // Past 64 bits both are doubles.
        ("JSONValueExists ( \"[1e30]\" ; \"\" ; 10^30 )", "1#0"),
        ("JSONValueCount ( \"[-7,7]\" ; \"\" ; -7 )", "1#0"),
        (
            &format!("JSONGetElement ( {a} ; \"[0]\" )"),
            "1234567890123456789#0",
        ),
    ]);
}

/// CAL-15 §2.3, §2.4: numbers past the visible decimals or out of range.
#[test]
fn dates_and_times_with_extreme_numbers() {
    check(&[
        ("Date ( 1 ; 1 ; 2000 ) + .0000000001", "1/1/2000#0"),
        ("Seconds ( .0000000001 )", "0#0"),
        ("Date ( 1 ; 1 ; 2000 ) + 10^27", "?#500"),
        ("Date ( 1 ; 1 ; 2000 ) - 10^40", "?#500"),
        ("Time ( 10^23 ; 0 ; 0 )", "?#501"),
        ("Hour ( 10^30 )", "?#501"),
        ("Time ( 1 ; 0 ; 0 ) + 10^30", "?#501"),
    ]);
}

/// CAL-02 §2.4: a text where cal15 takes a number.
#[test]
fn texts_as_numbers_in_dates() {
    check(&[
        ("Date ( 1 ; 1 ; 2000 ) + \"1e1\"", "1/11/2000#0"),
        ("Date ( \"1e0\" ; 1 ; 2000 )", "1/1/2000#0"),
        ("GetAsNumber ( Time ( 0 ; \"1e1\" ; 0 ) )", "600#0"),
        ("Date ( \" \" ; 1 ; 2000 )", "?#500"),
        // CAL-D4 R5.
        ("Date ( \"?\" ; 1 ; 2000 )", "?#500"),
        ("Time ( 1 ; \"?\" ; 0 )", "?#501"),
    ]);
}

/// CAL-15 §2.4 with CAL-02 §2.9: a date against a text ignores case.
#[test]
fn a_time_compares_to_a_text_as_texts_do() {
    check(&[
        ("GetAsTime ( \"1:30 pm\" ) = \"1:30 pm\"", "1#0"),
        ("Date ( 1 ; 1 ; 2000 ) = \"1/1/2000\"", "1#0"),
        ("Date ( 1 ; 1 ; 2000 ) = \"1/2/2000\"", "0#0"),
    ]);
}

/// CAL-02 §2.11: a value that has no truth tests as true.
#[test]
fn an_unreadable_test_is_true() {
    let digits = "9".repeat(900);
    check(&[(&format!("If ( \"{digits}\" ; \"yes\" ; \"no\" )"), "yes#0")]);
}

/// CAL-02 §2.9 past Latin-1.
#[test]
fn accents_compare_as_their_letter() {
    check(&[
        ("\"Łódź\" = \"łodz\"", "1#0"),
        ("\"Łódź\" = \"lodz\"", "0#0"),
        ("\"ŠKODA\" = \"skoda\"", "1#0"),
        ("\"ệ\" = \"e\"", "1#0"),
        ("\"e\" & Char ( 769 ) = \"é\"", "1#0"),
        ("\"æ\" = \"ae\"", "0#0"),
    ]);
}

/// CAL-10a §2.1: a mark is part of its letter, in every script.
#[test]
fn marks_of_every_script() {
    for s in [
        "e\u{301}",
        "क\u{93F}",
        "ก\u{E34}",
        "ب\u{64E}",
        "ב\u{5B0}",
        "a\u{1AB0}",
        "𑀓\u{11038}",
        "\u{B95}\u{BBF}",
        "\u{1B05}\u{1B34}",
    ] {
        check(&[(
            &format!(
                "Length ( Left ( \"{s}x\" ; 1 ) & \"\" ) & \"/\" & Exact ( Left ( \"{s}x\" ; 1 ) ; \"{s}\" )"
            ),
            "1/1#0",
        )]);
    }
}

/// CAL-10a: case, spaces and marks.
#[test]
fn case_and_spaces_around_marks() {
    let m = "\u{301}";
    check(&[
        ("Proper ( \"ΟΔΟΣ ΟΔΟΣ\" )", "Οδος Οδος#0"),
        (&format!("Lower ( \"ΟΔΟ{m}Σ\" )"), &format!("οδο{m}ς#0")),
        (&format!("Lower ( \"ΟΣ{m}Δ\" )"), &format!("οσ{m}δ#0")),
    ]);
}

/// CAL-10a §2.10 with §2.1.
#[test]
fn trim_all_sees_the_letter_under_its_marks() {
    let m = "\u{301}";
    check(&[
        (
            &format!("TrimAll ( \"cafe{m} 日本\" ; 0 ; 0 )"),
            &format!("cafe{m}日本#0"),
        ),
        (
            &format!("TrimAll ( \"cafe{m}日本\" ; 0 ; 1 )"),
            &format!("cafe{m} 日本#0"),
        ),
    ]);
    // A long run of marks is not read again at each of them.
    let long = m.repeat(200_000);
    let src = format!("Length ( TrimAll ( \"e{long}\" ; 0 ; 1 ) )");
    check(&[(&src, "1#0")]);
}

/// CAL-10a §2.11: two halves of a character that meet are one.
#[test]
fn halves_meet_in_replace_and_substitute() {
    check(&[
        (
            "Exact ( Replace ( Char ( 55357 ) ; 2 ; 0 ; Char ( 56832 ) ) ; \"😀\" )",
            "1#0",
        ),
        (
            "Length ( Replace ( Char ( 55357 ) & \"x\" ; 2 ; 1 ; Char ( 56832 ) ) )",
            "1#0",
        ),
        (
            "Exact ( Substitute ( Char ( 55357 ) & \"x\" & Char ( 56832 ) ; \"x\" ; \"\" ) ; \"😀\" )",
            "1#0",
        ),
    ]);
}

/// 🔸 `Code` past the numbers a text gives.
#[test]
fn code_of_a_long_text_is_not_empty() {
    check(&[(&format!("Code ( \"{}\" )", "a".repeat(400)), "?#0")]);
}

/// CAL-16 (SY07): a rebound name is no parameter any more.
#[test]
fn a_rebound_parameter_is_not_a_field() {
    struct Cf(MemoryContext);
    impl Context for Cf {
        fn field(&self, t: Option<&str>, n: &str) -> Result<Value, u32> {
            self.0.field(t, n)
        }
        fn variable(&self, n: &str, r: i64) -> Value {
            self.0.variable(n, r)
        }
        fn set_variable(&mut self, n: &str, r: i64, v: Value) {
            self.0.set_variable(n, r, v);
        }
        fn current_year(&self) -> i32 {
            2026
        }
        fn get(&self, p: &str) -> Value {
            self.0.get(p)
        }
        fn custom_function(&self, name: &str) -> Option<cal01::CustomFunction> {
            let body = match name.to_lowercase().as_str() {
                "plain" => "Sum ( f )",
                "rebound" => "Let ( [ f = 3 ] ; Sum ( f ) )",
                _ => return None,
            };
            Some(cal01::CustomFunction {
                name: name.into(),
                params: vec!["f".into()],
                body: body.into(),
            })
        }
    }
    let mut mem = ctx();
    mem.fields
        .push(("t".into(), "n".into(), Value::Text("7".into())));
    let mut c = Cf(mem);
    let loc = fmlocale::en_us();
    let out = evaluate("plain ( n )", loc, &mut c);
    assert_eq!((out.text(loc), out.error), ("7".into(), 0));
    let out = evaluate("rebound ( n )", loc, &mut c);
    assert_eq!((out.text(loc), out.error), ("?".into(), 102));
}

/// CAL-17 §2.9 (LK06): the formula's own occurrence.
#[test]
fn lookup_of_the_current_occurrence_is_unrelated() {
    struct Own(MemoryContext);
    impl Context for Own {
        fn field(&self, t: Option<&str>, n: &str) -> Result<Value, u32> {
            self.0.field(t, n)
        }
        fn variable(&self, n: &str, r: i64) -> Value {
            self.0.variable(n, r)
        }
        fn set_variable(&mut self, n: &str, r: i64, v: Value) {
            self.0.set_variable(n, r, v);
        }
        fn current_year(&self) -> i32 {
            2026
        }
        fn get(&self, p: &str) -> Value {
            self.0.get(p)
        }
        fn context_occurrence(&self) -> Option<String> {
            Some("t".into())
        }
        // The check at evaluation, for a formula accepted elsewhere.
        fn is_related(&self, _: &str) -> bool {
            true
        }
    }
    let mut mem = ctx();
    mem.fields
        .push(("t".into(), "n".into(), Value::Text("7".into())));
    let shown = cal01::data_viewer(
        "\"x\" & Lookup ( t::n ; \"no\" )",
        fmlocale::en_us(),
        &mut Own(mem),
    );
    assert_eq!(shown, cal01::TABLE_UNRELATED);
}

/// CAL-19 §2.1, CAL-22: the parameters these take.
#[test]
fn parameter_counts() {
    for src in [
        "GetLiveText ( \"\" )",
        "GetLiveTextAsJSON ( \"\" ; \"fr\" ; 1 )",
        "GetTextFromPDF ( \"\" ; 1 )",
        "GetAVPlayerAttribute ( \"position\" ; 1 )",
    ] {
        assert!(
            cal01::parse(src, fmlocale::en_us(), &ctx()).is_err(),
            "{src}"
        );
    }
}

struct Sql(MemoryContext);

impl Context for Sql {
    fn field(&self, t: Option<&str>, n: &str) -> Result<Value, u32> {
        self.0.field(t, n)
    }
    fn variable(&self, n: &str, r: i64) -> Value {
        self.0.variable(n, r)
    }
    fn set_variable(&mut self, n: &str, r: i64, v: Value) {
        self.0.set_variable(n, r, v);
    }
    fn current_year(&self) -> i32 {
        2026
    }
    fn get(&self, p: &str) -> Value {
        self.0.get(p)
    }
    fn sql_table(&self, name: &str) -> Option<SqlTable> {
        (name == "fnd").then(|| SqlTable {
            columns: vec![
                ("id".into(), "Number".into()),
                ("t".into(), "Text".into()),
                ("d".into(), "Date".into()),
            ],
            rows: vec![vec![
                Value::Text("1".into()),
                Value::Text("abc".into()),
                Value::Temporal(cal15::Value::Date {
                    serial: cal15::cal::serial(2020, 1, 15),
                    sep: None,
                }),
            ]],
            ids: None,
        })
    }
}

fn sql(query: &str, language: &str) -> String {
    let mut mem = ctx();
    mem.gets
        .push(("ApplicationLanguage".into(), Value::Text(language.into())));
    let src = format!("ExecuteSQLe ( \"{query}\" ; \"\" ; \"\" )");
    let out = evaluate(&src, fmlocale::fr_fr(), &mut Sql(mem));
    out.text(fmlocale::fr_fr())
}

/// CAL-41a §2.7: a syntax error is at its clause, an unclosed quote's too.
#[test]
fn sql_errors_are_at_their_clause() {
    for (q, at) in [
        ("SELECT id FROM fnd WHERE t = 'abc", "1:20"),
        ("SELECT id FROM", "1:11"),
        ("SELECT id FROM fnd JOIN", "1:20"),
        ("SELECT id FROM fnd OFFSET x ROWS", "1:20"),
        ("SELECT id FROM fnd FETCH FIRST x ROWS ONLY", "1:20"),
        ("SELECT # FROM fnd", "1:1"),
    ] {
        let want = format!("FQL0001/({at})");
        assert!(
            sql(q, "French").contains(&want),
            "{q}: {}",
            sql(q, "French")
        );
    }
    assert_eq!(sql("SELECT id FROM fnd OFFSET 0 ROWS", "French"), "1");
}

/// CAL-41b §2.2: names in the application's language; REC-06 §2.2 (V15).
#[test]
fn sql_functions() {
    let q = "SELECT DAYNAME(d), MONTHNAME(d) FROM fnd";
    assert_eq!(sql(q, "English"), "Wednesday,January");
    assert_eq!(sql(q, "French"), "mercredi,janvier");
    assert_eq!(sql("SELECT LENGTH(t) FROM fnd", "French"), "3");
    assert!(sql("SELECT LENGTH(id) FROM fnd", "French").contains(
        "FQL0021/(1:7): Parameter number 1 to the function \"LENGTH\" is not of the correct type."
    ));
}

/// LAY-03 §2.9.4, §2.9.8: the computer's own formats.
#[test]
fn system_formats_follow_the_computer() {
    use cal01::display::{DateFormat, FieldFormat, TimeFormat, TimeStyle, display};
    let show = |v: &str, ty: &str, long: bool, system: &'static LocaleElements| {
        let f = FieldFormat {
            date: DateFormat::SystemLong,
            time: TimeFormat {
                style: if long {
                    TimeStyle::SystemLong
                } else {
                    TimeStyle::SystemShort
                },
                ..TimeFormat::default()
            },
            ..FieldFormat::default()
        };
        display(v, ty, &f, 2026, fmlocale::fr_fr(), system, true)
    };
    let (fr, us) = (fmlocale::fr_fr(), fmlocale::en_us());
    let (de, ja) = (fmlocale::de_de(), fmlocale::ja_jp());
    assert_eq!(
        show("25/11/2020", "Date", true, de),
        "Mittwoch, 25. November 2020"
    );
    assert_eq!(show("25/11/2020", "Date", true, ja), "2020年11月25日");
    let mut before = us.clone();
    before.suffix_12h = false;
    let before = Box::leak(Box::new(before));
    assert_eq!(show("13:05:09", "Time", false, before), "PM 1:05");
    assert_eq!(show("13:05:09", "Time", true, us), "1:05:09 PM");
    assert_eq!(show("00:05:09", "Time", false, us), "12:05 AM");
    assert_eq!(show("13:05:09", "Time", true, fr), "13:05:09");
    assert_eq!(
        show("25/11/2020", "Date", true, fr),
        "mercredi 25 novembre 2020"
    );
    assert_eq!(
        show("25/11/2020", "Date", true, us),
        "Wednesday, November 25, 2020"
    );
}
