//! Button icons (`docs/FORMAT.md` §10, "Buttons"): a small SVG rasterizer
//! for the icons FileMaker stores as `SVG ` streams, and BaseCraft's own
//! icons for Button Setup.
//!
//! FileMaker tints an icon with the button's icon colour, so every filled
//! shape is drawn in one colour: `path`, `polygon`, `polyline`, `rect`,
//! `circle` and `ellipse`, with the nonzero or even-odd rule, scaled from
//! the `viewBox`. ponytail: strokes, transforms, gradients, `<use>` and
//! CSS are ignored; FileMaker's icons are filled shapes in a `viewBox`.

use eframe::egui::{self, Color32, Rect};

/// BaseCraft's own icons (drawn for BaseCraft, 24 × 24, `fm_fill` group
/// as FileMaker's icons have it so that FileMaker tints them too).
pub const ICONS: [(&str, &str); 10] = [
    ("plus", "M10 3h4v7h7v4h-7v7h-4v-7H3v-4h7z"),
    ("minus", "M3 10h18v4H3z"),
    (
        "close",
        "M5.6 3.5L12 9.9l6.4-6.4 2.1 2.1L14.1 12l6.4 6.4-2.1 2.1L12 14.1l-6.4 6.4-2.1-2.1L9.9 12 3.5 5.6z",
    ),
    ("check", "M3 12.5l2-2 4.5 4.5L19 5.5l2 2L9.5 19z"),
    (
        "left",
        "M10 4l1.8 1.8-4.9 4.9H21v2.6H6.9l4.9 4.9L10 20l-8-8z",
    ),
    (
        "right",
        "M14 4l-1.8 1.8 4.9 4.9H3v2.6h14.1l-4.9 4.9L14 20l8-8z",
    ),
    ("home", "M12 3L2 12h3v8h5v-5h4v5h5v-8h3z"),
    (
        "search",
        "M10 3a7 7 0 1 0 0 14a7 7 0 1 0 0-14zM10 5.5a4.5 4.5 0 1 1 0 9a4.5 4.5 0 1 1 0-9zM14.6 16.4l1.8-1.8 5.6 5.6-1.8 1.8z",
    ),
    (
        "star",
        "M12 2l2.9 6.6 7.1.7-5.4 4.7 1.6 7L12 17.3 5.8 21l1.6-7L2 9.3l7.1-.7z",
    ),
    ("trash", "M9 3h6v2h5v2H4V5h5zM6 8h12l-1 13H7z"),
];

/// The SVG file of one of [`ICONS`].
pub fn icon_svg(path: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<svg version=\"1.2\" \
         xmlns=\"http://www.w3.org/2000/svg\" x=\"0px\" y=\"0px\" width=\"24px\" \
         height=\"24px\" viewBox=\"0 0 24 24\">\n<g class=\"fm_fill\">\n\
         <path fill-rule=\"evenodd\" d=\"{path}\"/>\n</g>\n</svg>\n"
    )
}

type Pt = (f32, f32);

/// One filled shape: its closed outlines and the even-odd rule.
struct Shape {
    rings: Vec<Vec<Pt>>,
    even_odd: bool,
}

/// `name="value"` of an element's attribute text.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut at = 0;
    while let Some(i) = tag[at..].find(name) {
        let s = at + i;
        at = s + name.len();
        let before = tag[..s].chars().last();
        if before.is_some_and(|c| !c.is_whitespace()) {
            continue;
        }
        let rest = tag[at..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        let q = rest.chars().next()?;
        if q != '"' && q != '\'' {
            continue;
        }
        let end = rest[1..].find(q)?;
        return Some(&rest[1..1 + end]);
    }
    None
}

fn num(tag: &str, name: &str) -> f32 {
    attr(tag, name)
        .map(|v| v.trim_end_matches("px").trim())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0)
}

/// Numbers of a list (`points`, `viewBox`, path arguments).
fn numbers(s: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.') {
            let start = i;
            i += 1;
            let mut dot = c == b'.';
            while i < b.len() {
                let d = b[i];
                let exp = matches!(b[i - 1], b'e' | b'E');
                if d.is_ascii_digit()
                    || (d == b'.' && !dot)
                    || matches!(d, b'e' | b'E')
                    || (exp && matches!(d, b'-' | b'+'))
                {
                    dot |= d == b'.';
                    i += 1;
                } else {
                    break;
                }
            }
            if let Ok(v) = s[start..i].parse() {
                out.push(v);
            }
        } else {
            i += 1;
        }
    }
    out
}

fn cubic(out: &mut Vec<Pt>, p0: Pt, p1: Pt, p2: Pt, p3: Pt) {
    for k in 1..=12 {
        let t = k as f32 / 12.0;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push((
            a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
            a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
        ));
    }
}

/// An elliptical arc (SVG endpoint parameters) as points after `p0`.
#[allow(clippy::too_many_arguments)]
fn arc(out: &mut Vec<Pt>, p0: Pt, rx: f32, ry: f32, phi: f32, large: bool, sweep: bool, p: Pt) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || p0 == p {
        out.push(p);
        return;
    }
    let (s, c) = phi.to_radians().sin_cos();
    let (dx, dy) = ((p0.0 - p.0) / 2.0, (p0.1 - p.1) / 2.0);
    let (x1, y1) = (c * dx + s * dy, -s * dx + c * dy);
    let l = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if l > 1.0 {
        rx *= l.sqrt();
        ry *= l.sqrt();
    }
    let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = if den > 0.0 { (num / den).sqrt() } else { 0.0 };
    if large == sweep {
        k = -k;
    }
    let (cx1, cy1) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let (cx, cy) = (
        c * cx1 - s * cy1 + (p0.0 + p.0) / 2.0,
        s * cx1 + c * cy1 + (p0.1 + p.1) / 2.0,
    );
    let ang = |ux: f32, uy: f32| uy.atan2(ux);
    let t1 = ang((x1 - cx1) / rx, (y1 - cy1) / ry);
    let t2 = ang((-x1 - cx1) / rx, (-y1 - cy1) / ry);
    let mut dt = t2 - t1;
    let tau = std::f32::consts::TAU;
    if sweep && dt < 0.0 {
        dt += tau;
    } else if !sweep && dt > 0.0 {
        dt -= tau;
    }
    let n = ((dt.abs() / tau * 48.0).ceil() as usize).max(2);
    for i in 1..=n {
        let t = t1 + dt * i as f32 / n as f32;
        let (x, y) = (rx * t.cos(), ry * t.sin());
        out.push((c * x - s * y + cx, s * x + c * y + cy));
    }
}

/// The outlines of path data `d`.
fn path(d: &str) -> Vec<Vec<Pt>> {
    // Commands with their argument text.
    let mut cmds: Vec<(char, Vec<f32>)> = Vec::new();
    let mut start = None;
    for (i, ch) in d.char_indices() {
        if ch.is_ascii_alphabetic() && ch != 'e' && ch != 'E' {
            if let Some((c, s)) = start {
                cmds.push((c, numbers(&d[s..i])));
            }
            start = Some((ch, i + 1));
        }
    }
    if let Some((c, s)) = start {
        cmds.push((c, numbers(&d[s..])));
    }
    let mut rings = Vec::new();
    let mut ring: Vec<Pt> = Vec::new();
    let (mut cur, mut first) = ((0.0, 0.0), (0.0, 0.0));
    // Last control point, for S and T.
    let mut ctrl: Option<Pt> = None;
    let close = |ring: &mut Vec<Pt>, rings: &mut Vec<Vec<Pt>>| {
        if ring.len() > 2 {
            rings.push(std::mem::take(ring));
        } else {
            ring.clear();
        }
    };
    for (c, a) in cmds {
        let rel = c.is_ascii_lowercase();
        let off = |cur: Pt, x: f32, y: f32| if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
        let n = match c.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            _ => 0,
        };
        if n == 0 {
            close(&mut ring, &mut rings);
            cur = first;
            ctrl = None;
            continue;
        }
        for (k, g) in a.chunks_exact(n).enumerate() {
            let up = c.to_ascii_uppercase();
            match up {
                'M' if k == 0 => {
                    close(&mut ring, &mut rings);
                    cur = off(cur, g[0], g[1]);
                    first = cur;
                    ring.push(cur);
                    ctrl = None;
                    continue;
                }
                'M' | 'L' => cur = off(cur, g[0], g[1]),
                'H' => cur = (if rel { cur.0 + g[0] } else { g[0] }, cur.1),
                'V' => cur = (cur.0, if rel { cur.1 + g[0] } else { g[0] }),
                'C' | 'S' => {
                    let (p1, p2, p) = if up == 'C' {
                        (
                            off(cur, g[0], g[1]),
                            off(cur, g[2], g[3]),
                            off(cur, g[4], g[5]),
                        )
                    } else {
                        let p1 = ctrl.map_or(cur, |q| (2.0 * cur.0 - q.0, 2.0 * cur.1 - q.1));
                        (p1, off(cur, g[0], g[1]), off(cur, g[2], g[3]))
                    };
                    cubic(&mut ring, cur, p1, p2, p);
                    ctrl = Some(p2);
                    cur = p;
                    continue;
                }
                'Q' | 'T' => {
                    let (q, p) = if up == 'Q' {
                        (off(cur, g[0], g[1]), off(cur, g[2], g[3]))
                    } else {
                        let q = ctrl.map_or(cur, |q| (2.0 * cur.0 - q.0, 2.0 * cur.1 - q.1));
                        (q, off(cur, g[0], g[1]))
                    };
                    let c1 = (
                        cur.0 + 2.0 / 3.0 * (q.0 - cur.0),
                        cur.1 + 2.0 / 3.0 * (q.1 - cur.1),
                    );
                    let c2 = (p.0 + 2.0 / 3.0 * (q.0 - p.0), p.1 + 2.0 / 3.0 * (q.1 - p.1));
                    cubic(&mut ring, cur, c1, c2, p);
                    ctrl = Some(q);
                    cur = p;
                    continue;
                }
                'A' => {
                    let p = off(cur, g[5], g[6]);
                    arc(
                        &mut ring,
                        cur,
                        g[0],
                        g[1],
                        g[2],
                        g[3] != 0.0,
                        g[4] != 0.0,
                        p,
                    );
                    cur = p;
                    ctrl = None;
                    continue;
                }
                _ => {}
            }
            ring.push(cur);
            ctrl = None;
        }
    }
    close(&mut ring, &mut rings);
    rings
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Pt> {
    (0..48)
        .map(|i| {
            let t = i as f32 / 48.0 * std::f32::consts::TAU;
            (cx + rx * t.cos(), cy + ry * t.sin())
        })
        .collect()
}

/// The viewBox (x, y, width, height) and the filled shapes of an SVG file.
fn parse(svg: &str) -> Option<([f32; 4], Vec<Shape>)> {
    let mut view = None;
    let mut shapes = Vec::new();
    let mut rest = svg;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let end = rest.find('>')?;
        let tag = &rest[..end];
        rest = &rest[end..];
        let name: String = tag
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == ':')
            .collect();
        let name = name.rsplit(':').next().unwrap_or_default().to_string();
        if name == "svg" {
            let v = attr(tag, "viewBox").map(numbers).unwrap_or_default();
            view = Some(match v.as_slice() {
                [x, y, w, h, ..] => [*x, *y, *w, *h],
                _ => [0.0, 0.0, num(tag, "width"), num(tag, "height")],
            });
            continue;
        }
        if attr(tag, "fill") == Some("none") {
            continue;
        }
        let rings = match name.as_str() {
            "path" => attr(tag, "d").map(path).unwrap_or_default(),
            "polygon" | "polyline" => {
                let v = attr(tag, "points").map(numbers).unwrap_or_default();
                vec![v.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])).collect()]
            }
            "rect" => {
                let (x, y, w, h) = (
                    num(tag, "x"),
                    num(tag, "y"),
                    num(tag, "width"),
                    num(tag, "height"),
                );
                vec![vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)]]
            }
            "circle" => {
                let r = num(tag, "r");
                vec![ellipse(num(tag, "cx"), num(tag, "cy"), r, r)]
            }
            "ellipse" => vec![ellipse(
                num(tag, "cx"),
                num(tag, "cy"),
                num(tag, "rx"),
                num(tag, "ry"),
            )],
            _ => continue,
        };
        shapes.push(Shape {
            rings,
            even_odd: attr(tag, "fill-rule") == Some("evenodd"),
        });
    }
    let v = view?;
    (v[2] > 0.0 && v[3] > 0.0).then_some((v, shapes))
}

/// Supersampling per pixel side.
const SS: usize = 4;

/// Coverage (0–255) of an SVG file drawn into `w` × `h` pixels, centred
/// and scaled to fit (`xMidYMid meet`); `None` when it does not parse.
pub fn coverage(svg: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    let (v, shapes) = parse(std::str::from_utf8(svg).ok()?)?;
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let scale = (w as f32 / v[2]).min(h as f32 / v[3]);
    let (ox, oy) = (
        (w as f32 - v[2] * scale) / 2.0,
        (h as f32 - v[3] * scale) / 2.0,
    );
    let (sw, sh) = (w * SS, h * SS);
    let mut hits = vec![0u16; w * h];
    for s in &shapes {
        // Edges in supersampled pixels: (x0, y0, x1, y1, direction).
        let mut edges = Vec::new();
        for r in &s.rings {
            let pts: Vec<Pt> = r
                .iter()
                .map(|p| {
                    (
                        ((p.0 - v[0]) * scale + ox) * SS as f32,
                        ((p.1 - v[1]) * scale + oy) * SS as f32,
                    )
                })
                .collect();
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                if a.1 != b.1 {
                    edges.push((a, b));
                }
            }
        }
        let mut xs: Vec<(f32, i32)> = Vec::new();
        for y in 0..sh {
            let fy = y as f32 + 0.5;
            xs.clear();
            for (a, b) in &edges {
                let (lo, hi, dir) = if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) };
                if fy >= lo.1 && fy < hi.1 {
                    xs.push((lo.0 + (fy - lo.1) / (hi.1 - lo.1) * (hi.0 - lo.0), dir));
                }
            }
            xs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut wind = 0;
            for i in 0..xs.len() {
                wind += xs[i].1;
                let inside = if s.even_odd {
                    (i + 1) % 2 == 1
                } else {
                    wind != 0
                };
                if !inside || i + 1 >= xs.len() {
                    continue;
                }
                let from = (xs[i].0 - 0.5).ceil().max(0.0) as usize;
                let to = ((xs[i + 1].0 - 0.5).ceil().max(0.0) as usize).min(sw);
                for x in from..to {
                    hits[(y / SS) * w + x / SS] += 1;
                }
            }
        }
    }
    let full = (SS * SS) as u16;
    Some(
        hits.iter()
            .map(|n| ((*n).min(full) as u32 * 255 / full as u32) as u8)
            .collect(),
    )
}

/// Draws icon `svg` in `r` in `color` (a texture per content, size and
/// colour, made once).
pub fn paint(ctx: &egui::Context, painter: &egui::Painter, r: Rect, svg: &[u8], color: Color32) {
    let ppp = ctx.pixels_per_point();
    let (w, h) = (
        (r.width() * ppp).round() as usize,
        (r.height() * ppp).round() as usize,
    );
    let id = egui::Id::NULL.with(("basecraft-icon", svg, w, h, color));
    let tex = match ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        Some(t) => t,
        None => {
            let t = coverage(svg, w, h).map(|a| {
                let px: Vec<Color32> = a
                    .iter()
                    .map(|a| Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), *a))
                    .collect();
                let img = egui::ColorImage::new([w, h], px);
                ctx.load_texture("icon", img, egui::TextureOptions::LINEAR)
            });
            ctx.data_mut(|d| d.insert_temp(id, t.clone()));
            t
        }
    };
    if let Some(t) = tex {
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(t.id(), r, uv, Color32::WHITE);
    }
}

/// Icon and label rectangles of a button `r` whose icon is `size` points
/// (already scaled) at `position` ([`fmp12::layouts::icon_position`]).
pub fn layout(r: Rect, size: f32, position: u32) -> (Rect, Rect) {
    use fmp12::layouts::icon_position as p;
    let size = size.min(r.width()).min(r.height()).max(1.0);
    let pad = 4.0;
    let sq = |c: egui::Pos2| Rect::from_center_size(c, egui::vec2(size, size));
    match position {
        p::LEFT => (
            sq(egui::pos2(r.left() + pad + size / 2.0, r.center().y)),
            Rect::from_min_max(egui::pos2(r.left() + size + pad, r.top()), r.max),
        ),
        p::RIGHT => (
            sq(egui::pos2(r.right() - pad - size / 2.0, r.center().y)),
            Rect::from_min_max(r.min, egui::pos2(r.right() - size - pad, r.bottom())),
        ),
        p::TOP => (
            sq(egui::pos2(r.center().x, r.top() + pad + size / 2.0)),
            Rect::from_min_max(egui::pos2(r.left(), r.top() + size + pad), r.max),
        ),
        p::BOTTOM => (
            sq(egui::pos2(r.center().x, r.bottom() - pad - size / 2.0)),
            Rect::from_min_max(r.min, egui::pos2(r.right(), r.bottom() - size - pad)),
        ),
        _ => (sq(r.center()), r),
    }
}

/// Layout picture stores by id: the file's, then pictures added in
/// Layout mode and not saved yet.
pub type Pictures<'a> = [&'a std::collections::BTreeMap<u32, fmp12::containers::Stored>];

/// The icon of button `o` to draw: its settings and SVG data; `None` for a
/// label only.
pub fn button_icon<'a>(
    o: &fmp12::layouts::LayoutObject,
    pictures: &Pictures<'a>,
) -> Option<(fmp12::layouts::Icon, &'a [u8])> {
    let i = o
        .icon
        .filter(|i| i.position != fmp12::layouts::icon_position::LABEL_ONLY)?;
    let svg = pictures
        .iter()
        .find_map(|p| p.get(&i.picture))?
        .streams
        .get(b"SVG ")?;
    Some((i, svg))
}

/// Draws button `o` in `r`: its icon, then `label` in the rest (none for
/// an icon-only button). `scale` = screen points per layout point.
#[allow(clippy::too_many_arguments)]
pub fn paint_button(
    ctx: &egui::Context,
    painter: &egui::Painter,
    lk: &crate::look::Look,
    o: &fmp12::layouts::LayoutObject,
    pictures: &Pictures<'_>,
    r: Rect,
    scale: f32,
    label: &str,
) {
    let Some((i, svg)) = button_icon(o, pictures) else {
        lk.paint_text(painter, r, label);
        return;
    };
    let (ir, lr) = layout(r, i.size as f32 * scale, i.position);
    paint(ctx, painter, ir, svg, lk.color);
    if i.position != fmp12::layouts::icon_position::ICON_ONLY {
        lk.paint_text(painter, lr, label);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn icons_fill_their_shapes() {
        // "minus": a bar across the middle, nothing above it.
        let a = coverage(icon_svg(ICONS[1].1).as_bytes(), 24, 24).unwrap();
        assert_eq!(a[12 * 24 + 12], 255);
        assert_eq!(a[5 * 24 + 12], 0);
        // "search": the ring is filled, its hole (even-odd) is not.
        let a = coverage(icon_svg(ICONS[7].1).as_bytes(), 24, 24).unwrap();
        assert_eq!(a[10 * 24 + 10], 0);
        assert!(a[4 * 24 + 10] > 128);
        // Every icon parses and draws something.
        for (n, d) in ICONS {
            let a = coverage(icon_svg(d).as_bytes(), 16, 16).unwrap();
            assert!(a.iter().any(|x| *x > 200), "{n}");
        }
        // A polygon, no viewBox: width and height in px.
        let svg =
            br#"<svg width="10px" height="10px"><polygon points="0,0 10,0 10,10 0,10"/></svg>"#;
        assert!(coverage(svg, 10, 10).unwrap().iter().all(|x| *x == 255));
        assert!(coverage(b"not svg", 4, 4).is_none());
    }
}
