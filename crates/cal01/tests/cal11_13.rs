//! CAL-11 v1.0 (text formatting) and CAL-13 v1.1 (trigonometric and
//! financial functions, CAL-13 and CAL-14): every example and §3 vector,
//! in fr-FR. Run with `--nocapture` for the per-section summary.
#![allow(clippy::panic)]

use cal01::{Context, Value, evaluate};
use std::collections::BTreeMap;

/// The analyst's file `tf`: occurrence `fnd`, field `r` with 3 repetitions.
struct Tf {
    r: Vec<&'static str>,
    vars: BTreeMap<(String, i64), Value>,
}

impl Context for Tf {
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        self.field_rep(table, name, 1)
    }
    fn field_rep(&self, table: Option<&str>, name: &str, rep: i64) -> Result<Value, u32> {
        if !table.is_none_or(|t| t.eq_ignore_ascii_case("fnd")) {
            return Err(106);
        }
        if !name.eq_ignore_ascii_case("r") {
            return Err(102);
        }
        let i = usize::try_from(rep - 1).unwrap_or(usize::MAX);
        Ok(Value::Text(self.r.get(i).copied().unwrap_or("").into()))
    }
    fn repetitions(&self, _table: Option<&str>, _name: &str) -> usize {
        3
    }
    fn variable(&self, name: &str, rep: i64) -> Value {
        self.vars
            .get(&(name.to_lowercase(), rep))
            .cloned()
            .unwrap_or_else(Value::empty)
    }
    fn set_variable(&mut self, name: &str, rep: i64, value: Value) {
        self.vars.insert((name.to_lowercase(), rep), value);
    }
    fn current_year(&self) -> i32 {
        2026
    }
}

/// `(text, EvaluationError)`; a refused formula gives `("", code)`.
fn run(src: &str, r: &[&'static str]) -> (String, u32) {
    let loc = fmlocale::fr_fr();
    let mut ctx = Tf {
        r: r.to_vec(),
        vars: BTreeMap::new(),
    };
    let out = evaluate(src, loc, &mut ctx);
    (out.text(loc), out.error)
}

/// `(section, id, expression, expected text)`; returns shown as `|`.
type Vector = (&'static str, &'static str, &'static str, &'static str);

const H06_SVG: &str = "<stylelist>|\
<style#0>\"color: #0000FF;\", begin: 1, end: 2</style> |\
<style#1>\"font-weight: bold;\", begin: 3, end: 4</style> |\
<style#2>\"\", begin: 5, end: 5</style> |\
</stylelist>|<data>|\
<span style=\"0\">ab</span>|\
<span style=\"1\">cd</span>|\
<span style=\"2\">e</span>|\
</data>";

const CAL11: &[Vector] = &[
    // §2.1
    ("11 §2.1", "S1", "TextColor ( \"ab\" ; 255 ) = \"ab\"", "1"),
    (
        "11 §2.1",
        "S2",
        "Length ( TextStyleAdd ( \"ab\" ; Bold ) )",
        "2",
    ),
    (
        "11 §2.1",
        "S3",
        "GetAsCSS ( TextStyleAdd ( TextColor ( \"ab\" ; 255 ) ; Bold ) )",
        "<span style=\"color: #0000FF;font-weight: bold;\" >ab</span>",
    ),
    ("11 §2.1", "S4", "TextColor ( \"a\" ; 255 ) & \"b\"", "ab"),
    // §2.2
    ("11 §2.2", "R1", "RGB ( 255 ; 0 ; 0 )", "16711680"),
    ("11 §2.2", "R2", "RGB ( 0 ; 0 ; 255 )", "255"),
    ("11 §2.2", "R3", "RGB ( 1 ; 2 ; 3 )", "66051"),
    ("11 §2.2", "R4", "RGB ( 256 ; 0 ; 0 )", "16777216"),
    ("11 §2.2", "R5", "RGB ( -1 ; 0 ; 0 )", "-65536"),
    ("11 §2.2", "R6", "RGB ( 1,7 ; 0 ; 0 )", "111411,2"),
    ("11 §2.2", "R7", "RGB ( \"a\" ; 0 ; 0 )", "0"),
    (
        "11 §2.2",
        "R8",
        "GetAsCSS ( TextColor ( \"ab\" ; RGB ( 18 ; 52 ; 86 ) ) )",
        "<span style=\"color: #123456;\" >ab</span>",
    ),
    // §2.3: GetAsCSS ( TextStyleAdd ( "ab" ; constant ) ), checked below.
    // §2.4
    (
        "11 §2.4",
        "C1",
        "GetAsCSS ( TextColor ( \"ab\" ; RGB ( 255 ; 0 ; 0 ) ) )",
        "<span style=\"color: #FF0000;\" >ab</span>",
    ),
    (
        "11 §2.4",
        "C2",
        "GetAsCSS ( TextFont ( \"ab\" ; \"Arial\" ) )",
        "<span style=\"font-family: 'Arial';\" >ab</span>",
    ),
    (
        "11 §2.4",
        "C3",
        "GetAsCSS ( TextSize ( \"ab\" ; 14 ) )",
        "<span style=\"font-size: 14px;\" >ab</span>",
    ),
    (
        "11 §2.4",
        "C4",
        "GetAsCSS ( TextColor ( \"a\" ; RGB ( 255 ; 0 ; 0 ) ) & \"b\" )",
        "<span style=\"color: #FF0000;\" >a</span><span style=\"\" >b</span>",
    ),
    (
        "11 §2.4",
        "C5",
        "GetAsCSS ( \"<&>¶x\" )",
        "<span style=\"\" >&lt;&amp;&gt;<br/>x</span>",
    ),
    (
        "11 §2.4",
        "C6",
        "GetAsCSS ( TextColor ( TextSize ( TextFont ( \"ab\" ; \"Times New Roman\" ) ; 9 ) ; RGB ( 18 ; 52 ; 86 ) ) )",
        "<span style=\"font-family: 'Times New Roman';font-size: 9px;color: #123456;\" >ab</span>",
    ),
    (
        "11 §2.4",
        "C7",
        "GetAsCSS ( \"ab\" )",
        "<span style=\"\" >ab</span>",
    ),
    // §2.5
    (
        "11 §2.5",
        "V1",
        "GetAsSVG ( \"<&>¶x\" )",
        "<stylelist>|<style#0>\"\", begin: 1, end: 5</style> |</stylelist>|<data>|\
<span style=\"0\">&lt;&amp;&gt;<br/>x</span>|</data>",
    ),
    // §2.6
    (
        "11 §2.6",
        "A1",
        "GetAsCSS ( TextSize ( \"ab\" ; 0 ) )",
        "<span style=\"\" >ab</span>",
    ),
    (
        "11 §2.6",
        "A2",
        "GetAsCSS ( TextSize ( \"ab\" ; 600 ) )",
        "<span style=\"font-size: 600px;\" >ab</span>",
    ),
    (
        "11 §2.6",
        "A3",
        "GetAsCSS ( TextFont ( \"ab\" ; \"Arial\" ; Cyrillic ) )",
        "<span style=\"font-family: 'Arial';\" >ab</span>",
    ),
    (
        "11 §2.6",
        "A4",
        "GetAsCSS ( TextColorRemove ( TextColor ( TextSize ( \"ab\" ; 14 ) ; 255 ) ) )",
        "<span style=\"font-size: 14px;\" >ab</span>",
    ),
    (
        "11 §2.6",
        "A5",
        "GetAsCSS ( TextColorRemove ( TextColor ( TextSize ( \"ab\" ; 14 ) ; 255 ) ; 255 ) )",
        "<span style=\"font-size: 14px;\" >ab</span>",
    ),
    (
        "11 §2.6",
        "A6",
        "GetAsCSS ( TextColorRemove ( TextColor ( TextSize ( \"ab\" ; 14 ) ; 255 ) ; 1 ) )",
        "<span style=\"font-size: 14px;color: #0000FF;\" >ab</span>",
    ),
    (
        "11 §2.6",
        "A7",
        "GetAsCSS ( TextFontRemove ( TextFont ( \"ab\" ; \"Arial\" ) ) )",
        "<span style=\"\" >ab</span>",
    ),
    (
        "11 §2.6",
        "A8",
        "GetAsCSS ( TextSizeRemove ( TextSize ( TextColor ( \"ab\" ; 255 ) ; 14 ) ) )",
        "<span style=\"color: #0000FF;\" >ab</span>",
    ),
    (
        "11 §2.6",
        "A9",
        "GetAsCSS ( TextStyleRemove ( TextStyleAdd ( \"ab\" ; Bold + Italic ) ; Bold ) )",
        "<span style=\"font-style:italic;\" >ab</span>",
    ),
    (
        "11 §2.6",
        "A10",
        "GetAsCSS ( TextStyleRemove ( TextStyleAdd ( \"ab\" ; Bold + Italic ) ; AllStyles ) )",
        "<span style=\"\" >ab</span>",
    ),
    (
        "11 §2.6",
        "A11",
        "GetAsCSS ( TextFormatRemove ( TextStyleAdd ( TextColor ( \"ab\" ; 255 ) ; Bold ) ) )",
        "<span style=\"\" >ab</span>",
    ),
    // §3
    ("11 §3", "H01", "RGB ( -1 ; 0 ; 0 )", "-65536"),
    (
        "11 §3",
        "H02",
        "GetAsCSS ( TextStyleAdd ( \"ab\" ; Bold + Italic ) )",
        "<span style=\"font-weight: bold;font-style:italic;\" >ab</span>",
    ),
    (
        "11 §3",
        "H03",
        "GetAsCSS ( TextStyleAdd ( TextColor ( \"ab\" ; 255 ) ; Bold ) )",
        "<span style=\"color: #0000FF;font-weight: bold;\" >ab</span>",
    ),
    (
        "11 §3",
        "H04",
        "GetAsCSS ( TextStyleAdd ( \"ab\" ; Superscript ) )",
        "<span style=\"font-size: 6px;vertical-align: text-top;\" >ab</span>",
    ),
    (
        "11 §3",
        "H05",
        "HighlightYellow & \", \" & AllStyles",
        "4096, 32767",
    ),
    (
        "11 §3",
        "H06",
        "GetAsSVG ( TextColor ( \"ab\" ; 255 ) & TextStyleAdd ( \"cd\" ; Bold ) & \"e\" )",
        H06_SVG,
    ),
    (
        "11 §3",
        "H07",
        "GetAsCSS ( TextColorRemove ( TextColor ( \"ab\" ; 255 ) ; 1 ) )",
        "<span style=\"color: #0000FF;\" >ab</span>",
    ),
    (
        "11 §3",
        "H08",
        "( TextColor ( \"ab\" ; 255 ) = \"ab\" ) & \"/\" & Length ( TextStyleAdd ( \"ab\" ; Bold ) )",
        "1/2",
    ),
    (
        "11 §3",
        "H09",
        "GetAsCSS ( TextColor ( \"ab\" ; -5 ) )",
        "<span style=\"color: #000000;\" >ab</span>",
    ),
];

/// §2.3: each constant, its value and the CSS of `TextStyleAdd("ab"; c)`.
const STYLES: &[(&str, &str, &str)] = &[
    (
        "Plain",
        "0",
        "font-size: 12px;background-color: normal;font-weight: normal;font-style:normal;text-decoration:none;font-variant:normal;letter-spacing: normal;text-transform: none;",
    ),
    ("Strikethrough", "1", "text-decoration:line-through ;"),
    ("SmallCaps", "2", "font-variant:small-caps;"),
    (
        "Superscript",
        "4",
        "font-size: 6px;vertical-align: text-top;",
    ),
    (
        "Subscript",
        "8",
        "font-size: 6px;vertical-align: text-bottom;",
    ),
    ("Uppercase", "16", "text-transform: uppercase;"),
    ("Lowercase", "32", "text-transform: lowercase;"),
    ("Titlecase", "48", "text-transform: capitalize;"),
    ("WordUnderline", "64", "text-decoration:underline ;"),
    ("DoubleUnderline", "128", "text-decoration:underline ;"),
    ("Bold", "256", "font-weight: bold;"),
    ("Italic", "512", "font-style:italic;"),
    ("Underline", "1024", "text-decoration:underline ;"),
    ("HighlightYellow", "4096", "background-color: #FFFF00;"),
    ("Condense", "8192", "letter-spacing: -2px;"),
    ("Extend", "16384", "letter-spacing: 2px;"),
    (
        "Bold + Italic",
        "768",
        "font-weight: bold;font-style:italic;",
    ),
];

const CAL13: &[Vector] = &[
    // §2.1
    (
        "13 §2.1",
        "P1",
        "SetPrecision ( Pi ; 40 )",
        "3,1415926535897932384626433832795028841972",
    ),
    ("13 §2.1", "P2", "Radians ( 180 )", "3,1415926535897932"),
    ("13 §2.1", "P3", "Sin ( Pi / 6 )", ",4999999999999999"),
    ("13 §2.1", "P4", "Cos ( Pi / 3 )", ",4999999999999999"),
    ("13 §2.1", "P5", "Tan ( Pi / 4 )", ",9999999999999999"),
    ("13 §2.1", "P6", "Sin ( Pi )", "1,0E-16"),
    ("13 §2.1", "P7", "Cos ( Pi / 2 )", "1,0E-16"),
    ("13 §2.1", "P8", "Tan ( Pi / 2 )", "16331239353195370"),
    (
        "13 §2.1",
        "P9",
        "SetPrecision ( Sin ( 1 ) ; 30 )",
        ",84147098480789650488",
    ),
    ("13 §2.1", "P10", "Sin ( 1 )", ",8414709848078965"),
    (
        "13 §2.1",
        "P11",
        "FV ( 100 ; 0,05 ; 10 )",
        "1257,7892535548828125",
    ),
    (
        "13 §2.1",
        "P12",
        "PV ( 100 ; 0,05 ; 10 )",
        "772,1734929184812513",
    ),
    (
        "13 §2.1",
        "P13",
        "PMT ( 1000 ; 0,05 ; 10 )",
        "129,5045749654566955",
    ),
    // §2.2
    ("13 §2.2", "T1", "Pi", "3,1415926535897932"),
    ("13 §2.2", "T2", "Asin ( 1 )", "1,5707963267948966"),
    (
        "13 §2.2",
        "T3",
        "Acos ( 0,5 )",
        // On a Mac `Acos` ends in another digit, in FileMaker too.
        if cfg!(target_os = "macos") {
            "1,0471975511965976"
        } else {
            "1,0471975511965979"
        },
    ),
    ("13 §2.2", "T4", "Atan ( 1 )", ",7853981633974483"),
    ("13 §2.2", "T5", "Atan ( 1E300 )", "1,5707963267948966"),
    ("13 §2.2", "T6", "Degrees ( Pi )", "180"),
    ("13 §2.2", "T7", "Degrees ( 1 )", "57,2957795130823209"),
    ("13 §2.2", "T8", "Radians ( 180 )", "3,1415926535897932"),
    ("13 §2.2", "T9", "Sin ( 1E20 )", ",993720817727796"),
    ("13 §2.2", "T10", "Cos ( -0 )", "1"),
    ("13 §2.2", "D1", "Asin ( 2 )", "?"),
    ("13 §2.2", "D2", "Acos ( -1,5 )", "?"),
    ("13 §2.2", "D3", "Sin ( \"a\" )", "0"),
    ("13 §2.2", "D4", "Sin ( \"\" )", ""),
    ("13 §2.2", "D5", "Atan ( -1E400 )", "0"),
    ("13 §2.2", "D6", "Get ( LastError )", "0"),
    // §2.3
    ("13 §2.3", "F1", "FV ( 100 ; 0 ; 10 )", "1000"),
    ("13 §2.3", "F2", "FV ( 100 ; -1 ; 10 )", "100"),
    (
        "13 §2.3",
        "F3",
        "FV ( 100 ; 0,05 ; -2 )",
        "-185,9410430839002268",
    ),
    (
        "13 §2.3",
        "F4",
        "FV ( 100 ; 0,05 ; 2,5 )",
        "259,4526438940914435",
    ),
    ("13 §2.3", "F5", "PV ( 100 ; 0 ; 10 )", "1000"),
    ("13 §2.3", "F6", "PV ( 100 ; 0,05 ; 0 )", "0"),
    ("13 §2.3", "F7", "PMT ( 1000 ; 0 ; 10 )", "100"),
    ("13 §2.3", "F8", "PMT ( 1000 ; 0,05 ; 0 )", "?"),
    ("13 §2.3", "F9", "PMT ( \"a\" ; 0,05 ; 10 )", "0"),
    // §3 (Q09/Q10 and the other NPV examples are in `npv`)
    ("13 §3", "Q01", "Sin ( Pi / 6 )", ",4999999999999999"),
    ("13 §3", "Q02", "Sin ( Pi )", "1,0E-16"),
    ("13 §3", "Q03", "Tan ( Pi / 2 )", "16331239353195370"),
    ("13 §3", "Q04", "Asin ( 2 )", "?"),
    ("13 §3", "Q05", "Sin ( \"\" )", ""),
    (
        "13 §3",
        "Q06",
        "SetPrecision ( Pi ; 40 )",
        "3,1415926535897932384626433832795028841972",
    ),
    (
        "13 §3",
        "Q07",
        "FV ( 100 ; 0,05 ; 10 )",
        "1257,7892535548828125",
    ),
    ("13 §3", "Q08", "PMT ( 1000 ; 0,05 ; 0 )", "?"),
];

/// `(section, id, payments of fnd::r, rate, expected)`.
const NPV: &[(&str, &str, &[&str], &str, &str)] = &[
    ("13 §2.3", "N1", &["700"], "0,1", "636,3636363636363636"),
    ("13 §2.3", "N2", &["700"], "0", "700"),
    ("13 §2.3", "N3", &["700"], "0,5", "466,6666666666666667"),
    ("13 §2.3", "N4", &["700"], "-1", "?"),
    (
        "13 §2.3",
        "N5",
        &["-1000", "500", "700"],
        "0,1",
        "30,0525920360631104",
    ),
    ("13 §2.3", "N6", &["-1000", "500", "700"], "0", "200"),
    ("13 §3", "Q09", &["700"], "0,1", "636,3636363636363636"),
    (
        "13 §3",
        "Q10",
        &["-1000", "500", "700"],
        "0,1",
        "30,0525920360631104",
    ),
];

#[test]
fn cal11_cal13_vectors() {
    let mut summary: BTreeMap<String, [u32; 2]> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut check = |section: &str, id: &str, src: &str, r: &[&'static str], want: &str| {
        let got = run(src, r).0.replace('\r', "|");
        let e = summary.entry(section.to_string()).or_default();
        if got == want {
            e[0] += 1;
        } else {
            e[1] += 1;
            failures.push(format!("{id} {src}: expected {want:?}, got {got:?}"));
        }
    };
    for (s, id, src, want) in CAL11.iter().chain(CAL13) {
        check(s, id, src, &[], want);
    }
    for (name, value, css) in STYLES {
        check("11 §2.3", name, name, &[], value);
        let src = format!("GetAsCSS ( TextStyleAdd ( \"ab\" ; {name} ) )");
        check(
            "11 §2.3",
            name,
            &src,
            &[],
            &format!("<span style=\"{css}\" >ab</span>"),
        );
    }
    for (s, id, r, rate, want) in NPV {
        check(s, id, &format!("NPV ( fnd::r ; {rate} )"), r, want);
    }
    for (s, [ok, ko]) in &summary {
        println!("CAL-{s}: {ok} passed, {ko} failed");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// CAL-11 v1.1 §2.7: `(expression, result)`, `EvaluationError` 0 for all;
/// `<TAB>` is a tab.
const CAL11_V11: &[(&str, &str)] = &[
    (
        "GetAsCSS ( \"a<b>&¶c\\\"d\" )",
        "<span style=\"\" >a&lt;b&gt;&amp;<br/>c&quot;d</span>",
    ),
    (
        "GetAsCSS ( \"a\" & Char ( 9 ) & \"b\" )",
        "<span style=\"\" >a&#9;b</span>",
    ),
    ("GetAsCSS ( \"é\" )", "<span style=\"\" >&eacute;</span>"),
    (
        "GetAsCSS ( \"a\" & Char ( 160 ) & \"b\" )",
        "<span style=\"\" >a&nbsp;b</span>",
    ),
    (
        "GetAsCSS ( \"€ ü ÿ\" )",
        "<span style=\"\" >&euro; &uuml; &yuml;</span>",
    ),
    (
        "GetAsCSS ( \"日本\" )",
        "<span style=\"\" >&#26085;&#26412;</span>",
    ),
    ("GetAsSVG ( \"\" )", ""),
];

#[test]
fn cal11_v11() {
    let mut fails = Vec::new();
    for (src, want) in CAL11_V11 {
        let got = run(src, &[]);
        if got != (want.to_string(), 0) {
            fails.push(format!("{src}: expected {want:?} #0, got {got:?}"));
        }
    }
    println!(
        "CAL-11 v1.1 §2.7: {} passed, {} failed",
        CAL11_V11.len() - fails.len(),
        fails.len()
    );
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

/// The refusals and error codes the vectors imply.
#[test]
fn refusals_and_codes() {
    // `Highlight` is no constant: a missing field (§2.3).
    assert_ne!(run("Highlight", &[]).1, 0);
    // NPV needs a field (CAL-14 §2.3).
    for src in [
        "NPV ( -1000 ; 0,1 )",
        "NPV ( List ( 1 ; 2 ) ; 0,1 )",
        "NPV ( \"a\" ; 0,1 )",
    ] {
        assert_eq!(run(src, &[]).1, 1214, "{src}");
    }
    // `Asin(2)` keeps CAL-04's code (EP51); `Get(LastError)` stays 0.
    assert_eq!(run("Asin ( 2 )", &[]), ("?".into(), 1218));
    assert_eq!(run("PMT ( 1000 ; 0,05 ; 0 )", &[]), ("?".into(), 15));
    assert_eq!(run("NPV ( fnd::r ; -1 )", &["700"]), ("?".into(), 15));
    // `Extend ( field )` is still the function; `Extend` alone the style.
    assert_eq!(run("Extend ( fnd::r )", &["7"]).0, "7");
}

/// Styles are invisible to comparison, length and text functions; one run
/// carries every `AllStyles` property.
#[test]
fn styled_text_reads_as_text() {
    assert_eq!(run("TextStyleAdd ( \"ab\" ; Bold ) & \"c\"", &[]).0, "abc");
    assert_eq!(run("Upper ( TextColor ( \"ab\" ; 255 ) )", &[]).0, "AB");
    assert_eq!(
        run("TextColor ( \"ab\" ; 255 ) = TextSize ( \"ab\" ; 9 )", &[]).0,
        "1"
    );
    let all = run("GetAsCSS ( TextStyleAdd ( \"ab\" ; AllStyles ) )", &[]).0;
    assert_eq!(all.matches("<span").count(), 1, "{all}");
    for p in [
        "font-weight: bold;",
        "font-style:italic;",
        "background-color: #FFFF00;",
    ] {
        assert!(all.contains(p), "{all}");
    }
    // Runs of one format merge across `&`.
    assert_eq!(
        run(
            "GetAsCSS ( TextColor ( \"a\" ; 1 ) & TextColor ( \"b\" ; 1 ) )",
            &[]
        )
        .0,
        "<span style=\"color: #000001;\" >ab</span>"
    );
}
