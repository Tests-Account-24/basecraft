//! LAY-11 v1.1: the label and envelope layouts of *Nouveau modèle/rapport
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
//! **Not stored (🔸 §2.4):** the two check boxes and *Sens vertical*; the
//! 16 pt font size (no style property number known). They are returned in
//! [`PrintSettings`] and [`WizardLayout::font_size`]. Fields 9, 13–17 are
//! not written.
//!
//! **Sizes (§2.5).** Lengths cm → pt at 72 per inch, rounded, except the
//! label height, at [`LABEL_HEIGHT_UNITS_PER_INCH`] = 96 as observed (🔸
//! a wizard defect; set 72 for true sizes). The page is A4,
//! [`PAGE_WIDTH`] = 595 pt (🔸 the file's page setup is not modelled).
//!
//! **Label layout (derived from the one `J8159` sample, 🔸):**
//! - column width = label width (6,703 cm → 190), stored as 190 −
//!   [`STORED_COLUMN_SHORTFALL`] = 189 (🔸 rounding, not explained);
//! - header 27, body = label height at 96 per inch (2,54 cm → 96);
//! - object = (27, 6, 27 + body, column − 9): inset 6 left, 9 right;
//! - fixed margins: top / bottom = the format's (0,42 cm → 12); left /
//!   right = the format's + 6 (→ 18, 🔸 observed, not explained);
//!   without fixed margins, 12 all round as stored for `ENV`;
//! - layout width = page width − left − right margin (595 − 36 = 559).
//!
//! **Envelope:** header 160, body 240, width 595 − 24 = 571, the object
//! at 284, 285, 400, 583; no columns (10 = 0, 11 = 2), margins 12 (🔸 the
//! envelope size is not known).

use crate::layouts::{
    Block, Bounds, NewKind, NewObject, PART_BODY, PART_HEADER, Part, Place, Value, add_object,
    create_layout, read_layouts, set_layout_props, set_parts, text_record,
};
use crate::scripts::ScriptError;
use crate::tables::Author;
use crate::update::Layout as Storage;

/// Points per inch, for widths and margins.
pub const PT_PER_INCH: f64 = 72.0;
/// 🔸 §2.5: the label wizard converts the label height at 96 per inch
/// (2,54 cm → 96 pt), not 72. Kept to match FileMaker's layouts.
pub const LABEL_HEIGHT_UNITS_PER_INCH: f64 = 96.0;
/// 🔸 §2.4: the stored column width is 1 pt under the label width (189
/// for 190).
pub const STORED_COLUMN_SHORTFALL: f64 = 1.0;
/// 🔸 A4 width in pt: the page setup of the observed file.
pub const PAGE_WIDTH: f64 = 595.0;
/// The default page margin, and the stored margins when unchecked.
pub const DEFAULT_MARGIN: f64 = 12.0;
/// Field 11 when columns are unchecked (§2.4).
pub const DEFAULT_COLUMNS: u32 = 2;
/// The label header height (§2.2).
pub const HEADER: f64 = 27.0;
/// The text object's font size (§2.2, §2.3); not stored.
pub const FONT_SIZE: f64 = 16.0;
/// The label object's left inset, also added to the side margins (🔸).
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

    /// *Autre* (🔸 not observed: the same formulas apply).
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

fn pt(cm: f64, per_inch: f64) -> f64 {
    (cm / 2.54 * per_inch).round()
}

/// The wizard's *Contenu*: returns become CR, the rest is kept as typed.
pub fn merge_text(content: &str) -> String {
    content.replace("\r\n", "\r").replace('\n', "\r")
}

fn parts(header: f64, body: f64) -> Vec<Part> {
    vec![
        Part::new(PART_HEADER, 0.0, header),
        Part::new(PART_BODY, header, body),
    ]
}

/// The label layout of `format` (module notes).
pub fn label_plan(format: &LabelFormat) -> Plan {
    let col = pt(format.width, PT_PER_INCH);
    let body = pt(format.height, LABEL_HEIGHT_UNITS_PER_INCH);
    let fixed = format.margins.map(|m| Margins {
        top: pt(m.top, PT_PER_INCH),
        bottom: pt(m.bottom, PT_PER_INCH),
        left: pt(m.left, PT_PER_INCH) + INSET_LEFT,
        right: pt(m.right, PT_PER_INCH) + INSET_LEFT,
    });
    let margins = fixed.unwrap_or(Margins::all(DEFAULT_MARGIN));
    Plan {
        parts: parts(HEADER, body),
        bounds: Bounds {
            top: HEADER,
            left: INSET_LEFT,
            bottom: HEADER + body,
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
            column_width: col - STORED_COLUMN_SHORTFALL,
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
    let obj = NewObject {
        text: Some(merge_text(content)),
        ..text_record(plan.bounds).into()
    };
    let object = add_object(file, id, obj, Place::Part(2), who, storage)?;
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

/// The §2.4 print setup of layout `id`; `None` without one.
pub fn read_print_setup(file: &[u8], id: u32) -> Result<Option<StoredPrint>, ScriptError> {
    Ok(read_layouts(file)?
        .get(&id)
        .and_then(|l| l.props.as_deref())
        .and_then(StoredPrint::decode))
}
