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

/// The shop's Invoices layout with a text `pc` (103); field ClientId
/// (100) linked to it.
fn labelled() -> App {
    let mut app = crate::ui_tests::shop_app();
    let i = app.layout;
    let l = &mut app.doc.as_mut().unwrap().layouts[i];
    let mut b = l
        .objects
        .iter()
        .find(|o| o.id == 100)
        .unwrap()
        .bounds
        .clone();
    (b.top, b.bottom) = (b.top + 40.0, b.bottom + 40.0);
    l.objects.push(fmp12::layouts::LayoutObject {
        id: 103,
        kind: fmp12::layouts::kind::TEXT,
        bounds: b,
        text: Some("pc".into()),
        ..Default::default()
    });
    let o = l.objects.iter_mut().find(|o| o.id == 100).unwrap();
    o.label_key = Some(103);
    app
}

/// §2.6 (I07–I13, I17): the Accessibility Inspector's label link, title
/// and help, one undo step each, saved, copied, duplicated and deleted
/// with the object.
#[test]
fn accessibility_inspector() {
    use egui_kittest::kittest::{NodeT, Queryable};
    type H = egui_kittest::Harness<'static, App>;
    let _one = crate::fmclip::tests::ONE.lock();
    crate::prefs::set_flag(crate::prefs::A11Y_INSPECTOR, true);
    let mut h = crate::ui_tests::harness_for(labelled());
    h.run_steps(3);
    // After the start, which sets the preferences' language.
    crate::i18n::set_french(Some(true));
    h.state_mut().enter_layout();
    h.run_steps(3);
    fn ds(h: &mut H) -> &mut design::Designer {
        h.state_mut().designer.as_mut().unwrap()
    }
    fn object(h: &mut H, id: u64) -> fmp12::layouts::LayoutObject {
        let all = &ds(h).layout.objects;
        all.iter().find(|o| o.id == id).unwrap().clone()
    }
    let source = |h: &mut H, c: Option<Vec<u8>>| {
        c.map(|c| design::objects::calc_text(h.state().doc.as_ref().unwrap(), &c))
    };
    let click = |h: &mut H, id: u64| {
        let r = object(h, id).bounds;
        let o = ds(h).canvas_origin;
        let pos = o + egui::vec2(r.left as f32 + 6.0, r.top as f32 + 8.0);
        h.event(egui::Event::PointerMoved(pos));
        h.run_steps(1);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.run_steps(1);
        }
        h.run_steps(2);
    };
    let box_role = |name: &str| match name {
        "Aide" => egui::accesskit::Role::MultilineTextInput,
        _ => egui::accesskit::Role::TextInput,
    };
    let button = |h: &H, name: &str| {
        h.query_by_role_and_label(egui::accesskit::Role::Button, name)
            .is_some()
    };
    let field = |h: &H, name: &str| {
        let n = h.get_by_role_and_label(box_role(name), name);
        (
            n.accesskit_node().value().unwrap_or_default(),
            n.accesskit_node().is_disabled(),
        )
    };
    // Typed into a box, which is then left.
    let typed = |h: &mut H, name: &str, text: &str| {
        let role = box_role(name);
        h.get_by_role_and_label(role, name).focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        if text.is_empty() {
            h.key_press(egui::Key::Delete);
        } else {
            h.get_by_role_and_label(role, name).type_text(text);
        }
        h.run_steps(2);
        let ctx = h.ctx.clone();
        ctx.memory_mut(|m| m.focused().inspect(|f| m.surrender_focus(*f)));
        h.run_steps(3);
    };

    // I13: « × », then the box and the label text.
    ds(&mut h).select([100]);
    h.run_steps(2);
    assert!(button(&h, "pc"), "the label's text");
    h.get_by_label("Supprimer le lien avec l'étiquette").click();
    h.run_steps(2);
    assert_eq!(object(&mut h, 100).label_key, None);
    h.get_by_label("Cliquer pour sélectionner...").click();
    h.run_steps(2);
    assert!(button(&h, "Sélectionner un objet étiquette"));
    click(&mut h, 103);
    assert_eq!(object(&mut h, 100).label_key, Some(103));
    assert_eq!(ds(&mut h).selection(), vec![100], "still selected");
    assert!(button(&h, "pc"));
    // One undo step each.
    ds(&mut h).undo();
    assert_eq!(object(&mut h, 100).label_key, None);
    ds(&mut h).undo();
    assert_eq!(object(&mut h, 100).label_key, Some(103));

    // I08, I09: what the box stores.
    for (text, stored) in [
        ("Bonjour", "\"Bonjour\""),
        ("plain title", "\"plain title\""),
        ("a\"b", "\"a\\\"b\""),
        ("pc", "\"pc\""),
        ("Nom & \" x\"", "\"Nom & \\\" x\\\"\""),
        ("1+1", "1+1"),
        ("\"q\" & 1", "\"q\" & 1"),
        ("Get ( LayoutName )", "Get ( LayoutName )"),
    ] {
        typed(&mut h, "Aide", text);
        assert!(!button(&h, "OK"), "{text}: no alert");
        let c = object(&mut h, 100).acc_help;
        assert_eq!(source(&mut h, c).as_deref(), Some(stored), "{text}");
    }
    assert_eq!(field(&h, "Aide").0, "Obtenir ( NomModèle )");
    ds(&mut h).undo();
    let c = object(&mut h, 100).acc_help;
    assert_eq!(source(&mut h, c).as_deref(), Some("\"q\" & 1"), "one step");

    // I10: an alert, each time the box is left; the text stays, the
    // value too.
    for (text, alert) in [
        (
            "1 +",
            "Entrez ici un nombre, une constante de texte, un nom de rubrique ou “(”.",
        ),
        (
            "Abs (",
            "Entrez ici un nombre, une constante de texte, un nom de rubrique ou “(”.",
        ),
        ("Gauche ( \"abc\" ; 2 )", "Cette fonction n'existe pas."),
        ("Clients::pc", "La table indiquée est introuvable."),
    ] {
        typed(&mut h, "Aide", text);
        for _ in 0..2 {
            h.get_by_label(alert);
            h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
                .click();
            h.run_steps(3);
            assert!(h.query_by_label(alert).is_none(), "{text}");
            assert_eq!(field(&h, "Aide").0, text);
            h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Titre")
                .focus();
            h.run_steps(2);
            let ctx = h.ctx.clone();
            ctx.memory_mut(|m| m.focused().inspect(|f| m.surrender_focus(*f)));
            h.run_steps(3);
        }
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .click();
        h.run_steps(3);
    }
    let c = object(&mut h, 100).acc_help;
    assert_eq!(source(&mut h, c).as_deref(), Some("\"q\" & 1"));
    // I11: emptied, no value.
    typed(&mut h, "Aide", "");
    assert_eq!(object(&mut h, 100).acc_help, None);
    typed(&mut h, "Aide", "HB");

    // I07: the pencil's dialog.
    typed(&mut h, "Titre", "T1");
    h.get_by_label("Modifier le titre").click();
    h.run_steps(3);
    let note = "Ce calcul sera évalué en fonction du contexte déterminé lors de l'exécution.";
    assert!(h.query_by_label_contains(note).is_some());
    assert!(
        h.query_by_label_contains("Le résultat du calcul doit être Texte")
            .is_some()
    );
    let edit = h
        .get_all_by_role(egui::accesskit::Role::MultilineTextInput)
        .find(|n| n.accesskit_node().value().as_deref() == Some("\"T1\""))
        .expect("the formula");
    edit.focus();
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::End);
    h.run_steps(1);
    h.event(egui::Event::Text(" & Obtenir ( NomModèle )".into()));
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
    let c = object(&mut h, 100).acc_title;
    let t1 = "\"T1\" & Get ( LayoutName )";
    assert_eq!(source(&mut h, c).as_deref(), Some(t1));

    // I12: several, then nothing.
    ds(&mut h).select([100, 103]);
    h.run_steps(2);
    let many = "Sélections multiples";
    assert_eq!(field(&h, "Titre"), (many.into(), true));
    assert_eq!(field(&h, "Aide"), (many.into(), true));
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, many)
            .accesskit_node()
            .is_disabled()
    );
    ds(&mut h).select([]);
    h.run_steps(2);
    assert_eq!(field(&h, "Titre"), (String::new(), true));

    // Copied with its label and pasted: the link follows the copy; the
    // French names of the snippet come back as the engine's.
    ds(&mut h).select([100, 103]);
    let linked = |h: &mut H, before: &[u64]| {
        let new: Vec<_> = (ds(h).layout.objects.iter())
            .filter(|o| !before.contains(&o.id))
            .cloned()
            .collect();
        let f = new.iter().find(|o| o.kind == 1).unwrap().clone();
        let text = new.iter().find(|o| o.kind == 2).unwrap().id;
        assert_eq!(f.label_key, Some(text));
        (source(h, f.acc_title), source(h, f.acc_help))
    };
    let both = (Some(t1.to_string()), Some("\"HB\"".to_string()));
    let ids = |h: &mut H| {
        ds(h)
            .layout
            .objects
            .iter()
            .map(|o| o.id)
            .collect::<Vec<_>>()
    };
    let before = ids(&mut h);
    let app = h.state_mut();
    let (ds_, d) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
    crate::fmclip::copy_layout(ds_, d, None);
    let xml = crate::fmclip::snippet(None).unwrap();
    assert!(
        xml.contains("<AccTitle>") && xml.contains("<AccHelp>"),
        "{xml}"
    );
    let xml = xml.replace("Get ( LayoutName )", "Obtenir ( NomModèle )");
    assert_eq!(crate::fmclip::paste_layout(ds_, d, &xml), 2);
    assert_eq!(linked(&mut h, &before), both, "pasted");
    let before = ids(&mut h);
    ds(&mut h).select([100, 103]);
    ds(&mut h).duplicate();
    assert_eq!(linked(&mut h, &before), both, "duplicated");

    // Saved and reopened.
    let save = |h: &mut H| {
        let app = h.state_mut();
        let d = app.doc.as_mut().unwrap();
        app.designer.as_mut().unwrap().apply(d);
        let b = crate::saved_bytes(d, None).unwrap();
        // docs/FORMAT.md: every node on the way to a value is declared.
        let items = fmstore::tree::scan_items(&b).unwrap();
        let mut declared = items.clone();
        fmstore::tree::declare_nodes(&mut declared);
        assert_eq!(declared.len(), items.len());
        let file = fmp12::File::from_bytes(b).unwrap();
        let all = fmp12::layouts::layouts(&file).unwrap();
        let l = all.into_iter().find(|l| l.name == "Invoices").unwrap();
        l.objects.into_iter().find(|o| o.id == 100).unwrap()
    };
    let o = save(&mut h);
    // §2.6.1 I15: the tokens `"HB"` has in FileMaker's file.
    assert_eq!(o.acc_help.as_deref(), Some(&[0x13, 2, 0x12, 0x18, 0][..]));
    let calcs = (source(&mut h, o.acc_title), source(&mut h, o.acc_help));
    assert_eq!((calcs, o.label_key), (both.clone(), Some(103)), "saved");
    // v1.4 §2.6.2 (I22): the label deleted, the field shows and copies
    // none, its link left as it is; an object made after does not become
    // its label, even one that would get the id.
    ds(&mut h).select([103]);
    ds(&mut h).delete_selection();
    ds(&mut h).select([100]);
    h.run_steps(2);
    assert!(button(&h, "Cliquer pour sélectionner..."));
    let copied = |h: &mut H| {
        let app = h.state_mut();
        let (ds, d) = (app.designer.as_ref().unwrap(), app.doc.as_ref().unwrap());
        crate::fmclip::copy_layout(ds, d, None);
        crate::fmclip::snippet(None).unwrap()
    };
    let xml = copied(&mut h);
    assert!(xml.contains(" LabelKey=\"0\""), "{xml}");
    let o = save(&mut h);
    let calcs = (source(&mut h, o.acc_title), source(&mut h, o.acc_help));
    assert_eq!((calcs, o.label_key), (both, Some(103)), "label deleted");
    let xml = {
        let d = h.state().doc.as_ref().unwrap();
        let b = crate::saved_bytes(d, None).unwrap();
        let f = fmp12::File::from_bytes(b).unwrap();
        script::xmlcopy::save_as_xml(&f, "f.fmp12", false, false, &[]).unwrap()
    };
    assert!(xml.contains("<Label>103</Label>"));
    // Undone after the save too, the text is back, and labels it.
    ds(&mut h).undo();
    ds(&mut h).select([100]);
    h.run_steps(2);
    assert!(button(&h, "pc"));
    let xml = copied(&mut h);
    let key = object(&mut h, 100).label_key.unwrap();
    let text = object(&mut h, key).text;
    assert_eq!(text.as_deref(), Some("pc"));
    assert!(!xml.contains(" LabelKey=\"0\""), "{xml}");
    let dead = ids(&mut h).into_iter().max().unwrap() + 1;
    let all = &mut ds(&mut h).layout.objects;
    all.iter_mut().find(|o| o.id == 100).unwrap().label_key = Some(dead);
    ds(&mut h).select([101]);
    ds(&mut h).duplicate();
    assert!(!ids(&mut h).contains(&dead));
    assert_eq!(save(&mut h).label_key, Some(dead));
    crate::prefs::set_flag(crate::prefs::A11Y_INSPECTOR, false);
    crate::i18n::set_french(None);
}

/// §2.6.2 (I20, I21) in Browse and Find mode: the label's text, else the
/// title, names the object for screen readers, the help describes it; a
/// concealed field's content is not told, by itself or by a formula.
#[test]
fn accessibility_values_told() {
    use egui_kittest::kittest::{NodeT, Queryable};
    use fmp12::layouts::field_flags::CONCEALED;
    let mut app = labelled();
    let i = app.layout;
    let d = app.doc.as_ref().unwrap();
    let c = |s: &str| Some(design::objects::compile(d, s).unwrap());
    let plain = c("\"Name of \" & Get ( LayoutName )");
    let (help, secret) = (c("\"Pick \" & 1"), c("\"Is \" & Invoices::Size"));
    let size = d.db.eval_tokens(
        secret.as_ref().unwrap(),
        d.db.table_of((d.layouts[i].table_occurrence & 0xFFF) as u32)
            .unwrap()
            .id,
        0,
        Some(0),
    );
    assert_eq!(size.to_text(), "Is M");
    let l = &mut app.doc.as_mut().unwrap().layouts[i];
    for o in &mut l.objects {
        match o.id {
            // The label wins.
            100 => o.acc_title = plain.clone(),
            101 => (o.acc_title, o.acc_help) = (plain.clone(), help.clone()),
            102 => {
                o.field_flags |= CONCEALED;
                o.acc_title = secret.clone();
                o.acc_help = help.clone();
            }
            // An object without a widget.
            103 => o.acc_help = help.clone(),
            _ => {}
        }
    }
    let mut h = crate::ui_tests::harness_for(app);
    h.run_steps(4);
    let told = |h: &egui_kittest::Harness<'_, App>, find: bool| {
        let role = egui::accesskit::Role::TextInput;
        h.get_by_role_and_label(role, "pc");
        let n = h.get_by_role_and_label(role, "Name of Invoices");
        assert_eq!(n.accesskit_node().data().description(), Some("Pick 1"));
        let mut described = 0;
        for n in h.query_all(egui_kittest::kittest::by()) {
            let a = n.accesskit_node();
            let d = a.data();
            described += usize::from(d.description() == Some("Pick 1"));
            for s in [d.label(), d.description(), d.value()]
                .into_iter()
                .flatten()
            {
                assert!(s != "M" && !s.contains("Is "), "find {find}: {s:?}");
            }
        }
        assert_eq!(described, 3, "find {find}");
    };
    told(&h, false);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(4);
    assert_eq!(h.state().mode(), Mode::Find);
    told(&h, true);
}

/// §2.6.2: a field nobody can type in is told by its label too, and one
/// whose label was deleted has no name; the texts are elements of their
/// own, with or without character styles; no field's name is told.
#[test]
fn accessibility_of_fields_without_an_editor() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut app = labelled();
    let i = app.layout;
    let l = &mut app.doc.as_mut().unwrap().layouts[i];
    let mut styled = l.objects.iter().find(|o| o.id == 103).unwrap().clone();
    styled.id = 104;
    styled.text = Some("Page {{1015}}".into());
    (styled.bounds.top, styled.bounds.bottom) = (300.0, 320.0);
    l.objects.push(styled);
    for o in &mut l.objects {
        match o.id {
            100 => o.field_flags |= fmstore::layouts::FO_BROWSE_VIEW,
            101 => o.label_key = Some(999),
            _ => {}
        }
    }
    let mut h = crate::ui_tests::harness_for(app);
    h.run_steps(4);
    h.get_by_role_and_label(Role::Group, "pc");
    h.get_by_role_and_label(Role::Label, "pc");
    h.get_by_role_and_label(Role::Label, "Page ?");
    // As AccessKit's own filter leaves out what is not told.
    for n in h.query_all(egui_kittest::kittest::by()) {
        let a = n.accesskit_node();
        let name = a.data().label().unwrap_or_default();
        assert!(
            a.role() == Role::GenericContainer || !name.contains("::"),
            "{name}"
        );
    }
}

/// A label hidden with the group it is in is not told either: the title
/// names the field.
#[test]
fn a_label_in_a_hidden_group_is_not_told() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    for (hide, name, other) in [("0", "pc", "Title"), ("1", "Title", "pc")] {
        let mut app = labelled();
        let d = app.doc.as_ref().unwrap();
        let c = |s: &str| Some(design::objects::compile(d, s).unwrap());
        let (hide, title) = (c(hide), c("\"Title\""));
        let l = &mut app.doc.as_mut().unwrap().layouts[app.layout];
        let label = l.objects.iter_mut().find(|o| o.id == 103).unwrap();
        let mut group = label.clone();
        label.parent = Some(104);
        let b = &mut label.bounds;
        (b.right, b.bottom) = (b.right - b.left, b.bottom - b.top);
        (b.left, b.top) = (0.0, 0.0);
        (group.id, group.kind, group.text) = (104, fmstore::layouts::OBJ_GROUP, None);
        group.hide = hide;
        l.objects.push(group);
        l.objects
            .iter_mut()
            .find(|o| o.id == 100)
            .unwrap()
            .acc_title = title;
        let mut h = crate::ui_tests::harness_for(app);
        h.run_steps(4);
        h.get_by_role_and_label(Role::TextInput, name);
        assert!(h.query_by_label(other).is_none(), "{other}");
    }
}

/// Two windows of one file: one left in Layout mode with unsaved changes,
/// a Browse window in front. Quitting asks about the layout (or saves
/// it); the app does not close with the changes dropped.
#[test]
#[ignore = "defect found 2026-12-29"]
fn quit_keeps_a_background_windows_layout_changes() {
    let mut app = y2();
    app.new_window();
    app.enter_layout();
    let ds = app.designer.as_mut().unwrap();
    ds.insert_new_text("unsaved".into(), 0);
    assert!(ds.changed());
    app.select_window("Y2");
    assert_eq!(app.front_name(), "Y2");
    assert_eq!(app.mode(), Mode::Browse);
    let quits = app.quit();
    let d = app.doc.as_ref().unwrap();
    let text = |o: &fmp12::layouts::LayoutObject| o.text.as_deref() == Some("unsaved");
    let kept = d.layouts.iter().any(|l| l.objects.iter().any(text));
    assert!(
        !quits || kept,
        "the app quits at once; the other window's new text is not in the file"
    );
}
