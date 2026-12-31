//! LAY-04 v1.0 (measurable part): themes, object styles and fonts.
//!
//! - [`Theme`], [`read_theme_catalogue`], [`add_theme`], [`write_theme`]:
//!   the theme catalogue `06` (`0A` display name, `0B`, `0C` language,
//!   `0D` family, `0E` preview streams, `0F`, `10` internal id, `16` style
//!   data, `17` metadata, `18` previous id, `19`). Every key is kept raw,
//!   so a Claris theme round-trips untouched.
//! - [`basecraft_theme`]: BaseCraft's own default theme (own name, id,
//!   family, neutral values, no preview). [`crate::layouts::create_layout`]
//!   writes it when the file has no theme yet.
//! - `16` and `17` are written in FileMaker's form (docs/FORMAT.md §12)
//!   alone. BaseCraft 0.1.0 to 0.1.4 wrote its themes in a form of its own
//!   ([`decode_styles`]), and FileMaker shows a layout with such a theme as
//!   an empty page: they are read converted ([`file_form`]), and a save
//!   converts those of the file ([`repair_private_themes`]).
//! - [`ObjectStyle`]: an object's field 5 (5.1 local properties, 5.2 the
//!   `FM-` id, 5.3 class, 5.4 the name, written twice); [`style_class`];
//!   [`set_object_style`], [`set_local_bold`]. v1.2 §2.6: 5.1 is a list
//!   of override blocks `{1: part, 2: state, 3: properties}`
//!   ([`ObjectStyle::states`], [`PARTS`], [`STATES`]); (1, 1) keeps 613.
//! - v1.2 §2.7: [`without_local`] (*Restaurer modif. dans Style*, and a
//!   theme style applied), [`save_as_new_theme`] (*Enreg. sous nv
//!   thème…*), [`rename_theme`] (*Renommer thème…*).
//! - v1.4 §2.9, v1.6 §2.11, what a layout holds until its theme is
//!   saved: key `21` ([`with_deleted_style`], [`with_style_change`]) and
//!   key `17` ([`with_style_renamed`]); [`save_theme_changes`].
//! - [`Font`], [`read_fonts`], [`ensure_font`]: the font catalogue `19`.
//! - [`with_new_style`]: *Enreg. sous Nv style…*, held by the layout;
//!   [`save_style_to_theme`]: the same then *Enreg. modif. dans thème*,
//!   in one operation.
//! - ADD-02 v1.0: [`importable_themes`], [`import_themes`] (*Importer
//!   thèmes…*), [`ThemeDialog`] (*Modifier le thème*: begin / import /
//!   commit / cancel), [`fc03_now`]. No theme package: FileMaker's is
//!   not specified, and BaseCraft defines none yet.
//! - A layout's theme is [`crate::layouts::LayoutEntry::theme`] and
//!   [`crate::layouts::set_layout_theme`] (key `0B` = `01` + id).
//!
//! Choices, each 🔸 or silent in the spec:
//! - header `06/01`: `01/<sort key of 10>` = the id value
//!   ([`collation_key`], as in FileMaker 26's own files), `07/<id>` = every
//!   id ([`put_ids`]; fonts too); v1.3 §2.8: `00` = the last id (an id value, never
//!   lowered), `04` = the count (4 bytes), `18` = the default theme
//!   ([`set_default_theme`]); a theme also gets `D8`
//!   and its metadata; a new internal id's index key takes the place of
//!   the old one's (v1.4 §2.9);
//! - `16`, `17` and the `PNGf` stream are written as `00` = length then
//!   1 000-byte parts (any size); other preview streams as single values;
//! - our theme: `0B` = `00000006`, `0F` = `00000001`, language `fr`;
//!   `19` = a copy of `0B`;
//! - a file-personal theme's internal id is [`CUSTOM_ID_PREFIX`] + a GUID,
//!   its family [`CUSTOM_FAMILY`]; a second save keeps them;
//! - fonts: key `19/05/<2-byte id>` from `0000`; header `01/<sort key of
//!   the face, else the name>` = `02` + the 2-byte id, `04` = the last id
//!   (4 bytes); `02` = `0100`;
//! - the object flags are kept as read: bit `00400000` marks the objects
//!   selected when the layout was saved in layout mode (LAY-06 v1.7,
//!   [`crate::layouts::SELECTED_AT_SAVE`]), not local properties.

use std::collections::BTreeMap;

use crate::containers::{PNGF, Streams};
use crate::layouts::{
    self, Block, OBJ_BUTTON, OBJ_BUTTON_BAR, OBJ_FIELD, OBJ_LINE, OBJ_POPOVER, OBJ_POPOVER_BUTTON,
    OBJ_PORTAL, OBJ_RECTANGLE, OBJ_SLIDE_CONTROL, OBJ_SLIDE_PANEL, OBJ_TAB_CONTROL, OBJ_TAB_PANEL,
    OBJ_TEXT, OBJ_WEB_VIEWER, Object, Prop, Value,
};
use crate::scripts::{ScriptError, read_cut};
use crate::stream::{FullKey, Key};
use crate::tables::{
    Author, ENTRIES, HEADER, Items, NAME, NAME_INDEX, TableError, collation_key, commit, get,
    get_text, id_value, items, join, key_number, marker, new_uid, parse_id_value, parse_key_number,
    remove_under, set_text, touch,
};
use crate::tree::ItemKey;
use crate::update::Layout as Storage;

/// The theme catalogue `06`.
pub const THEMES: u8 = 0x06;
/// The font catalogue `19`.
pub const FONTS: u8 = 0x19;

const DISPLAY: u8 = 0x0A;
const K0B: u8 = 0x0B;
const LANGUAGE: u8 = 0x0C;
const FAMILY: u8 = 0x0D;
const PREVIEW: u8 = 0x0E;
const K0F: u8 = 0x0F;
const STYLE: u8 = 0x16;
const META: u8 = 0x17;
const PREVIOUS: u8 = 0x18;
const K19: u8 = 0x19;
const LAST: u8 = 0x04;
const IDS: u8 = 0x07;
const UID: u8 = 0xD8;
const FACE: u8 = 0x03;
const FONT_KIND: u8 = 0x02;
const PART: usize = 1000;

/// Style classes (field 5.3, §2.3; 50, 51 and 63–65 from LAY-02).
pub const CLASS_LINE: u64 = 50;
pub const CLASS_RECTANGLE: u64 = 51;
/// The named styles of the shapes (50 to 53).
pub const CLASS_SHAPES: u64 = 54;
pub const CLASS_FIELD: u64 = 61;
pub const CLASS_DROP_DOWN: u64 = 62;
pub const CLASS_POPUP: u64 = 63;
pub const CLASS_CHECKBOX: u64 = 64;
pub const CLASS_RADIO: u64 = 65;
pub const CLASS_CALENDAR: u64 = 66;
pub const CLASS_TEXT: u64 = 70;
pub const CLASS_BUTTON_BAR: u64 = 78;
pub const CLASS_SEGMENT: u64 = 79;
/// Buttons and popover buttons.
pub const CLASS_BUTTON: u64 = 80;
pub const CLASS_TAB_CONTROL: u64 = 81;
pub const CLASS_TAB_PANEL: u64 = 82;
pub const CLASS_PORTAL: u64 = 83;
pub const CLASS_CHART: u64 = 85;
pub const CLASS_WEB_VIEWER: u64 = 86;
pub const CLASS_POPOVER: u64 = 89;
pub const CLASS_SLIDE_CONTROL: u64 = 91;
pub const CLASS_SLIDE_PANEL: u64 = 92;

/// Property 64: the font, an id in catalogue `19`.
pub const PROP_FONT: u64 = 64;
/// Border colour, top; right, bottom, left follow (LAY-05 numbering).
pub const PROP_BORDER_COLOR: u64 = 20;
/// Border line, top: 1 none, 5 solid; then 25–27.
pub const PROP_BORDER_LINE: u64 = 24;
/// Border width, top, whole points; then 29–31.
pub const PROP_BORDER_WIDTH: u64 = 28;
/// Corner radius, top right, whole points; then 33–35.
pub const PROP_RADIUS: u64 = 32;
/// Property 613, always present in 5.1: the object's rotation in tenths
/// of a degree, 0 when not rotated (LAY-02 v1.7, LAY-06 v1.6 §2.5).
pub const PROP_ROTATION: u64 = 613;
/// The vertical alignment: 0 top, 1 centre, 2 bottom.
pub const PROP_VERTICAL_ALIGN: u64 = 611;

/// v1.2 §2.6: the parts (5.1 sub-field 1) of a field object, with their
/// CSS names.
pub const PART_SELF: u64 = 1;
pub const PART_INNER_BORDER: u64 = 2;
pub const PART_TEXT: u64 = 3;
pub const PART_BASELINE: u64 = 5;
pub const PART_REPEAT_BORDER: u64 = 6;
pub const PARTS: [(u64, &str); 5] = [
    (PART_SELF, "self"),
    (PART_INNER_BORDER, "inner_border"),
    (PART_TEXT, "text"),
    (PART_BASELINE, "baseline"),
    (PART_REPEAT_BORDER, "repeat_border"),
];
/// v1.2 §2.6: the states (5.1 sub-field 2), with their CSS names.
pub const STATE_NORMAL: u64 = 1;
pub const STATE_HOVER: u64 = 2;
pub const STATE_PRESSED: u64 = 3;
pub const STATE_FOCUS: u64 = 4;
pub const STATE_DROPTARGET: u64 = 15;
pub const STATE_PLACEHOLDER: u64 = 18;
pub const STATES: [(u64, &str); 6] = [
    (STATE_NORMAL, "normal"),
    (STATE_HOVER, "hover"),
    (STATE_PRESSED, "pressed"),
    (STATE_FOCUS, "focus"),
    (STATE_DROPTARGET, "droptarget"),
    (STATE_PLACEHOLDER, "placeholder"),
];

/// Field 2 of `16` and `17` as BaseCraft 0.1.0 to 0.1.4 wrote them.
const STYLE_MAGIC: &[u8] = b"BaseCraft styles 1";
pub const BASECRAFT_NAME: &str = "BaseCraft";
pub const BASECRAFT_ID: &str = "org.basecraft.theme.default";
pub const BASECRAFT_FAMILY: &str = "BaseCraft";
pub const CUSTOM_ID_PREFIX: &str = "org.basecraft.theme.custom.";
pub const CUSTOM_FAMILY: &str = "BaseCraft (custom)";

fn malformed(w: &'static str) -> ScriptError {
    ScriptError::Malformed(w)
}

/// The style class of a new object of `kind` (a segment is a button:
/// use [`CLASS_SEGMENT`]; a chart [`CLASS_CHART`]).
pub fn style_class(kind: u64) -> Option<u64> {
    Some(match kind {
        OBJ_FIELD => CLASS_FIELD,
        OBJ_TEXT => CLASS_TEXT,
        OBJ_LINE => CLASS_LINE,
        OBJ_RECTANGLE => CLASS_RECTANGLE,
        OBJ_PORTAL => CLASS_PORTAL,
        OBJ_BUTTON | OBJ_POPOVER_BUTTON => CLASS_BUTTON,
        OBJ_TAB_CONTROL => CLASS_TAB_CONTROL,
        OBJ_TAB_PANEL => CLASS_TAB_PANEL,
        OBJ_WEB_VIEWER => CLASS_WEB_VIEWER,
        OBJ_POPOVER => CLASS_POPOVER,
        OBJ_SLIDE_CONTROL => CLASS_SLIDE_CONTROL,
        OBJ_SLIDE_PANEL => CLASS_SLIDE_PANEL,
        OBJ_BUTTON_BAR => CLASS_BUTTON_BAR,
        _ => return None,
    })
}

// ---------------------------------------------------------------- props

/// A property list: repeated field 1 = `{1: n, 3: int}` / `{1: n, 5: colour}`,
/// other forms as [`Prop::Other`].
fn encode_props(props: &BTreeMap<u64, Prop>) -> Block {
    Block(
        props
            .iter()
            .map(|(&n, p)| (1, layouts::prop_block(n, p.clone())))
            .collect(),
    )
}

fn decode_props(b: &Block) -> Option<BTreeMap<u64, Prop>> {
    b.all(1)
        .map(|v| match v {
            Value::Bytes(p) => {
                let b = Block::decode(p)?;
                layouts::prop_of(&b).or_else(|| Some((b.int(1)?, Prop::Other(p.clone()))))
            }
            _ => None,
        })
        .collect()
}

fn nested(b: &Block) -> Value {
    Value::Bytes(b.encode())
}

// ---------------------------------------------------------------- field 5

/// An object's field 5 (§2.3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObjectStyle {
    /// 5.3.
    pub class: Option<u64>,
    /// 5.1's block (1, 1): `{1: {1: 1, 2: 1, 3: <list>}}`, LAY-05 numbers.
    pub local: BTreeMap<u64, Prop>,
    /// v1.2 §2.6: 5.1's other blocks, by (part, state), without 613.
    pub states: BTreeMap<(u64, u64), BTreeMap<u64, Prop>>,
    /// 5.2: `FM-` + GUID; `None` for the theme's default style.
    pub custom: Option<String>,
    /// 5.4: the custom style's name.
    pub name: Option<String>,
}

impl ObjectStyle {
    /// A new object's style: `class`, local `{613: 0}`.
    pub fn default_for(class: u64) -> Self {
        Self {
            class: Some(class),
            local: BTreeMap::from([(PROP_ROTATION, Prop::Int(0))]),
            states: BTreeMap::new(),
            custom: None,
            name: None,
        }
    }

    /// Field 5 of `record`; `None` without one, or when it does not decode.
    pub fn of(record: &Block) -> Option<Self> {
        let f = record.block(5)?;
        let text = |n| f.bytes(n).map(|b| String::from_utf8_lossy(b).into_owned());
        let (mut local, mut states) = (BTreeMap::new(), BTreeMap::new());
        for l in f.all(1) {
            for g in sub_blocks(l)?.iter().flat_map(|l| l.all(1)) {
                let g = sub_blocks(g)?.pop()?;
                let at = (g.int(1).unwrap_or(1), g.int(2).unwrap_or(1));
                let props = decode_props(&g.block(3).unwrap_or_default())?;
                match at {
                    (1, 1) => local.extend(props),
                    _ => states.entry(at).or_insert_with(BTreeMap::new).extend(props),
                }
            }
        }
        Some(Self {
            class: f.int(3),
            local,
            states,
            custom: text(2),
            name: text(4),
        })
    }

    /// The field 5 block: 1 (block (1, 1) first, then the others by part
    /// and state), 2, 3, then 4 twice (🔸).
    pub fn encode(&self) -> Block {
        let mut b = Block::default();
        if !self.local.is_empty() || !self.states.is_empty() {
            let blocks = std::iter::once(((1, 1), &self.local))
                .chain(self.states.iter().map(|(k, v)| (*k, v)))
                .map(|((part, state), props)| {
                    let mut g = Block(vec![(1, Value::Int(part)), (2, Value::Int(state))]);
                    g.0.push((3, nested(&encode_props(props))));
                    (1, nested(&g))
                })
                .collect();
            b.0.push((1, nested(&Block(blocks))));
        }
        if let Some(c) = &self.custom {
            b.0.push((2, Value::Bytes(c.as_bytes().to_vec())));
        }
        if let Some(c) = self.class {
            b.0.push((3, Value::Int(c)));
        }
        if let Some(n) = &self.name {
            for _ in 0..2 {
                b.0.push((4, Value::Bytes(n.as_bytes().to_vec())));
            }
        }
        b
    }

    /// Whether a local property other than 613 is set, in any block.
    pub fn has_local(&self) -> bool {
        self.local.keys().any(|&n| n != PROP_ROTATION)
            || self.states.values().any(|p| !p.is_empty())
    }

    /// LAY-06 v1.6 §2.5: entry 613, the rotation in tenths of a degree
    /// (counter-clockwise); 0 without it.
    pub fn rotation(&self) -> u64 {
        match self.local.get(&PROP_ROTATION) {
            Some(Prop::Int(r)) => *r,
            _ => 0,
        }
    }

    /// The style of an object's field 5 bytes `raw`.
    fn of_raw(raw: &[u8]) -> Option<Self> {
        Self::of(&Block(vec![(5, Value::Bytes(raw.to_vec()))]))
    }
}

/// A nested block's value decoded (one element, for `?` chains).
fn sub_blocks(v: &Value) -> Option<Vec<Block>> {
    match v {
        Value::Bytes(b) => Some(vec![Block::decode(b)?]),
        _ => None,
    }
}

/// v1.2 §2.7, *Restaurer modif. dans Style* and a theme style applied:
/// an object's field 5 bytes `raw` with its local overrides removed;
/// only the (1, 1) block with 613 is left, its value (the rotation)
/// kept. Works on any property form (Claris themes' lengths too).
pub fn without_local(raw: &[u8]) -> Vec<u8> {
    let Some(mut f) = Block::decode(raw) else {
        return raw.to_vec();
    };
    let mut rotation = None;
    for g in f.all(1).filter_map(sub_blocks).flatten() {
        for g in g.all(1).filter_map(sub_blocks).flatten() {
            if (g.int(1), g.int(2)) != (Some(1), Some(1)) {
                continue;
            }
            let props = g.block(3).unwrap_or_default();
            rotation = rotation.or_else(|| {
                (props.all(1).filter_map(sub_blocks).flatten())
                    .find(|p| p.int(1) == Some(PROP_ROTATION))
            });
        }
    }
    let rotation = rotation.map_or_else(
        || layouts::prop_block(PROP_ROTATION, Prop::Int(0)),
        |p| nested(&p),
    );
    let g = Block(vec![
        (1, Value::Int(1)),
        (2, Value::Int(1)),
        (3, nested(&Block(vec![(1, rotation)]))),
    ]);
    f.0.retain(|(n, _)| *n != 1);
    f.0.insert(0, (1, nested(&Block(vec![(1, nested(&g))]))));
    f.encode()
}

/// [`ObjectStyle::rotation`] of an object's field 5 bytes.
pub fn style_rotation(raw: &[u8]) -> u64 {
    ObjectStyle::of_raw(raw).map_or(0, |s| s.rotation())
}

/// An object's field 5 bytes `raw` with entry 613 set to `tenths`;
/// unchanged when they are not in the LAY-05 form.
pub fn with_rotation(raw: &[u8], tenths: u64) -> Vec<u8> {
    match ObjectStyle::of_raw(raw) {
        Some(mut s) => {
            s.local.insert(PROP_ROTATION, Prop::Int(tenths));
            s.encode().encode()
        }
        None => raw.to_vec(),
    }
}

/// [`ObjectStyle::of`] on an object's record.
pub fn object_style(o: &Object) -> Option<ObjectStyle> {
    ObjectStyle::of(&o.record)
}

fn put_object_style(
    m: &mut Items,
    e: &[Key],
    object: u32,
    style: &ObjectStyle,
) -> Result<(), ScriptError> {
    let mut objs = layouts::objects_of(m, e)?;
    let slot = layouts::record_slot(&mut objs.block, object).ok_or(TableError::NotFound(object))?;
    let mut r = Block::decode(slot).ok_or(malformed("object record"))?;
    r.set(5, nested(&style.encode()));
    *slot = r.encode();
    layouts::write_object_bytes(m, e, &objs.block.encode())
}

/// Writes `style` as `object`'s field 5 on layout `layout` (the flags
/// kept as read).
pub fn set_object_style(
    file: &mut Vec<u8>,
    layout: u32,
    object: u32,
    style: &ObjectStyle,
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    layouts::edit_layout(file, layout, who, storage, |m, e| {
        put_object_style(m, e, object, style)
    })
}

fn current_style(m: &Items, e: &[Key], object: u32) -> Result<ObjectStyle, ScriptError> {
    let objs = layouts::objects_of(m, e)?;
    let o = objs.get(object).ok_or(TableError::NotFound(object))?;
    match o.record.get(5) {
        Some(_) => ObjectStyle::of(&o.record).ok_or(malformed("object style")),
        None => Ok(ObjectStyle::default_for(
            style_class(o.kind).unwrap_or_default(),
        )),
    }
}

/// *Format › Style › Gras* (§2.3): with `Some((font, face))`, property
/// 65 = 2 and 64 = the face's id in `19` ([`ensure_font`]); with `None`,
/// both are removed.
pub fn set_local_bold(
    file: &mut Vec<u8>,
    layout: u32,
    object: u32,
    face: Option<(&str, &str)>,
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    layouts::edit_layout(file, layout, who, storage, |m, e| {
        let mut s = current_style(m, e, object)?;
        match face {
            Some((name, face)) => {
                let id = ensure_font_in(m, name, Some(face))?;
                s.local.insert(PROP_FONT, Prop::Int(u64::from(id)));
                s.local.insert(layouts::PROP_BOLD, Prop::Int(2));
            }
            None => {
                s.local.remove(&PROP_FONT);
                s.local.remove(&layouts::PROP_BOLD);
            }
        }
        s.local.entry(PROP_ROTATION).or_insert(Prop::Int(0));
        put_object_style(m, e, object, &s)
    })
}

// ---------------------------------------------------------------- 16, 17

/// A style of a theme, as BaseCraft 0.1.0 to 0.1.4 kept it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub class: u64,
    /// `FM-` + GUID; `None` for the class's default style.
    pub custom: Option<String>,
    pub name: Option<String>,
    /// Block (1, 1). An [`Prop::Int`] of a length (border widths
    /// [`PROP_BORDER_WIDTH`]…, radii [`PROP_RADIUS`]…, font size, padding
    /// to height) is in whole points.
    pub props: BTreeMap<u64, Prop>,
    /// v1.6 §2.11: override blocks saved into the style, in the form of
    /// an object's 5.1, over [`Style::props`]; empty for none.
    pub rules: Vec<u8>,
}

/// Reads a `16` BaseCraft 0.1.0 to 0.1.4 wrote: field 2 = the magic,
/// repeated field 1 = `{1: class, 2: `FM-` id, 3: property list, 4: name,
/// 5: override blocks}`; `None` for FileMaker's form.
fn decode_styles(v: &[u8]) -> Option<Vec<Style>> {
    let b = Block::decode(v)?;
    (b.bytes(2)? == STYLE_MAGIC).then_some(())?;
    let text = |r: &Block, n| r.bytes(n).map(|b| String::from_utf8_lossy(b).into_owned());
    b.all(1)
        .map(|v| {
            let Value::Bytes(r) = v else { return None };
            let r = Block::decode(r)?;
            Some(Style {
                class: r.int(1)?,
                custom: text(&r, 2),
                name: text(&r, 4),
                props: decode_props(&r.block(3)?)?,
                rules: r.bytes(5).unwrap_or_default().to_vec(),
            })
        })
        .collect()
}

/// A length `{1: value, 2: unit, 3: 0}`; units as docs/FORMAT.md §12.
fn length(value: f64, unit: u64) -> Block {
    Block(vec![
        (1, Value::Float(value)),
        (2, Value::Int(unit)),
        (3, Value::Int(0)),
    ])
}
const PERCENT: u64 = 1;
const PT: u64 = 6;
const EM: u64 = 7;
const LINE: u64 = 9;

/// The property `{1: n, field: value}`.
fn prop_as(n: u64, field: u8, value: &Block) -> Value {
    nested(&Block(vec![(1, Value::Int(n)), (field, nested(value))]))
}

fn length_prop(n: u64, value: f64, unit: u64) -> Value {
    prop_as(n, 6, &length(value, unit))
}

fn int_prop(n: u64, v: u64) -> Value {
    layouts::prop_block(n, Prop::Int(v))
}

fn color_prop(n: u64, c: [f64; 4]) -> Value {
    layouts::prop_block(n, Prop::Color(c))
}

/// Property `n` of [`Style::props`] in FileMaker's form.
fn style_prop(n: u64, p: &Prop) -> Value {
    match (n, p) {
        (PROP_RADIUS..=35, &Prop::Int(v)) => {
            let l = nested(&length(v as f64, PT));
            prop_as(n, 13, &Block(vec![(1, l.clone()), (2, l)]))
        }
        (PROP_BORDER_WIDTH..=31 | 69 | 101..=110, &Prop::Int(v)) => length_prop(n, v as f64, PT),
        _ => layouts::prop_block(n, p.clone()),
    }
}

/// The override blocks `{1: part, 2: state, 3: properties}`.
fn rule_blocks(rules: Vec<(u64, u64, Vec<Value>)>) -> Block {
    let block = |(part, state, props): (u64, u64, Vec<Value>)| {
        let props = Block(props.into_iter().map(|p| (1, p)).collect());
        let at = [(1, Value::Int(part)), (2, Value::Int(state))];
        (
            1,
            nested(&Block([&at[..], &[(3, nested(&props))]].concat())),
        )
    };
    Block(rules.into_iter().map(block).collect())
}

/// What the default style of `class` needs in FileMaker beside
/// [`neutral_styles`]: the properties `org.basecraft.theme.plain` gives it
/// (`fmp12/examples/mkblank.rs`; FileMaker draws no text without the
/// `.text` box, and nothing of a field control without its rules), with
/// the values BaseCraft draws when a style has none.
/// 🔸 Not the font (64): BaseCraft draws its own where there is none.
fn needed_rules(class: u64) -> Vec<(u64, u64, Vec<Value>)> {
    const ICON: u64 = 4;
    const CHECKED: u64 = 7;
    const BLACK: [f64; 4] = [0.0, 0.0, 0.0, 1.0];
    // Top, right, bottom, position absolute, border-box.
    let absolute = |right: f64| {
        vec![
            length_prop(117, 0.0, PT),
            length_prop(118, right, PT),
            length_prop(119, 0.0, PT),
            int_prop(121, 3),
            int_prop(123, 1),
        ]
    };
    let mut own = vec![
        int_prop(67, 1),
        length_prop(69, 12.0, PT),
        color_prop(70, BLACK),
        length_prop(72, 1.0, LINE),
        int_prop(74, 1),
    ];
    let full = |sides: &[u64]| {
        let mut p: Vec<Value> = (sides.iter().map(|&n| length_prop(n, 100.0, PERCENT))).collect();
        p.push(int_prop(123, 1));
        (PART_TEXT, STATE_NORMAL, p)
    };
    let mut more = match class {
        20 => {
            own = vec![color_prop(layouts::PROP_FILL, [1.0; 4])];
            vec![]
        }
        // The parts: the layout's background shows.
        32 | 34 | 38 | 40 => {
            own = vec![color_prop(layouts::PROP_FILL, [0.0; 4])];
            vec![]
        }
        CLASS_FIELD | CLASS_TEXT => vec![full(&[110])],
        // (A segment is a button.)
        CLASS_BUTTON | CLASS_SEGMENT => {
            own.push(int_prop(PROP_VERTICAL_ALIGN, 1));
            vec![full(&[109, 110])]
        }
        // An arrow, or a calendar, on the right.
        CLASS_DROP_DOWN | CLASS_POPUP | CLASS_CALENDAR => {
            let mut text = absolute(17.0);
            text.insert(3, length_prop(120, 0.0, PT));
            let mut icon = absolute(0.0);
            icon.insert(0, length_prop(109, 17.0, PT));
            icon.push(int_prop(513, if class == CLASS_CALENDAR { 3 } else { 2 }));
            icon.push(color_prop(514, BLACK));
            vec![(PART_TEXT, STATE_NORMAL, text), (ICON, STATE_NORMAL, icon)]
        }
        // A 1 em box on the left, with a mark when checked.
        CLASS_CHECKBOX | CLASS_RADIO => {
            let mut text = absolute(0.0);
            text.insert(0, length_prop(108, 0.33, EM));
            text.insert(4, length_prop(120, 1.0, EM));
            let grey = [0.6, 0.6, 0.6, 1.0];
            let mut icon = vec![color_prop(layouts::PROP_FILL, [1.0; 4])];
            icon.extend((20..24).map(|n| color_prop(n, grey)));
            icon.extend((24..28).map(|n| int_prop(n, 5)));
            icon.extend((28..32).map(|n| length_prop(n, 1.0, PT)));
            if class == CLASS_RADIO {
                let half = nested(&length(50.0, PERCENT));
                let pair = Block(vec![(1, half.clone()), (2, half)]);
                icon.extend((32..36).map(|n| prop_as(n, 13, &pair)));
            }
            icon.extend((101..105).map(|n| length_prop(n, 0.17, EM)));
            icon.extend([109, 110].map(|n| length_prop(n, 1.0, EM)));
            icon.push(length_prop(117, 0.1, EM));
            icon.extend([119, 120].map(|n| length_prop(n, 0.0, PT)));
            icon.extend([int_prop(121, 3), int_prop(123, 1)]);
            let mark = if class == CLASS_CHECKBOX { 6 } else { 5 };
            let mark = vec![int_prop(513, mark), color_prop(514, BLACK)];
            vec![
                (PART_TEXT, STATE_NORMAL, text),
                (ICON, STATE_NORMAL, icon),
                (ICON, CHECKED, mark),
            ]
        }
        _ => return vec![],
    };
    more.insert(0, (PART_SELF, STATE_NORMAL, own));
    more
}

/// `styles`, a `16` in FileMaker's form, with the looks BaseCraft gives by
/// itself where a theme names none: the room around a field's or button's
/// text, a line, tabs and a slide control's dots. FileMaker draws none of
/// them then (issue 62), so BaseCraft's own themes name them:
/// [`basecraft_theme`] and the blank file's (`fmp12/examples/mkblank.rs`).
pub fn with_own_looks(styles: &[u8]) -> Vec<u8> {
    let mut top = Block::decode(styles).unwrap_or_default();
    let classes = (CLASS_FIELD..=CLASS_CALENDAR).chain([
        CLASS_LINE,
        CLASS_SEGMENT,
        CLASS_BUTTON,
        CLASS_TAB_CONTROL,
        CLASS_TAB_PANEL,
        CLASS_SLIDE_CONTROL,
    ]);
    for class in classes {
        merge_style(&mut top, "", class, &rule_blocks(own_looks(class)));
    }
    top.encode()
}

/// What [`with_own_looks`] adds to the default style of `class`: what
/// BaseCraft draws there (`print::look`, `basecraft`'s main window).
fn own_looks(class: u64) -> Vec<(u64, u64, Vec<Value>)> {
    const ICON: u64 = 4;
    const CHECKED: u64 = 7;
    const TAB: u64 = 9;
    const TAB_ROOM: u64 = 10;
    const DOT: u64 = 26;
    const DOTS: u64 = 27;
    let grey = |g: f64| [g / 255.0, g / 255.0, g / 255.0, 1.0];
    let fill = |g: f64| color_prop(layouts::PROP_FILL, grey(g));
    let points = |list: &[(u64, f64)]| -> Vec<Value> {
        (list.iter().map(|&(n, v)| length_prop(n, v, PT))).collect()
    };
    // A solid border of 1 point.
    let edge = |g: f64| -> Vec<Value> {
        let sides = |n: u64| n..n + 4;
        (sides(PROP_BORDER_COLOR).map(|n| color_prop(n, grey(g))))
            .chain(sides(PROP_BORDER_LINE).map(|n| int_prop(n, 5)))
            .chain(sides(PROP_BORDER_WIDTH).map(|n| length_prop(n, 1.0, PT)))
            .collect()
    };
    // Top, right, bottom, left (`print::look::PADDING`).
    let room = || points(&[(101, 3.0), (102, 6.0), (103, 2.0), (104, 6.0)]);
    match class {
        CLASS_LINE => vec![(PART_SELF, STATE_NORMAL, edge(0.0))],
        // The same as a place of the text itself, left of the icon: a padding
        // makes FileMaker's icon smaller, and doesn't move the text, which
        // is `position: absolute` here ([`needed_rules`]).
        CLASS_DROP_DOWN | CLASS_POPUP | CLASS_CALENDAR => {
            let place = points(&[(117, 3.0), (118, 17.0), (119, 2.0), (120, 6.0)]);
            vec![(PART_TEXT, STATE_NORMAL, place)]
        }
        // The same as the places of each item's box and text.
        CLASS_CHECKBOX | CLASS_RADIO => vec![
            (PART_INNER_BORDER, STATE_NORMAL, room()),
            (
                PART_TEXT,
                STATE_NORMAL,
                vec![length_prop(108, 1.33, EM), length_prop(120, 6.0, PT)],
            ),
            (ICON, STATE_NORMAL, points(&[(120, 6.0)])),
        ],
        CLASS_FIELD | CLASS_SEGMENT | CLASS_BUTTON => {
            vec![(PART_INNER_BORDER, STATE_NORMAL, room())]
        }
        // The names on the tabs, and the tabs from the left.
        CLASS_TAB_CONTROL => {
            let names = vec![
                int_prop(67, 1),
                length_prop(69, 12.0, PT),
                color_prop(70, grey(110.0)),
                length_prop(72, 1.0, LINE),
                int_prop(74, 1),
                int_prop(515, 0),
            ];
            vec![
                (PART_SELF, STATE_NORMAL, names),
                (PART_SELF, CHECKED, vec![color_prop(70, grey(20.0))]),
            ]
        }
        CLASS_TAB_PANEL => {
            // FileMaker draws no name without its `.text` box.
            let name = || vec![length_prop(110, 100.0, PERCENT), int_prop(123, 1)];
            let mut tab = vec![fill(232.0)];
            tab.extend(edge(200.0));
            let around = [(101, 6.0), (102, 12.0), (103, 6.0), (104, 12.0)];
            vec![
                (PART_TEXT, STATE_NORMAL, name()),
                (PART_TEXT, STATE_HOVER, name()),
                (PART_TEXT, CHECKED, name()),
                (TAB, STATE_NORMAL, tab),
                (TAB, CHECKED, vec![fill(255.0)]),
                (TAB_ROOM, STATE_NORMAL, points(&around)),
            ]
        }
        CLASS_SLIDE_CONTROL => {
            let half = nested(&length(50.0, PERCENT));
            let round = Block(vec![(1, half.clone()), (2, half)]);
            let mut dot = vec![fill(190.0)];
            dot.extend((PROP_RADIUS..PROP_RADIUS + 4).map(|n| prop_as(n, 13, &round)));
            // 1.6 times their width apart.
            dot.extend(points(&[(108, 5.4), (109, 9.0), (110, 9.0)]));
            let mut dots = points(&[(110, 18.0), (118, 0.0), (119, 0.0), (120, 0.0)]);
            dots.extend([int_prop(121, 3), int_prop(123, 1)]);
            vec![
                (DOT, STATE_NORMAL, dot),
                (DOT, CHECKED, vec![fill(60.0)]),
                (DOTS, STATE_NORMAL, dots),
            ]
        }
        _ => vec![],
    }
}

/// `styles` as `16` and `17` in FileMaker's form (docs/FORMAT.md §12),
/// each default style with what FileMaker needs ([`needed_rules`]); `17`
/// is empty when no style has a name.
fn compiled(styles: &[Style]) -> (Vec<u8>, Vec<u8>) {
    let (mut top, mut names) = (Block::default(), Block::default());
    for class in [20, 32, 34, 38, 40, CLASS_DROP_DOWN, CLASS_CALENDAR]
        .into_iter()
        .chain(styles.iter().map(|s| s.class))
    {
        merge_style(&mut top, "", class, &rule_blocks(needed_rules(class)));
    }
    for s in styles {
        let key = s.custom.as_deref().unwrap_or_default();
        let class = if key.is_empty() {
            s.class
        } else {
            named_class(s.class)
        };
        let mut own: Vec<Value> = s.props.iter().map(|(&n, p)| style_prop(n, p)).collect();
        if key.is_empty() {
            // CSS draws no border without its line; BaseCraft a solid one.
            let sides = (0..4).filter(|i| {
                s.props.contains_key(&(PROP_BORDER_WIDTH + i))
                    && !s.props.contains_key(&(PROP_BORDER_LINE + i))
            });
            own.extend(sides.map(|i| int_prop(PROP_BORDER_LINE + i, 5)));
        }
        let own = rule_blocks(vec![(PART_SELF, STATE_NORMAL, own)]);
        merge_style(&mut top, key, class, &own);
        let saved = Block::decode(&s.rules).unwrap_or_default();
        merge_style(&mut top, key, class, &saved);
        if let Some(n) = s.name.as_ref().filter(|_| !key.is_empty()) {
            put_pair(&mut names, NAMED_STYLES, key, &text_value(n));
        }
    }
    (top.encode(), names.encode())
}

/// A theme's `16` and `17` in FileMaker's form: as stored, but for one
/// BaseCraft 0.1.0 to 0.1.4 wrote.
pub fn file_form(style: Vec<u8>, metadata: Vec<u8>) -> (Vec<u8>, Vec<u8>) {
    match decode_styles(&style) {
        Some(list) => compiled(&list),
        None => (style, metadata),
    }
}

/// Our neutral default styles: black text, bold and italic off, a white
/// fill on fields, none elsewhere; fields and portals get a 1 pt mid grey
/// border (fields a radius of 2), as [`crate::render::BASECRAFT_BORDER`].
pub fn neutral_styles() -> Vec<Style> {
    const CLASSES: [u64; 18] = [
        CLASS_LINE,
        CLASS_RECTANGLE,
        CLASS_FIELD,
        CLASS_POPUP,
        CLASS_CHECKBOX,
        CLASS_RADIO,
        CLASS_TEXT,
        CLASS_BUTTON_BAR,
        CLASS_SEGMENT,
        CLASS_BUTTON,
        CLASS_TAB_CONTROL,
        CLASS_TAB_PANEL,
        CLASS_PORTAL,
        CLASS_CHART,
        CLASS_WEB_VIEWER,
        CLASS_POPOVER,
        CLASS_SLIDE_CONTROL,
        CLASS_SLIDE_PANEL,
    ];
    CLASSES
        .iter()
        .map(|&class| {
            let field = (CLASS_FIELD..=CLASS_RADIO).contains(&class);
            let fill = if field { [1.0; 4] } else { [0.0; 4] };
            let mut props = BTreeMap::from([
                (layouts::PROP_FILL, Prop::Color(fill)),
                (layouts::PROP_BOLD, Prop::Int(1)),
                (layouts::PROP_ITALIC, Prop::Int(1)),
                (layouts::PROP_TEXT_COLOR, Prop::Color([0.0, 0.0, 0.0, 1.0])),
                (layouts::PROP_STRIKE, Prop::Int(0)),
                (layouts::PROP_UNDERLINE, Prop::Int(0)),
            ]);
            if field || class == CLASS_PORTAL {
                let grey = crate::render::BASECRAFT_BORDER.rgb;
                for side in 0..4 {
                    let c = Prop::Color([grey[0], grey[1], grey[2], 1.0]);
                    props.insert(PROP_BORDER_COLOR + side, c);
                    props.insert(PROP_BORDER_WIDTH + side, Prop::Int(1));
                    if field {
                        props.insert(PROP_RADIUS + side, Prop::Int(2));
                    }
                }
            }
            Style {
                class,
                custom: None,
                name: None,
                props,
                rules: Vec::new(),
            }
        })
        .collect()
}

// ---------------------------------------------------------------- 06

/// A theme entry `06/05/<id>` (§2.1), every key as stored.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Theme {
    pub id: u32,
    /// `0A`.
    pub name: String,
    /// `0B`, kept (🔸).
    pub k0b: Option<Vec<u8>>,
    /// `0C`.
    pub language: String,
    /// `0D`.
    pub family: String,
    /// `0E`: tag → bytes (`DPI_`, `FNAM`, `PNGf`, `SIZE`).
    pub preview: Streams,
    /// `0F`, kept (🔸).
    pub k0f: Option<Vec<u8>>,
    /// `10`.
    pub internal_id: String,
    /// `16`, in FileMaker's form ([`file_form`]).
    pub style: Vec<u8>,
    /// `17`, likewise.
    pub metadata: Vec<u8>,
    /// `18`: the base theme's internal id, on a file-personal theme.
    pub previous_id: Option<String>,
    /// `19`.
    pub k19: Option<Vec<u8>>,
}

impl Theme {
    /// Whether the theme was changed in this file (`18` present).
    pub fn personal(&self) -> bool {
        self.previous_id.is_some()
    }
}

/// BaseCraft's default theme (no preview).
pub fn basecraft_theme() -> Theme {
    let (style, metadata) = compiled(&neutral_styles());
    let style = with_own_looks(&style);
    Theme {
        id: 0,
        name: BASECRAFT_NAME.into(),
        k0b: Some(vec![0, 0, 0, 6]),
        language: "fr".into(),
        family: BASECRAFT_FAMILY.into(),
        preview: Streams::new(),
        k0f: Some(vec![0, 0, 0, 1]),
        internal_id: BASECRAFT_ID.into(),
        style,
        metadata,
        previous_id: None,
        k19: None,
    }
}

fn theme_base() -> Vec<Key> {
    vec![vec![THEMES]]
}

fn theme_entry(id: u32) -> Result<FullKey, ScriptError> {
    Ok(join(
        &theme_base(),
        &[&[ENTRIES], &key_number(id).ok_or(TableError::NoId)?],
    ))
}

/// `00` = 4-byte length, then 1 000-byte parts.
fn put_long(m: &mut Items, at: &[Key], b: &[u8]) -> Result<(), ScriptError> {
    remove_under(m, at);
    marker(m, at);
    let n = u32::try_from(b.len()).map_err(|_| malformed("long value"))?;
    m.insert(ItemKey::value(join(at, &[&[0]])), n.to_be_bytes().to_vec());
    for (i, p) in (1u32..).zip(b.chunks(PART)) {
        let k = key_number(i).ok_or(TableError::NoId)?;
        m.insert(ItemKey::value(join(at, &[&k])), p.to_vec());
    }
    Ok(())
}

/// The ids directly under `base/05`.
fn entry_keys(m: &Items, base: &[Key]) -> Vec<Key> {
    let e = join(base, &[&[ENTRIES]]);
    let mut out: Vec<Key> = m
        .keys()
        .filter(|k| k.full.len() > e.len() && k.full.starts_with(&e))
        .map(|k| k.full[e.len()].clone())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn theme_at(m: &Items, id: u32) -> Result<Theme, ScriptError> {
    let e = theme_entry(id)?;
    let raw = |k: u8| get(m, join(&e, &[&[k]])).cloned();
    let text = |k: u8| get_text(m, &join(&e, &[&[k]]));
    let p = join(&e, &[&[PREVIEW]]);
    let mut preview = Streams::new();
    for k in m
        .keys()
        .filter(|k| k.full.len() > p.len() && k.full.starts_with(&p))
    {
        if let Ok(tag) = <[u8; 4]>::try_from(k.full[p.len()].as_slice())
            && !preview.contains_key(&tag)
            && let Some(v) = read_cut(m, &join(&p, &[&tag]))?
        {
            preview.insert(tag, v);
        }
    }
    let long = |k: u8| Ok::<_, ScriptError>(read_cut(m, &join(&e, &[&[k]]))?.unwrap_or_default());
    let (style, metadata) = file_form(long(STYLE)?, long(META)?);
    Ok(Theme {
        id,
        name: text(DISPLAY).unwrap_or_default(),
        k0b: raw(K0B),
        language: text(LANGUAGE).unwrap_or_default(),
        family: text(FAMILY).unwrap_or_default(),
        preview,
        k0f: raw(K0F),
        internal_id: text(NAME).unwrap_or_default(),
        style,
        metadata,
        previous_id: text(PREVIOUS),
        k19: raw(K19),
    })
}

fn themes_of(m: &Items) -> Result<BTreeMap<u32, Theme>, ScriptError> {
    entry_keys(m, &theme_base())
        .iter()
        .filter_map(|k| parse_key_number(k))
        .map(|id| Ok((id, theme_at(m, id)?)))
        .collect()
}

/// Every theme of `06`, by id.
pub fn read_theme_catalogue(file: &[u8]) -> Result<BTreeMap<u32, Theme>, ScriptError> {
    themes_of(&crate::tables::items_under(file, &theme_base())?)
}

/// Writes `t` at `06/05/<t.id>` (its old keys replaced; `D8` kept or
/// made) and its name index key, `04`, metadata.
fn put_theme(m: &mut Items, t: &Theme, who: Author<'_>) -> Result<(), ScriptError> {
    let e = theme_entry(t.id)?;
    index(m, t.id, &t.internal_id)?;
    marker(m, &join(&theme_base(), &[&[ENTRIES]]));
    marker(m, &e);
    let texts = [
        (DISPLAY, Some(&t.name)),
        (LANGUAGE, Some(&t.language)),
        (FAMILY, Some(&t.family)),
        (NAME, Some(&t.internal_id)),
        (PREVIOUS, t.previous_id.as_ref()),
    ];
    for (k, v) in texts {
        set_text(m, &join(&e, &[&[k]]), v.map_or("", String::as_str)).map_err(TableError::from)?;
    }
    for (k, v) in [(K0B, &t.k0b), (K0F, &t.k0f), (K19, &t.k19)] {
        let at = ItemKey::value(join(&e, &[&[k]]));
        match v {
            Some(v) => m.insert(at, v.clone()),
            None => m.remove(&at),
        };
    }
    let p = join(&e, &[&[PREVIEW]]);
    remove_under(m, &p);
    if !t.preview.is_empty() {
        marker(m, &p);
        for (tag, v) in &t.preview {
            match *tag == PNGF {
                true => put_long(m, &join(&p, &[tag]), v)?,
                false => {
                    m.insert(ItemKey::value(join(&p, &[tag])), v.clone());
                }
            }
        }
    }
    put_styles(m, &e, t)?;
    m.entry(ItemKey::value(join(&e, &[&[UID]])))
        .or_insert_with(new_uid);
    touch(m, &e, who).map_err(TableError::from)?;
    Ok(())
}

/// Writes `t`'s `16` and `17` in its entry `e`; no `17` when it has none
/// (as `org.basecraft.theme.plain`).
fn put_styles(m: &mut Items, e: &[Key], t: &Theme) -> Result<(), ScriptError> {
    put_long(m, &join(e, &[&[STYLE]]), &t.style)?;
    let names = join(e, &[&[META]]);
    match t.metadata.is_empty() {
        true => remove_under(m, &names),
        false => put_long(m, &names, &t.metadata)?,
    }
    Ok(())
}

/// Rewrites in FileMaker's form the themes BaseCraft 0.1.0 to 0.1.4 wrote
/// in its own ([`file_form`]): their `16` and `17`, name index entry and
/// place in the header; their ids, names and style keys stay, so do the
/// layouts. Returns their number; `file` is untouched without any, or on
/// an error.
pub fn repair_private_themes(file: &mut Vec<u8>, storage: Storage) -> Result<usize, ScriptError> {
    let before = crate::tables::items_under(file, &theme_base())?;
    let mut m = before.clone();
    let mut n = 0;
    for (id, t) in themes_of(&before)? {
        let e = theme_entry(id)?;
        let raw = read_cut(&before, &join(&e, &[&[STYLE]]))?.unwrap_or_default();
        if decode_styles(&raw).is_none() {
            continue;
        }
        n += 1;
        put_styles(&mut m, &e, &t)?;
        unindex(&mut m, id)?;
        index(&mut m, id, &t.internal_id)?;
    }
    if n > 0 {
        put_header(&mut m)?;
        let mut out = file.clone();
        commit(&mut out, &before, &m, storage).map_err(TableError::from)?;
        *file = out;
    }
    Ok(n)
}

fn header_key(k: u8) -> FullKey {
    join(&theme_base(), &[&[HEADER], &[k]])
}

/// The last theme id given: `06/01/00` (v1.3 §2.8), `06/01/04` (as
/// files before v1.3 had it) and every entry.
fn last_theme_id(m: &Items) -> Result<u32, ScriptError> {
    let h00 = get(m, header_key(0)).and_then(|v| parse_id_value(v));
    let h04 = get(m, header_key(LAST))
        .and_then(|v| Some(u32::from_be_bytes(v.as_slice().try_into().ok()?)));
    Ok(themes_of(m)?
        .into_keys()
        .chain(h00)
        .chain(h04)
        .max()
        .unwrap_or(0))
}

/// The next free theme number: above every id ever given, so a deleted
/// theme's id is not given again (v1.3 §2.8, T22).
fn next_theme_id(m: &Items) -> Result<u32, ScriptError> {
    Ok(last_theme_id(m)? + 1)
}

/// `01/07` of the catalogue at `base`: one empty value per entry. With a
/// theme missing there, FileMaker 26 crashes in Save a Copy as XML.
fn put_ids(m: &mut Items, base: &[Key]) {
    let at = join(base, &[&[HEADER], &[IDS]]);
    remove_under(m, &at);
    marker(m, &at);
    for k in entry_keys(m, base) {
        m.insert(ItemKey::value(join(&at, &[&k])), Vec::new());
    }
}

/// Puts theme `id` in the name index under its identifier.
fn index(m: &mut Items, id: u32, internal_id: &str) -> Result<(), ScriptError> {
    let h = join(&theme_base(), &[&[HEADER]]);
    marker(m, &theme_base());
    marker(m, &h);
    marker(m, &join(&h, &[&[NAME_INDEX]]));
    m.insert(
        ItemKey::value(join(&h, &[&[NAME_INDEX], &collation_key(internal_id).0])),
        id_value(id).ok_or(TableError::NoId)?,
    );
    Ok(())
}

/// Removes theme `id` from the name index, whatever its key (BaseCraft
/// wrote another one before).
fn unindex(m: &mut Items, id: u32) -> Result<(), ScriptError> {
    let at = join(&theme_base(), &[&[HEADER], &[NAME_INDEX]]);
    let idv = id_value(id).ok_or(TableError::NoId)?;
    m.retain(|k, v| *v != idv || !k.full.starts_with(&at));
    Ok(())
}

/// v1.3 §2.8: header `06/01/00` = the last id given, as an [`id_value`]
/// (`0102`, `0103`; it never goes down), `04` = the number of themes, 4
/// bytes (`00000003`).
fn put_header(m: &mut Items) -> Result<(), ScriptError> {
    put_ids(m, &theme_base());
    let n = u32::try_from(entry_keys(m, &theme_base()).len()).map_err(|_| TableError::NoId)?;
    let last = id_value(last_theme_id(m)?).ok_or(TableError::NoId)?;
    m.insert(ItemKey::value(header_key(0)), last);
    m.insert(ItemKey::value(header_key(LAST)), n.to_be_bytes().to_vec());
    Ok(())
}

fn add_theme_in(m: &mut Items, t: &Theme, who: Author<'_>) -> Result<u32, ScriptError> {
    let id = next_theme_id(m)?;
    put_theme(m, &Theme { id, ..t.clone() }, who)?;
    put_header(m)?;
    Ok(id)
}

/// Adds `t` (its `id` ignored) as a new theme; returns its id.
pub fn add_theme(
    file: &mut Vec<u8>,
    t: &Theme,
    who: Author<'_>,
    storage: Storage,
) -> Result<u32, ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    let id = add_theme_in(&mut m, t, who)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(id)
}

/// Rewrites theme `t.id` with `t`.
pub fn write_theme(
    file: &mut Vec<u8>,
    t: &Theme,
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    put_theme(&mut m, t, who)?;
    if m != before {
        commit(file, &before, &m, storage).map_err(TableError::from)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- ADD-02

/// `FC03` for now (IO-07 v1.2 §2.5.1): a length byte, then the REC-04
/// timestamp index key, whole seconds. 🔸 UTC: the time zone is not
/// applied (as [`crate::runtime::system_clock`]).
pub fn fc03_now() -> Vec<u8> {
    let unix = i128::from(fmlocale::unix_now().as_secs());
    let day0 = i128::from(cal15::cal::serial(1970, 1, 1) - 1);
    let key = crate::index::timestamp_key(day0 * cal15::cal::DAY_MICROS + unix * 1_000_000);
    [&[key.len() as u8][..], &key].concat()
}

/// The themes *Importer thèmes* offers from `source` (ADD-02 §2.2):
/// its personal ([`Theme::personal`]) themes only.
pub fn importable_themes(source: &[u8]) -> Result<Vec<Theme>, ScriptError> {
    Ok(read_theme_catalogue(source)?
        .into_values()
        .filter(Theme::personal)
        .collect())
}

/// *Importer thèmes…* (ADD-02 §2.3): copies the personal themes `ids` of
/// `source` into `target`, each at the next free number; returns the new
/// numbers in order. Every key of the entry is copied as stored (`0A`…
/// `19`, `FC`, `FC01`, `FC02`, so `10` and `18` keep the theme's identity)
/// except `D8` (new) and `FC03` (now). Sub-nodes `0E`, `16`, `17` are
/// copied byte for byte (🔸 FileMaker re-serialises them), but the fonts
/// of `16` (property 64, LAY-04 §2.4), numbers of `source`'s catalogue
/// `19`: each is found in, or added to, `target`'s own. The name index
/// `06/01/01` and the header ([`put_header`]) follow. An empty `ids`
/// (OK greyed) or an id that is not a personal theme of `source` is
/// refused. 🔸 A theme whose `10` is already in `target` is added again,
/// and the name index then points at the new copy.
pub fn import_themes(
    source: &[u8],
    target: &mut Vec<u8>,
    ids: &[u32],
    _who: Author<'_>, // FC / FC01 / FC02 stay the source's (§2.3).
    storage: Storage,
) -> Result<Vec<u32>, ScriptError> {
    if ids.is_empty() {
        return Err(malformed("no theme chosen"));
    }
    let src = items(source)?;
    let offered = themes_of(&src)?;
    let fonts = fonts_of(&src);
    let before = items(target)?;
    let mut m = before.clone();
    let mut out = Vec::with_capacity(ids.len());
    for &sid in ids {
        let t = offered
            .get(&sid)
            .filter(|t| t.personal())
            .ok_or(TableError::NotFound(sid))?;
        let id = next_theme_id(&m)?;
        let from = theme_entry(sid)?;
        let to = theme_entry(id)?;
        marker(&mut m, &theme_base());
        marker(&mut m, &join(&theme_base(), &[&[ENTRIES]]));
        for (k, v) in src.range(ItemKey::marker(from.clone())..) {
            if !k.full.starts_with(&from) {
                break;
            }
            let mut k = k.clone();
            k.full.splice(..from.len(), to.iter().cloned());
            m.insert(k, v.clone());
        }
        let style = with_fonts(&t.style, &mut |f| {
            let Some(f) = u16::try_from(f).ok().and_then(|f| fonts.get(&f)) else {
                return Ok(None);
            };
            import_font(&mut m, f).map(|n| Some(u64::from(n)))
        })?;
        let t = Theme { style, ..t.clone() };
        put_styles(&mut m, &to, &t)?;
        m.insert(ItemKey::value(join(&to, &[&[UID]])), new_uid());
        m.insert(ItemKey::value(join(&to, &[&[0xFC, 3]])), fc03_now());
        index(&mut m, id, &t.internal_id)?;
        put_header(&mut m)?;
        out.push(id);
    }
    commit(target, &before, &m, storage).map_err(TableError::from)?;
    Ok(out)
}

/// `f` on each nested block of field `n` of `b`, stored again only when
/// it changed.
fn edit_nested(
    b: &mut Block,
    n: u8,
    f: &mut dyn FnMut(&mut Block) -> Result<(), ScriptError>,
) -> Result<(), ScriptError> {
    for (_, v) in b.0.iter_mut().filter(|x| x.0 == n) {
        let Some(mut x) = sub_block(v) else { continue };
        let was = x.clone();
        f(&mut x)?;
        if x != was {
            *v = nested(&x);
        }
    }
    Ok(())
}

/// A theme's style data with each font
/// (property 64) replaced by what `font` gives for it; `None` takes the
/// property out (a number with no font behind it would name another one
/// in another file).
fn with_fonts(
    raw: &[u8],
    font: &mut dyn FnMut(u64) -> Result<Option<u64>, ScriptError>,
) -> Result<Vec<u8>, ScriptError> {
    let Some(mut top) = Block::decode(raw) else {
        return Ok(raw.to_vec());
    };
    let mut props = |list: &mut Block| {
        edit_nested(list, 1, &mut |p| {
            if let (Some(PROP_FONT), Some(id)) = (p.int(1), p.int(3)) {
                match font(id)? {
                    Some(new) => p.set(3, Value::Int(new)),
                    None => p.0.clear(),
                }
            }
            Ok(())
        })?;
        list.0
            .retain(|(_, v)| !matches!(v, Value::Bytes(b) if b.is_empty()));
        Ok(())
    };
    for n in [1, 2] {
        edit_nested(&mut top, n, &mut |s| {
            edit_nested(s, 2, &mut |rules| {
                edit_nested(rules, 1, &mut |r| edit_nested(r, 3, &mut props))
            })
        })?;
    }
    Ok(top.encode())
}

/// Another file's font `f` in this file's catalogue `19`: its id.
fn import_font(m: &mut Items, f: &Font) -> Result<u16, ScriptError> {
    let had = fonts_of(m);
    let id = ensure_font_in(m, &f.name, f.face.as_deref())?;
    if let Some(kind) = f.kind.clone().filter(|_| !had.contains_key(&id)) {
        let e = join(&[vec![FONTS]], &[&[ENTRIES], &id.to_be_bytes()]);
        m.insert(ItemKey::value(join(&e, &[&[FONT_KIND]])), kind);
    }
    Ok(id)
}

/// The *Modifier le thème* dialog as a transaction (ADD-02 §2.2 item 4):
/// imports go to a working copy of the file; [`ThemeDialog::commit`]
/// (*OK*) writes it back and applies [`ThemeDialog::selected`] to the
/// current layout, [`ThemeDialog::cancel`] (*Annuler*) drops it.
#[derive(Debug, Clone)]
pub struct ThemeDialog {
    /// The file as the dialog sees it.
    pub work: Vec<u8>,
    /// The theme selected in the list: the last one imported.
    pub selected: Option<u32>,
}

impl ThemeDialog {
    /// Opens the dialog on `file`, with `current` (the layout's theme)
    /// selected.
    pub fn begin(file: &[u8], current: Option<u32>) -> Self {
        Self {
            work: file.to_vec(),
            selected: current,
        }
    }

    /// *Importer thèmes…* inside the dialog ([`import_themes`]); the last
    /// imported theme becomes the selection.
    pub fn import(
        &mut self,
        source: &[u8],
        ids: &[u32],
        who: Author<'_>,
        storage: Storage,
    ) -> Result<Vec<u32>, ScriptError> {
        let new = import_themes(source, &mut self.work, ids, who, storage)?;
        self.selected = new.last().copied().or(self.selected);
        Ok(new)
    }

    /// *OK*: `file` takes the imports, and `layout` (when given) the
    /// selected theme ([`crate::layouts::set_layout_theme`]).
    pub fn commit(
        self,
        file: &mut Vec<u8>,
        layout: Option<u32>,
        who: Author<'_>,
        storage: Storage,
    ) -> Result<(), ScriptError> {
        let mut work = self.work;
        if let (Some(l), Some(t)) = (layout, self.selected) {
            layouts::set_layout_theme(&mut work, l, t, who, storage)?;
        }
        *file = work;
        Ok(())
    }

    /// *Annuler*: nothing reaches the file.
    pub fn cancel(self) {}
}

/// The theme a new layout gets (LAY-04 v1.5 §2.10): the file's default
/// theme (`06/01` key `18`), else the lowest id in `06`, or our
/// [`basecraft_theme`] added to an empty catalogue.
pub(crate) fn layout_theme_in(m: &mut Items, who: Author<'_>) -> Result<u32, ScriptError> {
    match default_in(m)? {
        Some(id) => Ok(id),
        None => add_theme_in(m, &basecraft_theme(), who),
    }
}

// ---------------------------------------------------------------- 19

/// A font entry `19/05/<2-byte id>` (§2.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Font {
    pub id: u16,
    /// `10`.
    pub name: String,
    /// `03`.
    pub face: Option<String>,
    /// `02`: `0100` / `01FE` (🔸).
    pub kind: Option<Vec<u8>>,
}

fn fonts_of(m: &Items) -> BTreeMap<u16, Font> {
    let base = vec![vec![FONTS]];
    entry_keys(m, &base)
        .into_iter()
        .filter_map(|k| {
            let id = u16::from_be_bytes(k.as_slice().try_into().ok()?);
            let e = join(&base, &[&[ENTRIES], &k]);
            let font = Font {
                id,
                name: get_text(m, &join(&e, &[&[NAME]]))?,
                face: get_text(m, &join(&e, &[&[FACE]])),
                kind: get(m, join(&e, &[&[FONT_KIND]])).cloned(),
            };
            Some((id, font))
        })
        .collect()
}

/// The font catalogue `19`, by id.
pub fn read_fonts(file: &[u8]) -> Result<BTreeMap<u16, Font>, ScriptError> {
    Ok(fonts_of(&crate::tables::items_under(file, &[vec![FONTS]])?))
}

pub(crate) fn ensure_font_in(
    m: &mut Items,
    name: &str,
    face: Option<&str>,
) -> Result<u16, ScriptError> {
    let all = fonts_of(m);
    if let Some(f) = all
        .values()
        .find(|f| f.name == name && f.face.as_deref() == face)
    {
        return Ok(f.id);
    }
    let id = match all.keys().next_back() {
        Some(&n) => n.checked_add(1).ok_or(TableError::NoId)?,
        None => 0,
    };
    let base = vec![vec![FONTS]];
    let h = join(&base, &[&[HEADER]]);
    marker(m, &base);
    marker(m, &h);
    marker(m, &join(&h, &[&[NAME_INDEX]]));
    let key = id.to_be_bytes();
    m.insert(
        ItemKey::value(join(
            &h,
            &[&[NAME_INDEX], &collation_key(face.unwrap_or(name)).0],
        )),
        [&[2u8][..], &key].concat(),
    );
    m.insert(
        ItemKey::value(join(&h, &[&[LAST]])),
        u32::from(id).to_be_bytes().to_vec(),
    );
    marker(m, &join(&base, &[&[ENTRIES]]));
    let e = join(&base, &[&[ENTRIES], &key]);
    marker(m, &e);
    set_text(m, &join(&e, &[&[NAME]]), name).map_err(TableError::from)?;
    if let Some(f) = face {
        set_text(m, &join(&e, &[&[FACE]]), f).map_err(TableError::from)?;
    }
    m.insert(ItemKey::value(join(&e, &[&[FONT_KIND]])), vec![1, 0]);
    put_ids(m, &base);
    Ok(id)
}

/// The id of font `name` / `face` in `19`, added when missing.
pub fn ensure_font(
    file: &mut Vec<u8>,
    name: &str,
    face: Option<&str>,
    storage: Storage,
) -> Result<u16, ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    let id = ensure_font_in(&mut m, name, face)?;
    if m != before {
        commit(file, &before, &m, storage).map_err(TableError::from)?;
    }
    Ok(id)
}

// ---------------------------------------------------------------- §2.5

/// `FM-` + a new GUID in upper case with dashes.
pub fn new_style_id() -> String {
    format!("FM-{}", guid())
}

fn guid() -> String {
    let h: String = new_uid().iter().map(|b| format!("{b:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

/// What *Enreg. sous Nv style…* changes on a layout.
#[derive(Debug, Clone, PartialEq)]
pub struct NewStyle {
    /// The style's key: `FM-` + a GUID.
    pub key: String,
    /// The layout's key `21` with the style, and key `17` with its name.
    pub styles: Vec<u8>,
    pub names: Vec<u8>,
    /// The object's field 5: the style (5.2, 5.4), only its rotation left.
    pub object: Vec<u8>,
}

/// *Enreg. sous Nv style…* `name` (§2.5) for an object with field 5
/// `object` on a layout using theme `theme` and holding `styles` (key
/// `21`) and `names` (key `17`): the look of the style it had, then all
/// its overrides, every part and state, make a new style, which the
/// layout holds until the theme is saved, as any style change (§2.9,
/// §2.11). 🔸 The specification has no file with a new style pending; it
/// is written as key `21` holds a change to a style.
pub fn with_new_style(
    file: &[u8],
    theme: u32,
    (styles, names): (&[u8], &[u8]),
    object: &[u8],
    name: &str,
) -> Result<NewStyle, ScriptError> {
    let t = read_theme_catalogue(file)?
        .remove(&theme)
        .ok_or(TableError::NotFound(theme))?;
    new_style(t, (styles, names), object, name)
}

/// T26: a rectangle's named style is of class 54, the shapes'.
fn named_class(class: u64) -> u64 {
    match class {
        50..=53 => CLASS_SHAPES,
        c => c,
    }
}

fn new_style(
    mut t: Theme,
    (styles, names): (&[u8], &[u8]),
    object: &[u8],
    name: &str,
) -> Result<NewStyle, ScriptError> {
    let o = Block::decode(object).ok_or(malformed("object style"))?;
    let class = named_class(o.int(3).ok_or(malformed("object style"))?);
    apply_changes(&mut t, styles, names)?;
    let mut rules = o
        .bytes(2)
        .map_or_else(Block::default, |k| named_rules(&t, k, class));
    for over in o.all(1).filter_map(sub_block) {
        merge_rules(&mut rules, &over);
    }
    let key = new_style_id();
    let mut held = Block::decode(styles).ok_or(malformed("layout key 21"))?;
    merge_style(&mut held, &key, class, &rules);
    let mut o = Block::decode(&without_local(object)).ok_or(malformed("object style"))?;
    o.0.retain(|f| f.0 != 4);
    o.set(2, text_value(&key));
    o.0.extend([(4, text_value(name)), (4, text_value(name))]);
    Ok(NewStyle {
        styles: held.encode(),
        names: with_style_renamed(names, &key, name).ok_or(malformed("layout key 17"))?,
        object: o.encode(),
        key,
    })
}

/// The override blocks of `t`'s named style `key`, of `class` if there
/// are several.
fn named_rules(t: &Theme, key: &[u8], class: u64) -> Block {
    let top = Block::decode(&t.style).unwrap_or_default();
    let is = |b: &Block| b.bytes(1) == Some(key);
    find_nested(&top, 2, |b| is(b) && b.int(3) == Some(class))
        .or_else(|| find_nested(&top, 2, is))
        .and_then(|(_, s)| s.block(2))
        .unwrap_or_default()
}

/// *Restaurer modifications thème* for an object (field 5 `raw`) on a
/// style only the layout holds (`styles`, its key `21`): the style goes,
/// so its look comes back as the object's overrides, under those it has.
/// 🔸 What FileMaker does with such an object is not specified.
pub fn without_new_style(raw: &[u8], styles: &[u8]) -> Option<Vec<u8>> {
    let (o, held) = (Block::decode(raw)?, Block::decode(styles)?);
    let key = o.bytes(2)?;
    let (_, style) = find_nested(&held, 2, |b| b.bytes(1) == Some(key))?;
    let mut new = Block::decode(&without_local(raw))?;
    let mut rules = new.block(1)?;
    merge_rules(&mut rules, &style.block(2)?);
    for over in o.all(1).filter_map(sub_block) {
        merge_rules(&mut rules, &over);
    }
    new.set(1, nested(&rules));
    new.0.retain(|f| !matches!(f.0, 2 | 4));
    Some(new.encode())
}

/// Makes `t` the file's own, once (§2.5, §2.9): a new `10`, `18` = the
/// old one, `19` = `k19`, `0D` = [`CUSTOM_FAMILY`]; its name index entry
/// goes ([`put_theme`] writes the new one).
fn make_personal(m: &mut Items, t: &mut Theme, k19: Vec<u8>) -> Result<(), ScriptError> {
    if t.personal() {
        return Ok(());
    }
    unindex(m, t.id)?;
    let new = format!("{CUSTOM_ID_PREFIX}{}", guid());
    t.previous_id = Some(std::mem::replace(&mut t.internal_id, new));
    t.k19 = Some(k19);
    t.family = CUSTOM_FAMILY.into();
    Ok(())
}

/// [`with_new_style`] `name` on `object` of layout `layout`, then
/// *Enreg. modif. dans thème* (§2.5), on the layout's theme. The object's
/// flags are kept; the theme becomes file-personal (first save only) with
/// `16` / `17` rewritten; its id and `0A` are kept. Returns the style's
/// `FM-` id.
pub fn save_style_to_theme(
    file: &mut Vec<u8>,
    layout: u32,
    object: u32,
    name: &str,
    who: Author<'_>,
    storage: Storage,
) -> Result<String, ScriptError> {
    let mut out = String::new();
    layouts::edit_layout(file, layout, who, storage, |m, e| {
        let theme = get(m, join(e, &[&[K0B]]))
            .and_then(|v| parse_id_value(v))
            .ok_or(malformed("layout theme"))?;
        let mut t = theme_at(m, theme)?;
        let had = current_style(m, e, object)?.encode().encode();
        let new = new_style(t.clone(), (&[], &[]), &had, name)?;
        apply_changes(&mut t, &new.styles, &new.names)?;
        let k19 = t.k0b.clone().unwrap_or_else(|| vec![0, 0, 0, 6]);
        make_personal(m, &mut t, k19)?;
        put_theme(m, &t, who)?;
        let s = ObjectStyle::of_raw(&new.object).ok_or(malformed("object style"))?;
        put_object_style(m, e, object, &s)?;
        out = new.key;
        Ok(())
    })?;
    Ok(out)
}

// ---------------------------------------------------------------- §2.7

/// v1.2 §2.7 *Enreg. sous nv thème…* `name` from theme `from`: a new
/// entry, a copy of `from` with `0A` = `name`, `0D` = [`CUSTOM_FAMILY`],
/// `10` = a new identifier ([`CUSTOM_ID_PREFIX`] + a GUID, 63 bytes),
/// `18` = `from`'s identifier, `19` = a copy of `0B`, `0F` = `00000002`;
/// `16`, `17` and the preview copied. The header follows ([`put_header`],
/// a name index entry). Returns its id; switching
/// the current layout to it is the caller's ([`layouts::set_layout_theme`]),
/// the other layouts keep their theme.
pub fn save_as_new_theme(
    file: &mut Vec<u8>,
    from: u32,
    name: &str,
    who: Author<'_>,
    storage: Storage,
) -> Result<u32, ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    if !themes_of(&m)?.contains_key(&from) {
        return Err(TableError::NotFound(from).into());
    }
    let base = theme_at(&m, from)?;
    let t = Theme {
        name: name.into(),
        family: CUSTOM_FAMILY.into(),
        internal_id: format!("{CUSTOM_ID_PREFIX}{}", guid()),
        previous_id: Some(base.internal_id.clone()),
        k19: base.k0b.clone(),
        k0f: Some(vec![0, 0, 0, 2]),
        ..base
    };
    let id = add_theme_in(&mut m, &t, who)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(id)
}

/// v1.2 §2.7 *Renommer thème…* `name`: only `0A` changes, and the
/// entry's metadata (`FC`); the id, `10` and `18` stay.
pub fn rename_theme(
    file: &mut Vec<u8>,
    id: u32,
    name: &str,
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    if !themes_of(&m)?.contains_key(&id) {
        return Err(TableError::NotFound(id).into());
    }
    let e = theme_entry(id)?;
    set_text(&mut m, &join(&e, &[&[DISPLAY]]), name).map_err(TableError::from)?;
    touch(&mut m, &e, who).map_err(TableError::from)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

// ---------------------------------------------------------------- §2.8

/// v1.3 §2.8: header `06/01` key `18`.
const DEFAULT_THEME: u8 = 0x18;

/// v1.3 §2.8 *Thème par défaut*: `06/01/18` read as an id value; without
/// it (a file BaseCraft made) or its theme, the lowest theme id.
pub fn default_theme(file: &[u8]) -> Result<Option<u32>, ScriptError> {
    default_in(&items(file)?)
}

fn default_in(m: &Items) -> Result<Option<u32>, ScriptError> {
    let themes = themes_of(m)?;
    let set = get(m, header_key(DEFAULT_THEME))
        .and_then(|v| parse_id_value(v))
        .filter(|id| themes.contains_key(id));
    Ok(set.or(themes.into_keys().next()))
}

/// v1.3 §2.8 *Définir par défaut*: `06/01/18` = theme `id` (`0101` →
/// `0102`, T20). No layout changes theme.
pub fn set_default_theme(file: &mut Vec<u8>, id: u32, storage: Storage) -> Result<(), ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    if !themes_of(&m)?.contains_key(&id) {
        return Err(TableError::NotFound(id).into());
    }
    m.insert(
        ItemKey::value(header_key(DEFAULT_THEME)),
        id_value(id).ok_or(TableError::NoId)?,
    );
    if m != before {
        commit(file, &before, &m, storage).map_err(TableError::from)?;
    }
    Ok(())
}

/// The layouts of `file` in display order with their theme ids.
pub fn layout_themes(file: &[u8]) -> Result<Vec<(String, Option<u32>)>, ScriptError> {
    let all = layouts::read_layouts(file)?;
    Ok(layouts::read_layout_list(file)?
        .into_iter()
        .filter_map(|(id, name)| Some((name, all.get(&id)?.theme)))
        .collect())
}

/// v1.3 §2.8 *Dupliquer*: a copy of theme `from` named « <name> Copie »
/// (`suffix`), made in the file as *Enreg. sous nv thème…* makes one
/// ([`save_as_new_theme`]: its own `10`, `18` = `from`'s identifier,
/// `0D` = [`CUSTOM_FAMILY`], `16` / `17` / preview copied). No layout
/// takes it. Returns its id.
pub fn duplicate_theme(
    file: &mut Vec<u8>,
    from: u32,
    suffix: &str,
    who: Author<'_>,
    storage: Storage,
) -> Result<u32, ScriptError> {
    let name = read_theme_catalogue(file)?
        .remove(&from)
        .ok_or(TableError::NotFound(from))?
        .name;
    save_as_new_theme(file, from, &format!("{name} {suffix}"), who, storage)
}

/// v1.3 §2.8 *Supprimer*: a theme a layout uses is not deleted, and the
/// name of the first such layout (display order) comes back
/// (`Ok(Some(layout))`, T21). Else the entry and its name index key go,
/// `04` (the count) follows, `00` keeps the last id given (T22: an id is
/// not reused), and a default `18` on it moves to the lowest theme left
/// (« `Oui` went back to `[Bleu sommet]` »).
pub fn delete_theme(
    file: &mut Vec<u8>,
    id: u32,
    storage: Storage,
) -> Result<Option<String>, ScriptError> {
    if let Some((name, _)) = layout_themes(file)?
        .into_iter()
        .find(|(_, t)| *t == Some(id))
    {
        return Ok(Some(name));
    }
    let before = items(file)?;
    let mut m = before.clone();
    if !themes_of(&m)?.contains_key(&id) {
        return Err(TableError::NotFound(id).into());
    }
    let last = last_theme_id(&m)?;
    remove_under(&mut m, &theme_entry(id)?);
    let idv = id_value(id).ok_or(TableError::NoId)?;
    unindex(&mut m, id)?;
    put_ids(&mut m, &theme_base());
    let n = u32::try_from(entry_keys(&m, &theme_base()).len()).map_err(|_| TableError::NoId)?;
    m.insert(
        ItemKey::value(header_key(0)),
        id_value(last).ok_or(TableError::NoId)?,
    );
    m.insert(ItemKey::value(header_key(LAST)), n.to_be_bytes().to_vec());
    if get(&m, header_key(DEFAULT_THEME)) == Some(&idv)
        && let Some(first) = themes_of(&m)?.into_keys().next()
    {
        m.insert(
            ItemKey::value(header_key(DEFAULT_THEME)),
            id_value(first).ok_or(TableError::NoId)?,
        );
    }
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(None)
}

// ---------------------------------------------------------------- §2.9

// Key `21` of a layout entry `04/05/<layout>` (v1.4 §2.9) holds the style
// changes, key `17` (v1.6 §2.11) the style names, until *Enreg. modif.
// dans thème*.

/// The styles key `21` holds as deleted: each field 3 { 1 = the style's
/// key, 3 = a number, `54` in the test (🔸; BaseCraft writes the style's
/// class there) }.
pub fn deleted_styles(raw: &[u8]) -> Vec<(String, u64)> {
    let Some(b) = Block::decode(raw) else {
        return Vec::new();
    };
    b.all(3)
        .filter_map(|v| {
            let Value::Bytes(r) = v else { return None };
            let r = Block::decode(r)?;
            let key = String::from_utf8_lossy(r.bytes(1)?).into_owned();
            Some((key, r.int(3).unwrap_or(0)))
        })
        .collect()
}

/// *Supprimer style* `key` (of class `class`): key `21` with one more
/// field 3, the bytes before it kept (T26: `1A 15 0A 11` + the 17-byte
/// key + `18 36`).
pub fn with_deleted_style(raw: &[u8], key: &str, class: u64) -> Vec<u8> {
    let e = Block(vec![
        (1, Value::Bytes(key.as_bytes().to_vec())),
        (3, Value::Int(class)),
    ]);
    [raw, &Block(vec![(3, nested(&e))]).encode()].concat()
}

/// The group of key `17` (and of a compiled theme's `17`) with the
/// styles' displayed names.
pub const NAMED_STYLES: &str = "namedstyles";

fn is_text(b: &Block, n: u8, s: &str) -> bool {
    b.bytes(n) == Some(s.as_bytes())
}

fn text_value(s: &str) -> Value {
    Value::Bytes(s.as_bytes().to_vec())
}

/// `v` as a nested block.
fn sub_block(v: &Value) -> Option<Block> {
    sub_blocks(v)?.pop()
}

/// The first field `n` of `b` whose nested block passes `is`: its index
/// and the block.
fn find_nested(b: &Block, n: u8, is: impl Fn(&Block) -> bool) -> Option<(usize, Block)> {
    b.0.iter().enumerate().find_map(|(i, (f, v))| {
        let x = sub_block(v).filter(|_| *f == n)?;
        is(&x).then_some((i, x))
    })
}

/// Puts `x` as field `n` of `b`: at `at`, else after the others.
fn put_nested(b: &mut Block, at: Option<usize>, n: u8, x: &Block) {
    match at {
        Some(i) => b.0[i] = (n, nested(x)),
        None => {
            let i = b.0.iter().position(|f| f.0 > n).unwrap_or(b.0.len());
            b.0.insert(i, (n, nested(x)));
        }
    }
}

/// `base`'s override blocks (`{1: {1: part, 2: state, 3: properties}}`)
/// with those of `over` merged in, property by property; the rotation
/// (613 of block (1, 1)) is an object's own and is left out.
fn merge_rules(base: &mut Block, over: &Block) {
    let number = |v: &Value| sub_block(v).and_then(|p| p.int(1));
    for r in over.all(1).filter_map(sub_block) {
        let at = (r.int(1), r.int(2));
        let (i, mut rule) = match find_nested(base, 1, |b| (b.int(1), b.int(2)) == at) {
            Some((i, b)) => (Some(i), b),
            None => {
                let mut b = r.clone();
                b.0.retain(|f| f.0 != 3);
                (None, b)
            }
        };
        let mut props = rule.block(3).unwrap_or_default();
        let mut any = false;
        for p in r.block(3).unwrap_or_default().all(1) {
            let id = number(p);
            if id.is_none() || id == Some(PROP_ROTATION) && at == (Some(1), Some(1)) {
                continue;
            }
            any = true;
            match props.0.iter().position(|(_, v)| number(v) == id) {
                Some(i) => props.0[i].1 = p.clone(),
                None => {
                    let i = props.0.iter().position(|(_, v)| number(v) > id);
                    props.0.insert(i.unwrap_or(props.0.len()), (1, p.clone()));
                }
            }
        }
        if any {
            rule.set(3, nested(&props));
            put_nested(base, i, 1, &rule);
        }
    }
}

/// Merges `rules` into the style (`class`, `key`; an empty key is the
/// class's default) of `top`: field 1 `{1: class, 2: rules}`, or field 2
/// `{1: key, 2: rules, 3: class}`. Key `21` and a compiled `16` alike.
fn merge_style(top: &mut Block, key: &str, class: u64, rules: &Block) {
    let (n, found, new) = if key.is_empty() {
        // Two classes: a text inside a part, not the part (v1.9 §2.13).
        let own = |b: &Block| b.int(1) == Some(class) && b.all(1).count() == 1;
        let found = find_nested(top, 1, own);
        (1, found, vec![(1, Value::Int(class))])
    } else {
        let is = |b: &Block| is_text(b, 1, key) && b.int(3) == Some(class);
        let new = vec![(1, text_value(key)), (3, Value::Int(class))];
        (2, find_nested(top, 2, is), new)
    };
    let (at, mut s) = match found {
        Some((i, s)) => (Some(i), s),
        None => (None, Block(new)),
    };
    let mut r = s.block(2).unwrap_or_default();
    merge_rules(&mut r, rules);
    s.set(2, nested(&r));
    put_nested(top, at, n, &s);
}

/// The style changes key `21` holds: (key, class, rules).
fn style_changes(raw: &Block) -> Vec<(String, u64, Block)> {
    raw.0
        .iter()
        .filter(|f| matches!(f.0, 1 | 2))
        .filter_map(|(n, v)| {
            let s = sub_block(v)?;
            let rules = s.block(2).unwrap_or_default();
            Some(match n {
                1 => (String::new(), s.int(1)?, rules),
                _ => {
                    let key = String::from_utf8_lossy(s.bytes(1)?).into_owned();
                    (key, s.int(3).unwrap_or(0), rules)
                }
            })
        })
        .collect()
}

/// v1.6 §2.11 *Enregistrer modif. dans style actuel*: key `21` with the
/// overrides of `object_style` (an object's field 5 bytes) added to the
/// style `key` of `class` (empty: the class's default); the rest kept.
/// `None` when either does not decode.
pub fn with_style_change(
    raw: &[u8],
    key: &str,
    class: u64,
    object_style: &[u8],
) -> Option<Vec<u8>> {
    let mut top = Block::decode(raw)?;
    for rules in Block::decode(object_style)?.all(1) {
        merge_style(&mut top, key, class, &sub_block(rules)?);
    }
    Some(top.encode())
}

/// Sets `value` for `key` in `group` of key `17`'s form: repeated field 1
/// `{1: group, 2: {1: key, 2: value}}`.
fn put_pair(top: &mut Block, group: &str, key: &str, value: &Value) {
    let (at, mut g) = match find_nested(top, 1, |b| is_text(b, 1, group)) {
        Some((i, g)) => (Some(i), g),
        None => (None, Block(vec![(1, text_value(group))])),
    };
    let (i, mut e) = match find_nested(&g, 2, |b| is_text(b, 1, key)) {
        Some((i, e)) => (Some(i), e),
        None => (None, Block(vec![(1, text_value(key))])),
    };
    e.set(2, value.clone());
    put_nested(&mut g, i, 2, &e);
    put_nested(top, at, 1, &g);
}

/// v1.6 §2.11 *Renommer style...*: key `17` with `name` for the style
/// `key` (T40), the rest kept. `None` when it does not decode.
pub fn with_style_renamed(raw: &[u8], key: &str, name: &str) -> Option<Vec<u8>> {
    let mut top = Block::decode(raw)?;
    put_pair(&mut top, NAMED_STYLES, key, &text_value(name));
    Some(top.encode())
}

/// The pairs of `17`: (group, key, value).
fn pairs(top: &Block) -> Vec<(String, String, Value)> {
    let text = |b: &Block| b.bytes(1).map(|t| String::from_utf8_lossy(t).into_owned());
    let mut out = Vec::new();
    for g in top.all(1).filter_map(sub_block) {
        for e in g.all(2).filter_map(sub_block) {
            if let (Some(group), Some(key), Some(v)) = (text(&g), text(&e), e.get(2)) {
                out.push((group, key, v.clone()));
            }
        }
    }
    out
}

/// The styles' displayed names, by key, in `17` of a layout or of a
/// compiled theme.
pub fn style_names(raw: &[u8]) -> BTreeMap<String, String> {
    pairs(&Block::decode(raw).unwrap_or_default())
        .into_iter()
        .filter(|p| p.0 == NAMED_STYLES)
        .filter_map(|(_, k, v)| match v {
            Value::Bytes(b) => Some((k, String::from_utf8_lossy(&b).into_owned())),
            _ => None,
        })
        .collect()
}

/// `kVerticalFieldSpacing` in `17` of a compiled theme: the points between
/// two fields FileMaker puts one under the other.
pub fn field_spacing(raw: &[u8]) -> Option<f64> {
    let kept = pairs(&Block::decode(raw).unwrap_or_default());
    let own =
        |p: &&(String, String, Value)| p.0 == "layoutbuilder" && p.1 == "kVerticalFieldSpacing";
    match &kept.iter().find(own)?.2 {
        Value::Bytes(b) => {
            (std::str::from_utf8(b).ok()?.parse().ok()).filter(|x: &f64| x.is_finite())
        }
        _ => None,
    }
}

/// What *Enreg. modif. dans thème* leaves of a layout's keys `21` and
/// `17`: the fields BaseCraft does not know (without any, both are empty,
/// as FileMaker leaves them).
pub fn unknown_changes(styles: &[u8], names: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let rest = |raw: &[u8], known: &[u8]| {
        let Some(mut b) = Block::decode(raw) else {
            return raw.to_vec();
        };
        b.0.retain(|f| !known.contains(&f.0));
        b.encode()
    };
    (rest(styles, &[1, 2, 3]), rest(names, &[1]))
}

/// Applies a layout's keys `21` and `17` to `t`'s style data and names.
fn apply_changes(t: &mut Theme, styles: &[u8], names: &[u8]) -> Result<(), ScriptError> {
    if styles.is_empty() && names.is_empty() {
        return Ok(());
    }
    let held = Block::decode(styles).ok_or(malformed("layout key 21"))?;
    let renamed = Block::decode(names).ok_or(malformed("layout key 17"))?;
    let gone = deleted_styles(styles);
    // The layout's keys have the theme's form (docs/FORMAT.md §12);
    // whatever is not changed is kept as stored.
    let mut top = Block::decode(&t.style).ok_or(malformed("theme styles"))?;
    for (key, class, rules) in style_changes(&held) {
        // (A layout of BaseCraft 0.1.4 may name a shape's own class.)
        let class = if key.is_empty() {
            class
        } else {
            named_class(class)
        };
        merge_style(&mut top, &key, class, &rules);
    }
    top.0.retain(|(n, v)| {
        let s = sub_block(v).filter(|_| *n == 2);
        !s.is_some_and(|s| {
            gone.iter()
                .any(|(k, c)| is_text(&s, 1, k) && s.int(3) == Some(named_class(*c)))
        })
    });
    t.style = top.encode();
    if !names.is_empty() {
        let mut meta = Block::decode(&t.metadata).ok_or(malformed("theme names"))?;
        for (group, key, v) in pairs(&renamed) {
            put_pair(&mut meta, &group, &key, &v);
        }
        t.metadata = meta.encode();
    }
    Ok(())
}

/// v1.4 §2.9 / v1.6 §2.11 *Enreg. modif. dans thème*, *Enregistrer*: the
/// changes a layout holds (its key `21`, `styles`, and key `17`, `names`)
/// go into theme `id`; the caller empties the keys
/// ([`unknown_changes`]). The theme entry is rewritten in place (id and
/// `0A` kept); a theme not yet made in the file becomes one: `0D` =
/// [`CUSTOM_FAMILY`], a new `10`, `18` = the old `10`, `19` = `00000001`,
/// its name index entry rewritten. 🔸 The preview `0E` is kept as it was
/// (BaseCraft draws none).
pub fn save_theme_changes(
    file: &mut Vec<u8>,
    id: u32,
    styles: &[u8],
    names: &[u8],
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    let before = items(file)?;
    let mut m = before.clone();
    if !themes_of(&m)?.contains_key(&id) {
        return Err(TableError::NotFound(id).into());
    }
    let mut t = theme_at(&m, id)?;
    apply_changes(&mut t, styles, names)?;
    make_personal(&mut m, &mut t, vec![0, 0, 0, 1])?;
    put_theme(&mut m, &t, who)?;
    commit(file, &before, &m, storage).map_err(TableError::from)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::header::Header;
    use crate::layouts::{NewKind, create_layout};
    use crate::tree::build_items;

    const WHO: Author<'static> = Author {
        user: "user1ab",
        account: "Admin",
    };

    /// `16` as BaseCraft 0.1.4 wrote it.
    fn encode_styles(styles: &[Style]) -> Vec<u8> {
        let mut b = Block::default();
        for s in styles {
            let mut r = Block(vec![(1, Value::Int(s.class))]);
            if let Some(id) = &s.custom {
                r.0.push((2, text_value(id)));
            }
            r.0.push((3, nested(&encode_props(&s.props))));
            if let Some(n) = &s.name {
                r.0.push((4, text_value(n)));
            }
            r.0.push((5, Value::Bytes(s.rules.clone())));
            b.0.push((1, nested(&r)));
        }
        b.0.push((2, Value::Bytes(STYLE_MAGIC.to_vec())));
        b.encode()
    }

    /// Theme `id` of `file` with `styles`, as BaseCraft 0.1.4 wrote it.
    fn old_theme(file: &mut Vec<u8>, id: u32, styles: &[Style]) {
        let mut t = read_theme_catalogue(file).unwrap().remove(&id).unwrap();
        let mut names = Block(vec![(2, Value::Bytes(STYLE_MAGIC.to_vec()))]);
        let own = styles.iter().filter_map(|s| s.name.as_ref());
        names.0.extend(own.map(|n| (1, text_value(n))));
        (t.style, t.metadata) = (encode_styles(styles), names.encode());
        write_theme(file, &t, WHO, Storage::default()).unwrap();
    }

    /// The looks go into styles that have none and into styles that have
    /// some, leave the rest as it is, and are not added twice.
    #[test]
    fn own_looks_are_added_once() {
        let (plain, _) = super::compiled(&neutral_styles());
        let own = with_own_looks(&plain);
        assert_eq!(with_own_looks(&own), own);
        let rules = |raw: &[u8], class: u64| -> Vec<(String, u64, Block)> {
            let all = style_changes(&Block::decode(raw).unwrap());
            all.into_iter().filter(|s| s.1 == class).collect()
        };
        for class in 20..=92 {
            if own_looks(class).is_empty() {
                assert_eq!(rules(&own, class), rules(&plain, class), "{class}");
            } else {
                assert_eq!(rules(&own, class).len(), 1, "{class}");
                assert_ne!(rules(&own, class), rules(&plain, class), "{class}");
            }
        }
    }

    /// Issue 62: every theme BaseCraft 0.1.4 wrote, the user's own and its
    /// styles too, is rewritten in FileMaker's form, with what
    /// `org.basecraft.theme.plain` has, and nothing else in the file; a
    /// file without one is left as it is.
    #[test]
    fn private_themes_are_rewritten() {
        let st = Storage::default();
        let (mut f, l) = new_file();
        let good = f.clone();
        assert_eq!(repair_private_themes(&mut f, st).unwrap(), 0);
        assert!(f == good);
        let mut styles = neutral_styles();
        styles.push(Style {
            class: CLASS_FIELD,
            custom: Some("FM-X".into()),
            name: Some("X".into()),
            props: BTreeMap::from([(69, Prop::Int(18))]),
            rules: rule_blocks(vec![(PART_TEXT, 2, vec![int_prop(65, 2)])]).encode(),
        });
        styles.push(Style {
            class: CLASS_RECTANGLE,
            custom: Some("FM-R".into()),
            ..Style::default()
        });
        let two = duplicate_theme(&mut f, 1, "Copy", WHO, st).unwrap();
        old_theme(&mut f, 1, &neutral_styles());
        old_theme(&mut f, two, &styles);
        let old = items(&f).unwrap();
        let cat = read_theme_catalogue(&f).unwrap();
        assert_eq!(repair_private_themes(&mut f, st).unwrap(), 2);
        let new = items(&f).unwrap();
        let base = theme_base();
        let data = |k: &ItemKey| {
            k.full.starts_with(&base)
                && k.full
                    .get(3)
                    .is_some_and(|k| matches!(k[..], [STYLE | META]))
        };
        let rest = |m: &Items| -> Items {
            m.iter()
                .filter(|(k, _)| !data(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        assert!(rest(&old) == rest(&new), "only the styles are rewritten");
        assert_eq!(read_theme_catalogue(&f).unwrap(), cat, "read alike");
        for id in [1, two] {
            let e = theme_entry(id).unwrap();
            let raw = |k: u8| read_cut(&new, &join(&e, &[&[k]])).unwrap();
            let top = Block::decode(&raw(STYLE).unwrap()).unwrap();
            // Records of the two kinds alone, each whole.
            for (n, v) in &top.0 {
                let s = sub_block(v).unwrap();
                match n {
                    1 => assert!(s.int(1).is_some()),
                    2 if s.bytes(1) == Some(b"FM-R") => assert_eq!(s.int(3), Some(54)),
                    2 => assert_eq!((s.bytes(1), s.int(3)), (Some(&b"FM-X"[..]), Some(61))),
                    _ => panic!("field {n}"),
                }
                for r in s.block(2).unwrap().all(1).filter_map(sub_block) {
                    assert!(r.int(1).is_some() && r.int(2).is_some());
                    for p in r.block(3).unwrap().all(1).filter_map(sub_block) {
                        let id = p.int(1).unwrap();
                        let form = match id {
                            24..=27 | 65..=67 | 74 | 121 | 123 | 504 | 505 | 513 | 611 => 3,
                            layouts::PROP_FILL | 20..=23 | 70 | 514 => 5,
                            32..=35 => 13,
                            _ => 6,
                        };
                        assert!(p.get(form).is_some() && p.0.len() == 2, "{id}: {p:?}");
                    }
                }
            }
            let rules = |class: u64| {
                let s = find_nested(&top, 1, |b| b.int(1) == Some(class)).unwrap().1;
                s.block(2).unwrap()
            };
            let part = |class, part| {
                let at = |b: &Block| (b.int(1), b.int(2)) == (Some(part), Some(1));
                find_nested(&rules(class), 1, at).is_some()
            };
            // The controls FileMaker draws nothing of without a default
            // style, and the box it needs around a text.
            for class in 61..=66 {
                assert!(part(class, PART_SELF) && part(class, PART_TEXT), "{class}");
                assert_eq!(part(class, 4), class != 61);
            }
            assert!(part(CLASS_TEXT, PART_TEXT) && part(CLASS_BUTTON, PART_TEXT));
            let names = raw(META);
            match id {
                1 => assert_eq!(names, None),
                _ => assert_eq!(style_names(&names.unwrap())["FM-X"], "X"),
            }
        }
        assert_eq!(layouts::read_layouts(&f).unwrap()[&l].theme, Some(1));
        let once = f.clone();
        assert_eq!(repair_private_themes(&mut f, st).unwrap(), 0);
        assert!(f == once);
    }

    /// The points between two fields, as a FileMaker theme keeps them.
    #[test]
    fn space_between_fields() {
        let mut b = Block::default();
        put_pair(
            &mut b,
            NAMED_STYLES,
            "kVerticalFieldSpacing",
            &text_value("9"),
        );
        assert_eq!(field_spacing(&b.encode()), None);
        put_pair(
            &mut b,
            "layoutbuilder",
            "kVerticalFieldSpacing",
            &text_value("4"),
        );
        assert_eq!(field_spacing(&b.encode()), Some(4.0));
        // A damaged theme places no field at infinity.
        put_pair(
            &mut b,
            "layoutbuilder",
            "kVerticalFieldSpacing",
            &text_value("inf"),
        );
        assert_eq!(field_spacing(&b.encode()), None);
    }

    /// LAY-04 v1.9 §2.13: a default changed is the class's own record, not
    /// the one of a text inside that part (`[32, 70]`).
    #[test]
    fn a_parts_default_is_not_its_texts() {
        let rules = Block(vec![(9, Value::Int(1))]);
        let text = Block(vec![(1, Value::Int(32)), (1, Value::Int(70))]);
        let mut top = Block(vec![(1, nested(&text))]);
        merge_style(&mut top, "", 32, &rules);
        assert_eq!(top.0.len(), 2);
        assert!(top.0.contains(&(1, nested(&text))));
    }

    /// LAY-04 v1.4 T26: key `21` = `1A 15 0A 11` + the 17-byte key +
    /// `18 36`, read back; a second deletion is appended.
    #[test]
    fn t26_key_21_bytes() {
        let key = "abcdefghijklmnopq";
        let b = with_deleted_style(&[], key, 54);
        let want = [&[0x1A, 0x15, 0x0A, 0x11][..], key.as_bytes(), &[0x18, 0x36]].concat();
        assert_eq!(b, want);
        assert_eq!(deleted_styles(&b), [(key.to_string(), 54)]);
        let two = with_deleted_style(&b, "x", 61);
        assert_eq!(&two[..b.len()], &b[..]);
        assert_eq!(deleted_styles(&two).len(), 2);
        assert!(deleted_styles(&[]).is_empty());
    }

    /// T28: *Enreg. modif. dans thème* drops the style, keeps the
    /// id and `0A`, makes the theme the file's own (`0D`, new `10`, `18` =
    /// the old `10`, `19` = 1, name index entry moved) and leaves nothing
    /// for key `21`.
    #[test]
    fn t28_save_theme_changes() {
        let st = Storage::default();
        let mut f = build_items(Header::new(0x1000), &[], st).unwrap();
        create_layout(&mut f, "CP", 1_065_089, NewKind::Form, true, None, WHO, st).unwrap();
        let (id, mut t) = read_theme_catalogue(&f).unwrap().pop_first().unwrap();
        let mut styles = neutral_styles();
        let key = new_style_id();
        styles.push(Style {
            class: CLASS_RECTANGLE,
            custom: Some(key.clone()),
            name: Some("Noir".into()),
            ..Style::default()
        });
        (t.style, t.metadata) = super::compiled(&styles);
        write_theme(&mut f, &t, WHO, st).unwrap();
        let before = read_theme_catalogue(&f).unwrap().remove(&id).unwrap();
        assert!(!before.personal());
        let gone = with_deleted_style(&[], &key, 51);
        save_theme_changes(&mut f, id, &gone, &[], WHO, st).unwrap();
        assert_eq!(unknown_changes(&gone, &[]), (vec![], vec![]));
        let after = read_theme_catalogue(&f).unwrap().remove(&id).unwrap();
        assert_eq!(after.name, before.name);
        assert_eq!(after.family, CUSTOM_FAMILY);
        assert_ne!(after.internal_id, before.internal_id);
        assert_eq!(
            after.previous_id.as_deref(),
            Some(before.internal_id.as_str())
        );
        assert_eq!(after.k19, Some(vec![0, 0, 0, 1]));
        let all = |t: &Theme| style_changes(&Block::decode(&t.style).unwrap());
        let (was, left) = (all(&before), all(&after));
        assert!(was.iter().any(|s| s.0 == key) && left.iter().all(|s| s.0 != key));
        assert_eq!(left.len(), was.len() - 1);
        let m = items(&f).unwrap();
        let index = |n: &str| {
            let k = join(
                &theme_base(),
                &[&[HEADER], &[NAME_INDEX], &collation_key(n).0],
            );
            get(&m, k).cloned()
        };
        assert_eq!(index(&before.internal_id), None);
        assert_eq!(index(&after.internal_id), id_value(id));
        // `06/01/07` lists the themes, `19/01/07` the fonts.
        let mut m = m;
        let new = add_theme_in(&mut m, &basecraft_theme(), WHO).unwrap();
        ensure_font_in(&mut m, "A new font", None).unwrap();
        for base in [theme_base(), vec![vec![FONTS]]] {
            let ids = join(&base, &[&[HEADER], &[IDS]]);
            let listed: Vec<Key> = m
                .keys()
                .filter(|k| k.full.len() == 4 && k.full.starts_with(&ids))
                .map(|k| k.full[3].clone())
                .collect();
            assert_eq!(listed, entry_keys(&m, &base));
            assert!(listed.len() > 1 || base != theme_base());
        }
        assert!(new > id);
    }

    /// v1.6 T31 / T34 / T40: the bytes of keys `21` and `17`; what they
    /// hold already, unknown fields too, is kept.
    #[test]
    fn t31_t40_pending_bytes() {
        let bold = ObjectStyle {
            local: BTreeMap::from([
                (PROP_FONT, Prop::Int(9)),
                (layouts::PROP_BOLD, Prop::Int(2)),
                (PROP_ROTATION, Prop::Int(0)),
            ]),
            ..ObjectStyle::default_for(CLASS_FIELD)
        };
        // `{1: {1: 61, 2: {1: {1: 1, 2: 1, 3: {{64, 9}, {65, 2}}}}}}`.
        let list = [0x0A, 4, 8, 64, 0x18, 9, 0x0A, 4, 8, 65, 0x18, 2];
        let block = [&[8, 1, 0x10, 1, 0x1A, 12][..], &list].concat();
        let want = [&[0x0A, 24, 8, 61, 0x12, 20, 0x0A, 18][..], &block].concat();
        let raw = with_style_change(&[], "", CLASS_FIELD, &bold.encode().encode()).unwrap();
        assert_eq!(raw, want);
        // An unknown field 9 and a deletion stay; a later change replaces
        // its own property only.
        let odd = [&raw[..], &[0x48, 5], &with_deleted_style(&[], "k", 54)].concat();
        let mut off = bold.clone();
        off.local.remove(&PROP_FONT);
        off.local.insert(layouts::PROP_BOLD, Prop::Int(1));
        let two = with_style_change(&odd, "", CLASS_FIELD, &off.encode().encode()).unwrap();
        let mut expect = odd.clone();
        expect[want.len() - 1] = 1;
        assert_eq!(two, expect);
        assert_eq!(unknown_changes(&two, &[]).0, [0x48, 5]);

        let key = "abcdefghijklmnopqrs";
        let name = with_style_renamed(&[], key, "StR").unwrap();
        let head = b"\x0A\x29\x0A\x0Bnamedstyles\x12\x1A\x0A\x13";
        let want = [&head[..], key.as_bytes(), b"\x12\x03StR"].concat();
        assert_eq!(name, want);
        let odd = [&name[..], &[0x48, 5]].concat();
        let again = with_style_renamed(&odd, key, "StX").unwrap();
        assert_eq!(style_names(&again)[key], "StX");
        assert_eq!(again.len(), odd.len());
        assert_eq!(unknown_changes(&[], &again).1, [0x48, 5]);
    }

    /// A compiled (FileMaker's) theme takes the changes in its own form,
    /// everything else kept as stored; a theme that does not decode
    /// refuses them, so that the layout keeps them.
    #[test]
    fn compiled_theme_takes_changes() {
        let rule = |id: u64, v: u64| {
            let p = Block(vec![(1, layouts::prop_block(id, Prop::Int(v)))]);
            let r = Block(vec![
                (1, Value::Int(1)),
                (2, Value::Int(1)),
                (3, nested(&p)),
            ]);
            Block(vec![(1, nested(&r))])
        };
        let named = |k: &str| {
            let s = vec![
                (1, text_value(k)),
                (2, nested(&rule(67, 2))),
                (3, Value::Int(61)),
            ];
            (2, nested(&Block(s)))
        };
        let default = Block(vec![(1, Value::Int(61)), (2, nested(&rule(65, 1)))]);
        let mut t = Theme {
            style: Block(vec![(1, nested(&default)), named("a"), named("b")]).encode(),
            metadata: Block(vec![(3, Value::Int(7))]).encode(),
            ..Theme::default()
        };
        let o = |id| ObjectStyle {
            local: BTreeMap::from([(id, Prop::Int(2))]),
            ..ObjectStyle::default_for(61)
        };
        let raw = with_style_change(&[], "", 61, &o(65).encode().encode()).unwrap();
        let raw = with_style_change(&raw, "a", 61, &o(505).encode().encode()).unwrap();
        let raw = with_deleted_style(&raw, "b", 61);
        let names = with_style_renamed(&[], "a", "StR").unwrap();
        apply_changes(&mut t, &raw, &names).unwrap();
        let got = style_changes(&Block::decode(&t.style).unwrap());
        assert_eq!(got.len(), 2, "b is gone");
        assert_eq!(got[0], (String::new(), 61, rule(65, 2)));
        let mut both = rule(67, 2);
        merge_rules(&mut both, &rule(505, 2));
        assert_eq!(got[1], ("a".into(), 61, both));
        assert_eq!(style_names(&t.metadata)["a"], "StR");
        assert_eq!(Block::decode(&t.metadata).unwrap().int(3), Some(7));
        t.style = vec![0xFF];
        assert!(apply_changes(&mut t, &raw, &names).is_err());
    }

    const BOX: layouts::Bounds = layouts::Bounds {
        top: 120.0,
        left: 20.0,
        bottom: 140.0,
        right: 200.0,
    };

    fn new_file() -> (Vec<u8>, u32) {
        let st = Storage::default();
        let mut f = build_items(Header::new(0x1000), &[], st).unwrap();
        let l = create_layout(&mut f, "P", 1_065_089, NewKind::Form, true, None, WHO, st).unwrap();
        (f, l)
    }

    /// A compiled style data: the default of class 61 and a named style
    /// `a` with `props` in block (1, 1).
    fn compiled(props: &[(u64, u64)]) -> Vec<u8> {
        let list = props
            .iter()
            .map(|&(n, v)| (1, layouts::prop_block(n, Prop::Int(v))))
            .collect();
        let r = Block(vec![
            (1, Value::Int(1)),
            (2, Value::Int(1)),
            (3, nested(&Block(list))),
        ]);
        let rules = nested(&Block(vec![(1, nested(&r))]));
        let class = Block(vec![(1, Value::Int(61)), (2, rules.clone())]);
        let named = Block(vec![(1, text_value("a")), (2, rules), (3, Value::Int(61))]);
        Block(vec![(1, nested(&class)), (2, nested(&named))]).encode()
    }

    /// The object style whose 5.1 is `rules`.
    fn look(rules: &Block) -> ObjectStyle {
        ObjectStyle::of_raw(&Block(vec![(1, nested(rules))]).encode()).unwrap()
    }

    /// LAY-04 §2.4: an imported theme's fonts are renumbered in the
    /// target's catalogue `19`, added when missing; a number with no font
    /// behind it goes; ours and compiled themes alike.
    #[test]
    fn import_renumbers_fonts() {
        let st = Storage::default();
        let (mut src, _) = new_file();
        for face in ["ArialMT", "Arial-BoldMT", "Arial-ItalicMT"] {
            ensure_font(&mut src, "Arial", Some(face), st).unwrap();
        }
        let held = Block(vec![(
            1,
            nested(&Block(vec![
                (1, Value::Int(3)),
                (2, Value::Int(1)),
                (
                    3,
                    nested(&encode_props(&BTreeMap::from([(64, Prop::Int(2))]))),
                ),
            ])),
        )]);
        let ours = encode_styles(&[Style {
            class: 61,
            custom: Some("FM-X".into()),
            name: Some("X".into()),
            props: BTreeMap::from([(64, Prop::Int(1)), (65, Prop::Int(2))]),
            rules: held.encode(),
        }]);
        let mut ids = Vec::new();
        for style in [
            ours,
            compiled(&[(64, 1), (65, 2)]),
            compiled(&[(64, 9), (65, 2)]),
        ] {
            let t = Theme {
                style,
                previous_id: Some("x".into()),
                internal_id: guid(),
                ..basecraft_theme()
            };
            ids.push(add_theme(&mut src, &t, WHO, st).unwrap());
        }
        let (mut tgt, _) = new_file();
        ensure_font(&mut tgt, "Verdana", None, st).unwrap();
        ensure_font(&mut tgt, "Tahoma", None, st).unwrap();
        ensure_font(&mut tgt, "Arial", Some("Arial-ItalicMT"), st).unwrap();
        let new = import_themes(&src, &mut tgt, &ids, WHO, st).unwrap();
        let fonts = read_fonts(&tgt).unwrap();
        assert_eq!(fonts.len(), 4, "the bold face alone is added");
        assert_eq!(fonts[&3].face.as_deref(), Some("Arial-BoldMT"));
        let cat = read_theme_catalogue(&tgt).unwrap();
        let rules = look(&named_rules(&cat[&new[0]], b"FM-X", 61));
        assert_eq!(rules.local[&64], Prop::Int(3));
        assert_eq!(rules.states[&(3, 1)][&64], Prop::Int(2));
        assert_eq!(cat[&new[1]].style, compiled(&[(64, 3), (65, 2)]));
        assert_eq!(cat[&new[2]].style, compiled(&[(65, 2)]));
    }

    /// §2.5 / §2.9: *Enreg. sous Nv style…* on a compiled theme and on
    /// ours: the new style has the look of the style the object was on,
    /// under its overrides of every part and state, which leave the
    /// object; the theme takes it with its name; the old identifier leaves
    /// the name index. Reverted instead, the look is the object's own.
    #[test]
    fn new_style_keeps_the_whole_look() {
        let st = Storage::default();
        let ours = encode_styles(&[Style {
            class: 61,
            custom: Some("a".into()),
            props: BTreeMap::from([(67, Prop::Int(2)), (505, Prop::Int(1))]),
            ..Style::default()
        }]);
        for style in [ours, compiled(&[(67, 2), (505, 1)])] {
            let (mut f, l) = new_file();
            let mut t = read_theme_catalogue(&f).unwrap().remove(&1).unwrap();
            let old = t.internal_id.clone();
            t.style = style;
            t.metadata = Vec::new();
            write_theme(&mut f, &t, WHO, st).unwrap();
            let o = ObjectStyle {
                class: Some(61),
                custom: Some("a".into()),
                name: Some("A".into()),
                local: BTreeMap::from([
                    (65, Prop::Int(2)),
                    (505, Prop::Int(0)),
                    (PROP_ROTATION, Prop::Int(900)),
                ]),
                states: BTreeMap::from([((3, 2), BTreeMap::from([(67, Prop::Int(1))]))]),
            };
            let raw = o.encode().encode();
            let new = with_new_style(&f, 1, (&[], &[]), &raw, "St2").unwrap();
            let own = ObjectStyle::of_raw(&new.object).unwrap();
            assert_eq!(own.custom.as_ref(), Some(&new.key));
            assert_eq!(own.name.as_deref(), Some("St2"));
            assert!(!own.has_local());
            assert_eq!(own.rotation(), 900);
            // The held style, then the theme's once saved.
            let whole =
                BTreeMap::from([(65, Prop::Int(2)), (67, Prop::Int(2)), (505, Prop::Int(0))]);
            let check = |rules: &Block| {
                let s = look(rules);
                assert_eq!((&s.local, &s.states), (&whole, &o.states));
            };
            let held = style_changes(&Block::decode(&new.styles).unwrap());
            assert_eq!((&held[0].0, held[0].1), (&new.key, 61));
            check(&held[0].2);
            save_theme_changes(&mut f, 1, &new.styles, &new.names, WHO, st).unwrap();
            let t = read_theme_catalogue(&f).unwrap().remove(&1).unwrap();
            check(&named_rules(&t, new.key.as_bytes(), 61));
            assert_eq!(style_names(&t.metadata)[&new.key], "St2");
            // Reverted.
            let back = without_new_style(&new.object, &new.styles).unwrap();
            let back = ObjectStyle::of_raw(&back).unwrap();
            assert_eq!((back.custom.as_ref(), back.rotation()), (None, 900));
            assert_eq!(back.states, o.states);
            assert_eq!(back.local[&67], Prop::Int(2));
            // 407: through `save_style_to_theme` too.
            let (mut f, _) = new_file();
            let rec = layouts::field_record(
                BOX,
                crate::scripts::FieldRef {
                    occurrence: 1_065_089,
                    field: 1,
                },
                layouts::DISPLAY_EDIT,
                None,
            );
            let id = layouts::add_object(&mut f, l, rec, layouts::Place::Auto, WHO, st).unwrap();
            save_style_to_theme(&mut f, l, id, "S", WHO, st).unwrap();
            let at = |n: &str| {
                join(
                    &theme_base(),
                    &[&[HEADER], &[NAME_INDEX], &collation_key(n).0],
                )
            };
            assert_eq!(get(&items(&f).unwrap(), at(&old)), None);
        }
    }

    /// v1.5 §2.10: a default theme that is no longer there is not given.
    #[test]
    fn default_theme_exists() {
        let st = Storage::default();
        let (mut f, _) = new_file();
        let before = items(&f).unwrap();
        let mut m = before.clone();
        m.insert(
            ItemKey::value(header_key(DEFAULT_THEME)),
            id_value(9).unwrap(),
        );
        commit(&mut f, &before, &m, st).unwrap();
        assert_eq!(default_theme(&f).unwrap(), Some(1));
    }
}
