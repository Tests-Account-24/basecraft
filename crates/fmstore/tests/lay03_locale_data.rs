//! LAY-03 v1.5–v1.9 §2.11: the file's locale data (key `02 0D`), read
//! from values built with the spec's layout (a 29-byte header, then 57
//! texts whose length bytes count characters) and German, English, French
//! and Japanese quarters and long-date separators, and from a file made by
//! FileMaker (`blank.fmp12`, French). Shown through `cal01::display` with
//! the file's settings (V42, V43, V46).
#![allow(clippy::unwrap_used)]

use cal01::display::{DateFormat as D, FieldFormat, display};
use fmlocale::LocaleElements;
use fmstore::locale_data::{DateOrderByte, LocaleData, read};
use fmstore::text::encode_text;

/// A 29-byte header as §2.11's table gives it (v1.8–v1.9): the 4-byte
/// number, byte 5 the time flags, 2-byte characters from byte 9 (list
/// separator, quotes, thousands, decimal, date and time separators), byte
/// 24 the date order, bytes 25–28 the long-date elements of the starter
/// files (LOC-D1 R5): German and Japanese repeat the first one.
fn header(
    n: u8,
    flags: u8,
    list: char,
    thousands: char,
    decimal: char,
    date: char,
    order: u8,
) -> Vec<u8> {
    let mut v = vec![0, 0, 0, n, 0, flags, 0x80, 0, 0];
    for c in [list, '“', '”', thousands, decimal, date, ':'] {
        v.extend(u16::try_from(u32::from(c)).unwrap().to_be_bytes());
    }
    v.extend([2, order]);
    v.extend(match n {
        0x15 => [3, 6, 1, 8],
        0x19 => [3, 1, 6, 3],
        0x1F => [8, 4, 1, 8],
        _ => [3, 1, 6, 8],
    });
    assert_eq!(v.len(), 29);
    v
}

/// `header`, then `texts`, each a length byte counting characters and
/// its stored bytes.
fn value(header: Vec<u8>, texts: &[&str]) -> Vec<u8> {
    let mut v = header;
    for t in texts {
        v.push(u8::try_from(t.chars().count()).unwrap());
        v.extend(encode_text(t));
    }
    v
}

/// The texts of a file of language `base`, with the spec's quarters and
/// separators: AM and PM (empty when not given), the third text, the
/// currency symbol, `+`, `-`, then the 51 names and separators.
fn file(
    header: Vec<u8>,
    base: &LocaleElements,
    ampm: &[&str],
    quarters: [&str; 4],
    q_ab: [&str; 4],
    seps: [&str; 5],
) -> Vec<u8> {
    let (am, pm) = match ampm {
        [a, p] => (*a, *p),
        _ => ("", ""),
    };
    let mut t: Vec<&str> = vec![am, pm, "", &base.currency_symbol, "+", "-"];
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
    value(header, &t)
}

fn de() -> Vec<u8> {
    file(
        header(0x19, 0xF3, ';', '.', ',', '.', 1),
        fmlocale::de_de(),
        &[],
        ["1. Quartal", "2. Quartal", "3. Quartal", "4. Quartal"],
        ["Q1", "Q2", "Q3", "Q4"],
        ["", ", ", ". ", " ", ""],
    )
}

fn en() -> Vec<u8> {
    en_with(0x0A)
}

/// The English file with header byte 5 = `flags`.
fn en_with(flags: u8) -> Vec<u8> {
    file(
        header(0x15, flags, ',', ',', '.', '/', 0),
        fmlocale::en_us(),
        &[" AM", " PM"],
        ["1st Quarter", "2nd Quarter", "3rd Quarter", "4th Quarter"],
        ["Q1", "Q2", "Q3", "Q4"],
        ["", ", ", " ", ", ", ""],
    )
}

fn ja() -> Vec<u8> {
    file(
        header(0x1F, 0x73, ',', ',', '.', '/', 2),
        fmlocale::ja_jp(),
        &[" 午前", " 午後"],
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
    assert_eq!((j.am.as_str(), j.pm.as_str()), (" 午前", " 午後"));
    assert_eq!(j.currency_symbol, "¥");
    let starter = LocaleElements {
        format_order: ["YYYY#", "M#", "D#", "YYYY#"],
        ..fmlocale::ja_jp().clone()
    };
    assert_eq!(j.apply(fmlocale::ja_jp()), starter);
    assert_eq!((e.am.as_str(), e.currency_symbol.as_str()), (" AM", "$"));
    assert_eq!((d.am.as_str(), d.currency_symbol.as_str()), ("", "€"));

    assert_eq!(LocaleData::decode(&[0, 1, 2]), None);
    // A text past the end, or bytes left after the 57th: not the block.
    let v = ja();
    assert_eq!(LocaleData::decode(&v[..v.len() - 1]), None);
    assert_eq!(LocaleData::decode(&[&v[..], &[0]].concat()), None);
}

/// v1.6: a length byte counts characters: `日曜日` has length 3 and takes
/// 7 bytes, `年` length 1 and 3 bytes.
#[test]
fn length_counts_characters() {
    for (t, n, bytes) in [("日曜日", 3, 7), ("年", 1, 3)] {
        let b = encode_text(t);
        assert_eq!(b.len(), bytes);
        let mut tail = b.clone();
        tail.extend(encode_text("x"));
        assert_eq!(
            fmstore::text::decode_text_chars(&tail, n).unwrap(),
            (t.to_string(), bytes)
        );
    }
    let v = ja();
    let at = v
        .windows(7)
        .position(|w| w == encode_text("日曜日"))
        .unwrap();
    assert_eq!(v[at - 1], 3);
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
    // v1.8 header: `F3`, `;`, `“ ”`, U+202F, `,`, `/`, `:`, day-month-year.
    assert_eq!(f.time_flags, 0xF3);
    assert_eq!(
        [
            f.list_sep,
            f.quote_lead,
            f.quote_trail,
            f.thousands_sep,
            f.decimal_sep,
            f.date_sep,
            f.time_sep
        ],
        [';', '“', '”', '\u{202F}', ',', '/', ':']
    );
    assert_eq!(f.date_order, DateOrderByte::Order(fmlocale::DateOrder::Dmy));
}

/// The locale of a value `v` built on `base`.
fn locale(v: &[u8], base: &LocaleElements) -> &'static LocaleElements {
    Box::leak(Box::new(LocaleData::decode(v).unwrap().apply(base)))
}

/// A timestamp text read and written again in `el`'s form: how a
/// calculation result is produced under the file's settings (the Data
/// Viewer of V51–V52).
fn produced(el: &'static LocaleElements, text: &str) -> String {
    let ctx = cal15::Ctx {
        locale: el,
        current_year: 2026,
    };
    cal15::text::format_timestamp(cal15::text::parse_timestamp(text, &ctx).unwrap(), el)
}

/// LAY-03 v1.9–v1.10 §2.11 (V51–V52): header byte 5 `08` makes the
/// file's own time form 12-hour (with its AM/PM texts), `20` pads the
/// month, `40` the day; `10`, `01`, `02` change nothing. V51 clarified
/// (v1.10): under `2A` the parsed `6/12/2026 15:04:05` (12 June, M-D-Y)
/// is `06/12/2026 3:04:05 PM` and the current timestamp (6 December)
/// stays `12/6/2026 …`; under `4A` 6 December is `12/06/2026 …` and 12
/// June stays `6/12/2026 …`.
#[test]
fn header_time_flags() {
    let en = fmlocale::en_us();
    for (flags, june, dec) in [
        (0x0A, "6/12/2026 3:04:05 PM", "12/6/2026 2:03:51 AM"),
        (0x1A, "6/12/2026 3:04:05 PM", "12/6/2026 2:03:51 AM"),
        (0x0B, "6/12/2026 3:04:05 PM", "12/6/2026 2:03:51 AM"),
        (0x2A, "06/12/2026 3:04:05 PM", "12/6/2026 2:03:51 AM"),
        (0x4A, "6/12/2026 3:04:05 PM", "12/06/2026 2:03:51 AM"),
        (0x02, "6/12/2026 15:04:05", "12/6/2026 2:03:51"),
    ] {
        let el = locale(&en_with(flags), en);
        assert_eq!(produced(el, "6/12/2026 15:04:05"), june, "{flags:02X}");
        assert_eq!(produced(el, "12/6/2026 2:03:51"), dec, "{flags:02X}");
    }
    // V51 `73` (the Japanese flags) in the English file: no marker.
    assert!(!produced(locale(&en_with(0x73), en), "12/6/2026 2:03:51").ends_with('M'));
    // V52: the French file, `F3` then `FB`: 12 hours with no marker.
    let fr = fmlocale::fr_fr();
    let fr_file = |flags| {
        file(
            header(0x18, flags, ';', '\u{202F}', ',', '/', 1),
            fr,
            &[],
            [
                "1er trimestre",
                "2ème trimestre",
                "3ème trimestre",
                "4ème trimestre",
            ],
            ["T1", "T2", "T3", "T4"],
            ["", " ", " ", " ", ""],
        )
    };
    assert_eq!(
        produced(locale(&fr_file(0xF3), fr), "06/12/2026 15:04:05"),
        "06/12/2026 15:04:05"
    );
    assert_eq!(
        produced(locale(&fr_file(0xFB), fr), "06/12/2026 15:04:05"),
        "06/12/2026 03:04:05"
    );
    // The date order (byte 24) and separators reach the locale.
    let ja = LocaleData::decode(&ja()).unwrap().apply(fmlocale::ja_jp());
    assert_eq!(ja.date_order, fmlocale::DateOrder::Ymd);
    assert!(!ja.twelve_hour && ja.pad_day && ja.pad_month);
    let de = LocaleData::decode(&de()).unwrap().apply(fmlocale::de_de());
    assert_eq!(
        (de.date_sep, de.decimal_sep, de.thousands_sep.as_str()),
        ('.', ',', ".")
    );
}

/// LAY-03 v1.10 §2.11 (V53, V56): the record keeps a timestamp as text in
/// the form it was produced, and « as entered » under the file's settings
/// shows that text: after the 12-hour bit is cleared (`02`), the old
/// record still shows ` AM`, a new one has no marker. Under the system's
/// settings the value is shown in the system's form (V49).
#[test]
fn as_entered_shows_the_stored_text() {
    use cal01::display::{TimeFormat, TimeStyle};
    let el = locale(&en_with(0x02), fmlocale::en_us());
    let f = FieldFormat {
        date: D::AsEntered,
        time: TimeFormat {
            style: TimeStyle::AsEntered,
            ..TimeFormat::default()
        },
        ..FieldFormat::default()
    };
    let show = |stored, use_system| {
        display(
            stored,
            "Timestamp",
            &f,
            2026,
            el,
            fmlocale::fr_fr(),
            use_system,
        )
    };
    assert_eq!(show("12/6/2026 2:03:51 AM", false), "12/6/2026 2:03:51 AM");
    assert_eq!(show("12/6/2026 7:07:17", false), "12/6/2026 7:07:17");
    assert_eq!(produced(el, "12/6/2026 7:07:17"), "12/6/2026 7:07:17");
    assert_eq!(show("12/6/2026 2:03:51 AM", true), "06/12/2026 02:03:51");
    // A date « as entered » too.
    let date = FieldFormat {
        date: D::AsEntered,
        ..FieldFormat::default()
    };
    assert_eq!(
        display(
            "12/6/2026",
            "Date",
            &date,
            2026,
            el,
            fmlocale::fr_fr(),
            false
        ),
        "12/6/2026"
    );
}

/// LAY-03 v1.10 §2.11 (V54, V55): byte 4 has no visible role; byte 24 is
/// the date order: 0 M-D-Y, 1 D-M-Y, 2 Y-M-D (where `1/2/2003` does not
/// parse), 3 and 4 as 0, 5 refused at open, 6 to 255 no dates (v1.11).
#[test]
fn header_date_order() {
    use DateOrderByte::{NoDates, Order, Refused};
    use fmlocale::DateOrder::{Dmy, Mdy, Ymd};
    for (b, want) in [
        (0, Order(Mdy)),
        (1, Order(Dmy)),
        (2, Order(Ymd)),
        (3, Order(Mdy)),
        (4, Order(Mdy)),
        (5, Refused),
        (6, NoDates),
        (255, NoDates),
        // v1.11 V61: 7, 8, 16, 64, 128 and 254 as 6.
        (7, NoDates),
        (8, NoDates),
        (16, NoDates),
        (64, NoDates),
        (128, NoDates),
        (254, NoDates),
    ] {
        assert_eq!(DateOrderByte::decode(b), want, "{b}");
    }
    // V55: the current date and `Date ( 2 ; 1 ; 2003 )` under 0 to 4.
    let en_el = fmlocale::en_us();
    let mut v = en();
    for (order, dec6, feb1) in [
        (0, "12/6/2026", "2/1/2003"),
        (1, "6/12/2026", "1/2/2003"),
        (2, "2026/12/6", "2003/2/1"),
        (3, "12/6/2026", "2/1/2003"),
        (4, "12/6/2026", "2/1/2003"),
    ] {
        v[24] = order;
        let el = locale(&v, en_el);
        let ctx = cal15::Ctx {
            locale: el,
            current_year: 2026,
        };
        let date = |y, m, d| cal15::text::format_date(cal15::cal::serial(y, m, d), None, el);
        assert_eq!(
            (date(2026, 12, 6), date(2003, 2, 1)),
            (dec6.into(), feb1.into()),
            "{order}"
        );
        assert_eq!(
            cal15::text::parse_date("1/2/2003", &ctx).is_none(),
            order == 2,
            "{order}"
        );
    }
    // V54: byte 4 = `FF` changes nothing.
    let mut v4 = en();
    v4[4] = 0xFF;
    assert_eq!(locale(&v4, en_el), locale(&en(), en_el));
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

/// LOC-D1 R5–R7: the long date shows the elements the file holds, and a
/// computer's own long date (R12) ends with the year. What is written for
/// each language reads back, and a file of BaseCraft up to 0.1.5, with
/// the French elements in every language, keeps its language's order.
#[test]
fn the_long_date_follows_the_file() {
    let show = |el: &'static LocaleElements, date: D| {
        let f = FieldFormat {
            date,
            ..FieldFormat::default()
        };
        let stored = cal15::text::format_date(cal15::cal::serial(2020, 11, 25), None, el);
        display(&stored, "Date", &f, 2026, el, el, false)
    };
    let all = [
        D::AbbrevMonth,
        D::LongMonth,
        D::AbbrevWeekday,
        D::LongWeekday,
    ];
    let (de, ja, en) = (fmlocale::de_de(), fmlocale::ja_jp(), fmlocale::en_us());
    assert_eq!(show(de, D::LongWeekday), "Mittwoch, 25. November 2020");
    assert_eq!(show(ja, D::AbbrevWeekday), "2020年11月25日");
    assert_eq!(
        all.map(|d| show(locale(&self::ja(), ja), d)),
        [
            "2020年11月25日2020",
            "令和2年11月25日令和2",
            "2020年11月25日2020",
            "令和2年11月25日令和2"
        ]
    );
    // LOC-D1 D13: an abbreviated weekday shows in every format.
    let mut v = self::en();
    v[25..29].copy_from_slice(&[2, 1, 6, 7]);
    assert_eq!(show(locale(&v, en), D::LongMonth), "Wed, 25 November, 20");
    for el in [de, ja, en, fmlocale::fr_fr()] {
        let mut v = LocaleData::of(el).encode(21, &self::en()).unwrap();
        assert_eq!(locale(&v, el).format_order, el.format_order);
        v[25..29].copy_from_slice(&[3, 1, 6, 8]);
        assert_eq!(locale(&v, el).format_order, el.format_order);
    }
}
