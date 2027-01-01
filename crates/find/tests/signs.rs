//! Signs in criteria, and values that only look empty, as FileMaker Pro
//! 26.0.1 on a Mac finds them.

#![allow(clippy::unwrap_used)]

use fmfind::{FieldType, Language, MemTable, Request, Scope, find};

/// The values of a field of type `ty` that `criterion` finds, or the error's
/// number.
fn found<'a>(ty: FieldType, values: &[&'a str], criterion: &str) -> Result<Vec<&'a str>, u16> {
    found_in(Language::English, ty, values, criterion)
}

fn found_in<'a>(
    lang: Language,
    ty: FieldType,
    values: &[&'a str],
    criterion: &str,
) -> Result<Vec<&'a str>, u16> {
    let mut t = MemTable::new(fmlocale::en_us());
    t.add_field("f", ty, lang);
    for (id, v) in (0..).zip(values) {
        t.add_record(id, &[("f", v)]);
    }
    let request = Request {
        omit: false,
        criteria: vec![("f".into(), criterion.into())],
    };
    let today = cal15::cal::serial(2027, 1, 1);
    find(&t, &[request], Scope::New, today)
        .map(|ids| ids.into_iter().map(|id| values[id as usize]).collect())
        .map_err(|e| e.code())
}

const WORDS: [&str; 34] = [
    "mouse",
    "mouse?",
    "?mouse",
    "mouse ?",
    "? mouse",
    "mouse?trap",
    "mouse-trap",
    "mouse - trap",
    "- mouse",
    "mouse trap",
    "?",
    "??",
    "? ?",
    "-",
    "- -",
    "?-",
    "-?",
    "- ?",
    "ann@site.com",
    "Ann <ann@site.com>",
    "@",
    "50%",
    "a/b",
    "(mouse)",
    "mouse, grey",
    "mouse. Grey",
    "it's",
    "\r",
    " ",
    "*",
    "#5",
    "-5",
    "x!",
    "",
];

#[test]
fn signs_in_quotes() {
    let text = |c: &str| found(FieldType::Text, &WORDS, c);
    let asked = [
        "mouse?",
        "?mouse",
        "mouse ?",
        "? mouse",
        "mouse?trap",
        "?",
        "??",
        "? ?",
        "?-",
        "-?",
        "- ?",
    ];
    for c in [r#""?""#, r#"="?""#, r#"*"?""#, r#""?"*"#, r"\?"] {
        assert_eq!(text(c).unwrap(), asked, "{c}");
    }
    assert_eq!(
        text(r#""@""#).unwrap(),
        ["ann@site.com", "Ann <ann@site.com>", "@"]
    );
    let dashes = [
        "mouse-trap",
        "mouse - trap",
        "- mouse",
        "-",
        "- -",
        "?-",
        "-?",
        "- ?",
        "-5",
    ];
    assert_eq!(text(r#""-""#).unwrap(), dashes);
    // Operators too, and signs in a row.
    for (c, v) in [
        ("%", "50%"),
        ("/", "a/b"),
        ("(", "(mouse)"),
        (",", "mouse, grey"),
        (".", "mouse. Grey"),
        ("*", "*"),
        ("#", "#5"),
        ("!", "x!"),
        ("??", "??"),
        ("- -", "- -"),
        ("? ?", "? ?"),
        ("-?", "-?"),
        (" - ", "mouse - trap"),
    ] {
        let c = format!("\"{c}\"");
        assert_eq!(text(&c).unwrap(), [v], "{c}");
    }
    // Between words only, as without the quotes: in English, the apostrophe
    // of `it's` is in a word, and in French it isn't.
    let it = |lang| found_in(lang, FieldType::Text, &WORDS, r#""'""#);
    assert_eq!(it(Language::English), Err(401));
    assert_eq!(it(Language::French).unwrap(), ["it's"]);
    assert_eq!(text(r#"" ?""#).unwrap(), ["mouse ?", "? ?", "- ?"]);
    assert_eq!(text(r#""? ""#).unwrap(), ["? mouse", "? ?"]);
    let spaces = [
        "mouse ?",
        "? mouse",
        "mouse - trap",
        "- mouse",
        "mouse trap",
        "? ?",
        "- -",
        "- ?",
        "Ann <ann@site.com>",
        "mouse, grey",
        "mouse. Grey",
        " ",
    ];
    assert_eq!(text(r#"" ""#).unwrap(), spaces);
    // Beside a word or another sign: both.
    for c in [r#"mouse "?""#, r#""?" mouse"#] {
        assert_eq!(text(c).unwrap(), &asked[..5], "{c}");
    }
    assert_eq!(text(r#""?" "-""#).unwrap(), ["?-", "-?", "- ?"]);
    assert_eq!(text(r#"=="?""#).unwrap(), ["?"]);
}

#[test]
fn a_question_mark_beside_a_word() {
    for c in ["mouse ?", "? mouse", "?mouse", "??", "? ?", "?-", "- ?"] {
        assert_eq!(found(FieldType::Text, &WORDS, c), Err(400), "{c}");
    }
    for c in ["5 ?", "? 5"] {
        assert_eq!(found(FieldType::Number, &["5"], c), Err(400), "{c}");
    }
    let mouse = found(FieldType::Text, &WORDS, "mouse?").unwrap();
    assert_eq!(mouse, ["mouse?", "mouse?trap"]);
    assert_eq!(found(FieldType::Text, &WORDS, "-?").unwrap(), ["-?"]);
}

#[test]
fn values_that_only_look_empty() {
    assert_eq!(found(FieldType::Text, &WORDS, "=").unwrap(), ["\r", ""]);
    assert_eq!(found(FieldType::Text, &WORDS, "==").unwrap(), [""]);
    let filled = found(FieldType::Text, &WORDS, "*").unwrap();
    assert_eq!(filled.len(), WORDS.len() - 2);
    assert!(filled.contains(&" "));
    let numbers = ["5", "", " ", "\r", "\t", "-", "abc"];
    for ty in [FieldType::Number, FieldType::Date] {
        assert_eq!(found(ty, &numbers, "=").unwrap(), ["", " ", "\r", "\t"]);
    }
    let found = |c| found(FieldType::Number, &numbers, c).unwrap();
    assert_eq!(found("*"), ["5", "-", "abc"]);
    assert_eq!(found("?"), ["-", "abc"]);
}

#[test]
fn signs_in_a_number_field() {
    let numbers = [
        "5", "-5", "-", "--", "?", "- ", " -", "5-", "(5)", "-.", ".", "-abc", "\r5", "5\r", "5 ?",
        "+5", "%5", "0.5", "5.",
    ];
    let found = |c| found(FieldType::Number, &numbers, c);
    for (c, v) in [
        ("-", "-"),
        ("--", "--"),
        (".", "."),
        (r"\?", "?"),
        (r#""-""#, "-"),
        (r#""?""#, "?"),
    ] {
        assert_eq!(found(c).unwrap(), [v], "{c}");
    }
    assert_eq!(found("-5").unwrap(), ["-5", "(5)"]);
    for c in ["%", "+"] {
        assert_eq!(found(c), Err(401), "{c}");
    }
}
