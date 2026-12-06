//! LAY-03 v1.5 §2.11: the file's locale data (key `02 0D`), read from
//! values built with the spec's German, English, French and Japanese
//! quarters and long-date separators, and from a file made by FileMaker
//! (`blank.fmp12`, French). Shown through `cal01::display` with the
//! file's settings (V42, V43, V46).
#![allow(clippy::unwrap_used)]

use cal01::display::{DateFormat as D, FieldFormat, display};
use fmlocale::LocaleElements;
use fmstore::locale_data::{LocaleData, read};
use fmstore::text::encode_text;

/// A header of small values (some of them look like length-prefixed
/// texts), then `texts`, each a length byte and its stored bytes.
fn value(texts: &[&str]) -> Vec<u8> {
    let mut v = vec![
        0, 0, 0, 0x18, 0, 0xF3, 0x3B, 0x20, 0x2F, 0, 0x3A, 2, 1, 3, 1, 0x5C,
    ];
    v.extend([1, 0x71, 1, 0x77]);
    for t in texts {
        let b = encode_text(t);
        v.push(u8::try_from(b.len()).unwrap());
        v.extend(b);
    }
    v
}

/// The texts of a file of language `base`, with the spec's quarters and
/// separators, AM and PM first when given.
fn file(
    base: &LocaleElements,
    ampm: &[&str],
    quarters: [&str; 4],
    q_ab: [&str; 4],
    seps: [&str; 5],
) -> Vec<u8> {
    let mut t: Vec<&str> = ampm.to_vec();
    for names in [
        &base.day_names[..],
        &base.day_abbrevs,
        &base.month_names,
        &base.month_abbrevs,
    ] {
        t.extend(names.iter().map(String::as_str));
    }
    t.extend(quarters);
    t.extend(q_ab);
    t.extend(seps);
    value(&t)
}

fn de() -> Vec<u8> {
    file(
        fmlocale::de_de(),
        &[],
        ["1. Quartal", "2. Quartal", "3. Quartal", "4. Quartal"],
        ["Q1", "Q2", "Q3", "Q4"],
        ["", ", ", ". ", " ", ""],
    )
}

fn en() -> Vec<u8> {
    file(
        fmlocale::en_us(),
        &["AM", "PM"],
        ["1st Quarter", "2nd Quarter", "3rd Quarter", "4th Quarter"],
        ["Q1", "Q2", "Q3", "Q4"],
        ["", ", ", " ", ", ", ""],
    )
}

fn ja() -> Vec<u8> {
    file(
        fmlocale::ja_jp(),
        &["午前", "午後"],
        ["1st Quarter", "2nd Quarter", "3rd Quarter", "4th Quarter"],
        ["Q1", "Q2", "Q3", "Q4"],
        ["", "年", "月", "日", ""],
    )
}

#[test]
fn decode_the_four_files() {
    let d = LocaleData::decode(&de()).unwrap();
    assert_eq!(d.day_abbrevs[3], "Mi");
    assert_eq!(d.day_names[3], "Mittwoch");
    assert_eq!(d.month_abbrevs[10], "Nov");
    assert_eq!(d.quarter_names[3], "4. Quartal");
    assert_eq!(d.quarter_abbrevs[0], "Q1");
    assert_eq!(
        d.long_date_seps,
        ["", ", ", ". ", " ", ""].map(String::from)
    );

    let e = LocaleData::decode(&en()).unwrap();
    assert_eq!(e.day_names[0], "Sunday");
    assert_eq!(e.quarter_names[0], "1st Quarter");
    assert_eq!(
        e.long_date_seps,
        ["", ", ", " ", ", ", ""].map(String::from)
    );

    let j = LocaleData::decode(&ja()).unwrap();
    assert_eq!(j.month_names[0], "1月");
    assert_eq!(j.month_names[11], "12月");
    assert_eq!(
        j.long_date_seps,
        ["", "年", "月", "日", ""].map(String::from)
    );

    assert_eq!(LocaleData::decode(&[0, 1, 2]), None);
}

/// The French block, in a file made by FileMaker (§2.11, the French row).
#[test]
fn read_a_french_file() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../fmp12/assets/blank.fmp12");
    let f = read(&std::fs::read(path).unwrap()).unwrap().unwrap();
    assert_eq!(f.quarter_names[0], "1er trimestre");
    assert_eq!(f.quarter_names[1], "2ème trimestre");
    assert_eq!(f.quarter_abbrevs[0], "T1");
    assert_eq!(f.long_date_seps, ["", " ", " ", " ", ""].map(String::from));
    assert_eq!(f.day_names[3], "mercredi");
    assert_eq!(f.month_abbrevs[10], "nov.");
    assert_eq!(f.apply(fmlocale::fr_fr()), *fmlocale::fr_fr());
}

/// The file's data replaces the names, quarters and separators of its
/// language preset, and display uses them under the file's settings.
#[test]
fn display_with_the_file_data() {
    // A German file whose stored quarters differ from the preset's.
    let mut t = de();
    let q = encode_text("4. Quartal");
    let at = t.windows(q.len()).position(|w| w == q).unwrap();
    t.splice(at..at + q.len(), encode_text("4. QUARTAL"));
    let data = LocaleData::decode(&t).unwrap();
    let file: &'static LocaleElements = Box::leak(Box::new(data.apply(fmlocale::de_de())));
    let fr = fmlocale::fr_fr();
    let show = |date: D, use_system| {
        let f = FieldFormat {
            date,
            ..FieldFormat::default()
        };
        display("25.11.2020", "Date", &f, 2026, file, fr, use_system)
    };
    assert_eq!(show(D::AbbrevMonth, false), "25. Nov ");
    assert_eq!(show(D::LongMonth, false), "25. November ");
    assert_eq!(show(D::AbbrevWeekday, false), "Mi, 25. Nov Mi");
    assert_eq!(
        show(D::LongWeekday, false),
        "Mittwoch, 25. November Mittwoch"
    );
    assert_eq!(show(D::AbbrevWeekday, true), "mer. 25 nov. 2020");
    let mut q = FieldFormat {
        date: D::Custom,
        ..FieldFormat::default()
    };
    q.date_opts.elements = [9, 10, 0, 0];
    q.date_opts.separators = ["", " ", "", "", ""].map(String::from);
    assert_eq!(
        display("25.11.2020", "Date", &q, 2026, file, fr, false),
        "Q4 4. QUARTAL"
    );
}
