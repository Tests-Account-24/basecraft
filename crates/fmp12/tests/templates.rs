//! Parses every .fmp12 starter template shipped with a local FileMaker Pro
//! install. Those files are Claris property and never committed; the test is
//! a no-op when they are absent (e.g. on CI). Override with FMP12_TEMPLATES.

// Helpers outside #[test] functions may unwrap, expect and panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

/// Every `<dir>/<template>/<lang>.fmp12`.
fn template_files(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for t in std::fs::read_dir(dir).unwrap() {
        let Ok(files) = std::fs::read_dir(t.unwrap().path()) else {
            continue;
        };
        for f in files {
            let f = f.unwrap().path();
            if f.extension().is_some_and(|e| e == "fmp12") {
                out.push(f);
            }
        }
    }
    out.sort();
    out
}

fn template_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("FMP12_TEMPLATES")
        .map(PathBuf::from)
        .unwrap_or_else(|| r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates".into());
    dir.is_dir().then_some(dir)
}

/// How many `40` end the last leaf, less the depth they close.
fn surplus_pops(file: &[u8]) -> i64 {
    use fmstore::stream::{Event, decode, end_path};
    let last = fmstore::tree::leaf_starts(file).unwrap().last().unwrap().1;
    let page = fmstore::pages::Page::read(file, last).unwrap();
    let is = decode(page.data()).unwrap();
    let pops = is.iter().rev().take_while(|i| i.event == Event::Pop);
    let n = pops.count();
    n as i64 - end_path(&is[..is.len() - n]).len() as i64
}

/// A new file closes its last leaf as FileMaker's do.
#[test]
fn a_new_files_end_is_closed() {
    let new = fmp12::schema_edit::new_file("New").unwrap();
    assert_eq!(surplus_pops(&new), 1);
}

#[test]
fn all_templates_parse() {
    let Some(dir) = template_dir() else {
        eprintln!("no FileMaker templates found, skipping");
        return;
    };
    let mut n = 0;
    for f in template_files(&dir) {
        {
            let file = fmp12::File::open(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            // FileMaker declares every node (docs/FORMAT.md).
            let nodes = fmstore::tree::undeclared_nodes(file.bytes()).unwrap();
            assert!(nodes.is_empty(), "{}: {nodes:?}", f.display());
            assert_eq!(surplus_pops(file.bytes()), 1, "{}", f.display());
            file.walk(|_, _| {})
                .unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            let tables = fmp12::schema::tables(&file).unwrap();
            assert!(!tables.is_empty(), "{}: no tables", f.display());
            assert!(
                tables
                    .iter()
                    .all(|t| !t.name.is_empty() && !t.fields.is_empty())
            );
            n += 1;
        }
    }
    assert!(n > 0);
    eprintln!("{n} templates parsed");
}

#[test]
fn contacts_schema_en() {
    let Some(dir) = template_dir() else { return };
    let file = fmp12::File::open(dir.join("Contacts").join("en.fmp12")).unwrap();
    let tables = fmp12::schema::tables(&file).unwrap();
    let names: Vec<_> = tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names[..4],
        ["Contacts", "Addresses", "Phone Numbers", "Email Addresses"]
    );
    assert_eq!(tables[0].fields[&1].name, "First Name");
    assert_eq!(file.creator(), "Pro 12.0");
}

#[test]
fn summary_fields_and_break_fields() {
    use fmp12::schema::{Summary, SummaryOp};
    let Some(dir) = template_dir() else { return };
    let summary = |tpl: &str, table: &str, field: &str| {
        let file = fmp12::File::open(dir.join(tpl).join("en.fmp12")).unwrap();
        let tables = fmp12::schema::tables(&file).unwrap();
        let t = tables.iter().find(|t| t.name == table).unwrap();
        let f = t.fields.values().find(|f| f.name == field).unwrap();
        let s = f.summary().unwrap();
        (s, t.fields[&s.field].name.clone())
    };
    let (s, target) = summary("Assets", "Assets", "Total");
    assert_eq!((s.op, target.as_str()), (SummaryOp::Total, "Price"));
    let (s, target) = summary("Meetings", "Topics", "Number of Topics");
    assert_eq!((s.op, target.as_str()), (SummaryOp::Count, "Subject"));
    let bytes = fmp12::schema::Field::summary_bytes(Summary {
        op: SummaryOp::Maximum,
        field: 5,
    });
    let f = fmp12::schema::Field {
        options: vec![3, 2],
        summary_raw: bytes,
        ..Default::default()
    };
    assert_eq!(f.summary().unwrap().op, SummaryOp::Maximum);

    // Contact List: leading sub-summary by Contacts::Initial.
    let file = fmp12::File::open(dir.join("Contacts").join("en.fmp12")).unwrap();
    let tables = fmp12::schema::tables(&file).unwrap();
    let l = fmp12::layouts::layouts(&file)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Contact List")
        .unwrap();
    let p = l
        .parts
        .iter()
        .find(|p| p.kind == fmp12::layouts::part::LEADING_SUB_SUMMARY)
        .unwrap();
    let (to, field) = p.break_field.unwrap();
    assert_eq!(to as u64, l.table_occurrence & 0xFFF);
    assert_eq!(tables[0].fields[&field].name, "Initial");
}

#[test]
fn rewrite_preserves_content() {
    let Some(dir) = template_dir() else { return };
    for name in ["Contacts", "Tasks", "Assets"] {
        let file = fmp12::File::open(dir.join(name).join("en.fmp12")).unwrap();
        let before = fmp12::write::entries(&file).unwrap();
        let bytes = fmp12::write::rewrite(&file).unwrap();
        let again = fmp12::File::from_bytes(bytes).unwrap();
        let after = fmp12::write::entries(&again).unwrap();
        assert_eq!(before.len(), after.len(), "{name}");
        assert!(before == after, "{name}: content differs after rewrite");
        assert_eq!(
            fmp12::schema::tables(&again).unwrap(),
            fmp12::schema::tables(&file).unwrap()
        );
        eprintln!(
            "{name}: {} entries, {} → {} sectors",
            before.len(),
            file.sector_count(),
            again.sector_count()
        );
    }
}

/// FileMaker's own pages, leaves and index pages, decode and re-encode
/// byte for byte with the encoder the writer uses (`fmstore::stream`,
/// shortest forms).
#[test]
fn sectors_reencode_byte_for_byte() {
    use fmstore::stream::{decode, decode_index, encode};
    let Some(dir) = template_dir() else { return };
    let mut n = 0;
    for f in template_files(&dir) {
        let file = fmp12::File::open(&f).unwrap();
        for id in 1..=file.sector_count() {
            let Some(page) = fmstore::pages::Page::at(file.bytes(), id) else {
                continue;
            };
            let data = page.data();
            let instrs = match page.kind() {
                0 => decode(data),
                _ => decode_index(data),
            }
            .unwrap();
            let events: Vec<_> = instrs.into_iter().map(|i| i.event).collect();
            assert!(
                encode(&events).unwrap() == data,
                "{} sector {id}",
                f.display()
            );
            n += 1;
        }
    }
    assert!(n > 0);
    eprintln!("{n} sectors re-encoded");
}

#[test]
fn locales() {
    use fmp12::schema::DateOrder::*;
    let Some(dir) = template_dir() else { return };
    let l = |lang: &str| {
        let f = fmp12::File::open(dir.join("Meetings").join(format!("{lang}.fmp12"))).unwrap();
        fmp12::schema::locale(&f).unwrap()
    };
    let en = l("en");
    assert_eq!(
        (en.language, en.date_order, en.am.as_str()),
        (21, Mdy, " AM")
    );
    assert_eq!(en.pm, " PM");
    let fr = l("fr");
    assert_eq!(
        (fr.date_order, fr.decimal, fr.thousands),
        (Dmy, ',', '\u{A0}')
    );
    assert!(fr.am.is_empty());
    let de = l("de");
    assert_eq!((de.date_order, de.date_separator), (Dmy, '.'));
    assert_eq!(l("ja").date_order, Ymd);
    assert_eq!((l("sv").date_order, l("sv").date_separator), (Ymd, '-'));
}

/// LAY-03 v1.10 V55: locale header byte 24 = 5 is refused with the
/// « version 1.0 » message; 3 and 4 read as 0 (M-D-Y), 2 as Y-M-D.
#[test]
fn date_order_byte() {
    use fmp12::schema::DateOrder::*;
    let blank = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/blank.fmp12")).unwrap();
    // The French header (§2.11): `00000018`, `00F3`, `00`.
    let at = blank
        .windows(7)
        .position(|w| w == [0, 0, 0, 0x18, 0, 0xF3, 0])
        .unwrap();
    let with = |b: u8| {
        let mut f = blank.clone();
        f[at + 24] = b;
        fmp12::schema::locale(&fmp12::File::from_bytes(f).unwrap())
    };
    assert_eq!(with(1).unwrap().date_order, Dmy);
    assert_eq!(with(2).unwrap().date_order, Ymd);
    assert_eq!(with(3).unwrap().date_order, Mdy);
    assert_eq!(with(4).unwrap().date_order, Mdy);
    assert!(matches!(
        with(5),
        Err(fmp12::Error::Header(
            fmstore::header::HeaderError::UnsupportedVersion
        ))
    ));
}

/// `write::sort_key` reproduces FileMaker's store order on every template.
#[test]
fn entries_are_in_store_order() {
    let Some(dir) = template_dir() else { return };
    for f in template_files(&dir) {
        let file = fmp12::File::open(&f).unwrap();
        let mut es = fmp12::write::entries(&file).unwrap();
        fmp12::write::drop_leftovers(&mut es);
        for w in es.windows(2) {
            let (a, b) = (fmp12::write::sort_key(&w[0]), fmp12::write::sort_key(&w[1]));
            assert!(a <= b, "{}: {:02x?} > {:02x?}", f.display(), w[0], w[1]);
        }
    }
}

/// Every calculation of every template field (calculated fields, auto-enter
/// and validation calculations): compiling its decompiled text gives back
/// FileMaker's token stream (key 5) and compiled form (key 6).
#[test]
fn field_calculations_recompile() {
    use std::collections::BTreeMap;
    let Some(dir) = template_dir() else {
        eprintln!("no FileMaker templates found, skipping");
        return;
    };
    let (mut ok, mut total, mut fails) = (0, 0, Vec::new());
    for f in template_files(&dir) {
        let file = fmp12::File::open(&f).unwrap();
        let names = fmp12::calc::FileNames::load(&file).unwrap();
        // Nodes under a field definition: key → value (long values sit in
        // sub-nodes [5] / [6], keys 1…n).
        let mut kv: BTreeMap<Vec<u32>, BTreeMap<u32, Vec<u8>>> = BTreeMap::new();
        file.walk(|path, c| {
            let (Some(p), fmp12::Chunk::Kv { key, data }) = (fmp12::int_path(path), c) else {
                return;
            };
            if p.len() >= 5 && p[0] >= 128 && p[1..3] == [3, 5] {
                kv.entry(p)
                    .or_default()
                    .entry(*key)
                    .or_default()
                    .extend_from_slice(data);
            }
        })
        .unwrap();
        for (p, m) in &kv {
            let Some(k4) = m.get(&4) else { continue };
            let long = |k: u32| {
                let mut q = p.clone();
                q.push(k);
                kv.get(&q).map(|s| {
                    s.range(1..)
                        .flat_map(|(_, v)| v.clone())
                        .collect::<Vec<u8>>()
                })
            };
            let k5 = m.get(&5).cloned().or_else(|| long(5));
            let k6 = m.get(&6).cloned().or_else(|| long(6));
            let (Some(k5), Some(k6)) = (k5, k6) else {
                continue;
            };
            let ctx = fmp12::calc::context(k4).unwrap_or(0);
            total += 1;
            let src = fmp12::calc::decompile(&k5, ctx, &names).unwrap();
            let c = fmp12::calc::compile(&src, ctx, &names)
                .unwrap_or_else(|e| panic!("{}: {src:?}: {e}", f.display()));
            let exotic = src
                .chars()
                .any(|c| c as u32 >= 0x100 && !(0x2000..0x2080).contains(&(c as u32)));
            let same_text =
                fmp12::calc::decompile(&c.tokens, ctx, &names).as_deref() == Ok(src.as_str());
            if c.tokens == k5 && c.compiled == k6 || exotic && same_text {
                ok += 1;
            } else {
                fails.push(format!(
                    "{}: {src:?}\n  {:02x?}\n  {:02x?}",
                    f.display(),
                    c.compiled,
                    k6
                ));
            }
        }
    }
    for x in fails.iter().take(10) {
        eprintln!("{x}");
    }
    eprintln!("{ok}/{total} template field calculations recompile");
    assert!(total > 0 && fails.is_empty());
}

/// Name indexes `[cat].[1].[1]` of every template: each key is the
/// collation key of the name it indexes (when its characters are known).
#[test]
fn name_index_keys_match_collation() {
    use std::collections::BTreeMap;
    let Some(dir) = template_dir() else { return };
    let (mut ok, mut unknown) = (0, 0);
    for f in template_files(&dir) {
        let file = fmp12::File::open(&f).unwrap();
        let mut names: BTreeMap<(Vec<u32>, u32), String> = BTreeMap::new();
        let mut keys: Vec<(Vec<u32>, Vec<u8>, u32)> = Vec::new();
        file.walk(|path, c| {
            let Some(p) = fmp12::int_path(path) else {
                return;
            };
            match c {
                fmp12::Chunk::Kv { key: 16, data } if p.len() >= 2 && p[p.len() - 2] == 5 => {
                    names.insert(
                        (p[..p.len() - 2].to_vec(), p[p.len() - 1]),
                        fmp12::text(data),
                    );
                }
                fmp12::Chunk::KvLong { key, data }
                    if p.len() >= 2 && p[p.len() - 2..] == [1, 1] =>
                {
                    let id = fmp12::graph::to_ref(data)
                        .or_else(|| data.get(1..).and_then(fmp12::path_int))
                        .unwrap_or(0);
                    keys.push((p[..p.len() - 2].to_vec(), key.to_vec(), id));
                }
                _ => {}
            }
        })
        .unwrap();
        for (cat, key, id) in keys {
            // Fonts ([25]) may repeat a name and append a counter.
            if cat == [25] {
                continue;
            }
            let Some(name) = names.get(&(cat.clone(), id)) else {
                continue;
            };
            match fmp12::collate::name_key(name) {
                Some(mut k) => {
                    // A second object with the same name (layouts "-"): the
                    // key gets its id appended.
                    if k != key {
                        k.extend(fmp12::save::path_elem(id));
                    }
                    assert_eq!(k, key, "{}: {cat:?} {name:?}", f.display());
                    ok += 1;
                }
                None => unknown += 1,
            }
        }
    }
    eprintln!("{ok} name keys match, {unknown} names with unknown characters");
    assert!(ok > 0);
}

/// Schema edits on every English template: a new table with fields of each
/// kind (one calculation refers to another table), a renamed and a deleted
/// field. The file reads back with its records intact.
#[test]
fn schema_edits_round_trip() {
    use fmp12::schema::{DataType, SummaryOp};
    use fmp12::schema_edit::{Editor, FieldSpec, FieldType};
    let Some(dir) = template_dir() else { return };
    for f in template_files(&dir)
        .into_iter()
        .filter(|f| f.file_name().is_some_and(|n| n == "en.fmp12"))
    {
        let file = fmp12::File::open(&f).unwrap();
        let before = fmp12::schema::tables(&file).unwrap();
        let first = &before[0];
        let records = fmp12::schema::records(&file, first).unwrap();
        let tos = fmp12::graph::table_occurrences(&file).unwrap();
        let first_to = tos.iter().find(|o| o.base_table == first.id).unwrap();
        let (fid, fdef) = first.fields.iter().next().unwrap();
        let mut ed = Editor::open(&file).unwrap();
        let (t, _, layout) = ed.add_table("BaseCraft Test").unwrap();
        assert!(layout.is_some(), "{}", f.display());
        ed.add_field(t, &FieldSpec::new("N", DataType::Number))
            .unwrap();
        let other = format!("{}::{}", first_to.name, fdef.name);
        let calc = FieldSpec::calculated("C", DataType::Text, &format!("N & {other}"));
        ed.add_field(t, &calc).unwrap();
        let n = ed.field_id(t, "N").unwrap();
        ed.add_field(t, &FieldSpec::summary("S", SummaryOp::Count, n))
            .unwrap();
        ed.add_field(t, &FieldSpec::new("Gone", DataType::Date))
            .unwrap();
        let gone = ed.field_id(t, "Gone").unwrap();
        ed.delete_field(t, gone).unwrap();
        ed.rename_field(t, n, "Number").unwrap();
        // Renaming a template field keeps every option of it.
        ed.rename_field(first.id, *fid, "Renamed by BaseCraft")
            .unwrap();
        let out = fmp12::File::from_bytes(ed.finish().unwrap()).unwrap();
        let renamed = &fmp12::schema::tables(&out).unwrap()[0].fields[fid];
        assert_eq!(renamed.name, "Renamed by BaseCraft");
        assert_eq!(renamed.options, fdef.options, "{}", f.display());
        assert_eq!(renamed.comment, fdef.comment);
        let after = fmp12::schema::tables(&out).unwrap();
        assert_eq!(after.len(), before.len() + 1);
        let nt = after.iter().find(|x| x.id == t).unwrap();
        let names: Vec<&str> = nt.fields.values().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["Number", "C", "S"], "{}", f.display());
        assert_eq!(fmp12::schema::records(&out, first).unwrap(), records);
        let ed = Editor::open(&out).unwrap();
        let c = ed.field_spec(t, ed.field_id(t, "C").unwrap()).unwrap();
        assert_eq!(
            c.field_type,
            FieldType::Calculated {
                formula: format!("Number & {}::Renamed by BaseCraft", first_to.name),
                // CAL-03 §2.2: it uses a related field.
                stored: false,
                context: None,
                skip_empty: false,
            }
        );
        assert_eq!(*fid, *first.fields.keys().next().unwrap());
    }
}

/// The options of every field, relationship and value list confirmed with no change: only the next serial value (SCH-03 §2.2 `0C`)
/// and who made the change are written.
#[test]
fn confirmed_options_change_nothing() {
    use fmp12::schema_edit::Editor;
    use fmstore::tree::{Item, scan_items};
    let Some(dir) = template_dir() else { return };
    for f in template_files(&dir)
        .into_iter()
        .filter(|f| f.file_name().is_some_and(|n| n == "en.fmp12"))
    {
        let file = fmp12::File::open(&f).unwrap();
        let mut ed = Editor::open(&file).unwrap();
        for t in fmp12::schema::tables(&file).unwrap() {
            for (id, x) in &t.fields {
                let at = format!("{} {}::{}", f.display(), t.name, x.name);
                let spec = ed.field_spec(t.id, *id);
                let spec = spec.unwrap_or_else(|e| panic!("{at}: {e}"));
                let set = ed.set_field(t.id, *id, &spec);
                set.unwrap_or_else(|e| panic!("{at}: {e}"));
            }
        }
        for r in ed.relationships() {
            let spec = ed.relationship_spec(r.id).unwrap();
            ed.set_relationship(r.id, &spec).unwrap();
        }
        for v in ed.value_lists() {
            ed.set_value_list(v.id, &v.name, &v.source).unwrap();
        }
        let out = ed.finish().unwrap();
        let read = |b: &[u8]| -> std::collections::BTreeSet<Item> {
            scan_items(b).unwrap().into_iter().collect()
        };
        let (was, now) = (read(file.bytes()), read(&out));
        for i in was.symmetric_difference(&now) {
            let k = i.0.full.last().map_or(&[][..], |k| k);
            // SCH-04 §2.9: the dependency index `[3].[17].[1].[14]`, dropped
            // with a relationship's change, is FileMaker's to rebuild.
            let uses = matches!(&i.0.full[..], [a, b, c, d, ..]
                if a[..] == [3] && b[..] == [17] && c[..] == [1] && d[..] == [14]);
            assert!(
                uses || matches!(k, [0xFC] | [0xFC, 1 | 2] | [0x0C]),
                "{}: {i:02X?}",
                f.display()
            );
        }
    }
}
