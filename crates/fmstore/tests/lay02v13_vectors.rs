//! LAY-02 v1.3 §2.8 vectors: a tab control (« Un », « Deux »), a slide
//! control (3 panels), a popover button and its popover, a button bar (3
//! segments) and a web viewer (`"data:text/html,hi"`), built through the
//! API on an empty layout after one rectangle, so the ids match the
//! sample (tab panels 3, 4; slide panels 6–8; popover 9 before its button
//! 10, v1.4 §2.9; segments 12–14). Every
//! §2.8 byte sample is matched, and the whole object block round-trips.
//! `lay02v13_summary` prints them (`--nocapture`).
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use fmstore::header::Header;
use fmstore::layouts::{
    Block, Bounds, IS_BUTTON, LayoutObjects, NewKind, OBJ_BUTTON_BAR, OBJ_FLAGS, OBJ_POPOVER,
    OBJ_POPOVER_BUTTON, OBJ_RECTANGLE, OBJ_SEGMENT, OBJ_SLIDE_CONTROL, OBJ_SLIDE_PANEL,
    OBJ_TAB_CONTROL, OBJ_TAB_PANEL, OBJ_WEB_VIEWER, Place, WEB_DEFAULT_OPTIONS, add_button_bar,
    add_object, add_popover, add_slide_control, add_tab_control, add_web_viewer, create_layout,
    read_objects, shape_record, text_calc,
};
use fmstore::scripts::{GoTo, go_to_record};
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

fn p(s: &str) -> FullKey {
    s.split('/').map(hex).collect()
}

fn is(f: &[u8], path: &str, want: &str) -> R {
    let got = e(scan_items(f))?
        .into_iter()
        .collect::<BTreeMap<_, _>>()
        .get(&ItemKey::value(p(path)))
        .cloned();
    match got == Some(hex(want)) {
        true => Ok(()),
        false => Err(format!("{path}: {:?}, want {want}", got.as_deref().map(x))),
    }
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

/// The test layout (id, file).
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
    e(add_tab_control(
        &mut f,
        id,
        b(100.0, 20.0, 270.0, 310.0),
        &tabs,
        at,
        WHO,
        l,
    ))?;
    e(add_slide_control(
        &mut f,
        id,
        b(300.0, 20.0, 470.0, 310.0),
        3,
        at,
        WHO,
        l,
    ))?;
    e(add_popover(
        &mut f,
        id,
        (b(500.0, 20.0, 520.0, 120.0), b(530.0, 20.0, 630.0, 220.0)),
        None,
        at,
        WHO,
        l,
    ))?;
    let step = go_to_record(GoTo::First);
    e(add_button_bar(
        &mut f,
        id,
        b(650.0, 20.0, 672.0, 320.0),
        &[step.clone(), step.clone(), step],
        at,
        WHO,
        l,
    ))?;
    let addr = e(text_calc("data:text/html,hi"))?;
    e(add_web_viewer(
        &mut f,
        id,
        b(100.0, 400.0, 400.0, 700.0),
        addr,
        at,
        WHO,
        l,
    ))?;
    Ok((f, id))
}

fn objs() -> Result<(Vec<u8>, u32, LayoutObjects), String> {
    let (f, id) = built()?;
    let o = e(read_objects(&f, id))?;
    Ok((f, id, o))
}

/// Field `n` of object `id`'s record, encoded, against the sample.
fn field(o: &LayoutObjects, id: u32, n: u8, want: &str) -> R {
    let r = &o.get(id).ok_or(format!("no object {id}"))?.record;
    let got = r.bytes(n).map(x);
    check(got.as_deref() == Some(&*x(&hex(want))), || {
        format!("{id}.{n}: {got:?}, want {want}")
    })
}

fn kinds() -> R {
    let (_, _, o) = objs()?;
    let got: Vec<(u32, u64)> = o.objects.iter().map(|o| (o.id, o.kind)).collect();
    let want = [
        (1, OBJ_RECTANGLE),
        (2, OBJ_TAB_CONTROL),
        (3, OBJ_TAB_PANEL),
        (4, OBJ_TAB_PANEL),
        (5, OBJ_SLIDE_CONTROL),
        (6, OBJ_SLIDE_PANEL),
        (7, OBJ_SLIDE_PANEL),
        (8, OBJ_SLIDE_PANEL),
        (9, OBJ_POPOVER),
        (10, OBJ_POPOVER_BUTTON),
        (11, OBJ_BUTTON_BAR),
        (12, OBJ_SEGMENT),
        (13, OBJ_SEGMENT),
        (14, OBJ_SEGMENT),
        (15, OBJ_WEB_VIEWER),
    ];
    check(got == want, || format!("{got:?}"))?;
    // LAY-01 v1.5 §2.3: panels and segments are not in the stacking order.
    check(o.stacking == [1, 2, 5, 9, 10, 11, 15], || {
        format!("stacking {:?}", o.stacking)
    })
}

fn kind_fields() -> R {
    let (_, _, o) = objs()?;
    field(&o, 2, 13, "08 88 02 10 00 18 2E 28 03")?;
    field(&o, 3, 14, "08 01 10 00 18 36 20 00")?;
    field(&o, 4, 14, "08 01 10 35 18 47 20 00")?;
    field(&o, 5, 19, "08 00")?;
    for id in 6..=8 {
        field(&o, id, 20, "08 00")?;
    }
    field(&o, 10, 17, "08 00 10 02 18 09 28 10 30 00")?;
    field(&o, 9, 18, "08 00 18 00 20 0A")?;
    field(&o, 11, 21, "08 00")?;
    field(&o, 15, 11, "08 D6 84 95 BA 05 10 00 18 8D 80 02")?;
    for id in 12..=14 {
        let s = o.get(id).and_then(|s| s.record.block(16)).ok_or("no 16")?;
        let got = (s.int(1), s.int(2), s.int(5), s.int(6), s.block(3).is_some());
        check(got == (Some(0), Some(2), Some(16), Some(0), true), || {
            format!("segment {id}: {got:?}")
        })?;
    }
    let tab = |id| o.get(id).and_then(|t| t.tab);
    check(tab(3) == Some((0, 54)) && tab(4) == Some((53, 71)), || {
        format!("tabs {:?} {:?}", tab(3), tab(4))
    })?;
    let w = o.get(15).and_then(|w| w.web_options);
    check(w == Some(WEB_DEFAULT_OPTIONS), || format!("options {w:?}"))
}

fn flags() -> R {
    let (_, _, o) = objs()?;
    for obj in &o.objects {
        let button = matches!(obj.id, 10 | 12..=14);
        let want = OBJ_FLAGS | if button { IS_BUTTON } else { 0 };
        check(obj.flags == want, || {
            format!("{}: {:#X}, want {want:#X}", obj.id, obj.flags)
        })?;
    }
    // The flag word with bit 8, as stored: `18 88 80 80 82 03`.
    let r = o.get(10).ok_or("no 10")?.record.encode();
    check(x(&r).contains("188880808203"), || x(&r))
}

fn containment() -> R {
    let (_, _, o) = objs()?;
    let kids = |id| o.get(id).map(|c| c.children.clone()).unwrap_or_default();
    check(kids(2) == [3, 4], || format!("tab {:?}", kids(2)))?;
    check(kids(5) == [6, 7, 8], || format!("slide {:?}", kids(5)))?;
    check(kids(11) == [12, 13, 14], || format!("bar {:?}", kids(11)))?;
    check(kids(10).is_empty() && kids(15).is_empty(), || "leaf".into())?;
    // Field 6 repeated, then field 13: `30 03 30 04 6A`.
    let r = x(&o.get(2).ok_or("no 2")?.record.encode());
    check(r.contains("300330046A"), || r.clone())?;
    let rel = |id| o.get(id).and_then(|c| c.bounds);
    for id in [3, 4, 6, 7, 8] {
        check(rel(id) == Some(b(0.0, 0.0, 170.0, 290.0)), || {
            format!("panel {id}: {:?}", rel(id))
        })?;
    }
    let segs: Vec<_> = (12..=14)
        .filter_map(|id| rel(id).map(|s| (s.left, s.right)))
        .collect();
    check(
        segs == [(1.0, 100.0), (100.0, 200.0), (200.0, 299.0)],
        || format!("segments {segs:?}"),
    )?;
    check(
        o.parent(4) == Some(2) && o.parent(13) == Some(11) && o.parent(2).is_none(),
        || "parent".into(),
    )?;
    let abs = o.absolute_bounds(13);
    check(abs == Some(b(650.0, 120.0, 672.0, 220.0)), || {
        format!("absolute {abs:?}")
    })?;
    check(o.absolute_bounds(2) == rel(2), || "top level".into())?;
    check(o.popover_of(10) == Some(9), || "popover".into())
}

fn texts() -> R {
    let (f, id, o) = objs()?;
    let n = |k: u32| format!("04/05/{id:02X}/05/{k:02X}");
    is(&f, &format!("{}/01", n(3)), "0F34")?;
    is(&f, &format!("{}/01", n(4)), "1E3F2F22")?;
    is(&f, &format!("{}/02/05", n(3)), "13 02 0F 34 00")?;
    is(&f, &format!("{}/02/04", n(3)), "01 00")?;
    is(&f, &format!("{}/02/06", n(4)), "13 04 1E 3F 2F 22 00")?;
    is(
        &f,
        &format!("{}/02/05", n(9)),
        "13 07 0A 35 2A 35 2C 3F 28 00",
    )?;
    let web = "13 11 3E 3B 2E 3B 60 2E 3F 22 2E 75 32 2E 37 36 76 32 33 00";
    is(&f, &format!("{}/0000/05/05", n(15)), web)?;
    let t = |id: u32| o.get(id).and_then(|t| t.text.clone());
    check(
        t(3).as_deref() == Some("Un") && t(4).as_deref() == Some("Deux"),
        || format!("{:?} {:?}", t(3), t(4)),
    )?;
    let l = |id: u32| {
        o.get(id)
            .and_then(|t| t.label.clone())
            .map(|c| x(&c.source))
    };
    check(l(3) == Some(x(&hex("13 02 0F 34 00"))), || {
        format!("{:?}", l(3))
    })?;
    check(l(9).is_some(), || "popover title".into())?;
    let a = o
        .get(15)
        .and_then(|w| w.address.clone())
        .map(|c| x(&c.source));
    check(a == Some(x(&hex(web))), || format!("address {a:?}"))
}

fn parts() -> R {
    let (f, id, _) = objs()?;
    // Children are in no part list: the parts hold 1, 2, 5, 9, 10, 11, 15.
    let layout = p(&format!("04/05/{id:02X}"));
    let mut ids: Vec<u8> = e(scan_items(&f))?
        .into_iter()
        .filter(|(k, _)| {
            k.full.len() == 6 && k.full[..3] == layout[..] && k.full[3] == [3] && k.full[5] == [7]
        })
        .flat_map(|(_, v)| {
            v.get(4..)
                .unwrap_or(&[])
                .chunks(3)
                .map(|c| c[2])
                .collect::<Vec<_>>()
        })
        .collect();
    ids.sort_unstable();
    check(ids == [1, 2, 5, 9, 10, 11, 15], || format!("{ids:?}"))
}

fn round_trip() -> R {
    let (_, _, o) = objs()?;
    let bytes = o.block.encode();
    let again = Block::decode(&bytes).ok_or("decode")?;
    check(again == o.block && again.encode() == bytes, || {
        "block".into()
    })?;
    for obj in &o.objects {
        let r = obj.record.encode();
        check(
            Block::decode(&r).map(|b| b.encode()) == Some(r.clone()),
            || format!("record {}", obj.id),
        )?;
    }
    // A hand-made record with an unknown subfield (13.9) survives whole.
    let h = "08 0B 10 02 18 80 80 80 82 03 30 03 30 04 6A 0B 08 88 02 10 00 18 2E 28 03 48 07";
    let r = Block::decode(&hex(h)).ok_or("hand")?;
    check(r.encode() == hex(h), || x(&r.encode()))?;
    check(r.block(13).and_then(|t| t.int(9)) == Some(7), || {
        "13.9".into()
    })
}

type Vector = (&'static str, fn() -> R);

const LAY02V13: &[Vector] = &[
    ("kinds 10–18 and stacking", kinds),
    ("fields 11, 13, 14, 16–21", kind_fields),
    ("flag bit 00000008", flags),
    ("field 6, relative bounds, tree", containment),
    ("names, labels, title, address", texts),
    ("part lists", parts),
    ("round trip", round_trip),
];

#[test]
fn lay02v13_summary() {
    let mut t = common::Tally::default();
    for (id, f) in LAY02V13 {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("fields 13, 17, 18 and the web viewer option bits: 🔸 kept as observed");
    t.skip("children in part lists, style 5.3: 🔸");
    t.report("LAY-02 v1.3 §2.8");
}
