//! LAY-08 v1.0 (partial): drawing a layout in Browse mode, as a display
//! list independent of any UI.
//!
//! [`render_layout`] turns a layout's objects and the values they show
//! into [`DisplayItem`]s: [`crate::pdf::Shape`]s in layout points (= pixels
//! at 100 %, §2.1), in drawing order, each with its clip. The app
//! rasterises them; the same shapes can go to [`crate::pdf`].
//!
//! Rules (§2.2–2.5):
//! - **Box.** A [`Shape::Path`] `Rect` filling the object's bounds, with
//!   PDF's semantics (PRN-02 §2.8.3): the border lies *inside* the bounds
//!   (pixels `left` … `right − 1`), the fill inside the border. Rounded
//!   corners are the arc of [`RoundRect`] inscribed in the bounds; the
//!   border is the ring between [`ring`]'s two outlines. Coverage
//!   (antialiasing) is the rasteriser's job.
//! - **Text.** The text area is the bounds minus the border minus the
//!   style's margins ([`RenderStyle::margin_x`], [`RenderStyle::margin_top`],
//!   in em). Text wraps between words to its width ([`pdf::wrap_runs`]);
//!   one [`Shape::Block`] per shown line, `wrap` off. A line is shown when
//!   its line box ends inside the border (the first line always, clipped):
//!   a one-line field shows its first wrapped line, cut between words,
//!   with no ellipsis.
//! - 🔸 **Baseline** (from font metrics; §5 leaves it open): line pitch
//!   `p = leading × size` (1.25, PRN-02); the line box is `p` high from
//!   the text area's top, the font's ascent + descent centred in it
//!   (half-leading), so `baseline = top + (p − (asc − desc)) / 2 + asc`.
//!   Arial 12 (asc 0.905, desc 0.212 em) with a 1 pt border and a 0.25 em
//!   top margin gives `T + 15.66`: caps (0.716 em) from `T + 7.06`,
//!   descenders (0.21 em) to `T + 18.2`, the sample's band `T + 7 … 17`.
//!   A block's baseline is its top + the first run's ascent (PRN-02).
//! - **Ink.** The first glyph's ink is at the text area's left + the
//!   glyph's left side bearing (glyf xMin, [`text_ink`]): 1 border + 6
//!   margin (0.5 em) + ≈ 0.6 (Arial `C`) → column `L + 8`.
//! - **Order.** List order; a later object covers an earlier one.
//! - **Portal.** Its box, then `rows` row bands of `(height − 2 border) /
//!   rows` inside the border, [`RenderStyle::alt_fill`] on rows 1, 3, 5…
//!   (every row, with or without a related record), then its inner
//!   objects (flag `IN_PORTAL`, within its bounds) once per related
//!   record, moved down by the row height.
//!
//! Style values are inputs ([`RenderStyle`]); [`RenderStyle::basecraft`]
//! gives BaseCraft's own defaults (colours from
//! [`crate::themes::neutral_styles`]).
//!
//! 🔸 Not drawn: scroll bars, containers, charts, tab / slide controls'
//! panels (drawn as boxes), repetitions, vertical alignment; a word wider
//! than the field is not split (it is clipped).

use fmfind::RecordId;

use crate::layouts::{Bounds, OBJ_LINE, OBJ_PORTAL, Object, PROP_FILL, PROP_TEXT_COLOR, Prop};
use crate::pdf::{
    self, Align, Dash, Geometry, LEADING, Run, Shape, Stroke, TextBlock, TrueType, run_advance,
};
use crate::themes::{neutral_styles, style_class};

/// One drawn shape, in layout points, clipped to `clip`.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayItem {
    /// The object it comes from.
    pub object: u32,
    pub clip: Bounds,
    pub shape: Shape,
}

/// The style an object is drawn with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderStyle {
    /// Opaque fill inside the border.
    pub fill: Option<[f64; 3]>,
    /// Border (lines: the line itself).
    pub border: Option<Stroke>,
    /// Corner radius of the outer edge, points.
    pub radius: f64,
    /// Index in the fonts given to [`render_layout`].
    pub font: usize,
    pub size: f64,
    pub text_rgb: [f64; 3],
    pub align: Align,
    /// Left and right text margin, em.
    pub margin_x: f64,
    /// Top text margin, em.
    pub margin_top: f64,
    /// Line pitch, × size.
    pub leading: f64,
    /// A portal's alternate row fill (rows 1, 3, 5…).
    pub alt_fill: Option<[f64; 3]>,
}

/// BaseCraft's own field border: 1 pt mid grey, radius 2.
pub const BASECRAFT_BORDER: Stroke = Stroke {
    width: 1.0,
    rgb: [0.6, 0.6, 0.6],
};
pub const BASECRAFT_RADIUS: f64 = 2.0;
/// BaseCraft's own text margins, em.
pub const BASECRAFT_MARGIN_X: f64 = 0.25;
pub const BASECRAFT_MARGIN_TOP: f64 = 0.125;

impl RenderStyle {
    /// BaseCraft's default for an object of `kind`: fill and text colour
    /// from [`neutral_styles`]; a border on fields and portals, a 1 pt
    /// line in the text colour on lines; 12 pt, font 0.
    pub fn basecraft(kind: u64) -> Self {
        let class = style_class(kind);
        let styles = neutral_styles();
        let st = styles.iter().find(|s| Some(s.class) == class);
        let color = |p| match st.and_then(|s| s.props.get(&p)) {
            Some(Prop::Color([r, g, b, a])) if *a > 0.0 => Some([*r, *g, *b]),
            _ => None,
        };
        let text_rgb = color(PROP_TEXT_COLOR).unwrap_or([0.0; 3]);
        let boxed = matches!(class, Some(c) if (crate::themes::CLASS_FIELD..=crate::themes::CLASS_RADIO).contains(&c))
            || kind == OBJ_PORTAL;
        Self {
            fill: color(PROP_FILL),
            border: if kind == OBJ_LINE {
                Some(Stroke {
                    width: 1.0,
                    rgb: text_rgb,
                })
            } else {
                boxed.then_some(BASECRAFT_BORDER)
            },
            radius: if kind == OBJ_PORTAL || !boxed {
                0.0
            } else {
                BASECRAFT_RADIUS
            },
            font: 0,
            size: 12.0,
            text_rgb,
            align: Align::Left,
            margin_x: BASECRAFT_MARGIN_X,
            margin_top: BASECRAFT_MARGIN_TOP,
            leading: LEADING,
            alt_fill: None,
        }
    }

    fn border_width(&self) -> f64 {
        self.border.map_or(0.0, |b| b.width)
    }
}

/// A rectangle with rounded corners: the arcs of `radius` inscribed in
/// `bounds` (the corner itself stays outside).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoundRect {
    pub bounds: Bounds,
    pub radius: f64,
}

impl RoundRect {
    /// Whether point (`x`, `y`) is inside (edges included).
    pub fn contains(&self, x: f64, y: f64) -> bool {
        let b = &self.bounds;
        if x < b.left || x > b.right || y < b.top || y > b.bottom {
            return false;
        }
        let r = self.radius.max(0.0);
        let cx = x.clamp(b.left + r, b.right - r);
        let cy = y.clamp(b.top + r, b.bottom - r);
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r + 1e-9
    }
}

/// A box's border ring: outer outline (the bounds) and inner outline
/// (inset by the border width, radius reduced by it), as PRN-02 §2.8.3.
/// The fill covers the inner outline.
pub fn ring(bounds: Bounds, radius: f64, width: f64) -> (RoundRect, RoundRect) {
    let inner = Bounds {
        top: bounds.top + width,
        left: bounds.left + width,
        bottom: bounds.bottom - width,
        right: bounds.right - width,
    };
    (
        RoundRect { bounds, radius },
        RoundRect {
            bounds: inner,
            radius: (radius - width).max(0.0),
        },
    )
}

/// The ink box of `run` drawn from `x` on `baseline` (union of its glyph
/// boxes), `None` for no ink.
pub fn text_ink(tt: &TrueType, run: &Run, x: f64, baseline: f64) -> Option<Bounds> {
    let k = run.size / f64::from(tt.units);
    let mut pen = x;
    let mut ink: Option<Bounds> = None;
    for c in run.text.chars() {
        if let Some([x0, y0, x1, y1]) = tt.glyph_box(tt.glyph(c)) {
            let g = Bounds {
                left: pen + f64::from(x0) * k,
                right: pen + f64::from(x1) * k,
                top: baseline - f64::from(y1) * k,
                bottom: baseline - f64::from(y0) * k,
            };
            ink = Some(match ink {
                None => g,
                Some(i) => Bounds {
                    left: i.left.min(g.left),
                    right: i.right.max(g.right),
                    top: i.top.min(g.top),
                    bottom: i.bottom.max(g.bottom),
                },
            });
        }
        pen += run_advance(tt, run, c);
    }
    ink
}

/// A line block's baseline (its top + the first run's ascent).
pub fn baseline(b: &TextBlock, fonts: &[TrueType]) -> f64 {
    let asc = b.runs.first().and_then(|r| {
        let f = fonts.get(r.font)?;
        Some(f64::from(f.ascent) * r.size / f64::from(f.units))
    });
    b.bounds.top + asc.unwrap_or(0.0)
}

/// §2: the display list of one record.
/// - `values(record, object)`: what an object shows (a field's value, a
///   text object's or button's text), `None` for nothing;
/// - `portal_rows(portal)`: the related records it shows, in order, from
///   its first visible row;
/// - `style(object)`: its resolved style (theme, local, conditional).
pub fn render_layout(
    objects: &[Object],
    values: &dyn Fn(RecordId, &Object) -> Option<String>,
    record: RecordId,
    portal_rows: &dyn Fn(&Object) -> Vec<RecordId>,
    fonts: &[TrueType],
    style: &dyn Fn(&Object) -> RenderStyle,
) -> Vec<DisplayItem> {
    let mut out = vec![];
    for o in objects.iter().filter(|o| !o.in_portal()) {
        let Some(b) = o.bounds else { continue };
        let st = style(o);
        if o.kind == OBJ_LINE {
            out.push(DisplayItem {
                object: o.id,
                clip: b,
                shape: Shape::Path {
                    bounds: b,
                    geometry: Geometry::Line,
                    fill: None,
                    stroke: st.border,
                    dash: Dash::Solid,
                },
            });
            continue;
        }
        draw_object(&mut out, o, b, &st, values(record, o), fonts);
        let Some(p) = o.portal.filter(|_| o.kind == OBJ_PORTAL) else {
            continue;
        };
        let rows = p.rows.unwrap_or(1.0).max(1.0).floor();
        let bw = st.border_width();
        let row_h = (b.bottom - b.top - 2.0 * bw) / rows;
        let band = |k: f64| Bounds {
            top: b.top + bw + k * row_h,
            bottom: b.top + bw + (k + 1.0) * row_h,
            left: b.left + bw,
            right: b.right - bw,
        };
        if let Some(c) = st.alt_fill {
            for k in (0..rows as usize).step_by(2) {
                let r = band(k as f64);
                out.push(DisplayItem {
                    object: o.id,
                    clip: r,
                    shape: Shape::Path {
                        bounds: r,
                        geometry: Geometry::Rect { radius: 0.0 },
                        fill: Some(c),
                        stroke: None,
                        dash: Dash::Solid,
                    },
                });
            }
        }
        let inner: Vec<&Object> = objects
            .iter()
            .filter(|i| i.in_portal() && i.bounds.is_some_and(|ib| inside(&ib, &b)))
            .collect();
        for (k, rec) in portal_rows(o).into_iter().take(rows as usize).enumerate() {
            let dy = k as f64 * row_h;
            for i in &inner {
                let Some(ib) = i.bounds else { continue };
                let moved = Bounds {
                    top: ib.top + dy,
                    bottom: ib.bottom + dy,
                    ..ib
                };
                draw_object(&mut out, i, moved, &style(i), values(rec, i), fonts);
            }
        }
    }
    out
}

fn inside(a: &Bounds, b: &Bounds) -> bool {
    a.left >= b.left && a.right <= b.right && a.top >= b.top && a.bottom <= b.bottom
}

/// A box, then its text lines.
fn draw_object(
    out: &mut Vec<DisplayItem>,
    o: &Object,
    b: Bounds,
    st: &RenderStyle,
    text: Option<String>,
    fonts: &[TrueType],
) {
    if st.fill.is_some() || st.border.is_some() {
        out.push(DisplayItem {
            object: o.id,
            clip: b,
            shape: Shape::Path {
                bounds: b,
                geometry: Geometry::Rect { radius: st.radius },
                fill: st.fill,
                stroke: st.border,
                dash: Dash::Solid,
            },
        });
    }
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return;
    };
    let Some(tt) = fonts.get(st.font) else { return };
    let bw = st.border_width();
    let em = st.size;
    let area = Bounds {
        left: b.left + bw + st.margin_x * em,
        right: b.right - bw - st.margin_x * em,
        top: b.top + bw + st.margin_top * em,
        bottom: b.bottom - bw,
    };
    let mut run = Run::new(&text, st.font, st.size);
    run.rgb = st.text_rgb;
    let block = TextBlock {
        bounds: area,
        runs: vec![run.clone()],
        align: st.align,
        wrap: true,
    };
    let units = f64::from(tt.units);
    let (asc, desc) = (
        f64::from(tt.ascent) * em / units,
        f64::from(tt.descent) * em / units,
    );
    let pitch = st.leading * em;
    // 🔸 half-leading model (module notes).
    let first = area.top + (pitch - (asc - desc)) / 2.0 + asc;
    for (i, line) in pdf::wrap_runs(&block, |r, c| run_advance(tt, r, c))
        .iter()
        .enumerate()
    {
        let fi = i as f64;
        if i > 0 && area.top + (fi + 1.0) * pitch > area.bottom + 1e-9 {
            break;
        }
        let base = first + fi * pitch;
        out.push(DisplayItem {
            object: o.id,
            clip: b,
            shape: Shape::Block(TextBlock {
                bounds: Bounds {
                    top: base - asc,
                    bottom: base - asc + pitch,
                    ..area
                },
                runs: vec![Run {
                    text: line.iter().map(|&(_, c)| c).collect(),
                    ..run.clone()
                }],
                align: st.align,
                wrap: false,
            }),
        });
    }
}
