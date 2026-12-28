//! Shadows and gradients of object styles as pictures with an alpha
//! channel, one drawing for the app (textures) and the PDF (images).
//! The geometry is CSS's, whose names the stored values have: a shadow is
//! the box moved by x, y, grown by `spread` and blurred by a Gaussian of
//! σ = `blur` / 2 (LAY-08 v1.3 §2.8); the outer one is not drawn under
//! the box, the inner one only in it.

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
    /// With its corners as drawn ([`fmstore::pdf::reduced_radii`]).
    fn reduced(self) -> Shape {
        let (w, h) = (f64::from(self.size.0), f64::from(self.size.1));
        let radii = fmstore::pdf::reduced_radii(w, h, self.radii.map(f64::from));
        Shape {
            radii: radii.map(|r| r as f32),
            ..self
        }
    }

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
        .reduced()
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
        // The corner whose square holds the point (none: a square one),
        // which may reach past the middle.
        let [tr, br, bl, tl] = self.radii;
        let corners = [(x, -y, tr), (x, y, br), (-x, y, bl), (-x, -y, tl)];
        let (x, y, r) = (corners.into_iter())
            .find(|(x, y, r)| *x > a - r && *y > b - r)
            .unwrap_or((x.abs(), y.abs(), 0.0));
        let (qx, qy) = (x - a + r, y - b + r);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    }

    /// Where the row at `y`, from the box's centre, starts and ends.
    fn chord(&self, y: f32) -> (f32, f32) {
        let (a, b) = (self.size.0 / 2.0, self.size.1 / 2.0);
        if self.oval {
            let half = a * (1.0 - (y / b).powi(2)).max(0.0).sqrt();
            return (-half, half);
        }
        let [tr, br, bl, tl] = self.radii;
        let cut = |r: f32, y: f32| {
            let up = (y - (b - r)).max(0.0);
            r - (r * r - up * up).max(0.0).sqrt()
        };
        let side = |top, bottom| cut(top, -y).max(cut(bottom, y));
        (side(tl, bl) - a, a - side(tr, br))
    }

    /// The box blurred by a Gaussian of `sigma`, at each of the points
    /// `xs` × `ys` from its centre, row after row. Across, the blur is
    /// exact; down, the box is cut into bands of one width each: a single
    /// one where the sides are straight, `sigma` / 2 (at least `least`)
    /// high where they are round.
    fn blurred(&self, sigma: f32, least: f32, xs: &[f32], ys: &[f32]) -> Vec<f32> {
        let mut out = vec![0.0; xs.len() * ys.len()];
        let (a, b) = (self.size.0 / 2.0, self.size.1 / 2.0);
        if a <= 0.0 || b <= 0.0 {
            return out;
        }
        let round = |l: f32, r: f32| if self.oval { b } else { l.max(r) };
        let [tr, br, bl, tl] = self.radii;
        let top = round(tl, tr) - b;
        let bottom = (b - round(bl, br)).max(top);
        let part = |from: f32, to: f32, step: f32| {
            let n = ((to - from) / step).ceil().max(0.0) as usize;
            let high = (to - from) / n.max(1) as f32;
            (0..n).map(move |k| (from + k as f32 * high, high))
        };
        let step = (sigma / 2.0).max(least);
        let bands = part(-b, top, step)
            .chain(part(top, bottom, 2.0 * b))
            .chain(part(bottom, b, step));
        let within =
            |v: f32, from: f32, to: f32| below((v - from) / sigma) - below((v - to) / sigma);
        for (y0, high) in bands {
            let (from, to) = self.chord(y0 + high / 2.0);
            let across: Vec<f32> = xs.iter().map(|x| within(*x, from, to)).collect();
            for (row, y) in out.chunks_exact_mut(xs.len()).zip(ys) {
                let k = within(*y, y0, y0 + high);
                if k > 1e-5 {
                    row.iter_mut().zip(&across).for_each(|(o, v)| *o += k * v);
                }
            }
        }
        out
    }
}

/// The normal distribution Φ (Abramowitz and Stegun 26.2.17).
fn below(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.231_641_9 * x.abs());
    let p = [
        1.330_274_4,
        -1.821_256,
        1.781_477_9,
        -0.356_563_78,
        0.319_381_54,
    ];
    let tail = p.iter().fold(0.0, |s, c| s * t + c) * t * 0.398_942_3 * (-x * x / 2.0).exp();
    if x < 0.0 { tail } else { 1.0 - tail }
}

/// How much of the pixel at `d` from a sharp edge is inside it.
fn inside(d: f32, scale: f32) -> f32 {
    (0.5 - d * scale).clamp(0.0, 1.0)
}

/// Pixels along `len` points.
fn pixels(len: f32, scale: f32) -> usize {
    (len * scale).ceil().clamp(1.0, MAX_SIDE) as usize
}

/// The middles of the `n` pixels of `len` points from `from`.
fn middles(from: f32, len: f32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| from + (i as f32 + 0.5) * len / n as f32)
        .collect()
}

/// `at` (pixel number, point from the box's top-left corner → colour)
/// over `rect`, at `scale` pixels per point; nothing when no pixel shows.
fn draw(
    (x, y, w, h): (f32, f32, f32, f32),
    scale: f32,
    at: impl Fn(usize, f32, f32) -> Color,
) -> Option<Raster> {
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return None;
    }
    let size = [pixels(w, scale), pixels(h, scale)];
    let xs = middles(x, w, size[0]);
    let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
    for (j, py) in middles(y, h, size[1]).into_iter().enumerate() {
        for (i, px) in xs.iter().enumerate() {
            let c = at(j * size[0] + i, *px, py);
            rgba.extend(c.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8));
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
    // Just ticked (all 0), or clear: nothing shows.
    let still = s.x == 0.0 && s.y == 0.0 && s.blur <= 0.0 && s.spread <= 0.0;
    if still || s.color[3] <= 0.0 {
        return None;
    }
    let b = b.reduced();
    let (cx, cy) = (b.size.0 / 2.0, b.size.1 / 2.0);
    let cast = b.grown(if s.inset { -s.spread } else { s.spread });
    let rect = if s.inset {
        (0.0, 0.0, b.size.0, b.size.1)
    } else {
        // 3 σ: less than 1/255 is left past it.
        let out = s.spread + 1.5 * s.blur + 1.0;
        (
            s.x - out,
            s.y - out,
            b.size.0 + 2.0 * out,
            b.size.1 + 2.0 * out,
        )
    };
    let blurred = (s.blur > 0.0 && rect.2 > 0.0 && rect.3 > 0.0).then(|| {
        let xs = middles(rect.0 - cx - s.x, rect.2, pixels(rect.2, scale));
        let ys = middles(rect.1 - cy - s.y, rect.3, pixels(rect.3, scale));
        // A pixel's height, larger than 1 / scale past MAX_SIDE.
        let pixel = rect.3 / ys.len() as f32;
        cast.blurred((s.blur / 2.0).max(0.3 * pixel), pixel, &xs, &ys)
    });
    draw(rect, scale, |i, x, y| {
        let own = inside(b.distance(x - cx, y - cy), scale);
        let shade = match &blurred {
            Some(v) => v[i],
            None => inside(cast.distance(x - cx - s.x, y - cy - s.y), scale),
        };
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
    let b = b.reduced();
    let (w, h) = b.size;
    let (dx, dy) = (g.end.0 - g.start.0, g.end.1 - g.start.1);
    let long = dx * dx + dy * dy;
    draw((0.0, 0.0, w, h), scale, |_, x, y| {
        let t = if long > 0.0 {
            ((x / w - g.start.0) * dx + (y / h - g.start.1) * dy) / long
        } else {
            0.0
        };
        let [r, gr, bl, a] = stop_colour(&g.stops, t);
        let own = inside(b.distance(x - w / 2.0, y - h / 2.0), scale);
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

    /// LAY-08 v1.3 §2.8, R41 and R44: the darkness measured beside and
    /// under a field with an outer shadow, and in one with an inner shadow.
    #[test]
    fn measured_shadow_profiles() {
        let b = Shape {
            size: (200.0, 60.0),
            radii: [0.0; 4],
            oval: false,
        };
        let mut s = Shadow {
            inset: false,
            color: [0.0, 0.0, 0.0, 0.5],
            x: 5.0,
            y: 5.0,
            blur: 10.0,
            spread: 0.0,
        };
        let near = |got: Vec<u8>, want: &[u8], by: u8| {
            let ok = got.iter().zip(want).all(|(g, w)| g.abs_diff(*w) <= by);
            assert!(ok, "{got:?} for {want:?}");
        };
        let measured = [104, 96, 88, 78, 68, 58, 48, 38, 30, 22, 16, 11, 7];
        let r = shadow(&s, &b, 1.0).unwrap();
        let right = |d: usize| at(&r, 200.5 + d as f32, 30.0)[3];
        let under = |d: usize| at(&r, 100.0, 60.5 + d as f32)[3];
        near((0..13).map(right).collect(), &measured, 2);
        near((0..13).map(under).collect(), &measured, 2);
        assert!(right(16) <= 1 && at(&r, 199.5, 30.0)[3] == 0);
        // The Gaussian itself, its tail too.
        let model = [104, 97, 88, 79, 69, 59, 49, 39, 31, 23, 17, 12, 9, 6, 4];
        near((0..15).map(right).collect(), &model, 1);
        // At the moved corner both edges blur: a quarter of the colour.
        let corner = at(&r, 204.5, 64.5)[3];
        assert!(corner.abs_diff(37) <= 2, "{corner}");

        (s.inset, s.color[3], s.x, s.y, s.blur) = (true, 1.0, 3.0, 3.0, 6.0);
        let r = shadow(&s, &b, 1.0).unwrap();
        let dark = |d: usize| {
            let a = at(&r, 100.0, 0.5 + d as f32)[3];
            (249.0 * f32::from(a) / 255.0).round() as u8
        };
        let measured = [201, 175, 143, 108, 76, 50, 30, 15, 7, 2];
        near((0..10).map(dark).collect(), &measured, 3);
        assert_eq!(r.rect, (0.0, 0.0, 200.0, 60.0));
    }

    /// Round corners and ovals blur like the shape summed cell by cell.
    #[test]
    fn round_shapes_blurred() {
        let oval = Shape {
            size: (60.0, 40.0),
            radii: [0.0; 4],
            oval: true,
        };
        let round = Shape {
            radii: [15.0, 0.0, 8.0, 20.0],
            oval: false,
            ..oval
        };
        let sigma = 4.0f32;
        let points = [
            (0.0, 0.0),
            (29.0, 0.0),
            (22.0, -14.0),
            (-26.0, 17.0),
            (-24.0, -16.0),
        ];
        for shape in [oval, round] {
            for (x, y) in points {
                let mut want = 0.0;
                for i in -120..120 {
                    for j in -80..80 {
                        let (u, v) = (i as f32 / 4.0 + 0.125, j as f32 / 4.0 + 0.125);
                        if shape.distance(u, v) < 0.0 {
                            let d = (u - x).powi(2) + (v - y).powi(2);
                            want += f64::from((-d / (2.0 * sigma * sigma)).exp());
                        }
                    }
                }
                want /= 16.0 * std::f64::consts::TAU * f64::from(sigma * sigma);
                let got = f64::from(shape.blurred(sigma, 1.0, &[x], &[y])[0]);
                assert!((got - want).abs() < 0.01, "{shape:?} {x} {y}: {got} {want}");
            }
        }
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
        // Nor round a box that ends between two pixels.
        let size = (40.3, 20.6);
        assert_eq!(shadow(&s, &Shape { size, ..b }, 1.0), None);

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

    /// Radii longer than the box draw its largest round, not a clamped
    /// shape; one corner's may reach past the middle.
    #[test]
    fn radii_longer_than_the_box() {
        let g = Gradient {
            start: (0.0, 0.0),
            end: (0.0, 1.0),
            stops: vec![(0.0, [0.0, 0.0, 0.0, 1.0])],
        };
        let mut b = Shape {
            size: (40.0, 40.0),
            radii: [100.0; 4],
            oval: false,
        };
        let r = gradient(&g, &b, 1.0).unwrap();
        assert_eq!((at(&r, 4.0, 4.0)[3], at(&r, 20.0, 1.0)[3]), (0, 255));
        b.radii = [0.0, 0.0, 0.0, 100.0];
        let r = gradient(&g, &b, 1.0).unwrap();
        // Quarter disc about the bottom-right corner.
        assert_eq!((at(&r, 22.0, 2.0)[3], at(&r, 26.0, 6.0)[3]), (0, 255));
        assert_eq!(at(&r, 38.0, 38.0)[3], 255);
    }
}
