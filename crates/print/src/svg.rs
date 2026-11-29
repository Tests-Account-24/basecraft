//! Button icons (`docs/FORMAT.md` §10, "Buttons"): a small SVG reader for
//! the icons FileMaker stores as `SVG ` streams, turning them into filled
//! outlines (drawn as vector paths in PDF, rasterized by [`coverage`] for
//! the screen), and BaseCraft's own icons for Button Setup.
//!
//! FileMaker tints an icon with the button's icon colour, so every shape
//! is drawn in one colour: `path`, `polygon`, `polyline`, `line`, `rect`,
//! `circle` and `ellipse`, filled (nonzero or even-odd) and stroked
//! (`stroke-width`, butt/round/square caps, miter/round/bevel joins), with
//! `transform` (translate, scale, rotate, skewX/Y, matrix), attributes
//! inherited from `<g>`, and `style="fill:…;stroke:…"` declarations, scaled
//! from the `viewBox`. ponytail: gradients, `<use>`, clip paths, dashes,
//! stylesheets and rounded `rect` corners are ignored; FileMaker's icons
//! are filled shapes in a `viewBox`.

use std::collections::BTreeMap;

use fmp12::containers::Stored;
use fmp12::layouts::{Icon, LayoutObject, icon_position};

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

pub type Pt = (f32, f32);

/// One filled shape: its closed outlines and the even-odd rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub rings: Vec<Vec<Pt>>,
    pub even_odd: bool,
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

fn length(v: &str) -> Option<f32> {
    v.trim().trim_end_matches("px").trim().parse().ok()
}

fn num(tag: &str, name: &str) -> f32 {
    attr(tag, name).and_then(length).unwrap_or(0.0)
}

/// Numbers of a list (`points`, `viewBox`, path and transform arguments).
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

/// A subpath: its points and whether it was closed (`Z`).
type Sub = (Vec<Pt>, bool);

/// The subpaths of path data `d`.
fn path(d: &str) -> Vec<Sub> {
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
    let mut subs = Vec::new();
    let mut ring: Vec<Pt> = Vec::new();
    let (mut cur, mut first) = ((0.0, 0.0), (0.0, 0.0));
    // Last control point, for S and T.
    let mut ctrl: Option<Pt> = None;
    let close = |ring: &mut Vec<Pt>, subs: &mut Vec<Sub>, closed: bool| {
        if ring.len() > 1 {
            subs.push((std::mem::take(ring), closed));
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
            close(&mut ring, &mut subs, true);
            cur = first;
            ctrl = None;
            continue;
        }
        for (k, g) in a.chunks_exact(n).enumerate() {
            let up = c.to_ascii_uppercase();
            match up {
                'M' if k == 0 => {
                    close(&mut ring, &mut subs, false);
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
                    if ring.is_empty() {
                        ring.push(cur);
                    }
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
                    if ring.is_empty() {
                        ring.push(cur);
                    }
                    cubic(&mut ring, cur, c1, c2, p);
                    ctrl = Some(q);
                    cur = p;
                    continue;
                }
                'A' => {
                    let p = off(cur, g[5], g[6]);
                    if ring.is_empty() {
                        ring.push(cur);
                    }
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
            if ring.is_empty() {
                // A line after Z starts at the subpath's first point.
                ring.push(first);
            }
            ring.push(cur);
            ctrl = None;
        }
    }
    close(&mut ring, &mut subs, false);
    subs
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Pt> {
    (0..48)
        .map(|i| {
            let t = i as f32 / 48.0 * std::f32::consts::TAU;
            (cx + rx * t.cos(), cy + ry * t.sin())
        })
        .collect()
}

/// 2-D affine matrix `[a b c d e f]`: (x, y) → (a x + c y + e, b x + d y + f).
type Matrix = [f32; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m` after `n` (n applies first).
fn mul(m: &Matrix, n: &Matrix) -> Matrix {
    [
        m[0] * n[0] + m[2] * n[1],
        m[1] * n[0] + m[3] * n[1],
        m[0] * n[2] + m[2] * n[3],
        m[1] * n[2] + m[3] * n[3],
        m[0] * n[4] + m[2] * n[5] + m[4],
        m[1] * n[4] + m[3] * n[5] + m[5],
    ]
}

fn apply(m: &Matrix, p: Pt) -> Pt {
    (
        m[0] * p.0 + m[2] * p.1 + m[4],
        m[1] * p.0 + m[3] * p.1 + m[5],
    )
}

/// A `transform` attribute: its functions composed left to right.
fn transform(s: &str) -> Matrix {
    let mut m = IDENTITY;
    let mut rest = s;
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim_matches(|c: char| c.is_whitespace() || c == ',');
        let Some(close) = rest[open..].find(')') else {
            break;
        };
        let a = numbers(&rest[open + 1..open + close]);
        rest = &rest[open + close + 1..];
        let g = |i: usize, d: f32| a.get(i).copied().unwrap_or(d);
        let t = match name {
            "matrix" if a.len() >= 6 => [a[0], a[1], a[2], a[3], a[4], a[5]],
            "translate" => [1.0, 0.0, 0.0, 1.0, g(0, 0.0), g(1, 0.0)],
            "scale" => [g(0, 1.0), 0.0, 0.0, g(1, g(0, 1.0)), 0.0, 0.0],
            "rotate" => {
                let (s, c) = g(0, 0.0).to_radians().sin_cos();
                let (cx, cy) = (g(1, 0.0), g(2, 0.0));
                let r = [c, s, -s, c, 0.0, 0.0];
                let to = [1.0, 0.0, 0.0, 1.0, cx, cy];
                let back = [1.0, 0.0, 0.0, 1.0, -cx, -cy];
                mul(&mul(&to, &r), &back)
            }
            "skewX" => [1.0, 0.0, g(0, 0.0).to_radians().tan(), 1.0, 0.0, 0.0],
            "skewY" => [1.0, g(0, 0.0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            _ => IDENTITY,
        };
        m = mul(&m, &t);
    }
    m
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cap {
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Join {
    Miter,
    Round,
    Bevel,
}

/// Painting properties, inherited from `<g>` elements.
#[derive(Debug, Clone)]
struct Paint {
    fill: bool,
    even_odd: bool,
    stroke: bool,
    width: f32,
    cap: Cap,
    join: Join,
    hidden: bool,
    m: Matrix,
}

impl Default for Paint {
    fn default() -> Self {
        Paint {
            fill: true,
            even_odd: false,
            stroke: false,
            width: 1.0,
            cap: Cap::Butt,
            join: Join::Miter,
            hidden: false,
            m: IDENTITY,
        }
    }
}

impl Paint {
    /// One presentation property (attribute or `style` declaration).
    fn set(&mut self, name: &str, v: &str) {
        let v = v.trim();
        match name.trim() {
            "fill" => self.fill = v != "none",
            "fill-rule" => self.even_odd = v == "evenodd",
            "stroke" => self.stroke = v != "none",
            "stroke-width" => self.width = length(v).unwrap_or(self.width),
            "stroke-linecap" => {
                self.cap = match v {
                    "round" => Cap::Round,
                    "square" => Cap::Square,
                    _ => Cap::Butt,
                }
            }
            "stroke-linejoin" => {
                self.join = match v {
                    "round" => Join::Round,
                    "bevel" => Join::Bevel,
                    _ => Join::Miter,
                }
            }
            "display" => self.hidden = v == "none",
            "visibility" => self.hidden = v == "hidden",
            _ => {}
        }
    }

    /// The element's own properties over its parent's: attributes, then
    /// `style` declarations (which win), and its `transform`.
    fn child(&self, tag: &str) -> Paint {
        let mut p = self.clone();
        for name in [
            "fill",
            "fill-rule",
            "stroke",
            "stroke-width",
            "stroke-linecap",
            "stroke-linejoin",
            "display",
            "visibility",
        ] {
            if let Some(v) = attr(tag, name) {
                p.set(name, v);
            }
        }
        for decl in attr(tag, "style").unwrap_or_default().split(';') {
            if let Some((k, v)) = decl.split_once(':') {
                p.set(k, v);
            }
        }
        if let Some(t) = attr(tag, "transform") {
            p.m = mul(&self.m, &transform(t));
        }
        p
    }
}

fn area(r: &[Pt]) -> f32 {
    (0..r.len())
        .map(|i| {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum()
}

/// `r` turned so that every stroke piece winds the same way (their union
/// is filled by the nonzero rule).
fn oriented(mut r: Vec<Pt>) -> Vec<Pt> {
    if area(&r) < 0.0 {
        r.reverse();
    }
    r
}

/// The outline of a stroke `w` wide along `pts` (already transformed): one
/// quadrilateral per segment, plus joins and caps, all wound alike.
fn stroke(pts: &[Pt], closed: bool, w: f32, cap: Cap, join: Join) -> Vec<Vec<Pt>> {
    let mut p: Vec<Pt> = Vec::with_capacity(pts.len());
    for q in pts {
        if p.last() != Some(q) {
            p.push(*q);
        }
    }
    if closed && p.len() > 2 && p.first() == p.last() {
        p.pop();
    }
    let hw = w / 2.0;
    let mut out = Vec::new();
    if hw <= 0.0 || p.is_empty() {
        return out;
    }
    let round = |c: Pt| ellipse(c.0, c.1, hw, hw);
    if p.len() == 1 {
        if cap == Cap::Round {
            out.push(oriented(round(p[0])));
        }
        return out;
    }
    let n = p.len();
    let segs = if closed { n } else { n - 1 };
    // Direction and left normal of each segment.
    let dir = |i: usize| {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = (dx * dx + dy * dy).sqrt().max(f32::EPSILON);
        ((dx / l, dy / l), (-dy / l, dx / l))
    };
    for i in 0..segs {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let (_, nv) = dir(i);
        let o = (nv.0 * hw, nv.1 * hw);
        out.push(oriented(vec![
            (a.0 + o.0, a.1 + o.1),
            (b.0 + o.0, b.1 + o.1),
            (b.0 - o.0, b.1 - o.1),
            (a.0 - o.0, a.1 - o.1),
        ]));
    }
    // Joins at the vertices between two segments.
    let joints: Vec<usize> = if closed {
        (0..n).collect()
    } else {
        (1..n - 1).collect()
    };
    for v in joints {
        let (d1, n1) = dir((v + segs - 1) % segs);
        let (d2, n2) = dir(v % segs);
        let c = p[v];
        let cross = d1.0 * d2.1 - d1.1 * d2.0;
        if join == Join::Round {
            out.push(oriented(round(c)));
            continue;
        }
        // The outer side of the turn.
        let s = if cross > 0.0 { -1.0 } else { 1.0 };
        let a = (c.0 + s * n1.0 * hw, c.1 + s * n1.1 * hw);
        let b = (c.0 + s * n2.0 * hw, c.1 + s * n2.1 * hw);
        let (mx, my) = (n1.0 + n2.0, n1.1 + n2.1);
        let ml = (mx * mx + my * my).sqrt();
        let cos = if ml > 0.0 {
            (n1.0 * mx + n1.1 * my) / ml
        } else {
            0.0
        };
        // Miter limit 4 (SVG's default), else a bevel.
        if join == Join::Miter && cos > 0.25 {
            // The tip lies on the bisector, hw / cos from the vertex.
            let k = s * hw / cos / ml;
            out.push(oriented(vec![a, (c.0 + mx * k, c.1 + my * k), b, c]));
        } else if cross.abs() > f32::EPSILON {
            out.push(oriented(vec![a, b, c]));
        }
    }
    if !closed {
        for (end, (d, nv), sign) in [(p[0], dir(0), -1.0), (p[n - 1], dir(n - 2), 1.0)] {
            match cap {
                Cap::Butt => {}
                Cap::Round => out.push(oriented(round(end))),
                Cap::Square => {
                    let o = (nv.0 * hw, nv.1 * hw);
                    let e = (end.0 + sign * d.0 * hw, end.1 + sign * d.1 * hw);
                    out.push(oriented(vec![
                        (end.0 + o.0, end.1 + o.1),
                        (e.0 + o.0, e.1 + o.1),
                        (e.0 - o.0, e.1 - o.1),
                        (end.0 - o.0, end.1 - o.1),
                    ]));
                }
            }
        }
    }
    out
}

/// Elements whose content is not drawn.
const SKIPPED: [&str; 10] = [
    "defs",
    "clipPath",
    "mask",
    "symbol",
    "pattern",
    "linearGradient",
    "radialGradient",
    "marker",
    "style",
    "metadata",
];

/// The viewBox (x, y, width, height) and the shapes of an SVG file, in
/// its user space.
fn parse(svg: &str) -> Option<([f32; 4], Vec<Shape>)> {
    let mut view = None;
    let mut shapes = Vec::new();
    let mut stack: Vec<Paint> = vec![Paint::default()];
    let mut skip = 0usize;
    let mut rest = svg;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        if let Some(r) = rest.strip_prefix("!--") {
            rest = r.find("-->").map_or("", |e| &r[e + 3..]);
            continue;
        }
        let end = rest.find('>')?;
        let tag = &rest[..end];
        rest = &rest[end..];
        let closing = tag.starts_with('/');
        let empty = tag.ends_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == ':')
            .collect();
        let name = name.rsplit(':').next().unwrap_or_default().to_string();
        if closing {
            if skip > 0 {
                if SKIPPED.contains(&name.as_str()) {
                    skip -= 1;
                }
            } else if name == "g" && stack.len() > 1 {
                stack.pop();
            }
            continue;
        }
        if skip > 0 || name.is_empty() {
            if skip > 0 && !empty && SKIPPED.contains(&name.as_str()) {
                skip += 1;
            }
            continue;
        }
        if SKIPPED.contains(&name.as_str()) {
            if !empty {
                skip = 1;
            }
            continue;
        }
        let parent = stack.last().cloned().unwrap_or_default();
        if name == "svg" {
            if view.is_none() {
                let v = attr(tag, "viewBox").map(numbers).unwrap_or_default();
                view = Some(match v.as_slice() {
                    [x, y, w, h, ..] => [*x, *y, *w, *h],
                    _ => [0.0, 0.0, num(tag, "width"), num(tag, "height")],
                });
            }
            continue;
        }
        let p = parent.child(tag);
        if name == "g" {
            if !empty {
                stack.push(p);
            }
            continue;
        }
        if p.hidden {
            continue;
        }
        let subs: Vec<Sub> = match name.as_str() {
            "path" => attr(tag, "d").map(path).unwrap_or_default(),
            "polygon" | "polyline" => {
                let v = attr(tag, "points").map(numbers).unwrap_or_default();
                let pts = v.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])).collect();
                vec![(pts, name == "polygon")]
            }
            "line" => vec![(
                vec![
                    (num(tag, "x1"), num(tag, "y1")),
                    (num(tag, "x2"), num(tag, "y2")),
                ],
                false,
            )],
            "rect" => {
                let (x, y, w, h) = (
                    num(tag, "x"),
                    num(tag, "y"),
                    num(tag, "width"),
                    num(tag, "height"),
                );
                vec![(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true)]
            }
            "circle" => {
                let r = num(tag, "r");
                vec![(ellipse(num(tag, "cx"), num(tag, "cy"), r, r), true)]
            }
            "ellipse" => vec![(
                ellipse(
                    num(tag, "cx"),
                    num(tag, "cy"),
                    num(tag, "rx"),
                    num(tag, "ry"),
                ),
                true,
            )],
            _ => continue,
        };
        let subs: Vec<Sub> = subs
            .into_iter()
            .map(|(r, c)| (r.into_iter().map(|q| apply(&p.m, q)).collect(), c))
            .collect();
        if p.fill && name != "line" {
            let rings: Vec<Vec<Pt>> = subs
                .iter()
                .filter(|s| s.0.len() > 2)
                .map(|s| s.0.clone())
                .collect();
            if !rings.is_empty() {
                shapes.push(Shape {
                    rings,
                    even_odd: p.even_odd,
                });
            }
        }
        if p.stroke {
            // A stroke scales with the transform (its mean scale).
            let det = (p.m[0] * p.m[3] - p.m[1] * p.m[2]).abs().sqrt();
            let rings: Vec<Vec<Pt>> = subs
                .iter()
                .flat_map(|s| stroke(&s.0, s.1, p.width * det, p.cap, p.join))
                .collect();
            if !rings.is_empty() {
                shapes.push(Shape {
                    rings,
                    even_odd: false,
                });
            }
        }
    }
    let v = view?;
    (v[2] > 0.0 && v[3] > 0.0).then_some((v, shapes))
}

/// The shapes of an SVG file fitted into `r` = (x, y, width, height),
/// centred and scaled to fit (`xMidYMid meet`); `None` when it does not
/// parse.
pub fn shapes(svg: &[u8], r: (f32, f32, f32, f32)) -> Option<Vec<Shape>> {
    let (v, mut shapes) = parse(std::str::from_utf8(svg).ok()?)?;
    let scale = (r.2 / v[2]).min(r.3 / v[3]);
    let (ox, oy) = (
        r.0 + (r.2 - v[2] * scale) / 2.0,
        r.1 + (r.3 - v[3] * scale) / 2.0,
    );
    for s in &mut shapes {
        for ring in &mut s.rings {
            for p in ring.iter_mut() {
                *p = ((p.0 - v[0]) * scale + ox, (p.1 - v[1]) * scale + oy);
            }
        }
    }
    Some(shapes)
}

/// Supersampling per pixel side.
const SS: usize = 4;

/// Coverage (0–255) of an SVG file drawn into `w` × `h` pixels, centred
/// and scaled to fit; `None` when it does not parse.
pub fn coverage(svg: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let (sw, sh) = (w * SS, h * SS);
    let shapes = shapes(svg, (0.0, 0.0, sw as f32, sh as f32))?;
    let mut hits = vec![0u16; w * h];
    let mut row = vec![false; sw];
    for s in &shapes {
        let mut edges = Vec::new();
        for r in &s.rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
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
            if xs.is_empty() {
                continue;
            }
            xs.sort_by(|a, b| a.0.total_cmp(&b.0));
            row.fill(false);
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
                let from = ((xs[i].0 - 0.5).ceil().max(0.0) as usize).min(sw);
                let to = ((xs[i + 1].0 - 0.5).ceil().max(0.0) as usize).min(sw);
                row[from..to.max(from)].fill(true);
            }
            // Each sample counts once per shape (overlapping spans of the
            // same shape do not add up).
            for (x, on) in row.iter().enumerate() {
                if *on {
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

/// Icon and label rectangles (x, y, width, height) of a button `r` whose
/// icon is `size` points (already scaled) at `position` ([`icon_position`]).
pub fn layout(r: (f32, f32, f32, f32), size: f32, position: u32) -> ([f32; 4], [f32; 4]) {
    let (x, y, w, h) = r;
    let size = size.min(w).min(h).max(1.0);
    let pad = 4.0;
    let sq = |cx: f32, cy: f32| [cx - size / 2.0, cy - size / 2.0, size, size];
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    match position {
        icon_position::LEFT => (
            sq(x + pad + size / 2.0, cy),
            [x + size + pad, y, (w - size - pad).max(0.0), h],
        ),
        icon_position::RIGHT => (
            sq(x + w - pad - size / 2.0, cy),
            [x, y, (w - size - pad).max(0.0), h],
        ),
        icon_position::TOP => (
            sq(cx, y + pad + size / 2.0),
            [x, y + size + pad, w, (h - size - pad).max(0.0)],
        ),
        icon_position::BOTTOM => (
            sq(cx, y + h - pad - size / 2.0),
            [x, y, w, (h - size - pad).max(0.0)],
        ),
        _ => (sq(cx, cy), [x, y, w, h]),
    }
}

/// Layout picture stores by id: the file's, then pictures added in
/// Layout mode and not saved yet.
pub type Pictures<'a> = [&'a BTreeMap<u32, Stored>];

/// The icon of button or popover button `o` to draw: its settings and SVG
/// data; `None` for a label only.
pub fn button_icon<'a>(o: &LayoutObject, pictures: &Pictures<'a>) -> Option<(Icon, &'a [u8])> {
    let i = o.icon.filter(|i| i.position != icon_position::LABEL_ONLY)?;
    let svg = pictures
        .iter()
        .find_map(|p| p.get(&i.picture))?
        .streams
        .get(b"SVG ")?;
    Some((i, svg))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn at(a: &[u8], w: usize, x: usize, y: usize) -> u8 {
        a[y * w + x]
    }

    #[test]
    fn icons_fill_their_shapes() {
        // "minus": a bar across the middle, nothing above it.
        let a = coverage(icon_svg(ICONS[1].1).as_bytes(), 24, 24).unwrap();
        assert_eq!(at(&a, 24, 12, 12), 255);
        assert_eq!(at(&a, 24, 12, 5), 0);
        // "search": the ring is filled, its hole (even-odd) is not.
        let a = coverage(icon_svg(ICONS[7].1).as_bytes(), 24, 24).unwrap();
        assert_eq!(at(&a, 24, 10, 10), 0);
        assert!(at(&a, 24, 10, 4) > 128);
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

    #[test]
    fn strokes_caps_and_joins() {
        // A 2-unit line across the middle, butt caps: the ends stay empty.
        let svg = br#"<svg viewBox="0 0 20 20"><line x1="4" y1="10" x2="16" y2="10" stroke="black" stroke-width="2"/></svg>"#;
        let a = coverage(svg, 20, 20).unwrap();
        assert_eq!(at(&a, 20, 10, 9), 255);
        assert_eq!(at(&a, 20, 10, 12), 0);
        assert_eq!(at(&a, 20, 2, 9), 0);
        // Square caps reach half the width past the ends.
        let sq = br#"<svg viewBox="0 0 20 20"><line x1="4" y1="10" x2="16" y2="10" style="stroke:#000;stroke-width:4;stroke-linecap:square"/></svg>"#;
        let a = coverage(sq, 20, 20).unwrap();
        assert_eq!(at(&a, 20, 2, 10), 255);
        assert_eq!(at(&a, 20, 0, 10), 0);
        // An open polyline with fill none: only the stroke, its corner
        // mitred (the miter tip fills the outer corner).
        let pl = br#"<svg viewBox="0 0 20 20"><polyline points="4,16 4,4 16,4" fill="none" stroke="red" stroke-width="4"/></svg>"#;
        let a = coverage(pl, 20, 20).unwrap();
        assert_eq!(at(&a, 20, 2, 2), 255);
        assert_eq!(at(&a, 20, 10, 10), 0);
        // A bevel join leaves the outer corner empty, a round one fills it
        // in part.
        let bevel = br#"<svg viewBox="0 0 20 20"><polyline points="4,16 4,4 16,4" fill="none" stroke="red" stroke-width="4" stroke-linejoin="bevel"/></svg>"#;
        assert_eq!(at(&coverage(bevel, 20, 20).unwrap(), 20, 2, 2), 0);
        // A circle's stroke is a ring.
        let ring = br##"<svg viewBox="0 0 20 20"><circle cx="10" cy="10" r="7" fill="none" stroke="#000" stroke-width="2"/></svg>"##;
        let a = coverage(ring, 20, 20).unwrap();
        assert_eq!(at(&a, 20, 10, 10), 0);
        assert!(at(&a, 20, 10, 3) > 128);
    }

    #[test]
    fn transforms_groups_and_styles() {
        // A 4 × 4 square moved by the group's translate, scaled by its own.
        let svg = br#"<svg viewBox="0 0 20 20"><g transform="translate(10 0)"><rect width="2" height="2" transform="scale(2)"/></g><rect x="0" y="16" width="4" height="4" style="fill:none"/></svg>"#;
        let a = coverage(svg, 20, 20).unwrap();
        assert_eq!(at(&a, 20, 11, 1), 255);
        assert_eq!(at(&a, 20, 15, 1), 0);
        assert_eq!(at(&a, 20, 1, 1), 0);
        // style="fill:none" wins over nothing; the group's fill="none" is
        // inherited and a child's stroke draws.
        assert_eq!(at(&a, 20, 1, 17), 0);
        let g = br##"<svg viewBox="0 0 20 20"><g fill="none" stroke="#000" stroke-width="2"><rect x="4" y="4" width="12" height="12"/></g></svg>"##;
        let a = coverage(g, 20, 20).unwrap();
        assert_eq!(at(&a, 20, 10, 10), 0);
        assert_eq!(at(&a, 20, 10, 4), 255);
        // rotate(90) about the centre turns a top bar into a right bar;
        // matrix() does the same.
        for t in ["rotate(90 10 10)", "matrix(0 1 -1 0 20 0)"] {
            let svg = format!(
                r#"<svg viewBox="0 0 20 20"><rect x="0" y="0" width="20" height="4" transform="{t}"/></svg>"#
            );
            let a = coverage(svg.as_bytes(), 20, 20).unwrap();
            assert_eq!(at(&a, 20, 18, 10), 255, "{t}");
            assert_eq!(at(&a, 20, 10, 1), 0, "{t}");
        }
        // Shapes in <defs> are not drawn; comments are skipped.
        let d = br#"<svg viewBox="0 0 4 4"><!-- <rect width="4" height="4"/> --><defs><rect width="4" height="4"/></defs></svg>"#;
        assert!(coverage(d, 4, 4).unwrap().iter().all(|x| *x == 0));
    }

    #[test]
    fn layout_puts_the_label_beside_the_icon() {
        let (i, l) = layout((0.0, 0.0, 100.0, 20.0), 16.0, icon_position::LEFT);
        assert_eq!(i, [4.0, 2.0, 16.0, 16.0]);
        assert_eq!(l, [20.0, 0.0, 80.0, 20.0]);
        let (i, l) = layout((0.0, 0.0, 100.0, 20.0), 16.0, icon_position::ICON_ONLY);
        assert_eq!((i[0], l[2]), (42.0, 100.0));
    }
}
