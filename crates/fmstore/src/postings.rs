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

use std::collections::{BTreeMap, BTreeSet};

use crate::index::{Index, IndexError, Sub, bitmap_words, field_node, read_index};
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

/// REC-01 v1.2 §2.3: the most words a bitmap piece holds (496 bytes).
pub const PIECE_WORDS: u32 = 124;
/// The ids one full piece covers: a fresh layout cuts pieces at
/// multiples of this (REC-01 v1.2 §2.3, "a table that only grew").
pub const GRID: u32 = 32 * PIECE_WORDS;

/// The entries of a record set (§2.2): the set split at runs of
/// [`SPLIT_GAP`] empty words and at every multiple of [`GRID`] (REC-D2
/// R1: a piece never crosses one), each piece in form 1 (one record) or as
/// a bitmap chunk (more).
pub fn set_entries(ids: &BTreeSet<u32>) -> Vec<(Key, Vec<u8>)> {
    let mut chunks: Vec<BTreeSet<u32>> = Vec::new();
    let mut last_word = None;
    for &id in ids {
        match (last_word, chunks.last_mut()) {
            (Some(w), Some(c))
                if id / 32 - w <= SPLIT_GAP && c.first().is_some_and(|f| id / GRID == f / GRID) =>
            {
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

/// The table's set of existing records `t/0D` (REC-01 v1.2 §2.3) by
/// entry: key number → bitmap words (bit *i* of word *j* = record
/// key + 32 *j* + *i*); no word for a single-identifier entry.
pub type RecordSet = BTreeMap<u32, Vec<u32>>;

/// A fresh layout of `ids` on the [`GRID`]: per cell of 3 968 ids, one
/// record → a single entry, more → a piece from the word of the first to
/// the word of the last. For ids 1 … *N* it is what FileMaker writes for a
/// table that only grew (V09–V19).
pub fn grid_set(ids: &BTreeSet<u32>) -> RecordSet {
    let mut out = RecordSet::new();
    let mut it = ids.iter().copied().peekable();
    while let Some(first) = it.next() {
        let cell = first / GRID;
        let mut cur = vec![first];
        while let Some(x) = it.next_if(|x| x / GRID == cell) {
            cur.push(x);
        }
        if cur.len() == 1 {
            out.insert(first, Vec::new());
            continue;
        }
        let base = first / 32 * 32;
        let mut words = vec![0u32; ((cur[cur.len() - 1] - base) / 32 + 1) as usize];
        for x in cur {
            words[((x - base) / 32) as usize] |= 1 << ((x - base) % 32);
        }
        out.insert(base, words);
    }
    out
}

/// The records of `s`, the union of its entries.
pub fn set_ids(s: &RecordSet) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    for (&k, words) in s {
        if words.is_empty() {
            out.insert(k);
        }
        for (j, &w) in words.iter().enumerate() {
            let at = k + 32 * j as u32;
            out.extend((0..32).filter(|i| w >> i & 1 == 1).map(|i| at + i));
        }
    }
    out
}

/// Where entry (`k`, `words`) ends: the first id after its range.
fn end(k: u32, words: &[u32]) -> u32 {
    if words.is_empty() {
        k + 1
    } else {
        k + 32 * words.len() as u32
    }
}

/// Whether `s` keeps REC-01 v1.2's invariants: pieces of 1 to
/// [`PIECE_WORDS`] words on a multiple of 32, first and last word not
/// zero, at least two records, in one cell of the [`GRID`] (REC-D2 R1;
/// BaseCraft up to 0.1.4 could write a piece over two); entries that do
/// not overlap.
pub fn is_valid(s: &RecordSet) -> bool {
    let mut prev = 0;
    s.iter().all(|(&k, w)| {
        let piece = w.is_empty()
            || (k % 32 == 0
                && w.len() <= PIECE_WORDS as usize
                && k / GRID == (end(k, w) - 1) / GRID
                && w.first() != Some(&0)
                && w.last() != Some(&0)
                && w.iter().map(|x| x.count_ones()).sum::<u32>() >= 2);
        let ok = piece && k >= prev;
        prev = end(k, w);
        ok
    })
}

/// Adds record `x` to `s` by REC-01 v1.2 §2.3 rules 1–3: a bit in the
/// piece whose range holds it, or in one more word after the preceding
/// piece; a single entry in the same or the next word turns into a piece;
/// otherwise a new single entry. No piece grows past its cell of the
/// [`GRID`] (REC-D2 R1). An id below the
/// others (a restored record) follows the same rules against the entry
/// before it, and never makes entries overlap.
pub fn add_id(s: &mut RecordSet, x: u32) {
    let next = s.range(x.saturating_add(1)..).next().map(|(k, _)| *k);
    // Whether a piece may start at `b` and end before `e`.
    let fits = |b: u32, e: u32| next.is_none_or(|n| e <= n) && b / GRID == (e - 1) / GRID;
    let Some((&k, words)) = s.range(..=x).next_back() else {
        s.insert(x, Vec::new());
        return;
    };
    let (n, j) = (words.len() as u32, (x - k) / 32);
    let bit = 1u32 << ((x - k) % 32);
    if words.is_empty() {
        if k == x {
            return;
        }
        let base = k / 32 * 32;
        let n = (x - base) / 32 + 1;
        let after_prev = s
            .range(..k)
            .next_back()
            .is_none_or(|(&p, w)| end(p, w) <= base);
        if n <= 2 && fits(base, base + 32 * n) && after_prev {
            let mut w = vec![0u32; n as usize];
            for id in [k, x] {
                w[((id - base) / 32) as usize] |= 1 << ((id - base) % 32);
            }
            s.remove(&k);
            s.insert(base, w);
            return;
        }
    } else if j < n || (j == n && fits(k, k + 32 * (n + 1))) {
        if let Some(w) = s.get_mut(&k) {
            if j == n {
                w.push(0);
            }
            w[j as usize] |= bit;
        }
        return;
    }
    s.insert(x, Vec::new());
}

/// Removes record `x` from `s` (REC-01 v1.2 §2.3): its bit cleared,
/// trailing and leading empty words dropped (the key going up by 32 a
/// word), a piece left with one record becomes that record's single
/// entry, an empty entry goes. Pieces are never merged or re-cut.
pub fn remove_id(s: &mut RecordSet, x: u32) {
    let Some((&k, words)) = s.range(..=x).next_back() else {
        return;
    };
    let j = ((x - k) / 32) as usize;
    if words.is_empty() || j >= words.len() {
        if words.is_empty() && k == x {
            s.remove(&k);
        }
        return;
    }
    let mut w = s.remove(&k).unwrap_or_default();
    w[j] &= !(1 << ((x - k) % 32));
    while w.last() == Some(&0) {
        w.pop();
    }
    let lead = w.iter().take_while(|v| **v == 0).count();
    w.drain(..lead);
    let base = k + 32 * lead as u32;
    match w.iter().map(|v| v.count_ones()).sum::<u32>() {
        0 => {}
        1 => {
            let one = RecordSet::from([(base, w)]);
            s.extend(set_ids(&one).into_iter().map(|id| (id, Vec::new())));
        }
        _ => {
            s.insert(base, w);
        }
    }
}

/// `old` edited into the set `after`: the records gone removed, then the
/// new ones added in increasing order ([`remove_id`], [`add_id`]), so the
/// existing pieces stay as they are. No `old`, or one that breaks the
/// invariants ([`is_valid`]), gives the fresh [`grid_set`].
pub fn edit_set(old: Option<RecordSet>, after: &BTreeSet<u32>) -> RecordSet {
    let Some(mut s) = old.filter(is_valid) else {
        return grid_set(after);
    };
    let before = set_ids(&s);
    for &x in before.difference(after) {
        remove_id(&mut s, x);
    }
    for &x in after.difference(&before) {
        add_id(&mut s, x);
    }
    s
}

/// A [`RecordSet`] from its entries (entry key → value); `None` when a
/// key is no key number, or a bitmap is not on a multiple of 32 or not
/// whole words.
pub fn parse_set<'a>(
    entries: impl IntoIterator<Item = (&'a Key, &'a Vec<u8>)>,
) -> Option<RecordSet> {
    let mut out = RecordSet::new();
    for (k, v) in entries {
        let n = crate::tables::parse_key_number(k)?;
        let (words, rest) = v.as_chunks::<4>();
        if !rest.is_empty() || (!v.is_empty() && !n.is_multiple_of(32)) {
            return None;
        }
        out.insert(n, words.iter().map(|w| u32::from_be_bytes(*w)).collect());
    }
    Some(out)
}

/// The entries of `s` as written: key number → value (empty for a
/// single entry, else the words big-endian).
pub fn set_items(s: &RecordSet) -> Vec<(Key, Vec<u8>)> {
    s.iter()
        .filter_map(|(&k, w)| {
            Some((
                key_number(k)?,
                w.iter().flat_map(|x| x.to_be_bytes()).collect(),
            ))
        })
        .collect()
}

/// The entries directly under `node` (`t/0D`) as a [`RecordSet`]; empty
/// when there is none, `None` when an entry is not REC-01's.
pub(crate) fn read_table_set(m: &Items, node: &[Key]) -> Option<RecordSet> {
    parse_set(
        within(m, node)
            .filter(|(k, _)| k.kind == ItemKind::Value && k.full.len() == node.len() + 1)
            .map(|(k, v)| (&k.full[node.len()], v)),
    )
}

/// Replaces the entries of the table's record set `node` (`t/0D`) by
/// `s`. The node stays when `s` is empty (REC-01 v1.2 V27).
pub(crate) fn write_table_set(m: &mut Items, node: &[Key], s: &RecordSet) {
    let doomed: Vec<ItemKey> = within(m, node).map(|(k, _)| k.clone()).collect();
    for k in doomed {
        m.remove(&k);
    }
    marker(m, node);
    for (k, v) in set_items(s) {
        m.insert(ItemKey::value(join(node, &[&k])), v);
    }
}

/// The items at `node` or below, from the ordered map (no full scan).
fn within<'a>(m: &'a Items, node: &'a [Key]) -> impl Iterator<Item = (&'a ItemKey, &'a Vec<u8>)> {
    m.range(ItemKey::marker(node.to_vec())..)
        .take_while(move |(k, _)| k.full.starts_with(node))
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
