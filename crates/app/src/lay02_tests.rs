//! LAY-02 v1.13 §2.11 at run time, through `egui_kittest` on the Shop
//! file of `ui_tests` (Invoices layout: fields ClientId, ClientName, Size
//! as objects 100–102).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use fmp12::layouts::{LayoutObject, field_flags as ff};
use fmstore::layouts::FieldEntry;

use super::*;
use crate::ui_tests::{below_toolbar, click_input, harness_for, shop_app};

struct NoNames;
impl fmp12::calc::Resolve for NoNames {
    fn occurrences(&self) -> Vec<(u32, String)> {
        Vec::new()
    }
    fn fields(&self, _: u32) -> Vec<(u32, String)> {
        Vec::new()
    }
}

fn tokens(src: &str) -> Vec<u8> {
    fmp12::calc::compile(src, 0, &NoNames).unwrap().tokens
}

/// The Shop app with `f` applied to layout object `id`.
fn shop_with(id: u64, f: impl FnOnce(&mut LayoutObject)) -> App {
    let mut app = shop_app();
    let li = app.layout;
    let d = app.doc.as_mut().unwrap();
    f(d.layouts[li]
        .objects
        .iter_mut()
        .find(|o| o.id == id)
        .unwrap());
    app
}

/// The invoice's ClientName (looked up as `Ada`) emptied.
fn no_name(mut app: App) -> App {
    let db = &mut app.doc.as_mut().unwrap().db;
    let t = db.tables.iter().find(|t| t.name == "Invoices").unwrap();
    let (t, f) = (t.id, t.field_by_name("ClientName").unwrap().id);
    db.set_values(t, 0, &[(f, String::new())]);
    app
}

fn inputs(h: &Harness<'_, App>) -> usize {
    h.get_all_by_role(egui::accesskit::Role::TextInput)
        .filter(below_toolbar)
        .count()
}

/// The field being edited has the keyboard focus.
fn in_field(h: &Harness<'_, App>) -> bool {
    let ctx = &h.ctx;
    toolbar::last_focus(ctx).is_some_and(|f| ctx.memory(|m| m.has_focus(f.id)))
}

fn painted(h: &Harness<'_, App>) -> Vec<String> {
    h.output()
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect()
}

/// *Visualisable uniquement* in Browse mode: the field has no editor, so
/// a click does not enter it; Find mode's own choice is separate.
#[test]
fn view_only_refuses_entry() {
    let mut h = harness_for(shop_app());
    h.run_steps(3);
    assert_eq!(inputs(&h), 3);
    let app = shop_with(100, |o| {
        o.field_flags = FieldEntry::ViewOnly.store(o.field_flags, false);
    });
    let mut h = harness_for(app);
    h.run_steps(3);
    assert_eq!(inputs(&h), 2, "ClientId has no editor");
    assert_eq!(h.state().objs.focus, None);
    // Find mode: still entered (Browse mode's choice only).
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(3);
    assert_eq!(inputs(&h), 3);
}

/// *Passer à l'objet suivant avec* › *Retour*: Return moves to the next
/// field of the tab order; without it Return only leaves the field. With
/// *Tabulation* off, Tab keeps the focus.
#[test]
fn return_goes_to_next_object() {
    let mut h = harness_for(shop_with(101, |o| o.field_flags |= ff::FO_NEXT_RETURN));
    h.run_steps(3);
    click_input(&mut h, 1);
    assert_eq!(h.state().objs.focus, Some(101));
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().objs.focus, Some(102));
    assert!(in_field(&h), "Size entered");

    let mut h = harness_for(shop_with(100, |o| {
        o.field_flags &= !(ff::FO_NEXT_RETURN | ff::FO_NEXT_TAB);
    }));
    h.run_steps(3);
    click_input(&mut h, 0);
    h.key_press(egui::Key::Tab);
    h.run_steps(4);
    assert_eq!(h.state().objs.focus, Some(100), "Tab off: stays");
    assert!(in_field(&h));
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().objs.focus, Some(100), "Return off: not moved");
    assert!(!in_field(&h), "left the field");
}

/// The placeholder text is drawn in an empty field in Browse mode, and in
/// Find mode with *Afficher l'espace réservé en mode recherche*.
#[test]
fn placeholder_shown() {
    let app = no_name(shop_with(101, |o| {
        o.field_flags &= !ff::FO_PLACEHOLDER_FIND;
        o.set_placeholder(Some(tokens("\"Who?\"")));
    }));
    let mut h = harness_for(app);
    h.run_steps(3);
    let p = painted(&h);
    assert!(p.iter().any(|t| t == "Who?"), "Browse {p:?}");
    // Set with the placeholder: shown in Find mode.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(3);
    assert!(painted(&h).iter().any(|t| t == "Who?"), "Find");
    // Cleared: not in Find mode.
    let app = no_name(shop_with(101, |o| o.placeholder = Some(tokens("\"Who?\""))));
    let li = app.layout;
    let mut h = harness_for(app);
    h.state_mut().doc.as_mut().unwrap().layouts[li].objects[..]
        .iter_mut()
        .filter(|o| o.id == 101)
        .for_each(|o| o.field_flags &= !ff::FO_PLACEHOLDER_FIND);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(3);
    assert!(!painted(&h).iter().any(|t| t == "Who?"), "Find, bit off");
}

/// *Masquer objet quand* with *Appliquer en mode Recherche*: hidden in
/// Find mode when its calculation is true; without the option, shown.
#[test]
fn hidden_in_find_mode() {
    for (apply, want) in [(true, 2), (false, 3)] {
        let app = shop_with(100, |o| {
            o.hide = Some(tokens("1"));
            if apply {
                o.options |= fmp12::layouts::HIDE_IN_FIND;
            }
        });
        let mut h = harness_for(app);
        h.run_steps(3);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
        h.run_steps(3);
        assert_eq!(inputs(&h), want, "apply {apply}");
    }
}

/// *Inclure la rubrique dans la recherche rapide* off: Quick Find skips
/// the field (bit `0x8000`).
#[test]
fn quick_find_skips_the_field() {
    for (excluded, messages) in [(false, 0), (true, 1)] {
        let app = shop_with(102, |o| {
            if excluded {
                o.field_flags |= ff::NO_QUICK_FIND;
            }
        });
        let mut h = harness_for(app);
        h.run_steps(3);
        h.state_mut().quick_find("M");
        h.run_steps(2);
        assert_eq!(h.state().messages.len(), messages, "excluded {excluded}");
    }
}

/// *Sélectionnable uniquement*: the field is entered, typing changes
/// nothing.
#[test]
fn selectable_only_keeps_the_value() {
    let app = shop_with(102, |o| {
        o.field_flags = FieldEntry::Selectable.store(o.field_flags, false);
    });
    let mut h = harness_for(app);
    h.run_steps(3);
    click_input(&mut h, 2);
    assert_eq!(h.state().objs.focus, Some(102));
    h.event(egui::Event::Text("X".into()));
    h.run_steps(3);
    let db = &h.state().doc.as_ref().unwrap().db;
    let t = db.tables.iter().find(|t| t.name == "Invoices").unwrap();
    let f = t.field_by_name("Size").unwrap().id;
    assert_eq!(db.value(t.id, 0, f).to_text(), "M");
}
