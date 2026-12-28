//! LOC-01 §2.1: a new file holds the formats of the computer it is made on,
//! and what is typed anywhere is the same value everywhere. Alone in its
//! file: the computer's formats are one for the process.

#![allow(clippy::unwrap_used)]

use calc::Value;
use calc::functions::{follow_file_locale, set_computer_locale, set_use_system_formats};
use engine::{Database, Order, Request};
use fmlocale::{DateOrder as O, LocaleElements, WindowsSettings, from_tag};
use fmp12::schema::DataType;
use fmp12::schema_edit::{FieldSpec, new_file, new_file_in};

type Known = Option<&'static LocaleElements>;

/// A Windows computer: its regional settings.
fn windows(name: &str, date: &str, time: &str, seps: [&str; 3], currency: &str) -> Known {
    let (am, pm) = if time.contains("tt") {
        ("AM", "PM")
    } else {
        ("", "")
    };
    let l = fmlocale::from_windows(&WindowsSettings {
        locale_name: name.into(),
        short_date: date.into(),
        time_format: time.into(),
        am_symbol: am.into(),
        pm_symbol: pm.into(),
        decimal: seps[0].into(),
        thousand: seps[1].into(),
        list: seps[2].into(),
        currency: currency.into(),
        currency_leading: currency != "€",
        measure: u32::from(name == "en-US"),
    });
    Some(Box::leak(Box::new(l.unwrap())))
}

fn unix(tag: &str) -> Known {
    Some(Box::leak(Box::new(from_tag(tag).unwrap())))
}

fn computers() -> Vec<(&'static str, Known)> {
    vec![
        (
            "US",
            windows("en-US", "M/d/yyyy", "h:mm:ss tt", [".", ",", ","], "$"),
        ),
        (
            "UK",
            windows("en-GB", "dd/MM/yyyy", "HH:mm:ss", [".", ",", ","], "£"),
        ),
        (
            "Germany",
            windows("de-DE", "dd.MM.yyyy", "HH:mm:ss", [",", ".", ";"], "€"),
        ),
        (
            "Switzerland",
            windows("de-CH", "dd.MM.yyyy", "HH:mm:ss", [".", "’", ";"], "CHF"),
        ),
        ("France", Some(fmlocale::fr_fr())),
        ("Japan", unix("ja-JP")),
        ("en-CA", unix("en_CA.UTF-8")),
        ("en-IN", unix("en-IN")),
        ("pt-BR", unix("pt-BR")),
        ("fi-FI", unix("fi-FI")),
        ("pl-PL", unix("pl-PL")),
        ("unknown", None),
    ]
}

/// The computer's formats are one for the process: one test at a time.
fn turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// What `computer` is once it opens `db`'s file.
fn sit_at(computer: Known, db: &Database) {
    set_computer_locale(computer);
    follow_file_locale(db.file_locale());
    set_use_system_formats(db.system_formats_on_open());
}

fn load(bytes: Vec<u8>) -> (Database, fmp12::File) {
    let file = fmp12::File::from_bytes(bytes).unwrap();
    (Database::load(&file).unwrap(), file)
}

#[test]
fn a_new_file_has_the_computers_formats() {
    let _turn = turn();
    for (who, computer) in computers() {
        set_computer_locale(computer);
        let bytes = new_file("T").unwrap();
        let (mut db, mut file) = load(bytes.clone());
        let want = computer.unwrap_or(fmlocale::iso());
        let got = db.file_locale();
        let held = |l: &LocaleElements| {
            (
                (l.date_order, l.date_sep, l.pad_day, l.pad_month),
                (l.decimal_sep, l.thousands_sep.clone(), l.list_sep),
                (l.time_sep, l.twelve_hour, l.am.clone(), l.pm.clone()),
                (l.currency_symbol.clone(), l.month_names.clone(), l.id_num),
            )
        };
        assert_eq!(held(got), held(want), "{who}");
        assert_eq!(
            (&db.locale.am, &db.locale.pm),
            (&want.am, &want.pm),
            "{who}"
        );
        sit_at(computer, &db);
        assert!(!db.formats_differ(), "{who}: no Use System Formats");
        // New field objects and new fields take them.
        let n = fmp12::formats::Format::for_new_object(&db.locale.formats)
            .fmt
            .number;
        assert_eq!(
            (n.decimal_sep, n.symbol.as_str()),
            (want.decimal_sep, want.currency_symbol.as_str()),
            "{who}"
        );
        let t = db.tables[0].id;
        let f = db
            .add_field(&mut file, t, &FieldSpec::new("A", DataType::Text))
            .unwrap();
        let lang = db.table(t).unwrap().field(f).unwrap().def.options[7];
        assert_eq!(i64::from(lang), want.id_num, "{who}: index language");
        assert_eq!(fmstore::update::check_layout(&bytes).unwrap(), [], "{who}");
        // Each value is there once, in the spelling the file had.
        for k in [13u8, 134] {
            let full = [vec![2], vec![k]];
            let items = fmstore::tree::scan_items(&bytes).unwrap();
            assert_eq!(
                items.iter().filter(|(i, _)| i.full == full).count(),
                1,
                "{who}"
            );
        }
    }
    // The French one is the blank file as FileMaker made it.
    let block = |el| {
        let b = new_file_in("Blank", el).unwrap();
        [13, 134].map(|k| fmstore::tree::lookup(&b, &[vec![2]], &[k]).unwrap())
    };
    let blank = include_bytes!("../../fmp12/assets/blank.fmp12");
    let made = [13, 134].map(|k| fmstore::tree::lookup(blank, &[vec![2]], &[k]).unwrap());
    assert_eq!(block(fmlocale::fr_fr()), made);
    set_computer_locale(Some(fmlocale::fr_fr()));
}

/// 12 computers × a new, a French and a US file × what is typed: read as
/// that computer writes it, shown as it is read, and the same value on the
/// 11 others.
#[test]
fn what_is_typed_is_the_same_value_everywhere() {
    let _turn = turn();
    let all = computers();
    assert_eq!(all.len(), 12);
    for (who, computer) in &all {
        set_computer_locale(*computer);
        for (which, bytes) in [
            ("new", new_file("T").unwrap()),
            ("French", new_file_in("T", fmlocale::fr_fr()).unwrap()),
            ("US", new_file_in("T", fmlocale::en_us()).unwrap()),
        ] {
            let who = format!("{who}, {which} file");
            let (mut db, mut file) = load(bytes);
            let t = db.tables[0].id;
            let mut add = |n, ty| db.add_field(&mut file, t, &FieldSpec::new(n, ty)).unwrap();
            let (n, d) = (add("N", DataType::Number), add("D", DataType::Date));
            sit_at(*computer, &db);
            let here = fmlocale::system_locale();
            let year = calc::value::cal_ctx(here).current_year.into();
            let day = match here.date_order {
                O::Dmy => calc::value::day_number(year, 4, 3),
                O::Mdy | O::Ymd => calc::value::day_number(year, 3, 4),
            };
            let half = |sep| computer.is_none() || here.decimal_sep == sep;
            let number = |own| if own { "1.5" } else { "15" };
            let cases = [
                (
                    n,
                    "1.5",
                    Value::Number(calc::num::parse(number(half('.'))).unwrap()),
                ),
                (
                    n,
                    "1,5",
                    Value::Number(calc::num::parse(number(half(','))).unwrap()),
                ),
                (d, "03/04", Value::Date(day)),
            ];
            let mut rows = Vec::new();
            for (f, typed, want) in &cases {
                let r = db.new_record(t).unwrap();
                let stored = db.entered_text(t, *f, typed).unwrap();
                db.set_values(t, r, &[(*f, stored.clone())]);
                assert_eq!(db.value(t, r, *f).plain_ref(), want, "{who}: {typed}");
                // Unknown: the number shows with its own decimal separator.
                if computer.is_none() && *f == n {
                    let shown = db.edit_text(t, *f, &stored);
                    assert_eq!(shown, format!("1{}5", here.decimal_sep), "{who}: {typed}");
                }
                // The number found is the one typed.
                let one = Request {
                    criteria: vec![(*f, (*typed).into())],
                    omit: false,
                };
                assert!(
                    engine::find(&db, t, &[one]).unwrap().contains(&r),
                    "{who}: find {typed}"
                );
                rows.push(r);
            }
            let saved = db.save(&file).unwrap();
            for (there, other) in &all {
                let (mut db, _) = load(saved.clone());
                sit_at(*other, &db);
                for ((f, typed, want), r) in cases.iter().zip(&rows) {
                    let at = format!("{who}: {typed}, then {there}");
                    let was = db.stored_rep(t, *r, *f, 1).unwrap().to_string();
                    assert_eq!(db.value(t, *r, *f).plain_ref(), want, "{at}");
                    // Shown, then typed as it shows.
                    let shown = db.edit_text(t, *f, &was);
                    let again = db.entered_text(t, *f, &shown).unwrap();
                    db.set_values(t, *r, &[(*f, again.clone())]);
                    // (On a known computer FileMaker's rule: a separator
                    // kept as typed is still none.)
                    assert_eq!(
                        db.value(t, *r, *f).plain_ref(),
                        want,
                        "{at}: {shown} → {again}"
                    );
                }
                let mut sorted = rows[..2].to_vec();
                engine::sort(&db, t, &mut sorted, &[(n, Order::Ascending)]);
                assert_eq!(sorted.len(), 2);
            }
        }
    }
    // A computer whose formats are not known, a French file (decimal
    // comma): no separator is lost without showing.
    let (mut db, mut file) = load(new_file_in("T", fmlocale::fr_fr()).unwrap());
    let t = db.tables[0].id;
    let n = db
        .add_field(&mut file, t, &FieldSpec::new("N", DataType::Number))
        .unwrap();
    sit_at(None, &db);
    for (typed, stored) in [
        ("1.5", "1,5"),
        ("1,5", "1,5"),
        ("-0.125", "-0,125"),
        (".5", ",5"),
        ("1.234,5", "1234,5"),
        ("1,234.5", "1234,5"),
        ("1'234.567", "1'234,567"),
        ("1.234.567", "1234567"),
        ("1,234,567", "1234567"),
        ("1.234", "1234"),
        ("1,234", "1,234"),
        ("1234.567", "1234,567"),
        ("5.2 kg.", "5,2 kg"),
        ("none, yet.", "none, yet."),
    ] {
        assert_eq!(
            db.entered_text(t, n, typed).as_deref(),
            Ok(stored),
            "{typed}"
        );
    }
    let mut ids = Vec::new();
    for v in ["1,5", "2", "15", "30"] {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(n, v.into())]);
        ids.push(r);
    }
    for (criterion, hits) in [
        ("1.5", &ids[..1]),
        (">1.5", &ids[1..]),
        ("1.5...2", &ids[..2]),
        ("..1.5", &ids[..1]),
        ("1,5..15", &ids[..3]),
    ] {
        let one = Request {
            criteria: vec![(n, criterion.into())],
            omit: false,
        };
        assert_eq!(engine::find(&db, t, &[one]).unwrap(), hits, "{criterion}");
    }
    set_computer_locale(Some(fmlocale::fr_fr()));
}

fn clone_of(bytes: &[u8]) -> Vec<u8> {
    let clone = fmstore::copies::save_copy(bytes, fmstore::copies::CopyKind::Clone).unwrap();
    assert_eq!(locale_of(&clone), None);
    clone
}

/// `[2]` key 13.
fn locale_of(bytes: &[u8]) -> Option<Vec<u8>> {
    fmstore::tree::lookup(bytes, &[vec![2]], &[13]).unwrap()
}

/// A file with a number, a date and a global number `G`, of French formats.
fn number_and_date() -> (Vec<u8>, u32, u32, u32, u32) {
    let (mut db, mut file) = load(new_file_in("T", fmlocale::fr_fr()).unwrap());
    let t = db.tables[0].id;
    let mut add = |spec: FieldSpec| db.add_field(&mut file, t, &spec).unwrap();
    let n = add(FieldSpec::new("N", DataType::Number));
    let d = add(FieldSpec::new("D", DataType::Date));
    let mut global = FieldSpec::new("G", DataType::Number);
    global.storage.global = true;
    let g = add(global);
    (db.save(&file).unwrap(), t, n, d, g)
}

/// STO-07 §2.5: a clone holds no formats. It takes those of the computer
/// that opens it, written at the first save: what is typed there is the same
/// on every other computer.
#[test]
fn a_clone_takes_the_formats_of_the_computer_that_opens_it() {
    let _turn = turn();
    let (source, t, n, d, g) = number_and_date();
    let clone = clone_of(&source);
    let all = computers();
    for (who, computer) in &all {
        set_computer_locale(*computer);
        let (mut db, mut file) = load(clone.clone());
        sit_at(*computer, &db);
        let here = computer.unwrap_or(fmlocale::iso());
        assert_eq!(db.file_locale(), here, "{who}");
        assert!(!db.formats_differ(), "{who}");
        // Opening it writes nothing.
        assert_eq!(file.bytes(), clone, "{who}");
        let (number, date) = match *who {
            "Germany" => ("1,5".to_string(), "03.04.2026".to_string()),
            _ => {
                let mut day = ["03", "04"];
                if here.date_order != O::Dmy {
                    day.reverse();
                }
                let sep = here.date_sep.to_string();
                let day = match here.date_order {
                    O::Ymd => ["2026", day[0], day[1]].join(&sep),
                    _ => [day[0], day[1], "2026"].join(&sep),
                };
                (format!("1{}5", here.decimal_sep), day)
            }
        };
        let r = db.new_record(t).unwrap();
        let typed = [(n, &number), (d, &date)];
        let typed = typed.map(|(f, s)| (f, db.entered_text(t, f, s).unwrap()));
        db.set_values(t, r, &typed);
        // A field defined before the first save changes nothing of it.
        db.add_field(&mut file, t, &FieldSpec::new("X", DataType::Text))
            .unwrap();
        let saved = db.save(&file).unwrap();
        assert_eq!(fmstore::update::check_layout(&saved).unwrap(), [], "{who}");
        assert!(locale_of(&saved).is_some(), "{who}");
        let want = [
            Value::Number(calc::num::parse("1.5").unwrap()),
            Value::Date(calc::value::day_number(2026, 4, 3)),
        ];
        for (there, other) in &all {
            set_computer_locale(*other);
            let (db, file) = load(saved.clone());
            sit_at(*other, &db);
            for (f, want) in [n, d].iter().zip(&want) {
                assert_eq!(db.value(t, r, *f).plain_ref(), want, "{who}, then {there}");
            }
            // Its formats are its own from now on.
            let again = db.save(&file).unwrap();
            assert_eq!(locale_of(&again), locale_of(&saved), "{who}, then {there}");
        }
    }

    // With a record, or a global another reading would change, and no
    // formats: as before, US English, whatever the computer, and saved so.
    set_computer_locale(Some(fmlocale::fr_fr()));
    let (mut db, file) = load(source.clone());
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(n, "1.5".into())]);
    let mut old = db.save(&file).unwrap();
    let key = fmstore::tree::ItemKey::value(vec![vec![2], vec![13]]);
    fmstore::update::delete(&mut old, &key, Default::default()).unwrap();
    let mut with_global = clone.clone();
    let field = u16::try_from(g).unwrap();
    fmstore::records::write_global(&mut with_global, t, field, "1.5", Default::default()).unwrap();
    for bytes in [old, with_global] {
        for (_, computer) in &all {
            set_computer_locale(*computer);
            let (mut db, file) = load(bytes.clone());
            assert_eq!(db.locale.language, 21);
            let r = db.new_record(t).unwrap();
            db.set_values(t, r, &[(n, "2.5".into())]);
            let saved = db.save(&file).unwrap();
            assert_eq!(locale_of(&saved), None);
            assert_eq!(load(saved).0.locale.language, 21);
        }
    }
    // A whole global number reads the same everywhere.
    let mut whole = clone;
    fmstore::records::write_global(&mut whole, t, field, "12", Default::default()).unwrap();
    set_computer_locale(Some(fmlocale::fr_fr()));
    assert_eq!(load(whole).0.file_locale(), fmlocale::fr_fr());
}
