//! REC-03c v1.1 vectors: the *Par défaut* suffix (§2.4), canonical
//! equivalence (§2.4a), characters above U+FFFF (§2.4b), contractions by
//! case (§2.6–2.7), accent order and French backward accents (§2.7).
#![allow(clippy::unwrap_used)]

use Language::*;
use fmcollate::{Language, index_key, sort_accents, sort_key};

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2).unwrap(), 16).unwrap())
        .collect()
}

fn key(l: Language, s: &str) -> Option<Vec<u8>> {
    index_key(l, s).unwrap()
}

/// The `SortValues` order of `items` in `l`: key, accents, then input
/// order (a stable sort).
fn sorted<'a>(l: Language, items: &[&'a str]) -> Vec<&'a str> {
    let mut v = items.to_vec();
    v.sort_by_cached_key(|s| (sort_key(l, s).unwrap(), sort_accents(l, s)));
    v
}

fn words(s: &str) -> Vec<&str> {
    s.split(' ').collect()
}

#[test]
fn par_defaut_suffix() {
    // §2.4: the suffix after `0000`, by value.
    let cases = [
        ("é", "01 13"),
        ("aé", "01 0113"),
        ("éa", "0113 01"),
        ("éé", "0113 0113"),
        ("eé", "01 0113"),
        ("ée", "0113 01"),
        ("ae", ""),
        ("aA", ""),
        ("ss", ""),
        ("ǆ", "01 0122"),
        ("Ǆ", "01 0122"),
        ("ǅ", "01 0122"),
        ("ß", "013A 01"),
        ("ẞ", "013A 01"),
        ("öö", "0128 0128"),
        ("ä\u{301}", "01 28 13"),
        ("ệ", "01 51 1D"),
        ("ê\u{323}", "01 1D 51"),
        ("\u{30D}", "40"),
    ];
    for (s, suffix) in cases {
        let k = key(Default, s).unwrap();
        let primary = key(English, s).unwrap_or_else(|| vec![1]);
        let mut want = primary;
        want.extend([0, 0]);
        want.extend(hex(suffix));
        assert_eq!(k, want, "{s:?}");
    }
}

#[test]
fn canonical_equivalence() {
    // §2.4a.
    assert_eq!(key(German, "a\u{308}"), Some(hex("01 120F 126B")));
    assert_eq!(key(German, "a\u{308}"), key(German, "ä"));
    assert_eq!(key(Danish, "a\u{308}"), Some(hex("01 14AE")));
    assert_eq!(key(Danish, "A\u{30A}"), Some(hex("01 14B0")));
    assert_eq!(key(Danish, "A\u{30A}"), key(Danish, "Å"));
    for l in Language::ALL.into_iter().filter(|l| l.weighted()) {
        assert_eq!(key(l, "e\u{301}"), key(l, "é"), "{l:?}");
    }
    assert_eq!(key(English, "e\u{301}"), Some(hex("01 126B")));
    assert_eq!(key(Default, "e\u{301}"), Some(hex("01 126B 0000 0113")));
    // Two steps: `e` + U+0302 + U+0301 = `ế`.
    assert_eq!(key(Swedish, "o\u{308}"), key(Swedish, "ö"));
    assert_eq!(key(Vietnamese, "e\u{302}\u{301}"), key(Vietnamese, "ế"));
    // Greek and Cyrillic.
    assert_eq!(key(GreekMixed, "α\u{301}"), key(GreekMixed, "ά"));
    assert_eq!(key(Russian, "е\u{308}"), key(Russian, "ё"));
    // Arabic and Bengali (§2.8: NFC in every weighted language).
    assert_eq!(key(English, "\u{627}\u{653}"), Some(hex("01 18A3")));
    assert_eq!(key(English, "\u{9C7}\u{9BE}"), Some(hex("01 1C3A")));
    // *Unicode* keeps the code units.
    assert_eq!(key(Unicode, "e\u{301}"), Some(hex("01 0065 0301")));
}

#[test]
fn above_ffff() {
    // §2.4b.
    for l in Language::ALL.into_iter().filter(|l| l.weighted()) {
        let suffix = if l == Default { " 0000" } else { "" };
        assert_eq!(
            key(l, "😀"),
            Some(hex(&format!("01 FFE1 F600{suffix}"))),
            "{l:?}"
        );
        assert_eq!(
            key(l, "😁"),
            Some(hex(&format!("01 FFE1 F601{suffix}"))),
            "{l:?}"
        );
    }
    assert_eq!(key(Unicode, "😀"), Some(hex("01 D83D DE00")));
    assert_eq!(key(English, "𝐀"), Some(hex("01 120F")));
    assert_eq!(key(English, "𝐀"), key(English, "a"));
    assert_eq!(key(Default, "𝐀"), Some(hex("01 120F 0000")));
    assert_eq!(key(English, "𝐁"), Some(hex("01 1225")));
    // The other styles of the block fold alike.
    assert_eq!(key(English, "𝔷𝟗𝛂"), key(English, "z9α"));
}

#[test]
fn index_contractions() {
    // §2.6: Danish and Norwegian `aa`, all four case forms.
    for l in [Danish, Norwegian] {
        for s in ["aa", "Aa", "AA", "aA"] {
            assert_eq!(key(l, s), Some(hex("01 14B0")), "{l:?} {s}");
        }
        assert_eq!(key(l, "aå"), Some(hex("01 120F 14B0")));
        assert_eq!(key(l, "åa"), Some(hex("01 14B0 120F")));
    }
}

#[test]
fn sort_contractions() {
    // §2.7.
    let s = |l, t| sort_key(l, t).unwrap();
    for l in [Czech, Slovak] {
        for ch in ["ch", "CH", "Ch", "cH"] {
            assert!(s(l, "hz") < s(l, ch) && s(l, ch) < s(l, "i"), "{l:?} {ch}");
            assert_eq!(s(l, ch), s(l, "ch"));
        }
    }
    let st = SpanishTraditional;
    for ch in ["ch", "CH"] {
        assert!(s(st, "ci") < s(st, ch) && s(st, ch) < s(st, "d"), "{ch}");
    }
    for ch in ["Ch", "cH"] {
        assert_eq!(s(st, ch), key(st, ch), "{ch}");
        assert!(s(st, ch) < s(st, "ci"));
    }
    for ll in ["ll", "LL"] {
        assert!(s(st, "lz") < s(st, ll) && s(st, ll) < s(st, "m"), "{ll}");
    }
    for ll in ["Ll", "lL"] {
        assert_eq!(s(st, ll), key(st, ll), "{ll}");
    }
    for aa in ["aa", "AA", "Aa", "aA"] {
        assert!(s(Danish, "z") < s(Danish, aa));
        assert_eq!(s(Danish, aa), s(Danish, "å"));
    }
    assert!(s(Hungarian, "cz") < s(Hungarian, "cs") && s(Hungarian, "cs") < s(Hungarian, "d"));
    let hr = |t| s(Croatian, t);
    assert!(hr("dz") < hr("dž") && hr("lz") < hr("lj") && hr("nz") < hr("nj"));
    assert!(hr("lj") < hr("m") && hr("nj") < hr("o"));
    // Not in the index (§2.6).
    assert_eq!(key(Hungarian, "cs"), Some(hex("01 123D 1410")));
}

#[test]
fn accent_order() {
    // §2.7: `ê e è é ë E f ē`.
    let input = words("ê e è é ë E f ē");
    for l in [French, German, Swedish, English, Czech, Default] {
        assert_eq!(sorted(l, &input), words("e E é è ê ë ē f"), "{l:?}");
    }
    assert_eq!(sorted(Vietnamese, &input), words("é è ë ē e E ê f"));
}

#[test]
fn french_backward_accents() {
    let input = words("côté coté côte cote");
    assert_eq!(sorted(French, &input), words("cote côte coté côté"));
    assert_eq!(sorted(English, &input), words("cote coté côte côté"));
}

#[test]
fn above_ffff_sort() {
    // §2.7: English and Japanese, then Unicode_Raw.
    let input = words("😀 가 中 ア z ﬀ a 𝐀 1 \u{FFFD} , \u{FFFF}");
    let want = words("\u{FFFF} , \u{FFFD} 1 a 𝐀 ﬀ z ア 中 가 😀");
    assert_eq!(sorted(English, &input), want);
    assert_eq!(sorted(Japanese, &input), want);
    assert_eq!(
        sorted(Unicode, &input),
        words(", 1 a z ア 中 가 𝐀 😀 ﬀ \u{FFFD} \u{FFFF}")
    );
    // `UniqueValues`: 😀 and 😁 apart, 𝐀 = A = a.
    let k = |t| sort_key(English, t).unwrap();
    assert_ne!(k("😀"), k("😁"));
    assert!(k("𝐀") == k("A") && k("A") == k("a"));
}

/// NFC never turns a text that has a key into one that has none: its index
/// would be dropped.
#[test]
fn every_composition_has_a_key_where_its_parts_have() {
    let data = include_str!("../data/compositions.tsv");
    for line in data.lines().filter(|l| !l.starts_with('#')) {
        let c: Vec<char> = line
            .split('\t')
            .map(|x| char::from_u32(u32::from_str_radix(x, 16).unwrap()).unwrap())
            .collect();
        for l in Language::ALL {
            let [a, b, whole] = [c[0], c[1], c[2]].map(|c| index_key(l, &c.to_string()));
            assert!(
                whole.as_ref().is_ok_and(Option::is_some) || a.is_err() || b.is_err(),
                "{l:?} {line}: {whole:?}, parts {a:?} {b:?}"
            );
        }
    }
}
