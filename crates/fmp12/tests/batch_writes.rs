//! The batch writers against the ways they replaced, on a temporary copy
//! of `fixtures/charts.fmp12` with a table of 900 records added:
//! - many changed records written by `save_record_changes` (records read
//!   in one batch) and by `save_records` (every record read and compared);
//! - schema edits that reach records and indexes made by `Editor::open`
//!   (records and indexes kept apart) and `Editor::open_whole` (all
//!   entries together, as before);
//! - `scan_under_each` and `scan_under` for each record.
//!
//! Both results reopened: same bytes, records, schema, and the STO-03c
//! layout check finds nothing.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use fmp12::schema::{self, DataType, Indexing};
use fmp12::schema_edit::{Editor, FieldSpec};
use fmp12::{File, save};

/// The fixture copied to a temporary file and opened from there.
fn fixture() -> File {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/charts.fmp12");
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("basecraft_batch_{}_{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("charts.fmp12");
    std::fs::copy(src, &p).unwrap();
    let f = File::open(&p).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    f
}

/// Reopens `bytes` with the checks of opening and STO-03c's layout rules.
fn reopen(bytes: &[u8]) -> File {
    fmstore::header::Header::open(bytes).unwrap();
    let v = fmstore::update::check_layout(bytes).unwrap();
    assert!(v.is_empty(), "{v:?}");
    File::from_bytes(bytes.to_vec()).unwrap()
}

/// The file's entries, with the 16 bytes of every key-216 UUID zeroed.
fn uuids_masked(bytes: &[u8]) -> Vec<fmp12::write::Entry> {
    let mut es = fmp12::write::entries(&File::from_bytes(bytes.to_vec()).unwrap()).unwrap();
    for e in &mut es {
        if e.item.len() == 19 && e.item[..3] == [6, 216, 16] {
            e.item[3..].fill(0);
        }
    }
    es
}

/// Every table's schema and records.
fn contents(f: &File) -> String {
    let tables = schema::tables(f).unwrap();
    let mut out = format!("{tables:?}");
    for t in &tables {
        out += &format!("{:?}", schema::records(f, t).unwrap());
    }
    out
}

/// The fixture with table "Batch": text (indexed), number (indexed) and
/// date fields, and 900 records.
fn with_records() -> (File, u32, [u32; 3]) {
    let mut ed = Editor::open(&fixture()).unwrap();
    let (t, _, _) = ed.add_table("Batch").unwrap();
    let mut name = FieldSpec::new("Name", DataType::Text);
    name.storage.indexing = Indexing::All;
    let mut n = FieldSpec::new("N", DataType::Number);
    n.storage.indexing = Indexing::All;
    let fs = [
        ed.add_field(t, &name).unwrap(),
        ed.add_field(t, &n).unwrap(),
        ed.add_field(t, &FieldSpec::new("D", DataType::Date))
            .unwrap(),
    ];
    let f = reopen(&ed.finish().unwrap());
    let records: schema::Records = (1..=900).map(|r| (r, values(r, &fs, "first"))).collect();
    let bytes = save::save_records(&f, &BTreeMap::from([(t, records)])).unwrap();
    (reopen(&bytes), t, fs)
}

fn values(r: u32, fs: &[u32; 3], tag: &str) -> BTreeMap<u32, String> {
    BTreeMap::from([
        (
            fs[0],
            format!("{tag} record {r} {}", "x".repeat((r % 40) as usize)),
        ),
        (fs[1], format!("{}", r * 7)),
        (fs[2], format!("{}/{}/2024", 1 + r % 12, 1 + r % 28)),
    ])
}

#[test]
fn batch_scan_reads_what_each_scan_reads() {
    let (f, t, _) = with_records();
    let tp = save::path_elem(t);
    // Every record, absent ones, and other nodes, out of order.
    let mut prefixes: Vec<Vec<Vec<u8>>> = (0..=1000)
        .rev()
        .map(|r| vec![tp.clone(), vec![5], save::path_elem(r)])
        .collect();
    prefixes.extend([
        vec![tp.clone()],
        vec![vec![3]],
        vec![vec![4], vec![5]],
        vec![],
    ]);
    let each = fmstore::tree::scan_under_each(f.bytes(), &prefixes).unwrap();
    for (p, items) in prefixes.iter().zip(each) {
        assert_eq!(
            items,
            fmstore::tree::scan_under(f.bytes(), p).unwrap(),
            "{p:?}"
        );
    }
}

#[test]
fn many_records_written_alike() {
    let (f, t, fs) = with_records();
    let old = schema::records(
        &f,
        schema::tables(&f)
            .unwrap()
            .iter()
            .find(|x| x.id == t)
            .unwrap(),
    )
    .unwrap();
    // 600 changed, 50 deleted, 30 added.
    let mut all = old.clone();
    let mut changed = BTreeMap::new();
    for r in (1..=900).filter(|r| r % 3 != 0) {
        let v = values(r, &fs, "second");
        all.insert(r, v.clone());
        changed.insert(r, Some(v));
    }
    for r in (3..=150).step_by(3) {
        all.remove(&r);
        changed.insert(r, None);
    }
    for r in 901..=930 {
        let v = values(r, &fs, "new");
        all.insert(r, v.clone());
        changed.insert(r, Some(v));
    }
    let ids: BTreeSet<u32> = all.keys().copied().collect();
    let new =
        save::save_record_changes(&f, &BTreeMap::from([(t, (ids, changed))]), &BTreeMap::new())
            .unwrap();
    let whole = save::save_records(&f, &BTreeMap::from([(t, all.clone())])).unwrap();
    assert!(new == whole, "the two writers differ");
    let (a, b) = (reopen(&new), reopen(&whole));
    assert_eq!(contents(&a), contents(&b));
    let table = schema::tables(&a)
        .unwrap()
        .into_iter()
        .find(|x| x.id == t)
        .unwrap();
    assert_eq!(schema::records(&a, &table).unwrap(), all);
}

#[test]
fn schema_edits_written_alike() {
    let (f, t, fs) = with_records();
    let edits = |mut ed: Editor| -> Vec<u8> {
        let added = ed
            .add_field(t, &FieldSpec::new("Added", DataType::Text))
            .unwrap();
        ed.rename_field(t, added, "Renamed").unwrap();
        // Indexed number to text: its index goes (SCH-02 §2.5).
        let mut n = ed.field_spec(t, fs[1]).unwrap();
        n.data_type = DataType::Text;
        ed.set_field(t, fs[1], &n).unwrap();
        // Its values in every record go.
        ed.delete_field(t, fs[2]).unwrap();
        let (t2, _, _) = ed.add_table("Other").unwrap();
        ed.add_field(t2, &FieldSpec::new("A", DataType::Text))
            .unwrap();
        ed.add_value_list("List", &fmp12::valuelists::Source::Custom("a\rb".into()))
            .unwrap();
        ed.delete_table(t2, true).unwrap();
        ed.finish().unwrap()
    };
    let new = edits(Editor::open(&f).unwrap());
    let old = edits(Editor::open_whole(&f).unwrap());
    // New fields get random UUIDs (key 216): the rest is the same, byte
    // for byte, page for page.
    assert_eq!(new.len(), old.len());
    let (x, y) = (uuids_masked(&new), uuids_masked(&old));
    let first = x.iter().zip(&y).position(|(a, b)| a != b);
    assert!(
        x.len() == y.len() && first.is_none(),
        "the two editors differ at {:?}",
        first.map(|i| (&x[i], &y[i]))
    );
    let (a, b) = (reopen(&new), reopen(&old));
    assert_eq!(contents(&a), contents(&b));
    // The deleted field's values are gone, the others stay.
    let table = schema::tables(&a)
        .unwrap()
        .into_iter()
        .find(|x| x.id == t)
        .unwrap();
    let recs = schema::records(&a, &table).unwrap();
    assert_eq!(recs.len(), 900);
    assert!(
        recs.values()
            .all(|v| !v.contains_key(&fs[2]) && v.contains_key(&fs[0]))
    );

    // The table deleted with its records and indexes.
    let gone = |mut ed: Editor| -> Vec<u8> {
        ed.delete_table(t, true).unwrap();
        ed.finish().unwrap()
    };
    let (new, old) = (
        gone(Editor::open(&f).unwrap()),
        gone(Editor::open_whole(&f).unwrap()),
    );
    assert!(new == old, "the two editors differ");
    let a = reopen(&new);
    assert!(!schema::tables(&a).unwrap().iter().any(|x| x.id == t));
    let tp = save::path_elem(t);
    assert!(
        fmstore::tree::scan_under(a.bytes(), &[tp])
            .unwrap()
            .is_empty()
    );
}
