//! REC-04, REC-05: a number, date, time or timestamp is indexed under the
//! key of the value the file's own formats read (`[2]` key 13), whatever
//! they are, through `Database::save`; and the keys BaseCraft wrote up to
//! 0.1.2, read as French, are put right by the first save.

// Helpers outside #[test] functions may unwrap, expect and panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeSet, HashMap};

use calc::Value;
use engine::{Database, stored_text, typed_in};
use fmlocale::{DateOrder, LocaleElements, de_de, en_us, fr_custom, fr_fr, from_tag, ja_jp};
use fmp12::File;
use fmp12::schema::{DataType, Indexing, rep_key};
use fmp12::schema_edit::{FieldSpec, new_file_in};
use fmstore::index::{
    INVALID_KEY, Index, Lang, Sub, build_index, date_key, number_key, read_index, time_key,
    timestamp_key, typed_keys, write_index,
};
use fmstore::update::Layout;

const TYPES: [DataType; 4] = [
    DataType::Number,
    DataType::Date,
    DataType::Time,
    DataType::Timestamp,
];

/// [`TYPES`] as `fmstore` names them.
const STORED: [fmstore::fields::DataType; 4] = {
    use fmstore::fields::DataType as D;
    [D::Number, D::Date, D::Time, D::Timestamp]
};

type El = &'static LocaleElements;

fn made(of: El, f: impl FnOnce(&mut LocaleElements)) -> El {
    let mut e = of.clone();
    f(&mut e);
    Box::leak(Box::new(e))
}

/// The formats of files, French last but one; the last one's times cannot
/// be read (LOC-01 §2.7).
fn formats() -> Vec<(&'static str, El)> {
    let tag = |t| -> El { Box::leak(Box::new(from_tag(t).unwrap())) };
    vec![
        ("US", en_us()),
        ("UK", tag("en-GB")),
        ("German", de_de()),
        ("Swiss", tag("de-CH")),
        ("Japanese", ja_jp()),
        ("ISO", fmlocale::iso()),
        ("Finnish", tag("fi-FI")),
        ("Indian", tag("en-IN")),
        (
            "year first, comma",
            made(fr_fr(), |e| {
                e.date_order = DateOrder::Ymd;
                e.date_sep = '-';
            }),
        ),
        ("French", fr_fr()),
        ("French, dots", fr_custom()),
    ]
}

fn load(bytes: Vec<u8>) -> (Database, File) {
    let file = File::from_bytes(bytes).unwrap();
    (Database::load(&file).unwrap(), file)
}

/// A file of formats `el` with one indexed field of each type, three
/// repetitions each, and the table's and fields' ids.
fn blank(el: El) -> (Database, File, u32, [u32; 4]) {
    let (mut db, mut file) = load(new_file_in("T", el).unwrap());
    let t = db.tables[0].id;
    let ids = TYPES.map(|ty| {
        let mut s = FieldSpec::new(&format!("{ty:?}"), ty);
        s.storage.indexing = Indexing::All;
        s.storage.repetitions = 3;
        db.add_field(&mut file, t, &s).unwrap()
    });
    (db, file, t, ids)
}

fn index(bytes: &[u8], t: u32, f: u32) -> Index {
    read_index(bytes, t, f as u16).unwrap()
}

/// The keys of record `r` in the index of `f`.
fn keys(bytes: &[u8], t: u32, f: u32, r: u32) -> Vec<Vec<u8>> {
    let idx = index(bytes, t, f);
    let of = idx.iter().filter(|(_, ids)| ids.contains(&r));
    of.map(|((_, k), _)| k.clone()).collect()
}

fn number(s: &str) -> Value {
    Value::Number(calc::num::parse(s).unwrap())
}

/// 1.5; 15 June 2021; 1:00:00.5; 1 January 2000 12:00:00.25.
fn values() -> [Value; 4] {
    let ts = calc::value::make_ts(
        calc::value::day_number(2000, 1, 1),
        &calc::num::parse("43200.25").unwrap(),
    );
    [
        number("1.5"),
        Value::Date(calc::value::day_number(2021, 6, 15)),
        Value::Time(calc::num::parse("3600.5").unwrap()),
        Value::Timestamp(ts),
    ]
}

/// The keys of REC-04 §2.2 and §2.3 for [`values`], in a file of any
/// formats.
#[test]
fn keys_are_those_of_the_values_the_file_reads() {
    let want: [&[u8]; 4] = [
        &[0x80, 0x01, 0x26],
        &[0x9F, 0x95, 0x8F, 0x80, 0x00],
        &[0x80, 0x00, 0x00, 0x80, 0x04, 0x47, 0x11, 0x60],
        &[0x9F, 0x40, 0x41, 0x80, 0x05, 0x54, 0x31, 0x13, 0x60],
    ];
    let mut wrong = Vec::new();
    for (who, el) in formats() {
        let (mut db, file, t, ids) = blank(el);
        let r = db.new_record(t).unwrap();
        let rid = db.table(t).unwrap().records[r].id;
        for (f, v) in ids.iter().zip(values()) {
            let text = stored_text(&v, &db.locale);
            db.set_values(t, r, &[(*f, text)]);
        }
        let saved = db.save(&file).unwrap();
        for (i, f) in ids.iter().enumerate() {
            // LOC-01 §2.7: no time can be read where its separator is the
            // decimal one.
            let clash = el.time_sep == el.decimal_sep && i >= 2;
            let got = keys(&saved, t, *f, rid);
            let right = match clash {
                false => got == [want[i].to_vec()],
                true => got.contains(&INVALID_KEY.to_vec()),
            };
            if !right {
                let text = db.stored_rep(t, r, *f, 1);
                wrong.push(format!("{who} {:?} {text:?}: {got:02X?}", TYPES[i]));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// xorshift: the same run every time.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// A text a field of type `TYPES[i]` may hold in `db`'s file: a value in
/// its formats, often with a fraction, a two-digit year, no year, no
/// number or date at all.
fn text(rng: &mut Rng, db: &Database, i: usize) -> String {
    let el = db.file_locale();
    let day = calc::value::day_number(1995 + rng.below(35) as i64, 1, 1) + rng.below(366) as i64;
    let mut secs = format!("{}", rng.below(86_400));
    if rng.below(2) == 0 {
        secs += &format!(".{}", 1 + rng.below(999_999));
    }
    let secs = calc::num::parse(&secs).unwrap();
    let odd = rng.below(8);
    if odd == 0 {
        return [
            "",
            "abc",
            "31/31/2020",
            "13.13",
            "1,2,3",
            "2020-02-30",
            "99:99",
            "1/2/2025 25:00:00",
        ][rng.below(8)]
        .into();
    }
    if odd == 1 && i == 1 {
        let (d, m, y) = (1 + rng.below(28), 1 + rng.below(12), rng.below(100));
        let short = rng.below(2) == 0;
        let parts = match (el.date_order, short) {
            (DateOrder::Dmy, false) => vec![d, m, y],
            (DateOrder::Mdy, false) => vec![m, d, y],
            (DateOrder::Ymd, false) => vec![y, m, d],
            (DateOrder::Dmy, true) => vec![d, m],
            (_, true) => vec![m, d],
        };
        let parts: Vec<String> = parts.iter().map(|p| format!("{p:02}")).collect();
        return parts.join(&el.date_sep.to_string());
    }
    let v = match i {
        0 => {
            let n = rng.below(2_000_000) as f64 - 1_000_000.0;
            number(&format!("{}", n / [1.0, 10.0, 1000.0][rng.below(3)]))
        }
        1 => Value::Date(day),
        2 => Value::Time(secs),
        _ => Value::Timestamp(calc::value::make_ts(day, &secs)),
    };
    stored_text(&v, &db.locale)
}

/// The key of the value the engine reads in `text`; `None` when it reads
/// none.
fn engine_key(text: &str, i: usize, db: &Database) -> Option<Vec<u8>> {
    match typed_in(text, TYPES[i], &db.locale).plain_ref() {
        Value::Number(n) => Some(number_key(n.value())),
        Value::Date(d) => Some(date_key(*d)),
        Value::Time(s) => Some(time_key(calc::value::micros(s))),
        Value::Timestamp(s) => Some(timestamp_key(calc::value::micros(s))),
        _ => None,
    }
}

/// Every field's stored index is the one a full build gives.
fn as_built(bytes: &[u8], t: u32, ids: &[u32], what: &str) {
    for &f in ids {
        let mut full = bytes.to_vec();
        build_index(&mut full, t, f as u16, Lang::Unicode, Layout::default()).unwrap();
        assert_eq!(index(bytes, t, f), index(&full, t, f), "{what}: field {f}");
    }
}

/// Random records added, changed, emptied and deleted, saved each time:
/// the index holds each record under the value the engine reads in the
/// repetition written last (REC-04 §2.5, r27), which a save that changes
/// another field leaves as it is.
#[test]
fn random_edits_keep_the_key_of_the_value_written_last() {
    let mut rng = Rng(0x2026_1229);
    for (who, el) in formats() {
        let (mut db, mut file, t, ids) = blank(el);
        // Per record and field: its repetitions at the last save, and the
        // one its key is of.
        let mut last: HashMap<(u32, u32), ([String; 3], String)> = HashMap::new();
        for step in 0..25 {
            for _ in 0..1 + rng.below(4) {
                let n = db.table(t).unwrap().records.len();
                let r = match rng.below(5) {
                    0 | 1 => db.new_record(t).unwrap(),
                    2 if n > 0 => {
                        let gone = rng.below(n);
                        db.tables[0].records.remove(gone);
                        continue;
                    }
                    _ if n > 0 => rng.below(n),
                    _ => continue,
                };
                let i = rng.below(4);
                for _ in 0..1 + rng.below(2) {
                    let v = text(&mut rng, &db, i);
                    db.set_values(t, r, &[(rep_key(ids[i], 1 + rng.below(3) as u32), v)]);
                }
            }
            let bytes = db.save(&file).unwrap();
            let what = format!("{who}, step {step}");
            for (i, &f) in ids.iter().enumerate() {
                let mut whole = Index::new();
                for r in &db.table(t).unwrap().records {
                    let of = |n| r.values.get(&rep_key(f, n)).cloned().unwrap_or_default();
                    let reps = [1, 2, 3].map(of);
                    let (was, key) = last.entry((r.id, f)).or_default();
                    if *was != reps {
                        let new = (0..3).rfind(|&n| !reps[n].is_empty() && reps[n] != was[n]);
                        let any = || (0..3).rfind(|&n| !reps[n].is_empty());
                        *key = new.or_else(any).map_or("".into(), |n| reps[n].clone());
                        *was = reps;
                    }
                    for k in typed_keys(key, STORED[i], el) {
                        whole.entry((Sub::Whole, k)).or_default().insert(r.id);
                    }
                }
                assert_eq!(index(&bytes, t, f), whole, "{what}: field {f}");
                // No time is read here (LOC-01 §2.7).
                if el.time_sep == el.decimal_sep && i >= 2 {
                    continue;
                }
                for r in &db.table(t).unwrap().records {
                    let v = &last[&(r.id, f)].1;
                    if v.is_empty() {
                        continue;
                    }
                    let got = keys(&bytes, t, f, r.id);
                    let want = engine_key(v, i, &db).unwrap_or(INVALID_KEY.to_vec());
                    assert!(got.contains(&want), "{what}: {v:?} {got:02X?} {want:02X?}");
                    assert!(got.len() == 1 || i == 3, "{what}: {v:?} {got:02X?}");
                }
            }
            file = File::from_bytes(bytes).unwrap();
        }
    }
}

/// Which repetition of a record its key is of: the last one written
/// (REC-04 §2.5), here the first for one record in three.
fn written(r: u32) -> u32 {
    if r.is_multiple_of(3) { 1 } else { 2 }
}

/// A file of formats `el` with `n` records of two repetitions, its indexes
/// built as from formats `keyed`.
fn indexed_as(n: usize, el: El, keyed: El) -> (Vec<u8>, u32, [u32; 4]) {
    let mut rng = Rng(77);
    let (mut db, file, t, ids) = blank(el);
    for _ in 0..n {
        let r = db.new_record(t).unwrap();
        for (i, &f) in ids.iter().enumerate() {
            let (a, b) = (text(&mut rng, &db, i), text(&mut rng, &db, i));
            db.set_values(t, r, &[(f, a), (rep_key(f, 2), b)]);
        }
    }
    let mut bytes = db.save(&file).unwrap();
    for (i, &f) in ids.iter().enumerate() {
        let mut idx = Index::new();
        for r in &db.table(t).unwrap().records {
            for k in keys_of(r, i, f, keyed) {
                idx.entry((Sub::Whole, k)).or_default().insert(r.id);
            }
        }
        write_index(&mut bytes, t, f as u16, &idx, Layout::default()).unwrap();
    }
    (bytes, t, ids)
}

/// The keys the first save leaves record `r`, indexed as French: those of
/// the last repetition that has them in French, unless they are right for
/// one of them.
fn mended(r: &engine::Record, i: usize, f: u32, el: El) -> BTreeSet<Vec<u8>> {
    let was = keys_of(r, i, f, fr_fr());
    let filled = (1..=2).filter_map(|n| r.values.get(&rep_key(f, n)));
    let filled: Vec<&String> = filled.filter(|v| !v.is_empty()).collect();
    let read = |v: &str, el| BTreeSet::from_iter(typed_keys(v, STORED[i], el));
    if filled.is_empty() || filled.iter().any(|v| read(v, el) == was) {
        return was;
    }
    let of = filled.iter().rfind(|v| read(v, fr_fr()) == was);
    read(of.unwrap(), el)
}

/// The keys record `r` has in the index of `f`, read as `el`.
fn keys_of(r: &engine::Record, i: usize, f: u32, el: El) -> BTreeSet<Vec<u8>> {
    keys_at([written(r.id), 3 - written(r.id)], r, i, f, el)
}

/// The keys of the first filled of repetitions `reps`.
fn keys_at(reps: [u32; 2], r: &engine::Record, i: usize, f: u32, el: El) -> BTreeSet<Vec<u8>> {
    let v = |n| r.values.get(&rep_key(f, n)).filter(|v| !v.is_empty());
    let v = reps.into_iter().find_map(v);
    let keys = typed_keys(v.map_or("", String::as_str), STORED[i], el);
    keys.into_iter().collect()
}

/// A file BaseCraft 0.1.2 saved: one save puts every key right, the edited
/// record's and the others', and the next has nothing to do. The record a
/// key is of (REC-04 §2.5: any repetition) and a right index stay.
#[test]
fn the_first_save_puts_the_keys_of_older_versions_right() {
    for (who, el) in formats() {
        // More records than are read at a time, once.
        let n = if who == "US" { 700 } else { 90 };
        let (bytes, t, ids) = indexed_as(n, el, fr_fr());
        let (right, ..) = indexed_as(n, el, el);
        let differ = ids
            .iter()
            .any(|&f| index(&bytes, t, f) != index(&right, t, f));
        assert_eq!(differ, !matches!(who, "French" | "German"), "{who}");
        // Saved with no change, then with one.
        for edit in [false, true] {
            let (mut db, file) = load(bytes.clone());
            let edited = db.table(t).unwrap().records[5].id;
            if edit {
                db.set_values(
                    t,
                    5,
                    &[(ids[0], "7".into()), (rep_key(ids[0], 2), String::new())],
                );
            }
            let saved = db.save(&file).unwrap();
            for (i, &f) in ids.iter().enumerate() {
                let idx = index(&saved, t, f);
                let mut want = Index::new();
                for r in &db.table(t).unwrap().records {
                    // The edited field's key is made anew: that of the
                    // repetition written; the record's others stay.
                    let k = match edit && r.id == edited && i == 0 {
                        true => keys_at([2, 1], r, i, f, el),
                        false => mended(r, i, f, el),
                    };
                    for k in k {
                        want.entry((Sub::Whole, k)).or_default().insert(r.id);
                    }
                }
                let off = idx.iter().find(|(k, ids)| want.get(k) != Some(ids));
                assert!(idx == want, "{who} {:?}, edit {edit}: {off:02X?}", TYPES[i]);
            }
            assert_eq!(fmstore::update::check_layout(&saved).unwrap(), [], "{who}");
            let (db, file) = load(saved.clone());
            assert!(db.save(&file).unwrap() == saved, "{who}: saved again");
        }
        // Right: not a byte changes.
        let (db, file) = load(right.clone());
        assert!(db.save(&file).unwrap() == right, "{who}: right keys");
        // Recover builds them anew in the file's formats.
        let o = fmstore::recover::Options::default();
        let (out, _) = fmstore::recover::recover("f.fmp12", &bytes, &o).unwrap();
        as_built(&out, t, &ids, who);
    }
}

/// A clone holds no formats: the ones its first records are written in are
/// those of their keys.
#[test]
fn a_clone_is_indexed_in_the_formats_it_takes() {
    let us = en_us();
    fmlocale::set_computer_locale(Some(us));
    let (_, file, t, ids) = blank(fr_fr());
    let mut bytes = file.bytes().to_vec();
    let key = fmstore::tree::ItemKey::value(vec![vec![2], vec![13]]);
    fmstore::update::delete(&mut bytes, &key, Layout::default()).unwrap();
    let (mut db, file) = load(bytes);
    assert_eq!(db.file_locale().date_order, DateOrder::Mdy);
    let r = db.new_record(t).unwrap();
    db.set_values(
        t,
        r,
        &[(ids[0], "1.5".into()), (ids[1], "6/15/2021".into())],
    );
    let saved = db.save(&file).unwrap();
    let rid = db.table(t).unwrap().records[r].id;
    assert_eq!(keys(&saved, t, ids[0], rid), [vec![0x80, 0x01, 0x26]]);
    let day = vec![0x9F, 0x95, 0x8F, 0x80, 0x00];
    assert_eq!(keys(&saved, t, ids[1], rid), [day]);
    as_built(&saved, t, &ids, "clone");
}

#[test]
#[ignore = "timing, 60 000 records; run with --release --ignored --nocapture"]
fn perf_first_save_of_a_session() {
    for (who, keyed) in [("wrong", fr_fr()), ("right", en_us())] {
        let (bytes, t, ids) = indexed_as(60_000, en_us(), keyed);
        println!("{who} keys, {} MB", bytes.len() >> 20);
        let time = |what: &str, f: &mut dyn FnMut()| {
            let at = std::time::Instant::now();
            f();
            println!("  {what}: {} ms", at.elapsed().as_millis());
        };
        let (mut db, file) = load(bytes.clone());
        time("repair alone", &mut || {
            let mut b = bytes.clone();
            let n = fmstore::index::repair_typed_indexes(&mut b, Layout::default()).unwrap();
            println!("  {n} keys moved");
        });
        time("declare alone", &mut || {
            fmstore::update::declare(&mut bytes.clone(), Layout::default()).unwrap();
        });
        let mut file = file;
        for save in ["first save", "second save"] {
            db.set_values(t, 5, &[(ids[0], save.len().to_string())]);
            time(save, &mut || {
                file = File::from_bytes(db.save(&file).unwrap()).unwrap();
            });
        }
    }
}

/// Fields given and losing an index, other types, names, repetitions and
/// formulas, with record edits saved or not: a stored index is the one its
/// records give in the file's own formats.
#[test]
fn schema_edits_leave_the_index_of_the_records() {
    use fmp12::schema_edit::{Editor, FieldType};
    let mut rng = Rng(0x2026_1230);
    let kinds = [
        DataType::Number,
        DataType::Date,
        DataType::Time,
        DataType::Timestamp,
        DataType::Text,
    ];
    for (who, el) in formats().into_iter().step_by(2) {
        let (mut db, mut file, t, ids) = blank(el);
        let mut calc = FieldSpec::calculated("c", DataType::Number, "Number");
        calc.storage.indexing = Indexing::All;
        let c = db.add_field(&mut file, t, &calc).unwrap();
        for step in 0..12 {
            for _ in 0..rng.below(4) {
                let n = db.table(t).unwrap().records.len();
                let r = if n == 0 || rng.below(2) == 0 {
                    db.new_record(t).unwrap()
                } else {
                    rng.below(n)
                };
                for (i, f) in ids.iter().enumerate() {
                    let v = text(&mut rng, &db, i);
                    db.set_values(t, r, &[(rep_key(*f, 1 + rng.below(3) as u32), v)]);
                }
            }
            if rng.below(2) == 0 {
                let bytes = db.save(&file).unwrap();
                file = File::from_bytes(bytes).unwrap();
            }
            let f = [ids[0], ids[1], ids[2], ids[3], c][rng.below(5)];
            let mut s = Editor::open(&file).unwrap().field_spec(t, f).unwrap();
            match rng.below(5) {
                0 => s.storage.indexing = Indexing::None,
                1 => s.storage.indexing = Indexing::All,
                2 => s.storage.repetitions = 1 + rng.below(4) as u16,
                3 => s.name = format!("n{step}"),
                _ => {}
            }
            match &mut s.field_type {
                FieldType::Calculated { formula, .. } if rng.below(2) == 0 => {
                    let n = db.table(t).unwrap().field(ids[0]).unwrap().name.clone();
                    *formula = [n.clone(), format!("{n} & \"\""), format!("Length ( {n} )")]
                        [rng.below(3)]
                    .clone();
                }
                FieldType::Normal if rng.below(3) == 0 => s.data_type = kinds[rng.below(5)],
                _ => {}
            }
            db.set_field(&mut file, t, f, &s).unwrap();
            let edited = file.bytes().to_vec();
            let saved = db.save(&file).unwrap();
            for (bytes, when) in [(edited, "edit"), (saved.clone(), "save")] {
                let g = File::from_bytes(bytes).unwrap();
                let tables = fmp12::schema::tables(&g).unwrap();
                for (id, x) in &tables.iter().find(|x| x.id == t).unwrap().fields {
                    if x.indexing() == Indexing::None {
                        assert!(index(g.bytes(), t, *id).is_empty());
                        continue;
                    }
                    let lang = x.store_options().index_lang().lang();
                    let d = fmstore::index::verify_index(
                        g.bytes(),
                        t,
                        *id as u16,
                        lang.unwrap_or(Lang::Unicode),
                    )
                    .unwrap();
                    // A build takes every repetition, a save the one written
                    // last (REC-04 §2.5): no record is left without a key.
                    let has: BTreeSet<u32> =
                        index(g.bytes(), t, *id).into_values().flatten().collect();
                    assert!(
                        d.extra.is_empty() && d.missing.values().all(|r| r.is_subset(&has)),
                        "{who}, step {step}, {when}, {}: {d:?}",
                        x.name
                    );
                }
                let x = &tables.iter().find(|x| x.id == t).unwrap().fields[&f];
                assert_eq!(x.indexing(), s.storage.indexing, "{who} {step} {when}");
            }
            file = File::from_bytes(saved).unwrap();
        }
    }
}
