//! What is typed, replaced or imported on a computer of other regional
//! formats than the file's is never stored as another value (LOC-01 §2.4,
//! §3.4). Alone in its file: the system locale is one for the process.

#![allow(clippy::unwrap_used)]

use calc::Value;
use calc::functions::set_use_system_formats;
use engine::Database;
use engine::export::{self, Format};
use engine::import::{self, Options};
use engine::replace::{self, FindReplace, ReplaceWith};
use fmp12::schema::{DataType, DateOrder, Locale};
use fmp12::schema_edit::FieldSpec;

fn number(s: &str) -> Value {
    Value::Number(calc::num::parse(s).unwrap())
}

/// The day `typed` is, read in `order`; years of two digits are this
/// century's.
fn day(typed: &str, order: DateOrder) -> Option<i64> {
    let g: Vec<i64> = typed.split('/').map(|x| x.parse().unwrap()).collect();
    let (y, m, d) = match order {
        DateOrder::Dmy => (g[2], g[1], g[0]),
        DateOrder::Mdy => (g[2], g[0], g[1]),
        DateOrder::Ymd => (g[0], g[1], g[2]),
    };
    let y = if y < 100 { y + 2000 } else { y };
    let n = calc::value::day_number(y, m, d);
    (calc::value::civil(n) == (y, m, d)).then_some(n)
}

#[test]
fn no_path_stores_another_value() {
    let computers = [
        (fmlocale::fr_fr(), DateOrder::Dmy),
        (fmlocale::de_de(), DateOrder::Dmy),
        (fmlocale::en_us(), DateOrder::Mdy),
        (fmlocale::ja_jp(), DateOrder::Ymd),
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
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("T").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let to = db.occurrences[0].id;
    let types = [
        ("D", DataType::Date),
        ("H", DataType::Time),
        ("S", DataType::Timestamp),
        ("N", DataType::Number),
    ];
    let [d, h, s, n] = types.map(|(name, ty)| {
        db.add_field(&mut file, t, &FieldSpec::new(name, ty))
            .unwrap()
    });
    let christmas = calc::value::day_number(2026, 12, 25);
    let noon = calc::num::int(12 * 3600 + 5 * 60);
    let wants = [
        (d, Value::Date(christmas)),
        (h, Value::Time(noon.clone())),
        (s, Value::Timestamp(calc::value::make_ts(christmas, &noon))),
        (n, number("1.5")),
    ];
    let names = types.map(|x| x.0.to_string());
    for locale in [Locale::default(), french] {
        // A Japanese file.
        let ymd = Locale {
            language: 31,
            date_order: DateOrder::Ymd,
            am: String::new(),
            pm: String::new(),
            ..Locale::default()
        };
        for (sys, order) in computers {
            fmlocale::set_system_locale(sys);
            set_use_system_formats(true);
            // Every way to type a date: the computer's reading, else the only
            // other one, else nothing that reads as a date.
            for loc in [locale.clone(), ymd.clone()] {
                db.locale = loc;
                let who = format!("{:?}/{order:?} in {:?}", sys.iso_lang_code, db.locale);
                for (y, m, d1) in [(2026, 12, 25), (2026, 3, 4), (2012, 4, 31), (2030, 2, 26)] {
                    for typed in [
                        format!("{d1}/{m}/{y}"),
                        format!("{m}/{d1}/{y}"),
                        format!("{y}/{m}/{d1}"),
                        format!("{d1}/{m}/{}", y - 2000),
                        format!("{m}/{d1}/{}", y - 2000),
                        format!("{}/{m}/{d1}", y - 2000),
                    ] {
                        let whole = typed.contains(&y.to_string());
                        let want = day(&typed, order)
                            .or_else(|| day(&typed, db.locale.date_order).filter(|_| whole));
                        let read = |f, text: String| {
                            db.table(t)
                                .unwrap()
                                .field(f)
                                .map(|x| engine::typed_in(&text, x.data_type, &db.locale))
                        };
                        let got = db.entered_text(t, d, &typed).ok();
                        let got = got.and_then(|x| match read(d, x) {
                            Some(Value::Date(x)) => Some(x),
                            _ => None,
                        });
                        assert_eq!(got, want, "{who}: {typed}");
                        let at = format!("{typed} 12:05");
                        let got = db.entered_text(t, s, &at).ok();
                        let got = got.and_then(|x| match read(s, x) {
                            Some(Value::Timestamp(x)) => Some(x),
                            _ => None,
                        });
                        let want = want.map(|x| calc::value::make_ts(x, &noon));
                        assert_eq!(got, want, "{who}: {at}");
                    }
                }
            }
            db.locale = locale.clone();
            let who = format!("{:?} in {}", sys.iso_lang_code, db.locale.language);

            // Find/Replace works on what the field shows.
            let sep = sys.decimal_sep;
            let r = db.new_record(t).unwrap();
            let set = |db: &mut Database, f, v: &Value| {
                let text = engine::stored_text(v, &db.locale);
                db.set_values(t, r, &[(f, text)]);
            };
            set(&mut db, n, &number("15"));
            let q = |find: &str, replace: &str| FindReplace {
                find: find.into(),
                replace: replace.into(),
                ..Default::default()
            };
            let half = q("5", &format!("{sep}5"));
            assert_eq!(replace::replace_all(&mut db, t, &[r], &[n], &half), 1);
            assert_eq!(db.value(t, r, n).plain_ref(), &number("1.5"), "{who}");
            let find = q(&format!("1{sep}5"), "2");
            let hit = replace::find_next(&db, t, &[r], &[n], &find, None, Default::default());
            let hit = hit.unwrap_or_else(|| panic!("{who}: not found as shown"));
            assert!(replace::replace_hit(&mut db, t, &[r], &find, &hit));
            assert_eq!(db.value(t, r, n).plain_ref(), &number("2"), "{who}");
            db.delete_records(t, &[r]);

            // Exported, then imported again: the same values.
            let r = db.new_record(t).unwrap();
            for (f, v) in &wants {
                let text = engine::stored_text(v, &db.locale);
                db.set_values(t, r, &[(*f, text)]);
            }
            for format in [
                Format::Csv,
                Format::Tab,
                Format::Merge,
                Format::Xml,
                Format::Xlsx,
                Format::Dbf,
            ] {
                let opts = export::Options {
                    format,
                    fields: names.to_vec(),
                    ..Default::default()
                };
                let bytes = export::export(&db, to, &[r], None, "T", &opts).unwrap();
                let first_row_names = !matches!(format, Format::Csv | Format::Tab);
                let opts = Options {
                    format,
                    first_row_names,
                    mapping: import::Mapping::ByOrder(names.to_vec()),
                    ..Default::default()
                };
                let rows = import::read_source(&opts, &bytes).unwrap();
                let added = import::import(&mut db, t, &[], rows, &opts).unwrap();
                assert_eq!(added.added.len(), 1, "{who}: {format:?}");
                let last = db.table(t).unwrap().records.len() - 1;
                for (f, v) in &wants {
                    let got = db.value(t, last, *f);
                    assert_eq!(got.plain_ref(), v, "{who}: {format:?}");
                }
                db.delete_records(t, &[last]);
            }

            // A file of other formats gives its values, not its texts.
            let opts = export::Options {
                format: Format::Fmp12,
                fields: names.to_vec(),
                ..Default::default()
            };
            let bytes = export::export(&db, to, &[r], None, "T", &opts).unwrap();
            for there in [Locale::default(), ymd.clone()] {
                let src = import::fmp12_source(&bytes, &there).unwrap();
                for (text, (ty, (_, v))) in src[0].rows[1].iter().zip(types.iter().zip(&wants)) {
                    let got = engine::typed_in(text, ty.1, &there);
                    assert_eq!(got.plain_ref(), v, "{who}: {text}");
                }
            }

            // Replaced with the current contents, as they are stored.
            let text = db.field_text(t, r, n, 1);
            let with = ReplaceWith::Value(text);
            replace::replace_field_contents(&mut db, t, &[r], n, &with, false).unwrap();
            assert_eq!(db.value(t, r, n).plain_ref(), &number("1.5"), "{who}");
            db.delete_records(t, &[r]);
        }
    }
}
