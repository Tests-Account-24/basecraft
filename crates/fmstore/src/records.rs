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
//!   [`write_global`]). The global flag sits in definition bytes 2–23,
//!   which are SCH-03 (not specified), so the set of global fields is a
//!   caller decision ([`FieldInfo`]): [`create_record`] and
//!   [`update_record`] refuse a value for one of them
//!   ([`RecordError::GlobalValue`]).
//! - Indexes (REC-03a §2.6, provisional writer advice). The index
//!   language is SCH-03 too, so [`FieldInfo::langs`] gives it.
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

use crate::index::{
    IndexError, Lang, exists, field_node, index_of, indexed_fields, read_from, write_to,
};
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

/// What the caller knows of a table's fields that SCH-03 (not specified)
/// stores: the global fields and the index languages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldInfo {
    /// Fields with global storage: records never hold their value.
    pub globals: BTreeSet<u16>,
    /// Index language per indexed field.
    pub langs: BTreeMap<u16, Lang>,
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
/// Returns the new id.
pub fn create_record(
    file: &mut Vec<u8>,
    table: u32,
    rec: &Record,
    info: &FieldInfo,
    layout: Layout,
) -> Result<u32, RecordError> {
    no_globals(rec, info)?;
    let t = table_key(file, table)?;
    let before = items(file)?;
    let mut m = before.clone();
    let (id, path) = next_id(&mut m, &t)?;
    let mut rec = rec.clone();
    rec.other.remove(&vec![vec![MOD_COUNT_KEY]]);
    reindex(&mut m, &t, id, &rec, info)?;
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
/// Unicode indexes are updated (module doc).
pub fn update_record(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    rec: &Record,
    info: &FieldInfo,
    layout: Layout,
) -> Result<(), RecordError> {
    no_globals(rec, info)?;
    let t = table_key(file, table)?;
    let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
    let before = items(file)?;
    if !ids(&before, &t).contains(&id) {
        return Err(RecordError::NotFound(id));
    }
    let count = mod_count(&record_of(&before, &path))?;
    let mut new = rec.clone();
    new.fields.retain(|_, reps| {
        reps.retain(|_, t| !t.is_empty());
        !reps.is_empty()
    });
    let next = count.checked_add(1).ok_or(RecordError::ModCountOverflow)?;
    new.other.insert(vec![vec![MOD_COUNT_KEY]], vec![1, next]);
    let mut m = before.clone();
    reindex(&mut m, &t, id, &new, info)?;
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
