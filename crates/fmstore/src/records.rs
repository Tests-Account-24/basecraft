//! REC-01 v1.0: record identifiers, the existence bitmap, creation order,
//! `FC`, create / duplicate / delete, and global values.
//!
//! - A record is the node `t/05/r`, *r* = `Get ( RecordID )` as a key
//!   number ([`record_path`]). `t` key `00` holds the last id assigned
//!   ([`last_record_id`]); ids are never reused.
//! - `t/0D` key `00`: a 4-byte big-endian bitmap, bit *n* set when record
//!   *n* exists ([`record_bitmap`]). 🔸 Ids of 32 and above were not
//!   observed (§2.3, §4): [`create_record`] / [`duplicate_record`] refuse
//!   them with [`RecordError::BeyondBitmap`] rather than guess further keys.
//! - [`record_ids`]: the nodes of `t/05` in id order, which is the creation
//!   order and the unsorted order.
//! - `FC` = `01` + `Get ( RecordModificationCount )` (1 byte, SCH-01 §2.4),
//!   absent at 0. [`update_record`] adds 1 when the stored contents change;
//!   [`crate::record::write_record`] stays a raw writer.
//! - Global values: `t/08`, field key → text ([`read_global`] /
//!   [`write_global`]). The global flag sits in definition bytes 2–23,
//!   which are SCH-03 (not specified), so the set of global fields is a
//!   caller decision: [`create_record`] and [`update_record`] take it and
//!   refuse a value for one of them ([`RecordError::GlobalValue`]).
//!
//! Index entries (REC-03) and the re-evaluation of stored calculations
//! (CAL) are not written.

use std::collections::BTreeSet;
use std::fmt;

use crate::record::{MOD_COUNT_KEY, Record, field_key, read_record, write_record};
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
/// The highest id the specified bitmap (one 4-byte key) can hold.
pub const MAX_BITMAP_ID: u32 = 31;

/// Why a record operation failed. The file is unchanged, except after an
/// [`RecordError::Update`] (🔸 STO-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordError {
    /// No base table with this id.
    NoTable(u32),
    /// No record with this id.
    NotFound(u32),
    /// 🔸 The next id is above [`MAX_BITMAP_ID`]: the bitmap layout beyond
    /// it is not specified.
    BeyondBitmap(u32),
    /// The caller marked this field global: records never hold its value.
    GlobalValue(u16),
    /// `FC` would pass 255 (1 byte, SCH-01 §2.4).
    ModCountOverflow,
    /// The counter, bitmap or `FC` is stored in a form REC-01 does not give.
    BadValue(FullKey),
    File(FileError),
    Encode(EncodeError),
    Update(UpdateError),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTable(t) => write!(f, "no table {t}"),
            Self::NotFound(r) => write!(f, "no record {r}"),
            Self::BeyondBitmap(r) => write!(f, "record id {r} is beyond the specified bitmap"),
            Self::GlobalValue(g) => write!(f, "field {g} is global"),
            Self::ModCountOverflow => f.write_str("modification count above 255"),
            Self::BadValue(k) => write!(f, "unexpected value at {k:02X?}"),
            Self::File(e) => e.fmt(f),
            Self::Encode(e) => e.fmt(f),
            Self::Update(e) => e.fmt(f),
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

fn bitmap(m: &Items, t: &Key) -> Result<u32, RecordError> {
    let k = join(std::slice::from_ref(t), &[&[BITMAP], &[KEY_00]]);
    match get(m, k.clone()).map(Vec::as_slice) {
        None => Ok(0),
        Some(&[a, b, c, d]) => Ok(u32::from_be_bytes([a, b, c, d])),
        Some(_) => Err(RecordError::BadValue(k)),
    }
}

fn set_bitmap(m: &mut Items, t: &Key, bits: u32) {
    let node = join(std::slice::from_ref(t), &[&[BITMAP]]);
    marker(m, &node);
    m.insert(
        ItemKey::value(join(&node, &[&[KEY_00]])),
        bits.to_be_bytes().to_vec(),
    );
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

/// The existence bitmap (`t/0D` key `00`), 0 when absent.
pub fn record_bitmap(file: &[u8], table: u32) -> Result<u32, RecordError> {
    let t = table_key(file, table)?;
    bitmap(&items(file)?, &t)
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

fn no_globals(rec: &Record, globals: &BTreeSet<u16>) -> Result<(), RecordError> {
    match rec.fields.keys().find(|f| globals.contains(f)) {
        Some(&g) => Err(RecordError::GlobalValue(g)),
        None => Ok(()),
    }
}

/// Takes the next id (counter + 1), sets the counter and the bit, and adds
/// the node marker of `t/05/new` (and of `t/05`). Returns the id and path.
fn next_id(m: &mut Items, t: &Key) -> Result<(u32, FullKey), RecordError> {
    let id = counter(m, t)? + 1;
    if id > MAX_BITMAP_ID {
        return Err(RecordError::BeyondBitmap(id));
    }
    let bits = bitmap(m, t)?;
    let tp = std::slice::from_ref(t);
    let idv = id_value(id).ok_or(RecordError::BeyondBitmap(id))?;
    m.insert(ItemKey::value(join(tp, &[&[KEY_00]])), idv);
    set_bitmap(m, t, bits | 1 << id);
    let recs = join(tp, &[&[RECORDS]]);
    marker(m, &recs);
    let key = key_number(id).ok_or(RecordError::BeyondBitmap(id))?;
    let path = join(&recs, &[&key]);
    marker(m, &path);
    Ok((id, path))
}

/// Creates a record in `table` (§2.6, §2.7): id = counter + 1, the counter
/// and the bit updated, the node written with `rec`'s values. `FC` in
/// `rec` is dropped: a new record has none (V05). A value for a field in
/// `globals` is refused. Returns the new id.
pub fn create_record(
    file: &mut Vec<u8>,
    table: u32,
    rec: &Record,
    globals: &BTreeSet<u16>,
    layout: Layout,
) -> Result<u32, RecordError> {
    no_globals(rec, globals)?;
    let t = table_key(file, table)?;
    let before = items(file)?;
    let mut m = before.clone();
    let (id, path) = next_id(&mut m, &t)?;
    let mut rec = rec.clone();
    rec.other.remove(&vec![vec![MOD_COUNT_KEY]]);
    commit(file, &before, &m, layout)?;
    write_record(file, &path, &rec, layout)?;
    Ok(id)
}

/// Duplicates record `src` (§2.6): a new id as [`create_record`], and a
/// copy of every item under `t/05/src`, `FC` included (🔸 V06 shows `0101`
/// on the copy as on its source; copied, not set to 1). Stored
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
    for (k, v) in copy {
        let full = path.iter().chain(&k.full[from.len()..]).cloned().collect();
        m.insert(ItemKey { full, kind: k.kind }, v);
    }
    commit(file, &before, &m, layout)?;
    Ok(id)
}

/// Deletes record `id` (§2.6): the node and everything under it, and its
/// bit. The counter is unchanged.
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
    let bits = bitmap(&m, &t)?;
    let bit = 1u32.checked_shl(id).unwrap_or(0);
    set_bitmap(&mut m, &t, bits & !bit);
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// Writes `rec` over record `id` through [`write_record`]. When anything
/// but `FC` differs from what is stored, `FC` = stored count + 1 (absent
/// counts as 0); otherwise nothing is written. `rec`'s own `FC` is
/// ignored. A value for a field in `globals` is refused.
pub fn update_record(
    file: &mut Vec<u8>,
    table: u32,
    id: u32,
    rec: &Record,
    globals: &BTreeSet<u16>,
    layout: Layout,
) -> Result<(), RecordError> {
    no_globals(rec, globals)?;
    table_key(file, table)?;
    let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
    if !record_ids(file, table)?.contains(&id) {
        return Err(RecordError::NotFound(id));
    }
    let fc = vec![vec![MOD_COUNT_KEY]];
    let mut cur = read_record(file, &path)?;
    let count = mod_count(&cur)?;
    cur.other.remove(&fc);
    let mut new = rec.clone();
    new.other.remove(&fc);
    new.fields.retain(|_, reps| {
        reps.retain(|_, t| !t.is_empty());
        !reps.is_empty()
    });
    if new == cur {
        return Ok(());
    }
    let next = count.checked_add(1).ok_or(RecordError::ModCountOverflow)?;
    new.other.insert(fc, vec![1, next]);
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
