//! LAY-11 v1.4: the label and envelope layouts of *Nouveau modèle/rapport
//! › Imprimante › Etiquettes / Enveloppes*.
//!
//! Built on [`crate::layouts`]: the layout, its header and body (LAY-01;
//! v1.1 §2.4 parts `03/<n>` key `02`: 1 type, 4 top, 5 height), one merge
//! text object (LAY-02 §2.4, the text kept as typed; it lands in the
//! object block, key `07`, whose record holds the §2.4 bounds), and the
//! print setup in the property block `02` (§2.4):
//! - 8 = layout width (double);
//! - 10 = column width (double, 0 = no columns);
//! - 11 = *Imprimer sur n colonne(s)* (varint), 2 when unchecked;
//! - 12 = the fixed margins, a message in the order top, left, bottom,
//!   right, kept (12 pt) when unchecked. 🔸 its inner field numbers were
//!   not given: written as doubles 1–4, like an object's bounds.
//!
//! **v1.2 §2.4.1, key `F1`:** the two check boxes, *Sens vertical* and
//! *Recto verso* are [`PrintFlags`] (byte 6 `04` columns, `01` vertical;
//! byte 7 `40` fixed margins, `80` duplex), independent of LAY-07's views
//! and FND-07's Quick Find bit; the wizards write them
//! ([`set_print_flags`]). [`set_print_setup`] is the *Impression* tab's
//! *OK*: the bits, field 11, field 12 = the dialog's margins (even with
//! the box off), and field 10 = (page − left − right) / n when columns go
//! on from field 10 = 0 (E11: 285,5), an existing width kept (v1.3, E15),
//! 0 with columns off.
//!
//! **Not stored:** the 16 pt font size (no style property number known),
//! returned in [`WizardLayout::font_size`]. Fields 9, 13–17 are not
//! written.
//!
//! **Sizes.** Lengths cm → pt at 72 per inch. The page is A4,
//! [`PAGE_WIDTH`] = 595 pt (🔸 the file's page setup is not modelled).
//!
//! **Label layout (v1.4 §2.4.2):**
//! - column width = the label width, truncated (E16, E17), that of the
//!   whole row being rounded first (LAY-D12 R17, 🔸); `J8159`'s own is
//!   [`J8159_COLUMN`];
//! - body = the label height, rounded: 72 for 1 inch, as FileMaker 26 makes
//!   for labels of 198 × 72 pt (Avery 5160). §2.5's 96 per inch explained
//!   `J8159`'s [`J8159_BODY`], whose label is 3,39 cm high (LAY-D12 R16);
//! - header = the body less the page's top strip, [`DEFAULT_MARGIN`], none
//!   when nothing is left (LAY-D12 R20, 🔸; it leaves room for the nine
//!   rows of 72 pt FileMaker prints on US Letter); `J8159`'s is [`HEADER`];
//! - the text is centred down the label (seen in FileMaker 26 on the same
//!   labels; 🔸 `J8159`'s was not looked at);
//! - object = (header, 6, header + body, column − 9): inset 6 left, 9 right;
//! - fixed margins (E18): top / bottom exact, left / right rounded;
//!   `J8159`'s own are [`J8159_MARGINS`]; without fixed margins, 12 all
//!   round as stored for `ENV`;
//! - layout width = page width − left − right margin (595 − 36 = 559).
//!
//! **Envelope:** header 160, body 240, width 595 − 24 = 571, the object
//! at 284, 285, 400, 583; no columns (10 = 0, 11 = 2), margins 12 (🔸 the
//! envelope size is not known).

use crate::layouts::{
    Block, Bounds, NewKind, NewObject, PART_BODY, PART_HEADER, Part, Place, Prop, Value,
    add_object, create_layout, edit_f1, read_layouts, set_layout_props, set_parts, text_record,
};
use crate::scripts::ScriptError;
use crate::tables::Author;
use crate::themes::{ObjectStyle, PROP_VERTICAL_ALIGN};
use crate::update::Layout as Storage;

/// Points per inch, for widths and margins.
pub const PT_PER_INCH: f64 = 72.0;
/// §2.4.2: the column width `J8159` stores: its label is just under 190 pt
/// wide, which the dialog shows as 6,703 cm.
pub const J8159_COLUMN: f64 = 189.0;
/// §2.2: the height of `J8159`'s body.
pub const J8159_BODY: f64 = 96.0;
/// §2.4.2: `J8159`'s own margins, in pt; the dialog shows 0,42 cm for all.
pub const J8159_MARGINS: Margins = Margins {
    top: 12.0,
    bottom: 12.0,
    left: 18.0,
    right: 18.0,
};
/// 🔸 A4 width in pt: the page setup of the observed file.
pub const PAGE_WIDTH: f64 = 595.0;
/// The default page margin, and the stored margins when unchecked.
pub const DEFAULT_MARGIN: f64 = 12.0;
/// Field 11 when columns are unchecked (§2.4).
pub const DEFAULT_COLUMNS: u32 = 2;
/// `J8159`'s header height (§2.2).
pub const HEADER: f64 = 27.0;
/// The text object's font size (§2.2, §2.3); not stored.
pub const FONT_SIZE: f64 = 16.0;
/// The label object's left inset.
pub const INSET_LEFT: f64 = 6.0;
/// The label object's right inset (🔸 derived: 190 − 181).
pub const INSET_RIGHT: f64 = 9.0;
/// The envelope's parts (§2.4): header, body.
pub const ENVELOPE_PARTS: (f64, f64) = (160.0, 240.0);
/// The envelope's address area (§2.3, E06).
pub const ENVELOPE_ADDRESS: Bounds = Bounds {
    top: 284.0,
    left: 285.0,
    bottom: 400.0,
    right: 583.0,
};

/// Margins, in the unit of their owner (cm in a format, pt elsewhere).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

impl Margins {
    pub const fn all(v: f64) -> Self {
        Self {
            top: v,
            bottom: v,
            left: v,
            right: v,
        }
    }
}

/// A label format (*Modèle d'étiquettes*, §2.1), lengths in cm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LabelFormat {
    /// The maker's reference; `None` for *Autre*.
    pub reference: Option<&'static str>,
    /// *Etiquettes par rangée*.
    pub per_row: u32,
    pub width: f64,
    pub height: f64,
    /// *Marges fixes*; `None` when unchecked.
    pub margins: Option<Margins>,
}

impl LabelFormat {
    /// `J8159`, the default and the only reference the spec records (E01);
    /// the other 30 are not known.
    pub const J8159: Self = Self {
        reference: Some("J8159"),
        per_row: 3,
        width: 6.703,
        height: 2.540,
        margins: Some(Margins::all(0.42)),
    };

    /// *Autre* (§2.4.2).
    pub fn custom(per_row: u32, width: f64, height: f64, margins: Option<Margins>) -> Self {
        Self {
            reference: None,
            per_row,
            width,
            height,
            margins,
        }
    }
}

impl Default for LabelFormat {
    fn default() -> Self {
        Self::J8159
    }
}

/// The print direction of columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// *Sens horizontal*: across then down.
    Horizontal,
    /// *Sens vertical*: down then across.
    Vertical,
}

/// *Imprimer sur n colonne(s)*.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns {
    pub count: u32,
    /// The label width in pt (the dashed lines, 190).
    pub width: f64,
    pub direction: Direction,
}

/// *Format de modèle › Impression* as the wizard set it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PrintSettings {
    /// `None` = unchecked.
    pub columns: Option<Columns>,
    /// *Utiliser des marges de page fixes*, in pt; `None` = unchecked.
    pub fixed_margins: Option<Margins>,
}

/// The property-block fields of §2.4, as stored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StoredPrint {
    /// Field 8.
    pub layout_width: f64,
    /// Field 10 (0 = no columns).
    pub column_width: f64,
    /// Field 11.
    pub columns: u32,
    /// Field 12, in pt.
    pub margins: Margins,
}

impl StoredPrint {
    fn fields(&self) -> Vec<(u8, Value)> {
        let m = &self.margins;
        let inner = Block(
            [m.top, m.left, m.bottom, m.right]
                .into_iter()
                .zip(1u8..)
                .map(|(v, n)| (n, Value::Float(v)))
                .collect(),
        );
        vec![
            (8, Value::Float(self.layout_width)),
            (10, Value::Float(self.column_width)),
            (11, Value::Int(u64::from(self.columns))),
            (12, Value::Bytes(inner.encode())),
        ]
    }

    /// Fields 8, 10, 11, 12 of a property block; `None` if one is missing.
    pub fn decode(props: &[u8]) -> Option<Self> {
        let b = Block::decode(props)?;
        let m = b.block(12)?;
        Some(Self {
            layout_width: b.float(8)?,
            column_width: b.float(10)?,
            columns: u32::try_from(b.int(11)?).ok()?,
            margins: Margins {
                top: m.float(1)?,
                left: m.float(2)?,
                bottom: m.float(3)?,
                right: m.float(4)?,
            },
        })
    }
}

/// What a wizard made.
#[derive(Debug, Clone, PartialEq)]
pub struct WizardLayout {
    pub id: u32,
    /// The merge text object.
    pub object: u32,
    pub bounds: Bounds,
    pub parts: Vec<Part>,
    pub print: PrintSettings,
    pub stored: StoredPrint,
    pub font_size: f64,
}

/// What a wizard writes, before the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub parts: Vec<Part>,
    pub bounds: Bounds,
    pub print: PrintSettings,
    pub stored: StoredPrint,
}

fn pt(cm: f64) -> f64 {
    cm / 2.54 * PT_PER_INCH
}

/// The wizard's *Contenu*: returns become CR, the rest is kept as typed.
pub fn merge_text(content: &str) -> String {
    content.replace("\r\n", "\r").replace('\n', "\r")
}

fn parts(header: f64, body: f64) -> Vec<Part> {
    let mut parts = vec![Part::new(PART_BODY, header, body)];
    if header > 0.0 {
        parts.insert(0, Part::new(PART_HEADER, 0.0, header));
    }
    parts
}

/// The label layout of `format` (module notes).
pub fn label_plan(format: &LabelFormat) -> Plan {
    let per_row = f64::from(format.per_row.max(1));
    let col = ((pt(format.width) * per_row).round() / per_row).trunc();
    // A standard format's sizes are its own data (§2.4.2).
    let own = format.reference == LabelFormat::J8159.reference;
    let (header, body) = if own {
        (HEADER, J8159_BODY)
    } else {
        let h = pt(format.height).round();
        ((h - DEFAULT_MARGIN).max(0.0), h)
    };
    let fixed = format.margins.map(|m| {
        if own {
            return J8159_MARGINS;
        }
        Margins {
            top: pt(m.top),
            bottom: pt(m.bottom),
            left: pt(m.left).round(),
            right: pt(m.right).round(),
        }
    });
    let margins = fixed.unwrap_or(Margins::all(DEFAULT_MARGIN));
    Plan {
        parts: parts(header, body),
        bounds: Bounds {
            top: header,
            left: INSET_LEFT,
            bottom: header + body,
            right: col - INSET_RIGHT,
        },
        print: PrintSettings {
            columns: Some(Columns {
                count: format.per_row,
                width: col,
                direction: Direction::Vertical,
            }),
            fixed_margins: fixed,
        },
        stored: StoredPrint {
            layout_width: PAGE_WIDTH - margins.left - margins.right,
            column_width: if own { J8159_COLUMN } else { col },
            columns: format.per_row,
            margins,
        },
    }
}

/// The envelope layout (module notes).
pub fn envelope_plan() -> Plan {
    let (h, b) = ENVELOPE_PARTS;
    Plan {
        parts: parts(h, b),
        bounds: ENVELOPE_ADDRESS,
        print: PrintSettings::default(),
        stored: StoredPrint {
            layout_width: PAGE_WIDTH - 2.0 * DEFAULT_MARGIN,
            column_width: 0.0,
            columns: DEFAULT_COLUMNS,
            margins: Margins::all(DEFAULT_MARGIN),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn make(
    file: &mut Vec<u8>,
    name: &str,
    occurrence: u32,
    content: &str,
    plan: Plan,
    in_menu: bool,
    parent: Option<u32>,
    who: Author<'_>,
    storage: Storage,
) -> Result<WizardLayout, ScriptError> {
    let id = create_layout(
        file,
        name,
        occurrence,
        NewKind::Form,
        in_menu,
        parent,
        who,
        storage,
    )?;
    set_parts(file, id, &plan.parts, who, storage)?;
    set_layout_props(file, id, plan.stored.fields(), who, storage)?;
    set_print_flags(file, id, PrintFlags::of(&plan.print), who, storage)?;
    // LAY-09 v1.5 §2.5: the merge content sets the placeholder bit.
    let text = merge_text(content);
    let mut record = text_record(plan.bounds);
    // §2.2 (`TextObj flags="10"`): and the text wraps inside the object
    // (🔸 the envelope's flags were not read).
    let flags = crate::layouts::text_flags_for(&text) | crate::layouts::TEXT_WRAP;
    crate::layouts::set_text_flags(&mut record, flags);
    if plan.print.columns.is_some()
        && let Some(mut style) = ObjectStyle::of(&record)
    {
        style.local.insert(PROP_VERTICAL_ALIGN, Prop::Int(1));
        record.set(5, Value::Bytes(style.encode().encode()));
    }
    let obj = NewObject {
        text: Some(text),
        ..record.into()
    };
    let body = Place::Part(plan.parts.len() as u32);
    let object = add_object(file, id, obj, body, who, storage)?;
    Ok(WizardLayout {
        id,
        object,
        bounds: plan.bounds,
        parts: plan.parts,
        print: plan.print,
        stored: plan.stored,
        font_size: FONT_SIZE,
    })
}

/// *Etiquettes*: layout `name` on `occurrence` for `format`, with one
/// merge text object holding `content` (§2.2, module notes).
#[allow(clippy::too_many_arguments)]
pub fn create_label_layout(
    file: &mut Vec<u8>,
    name: &str,
    occurrence: u32,
    format: &LabelFormat,
    content: &str,
    in_menu: bool,
    parent: Option<u32>,
    who: Author<'_>,
    storage: Storage,
) -> Result<WizardLayout, ScriptError> {
    let plan = label_plan(format);
    make(
        file, name, occurrence, content, plan, in_menu, parent, who, storage,
    )
}

/// *Enveloppes* (§2.3): no format screen; one merge text object in the
/// address area, no columns, no fixed margins.
#[allow(clippy::too_many_arguments)]
pub fn create_envelope_layout(
    file: &mut Vec<u8>,
    name: &str,
    occurrence: u32,
    content: &str,
    in_menu: bool,
    parent: Option<u32>,
    who: Author<'_>,
    storage: Storage,
) -> Result<WizardLayout, ScriptError> {
    make(
        file,
        name,
        occurrence,
        content,
        envelope_plan(),
        in_menu,
        parent,
        who,
        storage,
    )
}

/// v1.2 §2.4.1: `F1` byte 6 bit `04`, *Imprimer sur n colonne(s)*.
pub const F1_COLUMNS: u64 = 0x04 << 8;
/// `F1` byte 6 bit `01`, *Sens vertical* (clear: *Sens horizontal*).
pub const F1_VERTICAL: u64 = 0x01 << 8;
/// `F1` byte 7 bit `40`, *Utiliser des marges de page fixes*.
pub const F1_FIXED_MARGINS: u64 = 0x40;
/// `F1` byte 7 bit `80`, *Recto verso* (*Gauche* / *Droite* read
/// *Intérieure* / *Extérieure*).
pub const F1_DUPLEX: u64 = 0x80;
const F1_PRINT: u64 = F1_COLUMNS | F1_VERTICAL | F1_FIXED_MARGINS | F1_DUPLEX;

/// The check boxes and direction of *Format de modèle › Impression*, as
/// stored in `F1` (§2.4.1); each bit is independent of the others and of
/// the views and Quick Find bits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrintFlags {
    pub columns: bool,
    pub vertical: bool,
    pub fixed_margins: bool,
    pub duplex: bool,
}

impl PrintFlags {
    pub fn decode(f1: u64) -> Self {
        Self {
            columns: f1 & F1_COLUMNS != 0,
            vertical: f1 & F1_VERTICAL != 0,
            fixed_margins: f1 & F1_FIXED_MARGINS != 0,
            duplex: f1 & F1_DUPLEX != 0,
        }
    }

    /// `f1` with these four bits, every other bit kept.
    pub fn encode(self, f1: u64) -> u64 {
        let b = |on: bool, m: u64| if on { m } else { 0 };
        f1 & !F1_PRINT
            | b(self.columns, F1_COLUMNS)
            | b(self.vertical, F1_VERTICAL)
            | b(self.fixed_margins, F1_FIXED_MARGINS)
            | b(self.duplex, F1_DUPLEX)
    }

    fn of(p: &PrintSettings) -> Self {
        Self {
            columns: p.columns.is_some(),
            vertical: p
                .columns
                .is_some_and(|c| c.direction == Direction::Vertical),
            fixed_margins: p.fixed_margins.is_some(),
            duplex: false,
        }
    }
}

/// The print flags of layout `id`'s `F1`; `None` for an unknown layout.
pub fn read_print_flags(file: &[u8], id: u32) -> Result<Option<PrintFlags>, ScriptError> {
    Ok(read_layouts(file)?
        .get(&id)
        .map(|l| PrintFlags::decode(l.f1)))
}

/// Writes `flags` into layout `id`'s `F1` (entry and catalogue copy),
/// every other bit kept.
pub fn set_print_flags(
    file: &mut Vec<u8>,
    id: u32,
    flags: PrintFlags,
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    edit_f1(file, id, who, storage, |old| flags.encode(old))
}

/// *Format de modèle › Impression* answered *OK* (§2.4.1): `F1`'s bits,
/// and in key `02` field 11 = `count`, field 12 = the dialog's `margins`
/// (pt, written even with the fixed-margin box off) and field 10 = the
/// column width: with columns on, the existing field 10 when not 0 (v1.3,
/// E15: the wizard's 189 survives *OK*), else ([`PAGE_WIDTH`] − left −
/// right) / `count` (A4, 2 columns, 12 pt: 285,5), the page's own margins
/// ([`DEFAULT_MARGIN`]) without fixed ones; 0 with columns off.
pub fn set_print_setup(
    file: &mut Vec<u8>,
    id: u32,
    flags: PrintFlags,
    count: u32,
    margins: Margins,
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    // v1.3 (E15): an existing column width (the wizard's 189) is kept; the
    // formula applies only from « no columns » (field 10 = 0).
    let old = read_layouts(file)?
        .get(&id)
        .and_then(|l| l.props.as_deref())
        .and_then(Block::decode)
        .and_then(|b| b.float(10))
        .unwrap_or(0.0);
    let column_width = if !flags.columns || count == 0 {
        0.0
    } else if old > 0.0 {
        old
    } else {
        // (A new layout still holds 36 pt margins nobody uses.)
        let sides = match flags.fixed_margins {
            true => margins.left + margins.right,
            false => 2.0 * DEFAULT_MARGIN,
        };
        (PAGE_WIDTH - sides) / f64::from(count)
    };
    let fields = StoredPrint {
        layout_width: 0.0,
        column_width,
        columns: count,
        margins,
    }
    .fields()
    .into_iter()
    .filter(|(n, _)| *n != 8)
    .collect();
    set_layout_props(file, id, fields, who, storage)?;
    set_print_flags(file, id, flags, who, storage)
}

/// The §2.4 print setup of layout `id`; `None` without one.
pub fn read_print_setup(file: &[u8], id: u32) -> Result<Option<StoredPrint>, ScriptError> {
    Ok(read_layouts(file)?
        .get(&id)
        .and_then(|l| l.props.as_deref())
        .and_then(StoredPrint::decode))
}
