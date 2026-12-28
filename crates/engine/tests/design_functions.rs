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
    ];
    let eval = |db: &Database, src: &str| {
        let v = db.eval_source(src, t, to, None);
        v.to_text().replace('\r', "|")
    };
    for (src, want) in [
        ("ScriptNames ( \"\" )", "S1|Été"),
        ("ScriptIDs ( \"\" )", "1|3"),
        ("FieldNames ( \"\" ; \"P\" )", "t|C::t|n"),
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
            "po|<|>|fn|n5|<|n6|<|>|>",
        ),
    ] {
        assert_eq!(eval(&db, src), want, "{src}");
    }
    assert!(eval(&db, "GetFieldsOnLayout ( \"P\" )").contains("\"P::n\""));
    // A schema edit keeps the scripts, edited since the file was read too.
    db.set_scripts(&[script(1, "S2", 0)]);
    db.add_field(&mut file, t, &FieldSpec::new("z", DataType::Text))
        .unwrap();
    assert_eq!(eval(&db, "ScriptNames ( \"\" )"), "S2");
}
