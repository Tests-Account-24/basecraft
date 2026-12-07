//! Records are read through `fmstore::records` (REC-01 §2.7) as the
//! earlier `fmp12` walker read them: the same record ids, field values,
//! repetitions and modification counts, on every repository fixture,
//! FileMaker's starter templates when installed, the perf fixture when
//! built, and files BaseCraft writes (long values, repetitions, fields
//! from 128 on, ids past 16 512).
//!
//! The earlier walker is kept here, test-only, as the reference.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use fmp12::schema::{self, Table};
use fmp12::{Chunk, File, path_int, save, text};

/// The earlier reader (`schema::raw_values`, `records`,
/// `modification_counts`), as it was before REC-01's integration.
mod old {
    use super::*;

    fn int_value_key(key: u32, table: &Table) -> Option<u32> {
        if key < 0x80 {
            return schema::value_key(&[key as u8], table);
        }
        let v = key - 0x80;
        let (hi, lo) = ((v >> 8) as u8 & 0x7F, v as u8);
        schema::value_key(&[hi, lo], table).or_else(|| schema::value_key(&[hi | 0x80, lo], table))
    }

    fn raw_values(file: &File, table: &Table) -> BTreeMap<u32, BTreeMap<u32, Vec<u8>>> {
        let t = table.id;
        let mut raw: BTreeMap<u32, BTreeMap<u32, Vec<u8>>> = BTreeMap::new();
        file.walk_where(
            |a, b| a == t && b == Some(5),
            |path, c| {
                let [tp, sub, rest @ ..] = path else {
                    return;
                };
                if tp.len() > 2 || path_int(tp) != Some(t) || path_int(sub) != Some(5) {
                    return;
                }
                let (r, rest) = match rest {
                    [rec, rest @ ..] => match save::key_int(rec) {
                        Some(r) => (r, rest),
                        None => return,
                    },
                    _ => return,
                };
                match (rest, c) {
                    ([], Chunk::Kv { key, data }) => {
                        if let Some(k) = int_value_key(*key, table) {
                            raw.entry(r).or_default().insert(k, data.to_vec());
                        }
                    }
                    ([], Chunk::Data(d)) if d.len() >= 3 => {
                        if let Some(k) = schema::value_key(&d[..3], table) {
                            raw.entry(r).or_default().insert(k, d[3..].to_vec());
                        }
                    }
                    ([], Chunk::KvLong { key, data }) if key.len() == 3 => {
                        if let Some(k) = schema::value_key(key, table) {
                            raw.entry(r).or_default().insert(k, data.to_vec());
                        }
                    }
                    ([], Chunk::Marker) => {
                        raw.entry(r).or_default();
                    }
                    ([f], Chunk::Kv { key, data }) if *key >= 1 => {
                        if let Some(k) = schema::value_key(f, table) {
                            let e = raw.entry(r).or_default().entry(k).or_default();
                            if *key == 1 {
                                e.clear();
                            }
                            e.extend_from_slice(data);
                        }
                    }
                    _ => {}
                }
            },
        )
        .unwrap();
        raw
    }

    pub fn records(file: &File, table: &Table) -> schema::Records {
        raw_values(file, table)
            .into_iter()
            .map(|(r, vals)| (r, vals.into_iter().map(|(f, b)| (f, text(&b))).collect()))
            .collect()
    }

    pub fn modification_counts(file: &File, table: u32) -> BTreeMap<u32, u32> {
        let mut counts = BTreeMap::new();
        file.walk_where(
            |a, b| a == table && b == Some(5),
            |path, c| {
                let ([tp, _, _], Chunk::Kv { key: 252, data }) = (path, c) else {
                    return;
                };
                if tp.len() > 2 {
                    return;
                }
                if let (Some([t, 5, _]), Some(r), Some((n, digits))) = (
                    fmp12::int_path(path).as_deref(),
                    save::key_int(path[2]),
                    data.split_first(),
                ) && *t == table
                    && digits.len() == *n as usize
                    && digits.len() <= 4
                {
                    counts.insert(r, digits.iter().fold(0u32, |a, b| a << 8 | *b as u32));
                }
            },
        )
        .unwrap();
        counts
    }
}

fn files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut walk = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR"))];
    let t = std::env::var_os("FMP12_TEMPLATES")
        .map(PathBuf::from)
        .unwrap_or_else(|| r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates".into());
    if t.is_dir() {
        walk.push(t);
    }
    while let Some(d) = walk.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                if !p.ends_with("target") {
                    walk.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "fmp12") {
                out.push(p);
            }
        }
    }
    // The 36 MB fixture of `perf_large_file` (30 000 + 4 × 10 000
    // records), when a run built it.
    let perf = std::env::temp_dir().join("basecraft_perf_fixture_v3.fmp12");
    if perf.is_file() {
        out.push(perf);
    }
    out
}

/// Old and new readers agree on every table of `f`; returns the number of
/// records compared.
fn check(name: &str, f: &File) -> usize {
    let mut n = 0;
    for t in schema::tables(f).unwrap() {
        let old = old::records(f, &t);
        let new = schema::records(f, &t).unwrap();
        assert_eq!(
            old.keys().collect::<Vec<_>>(),
            new.keys().collect::<Vec<_>>(),
            "{name}: {} record ids",
            t.name
        );
        for (i, (r, o)) in old.iter().enumerate() {
            assert_eq!(Some(o), new.get(r), "{name}: {} record {r}", t.name);
            // The single-record reader agrees too (on a sample), except on
            // ids from 16 512 spelled `C0 xx` (BaseCraft before key
            // numbers), which it never read.
            if i % 97 == 0 {
                let alone = schema::record(f, &t, *r).unwrap();
                if alone.is_some() || *r < 16_512 {
                    assert_eq!(
                        alone.as_ref(),
                        Some(o),
                        "{name}: {} record {r} alone",
                        t.name
                    );
                }
            }
        }
        assert_eq!(
            old::modification_counts(f, t.id),
            schema::modification_counts(f, &t).unwrap(),
            "{name}: {} modification counts",
            t.name
        );
        n += old.len();
    }
    n
}

#[test]
fn records_read_through_fmstore_as_before() {
    let mut files_seen = 0;
    let mut records = 0;
    for p in files() {
        // Encrypted fixtures need their passphrase (ear.rs).
        let Ok(f) = File::open(&p) else { continue };
        records += check(&p.display().to_string(), &f);
        files_seen += 1;
    }
    assert!(files_seen > 0);
    println!("{files_seen} files, {records} records compared");
}

/// A file BaseCraft writes: long values (nodes with slices), repetitions,
/// a field from 128 on with repetitions, empty records, ids past 16 512,
/// deletions and modification counts.
#[test]
fn records_basecraft_writes_read_as_before() {
    use fmp12::schema::DataType;
    use fmp12::schema_edit::{Editor, FieldSpec};
    let blank = fmp12::schema_edit::new_file("T").unwrap();
    let mut ed = Editor::open(&File::from_bytes(blank).unwrap()).unwrap();
    let t = ed.table_id("T").unwrap();
    let mut rep = FieldSpec::new("R", DataType::Text);
    rep.storage.repetitions = 5;
    let r = ed.add_field(t, &rep).unwrap();
    let a = ed
        .add_field(t, &FieldSpec::new("A", DataType::Text))
        .unwrap();
    let mut last = a;
    while last < 130 {
        last = ed
            .add_field(t, &FieldSpec::new(&format!("X{last}"), DataType::Text))
            .unwrap();
    }
    let mut big = FieldSpec::new("Big", DataType::Text);
    big.storage.repetitions = 3;
    let b = ed.add_field(t, &big).unwrap();
    assert!(b >= 128);
    let f = File::from_bytes(ed.finish().unwrap()).unwrap();
    let long = "é—x".repeat(900);
    let mut data = schema::Records::new();
    for id in (1..=300u32).chain(16_400..=16_700) {
        let mut v = BTreeMap::new();
        if id % 7 != 0 {
            v.insert(a, format!("a{id}"));
        }
        if id % 100 == 1 {
            v.insert(a, long.clone());
            v.insert(schema::rep_key(r, 2), "two".into());
            v.insert(schema::rep_key(r, 5), long.clone());
            v.insert(b, "big".into());
            v.insert(schema::rep_key(b, 3), "big 3".into());
        }
        data.insert(id, v);
    }
    let f1 =
        File::from_bytes(save::save_records(&f, &[(t, data.clone())].into()).unwrap()).unwrap();
    check("written", &f1);
    // Deletions and edits (modification counts).
    data.retain(|id, _| id % 5 != 0);
    data.get_mut(&16_599).unwrap().insert(a, "edited".into());
    let f2 = File::from_bytes(save::save_records(&f1, &[(t, data)].into()).unwrap()).unwrap();
    let n = check("edited", &f2);
    assert!(n > 450);
}
