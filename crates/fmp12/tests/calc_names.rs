//! A calculation whose fields have names that need `${…}`, through the
//! schema editor: an option changed keeps the formula.

// Helpers outside #[test] functions may unwrap, expect and panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmp12::calc;
use fmp12::schema::DataType;
use fmp12::schema_edit::{Editor, FieldSpec, FieldType};

#[test]
fn an_option_changed_keeps_the_formula() {
    let bytes = fmp12::schema_edit::new_file("Contacts").unwrap();
    let file = fmp12::File::from_bytes(bytes).unwrap();
    let mut ed = Editor::open(&file).unwrap();
    let (t, ..) = ed.add_table("Ventes").unwrap();
    for n in ["Prix", "TVA", "Prix-TVA", "Symbol"] {
        ed.add_field(t, &FieldSpec::new(n, DataType::Number))
            .unwrap();
    }
    let formula = "${Prix-TVA} * 2 & ${Symbol}";
    let spec = FieldSpec::calculated("Calc", DataType::Text, formula);
    let id = ed.add_field(t, &spec).unwrap();
    let mut spec = ed.field_spec(t, id).unwrap();
    assert!(matches!(&spec.field_type, FieldType::Calculated { formula: f, .. } if f == formula));
    spec.storage.repetitions = 3;
    ed.set_field(t, id, &spec).unwrap();
    let spec = ed.field_spec(t, id).unwrap();
    assert!(matches!(&spec.field_type, FieldType::Calculated { formula: f, .. } if f == formula));
}

/// What the calculation editors' field lists insert.
#[test]
fn field_text() {
    assert_eq!(calc::field_text(None, "Clé primaire"), "Clé primaire");
    assert_eq!(calc::field_text(None, "Symbol"), "${Symbol}");
    assert_eq!(calc::field_text(Some("T"), "E-mail"), "T::${E-mail}");
    assert_eq!(calc::field_text(Some("A/B"), "x"), "${A/B}::x");
}
