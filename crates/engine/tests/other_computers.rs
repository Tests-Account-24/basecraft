//! A value typed, shown, found and sorted on computers of several regional
//! formats is the same value in the file (LOC-01 §2.4, §3.4). Alone in its
//! file: the system locale is one for the process.

#![allow(clippy::unwrap_used)]

use calc::functions::set_use_system_formats;
use engine::format::{apply_stored, elements};
use engine::{Database, Order, Request};
use fmlocale::{DateOrder as O, LocaleElements, WindowsSettings};
use fmp12::formats::Format;
use fmp12::schema::{DataType, DateOrder, Locale};
use fmp12::schema_edit::FieldSpec;

/// A computer's formats: language, dates, times, decimal, thousands.
fn computer(name: &str, date: &str, time: &str, seps: [&str; 2]) -> &'static LocaleElements {
    let l = fmlocale::from_windows(&WindowsSettings {
        locale_name: name.into(),
        short_date: date.into(),
        time_format: time.into(),
        am_symbol: "AM".into(),
        pm_symbol: "PM".into(),
        decimal: seps[0].into(),
        thousand: seps[1].into(),
        list: ";".into(),
        currency: "€".into(),
        currency_leading: false,
        measure: 0,
    });
    Box::leak(Box::new(l.unwrap()))
}

#[test]
fn values_are_the_same_on_every_computer() {
    let computers = [
        fmlocale::fr_fr(),
        fmlocale::en_us(),
        fmlocale::de_de(),
        fmlocale::ja_jp(),
        fmlocale::fr_custom(),
        computer("en-GB", "dd/MM/yyyy", "HH:mm:ss", [".", ","]),
        computer("en-NL", "dd-MM-yyyy", "HH:mm:ss", [",", "."]),
        computer("en-DK", "dd/MM/yyyy", "HH.mm.ss", [",", "."]),
        // Finland: the same separator in dates and times.
        computer("en-FI", "d.M.yyyy", "H.mm.ss", [",", "\u{A0}"]),
        computer("en-CA", "yyyy/M/d", "h:mm:ss tt", [".", " "]),
    ];
    let french = Locale {
        language: 24,
        date_order: DateOrder::Dmy,
        decimal: ',',
        thousands: '\u{202F}',
        list_separator: ';',
        am: String::new(),
        pm: String::new(),
        ..Locale::default()
    };
    let bytes = fmp12::schema_edit::new_file("T").unwrap();
    let mut file = fmp12::File::from_bytes(bytes).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let types = [
        DataType::Date,
        DataType::Time,
        DataType::Timestamp,
        DataType::Number,
    ];
    let f = types.map(|ty| {
        let spec = FieldSpec::new(&format!("{ty:?}"), ty);
        db.add_field(&mut file, t, &spec).unwrap()
    });
    let day = |m, d| calc::value::day_number(2026, m, d);
    // In increasing order.
    let days = [day(3, 4), day(4, 3), day(12, 25)];
    let secs = [4 * 3600 + 5 * 60 + 6, 13 * 3600 + 4 * 60 + 5, 23 * 3600];
    let numbers = ["1.5", "15", "1234.5"];
    let value = |k: usize, i: usize| {
        let s = calc::num::int(secs[i]);
        match k {
            0 => calc::Value::Date(days[i]),
            1 => calc::Value::Time(s),
            2 => calc::Value::Timestamp(calc::value::make_ts(days[i], &s)),
            _ => calc::Value::Number(calc::num::parse(numbers[i]).unwrap()),
        }
    };
    for locale in [Locale::default(), french] {
        db.locale = locale;
        for sys in computers {
            fmlocale::set_system_locale(sys);
            set_use_system_formats(true);
            let who = format!(
                "{:?} {:?} in {:?}",
                sys.iso_lang_code, sys.date_order, db.locale.language
            );
            // LOC-01 §2.7: such a computer reads no time.
            let no_times = sys.time_sep == sys.decimal_sep;
            for (k, field) in f.into_iter().enumerate() {
                let mut found = Vec::new();
                for i in [2, 0, 1] {
                    let stored = engine::stored_text(&value(k, i), &db.locale);
                    let r = db.new_record(t).unwrap();
                    db.set_values(t, r, &[(field, stored.clone())]);
                    found.push(r);
                    let v = db.value(t, r, field);
                    assert_eq!(v.plain_ref(), &value(k, i), "{who}: {stored}");
                    // Shown, then typed as shown.
                    let shown = apply_stored(
                        &Format::new_default(),
                        &v,
                        DataType::Text,
                        Some(&stored),
                        &db.locale,
                    )
                    .map_or(stored.clone(), |x| x.0);
                    if !(no_times && matches!(k, 1 | 2)) {
                        let typed = db.entered_text(t, field, &shown).unwrap();
                        db.set_values(t, r, &[(field, typed.clone())]);
                        let v = db.value(t, r, field);
                        assert_eq!(v.plain_ref(), &value(k, i), "{who}: {shown} → {typed}");
                    }
                }
                let was = found.clone();
                engine::sort(&db, t, &mut found, &[(field, Order::Ascending)]);
                assert_eq!(found, [was[1], was[2], was[0]], "{who}: sort {k}");
                let criterion = db.typed_text(&db.value(t, was[1], field));
                let one = Request {
                    criteria: vec![(field, criterion.clone())],
                    omit: false,
                };
                let hits = engine::find(&db, t, &[one]).unwrap();
                assert_eq!(hits, [was[1]], "{who}: find {criterion}");
                db.delete_records(t, &was);
            }
        }
    }
    // « System short date »: the reader's own order.
    let mut short = Format::new_default();
    short.fmt.date = cal01::display::DateFormat::SystemShort;
    let d = calc::Value::Date(days[0]);
    for (sys, want) in [(1, "3/4/2026"), (0, "04/03/2026"), (3, "2026/03/04")] {
        fmlocale::set_system_locale(computers[sys]);
        let s = apply_stored(&short, &d, DataType::Date, None, &db.locale)
            .unwrap()
            .0;
        assert_eq!(s, want);
    }
    // A computer whose formats are not known never decides of a decimal
    // separator (LOC-01 §2.9): the file's own.
    db.locale = Locale::default();
    calc::functions::set_computer_locale(None);
    calc::functions::follow_file_locale(elements(&db.locale));
    assert_eq!(fmlocale::system_locale().date_order, O::Ymd);
    assert_eq!(db.entered_text(t, f[3], "1.5").as_deref(), Ok("1.5"));
    // Year first, or the file's own order: both show as 2026-03-04.
    for typed in ["2026-03-04", "3/4/2026"] {
        assert_eq!(db.entered_text(t, f[0], typed).as_deref(), Ok("3/4/2026"));
    }
}
