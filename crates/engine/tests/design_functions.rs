//! The design functions on a file's own scripts and layouts (CAL-20 §2.2:
//! G03, G05–G07), on a file saved and read again.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use engine::Database;
use fmp12::layouts::{Bounds, LayoutObject, field_flags, kind};
use fmp12::schema::DataType;
use fmp12::schema_edit::FieldSpec;
use fmp12::scripts::Script;

#[test]
fn scripts_and_layout_objects_are_described() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("P").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut add = |n: &str, ty| db.add_field(&mut file, t, &FieldSpec::new(n, ty)).unwrap();
    let (a, n) = (add("t", DataType::Text), add("n", DataType::Number));
    let c = db.add_occurrence(&mut file, t, "C").unwrap();
    let list = fmp12::valuelists::Source::Custom("1\r2".into());
    let list = db.add_value_list(&mut file, "l1", &list).unwrap();
    let script = |id: u32, name: &str, options: u64| Script {
        id,
        name: name.into(),
        options,
        steps: Vec::new(),
    };
    let scripts = [
        script(1, "S1", 0),
        script(2, "Dossier", 1),
        script(3, "Été", 0),
        script(4, "--", 2),
    ];
    let bytes = fmp12::scripts_save::save_scripts(&file, &scripts).unwrap();
    let mut file = fmp12::File::from_bytes(bytes).unwrap();
    let mut db = Database::load(&file).unwrap();
    let to = db.occurrences.iter().find(|o| o.name == "P").unwrap().id;
    let at = |left: f64, top: f64| Bounds {
        top,
        left,
        bottom: top + 22.0,
        right: left + 200.0,
    };
    let field = |id: u64, to: u32, f: u32, name: &str, bounds| LayoutObject {
        id,
        kind: kind::FIELD,
        field: Some((0x10_4000 | u64::from(to), u64::from(f), 1)),
        name: name.into(),
        bounds,
        ..Default::default()
    };
    let held = |id: u64, kind: u64, parent: Option<u64>, name: &str| LayoutObject {
        id,
        kind,
        parent,
        name: name.into(),
        ..Default::default()
    };
    db.layouts[0].objects = vec![
        LayoutObject {
            field_flags: field_flags::FO_SCROLL_BAR,
            repetitions: 3,
            ..field(1, to, a, "", at(0.0, 0.0))
        },
        LayoutObject {
            id: 2,
            kind: kind::PORTAL,
            name: "po".into(),
            bounds: at(60.0, 600.0),
            ..Default::default()
        },
        LayoutObject {
            parent: Some(2),
            ..field(3, c, a, "", at(5.0, 23.0))
        },
        LayoutObject {
            display: 4,
            value_list: Some(list),
            ..field(4, to, n, "fn", at(400.0, 300.0))
        },
        // A popover is listed in its button (LAY-02 §2.9).
        LayoutObject {
            id: 5,
            kind: kind::POPOVER,
            name: "n6".into(),
            popover: Some(6),
            ..Default::default()
        },
        LayoutObject {
            id: 6,
            kind: kind::POPOVER_BUTTON,
            name: "n5".into(),
            popover: Some(5),
            ..Default::default()
        },
        // Tabs and segments are listed first to last (LAY-02 §2.9).
        held(7, kind::TAB_CONTROL, None, ""),
        held(8, kind::TAB_PANEL, Some(7), "p1"),
        held(9, kind::TAB_PANEL, Some(7), "p2"),
        held(10, kind::BUTTON_BAR, None, "n7"),
        held(11, kind::BUTTON, Some(10), "n8"),
        held(12, kind::BUTTON, Some(10), "n9"),
    ];
    let eval = |db: &Database, src: &str| {
        let v = db.eval_source(src, t, to, None);
        v.to_text().replace('\r', "|")
    };
    for (src, want) in [
        ("ScriptNames ( \"\" )", "S1|Été"),
        ("ScriptIDs ( \"\" )", "1|3"),
        ("FieldNames ( \"\" ; \"P\" )", "n|C::t|t"),
        ("FieldNames ( \"\" ; \"C\" )", "t|n"),
        (
            "FieldBounds ( \"\" ; \"P\" ; \"P::n\" )",
            "400 300 600 322 0",
        ),
        (
            "FieldBounds ( \"\" ; \"P\" ; \"C::t\" )",
            "65 623 265 645 0",
        ),
        ("FieldStyle ( \"\" ; \"P\" ; \"P::t\" )", "Scrolling"),
        ("FieldStyle ( \"\" ; \"P\" ; \"P::n\" )", "RadioButton l1"),
        ("FieldRepetitions ( \"\" ; \"P\" ; \"P::t\" )", "3 vertical"),
        (
            "LayoutObjectNames ( \"\" ; \"P\" )",
            "n7|<|n8|n9|>|p1|<|>|p2|<|>|n5|<|n6|<|>|>|fn|po|<|>",
        ),
    ] {
        assert_eq!(eval(&db, src), want, "{src}");
    }
    // Side by side (LAY-D10 R15).
    let shown = db.layouts.iter_mut().flat_map(|l| &mut l.objects);
    for o in shown.filter(|o| o.repetitions == 3) {
        o.repetitions = -3i64 as u64;
    }
    let src = "FieldRepetitions ( \"\" ; \"P\" ; \"P::t\" )";
    assert_eq!(eval(&db, src), "3 horizontal");
    assert!(eval(&db, "GetFieldsOnLayout ( \"P\" )").contains("\"P::n\""));
    // A schema edit keeps the scripts, edited since the file was read too.
    db.set_scripts(&[script(1, "S2", 0)]);
    db.add_field(&mut file, t, &FieldSpec::new("z", DataType::Text))
        .unwrap();
    assert_eq!(eval(&db, "ScriptNames ( \"\" )"), "S2");
}

/// SCH-D5 R11, D24, SCH-D2 R6b: each line of a field's value is an entry
/// of a list of its values, and each line of a value is looked up alone.
#[test]
fn value_lists_of_values_of_several_lines() {
    use fmp12::valuelists::Source;
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("T").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let to = db.occurrences[0].id;
    let mut add = |n: &str, list| {
        let mut f = FieldSpec::new(n, DataType::Text);
        f.validation.value_list = list;
        f.validation.always = true;
        f.validation.allow_override = false;
        db.add_field(&mut file, t, &f).unwrap()
    };
    let (a, b) = (add("a", None), add("b", None));
    let source = |second: bool| Source::Field {
        to,
        field: a,
        second: Some((to, b)),
        second_only: false,
        sort_by_second: second,
        related_from: None,
        resort: None,
    };
    let first = db
        .add_value_list(&mut file, "First", &source(false))
        .unwrap();
    let second = db
        .add_value_list(&mut file, "Second", &source(true))
        .unwrap();
    let mut f = FieldSpec::new("c", DataType::Text);
    f.validation.value_list = Some(first);
    f.validation.always = true;
    f.validation.allow_override = false;
    let c = db.add_field(&mut file, t, &f).unwrap();
    for (va, vb) in [("Rouge\rBleu", "q\r\rp"), ("Bleu", "r")] {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(a, va.into()), (b, vb.into())]);
    }
    // SCH-06 §2.3.2: related values that start from no table are none.
    let mut from_none = source(false);
    if let Source::Field { related_from, .. } = &mut from_none {
        *related_from = Some(0);
    }
    let none = db.add_value_list(&mut file, "None", &from_none).unwrap();
    assert!(db.value_list_shown(none, Some((to, 0))).is_empty());
    let asked = db.eval_source("ValueListItems ( \"\" ; \"None\" )", t, to, Some(0));
    assert_eq!(asked.to_text(), "");
    let items = |l| db.value_list_values_from(l, None);
    assert_eq!(items(first), ["Bleu", "Rouge"]);
    assert_eq!(items(second), ["Rouge\rBleu", "Rouge\rBleu", "Bleu"]);
    for (value, ok) in [
        ("Rouge", true),
        ("Rouge\rBleu", true),
        ("Bleu\rrouge\r", true),
        ("Rouge\rVert", false),
        ("Rouge\r\rBleu", false),
        ("Vert", false),
    ] {
        db.set_values(t, 0, &[(c, value.into())]);
        assert_eq!(db.validate(t, 0).is_empty(), ok, "{value:?}");
    }
}
