//! LOC-01 element and JSON vectors (§2.8, §2.9, §3.1, §3.6). The TSV and
//! text files are generated from the spec by `extract_loc01.py`.

use fmlocale::{
    LocaleElements, WindowsSettings, de_de, en_us, fr_custom, fr_fr, from_windows, ja_jp,
};

fn presets() -> [(&'static str, &'static LocaleElements); 5] {
    [
        ("fr-FR", fr_fr()),
        ("en-US", en_us()),
        ("de-DE", de_de()),
        ("ja-JP", ja_jp()),
        ("fr-custom", fr_custom()),
    ]
}

/// §3.1: 46 paths × 5 files. `Misc.Active` is false in every file.
#[test]
fn elements_3_1() {
    let tsv = include_str!("loc01_elements.tsv");
    let (mut passed, mut failed) = (0, Vec::new());
    for (col, (file, el)) in presets().iter().enumerate() {
        let flat = el.flatten(false);
        let mut seen = 0;
        for line in tsv.lines().skip(1) {
            let cols: Vec<&str> = line.split('\t').collect();
            let (path, want) = (cols[0], cols[col + 1]);
            let got = flat
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, v)| v.as_str());
            let ok = match (want, got) {
                ("—", None) => true,
                (w, Some(g)) => w == g,
                _ => false,
            };
            if got.is_some() {
                seen += 1;
            }
            if ok {
                passed += 1;
            } else {
                failed.push(format!("{file} {path}: got {got:?}, want {want}"));
            }
        }
        // No path outside the §3.1 table.
        assert_eq!(seen, flat.len(), "{file}: extra paths");
    }
    println!("§3.1: {passed} passed, {} failed", failed.len());
    assert!(failed.is_empty(), "{failed:#?}");
}

/// §3.6 JT-en and JT-ja, character for character. JT-en was read with
/// `Misc.Active` true, JT-ja with false.
#[test]
fn json_text_3_6() {
    assert_eq!(en_us().to_json(true), include_str!("jt-en.txt"));
    assert_eq!(ja_jp().to_json(false), include_str!("jt-ja.txt"));
}

/// §2.8 lengths of the five texts (characters, CR, tabs). The en-US
/// length matches JT-en, read with `Misc.Active` true (that file was in
/// state 0 after the ST vectors); the others with false.
#[test]
fn json_lengths_2_8() {
    let tsv = include_str!("loc01_lengths.tsv");
    for (line, (file, el)) in tsv.lines().skip(1).zip(presets()) {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols[0], file);
        let j = el.to_json(file == "en-US");
        let got = [
            j.chars().count(),
            j.matches('\r').count(),
            j.matches('\t').count(),
        ];
        let want: Vec<usize> = cols[1..].iter().filter_map(|c| c.parse().ok()).collect();
        assert_eq!(got.to_vec(), want, "{file}");
        assert!(!j.contains('\n') && j.ends_with('}'));
    }
}

/// §2.9: the observed Windows settings of each trial map to the file.
#[test]
fn windows_mapping_2_9() {
    let w = |name: &str, date: &str, time: &str, ampm: (&str, &str), num: (&str, &str, &str)| {
        let (cur, lead, measure) = match name {
            "en-US" => ("$", true, 1),
            "ja-JP" => ("¥", true, 0),
            _ => ("€", false, 0),
        };
        WindowsSettings {
            locale_name: name.into(),
            short_date: date.into(),
            time_format: time.into(),
            am_symbol: ampm.0.into(),
            pm_symbol: ampm.1.into(),
            decimal: num.0.into(),
            thousand: num.1.into(),
            list: num.2.into(),
            currency: cur.into(),
            currency_leading: lead,
            measure,
        }
    };
    let none = ("", "");
    let cases = [
        (
            w(
                "fr-FR",
                "dd/MM/yyyy",
                "HH:mm:ss",
                none,
                (",", "\u{202F}", ";"),
            ),
            fr_fr(),
        ),
        (
            w(
                "en-US",
                "M/d/yyyy",
                "h:mm:ss tt",
                ("AM", "PM"),
                (".", ",", ","),
            ),
            en_us(),
        ),
        (
            w("de-DE", "dd.MM.yyyy", "HH:mm:ss", none, (",", ".", ";")),
            de_de(),
        ),
        (
            w(
                "ja-JP",
                "yyyy/MM/dd",
                "H:mm:ss",
                ("午前", "午後"),
                (".", ",", ","),
            ),
            ja_jp(),
        ),
        (
            w("fr-FR", "yyyy-MM-dd", "HH.mm.ss", none, (".", "'", ",")),
            fr_custom(),
        ),
    ];
    for (settings, want) in cases {
        assert_eq!(from_windows(&settings).as_ref(), Some(want), "{settings:?}");
    }
}

/// §2.5: `LocaleID.Name` is in the application's language.
#[test]
fn locale_name_in_the_application_language() {
    let fr = fmlocale::fr_fr();
    assert_eq!(fr.named_in("French"), *fr);
    let en = fr.named_in("English");
    assert_eq!(en.name, fr.id_str);
    assert_ne!(en.name, fr.name);
}
