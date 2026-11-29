//! REC-03a v1.0: text index keys, index languages, and a field's index.
//!
//! - The index of field *f* of table *t* is `t/01/f` (§2.1): sub-index
//!   `00` ([`Sub::Whole`]) has one key per whole value, spaces included;
//!   `01` ([`Sub::Words`]) one key per word ([`words`]).
//! - Under a key node, an entry is a record id with an empty value, or a
//!   base (a multiple of 32) with n × 4 bytes of bitmap words, as in
//!   `t/0D` (§2.2): [`read_set`] / [`set_entries`].
//! - [`index_key`]: `01` + UTF-16BE for [`Lang::Unicode`]; `01` + the
//!   §4 primary weights for the weighted languages (case- and
//!   accent-insensitive, the German and Swedish tailorings from the
//!   table's *Differs* column); [`Lang::Default`] adds `0000` and the
//!   secondary bytes. A character outside the §4 table is
//!   [`KeyError::UnknownWeight`]: no weight is invented (REC-03b).
//! - Canonical normalization: a combining mark (the 13 accents whose
//!   secondary the table shows) joins the preceding character. When a
//!   table row has the base's primaries and that mark's secondary (the
//!   precomposed letter), that row is used, so `e` + U+0301 = `é` and
//!   `a` + U+0308 = `ä` (with its German / Swedish keys); otherwise the
//!   mark's secondary is added to the base (🔸 no such letter in §4). 🔸
//!   Several marks are not reordered by combining class.
//! - Keys hold at most [`KEY_MAX`] bytes; in the weighted languages a
//!   record with a truncated key is also listed under [`TRUNCATED`]
//!   (`FF80`). 🔸 [`Lang::Default`]: the whole key, secondaries included,
//!   is cut at 219 bytes.
//! - Opaque (🔸 §2.1, §5): the headers `t/01/f` keys `10` / `11` are kept
//!   as stored and not updated; the node `t/01/f/00/01` (key `8020`) is
//!   kept and skipped by [`read_index`]. `ﬁ` gave no entry in any
//!   language: it is [`KeyError::NotIndexed`] (unhandled).
//! - [`verify_index`]: a stored index against a rebuild (diagnostic only,
//!   never called on open: REC-03b §2.1).
//! - [`read_index`] / [`build_index`]: read, or rebuild from the records.
//!   The index language is the caller's, or W3 of the definition
//!   (SCH-03, [`crate::records::FieldInfo::from_catalog`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::record::record_of;
use crate::record::{field_key, parse_field_key};
use crate::records::RECORDS;
use crate::stream::{EncodeError, FileError, FullKey, Key};
use crate::tables::{
    Items, TABLES, commit, items, join, key_number, marker, parse_key_number, read_catalog,
};
use crate::tree::{ItemKey, ItemKind};
use crate::update::{Layout, UpdateError};

mod weights;

/// One row of the §4 table.
pub(crate) struct Row {
    c: char,
    /// Primary weights (Français = Anglais).
    p: &'static [u16],
    /// *Par défaut* secondary bytes.
    s: &'static [u8],
    /// Allemand, when it differs.
    de: Option<&'static [u16]>,
    /// Suédois, when it differs.
    sv: Option<&'static [u16]>,
}

/// The indexes' node under the table (`t/01`).
pub const INDEXES: u8 = 0x01;
/// Longest key, in bytes: `01` + 109 weights or code units (§2.4).
pub const KEY_MAX: usize = 219;
/// The extra key of the records whose key was truncated (§2.4).
pub const TRUNCATED: [u8; 2] = [0xFF, 0x80];
/// `ﬁ`: no index entry in any language (🔸 §2.3).
pub const NOT_INDEXED: char = '\u{FB01}';
/// The prefix of every key.
const PREFIX: u8 = 0x01;

/// The combining marks and their *Par défaut* secondary (§2.3, and the
/// precomposed letters of §4: macron `Ā`, breve `Ă`, dot `Ė`, double
/// acute `Ő`, caron `Č`, ogonek `Ą`).
const MARKS: &[(char, [u8; 2])] = &[
    ('\u{300}', [0x01, 0x16]),
    ('\u{301}', [0x01, 0x13]),
    ('\u{302}', [0x01, 0x1D]),
    ('\u{303}', [0x01, 0x2F]),
    ('\u{304}', [0x01, 0x3C]),
    ('\u{306}', [0x01, 0x18]),
    ('\u{307}', [0x01, 0x33]),
    ('\u{308}', [0x01, 0x28]),
    ('\u{30A}', [0x01, 0x24]),
    ('\u{30B}', [0x01, 0x2E]),
    ('\u{30C}', [0x01, 0x22]),
    ('\u{327}', [0x01, 0x37]),
    ('\u{328}', [0x01, 0x3A]),
];

/// An index language (§2.3). Français and Anglais are identical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lang {
    Unicode,
    French,
    English,
    German,
    Swedish,
    /// *Par défaut*.
    Default,
}

impl Lang {
    pub const ALL: [Self; 6] = [
        Self::Unicode,
        Self::French,
        Self::English,
        Self::German,
        Self::Swedish,
        Self::Default,
    ];

    /// Every language but [`Lang::Unicode`] uses the weight table.
    pub fn weighted(self) -> bool {
        self != Self::Unicode
    }
}

/// A sub-index (§2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sub {
    /// `00`: the whole value as one key.
    Whole,
    /// `01`: one key per word.
    Words,
}

impl Sub {
    pub fn byte(self) -> u8 {
        match self {
            Self::Whole => 0x00,
            Self::Words => 0x01,
        }
    }

    fn from_key(k: &[u8]) -> Option<Self> {
        match k {
            [0x00] => Some(Self::Whole),
            [0x01] => Some(Self::Words),
            _ => None,
        }
    }
}

/// Why a text has no key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    /// The character is not in the §4 table (REC-03b).
    UnknownWeight(char),
    /// 🔸 `ﬁ`: FileMaker Pro wrote no entry; not handled.
    NotIndexed(char),
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownWeight(c) => write!(f, "no observed weight for U+{:04X}", u32::from(*c)),
            Self::NotIndexed(c) => write!(f, "U+{:04X} is not indexed", u32::from(*c)),
        }
    }
}

impl std::error::Error for KeyError {}

/// One index key, and whether it was cut at [`KEY_MAX`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct IndexKey {
    pub key: Vec<u8>,
    pub truncated: bool,
}

fn row(c: char) -> Option<&'static Row> {
    let i = weights::ROWS.binary_search_by_key(&c, |r| r.c).ok()?;
    weights::ROWS.get(i)
}

fn mark(c: char) -> Option<&'static [u8; 2]> {
    MARKS.iter().find(|(m, _)| *m == c).map(|(_, s)| s)
}

/// The collation elements of `text`: per character, its row and its
/// secondary bytes, combining marks folded in (module doc).
fn elements(text: &str) -> Result<Vec<(&'static Row, Vec<u8>)>, KeyError> {
    let mut out: Vec<(&'static Row, Vec<u8>)> = Vec::new();
    for c in text.chars() {
        if c == NOT_INDEXED {
            return Err(KeyError::NotIndexed(c));
        }
        if let Some(m) = mark(c) {
            let Some((base, sec)) = out.last_mut() else {
                return Err(KeyError::UnknownWeight(c));
            };
            let composed = weights::ROWS.iter().find(|r| r.p == base.p && r.s == m);
            if let (Some(r), true) = (composed, sec.is_empty()) {
                *base = r;
            }
            sec.extend_from_slice(m);
            continue;
        }
        let r = row(c).ok_or(KeyError::UnknownWeight(c))?;
        out.push((r, r.s.to_vec()));
    }
    Ok(out)
}

/// The weighted key of `text` without the `01` prefix and untruncated:
/// the primaries, and for [`Lang::Default`] `0000` and the secondaries.
pub(crate) fn weight_bytes(text: &str, lang: Lang) -> Result<Vec<u8>, KeyError> {
    let els = elements(text)?;
    let mut out = Vec::with_capacity(2 * els.len());
    for (r, _) in &els {
        let p = match lang {
            Lang::German => r.de.unwrap_or(r.p),
            Lang::Swedish => r.sv.unwrap_or(r.p),
            _ => r.p,
        };
        p.iter()
            .for_each(|w| out.extend_from_slice(&w.to_be_bytes()));
    }
    if lang == Lang::Default {
        out.extend_from_slice(&[0, 0]);
        els.iter().for_each(|(_, s)| out.extend_from_slice(s));
    }
    Ok(out)
}

/// The key of one string (a whole value or one word), truncated.
fn key_of(text: &str, lang: Lang) -> Result<IndexKey, KeyError> {
    let mut key = vec![PREFIX];
    if lang.weighted() {
        key.extend(weight_bytes(text, lang)?);
    } else {
        if let Some(c) = text.chars().find(|&c| c == NOT_INDEXED) {
            return Err(KeyError::NotIndexed(c));
        }
        text.encode_utf16()
            .for_each(|u| key.extend_from_slice(&u.to_be_bytes()));
    }
    let truncated = key.len() > KEY_MAX;
    key.truncate(KEY_MAX);
    Ok(IndexKey { key, truncated })
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || mark(c).is_some()
}

/// The words of `text` (§2.4).
///
/// - [`Lang::Unicode`]: split on spaces (U+0020) only; 🔸 other white
///   space is not a separator.
/// - Weighted languages, 🔸 the full rule is not established: a word is a
///   run of letters, digits and combining marks; `,` and `/` between two
///   digits stay inside (`123,45`, `15/01/2024`), as does a `-` that
///   starts a word before a digit (`-3`). Every other character
///   separates (spaces, and hyphens, apostrophes and full stops between
///   letters), so a word of punctuation only never appears (`C++` → `C`).
pub fn words(text: &str, lang: Lang) -> Vec<&str> {
    if !lang.weighted() {
        return text.split(' ').filter(|w| !w.is_empty()).collect();
    }
    let cs: Vec<(usize, char)> = text.char_indices().collect();
    let digit = |i: usize| cs.get(i).is_some_and(|&(_, c)| c.is_numeric());
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, &(b, c)) in cs.iter().enumerate() {
        let inside = word_char(c)
            || (matches!(c, ',' | '/') && start.is_some() && i > 0 && digit(i - 1) && digit(i + 1))
            || (c == '-' && start.is_none() && digit(i + 1));
        if inside {
            start.get_or_insert(b);
        } else if let Some(s) = start.take() {
            out.push(&text[s..b]);
        }
    }
    if let Some(s) = start {
        out.push(&text[s..]);
    }
    out
}

/// The keys of `text` in sub-index `sub`: one for [`Sub::Whole`] (none
/// for an empty text), one per [`words`] entry for [`Sub::Words`], in
/// order, repeats kept.
pub fn index_key(text: &str, lang: Lang, sub: Sub) -> Result<Vec<IndexKey>, KeyError> {
    match sub {
        Sub::Whole if text.is_empty() => Ok(Vec::new()),
        Sub::Whole => Ok(vec![key_of(text, lang)?]),
        Sub::Words => words(text, lang)
            .into_iter()
            .map(|w| key_of(w, lang))
            .collect(),
    }
}

/// A field's index: (sub-index, key) → record ids.
pub type Index = BTreeMap<(Sub, Key), BTreeSet<u32>>;

/// The (sub-index, key) pairs a record whose value is `text` is listed
/// under, [`TRUNCATED`] included.
pub fn value_keys(text: &str, lang: Lang) -> Result<BTreeSet<(Sub, Key)>, KeyError> {
    let mut out = BTreeSet::new();
    for sub in [Sub::Whole, Sub::Words] {
        for k in index_key(text, lang, sub)? {
            if k.truncated && lang.weighted() {
                out.insert((sub, TRUNCATED.to_vec()));
            }
            out.insert((sub, k.key));
        }
    }
    Ok(out)
}

/// The record ids of bitmap words `words` (4-byte big-endian) starting at
/// id `base`: word *j*, bit *i* = `base + 32 j + i`. `None` when the length
/// is not a multiple of 4.
pub fn bitmap_ids(base: u32, words: &[u8]) -> Option<Vec<u32>> {
    let (chunks, rest) = words.as_chunks::<4>();
    if !rest.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for (j, w) in chunks.iter().enumerate() {
        let w = u32::from_be_bytes(*w);
        let at = base + 32 * j as u32;
        out.extend((0..32).filter(|i| w >> i & 1 == 1).map(|i| at + i));
    }
    Some(out)
}

/// The bitmap words of `ids` from `base` (a multiple of 32, ≤ every id),
/// up to the word of the highest id.
pub fn bitmap_words(base: u32, ids: &BTreeSet<u32>) -> Vec<u8> {
    let Some(&max) = ids.last() else {
        return Vec::new();
    };
    let mut out = vec![0u8; ((max - base) / 32 + 1) as usize * 4];
    for &id in ids {
        let off = id - base;
        out[(off / 32 * 4 + 3 - off % 32 / 8) as usize] |= 1 << (off % 8);
    }
    out
}

/// The record set of a key node's entries (entry key → value).
pub fn read_set<'a>(
    entries: impl IntoIterator<Item = (&'a Key, &'a Vec<u8>)>,
) -> Option<BTreeSet<u32>> {
    let mut out = BTreeSet::new();
    for (k, v) in entries {
        let n = parse_key_number(k)?;
        if v.is_empty() {
            out.insert(n);
        } else if n.is_multiple_of(32) {
            out.extend(bitmap_ids(n, v)?);
        } else {
            return None;
        }
    }
    Some(out)
}

/// The entries of a record set. 🔸 How FileMaker Pro splits a set is not
/// given; chosen: one record → its id with an empty value; more → one
/// bitmap from the 32-multiple at or below the lowest id.
pub fn set_entries(ids: &BTreeSet<u32>) -> Vec<(Key, Vec<u8>)> {
    let (Some(&lo), Some(&hi)) = (ids.first(), ids.last()) else {
        return Vec::new();
    };
    if lo == hi {
        return key_number(lo)
            .map(|k| (k, Vec::new()))
            .into_iter()
            .collect();
    }
    let base = lo / 32 * 32;
    key_number(base)
        .map(|k| (k, bitmap_words(base, ids)))
        .into_iter()
        .collect()
}

/// Why an index operation failed. The file is unchanged, except after
/// [`IndexError::Update`] (🔸 STO-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexError {
    NoTable(u32),
    /// A value of this record has no key.
    Key(u32, KeyError),
    /// An index entry REC-03a does not describe.
    BadEntry(FullKey),
    File(FileError),
    Encode(EncodeError),
    Update(UpdateError),
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTable(t) => write!(f, "no table {t}"),
            Self::Key(r, e) => write!(f, "record {r}: {e}"),
            Self::BadEntry(k) => write!(f, "unexpected index entry at {k:02X?}"),
            Self::File(e) => e.fmt(f),
            Self::Encode(e) => e.fmt(f),
            Self::Update(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for IndexError {}

impl From<FileError> for IndexError {
    fn from(e: FileError) -> Self {
        Self::File(e)
    }
}

impl From<EncodeError> for IndexError {
    fn from(e: EncodeError) -> Self {
        Self::Encode(e)
    }
}

impl From<UpdateError> for IndexError {
    fn from(e: UpdateError) -> Self {
        Self::Update(e)
    }
}

fn table_key(file: &[u8], table: u32) -> Result<Key, IndexError> {
    let known = read_catalog(file, &TABLES)?.entries.contains_key(&table);
    match (known, key_number(table)) {
        (true, Some(k)) => Ok(k),
        _ => Err(IndexError::NoTable(table)),
    }
}

/// `t/01/f`.
pub(crate) fn field_node(t: &Key, field: u16) -> Result<FullKey, EncodeError> {
    Ok(vec![t.clone(), vec![INDEXES], field_key(field, 1)?])
}

/// The opaque node `t/01/f/00/01` (key `8020`).
fn opaque(rel: &[Key]) -> bool {
    rel.len() >= 2 && rel[0] == [0x00] && rel[1] == [0x01]
}

/// The key-node items of index `node` (the opaque node excepted).
fn key_items<'a>(
    m: &'a Items,
    node: &'a [Key],
) -> impl Iterator<Item = (&'a ItemKey, &'a Vec<u8>)> {
    m.iter().filter(move |(k, _)| {
        k.full.len() > node.len() + 1
            && k.full.starts_with(node)
            && Sub::from_key(&k.full[node.len()]).is_some()
            && !opaque(&k.full[node.len()..])
    })
}

pub(crate) fn read_from(m: &Items, node: &[Key]) -> Result<Index, IndexError> {
    let mut raw: BTreeMap<(Sub, Key), BTreeMap<Key, Vec<u8>>> = BTreeMap::new();
    for (k, v) in key_items(m, node) {
        let rel = &k.full[node.len()..];
        let sub = Sub::from_key(&rel[0]).ok_or_else(|| IndexError::BadEntry(k.full.clone()))?;
        match (k.kind, rel.len()) {
            (ItemKind::Marker, 2) => {
                raw.entry((sub, rel[1].clone())).or_default();
            }
            (ItemKind::Value, 3) => {
                raw.entry((sub, rel[1].clone()))
                    .or_default()
                    .insert(rel[2].clone(), v.clone());
            }
            _ => return Err(IndexError::BadEntry(k.full.clone())),
        }
    }
    raw.into_iter()
        .map(|((sub, key), entries)| {
            let full = join(node, &[&[sub.byte()], &key]);
            let set = read_set(&entries).ok_or(IndexError::BadEntry(full))?;
            Ok(((sub, key), set))
        })
        .filter(|r| !matches!(r, Ok((_, s)) if s.is_empty()))
        .collect()
}

/// Replaces the key nodes of index `node` in `m` by `idx`; the headers
/// and the opaque node stay. Every node gets its marker.
pub(crate) fn write_to(m: &mut Items, node: &[Key], idx: &Index) {
    let doomed: Vec<ItemKey> = key_items(m, node).map(|(k, _)| k.clone()).collect();
    doomed.iter().for_each(|k| {
        m.remove(k);
    });
    for p in 1..=node.len() {
        marker(m, &node[..p]);
    }
    for ((sub, key), ids) in idx.iter().filter(|(_, s)| !s.is_empty()) {
        let s = join(node, &[&[sub.byte()]]);
        marker(m, &s);
        let at = join(&s, &[key]);
        marker(m, &at);
        for (ek, v) in set_entries(ids) {
            m.insert(ItemKey::value(join(&at, &[&ek])), v);
        }
    }
}

/// Whether `m` holds anything at `node`.
pub(crate) fn exists(m: &Items, node: &[Key]) -> bool {
    m.keys().any(|k| k.full.starts_with(node))
}

/// The index of `values` (record id → texts) in `lang`.
pub(crate) fn index_of<'a>(
    values: impl IntoIterator<Item = (u32, &'a str)>,
    lang: Lang,
) -> Result<Index, IndexError> {
    let mut idx = Index::new();
    for (id, text) in values {
        for k in value_keys(text, lang).map_err(|e| IndexError::Key(id, e))? {
            idx.entry(k).or_default().insert(id);
        }
    }
    Ok(idx)
}

/// Reads the index of `field` in `table`: (sub-index, key) → records.
/// Empty when the field has no index.
pub fn read_index(file: &[u8], table: u32, field: u16) -> Result<Index, IndexError> {
    let t = table_key(file, table)?;
    read_from(&items(file)?, &field_node(&t, field)?)
}

/// The index of `field` rebuilt from the records' values in `m` (every
/// repetition), in `lang`.
pub(crate) fn rebuild(m: &Items, t: &Key, field: u16, lang: Lang) -> Result<Index, IndexError> {
    let recs = join(std::slice::from_ref(t), &[&[RECORDS]]);
    let ids: BTreeSet<u32> = m
        .keys()
        .filter(|k| k.full.len() > recs.len() && k.full.starts_with(&recs))
        .filter_map(|k| parse_key_number(&k.full[recs.len()]))
        .collect();
    let mut texts: Vec<(u32, String)> = Vec::new();
    for id in ids {
        let path = join(&recs, &[&key_number(id).unwrap_or_default()]);
        if let Some(reps) = record_of(m, &path).fields.remove(&field) {
            texts.extend(reps.into_values().map(|s| (id, s)));
        }
    }
    index_of(texts.iter().map(|(i, s)| (*i, s.as_str())), lang)
}

/// Rebuilds the index of `field` in `table` from the records' values (every
/// repetition), in `lang`. A value without a key ([`KeyError`]) is
/// refused and nothing is written. The headers `10` / `11` are not
/// updated (🔸), nor W4 (the caller's [`crate::fields::set_options`]).
pub fn build_index(
    file: &mut Vec<u8>,
    table: u32,
    field: u16,
    lang: Lang,
    layout: Layout,
) -> Result<(), IndexError> {
    let t = table_key(file, table)?;
    let node = field_node(&t, field)?;
    let before = items(file)?;
    let idx = rebuild(&before, &t, field, lang)?;
    let mut m = before.clone();
    write_to(&mut m, &node, &idx);
    commit(file, &before, &m, layout)?;
    Ok(())
}

/// What [`verify_index`] found, as (sub-index, key) → record ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexDiff {
    /// In a rebuild, not stored: a whole missing key (absent from the
    /// stored index), or the ids missing under a stored key.
    pub missing: Index,
    /// Stored, not in a rebuild: a whole extra key, or extra ids.
    pub extra: Index,
}

impl IndexDiff {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.extra.is_empty()
    }
}

/// Keeps only the sub-indexes `subs` of `idx` (W4 flags them: a word-only
/// index, as FileMaker Pro rebuilds in REC-03b I3, gets no `00`); all of
/// them when `subs` is empty (an index on disk with no flag).
pub(crate) fn keep_subs(idx: &mut Index, subs: &[Sub]) {
    if !subs.is_empty() {
        idx.retain(|(s, _), _| subs.contains(s));
    }
}

/// `a` − `b`, key by key; keys left with no id are dropped.
fn minus(a: &Index, b: &Index) -> Index {
    a.iter()
        .map(|(k, ids)| (k.clone(), b.get(k).map_or_else(|| ids.clone(), |o| ids - o)))
        .filter(|(_, s)| !s.is_empty())
        .collect()
}

/// Diagnostic for tests and tools only: the stored index of `field`
/// against a rebuild in `lang`. REC-03b §2.1: FileMaker Pro never checks
/// an index against the data, and neither does the reader: nothing calls
/// this on open. A field without an index on disk reads as empty, so
/// every rebuilt key is missing. A value without a key is
/// [`IndexError::Key`].
pub fn verify_index(
    file: &[u8],
    table: u32,
    field: u16,
    lang: Lang,
) -> Result<IndexDiff, IndexError> {
    let t = table_key(file, table)?;
    let m = items(file)?;
    let stored = read_from(&m, &field_node(&t, field)?)?;
    let mut built = rebuild(&m, &t, field, lang)?;
    keep_subs(
        &mut built,
        &crate::fields::flagged_subs(&m, &t, u32::from(field)),
    );
    Ok(IndexDiff {
        missing: minus(&built, &stored),
        extra: minus(&stored, &built),
    })
}

/// The fields of `table` that have an index on disk whose language
/// `langs` does not give (an [`crate::options::IndexLang::Other`] code, or
/// a field the caller left out). The record writer drops such an index
/// when it changes one of the field's values (REC-03b §2.2,
/// [`crate::records`]); every given language is maintained, exactly or
/// by dropping.
pub fn unmaintained_indexes(
    file: &[u8],
    table: u32,
    langs: &BTreeMap<u16, Lang>,
) -> Result<Vec<u16>, IndexError> {
    let t = table_key(file, table)?;
    Ok(indexed_fields(&items(file)?, &t)
        .into_iter()
        .filter(|f| !langs.contains_key(f))
        .collect())
}

/// The fields with anything under `t/01`.
pub(crate) fn indexed_fields(m: &Items, t: &Key) -> BTreeSet<u16> {
    let pre = vec![t.clone(), vec![INDEXES]];
    m.keys()
        .filter(|k| k.full.len() > pre.len() && k.full.starts_with(&pre))
        .filter_map(|k| parse_field_key(&k.full[pre.len()]))
        .filter(|&(_, rep)| rep == 1)
        .map(|(f, _)| f)
        .collect()
}
