//! Calculations through relationships on a real database: LookupNext
//! (CAL-17 §2.9, LK11, LK15) and GetRecordIDsFromFoundSet (CAL-21 v1.1.2
//! §2.3, R01).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use engine::Database;
use fmp12::schema::DataType;
use fmp12::schema_edit::{FieldSpec, RelationshipSpec};

#[test]
fn nearest_key_and_related_ids() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Doc").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let d = db.tables[0].id;
    let rl = db.add_table(&mut file, "Rl").unwrap();
    let mut add = |db: &mut Database, t, n: &str| {
        db.add_field(&mut file, t, &FieldSpec::new(n, DataType::Number))
            .unwrap()
    };
    let (kx, k, v) = (
        add(&mut db, d, "kx"),
        add(&mut db, rl, "k"),
        add(&mut db, rl, "v"),
    );
    let to = |db: &Database, n: &str| db.occurrences.iter().find(|o| o.name == n).unwrap().id;
    let (dto, rto) = (to(&db, "Doc"), to(&db, "Rl"));
    // The Rl side on the left: the direction does not matter.
    db.add_relationship(&mut file, &RelationshipSpec::equal(rto, k, dto, kx))
        .unwrap();
    for x in ["100", "50", "500", "2", ""] {
        let r = db.new_record(d).unwrap();
        db.set_values(d, r, &[(kx, x.into())]);
    }
    for (a, b) in [("7", "20"), ("7", "5"), ("100", "1")] {
        let r = db.new_record(rl).unwrap();
        db.set_values(rl, r, &[(k, a.into()), (v, b.into())]);
    }
    let eval = |r: usize, src: &str| {
        let scope = Default::default();
        match db.eval_source_in(src, d, dto, Some(r), &scope) {
            Ok(x) => x.to_text(),
            Err(e) => format!("? {}", e.code),
        }
    };
    // kx = 100, 50, 500 (the spec's table), 2, empty.
    let lower = ["1", "20", "1", "? 401", "? 401"];
    let higher = ["1", "1", "? 401", "20", "? 401"];
    for r in 0..5 {
        assert_eq!(eval(r, "LookupNext ( Rl::v ; Lower )"), lower[r], "{r}");
        assert_eq!(eval(r, "LookupNext ( Rl::v ; Higher )"), higher[r], "{r}");
    }
    let ids = |r| eval(r, "GetRecordIDsFromFoundSet ( 0 ; \"Rl\" )");
    let third = db.table(rl).unwrap().records[2].id.to_string();
    assert_eq!(ids(0), third);
    assert_eq!(ids(1), "");
}

/// Several criteria: the nearest value of the last `=` one among the
/// records the others hold for.
#[test]
fn nearest_key_with_several_criteria() {
    use fmp12::graph::{JoinOp, Predicate};
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Doc").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let d = db.tables[0].id;
    let rl = db.add_table(&mut file, "Rl").unwrap();
    let mut add = |db: &mut Database, t, n: &str| {
        db.add_field(&mut file, t, &FieldSpec::new(n, DataType::Number))
            .unwrap()
    };
    let [item, qty, top] = ["item", "qty", "top"].map(|n| add(&mut db, d, n));
    let [ritem, rqty, v] = ["ritem", "rqty", "v"].map(|n| add(&mut db, rl, n));
    let to = |db: &Database, n: &str| db.occurrences.iter().find(|o| o.name == n).unwrap().id;
    let (dto, rto) = (to(&db, "Doc"), to(&db, "Rl"));
    let on = |op, left_field, right_field| Predicate {
        op,
        left_field,
        right_field,
    };
    let mut spec = RelationshipSpec::equal(dto, item, rto, ritem);
    spec.predicates.push(on(JoinOp::Equal, qty, rqty));
    spec.predicates.push(on(JoinOp::GreaterOrEqual, top, v));
    db.add_relationship(&mut file, &spec).unwrap();
    // Item 2 has the closest quantities; v 99 is over `top`.
    for x in [[1, 10, 5], [1, 100, 6], [1, 45, 99], [2, 49, 7], [2, 51, 8]] {
        let r = db.new_record(rl).unwrap();
        let x = x.map(|n: i32| n.to_string());
        let [a, b, c] = x;
        db.set_values(rl, r, &[(ritem, a), (rqty, b), (v, c)]);
    }
    let r = db.new_record(d).unwrap();
    let mut eval = |item_is: &str, src: &str| {
        let set = [(item, item_is), (qty, "50"), (top, "20")].map(|(f, v)| (f, v.to_string()));
        db.set_values(d, r, &set);
        let scope = Default::default();
        match db.eval_source_in(src, d, dto, Some(r), &scope) {
            Ok(x) => x.to_text(),
            Err(e) => format!("? {}", e.code),
        }
    };
    let (lower, higher) = (
        "LookupNext ( Rl::v ; Lower )",
        "LookupNext ( Rl::v ; Higher )",
    );
    assert_eq!([eval("1", lower), eval("1", higher)], ["5", "6"]);
    assert_eq!([eval("2", lower), eval("2", higher)], ["7", "8"]);
    assert_eq!([eval("3", lower), eval("3", higher)], ["? 401", "? 401"]);
}
