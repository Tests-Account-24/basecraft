//! LAY-08 v1.0 (G01–G08) through [`fmstore::render`]: the display list
//! checked pixel by pixel (pixel = unit square, sampled at its centre;
//! ink rows / columns = those covered at least half). Text uses a
//! synthetic face built as in the PRN-02 tests, with Arial-like vertical
//! metrics (ascent 0.905, descent 0.212, caps 0.716, descenders −0.21 em,
//! left side bearing 0.05 em) and PRN-02's advances (0.5 em, space
//! 0.25 em). Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmstore::layouts::{
    Block, Bounds, IN_PORTAL, OBJ_FIELD, OBJ_PORTAL, OBJ_RECTANGLE, Object, Portal,
};
use fmstore::pdf::{Shape, Stroke, TextBlock, TrueType};
use fmstore::render::{
    DisplayItem, RenderStyle, RoundRect, baseline, render_layout, ring, text_ink,
};

// ------------------------------------------------------------ font

/// One square contour.
fn square(x0: i16, y0: i16, x1: i16, y1: i16) -> Vec<u8> {
    let mut g = vec![];
    for v in [1, x0, y0, x1, y1, 3, 0] {
        g.extend(v.to_be_bytes());
    }
    g.extend([1u8; 4]);
    for v in [x0, x1 - x0, 0, x0 - x1, y0, 0, y1 - y0, 0] {
        g.extend(v.to_be_bytes());
    }
    g
}

const GLYPHS: u16 = 96;

/// ASCII 0x20–0x7E → glyphs 1–95, units 1000, ascent 905, descent −212;
/// advances 500 (space 250); ink x 50–450, y 0–716 (descenders g j p q
/// y: −210–716).
fn face() -> Vec<u8> {
    let (mut glyf, mut loca) = (vec![], vec![]);
    for g in 0..GLYPHS {
        loca.extend((glyf.len() as u32).to_be_bytes());
        if g > 1 {
            let c = (g + 0x1F) as u8 as char;
            let y0 = if "gjpqy".contains(c) { -210 } else { 0 };
            glyf.extend(square(50, y0, 450, 716));
            glyf.resize(glyf.len().div_ceil(4) * 4, 0);
        }
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    let mut head = vec![
        0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x5F, 0x0F, 0x3C, 0xF5, 0, 0,
    ];
    head.extend(1000u16.to_be_bytes());
    head.extend([0u8; 16]);
    for v in [0i16, -212, 1000, 905, 0, 8, 2, 1, 0] {
        head.extend(v.to_be_bytes());
    }
    let mut hhea = vec![0, 1, 0, 0];
    for v in [905i16, -212, 0] {
        hhea.extend(v.to_be_bytes());
    }
    hhea.resize(34, 0);
    hhea.extend(GLYPHS.to_be_bytes());
    let mut maxp = vec![0, 0, 0x50, 0];
    maxp.extend(GLYPHS.to_be_bytes());
    let mut hmtx = vec![];
    for g in 0..GLYPHS {
        let adv: u16 = if g == 1 { 250 } else { 500 };
        hmtx.extend(adv.to_be_bytes());
        hmtx.extend(0u16.to_be_bytes());
    }
    let segs: [(u16, u16, u16); 2] = [(0x20, 0x7E, 1u16.wrapping_sub(0x20)), (0xFFFF, 0xFFFF, 1)];
    let mut f4 = vec![];
    for v in [4u16, 0, 0, 4, 2, 0, 0] {
        f4.extend(v.to_be_bytes());
    }
    segs.iter().for_each(|s| f4.extend(s.1.to_be_bytes()));
    f4.extend([0, 0]);
    segs.iter().for_each(|s| f4.extend(s.0.to_be_bytes()));
    segs.iter().for_each(|s| f4.extend(s.2.to_be_bytes()));
    segs.iter().for_each(|_| f4.extend([0, 0]));
    let len = f4.len() as u16;
    f4[2..4].copy_from_slice(&len.to_be_bytes());
    let mut cmap = vec![0, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0, 12];
    cmap.extend(f4);
    let tables: [(&[u8; 4], Vec<u8>); 7] = [
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ];
    let mut out = vec![0, 1, 0, 0, 0, 7, 0, 64, 0, 2, 0, 48];
    let mut body = vec![];
    for (tag, t) in &tables {
        out.extend(*tag);
        out.extend([0u8; 4]);
        out.extend(((12 + 16 * tables.len() + body.len()) as u32).to_be_bytes());
        out.extend((t.len() as u32).to_be_bytes());
        body.extend(t);
        body.resize(body.len().div_ceil(4) * 4, 0);
    }
    out.extend(body);
    out
}

// ------------------------------------------------------------ helpers

fn b(left: f64, top: f64, right: f64, bottom: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

fn obj(kind: u64, id: u32, bounds: Bounds) -> Object {
    Object {
        kind,
        id,
        flags: 0x3040_0000,
        bounds: Some(bounds),
        style: None,
        text: None,
        field: None,
        portal: None,
        step: None,
        step_calc: None,
        sort: None,
        filter: None,
        shape: None,
        format: None,
        hide: None,
        conditions: vec![],
        tab_rank: None,
        children: vec![],
        tab: None,
        web_options: None,
        label: None,
        address: None,
        name: None,
        record: Block::default(),
    }
}

const BLACK: [f64; 3] = [0.0; 3];
const RED: [f64; 3] = [1.0, 0.0, 0.0];
const BLUE: [f64; 3] = [0.0, 0.0, 1.0];
const LIGHT: [f64; 3] = [0.97, 0.97, 0.97];
const GREY: [f64; 3] = [0.6, 0.6, 0.6];
const TINT: [f64; 3] = [0.9, 0.93, 0.97];

/// The test style of §2.2: border 1, radius 4, margins 0.5 em / 0.25 em
/// (🔸 top), Arial-like 12 pt, light fill. Inputs, not theme constants.
fn field_style() -> RenderStyle {
    RenderStyle {
        fill: Some(LIGHT),
        border: Some(Stroke {
            width: 1.0,
            rgb: GREY,
        }),
        radius: 4.0,
        margin_x: 0.5,
        margin_top: 0.25,
        ..RenderStyle::basecraft(OBJ_FIELD)
    }
}

fn plain(fill: [f64; 3]) -> RenderStyle {
    RenderStyle {
        fill: Some(fill),
        border: None,
        radius: 0.0,
        ..RenderStyle::basecraft(OBJ_RECTANGLE)
    }
}

/// What a box item paints at pixel (x, y): `Some(true)` border,
/// `Some(false)` fill, `None` nothing.
fn paint(item: &DisplayItem, x: i32, y: i32) -> Option<bool> {
    let Shape::Path {
        bounds,
        fill,
        stroke,
        geometry: fmstore::pdf::Geometry::Rect { radius },
        ..
    } = &item.shape
    else {
        return None;
    };
    let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
    let w = stroke.map_or(0.0, |s| s.width);
    let (outer, inner) = ring(*bounds, *radius, w);
    if !outer.contains(px, py) {
        return None;
    }
    if inner.contains(px, py) {
        return fill.map(|_| false);
    }
    stroke.map(|_| true)
}

/// The colour on top at pixel (x, y).
fn top_at(items: &[DisplayItem], x: i32, y: i32) -> Option<[f64; 3]> {
    items.iter().rev().find_map(|i| {
        let on = paint(i, x, y)?;
        match &i.shape {
            Shape::Path { fill, stroke, .. } => {
                if on {
                    stroke.map(|s| s.rgb)
                } else {
                    *fill
                }
            }
            _ => None,
        }
    })
}

fn blocks(items: &[DisplayItem], id: u32) -> Vec<&TextBlock> {
    items
        .iter()
        .filter(|i| i.object == id)
        .filter_map(|i| match &i.shape {
            Shape::Block(t) => Some(t),
            _ => None,
        })
        .collect()
}

/// Ink rows / columns covered at least half: [first, last].
fn rows(lo: f64, hi: f64) -> (i32, i32) {
    ((lo - 0.5).ceil() as i32, (hi - 0.5).floor() as i32)
}

const LONG: &str =
    "Ceci est un texte assez long pour passer sur plusieurs lignes dans une rubrique etroite.";

#[test]
fn lay08_vectors() {
    let data = face();
    let tt = TrueType::parse(&data).unwrap_or_else(|| panic!("synthetic font"));
    let fonts = [tt];
    let mut t = Tally::default();

    // Layout Z: marker, fields (two edge to edge), rectangles red, blue.
    let marker = obj(OBJ_RECTANGLE, 1, b(40.0, 130.0, 50.0, 140.0));
    let tall = obj(OBJ_FIELD, 2, b(100.0, 200.0, 300.0, 260.0));
    let short = obj(OBJ_FIELD, 3, b(100.0, 300.0, 300.0, 322.0));
    let next = obj(OBJ_FIELD, 4, b(300.0, 300.0, 500.0, 322.0));
    let longer = obj(OBJ_FIELD, 5, b(100.0, 400.0, 300.0, 460.0));
    let red = obj(OBJ_RECTANGLE, 6, b(600.0, 100.0, 700.0, 150.0));
    let blue = obj(OBJ_RECTANGLE, 7, b(650.0, 120.0, 750.0, 170.0));
    let objects = [
        marker.clone(),
        tall.clone(),
        short.clone(),
        next.clone(),
        longer.clone(),
        red.clone(),
        blue.clone(),
    ];
    let values = |_: u64, o: &Object| match o.id {
        2 | 3 => Some(LONG.to_string()),
        5 => Some(format!("{LONG} {LONG}")),
        _ => None,
    };
    let style = |o: &Object| match o.id {
        1 => plain(BLACK),
        6 => plain(RED),
        7 => plain(BLUE),
        _ => field_style(),
    };
    let items = render_layout(&objects, &values, 2, &|_| vec![], &fonts, &style);
    let item = |id: u32| {
        items
            .iter()
            .find(|i| i.object == id && matches!(i.shape, Shape::Path { .. }))
            .unwrap_or_else(|| panic!("box of {id}"))
    };

    // G01: 10 × 10 pt marker = 10 × 10 px.
    let m = item(1);
    let lit: Vec<(i32, i32)> = (30..60)
        .flat_map(|x| (120..150).map(move |y| (x, y)))
        .filter(|&(x, y)| paint(m, x, y).is_some())
        .collect();
    t.check(
        "G01",
        lit.len() == 100
            && lit
                .iter()
                .all(|&(x, y)| (40..50).contains(&x) && (130..140).contains(&y)),
        || format!("{} pixels", lit.len()),
    );

    // G02: border pixels L, R − 1, T, B − 1; fill inside; nothing outside;
    // edge-to-edge fields do not overlap.
    let f = item(3);
    let (l, tp, r, bt) = (100, 300, 300, 322);
    let mid = 311;
    let g02 = paint(f, l, mid) == Some(true)
        && paint(f, r - 1, mid) == Some(true)
        && paint(f, 200, tp) == Some(true)
        && paint(f, 200, bt - 1) == Some(true)
        && paint(f, l + 1, mid) == Some(false)
        && paint(f, r - 2, mid) == Some(false)
        && paint(f, 200, tp + 1) == Some(false)
        && paint(f, 200, bt - 2) == Some(false)
        && paint(f, l - 1, mid).is_none()
        && paint(f, r, mid).is_none()
        && paint(f, 200, tp - 1).is_none()
        && paint(f, 200, bt).is_none();
    let g = item(4);
    let overlap =
        (300..322).any(|y| (290..310).any(|x| paint(f, x, y).and(paint(g, x, y)).is_some()));
    t.check(
        "G02",
        g02 && !overlap && paint(g, 300, mid) == Some(true),
        || format!("border/fill pixels wrong, overlap {overlap}"),
    );

    // G03: corner pixel blank (its nearest point to the arc's centre is
    // outside), the arc meets the straight edges at L + 4 / T + 4, border
    // and fill follow it.
    let Shape::Path {
        bounds: fb,
        geometry: fmstore::pdf::Geometry::Rect { radius },
        ..
    } = &f.shape
    else {
        panic!("field box")
    };
    let (outer, inner) = ring(*fb, *radius, 1.0);
    let corner_blank = !outer.contains(101.0, 301.0);
    t.check(
        "G03",
        corner_blank
            && paint(f, l + 4, tp) == Some(true)
            && paint(f, l, tp + 4) == Some(true)
            && paint(f, l + 1, tp + 1) == Some(true)
            && paint(f, l + 2, tp + 2) == Some(false)
            && !inner.contains(101.5, 301.5)
            && *radius == 4.0
            && RoundRect {
                bounds: *fb,
                radius: 0.0,
            }
            .contains(100.0, 300.0),
        || format!("radius {radius}"),
    );

    // G04: first glyph ink x = L + 8, ink rows T + 7 … T + 17.
    let lines = blocks(&items, 2);
    let first = lines.first().unwrap_or_else(|| panic!("text of 2"));
    let base = baseline(first, &fonts);
    let ink = text_ink(&fonts[0], &first.runs[0], first.bounds.left, base)
        .unwrap_or_else(|| panic!("ink"));
    let first_c = text_ink(
        &fonts[0],
        &fmstore::pdf::Run::new("C", 0, 12.0),
        first.bounds.left,
        base,
    )
    .unwrap_or_else(|| panic!("ink C"));
    let (c0, _) = rows(first_c.left, first_c.right);
    let (r0, r1) = rows(ink.top, ink.bottom);
    t.check(
        "G04",
        c0 == 100 + 8 && r0 == 200 + 7 && r1 == 200 + 17,
        || {
            format!(
                "ink x col {c0}, rows {r0}..{r1} (x {:.2}, y {:.2}..{:.2}, base {base:.2})",
                first_c.left, ink.top, ink.bottom
            )
        },
    );

    // G05: three wrapped lines, ink bands +7, +22, +37; breaks between
    // words; ink right ≤ L + 188.
    let texts: Vec<String> = lines
        .iter()
        .map(|l| l.runs[0].text.trim_end().to_string())
        .collect();
    let bands: Vec<i32> = lines
        .iter()
        .filter_map(|l| text_ink(&fonts[0], &l.runs[0], l.bounds.left, baseline(l, &fonts)))
        .map(|i| rows(i.top, i.bottom).0 - 200)
        .collect();
    let right = lines
        .iter()
        .filter_map(|l| text_ink(&fonts[0], &l.runs[0], l.bounds.left, baseline(l, &fonts)))
        .map(|i| i.right)
        .fold(0.0, f64::max);
    t.check(
        "G05",
        texts
            == [
                "Ceci est un texte assez long pour",
                "passer sur plusieurs lignes dans",
                "une rubrique etroite.",
            ]
            && bands == [7, 22, 37]
            && right <= 100.0 + 188.0,
        || format!("{texts:?} bands {bands:?} right {right}"),
    );

    // G06: the one-line field shows the first wrapped line only, cut
    // between words, no ellipsis; the 60 pt field hides a 4th line.
    let one = blocks(&items, 3);
    let shown = one
        .first()
        .map(|l| l.runs[0].text.clone())
        .unwrap_or_default();
    let four = blocks(&items, 5);
    t.check(
        "G06",
        one.len() == 1
            && shown.trim_end() == texts[0]
            && LONG.starts_with(&shown)
            && LONG[shown.len()..].starts_with(|c: char| c.is_alphabetic())
            && !shown.contains('…')
            && four.len() == 3,
        || {
            format!(
                "{} lines {shown:?}; 60 pt field {} lines",
                one.len(),
                four.len()
            )
        },
    );

    // G07: the later rectangle covers the earlier, opaque.
    let order = items.iter().position(|i| i.object == 6) < items.iter().position(|i| i.object == 7);
    t.check(
        "G07",
        order
            && top_at(&items, 660, 130) == Some(BLUE)
            && top_at(&items, 610, 110) == Some(RED)
            && top_at(&items, 740, 160) == Some(BLUE),
        || "draw order".into(),
    );

    // G08: portal 137 pt, 5 rows: 1 px border, rows of 27, rows 1, 3, 5
    // tinted even without a related record; inner field once per record.
    let mut po = obj(OBJ_PORTAL, 10, b(100.0, 500.0, 400.0, 637.0));
    po.portal = Some(Portal {
        occurrence: 2,
        flags: 0,
        first_row: Some(1),
        rows: Some(5.0),
        first_object: Some(11),
    });
    let mut inside = obj(OBJ_FIELD, 11, b(110.0, 505.0, 300.0, 522.0));
    inside.flags |= IN_PORTAL;
    let pstyle = |o: &Object| match o.kind {
        OBJ_PORTAL => RenderStyle {
            fill: None,
            border: Some(Stroke {
                width: 1.0,
                rgb: GREY,
            }),
            radius: 0.0,
            alt_fill: Some(TINT),
            ..RenderStyle::basecraft(OBJ_PORTAL)
        },
        _ => field_style(),
    };
    let pv = |rec: u64, o: &Object| (o.id == 11).then(|| format!("row {rec}"));
    let pitems = render_layout(
        &[po.clone(), inside.clone()],
        &pv,
        2,
        &|_| vec![77],
        &fonts,
        &pstyle,
    );
    let pbox = pitems
        .iter()
        .find(|i| i.object == 10)
        .unwrap_or_else(|| panic!("portal box"));
    let row_fills: Vec<Bounds> = pitems
        .iter()
        .filter(|i| i.object == 10)
        .skip(1)
        .map(|i| *i.shape.bounds())
        .collect();
    let tinted = |y: i32| top_at(&pitems, 250, y) == Some(TINT);
    let row_of = |k: i32| 501 + 27 * k;
    let g08 = paint(pbox, 250, 500) == Some(true)
        && paint(pbox, 250, 636) == Some(true)
        && paint(pbox, 100, 560) == Some(true)
        && paint(pbox, 399, 560) == Some(true)
        && paint(pbox, 250, 637).is_none()
        && row_fills
            == [0.0, 2.0, 4.0].map(|k| b(101.0, 501.0 + 27.0 * k, 399.0, 528.0 + 27.0 * k))
        && (0..5).all(|k| {
            let (a, z) = (row_of(k), row_of(k) + 26);
            tinted(a) == (k % 2 == 0) && tinted(z) == (k % 2 == 0)
        })
        && row_of(5) == 636;
    let inner_drawn = pitems.iter().filter(|i| i.object == 11).count();
    let inner_text = blocks(&pitems, 11).first().map(|l| l.runs[0].text.clone());
    t.check(
        "G08",
        g08 && inner_drawn == 2 && inner_text.as_deref() == Some("row 77"),
        || format!("rows {row_fills:?}, inner items {inner_drawn}"),
    );

    // Defaults come from BaseCraft's theme; no alternate fill unless asked.
    let d = RenderStyle::basecraft(OBJ_FIELD);
    let plain_portal = render_layout(&[po], &|_, _| None, 2, &|_| vec![], &fonts, &|o| {
        RenderStyle::basecraft(o.kind)
    });
    t.check(
        "defaults",
        d.fill == Some([1.0; 3]) && d.text_rgb == BLACK && plain_portal.len() == 1,
        || format!("{d:?}"),
    );

    t.report("LAY-08");
}
