//! APP-13 vectors (W01–W05, N01–N05, R01–R03) and LAY-04 v1.3 T18 through
//! the app: the Window menu, the « Numéro » dialog's range, Revert
//! Request, Manage Themes' rows and buttons.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::browse::{GoTo, range_message};
use crate::menus::Node;

/// A file `Y2` with layouts `fnd`, `PP`, `CP` (as in the spec's file).
fn y2() -> App {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("fnd").unwrap()).unwrap();
    let mut db = engine::Database::load(&file).unwrap();
    let to = db.occurrences[0].id;
    for n in ["PP", "CP"] {
        db.edit_schema(&mut file, |ed| ed.new_layout(to, n))
            .unwrap();
    }
    let mut app = App::default();
    app.open("Y2".into(), db.save(&file).unwrap());
    assert_eq!(app.doc.as_ref().unwrap().layouts.len(), 3);
    app
}

/// The item or sub-menu `label` of menu `menu`: whether it is enabled,
/// and a sub-menu's entries.
fn menu_item(app: &mut App, menu: &str, label: &str) -> (bool, Vec<String>) {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let bar = app.menu_bar_model(&ctx);
    fn find(nodes: &[Node], label: &str) -> Option<(bool, Vec<String>)> {
        nodes.iter().find_map(|n| match n {
            Node::Item(i) if i.label == label => Some((i.on, Vec::new())),
            Node::Sub {
                label: l,
                on,
                items,
            } if l == label => Some((
                *on,
                items
                    .iter()
                    .filter_map(|x| match x {
                        Node::Item(i) => Some(i.label.clone()),
                        _ => None,
                    })
                    .collect(),
            )),
            Node::Sub { items, .. } | Node::Dyn(items) => find(items, label),
            _ => None,
        })
    }
    let m = bar.iter().find(|m| m.label == menu).expect(menu);
    find(&m.items, label).expect(label)
}

/// W01, W02: New Window copies the mode and the layout, Layout mode
/// included; the source window keeps its own.
#[test]
fn new_window_same_mode_and_layout() {
    let mut app = y2();
    app.layout = 2;
    app.new_window();
    assert_eq!(app.front_name(), "Y2 - 2");
    assert_eq!((app.mode(), app.layout), (Mode::Browse, 2));
    let mut app = y2();
    app.layout = 2;
    app.enter_layout();
    assert!(menu_item(&mut app, "Window", "New Window").0);
    app.new_window();
    assert_eq!(app.front_name(), "Y2 - 2");
    assert_eq!((app.mode(), app.layout), (Mode::Layout, 2));
    assert!(app.designer.is_some());
    app.select_window("Y2");
    assert_eq!(app.front_name(), "Y2");
    assert_eq!((app.mode(), app.layout), (Mode::Layout, 2));
}

/// W03–W05: Hide Window, Show Window's list, hiding the only window.
#[test]
fn hide_and_show_windows() {
    let mut app = y2();
    assert!(!menu_item(&mut app, "Window", "Show Window").0);
    assert!(menu_item(&mut app, "Window", "Bring All to Front").0);
    app.new_window();
    app.hide_window();
    assert_eq!(app.front_name(), "Y2");
    assert_eq!(app.hidden_windows(), ["Y2 - 2"]);
    assert_eq!(
        menu_item(&mut app, "Window", "Show Window"),
        (true, vec!["1 Y2 - 2".to_string()])
    );
    app.show_window("Y2 - 2");
    assert_eq!(app.front_name(), "Y2 - 2");
    assert!(app.hidden_windows().is_empty());
    assert!(!menu_item(&mut app, "Window", "Show Window").0);
    // W05: one window, hidden: its menus keep Show Window only.
    let mut app = y2();
    app.enter_layout();
    app.hide_window();
    assert_eq!(app.window_title(), "BaseCraft");
    assert!(!menu_item(&mut app, "Window", "New Window").0);
    assert!(!menu_item(&mut app, "Window", "Hide Window").0);
    assert_eq!(
        menu_item(&mut app, "Window", "Show Window"),
        (true, vec!["1 Y2".to_string()])
    );
    app.show_window("Y2");
    assert_eq!(app.mode(), Mode::Layout);
    assert!(app.hidden_windows().is_empty());
}

/// N01–N04: Go to Layout › Go to… in Layout mode counts every layout,
/// one hidden from the menus too; 0 and 9 are refused.
#[test]
fn go_to_layout_number() {
    let mut app = y2();
    app.doc.as_mut().unwrap().layouts[1].flags |= fmp12::layouts::setup::HIDDEN;
    app.layout = 2;
    app.enter_layout();
    assert!(menu_item(&mut app, "Layouts", "Go to…").0);
    assert_eq!(app.go_count(GoTo::Layout), 3);
    assert!(!app.go_to_number(GoTo::Layout, 0));
    assert!(!app.go_to_number(GoTo::Layout, 9));
    assert_eq!(app.layout, 2);
    assert!(app.go_to_number(GoTo::Layout, 1));
    assert_eq!((app.layout, app.mode()), (0, Mode::Layout));
    assert!(app.go_to_number(GoTo::Layout, 2));
    assert_eq!(app.layout, 1);
    i18n::set_french(Some(true));
    let fr = range_message(3);
    i18n::set_french(None);
    assert_eq!(fr, "La valeur doit être comprise entre 1 et 3 inclus.");
}

/// R01–R03, N05: Go to Request › Go to… and Revert Request.
#[test]
fn requests_go_to_and_revert() {
    let mut app = y2();
    app.enter_find();
    // R01: one request, nothing typed.
    assert!(!menu_item(&mut app, "Requests", "Go to…").0);
    assert!(!menu_item(&mut app, "Requests", "Revert Request…").0);
    app.request.insert(1, "x".into());
    assert!(menu_item(&mut app, "Requests", "Revert Request…").0);
    // Request 2 gets `def`, request 3 is visited, back to 2.
    app.switch_request(1);
    app.request.insert(1, "def".into());
    app.switch_request(2);
    app.switch_request(1);
    assert!(!app.request_changed());
    assert!(menu_item(&mut app, "Requests", "Go to…").0);
    // N05: 3 requests here; 7 is refused.
    assert_eq!(app.go_count(GoTo::Request), 3);
    assert!(!app.go_to_number(GoTo::Request, 7));
    app.request.insert(1, "defXYZ".into());
    assert!(app.request_changed());
    app.revert_request(&egui::Context::default());
    assert_eq!(app.request.get(&1).map(String::as_str), Some("def"));
    assert!(!app.request_changed());
    // The other requests are not affected.
    assert!(app.go_to_number(GoTo::Request, 1));
    assert_eq!(app.request.get(&1).map(String::as_str), Some("x"));
}

/// LAY-04 v1.3 T18–T19 through the dialog's model: the built-in theme in
/// brackets, its buttons; a duplicate's; OK with nothing changed keeps
/// the file byte for byte.
#[test]
fn manage_themes_rows_and_buttons() {
    use crate::manage_themes::buttons;
    let mut app = y2();
    let before = app.doc.as_ref().unwrap().file.bytes().to_vec();
    let rows = app.theme_rows(&before);
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert!(r.name.starts_with('[') && r.name.ends_with(']'));
    assert_eq!((r.layouts, r.default), (3, true));
    assert_eq!(buttons(None), [false; 4]);
    // Rename greyed (bracketed), Set as Default greyed (already).
    assert_eq!(buttons(Some(r)), [false, true, true, false]);
    let mut work = before.clone();
    let id = fmstore::themes::duplicate_theme(
        &mut work,
        r.id,
        "Copie",
        fmp12::save::AUTHOR,
        Default::default(),
    )
    .unwrap();
    let rows = app.theme_rows(&work);
    let copy = rows.iter().find(|x| x.id == id).unwrap();
    assert_eq!(copy.name, format!("{} Copie", &r.name[1..r.name.len() - 1]));
    assert_eq!((copy.layouts, copy.default), (0, false));
    assert_eq!(buttons(Some(copy)), [true; 4]);
    // OK with nothing changed: the file is not written.
    app.open_manage_themes();
    app.commit_themes(before.clone());
    assert_eq!(app.doc.as_ref().unwrap().file.bytes(), &before[..]);
    assert!(!app.dirty);
    // OK with the duplicate: the file takes it.
    app.commit_themes(work);
    assert!(app.dirty);
    let cat = fmstore::themes::read_theme_catalogue(app.doc.as_ref().unwrap().file.bytes());
    assert_eq!(cat.unwrap().len(), 2);
}

/// File › Manage › Themes… opens the dialog (a UI test).
#[test]
fn manage_themes_from_the_menu() {
    use egui_kittest::kittest::Queryable;
    let mut h = crate::ui_tests::harness_for(y2());
    h.run_steps(3);
    h.get_by_label(tr("File")).click();
    h.run_steps(2);
    h.get_by_label("Manage").hover();
    h.run_steps(2);
    h.get_by_label("Themes…").click();
    h.run_steps(3);
    assert!(h.state().manage_themes.is_some());
    h.get_by_label("Manage Themes for \"Y2\"");
}
