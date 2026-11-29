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
//! What belongs to later milestones, each choice marked "chosen":
//! - definition bytes 2–23 (SCH-03): [`PLAIN_OPTIONS`] for a new field,
//!   zero for the default fields (their auto-enter options are SCH-03);
//!   the header nodes `0E/FFF0/f` are not written;
//! - a calculation's formula `05` is caller-supplied raw items; stored
//!   results are not written into the records (CAL);
//! - the layout (LAY): a new field is not placed on `04/05`, a deleted one
//!   is not removed from it;
//! - retype only between the standard types text, number, date, time and
//!   timestamp (§4: container, calculation and summary are 🔸).

use std::collections::BTreeMap;
use std::fmt;

use crate::record::{MOD_COUNT_KEY, parse_field_key};
use crate::stream::{EncodeError, FileError, FullKey, Key};
use crate::tables::{
    self, Author, COUNT, ENTRIES, FB, HEADER, Items, Meta, NAME, NAME_INDEX, NameError,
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
const COMMENT: u8 = 0x03;
const FORMULA: u8 = 0x05;
const TYPE_INDEX: u8 = 0x06;
const DA: u8 = 0xDA;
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

    /// Bytes 2–23, opaque (SCH-03).
    pub fn options(&self) -> &[u8] {
        &self.0[2..24]
    }

    /// Bytes 24–25, big-endian.
    pub fn repetitions(&self) -> u16 {
        u16::from_be_bytes([self.0[24], self.0[25]])
    }

    /// `FieldType`'s words (§2.1): kind, type, index state, repetitions,
    /// for example `Standard Text Unindexed 1`. The index state lives in
    /// the options (SCH-03, not known), so the caller gives it.
    pub fn field_type(&self, indexed: bool) -> Option<String> {
        Some(format!(
            "{} {} {} {}",
            self.kind()?.word(),
            self.data_type()?.word(),
            if indexed { "Indexed" } else { "Unindexed" },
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
    pub meta: Meta,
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

fn base(table: &Key) -> Vec<Key> {
    vec![table.clone(), vec![FIELDS]]
}

fn read_fc(m: &Items, table: &Key) -> FieldCatalog {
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
            let formula = m
                .iter()
                .filter(|(k, _)| k.full.starts_with(&f))
                .map(|(k, v)| {
                    let rel = ItemKey {
                        full: k.full[f.len()..].to_vec(),
                        kind: k.kind,
                    };
                    (rel, v.clone())
                })
                .collect();
            let field = Field {
                id: e.id,
                name: e.name,
                definition: get(m, join(&at, &[&[DEFINITION]])).and_then(|v| Definition::parse(v)),
                comment: get_text(m, &join(&at, &[&[COMMENT]])),
                formula,
                uid: e.uid,
                da: get(m, join(&at, &[&[DA]])).cloned(),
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
    Ok(read_fc(&tables::items(file)?, &key))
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
    pub options: [u8; 22],
    pub comment: Option<String>,
    /// Items under `05`, keys relative to it (CAL; opaque).
    pub formula: BTreeMap<ItemKey, Vec<u8>>,
}

impl NewField {
    /// A plain standard field of type `ty`, 1 repetition.
    pub fn standard(ty: DataType) -> Self {
        Self {
            kind: Kind::Standard,
            data_type: ty,
            repetitions: 1,
            options: PLAIN_OPTIONS,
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

/// Writes the 5 default fields into the empty catalog of `table` (called
/// by [`tables::create_table`]). Definition bytes 2–23 are zero: their
/// auto-enter and indexing options are SCH-03 (chosen).
pub(crate) fn write_defaults(
    m: &mut Items,
    table: &Key,
    who: Author<'_>,
) -> Result<(), TableError> {
    for (id, name, ty, comment, da) in DEFAULT_FIELDS {
        let def = Definition::new(Kind::Standard, ty, 1, [0; 22]);
        let got = add_field(
            m,
            table,
            id,
            name,
            def,
            Some(comment),
            Some(da),
            &BTreeMap::new(),
            who,
        )?;
        debug_assert_eq!(got, id);
    }
    Ok(())
}

fn table_key(m: &Items, table: u32) -> Result<Key, FieldError> {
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
    let def = Definition::new(spec.kind, spec.data_type, spec.repetitions, spec.options);
    let id = add_field(
        &mut m,
        &t,
        FIRST_FIELD_ID,
        &name.name,
        def,
        spec.comment.as_deref(),
        None,
        &spec.formula,
        who,
    )?;
    commit(file, &before, &m, layout)?;
    Ok((id, name))
}

fn field(fc: &FieldCatalog, id: u32) -> Result<(&Field, Definition), FieldError> {
    let f = fc.fields.get(&id).ok_or(FieldError::NotFound(id))?;
    let def = f.definition.ok_or(FieldError::Unsupported(
        "field without a 26-byte definition",
    ))?;
    Ok((f, def))
}

/// Replaces the index entry `old` → `id` of index `ix` with `new`.
fn rekey(m: &mut Items, ix: &[Key], old: Key, new: Key, id: u32) -> Result<(), FieldError> {
    let idv = id_value(id).ok_or(TableError::NoId)?;
    let o = join(ix, &[&old]);
    if get(m, o.clone()) == Some(&idv) {
        remove_under(m, &o);
    }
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
        collation_key(&f.name).0,
        collation_key(&new.name).0,
        id,
    )?;
    rekey(
        &mut m,
        &join(&h, &[&[TYPE_INDEX]]),
        type_key(def.0[0], def.0[1], &f.name),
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
/// nothing. Chosen: no metadata is touched (§2.5 lists none).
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
        type_key(def.0[0], def.0[1], &f.name),
        type_key(new.0[0], new.0[1], &f.name),
        id,
    )?;
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// Deletes field `id` (§2.5, F4): its entry and its name, order and type
/// index entries; `04` − 1, `00` kept; the order index renumbered from 1;
/// the header metadata touched (chosen, as SCH-01). In every record of the
/// table, the field's values (every repetition) are removed and `FC` goes
/// up by one (F4: on all records, holding a value or not; absent counts as
/// 0).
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
    remove_under(&mut m, &join(&b, &[&[ENTRIES], &key]));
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
        let n = match m.get(&fck).map(Vec::as_slice) {
            Some(&[1, c]) => c.saturating_add(1),
            _ => 1,
        };
        m.insert(fck, vec![1, n]);
    }
    commit(file, &before, &m, layout)?;
    Ok(())
}
