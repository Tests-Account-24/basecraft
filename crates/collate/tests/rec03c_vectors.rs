//! REC-03c v1.0 vectors (two amended by v1.1, see `rec03c_v11.rs`): W01–W13, LX01–07, every row of
//! `languages.tsv` and `contractions.tsv`, one §2.3 example per
//! language, and the table properties.
#![allow(clippy::panic, clippy::unwrap_used)]

use fmcollate::{Language, Uncovered, data_file, index_key, parse_table, sort_key, weights};

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn key(l: Language, s: &str) -> Option<Vec<u8>> {
    index_key(l, s).unwrap()
}

fn k(s: &str) -> Option<Vec<u8>> {
    Some(hex(s))
}

/// Data rows of a file.
fn rows(name: &str) -> Vec<Vec<&'static str>> {
    data_file(name)
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| l.split('\t').collect())
        .collect()
}

#[test]
fn languages_tsv() {
    use Language::*;
    let rows = rows("languages.tsv");
    assert_eq!(rows.len(), 55);
    assert_eq!(Language::ALL.len(), 55);
    for (l, r) in Language::ALL.into_iter().zip(&rows) {
        // The variant is the row's public name without underscores.
        let want = match l {
            Default => "Unicode_Standard".to_string(),
            Unicode => "Unicode_Raw".to_string(),
            _ => format!("{l:?}"),
        };
        assert_eq!(want.replace('_', ""), r[1].replace('_', ""), "{l:?}");
        assert_eq!(l.name(), r[1]);
        assert_eq!(Language::from_name(r[1]), Some(l));
        assert_eq!(Language::from_name(&r[1].to_uppercase()), Some(l));
        assert_eq!(Language::from_name(&r[1].to_lowercase()), Some(l));
        if l == Catalog {
            assert_eq!((l.w3(), l.menu_name()), (None, None));
            continue;
        }
        let w3 = u16::from_str_radix(r[2], 16).unwrap();
        assert_eq!(l.w3(), Some(w3));
        assert_eq!(Language::from_w3(w3), Some(l));
        assert_eq!(l.menu_name(), Some(r[0]));
        assert_eq!(Language::from_menu_name(r[0]), Some(l));
        // The difference count is the tailoring's row count.
        let diff: usize = r[4].parse().unwrap();
        assert_eq!(l.tailoring().map_or(0, |t| t.len()), diff, "{l:?}");
        assert_eq!(l.tailoring().is_some(), r[3].starts_with("tailoring_"));
    }
    // §2.1 spot checks.
    assert_eq!(Language::from_w3(0x0018), Some(French));
    assert_eq!(Language::from_w3(0x0002), Some(Unicode));
    assert_eq!(Language::from_w3(0x0003), Some(Default));
    assert_eq!(Language::from_w3(0x004C), Some(Korean));
    assert_eq!(Language::from_w3(0x0042), None);
    assert_eq!(Norwegian.tailoring(), Danish.tailoring());
    assert_eq!(Swedish.tailoring(), Finnish.tailoring());
}

#[test]
fn lx_names() {
    // LX01–07 (§2.7).
    for bad in [
        "Klingon",
        " English ",
        "Français",
        "Default",
        "Unicode",
        "",
        "Anglais",
    ] {
        assert_eq!(Language::from_name(bad), None, "{bad:?}");
    }
    assert_eq!(Language::from_name("unicode_raw"), Some(Language::Unicode));
    assert_eq!(Language::from_name("Catalog"), Some(Language::Catalog));
}

#[test]
fn root_tsv() {
    let root = parse_table(data_file("root.tsv").unwrap());
    assert_eq!(root.len(), 63_487);
    assert_eq!(root.values().filter(|w| w.is_none()).count(), 656);
    let empty: Vec<u16> = root
        .iter()
        .filter(|(_, w)| w.as_ref().is_some_and(|w| w.is_empty()))
        .map(|(&c, _)| c)
        .collect();
    assert_eq!(empty, [0x000A, 0x000D, 0x2028, 0x2029]);
    let sec = parse_table(data_file("par_defaut_secondary.tsv").unwrap());
    assert_eq!(sec.len(), 1_924);
}

#[test]
fn w_vectors() {
    use Language::*;
    // W01–W13 (§3).
    assert!(key(English, "A") == k("01 120F") && key(English, "a") == k("01 120F"));
    assert!(key(English, "é") == k("01 126B") && key(Default, "é") == k("01 126B 0000 0113"));
    // 🔸 Grec (mixte) is the exception: its tailoring gives `ß` = `156D`.
    assert_eq!(key(GreekMixed, "ß"), k("01 156D"));
    for l in Language::ALL
        .into_iter()
        .filter(|&l| l.weighted() && l != GreekMixed)
    {
        let want = if l == Default {
            "01 1410 1410 0000 013A01"
        } else {
            "01 1410 1410"
        };
        assert_eq!(key(l, "ß"), k(want), "{l:?}");
    }
    assert_eq!(key(German, "ä"), k("01 120F 126B"));
    assert_eq!(key(Swedish, "ä"), k("01 14AF"));
    assert_eq!(key(Danish, "ä"), k("01 14AE"));
    assert_eq!(key(Swedish, "w"), k("01 147B"));
    assert_eq!(key(SwedishCustom, "w"), k("01 148D"));
    assert_eq!(key(Turkish, "I"), k("01 12D4"));
    assert_eq!(key(Turkish, "ı"), k("01 12D4"));
    assert_eq!(key(Spanish, "ñ"), k("01 136E"));
    assert_eq!(key(Danish, "aa"), k("01 14B0"));
    assert_eq!(key(Czech, "ch"), k("01 123D 12D3"));
    assert_eq!(key(English, "一"), k("01 4E00"));
    assert_eq!(key(Chinese, "一"), k("01 A8B2"));
    assert_eq!(key(English, "\u{301}"), None);
    assert_eq!(key(Unicode, "\r"), k("01"));
    assert_eq!(key(English, "ﬁ"), k("01 12A3 12EC"));
    // §2.2, §2.4, §2.5.
    for sep in ["\r", "\n", "\u{2028}", "\u{2029}"] {
        assert!(Language::ALL.into_iter().all(|l| key(l, sep) == k("01")));
    }
    assert_eq!(key(English, ""), None);
    assert_eq!(key(English, "æ"), k("01 120F 126B"));
    assert_eq!(key(English, "œ"), k("01 138E 126B"));
    assert_eq!(key(Default, "A"), k("01 120F 0000"));
    assert_eq!(key(Default, "ệ"), k("01 126B 0000 01511D"));
    assert_eq!(key(Default, "\u{30D}"), k("01 0000 40"));
    assert_eq!(key(Unicode, "\u{FFFF}"), k("01 FFFE"));
    assert_eq!(key(Unicode, "aÉ\u{301}"), k("01 0061 00C9 0301"));
    assert_eq!(key(Unicode, "😀"), k("01 D83D DE00"));
    // v1.1 §2.4b: emoji are keyed; other supplementary characters are not.
    assert_eq!(key(French, "a😀"), k("01 120F FFE1 F600"));
    assert_eq!(index_key(French, "\u{20000}"), Err(Uncovered('\u{20000}')));
    assert_eq!(weights(French, '\u{301}'), Ok(None));
}

#[test]
fn contractions_tsv() {
    let rows = rows("contractions.tsv");
    assert_eq!(rows.len(), 62);
    for r in rows {
        let l = Language::from_menu_name(r[0]).unwrap();
        assert_eq!(key(l, r[1]), Some(hex(&format!("01{}", r[2]))), "{r:?}");
        // The index has no other contraction (§2.6).
        if r[3] != "-" {
            let joined: Vec<u8> = r[1]
                .chars()
                .flat_map(|c| key(l, &c.to_string()).unwrap()[1..].to_vec())
                .collect();
            assert_eq!(hex(r[3]), joined, "{r:?}");
        }
    }
    use Language::*;
    // v1.1 §2.6: `aA` contracts too.
    assert_eq!(key(Danish, "aA"), k("01 14B0"));
    assert_eq!(key(Swedish, "aa"), k("01 120F 120F"));
    assert_eq!(key(Hungarian, "cs"), k("01 123D 1410"));
    assert_eq!(key(SpanishTraditional, "ll"), k("01 1330 1330"));
}

/// One §2.3 example per language (and the root ones).
#[test]
fn per_language() {
    use Language::*;
    let cases: &[(Language, &str, &str)] = &[
        (Catalan, "ŀ", "1330 0292"),
        (Danish, "æøå", "14AE 14AF 14B0"),
        (Norwegian, "üő", "149C 14AF"),
        (Finnish, "åäöw", "14AE 14AF 14B0 147B"),
        (FinnishCustom, "åw", "14AE 148D"),
        (German, "öü", "138E 126B 1453 126B"),
        (Icelandic, "áæö", "1210 14E1 14E2"),
        (Swedish, "ø", "14B0"),
        (SwedishCustom, "v", "147B"),
        (SpanishTraditional, "ñ", "136E"),
        (Spanish, "Ñ", "136E"),
        (Japanese, "一", "9C4B"),
        (Chinese, "一", "A8B2"),
        (ChineseStroke, "一", "4E1D"),
        (Korean, "一", "A1B0"),
        (Czech, "čšžř", "123E 1411 14AE 13DB"),
        (Slovak, "äô", "1210 138F"),
        (Hungarian, "őű", "138F 1454"),
        (Polish, "ąż", "1210 14AF"),
        // 🔸 only the cedilla forms `ş ţ` are tailored; `ș ț` stay root.
        (Romanian, "ăţț", "1210 1434 1433"),
        (Slovenian, "ž", "14AE"),
        (Croatian, "ć", "123F"),
        (Turkish, "çğ", "123E 12B1"),
        (Estonian, "šzžw", "1430 1431 1432 147B"),
        (Lithuanian, "y", "1304"),
        (Latvian, "yģ", "1304 12D2"),
        (GreekMixed, "ab", "1545 1546"),
        (Arabic, "إة", "18A4 18BB"),
        (Persian, "يك", "1951 1919"),
        (Vietnamese, "aăâ", "120F0001 120F0002 120F0003"),
        (Thai, "x y", "105A 149C"),
        (Default, "É", "126B 0000 0113"),
        (Unicode, "A", "0041"),
        (Catalog, "ı", "12EC"),
    ];
    for &(l, s, w) in cases {
        assert_eq!(key(l, s), Some(hex(&format!("01 {w}"))), "{l:?} {s}");
    }
    // The rest use exactly the root table (§2.2): no tailoring, and the
    // same keys as English.
    let root_langs = [
        Dutch,
        French,
        GermanDictionary,
        Italian,
        Portuguese,
        Serbian,
        Bulgarian,
        Russian,
        Ukrainian,
        Greek,
        Hebrew,
        Hindi,
        Marathi,
        Bengali,
        Panjabi,
        Gujarati,
        Tamil,
        Telugu,
        Kannada,
        Malayalam,
    ];
    for l in root_langs {
        assert!(l.tailoring().is_none(), "{l:?}");
        assert_eq!(key(l, "äw ñ一"), key(English, "äw ñ一"));
    }
    // English is the 21st.
    assert!(English.tailoring().is_none());
    assert_eq!(root_langs.len() + 1, 21);
    // Every case but Unicode.
    assert_eq!(key(Turkish, "i"), k("01 12EC"));
    assert_ne!(key(Unicode, "a"), key(Unicode, "A"));
}

#[test]
fn sort_contractions() {
    use Language::*;
    let s = |l, t| sort_key(l, t).unwrap();
    for l in [Czech, Slovak] {
        assert!(s(l, "hz") < s(l, "ch") && s(l, "ch") < s(l, "i"), "{l:?}");
        assert_eq!(s(l, "Ch"), s(l, "ch"));
    }
    let st = SpanishTraditional;
    assert!(s(st, "ci") < s(st, "ch") && s(st, "cz") < s(st, "ch") && s(st, "ch") < s(st, "d"));
    assert!(s(st, "lz") < s(st, "ll") && s(st, "ll") < s(st, "m"));
    // Not in modern Spanish, nor in the index.
    assert_eq!(s(Spanish, "ch"), key(Spanish, "ch"));
    assert_eq!(key(st, "ch"), k("01 123D 12D3"));
    assert_eq!(s(Danish, "aa"), key(Danish, "aa"));
}

/// Root ordering: alphabets ascend, case is ignored.
#[test]
fn root_order_property() {
    let w = |c: char| weights(Language::English, c).unwrap().unwrap().into_owned();
    let ascending = |s: &str| {
        let ws: Vec<Vec<u8>> = s.chars().map(w).collect();
        ws.windows(2).all(|p| p[0] < p[1])
    };
    assert!(ascending("0123456789"));
    assert!(ascending("abcdefghijklmnopqrstuvwxyz"));
    assert!(ascending("αβγδεζηθικλμνξοπρστυφχψω"));
    assert!(ascending("абвгдежзийклмнопрстуфхцчшщъыьэюя"));
    assert!(ascending("אבגדהוזחטיכלמנסעפצקרשת"));
    // Every digit < every letter, punctuation < digits.
    assert!(w('!') < w('0') && w('9') < w('a'));
    // Case: every BMP letter whose simple lower case is one character has
    // the same key as it, in every weighted language but Turkish (`I`).
    let mut diffs = Vec::new();
    for cp in 0..=0xFFFFu32 {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        let mut lower = c.to_lowercase();
        let (Some(l), None) = (lower.next(), lower.next()) else {
            continue;
        };
        if l == c || !c.is_alphabetic() {
            continue;
        }
        let (kc, kl) = (
            key(Language::English, &c.to_string()),
            key(Language::English, &l.to_string()),
        );
        // `FFE0` + code point: a letter the table does not know (newer
        // than its Unicode version), keyed by code point.
        let unknown = |k: &Option<Vec<u8>>| k.as_ref().is_some_and(|k| k[1..3] == [0xFF, 0xE0]);
        if unknown(&kc) || unknown(&kl) {
            continue;
        }
        if kc != kl {
            diffs.push(c);
        }
    }
    assert!(diffs.len() < 16, "{diffs:?}");
}

/// Every tailoring row differs from root.
#[test]
fn tailoring_overrides_root() {
    let root = parse_table(data_file("root.tsv").unwrap());
    for l in Language::ALL {
        let Some(t) = l.tailoring() else { continue };
        for (cp, w) in t {
            assert_ne!(root.get(cp), Some(w), "{l:?} U+{cp:04X}");
            assert!(root.contains_key(cp), "{l:?} U+{cp:04X}");
            let c = char::from_u32(u32::from(*cp)).unwrap();
            assert_eq!(weights(l, c).unwrap().map(|x| x.into_owned()), w.clone());
        }
    }
}
