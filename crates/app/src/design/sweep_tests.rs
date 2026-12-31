//! The 2026-12-15 sweep run's vectors on Layout mode: LAY-13 v1.1 §2.3
//! and APP-09 v1.2 §2.6 (insertion with no earlier click, the inserted
//! sizes, Show Popover), LAY-14 v1.2 §2.8 (guide defaults, a group on the
//! clipboard), APP-11 v1.1 §2.6 (Format on a text object), APP-15 v1.1
//! §2.7.1 (Orientation, swatch counts), LAY-09 v1.12 §2.1.5 (« Calcul »'s
//! result types) and APP-13 v1.2 §2.5 (New Window from Layout mode).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::menus::Node;
use crate::{App, Mode};

fn doc() -> Doc {
    let mut app = crate::ui_tests::shop_app();
    app.doc.take().unwrap()
}

/// The shop file in Layout mode.
pub(super) fn layout_app() -> App {
    let mut app = crate::ui_tests::shop_app();
    app.enter_layout();
    assert_eq!(app.mode(), Mode::Layout);
    app
}

/// Item or sub-menu `path` of the menu bar: (enabled, checked, the
/// sub-menu's items).
pub(super) fn menu_node(app: &mut App, path: &[&str]) -> (bool, bool, Vec<(String, bool, bool)>) {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let bar = app.menu_bar_model(&ctx);
    fn flat(nodes: &[Node]) -> Vec<&Node> {
        nodes
            .iter()
            .flat_map(|n| match n {
                Node::Dyn(v) => flat(v),
                n => vec![n],
            })
            .collect()
    }
    let m = bar.iter().find(|m| m.label == path[0]).expect(path[0]);
    let mut items = &m.items;
    let mut found = None;
    for (k, label) in path[1..].iter().enumerate() {
        let n = flat(items)
            .into_iter()
            .find(|n| match n {
                Node::Item(i) => i.label == *label,
                Node::Sub { label: l, .. } => l == label,
                _ => false,
            })
            .expect(label);
        match n {
            Node::Item(i) => {
                assert_eq!(k + 2, path.len(), "{label} is an item");
                return (i.on, i.checked, Vec::new());
            }
            Node::Sub { on, items: sub, .. } => {
                found = Some(*on);
                items = sub;
            }
            _ => unreachable!(),
        }
    }
    let list = flat(items)
        .into_iter()
        .filter_map(|n| match n {
            Node::Item(i) => Some((i.label.clone(), i.on, i.checked)),
            _ => None,
        })
        .collect();
    (found.unwrap(), false, list)
}

fn b4(b: &Bounds) -> [f64; 4] {
    [b.top, b.left, b.bottom, b.right]
}

/// LAY-13 v1.1 §2.3: Insert › Field/Control › Edit Box with no click yet
/// lands right of the layout (1485, 369 for a 1032 pt layout), 253 × 32,
/// without a label; a second insert lands on the same spot.
#[test]
fn edit_box_with_no_click() {
    let d = doc();
    let mut ds = Designer::new(&d, 0);
    let w = ds.layout.width;
    for _ in 0..2 {
        ds.open_insert_control(0);
        let Some(Dialog::Field { rect, label, .. }) = &ds.dialog else {
            panic!("no Field dialog");
        };
        assert_eq!(b4(rect), [369.0, w + 453.0, 401.0, w + 706.0]);
        assert!(!label, "no label with no click");
        ds.dialog = None;
    }
    // After a click: centred on it, with the label, as before.
    ds.place = Some(egui::pos2(517.0, 185.0));
    ds.open_insert_control(0);
    let Some(Dialog::Field { rect, label, .. }) = &ds.dialog else {
        panic!();
    };
    assert_eq!(b4(rect), [169.0, 390.5, 201.0, 643.5]);
    assert!(label);
}

/// APP-09 v1.2 §2.6: with no click yet, a popover button 20 × 30 at
/// (W + 570, 379) and its popover 290 × 400, 11 pt right of it and 185 pt
/// above it; a button bar 300 × 44 at (W + 430, 363), its first segment
/// 99 × 42 at (1, 1). A second insert lands on the same spot.
#[test]
fn popover_button_and_bar_with_no_click() {
    let d = doc();
    let mut ds = Designer::new(&d, 0);
    let w = ds.layout.width;
    let last = |ds: &Designer, k: u64| {
        ds.layout
            .objects
            .iter()
            .filter(|o| o.kind == k)
            .max_by_key(|o| o.id)
            .unwrap()
            .clone()
    };
    for _ in 0..2 {
        ds.insert_now(Tool::PopoverButton);
        let b = last(&ds, fmp12::layouts::kind::POPOVER_BUTTON);
        assert_eq!(b4(&b.bounds), [379.0, w + 570.0, 409.0, w + 590.0]);
        let p = ds.object(b.popover.unwrap()).unwrap();
        assert_eq!(b4(&p.bounds), [194.0, w + 601.0, 594.0, w + 891.0]);
    }
    // The spec's numbers, for its 1032 pt layout.
    assert_eq!(1032.0 + 570.0 + 20.0 + 11.0, 1633.0);
    for _ in 0..2 {
        ds.insert_now(Tool::ButtonBar);
        let bar = last(&ds, fmp12::layouts::kind::BUTTON_BAR);
        assert_eq!(b4(&bar.bounds), [363.0, w + 430.0, 407.0, w + 730.0]);
        let mut segs: Vec<_> = ds
            .layout
            .objects
            .iter()
            .filter(|o| o.parent == Some(bar.id))
            .collect();
        segs.sort_by(|a, b| a.bounds.left.total_cmp(&b.bounds.left));
        assert_eq!(b4(&segs[0].bounds), [1.0, 1.0, 43.0, 100.0]);
    }
    // After a click: at the click, the same sizes.
    ds.place = Some(egui::pos2(517.0, 185.0));
    ds.insert_now(Tool::PopoverButton);
    let b = last(&ds, fmp12::layouts::kind::POPOVER_BUTTON);
    assert_eq!(b4(&b.bounds), [185.0, 517.0, 215.0, 537.0]);
}

/// APP-09 v1.2 §2.6: Format › Show Popover is enabled with a popover
/// button selected and never checked; greyed with nothing selected.
#[test]
fn show_popover_not_a_check_item() {
    let mut app = layout_app();
    assert!(!menu_node(&mut app, &["Format", "Show Popover"]).0);
    app.designer
        .as_mut()
        .unwrap()
        .insert_now(Tool::PopoverButton);
    assert_eq!(
        menu_node(&mut app, &["Format", "Show Popover"]),
        (true, false, Vec::new())
    );
}

/// LAY-14 v1.2 §2.8: Show Guides, Snap to Guides and Dynamic Guides on
/// in a new Layout mode session, the grid off; Snap to Guides off stops
/// the snapping; Page Margins greyed, Page Breaks a check item.
#[test]
fn guide_defaults() {
    let mut app = layout_app();
    for p in [
        &["View", "Guides", "Show Guides"][..],
        &["View", "Guides", "Snap to Guides"],
        &["View", "Dynamic Guides"],
    ] {
        assert_eq!(menu_node(&mut app, p), (true, true, Vec::new()), "{p:?}");
    }
    for p in [
        &["View", "Grid", "Show Grid"],
        &["View", "Grid", "Snap to Grid"],
    ] {
        assert_eq!(menu_node(&mut app, p), (true, false, Vec::new()), "{p:?}");
    }
    assert!(!menu_node(&mut app, &["View", "Page Margins"]).0);
    assert_eq!(
        menu_node(&mut app, &["View", "Page Breaks"]),
        (true, false, Vec::new())
    );
    // APP-13 v1.5 §2.7: View › Show, in FileMaker's order and state.
    let show = menu_node(&mut app, &["View", "Show"]).2;
    let on = |n: &(String, bool, bool)| (n.0.clone(), n.2);
    let want = [
        ("Buttons", false),
        ("Sample Data", false),
        ("Text Boundaries", false),
        ("Field Boundaries", true),
        ("Sliding Objects", false),
        ("Non-Printing Objects", false),
        ("Popover Buttons", false),
        ("Placeholder Text", true),
        ("Hide Condition", true),
        ("Conditional Formatting", true),
        ("Script Triggers", true),
        ("Quick Find", false),
        ("Tooltips", true),
    ];
    assert_eq!(
        show.iter().map(on).collect::<Vec<_>>(),
        want.map(|(n, c)| (n.to_string(), c))
    );
    let ds = app.designer.as_mut().unwrap();
    ds.layout.guides = vec![fmp12::layouts::Guide {
        vertical: true,
        at: 300.0,
    }];
    assert_eq!(ds.snap_point(297.0, 50.0), (300.0, 50.0));
    ds.snap_guides = false;
    assert_eq!(ds.snap_point(297.0, 50.0), (297.0, 50.0));
}

/// LAY-14 v1.2 §2.8: a group on the clipboard is an object of type
/// `GroupButton` with the union's bounds, holding its members with bounds
/// relative to it, not repeated at the top level.
#[test]
fn group_on_the_clipboard() {
    let mut d = doc();
    let mut ds = Designer::new(&d, 0);
    for x in [517.0, 687.0] {
        ds.place = Some(egui::pos2(x, 315.0));
        ds.insert_shape(kind::RECT);
    }
    let rects: Vec<u64> = ds
        .layout
        .objects
        .iter()
        .filter(|o| o.kind == kind::RECT)
        .map(|o| o.id)
        .collect();
    ds.sel = rects.iter().copied().collect();
    ds.group();
    ds.apply(&mut d);
    write_layouts(&mut d).unwrap();
    let ids = ds.clip_ids().unwrap();
    let o = fmstore::xmlcopy::Options::default();
    let xml = fmstore::xmlcopy::layout_objects(d.file.bytes(), ds.layout.id, &ids, &o, 0).unwrap();
    assert_eq!(xml.matches("type=\"GroupButton\"").count(), 1, "{xml}");
    assert_eq!(xml.matches("type=\"Rectangle\"").count(), 2, "{xml}");
    let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s} in {xml}"));
    // The group first, the union; then its members, relative.
    let g = at("type=\"GroupButton\"");
    let union = at("<Bounds top=\"290\" left=\"467\" bottom=\"340\" right=\"737\">");
    let a = at("<Bounds top=\"0\" left=\"0\" bottom=\"50\" right=\"100\">");
    let b = at("<Bounds top=\"0\" left=\"170\" bottom=\"50\" right=\"270\">");
    assert!(g < union && union < a && a < b, "{xml}");
}

/// A text object `Bonjour`, 200 pt wide, selected.
fn with_text(app: &mut App) -> u64 {
    let ds = app.designer.as_mut().unwrap();
    let id = ds.add(LayoutObject {
        kind: kind::TEXT,
        bounds: Bounds {
            top: 100.0,
            left: 500.0,
            bottom: 123.0,
            right: 700.0,
        },
        style_raw: new_style(70),
        text: Some("Bonjour".into()),
        text_flags: Some(0),
        ..Default::default()
    });
    ds.select([id]);
    id
}

/// APP-11 v1.1 §2.6: with a text object selected in Layout mode, Format ›
/// Font, Size, Style and Text Color are enabled (the current font
/// checked); Bold sets the object's bold face (256 in FileMaker's XML)
/// and the object shrinks to fit its text; the first swatch is black.
#[test]
fn format_menu_on_a_text_object() {
    let mut app = layout_app();
    let any_on = |app: &mut App, m: &str| {
        let (_, _, items) = menu_node(app, &["Format", m]);
        items.iter().filter(|i| i.1).count()
    };
    for m in ["Font", "Size", "Style", "Text Color", "Alignment"] {
        assert_eq!(any_on(&mut app, m), 0, "{m} with nothing selected");
    }
    let id = with_text(&mut app);
    for m in ["Font", "Size", "Style", "Text Color"] {
        assert!(any_on(&mut app, m) > 0, "{m}");
    }
    let (_, _, fonts) = menu_node(&mut app, &["Format", "Font"]);
    assert!(fonts.first().is_some_and(|f| f.2), "current font checked");
    let (_, _, style) = menu_node(&mut app, &["Format", "Style"]);
    let bold = style.iter().find(|s| s.0 == "Bold").unwrap();
    assert!(bold.1 && !bold.2);
    let (_, _, aligns) = menu_node(&mut app, &["Format", "Alignment"]);
    let on: Vec<bool> = aligns.iter().map(|a| a.1).collect();
    assert_eq!(on, [true; 7], "alignment");
    let (_, _, colors) = menu_node(&mut app, &["Format", "Text Color"]);
    let swatches = colors.iter().filter(|c| c.0.is_empty()).count();
    assert_eq!(swatches, 168);
    assert_eq!(crate::textstyle::swatch_colors(true)[0], [0, 0, 0]);
    let mut doc = app.doc.take().unwrap();
    let ds = app.designer.as_mut().unwrap();
    assert!(ds.format_texts(
        &mut doc,
        &crate::textstyle::Fmt::Face(fmstore::styled::attr::BOLD)
    ));
    let o = ds.object(id).unwrap();
    let theme = doc.db.themes.iter().find(|t| t.number == ds.layout.theme);
    let props = theme
        .unwrap()
        .resolve(&ObjectStyle::parse(&o.style_raw), SELF, NORMAL);
    assert_eq!(props.enum_value(prop::FONT_WEIGHT), Some(2));
    assert_eq!(fmp12::layouts::face::BOLD, 256);
    let w = o.bounds.right - o.bounds.left;
    assert!(w < 200.0 && w > 40.0, "fits its text: {w}");
    assert_eq!(o.bounds.left, 500.0);
    // The first swatch: black.
    let black = crate::textstyle::Fmt::Color([0, 0, 0]);
    assert!(ds.format_texts(&mut doc, &black));
    assert!(ds.text_style(&doc).unwrap().0.rgb == [0, 0, 0]);
    app.doc = Some(doc);
    let (_, _, style) = menu_node(&mut app, &["Format", "Style"]);
    assert!(
        style.iter().find(|s| s.0 == "Bold").unwrap().2,
        "Bold checked"
    );
}

/// APP-15 v1.1 §2.7.1: 120 swatches in Browse mode, 168 in Layout mode.
#[test]
fn swatch_counts() {
    assert_eq!(crate::textstyle::swatch_colors(false).len(), 120);
    assert_eq!(crate::textstyle::swatch_colors(true).len(), 168);
    let mut app = crate::ui_tests::shop_app();
    assert_eq!(app.mode(), Mode::Browse);
    let (_, _, colors) = menu_node(&mut app, &["Format", "Text Color"]);
    assert_eq!(colors.iter().filter(|c| c.0.is_empty()).count(), 120);
}

/// APP-15 v1.1 §2.7.1: Orientation is greyed before any use with nothing
/// selected, enabled with a text object selected (Horizontal checked);
/// once used it stays enabled with nothing selected, showing the last
/// choice.
#[test]
fn orientation_keeps_its_state() {
    let mut app = layout_app();
    let path = ["Format", "Orientation"];
    let (_, _, items) = menu_node(&mut app, &path);
    assert_eq!(
        items.iter().map(|i| (i.1, i.2)).collect::<Vec<_>>(),
        [(false, false), (false, false)]
    );
    with_text(&mut app);
    let (_, _, items) = menu_node(&mut app, &path);
    assert_eq!(
        items.iter().map(|i| (i.1, i.2)).collect::<Vec<_>>(),
        [(true, true), (true, false)]
    );
    // What Act::Orientation(true) does.
    app.app15.orientation = Some(true);
    app.designer.as_mut().unwrap().select([]);
    let (_, _, items) = menu_node(&mut app, &path);
    assert_eq!(
        items.iter().map(|i| (i.1, i.2)).collect::<Vec<_>>(),
        [(true, false), (true, true)]
    );
}

/// LAY-09 v1.12 §2.1.5: « Calcul »'s result types (no Container), and
/// its context the layout's table.
#[test]
fn layout_calculation_result_types() {
    let names: Vec<&str> = controls_ui::RESULT_TYPES.iter().map(|t| t.0).collect();
    assert_eq!(names, ["Texte", "Nombre", "Date", "Heure", "Horodatage"]);
    let d = doc();
    let mut ds = Designer::new(&d, 0);
    ds.open_layout_calc();
    let to = (ds.layout.table_occurrence & 0xFFF) as u32;
    assert_eq!(ds.extra.layout_calc.as_ref().unwrap().1, to);
}

/// APP-13 v1.2 §2.5: New Window from Layout mode opens maximised.
#[test]
fn new_window_from_layout_mode_maximised() {
    let mut app = layout_app();
    app.new_window();
    assert_eq!(app.mode(), Mode::Layout);
    assert!(matches!(
        &app.wins.adjust,
        Some((id, script::Adjust::Maximize)) if *id == app.win.id
    ));
}

/// The layout saved, the file reopened: its designer in the new app.
pub(super) fn reopened(app: &mut App) -> App {
    let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_mut().unwrap());
    let index = ds.index;
    ds.apply(d);
    let bytes = crate::saved_bytes(app.doc.as_ref().unwrap(), None).unwrap();
    let mut back = App::default();
    back.open("Shop".into(), bytes);
    back.layout = index;
    back.enter_layout();
    back
}

/// docs/SLIDING.md: the part that holds an object with “Also resize
/// enclosing part” says so in the file, and no longer once it holds none.
#[test]
fn part_says_that_an_object_resizes_it() {
    use fmp12::layouts::{RESIZE_PART, SLIDE_UP, part};
    let marked = |app: &App| -> Vec<u64> {
        let parts = &app.designer.as_ref().unwrap().layout.parts;
        let marked = |p: &&Part| p.options & fmstore::layouts::PART_RESIZED != 0;
        parts.iter().filter(marked).map(|p| p.kind).collect()
    };
    let mut app = layout_app();
    let l = &app.designer.as_ref().unwrap().layout;
    let body = l.parts.iter().find(|p| p.kind == part::BODY).unwrap();
    let inside = |o: &&LayoutObject| o.bounds.top >= body.top && o.parent.is_none();
    let id = l.objects.iter().find(inside).unwrap().id;
    for (options, parts) in [
        (0, vec![]),
        (RESIZE_PART, vec![]),
        (SLIDE_UP | RESIZE_PART, vec![part::BODY]),
        (SLIDE_UP, vec![]),
    ] {
        let o = app.designer.as_mut().unwrap().object_mut(id).unwrap();
        o.options = o.options & !(SLIDE_UP | RESIZE_PART) | options;
        app = reopened(&mut app);
        assert_eq!(marked(&app), parts, "{options:#x}");
    }
}

pub(super) fn look_of(app: &App, id: u64) -> look::Look {
    let ds = app.designer.as_ref().unwrap();
    let themes = &app.doc.as_ref().unwrap().db.themes;
    let theme = themes.iter().find(|t| t.number == ds.layout.theme);
    let o = ds.object(id).unwrap();
    look::resolve(theme, &ObjectStyle::parse(&o.style_raw))
}

/// Format on a field and a button selected together: each command is one
/// undo step on both, checked afterwards, and is there when the file is
/// opened again.
#[test]
fn format_menu_on_layout_objects() {
    use fmp12::layouts::face;
    crate::i18n::set_french(Some(false));
    let ctx = egui::Context::default();
    let mut app = layout_app();
    let button = app.designer.as_mut().unwrap().add(LayoutObject {
        kind: kind::BUTTON,
        bounds: Bounds {
            top: 300.0,
            left: 20.0,
            bottom: 330.0,
            right: 120.0,
        },
        style_raw: new_style(70),
        text: Some("Go".into()),
        ..Default::default()
    });
    app.designer.as_mut().unwrap().select([100, button]);
    let raws = |app: &App| {
        let ds = app.designer.as_ref().unwrap();
        [100, button].map(|id| ds.object(id).unwrap().style_raw.clone())
    };
    for path in [
        ["Format", "Style", "Small Caps"],
        ["Format", "Style", "UPPERCASE"],
        ["Format", "Style", "Condense"],
        ["Format", "Style", "Extend"],
        ["Format", "Style", "lowercase"],
        ["Format", "Style", "Title Case"],
        ["Format", "Style", "Highlight"],
        ["Format", "Style", "Superscript"],
        ["Format", "Style", "Subscript"],
        ["Format", "Style", "Double Underline"],
        ["Format", "Style", "Word Underline"],
        ["Format", "Style", "Plain Text"],
        ["Format", "Style", "Underline"],
        ["Format", "Style", "Strikethrough"],
        ["Format", "Style", "Bold"],
        ["Format", "Style", "Italic"],
        ["Format", "Size", "24"],
        ["Format", "Alignment", "Align Right"],
        ["Format", "Alignment", "Bottom"],
        ["Format", "Line Spacing", "Double"],
    ] {
        let before = raws(&app);
        app.run_item(&ctx, &path);
        let after = raws(&app);
        assert!(after[0] != before[0] && after[1] != before[1], "{path:?}");
        let ds = app.designer.as_mut().unwrap();
        ds.undo();
        assert_eq!(raws(&app), before, "{path:?}: one undo step");
        app.designer.as_mut().unwrap().redo();
        assert_eq!(raws(&app), after, "{path:?}: redone");
        let (_, _, items) = menu_node(&mut app, &path[..2]);
        let i = items.iter().find(|i| i.0 == path[2]).unwrap();
        assert!(i.2, "{path:?} checked");
    }
    app.format_any(&ctx, &crate::textstyle::Fmt::Color([1, 2, 3]));
    let back = reopened(&mut app);
    for id in [100, button] {
        let lk = look_of(&back, id);
        assert_eq!(lk.font_size, 24.0);
        assert_eq!((lk.align, lk.valign, lk.spacing), (2, 2, 2.0));
        assert!(lk.bold && lk.italic);
        assert_eq!(lk.faces, face::UNDERLINE | face::STRIKETHROUGH);
        assert_eq!(lk.color, Color32::from_rgb(1, 2, 3));
    }
    crate::i18n::set_french(None);
}

/// Characters selected inside a text object (after a merge field, whose
/// name is longer than its stored form): size and colour on them only,
/// the alignment on their paragraph; kept when the file is opened again;
/// Plain Text removes them. Line spacing is greyed there.
#[test]
fn format_menu_on_part_of_a_text() {
    crate::i18n::set_french(Some(false));
    let ctx = egui::Context::default();
    let mut app = layout_app();
    let id = with_text(&mut app);
    let to = (app.designer.as_ref().unwrap().layout.table_occurrence & 0xFFF) as u32;
    let db = &app.doc.as_ref().unwrap().db;
    let size = db.table_of(to).unwrap().field_by_name("Size").unwrap().id;
    let merge = format!("<<{}>>", fmp12::layouts::merge_ref_text(to, size, false));
    let stored = format!("{merge} abcd\rxy");
    let shown = app.doc.as_ref().unwrap().db.merge_names(&stored, to);
    assert_ne!(shown.chars().count(), stored.chars().count());
    let ds = app.designer.as_mut().unwrap();
    ds.object_mut(id).unwrap().text = Some(stored.clone());
    // `bc` selected.
    let at = shown[..shown.find("bc").unwrap()].chars().count();
    ds.caret = Some((id, at, 2));
    let from = stored[..stored.find("bc").unwrap()].chars().count();
    app.run_item(&ctx, &["Format", "Size", "24"]);
    app.run_item(&ctx, &["Format", "Alignment", "Align Right"]);
    app.format_any(&ctx, &crate::textstyle::Fmt::Color([1, 2, 3]));
    assert!(menu_node(&mut app, &["Format", "Size", "24"]).1);
    assert!(!menu_node(&mut app, &["Format", "Line Spacing", "Double"]).0);
    assert_eq!(look_of(&app, id).font_size, 12.0, "the object's own size");
    let mut back = reopened(&mut app);
    let ds = back.designer.as_mut().unwrap();
    let o = ds.object(id).unwrap().clone();
    let runs = o.char_runs();
    let set: Vec<_> = runs.iter().map(|(p, c)| (*p, c.size, c.color)).collect();
    let styled = (from, Some(24), Some([1, 2, 3, 255]));
    assert_eq!(set, [(0, None, None), styled, (from + 2, None, None)]);
    assert_eq!(o.paragraph_aligns(), [3, 0]);
    ds.select([id]);
    ds.caret = Some((id, at, 2));
    back.run_item(&ctx, &["Format", "Style", "Plain Text"]);
    let o = back.designer.as_ref().unwrap().object(id).unwrap();
    assert!(o.char_runs().is_empty());
    crate::i18n::set_french(None);
}

/// Layout mode through the window: View › Formatting Bar's **B** makes the
/// text selected bold; Format › Size › Other… sets the size typed; Ctrl +
/// Shift + I makes it italic.
#[test]
fn formatting_bar_and_other_size_in_layout_mode() {
    use egui_kittest::kittest::Queryable;
    crate::i18n::set_french(Some(false));
    let mut app = layout_app();
    let id = with_text(&mut app);
    let mut h = crate::ui_tests::harness_for(app);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    h.state_mut().run_item(&ctx, &["View", "Formatting Bar"]);
    h.run_steps(3);
    let bar = h
        .get_all_by_label("B")
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .unwrap();
    bar.click();
    h.run_steps(3);
    assert!(look_of(h.state(), id).bold, "B on the bar");
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::I,
    );
    h.run_steps(3);
    assert!(look_of(h.state(), id).italic, "Ctrl+Shift+I");
    let item = ["Format", "Size", "Other…"];
    h.state_mut().run_item(&ctx, &item);
    h.run_steps(3);
    h.event(egui::Event::Text("33".into()));
    h.run_steps(2);
    assert_eq!(h.state().app15.number.as_ref().unwrap().text, "33");
    h.get_by_label("OK").click();
    h.run_steps(3);
    assert!(h.state().app15.number.is_none());
    assert_eq!(look_of(h.state(), id).font_size, 33.0);
    crate::i18n::set_french(None);
}
