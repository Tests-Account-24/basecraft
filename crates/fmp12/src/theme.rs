//! Themes (`[6]`) and object styles. See `docs/FORMAT.md` §12.
//!
//! A theme compiles FileMaker's CSS into protobuf. Every style is a list of
//! rules, one per (element, state), each holding `{1: property id, value}`
//! entries. The same rule list is stored on each layout object as its local
//! style, so one decoder serves both.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::pb::{Field, MsgBuf};
use crate::{Chunk, Error, File, int_path, layouts::Layout, pb::Msg, text};

/// The object type of the style that all kinds of fields (61 to 68) share.
/// The Classic theme, which layouts from before FileMaker Pro 12 have, sets
/// their padding there: none.
const FIELDS: u32 = 60;

/// Elements (CSS pseudo-elements such as `.self`, `.text`).
pub const SELF: u32 = 1;
pub const INNER_BORDER: u32 = 2;
pub const TEXT: u32 = 3;
pub const ICON: u32 = 4;
/// `.dot`: a slide control's navigation dots.
pub const DOT: u32 = 26;
/// `.row`, `.row_alt` and `.row_active`: a portal's rows.
pub const ROW: u32 = 12;
pub const ROW_ALT: u32 = 13;
pub const ROW_ACTIVE: u32 = 28;

/// State `:normal`.
pub const NORMAL: u32 = 1;

/// Property ids used by most renderers. Full table: [`css_name`].
pub mod prop {
    /// `background-image`: a gradient ([`super::Value::gradient`]) or an image.
    pub const BACKGROUND_IMAGE: u32 = 1;
    pub const BACKGROUND_COLOR: u32 = 7;
    /// Border colour of the top side; right, bottom and left follow (21–23).
    pub const BORDER_COLOR: u32 = 20;
    /// Border style of the top side (`Enum`: 1 none, 2 hidden, 3 dotted,
    /// 4 dashed, 5 solid, 6 double); then 25–27.
    pub const BORDER_STYLE: u32 = 24;
    /// Border width of the top side; then 29–31.
    pub const BORDER_WIDTH: u32 = 28;
    /// Top-right corner radius (`Pair`); then bottom-right, bottom-left, top-left
    /// (checked in FileMaker's XML).
    pub const BORDER_RADIUS: u32 = 32;
    /// `Enum`: index into the font catalog, font id = 128 + value ([`super::fonts`]).
    pub const FONT_FAMILY: u32 = 64;
    /// `Enum`: 1 normal, 2 bold.
    pub const FONT_WEIGHT: u32 = 65;
    /// `font-stretch`, `Enum`: 2 wider, 3 narrower.
    pub const FONT_STRETCH: u32 = 66;
    /// `Enum`: 1 normal, 2 italic.
    pub const FONT_STYLE: u32 = 67;
    /// `font-variant`, `Enum`: 2 small-caps.
    pub const FONT_VARIANT: u32 = 68;
    pub const FONT_SIZE: u32 = 69;
    pub const COLOR: u32 = 70;
    pub const LINE_HEIGHT: u32 = 72;
    /// `Enum`: 1 left, 2 center, 3 right, 4 justify.
    pub const TEXT_ALIGN: u32 = 74;
    /// `Enum`: 1 none, 2 capitalize, 3 uppercase, 4 lowercase (LAY-04 v1.8
    /// §2.12.1; 🔸 1).
    pub const TEXT_TRANSFORM: u32 = 75;
    /// Padding top; then right, bottom, left (102–104).
    pub const PADDING: u32 = 101;
    /// Margin top; then right, bottom, left (106–108).
    pub const MARGIN: u32 = 105;
    /// The place from the top; then right, bottom, left (118–120).
    pub const TOP: u32 = 117;
    /// `Enum`: 0 top, 1 center, 2 bottom.
    pub const VERTICAL_ALIGN: u32 = 611;
    /// `-fm-strikethrough`, `Enum`: 0 off, other values on.
    pub const STRIKETHROUGH: u32 = 504;
    /// `-fm-underline`, `Enum`: 0 none, 1 underline, 2 word-underline,
    /// 3 double-underline.
    pub const UNDERLINE: u32 = 505;
    /// `-fm-glyph-variant`, `Enum`: 2 superscript, 3 subscript (LAY-04 v1.8
    /// §2.12.1; 🔸 1 normal).
    pub const GLYPH_VARIANT: u32 = 506;
    /// `-fm-highlight-color`.
    pub const HIGHLIGHT_COLOR: u32 = 609;
    /// `-fm-icon-color` (a button's icon colour, on the `.icon` element).
    pub const ICON_COLOR: u32 = 514;
    /// `box-shadow` ([`super::Value::Shadow`]): the outer one on `.self`,
    /// the inner one (inset) on `.inner_border`.
    pub const BOX_SHADOW: u32 = 122;
    /// `-fm-box-shadow-persist`: the values an unticked shadow keeps
    /// (LAY-08 v1.3.1 §2.8.1).
    pub const BOX_SHADOW_PERSIST: u32 = 618;
    /// `width` and `height` (a slide control's dot size, on `.dot`).
    pub const WIDTH: u32 = 109;
    pub const HEIGHT: u32 = 110;
    /// `left` (where a checkbox and its label stand, on `.icon` and `.text`).
    pub const LEFT: u32 = 120;
    /// 3 = absolute: at the place [`TOP`] and the next three name.
    pub const POSITION: u32 = 121;
}

/// CSS name of a property id, as found in FileMaker's theme files.
pub fn css_name(id: u32) -> Option<&'static str> {
    Some(match id {
        1 => "background-image",
        7 => "background-color",
        20 => "border-top-color",
        21 => "border-right-color",
        22 => "border-bottom-color",
        23 => "border-left-color",
        24 => "border-top-style",
        25 => "border-right-style",
        26 => "border-bottom-style",
        27 => "border-left-style",
        28 => "border-top-width",
        29 => "border-right-width",
        30 => "border-bottom-width",
        31 => "border-left-width",
        32 => "border-top-right-radius",
        33 => "border-bottom-right-radius",
        34 => "border-bottom-left-radius",
        35 => "border-top-left-radius",
        36 => "border-image-source",
        64 => "font-family",
        65 => "font-weight",
        66 => "font-stretch",
        67 => "font-style",
        68 => "font-variant",
        69 => "font-size",
        70 => "color",
        71 => "direction",
        72 => "line-height",
        73 => "block-progression",
        74 => "text-align",
        75 => "text-transform",
        100 => "display",
        101 => "padding-top",
        102 => "padding-right",
        103 => "padding-bottom",
        104 => "padding-left",
        105 => "margin-top",
        106 => "margin-right",
        107 => "margin-bottom",
        108 => "margin-left",
        109 => "width",
        110 => "height",
        117 => "top",
        118 => "right",
        119 => "bottom",
        120 => "left",
        121 => "position",
        122 => "box-shadow",
        123 => "box-sizing",
        124 => "vertical-align",
        500 => "-fm-digit-set",
        504 => "-fm-strikethrough",
        505 => "-fm-underline",
        506 => "-fm-glyph-variant",
        509 => "-fm-character-direction",
        512 => "-fm-use-default-appearance",
        513 => "-fm-icon",
        514 => "-fm-icon-color",
        515 => "-fm-tab-spacing",
        516 => "-fm-override-with-classic",
        602 => "-fm-fill-effect",
        609 => "-fm-highlight-color",
        610 => "-fm-portal-alt-background",
        611 => "-fm-text-vertical-align",
        612 => "-fm-tategaki",
        614 => "-fm-borders-between-reps",
        615 => "-fm-borders-baseline",
        616 => "-fm-body-alt-background",
        617 => "-fm-texty-field",
        618 => "-fm-box-shadow-persist",
        619 => "-fm-use-body-current-row-style",
        620 => "-fm-use-portal-current-row-style",
        621 => "-fm-icon-padding",
        625 => "-fm-grid-width",
        626 => "-fm-grid-height",
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    /// Unit 0, seen on zero lengths.
    None,
    Percent,
    Pt,
    Em,
    /// Multiple of the font's line height (`line-height: 1line`).
    Line,
    Other(u64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Length {
    pub value: f64,
    pub unit: Unit,
}

impl Length {
    /// The length in points, given the font size for `em` and the reference
    /// size for `%`.
    pub fn pt(&self, font_size: f64, percent_of: f64) -> f64 {
        match self.unit {
            Unit::Em | Unit::Line => self.value * font_size,
            Unit::Percent => self.value * percent_of / 100.0,
            _ => self.value,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    /// `#rrggbb` (alpha dropped).
    pub fn hex(&self) -> String {
        let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", c(self.r), c(self.g), c(self.b))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Wire field 3: keyword or integer (see the [`prop`] docs for values).
    Enum(i64),
    /// Wire field 5.
    Color(Rgba),
    /// Wire field 6.
    Length(Length),
    /// Wire field 13: two lengths (corner radius: horizontal, vertical).
    Pair(Length, Length),
    /// Wire field 19 (`box-shadow`).
    Shadow {
        inset: bool,
        color: Rgba,
        x: Length,
        y: Length,
        blur: Length,
        spread: Length,
    },
    /// `none` (an image or shadow message whose field 1 is 0).
    None,
    /// Any other wire field, undecoded.
    Raw(u32, Vec<u8>),
}

/// Properties of one rule, by property id.
pub type Props = BTreeMap<u32, Value>;
/// Rules of one style, keyed by (element, state).
pub type Rules = BTreeMap<(u32, u32), Props>;

fn color(m: &Msg) -> Rgba {
    let f = |i| m.f64(i).unwrap_or(0.0) as f32;
    Rgba {
        r: f(1),
        g: f(2),
        b: f(3),
        a: f(4),
    }
}

fn length(m: &Msg) -> Length {
    Length {
        value: m.f64(1).unwrap_or(0.0),
        unit: match m.uint(2).unwrap_or(0) {
            0 => Unit::None,
            1 => Unit::Percent,
            6 => Unit::Pt,
            7 => Unit::Em,
            9 => Unit::Line,
            u => Unit::Other(u),
        },
    }
}

fn value(field: u32, b: &[u8]) -> Value {
    let m = Msg::parse(b).unwrap_or_default();
    let len = |i| length(&m.msg(i).unwrap_or_default());
    match field {
        5 => Value::Color(color(&m)),
        6 => Value::Length(length(&m)),
        13 => Value::Pair(len(1), len(2)),
        12 | 18 | 19 if m.uint(1) == Some(0) => Value::None,
        19 => Value::Shadow {
            inset: m.uint(2) == Some(1),
            color: color(&m.msg(3).unwrap_or_default()),
            x: len(4),
            y: len(5),
            blur: len(6),
            spread: len(7),
        },
        _ => Value::Raw(field, b.to_vec()),
    }
}

/// A `linear-gradient` background (`background-image`, wire field 18:
/// `{1: 1, 2: {1: 1, 2: start, 3: end, repeated 6: stop}}`; a point is
/// `{1: {1: x, 2: y}}` as lengths, a stop `{1: position 0–1, 2: colour}`).
/// Read from a FileMaker 12-era file's buttons; other image kinds give `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub start: (Length, Length),
    pub end: (Length, Length),
    pub stops: Vec<(f32, Rgba)>,
}

impl Value {
    pub fn gradient(&self) -> Option<Gradient> {
        let Value::Raw(18, b) = self else { return None };
        let m = Msg::parse(b)?;
        let g = m.msg(2).filter(|_| m.uint(1) == Some(1))?;
        let point = |i| {
            let p = g.msg(i)?.msg(1)?;
            Some((length(&p.msg(1)?), length(&p.msg(2)?)))
        };
        let stops: Vec<_> = g
            .msgs(6)
            .map(|s| {
                (
                    s.f64(1).unwrap_or(0.0) as f32,
                    color(&s.msg(2).unwrap_or_default()),
                )
            })
            .collect();
        (!stops.is_empty()).then_some(Gradient {
            start: point(2)?,
            end: point(3)?,
            stops,
        })
    }
}

/// The value of a property message `{1: id, <wire field>: value}`.
fn prop_value(p: &Msg<'_>) -> Option<Value> {
    p.0.iter().find(|(f, _)| *f != 1).map(|(f, v)| match v {
        crate::pb::Value::Varint(x) => Value::Enum(*x as i64),
        crate::pb::Value::Bytes(b) => value(*f, b),
        _ => Value::Raw(*f, Vec::new()),
    })
}

/// Decodes a rule list: repeated `1: {1: element, 2: state, 3: {repeated 1: property}}`.
pub fn rules(b: &[u8]) -> Rules {
    let mut out = Rules::new();
    for r in Msg::parse(b).unwrap_or_default().msgs(1) {
        let key = (r.uint(1).unwrap_or(0) as u32, r.uint(2).unwrap_or(0) as u32);
        let props = out.entry(key).or_default();
        for p in r.msg(3).unwrap_or_default().msgs(1) {
            let Some(id) = p.uint(1) else { continue };
            if let Some(v) = prop_value(&p) {
                props.insert(id as u32, v);
            }
        }
    }
    out
}

/// The style message of a layout object (field 5), part (field 10) or
/// layout header (field 5): `{1: local rules, 2: named style, 3: object type}`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObjectStyle {
    pub object_type: u32,
    /// Named style, empty for the theme default.
    pub name: String,
    pub local: Rules,
}

impl ObjectStyle {
    pub fn parse(b: &[u8]) -> Self {
        let m = Msg::parse(b).unwrap_or_default();
        ObjectStyle {
            object_type: m.uint(3).unwrap_or(0) as u32,
            name: m.str(2).unwrap_or_default().to_string(),
            local: m.bytes(1).map(rules).unwrap_or_default(),
        }
    }

    /// Style of a layout's background: header field 5, local rules in field 7.
    pub fn of_layout(l: &Layout) -> Self {
        ObjectStyle {
            local: ObjectStyle::parse(&l.css_raw).local,
            ..ObjectStyle::parse(&l.style_raw)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Theme {
    /// Catalog id, referenced by layouts ([`crate::layouts::Layout::theme`]).
    pub number: u32,
    /// Display name, e.g. "Universal Touch".
    pub name: String,
    /// e.g. "com.filemaker.theme.universal_touch".
    pub id: String,
    /// Keyed by (object type, named style); the empty name is the default style.
    pub styles: BTreeMap<(u32, String), Rules>,
    /// The file's font catalog ([`fonts`]), which the font-family
    /// property and styled-text runs refer to.
    pub fonts: std::sync::Arc<BTreeMap<u32, String>>,
    /// The PostScript name of the face each of them names.
    pub faces: std::sync::Arc<BTreeMap<u32, String>>,
    /// The named styles' displayed names, by style key (LAY-04 v1.6
    /// §2.11: the name shown is the theme's, 5.4 of an object a copy).
    pub names: BTreeMap<String, String>,
    /// The points between two fields one under the other
    /// ([`fmstore::themes::field_spacing`]; 0 for BaseCraft's own themes).
    pub field_spacing: f64,
}

/// Layout `l`'s theme with the style changes and names the layout holds
/// until *Enreg. modif. dans thème* (LAY-04 v1.6 §2.11), each property
/// over the theme's.
// ponytail: clones the theme on each call while changes are pending; keep
// the merged theme with the layout if it shows in a profile.
pub fn of_layout<'a>(themes: &'a [Theme], l: &Layout) -> Option<Cow<'a, Theme>> {
    let t = themes.iter().find(|t| t.number == l.theme)?;
    if l.styles_raw.is_empty() && l.names_raw.is_empty() {
        return Some(Cow::Borrowed(t));
    }
    let mut t = t.clone();
    for (key, rules) in Theme::parse_styles(&l.styles_raw) {
        merge(t.styles.entry(key).or_default(), rules);
    }
    t.names.extend(fmstore::themes::style_names(&l.names_raw));
    Some(Cow::Owned(t))
}

fn merge(to: &mut Rules, over: Rules) {
    for (k, props) in over {
        to.entry(k).or_default().extend(props);
    }
}

impl Theme {
    /// Decodes the compiled style message: repeated 1 = default style
    /// `{1: type, 2: rules}`, repeated 2 = named style `{1: name, 2: rules, 3: type}`.
    /// A default with two types (`[32, 70]`, a text in a header; LAY-04 v1.9
    /// §2.13) is not the first one's own: left out.
    pub fn parse_styles(b: &[u8]) -> BTreeMap<(u32, String), Rules> {
        let m = Msg::parse(b).unwrap_or_default();
        let mut out = BTreeMap::new();
        for e in m.msgs(1).filter(|e| e.all(1).count() < 2) {
            let r = e.bytes(2).map(rules).unwrap_or_default();
            out.insert((e.uint(1).unwrap_or(0) as u32, String::new()), r);
        }
        for e in m.msgs(2) {
            let r = e.bytes(2).map(rules).unwrap_or_default();
            let name = e.str(1).unwrap_or_default().to_string();
            out.insert((e.uint(3).unwrap_or(0) as u32, name), r);
        }
        out
    }

    fn default_rules(&self, ty: u32) -> Option<&Rules> {
        let get = |t| self.styles.get(&(t, String::new()));
        // ponytail: sub-summary variants 101, 201… fall back to 100, 200 when
        // the theme lacks them; exact meaning of the variants is unknown.
        get(ty).or_else(|| (ty >= 100).then(|| get(ty - ty % 100)).flatten())
    }

    fn named_rules(&self, ty: u32, name: &str) -> Option<&Rules> {
        if name.is_empty() {
            return None;
        }
        // Part and shape styles are stored under a generic type (30, 54).
        self.styles.get(&(ty, name.to_string())).or_else(|| {
            self.styles
                .iter()
                .find(|((_, n), _)| n == name)
                .map(|(_, r)| r)
        })
    }

    /// Effective properties of `element` in `state`: what the theme says of
    /// every field ([`FIELDS`]) for one, its default for the object type,
    /// then the named style, then the object's local style. Within each
    /// layer the `:normal` rule applies first, then `state`.
    pub fn resolve(&self, style: &ObjectStyle, element: u32, state: u32) -> Props {
        let mut out = Props::new();
        let field = matches!(style.object_type, 61..=68);
        let layers = [
            field.then(|| self.default_rules(FIELDS)).flatten(),
            self.default_rules(style.object_type),
            self.named_rules(style.object_type, &style.name),
            Some(&style.local),
        ];
        for rules in layers.into_iter().flatten() {
            for s in [NORMAL, state] {
                if let Some(p) = rules.get(&(element, s)) {
                    out.extend(p.iter().map(|(k, v)| (*k, v.clone())));
                }
                if state == NORMAL {
                    break;
                }
            }
        }
        out
    }
}

/// The element row `n` of a portal in `style` is drawn with, `n` counted
/// from 0 at the first related record whatever the portal's initial row
/// (LAY-08 §2.5's portal, from row 2, tints its 1st, 3rd and 5th; VIS-01's,
/// from row 1, its 2nd), over
/// the portal's own box (LAY-02 §2.6's row states): [`ROW_ACTIVE`] for the
/// active one unless its state is off (`620`), [`ROW_ALT`] for every second
/// row with the alternate state on (`610`; VIS-01 §5: row 2 of 3), else
/// [`ROW`]. `None`: the theme has no look for it.
pub fn portal_row(theme: &Theme, style: &ObjectStyle, n: usize, active: bool) -> Option<u32> {
    let p = theme.resolve(style, SELF, NORMAL);
    let e = if active && p.enum_value(620) != Some(0) {
        ROW_ACTIVE
    } else if n % 2 == 1 && p.enum_value(610) == Some(1) {
        ROW_ALT
    } else {
        ROW
    };
    (!theme.resolve(style, e, NORMAL).is_empty()).then_some(e)
}

/// Typed lookups on resolved properties.
pub trait PropsExt {
    fn color(&self, id: u32) -> Option<Rgba>;
    fn length(&self, id: u32) -> Option<Length>;
    fn enum_value(&self, id: u32) -> Option<i64>;
}

impl PropsExt for Props {
    fn color(&self, id: u32) -> Option<Rgba> {
        match self.get(&id)? {
            Value::Color(c) => Some(*c),
            _ => None,
        }
    }
    fn length(&self, id: u32) -> Option<Length> {
        match self.get(&id)? {
            Value::Length(l) => Some(*l),
            _ => None,
        }
    }
    fn enum_value(&self, id: u32) -> Option<i64> {
        match self.get(&id)? {
            Value::Enum(v) => Some(*v),
            _ => None,
        }
    }
}

/// Themes of the file: `[6].[5].[n]` key 10 = name, 16 = id, 22 = compiled
/// styles, 23 = the styles' names; each a value, or a node of its pieces
/// (STO-04 §2.4).
pub fn themes(file: &File) -> Result<Vec<Theme>, Error> {
    // Per theme, the parts of those keys, by (key, part).
    type Parts = BTreeMap<(u32, u32), Vec<u8>>;
    let mut raw: BTreeMap<u32, Parts> = BTreeMap::new();
    let (mut fonts, mut faces) = (BTreeMap::new(), BTreeMap::new());
    file.walk_where(
        |a, _| a == 25 || a == 6,
        |path, c| {
            let (Some(p), Chunk::Kv { key, data }) = (int_path(path), c) else {
                return;
            };
            match p.as_slice() {
                [6, 5, n] => {
                    let parts = raw.entry(*n).or_default();
                    if let 10 | 16 | 22 | 23 = key {
                        parts.insert((*key, 1), data.to_vec());
                    }
                }
                [6, 5, n, k @ (10 | 16 | 22 | 23)] if *key >= 1 => {
                    let parts = raw.entry(*n).or_default();
                    parts.insert((*k, *key), data.to_vec());
                }
                p => {
                    font_text(&mut fonts, 16, p, *key, data);
                    font_text(&mut faces, 3, p, *key, data);
                }
            }
        },
    )?;
    let fonts = std::sync::Arc::new(font_texts(fonts));
    let faces = std::sync::Arc::new(font_texts(faces));
    Ok(raw
        .into_iter()
        .map(|(number, parts)| {
            let blob = |k: u32| -> Vec<u8> {
                let own = parts.iter().filter(|p| p.0.0 == k);
                own.flat_map(|p| p.1.iter().copied()).collect()
            };
            let (css, meta) = fmstore::themes::file_form(blob(22), blob(23));
            Theme {
                number,
                styles: Theme::parse_styles(&css),
                names: fmstore::themes::style_names(&meta),
                fonts: fonts.clone(),
                faces: faces.clone(),
                field_spacing: fmstore::themes::field_spacing(&meta).unwrap_or(0.0),
                name: text(&blob(10)),
                id: text(&blob(16)),
            }
        })
        .collect())
}

/// Adds to `fonts` a font's text `want` (key 16 its name, 3 its face), or
/// the next piece of it (they come in order), when `key` of path `p` holds one.
fn font_text(fonts: &mut BTreeMap<u32, Vec<u8>>, want: u32, p: &[u32], key: u32, data: &[u8]) {
    let id = match *p {
        [25, 5, id] if key == want => id,
        [25, 5, id, k] if k == want && key > 0 => id,
        _ => return,
    };
    fonts.entry(id).or_default().extend_from_slice(data);
}

fn font_texts(fonts: BTreeMap<u32, Vec<u8>>) -> BTreeMap<u32, String> {
    fonts.into_iter().map(|(id, b)| (id, text(&b))).collect()
}

/// Font catalog `[25].[5].[id]` key 16 = family name (ids start at 128).
pub fn fonts(file: &File) -> Result<BTreeMap<u32, String>, Error> {
    let mut out = BTreeMap::new();
    file.walk_where(
        |a, _| a == 25,
        |path, c| {
            if let (Some(p), Chunk::Kv { key, data }) = (int_path(path), c) {
                font_text(&mut out, 16, &p, *key, data);
            }
        },
    )?;
    Ok(font_texts(out))
}

fn unit_code(u: Unit) -> u64 {
    match u {
        Unit::None => 0,
        Unit::Percent => 1,
        Unit::Pt => 6,
        Unit::Em => 7,
        Unit::Line => 9,
        Unit::Other(x) => x,
    }
}

fn color_msg(c: &Rgba) -> MsgBuf {
    MsgBuf(vec![
        (1, Field::F32(c.r)),
        (2, Field::F32(c.g)),
        (3, Field::F32(c.b)),
        (4, Field::F32(c.a)),
    ])
}

fn length_msg(l: &Length) -> MsgBuf {
    MsgBuf(vec![
        (1, Field::F64(l.value)),
        (2, Field::Varint(unit_code(l.unit))),
        (3, Field::Varint(0)),
    ])
}

/// Property entry `{1: id, value field}`; `None` for values this writer
/// does not encode (raw, `none` other than a shadow's or a gradient's).
fn prop_msg(id: u32, v: &Value) -> Option<MsgBuf> {
    let mut m = MsgBuf(vec![(1, Field::Varint(id as u64))]);
    match v {
        Value::Enum(x) => m.0.push((3, Field::Varint(*x as u64))),
        Value::Color(c) => m.set_msg(5, &color_msg(c)),
        Value::Length(l) => m.set_msg(6, &length_msg(l)),
        Value::Pair(a, b) => {
            let mut p = MsgBuf::default();
            p.set_msg(1, &length_msg(a));
            p.set_msg(2, &length_msg(b));
            m.set_msg(13, &p);
        }
        Value::Shadow {
            inset,
            color,
            x,
            y,
            blur,
            spread,
        } => {
            let mut s = MsgBuf(vec![
                (1, Field::Varint(1)),
                (2, Field::Varint(u64::from(*inset))),
            ]);
            s.set_msg(3, &color_msg(color));
            for (i, l) in (4..).zip([x, y, blur, spread]) {
                s.set_msg(i, &length_msg(l));
            }
            m.set_msg(19, &s);
        }
        Value::None if id == prop::BOX_SHADOW => {
            m.set_msg(19, &MsgBuf(vec![(1, Field::Varint(0))]));
        }
        Value::None if id == prop::BACKGROUND_IMAGE => {
            m.set_msg(18, &MsgBuf(vec![(1, Field::Varint(0))]));
        }
        _ => return None,
    }
    Some(m)
}

/// `style_raw` (an object style message, §12) with a local property set
/// (`Some`) or removed (`None`) in the rule for (`element`, `state`). Other
/// rules and properties keep their bytes.
pub fn with_local_prop(
    style_raw: &[u8],
    element: u32,
    state: u32,
    id: u32,
    v: Option<&Value>,
) -> Vec<u8> {
    let mut style = MsgBuf::parse(style_raw).unwrap_or_default();
    let mut rules = style.msg(1);
    let is_rule = |b: &Field| match b {
        Field::Bytes(b) => {
            let m = Msg::parse(b).unwrap_or_default();
            m.uint(1) == Some(element as u64) && m.uint(2) == Some(state as u64)
        }
        _ => false,
    };
    let found = rules.0.iter().position(|(f, b)| *f == 1 && is_rule(b));
    let mut rule = match found {
        Some(i) => match &rules.0[i].1 {
            Field::Bytes(b) => MsgBuf::parse(b).unwrap_or_default(),
            _ => MsgBuf::default(),
        },
        None => MsgBuf(vec![
            (1, Field::Varint(element as u64)),
            (2, Field::Varint(state as u64)),
        ]),
    };
    let mut props = rule.msg(3);
    let pos = props.0.iter().position(|(f, b)| {
        *f == 1
            && matches!(b, Field::Bytes(b) if Msg::parse(b).and_then(|m| m.uint(1)) == Some(id as u64))
    });
    let new = v
        .and_then(|v| prop_msg(id, v))
        .map(|m| Field::Bytes(m.encode()));
    match (pos, new) {
        (Some(p), Some(n)) => props.0[p].1 = n,
        // In number order, as FileMaker stores them (LAY-04 T04, T09;
        // LAY-14 G04: 32–35 before 613).
        (None, Some(n)) => {
            let id_of = |b: &Field| match b {
                Field::Bytes(b) => Msg::parse(b).and_then(|m| m.uint(1)),
                _ => None,
            };
            let at = (props.0.iter())
                .position(|(f, b)| *f == 1 && id_of(b).is_some_and(|x| x > id as u64))
                .unwrap_or(props.0.len());
            props.0.insert(at, (1, n));
        }
        (Some(p), None) => {
            props.0.remove(p);
        }
        (None, None) => return style_raw.to_vec(),
    }
    rule.set_msg(3, &props);
    let rule = Field::Bytes(rule.encode());
    match found {
        Some(i) => rules.0[i].1 = rule,
        None => rules.0.push((1, rule)),
    }
    // The local rules come first in FileMaker's style messages.
    if style.get(1).is_none() {
        style.0.insert(0, (1, Field::Bytes(rules.encode())));
    } else {
        style.set_msg(1, &rules);
    }
    style.encode()
}

/// `style_raw` with named style `name` (CSS class, field 2) and its display
/// name (field 4, written twice as FileMaker does); an empty name selects
/// the theme default.
pub fn with_style_name(style_raw: &[u8], name: &str, display: &str) -> Vec<u8> {
    let mut style = MsgBuf::parse(style_raw).unwrap_or_default();
    style.remove(2);
    style.remove(4);
    if !name.is_empty() {
        // Field order as FileMaker writes it: 1 local, 2 name, 3 type, 4, 4.
        let at = style
            .0
            .iter()
            .position(|(f, _)| *f > 2)
            .unwrap_or(style.0.len());
        style
            .0
            .insert(at, (2, Field::Bytes(name.as_bytes().to_vec())));
        for _ in 0..2 {
            style.0.push((4, Field::Bytes(display.as_bytes().to_vec())));
        }
    }
    style.encode()
}

/// LAY-14 §2.4: the local overrides of an object style (field 1), what
/// *Copier le style de l'objet* and *Reproduire la mise en forme* copy.
pub fn local_rules(style_raw: &[u8]) -> Option<Vec<u8>> {
    MsgBuf::parse(style_raw)?.bytes(1).map(<[u8]>::to_vec)
}

/// LAY-14 §2.4: `style_raw` with the local overrides `rules` (from
/// [`local_rules`]); its named style, type and rotation (613) are kept.
pub fn with_local_rules(style_raw: &[u8], rules: Option<&[u8]>) -> Vec<u8> {
    let rotation = ObjectStyle::parse(style_raw)
        .local
        .get(&(SELF, NORMAL))
        .and_then(|p| p.get(&613).cloned());
    let mut style = MsgBuf::parse(style_raw).unwrap_or_default();
    style.remove(1);
    if let Some(r) = rules {
        style.0.insert(0, (1, Field::Bytes(r.to_vec())));
    }
    let out = style.encode();
    with_local_prop(&out, SELF, NORMAL, 613, rotation.as_ref())
}

/// Whether `block` of a list of local rules is for `state`.
fn of_state(block: &(u32, Field), state: u32) -> bool {
    matches!(block, (1, Field::Bytes(b))
        if Msg::parse(b).and_then(|m| m.uint(2)) == Some(u64::from(state)))
}

/// The local overrides of `style_raw` for `state` alone, every part's, the
/// rotation (613) left out: what the Inspector's *Copier l'état* copies.
pub fn state_rules(style_raw: &[u8], state: u32) -> Vec<u8> {
    let raw = with_local_prop(style_raw, SELF, NORMAL, 613, None);
    let mut rules = MsgBuf::parse(&raw).unwrap_or_default().msg(1);
    rules.0.retain(|r| of_state(r, state));
    rules.encode()
}

/// `style_raw` with its local overrides for `state` replaced by `copied`
/// ([`state_rules`] of any state); the other states' and the rotation kept.
pub fn with_state_rules(style_raw: &[u8], state: u32, copied: &[u8]) -> Vec<u8> {
    let mut rules = MsgBuf::parse(style_raw).unwrap_or_default().msg(1);
    rules.0.retain(|r| !of_state(r, state));
    let mut new = MsgBuf::parse(copied).unwrap_or_default().0;
    for (_, block) in &mut new {
        if let Field::Bytes(b) = block
            && let Some(mut m) = MsgBuf::parse(b)
        {
            m.set(2, Field::Varint(u64::from(state)));
            *b = m.encode();
        }
    }
    // The normal state's blocks come first, as FileMaker stores them.
    let at = if state == NORMAL { 0 } else { rules.0.len() };
    rules.0.splice(at..at, new);
    with_local_rules(style_raw, Some(&rules.encode()))
}

/// `style_raw` with object type `ty` (field 3), e.g. 62 when a field
/// becomes a drop-down list.
pub fn with_object_type(style_raw: &[u8], ty: u32) -> Vec<u8> {
    let mut style = MsgBuf::parse(style_raw).unwrap_or_default();
    style.set(3, Field::Varint(ty as u64));
    style.encode()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LAY-04 v1.9 §2.13: the header's fill (32) is not lost to the record
    /// of a text in a header (`[32, 70]`), before or after it.
    #[test]
    fn a_parts_fill_is_not_its_texts() {
        let fill = rule(1, 1, &[prop(7, 5, &rgba([0.2, 0.2, 0.2, 1.0]))]);
        let text = rule(1, 1, &[prop(70, 5, &rgba([1.0; 4]))]);
        let own = ld(1, &[vi(1, 32), ld(2, &fill)].concat());
        let inner = ld(1, &[vi(1, 32), vi(1, 70), ld(2, &text)].concat());
        for b in [[own.clone(), inner.clone()], [inner, own]] {
            let s = Theme::parse_styles(&b.concat());
            let p = &s[&(32, String::new())][&(SELF, NORMAL)];
            assert!(p.contains_key(&7) && !p.contains_key(&70));
            assert_eq!(s.len(), 1);
        }
    }

    /// Protobuf length-delimited field.
    fn ld(field: u32, body: &[u8]) -> Vec<u8> {
        let tag = field << 3 | 2;
        let mut v = if tag < 0x80 {
            vec![tag as u8]
        } else {
            vec![(tag as u8) | 0x80, (tag >> 7) as u8]
        };
        v.push(body.len() as u8);
        v.extend_from_slice(body);
        v
    }
    fn vi(field: u32, x: u8) -> Vec<u8> {
        vec![(field << 3) as u8, x]
    }
    fn rgba(c: [f32; 4]) -> Vec<u8> {
        let mut v = Vec::new();
        for (i, x) in c.iter().enumerate() {
            v.push(((i as u8 + 1) << 3) | 5);
            v.extend_from_slice(&x.to_le_bytes());
        }
        v
    }
    fn len(x: f64, unit: u8) -> Vec<u8> {
        let mut v = vec![0x09];
        v.extend_from_slice(&x.to_le_bytes());
        v.extend(vi(2, unit));
        v
    }
    fn prop(id: u8, field: u32, body: &[u8]) -> Vec<u8> {
        let mut p = vi(1, id);
        p.extend(if field == 3 {
            vi(3, body[0])
        } else {
            ld(field, body)
        });
        ld(1, &p)
    }
    fn rule(element: u8, state: u8, props: &[Vec<u8>]) -> Vec<u8> {
        let mut r = vi(1, element);
        r.extend(vi(2, state));
        r.extend(ld(3, &props.concat()));
        ld(1, &r)
    }

    #[test]
    fn decodes_values() {
        let r = rules(
            &[
                rule(
                    1,
                    1,
                    &[
                        prop(70, 5, &rgba([0.0, 0.478, 1.0, 1.0])),
                        prop(69, 6, &len(16.0, 6)),
                        prop(74, 3, &[2]),
                        prop(
                            32,
                            13,
                            &[ld(1, &len(50.0, 1)), ld(2, &len(50.0, 1))].concat(),
                        ),
                        prop(1, 18, &vi(1, 0)),
                    ],
                ),
                rule(3, 4, &[prop(101, 6, &len(0.75, 7))]),
            ]
            .concat(),
        );
        let p = &r[&(1, 1)];
        assert_eq!(p.color(prop::COLOR).unwrap().hex(), "#007aff");
        assert_eq!(
            p.length(prop::FONT_SIZE),
            Some(Length {
                value: 16.0,
                unit: Unit::Pt
            })
        );
        assert_eq!(p.enum_value(prop::TEXT_ALIGN), Some(2));
        let pct = Length {
            value: 50.0,
            unit: Unit::Percent,
        };
        assert_eq!(p[&32], Value::Pair(pct, pct));
        assert_eq!(p[&1], Value::None);
        assert_eq!(r[&(3, 4)].length(prop::PADDING).unwrap().unit, Unit::Em);
    }

    #[test]
    fn resolves_layers() {
        let white = rgba([1.0; 4]);
        let black = rgba([0.0, 0.0, 0.0, 1.0]);
        // default: white background, 12pt; pressed: black background
        let default = [
            rule(1, 1, &[prop(7, 5, &white), prop(69, 6, &len(12.0, 6))]),
            rule(1, 3, &[prop(7, 5, &black)]),
        ]
        .concat();
        // named "big": 20pt
        let named = rule(1, 1, &[prop(69, 6, &len(20.0, 6))]);
        let styles = [
            ld(1, &[vi(1, 80), ld(2, &default)].concat()),
            ld(2, &[ld(1, b"big"), ld(2, &named), vi(3, 80)].concat()),
        ]
        .concat();
        let theme = Theme {
            styles: Theme::parse_styles(&styles),
            ..Default::default()
        };
        // local: black text
        let local = rule(1, 1, &[prop(70, 5, &black)]);
        let obj = [ld(1, &local), ld(2, b"big"), vi(3, 80)].concat();
        let style = ObjectStyle::parse(&obj);
        assert_eq!(style.name, "big");
        let p = theme.resolve(&style, SELF, NORMAL);
        assert_eq!(p.color(prop::BACKGROUND_COLOR).unwrap().hex(), "#ffffff");
        assert_eq!(p.length(prop::FONT_SIZE).unwrap().value, 20.0);
        assert_eq!(p.color(prop::COLOR).unwrap().hex(), "#000000");
        let pressed = theme.resolve(&style, SELF, 3);
        assert_eq!(
            pressed.color(prop::BACKGROUND_COLOR).unwrap().hex(),
            "#000000"
        );
        // Unknown named style: theme default only.
        let plain = ObjectStyle {
            object_type: 80,
            ..Default::default()
        };
        assert_eq!(theme.resolve(&plain, SELF, NORMAL).len(), 2);
    }

    /// Every kind of field has what the theme says of them all, below its
    /// own style and the object's; a text has not. Each property counts for
    /// itself, in every state.
    #[test]
    fn fields_share_a_style() {
        const HOVER: u32 = 2;
        let (white, black) = (rgba([1.0; 4]), rgba([0.0, 0.0, 0.0, 1.0]));
        let pad = |x: f64| rule(2, 1, &[prop(101, 6, &len(x, 6)), prop(104, 6, &len(x, 6))]);
        let hover = |fill: &[u8]| rule(1, 2, &[prop(7, 5, fill)]);
        let of = |ty: u8, r: &[u8]| ld(1, &[vi(1, ty), ld(2, r)].concat());
        let fields = [pad(0.0), hover(&white)].concat();
        let calendar = [rule(2, 1, &[prop(104, 6, &len(5.0, 6))]), hover(&black)].concat();
        let text = rule(1, 1, &[prop(70, 5, &black)]);
        let theme = Theme {
            styles: Theme::parse_styles(
                &[
                    of(60, &fields),
                    of(61, &text),
                    of(66, &calendar),
                    of(70, &text),
                ]
                .concat(),
            ),
            ..Default::default()
        };
        let style = |object_type, local: &[u8]| ObjectStyle {
            object_type,
            local: rules(local),
            ..Default::default()
        };
        let padding = |object_type, local: &[u8]| {
            let inner = theme.resolve(&style(object_type, local), INNER_BORDER, NORMAL);
            [prop::PADDING, prop::PADDING + 3].map(|p| inner.length(p).map(|l| l.value))
        };
        let fill = |object_type, state| {
            let own = theme.resolve(&style(object_type, b""), SELF, state);
            own.color(prop::BACKGROUND_COLOR).map(|c| c.hex())
        };
        for kind in 61..=68 {
            // The calendar has a left padding and a fill of its own.
            let (left, over) = match kind {
                66 => (5.0, "#000000"),
                _ => (0.0, "#ffffff"),
            };
            assert_eq!(padding(kind, b""), [Some(0.0), Some(left)], "{kind}");
            assert_eq!(fill(kind, HOVER).as_deref(), Some(over), "{kind}");
            assert_eq!(fill(kind, NORMAL), None, "{kind}");
        }
        assert_eq!(padding(61, &pad(4.0)), [Some(4.0); 2]);
        assert_eq!((padding(70, b""), fill(70, HOVER)), ([None; 2], None));
    }

    #[test]
    fn writes_local_props_and_names() {
        let base = rule(1, 1, &[prop(75, 3, &[1])]);
        let style = [ld(1, &base), vi(3, 61)].concat();
        let red = Value::Color(Rgba {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        });
        let s = with_local_prop(&style, SELF, NORMAL, prop::BACKGROUND_COLOR, Some(&red));
        let o = ObjectStyle::parse(&s);
        assert_eq!(o.object_type, 61);
        let p = &o.local[&(SELF, NORMAL)];
        assert_eq!(p.color(prop::BACKGROUND_COLOR).unwrap().hex(), "#ff0000");
        assert_eq!(p.enum_value(75), Some(1));
        let pt2 = Length {
            value: 2.0,
            unit: Unit::Pt,
        };
        let s = with_local_prop(
            &s,
            TEXT,
            NORMAL,
            prop::BORDER_WIDTH,
            Some(&Value::Length(pt2)),
        );
        let o = ObjectStyle::parse(&s);
        assert_eq!(
            o.local[&(TEXT, NORMAL)].length(prop::BORDER_WIDTH),
            Some(pt2)
        );
        let s = with_local_prop(&s, SELF, NORMAL, prop::BACKGROUND_COLOR, None);
        let o = ObjectStyle::parse(&s);
        assert!(
            o.local[&(SELF, NORMAL)]
                .color(prop::BACKGROUND_COLOR)
                .is_none()
        );
        let s = with_style_name(&s, "small-primary-text", "Small | Primary");
        assert_eq!(ObjectStyle::parse(&s).name, "small-primary-text");
        assert_eq!(
            ObjectStyle::parse(&with_object_type(&s, 62)).object_type,
            62
        );
        assert_eq!(with_local_prop(&style, SELF, NORMAL, 7, None), style);
    }
}

#[cfg(test)]
mod gradient_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A top-to-bottom grey gradient (#DCDCDC → #808080), as FileMaker 12
    /// stored a button fill.
    #[test]
    fn linear_gradient() {
        let b = [
            8, 1, 18, 132, 1, 8, 1, 18, 34, 10, 30, 10, 13, 9, 0, 0, 0, 0, 0, 0, 57, 64, 16, 1, 24,
            0, 18, 13, 9, 0, 0, 0, 0, 0, 0, 0, 0, 16, 1, 24, 0, 16, 1, 26, 34, 10, 30, 10, 13, 9,
            0, 0, 0, 0, 0, 0, 57, 64, 16, 1, 24, 0, 18, 13, 9, 0, 0, 0, 0, 0, 0, 89, 64, 16, 1, 24,
            0, 16, 1, 50, 27, 13, 0, 0, 0, 0, 18, 20, 13, 145, 237, 92, 63, 21, 145, 237, 92, 63,
            29, 145, 237, 92, 63, 37, 0, 0, 128, 63, 50, 27, 13, 0, 0, 128, 63, 18, 20, 13, 18,
            131, 0, 63, 21, 18, 131, 0, 63, 29, 18, 131, 0, 63, 37, 0, 0, 128, 63,
        ];
        let g = Value::Raw(18, b.to_vec()).gradient().unwrap();
        assert_eq!((g.start.1.value, g.end.1.value), (0.0, 100.0));
        assert_eq!(g.start.0.value, g.end.0.value);
        assert_eq!(g.stops.len(), 2);
        assert!((g.stops[0].1.r - 0.863).abs() < 1e-3);
        assert!((g.stops[1].1.r - 0.502).abs() < 1e-3);
        assert_eq!(Value::Raw(12, vec![]).gradient(), None);
    }

    /// A state's overrides replace those of the same state alone, whatever
    /// state they were copied from; the rotation goes nowhere.
    #[test]
    fn state_rules_replace_one_state() {
        let num = |v| Value::Enum(v);
        let with = |s: &[u8], e, st, p, v| with_local_prop(s, e, st, p, Some(&num(v)));
        let from = with(&[], SELF, NORMAL, 613, 900);
        let from = with(&from, SELF, 2, prop::FONT_WEIGHT, 7);
        let from = with(&from, TEXT, 2, prop::FONT_WEIGHT, 4);
        let to = with(&[], SELF, NORMAL, prop::FONT_WEIGHT, 1);
        let to = with(&to, SELF, NORMAL, 613, 1800);
        let to = with(&to, SELF, 3, prop::TEXT_ALIGN, 2);
        let out = with_state_rules(&to, 3, &state_rules(&from, 2));
        let (was, now) = (ObjectStyle::parse(&to), ObjectStyle::parse(&out));
        assert_eq!(now.local[&(SELF, NORMAL)], was.local[&(SELF, NORMAL)]);
        let source = ObjectStyle::parse(&from).local;
        assert_eq!(now.local[&(SELF, 3)], source[&(SELF, 2)]);
        assert_eq!(now.local[&(TEXT, 3)], source[&(TEXT, 2)]);
        // A state without any clears the other's, the rotation kept.
        let out = with_state_rules(&to, NORMAL, &state_rules(&from, NORMAL));
        let own = &ObjectStyle::parse(&out).local[&(SELF, NORMAL)];
        assert_eq!(own.len(), 1);
        assert!(own.contains_key(&613));
    }
}
