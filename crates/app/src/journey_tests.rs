//! The from-scratch user journey (docs/USABILITY.md): a new file built
//! and used ONLY through the UI — menus, dialogs, clicks and typing, as a
//! user would. Engine state is read only to check results.
//!
//! A step the UI cannot do fails: an `assert!` naming the capability when
//! later steps need it, else [`J::missing`], which records the gap and
//! lets the journey go on; the test fails at the end listing every gap.
//! A gap is never worked around with an API call. If a gap cannot be
//! closed, mark the test `#[ignore = "journey: N gaps, see
//! docs/USABILITY.md"]`.
//!
//! One boundary: the OS file dialogs (File › Save of a new file, File ›
//! Open) are native windows a kittest cannot drive. The test gives Save
//! the path the user would type there, and reopens the file from the
//! Launch Center's Recent list, which is in-app UI.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use fmp12::layouts::kind as K;
use fmp12::scripts::StepParams;

use super::*;

/// The harness and the gaps found so far.
pub(crate) struct J {
    pub(crate) h: Harness<'static, App>,
    pub(crate) gaps: Vec<String>,
    /// Folders removed by [`J::finish`].
    pub(crate) tmp: Vec<std::path::PathBuf>,
}

pub(crate) fn press(h: &mut Harness<'_, App>, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(2);
}

impl J {
    pub(crate) fn run(&mut self, n: usize) {
        self.h.run_steps(n);
    }

    /// Records a capability the UI lacks.
    pub(crate) fn missing(&mut self, step: &str, what: &str) {
        self.gaps.push(format!("step {step}: {what}"));
    }

    /// The enabled control labelled exactly `label`, drawn last (the
    /// dialog on top), clicked.
    pub(crate) fn click(&mut self, label: &str) -> bool {
        let n = self
            .h
            .query_all_by_label(label)
            .rfind(|n| !n.accesskit_node().is_disabled());
        let Some(n) = n else { return false };
        n.click();
        self.run(4);
        true
    }

    /// A mouse click on the control labelled `label` (drawn last).
    pub(crate) fn press_label(&mut self, label: &str) -> bool {
        let Some(r) = self.text_rect(label) else {
            return false;
        };
        press(&mut self.h, r.center());
        self.run(2);
        true
    }

    /// Like [`Self::click`], the label containing `part`.
    pub(crate) fn click_contains(&mut self, part: &str) -> bool {
        let n = self
            .h
            .query_all_by_label_contains(part)
            .rfind(|n| !n.accesskit_node().is_disabled());
        let Some(n) = n else { return false };
        n.click();
        self.run(4);
        true
    }

    /// A menu path: the top menu, submenus, then the item (its label
    /// starts with the last part; the shortcut follows it).
    pub(crate) fn menu(&mut self, path: &[&str]) -> bool {
        for (i, p) in path.iter().enumerate() {
            let last = i + 1 == path.len();
            let found = self
                .h
                .query_all_by_label_contains(p)
                .filter(|n| !n.accesskit_node().is_disabled())
                .filter(|n| {
                    n.accesskit_node()
                        .label()
                        .is_some_and(|l| l.starts_with(p) && (last || l.len() == p.len()))
                })
                .min_by_key(|n| n.accesskit_node().label().map_or(0, |l| l.len()));
            let Some(n) = found else {
                // Close what was opened.
                self.h.key_press(egui::Key::Escape);
                self.run(2);
                return false;
            };
            n.click();
            self.run(3);
        }
        true
    }

    /// Clicks at `at`, selects all and types `text`.
    pub(crate) fn type_at(&mut self, at: egui::Pos2, text: &str) {
        press(&mut self.h, at);
        self.h
            .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        self.run(1);
        self.h.event(egui::Event::Text(text.into()));
        self.run(2);
    }

    /// The text box to the right of label `label` (on its row).
    pub(crate) fn input_right_of(&self, label: &str) -> Option<egui::Pos2> {
        let l = self.text_rect(label)?;
        self.inputs()
            .into_iter()
            .filter(|r| r.center().y > l.top() - 4.0 && r.center().y < l.bottom() + 4.0)
            .filter(|r| r.left() >= l.right() - 2.0)
            .min_by(|a, b| a.left().total_cmp(&b.left()))
            .map(|r| r.center())
    }

    /// Types into the text box labelled `label`, or right of the label.
    pub(crate) fn type_into(&mut self, label: &str, text: &str) -> bool {
        let own = self
            .h
            .query_all_by_role(Role::TextInput)
            .rfind(|n| n.accesskit_node().label().as_deref() == Some(label))
            .map(|n| n.rect().center());
        let Some(at) = own.or_else(|| self.input_right_of(label)) else {
            return false;
        };
        self.type_at(at, text);
        true
    }

    /// The multi-line text box drawn last (the front dialog's).
    pub(crate) fn lowest_input(&self) -> Option<egui::Pos2> {
        self.h
            .query_all_by_role(Role::MultilineTextInput)
            .next_back()
            .map(|n| n.rect().center())
    }

    /// Opens the drop-down showing `value` (the last one drawn) and picks
    /// `option`.
    pub(crate) fn pick(&mut self, value: &str, option: &str) -> bool {
        let n = self
            .h
            .query_all_by_role(Role::ComboBox)
            .rfind(|n| n.accesskit_node().value().as_deref() == Some(value));
        let Some(n) = n else { return false };
        n.click();
        self.run(3);
        self.click(option)
    }

    /// The drop-down nearest below or right of label `label`; picks `option`.
    pub(crate) fn pick_near(&mut self, label: &str, option: &str) -> bool {
        let Some(l) = self.text_rect(label) else {
            return false;
        };
        let n = self
            .h
            .query_all_by_role(Role::ComboBox)
            .filter(|n| n.rect().center().y > l.top() - 4.0)
            .min_by(|a, b| {
                let d = |r: egui::Rect| r.center().distance(l.center());
                d(a.rect()).total_cmp(&d(b.rect()))
            });
        let Some(n) = n else { return false };
        n.click();
        self.run(3);
        self.click(option)
    }

    /// The rect of the last node showing `text` (a label or a button).
    pub(crate) fn text_rect(&self, text: &str) -> Option<egui::Rect> {
        self.h
            .root()
            .query_all(egui_kittest::kittest::by())
            .rfind(|n| {
                let a = n.accesskit_node();
                a.label().as_deref() == Some(text)
                    || (a.role() == Role::Label && a.value().as_deref() == Some(text))
            })
            .map(|n| n.rect())
    }

    /// Every text box (single and multi-line).
    pub(crate) fn inputs(&self) -> Vec<egui::Rect> {
        self.h
            .root()
            .query_all(egui_kittest::kittest::by())
            .filter(|n| {
                matches!(
                    n.accesskit_node().role(),
                    Role::TextInput | Role::MultilineTextInput
                )
            })
            .map(|n| n.rect())
            .collect()
    }

    pub(crate) fn app(&self) -> &App {
        self.h.state()
    }

    pub(crate) fn db(&self) -> &engine::Database {
        &self.app().doc.as_ref().unwrap().db
    }

    pub(crate) fn table(&self, name: &str) -> Option<&engine::Table> {
        self.db().tables.iter().find(|t| t.name == name)
    }

    pub(crate) fn values(&self, table: &str, field: &str) -> Vec<String> {
        let Some(t) = self.table(table) else {
            return Vec::new();
        };
        let Some(f) = t.field_by_name(field) else {
            return Vec::new();
        };
        (0..t.records.len())
            .map(|r| self.db().value(t.id, r, f.id).to_text())
            .collect()
    }

    pub(crate) fn layout_name(&self) -> String {
        let a = self.app();
        a.doc
            .as_ref()
            .and_then(|d| d.layouts.get(a.layout))
            .map(|l| l.name.clone())
            .unwrap_or_default()
    }

    pub(crate) fn global(&self, name: &str) -> Option<String> {
        let g = &self.app().engine.as_ref()?.session.globals;
        g.get(&(name.into(), 1)).map(|v| v.to_text())
    }

    /// The canvas point at layout coordinates (Layout mode).
    pub(crate) fn canvas(&self, x: f32, y: f32) -> Option<egui::Pos2> {
        let o = self.app().designer.as_ref()?.canvas_origin;
        Some(o + egui::vec2(x, y))
    }

    /// A click with the current layout tool at layout (x, y).
    pub(crate) fn draw_at(&mut self, x: f32, y: f32) {
        if let Some(at) = self.canvas(x, y) {
            press(&mut self.h, at);
            self.run(3);
        }
    }

    /// The text boxes of Browse mode's content area, top to bottom.
    pub(crate) fn content_inputs(&self) -> Vec<egui::Pos2> {
        let mut v: Vec<egui::Pos2> = self
            .inputs()
            .into_iter()
            .filter(|r| r.top() > 125.0)
            .map(|r| r.center())
            .collect();
        v.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        v
    }
}

/// The journey. See the module comment and docs/USABILITY.md.
#[test]
fn from_scratch_user_journey() {
    let mut j = J::new();

    // ---- 1. Launch Center › Create › Blank --------------------------------
    j.click("Create");
    let blank =
        j.h.query_all_by_label("Blank")
            .find(|n| n.rect().left() < 400.0)
            .map(|n| n.rect().center());
    if let Some(at) = blank {
        press(&mut j.h, at);
    }
    let create =
        j.h.query_all_by_label("Create")
            .find(|n| n.rect().left() > 400.0)
            .map(|n| n.rect().center());
    // APP-14: « Enregistrer sous » first (answered here), the file
    // written at once, Manage Database open on it.
    let dir = std::env::temp_dir().join(format!("bc_journey_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Journey.fmp12");
    crate::launch::SAVE_AS.with(|s| *s.borrow_mut() = Some(path.clone()));
    if let Some(at) = create {
        press(&mut j.h, at);
        j.run(4);
    }
    assert!(
        j.app().doc.is_some(),
        "step 1: Launch Center › Create › Blank made no file"
    );
    if j.app().doc.as_ref().unwrap().name != "Journey" || !path.exists() {
        j.missing("1", "the blank file is not named and written at creation");
    }
    // Its Manage Database, closed: step 2 opens it from the menu.
    j.h.state_mut().manage_db = None;
    j.run(2);

    // ---- 2. File › Manage › Database… -------------------------------------
    assert!(
        j.menu(&["File", "Manage", "Database…"]),
        "step 2: File › Manage › Database… missing or greyed"
    );
    assert!(
        j.app().manage_db.is_some(),
        "step 2: no Manage Database dialog"
    );
    // Two tables.
    assert!(j.click("Tables"), "step 2: no Tables tab");
    for t in ["Clients", "Factures"] {
        assert!(j.type_into("Name:", t), "step 2: no table Name box");
        assert!(j.click("Create"), "step 2: no Create button for tables");
    }
    assert!(
        j.h.query_all_by_label("Clients").next().is_some()
            && j.h.query_all_by_label("Factures").next().is_some(),
        "step 2: tables not listed after Create"
    );
    // Fields of Clients.
    assert!(j.click("Fields"), "step 2: no Fields tab");
    assert!(
        j.pick_near("Table:", "Clients"),
        "step 2: no table menu in Fields"
    );
    let field = |j: &mut J, name: &str, ty: &str| {
        let cur_ty =
            j.h.query_all_by_role(Role::ComboBox)
                .filter_map(|n| n.accesskit_node().value())
                .find(|v| {
                    [
                        "Text",
                        "Number",
                        "Date",
                        "Time",
                        "Timestamp",
                        "Container",
                        "Calculation",
                        "Summary",
                    ]
                    .contains(&v.as_str())
                })
                .unwrap_or_default();
        assert!(j.type_into("Name:", name), "step 2: no field Name box");
        if cur_ty != ty {
            assert!(j.pick(&cur_ty, ty), "step 2: no Type menu entry {ty}");
        }
        assert!(j.click("Create"), "step 2: no Create button for fields");
    };
    field(&mut j, "Nom", "Text");
    field(&mut j, "Id", "Number");
    // Id: auto-enter serial.
    assert!(j.click("Options…"), "step 2: Options… greyed for Id");
    assert!(j.click("Serial number"), "step 2: no Serial number option");
    assert!(j.click("OK"), "step 2: no OK in field options");
    // NomMaj = Upper ( Nom ): Create opens Specify Calculation.
    field(&mut j, "NomMaj", "Calculation");
    let at = j.lowest_input().expect("step 2: no calculation text box");
    j.type_at(at, "Upper ( Nom )");
    assert!(j.click("OK"), "step 2: no OK in Specify Calculation");
    // Factures.
    assert!(
        j.pick_near("Table:", "Factures"),
        "step 2: no table menu in Fields"
    );
    field(&mut j, "ClientId", "Number");
    field(&mut j, "Montant", "Number");
    field(&mut j, "Total", "Summary");
    // The field picked in « Available Fields » (VIS-41).
    if !j.click("Total of") || !j.click("Montant") {
        j.missing("2", "summary options: Total of a field");
    }
    assert!(j.click("OK"), "step 2: no OK in summary options");
    // Relationship Clients::Id = Factures::ClientId.
    assert!(j.click("Relationships"), "step 2: no Relationships tab");
    assert!(
        j.click("Add Relationship"),
        "step 2: no Add Relationship button"
    );
    let tos: Vec<String> =
        j.h.query_all_by_role(Role::ComboBox)
            .filter_map(|n| n.accesskit_node().value())
            .collect();
    // Right side first (left and right would both be Clients otherwise).
    if tos.len() >= 2 {
        let (l, r) = (tos[tos.len() - 2].clone(), tos[tos.len() - 1].clone());
        assert!(j.pick(&r, "Factures"), "step 2: relationship right table");
        assert!(j.pick(&l, "Clients"), "step 2: relationship left table");
    }
    assert!(
        j.press_label("Id"),
        "step 2: Id not listed in Edit Relationship"
    );
    assert!(
        j.press_label("ClientId"),
        "step 2: ClientId not listed in Edit Relationship"
    );
    assert!(j.click("Add"), "step 2: no Add in Edit Relationship");
    let allow = "Allow creation of records in this table via this relationship";
    let right =
        j.h.query_all_by_label(allow)
            .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
            .map(|n| n.rect().center());
    match right {
        Some(at) => press(&mut j.h, at),
        None => j.missing("2", "allow creation via relationship"),
    }
    assert!(j.click("OK"), "step 2: Edit Relationship OK greyed");
    assert!(j.click("OK"), "step 2: Manage Database OK");
    j.run(3);
    assert!(
        j.app().manage_db.is_none(),
        "step 2: Manage Database still open"
    );
    {
        let db = j.db();
        let c = j.table("Clients").expect("Clients");
        let f = j.table("Factures").expect("Factures");
        for n in ["Nom", "Id", "NomMaj"] {
            assert!(c.field_by_name(n).is_some(), "step 2: Clients::{n}");
        }
        for n in ["ClientId", "Montant", "Total"] {
            assert!(f.field_by_name(n).is_some(), "step 2: Factures::{n}");
        }
        let id = c.field_by_name("Id").unwrap();
        assert!(id.def.auto_serial(), "step 2: Id has no serial");
        let rel = db.relationships.iter().find(|r| {
            r.predicates.iter().any(|p| {
                p.left_field == id.id && p.right_field == f.field_by_name("ClientId").unwrap().id
            })
        });
        assert!(rel.is_some(), "step 2: no Clients::Id = Factures::ClientId");
    }

    // ---- 3. File › Manage › Value Lists… -----------------------------------
    assert!(
        j.menu(&["File", "Manage", "Value Lists…"]),
        "step 3: File › Manage › Value Lists… missing"
    );
    assert!(j.click("New…"), "step 3: no New… button");
    assert!(
        j.type_into("Value List Name:", "Villes"),
        "step 3: no name box"
    );
    let at = j.lowest_input().expect("step 3: no custom values box");
    j.type_at(at, "Paris\nLyon");
    assert!(j.click("OK"), "step 3: Edit Value List OK");
    assert!(j.click("OK"), "step 3: Manage Value Lists OK");
    let vl = j
        .db()
        .value_lists
        .iter()
        .find(|v| v.name == "Villes")
        .map(|v| v.id);
    assert!(vl.is_some(), "step 3: value list not created");
    let vl = vl.unwrap();
    assert_eq!(
        j.db().value_list_values(vl),
        ["Paris", "Lyon"],
        "step 3: values"
    );

    // The Clients layout needs a field for the popup: Ville (text).
    assert!(j.menu(&["File", "Manage", "Database…"]));
    // APP-05 v1.2 §2.6: it reopens on the tab last left (Relationships).
    assert!(j.click("Fields"), "the Fields tab");
    assert!(j.pick_near("Table:", "Clients"));
    field(&mut j, "Ville", "Text");
    assert!(j.click("OK"));
    j.run(3);

    // ---- 5 (before 4: the button runs it). Script Workspace ----------------
    assert!(
        j.menu(&["Scripts", "Script Workspace…"]),
        "step 5: Scripts › Script Workspace… missing"
    );
    assert!(j.app().workspace.open, "step 5: workspace not open");
    assert!(j.click("New Script"), "step 5: no New Script button");
    j.h.event(egui::Event::Text("Bouton".into()));
    j.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    j.h.event(egui::Event::Text("Bouton".into()));
    j.h.key_press(egui::Key::Enter);
    j.run(2);
    let add_step = |j: &mut J, id: u16| {
        let name = workspace::step_label(id).unwrap();
        j.h.get_by_label(workspace::tw("Find Step")).focus();
        j.run(1);
        j.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        j.h.get_by_label(workspace::tw("Find Step"))
            .type_text(&name.to_lowercase());
        j.run(2);
        let ok = j.click(name);
        assert!(ok, "step 5: step {name} not in the palette");
    };
    let retype = |j: &mut J, label: &str, text: &str| -> bool {
        let Some(n) = j.h.query_all_by_label(label).next_back() else {
            return false;
        };
        n.focus();
        j.run(1);
        j.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        j.run(1);
        j.h.get_all_by_label(label)
            .next_back()
            .unwrap()
            .type_text(text);
        j.run(1);
        j.h.key_press(egui::Key::Enter);
        j.run(2);
        true
    };
    use fmp12::scripts::id as sid;
    add_step(&mut j, sid::SET_ERROR_CAPTURE);
    add_step(&mut j, sid::SET_VARIABLE);
    if !(retype(&mut j, tr("Name:"), "$$p")
        && retype(&mut j, tr("Value:"), "Get ( ScriptParameter )"))
    {
        j.missing("5", "Set Variable options in the step editor");
    }
    add_step(&mut j, sid::GO_TO_RECORD);
    add_step(&mut j, sid::SHOW_CUSTOM_DIALOG);
    // Its options dialog (VIS-31); the button labels are calculations.
    let opened = j.click(workspace::tw("Options…"));
    if !(opened
        && retype(&mut j, workspace::tw("Title"), "\"Hi\"")
        && retype(&mut j, workspace::tw("Message"), "$$p")
        && retype(&mut j, workspace::tw("Default Button"), "\"OK\"")
        && j.click("OK"))
    {
        j.missing("5", "Show Custom Dialog options in the step editor");
    }
    {
        let ws = &j.app().workspace;
        let s = ws.scripts.iter().find(|s| s.name == "Bouton");
        assert!(
            s.is_some(),
            "step 5: script not named Bouton: {:?}",
            ws.scripts.iter().map(|s| &s.name).collect::<Vec<_>>()
        );
        let ids: Vec<u16> = s.unwrap().steps.iter().map(|s| s.id).collect();
        assert_eq!(
            ids,
            [
                sid::SET_ERROR_CAPTURE,
                sid::SET_VARIABLE,
                sid::GO_TO_RECORD,
                sid::SHOW_CUSTOM_DIALOG
            ],
            "step 5: steps"
        );
        let st = &s.unwrap().steps;
        assert_eq!(
            st[0].params,
            StepParams::Switch(true),
            "step 5: Set Error Capture [On]"
        );
        assert!(
            matches!(&st[1].params, StepParams::SetVariable { name, value: Some(_), .. } if name == "$$p"),
            "step 5: Set Variable {:?}",
            st[1].params
        );
        assert!(
            matches!(
                &st[2].params,
                StepParams::GoToRecord {
                    dest: fmp12::scripts::RecordDest::Next,
                    ..
                }
            ),
            "step 5: Go to Record [Next] {:?}",
            st[2].params
        );
    }
    // A folder, the script moved into it.
    assert!(j.click("New Folder"), "step 5: no New Folder");
    j.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    j.h.event(egui::Event::Text("Outils".into()));
    j.h.key_press(egui::Key::Enter);
    j.run(2);
    let order = |j: &J| -> Vec<String> {
        j.app()
            .workspace
            .scripts
            .iter()
            .map(|s| s.name.clone())
            .collect()
    };
    // The folder is after the script: the script moves down into it.
    assert!(j.click("Bouton"), "step 5: script not listed");
    // Edit › Move Down in the workspace's own menu bar.
    workspace::click_menu(&mut j.h, "Edit", "Move Down");
    let o = order(&j);
    let f = o.iter().position(|n| n == "Outils");
    let s = o.iter().position(|n| n == "Bouton");
    assert!(
        matches!((f, s), (Some(f), Some(s)) if s == f + 1),
        "step 5: script not in the folder: {o:?}"
    );
    // Save the scripts and close the workspace.
    workspace::click_menu(&mut j.h, "File", "Save");
    let saved = j
        .app()
        .engine
        .as_ref()
        .is_some_and(|e| e.scripts.iter().any(|s| s.name == "Bouton"));
    assert!(
        saved,
        "step 5: the workspace's Save did not save the script"
    );
    // Its window's close box.
    j.close_window("Script Workspace");
    if j.app().workspace.open {
        j.missing("5", "closing the Script Workspace window");
    }

    // ---- 4. Layout mode on Clients -----------------------------------------
    // Browse: the layout menu of the status toolbar.
    let cur = j.layout_name();
    if cur != "Clients" {
        assert!(
            j.pick(&cur, "Clients"),
            "step 4: no layout menu to reach Clients"
        );
    }
    assert_eq!(j.layout_name(), "Clients", "step 4: not on Clients");
    assert!(
        j.menu(&["View", "Layout Mode"]),
        "step 4: View › Layout Mode missing"
    );
    assert!(j.app().designer.is_some(), "step 4: not in Layout mode");
    let objects = |j: &J| -> Vec<fmp12::layouts::LayoutObject> {
        j.app().designer.as_ref().unwrap().layout.objects.clone()
    };
    let n0 = objects(&j).len();
    // Fields: the Field tool, a click on the canvas, Specify Field.
    for (i, name) in ["Nom", "Id", "NomMaj", "Ville"].into_iter().enumerate() {
        assert!(j.click(tr("Field/Control tool")), "step 4: no Field tool");
        j.draw_at(200.0, 130.0 + 50.0 * i as f32);
        assert!(j.click(name), "step 4: {name} not in Specify Field");
        assert!(j.click("OK"), "step 4: Specify Field OK");
    }
    let placed = objects(&j).iter().filter(|o| o.kind == K::FIELD).count();
    assert!(
        placed >= 4,
        "step 4: {placed} fields placed ({n0} objects before)"
    );
    // A portal onto Factures with Montant.
    assert!(j.click(tr("Portal tool")), "step 4: no Portal tool");
    j.draw_at(200.0, 340.0);
    assert!(
        j.pick("<Select>", "Factures"),
        "step 4: Factures not offered in Portal Setup"
    );

    assert!(j.click("OK"), "step 4: Portal Setup OK");
    // Then « Ajouter des rubriques à la table externe » (VIS-44): Montant
    // is below the list's fold (the standard fields first), scrolled to.
    if let Some(r) = j.text_rect("::ClientId") {
        j.h.event(egui::Event::PointerMoved(r.center()));
        j.h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -200.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        j.run(6);
    }
    assert!(
        j.press_label("::Montant"),
        "step 4: Montant not offered in Add Fields to Portal"
    );
    assert!(
        j.click(tr("Move")),
        "step 4: Add Fields to Portal's Ajouter"
    );
    assert!(j.click("OK"), "step 4: Add Fields to Portal OK");
    let portal = objects(&j)
        .iter()
        .find(|o| o.kind == K::PORTAL)
        .map(|o| o.id);
    assert!(portal.is_some(), "step 4: no portal");
    // Ville as a pop-up menu on Villes (Inspector › Data).
    let ville = {
        let ds = j.app().designer.as_ref().unwrap();
        let d = j.app().doc.as_ref().unwrap();
        let c = d.db.tables.iter().find(|t| t.name == "Clients").unwrap();
        let f = c.field_by_name("Ville").unwrap().id;
        ds.layout
            .objects
            .iter()
            .find(|o| o.kind == K::FIELD && o.field.is_some_and(|x| x.1 == u64::from(f)))
            .map(|o| (o.id, j.app().designer.as_ref().unwrap().layout.absolute(o)))
    };
    let (ville_id, b) = ville.expect("step 4: Ville not on the layout");
    let at = j
        .canvas(
            (b.left as f32 + b.right as f32) / 2.0,
            (b.top as f32 + b.bottom as f32) / 2.0,
        )
        .unwrap();
    press(&mut j.h, at);
    if j.app().designer.as_ref().unwrap().selection() != [ville_id] {
        j.missing("4", "selecting a field with a click on the canvas");
    }
    assert!(j.click(tr("Data")), "step 4: no Inspector Data tab");
    // The Field section opens (VIS-29 shows it closed).
    assert!(
        j.click(crate::design::panes::t("Field")),
        "step 4: no Field section"
    );
    assert!(
        j.pick(tr("Edit box"), tr("Pop-up menu")),
        "step 4: no control style menu"
    );
    assert!(j.pick(tr("<None>"), "Villes"), "step 4: no value list menu");
    {
        let ds = j.app().designer.as_ref().unwrap();
        let o = ds.layout.objects.iter().find(|o| o.id == ville_id).unwrap();
        assert_eq!((o.display, o.value_list), (2, Some(vl)), "step 4: popup");
    }
    // A button running Bouton with a parameter.
    assert!(j.click(tr("Button tool")), "step 4: no Button tool");
    j.draw_at(450.0, 130.0);
    let button = j.app().designer.as_ref().unwrap().controls.button;
    assert!(button.is_some(), "step 4: no Button Setup");
    let button = button.unwrap();
    if !j.type_into("Label", "Go") {
        j.missing("4", "button label");
    }
    assert!(
        j.pick("Do Nothing", "Perform Script"),
        "step 4: no Perform Script action"
    );
    assert!(j.click("Bouton"), "step 4: Bouton not in Specify Script");
    let at = j.input_right_of("Optional script parameter:").or_else(|| {
        let l = j.text_rect("Optional script parameter:")?;
        j.inputs()
            .into_iter()
            .filter(|r| r.top() >= l.bottom() - 2.0)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .map(|r| r.center())
    });
    match at {
        Some(at) => j.type_at(at, "\"abc\""),
        None => j.missing("4", "script parameter box in Specify Script"),
    }
    assert!(j.click("OK"), "step 4: Specify Script OK");
    {
        let ds = j.app().designer.as_ref().unwrap();
        let o = ds.layout.objects.iter().find(|o| o.id == button).unwrap();
        assert!(
            matches!(
                o.button.as_ref().map(|s| &s.params),
                Some(StepParams::PerformScript {
                    script: Some(_),
                    parameter: Some(_)
                })
            ),
            "step 4: button action {:?}",
            o.button
        );
    }
    // Close the palette (its × is drawn inside, VIS-16).
    j.click("Close ×");
    if j.app().designer.as_ref().unwrap().controls.button.is_some() {
        j.missing("4", "closing the Button Setup popover");
    }
    // A tab control with two tabs.
    assert!(
        j.click(tr("Tab control tool")),
        "step 4: no Tab control tool"
    );
    j.draw_at(560.0, 340.0);
    for name in ["Un", "Deux"] {
        // The name box is named as its caption (VIS-47).
        if !j.type_into("Tab Name", name) {
            j.missing("4", "tab name box in Tab Control Setup");
            break;
        }
        assert!(
            j.click(design::controls_ui::t("Create")),
            "step 4: tab Create"
        );
    }
    assert!(j.click("OK"), "step 4: Tab Control Setup OK greyed");
    assert!(
        objects(&j).iter().any(|o| o.kind == K::TAB_CONTROL),
        "step 4: no tab control"
    );
    // Layouts › Save Layout.
    assert!(
        j.menu(&["Layouts", "Save Layout"]),
        "step 4: Layouts › Save Layout"
    );

    // ---- 6. Browse mode ----------------------------------------------------
    assert!(
        j.menu(&["View", "Browse Mode"]),
        "step 6: View › Browse Mode"
    );
    if j.app().designer.is_some() {
        j.click("Save");
    }
    assert!(j.app().designer.is_none(), "step 6: still in Layout mode");
    for name in ["Alice", "Bruno"] {
        assert!(
            j.menu(&["Records", "New Record"]),
            "step 6: Records › New Record"
        );
        let inputs = j.content_inputs();
        assert!(!inputs.is_empty(), "step 6: no field boxes in Browse");
        j.type_at(inputs[0], name);
        j.h.key_press(egui::Key::Tab);
        j.run(2);
    }
    let noms = j.values("Clients", "Nom");
    assert_eq!(noms, ["Alice", "Bruno"], "step 6: names typed");
    assert_eq!(j.values("Clients", "Id"), ["1", "2"], "step 6: serials");
    assert_eq!(
        j.values("Clients", "NomMaj"),
        ["ALICE", "BRUNO"],
        "step 6: calculation"
    );
    // Two invoices through the portal's creation row (on Bruno).
    for m in ["10", "32"] {
        let inputs = j.content_inputs();
        // The portal's last (empty) row: its lowest text box.
        let low = inputs.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        let at = *inputs.iter().find(|p| (p.y - low).abs() < 1.0).unwrap();
        j.type_at(at, m);
        j.h.key_press(egui::Key::Enter);
        j.run(3);
    }
    let montants = j.values("Factures", "Montant");
    if montants != ["10", "32"] {
        j.missing(
            "6",
            &format!("invoices through the portal's creation row: {montants:?}"),
        );
    }
    let ids = j.values("Factures", "ClientId");
    if ids != ["2", "2"] {
        j.missing("6", &format!("portal row keys: {ids:?}"));
    }
    // The popup: Ville ← Lyon.
    if j.pick("", "Lyon") {
        j.run(2);
    }
    let villes = j.values("Clients", "Ville");
    if !villes.contains(&"Lyon".to_string()) {
        j.missing(
            "6",
            &format!("picking a value from the pop-up menu: {villes:?}"),
        );
    }

    // ---- 7. Find, sort, show all ------------------------------------------
    assert!(j.menu(&["View", "Find Mode"]), "step 7: View › Find Mode");
    let inputs = j.content_inputs();
    assert!(!inputs.is_empty(), "step 7: no find request boxes");
    j.type_at(inputs[0], "Alice");
    j.h.key_press(egui::Key::Enter);
    j.run(4);
    let t = j.table("Clients").unwrap().id;
    let found = j.app().found.get(&j.app().on(t)).cloned();
    assert_eq!(found, Some(vec![0]), "step 7: find Alice");
    assert!(
        j.menu(&["Records", "Show All Records"]),
        "step 7: Show All Records"
    );
    assert!(
        j.menu(&["Records", "Sort Records…"]),
        "step 7: Sort Records…"
    );
    assert!(j.press_label("Nom"), "step 7: Nom in Sort");
    assert!(j.click(browse::t("Move")), "step 7: Move");
    assert!(j.click(browse::t("Descending order")), "step 7: Descending");
    assert!(j.click(browse::t("Sort")), "step 7: Sort button");
    let sorted = j.app().found.get(&j.app().on(t)).cloned();
    assert_eq!(sorted, Some(vec![1, 0]), "step 7: sorted descending");
    // (Show All Records was done before sorting: FileMaker greys it while
    // every record is shown.)

    // ---- 8. The button ------------------------------------------------------
    assert!(
        j.press_label("Go"),
        "step 8: the button is not on the layout"
    );
    j.run(4);
    // Show Custom Dialog waits: OK.
    assert!(j.click("OK"), "step 8: Show Custom Dialog not shown");
    j.run(3);
    assert_eq!(j.global("$$p").as_deref(), Some("abc"), "step 8: $$p");

    // ---- 9. File › Manage › Layouts…: duplicate, delete the copy ------------
    let n = j.app().doc.as_ref().unwrap().layouts.len();
    assert!(
        j.menu(&["File", "Manage", "Layouts…"]),
        "step 9: File › Manage › Layouts…"
    );
    assert!(j.click("Clients"), "step 9: Clients not listed");
    assert!(j.click(manage_layouts::t("Duplicate")), "step 9: Duplicate");
    let copy = j
        .app()
        .doc
        .as_ref()
        .unwrap()
        .layouts
        .iter()
        .map(|l| l.name.clone())
        .find(|n| n.starts_with("Clients ") || n.starts_with("Clients Copy"));
    match copy {
        Some(c) => {
            assert!(j.click_contains(&c), "step 9: the copy is not listed");
            assert!(j.click(manage_layouts::t("Delete")), "step 9: Delete");
            j.click(manage_layouts::t("Delete"));
        }
        None => j.missing("9", "Duplicate made no copy"),
    }
    j.close_window("Manage Layouts");
    assert_eq!(
        j.app().doc.as_ref().unwrap().layouts.len(),
        n,
        "step 9: layouts after duplicate + delete"
    );

    // ---- 10. Save, close, reopen -------------------------------------------
    let out = std::env::temp_dir().join(format!("journey_{}.fmp12", std::process::id()));
    // The OS save dialog's answer (see the module comment).
    j.h.state_mut().doc.as_mut().unwrap().path = Some(out.clone());
    // The first Save names the new file; from then on it is written by
    // itself (STO-05), so Close asks nothing.
    assert!(j.menu(&["File", "Save"]), "step 10: File › Save");
    assert!(
        out.exists(),
        "step 10: nothing written: {:?}",
        j.app().error
    );
    assert!(j.menu(&["File", "Close"]), "step 10: File › Close");
    j.run(3);
    if j.app().ask_close {
        j.missing("10", "Close asked to save a file already written");
    }
    if j.app().doc.is_some() {
        j.click("Don't Save");
        j.click("Save");
    }
    assert!(j.app().doc.is_none(), "step 10: the file is still open");
    j.click("Recent");
    let stem = out.file_stem().unwrap().to_string_lossy().into_owned();
    let recent =
        j.h.query_all_by_label(&stem)
            .next()
            .map(|n| n.rect().center());
    match recent {
        Some(at) => {
            // A double click.
            press(&mut j.h, at);
            j.run(10);
            {
                let n = j.h.get_by_label(&stem);
                n.click();
                n.click();
            }
            j.run(4);
        }
        None => j.missing("10", "the saved file in Launch Center › Recent"),
    }
    if j.app().doc.is_some() {
        assert_eq!(
            j.app().doc.as_ref().unwrap().name,
            stem,
            "step 10: file name"
        );
        assert_eq!(
            j.values("Clients", "Ville")[1],
            "Lyon",
            "step 10: popup value"
        );
        assert_eq!(
            j.values("Factures", "ClientId"),
            ["2", "2"],
            "step 10: keys"
        );
        let vl = j
            .db()
            .value_lists
            .iter()
            .find(|v| v.name == "Villes")
            .map(|v| v.id);
        assert!(vl.is_some(), "step 10: value list");
        let c = j.table("Clients").expect("step 10: Clients after reopen");
        assert!(c.field_by_name("NomMaj").is_some());
        assert_eq!(
            j.values("Clients", "Nom"),
            ["Alice", "Bruno"],
            "step 10: records"
        );
        assert_eq!(
            j.values("Factures", "Montant").len(),
            montants.len(),
            "step 10: related"
        );
        let d = j.app().doc.as_ref().unwrap();
        let l = d.layouts.iter().find(|l| l.name == "Clients").unwrap();
        assert!(
            l.objects.iter().any(|o| o.kind == K::PORTAL),
            "step 10: portal"
        );
        assert!(
            l.objects.iter().any(|o| o.kind == K::TAB_CONTROL),
            "step 10: tab control"
        );
        assert!(
            l.objects
                .iter()
                .any(|o| o.kind == K::FIELD && o.value_list == vl && o.display == 2),
            "step 10: popup on the layout"
        );
        assert!(
            l.objects
                .iter()
                .any(|o| o.kind == K::BUTTON && o.button.is_some()),
            "step 10: button action"
        );
        let scripts = &j.app().engine.as_ref().unwrap().scripts;
        let names: Vec<&str> = scripts.iter().map(|s| s.name.as_str()).collect();
        let f = names.iter().position(|n| *n == "Outils");
        let s = names.iter().position(|n| *n == "Bouton");
        assert!(
            matches!((f, s), (Some(f), Some(s)) if s == f + 1),
            "step 10: script and folder {names:?}"
        );
    } else {
        j.missing("10", "reopening the saved file from Recent");
    }
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(
        j.gaps.is_empty(),
        "journey: {} gaps:\n{}",
        j.gaps.len(),
        j.gaps.join("\n")
    );
}

impl J {
    /// BaseCraft in English, the Launch Center shown.
    pub(crate) fn new() -> J {
        prefs::set(prefs::Prefs {
            french: Some(false),
            ..Default::default()
        });
        let h = Harness::builder()
            .with_step_dt(1.0 / 30.0)
            .with_size([1280.0, 1000.0])
            .with_accessibility_check(false)
            .with_context_setup(|ctx| {
                ctx.add_font_provider(std::sync::Arc::new(
                    egui_system_font_provider::SystemFontProvider::new(),
                ));
            })
            .build_eframe(|cc| {
                cc.egui_ctx.set_visuals(egui::Visuals::light());
                App::default()
            });
        let mut j = J {
            h,
            gaps: Vec::new(),
            tmp: Vec::new(),
        };
        j.run(3);
        j
    }

    /// Launch Center › Create › Blank, « Save As » answered with `path`;
    /// the Manage Database it opens closed with OK.
    pub(crate) fn blank(&mut self, path: &std::path::Path) {
        self.click("Create");
        let blank = self
            .h
            .query_all_by_label("Blank")
            .find(|n| n.rect().left() < 400.0)
            .map(|n| n.rect().center());
        if let Some(at) = blank {
            press(&mut self.h, at);
        }
        let create = self
            .h
            .query_all_by_label("Create")
            .find(|n| n.rect().left() > 400.0)
            .map(|n| n.rect().center());
        crate::launch::SAVE_AS.with(|s| *s.borrow_mut() = Some(path.to_path_buf()));
        if let Some(at) = create {
            press(&mut self.h, at);
            self.run(4);
        }
        assert!(self.app().doc.is_some(), "Create › Blank made no file");
        assert!(path.exists(), "Create › Blank wrote no file");
        assert!(self.click("OK"), "no OK in the new file's Manage Database");
        self.run(3);
        assert!(self.app().manage_db.is_none(), "Manage Database still open");
    }

    /// File › Close, then Launch Center › Recent › the file (double
    /// click): the file as it is on disk.
    pub(crate) fn reopen(&mut self, path: &std::path::Path) {
        if self.app().designer.is_some() {
            assert!(self.menu(&["View", "Browse Mode"]), "View › Browse Mode");
            self.click("Save");
        }
        // A custom menu set may have no File menu: Ctrl+W.
        if !self.menu(&["File", "Close"]) {
            self.h
                .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
        }
        self.run(3);
        assert!(
            !self.app().ask_close,
            "Close asked to save a file already written"
        );
        assert!(self.app().doc.is_none(), "the file is still open");
        self.click("Recent");
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        let at = self
            .h
            .query_all_by_label(&stem)
            .next()
            .map(|n| n.rect().center())
            .expect("the file in Launch Center › Recent");
        press(&mut self.h, at);
        self.run(10);
        {
            let n = self.h.get_by_label(&stem);
            n.click();
            n.click();
        }
        self.run(4);
        assert_eq!(
            self.app().doc.as_ref().map(|d| d.name.clone()),
            Some(stem),
            "reopened from Recent"
        );
    }

    /// The gaps found, as a failure; the test's folders removed.
    pub(crate) fn finish(self) {
        crate::external_ui::let_go_of_all();
        for d in &self.tmp {
            let _ = std::fs::remove_dir_all(d);
        }
        assert!(
            self.gaps.is_empty(),
            "journey: {} gaps:
{}",
            self.gaps.len(),
            self.gaps.join(
                "
"
            )
        );
    }

    /// A fresh folder for test `name`'s files.
    pub(crate) fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("bc_j_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The close box of the window titled `title` (top right).
    pub(crate) fn close_window(&mut self, title: &str) {
        let r = self
            .h
            .query_all_by_role(Role::Window)
            .find(|w| {
                w.accesskit_node()
                    .label()
                    .is_some_and(|l| l.contains(title))
            })
            .map(|w| w.rect());
        if let Some(r) = r {
            press(&mut self.h, egui::pos2(r.right() - 14.0, r.top() + 14.0));
            self.run(3);
        }
    }
}
