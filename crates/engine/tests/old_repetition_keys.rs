//! Repetitions 128 and above (STO-04 v1.3 §2.1). BaseCraft 0.1.0 and 0.1.1
//! wrote repetitions 128 to 255 under a one-byte number (`05 FE`), FileMaker
//! under its key number (`05 80 7E`). A file with the old keys reads the
//! same; whatever rewrites a record or the globals leaves FileMaker's keys
//! only, and no old value comes back.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use engine::{Database, Styled, rep_key};
use fmp12::File;
use fmp12::schema::{DataType, Indexing};
use fmp12::schema_edit::{FieldSpec, new_file};
use fmstore::record::{current_key, field_key, parse_field_key};
use fmstore::records as store;
use fmstore::tree::{ItemKey, scan_items};
use fmstore::update::{Changes, Layout, apply};

/// A file with text fields A (indexed), Note and, numbered past 127, Wide;
/// a global G: 300 repetitions each but Note.
struct Case {
    file: File,
    t: u32,
    a: u32,
    wide: u32,
    note: u32,
    g: u32,
}

const LONG: &str = "é€ long value";

fn case() -> Case {
    let mut file = File::from_bytes(new_file("Reps").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut add = |name: &str, reps, global| {
        let mut s = FieldSpec::new(name, DataType::Text);
        s.storage.repetitions = reps;
        s.storage.global = global;
        if name == "A" {
            s.storage.indexing = Indexing::All;
        }
        db.add_field(&mut file, t, &s).unwrap()
    };
    let (a, note, g) = (
        add("A", 300, false),
        add("Note", 1, false),
        add("G", 300, true),
    );
    let mut wide = 0;
    while wide < 128 {
        wide = add(&format!("W{wide}"), 300, false);
    }
    for _ in 0..2 {
        let r = db.new_record(t).unwrap();
        db.set_values(
            t,
            r,
            &[
                (rep_key(a, 127), "a127".into()),
                (rep_key(a, 128), "a128".into()),
                (rep_key(a, 130), "bold".into()),
                (rep_key(a, 200), LONG.repeat(200)),
                (rep_key(a, 254), "a254".into()),
                (rep_key(a, 256), "a256".into()),
                (rep_key(wide, 3), "w3".into()),
                (rep_key(wide, 254), "w254".into()),
                (rep_key(g, 2), "g2".into()),
                (rep_key(g, 254), "g254".into()),
                (rep_key(g, 255), LONG.into()),
            ],
        );
        let run = fmstore::styled::CharStyle::new(1, 0, 1, 18, [0, 0, 0, 0xFF]);
        let mut bold = Styled::plain("bold");
        bold.chars = vec![(0, run)];
        db.tables[0].set_styled(r, rep_key(a, 130), Some(bold));
    }
    let file = File::from_bytes(db.save(&file).unwrap()).unwrap();
    Case {
        file,
        t,
        a,
        wide,
        note,
        g,
    }
}

/// The position of the field key in an item under a record or `t/08`.
fn at(k: &ItemKey) -> Option<usize> {
    let at = match k.full.get(1).map(Vec::as_slice) {
        Some([5]) => 3,
        Some([8]) => 2,
        _ => return None,
    };
    (k.full[0].len() == 2 && k.full.len() > at).then_some(at)
}

/// (field, repetition) of each key.
type Keys = BTreeSet<(u16, u16)>;

/// The value keys of the records and globals: (field, repetition) of each
/// spelling, old ones apart, under record `r` or (0) `t/08`.
fn keys(bytes: &[u8], r: u8) -> (Keys, Keys) {
    let (mut old, mut new) = (BTreeSet::new(), BTreeSet::new());
    for (k, _) in scan_items(bytes).unwrap() {
        let Some(i) = at(&k) else { continue };
        if (i == 2) != (r == 0) || i == 3 && k.full[2] != [r] {
            continue;
        }
        let Some(fr) = parse_field_key(&k.full[i]) else {
            continue;
        };
        match current_key(&k.full[i]) {
            Some(_) => old.insert(fr),
            None => new.insert(fr),
        };
    }
    (old, new)
}

/// `bytes` with repetitions 128 to 255 respelled as BaseCraft 0.1.1 wrote
/// them; `keep` leaves FileMaker's key there too, its value changed.
fn aged(bytes: &[u8], keep: bool) -> Vec<u8> {
    let mut ch = Changes::new();
    for (k, v) in scan_items(bytes).unwrap() {
        let Some(i) = at(&k) else { continue };
        let Some((f, rep @ 128..=255)) = parse_field_key(&k.full[i]) else {
            continue;
        };
        let mut old = k.clone();
        old.full[i] = [field_key(f, 1).unwrap(), vec![rep as u8]].concat();
        assert_eq!(current_key(&old.full[i]).as_ref(), Some(&k.full[i]));
        ch.insert(old, Some(v));
        if !keep {
            ch.insert(k, None);
        }
    }
    let mut out = bytes.to_vec();
    apply(&mut out, &ch, Layout::default()).unwrap();
    out
}

fn load(bytes: Vec<u8>) -> (File, Database) {
    let file = File::from_bytes(bytes).unwrap();
    let db = Database::load(&file).unwrap();
    (file, db)
}

fn values(db: &Database, r: usize) -> BTreeMap<u32, String> {
    db.tables[0].records[r].values.clone()
}

/// The index of A holds what its records hold.
fn index_ok(c: &Case, bytes: &[u8]) {
    let t = &fmp12::schema::tables(&File::from_bytes(bytes.to_vec()).unwrap()).unwrap()[0];
    let lang = t.fields[&c.a]
        .definition()
        .options()
        .index_lang()
        .lang()
        .unwrap();
    let d = fmstore::index::verify_index(bytes, c.t, c.a as u16, lang).unwrap();
    assert!(d.is_empty(), "{d:?}");
}

#[test]
fn old_keys_read_the_same_and_go_when_the_record_is_edited() {
    let c = case();
    let (_, new) = load(c.file.bytes().to_vec());
    let bytes = aged(c.file.bytes(), false);
    assert_eq!(keys(&bytes, 1).0.len(), 5);
    assert_eq!(keys(&bytes, 0).0.len(), 2);
    let (file, mut db) = load(bytes);
    for r in 0..2 {
        assert_eq!(values(&db, r), values(&new, r));
    }
    assert_eq!(*db.tables[0].globals, *new.tables[0].globals);

    // Another field edited: the record's old keys are respelled, the other
    // record and the globals stay as they were.
    db.set_values(c.t, 0, &[(c.note, "edited".into())]);
    let bytes = db.save(&file).unwrap();
    assert!(keys(&bytes, 1).0.is_empty());
    assert_eq!(keys(&bytes, 2).0.len(), 5);
    assert_eq!(keys(&bytes, 0).0.len(), 2);
    index_ok(&c, &bytes);
    let (file, mut db) = load(bytes);
    let mut want = values(&new, 0);
    want.insert(c.note, "edited".into());
    assert_eq!((values(&db, 0), values(&db, 1)), (want, values(&new, 1)));

    // Repetitions cleared or replaced: the old values do not come back.
    let (cleared, replaced) = (rep_key(c.a, 254), rep_key(c.a, 128));
    db.set_values(c.t, 1, &[(cleared, String::new()), (replaced, "b".into())]);
    db.set_values(c.t, 1, &[(rep_key(c.g, 254), String::new())]);
    let bytes = db.save(&file).unwrap();
    assert!(keys(&bytes, 2).0.is_empty() && keys(&bytes, 0).0.is_empty());
    assert!(!keys(&bytes, 2).1.contains(&(c.a as u16, 254)));
    index_ok(&c, &bytes);
    let (_, db) = load(bytes);
    let mut want = values(&new, 1);
    want.remove(&cleared);
    want.insert(replaced, "b".into());
    assert_eq!(values(&db, 1), want);
    for r in 0..2 {
        assert!(db.styled_rep(c.t, r, c.a, 130).is_some(), "still bold");
    }
    let mut want = new.tables[0].globals.clone();
    want.remove(&rep_key(c.g, 254));
    assert_eq!(*db.tables[0].globals, *want);
}

/// Both spellings of one repetition: FileMaker's value is read, and the
/// other goes with the next write, a clearing one included.
#[test]
fn of_two_spellings_filemakers_wins() {
    let c = case();
    // FileMaker's keys then get other values than the old ones hold.
    let both = aged(c.file.bytes(), true);
    let mut ch = Changes::new();
    for (k, _) in scan_items(&both).unwrap() {
        let Some(i) = at(&k) else { continue };
        if k.full.len() == i + 1
            && current_key(&k.full[i]).is_none()
            && parse_field_key(&k.full[i]).is_some_and(|x| x.1 == 254)
        {
            ch.insert(k, Some(vec![b'N' ^ 0x5A]));
        }
    }
    assert_eq!(ch.len(), 5);
    let mut bytes = both;
    apply(&mut bytes, &ch, Layout::default()).unwrap();
    let (file, mut db) = load(bytes.clone());
    let (a, w, g) = (rep_key(c.a, 254), rep_key(c.wide, 254), rep_key(c.g, 254));
    let rec = values(&db, 0);
    assert_eq!((rec[&a].as_str(), rec[&w].as_str()), ("N", "N"));
    assert_eq!(rec[&rep_key(c.a, 200)], LONG.repeat(200));
    assert_eq!(db.tables[0].globals[&g], "N");
    let read = store::read_global_rep(&bytes, c.t, c.g as u16, 254).unwrap();
    assert_eq!(read.as_deref(), Some("N"));

    db.set_values(c.t, 0, &[(a, String::new()), (g, String::new())]);
    let (_, db) = load(db.save(&file).unwrap());
    let rec = values(&db, 0);
    assert_eq!((rec.get(&a), rec[&w].as_str()), (None, "N"));
    assert_eq!(db.tables[0].globals.get(&g), None);
    assert_eq!(db.tables[0].globals[&rep_key(c.g, 255)], LONG);
}

/// The runtime's own writers (`fmstore::records`).
#[test]
fn the_store_writers_leave_no_old_key() {
    let c = case();
    let (_, new) = load(c.file.bytes().to_vec());
    let old = aged(c.file.bytes(), false);
    let (f, l) = (c.a as u16, Layout::default());
    let how = store::WriteWith::default();

    let mut b = old.clone();
    let mut rec = store::read_record_of(&b, c.t, 1).unwrap().unwrap();
    assert!(
        rec.other.keys().all(|k| k == &[vec![0xFC]]),
        "{:?}",
        rec.other
    );
    rec.fields.get_mut(&f).unwrap().remove(&254);
    store::update_record_with(&mut b, c.t, 1, &rec, how, l).unwrap();
    assert!(keys(&b, 1).0.is_empty());
    let mut want = values(&new, 0);
    want.remove(&rep_key(c.a, 254));
    assert_eq!(values(&load(b.clone()).1, 0), want);

    let id = store::duplicate_record_with(&mut b, c.t, 2, how, l).unwrap();
    assert!(keys(&b, id as u8).0.is_empty());
    assert_eq!(values(&load(b.clone()).1, 2), values(&new, 1));
    store::restore_record(&mut b, c.t, 2, &rec, l).unwrap();
    assert!(keys(&b, 2).0.is_empty());
    assert_eq!(values(&load(b.clone()).1, 1), want);

    let g = |b: &[u8], n| store::read_global_rep(b, c.t, c.g as u16, n).unwrap();
    assert_eq!(g(&b, 254).as_deref(), Some("g254"));
    store::write_global_rep(&mut b, c.t, c.g as u16, 255, "", l).unwrap();
    assert!(keys(&b, 0).0.is_empty());
    assert_eq!((g(&b, 254).as_deref(), g(&b, 255)), (Some("g254"), None));
}

#[test]
fn deleting_a_field_or_the_table_takes_every_spelling() {
    let c = case();
    for keep in [false, true] {
        let bytes = aged(c.file.bytes(), keep);
        for f in [c.a, c.wide] {
            let (mut file, mut db) = load(bytes.clone());
            db.delete_field(&mut file, c.t, f).unwrap();
            let bytes = db.save(&file).unwrap();
            for r in [1, 2] {
                let (old, new) = keys(&bytes, r);
                assert!(!old.union(&new).any(|x| u32::from(x.0) == f), "{f} in {r}");
                assert!(!new.is_empty() || !old.is_empty());
            }
        }
        let (mut file, mut db) = load(bytes);
        db.delete_table(&mut file, c.t, true).unwrap();
        let bytes = db.save(&file).unwrap();
        for r in 0..=2 {
            assert_eq!(keys(&bytes, r), Default::default());
        }
    }
}

/// 32 000 repetitions, all computed by a stored calculation, saved, read
/// and saved again: neither quadratic nor refused. Global ones too.
#[test]
fn thirty_two_thousand_repetitions() {
    let mut file = File::from_bytes(new_file("Many").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut calc =
        FieldSpec::calculated("C", DataType::Text, "Get ( CalculationRepetitionNumber )");
    calc.storage.repetitions = 32_000;
    let note = db
        .add_field(&mut file, t, &FieldSpec::new("Note", DataType::Text))
        .unwrap();
    let c = db.add_field(&mut file, t, &calc).unwrap();
    let mut g = FieldSpec::new("G", DataType::Text);
    (g.storage.repetitions, g.storage.global) = (32_000, true);
    let g = db.add_field(&mut file, t, &g).unwrap();
    let r = db.new_record(t).unwrap();
    let start = Instant::now();
    let globals: Vec<_> = (1..=32_000)
        .map(|n| (rep_key(g, n), format!("é€{n}")))
        .collect();
    db.tables[0].globals.extend(globals);
    let file = File::from_bytes(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    db.set_values(t, r, &[(note, "x".into())]);
    let (_, db) = load(db.save(&file).unwrap());
    let took = start.elapsed();
    for n in [2, 127, 128, 255, 256, 16_511, 16_512, 32_000] {
        assert_eq!(values(&db, 0)[&rep_key(c, n)], n.to_string());
        assert_eq!(db.tables[0].globals[&rep_key(g, n)], format!("é€{n}"));
    }
    println!("32 000 repetitions, two saves: {took:?}");
    // Six seconds in a debug build when written; quadratic takes minutes.
    assert!(took < Duration::from_secs(60), "{took:?}");
}
