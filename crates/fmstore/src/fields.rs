//! SCH-02 v1.0: the field catalog of a table, kinds, types, repetitions,
//! names, and create / rename / retype / delete.
//!
//! - [`read_fields`]: the catalog `t/03` (same structure as SCH-01's, plus
//!   the type index `t/03/01/06`), each entry's definition, comment,
//!   formula subtree (opaque), `D8`, `DA`, `FB` and metadata.
//! - [`Definition`]: the 26-byte `02`; [`Definition::field_type`] gives
//!   `FieldType`'s words.
//! - [`create_field`] / [`rename_field`] / [`set_type`] / [`delete_field`]:
//!   the §2.5 changes; [`write_defaults`]: the 5 default fields of §2.6.
//!
//! SCH-03 v1.1 (options, [`crate::options`]):
//! - [`Definition::options`]: bytes 2–23 as typed [`Options`];
//!   [`Field`] reads the side keys `0C`, `0D`, `21`, `22` (text), `26`
//!   (🔸 opaque) and the per-field lists `t/03/01/0E/FFF0/f`;
//! - [`create_field`] / [`set_options`] write the words, the side keys
//!   ([`SideKeys`]) and keep the lists in step ([`sync_lists`]);
//! - REC-02 §2.4: a calculation referencing a global is unstored (W4
//!   `0002`), [`calc_options`], applied by [`create_calc_field`] /
//!   [`set_calc_options`];
//! - the 5 default fields get their §2.5 options ([`default_options`]).
//!
//! FND-06 v1.0: a summary field's options, key `09`
//! ([`crate::options::SummaryOptions`], [`Field::summary`]);
//! [`create_summary_field`].
//!   🔸 The primary key's auto-enter formula (`05`) is CAL-42: not
//!   written (chosen), so the field has W5 `0008` and no formula yet.
//!
//! What belongs to later milestones, each choice marked "chosen":
//! - a calculation's formula `05` is caller-supplied raw items; stored
//!   results are not written into the records (CAL);
//! - the layout (LAY): a new field is not placed on `04/05`, a deleted one
//!   is not removed from it;
//! - retype only between the standard types text, number, date, time and
//!   timestamp (§4: container, calculation and summary are 🔸).

use std::collections::BTreeMap;
use std::fmt;

use crate::index::Lang;
use crate::options::{AutoValue, IndexLang, Options, SummaryOptions};
use crate::record::{MOD_COUNT_KEY, parse_field_key};
use crate::stream::{EncodeError, FileError, FullKey, Key};
use crate::tables::{
    self, Author, COUNT, ENTRIES, FB, HEADER, Items, LAST_ID, Meta, NAME, NAME_INDEX, NameError,
    ORDER_INDEX, TABLES, TableError, check_name, collation_key, commit, get, get_text, id_value,
    join, key_number, marker, parse_id_value, read_cat, read_meta, remove_under, set_text, touch,
};
use crate::tree::{ItemKey, ItemKind};
use crate::update::{Layout, UpdateError};

/// The field catalog's key under the table subtree (`8001/03`).
pub const FIELDS: u8 = 0x03;
/// The records' key under the table subtree (`8001/05/r`, STO-04 §2.1).
pub const RECORDS: u8 = 0x05;
/// The first field a user adds (§2.1); 1–5 are the default fields.
pub const FIRST_FIELD_ID: u32 = 6;
/// Length of the definition `02` (§2.3).
pub const DEFINITION_LEN: usize = 26;
/// Bytes 2–23 of a plain new field: §2.3 gives `00 00 00 00 00 18 …`;
/// chosen: zero after that (🔸 SCH-03).
pub const PLAIN_OPTIONS: [u8; 22] = {
    let mut o = [0; 22];
    o[5] = 0x18;
    o
};

const DEFINITION: u8 = 0x02;
/// SCH-03 §2.2 side keys of the field entry.
const NEXT_SERIAL: u8 = 0x0C;
const AUTO_DATA: u8 = 0x0D;
const RANGE_LOW: u8 = 0x21;
const RANGE_HIGH: u8 = 0x22;
const KEY_26: u8 = 0x26;
/// SCH-03 §2.3: `t/03/01/0E/FFF0/f`.
const LISTS: [&[u8]; 2] = [&[0x0E], &[0xFF, 0xF0]];
/// `FF00`: a value at creation (SCH-03 §2.3).
pub const AT_CREATE: [u8; 2] = [0xFF, 0x00];
/// `FF01`: 🔸 `00` on calculations.
pub const FF01: [u8; 2] = [0xFF, 0x01];
/// `FF02`: a value at modification or commit.
pub const AT_COMMIT: [u8; 2] = [0xFF, 0x02];
const COMMENT: u8 = 0x03;
const FORMULA: u8 = 0x05;
const TYPE_INDEX: u8 = 0x06;
const DA: u8 = 0xDA;
/// FND-06 §2.2: a summary field's options.
const SUMMARY: u8 = 0x09;
/// `FB` on a calculation field and after a type change (§2.2, 🔸).
const FB_SET: [u8; 2] = [0x01, 0x01];

/// Byte 0 of the definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Standard = 1,
    Calculation = 2,
    Summary = 3,
}

impl Kind {
    pub fn from_byte(b: u8) -> Option<Self> {
        Some(match b {
            1 => Self::Standard,
            2 => Self::Calculation,
            3 => Self::Summary,
            _ => return None,
        })
    }

    /// `FieldType`'s first word. 🔸 Only stored calculations were observed
    /// (`StoredCalc`); storage is SCH-03, so every calculation gets it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Calculation => "StoredCalc",
            Self::Summary => "Summary",
        }
    }
}

/// Byte 1 of the definition: the data type, or a calculation's or
/// summary's result type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DataType {
    Text = 1,
    Number = 2,
    Date = 3,
    Time = 4,
    Timestamp = 5,
    Container = 6,
}

impl DataType {
    pub const ALL: [Self; 6] = [
        Self::Text,
        Self::Number,
        Self::Date,
        Self::Time,
        Self::Timestamp,
        Self::Container,
    ];

    pub fn from_byte(b: u8) -> Option<Self> {
        Self::ALL.get(usize::from(b).checked_sub(1)?).copied()
    }

    /// `FieldType`'s second word.
    pub fn word(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Date => "Date",
            Self::Time => "Time",
            Self::Timestamp => "Timestamp",
            Self::Container => "Container",
        }
    }
}

/// The 26-byte definition `02` (§2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Definition(pub [u8; DEFINITION_LEN]);

impl Definition {
    pub fn new(kind: Kind, ty: DataType, repetitions: u16, options: [u8; 22]) -> Self {
        let mut b = [0; DEFINITION_LEN];
        b[0] = kind as u8;
        b[1] = ty as u8;
        b[2..24].copy_from_slice(&options);
        b[24..].copy_from_slice(&repetitions.to_be_bytes());
        Self(b)
    }

    pub fn parse(v: &[u8]) -> Option<Self> {
        Some(Self(v.try_into().ok()?))
    }

    pub fn kind(&self) -> Option<Kind> {
        Kind::from_byte(self.0[0])
    }

    pub fn data_type(&self) -> Option<DataType> {
        DataType::from_byte(self.0[1])
    }

    /// Bytes 2–23 as SCH-03 words W1–W11.
    pub fn options(&self) -> Options {
        let mut b = [0; 22];
        b.copy_from_slice(&self.0[2..24]);
        Options::from_bytes(&b)
    }

    /// This definition with bytes 2–23 = `o`.
    pub fn with_options(mut self, o: Options) -> Self {
        self.0[2..24].copy_from_slice(&o.bytes());
        self
    }

    /// Bytes 24–25, big-endian: SCH-03's W12, the same bytes.
    pub fn repetitions(&self) -> u16 {
        u16::from_be_bytes([self.0[24], self.0[25]])
    }

    /// `FieldType`'s words (§2.1): kind, type, index state, repetitions,
    /// for example `Standard Text Unindexed 1`; indexed:
    /// [`Options::indexed`].
    pub fn field_type(&self) -> Option<String> {
        Some(format!(
            "{} {} {} {}",
            self.kind()?.word(),
            self.data_type()?.word(),
            if self.options().indexed() {
                "Indexed"
            } else {
                "Unindexed"
            },
            self.repetitions()
        ))
    }
}

/// The type index key (§2.2): kind, type × 4, then the name's collation
/// key.
pub fn type_key(kind: u8, ty: u8, name: &str) -> Key {
    [&[kind, ty.wrapping_mul(4)][..], &collation_key(name).0].concat()
}

/// One field entry `t/03/05/f`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Field {
    pub id: u32,
    /// `10`; empty when absent or not text.
    pub name: String,
    /// `02`; `None` when absent or not 26 bytes.
    pub definition: Option<Definition>,
    /// `03`.
    pub comment: Option<String>,
    /// Everything under `05`, keys relative to it, raw (CAL domain).
    pub formula: BTreeMap<ItemKey, Vec<u8>>,
    /// `D8`.
    pub uid: Option<Vec<u8>>,
    /// `DA`, raw (🔸).
    pub da: Option<Vec<u8>>,
    /// `FB`, raw (🔸).
    pub fb: Option<Vec<u8>>,
    /// SCH-03 §2.2 keys `0C`, `0D`, `21`, `22`.
    pub side: SideKeys,
    /// `26`, raw (🔸 SCH-03 §2.2).
    pub key26: Option<Vec<u8>>,
    /// The values under `t/03/01/0E/FFF0/f` (SCH-03 §2.3), raw.
    pub lists: BTreeMap<Key, Vec<u8>>,
    /// `09`, a summary field's options (FND-06); `None` when absent or not
    /// 30 bytes of a known operation.
    pub summary: Option<SummaryOptions>,
    pub meta: Meta,
}

impl Field {
    /// `FF00` = `01`.
    pub fn at_create(&self) -> bool {
        self.lists.get(&AT_CREATE[..]).is_some_and(|v| v == &[1])
    }

    /// `FF02` = `01`.
    pub fn at_commit(&self) -> bool {
        self.lists.get(&AT_COMMIT[..]).is_some_and(|v| v == &[1])
    }

    /// The definition's options, [`Options::default`] without one.
    pub fn options(&self) -> Options {
        self.definition.map(|d| d.options()).unwrap_or_default()
    }
}

/// The text side keys of a field entry (SCH-03 §2.2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SideKeys {
    /// `0C`: the next serial value.
    pub next_serial: Option<String>,
    /// `0D`: the auto-enter data.
    pub data: Option<String>,
    /// `21`: the range's low bound.
    pub range_low: Option<String>,
    /// `22`: the range's high bound.
    pub range_high: Option<String>,
}

/// A table's field catalog `t/03`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldCatalog {
    /// Header `00`.
    pub last_id: Option<u32>,
    /// Header `04`.
    pub count: u32,
    /// Header `01`: collation key → id.
    pub names: BTreeMap<Key, u32>,
    /// Header `03`: position → id.
    pub order: BTreeMap<u32, u32>,
    /// Header `06`: [`type_key`] → id.
    pub types: BTreeMap<Key, u32>,
    /// Header `D8`.
    pub uid: Option<Vec<u8>>,
    pub meta: Meta,
    pub fields: BTreeMap<u32, Field>,
}

impl FieldCatalog {
    /// The fields in order-index order, then any the index misses, by id.
    pub fn list(&self) -> Vec<&Field> {
        let mut out: Vec<&Field> = self
            .order
            .values()
            .filter_map(|id| self.fields.get(id))
            .collect();
        out.extend(
            self.fields
                .values()
                .filter(|f| !self.order.values().any(|&i| i == f.id)),
        );
        out
    }

    /// The field named `name` exactly.
    pub fn named(&self, name: &str) -> Option<&Field> {
        self.fields.values().find(|f| f.name == name)
    }
}

pub(crate) fn base(table: &Key) -> Vec<Key> {
    vec![table.clone(), vec![FIELDS]]
}

fn lists_node(table: &Key, id: u32) -> Option<FullKey> {
    Some(join(
        &base(table),
        &[&[HEADER], LISTS[0], LISTS[1], &key_number(id)?],
    ))
}

pub(crate) fn read_fc(m: &Items, table: &Key) -> FieldCatalog {
    let b = base(table);
    let c = read_cat(m, &b);
    let h = join(&b, &[&[HEADER], &[TYPE_INDEX]]);
    let types = m
        .iter()
        .filter(|(i, _)| i.kind == ItemKind::Value && i.full.len() == h.len() + 1)
        .filter(|(i, _)| i.full.starts_with(&h))
        .filter_map(|(i, v)| Some((i.full[h.len()].clone(), parse_id_value(v)?)))
        .collect();
    let fields = c
        .entries
        .into_values()
        .map(|e| {
            let at = join(&b, &[&[ENTRIES], &key_number(e.id).unwrap_or_default()]);
            let f = join(&at, &[&[FORMULA]]);
            let formula = tables::under(m, &f)
                .map(|(k, v)| {
                    let rel = ItemKey {
                        full: k.full[f.len()..].to_vec(),
                        kind: k.kind,
                    };
                    (rel, v.clone())
                })
                .collect();
            let lists = lists_node(table, e.id)
                .map(|n| {
                    tables::under(m, &n)
                        .filter(|(k, _)| k.kind == ItemKind::Value)
                        .filter(|(k, _)| k.full.len() == n.len() + 1)
                        .map(|(k, v)| (k.full[n.len()].clone(), v.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let text = |k: u8| get_text(m, &join(&at, &[&[k]]));
            let field = Field {
                side: SideKeys {
                    next_serial: text(NEXT_SERIAL),
                    data: text(AUTO_DATA),
                    range_low: text(RANGE_LOW),
                    range_high: text(RANGE_HIGH),
                },
                key26: get(m, join(&at, &[&[KEY_26]])).cloned(),
                lists,
                id: e.id,
                name: e.name,
                definition: get(m, join(&at, &[&[DEFINITION]])).and_then(|v| Definition::parse(v)),
                comment: get_text(m, &join(&at, &[&[COMMENT]])),
                formula,
                uid: e.uid,
                da: get(m, join(&at, &[&[DA]])).cloned(),
                summary: get(m, join(&at, &[&[SUMMARY]])).and_then(|v| SummaryOptions::parse(v)),
                fb: e.fb,
                meta: read_meta(m, &at),
            };
            (e.id, field)
        })
        .collect();
    FieldCatalog {
        last_id: c.last_id,
        count: c.count,
        names: c.names,
        order: c.order,
        types,
        uid: c.uid,
        meta: c.meta,
        fields,
    }
}

/// Reads the field catalog of table `table` (a base table id, 129 …).
pub fn read_fields(file: &[u8], table: u32) -> Result<FieldCatalog, FileError> {
    let key = key_number(table).unwrap_or_default();
    Ok(read_fc(&tables::items_under(file, &base(&key))?, &key))
}

/// Why a field operation failed; the file is then unchanged except for
/// [`TableError::Update`] inside [`FieldError::Table`] (🔸 STO-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldError {
    /// Empty or too long (the table messages, §2.4).
    Name(NameError),
    /// Already used in the table; the name is quoted in the message.
    Taken(String),
    /// No base table with this id.
    NoTable(u32),
    /// No field with this id.
    NotFound(u32),
    /// 0 repetitions.
    Repetitions,
    /// A change SCH-02 leaves 🔸 (§4), not implemented.
    Unsupported(&'static str),
    Table(TableError),
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(e) => e.fmt(f),
            Self::Taken(n) => write!(
                f,
                "Le nom “{n}” est déjà utilisé. Veuillez indiquer un nom unique."
            ),
            Self::NoTable(id) => write!(f, "no table {id}"),
            Self::NotFound(id) => write!(f, "no field {id}"),
            Self::Repetitions => f.write_str("at least one repetition"),
            Self::Unsupported(what) => write!(f, "not supported: {what}"),
            Self::Table(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for FieldError {}

impl From<TableError> for FieldError {
    fn from(e: TableError) -> Self {
        match e {
            TableError::Name(n) => Self::Name(n),
            e => Self::Table(e),
        }
    }
}
impl From<FileError> for FieldError {
    fn from(e: FileError) -> Self {
        Self::Table(e.into())
    }
}
impl From<EncodeError> for FieldError {
    fn from(e: EncodeError) -> Self {
        Self::Table(e.into())
    }
}
impl From<UpdateError> for FieldError {
    fn from(e: UpdateError) -> Self {
        Self::Table(e.into())
    }
}

/// §2.4: the table rules ([`check_name`]; 🔸 a leading space is trimmed as
/// for tables), with the field duplicate message quoting the cleaned name.
fn check_field_name(
    fc: &FieldCatalog,
    name: &str,
    except: u32,
) -> Result<tables::Name, FieldError> {
    let clean = check_name(name, []).map_err(FieldError::Name)?;
    check_name(
        name,
        fc.fields
            .values()
            .filter(|f| f.id != except)
            .map(|f| f.name.as_str()),
    )
    .map_err(|e| match e {
        NameError::Taken => FieldError::Taken(clean.name.clone()),
        e => FieldError::Name(e),
    })
}

/// A field to create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewField {
    pub kind: Kind,
    pub data_type: DataType,
    pub repetitions: u16,
    /// Definition bytes 2–23 (SCH-03).
    pub options: Options,
    /// SCH-03 §2.2 side keys; `0C` = `1` is added when an auto-enter
    /// option is set and none is given.
    pub side: SideKeys,
    pub comment: Option<String>,
    /// Items under `05`, keys relative to it (CAL; opaque).
    pub formula: BTreeMap<ItemKey, Vec<u8>>,
}

impl NewField {
    /// A plain standard field of type `ty`, 1 repetition, in a file
    /// whose locale is `locale`: index language
    /// [`fmlocale::default_index_language`] (LOC-02 §2.3, 🔸 for a field
    /// added after the first table).
    pub fn standard_in(ty: DataType, locale: &fmlocale::LocaleElements) -> Self {
        let lang = IndexLang::from_code(fmlocale::default_index_language(locale));
        let mut f = Self::standard(ty);
        f.options = f.options.with_index_lang(lang);
        f
    }

    /// A plain standard field of type `ty`, 1 repetition (W3 French).
    pub fn standard(ty: DataType) -> Self {
        Self {
            kind: Kind::Standard,
            data_type: ty,
            repetitions: 1,
            options: Options::PLAIN,
            side: SideKeys::default(),
            comment: None,
            formula: BTreeMap::new(),
        }
    }
}

/// Adds a field entry with id ≥ `first`: SCH-01's entry and indexes, then
/// the definition, comment, `DA`, `FB` = `0101` for a calculation, the
/// formula subtree and the type index entry.
#[allow(clippy::too_many_arguments)]
fn add_field(
    m: &mut Items,
    table: &Key,
    first: u32,
    name: &str,
    def: Definition,
    comment: Option<&str>,
    da: Option<&str>,
    side: &SideKeys,
    formula: &BTreeMap<ItemKey, Vec<u8>>,
    who: Author<'_>,
) -> Result<u32, TableError> {
    let b = base(table);
    let fb = (def.0[0] == Kind::Calculation as u8).then_some(&FB_SET[..]);
    let (id, e) = tables::add_entry(m, &b, first, name, fb, who)?;
    m.insert(ItemKey::value(join(&e, &[&[DEFINITION]])), def.0.to_vec());
    if let Some(c) = comment {
        set_text(m, &join(&e, &[&[COMMENT]]), c)?;
    }
    if let Some(d) = da {
        set_text(m, &join(&e, &[&[DA]]), d)?;
    }
    write_side(m, &e, def, side)?;
    sync_lists(m, table, id, def)?;
    if !formula.is_empty() {
        let f = join(&e, &[&[FORMULA]]);
        marker(m, &f);
        for (k, v) in formula {
            let full = f.iter().chain(&k.full).cloned().collect();
            m.insert(ItemKey { full, kind: k.kind }, v.clone());
        }
    }
    let ti = join(&b, &[&[HEADER], &[TYPE_INDEX]]);
    marker(m, &ti);
    let idv = id_value(id).ok_or(TableError::NoId)?;
    m.insert(
        ItemKey::value(join(&ti, &[&type_key(def.0[0], def.0[1], name)])),
        idv,
    );
    Ok(id)
}

/// The 5 default fields (§2.6): id, name, type, comment, `DA`.
pub const DEFAULT_FIELDS: [(u32, &str, DataType, &str, &str); 5] = [
    (
        1,
        "Clé primaire",
        DataType::Text,
        "Identifiant unique de chaque enregistrement figurant dans cette table.",
        "#^FMI* #_FMI_0 ",
    ),
    (
        2,
        "Horodatage de création",
        DataType::Timestamp,
        "Date et heure de création de chaque enregistrement.",
        "#_FMI_0 ",
    ),
    (
        3,
        "Créé par",
        DataType::Text,
        "Nom de compte de l'utilisateur qui a créé chaque enregistrement.",
        "#_FMI_0 ",
    ),
    (
        4,
        "Horodatage de modification",
        DataType::Timestamp,
        "Date et heure de dernière modification de chaque enregistrement.",
        "#_FMI_0 ",
    ),
    (
        5,
        "Modifié par",
        DataType::Text,
        "Nom de compte de l'utilisateur qui a modifié chaque enregistrement en dernier.",
        "#_FMI_0 ",
    ),
];

/// The options of default field `id` (1–5) in a French file, SCH-03
/// §2.5: W1, W3, W4, W5, W7 as decoded; W9 = 1 (chosen, as every
/// auto-enter field of §3).
pub fn default_options(id: u32) -> Options {
    default_options_in(id, fmlocale::fr_fr())
}

/// [`default_options`] in a file of locale `locale` (LOC-02 §2.3): every
/// default field but the primary key, whatever its type, has the file
/// locale's index language ([`fmlocale::default_index_language`]); the
/// primary key is `Unicode` (2).
pub fn default_options_in(id: u32, locale: &fmlocale::LocaleElements) -> Options {
    let lang = fmlocale::default_index_language(locale);
    default_options_lang(id, IndexLang::from_code(lang))
}

fn default_options_lang(id: u32, lang: IndexLang) -> Options {
    let base = Options::PLAIN
        .with_index_lang(lang)
        .with_prohibit_modification(true)
        .with_not_empty(true)
        .with_no_override(true);
    let value = |v| base.with_auto_value(Some(v));
    match id {
        1 => base
            .with_auto_calc(true)
            .with_calc_replaces(true)
            .with_index_lang(IndexLang::Known(Lang::Unicode))
            .with_value_index(true)
            .with_unique(true),
        2 => value(AutoValue::CreationTimestamp).with_four_digit_year(true),
        3 => value(AutoValue::CreationAccount),
        4 => value(AutoValue::ModificationTimestamp).with_four_digit_year(true),
        5 => value(AutoValue::ModificationAccount),
        _ => Options::PLAIN,
    }
}

/// Writes the 5 default fields into the empty catalog of `table` (called
/// by [`tables::create_table_in`]), with [`default_options_in`], `0C` =
/// `1` and the `0E/FFF0` lists. Names and comments are the application
/// language's ([`crate::applang::current`], LOC-02 §2.4), the index
/// language the file locale's. 🔸 The primary key's formula `05` (CAL-42)
/// is not written.
pub(crate) fn write_defaults(
    m: &mut Items,
    table: &Key,
    who: Author<'_>,
    lang: IndexLang,
) -> Result<(), TableError> {
    for &(id, name, ty, comment, da) in crate::applang::current().default_fields {
        let def = Definition::new(
            Kind::Standard,
            ty,
            1,
            default_options_lang(id, lang).bytes(),
        );
        let got = add_field(
            m,
            table,
            id,
            name,
            def,
            Some(comment),
            Some(da),
            &SideKeys::default(),
            &BTreeMap::new(),
            who,
        )?;
        debug_assert_eq!(got, id);
    }
    Ok(())
}

/// The 5 default fields, ids 1 to 5, in `table`, just made without: as
/// [`tables::create_table`] writes them, for text indexed in `lang`.
pub fn create_default_fields(
    file: &mut Vec<u8>,
    table: u32,
    lang: IndexLang,
    who: Author<'_>,
    layout: Layout,
) -> Result<(), FieldError> {
    let before = tables::items(file)?;
    let mut m = before.clone();
    let t = table_key(&m, table)?;
    // (Ids are not given again after a deletion: the table is as new.)
    m.remove(&ItemKey::value(join(&base(&t), &[&[HEADER], &[LAST_ID]])));
    write_defaults(&mut m, &t, who, lang)?;
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// Writes keys `0C`, `0D`, `21`, `22` of entry `e` from `side` (absent →
/// removed); `0C` = `1` when a standard field has an auto-enter option and
/// `side` gives none (§2.2). `26` is not touched.
fn write_side(
    m: &mut Items,
    e: &[Key],
    def: Definition,
    side: &SideKeys,
) -> Result<(), EncodeError> {
    let auto = def.kind() == Some(Kind::Standard) && def.options().has_auto_enter();
    let serial = side
        .next_serial
        .clone()
        .or_else(|| auto.then(|| "1".to_string()));
    for (k, v) in [
        (NEXT_SERIAL, serial.as_deref()),
        (AUTO_DATA, side.data.as_deref()),
        (RANGE_LOW, side.range_low.as_deref()),
        (RANGE_HIGH, side.range_high.as_deref()),
    ] {
        set_text(m, &join(e, &[&[k]]), v.unwrap_or(""))?;
    }
    Ok(())
}

/// Keeps `t/03/01/0E/FFF0/<id>` in step with `def` (SCH-03 §2.3): a
/// standard field gets `FF00` = `01` ([`Options::at_create`]) and `FF02` =
/// `01` ([`Options::at_commit`]), each absent otherwise; a calculation
/// `FF00` = `FF01` = `00`; a summary neither. Other keys under the node
/// (🔸 `07`, a standard field's `FF01`) are kept. The node and its parents
/// get their markers; an empty node loses its marker (chosen: `0E` and
/// `FFF0` stay).
pub(crate) fn sync_lists(
    m: &mut Items,
    table: &Key,
    id: u32,
    def: Definition,
) -> Result<(), TableError> {
    let node = lists_node(table, id).ok_or(TableError::NoId)?;
    let o = def.options();
    let std = def.kind() == Some(Kind::Standard);
    let calc = def.kind() == Some(Kind::Calculation);
    for (k, v) in [
        (
            AT_CREATE,
            if calc {
                Some(0)
            } else {
                (std && o.at_create()).then_some(1)
            },
        ),
        (FF01, calc.then_some(0)),
        (AT_COMMIT, (std && o.at_commit()).then_some(1)),
    ] {
        let key = ItemKey::value(join(&node, &[&k]));
        match v {
            Some(v) => {
                m.insert(key, vec![v]);
            }
            None if k == FF01 && std => {}
            None => {
                m.remove(&key);
            }
        }
    }
    if m.keys()
        .any(|k| k.full.len() > node.len() && k.full.starts_with(&node))
    {
        for n in node.len() - 3..node.len() {
            marker(m, &node[..=n]);
        }
    } else {
        m.remove(&ItemKey::marker(node));
    }
    Ok(())
}

/// Sets the options of field `id` (SCH-03 §2.6 writer): definition bytes
/// 2–23 (kind, type and repetitions kept), the side keys as [`create_field`]
/// writes them, and the `0E/FFF0` lists; the entry's metadata is touched
/// (chosen, as a rename). `26`, the formula and every other key are kept.
pub fn set_options(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    options: Options,
    side: &SideKeys,
    who: Author<'_>,
    layout: Layout,
) -> Result<(), FieldError> {
    let before = tables::items(file)?;
    let mut m = before.clone();
    let t = table_key(&m, table)?;
    let fc = read_fc(&m, &t);
    let (_, def) = field(&fc, id)?;
    let new = def.with_options(options);
    let e = join(
        &base(&t),
        &[&[ENTRIES], &key_number(id).ok_or(TableError::NoId)?],
    );
    m.insert(ItemKey::value(join(&e, &[&[DEFINITION]])), new.0.to_vec());
    write_side(&mut m, &e, new, side)?;
    sync_lists(&mut m, &t, id, new)?;
    touch(&mut m, &e, who)?;
    // SCH-04 v1.7 §2.9: FileMaker rebuilds the table's dependency index.
    crate::relations::drop_table_uses(&mut m, table);
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// REC-02 §2.4: a calculation that references a global field of its own
/// table (`refs`, field ids of `fc`'s table) is never stored: W4 `0002` is
/// set whatever was asked, without an alert, so no record holds its
/// value. Other kinds and other references leave `options` as they are.
/// 🔸 Chosen: references through relationships are the caller's (FND-03
/// §2.6 makes those unstored too).
pub fn calc_options(fc: &FieldCatalog, kind: Kind, options: Options, refs: &[u32]) -> Options {
    let global = |id: &u32| {
        fc.fields
            .get(id)
            .and_then(|f| f.definition)
            .is_some_and(|d| d.options().global())
    };
    match kind {
        Kind::Calculation if refs.iter().any(global) => options.with_unstored(true),
        _ => options,
    }
}

/// [`create_field`] for a calculation whose formula references fields
/// `refs` of the same table: [`calc_options`] applied first.
pub fn create_calc_field(
    file: &mut Vec<u8>,
    table: u32,
    name: &str,
    spec: &NewField,
    refs: &[u32],
    who: Author<'_>,
    layout: Layout,
) -> Result<(u32, tables::Name), FieldError> {
    let fc = read_fields(file, table)?;
    let spec = NewField {
        options: calc_options(&fc, spec.kind, spec.options, refs),
        ..spec.clone()
    };
    create_field(file, table, name, &spec, who, layout)
}

/// [`set_options`] for a field whose formula references fields `refs` of
/// the same table: [`calc_options`] applied first.
#[allow(clippy::too_many_arguments)]
pub fn set_calc_options(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    options: Options,
    side: &SideKeys,
    refs: &[u32],
    who: Author<'_>,
    layout: Layout,
) -> Result<(), FieldError> {
    let fc = read_fields(file, table)?;
    let (_, def) = field(&fc, id)?;
    let kind = def.kind().ok_or(FieldError::NotFound(id))?;
    let options = calc_options(&fc, kind, options, refs);
    set_options(file, table, id, options, side, who, layout)
}

/// The definition item of field `id` and its value, if 26 bytes.
fn definition_at(m: &Items, t: &Key, id: u32) -> Option<(ItemKey, Definition)> {
    let k = key_number(id)?;
    let at = ItemKey::value(join(&base(t), &[&[ENTRIES], &k, &[DEFINITION]]));
    let def = Definition::parse(m.get(&at)?)?;
    Some((at, def))
}

/// The data type (or result type) of field `id`'s definition.
pub(crate) fn data_type_at(m: &Items, t: &Key, id: u32) -> Option<DataType> {
    definition_at(m, t, id)?.1.data_type()
}

/// The sub-indexes field `id`'s definition says exist (SCH-03 v1.1: W4
/// `8000` → `00`, `2000` → `01`); empty when none is flagged.
pub(crate) fn flagged_subs(m: &Items, t: &Key, id: u32) -> Vec<crate::index::Sub> {
    use crate::index::Sub;
    let Some((_, d)) = definition_at(m, t, id) else {
        return Vec::new();
    };
    let o = d.options();
    [(o.value_index(), Sub::Whole), (o.word_index(), Sub::Words)]
        .into_iter()
        .filter_map(|(on, s)| on.then_some(s))
        .collect()
}

/// REC-03b §2.2, option 2: removes the subtree `t/01/f` and clears W4
/// `8000` and `2000` of the field's definition (when it has one); every
/// other bit, `4000` included, is kept. No metadata is touched (chosen:
/// the writer's change, not the user's).
pub(crate) fn drop_index(m: &mut Items, t: &Key, id: u32) -> Result<(), EncodeError> {
    let f = u16::try_from(id).map_err(|_| EncodeError::KeyOverflow)?;
    remove_under(m, &crate::index::field_node(t, f)?);
    if let Some((at, def)) = definition_at(m, t, id).filter(|(_, d)| d.options().indexed()) {
        let o = def.options().with_value_index(false).with_word_index(false);
        m.insert(at, def.with_options(o).0.to_vec());
    }
    Ok(())
}

pub(crate) fn table_key(m: &Items, table: u32) -> Result<Key, FieldError> {
    let c = read_cat(m, &[vec![TABLES[0]], vec![TABLES[1]]]);
    match (c.entries.contains_key(&table), key_number(table)) {
        (true, Some(k)) => Ok(k),
        _ => Err(FieldError::NoTable(table)),
    }
}

/// Creates field `name` in table `table` (§2.5): id = header `00` + 1, at
/// least 6; entry, indexes and header updated. A warning name
/// ([`tables::Name::warning`]) does not stop it. Returns the id and the
/// stored name.
pub fn create_field(
    file: &mut Vec<u8>,
    table: u32,
    name: &str,
    spec: &NewField,
    who: Author<'_>,
    layout: Layout,
) -> Result<(u32, tables::Name), FieldError> {
    if spec.repetitions == 0 {
        return Err(FieldError::Repetitions);
    }
    let before = tables::items(file)?;
    let mut m = before.clone();
    let t = table_key(&m, table)?;
    let name = check_field_name(&read_fc(&m, &t), name, 0)?;
    let def = Definition::new(
        spec.kind,
        spec.data_type,
        spec.repetitions,
        spec.options.bytes(),
    );
    let id = add_field(
        &mut m,
        &t,
        FIRST_FIELD_ID,
        &name.name,
        def,
        spec.comment.as_deref(),
        None,
        &spec.side,
        &spec.formula,
        who,
    )?;
    // SCH-04 v1.7 §2.9: FileMaker rebuilds the table's dependency index.
    crate::relations::drop_table_uses(&mut m, table);
    commit(file, &before, &m, layout)?;
    Ok((id, name))
}

/// Creates a summary field (FND-06 §2.2): definition kind `03`, result
/// type [`SummaryOp::result_type`](crate::options::SummaryOp::result_type),
/// the plain options words, 1 repetition, and key `09` = `options`. The
/// summarised and second fields must be fields of the table.
pub fn create_summary_field(
    file: &mut Vec<u8>,
    table: u32,
    name: &str,
    options: &SummaryOptions,
    who: Author<'_>,
    layout: Layout,
) -> Result<(u32, tables::Name), FieldError> {
    let before = tables::items(file)?;
    let mut m = before.clone();
    let t = table_key(&m, table)?;
    let fc = read_fc(&m, &t);
    for id in [Some(options.field), options.second].into_iter().flatten() {
        field(&fc, id)?;
    }
    let name = check_field_name(&fc, name, 0)?;
    let def = Definition::new(
        Kind::Summary,
        options.operation.result_type(),
        1,
        PLAIN_OPTIONS,
    );
    let id = add_field(
        &mut m,
        &t,
        FIRST_FIELD_ID,
        &name.name,
        def,
        None,
        None,
        &SideKeys::default(),
        &BTreeMap::new(),
        who,
    )?;
    let at = join(
        &base(&t),
        &[
            &[ENTRIES],
            &key_number(id).ok_or(TableError::NoId)?,
            &[SUMMARY],
        ],
    );
    m.insert(ItemKey::value(at), options.bytes().to_vec());
    // SCH-04 v1.7 §2.9: FileMaker rebuilds the table's dependency index.
    crate::relations::drop_table_uses(&mut m, table);
    commit(file, &before, &m, layout)?;
    Ok((id, name))
}

/// Writes `0C` (the next serial value) of field `id`.
pub(crate) fn set_next_serial(
    m: &mut Items,
    table: &Key,
    id: u32,
    next: &str,
) -> Result<(), EncodeError> {
    let e = join(
        &base(table),
        &[&[ENTRIES], &key_number(id).ok_or(EncodeError::KeyOverflow)?],
    );
    let at = join(&e, &[&[NEXT_SERIAL]]);
    set_text(m, &at, next)?;
    if next.is_empty() {
        // Present with 0 bytes (REC-06 V03): a missing key counts as 1.
        m.insert(ItemKey::value(at), vec![]);
    }
    Ok(())
}

fn field(fc: &FieldCatalog, id: u32) -> Result<(&Field, Definition), FieldError> {
    let f = fc.fields.get(&id).ok_or(FieldError::NotFound(id))?;
    let def = f.definition.ok_or(FieldError::Unsupported(
        "field without a 26-byte definition",
    ))?;
    Ok((f, def))
}

/// Replaces the entry of `id` in index `ix`, whatever its key, with `new`.
fn rekey(m: &mut Items, ix: &[Key], new: Key, id: u32) -> Result<(), FieldError> {
    let idv = id_value(id).ok_or(TableError::NoId)?;
    tables::unindex(m, ix, &idv);
    m.insert(ItemKey::value(join(ix, &[&new])), idv);
    Ok(())
}

/// Renames field `id` (§2.5): `10`, the entry's metadata (count + 1), the
/// name and type index keys; nothing else (chosen: the catalog header's
/// metadata is not touched). The same name changes nothing.
pub fn rename_field(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    name: &str,
    who: Author<'_>,
    layout: Layout,
) -> Result<tables::Name, FieldError> {
    let before = tables::items(file)?;
    let mut m = before.clone();
    let t = table_key(&m, table)?;
    let fc = read_fc(&m, &t);
    let (f, def) = field(&fc, id)?;
    let new = check_field_name(&fc, name, id)?;
    if new.name == f.name {
        return Ok(new);
    }
    let b = base(&t);
    let e = join(&b, &[&[ENTRIES], &key_number(id).ok_or(TableError::NoId)?]);
    set_text(&mut m, &join(&e, &[&[NAME]]), &new.name)?;
    touch(&mut m, &e, who)?;
    let h = join(&b, &[&[HEADER]]);
    rekey(
        &mut m,
        &join(&h, &[&[NAME_INDEX]]),
        collation_key(&new.name).0,
        id,
    )?;
    rekey(
        &mut m,
        &join(&h, &[&[TYPE_INDEX]]),
        type_key(def.0[0], def.0[1], &new.name),
        id,
    )?;
    commit(file, &before, &m, layout)?;
    Ok(new)
}

/// Changes the type of standard field `id` to `ty` (§2.5): definition byte
/// 1, the type index key, `FB` = `0101`; record values untouched (§2.7).
/// Only text, number, date, time and timestamp, from and to (§4 🔸:
/// container, calculation and summary are refused). The same type changes
/// nothing. Chosen: no metadata is touched (§2.5 lists none). The field's
/// index is dropped, whatever its language ([`drop_index`]): the keys of
/// a non-text index are REC-04, not known here.
pub fn set_type(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    ty: DataType,
    layout: Layout,
) -> Result<(), FieldError> {
    let before = tables::items(file)?;
    let mut m = before.clone();
    let t = table_key(&m, table)?;
    let fc = read_fc(&m, &t);
    let (f, def) = field(&fc, id)?;
    if def.kind() != Some(Kind::Standard) {
        return Err(FieldError::Unsupported(
            "type change of a calculation or summary",
        ));
    }
    let old = def.data_type();
    if old == Some(ty) {
        return Ok(());
    }
    if old.is_none_or(|o| o == DataType::Container) || ty == DataType::Container {
        return Err(FieldError::Unsupported("type change from or to container"));
    }
    let mut new = def;
    new.0[1] = ty as u8;
    let b = base(&t);
    let e = join(&b, &[&[ENTRIES], &key_number(id).ok_or(TableError::NoId)?]);
    m.insert(ItemKey::value(join(&e, &[&[DEFINITION]])), new.0.to_vec());
    m.insert(ItemKey::value(join(&e, &[&[FB]])), FB_SET.to_vec());
    rekey(
        &mut m,
        &join(&b, &[&[HEADER], &[TYPE_INDEX]]),
        type_key(new.0[0], new.0[1], &f.name),
        id,
    )?;
    drop_index(&mut m, &t, id)?;
    // SCH-04 v1.7 §2.9: FileMaker rebuilds the table's dependency index.
    crate::relations::drop_table_uses(&mut m, table);
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// Deletes field `id` (§2.5, F4): its entry and its name, order and type
/// index entries; `04` − 1, `00` kept; the order index renumbered from 1;
/// the header metadata touched (chosen, as SCH-01). In every record of the
/// table, the field's values (every repetition) are removed and `FC` goes
/// up by one (F4: on all records, holding a value or not; absent counts as
/// 0). The field's index `t/01/f` is removed with it (REC-03b).
pub fn delete_field(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    who: Author<'_>,
    layout: Layout,
) -> Result<(), FieldError> {
    let before = tables::items(file)?;
    let mut m = before.clone();
    let t = table_key(&m, table)?;
    let fc = read_fc(&m, &t);
    fc.fields.get(&id).ok_or(FieldError::NotFound(id))?;
    let key = key_number(id).ok_or(TableError::NoId)?;
    let b = base(&t);
    let h = join(&b, &[&[HEADER]]);
    for k in [NAME_INDEX, ORDER_INDEX, TYPE_INDEX] {
        let ix = join(&h, &[&[k]]);
        m.retain(|i, _| {
            !(i.kind == ItemKind::Value && i.full.len() == ix.len() + 1 && i.full.starts_with(&ix))
        });
    }
    let keep = |v: &u32| *v != id;
    for (pos, &fid) in fc.order.values().filter(|v| keep(v)).enumerate() {
        let v = id_value(fid).ok_or(TableError::NoId)?;
        let p = (pos as u32 + 1).to_be_bytes();
        m.insert(ItemKey::value(join(&h, &[&[ORDER_INDEX], &p])), v);
    }
    for (ix, map) in [(NAME_INDEX, &fc.names), (TYPE_INDEX, &fc.types)] {
        for (k, fid) in map.iter().filter(|(_, v)| keep(v)) {
            let v = id_value(*fid).ok_or(TableError::NoId)?;
            m.insert(ItemKey::value(join(&h, &[&[ix], k])), v);
        }
    }
    if let Ok(f) = u16::try_from(id) {
        remove_under(&mut m, &crate::index::field_node(&t, f)?);
    }
    remove_under(&mut m, &join(&b, &[&[ENTRIES], &key]));
    if let Some(n) = lists_node(&t, id) {
        remove_under(&mut m, &n);
    }
    m.insert(
        ItemKey::value(join(&h, &[&[COUNT]])),
        fc.count.saturating_sub(1).to_be_bytes().to_vec(),
    );
    touch(&mut m, &h, who)?;
    let recs = vec![t.clone(), vec![RECORDS]];
    let records: std::collections::BTreeSet<FullKey> = m
        .keys()
        .filter(|k| k.full.len() >= 3 && k.full.starts_with(&recs))
        .map(|k| k.full[..3].to_vec())
        .collect();
    let gone = |k: &[u8]| parse_field_key(k).is_some_and(|(f, _)| u32::from(f) == id);
    for r in records {
        m.retain(|k, _| !(k.full.len() > 3 && k.full.starts_with(&r) && gone(&k.full[3])));
        let fck = ItemKey::value(join(&r, &[&[MOD_COUNT_KEY]]));
        // REC-01 v1.3: a length byte, then the count's key number.
        let n = m.get(&fck).and_then(|v| crate::tables::parse_id_value(v));
        if let Some(v) = crate::tables::id_value(n.unwrap_or(0) + 1) {
            m.insert(fck, v);
        }
    }
    // SCH-04 v1.7 §2.9: FileMaker rebuilds the table's dependency index.
    crate::relations::drop_table_uses(&mut m, table);
    commit(file, &before, &m, layout)?;
    Ok(())
}
