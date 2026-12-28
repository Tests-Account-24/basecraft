//! Button icons (LAY-10): their outlines come from
//! `fmstore::icons::svg_icon_paths` (the SVG subset BaseCraft writes),
//! drawn as vector paths in PDF and rasterized by [`raster`] for the
//! screen. BaseCraft ships no FileMaker icon drawings: its one built-in
//! icon is `fmstore::icons::PLACEHOLDER_SVG`.

use std::collections::BTreeMap;

use fmp12::containers::Stored;
use fmp12::layouts::{Icon, LayoutObject, icon_position};
use fmstore::pdf::{ICON_VIEW, IconPath, Seg};

/// The outlines of `svg` in a [`ICON_VIEW`] square, `colour` inside its
/// `fm_fill` group (`fmstore::icons::svg_icon_paths`).
pub fn icon_paths(svg: &[u8], colour: [f64; 3]) -> Vec<IconPath> {
    fmstore::icons::svg_icon_paths(&String::from_utf8_lossy(svg), colour).0
}

/// A path's segments as polylines (curves in 8 steps), and whether each
/// is closed.
fn rings(p: &IconPath, scale: (f64, f64)) -> Vec<(Vec<(f64, f64)>, bool)> {
    let mut out: Vec<(Vec<(f64, f64)>, bool)> = vec![];
    let at = |x: f64, y: f64| (x * scale.0, y * scale.1);
    for s in &p.segs {
        match *s {
            Seg::Move(x, y) => out.push((vec![at(x, y)], false)),
            Seg::Line(x, y) => {
                if let Some(r) = out.last_mut() {
                    r.0.push(at(x, y));
                }
            }
            Seg::Curve(x1, y1, x2, y2, x, y) => {
                let Some(r) = out.last_mut() else { continue };
                let Some(&p0) = r.0.last() else { continue };
                let (p1, p2, p3) = (at(x1, y1), at(x2, y2), at(x, y));
                for i in 1..=8 {
                    let t = f64::from(i) / 8.0;
                    let u = 1.0 - t;
                    let b = |a: f64, b: f64, c: f64, d: f64| {
                        u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                    };
                    r.0.push((b(p0.0, p1.0, p2.0, p3.0), b(p0.1, p1.1, p2.1, p3.1)));
                }
            }
            Seg::Close => {
                if let Some(r) = out.last_mut() {
                    r.1 = true;
                }
            }
        }
    }
    out
}

/// Even-odd inside test of point `p` against every ring (closed or not).
fn inside(rings: &[(Vec<(f64, f64)>, bool)], p: (f64, f64)) -> bool {
    let mut odd = false;
    for (r, _) in rings {
        for (i, a) in r.iter().enumerate() {
            let b = r[(i + 1) % r.len()];
            if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1) {
                odd = !odd;
            }
        }
    }
    odd
}

/// Whether `p` lies within `half` of a segment of the rings.
fn near(rings: &[(Vec<(f64, f64)>, bool)], p: (f64, f64), half: f64) -> bool {
    let d2 = |a: (f64, f64), b: (f64, f64)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx * dx + dy * dy;
        let t = match l > 0.0 {
            true => (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0),
            false => 0.0,
        };
        let (x, y) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
        x * x + y * y
    };
    rings.iter().any(|(r, closed)| {
        let n = if *closed {
            r.len()
        } else {
            r.len().saturating_sub(1)
        };
        (0..n).any(|i| d2(r[i], r[(i + 1) % r.len()]) <= half * half)
    })
}

/// The most sample and point pairs of [`raster`]: a second or so. An icon
/// of 1 000 points at 256 × 256 takes half.
const MAX_WORK: usize = 1_000_000_000;

/// `svg` drawn in a `w` × `h` RGBA image (unmultiplied, 3 × 3 samples a
/// pixel, one in a very large drawing), `colour` inside its `fm_fill` group; later paths over earlier
/// ones. `None` when nothing in the SVG can be drawn, or too much
/// ([`MAX_WORK`]).
pub fn raster(svg: &[u8], w: usize, h: usize, colour: [u8; 3]) -> Option<Vec<[u8; 4]>> {
    let paths = icon_paths(svg, colour.map(|c| f64::from(c) / 255.0));
    raster_paths(&paths, w, h)
}

/// [`raster`] of an icon's outlines.
pub fn raster_paths(paths: &[IconPath], w: usize, h: usize) -> Option<Vec<[u8; 4]>> {
    if paths.is_empty() || w == 0 || h == 0 {
        return None;
    }
    let scale = (w as f64 / ICON_VIEW, h as f64 / ICON_VIEW);
    let shapes: Vec<_> = paths.iter().map(|p| (rings(p, scale), p)).collect();
    // Every sample may look at every point: a drawing with a huge number of
    // them would take minutes. One sample a pixel first, then nothing.
    let points: usize = (shapes.iter().flat_map(|(r, _)| r))
        .map(|r| r.0.len())
        .sum();
    let work = w.saturating_mul(h).saturating_mul(points.max(1));
    let n = [3, 1].into_iter().find(|n| work <= MAX_WORK / (n * n))?;
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut hits) = ([0.0f64; 3], 0usize);
            for k in 0..n * n {
                let p = (
                    x as f64 + ((k % n) as f64 + 0.5) / n as f64,
                    y as f64 + ((k / n) as f64 + 0.5) / n as f64,
                );
                let hit = shapes.iter().rev().find_map(|(r, ip)| {
                    let stroke = ip
                        .stroke
                        .as_ref()
                        .filter(|s| near(r, p, s.width * scale.0 / 2.0));
                    match (stroke, ip.fill) {
                        (Some(s), _) => Some(s.rgb),
                        (None, Some(f)) if inside(r, p) => Some(f),
                        _ => None,
                    }
                });
                if let Some(c) = hit {
                    (0..3).for_each(|i| sum[i] += c[i]);
                    hits += 1;
                }
            }
            let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let inked = hits.max(1) as f64;
            out.push([
                byte(sum[0] / inked),
                byte(sum[1] / inked),
                byte(sum[2] / inked),
                byte(hits as f64 / (n * n) as f64),
            ]);
        }
    }
    Some(out)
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

    #[test]
    fn placeholder_and_strokes_rasterize() {
        // The placeholder disc: its centre in the icon colour, a corner empty.
        let a = raster(
            fmstore::icons::PLACEHOLDER_SVG.as_bytes(),
            24,
            24,
            [255, 0, 0],
        )
        .unwrap();
        assert_eq!(a[12 * 24 + 12], [255, 0, 0, 255]);
        assert_eq!(a[0][3], 0);
        // A stroked open path: on the line, not beside it.
        let svg = br##"<svg viewBox="0 0 24 24"><path d="M2 12 L22 12" fill="none" stroke="#000000" stroke-width="2"/></svg>"##;
        let a = raster(svg, 24, 24, [0, 0, 0]).unwrap();
        assert_eq!(a[11 * 24 + 12][3], 255);
        assert_eq!(a[4 * 24 + 12][3], 0);
        assert!(raster(b"not svg", 4, 4, [0; 3]).is_none());
    }

    /// Issue #1: icons as FileMaker and icon sites write them: relative
    /// commands, H / V, quadratic curves, arcs, numbers run together and
    /// group transforms.
    #[test]
    fn full_path_data_and_transforms_rasterize() {
        let ink = |svg: &str, x: usize, y: usize| {
            raster(svg.as_bytes(), 24, 24, [0; 3]).unwrap()[y * 24 + x][3]
        };
        let svg = |body: &str| format!(r#"<svg viewBox="0 0 24 24">{body}</svg>"#);
        // A relative square frame: its edge inked, its hole empty.
        let frame = svg(r#"<path d="m2 2h20v20h-20zm2 2v16h16v-16z"/>"#);
        assert_eq!(ink(&frame, 3, 12), 255);
        assert_eq!(ink(&frame, 12, 12), 0);
        // An arc: a disc of radius 5 around (12, 12).
        let disc = svg(r#"<path d="M12 7a5 5 0 1 0 .01 0z"/>"#);
        assert_eq!(ink(&disc, 12, 12), 255);
        assert_eq!(ink(&disc, 12, 15), 255);
        assert_eq!(ink(&disc, 3, 3), 0);
        // A quadratic hump, numbers run together (`-.5.5`).
        let hump = svg(r#"<path d="M2 20Q12 0 22 20l-.5.5z"/>"#);
        assert_eq!(ink(&hump, 12, 15), 255);
        assert_eq!(ink(&hump, 2, 4), 0);
        // A band at the top, flipped to the bottom by its group.
        let flip =
            svg(r#"<g transform="translate(0,24) scale(1,-1)"><path d="M0 0H24V6H0Z"/></g>"#);
        assert_eq!(ink(&flip, 12, 21), 255);
        assert_eq!(ink(&flip, 12, 3), 0);
    }

    /// A drawing of very many points, or a huge size, is left out.
    #[test]
    fn endless_drawings_are_left_out() {
        let path = |n: usize| format!(r#"<svg><path d="M0 0{}"/></svg>"#, "L9 9L0 9".repeat(n));
        assert!(raster(path(1).as_bytes(), 24, 24, [0; 3]).is_some());
        assert!(raster(path(400_000).as_bytes(), 48, 48, [0; 3]).is_none());
        assert!(raster(path(1).as_bytes(), 1 << 20, 1 << 20, [0; 3]).is_none());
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
