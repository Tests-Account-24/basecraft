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

/// Several criteria (FileMaker 26, facts N): the first criterion, in the
/// relationship's order, that keeps no record moves to the nearest value
/// among those kept before it; the later ones are ignored.
#[test]
fn nearest_key_with_several_criteria() {
    use fmp12::graph::{JoinOp, Predicate};
    let rates = [
        ["a", "x", "10", "5"],
        ["a", "x", "20", "15"],
        ["a", "x", "30", "25"],
        ["a", "y", "16", "50"],
        ["b", "x", "12", "7"],
        ["b", "x", "18", "40"],
        ["c", "y", "15", "1"],
        ["d", "x", "17", "3"],
    ];
    const NAMES: [&str; 4] = ["Grp", "Cat", "Qty", "Lim"];
    // Four fields without a record.
    const NONE: &str = "? ? ? ?";
    let (group, qty) = (("Grp", JoinOp::Equal, "Grp"), ("Qty", JoinOp::Equal, "Qty"));
    let less = ("Qty", JoinOp::Less, "Lim");
    let more = ("Qty", JoinOp::Greater, "Lim");
    let from = ("Qty", JoinOp::GreaterOrEqual, "Qty");
    let cat = ("Cat", JoinOp::Equal, "Cat");
    // Criteria; Grp, Cat, Qty; the record of the next lower, higher value.
    type Row<'a> = (Vec<(&'a str, JoinOp, &'a str)>, [&'a str; 3], [&'a str; 2]);
    let rows: Vec<Row> = vec![
        (
            vec![group, qty],
            ["a", "", "17"],
            ["a y 16 50", "a x 20 15"],
        ),
        (vec![qty, group], ["a", "", "17"], [NONE, "d x 17 3"]),
        (vec![group, qty], ["c", "", "12"], [NONE, "c y 15 1"]),
        (vec![group, qty], ["bb", "", "18"], ["b x 12 7", "c y 15 1"]),
        (
            vec![group, cat, qty],
            ["a", "x", "17"],
            ["a x 10 5", "a x 20 15"],
        ),
        (vec![group, less], ["c", "", "12"], ["c y 15 1", NONE]),
        (vec![group, less], ["a", "", "99"], ["a y 16 50", NONE]),
        (vec![group, more], ["a", "", "5"], [NONE, "a x 20 15"]),
        (vec![group, from], ["c", "", "12"], [NONE, "c y 15 1"]),
        (vec![more, group], ["a", "", "5"], [NONE, "c y 15 1"]),
        // An empty key, first or last, moves nothing.
        (vec![group, qty], ["", "", "17"], [NONE, NONE]),
        (vec![group, qty], ["a", "", ""], [NONE, NONE]),
        (vec![group, qty], ["bb", "", ""], [NONE, NONE]),
        // All the criteria met: the first record made, both ways.
        (
            vec![group, qty],
            ["b", "", "18"],
            ["b x 18 40", "b x 18 40"],
        ),
        (
            vec![group, less],
            ["a", "", "12"],
            ["a x 20 15", "a x 20 15"],
        ),
    ];
    for (criteria, keys, want) in rows {
        let file = fmp12::schema_edit::new_file("Doc").unwrap();
        let mut file = fmp12::File::from_bytes(file).unwrap();
        let mut db = Database::load(&file).unwrap();
        let d = db.tables[0].id;
        let rl = db.add_table(&mut file, "Rates").unwrap();
        let mut fields = |db: &mut Database, t| {
            NAMES.map(|n| {
                let ty = match n {
                    "Grp" | "Cat" => DataType::Text,
                    _ => DataType::Number,
                };
                db.add_field(&mut file, t, &FieldSpec::new(n, ty)).unwrap()
            })
        };
        let (left, right) = (fields(&mut db, d), fields(&mut db, rl));
        let to = |db: &Database, n: &str| db.occurrences.iter().find(|o| o.name == n).unwrap().id;
        let (dto, rto) = (to(&db, "Doc"), to(&db, "Rates"));
        let at = |n: &str| NAMES.iter().position(|x| *x == n).unwrap();
        let mut spec = RelationshipSpec::equal(dto, left[0], rto, right[0]);
        let criterion = |&(l, op, r): &(&str, JoinOp, &str)| Predicate {
            op,
            left_field: left[at(l)],
            right_field: right[at(r)],
        };
        spec.predicates = criteria.iter().map(criterion).collect();
        db.add_relationship(&mut file, &spec).unwrap();
        let mut add = |t, fields: &[u32], values: &[&str]| {
            let r = db.new_record(t).unwrap();
            let v = fields.iter().zip(values);
            let v: Vec<_> = v.map(|(f, v)| (*f, v.to_string())).collect();
            db.set_values(t, r, &v);
            r
        };
        for x in &rates {
            add(rl, &right, x);
        }
        let r = add(d, &left, &keys);
        let all = NAMES.map(|n| format!("LookupNext ( Rates::{n} ; WAY )"));
        let all = all.join(" & \" \" & ");
        // Again with the index the first lookups leave.
        for _ in 0..3 {
            let got = ["Lower", "Higher"].map(|way| {
                let scope = Default::default();
                let src = all.replace("WAY", way);
                match db.eval_source_in(&src, d, dto, Some(r), &scope) {
                    Ok(x) => x.to_text(),
                    Err(e) => format!("? {}", e.code),
                }
            });
            assert_eq!(got, want, "{criteria:?} {keys:?}");
        }
    }
}

/// A relationship whose far match field is a stored calculation is followed
/// through its index again once a record typed into is committed: a lookup
/// reads a few values, not every record of the table.
#[test]
#[ignore = "defect found 2026-12-29"]
fn index_on_a_stored_calculation_is_back_after_typing() {
    use engine::work;
    use fmp12::schema_edit::{Editor, FieldType};
    let file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("A").unwrap()).unwrap();
    let mut ed = Editor::open(&file).unwrap();
    let (a, to) = (ed.table_id("A").unwrap(), ed.occurrence_id("A").unwrap());
    let x = (ed.add_field(a, &FieldSpec::new("x", DataType::Number))).unwrap();
    let calc = FieldSpec {
        field_type: FieldType::Calculated {
            formula: "x".into(),
            stored: true,
            context: None,
            skip_empty: false,
        },
        ..FieldSpec::new("k", DataType::Number)
    };
    let k = ed.add_field(a, &calc).unwrap();
    let same = ed.add_occurrence(a, "Same").unwrap();
    (ed.add_relationship(&RelationshipSpec::equal(to, x, same, k))).unwrap();
    let file = fmp12::File::from_bytes(ed.finish().unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let n = 600;
    for i in 0..n {
        let r = db.new_record(a).unwrap();
        db.set_values(a, r, &[(x, i.to_string())]);
    }
    let look = |db: &Database, r: usize| work::reads(|| db.related(to, r, same));
    look(&db, 0);
    look(&db, 1);
    let (reads, got) = look(&db, 2);
    assert_eq!(got, [2]);
    assert!(reads < 40, "before: {reads} values read");

    // A character typed in record 5, the screen drawn meanwhile.
    db.typing((a, 5, x), "5".into(), true);
    let tb = db.table_mut(a, 5).unwrap();
    tb.raw_edit(5, x).unwrap().push('0');
    tb.changed_at(5, x);
    // (Without these two lookups the index is back: the test passes.)
    assert_eq!(look(&db, 2).1, [2]);
    assert_eq!(look(&db, 3).1, [3]);
    // The field left: its calculation follows.
    db.set_typed((a, 5, x), "50".into());
    assert_eq!(db.value(a, 5, k).to_text(), "50");
    // (An index is made at the second lookup.)
    for r in 2..5 {
        look(&db, r);
    }
    let (reads, got) = look(&db, 6);
    assert_eq!(got, [6]);
    assert!(reads < 40, "after the field is left: {reads} values read");
}
