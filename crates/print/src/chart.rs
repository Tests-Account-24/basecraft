//! Charts: their values from the database ([`data`]) and their drawing as
//! a list of shapes ([`shapes`]) that the app (egui) and the PDF writer
//! both paint (`crate::pdf_page`), so Browse, Preview and PDF look the same
//! (but the PDF draws a partly transparent colour opaque).
//!
//! The base look follows FileMaker Pro 26's Browse mode (measured with
//! "Solid - Flat", colour scheme Earth, transparent background): title on
//! top, legend under it, value labels on both sides of the plot, a single
//! series coloured per category, several series one colour each. The block's
//! options (CHT-02 §2.2, §2.5) are drawn as they are stored; the specs do
//! not give their exact geometry: 🔸 marks BaseCraft's plainest reading
//! (docs/GAPS.md, B13).

use std::ops::Range;

use calc::Value;
use calc::value::LocaleScope;
use engine::{Database, FoundSet};
use fmp12::layouts::{Part, part};
use fmstore::charts::{
    Background, Chart, ChartKind as Kind, Datum, Gradient, LegendFrame, LegendPosition, SUB_0004,
    Settings, Source, TITLE, TextRole, X_TITLE, Y_TITLE, in_order, series_name, series_over,
};
use fmstore::scripts::Calc;

use crate::chart_themes::THEMES;
use crate::look::Color;

/// Helvetica advance widths (1/1000 em) for ' ' to '~', from the standard
/// font metrics.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// Width of `s` in points at `size`, for laying charts out.
/// ponytail: Helvetica's widths whatever font draws the text; bold uses
/// the regular widths plus 5 %; non-ASCII letters use an average width,
/// East Asian ones and emoji a whole em.
pub fn text_width(s: &str, size: f32, bold: bool) -> f32 {
    let w: u32 = s.chars().map(advance).sum();
    w as f32 * size / 1000.0 * if bold { 1.05 } else { 1.0 }
}

/// Width of `c` in 1/1000 em.
fn advance(c: char) -> u32 {
    match c as u32 {
        32..=126 => HELVETICA[c as usize - 32] as u32,
        _ if fmstore::pdf::wide(c) => 1000,
        _ => 556,
    }
}

/// A chart's values.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Data {
    pub title: String,
    pub x_title: String,
    pub y_title: String,
    /// X values as text (one per point).
    pub categories: Vec<String>,
    /// The X values as numbers, for the types with a numeric X axis.
    pub x: Vec<f64>,
    /// (name, values) per Y series.
    pub series: Vec<(String, Vec<f64>)>,
    /// *Bulles* and *Nuage de points*: each series' own data.
    pub bubbles: Vec<Bubbles>,
    /// The Y axis' minimum and maximum (CHT-02 v1.5 §2.8), where set and
    /// numbers.
    pub y_limits: [Option<f64>; 2],
}

/// One *Bulles* series' own data (CHT-01 v1.1 §2.4); *Nuage de points* has
/// the X values.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bubbles {
    /// Its X values; empty: the chart's X data (🔸).
    pub x: Vec<f64>,
    pub radius: Vec<f64>,
    pub labels: Vec<String>,
}

/// Larger magnitudes are drawn as this, so that sums and spans stay finite.
const BIGGEST: f64 = 1e150;

/// The number to draw for `v`: a date's day number, a time's seconds; a
/// text is read in the file's locale (CAL-02 §2.4: `1,5` in French).
fn numeric(v: &Value, loc: calc::Locale) -> Option<f64> {
    let _scope = LocaleScope::enter(loc);
    let f = v.to_num()?.to_f64();
    f.is_finite().then(|| f.clamp(-BIGGEST, BIGGEST))
}

/// An evaluated value, not yet text or number.
struct Cell(Value);

impl Default for Cell {
    fn default() -> Self {
        Cell(Value::empty())
    }
}

impl Datum for Cell {
    fn lines(self) -> Vec<Self> {
        let s = self.0.to_text();
        match s.contains(['\r', '\n']) {
            true => {
                let lines = Datum::lines(s).into_iter();
                lines.map(|s| Cell(Value::text(s))).collect()
            }
            false if s.is_empty() => vec![],
            false => vec![self],
        }
    }
}

/// The chart's type (Column when unreadable).
pub fn kind(c: &Chart) -> Kind {
    c.settings
        .as_ref()
        .and_then(Settings::kind)
        .unwrap_or(Kind::Column)
}

fn horizontal(k: Kind) -> bool {
    matches!(k, Kind::Bar | Kind::StackedBar)
}

fn stacked(k: Kind) -> bool {
    matches!(k, Kind::StackedColumn | Kind::StackedBar)
}

/// The part of the layout a chart is in, for what a found set gives it
/// (CHT-D1 R14, R15).
#[derive(Debug, Clone, Default)]
pub struct Place {
    /// A group's point takes its last record, not the first.
    last: bool,
    /// In a sub-summary part.
    sub: bool,
    /// The part's group in the found set, and the sort field that makes it.
    group: Option<(usize, Range<usize>)>,
}

impl Place {
    /// In `part` (`None`: a popover, as the body), drawn for `record`;
    /// `group`: the part's records in `found`, when the caller knows them.
    pub fn of(
        db: &Database,
        part: Option<&Part>,
        found: FoundSet,
        record: Option<usize>,
        group: Option<Range<usize>>,
    ) -> Self {
        use part::*;
        let Some(p) = part else {
            return Self::default();
        };
        let sub = [LEADING_SUB_SUMMARY, TRAILING_SUB_SUMMARY].contains(&p.kind);
        let first = [HEADER, LEADING_GRAND_SUMMARY, LEADING_SUB_SUMMARY, BODY];
        let level = p.break_field.filter(|_| sub);
        let level = level.and_then(|b| found.sort.iter().position(|k| k.is(b.0, b.1)));
        let around = |level: usize| {
            let at = found.records.iter().position(|r| Some(*r) == record)?;
            let by = &found.sort[..=level];
            let all = engine::groups(db, found.table, found.records, by);
            all.into_iter().find(|g| g.contains(&at))
        };
        Self {
            last: !first.contains(&p.kind),
            sub,
            group: level.and_then(|l| Some((l, group.or_else(|| around(l))?))),
        }
    }
}

/// A point's record, and the records of the source a summary field has its
/// value for there (CHT-D1 R15a).
type Sampled = (usize, Range<usize>);

/// The points of `found`'s records in `range`: one per group of the sort
/// field at `level`, else one per record, whose summaries are the range's.
fn points(
    db: &Database,
    found: FoundSet,
    range: Range<usize>,
    level: Option<usize>,
    last: bool,
) -> Vec<Sampled> {
    let records = &found.records[range.clone()];
    let Some(by) = level.and_then(|l| found.sort.get(..=l)) else {
        return records.iter().map(|&r| (r, range.clone())).collect();
    };
    engine::groups(db, found.table, records, by)
        .into_iter()
        .map(|g| {
            let r = records[if last { g.end - 1 } else { g.start }];
            (r, range.start + g.start..range.start + g.end)
        })
        .collect()
}

/// The chart's values from `fmstore::charts::series_over`: per record or
/// group of `found` in its sort (CHT-D1 R13 to R15), per return-separated
/// value of `record` (current record), or per related record or group of
/// `record`. `to` is the layout's occurrence. Bubbles without radius data
/// take sub-node `0004`, where BaseCraft wrote their size before CHT-01
/// v1.1.
pub fn data(
    db: &Database,
    c: &Chart,
    to: u32,
    found: FoundSet,
    record: Option<usize>,
    place: &Place,
) -> Data {
    let loc = engine::format::elements(&db.locale);
    let here = (place.group.as_ref()).map_or(0..found.records.len(), |g| g.1.clone());
    let value = |k: &Calc| {
        let group = &found.records[here.clone()];
        db.eval_tokens_grouped(&k.source, to, record, found, group)
    };
    let one = |sub: u16| c.calc(sub).map(|k| value(k).to_text()).unwrap_or_default();
    let mut d = Data {
        title: one(TITLE),
        x_title: one(X_TITLE),
        y_title: one(Y_TITLE),
        y_limits: c.y_limits().map(|k| numeric(&value(k?), loc)),
        ..Data::default()
    };
    let Some(settings) = &c.settings else {
        return d;
    };
    let source = settings.source();
    let related: Vec<usize>;
    let sort: Vec<engine::SortedBy>;
    // The points, or none for the lines of the current record's values.
    let (occ, set, rows) = match source {
        Some(Source::FoundSet) => {
            let level = match &place.group {
                Some((level, _)) => Some(level + 1),
                None => (!place.sub).then_some(0),
            };
            let level = level.filter(|_| settings.per_group());
            (
                to,
                found,
                Some(points(db, found, here.clone(), level, place.last)),
            )
        }
        Some(Source::CurrentRecord) => (to, found, None),
        Some(Source::Related) => {
            // The block stores an occurrence reference (`0x104000 | id`).
            let occ = settings.related_table().unwrap_or(0) & 0xFFF;
            let table = db.table_of(occ).map_or(0, |t| t.id);
            let own = settings.related_sort().unwrap_or_default();
            let own = if settings.sorts_related() {
                own
            } else {
                vec![]
            };
            let mut r = record.map_or_else(Vec::new, |r| db.related(to, r, occ));
            if !own.is_empty() {
                r.sort_by(|a, b| {
                    in_order(&own, |e, flip| {
                        let (a, b) = if flip { (b, a) } else { (a, b) };
                        let v = |r: &usize| db.value(table, *r, e.field);
                        calc::eval::compare(&v(a), &v(b))
                    })
                });
            }
            related = r;
            let by = |e: &fmstore::relations::SortEntry| (e.field, engine::Order::Ascending).into();
            sort = own.iter().map(by).collect();
            let set = FoundSet {
                table,
                records: &related,
                sort: &sort,
            };
            let level = settings.per_group().then_some(0);
            // R14: always a group's first record.
            (
                occ,
                set,
                Some(points(db, set, 0..related.len(), level, false)),
            )
        }
        _ => return d,
    };
    let eval = |k: &Calc, (r, g): &Sampled| {
        Cell(db.eval_tokens_grouped(&k.source, occ, Some(*r), set, &set.records[g.clone()]))
    };
    let current = record.map(|r| (r, here.clone()));
    let s = match &rows {
        Some(rows) => series_over(c, Some(rows.iter().collect()), None, eval),
        None => series_over(c, None, current.as_ref(), eval),
    };
    let numbers = |v: &[Cell]| -> Vec<f64> {
        let n = v.iter().map(|v| numeric(&v.0, loc).unwrap_or(0.0));
        n.collect()
    };
    let texts = |v: &[Cell]| -> Vec<String> { v.iter().map(|v| v.0.to_text()).collect() };
    if matches!(kind(c), Kind::Bubble | Kind::Scatter) {
        let old: Vec<f64> = match (c.calc(SUB_0004), &rows) {
            _ if kind(c) == Kind::Scatter => vec![],
            (Some(k), Some(rows)) if source == Some(Source::FoundSet) => {
                numbers(&rows.iter().map(|r| eval(k, r)).collect::<Vec<_>>())
            }
            (Some(k), _) if record.is_some() => numbers(&Cell(value(k)).lines()),
            _ => vec![],
        };
        let own = |y: &fmstore::charts::YSeries<Cell>| Bubbles {
            x: numbers(&y.x),
            radius: match y.radius.is_empty() {
                true => old.clone(),
                false => numbers(&y.radius),
            },
            labels: texts(&y.labels),
        };
        d.bubbles = s.ys.iter().map(own).collect();
    }
    let n = s.ys.iter().map(|y| y.values.len()).max().unwrap_or(0);
    d.categories = texts(&s.categories);
    d.x = numbers(&s.categories);
    d.categories
        .resize(n.max(d.categories.len()), String::new());
    d.series = (s.ys.iter().zip(c.series_list()))
        .map(|(y, own)| {
            let name = own.name.filter(|_| record.is_some());
            let name = name.map(|k| value(&k).to_text()).unwrap_or_default();
            (name, numbers(&y.values))
        })
        .collect();
    d
}

/// Layout mode's sample data (CHT-01 §2.1: columns `A`…`E`; the values are
/// BaseCraft's own), with the chart's titles and series names as they
/// evaluate without a record. 🔸 The axis' own limits, meant for other
/// values, are left out.
pub fn sample(db: &Database, c: &Chart, to: u32) -> Data {
    let table = db.table_of(to).map_or(0, |t| t.id);
    let none = FoundSet {
        table,
        records: &[],
        sort: &[],
    };
    let mut d = data(db, c, to, none, None, &Place::default());
    d.y_limits = [None; 2];
    let names = match kind(c) {
        Kind::Scatter => ["1", "2", "3", "4", "5"],
        _ => ["A", "B", "C", "D", "E"],
    };
    d.categories = names.map(String::from).to_vec();
    d.x = vec![1.0, 2.0, 3.0, 4.0, 5.0];
    d.series = (1..=c.series_count())
        .map(|k| {
            let name = c
                .calc(series_name(k))
                .map(|n| db.eval_tokens(&n.source, table, to, None).to_text())
                .unwrap_or_default();
            let v = [3.0, 5.0, 2.0, 4.0, 6.0].map(|v| v + f64::from(k - 1));
            (name, v.to_vec())
        })
        .collect();
    let b = Bubbles {
        x: d.x.clone(),
        radius: vec![2.0, 4.0, 1.0, 3.0, 5.0],
        labels: vec![],
    };
    d.bubbles = vec![b; d.series.len()];
    d
}

/// What to paint, in points from the page (or screen) origin.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        fill: Color,
        stroke: Option<Color>,
        /// The stroke's, inside the rectangle.
        width: f64,
        /// Of its corners.
        radius: f64,
    },
    Line {
        a: (f64, f64),
        b: (f64, f64),
        width: f64,
        color: Color,
    },
    /// A filled polygon (areas, pie slices), star-shaped from its first
    /// point (it can be filled as a triangle fan from there).
    Polygon {
        points: Vec<(f64, f64)>,
        fill: Color,
    },
    Circle {
        c: (f64, f64),
        r: f64,
        fill: Color,
        stroke: Color,
    },
    /// Text whose left edge is at `x` and baseline at `y`, turned `angle`
    /// degrees counter-clockwise about that point.
    Text {
        x: f64,
        y: f64,
        angle: f32,
        size: f32,
        bold: bool,
        color: Color,
        text: String,
    },
}

/// The width of a mark's outline.
const OUTLINE: f64 = 0.75;

fn rgba(c: [u8; 4]) -> Color {
    c.map(|b| f32::from(b) / 255.0)
}

fn rgb(c: u32) -> Color {
    [
        ((c >> 16) & 0xFF) as f32 / 255.0,
        ((c >> 8) & 0xFF) as f32 / 255.0,
        (c & 0xFF) as f32 / 255.0,
        1.0,
    ]
}

/// The colours of the colour theme stored in byte 23 (CHT-02 v1.8 §2.9);
/// a value not known draws as *Couleurs FileMaker*. 🔸 Beyond the 40
/// measured, the callers start again.
fn palette(theme: u8) -> Vec<Color> {
    let (_, colours) = THEMES.get(usize::from(theme)).unwrap_or(&THEMES[0]);
    colours.iter().map(|c| rgb(*c)).collect()
}

const TEXT: u32 = 0x333333;
const FRAME: u32 = 0xE6E6E6;

/// Darker edge of a mark, as FileMaker draws it.
fn edge(c: Color) -> Color {
    [c[0] * 0.75, c[1] * 0.75, c[2] * 0.75, 1.0]
}

/// An axis from zero over `lo..=hi`: (min, max, step). CHT-02 v1.4 §2.7
/// (C51): 40 gives 0–50 by 10, 95 gives 0–120 by 20. 🔸 The rule is
/// deduced from these two: the step is 1, 2 or 5 times a power of ten,
/// giving `n` (6) intervals or so, and the end the first multiple of the
/// step from 1.1 × the largest value on; the same below zero.
pub fn axis(lo: f64, hi: f64, n: usize) -> (f64, f64, f64) {
    let (lo, hi) = (lo.min(0.0) * 1.1, hi.max(0.0) * 1.1);
    let flat = hi - lo <= 1e-300;
    let step = step(if flat { 1.0 } else { hi - lo }, n);
    if flat {
        return (0.0, (1.0 / step).ceil() * step, step);
    }
    ((lo / step).floor() * step, (hi / step).ceil() * step, step)
}

/// 1, 2 or 5 times a power of ten, dividing `span` in `n` or fewer.
fn step(span: f64, n: usize) -> f64 {
    let raw = span / n.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .iter()
        .map(|m| m * mag)
        .find(|s| *s >= raw)
        .unwrap_or(10.0 * mag)
}

/// [`axis`] with the chart's own ends (CHT-02 v1.5 §2.8), one of them or
/// both; as it was when they leave no room between them. The labels
/// start at the minimum (v1.6 §2.8), 🔸 by the same rule for the step.
fn limited(auto: (f64, f64, f64), [min, max]: [Option<f64>; 2], n: usize) -> (f64, f64, f64) {
    let (a, b) = (min.unwrap_or(auto.0), max.unwrap_or(auto.1));
    // Not when too near each other to be told apart either.
    let room = b - a > 1e-300 && b - a > a.abs().max(b.abs()) * 1e-9;
    if (min, max) == (None, None) || !room {
        return auto;
    }
    (a, b, step(b - a, n))
}

/// The values and labels of an axis' ticks.
fn ticks((min, max, step): (f64, f64, f64)) -> Vec<(f64, String)> {
    // The step may not end on the maximum ([`limited`]).
    (0..=((max - min) / step + 1e-6) as usize)
        .map(|i| {
            let v = min + i as f64 * step;
            // Rounding left over at zero.
            let v = if v.abs() < step / 1e6 { 0.0 } else { v };
            (v, decimals(v, step))
        })
        .collect()
}

/// `v` without trailing zeros, with the decimals a number of the size of
/// `unit` needs (two at least).
fn decimals(v: f64, unit: f64) -> String {
    if v.abs() >= 1e15 || (v != 0.0 && v.abs() < 1e-12) {
        return format!("{v:.2e}");
    }
    let n = match unit.abs() {
        u if u > 0.0 && u < 1.0 => (1.0 - u.log10().floor()).clamp(2.0, 15.0) as usize,
        _ => 2,
    };
    let s = format!("{v:.n$}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Number as a chart label: no trailing zeros.
pub fn label(v: f64) -> String {
    decimals(v, v)
}

/// `s` on one line, cut with « … » to `max` points. Reads no further than
/// the cut: the text can be a whole notes field, drawn at every frame.
fn fit(s: &str, size: f32, max: f64) -> String {
    let line = |s: &str| s.replace(['\r', '\n'], " ");
    let (mut units, mut keep) = (0, 0);
    for (i, c) in s.char_indices() {
        units += advance(if matches!(c, '\r' | '\n') { ' ' } else { c });
        let wide = f64::from(units as f32 * size / 1000.0);
        if wide > max {
            let mut cut = line(&s[..keep]);
            if keep > 0 {
                cut.push('…');
            }
            return cut;
        }
        if wide + f64::from(size) <= max {
            keep = i + c.len_utf8();
        }
    }
    line(s)
}

/// How a role's text is drawn (CHT-02 v1.4 §2.6).
#[derive(Clone, Copy)]
struct Text {
    size: f32,
    bold: bool,
    color: Color,
}

impl Text {
    /// From the block, else the default block's `size`. 🔸 The font byte
    /// is not read; of the face, bold only.
    fn of(st: Option<&Settings>, role: TextRole, size: f32) -> Text {
        match st.and_then(|s| s.text(role)) {
            Some(t) => Text {
                size: f32::from(t.size.max(1)),
                bold: t.face & 1 != 0,
                color: rgba(t.rgba),
            },
            None => Text {
                size,
                bold: false,
                color: rgb(TEXT),
            },
        }
    }

    /// The size, for the layout.
    fn pt(&self) -> f64 {
        f64::from(self.size)
    }

    fn width(&self, s: &str) -> f64 {
        f64::from(text_width(s, self.size, self.bold))
    }

    /// [`fit`]; bold is 5 % wider ([`text_width`]).
    fn fit(&self, s: &str, max: f64) -> String {
        fit(s, self.size, if self.bold { max / 1.05 } else { max })
    }
}

type Point = (f64, f64);

/// The part of a convex polygon where `inside` (linear) is not negative.
fn clip(points: &[Point], inside: impl Fn(Point) -> f64) -> Vec<Point> {
    let mut out = vec![];
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (da, db) = (inside(a), inside(b));
        if da >= 0.0 {
            out.push(a);
        }
        if (da < 0.0) != (db < 0.0) {
            let f = da / (da - db);
            out.push((a.0 + f * (b.0 - a.0), a.1 + f * (b.1 - a.1)));
        }
    }
    out
}

/// A rectangle's outline, its corners rounded.
fn outline((x, y, w, h): (f64, f64, f64, f64), radius: f64) -> Vec<Point> {
    let r = radius.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    }
    let corners = [
        (x + r, y + r),
        (x + w - r, y + r),
        (x + w - r, y + h - r),
        (x + r, y + h - r),
    ];
    let mut out = vec![];
    for (i, c) in corners.into_iter().enumerate() {
        for k in 0..=8 {
            let a = (180.0 + 90.0 * i as f64 + 11.25 * f64::from(k)).to_radians();
            out.push((c.0 + r * a.cos(), c.1 + r * a.sin()));
        }
    }
    out
}

/// A quarter disc of radius `r` about the corner `g` names, cut at the two
/// far sides.
fn quarter((x, y, w, h): (f64, f64, f64, f64), g: Gradient, r: f64) -> Vec<Point> {
    let left = matches!(g, Gradient::FromLowerLeft | Gradient::FromUpperLeft);
    let up = matches!(g, Gradient::FromUpperLeft | Gradient::FromUpperRight);
    let (cx, sx) = if left { (x, 1.0) } else { (x + w, -1.0) };
    let (cy, sy) = if up { (y, 1.0) } else { (y + h, -1.0) };
    // The far corner's direction is one of the rays.
    let far = h.atan2(w);
    let rest = std::f64::consts::FRAC_PI_2 - far;
    let part = |i: usize| i as f64 / 12.0;
    let angles = (0..=12)
        .map(|i| far * part(i))
        .chain((1..=12).map(|i| far + rest * part(i)));
    let mut points = vec![(cx, cy)];
    points.extend(angles.map(|a| {
        let side = (w / a.cos().max(1e-9)).min(h / a.sin().max(1e-9));
        let r = r.min(side);
        (cx + sx * r * a.cos(), cy + sy * r * a.sin())
    }));
    points
}

/// The flat bands a gradient is drawn in.
const BANDS: usize = 32;

struct Out(Vec<Shape>);

impl Out {
    fn text(&mut self, x: f64, base: f64, t: Text, s: &str, align: f64) {
        self.turned((x, base), 0.0, t, s, align);
    }
    /// Text turned `angle` degrees counter-clockwise about (x, base), its
    /// point at `align` (0 the start, 1 the end).
    fn turned(&mut self, (x, base): (f64, f64), angle: f32, t: Text, s: &str, align: f64) {
        // The PDF knows no opacity: nothing where there is none.
        if t.color[3] <= 0.0 {
            return;
        }
        let w = t.width(s) * align;
        let (sin, cos) = f64::from(angle).to_radians().sin_cos();
        self.0.push(Shape::Text {
            x: x - w * cos,
            y: base + w * sin,
            angle,
            size: t.size,
            bold: t.bold,
            color: t.color,
            text: s.to_string(),
        });
    }
    /// The background (CHT-02 §2.6, v1.5 §2.8) of a rectangle with rounded
    /// corners: `one` alone when solid. A gradient goes from `one`, at the
    /// first place its name gives (the top, the left, the centre), to `two`:
    /// bands each laid over the end of the one before, the same in every
    /// painter, opaque as the PDF draws them (🔸 an invisible end is white).
    fn back(
        &mut self,
        r: (f64, f64, f64, f64),
        radius: f64,
        kind: Option<Background>,
        colours: [Option<[u8; 4]>; 2],
    ) {
        let (x, y, w, h) = r;
        let [one, two] = colours.map(|c| c.map(rgba).filter(|c| c[3] > 0.0));
        let g = match kind {
            None | Some(Background::Transparent) => return,
            Some(Background::Gradient(_)) if one.or(two).is_none() => return,
            Some(Background::Gradient(g)) => g,
            Some(Background::Solid | Background::Other(_)) => {
                let Some(fill) = one else { return };
                return self.0.push(Shape::Rect {
                    x,
                    y,
                    w,
                    h,
                    fill,
                    stroke: None,
                    width: 0.0,
                    radius,
                });
            }
        };
        let [one, two] = [one, two].map(|c| c.unwrap_or([1.0; 4]));
        let shape = outline(r, radius);
        let last = (BANDS - 1) as f32;
        for i in 0..BANDS {
            // Where the band starts; a radial one ends there, drawn from
            // the outside in.
            let f = i as f64 / BANDS as f64;
            let (u, v) = (|p: Point| (p.0 - x) / w, |p: Point| (p.1 - y) / h);
            let points = match g {
                Gradient::UpperLeftToLowerRight => clip(&shape, |p| (u(p) + v(p)) / 2.0 - f),
                Gradient::LowerLeftToUpperRight => clip(&shape, |p| (u(p) + 1.0 - v(p)) / 2.0 - f),
                Gradient::UpDown => clip(&shape, |p| v(p) - f),
                Gradient::LeftRight => clip(&shape, |p| u(p) - f),
                _ => quarter(r, g, (1.0 - f) * w.hypot(h)),
            };
            let far = i as f32 / last;
            let far = if g.radial() { 1.0 - far } else { far };
            let c = |k: usize| one[k] + (two[k] - one[k]) * far;
            if points.len() > 2 {
                self.0.push(Shape::Polygon {
                    points,
                    fill: [c(0), c(1), c(2), 1.0],
                });
            }
        }
    }
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: Color, stroke: Option<Color>) {
        self.0.push(Shape::Rect {
            x,
            y,
            w,
            h,
            fill,
            // The PDF knows no opacity: nothing where there is none.
            stroke: stroke.filter(|c| c[3] > 0.0),
            width: OUTLINE,
            radius: 0.0,
        });
    }
    fn line(&mut self, a: (f64, f64), b: (f64, f64), width: f64, color: Color) {
        if color[3] > 0.0 {
            self.0.push(Shape::Line { a, b, width, color });
        }
    }
    /// The chart's marks in its style (bytes 15 and 19). 🔸 The look is
    /// BaseCraft's: *3D* a darker side 5 pt deep behind every mark, *Ombré*
    /// a lighter zone on each.
    fn marks(&mut self, marks: Vec<Shape>, k: Kind, shaded: bool, three_d: bool) {
        if three_d {
            let (dx, dy) = if k == Kind::Pie {
                (0.0, 1.0)
            } else {
                (1.0, -1.0)
            };
            for i in (1..=5).rev() {
                let (dx, dy) = (dx * f64::from(i), dy * f64::from(i));
                for m in &marks {
                    match m {
                        Shape::Rect {
                            x, y, w, h, fill, ..
                        } => self.rect(x + dx, y + dy, *w, *h, edge(*fill), None),
                        Shape::Polygon { points, fill } => self.0.push(Shape::Polygon {
                            points: points.iter().map(|p| (p.0 + dx, p.1 + dy)).collect(),
                            fill: edge(*fill),
                        }),
                        _ => {}
                    }
                }
            }
        }
        for m in marks {
            let light = if shaded { lit(&m, k) } else { None };
            self.0.push(m);
            self.0.extend(light);
        }
    }
}

/// The lighter zone of a shaded mark.
fn lit(m: &Shape, k: Kind) -> Option<Shape> {
    let up = |c: &Color| {
        let f = |x: f32| x + (1.0 - x) * 0.35;
        [f(c[0]), f(c[1]), f(c[2]), c[3]]
    };
    Some(match m {
        Shape::Rect {
            x, y, w, h, fill, ..
        } => {
            let (w, h) = match horizontal(k) {
                true => (*w, h / 2.0),
                false => (w / 2.0, *h),
            };
            Shape::Rect {
                x: *x,
                y: *y,
                w,
                h,
                fill: up(fill),
                stroke: None,
                width: 0.0,
                radius: 0.0,
            }
        }
        Shape::Circle { c, r, fill, .. } => Shape::Circle {
            c: (c.0 - r / 4.0, c.1 - r / 4.0),
            r: r / 2.0,
            fill: up(fill),
            stroke: up(fill),
        },
        Shape::Polygon { points, fill } if k == Kind::Pie => {
            let o = *points.first()?;
            let near = |p: &(f64, f64)| (o.0 + (p.0 - o.0) * 0.6, o.1 + (p.1 - o.1) * 0.6);
            Shape::Polygon {
                points: points.iter().map(near).collect(),
                fill: up(fill),
            }
        }
        // An area's segment: the half away from zero.
        Shape::Polygon { points, fill } => {
            let [a, b, b0, a0] = points[..] else {
                return None;
            };
            Shape::Polygon {
                points: vec![a, b, (b.0, (b.1 + b0.1) / 2.0), (a.0, (a.1 + a0.1) / 2.0)],
                fill: up(fill),
            }
        }
        _ => return None,
    })
}

/// The default block's sizes.
const TITLE_SIZE: f32 = 19.0;
const LABEL_SIZE: f32 = 12.0;
const AXIS_SIZE: f32 = 15.0;
const LEGEND_SIZE: f32 = 11.0;
/// A rounded frame's corners (🔸).
const FRAME_RADIUS: f64 = 6.0;

/// A legend entry: (series, name, width).
type Entry = (usize, String, f64);

/// The legend's rows, wrapped to `w`, or (`column`) with one entry each.
fn legend_rows(series: &[(String, Vec<f64>)], t: Text, w: f64, column: bool) -> Vec<Vec<Entry>> {
    let mut rows: Vec<Vec<Entry>> = vec![];
    let mut used = 0.0;
    for (i, (name, _)) in series.iter().enumerate() {
        let name = t.fit(name, w - 24.0);
        let iw = t.width(&name) + 12.0;
        match rows.last_mut() {
            Some(r) if !column && used + 14.0 + iw <= w - 12.0 => {
                used += 14.0 + iw;
                r.push((i, name, iw));
            }
            _ => {
                used = iw;
                rows.push(vec![(i, name, iw)]);
            }
        }
    }
    rows
}

/// The chart drawn in the rectangle (x, y, w, h), from its settings block.
pub fn shapes(c: &Chart, d: &Data, (x, y, w, h): (f64, f64, f64, f64)) -> Vec<Shape> {
    let mut o = Out(Vec::new());
    if !(w > 0.0 && h > 0.0) {
        return o.0;
    }
    let st = c.settings.as_ref();
    let on = |f: fn(&Settings) -> Option<bool>| st.and_then(f).unwrap_or(false);
    let k = kind(c);
    let data_points = on(Settings::data_labels);
    let colors = palette(st.and_then(Settings::colour_theme).unwrap_or(3));
    let color = |i: usize| colors[i % colors.len()];
    let colours = [
        st.and_then(Settings::background_colour),
        st.and_then(Settings::background_colour_2),
    ];
    let fill = st.and_then(Settings::background);
    o.back((x, y, w, h), 0.0, fill, colours);
    // The room left once the title, the legend and the axis titles have
    // theirs.
    let (mut x, mut w) = (x, w);
    let (mut top, mut bottom) = (y + 4.0, y + h - 4.0);
    let t = Text::of(st, TextRole::Title, TITLE_SIZE);
    if !d.title.is_empty() && top + t.pt() + 7.0 <= bottom {
        let s = t.fit(&d.title, w - 4.0);
        o.text(x + w / 2.0, top + t.pt() - 2.0, t, &s, 0.5);
        top += t.pt() + 7.0;
    }
    // Positive/negative charts show their first series only.
    let series: &[(String, Vec<f64>)] = if k == Kind::PositiveNegativeColumn {
        &d.series[..d.series.len().min(1)]
    } else {
        &d.series
    };
    let per_category = series.len() == 1;
    let place = st.and_then(Settings::legend_position);
    let side = matches!(place, Some(LegendPosition::Left | LegendPosition::Right));
    let t = Text::of(st, TextRole::Legend, LEGEND_SIZE);
    let row_height = t.pt() + 3.0;
    let frame = st.and_then(Settings::legend_frame);
    let framed = frame.is_some_and(|f| f != LegendFrame::None);
    // A frame wider than a point widens the box.
    let line = st.and_then(Settings::legend_frame_width).unwrap_or(1);
    let line = f64::from(if framed { line.clamp(1, 9) } else { 1 });
    let pad = line - 1.0;
    let mut rows = match on(Settings::legend) {
        // 🔸 On a side, a column of 40 % of the chart at most.
        true if side => legend_rows(series, t, w * 0.4 - 2.0 * pad, true),
        true => legend_rows(series, t, w - 2.0 * pad, false),
        false => vec![],
    };
    if side {
        let room = (bottom - top - 6.0 - 2.0 * pad) / row_height;
        rows.truncate(room.max(0.0) as usize);
    }
    let width = |r: &[Entry]| r.iter().map(|i| i.2 + 14.0).sum::<f64>() - 14.0;
    let lh = rows.len() as f64 * row_height + 4.0 + 2.0 * pad;
    let lw = rows.iter().map(|r| width(r)).fold(0.0, f64::max) + 12.0 + 2.0 * pad;
    let fits = top + lh + 2.0 <= bottom && (!side || lw + 6.0 <= w / 2.0);
    if !rows.is_empty() && fits {
        let (lx, ly) = if side {
            w -= lw + 6.0;
            let at = match place {
                Some(LegendPosition::Left) => {
                    x += lw + 6.0;
                    x - lw - 4.0
                }
                _ => x + w + 4.0,
            };
            (at, (top + bottom - lh) / 2.0)
        } else if place == Some(LegendPosition::Bottom) {
            bottom -= lh + 2.0;
            (x + (w - lw) / 2.0, bottom + 2.0)
        } else {
            top += lh + 2.0;
            (x + (w - lw) / 2.0, top - lh - 2.0)
        };
        let radius = match frame {
            Some(LegendFrame::Rounded) => FRAME_RADIUS + pad,
            _ => 0.0,
        };
        let colours = [
            st.and_then(Settings::legend_background),
            st.and_then(Settings::legend_background_2),
        ];
        let fill = st.and_then(Settings::legend_fill);
        o.back((lx, ly, lw, lh), radius, fill, colours);
        let ink = st.and_then(Settings::legend_frame_colour).map(rgba);
        if let Some(c) = ink.filter(|c| framed && c[3] > 0.0) {
            o.0.push(Shape::Rect {
                x: lx,
                y: ly,
                w: lw,
                h: lh,
                fill: [0.0; 4],
                stroke: Some(c),
                width: line,
                radius,
            });
        }
        for (n, row) in rows.iter().enumerate() {
            let mut at = match side {
                true => lx + 6.0 + pad,
                false => lx + (lw - width(row)) / 2.0,
            };
            let base = ly + pad + n as f64 * row_height + t.pt() + 2.0;
            for (i, name, iw) in row {
                let col = color(*i);
                // The square is at mid-height of the letters.
                let mid = base - t.pt() * 4.0 / 11.0;
                o.rect(at, mid - 4.0, 8.0, 8.0, col, Some(edge(col)));
                o.text(at + 12.0, base, t, name, 0.0);
                at += iw + 14.0;
            }
        }
    }
    let t = Text::of(st, TextRole::XTitle, AXIS_SIZE);
    if !d.x_title.is_empty() && top + t.pt() + 3.0 <= bottom {
        let s = t.fit(&d.x_title, w - 4.0);
        o.text(x + w / 2.0, bottom - 2.0, t, &s, 0.5);
        bottom -= t.pt() + 3.0;
    }
    if k == Kind::Pie {
        pie(&mut o, c, d, series, &colors, (x, top, w, bottom - top));
        return o.0;
    }
    let horizontal = horizontal(k);
    let stacked = stacked(k);
    let n = d.categories.len();
    // Value range.
    let (mut lo, mut hi) = (0.0f64, 0.0f64);
    for i in 0..n {
        let (mut pos, mut neg) = (0.0, 0.0);
        for (_, v) in series {
            let v = v.get(i).copied().unwrap_or(0.0);
            if stacked {
                if v >= 0.0 { pos += v } else { neg += v }
            } else {
                hi = hi.max(v);
                lo = lo.min(v);
            }
        }
        hi = hi.max(pos);
        lo = lo.min(neg);
    }
    let numeric_x = matches!(k, Kind::Scatter | Kind::Bubble);
    let xs = |si: usize| {
        d.bubbles
            .get(si)
            .map(|b| &b.x)
            .filter(|v| !v.is_empty())
            .unwrap_or(&d.x)
    };
    let xl = Text::of(st, TextRole::XLabels, LABEL_SIZE);
    let yl = Text::of(st, TextRole::YLabels, LABEL_SIZE);
    let vl = Text::of(st, TextRole::DataLabels, LABEL_SIZE);
    // Six intervals, fewer where their labels would touch (🔸).
    // Ten with limits: C67's steps, 20 from 10 to 200 and 10 from 7 to 93.
    let most = if d.y_limits == [None; 2] { 6 } else { 10 };
    let steps = |len: f64, label: f64, most: usize| ((len / label) as usize).clamp(2, most);
    let wide = |t: Text| 40.0f64.max(t.pt() * 2.5);
    let intervals = match horizontal {
        true => steps(w, wide(yl), most),
        // Less the X labels and half a label above.
        false => steps(bottom - top - xl.pt() - yl.pt(), yl.pt() + 4.0, most),
    };
    let value_axis = limited(axis(lo, hi, intervals), d.y_limits, intervals);
    let (amin, amax, _) = value_axis;
    let values = ticks(value_axis);
    // Numeric X axis (scatter, bubble).
    let (mut xlo, mut xhi) = (0.0f64, 0.0f64);
    for v in (0..series.len()).flat_map(xs) {
        (xlo, xhi) = (xlo.min(*v), xhi.max(*v));
    }
    let x_axis = axis(xlo, xhi, steps(w, wide(xl), 6));
    // Byte 161: the X labels' angle, up to upright, rising to the right
    // (🔸 the direction).
    let angle = f32::from(st.and_then(Settings::x_label_angle).unwrap_or(0).min(90));
    let (sin, cos) = f64::from(angle).to_radians().sin_cos();
    // Byte 222: the Y labels' angle, the same way, on columns (🔸).
    let y_angle = st.and_then(Settings::y_label_angle).unwrap_or(0).min(90);
    let y_angle = f32::from(if horizontal { 0 } else { y_angle });
    let (y_sin, y_cos) = f64::from(y_angle).to_radians().sin_cos();
    let size = xl.pt();
    // The X labels (place, text, width), cut to 40 % of the chart.
    let room = match horizontal {
        true => (w * 0.4 - size * sin) / cos.max(0.01),
        false if angle > 0.0 => ((bottom - top) * 0.4 - size * cos) / sin,
        false => w,
    };
    let names: Vec<(f64, String)> = match numeric_x {
        true => ticks(x_axis),
        false => (0..n)
            .map(|i| (i as f64 + 0.5, d.categories[i].clone()))
            .collect(),
    };
    let names: Vec<(f64, String, f64)> = names
        .into_iter()
        .map(|(at, s)| {
            let s = xl.fit(&s, room);
            let w = xl.width(&s);
            (at, s, w)
        })
        .collect();
    let nw = names.iter().map(|n| n.2).fold(0.0, f64::max);
    // Plot rectangle: value labels on both sides (top and bottom for bars).
    let title = Text::of(st, TextRole::YTitle, AXIS_SIZE);
    let left_title = if d.y_title.is_empty() {
        0.0
    } else {
        title.pt() + 3.0
    };
    let vw = values.iter().map(|v| yl.width(&v.1)).fold(0.0, f64::max);
    let vw = vw * y_cos + yl.pt() * y_sin;
    let (px0, py0, px1, py1);
    if horizontal {
        px0 = x + left_title + nw * cos + size * sin + 6.0;
        px1 = x + w - vw / 2.0 - 2.0;
        py0 = top + yl.pt() + 4.0;
        py1 = bottom - yl.pt() - 4.0;
    } else {
        let below = if angle > 0.0 {
            nw * sin + size * cos + 4.0
        } else {
            size + 4.0
        };
        px0 = x + left_title + vw + 6.0;
        px1 = x + w - vw - 6.0;
        py0 = top + yl.pt() / 2.0;
        py1 = bottom - below;
    }
    if px1 <= px0 || py1 <= py0 {
        return o.0;
    }
    if left_title > 0.0 {
        let s = title.fit(&d.y_title, bottom - top);
        let at = (x + title.pt() - 1.0, (top + bottom) / 2.0);
        o.turned(at, 90.0, title, &s, 0.5);
    }
    // Value scale: maps a value to a coordinate along the value axis; one
    // beyond the chart's own limits is at the edge.
    let vpos = |v: f64| {
        let f = (v.clamp(amin, amax) - amin) / (amax - amin);
        if horizontal {
            px0 + f * (px1 - px0)
        } else {
            py1 - f * (py1 - py0)
        }
    };
    if k == Kind::PositiveNegativeColumn {
        let zy = vpos(0.0).clamp(py0, py1);
        o.rect(px0, py0, px1 - px0, zy - py0, rgb(0xCCCCFF), None);
        o.rect(px0, zy, px1 - px0, py1 - zy, rgb(0xFFCCCC), None);
    }
    // Byte 398: a line at each value label, and one halfway to the next
    // (CHT-02 v1.5 §2.8, C65).
    if let Some([minor, major]) = st.and_then(Settings::grid_colours) {
        let mut grid = |v: f64, width: f64, c: [u8; 4]| {
            let p = vpos(v);
            let (a, b) = match horizontal {
                true => ((p, py0), (p, py1)),
                false => ((px0, p), (px1, p)),
            };
            o.line(a, b, width, rgba(c));
        };
        if on(Settings::minor_grid) {
            for v in values.windows(2) {
                grid(v[0].0 / 2.0 + v[1].0 / 2.0, 0.5, minor);
            }
        }
        if on(Settings::major_grid) {
            for (v, _) in &values {
                grid(*v, 0.75, major);
            }
        }
    }
    o.rect(px0, py0, px1 - px0, py1 - py0, [0.0; 4], Some(rgb(FRAME)));
    // §2.7: the value axis is labelled on both sides.
    let down = yl.pt() / 3.0;
    for (v, s) in &values {
        let p = vpos(*v);
        if horizontal {
            o.text(p, py0 - 4.0, yl, s, 0.5);
            o.text(p, py1 + yl.pt() + 1.0, yl, s, 0.5);
        } else {
            let base = p + down * y_cos;
            o.turned((px0 - 4.0, base), y_angle, yl, s, 1.0);
            let right = px1 + 4.0 + 2.0 * down * y_sin;
            o.turned((right, base), y_angle, yl, s, 0.0);
        }
    }
    let xpos = |v: f64| px0 + (v - x_axis.0) / (x_axis.1 - x_axis.0) * (px1 - px0);
    let band = if horizontal { py1 - py0 } else { px1 - px0 } / n.max(1) as f64;
    // Labels that would run over the one before are left out (🔸).
    let mut free = f64::NEG_INFINITY;
    for (at, s, tw) in &names {
        let p = match (numeric_x, horizontal) {
            (true, _) => xpos(*at),
            (_, true) => py0 + band * at,
            _ => px0 + band * at,
        };
        let half = match (horizontal, angle > 0.0) {
            (true, false) => size / 2.0,
            (true, true) => (size / cos.max(0.01)).min(tw * sin + size) / 2.0,
            (false, false) => tw / 2.0 + 1.0,
            (false, true) => (size / sin).min(tw * cos + size) / 2.0,
        };
        if p - half < free {
            continue;
        }
        free = p + half;
        if horizontal {
            o.turned((px0 - 4.0, p + size / 3.0 * cos), angle, xl, s, 1.0);
        } else if angle > 0.0 {
            let end = (p + size / 3.0 * sin, py1 + 4.0 + size * 0.75 * cos);
            o.turned(end, angle, xl, s, 1.0);
        } else {
            o.text(p, py1 + size + 1.0, xl, s, 0.5);
        }
    }
    if n == 0 {
        return o.0;
    }
    let center = |i: usize| if horizontal { py0 } else { px0 } + band * (i as f64 + 0.5);
    let zero = 0.0f64.clamp(amin, amax);
    let shown = |v: f64| (amin..=amax).contains(&v);
    // The part within the axis of a line or an area, given as (place,
    // value), on the page.
    let within = |p: &[Point]| -> Vec<Point> {
        let p = clip(&clip(p, |q| q.1 - amin), |q| amax - q.1);
        p.into_iter().map(|q| (q.0, vpos(q.1))).collect()
    };
    // The values go over every mark.
    let (mut marks, mut texts) = (Out(vec![]), Out(vec![]));
    match k {
        Kind::Line | Kind::Area => {
            for (si, (_, v)) in series.iter().enumerate().rev() {
                let col = color(si);
                let pts: Vec<(f64, f64)> =
                    v.iter().enumerate().map(|(i, v)| (center(i), *v)).collect();
                if k == Kind::Area {
                    // One trapezoid per segment, two triangles where it
                    // crosses zero: convex, so every painter can fill it
                    // as a triangle fan.
                    for p in pts.windows(2) {
                        let (a, b) = (p[0], p[1]);
                        let mut fill = |points: Vec<Point>| {
                            let points = within(&points);
                            if points.len() > 2 {
                                marks.0.push(Shape::Polygon { points, fill: col });
                            }
                        };
                        if (a.1 - zero) * (b.1 - zero) < 0.0 {
                            let f = (zero - a.1) / (b.1 - a.1);
                            let m = (a.0 + f * (b.0 - a.0), zero);
                            fill(vec![a, m, (a.0, zero)]);
                            fill(vec![b, m, (b.0, zero)]);
                        } else {
                            fill(vec![a, b, (b.0, zero), (a.0, zero)]);
                        }
                    }
                }
                for p in pts.windows(2) {
                    if let [a, b, ..] = within(p)[..] {
                        marks.line(a, b, 1.5, edge(col));
                    }
                }
                let one = pts.len() == 1;
                let seen = pts.into_iter().filter(|p| shown(p.1));
                let pts: Vec<(Point, f64)> = seen.map(|p| ((p.0, vpos(p.1)), p.1)).collect();
                // An area of one point has no segment: its point shows.
                if k == Kind::Line || one {
                    for (p, _) in &pts {
                        marks.0.push(Shape::Circle {
                            c: *p,
                            r: 4.0,
                            fill: col,
                            stroke: edge(col),
                        });
                    }
                }
                if data_points {
                    for (p, v) in &pts {
                        texts.text(p.0, p.1 - 6.0, vl, &label(*v), 0.5);
                    }
                }
            }
        }
        Kind::Scatter | Kind::Bubble => {
            let radii = |si: usize| d.bubbles.get(si).map_or(&[][..], |b| &b.radius);
            let smax = (0..series.len())
                .flat_map(radii)
                .fold(0.0f64, |m, s| m.max(s.abs()));
            for (si, (_, v)) in series.iter().enumerate() {
                let col = color(si);
                for (i, v) in v.iter().enumerate().filter(|v| shown(*v.1)) {
                    let r = match radii(si).get(i) {
                        Some(s) if k == Kind::Bubble && smax > 0.0 => {
                            (s.abs() / smax).sqrt() * band.min(py1 - py0) / 3.0 + 2.0
                        }
                        _ => 4.0,
                    };
                    let p = (xpos(xs(si).get(i).copied().unwrap_or(0.0)), vpos(*v));
                    marks.0.push(Shape::Circle {
                        c: p,
                        r,
                        fill: col,
                        stroke: edge(col),
                    });
                    if data_points {
                        // A bubble's own label, else its value (🔸).
                        let own = d.bubbles.get(si).and_then(|b| b.labels.get(i));
                        let own = own.filter(|s| k == Kind::Bubble && !s.is_empty());
                        let t = own.map_or_else(|| label(*v), |s| vl.fit(s, w));
                        texts.text(p.0, p.1 - r - 2.0, vl, &t, 0.5);
                    }
                }
            }
        }
        _ => {
            // Columns and bars: side by side, or stacked. §2.7: three
            // quarters of the category, 0.2 of a bar between two.
            let groups = if stacked { 1 } else { series.len().max(1) } as f64;
            let gap = band * 0.25;
            let bw = (band - gap) / (groups + 0.2 * (groups - 1.0));
            for i in 0..n {
                let (mut pos, mut neg) = (0.0, 0.0);
                for (si, (_, v)) in series.iter().enumerate() {
                    let val = v.get(i).copied().unwrap_or(0.0);
                    let col = if per_category { color(i) } else { color(si) };
                    let (from, to) = if stacked {
                        let base = if val >= 0.0 { &mut pos } else { &mut neg };
                        let f = *base;
                        *base += val;
                        (f, *base)
                    } else {
                        (0.0, val)
                    };
                    let slot = if stacked { 0 } else { si };
                    let a = center(i) - band / 2.0 + gap / 2.0 + 1.2 * bw * slot as f64;
                    let (v0, v1) = (vpos(from), vpos(to));
                    let (at, len) = (v0.min(v1), (v1 - v0).abs());
                    if horizontal {
                        marks.rect(at, a, len, bw, col, Some(edge(col)));
                    } else {
                        marks.rect(a, at, bw, len, col, Some(edge(col)));
                    }
                    if data_points {
                        let t = label(val);
                        if horizontal {
                            let base = a + bw / 2.0 + vl.pt() / 3.0;
                            texts.text(v1 + 3.0, base, vl, &t, 0.0);
                        } else {
                            let ty = if val >= 0.0 { -3.0 } else { vl.pt() };
                            texts.text(a + bw / 2.0, v1 + ty, vl, &t, 0.5);
                        }
                    }
                }
            }
        }
    }
    o.marks(marks.0, k, on(Settings::shaded), on(Settings::three_d));
    o.0.extend(texts.0);
    o.0
}

/// A pie slice's text: its category, then with the values shown (CHT-02
/// §2.5, byte 7) the real value, the percentage with its fixed decimals,
/// or both; 🔸 with neither ticked, the value.
fn slice_text(st: Option<&Settings>, category: &str, v: f64, total: f64) -> String {
    let on = |f: fn(&Settings) -> Option<bool>| st.and_then(f).unwrap_or(false);
    let mut parts = vec![category.to_string()];
    if on(Settings::data_labels) {
        let percent = on(Settings::percentages);
        if on(Settings::real_values) || !percent {
            parts.push(label(v));
        }
        if percent {
            let n = usize::from(st.and_then(Settings::decimals).unwrap_or(2).min(15));
            parts.push(format!("{:.n$}%", v.abs() / total * 100.0));
        }
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" ")
}

fn pie(
    o: &mut Out,
    c: &Chart,
    d: &Data,
    series: &[(String, Vec<f64>)],
    colors: &[Color],
    r: (f64, f64, f64, f64),
) {
    let st = c.settings.as_ref();
    let Some((_, v)) = series.first() else { return };
    let total: f64 = v.iter().map(|x| x.abs()).sum();
    let rad = r.2.min(r.3) / 2.0 - 4.0;
    if total <= 0.0 || rad <= 0.0 {
        return;
    }
    let mid = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
    let vl = Text::of(st, TextRole::DataLabels, LABEL_SIZE);
    let (mut slices, mut texts) = (vec![], Out(vec![]));
    // From 12 o'clock, clockwise.
    let mut a = -std::f64::consts::FRAC_PI_2;
    for (i, x) in v.iter().enumerate() {
        let sweep = x.abs() / total * std::f64::consts::TAU;
        let steps = ((sweep * 20.0) as usize).max(2);
        let mut points = vec![mid];
        for s in 0..=steps {
            let t = a + sweep * s as f64 / steps as f64;
            points.push((mid.0 + rad * t.cos(), mid.1 + rad * t.sin()));
        }
        slices.push(Shape::Polygon {
            points,
            fill: colors[i % colors.len()],
        });
        let half = a + sweep / 2.0;
        let name = d.categories.get(i).map_or("", String::as_str);
        let t = vl.fit(&slice_text(st, name, *x, total), r.2);
        texts.text(
            mid.0 + rad * 0.65 * half.cos(),
            mid.1 + rad * 0.65 * half.sin() + vl.pt() / 3.0,
            vl,
            &t,
            0.5,
        );
        a += sweep;
    }
    let on = |f: fn(&Settings) -> Option<bool>| st.and_then(f).unwrap_or(false);
    let (shaded, three_d) = (on(Settings::shaded), on(Settings::three_d));
    o.marks(slices, Kind::Pie, shaded, three_d);
    o.0.extend(texts.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_axes() {
        // CHT-02 v1.4 C51.
        assert_eq!(axis(0.0, 40.0, 6), (0.0, 50.0, 10.0));
        assert_eq!(axis(0.0, 95.0, 6), (0.0, 120.0, 20.0));
        assert_eq!(axis(-20.0, 80.0, 4), (-50.0, 100.0, 50.0));
        assert_eq!(label(2.50), "2.5");
    }

    fn chart(set: impl FnOnce(&mut Settings)) -> Chart {
        let mut s = Settings::default_block(&fmstore::charts::ChartTheme::basecraft_default());
        s.set_colour_theme(3).unwrap();
        s.set_background(Background::Transparent).unwrap();
        set(&mut s);
        let b = fmstore::layouts::Bounds {
            top: 0.0,
            left: 0.0,
            bottom: 200.0,
            right: 400.0,
        };
        Chart::new(b, s).unwrap()
    }

    fn values(v: &[f64]) -> Data {
        Data {
            categories: (0..v.len()).map(|i| format!("Cat{i}")).collect(),
            series: vec![("S".into(), v.to_vec())],
            ..Data::default()
        }
    }

    const AT: (f64, f64, f64, f64) = (0.0, 0.0, 400.0, 200.0);

    fn fills(s: &[Shape]) -> Vec<Color> {
        s.iter()
            .filter_map(|s| match s {
                Shape::Rect { fill, .. } if fill[3] > 0.0 => Some(*fill),
                _ => None,
            })
            .collect()
    }

    /// (text, baseline, angle)
    fn texts(s: &[Shape]) -> Vec<(String, f64, f32)> {
        s.iter()
            .filter_map(|s| match s {
                Shape::Text { text, y, angle, .. } => Some((text.clone(), *y, *angle)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn columns_one_colour_per_category() {
        let s = shapes(&chart(|_| {}), &values(&[120.0, 90.0]), AT);
        assert_eq!(fills(&s), [palette(3)[0], palette(3)[1]]);
    }

    /// CHT-02 v1.8 §2.9, C60, C61 and C63: a pie's slices take the stored
    /// theme's colours, past the base ones too; an unknown byte draws as
    /// theme 0, and past 40 the colours start again.
    #[test]
    fn slices_take_the_theme_colours() {
        let slices = |theme: u8| -> Vec<Color> {
            let c = chart(|s| {
                s.set_kind(Kind::Pie).unwrap();
                s.set_colour_theme(theme).unwrap();
            });
            let mut seen: Vec<Color> = vec![];
            for s in shapes(&c, &values(&[1.0; 41]), AT) {
                if let Shape::Polygon { fill, .. } = s {
                    seen.push(fill);
                }
            }
            seen
        };
        for (theme, slice, colour) in [
            (0, 1, 0x3E769B),
            (0, 10, 0xF7D775),
            (0, 11, 0x62849B),
            (0, 41, 0x3E769B),
            (3, 11, 0x949A62),
            // Nine base colours.
            (7, 9, 0x696969),
            (7, 10, 0x2E2E2E),
            (15, 10, 0x987242),
            (19, 1, 0x006699),
            (19, 11, 0x3C7A9A),
            (19, 21, 0x59849A),
            (19, 31, 0x768E9B),
            (19, 40, 0xB4AD9A),
        ] {
            assert_eq!(slices(theme)[slice - 1], rgb(colour), "{theme} {slice}");
        }
        for unknown in [20, 255] {
            assert_eq!(slices(unknown), slices(0));
        }
    }

    /// CHT-02 §2.2: background, legend position, frame and colours, grid,
    /// label angle, shading and 3D change the drawing.
    #[test]
    fn block_options_are_drawn() {
        let d = values(&[120.0, 90.0]);
        let c = chart(|s| {
            s.set_background(Background::Solid).unwrap();
            s.set_background_colour([255, 0, 0, 255]).unwrap();
        });
        assert_eq!(fills(&shapes(&c, &d, AT))[0], rgba([255, 0, 0, 255]));
        // Charts pasted in FileMaker hold 2, 1: transparent.
        let c = chart(|s| s.bytes[35] = 1);
        assert_eq!(fills(&shapes(&c, &d, AT)).len(), 2);

        let legend = |p, f| {
            let c = chart(|s| {
                s.set_legend(true).unwrap();
                s.set_legend_position(p).unwrap();
                s.set_legend_frame(f).unwrap();
                s.set_legend_background([0, 255, 0, 255]).unwrap();
                s.set_legend_frame_colour([0, 0, 255, 255]).unwrap();
            });
            let (green, blue) = (rgba([0, 255, 0, 255]), rgba([0, 0, 255, 255]));
            let s = shapes(&c, &d, AT);
            let y = rects(&s, |f, _| f == green)[0][1];
            let frame = !rects(&s, |_, e| e == Some(blue)).is_empty();
            (y, frame)
        };
        let (y, frame) = legend(LegendPosition::Top, LegendFrame::Rectangle);
        assert!(y < 40.0 && frame, "{y}");
        let (y, frame) = legend(LegendPosition::Bottom, LegendFrame::None);
        assert!(y > 160.0 && !frame, "{y}");

        let grid = |on| {
            let c = chart(|s| s.set_major_grid(on).unwrap());
            let aa = rgba([0x66, 0x66, 0x66, 255]);
            shapes(&c, &d, AT)
                .iter()
                .filter(|s| matches!(s, Shape::Line { color, .. } if *color == aa))
                .count()
        };
        // Fully transparent lines and frames are not drawn (the PDF would
        // draw them opaque).
        let c = chart(|s| {
            s.set_major_grid(true).unwrap();
            s.set_grid_colours([[1, 2, 3, 0]; 2]).unwrap();
            s.set_legend(true).unwrap();
            s.set_legend_frame(LegendFrame::Rectangle).unwrap();
            s.set_legend_frame_colour([1, 2, 3, 0]).unwrap();
        });
        assert!(shapes(&c, &d, AT).iter().all(|s| match s {
            Shape::Line { color, .. } => color[3] > 0.0,
            Shape::Rect { stroke, .. } => stroke.is_none_or(|c| c[3] > 0.0),
            _ => true,
        }));
        assert_eq!(grid(false), 0);
        assert!(grid(true) >= 3);

        let c = chart(|s| s.set_x_label_angle(45).unwrap());
        let t = texts(&shapes(&c, &d, AT));
        assert!(
            t.iter()
                .any(|t| t.0 == "Cat1" && t.2 == 45.0 && t.1 < 200.0)
        );

        let count = |set: fn(&mut Settings)| shapes(&chart(set), &d, AT).len();
        let flat = count(|_| {});
        assert_eq!(count(|s| s.set_shaded(true).unwrap()), flat + 2);
        assert_eq!(count(|s| s.set_three_d(true).unwrap()), flat + 10);
    }

    /// (x, y, w, h) of the rectangles whose fill and stroke `keep` takes.
    fn rects(s: &[Shape], keep: impl Fn(Color, Option<Color>) -> bool) -> Vec<[f64; 4]> {
        s.iter()
            .filter_map(|s| match s {
                Shape::Rect {
                    x,
                    y,
                    w,
                    h,
                    fill,
                    stroke,
                    ..
                } if keep(*fill, *stroke) => Some([*x, *y, *w, *h]),
                _ => None,
            })
            .collect()
    }

    /// The plot's frame.
    fn plot(s: &[Shape]) -> [f64; 4] {
        rects(s, |_, e| e == Some(rgb(FRAME)))[0]
    }

    /// CHT-02 v1.4 §2.7 (C51): the bars, the axis and its labels on both
    /// sides, the colours, for the spec's two charts.
    #[test]
    fn drawn_as_measured() {
        let c = chart(|_| {});
        let at = (0.0, 0.0, 500.0, 300.0);
        let mut d = values(&[10.0, 20.0, 30.0, 40.0]);
        for v in [[5.0, 15.0, 25.0, 35.0], [40.0, 30.0, 20.0, 10.0]] {
            d.series.push(("S".into(), v.to_vec()));
        }
        let s = shapes(&c, &d, at);
        let band = plot(&s)[2] / 4.0;
        let first = |i: usize| rects(&s, |f, _| f == palette(3)[i])[0];
        let (a, b, c3) = (first(0), first(1), first(2));
        let near = |x: f64, y: f64| assert!((x - y).abs() < 1e-6, "{x} {y}");
        near(b[0] - a[0], 1.2 * a[2]);
        near(c3[0] + c3[2] - a[0], 0.75 * band);
        let count = |s: &[Shape], t: &str| texts(s).iter().filter(|x| x.0 == t).count();
        for t in ["0", "10", "20", "30", "40", "50"] {
            assert_eq!(count(&s, t), 2, "{t}");
        }
        assert_eq!(count(&s, "60"), 0);
        // One series: each category the next colour.
        let s = shapes(&c, &values(&[3.0, 7.0, 12.0, 95.0]), at);
        assert_eq!(fills(&s), palette(3)[..4]);
        assert_eq!((count(&s, "100"), count(&s, "120")), (2, 2));
        let bar = rects(&s, |f, _| f == palette(3)[0])[0];
        near(bar[2], 0.75 * plot(&s)[2] / 4.0);
    }

    /// CHT-02 v1.4 §2.6: the legend on a side, and its frame.
    #[test]
    fn legend_on_a_side_and_frames() {
        let d = values(&[120.0, 90.0]);
        let blue = [0, 0, 255, 255];
        let legend = |p, set: fn(&mut Settings)| {
            let c = chart(|s| {
                s.set_legend(true).unwrap();
                s.set_legend_position(p).unwrap();
                s.set_legend_frame_colour(blue).unwrap();
                set(s);
            });
            let s = shapes(&c, &d, AT);
            (rects(&s, |_, e| e == Some(rgba(blue)))[0], plot(&s), s)
        };
        let (l, p, _) = legend(LegendPosition::Left, |_| {});
        assert!(l[0] >= 0.0 && l[0] + l[2] <= p[0], "{l:?} {p:?}");
        let (l, p, _) = legend(LegendPosition::Right, |_| {});
        assert!(l[0] >= p[0] + p[2] && l[0] + l[2] <= 400.0, "{l:?} {p:?}");
        let (.., s) = legend(LegendPosition::Right, |s| {
            s.set_legend_frame(LegendFrame::Rounded).unwrap();
            s.set_legend_frame_width(4).unwrap();
        });
        let four = |s: &Shape| match s {
            Shape::Rect { width, radius, .. } => *width == 4.0 && *radius > 0.0,
            _ => false,
        };
        assert!(s.iter().any(four));
    }

    /// CHT-02 v1.4 §2.6: each gradient starts, in the stored colour, where
    /// its name says, and fills the chart.
    #[test]
    fn gradients_are_drawn() {
        let red = [255, 0, 0, 255];
        for g in Gradient::ALL {
            let c = chart(|s| {
                s.set_background_colour(red).unwrap();
                s.set_background(Background::Gradient(g)).unwrap();
            });
            let bands: Vec<(Vec<Point>, Color)> = shapes(&c, &values(&[1.0]), AT)
                .into_iter()
                .filter_map(|s| match s {
                    Shape::Polygon { points, fill } => Some((points, fill)),
                    _ => None,
                })
                .collect();
            assert_eq!(bands.len(), BANDS, "{g:?}");
            let from = match g {
                Gradient::LowerLeftToUpperRight | Gradient::FromLowerLeft => (0.0, 200.0),
                Gradient::FromLowerRight => (400.0, 200.0),
                Gradient::FromUpperRight => (400.0, 0.0),
                _ => (0.0, 0.0),
            };
            // The last band laid over that corner.
            let near = |p: &Point| (p.0 - from.0).hypot(p.1 - from.1) < 1e-6;
            let last = bands.iter().rfind(|b| b.0.iter().any(near)).unwrap();
            assert_eq!(last.1, rgba(red), "{g:?}");
            let p = &bands[0].0;
            let cross = |i: usize| {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                a.0 * b.1 - b.0 * a.1
            };
            let area = (0..p.len()).map(cross).sum::<f64>().abs() / 2.0;
            assert!((area - 80_000.0).abs() < 1.0, "{g:?} {area}");
        }
    }

    /// CHT-02 v1.5 §2.8 (C61, C62): a solid fill in colour 1 only, a
    /// gradient from colour 1 to colour 2, on the chart and the legend.
    #[test]
    fn gradients_end_in_the_second_colour() {
        let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
        let c = |bg| {
            chart(|s| {
                s.set_background_colour(red).unwrap();
                s.set_background_colour_2(blue).unwrap();
                s.set_background(bg).unwrap();
            })
        };
        let d = values(&[1.0]);
        let s = shapes(&c(Background::Solid), &d, AT);
        assert_eq!(rects(&s, |f, _| f == rgba(red)), [[0.0, 0.0, 400.0, 200.0]]);
        assert!(!fills(&s).contains(&rgba(blue)));
        let bands = |s: &[Shape]| -> Vec<(f64, Color)> {
            let top = |p: &[Point]| p.iter().map(|p| p.1).fold(f64::MAX, f64::min);
            s.iter()
                .filter_map(|s| match s {
                    Shape::Polygon { points, fill } => Some((top(points), *fill)),
                    _ => None,
                })
                .collect()
        };
        let up_down = c(Background::Gradient(Gradient::UpDown));
        let b = bands(&shapes(&up_down, &d, AT));
        assert_eq!((b[0], b.len()), ((0.0, rgba(red)), BANDS));
        assert!(b[BANDS - 1].0 > 190.0 && b[BANDS - 1].1 == rgba(blue));
        // The legend's, radial: its last band, at the centre, is colour 1.
        let c = chart(|s| {
            s.set_legend(true).unwrap();
            s.set_legend_background(red).unwrap();
            s.set_legend_background_2(blue).unwrap();
            s.set_legend_fill(Background::Gradient(Gradient::FromUpperRight))
                .unwrap();
        });
        let b = bands(&shapes(&c, &d, AT));
        assert_eq!((b[0].1, b[BANDS - 1].1), (rgba(blue), rgba(red)));
    }

    /// CHT-02 v1.5 C65: on an axis 0–120 by 20, a major line at each label
    /// and a minor one between two, each in its own colour.
    #[test]
    fn grids_alternate_in_their_colours() {
        let c = chart(|s| {
            s.set_major_grid(true).unwrap();
            s.set_minor_grid(true).unwrap();
        });
        let mut lines: Vec<(f64, Color)> = shapes(&c, &values(&[95.0]), AT)
            .iter()
            .filter_map(|s| match s {
                Shape::Line { a, color, .. } => Some((a.1, *color)),
                _ => None,
            })
            .collect();
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(lines.len(), 13);
        for (i, l) in lines.iter().enumerate() {
            let c = if i.is_multiple_of(2) { 0x66 } else { 0xAA };
            assert_eq!(l.1, rgba([c, c, c, 255]), "{i}");
            let gap = (lines[12].0 - lines[0].0) / 12.0;
            assert!((l.0 - lines[0].0 - gap * i as f64).abs() < 1e-6, "{i}");
        }
    }

    /// CHT-02 v1.5 §2.8: the axis ends where its limits say; what is beyond
    /// is cut; limits that leave no axis are not used.
    #[test]
    fn y_limits_are_the_axis_ends() {
        let at = |limits, v: &[f64], k: Kind| {
            let mut d = values(v);
            d.y_limits = limits;
            shapes(&chart(|s| s.set_kind(k).unwrap()), &d, AT)
        };
        let count = |s: &[Shape], t: &str| texts(s).iter().filter(|x| x.0 == t).count();
        let v = [5.0, 105.0, 500.0];
        let s = at([Some(10.0), Some(200.0)], &v, Kind::Column);
        assert_eq!((count(&s, "10"), count(&s, "0")), (2, 0));
        let p = plot(&s);
        let bars: Vec<f64> = palette(3)[..3]
            .iter()
            .map(|c| rects(&s, |f, _| f == *c)[0][3])
            .collect();
        assert!(bars[0] == 0.0 && (bars[1] - p[3] / 2.0).abs() < 1e-6);
        assert!((bars[2] - p[3]).abs() < 1e-6, "{bars:?} {p:?}");
        for k in [Kind::Line, Kind::Area, Kind::Scatter] {
            let s = at([Some(10.0), Some(200.0)], &v, k);
            let inside = |y: f64| y >= p[1] - 1e-6 && y <= p[1] + p[3] + 1e-6;
            let mut circles = 0;
            let mut right = 0.0f64;
            for s in &s {
                match s {
                    Shape::Circle { .. } => circles += 1,
                    Shape::Line { a, b, .. } => {
                        assert!(inside(a.1) && inside(b.1));
                        right = right.max(b.0);
                    }
                    Shape::Polygon { points, .. } => {
                        assert!(points.iter().all(|p| inside(p.1)));
                    }
                    _ => {}
                }
            }
            assert_eq!(circles, usize::from(k != Kind::Area), "{k:?}");
            // The line to 500 leaves by the top, before its point.
            assert!(right < p[0] + p[2] * 0.7);
            assert_eq!(right > 0.0, k != Kind::Scatter);
        }
        // One alone: the other end stays automatic.
        let s = at([None, Some(300.0)], &v, Kind::Column);
        assert_eq!((count(&s, "0"), count(&s, "300")), (2, 2));
        let auto = at([None; 2], &v, Kind::Column);
        for (a, b) in [
            (Some(200.0), Some(10.0)),
            (Some(10.0), Some(10.0)),
            (Some(1e6), None),
            (Some(0.0), Some(5e-324)),
            (Some(1e15), Some(1e15 + 1.0)),
        ] {
            assert_eq!(at([a, b], &v, Kind::Column), auto, "{a:?} {b:?}");
        }
        for (a, b) in [
            (-BIGGEST, BIGGEST),
            (1e-290, 2e-290),
            (BIGGEST / 2.0, BIGGEST),
        ] {
            let s = at([Some(a), Some(b)], &v, Kind::Line);
            assert!(s.len() < 60, "{}", s.len());
        }
    }

    /// CHT-02 v1.6 C67: labels from the minimum, by the step; the maximum
    /// has none.
    #[test]
    fn labels_start_at_the_minimum() {
        for (min, max, want) in [
            (10.0, 200.0, (10..=190).step_by(20)),
            (7.0, 93.0, (7..=87).step_by(10)),
        ] {
            let mut d = values(&[50.0]);
            d.y_limits = [Some(min), Some(max)];
            let s = shapes(&chart(|_| {}), &d, (0.0, 0.0, 400.0, 400.0));
            let mut got: Vec<i32> = texts(&s).iter().filter_map(|t| t.0.parse().ok()).collect();
            got.sort_unstable();
            got.dedup();
            assert_eq!(got, want.collect::<Vec<i32>>());
        }
    }

    /// CHT-02 v1.4 §2.6: the minor grid, the Y labels' angle, each role's
    /// size and the title's style.
    #[test]
    fn minor_grid_and_text_styles_are_drawn() {
        let d = values(&[120.0, 90.0]);
        let lines = |set: fn(&mut Settings)| {
            let s = shapes(&chart(set), &d, AT);
            s.iter().filter(|s| matches!(s, Shape::Line { .. })).count()
        };
        let major = lines(|s| s.set_major_grid(true).unwrap());
        assert_eq!(lines(|s| s.set_minor_grid(true).unwrap()), major - 1);

        let c = chart(|s| s.set_y_label_angle(30).unwrap());
        let t = texts(&shapes(&c, &d, AT));
        assert_eq!(t.iter().filter(|t| t.0 == "50" && t.2 == 30.0).count(), 2);

        let red = [255, 0, 0, 255];
        let c = chart(|s| {
            for i in 0..9 {
                let mut t = s.text_style(i).unwrap();
                t.size = 6 + i as u8;
                if i == TextRole::Title as usize {
                    (t.face, t.rgba) = (1, red);
                }
                s.set_text_style(i, t).unwrap();
            }
            s.set_legend(true).unwrap();
            s.set_data_labels(true).unwrap();
        });
        let mut d = values(&[7.0, 3.5]);
        (d.title, d.x_title, d.y_title) = ("T".into(), "X".into(), "Y".into());
        let drawn = shapes(&c, &d, AT);
        let style = |s: &str| {
            drawn.iter().find_map(|x| match x {
                Shape::Text {
                    text,
                    size,
                    bold,
                    color,
                    ..
                } if text == s => Some((*size, *bold, *color == rgba(red))),
                _ => None,
            })
        };
        let roles = [
            ("S", 6.0),
            ("T", 7.0),
            ("Cat0", 8.0),
            ("X", 9.0),
            ("0", 10.0),
            ("Y", 11.0),
            ("3.5", 14.0),
        ];
        for (t, n) in roles {
            assert_eq!(style(t), Some((n, t == "T", t == "T")), "{t}");
        }
    }

    /// CHT-02 §2.5: byte 7 and the decimals of a pie; §2.2: the data points
    /// of a scatter.
    #[test]
    fn pie_and_scatter_values() {
        let pie = |bits: u8| {
            let c = chart(|s| {
                s.set_kind(Kind::Pie).unwrap();
                s.set_data_labels(bits & 1 != 0).unwrap();
                s.set_real_values(bits & 2 != 0).unwrap();
                s.set_percentages(bits & 4 != 0).unwrap();
                s.set_decimals(1).unwrap();
            });
            texts(&shapes(&c, &values(&[1.0, 2.0]), AT))[1].0.clone()
        };
        assert_eq!(pie(0), "Cat1");
        assert_eq!(pie(1), "Cat1 2");
        assert_eq!(pie(5), "Cat1 66.7%");
        assert_eq!(pie(7), "Cat1 2 66.7%");
        assert_eq!(pie(6), "Cat1");
        let c = chart(|s| {
            s.set_kind(Kind::Scatter).unwrap();
            s.set_data_labels(true).unwrap();
        });
        let t = texts(&shapes(&c, &values(&[7.25]), AT));
        assert!(t.iter().any(|t| t.0 == "7.25"));
    }

    /// Every type and style with no data, one point, negative, zero, huge,
    /// tiny and many values, in ordinary and very small rectangles: finite
    /// coordinates, sizes never negative.
    #[test]
    fn edge_cases_stay_finite() {
        let many: Vec<f64> = (0..500).map(|i| f64::from(i % 7) - 3.0).collect();
        let sets: [&[f64]; 9] = [
            &[],
            &[5.0],
            &[-5.0],
            &[0.0, 0.0],
            &[-1.0, -2.0],
            &[-1.0, 3.0],
            &[1e150, -1e150],
            &[1e-310, 0.004],
            &many,
        ];
        for code in 0..=10 {
            for v in sets {
                for (w, h) in [(400.0, 200.0), (30.0, 12.0), (1.0, 1.0), (0.0, 0.0)] {
                    let c = chart(|s| {
                        s.set_kind(Kind::from_code(code)).unwrap();
                        s.set_legend(true).unwrap();
                        s.set_data_labels(true).unwrap();
                        s.set_major_grid(true).unwrap();
                        s.set_shaded(true).unwrap();
                        s.set_three_d(true).unwrap();
                        let angle = if v.len() == 2 { 30 } else { 200 };
                        s.set_x_label_angle(angle).unwrap();
                        s.set_y_label_angle(angle).unwrap();
                        s.set_minor_grid(true).unwrap();
                        // Sizes, places and gradients of any value.
                        let n = code * 23 + (v.len() % 25) as u8;
                        for i in 0..9 {
                            let mut t = s.text_style(i).unwrap();
                            t.size = [t.size, 0, 255][usize::from(n) % 3];
                            s.set_text_style(i, t).unwrap();
                        }
                        (s.bytes[54], s.bytes[55]) = (n, n % 5);
                        (s.bytes[80], s.bytes[88]) = (2, 1);
                        let g = Gradient::ALL[usize::from(n) % 8];
                        s.set_background(Background::Gradient(g)).unwrap();
                    });
                    let mut d = values(v);
                    d.title = "A long title over\rtwo lines".into();
                    (d.x_title, d.y_title) = ("X".into(), "Y".into());
                    if v.len() % 2 == 1 {
                        d.y_limits = [Some(-0.5), v.first().copied()];
                    }
                    d.bubbles = vec![Bubbles {
                        radius: v.to_vec(),
                        ..Bubbles::default()
                    }];
                    for s in shapes(&c, &d, (0.0, 0.0, w, h)) {
                        let n = match s {
                            Shape::Rect { x, y, w, h, .. } => {
                                assert!(w >= 0.0 && h >= 0.0, "{code} {w} {h}");
                                vec![x, y]
                            }
                            Shape::Line { a, b, .. } => vec![a.0, a.1, b.0, b.1],
                            Shape::Polygon { points, .. } => {
                                points.iter().flat_map(|p| [p.0, p.1]).collect()
                            }
                            Shape::Circle { c, r, .. } => vec![c.0, c.1, r],
                            Shape::Text { x, y, .. } => vec![x, y],
                        };
                        assert!(n.iter().all(|n| n.is_finite()), "{code} {n:?}");
                    }
                }
            }
        }
        // A whole notes field as category, title and series name: cut in one
        // pass (measured again per character removed, this never ends).
        let long = "Long notes,\r".repeat(200_000);
        let mut d = values(&[5.0, 3.0]);
        d.categories[0] = long.clone();
        d.title = long.clone();
        d.series[0].0 = long;
        for code in 0..=10 {
            let c = chart(|s| {
                s.set_kind(Kind::from_code(code)).unwrap();
                s.set_legend(true).unwrap();
            });
            for (t, ..) in texts(&shapes(&c, &d, AT)) {
                assert!(text_width(&t, 8.0, false) <= 400.0 && !t.contains('\r'));
            }
        }
        // 10 pt: « a » is 5.56 wide, a space 2.78, « … » counts for 10.
        assert_eq!(fit("a\ra", 10.0, 13.91), "a a");
        assert_eq!(fit("aaaaa", 10.0, 22.0), "aa…");
        assert_eq!(fit("é\naaaa", 10.0, 19.0), "é …");
        assert_eq!(fit("aaaaa", 10.0, 12.0), "");
        // Labels that would overlap are left out.
        let s = shapes(&chart(|_| {}), &values(&many), AT);
        let cats = texts(&s).iter().filter(|t| t.0.starts_with("Cat")).count();
        assert!((2..=12).contains(&cats), "{cats}");
        // Small steps keep their digits.
        assert_eq!(ticks(axis(0.0, 0.004, 6))[1].1, "0.001");
    }
}
