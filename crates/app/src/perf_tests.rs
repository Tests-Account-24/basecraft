//! Timings on a large synthetic file (15 tables of 60–150 fields, 20
//! occurrences and relationships, 20 layouts, 30 000 + 4 × 10 000
//! records): opening it, Manage Database, a record commit, OK.
//! `cargo test -p basecraft --release perf_large_file -- --ignored --nocapture`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use crate::App;
use fmp12::schema::{DataType, Indexing};
use fmp12::schema_edit::{Editor, FieldSpec, RelationshipSpec};
use std::time::Instant;

/// The fixture's bytes, built through the schema editor and
/// `Database::save` as Manage Database and import do.
pub(crate) fn big_file() -> Vec<u8> {
    let blank = fmp12::schema_edit::new_file("T0").unwrap();
    let mut ed = Editor::open(&fmp12::File::from_bytes(blank).unwrap()).unwrap();
    let mut tables = vec![(ed.table_id("T0").unwrap(), ed.occurrence_id("T0").unwrap())];
    for i in 1..15 {
        let (t, to, _) = ed.add_table(&format!("T{i}")).unwrap();
        tables.push((t, to));
    }
    let mut keys = Vec::new();
    for (i, (t, _)) in tables.iter().enumerate() {
        let n = 60 + i * 6;
        // Indexes on the small tables only: building the index of 10 000
        // records takes BaseCraft minutes (see the report).
        let indexed = |mut f: FieldSpec| {
            if i >= 5 {
                f.storage.indexing = Indexing::All;
            }
            f
        };
        let key = ed
            .add_field(*t, &indexed(FieldSpec::new("Id", DataType::Number)))
            .unwrap();
        keys.push(key);
        for j in 1..n {
            let spec = match j % 10 {
                0 => FieldSpec::calculated(&format!("C{j}"), DataType::Number, "Id * 2"),
                1..=3 => FieldSpec::new(&format!("N{j}"), DataType::Number),
                4 => FieldSpec::new(&format!("D{j}"), DataType::Date),
                5 if j < 20 => indexed(FieldSpec::new(&format!("F{j}"), DataType::Text)),
                _ => FieldSpec::new(&format!("F{j}"), DataType::Text),
            };
            ed.add_field(*t, &spec).unwrap();
        }
    }
    let mut tos: Vec<(u32, u32)> = tables.iter().map(|(t, to)| (*to, *t)).collect();
    for (i, &(t, _)) in tables.iter().take(5).enumerate() {
        let to = ed.add_occurrence(t, &format!("T{i} bis")).unwrap();
        tos.push((to, t));
    }
    let key_of = |t: u32| keys[tables.iter().position(|x| x.0 == t).unwrap()];
    for i in 1..tos.len() {
        let (a, ta) = tos[i - 1];
        let (b, tb) = tos[i];
        ed.add_relationship(&RelationshipSpec::equal(a, key_of(ta), b, key_of(tb)))
            .unwrap();
    }
    for (i, (to, _)) in tos.iter().take(5).enumerate() {
        ed.new_layout(*to, &format!("Extra {i}")).unwrap();
    }
    let file = fmp12::File::from_bytes(ed.finish().unwrap()).unwrap();
    println!("schema built");
    let mut db = engine::Database::load(&file).unwrap();
    for (i, t) in db.tables.iter_mut().enumerate() {
        let n = match i {
            0 => 30_000,
            1..=4 => 10_000,
            _ => 100,
        };
        let fields: Vec<_> = t
            .fields
            .iter()
            .filter(|f| f.calc.is_none())
            .map(|f| (f.id, f.data_type))
            .collect();
        for r in 0..n {
            let id = t.new_record();
            let rec = &mut t.records[id];
            for (k, (f, ty)) in fields.iter().enumerate() {
                // About 25 values a record.
                if k >= 20 && (r + k) % 8 != 0 {
                    continue;
                }
                let v = match ty {
                    DataType::Number => format!("{}", r * 7 + k),
                    DataType::Date => format!("{}/{}/2024", 1 + r % 12, 1 + k % 28),
                    _ => format!("Value {r} of field {k}"),
                };
                rec.values.insert(*f, v);
            }
        }
    }
    db.save(&file).unwrap()
}

fn ms(t: Instant) -> u128 {
    t.elapsed().as_millis()
}

/// Where the time of the shared readers and writers goes.
fn breakdown(d: &crate::Doc) {
    let f = &d.file;
    // Each reader on a fresh image (nothing read before).
    let time = |what: &str, run: &dyn Fn(&fmp12::File)| {
        let f = fmp12::File::from_bytes(d.file.bytes().to_vec()).unwrap();
        let t = Instant::now();
        run(&f);
        println!("  {what}: {} ms", ms(t));
    };
    time("one empty walk", &|f| f.walk(|_, _| {}).unwrap());
    time("graph::table_occurrences", &|f| {
        fmp12::graph::table_occurrences(f).unwrap();
    });
    time("graph::relationships", &|f| {
        fmp12::graph::relationships(f).unwrap();
    });
    time("layouts::layouts", &|f| {
        fmp12::layouts::layouts(f).unwrap();
    });
    time("theme::themes", &|f| {
        fmp12::theme::themes(f).unwrap();
    });
    time("valuelists", &|f| {
        fmp12::valuelists::value_lists(f).unwrap();
    });
    time("security::accounts", &|f| {
        fmp12::security::accounts(f).unwrap();
    });
    time("security::privilege_sets", &|f| {
        fmp12::security::privilege_sets(f).unwrap();
    });
    time("Security::load", &|f| {
        fmp12::security::Security::load(f).unwrap();
    });
    time("schema::locale", &|f| {
        fmp12::schema::locale(f).unwrap();
    });
    time("file_options::read_data_entry", &|f| {
        let _ = fmstore::file_options::read_data_entry(f.bytes());
    });
    time("custom_functions::read", &|f| {
        fmp12::custom_functions::read(f).unwrap();
    });
    time("containers::layout_pictures", &|f| {
        fmp12::containers::layout_pictures(f).unwrap();
    });
    time("records of the 30 000-record table", &|f| {
        let t = fmp12::schema::tables(f).unwrap();
        fmp12::schema::records(f, &t[0]).unwrap();
    });
    let f = &fmp12::File::from_bytes(f.bytes().to_vec()).unwrap();
    let time = |what: &str, run: &dyn Fn()| {
        let t = Instant::now();
        run();
        println!("  {what}: {} ms", ms(t));
    };
    time("unreached_leaves", &|| {
        f.unreached_leaves();
    });
    time("write::entries", &|| {
        fmp12::write::entries(f).unwrap();
    });
    time("schema::tables", &|| {
        fmp12::schema::tables(f).unwrap();
    });
    time("Database::load", &|| {
        engine::Database::load(f).unwrap();
    });
    time("script::Engine::load", &|| {
        script::Engine::load(f).unwrap();
    });
    time("triggers", &|| {
        fmp12::triggers::triggers(f).unwrap();
    });
    time("Database::save", &|| {
        d.db.save(f).unwrap();
    });
    time("saved_bytes", &|| {
        crate::saved_bytes(d, None).unwrap();
    });
    // One record changed: the record writer's parts.
    let t0 = d.db.tables[0].id;
    let mut db = d.db.clone();
    let fid = db.tables[0]
        .fields
        .iter()
        .find(|x| x.name == "F6")
        .unwrap()
        .id;
    db.set_values(t0, 5, &[(fid, "other".into())]);
    time("Database::save, one record changed", &|| {
        db.save(f).unwrap();
    });
    time("entries + sort + build", &|| {
        let mut e = fmp12::write::entries(f).unwrap();
        fmp12::write::sort(&mut e);
        fmp12::write::build(&f.bytes()[..fmp12::SECTOR], &e).unwrap();
    });
    time("update_indexes (table 0, one record)", &|| {
        let mut b = f.bytes().to_vec();
        let one = [5].into();
        fmstore::index::update_indexes(
            &mut b,
            f.bytes(),
            t0,
            &one,
            fmstore::update::Layout::default(),
        )
        .unwrap();
    });
}

#[test]
#[ignore = "timing; run with --release --ignored --nocapture"]
fn perf_large_file() {
    // Built once, kept between runs (the same bytes every time).
    let cache = std::env::temp_dir().join("basecraft_perf_fixture_v3.fmp12");
    if !cache.exists() {
        let t = Instant::now();
        let bytes = big_file();
        println!("fixture built in {} ms", ms(t));
        std::fs::write(&cache, &bytes).unwrap();
    }
    let dir = std::env::temp_dir().join("basecraft_perf");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Big.fmp12");
    std::fs::copy(&cache, &path).unwrap();
    println!(
        "fixture: {} MB",
        std::fs::metadata(&path).unwrap().len() >> 20
    );

    let mut app = App::default();
    let t = Instant::now();
    app.load_path(&path);
    println!("open file: {} ms", ms(t));
    assert!(app.doc.is_some(), "{:?}", app.error);
    let records: usize = app
        .doc
        .as_ref()
        .unwrap()
        .db
        .tables
        .iter()
        .map(|t| t.records.len())
        .sum();
    println!("records: {records}");
    breakdown(app.doc.as_ref().unwrap());

    // Preview pages of the 30 000-record table on its first layout.
    {
        let d = app.doc.as_ref().unwrap();
        let t0 = d.db.tables[0].id;
        let l =
            d.db.layouts
                .iter()
                .find(|l| {
                    d.db.table_of((l.table_occurrence & 0xFFF) as u32)
                        .is_some_and(|t| t.id == t0)
                })
                .unwrap();
        let found: Vec<usize> = (0..d.db.tables[0].records.len()).collect();
        let t = Instant::now();
        let pages = print::paginate(&d.db, l, &found, &[], &print::Paper::a4());
        println!(
            "preview pages of {} records: {} pages, {} ms",
            found.len(),
            pages.len(),
            ms(t)
        );
    }

    // Commit one record, then the autosave flush.
    let (tid, f) = {
        let d = app.doc.as_mut().unwrap();
        let t = &d.db.tables[0];
        let f = t.fields.iter().find(|f| f.name == "F5").unwrap().id;
        (t.id, f)
    };
    app.doc
        .as_mut()
        .unwrap()
        .db
        .set_values(tid, 3, &[(f, "changed".into())]);
    app.editing = Some((tid, 3));
    app.dirty = true;
    let t = Instant::now();
    assert!(app.commit_record());
    println!("  commit_record: {} ms", ms(t));
    app.flush();
    let commit = ms(t);
    println!("commit one record + autosave: {commit} ms");
    assert!(!app.dirty, "{:?}", app.error);
    // Written in place (STO-03c §2.4): well under the 2 s target.
    assert!(commit < 2000, "commit took {commit} ms");

    let t = Instant::now();
    app.open_manage_database();
    println!("open Manage Database: {} ms", ms(t));
    assert!(app.manage_db.is_some(), "{:?}", app.error);

    // Edits in the dialog (field added and renamed, a table, a value
    // list), then OK.
    let mut dlg = app.manage_db.take().unwrap();
    let all = Instant::now();
    let t = Instant::now();
    let added = dlg
        .edit(move |ed| ed.add_field(tid, &FieldSpec::new("Added", DataType::Text)))
        .unwrap();
    println!("Manage Database: add a field: {} ms", ms(t));
    let t = Instant::now();
    dlg.edit(move |ed| ed.rename_field(tid, added, "Renamed"))
        .unwrap();
    println!("Manage Database: rename the field: {} ms", ms(t));
    let t = Instant::now();
    dlg.edit(|ed| ed.add_table("Added table")).unwrap();
    println!("Manage Database: add a table: {} ms", ms(t));
    let t = Instant::now();
    dlg.edit(|ed| {
        ed.add_value_list(
            "Added list",
            &fmp12::valuelists::Source::Custom("a\rb".into()),
        )
    })
    .unwrap();
    println!("Manage Database: add a value list: {} ms", ms(t));
    let t = Instant::now();
    app.commit_manage_database(&dlg).unwrap();
    println!("Manage Database OK: {} ms", ms(t));
    let t = Instant::now();
    app.flush();
    println!("autosave after OK: {} ms", ms(t));
    println!("Manage Database sequence, edits to saved: {} ms", ms(all));
    assert!(!app.dirty, "{:?}", app.error);
    let d = app.doc.as_ref().unwrap();
    assert_eq!(d.db.tables[0].records.len(), 30_000);
    assert_eq!(
        d.db.tables[0].records[3].values.get(&f).map(String::as_str),
        Some("changed")
    );

    // Replace Field Contents of `Id` over the 30 000 records: the stored
    // calculations `C… = Id * 2` follow (CAL-03).
    let d = app.doc.as_mut().unwrap();
    let t = &d.db.tables[0];
    let id = t.field_by_name("Id").unwrap().id;
    let c = t.field_by_name("C10").unwrap().id;
    let all: Vec<usize> = (0..t.records.len()).collect();
    for (auto, v) in [(false, "21"), (true, "22")] {
        let with = engine::replace::ReplaceWith::Value(v.into());
        let t = Instant::now();
        engine::replace::replace_field_contents(&mut d.db, tid, &all, id, &with, auto).unwrap();
        println!(
            "Replace Field Contents over {} records (auto-enter {auto}): {} ms",
            all.len(),
            ms(t)
        );
    }
    assert_eq!(d.db.value(tid, 29_999, c).to_text(), "44");
    let t = Instant::now();
    app.dirty = true;
    app.flush();
    println!("autosave after the replace: {} ms", ms(t));
    let _ = std::fs::remove_dir_all(&dir);
}
