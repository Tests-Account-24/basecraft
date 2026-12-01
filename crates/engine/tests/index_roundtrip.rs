//! The app's write path against fmstore's reader: in a file the engine
//! saved, every index on disk answers `postings::lookup` and holds the
//! counters of a fresh `fmstore::index::build_index` (REC-05), for the
//! sub-indexes W4 flags. Fields with a multi-line value are left out: the
//! writer keys their value index per line, as FileMaker does, where
//! `build_index` keys the whole value (see `fmp12::save` `key_lines`,
//! integration side, pending a REC-03a/REC-05 answer).
//! Uses the FileMaker templates (skipped when absent).

// Helpers outside #[test] functions may unwrap, expect and panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use engine::Database;
use fmstore::index::{Lang, Sub, build_index, read_index};
use fmstore::postings::{Counters, lookup, read_counters};
use fmstore::update::Layout;

fn dir() -> Option<PathBuf> {
    let d = PathBuf::from(r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates");
    d.is_dir().then_some(d)
}

/// Checks every index of `bytes`; returns the number of fields checked.
fn check(bytes: &[u8]) -> usize {
    let db = Database::load(&fmp12::File::from_bytes(bytes.to_vec()).unwrap()).unwrap();
    let mut n = 0;
    for t in &db.tables {
        let multi_line = |f: u32| {
            t.records.iter().any(|r| {
                r.values
                    .iter()
                    .any(|(k, v)| fmp12::schema::split_rep_key(*k).0 == f && v.contains('\r'))
            })
        };
        let fc = fmstore::fields::read_fields(bytes, t.id).unwrap();
        for (&id, f) in &fc.fields {
            let (Ok(f16), Some(def)) = (u16::try_from(id), f.definition) else {
                continue;
            };
            let saved = read_index(bytes, t.id, f16).unwrap();
            if saved.is_empty() || multi_line(id) {
                continue;
            }
            let o = def.options();
            let lang = o.index_lang().lang().unwrap_or(Lang::Unicode);
            let mut fresh = bytes.to_vec();
            build_index(&mut fresh, t.id, f16, lang, Layout::default()).unwrap();
            let built = read_index(&fresh, t.id, f16).unwrap();
            let flagged: Vec<Sub> = [(o.value_index(), Sub::Whole), (o.word_index(), Sub::Words)]
                .into_iter()
                .filter_map(|(on, s)| on.then_some(s))
                .collect();
            let kept = |s: &Sub| flagged.is_empty() || flagged.contains(s);
            let what = format!("{} field {id}", t.name);
            for ((sub, key), ids) in built.iter().filter(|((s, _), _)| kept(s)) {
                assert_eq!(&lookup(bytes, t.id, f16, *sub, key).unwrap(), ids, "{what}");
            }
            for k in saved.keys() {
                assert!(built.contains_key(k) && kept(&k.0), "{what}: extra {k:?}");
            }
            let (stored, theirs) = (
                read_counters(bytes, t.id, f16).unwrap(),
                read_counters(&fresh, t.id, f16).unwrap(),
            );
            for (i, sub) in [Sub::Whole, Sub::Words].into_iter().enumerate() {
                if kept(&sub) && theirs[i].is_some() {
                    assert_eq!(stored[i], theirs[i], "{what}: counters {sub:?}");
                    assert_eq!(stored[i], Some(Counters::of(&built, sub)), "{what}");
                }
            }
            n += 1;
        }
    }
    n
}

#[test]
fn saved_indexes_match_a_fresh_build() {
    let Some(d) = dir() else { return };
    let mut checked = 0;
    for name in ["Contacts", "Tasks", "Inventory"] {
        let file = fmp12::File::open(d.join(name).join("en.fmp12")).unwrap();
        let mut db = Database::load(&file).unwrap();
        // Add a record and edit one in every table, with words, a number
        // and an empty value.
        for ti in 0..db.tables.len() {
            let t = db.tables[ti].id;
            let fields: Vec<(u32, String)> = db.tables[ti]
                .fields
                .iter()
                .filter(|f| f.calc.is_none() && !f.def.global())
                .take(3)
                .zip(["Café crème 12", "42", ""])
                .map(|(f, v)| (f.id, v.to_string()))
                .collect();
            if let Some(r) = db.new_record(t) {
                db.set_values(t, r, &fields);
                db.set_values(t, 0, &fields);
            }
        }
        let bytes = db.save(&file).unwrap();
        checked += check(&bytes);
    }
    assert!(checked > 0, "no index checked");
}
