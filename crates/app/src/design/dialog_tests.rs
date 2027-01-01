//! The object dialogs of Layout mode, through their windows: *OK* without
//! a change stores nothing, what a dialog does not know is kept, a formula
//! refused stays in its box.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use fmp12::layouts::{self as ly, Bounds, Condition, LayoutObject, kind, op};
use fmp12::schema::DataType;
use fmp12::scripts::{StepParams, id as step_id};
use fmstore::layouts::{CondStyle, Effects};

use super::Designer;
use super::objects::{calc_text, compile};
use crate::manage_layouts::tests::{click, ml};
use crate::{App, Doc, i18n};

/// Layout mode, in French, on a field of each type named in `types`.
fn with_fields(types: &[DataType]) -> (Harness<'static, App>, Vec<u64>) {
    let mut h = ml();
    let app = h.state_mut();
    let d = app.doc.as_mut().unwrap();
    let (t, to) = (d.db.tables[0].id, d.db.occurrences[0].id);
    for (i, ty) in types.iter().enumerate() {
        let spec = fmp12::schema_edit::FieldSpec::new(&format!("d{i}"), *ty);
        d.db.add_field(&mut d.file, t, &spec).unwrap();
    }
    app.enter_layout();
    h.run_steps(3);
    let app = h.state_mut();
    let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
    let mut ids = Vec::new();
    for i in 0..types.len() {
        let f = d.db.tables[0].field_by_name(&format!("d{i}")).unwrap().id;
        let y = 30.0 + 30.0 * i as f64;
        ds.insert_field(d, rect(y, 30.0, y + 20.0, 200.0), to, f, false);
        ids.extend(ds.sel.iter().copied());
    }
    h.run_steps(3);
    (h, ids)
}

fn rect(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

fn parts<'a>(h: &'a mut Harness<'_, App>) -> (&'a mut Designer, &'a Doc) {
    let app = h.state_mut();
    (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap())
}

fn object(h: &Harness<'_, App>, id: u64) -> LayoutObject {
    let ds = h.state().designer.as_ref().unwrap();
    ds.object(id).unwrap().clone()
}

/// The layout with no step to undo, as after File › Save.
fn settled(h: &mut Harness<'_, App>) {
    let app = h.state_mut();
    let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_mut().unwrap());
    ds.apply(d);
    let i = d.layouts.iter().position(|l| l.id == ds.layout.id).unwrap();
    let mut new = Designer::new(d, i);
    new.show_inspector = false;
    *ds = new;
}

/// The box `name`, and its text.
fn text_box(h: &Harness<'_, App>, name: &str) -> (egui::Pos2, String) {
    let all = h.get_all_by_role(Role::TextInput);
    let n = (all.chain(h.query_all_by_role(Role::MultilineTextInput)))
        .find(|n| n.accesskit_node().label().as_deref() == Some(name))
        .unwrap_or_else(|| panic!("{name}"));
    let v = n.accesskit_node().value().unwrap_or_default();
    (n.rect().center(), v)
}

fn press_at(h: &mut Harness<'_, App>, pos: egui::Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(2);
}

/// Replaces the text of the box `name`.
fn retype(h: &mut Harness<'_, App>, name: &str, text: &str) {
    press_at(h, text_box(h, name).0);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

fn pick(h: &mut Harness<'_, App>, shown: &str, item: &str) {
    h.get_all_by_role(Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some(shown))
        .unwrap_or_else(|| {
            let all = h.get_all_by_role(Role::ComboBox);
            let all: Vec<_> = all.map(|n| n.accesskit_node().value()).collect();
            panic!("{shown}: {all:?}")
        })
        .click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, item).click();
    h.run_steps(3);
}

fn conditional(h: &mut Harness<'_, App>, id: u64) {
    let (ds, d) = parts(h);
    ds.select([id]);
    ds.open_conditional(d);
    h.run_steps(3);
}

/// LAY-05 §2.4: a date is stored month/day/year and shown as it is typed on
/// this computer; *OK* without a change stores nothing; a change keeps the
/// other settings, the bits not known with them.
#[test]
fn conditional_formatting_keeps_what_it_does_not_change() {
    let (mut h, ids) = with_fields(&[DataType::Date]);
    let id = ids[0];
    let (ds, d) = parts(&mut h);
    let style = CondStyle {
        bold: Some(true),
        ..Default::default()
    };
    let mut fx = Effects::new(&style, op::BETWEEN);
    fx.mask |= 8;
    let stored = Condition {
        op: op::BETWEEN,
        calc: Some(compile(d, "Date ( 12 ; 25 ; 2020 )").unwrap()),
        value1: "12/25/2020".into(),
        value2: "12/31/2020".into(),
        format: fx.encode(),
    };
    // Pasted: no calculation, so it never applied.
    let pasted = Condition {
        calc: None,
        op: op::EQUAL,
        value2: String::new(),
        ..stored.clone()
    };
    ds.object_mut(id).unwrap().conditions = vec![stored.clone(), pasted.clone()];
    settled(&mut h);
    conditional(&mut h, id);
    let loc = h.state().doc.as_ref().unwrap().db.active_locale();
    let show =
        |v: &str| fmformula::script_calc::shown_value(v, fmstore::fields::DataType::Date, loc);
    assert_eq!(text_box(&h, "Première valeur").1, show("12/25/2020"));
    click(&mut h, "OK");
    assert_eq!(object(&h, id).conditions, [stored.clone(), pasted.clone()]);
    assert_eq!(parts(&mut h).0.undo_steps().0, None);

    conditional(&mut h, id);
    retype(&mut h, "Deuxième valeur", &show("12/30/2020"));
    click(&mut h, "Italique");
    click(&mut h, "OK");
    let now = object(&h, id).conditions;
    let want = Effects {
        operator: op::BETWEEN,
        mask: fx.mask,
        ..Effects::new(
            &CondStyle {
                italic: Some(true),
                ..style
            },
            0,
        )
    };
    assert_eq!(
        now[0],
        Condition {
            value2: "12/30/2020".into(),
            format: want.encode(),
            calc: now[0].calc.clone(),
            ..stored
        }
    );
    assert_eq!(now[1], pasted, "the other row");

    // The pasted one changed: it gets its calculation.
    conditional(&mut h, id);
    let name = "Condition activée";
    let row = h.get_all_by_label(name).last().unwrap().rect();
    press_at(&mut h, row.center() + egui::vec2(60.0, 0.0));
    click(&mut h, "Italique");
    click(&mut h, "OK");
    let now = object(&h, id).conditions;
    assert_eq!(
        (&now[1].value1, now[1].calc.is_some()),
        (&pasted.value1, true)
    );
    i18n::set_french(None);
}

/// A new condition's effects are FileMaker's block whole (LAY-05 §2.4); a
/// French function compiles; a formula refused says why, its row selected;
/// past the fourth, the rows scroll.
#[test]
fn conditional_formatting_new_rows_and_refused_formula() {
    let (mut h, ids) = with_fields(&[DataType::Text]);
    let id = ids[0];
    settled(&mut h);
    conditional(&mut h, id);
    click(&mut h, "Ajouter");
    click(&mut h, "Couleur de texte :");
    click(&mut h, "Gras");
    pick(&mut h, "La valeur", "La formule");
    retype(&mut h, "Formule", "Longueur ( Contenu ) >");
    for _ in 0..5 {
        click(&mut h, "Ajouter");
        retype(&mut h, "Première valeur", "x");
    }
    // The last row added is in the list.
    let rows: Vec<egui::Rect> = h
        .get_all_by_label("Condition activée")
        .map(|n| n.rect())
        .collect();
    let title = "Mise en forme conditionnelle pour “d0”";
    let title = h.get_all_by_label(title).next().unwrap().rect();
    assert!(
        rows.iter()
            .any(|r| r.top() < title.top() + 200.0 && r.top() > title.top() + 150.0)
    );
    click(&mut h, "OK");
    assert!(object(&h, id).conditions.is_empty());
    assert_eq!(text_box(&h, "Formule").1, "Longueur ( Contenu ) >");
    // *Définir…* keeps a refused formula too.
    click(&mut h, "Définir...");
    click(&mut h, "OK");
    click(&mut h, "Annuler");
    retype(&mut h, "Formule", "Longueur ( Contenu ) > 3");
    click(&mut h, "OK");
    let now = object(&h, id).conditions;
    assert_eq!(now.len(), 6);
    let bold = CondStyle {
        bold: Some(true),
        ..Default::default()
    };
    assert_eq!(now[0].format, Effects::new(&bold, 0).encode());
    let red = CondStyle {
        text_color: Some([1.0, 0.0, 0.0, 1.0]),
        ..Default::default()
    };
    assert_eq!(now[1].format, Effects::new(&red, op::EQUAL).encode());
    let d = h.state().doc.as_ref().unwrap();
    let text = calc_text(d, now[0].calc.as_ref().unwrap());
    assert_eq!(text, "Longueur ( Contenu ) > 3");
    i18n::set_french(Some(false));
    let text = calc_text(d, now[0].calc.as_ref().unwrap());
    assert_eq!(text, "Length ( Self ) > 3");
    i18n::set_french(None);
}

fn panels(h: &Harness<'_, App>, c: u64) -> Vec<LayoutObject> {
    let ds = h.state().designer.as_ref().unwrap();
    let all = ds.layout.objects.iter();
    all.filter(|o| o.parent == Some(c) && o.kind == kind::TAB_PANEL)
        .cloned()
        .collect()
}

/// Tab Control Setup on a control whose tabs are FileMaker's (LAY-02: 0/54
/// and 53/71): *OK* without a change stores nothing; a tab renamed or added
/// leaves the others' widths; the default front tab stays the same tab when
/// one before it goes.
#[test]
fn tab_control_setup_keeps_the_tabs() {
    let mut h = ml();
    h.state_mut().enter_layout();
    h.run_steps(3);
    let (ds, _) = parts(&mut h);
    let tabs = ["Un", "Deux", "Trois"].map(String::from);
    ds.insert_tab_control(rect(40.0, 30.0, 300.0, 430.0), &tabs);
    let c = *ds.sel.iter().next().unwrap();
    let ps: Vec<u64> = panels(&h, c).iter().map(|p| p.id).collect();
    let places = [(0, 54), (53, 71), (123, 80)];
    let (ds, _) = parts(&mut h);
    for (p, place) in ps.iter().zip(places) {
        ds.object_mut(*p).unwrap().tab = Some(place);
    }
    ds.object_mut(c).unwrap().active_child = Some(ps[1]);
    settled(&mut h);
    let open = |h: &mut Harness<'_, App>| {
        let (ds, _) = parts(h);
        ds.select([c]);
        ds.open_tab_setup_selected();
        h.run_steps(3);
    };
    let before = h.state().designer.as_ref().unwrap().layout.clone();
    open(&mut h);
    click(&mut h, "OK");
    assert_eq!(h.state().designer.as_ref().unwrap().layout, before);
    assert_eq!(parts(&mut h).0.undo_steps().0, None);

    open(&mut h);
    click(&mut h, "\"Un\"");
    retype(&mut h, "Nom d'onglet", "\"Premier\"");
    click(&mut h, "Renommer");
    click(&mut h, "OK");
    let now: Vec<_> = panels(&h, c).iter().map(|p| p.tab.unwrap()).collect();
    assert_ne!(now[0].1, 54, "a new title, a new width");
    assert_eq!(now[1], (now[0].1 - 1, 71));
    assert_eq!(now[2], (now[1].0 + 70, 80));

    open(&mut h);
    click(&mut h, "\"Premier\"");
    click(&mut h, "Supprimer");
    click(&mut h, "OK");
    let left = panels(&h, c);
    assert_eq!(left.len(), 2);
    assert_eq!(object(&h, c).active_child, Some(ps[1]), "still Deux");
    assert_eq!(left[0].tab, Some((0, 71)));
    i18n::set_french(None);
}

fn script(h: &mut Harness<'_, App>, id: u32, name: &str) {
    let e = h.state_mut().engine.as_mut().unwrap();
    let mut s = crate::workspace::fresh_script(&e.scripts, id, Vec::new());
    s.name = name.into();
    e.scripts.push(s);
}

/// The action chosen again opens its dialog on the script and parameter it
/// has: *Annuler* keeps them, *OK* unchanged stores nothing, a parameter
/// changed keeps the step's other options. The folder list filters.
#[test]
fn button_script_is_edited_again() {
    let mut h = ml();
    script(&mut h, 41, "Imprimer");
    script(&mut h, 42, "Dossier");
    script(&mut h, 43, "Envoyer");
    script(&mut h, 44, "--");
    let e = h.state_mut().engine.as_mut().unwrap();
    for (id, bit) in [(42, 1), (44, 2)] {
        e.scripts.iter_mut().find(|s| s.id == id).unwrap().options |= bit;
    }
    h.state_mut().enter_layout();
    h.run_steps(3);
    let (ds, d) = parts(&mut h);
    ds.insert_button(rect(40.0, 30.0, 70.0, 130.0));
    let id = *ds.sel.iter().next().unwrap();
    let mut step = fmp12::scripts::targeted_step(step_id::PERFORM_SCRIPT, 43);
    step.arg = 1;
    step.options |= 2;
    step.params = StepParams::PerformScript {
        script: Some(43),
        parameter: Some(fmp12::scripts::Calc(compile(d, "1 + 1").unwrap())),
    };
    ds.object_mut(id).unwrap().button = Some(step.clone());
    settled(&mut h);
    let again = |h: &mut Harness<'_, App>| {
        let (ds, _) = parts(h);
        ds.select([id]);
        ds.open_button_setup_selected();
        h.run_steps(3);
        pick(h, "Exécuter script", "Exécuter script");
    };
    let button = |h: &Harness<'_, App>| object(h, id).button;
    let stored = button(&h);
    again(&mut h);
    assert_eq!(text_box(&h, "Paramètre").1, "1 + 1");
    click(&mut h, "Annuler");
    assert_eq!(button(&h), stored);
    again(&mut h);
    click(&mut h, "OK");
    assert_eq!(button(&h), stored);
    assert_eq!(parts(&mut h).0.undo_steps().0, None);
    again(&mut h);
    retype(&mut h, "Paramètre", "1 + 2");
    click(&mut h, "OK");
    let now = button(&h).unwrap();
    assert_eq!((now.arg, now.options), (1, step.options));
    assert_ne!(Some(now), stored);
    // The folder's scripts only.
    again(&mut h);
    assert!(h.query_by_label("Imprimer").is_some());
    pick(&mut h, "Afficher tout", "Dossier");
    assert!(h.query_by_label("Imprimer").is_none());
    assert!(h.query_all_by_label("Envoyer").next().is_some());
    i18n::set_french(None);
}

/// VIS-16 §4: Button Setup on a field: saved, opened again, a click on the
/// field runs the action.
#[test]
fn field_set_up_as_a_button_runs() {
    let (mut h, ids) = with_fields(&[DataType::Text]);
    let (ds, _) = parts(&mut h);
    ds.object_mut(ids[0]).unwrap().name = "go".into();
    ds.select([ids[0]]);
    assert!(ds.can_button_setup());
    ds.open_button_setup_selected();
    h.run_steps(3);
    h.get_by_label("Il s'agit d'un bouton regroupé. Seule son action peut être modifiée.");
    pick(&mut h, "Aucune action", "Action unique");
    click(&mut h, "Nouvel enreg./requête");
    click(&mut h, "OK");
    let layout = parts(&mut h).0.layout.id;
    let app = h.state_mut();
    let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_mut().unwrap());
    ds.apply(d);
    let bytes = crate::saved_bytes(d, None).unwrap();
    let mut app = App::default();
    app.open("ml".into(), bytes);
    let mut h = crate::ui_tests::harness_for(app);
    h.run_steps(3);
    let app = h.state_mut();
    app.layout = app
        .doc
        .as_ref()
        .unwrap()
        .layouts
        .iter()
        .position(|l| l.id == layout)
        .unwrap();
    h.run_steps(3);
    let d = h.state().doc.as_ref().unwrap();
    let o = d.layouts[h.state().layout]
        .objects
        .iter()
        .find(|o| o.id == ids[0])
        .unwrap();
    assert_eq!(o.button.as_ref().map(|s| s.id), Some(step_id::NEW_RECORD));
    let count = |h: &Harness<'_, App>| h.state().doc.as_ref().unwrap().db.tables[0].records.len();
    let before = count(&h);
    h.get_by_role_and_label(Role::Button, "go").click();
    h.run_steps(3);
    assert_eq!(count(&h), before + 1);
    i18n::set_french(None);
}

/// A segment's label box: no label on a new bar, the keyboard in it, its
/// hint; a word is a text; a formula refused is said and stays, with its
/// panel, its text typed.
#[test]
fn segment_label_typed_refused_and_kept() {
    let mut h = ml();
    h.state_mut().enter_layout();
    h.run_steps(3);
    let (ds, _) = parts(&mut h);
    ds.insert_button_bar(rect(40.0, 30.0, 84.0, 330.0));
    ds.show_inspector = false;
    let bar = *ds.sel.iter().next().unwrap();
    let segs = ds.segments(bar);
    assert!(segs.iter().all(|s| {
        let o = ds.object(*s).unwrap();
        o.label.is_none() && o.text.is_none()
    }));
    h.run_steps(4);
    h.get_by_label("Saisir le texte pour l'étiquette.");
    // (Typed where the keyboard is.)
    h.event(egui::Event::Text("Accueil".into()));
    h.run_steps(2);
    let label = |h: &Harness<'_, App>, i: usize| {
        let o = object(h, segs[i]);
        calc_text(h.state().doc.as_ref().unwrap(), o.label.as_ref().unwrap())
    };
    assert_eq!(label(&h, 0), "\"Accueil\"");
    click(&mut h, "Segment suivant");
    let name = "Indiquer le calcul";
    retype(&mut h, name, "Obtenir ( DateActuelle )");
    assert_eq!(label(&h, 1), "Obtenir ( DateActuelle )");
    retype(&mut h, name, "Obtenir ( DateActuelle ) +");
    click(&mut h, "Segment suivant");
    // Said, and nothing lost: still on the second segment.
    click(&mut h, "OK");
    assert!(h.query_all_by_label("2 sur 3").next().is_some());
    assert_eq!(text_box(&h, name).1, "Obtenir ( DateActuelle ) +");
    i18n::set_french(None);
}

/// A new popover button has no label, its popover « Popover » in French
/// too.
#[test]
fn new_popover_button_has_no_label() {
    let mut h = ml();
    h.state_mut().enter_layout();
    h.run_steps(3);
    let (ds, _) = parts(&mut h);
    ds.insert_popover_button(rect(40.0, 30.0, 70.0, 50.0));
    let id = *ds.sel.iter().next().unwrap();
    h.run_steps(3);
    let o = object(&h, id);
    assert_eq!((o.text, o.label), (None, None));
    let title = object(&h, o.popover.unwrap()).label.unwrap();
    let d = h.state().doc.as_ref().unwrap();
    assert_eq!(calc_text(d, &title), "\"Popover\"");
    i18n::set_french(None);
}

/// Web Viewer Setup: *OK* without a change keeps the address and the option
/// bits not known; an option ticked is stored; *Définir…* keeps a formula
/// refused.
#[test]
fn web_viewer_setup_options_and_address() {
    let mut h = ml();
    h.state_mut().enter_layout();
    h.run_steps(3);
    let (ds, d) = parts(&mut h);
    let flags = ly::web::INTERACTION | 0x4000;
    let id = ds.add(LayoutObject {
        kind: kind::EXTERNAL,
        bounds: rect(40.0, 30.0, 190.0, 330.0),
        external: Some((ly::WEB_VIEWER, flags)),
        url: Some(compile(d, "\"https://example.com/\"").unwrap()),
        ..Default::default()
    });
    settled(&mut h);
    let open = |h: &mut Harness<'_, App>| {
        let (ds, d) = parts(h);
        ds.select([id]);
        ds.open_web_setup_selected(d);
        h.run_steps(3);
    };
    let before = object(&h, id);
    open(&mut h);
    click(&mut h, "OK");
    assert_eq!(object(&h, id), before);
    assert_eq!(parts(&mut h).0.undo_steps().0, None);
    open(&mut h);
    click(&mut h, crate::i18n::tr("Display progress bar"));
    click(&mut h, "Définir...");
    click(&mut h, "Annuler");
    click(&mut h, "OK");
    let now = object(&h, id);
    assert_eq!(
        now.external,
        Some((ly::WEB_VIEWER, flags ^ ly::web::PROGRESS_BAR))
    );
    assert_eq!(now.url, before.url);
    i18n::set_french(None);
}

/// Inspector › Data formatting: a currency made decimal shows no symbol, on
/// every object selected.
#[test]
fn decimal_after_currency_has_no_symbol() {
    use fmp12::formats::{Notation, NumberStyle};
    let (mut h, ids) = with_fields(&[DataType::Number, DataType::Number]);
    let (ds, _) = parts(&mut h);
    for (id, style) in ids
        .iter()
        .zip([NumberStyle::Currency, NumberStyle::Percent])
    {
        let n = &mut ds
            .object_mut(*id)
            .unwrap()
            .format
            .as_mut()
            .unwrap()
            .fmt
            .number;
        (n.style, n.notation) = (style, Notation::After);
    }
    settled(&mut h);
    let (ds, _) = parts(&mut h);
    ds.sel = ids.iter().copied().collect::<BTreeSet<u64>>();
    ds.show_inspector = true;
    ds.tab = super::Tab::Data;
    h.run_steps(3);
    pick(&mut h, i18n::tr("Percent"), i18n::tr("Decimal"));
    for id in &ids {
        let n = object(&h, *id).format.unwrap().fmt.number;
        assert_eq!(
            (n.style, n.notation),
            (NumberStyle::Decimal, Notation::None)
        );
    }
    i18n::set_french(None);
}
