//! Words and punctuation in text finds: how many of the texts FileMaker Pro
//! 26 found for each criterion, in a field indexed in English and in one
//! indexed in French (criterion, English, French).

#![allow(clippy::panic)]

use fmfind::{FieldType, Language, MemTable, Request, Scope, find};

#[rustfmt::skip]
const TEXTS: &[&str] = &[
    "06-01-22-33-44", "BE11-77E", "AE-33", "33-AE", "a-b", "12.50", "1.5", "x.y", "a.b.c", "12:30", "a:b", "7,5", "a,b", "7/8", "c/d", "l'eau", "9'9", "l’air", "3'4", "-3", "m-3", "8--9", "a_b", "5_6", "a@b.fr", "6&7", "p+q", "$45", "100%", "#12", "5 - 6", "1.2.3.4", "v1.5", "2a.3b", "9.x", "x.9", "(12)", "é-1", "1-é", "12 345,67", "2024-01-15T10:30", "zz1",
];

#[rustfmt::skip]
const FOUND: &[(&str, usize, usize)] = &[
    ("33", 2, 2), ("33-44", 0, 0), ("06-01", 1, 1), ("01", 0, 0), ("06", 1, 1), ("0601", 0, 0), ("06-01-22-33-44", 1, 1), ("=06-01", 0, 0), ("=01", 0, 0), ("BE11", 1, 1), ("77E", 0, 0), ("11-77", 0, 0), ("33-A", 1, 1), ("-3", 3, 3), ("=-3", 2, 2), ("3", 7, 8), ("-33", 1, 1), ("m-3", 1, 1), ("12.50", 1, 1), ("12.5", 1, 1), ("50", 0, 1), ("1.5", 1, 1), ("5", 2, 5), ("=5", 2, 4), ("x.y", 1, 1), ("y", 0, 0), ("a.b", 1, 1), ("b", 6, 6), ("=b", 4, 4), ("a.b.c", 1, 1), ("c", 1, 1), ("12:30", 1, 1), ("30", 0, 0), ("12:3", 1, 1), ("7,5", 1, 1), ("7", 3, 3), ("=7", 1, 1), ("7/8", 1, 1), ("8", 1, 1), ("l'eau", 1, 1), ("eau", 0, 1), ("l", 2, 2), ("=l", 0, 2), ("air", 0, 1), ("l'air", 1, 1), ("3'4", 1, 1), ("4", 2, 3), ("v1.5", 1, 1), ("1", 10, 10), ("=1", 2, 4), ("2a.3b", 1, 1), ("3b", 1, 1), ("a_b", 1, 1), ("5_6", 1, 1), ("6", 3, 3), ("345,67", 1, 1), ("67", 0, 0), ("2024-01-15", 1, 1), ("2024", 1, 1), ("10:30", 0, 0), ("T10", 0, 0), ("15T10", 0, 0), ("fr", 0, 0), ("b.fr", 1, 1), ("é-1", 1, 1), ("45", 1, 1), ("100", 1, 1), ("1.2.3.4", 1, 1), ("1.2", 1, 1), ("2.3", 0, 1), ("a-b", 1, 1), ("p+q", 1, 1),
];

#[rustfmt::skip]
const TEXTS_2: &[&str] = &[
    "45", "$45", "100", "100%", "12", "(12)", "C++", "C", "a-b", "a--b", "a - b", "a b", "a-b c", "c a-b", "xa-b", "a-bc", "b-a", "a:b", "Jean-Pierre", "Jean Pierre", "jean-paul", "Pierre-Jean", "l'eau", "l eau", "aujourd'hui", "06-01-22", "06 01 22", "a&b", "a, b", "a,b", "%", "zz1",
];

#[rustfmt::skip]
const FOUND_2: &[(&str, usize, usize)] = &[
    ("$45", 1, 1), ("45", 2, 2), ("100%", 1, 1), ("100", 2, 2), ("(12)", 1, 1), ("12", 2, 2), ("12)", 1, 1), ("C++", 1, 1), ("C", 4, 4), ("a-", 5, 5), ("a--b", 1, 1), ("a-b", 4, 4), ("a - b", 7, 7), ("a b", 12, 12), ("\"a-b\"", 4, 4), ("\"a b\"", 1, 1), ("a-b c", 2, 2), ("c a-b", 2, 2), ("=a-b", 3, 3), ("==a-b", 1, 1), ("==a b", 1, 1), ("*-b", 5, 5), ("a-*", 5, 5), ("a-b*", 4, 4), ("*a-b", 4, 4), ("@-b", 4, 4), ("jean-p", 2, 2), ("jean-pierre", 1, 1), ("=jean-pierre", 1, 1), ("pierre", 3, 3), ("jean pierre", 3, 3), ("l'e", 1, 1), ("d'a", 0, 0), ("aujourd'hui", 1, 1), ("06 01", 1, 1), ("&", 1, 1), ("%", 2, 2), ("-", 11, 11), ("a&b", 1, 1), ("a, b", 2, 2), ("a,b", 1, 1),
];

#[test]
fn words_and_punctuation() {
    let mut wrong = Vec::new();
    for (lang, french) in [(Language::English, false), (Language::French, true)] {
        for (texts, found) in [(TEXTS, FOUND), (TEXTS_2, FOUND_2)] {
            let mut t = MemTable::new(fmlocale::fr_fr());
            t.add_field("w", FieldType::Text, lang);
            for (id, text) in (1..).zip(texts) {
                t.add_record(id, &[("w", text)]);
            }
            for &(c, en, fr) in found {
                let r = Request {
                    omit: false,
                    criteria: vec![("w".into(), c.into())],
                };
                let got = find(&t, &[r], Scope::New, 1).map_or(0, |ids| ids.len());
                let want = if french { fr } else { en };
                if got != want {
                    wrong.push(format!("{lang:?} `{c}`: want {want}, got {got}"));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{}",
        wrong.join(
            "
"
        )
    );
}

/// A wildcard piece in one long word is no deep recursion, and no slow one.
#[test]
fn wildcard_in_a_long_text() {
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("w", FieldType::Text, Language::English);
    t.add_record(1, &[("w", &"a-".repeat(4_000))]);
    t.add_record(2, &[("w", "06-01-22")]);
    for (c, want) in [("*-*z", None), ("*a-*-@", Some(1)), ("06-*", Some(2))] {
        let r = Request {
            omit: false,
            criteria: vec![("w".into(), c.into())],
        };
        let got = find(&t, &[r], Scope::New, 1).ok();
        assert_eq!(got, want.map(|id| vec![id]), "{c}");
    }
}

/// Many `*` in one word: the time grew by a factor for each.
#[test]
fn many_wildcards() {
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("w", FieldType::Text, Language::English);
    t.add_record(1, &[("w", &"a".repeat(40))]);
    t.add_record(2, &[("w", &format!("{}b", "a".repeat(40)))]);
    let r = Request {
        omit: false,
        criteria: vec![("w".into(), format!("{}b", "*a".repeat(20)))],
    };
    let start = std::time::Instant::now();
    let found: Vec<_> = find(&t, &[r], Scope::New, 1)
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(found, [2]);
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

/// A wildcard next to a hyphen, on texts like numbers (FileMaker 26, facts
/// O). `06-*22` is left out: FileMaker does not find `b 06-01-22` with it,
/// for no known reason.
#[test]
fn wildcard_next_to_a_hyphen() {
    let texts = [
        "06-01-22",
        "06 01",
        "06-a",
        "06-",
        "06",
        "06/01/22",
        "06.01",
        "06-01",
        "a-22",
        "22",
        "-22",
        "x 22",
        "01-22",
        "06-01-22 b",
        "b 06-01-22",
        "0601",
        "06--1",
        "106-01",
        "06_a",
        "06 -a",
        "6-1",
    ];
    let long = ["06-01-22", "06-01-22 b", "b 06-01-22"];
    let with = |more: &[&'static str]| [&long, more].concat();
    let rows: Vec<(&str, Vec<&str>)> = vec![
        ("06-*", with(&["06-a", "06-", "06-01", "06--1"])),
        ("*-22", with(&["01-22"])),
        (
            "*22",
            with(&["06/01/22", "a-22", "22", "-22", "x 22", "01-22"]),
        ),
        ("06-0*", with(&["06-01"])),
        ("*-01-22", with(&[])),
        ("06-@@-22", with(&[])),
        ("06-@", vec!["06-a"]),
        ("06-a*", vec!["06-a"]),
        ("06-@@", vec!["06-01"]),
        ("\"06-*\"", vec![]),
        ("=06-*", with(&["06-a", "06-", "06-01", "06--1"])),
        (
            "==06-*",
            vec!["06-01-22", "06-a", "06-", "06-01", "06-01-22 b", "06--1"],
        ),
        ("06/*", vec!["06/01/22"]),
        ("*-*", with(&["06-01", "01-22", "106-01", "6-1"])),
        ("-*", vec!["06-a", "06-", "a-22", "-22", "06--1", "06 -a"]),
    ];
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("t", FieldType::Text, Language::English);
    for (i, s) in texts.iter().enumerate() {
        t.add_record(i as u64, &[("t", s)]);
    }
    for (c, mut want) in rows {
        let request = Request {
            omit: false,
            criteria: vec![("t".into(), c.into())],
        };
        let found = find(&t, &[request], Scope::New, 0).unwrap_or_default();
        let mut found: Vec<&str> = found.iter().map(|r| texts[*r as usize]).collect();
        found.sort_unstable();
        want.sort_unstable();
        assert_eq!(found, want, "{c}");
    }
}

/// The texts of an English field that `criterion` finds.
fn hits<'a>(texts: &[&'a str], criterion: &str) -> Result<Vec<&'a str>, fmfind::FindError> {
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("t", FieldType::Text, Language::English);
    for (i, s) in texts.iter().enumerate() {
        t.add_record(i as u64, &[("t", s)]);
    }
    let request = Request {
        omit: false,
        criteria: vec![("t".into(), criterion.into())],
    };
    let found = find(&t, &[request], Scope::New, 0)?;
    Ok(found.iter().map(|r| texts[*r as usize]).collect())
}

/// CAL-10b §2.5: a change of script ends a word, as in the word index.
#[test]
fn a_change_of_script_ends_a_word() {
    let texts = ["日本語のテキスト", "2020年", "abc日本", "テキ スト", "日本"];
    for (c, want) in [
        ("テキスト", &texts[..1]),
        ("年", &texts[1..2]),
        ("2020年", &texts[1..2]),
        ("日本語", &texts[..1]),
        ("本語", &[]),
        ("日本*ト", &texts[..1]),
        ("*スト", &["日本語のテキスト", "テキ スト"]),
        ("日本", &["日本語のテキスト", "abc日本", "日本"]),
        ("=日本", &["abc日本", "日本"]),
        ("==日本", &["日本"]),
    ] {
        assert_eq!(hits(&texts, c).unwrap_or_default(), want, "{c}");
    }
}

/// FND-D1 R9: a comparison with nothing after it is refused.
#[test]
fn a_comparison_needs_a_value() {
    for c in [">", "≥", "<", "<=", "= > "] {
        let r = hits(&["a", "b"], c);
        let refused = matches!(r, Err(fmfind::FindError::NonConforming { .. }));
        assert!(refused, "{c}: {r:?}");
    }
    assert_eq!(hits(&["a", "b"], "> a").unwrap_or_default(), ["b"]);
}

/// FND-D1 R2, R4, R7a: operators are text after `==`, between quotes and
/// after `\`.
#[test]
fn operators_that_are_text() {
    let texts = [
        "Loading...",
        "Loading",
        "zebra",
        "<b>",
        "!",
        "?",
        "//",
        "...",
        "",
        "a..c",
    ];
    for (c, want) in [
        ("==Loading...", &["Loading..."][..]),
        ("==\"Loading...\"", &["Loading..."]),
        ("==<b>", &["<b>"]),
        ("==!", &["!"]),
        ("==?", &["?"]),
        ("==//", &["//"]),
        ("==...", &["..."]),
        ("==\"...\"", &["..."]),
        ("==Load*", &["Loading...", "Loading"]),
        ("==", &[""]),
        ("==\"\"", &[]),
        ("\"Loading...\"", &["Loading..."]),
        ("Loading\\...", &["Loading..."]),
        ("a\\..c", &["a..c"]),
        ("m...", &["zebra"]),
    ] {
        assert_eq!(hits(&texts, c).unwrap_or_default(), want, "{c}");
    }
}

/// The one character `…` is a range sign, as `...`, except in quotes, after
/// a backslash and in a literal find; day names are taken in both of the
/// application's languages.
#[test]
fn ellipsis_and_english_days() {
    let mut t = MemTable::new(fmlocale::fr_fr());
    for (f, ty) in [
        ("n", FieldType::Number),
        ("d", FieldType::Date),
        ("w", FieldType::Text),
    ] {
        t.add_field(f, ty, Language::English);
    }
    // (1 June 2026 is a Monday.)
    for (id, n, d, w) in [
        (1, "1", "01/06/2026", "apple"),
        (2, "5", "02/06/2026", "melon"),
        (3, "9", "03/06/2026", "Fin…"),
    ] {
        t.add_record(id, &[("n", n), ("d", d), ("w", w)]);
    }
    for (f, c, want) in [
        ("n", "1…5", &[1, 2][..]),
        ("n", "5…", &[2, 3]),
        ("n", "…5", &[1, 2]),
        ("d", "02/06/2026…03/06/2026", &[2, 3]),
        ("w", "a…g", &[1, 3]),
        ("w", "==Fin…", &[3]),
        ("w", "\"Fin…\"", &[3]),
        ("w", "Fin\\…", &[3]),
        ("d", "Tuesday", &[2]),
        ("d", "tue", &[2]),
        ("d", "Mo", &[]),
        ("d", "mardi", &[2]),
    ] {
        let r = Request {
            omit: false,
            criteria: vec![(f.into(), c.into())],
        };
        let got = find(&t, &[r], Scope::New, 1).unwrap_or_default();
        assert_eq!(got, want, "{f}: {c}");
    }
}

/// FND-04 §2.13 and FND-01 §2.11: the order and groups of values with signs,
/// spaces and returns, and criteria made of signs.
#[test]
fn signs_sort_and_find() {
    use fmfind::sort::{Order, SortKey, SortSpec, group_key, sort};
    let values = [
        "bird",
        "cat",
        "dog",
        "(cat)",
        "\"cat\"",
        "- cat",
        "$cat",
        "?",
        "-",
        "...",
        "",
        "mouse trap",
        "mousetrap",
        "mouse\rtrap",
    ];
    let mut t = MemTable::new(fmlocale::fr_fr());
    let fields = [
        ("f", Language::French),
        ("p", Language::Default),
        ("u", Language::Unicode),
    ];
    for (f, l) in fields {
        t.add_field(f, FieldType::Text, l);
    }
    t.add_field("d", FieldType::Date, Language::French);
    for (i, v) in values.iter().enumerate() {
        t.add_record(i as u64 + 1, &[("f", v), ("p", v), ("u", v)]);
    }
    let all: Vec<_> = (1..=values.len() as u64).collect();
    let same = [8, 9, 10, 11, 1, 2, 6, 7, 5, 4, 3, 14, 12, 13];
    let unicode = [11, 5, 7, 4, 9, 6, 10, 8, 1, 2, 3, 14, 12, 13];
    for (f, want, groups) in [("f", same, 9), ("p", same, 9), ("u", unicode, 14)] {
        let spec = SortSpec::new(vec![SortKey::new(f, Order::Ascending)]);
        let got = sort(&t, &(), &all, &spec).unwrap();
        assert_eq!(got, want, "{f}");
        let keys: Vec<_> = (got.iter())
            .map(|r| group_key(&t, f, values[*r as usize - 1]))
            .collect();
        assert_eq!(keys.chunk_by(|a, b| a == b).count(), groups, "{f}");
    }
    t.add_record(15, &[("f", "ann@site.com"), ("d", "06/03/2020")]);
    t.add_record(16, &[("f", "\r"), ("d", "01/01/2019")]);
    for (f, c, want) in [
        ("f", "==ann@site.com", Some(1)),
        ("f", "\"?\"", Some(1)),
        ("f", "\"-\"", Some(2)),
        ("f", "=", Some(2)),
        ("f", "*", Some(14)),
        ("f", "mouse ?", None),
        ("f", "?mouse", None),
    ] {
        let r = Request {
            omit: false,
            criteria: vec![(f.into(), c.into())],
        };
        let got = find(&t, &[r], Scope::New, 1);
        assert_eq!(got.as_ref().ok().map(Vec::len), want, "{c} {got:?}");
    }
}

/// FND-04 §2.14: the values that belong to a value list's entry, case
/// ignored, and accents in *Français* only.
#[test]
fn a_value_list_entry_and_its_variants() {
    use fmfind::sort::{Order, SortKey, SortSpec, sort};
    let values = ["dog", "cât", "cat", "Cat", "bird", "CAT", "catx"];
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("p", FieldType::Text, Language::Default);
    t.add_field("f", FieldType::Text, Language::French);
    for (i, v) in values.iter().enumerate() {
        t.add_record(i as u64 + 1, &[("f", v), ("p", v)]);
    }
    let all: Vec<_> = (1..=7).collect();
    for (f, want) in [("p", [3, 4, 6, 5, 2, 7, 1]), ("f", [2, 3, 4, 6, 5, 7, 1])] {
        let order = Order::ValueList(vec!["cat".into()]);
        let spec = SortSpec::new(vec![SortKey::new(f, order)]);
        assert_eq!(sort(&t, &(), &all, &spec).unwrap(), want, "{f}");
    }
}
