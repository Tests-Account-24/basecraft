//! Theme styles resolved into paint attributes. Same resolution rules as
//! the app's `look.rs` (theme default, named style, local style), without
//! the egui types.

use fmp12::theme::{
    INNER_BORDER, NORMAL, ObjectStyle, Props, PropsExt, SELF, TEXT, Theme, Unit, Value, prop,
};

/// RGBA, 0–1.
pub type Color = [f32; 4];

/// `box-shadow` (FORMAT.md §12, wire field 19), lengths in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub inset: bool,
    pub color: Color,
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
}

/// A linear gradient: start and end as fractions of the box, and the
/// colour stops.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub start: (f32, f32),
    pub end: (f32, f32),
    pub stops: Vec<(f32, Color)>,
}

/// `border-style`: the keywords drawn differently from a solid line.
pub const DOTTED: i64 = 3;
pub const DASHED: i64 = 4;
pub const DOUBLE: i64 = 6;

/// The style values this crate and the app's `look.rs` read alike.
#[derive(Debug, Clone, PartialEq)]
pub struct Effects {
    pub gradient: Option<Gradient>,
    /// The Inspector's outer shadow (on `.self`) and inner one (inset, on
    /// `.inner_border`).
    pub shadows: [Option<Shadow>; 2],
    /// Border style per side: top, right, bottom, left.
    pub lines: [i64; 4],
    /// The colour of the style's own highlight ([`highlight`]).
    pub highlight: Color,
}

/// *Mettre en surbrillance*'s colour (LAY-04 v1.7 §2.12), a run's too.
pub const YELLOW: Color = [1.0, 1.0, 0.0, 1.0];

impl Default for Effects {
    fn default() -> Self {
        Effects {
            gradient: None,
            shadows: [None; 2],
            lines: [5; 4],
            highlight: YELLOW,
        }
    }
}

impl Effects {
    /// From the resolved `.self` and `.inner_border` properties.
    pub fn of(own: &Props, inner: &Props, font_size: f64) -> Self {
        let shadow = |i| match shadow_prop(own, inner, i) {
            Some(Value::Shadow {
                inset,
                color: c,
                x,
                y,
                blur,
                spread,
            }) => {
                let pt = |l: &fmp12::theme::Length| (l.pt(font_size, 0.0) as f32).clamp(-1e3, 1e3);
                Some(Shadow {
                    inset: *inset,
                    color: color(*c),
                    x: pt(x),
                    y: pt(y),
                    blur: pt(blur).max(0.0),
                    spread: pt(spread),
                })
            }
            _ => None,
        };
        let point = |(x, y): (fmp12::theme::Length, fmp12::theme::Length)| {
            (x.pt(0.0, 1.0) as f32, y.pt(0.0, 1.0) as f32)
        };
        Effects {
            gradient: own
                .get(&prop::BACKGROUND_IMAGE)
                .and_then(Value::gradient)
                .map(|g| Gradient {
                    start: point(g.start),
                    end: point(g.end),
                    stops: g.stops.iter().map(|(p, c)| (*p, color(*c))).collect(),
                }),
            shadows: [shadow(0), shadow(1)],
            lines: [0, 1, 2, 3].map(|i| own.enum_value(prop::BORDER_STYLE + i).unwrap_or(5)),
            highlight: YELLOW,
        }
    }
}

/// The property that gives an object its outer (`i` 0) or inner (1)
/// shadow, from the resolved `.self` and `.inner_border` properties.
pub fn shadow_prop<'a>(own: &'a Props, inner: &'a Props, i: usize) -> Option<&'a Value> {
    let own = own.get(&prop::BOX_SHADOW);
    let v = match i {
        0 => own,
        // `none` on `.inner_border` (the Inspector's) goes over one on
        // `.self`.
        _ => inner.get(&prop::BOX_SHADOW).or(own),
    };
    v.filter(|v| matches!(v, Value::Shadow { inset, .. } if *inset == (i == 1)))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub background: Option<Color>,
    pub fx: Effects,
    /// Border width and colour per side: top, right, bottom, left.
    pub borders: [(f32, Color); 4],
    /// `.inner_border`'s, drawn inside those.
    pub inner_borders: [(f32, Color); 4],
    pub color: Color,
    pub font_size: f32,
    pub bold: bool,
    /// `font-style: italic`.
    pub italic: bool,
    /// The style's other faces ([`text_faces`]).
    pub faces: u16,
    /// Line spacing, in lines ([`line_spacing`]).
    pub spacing: f32,
    /// The same in points, where the style gives points ([`line_pitch`]).
    pub pitch: Option<f32>,
    /// Font family list from the font catalog, e.g. "arial,sans-serif"
    /// (`None`: Helvetica).
    pub family: Option<String>,
    /// The file's font catalog, for the fonts of styled-text runs.
    pub fonts: std::sync::Arc<std::collections::BTreeMap<u32, String>>,
    /// The faces they name.
    pub font_faces: std::sync::Arc<std::collections::BTreeMap<u32, String>>,
    /// 0 left, 1 centre, 2 right.
    pub align: u8,
    /// Its lines should fill the width. 🔸 They are drawn from the left.
    pub justify: bool,
    /// 0 top, 1 centre, 2 bottom.
    pub valign: u8,
    /// Padding: top, right, bottom, left.
    pub padding: [f32; 4],
    /// What stays free inside the edge without a border ([`least_inset`]).
    pub least: f32,
    /// `-fm-icon-color` of the `.icon` element (buttons' icons); `None`:
    /// the text colour.
    pub icon_color: Option<Color>,
    /// Where a checkbox's or radio button's box and text stand ([`item`]).
    pub item: Option<(f32, f32)>,
    /// LAY-14 §2.2: corner radii, properties 32–35: top-right,
    /// bottom-right, bottom-left, top-left (the app's `look.rs` rule).
    pub radii: [f32; 4],
    /// The border keeps its place but is not drawn, and only a condition's
    /// fill is: a field where "Delineate fields on current row only" is on.
    pub unboxed: bool,
    /// Navigation dot size of a slide control (`.dot` width).
    pub dot: f32,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            background: None,
            fx: Effects::default(),
            borders: [(0.0, [0.0; 4]); 4],
            inner_borders: [(0.0, [0.0; 4]); 4],
            color: [0.0, 0.0, 0.0, 1.0],
            font_size: 12.0,
            bold: false,
            italic: false,
            faces: 0,
            spacing: 1.0,
            pitch: None,
            family: None,
            fonts: Default::default(),
            font_faces: Default::default(),
            align: 0,
            justify: false,
            valign: 1,
            padding: PADDING,
            least: 0.0,
            icon_color: None,
            item: None,
            radii: [0.0; 4],
            unboxed: false,
            dot: 9.0,
        }
    }
}

/// Whether a border side shows.
pub fn drawn(s: &(f32, Color)) -> bool {
    s.0 > 0.0 && s.1[3] > 0.0
}

impl Look {
    /// How far below `line` the next one is.
    pub fn apart(&self, line: &fmstore::pdf::Line) -> f64 {
        let spaced = line.height() * f64::from(self.spacing);
        self.pitch.map_or(spaced, f64::from)
    }

    /// The borders' widths: top, right, bottom, left (LAY-08 §2.6: drawn
    /// inside the bounds, the content inside them).
    pub fn insets(&self) -> [f32; 4] {
        let w = |s: &(f32, Color)| if drawn(s) { s.0 } else { 0.0 };
        [0, 1, 2, 3].map(|i| w(&self.borders[i]) + w(&self.inner_borders[i]))
    }

    /// How far inside the bounds the text box lies: top, right, bottom, left.
    pub fn room(&self) -> [f32; 4] {
        let inset = self.insets();
        [0, 1, 2, 3].map(|i| self.padding[i] + inset[i].max(self.least))
    }

    /// The one border drawn alike on the four sides, in a solid line.
    pub fn even_border(&self) -> Option<(f32, Color)> {
        let one = self.borders[0];
        (drawn(&one)
            && self.borders.iter().all(|s| *s == one)
            && !(self.fx.lines.iter()).any(|l| matches!(*l, DASHED | DOTTED | DOUBLE))
            && !self.inner_borders.iter().any(drawn))
        .then_some(one)
    }
}

fn color(c: fmp12::theme::Rgba) -> Color {
    [c.r, c.g, c.b, c.a]
}

/// Effective look of an object style under `theme`, in the normal state.
pub fn resolve(theme: Option<&Theme>, style: &ObjectStyle) -> Look {
    let Some(th) = theme else {
        return Look {
            padding: default_padding(style.object_type),
            least: least_inset(style.object_type),
            ..Look::default()
        };
    };
    resolve_box(th, style, SELF)
}

/// The look of row `n` of a portal ([`fmp12::theme::portal_row`]), its box
/// only; no row is active on paper.
pub fn portal_row(theme: Option<&Theme>, style: &ObjectStyle, n: usize) -> Option<Look> {
    let e = fmp12::theme::portal_row(theme?, style, n, false)?;
    Some(resolve_box(theme?, style, e))
}

/// Whether `theme` or the style itself says something of `element`.
pub fn given(theme: Option<&Theme>, style: &ObjectStyle, element: u32) -> bool {
    theme.is_some_and(|t| !t.resolve(style, element, NORMAL).is_empty())
}

/// [`resolve`] with `element` as the box; another than `.self` has no
/// `.inner_border` nor `.text` of its own.
fn resolve_box(th: &Theme, style: &ObjectStyle, element: u32) -> Look {
    let p = th.resolve(style, element, NORMAL);
    let part = |e| match element {
        SELF => th.resolve(style, e, NORMAL),
        _ => Props::new(),
    };
    let (inner, text) = (part(INNER_BORDER), part(TEXT));
    let mut l = Look {
        icon_color: th
            .resolve(style, fmp12::theme::ICON, NORMAL)
            .color(prop::ICON_COLOR)
            .map(color),
        least: least_inset(style.object_type),
        ..Look::default()
    };
    let dot = th.resolve(style, fmp12::theme::DOT, NORMAL);
    if let Some(d) = dot.length(prop::WIDTH) {
        l.dot = d.pt(12.0, 0.0) as f32;
    }
    let font_size = p.length(prop::FONT_SIZE).map_or(12.0, |x| x.pt(12.0, 12.0));
    l.font_size = font_size as f32;
    l.item = item(th, style, font_size);
    l.background = p
        .color(prop::BACKGROUND_COLOR)
        .map(color)
        .filter(|c| c[3] > 0.0);
    for i in 0..4u32 {
        let side = |p: &Props| {
            // Border style 1 = none.
            let none = p.enum_value(prop::BORDER_STYLE + i) == Some(1);
            let w = p
                .length(prop::BORDER_WIDTH + i)
                .map_or(0.0, |x| x.pt(font_size, 0.0) as f32);
            let c = p.color(prop::BORDER_COLOR + i).map_or([0.0; 4], color);
            if none { (0.0, c) } else { (w, c) }
        };
        l.borders[i as usize] = side(&p);
        l.inner_borders[i as usize] = side(&inner);
    }
    l.padding = text_room(style.object_type, &inner, &text, font_size);
    l.fx = Effects::of(&p, &inner, font_size);
    // A corner without its own takes the first's.
    let corner = |i| match p.get(&(prop::BORDER_RADIUS + i)) {
        Some(Value::Pair(x, _) | Value::Length(x)) => Some(x.pt(font_size, 0.0) as f32),
        _ => None,
    };
    let first = corner(0).unwrap_or(0.0);
    l.radii = [0, 1, 2, 3].map(|i| corner(i).unwrap_or(first));
    // Text colour and weight may live on the `.text` element or on `.self`.
    if let Some(c) = text
        .color(prop::COLOR)
        .or_else(|| p.color(prop::COLOR))
        .filter(|c| c.a > 0.0)
    {
        l.color = color(c);
    }
    l.bold = text
        .enum_value(prop::FONT_WEIGHT)
        .or_else(|| p.enum_value(prop::FONT_WEIGHT))
        == Some(2);
    l.italic = text
        .enum_value(prop::FONT_STYLE)
        .or_else(|| p.enum_value(prop::FONT_STYLE))
        == Some(2);
    l.faces = text_faces(&p, &text);
    l.fx.highlight = highlight(&p, &text).unwrap_or(YELLOW);
    l.spacing = line_spacing(&p, &text, font_size, fmstore::pdf::LEADING);
    l.pitch = line_pitch(&p, &text);
    l.family = text_family(th, &p, &text);
    l.fonts = th.fonts.clone();
    l.font_faces = th.faces.clone();
    l.align = match p.enum_value(prop::TEXT_ALIGN) {
        Some(2) => 1,
        Some(3) => 2,
        _ => 0,
    };
    l.justify = p.enum_value(prop::TEXT_ALIGN) == Some(4);
    l.valign = p
        .enum_value(prop::VERTICAL_ALIGN)
        .map_or(default_valign(style.object_type), |v| v.clamp(0, 2) as u8);
    l
}

/// The vertical alignment of an object whose style and theme give none:
/// at the top for an edit box (LAY-08 §2.3, §2.6; PRN-02 F31, F35: fields
/// of 40 and 60 points in two themes), a drop-down list, a pop-up menu and a
/// drop-down calendar (FileMaker Pro 26.0.1 on a Mac) and a text object
/// (LAY-09 v1.9 §2.5, P14). 🔸 The other kinds were not measured: centred.
pub fn default_valign(object_type: u32) -> u8 {
    match object_type {
        61..=63 | 66 | 70 => 0,
        _ => 1,
    }
}

/// The padding (top, right, bottom, left) that BaseCraft gives by itself, in
/// a layout without a theme, as FileMaker's own themes do in a field of 12 pt
/// text (its Inspector; LAY-08 §2.6).
pub const PADDING: [f32; 4] = [3.0, 6.0, 2.0, 6.0];

/// The padding of an object on a layout without a theme: [`PADDING`], but 0
/// for a text object, and room for the icon of a list, a menu or a calendar.
pub fn default_padding(object_type: u32) -> [f32; 4] {
    match object_type {
        70 => [0.0; 4],
        62 | 63 | 66 => [PADDING[0], 17.0, PADDING[2], PADDING[3]],
        _ => PADDING,
    }
}

/// Where a theme's `.icon` and `.text` put a checkbox or radio button: how far
/// in its box stands, and how far from the box's left edge its text starts.
/// `None`: the theme doesn't say, or the style is another object's.
pub fn item(th: &Theme, style: &ObjectStyle, font_size: f64) -> Option<(f32, f32)> {
    if !matches!(style.object_type, 64 | 65) {
        return None;
    }
    let [icon, text] = [fmp12::theme::ICON, TEXT].map(|e| th.resolve(style, e, NORMAL));
    let pt = |p: &Props, id| p.length(id).map(|l| l.pt(font_size, 0.0) as f32);
    let left = pt(&icon, prop::LEFT).unwrap_or(0.0);
    let margin = pt(&text, prop::MARGIN + 3).unwrap_or(0.0);
    Some((left, pt(&text, prop::LEFT)? + margin - left))
}

/// How far a field's text stands from each side when the theme's `.text` has
/// a place of its own, as in all of FileMaker's own themes: that place and
/// its margins, each top, right, bottom, left, in points.
fn placed(object_type: u32, text: &Props, font_size: f64) -> Option<([f64; 4], [f64; 4])> {
    const ABSOLUTE: i64 = 3;
    let own = matches!(object_type, 61..=63 | 66 | 68)
        && text.enum_value(prop::POSITION) == Some(ABSOLUTE);
    let four = |first: u32| {
        [0, 1, 2, 3].map(|i| text.length(first + i).map_or(0.0, |x| x.pt(font_size, 0.0)))
    };
    own.then(|| (four(prop::TOP), four(prop::MARGIN)))
}

/// Where `style`'s text has a place of its own: that place and its margins
/// ([`text_room`] adds them up), each top, right, bottom, left, in points.
pub fn text_margins(th: &Theme, style: &ObjectStyle) -> Option<([f64; 4], [f64; 4])> {
    let size = th.resolve(style, SELF, NORMAL).length(prop::FONT_SIZE);
    let size = size.map_or(12.0, |x| x.pt(12.0, 12.0));
    placed(style.object_type, &th.resolve(style, TEXT, NORMAL), size)
}

/// The room a theme leaves for an object's text inside its border: top,
/// right, bottom, left. A field's text at a place of its own keeps that place
/// and its margins, and a padding around it moves nothing; else the padding
/// and the margins add up, and a theme that says neither leaves none
/// (FileMaker Pro 26.0.1 on a Mac, in five of its own themes; 🔸 a padding
/// and margins together).
pub fn text_room(object_type: u32, inner: &Props, text: &Props, font_size: f64) -> [f32; 4] {
    if let Some((place, margins)) = placed(object_type, text, font_size) {
        return [0, 1, 2, 3].map(|i| (place[i] + margins[i]) as f32);
    }
    let pt = |p: &Props, id| p.length(id).map(|x| x.pt(font_size, 0.0) as f32);
    let margins = matches!(object_type, 61..=63 | 66 | 68);
    [0, 1, 2, 3].map(|i| {
        let padding = pt(inner, prop::PADDING + i).unwrap_or_else(|| match object_type {
            60..=69 | 78..=80 => 0.0,
            _ => default_padding(object_type)[i as usize],
        });
        let margin = margins.then(|| pt(text, prop::MARGIN + i)).flatten();
        padding + margin.unwrap_or(0.0)
    })
}

/// What stays free inside an object's edge when no border is wider: 1 point
/// in a text object, an edit box, a list, a menu and a calendar (FileMaker
/// Pro 26.0.1 on a Mac, on screen and on paper).
pub fn least_inset(object_type: u32) -> f32 {
    match object_type {
        61..=63 | 66 | 68 | 70 => 1.0,
        _ => 0.0,
    }
}

/// The centre line of side `i` (top, right, bottom, left) of the box
/// (x, y, w, h), `inset` inside its edge: from the middle of one corner to
/// the middle of the next, `radii` in [`Look::radii`]' order; two points
/// between square corners.
pub fn side_path(
    (x, y, w, h): (f64, f64, f64, f64),
    radii: [f64; 4],
    i: usize,
    inset: f64,
) -> Vec<(f64, f64)> {
    // Corner k (top-right first) turns from the angle −90° + 90° k.
    let radii = fmstore::pdf::reduced_radii(w, h, radii);
    let arc = |k: usize, from: f64, to: f64| {
        let out = radii[k];
        let r = (out - inset).max(0.0);
        let (cx, cy) = (
            if k < 2 {
                x + w - out.max(inset)
            } else {
                x + out.max(inset)
            },
            if k == 1 || k == 2 {
                y + h - out.max(inset)
            } else {
                y + out.max(inset)
            },
        );
        let n = if r > 0.0 { 6 } else { 0 };
        (0..=n).map(move |j| {
            let t = from + (to - from) * f64::from(j) / f64::from(n.max(1));
            let a = (90.0 * (k as f64 - 1.0 + t)).to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        })
    };
    let from = (i + 3) % 4;
    let mut pts: Vec<_> = arc(from, 0.5, 1.0).chain(arc(i, 0.0, 0.5)).collect();
    // Square corners: the line runs to the box's edge.
    let (dx, dy) = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][i];
    if radii[from] <= inset
        && let Some(p) = pts.first_mut()
    {
        *p = (p.0 - dx * inset, p.1 - dy * inset);
    }
    if radii[i] <= inset
        && let Some(p) = pts.last_mut()
    {
        *p = (p.0 + dx * inset, p.1 + dy * inset);
    }
    pts
}

/// The faces other than bold and italic an object's style sets on `.self`
/// or `.text`, as [`fmp12::layouts::face`] bits.
pub fn text_faces(own: &Props, text: &Props) -> u16 {
    use fmp12::layouts::face;
    let of = |p: &Props| {
        let is = |id, v, bit| if p.enum_value(id) == Some(v) { bit } else { 0 };
        let strike = p.enum_value(prop::STRIKETHROUGH).is_some_and(|v| v != 0);
        is(prop::UNDERLINE, 1, face::UNDERLINE)
            | is(prop::UNDERLINE, 2, face::WORD_UNDERLINE)
            | is(prop::UNDERLINE, 3, face::DOUBLE_UNDERLINE)
            | is(prop::FONT_STRETCH, 2, face::EXTEND)
            | is(prop::FONT_STRETCH, 3, face::CONDENSE)
            | is(prop::FONT_VARIANT, 2, face::SMALL_CAPS)
            | is(prop::TEXT_TRANSFORM, 2, face::UPPERCASE | face::LOWERCASE)
            | is(prop::TEXT_TRANSFORM, 3, face::UPPERCASE)
            | is(prop::TEXT_TRANSFORM, 4, face::LOWERCASE)
            | is(prop::GLYPH_VARIANT, 2, face::SUPERSCRIPT)
            | is(prop::GLYPH_VARIANT, 3, face::SUBSCRIPT)
            | if strike { face::STRIKETHROUGH } else { 0 }
    };
    let (own_faces, text_faces) = (of(own), of(text));
    // Of the choices that exclude each other, one: `.self`'s first, what
    // Format › Style sets.
    let groups = fmstore::styled::FACES.iter().map(|f| f.1);
    let set = groups.filter(|g| own_faces & g != 0).fold(0, |m, g| m | g);
    let mark = highlight(own, text).map_or(0, |_| face::HIGHLIGHT);
    own_faces | text_faces & !set | mark
}

/// The highlight colour (property 609) an object's style sets on `.self`
/// or `.text`.
pub fn highlight(own: &Props, text: &Props) -> Option<Color> {
    let of = |p: &Props| p.color(prop::HIGHLIGHT_COLOR).filter(|c| c.a > 0.0);
    of(own).or_else(|| of(text)).map(color)
}

/// An object's line spacing, in lines: 1 when its style sets none. LAY-04
/// v1.7 §2.12: a height in points is that of the lines of its
/// `font_size`, `line` times it apart when single.
pub fn line_spacing(own: &Props, text: &Props, font_size: f64, line: f64) -> f32 {
    let l = (own.length(prop::LINE_HEIGHT)).or_else(|| text.length(prop::LINE_HEIGHT));
    match l {
        Some(l) if l.unit == Unit::Line && l.value > 0.0 => l.value.clamp(0.1, 100.0) as f32,
        Some(l) if l.unit == Unit::Percent && l.value > 0.0 => {
            (l.value / 100.0).clamp(0.1, 100.0) as f32
        }
        Some(l) if l.unit == Unit::Pt && l.value > 0.0 && font_size > 0.0 => {
            (l.value / (font_size * line)).clamp(0.1, 100.0) as f32
        }
        _ => 1.0,
    }
}

/// How far apart an object's lines are, in points, when its style says so.
pub fn line_pitch(own: &Props, text: &Props) -> Option<f32> {
    (own.length(prop::LINE_HEIGHT))
        .or_else(|| text.length(prop::LINE_HEIGHT))
        .filter(|l| l.unit == Unit::Pt && l.value > 0.0)
        .map(|l| l.value as f32)
}

/// `s` in the case its [`fmp12::layouts::face`] bits draw.
// ponytail: small capitals are drawn as capitals.
pub fn cased(s: &str, f: u16) -> String {
    use fmp12::layouts::face;
    let title = face::UPPERCASE | face::LOWERCASE;
    if f & title == title {
        title_case(s)
    } else if f & (face::UPPERCASE | face::SMALL_CAPS) != 0 {
        s.to_uppercase()
    } else if f & face::LOWERCASE != 0 {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

/// *Nom propre*: each word's first letter upper case, the rest lower.
fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        start = !c.is_alphanumeric();
    }
    out
}

/// The family list a text is drawn in: the one its own properties (`text`,
/// `p`) name, else the file's first font, as FileMaker Pro 26 does on a Mac,
/// and Helvetica where that one is not installed.
/// 🔸 `None`, the default font, for the latter on the other systems.
pub fn text_family(th: &Theme, p: &Props, text: &Props) -> Option<String> {
    let named = [text, p]
        .iter()
        .find_map(|x| x.enum_value(prop::FONT_FAMILY));
    match named {
        Some(i) => family(&th.fonts, &th.faces, i + 128),
        None => family(&th.fonts, &th.faces, 128)
            .filter(|f| cfg!(target_os = "macos") || crate::fonts::installed(f)),
    }
}

/// The family list of font catalog id `id`, after the face it names where
/// that one is installed and not the family's regular one (FileMaker Pro 26
/// on a Mac; 🔸 the other systems).
pub fn family(
    fonts: &std::collections::BTreeMap<u32, String>,
    faces: &std::collections::BTreeMap<u32, String>,
    id: i64,
) -> Option<String> {
    let id = u32::try_from(id).ok()?;
    let list = fonts.get(&id).filter(|f| !f.is_empty())?;
    Some(match faces.get(&id) {
        Some(f) if crate::fonts::other_face(list, f) => format!("{f},{list}"),
        _ => list.clone(),
    })
}

/// An RGB colour (bytes) as a paint colour.
pub fn rgb(c: [u8; 3]) -> Color {
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A checkbox and its text stand where the theme puts them, whichever way
    /// it says it.
    #[test]
    fn a_checkbox_stands_where_the_theme_has_it() {
        use fmp12::theme::{ICON, Length, Unit};
        let len = |value, unit| Value::Length(Length { value, unit });
        let place = |object_type: u32, [left, margin, icon]: [Value; 3]| {
            let mut style = ObjectStyle {
                object_type,
                ..Default::default()
            };
            let text = [(prop::LEFT, left), (prop::MARGIN + 3, margin)];
            style.local.insert((TEXT, NORMAL), text.into());
            style
                .local
                .insert((ICON, NORMAL), [(prop::LEFT, icon)].into());
            resolve(Some(&Theme::default()), &style).item
        };
        // The box at the edge, its text an em and 3 points further.
        let (em, pt) = (len(1.0, Unit::Em), len(3.0, Unit::Pt));
        let first = [em, pt, len(0.0, Unit::Pt)];
        assert_eq!(place(64, first.clone()), Some((0.0, 15.0)));
        // Both 6 points in, the text a margin further.
        let six = || len(6.0, Unit::Pt);
        let second = [six(), len(1.5, Unit::Em), six()];
        assert_eq!(place(65, second), Some((6.0, 18.0)));
        // Not a drop-down list's text, nor without a word of the theme.
        assert_eq!(place(62, first), None);
        let style = ObjectStyle {
            object_type: 64,
            ..Default::default()
        };
        assert_eq!(resolve(Some(&Theme::default()), &style).item, None);
    }

    /// A field's text stands where the theme's `.text` has it, as in
    /// FileMaker's own themes, or where a padding has it; a theme that says
    /// neither leaves no room (FileMaker Pro 26.0.1 on a Mac).
    #[test]
    fn a_fields_text_stands_where_the_theme_has_it() {
        use fmp12::theme::{Length, Unit};
        type Rule = (u32, u32, Value);
        let room = |object_type, rules: &[Rule]| {
            let mut style = ObjectStyle {
                object_type,
                ..Default::default()
            };
            for (element, id, value) in rules {
                let own = style.local.entry((*element, NORMAL)).or_default();
                own.insert(*id, value.clone());
            }
            resolve(Some(&Theme::default()), &style).padding
        };
        let len = |value, unit| Value::Length(Length { value, unit });
        let mut rules: Vec<Rule> = (0..4)
            .map(|i| {
                let margin = 0.25 * f64::from(i + 1);
                (TEXT, prop::MARGIN + i, len(margin, Unit::Em))
            })
            .collect();
        assert_eq!(room(61, &rules), [3.0, 6.0, 9.0, 12.0]);
        rules.push((INNER_BORDER, prop::PADDING, len(5.0, Unit::Pt)));
        assert_eq!(room(61, &rules), [8.0, 6.0, 9.0, 12.0]);
        // A text at a place of its own, here left of an icon: the padding
        // moves nothing.
        rules.push((TEXT, prop::POSITION, Value::Enum(3)));
        rules.push((TEXT, prop::TOP + 1, len(20.0, Unit::Pt)));
        assert_eq!(room(62, &rules), [3.0, 26.0, 9.0, 12.0]);
        // Margins grow with the text.
        rules.push((SELF, prop::FONT_SIZE, len(24.0, Unit::Pt)));
        assert_eq!(room(66, &rules), [6.0, 32.0, 18.0, 24.0]);
        for object_type in [61, 62, 63, 64, 65, 66, 67, 68, 79, 80] {
            assert_eq!(room(object_type, &[]), [0.0; 4]);
        }
        let style = ObjectStyle {
            object_type: 61,
            ..Default::default()
        };
        assert_eq!(resolve(None, &style).padding, PADDING);
    }

    /// font-family 64 = catalog id − 128, font-style 67 = 2 italic.
    #[test]
    fn family_and_italic() {
        let mut style = ObjectStyle::default();
        let own = style.local.entry((SELF, NORMAL)).or_default();
        own.insert(prop::FONT_FAMILY, Value::Enum(1));
        own.insert(prop::FONT_STYLE, Value::Enum(2));
        let theme = Theme {
            fonts: std::sync::Arc::new(
                [
                    (128, "Helvetica Neue".into()),
                    (129, "arial,sans-serif".into()),
                ]
                .into(),
            ),
            ..Default::default()
        };
        let l = resolve(Some(&theme), &style);
        assert_eq!(l.family.as_deref(), Some("arial,sans-serif"));
        assert!(l.italic);
        let of = |id| family(&l.fonts, &l.font_faces, id);
        assert_eq!(of(128).as_deref(), Some("Helvetica Neue"));
        assert_eq!(of(-1), None);
    }

    /// The face FileMaker Pro 26.0.1 on a Mac shows for a font's entry
    /// (family / face) and the text's own bold or italic, seen on 48 texts.
    /// One this computer does not have is left out.
    #[test]
    fn a_fonts_entry_names_its_face() {
        const SEEN: &str = "\
Helvetica Neue / HelveticaNeue = HelveticaNeue
Helvetica Neue / HelveticaNeue, bold = HelveticaNeue-Bold
Helvetica Neue / HelveticaNeue-Bold = HelveticaNeue-Bold
Helvetica Neue / HelveticaNeue-Bold, bold = HelveticaNeue-Bold
Helvetica Neue / HelveticaNeue-Bold, italic = HelveticaNeue-Italic
Helvetica Neue / HelveticaNeue-Light = HelveticaNeue-Light
Helvetica Neue / HelveticaNeue-Light, bold = HelveticaNeue-Bold
Helvetica Neue / HelveticaNeue-Light, italic = HelveticaNeue-Italic
Helvetica Neue / HelveticaNeue-LightItalic = HelveticaNeue-LightItalic
Helvetica Neue / HelveticaNeue-LightItalic, bold = HelveticaNeue-Bold
Helvetica Neue / HelveticaNeue-LightItalic, italic = HelveticaNeue-LightItalic
Helvetica Neue / HelveticaNeue-Medium = HelveticaNeue-Medium
Helvetica Neue / HelveticaNeue-MediumItalic, italic = HelveticaNeue-MediumItalic
Helvetica Neue / HelveticaNeue-CondensedBold, bold = HelveticaNeue-CondensedBold
Helvetica Neue / HelveticaNeue-CondensedBlack = HelveticaNeue-CondensedBlack
Helvetica Neue Light / HelveticaNeue-Light = HelveticaNeue-Light
HelveticaNeue / HelveticaNeue-Bold = HelveticaNeue-Bold
HelveticaNeue-Light / HelveticaNeue-Light, bold = HelveticaNeue-Bold
HelveticaNeue-Light / HelveticaNeue-Light, italic = HelveticaNeue-Italic
HelveticaNeue-Medium / HelveticaNeue-Medium, bold = HelveticaNeue-Bold
HelveticaNeue-Medium / HelveticaNeue-Medium, italic = HelveticaNeue-Italic
HelveticaNeue-Bold / HelveticaNeue-Bold = HelveticaNeue-Bold
HelveticaNeue-Bold / HelveticaNeue-Bold, bold = HelveticaNeue-Bold
HelveticaNeue-Bold / HelveticaNeue-Bold, italic = HelveticaNeue-Italic
HelveticaNeue-Italic / HelveticaNeue-Italic = HelveticaNeue-Italic
HelveticaNeue-Italic / HelveticaNeue-Italic, bold = HelveticaNeue-Bold
HelveticaNeue-Italic / HelveticaNeue-Italic, italic = HelveticaNeue-Italic
HelveticaNeue-CondensedBold / HelveticaNeue-CondensedBold = HelveticaNeue-CondensedBold
HelveticaNeue-CondensedBold / HelveticaNeue-CondensedBold, italic = HelveticaNeue-Italic
HelveticaNeue-Bold / Georgia = Georgia
Georgia / HelveticaNeue-Bold = HelveticaNeue-Bold
Georgia / NoSuchFont-Bold = Georgia
Georgia / Georgia-BoldItalic, bold = Georgia-BoldItalic
Georgia / Georgia-BoldItalic, italic = Georgia-BoldItalic
Georgia-Bold / Georgia-Bold, bold = Georgia-Bold
Georgia-BoldItalic / Georgia-BoldItalic = Georgia-BoldItalic
georgia-bold / georgia-bold = Georgia-Bold
NoSuchFont / Georgia-Bold = Georgia-Bold
NoSuchFont / Georgia-Bold, italic = Georgia-Italic
Avenir Next / AvenirNext-Regular, bold = AvenirNext-Bold
Avenir Next / AvenirNext-DemiBold = AvenirNext-DemiBold
Avenir Next / AvenirNext-DemiBold, bold = AvenirNext-DemiBold
Avenir Next / AvenirNext-Heavy, bold = AvenirNext-Heavy
Avenir Next / AvenirNext-UltraLight, bold = AvenirNext-Bold
AvenirNext-DemiBold / AvenirNext-DemiBold, bold = AvenirNext-DemiBold
ArialMT / ArialMT, bold = Arial-BoldMT
Courier New / CourierNewPS-BoldMT = CourierNewPS-BoldMT
HiraKakuProN-W3 / HiraKakuProN-W3 = HiraKakuProN-W3";
        let name = |f: &crate::fonts::Face| crate::fonts::postscript_name(f);
        for row in SEEN.lines() {
            let (entry, want) = row.split_once(" = ").unwrap();
            let there = crate::fonts::find(want, false, false);
            if there.and_then(|f| name(&f)).as_deref() != Some(want) {
                continue;
            }
            let (entry, style) = entry.split_once(", ").unwrap_or((entry, ""));
            let (font, face) = entry.split_once(" / ").unwrap();
            let of = |s: &str| [(128, s.to_string())].into();
            let list = family(&of(font), &of(face), 128).unwrap();
            let f = crate::fonts::find(&list, style == "bold", style == "italic").unwrap();
            assert_eq!(name(&f).as_deref(), Some(want), "{row}");
            assert!(!f.fake_bold && !f.fake_italic, "{row}");
        }
    }

    /// An object that names no font takes the file's first, if this computer
    /// has it. Else, on a Mac, the screen and the PDF alike take Helvetica, as
    /// FileMaker Pro 26 does.
    #[test]
    fn no_font_named_takes_the_files_first() {
        let first = |name: &str| {
            let fonts = [(128, name.to_string()), (129, "Other".into())];
            let theme = Theme {
                fonts: std::sync::Arc::new(fonts.into()),
                ..Default::default()
            };
            resolve(Some(&theme), &ObjectStyle::default()).family
        };
        let none = first("No Such Font");
        if cfg!(target_os = "macos") {
            let f = crate::fonts::find(&none.unwrap(), false, false).unwrap();
            assert_eq!(f.family, "Helvetica");
        } else {
            assert_eq!(none, None);
        }
        // Any font there is.
        if let Some(f) = crate::fonts::find("sans-serif", false, false) {
            assert_eq!(first(&f.family), Some(f.family));
        }
    }
}
