//! Shadows and gradients of object styles as pictures with an alpha
//! channel, one drawing for the app (textures) and the PDF (images).
//! The geometry is CSS's, whose names the stored values have: a shadow is
//! the box moved by x, y, grown by `spread` and blurred over `blur`; the
//! outer one is not drawn under the box, the inner one only in it.
//! 🔸 The exact fall-off of FileMaker's blur is not measured.

use crate::look::{Color, Gradient, Shadow};

/// The box drawn on: its size, its corner radii (`Look::radii`' order),
/// or an oval.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub size: (f32, f32),
    pub radii: [f32; 4],
    pub oval: bool,
}

/// RGBA pixels (not premultiplied) and where they go: x, y, width, height
/// from the box's top-left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct Raster {
    pub rect: (f32, f32, f32, f32),
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

/// The longest side of a raster, pixels.
const MAX_SIDE: f32 = 2048.0;

impl Shape {
    /// Grown by `by` on every side; a square corner stays square.
    fn grown(self, by: f32) -> Shape {
        let side = |v: f32| (v + 2.0 * by).max(0.0);
        Shape {
            size: (side(self.size.0), side(self.size.1)),
            radii: self
                .radii
                .map(|r| if r > 0.0 { (r + by).max(0.0) } else { 0.0 }),
            ..self
        }
    }

    /// Distance from (x, y), from the box's centre, to its edge, negative
    /// inside.
    fn distance(&self, x: f32, y: f32) -> f32 {
        let (a, b) = (self.size.0 / 2.0, self.size.1 / 2.0);
        if a <= 0.0 || b <= 0.0 {
            return f32::INFINITY;
        }
        if self.oval {
            let k0 = (x / a).hypot(y / b);
            let k1 = (x / (a * a)).hypot(y / (b * b));
            return if k1 > 0.0 {
                k0 * (k0 - 1.0) / k1
            } else {
                -a.min(b)
            };
        }
        let [tr, br, bl, tl] = self.radii;
        let r = match (x >= 0.0, y >= 0.0) {
            (true, false) => tr,
            (true, true) => br,
            (false, true) => bl,
            (false, false) => tl,
        }
        .min(a.min(b));
        let (qx, qy) = (x.abs() - a + r, y.abs() - b + r);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    }
}

/// How much of the pixel at `d` from an edge is inside it, the edge
/// blurred over `blur` on each side.
fn inside(d: f32, blur: f32, scale: f32) -> f32 {
    let half = blur.max(0.5 / scale);
    let t = (0.5 - d / (2.0 * half)).clamp(0.0, 1.0);
    if blur > 0.0 {
        t * t * (3.0 - 2.0 * t)
    } else {
        t
    }
}

/// `at` (point from the box's top-left corner → colour) over `rect`, at
/// `scale` pixels per point; nothing when no pixel shows.
fn draw(
    (x, y, w, h): (f32, f32, f32, f32),
    scale: f32,
    at: impl Fn(f32, f32) -> Color,
) -> Option<Raster> {
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return None;
    }
    let n = |v: f32| (v * scale).ceil().clamp(1.0, MAX_SIDE) as usize;
    let size = [n(w), n(h)];
    let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
    for j in 0..size[1] {
        let py = y + (j as f32 + 0.5) * h / size[1] as f32;
        for i in 0..size[0] {
            let px = x + (i as f32 + 0.5) * w / size[0] as f32;
            rgba.extend(at(px, py).map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    let shown = rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0);
    shown.then_some(Raster {
        rect: (x, y, w, h),
        size,
        rgba,
    })
}

/// Shadow `s` of box `b`.
pub fn shadow(s: &Shadow, b: &Shape, scale: f32) -> Option<Raster> {
    let (cx, cy) = (b.size.0 / 2.0, b.size.1 / 2.0);
    let cast = b.grown(if s.inset { -s.spread } else { s.spread });
    let rect = if s.inset {
        (0.0, 0.0, b.size.0, b.size.1)
    } else {
        let out = s.spread + s.blur + 1.0;
        (
            s.x - out,
            s.y - out,
            b.size.0 + 2.0 * out,
            b.size.1 + 2.0 * out,
        )
    };
    draw(rect, scale, |x, y| {
        let own = inside(b.distance(x - cx, y - cy), 0.0, scale);
        let shade = inside(cast.distance(x - cx - s.x, y - cy - s.y), s.blur, scale);
        let k = if s.inset {
            own * (1.0 - shade)
        } else {
            (1.0 - own) * shade
        };
        let [r, g, bl, a] = s.color;
        [r, g, bl, a * k]
    })
}

/// Gradient `g` filling box `b`.
pub fn gradient(g: &Gradient, b: &Shape, scale: f32) -> Option<Raster> {
    let (w, h) = b.size;
    let (dx, dy) = (g.end.0 - g.start.0, g.end.1 - g.start.1);
    let long = dx * dx + dy * dy;
    draw((0.0, 0.0, w, h), scale, |x, y| {
        let t = if long > 0.0 {
            ((x / w - g.start.0) * dx + (y / h - g.start.1) * dy) / long
        } else {
            0.0
        };
        let [r, gr, bl, a] = stop_colour(&g.stops, t);
        let own = inside(b.distance(x - w / 2.0, y - h / 2.0), 0.0, scale);
        [r, gr, bl, a * own]
    })
}

/// The colour at `t` between the stops (in order), the ends' past them.
fn stop_colour(stops: &[(f32, Color)], t: f32) -> Color {
    let mut prev = match stops.first() {
        Some(s) => *s,
        None => return [0.0; 4],
    };
    for s in stops {
        if t <= s.0 {
            let span = s.0 - prev.0;
            let k = if span > 0.0 {
                ((t - prev.0) / span).clamp(0.0, 1.0)
            } else {
                1.0
            };
            return [0, 1, 2, 3].map(|i| prev.1[i] + (s.1[i] - prev.1[i]) * k);
        }
        prev = *s;
    }
    prev.1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(r: &Raster, x: f32, y: f32) -> [u8; 4] {
        let i = (x - r.rect.0) as usize;
        let j = (y - r.rect.1) as usize;
        let p = (j * r.size[0] + i) * 4;
        [r.rgba[p], r.rgba[p + 1], r.rgba[p + 2], r.rgba[p + 3]]
    }

    #[test]
    fn shadows_and_gradients() {
        let b = Shape {
            size: (40.0, 20.0),
            radii: [0.0; 4],
            oval: false,
        };
        let mut s = Shadow {
            inset: false,
            color: [1.0, 0.0, 0.0, 0.5],
            x: 4.0,
            y: 4.0,
            blur: 0.0,
            spread: 0.0,
        };
        let r = shadow(&s, &b, 1.0).unwrap();
        // Right of the box: the shadow; under the box and above it: none.
        assert_eq!(at(&r, 42.0, 12.0), [255, 0, 0, 128]);
        assert_eq!(at(&r, 20.0, 10.0)[3], 0);
        assert_eq!(at(&r, 42.0, 0.0)[3], 0);
        // Inset: along the top and left edges only.
        s.inset = true;
        let r = shadow(&s, &b, 1.0).unwrap();
        assert_eq!(at(&r, 1.0, 10.0)[3], 128);
        assert_eq!(at(&r, 20.0, 1.0)[3], 128);
        assert_eq!(at(&r, 38.0, 18.0)[3], 0);
        // Blurred: fading out from the edge.
        (s.inset, s.blur) = (false, 6.0);
        let r = shadow(&s, &b, 1.0).unwrap();
        let a = [41.0, 44.0, 48.0].map(|x| at(&r, x, 12.0)[3]);
        assert!(a[0] > a[1] && a[1] > a[2] && a[2] > 0, "{a:?}");
        // Nothing shows: no picture.
        (s.x, s.y, s.blur) = (0.0, 0.0, 0.0);
        assert_eq!(shadow(&s, &b, 1.0), None);

        let g = Gradient {
            start: (0.0, 0.0),
            end: (0.0, 1.0),
            stops: vec![
                (0.0, [1.0, 0.0, 0.0, 1.0]),
                (0.5, [0.0, 1.0, 0.0, 1.0]),
                (1.0, [0.0, 0.0, 1.0, 1.0]),
            ],
        };
        let oval = Shape { oval: true, ..b };
        let r = gradient(&g, &oval, 1.0).unwrap();
        let mid = at(&r, 20.0, 10.0);
        assert!(mid[1] > 230 && mid[3] == 255, "{mid:?}");
        assert!(at(&r, 20.0, 1.0)[0] > 200);
        assert_eq!(at(&r, 0.0, 0.0)[3], 0);
    }
}
