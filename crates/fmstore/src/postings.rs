//! REC-05 v1.1: an index's subtree and record sets as written on disk.
//!
//! - `t/01/f` keys `10` / `11`: the counters of the value index (`00`)
//!   and of the word index (`01`), each two 8-byte big-endian numbers:
//!   (key, record) pairs, then distinct keys ([`Counters`]). A word
//!   repeated in a value counts once; an empty value is one pair under
//!   the value index's empty key `01`, none in the word index (v1.1).
//! - A record set ([`set_entries`]), under each key node and in the
//!   table's record list `t/0D`, split at runs of [`SPLIT_GAP`] or more
//!   empty words; each piece: one record → one entry, its id, with an
//!   empty value; two or more → a bitmap chunk, key = base (the first
//!   member rounded down to 32), value = 32-bit big-endian words up to the
//!   word of the piece's last member, empty words inside kept. A set may
//!   mix chunks and single entries (v1.1).
//! - The writer ([`crate::index`]'s `write_to`, used by the record
//!   writer's incremental update and by [`crate::index::build_index`], the
//!   full rebuild): every key's set in its shortest form, the counters
//!   recomputed, and the whole subtree removed when no pair is left
//!   (REC-05 V8). [`init_index`] gives the other valid empty state, the
//!   zero counters of an index created on an empty table (V0).
//! - §2.5: number, date, time and timestamp indexes (REC-04 keys) have
//!   the value index only and only the counter `10`; their empty key `01`
//!   counts as a key (🔸 §5: date and time by analogy with numbers).

use std::collections::BTreeSet;

use crate::index::{Index, IndexError, Sub, bitmap_words, field_node, read_index, read_set};
use crate::stream::Key;
use crate::tables::{Items, commit, get, items, join, key_number, marker};
use crate::tree::{ItemKey, ItemKind};
use crate::update::Layout;

/// §2.2 (v1.1): a run of at least this many empty 32-bit words splits a
/// record set; a run of 3 stays inside the chunk.
pub const SPLIT_GAP: u32 = 4;
/// Key of the value index's counters (`t/01/f/10`).
pub const VALUE_COUNTERS: u8 = 0x10;
/// Key of the word index's counters (`t/01/f/11`).
pub const WORD_COUNTERS: u8 = 0x11;

/// One index's counters (§2.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    /// (key, record) pairs.
    pub postings: u64,
    /// Distinct keys.
    pub keys: u64,
}

impl Counters {
    /// The counters of sub-index `sub` of `idx`.
    pub fn of(idx: &Index, sub: Sub) -> Self {
        let sets = idx
            .iter()
            .filter(|((s, _), ids)| *s == sub && !ids.is_empty());
        sets.fold(Self::default(), |c, (_, ids)| Self {
            postings: c.postings + ids.len() as u64,
            keys: c.keys + 1,
        })
    }

    pub fn to_bytes(self) -> Vec<u8> {
        [self.postings.to_be_bytes(), self.keys.to_be_bytes()].concat()
    }

    /// `None` unless 16 bytes.
    pub fn parse(v: &[u8]) -> Option<Self> {
        let (a, b) = v.split_first_chunk::<8>()?;
        Some(Self {
            postings: u64::from_be_bytes(*a),
            keys: u64::from_be_bytes(b.try_into().ok()?),
        })
    }
}

/// The entries of a record set (§2.2): the set split at runs of
/// [`SPLIT_GAP`] empty words, each piece in form 1 (one record) or as a
/// bitmap chunk (more).
pub fn set_entries(ids: &BTreeSet<u32>) -> Vec<(Key, Vec<u8>)> {
    let mut chunks: Vec<BTreeSet<u32>> = Vec::new();
    let mut last_word = None;
    for &id in ids {
        match (last_word, chunks.last_mut()) {
            (Some(w), Some(c)) if id / 32 - w <= SPLIT_GAP => {
                c.insert(id);
            }
            _ => chunks.push(BTreeSet::from([id])),
        }
        last_word = Some(id / 32);
    }
    chunks
        .iter()
        .filter_map(|c| {
            let first = *c.first()?;
            if c.len() == 1 {
                return Some((key_number(first)?, Vec::new()));
            }
            let base = first / 32 * 32;
            Some((key_number(base)?, bitmap_words(base, c)))
        })
        .collect()
}

/// The record set held by the entries directly under `node` (`t/0D`);
/// empty when there is none, `None` when an entry is not REC-05's.
pub(crate) fn read_record_set(m: &Items, node: &[Key]) -> Option<BTreeSet<u32>> {
    read_set(
        within(m, node)
            .filter(|(k, _)| k.kind == ItemKind::Value && k.full.len() == node.len() + 1)
            .map(|(k, v)| (&k.full[node.len()], v)),
    )
}

/// The items at `node` or below, from the ordered map (no full scan).
fn within<'a>(m: &'a Items, node: &'a [Key]) -> impl Iterator<Item = (&'a ItemKey, &'a Vec<u8>)> {
    m.range(ItemKey::marker(node.to_vec())..)
        .take_while(move |(k, _)| k.full.starts_with(node))
}

/// Replaces the record set under `node` by `ids`; no `ids` removes the
/// node (V8: no `t/0D`).
pub(crate) fn write_record_set(m: &mut Items, node: &[Key], ids: &BTreeSet<u32>) {
    let doomed: Vec<ItemKey> = within(m, node).map(|(k, _)| k.clone()).collect();
    for k in doomed {
        m.remove(&k);
    }
    if !ids.is_empty() {
        marker(m, node);
        for (k, v) in set_entries(ids) {
            m.insert(ItemKey::value(join(node, &[&k])), v);
        }
    }
}

/// Whether `idx` holds no (key, record) pair.
pub(crate) fn is_empty(idx: &Index) -> bool {
    idx.values().all(BTreeSet::is_empty)
}

/// Writes the counters `10` and `11` of the index at `node` from `idx`;
/// `10` only when `keyed` (a REC-04 field, §2.5).
pub(crate) fn write_counters(m: &mut Items, node: &[Key], idx: &Index, keyed: bool) {
    if keyed {
        m.remove(&ItemKey::value(join(node, &[&[WORD_COUNTERS]])));
    }
    let all = [(VALUE_COUNTERS, Sub::Whole), (WORD_COUNTERS, Sub::Words)];
    for &(key, sub) in &all[..if keyed { 1 } else { 2 }] {
        let v = Counters::of(idx, sub).to_bytes();
        m.insert(ItemKey::value(join(node, &[&[key]])), v);
    }
}

fn table_key(table: u32) -> Result<Key, IndexError> {
    key_number(table).ok_or(IndexError::NoTable(table))
}

/// V0: the index of `field` on a table with no value, its counters at
/// zero (`10` only for a REC-04 field). Does nothing when the field
/// already has an index subtree.
pub fn init_index(
    file: &mut Vec<u8>,
    table: u32,
    field: u16,
    layout: Layout,
) -> Result<(), IndexError> {
    let before = items(file)?;
    let t = table_key(table)?;
    let node = field_node(&t, field)?;
    let keyed = crate::index::key_type(&before, &t, field).is_some();
    if before.keys().any(|k| k.full.starts_with(&node)) {
        return Ok(());
    }
    let mut m = before.clone();
    for p in 1..=node.len() {
        marker(&mut m, &node[..p]);
    }
    write_counters(&mut m, &node, &Index::new(), keyed);
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// The records under `key` in sub-index `sub` of `field`'s index; empty
/// when the key or the index is absent.
pub fn lookup(
    file: &[u8],
    table: u32,
    field: u16,
    sub: Sub,
    key: &[u8],
) -> Result<BTreeSet<u32>, IndexError> {
    Ok(read_index(file, table, field)?
        .remove(&(sub, key.to_vec()))
        .unwrap_or_default())
}

/// The stored counters (`10`, `11`) of `field`'s index; `None` for a
/// counter that is absent or not 16 bytes.
pub fn read_counters(
    file: &[u8],
    table: u32,
    field: u16,
) -> Result<[Option<Counters>; 2], IndexError> {
    let m = items(file)?;
    let node = field_node(&table_key(table)?, field)?;
    Ok([VALUE_COUNTERS, WORD_COUNTERS]
        .map(|k| get(&m, join(&node, &[&[k]])).and_then(|v| Counters::parse(v))))
}
