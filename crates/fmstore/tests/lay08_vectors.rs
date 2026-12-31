//! LAY-08 v1.1 (G01–G13) through [`fmstore::render`]: the display list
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
use fmstore::pdf::{Shape, Stroke, TextBlock, TrueType, run_advance, wrap_runs};
use fmstore::render::{
    DisplayItem, RenderStyle, RoundRect, SCROLL_TRACK, VAlign, baseline, render_layout, ring,
    text_ink,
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
        acc_title: None,
        acc_help: None,
        placeholder: None,
        entry_calc: None,
        text_calcs: vec![],
        conditions: vec![],
        tab_rank: None,
        children: vec![],
        tab: None,
        web_options: None,
        label: None,
        address: None,
        name: None,
        styled: None,
        record: Block::default(),
    }
}

const BLACK: [f64; 3] = [0.0; 3];
const RED: [f64; 3] = [1.0, 0.0, 0.0];
const BLUE: [f64; 3] = [0.0, 0.0, 1.0];
const LIGHT: [f64; 3] = [0.97, 0.97, 0.97];
const GREY: [f64; 3] = [0.6, 0.6, 0.6];
const TINT: [f64; 3] = [0.9, 0.93, 0.97];

/// The test style of §2.2: border 1, radius 4, the inspector's default
/// padding (§2.6: left 6, top 3, right 6, bottom 2), Arial-like 12 pt,
/// light fill. Inputs, not theme constants.
fn field_style() -> RenderStyle {
    RenderStyle {
        fill: Some(LIGHT),
        border: Some(Stroke {
            width: 1.0,
            rgb: GREY,
        }),
        radius: 4.0,
        pad_left: 6.0,
        pad_top: 3.0,
        pad_right: 6.0,
        pad_bottom: 2.0,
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
    // between words, no ellipsis; the 60 pt field cuts a 4th line.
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
            && four.len() == 4,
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

    // ---- §2.6 (v1.1): layout P, fields 180 × 40 at (100, 100 + 60 k).
    let field = |k: u32| {
        obj(
            OBJ_FIELD,
            20 + k,
            b(
                100.0,
                100.0 + 60.0 * f64::from(k),
                280.0,
                140.0 + 60.0 * f64::from(k),
            ),
        )
    };
    let draw = |o: &Object, st: RenderStyle, text: &str| {
        let text = text.to_string();
        render_layout(
            std::slice::from_ref(o),
            &|_, _| Some(text.clone()),
            2,
            &|_| vec![],
            &fonts,
            &|_| st,
        )
    };
    // First line's ink relative to the bounds: (x column, first row, last row).
    let ink_at = |items: &[DisplayItem], o: &Object| {
        let ob = o.bounds.unwrap_or_else(|| panic!("bounds"));
        let l = blocks(items, o.id)[0];
        let i = text_ink(&fonts[0], &l.runs[0], l.bounds.left, baseline(l, &fonts))
            .unwrap_or_else(|| panic!("ink"));
        let (r0, r1) = rows(i.top, i.bottom);
        (
            rows(i.left, i.right).0 - ob.left as i32,
            r0 - ob.top as i32,
            r1 - ob.top as i32,
        )
    };
    let with_border = |w: f64| RenderStyle {
        border: Some(Stroke {
            width: w,
            rgb: GREY,
        }),
        radius: 0.0,
        ..field_style()
    };

    // G09: borders 2 / 4 inside the bounds, ink 9/8 and 11/10; radius 8:
    // corner blank, arc ≈ 8 px, fill follows it.
    let mut g09 = vec![];
    for (k, w, ink) in [(1, 2.0, (9, 8)), (2, 4.0, (11, 10))] {
        let f = field(k);
        let items = draw(&f, with_border(w), "Hxg");
        let bx = &items[0];
        let (l, top) = (100, 100 + 60 * k as i32);
        let wi = w as i32;
        let ok = paint(bx, l - 1, top + 20).is_none()
            && (0..wi).all(|d| {
                paint(bx, l + d, top + 20) == Some(true)
                    && paint(bx, 279 - d, top + 20) == Some(true)
                    && paint(bx, 150, top + d) == Some(true)
                    && paint(bx, 150, top + 39 - d) == Some(true)
            })
            && paint(bx, l + wi, top + 20) == Some(false)
            && paint(bx, 280, top + 20).is_none();
        let (x, y, _) = ink_at(&items, &f);
        g09.push((w, ok, (x, y) == ink, (x, y)));
    }
    let f1 = field(3);
    let r8 = draw(
        &f1,
        RenderStyle {
            radius: 8.0,
            ..with_border(1.0)
        },
        "Hxg",
    );
    let (l, top) = (100, 280);
    let (x1, y1, _) = ink_at(&r8, &f1);
    let arc = paint(&r8[0], l, top).is_none()
        && paint(&r8[0], l + 1, top + 1).is_none()
        && paint(&r8[0], l + 2, top + 2) == Some(true)
        && paint(&r8[0], l + 3, top + 3) == Some(false)
        && paint(&r8[0], l + 8, top) == Some(true)
        && paint(&r8[0], l, top + 8) == Some(true)
        && paint(&r8[0], l + 3, top).is_none()
        && (x1, y1) == (8, 7);
    t.check("G09", arc && g09.iter().all(|g| g.1 && g.2), || {
        format!("{g09:?}, radius 8 arc {arc} ink {x1}/{y1}")
    });

    // G10: padding left 20, top 10 → ink 22 / 14.
    let f2 = field(4);
    let p = draw(
        &f2,
        RenderStyle {
            pad_left: 20.0,
            pad_top: 10.0,
            ..field_style()
        },
        "Hxg",
    );
    let (x, y, _) = ink_at(&p, &f2);
    t.check("G10", (x, y) == (22, 14), || format!("ink {x}/{y}"));

    // G11: vertical alignment of one line in a 40 px field: 7–17,
    // 16–26, 25–35; overflowing text shows from the top (🔸).
    let f3 = field(5);
    let mut g11 = vec![];
    for va in [VAlign::Top, VAlign::Middle, VAlign::Bottom] {
        let st = RenderStyle {
            valign: va,
            ..field_style()
        };
        let (_, a, z) = ink_at(&draw(&f3, st, "Hxg"), &f3);
        let (_, oa, _) = ink_at(&draw(&f3, st, LONG), &f3);
        g11.push((a, z, oa));
    }
    t.check("G11", g11 == [(7, 17, 7), (16, 26, 7), (25, 35, 7)], || {
        format!("{g11:?}")
    });

    // G12: a word longer than the line is cut between letters after the
    // last one that fits, no hyphen; PDF wrapping does not split; a text
    // box 1 px wide clips its glyph to the box.
    let word = "Anticonstitutionnellementanticonstitutionnellement";
    let split = |st: RenderStyle| {
        let items = draw(&f3, st, word);
        let ls: Vec<(String, f64)> = blocks(&items, f3.id)
            .iter()
            .map(|l| (l.runs[0].text.clone(), l.bounds.right - l.bounds.left))
            .collect();
        ls
    };
    let adv = |s: &str| -> f64 {
        let r = fmstore::pdf::Run::new(s, 0, 12.0);
        s.chars().map(|c| run_advance(&fonts[0], &r, c)).sum()
    };
    let cut_ok = |ls: &[(String, f64)]| {
        ls.len() == 2
            && ls.iter().map(|l| l.0.as_str()).collect::<String>() == word
            && !ls.iter().any(|l| l.0.contains('-'))
            && adv(&ls[0].0) <= ls[0].1
            && adv(&word[..ls[0].0.len() + 1]) > ls[0].1
    };
    let a = split(field_style());
    let p20 = split(RenderStyle {
        pad_left: 20.0,
        ..field_style()
    });
    let pdf_lines = wrap_runs(
        &TextBlock {
            bounds: b(0.0, 0.0, 166.0, 40.0),
            runs: vec![fmstore::pdf::Run::new(word, 0, 12.0)],
            align: fmstore::pdf::Align::Left,
            wrap: true,
        },
        |r, c| run_advance(&fonts[0], r, c),
    );
    let narrow = obj(OBJ_FIELD, 30, b(400.0, 100.0, 415.0, 122.0));
    let n = draw(&narrow, field_style(), "Hxg");
    let nl = blocks(&n, 30);
    let clip = n
        .iter()
        .find(|i| i.object == 30 && matches!(i.shape, Shape::Block(_)))
        .map(|i| i.clip);
    let ink = nl
        .first()
        .and_then(|l| text_ink(&fonts[0], &l.runs[0], l.bounds.left, baseline(l, &fonts)));
    let sliced = matches!((clip, ink), (Some(c), Some(i))
        if c.left == 407.0 && c.right == 408.0 && i.left < c.right && i.right > c.right);
    t.check(
        "G12",
        cut_ok(&a)
            && cut_ok(&p20)
            && p20[0].0.len() < a[0].0.len()
            && pdf_lines.len() == 1
            && sliced,
        || {
            format!(
                "{a:?} / {p20:?}, pdf {} lines, clip {clip:?} ink {ink:?}",
                pdf_lines.len()
            )
        },
    );

    // G13: scroll bar inside the right edge: rule at 399, track 400…415,
    // border at 416 (portal right 417); rows stop at the rule; drawn with
    // no related record.
    let mut sp = obj(OBJ_PORTAL, 40, b(100.0, 500.0, 417.0, 637.0));
    sp.portal = Some(Portal {
        occurrence: 2,
        flags: 0,
        first_row: Some(1),
        rows: Some(5.0),
        first_object: None,
    });
    let sitems = render_layout(&[sp], &|_, _| None, 2, &|_| vec![], &fonts, &|_| {
        RenderStyle {
            fill: None,
            border: Some(Stroke {
                width: 1.0,
                rgb: GREY,
            }),
            radius: 0.0,
            alt_fill: Some(TINT),
            scroll_bar: true,
            ..RenderStyle::basecraft(OBJ_PORTAL)
        }
    });
    let at = |x: i32| top_at(&sitems, x, 510);
    let g13 = at(398) == Some(TINT)
        && at(399) == Some(GREY)
        && (400..416).all(|x| at(x) == Some(SCROLL_TRACK))
        && at(416) == Some(GREY)
        && at(417).is_none()
        && top_at(&sitems, 405, 636) == Some(GREY)
        && top_at(&sitems, 405, 635) == Some(SCROLL_TRACK);
    t.check("G13", g13, || {
        format!("{:?}", (395..418).map(at).collect::<Vec<_>>())
    });

    t.report("LAY-08");
}

/// LAY-09 v1.7 §2.5, P09 in Browse mode: a text read without bit `02`
/// (`one_line`) is one line, right-aligned it runs out of the box to the
/// left, not clipped across; with it (and BaseCraft's own) it wraps.
#[test]
fn p09_one_line_runs_out_of_the_box() {
    use fmstore::layouts::OBJ_TEXT;
    use fmstore::pdf::Align;
    let data = face();
    let tt = TrueType::parse(&data).unwrap_or_else(|| panic!("synthetic font"));
    let fonts = [tt];
    let w = obj(OBJ_TEXT, 1, b(100.0, 100.0, 180.0, 160.0));
    let text = "W0 aaaa bbbb cccc dddd eeee ffff";
    let drawn = |one_line: bool| {
        render_layout(
            std::slice::from_ref(&w),
            &|_, _| Some(text.to_string()),
            2,
            &|_| vec![],
            &fonts,
            &|_| RenderStyle {
                align: Align::Right,
                one_line,
                ..RenderStyle::basecraft(OBJ_TEXT)
            },
        )
    };
    let one = drawn(true);
    let lines = blocks(&one, 1);
    assert_eq!(lines.len(), 1, "one line");
    assert_eq!(lines[0].runs[0].text, text);
    let clip = one
        .iter()
        .find(|i| matches!(i.shape, Shape::Block(_)))
        .map(|i| i.clip);
    assert!(
        clip.is_some_and(|c| c.left < 100.0 && c.right > 180.0),
        "{clip:?}"
    );
    let wrapped = drawn(false);
    assert!(blocks(&wrapped, 1).len() > 1, "wraps");
    let clip = wrapped
        .iter()
        .find(|i| matches!(i.shape, Shape::Block(_)))
        .map(|i| i.clip);
    assert!(
        clip.is_some_and(|c| c.left >= 100.0 && c.right <= 180.0),
        "{clip:?}"
    );
}

/// Measured in Browse mode of FileMaker Pro 26.0.1: a text object and a
/// field show every line that begins in the text box, cut at its bottom.
#[test]
fn the_last_line_is_cut_at_the_text_box() {
    use fmstore::layouts::OBJ_TEXT;
    let data = face();
    let tt = TrueType::parse(&data).unwrap_or_else(|| panic!("synthetic font"));
    let fonts = [tt];
    // Two lines, 15 points apart, 1 point inside the object.
    for (kind, high, shown, cut) in [
        (OBJ_TEXT, 30.0, 2, 29.0),
        (OBJ_TEXT, 20.0, 2, 19.0),
        (OBJ_TEXT, 16.0, 1, 15.0),
        (OBJ_FIELD, 30.0, 2, 29.0),
        (OBJ_FIELD, 20.0, 2, 19.0),
        (OBJ_FIELD, 16.0, 1, 15.0),
    ] {
        let o = obj(kind, 1, b(0.0, 0.0, 200.0, high));
        let items = render_layout(
            std::slice::from_ref(&o),
            &|_, _| Some("one\rtwo".to_string()),
            2,
            &|_| vec![],
            &fonts,
            &|_| RenderStyle {
                border: None,
                pad_left: 1.0,
                pad_top: 1.0,
                pad_right: 1.0,
                pad_bottom: 1.0,
                ..RenderStyle::basecraft(kind)
            },
        );
        assert_eq!(blocks(&items, 1).len(), shown, "kind {kind}, {high} points");
        let mut lines = items.iter().filter(|i| matches!(i.shape, Shape::Block(_)));
        assert!(
            lines.all(|i| i.clip.bottom == cut),
            "kind {kind}, {high} points"
        );
    }
}

/// Measured in FileMaker Pro 26.0.1 on a Mac: three lines of 12-point
/// Helvetica Neue (11 + 3 points) in a text box of 98 points. The room that
/// spacing adds is below a line, and the last line is at least as high as it
/// is single-spaced.
#[test]
fn a_line_known_from_filemaker() {
    let data = face();
    let tt = TrueType::parse(&data).unwrap_or_else(|| panic!("synthetic font"));
    let fonts = [tt];
    let o = obj(OBJ_FIELD, 1, b(0.0, 0.0, 200.0, 98.0));
    for (apart, middle, bottom) in [
        (14.0, 39.0, 67.0),
        (21.0, 28.5, 46.0),
        (28.0, 18.0, 25.0),
        (7.0, 46.0, 81.0),
    ] {
        for (valign, first) in [
            (VAlign::Top, 11.0),
            (VAlign::Middle, middle),
            (VAlign::Bottom, bottom),
        ] {
            let items = render_layout(
                std::slice::from_ref(&o),
                &|_, _| Some("1\r2\r3".to_string()),
                2,
                &|_| vec![],
                &fonts,
                &|_| RenderStyle {
                    border: None,
                    pad_left: 0.0,
                    pad_top: 0.0,
                    pad_right: 0.0,
                    pad_bottom: 0.0,
                    valign,
                    leading: apart / 12.0,
                    line: Some(fmstore::pdf::Line {
                        ascent: 11.0,
                        descent: 3.0,
                        gap: 0.0,
                    }),
                    ..RenderStyle::basecraft(OBJ_FIELD)
                },
            );
            let lines = blocks(&items, 1);
            assert_eq!(lines.len(), 3, "{apart} {valign:?}");
            for (i, line) in lines.into_iter().enumerate() {
                let want = first + i as f64 * apart;
                let is = baseline(line, &fonts);
                assert!((is - want).abs() < 1e-6, "{apart} {valign:?} {i}: {is}");
            }
        }
    }
}
