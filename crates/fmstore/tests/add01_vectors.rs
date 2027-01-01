//! ADD-01 v1.0 (add-on packages): a source close to the spec's `AddSrc1`
//! (table `fnd` of 13 fields, occurrence `C`, relationship `C::g =
//! fnd::id`, layout `fnd`, script `ADD1`, 3 records) packaged into a temp
//! folder and checked file by file (D01, D02); installed into a target that
//! already has `fnd`, `C`, `D` (D03), uninstalled (D04); a missing external
//! file (D05); step 96; the xar round trip. Run with `--nocapture` for the
//! summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::Tally;
use fmstore::addons::{
    self, AddonError, CATEGORY, DESCRIPTION, Files, ICONS, LANGS, build_id, create_package,
    install, not_found_alert, read_archive, read_folder, read_strings, string_id,
};
use fmstore::fields::{DataType, NewField, create_field, read_fields};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, NewKind, NewObject, Place, add_object, create_layout, field_record, read_layouts,
    read_objects, text_record,
};
use fmstore::occurrences::{OccDef, SourcePath, add_source, create_occurrence};
use fmstore::record::Record;
use fmstore::records::{WriteWith, create_record_with, record_ids};
use fmstore::relations::{Criterion, Op, RelDef, create_relationship, read_relationships};
use fmstore::runtime::{MemFs, RealFs};
use fmstore::scripts::{
    Calc, FieldRef, ObjRef, ScriptDef, create_script, exit_script, go_to_layout,
    read_script_header, read_scripts, set_field,
};
use fmstore::tables::{Author, OCCURRENCES, TABLES, create_table, read_catalog};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;
use fmstore::xmlimport::{Element, Node, parse};

const WHO: Author<'static> = Author {
    user: "user",
    account: "Admin",
};

const ROOT_UUID: [u8; 16] = [
    0xD8, 0x28, 0xB3, 0xB3, 0x9B, 0x37, 0x88, 0x4A, 0x80, 0x8A, 0x47, 0x42, 0xCF, 0x95, 0xB6, 0x75,
];
const ROOT_UUID_TEXT: &str = "D828B3B3-9B37-884A-808A-4742CF95B675";

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn b(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

fn calc(t: &str) -> Calc {
    let c = fmstore::containers::text_constant(t).unwrap_or_default();
    Calc {
        source: c.clone(),
        exec: c,
    }
}

/// `file` with `extra` items added (and the markers of their nodes).
fn with_items(file: &[u8], extra: Vec<(ItemKey, Vec<u8>)>) -> Vec<u8> {
    let mut m: BTreeMap<ItemKey, Vec<u8>> = ok(scan_items(file)).into_iter().collect();
    for (k, v) in extra {
        for n in 1..k.full.len() {
            m.entry(ItemKey::marker(k.full[..n].to_vec())).or_default();
        }
        m.insert(k, v);
    }
    let items: Vec<_> = m.into_iter().collect();
    ok(build_items(Header::new(0x1000), &items, Layout::default()))
}

const FIELDS: [(&str, DataType); 8] = [
    ("uS", DataType::Text),
    ("n", DataType::Number),
    ("d", DataType::Date),
    ("h", DataType::Time),
    ("ts", DataType::Timestamp),
    ("c", DataType::Container),
    ("id", DataType::Number),
    ("g", DataType::Text),
];

/// The source `AddSrc1`.
fn source() -> Vec<u8> {
    let lay = Layout::default();
    let f = &mut ok(build_items(Header::new(0x1000), &[], lay));
    let t = ok(create_table(f, "fnd", WHO, lay));
    let mut ids = BTreeMap::new();
    for (name, ty) in FIELDS {
        let spec = NewField {
            comment: (name == "g").then(|| "clé <étrangère>".to_string()),
            ..NewField::standard(ty)
        };
        let (id, _) = ok(create_field(f, t.id, name, &spec, WHO, lay));
        ids.insert(name, id);
    }
    let c = ok(create_occurrence(f, "C", &OccDef::new(0, t.id), WHO, lay));
    ok(create_relationship(
        f,
        &RelDef::new(
            c,
            t.occurrence,
            vec![Criterion {
                op: Op::Eq,
                field1: ids["g"],
                field2: ids["id"],
            }],
        ),
        WHO,
        lay,
    ));
    let l = ok(create_layout(
        f,
        "fnd",
        t.occurrence,
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));
    ok(add_object(
        f,
        l,
        NewObject {
            text: Some("Nom & co".into()),
            ..text_record(b(120.0, 10.0, 140.0, 80.0)).into()
        },
        Place::Auto,
        WHO,
        lay,
    ));
    let fr = |occurrence: u32, name: &str| FieldRef {
        occurrence,
        field: ids[name],
    };
    for (i, r) in [fr(t.occurrence, "uS"), fr(c, "n")].into_iter().enumerate() {
        let top = 150.0 + 30.0 * i as f64;
        ok(add_object(
            f,
            l,
            field_record(b(top, 10.0, top + 22.0, 200.0), r, 0, None),
            Place::Auto,
            WHO,
            lay,
        ));
    }
    ok(create_script(
        f,
        &ScriptDef {
            name: "ADD1".into(),
            in_menu: true,
            full_access: false,
            steps: vec![
                go_to_layout(l),
                set_field(fr(t.occurrence, "id"), calc("1")),
                exit_script(None),
            ],
        },
        None,
        WHO,
        lay,
    ));
    for i in 1..=3u16 {
        let mut rec = Record::default();
        let put = |rec: &mut Record, name: &str, v: String| {
            rec.fields.insert(
                u16::try_from(ids[name]).unwrap_or_default(),
                BTreeMap::from([(1, v)]),
            );
        };
        put(&mut rec, "uS", format!("v{i} <&>"));
        put(&mut rec, "id", i.to_string());
        ok(create_record_with(f, t.id, &rec, WriteWith::default(), lay));
    }
    with_items(
        f,
        vec![(
            ItemKey::value(vec![vec![0x17], vec![4], vec![1], vec![0x10]]),
            ROOT_UUID.to_vec(),
        )],
    )
}

/// The target `AddTgt`: `fnd` with occurrences `fnd`, `C`, `D`, a layout
/// `fnd`, a script `S`.
fn target() -> Vec<u8> {
    let lay = Layout::default();
    let f = &mut ok(build_items(Header::new(0x1000), &[], lay));
    let t = ok(create_table(f, "fnd", WHO, lay));
    for n in ["C", "D"] {
        ok(create_occurrence(f, n, &OccDef::new(0, t.id), WHO, lay));
    }
    ok(create_layout(
        f,
        "fnd",
        t.occurrence,
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));
    ok(create_script(
        f,
        &ScriptDef {
            name: "S".into(),
            in_menu: true,
            ..ScriptDef::default()
        },
        None,
        WHO,
        lay,
    ));
    f.clone()
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("basecraft-add01-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    ok(std::fs::create_dir_all(&d));
    d
}

fn els<'a>(e: &'a Element) -> impl Iterator<Item = &'a Element> + 'a {
    e.children.iter().filter_map(|c| match c {
        Node::El(e) => Some(e),
        Node::Text(_) => None,
    })
}

/// Every element below `e` named `name`.
fn all_named<'a>(e: &'a Element, name: &str, out: &mut Vec<&'a Element>) {
    for c in els(e) {
        if c.name == name {
            out.push(c);
        }
        all_named(c, name, out);
    }
}

fn text(files: &Files, name: &str) -> String {
    String::from_utf8(files.get(name).cloned().unwrap_or_default()).unwrap_or_default()
}

fn names(file: &[u8], cat: &[u8; 2]) -> Vec<String> {
    ok(read_catalog(file, cat))
        .entries
        .into_values()
        .map(|e| e.name)
        .collect()
}

#[test]
fn add01_vectors() {
    let mut t = Tally::default();
    let src = source();
    let dir = temp_dir("pkg");
    let src_path = dir.join("AddSrc1.fmp12");

    // D01: the package.
    let folder = ok(create_package(
        &src,
        &src_path,
        &dir,
        "2026-12-02T12:00:00",
        None,
        &mut RealFs,
    ))
    .0;
    let files = read_folder(&folder, &RealFs).unwrap_or_default();
    t.check("D01 folder", folder == dir.join("AddSrc1"), || {
        format!("{folder:?}")
    });
    t.check("D01 38 files", files.len() == 38, || {
        format!("{} files: {:?}", files.len(), files.keys())
    });
    let info = text(&files, "info.json");
    let expected_info = format!(
        "{{\n\t\"GUID\" : \"{ROOT_UUID_TEXT}\",\n\t\"Clients\" : [ \"Pro\" ],\n\t\"Attribution\" : \"Claris\",\n\t\"URL\" : \"https://claris.com\",\n\t\"Icon_Color\" : \"#7F7F7F\",\n\t\"Version\" : \"1.0\",\n\t\"Creation_BuildID\" : \"{}\"\n}}",
        build_id()
    );
    t.check("D01 info.json", info == expected_info, || info.clone());
    t.check(
        "D01 build id is BaseCraft's",
        build_id() != "260010051",
        build_id,
    );
    let expected_lang = format!(
        "{{\n\t\"Title\" : \"AddSrc1\",\n\t\"Description\" : \"{DESCRIPTION}\",\n\t\"Category\" : \"{CATEGORY}\",\n\t\"Features\" : [ ],\n\t\"Optimized\" : [ \"Desktop\", \"Tablet\", \"Mobile\" ]\n}}"
    );
    let langs_ok = LANGS.iter().all(|l| {
        text(&files, &format!("info_{l}.json")) == expected_lang
            && files.get(&format!("{l}.xml")) == files.get("fr.xml")
            && files.get(&format!("records_{l}.xml")) == files.get("records_fr.xml")
    });
    t.check("D01 11 languages, identical", langs_ok, || {
        text(&files, "info_fr.json")
    });
    t.check(
        "D01 icons empty",
        ICONS
            .iter()
            .all(|i| files.get(*i).is_some_and(Vec::is_empty)),
        String::new,
    );

    // D02: the string table.
    let strings_raw = files.get("fr.xml").cloned().unwrap_or_default();
    t.check(
        "D02 BOM",
        strings_raw.starts_with(&[0xEF, 0xBB, 0xBF]),
        String::new,
    );
    let strings = ok(read_strings(&strings_raw));
    let md5_ok = strings.iter().all(|e| {
        let prefix = e.comment.strip_suffix(&e.source).unwrap_or("?");
        e.id == string_id(prefix, &e.source) && e.target == e.source
    });
    t.check(
        "D02 every StringID = prefix + MD5(UTF-16 BE)",
        md5_ok,
        || format!("{strings:?}"),
    );
    let us = "com.fmi.basetable.field.fnd::071B626E14BBE9A4CB644CA81B4CD0A0";
    t.check(
        "D02 uS vector",
        strings.iter().any(|e| e.id == us && e.source == "uS"),
        || format!("{strings:?}"),
    );
    for (prefix, source) in [
        ("com.fmi.basetable.", "fnd"),
        ("com.fmi.basetable.field.fnd::text.", "clé <étrangère>"),
        ("com.fmi.tableoccurrence.", "C"),
        ("com.fmi.layout.", "fnd"),
        ("com.fmi.layoutobject.text.", "Nom & co"),
        ("com.fmi.script.", "ADD1"),
    ] {
        t.check(
            &format!("D02 kind {prefix}"),
            strings
                .iter()
                .any(|e| e.id == string_id(prefix, source) && e.source == source),
            || format!("{strings:?}"),
        );
    }

    // template.xml.
    let template = text(&files, "template.xml");
    let root = ok(parse(&template));
    t.check(
        "D01 template root",
        root.name == "FMAdd_on"
            && root.attr("version") == Some("2.3.0.0")
            && root.attr("UUID") == Some(ROOT_UUID_TEXT)
            && root.attr("File") == Some("AddSrc1.fmp12")
            && root.attr("timestamp") == Some("2026-12-02T12:00:00"),
        || format!("{:?}", root.attrs),
    );
    let add = root
        .all("Structure")
        .next()
        .and_then(|s| s.all("AddAction").next());
    let cats: Vec<&str> = add
        .into_iter()
        .flat_map(els)
        .map(|e| e.name.as_str())
        .collect();
    t.check(
        "D01 template catalogues in order",
        cats == [
            "BaseDirectoryCatalog",
            "BaseTableCatalog",
            "TableOccurrenceCatalog",
            "RelationshipCatalog",
            "CustomMenuCatalog",
            "ScriptCatalog",
            "ThemeCatalog",
            "LayoutCatalog",
        ],
        || format!("{cats:?}"),
    );
    let mut fields = vec![];
    all_named(&root, "Field", &mut fields);
    let mut named = vec![];
    for tag in [
        "BaseTable",
        "TableOccurrence",
        "Layout",
        "Script",
        "FieldReference",
        "TableOccurrenceReference",
    ] {
        all_named(&root, tag, &mut named);
    }
    named.extend(fields.iter().filter(|f| f.attr("name").is_some()));
    t.check(
        "D01 template names are string IDs",
        !named.is_empty()
            && named
                .iter()
                .filter_map(|e| e.attr("name"))
                .all(|n| n.starts_with("com.fmi.")),
        || {
            named
                .iter()
                .filter_map(|e| e.attr("name"))
                .filter(|n| !n.starts_with("com.fmi."))
                .collect::<Vec<_>>()
                .join(", ")
        },
    );
    let n_fields = fields
        .iter()
        .filter(|f| f.attr("fieldtype").is_some())
        .count();
    t.check("D01 template 13 fields", n_fields == 13, || {
        n_fields.to_string()
    });

    // records_<lang>.xml.
    let records = ok(parse(&text(&files, "records_fr.xml")));
    let mut rows = vec![];
    all_named(&records, "Row", &mut rows);
    let mut lists = vec![];
    all_named(&records, "RowList", &mut lists);
    let mut data = vec![];
    all_named(&records, "Data", &mut data);
    let values: Vec<String> = data.iter().map(|d| d.text()).collect();
    t.check(
        "D01 records rows / values",
        rows.len() == 3
            && lists.first().and_then(|l| l.attr("membercount")) == Some("3")
            && values.iter().any(|v| v == "v2 <&>")
            && records.name == "FMAdd_on",
        || format!("{} rows, {values:?}", rows.len()),
    );
    let mut refs = vec![];
    all_named(&records, "FieldReference", &mut refs);
    t.check(
        "D01 cell field reference",
        refs.iter().any(|r| {
            r.attr("name") == Some(us)
                && r.attr("datatype") == Some("Text")
                && r.attr("repetition") == Some("1")
        }),
        || format!("{:?}", refs.first().map(|r| &r.attrs)),
    );

    // The archive.
    let archive = std::fs::read(dir.join("AddSrc1.fmaddon")).unwrap_or_default();
    t.check(
        "D01 xar header",
        archive.get(..8) == Some(b"xar!\x00\x1c\x00\x01"),
        || format!("{:?}", archive.get(..8)),
    );
    let members = ok(fmstore::xar::read(&archive));
    t.check("D01 xar 39 entries", members.len() == 39, || {
        members.len().to_string()
    });
    let from_archive = ok(read_archive(&archive));
    t.check("D01 xar = folder", from_archive == files, String::new);

    // D03: install.
    let mut tgt = target();
    let man = ok(install(
        &mut tgt,
        &from_archive,
        "fr",
        None,
        WHO,
        Layout::default(),
    ))
    .0;
    let tables = names(&tgt, &TABLES);
    let occs = names(&tgt, &OCCURRENCES);
    t.check(
        "D03 base table fnd 2",
        tables == ["fnd", "fnd 2"] && man.tables.len() == 1,
        || format!("{tables:?}"),
    );
    t.check(
        "D03 occurrences fnd 2, C 2",
        occs == ["fnd", "C", "D", "fnd 2", "C 2"],
        || format!("{occs:?}"),
    );
    let new_table = man.tables.first().map_or(0, |x| x.0);
    let occ_id = |n: &str| man.occurrences.iter().find(|o| o.1 == n).map_or(0, |o| o.0);
    let (fnd2, c2) = (occ_id("fnd 2"), occ_id("C 2"));
    let fc = ok(read_fields(&tgt, new_table));
    let order: Vec<String> = fc
        .order
        .values()
        .filter_map(|id| fc.fields.get(id))
        .map(|f| f.name.clone())
        .collect();
    let src_fc = ok(read_fields(&src, 129));
    let src_order: Vec<String> = src_fc
        .order
        .values()
        .filter_map(|id| src_fc.fields.get(id))
        .map(|f| f.name.clone())
        .collect();
    t.check(
        "D03 13 fields in order",
        order.len() == 13 && order == src_order,
        || format!("{order:?} vs {src_order:?}"),
    );
    let fid = |n: &str| fc.fields.values().find(|f| f.name == n).map_or(0, |f| f.id);
    let comment_ok = fc
        .fields
        .values()
        .any(|f| f.name == "g" && f.comment.as_deref() == Some("clé <étrangère>"));
    t.check("D03 field comment", comment_ok, String::new);
    let rels = ok(read_relationships(&tgt));
    let rel_ok = rels.rels.values().any(|r| {
        r.def.occ1 == c2
            && r.def.occ2 == fnd2
            && r.def.criteria
                == [Criterion {
                    op: Op::Eq,
                    field1: fid("g"),
                    field2: fid("id"),
                }]
    });
    t.check("D03 relationship C 2::g = fnd 2::id", rel_ok, || {
        format!(
            "{:?}",
            rels.rels.values().map(|r| &r.def).collect::<Vec<_>>()
        )
    });
    let layouts = ok(read_layouts(&tgt));
    let new_layout = layouts.values().find(|l| l.name == "fnd 2");
    t.check(
        "D03 layout fnd 2 on fnd 2",
        new_layout.is_some_and(|l| l.occurrence() == Some(fnd2)),
        || {
            format!(
                "{:?}",
                layouts.values().map(|l| &l.name).collect::<Vec<_>>()
            )
        },
    );
    let objs = ok(read_objects(&tgt, new_layout.map_or(0, |l| l.id)));
    let related = objs
        .objects
        .iter()
        .filter_map(|o| o.field)
        .any(|f| f.field.occurrence == c2 && f.field.field == fid("n"));
    let label = objs
        .objects
        .iter()
        .any(|o| o.text.as_deref() == Some("Nom & co"));
    t.check(
        "D03 layout objects (C 2::n, text)",
        related && label && objs.objects.len() == 3,
        || format!("{} objects", objs.objects.len()),
    );
    let scripts = ok(read_scripts(&tgt));
    let add1 = scripts.values().find(|s| s.name == "ADD1");
    let last = ok(read_script_header(&tgt)).order.values().last().copied();
    t.check(
        "D03 script ADD1 last",
        add1.is_some_and(|s| Some(s.id) == last),
        || {
            format!(
                "{:?}",
                scripts.values().map(|s| &s.name).collect::<Vec<_>>()
            )
        },
    );
    let go = add1.and_then(|s| s.steps.first());
    t.check(
        "D03 ADD1 Go to Layout fnd 2",
        go.is_some_and(|s| s.reference == Some(ObjRef::Object(new_layout.map_or(0, |l| l.id))))
            && add1.is_some_and(|s| s.steps.len() == 3),
        || format!("{go:?}"),
    );
    t.check(
        "D03 no records imported",
        ok(record_ids(&tgt, new_table)).is_empty() && ok(record_ids(&src, 129)).len() == 3,
        String::new,
    );
    t.check(
        "D03 skipped listed",
        man.skipped
            .iter()
            .any(|s| s == "script ADD1: 2: Set Field: turned off"),
        || format!("{:?}", man.skipped),
    );

    // A layout that is not in the package: what follows Go to Layout would
    // act on another one, so the whole script is off.
    let mut lost = from_archive.clone();
    let whole = text(&lost, "template.xml");
    let edited = whole.replace("<LayoutReference id=\"", "<LayoutReference id=\"9");
    assert_ne!(whole, edited);
    lost.insert("template.xml".into(), edited.into_bytes());
    let mut tgt4 = target();
    ok(install(
        &mut tgt4,
        &lost,
        "fr",
        None,
        WHO,
        Layout::default(),
    ));
    let scripts = ok(read_scripts(&tgt4));
    let add1 = scripts.values().find(|s| s.name == "ADD1");
    t.check(
        "a script that lost where it goes is off",
        add1.is_some_and(|s| s.steps.len() == 3 && s.steps.iter().all(|s| !s.enabled)),
        || format!("{add1:?}"),
    );

    // A second install into a target holding fnd 2: « 3 ».
    let mut tgt2 = target();
    ok(install(
        &mut tgt2,
        &from_archive,
        "fr",
        None,
        WHO,
        Layout::default(),
    ));
    let man3 = ok(install(
        &mut tgt2,
        &from_archive,
        "fr",
        None,
        WHO,
        Layout::default(),
    ))
    .0;
    t.check(
        "🔸 further conflicts get « 3 »",
        man3.tables.first().map(|x| x.1.as_str()) == Some("fnd 3")
            && man3.occurrences.iter().any(|o| o.1 == "C 3"),
        || format!("{:?} {:?}", man3.tables, man3.occurrences),
    );

    // D05: a missing external file.
    let lay = Layout::default();
    let mut broken = src.clone();
    ok(add_source(
        &mut broken,
        "ext",
        &[SourcePath::file("absent")],
        WHO,
        lay,
    ));
    let dir5 = temp_dir("missing");
    let r = create_package(
        &broken,
        &dir5.join("Broken.fmp12"),
        &dir5,
        "",
        None,
        &mut RealFs,
    );
    let empty = std::fs::read_dir(dir5.join("Broken")).map_or(0, Iterator::count) == 0;
    t.check(
        "D05 Introuvable, empty folder",
        r == Err(AddonError::NotFound(not_found_alert("absent")))
            && empty
            && !dir5.join("Broken.fmaddon").exists(),
        || format!("{r:?}"),
    );
    // The same source with the file present.
    ok(std::fs::write(dir5.join("absent.fmp12"), b""));
    let r = create_package(
        &broken,
        &dir5.join("Broken.fmp12"),
        &dir5,
        "",
        None,
        &mut RealFs,
    );
    t.check("D05 found once present", r.is_ok(), || format!("{r:?}"));

    // A host's file cannot be looked for here: it is not missing.
    let mut hosted = src.clone();
    let host = SourcePath {
        scheme: "fmnet".into(),
        dir: "/192.0.2.7/".into(),
        ..SourcePath::file("Clients")
    };
    ok(add_source(&mut hosted, "host", &[host], WHO, lay));
    let mut fs = MemFs::default();
    let (x, m) = (Path::new("/x/H.fmp12"), Path::new("/m"));
    let r = addons::run_step(&hosted, x, Some(m), None, &mut fs);
    t.check("a hosted source is not missing", r.is_ok(), || {
        format!("{r:?}")
    });
    // Step 96 gives the alert of D05 with its error.
    let r = addons::run_step(&broken, x, Some(m), None, &mut fs);
    let alert = Some(not_found_alert("absent"));
    t.check("step 96 alert", r == Err((100, alert)), || format!("{r:?}"));

    // Step 96 (in memory).
    let mut fs = MemFs::default();
    let code = addons::run_step(
        &src,
        Path::new("/x/AddSrc1.fmp12"),
        Some(Path::new("/m")),
        None,
        &mut fs,
    );
    t.check(
        "step 96",
        code.is_ok()
            && fs.files.contains_key(Path::new("/m/AddSrc1.fmaddon"))
            && fs
                .files
                .keys()
                .filter(|p| p.starts_with("/m/AddSrc1"))
                .count()
                == 38,
        || format!("{code:?}, {} files", fs.files.len()),
    );
    let code = addons::run_step(&src, Path::new("/x/AddSrc1.fmp12"), None, None, &mut fs);
    t.check("step 96 without a folder", code.is_err(), || {
        format!("{code:?}")
    });

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir5);
    t.report("ADD-01");
}

#[test]
fn xar_round_trip() {
    let members: Vec<fmstore::xar::Member> = vec![
        ("P".into(), None),
        ("P/a.json".into(), Some(b"{}".to_vec())),
        ("P/empty.png".into(), Some(vec![])),
        (
            "P/big.xml".into(),
            Some("<a>é</a>\n".repeat(3000).into_bytes()),
        ),
    ];
    let x = fmstore::xar::write(&members);
    assert_eq!(fmstore::xar::read(&x), Ok(members));
}

/// ADD-01 v1.1 §2.4.1, T01: text objects in `template.xml` are
/// `<LayoutObject kind="2">` with `<Text><Options>` = the stored 7.1 (0, 2,
/// 8), no `<TextObj>`; the bit-08 text goes to the string table by name.
/// Installed, 7.1 is kept as read (v1.2: bit 08 too; `C::n` does not
/// resolve in the target, so the text stays in name form).
/// T02: the same template in UTF-16 LE with a BOM installs the same.
#[test]
fn t01_t02_text_options() {
    use fmstore::addons::{build_package, text_options, xml_text};
    use fmstore::layouts::{set_text_flags, text_flags};
    let mut src = source();
    let lay = Layout::default();
    let l = ok(read_layouts(&src))
        .values()
        .find(|l| l.name == "fnd")
        .map_or(0, |l| l.id);
    let merge = fmstore::merge::to_stored(&src, None, "MZ <<C::n>>");
    assert!(merge.contains('\u{1}'), "{merge:?}");
    for (i, (text, flags)) in [("Plain2", 2), (merge.as_str(), 8)].into_iter().enumerate() {
        let top = 220.0 + 30.0 * i as f64;
        let mut r = text_record(b(top, 10.0, top + 20.0, 200.0));
        set_text_flags(&mut r, flags);
        let o = NewObject {
            text: Some(text.into()),
            ..r.into()
        };
        ok(add_object(&mut src, l, o, Place::Auto, WHO, lay));
    }
    let files = ok(build_package(&src, "AddSrc1", "2026-12-12T12:00:00", None)).0;
    let template = text(&files, "template.xml");
    assert!(!template.contains("TextObj"), "no TextObj in template.xml");
    let strings: BTreeMap<String, String> = ok(read_strings(&files["fr.xml"]))
        .into_iter()
        .map(|e| (e.id, e.source))
        .collect();
    let root = ok(parse(&template));
    let mut objs = vec![];
    all_named(&root, "LayoutObject", &mut objs);
    let texts: BTreeMap<String, u64> = objs
        .iter()
        .filter(|o| o.attr("kind") == Some("2"))
        .map(|o| {
            let mut d = vec![];
            all_named(o, "Data", &mut d);
            let id = d.first().map(|d| d.text()).unwrap_or_default();
            (strings.get(&id).cloned().unwrap_or(id), text_options(o))
        })
        .collect();
    let want: BTreeMap<String, u64> = [("Nom & co", 0), ("Plain2", 2), ("MZ <<C::n>>", 8)]
        .into_iter()
        .map(|(t, f)| (t.to_string(), f))
        .collect();
    assert_eq!(texts, want, "T01");

    let installed = |files: &Files| {
        let mut tgt = target();
        ok(install(&mut tgt, files, "fr", None, WHO, Layout::default()));
        let l = ok(read_layouts(&tgt))
            .values()
            .find(|l| l.name == "fnd 2")
            .map_or(0, |l| l.id);
        let got: BTreeMap<String, Option<u64>> = ok(read_objects(&tgt, l))
            .objects
            .iter()
            .filter_map(|o| Some((o.text.clone()?, text_flags(o))))
            .collect();
        got
    };
    let want: BTreeMap<String, Option<u64>> = [
        ("Nom & co", Some(0)),
        ("Plain2", Some(2)),
        ("MZ <<C::n>>", Some(8)),
    ]
    .into_iter()
    .map(|(t, f)| (t.to_string(), f))
    .collect();
    assert_eq!(installed(&files), want, "installed from UTF-8");

    // T02: UTF-16 LE with a BOM, `type="Text"` as in the supplied ones.
    let mut utf16 = files.clone();
    let le: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(template.encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    assert_eq!(xml_text(&le).as_deref(), Some(template.as_str()));
    utf16.insert("template.xml".into(), le);
    assert_eq!(installed(&utf16), want, "T02 installed from UTF-16");
    let be: Vec<u8> = [0xFE, 0xFF]
        .into_iter()
        .chain("<a/>".encode_utf16().flat_map(u16::to_be_bytes))
        .collect();
    assert_eq!(xml_text(&be).as_deref(), Some("<a/>"));
}

/// The package `AddSrc1` of T03–T07: layout `fnd` holds, with bit 08,
/// `PZ <<fnd::uS>> Q<<fnd::nope>> R<<zz::uS>> S<<uS>> p={{NuméroPage}}`;
/// layout `PP` holds `Plain <<uS>>` with 7.1 = 0 and
/// `Wrap <<fnd::uS>> <<uS>>` with 7.1 = 2.
fn placeholder_package() -> Files {
    use fmstore::addons::build_package;
    use fmstore::layouts::set_text_flags;
    use fmstore::merge::to_stored;
    let lay = Layout::default();
    let mut src = source();
    let fnd = ok(read_layouts(&src))
        .values()
        .find(|l| l.name == "fnd")
        .map_or(0, |l| l.id);
    let own = ok(read_catalog(&src, &OCCURRENCES))
        .entries
        .into_iter()
        .find(|(_, e)| e.name == "fnd")
        .map(|(id, _)| id);
    let pp = ok(create_layout(
        &mut src,
        "PP",
        own.unwrap_or(0),
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));
    let typed = "PZ <<fnd::uS>> Q<<fnd::nope>> R<<zz::uS>> S<<uS>> p={{NuméroPage}}";
    let stored = to_stored(&src, own, typed);
    let texts = [
        (fnd, stored.as_str(), 8),
        (pp, "Plain <<uS>>", 0),
        (pp, "Wrap <<fnd::uS>> <<uS>>", 2),
    ];
    for (l, text, flags) in texts {
        let mut r = text_record(b(220.0, 10.0, 240.0, 400.0));
        set_text_flags(&mut r, flags);
        let o = NewObject {
            text: Some(text.into()),
            ..r.into()
        };
        ok(add_object(&mut src, l, o, Place::Auto, WHO, lay));
    }
    let files = ok(build_package(&src, "AddSrc1", "2026-12-12T12:00:00", None)).0;
    assert!(
        text(&files, "fr.xml").contains("p={{NuméroPage}}"),
        "name form in the string table"
    );
    files
}

/// ADD-01 v1.2 §2.4.1, §2.5, T03–T06: a package whose layouts `fnd`, `PP`
/// hold texts with bit 08, installed into a target that already has
/// occurrence `fnd` (with a field `uS`) and layouts `fnd`, `PP`. Installed,
/// 7.1 is kept (8, 0); `{{NuméroPage}}` becomes the symbol (T03);
/// `<<fnd::uS>>` binds to the target's own `fnd`, qualified, and `<<uS>>`
/// to the layout's occurrence `fnd 2`, unqualified (T04); `<<fnd::nope>>`
/// and `<<zz::uS>>` stay literal (T05); the layouts are `fnd 2`, `PP 2`,
/// the target's own unchanged, no records (T06).
#[test]
fn t03_t06_install_converts_placeholders() {
    use fmstore::layouts::text_flags;
    use fmstore::merge::{SYM_PAGE, encode_merge};
    use fmstore::scripts::FieldRef;
    let lay = Layout::default();
    let files = placeholder_package();

    let mut tgt = target();
    let (t, occ) = {
        let t = ok(read_catalog(&tgt, &TABLES))
            .entries
            .into_iter()
            .find(|(_, e)| e.name == "fnd");
        let o = ok(read_catalog(&tgt, &OCCURRENCES))
            .entries
            .into_iter()
            .find(|(_, e)| e.name == "fnd");
        (t.map_or(0, |x| x.0), o.map_or(0, |x| x.0))
    };
    let (us, _) = ok(create_field(
        &mut tgt,
        t,
        "uS",
        &NewField::standard(DataType::Text),
        WHO,
        lay,
    ));
    ok(create_layout(
        &mut tgt,
        "PP",
        occ,
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));
    let before = ok(read_layouts(&tgt));
    let m = ok(install(&mut tgt, &files, "fr", None, WHO, lay)).0;
    // T06.
    let after = ok(read_layouts(&tgt));
    let mut names: Vec<&str> = after.values().map(|l| l.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["PP", "PP 2", "fnd", "fnd 2"], "T06");
    for (id, l) in &before {
        assert_eq!(after.get(id).map(|x| &x.name), Some(&l.name), "T06 kept");
    }
    // T04: the installed occurrence `fnd 2` and its field `uS`.
    let (fnd2, _) = m
        .occurrences
        .iter()
        .find(|o| o.1 == "fnd 2")
        .cloned()
        .unwrap_or_default();
    let t2 = m.tables.iter().find(|x| x.1 == "fnd 2").map_or(0, |x| x.0);
    let us2 = ok(read_fields(&tgt, t2))
        .list()
        .iter()
        .find(|f| f.name == "uS")
        .map_or(0, |f| f.id);
    assert!(occ != fnd2 && fnd2 != 0 && us != 0 && us2 != 0);
    let mf = |occurrence, field, q| {
        format!(
            "<<{}>>",
            encode_merge(FieldRef { occurrence, field }, q).unwrap_or_default()
        )
    };
    let want = format!(
        "PZ {} Q<<fnd::nope>> R<<zz::uS>> S{} p={{{{{SYM_PAGE}}}}}",
        mf(occ, us, true),
        mf(fnd2, us2, false)
    );
    let installed = |name: &str| {
        let l = after.values().find(|l| l.name == name).map_or(0, |l| l.id);
        ok(read_objects(&tgt, l))
            .objects
            .iter()
            .filter(|o| {
                o.text
                    .as_deref()
                    .is_some_and(|t| t.starts_with("PZ") || t.starts_with("Plain"))
            })
            .map(|o| (o.text.clone().unwrap_or_default(), text_flags(o)))
            .collect::<Vec<_>>()
    };
    // T03–T05.
    assert_eq!(installed("fnd 2"), [(want, Some(8))], "T03-T05");
    assert_eq!(
        installed("PP 2"),
        [("Plain <<uS>>".to_string(), Some(0))],
        "T03 bit clear"
    );
    // T06: no records.
    assert!(ok(record_ids(&tgt, t2)).is_empty(), "T06 no records");
}

/// ADD-01 v1.3 §2.4.1, T07: the same package installed into a target whose
/// only table, occurrence and layout are `N1`. Nothing is renamed; the
/// qualified `<<fnd::uS>>` and the unqualified `<<uS>>` both bind to the
/// installed occurrence `fnd` (marked as written / not written);
/// `<<fnd::nope>>`, `<<zz::uS>>` stay literal; 7.1 = 2 texts stay literal.
#[test]
fn t07_install_into_target_without_the_names() {
    use fmstore::layouts::text_flags;
    use fmstore::merge::{SYM_PAGE, encode_merge};
    let lay = Layout::default();
    let files = placeholder_package();
    let mut tgt = ok(build_items(Header::new(0x1000), &[], lay));
    let n1 = ok(create_table(&mut tgt, "N1", WHO, lay));
    ok(create_layout(
        &mut tgt,
        "N1",
        n1.occurrence,
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));
    let m = ok(install(&mut tgt, &files, "fr", None, WHO, lay)).0;
    let mut tabs = names(&tgt, &TABLES);
    tabs.sort();
    assert_eq!(tabs, ["N1", "fnd"], "T07 tables");
    let mut occs = names(&tgt, &OCCURRENCES);
    occs.sort();
    assert_eq!(occs, ["C", "N1", "fnd"], "T07 occurrences, none renamed");
    let lays = ok(read_layouts(&tgt));
    let mut ln: Vec<&str> = lays.values().map(|l| l.name.as_str()).collect();
    ln.sort_unstable();
    assert_eq!(ln, ["N1", "PP", "fnd"], "T07 layouts, none renamed");
    let fnd = m
        .occurrences
        .iter()
        .find(|o| o.1 == "fnd")
        .map_or(0, |o| o.0);
    let t = m.tables.iter().find(|x| x.1 == "fnd").map_or(0, |x| x.0);
    let us = ok(read_fields(&tgt, t))
        .list()
        .iter()
        .find(|f| f.name == "uS")
        .map_or(0, |f| f.id);
    assert!(fnd != 0 && fnd != n1.occurrence && us != 0);
    let mf = |q| {
        let r = FieldRef {
            occurrence: fnd,
            field: us,
        };
        format!("<<{}>>", encode_merge(r, q).unwrap_or_default())
    };
    let texts = |name: &str| {
        let l = lays.values().find(|l| l.name == name).map_or(0, |l| l.id);
        ok(read_objects(&tgt, l))
            .objects
            .iter()
            .filter(|o| {
                o.text
                    .as_deref()
                    .is_some_and(|t| ["PZ", "Plain", "Wrap"].iter().any(|p| t.starts_with(p)))
            })
            .map(|o| (o.text.clone().unwrap_or_default(), text_flags(o)))
            .collect::<Vec<_>>()
    };
    let want = format!(
        "PZ {} Q<<fnd::nope>> R<<zz::uS>> S{} p={{{{{SYM_PAGE}}}}}",
        mf(true),
        mf(false)
    );
    assert_eq!(
        texts("fnd"),
        [(want, Some(8))],
        "T07 bound to installed fnd"
    );
    assert_eq!(
        texts("PP"),
        [
            ("Plain <<uS>>".to_string(), Some(0)),
            ("Wrap <<fnd::uS>> <<uS>>".to_string(), Some(2)),
        ],
        "T07 7.1 = 0 / 2 literal"
    );
}

/// A relationship is installed with every criterion of the package, or not
/// at all and listed; an occurrence on another file's table is not made one
/// of the package's table of the same number.
#[test]
fn what_cannot_be_installed_whole_is_left_out_and_listed() {
    let lay = Layout::default();
    let src = source();
    let files = ok(fmstore::addons::build_package(&src, "AddSrc1", "", None)).0;
    let whole = text(&files, "template.xml");
    let relationships = |edited: String| {
        assert_ne!(edited, whole);
        let mut files = files.clone();
        files.insert("template.xml".into(), edited.into_bytes());
        let mut tgt = target();
        let m = ok(install(&mut tgt, &files, "en", None, WHO, lay)).0;
        let made = ok(fmstore::relations::read_relationships(&tgt)).rels.len();
        (made, m)
    };
    let from = whole.find("<JoinPredicate ").unwrap();
    let to = whole.find("</JoinPredicateList>").unwrap();
    let one = &whole[from..to];
    // A second criterion, whole.
    let (n, m) = relationships(whole.replacen(one, &[one, one].concat(), 1));
    assert_eq!(
        (n, m.skipped.iter().any(|s| s.contains("criterion"))),
        (1, false)
    );
    // A second criterion with an unknown operator; the only criterion on a
    // calculation field, which is not installed.
    let other = one.replacen("type=\"Equal\"", "type=\"Other\"", 1);
    for edited in [
        whole.replacen(one, &[one, &other].concat(), 1),
        whole.replace("fieldtype=\"Normal\"", "fieldtype=\"Calculated\""),
    ] {
        let (n, m) = relationships(edited);
        let said = m.skipped.iter().filter(|s| s.contains("criterion")).count();
        assert_eq!((n, said), (0, 1), "{:?}", m.skipped);
    }
    // Occurrence C on table 129 of another file.
    let from = whole.find("<TableOccurrenceCatalog").unwrap();
    let at = from + whole[from..].find("type=\"Local\"").unwrap();
    let mut external = whole.clone();
    external.replace_range(at..at + 12, "type=\"External\"");
    let (n, m) = relationships(external);
    assert_eq!(n, 0);
    let made: Vec<&str> = m.occurrences.iter().map(|o| o.1.as_str()).collect();
    assert_eq!(made, ["fnd 2"]);
    for what in [
        "occurrence C: table of another file",
        "relationship C - fnd: unknown occurrence",
    ] {
        assert!(m.skipped.iter().any(|s| s == what), "{:?}", m.skipped);
    }
}
