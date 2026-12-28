//! LAY-04 v1.7 §2.12 (T43–T46): Format › Style, Size › Other… and Line
//! Spacing › Other… on a text object and on part of its text: what is
//! stored, copied, pasted, read back and drawn.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::sweep_tests::{layout_app, look_of, menu_node, reopened};
use super::*;
use crate::App;
use egui_kittest::kittest::{NodeT, Queryable};
use fmstore::styled::{attr, face, mask};

/// `Alpha Beta Gamma`, 200 pt wide, in Arial, selected.
fn text(app: &mut App) -> u64 {
    let (ds, doc) = (app.designer.as_mut().unwrap(), app.doc.as_mut().unwrap());
    let font = ds.ensure_font(doc, "Arial", None).unwrap();
    let font = theme::Value::Enum(i64::from(font));
    let style = new_style(70);
    let id = ds.add(LayoutObject {
        kind: kind::TEXT,
        bounds: Bounds {
            top: 100.0,
            left: 200.0,
            bottom: 123.0,
            right: 400.0,
        },
        style_raw: theme::with_local_prop(&style, SELF, NORMAL, prop::FONT_FAMILY, Some(&font)),
        text: Some("Alpha Beta Gamma".into()),
        text_flags: Some(0),
        ..Default::default()
    });
    ds.select([id]);
    id
}

/// FileMaker's default theme in what matters here (PRN-02 §2.1a: Arial
/// 16 pt, insets 9 / 7 / 9 / 6), silent on the vertical alignment.
fn big_theme(app: &mut App) {
    let n = app.designer.as_ref().unwrap().layout.theme;
    let d = app.doc.as_mut().unwrap();
    let th = d.db.themes.iter_mut().find(|t| t.number == n).unwrap();
    let rules = th.styles.get_mut(&(61, String::new())).unwrap();
    let pt = |value| {
        theme::Value::Length(Length {
            value,
            unit: Unit::Pt,
        })
    };
    let own = rules.entry((SELF, NORMAL)).or_default();
    own.insert(prop::FONT_SIZE, pt(16.0));
    own.remove(&prop::VERTICAL_ALIGN);
    let inner = rules.entry((theme::INNER_BORDER, NORMAL)).or_default();
    for (i, v) in [6.0, 8.0, 5.0, 8.0].into_iter().enumerate() {
        inner.insert(prop::PADDING + i as u32, pt(v));
    }
}

/// Fields dropped from the Fields tab are tall enough for one line of the
/// theme's text (LAY-13 §2.1: 32 points in FileMaker's default theme), at
/// the top of a taller field (PRN-02 F31, F35) unless its style says so.
#[test]
fn new_fields_hold_a_line_at_the_top() {
    let mut app = layout_app();
    big_theme(&mut app);
    let (ds, doc) = (app.designer.as_mut().unwrap(), app.doc.as_mut().unwrap());
    let to = (ds.layout.table_occurrence & 0xFFF) as u32;
    let fields: Vec<u32> = doc.db.table_of(to).unwrap().fields[..2]
        .iter()
        .map(|f| f.id)
        .collect();
    ds.drop_fields(doc, Pos2::new(300.0, 200.0), &FieldDrag { to, fields });
    let mut made: Vec<LayoutObject> = (ds.sel.iter())
        .map(|i| ds.object(*i).unwrap().clone())
        .filter(|o| o.kind == kind::FIELD)
        .collect();
    made.sort_by(|a, b| a.bounds.top.total_cmp(&b.bounds.top));
    let h = |o: &LayoutObject| o.bounds.bottom - o.bounds.top;
    // Within a point: another font where Arial is missing.
    assert!((h(&made[0]) - 32.0).abs() <= 1.0, "{}", h(&made[0]));
    assert!(made[1].bounds.top >= made[0].bounds.bottom);

    let id = made[0].id;
    // The first line's middle, from the field's top, in a box `h` high.
    let line = |lk: &look::Look, h: f32| {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, h));
        crate::display::edit_rect(&made[0], lk, r, "PHX").center().y
    };
    let lk = look_of(&app, id);
    let one = line(&lk, 32.0);
    assert!((line(&lk, 60.0) - one).abs() <= 1.0, "at the top");
    let center = look::Look { valign: 1, ..lk };
    assert!((line(&center, 32.0) - one).abs() <= 1.0, "ordinary height");
    // A centre given by the style is kept (F33), a button's default too.
    let ds = app.designer.as_mut().unwrap();
    let style = &ds.object(id).unwrap().style_raw;
    let center = theme::Value::Enum(1);
    let own = theme::with_local_prop(style, SELF, NORMAL, prop::VERTICAL_ALIGN, Some(&center));
    ds.object_mut(id).unwrap().style_raw = own;
    assert_eq!(look_of(&app, id).valign, 1);
    assert_eq!(look::resolve(None, &ObjectStyle::default()).valign, 1);
}

fn object(app: &App, id: u64) -> &LayoutObject {
    app.designer.as_ref().unwrap().object(id).unwrap()
}

/// The clipboard XML of the selection.
fn copied(app: &App) -> String {
    let (ds, d) = (app.designer.as_ref().unwrap(), app.doc.as_ref().unwrap());
    crate::fmclip::copy_layout(ds, d, None);
    crate::fmclip::snippet(None).unwrap()
}

/// `(mask, Face)` of each `CharacterStyle` of `xml`, the object's first.
fn faces(xml: &str) -> Vec<(u16, u16)> {
    let cut = |s: &str, a: &str, b: &str| -> u16 {
        let s = &s[s.find(a).unwrap() + a.len()..];
        s[..s.find(b).unwrap()].parse().unwrap()
    };
    let styles = xml.split("<CharacterStyle ").skip(1);
    styles
        .map(|s| (cut(s, "mask=\"", "\""), cut(s, "<Face>", "<")))
        .collect()
}

/// The pieces of text object `o` as the canvas and Browse mode draw them:
/// text, size, raised, highlighted.
fn drawn(app: &App, id: u64) -> Vec<(String, f32, bool, bool)> {
    let (lk, o) = (look_of(app, id), object(app, id).clone());
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let r = Rect::from_min_size(Pos2::ZERO, egui::vec2(300.0, 40.0));
        lk.paint_styled(ui.painter(), r, &o, str::to_string);
    });
    out.textures_delta.clear();
    let mut texts = out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => Some(&t.galley.job),
        _ => None,
    });
    // The last one: the first is the synthesized bold's.
    let job = texts.next_back().unwrap();
    let piece = |s: &egui::text::LayoutSection| {
        (
            job.text[s.byte_range.start.0..s.byte_range.end.0].to_string(),
            s.format.font_id.size,
            s.format.valign == egui::Align::Min,
            s.format.background == Color32::YELLOW,
        )
    };
    job.sections.iter().map(piece).collect()
}

/// T43 and the table: each style on the whole object: `Face` and
/// `LocalCSS` of the copy, pasted back alike; the object fitted to its
/// text; read again from the file; drawn; then *Texte brut* leaves nothing.
#[test]
fn styles_on_a_whole_text_object() {
    let _one = crate::fmclip::tests::ONE.lock();
    crate::prefs::get();
    crate::i18n::set_french(Some(true));
    let ctx = egui::Context::default();
    let mut app = layout_app();
    let id = text(&mut app);
    let plain = object(&app, id).style_raw.clone();
    let cases = [
        ("Petites Majuscules", 2, "font-variant: small-caps;"),
        ("Exposant", 4, "-fm-glyph-variant: superscript;"),
        ("Indice", 8, "-fm-glyph-variant: subscript;"),
        ("MAJUSCULES", 16, "text-transform: uppercase;"),
        ("minuscules", 32, "text-transform: lowercase;"),
        ("Nom propre", 48, "text-transform: capitalize;"),
        ("Gras", 256, "font-weight: bold;"),
        (
            "Mettre en surbrillance",
            4096,
            "-fm-highlight-color: rgba(100%,100%,0%,1);",
        ),
    ];
    for (item, bits, css) in cases {
        app.run_item(&ctx, &["Format", "Style", item]);
        assert!(menu_node(&mut app, &["Format", "Style", item]).1, "{item}");
        let o = object(&app, id).clone();
        assert_eq!(o.bounds.left, 200.0, "{item}");
        let w = o.bounds.right - o.bounds.left;
        assert!(w > 50.0 && w < 150.0, "{item} fitted: {w}");
        let xml = copied(&app);
        let all = faces(&xml);
        assert!(all.iter().all(|f| f.1 == bits), "{item}: {all:?}");
        assert_eq!(all.len(), 2, "{item}: one run");
        let rule = "self:normal .self\n{\n";
        assert_eq!(xml.matches(rule).count(), 1, "{item}: {xml}");
        assert!(xml.contains(css), "{item}: {xml}");
        // The font and the style.
        assert_eq!(xml.matches(": ").count(), 2, "{item}: {xml}");
        if bits == 256 && installed("Arial").is_some() {
            let font = "font-family: -fm-font-family(Arial,Arial-BoldMT);";
            assert!(xml.contains(font), "{xml}");
        }
        // Pasted: the same style, or the same runs.
        let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
        let had: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
        assert_eq!(crate::fmclip::paste_layout(ds, d, &xml), 1);
        let new = ds.layout.objects.iter().find(|o| !had.contains(&o.id));
        let new = new.unwrap().clone();
        let (a, b) = (look_of(&app, id), look_of(&app, new.id));
        assert_eq!(own_faces(&a), own_faces(&b), "{item} pasted");
        let f = |o: &LayoutObject| -> Vec<u16> {
            let r = o.char_runs();
            r.iter().map(|r| r.1.faces(0)).collect()
        };
        assert_eq!(f(&o), f(&new), "{item} pasted");
        app.designer.as_mut().unwrap().undo();
        // From the file.
        let back = reopened(&mut app);
        let r = object(&back, id);
        assert_eq!((&r.style_raw, f(r)), (&o.style_raw, f(&o)), "{item}");
        let own = own_faces(&look_of(&back, id));
        let shown = r.char_runs().first().map_or(own, |r| r.1.faces(own));
        assert_eq!(shown, bits, "{item} read back");
        let [(t, size, up, yellow)] = &drawn(&back, id)[..] else {
            panic!("{item}: one piece");
        };
        let want = match bits {
            2 | 16 => "ALPHA BETA GAMMA",
            32 => "alpha beta gamma",
            _ => "Alpha Beta Gamma",
        };
        assert_eq!(t, want, "{item}");
        assert_eq!(*size < 12.0, bits & 12 != 0, "{item}: {size}");
        assert_eq!((*up, *yellow), (bits == 4, bits == 4096), "{item}");
        app.designer.as_mut().unwrap().select([id]);
        app.run_item(&ctx, &["Format", "Style", "Texte brut"]);
        let o = object(&app, id);
        assert!(o.text_runs.is_empty(), "{item}");
        let local = |raw: &[u8]| ObjectStyle::parse(raw).local;
        assert_eq!(
            local(&o.style_raw).get(&(SELF, NORMAL)).map(|p| p.len()),
            local(&plain).get(&(SELF, NORMAL)).map(|p| p.len()),
            "{item}: nothing left"
        );
        let xml = copied(&app);
        assert!(faces(&xml).iter().all(|f| *f == (0, 0)), "{item}: {xml}");
        assert_eq!(xml.matches(": ").count(), 1, "{item}: {xml}");
    }
    // A member of a group takes the place of another, stored one way or
    // the other.
    for (item, bits) in [("MAJUSCULES", 16), ("minuscules", 32), ("MAJUSCULES", 16)] {
        app.run_item(&ctx, &["Format", "Style", item]);
        assert!(faces(&copied(&app)).iter().all(|f| f.1 == bits), "{item}");
    }
    app.run_item(&ctx, &["Format", "Style", "MAJUSCULES"]);
    assert_eq!(faces(&copied(&app)), [(0, 0); 2]);
    crate::i18n::set_french(None);
}

/// T44: the first word *Gras*, the second *Exposant*: three runs, the
/// object's own style untouched; copied, pasted and read back.
#[test]
fn styles_on_part_of_a_text() {
    let _one = crate::fmclip::tests::ONE.lock();
    crate::prefs::get();
    crate::i18n::set_french(Some(true));
    let ctx = egui::Context::default();
    let mut app = layout_app();
    let id = text(&mut app);
    let style = object(&app, id).style_raw.clone();
    for (sel, item) in [((0, 5), "Gras"), ((5, 5), "Exposant")] {
        app.designer.as_mut().unwrap().caret = Some((id, sel.0, sel.1));
        app.run_item(&ctx, &["Format", "Style", item]);
        assert!(menu_node(&mut app, &["Format", "Style", item]).1, "{item}");
    }
    let o = object(&app, id).clone();
    assert_eq!(o.style_raw, style);
    assert!(o.bounds.right < 400.0, "fitted");
    let runs = |o: &LayoutObject| -> Vec<(u32, u16, u16)> {
        let st = styled_text(o).unwrap().chars;
        st.iter().map(|(p, c)| (*p, c.mask(), c.face())).collect()
    };
    // The bold face of the font, where it is installed.
    let font = installed("Arial").is_some();
    let bold = mask::BOLD | if font { mask::FONT } else { 0 };
    let want = [(0, bold, face::BOLD), (5, 8192, face::SUPER), (10, 0, 0)];
    assert_eq!(runs(&o), want);
    let xml = copied(&app);
    assert_eq!(faces(&xml), [(0, 0), (bold, 256), (8192, 4), (0, 0)]);
    assert_eq!(xml.matches(": ").count(), 1, "the font only: {xml}");
    for t in ["Alpha", " Beta", " Gamma"] {
        assert!(
            xml.contains(&format!("<Data><![CDATA[{t}]]></Data>")),
            "{t}"
        );
    }
    let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
    let had: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
    // As FileMaker's own copy may have it: the text in its runs only.
    let a = xml.find("<Text>").unwrap();
    let b = xml.find("</Text>").unwrap() + "</Text>".len();
    let xml = format!("{}{}", &xml[..a], &xml[b..]);
    assert_eq!(crate::fmclip::paste_layout(ds, d, &xml), 1);
    let new = ds.layout.objects.iter().find(|o| !had.contains(&o.id));
    let new = new.unwrap();
    assert_eq!(new.text, o.text);
    assert_eq!(runs(new), want, "pasted");
    ds.undo();
    let back = reopened(&mut app);
    assert_eq!(object(&back, id).text_runs, o.text_runs);
    let d = drawn(&back, id);
    let pieces: Vec<_> = d.iter().map(|p| (p.0.as_str(), p.2)).collect();
    assert_eq!(
        pieces,
        [("Alpha", false), (" Beta", true), (" Gamma", false)]
    );
    // The same command again on the word: off, and the run goes.
    app.designer.as_mut().unwrap().select([id]);
    app.designer.as_mut().unwrap().caret = Some((id, 0, 5));
    app.run_item(&ctx, &["Format", "Style", "Gras"]);
    assert_eq!(
        runs(object(&app, id)),
        [(0, 0, 0), (5, 8192, face::SUPER), (10, 0, 0)]
    );
    // A bold object: its word made plain, the others bold.
    app.designer.as_mut().unwrap().select([id]);
    app.designer.as_mut().unwrap().caret = None;
    app.run_item(&ctx, &["Format", "Style", "Gras"]);
    app.designer.as_mut().unwrap().caret = Some((id, 0, 5));
    app.run_item(&ctx, &["Format", "Style", "Gras"]);
    let own = own_faces(&look_of(&app, id));
    assert_eq!(own, face::BOLD);
    let shown: Vec<u16> = (object(&app, id).char_runs().iter())
        .map(|r| r.1.faces(own))
        .collect();
    assert_eq!(shown, [0, face::BOLD | face::SUPER, face::BOLD]);
    app.designer.as_mut().unwrap().caret = Some((id, 5, 5));
    app.run_item(&ctx, &["Format", "Style", "Texte brut"]);
    let shown: Vec<(usize, u16)> = (object(&app, id).char_runs().iter())
        .map(|r| (r.0, r.1.faces(own)))
        .collect();
    // One run now: Alpha and Beta are alike.
    let want = [(0, 0), (10, face::BOLD)];
    assert_eq!(shown, want, "plain over the bold object");
    crate::i18n::set_french(None);
}

fn type_over(h: &mut egui_kittest::Harness<'_, App>, s: &str) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text(s.into()));
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(3);
}

/// T45: *Taille › Autre…*: 0 and 600 are told, the dialog stays; 17,5,
/// 17.5 and abc do nothing; 20 is set.
#[test]
fn other_size_dialog() {
    let _one = crate::fmclip::tests::ONE.lock();
    crate::prefs::get();
    crate::i18n::set_french(Some(true));
    let mut app = layout_app();
    let id = text(&mut app);
    let size = look_of(&app, id).font_size;
    let mut h = crate::ui_tests::harness_for(app);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_item(&ctx, &["Format", "Taille", "Autre…"]);
    h.run_steps(3);
    h.get_by_label("Autre");
    h.get_by_label("pt");
    let shown = |h: &egui_kittest::Harness<'_, App>| {
        h.state().app15.number.as_ref().map(|n| n.text.clone())
    };
    assert_eq!(shown(&h), Some(size.to_string()));
    let msg = "La valeur doit être comprise entre 1 et 500 inclus.";
    for bad in ["0", "600", "-3"] {
        type_over(&mut h, bad);
        assert!(h.state().app15.number.as_ref().unwrap().alert, "{bad}");
        h.get_by_label(msg);
        let ok = h.get_all_by_label("OK").last().unwrap();
        ok.click();
        h.run_steps(4);
        assert!(h.query_by_label(msg).is_none(), "{bad}: closed");
        assert_eq!(shown(&h).as_deref(), Some(bad));
    }
    for bad in ["17,5", "17.5", "abc"] {
        type_over(&mut h, bad);
        assert!(!h.state().app15.number.as_ref().unwrap().alert, "{bad}");
        assert_eq!(shown(&h).as_deref(), Some(bad));
    }
    assert_eq!(look_of(h.state(), id).font_size, size);
    type_over(&mut h, "20");
    assert_eq!(shown(&h), None);
    let xml = copied(h.state());
    assert!(xml.contains("\tfont-size: 20pt;\n"), "{xml}");
    assert!(xml.contains("<Font-size>20</Font-size>"), "{xml}");
    let back = reopened(h.state_mut());
    assert_eq!(look_of(&back, id).font_size, 20.0);
    crate::i18n::set_french(None);
}

/// T46: *Interligne › Autre…*: 1,5 lines; in points 24,00 for a line of 16
/// although the text is at 20; 30 points; *Tester* keeps the dialog.
#[test]
fn paragraph_dialog() {
    let _one = crate::fmclip::tests::ONE.lock();
    crate::prefs::get();
    crate::i18n::set_french(Some(true));
    let mut app = layout_app();
    let id = text(&mut app);
    let line = look_of(&app, id).font_size;
    let ctx = egui::Context::default();
    app.format_any(&ctx, &crate::textstyle::Fmt::Size(20));
    let mut h = crate::ui_tests::harness_for(app);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    let open = ["Format", "Interligne", "Autre…"];
    h.state_mut().run_item(&ctx, &open);
    h.run_steps(3);
    h.get_by_label("Paragraphe");
    for l in ["Centré", "Justifié", "Retrait", "Tabulations…", "Tester"] {
        h.get_by_label(l);
    }
    let d = h.state().app15.paragraph.as_ref().unwrap();
    assert_eq!((d.height.as_str(), d.unit), ("1,00", 0));
    type_over(&mut h, "1,5");
    assert!(h.state().app15.paragraph.is_none());
    let xml = copied(h.state());
    assert!(xml.contains("\tline-height: 1.5line;\n"), "{xml}");
    assert!(!xml.contains("text-align"), "{xml}");
    assert_eq!(look_of(h.state(), id).spacing, 1.5);
    h.state_mut().run_item(&ctx, &open);
    h.run_steps(3);
    h.get_all_by_role(egui::accesskit::Role::ComboBox)
        .find(|n| n.accesskit_node().value().as_deref() == Some("lignes"))
        .unwrap()
        .click();
    h.run_steps(3);
    h.get_by_label("points").click();
    h.run_steps(3);
    let d = h.state().app15.paragraph.as_ref().unwrap();
    let want = format!("{:.2}", line * 1.5).replace('.', ",");
    assert_eq!((d.height.as_str(), d.unit), (want.as_str(), 1));
    h.state_mut().app15.paragraph.as_mut().unwrap().height = "30".into();
    h.get_by_label("Tester").click();
    h.run_steps(3);
    assert!(h.state().app15.paragraph.is_some(), "Tester");
    let xml = copied(h.state());
    assert!(xml.contains("\tline-height: 30pt;\n"), "{xml}");
    h.get_by_label("OK").click();
    h.run_steps(3);
    // Drawn 30 points apart, whatever the size; read back and pasted.
    let back = reopened(h.state_mut());
    assert!((look_of(&back, id).spacing * 20.0 * 1.2 - 30.0).abs() < 1e-3);
    let ds = h.state_mut().designer.as_mut().unwrap();
    ds.undo();
    assert_eq!(look_of(h.state(), id).spacing, 1.5, "one undo step");
    crate::i18n::set_french(None);
}

/// A field beside the text keeps its size when both are made bold (or
/// resized): only a text object is fitted.
#[test]
fn only_texts_are_fitted() {
    let ctx = egui::Context::default();
    let mut app = layout_app();
    let id = text(&mut app);
    let was = object(&app, 100).bounds.clone();
    for sel in [vec![100], vec![100, id]] {
        app.designer.as_mut().unwrap().select(sel);
        app.format_any(&ctx, &crate::textstyle::Fmt::Face(attr::BOLD));
        assert_eq!(object(&app, 100).bounds, was);
        app.format_any(&ctx, &crate::textstyle::Fmt::Size(20));
        assert_eq!(object(&app, 100).bounds, was);
    }
    assert_ne!(object(&app, id).bounds.right, 400.0);
}

/// A text in a group made bold: the group is refitted round its members.
#[test]
fn a_group_follows_a_text_fitted() {
    let ctx = egui::Context::default();
    let mut app = layout_app();
    let a = text(&mut app);
    let b = text(&mut app);
    let ds = app.designer.as_mut().unwrap();
    shift(&mut ds.object_mut(b).unwrap().bounds, 20.0, 40.0);
    ds.select([a, b]);
    ds.group();
    let g = *ds.sel.first().unwrap();
    ds.select([b]);
    app.format_any(&ctx, &crate::textstyle::Fmt::Size(40));
    ds_check(&app, g, &[a, b]);
    app.designer.as_mut().unwrap().select([a]);
    app.format_any(&ctx, &crate::textstyle::Fmt::Size(8));
    ds_check(&app, g, &[a, b]);
}

fn ds_check(app: &App, g: u64, members: &[u64]) {
    let l = &app.designer.as_ref().unwrap().layout;
    let at = |id: u64| l.absolute(l.objects.iter().find(|o| o.id == id).unwrap());
    assert_eq!(Some(at(g)), union(members.iter().map(|m| at(*m))));
}

/// The font set on all the characters of a text (its runs, not the
/// object's style) is in its copy, and comes back with it.
#[test]
fn the_font_of_one_run_is_copied() {
    let _one = crate::fmclip::tests::ONE.lock();
    let mut app = layout_app();
    let id = text(&mut app);
    let (ds, doc) = (app.designer.as_mut().unwrap(), app.doc.as_mut().unwrap());
    ds.ensure_font(doc, "Courier New", None).unwrap();
    ds.caret = Some((id, 0, 16));
    let ctx = egui::Context::default();
    app.format_any(&ctx, &crate::textstyle::Fmt::Font("Courier New".into()));
    let want = run_fonts(object(&app, id));
    assert_eq!(want.len(), 1);
    let xml = copied(&app);
    let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
    let had: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
    assert_eq!(crate::fmclip::paste_layout(ds, d, &xml), 1);
    let new = ds.layout.objects.iter().find(|o| !had.contains(&o.id));
    assert_eq!(run_fonts(new.unwrap()), want, "{xml}");
}

/// A snippet of FileMaker's naming a font this file has not: the font is
/// added to the file, under the number the pasted object has.
#[test]
fn a_font_pasted_is_added_to_the_file() {
    let _one = crate::fmclip::tests::ONE.lock();
    let mut app = layout_app();
    let id = text(&mut app);
    let xml = copied(&app).replace("(Arial)", "(Papyrus,Papyrus-Regular)");
    let xml = xml.replace(
        "<Style>",
        "<Style><CharacterStyle mask=\"1\"><font-family>Impact</font-family><Font-size>12</Font-size><Face>0</Face><Color>#000000</Color></CharacterStyle>",
    );
    app.designer.as_mut().unwrap().select([id]);
    let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_mut().unwrap());
    let mut error = None;
    let from = format!("{xml}\n");
    assert!(crate::fmclip::paste_foreign(ds, d, Some(&from), &mut error));
    let new = *ds.sel.first().unwrap();
    assert_ne!(new, id);
    let app = reopened(&mut app);
    let o = object(&app, new);
    let fonts = fmstore::themes::read_fonts(app.doc.as_ref().unwrap().file.bytes()).unwrap();
    let name = |id: u16| fonts.get(&id).map(|f| f.name.clone());
    let runs: Vec<_> = run_fonts(o).into_iter().map(name).collect();
    assert_eq!(runs, [Some("Impact".to_string())]);
    let style = ObjectStyle::parse(&o.style_raw).local;
    let Some(theme::Value::Enum(f)) = style[&(SELF, NORMAL)].get(&prop::FONT_FAMILY) else {
        panic!("no font");
    };
    assert_eq!(name(*f as u16).as_deref(), Some("Papyrus"));
}

/// A deleted text put back after a save is another object in the file
/// (its id is not given again): it is still copied, pasting adds what was
/// copied only, and undo and redo go on with it.
#[test]
fn undone_after_a_save() {
    let _one = crate::fmclip::tests::ONE.lock();
    let mut app = layout_app();
    let id = text(&mut app);
    let save = |app: &mut App| {
        let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_mut().unwrap());
        ds.apply(d);
        let b = crate::saved_bytes(d, None).unwrap();
        d.file = d.file.replaced(b).unwrap();
        d.db.layouts = fmp12::layouts::layouts(&d.file).unwrap();
        crate::design::reload_layouts(d);
        ds.note_file_ids(d);
        ds.reloaded(d);
    };
    save(&mut app);
    fn ds(app: &mut App) -> &mut Designer {
        app.designer.as_mut().unwrap()
    }
    let texts = |app: &mut App| -> Vec<(u64, f64)> {
        let all = ds(app).layout.objects.iter();
        all.filter(|o| o.text.as_deref() == Some("Alpha Beta Gamma"))
            .map(|o| (o.id, o.bounds.top))
            .collect()
    };
    ds(&mut app).select([id]);
    ds(&mut app).delete_selection();
    save(&mut app);
    ds(&mut app).undo();
    let back = texts(&mut app)[0].0;
    ds(&mut app).select([back]);
    let xml = copied(&app);
    assert!(xml.contains("Alpha Beta Gamma"), "{xml}");
    let (to, d) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
    assert_eq!(crate::fmclip::paste_layout(to, d, &xml), 1);
    ds(&mut app).undo();
    // Another text, then a save: undone, it goes, not the first.
    let other = text(&mut app);
    ds(&mut app).object_mut(other).unwrap().bounds.top = 300.0;
    save(&mut app);
    let ids: Vec<u64> = texts(&mut app).iter().map(|t| t.0).collect();
    assert_eq!(ids, [other, back], "the file keeps the ids");
    ds(&mut app).select([other]);
    ds(&mut app).delete_selection();
    assert_eq!(texts(&mut app), [(back, 100.0)]);
    save(&mut app);
    ds(&mut app).undo();
    assert_eq!(texts(&mut app).len(), 2);
    ds(&mut app).redo();
    assert_eq!(texts(&mut app), [(back, 100.0)], "deleted again");
}

/// An object's shadow, its styles, its title and its label's link, all at
/// once, come back from the clipboard XML.
#[test]
fn everything_at_once_is_copied() {
    let _one = crate::fmclip::tests::ONE.lock();
    let ctx = egui::Context::default();
    let mut app = layout_app();
    let label = text(&mut app);
    let id = text(&mut app);
    let pt = |v: f64| Length {
        value: v,
        unit: Unit::Pt,
    };
    let shadow = theme::Value::Shadow {
        inset: false,
        color: theme::Rgba {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 0.5,
        },
        x: pt(-3.0),
        y: pt(4.5),
        blur: pt(100.0),
        spread: pt(2.0),
    };
    let title = fmp12::calc::compile(
        "\"T\"",
        0,
        &fmp12::calc::FileNames::load(&app.doc.as_ref().unwrap().file).unwrap(),
    );
    let ds = app.designer.as_mut().unwrap();
    ds.select([id]);
    ds.set_prop(&[id], "shadow", prop::BOX_SHADOW, Some(shadow));
    let o = ds.object_mut(id).unwrap();
    o.acc_title = Some(title.unwrap().tokens);
    o.label_key = Some(label);
    for m in [attr::BOLD, attr::LOWER, attr::HIGHLIGHT, attr::SUPER] {
        app.format_any(&ctx, &crate::textstyle::Fmt::Face(m));
    }
    app.designer.as_mut().unwrap().caret = Some((id, 0, 5));
    app.format_any(&ctx, &crate::textstyle::Fmt::Color([255, 0, 0]));
    app.format_any(&ctx, &crate::textstyle::Fmt::Size(30));
    app.designer.as_mut().unwrap().caret = None;
    let o = object(&app, id).clone();
    app.designer.as_mut().unwrap().select([label, id]);
    let xml = copied(&app);
    let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
    let had: Vec<u64> = ds.layout.objects.iter().map(|o| o.id).collect();
    assert_eq!(crate::fmclip::paste_layout(ds, d, &xml), 2);
    let new: Vec<_> = (ds.layout.objects.iter())
        .filter(|o| !had.contains(&o.id))
        .collect();
    let n = new.iter().find(|o| o.acc_title.is_some()).unwrap();
    let l = new.iter().find(|o| o.acc_title.is_none()).unwrap();
    assert_eq!(n.label_key, Some(l.id));
    assert_eq!(n.acc_title, o.acc_title);
    let local = |o: &LayoutObject| ObjectStyle::parse(&o.style_raw).local;
    assert_eq!(local(n), local(&o), "{xml}");
    let runs = |o: &LayoutObject| styled_text(o).unwrap().chars;
    assert_eq!(runs(n), runs(&o), "{xml}");
}
