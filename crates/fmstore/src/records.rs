//! REC-01 v1.3: record identifiers, the existence bitmap, creation order,
//! `FC`, create / duplicate / delete, and global values; and keeping the
//! field indexes (REC-03a, [`crate::index`]) in step.
//!
//! - A record is the node `t/05/r`, *r* = `Get ( RecordID )` as a key
//!   number ([`record_path`]). `t` key `00` holds the last id assigned
//!   ([`last_record_id`]); ids are never reused.
//! - `t` key `00`: a length byte, then the key number (§2.2.1: `01 7F`,
//!   `02 8000`, `03 C00000` …).
//! - `t/0D`: the set of existing records (§2.3, [`crate::postings::RecordSet`]):
//!   single-identifier entries (key = id, empty value) and pieces (key =
//!   a multiple of 32, 1 to 124 words), read as the union of all entries
//!   whatever their keys. Create and delete edit it in place by the
//!   spec's rules ([`crate::postings::add_id`] / [`crate::postings::remove_id`]):
//!   the last piece grows by a word, else a single entry; empty words
//!   trimmed, the key moving up; a piece of one record becomes a single
//!   entry. No record → the node with no entry (V27). [`record_bitmap`]
//!   gives the words from id 0.
//! - [`record_ids`]: the nodes of `t/05` in id order, which is the creation
//!   order and the unsorted order.
//! - `FC` = a length byte + `Get ( RecordModificationCount )` in the
//!   key-number form (v1.3, V30: `01 7F`, `02 80AC` = 300, no cap at 255),
//!   absent at 0. [`update_record`] is a commit and always adds 1, even
//!   for identical values (v1.1); entering and leaving a field without
//!   typing is no commit, so the caller just does not call it.
//!   [`duplicate_record`] copies `FC` (v1.1). [`crate::record::write_record`]
//!   stays a raw writer.
//! - Global values (REC-02): `t/08`, field key → text, repetition n under
//!   *f n* ([`read_global_rep`] / [`write_global_rep`] / [`clear_global`],
//!   [`read_globals`]); an empty value has no key. [`Browse`]: typing into
//!   a global does not open the record and is never pending.
//!   [`create_record`] and [`update_record`] refuse a
//!   value for a global field ([`RecordError::GlobalValue`]). The global
//!   flag (W4 `0001`) and the index language (W3) are SCH-03:
//!   [`FieldInfo::from_catalog`] reads them; [`create_record_with`] /
//!   [`update_record_with`] do so themselves, the explicit
//!   [`FieldInfo`] forms stay for tests.
//! - Auto-enter (SCH-03 §2.1–2.3): [`apply_auto_enter`], opted into
//!   through [`create_record_with`] / [`update_record_with`] /
//!   [`duplicate_record_with`].
//! - REC-06 serial numbers: the next value is the field's `0C`, the same
//!   value as the options' « No de départ » and `GetNextSerialValue`
//!   ([`next_serial_value`]); each assignment advances it by
//!   `SerialIncrement` ([`next_serial`]) and it never goes back (a revert
//!   or a delete gives no number back). A record being edited takes its
//!   numbers through [`assign_serials`]: on-creation serials when it is
//!   created or duplicated, on-commit serials when it is committed, `0C`
//!   written at once. *Set Next Serial Value* (v1.1 §2.2b) is
//!   [`set_next_serial_value`].
//! - Indexes (REC-03b §2.2: FileMaker Pro trusts W4 and the stored index,
//!   so an index is updated exactly or dropped, never left stale), by
//!   [`FieldInfo::langs`]. Policy of [`create_record`] / [`update_record`],
//!   for each field whose values change and that has an index on disk or
//!   W4 `8000` / `2000`:
//!   - [`Lang::Unicode`]: exact (every repetition): every value has a key;
//!   - a weighted language: exact when the index exists on disk and every
//!     new value has keys ([`crate::index::value_keys`] succeeds);
//!     otherwise, or always with [`WriteWith::drop_weighted`], the index
//!     is dropped: subtree `t/01/f` removed, W4 `8000` and `2000` cleared,
//!     every other bit kept. FileMaker Pro rebuilds it when a find needs
//!     it (REC-03b I3) or scans (I4);
//!   - no language (an [`crate::options::IndexLang::Other`] code, or a
//!     field `info` leaves out): dropped.
//!   - A flagged field with no index on disk (REC-03b I1) gets one rebuilt
//!     from the records when the rules above allow it, else its bits are
//!     cleared.
//!   - Number, date, time and timestamp fields (REC-04, whatever the
//!     language): always exact, one key per record, that of the value
//!     written last ([`crate::index::record_keys`]); an empty field puts
//!     the record under key `01`, so every write and every new record
//!     is listed even when the field does not change.
//!   - Text fields likewise (REC-05 v1.1): an empty value puts the record
//!     under the value index's key `01`; a new record joins it in every
//!     text index on disk, even when the field is not written.
//!   - [`delete_record`] / [`duplicate_record`] need no key: the record id
//!     is removed from, or the copy added next to its source in, every
//!     index of the table, whatever its language (chosen: exact without
//!     weights).
//!
//! The re-evaluation of stored calculations (CAL) is not done.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::fields::{
    FieldCatalog, Kind, SideKeys, drop_index, flagged_subs, read_fc, read_fields, set_next_serial,
};
use crate::index::{
    IndexError, Lang, Sub, bitmap_words, exists, field_node, index_of, indexed_fields, keep_subs,
    key_type, read_from, rebuild, record_keys, texts_or_empty, write_to,
};
use crate::options::{AutoValue, Options, next_serial};
use crate::postings::{
    RecordSet, add_id, grid_set, is_valid, read_table_set, remove_id, set_ids, write_table_set,
};
use crate::record::{
    MOD_COUNT_KEY, Record, field_key, record_from, record_of, respelled, write_record,
};
use crate::stream::{EncodeError, FileError, FullKey, Key};
use crate::tables::{
    TABLES, commit, get, get_text, id_value, items, join, key_number, marker, parse_id_value,
    parse_key_number, read_catalog, remove_under, set_text,
};
use crate::tree::{Item, ItemKey, ItemKind, lookup, scan_under};
use crate::update::{Layout, UpdateError};

/// The records' node under the table (`t/05`).
pub const RECORDS: u8 = 0x05;
/// The global values' node under the table (`t/08`).
pub const GLOBALS: u8 = 0x08;
/// The existence bitmap's node under the table (`t/0D`).
pub const BITMAP: u8 = 0x0D;
/// Key `00`: the counter under `t`, the bitmap under `t/0D`.
pub const KEY_00: u8 = 0x00;

/// What the record writer needs of a table's field options (SCH-03): the
/// global fields and the index languages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldInfo {
    /// Fields with global storage: records never hold their value.
    pub globals: BTreeSet<u16>,
    /// Index language per indexed field.
    pub langs: BTreeMap<u16, Lang>,
}

impl FieldInfo {
    /// From the definitions of table `table`: globals = W4 & `0001`;
    /// `langs` = W3 of the fields with an index ([`Options::indexed`]). 🔸 A language code
    /// SCH-03 does not name ([`crate::options::IndexLang::Other`]) is left
    /// out: the writer drops its index on a change (REC-03b).
    pub fn from_catalog(file: &[u8], table: u32) -> Result<Self, FileError> {
        Ok(Self::from_fields(&read_fields(file, table)?))
    }

    pub fn from_fields(fc: &FieldCatalog) -> Self {
        let mut info = Self::default();
        for (id, o) in fc.fields.iter().filter_map(|(&id, f)| {
            let o = f.definition?.options();
            Some((u16::try_from(id).ok()?, o))
        }) {
            if o.global() {
                info.globals.insert(id);
            }
            if let (true, Some(l)) = (o.indexed(), o.index_lang().lang()) {
                info.langs.insert(id, l);
            }
        }
        info
    }
}

/// When auto-enter runs (the lists `FF00` / `FF02`, SCH-03 §2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// A new record: creation and modification values, serial on
    /// creation, data.
    Create,
    /// A commit: modification values, serial on commit.
    Commit,
}

/// What auto-enter takes from the caller. Dates and times are given as
/// text in the file's locale (LOC): nothing is formatted here.
#[derive(Debug, Clone, Copy)]
pub struct AutoContext<'a> {
    /// *Nom*: the user name.
    pub user: &'a str,
    pub account: &'a str,
    pub date: &'a str,
    pub time: &'a str,
    pub timestamp: &'a str,
}

/// One field's auto-enter options, as [`apply_auto_enter`] reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoField {
    pub id: u16,
    pub options: Options,
    /// `0C` is advanced in place when a serial is assigned.
    pub side: SideKeys,
}

impl AutoField {
    /// The standard, non-global fields of `fc` with an auto-enter option.
    pub fn of(fc: &FieldCatalog) -> Vec<Self> {
        fc.fields
            .values()
            .filter_map(|f| {
                let d = f.definition?;
                let o = d.options();
                (d.kind() == Some(Kind::Standard) && o.has_auto_enter() && !o.global()).then_some(
                    Self {
                        id: u16::try_from(f.id).ok()?,
                        options: o,
                        side: f.side.clone(),
                    },
                )
            })
            .collect()
    }
}

/// Applies the auto-enter options of `fields` to `rec` (repetition 1,
/// chosen) at `when`, as far as no calculation is needed:
/// - creation / modification value (W1): date, time, timestamp from
///   `ctx`, *Nom* = [`AutoContext::user`], account. A modification value
///   is set at both [`When::Create`] and [`When::Commit`] (`FF00` and
///   `FF02`, O06–O08), and always replaces the value;
/// - serial number (W5 `0002` at creation, `0200` at commit): `0C` is the
///   value, then `0C` advances by W9 ([`next_serial`]). 🔸 At commit, only
///   an empty field gets one (chosen: FileMaker Pro numbers a new record
///   at its first commit, never renumbers);
/// - data (W5 `0004`): `0D`.
///
/// At creation a value given by the caller is kept (as if typed after
/// the auto-enter), unless *non modifiables* (W5 `0100`) is set. Not done:
/// the calculated value (W5 `0008`, CAL-42), the last visited value (W5
/// `0010`, needs the browsing state: out of scope), and validation (W7,
/// CAL): the options are exposed, not evaluated.
pub fn apply_auto_enter(
    rec: &mut Record,
    fields: &mut [AutoField],
    when: When,
    ctx: &AutoContext<'_>,
) {
    for f in fields {
        let o = f.options;
        let has = rec
            .fields
            .get(&f.id)
            .and_then(|r| r.get(&1))
            .is_some_and(|t| !t.is_empty());
        let fill = !has || o.prohibit_modification();
        let mut value = None;
        if let Some(v) = o.auto_value()
            && (v.on_modification() || (when == When::Create && fill))
        {
            value = Some(
                match v {
                    AutoValue::CreationDate | AutoValue::ModificationDate => ctx.date,
                    AutoValue::CreationTime | AutoValue::ModificationTime => ctx.time,
                    AutoValue::CreationTimestamp | AutoValue::ModificationTimestamp => {
                        ctx.timestamp
                    }
                    AutoValue::CreationName | AutoValue::ModificationName => ctx.user,
                    AutoValue::CreationAccount | AutoValue::ModificationAccount => ctx.account,
                }
                .to_string(),
            );
        }
        let serial = match when {
            When::Create => o.serial_on_create() && fill,
            When::Commit => o.serial_on_commit() && !has,
        };
        if let (true, None, Some(s)) = (serial, &value, f.side.next_serial.clone()) {
            f.side.next_serial = Some(next_serial(&s, o.serial_increment()));
            value = Some(s);
        }
        if when == When::Create && o.auto_data() && fill && value.is_none() {
            value = f.side.data.clone();
        }
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            rec.fields.entry(f.id).or_default().insert(1, v);
        }
    }
}

/// REC-06 §2.1: the serial fields of `when` (on creation at
/// [`When::Create`], on commit at [`When::Commit`]) get their next value,
/// replacing any value `rec` holds (a duplicate's copy), and the next
/// value advances. An empty `0C` (v1.2, *Set Next Serial Value* `""`)
/// assigns nothing, and the next value becomes `SerialIncrement` of the
/// empty text, `1` (V01, V02). `fields` holds the next values
/// ([`SideKeys::next_serial`]); the caller stores them.
pub fn serials(rec: &mut Record, fields: &mut [AutoField], when: When) {
    for f in fields {
        let o = f.options;
        let on = match when {
            When::Create => o.serial_on_create(),
            When::Commit => o.serial_on_commit(),
        };
        if let (true, Some(s)) = (on, f.side.next_serial.clone()) {
            f.side.next_serial = Some(next_serial(&s, o.serial_increment()));
            if !s.is_empty() {
                rec.fields.entry(f.id).or_default().insert(1, s);
            }
        }
    }
}

/// Writes the `0C` of every field whose side keys changed from `before`.
fn save_serials(
    m: &mut Items,
    t: &Key,
    fields: &[AutoField],
    before: &[AutoField],
) -> Result<(), RecordError> {
    for (f, b) in fields.iter().zip(before) {
        if let (Some(s), true) = (&f.side.next_serial, f.side != b.side) {
            set_next_serial(m, t, u32::from(f.id), s)?;
        }
    }
    Ok(())
}

/// The serial fields of table `table`'s catalog, globals left out.
fn serial_fields(m: &Items, t: &Key) -> Vec<AutoField> {
    let mut fields = AutoField::of(&read_fc(m, t));
    fields.retain(|f| f.options.serial_on_create() || f.options.serial_on_commit());
    fields
}

/// REC-06 §2.1 for a record being edited, not yet written: its serial
/// fields of `when` get their next values in `rec` (replacing a copied
/// value), and the advanced next values are written to the file at once,
/// so a later revert gives none back. Call it with [`When::Create`] when
/// the record is created or duplicated, with [`When::Commit`] when it is
/// committed (then write it, e.g. [`create_record`] without auto-enter).
pub fn assign_serials(
    file: &mut Vec<u8>,
    table: u32,
    rec: &mut Record,
    when: When,
    layout: Layout,
) -> Result<(), RecordError> {
    let t = table_key(file, table)?;
    let before = items(file)?;
    let mut m = before.clone();
    let mut fields = serial_fields(&m, &t);
    let old = fields.clone();
    serials(rec, &mut fields, when);
    save_serials(&mut m, &t, &fields, &old)?;
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// `GetNextSerialValue` (REC-06 §2.3): the next serial value of `field`,
/// bare (a field of base table `table`, the context) or `occurrence::field`
/// through any occurrence of this file, names matched without case. Empty
/// for a field without serial numbering, an unknown field or occurrence.
/// It changes nothing.
pub fn next_serial_value(file: &[u8], table: u32, field: &str) -> Result<String, RecordError> {
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let (table, name) = match field.split_once("::") {
        Some((occ, name)) => {
            let occs = crate::occurrences::read_occurrences(file)?;
            match occs
                .values()
                .find(|o| same(&o.name, occ))
                .and_then(|o| o.def)
            {
                Some(d) if d.source == 0 => (d.table, name),
                _ => return Ok(String::new()),
            }
        }
        None => (table, field),
    };
    let fc = read_fields(file, table)?;
    let serial = |f: &&crate::fields::Field| {
        f.definition
            .is_some_and(|d| d.options().serial_on_create() || d.options().serial_on_commit())
    };
    Ok(fc
        .fields
        .values()
        .find(|f| same(&f.name, name))
        .filter(serial)
        .and_then(|f| f.side.next_serial.clone())
        .unwrap_or_default())
}

/// *Set Next Serial Value* (REC-06 v1.1 §2.2b, S01): sets field `field`'s
/// next value, `0C`, the same value as « No de départ ».
pub fn set_next_serial_value(
    file: &mut Vec<u8>,
    table: u32,
    field: u32,
    value: &str,
    layout: Layout,
) -> Result<(), RecordError> {
    let t = table_key(file, table)?;
    let before = items(file)?;
    if !read_fc(&before, &t).fields.contains_key(&field) {
        return Err(RecordError::NoField(field));
    }
    let mut m = before.clone();
    set_next_serial(&mut m, &t, field, value)?;
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// How [`create_record_with`] / [`update_record_with`] write.
#[derive(Debug, Clone, Copy, Default)]
pub struct WriteWith<'a> {
    /// `None`: [`FieldInfo::from_fields`] of the table's catalog.
    pub info: Option<&'a FieldInfo>,
    /// `Some`: apply auto-enter ([`apply_auto_enter`]) and store the
    /// advanced serials (`0C`).
    pub auto: Option<&'a AutoContext<'a>>,
    /// Drop every weighted-language index whose values change instead of
    /// updating it, even when every key is known (REC-03b §2.2 option 2,
    /// the safest mode). [`Lang::Unicode`] stays exact.
    pub drop_weighted: bool,
}

/// The field info and, if asked, auto-enter applied to `rec` with the new
/// serials written into `m`.
fn prepare(
    m: &mut Items,
    t: &Key,
    rec: &mut Record,
    how: WriteWith<'_>,
    whens: &[When],
) -> Result<FieldInfo, RecordError> {
    let fc = read_fc(m, t);
    let info = how
        .info
        .cloned()
        .unwrap_or_else(|| FieldInfo::from_fields(&fc));
    no_globals(rec, &info)?;
    if let Some(ctx) = how.auto {
        let mut fields = AutoField::of(&fc);
        fields.retain(|f| !info.globals.contains(&f.id));
        let before = fields.clone();
        for &w in whens {
            apply_auto_enter(rec, &mut fields, w, ctx);
        }
        save_serials(m, t, &fields, &before)?;
    }
    Ok(info)
}

/// Why a record operation failed. The file is unchanged, except after an
/// [`RecordError::Update`] (🔸 STO-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordError {
    /// No base table with this id.
    NoTable(u32),
    /// No record with this id.
    NotFound(u32),
    /// No field with this id.
    NoField(u32),
    /// The next id has no key number (🔸 SCH-01 §2.6).
    IdOverflow(u32),
    /// The caller marked this field global: records never hold its value.
    GlobalValue(u16),
    /// `FC` would pass the 3-byte key numbers (🔸 REC-01 §4).
    ModCountOverflow,
    /// The counter, bitmap or `FC` is stored in a form REC-01 does not give.
    BadValue(FullKey),
    File(FileError),
    Encode(EncodeError),
    Update(UpdateError),
    /// A value has no index key ([`crate::index::KeyError`]), or an index
    /// entry is not REC-03a's.
    Index(IndexError),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTable(t) => write!(f, "no table {t}"),
            Self::NotFound(r) => write!(f, "no record {r}"),
            Self::NoField(id) => write!(f, "no field {id}"),
            Self::IdOverflow(r) => write!(f, "record id {r} has no key number"),
            Self::GlobalValue(g) => write!(f, "field {g} is global"),
            Self::ModCountOverflow => f.write_str("modification count has no key number"),
            Self::BadValue(k) => write!(f, "unexpected value at {k:02X?}"),
            Self::File(e) => e.fmt(f),
            Self::Encode(e) => e.fmt(f),
            Self::Update(e) => e.fmt(f),
            Self::Index(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for RecordError {}

impl From<FileError> for RecordError {
    fn from(e: FileError) -> Self {
        Self::File(e)
    }
}

impl From<EncodeError> for RecordError {
    fn from(e: EncodeError) -> Self {
        Self::Encode(e)
    }
}

impl From<IndexError> for RecordError {
    fn from(e: IndexError) -> Self {
        Self::Index(e)
    }
}

impl From<UpdateError> for RecordError {
    fn from(e: UpdateError) -> Self {
        Self::Update(e)
    }
}

type Items = std::collections::BTreeMap<ItemKey, Vec<u8>>;

fn table_key(file: &[u8], table: u32) -> Result<Key, RecordError> {
    let known = read_catalog(file, &TABLES)?.entries.contains_key(&table);
    match (known, key_number(table)) {
        (true, Some(k)) => Ok(k),
        _ => Err(RecordError::NoTable(table)),
    }
}

/// `t/05/r` for table `table` and record `id`.
pub fn record_path(table: u32, id: u32) -> Option<FullKey> {
    Some(vec![key_number(table)?, vec![RECORDS], key_number(id)?])
}

fn counter(m: &Items, t: &Key) -> Result<u32, RecordError> {
    let k = join(std::slice::from_ref(t), &[&[KEY_00]]);
    match get(m, k.clone()) {
        None => Ok(0),
        Some(v) => parse_id_value(v).ok_or(RecordError::BadValue(k)),
    }
}

/// The entries of `t/0D` (REC-01 v1.2 §2.3).
fn entries(m: &Items, t: &Key) -> Result<RecordSet, RecordError> {
    let node = join(std::slice::from_ref(t), &[&[BITMAP]]);
    read_table_set(m, &node).ok_or(RecordError::BadValue(node))
}

/// The record set of `t/0D`, the union of its entries.
fn existing(m: &Items, t: &Key) -> Result<BTreeSet<u32>, RecordError> {
    Ok(set_ids(&entries(m, t)?))
}

/// Adds (`on`) or removes `id` in `t/0D` by REC-01 v1.2 §2.3's rules
/// ([`add_id`], [`remove_id`]); entries that break its invariants are
/// first laid out afresh ([`grid_set`]).
fn set_bit(m: &mut Items, t: &Key, id: u32, on: bool) -> Result<(), RecordError> {
    let mut s = entries(m, t)?;
    if !is_valid(&s) {
        s = grid_set(&set_ids(&s));
    }
    if on {
        add_id(&mut s, id);
    } else {
        remove_id(&mut s, id);
    }
    write_table_set(m, &join(std::slice::from_ref(t), &[&[BITMAP]]), &s);
    Ok(())
}

fn ids(m: &Items, t: &Key) -> Vec<u32> {
    let pre = join(std::slice::from_ref(t), &[&[RECORDS]]);
    let set: BTreeSet<u32> = m
        .keys()
        .filter(|k| k.full.len() > pre.len() && k.full.starts_with(&pre))
        .filter_map(|k| parse_key_number(&k.full[pre.len()]))
        .collect();
    set.into_iter().collect()
}

/// The last record id assigned (`t` key `00`), 0 when absent.
pub fn last_record_id(file: &[u8], table: u32) -> Result<u32, RecordError> {
    let t = table_key(file, table)?;
    counter(&items(file)?, &t)
}

/// Raises the last record id assigned to `id`, never lowers it (§2.2.1):
/// the ids of records created and deleted without being written. One with
/// no key number (a damaged file's) is none a record can have.
pub fn raise_last_id(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    layout: Layout,
) -> Result<(), RecordError> {
    let t = key_number(table).ok_or(RecordError::NoTable(table))?;
    let was = lookup(file, std::slice::from_ref(&t), &[KEY_00])?;
    if was.and_then(|v| parse_id_value(&v)).unwrap_or(0) < id {
        let Some(v) = id_value(id) else { return Ok(()) };
        let change = [(ItemKey::value(vec![t, vec![KEY_00]]), Some(v))];
        crate::update::commit(file, &change.into(), layout)?;
    }
    Ok(())
}

/// The existence bitmap (`t/0D`) as 32-bit words from id 0 up to the word
/// of the last record, empty when there is none, whatever chunks hold it
/// on disk. [`crate::index::bitmap_ids`] gives the ids.
pub fn record_bitmap(file: &[u8], table: u32) -> Result<Vec<u32>, RecordError> {
    let t = table_key(file, table)?;
    Ok(bitmap_words(0, &existing(&items(file)?, &t)?)
        .as_chunks::<4>()
        .0
        .iter()
        .map(|w| u32::from_be_bytes(*w))
        .collect())
}

/// The ids of the existing records, from the nodes of `t/05`, in id order
/// (creation order, the unsorted order, §2.2).
pub fn record_ids(file: &[u8], table: u32) -> Result<Vec<u32>, RecordError> {
    let t = table_key(file, table)?;
    Ok(ids(&items(file)?, &t))
}

/// Every record of `table` by id (§2.7 "Reader"): the nodes of `t/05`
/// ([`scan_records`], [`group_records`]) whose key is a key number.
pub fn read_records(file: &[u8], table: u32) -> Result<BTreeMap<u32, Record>, RecordError> {
    Ok(group_records(scan_records(file, table)?)
        .into_iter()
        .filter_map(|(k, rec)| Some((parse_key_number(&k)?, rec)))
        .collect())
}

/// The items under `t/05`, in key order, read from the leaves that hold
/// them only ([`scan_under`]).
pub fn scan_records(file: &[u8], table: u32) -> Result<Vec<Item>, RecordError> {
    let t = key_number(table).ok_or(RecordError::NoTable(table))?;
    let recs = join(std::slice::from_ref(&t), &[&[RECORDS]]);
    Ok(scan_under(file, &recs)?)
}

/// The record nodes among `items` (those under `t/05`, in key order), in
/// key order, which is the creation order: each node's key *r* as stored
/// and the record read as [`crate::record::read_record`] does.
pub fn group_records(items: Vec<Item>) -> Vec<(Key, Record)> {
    // Each record key with its values (key relative to the record).
    type Raw = Vec<(FullKey, Vec<u8>)>;
    let mut out: Vec<(Key, Raw)> = Vec::new();
    for (k, v) in items {
        let mut full = k.full;
        let Some(r) = full.get(2) else { continue };
        if out.last().is_none_or(|(x, _)| x != r) {
            out.push((r.clone(), Vec::new()));
        }
        if k.kind == ItemKind::Value
            && full.len() > 3
            && let Some((_, raw)) = out.last_mut()
        {
            raw.push((full.split_off(3), v));
        }
    }
    out.into_iter()
        .map(|(r, raw)| (r, record_from(raw)))
        .collect()
}

/// Record `id` of `table` (`t/05/id`), `None` when it has no node; reads
/// only the leaves that hold it.
pub fn read_record_of(file: &[u8], table: u32, id: u32) -> Result<Option<Record>, RecordError> {
    let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
    let m: Items = scan_under(file, &path)?.into_iter().collect();
    Ok((!m.is_empty()).then(|| record_of(&m, &path)))
}

/// [`read_record_of`] for each of `ids`, the leaves read once for the
/// batch ([`crate::tree::scan_under_each`]).
pub fn read_records_of(
    file: &[u8],
    table: u32,
    ids: &[u32],
) -> Result<Vec<Option<Record>>, RecordError> {
    let paths = ids
        .iter()
        .map(|&id| record_path(table, id).ok_or(RecordError::NotFound(id)))
        .collect::<Result<Vec<_>, _>>()?;
    let found = crate::tree::scan_under_each(file, &paths)?;
    Ok(paths
        .iter()
        .zip(found)
        .map(|(path, items)| {
            let m: Items = items.into_iter().collect();
            (!m.is_empty()).then(|| record_of(&m, path))
        })
        .collect())
}

/// `Get ( RecordModificationCount )`: the key number in `FC` after its
/// length byte (v1.3: `02 80AC` = 300), 0 when absent.
pub fn mod_count(rec: &Record) -> Result<u32, RecordError> {
    match rec.other.get(&vec![vec![MOD_COUNT_KEY]]) {
        None => Ok(0),
        Some(v) => parse_id_value(v).ok_or(RecordError::BadValue(vec![vec![MOD_COUNT_KEY]])),
    }
}

fn no_globals(rec: &Record, info: &FieldInfo) -> Result<(), RecordError> {
    match rec.fields.keys().find(|f| info.globals.contains(f)) {
        Some(&g) => Err(RecordError::GlobalValue(g)),
        None => Ok(()),
    }
}

/// Takes the next id (counter + 1), sets the counter and the bit, and adds
/// the node marker of `t/05/new` (and of `t/05`). Returns the id and path.
fn next_id(m: &mut Items, t: &Key) -> Result<(u32, FullKey), RecordError> {
    let id = counter(m, t)? + 1;
    let tp = std::slice::from_ref(t);
    let idv = id_value(id).ok_or(RecordError::IdOverflow(id))?;
    m.insert(ItemKey::value(join(tp, &[&[KEY_00]])), idv);
    set_bit(m, t, id, true)?;
    let recs = join(tp, &[&[RECORDS]]);
    marker(m, &recs);
    let key = key_number(id).ok_or(RecordError::IdOverflow(id))?;
    let path = join(&recs, &[&key]);
    marker(m, &path);
    Ok((id, path))
}

/// REC-03b §2.2 for record `id`, whose values go from `old` to `new`: for
/// every field whose values change and that has an index on disk or W4
/// index bits, the index is updated exactly (the record's old keys
/// removed, its new ones added) or dropped ([`drop_index`]):
/// - [`Lang::Unicode`]: exact; a value without a key is refused;
/// - a weighted language: exact when every new value has keys and
///   `drop_weighted` is off and the index exists; otherwise dropped;
/// - no language in `info` (an `Other` code, or left out): dropped.
fn reindex(
    m: &mut Items,
    t: &Key,
    id: u32,
    old: &Record,
    new: &Record,
    info: &FieldInfo,
    drop_weighted: bool,
) -> Result<(), RecordError> {
    let none = BTreeMap::new();
    let changed: BTreeSet<u16> = old
        .fields
        .keys()
        .chain(new.fields.keys())
        .copied()
        .filter(|f| old.fields.get(f).unwrap_or(&none) != new.fields.get(f).unwrap_or(&none))
        .collect();
    // REC-04 fields and text indexes (on disk or flagged) are visited
    // even when unchanged: a new record joins the empty set `01`
    // (REC-05 v1.1).
    let mut visit: BTreeSet<u16> = read_fc(m, t)
        .fields
        .keys()
        .filter_map(|&f| u16::try_from(f).ok())
        .filter(|&f| key_type(m, t, f).is_some() || !flagged_subs(m, t, u32::from(f)).is_empty())
        .collect();
    visit.extend(indexed_fields(m, t));
    let el = crate::locale_data::elements_of(m);
    for f in changed.union(&visit).copied() {
        let node = field_node(t, f)?;
        let on_disk = exists(m, &node);
        let subs = flagged_subs(m, t, u32::from(f));
        if !on_disk && subs.is_empty() {
            continue;
        }
        if let Some(ty) = key_type(m, t, f) {
            let mut idx = if on_disk {
                read_from(m, &node)?
            } else {
                rebuild(m, t, f, Lang::Unicode)?
            };
            let held = idx.values().any(|s| s.contains(&id));
            if changed.contains(&f) || !held {
                idx.values_mut().for_each(|s| {
                    s.remove(&id);
                });
                for k in record_keys(old.fields.get(&f), new.fields.get(&f), ty, el) {
                    idx.entry((Sub::Whole, k)).or_default().insert(id);
                }
            }
            write_to(m, &node, &idx, true);
            continue;
        }
        // An unchanged text field: only a record its value index does not
        // list yet (a new one, the value empty) is added.
        if !changed.contains(&f) {
            let whole = subs.is_empty() || subs.contains(&Sub::Whole);
            if !whole || on_disk && read_from(m, &node)?.values().any(|s| s.contains(&id)) {
                continue;
            }
        }
        let texts = texts_or_empty(new.fields.get(&f));
        let pairs = || texts.iter().map(|&s| (id, s));
        let lang = info.langs.get(&f).copied();
        let keys = match lang {
            Some(Lang::Unicode) => Some(index_of(pairs(), Lang::Unicode)?),
            Some(l) if !drop_weighted => index_of(pairs(), l).ok(),
            _ => None,
        };
        // The index as it stands, or rebuilt from the other records when
        // the definition flags one that is not on disk (REC-03b I1).
        let base = match (keys.is_some(), on_disk, lang) {
            (true, true, _) => Some(read_from(m, &node)?),
            (true, false, Some(l)) => rebuild(m, t, f, l).ok(),
            _ => None,
        };
        let (Some(mut keys), Some(mut idx)) = (keys, base) else {
            drop_index(m, t, u32::from(f))?;
            continue;
        };
        // Only the sub-indexes W4 flags are kept up (all if none is).
        keep_subs(&mut keys, &subs);
        keep_subs(&mut idx, &subs);
        idx.values_mut().for_each(|s| {
            s.remove(&id);
        });
        for (k, ids) in keys {
            idx.entry(k).or_default().extend(ids);
        }
        write_to(m, &node, &idx, false);
    }
    Ok(())
}

/// In every index of table `t`: removes `id` (`copy` = `None`), or adds
/// `copy` to every set that holds `id`.
fn reindex_all(m: &mut Items, t: &Key, id: u32, copy: Option<u32>) -> Result<(), RecordError> {
    for f in indexed_fields(m, t) {
        let node = field_node(t, f)?;
        let keyed = key_type(m, t, f).is_some();
        let mut idx = read_from(m, &node)?;
        for s in idx.values_mut() {
            match copy {
                None => {
                    s.remove(&id);
                }
                Some(c) if s.contains(&id) => {
                    s.insert(c);
                }
                Some(_) => {}
            }
        }
        write_to(m, &node, &idx, keyed);
    }
    Ok(())
}

/// Creates a record in `table` (§2.6, §2.7): id = counter + 1, the counter
/// and the bit updated, the node written with `rec`'s values. `FC` in
/// `rec` is dropped: a new record has none (V05). A value for a global
/// field is refused; the Unicode indexes are updated (module doc).
/// Returns the new id. The explicit form of [`create_record_with`].
pub fn create_record(
    file: &mut Vec<u8>,
    table: u32,
    rec: &Record,
    info: &FieldInfo,
    layout: Layout,
) -> Result<u32, RecordError> {
    let how = WriteWith {
        info: Some(info),
        auto: None,
        drop_weighted: false,
    };
    create_record_with(file, table, rec, how, layout)
}

/// [`create_record`], with the field info from the catalog unless
/// `how.info` gives it, and auto-enter at [`When::Create`] then
/// [`When::Commit`] when `how.auto` is set.
pub fn create_record_with(
    file: &mut Vec<u8>,
    table: u32,
    rec: &Record,
    how: WriteWith<'_>,
    layout: Layout,
) -> Result<u32, RecordError> {
    let t = table_key(file, table)?;
    let before = items(file)?;
    let mut m = before.clone();
    let mut rec = rec.clone();
    let info = prepare(&mut m, &t, &mut rec, how, &[When::Create, When::Commit])?;
    let (id, path) = next_id(&mut m, &t)?;
    rec.other.remove(&vec![vec![MOD_COUNT_KEY]]);
    reindex(
        &mut m,
        &t,
        id,
        &Record::default(),
        &rec,
        &info,
        how.drop_weighted,
    )?;
    commit(file, &before, &m, layout)?;
    write_record(file, &path, &rec, layout)?;
    Ok(id)
}

/// Duplicates record `src` (§2.6): a new id as [`create_record`], and a
/// copy of every item under `t/05/src`, `FC` included (v1.1), and the
/// copy listed next to its source in every index. Stored
/// calculations keep their stored text: re-evaluating them (V06: `rid`
/// becomes 15) is CAL, not done here. Returns the new id.
pub fn duplicate_record(
    file: &mut Vec<u8>,
    table: u32,
    src: u32,
    layout: Layout,
) -> Result<u32, RecordError> {
    duplicate_record_with(file, table, src, WriteWith::default(), layout)
}

/// [`duplicate_record`], then, when `how.auto` is set, the duplicate's
/// commit with its serial numbers (REC-06 §2.1): the fields serialised on
/// creation get new values, not the original's, and those serialised on
/// commit replace their copied value with a new one; `0C` advances for
/// each. The other values are left as copied: the calculations that replace
/// them (SCH-03 v1.5 §2.9) need the evaluator, as in `engine`. For a duplicate still being edited, see
/// [`assign_serials`].
pub fn duplicate_record_with(
    file: &mut Vec<u8>,
    table: u32,
    src: u32,
    how: WriteWith<'_>,
    layout: Layout,
) -> Result<u32, RecordError> {
    let t = table_key(file, table)?;
    let from = record_path(table, src).ok_or(RecordError::NotFound(src))?;
    let before = items(file)?;
    let copy = children(&before, &from);
    if !before.contains_key(&ItemKey::marker(from.clone())) && copy.is_empty() {
        return Err(RecordError::NotFound(src));
    }
    let mut m = before.clone();
    let (id, path) = next_id(&mut m, &t)?;
    reindex_all(&mut m, &t, src, Some(id))?;
    put_children(&mut m, &path, copy);
    let mut renumbered = None;
    if how.auto.is_some() {
        let old = record_of(&m, &path);
        let mut new = old.clone();
        let mut fields = serial_fields(&m, &t);
        let before_fields = fields.clone();
        serials(&mut new, &mut fields, When::Create);
        serials(&mut new, &mut fields, When::Commit);
        save_serials(&mut m, &t, &fields, &before_fields)?;
        let info = match how.info {
            Some(i) => i.clone(),
            None => FieldInfo::from_fields(&read_fc(&m, &t)),
        };
        reindex(&mut m, &t, id, &old, &new, &info, how.drop_weighted)?;
        renumbered = Some(new);
    }
    commit(file, &before, &m, layout)?;
    if let Some(new) = renumbered {
        write_record(file, &path, &new, layout)?;
    }
    Ok(id)
}

/// Deletes record `id` (§2.6): the node and everything under it, its bit,
/// and its entries in every index. The counter is unchanged.
pub fn delete_record(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    layout: Layout,
) -> Result<(), RecordError> {
    let t = table_key(file, table)?;
    let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
    let before = items(file)?;
    if !before.keys().any(|k| k.full.starts_with(&path)) {
        return Err(RecordError::NotFound(id));
    }
    let mut m = before.clone();
    remove_under(&mut m, &path);
    set_bit(&mut m, &t, id, false)?;
    reindex_all(&mut m, &t, id, None)?;
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// Puts record `id` back exactly as `rec` (its `FC` included), whether it
/// exists or was deleted: the bit, the node and the indexes follow; the
/// counter is unchanged. What a reverted transaction (REC-07 §2.3) does
/// for a changed or deleted record.
pub fn restore_record(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    rec: &Record,
    layout: Layout,
) -> Result<(), RecordError> {
    let t = table_key(file, table)?;
    let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
    let before = items(file)?;
    let mut m = before.clone();
    let old = record_of(&before, &path);
    set_bit(&mut m, &t, id, true)?;
    marker(&mut m, &join(std::slice::from_ref(&t), &[&[RECORDS]]));
    marker(&mut m, &path);
    let info = FieldInfo::from_fields(&read_fc(&m, &t));
    reindex(&mut m, &t, id, &old, rec, &info, false)?;
    commit(file, &before, &m, layout)?;
    write_record(file, &path, rec, layout)?;
    Ok(())
}

/// Commits `rec` over record `id` through [`write_record`]: `FC` = stored
/// count + 1 (absent counts as 0), even when the values are the same
/// (v1.1: replacing a text with the same text and committing counts).
/// `rec`'s own `FC` is ignored. A value for a global field is refused; the
/// Unicode indexes are updated (module doc). The explicit form of
/// [`update_record_with`].
pub fn update_record(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    rec: &Record,
    info: &FieldInfo,
    layout: Layout,
) -> Result<(), RecordError> {
    let how = WriteWith {
        info: Some(info),
        auto: None,
        drop_weighted: false,
    };
    update_record_with(file, table, id, rec, how, layout)
}

/// [`update_record`], with the field info from the catalog unless
/// `how.info` gives it, and auto-enter at [`When::Commit`] when
/// `how.auto` is set.
pub fn update_record_with(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    rec: &Record,
    how: WriteWith<'_>,
    layout: Layout,
) -> Result<(), RecordError> {
    let t = table_key(file, table)?;
    let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
    let before = items(file)?;
    if !ids(&before, &t).contains(&id) {
        return Err(RecordError::NotFound(id));
    }
    let mut m = before.clone();
    let mut new = rec.clone();
    let info = prepare(&mut m, &t, &mut new, how, &[When::Commit])?;
    let old = record_of(&before, &path);
    let count = mod_count(&old)?;
    new.fields.retain(|_, reps| {
        reps.retain(|_, t| !t.is_empty());
        !reps.is_empty()
    });
    let next = id_value(count + 1).ok_or(RecordError::ModCountOverflow)?;
    new.other.insert(vec![vec![MOD_COUNT_KEY]], next);
    reindex(&mut m, &t, id, &old, &new, &info, how.drop_weighted)?;
    commit(file, &before, &m, layout)?;
    write_record(file, &path, &new, layout)?;
    Ok(())
}

/// The value of global field `field` (`t/08`, key = the field key), if
/// any: repetition 1 of [`read_global_rep`].
pub fn read_global(file: &[u8], table: u32, field: u16) -> Result<Option<String>, RecordError> {
    read_global_rep(file, table, field, 1)
}

/// Repetition `rep` of global field `field` (REC-02 §2.1): `t/08` key
/// *f* (rep 1) or *f n* (the STO-04 record keys). A missing key is empty.
pub fn read_global_rep(
    file: &[u8],
    table: u32,
    field: u16,
    rep: u16,
) -> Result<Option<String>, RecordError> {
    let node = [table_key(file, table)?, vec![GLOBALS]];
    let mut m = crate::tables::items_under(file, &node)?;
    respell(&mut m, &node);
    Ok(get_text(&m, &join(&node, &[&field_key(field, rep)?])))
}

/// Every global value of table `table`, read from `t/08` as a record
/// (field → repetition → text, never empty).
pub fn read_globals(file: &[u8], table: u32) -> Result<Record, RecordError> {
    let t = table_key(file, table)?;
    let at = [t, vec![GLOBALS]];
    // Only the leaves of `t/08`: a large file's records are not read.
    Ok(record_of(&crate::tables::items_under(file, &at)?, &at))
}

/// Sets global field `field` (repetition 1); an empty text clears it.
pub fn write_global(
    file: &mut Vec<u8>,
    table: u32,
    field: u16,
    text: &str,
    layout: Layout,
) -> Result<(), RecordError> {
    write_global_rep(file, table, field, 1, text, layout)
}

/// Sets repetition `rep` of global field `field` in `t/08` at once
/// (REC-02 §4): no record is opened, locked or touched. An empty text
/// removes that repetition's key only (§2.1: clearing repetition 2 of
/// `gR` removed `15 02`; `15` and `15 03` stayed). A long text is stored
/// as a node, as in STO-04; a date is its typed text, as in a record.
pub fn write_global_rep(
    file: &mut Vec<u8>,
    table: u32,
    field: u16,
    rep: u16,
    text: &str,
    layout: Layout,
) -> Result<(), RecordError> {
    let value = GlobalValue {
        field,
        rep,
        text,
        styled: None,
    };
    write_global_values(file, table, &[value], layout)
}

/// One repetition [`write_global_values`] sets.
#[derive(Debug, Clone, Copy)]
pub struct GlobalValue<'a> {
    pub field: u16,
    pub rep: u16,
    /// Empty: the repetition is cleared.
    pub text: &'a str,
    /// APP-11: its style runs, written when they are made for `text`.
    pub styled: Option<&'a crate::styled::Styled>,
}

/// [`write_global_rep`] and [`write_global_styled`] for many repetitions in
/// one commit. The table's global values in the old spelling
/// ([`crate::record::current_key`]) are respelled with it.
pub fn write_global_values(
    file: &mut Vec<u8>,
    table: u32,
    values: &[GlobalValue<'_>],
    layout: Layout,
) -> Result<(), RecordError> {
    let node = [table_key(file, table)?, vec![GLOBALS]];
    let before = crate::tables::items_under(file, &node)?;
    let mut m = before.clone();
    respell(&mut m, &node);
    marker(&mut m, &node);
    for v in values {
        let at = join(&node, &[&field_key(v.field, v.rep)?]);
        let runs = v.styled.filter(|s| s.text == v.text && !s.is_plain());
        match runs.filter(|_| !v.text.is_empty()) {
            Some(s) => {
                remove_under(&mut m, &at);
                m.extend(s.items(&at)?);
            }
            None => set_text(&mut m, &at, v.text)?,
        }
    }
    commit(file, &before, &m, layout)?;
    Ok(())
}

type Child = (FullKey, (ItemKind, Vec<u8>));

/// The items strictly under `path`, their keys relative to it.
fn children(m: &Items, path: &[Key]) -> Vec<Child> {
    crate::tables::under(m, path)
        .filter(|(k, _)| k.full.len() > path.len())
        .map(|(k, v)| (k.full[path.len()..].to_vec(), (k.kind, v.clone())))
        .collect()
}

/// Puts [`children`] under `path`, their keys in FileMaker's spelling.
fn put_children(m: &mut Items, path: &[Key], items: Vec<Child>) {
    for (k, (kind, v)) in respelled(items, |(kind, _)| *kind == ItemKind::Value) {
        let full = path.iter().cloned().chain(k).collect();
        m.insert(ItemKey { full, kind }, v);
    }
}

/// The values under `path` (a record, or `t/08`) in FileMaker's spelling.
fn respell(m: &mut Items, path: &[Key]) {
    let items = children(m, path);
    for (k, (kind, _)) in &items {
        let full = path.iter().chain(k).cloned().collect();
        m.remove(&ItemKey { full, kind: *kind });
    }
    put_children(m, path, items);
}

/// [`write_global_rep`] with style runs (APP-11 §2.3): the value as a
/// styled node, or plain when `styled` has no attribute.
pub fn write_global_styled(
    file: &mut Vec<u8>,
    table: u32,
    field: u16,
    rep: u16,
    styled: &crate::styled::Styled,
    layout: Layout,
) -> Result<(), RecordError> {
    let value = GlobalValue {
        field,
        rep,
        text: &styled.text,
        styled: Some(styled),
    };
    write_global_values(file, table, &[value], layout)
}

/// Clears repetition `rep` of global field `field`: its key goes.
pub fn clear_global(
    file: &mut Vec<u8>,
    table: u32,
    field: u16,
    rep: u16,
    layout: Layout,
) -> Result<(), RecordError> {
    write_global_rep(file, table, field, rep, "", layout)
}

/// A record shown in browse mode and what typing does to it (REC-02
/// §2.2). `Get ( RecordOpenState )` is [`Browse::open_state`].
///
/// - Typing into a **global** writes `t/08` at once
///   ([`write_global_rep`]): the record is not opened, every record sees
///   the value at once, and it is never pending, so a revert leaves it.
/// - Typing into any other field keeps the value pending and opens the
///   record (state 2; a new record is 1 from its creation).
/// - Relationships see a typed global only once the field is exited
///   (v1.1 §2.2, H04–H07): until [`Browse::field_exit`] (or a commit,
///   a revert, or typing into another field), [`Browse::relation_view`]
///   puts the value from before the typing back.
/// - The file is the store: a global value is on disk as soon as it is
///   typed, so closing and reopening a local file keeps it (§2.3), and a
///   global set by a script is in `t/08` too (v1.1).
///   🔸 Hosted files (one value per session) are not modelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browse {
    pub table: u32,
    pub id: u32,
    /// 0 closed, 1 new, 2 modified.
    state: u8,
    /// Typed, uncommitted values: field → repetition → text.
    pending: BTreeMap<u16, BTreeMap<u16, String>>,
    /// The global field the cursor is in, and its repetition 1 from before
    /// the typing: what relationships still use.
    in_global: Option<(u16, String)>,
}

impl Browse {
    /// Goes to existing record `id`: nothing open.
    pub fn go(table: u32, id: u32) -> Self {
        Self {
            table,
            id,
            state: 0,
            pending: BTreeMap::new(),
            in_global: None,
        }
    }

    /// A record just made by [`create_record`]: open as new (state 1).
    pub fn created(table: u32, id: u32) -> Self {
        Self {
            state: 1,
            ..Self::go(table, id)
        }
    }

    /// `Get ( RecordOpenState )`: 0 closed, 1 new, 2 modified.
    pub fn open_state(&self) -> u8 {
        self.state
    }

    /// *Ouvrir enreg./requête* (SCR-14 W05): a closed record opens as
    /// existing (state 2); an open one stays as it is.
    pub fn open(&mut self) {
        if self.state == 0 {
            self.state = 2;
        }
    }

    /// Whether *Rétablir l'enregistrement…* is available (G21: greyed
    /// after typing into globals only).
    pub fn can_revert(&self) -> bool {
        self.state != 0
    }

    /// Typing `text` into repetition `rep` of `field`: a global goes to
    /// `t/08` at once ("" clears it), anything else is pending and opens
    /// the record.
    pub fn type_value(
        &mut self,
        file: &mut Vec<u8>,
        info: &FieldInfo,
        field: u16,
        rep: u16,
        text: &str,
        layout: Layout,
    ) -> Result<(), RecordError> {
        if info.globals.contains(&field) {
            if self.in_global.as_ref().is_none_or(|g| g.0 != field) {
                let old = read_global(file, self.table, field)?.unwrap_or_default();
                self.in_global = Some((field, old));
            }
            return write_global_rep(file, self.table, field, rep, text, layout);
        }
        self.in_global = None;
        self.pending
            .entry(field)
            .or_default()
            .insert(rep, text.to_string());
        if self.state == 0 {
            self.state = 2;
        }
        Ok(())
    }

    /// The record as it reads now: the stored values, the pending ones
    /// over them.
    pub fn record(&self, file: &[u8]) -> Result<Record, RecordError> {
        let path = record_path(self.table, self.id).ok_or(RecordError::NotFound(self.id))?;
        let mut rec = record_of(&items(file)?, &path);
        for (&f, reps) in &self.pending {
            let e = rec.fields.entry(f).or_default();
            for (&r, t) in reps {
                e.insert(r, t.clone());
            }
        }
        Ok(rec)
    }

    /// Leaving the field (a click outside it): relationships now use a
    /// global typed into it (H07). The record stays open.
    pub fn field_exit(&mut self) {
        self.in_global = None;
    }

    /// `data` (the table's [`crate::relations::TableData`]) as
    /// relationships see it from this window: a global still being typed
    /// into keeps its old value.
    pub fn relation_view(&self, data: &mut crate::relations::TableData) {
        if let Some((f, old)) = &self.in_global {
            data.globals.insert(*f, old.clone());
        }
    }

    /// Drops the pending values (never a global's), leaves the field and
    /// closes the record.
    /// 🔸 Reverting a new record deletes it in FileMaker: not modelled.
    pub fn revert(&mut self) {
        self.field_exit();
        self.pending.clear();
        self.state = 0;
    }

    /// Commits the pending values through [`update_record_with`] (`FC` + 1)
    /// when there are any, then closes the record. A new record committed
    /// with nothing pending stays as created (no `FC`, REC-01).
    pub fn commit(&mut self, file: &mut Vec<u8>, layout: Layout) -> Result<(), RecordError> {
        if !self.pending.is_empty() {
            let rec = self.record(file)?;
            update_record_with(
                file,
                self.table,
                self.id,
                &rec,
                WriteWith::default(),
                layout,
            )?;
        }
        self.revert();
        Ok(())
    }
}
