//! Layout mode's charts, button icons and themes driven through
//! `egui_kittest` (CHT-01/02, LAY-10, LAY-04, ADD-02), written through
//! `fmstore` and read back.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use fmstore::undo::Action;

use super::*;
use crate::ui_tests::{harness_for, shop_app, shot};

fn designer<'a>(h: &'a Harness<'_, App>) -> &'a design::Designer {
    h.state().designer.as_ref().unwrap()
}

/// Layout mode on the Invoices layout of [`shop_app`].
fn layout_mode() -> Harness<'static, App> {
    let mut h = harness_for(shop_app());
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
    h.run_steps(3);
    h
}

/// A mouse drag on the layout canvas, from and to layout coordinates.
fn drag_canvas(h: &mut Harness<'_, App>, from: (f32, f32), to: (f32, f32)) {
    let o = designer(h).canvas_origin;
    let (a, b) = (o + egui::vec2(from.0, from.1), o + egui::vec2(to.0, to.1));
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(a));
    h.run_steps(1);
    h.event(button(a, true));
    h.run_steps(1);
    for i in 1..=4 {
        h.event(egui::Event::PointerMoved(a + (b - a) * (i as f32 / 4.0)));
        h.run_steps(1);
    }
    h.event(button(b, false));
    h.run_steps(2);
}

/// The text inputs of window `title`, top to bottom.
fn inputs(h: &Harness<'_, App>, title: &str) -> Vec<egui::Pos2> {
    let w = h
        .get_all_by_role(egui::accesskit::Role::Window)
        .find(|w| w.accesskit_node().label().as_deref() == Some(title))
        .unwrap();
    let mut v: Vec<egui::Pos2> = w
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .map(|n| n.rect().center())
        .collect();
    v.sort_by(|a, b| a.y.total_cmp(&b.y));
    v
}

fn type_at(h: &mut Harness<'_, App>, at: egui::Pos2, text: &str) {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(at));
    h.event(button(true));
    h.event(button(false));
    h.run_steps(2);
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

/// Chart Setup's type list: picks `kind`.
fn pick_kind(h: &mut Harness<'_, App>, from: &'static str, kind: &'static str) {
    h.get_all_by_role(egui::accesskit::Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some(tr(from)))
        .unwrap()
        .click();
    h.run_steps(2);
    h.get_by_label(tr(kind)).click();
    h.run_steps(2);
}

/// The Chart tool, Chart Setup (type, title, series), OK (« Nouveau »),
/// Chart Setup again to change the type (« Formatage »), then File ›
/// Save's bytes: `fmstore::charts::read_chart` gives the chart back.
#[test]
fn chart_created_retyped_and_saved() {
    let mut h = layout_mode();
    h.get_by_label("[▥]").click();
    h.run_steps(2);
    drag_canvas(&mut h, (20.0, 140.0), (380.0, 380.0));
    h.run_steps(4);
    shot(&mut h, "cht_setup_new");
    pick_kind(&mut h, "Column", "Bar");
    let at = inputs(&h, tr("Chart Setup"));
    // Title, X title, Y title, X data, series 1, its name.
    type_at(&mut h, at[0], "\"Sizes\"");
    type_at(&mut h, at[4], "1");
    h.get_by_label(tr("OK")).click();
    h.run_steps(3);
    let chart = |h: &Harness<'_, App>| {
        let o = designer(h)
            .layout
            .objects
            .iter()
            .find(|o| o.chart.is_some());
        o.map(|o| (o.id, o.chart.as_deref().unwrap().clone()))
    };
    let (id, c) = chart(&h).expect("OK inserts the chart");
    let kind = |c: &fmstore::charts::Chart| c.settings.as_ref().and_then(|s| s.kind());
    assert_eq!(kind(&c), Some(fmstore::charts::ChartKind::Bar));
    let steps = h.state_mut().designer.as_mut().unwrap().undo_steps();
    assert_eq!(steps.0, Some(Action::New));
    // Format › Chart Setup… on the selected chart: Bar → Line.
    let app = h.state_mut();
    let (ds, doc) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
    ds.select([id]);
    ds.open_chart_setup_selected(doc);
    h.run_steps(2);
    pick_kind(&mut h, "Bar", "Line");
    h.get_by_label(tr("OK")).click();
    h.run_steps(3);
    let (_, c) = chart(&h).unwrap();
    assert_eq!(kind(&c), Some(fmstore::charts::ChartKind::Line));
    let steps = h.state_mut().designer.as_mut().unwrap().undo_steps();
    assert_eq!(steps.0, Some(Action::Format));
    // Layouts › Save Layout, then the bytes File › Save writes.
    save_layout(&mut h);
    let lid = designer(&h).layout.id;
    let out = crate::saved_bytes(h.state().doc.as_ref().unwrap(), None).unwrap();
    let back = fmstore::charts::read_chart(&out, lid, id as u32).unwrap();
    let bytes = |c: &fmstore::charts::Chart| c.settings.as_ref().map(|s| s.bytes.clone());
    assert_eq!((&back.calcs, bytes(&back)), (&c.calcs, bytes(&c)));
    assert_eq!(kind(&back), Some(fmstore::charts::ChartKind::Line));
}

/// Layouts › Save Layout through the menu.
fn save_layout(h: &mut Harness<'_, App>) {
    h.get_by_label(tr("Layouts")).click();
    h.run_steps(2);
    h.get_by_label_contains(if i18n::french() {
        "Enregistrer modèle"
    } else {
        "Save Layout"
    })
    .click();
    h.run_steps(3);
}

/// The button bar tool (segments at LAY-10's edges), then the
/// Inspector's built-in icon on the first segment (« Formatage »): File ›
/// Save's bytes hold it in the icon library and the segment's field 16
/// (`fmstore::layouts::Object::button_icon`).
#[test]
fn button_icon_set_and_read_back() {
    let mut h = layout_mode();
    h.get_by_label("[|||]").click();
    h.run_steps(2);
    drag_canvas(&mut h, (20.0, 140.0), (306.0, 170.0));
    h.run_steps(2);
    let ds = designer(&h);
    let bar = ds.selection()[0];
    let mut segs: Vec<&fmp12::layouts::LayoutObject> = ds
        .layout
        .objects
        .iter()
        .filter(|o| o.parent == Some(bar))
        .collect();
    segs.sort_by(|a, b| a.bounds.left.total_cmp(&b.bounds.left));
    let edges: Vec<(f64, f64)> = segs
        .iter()
        .map(|o| (o.bounds.left, o.bounds.right))
        .collect();
    assert_eq!(edges, [(1.0, 96.0), (96.0, 190.0), (190.0, 285.0)]);
    let seg = segs[0].id;
    h.state_mut().designer.as_mut().unwrap().select([seg]);
    h.run_steps(2);
    h.get_by_label(tr("Data")).click();
    h.run_steps(2);
    h.get_by_label(fmstore::icons::DEFAULT_ICON_NAME).click();
    h.run_steps(2);
    shot(&mut h, "lay10_icon_set");
    let icon = designer(&h)
        .layout
        .objects
        .iter()
        .find(|o| o.id == seg)
        .and_then(|o| o.icon)
        .expect("the segment has the icon");
    let steps = h.state_mut().designer.as_mut().unwrap().undo_steps();
    assert_eq!(steps.0, Some(Action::Format));
    save_layout(&mut h);
    let lid = designer(&h).layout.id;
    let out = crate::saved_bytes(h.state().doc.as_ref().unwrap(), None).unwrap();
    let lib = fmstore::icons::read_icons(&out).unwrap();
    let objs = fmstore::layouts::read_objects(&out, lid).unwrap();
    let o = objs
        .objects
        .iter()
        .find(|o| u64::from(o.id) == seg)
        .unwrap();
    let b = o.button_icon().unwrap();
    assert_eq!(b.icon, Some(icon.picture));
    let want = (u64::from(icon.size), u64::from(icon.position));
    assert_eq!((b.size, b.display), want);
    assert_eq!(lib[&icon.picture].name, fmstore::icons::DEFAULT_ICON_NAME);
    assert!(lib[&icon.picture].svg.contains("fm_fill"));
}

/// A second file in memory with one personal theme, « Serein » (BaseCraft's
/// theme saved under another identity), beside the blank file's own plain
/// theme (`org.basecraft.theme.plain`; it holds no Claris theme).
fn theme_source() -> Vec<u8> {
    use fmstore::themes as th;
    let mut src = fmp12::schema_edit::new_file("Source").unwrap();
    let t = th::Theme {
        name: "Serein".into(),
        internal_id: format!("{}test", th::CUSTOM_ID_PREFIX),
        previous_id: Some(th::BASECRAFT_ID.into()),
        family: th::CUSTOM_FAMILY.into(),
        ..th::basecraft_theme()
    };
    let who = fmp12::save::AUTHOR;
    th::add_theme(&mut src, &t, who, Default::default()).unwrap();
    src
}

fn window<'a>(h: &'a Harness<'_, App>, title: &str) -> Option<egui_kittest::Node<'a>> {
    h.query_all_by_role(egui::accesskit::Role::Window)
        .find(|w| w.accesskit_node().label().as_deref() == Some(title))
}

/// Layouts › Change Theme… › Import Themes… from a second in-memory file
/// (ADD-02): only its personal theme is offered; Cancel in Change Theme
/// drops the import, OK keeps it and gives the layout the theme
/// (« Formatage »); File › Save writes it.
#[test]
fn import_personal_theme() {
    let src = theme_source();
    let offered = fmstore::themes::importable_themes(&src).unwrap();
    assert_eq!(offered.len(), 1, "only the personal theme");
    let mut h = layout_mode();
    let themes = |h: &Harness<'_, App>| {
        let d = h.state().doc.as_ref().unwrap();
        fmstore::themes::read_theme_catalogue(d.file.bytes()).unwrap()
    };
    let before = themes(&h);
    let change = |h: &mut Harness<'_, App>| {
        h.get_by_label(tr("Layouts")).click();
        h.run_steps(3);
        // The menu's first click can miss here while the menu stays open:
        // a second one.
        for _ in 0..2 {
            if window(h, tr("Change Theme")).is_some() {
                break;
            }
            h.get_by_label_contains(if i18n::french() {
                "Modifier le thème"
            } else {
                "Change Theme"
            })
            .click();
            h.run_steps(3);
        }
        assert!(window(h, tr("Change Theme")).is_some());
    };
    let import = |h: &mut Harness<'_, App>| {
        let ds = h.state_mut().designer.as_mut().unwrap();
        ds.import_themes_from("Source.fmp12".into(), theme_source());
        h.run_steps(2);
        let w = window(h, tr("Import Themes")).unwrap();
        assert_eq!(
            w.get_all_by_role(egui::accesskit::Role::CheckBox).count(),
            1
        );
        w.get_by_label("Serein").click();
        h.run_steps(2);
        window(h, tr("Import Themes"))
            .unwrap()
            .get_by_label(tr("OK"))
            .click();
        h.run_steps(2);
        assert!(window(h, tr("Import Themes")).is_none());
        // The imported theme is listed and selected.
        window(h, tr("Change Theme"))
            .unwrap()
            .get_by_label("Serein");
    };
    // Cancel: nothing reaches the file.
    change(&mut h);
    import(&mut h);
    shot(&mut h, "add02_imported");
    window(&h, tr("Change Theme"))
        .unwrap()
        .get_by_label(tr("Cancel"))
        .click();
    h.run_steps(2);
    assert_eq!(themes(&h), before);
    // OK: the theme is added and the layout takes it.
    change(&mut h);
    import(&mut h);
    window(&h, tr("Change Theme"))
        .unwrap()
        .get_by_label(tr("OK"))
        .click();
    h.run_steps(3);
    let after = themes(&h);
    assert_eq!(after.len(), before.len() + 1);
    let (id, t) = after.iter().find(|(_, t)| t.name == "Serein").unwrap();
    assert!(t.personal());
    assert_eq!(designer(&h).layout.theme, *id);
    let steps = h.state_mut().designer.as_mut().unwrap().undo_steps();
    assert_eq!(steps.0, Some(Action::Format));
    save_layout(&mut h);
    let lid = designer(&h).layout.id;
    let out = crate::saved_bytes(h.state().doc.as_ref().unwrap(), None).unwrap();
    let entries = fmstore::layouts::read_layouts(&out).unwrap();
    assert_eq!(entries[&lid].theme, Some(*id));
}

/// LAY-04: a new layout gets BaseCraft's own theme, added once.
#[test]
fn new_layout_gets_basecraft_theme() {
    let mut app = shop_app();
    let d = app.doc.as_mut().unwrap();
    let to = d.layouts[app.layout].table_occurrence as u32 & 0xFFF;
    let op = design::LayoutOp::New {
        name: "Fresh".into(),
        to,
    };
    let i = design::run_layout_op(d, app.layout, &op).unwrap();
    let id = d.layouts[i].id;
    let cat = fmstore::themes::read_theme_catalogue(d.file.bytes()).unwrap();
    let ours: Vec<u32> = cat
        .iter()
        .filter(|(_, t)| t.internal_id == fmstore::themes::BASECRAFT_ID)
        .map(|(k, _)| *k)
        .collect();
    assert_eq!(ours.len(), 1);
    let entries = fmstore::layouts::read_layouts(d.file.bytes()).unwrap();
    assert_eq!(entries[&id].theme, Some(ours[0]));
    assert_eq!(d.layouts[i].theme, ours[0]);
}

/// LAY-04: Browse mode draws a field of a new layout (BaseCraft's theme)
/// with the theme's white fill and 1 pt grey border
/// (`fmstore::themes::neutral_styles`), not the defaults (neither).
#[test]
fn basecraft_theme_draws_fields() {
    let mut app = shop_app();
    let d = app.doc.as_mut().unwrap();
    let occ = d.layouts[app.layout].table_occurrence as u32;
    let to = occ & 0xFFF;
    let op = design::LayoutOp::New {
        name: "Fresh".into(),
        to,
    };
    let i = design::run_layout_op(d, app.layout, &op).unwrap();
    let (id, body) = (d.layouts[i].id, &d.layouts[i].parts);
    let top = body.iter().find(|p| p.kind == 4).unwrap().top + 10.0;
    let field = d.db.table_of(to).unwrap().fields[0].id;
    let mut bytes = d.file.bytes().to_vec();
    let b = fmstore::layouts::Bounds {
        top,
        left: 20.0,
        bottom: top + 22.0,
        right: 200.0,
    };
    let fr = fmstore::scripts::FieldRef {
        occurrence: occ,
        field,
    };
    let rec = fmstore::layouts::field_record(b, fr, fmstore::layouts::DISPLAY_EDIT, None);
    let place = fmstore::layouts::Place::Auto;
    let st = fmstore::update::Layout::default();
    fmstore::layouts::add_object(&mut bytes, id, rec, place, fmp12::save::AUTHOR, st).unwrap();
    app.open("Shop".into(), bytes);
    let d = app.doc.as_ref().unwrap();
    app.layout = d.layouts.iter().position(|l| l.id == id).unwrap();
    let mut h = harness_for(app);
    h.run_steps(3);
    shot(&mut h, "lay04_basecraft_field");
    let input = h
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .find(crate::ui_tests::below_toolbar)
        .unwrap()
        .rect();
    // The field's box: a rectangle around its editor, narrower than the page.
    let boxes: Vec<&egui::epaint::RectShape> = h
        .output()
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Rect(r) if r.rect.contains(input.center()) && r.rect.width() < 250.0 => {
                Some(r)
            }
            _ => None,
        })
        .collect();
    let grey = egui::Color32::from_gray(153);
    assert!(
        boxes.iter().any(|r| r.fill == egui::Color32::WHITE),
        "{boxes:?}"
    );
    assert!(
        boxes
            .iter()
            .any(|r| r.stroke.width == 1.0 && r.stroke.color == grey),
        "{boxes:?}"
    );
}
