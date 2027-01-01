//! LAY-14 vectors on the Shop file of `ui_tests`: graphic objects (G01–
//! G06), groups (G07–G09), style copying (G10–G11), guides (G12) and
//! page breaks (G13), the layout saved and read back from the bytes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmstore::layouts::{Block, Value};

use super::*;

fn doc() -> Doc {
    let mut app = crate::ui_tests::shop_app();
    app.doc.take().unwrap()
}

fn designer(d: &Doc) -> Designer {
    Designer::new(d, 0)
}

/// Saves the designer's layout into `d` and returns a designer on the
/// layout as read back.
fn save(d: &mut Doc, ds: &mut Designer) -> Designer {
    ds.apply(d);
    write_layouts(d).unwrap();
    d.db = engine::Database::load(&d.file).unwrap();
    reload_layouts(d);
    Designer::new(d, ds.index)
}

fn stored(d: &Doc, ds: &Designer) -> fmstore::layouts::LayoutObjects {
    fmstore::layouts::read_objects(d.file.bytes(), ds.layout.id).unwrap()
}

fn record(objs: &fmstore::layouts::LayoutObjects, id: u64) -> Block {
    objs.get(id as u32).unwrap().record.clone()
}

fn ints(b: &Block, n: u8) -> Vec<u64> {
    b.all(n)
        .filter_map(|v| match v {
            Value::Int(i) => Some(*i),
            _ => None,
        })
        .collect()
}

fn bounds(b: &Block) -> [f64; 4] {
    let f = b.block(4).unwrap();
    [1, 2, 3, 4].map(|n| f.float(n).unwrap_or(0.0))
}

/// The local properties of rule (1, 1), in stored order.
fn local_props(style_raw: &[u8]) -> Vec<u64> {
    let m = fmp12::pb::Msg::parse(style_raw).unwrap();
    let rules = fmp12::pb::Msg::parse(m.bytes(1).unwrap()).unwrap();
    let rule = rules
        .msgs(1)
        .find(|r| (r.uint(1), r.uint(2)) == (Some(1), Some(1)))
        .unwrap();
    rule.msg(3)
        .unwrap()
        .msgs(1)
        .filter_map(|p| p.uint(1))
        .collect()
}

/// G01–G03: Insert › Graphic Object makes the shape at once, 100 × 50
/// centred on the last click; kind, field 9, style number; only 613.
#[test]
fn g01_g03_insert_graphic_objects() {
    let mut d = doc();
    let mut ds = designer(&d);
    let mut ids = Vec::new();
    for (k, x) in [(6, 517.0), (5, 687.0), (7, 857.0)] {
        ds.place = Some(egui::pos2(x, 185.0));
        ds.insert_shape(k);
        assert_eq!(ds.tool, Tool::Select);
        let id = *ds.sel.first().unwrap();
        ids.push((k, id));
    }
    let ds = save(&mut d, &mut ds);
    let objs = stored(&d, &ds);
    for ((k, _), (left, ty)) in ids.iter().zip([(467.0, 52), (637.0, 51), (807.0, 53)]) {
        let o = ds.layout.objects.iter().find(|o| o.kind == *k).unwrap();
        let r = record(&objs, o.id);
        assert_eq!(bounds(&r), [160.0, left, 210.0, left + 100.0], "kind {k}");
        let nine = r.block(9).unwrap();
        assert_eq!((nine.int(1), nine.int(2)), (Some(*k), Some(0)), "kind {k}");
        let style = ObjectStyle::parse(&o.style_raw);
        assert_eq!(style.object_type, ty, "kind {k}");
        assert_eq!(local_props(&o.style_raw), [613], "kind {k}");
        // `0x30400000` for the one still selected at saving (§2.1).
        let flags = if *k == 7 { 0x3040_0000 } else { 0x3000_0000 };
        assert_eq!(r.int(3), Some(flags), "kind {k}");
        // Listed at the top level.
        assert!(objs.stacking.contains(&(o.id as u32)));
    }
}

/// G04: radius 12 → properties 32–35, each `{1: n, 13: {1: {1: 12.0,
/// 2: 6, 3: 0}, 2: …}}`, before 613; G05: the top-left corner off is
/// property 35 = 0 alone, drawn square; G06: Revert Style Changes.
#[test]
fn g04_g06_corner_radius() {
    use fmp12::pb::{Field, MsgBuf};
    let d = doc();
    let mut ds = designer(&d);
    ds.insert_shape(6);
    let id = *ds.sel.first().unwrap();
    assert!(!ds.can_revert_style());
    ds.set_radius(&[id], 15, 12.0);
    let raw = ds.object(id).unwrap().style_raw.clone();
    assert_eq!(local_props(&raw), [32, 33, 34, 35, 613]);
    let len = MsgBuf(vec![
        (1, Field::F64(12.0)),
        (2, Field::Varint(6)),
        (3, Field::Varint(0)),
    ]);
    let mut pair = MsgBuf::default();
    pair.set_msg(1, &len);
    pair.set_msg(2, &len);
    let m = fmp12::pb::Msg::parse(&raw).unwrap();
    let rule = fmp12::pb::Msg::parse(m.bytes(1).unwrap()).unwrap();
    let props: Vec<Vec<u8>> = rule
        .msgs(1)
        .next()
        .unwrap()
        .msg(3)
        .unwrap()
        .0
        .iter()
        .filter_map(|(_, v)| match v {
            fmp12::pb::Value::Bytes(b) => Some(b.to_vec()),
            _ => None,
        })
        .collect();
    for (n, p) in (32..=35).zip(&props) {
        let mut want = MsgBuf(vec![(1, Field::Varint(n))]);
        want.set_msg(13, &pair);
        assert_eq!(*p, want.encode(), "property {n}");
    }
    assert!(ds.can_revert_style());
    // G06.
    ds.revert_style();
    assert_eq!(local_props(&ds.object(id).unwrap().style_raw), [613]);
    assert!(!ds.can_revert_style());
    // G05: only property 35 at 0.0; that corner square, the others the
    // style's.
    ds.set_radius(&[id], 8, 0.0);
    let raw = ds.object(id).unwrap().style_raw.clone();
    assert_eq!(local_props(&raw), [35, 613]);
    let mut style = ObjectStyle::parse(&raw);
    let five = theme::Value::Pair(
        Length {
            value: 5.0,
            unit: Unit::Pt,
        },
        Length {
            value: 5.0,
            unit: Unit::Pt,
        },
    );
    // The theme style's 5 on the first corner stands for the others.
    let mut th = theme::Theme::default();
    let mut rules = theme::Rules::new();
    rules
        .entry((SELF, NORMAL))
        .or_default()
        .insert(prop::BORDER_RADIUS, five);
    th.styles.insert((52, String::new()), rules);
    style.object_type = 52;
    let lk = crate::look::resolve(Some(&th), &style);
    assert_eq!(lk.radii, [5.0, 5.0, 5.0, 0.0]);
    assert_eq!(lk.radius, 5.0);
}

/// LAY-06 v1.11 §2.6 (A23): a group has its members' anchors, each keeps
/// its own; one set on the group in the Inspector is set on them.
#[test]
fn a_group_has_its_members_anchors() {
    use fmp12::layouts::anchor::{ALL, BOTTOM, LEFT, RIGHT, TOP};
    let d = doc();
    let mut ds = designer(&d);
    let mut ids = vec![];
    for x in [517.0, 687.0, 857.0] {
        ds.place = Some(egui::pos2(x, 315.0));
        ds.insert_shape(5);
        ids.push(*ds.sel.first().unwrap());
    }
    let [a, b, c] = ids[..] else { panic!() };
    ds.object_mut(a).unwrap().options |= RIGHT;
    ds.object_mut(c).unwrap().options |= BOTTOM;
    let anchors = |ds: &Designer, id| ds.object(id).unwrap().options & ALL;
    ds.sel = BTreeSet::from([a, b]);
    ds.group();
    let g = *ds.sel.first().unwrap();
    assert_eq!(anchors(&ds, g), LEFT | TOP | RIGHT);
    assert_eq!(anchors(&ds, a), LEFT | TOP | RIGHT);
    assert_eq!(anchors(&ds, b), LEFT | TOP);
    ds.sel.insert(c);
    ds.add_to_group();
    assert_eq!(anchors(&ds, g), ALL);
    ds.set_anchor(&[g], RIGHT, false);
    assert_eq!([g, a, b].map(|i| anchors(&ds, i) & RIGHT), [0; 3]);
    ds.set_anchor(&[g], RIGHT, true);
    assert_eq!([g, a, b].map(|i| anchors(&ds, i) & RIGHT), [RIGHT; 3]);
}

/// G07–G09: Group (kind 8, style 87, field 6 = members, bounds relative,
/// only the group in the stacking order), Add to Group, a second click
/// on a member, Remove from Group (back before the group, absolute).
#[test]
fn g07_g09_groups() {
    let mut d = doc();
    let mut ds = designer(&d);
    for x in [517.0, 687.0, 857.0] {
        ds.place = Some(egui::pos2(x, 315.0));
        ds.insert_shape(5);
    }
    let mut ds = save(&mut d, &mut ds);
    let rects: Vec<u64> = {
        let mut v: Vec<&LayoutObject> = ds.layout.objects.iter().filter(|o| o.kind == 5).collect();
        v.sort_by(|a, b| a.bounds.left.total_cmp(&b.bounds.left));
        v.iter().map(|o| o.id).collect()
    };
    let [a, b, c] = rects[..] else { panic!() };
    // Greyed with one plain object.
    ds.sel = BTreeSet::from([a]);
    assert!(!ds.can_add_to_group() && !ds.can_remove_from_group());
    // G07.
    ds.sel = BTreeSet::from([a, b]);
    ds.group();
    let g = *ds.sel.first().unwrap();
    let mut ds = save(&mut d, &mut ds);
    let objs = stored(&d, &ds);
    let gr = record(&objs, g);
    assert_eq!(gr.int(1), Some(8));
    assert_eq!(ObjectStyle::parse(gr.bytes(5).unwrap()).object_type, 87);
    let mut kids = ints(&gr, 6);
    kids.sort_unstable();
    assert_eq!(kids, [a, b]);
    assert_eq!(bounds(&gr), [290.0, 467.0, 340.0, 737.0]);
    assert_eq!(bounds(&record(&objs, a)), [0.0, 0.0, 50.0, 100.0]);
    assert_eq!(bounds(&record(&objs, b)), [0.0, 170.0, 50.0, 270.0]);
    for (id, listed) in [(g, true), (a, false), (b, false), (c, true)] {
        assert_eq!(objs.stacking.contains(&(id as u32)), listed, "{id}");
    }
    // G08: the group and C.
    ds.sel = BTreeSet::from([g, c]);
    assert!(ds.can_add_to_group());
    ds.add_to_group();
    assert_eq!(ds.sel, BTreeSet::from([g]));
    let mut ds = save(&mut d, &mut ds);
    let objs = stored(&d, &ds);
    let gr = record(&objs, g);
    let mut kids = ints(&gr, 6);
    kids.sort_unstable();
    assert_eq!(kids, [a, b, c]);
    assert_eq!(bounds(&gr), [290.0, 467.0, 340.0, 907.0]);
    assert_eq!(bounds(&record(&objs, c)), [0.0, 340.0, 50.0, 440.0]);
    assert!(!objs.stacking.contains(&(c as u32)));
    // G09: B clicked twice is selected alone.
    let p = egui::pos2(687.0, 315.0);
    ds.sel.clear();
    ds.press(p, false, false, false, None);
    ds.release();
    assert_eq!(ds.sel, BTreeSet::from([g]));
    assert!(!ds.can_remove_from_group());
    ds.press(p, false, false, false, None);
    ds.release();
    assert_eq!(ds.sel, BTreeSet::from([b]));
    assert!(ds.can_remove_from_group() && !ds.group_selected() && ds.can_copy_style());
    ds.remove_from_group();
    let ds = save(&mut d, &mut ds);
    let objs = stored(&d, &ds);
    let gr = record(&objs, g);
    let mut kids = ints(&gr, 6);
    kids.sort_unstable();
    assert_eq!(kids, [a, c]);
    assert_eq!(bounds(&record(&objs, b)), [290.0, 637.0, 340.0, 737.0]);
    let at = |id: u64| objs.stacking.iter().position(|x| *x == id as u32);
    assert_eq!(at(b).map(|i| i + 1), at(g));
    assert_eq!(bounds(&gr), [290.0, 467.0, 340.0, 907.0]);
}

/// LAY-14 §2.3: a member moved, resized or deleted fits its group again,
/// and the group around it, in the same undo step; a group the edit does
/// not touch keeps its bounds, one left empty goes.
#[test]
fn a_group_follows_its_members() {
    let mut d = doc();
    let o = |id, kind, parent, bounds| LayoutObject {
        id,
        kind,
        parent,
        bounds,
        ..Default::default()
    };
    d.layouts[0].objects = vec![
        o(3, 5, Some(2), at(0.0, 0.0, 50.0, 100.0)),
        o(4, 5, Some(2), at(0.0, 170.0, 50.0, 270.0)),
        o(2, kind::GROUP, Some(1), at(10.0, 10.0, 60.0, 280.0)),
        o(5, 5, Some(1), at(0.0, 0.0, 20.0, 20.0)),
        o(1, kind::GROUP, None, at(100.0, 100.0, 160.0, 380.0)),
        // Its bounds are not its member's: left so.
        o(7, 5, Some(6), at(0.0, 0.0, 10.0, 10.0)),
        o(6, kind::GROUP, None, at(300.0, 0.0, 390.0, 90.0)),
    ];
    let mut ds = designer(&d);
    let all = |ds: &Designer| ds.layout.objects.clone();
    let abs = |ds: &Designer, id: u64| {
        let b = ds.layout.absolute(ds.object(id).unwrap());
        [b.top, b.left, b.bottom, b.right]
    };
    let start = all(&ds);
    ds.select([4]);
    ds.nudge(200.0, 0.0);
    assert_eq!(ds.undo_steps().0, Some(Action::Move));
    assert_eq!(abs(&ds, 4), [110.0, 480.0, 160.0, 580.0]);
    assert_eq!(abs(&ds, 2), [110.0, 110.0, 160.0, 580.0]);
    assert_eq!(abs(&ds, 1), [100.0, 100.0, 160.0, 580.0]);
    assert_eq!(abs(&ds, 6), [300.0, 0.0, 390.0, 90.0]);
    ds.undo();
    assert_eq!(all(&ds), start, "one step");
    // The Inspector's numbers and the delete key.
    ds.touch("bounds");
    ds.object_mut(3).unwrap().bounds.left = -30.0;
    let ds2 = save(&mut d, &mut ds);
    assert_eq!(abs(&ds2, 3), [110.0, 80.0, 160.0, 210.0]);
    assert_eq!(abs(&ds2, 1), [100.0, 80.0, 160.0, 380.0], "saved fitted");
    ds.undo();
    assert_eq!(all(&ds), start);
    ds.select([4]);
    ds.delete_selection();
    assert_eq!(ds.undo_steps().0, Some(Action::Delete));
    assert_eq!(abs(&ds, 1), [100.0, 100.0, 160.0, 210.0]);
    ds.select([3]);
    ds.delete_selection();
    ds.settle();
    assert!(ds.object(2).is_none() && ds.object(1).is_some());
    assert_eq!(abs(&ds, 1), [100.0, 100.0, 120.0, 120.0]);
    ds.undo();
    ds.undo();
    assert_eq!(all(&ds), start);
}

/// G10–G11: Copy / Paste Object Style and the Format Painter copy the
/// local overrides only; the painter applies once.
#[test]
fn g10_g11_style_copying() {
    let d = doc();
    let mut ds = designer(&d);
    ds.place = Some(egui::pos2(517.0, 185.0));
    ds.insert_shape(6);
    let r1 = *ds.sel.first().unwrap();
    ds.set_radius(&[r1], 15, 12.0);
    ds.place = Some(egui::pos2(857.0, 185.0));
    ds.insert_shape(7);
    let e3 = *ds.sel.first().unwrap();
    ds.place = Some(egui::pos2(687.0, 315.0));
    ds.insert_shape(5);
    let r7 = *ds.sel.first().unwrap();
    // Nothing copied yet.
    ds.sel = BTreeSet::from([r1]);
    assert!(ds.can_copy_style() && !ds.can_paste_style());
    ds.sel = BTreeSet::from([r1, e3]);
    assert!(!ds.can_copy_style());
    // G10.
    ds.sel = BTreeSet::from([r1]);
    ds.copy_style();
    ds.sel.clear();
    assert!(ds.can_paste_style());
    ds.sel = BTreeSet::from([e3]);
    let before = ds.object(e3).unwrap().clone();
    ds.paste_style();
    let e = ds.object(e3).unwrap();
    assert_eq!(local_props(&e.style_raw), [32, 33, 34, 35, 613]);
    assert_eq!((e.kind, &e.bounds), (7, &before.bounds));
    assert_eq!(ObjectStyle::parse(&e.style_raw).object_type, 53);
    // G11.
    ds.sel = BTreeSet::from([r1]);
    ds.toggle_painter();
    assert!(ds.painter_armed() && !ds.can_revert_style());
    ds.press(egui::pos2(687.0, 315.0), false, false, false, None);
    ds.release();
    assert!(!ds.painter_armed());
    let r = ds.object(r7).unwrap();
    assert_eq!(local_props(&r.style_raw), [32, 33, 34, 35, 613]);
    assert_eq!(ObjectStyle::parse(&r.style_raw).object_type, 51);
}

/// G12: guides from the rulers, one moved; key `16` of the entry, not on
/// another layout; a layout without guides keeps its bytes.
#[test]
fn g12_guides_stored_per_layout() {
    let mut d = doc();
    let mut ds = designer(&d);
    assert!(ds.layout.guides.is_empty());
    ds.show_rulers = true;
    ds.press(egui::pos2(300.0, 480.0), false, false, false, Some(false));
    ds.drag_to(egui::pos2(300.0, 480.0));
    ds.release();
    assert!(ds.changed());
    ds.press(egui::pos2(300.0, 480.0), false, false, false, None);
    ds.drag_to(egui::pos2(300.0, 543.0));
    ds.release();
    ds.press(egui::pos2(955.0, 100.0), false, false, false, Some(true));
    ds.release();
    let other = d.layouts.iter().position(|l| l.id != ds.layout.id);
    let ds = save(&mut d, &mut ds);
    let want = [
        "0002",
        "01",
        "00000000",
        "4080F80000000000",
        "02",
        "00000000",
        "408DD80000000000",
    ]
    .concat();
    let mut key16 = None;
    d.file
        .walk(|p, c| {
            if let (Some(p), fmp12::Chunk::Kv { key: 0x16, data }) = (fmp12::int_path(p), c)
                && p == [4, 5, ds.layout.id]
            {
                key16 = Some(data.iter().map(|b| format!("{b:02X}")).collect::<String>());
            }
        })
        .unwrap();
    assert_eq!(key16.as_deref(), Some(want.as_str()));
    assert_eq!(
        ds.layout.guides,
        [
            Guide {
                vertical: false,
                at: 543.0
            },
            Guide {
                vertical: true,
                at: 955.0
            },
        ]
    );
    if let Some(i) = other {
        assert!(d.layouts[i].guides.is_empty());
    }
}

/// G13: View › Page Breaks and Show Guides are checked toggles; Page
/// Margins stays greyed.
#[test]
fn g13_view_toggles() {
    let d = doc();
    let ds = designer(&d);
    assert!(ds.show_guides && !ds.show_page_breaks);
    // A4 portrait less Preview's 12 + 11 pt bands: ≈ 571 pt (spec).
    let paper = crate::preview::paper(d.page_setup, &ds.layout);
    assert_eq!(paper.width - paper.margins[1] - paper.margins[3], 572.0);
}

/// PRN-01 v1.11 PR34: horizontal page breaks, the navigation part not counted.
#[test]
fn pr34_horizontal_page_breaks() {
    use fmp12::layouts::part;
    let d = doc();
    let mut l = designer(&d).layout.clone();
    let body = l
        .parts
        .iter()
        .find(|p| p.kind == part::BODY)
        .unwrap()
        .clone();
    let mut nav = body.clone();
    (nav.kind, nav.top, nav.height) = (part::TOP_NAVIGATION, 0.0, 110.0);
    let mut body = body;
    (body.top, body.height) = (110.0, 2500.0);
    l.parts = vec![nav, body];
    let at = page_breaks(&l, d.page_setup);
    let near = |a: f64, b: f64| (a - b).abs() < 1.0;
    assert!(
        at.len() == 3 && near(at[0], 928.0) && near(at[1], 1746.0),
        "{at:?}"
    );
    // LAY-14 G27: the navigation part 80 pt taller.
    (l.parts[0].height, l.parts[1].top) = (190.0, 190.0);
    let at = page_breaks(&l, d.page_setup);
    assert!(near(at[0], 1008.0) && near(at[1], 1826.0), "{at:?}");
    l.parts[1].height = 500.0;
    assert!(page_breaks(&l, d.page_setup).is_empty());
}

/// A box from its top, left, bottom, right.
fn at(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

const NEAR: [f64; 2] = [dynamic::REACH; 2];

fn line(vertical: bool, at: f64, from: f64, to: f64) -> dynamic::Mark {
    dynamic::Mark {
        vertical,
        at,
        from,
        to,
        feet: None,
    }
}

/// G18–G20: the 6 pt reach, the line through both centres, the tooltip.
#[test]
fn g18_g20_dynamic_guides_snap() {
    let a = [at(365.0, 537.0, 405.0, 637.0)];
    let b = at(368.0, 837.0, 408.0, 937.0);
    let (dx, dy, marks) = dynamic::dynamic_guides(&b, &a, dynamic::WHOLE, NEAR);
    assert_eq!((dx, dy), (0.0, -3.0));
    assert_eq!(marks, [line(false, 385.0, 528.0, 947.0)]);
    let there = at(365.0, 837.0, 405.0, 937.0);
    crate::i18n::set_french(Some(true));
    assert_eq!(dynamic::tip(&there, false), "x : 837 pt\ny : 365 pt");
    assert_eq!(
        dynamic::tip(&at(365.0, 837.0, 420.0, 937.0), true),
        "l : 100 pt\nh : 55 pt"
    );
    assert!(dynamic::tip(&at(357.5, 214.5, 1.0, 1.0), false) == "x : 215 pt\ny : 357 pt");
    crate::i18n::set_french(Some(false));
    for (d, left) in [3.0, 4.0, 5.0, 6.0, -3.0, -5.0, -6.0]
        .map(|d| (d, 537.0))
        .into_iter()
        .chain([(7.0, 544.0), (8.0, 545.0), (10.0, 547.0), (-8.0, 529.0)])
    {
        let b = at(600.0, 537.0 + d, 640.0, 637.0 + d);
        let (dx, ..) = dynamic::dynamic_guides(&b, &a, dynamic::WHOLE, NEAR);
        assert_eq!(b.left + dx, left, "d = {d}");
    }
    // The nearest of two alignments (3 pt and 5 pt away).
    let two = [at(0.0, 100.0, 10.0, 130.0), at(20.0, 108.0, 30.0, 190.0)];
    let b = at(600.0, 103.0, 640.0, 303.0);
    assert_eq!(
        dynamic::dynamic_guides(&b, &two, dynamic::WHOLE, NEAR).0,
        -3.0
    );
    // Centres: 55 pt high, 2.5 pt off a 40 pt high one.
    let b = at(360.0, 837.0, 415.0, 937.0);
    assert_eq!(
        dynamic::dynamic_guides(&b, &a, dynamic::WHOLE, NEAR).1,
        -2.5
    );
}

/// G22, G23, G25: which line is drawn, and how far it runs.
#[test]
fn g22_g25_dynamic_guides_lines() {
    let field = [at(527.0, 138.0, 549.0, 391.0)];
    let b = at(509.0, 600.0, 549.0, 700.0);
    let (.., marks) = dynamic::dynamic_guides(&b, &field, dynamic::WHOLE, NEAR);
    assert_eq!(marks, [line(false, 549.0, 129.0, 710.0)]);
    let fields = [0.0, 30.0, 60.0].map(|y| at(100.0 + y, 138.0, 122.0 + y, 391.0));
    for (left, x) in [(291.0, 391.0), (214.5, 264.5)] {
        let b = at(300.0, left, 340.0, left + 100.0);
        let (dx, _, marks) = dynamic::dynamic_guides(&b, &fields, dynamic::WHOLE, NEAR);
        assert_eq!((dx, marks), (0.0, vec![line(true, x, 91.0, 350.0)]));
    }
    // The bottom handle, 10 then 20 px down, near a bottom at 420.
    let other = [at(380.0, 537.0, 420.0, 637.0)];
    let moved = dynamic::handle_moves(5);
    for d in [10.0, 20.0] {
        let b = at(365.0, 837.0, 405.0 + d, 937.0);
        let (dx, dy, marks) = dynamic::dynamic_guides(&b, &other, moved, NEAR);
        assert_eq!((dx, b.bottom + dy), (0.0, 420.0));
        assert_eq!(marks, [line(false, 420.0, 528.0, 947.0)]);
    }
}

/// G24: a gap made equal to the one above it, two arrows.
#[test]
fn g24_equal_gaps() {
    let above = [at(0.0, 0.0, 40.0, 100.0), at(190.0, 0.0, 230.0, 100.0)];
    let b = at(379.0, 20.0, 400.0, 160.0);
    let (dx, dy, marks) = dynamic::dynamic_guides(&b, &above, dynamic::WHOLE, NEAR);
    assert_eq!((dx, dy), (0.0, 1.0));
    let arrow = |from, to, at, feet| dynamic::Mark {
        feet: Some(feet),
        ..line(true, at, from, to)
    };
    assert_eq!(
        marks,
        [
            arrow(40.0, 190.0, 110.0, [100.0, 100.0]),
            arrow(230.0, 380.0, 170.0, [100.0, 160.0]),
        ]
    );
    // Out of range: nothing.
    let b = at(387.0, 20.0, 408.0, 160.0);
    let none = dynamic::dynamic_guides(&b, &above, dynamic::WHOLE, NEAR);
    assert_eq!(none, (0.0, 0.0, vec![]));
}

/// Each step of a drag of 1,000 objects in a tab panel stays quick: what
/// they hold is looked up once for all of them.
#[test]
fn a_drag_of_many_objects_in_a_panel_stays_quick() {
    let mut d = doc();
    let o = |id: u64, kind, parent, bounds| LayoutObject {
        id,
        kind,
        parent,
        bounds,
        ..Default::default()
    };
    let mut objects: Vec<_> = (0..1000u64)
        .map(|i| {
            let (y, x) = ((i / 40) as f64 * 32.0, (i % 40) as f64 * 32.0);
            o(i + 10, 5, Some(2), at(y, x, y + 30.0, x + 30.0))
        })
        .collect();
    objects.push(o(2, kind::TAB_PANEL, Some(1), at(20.0, 0.0, 900.0, 1300.0)));
    objects.push(o(1, kind::TAB_CONTROL, None, at(0.0, 0.0, 920.0, 1300.0)));
    d.layouts[0].objects = objects;
    let mut ds = designer(&d);
    ds.select(10..1010);
    let start = std::time::Instant::now();
    ds.press(egui::pos2(15.0, 35.0), false, false, false, None);
    ds.drag_to(egui::pos2(65.0, 75.0));
    let took = start.elapsed();
    ds.release();
    assert_eq!(ds.object(10).unwrap().bounds.left, 50.0);
    assert!(took.as_secs() < 3, "{took:?}");
}

/// A group dragged and let go where it was stays selected: only a click
/// picks its member.
#[test]
fn a_group_dragged_back_stays_selected() {
    let mut d = doc();
    let o = |id, kind, parent, bounds| LayoutObject {
        id,
        kind,
        parent,
        bounds,
        ..Default::default()
    };
    d.layouts[0].objects = vec![
        o(2, 5, Some(1), at(0.0, 0.0, 40.0, 100.0)),
        o(3, 5, Some(1), at(0.0, 200.0, 40.0, 300.0)),
        o(1, kind::GROUP, None, at(100.0, 100.0, 140.0, 400.0)),
        // Its left edge brings the group back.
        o(4, 5, None, at(300.0, 100.0, 340.0, 190.0)),
    ];
    let mut ds = designer(&d);
    ds.select([1]);
    let p = egui::pos2(150.0, 120.0);
    ds.press(p, false, false, false, None);
    ds.drag_to(egui::pos2(180.0, 120.0));
    ds.drag_to(egui::pos2(154.0, 120.0));
    ds.release();
    assert_eq!(ds.object(1).unwrap().bounds.left, 100.0);
    assert_eq!(ds.selection(), [1]);
    ds.press(p, false, false, false, None);
    ds.release();
    assert_eq!(ds.selection(), [2]);
}
