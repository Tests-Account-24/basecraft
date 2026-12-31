//! A number, a date or a time keeps the text it was given or calculated
//! with (REC-06 §2.4, CAL-15 §2.1): when the file is saved, and in what
//! shows, copies or exports it. What computes with a value takes the number.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use engine::{Database, Request, rep_key};
use fmp12::File;
use fmp12::schema::DataType;
use fmp12::schema_edit::{FieldSpec, FieldType, RelationshipSpec, new_file_in};
use fmp12::security::{self, Security};

type Made = (File, Database, u32);

fn made(language: u32) -> Made {
    let new = new_file_in("P", calc::value::preset(language)).unwrap();
    let file = File::from_bytes(new).unwrap();
    let db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    (file, db, t)
}

fn add(f: &mut Made, spec: &FieldSpec) -> u32 {
    f.1.add_field(&mut f.0, f.2, spec).unwrap()
}

/// Calculation `c` = `source`, stored or not, of `reps` repetitions.
fn calculation(c: &str, dt: DataType, source: &str, kept: bool, reps: u16) -> FieldSpec {
    let mut s = FieldSpec::calculated(c, dt, source);
    if let FieldType::Calculated { stored, .. } = &mut s.field_type {
        *stored = kept;
    }
    s.storage.repetitions = reps;
    s
}

fn save(file: &File, db: &Database) -> File {
    file.replaced(db.save(file).unwrap()).unwrap()
}

/// The texts of every record of the file's first table, on disk.
fn on_disk(file: &File) -> BTreeMap<u32, BTreeMap<u32, String>> {
    let t = &fmp12::schema::tables(file).unwrap()[0];
    let all = fmp12::schema::records_counted(file, t).unwrap();
    all.into_iter().map(|(r, x)| (r, x.0)).collect()
}

/// Texts a value of each type may have, in a file of `language`.
fn texts(dt: DataType, language: u32) -> Vec<String> {
    let comma = language != 9;
    let long = "123456789".repeat(60);
    let decimals = format!("1.{long}");
    let list: &[&str] = match dt {
        DataType::Number => &[
            "6.35\r4.2\r3.8\r1.44",
            "01234",
            "12 kg",
            "1E3",
            "1.50",
            "A8",
            "abc",
            "-0.10",
            "+7",
            "1.5.2",
            &long,
            &decimals,
        ],
        DataType::Date => &["12.11.2019", "5/3", "05-04-2019", "n/a", "5/4/2019 10:00"],
        DataType::Time => &["2:30 PM", "25:00", "8:75", "14:30", "1:02:03.5", "5h"],
        DataType::Timestamp => &["12.11.2019 2:30 PM", "4:05:06", "5/4/2019 10:00:00", "x"],
        _ => &["a\rb", " x "],
    };
    let own = |s: &&str| match comma && dt == DataType::Number {
        true => s.replace('.', ","),
        false => s.to_string(),
    };
    list.iter().map(own).collect()
}

const TYPES: [DataType; 5] = [
    DataType::Text,
    DataType::Number,
    DataType::Date,
    DataType::Time,
    DataType::Timestamp,
];

/// Each type, three languages, two repetitions: what the record holds is
/// what a save writes, for new records, for edited ones and for the others.
#[test]
fn a_save_writes_the_texts_kept() {
    for language in [9, 24, 25] {
        for dt in TYPES {
            let mut f = made(language);
            let mut src = FieldSpec::new("s", DataType::Text);
            src.storage.repetitions = 2;
            let s = add(&mut f, &src);
            let c = add(&mut f, &calculation("c", dt, "s", true, 2));
            let mut own = FieldSpec::new("own", dt);
            own.storage.repetitions = 2;
            let own = add(&mut f, &own);
            let x = add(&mut f, &FieldSpec::new("x", DataType::Text));
            let (file, mut db, t) = f;
            let texts = texts(dt, language);
            for (i, v) in texts.iter().enumerate() {
                let r = db.new_record(t).unwrap();
                let second = texts[(i + 1) % texts.len()].clone();
                let values = [
                    (s, v.clone()),
                    (rep_key(s, 2), second.clone()),
                    (own, v.clone()),
                    (rep_key(own, 2), second),
                ];
                db.set_values(t, r, &values);
            }
            let held: Vec<_> = db.tables[0]
                .records
                .iter()
                .map(|r| r.values.clone())
                .collect();
            let check = |file: &File, what: &str| {
                for (r, now) in held.iter().zip(on_disk(file).values()) {
                    for k in [c, rep_key(c, 2), own, rep_key(own, 2)] {
                        let at = format!("{language} {dt:?} {what} {k}");
                        assert_eq!(now.get(&k), r.get(&k), "{at}");
                    }
                }
            };
            // The fields as typed, the calculations as evaluated.
            for (v, r) in texts.iter().zip(&held) {
                assert_eq!(r.get(&own), Some(v));
                if dt == DataType::Number {
                    assert_eq!(r.get(&c), Some(v));
                }
            }
            let file = save(&file, &db);
            check(&file, "new");
            // Read again, one record in two edited.
            let mut db = Database::load(&file).unwrap();
            for r in (0..texts.len()).step_by(2) {
                db.set_values(t, r, &[(x, "z".into())]);
                db.commit_record(t, r);
            }
            let file = save(&file, &db);
            check(&file, "edited");
            check(&save(&file, &db), "saved again");
        }
    }
}

/// The value an unstored calculation gives is the same as the stored one's:
/// its text where it shows or is copied, its number where it is computed.
#[test]
fn unstored_numbers_keep_their_text() {
    calc::functions::set_use_system_formats(false);
    for (language, lines, number) in [
        (9, "6.35\r4.2\r3.8\r1.44", "6.354238144"),
        (25, "6,35\r4,2\r3,8\r1,44", "6,354238144"),
    ] {
        for kept in [true, false] {
            let mut f = made(language);
            let s = add(&mut f, &FieldSpec::new("s", DataType::Text));
            let c = add(&mut f, &calculation("c", DataType::Number, "s", kept, 1));
            let copy = calculation("copy", DataType::Text, "c", false, 1);
            let copy = add(&mut f, &copy);
            let twice = calculation("twice", DataType::Number, "c", false, 1);
            let twice = add(&mut f, &twice);
            let (_, mut db, t) = f;
            let to = db.occurrences[0].id;
            for v in [lines, "2", "10", "012"] {
                let r = db.new_record(t).unwrap();
                db.set_values(t, r, &[(s, v.into())]);
            }
            let at = format!("{language} {kept}");
            let ev = |r: usize, src: &str| db.eval_source(src, t, to, Some(r)).to_text();
            for f in [c, copy, twice] {
                assert_eq!(db.field_text(t, 0, f, 1), lines, "{at}");
            }
            assert_eq!(ev(0, "c"), lines, "{at}");
            assert_eq!(ev(0, "GetValue ( c ; 2 )"), &lines[5..8], "{at}");
            assert_eq!(ev(3, "c & \"\""), "012", "{at}");
            let shown = db.shown_value(t, 0, c, 1, None).unwrap();
            assert_eq!(db.plain_text(&shown), lines, "{at}");
            // JSON writes 012 as 12, not several lines as one number.
            assert_eq!(engine::as_number(&shown).to_text(), lines, "{at}");
            let one = db.shown_value(t, 3, c, 1, None).unwrap();
            assert_eq!(engine::as_number(&one).to_text(), "12", "{at}");
            // Arithmetic.
            assert_eq!(ev(0, "c * 1"), number, "{at}");
            assert_eq!(ev(3, "c + 1"), "13", "{at}");
            assert_eq!(ev(0, "c = GetAsNumber ( s )"), "1", "{at}");
            assert!(matches!(db.value(t, 0, c), calc::Value::Number(_)), "{at}");
            // Sorts and finds.
            let mut all = [0, 1, 2, 3];
            engine::sort(&db, t, &mut all, &[(c, engine::Order::Ascending)]);
            assert_eq!(all, [1, 0, 2, 3], "{at}");
            for (want, hits) in [(">6", &[0, 2, 3][..]), ("12", &[3]), ("<=2", &[1])] {
                let one = Request {
                    criteria: vec![(c, want.into())],
                    omit: false,
                };
                let got = engine::find(&db, t, &[one]).unwrap();
                assert_eq!(got, hits, "{at} {want}");
            }
        }
    }
    calc::functions::set_use_system_formats(true);
}

/// A match field is its number, stored or not, not the lines of its text.
#[test]
fn relationships_take_the_number() {
    for kept in [true, false] {
        let mut f = made(25);
        let s = add(&mut f, &FieldSpec::new("s", DataType::Text));
        let c = add(&mut f, &calculation("c", DataType::Number, "s", kept, 1));
        let (mut file, mut db, t) = f;
        let u = db.add_table(&mut file, "U").unwrap();
        let n = FieldSpec::new("n", DataType::Number);
        let n = db.add_field(&mut file, u, &n).unwrap();
        let of = |db: &Database, t| {
            let mut all = db.occurrences.iter();
            all.find(|o| o.base_table == t).unwrap().id
        };
        let (a, b) = (of(&db, t), of(&db, u));
        let rel = RelationshipSpec::equal(a, c, b, n);
        db.add_relationship(&mut file, &rel).unwrap();
        for v in ["6,35", "4,2", "6,3542", "12"] {
            let r = db.new_record(u).unwrap();
            db.set_values(u, r, &[(n, v.into())]);
        }
        for v in ["6,35\r4,2", "012", "4,2"] {
            let r = db.new_record(t).unwrap();
            db.set_values(t, r, &[(s, v.into())]);
        }
        // (Twice: read, then through the index.)
        for _ in 0..3 {
            let there = [0, 1, 2].map(|r| db.related(a, r, b));
            assert_eq!(there, [vec![2], vec![3], vec![1]], "{kept}");
            let back = [0, 1, 2, 3].map(|r| db.related(b, r, a));
            assert_eq!(back, [vec![], vec![2], vec![0], vec![1]], "{kept}");
        }
    }
}

/// Exports and Find/Replace have the text.
#[test]
fn copies_have_the_text() {
    for kept in [true, false] {
        let mut f = made(25);
        let s = add(&mut f, &FieldSpec::new("s", DataType::Text));
        let c = add(&mut f, &calculation("c", DataType::Number, "s", kept, 1));
        let (_, mut db, t) = f;
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(s, "6,35\r4,2".into())]);
        let to = db.occurrences[0].id;
        let through = engine::export::values_through(&db, to, r, to, c, (&[r], &[]));
        assert_eq!(through[0].to_text(), "6,35\r4,2", "{kept}");
        let shown = engine::replace::text_of(&db, t, r, c, true);
        assert!(shown.contains(['\r', '\n']), "{kept} {shown:?}");
    }
}

/// An account that may not see a calculation, or the field it reads, edits
/// the record: the results saved are the file's, not emptied.
#[test]
fn a_hidden_result_is_not_emptied() {
    let mut f = made(9);
    let s = add(&mut f, &FieldSpec::new("s", DataType::Text));
    let c = add(&mut f, &calculation("c", DataType::Number, "s", true, 1));
    let x = add(&mut f, &FieldSpec::new("x", DataType::Text));
    let (file, mut db, t) = f;
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(s, "01234".into())]);
    let file = save(&file, &db);
    for hidden in [vec![c], vec![s], vec![s, c]] {
        let old = Security::load(&file).unwrap();
        let admin = old.login("Admin", "").unwrap();
        let mut new = old.clone();
        let mut set = new.sets[1].clone();
        set.name = "Clerks".into();
        let mut ta = security::TableAccess {
            access: security::RecordAccess::ALL,
            ..Default::default()
        };
        for f in &hidden {
            ta.fields.insert(*f, security::NO_ACCESS);
        }
        set.tables.insert(t, ta);
        let id = new.add_set(set);
        new.add_account(security::Account::new("clerk", "test123", id));
        let a = new.accounts.iter_mut().find(|a| a.name == "Admin");
        a.unwrap().set_password("test123");
        let bytes = security::save(&file, &admin, &new).unwrap();
        let file = file.replaced(bytes).unwrap();
        let mut db = Database::load_as(&file, "clerk", "test123").unwrap();
        db.set_values(t, 0, &[(x, "z".into())]);
        db.commit_record(t, 0);
        let bytes = db.save(&file).unwrap();
        let file = File::from_bytes(bytes).unwrap();
        let db = Database::load_as(&file, "Admin", "test123").unwrap();
        let raw = |f| db.tables[0].raw(0, f).map(String::as_str);
        assert_eq!(raw(x), Some("z"));
        assert_eq!([raw(s), raw(c)], [Some("01234"); 2], "{hidden:?}");
    }
}

/// Random edits, saves and loads: the file always has the texts in memory.
#[test]
fn random_edits_are_saved_as_they_are() {
    // xorshift: the same run each time.
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for language in [9, 24, 25] {
        let mut f = made(language);
        let mut fields = vec![];
        for dt in TYPES {
            let name = format!("{dt:?}_");
            let own = add(&mut f, &FieldSpec::new(&name, dt));
            fields.push((own, dt));
            for (i, to) in TYPES.iter().enumerate() {
                let c = format!("c{name}{i}");
                add(&mut f, &calculation(&c, *to, &name, true, 1));
            }
        }
        let (mut file, mut db, t) = f;
        for _ in 0..12 {
            for _ in 0..1 + next(6) {
                let n = db.tables[0].records.len();
                match next(8) {
                    0 if n > 2 => {
                        db.delete_records(t, &[next(n)]);
                    }
                    1 if n > 0 => {
                        db.duplicate_record(t, next(n)).unwrap();
                    }
                    2 | 3 => {
                        db.new_record(t).unwrap();
                    }
                    _ if n > 0 => {
                        let (f, dt) = fields[next(fields.len())];
                        let all = texts(dt, language);
                        let mut v = all[next(all.len())].clone();
                        if next(5) == 0 {
                            v.clear();
                        }
                        let r = next(n);
                        db.set_values(t, r, &[(f, v)]);
                        db.commit_record(t, r);
                    }
                    _ => {}
                }
            }
            file = save(&file, &db);
            let records = db.tables[0].records.iter();
            let kept = records.map(|r| {
                let values = r.values.iter().filter(|(_, v)| !v.is_empty());
                (r.id, values.map(|(k, v)| (*k, v.clone())).collect())
            });
            assert_eq!(on_disk(&file), kept.collect(), "{language}");
            if next(3) == 0 {
                db = Database::load(&file).unwrap();
            }
        }
    }
}
