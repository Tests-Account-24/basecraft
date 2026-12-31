//! The app's write path against fmstore's reader: in a file the engine
//! saved, every index on disk answers `postings::lookup` and holds the
//! counters of a fresh `fmstore::index::build_index` (REC-05), for the
//! sub-indexes W4 flags. Multi-line values are keyed once per line by
//! fmstore itself (REC-05 v1.2), as FileMaker does.
//! Uses the FileMaker templates (skipped when absent), and a file built here.

// Helpers outside #[test] functions may unwrap, expect and panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use engine::Database;
use fmp12::schema::{DataType, Indexing};
use fmp12::schema_edit::{FieldSpec, new_file_in};
use fmstore::fields::{SideKeys, set_options};
use fmstore::index::{Lang, Sub, build_index, read_index};
use fmstore::options::{IndexLang, Options};
use fmstore::postings::{Counters, lookup, read_counters};
use fmstore::tables::Author;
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
        let fc = fmstore::fields::read_fields(bytes, t.id).unwrap();
        for (&id, f) in &fc.fields {
            let (Ok(f16), Some(def)) = (u16::try_from(id), f.definition) else {
                continue;
            };
            let saved = read_index(bytes, t.id, f16).unwrap();
            if saved.is_empty() {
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
        // Add a record and edit one in every table, with multi-line words, a number
        // and an empty value.
        for ti in 0..db.tables.len() {
            let t = db.tables[ti].id;
            let fields: Vec<(u32, String)> = db.tables[ti]
                .fields
                .iter()
                .filter(|f| f.calc.is_none() && !f.def.global())
                .take(3)
                .zip(["Café crème\r12\r\rCafé", "42", ""])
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

/// A field indexed for its words alone (as after a find in FileMaker) and
/// empty in every record has no index on disk (REC-05 V8). A value typed in
/// it later is indexed all the same, also after the last one was cleared.
#[test]
fn a_value_typed_in_an_empty_field_is_indexed() {
    let load = |bytes: Vec<u8>| {
        let file = fmp12::File::from_bytes(bytes).unwrap();
        (Database::load(&file).unwrap(), file)
    };
    let (mut db, mut file) = load(new_file_in("T", fmlocale::en_us()).unwrap());
    let t = db.tables[0].id;
    let [name, note] = [("Name", Indexing::All), ("Note", Indexing::None)].map(|(n, indexing)| {
        let mut f = FieldSpec::new(n, DataType::Text);
        f.storage.indexing = indexing;
        db.add_field(&mut file, t, &f).unwrap()
    });
    for n in ["Ada Fern", "Ben Moss", "Cora Reed"] {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(name, n.into())]);
    }
    let mut bytes = db.save(&file).unwrap();
    let words = Options::PLAIN
        .with_word_index(true)
        .with_index_lang(IndexLang::Known(Lang::English));
    let who = Author {
        user: "user1ab",
        account: "Admin",
    };
    let side = SideKeys::default();
    set_options(&mut bytes, t, note, words, &side, who, Layout::default()).unwrap();
    (db, file) = load(bytes);
    let typed: [(usize, &str, &[u32]); 5] = [
        (1, "two words", &[2]),
        (0, "one", &[1, 2]),
        (1, "", &[1]),
        (0, "", &[]),
        (2, "back again", &[3]),
    ];
    for (r, text, with) in typed {
        db.set_values(t, r, &[(note, text.into())]);
        (db, file) = load(db.save(&file).unwrap());
        let index = read_index(file.bytes(), t, note as u16).unwrap();
        let ids: BTreeSet<u32> = index.into_values().flatten().collect();
        assert_eq!(ids, with.iter().copied().collect(), "{text:?}");
        // Name's index stays right too.
        let fields = 1 + usize::from(!with.is_empty());
        assert_eq!(check(file.bytes()), fields, "{text:?}");
    }
}
