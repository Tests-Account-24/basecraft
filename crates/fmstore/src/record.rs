//! STO-04 v1.3 §2.1: a record's field values.
//!
//! A record is a node; each field value is stored under its field number
//! (key-number form of §2.5), repetition n ≥ 2 under that key followed by
//! n in the same form (`80 1F 03` for field 159; v1.3: `05 80 7E` for
//! repetition 254; a node of that name when the text needs one), as text ([`crate::text`]). An empty field has no
//! value. Values stay text: numbers, dates and times are interpreted by
//! the calc and locale layers (§2.2), not here.
//!
//! - [`read_record`] / [`write_record`]: field → repetition → text, over
//!   [`crate::tree::scan_items`] and [`crate::update`].
//! - Everything under the record that is not a readable field value,
//!   including key `FC` (a length byte, then `Get ( RecordModificationCount )`
//!   in the key-number form, REC-01 v1.3), is kept opaque in
//!   [`Record::other`] and written back unchanged.
//! - A field value stored as a node is written with its node marker `80`
//!   (v1.1, [`crate::text::text_items`]).
//! - APP-11 §2.3: a styled value (header word 3 = 5, 6 or 7, sub-node
//!   `FF`) reads as its text in [`Record::fields`] and its runs in
//!   [`Record::styles`]; written back styled ([`crate::styled`]).

use std::collections::{BTreeMap, BTreeSet};

use crate::stream::{EncodeError, FullKey, Key, View, join_slices};
use crate::tables::{key_number, parse_key_number};
use crate::text::{decode_text, load_text, text_items};
use crate::tree::{ItemKey, ItemKind, scan_items};
use crate::update::{Changes, Layout, UpdateError, commit};

/// Record key `FC`: a length byte, then the modification count in the
/// key-number form (§2.1; REC-01 v1.3 V30: `02 80AC` = 300).
pub const MOD_COUNT_KEY: u8 = 0xFC;

/// A record's contents.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    /// Field number → repetition (1-based) → text, never empty.
    pub fields: BTreeMap<u16, BTreeMap<u16, String>>,
    /// APP-11: field → repetition → the value's style runs, for the
    /// values stored styled. Their text is the one in [`Self::fields`].
    pub styles: BTreeMap<u16, BTreeMap<u16, crate::styled::Styled>>,
    /// The other entries under the record, raw: full key relative to the
    /// record → stored bytes. `FC` is here, as `[[0xFC]]`.
    pub other: BTreeMap<FullKey, Vec<u8>>,
}

/// The last repetition written: 32 000 (🔸 SCH-02 §2.3: expected, not
/// observed; E40 goes to 300).
pub const LAST_REPETITION: u16 = 32_000;

/// The key of (field, repetition): the field number in the key-number form
/// (§2.5), then for repetition n ≥ 2 the key number of n (`11 03`; field
/// 159 → `80 1F 03`, E37; repetition 254 of field 5 → `05 80 7E`, E40).
/// 🔸 A field and a repetition both from 128 on: both 2-byte forms
/// (expected, not observed). Past [`LAST_REPETITION`]:
/// [`EncodeError::KeyOverflow`].
pub fn field_key(field: u16, rep: u16) -> Result<Key, EncodeError> {
    let k = |n: u16| key_number(u32::from(n)).ok_or(EncodeError::KeyOverflow);
    match (field, rep) {
        (1.., 1) => k(field),
        (1.., 2..=LAST_REPETITION) => Ok([k(field)?, k(rep)?].concat()),
        _ => Err(EncodeError::KeyOverflow),
    }
}

/// The (field, repetition) of a key, if it is a [`field_key`], or the
/// spelling BaseCraft 0.1.0 and 0.1.1 wrote for repetitions 128 to 255:
/// one byte (`05 FE`), which no key number is. [`current_key`] tells the
/// two apart.
pub fn parse_field_key(k: &[u8]) -> Option<(u16, u16)> {
    let (field, rep) = split_key(k)?;
    let number = |k: &[u8]| parse_key_number(k).and_then(|n| u16::try_from(n).ok());
    let rep = match *rep {
        [] => 1,
        [n @ 0x80..=0xFF] => u16::from(n),
        _ => number(rep).filter(|&n| n >= 2)?,
    };
    Some((number(field).filter(|&f| f >= 1)?, rep))
}

/// `k` cut after its first key number: the field's, then the repetition's.
fn split_key(k: &[u8]) -> Option<(&[u8], &[u8])> {
    k.split_at_checked(match k.first()? {
        0x00..=0x7F => 1,
        0x80..=0xBF => 2,
        0xC0.. => 3,
    })
}

/// The [`field_key`] of a key in the spelling of BaseCraft 0.1.0 and 0.1.1
/// (`05 FE` → `05 80 7E`); `None` for any other key.
pub fn current_key(k: &[u8]) -> Option<Key> {
    let (field, [n @ 0x80..=0xFF]) = split_key(k)? else {
        return None;
    };
    Some([field, &key_number(u32::from(*n))?].concat())
}

/// `items` (keys relative to a record or to `t/08`) with every old
/// spelling replaced ([`current_key`]). An item under an old key is dropped
/// when `is_value` finds a value under FileMaker's key for the same
/// repetition: that one wins.
pub(crate) fn respelled<T>(
    items: Vec<(FullKey, T)>,
    is_value: impl Fn(&T) -> bool,
) -> Vec<(FullKey, T)> {
    let old = |k: &FullKey| k.first().and_then(|k| current_key(k));
    // The common case: nothing to do.
    let renamed: BTreeSet<Key> = items.iter().filter_map(|(k, _)| old(k)).collect();
    if renamed.is_empty() {
        return items;
    }
    let taken: BTreeSet<Key> = items
        .iter()
        .filter(|(k, v)| is_value(v) && renamed.contains(&k[0]))
        .map(|(k, _)| k[0].clone())
        .collect();
    items
        .into_iter()
        .filter_map(|(mut k, v)| {
            if let Some(new) = old(&k) {
                if taken.contains(&new) {
                    return None;
                }
                k[0] = new;
            }
            Some((k, v))
        })
        .collect()
}

/// Reads the record at `path`: every value under it, a direct value or a
/// joined node under a field key decoded as text. A value that does not
/// decode (a container, REC-08, or damage), an empty one, and every other
/// entry go to [`Record::other`] raw.
///
/// ponytail: scans the whole file; a range lookup when records are many.
pub fn read_record(file: &[u8], path: &[Key]) -> Result<Record, crate::stream::FileError> {
    Ok(record_of(&crate::tables::items(file)?, path))
}

/// [`read_record`] over items already scanned (those under `path` at
/// least).
pub fn record_of(m: &BTreeMap<ItemKey, Vec<u8>>, path: &[Key]) -> Record {
    // Every key under `path` sorts after the marker at `path` and before
    // any key outside it, so a range walk replaces a whole-map scan.
    let raw: View = m
        .range(crate::tree::ItemKey::marker(path.to_vec())..)
        .take_while(|(k, _)| k.full.starts_with(path))
        .filter(|(k, _)| k.kind == ItemKind::Value && k.full.len() > path.len())
        .map(|(k, v)| (k.full[path.len()..].to_vec(), v.clone()))
        .collect();
    record_from(raw.into_iter().collect())
}

/// The record whose values are `raw` (key relative to the record →
/// stored bytes), as [`record_of`] reads it. Keys in the old spelling are
/// read, and kept in [`Record::other`], as FileMaker's ([`respelled`]): a
/// record written back has no other.
pub(crate) fn record_from(raw: Vec<(FullKey, Vec<u8>)>) -> Record {
    let raw = respelled(raw, |_| true);
    // Only direct values: nothing to join (the common case, read fast).
    if raw.iter().all(|(k, _)| k.len() == 1) {
        let mut rec = Record::default();
        for (k, v) in raw {
            match (parse_field_key(&k[0]), decode_text(&v)) {
                (Some((f, r)), Ok(text)) if !text.is_empty() => {
                    rec.fields.entry(f).or_default().insert(r, text);
                }
                _ => {
                    rec.other.insert(k, v);
                }
            }
        }
        return rec;
    }
    let raw: View = raw.into_iter().collect();
    let mut rec = Record::default();
    let mut used: BTreeSet<FullKey> = BTreeSet::new();
    // APP-11 §2.3: styled values first; their keys are not read again.
    for k in raw.keys().filter(|k| k.len() == 2 && k[1] == [0]) {
        let Some((f, r)) = parse_field_key(&k[0]) else {
            continue;
        };
        if let Some((s, keys)) = crate::styled::read(&raw, &k[..1])
            && !s.text.is_empty()
        {
            rec.fields.entry(f).or_default().insert(r, s.text.clone());
            rec.styles.entry(f).or_default().insert(r, s);
            used.extend(keys);
        }
    }
    let mut joined: View = raw
        .iter()
        .filter(|(k, _)| !used.contains(*k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let heads: BTreeSet<FullKey> = join_slices(&mut joined).into_iter().collect();
    for (k, v) in &joined {
        let Some((f, r)) = parse_field_key(&k[0]) else {
            continue;
        };
        let text = match k.len() {
            1 => decode_text(v),
            2 if heads.contains(k) => load_text(raw.get(k).map(Vec::as_slice), v),
            _ => continue,
        };
        let Ok(text) = text else { continue };
        if text.is_empty() {
            continue;
        }
        rec.fields.entry(f).or_default().insert(r, text);
        if k.len() == 1 {
            used.insert(k.clone());
        } else {
            // The header and the slices that were joined into it.
            used.extend(
                raw.range(k[..1].to_vec()..)
                    .map(|(r, _)| r)
                    .take_while(|r| r[0] == k[0])
                    .filter(|r| r.len() == 2)
                    .filter(|r| r == &k || !joined.contains_key(*r))
                    .cloned(),
            );
        }
    }
    rec.other = raw.into_iter().filter(|(k, _)| !used.contains(k)).collect();
    rec
}

/// Writes `rec` as the record at `path`: each non-empty text in its
/// [`text_items`] form (a node with its `80` marker), then
/// [`Record::other`] except entries under a field key that `rec.fields`
/// writes. Values under `path` that are not wanted are deleted, as are
/// node markers strictly under `path` that are neither wanted nor have a
/// value below them; the marker of the record itself is left alone.
/// Unchanged items are not rewritten.
pub fn write_record(
    file: &mut Vec<u8>,
    path: &[Key],
    rec: &Record,
    layout: Layout,
) -> Result<(), UpdateError> {
    let abs = |rel: &[Key]| -> FullKey { path.iter().chain(rel).cloned().collect() };
    let mut want: BTreeMap<ItemKey, Vec<u8>> = BTreeMap::new();
    let mut written: BTreeSet<Key> = BTreeSet::new();
    for (&f, reps) in &rec.fields {
        for (&r, text) in reps.iter().filter(|(_, t)| !t.is_empty()) {
            let key = field_key(f, r)?;
            let at = abs(std::slice::from_ref(&key));
            // APP-11: styles made for this text, else the plain text.
            match rec.styles.get(&f).and_then(|s| s.get(&r)) {
                Some(s) if s.text == *text => want.extend(s.items(&at)?),
                _ => want.extend(text_items(&at, text)?),
            }
            written.insert(key);
        }
    }
    for (k, v) in &rec.other {
        let Some(first) = k.first() else {
            return Err(EncodeError::BadEntry(0).into());
        };
        if !written.contains(first) {
            want.insert(ItemKey::value(abs(k)), v.clone());
        }
    }
    let current: Vec<(ItemKey, Vec<u8>)> = scan_items(file)?
        .into_iter()
        .filter(|(k, _)| k.full.len() > path.len() && k.full.starts_with(path))
        .collect();
    let mut changes = Changes::new();
    for (k, _) in &current {
        let stale = match k.kind {
            ItemKind::Value => !want.contains_key(k),
            ItemKind::Marker => {
                !want.contains_key(k)
                    && !want
                        .range(k..)
                        .take_while(|(w, _)| w.full.starts_with(&k.full))
                        .any(|(w, _)| w.kind == ItemKind::Value && w.full.len() > k.full.len())
            }
        };
        if stale {
            changes.insert(k.clone(), None);
        }
    }
    let have: BTreeMap<ItemKey, Vec<u8>> = current.into_iter().collect();
    for (k, v) in want {
        if have.get(&k) != Some(&v) {
            changes.insert(k, Some(v));
        }
    }
    commit(file, &changes, layout)?;
    Ok(())
}
