//! Manage Themes and Change Theme through the windows (LAY-04 §2.1, §2.8;
//! VIS-80, VIS-84).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use fmstore::themes as th;

use super::*;
use crate::ui_tests::{harness_for, shop_app};

/// [`shop_app`] with `n` themes made in the file, « T1 » and on.
fn themed(n: usize) -> App {
    let mut app = shop_app();
    let d = app.doc.as_mut().unwrap();
    let mut b = d.file.bytes().to_vec();
    for i in 1..=n {
        let id = th::duplicate_theme(&mut b, 1, "x", fmp12::save::AUTHOR, storage()).unwrap();
        let name = format!("T{i}");
        th::rename_theme(&mut b, id, &name, fmp12::save::AUTHOR, storage()).unwrap();
    }
    d.file = d.file.replaced(b).unwrap();
    d.db.themes = fmp12::theme::themes(&d.file).unwrap();
    app
}

fn catalogue(h: &Harness<'_, App>) -> Vec<String> {
    let d = h.state().doc.as_ref().unwrap();
    let cat = th::read_theme_catalogue(d.file.bytes()).unwrap();
    cat.into_values().map(|t| t.name).collect()
}

/// The list rows, top to bottom.
fn rows(h: &Harness<'_, App>) -> Vec<(f32, String)> {
    let mut v: Vec<_> = (h.query_all_by_role(Role::ListItem))
        .filter_map(|n| Some((n.rect().top(), n.accesskit_node().label()?)))
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

fn open(app: App) -> Harness<'static, App> {
    let mut h = harness_for(app);
    h.run_steps(3);
    h.state_mut().open_manage_themes();
    h.run_steps(3);
    h
}

/// §2.8: the main window waits behind the dialog; Escape cancels it.
#[test]
fn manage_themes_is_modal() {
    let mut h = open(themed(1));
    h.get_by_label(tr("File")).click();
    h.run_steps(3);
    assert!(h.query_by_label("Manage").is_none(), "the File menu opened");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().manage_themes.is_none());
}

/// The file changed under the dialog (nothing in the window can do it):
/// OK keeps the file as it is and says so; with no theme changed, OK
/// closes and writes nothing.
#[test]
fn a_changed_file_is_not_overwritten() {
    for touched in [false, true] {
        let mut h = open(themed(1));
        if touched {
            h.get_by_label_contains("T1 ").click();
            h.run_steps(2);
            h.get_by_label("Duplicate").click();
            h.run_steps(2);
        }
        let d = h.state_mut().doc.as_mut().unwrap();
        d.db.add_table(&mut d.file, "Later").unwrap();
        let now = d.file.bytes().to_vec();
        h.get_by_label("OK").click();
        h.run_steps(3);
        assert!(h.state().manage_themes.is_none());
        assert_eq!(h.state().error.is_some(), touched);
        let d = h.state().doc.as_ref().unwrap();
        assert!(d.file.bytes() == &now[..], "the table is lost");
    }
}

/// Every theme can be reached: the list scrolls, and a theme just
/// duplicated comes into view.
#[test]
fn every_theme_is_listed() {
    let mut h = open(themed(14));
    h.get_by_label_contains("T1 ").click();
    h.run_steps(2);
    h.get_by_label("Duplicate").click();
    h.run_steps(6);
    let all = rows(&h);
    let copy = all.iter().find(|r| r.1.starts_with("T1 Copy")).unwrap();
    let list = h.get_by_label("Theme list").rect();
    assert!(
        list.top() <= copy.0 && copy.0 + 19.0 <= list.bottom(),
        "{copy:?} outside {list:?}"
    );
    h.get_by_label("OK").click();
    h.run_steps(3);
    assert_eq!(catalogue(&h).len(), 16);
}

/// Rename and the refusal alert come over the modal dialog and answer.
#[test]
fn small_windows_over_the_dialog() {
    let mut h = open(themed(1));
    h.get_by_label_contains("T1 ").click();
    h.run_steps(2);
    let window = tr("Set Theme Name");
    let shown = |h: &Harness<'_, App>| h.query_by_label(window).is_some();
    // Escape closes the small window only.
    h.get_by_label("Rename...").click();
    h.run_steps(3);
    assert!(shown(&h));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!shown(&h) && h.state().manage_themes.is_some());
    h.get_by_label("Rename...").click();
    h.run_steps(3);
    h.get_by_label(window).get_by_role(Role::TextInput).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("ThY".into()));
    h.run_steps(2);
    h.get_by_label(window).get_by_label("OK").click();
    h.run_steps(3);
    // The supplied theme is used by the layouts.
    h.get_by_label_contains("] ").click();
    h.run_steps(2);
    h.get_by_label("Delete").click();
    h.run_steps(3);
    h.get_by_label_contains("cannot be deleted");
    h.get_all_by_label("OK").last().unwrap().click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("cannot be deleted").is_none());
    h.get_by_label("OK").click();
    h.run_steps(3);
    assert!(catalogue(&h).contains(&"ThY".to_string()));
}

/// §2.1: Change Theme lists the file's own themes first, then the others
/// under their family; the layout's theme is in view.
#[test]
fn change_theme_order() {
    let mut app = themed(20);
    let i = app.layout;
    app.doc.as_mut().unwrap().layouts[i].theme = 1;
    app.enter_layout();
    let d = app.doc.as_ref().unwrap();
    app.designer.as_mut().unwrap().open_change_theme(d);
    let mut h = harness_for(app);
    h.run_steps(6);
    let all = rows(&h);
    let at = |s: &str| all.iter().position(|r| r.1 == s).unwrap();
    let family = all.len() - 2;
    assert_eq!(at(tr("Custom themes")) + 1, at("T1"));
    assert_eq!(at("T20") + 1, family);
    let list = h.get_by_label(tr("Themes")).rect();
    let last = all[family + 1].0;
    assert!(
        list.top() <= last && last + 19.0 <= list.bottom(),
        "{last} outside {list:?}"
    );
}
