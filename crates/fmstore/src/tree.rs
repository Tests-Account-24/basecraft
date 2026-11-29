//! STO-03b v1.0: key order, index pages, lookup, and building a tree.
//!
//! - Full keys are [`FullKey`]s; their `Ord` is the §2.1 rule.
//! - [`index_entries`]: an index page as (start, child page) entries
//!   (§2.3); [`lookup`]: the §2.6 descent from page 1 to a leaf;
//!   [`scan`]: every leaf entry in ascending order (§2.2).
//! - [`check_root`] and [`referenced_pages`]: the opening checks used by
//!   [`crate::header::Header::open`] (§2.7 answers 5 and 6).
//! - [`build`]: a whole file from sorted entries.
//!
//! Choices where the spec is silent are marked "spec silent".

use crate::header::{Damage, Header, HeaderError, PAGE_SIZE};
use crate::pages::{DATA_LEN, KIND_LEAF, PAGE_HEADER_LEN, Page, ROOT_PAGE, ascending};
use crate::stream::{
    EncodeError, Event, FileError, FullKey, Key, decode, decode_index, encode_event,
};

/// Sentinel mode `01`: from the start of the current path.
pub const SENTINEL_FROM: u8 = 0x01;
/// Sentinel mode `FF` 🔸: after the end of the current path.
pub const SENTINEL_AFTER: u8 = 0xFF;

/// Where an index entry's child starts (§2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// A real key: the child's first full key.
    Key(FullKey),
    /// A sentinel on `path`, mode [`SENTINEL_FROM`] or [`SENTINEL_AFTER`].
    Sentinel { path: Vec<Key>, mode: u8 },
}

impl Start {
    /// True when this start is ≤ `k` (§2.6 step 3). A `01` sentinel on P
    /// stands for P itself, the smallest full key that starts with P; an
    /// `FF` sentinel (🔸 reading) is ≤ every key above all keys starting
    /// with P.
    pub fn le(&self, k: &[Key]) -> bool {
        match self {
            Self::Key(s) => s.as_slice() <= k,
            Self::Sentinel { path, mode } if *mode == SENTINEL_FROM => path.as_slice() <= k,
            Self::Sentinel { path, .. } => k > path.as_slice() && !k.starts_with(path),
        }
    }

    /// The full key, or the sentinel's path.
    pub fn key(&self) -> &[Key] {
        match self {
            Self::Key(k) | Self::Sentinel { path: k, .. } => k,
        }
    }
}

/// One child entry of an index page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    pub start: Start,
    pub child: u32,
    /// Offset of the instruction in the page's data.
    pub offset: usize,
}

/// Decodes index page `page` (kind ≥ 1) into its child entries, in stream
/// order: each 4-byte value is a child page number, each sentinel too
/// (§2.3). Any other value, or a sentinel mode other than `01`/`FF`, is
/// damage (spec silent: "all index entries hold a page number").
pub fn index_entries(page: &Page<'_>) -> Result<Vec<IndexEntry>, FileError> {
    let n = page.number();
    let instrs = decode_index(page.data()).map_err(|error| FileError::Stream { page: n, error })?;
    let mut out = Vec::new();
    for i in instrs {
        let bad = FileError::Entry {
            page: n,
            offset: i.offset,
        };
        let (start, child) = match i.event {
            Event::Value { key, value, .. } => {
                let b: [u8; 4] = value.as_slice().try_into().map_err(|_| bad)?;
                let mut full = i.path;
                full.push(key);
                (Start::Key(full), u32::from_be_bytes(b))
            }
            Event::Sentinel { mode, page, .. } => {
                if mode != SENTINEL_FROM && mode != SENTINEL_AFTER {
                    return Err(bad);
                }
                (Start::Sentinel { path: i.path, mode }, page)
            }
            _ => continue,
        };
        out.push(IndexEntry {
            start,
            child,
            offset: i.offset,
        });
    }
    Ok(out)
}

/// A leaf page's entries: (full key, value), in stream order.
pub fn leaf_entries(page: &Page<'_>) -> Result<Vec<(FullKey, Vec<u8>)>, FileError> {
    let instrs = decode(page.data()).map_err(|error| FileError::Stream {
        page: page.number(),
        error,
    })?;
    Ok(instrs
        .into_iter()
        .filter_map(|i| match i.event {
            Event::Value { key, value, .. } => {
                let mut full = i.path;
                full.push(key);
                Some((full, value))
            }
            _ => None,
        })
        .collect())
}

/// The §2.6 lookup: from page 1, take the last index entry whose start is
/// ≤ (path, key), down to a leaf, then search the leaf. Every page on the
/// way is checked with [`Page::read`], and each child must have its
/// parent's kind minus 1 (§2.3). `Ok(None)` when the key is absent.
pub fn lookup(file: &[u8], path: &[Key], key: &[u8]) -> Result<Option<Vec<u8>>, FileError> {
    let mut full = path.to_vec();
    full.push(key.to_vec());
    let mut page = Page::read(file, ROOT_PAGE)?;
    while page.kind() != KIND_LEAF {
        let entries = index_entries(&page)?;
        let Some(e) = entries.iter().rev().find(|e| e.start.le(&full)) else {
            return Ok(None);
        };
        let child = Page::read(file, e.child)?;
        if child.kind().checked_add(1) != Some(page.kind()) {
            return Err(FileError::Level {
                page: child.number(),
                kind: child.kind(),
                expected: page.kind() - 1,
            });
        }
        page = child;
    }
    Ok(leaf_entries(&page)?
        .into_iter()
        .find(|(k, _)| *k == full)
        .map(|(_, v)| v))
}

/// Every leaf entry in ascending key order: page 2, then the previous
/// links (§2.2), each page checked with [`Page::read`].
pub fn scan(file: &[u8]) -> Result<Vec<(FullKey, Vec<u8>)>, FileError> {
    let mut out = Vec::new();
    for page in ascending(file) {
        out.extend(leaf_entries(&Page::read(file, page.number())?)?);
    }
    Ok(out)
}

/// Every child page named by the index, from page 1 down through the
/// index pages (§2.7 answer 5), possibly with pages that do not exist.
/// The children of a page of kind ≥ 2 are index pages and are read in
/// turn (§2.3); a missing one is listed, not read. Pages are read
/// unchecked (`Page::at`): only a stream that cannot be decoded is an
/// error.
pub fn referenced_pages(file: &[u8]) -> Result<Vec<u32>, FileError> {
    let (mut out, mut todo, mut seen) = (Vec::new(), vec![ROOT_PAGE], vec![ROOT_PAGE]);
    while let Some(p) = todo.pop() {
        let Some(page) = Page::at(file, p) else {
            continue;
        };
        for e in index_entries(&page)? {
            out.push(e.child);
            if page.kind() >= 2 && !seen.contains(&e.child) {
                seen.push(e.child);
                todo.push(e.child);
            }
        }
    }
    Ok(out)
}

impl From<FileError> for HeaderError {
    /// A missing page is *access permissions*; any other damage is *needs
    /// recovery* (STO-02 §2.5).
    fn from(e: FileError) -> Self {
        match e {
            FileError::Page(e) => e.into(),
            _ => Self::Damaged(Damage::NeedsRecovery),
        }
    }
}

/// The page-1 check of §2.7 answer 6, after STO-01/STO-02's own checks:
/// page 1 must decode as an index whose first instruction is a `01`
/// sentinel on the empty path (Z1), and that sentinel must name the page
/// with the lowest keys (Z3). Spec silent on how FileMaker tells the wrong
/// page; chosen: the named page must have kind (page 1's kind − 1), must
/// decode, and its last key must be below page 1's second entry. A named
/// page that is missing is left to the missing-pages check. The other
/// entries are not checked (Z2).
pub fn check_root(file: &[u8]) -> Result<(), HeaderError> {
    let recover = HeaderError::Damaged(Damage::NeedsRecovery);
    let root = Page::at(file, ROOT_PAGE).ok_or(recover)?;
    let entries = index_entries(&root).map_err(|_| recover)?;
    let first = entries.first().ok_or(recover)?;
    let sentinel = matches!(&first.start, Start::Sentinel { path, mode }
        if path.is_empty() && *mode == SENTINEL_FROM);
    if first.offset != 0 || !sentinel {
        return Err(recover);
    }
    let Some(child) = Page::at(file, first.child) else {
        return Ok(());
    };
    if child.kind().checked_add(1) != Some(root.kind()) {
        return Err(recover);
    }
    let last = if child.kind() == KIND_LEAF {
        leaf_entries(&child)
            .map_err(|_| recover)?
            .pop()
            .map(|e| e.0)
    } else {
        let e = index_entries(&child).map_err(|_| recover)?;
        e.last().map(|e| e.start.key().to_vec())
    };
    match (entries.get(1), last) {
        (Some(next), Some(last)) if next.start.le(&last) => Err(recover),
        _ => Ok(()),
    }
}

fn lcp(a: &[Key], b: &[Key]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

fn push(out: &mut Vec<u8>, key: &[u8], flags: u8) -> Result<(), EncodeError> {
    encode_event(
        out,
        &Event::Push {
            key: key.to_vec(),
            flags,
        },
    )
}

/// Leaf pages from sorted entries: greedy fill (spec silent on split
/// points, STO-03b §4), `40` pops between paths, each page restating the
/// path of its first entry. Returns (first full key, data) per page.
fn pack_leaves(entries: &[(FullKey, Vec<u8>)]) -> Result<Vec<(FullKey, Vec<u8>)>, EncodeError> {
    let mut pages: Vec<(FullKey, Vec<u8>)> = Vec::new();
    let mut path: &[Key] = &[];
    for (i, (full, value)) in entries.iter().enumerate() {
        let (key, p) = full.split_last().ok_or(EncodeError::BadEntry(i))?;
        let mut body = Vec::new();
        encode_event(
            &mut body,
            &Event::Value {
                key: key.clone(),
                value: value.clone(),
                flags: 0,
            },
        )?;
        let moves = |from: &[Key]| -> Result<Vec<u8>, EncodeError> {
            let c = lcp(from, p);
            let mut out = vec![0x40; from.len() - c];
            for k in &p[c..] {
                push(&mut out, k, 0)?;
            }
            out.extend_from_slice(&body);
            Ok(out)
        };
        if let Some((_, data)) = pages.last_mut() {
            let b = moves(path)?;
            if data.len() + b.len() <= DATA_LEN {
                data.extend_from_slice(&b);
                path = p;
                continue;
            }
        }
        let b = moves(&[])?;
        if b.len() > DATA_LEN {
            return Err(EncodeError::DoesNotFit);
        }
        pages.push((full.clone(), b));
        path = p;
    }
    if pages.is_empty() {
        pages.push((Vec::new(), Vec::new()));
    }
    Ok(pages)
}

/// One entry to write in an index page: the path, the key (`None` for a
/// sentinel of mode `mode`) and the child page.
struct Item<'a> {
    path: &'a [Key],
    key: Option<&'a Key>,
    mode: u8,
    child: u32,
}

impl Item<'_> {
    fn instr(&self, flags: u8) -> Result<Vec<u8>, EncodeError> {
        let mut out = Vec::new();
        let e = match self.key {
            None => Event::Sentinel {
                mode: self.mode,
                page: self.child,
                flags,
            },
            Some(k) => Event::Value {
                key: k.clone(),
                value: self.child.to_be_bytes().to_vec(),
                flags,
            },
        };
        encode_event(&mut out, &e)?;
        Ok(out)
    }
}

/// Index page data for `items`, popping with flags only (§2.3): after each
/// entry the path drops to its common prefix with the next entry's path,
/// and to empty after the last entry (spec silent; the page-1 example of
/// §2.3 pops to empty). A key is pushed with flags when, at the entry where
/// it is popped, its parent is popped too.
///
/// ponytail: O(n²) in the entries of one page (≤ a few hundred).
fn encode_index(items: &[Item<'_>]) -> Result<Vec<u8>, EncodeError> {
    let n = items.len();
    let t: Vec<usize> = (0..n)
        .map(|i| items.get(i + 1).map_or(0, |b| lcp(items[i].path, b.path)))
        .collect();
    let mut out = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let from = if i == 0 { 0 } else { t[i - 1] };
        for (j, k) in item.path.iter().enumerate().skip(from) {
            let m = (i..n).find(|&m| t[m] <= j).unwrap_or(n - 1);
            push(&mut out, k, if t[m] < j { 0xC0 } else { 0 })?;
        }
        let flags = if item.path.len() > t[i] { 0xC0 } else { 0 };
        out.extend_from_slice(&item.instr(flags)?);
    }
    Ok(out)
}

/// One index page's data for `entries` (§2.3), written as [`build`]
/// writes index pages: flags only, the path popped to empty at the end.
/// The §2.3 example of page 1 is written this way, so
/// `encode_index_page(&index_entries(&p)?)` gives back such a page.
pub fn encode_index_page(entries: &[IndexEntry]) -> Result<Vec<u8>, EncodeError> {
    let mut items = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        items.push(match &e.start {
            Start::Key(k) => {
                let (key, path) = k.split_last().ok_or(EncodeError::BadEntry(i))?;
                if key.is_empty() {
                    return Err(EncodeError::EmptyIndexKey);
                }
                Item {
                    path,
                    key: Some(key),
                    mode: 0,
                    child: e.child,
                }
            }
            Start::Sentinel { path, mode } => Item {
                path,
                key: None,
                mode: *mode,
                child: e.child,
            },
        });
    }
    encode_index(&items)
}

/// Greedy split of index items into pages (sizes do not depend on flags).
fn split_index(items: &[Item<'_>]) -> Result<Vec<std::ops::Range<usize>>, EncodeError> {
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut used = 0;
    for (i, item) in items.iter().enumerate() {
        let size = |from: &[Key]| -> Result<usize, EncodeError> {
            let mut b = Vec::new();
            for k in &item.path[lcp(from, item.path)..] {
                push(&mut b, k, 0)?;
            }
            Ok(b.len() + item.instr(0)?.len())
        };
        if let Some(r) = ranges.last_mut() {
            let s = size(items[i - 1].path)?;
            if used + s <= DATA_LEN {
                used += s;
                r.end = i + 1;
                continue;
            }
        }
        used = size(&[])?;
        if used > DATA_LEN {
            return Err(EncodeError::DoesNotFit);
        }
        ranges.push(i..i + 1);
    }
    Ok(ranges)
}

/// Builds a whole file from `entries` (full key, value), which must be
/// strictly increasing under §2.1, with no empty full key. Values longer
/// than a page must be sliced first ([`crate::stream::slice_value`]).
///
/// Layout (spec silent on all of it unless stated):
/// - leaf pages filled greedily, lowest keys in page 2 (§2.2), then pages
///   3, 4, … in ascending order; an empty file gets one empty leaf;
/// - each index level: one entry per child, its first full key, except a
///   `01` sentinel on the empty path for the lowest child (§2.6 writer);
///   pages filled greedily and numbered after the level below; levels are
///   added until one page holds them all, and that page is page 1, with
///   kind = its level (§2.3);
/// - each level's chain in descending order, the lowest page last (§2.5);
///   page 1 outside any chain, its 0x08 field N − 1 (STO-02 §2.2);
/// - every page stamped with the next value of `header`'s counter, and
///   page 0 written with the final counter and flag `AC` (STO-01).
pub fn build(mut header: Header, entries: &[(FullKey, Vec<u8>)]) -> Result<Vec<u8>, EncodeError> {
    for (i, (k, _)) in entries.iter().enumerate() {
        if k.is_empty() || (i > 0 && entries[i - 1].0 >= *k) {
            return Err(EncodeError::BadEntry(i));
        }
    }
    let leaves = pack_leaves(entries)?;
    let mut next_page = 2u32;
    // (pages of one level: number and data), from the leaves up.
    let mut levels: Vec<Vec<(u32, Vec<u8>)>> = Vec::new();
    let mut children: Vec<(FullKey, u32)> = Vec::new();
    let mut leaf_level = Vec::new();
    for (first, data) in leaves {
        children.push((first, next_page));
        leaf_level.push((next_page, data));
        next_page += 1;
    }
    levels.push(leaf_level);
    let root = loop {
        let mut items = Vec::new();
        for (i, (first, child)) in children.iter().enumerate() {
            let (key, path) = match (i, first.split_last()) {
                (0, _) | (_, None) => (None, &[][..]),
                (_, Some((k, p))) => (Some(k), p),
            };
            if key.is_some_and(Vec::is_empty) {
                return Err(EncodeError::EmptyIndexKey);
            }
            items.push(Item {
                path,
                key,
                mode: SENTINEL_FROM,
                child: *child,
            });
        }
        let ranges = split_index(&items)?;
        if ranges.len() == 1 {
            break encode_index(&items)?;
        }
        if ranges.len() >= items.len() {
            return Err(EncodeError::DoesNotFit);
        }
        let mut level = Vec::new();
        let mut up = Vec::new();
        for r in ranges {
            let it = &items[r.start];
            let mut first = it.path.to_vec();
            first.extend(it.key.cloned());
            up.push((first, next_page));
            level.push((next_page, encode_index(&items[r])?));
            next_page += 1;
        }
        levels.push(level);
        children = up;
    };
    let n = next_page as usize;
    let mut file = vec![0u8; n * PAGE_SIZE];
    let mut put = |number: u32, next: u32, prev: u32, kind: u16, data: &[u8], stamp: u32| {
        let p = &mut file[number as usize * PAGE_SIZE..][..PAGE_SIZE];
        p[4..8].copy_from_slice(&next.to_be_bytes());
        p[8..12].copy_from_slice(&prev.to_be_bytes());
        p[12..14].copy_from_slice(&kind.to_be_bytes());
        p[14..16].copy_from_slice(&((DATA_LEN - data.len()) as u16).to_be_bytes());
        p[16..20].copy_from_slice(&stamp.to_be_bytes());
        p[PAGE_HEADER_LEN..][..data.len()].copy_from_slice(data);
    };
    for (kind, level) in levels.iter().enumerate() {
        for (k, (number, data)) in level.iter().enumerate() {
            let next = if k == 0 { 0 } else { level[k - 1].0 };
            let prev = level.get(k + 1).map_or(0, |p| p.0);
            put(*number, next, prev, kind as u16, data, header.next_stamp());
        }
    }
    put(
        ROOT_PAGE,
        0,
        next_page - 1,
        levels.len() as u16,
        &root,
        header.next_stamp(),
    );
    header.close();
    file[..PAGE_SIZE].copy_from_slice(header.page());
    Ok(file)
}
