//! Occurrences of another file's tables (SCH-04 §2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use engine::replace::{FindReplace, ReplaceWith, replace_all, replace_field_contents};
use engine::{Action, Database, Request};
use fmp12::graph::external_id;
use fmp12::schema::DataType;
use fmp12::schema_edit::{Editor, FieldSpec, RelationshipSpec};
use fmp12::security::{self, Security};

/// A file named `name`: one table, `fields`, and `rows` of their values.
fn file(name: &str, fields: &[(&str, DataType)], rows: &[&[&str]]) -> fmp12::File {
    let f = fmp12::File::from_bytes(fmp12::schema_edit::new_file(name).unwrap()).unwrap();
    let t = fmp12::schema::tables(&f).unwrap()[0].id;
    let mut ed = Editor::open(&f).unwrap();
    let ids: Vec<u32> = fields
        .iter()
        .map(|(n, d)| ed.add_field(t, &FieldSpec::new(n, *d)).unwrap())
        .collect();
    let f = f.replaced(ed.finish().unwrap()).unwrap();
    let mut db = Database::load(&f).unwrap();
    for row in rows {
        let r = db.new_record(t).unwrap();
        let v = ids.iter().zip(*row).map(|(i, s)| (*i, s.to_string()));
        db.set_values(t, r, &v.collect::<Vec<_>>());
    }
    f.replaced(db.save(&f).unwrap()).unwrap()
}

/// Orders (another file): customer, amount, secret.
fn orders() -> fmp12::File {
    let rows: &[&[&str]] = &[
        &["1", "30", "s1"],
        &["2", "5", "s2"],
        &["1", "10", "s3"],
        &["1", "20", "s4"],
    ];
    let n = DataType::Number;
    file(
        "orders",
        &[("Cust", n), ("Amount", n), ("Secret", DataType::Text)],
        rows,
    )
}

/// Customers, with an occurrence « Orders » of the other file's table,
/// related by customer with record creation and cascade delete on.
struct Two {
    f: fmp12::File,
    db: Database,
    here: u32,
    to: u32,
    own: u32,
    ext: u32,
    other: u32,
}

fn two(other: &fmp12::File, open: Result<Database, u32>) -> Two {
    let rows: &[&[&str]] = &[&["1", "Ann"], &["2", "Bob"]];
    let f = file(
        "customers",
        &[("Id", DataType::Number), ("Name", DataType::Text)],
        rows,
    );
    let mut b = f.bytes().to_vec();
    let who = fmstore::tables::Author {
        user: "u",
        account: "Admin",
    };
    let lines = [fmstore::occurrences::SourcePath::parse("file:orders")];
    let src = fmstore::occurrences::add_source(&mut b, "orders", &lines, who, Default::default())
        .unwrap();
    let mut f = f.replaced(b).unwrap();
    let native = fmp12::schema::tables(other).unwrap()[0].id;
    let mut db = Database::load(&f).unwrap();
    let own = db.tables[0].id;
    // The two tables have the same id in their files.
    assert_eq!(own, native);
    let here = db.occurrences[0].id;
    let ext = external_id(src, native);
    let to = db.add_occurrence(&mut f, ext, "Orders").unwrap();
    let locale = db.locale.clone();
    let opened = open.map(|d| Arc::new(d.into_external(src, &locale)));
    db.attach_external(&mut f, [(src, opened)].into()).unwrap();
    Two {
        f,
        db,
        here,
        to,
        own,
        ext,
        other: src,
    }
}

fn related(other: &fmp12::File) -> Two {
    let mut x = two(other, Ok(Database::load(other).unwrap()));
    let (id, cust) = (field(&x, x.own, "Id"), field(&x, x.ext, "Cust"));
    let mut spec = RelationshipSpec::equal(x.here, id, x.to, cust);
    spec.right_options.create = true;
    spec.right_options.delete = true;
    x.db.edit_schema(&mut x.f, |ed| ed.add_relationship(&spec))
        .unwrap();
    x
}

fn field(x: &Two, table: u32, name: &str) -> u32 {
    x.db.table(table).unwrap().field_by_name(name).unwrap().id
}

fn eval(x: &Two, src: &str) -> String {
    x.db.eval_source(src, x.own, x.here, Some(0)).to_text()
}

#[test]
fn records_show_in_calculations_finds_and_sorts() {
    let mut x = related(&orders());
    assert_eq!(x.db.table_of(x.to).unwrap().records.len(), 4);
    assert_eq!(x.db.related(x.here, 0, x.to), [0, 2, 3]);
    assert_eq!(eval(&x, "Orders::Amount"), "30");
    assert_eq!(eval(&x, "Count ( Orders::Amount )"), "3");
    assert_eq!(eval(&x, "Sum ( Orders::Amount )"), "60");
    assert_eq!(eval(&x, "List ( Orders::Amount )"), "30\r10\r20");
    assert_eq!(
        eval(
            &x,
            "ExecuteSQL ( \"SELECT SUM(Amount) FROM Orders\" ; \"\" ; \"\" )"
        ),
        "65"
    );
    let amount = field(&x, x.ext, "Amount");
    let req = |k: u32, v: &str| Request {
        criteria: [(k, v.to_string())].into(),
        omit: false,
    };
    assert_eq!(
        engine::find_from(&x.db, x.to, &[req(amount, ">9")]).unwrap(),
        [0, 2, 3]
    );
    let key = engine::related_key(x.to, amount);
    assert_eq!(
        engine::find_from(&x.db, x.here, &[req(key, "5")]).unwrap(),
        [1]
    );
    let mut all = vec![0, 1, 2, 3];
    engine::sort(
        &x.db,
        x.ext,
        &mut all,
        &[(amount, engine::Order::Ascending)],
    );
    assert_eq!(all, [1, 2, 3, 0]);

    // A calculation naming the other file's fields keeps its formula when
    // the file is read again, before and after the other file is opened.
    let spec = FieldSpec::calculated("Total", DataType::Number, "Sum ( Orders::Amount )");
    let own = x.own;
    let total = x.db.add_field(&mut x.f, own, &spec).unwrap();
    assert_eq!(x.db.value(own, 0, total).to_text(), "60");
    let saved = x.f.replaced(x.db.save(&x.f).unwrap()).unwrap();
    let mut again = fmp12::File::from_bytes(saved.bytes().to_vec()).unwrap();
    let mut db = Database::load(&again).unwrap();
    assert!(db.table_of(x.to).is_none());
    db.attach_external(&mut again, x.db.external.clone())
        .unwrap();
    assert_eq!(db.value(own, 0, total).to_text(), "60");
    assert_eq!(db.save(&again).unwrap(), saved.bytes());
}

/// A calculation read through the relationship to another file it is the
/// match field of (🔸 empty; FileMaker's value is not measured).
#[test]
fn a_calculation_that_needs_itself_through_another_file() {
    let mut x = related(&orders());
    let id = field(&x, x.own, "Id");
    let calc = FieldSpec {
        field_type: fmp12::schema_edit::FieldType::Calculated {
            formula: "Orders::Cust".into(),
            stored: false,
            context: Some(x.here),
            skip_empty: true,
        },
        ..FieldSpec::new("Id", DataType::Number)
    };
    let own = x.own;
    (x.db
        .edit_schema(&mut x.f, |ed| ed.set_field(own, id, &calc)))
    .unwrap();
    assert_eq!(x.db.value(own, 0, id).to_text(), "");
    assert_eq!(x.db.related(x.to, 0, x.here), [0usize; 0]);
}

/// Opened to be read only, every write is refused: the other database keeps its records, this
/// file gains none of them, and the saved bytes hold none.
#[test]
fn nothing_writes_the_other_file() {
    let mut x = related(&orders());
    let (ext, to) = (x.ext, x.to);
    let amount = field(&x, ext, "Amount");
    let other = x.db.external[&x.other].clone().unwrap();
    let before = format!("{:?}", other.tables);
    let own = format!("{:?}", x.db.tables);
    let bytes = x.db.save(&x.f).unwrap();
    let db = &mut x.db;

    assert!(!db.can_edit_field(ext, 0, amount));
    assert!(db.can_see(ext, 0, amount));
    db.set_values(ext, 0, &[(amount, "99".into())]);
    assert_eq!(db.last_denied(), Some(engine::FIELD_DENIED));
    assert_eq!(db.new_record(ext), None);
    assert_eq!(db.last_denied(), Some(engine::RECORD_DENIED));
    assert_eq!(db.duplicate_record(ext, 0), None);
    assert!(db.delete_record(ext, 0).is_empty());
    db.last_denied();
    assert!(db.creates_related(x.here, to).is_none());
    assert_eq!(db.new_related_record(x.here, 1, to, true), None);
    db.insert_file(ext, 0, amount, 1, "a.txt", vec![1]);
    db.relookup(ext, &[0, 1], amount);
    db.commit_record(ext, 0);
    db.assign_serials(ext, 0, engine::When::Commit);
    let with = ReplaceWith::Value("7".into());
    for auto in [true, false] {
        assert!(replace_field_contents(db, ext, &[0, 1], amount, &with, auto).is_err());
    }
    let fr = FindReplace {
        find: "3".into(),
        replace: "4".into(),
        ..Default::default()
    };
    assert_eq!(replace_all(db, ext, &[0, 1, 2, 3], &[amount], &fr), 0);
    let opts = engine::import::Options {
        mapping: engine::import::Mapping::ByOrder(vec!["Amount".into()]),
        ..Default::default()
    };
    assert!(engine::import::import(db, ext, &[], vec![vec!["8".into()]], &opts).is_err());
    db.last_denied();

    let now = db.external[&x.other].clone().unwrap();
    assert_eq!(format!("{:?}", now.tables), before);
    assert_eq!(format!("{:?}", db.tables), own);
    assert_eq!(db.save(&x.f).unwrap(), bytes);
    // A record whose cascade delete that file refuses stays (as FileMaker
    // 26 does for a related record of the same file: 200).
    assert!(db.delete_record(x.own, 0).is_empty());
    assert_eq!(db.last_denied(), Some(engine::RECORD_DENIED));
    assert_eq!(db.table(x.own).unwrap().records.len(), 2);
    assert_eq!(db.table(ext).unwrap().records.len(), 4);
}

/// The other file's accounts decide what is seen: a table, a record or a
/// field its account may not view gives no value, stored or calculated.
#[test]
fn the_other_files_privileges_hold() {
    let o = orders();
    let t = fmp12::schema::tables(&o).unwrap()[0].id;
    let secret = Database::load(&o).unwrap().tables[0]
        .field_by_name("Secret")
        .unwrap()
        .id;
    let s = Security::load(&o).unwrap();
    let admin = s.login("Admin", "").unwrap();
    let mut new = s.clone();
    let mut set = new.sets[1].clone();
    set.name = "Clerks".into();
    let mut ta = security::TableAccess {
        access: security::RecordAccess::ALL,
        ..Default::default()
    };
    ta.fields.insert(secret, security::NO_ACCESS);
    set.tables.insert(t, ta);
    let id = new.add_set(set.clone());
    new.add_account(security::Account::new("clerk", "test123", id));
    set.name = "Blind".into();
    set.tables.get_mut(&t).unwrap().access.view = security::Level::No;
    let id = new.add_set(set);
    new.add_account(security::Account::new("blind", "test123", id));
    let a = new.accounts.iter_mut().find(|a| a.name == "Admin").unwrap();
    a.set_password("test123");
    let o = o
        .replaced(security::save(&o, &admin, &new).unwrap())
        .unwrap();
    assert!(Database::load(&o).is_err());

    let x = two(&o, Ok(Database::load_as(&o, "clerk", "test123").unwrap()));
    let amount = field(&x, x.ext, "Amount");
    assert_eq!(x.db.value(x.ext, 0, amount).to_text(), "30");
    assert!(!x.db.can_see(x.ext, 0, secret));
    assert!(!x.db.can_edit_field(x.ext, 0, amount));
    assert_eq!(x.db.value(x.ext, 0, secret).to_text(), "");
    assert!(!format!("{:?}", x.db.external).contains("\"s1\""));

    let x = two(&o, Ok(Database::load_as(&o, "blind", "test123").unwrap()));
    assert!(!x.db.can(Action::View, x.ext, Some(0)));
    assert_eq!(x.db.value(x.ext, 0, amount).to_text(), "");

    // Login refused: no field, no record, and the error for scripts.
    let x = two(&o, Err(212));
    let t = x.db.table_of(x.to).unwrap();
    assert!(t.fields.is_empty() && t.records.is_empty());
    assert!(x.db.file_missing(x.to) && !x.db.file_missing(x.here));
    assert_eq!(x.db.external_error(x.to), Some(212));
    assert_eq!(x.db.external_error(x.here), None);
}

/// Dates, times and numbers come in the current file's formats.
#[test]
fn formats_of_the_other_file_are_converted() {
    let rows: &[&[&str]] = &[&["12/31/2026", "1.5"]];
    let o = file("o", &[("D", DataType::Date), ("N", DataType::Number)], rows);
    let mut db = Database::load(&o).unwrap();
    let us = fmp12::schema::Locale::default();
    db.locale = us.clone();
    let (t, d, n) = (
        db.tables[0].id,
        db.tables[0].fields[0].id,
        db.tables[0].fields[1].id,
    );
    let r = &mut db.tables[0].records[0].values;
    r.insert(d, "12/31/2026".into());
    r.insert(n, "1.5".into());
    let fr = fmp12::schema::Locale {
        date_order: fmp12::schema::DateOrder::Dmy,
        decimal: ',',
        language: 24,
        ..us
    };
    let want = db.value(t, 0, d);
    let e = db.into_external(3, &fr);
    let t = external_id(3, t);
    assert_eq!(e.value(t, 0, d), want);
    assert_eq!(e.value(t, 0, n).to_text(), "1.5");
    assert_eq!(e.tables[0].records[0].values[&d], "31/12/2026");
    assert_eq!(e.tables[0].records[0].values[&n], "1,5");
}

/// [`related`], the other file open to changes.
fn writable(other: &fmp12::File, db: Database) -> Two {
    let mut x = related(other);
    let locale = x.db.locale.clone();
    let view = Arc::new(db.into_writable_external(x.other, &locale));
    x.db.attach_external(&mut x.f, [(x.other, Ok(view))].into())
        .unwrap();
    x
}

/// Saves the pending changes as the other file's next state.
fn save(x: &mut Two, o: &fmp12::File) -> fmp12::File {
    let mut out = None;
    x.db.save_foreign(|s, db| {
        assert_eq!(s, x.other);
        out = Some(o.replaced(db.save(o)?)?);
        Ok::<_, fmp12::Error>(())
    })
    .unwrap();
    out.expect("nothing was pending")
}

fn column(db: &Database, field: &str) -> Vec<String> {
    let t = &db.tables[0];
    let f = t.field_by_name(field).unwrap().id;
    let v = |r: &engine::Record| r.values.get(&f).cloned().unwrap_or_default();
    t.records.iter().map(v).collect()
}

/// Several records of the other file go in one call, each once, whatever
/// moves meanwhile; the relationship's index and the data's stamp follow
/// that file's changes.
#[test]
fn many_deletions_and_the_index_follow_the_other_file() {
    let o = orders();
    let mut x = writable(&o, Database::load(&o).unwrap());
    let (ext, cust) = (x.ext, field(&x, x.ext, "Cust"));
    let rows = |x: &Two| {
        x.db.related(x.here, 0, x.to);
        x.db.related(x.here, 0, x.to)
    };
    assert_eq!(rows(&x), [0, 2, 3]);
    let before = x.db.data_stamp();
    x.db.set_values(ext, 1, &[(cust, "1".into())]);
    assert_ne!(x.db.data_stamp(), before);
    assert_eq!(rows(&x), [0, 1, 2, 3]);
    x.db.revert_foreign();
    assert_eq!(rows(&x), [0, 2, 3]);
    let ids = |x: &Two| -> Vec<u32> {
        let t = x.db.table(ext).unwrap();
        t.records.iter().map(|r| r.id).collect()
    };
    let was = ids(&x);
    let gone = x.db.delete_records(ext, &[2, 0, 2, 9]);
    assert_eq!(gone, [(ext, was[2]), (ext, was[0])]);
    assert_eq!(ids(&x), [was[1], was[3]]);
    assert_eq!(rows(&x), [1]);
    x.db.revert_foreign();
    assert_eq!(ids(&x), was);
    // Nor any where that file is only read.
    let mut x = related(&o);
    assert!(x.db.delete_records(ext, &[0, 1]).is_empty());
    assert_eq!(x.db.last_denied(), Some(engine::RECORD_DENIED));
    assert_eq!(ids(&x), was);
}

/// Changes go to the other file alone, once committed; a revert drops
/// them; this file's bytes never change.
#[test]
fn changes_go_to_the_other_file() {
    let o = orders();
    let mut x = writable(&o, Database::load(&o).unwrap());
    let own = x.db.save(&x.f).unwrap();
    let (ext, amount, cust) = (x.ext, field(&x, x.ext, "Amount"), field(&x, x.ext, "Cust"));

    x.db.set_values(ext, 0, &[(amount, "99".into())]);
    assert_eq!(eval(&x, "Sum ( Orders::Amount )"), "129");
    // Typed in place, not yet handed over.
    *x.db.table_mut(ext, 1).unwrap().raw_mut(1, amount).unwrap() = "6".into();
    assert!(x.db.foreign_pending());
    x.db.revert_foreign();
    assert!(!x.db.foreign_pending());
    assert_eq!(eval(&x, "Sum ( Orders::Amount )"), "60");

    *x.db.table_mut(ext, 1).unwrap().raw_mut(1, amount).unwrap() = "6".into();
    let r = x.db.new_related_record(x.here, 1, x.to, true).unwrap();
    x.db.set_values(ext, r, &[(amount, "7".into())]);
    assert_eq!(x.db.delete_record(ext, 0).len(), 1);
    let o2 = save(&mut x, &o);
    assert!(!x.db.foreign_pending());
    let db = Database::load(&fmp12::File::from_bytes(o2.bytes().to_vec()).unwrap()).unwrap();
    assert_eq!(column(&db, "Amount"), ["6", "10", "20", "7"]);
    assert_eq!(column(&db, "Cust"), ["2", "1", "1", "2"]);
    assert_eq!(column(&db, "Secret"), ["s2", "s3", "s4", ""]);
    // The edited record counts a modification, the others none.
    let was = Database::load(&o).unwrap();
    assert_eq!(
        db.tables[0].records[0].modifications,
        was.tables[0].records[1].modifications + 1
    );
    assert_eq!(
        db.tables[0].records[1].modifications,
        was.tables[0].records[2].modifications
    );
    assert_eq!(x.db.save(&x.f).unwrap(), own);
    assert_eq!(eval(&x, "Sum ( Orders::Amount )"), "30");

    // A save that fails keeps the change pending, then revert drops it.
    x.db.set_values(ext, 0, &[(cust, "8".into())]);
    assert_eq!(x.db.save_foreign(|_, _| Err(300)), Err(300));
    assert!(x.db.foreign_pending());
    x.db.revert_foreign();
    assert_eq!(x.db.value(ext, 0, cust).to_text(), "2");
}

/// The other file's account decides, table by table, record by record and
/// field by field, for what is typed too.
#[test]
fn the_other_files_privileges_refuse_changes() {
    let o = orders();
    let t = fmp12::schema::tables(&o).unwrap()[0].id;
    let id = |n: &str| {
        let db = Database::load(&o).unwrap();
        db.tables[0].field_by_name(n).unwrap().id
    };
    let (secret, amount) = (id("Secret"), id("Amount"));
    let s = Security::load(&o).unwrap();
    let admin = s.login("Admin", "").unwrap();
    let mut new = s.clone();
    let mut set = new.sets[1].clone();
    let mut access = security::RecordAccess::ALL;
    access.create = security::Level::No;
    access.delete = security::Level::No;
    let mut ta = security::TableAccess {
        access,
        ..Default::default()
    };
    ta.fields.insert(secret, security::VIEW_ONLY);
    set.name = "Clerks".into();
    set.tables.insert(t, ta);
    let sid = new.add_set(set);
    new.add_account(security::Account::new("clerk", "test123", sid));
    let a = new.accounts.iter_mut().find(|a| a.name == "Admin").unwrap();
    a.set_password("test123");
    let o = o
        .replaced(security::save(&o, &admin, &new).unwrap())
        .unwrap();
    let mut x = two(&o, Err(212));
    let clerk = Database::load_as(&o, "clerk", "test123").unwrap();
    let locale = x.db.locale.clone();
    let view = Arc::new(clerk.into_writable_external(x.other, &locale));
    x.db.attach_external(&mut x.f, [(x.other, Ok(view))].into())
        .unwrap();
    let db = &mut x.db;
    assert!(db.can_edit_field(x.ext, 0, amount));
    assert!(!db.can_edit_field(x.ext, 0, secret));
    db.set_values(x.ext, 0, &[(secret, "no".into())]);
    assert_eq!(db.last_denied(), Some(engine::FIELD_DENIED));
    // Set Field with styled text: refused, its styles are too, whether the
    // text is the value's own or not.
    for text in ["s1", "no"] {
        db.set_values(x.ext, 0, &[(secret, text.into())]);
        let formula = format!("TextStyleAdd ( \"{text}\" ; Bold )");
        let v = calc::evaluate(&formula, &mut calc::MemoryContext::default()).unwrap();
        db.store_styles(x.ext, 0, secret, &v);
        assert!(!db.foreign_pending(), "{text}");
        assert_eq!(db.last_denied(), Some(engine::FIELD_DENIED));
        db.store_styles(x.ext, 0, secret, &v);
        assert!(!db.foreign_pending(), "{text}");
    }
    assert_eq!(db.new_record(x.ext), None);
    assert_eq!(db.last_denied(), Some(engine::RECORD_DENIED));
    assert!(db.delete_record(x.ext, 0).is_empty());
    assert_eq!(db.last_denied(), Some(engine::RECORD_DENIED));
    assert!(!db.foreign_pending());
    *db.table_mut(x.ext, 0).unwrap().raw_mut(0, secret).unwrap() = "typed".into();
    assert!(db.validate_foreign(true).is_empty());
    assert_eq!(db.last_denied(), Some(engine::FIELD_DENIED));
    let mut n = 0;
    db.save_foreign(|_, _| {
        n += 1;
        Ok::<_, u32>(())
    })
    .unwrap();
    assert_eq!(n, 0, "a refused edit was saved");
    db.revert_foreign();
    db.set_values(x.ext, 0, &[(amount, "1".into())]);
    assert_eq!(db.last_denied(), None);
    assert!(db.foreign_pending());
}

/// A record the other file's account may delete but not view is refused
/// here, and stays: a deletion refused leaves nothing pending.
#[test]
fn a_hidden_record_of_the_other_file_is_not_deleted() {
    let o = orders();
    let t = fmp12::schema::tables(&o).unwrap()[0].id;
    let s = Security::load(&o).unwrap();
    let admin = s.login("Admin", "").unwrap();
    let mut new = s.clone();
    let mut set = new.sets[1].clone();
    let mut access = security::RecordAccess::ALL;
    access.view = security::Level::No;
    let ta = security::TableAccess {
        access,
        ..Default::default()
    };
    set.name = "Blind".into();
    set.tables.insert(t, ta);
    let sid = new.add_set(set);
    new.add_account(security::Account::new("blind", "test123", sid));
    let a = new.accounts.iter_mut().find(|a| a.name == "Admin").unwrap();
    a.set_password("test123");
    let o = o
        .replaced(security::save(&o, &admin, &new).unwrap())
        .unwrap();
    let blind = Database::load_as(&o, "blind", "test123").unwrap();
    // That file alone would let it go.
    assert!(blind.can(Action::Delete, t, Some(0)));
    let mut x = two(&o, Err(212));
    let locale = x.db.locale.clone();
    let view = Arc::new(blind.into_writable_external(x.other, &locale));
    x.db.attach_external(&mut x.f, [(x.other, Ok(view))].into())
        .unwrap();
    let db = &mut x.db;
    assert!(db.delete_record(x.ext, 0).is_empty());
    assert_eq!(db.last_denied(), Some(engine::RECORD_DENIED));
    assert!(!db.foreign_pending());
    assert!(db.delete_records(x.ext, &[0, 1]).is_empty());
    assert!(!db.foreign_pending());
    assert_eq!(db.table(x.ext).unwrap().records.len(), 4);
}

/// The other file's auto-enter, calculations and validation apply, its
/// values in its own formats.
#[test]
fn the_other_files_field_options_apply() {
    let n = DataType::Number;
    let o = file("o", &[("N", n), ("Qty", n)], &[&["1", "2"]]);
    let mut o = o;
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    db.add_field(&mut o, t, &FieldSpec::calculated("Twice", n, "Qty * 2"))
        .unwrap();
    let mut serial = FieldSpec::new("Serial", n);
    serial.auto_enter.serial = Some("10".into());
    serial.validation.not_empty = true;
    let serial = db.add_field(&mut o, t, &serial).unwrap();
    db.locale.decimal = ',';
    let twice = db.tables[0].field_by_name("Twice").unwrap().id;
    let qty = db.tables[0].field_by_name("Qty").unwrap().id;

    let mut x = two(&o, Err(212));
    x.db.locale.decimal = '.';
    let locale = x.db.locale.clone();
    let view = Arc::new(db.into_writable_external(x.other, &locale));
    x.db.attach_external(&mut x.f, [(x.other, Ok(view))].into())
        .unwrap();
    let ext = external_id(x.other, t);
    let r = x.db.new_record(ext).unwrap();
    assert_eq!(x.db.value(ext, r, serial).to_text(), "10");
    x.db.set_values(ext, r, &[(qty, "1.5".into())]);
    assert_eq!(x.db.value(ext, r, twice).to_text(), "3");
    assert_eq!(x.db.table(ext).unwrap().records[r].values[&qty], "1.5");
    x.db.set_values(ext, r, &[(serial, String::new())]);
    let errs = x.db.validate_foreign(true);
    assert_eq!(errs.len(), 1);
    assert_eq!((errs[0].0, errs[0].1, errs[0].2.field), (ext, r, serial));
    let mut own = String::new();
    x.db.save_foreign(|_, db| {
        own = db.tables[0].records[r].values[&qty].clone();
        Ok::<_, u32>(())
    })
    .unwrap();
    assert_eq!(own, "1,5");
}

/// SCH-03 v1.5 §2.9 in the other file: the copy's auto-enter calculations
/// and the field emptied with the one it reads, set or typed.
#[test]
fn the_other_files_auto_enter_calculations_follow() {
    let mut o = file("o", &[("Nom", DataType::Text)], &[&["A"]]);
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let nom = db.tables[0].field_by_name("Nom").unwrap().id;
    let mut add = |name: &str, calc: &str, replace| {
        let mut f = FieldSpec::new(name, DataType::Text);
        f.auto_enter.calculation = Some(calc.into());
        f.auto_enter.replace_existing = replace;
        db.add_field(&mut o, t, &f).unwrap()
    };
    let f = [
        add("nR", "Nom & \"|x\"", true),
        add("nK", "Nom & \"|x\"", false),
        add("gR", "Get ( RecordID )", true),
        add("gK", "Get ( RecordID )", false),
    ];
    let set = f.map(|f| (f, "old".to_string()));
    db.set_values(t, 0, &set);
    let mut x = writable_named(&o, db);
    let ext = external_id(x.other, t);
    let of = |x: &Two, r| f.map(|f| x.db.value(ext, r, f).to_text());
    let c = x.db.duplicate_record(ext, 0).unwrap();
    let id = x.db.table(ext).unwrap().records[c].id.to_string();
    assert_eq!(of(&x, c), ["A|x", "old", &id, "old"]);
    assert_eq!(of(&x, 0), ["old"; 4]);
    x.db.set_values(ext, 0, &[(nom, String::new())]);
    assert_eq!(of(&x, 0), ["", "old", "old", "old"]);
    // Typed: absorbed when it is saved.
    let s = x.db.table_mut(ext, c).unwrap().raw_mut(c, nom).unwrap();
    s.clear();
    let mut own = Vec::new();
    x.db.save_foreign(|_, db| {
        own = f.map(|f| db.value(t, c, f).to_text()).to_vec();
        Ok::<_, u32>(())
    })
    .unwrap();
    assert_eq!(own, ["", "old", &id, "old"]);
}

/// SCH-03 v1.7 §2.11: « Value from last visited record » in the file itself
/// and in another file, on a new record and an import (O71, O72).
#[test]
fn the_last_visited_record_gives_its_value() {
    use engine::import::{Mapping, Options, import};
    let rows: &[&[&str]] = &[&["F1"], &["F2"], &["F3"]];
    let mut o = file("o", &[("Nr", DataType::Text)], rows);
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let nr = db.tables[0].field_by_name("Nr").unwrap().id;
    let mut add = |name: &str, calc: Option<&str>| {
        let mut f = FieldSpec::new(name, DataType::Text);
        f.auto_enter.last_visited = true;
        f.auto_enter.calculation = calc.map(String::from);
        f.auto_enter.replace_existing = calc.is_some();
        db.add_field(&mut o, t, &f).unwrap()
    };
    let (flv, calc) = (add("flv", None), add("flvC", Some("Nr & \"|c\"")));
    for r in 0..3 {
        let v = format!("F{}", r + 1);
        db.set_values(t, r, &[(flv, v.clone()), (calc, v)]);
    }
    let run = |db: &mut Database, t: u32, commit: &mut dyn FnMut(&mut Database, usize)| {
        let of = |db: &Database, r| [nr, flv, calc].map(|f| db.value(t, r, f).to_text());
        // A new session: none.
        let r = db.new_record(t).unwrap();
        assert_eq!(of(db, r), ["", "", ""]);
        db.drop_new(t, r);
        // The one opened last, whatever the order of the records.
        db.set_values(t, 2, &[(nr, "x".into()), (calc, "F3".into())]);
        commit(db, 2);
        db.set_values(t, 1, &[(nr, "y".into()), (calc, "F2".into())]);
        commit(db, 1);
        let mut add = |names: &[&str], cells: &[&str]| {
            let opts = Options {
                mapping: Mapping::ByOrder(names.iter().map(|s| s.to_string()).collect()),
                auto_enter: true,
                ..Default::default()
            };
            let n = db.table(t).unwrap().records.len();
            let rows = cells.iter().map(|c| vec!["n".into(), c.to_string()]);
            import(db, t, &[], rows.collect(), &opts).unwrap();
            commit(db, usize::MAX);
            (n..n + cells.len()).map(|r| of(db, r)).collect::<Vec<_>>()
        };
        assert_eq!(add(&["Nr", ""], &["", ""]), [["n", "F2", "F2"]; 2]);
        let mapped = add(&["Nr", "flv"], &["M1", ""]);
        assert_eq!(mapped, [["n", "M1", "F2"], ["n", "", "F2"]]);
        // The imported records were not opened.
        let r = db.new_record(t).unwrap();
        assert_eq!(of(db, r), ["", "F2", "F2"]);
        db.drop_new(t, r);
    };
    let mut own = db.clone();
    run(&mut own, t, &mut |db, r| db.commit_record(t, r));
    // The schema changed, the file read again: the same session.
    let spec = FieldSpec::new("More", DataType::Text);
    let mut f = fmp12::File::from_bytes(o.bytes().to_vec()).unwrap();
    own.add_field(&mut f, t, &spec).unwrap();
    assert_eq!(own.visited.len(), 1);

    let mut x = writable_named(&o, db);
    let ext = external_id(x.other, t);
    run(&mut x.db, ext, &mut |db, r| {
        // Both edits are saved together.
        if r != 2 {
            db.save_foreign(|_, _| Ok::<_, u32>(())).unwrap();
        }
    });
    let again = x.db.reload_foreign(x.other, &o).unwrap();
    assert_eq!(again.visited, own.visited);
    // In a transaction, one edited then another opened unchanged.
    x.db.set_values(ext, 0, &[(nr, "z".into())]);
    x.db.settle_foreign();
    x.db.visit(ext, 2);
    x.db.save_foreign(|_, _| Ok::<_, u32>(())).unwrap();
    let r = x.db.new_record(ext).unwrap();
    assert_eq!(x.db.value(ext, r, flv).to_text(), "F3");
}

/// [`writable`] without the relationship of [`related`].
fn writable_named(other: &fmp12::File, db: Database) -> Two {
    let mut x = two(other, Err(212));
    let locale = x.db.locale.clone();
    let view = Arc::new(db.into_writable_external(x.other, &locale));
    x.db.attach_external(&mut x.f, [(x.other, Ok(view))].into())
        .unwrap();
    x
}

/// SCH-05 X31: a cascade delete takes the other file's records, pending
/// there. One record's changes are dropped alone.
#[test]
fn a_cascade_delete_reaches_the_other_file() {
    let o = orders();
    let mut x = writable(&o, Database::load(&o).unwrap());
    let (own, ext, amount) = (x.own, x.ext, field(&x, x.ext, "Amount"));
    let ids = |x: &Two| -> Vec<u32> {
        let t = x.db.table(ext).unwrap();
        t.records.iter().map(|r| r.id).collect()
    };
    let was = ids(&x);
    x.db.set_values(ext, 1, &[(amount, "6".into())]);
    x.db.set_values(ext, 2, &[(amount, "11".into())]);
    assert_eq!(x.db.open_foreign(), [(ext, was[1]), (ext, was[2])]);
    x.db.revert_foreign_record(ext, was[2]);
    assert_eq!(x.db.open_foreign(), [(ext, was[1])]);
    assert_eq!(x.db.value(ext, 2, amount).to_text(), "10");
    assert_eq!(x.db.value(ext, 1, amount).to_text(), "6");
    x.db.revert_foreign_record(ext, was[1]);
    assert!(!x.db.foreign_pending());

    assert_eq!(x.db.delete_records(own, &[0]).len(), 4);
    assert_eq!(ids(&x), [was[1]]);
    assert_eq!(x.db.open_foreign().len(), 3, "deleted, not saved");
    x.db.revert_foreign();
    assert_eq!(ids(&x), was);
}

/// The other file `o` as `account` opens it, its records open to changes.
fn as_account(o: &fmp12::File, account: &str) -> Two {
    let mut x = two(o, Err(212));
    let db = Database::load_as(o, account, "test123").unwrap();
    let view = Arc::new(db.into_writable_external(x.other, &x.db.locale));
    x.db.attach_external(&mut x.f, [(x.other, Ok(view))].into())
        .unwrap();
    x
}

/// Replace Field Contents, its three ways, in the other file's table: the
/// serial numbers go on in that file's field, each record counts one
/// modification, and a calculation sees the records replaced before.
#[test]
fn replace_field_contents_in_the_other_file() {
    let mut o = orders();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let mut serial = FieldSpec::new("Serial", DataType::Number);
    serial.auto_enter.serial = Some("1".into());
    let serial = db.add_field(&mut o, t, &serial).unwrap();
    let o = o.replaced(db.save(&o).unwrap()).unwrap();
    let mut x = writable(&o, Database::load(&o).unwrap());
    let own = x.db.save(&x.f).unwrap();
    let (ext, amount) = (x.ext, field(&x, x.ext, "Amount"));
    let secret = field(&x, ext, "Secret");
    let found = [0, 2, 3];
    let all = |x: &mut Two, f, with, n| {
        let r = replace_field_contents(&mut x.db, ext, &found, f, &with, true);
        assert_eq!((r, x.db.last_denied()), (Ok(n), None));
    };
    let count = |x: &Two| x.db.table(ext).unwrap().records[0].modifications;
    let was = count(&x);
    all(&mut x, secret, ReplaceWith::Value("z".into()), 3);
    let with = ReplaceWith::Serial {
        initial: "10".into(),
        increment: 5,
        update_entry: true,
    };
    all(&mut x, serial, with, 3);
    let source = "Amount + 1".to_string();
    let with = ReplaceWith::Calc { source, to: x.to };
    all(&mut x, amount, with, 3);
    let o2 = save(&mut x, &o);
    let db = Database::load(&fmp12::File::from_bytes(o2.bytes().to_vec()).unwrap()).unwrap();
    assert_eq!(column(&db, "Secret"), ["z", "s2", "z", "z"]);
    assert_eq!(column(&db, "Serial"), ["10", "", "15", "20"]);
    assert_eq!(column(&db, "Amount"), ["31", "5", "11", "21"]);
    let f = db.tables[0].field(serial).unwrap();
    assert_eq!(f.def.serial_next, "25");
    assert_eq!(count(&x), was + 1);
    assert_eq!(x.db.save(&x.f).unwrap(), own, "this file changed");

    // Each record's calculation reads those replaced before it.
    let sql = "SELECT SUM(Amount) FROM Orders";
    let source = format!("ExecuteSQL ( \"{sql}\" ; \"\" ; \"\" )");
    let with = ReplaceWith::Calc { source, to: x.to };
    replace_field_contents(&mut x.db, ext, &[0, 1], amount, &with, true).unwrap();
    // 31 + 5 + 11 + 21, then 68 + 5 + 11 + 21.
    assert_eq!(x.db.value(ext, 0, amount).to_text(), "68");
    assert_eq!(x.db.value(ext, 1, amount).to_text(), "105");
    // In the field's type: a date is its day number.
    let source = "Date ( 12 ; 28 ; 2026 )".to_string();
    let with = ReplaceWith::Calc { source, to: x.to };
    replace_field_contents(&mut x.db, ext, &[0], amount, &with, true).unwrap();
    let day = calc::value::day_number(2026, 12, 28).to_string();
    assert_eq!(x.db.value(ext, 0, amount).to_text(), day);
}

/// Relookup in the other file's table, through that file's relationship.
#[test]
fn relookup_in_the_other_file() {
    use fmp12::schema::{Lookup, NoMatch};
    let mut o = orders();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let cust = db.tables[0].field_by_name("Cust").unwrap().id;
    let names = db.add_table(&mut o, "Names").unwrap();
    let mut add = |db: &mut Database, t, spec: &FieldSpec| db.add_field(&mut o, t, spec).unwrap();
    let id = add(&mut db, names, &FieldSpec::new("Id", DataType::Number));
    let name = add(&mut db, names, &FieldSpec::new("Name", DataType::Text));
    let to = |db: &Database, t| {
        db.occurrences
            .iter()
            .find(|o| o.base_table == t)
            .unwrap()
            .id
    };
    let (here, from) = (to(&db, t), to(&db, names));
    db.add_relationship(&mut o, &RelationshipSpec::equal(here, cust, from, id))
        .unwrap();
    let mut spec = FieldSpec::new("Who", DataType::Text);
    spec.auto_enter.lookup = Some(Lookup {
        context: here,
        from,
        field: name,
        no_match: NoMatch::DontCopy,
        copy_empty: false,
    });
    db.add_field(&mut o, t, &spec).unwrap();
    let r = db.new_record(names).unwrap();
    db.set_values(names, r, &[(id, "1".into()), (name, "Ann".into())]);
    let o = o.replaced(db.save(&o).unwrap()).unwrap();
    let mut x = writable(&o, Database::load(&o).unwrap());
    let (ext, secret) = (x.ext, field(&x, x.ext, "Secret"));
    // A field no lookup depends on: nothing changes, nothing is pending.
    x.db.relookup(ext, &[0, 1, 2, 3], secret);
    assert!(!x.db.foreign_pending());
    x.db.relookup(ext, &[0, 1, 2], cust);
    assert_eq!(x.db.last_denied(), None);
    let o2 = save(&mut x, &o);
    let db = Database::load(&fmp12::File::from_bytes(o2.bytes().to_vec()).unwrap()).unwrap();
    assert_eq!(column(&db, "Who"), ["Ann", "", "Ann", ""]);
}

/// Records imported into the other file's table: values read in this
/// file's formats and kept in its own; a row that fails a field validated
/// « always » is left out; an update changes the records it matches.
#[test]
fn import_into_the_other_file() {
    use engine::import::{Mapping, Mode, Options, import};
    let mut o = orders();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let mut code = FieldSpec::new("Code", DataType::Text);
    code.auto_enter.constant = Some("auto".into());
    code.validation.always = true;
    code.validation.max_chars = Some(5);
    db.add_field(&mut o, t, &code).unwrap();
    db.locale.decimal = ',';
    let mut x = two(&o, Err(212));
    x.db.locale.decimal = '.';
    let view = Arc::new(db.into_writable_external(x.other, &x.db.locale));
    x.db.attach_external(&mut x.f, [(x.other, Ok(view))].into())
        .unwrap();
    let ext = x.ext;
    let rows = |v: &[&[&str]]| -> Vec<Vec<String>> {
        v.iter()
            .map(|r| r.iter().map(|s| s.to_string()).collect())
            .collect()
    };
    let by = |n: &[&str]| Mapping::ByOrder(n.iter().map(|s| s.to_string()).collect());
    let opts = Options {
        mapping: by(&["Cust", "Amount", "Code"]),
        ..Default::default()
    };
    let new = rows(&[&["3", "1.5", "ok"], &["4", "2.5", "too long"]]);
    let rep = import(&mut x.db, ext, &[], new, &opts).unwrap();
    assert_eq!((rep.added.len(), rep.updated.len()), (1, 0));
    let opts = Options {
        mapping: by(&["Secret", "Amount"]),
        mode: Mode::Update {
            match_fields: vec!["Secret".into()],
            add_remaining: false,
        },
        auto_enter: false,
        ..Default::default()
    };
    let new = rows(&[&["s2", "7.25"], &["s9", "1"]]);
    let rep = import(&mut x.db, ext, &[0, 1, 2, 3], new, &opts).unwrap();
    assert_eq!((rep.added.len(), rep.updated.len()), (0, 1));
    assert_eq!(x.db.last_denied(), None);
    let mut amounts = Vec::new();
    x.db.save_foreign(|_, db| {
        amounts = column(db, "Amount");
        Ok::<_, u32>(())
    })
    .unwrap();
    assert_eq!(amounts, ["30", "7,25", "10", "20", "1,5"]);
    // Nothing matches: nothing to write.
    let new = rows(&[&["s9", "1"]]);
    import(&mut x.db, ext, &[0], new, &opts).unwrap();
    assert!(!x.db.foreign_pending());
}

/// Bulk changes leave the records the other file's account may not change:
/// those are said, the others done; with none left, nothing is pending.
#[test]
fn bulk_changes_keep_to_the_other_files_privileges() {
    let o = orders();
    let t = fmp12::schema::tables(&o).unwrap()[0].id;
    let db = Database::load(&o).unwrap();
    let id = |n: &str| db.tables[0].field_by_name(n).unwrap().id;
    let (amount, secret) = (id("Amount"), id("Secret"));
    let s = Security::load(&o).unwrap();
    let admin = s.login("Admin", "").unwrap();
    let mut new = s.clone();
    // clerk: Secret view only; reader: no change, no deletion.
    let mut ta = security::TableAccess {
        access: security::RecordAccess::ALL,
        ..Default::default()
    };
    ta.fields.insert(secret, security::VIEW_ONLY);
    for (name, change) in [
        ("clerk", security::Level::Yes),
        ("reader", security::Level::No),
    ] {
        let mut set = new.sets[1].clone();
        let mut ta = ta.clone();
        ta.access.edit = change;
        ta.access.delete = change;
        ta.access.create = change;
        set.name = name.into();
        set.tables.insert(t, ta);
        let sid = new.add_set(set);
        new.add_account(security::Account::new(name, "test123", sid));
    }
    let a = new.accounts.iter_mut().find(|a| a.name == "Admin").unwrap();
    a.set_password("test123");
    let o = o
        .replaced(security::save(&o, &admin, &new).unwrap())
        .unwrap();

    let with = ReplaceWith::Value("9".into());
    let opts = engine::import::Options {
        mapping: engine::import::Mapping::ByOrder(vec!["Amount".into()]),
        ..Default::default()
    };
    let mut x = as_account(&o, "clerk");
    let (db, ext) = (&mut x.db, x.ext);
    let _ = replace_field_contents(db, ext, &[0, 1], secret, &with, true);
    assert_ne!(db.last_denied(), None);
    assert!(!db.foreign_pending());
    assert_eq!(
        replace_field_contents(db, ext, &[0, 1], amount, &with, true),
        Ok(2)
    );
    assert_eq!(db.last_denied(), None);

    let mut x = as_account(&o, "reader");
    let (db, ext) = (&mut x.db, x.ext);
    let _ = replace_field_contents(db, ext, &[0, 1], amount, &with, true);
    assert_ne!(db.last_denied(), None);
    assert!(db.delete_records(ext, &[0, 1]).is_empty());
    assert_eq!(db.last_denied(), Some(engine::RECORD_DENIED));
    db.relookup(ext, &[0, 1], amount);
    let r = engine::import::import(db, ext, &[], vec![vec!["8".into()]], &opts);
    assert!(r.is_err() || r.unwrap().added.is_empty());
    assert_eq!(db.last_denied(), Some(engine::RECORD_DENIED));
    assert!(!db.foreign_pending());
    assert_eq!(db.table(ext).unwrap().records.len(), 4);
}

/// A file inserted into a container of the other file's table: shown here
/// at once, dropped by a revert, saved in that file.
#[test]
fn a_container_of_the_other_file_is_set() {
    let mut o = orders();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let spec = FieldSpec::new("Doc", DataType::Container);
    let doc = db.add_field(&mut o, t, &spec).unwrap();
    let o = o.replaced(db.save(&o).unwrap()).unwrap();
    let mut x = writable(&o, Database::load(&o).unwrap());
    let ext = x.ext;
    let data = |db: &Database, t: u32, r: usize| match db.value(t, r, doc) {
        calc::Value::Container(c) => (c.name, c.data),
        _ => Default::default(),
    };
    x.db.insert_file(ext, 1, doc, 1, "a.txt", b"one".to_vec());
    assert_eq!(x.db.last_denied(), None);
    assert_eq!(data(&x.db, ext, 1), ("a.txt".into(), b"one".to_vec()));
    x.db.revert_foreign();
    assert_eq!(data(&x.db, ext, 1), Default::default());
    x.db.insert_file(ext, 1, doc, 1, "a.txt", b"two".to_vec());
    let o2 = save(&mut x, &o);
    let db = Database::load(&fmp12::File::from_bytes(o2.bytes().to_vec()).unwrap()).unwrap();
    assert_eq!(data(&db, t, 1), ("a.txt".into(), b"two".to_vec()));
    assert_eq!(data(&x.db, ext, 1), ("a.txt".into(), b"two".to_vec()));
    // Text is no file: a bulk replacement would empty the container.
    let with = ReplaceWith::Value("z".into());
    assert!(replace_field_contents(&mut x.db, ext, &[1], doc, &with, true).is_err());
    assert_eq!(x.db.last_denied(), Some(engine::FIELD_DENIED));
    assert!(!x.db.foreign_pending());
}

/// [`orders`] with a serial number, a
/// unique Code and a calculation.
fn orders_with_all() -> fmp12::File {
    let mut o = orders();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let mut serial = FieldSpec::new("Serial", DataType::Number);
    serial.auto_enter.serial = Some("100".into());
    let mut code = FieldSpec::new("Code", DataType::Text);
    code.validation.unique = true;
    code.validation.always = true;
    let twice = FieldSpec::calculated("Twice", DataType::Number, "Amount * 2");
    for spec in [serial, code, twice] {
        db.add_field(&mut o, t, &spec).unwrap();
    }
    o.replaced(db.save(&o).unwrap()).unwrap()
}

/// The other file ends with the same bytes whether the bulk changes are
/// made from here or in that file itself: records, indexes, serial
/// numbers and all that BaseCraft does not know of.
#[test]
fn bulk_changes_write_what_the_file_itself_would() {
    use engine::import::{Mapping, Mode, Options, import};
    let o = orders_with_all();
    type Change = fn(&mut Database, u32, u32);
    let by = |n: &[&str]| Mapping::ByOrder(n.iter().map(|s| s.to_string()).collect());
    fn rows(v: &[&[&str]]) -> Vec<Vec<String>> {
        let row = |r: &&[&str]| r.iter().map(|s| s.to_string()).collect();
        v.iter().map(row).collect()
    }
    let id = |n: &str| {
        let db = Database::load(&o).unwrap();
        db.tables[0].field_by_name(n).unwrap().id
    };
    let (amount, serial) = (id("Amount"), id("Serial"));
    let changes: [Change; 2] = [
        |db, t, f| {
            let with = ReplaceWith::Serial {
                initial: "7".into(),
                increment: 3,
                update_entry: true,
            };
            replace_field_contents(db, t, &[3, 0, 2], f, &with, true).unwrap();
        },
        |db, t, _| {
            assert_eq!(db.delete_records(t, &[2, 0]).len(), 2);
        },
    ];
    for (i, change) in changes.iter().enumerate() {
        let f = [serial, amount][i];
        let mut own = Database::load(&o).unwrap();
        let t = own.tables[0].id;
        change(&mut own, t, f);
        let want = own.save(&o).unwrap();
        let mut x = writable(&o, Database::load(&o).unwrap());
        change(&mut x.db, x.ext, f);
        assert!(save(&mut x, &o).bytes() == want, "change {i}");
    }
    // Import « replace », in the found set's order, then « update »: a row
    // whose Code is taken is left out, its record stays in the found set, the
    // rest is added at the end.
    let run = |db: &mut Database, t: u32| {
        let opts = |mode, map: &[&str]| Options {
            mapping: by(map),
            mode,
            auto_enter: true,
            ..Default::default()
        };
        let mode = Mode::Replace {
            add_remaining: true,
        };
        let new = rows(&[&["11", "a"], &["12", "b"], &["13", "a"], &["14", "c"]]);
        let a = import(db, t, &[3, 1, 0], new, &opts(mode, &["Amount", "Code"])).unwrap();
        let mode = Mode::Update {
            match_fields: vec!["Code".into()],
            add_remaining: false,
        };
        let new = rows(&[&["21", "B"], &["22", "zz"]]);
        let b = import(db, t, &[0, 1, 2, 3], new, &opts(mode, &["Amount", "Code"])).unwrap();
        (a, b)
    };
    let mut own = Database::load(&o).unwrap();
    let t = own.tables[0].id;
    let want = run(&mut own, t);
    let mut x = writable(&o, Database::load(&o).unwrap());
    assert_eq!(run(&mut x.db, x.ext), want);
    assert_eq!((&*want.0.found, want.0.skipped), (&[3, 1, 0, 4][..], 1));
    let o2 = save(&mut x, &o);
    let own = Database::load(&o.replaced(own.save(&o).unwrap()).unwrap()).unwrap();
    let got = Database::load(&o2).unwrap();
    for c in ["Cust", "Amount", "Secret", "Serial", "Code", "Twice"] {
        assert_eq!(column(&got, c), column(&own, c), "{c}");
    }
    assert_eq!(column(&got, "Amount"), ["30", "21", "10", "11", "14"]);
    let next = |db: &Database| db.tables[0].field(serial).unwrap().def.serial_next.clone();
    assert_eq!(next(&got), next(&own));
}

/// Serials on commit of an import into another file: one per record, the
/// value imported kept; with the field's auto-enter options off, none.
#[test]
fn an_import_gives_serials_on_commit_once() {
    use engine::import::{Mapping, Options, import};
    let mut o = orders();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let mut no = FieldSpec::new("No", DataType::Number);
    no.auto_enter.serial = Some("100".into());
    no.auto_enter.serial_on_commit = true;
    let no = db.add_field(&mut o, t, &no).unwrap();
    let o = o.replaced(db.save(&o).unwrap()).unwrap();
    let had = db.tables[0].records.len();
    let run = |map: &[&str], off: bool| {
        let mut x = writable(&o, Database::load(&o).unwrap());
        let opts = Options {
            mapping: Mapping::ByOrder(map.iter().map(|s| s.to_string()).collect()),
            auto_enter: true,
            auto_off: off.then_some(no).into_iter().collect(),
            ..Default::default()
        };
        let rows = vec![vec!["7".to_string()], vec!["8".into()]];
        import(&mut x.db, x.ext, &[], rows, &opts).unwrap();
        let got = Database::load(&save(&mut x, &o)).unwrap();
        let next = got.tables[0].field(no).unwrap().def.serial_next.clone();
        (column(&got, "No")[had..].to_vec(), next)
    };
    let is = |a: &str, b: &str, next: &str| (vec![a.to_string(), b.to_string()], next.to_string());
    assert_eq!(run(&["Amount"], false), is("100", "101", "102"));
    assert_eq!(run(&["No"], false), is("100", "101", "102"));
    assert_eq!(run(&["Amount"], true), is("", "", "100"));
    assert_eq!(run(&["No"], true), is("7", "8", "100"));
}

/// A number on commit that is taken in the other file is refused and used
/// up there too: the next commit tries another.
#[test]
fn a_taken_serial_on_commit_is_used_up_in_the_other_file() {
    let mut o = orders();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let mut no = FieldSpec::new("No", DataType::Number);
    no.auto_enter.serial = Some("100".into());
    no.auto_enter.serial_on_commit = true;
    no.validation.unique = true;
    let no = db.add_field(&mut o, t, &no).unwrap();
    db.set_values(t, 0, &[(no, "100".into())]);
    let o = o.replaced(db.save(&o).unwrap()).unwrap();
    let mut x = writable(&o, Database::load(&o).unwrap());
    x.db.new_record(x.ext).unwrap();
    assert_eq!(x.db.validate_foreign(true).len(), 1);
    assert!(x.db.validate_foreign(true).is_empty(), "101 is free");
    let got = Database::load(&save(&mut x, &o)).unwrap();
    assert_eq!(column(&got, "No").last().unwrap(), "101");
}

/// REC-06 v1.5 §2.1b: a serial number on commit is given before the other
/// file's validation; none is used up by it.
#[test]
fn a_serial_on_commit_is_not_empty_in_the_other_file() {
    let mut o = orders();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let mut no = FieldSpec::new("No", DataType::Number);
    no.auto_enter.serial = Some("100".into());
    no.auto_enter.serial_on_commit = true;
    no.validation.not_empty = true;
    no.validation.always = true;
    db.add_field(&mut o, t, &no).unwrap();
    let o = o.replaced(db.save(&o).unwrap()).unwrap();
    let mut x = writable(&o, Database::load(&o).unwrap());
    x.db.new_record(x.ext).unwrap();
    assert!(x.db.validate_foreign(true).is_empty());
    assert!(x.db.validate_foreign(false).is_empty());
    let got = Database::load(&save(&mut x, &o)).unwrap();
    assert_eq!(column(&got, "No").last().unwrap(), "100");
}

/// Dates and numbers of an import go from this file's formats to the
/// other's, and match what is stored there.
#[test]
fn an_import_matches_in_the_other_files_formats() {
    use engine::import::{Mapping, Mode, Options, import};
    let cols = [("D", DataType::Date), ("N", DataType::Number)];
    let o = file("o", &cols, &[&["x", "1"], &["x", "2"]]);
    let us = fmp12::schema::Locale::default();
    let fr = fmp12::schema::Locale {
        date_order: fmp12::schema::DateOrder::Dmy,
        decimal: ',',
        language: 24,
        ..us.clone()
    };
    let day = |m, d| calc::Value::Date(calc::value::day_number(2026, m, d));
    for (here, there, typed) in [
        (us.clone(), fr.clone(), ["3/5/2026", "1.5"]),
        (fr, us, ["5/3/2026", "1,5"]),
    ] {
        let mut db = Database::load(&o).unwrap();
        db.locale = there.clone();
        let (t, d) = (db.tables[0].id, db.tables[0].fields[0].id);
        for (r, v) in [day(5, 3), day(3, 5)].iter().enumerate() {
            let v = engine::stored_text(v, &there);
            db.set_values(t, r, &[(d, v)]);
        }
        let mut x = two(&o, Err(212));
        x.db.locale = here;
        let view = Arc::new(db.into_writable_external(x.other, &x.db.locale));
        x.db.attach_external(&mut x.f, [(x.other, Ok(view))].into())
            .unwrap();
        let opts = Options {
            mapping: Mapping::ByOrder(vec!["D".into(), "N".into()]),
            mode: Mode::Update {
                match_fields: vec!["D".into()],
                add_remaining: true,
            },
            ..Default::default()
        };
        let new = vec![typed.map(String::from).to_vec()];
        let rep = import(&mut x.db, x.ext, &[0, 1], new, &opts).unwrap();
        assert_eq!((rep.found, rep.added.len()), (vec![1], 0));
        x.db.save_foreign(|_, db| {
            assert_eq!(db.value(t, 1, d), day(3, 5));
            let n = if there.decimal == ',' { "1,5" } else { "1.5" };
            assert_eq!(column(db, "N"), ["1", n]);
            Ok::<_, u32>(())
        })
        .unwrap();
    }
}

/// A (customers, two own records) → B (customers) → C (orders), each
/// deleting the related records of the next; C opened by [`reach`].
fn three(c: &fmp12::File) -> (Two, fmp12::File) {
    let second = related(c);
    let b = second.db.save(&second.f).unwrap();
    let b = second.f.replaced(b).unwrap();
    let mut x = two(&b, Err(212));
    let view = Database::load(&b).unwrap();
    let view = Arc::new(view.into_writable_external(x.other, &x.db.locale));
    x.db.attach_external(&mut x.f, [(x.other, Ok(view))].into())
        .unwrap();
    let mut spec =
        RelationshipSpec::equal(x.here, field(&x, x.own, "Id"), x.to, field(&x, x.ext, "Id"));
    spec.right_options.delete = true;
    x.db.edit_schema(&mut x.f, |ed| ed.add_relationship(&spec))
        .unwrap();
    (x, b)
}

/// The other file deletes related records of a third one: with that one
/// not at hand (the command line) nothing goes, they would be left with no
/// parent.
#[test]
fn a_cascade_into_a_missing_third_file_keeps_the_record() {
    let (mut x, _) = three(&orders());
    for (t, asked) in [(x.ext, 0), (x.own, 0), (x.own, 1)] {
        assert!(x.db.delete_records(t, &[asked]).is_empty());
        assert_eq!(x.db.last_denied(), Some(engine::TABLES_MISSING));
    }
    // Looked for, and missing.
    x.db.reach(x.own, &[0], &mut |_, _, _| None);
    assert!(x.db.delete_records(x.own, &[0]).is_empty());
    assert_eq!(x.db.last_denied(), Some(engine::TABLES_MISSING));
    assert!(!x.db.foreign_pending());
    // The rest can still be changed.
    let name = field(&x, x.ext, "Name");
    let with = ReplaceWith::Value("z".into());
    assert_eq!(
        replace_field_contents(&mut x.db, x.ext, &[0, 1], name, &with, true),
        Ok(2)
    );
}

/// A file named in A by no occurrence is opened for the deletion, once;
/// a record an account refuses, or may not even see, keeps all those asked
/// for in every file (X48), but a chain with nothing to delete there goes
/// (X49); the furthest file is written first, and a failure or a revert
/// gives all back.
#[test]
fn a_cascade_goes_through_three_files() {
    let count = |x: &Two| -> Vec<usize> {
        let own = x.db.tables[0].records.len();
        let other = x.db.external.values().flatten();
        std::iter::once(own)
            .chain(other.map(|d| d.tables[0].records.len()))
            .collect()
    };
    let c = orders();
    let (mut x, _) = three(&c);
    let mut opened = Vec::new();
    x.db.reach(x.own, &[0, 1], &mut |file, source, key| {
        opened.push((file, source));
        Some((key, Some(Database::load(&c).unwrap())))
    });
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].0, x.other);
    assert_eq!(count(&x), [2, 2, 4]);
    // Customer 1 in A, in B, and its three orders in C.
    assert_eq!(x.db.delete_records(x.own, &[0]).len(), 5);
    assert_eq!(count(&x), [1, 1, 1]);
    let mut tries = 0;
    let r = x.db.save_foreign(|_, _| {
        tries += 1;
        if tries == 2 { Err(()) } else { Ok(()) }
    });
    assert_eq!((r, x.db.pending_sources().len()), (Err(()), 2));
    let mut written = Vec::new();
    x.db.save_foreign(|_, db| {
        written.push(db.tables[0].name.clone() + &db.tables[0].records.len().to_string());
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(written, ["orders1", "customers1"], "the furthest first");
    assert_eq!(x.db.forget_reached().len(), 1);
    assert_eq!(count(&x), [1, 1]);

    for by in [Action::Delete, Action::View] {
        let limited = with_limited(&c, by, "Cust = 1");
        let (mut x, _) = three(&c);
        x.db.reach(x.own, &[0, 1], &mut |_, _, key| {
            let db = Database::load_as(&limited, "some", "test123").unwrap();
            Some((key, Some(db)))
        });
        // Full access here gives no right there.
        x.db.access.elevated = true;
        for asked in [&[0, 1][..], &[1, 0], &[1]] {
            assert!(x.db.delete_records(x.own, asked).is_empty());
            assert_eq!(x.db.last_denied(), Some(engine::RECORD_DENIED));
            assert_eq!(count(&x), [2, 2, 4], "{by:?} {asked:?}");
        }
        assert!(!x.db.foreign_pending());
        let gone = x.db.delete_records(x.own, &[0]);
        assert_eq!((gone.len(), x.db.last_denied()), (5, None), "{by:?}");
        x.db.revert_foreign();
        assert_eq!(count(&x), [1, 2, 4], "{by:?}");
    }
}

/// The second file's match field is a calculation that reads a further
/// file, not at hand: what it matches is not known, so nothing goes, rather
/// than the customer without its orders.
#[test]
fn a_match_field_that_reads_a_file_not_open_deletes_nothing() {
    let c = orders();
    // B: customers, with a second source « flags ».
    let mut b = two(&c, Ok(Database::load(&c).unwrap()));
    let (id, cust) = (field(&b, b.own, "Id"), field(&b, b.ext, "Cust"));
    let who = fmstore::tables::Author {
        user: "u",
        account: "Admin",
    };
    let mut bytes = b.db.save(&b.f).unwrap();
    let lines = [fmstore::occurrences::SourcePath::parse("file:flags")];
    let src =
        fmstore::occurrences::add_source(&mut bytes, "flags", &lines, who, Default::default())
            .unwrap();
    b.f = b.f.replaced(bytes).unwrap();
    let locale = b.db.locale.clone();
    let view = Database::load(&c).unwrap().into_external(src, &locale);
    let mut open = b.db.external.clone();
    open.insert(src, Ok(Arc::new(view)));
    b.db.attach_external(&mut b.f, open).unwrap();
    let ext = external_id(src, b.own);
    let flags = b.db.add_occurrence(&mut b.f, ext, "Flags").unwrap();
    let rel = RelationshipSpec::equal(b.here, id, flags, cust);
    b.db.add_relationship(&mut b.f, &rel).unwrap();
    let src = "If ( IsEmpty ( Flags::Cust ) ; \"\" ; Id )";
    let key = FieldSpec::calculated("Key", DataType::Number, src);
    let key = b.db.add_field(&mut b.f, b.own, &key).unwrap();
    let mut rel = RelationshipSpec::equal(b.here, key, b.to, cust);
    rel.right_options.delete = true;
    b.db.add_relationship(&mut b.f, &rel).unwrap();
    assert_eq!(b.db.value(b.own, 0, key).to_text(), "1");
    let bytes = b.db.save(&b.f).unwrap();
    let b = Database::load(&b.f.replaced(bytes).unwrap()).unwrap();

    let (mut x, _) = three(&c);
    x.db.external = [(
        x.other,
        Ok(Arc::new(b.into_writable_external(x.other, &locale))),
    )]
    .into();
    x.db.reach(x.own, &[0], &mut |_, _, key| {
        Some((key, Some(Database::load(&c).unwrap())))
    });
    assert_eq!(x.db.delete_records(x.own, &[0]), []);
    assert_eq!(x.db.last_denied(), Some(engine::TABLES_MISSING));
}

/// The same for this file's own relationship, its other file closed (or, at
/// the command line, not opened).
#[test]
fn a_match_field_that_reads_a_closed_file_deletes_nothing() {
    let mut x = related(&orders());
    let key = FieldSpec::calculated("Key", DataType::Number, "Orders::Cust + 1");
    let key = x.db.add_field(&mut x.f, x.own, &key).unwrap();
    let next = x.db.add_occurrence(&mut x.f, x.own, "Next").unwrap();
    let mut rel = RelationshipSpec::equal(x.here, key, next, field(&x, x.own, "Id"));
    rel.right_options.delete = true;
    x.db.add_relationship(&mut x.f, &rel).unwrap();
    let cut = x.db.relationships.iter().position(|r| r.right == x.to);
    x.db.relationships[cut.unwrap()].raw = Vec::new();
    let mut open = x.db.clone();
    assert_eq!(open.delete_records(x.own, &[0]).len(), 2, "customer 2 too");
    for closed in [None, Some((x.other, Err(100)))] {
        x.db.attach_external(&mut x.f, closed.into_iter().collect())
            .unwrap();
        assert_eq!(x.db.delete_records(x.own, &[0]), []);
        assert_eq!(x.db.last_denied(), Some(engine::TABLES_MISSING));
    }
}

/// A file said to be open that is not there is a missing one.
#[test]
fn a_file_led_to_that_is_not_there_is_missing() {
    let (mut x, _) = three(&orders());
    x.db.reach(x.own, &[0], &mut |_, _, _| Some((99, None)));
    assert!(x.db.delete_records(x.own, &[0]).is_empty());
    assert_eq!(x.db.last_denied(), Some(engine::TABLES_MISSING));
}

/// `o` with an account « some » that views the records `src` holds for.
fn with_limited_view(o: &fmp12::File, src: &str) -> fmp12::File {
    with_limited(o, Action::View, src)
}

fn with_limited(o: &fmp12::File, action: Action, src: &str) -> fmp12::File {
    let db = Database::load(o).unwrap();
    let names = fmp12::calc::FileNames {
        tables: db.tables.iter().map(engine::Table::schema).collect(),
        occurrences: db.occurrences.clone(),
        custom_functions: Vec::new(),
    };
    let limit = security::limit(src, db.occurrences[0].id, &names).unwrap();
    let s = Security::load(o).unwrap();
    let admin = s.login("Admin", "").unwrap();
    let mut new = s.clone();
    let mut ta = security::TableAccess {
        access: security::RecordAccess::ALL,
        ..Default::default()
    };
    match action {
        Action::Delete => ta.access.delete = security::Level::Limited,
        _ => ta.access.view = security::Level::Limited,
    }
    ta.limits[action as usize] = Some(limit);
    let mut set = new.sets[1].clone();
    set.name = "some".into();
    set.tables.insert(db.tables[0].id, ta);
    let sid = new.add_set(set);
    new.add_account(security::Account::new("some", "test123", sid));
    let a = new.accounts.iter_mut().find(|a| a.name == "Admin").unwrap();
    a.set_password("test123");
    o.replaced(security::save(o, &admin, &new).unwrap())
        .unwrap()
}

/// Thousands of records of the other file, seen whole or by an account
/// whose view is limited: time grows with the records, not with their
/// square (which would be many minutes).
#[test]
fn bulk_changes_of_many_records_stay_quick() {
    for (limited, n) in [(false, 20_000), (true, 5_000)] {
        let o = orders_with_all();
        let mut db = Database::load(&o).unwrap();
        let rec = db.tables[0].records[0].clone();
        for id in 5..=n as u32 {
            let mut r = rec.clone();
            r.id = id;
            db.tables[0].records.push(r);
        }
        let o = o.replaced(db.save(&o).unwrap()).unwrap();
        let mut x = match limited {
            true => as_account(&with_limited_view(&o, "Amount ≠ 6"), "some"),
            false => writable(&o, Database::load(&o).unwrap()),
        };
        let (ext, amount) = (x.ext, field(&x, x.ext, "Amount"));
        let found: Vec<usize> = (0..n).collect();
        let at = std::time::Instant::now();
        let with = ReplaceWith::Value("5".into());
        x.db.foreign_batch(ext, true);
        let done = replace_field_contents(&mut x.db, ext, &found, amount, &with, true);
        x.db.foreign_batch(ext, false);
        assert_eq!(done, Ok(n));
        assert!(x.db.validate_foreign(true).is_empty());
        x.db.save_foreign(|_, _| Ok::<_, u32>(())).unwrap();
        x.db.relookup(ext, &found, amount);
        assert_eq!(x.db.delete_records(ext, &found).len(), n);
        let took = at.elapsed();
        println!("limited {limited}, {n} records: {took:?}");
        assert!(took.as_secs() < 60, "{took:?}");
    }
}

/// A bulk change that takes records out of a limited view, or brings
/// others in, shows what the account may see, no more.
#[test]
fn a_bulk_change_follows_a_limited_view() {
    let o = with_limited_view(&orders_with_all(), "Amount ≠ 5");
    let mut x = as_account(&o, "some");
    let (ext, amount) = (x.ext, field(&x, x.ext, "Amount"));
    let seen = |x: &Two| [0, 1, 2, 3].map(|r| x.db.value(ext, r, amount).to_text());
    assert_eq!(seen(&x), ["30", "", "10", "20"]);
    let with = ReplaceWith::Serial {
        initial: "4".into(),
        increment: 1,
        update_entry: false,
    };
    x.db.foreign_batch(ext, true);
    // The hidden one is left out: 4, (5), 6, 7.
    let done = replace_field_contents(&mut x.db, ext, &[0, 1, 2, 3], amount, &with, true);
    x.db.foreign_batch(ext, false);
    assert_eq!(
        (done, x.db.last_denied()),
        (Ok(3), Some(engine::FIELD_DENIED))
    );
    assert_eq!(seen(&x), ["4", "", "6", "7"]);
    x.db.foreign_batch(ext, true);
    let with = ReplaceWith::Value("5".into());
    replace_field_contents(&mut x.db, ext, &[0, 2], amount, &with, true).unwrap();
    x.db.foreign_batch(ext, false);
    assert_eq!(seen(&x), ["", "", "", "7"]);
    x.db.save_foreign(|_, db| {
        assert_eq!(column(db, "Amount"), ["5", "5", "5", "7"]);
        Ok::<_, u32>(())
    })
    .unwrap();
}

/// An import from another FileMaker file reads what the account that file
/// opens with may see and export, by both ways to read one.
#[test]
fn an_import_reads_as_the_source_s_account() {
    let o = orders();
    let t = fmp12::schema::tables(&o).unwrap()[0].id;
    let db = Database::load(&o).unwrap();
    let id = |n: &str| db.tables[0].field_by_name(n).unwrap().id;
    let (secret, amount) = (id("Secret"), id("Amount"));
    let occurrence = db
        .occurrences
        .iter()
        .find(|x| x.base_table == t)
        .unwrap()
        .id;
    let locale = db.locale.clone();
    let read = |export: bool, view: security::Level| {
        let old = Security::load(&o).unwrap();
        let admin = old.login("Admin", "").unwrap();
        let mut new = old.clone();
        let mut set = new.sets[1].clone();
        set.name = "Clerks".into();
        set.set_flag(security::flag::EXPORT, export);
        let mut ta = security::TableAccess {
            access: security::RecordAccess::ALL,
            ..Default::default()
        };
        ta.access.view = view;
        ta.fields.insert(secret, security::NO_ACCESS);
        set.tables.insert(t, ta);
        let sid = new.add_set(set);
        new.add_account(security::Account::new("boss", "test123", 1));
        // The account the file logs in with by itself.
        let a = new.accounts.iter_mut().find(|a| a.name == "Admin").unwrap();
        a.privilege_set = sid;
        let edited = security::save(&o, &admin, &new).unwrap();
        let bytes = o.replaced(edited).unwrap().bytes().to_vec();
        let from = fmstore::textio::FmSource {
            occurrence,
            tag: Default::default(),
            fields: vec![amount, secret],
        };
        let all = engine::import::fmp12_source(&bytes, &locale).map(|mut s| s.swap_remove(0).rows);
        (
            all,
            engine::import::fmp12_rows(&bytes, &from, &locale).map(|s| s.rows),
        )
    };
    let (all, stored) = read(true, security::Level::Yes);
    let (all, stored) = (all.unwrap(), stored.unwrap());
    assert!(!all[0].contains(&"Secret".to_string()));
    assert!(!format!("{all:?}{stored:?}").contains("s1"));
    assert_eq!(stored[0], ["Amount", ""]);
    assert_eq!(stored[1], ["30", ""]);
    let (all, stored) = read(true, security::Level::No);
    assert_eq!((all.unwrap().len(), stored.unwrap().len()), (1, 1));
    let denied = || Err(engine::DENIED_MESSAGE.to_string());
    assert_eq!(read(false, security::Level::Yes), (denied(), denied()));
}

/// The same with a view limited by a calculation: the hidden records give
/// no row, and the files of the others stay with their own rows.
#[test]
fn an_import_leaves_out_the_records_the_source_hides() {
    let mut o = orders_with_all();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let pic = FieldSpec::new("Pic", DataType::Container);
    db.add_field(&mut o, t, &pic).unwrap();
    let id = |db: &Database, n: &str| db.tables[0].field_by_name(n).unwrap().id;
    let pic = id(&db, "Pic");
    for r in 0..4 {
        let c = calc::value::Container {
            name: format!("p{r}.txt"),
            data: vec![b'0' + r as u8; 3],
            ..Default::default()
        };
        let v = db.store_value(t, pic, &calc::Value::Container(c));
        db.set_values(t, r, &[(pic, v)]);
    }
    let o = o.replaced(db.save(&o).unwrap()).unwrap();
    // The set of « some », for the account the file logs in with by itself.
    let limited = Security::load(&with_limited_view(&o, "Amount < 25")).unwrap();
    let set = limited.sets.iter().find(|s| s.name == "some").unwrap();
    let mut new = Security::load(&o).unwrap();
    let admin = new.login("Admin", "").unwrap();
    let sid = new.add_set(set.clone());
    new.add_account(security::Account::new("boss", "test123", 1));
    let a = new.accounts.iter_mut().find(|a| a.name == "Admin").unwrap();
    a.privilege_set = sid;
    let limited = o
        .replaced(security::save(&o, &admin, &new).unwrap())
        .unwrap();
    let from = fmstore::textio::FmSource {
        occurrence: db.occurrences[0].id,
        tag: Default::default(),
        fields: vec![id(&db, "Secret"), id(&db, "Twice"), pic],
    };
    let s = engine::import::fmp12_rows(limited.bytes(), &from, &db.locale).unwrap();
    let rows: Vec<Vec<&str>> = (s.rows.iter())
        .map(|r| r.iter().map(String::as_str).collect())
        .collect();
    let want = [
        ["Secret", "Twice", "Pic"],
        ["s2", "10", "p1.txt"],
        ["s3", "20", "p2.txt"],
        ["s4", "40", "p3.txt"],
    ];
    assert_eq!(rows, want);
    let files: Vec<_> = (s.containers.iter())
        .map(|(k, v)| (*k, v.0.as_str(), v.1[0]))
        .collect();
    let want = [
        ((2, 2, 1), "p1.txt", b'1'),
        ((3, 2, 1), "p2.txt", b'2'),
        ((4, 2, 1), "p3.txt", b'3'),
    ];
    assert_eq!(files, want);
}

/// Two new records of the other file committed together are checked with
/// the numbers each will get, not both with the next one.
#[test]
fn two_new_records_of_the_other_file_take_two_serials() {
    let mut o = orders();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let mut no = FieldSpec::new("No", DataType::Number);
    no.auto_enter.serial = Some("100".into());
    no.auto_enter.serial_on_commit = true;
    no.validation.unique = true;
    let no = db.add_field(&mut o, t, &no).unwrap();
    db.set_values(t, 0, &[(no, "101".into())]);
    let o = o.replaced(db.save(&o).unwrap()).unwrap();
    let mut x = writable(&o, Database::load(&o).unwrap());
    x.db.new_record(x.ext).unwrap();
    x.db.new_record(x.ext).unwrap();
    assert_eq!(x.db.validate_foreign(true).len(), 1, "101 is taken");
    assert!(x.db.validate_foreign(true).is_empty());
    let got = Database::load(&save(&mut x, &o)).unwrap();
    let got = column(&got, "No");
    assert_eq!(got[got.len() - 2..], ["102", "103"]);
}

/// REC-06 v1.5 §2.1b in the other file: a row whose required serial is
/// empty, its auto-enter options off, is imported; another required field
/// left empty still refuses it.
#[test]
fn an_import_without_auto_enter_keeps_rows_without_serial() {
    use engine::import::{Mapping, Options, import};
    let mut o = orders();
    let mut db = Database::load(&o).unwrap();
    let t = db.tables[0].id;
    let mut no = FieldSpec::new("No", DataType::Number);
    no.auto_enter.serial = Some("100".into());
    no.auto_enter.serial_on_commit = true;
    no.validation.not_empty = true;
    no.validation.always = true;
    let no = db.add_field(&mut o, t, &no).unwrap();
    let mut must = FieldSpec::new("Must", DataType::Text);
    must.validation.not_empty = true;
    must.validation.always = true;
    db.add_field(&mut o, t, &must).unwrap();
    let o = o.replaced(db.save(&o).unwrap()).unwrap();
    let had = db.tables[0].records.len();
    let mut x = writable(&o, Database::load(&o).unwrap());
    let opts = Options {
        mapping: Mapping::ByOrder(vec!["Amount".into(), "Must".into()]),
        auto_enter: true,
        auto_off: [no].into(),
        ..Default::default()
    };
    let rows = [["7", "a"], ["8", ""], ["9", "c"]];
    let rows = rows.map(|r| r.map(String::from).to_vec()).to_vec();
    let rep = import(&mut x.db, x.ext, &[], rows, &opts).unwrap();
    assert_eq!((rep.added.len(), rep.skipped), (2, 1));
    assert!(x.db.validate_foreign(true).is_empty());
    let got = Database::load(&save(&mut x, &o)).unwrap();
    assert_eq!(column(&got, "Amount")[had..], ["7", "9"]);
    assert_eq!(column(&got, "No")[had..], ["", ""]);
}
