//! LAY-02 v1.4 §2.9 storage vectors on the §2.8 layout (rectangle 1, tab
//! control 2 with panels 3, 4, slide control 5 with panels 6–8, popover 9
//! and its button 10, button bar 11 with segments 12–14, web viewer 15),
//! then a field 16 placed on the tab « Un » (3), the objects named and the
//! default tab set. `lay02v14_summary` prints them (`--nocapture`).
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, DISPLAY_EDIT, LayoutObjects, NewKind, OBJ_FLAGS, OBJ_RECTANGLE, Place,
    SELECTED_AT_SAVE, add_button_bar, add_object, add_popover, add_slide_control, add_tab_control,
    add_web_viewer, create_layout, field_record, read_objects, set_default_tab, set_object_name,
    shape_record, text_calc,
};
use fmstore::scripts::{FieldRef, GoTo, go_to_record};
use fmstore::stream::FullKey;
use fmstore::tables::Author;
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

type R = Result<(), String>;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const D1: u32 = 1_065_089;

fn e<T, E: std::fmt::Debug>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{e:?}"))
}

fn hex(s: &str) -> Vec<u8> {
    let h: String = s.split_whitespace().collect();
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

fn value(f: &[u8], path: &str) -> Result<Option<Vec<u8>>, String> {
    let key: FullKey = path.split('/').map(hex).collect();
    Ok(e(scan_items(f))?
        .into_iter()
        .collect::<BTreeMap<_, _>>()
        .get(&ItemKey::value(key))
        .cloned())
}

fn check(ok: bool, what: impl FnOnce() -> String) -> R {
    if ok { Ok(()) } else { Err(what()) }
}

fn b(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

/// The §2.8 layout, with the tab control at 190, 291 (the §2.9 sample's
/// panel) and nothing named. Returns (file, layout).
fn built() -> Result<(Vec<u8>, u32), String> {
    let l = Layout::default();
    let mut f = e(build_items(Header::new(0x1000), &[], l))?;
    let id = e(create_layout(
        &mut f,
        "P",
        D1,
        NewKind::Form,
        true,
        None,
        WHO,
        l,
    ))?;
    let at = Place::Auto;
    let r = shape_record(b(20.0, 10.0, 40.0, 60.0), OBJ_RECTANGLE);
    e(add_object(&mut f, id, r, at, WHO, l))?;
    let tabs = [("Un", 54), ("Deux", 71)];
    let tb = b(190.0, 291.0, 360.0, 581.0);
    e(add_tab_control(&mut f, id, tb, &tabs, at, WHO, l))?;
    let sb = b(400.0, 20.0, 570.0, 310.0);
    e(add_slide_control(&mut f, id, sb, 3, at, WHO, l))?;
    let pb = (b(600.0, 20.0, 620.0, 120.0), b(630.0, 20.0, 730.0, 220.0));
    e(add_popover(&mut f, id, pb, None, at, WHO, l))?;
    let step = go_to_record(GoTo::First);
    let bb = b(750.0, 20.0, 772.0, 320.0);
    let steps = [step.clone(), step.clone(), step];
    e(add_button_bar(&mut f, id, bb, &steps, at, WHO, l))?;
    let addr = e(text_calc("data:text/html,hi"))?;
    let wb = b(100.0, 700.0, 400.0, 1000.0);
    e(add_web_viewer(&mut f, id, wb, addr, at, WHO, l))?;
    Ok((f, id))
}

/// [`built`], then the field `t` (`ft`, 16) on « Un » at 89, 4.5 in the
/// panel, the objects named in the inspector (`sc` typed on the slide
/// control) and « Deux » the default front tab.
fn named() -> Result<(Vec<u8>, u32, LayoutObjects), String> {
    let l = Layout::default();
    let (mut f, id) = built()?;
    let t = FieldRef {
        occurrence: D1,
        field: 6,
    };
    let fr = field_record(b(89.0, 4.5, 111.0, 204.5), t, DISPLAY_EDIT, None);
    let ft = e(add_object(&mut f, id, fr, Place::Container(3), WHO, l))?;
    check(ft == 16, || format!("field id {ft}"))?;
    let names = [
        (3, "n0"),
        (4, "n1"),
        (5, "sc"),
        (7, "n3"),
        (8, "n4"),
        (10, "n5"),
        (9, "n6"),
        (11, "n7"),
        (12, "n8"),
        (13, "n9"),
        (14, "n10"),
        (15, "n11"),
        (16, "ft"),
    ];
    for (o, n) in names {
        e(set_object_name(&mut f, id, o, Some(n), WHO, l))?;
    }
    e(set_default_tab(&mut f, id, 2, 4, WHO, l))?;
    let o = e(read_objects(&f, id))?;
    Ok((f, id, o))
}

fn node(id: u32, o: u32, k: &str) -> String {
    format!("04/05/{id:02X}/05/{o:02X}/{k}")
}

/// Key `10` in XOR-5A: `346A` = `n0`, `2939` = `sc`, `3C2E` = `ft`.
fn name_key() -> R {
    let (f, id, o) = named()?;
    for (obj, want) in [(3, "346A"), (6, "2939"), (16, "3C2E")] {
        let got = value(&f, &node(id, obj, "10"))?.map(|v| x(&v));
        check(got.as_deref() == Some(want), || {
            format!("{obj}/10: {got:?}, want {want}")
        })?;
    }
    let n = |i: u32| o.get(i).and_then(|o| o.name.clone());
    check(
        n(3).as_deref() == Some("n0") && n(16).as_deref() == Some("ft"),
        || format!("read {:?} {:?}", n(3), n(16)),
    )
}

/// `sc` typed on the slide control names its first panel; the controls
/// have no name key.
fn controls_unnamed() -> R {
    let (f, id, o) = named()?;
    for c in [2, 5] {
        let v = value(&f, &node(id, c, "10"))?;
        check(v.is_none(), || format!("{c} has a name {v:?}"))?;
    }
    let n = o.get(6).and_then(|o| o.name.clone());
    check(n.as_deref() == Some("sc"), || format!("panel 6: {n:?}"))?;
    // Renaming the tab control renames its front panel (« Deux », 4).
    let (mut f, id, _) = named()?;
    let got = e(set_object_name(
        &mut f,
        id,
        2,
        Some("tc"),
        WHO,
        Layout::default(),
    ))?;
    let o = e(read_objects(&f, id))?;
    let n4 = o.get(4).and_then(|o| o.name.clone());
    check(got == 4 && n4.as_deref() == Some("tc"), || {
        format!("{got} {n4:?}")
    })?;
    // Removing a name removes key 10.
    e(set_object_name(&mut f, id, 4, None, WHO, Layout::default()))?;
    let v = value(&f, &node(id, 4, "10"))?;
    check(v.is_none(), || format!("removed: {v:?}"))
}

/// The field on « Un » is in the panel's field 6, bounds relative to it:
/// 89, 4.5 in the panel at 190, 291 is 279, 295.5.
fn field_on_tab() -> R {
    let (_, _, o) = named()?;
    let kids = o.get(3).map(|p| p.children.clone()).unwrap_or_default();
    check(kids == [16], || format!("panel 3 field 6: {kids:?}"))?;
    check(o.parent(16) == Some(3), || "parent".into())?;
    let rel = o.get(16).and_then(|f| f.bounds);
    check(rel.map(|r| (r.top, r.left)) == Some((89.0, 4.5)), || {
        format!("relative {rel:?}")
    })?;
    let pb = o.absolute_bounds(3).map(|p| (p.top, p.left));
    check(pb == Some((190.0, 291.0)), || format!("panel {pb:?}"))?;
    let ab = o.absolute_bounds(16).map(|a| (a.top, a.left));
    check(ab == Some((279.0, 295.5)), || format!("absolute {ab:?}"))
}

/// 17.3 of the button = the popover's id; the popover (9) comes before
/// its button (10).
fn popover_link() -> R {
    let (_, _, o) = named()?;
    let f17 = o.get(10).and_then(|p| p.record.bytes(17)).map(x);
    let want = x(&hex("08 00 10 02 18 09 28 10 30 00"));
    check(f17.as_deref() == Some(&*want), || format!("17: {f17:?}"))?;
    let pos = |id| o.objects.iter().position(|x| x.id == id);
    check(pos(9) < pos(10), || "order".into())?;
    check(
        o.popover_of(10) == Some(9) && o.button_of(9) == Some(10) && o.popover_of(9).is_none(),
        || "link".into(),
    )
}

/// 13.5 = the default front tab: 3 for « Un », 4 for « Deux ».
fn default_tab() -> R {
    let (mut f, id) = built()?;
    let f13 = |f: &[u8]| -> Result<Option<String>, String> {
        let o = e(read_objects(f, id))?;
        Ok(o.get(2).and_then(|t| t.record.bytes(13)).map(x))
    };
    let un = f13(&f)?;
    let want = x(&hex("08 88 02 10 00 18 2E 28 03"));
    check(un.as_deref() == Some(&*want), || format!("Un: {un:?}"))?;
    e(set_default_tab(&mut f, id, 2, 4, WHO, Layout::default()))?;
    let deux = f13(&f)?;
    let want = x(&hex("08 88 02 10 00 18 2E 28 04"));
    check(deux.as_deref() == Some(&*want), || {
        format!("Deux: {deux:?}")
    })?;
    let o = e(read_objects(&f, id))?;
    check(o.front_panel(2) == Some(4), || "front".into())?;
    // Not a panel of this control.
    let bad = set_default_tab(&mut f, id, 2, 6, WHO, Layout::default());
    check(bad.is_err(), || "panel 6 accepted".into())
}

/// The front panel: the default tab, the first slide panel.
fn front() -> R {
    let (_, _, o) = named()?;
    let got: Vec<bool> = [3, 4, 6, 7, 8, 16].iter().map(|&i| o.is_front(i)).collect();
    check(got == [false, true, true, false, false, false], || {
        format!("{got:?}")
    })
}

/// Bit 00400000 on the tab control and on the panel holding the field:
/// LAY-02 v1.8, the objects selected when the layout was saved. New
/// objects carry it ([`OBJ_FLAGS`], left selected) and adding an object
/// into a container leaves its flags as they were.
fn holds_bit() -> R {
    let (_, _, o) = named()?;
    check(OBJ_FLAGS & SELECTED_AT_SAVE == SELECTED_AT_SAVE, || {
        "flags".into()
    })?;
    for id in [2, 3] {
        let fl = o.get(id).map_or(0, |x| x.flags);
        check(fl == OBJ_FLAGS, || format!("{id}: {fl:#X}"))?;
    }
    Ok(())
}

type Vector = (&'static str, fn() -> R);

const LAY02V14: &[Vector] = &[
    ("name key 10 (346A n0, 2939 sc, 3C2E ft)", name_key),
    (
        "controls have no name: the front panel is named",
        controls_unnamed,
    ),
    ("field on a tab: panel field 6, 279 / 295.5", field_on_tab),
    ("popover link 17.3 = 9, popover before button", popover_link),
    ("default tab 13.5 = 3, then 4", default_tab),
    ("front panel: default tab, first slide panel", front),
    ("bit 00400000 (selected at saving) kept", holds_bit),
];

#[test]
fn lay02v14_summary() {
    let mut t = common::Tally::default();
    for (id, f) in LAY02V14 {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("objectType of the tab / slide control: 🔸 unobservable");
    t.report("LAY-02 v1.4 §2.9 storage");
}
