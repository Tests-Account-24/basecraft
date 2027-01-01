//! Names that need `${…}` (CAL-01 §2.1), repetitions in a `Let` without
//! brackets and empty binding lists: from text to `05`, and back.
#![allow(clippy::unwrap_used, clippy::panic)]

use fmformula::{
    Error, Form, NameTable, compile, decode, encode, exec_of_source, lex_source, parse_exec,
    source_text,
};

const CTX: u32 = 1_065_089;
const OTHER: u32 = 1_065_090;

/// Every field in the context occurrence `T` and in the occurrence
/// `Big (T)`; `Prix` and `TVA` exist beside `Prix-TVA`.
const FIELDS: &[&str] = &[
    "Prix",
    "TVA",
    "Prix-TVA",
    "Black and White",
    "Prix (HT)",
    "2024",
    "1 an",
    "1er",
    "Symbol",
    "True",
    "Pi",
    "Random",
    "Self",
    "WindowNames",
    "and",
    "a::b",
    "x // y",
    "say \"hi\"",
    "n",
    "Clé primaire",
    "a;b",
    ".5",
    "cf",
    "a.b",
    "Abs",
    " lead",
    "p",
    "a$b",
    "~x",
    "é 🎉",
    "x}y",
];

fn names() -> NameTable {
    let fields = [CTX, OTHER].into_iter().flat_map(|o| {
        FIELDS
            .iter()
            .enumerate()
            .map(move |(i, n)| (o, i as u32 + 1, n.to_string()))
    });
    NameTable {
        context: CTX,
        occurrences: vec![(CTX, "T".into()), (OTHER, "Big (T)".into())],
        fields: fields.collect(),
        functions: vec![(1, "cf".into(), 0)],
        parameters: vec![],
    }
}

/// The text of a stored formula compiles back to the same `05`, whatever
/// the names of its fields: never to a subtraction or a constant.
#[test]
fn shown_names_read_back() {
    let n = names();
    for loc in [fmlocale::en_us(), fmlocale::fr_fr()] {
        // (`${…}` cannot hold a `}`.)
        for f in FIELDS.iter().filter(|f| !f.contains('}')) {
            for src in [
                format!("${{{f}}} * 2"),
                format!("T::${{{f}}} * 2"),
                format!("${{Big (T)}}::${{{f}}} * 2"),
            ] {
                let c = compile(&src, loc, &n).unwrap_or_else(|e| panic!("{src}: {e}"));
                let text = source_text(&decode(&c.source, Form::Source).unwrap(), loc, &n).unwrap();
                assert_eq!(compile(&text, loc, &n).as_ref(), Ok(&c), "{src} -> {text}");
            }
        }
    }
    let shown = |s: &str| {
        let loc = fmlocale::en_us();
        source_text(&lex_source(s, loc, &n).unwrap(), loc, &n).unwrap()
    };
    // Only where it is needed.
    for s in [
        "Prix & T::TVA & T::1er & Clé primaire & a.b & Abs & T::Symbol & T::and",
        "${Prix-TVA} & ${Symbol} & T::${Prix (HT)} & ${Big (T)}::Clé primaire & ${cf} & ${1er} & T::${a$b}",
        // Kept as typed where it is not needed (CAL-D3 R7).
        "${Prix} & T::${TVA} & ${T}::n",
        "x}y & T::x}y",
        // A field under a Let name.
        "${p} & Let ( p = 1 ; p )",
    ] {
        assert_eq!(shown(s), s);
    }
}

/// `[` after a variable or a field is a repetition, in a `Let` without
/// brackets too: the same `06` as with them.
#[test]
fn repetition_in_a_bare_definition() {
    let (n, loc) = (names(), fmlocale::en_us());
    for (bare, list) in [
        (
            "Let ( v = $l[Get ( ScriptParameter )] ; v )",
            "Let ( [ v = $l[Get ( ScriptParameter )] ] ; v )",
        ),
        ("Let ( v = Prix[n] ; v )", "Let ( [ v = Prix[n] ] ; v )"),
        (
            "Let ( $a[T::n] = 5 ; $a[2] )",
            "Let ( [ $a[T::n] = 5 ] ; $a[2] )",
        ),
        (
            "While ( i = Prix[n] ; i < 3 ; i = i + TVA[n] ; i )",
            "While ( [ i = Prix[n] ] ; i < 3 ; [ i = i + TVA[n] ] ; i )",
        ),
    ] {
        let exec = |s: &str| {
            compile(s, loc, &n)
                .unwrap_or_else(|e| panic!("{s}: {e}"))
                .exec
        };
        assert_eq!(exec(bare), exec(list), "{bare}");
    }
}

/// An empty list is a count of 0, read back as written.
#[test]
fn empty_lists() {
    let (n, loc) = (names(), fmlocale::en_us());
    for (src, head) in [
        ("Let ( [ ] ; 7 )", &[0xDF, 0, 0][..]),
        ("While ( [ ] ; 0 ; [ ] ; 7 )", &[0xF8, 0, 0, 0][..]),
    ] {
        let c = compile(src, loc, &n).unwrap();
        assert!(c.exec.starts_with(head), "{src}: {:02x?}", c.exec);
        let toks = decode(&c.source, Form::Source).unwrap();
        assert_eq!(source_text(&toks, loc, &n).unwrap(), src);
        let exec = encode(&exec_of_source(&toks, &[]).unwrap(), Form::Exec).unwrap();
        assert_eq!(exec, c.exec);
        assert_eq!(
            parse_exec(&c.exec, &Default::default())
                .unwrap()
                .encode()
                .unwrap(),
            c.exec
        );
    }
}

/// An exponent the stored form cannot hold is refused at once, never
/// written out in zeros nor dropped.
#[test]
fn huge_exponents() {
    let (n, loc) = (names(), fmlocale::en_us());
    for e in [
        "900",
        "999999999999",
        "9223372036854775807",
        "9999999999999999999999999",
    ] {
        for sign in ["", "+", "-"] {
            let src = format!("\"é\" & 1e{sign}{e}");
            let want = cal01::SyntaxError {
                code: 1218,
                span: 7..src.len(),
            };
            assert_eq!(compile(&src, loc, &n), Err(Error::Syntax(want)), "{src}");
        }
    }
    assert!(compile("1e799", loc, &n).is_ok());
}

/// A condition's time with a fraction (LAY-05 §2.2) compiles in the locale
/// it is written for.
#[test]
fn a_fractional_time_operand() {
    let ty = fmstore::fields::DataType::Time;
    for (loc, typed) in [
        (fmlocale::fr_fr(), "1:02:03,5"),
        (fmlocale::en_us(), "1:02:03.5"),
    ] {
        let src = fmformula::script_calc::operand_source(typed, ty, loc);
        let c = compile(&src, loc, &names()).unwrap_or_else(|e| panic!("{src}: {e}"));
        let want = compile("Time(1;2;3.5)", fmlocale::en_us(), &names()).unwrap();
        assert_eq!(c, want);
    }
}
