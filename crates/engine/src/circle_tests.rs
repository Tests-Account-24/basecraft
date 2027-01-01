//! Calculations that need themselves: directly, through a relationship, a
//! sort, a summary, a list, a query… Each gives a value; none ends the
//! program or keeps it. And long chains that end give what they should.
//! All on the stack of a program's main thread on Windows (1 MB).

use std::time::Duration;

use calc::Value;
use fmp12::File;
use fmp12::graph::SortKey;
use fmp12::schema::{DataType, Lookup, NoMatch, SummaryOp};
use fmp12::schema_edit::{
    AutoEnter, CustomFunctionSpec, Editor, FieldSpec, FieldType, RelationshipSpec, new_file,
};
use fmp12::scripts::SortOrder;
use fmp12::valuelists::Source;

use crate::{Database, rep_key};

/// Runs `f` on a 1 MB stack; a test that never ends fails.
fn small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, wait) = std::sync::mpsc::channel();
    let t = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || done.send(f()));
    let t = t.unwrap();
    match wait.recv_timeout(Duration::from_secs(120)) {
        Ok(v) => v,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!("still running"),
        Err(_) => std::panic::resume_unwind(t.join().unwrap_err()),
    }
}

/// A file with table `A` (number `x`), and what the tests add to it.
struct Made {
    ed: Editor,
    a: u32,
    to: u32,
    x: u32,
}

fn number(name: &str) -> FieldSpec {
    FieldSpec::new(name, DataType::Number)
}

/// An unstored calculation, « Do not evaluate if all referenced fields are
/// empty » on or off.
fn unstored(name: &str, formula: &str, skip: bool) -> FieldSpec {
    FieldSpec {
        field_type: FieldType::Calculated {
            formula: formula.into(),
            stored: false,
            context: None,
            skip_empty: skip,
        },
        ..number(name)
    }
}

impl Made {
    fn new() -> Made {
        let file = File::from_bytes(new_file("A").unwrap()).unwrap();
        let mut ed = Editor::open(&file).unwrap();
        let (a, to) = (ed.table_id("A").unwrap(), ed.occurrence_id("A").unwrap());
        let x = ed.add_field(a, &number("x")).unwrap();
        Made { ed, a, to, x }
    }
    fn add(&mut self, f: &FieldSpec) -> u32 {
        self.ed.add_field(self.a, f).unwrap()
    }
    /// Unstored calculations of `A` that name each other: made first, then
    /// given their formulas.
    fn ring(&mut self, skip: bool, all: &[(&str, &str)]) -> Vec<u32> {
        let ids: Vec<u32> = all.iter().map(|c| self.add(&number(c.0))).collect();
        for (id, c) in ids.iter().zip(all) {
            (self.ed.set_field(self.a, *id, &unstored(c.0, c.1, skip))).unwrap();
        }
        ids
    }
    /// Another occurrence of `A`, `name`, where `A::left op name::right`.
    fn itself(&mut self, name: &str, left: u32, op: fmp12::graph::JoinOp, right: u32) -> u32 {
        let to = self.ed.add_occurrence(self.a, name).unwrap();
        let mut rel = RelationshipSpec::equal(self.to, left, to, right);
        rel.predicates[0].op = op;
        self.ed.add_relationship(&rel).unwrap();
        to
    }
    /// The file read, with `n` records of `A` whose `x` is 1, 2, 3…
    fn db(self, n: usize) -> Database {
        let mut db = Database::load(&File::from_bytes(self.ed.finish().unwrap()).unwrap()).unwrap();
        for i in 0..n {
            let r = db.new_record(self.a).unwrap();
            db.set_values(self.a, r, &[(self.x, (i + 1).to_string())]);
        }
        db
    }
}

/// Every value of every record, and what follows each relationship.
fn read_all(db: &Database) -> Vec<String> {
    let mut out = Vec::new();
    for t in &db.tables {
        for r in 0..t.records.len() {
            out.extend(t.fields.iter().map(|f| db.value(t.id, r, f.id).to_text()));
            for from in db.occurrences.iter().filter(|o| o.base_table == t.id) {
                for to in &db.occurrences {
                    db.related(from.id, r, to.id);
                }
            }
        }
    }
    out
}

fn column(db: &Database, table: u32, field: u32) -> Vec<String> {
    let n = db.table(table).unwrap().records.len();
    (0..n)
        .map(|r| db.value(table, r, field).to_text())
        .collect()
}

/// The report: the calculation is the match field of the relationship it
/// reads through.
#[test]
fn a_calculation_through_a_relationship_it_is_the_match_field_of() {
    let (tip, settings) = small_stack(|| {
        let file = File::from_bytes(new_file("Settings").unwrap()).unwrap();
        let mut ed = Editor::open(&file).unwrap();
        let (s, sto) = (
            ed.table_id("Settings").unwrap(),
            ed.occurrence_id("Settings").unwrap(),
        );
        let set = ed.add_field(s, &number("Tip")).unwrap();
        let (r, rto, _) = ed.add_table("Recipes").unwrap();
        let tip = ed.add_field(r, &number("tip")).unwrap();
        let rel = RelationshipSpec::equal(sto, set, rto, tip);
        ed.add_relationship(&rel).unwrap();
        ed.set_field(r, tip, &unstored("tip", "Settings::Tip", true))
            .unwrap();
        let file = File::from_bytes(ed.finish().unwrap()).unwrap();
        let mut db = Database::load(&file).unwrap();
        let one = db.new_record(s).unwrap();
        db.set_values(s, one, &[(set, "10".into())]);
        db.new_record(r).unwrap();
        // 🔸 What FileMaker shows is not measured.
        (db.value(r, 0, tip), db.related(sto, 0, rto))
    });
    assert_eq!((tip, settings), (Value::empty(), vec![]));
}

/// CAL-03 §2.5: each once, in definition order, those not evaluated yet
/// reading as empty; whichever is asked first.
#[test]
fn calculations_naming_each_other() {
    let got = small_stack(|| {
        let mut m = Made::new();
        let own = m.ring(false, &[("own", "own + 1")]);
        let ring = m.ring(false, &[("q", "r + 1"), ("r", "s + 1"), ("s", "q + 1")]);
        let on = m.ring(true, &[("t", "u + x"), ("u", "t + x")]);
        let ids = [own, ring, on].concat();
        let a = m.a;
        let db = m.db(2);
        let forth: Vec<String> = ids.iter().map(|f| db.value(a, 1, *f).to_text()).collect();
        let back = ids.iter().rev().map(|f| db.value(a, 1, *f).to_text());
        let mut back: Vec<String> = back.collect();
        back.reverse();
        assert_eq!(forth, back);
        forth
    });
    assert_eq!(got, ["1", "1", "1", "2", "2", "4"]);
}

/// Calculations that name each other and never need themselves: on the
/// record before, or in one case each. In both orders of definition.
#[test]
fn calculations_naming_each_other_without_a_circle() {
    small_stack(|| {
        for turned in [false, true] {
            let mut m = Made::new();
            let before = "GetNthRecord ( balance ; Get ( RecordNumber ) - 1 )";
            let carried = format!("If ( Get ( RecordNumber ) > 1 ; {before} ; 0 )");
            let mut all = [
                ("balance", "x + carried"),
                ("carried", carried.as_str()),
                ("net", "If ( x > 2 ; gross * 2 ; x )"),
                ("gross", "If ( x > 2 ; x ; net * 3 )"),
            ];
            if turned {
                all.reverse();
            }
            let mut ids = m.ring(false, &all);
            if turned {
                ids.reverse();
            }
            let a = m.a;
            let db = m.db(4);
            let got: Vec<_> = ids.iter().map(|f| column(&db, a, *f).join(" ")).collect();
            assert_eq!(got, ["1 3 6 10", "0 1 3 6", "1 2 6 8", "3 6 3 4"]);
        }
    });
}

/// Through functions that name a field in a text, or another record.
#[test]
fn a_calculation_read_by_name_or_by_record() {
    small_stack(|| {
        let mut m = Made::new();
        m.ring(
            true,
            &[
                ("a", "x + GetField ( \"a\" )"),
                ("b", "x + Evaluate ( \"b + a\" )"),
                ("c", "x + GetNthRecord ( c ; Get ( RecordNumber ) )"),
                (
                    "d",
                    "x + GetNthRecord ( d ; Mod ( Get ( RecordNumber ) ; 3 ) + 1 )",
                ),
                ("e", "x + Sum ( e ) + Lookup ( A::e ; 1 )"),
                ("f", "x + If ( IsValid ( f ) ; f ; 1 )"),
            ],
        );
        read_all(&m.db(3))
    });
}

/// A stored calculation that comes to an unstored one of its table by a
/// name in a text.
#[test]
fn a_stored_calculation_reading_an_unstored_one_by_name() {
    let got = small_stack(|| {
        let mut m = Made::new();
        let un = m.add(&unstored("un", "x * 2", true));
        let c = FieldSpec::calculated("c", DataType::Number, "x + GetField ( \"un\" )");
        let c = m.add(&c);
        let a = m.a;
        let db = m.db(3);
        (column(&db, a, un), column(&db, a, c))
    });
    assert_eq!(got.0, ["2", "4", "6"]);
    assert_eq!(got.1, ["3", "6", "9"]);
}

/// A calculation counting the records whose own calculation matches: every
/// record needs every other.
#[test]
fn every_record_needs_every_other() {
    use fmp12::graph::JoinOp;
    small_stack(|| {
        for op in [JoinOp::Equal, JoinOp::NotEqual, JoinOp::Cartesian] {
            let mut m = Made::new();
            let c = m.add(&number("c"));
            m.itself("Other", m.x, op, c);
            let f = "Count ( Other::x ) + Sum ( Other::c )";
            (m.ed.set_field(m.a, c, &unstored("c", f, true))).unwrap();
            read_all(&m.db(60));
        }
    });
}

/// Through three relationships, and a sort of one by the calculation.
#[test]
fn a_calculation_through_several_relationships_and_their_sort() {
    small_stack(|| {
        let mut m = Made::new();
        let ids = m.ring(true, &[("c", "x"), ("d", "x")]);
        let mut from = (m.to, ids[0]);
        for (i, name) in ["B", "C", "D"].iter().enumerate() {
            let (t, to, _) = m.ed.add_table(name).unwrap();
            let k = m.ed.add_field(t, &number("k")).unwrap();
            let f = m.ed.add_field(t, &number("f")).unwrap();
            let mut rel = RelationshipSpec::equal(from.0, from.1, to, k);
            rel.right_options.sort = vec![SortKey::new(to, f, SortOrder::Descending)];
            rel.left_options.sort = vec![SortKey::new(from.0, from.1, SortOrder::Ascending)];
            m.ed.add_relationship(&rel).unwrap();
            let up = unstored("f", "k + A::c + Sum ( A::d )", i % 2 == 0);
            m.ed.set_field(t, f, &up).unwrap();
            from = (to, f);
        }
        for (id, n) in ids.iter().zip(["c", "d"]) {
            let f = "Sum ( D::f ) + D::k + C::f + x";
            m.ed.set_field(m.a, *id, &unstored(n, f, true)).unwrap();
        }
        let mut db = m.db(5);
        for t in 1..4 {
            let (id, k) = (db.tables[t].id, db.tables[t].fields[0].id);
            for i in 0..5 {
                let r = db.new_record(id).unwrap();
                db.set_values(id, r, &[(k, i.to_string())]);
            }
        }
        read_all(&db)
    });
}

/// A total of a calculation that reads the total.
#[test]
fn a_calculation_and_its_summary() {
    small_stack(|| {
        let mut m = Made::new();
        let c = m.add(&number("c"));
        let mut total = FieldSpec::summary("total", SummaryOp::Total, c);
        let s = m.add(&total);
        total.name = "run".into();
        total.field_type = FieldType::Summary {
            op: SummaryOp::Total,
            field: c,
            running: true,
            by: Some(c),
        };
        let run = m.add(&total);
        let f = "x / total + GetSummary ( run ; c ) + GetSummary ( total ; total )";
        (m.ed.set_field(m.a, c, &unstored("c", f, true))).unwrap();
        let a = m.a;
        let db = m.db(40);
        let found: Vec<usize> = (0..40).collect();
        for r in [0, 20] {
            for f in [c, s, run] {
                let sort = [(c, crate::Order::Ascending).into()];
                let set = crate::FoundSet {
                    table: a,
                    records: &found,
                    sort: &sort,
                };
                db.value_in(a, r, f, 1, Some(set));
            }
        }
        let mut sorted = found.clone();
        crate::sort(&db, a, &mut sorted, &[(c, crate::Order::Ascending)]);
        read_all(&db)
    });
}

/// Summary fields of summary fields, which only a damaged file has.
#[test]
fn summaries_of_each_other() {
    small_stack(|| {
        let mut m = Made::new();
        let s = m.add(&FieldSpec::summary("s", SummaryOp::Total, m.x));
        let t = m.add(&FieldSpec::summary("t", SummaryOp::Total, m.x));
        let mut db = m.db(30);
        for (f, of) in [(s, t), (t, s)] {
            let d = db.tables[0].fields.iter_mut().find(|x| x.id == f).unwrap();
            d.def.summary_raw = fmp12::schema::Field::summary_bytes(fmp12::schema::Summary {
                op: SummaryOp::Total,
                field: of,
            });
        }
        read_all(&db)
    });
}

/// A value list of the related values of the calculation that reads it.
#[test]
fn a_calculation_and_its_value_list() {
    small_stack(|| {
        let mut m = Made::new();
        let c = m.add(&number("c"));
        let other = m.itself("Other", m.x, fmp12::graph::JoinOp::LessOrEqual, c);
        for (name, from) in [("All", None), ("Mine", Some(m.to))] {
            let source = Source::Field {
                to: other,
                field: c,
                second: None,
                second_only: false,
                sort_by_second: false,
                related_from: from,
                resort: None,
            };
            m.ed.add_value_list(name, &source).unwrap();
        }
        let f = "x + ValueCount ( ValueListItems ( \"\" ; \"Mine\" ) & ¶ & \
                 ValueListItems ( \"\" ; \"All\" ) )";
        (m.ed.set_field(m.a, c, &unstored("c", f, true))).unwrap();
        let db = m.db(12);
        for l in 1..3 {
            db.value_list_values(l);
        }
        read_all(&db)
    });
}

/// ExecuteSQL reads only the columns its query names: a calculation may
/// query its own table, and list the names of any value list.
#[test]
fn a_query_of_the_calculation_s_own_table() {
    let got = small_stack(|| {
        let mut m = Made::new();
        let f = "ExecuteSQL ( \"SELECT SUM ( \\\"x\\\" ) , COUNT ( * ) FROM A\" ; \"/\" ; \"\" )";
        let all = m.add(&FieldSpec {
            data_type: DataType::Text,
            ..unstored("sum of x", f, false)
        });
        let list = Source::Field {
            to: m.to,
            field: all,
            second: None,
            second_only: false,
            sort_by_second: false,
            related_from: None,
            resort: None,
        };
        m.ed.add_value_list("Sums", &list).unwrap();
        // A quote in a name is written twice in the query.
        m.add(&unstored("a\"b", "x * 2", false));
        let f = "ExecuteSQL ( \"SELECT SUM ( \\\"a\\\"\\\"b\\\" ) FROM A\" ; \"\" ; \"\" )";
        let quote = m.add(&unstored("quote", f, false));
        let names = m.add(&FieldSpec {
            data_type: DataType::Text,
            ..unstored("names", "ValueListNames ( \"\" )", false)
        });
        // These do need themselves.
        let own = "x + ExecuteSQL ( \"SELECT SUM ( c ) FROM A\" ; \"\" ; \"\" )";
        let every = "x + Length ( ExecuteSQL ( \"SELECT * FROM A\" ; \"\" ; \"\" ) )";
        m.ring(true, &[("c", own), ("d", every)]);
        let a = m.a;
        let db = m.db(20);
        let got = (
            db.value(a, 3, all).to_text(),
            db.value(a, 3, names).to_text(),
            db.value(a, 3, quote).to_text(),
        );
        read_all(&db);
        got
    });
    assert_eq!(got, ("210/20".into(), "Sums".into(), "420".into()));
}

/// Lookups and auto-enter calculations that fill each other's fields, and a
/// match field worked out from what is looked up; a validation reading them.
#[test]
fn fields_that_fill_each_other() {
    small_stack(|| {
        let mut m = Made::new();
        let c = m.add(&number("c"));
        let y = m.add(&number("y"));
        let z = m.add(&number("z"));
        let other = m.itself("Other", c, fmp12::graph::JoinOp::Equal, c);
        let lookup = Lookup {
            context: m.to,
            from: other,
            field: y,
            no_match: NoMatch::Lower,
            copy_empty: false,
        };
        let mut spec = number("y");
        spec.auto_enter.lookup = Some(lookup);
        spec.validation.always = true;
        spec.validation.calculation = Some("c > Sum ( Other::c ) + y".into());
        spec.validation.message = Some("c & Other::y".into());
        m.ed.set_field(m.a, y, &spec).unwrap();
        let auto = AutoEnter {
            calculation: Some("x + y + z + Other::c".into()),
            replace_existing: true,
            ..Default::default()
        };
        let mut spec = number("z");
        spec.auto_enter = auto;
        m.ed.set_field(m.a, z, &spec).unwrap();
        (m.ed
            .set_field(m.a, c, &unstored("c", "x + y + z + Other::z", true)))
        .unwrap();
        let a = m.a;
        let mut db = m.db(8);
        for r in 0..8 {
            db.set_values(a, r, &[(z, "3".into())]);
            db.validate(a, r);
            db.validation_message(a, r, y);
        }
        read_all(&db)
    });
}

/// A calculation of one repetition may read another of its own.
#[test]
fn a_repetition_reads_the_one_before() {
    let got = small_stack(|| {
        let mut m = Made::new();
        let c = m.add(&number("c"));
        let f = "Let ( n = Get ( CalculationRepetitionNumber ) ; \
                 If ( n = 1 ; 1 ; 2 * GetRepetition ( c ; n - 1 ) ) )";
        let mut spec = unstored("c", f, false);
        spec.storage.repetitions = 5;
        m.ed.set_field(m.a, c, &spec).unwrap();
        let a = m.a;
        let db = m.db(1);
        let at = |n| db.value_rep(a, 0, c, n).to_text();
        assert_ne!(rep_key(c, 1), rep_key(c, 5));
        [1, 2, 3, 4, 5].map(at)
    });
    assert_eq!(got, ["1", "2", "4", "8", "16"]);
}

/// A running total by GetNthRecord, 3,000 records deep.
#[test]
fn a_running_total_through_the_record_before() {
    let got = small_stack(|| {
        let mut m = Made::new();
        let c = m.add(&number("c"));
        let f = "x + If ( Get ( RecordNumber ) > 1 ; \
                 GetNthRecord ( c ; Get ( RecordNumber ) - 1 ) )";
        (m.ed.set_field(m.a, c, &unstored("c", f, true))).unwrap();
        let a = m.a;
        m.db(3000).value(a, 2999, c).to_text()
    });
    assert_eq!(got, "4501500");
}

/// One too deep for the memory calculations may hold is `?`; the records
/// before it have their totals still. (A debug build's stack is the larger.)
#[test]
fn a_running_total_too_long() {
    let got = small_stack(|| {
        let mut m = Made::new();
        let c = m.add(&number("c"));
        let f = "1 + If ( Get ( RecordNumber ) > 1 ;                  GetNthRecord ( c ; Get ( RecordNumber ) - 1 ) )";
        (m.ed.set_field(m.a, c, &unstored("c", f, false))).unwrap();
        let a = m.a;
        let db = m.db(1000);
        let full = calc::hold(calc::MOST_HELD);
        let last = db.value(a, 999, c).to_text();
        drop(full);
        assert_eq!(calc::held(), 0);
        [
            last,
            db.value(a, 4, c).to_text(),
            db.value(a, 999, c).to_text(),
        ]
    });
    assert_eq!(got, ["?", "5", "1000"]);
}

/// An evaluation that panics leaves nothing open.
#[test]
fn a_panic_leaves_nothing_open() {
    small_stack(|| {
        let mut m = Made::new();
        let c = m.add(&unstored("c", "x * 2", false));
        let a = m.a;
        let db = m.db(1);
        let run = || db.once((a, 0, c, 1), || panic!("on purpose"));
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err());
        assert_eq!((db.value(a, 0, c).to_text(), calc::held()), ("2".into(), 0));
    });
}

/// Calculations each reading the one before, twice, by a formula that may
/// be kept meanwhile and one that may not: read once each, not 2^25 times.
#[test]
fn a_long_chain_of_calculations() {
    let got = small_stack(|| {
        let mut m = Made::new();
        let mut last = [0; 2];
        for i in 1..=25 {
            for (k, c) in ["c", "d"].iter().enumerate() {
                let before = match i {
                    1 => "x".to_string(),
                    i => format!("{c}{}", i - 1),
                };
                let f = match k {
                    0 => format!("{before} + {before} - {before} + 1"),
                    _ => format!("{before} + Get ( RecordNumber )"),
                };
                last[k] = m.add(&unstored(&format!("{c}{i}"), &f, true));
            }
        }
        let a = m.a;
        let db = m.db(1);
        last.map(|f| db.value(a, 0, f).to_text())
    });
    assert_eq!(got, ["26", "26"]);
}

/// A total over a tree of records, each reading those under it.
#[test]
fn a_total_down_a_tree() {
    let got = small_stack(|| {
        let mut m = Made::new();
        let up = m.add(&number("up"));
        let under = m.itself("Under", m.x, fmp12::graph::JoinOp::Equal, up);
        assert!(under != m.to);
        let c = m.add(&number("c"));
        let mut own = unstored("c", "1 + Sum ( Under::c )", false);
        // Seen from any record, its own children.
        if let FieldType::Calculated { context, .. } = &mut own.field_type {
            *context = Some(m.to);
        }
        m.ed.set_field(m.a, c, &own).unwrap();
        let a = m.a;
        let mut db = m.db(400);
        for r in 1..400 {
            db.set_values(a, r, &[(up, r.to_string())]);
        }
        db.value(a, 0, c).to_text()
    });
    assert_eq!(got, "400");
}

/// Custom functions: 49,999 calls (SCH-07 §2.5) whatever function the call
/// is an argument of, then `?`; one that never ends. (Fewer in a debug
/// build: its stack is six times larger, [`calc::MOST_HELD`].)
#[test]
fn deep_and_endless_custom_functions() {
    const DEEP: usize = if cfg!(debug_assertions) { 5000 } else { 20_000 };
    let got = small_stack(|| {
        let mut m = Made::new();
        let f = |name: &str, formula: &str| CustomFunctionSpec {
            name: name.into(),
            params: vec!["n".into()],
            formula: formula.into(),
            ..Default::default()
        };
        for c in [
            f("Down", "If ( n > 1 ; Max ( n ; Down ( n - 1 ) ) ; 1 )"),
            f("Ever", "Ever ( n + 1 )"),
            f("Wide", "Max ( Wide ( n + 1 ) ; Wide ( n + 2 ) )"),
        ] {
            m.ed.add_custom_function(&c).unwrap();
        }
        let of = |n: &str| unstored(n, &format!("{n} ( x )"), true);
        let deep = m.add(&unstored("deep", &format!("Down ( x * {DEEP} )"), true));
        let ever = [m.add(&of("Ever")), m.add(&of("Wide"))];
        let (a, x) = (m.a, m.x);
        let mut db = m.db(3);
        db.set_values(a, 2, &[(x, "60000".into())]);
        let mut got = column(&db, a, deep);
        got.extend(ever.map(|f| db.value(a, 0, f).to_text()));
        got
    });
    let deep = [DEEP, 2 * DEEP].map(|n| n.to_string());
    assert_eq!(got, [&deep[0], &deep[1], "?", "?", "?"]);
}
