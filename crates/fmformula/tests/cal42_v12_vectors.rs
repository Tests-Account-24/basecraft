//! CAL-42a and CAL-42b v1.2: the answers to the integration questions of
//! 2026-12-05, one test per answer, on the spec's vectors (CAL-42a §2.3,
//! §2.4, §2.7, §3.3; CAL-42b §2.1, §2.5, §2.6, §4.3).

use cal01::Expr;
use fmformula::*;

type R = Result<(), Error>;

const CTX: u32 = 1_065_089; // D00001
const C: u32 = 1_065_090; // D00002, related
const U: u32 = 1_065_092; // D00004, related to nothing

fn names() -> NameTable {
    NameTable {
        context: CTX,
        occurrences: vec![(CTX, "fnd".into()), (C, "C".into()), (U, "U".into())],
        fields: vec![
            (CTX, 6, "t".into()),
            (CTX, 7, "n".into()),
            (C, 6, "t".into()),
            (U, 6, "t".into()),
        ],
        ..Default::default()
    }
}

fn loc() -> &'static cal01::LocaleElements {
    fmlocale::fr_fr()
}

/// The stored text of a text constant (`13` count text `00`).
fn text(s: &str) -> String {
    let b = encode(&[Tok::Text(Str::new(s))], Form::Exec).unwrap_or_default();
    b.iter().map(|x| format!("{x:02X}")).collect()
}

/// Hex with any spacing; `N`k the number k (with `0020` when `src`), `_`
/// one space, `t` `n` the context fields 6 and 7, `S0` … the slots,
/// `"…"` a text constant (no blank inside).
fn h(s: &str, src: bool) -> Vec<u8> {
    let mut hex = String::new();
    for w in s.split_whitespace() {
        hex += &match w {
            "_" => "0C13017A00".into(),
            "t" => "16 00 04 03D00001 0201 06 0001".into(),
            "n" => "16 00 04 03D00001 0201 07 0001".into(),
            _ if w.starts_with('"') => text(w.trim_matches('"')),
            _ => match (w.strip_prefix('N'), w.strip_prefix('S')) {
                (Some(k), _) if k.parse::<u32>().is_ok() => {
                    let k: u32 = k.parse().unwrap_or(0);
                    let mut n = format!("1002 0001 0010 {k:08X} 00000000 00000000");
                    if src {
                        n += "0020";
                    }
                    n
                }
                (_, Some(k)) if k.parse::<u16>().is_ok() => format!("18 {k:0>4}"),
                _ => w.into(),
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

/// `text` compiles to `exec` (and to `source` when given); both forms
/// decode and re-encode, `05` displays as `text`, and `06` parses as a
/// tree that encodes back.
fn both(text: &str, source: Option<&str>, exec: &str) -> R {
    let n = names();
    let c = compile(text, loc(), &n)?;
    let x = h(exec, false);
    assert_eq!(c.exec, x, "{text} 06");
    if let Some(s) = source {
        assert_eq!(c.source, h(s, true), "{text} 05");
    }
    let src = roundtrip(&c.source, Form::Source)?;
    roundtrip(&x, Form::Exec)?;
    assert_eq!(source_text(&src, loc(), &n)?, text, "{text} display");
    let node = parse_exec(&x, &arity_hints(&src))?;
    assert_eq!(node.encode()?, x, "{text} tree");
    Ok(())
}

/// [`both`], and `06` reads back as cal01's parse of the text, which
/// encodes back to `06`.
fn same_expr(text: &str, exec: &str) -> R {
    both(text, None, exec)?;
    let n = names();
    let c = compile(text, loc(), &n)?;
    let src = decode(&c.source, Form::Source)?;
    let node = parse_exec(&c.exec, &arity_hints(&src))?;
    let e = to_expr(&node, &n, &let_names(&src))?;
    assert_eq!(e, source_expr(&src, loc(), &n)?, "{text} Expr");
    assert_eq!(
        encode(&exec_tokens(&e, &n)?, Form::Exec)?,
        c.exec,
        "{text} Expr → 06"
    );
    Ok(())
}

/// Question 1: the constants of CAL-42b §4.3 (V01, V16), the same token in
/// both forms; the three JSON functions (§2.6, V17).
#[test]
fn q1_constants_and_json_functions() -> R {
    let one = [
        ("True", "22"),
        ("False", "23"),
        ("Pi", "97"),
        ("Plain", "AA"),
        ("Bold", "AB"),
        ("Italic", "AC"),
        ("Underline", "AD"),
        ("Condense", "AE"),
        ("Extend", "AF"),
        ("Strikethrough", "B0"),
        ("SmallCaps", "B1"),
        ("Superscript", "B2"),
        ("Subscript", "B3"),
        ("Uppercase", "B4"),
        ("Lowercase", "B5"),
        ("Titlecase", "B6"),
        ("WordUnderline", "B7"),
        ("DoubleUnderline", "B8"),
        ("AllStyles", "B9"),
        ("HighlightYellow", "C8"),
        ("JSONString", "FA01"),
        ("JSONNumber", "FA02"),
        ("JSONObject", "FA03"),
        ("JSONArray", "FA04"),
        ("JSONBoolean", "FA05"),
        ("JSONNull", "FA06"),
        ("JSONRaw", "FA07"),
    ];
    for (name, token) in one {
        both(name, Some(token), token)?;
    }
    // A style or JSON constant reads back as cal01's value of its name
    // (a number: an `Expr` does not keep the constant).
    for (name, token) in [("Bold", "AB"), ("JSONNumber", "FA02")] {
        let n = names();
        let src = lex_source(name, loc(), &n)?;
        let node = parse_exec(&h(token, false), &Default::default())?;
        assert_eq!(to_expr(&node, &n, &[])?, source_expr(&src, loc(), &n)?);
    }
    // `Extend` followed by `(` is the function.
    both("Extend ( n )", None, "88 17 00 04 03D00001 0201 07 0001")?;
    // `False` evaluates as 0.
    let x = parse_exec(&h("23", false), &Default::default())?;
    assert_eq!(
        to_expr(&x, &names(), &[])?,
        Expr::Lit(cal01::Value::boolean(false))
    );
    both(
        "JSONValueExists ( \"{}\" ; \"a\" ; JSONString )",
        None,
        "FD05 \"{}\" \"a\" FA01",
    )?;
    both(
        "JSONAnyValuesExist ( \"{}\" ; \"a\" ; JSONString )",
        None,
        "FD07 \"{}\" \"a\" FA01",
    )?;
    both(
        "JSONUniqueValues ( \"[]\" ; \"\" ; 1 )",
        None,
        "F90D 0003 N1 \"\" \"[]\"",
    )?;
    both(
        "JSONUniqueValues ( \"[]\" ; \"\" )",
        None,
        "F90D 0002 \"\" \"[]\"",
    )?;
    // Refused at entry (§2.6).
    for refused in [
        "JSONAnyValuesExist ( \"{}\" ; \"a\" )",
        "JSONValueExists ( \"{}\" ; \"a\" )",
        "JSONUniqueValues ( \"[]\" )",
    ] {
        assert!(compile(refused, loc(), &names()).is_err(), "{refused}");
    }
    Ok(())
}

/// Question 1 (`While`), CAL-42b §2.1 V13 and CAL-42a §2.7 V08. The loop
/// count is two bytes (v1.3, round 2 question 4).
#[test]
fn q1_while_and_slots() -> R {
    same_expr(
        "While ( [ i = 0 ] ; i < 3 ; [ i = i + 1 ] ; i )",
        "F8 00 0001 N0 41 S0 N3 0001 E3 25 S0 N1 N1 S0 S0",
    )?;
    same_expr(
        "While ( [ i = 0 ; j = 5 ] ; i < 3 ; [ i = i + 1 ; j = j - 1 ] ; i & j )",
        "F8 00 0002 N0 N5 41 S0 N3 0002 E3 25 S0 N1 N1 S0 E3 26 S1 N1 N1 S1 50 S0 S1",
    )?;
    same_expr(
        "While ( [ i = 0 ; $v[2] = 5 ] ; i < 1 ; [ i = i + 1 ] ; $v[2] )",
        "F8 00 0002 N0 E3 N5 N2 1A027E2C 41 S0 N1 0001 E3 25 S0 N1 N1 S0 E4 N2 1A027E2C",
    )?;
    // §2.7.
    same_expr(
        "Let ( [ $a = 1 ; b = $a + 1 ] ; b )",
        "DF 0002 E3 N1 N1 1A027E3B 25 1A027E3B N1 S1",
    )?;
    same_expr(
        "Let ( [ a = 1 ; $b = 2 ; c = 3 ] ; a + c )",
        "DF 0003 N1 E3 N2 N1 1A027E38 N3 25 S0 S2",
    )?;
    same_expr(
        "While ( [ i = 0 ] ; i < 2 ; [ i = i + 1 ] ; Let ( x = i ; x ) )",
        "F8 00 0001 N0 41 S0 N2 0001 E3 25 S0 N1 N1 S0 DF 0001 S0 S2",
    )?;
    same_expr(
        "Let ( z = 1 ; While ( [ i = z ] ; i < 2 ; [ i = i + 1 ] ; Let ( y = i ; y + z ) ) )",
        "DF 0001 N1 F8 00 0001 S0 41 S1 N2 0001 E3 25 S1 N1 N1 S1 DF 0001 S1 25 S3 S0",
    )?;
    same_expr(
        "While ( [ i = 0 ] ; i < 2 ; [ i = i + 1 ] ; i ) & Let ( y = 7 ; y )",
        "50 F8 00 0001 N0 41 S0 N2 0001 E3 25 S0 N1 N1 S0 S0 DF 0001 N7 S0",
    )?;
    // `05`: `F8 00`, then the arguments as written.
    let c = compile(
        "While ( [ i = 0 ] ; i < 3 ; [ i = i + 1 ] ; i )",
        loc(),
        &names(),
    )?;
    assert_eq!(&c.source[..3], &[0xF8, 0x00, 0x0C]);
    Ok(())
}

/// Question 2: the count of shape E, in both forms (V12).
#[test]
fn q2_shape_e_count() -> R {
    both(
        "FieldNames ( \"a\" ; \"b\" )",
        Some("1D 0000 15 464D4452 00 04 _ 04 _ \"a\" _ 03 _ \"b\" _ 05"),
        "1D 0002 15 464D4452 00 04 \"b\" \"a\"",
    )?;
    both(
        "Location ( 1 )",
        Some("1D 0000 15 464D4D42 00 01 _ 04 _ N1 _ 05"),
        "1D 0001 15 464D4D42 00 01 N1",
    )?;
    both("LocationValues ( 1 )", None, "1D 0001 15 464D4D42 00 02 N1")?;
    both(
        "DatabaseNames",
        Some("1D 0000 15 464D4452 00 01"),
        "1D 0000 15 464D4452 00 01",
    )?;
    // `1D 15 …` is no form.
    assert!(decode(&h("1D 15 464D4452 00 01", false), Form::Source).is_err());
    Ok(())
}

/// Question 3, corrected by v1.3 (round 2, question 1): ⌈(s + 2) / 9⌉
/// fraction groups, so 17 and 18 decimals take 3 (CAL-42b v1.3 §2.5, V15).
#[test]
fn q3_decimals() -> R {
    let num = |s: &str| format!("10 02 0001 {s}");
    both(
        "1,1234567890123456",
        None,
        &num("0010 00000001 075BCD15 00BC6100"),
    )?;
    both(
        ",12345678901234567",
        None,
        &num("0011 00000000 075BCD15 00BC6146 00000000"),
    )?;
    both(
        ",123456789012345678",
        None,
        &num("0012 00000000 075BCD15 00BC614E 00000000"),
    )?;
    // 25 decimals: 3 groups; 26 to 28: 4.
    both(
        ",1234567890123456789012345",
        None,
        &num("0019 00000000 075BCD15 00BC614E 35B7BF44"),
    )?;
    both(
        ",1234567890123456789012345678",
        None,
        &num("001C 00000000 075BCD15 00BC614E 35B7BF87 2FAF0800"),
    )?;
    Ok(())
}

/// Question 4: the line break that ends a `//` comment is part of it (V06).
#[test]
fn q4_line_comment() -> R {
    both(
        "1 // c\r+ 2",
        Some("N1 _ 0E 1303 7A3957 00 25 _ N2"),
        "25 N1 N2",
    )?;
    // A line feed is stored as CR.
    let c = compile("1 // c\n+ 2", loc(), &names())?;
    assert_eq!(c.source, h("N1 _ 0E 1303 7A3957 00 25 _ N2", true));
    Ok(())
}

/// Question 5: `06` of `¶ & ¶` (V10), `Let` groups (V11), `Evaluate` (V14),
/// slots after `E3` (V05), a comment-only formula (V07), backslashes (V04).
#[test]
fn q5_exec_forms() -> R {
    both("¶ & ¶", Some("24 _ 50 _ 24"), "50 24 24")?;
    both(
        "Let ( [ a = 1 ] ; a )",
        Some("DF _ 04 _ 06 _ 0B013B0000 _ 44 _ N1 _ 07 _ 03 _ 0B013B0000 _ 05"),
        "DF 0001 N1 S0",
    )?;
    both("Evaluate ( \"1\" ; t )", None, "DC 0002 0000 \"1\" t")?;
    both(
        "Evaluate ( \"1\" ; [ t ; n ] )",
        None,
        "DC 0003 0000 \"1\" t n",
    )?;
    same_expr("Evaluate ( \"1\" ; [ t ; n ] )", "DC 0003 0000 \"1\" t n")?;
    same_expr("Let ( $x = 1 ; $x )", "DF 0001 E3 N1 N1 1A027E22 1A027E22")?;
    same_expr(
        "Let ( $x[3] = 9 ; $x[3] )",
        "DF 0001 E3 N9 N3 1A027E22 E4 N3 1A027E22",
    )?;
    // Comment only: `06` is `00`.
    both("// only", Some("0E 1305 7A35343623 00"), "00")?;
    both("/* only */", Some("0D 1306 7A353436237A 00"), "00")?;
    // Backslashes: the stored text is the text after the escapes.
    for (typed, stored) in [
        ("\"a\\b\"", "13 03 3B 06 38 00"),
        ("\"a\\\"b\"", "13 03 3B 78 38 00"),
        ("\"a\\\\b\"", "13 03 3B 06 38 00"),
        ("\"a\\¶b\"", "13 03 3B EC 38 00"),
        ("\"a¶b\"", "13 03 3B 57 38 00"),
    ] {
        let c = compile(typed, loc(), &names())?;
        assert_eq!(
            (&c.source, &c.exec),
            (&h(stored, true), &h(stored, false)),
            "{typed}"
        );
    }
    Ok(())
}

/// Question 6: formulas accepted at entry (CAL-42b §2.6, V17), and `Case`
/// with `[ ]` refused.
#[test]
fn q6_accepted_at_entry() -> R {
    both("True", Some("22"), "22")?;
    both(
        "Furigana ( \"漢字\" )",
        None,
        &format!("F9 04 0001 {}", text("漢字")),
    )?;
    both(
        "Lookup ( U::t )",
        None,
        "E0 0001 17 04 04 03 D00004 02 01 06 0001",
    )?;
    both(
        "Lookup ( C::t )",
        None,
        "E0 0001 17 04 04 03 D00002 02 01 06 0001",
    )?;
    both("GetFieldName ( t )", None, "FB 01 t")?;
    both(
        "CryptAuthCode ( \"a\" ; \"SHA256\" ; \"k\" )",
        None,
        "FD 01 \"a\" \"SHA256\" \"k\"",
    )?;
    both("$x[2]", Some("1A027E22 06 N2 07"), "E4 N2 1A027E22")?;
    same_expr("$x[2]", "E4 N2 1A027E22")?;
    // Unary plus is `GetAsNumber` (V09).
    both("+1", Some("25 N1"), "68 N1")?;
    both("2 * +1", Some("N2 _ 27 _ 25 N1"), "27 N2 68 N1")?;
    both("-1", Some("26 N1"), "2C N1")?;
    // A `[ ]` group is refused in `Case`.
    for refused in ["Case ( [ 1 ; 2 ] )", "Case ( 1 ; [ 2 ] )"] {
        assert!(compile(refused, loc(), &names()).is_err(), "{refused}");
    }
    Ok(())
}

// ------------------------------------------------------------- round 2
// CAL-42a and CAL-42b v1.3: the answers to the round-2 questions of
// 2026-12-05 (question 1, the decimals, is `q3_decimals` above; question
// 4, the `While` counts, `q1_while_and_slots`).

/// [`both`], and `06` reads back as cal01's parse of the text.
fn reads_back(text: &str, exec: &str) -> R {
    both(text, None, exec)?;
    let n = names();
    let src = lex_source(text, loc(), &n)?;
    let node = parse_exec(&h(exec, false), &arity_hints(&src))?;
    let e = to_expr(&node, &n, &let_names(&src))?;
    assert_eq!(e, source_expr(&src, loc(), &n)?, "{text} Expr");
    Ok(())
}

/// Round 2, question 2: a name bound again in one list is `E3` to its
/// first slot and uses up a number; a nested `Let` shadows (CAL-42a v1.3
/// §2.7, V18).
#[test]
fn r2_q2_name_bound_twice() -> R {
    same_expr(
        "Let ( [ x = 1 ; x = x + 1 ] ; x )",
        "DF 0002 N1 E3 25 S0 N1 N1 S0 S0",
    )?;
    same_expr(
        "Let ( [ x = 1 ; y = x ; x = y + 1 ] ; x )",
        "DF 0003 N1 S0 E3 25 S1 N1 N1 S0 S0",
    )?;
    same_expr(
        "Let ( [ x = 1 ; x = 2 ; z = 3 ] ; z )",
        "DF 0003 N1 E3 N2 N1 S0 N3 S2",
    )?;
    same_expr(
        "Let ( x = 1 ; Let ( x = 2 ; x ) )",
        "DF 0001 N1 DF 0001 N2 S1",
    )?;
    same_expr(
        "Let ( x = 1 ; Let ( [ y = 2 ; x = 3 ] ; x + y ) )",
        "DF 0001 N1 DF 0002 N2 N3 25 S2 S1",
    )
}

/// Round 2, question 3: a new name in a `While` loop list is a plain
/// value (CAL-42a v1.3 §2.7, CAL-42b v1.3 §2.1, V18).
#[test]
fn r2_q3_new_name_in_loop_list() -> R {
    same_expr(
        "While ( [ i = 0 ; j = 0 ] ; i < 3 ; [ i = i + 1 ; k = i ] ; k )",
        "F8 00 0002 N0 N0 41 S0 N3 0002 E3 25 S0 N1 N1 S0 S0 S3",
    )?;
    same_expr(
        "While ( [ i = 0 ] ; i < 3 ; [ k = i ; i = i + 1 ] ; Let ( z = 1 ; z + k ) )",
        "F8 00 0001 N0 41 S0 N3 0002 S0 E3 25 S0 N1 N1 S0 DF 0001 N1 25 S3 S1",
    )
}

/// Round 2, question 5: `[ ]` groups, `19` count items last first, in
/// `Substitute` and `JSONSetElement` only (CAL-42b v1.3 §2.7, V19).
#[test]
fn r2_q5_groups() -> R {
    reads_back(
        "Substitute ( \"abc\" ; [ \"a\" ; \"b\" ] )",
        "63 0002 19 0002 \"b\" \"a\" \"abc\"",
    )?;
    reads_back(
        "Substitute ( \"abc\" ; [ \"a\" ; \"b\" ] ; [ \"b\" ; \"c\" ] )",
        "63 0003 19 0002 \"c\" \"b\" 19 0002 \"b\" \"a\" \"abc\"",
    )?;
    reads_back(
        "JSONSetElement ( \"{}\" ; [ \"a\" ; 1 ; JSONNumber ] ; [ \"b\" ; 2 ; JSONNumber ] )",
        "F9 07 0003 19 0003 FA02 N2 \"b\" 19 0003 FA02 N1 \"a\" \"{}\"",
    )?;
    reads_back(
        "JSONSetElement ( \"{}\" ; [ \"a\" ; 1 ; JSONNumber ] )",
        "F9 07 0002 19 0003 FA02 N1 \"a\" \"{}\"",
    )?;
    for refused in [
        "List ( [ 1 ; 2 ] )",
        "Sum ( [ 1 ; 2 ] )",
        "Max ( [ 1 ; 2 ] )",
        "Choose ( 1 ; [ 2 ; 3 ] )",
        "GetValue ( [ \"a\" ; 1 ] )",
        "ExecuteSQL ( \"a\" ; \"\" ; \"\" ; [ 1 ; 2 ] )",
    ] {
        assert!(compile(refused, loc(), &names()).is_err(), "{refused}");
    }
    Ok(())
}

/// Round 2, question 6: the constants and functions of CAL-42b v1.3 §4.3
/// (V22), the same token in both forms for a constant.
#[test]
fn r2_q6_more_codes() -> R {
    for (name, token) in [
        ("PosixPath", "FA08"),
        ("URLPath", "FA09"),
        ("WinPath", "FA0A"),
        ("ValueNumber", "FA0C"),
        ("ValueNumberRanges", "FA0D"),
        ("JSONStringRanges", "FA0E"),
        ("ROWID", "FA0F"),
        ("ROWMODID", "FA10"),
        ("Lower", "BC"),
        ("Higher", "BD"),
        ("Roman", "BE"),
        ("Greek", "BF"),
        ("Cyrillic", "C0"),
        ("CentralEurope", "C1"),
        ("ShiftJIS", "C2"),
        ("TraditionalChinese", "C3"),
        ("SimplifiedChinese", "C4"),
        ("OEM", "C5"),
        ("Symbol", "C6"),
        ("Other", "C7"),
    ] {
        both(name, Some(token), token)?;
    }
    // Their values (CAL-21 §2.1, v1.1.2 §2.3).
    for (token, value) in [
        ("FA0A", 2),
        ("FA08", 1),
        ("FA09", 3),
        ("FA0F", 1),
        ("FA10", 33),
    ] {
        let node = parse_exec(&h(token, false), &Default::default())?;
        let want = Expr::Lit(cal01::Value::number(cal02::Number::from_i64(value)));
        assert_eq!(to_expr(&node, &names(), &[])?, want, "{token}");
    }
    reads_back(
        "LookupNext ( C::t ; Lower )",
        "E1 0002 BC 17 04 04 03 D00002 02 01 06 0001",
    )?;
    reads_back(
        "LookupNext ( C::t ; Higher )",
        "E1 0002 BD 17 04 04 03 D00002 02 01 06 0001",
    )?;
    reads_back(
        "TextFont ( \"a\" ; \"Arial\" ; Roman )",
        "A2 0003 BE \"Arial\" \"a\"",
    )?;
    both(
        "JSONRemoveValues ( \"[1,2]\" ; \"\" ; \"[2]\" )",
        None,
        "F90E 0003 \"[2]\" \"\" \"[1,2]\"",
    )?;
    both(
        "JSONRemoveValues ( \"\" ; \"\" ; \"\" ; 1 )",
        None,
        "F90E 0004 N1 \"\" \"\" \"\"",
    )?;
    both(
        "JSONValueCount ( \"[1]\" ; \"\" ; 1 )",
        None,
        "FD06 \"[1]\" \"\" N1",
    )?;
    for refused in [
        "JSONValueCount ( \"[1]\" ; \"\" )",
        "JSONValueCount ( \"[1]\" ; \"\" ; 1 ; 2 )",
        "JSONRemoveValues ( \"[1]\" ; \"\" )",
    ] {
        assert!(compile(refused, loc(), &names()).is_err(), "{refused}");
    }
    Ok(())
}

/// Round 2, question 7: `WindowNames` alone (CAL-42b v1.3 §2.7, V20).
#[test]
fn r2_q7_window_names_alone() -> R {
    let x = "1D 0000 15 464D4452 00 13";
    both("WindowNames", Some(x), x)
}

/// Round 2, question 8: `GetFieldName ( 1 )` is accepted (CAL-42b v1.3
/// §2.7, CAL-21 v1.1.2 §2.2, V21).
#[test]
fn r2_q8_get_field_name_of_a_number() -> R {
    reads_back("GetFieldName ( 1 )", "FB 01 N1")
}
