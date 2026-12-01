//! LAY-10 v1.0 vectors (button icons): the library item keys and stream
//! layout (I03, I04, I06, the clipboard's `FNAM` hex), the SVG import
//! rewrite, field 16.4–16.6 with the six display choices (I01, I02), the
//! button bar (I05, §2.3 segment bounds), and the SVG → PDF icon paths of
//! PRN-02 §2.8.6. `lay10_summary` prints a write → read round trip
//! (`--nocapture`).
#![allow(clippy::panic)]

use std::collections::BTreeMap;

use fmstore::header::Header;
use fmstore::icons::{
    DEFAULT_ICON_NAME, FNAM, GLPH, PLACEHOLDER_SVG, SVG, add_icon, fnam, import_svg, read_icons,
    stream_directory, svg_icon_paths,
};
use fmstore::layouts::{
    BUTTON_ICON_ABOVE, BUTTON_ICON_RIGHT, BUTTON_LABEL_ONLY, Bounds, ButtonIcon, NewKind,
    OBJ_BUTTON, OBJ_BUTTON_BAR, Place, add_button_bar_with_labels, add_object, button_record,
    create_layout, read_objects, set_button_icon,
};
use fmstore::pdf::Seg;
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
/// The analyst's SVG of PRN-02 §2.8.6, redrawn here from its description
/// (a black square, a white disc, a red diagonal), before import.
const ANALYST_LIKE: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\">\n<rect x=\"2\" y=\"2\" width=\"20\" height=\"20\" fill=\"#000000\"/>\n<circle cx=\"12\" cy=\"12\" r=\"6\" fill=\"#FFFFFF\"/>\n<path d=\"M4 20 L20 4\" stroke=\"#FF0000\" stroke-width=\"2\"/>\n</svg>\n";
const ICON_COLOUR: [f64; 3] = [0.0, 145.0 / 255.0, 206.0 / 255.0];

fn e<T, E: std::fmt::Debug>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{e:?}"))
}

fn check(ok: bool, what: impl FnOnce() -> String) -> R {
    if ok { Ok(()) } else { Err(what()) }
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

fn b(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

fn values(f: &[u8]) -> Result<BTreeMap<FullKey, Vec<u8>>, String> {
    Ok(e(scan_items(f))?
        .into_iter()
        .filter(|(k, _)| k.kind == fmstore::tree::ItemKind::Value)
        .map(|(k, v)| (k.full, v))
        .collect())
}

/// A file with layout `Z`, a button `Btn`, and icons 1 (placeholder), 2
/// (`ic.svg`, imported) and 3 (built-in, `_default.svg`).
fn built() -> Result<(Vec<u8>, u32, u32), String> {
    let l = Layout::default();
    let mut f = e(build_items(Header::new(0x1000), &[], l))?;
    let id = e(create_layout(
        &mut f,
        "Z",
        D1,
        NewKind::Form,
        true,
        None,
        WHO,
        l,
    ))?;
    let step = go_to_record(GoTo::First);
    let r = e(button_record(
        b(20.0, 20.0, 50.0, 120.0),
        &step,
        Some("Btn"),
    ))?;
    let btn = e(add_object(&mut f, id, r, Place::Auto, WHO, l))?;
    let one = e(add_icon(&mut f, PLACEHOLDER_SVG, "basecraft.svg", WHO, l))?;
    let two = e(add_icon(&mut f, ANALYST_LIKE, "ic.svg", WHO, l))?;
    let three = e(add_icon(&mut f, PLACEHOLDER_SVG, DEFAULT_ICON_NAME, WHO, l))?;
    check((one, two, three) == (1, 2, 3), || {
        format!("{one} {two} {three}")
    })?;
    Ok((f, id, btn))
}

#[test]
fn fnam_and_directory() -> R {
    // §2.4's clipboard hex for `_default.svg` (24 bytes).
    let d = fnam(DEFAULT_ICON_NAME).ok_or("fnam")?;
    check(
        x(&d) == "000000010533373B3D3F000C053E3F3C3B2F362E74292C3D",
        || x(&d),
    )?;
    // I04: `ic.svg` is 18 bytes; I06's directory.
    let ic = fnam("ic.svg").ok_or("fnam")?;
    check(ic.len() == 18, || format!("{}", ic.len()))?;
    let dir = stream_directory(&[(FNAM, 18), (GLPH, 1), (SVG, 277)]).ok_or("dir")?;
    check(
        x(&dir) == "0003464E414D00000012474C5048000000015356472000000115",
        || x(&dir),
    )
}

#[test]
fn import_rewrite() -> R {
    let got = import_svg("<svg a=\"1\">\n<rect/>\n<circle/>\n<path/>\n</svg>\n");
    let want = "<svg a=\"1\">\r\n<g class=\"fm_fill\">\r\n<rect/>\r\n<circle/>\r\n<path/>\r\n</g>\r\n</svg>\r\n";
    check(got == want, || format!("{got:?}"))?;
    // Already in the group: line ends only.
    check(import_svg(PLACEHOLDER_SVG) == PLACEHOLDER_SVG, || {
        "placeholder".into()
    })
}

#[test]
fn library_keys() -> R {
    let (f, _, _) = built()?;
    let v = values(&f)?;
    let node = |n: u8, k: &[u8]| vec![vec![0x1F], vec![0x05], vec![n], k.to_vec()];
    // I04: item 2, `image` / `ic.svg`, the SVG wrapped.
    let svg2 = v.get(&node(2, &SVG)).ok_or("no SVG 2")?;
    let svg2 = String::from_utf8_lossy(svg2);
    check(svg2.contains("<g class=\"fm_fill\">\r\n<rect"), || {
        svg2.to_string()
    })?;
    check(
        v.get(&node(2, &FNAM)) == Some(&fnam("ic.svg").ok_or("fnam")?),
        || "FNAM 2".into(),
    )?;
    // I03: item 3, `_default.svg`.
    check(
        v.get(&node(3, &FNAM)) == Some(&fnam(DEFAULT_ICON_NAME).ok_or("fnam")?),
        || "FNAM 3".into(),
    )?;
    for n in 1..=3 {
        let len = v.get(&node(n, &SVG)).map_or(0, Vec::len);
        let flen = v.get(&node(n, &FNAM)).map_or(0, Vec::len);
        let dir = stream_directory(&[(FNAM, flen), (GLPH, 1), (SVG, len)]).ok_or("dir")?;
        check(v.get(&node(n, &[0x02])) == Some(&dir), || {
            format!("dir {n}")
        })?;
        check(v.get(&node(n, &GLPH)) == Some(&vec![1]), || {
            format!("GLPH {n}")
        })?;
        check(v.get(&node(n, &[0x12])) == Some(&hex("00000001")), || {
            format!("12 of {n}")
        })?;
        let id = v.get(&node(n, &[0x04])).ok_or("no 04")?;
        check(id.len() == 16, || format!("id {n}"))?;
        let ix = vec![vec![0x1F], vec![0x01], vec![0x08], id.clone()];
        check(v.get(&ix) == Some(&vec![1, n]), || format!("index {n}"))?;
        check(v.contains_key(&node(n, &[0xD8])), || format!("D8 {n}"))?;
    }
    check(
        scan_items(&f).is_ok_and(|i| {
            i.iter()
                .any(|(k, _)| *k == ItemKey::marker(vec![vec![0x1F], vec![0x05], vec![3]]))
        }),
        || "marker".into(),
    )
}

#[test]
fn reuse_and_survival() -> R {
    let (mut f, _, _) = built()?;
    let l = Layout::default();
    // A built-in icon is copied once.
    let again = e(add_icon(&mut f, PLACEHOLDER_SVG, DEFAULT_ICON_NAME, WHO, l))?;
    check(again == 3, || format!("{again}"))?;
    let icons = e(read_icons(&f))?;
    check(icons.len() == 3, || format!("{}", icons.len()))?;
    let i2 = icons.get(&2).ok_or("no 2")?;
    check(i2.name == "ic.svg" && i2.glyph == [1], || format!("{i2:?}"))
}

#[test]
fn display_choices() -> R {
    let (mut f, id, btn) = built()?;
    let l = Layout::default();
    let o = e(read_objects(&f, id))?;
    let first = o.get(btn).ok_or("no button")?.clone();
    check(
        first.button_icon().is_some_and(|i| i.icon.is_none()),
        || format!("{:?}", first.button_icon()),
    )?;
    // I01, I02: the built-in icon, size 24, displays 0…5.
    for display in BUTTON_LABEL_ONLY..=BUTTON_ICON_RIGHT {
        let want = ButtonIcon {
            icon: Some(3),
            size: 24,
            display,
        };
        e(set_button_icon(&mut f, id, btn, want, WHO, l))?;
        let o = e(read_objects(&f, id))?;
        let got = o.get(btn).ok_or("no button")?;
        check(got.button_icon() == Some(want), || {
            format!("{display}: {:?}", got.button_icon())
        })?;
        check(got.bounds == first.bounds, || "bounds changed".into())?;
        let f16 = got.record.block(16).ok_or("16")?;
        check(
            f16.int(4) == Some(3) && f16.int(5) == Some(24) && f16.int(6) == Some(display),
            || format!("{f16:?}"),
        )?;
        check(
            f16.block(3) == first.record.block(16).and_then(|f| f.block(3)),
            || "16.3 kept".into(),
        )?;
    }
    // No icon: 16.4 absent.
    let none = ButtonIcon::default();
    e(set_button_icon(&mut f, id, btn, none, WHO, l))?;
    let o = e(read_objects(&f, id))?;
    let f16 = o.get(btn).and_then(|b| b.record.block(16)).ok_or("16")?;
    check(f16.int(4).is_none(), || format!("{f16:?}"))?;
    // An icon not in the library, a display above 5: refused.
    let bad = ButtonIcon {
        icon: Some(9),
        ..ButtonIcon::default()
    };
    check(
        set_button_icon(&mut f, id, btn, bad, WHO, l).is_err(),
        || "icon 9".into(),
    )?;
    let bad = ButtonIcon {
        display: 6,
        ..ButtonIcon::default()
    };
    check(
        set_button_icon(&mut f, id, btn, bad, WHO, l).is_err(),
        || "display 6".into(),
    )
}

#[test]
fn button_bar() -> R {
    let (mut f, id, _) = built()?;
    let l = Layout::default();
    let step = go_to_record(GoTo::First);
    let segs = [
        (step.clone(), Some("A")),
        (step.clone(), Some("B")),
        (step, None),
    ];
    let bar_b = b(100.0, 20.0, 122.0, 306.0);
    let (bar, kids) = e(add_button_bar_with_labels(
        &mut f,
        id,
        bar_b,
        &segs,
        Place::Auto,
        WHO,
        l,
    ))?;
    let o = e(read_objects(&f, id))?;
    let bo = o.get(bar).ok_or("no bar")?;
    check(bo.kind == OBJ_BUTTON_BAR && bo.style == Some(78), || {
        format!("{} {:?}", bo.kind, bo.style)
    })?;
    check(bo.children == kids, || format!("{:?}", bo.children))?;
    check(
        bo.record.bytes(21).map(x).as_deref() == Some("0800"),
        || "21".into(),
    )?;
    let mut edges = vec![];
    for k in &kids {
        let s = o.get(*k).ok_or("no segment")?;
        check(s.kind == OBJ_BUTTON && s.style == Some(79), || {
            format!("{k}: {} {:?}", s.kind, s.style)
        })?;
        let i = s.button_icon().ok_or("no 16")?;
        check(i == ButtonIcon::default(), || format!("{i:?}"))?;
        let sb = s.bounds.ok_or("bounds")?;
        edges.push((sb.left, sb.right));
    }
    check(
        edges == [(1.0, 96.0), (96.0, 190.0), (190.0, 285.0)],
        || format!("{edges:?}"),
    )?;
    let t = |i: usize| o.get(kids[i]).and_then(|s| s.text.clone());
    check(t(0).as_deref() == Some("A") && t(2).is_none(), || {
        format!("{:?} {:?}", t(0), t(2))
    })?;
    // A segment takes an icon like a button.
    let with = ButtonIcon {
        icon: Some(2),
        size: 16,
        display: BUTTON_ICON_ABOVE,
    };
    e(set_button_icon(&mut f, id, kids[1], with, WHO, l))?;
    let o = e(read_objects(&f, id))?;
    check(
        o.get(kids[1]).and_then(|s| s.button_icon()) == Some(with),
        || "segment icon".into(),
    )
}

#[test]
fn svg_to_pdf_paths() -> R {
    let (paths, notes) = svg_icon_paths(&import_svg(ANALYST_LIKE), ICON_COLOUR);
    check(notes.is_empty() && paths.len() == 3, || {
        format!("{notes:?} {}", paths.len())
    })?;
    // PRN-02 §2.8.6: `2 2 m 22 2 l 22 22 l 2 22 l 2 2 l h f*`, black.
    check(
        paths[0].segs
            == [
                Seg::Move(2.0, 2.0),
                Seg::Line(22.0, 2.0),
                Seg::Line(22.0, 22.0),
                Seg::Line(2.0, 22.0),
                Seg::Line(2.0, 2.0),
                Seg::Close,
            ]
            && paths[0].fill == Some([0.0; 3])
            && paths[0].stroke.is_none(),
        || format!("{:?}", paths[0]),
    )?;
    // `12 6 m 15.312 6 18 8.688 18 12 c …`, white.
    let c = &paths[1];
    let first = match c.segs.get(1) {
        Some(Seg::Curve(a, b, c, d, e, f)) => [*a, *b, *c, *d, *e, *f],
        _ => return Err(format!("{c:?}")),
    };
    let want = [15.312, 6.0, 18.0, 8.688, 18.0, 12.0];
    check(
        c.segs[0] == Seg::Move(12.0, 6.0)
            && first.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9)
            && c.segs.len() == 6
            && c.fill == Some([1.0; 3]),
        || format!("{c:?}"),
    )?;
    // The line: `B`, filled with the icon colour (fm_fill), stroked red 2.
    let p = &paths[2];
    check(
        p.segs == [Seg::Move(4.0, 20.0), Seg::Line(20.0, 4.0)]
            && p.fill == Some(ICON_COLOUR)
            && p.stroke
                .is_some_and(|s| s.width == 2.0 && s.rgb == [1.0, 0.0, 0.0]),
        || format!("{p:?}"),
    )?;
    // Outside the subset: skipped with a note; a 48-unit viewBox scales.
    let (p, n) = svg_icon_paths(
        "<svg viewBox=\"0 0 48 48\"><ellipse/><rect x=\"4\" y=\"4\" width=\"40\" height=\"40\"/></svg>",
        ICON_COLOUR,
    );
    check(n == ["<ellipse> skipped"] && p.len() == 1, || {
        format!("{n:?}")
    })?;
    check(p[0].segs[1] == Seg::Line(22.0, 2.0), || {
        format!("{:?}", p[0])
    })?;
    check(p[0].fill == Some([0.0; 3]), || "outside fm_fill".into())
}

#[test]
fn lay10_summary() -> R {
    let (mut f, id, btn) = built()?;
    let l = Layout::default();
    let set = ButtonIcon {
        icon: Some(3),
        size: 24,
        display: BUTTON_ICON_ABOVE,
    };
    e(set_button_icon(&mut f, id, btn, set, WHO, l))?;
    for (n, i) in e(read_icons(&f))? {
        println!(
            "1f/05/{n:02X}: {} GLPH {:?} SVG {} bytes id {}",
            i.name,
            i.glyph,
            i.svg.len(),
            x(&i.id)
        );
    }
    let o = e(read_objects(&f, id))?;
    let got = o.get(btn).and_then(|b| b.button_icon());
    println!("button {btn}: {got:?}");
    check(got == Some(set), || format!("{got:?}"))
}
