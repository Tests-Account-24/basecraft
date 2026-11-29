//! REC-01 v1.1: record identifiers, the existence bitmap, creation order,
//! `FC`, create / duplicate / delete, and global values; and keeping the
//! field indexes (REC-03a, [`crate::index`]) in step.
//!
//! - A record is the node `t/05/r`, *r* = `Get ( RecordID )` as a key
//!   number ([`record_path`]). `t` key `00` holds the last id assigned
//!   ([`last_record_id`]); ids are never reused.
//! - `t/0D` key `00`: one value of 4-byte big-endian words, word *j*
//!   bit *i* set when record 32 *j* + *i* exists ([`record_bitmap`]); it
//!   grows by a word when an id enters a new one. 🔸 Whether trailing zero
//!   words are dropped after deletions was not observed; chosen: the value
//!   never shrinks.
//! - [`record_ids`]: the nodes of `t/05` in id order, which is the creation
//!   order and the unsorted order.
//! - `FC` = `01` + `Get ( RecordModificationCount )` (1 byte, SCH-01 §2.4),
//!   absent at 0. [`update_record`] is a commit and always adds 1, even
//!   for identical values (v1.1); entering and leaving a field without
//!   typing is no commit, so the caller just does not call it.
//!   [`duplicate_record`] copies `FC` (v1.1). [`crate::record::write_record`]
//!   stays a raw writer.
//! - Global values: `t/08`, field key → text ([`read_global`] /
//!   [`write_global`]). [`create_record`] and [`update_record`] refuse a
//!   value for a global field ([`RecordError::GlobalValue`]). The global
//!   flag (W4 `0001`) and the index language (W3) are SCH-03:
//!   [`FieldInfo::from_catalog`] reads them; [`create_record_with`] /
//!   [`update_record_with`] do so themselves, the explicit
//!   [`FieldInfo`] forms stay for tests.
//! - Auto-enter (SCH-03 §2.1–2.3): [`apply_auto_enter`], opted into
//!   through [`create_record_with`] / [`update_record_with`].
//! - Indexes (REC-03a §2.6, provisional writer advice), by
//!   [`FieldInfo::langs`].
//!   - [`create_record`] / [`update_record`]: an index that exists on disk
//!     and whose language is [`Lang::Unicode`] gets the record's new keys
//!     (every repetition). 🔸 A weighted-language index is left untouched
//!     until REC-03b says whether FileMaker Pro rebuilds a stale index:
//!     see [`crate::index::unmaintained_indexes`].
//!   - [`delete_record`] / [`duplicate_record`] need no key: the record id
//!     is removed from, or the copy added next to its source in, every
//!     index of the table, whatever its language (chosen: exact without
//!     weights).
//!
//! The re-evaluation of stored calculations (CAL) is not done.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::fields::{FieldCatalog, Kind, SideKeys, read_fc, read_fields, set_next_serial};
use crate::index::{
    IndexError, Lang, exists, field_node, index_of, indexed_fields, read_from, write_to,
};
use crate::options::{AutoValue, Options, next_serial};
use crate::record::{MOD_COUNT_KEY, Record, field_key, record_of, write_record};
use crate::stream::{EncodeError, FileError, FullKey, Key};
use crate::tables::{
    TABLES, commit, get, get_text, id_value, items, join, key_number, marker, parse_id_value,
    parse_key_number, read_catalog, remove_under, set_text,
};
use crate::tree::ItemKey;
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
    /// out: its index is not maintained.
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

/// How [`create_record_with`] / [`update_record_with`] write.
#[derive(Debug, Clone, Copy, Default)]
pub struct WriteWith<'a> {
    /// `None`: [`FieldInfo::from_fields`] of the table's catalog.
    pub info: Option<&'a FieldInfo>,
    /// `Some`: apply auto-enter ([`apply_auto_enter`]) and store the
    /// advanced serials (`0C`).
    pub auto: Option<&'a AutoContext<'a>>,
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
        for (f, b) in fields.iter().zip(&before) {
            if let (Some(s), true) = (&f.side.next_serial, f.side != b.side) {
                set_next_serial(m, t, u32::from(f.id), s)?;
            }
        }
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
    /// The next id has no key number (🔸 SCH-01 §2.6).
    IdOverflow(u32),
    /// The caller marked this field global: records never hold its value.
    GlobalValue(u16),
    /// `FC` would pass 255 (1 byte, SCH-01 §2.4).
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
            Self::IdOverflow(r) => write!(f, "record id {r} has no key number"),
            Self::GlobalValue(g) => write!(f, "field {g} is global"),
            Self::ModCountOverflow => f.write_str("modification count above 255"),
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

fn bitmap(m: &Items, t: &Key) -> Result<Vec<u8>, RecordError> {
    let k = join(std::slice::from_ref(t), &[&[BITMAP], &[KEY_00]]);
    match get(m, k.clone()) {
        None => Ok(Vec::new()),
        Some(v) if v.len().is_multiple_of(4) => Ok(v.clone()),
        Some(_) => Err(RecordError::BadValue(k)),
    }
}

/// Sets (`on`) or clears the bit of `id` in `t/0D`, adding words as
/// needed; the value never shrinks (🔸 module doc).
fn set_bit(m: &mut Items, t: &Key, id: u32, on: bool) -> Result<(), RecordError> {
    let mut bits = bitmap(m, t)?;
    let at = (id / 32 * 4 + 3 - id % 32 / 8) as usize;
    if at >= bits.len() {
        bits.resize(id as usize / 32 * 4 + 4, 0);
    }
    let mask = 1u8 << (id % 8);
    bits[at] = if on {
        bits[at] | mask
    } else {
        bits[at] & !mask
    };
    let node = join(std::slice::from_ref(t), &[&[BITMAP]]);
    marker(m, &node);
    m.insert(ItemKey::value(join(&node, &[&[KEY_00]])), bits);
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

/// The existence bitmap (`t/0D` key `00`) as its 32-bit words, empty when
/// absent. [`crate::index::bitmap_ids`] gives the ids.
pub fn record_bitmap(file: &[u8], table: u32) -> Result<Vec<u32>, RecordError> {
    let t = table_key(file, table)?;
    Ok(bitmap(&items(file)?, &t)?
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

/// `Get ( RecordModificationCount )`: `FC` byte 2, 0 when absent.
pub fn mod_count(rec: &Record) -> Result<u8, RecordError> {
    match rec.other.get(&vec![vec![MOD_COUNT_KEY]]).map(Vec::as_slice) {
        None => Ok(0),
        Some(&[1, c]) => Ok(c),
        Some(_) => Err(RecordError::BadValue(vec![vec![MOD_COUNT_KEY]])),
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

/// Lists record `id` with values `rec` in the [`Lang::Unicode`] indexes of
/// `info` that exist in `m`, its old keys removed.
fn reindex(
    m: &mut Items,
    t: &Key,
    id: u32,
    rec: &Record,
    info: &FieldInfo,
) -> Result<(), RecordError> {
    for (&f, _) in info.langs.iter().filter(|(_, l)| **l == Lang::Unicode) {
        let node = field_node(t, f)?;
        if !exists(m, &node) {
            continue;
        }
        let mut idx = read_from(m, &node)?;
        idx.values_mut().for_each(|s| {
            s.remove(&id);
        });
        let texts = rec.fields.get(&f).into_iter().flat_map(|r| r.values());
        for (k, ids) in index_of(texts.map(|s| (id, s.as_str())), Lang::Unicode)? {
            idx.entry(k).or_default().extend(ids);
        }
        write_to(m, &node, &idx);
    }
    Ok(())
}

/// In every index of table `t`: removes `id` (`copy` = `None`), or adds
/// `copy` to every set that holds `id`.
fn reindex_all(m: &mut Items, t: &Key, id: u32, copy: Option<u32>) -> Result<(), RecordError> {
    for f in indexed_fields(m, t) {
        let node = field_node(t, f)?;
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
        write_to(m, &node, &idx);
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
    reindex(&mut m, &t, id, &rec, &info)?;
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
    let t = table_key(file, table)?;
    let from = record_path(table, src).ok_or(RecordError::NotFound(src))?;
    let before = items(file)?;
    let copy: Vec<(ItemKey, Vec<u8>)> = before
        .iter()
        .filter(|(k, _)| k.full.len() > from.len() && k.full.starts_with(&from))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if !before.contains_key(&ItemKey::marker(from.clone())) && copy.is_empty() {
        return Err(RecordError::NotFound(src));
    }
    let mut m = before.clone();
    let (id, path) = next_id(&mut m, &t)?;
    reindex_all(&mut m, &t, src, Some(id))?;
    for (k, v) in copy {
        let full = path.iter().chain(&k.full[from.len()..]).cloned().collect();
        m.insert(ItemKey { full, kind: k.kind }, v);
    }
    commit(file, &before, &m, layout)?;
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
    let count = mod_count(&record_of(&before, &path))?;
    new.fields.retain(|_, reps| {
        reps.retain(|_, t| !t.is_empty());
        !reps.is_empty()
    });
    let next = count.checked_add(1).ok_or(RecordError::ModCountOverflow)?;
    new.other.insert(vec![vec![MOD_COUNT_KEY]], vec![1, next]);
    reindex(&mut m, &t, id, &new, &info)?;
    commit(file, &before, &m, layout)?;
    write_record(file, &path, &new, layout)?;
    Ok(())
}

/// The value of global field `field` (`t/08`, key = the field key), if
/// any.
pub fn read_global(file: &[u8], table: u32, field: u16) -> Result<Option<String>, RecordError> {
    let t = table_key(file, table)?;
    let at = vec![t, vec![GLOBALS], field_key(field, 1)?];
    Ok(get_text(&items(file)?, &at))
}

/// Sets the value of global field `field` (`t/08`); an empty text removes
/// it. A long text is stored as a node, as in STO-04.
pub fn write_global(
    file: &mut Vec<u8>,
    table: u32,
    field: u16,
    text: &str,
    layout: Layout,
) -> Result<(), RecordError> {
    let t = table_key(file, table)?;
    let node = vec![t, vec![GLOBALS]];
    let before = items(file)?;
    let mut m = before.clone();
    marker(&mut m, &node);
    set_text(&mut m, &join(&node, &[&field_key(field, 1)?]), text)?;
    commit(file, &before, &m, layout)?;
    Ok(())
}
