//! `File::walk_where` / `walk_table` / `subset` read what a full walk
//! reads: every table's chunks, the security entries, the occurrences,
//! relationships and custom functions, on the blank file, the charts
//! fixture and (when installed) FileMaker's starter templates.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmp12::{Chunk, File, int_path};

fn files() -> Vec<(String, File)> {
    let mut out = vec![
        (
            "blank".to_string(),
            File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap(),
        ),
        (
            "charts".to_string(),
            File::open(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/charts.fmp12"
            ))
            .unwrap(),
        ),
    ];
    let dir = std::env::var_os("FMP12_TEMPLATES")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates".into());
    for t in std::fs::read_dir(dir).into_iter().flatten() {
        for f in std::fs::read_dir(t.unwrap().path()).into_iter().flatten() {
            let f = f.unwrap().path();
            if f.extension().is_some_and(|e| e == "fmp12") {
                out.push((f.display().to_string(), File::open(&f).unwrap()));
            }
        }
    }
    out
}

/// (path, chunk) as text, for the chunks `keep` selects.
fn chunks(
    walk: impl FnOnce(&mut dyn FnMut(&[&[u8]], &Chunk)),
    keep: impl Fn(&[&[u8]]) -> bool,
) -> Vec<String> {
    let mut out = Vec::new();
    walk(&mut |p, c| {
        if keep(p) {
            out.push(format!("{p:?} {c:?}"));
        }
    });
    out
}

#[test]
fn partial_walks_read_what_a_full_walk_reads() {
    for (name, f) in files() {
        let first = |p: &[&[u8]]| int_path(p).and_then(|p| p.first().copied());
        for t in fmp12::schema::tables(&f).unwrap() {
            let full = chunks(
                |g| f.walk(|p, c| g(p, c)).unwrap(),
                |p| first(p) == Some(t.id),
            );
            let part = chunks(
                |g| f.walk_table(t.id, |p, c| g(p, c)).unwrap(),
                |p| first(p) == Some(t.id),
            );
            assert_eq!(full, part, "{name}: table {}", t.id);
            // The record writer's index check, without the records.
            let id = t.id;
            let sub = f
                .subset(|a, b| a == 3 || (a == id && matches!(b, Some(1 | 3))))
                .unwrap();
            assert_eq!(
                fmstore::index::has_indexes(f.bytes(), id),
                fmstore::index::has_indexes(sub.bytes(), id),
                "{name}: indexes of table {id}"
            );
        }
        let under = |e: &fmp12::write::Entry| {
            matches!(
                e.path.first().and_then(|p| fmp12::path_int(p)),
                Some(2 | 23)
            )
        };
        let all: Vec<_> = fmp12::write::entries(&f)
            .unwrap()
            .into_iter()
            .filter(under)
            .collect();
        let part: Vec<_> = fmp12::write::entries_where(&f, |a, _| a == 2 || a == 23)
            .unwrap()
            .into_iter()
            .filter(under)
            .collect();
        assert_eq!(all, part, "{name}: security");
        let sub = f.subset(|a, _| a == 3).unwrap();
        let occ = |b: &[u8]| format!("{:?}", fmstore::occurrences::read_occurrences(b).unwrap());
        assert_eq!(occ(f.bytes()), occ(sub.bytes()), "{name}: occurrences");
        let rel = |b: &[u8]| format!("{:?}", fmstore::relations::read_relationships(b).unwrap());
        assert_eq!(rel(f.bytes()), rel(sub.bytes()), "{name}: relationships");
        let sub = f.subset(|a, _| a == 16).unwrap();
        let cf = |b: &[u8]| {
            format!(
                "{:?}{:?}",
                fmstore::customfunctions::read_custom_function_header(b).unwrap(),
                fmstore::customfunctions::read_custom_functions(b).unwrap()
            )
        };
        assert_eq!(cf(f.bytes()), cf(sub.bytes()), "{name}: custom functions");
    }
}

/// A file with none of the nodes asked for (an fmstore file with a table
/// and no `[2]`, as a recovered file can be): `subset` and the readers
/// built on it end, with what a full read gives, instead of building an
/// index over no leaf without end (a 48 GB allocation).
#[test]
fn subset_of_nothing() {
    use fmstore::tables::{Author, create_table};
    let loose = fmstore::update::Layout {
        leaf: 3000,
        index: 3000,
    };
    let header = fmstore::header::Header::new(0x0400);
    let mut b = fmstore::tree::build_items(header, &[], loose).unwrap();
    let who = Author {
        user: "u",
        account: "Admin",
    };
    create_table(&mut b, "t", who, loose).unwrap();
    let f = File::from_bytes(b).unwrap();
    // The case: nothing under `[2]` nor `[16]`.
    let none = fmp12::write::entries_where(&f, |a, _| a == 2 || a == 16).unwrap();
    assert!(none.is_empty());
    let sub = f.subset(|a, _| a == 16).unwrap();
    assert!(fmstore::customfunctions::read_custom_functions(sub.bytes()).is_ok());
    assert_eq!(
        fmp12::custom_functions::read(&f).unwrap().len(),
        fmstore::customfunctions::read_custom_functions(f.bytes())
            .unwrap()
            .len()
    );
    assert!(fmp12::graph::table_occurrences(&f).is_ok());
    // No entry at all: one header sector, no endless loop.
    let empty = fmp12::write::build(&f.bytes()[..fmp12::SECTOR], &[]).unwrap();
    assert!(!empty.is_empty());
}
