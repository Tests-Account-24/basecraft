//! Lot U02: globals of unrelated tables, relationships without a match
//! criterion, serial numbers in the wrong fields, and stored calculations
//! this program evaluates each time.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use engine::Database;
use engine::replace::{ReplaceWith, replace_field_contents};
use fmp12::File;
use fmp12::schema::DataType;
use fmp12::schema_edit::{FieldSpec, RelationshipSpec, new_file};

struct Made {
    file: File,
    db: Database,
    /// `Doc` (k, t) and `Rl` (k, v, the global g).
    doc: u32,
    rl: u32,
    k: u32,
    t: u32,
    rk: u32,
    v: u32,
    g: u32,
}

fn occurrence(db: &Database, n: &str) -> u32 {
    db.occurrences.iter().find(|o| o.name == n).unwrap().id
}

fn made(related: bool) -> Made {
    let mut file = File::from_bytes(new_file("Doc").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let doc = db.tables[0].id;
    let rl = db.add_table(&mut file, "Rl").unwrap();
    let mut add = |t, n: &str, ty, global| {
        let mut s = FieldSpec::new(n, ty);
        s.storage.global = global;
        db.add_field(&mut file, t, &s).unwrap()
    };
    let k = add(doc, "k", DataType::Number, false);
    let t = add(doc, "t", DataType::Text, false);
    let rk = add(rl, "k", DataType::Number, false);
    let v = add(rl, "v", DataType::Text, false);
    let g = add(rl, "g", DataType::Number, true);
    if related {
        let (a, b) = (occurrence(&db, "Doc"), occurrence(&db, "Rl"));
        db.add_relationship(&mut file, &RelationshipSpec::equal(a, k, b, rk))
            .unwrap();
    }
    Made {
        file,
        db,
        doc,
        rl,
        k,
        t,
        rk,
        v,
        g,
    }
}

impl Made {
    fn eval(&self, src: &str) -> String {
        let to = occurrence(&self.db, "Doc");
        let scope = Default::default();
        let v = self.db.eval_source_in(src, self.doc, to, Some(0), &scope);
        v.map_or_else(|e| format!("? {}", e.code), |v| v.to_text())
    }
}

/// CAL-D4 R12, CAL-D10 R5: the value of a global is its table's, with a
/// related record, without one, and without a relationship.
#[test]
fn a_global_needs_no_related_record() {
    for related in [false, true] {
        let mut m = made(related);
        let r = m.db.new_record(m.doc).unwrap();
        m.db.set_values(m.doc, r, &[(m.k, "7".into())]);
        let x = m.db.new_record(m.rl).unwrap();
        m.db.set_values(m.rl, x, &[(m.g, "20".into()), (m.v, "v".into())]);
        assert_eq!(m.eval("Rl::g * 2"), "40", "{related}");
        // The other fields still need one.
        if related {
            assert_eq!(m.eval("Rl::v"), "");
        }
        m.db.remove_records(m.rl, &[0], false);
        assert_eq!(m.eval("Rl::g * 2"), "40", "{related}, no record");
    }
}

/// DEL-D1 R7: without a criterion no record is related, and a deletion
/// that would follow such a relationship removes nothing.
#[test]
fn a_relationship_without_a_criterion() {
    let mut m = made(true);
    for (t, k) in [(m.doc, m.k), (m.doc, m.k), (m.rl, m.rk), (m.rl, m.rk)] {
        let r = m.db.new_record(t).unwrap();
        m.db.set_values(t, r, &[(k, "1".into())]);
    }
    let (a, b) = (occurrence(&m.db, "Doc"), occurrence(&m.db, "Rl"));
    assert_eq!(m.db.related(a, 0, b).len(), 2);
    m.db.relationships[0].predicates.clear();
    assert!(m.db.related(a, 0, b).is_empty());
    let count = |m: &Made| {
        let n = |t| m.db.table(t).unwrap().records.len();
        (n(m.doc), n(m.rl))
    };
    *m.db.relationships[0].raw.last_mut().unwrap() |= fmp12::graph::RIGHT_DELETE;
    assert!(m.db.remove_records(m.doc, &[0], true).is_empty());
    assert_eq!(m.db.last_denied(), Some(engine::NO_CRITERION));
    assert_eq!(count(&m), (2, 2));
    // The side that deletes nothing, and Truncate Table, are not concerned.
    assert_eq!(m.db.remove_records(m.rl, &[0], true).len(), 1);
    assert_eq!(m.db.remove_records(m.doc, &[0], false).len(), 1);
    assert_eq!(count(&m), (1, 1));
}

/// REC-D4 R13: serial numbers go in text and number fields only.
#[test]
fn serial_numbers_in_other_fields_change_nothing() {
    for (ty, ok) in [
        (DataType::Text, true),
        (DataType::Number, true),
        (DataType::Date, false),
        (DataType::Time, false),
        (DataType::Timestamp, false),
        (DataType::Container, false),
    ] {
        let mut m = made(false);
        let spec = FieldSpec::new("x", ty);
        let x = m.db.add_field(&mut m.file, m.doc, &spec).unwrap();
        for _ in 0..2 {
            m.db.new_record(m.doc).unwrap();
        }
        let with = ReplaceWith::Serial {
            initial: "5".into(),
            increment: 1,
            update_entry: true,
        };
        let done = replace_field_contents(&mut m.db, m.doc, &[0, 1], x, &with, false);
        assert_eq!(done.is_ok(), ok, "{ty:?}");
        let v = m.db.value(m.doc, 1, x).to_text();
        assert_eq!(v, if ok { "6" } else { "" }, "{ty:?}");
    }
}

/// The result FileMaker stored for a calculation that this program cannot
/// store (it reads a related field) stays in the file when another field
/// of the record is saved.
#[test]
fn a_save_keeps_the_stored_result_it_cannot_make() {
    let mut m = made(true);
    let spec = FieldSpec::calculated("c", DataType::Text, "\"old\"");
    let c = m.db.add_field(&mut m.file, m.doc, &spec).unwrap();
    for (t, k, x) in [(m.doc, m.k, m.t), (m.rl, m.rk, m.v)] {
        let r = m.db.new_record(t).unwrap();
        m.db.set_values(t, r, &[(k, "1".into()), (x, "new".into())]);
    }
    let file = m.file.replaced(m.db.save(&m.file).unwrap()).unwrap();
    let on_disk = |file: &File, record: usize| {
        let t = fmp12::schema::tables(file).unwrap();
        let t = t.iter().find(|t| t.id == m.doc).unwrap().clone();
        let all = fmp12::schema::records_counted(file, &t).unwrap();
        let r = all.into_values().nth(record).unwrap().0;
        [m.t, c].map(|f| r.get(&f).cloned().unwrap_or_default())
    };
    assert_eq!(on_disk(&file, 0), ["new", "old"]);

    let mut db = Database::load(&file).unwrap();
    let t = db.tables.iter_mut().find(|t| t.id == m.doc).unwrap();
    let f = t.fields.iter_mut().find(|f| f.id == c).unwrap();
    assert!(f.def.stored());
    f.calc = Some("Rl::v".into());
    db.recalc = Default::default();
    db.set_values(m.doc, 0, &[(m.t, "typed".into())]);
    let r = db.new_record(m.doc).unwrap();
    db.set_values(m.doc, r, &[(m.k, "1".into())]);
    assert_eq!(db.value(m.doc, 0, c).to_text(), "new");
    let file = file.replaced(db.save(&file).unwrap()).unwrap();
    assert_eq!(on_disk(&file, 0), ["typed", "old"]);
    // A record the file does not have yet gets the result of now.
    assert_eq!(on_disk(&file, 1), ["", "new"]);
}
