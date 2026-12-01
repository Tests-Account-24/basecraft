//! IO-07 v1.0 (Save a Copy as XML): a synthetic file close to the spec's
//! `x7` (1 table of 18 fields, 3 occurrences, 2 relationships, value
//! lists, scripts, 3 layouts, 1 external source), exported, then checked
//! for the §2.2 form, the catalogue order, annex A's inventory for the
//! parts present, the `D8` UUIDs and the §3 vectors. `hash` is ignored.
//! Run with `--nocapture` for the summary.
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
            full_access: true,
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
    X7 {
        file: f.clone(),
        table: t.id,
        fnd: t.occurrence,
        c,
    }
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
        file_uuid: "D828B3B3-9B37-884A-808A-4742CF95B675",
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
            "FieldsForTables/FieldCatalog/ObjectList/Field/Storage",
            18,
            &[
                "autoIndex",
                "global",
                "index",
                "maxRepetitions",
                "storeCalculationResults",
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
        ("CustomMenuCatalog/CustomMenu/Base", 25, &["name", "value"]),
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
            &["External", "value"],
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
    let mut f2 = x.file.clone();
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
