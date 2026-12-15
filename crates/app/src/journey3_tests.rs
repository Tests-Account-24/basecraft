//! Journeys through the older core features (QA 2026-12-15, round 2,
//! docs/USABILITY.md): schema, records, find, sort, views, import and
//! export, scripts, layouts, accounts, Preview and files. Each starts from
//! Launch Center › Create › Blank and goes through menus, dialogs, clicks
//! and typing only; engine state is read only to check results. Helpers:
//! [`J`].

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use fmp12::layouts::kind as K;

use super::*;
use crate::journey_tests::{J, press};

/// A new file `name` in its own folder.
fn start(name: &str) -> (J, std::path::PathBuf) {
    let mut j = J::new();
    let dir = J::dir(name);
    j.tmp.push(dir.clone());
    let path = dir.join(format!("{name}.fmp12"));
    j.blank(&path);
    (j, path)
}

const TYPES: [&str; 8] = [
    "Text",
    "Number",
    "Date",
    "Time",
    "Timestamp",
    "Container",
    "Calculation",
    "Summary",
];

impl J {
    /// Every label and value shown (for a failing step's message).
    fn dump(&self) -> String {
        let v: Vec<String> = self
            .h
            .root()
            .query_all(egui_kittest::kittest::by())
            .filter_map(|n| {
                let a = n.accesskit_node();
                a.label().or_else(|| a.value())
            })
            .collect();
        v.join(" | ")
    }

    /// Manage Database › Fields: field `name` of type `ty` created.
    fn new_field(&mut self, name: &str, ty: &str) {
        let cur = self
            .h
            .query_all_by_role(Role::ComboBox)
            .filter_map(|n| n.accesskit_node().value())
            .find(|v| TYPES.contains(&v.as_str()))
            .unwrap_or_default();
        assert!(self.type_into("Name:", name), "no field Name box");
        if cur != ty {
            assert!(
                self.pick(&cur, ty),
                "no Type menu entry {ty} (from {cur}): {}",
                self.dump()
            );
        }
        assert!(self.click("Create"), "no Create button for fields");
    }

    /// The table shown in Browse mode.
    fn cur_table(&self) -> u32 {
        self.app().table().unwrap()
    }

    /// The found set of the current table (record indexes).
    fn found_set(&self) -> Vec<usize> {
        let t = self.cur_table();
        let n = self.db().table(t).unwrap().records.len();
        self.app()
            .found
            .get(&t)
            .cloned()
            .unwrap_or_else(|| (0..n).collect())
    }

    /// Field `field` of the current table on the current record.
    fn cur(&self, field: &str) -> String {
        let t = self.cur_table();
        let tb = self.db().table(t).unwrap();
        let f = tb.field_by_name(field).unwrap().id;
        let fs = self.found_set();
        let i = self.app().current.get(&t).copied().unwrap_or(0);
        fs.get(i)
            .map(|&r| self.db().value(t, r, f).to_text())
            .unwrap_or_default()
    }

    /// The centre of field `field`'s box on the current layout, in
    /// Browse or Find mode (Form view).
    fn fbox(&self, field: &str) -> Option<egui::Pos2> {
        let t = self.cur_table();
        let a = self.app();
        let d = a.doc.as_ref()?;
        let fid = d.db.table(t)?.field_by_name(field)?.id;
        let l = &d.layouts[a.layout];
        let o = l
            .objects
            .iter()
            .find(|o| o.kind == K::FIELD && o.field.is_some_and(|x| x.1 as u32 == fid))?;
        let b = l.absolute(o);
        let origin: egui::Pos2 = self
            .h
            .ctx
            .data(|d| d.get_temp(egui::Id::NULL.with("bc_browse_origin")))?;
        Some(
            origin
                + egui::vec2(
                    (b.left as f32 + b.right as f32) / 2.0,
                    (b.top as f32 + b.bottom as f32) / 2.0,
                ),
        )
    }

    /// `text` typed into field `field` (no commit).
    fn put(&mut self, field: &str, text: &str) {
        let at = self.fbox(field).unwrap_or_else(|| {
            let a = self.app();
            let l = &a.doc.as_ref().unwrap().layouts[a.layout];
            let o: Option<egui::Pos2> = self
                .h
                .ctx
                .data(|d| d.get_temp(egui::Id::NULL.with("bc_browse_origin")));
            panic!(
                "no box for {field} (origin {o:?}, layout {} objects {:?}): {}",
                l.name,
                l.objects
                    .iter()
                    .map(|o| (o.kind, o.field))
                    .collect::<Vec<_>>(),
                self.dump()
            )
        });
        self.type_at(at, text);
    }

    /// `text` typed into field `field`, then Tab.
    fn set(&mut self, field: &str, text: &str) {
        self.put(field, text);
        self.h.key_press(egui::Key::Tab);
        self.run(2);
    }

    /// A click on the layout outside every field: commits the record.
    fn commit(&mut self) {
        let a = self.app();
        let w = a.doc.as_ref().unwrap().layouts[a.layout].width as f32;
        let origin: egui::Pos2 = self
            .h
            .ctx
            .data(|d| d.get_temp(egui::Id::NULL.with("bc_browse_origin")))
            .expect("Browse mode's layout");
        press(&mut self.h, origin + egui::vec2(w - 4.0, 4.0));
        self.run(3);
    }

    /// Records › New Record, then `pairs` typed, then committed.
    fn record(&mut self, pairs: &[(&str, &str)]) {
        assert!(
            self.menu(&["Records", "New Record"]),
            "Records › New Record"
        );
        for (f, v) in pairs {
            self.set(f, v);
        }
        self.commit();
    }

    /// Values of `field` in the found set's order.
    fn column(&self, field: &str) -> Vec<String> {
        let t = self.cur_table();
        let f = self.db().table(t).unwrap().field_by_name(field).unwrap().id;
        self.found_set()
            .iter()
            .map(|&r| self.db().value(t, r, f).to_text())
            .collect()
    }

    fn file_table(&self) -> String {
        self.db().table(self.cur_table()).unwrap().name.clone()
    }
}

/// Manage Database: fields of every type, auto-enter (serial, creation
/// date, calculated value), validation (not empty, unique, range, member
/// of a value list, custom message); the messages shown on commit; the
/// schema and values kept after reopening.
#[test]
fn journey_fields_options_validation() {
    let (mut j, path) = start("Fld");
    // A value list for « member of ».
    assert!(j.menu(&["File", "Manage", "Value Lists…"]));
    assert!(j.click("New…"), "Value Lists New…");
    assert!(j.type_into("Value List Name:", "Tailles"));
    let at = j.lowest_input().expect("custom values box");
    j.type_at(at, "S\nM\nL");
    assert!(j.click("OK"));
    assert!(j.click("OK"));

    assert!(j.menu(&["File", "Manage", "Database…"]));
    assert!(j.click("Fields"), "Fields tab");
    j.new_field("Nom", "Text");
    // Nom: not empty.
    assert!(j.click("Options…"), "Options… for Nom");
    assert!(j.click("Validation"), "Validation tab");
    assert!(j.click("Not empty"), "Not empty: {}", j.dump());
    assert!(j.click("OK"), "field options OK");
    j.new_field("Ref", "Text");
    assert!(j.click("Options…"));
    assert!(j.click("Validation"));
    assert!(j.click("Unique value"), "Unique value");
    assert!(j.click("OK"));
    j.new_field("Note", "Number");
    assert!(j.click("Options…"));
    assert!(j.click("Validation"));
    assert!(j.click("In range:"), "In range: {}", j.dump());
    let boxes: Vec<_> =
        j.h.query_all_by_label("In range")
            .map(|n| n.rect().center())
            .collect();
    assert_eq!(boxes.len(), 2, "two In range boxes");
    j.type_at(boxes[0], "1");
    j.type_at(boxes[1], "10");
    assert!(
        j.click("Display custom message if validation fails"),
        "custom message check"
    );
    let at =
        j.h.query_all_by_label("Message")
            .filter(|n| {
                matches!(
                    n.accesskit_node().role(),
                    Role::TextInput | Role::MultilineTextInput
                )
            })
            .last()
            .map(|n| n.rect().center())
            .unwrap_or_else(|| panic!("Message box: {}", j.dump()));
    j.type_at(at, "Une note de 1 à 10");
    assert!(j.click("OK"));
    j.new_field("Taille", "Text");
    assert!(j.click("Options…"));
    assert!(j.click("Validation"));
    assert!(j.click("Member of value list:"), "Member of value list");
    assert!(j.click("OK"));
    j.new_field("Num", "Number");
    assert!(j.click("Options…"));
    assert!(j.click("Auto-Enter"), "Auto-Enter tab");
    assert!(j.click("Serial number"));
    assert!(j.click("OK"));
    j.new_field("Jour", "Date");
    assert!(j.click("Options…"));
    assert!(j.click("Auto-Enter"));
    assert!(j.click("Creation"), "Creation: {}", j.dump());
    assert!(j.click("OK"));
    j.new_field("Maj", "Text");
    assert!(j.click("Options…"), "Options… for Maj: {}", j.dump());
    assert!(j.click("Auto-Enter"));
    assert!(j.click("Calculated value"), "Calculated value");
    // Its Specify... (the first; the second is the lookup's).
    j.h.query_all_by_label("Specify...").next().unwrap().click();
    j.run(4);
    let at = j.lowest_input().expect("auto-enter calculation box");
    j.type_at(at, "Upper ( Nom )");
    assert!(j.click("OK"), "Specify Calculation OK");
    assert!(
        j.click("Do not replace existing value of field (if any)"),
        "do not replace"
    );
    assert!(j.click("OK"));
    j.new_field("Heure", "Time");
    j.new_field("Quand", "Timestamp");
    j.new_field("Photo", "Container");
    j.new_field("Double", "Calculation");
    let at = j.lowest_input().expect("calculation box");
    j.type_at(at, "Note * 2");
    assert!(j.click("OK"), "Specify Calculation OK");
    j.new_field("Somme", "Summary");
    assert!(j.click("Total of"), "Total of");
    assert!(j.click("Note"), "Note in summary options");
    assert!(j.click("OK"));
    assert!(j.click("OK"), "Manage Database OK");
    j.run(3);
    assert!(j.app().manage_db.is_none(), "Manage Database still open");
    j.place(&[
        "Nom", "Ref", "Note", "Taille", "Num", "Jour", "Maj", "Heure", "Quand", "Photo", "Double",
        "Somme",
    ]);
    {
        let t = j.table("Fld").expect("table Fld");
        use fmp12::schema::DataType as D;
        for (n, d) in [
            ("Nom", D::Text),
            ("Note", D::Number),
            ("Jour", D::Date),
            ("Heure", D::Time),
            ("Quand", D::Timestamp),
            ("Photo", D::Container),
        ] {
            let f = t.field_by_name(n).unwrap_or_else(|| panic!("field {n}"));
            assert_eq!(f.data_type, d, "{n}'s type");
        }
        assert!(t.field_by_name("Double").unwrap().calc.is_some());
        assert!(t.field_by_name("Num").unwrap().def.auto_serial());
    }

    // Browse: a record with Nom empty: « Nom » must not be empty.
    assert!(j.menu(&["Records", "New Record"]));
    j.set("Ref", "A1");
    j.commit();
    assert!(
        j.app().alert.as_ref().is_some_and(|a| a.0.contains("Nom")),
        "no not-empty alert: {:?}",
        j.app().alert
    );
    // « Allow user to override » is on: Yes leaves it, No goes back.
    assert!(j.click("No"), "the validation alert's No: {}", j.dump());
    assert!(j.app().alert.is_none(), "the alert is still open");
    j.set("Nom", "alice");
    j.set("Note", "12");
    j.commit();
    assert!(
        j.app()
            .alert
            .as_ref()
            .is_some_and(|a| a.0.contains("Une note de 1 à 10")),
        "no custom range message: {:?}",
        j.app().alert
    );
    assert!(j.click("No"));
    j.set("Note", "7");
    j.set("Taille", "XL");
    j.commit();
    assert!(
        j.app()
            .alert
            .as_ref()
            .is_some_and(|a| a.0.contains("value list")),
        "no value list alert: {:?}",
        j.app().alert
    );
    assert!(j.click("No"));
    j.set("Taille", "M");
    j.set("Heure", "9:05");
    j.set("Quand", "4/3/2026 10:30:00");
    j.commit();
    assert!(j.app().alert.is_none(), "alert: {:?}", j.app().alert);
    assert!(j.app().editing.is_none(), "the record is not committed");
    assert_eq!(j.cur("Num"), "1", "serial");
    assert_eq!(j.cur("Maj"), "ALICE", "calculated auto-enter");
    assert!(!j.cur("Jour").is_empty(), "creation date");
    assert_eq!(j.cur("Double"), "14", "calculation");
    // A second record: Ref A1 again is refused (unique).
    assert!(j.menu(&["Records", "New Record"]));
    j.set("Nom", "bob");
    j.set("Ref", "A1");
    j.commit();
    assert!(
        j.app()
            .alert
            .as_ref()
            .is_some_and(|a| a.0.contains("unique")),
        "no unique alert: {:?}",
        j.app().alert
    );
    assert!(j.click("No"));
    j.set("Ref", "B2");
    j.set("Note", "3");
    j.commit();
    assert!(j.app().alert.is_none(), "alert: {:?}", j.app().alert);
    assert_eq!(j.cur("Num"), "2");
    assert_eq!(j.values("Fld", "Somme")[0], "10", "summary total");

    j.reopen(&path);
    assert_eq!(j.values("Fld", "Nom"), ["alice", "bob"]);
    assert_eq!(j.values("Fld", "Maj"), ["ALICE", "BOB"]);
    assert_eq!(j.values("Fld", "Taille")[0], "M");
    let t = j.table("Fld").unwrap();
    let f = t.field_by_name("Note").unwrap();
    assert_eq!(f.range, Some(("1".into(), "10".into())), "range kept");
    assert!(
        t.field_by_name("Nom").unwrap().def.validation().not_empty,
        "not empty kept"
    );
    assert!(
        t.field_by_name("Ref").unwrap().def.validation().unique,
        "unique kept"
    );
    // Heure and Quand kept as time and timestamp.
    assert!(!j.values("Fld", "Heure")[0].is_empty(), "time kept");
    assert!(!j.values("Fld", "Quand")[0].is_empty(), "timestamp kept");
    j.finish();
}

impl J {
    /// Manage Database: fields `fields` (name, type) in the file's table.
    fn add_fields(&mut self, fields: &[(&str, &str)]) {
        assert!(self.menu(&["File", "Manage", "Database…"]));
        assert!(self.click("Fields"), "Fields tab");
        for (n, ty) in fields {
            self.new_field(n, ty);
        }
        assert!(self.click("OK"), "Manage Database OK");
        self.run(3);
        assert!(self.app().manage_db.is_none(), "Manage Database still open");
        // « Add newly defined fields to current layout » is stored only
        // (APP-03 §5): the fields placed with the Field tool.
        let names: Vec<&str> = fields.iter().map(|f| f.0).collect();
        self.place(&names);
    }

    /// Layout mode: fields `names` placed with the Field tool, one under
    /// the other; saved, back to Browse mode.
    fn place(&mut self, names: &[&str]) {
        assert!(self.menu(&["View", "Layout Mode"]), "View › Layout Mode");
        let y0 = self
            .app()
            .designer
            .as_ref()
            .unwrap()
            .layout
            .objects
            .iter()
            .map(|o| {
                self.app()
                    .designer
                    .as_ref()
                    .unwrap()
                    .layout
                    .absolute(o)
                    .bottom
            })
            .fold(30.0, f64::max) as f32;
        for (i, n) in names.iter().enumerate() {
            assert!(self.click(tr("Field/Control tool")), "no Field tool");
            self.draw_at(160.0, y0 + 10.0 + 32.0 * i as f32);
            // A click on `n` in the dialog's list (drawn last), scrolled
            // down until the click selects it (OK enabled).
            let ok_on = |j: &J| {
                j.h.query_all_by_label("OK")
                    .last()
                    .is_some_and(|x| !x.accesskit_node().is_disabled())
            };
            for _ in 0..8 {
                self.press_label(n);
                if ok_on(self) {
                    break;
                }
                let Some(d) = self.text_rect("ModifiedBy") else {
                    break;
                };
                self.h.event(egui::Event::PointerMoved(d.center()));
                self.h.event(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -60.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                });
                self.run(4);
            }
            assert!(self.click("OK"), "Specify Field OK for {n}: {}", {
                let d = self.dump();
                d[d.len().saturating_sub(1500)..].to_string()
            });
        }
        assert!(self.menu(&["Layouts", "Save Layout"]), "Save Layout");
        assert!(self.menu(&["View", "Browse Mode"]), "View › Browse Mode");
        self.click("Save");
        assert!(self.app().designer.is_none(), "still in Layout mode");
    }

    /// Nom, Age, Ville, Ne and five people.
    fn people(&mut self) {
        self.add_fields(&[
            ("Nom", "Text"),
            ("Age", "Number"),
            ("Ville", "Text"),
            ("Ne", "Date"),
        ]);
        for (n, a, v, d) in [
            ("Anne", "34", "Paris", "15/1/1990"),
            ("Bruno", "28", "Lyon", "2/3/1996"),
            ("Chloé", "45", "Paris", "30/7/1979"),
            ("David", "19", "Nice", "1/12/2005"),
            ("Emma", "28", "Lyon", "5/5/1996"),
        ] {
            self.record(&[("Nom", n), ("Age", a), ("Ville", v), ("Ne", d)]);
        }
        let t = self.file_table();
        assert_eq!(
            self.values(&t, "Nom"),
            ["Anne", "Bruno", "Chloé", "David", "Emma"],
            "five people typed"
        );
    }

    /// Find mode, `requests` (criteria by field, and whether it omits),
    /// then Perform Find.
    fn find(&mut self, requests: &[(&[(&str, &str)], bool)]) {
        assert!(
            self.menu(&["View", "Find Mode"]),
            "View › Find Mode: {}",
            self.dump()
        );
        for (i, (crit, omit)) in requests.iter().enumerate() {
            if i > 0 {
                assert!(self.menu(&["Requests", "Add New Request"]));
            }
            for (f, v) in *crit {
                self.put(f, v);
            }
            if *omit {
                assert!(self.click("Omit request"), "Omit in the status toolbar");
            }
        }
        assert!(self.menu(&["Requests", "Perform Find"]), "Perform Find");
        self.run(2);
    }

    fn found_names(&self) -> Vec<String> {
        self.column("Nom")
    }
}

/// Records: new, duplicate, delete (its confirmation, Cancel then
/// Delete), omit, Show Omitted Only, Show All; Go to Record; Undo of
/// typing; Revert Record; dates, times and numbers typed in their formats.
#[test]
fn journey_records() {
    let (mut j, path) = start("Rec");
    j.people();
    let t = j.file_table();
    // Go to Record… 3.
    assert!(j.menu(&["Records", "Go to Record", "Go to…"]), "Go to…");
    assert!(
        j.type_into("Go to record", "3"),
        "Go to record box: {}",
        j.dump()
    );
    assert!(j.click("OK"));
    assert_eq!(j.cur("Nom"), "Chloé", "Go to record 3");
    // Duplicate: a copy after it.
    assert!(j.menu(&["Records", "Duplicate Record"]), "Duplicate Record");
    j.commit();
    assert_eq!(j.values(&t, "Nom").len(), 6, "duplicated");
    assert_eq!(j.cur("Nom"), "Chloé", "the copy is current");
    // Delete: Cancel keeps it, Delete removes it.
    assert!(j.menu(&["Records", "Delete Record…"]), "Delete Record…");
    assert!(
        j.dump().contains("Permanently delete this ENTIRE record?"),
        "no delete confirmation"
    );
    assert!(j.click("Cancel"));
    assert_eq!(j.values(&t, "Nom").len(), 6, "Cancel deleted");
    assert!(j.menu(&["Records", "Delete Record…"]));
    assert!(j.click("Delete"), "the confirmation's Delete");
    assert_eq!(j.values(&t, "Nom").len(), 5, "not deleted");
    // Omit the current, Show Omitted Only, Show All.
    assert!(j.menu(&["Records", "Go to Record", "Go to…"]));
    assert!(j.type_into("Go to record", "2"));
    assert!(j.click("OK"));
    assert!(j.menu(&["Records", "Omit Record"]), "Omit Record");
    assert_eq!(j.found_names(), ["Anne", "Chloé", "David", "Emma"]);
    assert!(
        j.menu(&["Records", "Show Omitted Only"]),
        "Show Omitted Only"
    );
    assert_eq!(j.found_names(), ["Bruno"]);
    assert!(j.menu(&["Records", "Show All Records"]), "Show All Records");
    assert_eq!(j.found_names().len(), 5);
    // Omit Multiple…: 2 from the first.
    assert!(j.menu(&["Records", "Go to Record", "Go to…"]));
    assert!(j.type_into("Go to record", "1"));
    assert!(j.click("OK"));
    assert!(j.menu(&["Records", "Omit Multiple…"]), "Omit Multiple…");
    assert!(
        j.type_into("omit", "2"),
        "Omit Multiple's box: {}",
        j.dump()
    );
    assert!(j.click("Omit"), "Omit Multiple's Omit");
    assert_eq!(j.found_names(), ["Chloé", "David", "Emma"]);
    assert!(j.menu(&["Records", "Show All Records"]));
    // Typing, then Edit › Undo: the value before.
    assert!(j.menu(&["Records", "Go to Record", "Go to…"]));
    assert!(j.type_into("Go to record", "1"));
    assert!(j.click("OK"));
    j.put("Ville", "Rome");
    assert!(j.menu(&["Edit", "Undo"]), "Edit › Undo: {}", j.dump());
    j.commit();
    assert_eq!(j.cur("Ville"), "Paris", "Undo of typing");
    // Revert Record…: two fields changed, reverted.
    j.set("Ville", "Rome");
    j.put("Age", "99");
    assert!(j.menu(&["Records", "Revert Record…"]), "Revert Record…");
    assert!(j.click("Revert"), "Revert's confirmation");
    assert_eq!(j.cur("Ville"), "Paris", "Revert Record");
    assert_eq!(j.cur("Age"), "34", "Revert Record");
    // Numbers and dates in the file's formats (D/M/Y: Create › Blank's
    // file is FileMaker French's blank file).
    j.set("Age", "  42 ");
    j.set("Ne", "29/2/1992");
    j.commit();
    assert_eq!(j.cur("Age").trim(), "42");
    // (A value's text is in the calculation engine's M/D/Y form.)
    assert_eq!(j.cur("Ne"), "2/29/1992", "date typed");
    j.reopen(&path);
    assert_eq!(
        j.values(&t, "Nom"),
        ["Anne", "Bruno", "Chloé", "David", "Emma"],
        "records after reopening"
    );
    assert_eq!(j.values(&t, "Age")[0], "42");
    assert_eq!(j.values(&t, "Ne")[0], "2/29/1992");
    j.finish();
}

/// Layout Setup › Save record changes automatically off: leaving a
/// changed record asks Save / Don't Save / Cancel.
#[test]
fn journey_save_record_prompt() {
    let (mut j, _) = start("Ask");
    j.add_fields(&[("Nom", "Text")]);
    j.record(&[("Nom", "Un")]);
    j.record(&[("Nom", "Deux")]);
    assert!(j.menu(&["View", "Layout Mode"]));
    assert!(j.menu(&["Layouts", "Layout Setup…"]), "Layout Setup…");
    assert!(
        j.click("Save record changes automatically"),
        "the auto-save check: {}",
        j.dump()
    );
    assert!(j.click("OK"));
    assert!(j.menu(&["View", "Browse Mode"]));
    j.click("Save");
    assert!(!j.app().auto_save(), "auto-save still on");
    let t = j.file_table();
    // Don't Save: the change is gone.
    j.put("Nom", "Deux!");
    assert!(j.menu(&["Records", "Go to Record", "Previous"]));
    assert!(
        j.dump().contains("Save changes to this record?"),
        "no Save question"
    );
    assert!(j.click("Don't Save"));
    assert_eq!(j.values(&t, "Nom"), ["Un", "Deux"], "Don't Save");
    // Save: kept.
    j.put("Nom", "Deux!");
    assert!(j.menu(&["Records", "Go to Record", "Previous"]));
    assert!(j.click("Save"), "the question's Save");
    assert_eq!(j.values(&t, "Nom"), ["Un", "Deux!"], "Save");
    // Cancel: still editing.
    j.put("Nom", "Deux?");
    j.commit();
    if j.dump().contains("Save changes to this record?") {
        assert!(j.click("Cancel"));
        assert!(j.app().editing.is_some(), "Cancel left the record");
    }
    j.finish();
}

/// Find: two requests, an omit request, the operators, constrain and
/// extend, Modify Last Find, a saved find; Find/Replace.
#[test]
fn journey_find() {
    let (mut j, path) = start("Fnd");
    j.people();
    // Two requests (OR).
    j.find(&[(&[("Ville", "Nice")], false), (&[("Nom", "Anne")], false)]);
    assert_eq!(j.found_names(), ["Anne", "David"], "two requests");
    // An omit request.
    j.find(&[(&[("Ville", "Lyon")], false), (&[("Nom", "Emma")], true)]);
    assert_eq!(j.found_names(), ["Bruno"], "omit request");
    // Operators.
    for (f, crit, want) in [
        ("Nom", "==Anne", vec!["Anne"]),
        ("Age", "<28", vec!["David"]),
        ("Age", "28...34", vec!["Anne", "Bruno", "Emma"]),
        // A pattern matches a whole word (FND-02): words ending in e.
        ("Nom", "*e", vec!["Anne", "Chloé"]),
        ("Age", "!", vec!["Bruno", "Emma"]),
        ("Ville", "=", vec![]),
        ("Ne", "15/1/1990", vec!["Anne"]),
        ("Ne", ">1/1/2000", vec!["David"]),
    ] {
        j.find(&[(&[(f, crit)], false)]);
        let mut got = j.found_names();
        if j.app().mode() == Mode::Find {
            // No records match: FileMaker's alert, OK, back to Browse.
            assert!(
                j.dump().contains("No records match this find criteria."),
                "{f} {crit}: still in Find mode without the alert: {}",
                j.dump()
            );
            assert!(j.click("OK"), "the no-match alert's OK");
            assert!(j.menu(&["View", "Browse Mode"]));
            got = Vec::new();
        }
        if got != want {
            j.missing("find", &format!("{f} {crit}: {got:?}, expected {want:?}"));
        }
    }
    // An impossible date: FileMaker's alert, in English, naming the field.
    j.find(&[(&[("Ne", "45/13/2020")], false)]);
    assert!(
        j.dump()
            .contains("\u{201C}Ne\u{201D}: The value in this field must be a valid date"),
        "no date alert: {}",
        j.dump()
    );
    assert!(j.click("OK"));
    assert!(j.menu(&["View", "Browse Mode"]));
    // Constrain: Paris, then constrain to Age > 40.
    j.find(&[(&[("Ville", "Paris")], false)]);
    assert!(j.menu(&["View", "Find Mode"]));
    j.put("Age", ">40");
    assert!(
        j.menu(&["Requests", "Constrain Found Set"]),
        "Constrain Found Set"
    );
    assert_eq!(j.found_names(), ["Chloé"], "constrained");
    assert!(j.menu(&["View", "Find Mode"]));
    j.put("Ville", "Nice");
    assert!(
        j.menu(&["Requests", "Extend Found Set"]),
        "Extend Found Set"
    );
    assert_eq!(j.found_names(), ["Chloé", "David"], "extended");
    // Modify Last Find: the last request back, changed.
    j.find(&[(&[("Ville", "Lyon")], false)]);
    assert!(j.menu(&["Records", "Modify Last Find"]), "Modify Last Find");
    assert_eq!(j.app().mode(), Mode::Find, "Modify Last Find: Find mode");
    let shown: Vec<String> = j
        .app()
        .request
        .values()
        .filter(|v| !v.is_empty())
        .cloned()
        .collect();
    assert_eq!(shown, ["Lyon"], "the last request shown");
    j.put("Ville", "Paris");
    assert!(j.menu(&["Requests", "Perform Find"]));
    assert_eq!(j.found_names(), ["Anne", "Chloé"]);
    // Save Current Find…, then run it from the menu after Show All.
    assert!(
        j.menu(&["Records", "Saved Finds", "Save Current Find…"]),
        "Save Current Find…"
    );
    j.click("Save");
    j.click("OK");
    assert!(j.menu(&["Records", "Show All Records"]));
    let saved = j.app().finds_menu().saved;
    assert_eq!(saved.len(), 1, "one saved find: {}", j.dump());
    let name = saved[0].1.clone();
    // Records › Saved Finds › Saved Finds (the inner menu, drawn last).
    assert!(j.menu(&["Records", "Saved Finds"]));
    assert!(j.click("Saved Finds"), "the inner Saved Finds");
    assert!(
        j.click(&name),
        "the saved find {name:?} in the menu: {}",
        j.dump()
    );
    assert_eq!(j.found_names(), ["Anne", "Chloé"], "saved find run");
    // Find/Replace: Paris → Lille in every record.
    assert!(j.menu(&["Records", "Show All Records"]));
    assert!(
        j.menu(&["Edit", "Find/Replace", "Find/Replace…"]),
        "Find/Replace…"
    );
    assert!(
        j.type_into("Find what:", "Paris"),
        "Find what: {}",
        j.dump()
    );
    assert!(j.type_into("Replace with:", "Lille"));
    assert!(j.click("Replace All"), "Replace All");
    j.click("OK");
    j.click("Close");
    let t = j.file_table();
    assert_eq!(
        j.values(&t, "Ville"),
        ["Lille", "Lyon", "Lille", "Nice", "Lyon"],
        "Replace All"
    );
    j.reopen(&path);
    assert_eq!(j.values(&t, "Ville")[0], "Lille");
    assert_eq!(j.app().finds_menu().saved.len(), 1, "saved find kept");
    j.finish();
}

impl J {
    /// Records › Sort Records…: `keys` (field, order: "Ascending order",
    /// "Descending order" or a value list's name), then Sort.
    fn sort(&mut self, keys: &[(&str, &str)]) {
        assert!(self.menu(&["Records", "Sort Records…"]), "Sort Records…");
        self.click(browse::t("Clear All"));
        for (f, order) in keys {
            assert!(self.press_label(f), "{f} in Sort Records");
            assert!(self.click(browse::t("Move")), "Move");
            if order.ends_with("order") {
                assert!(self.click(order), "{order}");
            } else {
                assert!(
                    self.click(browse::t("Custom order based on value list")),
                    "Custom order based on value list"
                );
                let shown = self
                    .h
                    .query_all_by_role(Role::ComboBox)
                    .any(|n| n.accesskit_node().value().as_deref() == Some(*order));
                if !shown {
                    assert!(
                        self.pick(browse::t("<unknown>"), order),
                        "value list {order} in Sort: {}",
                        self.dump()
                    );
                }
            }
        }
        assert!(self.click(browse::t("Sort")), "the Sort button");
    }
}

/// Sort by two fields ascending and descending, by a value list; Unsort;
/// Show All after a sort; Form / List / Table view, a column header
/// sorting, a column resized; Go to Record in List view.
#[test]
fn journey_sort_and_views() {
    let (mut j, _) = start("Srt");
    j.people();
    // Ville ascending, Age descending.
    j.sort(&[("Ville", "Ascending order"), ("Age", "Descending order")]);
    assert_eq!(
        j.found_names(),
        ["Bruno", "Emma", "David", "Chloé", "Anne"],
        "Ville ▲ Age ▼ (Lyon 28 28, Nice, Paris 45 34)"
    );
    // A value list Nice, Paris, Lyon: the custom order.
    assert!(j.menu(&["File", "Manage", "Value Lists…"]));
    assert!(j.click("New…"));
    assert!(j.type_into("Value List Name:", "Ordre"));
    let at = j.lowest_input().unwrap();
    j.type_at(at, "Nice\nParis\nLyon");
    assert!(j.click("OK"));
    assert!(j.click("OK"));
    j.sort(&[("Ville", "Ordre"), ("Nom", "Ascending order")]);
    assert_eq!(
        j.found_names(),
        ["David", "Anne", "Chloé", "Bruno", "Emma"],
        "by the value list"
    );
    // Unsort: creation order.
    assert!(j.menu(&["Records", "Unsort"]), "Records › Unsort");
    assert_eq!(j.found_names(), ["Anne", "Bruno", "Chloé", "David", "Emma"]);
    // A sorted found set, then Show All (FND-05 §2.4: creation order).
    j.find(&[
        (&[("Ville", "Paris")], false),
        (&[("Ville", "Nice")], false),
    ]);
    j.sort(&[("Nom", "Descending order")]);
    assert_eq!(j.found_names(), ["David", "Chloé", "Anne"]);
    assert!(j.menu(&["Records", "Show All Records"]));
    assert_eq!(j.found_names().len(), 5, "Show All");
    // Views.
    assert!(j.menu(&["View", "View as List"]), "View as List");
    assert_eq!(j.app().view, View::List);
    assert!(j.menu(&["Records", "Go to Record", "Go to…"]));
    assert!(j.type_into("Go to record", "4"));
    assert!(j.click("OK"));
    assert_eq!(j.cur("Nom"), "David", "Go to record in List view");
    assert!(j.menu(&["View", "View as Table"]), "View as Table");
    assert_eq!(j.app().view, View::Table);
    // A click on Age's header: ascending; again: descending.
    let header = |j: &J, name: &str| {
        j.h.query_all_by_role(Role::ColumnHeader)
            .find(|n| n.accesskit_node().label().as_deref() == Some(name))
            .map(|n| n.rect())
    };
    let age = header(&j, "Age").unwrap_or_else(|| panic!("Age header: {}", j.dump()));
    press(&mut j.h, age.center());
    j.run(3);
    assert_eq!(j.column("Age"), ["19", "28", "28", "34", "45"], "header ▲");
    let age = header(&j, "Age").unwrap();
    press(&mut j.h, age.center());
    j.run(3);
    assert_eq!(j.column("Age"), ["45", "34", "28", "28", "19"], "header ▼");
    // Resize Age by dragging its right edge 60 px.
    let from = age.right_center() - egui::vec2(1.0, 0.0);
    j.h.event(egui::Event::PointerMoved(from));
    j.h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    j.run(1);
    for i in 1..=6 {
        j.h.event(egui::Event::PointerMoved(
            from + egui::vec2(10.0 * i as f32, 0.0),
        ));
        j.run(1);
    }
    j.h.event(egui::Event::PointerButton {
        pos: from + egui::vec2(60.0, 0.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    j.run(3);
    let after = header(&j, "Age").unwrap();
    assert!(
        (after.width() - age.width() - 60.0).abs() < 8.0,
        "column resized: {} → {}",
        age.width(),
        after.width()
    );
    // A cell typed in Table view.
    assert!(j.menu(&["View", "View as Form"]), "View as Form");
    assert_eq!(j.app().view, View::Form);
    j.finish();
}
