//! REC-08 §2.2: the entry a container value names, from 128 on, where the
//! digits of its text are the entry's key (`8000` = 128) and BaseCraft
//! wrote the plain number up to 0.1.2 (`80`). No save loses a container
//! for a text read otherwise.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use calc::Value;
use engine::{Database, Stored};
use fmp12::File;
use fmp12::schema::DataType;
use fmp12::schema_edit::FieldSpec;
use fmstore::containers::{Store, Value as Text, read_store_of};

// After the five fields of a new file.
const PIC: u32 = 6;
const NOTE: u32 = 7;

fn content(id: u32) -> Vec<u8> {
    // Some in slices.
    let len = if id.is_multiple_of(50) { 2500 } else { 9 };
    id.to_be_bytes().into_iter().cycle().take(len).collect()
}

/// The digits FileMaker's rule gives: the entry's key.
fn key(id: u32) -> String {
    match id {
        0..128 => format!("{id:02X}\u{E000}"),
        128..16_512 => format!("{:04X}\u{E000}", 0x8000 + id - 128),
        _ => format!("{:06X}\u{E000}", 0xC0_0000 + id - 16_512),
    }
}

/// The digits BaseCraft 0.1.2 wrote.
fn plain(id: u32) -> String {
    format!("{id:02X}\u{E000}")
}

fn save(db: &Database, file: &File) -> (File, Database) {
    let file = File::from_bytes(db.save(file).unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    (file, db)
}

/// A file whose record n holds the container `ids[n]`, written `text`.
fn file_of(ids: &[u32], text: impl Fn(u32) -> String) -> (File, Database) {
    let mut file = File::from_bytes(fmp12::schema_edit::new_file("Items").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    for (id, name, dt) in [
        (PIC, "Pic", DataType::Container),
        (NOTE, "Note", DataType::Text),
    ] {
        let f = db.add_field(&mut file, t, &FieldSpec::new(name, dt));
        assert_eq!(f.unwrap(), id);
    }
    for id in ids {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(PIC, Text::Entry(*id).text())]);
        let s = Stored::new(&format!("{id}.bin"), content(*id));
        db.tables[0].containers.insert(*id, s);
    }
    let (file, _) = save(&db, &file);
    // The texts as asked, whatever this version writes.
    let texts: BTreeMap<u32, _> = (1..)
        .zip(ids)
        .map(|(r, id)| (r, Some(BTreeMap::from([(PIC, text(*id))]))))
        .collect();
    let all: BTreeSet<u32> = texts.keys().copied().collect();
    let change = BTreeMap::from([(t, (all, texts))]);
    let bytes = fmp12::save::save_record_changes(&file, &change, &BTreeMap::new()).unwrap();
    let file = File::from_bytes(bytes).unwrap();
    let db = Database::load(&file).unwrap();
    (file, db)
}

fn store(db: &Database, file: &File) -> Store {
    read_store_of(file.bytes(), db.tables[0].id).unwrap()
}

/// Record → the text in the file.
fn texts(db: &Database, file: &File) -> Vec<String> {
    let recs = fmstore::records::read_records(file.bytes(), db.tables[0].id).unwrap();
    recs.values()
        .map(|r| r.fields[&(PIC as u16)][&1].clone())
        .collect()
}

fn data(db: &Database, r: usize) -> Vec<u8> {
    match db.value(db.tables[0].id, r, PIC) {
        Value::Container(c) => c.data,
        v => panic!("{v:?}"),
    }
}

/// 300 containers, their texts in either form: a change elsewhere loses
/// none, some records deleted take theirs and no other.
#[test]
fn three_hundred_containers_in_either_form_survive_saves() {
    let ids: Vec<u32> = (1..=300).collect();
    for form in [key, plain] {
        let (file, mut db) = file_of(&ids, form);
        let t = db.tables[0].id;
        let (before, was) = (store(&db, &file), texts(&db, &file));
        assert_eq!(before.entries.len(), 300);
        assert_eq!(was[299], form(300));
        db.set_values(t, 199, &[(NOTE, "changed".into())]);
        let (file, mut db) = save(&db, &file);
        assert_eq!(store(&db, &file).entries, before.entries);
        for (r, id) in ids.iter().enumerate() {
            assert_eq!(data(&db, r), content(*id), "container {id}");
        }
        // Only the record written has its text in today's form.
        let mut want = was;
        want[199] = key(200);
        assert_eq!(texts(&db, &file), want);
        // Records 121 to 260 go.
        for _ in 120..260 {
            db.tables[0].records.remove(120);
        }
        let (file, mut db) = save(&db, &file);
        let after = store(&db, &file);
        let kept: Vec<u32> = (1..=120).chain(261..=300).collect();
        assert_eq!(after.entries.keys().copied().collect::<Vec<_>>(), kept);
        assert_eq!((after.count, after.last_id), (160, Some(300)));
        for (r, id) in kept.iter().enumerate() {
            assert_eq!(after.entries[id], before.entries[id]);
            assert_eq!(data(&db, r), content(*id), "container {id}");
        }
        // The last id is not given again by the store's header.
        db.tables[0].records.remove(159);
        let (file, db) = save(&db, &file);
        assert_eq!(store(&db, &file).last_id, Some(300));
    }
}

/// While a value names an entry that is not there, or is not understood,
/// nothing is removed and no count goes down; the value stays, and no new
/// file shows in its place.
#[test]
fn nothing_is_removed_while_a_value_is_in_doubt() {
    let ids: Vec<u32> = (1..=140).collect();
    // As 0.1.2 left them: named, not there; then texts of no known form.
    for odd in [
        key(141),
        plain(141),
        "8\u{E000}".into(),
        "80zz\u{E000}".into(),
    ] {
        let form = |id| if id == 135 { odd.clone() } else { key(id) };
        let (file, mut db) = file_of(&ids, form);
        let t = db.tables[0].id;
        let before = store(&db, &file);
        // Record 10 goes, and nothing names 135.
        db.tables[0].records.remove(9);
        let (file, mut db) = save(&db, &file);
        assert_eq!(store(&db, &file).entries, before.entries, "{odd:?}");
        assert_eq!(texts(&db, &file)[133], odd);
        let r = db.new_record(t).unwrap();
        db.insert_file(t, r, PIC, 1, "new.bin", b"new".to_vec());
        let (file, db) = save(&db, &file);
        assert_eq!(store(&db, &file).entries.len(), 141);
        assert_eq!(data(&db, r), b"new");
        assert_eq!(data(&db, 133), b"", "{odd:?} shows another file");
    }
}

/// `8000` is 128 or, in a file BaseCraft wrote, 32 768: with both there
/// the key is read, and the other stays.
#[test]
fn a_text_with_two_readings_keeps_both_entries() {
    let (file, mut db) = file_of(&[1, 2, 128, 32_768], plain);
    assert_eq!(data(&db, 3), content(128));
    db.tables[0].records.remove(0);
    let (file, db) = save(&db, &file);
    let left: Vec<u32> = store(&db, &file).entries.into_keys().collect();
    assert_eq!(left, [2, 128, 32_768]);
    // Alone, it is the one there.
    let (_, db) = file_of(&[1, 32_768], plain);
    assert_eq!(data(&db, 1), content(32_768));
}

/// Random inserts, deletes, clears, saves and openings while the ids pass
/// each length of the key and of the plain number.
#[test]
fn random_life_across_the_lengths_of_an_id() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for start in [122, 250, 4090, 16_505] {
        for form in [key, plain] {
            // 128 too, which 16 512 was once read as.
            let ids = [1, 128, start];
            let (mut file, mut db) = file_of(&ids, form);
            let t = db.tables[0].id;
            let mut want: Vec<Vec<u8>> = ids.map(content).to_vec();
            for step in 0..60u32 {
                match next(6) {
                    0 if want.len() > 1 => {
                        let r = next(want.len());
                        db.tables[0].records.remove(r);
                        want.remove(r);
                    }
                    1 => {
                        let r = next(want.len());
                        db.set_values(t, r, &[(PIC, String::new())]);
                        want[r] = Vec::new();
                    }
                    2 => {
                        (file, db) = save(&db, &file);
                        let live: BTreeSet<&Vec<u8>> =
                            want.iter().filter(|d| !d.is_empty()).collect();
                        assert_eq!(store(&db, &file).entries.len(), live.len());
                    }
                    _ => {
                        let r = db.new_record(t).unwrap();
                        // Now and then one that is there already.
                        let d = match next(5) {
                            0 if !want[0].is_empty() => want[0].clone(),
                            _ => content(1_000_000 + step),
                        };
                        // One content is shared under one name only.
                        let id = u32::from_be_bytes(d[..4].try_into().unwrap());
                        db.insert_file(t, r, PIC, 1, &format!("{id}.bin"), d.clone());
                        want.push(d);
                    }
                }
                for (r, d) in want.iter().enumerate() {
                    let got = match db.value(t, r, PIC) {
                        Value::Container(c) => c.data,
                        _ => Vec::new(),
                    };
                    assert!(got == *d, "start {start}, step {step}, record {r}");
                }
            }
            let (_, db) = save(&db, &file);
            for (r, d) in want.iter().enumerate().filter(|(_, d)| !d.is_empty()) {
                assert!(data(&db, r) == *d, "start {start}, record {r} at the end");
            }
        }
    }
}

/// A self-contained copy joins two entries of one content only when every
/// value of the one that goes is written again: not one a global names.
#[test]
fn a_self_contained_copy_keeps_what_a_global_names() {
    use fmstore::containers::{self, MemDisk};
    let lay = fmstore::update::Layout::default();
    let (file, db) = file_of(&[1], key);
    let (t, mut bytes) = (db.tables[0].id, file.bytes().to_vec());
    let mut disk = MemDisk::default();
    let mut put = |bytes: &mut Vec<u8>, folder| {
        containers::insert(bytes, t, "a.txt", b"same", folder, &mut disk, lay).unwrap()
    };
    put(&mut bytes, None);
    let outside = put(&mut bytes, Some("T/Pic/"));
    fmstore::records::write_global(&mut bytes, t, PIC as u16, &outside.text(), lay).unwrap();
    let copy = fmstore::copies::self_contained_copy(&bytes, &disk).unwrap();
    let got = containers::read(&copy, t, &outside, &MemDisk::default()).unwrap();
    assert_eq!(got.bytes, b"same");
}
