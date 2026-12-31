//! IO-07 v1.2 (Save a Copy as XML): a synthetic file close to the spec's
//! `x7` (1 table of 18 fields, 3 occurrences, 2 relationships, value
//! lists, scripts, 3 layouts, 1 external source), exported, then checked
//! for the §2.2 form, the catalogue order, annex A's inventory for the
//! parts present, the `D8` UUIDs and the §3 vectors X01–X08; then a copy
//! with the §2.5 additions for X09–X15. `hash` is ignored. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::Tally;
use fmstore::fields::{DataType, Kind, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, NewKind, NewObject, Place, add_object, create_layout, field_record, portal_record,
    text_record,
};
use fmstore::menus::{NewMenu, OPTIONS_OBSERVED, create_menu};
use fmstore::occurrences::{OccDef, SourcePath, add_source, create_occurrence};
use fmstore::relations::{Criterion, Op, RelDef, create_relationship};
use fmstore::runtime::{FileSystem, Runtime};
use fmstore::scripts::{
    Calc, FieldRef, ScriptDef, create_script, exit_script, go_to_field, go_to_layout,
    perform_script, set_variable,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;
use fmstore::valuelists::{FieldRef as VlField, VlDef, create_value_list};
use fmstore::xmlcopy::{Options, save_as_xml, step_name, uuid_text};

const WHO: Author<'static> = Author {
    user: "user",
    account: "Admin",
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn calc(t: &str) -> Calc {
    let c = fmstore::containers::text_constant(t).unwrap_or_default();
    Calc {
        source: c.clone(),
        exec: c,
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

struct X7 {
    file: Vec<u8>,
    table: u32,
    fnd: u32,
    c: u32,
}

/// The test file (§3), as near as this crate's writers allow.
fn x7() -> X7 {
    let lay = Layout::default();
    let f = &mut ok(build_items(Header::new(0x1000), &[], lay));
    let t = ok(create_table(f, "fnd", WHO, lay));
    let mut ids = BTreeMap::new();
    // 5 default fields + 8 standard + 5 calculations = 18.
    for (name, ty) in [
        ("t", DataType::Text),
        ("n", DataType::Number),
        ("d", DataType::Date),
        ("h", DataType::Time),
        ("ts", DataType::Timestamp),
        ("c", DataType::Container),
        ("id", DataType::Number),
        ("g", DataType::Text),
    ] {
        let (id, _) = ok(create_field(
            f,
            t.id,
            name,
            &NewField::standard(ty),
            WHO,
            lay,
        ));
        ids.insert(name, id);
    }
    for (i, name) in ["k1", "k2", "k3", "k4", "k5"].iter().enumerate() {
        let src = calc(&format!("v{i}"));
        let formula = BTreeMap::from([
            (
                ItemKey::value(vec![vec![0x04]]),
                vec![0x03, 0xD0, 0x00, 0x01],
            ),
            (ItemKey::value(vec![vec![0x05]]), src.source.clone()),
            (ItemKey::value(vec![vec![0x06]]), src.exec.clone()),
        ]);
        let spec = NewField {
            kind: Kind::Calculation,
            formula,
            ..NewField::standard(DataType::Text)
        };
        ok(create_field(f, t.id, name, &spec, WHO, lay));
    }
    let c = ok(create_occurrence(f, "C", &OccDef::new(0, t.id), WHO, lay));
    let d = ok(create_occurrence(f, "D", &OccDef::new(0, t.id), WHO, lay));
    let crit = |a: &str, z: &str| Criterion {
        op: Op::Eq,
        field1: ids[a],
        field2: ids[z],
    };
    ok(create_relationship(
        f,
        &RelDef::new(t.occurrence, c, vec![crit("id", "g")]),
        WHO,
        lay,
    ));
    ok(create_relationship(
        f,
        &RelDef::new(t.occurrence, d, vec![crit("t", "t")]),
        WHO,
        lay,
    ));
    let src = ok(add_source(f, "vlx", &[SourcePath::file("vlx")], WHO, lay));
    ok(create_value_list(
        f,
        "cust",
        &VlDef::new(fmstore::valuelists::CUSTOM),
        &["a", "b c"],
        WHO,
        lay,
    ));
    let vf = ok(create_value_list(
        f,
        "fromT",
        &VlDef::field(VlField::new(t.occurrence, ids["t"])),
        &[],
        WHO,
        lay,
    ));
    ok(create_value_list(
        f,
        "ext",
        &VlDef::external(src, 1),
        &[],
        WHO,
        lay,
    ));
    // Layouts.
    let l1 = ok(create_layout(
        f,
        "fnd",
        t.occurrence,
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));
    ok(create_layout(
        f,
        "L2",
        c,
        NewKind::List,
        true,
        None,
        WHO,
        lay,
    ));
    ok(create_layout(
        f,
        "L3",
        t.occurrence,
        NewKind::Table,
        true,
        None,
        WHO,
        lay,
    ));
    let fr = |name: &str| FieldRef {
        occurrence: t.occurrence,
        field: ids[name],
    };
    ok(add_object(
        f,
        l1,
        NewObject {
            text: Some("Nom".into()),
            ..text_record(b(10.0, 10.0, 30.0, 80.0)).into()
        },
        Place::Auto,
        WHO,
        lay,
    ));
    ok(add_object(
        f,
        l1,
        field_record(b(130.0, 10.0, 152.0, 200.0), fr("t"), 0, None),
        Place::Auto,
        WHO,
        lay,
    ));
    ok(add_object(
        f,
        l1,
        field_record(b(160.0, 10.0, 182.0, 200.0), fr("g"), 2, Some(vf)),
        Place::Auto,
        WHO,
        lay,
    ));
    let portal = ok(add_object(
        f,
        l1,
        portal_record(b(200.0, 10.0, 300.0, 300.0), c, 1, 4.0, 0),
        Place::Auto,
        WHO,
        lay,
    ));
    ok(add_object(
        f,
        l1,
        field_record(
            b(200.0, 10.0, 222.0, 200.0),
            FieldRef {
                occurrence: c,
                field: ids["t"],
            },
            0,
            None,
        ),
        Place::Portal(portal),
        WHO,
        lay,
    ));
    // Scripts: S1 first step Exit Script (X06).
    let s1 = ok(create_script(
        f,
        &ScriptDef {
            name: "S1".into(),
            in_menu: true,
            full_access: false,
            steps: vec![exit_script(None), go_to_layout(l1)],
        },
        None,
        WHO,
        lay,
    ));
    ok(create_script(
        f,
        &ScriptDef {
            name: "S2".into(),
            in_menu: false,
            full_access: false,
            steps: vec![
                set_variable("$x", calc("1"), calc("1")),
                go_to_field(Some((fr("t"), 1)), true, None),
                perform_script(s1, Some(calc("p"))),
                exit_script(Some(calc("r"))),
            ],
        },
        None,
        WHO,
        lay,
    ));
    ok(create_menu(
        f,
        &NewMenu {
            name: "MM",
            comment: "",
            title: None,
            options: OPTIONS_OBSERVED,
        },
        WHO,
        lay,
    ));
    // §2.5.2: the file's identifier, key 10 of 17/04/01.
    let file = with_items(
        f,
        vec![(
            ItemKey::value(vec![vec![0x17], vec![4], vec![1], vec![0x10]]),
            ROOT_UUID.to_vec(),
        )],
    );
    let file = s2_full_access(&file, 1);
    X7 {
        file,
        table: t.id,
        fnd: t.occurrence,
        c,
    }
}

const ROOT_UUID: [u8; 16] = [
    0xD8, 0x28, 0xB3, 0xB3, 0x9B, 0x37, 0x88, 0x4A, 0x80, 0x8A, 0x47, 0x42, 0xCF, 0x95, 0xB6, 0x75,
];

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

/// S2's full-access flag. Nothing can be created while it is on.
fn s2_full_access(f: &[u8], on: u64) -> Vec<u8> {
    let key = |p: &[&[u8]]| ItemKey::value(p.iter().map(|k| k.to_vec()).collect());
    let v = on.to_be_bytes().to_vec();
    with_items(
        f,
        vec![
            (key(&[&[0x11], &[5], &[2], &[0xF1]]), v.clone()),
            (key(&[&[0x11], &[1], &[7], &[2], &[0xF1]]), v),
        ],
    )
}

/// `text` without its `hash="…"` attributes.
fn no_hash(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(" hash=\"") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 7..];
        rest = after.find('"').map_or("", |j| &after[j + 1..]);
    }
    out.push_str(rest);
    out
}

/// CDATA contents emptied, so every element starts on its own line.
fn no_cdata(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("<![CDATA[") {
        out.push_str(&rest[..i + 9]);
        rest = &rest[i + 9..];
        let j = rest.find("]]>").unwrap_or(rest.len());
        rest = &rest[j..];
    }
    out.push_str(rest);
    out
}

/// One element: its path, attributes in order, and its line.
#[derive(Debug, Clone)]
struct El {
    path: String,
    attrs: Vec<(String, String)>,
    line: String,
}

fn parse_attrs(s: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut rest = s;
    while let Some(eq) = rest.find("=\"") {
        let k = rest[..eq].trim().to_string();
        let v_start = &rest[eq + 2..];
        let end = v_start.find('"').unwrap_or(v_start.len());
        out.push((k, v_start[..end].to_string()));
        rest = &v_start[(end + 1).min(v_start.len())..];
    }
    out
}

/// The elements in document order (one element per line, §2.2).
fn elements(xml: &str) -> Vec<El> {
    let mut stack: Vec<String> = vec![];
    let mut out = vec![];
    for line in no_cdata(xml).lines().skip(1) {
        let t = line.trim_start_matches('\t');
        if let Some(name) = t.strip_prefix("</") {
            let name = name.trim_end_matches('>');
            assert_eq!(stack.pop().as_deref(), Some(name), "unbalanced {line}");
            continue;
        }
        let Some(body) = t.strip_prefix('<') else {
            continue;
        };
        let open_end = body.find('>').unwrap_or(body.len());
        let head = &body[..open_end];
        let (name, attrs) = head.split_once(' ').unwrap_or((head, ""));
        stack.push(name.to_string());
        out.push(El {
            path: stack.join("/"),
            attrs: parse_attrs(attrs),
            line: line.to_string(),
        });
        if t.ends_with(&format!("</{name}>")) {
            stack.pop();
        }
    }
    out
}

fn sorted(v: &[(String, String)]) -> Vec<String> {
    let s: BTreeSet<String> = v.iter().map(|(k, _)| k.clone()).collect();
    s.into_iter().collect()
}

fn attr<'a>(e: &'a El, k: &str) -> &'a str {
    e.attrs
        .iter()
        .find(|(a, _)| a == k)
        .map_or("", |(_, v)| v.as_str())
}

const ADD: &str = "FMSaveAsXML/Structure/AddAction";

#[test]
fn io07_vectors() {
    let mut t = Tally::default();
    let x = x7();
    // A stand-in for the calc crate's renderer of CAL-42a source forms.
    let render = |s: &[u8]| format!("len{}", s.len());
    let opts = Options {
        file_name: "x7.fmp12",
        calc_text: Some(&render),
        ..Options::default()
    };
    let xml = ok(save_as_xml(&x.file, &opts));
    let els = elements(&xml);
    let all = |p: &str| -> Vec<&El> { els.iter().filter(|e| e.path == p).collect() };

    // X01 first bytes.
    t.check(
        "X01",
        xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n")
            && !xml.starts_with('\u{FEFF}'),
        || xml.lines().next().unwrap_or_default().into(),
    );
    // X02 root attributes, §2.2's order.
    let root = xml.lines().nth(1).unwrap_or_default();
    let want = format!(
        "<FMSaveAsXML version=\"2.3.0.0\" Source=\"{}\" File=\"x7.fmp12\" UUID=\"D828B3B3-9B37-884A-808A-4742CF95B675\" locale=\"English\" Has_DDR_INFO=\"False\" binary_under_lo=\"False\" split_catalogs=\"False\">",
        fmstore::xmlcopy::SOURCE
    );
    t.check("X02", root == want, || root.into());
    // X03 catalogue order.
    let cats: Vec<String> = els
        .iter()
        .filter(|e| e.path.matches('/').count() == 3 && e.path.starts_with(ADD))
        .map(|e| e.path[ADD.len() + 1..].to_string())
        .collect();
    let want_cats = [
        "BaseDirectoryCatalog",
        "FileAccessCatalog",
        "ExternalDataSourceCatalog",
        "BaseTableCatalog",
        "TableOccurrenceCatalog",
        "ValueListCatalog",
        "FieldsForTables",
        "RelationshipCatalog",
        "CustomMenuCatalog",
        "PasteIndexList",
        "ScriptCatalog",
        "ThemeCatalog",
        "LayoutCatalog",
        "PrivilegeSetsCatalog",
        "ExtendedPrivilegesCatalog",
        "AccountsCatalog",
        "StepsForScripts",
    ];
    t.check(
        "X03",
        cats == want_cats && attr(&all(ADD)[0].clone(), "membercount") == "17",
        || format!("{cats:?}"),
    );
    // X04 table fnd.
    t.check(
        "X04",
        xml.contains("\n\t\t\t\t<BaseTable id=\"129\" comment=\"\" name=\"fnd\">\n"),
        || format!("{:?}", all(&format!("{ADD}/BaseTableCatalog/BaseTable"))),
    );
    // X05 UUID of fnd = D8 of 03/10/05/8001.
    let items = ok(scan_items(&x.file));
    let d8 = |path: Vec<Vec<u8>>| {
        items
            .iter()
            .find(|(k, _)| *k == ItemKey::value(path.clone()))
            .map(|(_, v)| v.clone())
    };
    let want_uuid = uuid_text(
        d8(vec![
            vec![3],
            vec![0x10],
            vec![5],
            vec![0x80, 0x01],
            vec![0xD8],
        ])
        .as_deref(),
    );
    let got = all(&format!("{ADD}/BaseTableCatalog/BaseTable/UUID"));
    t.check(
        "X05",
        want_uuid.len() == 36
            && got.len() == 1
            && got[0].line.contains(&format!(">{want_uuid}</UUID>"))
            && attr(got[0], "accountName") == "Admin"
            && attr(got[0], "userName") == "user",
        || format!("{want_uuid} {:?}", got),
    );
    // X06 first step of S1.
    let steps = all(&format!("{ADD}/StepsForScripts/Script/ObjectList/Step"));
    t.check(
        "X06",
        steps.first().is_some_and(|s| {
            no_hash(s.line.trim_start())
                == "<Step index=\"0\" id=\"103\" name=\"Exit Script\" enable=\"True\">"
                && attr(s, "hash").len() == 32
                && attr(s, "hash")
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
        }),
        || format!("{:?}", steps.first()),
    );
    // X07 relationship 1: fnd::id Equal C::g.
    let rel = |p: &str| all(&format!("{ADD}/RelationshipCatalog/Relationship/{p}"));
    let r_ok = rel("LeftTable/TableOccurrenceReference")
        .first()
        .is_some_and(|e| attr(e, "name") == "fnd" && attr(e, "id") == x.fnd.to_string())
        && rel("RightTable/TableOccurrenceReference")
            .first()
            .is_some_and(|e| attr(e, "name") == "C" && attr(e, "id") == x.c.to_string())
        && rel("JoinPredicateList/JoinPredicate")
            .first()
            .is_some_and(|e| attr(e, "type") == "Equal")
        && rel("JoinPredicateList/JoinPredicate/LeftField/FieldReference")
            .first()
            .is_some_and(|e| attr(e, "name") == "id")
        && rel("JoinPredicateList/JoinPredicate/RightField/FieldReference")
            .first()
            .is_some_and(|e| attr(e, "name") == "g")
        && rel(
            "JoinPredicateList/JoinPredicate/RightField/FieldReference/TableOccurrenceReference",
        )
        .first()
        .is_some_and(|e| attr(e, "name") == "C");
    t.check("X07", r_ok, || format!("{:?}", rel("LeftTable")));
    // X08 metadata members.
    let meta: Vec<String> = els
        .iter()
        .filter(|e| {
            e.path.matches('/').count() == 3
                && e.path.starts_with("FMSaveAsXML/Metadata/AddAction/")
        })
        .map(|e| {
            let n = e.path.rsplit('/').next().unwrap_or_default().to_string();
            let a: Vec<&str> = e.attrs.iter().map(|(k, _)| k.as_str()).collect();
            format!("{n} {}", a.join(" ")).trim_end().to_string()
        })
        .collect();
    t.check(
        "X08",
        meta == [
            "PageSetup",
            "HideWebDirectSharing enable",
            "HideClientSharing enable",
            "Encryption type",
            "Minimum value version",
            "Login type",
            "SavePassword keychain requireMobile",
            "ShowSignInFields enable",
            "UseDefaultFields enable",
        ],
        || format!("{meta:?}"),
    );

    // §2.2 form.
    t.check("F-LF", !xml.contains('\r'), || "CR found".into());
    t.check("F-tabs", xml.lines().all(|l| !l.starts_with(' ')), || {
        "space indentation".into()
    });
    t.check("F-no-self-closing", !no_cdata(&xml).contains("/>"), || {
        "self-closing element".into()
    });
    let mut depth_ok = true;
    for e in &els {
        let tabs = e.line.len() - e.line.trim_start_matches('\t').len();
        depth_ok &= tabs == e.path.matches('/').count();
    }
    t.check("F-indent", depth_ok, || "indentation ≠ depth".into());
    let bools = [
        "enable",
        "hidden",
        "global",
        "unique",
        "notEmpty",
        "cascadeCreate",
        "Has_DDR_INFO",
    ];
    t.check(
        "F-booleans",
        els.iter().all(|e| {
            e.attrs
                .iter()
                .filter(|(k, _)| bools.contains(&k.as_str()))
                .all(|(_, v)| v == "True" || v == "False")
        }),
        || "boolean not True/False".into(),
    );
    t.check(
        "F-cdata",
        xml.contains("<Text><![CDATA[a\nb c]]></Text>")
            && xml.contains("<Data><![CDATA[Nom]]></Data>")
            && xml.contains("<UniversalPathList><![CDATA[file:vlx]]></UniversalPathList>"),
        || "texts not in CDATA".into(),
    );

    // Annex A: counts and attribute sets for the parts present.
    let inv: &[(&str, usize, &[&str])] = &[
        (
            "FMSaveAsXML",
            1,
            &[
                "File",
                "Has_DDR_INFO",
                "Source",
                "UUID",
                "binary_under_lo",
                "locale",
                "split_catalogs",
                "version",
            ],
        ),
        ("FMSaveAsXML/Structure", 1, &["membercount"]),
        (
            "ExternalDataSourceCatalog/ExternalDataSource",
            1,
            &["id", "name", "type"],
        ),
        (
            "ExternalDataSourceCatalog/ExternalDataSource/File/UniversalPathList",
            1,
            &[],
        ),
        ("BaseTableCatalog/BaseTable", 1, &["comment", "id", "name"]),
        (
            "BaseTableCatalog/BaseTable/UUID",
            1,
            &["accountName", "modifications", "timestamp", "userName"],
        ),
        ("TableOccurrenceCatalog/CustomOrderList/key", 3, &[]),
        (
            "TableOccurrenceCatalog/TableOccurrence",
            3,
            &["View", "height", "id", "name", "type"],
        ),
        (
            "TableOccurrenceCatalog/TableOccurrence/BaseTableSourceReference/BaseTableReference",
            3,
            &["UUID", "id", "name"],
        ),
        (
            "TableOccurrenceCatalog/TableOccurrence/CoordRect",
            3,
            &["bottom", "left", "right", "top"],
        ),
        (
            "TableOccurrenceCatalog/TableOccurrence/Color",
            3,
            &["alpha", "blue", "green", "red"],
        ),
        ("ValueListCatalog/ValueList", 3, &["id", "name"]),
        ("ValueListCatalog/ValueList/Source", 3, &["value"]),
        (
            "ValueListCatalog/ValueList/Field/PrimaryField",
            1,
            &["show", "sort"],
        ),
        (
            "ValueListCatalog/ValueList/Field/PrimaryField/FieldReference",
            1,
            &["UUID", "id", "name"],
        ),
        (
            "ValueListCatalog/ValueList/Field/ShowRelated",
            1,
            &["value"],
        ),
        ("ValueListCatalog/ValueList/CustomValues/Text", 1, &[]),
        (
            "ValueListCatalog/ValueList/External/DataSourceReference",
            1,
            &["UUID", "id", "name"],
        ),
        (
            "ValueListCatalog/ValueList/External/ValueListReference",
            1,
            &["UUID", "id", "name"],
        ),
        ("FieldsForTables/FieldCatalog", 1, &[]),
        ("FieldsForTables/FieldCatalog/CustomOrderList/key", 18, &[]),
        (
            "FieldsForTables/FieldCatalog/BaseTableReference",
            1,
            &["UUID", "id", "name"],
        ),
        (
            "FieldsForTables/FieldCatalog/ObjectList/Field",
            18,
            &["comment", "datatype", "fieldtype", "id", "name"],
        ),
        (
            "FieldsForTables/FieldCatalog/ObjectList/Field/UUID",
            18,
            &["accountName", "modifications", "timestamp", "userName"],
        ),
        (
            "FieldsForTables/FieldCatalog/ObjectList/Field/AutoEnter",
            18,
            &[
                "alwaysEvaluate",
                "overwriteExisting",
                "prohibitModification",
                "type",
            ],
        ),
        (
            "FieldsForTables/FieldCatalog/ObjectList/Field/Validation",
            13,
            &[
                "allowOverride",
                "alwaysValidate",
                "existing",
                "notEmpty",
                "type",
                "unique",
            ],
        ),
        (
            "FieldsForTables/FieldCatalog/ObjectList/Field/Storage/LanguageReference",
            18,
            &["id", "name"],
        ),
        (
            "FieldsForTables/FieldCatalog/ObjectList/Field/TagList",
            18,
            &["primary"],
        ),
        (
            "FieldsForTables/FieldCatalog/ObjectList/Field/Annotation",
            18,
            &[],
        ),
        (
            "FieldsForTables/FieldCatalog/ObjectList/Field/DisplayNames",
            18,
            &["enable"],
        ),
        (
            "FieldsForTables/FieldCatalog/ObjectList/Field/Calculation",
            5,
            &[],
        ),
        (
            "FieldsForTables/FieldCatalog/ObjectList/Field/Calculation/TableOccurrenceReference",
            5,
            &["UUID", "id", "name"],
        ),
        ("RelationshipCatalog/Relationship", 2, &["id"]),
        (
            "RelationshipCatalog/Relationship/LeftTable",
            2,
            &["cascadeCreate", "cascadeDelete", "type"],
        ),
        (
            "RelationshipCatalog/Relationship/JoinPredicateList",
            2,
            &["membercount"],
        ),
        (
            "RelationshipCatalog/Relationship/JoinPredicateList/JoinPredicate",
            2,
            &["type"],
        ),
        ("CustomMenuCatalog/PasteIndexList/Object", 25, &["id"]),
        ("CustomMenuCatalog/CustomMenu", 25, &["id", "name"]),
        (
            "CustomMenuCatalog/CustomMenu/MenuItemList",
            25,
            &["membercount"],
        ),
        (
            "CustomMenuCatalog/CustomMenu/Conditions/Install/Calculation/Text",
            25,
            &[],
        ),
        // v1.2: Base only on the 24 standard menus (MM has none, §2.5.5).
        ("CustomMenuCatalog/CustomMenu/Base", 24, &["name", "value"]),
        (
            "CustomMenuCatalog/CustomMenu/Options",
            25,
            &["browseMode", "findMode", "previewMode"],
        ),
        ("PasteIndexList", 1, &["membercount"]),
        ("ScriptCatalog/Script", 2, &["id", "name"]),
        (
            "ScriptCatalog/Script/Options",
            2,
            &[
                "SiriShortcutVisible",
                "access",
                "compatibility",
                "hidden",
                "runwithfullaccess",
            ],
        ),
        ("ThemeCatalog", 1, &["membercount"]),
        ("LayoutCatalog/Layout", 3, &["id", "name", "width"]),
        (
            "LayoutCatalog/Layout/TableOccurrenceReference",
            3,
            &["UUID", "id", "name"],
        ),
        (
            "LayoutCatalog/Layout/LayoutThemeReference",
            3,
            &["Base", "UUID", "id", "name"],
        ),
        ("LayoutCatalog/Layout/PartsList", 3, &["membercount"]),
        (
            "LayoutCatalog/Layout/PartsList/Part/Definition",
            0,
            &["Options", "absolute", "kind", "size", "type"],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject",
            4,
            &["hash", "id", "kind", "name", "type"],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/UUID",
            4,
            &[],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/Bounds",
            4,
            &["bottom", "left", "right", "top"],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/Text/StyledText/Data",
            1,
            &[],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/Field/FieldReference",
            2,
            &["UUID", "id", "name", "repetition"],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/Field/Display",
            2,
            &["Style", "show"],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/Field/Usage",
            2,
            &["inputMode", "type"],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/Field/ValueListReference",
            1,
            &["UUID", "id", "name"],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/Portal/TableOccurrenceReference",
            1,
            &["UUID", "id", "name"],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/Portal/Options",
            1,
            &["index", "show"],
        ),
        (
            "LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/Portal/ObjectList/LayoutObject",
            1,
            &["hash", "id", "kind", "name", "type"],
        ),
        (
            "LayoutCatalog/Layout/UUID",
            3,
            &["accountName", "modifications", "timestamp", "userName"],
        ),
        ("LayoutCatalog/Layout/Options", 3, &["hidden"]),
        (
            "LayoutCatalog/Layout/MenuSet/CustomMenuSetReference",
            3,
            &["UUID", "id", "name"],
        ),
        ("PrivilegeSetsCatalog", 1, &["membercount"]),
        ("ExtendedPrivilegesCatalog", 1, &["membercount"]),
        ("AccountsCatalog", 1, &["membercount"]),
        ("StepsForScripts/Script", 2, &[]),
        (
            "StepsForScripts/Script/ScriptReference",
            2,
            &["UUID", "id", "name"],
        ),
        ("StepsForScripts/Script/ObjectList", 2, &["membercount"]),
        (
            "StepsForScripts/Script/ObjectList/Step",
            6,
            &["enable", "hash", "id", "index", "name"],
        ),
        ("StepsForScripts/Script/ObjectList/Step/UUID", 6, &[]),
        ("StepsForScripts/Script/ObjectList/Step/OwnerID", 6, &[]),
        ("StepsForScripts/Script/ObjectList/Step/Options", 6, &[]),
        (
            "StepsForScripts/Script/ObjectList/Step/ParameterValues/Parameter/LayoutReferenceContainer",
            1,
            &["value"],
        ),
        (
            "StepsForScripts/Script/ObjectList/Step/ParameterValues/Parameter/Name",
            1,
            &["value"],
        ),
        (
            "StepsForScripts/Script/ObjectList/Step/ParameterValues/Parameter/value/Calculation",
            1,
            &["datatype", "position"],
        ),
        (
            "StepsForScripts/Script/ObjectList/Step/ParameterValues/Parameter/FieldReference/TableOccurrenceReference",
            1,
            &["UUID", "id", "name"],
        ),
    ];
    for (p, n, attrs) in inv {
        let path = if p.starts_with("FMSaveAsXML") {
            p.to_string()
        } else {
            format!("{ADD}/{p}")
        };
        let found = all(&path);
        // 0 = every count accepted (the parts depend on the layout kind).
        let count_ok = *n == 0 || found.len() == *n;
        let attrs_ok = !found.is_empty() && found.iter().all(|e| sorted(&e.attrs) == *attrs);
        t.check(
            &format!("A:{}", p.rsplit('/').next().unwrap_or(p)),
            count_ok && attrs_ok,
            || {
                format!(
                    "{p}: {} found, {:?}",
                    found.len(),
                    found.first().map(|e| sorted(&e.attrs))
                )
            },
        );
    }
    // Metadata block, every member's attribute set.
    for (m, attrs) in [
        ("PageSetup", vec![]),
        ("Encryption", vec!["type"]),
        ("Minimum", vec!["value", "version"]),
        ("SavePassword", vec!["keychain", "requireMobile"]),
    ] {
        let found = all(&format!("FMSaveAsXML/Metadata/AddAction/{m}"));
        t.check(
            &format!("A:{m}"),
            found.len() == 1 && sorted(&found[0].attrs) == attrs,
            || format!("{found:?}"),
        );
    }

    // v1.2 §2.5.3: Storage attributes only when they apply
    // (storeCalculationResults for the 5 calculations only).
    let storage = all(&format!(
        "{ADD}/FieldsForTables/FieldCatalog/ObjectList/Field/Storage"
    ));
    let with_store = storage
        .iter()
        .filter(|e| e.attrs.iter().any(|(k, _)| k == "storeCalculationResults"))
        .count();
    t.check(
        "A:Storage",
        storage.len() == 18
            && with_store == 5
            && storage.iter().all(|e| {
                let a = sorted(&e.attrs);
                a.starts_with(&["autoIndex".into(), "global".into(), "index".into()])
            }),
        || format!("{storage:?}"),
    );

    // UUIDs from D8: every field's, from t/03/05/<f>/D8.
    let fields = all(&format!(
        "{ADD}/FieldsForTables/FieldCatalog/ObjectList/Field"
    ));
    let field_uuids: Vec<&El> = all(&format!(
        "{ADD}/FieldsForTables/FieldCatalog/ObjectList/Field/UUID"
    ));
    let mut uuids_ok = fields.len() == field_uuids.len();
    for (f, u) in fields.iter().zip(&field_uuids) {
        let id: u32 = attr(f, "id").parse().unwrap_or(0);
        let key = fmstore::tables::key_number(id).unwrap_or_default();
        let tkey = fmstore::tables::key_number(x.table).unwrap_or_default();
        let want = uuid_text(d8(vec![tkey, vec![3], vec![5], key, vec![0xD8]]).as_deref());
        uuids_ok &= !want.is_empty() && u.line.contains(&format!(">{want}</UUID>"));
    }
    t.check("U-fields", uuids_ok, || "field UUID ≠ D8".into());
    // Steps carry the short form, with their node's D8; this crate's
    // writer gives a node (and a D8) only to steps with stored parts:
    // Set Variable, Perform Script with a parameter, Exit Script with a
    // result.
    let short = all(&format!(
        "{ADD}/StepsForScripts/Script/ObjectList/Step/UUID"
    ));
    let filled: Vec<&&El> = short
        .iter()
        .filter(|u| !u.line.contains("<UUID></UUID>"))
        .collect();
    t.check(
        "U-steps",
        short.iter().all(|u| u.attrs.is_empty())
            && filled.len() == 3
            && filled
                .iter()
                .all(|u| u.line.trim_start().len() == "<UUID></UUID>".len() + 36),
        || format!("{short:?}"),
    );
    // Layout objects: the short form, D8 of 04/05/<layout>/05/<object>.
    let objs = all(&format!(
        "{ADD}/LayoutCatalog/Layout/PartsList/Part/ObjectList/LayoutObject/UUID"
    ));
    t.check(
        "U-objects",
        !objs.is_empty()
            && objs.iter().all(|u| {
                u.attrs.is_empty() && u.line.trim_start().len() == "<UUID></UUID>".len() + 36
            }),
        || format!("{objs:?}"),
    );
    // Step ids and English names; index from 0 per script.
    let names: Vec<String> = steps
        .iter()
        .map(|s| format!("{} {} {}", attr(s, "index"), attr(s, "id"), attr(s, "name")))
        .collect();
    t.check(
        "S-steps",
        names
            == [
                "0 103 Exit Script",
                "1 6 Go to Layout",
                "0 141 Set Variable",
                "1 17 Go to Field",
                "2 1 Perform Script",
                "3 103 Exit Script",
            ],
        || format!("{names:?}"),
    );
    t.check(
        "S-names",
        step_name(3) == Some("Save a Copy as XML"),
        || "3".into(),
    );
    // CustomOrderList of occurrences: display order (newest first).
    let keys: Vec<String> = all(&format!("{ADD}/TableOccurrenceCatalog/CustomOrderList/key"))
        .iter()
        .map(|e| e.line.trim().to_string())
        .collect();
    t.check(
        "R-order",
        keys.len() == 3 && keys[0].contains(&(x.fnd + 2).to_string()),
        || format!("{keys:?}"),
    );
    // Layout object options in decimal, part names in English.
    t.check(
        "R-options",
        xml.contains("<Options>809500672</Options>")
            || xml.contains("<Options>809631744</Options>"),
        || "object options not decimal".into(),
    );
    t.check(
        "R-parts",
        xml.contains("<Part type=\"Body\" kind=\"4\">") && xml.contains("type=\"Edit Box\""),
        || "English names".into(),
    );
    // Calculation fields: evaluated from fnd (key 04), text from the
    // renderer.
    let ctor = all(&format!(
        "{ADD}/FieldsForTables/FieldCatalog/ObjectList/Field/Calculation/TableOccurrenceReference"
    ));
    t.check(
        "R-calc",
        ctor.iter().all(|e| attr(e, "name") == "fnd")
            && xml.matches("<Text><![CDATA[len5]]></Text>").count() >= 5,
        || format!("{ctor:?}"),
    );
    // Two exports are identical.
    let again = ok(save_as_xml(&x.file, &opts));
    t.check("R-stable", again == xml, || "two exports differ".into());

    // Step 3 through the runtime: writes the file named in part 0000.
    let mut steps = fmstore::scripts::empty_step(fmstore::scripts::SAVE_A_COPY_AS_XML);
    steps.parts.insert(
        0,
        fmstore::scripts::Part {
            paths: Some(vec![SourcePath::file("out.xml")]),
            ..Default::default()
        },
    );
    let mut f2 = s2_full_access(&x.file, 0);
    let lay = Layout::default();
    let sid = ok(create_script(
        &mut f2,
        &ScriptDef {
            name: "X".into(),
            in_menu: true,
            full_access: false,
            steps: vec![steps],
        },
        None,
        WHO,
        lay,
    ));
    let fs = MemFs::default();
    let written = fs.0.clone();
    let mut rt = ok(Runtime::new(f2, lay, x.table));
    rt.path = std::path::PathBuf::from("dir/x7.fmp12");
    rt.fs = Box::new(fs);
    let mut c = NoCalc;
    let r = rt.run(sid, cal01::Value::empty(), &mut c);
    let out = written
        .borrow()
        .get(&std::path::PathBuf::from("dir/out.xml"))
        .cloned();
    t.check(
        "STEP-3",
        r.is_ok()
            && rt.last_error() == 0
            && out
                .as_deref()
                .is_some_and(|o| String::from_utf8_lossy(o).contains("File=\"x7.fmp12\"")),
        || format!("{r:?} {} {:?}", rt.last_error(), out.map(|o| o.len())),
    );

    println!(
        "{}",
        no_hash(&xml)
            .lines()
            .take(12)
            .collect::<Vec<_>>()
            .join("\n")
    );
    t.report("IO-07");
}

/// One element's line, without leading tabs.
fn line_of<'a>(els: &'a [El], path_end: &str) -> Vec<&'a str> {
    els.iter()
        .filter(|e| e.path.ends_with(path_end))
        .map(|e| e.line.trim_start())
        .collect()
}

/// The v1.2 additions (§2.5, X09–X15) on a copy of `x7`.
#[test]
fn io07_v12_vectors() {
    use fmstore::fields::SideKeys;
    use fmstore::menus::{COPY, NewItem, add_menu_item, create_menu_set};
    use fmstore::options::Options as FieldOptions;
    use fmstore::scripts::{StoredRequest, close_window, loop_, perform_find_with};
    use fmstore::textio::{
        Charset, ExcelOptions, ExportOptions, Format, Grammar, ImportOptions, export_records_step,
        import_records_step, save_excel_step,
    };
    use fmstore::xmlcopy::{fc03_timestamp, report_xml_paths};

    let mut t = Tally::default();
    let lay = Layout::default();
    let x = x7();
    let f = &mut x.file.clone();

    // X09: FC03 decoding (§2.5.1), both worked examples, then in the XML.
    let ex1 = [0x07, 0x9F, 0xAA, 0xDE, 0x80, 0x04, 0x86, 0x25];
    let ex2 = [0x08, 0x9F, 0xAB, 0x01, 0x80, 0x05, 0x54, 0x18, 0x30];
    t.check(
        "X09-decode",
        fc03_timestamp(&ex1).as_deref() == Some("2026-11-30T02:05:14")
            && fc03_timestamp(&ex2).as_deref() == Some("2026-12-01T11:57:52")
            && fc03_timestamp(&[0x02, 0x9F]).is_none(),
        || format!("{:?} {:?}", fc03_timestamp(&ex1), fc03_timestamp(&ex2)),
    );

    // Fields of §2.5.3.
    let field = |f: &mut Vec<u8>, name: &str, ty, options, side| {
        let spec = NewField {
            options,
            side,
            ..NewField::standard(ty)
        };
        ok(create_field(f, x.table, name, &spec, WHO, lay)).0
    };
    let p = FieldOptions::PLAIN;
    field(
        f,
        "ser",
        DataType::Number,
        p.with_serial_on_create(true).with_serial_increment(2),
        SideKeys {
            next_serial: Some("5".into()),
            ..SideKeys::default()
        },
    );
    field(
        f,
        "cst",
        DataType::Text,
        p.with_auto_data(true),
        SideKeys {
            data: Some("XYZ".into()),
            ..SideKeys::default()
        },
    );
    field(
        f,
        "val",
        DataType::Date,
        p.with_four_digit_year(true)
            .with_in_range(true)
            .with_max_chars(true)
            .with_max_length(5)
            .with_validate_always(true),
        SideKeys {
            range_low: Some("1".into()),
            range_high: Some("10".into()),
            ..SideKeys::default()
        },
    );
    let glob = field(
        f,
        "glo",
        DataType::Text,
        p.with_global(true),
        SideKeys::default(),
    );
    let idx = field(
        f,
        "idx",
        DataType::Text,
        p.with_value_index(true).with_word_index(true),
        SideKeys::default(),
    );

    // X11: relationship operators.
    for (i, op) in [Op::Ne, Op::Le, Op::Gt, Op::Ge, Op::All]
        .into_iter()
        .enumerate()
    {
        let name = format!("E{i}");
        let e = ok(create_occurrence(
            f,
            &name,
            &OccDef::new(0, x.table),
            WHO,
            lay,
        ));
        let crit = Criterion {
            op,
            field1: idx,
            field2: idx,
        };
        ok(create_relationship(
            f,
            &RelDef::new(x.fnd, e, vec![crit]),
            WHO,
            lay,
        ));
    }

    // X13: the bold field (LAY-04 `l41`).
    let l = ok(create_layout(
        f,
        "P",
        x.fnd,
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));
    let fr = |field| FieldRef {
        occurrence: x.fnd,
        field,
    };
    let obj = ok(add_object(
        f,
        l,
        field_record(b(10.0, 10.0, 30.0, 100.0), fr(idx), 0, None),
        Place::Auto,
        WHO,
        lay,
    ));
    ok(fmstore::themes::set_local_bold(
        f,
        l,
        obj,
        Some(("Arial", "Arial-BoldMT")),
        WHO,
        lay,
    ));

    // §2.5.4 / X14: steps with parameter forms.
    let excel = save_excel_step(
        vec![SourcePath::file("o.xlsx")],
        false,
        &ExcelOptions {
            sheet: Some(calc("Fe2")),
            ..ExcelOptions::default()
        },
    );
    let export = export_records_step(
        vec![SourcePath::file("e.xml")],
        &ExportOptions {
            format: Format::Xml(Grammar::Result),
            charset: Charset::Utf8,
            occurrence: x.fnd,
            fields: vec![idx, glob],
            layout_formats: false,
        },
    )
    .unwrap_or_default();
    let import = import_records_step(
        vec![SourcePath::file("i.csv")],
        &ImportOptions::new(Format::Csv, Charset::Utf8, x.fnd, &[idx], &[idx, glob]),
    )
    .unwrap_or_default();
    let find = perform_find_with(vec![StoredRequest {
        omit: false,
        criteria: vec![(fr(idx), "2...3".into())],
    }]);
    *f = s2_full_access(f, 0);
    ok(create_script(
        f,
        &ScriptDef {
            name: "X143".into(),
            in_menu: true,
            full_access: false,
            steps: vec![excel, export, import, find, loop_(), close_window()],
        },
        None,
        WHO,
        lay,
    ));
    *f = s2_full_access(f, 1);

    // §2.5.5: MM with its 3 items, and MS1.
    let mm = 25;
    for item in [
        NewItem::Command {
            command: 0,
            name: Some(calc("It1")),
        },
        NewItem::Separator,
        NewItem::Command {
            command: COPY,
            name: None,
        },
    ] {
        ok(add_menu_item(f, mm, &item, None, WHO, lay));
    }
    ok(create_menu_set(f, "MS1", "k1", &[mm, 3], WHO, lay));
    // Layout P on the standard set (1), written in English.
    ok(fmstore::layouts::set_layout_menu_set(f, l, 1, WHO, lay));

    // FC03 on table fnd's node 03/10/05/8001.
    let f = with_items(
        f,
        vec![(
            ItemKey::value(vec![
                vec![3],
                vec![0x10],
                vec![5],
                vec![0x80, 0x01],
                vec![0xFC, 3],
            ]),
            ex1.to_vec(),
        )],
    );

    let render = |s: &[u8]| format!("len{}", s.len());
    let opts = Options {
        file_name: "x7.fmp12",
        calc_text: Some(&render),
        ..Options::default()
    };
    let xml = ok(save_as_xml(&f, &opts));
    let els = elements(&xml);
    let lines = |p: &str| line_of(&els, p);

    let table_uuid = lines("BaseTableCatalog/BaseTable/UUID");
    t.check(
        "X09",
        table_uuid
            .first()
            .is_some_and(|l| l.contains("timestamp=\"2026-11-30T02:05:14\"")),
        || format!("{table_uuid:?}"),
    );

    // X10: the root UUID, also after Récupérer.
    let root = |xml: &str| {
        let line = xml.lines().nth(1).unwrap_or_default().to_string();
        let a = parse_attrs(&line);
        a.into_iter().find(|(k, _)| k == "UUID").map(|(_, v)| v)
    };
    let recovered =
        fmstore::recover::recover("x7.fmp12", &f, &fmstore::recover::Options::default())
            .map(|(r, _)| r);
    let rec_xml = recovered.ok().and_then(|r| save_as_xml(&r, &opts).ok());
    let want = "D828B3B3-9B37-884A-808A-4742CF95B675";
    t.check(
        "X10",
        root(&xml).as_deref() == Some(want)
            && rec_xml.as_deref().and_then(root).as_deref() == Some(want),
        || format!("{:?}", root(&xml)),
    );

    // §2.5.3 enumerations.
    let auto = lines("Field/AutoEnter");
    let field_line = |name: &str| {
        els.iter()
            .position(|e| e.path.ends_with("ObjectList/Field") && attr(e, "name") == name)
    };
    let child = |name: &str, tag: &str| -> String {
        let Some(i) = field_line(name) else {
            return String::new();
        };
        let base = els[i].path.clone();
        els[i + 1..]
            .iter()
            .take_while(|e| e.path.starts_with(&format!("{base}/")))
            .filter(|e| e.path.ends_with(tag))
            .map(|e| e.line.trim_start().to_string())
            .collect::<Vec<_>>()
            .join("|")
    };
    t.check(
        "E-auto",
        child("ser", "/AutoEnter").starts_with("<AutoEnter type=\"SerialNumber\"")
            && child("ser", "/SerialNumber")
                == "<SerialNumber increment=\"2\" nextvalue=\"5\" generate=\"OnCreation\"></SerialNumber>"
            && child("cst", "/ConstantData") == "<ConstantData>XYZ</ConstantData>"
            && child("t", "/AutoEnter").starts_with("<AutoEnter type=\"\""),
        || format!("{auto:?}"),
    );
    t.check(
        "E-validation",
        child("val", "/Validation").contains("type=\"Always\"")
            && child("val", "/Strict") == "<Strict>FourDigitYear</Strict>"
            && child("val", "/Range") == "<Range to=\"10\" from=\"1\"></Range>"
            && child("val", "/MaximumSize") == "<MaximumSize>5</MaximumSize>"
            && child("t", "/Validation").contains("type=\"OnlyDuringDataEntry\""),
        || child("val", "/Validation"),
    );
    t.check(
        "E-storage",
        child("glo", "/Storage") == "<Storage global=\"True\" maxRepetitions=\"1\">"
            && child("idx", "/Storage").contains("index=\"All\"")
            && child("t", "/Storage").contains("index=\"None\""),
        || format!("{} {}", child("glo", "/Storage"), child("idx", "/Storage")),
    );
    let ops: Vec<String> = els
        .iter()
        .filter(|e| e.path.ends_with("JoinPredicate"))
        .map(|e| attr(e, "type").to_string())
        .collect();
    let sides: BTreeSet<String> = els
        .iter()
        .filter(|e| e.path.ends_with("/LeftTable") || e.path.ends_with("/RightTable"))
        .map(|e| attr(e, "type").to_string())
        .collect();
    t.check(
        "X11",
        ops == [
            "Equal",
            "Equal",
            "NotEqual",
            "LessOrEqual",
            "Greater",
            "GreaterOrEqual",
            "CartesianProduct",
        ] && sides == BTreeSet::from(["Local".to_string()]),
        || format!("{ops:?} {sides:?}"),
    );

    // X12: S2 is unchecked in the list.
    let opts_lines = lines("ScriptCatalog/Script/Options");
    t.check(
        "X12",
        opts_lines.contains(
            &"<Options hidden=\"True\" access=\"ReadWrite\" SiriShortcutVisible=\"False\" runwithfullaccess=\"True\" compatibility=\"0\">8</Options>",
        ) && opts_lines.contains(
            &"<Options hidden=\"False\" access=\"ReadWrite\" SiriShortcutVisible=\"False\" runwithfullaccess=\"False\" compatibility=\"0\">0</Options>",
        ),
        || format!("{opts_lines:?}"),
    );

    // X13: LocalCSS of the bold field.
    let css = "<LocalCSS type=\"ObjectCustomStyle\" name=\"\" displayName=\"\"><![CDATA[self:normal .self\n{\n\tfont-family: -fm-font-family(Arial,Arial-BoldMT);\n\tfont-weight: bold;\n}\n]]></LocalCSS>";
    t.check("X13", xml.matches(css).count() == 1, || {
        xml.lines()
            .filter(|l| l.contains("LocalCSS"))
            .collect::<Vec<_>>()
            .join("\n")
    });

    // X14: step 143, its name and its parameters in order.
    let x143: Vec<&El> = els
        .iter()
        .filter(|e| e.path.ends_with("/Step") && attr(e, "id") == "143")
        .collect();
    let s143 = no_xml_hash(&xml, "id=\"143\"");
    t.check(
        "X14",
        x143.len() == 1
            && attr(x143[0], "name") == "Save Records as Excel"
            && step_name(143) == Some("Save Records as Excel")
            && s143.contains(
                "<Parameter type=\"Restore\">\n<Restore value=\"True\"></Restore>\n</Parameter>\n\
                 <Parameter type=\"Boolean\">\n<Boolean type=\"With dialog\" id=\"128\" value=\"False\"></Boolean>\n</Parameter>\n\
                 <Parameter type=\"UniversalPathList\">\n<UniversalPathList membercount=\"1\">\n<ObjectList>\n<Location><![CDATA[file:o.xlsx]]></Location>\n</ObjectList>\n</UniversalPathList>\n</Parameter>\n\
                 <Parameter type=\"Options\">\n<Options>\n<Save type=\"Records being browsed\" value=\"1\" useFieldNames=\"True\"></Save>\n\
                 <Parameter type=\"Worksheet\">\n<Calculation datatype=\"1\" position=\"0\">\n<Calculation>\n<Text><![CDATA[len",
            )
            && s143.contains(
                "<Parameter type=\"Boolean\">\n<Boolean type=\"Create folders\" id=\"512\" value=\"True\"></Boolean>\n</Parameter>\n</ParameterValues>",
            ),
        || s143.clone(),
    );

    // §2.5.4: the other forms.
    let has = |s: &str| xml.contains(s);
    t.check(
        "P-boolean",
        has("<Boolean type=\"Select/perform\" id=\"4096\" value=\"True\"></Boolean>"),
        || "Go to Field".into(),
    );
    t.check(
        "P-list",
        has("<List name=\"Always\" value=\"1\"></List>"),
        || "Loop".into(),
    );
    t.check(
        "P-window",
        has("<Select kind=\"0\" type=\"current\"></Select>"),
        || "Close Window".into(),
    );
    t.check(
        "P-export",
        has("<UniversalPathList fileType=\"XMLE\" membercount=\"1\">")
            && has("<DataSourceReference fileType=\"XMLE\" isPredefined=\"False\" delimiter=\"0\" value=\"0\">")
            && has("<XSL index=\"0\" grammar=\"FMPXMLRESULT\"></XSL>")
            && has("<Options name=\"Unicode (UTF-8)\" value=\"4\" Formatting=\"False\"></Options>")
            && has("<Order type=\"Group\"></Order>")
            && lines("Export/Order/Field").len() == 2,
        || "Export Records".into(),
    );
    let maps = lines("ImportField/Field/Map");
    t.check(
        "P-import",
        has("<ImportField addasnew=\"False\" isPredefined=\"False\" delimiter=\"-1\" fieldNameRow=\"-1\">")
            && has("doAutoEntry=\"True\"")
            && maps.len() == 2
            && maps[0].contains("name=\"Source field 1 import to \" index=\"1\"")
            && maps[0].contains("kind=\"0\"")
            && maps[1].contains("name=\"Source field 2 not import to \" index=\"2\"")
            && maps[1].contains("kind=\"1\""),
        || format!("{maps:?}"),
    );
    let finds = lines("FindRequest/find/FieldReference");
    t.check(
        "P-find",
        has("<Parameter type=\"FindRequest\">")
            && has("<FindRequestSet membercount=\"1\">")
            && has("<FindRequest membercount=\"1\" action=\"find\" index=\"1\">")
            && has("<find criteria=\"2...3\">")
            && finds.len() == 1
            && finds[0].starts_with(&format!(
                "<FieldReference id=\"{idx}\" name=\"idx\" repetition=\"1\" UUID=\""
            )),
        || format!("{finds:?}"),
    );
    t.check(
        "P-calc-datatype",
        !has("datatype=\"\"") && has("<Calculation datatype=\"1\" position="),
        || "datatype".into(),
    );

    // §2.5.5 menus.
    let menus = lines("CustomMenuCatalog/CustomMenu");
    let items = lines("MenuItemList/CustomMenuItem");
    let mm_text = section(&xml, "<CustomMenu name=\"MM\" id=\"25\">", "</CustomMenu>");
    t.check(
        "M-standard",
        menus.first() == Some(&"<CustomMenu name=\"[Format]\" id=\"1\">")
            && menus.contains(&"<CustomMenu name=\"[Fenêtre]\" id=\"3\">")
            && menus.contains(&"<CustomMenu name=\"[Hôtes]\" id=\"24\">")
            && has("<CustomMenuReference name=\"[Fenêtre]\" id=\"3\"></CustomMenuReference>")
            && has("name=\"[Standard FileMaker Menus]\""),
        || format!("{menus:?}"),
    );
    t.check(
        "M-items",
        items.len() == 3
            && no_hash(items[0]).starts_with(
                "<CustomMenuItem index=\"0\" isSubMenuItem=\"False\" isSeparatorItem=\"False\">",
            )
            && no_hash(items[1]).contains("isSeparatorItem=\"True\"")
            && mm_text.contains("<MenuItemList membercount=\"3\">")
            && mm_text.contains("<Command id=\"0\"></Command>")
            && mm_text.contains("<Shortcut key=\"67\" modifier=\"4\"></Shortcut>")
            && mm_text.contains("<Command name=\"Copier\" id=\"57634\"></Command>")
            && mm_text.contains(
                "<Override name=\"True\" action=\"False\" Shortcut=\"False\"></Override>",
            )
            && mm_text
                .matches("<Override name=\"False\" action=\"False\" Shortcut=\"False\"></Override>")
                .count()
                == 2
            && mm_text.matches("<Install>").count() == 4
            && !mm_text.contains("<Base"),
        || mm_text.clone(),
    );
    t.check(
        "M-set",
        has("<CustomMenuSet name=\"MS1\" id=\"2\" comment=\"k1\">")
            && has("<CustomMenuReference name=\"MM\" id=\"25\"></CustomMenuReference>"),
        || "MS1".into(),
    );

    // X15: two open files, the summary named like one file's XML.
    let files = [
        std::path::PathBuf::from("d/l41.fmp12"),
        std::path::PathBuf::from("d/l42.fmp12"),
    ];
    let paths = report_xml_paths(&files, &|_| false);
    let summary = std::path::PathBuf::from("d/l41.xml");
    let mut disk: BTreeMap<std::path::PathBuf, &str> = BTreeMap::new();
    for p in &paths {
        disk.insert(p.clone(), "xml");
    }
    disk.insert(summary.clone(), "summary");
    t.check(
        "X15",
        paths == [summary.clone(), std::path::PathBuf::from("d/l42.xml")]
            && disk.len() == 2
            && disk.get(&summary) == Some(&"summary"),
        || format!("{paths:?}"),
    );
    let taken = |p: &std::path::Path| {
        p == std::path::Path::new("d/l41.xml") || p == std::path::Path::new("d/l41 Copie.xml")
    };
    let copies = report_xml_paths(
        &[files[0].clone(), std::path::PathBuf::from("e/l41.fmp12")],
        &taken,
    );
    t.check(
        "X15-names",
        copies
            == [
                std::path::PathBuf::from("d/l41 Copie 1.xml"),
                std::path::PathBuf::from("e/l41.xml"),
            ],
        || format!("{copies:?}"),
    );

    t.report("IO-07 v1.2");
}

/// The text from `start` to the next `end`, inclusive.
fn section(xml: &str, start: &str, end: &str) -> String {
    let Some(i) = xml.find(start) else {
        return String::new();
    };
    let rest = &xml[i..];
    let j = rest.find(end).map_or(rest.len(), |j| j + end.len());
    rest[..j].to_string()
}

/// The `Step` element whose line contains `marker`, without hashes or
/// tabs.
fn no_xml_hash(xml: &str, marker: &str) -> String {
    let flat: String = xml
        .lines()
        .map(|l| l.trim_start_matches('\t'))
        .collect::<Vec<_>>()
        .join("\n");
    let flat = no_hash(&flat);
    let Some(i) = flat
        .match_indices("<Step ")
        .map(|(i, _)| i)
        .find(|&i| flat[i..].lines().next().is_some_and(|l| l.contains(marker)))
    else {
        return String::new();
    };
    section(&flat[i..], "<Step ", "</Step>")
}

#[derive(Default)]
struct MemFs(std::rc::Rc<std::cell::RefCell<BTreeMap<std::path::PathBuf, Vec<u8>>>>);

impl FileSystem for MemFs {
    fn is_file(&self, path: &std::path::Path) -> bool {
        self.0.borrow().contains_key(path)
    }
    fn write(&mut self, path: &std::path::Path, data: &[u8]) -> bool {
        self.0
            .borrow_mut()
            .insert(path.to_path_buf(), data.to_vec());
        true
    }
}

struct NoCalc;

impl fmstore::runtime::Calc for NoCalc {
    fn eval(&mut self, _f: &Calc, _rt: &mut Runtime) -> Result<cal01::Value, u16> {
        Err(5)
    }
    fn text(&self, _v: &cal01::Value) -> String {
        String::new()
    }
    fn truth(&self, _v: &cal01::Value) -> bool {
        false
    }
}

/// XML-D1 R21 to R30: the parameters of the usual steps, and the steps
/// listed because what they hold is not all written.
#[test]
fn step_parameters() {
    use fmstore::scripts as st;
    use fmstore::xmlcopy::save_as_xml_listing;
    let X7 { file, fnd, .. } = x7();
    let mut file = s2_full_access(&file, 0);
    let lay = Layout::default();
    let steps = vec![
        st::comment("Hello"),
        st::set_error_capture(true),
        st::if_(calc("c")),
        st::else_(),
        st::end_if(),
        st::go_to_portal_row(st::PortalRow::Next, true, false),
        st::set_field(
            FieldRef {
                occurrence: fnd,
                field: 1,
            },
            calc("v"),
        ),
        st::replace_field_contents(
            FieldRef {
                occurrence: fnd,
                field: 1,
            },
            st::Replace::Calc(calc("r")),
        ),
        st::sort_records(Some(vec![st::SortEntry::new(fnd, 1, true)]), false),
        st::perform_script(1, None),
        st::new_record(),
    ];
    ok(create_script(
        &mut file,
        &ScriptDef {
            name: "S3".into(),
            in_menu: true,
            full_access: false,
            steps,
        },
        None,
        WHO,
        lay,
    ));
    let (xml, incomplete) = ok(save_as_xml_listing(&file, &Options::default()));
    assert_eq!(incomplete, ["S3, 8: Replace Field Contents"]);
    let steps = &xml[xml.rfind(r#"name="S3""#).unwrap_or(0)..];
    let steps: String = steps.lines().map(str::trim).collect();
    for part in [
        r#"<Parameter type="Comment"><Comment value="Hello"></Comment>"#,
        r#"<Parameter type="Boolean"><Boolean id="131072" value="True"></Boolean>"#,
        r#"<Calculation datatype="7" position="0">"#,
        r#"<Parameter type="Portal"><List name="Next" value="4"><Boolean type="Exit after last" position="187" value="True">"#,
        r#"<Parameter type="Sort"#,
        r#"<List name="From list" value="1">"#,
        r#"<repetition><Calculation datatype="1" position="10">"#,
    ] {
        assert!(
            steps.contains(part),
            "{part}
{steps}"
        );
    }
    // The incomplete one has no parameter at all, rather than some.
    let from = steps.find(r#"name="Replace Field Contents""#).unwrap_or(0);
    let one = &steps[from..][..steps[from..].find("</Step>").unwrap_or(0)];
    assert!(!one.contains("ParameterValues"), "{one}");
}
