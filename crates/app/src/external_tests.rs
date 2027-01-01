//! Another file's tables through the screens (`external_ui.rs`): the
//! source, Specify Table, a relationship and a portal made as a user
//! does, then every way the other file can stay closed. Fixtures are
//! made here; the test accounts' password is test123.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use fmp12::schema::DataType;
use fmp12::schema_edit::{Editor, FieldSpec, RelationshipSpec};
use fmp12::scripts::{Script, Step, StepParams, id};
use fmp12::security::{Account, Security};

use super::*;
use crate::journey_tests::{J, press};

/// orders.fmp12's bytes: Cust, Amount; `account` replaces its automatic
/// login with accounts Admin and that one (password test123). Not
/// protected, unlike a new file ([`require_full_access`]).
fn orders(account: Option<(&str, bool)>) -> Vec<u8> {
    let b = fmp12::schema_edit::new_file("orders").unwrap();
    let f = fmp12::File::from_bytes(set_protection(b, false)).unwrap();
    let t = fmp12::schema::tables(&f).unwrap()[0].id;
    let mut ed = Editor::open(&f).unwrap();
    let mut add = |n| {
        ed.add_field(t, &FieldSpec::new(n, DataType::Number))
            .unwrap()
    };
    let (cust, amount) = (add("Cust"), add("Amount"));
    let f = f.replaced(ed.finish().unwrap()).unwrap();
    let mut db = Database::load(&f).unwrap();
    for (c, a) in [("1", "301"), ("2", "502"), ("1", "103")] {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(cust, c.into()), (amount, a.into())]);
    }
    let f = f.replaced(db.save(&f).unwrap()).unwrap();
    let Some((name, must_change)) = account else {
        return f.bytes().to_vec();
    };
    protect(&f, name, must_change)
}

fn protect(f: &fmp12::File, name: &str, must_change: bool) -> Vec<u8> {
    let s = Security::load(f).unwrap();
    let admin = s.login("Admin", "").unwrap();
    let mut new = s.clone();
    let mut a = Account::new(name, "test123", 1);
    a.must_change = must_change;
    new.add_account(a);
    let a = new.accounts.iter_mut().find(|a| a.name == "Admin").unwrap();
    a.set_password("test123");
    new.auto_login = None;
    fmp12::security::save(f, &admin, &new).unwrap()
}

/// main.fmp12's bytes: Id (one record, 1; a new one too) and Total (Sum of
/// the other file's amounts), occurrence « Orders » of table 1 of source
/// « orders » at `path`, related by Id, creation and cascade delete allowed; its layout shows
/// Orders.
fn main_file(path: &str) -> Vec<u8> {
    main_with(&[("Orders", path)])
}

/// [`main_file`] with an occurrence and its source for each of `others`.
fn main_with(others: &[(&str, &str)]) -> Vec<u8> {
    let f = fmp12::File::from_bytes(crate::launch::blank_file("main").unwrap()).unwrap();
    let mut b = f.bytes().to_vec();
    let who = fmstore::tables::Author {
        user: "u",
        account: "Admin",
    };
    let sources: Vec<u32> = others
        .iter()
        .map(|(name, path)| {
            let (name, lines) = (
                name.to_lowercase(),
                [fmstore::occurrences::SourcePath::parse(path)],
            );
            fmstore::occurrences::add_source(&mut b, &name, &lines, who, Default::default())
                .unwrap()
        })
        .collect();
    let mut f = f.replaced(b).unwrap();
    let mut db = Database::load(&f).unwrap();
    let (t, here) = (db.tables[0].id, db.occurrences[0].id);
    let mut id = FieldSpec::new("Id", DataType::Number);
    id.auto_enter.calculation = Some("1".into());
    let id = db.add_field(&mut f, t, &id).unwrap();
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(id, "1".into())]);
    // The other files' tables as this one will see them.
    let o = fmp12::File::from_bytes(orders(None)).unwrap();
    let locale = db.locale.clone();
    let mut open = engine::ExternalFiles::new();
    for (src, (name, _)) in sources.into_iter().zip(others) {
        let other = Database::load(&o).unwrap();
        let ext = fmp12::graph::external_id(src, other.tables[0].id);
        let cust = other.tables[0].field_by_name("Cust").unwrap().id;
        let to = db.add_occurrence(&mut f, ext, name).unwrap();
        open.insert(src, Ok(other.into_external(src, &locale).into()));
        db.attach_external(&mut f, open.clone()).unwrap();
        let mut rel = RelationshipSpec::equal(here, id, to, cust);
        rel.right_options.create = true;
        rel.right_options.delete = true;
        db.add_relationship(&mut f, &rel).unwrap();
    }
    let total = FieldSpec::calculated("Total", DataType::Number, "Sum ( Orders::Amount )");
    db.add_field(&mut f, t, &total).unwrap();
    db.save(&f).unwrap()
}

fn painted(j: &J) -> Vec<String> {
    let shapes = &j.h.output().shapes;
    let text = |s: &egui::epaint::ClippedShape| match &s.shape {
        egui::Shape::Text(t) => Some(t.galley.text().to_string()),
        _ => None,
    };
    shapes.iter().filter_map(text).collect()
}

fn shows(j: &J, text: &str) -> bool {
    painted(j).iter().any(|s| s == text)
}

/// Opens `path` in this window, again if it is open.
fn open(j: &mut J, path: &Path) {
    j.h.state_mut().load_path(path);
    j.run(6);
}

/// `text` typed in the login dialog's password box, then *Log In*.
fn log_in(j: &mut J, text: &str) {
    j.h.get_by_label("Password:").focus();
    j.run(1);
    j.h.get_by_label("Password:").type_text(text);
    j.run(1);
    assert!(j.click("Log In"));
}

fn orders_to(j: &J) -> u32 {
    let o = &j.db().occurrences;
    o.iter().find(|o| o.source() != 0).unwrap().id
}

/// Main::Total: the sum of the other file's amounts for customer 1.
fn total(j: &J) -> String {
    let db = j.db();
    let to = db.occurrences[0].id;
    db.eval_source("Sum ( Orders::Amount )", db.tables[0].id, to, Some(0))
        .to_text()
}

/// Files main and orders in a fresh folder; `(j, main, orders)`.
fn start(name: &str, other: Option<Vec<u8>>) -> (J, std::path::PathBuf, std::path::PathBuf) {
    let mut j = J::new();
    let dir = J::dir(name);
    j.tmp.push(dir.clone());
    let (main, orders) = (dir.join("main.fmp12"), dir.join("orders.fmp12"));
    std::fs::write(&main, main_file("file:orders")).unwrap();
    if let Some(b) = other {
        std::fs::write(&orders, b).unwrap();
    }
    (j, main, orders)
}

/// The issue's journey: External Data Sources, Specify Table, a
/// relationship, a portal; the other file's records show, one is edited,
/// one is made in the empty row, and only the other file gains them.
#[test]
fn journey_portal_on_another_files_table() {
    let mut j = J::new();
    let dir = J::dir("ext");
    j.tmp.push(dir.clone());
    let (path, other) = (dir.join("Main.fmp12"), dir.join("orders.fmp12"));
    let before = orders(None);
    std::fs::write(&other, &before).unwrap();
    j.blank(&path);
    assert!(j.menu(&["File", "Manage", "External Data Sources…"]));
    assert!(j.click("New..."), "New...");
    assert!(j.type_into("Name:", "Shop"));
    let list = j.lowest_input().unwrap();
    j.type_at(list, "file:orders");
    assert!(j.click("OK"), "the source editor's OK");
    assert!(j.click("OK"), "External Data Sources' OK");

    assert!(j.menu(&["File", "Manage", "Database…"]));
    assert!(j.click("Fields"), "the Fields tab");
    assert!(j.type_into("Name:", "Id"));
    assert!(j.click("Create"), "field Id");
    assert!(j.click("Relationships"), "the Relationships tab");
    assert!(j.press_label("occurrence Main"), "the occurrence Main");
    assert!(j.click("Duplicate"), "Duplicate");
    j.run(20);
    for _ in 0..2 {
        j.h.get_by_label("occurrence Main 2").click();
    }
    j.run(4);
    assert!(
        j.pick("Current File (\"Main\")", "Shop"),
        "Shop in Specify Table's sources"
    );
    j.run(3);
    assert!(j.click("orders"), "the other file's table");
    assert!(j.click("OK"), "Specify Table's OK");
    assert!(j.click("Add Relationship"), "Add Relationship");
    let tos: Vec<String> =
        j.h.query_all_by_role(Role::ComboBox)
            .filter_map(|n| n.accesskit_node().value())
            .collect();
    let (l, r) = (tos[tos.len() - 2].clone(), tos[tos.len() - 1].clone());
    assert!(j.pick(&r, "orders"), "the right table");
    assert!(j.pick(&l, "Main"), "the left table");
    assert!(j.press_label("Id"), "Id in Edit Relationship");
    assert!(j.press_label("Cust"), "the other file's Cust");
    assert!(j.click("Add"), "Add");
    let allow = "Allow creation of records in this table via this relationship";
    let right =
        j.h.query_all_by_label(allow)
            .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
            .map(|n| n.rect().center());
    press(&mut j.h, right.expect("allow creation"));
    assert!(j.click("OK"), "Edit Relationship's OK");
    assert!(j.click("OK"), "Manage Database's OK");
    j.run(3);
    assert!(j.app().manage_db.is_none(), "Manage Database still open");

    assert!(j.menu(&["View", "Layout Mode"]));
    assert!(j.click(tr("Field/Control tool")), "the Field tool");
    j.draw_at(300.0, 60.0);
    assert!(j.click("Id"), "Id in Specify Field");
    assert!(j.click("OK"), "Specify Field's OK");
    assert!(j.click(tr("Portal tool")), "the Portal tool");
    j.draw_at(300.0, 140.0);
    assert!(j.pick("<Select>", "orders"), "orders in Portal Setup");
    assert!(j.click("OK"), "Portal Setup's OK");
    assert!(j.press_label("::Amount"), "the other file's Amount listed");
    assert!(j.click(tr("Move")), "Add Fields to Portal's Move");
    assert!(j.click("OK"), "Add Fields to Portal's OK");
    assert!(j.menu(&["View", "Browse Mode"]));
    j.click("Save");

    assert!(j.menu(&["Records", "New Record"]));
    let id = j.table("Main").unwrap().field_by_name("Id").unwrap().id;
    let t = j.table("Main").unwrap().id;
    // Id's box is the one whose typing sets it.
    for at in j.content_inputs() {
        j.type_at(at, "1");
        j.h.key_press(egui::Key::Tab);
        j.run(2);
        if j.db().value(t, 0, id).to_text() == "1" {
            break;
        }
    }
    j.run(3);
    assert!(shows(&j, "301") && shows(&j, "103"), "{:?}", painted(&j));
    assert!(!shows(&j, "502"), "a record of customer 2");
    assert!(j.h.state_mut().commit());
    j.run(3);
    assert_eq!(std::fs::read(&other).unwrap(), before, "orders changed");
    let main = std::fs::read(&path).unwrap();

    j.type_at(box_of(&j, "301"), "350");
    j.h.key_press(egui::Key::Tab);
    j.run(2);
    assert_eq!(std::fs::read(&other).unwrap(), before, "before the commit");
    // The portal's empty row is its last box.
    let last = *j.content_inputs().last().unwrap();
    j.type_at(last, "77");
    j.h.key_press(egui::Key::Tab);
    j.run(2);
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    j.run(3);
    let want = [("1", "350"), ("2", "502"), ("1", "103"), ("1", "77")];
    assert_eq!(
        rows(&other),
        want.map(|(c, a)| (c.to_string(), a.to_string()))
    );
    assert_eq!(std::fs::read(&path).unwrap(), main, "Main was written");

    j.reopen(&path);
    j.run(4);
    assert!(shows(&j, "350") && shows(&j, "77"), "{:?}", painted(&j));
    // This file holds its own record alone.
    let f = fmp12::File::open(&path).unwrap();
    let db = Database::load(&f).unwrap();
    assert_eq!(db.tables.len(), 1);
    assert_eq!(db.tables[0].records.len(), 1);
    let mut kept = db.tables[0].records[0].values.values();
    assert!(!kept.any(|v| v == "350" || v == "103"));
    j.finish();
}

/// The records of the file at `path` as (Cust, Amount), read from disk.
fn rows(path: &Path) -> Vec<(String, String)> {
    let f = fmp12::File::open(path).unwrap();
    let db = Database::load(&f).or_else(|_| Database::load_as(&f, "clerk", "test123"));
    let db = db.unwrap();
    let t = &db.tables[0];
    let id = |n: &str| t.field_by_name(n).unwrap().id;
    let (c, a) = (id("Cust"), id("Amount"));
    let v = |r: &engine::Record, f: u32| r.values.get(&f).cloned().unwrap_or_default();
    t.records.iter().map(|r| (v(r, c), v(r, a))).collect()
}

fn amounts(path: &Path) -> Vec<String> {
    rows(path).into_iter().map(|r| r.1).collect()
}

/// The middle of the text box holding `text`.
fn box_of(j: &J, text: &str) -> egui::Pos2 {
    let n =
        j.h.query_all_by_role(Role::TextInput)
            .chain(j.h.query_all_by_role(Role::MultilineTextInput));
    let mut n = n.filter(|n| n.accesskit_node().value().as_deref() == Some(text));
    let n = n
        .next()
        .unwrap_or_else(|| panic!("no box with {text}: {:?}", painted(j)));
    n.rect().center()
}

/// Main opened, its layout moved to the other file's table with its field
/// Amount on it. The table's id.
fn on_orders(j: &mut J, main: &Path) -> u32 {
    open(j, main);
    let to = orders_to(j);
    let table = j.db().table_of(to).unwrap().id;
    assert!(j.menu(&["View", "Layout Mode"]));
    assert!(j.menu(&["Layouts", "Layout Setup…"]));
    assert!(j.pick("main", "Orders"), "Orders in Layout Setup");
    assert!(j.click("OK"), "Layout Setup's OK");
    // The other file's fields are offered on it.
    assert!(j.click(tr("Field/Control tool")), "the Field tool");
    j.draw_at(300.0, 60.0);
    assert!(j.click("Amount"), "Amount in Specify Field");
    assert!(j.click("OK"), "Specify Field's OK");
    assert!(j.menu(&["View", "Browse Mode"]));
    j.click("Save");
    j.run(3);
    assert!(shows(j, "301"), "{:?}", painted(j));
    assert_eq!(j.app().table(), Some(table));
    table
}

/// Table view's « + » leaves the other file's fields alone, and says so.
#[test]
fn a_tables_plus_on_another_files_table() {
    let (mut j, main, _) = start("ext_plus", Some(orders(None)));
    on_orders(&mut j, &main);
    assert!(j.menu(&["View", "View as Table"]));
    assert!(j.click("Create Field"));
    j.run(2);
    let why = "This table is in another file. Open that file to create or rename its fields.";
    assert!(shows(&j, why), "{:?}", painted(&j));
    assert!(j.app().manage_db.is_none());
}

/// Main opened, a portal on the other file's Amount drawn on its layout.
fn orders_portal(j: &mut J, main: &Path) {
    open(j, main);
    assert!(j.menu(&["View", "Layout Mode"]));
    assert!(j.click(tr("Portal tool")), "the Portal tool");
    j.draw_at(300.0, 140.0);
    assert!(j.pick("<Select>", "Orders"), "Orders in Portal Setup");
    assert!(j.click("OK"), "Portal Setup's OK");
    assert!(j.press_label("::Amount"), "the other file's Amount listed");
    assert!(j.click(tr("Move")), "Add Fields to Portal's Move");
    assert!(j.click("OK"), "Add Fields to Portal's OK");
    assert!(j.menu(&["View", "Browse Mode"]));
    j.click("Save");
}

/// A portal row deleted is part of the layout's record's edit: Revert Record
/// brings it back, the commit writes the other file, and a commit that
/// fails leaves both files as they were, the edit still open.
#[test]
fn a_deleted_portal_row_of_another_file_waits_for_the_commit() {
    let (mut j, main, other) = start("ext_row", Some(orders(None)));
    orders_portal(&mut j, &main);
    let app = j.h.state_mut();
    let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
    let portal = l.objects.iter_mut().find(|o| o.portal.is_some()).unwrap();
    portal.portal_flags |= fmp12::layouts::portal_flags::ALLOW_DELETE;
    j.run(3);
    let o = crate::Occ(orders_to(&j));
    let found = |j: &mut J| j.h.state_mut().found(o).clone();
    assert_eq!(found(&mut j), [0, 1, 2]);
    let disk = |j: &J| {
        let read = |p: &Path| std::fs::read(p).unwrap();
        assert!(j.app().messages.is_empty());
        (read(&main), read(&other))
    };
    let before = disk(&j);
    let delete = |j: &mut J, amount: &str, left: &str| {
        let at = box_of(j, amount);
        press(&mut j.h, at);
        j.run(2);
        assert!(j.menu(&["Records", "Delete Record…"]));
        assert!(j.app().portal_row().is_some() && !j.app().portal_row_locked());
        assert!(j.click("Delete"), "the confirmation");
        j.run(3);
        assert!(!shows(j, amount), "{:?}", painted(j));
        assert_eq!(total(j), left);
        assert!(j.app().foreign_pending() && j.app().editing.is_some());
    };
    delete(&mut j, "301", "103");
    assert_eq!(found(&mut j), [0, 1]);
    assert_eq!(disk(&j), before, "written before the commit");
    assert!(j.menu(&["Records", "Revert Record…"]));
    assert!(j.click("Revert"), "the question's Revert");
    j.run(3);
    assert!(shows(&j, "301"), "{:?}", painted(&j));
    assert_eq!((total(&j), found(&mut j)), ("404".into(), vec![0, 1, 2]));
    assert!(!j.app().foreign_pending() && j.app().editing.is_none());

    delete(&mut j, "301", "103");
    let tmp = other.with_file_name("orders.fmp12.basecraft-tmp");
    std::fs::create_dir(&tmp).unwrap();
    assert!(!j.h.state_mut().commit());
    std::fs::remove_dir(&tmp).unwrap();
    let alert = j.app().alert.clone().expect("no alert").0;
    assert!(alert.contains("were not saved"), "{alert}");
    assert_eq!(disk(&j), before);
    j.h.state_mut().alert = None;
    j.run(2);
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    j.run(3);
    assert_eq!(amounts(&other), ["502", "103"]);
    assert_eq!(std::fs::read(&main).unwrap(), before.0, "Main was written");
    // The layout's record deleted next: the row stays deleted.
    delete(&mut j, "103", "");
    j.h.state_mut().delete_records(&[0]);
    j.run(2);
    assert_eq!(amounts(&other), ["502"]);
    assert!(!j.app().foreign_pending());
    j.finish();
}

/// Types `text` over the amount shown, and leaves the field.
fn edit(j: &mut J, was: &str, text: &str) {
    let at = box_of(j, was);
    j.type_at(at, text);
    j.h.key_press(egui::Key::Tab);
    j.run(2);
}

/// The alert's button Revert Record.
fn revert(j: &mut J) {
    assert!(j.app().alert.is_some(), "no alert");
    assert!(j.click("Revert Record"), "Revert Record");
    j.run(4);
    assert!(!j.app().foreign_pending());
}

/// A layout on the other file's table: New, Duplicate, Delete and Revert
/// Record write the other file alone, and so does Delete All Records.
#[test]
fn menu_commands_write_another_files_table() {
    let (mut j, main, other) = start("ext_menu", Some(orders(None)));
    let table = on_orders(&mut j, &main);
    let own = std::fs::read(&main).unwrap();
    let found = |j: &mut J| {
        let a = j.h.state_mut();
        a.found(a.on(table)).len()
    };

    edit(&mut j, "301", "302");
    assert_eq!(amounts(&other), ["301", "502", "103"]);
    assert!(j.menu(&["Records", "Revert Record…"]));
    assert!(j.click("Revert"), "the question's Revert");
    j.run(3);
    assert!(shows(&j, "301"), "{:?}", painted(&j));
    assert_eq!(amounts(&other), ["301", "502", "103"]);
    assert_eq!(total(&j), "404");

    edit(&mut j, "301", "302");
    assert!(j.menu(&["Records", "New Record"]));
    j.run(3);
    assert_eq!(found(&mut j), 4);
    let at = *j.content_inputs().last().unwrap();
    j.type_at(at, "9");
    j.h.key_press(egui::Key::Tab);
    j.run(2);
    assert!(j.menu(&["Records", "Duplicate Record"]));
    assert!(j.h.state_mut().commit());
    assert_eq!(amounts(&other), ["302", "502", "103", "9", "9"]);
    assert_eq!(total(&j), "405", "Main's calculation");
    assert!(j.menu(&["Records", "Delete Record…"]));
    assert!(j.click("Delete"), "the confirmation");
    j.run(3);
    assert_eq!(amounts(&other), ["302", "502", "103", "9"]);
    assert_eq!(found(&mut j), 4);
    assert!(j.app().messages.is_empty());

    // Print…'s blank record: one page, no record added to either file.
    let c = script_ui::PrintChoice {
        records: script_ui::PrintRecords::Blank,
        blank_style: 1,
        ..Default::default()
    };
    j.h.state_mut().steps_ui.print_dialog = Some(c);
    j.run(2);
    assert!(j.click("OK"), "Print's OK");
    let (path, _) = j.app().steps_ui.printed.clone().expect("a blank page");
    let pdf = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let n = |k: &[u8]| pdf.windows(k.len()).filter(|w| *w == k).count();
    assert_eq!(n(b"/Type /Page") - n(b"/Type /Pages"), 1);
    assert_eq!((found(&mut j), amounts(&other).len()), (4, 4));

    // The found set only.
    assert!(j.menu(&["Records", "Omit Record"]));
    assert_eq!(found(&mut j), 3);
    assert!(j.menu(&["Records", "Delete All Records…"]));
    assert!(j.click("Delete All"), "the confirmation");
    j.run(3);
    assert!(j.app().messages.is_empty(), "{:?}", j.app().messages);
    assert_eq!((found(&mut j), amounts(&other).len()), (0, 1));
    assert_eq!(std::fs::read(&main).unwrap(), own, "Main was written");
    assert_eq!(j.db().tables.len(), 1);
    j.finish();
}

/// orders.fmp12 with a table Prices the field Rate looks up by Cust (1:
/// 11), Code of at most 3 characters and a container Doc.
fn orders_with_options() -> Vec<u8> {
    use fmp12::schema::{Lookup, NoMatch};
    let mut f = fmp12::File::from_bytes(orders(None)).unwrap();
    let mut db = Database::load(&f).unwrap();
    let t = db.tables[0].id;
    let cust = db.tables[0].field_by_name("Cust").unwrap().id;
    let prices = db.add_table(&mut f, "Prices").unwrap();
    let n = |n: &str| FieldSpec::new(n, DataType::Number);
    let id = db.add_field(&mut f, prices, &n("Id")).unwrap();
    let price = db.add_field(&mut f, prices, &n("Price")).unwrap();
    let to = |db: &Database, t| {
        let mut o = db.occurrences.iter();
        o.find(|o| o.base_table == t).unwrap().id
    };
    let (here, from) = (to(&db, t), to(&db, prices));
    db.add_relationship(&mut f, &RelationshipSpec::equal(here, cust, from, id))
        .unwrap();
    let mut rate = n("Rate");
    rate.auto_enter.lookup = Some(Lookup {
        context: here,
        from,
        field: price,
        no_match: NoMatch::DontCopy,
        copy_empty: false,
    });
    db.add_field(&mut f, t, &rate).unwrap();
    let mut code = FieldSpec::new("Code", DataType::Text);
    code.validation.max_chars = Some(3);
    db.add_field(&mut f, t, &code).unwrap();
    db.add_field(&mut f, t, &FieldSpec::new("Doc", DataType::Container))
        .unwrap();
    let r = db.new_record(prices).unwrap();
    db.set_values(prices, r, &[(id, "1".into()), (price, "11".into())]);
    db.save(&f).unwrap()
}

/// Field `name` put on Main's layout, at `y`.
fn put_field(j: &mut J, name: &str, y: f32) {
    assert!(j.menu(&["View", "Layout Mode"]));
    assert!(j.click(tr("Field/Control tool")), "the Field tool");
    j.draw_at(300.0, y);
    assert!(j.click(name), "{name} in Specify Field");
    assert!(j.click("OK"), "Specify Field's OK");
    assert!(j.menu(&["View", "Browse Mode"]));
    j.click("Save");
    j.run(3);
}

/// The values of `field` in the first table of the file at `path`.
fn stored(path: &Path, field: &str) -> Vec<String> {
    let db = Database::load(&fmp12::File::open(path).unwrap()).unwrap();
    let t = &db.tables[0];
    let f = t.field_by_name(field).unwrap().id;
    let v = |r: &engine::Record| r.values.get(&f).cloned().unwrap_or_default();
    t.records.iter().map(v).collect()
}

/// Replace, Relookup and Import from the menus change the other file and
/// its window together; a file that cannot be written, or a record open or
/// invalid, changes nothing.
#[test]
fn bulk_commands_write_another_files_table() {
    let (mut j, main, other) = start("ext_bulk", Some(orders_with_options()));
    let table = on_orders(&mut j, &main);
    put_field(&mut j, "Cust", 120.0);
    put_field(&mut j, "Code", 180.0);
    j.h.state_mut().flush();
    let own = std::fs::read(&main).unwrap();
    let replace = |j: &mut J, text: &str| {
        let at = box_of(j, text);
        press(&mut j.h, at);
        j.run(2);
        assert!(j.menu(&["Records", "Replace Field Contents…"]));
        assert!(j.click("Replace"), "Replace");
        j.run(3);
    };
    let before = std::fs::read(&other).unwrap();
    // The temporary file cannot be written.
    let tmp = other.with_file_name("orders.fmp12.basecraft-tmp");
    std::fs::create_dir(&tmp).unwrap();
    replace(&mut j, "301");
    let text = j.app().messages.first().expect("no message").1.clone();
    assert!(text.contains("orders"), "{text}");
    j.h.state_mut().messages.clear();
    std::fs::remove_dir(&tmp).unwrap();
    assert_eq!(std::fs::read(&other).unwrap(), before);
    assert!(!j.app().foreign_pending());
    j.run(3);
    replace(&mut j, "301");
    assert!(j.app().messages.is_empty(), "{:?}", j.app().messages);
    assert_eq!(amounts(&other), ["301", "301", "301"]);

    assert_eq!(stored(&other, "Rate"), ["", "", ""]);
    // Cust, the first box below Amount; the toolbar has a « 1 » too.
    let amount = box_of(&j, "301");
    let below = j.content_inputs().into_iter();
    let mut below = below.filter(|p| p.y > amount.y + 5.0 && (p.x - amount.x).abs() < 60.0);
    let at = below.next().expect("Cust");
    press(&mut j.h, at);
    j.run(2);
    assert!(j.menu(&["Records", "Relookup Field Contents"]));
    assert!(j.click("OK"), "Relookup's confirmation");
    j.run(3);
    assert_eq!(stored(&other, "Rate"), ["11", "", "11"]);

    // Import: the target is that file's table; its window, drawn over this
    // one from here on, has the records too.
    assert!(j.menu(&["Window", "Show Window", "1 orders"]));
    j.run(6);
    assert_eq!(in_window(&mut j).0, ["301", "301", "301"]);
    let csv = b"Cust,Amount\r\n5,900\r\n6,901\r\n".to_vec();
    j.h.state_mut().start_import("in.csv".into(), csv);
    j.run(3);
    assert!(j.click("Data list"), "the Data list's menu");
    assert!(j.click("Use as field names"));
    assert!(j.click("Arrange by list"));
    assert!(j.click("Matching names"));
    let all = j.h.query_all_by_label("Import").map(|n| n.rect());
    let b = all.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    press(&mut j.h, b.center());
    j.run(4);
    assert!(j.app().error.is_none(), "{:?}", j.app().error);
    let all = ["301", "301", "301", "900", "901"];
    assert_eq!(amounts(&other), all);
    assert_eq!(in_window(&mut j).0, all);
    let a = j.h.state_mut();
    assert_eq!(a.found(a.on(table)).len(), 2, "the records added");
    assert!(!a.dirty && !a.foreign_pending());

    assert_eq!(std::fs::read(&main).unwrap(), own, "Main was written");
    j.finish();
}

/// Records that fail the other file's validation, or one open in that
/// file's window: the replacement is refused whole.
#[test]
fn a_bulk_replacement_is_validated_by_the_other_file() {
    let (mut j, main, other) = start("ext_bulk_valid", Some(orders_with_options()));
    let table = on_orders(&mut j, &main);
    let code = {
        let t = j.db().table(table).unwrap();
        t.field_by_name("Code").unwrap().id
    };
    let before = std::fs::read(&other).unwrap();
    for (text, ok) in [("long", false), ("abc", true)] {
        let with = engine::replace::ReplaceWith::Value(text.into());
        let done = j.h.state_mut().bulk_foreign(table, &[0, 1], true, |db| {
            let _ = engine::replace::replace_field_contents(db, table, &[0, 1], code, &with, true);
        });
        assert_eq!(done, ok, "{text}");
        assert_eq!(j.app().messages.is_empty(), ok, "{text}");
        assert_eq!(std::fs::read(&other).unwrap() == before, !ok, "{text}");
        assert!(!j.app().foreign_pending());
        j.h.state_mut().messages.clear();
    }
    assert_eq!(stored(&other, "Code"), ["abc", "abc", ""]);

    assert!(j.menu(&["Window", "Show Window", "1 orders"]));
    j.run(6);
    let a = window(&mut j, "orders");
    let d = a.doc.as_mut().unwrap();
    let t = d.db.tables[0].id;
    d.db.set_values(t, 1, &[(code, "own".into())]);
    (a.dirty, a.editing) = (true, Some((t, 1)));
    j.run(3);
    let before = std::fs::read(&other).unwrap();
    let app = j.h.state_mut();
    let done = app.bulk_foreign(table, &[0, 1], true, |_| panic!("the record is open"));
    assert!(!done);
    let alert = "already being modified in a different window";
    assert!(j.app().messages[0].1.contains(alert));
    assert_eq!(std::fs::read(&other).unwrap(), before);
    assert!(window(&mut j, "orders").commit(), "that edit goes on");
    j.run(4);
    assert_eq!(stored(&other, "Code"), ["abc", "own", ""]);
    j.finish();
}

/// Insert › File… into a container of the other file: pending until the
/// commit, dropped by Revert Record, written to that file alone.
#[test]
fn a_file_goes_into_another_files_container() {
    let (mut j, main, other) = start("ext_container", Some(orders_with_options()));
    let table = on_orders(&mut j, &main);
    put_field(&mut j, "Doc", 120.0);
    j.h.state_mut().flush();
    let (own, before) = (
        std::fs::read(&main).unwrap(),
        std::fs::read(&other).unwrap(),
    );
    let drop_file = |j: &mut J, data: &[u8]| {
        let shown = container::shown(&j.h.ctx);
        let (r, _) = shown.first().copied().expect("the container is drawn");
        j.h.hover_at(r.center());
        j.h.run_steps(1);
        let f = crate::ui_tests::Dropped("note.txt".into(), data.to_vec());
        j.h.input_mut().dropped_files.push(std::sync::Arc::new(f));
        j.h.run_steps(3);
        assert!(j.app().foreign_pending(), "{:?}", j.app().messages);
        assert_eq!(j.app().editing, Some((table, 0)));
        assert!(!j.app().dirty);
    };
    let holds = |j: &J| {
        let doc = j.db().table(table).unwrap().field_by_name("Doc").unwrap();
        !j.db().value(table, 0, doc.id).is_empty()
    };
    drop_file(&mut j, b"one");
    assert!(holds(&j));
    assert_eq!(std::fs::read(&other).unwrap(), before);
    j.h.state_mut().revert_record();
    j.run(3);
    assert!(!j.app().foreign_pending());
    assert!(!holds(&j), "the file stays after the revert");
    drop_file(&mut j, b"two");
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    j.run(2);
    let db = Database::load(&fmp12::File::open(&other).unwrap()).unwrap();
    let doc = db.tables[0].field_by_name("Doc").unwrap().id;
    match db.value(db.tables[0].id, 0, doc) {
        calc::Value::Container(c) => assert_eq!((&*c.name, &*c.data), ("note.txt", &b"two"[..])),
        v => panic!("{v:?}"),
    }
    assert_eq!(std::fs::read(&main).unwrap(), own, "Main was written");
    j.finish();
}

/// orders.fmp12 whose container Doc stores its files outside, in open or
/// (`secure`) encrypted storage.
fn orders_outside(secure: bool) -> Vec<u8> {
    use fmp12::save::{kv_raw, path_elem};
    let f = fmp12::File::from_bytes(orders_with_options()).unwrap();
    let db = Database::load(&f).unwrap();
    let t = &db.tables[0];
    let doc = t.field_by_name("Doc").unwrap();
    let mut o = doc.def.options.clone();
    let was = kv_raw(&[2], &o);
    o[10] |= if secure { 0x10 } else { 0x30 };
    let at = [path_elem(t.id), vec![3], vec![5], path_elem(doc.id)];
    let mut entries = fmp12::write::entries_to_rewrite(&f).unwrap();
    let mut mine = entries.iter_mut().filter(|e| e.path == at && e.item == was);
    mine.next().expect("Doc's options").item = kv_raw(&[2], &o);
    fmp12::write::build(&f.bytes()[..fmp12::SECTOR], &entries).unwrap()
}

/// Every file and folder under `dir`, with the files' bytes.
fn tree(dir: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        out.push((p.clone(), std::fs::read(&p).unwrap_or_default()));
        if p.is_dir() {
            out.extend(tree(&p));
        }
    }
    out.sort();
    out
}

/// What the containers Doc of the file at `path` hold, read from disk.
fn docs(path: &Path) -> Vec<String> {
    let mut db = Database::load(&fmp12::File::open(path).unwrap()).unwrap();
    db.read_external_containers(path.parent().unwrap());
    let t = &db.tables[0];
    let doc = t.field_by_name("Doc").unwrap().id;
    let text = |r| match db.value(t.id, r, doc) {
        calc::Value::Container(c) => String::from_utf8(c.data).unwrap(),
        _ => String::new(),
    };
    (0..t.records.len()).map(text).collect()
}

/// Files of the other file's containers kept outside it: written with it,
/// or, when it or one of them cannot be, the folder is as it was. A file
/// inserted after another of its name was deleted is not lost.
#[test]
fn containers_outside_another_file_are_written_with_it() {
    for secure in [false, true] {
        let name = format!("ext_outside_{secure}");
        let (mut j, main, other) = start(&name, Some(orders_outside(secure)));
        let table = on_orders(&mut j, &main);
        j.h.state_mut().flush();
        let dir = other.parent().unwrap().to_path_buf();
        let doc = {
            let t = j.db().table(table).unwrap();
            t.field_by_name("Doc").unwrap().id
        };
        let insert = |j: &mut J, files: &[(usize, &str, &str)]| {
            let done = j.h.state_mut().bulk_foreign(table, &[], true, |db| {
                for (r, name, data) in files {
                    db.insert_file(table, *r, doc, 1, name, data.as_bytes().to_vec());
                }
            });
            j.run(3);
            done
        };
        let two = [(0, "a.txt", "one"), (1, "b.txt", "two")];
        let before = tree(&dir);
        let tmp = other.with_file_name("orders.fmp12.basecraft-tmp");
        std::fs::create_dir(&tmp).unwrap();
        assert!(!insert(&mut j, &two));
        std::fs::remove_dir(&tmp).unwrap();
        assert_eq!(j.app().messages.len(), 1);
        j.h.state_mut().messages.clear();
        assert!(tree(&dir) == before, "{:?}", tree(&dir));
        assert!(!j.app().foreign_pending());

        assert!(insert(&mut j, &two), "{:?}", j.app().messages);
        assert_eq!(docs(&other), ["one", "two", ""]);
        let written = tree(&dir);
        // The second of two files cannot be written.
        if !secure {
            let b = written.iter().find(|x| x.0.ends_with("b.txt")).unwrap();
            let tmp = b.0.with_file_name("d.txt.basecraft-tmp");
            std::fs::create_dir(&tmp).unwrap();
            assert!(!insert(&mut j, &[(0, "c.txt", "3"), (2, "d.txt", "4")]));
            std::fs::remove_dir(&tmp).unwrap();
            j.h.state_mut().messages.clear();
            assert!(tree(&dir) == written, "{:?}", tree(&dir));
        }

        // The first record goes, its file stays on disk; both files are
        // opened again, and the same names and contents come back.
        assert!(j.h.state_mut().bulk_foreign(table, &[0], true, |db| {
            db.delete_records(table, &[0]);
        }));
        open(&mut j, &main);
        assert!(insert(&mut j, &[(1, "a.txt", "other")]));
        assert_eq!(docs(&other), ["two", "other"], "secure: {secure}");
        assert!(insert(&mut j, &[(0, "a.txt", "one")]));
        assert_eq!(docs(&other), ["one", "other"], "secure: {secure}");
        open(&mut j, &main);
        assert_eq!(docs(&other), ["one", "other"]);
        assert!(j.app().messages.is_empty(), "{:?}", j.app().messages);
        j.finish();
    }
}

/// Delete All refused by the disk: the found sets of every window of this
/// file, their current records too, are as before.
#[test]
fn a_refused_delete_all_keeps_every_windows_found_set() {
    let (mut j, main, other) = start("ext_bulk_windows", Some(orders(None)));
    on_orders(&mut j, &main);
    assert!(j.menu(&["Records", "Omit Record"]));
    assert!(j.menu(&["Window", "New Window"]));
    j.run(4);
    let state = |j: &mut J| {
        let a = j.h.state_mut();
        let o = a.occ().unwrap();
        let back = a.engine.as_ref().unwrap().windows.iter();
        let back: Vec<_> = back.map(|w| (w.found.to_vec(), w.current)).collect();
        (a.found(o).clone(), a.current.get(&o).copied(), back)
    };
    let was = state(&mut j);
    assert_eq!(was.0.len(), 2);
    assert!(was.2.iter().any(|w| w.0.len() == 2), "{was:?}");
    let before = std::fs::read(&other).unwrap();
    let tmp = other.with_file_name("orders.fmp12.basecraft-tmp");
    std::fs::create_dir(&tmp).unwrap();
    j.h.state_mut().delete_found_foreign();
    std::fs::remove_dir(&tmp).unwrap();
    assert_eq!(j.app().messages.len(), 1);
    assert_eq!(state(&mut j), was);
    assert_eq!(std::fs::read(&other).unwrap(), before);
    j.h.state_mut().messages.clear();
    j.h.state_mut().delete_found_foreign();
    j.run(3);
    assert_eq!(amounts(&other).len(), 1);
    assert!(state(&mut j).2.iter().all(|w| w.0.is_empty()));
    j.finish();
}

/// While a paused script has a transaction open, the user's bulk change
/// waits for its end, and goes when it is reverted.
#[test]
fn a_bulk_change_during_a_paused_transaction_waits_for_it() {
    const REVERT_TRANSACTION: u16 = 207;
    for revert in [false, true] {
        let name = format!("ext_bulk_paused_{revert}");
        let (mut j, main, other) = start(&name, Some(orders(None)));
        let table = on_orders(&mut j, &main);
        let before = std::fs::read(&other).unwrap();
        let mut pause = Step::new(id::PAUSE_RESUME);
        pause.params = StepParams::Pause(None);
        let mut steps = vec![
            Step::new(id::OPEN_TRANSACTION),
            add_one(&j, "Orders"),
            commit_step(),
            pause,
        ];
        if revert {
            steps.push(Step::new(REVERT_TRANSACTION));
        }
        steps.push(Step::new(id::COMMIT_TRANSACTION));
        perform(&mut j, steps);
        assert!(j.app().active.is_some(), "not paused");
        assert!(j.h.state_mut().bulk_foreign(table, &[2], true, |db| {
            db.delete_records(table, &[2]);
        }));
        assert!(j.h.state_mut().commit());
        assert!(std::fs::read(&other).unwrap() == before, "written too soon");
        j.h.state_mut().answer(script::Answer::Continue, 0.0);
        j.run(3);
        if revert {
            assert!(std::fs::read(&other).unwrap() == before);
            assert_eq!(total(&j), "404");
        } else {
            assert_eq!(amounts(&other), ["302", "502"]);
        }
        assert!(!j.app().foreign_pending());
        j.finish();
    }
}

/// Import « replace » from the menu, a record being edited: it is
/// committed first, and the found set is the one its script leaves.
#[test]
fn an_import_replaces_the_records_found_in_another_file() {
    let (mut j, main, other) = start("ext_import_replace", Some(orders(None)));
    let table = on_orders(&mut j, &main);
    let mut delete = Step::new(id::DELETE_RECORD);
    delete.params = StepParams::Records {
        dialog: false,
        count: None,
    };
    script_of(&mut j, vec![delete]);
    let app = j.h.state_mut();
    let layout = app.doc.as_ref().unwrap().layouts[app.layout].id;
    let on_commit = fmp12::triggers::Trigger {
        event: event::RECORD_COMMIT,
        script: 1,
        modes: fmp12::triggers::mode::BROWSE,
        parameter: None,
    };
    let d = app.doc.as_mut().unwrap();
    d.triggers.layouts.insert(layout, vec![on_commit]);
    // The second record is not in the found set.
    let app = j.h.state_mut();
    let o = app.on(table);
    app.found.insert(o, vec![0, 2]);
    edit(&mut j, "301", "999");
    let csv = b"Amount\r\n900\r\n901\r\n902\r\n".to_vec();
    j.h.state_mut().start_import("in.csv".into(), csv);
    j.run(3);
    assert!(j.click("Data list"), "the Data list's menu");
    assert!(j.click("Use as field names"));
    assert!(j.click("Arrange by list"));
    assert!(j.click("Matching names"));
    assert!(j.click("Add"), "the action");
    assert!(j.click("Replace"));
    let all = j.h.query_all_by_label("Import").map(|n| n.rect());
    let b = all.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    press(&mut j.h, b.center());
    j.run(4);
    // The script deleted the first record: the third one alone is replaced.
    assert_eq!(rows(&other), pairs(&[("2", "502"), ("1", "900")]));
    let a = j.h.state_mut();
    assert_eq!(*a.found(a.on(table)), [1]);
    assert!(!a.dirty && !a.foreign_pending());
    let said = &a.messages.last().expect("no summary").1;
    assert!(said.contains(" 1\n") && said.ends_with(" 2"), "{said}");
    j.finish();
}

/// A file that is read-only, held by another program, open in another
/// window, or that cannot be replaced: the commit says so, both files stay
/// as they were, and the record can be reverted or committed later.
#[test]
fn another_file_that_cannot_be_written_is_left_alone() {
    let (mut j, main, other) = start("ext_refuse", Some(orders(None)));
    on_orders(&mut j, &main);
    let (own, before) = (
        std::fs::read(&main).unwrap(),
        std::fs::read(&other).unwrap(),
    );
    let refused = |j: &mut J, why: &str| {
        assert!(!j.h.state_mut().commit(), "{why}: committed");
        j.run(3);
        let text = j.app().alert.clone().expect(why).0;
        assert!(text.contains("orders") && text.contains(why), "{text}");
        assert_eq!(std::fs::read(&other).unwrap(), before, "{why}");
        assert_eq!(std::fs::read(&main).unwrap(), own, "{why}");
    };
    let read_only = |on: bool| {
        let mut p = std::fs::metadata(&other).unwrap().permissions();
        p.set_readonly(on);
        std::fs::set_permissions(&other, p).unwrap();
    };
    read_only(true);
    edit(&mut j, "301", "999");
    refused(&mut j, "read-only");
    read_only(false);
    revert(&mut j);
    assert!(shows(&j, "301"));

    #[cfg(windows)]
    {
        let held = std::fs::File::open(&other).unwrap();
        edit(&mut j, "301", "999");
        refused(&mut j, "another program");
        drop(held);
        revert(&mut j);
    }

    // The temporary file cannot be written.
    let tmp = other.with_file_name("orders.fmp12.basecraft-tmp");
    std::fs::create_dir(&tmp).unwrap();
    edit(&mut j, "301", "999");
    refused(&mut j, "were not saved");
    std::fs::remove_dir(&tmp).unwrap();
    revert(&mut j);
    // A record that cannot be deleted stays.
    std::fs::create_dir(&tmp).unwrap();
    assert!(j.menu(&["Records", "Delete Record…"]));
    assert!(j.click("Delete"), "the confirmation");
    j.run(3);
    assert_eq!(j.app().messages.len(), 1);
    j.h.state_mut().messages.clear();
    std::fs::remove_dir(&tmp).unwrap();
    j.run(3);
    assert!(shows(&j, "301"));
    assert_eq!(std::fs::read(&other).unwrap(), before);

    edit(&mut j, "301", "999");
    j.h.state_mut().open_path(&other);
    j.run(4);
    let a = &mut j.h.state_mut().others[0];
    a.editing = Some((a.table().unwrap(), 0));
    j.run(2);
    refused(&mut j, "another window");
    // Closed there: the same record is now committed.
    j.h.state_mut().others.clear();
    j.h.state_mut().alert = None;
    j.run(3);
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    assert_eq!(amounts(&other), ["999", "502", "103"]);
    j.finish();
}

/// Another program sets the amount of record `r` of the file at `path`.
fn elsewhere(path: &Path, r: usize, value: &str) {
    std::thread::sleep(std::time::Duration::from_millis(30));
    let f = fmp12::File::open(path).unwrap();
    let mut db = Database::load(&f).unwrap();
    let t = db.tables[0].id;
    let amount = db.tables[0].field_by_name("Amount").unwrap().id;
    db.set_values(t, r, &[(amount, value.into())]);
    crate::external_ui::let_go_of_all();
    std::fs::write(path, db.save(&f).unwrap()).unwrap();
}

/// SCH-05 X34: another program reads a file in use here, and cannot write
/// it; BaseCraft can, from both windows, and lets go of it on closing.
#[test]
fn x34_a_file_in_use_is_locked() {
    use crate::external_ui::alone;
    let (mut j, main, other) = start("ext_lock", Some(orders(None)));
    on_orders(&mut j, &main);
    let locked = |why: &str| {
        assert!(alone(&other).is_err(), "{why}: not locked");
        #[cfg(windows)]
        assert!(
            std::fs::OpenOptions::new()
                .write(true)
                .open(&other)
                .is_err()
        );
        assert_eq!(rows(&other).len(), 3, "{why}: readable");
    };
    locked("shown");
    edit(&mut j, "301", "999");
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    j.run(3);
    assert_eq!(amounts(&other)[0], "999");
    locked("after a commit");

    let ctx = j.h.ctx.clone();
    // In a window of its own too: each of the two writes it.
    j.h.state_mut().open_path(&other);
    j.run(4);
    let a = &mut j.h.state_mut().others[0];
    let d = a.doc.as_mut().unwrap();
    let (t, f) = (d.db.tables[0].id, d.db.tables[0].field_by_name("Amount"));
    let f = f.unwrap().id;
    d.db.set_values(t, 1, &[(f, "502.5".into())]);
    a.dirty = true;
    a.save(&ctx);
    assert!(a.error.is_none() && a.alert.is_none(), "{:?}", a.error);
    j.run(4);
    assert_eq!(amounts(&other)[1], "502.5");
    j.h.state_mut().others.clear();
    j.run(4);
    locked("its window closed");

    j.h.state_mut().external = Default::default();
    assert!(alone(&other).is_ok(), "still locked");
    j.finish();
}

/// STO-05 §2.4.2: a file left open by a crash is checked before it is used.
/// Sound, it is used and written, then closed properly; damaged, it is not
/// opened, with FileMaker's alert. Nothing is written by the check.
#[test]
fn a_crashed_file_is_checked() {
    let mut b = orders(None);
    b[0x800] = 0;
    let (mut j, main, other) = start("ext_crashed", Some(b.clone()));
    on_orders(&mut j, &main);
    assert!(shows(&j, "301"));
    assert_eq!(std::fs::read(&other).unwrap(), b, "written by the check");
    let log = fmstore::recover::log_path(&other);
    let lines = std::fs::read(&log).unwrap().len();
    edit(&mut j, "301", "999");
    let done = j.h.state_mut().commit();
    assert_eq!(done, cfg!(windows), "{:?}", j.app().alert);
    if done {
        j.run(3);
        assert_eq!(amounts(&other)[0], "999");
        let now = std::fs::read(&other).unwrap();
        assert!(fmstore::session::Recovery::of(&now).is_none());
        assert_eq!(std::fs::read(&log).unwrap().len(), lines, "logged once");
    }
    j.finish();

    b[2 * 4096 + 4..2 * 4096 + 8].copy_from_slice(&9999u32.to_be_bytes());
    let (mut j, main, other) = start("ext_damaged", Some(b.clone()));
    open(&mut j, &main);
    j.run(4);
    let said = j
        .app()
        .messages
        .iter()
        .filter(|m| m.1.contains("orders.fmp12"));
    assert_eq!(said.count(), 1, "{:?}", j.app().messages);
    assert!(!shows(&j, "301"));
    assert_eq!(std::fs::read(&other).unwrap(), b);
    j.finish();
}

/// The other file changed on disk: read again when nothing is edited, not
/// written over when a record is.
#[test]
fn another_file_changed_on_disk_is_not_written_over() {
    let (mut j, main, other) = start("ext_disk", Some(orders(None)));
    on_orders(&mut j, &main);
    elsewhere(&other, 2, "104");
    j.run(3);
    assert_eq!(total(&j), "405", "not read again");

    edit(&mut j, "301", "999");
    elsewhere(&other, 2, "105");
    j.run(3);
    assert!(!j.h.state_mut().commit());
    j.run(2);
    assert_eq!(amounts(&other), ["301", "502", "105"]);
    revert(&mut j);
    assert_eq!(total(&j), "406", "not read again after the revert");
    edit(&mut j, "301", "999");
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    assert_eq!(amounts(&other), ["999", "502", "105"]);
    j.finish();
}

/// Set Field [ `to`::Amount ; `to`::Amount + 1 ].
fn add_one(j: &J, to: &str) -> Step {
    let db = j.db();
    let o = db.occurrences.iter().find(|o| o.name == to).unwrap().id;
    let amount = db.table_of(o).unwrap().field_by_name("Amount").unwrap().id;
    let names = script::text::Names { db, scripts: &[] };
    let mut set = Step::new(id::SET_FIELD);
    set.params = StepParams::SetField {
        field: Some(fmp12::scripts::FieldRef {
            to: o,
            field: amount,
            repetition: 1,
        }),
        value: Some(names.compile(&format!("{to}::Amount + 1")).unwrap()),
        repetition: None,
    };
    set
}

/// Script 1, of these steps.
fn script_of(j: &mut J, steps: Vec<Step>) {
    let e = j.h.state_mut().engine.as_mut().unwrap();
    e.scripts = vec![Script {
        id: 1,
        name: "S".into(),
        steps,
        ..Default::default()
    }];
}

fn perform(j: &mut J, steps: Vec<Step>) {
    script_of(j, steps);
    j.h.state_mut().start_run(move |e, h| e.start(h, 1, None));
    j.run(3);
}

/// SCR-23 P14: an output file that can't be created is the step's error
/// 800, here for the steps the application writes; Cancel in the save
/// dialog (the tests' has no answer) is 1.
#[test]
fn an_output_file_not_written_is_the_steps_error() {
    const SAVE_COPY: u16 = 37;
    const SAVE_EXCEL: u16 = 143;
    const SAVE_PDF: u16 = 144;
    let mut j = J::new();
    let dir = J::dir("ext_output");
    j.tmp.push(dir.clone());
    let main = dir.join("Main.fmp12");
    j.blank(&main);
    let step = |id, path: &str| {
        let mut s = Step::new(id);
        s.options = 0x80;
        let list = script::files::encode_path_list(&[path]);
        s.raw_params.kv.insert((vec![128], 130), list);
        s
    };
    for (id, ext) in [
        (SAVE_EXCEL, "xlsx"),
        (SAVE_PDF, "pdf"),
        (SAVE_COPY, "fmp12"),
    ] {
        let out = main.with_file_name(format!("out.{ext}"));
        for (path, code) in [("file:none/out", 800), ("file:out", 0)] {
            perform(&mut j, vec![step(id, &format!("{path}.{ext}"))]);
            let last = j.app().engine.as_ref().unwrap().last_error();
            assert_eq!(last, code, "{id} {path}");
            assert_eq!(out.exists(), code == 0, "{id} {path}");
            j.h.state_mut().error = None;
        }
    }
    perform(&mut j, vec![Step::new(SAVE_EXCEL)]);
    assert_eq!(j.app().engine.as_ref().unwrap().last_error(), 1);
}

/// Print without the print privilege: error 9 and the privilege message,
/// none with error capture on.
#[test]
fn print_without_the_privilege_says_so() {
    use fmp12::security::flag;
    let mut j = J::new();
    let dir = J::dir("ext_print");
    j.tmp.push(dir.clone());
    j.blank(&dir.join("Main.fmp12"));
    let b = fmp12::schema_edit::new_file("x").unwrap();
    let mut sec = Security::load(&fmp12::File::from_bytes(b).unwrap()).unwrap();
    let mut set = sec.sets[2].clone();
    set.set_flag(flag::PRINT, false);
    let set = sec.add_set(set);
    sec.add_account(Account::new("v", "test123", set));
    j.h.state_mut().doc.as_mut().unwrap().db.access = engine::Access {
        session: Some(sec.login("v", "test123").unwrap()),
        ..Default::default()
    };
    let mut capture = Step::new(id::SET_ERROR_CAPTURE);
    capture.params = StepParams::Switch(true);
    let print = Step::new(script_ui::PRINT);
    for (steps, shown) in [(vec![capture, print.clone()], false), (vec![print], true)] {
        perform(&mut j, steps);
        let alert = j.h.query_by_label(engine::DENIED_MESSAGE).is_some();
        assert_eq!(alert, shown);
        assert!(j.app().steps_ui.printed.is_none());
    }
    j.h.get_all_by_label("OK").last().unwrap().click();
    j.run(3);
    assert!(j.app().active.is_none());
    assert_eq!(j.app().engine.as_ref().unwrap().last_error(), 9);
    j.finish();
}

/// A script's Set Field on the other file's record, left uncommitted, is
/// saved when it ends; one that cannot be written gives its error.
#[test]
fn a_scripts_edit_reaches_the_other_file() {
    let (mut j, main, other) = start("ext_script", Some(orders(None)));
    on_orders(&mut j, &main);
    let set = add_one(&j, "Orders");
    let mut commit = Step::new(id::COMMIT);
    commit.params = StepParams::Commit {
        skip_validation: false,
        dialog: false,
        force: false,
    };
    perform(&mut j, vec![set.clone()]);
    assert_eq!(amounts(&other), ["302", "502", "103"]);
    let tmp = other.with_file_name("orders.fmp12.basecraft-tmp");
    std::fs::create_dir(&tmp).unwrap();
    perform(&mut j, vec![set, commit]);
    assert_eq!(j.app().engine.as_ref().unwrap().last_error(), 800);
    std::fs::remove_dir(&tmp).unwrap();
    assert_eq!(amounts(&other), ["302", "502", "103"]);
    revert(&mut j);
    assert_eq!(total(&j), "405");
    j.finish();
}

/// The other file has no automatic login: BaseCraft's login dialog for
/// it. Four refusals, or Cancel, leave the table without data (212); the
/// right password opens it, and the current file stays open throughout.
#[test]
fn another_file_asks_for_its_own_login() {
    let before = orders(Some(("clerk", false)));
    let (mut j, main, other) = start("ext_login", Some(before.clone()));
    open(&mut j, &main);
    let to = orders_to(&j);
    assert_eq!(
        j.app().security.login.as_ref().map(|l| l.name.as_str()),
        Some("orders")
    );
    assert!(j.db().table_of(to).is_none(), "data before the login");
    assert!(j.type_into("Account Name:", "clerk"));
    for _ in 0..4 {
        assert!(j.app().security.login.is_some());
        log_in(&mut j, "no");
    }
    j.run(3);
    assert!(j.app().security.login.is_none(), "a 5th attempt");
    assert!(j.db().table_of(to).unwrap().records.is_empty());
    assert_eq!(j.db().external_error(to), Some(212));

    open(&mut j, &main);
    assert!(j.click("Cancel"));
    j.run(3);
    assert_eq!(j.db().external_error(to), Some(212));
    assert!(j.app().security.login.is_none(), "asked again");

    open(&mut j, &main);
    assert!(j.type_into("Account Name:", "clerk"));
    log_in(&mut j, "test123");
    j.run(3);
    assert_eq!(j.app().doc.as_ref().unwrap().name, "main");
    assert_eq!(total(&j), "404");
    assert_eq!(std::fs::read(&other).unwrap(), before);
    j.finish();
}

/// The current session's account opens the other file when it is valid
/// there, with no second dialog; an account that must change its password
/// is refused (the change would write the other file).
#[test]
fn the_sessions_account_is_tried_on_the_other_file() {
    let (mut j, main, other) = start("ext_same", Some(orders(Some(("clerk", false)))));
    let f = fmp12::File::from_bytes(std::fs::read(&main).unwrap()).unwrap();
    std::fs::write(&main, protect(&f, "clerk", false)).unwrap();
    let login = |j: &mut J| {
        open(j, &main);
        assert!(j.type_into("Account Name:", "clerk"));
        log_in(j, "test123");
        j.run(4);
    };
    login(&mut j);
    assert!(j.app().security.login.is_none(), "a second dialog");
    assert_eq!(total(&j), "404");

    let before = orders(Some(("clerk", true)));
    crate::external_ui::let_go_of_all();
    std::fs::write(&other, &before).unwrap();
    login(&mut j);
    assert!(j.app().security.login.is_some());
    assert!(j.type_into("Account Name:", "clerk"));
    log_in(&mut j, "test123");
    let l = j.app().security.login.as_ref().unwrap();
    assert!(l.change.is_none() && l.error.is_some());
    assert!(j.click("Cancel"));
    j.run(2);
    assert_eq!(j.db().external_error(orders_to(&j)), Some(212));
    assert_eq!(std::fs::read(&other).unwrap(), before);
    j.finish();
}

/// Missing, damaged and encrypted files, one that shows this file back, and
/// one open in another window: no crash, no loop, and one alert at most.
#[test]
fn the_other_file_may_be_missing_encrypted_or_a_cycle() {
    let (mut j, main, other) = start("ext_edge", None);
    open(&mut j, &main);
    let to = orders_to(&j);
    let state = |j: &J| (j.db().external_error(to), j.app().messages.len());
    assert_eq!(state(&j), (Some(100), 1), "missing");
    assert!(j.app().messages[0].1.contains("orders"));
    j.run(5);
    assert_eq!(j.app().messages.len(), 1, "the alert comes back");
    assert_eq!(j.db().tables[0].records.len(), 1);

    std::fs::write(&other, b"not a database").unwrap();
    open(&mut j, &main);
    assert_eq!(state(&j), (Some(802), 1), "damaged");

    let mut f = fmp12::File::from_bytes(orders(None)).unwrap();
    f.set_encryption(Some(fmp12::new_encryption("test123", "", "id").unwrap()));
    let bytes = f.bytes().to_vec();
    std::fs::write(&other, f.to_disk(bytes).unwrap()).unwrap();
    open(&mut j, &main);
    assert_eq!(state(&j), (Some(802), 1), "encrypted");

    // The other file is itself a main file whose source is this one.
    let cycle = set_protection(main_file("file:main"), false);
    std::fs::write(&other, cycle).unwrap();
    open(&mut j, &main);
    assert_eq!(state(&j), (Some(201), 0), "cycle");
    assert_eq!(j.db().table_of(to).unwrap().records.len(), 1);

    // Open in another window at the same time.
    let before = orders(None);
    crate::external_ui::let_go_of_all();
    std::fs::write(&other, &before).unwrap();
    open(&mut j, &other);
    j.h.state_mut().open_path(&main);
    j.run(6);
    assert_eq!(j.app().others.len(), 1);
    let a = j.app();
    let app = std::iter::once(a)
        .chain(&a.others)
        .find(|a| a.doc.as_ref().is_some_and(|d| d.name == "main"))
        .unwrap();
    let db = &app.doc.as_ref().unwrap().db;
    assert_eq!(db.table_of(to).unwrap().records.len(), 3);
    j.finish();
}

/// Layout edits the file does not have yet (it cannot be written) stay
/// when the data source is edited, which attaches the other file again.
#[test]
fn editing_a_source_keeps_unsaved_layout_edits() {
    let (mut j, main, _) = start("ext_unsaved", Some(orders(None)));
    let read_only = |on: bool| {
        let mut p = std::fs::metadata(&main).unwrap().permissions();
        p.set_readonly(on);
        std::fs::set_permissions(&main, p).unwrap();
    };
    read_only(true);
    open(&mut j, &main);
    assert_eq!(total(&j), "404");
    let objects = |db: &Database| db.layouts.iter().map(|l| l.objects.len()).sum::<usize>();
    let before = objects(j.db());
    assert!(j.menu(&["View", "Layout Mode"]));
    assert!(j.click(tr("Field/Control tool")), "the Field tool");
    j.draw_at(300.0, 200.0);
    assert!(j.click("Id"), "Id in Specify Field");
    assert!(j.click("OK"), "Specify Field's OK");
    assert!(j.menu(&["View", "Browse Mode"]));
    j.click("Save");
    j.run(3);
    assert!(j.app().write_failed, "the file was written");
    let edited = objects(j.db());
    assert!(edited > before, "no field added");

    assert!(j.menu(&["File", "Manage", "External Data Sources…"]));
    assert!(j.click("orders"), "the source");
    assert!(j.click("Edit..."), "Edit...");
    let list = j.lowest_input().unwrap();
    j.type_at(list, "file:gone\nfile:orders");
    assert!(j.click("OK"), "the source editor's OK");
    assert!(j.click("OK"), "External Data Sources' OK");
    j.run(4);
    assert_eq!(total(&j), "404");
    let d = j.app().doc.as_ref().unwrap();
    assert_eq!(objects(&d.db), edited, "the layout edit is lost");
    let f = fmp12::File::from_bytes(saved_bytes(d, None).unwrap()).unwrap();
    assert_eq!(objects(&Database::load(&f).unwrap()), edited);
    read_only(false);
    j.finish();
}

/// Manage Database: a calculation on the other file's fields copied and
/// pasted keeps its formula, and a relationship to the other file made
/// after that paste is saved by OK.
#[test]
fn copy_paste_and_relate_to_another_files_table() {
    let _one = crate::fmclip::tests::ONE.lock();
    let (mut j, main, _) = start("ext_paste", Some(orders(None)));
    open(&mut j, &main);
    assert!(j.menu(&["File", "Manage", "Database…"]));
    assert!(j.click("Fields"), "the Fields tab");
    assert!(j.click("Total"), "the field Total");
    assert!(j.click("Copy"), "Copy");
    assert!(j.click("Paste"), "Paste");
    assert!(j.click("Relationships"), "the Relationships tab");
    assert!(j.press_label("occurrence Orders"), "the occurrence Orders");
    assert!(j.click("Duplicate"), "Duplicate");
    j.run(20);
    assert!(j.click("Add Relationship"), "Add Relationship");
    let tos: Vec<String> =
        j.h.query_all_by_role(Role::ComboBox)
            .filter_map(|n| n.accesskit_node().value())
            .collect();
    let (l, r) = (tos[tos.len() - 2].clone(), tos[tos.len() - 1].clone());
    assert!(j.pick(&r, "Orders 2"), "the right table");
    assert!(j.pick(&l, "main"), "the left table");
    assert!(j.press_label("Id"), "Id in Edit Relationship");
    assert!(j.press_label("Cust"), "the other file's Cust");
    assert!(j.click("Add"), "Add");
    assert!(j.click("OK"), "Edit Relationship's OK");
    assert!(j.click("OK"), "Manage Database's OK");
    j.run(3);
    assert!(j.app().manage_db.is_none(), "OK refused");

    let db = Database::load(&fmp12::File::open(&main).unwrap()).unwrap();
    assert_eq!(db.relationships.len(), 2);
    let t = &j.db().tables[0];
    let calcs: Vec<_> = t.fields.iter().filter(|f| f.calc.is_some()).collect();
    assert_eq!(calcs.len(), 2);
    assert_eq!(calcs[0].calc, calcs[1].calc, "the pasted formula");
    assert_eq!(j.db().value(t.id, 0, calcs[1].id).to_text(), "404");
    j.finish();
}

/// Save a Copy as XML and the design report name the other file's fields.
#[test]
fn xml_copy_and_design_report_name_another_files_fields() {
    let (mut j, main, _) = start("ext_xml", Some(orders(None)));
    open(&mut j, &main);
    let app = j.h.state_mut();
    let d = app.doc.as_ref().unwrap();
    let xml = script::xmlcopy::save_as_xml(&d.file, "main.fmp12", false, false, &[]).unwrap();
    assert!(xml.contains("Sum ( Orders::Amount )"), "{xml}");
    let mut step = fmp12::scripts::Step::new(fmp12::scripts::id::SET_VARIABLE);
    let names = script::text::Names {
        db: &d.db,
        scripts: &[],
    };
    step.params = fmp12::scripts::StepParams::SetVariable {
        name: "$x".into(),
        value: Some(names.compile("Max ( Orders::Amount )").unwrap()),
        repetition: None,
    };
    app.engine
        .as_mut()
        .unwrap()
        .scripts
        .push(fmp12::scripts::Script {
            id: 1,
            name: "S".into(),
            steps: vec![step],
            ..Default::default()
        });
    let dlg = crate::ddr::Dialog {
        files: app.listed_files(),
        include: [true; 7],
        xml: true,
        auto_open: false,
    };
    let files = app.ddr_report("R", &dlg, "24/12/2026", "10:00:00");
    let text = |b: &[u8]| match b.starts_with(&[0xFF, 0xFE]) {
        true => {
            let u: Vec<u16> = b[2..]
                .chunks(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&u)
        }
        false => String::from_utf8_lossy(b).into_owned(),
    };
    let all: String = files.iter().map(|(_, b)| text(b)).collect();
    assert!(all.contains("Orders::Amount"));
    assert!(!all.contains("Field Missing"), "a field shown as missing");
    j.finish();
}

/// Main with two other files, orders and more: `(j, main, orders, more)`.
fn start_two(
    name: &str,
) -> (
    J,
    std::path::PathBuf,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let (j, main, first) = start(name, Some(orders(None)));
    let b = main_with(&[("Orders", "file:orders"), ("More", "file:more")]);
    std::fs::write(&main, b).unwrap();
    let more = main.with_file_name("more.fmp12");
    std::fs::write(&more, orders(None)).unwrap();
    (j, main, first, more)
}

/// One other file read again leaves the commits made in the other one.
#[test]
fn a_file_read_again_keeps_the_commits_in_another() {
    let (mut j, main, first, more) = start_two("ext_two");
    on_orders(&mut j, &main);
    edit(&mut j, "301", "999");
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    assert_eq!(amounts(&first), ["999", "502", "103"]);
    // Read again once the cursor is in no field.
    if let Some(f) = j.h.ctx.memory(|m| m.focused()) {
        j.h.ctx.memory_mut(|m| m.surrender_focus(f));
    }
    elsewhere(&more, 2, "104");
    j.run(3);
    let db = j.db();
    let sum = db.eval_source(
        "Sum ( More::Amount )",
        db.tables[0].id,
        db.occurrences[0].id,
        Some(0),
    );
    assert_eq!(sum.to_text(), "405", "not read again");
    assert!(shows(&j, "999"), "{:?}", painted(&j));
    assert!(j.menu(&["Records", "New Record"]));
    j.run(3);
    let at = *j.content_inputs().last().unwrap();
    j.type_at(at, "9");
    j.h.key_press(egui::Key::Tab);
    j.run(2);
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    assert_eq!(amounts(&first), ["999", "502", "103", "9"]);
    assert_eq!(amounts(&more), ["301", "502", "104"]);
    j.finish();
}

/// Commit Transaction with two other files: neither is written when the
/// second is seen not to be writable; when its write itself fails, the
/// first is put back.
#[test]
fn a_transaction_checks_every_other_file_first() {
    let (mut j, main, first, more) = start_two("ext_both");
    open(&mut j, &main);
    let steps = vec![
        Step::new(id::OPEN_TRANSACTION),
        add_one(&j, "Orders"),
        add_one(&j, "More"),
        Step::new(id::COMMIT_TRANSACTION),
    ];
    let read_only = |on: bool| {
        let mut p = std::fs::metadata(&more).unwrap().permissions();
        p.set_readonly(on);
        std::fs::set_permissions(&more, p).unwrap();
    };
    let detail = |j: &mut J| {
        let names = script::text::Names {
            db: j.db(),
            scripts: &[],
        };
        let c = names.compile("Get ( LastErrorDetail )").unwrap();
        let mut set = Step::new(id::SET_VARIABLE);
        set.params = StepParams::SetVariable {
            name: "$$detail".into(),
            value: Some(c),
            repetition: None,
        };
        set
    };
    let mut told = steps.clone();
    told.push(detail(&mut j));
    let was = ["301", "502", "103"];
    read_only(true);
    perform(&mut j, told.clone());
    read_only(false);
    let said = |j: &J| j.global("$$detail").unwrap_or_default();
    assert!(said(&j).contains("“more” is read-only."), "{}", said(&j));
    assert_eq!(
        (amounts(&first), amounts(&more)),
        (
            was.map(String::from).to_vec(),
            was.map(String::from).to_vec()
        )
    );
    assert!(!j.app().foreign_pending());
    assert_eq!(total(&j), "404", "not reverted");

    let tmp = more.with_file_name("more.fmp12.basecraft-tmp");
    std::fs::create_dir(&tmp).unwrap();
    perform(&mut j, told);
    std::fs::remove_dir(&tmp).unwrap();
    assert!(said(&j).contains("“more”"), "{}", said(&j));
    assert!(!said(&j).contains("Already saved"), "{}", said(&j));
    assert_eq!(amounts(&first), was);
    assert_eq!(amounts(&more), was);
    assert_eq!(total(&j), "404", "as on disk");

    perform(&mut j, steps);
    assert_eq!(amounts(&first), ["302", "502", "103"]);
    assert_eq!(amounts(&more), ["302", "502", "103"]);
    j.finish();
}

/// A new record's serial on commit is written, though only the other
/// file's portal was typed into.
#[test]
fn a_new_records_serial_is_kept_when_only_the_portal_is_typed_into() {
    use fmstore::{fields, options::Options};
    let (mut j, main, other) = start("ext_serial", Some(orders(None)));
    let f = fmp12::File::open(&main).unwrap();
    let t = Database::load(&f).unwrap().tables[0].id;
    let mut b = f.bytes().to_vec();
    let mut spec = fields::NewField::standard(fields::DataType::Number);
    spec.options = Options::PLAIN
        .with_serial_on_commit(true)
        .with_serial_increment(1);
    spec.side.next_serial = Some("7".into());
    let who = fmstore::tables::Author {
        user: "u",
        account: "Admin",
    };
    fields::create_field(&mut b, t, "No", &spec, who, Default::default()).unwrap();
    std::fs::write(&main, b).unwrap();
    orders_portal(&mut j, &main);
    assert!(j.menu(&["Records", "New Record"]));
    j.run(3);
    assert!(!j.app().dirty && j.app().created.is_some());
    edit(&mut j, "301", "350");
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    j.run(3);
    assert_eq!(amounts(&other), ["350", "502", "103"]);
    let db = Database::load(&fmp12::File::open(&main).unwrap()).unwrap();
    let no = db.tables[0].field_by_name("No").unwrap();
    assert_eq!(db.value(t, 1, no.id).to_text(), "7");
    assert_eq!(no.def.serial_next, "8");
    // Revert Record takes back the new record and the portal's typing.
    assert!(j.menu(&["Records", "New Record"]));
    j.run(3);
    edit(&mut j, "350", "360");
    assert!(j.app().foreign_pending() && j.app().created.is_some());
    j.h.state_mut().revert_record();
    j.run(3);
    assert!(!j.app().foreign_pending() && j.app().created.is_none());
    assert_eq!(j.db().tables[0].records.len(), 2);
    assert!(shows(&j, "350"), "{:?}", painted(&j));
    assert_eq!(amounts(&other), ["350", "502", "103"]);
    j.finish();
}

/// External Data Sources commits what is being edited first: a source
/// edited is read again. It does not open over a refused commit, and a
/// source is not changed over a pending one.
#[test]
fn editing_a_source_commits_another_files_record_first() {
    let (mut j, main, other) = start("ext_source", Some(orders(None)));
    on_orders(&mut j, &main);
    edit(&mut j, "301", "999");
    let source = *j.db().external.keys().next().unwrap();
    let app = j.h.state_mut();
    assert!(app.set_data_source(source, "orders", "file:gone").is_err());
    assert!(app.delete_data_source(source).is_err());
    let held = other.with_file_name("orders.fmp12.basecraft-tmp");
    std::fs::create_dir(&held).unwrap();
    assert!(j.menu(&["File", "Manage", "External Data Sources…"]));
    j.run(2);
    assert!(!crate::sources_ui::is_open(&j.h.ctx) && j.app().alert.is_some());
    std::fs::remove_dir(&held).unwrap();
    j.h.state_mut().alert = None;
    j.run(2);
    assert!(j.app().foreign_pending());

    assert!(j.menu(&["File", "Manage", "External Data Sources…"]));
    assert_eq!(amounts(&other), ["999", "502", "103"]);
    assert!(j.click("orders"), "the source");
    assert!(j.click("Edit..."), "Edit...");
    let list = j.lowest_input().unwrap();
    j.type_at(list, "file:gone\nfile:orders");
    assert!(j.click("OK"), "the source editor's OK");
    assert!(j.click("OK"), "External Data Sources' OK");
    j.run(4);
    assert_eq!(total(&j), "1102");
    j.finish();
}

/// Delete Record deletes the record it was asked for, though the commit's
/// OnRecordCommit script deletes one before it.
#[test]
fn delete_record_follows_the_record_past_the_commits_script() {
    let (mut j, main, other) = start("ext_trigger", Some(orders(None)));
    let table = on_orders(&mut j, &main);
    let mut delete = Step::new(id::DELETE_RECORD);
    delete.params = StepParams::Records {
        dialog: false,
        count: None,
    };
    script_of(&mut j, vec![delete]);
    let app = j.h.state_mut();
    let layout = app.doc.as_ref().unwrap().layouts[app.layout].id;
    let on_commit = fmp12::triggers::Trigger {
        event: event::RECORD_COMMIT,
        script: 1,
        modes: fmp12::triggers::mode::BROWSE,
        parameter: None,
    };
    let d = app.doc.as_mut().unwrap();
    d.triggers.layouts.insert(layout, vec![on_commit]);
    edit(&mut j, "301", "999");
    // The script deletes the first record, shown; the second is asked for.
    j.h.state_mut().delete_foreign(table, 1);
    j.run(3);
    assert_eq!(amounts(&other), ["103"]);
    // The record asked for is the one the script deletes: no other goes.
    edit(&mut j, "103", "104");
    j.h.state_mut().delete_foreign(table, 0);
    j.run(3);
    assert!(amounts(&other).is_empty());
    j.finish();
}

/// The window of file `name`: the first one's, or another's.
fn window<'a>(j: &'a mut J, name: &str) -> &'a mut App {
    let main = j.h.state_mut();
    let is = |a: &App| a.doc.as_ref().is_some_and(|d| d.name == name);
    if is(main) {
        return main;
    }
    main.others.iter_mut().find(|a| is(a)).expect(name)
}

/// The amounts of the file orders as its own window has them, and its
/// found count.
fn in_window(j: &mut J) -> (Vec<String>, usize) {
    let a = window(j, "orders");
    let db = &a.doc.as_ref().unwrap().db;
    let t = &db.tables[0];
    let f = t.field_by_name("Amount").unwrap().id;
    let v = (0..t.records.len()).map(|r| db.value(t.id, r, f).to_text());
    let v = v.collect();
    let o = a.occ().unwrap();
    (v, a.found(o).len())
}

/// `src` evaluated by a script of the front file.
fn eval(j: &mut J, src: &str) -> String {
    let names = script::text::Names {
        db: j.db(),
        scripts: &[],
    };
    let c = names.compile(src).unwrap();
    let v = j.h.state_mut().with_host(|e, h| e.evaluate(h, &c));
    v.unwrap().unwrap().to_text().replace('\r', ",")
}

/// SCH-05 X20: the other file is opened hidden with this one; X23–X25:
/// its own window, shown, has the same records after each commit, and this
/// file has those its window commits.
#[test]
fn x20_x23_x24_x25_the_other_files_window_has_the_same_records() {
    let (mut j, main, other) = start("ext_x20", Some(orders(None)));
    open(&mut j, &main);
    assert_eq!(eval(&mut j, "DatabaseNames"), "main,orders", "X20");
    assert_eq!(eval(&mut j, "WindowNames"), "main", "X20: no window");
    on_orders(&mut j, &main);
    assert!(j.app().others.is_empty());
    assert!(j.menu(&["Window", "Show Window", "1 orders"]), "X20");
    j.run(6);
    assert_eq!(j.app().others.len(), 1);
    assert!(j.app().hidden_files().is_empty(), "listed while shown");
    assert_eq!(eval(&mut j, "DatabaseNames"), "main,orders");
    let want = |v: &[&str]| (v.iter().map(|s| s.to_string()).collect::<Vec<_>>(), v.len());
    assert_eq!(in_window(&mut j), want(&["301", "502", "103"]));

    let add = add_one(&j, "Orders");
    perform(&mut j, vec![add]);
    assert!(j.app().alert.is_none(), "{:?}", j.app().alert);
    assert_eq!(in_window(&mut j), want(&["302", "502", "103"]), "X23");
    assert_eq!(amounts(&other), ["302", "502", "103"], "X23 on disk");

    j.h.state_mut().new_record();
    let o = crate::Occ(orders_to(&j));
    assert_eq!(j.h.state_mut().found(o).len(), 4, "X24 here");
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    j.run(3);
    assert_eq!(in_window(&mut j), want(&["302", "502", "103", ""]), "X24");
    let id = j.db().table_of(o.0).unwrap().records[3].id;
    assert_eq!(id, 4, "X24 record ID");

    let t = j.app().table().unwrap();
    j.h.state_mut().delete_foreign(t, 3);
    j.run(3);
    assert!(j.app().messages.is_empty(), "{:?}", j.app().messages);
    assert_eq!(in_window(&mut j), want(&["302", "502", "103"]), "X25");
    assert_eq!(j.h.state_mut().found(o).len(), 3, "X25 here");

    // The other way round, several times: each window goes on from the
    // other's commit.
    for n in ["611", "612"] {
        let a = window(&mut j, "orders");
        let d = a.doc.as_mut().unwrap();
        let t = d.db.tables[0].id;
        let f = d.db.tables[0].field_by_name("Amount").unwrap().id;
        d.db.set_values(t, 1, &[(f, n.into())]);
        (a.dirty, a.editing) = (true, Some((t, 1)));
        j.run(3);
        assert_ne!(amounts(&other)[1], n, "written before the commit");
        assert!(window(&mut j, "orders").commit());
        j.run(4);
        assert_eq!(amounts(&other)[1], n);
        let t = j.db().table_of(o.0).unwrap();
        assert_eq!(t.records[1].values[&f], n, "not seen here");
        let add = add_one(&j, "Orders");
        perform(&mut j, vec![add]);
        assert!(j.app().alert.is_none(), "{:?}", j.app().alert);
        assert_eq!(in_window(&mut j).0, amounts(&other));
    }
    // The last record is the current one since the deletion.
    assert_eq!(amounts(&other), ["302", "612", "105"]);
    // A record made there joins the found set here.
    let a = window(&mut j, "orders");
    a.new_record();
    assert!(a.commit());
    j.run(4);
    assert_eq!(j.h.state_mut().found(o).len(), 4);
    assert_eq!(amounts(&other).len(), 4);
    j.finish();
}

/// SCH-05 X21, X22: a script's Set Field leaves the record open, and Revert
/// Record gives the old value back, the other file unchanged.
#[test]
fn x21_x22_an_uncommitted_change_reverts() {
    let (mut j, main, other) = start("ext_x21", Some(orders(None)));
    on_orders(&mut j, &main);
    let before = std::fs::read(&other).unwrap();
    let var = |j: &J, name: &str, src: &str| {
        let names = script::text::Names {
            db: j.db(),
            scripts: &[],
        };
        let mut s = Step::new(id::SET_VARIABLE);
        s.params = StepParams::SetVariable {
            name: name.into(),
            value: Some(names.compile(src).unwrap()),
            repetition: None,
        };
        s
    };
    let state = "Get ( RecordOpenState ) & \"/\" & Orders::Amount & \"/\" & Get ( LastError )";
    let mut revert = Step::new(id::REVERT_RECORD);
    revert.params = StepParams::Records {
        dialog: false,
        count: None,
    };
    let steps = vec![
        add_one(&j, "Orders"),
        var(&j, "$$set", state),
        revert,
        var(&j, "$$back", state),
    ];
    perform(&mut j, steps);
    assert_eq!(j.global("$$set").as_deref(), Some("2/302/0"), "X21");
    assert_eq!(j.global("$$back").as_deref(), Some("0/301/0"), "X22");
    assert_eq!(std::fs::read(&other).unwrap(), before);
    j.finish();
}

/// Both windows edit at once: neither writes over the other's commit.
#[test]
fn two_windows_never_write_over_each_other() {
    let (mut j, main, other) = start("ext_both_windows", Some(orders(None)));
    on_orders(&mut j, &main);
    j.h.state_mut().show_window("orders");
    j.run(4);
    let set = |j: &mut J, r: usize, v: &str| {
        let a = window(j, "orders");
        let d = a.doc.as_mut().unwrap();
        let t = d.db.tables[0].id;
        let f = d.db.tables[0].field_by_name("Amount").unwrap().id;
        d.db.set_values(t, r, &[(f, v.into())]);
        (a.dirty, a.editing) = (true, Some((t, r)));
        j.run(3);
    };
    // Here, by the database: that window is drawn over this one.
    let here = |j: &mut J, v: &str| {
        let a = j.h.state_mut();
        let t = a.table().unwrap();
        let d = a.doc.as_mut().unwrap();
        let f = d.db.table(t).unwrap().field_by_name("Amount").unwrap().id;
        d.db.set_values(t, 0, &[(f, v.into())]);
        a.editing = Some((t, 0));
        j.run(3);
        assert!(j.app().foreign_pending());
    };
    // A record open there: the commit here waits, then what is committed
    // there is kept.
    here(&mut j, "999");
    set(&mut j, 2, "777");
    assert!(!j.h.state_mut().commit());
    let text = j.app().alert.clone().unwrap().0;
    assert!(text.contains("another window"), "{text}");
    j.h.state_mut().alert = None;
    assert!(window(&mut j, "orders").commit());
    j.run(4);
    assert_eq!(amounts(&other), ["301", "502", "777"]);
    assert!(!j.h.state_mut().commit(), "written over 777");
    j.run(3);
    assert_eq!(amounts(&other), ["301", "502", "777"]);
    revert(&mut j);
    assert!(shows(&j, "301"), "{:?}", painted(&j));
    here(&mut j, "998");
    assert!(j.h.state_mut().commit(), "{:?}", j.app().alert);
    j.run(3);
    assert_eq!(amounts(&other), ["998", "502", "777"]);
    // And that window goes on from it.
    set(&mut j, 1, "555");
    assert!(window(&mut j, "orders").commit());
    j.run(4);
    assert_eq!(amounts(&other), ["998", "555", "777"]);
    j.finish();
}

/// Main with a layout on the other file's Amount, saved, closed.
fn on_orders_saved(j: &mut J, main: &Path) {
    on_orders(j, main);
    j.h.state_mut().flush();
    j.h.state_mut().close_now();
    j.run(2);
}

/// What X26–X28 say of the layout on a file that is not open.
fn no_file(j: &mut J, case: &str) {
    assert!(shows(j, "<File Missing>"), "{case}: {:?}", painted(j));
    assert!(shows(j, "0 / 0"), "{case}: {:?}", painted(j));
    let on = |j: &J, name: &str| {
        let n = j.h.query_all_by_label(name).next().unwrap();
        !n.accesskit_node().is_disabled()
    };
    assert!(!on(j, "New Record"), "{case}");
    assert!(!on(j, "Delete Record"), "{case}");
    assert!(!on(j, "Sort"), "{case}");
    assert!(on(j, "Show All"), "{case}");
    assert!(j.app().hidden_files().is_empty(), "{case}");
    assert_eq!(eval(j, "DatabaseNames"), "main", "{case}");
    assert_eq!(eval(j, "Get ( FoundCount )"), "0", "{case}");
    let mut go = Step::new(id::GO_TO_RECORD);
    go.params = StepParams::GoToRecord {
        dest: fmp12::scripts::RecordDest::First,
        exit_after_last: false,
        dialog: false,
    };
    perform(j, vec![go]);
    let e = j.app().engine.as_ref().unwrap().last_error();
    assert_eq!(e, 101, "X27 {case}");
    j.h.state_mut().error = None;
    // Orders::Amount as the file has it: no field name is known here.
    let to = orders_to(j);
    let l = &j.app().doc.as_ref().unwrap().layouts[j.app().layout];
    let f = l.objects.iter().find_map(|o| o.field).unwrap().1 as u32;
    let mut c = {
        let mut db = j.db().clone();
        db.closed.clear();
        let mut t = Database::load(&fmp12::File::from_bytes(orders(None)).unwrap()).unwrap();
        let base = db
            .occurrences
            .iter()
            .find(|o| o.id == to)
            .unwrap()
            .base_table;
        t.tables[0].id = base;
        db.tables.push(t.tables.remove(0));
        assert!(db.table(base).unwrap().field(f).is_some());
        let names = script::text::Names {
            db: &db,
            scripts: &[],
        };
        Some(names.compile("Orders::Amount").unwrap())
    };
    let c = c.take().unwrap();
    let v = j.h.state_mut().with_host(|e, h| e.evaluate(h, &c)).unwrap();
    assert_eq!(v.map(|v| v.to_text()), Ok(String::new()), "X27 {case}");
}

/// SCH-05 X26, X27: the other file missing: the alert, the dialog to find
/// it, cancelled; then the same found through the dialog.
#[test]
fn x26_x27_a_missing_file() {
    use crate::value_lists_ui::OPEN_FILE;
    let (mut j, main, other) = start("ext_x26", Some(orders(None)));
    on_orders_saved(&mut j, &main);
    let moved = other.with_file_name("moved.fmp12");
    std::fs::rename(&other, &moved).unwrap();
    open(&mut j, &main);
    let said = j.app().messages.clone();
    let text = "The file “orders.fmp12” could not be opened. (Not found)";
    assert_eq!(said, [(String::new(), text.to_string())], "X26");
    // The dialog waits for the alert's OK.
    OPEN_FILE.with(|p| *p.borrow_mut() = Some(moved.clone()));
    j.run(2);
    assert!(OPEN_FILE.with(|p| p.borrow().is_some()), "before the OK");
    OPEN_FILE.with(|p| *p.borrow_mut() = None);
    assert!(j.click("OK"));
    j.run(4);
    assert!(j.app().messages.is_empty(), "asked again");
    no_file(&mut j, "missing");

    open(&mut j, &main);
    OPEN_FILE.with(|p| *p.borrow_mut() = Some(moved.clone()));
    assert!(j.click("OK"));
    j.run(4);
    assert!(OPEN_FILE.with(|p| p.borrow().is_none()), "no dialog");
    assert!(shows(&j, "301"), "{:?}", painted(&j));
    assert_eq!(eval(&mut j, "DatabaseNames"), "main,moved");
    j.finish();
}

/// SCH-05 X28: the login refused: no alert, no second dialog, the same
/// state; logged in, its window opens without another login.
#[test]
fn x28_a_login_cancelled() {
    let (mut j, main, other) = start("ext_x28", Some(orders(None)));
    on_orders_saved(&mut j, &main);
    std::fs::write(&other, orders(Some(("clerk", false)))).unwrap();
    open(&mut j, &main);
    assert!(j.app().security.login.is_some());
    assert!(j.click("Cancel"));
    j.run(4);
    assert!(j.app().messages.is_empty() && j.app().alert.is_none());
    no_file(&mut j, "login cancelled");
    assert!(j.app().security.login.is_none(), "asked again");

    open(&mut j, &main);
    assert!(j.type_into("Account Name:", "clerk"));
    log_in(&mut j, "test123");
    j.run(3);
    assert!(shows(&j, "301"), "{:?}", painted(&j));
    assert!(j.menu(&["Window", "Show Window", "1 orders"]));
    j.run(4);
    let a = window(&mut j, "orders");
    assert!(a.security.login.is_none(), "a second login");
    let s = a.doc.as_ref().unwrap().db.session().unwrap();
    assert_eq!(s.account_name(), "clerk");
    j.finish();
}

/// Main with a second record, Id 3: no order.
fn with_client_3(main: &Path) {
    let f = fmp12::File::open(main).unwrap();
    let mut db = Database::load(&f).unwrap();
    let t = db.tables[0].id;
    let id = db.tables[0].field_by_name("Id").unwrap().id;
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(id, "3".into())]);
    std::fs::write(main, db.save(&f).unwrap()).unwrap();
}

/// Set Field [ Orders::Amount ; `value` ].
fn set_amount(j: &J, value: &str) -> Step {
    let mut s = add_one(j, "Orders");
    let names = script::text::Names {
        db: j.db(),
        scripts: &[],
    };
    if let StepParams::SetField { value: v, .. } = &mut s.params {
        *v = Some(names.compile(value).unwrap());
    }
    s
}

/// Set Variable [ `name` ; `src` ].
fn var(j: &J, name: &str, src: &str) -> Step {
    let names = script::text::Names {
        db: j.db(),
        scripts: &[],
    };
    let mut s = Step::new(id::SET_VARIABLE);
    s.params = StepParams::SetVariable {
        name: name.into(),
        value: Some(names.compile(src).unwrap()),
        repetition: None,
    };
    s
}

fn records(id: u16) -> Step {
    let mut s = Step::new(id);
    s.params = StepParams::Records {
        dialog: false,
        count: None,
    };
    s
}

fn commit_step() -> Step {
    let mut s = Step::new(id::COMMIT);
    s.params = StepParams::Commit {
        skip_validation: false,
        dialog: false,
        force: false,
    };
    s
}

fn go(dest: fmp12::scripts::RecordDest) -> Step {
    let mut s = Step::new(id::GO_TO_RECORD);
    s.params = StepParams::GoToRecord {
        dest,
        exit_after_last: false,
        dialog: false,
    };
    s
}

/// The last error, the records of Orders (SQL), those related, and Main's
/// record's open state.
const STATE: &str = "Get ( LastError ) & \"/\" & ExecuteSQL ( \"SELECT COUNT(*) FROM Orders\" ; \"\" ; \"\" ) & \"/\" & Count ( Orders::Cust ) & \"/\" & Get ( RecordOpenState )";

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(c, a)| (c.to_string(), a.to_string()))
        .collect()
}

/// SCH-05 X30, X32: Set Field through the relationship changes the first
/// related record of the other file; with none it makes one, counted before
/// the commit, which a revert takes away; Main's record is never open.
#[test]
fn x30_x32_set_field_through_the_relationship() {
    let (mut j, main, other) = start("ext_x30", Some(orders(None)));
    with_client_3(&main);
    open(&mut j, &main);
    let steps = vec![
        set_amount(&j, "55"),
        var(&j, "$$set", STATE),
        commit_step(),
        var(&j, "$$done", STATE),
    ];
    perform(&mut j, steps);
    assert_eq!(j.global("$$set").as_deref(), Some("0/3/2/0"), "X30");
    assert_eq!(j.global("$$done").as_deref(), Some("0/3/2/0"), "X30");
    let mut want = pairs(&[("1", "55"), ("2", "502"), ("1", "103")]);
    assert_eq!(rows(&other), want, "X30");

    let before = std::fs::read(&other).unwrap();
    let steps = vec![
        go(fmp12::scripts::RecordDest::Last),
        var(&j, "$$none", STATE),
        set_amount(&j, "76"),
        var(&j, "$$made", STATE),
        records(id::REVERT_RECORD),
        var(&j, "$$back", STATE),
    ];
    perform(&mut j, steps);
    assert_eq!(j.global("$$none").as_deref(), Some("0/3/0/0"));
    assert_eq!(j.global("$$made").as_deref(), Some("0/4/1/0"), "X32");
    assert_eq!(j.global("$$back").as_deref(), Some("0/3/0/0"), "reverted");
    assert_eq!(std::fs::read(&other).unwrap(), before, "written");

    let steps = vec![
        go(fmp12::scripts::RecordDest::Last),
        set_amount(&j, "77"),
        var(&j, "$$made", STATE),
        commit_step(),
        var(&j, "$$done", STATE),
    ];
    perform(&mut j, steps);
    assert_eq!(j.global("$$made").as_deref(), Some("0/4/1/0"), "X32");
    assert_eq!(j.global("$$done").as_deref(), Some("0/4/1/0"), "X32");
    want.extend(pairs(&[("3", "77")]));
    assert_eq!(rows(&other), want, "X32");
    j.finish();
}

/// SCH-05 X31: deleting a record deletes those of the other file its
/// relationship says to, by script and by the menu; when that file cannot
/// be written nothing goes, there or here; a transaction reverted gives
/// both back.
#[test]
fn x31_cascade_delete_into_the_other_file() {
    let (mut j, main, other) = start("ext_x31", Some(orders(None)));
    with_client_3(&main);
    let (was, was_other) = (std::fs::read(&main).unwrap(), rows(&other));
    let clients = |path: &Path| {
        let db = Database::load(&fmp12::File::open(path).unwrap()).unwrap();
        db.tables[0].records.len()
    };
    let tmp = other.with_file_name("orders.fmp12.basecraft-tmp");
    for menu in [false, true] {
        std::fs::write(&main, &was).unwrap();
        std::fs::write(&other, orders(None)).unwrap();
        open(&mut j, &main);
        let delete = |j: &mut J| {
            if menu {
                assert!(j.menu(&["Records", "Delete Record…"]));
                assert!(j.click("Delete"), "the confirmation");
                j.run(3);
            } else {
                let steps = vec![records(id::DELETE_RECORD), var(j, "$$gone", STATE)];
                perform(j, steps);
            }
        };
        std::fs::create_dir(&tmp).unwrap();
        delete(&mut j);
        std::fs::remove_dir(&tmp).unwrap();
        if menu {
            let alert = j.app().alert.clone().expect("no alert").0;
            assert!(alert.contains("were not saved"), "{alert}");
            j.h.state_mut().alert = None;
            j.run(2);
        } else {
            assert_eq!(j.global("$$gone").as_deref(), Some("800/3/2/0"));
        }
        assert_eq!(j.db().tables[0].records.len(), 2, "menu {menu}");
        assert_eq!(total(&j), "404", "menu {menu}");
        assert!(!j.app().foreign_pending());
        assert_eq!(rows(&other), was_other, "menu {menu}");

        if !menu {
            let steps = vec![
                Step::new(id::OPEN_TRANSACTION),
                records(id::DELETE_RECORD),
                var(&j, "$$in", STATE),
                Step::new(207),
                Step::new(id::COMMIT_TRANSACTION),
            ];
            perform(&mut j, steps);
            assert_eq!(j.global("$$in").as_deref(), Some("0/1/0/0"));
            assert_eq!(j.db().tables[0].records.len(), 2);
            assert_eq!(rows(&other), was_other, "transaction reverted");
            // The found set's place is the script's, not reverted.
            perform(&mut j, vec![go(fmp12::scripts::RecordDest::First)]);
        }

        delete(&mut j);
        assert!(j.app().alert.is_none(), "{:?}", j.app().alert);
        if !menu {
            assert_eq!(j.global("$$gone").as_deref(), Some("0/1/0/0"), "X31");
        }
        assert_eq!(rows(&other), pairs(&[("2", "502")]), "X31, menu {menu}");
        j.h.state_mut().flush();
        assert_eq!(clients(&main), 1, "menu {menu}");
        j.h.state_mut().close_now();
        j.run(2);
    }
    j.finish();
}

/// The file orders opened alone, its field Amount put on its layout.
fn orders_layout(j: &mut J, other: &Path) {
    open(j, other);
    assert!(j.menu(&["View", "Layout Mode"]));
    assert!(j.click(tr("Field/Control tool")), "the Field tool");
    j.draw_at(300.0, 60.0);
    assert!(j.click("Amount"), "Amount in Specify Field");
    assert!(j.click("OK"), "Specify Field's OK");
    assert!(j.menu(&["View", "Browse Mode"]));
    j.click("Save");
    j.run(3);
    assert!(shows(j, "301"), "{:?}", painted(j));
    j.h.state_mut().flush();
}

/// The box holding `text` drawn last: the front file's.
fn front_box(j: &J, text: &str) -> egui::Pos2 {
    let n =
        j.h.query_all_by_role(Role::TextInput)
            .chain(j.h.query_all_by_role(Role::MultilineTextInput));
    let n = n.filter(|n| n.accesskit_node().value().as_deref() == Some(text));
    let n = n.collect::<Vec<_>>().pop();
    n.unwrap_or_else(|| panic!("no box with {text}: {:?}", painted(j)))
        .rect()
        .center()
}

/// SCH-05 X33: the record typed into in the window of file `first` cannot
/// be typed into in the window of `second`, drawn over it: the alert, the
/// text not taken, a script's Set Field 301. It can once it is reverted, or
/// committed, in the first.
fn one_window_at_a_time(j: &mut J, first: &str, second: &str, other: &Path) {
    let alert = "already being modified in a different window";
    let told = |a: &App| a.messages.iter().any(|m| m.1.contains(alert));
    let refused = |j: &mut J, shown: &str| {
        let before = std::fs::read(other).unwrap();
        let at = front_box(j, shown);
        j.type_at(at, "888");
        let a = window(j, second);
        assert!(told(a), "no alert in {second}");
        assert!(a.editing.is_none() && !a.dirty && !a.foreign_pending());
        j.run(3);
        assert!(j.click("OK"), "the alert's OK");
        j.run(2);
        assert!(!shows(j, "888"), "{:?}", painted(j));
        assert!(window(j, first).editing.is_some(), "the edit goes on");
        // A script of that file.
        let a = window(j, second);
        let d = a.doc.as_ref().unwrap();
        let o = a.occ().unwrap().0;
        let field =
            d.db.table_of(o)
                .unwrap()
                .field_by_name("Amount")
                .unwrap()
                .id;
        let names = script::text::Names {
            db: &d.db,
            scripts: &[],
        };
        let mut set = Step::new(id::SET_FIELD);
        set.params = StepParams::SetField {
            field: Some(fmp12::scripts::FieldRef {
                to: o,
                field,
                repetition: 1,
            }),
            value: Some(names.compile("889").unwrap()),
            repetition: None,
        };
        a.start_run(move |e, h| e.start_step(h, &set));
        assert_eq!(a.engine.as_ref().unwrap().last_error(), 301);
        assert!(!a.foreign_pending() && !a.dirty);
        a.error = None;
        j.run(3);
        window(j, second).messages.clear();
        assert_eq!(std::fs::read(other).unwrap(), before, "written");
    };
    refused(j, "301");
    window(j, first).revert_record();
    j.run(3);
    let at = front_box(j, "301");
    j.type_at(at, "311");
    assert!(!told(window(j, second)), "after the revert");
    assert!(window(j, second).commit());
    j.run(4);
    assert_eq!(amounts(other), ["311", "502", "103"]);

    // Open there again, as typing leaves it, then committed.
    let a = window(j, first);
    let (t, r) = (a.table().unwrap(), a.current_record().unwrap());
    let d = a.doc.as_mut().unwrap();
    let f = d.db.table(t).unwrap().field_by_name("Amount").unwrap().id;
    d.db.set_values(t, r, &[(f, "312".into())]);
    a.dirty |= fmp12::graph::external_source(t).is_none();
    a.editing = Some((t, r));
    j.run(2);
    refused(j, "311");
    assert!(window(j, first).commit());
    j.run(4);
    assert_eq!(amounts(other), ["312", "502", "103"]);
    let at = front_box(j, "312");
    j.type_at(at, "313");
    assert!(!told(window(j, second)), "after the commit");
    assert!(window(j, second).commit());
    j.run(4);
    assert_eq!(amounts(other), ["313", "502", "103"]);
}

#[test]
fn x33_a_record_open_here_is_refused_in_the_other_files_window() {
    let (mut j, main, other) = start("ext_x33", Some(orders(None)));
    orders_layout(&mut j, &other);
    on_orders(&mut j, &main);
    let at = box_of(&j, "301");
    j.type_at(at, "999");
    assert!(j.app().foreign_pending());
    j.h.state_mut().show_window("orders");
    j.run(4);
    assert!(j.app().foreign_pending(), "committed by Show Window");
    one_window_at_a_time(&mut j, "main", "orders", &other);
    j.finish();
}

#[test]
fn x33_a_record_open_in_the_other_files_window_is_refused_here() {
    let (mut j, main, other) = start("ext_x33b", Some(orders(None)));
    on_orders_saved(&mut j, &main);
    orders_layout(&mut j, &other);
    let at = box_of(&j, "301");
    j.type_at(at, "999");
    assert!(j.app().editing.is_some());
    j.h.state_mut().open_path(&main);
    j.run(6);
    assert!(j.app().editing.is_some(), "committed by the opening");
    one_window_at_a_time(&mut j, "orders", "main", &other);
    j.finish();
}

/// A portal row of the other file open in that file's window: the row typed
/// into is refused, another row's change stays. A record just made here is
/// not taken for one there with the same record id.
#[test]
fn x33_a_portal_row_open_in_the_other_files_window() {
    let (mut j, main, other) = start("ext_x33c", Some(orders(None)));
    orders_portal(&mut j, &main);
    j.h.state_mut().flush();
    j.h.state_mut().close_now();
    j.run(2);
    orders_layout(&mut j, &other);
    let at = box_of(&j, "301");
    j.type_at(at, "999");
    j.h.state_mut().open_path(&main);
    j.run(6);
    let at = front_box(&j, "103");
    j.type_at(at, "104");
    assert!(window(&mut j, "main").messages.is_empty());
    let at = front_box(&j, "301");
    j.type_at(at, "888");
    let a = window(&mut j, "main");
    assert_eq!(a.messages.len(), 1);
    assert!(
        a.foreign_pending() && a.editing.is_some(),
        "row 103 reverted"
    );
    j.run(3);
    assert!(j.click("OK"));
    j.run(2);
    assert_eq!(amounts(&other), ["301", "502", "103"]);
    window(&mut j, "orders").revert_record();
    j.run(3);
    // That window wrote its file meanwhile: this one reads it again before
    // it edits the row.
    window(&mut j, "main").revert_record();
    j.run(4);
    let at = front_box(&j, "301");
    j.type_at(at, "888");
    let ok = window(&mut j, "main").commit();
    assert!(ok, "{:?}", window(&mut j, "main").alert);
    j.run(4);
    assert_eq!(amounts(&other), ["888", "502", "103"]);
    // Record 4 made in both, committed in neither.
    window(&mut j, "orders").new_record();
    j.run(2);
    let a = window(&mut j, "main");
    let (here, to) = {
        let o = &a.doc.as_ref().unwrap().db.occurrences;
        (o[0].id, o.iter().find(|o| o.source() != 0).unwrap().id)
    };
    let db = &mut a.doc.as_mut().unwrap().db;
    let r = db.new_related_record(here, 0, to, true).unwrap();
    let t = db.table_of(to).unwrap().id;
    j.run(2);
    assert!(!window(&mut j, "main").open_elsewhere(t, r));
    j.finish();
}

/// `b` with « Exiger les privilèges d'accès intégral… » on or off (SCH-05
/// §2.9). BaseCraft itself never writes it: a new file has it on.
fn set_protection(mut b: Vec<u8>, on: bool) -> Vec<u8> {
    let key = [0x17, 0x04, 0x01, 0xF0].map(|k| vec![k]).to_vec();
    let value = on.then(|| vec![0, 0, 0, 1]);
    let change = [(fmstore::tree::ItemKey::value(key), value)].into();
    fmstore::update::apply(&mut b, &change, Default::default()).unwrap();
    assert_eq!(fmstore::fileaccess::is_protected(&b), on);
    b
}

fn require_full_access(b: Vec<u8>) -> Vec<u8> {
    set_protection(b, true)
}

/// `b` with Admin (full access) and clerk (read-only), password test123,
/// and no automatic login.
fn with_limited_clerk(b: Vec<u8>) -> Vec<u8> {
    let f = fmp12::File::from_bytes(b).unwrap();
    let f = f.replaced(protect(&f, "boss", false)).unwrap();
    let s = Security::load(&f).unwrap();
    let boss = s.login("boss", "test123").unwrap();
    let mut new = s.clone();
    let limited = s.sets.iter().find(|s| !s.full_access()).unwrap().id;
    new.add_account(Account::new("clerk", "test123", limited));
    fmp12::security::save(&f, &boss, &new).unwrap()
}

fn asked(j: &J) -> bool {
    j.app().external.question.is_some()
}

fn log_in_as(j: &mut J, account: &str) {
    assert!(j.type_into("Account Name:", account));
    log_in(j, "test123");
    j.run(4);
}

/// SCH-05 X35, X37 but for the owner's rule: the question comes back at
/// every opening, and neither file is written.
#[test]
fn a_protected_file_is_asked_about_at_each_opening() {
    let before = require_full_access(orders(None));
    let (mut j, main, other) = start("ext_x35", Some(before.clone()));
    let mine = std::fs::read(&main).unwrap();
    open(&mut j, &main);
    let to = orders_to(&j);
    let text = "“main.fmp12” is not authorized to open the protected file “orders.fmp12”. Do you want to authorize it for this session? (Full access privileges are required for both files)";
    assert!(shows(&j, text), "{:?}", painted(&j));
    assert!(j.db().table_of(to).is_none(), "data before the answer");
    assert!(j.click("Yes"));
    j.run(3);
    assert!(!asked(&j) && j.app().security.login.is_none());
    assert_eq!(total(&j), "404");
    assert_eq!(std::fs::read(&other).unwrap(), before);
    assert_eq!(std::fs::read(&main).unwrap(), mine);

    // Read again: not asked.
    elsewhere(&other, 0, "1301");
    j.run(6);
    assert_eq!(total(&j), "1404");
    assert!(!asked(&j), "asked for a file in use");

    j.h.state_mut().close_now();
    j.run(2);
    open(&mut j, &main);
    assert!(asked(&j), "the answer was kept");
    assert!(j.db().table_of(to).is_none());
    assert!(j.click("Yes"));
    j.run(3);
    assert_eq!(total(&j), "1404");

    // The source edited: asked again.
    let source = *j.db().external.keys().next().unwrap();
    (j.h.state_mut()
        .set_data_source(source, "orders", "file:orders"))
    .unwrap();
    j.run(3);
    assert!(asked(&j), "a source edited");
    j.finish();
}

/// SEC-06 F3: the option turned on while the file is in use.
#[test]
fn a_file_protected_while_in_use_is_not_asked_about() {
    let (mut j, main, other) = start("ext_f3", Some(orders(None)));
    open(&mut j, &main);
    assert!(!asked(&j), "a file that is not protected");
    assert_eq!(total(&j), "404");
    elsewhere(&other, 0, "1301");
    let b = require_full_access(std::fs::read(&other).unwrap());
    std::fs::write(&other, b).unwrap();
    j.run(6);
    assert!(!asked(&j));
    assert_eq!(total(&j), "1404");
    open(&mut j, &main);
    assert!(asked(&j));
    j.finish();
}

/// SCH-05 X36, SEC-06 §2.4: No: the second alert, then a file that is not
/// open, without the dialog to find it; the current file still works.
#[test]
fn x36_a_protected_file_refused() {
    use crate::value_lists_ui::OPEN_FILE;
    let (mut j, main, other) = start("ext_x36", Some(orders(None)));
    on_orders_saved(&mut j, &main);
    let before = require_full_access(orders(None));
    std::fs::write(&other, &before).unwrap();
    open(&mut j, &main);
    OPEN_FILE.with(|p| *p.borrow_mut() = Some(other.clone()));
    assert!(j.click("No"));
    let text = "“main.fmp12” is not authorized to open the protected file “orders.fmp12”.";
    let said = j.app().messages.clone();
    assert_eq!(said, [(String::new(), text.to_string())]);
    assert!(j.click("OK"));
    j.run(4);
    assert!(
        OPEN_FILE.with(|p| p.borrow_mut().take()).is_some(),
        "asked to find it"
    );
    assert!(j.app().messages.is_empty() && !asked(&j));
    assert_eq!(j.db().external_error(orders_to(&j)), Some(825));
    no_file(&mut j, "refused");

    // The current file's own records: an edit, reverted, then committed.
    let (t, id) = {
        let t = &j.db().tables[0];
        (t.id, t.field_by_name("Id").unwrap().id)
    };
    let a = j.h.state_mut();
    a.doc
        .as_mut()
        .unwrap()
        .db
        .set_values(t, 0, &[(id, "5".into())]);
    a.changed(t);
    a.revert_foreign();
    assert!(a.commit() && a.commit_foreign(), "{:?}", a.alert);
    j.h.state_mut().flush();
    j.run(3);
    let saved = Database::load(&fmp12::File::open(&main).unwrap()).unwrap();
    assert_eq!(saved.value(t, 0, id).to_text(), "5");
    assert_eq!(std::fs::read(&other).unwrap(), before);
    j.finish();
}

/// Yes is not enough: both files need an account with full access, which
/// for the current file is only verified.
#[test]
fn a_protected_file_needs_full_access_in_both_files() {
    // The protected file's side.
    let before = require_full_access(with_limited_clerk(orders(None)));
    let (mut j, main, other) = start("ext_full", Some(before.clone()));
    open(&mut j, &main);
    let to = orders_to(&j);
    assert!(j.click("Yes"));
    log_in_as(&mut j, "clerk");
    let l = j.app().security.login.as_ref().expect("clerk got in");
    assert!(l.name == "orders" && l.error.is_some());
    assert!(j.db().table_of(to).is_none());
    assert!(j.click("Cancel"));
    j.run(4);
    assert!(
        !asked(&j) && j.app().security.login.is_none(),
        "asked again"
    );
    assert_eq!(j.db().external_error(to), Some(212));
    open(&mut j, &main);
    assert!(j.click("Yes"));
    log_in_as(&mut j, "Admin");
    assert_eq!(total(&j), "404");
    assert_eq!(std::fs::read(&other).unwrap(), before);

    // The current file's side; clerk is tried on the other one too.
    let f = with_limited_clerk(std::fs::read(&main).unwrap());
    j.app().disk.unlock();
    std::fs::write(&main, f).unwrap();
    let start = |j: &mut J| {
        open(j, &main);
        log_in_as(j, "clerk");
        assert!(j.click("Yes"));
        let l = j.app().security.login.as_ref().expect("no login");
        assert_eq!(l.name, "main");
    };
    start(&mut j);
    log_in_as(&mut j, "clerk");
    assert_eq!(j.app().security.login.as_ref().unwrap().name, "main");
    assert!(j.click("Cancel"));
    j.run(4);
    assert_eq!(j.db().external_error(to), Some(212));
    start(&mut j);
    log_in_as(&mut j, "Admin");
    let l = j
        .app()
        .security
        .login
        .as_ref()
        .expect("clerk opened orders");
    assert_eq!(l.name, "orders");
    assert!(j.db().table_of(to).is_none());
    log_in_as(&mut j, "boss");
    assert!(j.app().security.login.is_none() && !asked(&j));
    assert!(!j.db().table_of(to).unwrap().records.is_empty());
    let s = j.db().session().unwrap();
    assert_eq!(s.account_name(), "clerk", "the session changed");
    j.finish();
}

/// Two protected files: one question at a time, each its own answer.
#[test]
fn two_protected_files_are_asked_about_in_turn() {
    let (mut j, main, first, more) = start_two("ext_two_prot");
    for p in [&first, &more] {
        std::fs::write(p, require_full_access(orders(None))).unwrap();
    }
    open(&mut j, &main);
    let name = |j: &J| j.app().external.question.as_ref().map(|q| q.name.clone());
    assert_eq!(name(&j).as_deref(), Some("orders"));
    assert!(j.click("No"));
    assert!(!shows(&j, "Yes"), "a question over the alert");
    assert!(j.click("OK"));
    j.run(2);
    assert_eq!(name(&j).as_deref(), Some("more"));
    assert!(j.click("Yes"));
    j.run(3);
    assert!(!asked(&j));
    let of = |n: &str| j.db().occurrences.iter().find(|o| o.name == n).unwrap().id;
    assert_eq!(j.db().external_error(of("Orders")), Some(825));
    assert_eq!(j.db().table_of(of("More")).unwrap().records.len(), 3);
    j.finish();
}

/// A value list of a protected file has no values, at opening and after an
/// edit of the source, until the user allows it; its names are not listed
/// in Manage Value Lists either.
#[test]
fn a_protected_files_value_lists_wait_for_the_answer() {
    use fmp12::valuelists::Source;
    let mut j = J::new();
    let dir = J::dir("ext_lists");
    j.tmp.push(dir.clone());
    let (main, other) = (dir.join("main.fmp12"), dir.join("towns.fmp12"));
    let f = fmp12::File::from_bytes(crate::launch::blank_file("towns").unwrap()).unwrap();
    let mut ed = Editor::open(&f).unwrap();
    ed.add_value_list("Cities", &Source::Custom("Paris\rLyon".into()))
        .unwrap();
    // As every new file, FileMaker's or ours (SEC-06 §2.2).
    let b = ed.finish().unwrap();
    assert!(fmstore::fileaccess::is_protected(&b));
    std::fs::write(&other, &b).unwrap();

    // Added in Manage Value Lists.
    j.blank(&main);
    assert!(j.menu(&["File", "Manage", "Value Lists…"]));
    assert!(j.click("New…"));
    assert!(j.type_into("Value List Name:", "Mine"));
    assert!(j.click("Use value list from another file:"));
    crate::value_lists_ui::OPEN_FILE.with(|p| *p.borrow_mut() = Some(other.clone()));
    let menu =
        j.h.query_all_by_role(Role::ComboBox)
            .find(|n| n.accesskit_node().value().as_deref() == Some("<unknown>"))
            .map(|n| n.rect().center());
    press(&mut j.h, menu.unwrap());
    assert!(j.click("Add FileMaker Data Source…"));
    j.run(3);
    assert!(asked(&j), "its lists were read unasked");
    assert!(j.click("Yes"));
    j.run(3);
    assert!(j.pick("<unknown>", "Cities"), "allowed, no lists");
    assert!(j.click("OK") && j.click("OK"));
    j.run(3);
    assert!(!asked(&j), "asked twice in one opening");
    let values = |j: &J| {
        let v = j.db().value_lists.iter().find(|v| v.name == "Mine");
        j.db().value_list_values(v.unwrap().id)
    };
    assert_eq!(values(&j), ["Paris", "Lyon"]);

    j.reopen(&main);
    assert!(asked(&j) && values(&j).is_empty(), "{:?}", values(&j));
    assert!(j.click("No"));
    assert!(j.click("OK"));
    j.h.state_mut().refresh_external_lists();
    j.run(3);
    assert!(!asked(&j) && values(&j).is_empty());

    j.reopen(&main);
    assert!(j.click("Yes"));
    j.run(3);
    assert_eq!(values(&j), ["Paris", "Lyon"]);
    // Not opened as a table's file is.
    assert!(j.db().external.is_empty());
    assert_eq!(std::fs::read(&other).unwrap(), b);
    j.finish();
}

/// A file that asks for its own login shows other files' value lists after
/// it, as one opened at once does.
#[test]
fn other_files_value_lists_are_read_after_the_login() {
    use fmp12::valuelists::Source;
    let mut j = J::new();
    let dir = J::dir("ext_lists_login");
    j.tmp.push(dir.clone());
    let (main, other) = (dir.join("main.fmp12"), dir.join("towns.fmp12"));
    let f = fmp12::File::from_bytes(orders(None)).unwrap();
    let mut ed = Editor::open(&f).unwrap();
    let list = ed
        .add_value_list("Cities", &Source::Custom("Paris\rLyon".into()))
        .unwrap();
    std::fs::write(&other, ed.finish().unwrap()).unwrap();
    let f = fmp12::File::from_bytes(main_file("file:towns")).unwrap();
    let source = *fmstore::occurrences::read_sources(f.bytes())
        .unwrap()
        .keys()
        .next()
        .unwrap();
    let mut ed = Editor::open(&f).unwrap();
    ed.add_value_list("Mine", &Source::External { source, list })
        .unwrap();
    let f = f.replaced(ed.finish().unwrap()).unwrap();
    std::fs::write(&main, protect(&f, "clerk", false)).unwrap();
    open(&mut j, &main);
    log_in_as(&mut j, "clerk");
    let v = j.db().value_lists.iter().find(|v| v.name == "Mine");
    assert_eq!(j.db().value_list_values(v.unwrap().id), ["Paris", "Lyon"]);
    j.finish();
}

/// Manage Database's Specify Table lists a protected file's tables only
/// once it is allowed.
#[test]
fn specify_table_asks_about_a_protected_file() {
    let mut j = J::new();
    let dir = J::dir("ext_specify");
    j.tmp.push(dir.clone());
    let (main, other) = (dir.join("Main.fmp12"), dir.join("orders.fmp12"));
    std::fs::write(&other, require_full_access(orders(None))).unwrap();
    j.blank(&main);
    j.h.state_mut()
        .add_data_source("Shop", "file:orders")
        .unwrap();
    assert!(j.menu(&["File", "Manage", "Database…"]));
    assert!(j.click("Relationships"));
    assert!(j.press_label("occurrence Main"));
    assert!(j.click("Duplicate"));
    j.run(20);
    for _ in 0..2 {
        j.h.get_by_label("occurrence Main 2").click();
    }
    j.run(4);
    assert!(j.pick("Current File (\"Main\")", "Shop"));
    j.run(3);
    assert!(asked(&j));
    assert!(!shows(&j, "orders"), "its tables listed unasked");
    assert!(j.click("Yes"));
    j.run(3);
    assert!(j.click("orders"), "the other file's table");
    j.finish();
}

/// `b` with a data source on `name`.fmp12 and an occurrence « Next » of its
/// table (`other` is that file): its records whose `to` is the `key` of a
/// deleted record are deleted with it.
fn leading(mut b: Vec<u8>, key: &str, name: &str, other: &[u8], to: &str) -> Vec<u8> {
    let who = fmstore::tables::Author {
        user: "u",
        account: "Admin",
    };
    let lines = [fmstore::occurrences::SourcePath::parse(&format!(
        "file:{name}"
    ))];
    let src =
        fmstore::occurrences::add_source(&mut b, name, &lines, who, Default::default()).unwrap();
    let mut f = fmp12::File::from_bytes(b).unwrap();
    let mut db = Database::load(&f).unwrap();
    let other = Database::load(&fmp12::File::from_bytes(other.to_vec()).unwrap()).unwrap();
    let field = |db: &Database, n: &str| db.tables[0].field_by_name(n).unwrap().id;
    let (here, key, to) = (db.occurrences[0].id, field(&db, key), field(&other, to));
    let ext = fmp12::graph::external_id(src, other.tables[0].id);
    let next = db.add_occurrence(&mut f, ext, "Next").unwrap();
    let locale = db.locale.clone();
    let view = Ok(other.into_external(src, &locale).into());
    db.attach_external(&mut f, [(src, view)].into()).unwrap();
    let mut rel = RelationshipSpec::equal(here, key, next, to);
    rel.right_options.delete = true;
    db.add_relationship(&mut f, &rel).unwrap();
    db.save(&f).unwrap()
}

/// `b` with one more record.
fn with_row(b: &[u8], values: &[(&str, &str)]) -> Vec<u8> {
    let f = fmp12::File::from_bytes(b.to_vec()).unwrap();
    let mut db = Database::load(&f).unwrap();
    let t = db.tables[0].id;
    let r = db.new_record(t).unwrap();
    let id = |n: &str| db.tables[0].field_by_name(n).unwrap().id;
    let values: Vec<_> = values.iter().map(|(n, v)| (id(n), v.to_string())).collect();
    db.set_values(t, r, &values);
    db.save(&f).unwrap()
}

/// SCH-05 §2.10: main (clients 1 and 3) deletes its orders in orders
/// (1, 2, 1 and 3), which deletes its lines in lines (1, 2 and 1).
struct Three {
    j: J,
    main: std::path::PathBuf,
    orders: std::path::PathBuf,
    lines: std::path::PathBuf,
}

const LEFT: [(&str, &str); 2] = [("2", "502"), ("3", "7")];

impl Three {
    fn new(name: &str) -> Three {
        let b = with_row(&orders(None), &[("Cust", "3"), ("Amount", "7")]);
        let b = leading(b, "Cust", "lines", &orders(None), "Cust");
        let (j, main, orders_path) = start(name, Some(b));
        with_client_3(&main);
        let b = set_protection(std::fs::read(&main).unwrap(), false);
        std::fs::write(&main, b).unwrap();
        let lines = main.with_file_name("lines.fmp12");
        std::fs::write(&lines, orders(None)).unwrap();
        Three {
            j,
            main,
            orders: orders_path,
            lines,
        }
    }

    fn disk(&self) -> [Option<Vec<u8>>; 3] {
        [&self.main, &self.orders, &self.lines].map(|p| std::fs::read(p).ok())
    }

    fn put(&self, disk: &[Option<Vec<u8>>; 3]) {
        for (p, b) in [&self.main, &self.orders, &self.lines].iter().zip(disk) {
            std::fs::write(p, b.as_ref().unwrap()).unwrap();
        }
    }

    /// The deletion's error, by a script.
    fn step(&mut self, id: u16) -> String {
        let last = var(&self.j, "$$gone", "Get ( LastError )");
        perform(&mut self.j, vec![records(id), last]);
        self.j.global("$$gone").unwrap()
    }

    /// By the menu; what the alert says.
    fn menu(&mut self, item: &str, button: &str) -> Option<String> {
        assert!(self.j.menu(&["Records", item]));
        assert!(self.j.click(button), "the confirmation");
        self.j.run(3);
        assert!(self.j.app().alert.is_none(), "{:?}", self.j.app().alert);
        let all = std::mem::take(&mut self.j.h.state_mut().messages);
        assert!(all.len() < 2, "{all:?}");
        all.into_iter().next().map(|m| m.1)
    }

    fn delete(&mut self) -> Option<String> {
        self.menu("Delete Record…", "Delete")
    }

    /// Client 1 and all that goes with it is gone, on disk.
    fn gone(&mut self, case: &str) {
        self.j.h.state_mut().flush();
        assert_eq!(rows(&self.orders), pairs(&LEFT), "{case}");
        assert_eq!(rows(&self.lines), pairs(&LEFT[..1]), "{case}");
        assert_eq!(clients(&self.main), ["3"], "{case}");
        assert!(!self.j.app().foreign_pending(), "{case}");
        self.j.run(2);
        // The file opened for the deletion is not kept.
        assert_eq!(self.j.db().external.len(), 1, "{case}");
        assert!(self.j.app().messages.is_empty(), "{case}");
    }

    /// Nothing went anywhere, in memory either.
    fn kept(&mut self, disk: &[Option<Vec<u8>>; 3], case: &str) {
        self.j.h.state_mut().flush();
        self.j.run(2);
        assert!(self.disk() == *disk, "{case}: written");
        assert_eq!(self.j.db().tables[0].records.len(), 2, "{case}");
        assert_eq!(total(&self.j), "404", "{case}");
        assert!(!self.j.app().foreign_pending(), "{case}");
    }

    /// The file lines opened in a window of its own.
    fn window(&mut self) {
        let lines = self.lines.clone();
        self.j.h.state_mut().open_path(&lines);
        self.j.run(6);
    }
}

fn clients(main: &Path) -> Vec<String> {
    let db = Database::load(&fmp12::File::open(main).unwrap()).unwrap();
    let id = db.tables[0].field_by_name("Id").unwrap().id;
    let rows = db.tables[0].records.iter();
    rows.map(|r| r.values[&id].clone()).collect()
}

/// An account with a new file's « [Read-Only Access] » privilege set.
fn reader() -> Account {
    Account::new("clerk", "test123", 3)
}

const MISSING: &str = "This operation could not be completed because one or more required related tables are missing.";
const REFUSED: &str = "This operation could not be completed because you do not have the access privileges required for one or more records.";

/// SCH-05 X44, X45: the third file, closed, is opened for the deletion;
/// missing, 110 and nothing goes anywhere.
#[test]
fn x44_x45_a_deletion_goes_on_into_a_third_file() {
    let mut x = Three::new("ext_x44");
    let was = x.disk();
    for menu in [false, true] {
        x.put(&was);
        let main = x.main.clone();
        open(&mut x.j, &main);
        let away = x.lines.with_file_name("away.fmp12");
        std::fs::rename(&x.lines, &away).unwrap();
        if menu {
            assert_eq!(x.delete().as_deref(), Some(MISSING), "X45");
        } else {
            assert_eq!(x.step(id::DELETE_RECORD), "110", "X45");
        }
        std::fs::rename(&away, &x.lines).unwrap();
        x.kept(&was, "X45");
        // Back, it is found again.
        if menu {
            assert_eq!(x.delete(), None, "X44");
        } else {
            assert_eq!(x.step(id::DELETE_RECORD), "0", "X44");
        }
        x.gone("X44");
        x.j.h.state_mut().close_now();
        x.j.run(2);
    }
    // The orders' file missing: they are not left with no client.
    x.put(&was);
    std::fs::remove_file(&x.orders).unwrap();
    let main = x.main.clone();
    open(&mut x.j, &main);
    assert_eq!(x.step(id::DELETE_RECORD), "110");
    assert_eq!(clients(&x.main).len(), 2);
    x.j.finish();
}

/// SCH-05 X46, X48, X49: the third file open in a window under a read-only
/// account: that account decides, not its file's automatic login.
#[test]
fn x46_x48_x49_the_third_files_own_account_decides() {
    let mut x = Three::new("ext_x46");
    // Admin is its automatic login; clerk may only read.
    let f = fmp12::File::open(&x.lines).unwrap();
    let s = Security::load(&f).unwrap();
    let admin = s.login("Admin", "").unwrap();
    let mut new = s.clone();
    new.add_account(reader());
    let b = fmp12::security::save(&f, &admin, &new).unwrap();
    std::fs::write(&x.lines, b).unwrap();
    let was = x.disk();
    let main = x.main.clone();
    open(&mut x.j, &main);
    x.window();
    let f = fmp12::File::open(&x.lines).unwrap();
    let a = window(&mut x.j, "lines");
    a.doc.as_mut().unwrap().db = Database::load_as(&f, "clerk", "test123").unwrap();
    x.j.run(3);

    assert_eq!(x.step(id::DELETE_RECORD), "200", "X46");
    x.kept(&was, "X46");
    let app = x.j.h.state_mut();
    app.confirm_delete();
    x.j.run(2);
    assert!(x.j.click("Delete"));
    x.j.run(3);
    let told = std::mem::take(&mut x.j.h.state_mut().messages);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].1, REFUSED);
    x.kept(&was, "X46, menu");
    // Client 3 alone could go; not with client 1, in either order.
    for turned in [false, true] {
        let app = x.j.h.state_mut();
        let o = app.occ().unwrap();
        if turned {
            app.found.get_mut(&o).unwrap().reverse();
        }
        assert_eq!(x.step(id::DELETE_ALL_RECORDS), "200", "X48");
        x.kept(&was, "X48");
    }
    let app = x.j.h.state_mut();
    let all = app.found(app.occ().unwrap()).clone();
    app.delete_records(&all);
    assert_eq!(app.messages.pop().unwrap().1, REFUSED);
    x.kept(&was, "X48, menu");
    // X49. The found set is turned: client 3 is first.
    let first = go(fmp12::scripts::RecordDest::First);
    perform(&mut x.j, vec![first]);
    assert_eq!(x.step(id::DELETE_RECORD), "0", "X49");
    x.j.h.state_mut().flush();
    assert_eq!(clients(&x.main), ["1"], "X49");
    assert_eq!(rows(&x.orders).len(), 3, "X49");
    assert!(x.disk()[2] == was[2], "X49");
    x.j.finish();
}

/// SCH-05 X47: the second file refuses.
#[test]
fn x47_a_refusal_in_the_middle_file() {
    let mut x = Three::new("ext_x47");
    let f = fmp12::File::open(&x.orders).unwrap();
    let f = f.replaced(protect(&f, "boss", false)).unwrap();
    let s = Security::load(&f).unwrap();
    let boss = s.login("boss", "test123").unwrap();
    let mut new = s.clone();
    new.add_account(reader());
    let b = fmp12::security::save(&f, &boss, &new).unwrap();
    std::fs::write(&x.orders, b).unwrap();
    let was = x.disk();
    let main = x.main.clone();
    open(&mut x.j, &main);
    log_in_as(&mut x.j, "clerk");
    assert_eq!(total(&x.j), "404");
    assert_eq!(x.step(id::DELETE_RECORD), "200");
    x.kept(&was, "script");
    assert_eq!(x.delete().as_deref(), Some(REFUSED));
    x.kept(&was, "menu");
    x.j.finish();
}

/// The third file's own window follows; with a record open there, or that
/// file read-only, nothing goes.
#[test]
fn a_third_file_open_in_its_window_or_read_only() {
    let mut x = Three::new("ext_third_window");
    let was = x.disk();
    let main = x.main.clone();
    open(&mut x.j, &main);
    x.window();
    let open_record = |j: &mut J| {
        let a = window(j, "lines");
        let d = a.doc.as_mut().unwrap();
        let t = d.db.tables[0].id;
        let f = d.db.tables[0].field_by_name("Amount").unwrap().id;
        d.db.set_values(t, 0, &[(f, "9".into())]);
        (a.dirty, a.editing) = (true, Some((t, 0)));
        j.run(3);
    };
    open_record(&mut x.j);
    assert_eq!(x.step(id::DELETE_RECORD), "301");
    x.kept(&was, "open there");
    let app = x.j.h.state_mut();
    app.delete_records(&[0]);
    let told = app.messages.pop().unwrap().1;
    assert!(told.contains("a different window"), "{told}");
    x.kept(&was, "open there");
    let a = window(&mut x.j, "lines");
    let f = fmp12::File::open(&x.lines).unwrap();
    a.doc.as_mut().unwrap().db = Database::load(&f).unwrap();
    (a.dirty, a.editing) = (false, None);
    x.j.run(3);

    for path in [x.lines.clone(), x.main.clone()] {
        let mut p = std::fs::metadata(&path).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&path, p.clone()).unwrap();
        let code = x.step(id::DELETE_RECORD);
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        std::fs::set_permissions(&path, p).unwrap();
        assert_eq!(code, "300", "{}", path.display());
        x.kept(&was, "read-only");
    }

    assert_eq!(x.step(id::DELETE_RECORD), "0");
    x.gone("window");
    let a = window(&mut x.j, "lines");
    let o = a.occ().unwrap();
    assert_eq!(a.doc.as_ref().unwrap().db.tables[0].records.len(), 1);
    assert_eq!(a.found(o).len(), 1, "its found set");
    x.j.finish();
}

/// The third file leads back to the first, and round again: each record
/// goes once, and only those led to.
#[test]
fn a_deletion_that_comes_back_ends() {
    for from_row in [false, true] {
        let mut x = Three::new(&format!("ext_cycle_{from_row}"));
        // Line (1, 3) deletes client 3, whose order deletes line (3, 1),
        // which deletes client 1, deleted already.
        let main = std::fs::read(&x.main).unwrap();
        let main = with_row(&main, &[("Id", "4")]);
        std::fs::write(&x.main, &main).unwrap();
        let b = with_row(&orders(None), &[("Cust", "1"), ("Amount", "3")]);
        let b = with_row(&b, &[("Cust", "3"), ("Amount", "1")]);
        let b = leading(b, "Amount", "main", &main, "Id");
        std::fs::write(&x.lines, b).unwrap();
        let path = x.main.clone();
        open(&mut x.j, &path);
        if from_row {
            // From a record of the second file.
            let t = x.j.db().table_of(orders_to(&x.j)).unwrap().id;
            x.j.h.state_mut().delete_foreign(t, 0);
            x.j.run(3);
            assert!(x.j.app().messages.is_empty(), "{:?}", x.j.app().messages);
        } else {
            assert_eq!(x.step(id::DELETE_RECORD), "0");
        }
        x.j.h.state_mut().flush();
        assert_eq!(clients(&x.main), ["4"]);
        assert_eq!(rows(&x.orders), pairs(&LEFT[..1]));
        assert_eq!(rows(&x.lines), pairs(&LEFT[..1]));
        let app = x.j.h.state_mut();
        assert_eq!(app.found(app.occ().unwrap()).len(), 1, "the found set");
        x.j.finish();
    }
}

/// A transaction reverted and a portal row's Revert Record give the records
/// of every file back; the row's commit writes them.
#[test]
fn a_deletion_through_three_files_reverts() {
    let mut x = Three::new("ext_three_revert");
    let was = x.disk();
    let main = x.main.clone();
    open(&mut x.j, &main);
    let steps = vec![
        Step::new(id::OPEN_TRANSACTION),
        records(id::DELETE_RECORD),
        var(&x.j, "$$in", STATE),
        Step::new(207),
        Step::new(id::COMMIT_TRANSACTION),
    ];
    perform(&mut x.j, steps);
    assert_eq!(x.j.global("$$in").as_deref(), Some("0/2/1/0"));
    x.kept(&was, "transaction");
    assert_eq!(x.j.db().external.len(), 1);

    orders_portal(&mut x.j, &main);
    let app = x.j.h.state_mut();
    let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
    let portal = l.objects.iter_mut().find(|o| o.portal.is_some()).unwrap();
    portal.portal_flags |= fmp12::layouts::portal_flags::ALLOW_DELETE;
    x.j.run(3);
    x.j.h.state_mut().flush();
    let was = x.disk();
    let delete = |x: &mut Three| {
        let at = box_of(&x.j, "301");
        press(&mut x.j.h, at);
        x.j.run(2);
        assert_eq!(x.delete(), None);
        assert_eq!(total(&x.j), "103");
        assert_eq!(
            x.j.app().doc.as_ref().unwrap().db.pending_sources().len(),
            2
        );
        assert!(x.disk() == was, "written before the commit");
    };
    delete(&mut x);
    assert!(x.j.menu(&["Records", "Revert Record…"]));
    assert!(x.j.click("Revert"), "the question's Revert");
    x.j.run(3);
    x.kept(&was, "portal row");
    delete(&mut x);
    assert!(x.j.h.state_mut().commit(), "{:?}", x.j.app().alert);
    x.j.run(3);
    assert_eq!(amounts(&x.orders), ["502", "103", "7"]);
    assert_eq!(rows(&x.lines), pairs(&LEFT[..1]));
    assert_eq!(clients(&x.main), ["1", "3"]);
    x.j.finish();
}

/// A write that fails once another file was written puts that one back.
#[test]
fn a_write_that_fails_puts_the_files_before_it_back() {
    let mut x = Three::new("ext_put_back");
    let was = x.disk();
    let main = x.main.clone();
    open(&mut x.j, &main);
    // The lines go first; the orders cannot be written.
    let tmp = x.orders.with_file_name("orders.fmp12.basecraft-tmp");
    std::fs::create_dir(&tmp).unwrap();
    let before = std::fs::metadata(&x.lines).unwrap().modified().unwrap();
    assert_eq!(x.step(id::DELETE_RECORD), "800");
    std::fs::remove_dir(&tmp).unwrap();
    let after = std::fs::metadata(&x.lines).unwrap().modified().unwrap();
    assert_ne!(before, after, "the lines were not written first");
    x.kept(&was, "failed");
    assert_eq!(x.step(id::DELETE_RECORD), "0");
    x.gone("then");
    x.j.finish();
}

/// A third file that needs a password, or is protected: the user is asked
/// as at any opening; Cancel or No, nothing goes. A script asks nothing.
#[test]
fn a_third_file_asks_for_its_login() {
    for protected in [false, true] {
        let mut x = Three::new(&format!("ext_third_login_{protected}"));
        let b = match protected {
            true => require_full_access(orders(None)),
            false => orders(Some(("clerk", false))),
        };
        std::fs::write(&x.lines, b).unwrap();
        let was = x.disk();
        let main = x.main.clone();
        open(&mut x.j, &main);
        assert_eq!(x.step(id::DELETE_RECORD), "110");
        assert!(!asked(&x.j) && x.j.app().security.login.is_none());
        x.kept(&was, "script");
        assert_eq!(x.delete(), None);
        x.kept(&was, "before the answer");
        if protected {
            let text = "“orders.fmp12” is not authorized to open the protected file “lines.fmp12”.";
            let all = painted(&x.j);
            assert!(all.iter().any(|s| s.starts_with(text)), "{all:?}");
            assert!(x.j.click("No"));
        } else {
            assert!(x.j.app().security.login.is_some(), "no login dialog");
            assert!(x.j.click("Cancel"));
        }
        x.j.run(3);
        let told = std::mem::take(&mut x.j.h.state_mut().messages);
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].1, MISSING);
        x.kept(&was, "no");
        x.j.run(2);
        assert_eq!(x.delete(), None);
        match protected {
            true => assert!(x.j.click("Yes")),
            false => log_in(&mut x.j, "wrong"),
        }
        if !protected {
            x.j.run(2);
            x.kept(&was, "wrong password");
            log_in_as(&mut x.j, "clerk");
        }
        x.j.run(3);
        x.gone("answered");
        x.j.finish();
    }
}

/// The open file is written with the others: when it alone cannot be (here
/// another program changed it), they are put back and nothing goes.
#[test]
fn the_open_file_not_written_puts_the_others_back() {
    for case in ["script", "transaction", "menu"] {
        let mut x = Three::new(&format!("ext_own_last_{case}"));
        let main = x.main.clone();
        open(&mut x.j, &main);
        let b = std::fs::read(&main).unwrap();
        std::fs::write(&main, with_row(&b, &[("Id", "4")])).unwrap();
        let was = x.disk();
        match case {
            "script" => assert_eq!(x.step(id::DELETE_RECORD), "800"),
            "transaction" => {
                let steps = vec![
                    Step::new(id::OPEN_TRANSACTION),
                    records(id::DELETE_RECORD),
                    Step::new(id::COMMIT_TRANSACTION),
                    var(&x.j, "$$gone", "Get ( LastError )"),
                ];
                perform(&mut x.j, steps);
                assert_eq!(x.j.global("$$gone").as_deref(), Some("800"));
            }
            _ => {
                x.j.h.state_mut().delete_records(&[0]);
                let app = x.j.h.state_mut();
                let told = app.alert.take().map(|a| a.0);
                let told = told.or_else(|| app.messages.pop().map(|m| m.1));
                assert!(told.unwrap().contains("“main”"));
            }
        }
        x.kept(&was, case);
        // Put back as it was, the deletion is made. (A reverted transaction
        // leaves the window on client 3.)
        std::fs::write(&main, b).unwrap();
        perform(&mut x.j, vec![go(fmp12::scripts::RecordDest::First)]);
        assert_eq!(x.step(id::DELETE_RECORD), "0", "{case}");
        x.gone(case);
        x.j.finish();
    }
}

/// A transaction that changes the other file alone does not need this one:
/// here another program changed it.
#[test]
fn a_transaction_in_the_other_file_alone_is_written() {
    let mut x = Three::new("ext_other_alone");
    let main = x.main.clone();
    open(&mut x.j, &main);
    let b = std::fs::read(&main).unwrap();
    x.j.app().disk.unlock();
    std::fs::write(&main, with_row(&b, &[("Id", "4")])).unwrap();
    let steps = vec![
        Step::new(id::OPEN_TRANSACTION),
        add_one(&x.j, "Orders"),
        Step::new(id::COMMIT_TRANSACTION),
        var(&x.j, "$$last", "Get ( LastError )"),
    ];
    perform(&mut x.j, steps);
    assert_eq!(x.j.global("$$last").as_deref(), Some("0"));
    assert_eq!(amounts(&x.orders)[0], "302");
    x.j.finish();
}

/// The commit of a portal row's deletion that led back to a record of the
/// open file: when that file cannot be written, nothing goes either.
#[test]
fn a_portal_rows_deletion_needs_the_open_file() {
    for script in [false, true] {
        let mut x = Three::new(&format!("ext_row_own_{script}"));
        // Order 1 deletes line (1, 3), which deletes client 3.
        let b = with_row(&orders(None), &[("Cust", "1"), ("Amount", "3")]);
        let b = leading(b, "Amount", "main", &std::fs::read(&x.main).unwrap(), "Id");
        std::fs::write(&x.lines, b).unwrap();
        let main = x.main.clone();
        orders_portal(&mut x.j, &main);
        x.j.h.state_mut().flush();
        let another = |x: &Three| {
            let b = std::fs::read(&main).unwrap();
            x.j.app().disk.unlock();
            std::fs::write(&main, with_row(&b, &[("Id", "4")])).unwrap();
            x.disk()
        };
        let was = if script {
            let was = another(&x);
            let mut first = Step::new(id::GO_TO_PORTAL_ROW);
            first.arg = 1;
            let mut row = Step::new(104);
            row.options = 0x80;
            let steps = vec![
                first,
                row,
                var(&x.j, "$$row", "Get ( LastError )"),
                commit_step(),
                var(&x.j, "$$gone", "Get ( LastError )"),
                records(id::REVERT_RECORD),
            ];
            perform(&mut x.j, steps);
            assert_eq!(x.j.global("$$row").as_deref(), Some("0"));
            assert_eq!(x.j.global("$$gone").as_deref(), Some("800"));
            was
        } else {
            let t = x.j.db().table_of(orders_to(&x.j)).unwrap().id;
            x.j.h.state_mut().delete_foreign_row(t, 0);
            x.j.run(2);
            assert_eq!(x.j.db().tables[0].records.len(), 1, "client 3");
            let was = another(&x);
            assert!(!x.j.h.state_mut().commit());
            assert!(x.j.h.state_mut().alert.take().unwrap().0.contains("“main”"));
            assert!(x.disk() == was);
            assert!(x.j.menu(&["Records", "Revert Record…"]));
            assert!(x.j.click("Revert"), "the question's Revert");
            x.j.run(3);
            was
        };
        x.kept(&was, "portal row");
        x.j.finish();
    }
}

/// SCH-05 X47, the second file open in a window first: its session's
/// account decides, not its file's automatic login.
#[test]
fn the_second_files_open_session_decides() {
    let mut x = Three::new("ext_second_session");
    let f = fmp12::File::open(&x.orders).unwrap();
    let s = Security::load(&f).unwrap();
    let admin = s.login("Admin", "").unwrap();
    let mut new = s.clone();
    new.add_account(reader());
    let b = fmp12::security::save(&f, &admin, &new).unwrap();
    std::fs::write(&x.orders, b).unwrap();
    let was = x.disk();
    let (main, orders) = (x.main.clone(), x.orders.clone());
    open(&mut x.j, &orders);
    let f = fmp12::File::open(&orders).unwrap();
    let app = x.j.h.state_mut();
    app.doc.as_mut().unwrap().db = Database::load_as(&f, "clerk", "test123").unwrap();
    x.j.run(3);
    x.j.h.state_mut().open_path(&main);
    x.j.run(6);
    let a = window(&mut x.j, "main");
    a.delete_records(&[0]);
    let told = std::mem::take(&mut a.messages);
    a.flush();
    x.j.run(2);
    assert!(x.disk() == was, "{told:?}");
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].1, REFUSED);
    x.j.finish();
}
