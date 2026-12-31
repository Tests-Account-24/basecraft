//! STO-03c v1.0: the page-layout rules, writing a whole tree, and changing
//! a file in place as FileMaker does.
//!
//! - [`put`] / [`delete`]: insert, replace or delete one leaf item. Only
//!   the leaves around the change are rewritten, with the index pages that
//!   point to them (splits and merges stay near the change); new pages are
//!   appended; freed pages are filled at once with the last pages of the
//!   file, which is truncated (§2.4). Every written page gets a distinct
//!   stamp, the last one equal to the new counter. [`apply`]: many items
//!   at once (a record commit, a catalog edit), in one write.
//! - [`check_layout`]: the reader-side check of rules 1–5 (§2.2), each
//!   violation reported with the outcome the spec observed.
//! - [`Layout`]: how full the writer fills pages (any filling is allowed,
//!   §2.3).
//!
//! Choices where the spec is silent are marked "spec silent".

use std::collections::{BTreeMap, BTreeSet};

use crate::header::{Damage, Header, HeaderError, PAGE_SIZE};
use crate::pages::{DATA_LEN, KIND_LEAF, PAGE_HEADER_LEN, Page, ROOT_PAGE, page_count};
use crate::stream::{
    EncodeError, Event, FileError, Instr, Key, decode, decode_index, encode_event, end_path,
    restated_path,
};
use crate::tree::{
    IndexEntry, Item, ItemKey, ItemKind, Start, child_page, encode_entries, entries_of, has_item,
    index_entries, lcp, leaf_items, push, split_entries, stream_items,
};

/// Page filling targets, in data bytes (§2.3: any filling is allowed). A
/// page holding a single item or entry may exceed them, up to 4 076 bytes.
/// A page written below a quarter of its target is merged with a
/// neighbour (spec silent on the threshold, 🔸 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub leaf: usize,
    pub index: usize,
}

impl Default for Layout {
    /// Full pages.
    fn default() -> Self {
        Self {
            leaf: DATA_LEN,
            index: DATA_LEN,
        }
    }
}

/// Why [`put`] or [`delete`] was refused. The file is then unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// The file does not open ([`Header::open`]).
    Open(HeaderError),
    /// A page needed by the change cannot be read.
    File(FileError),
    /// The new layout cannot be written (an item too large for a page, a
    /// marker with a value, an empty full key …).
    Encode(EncodeError),
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Open(e) => e.fmt(f),
            Self::File(e) => e.fmt(f),
            Self::Encode(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for UpdateError {}

impl From<HeaderError> for UpdateError {
    fn from(e: HeaderError) -> Self {
        Self::Open(e)
    }
}
impl From<FileError> for UpdateError {
    fn from(e: FileError) -> Self {
        Self::File(e)
    }
}
impl From<EncodeError> for UpdateError {
    fn from(e: EncodeError) -> Self {
        Self::Encode(e)
    }
}

/// What a change wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Written {
    /// The pages 1 … N−1 whose bytes changed, in ascending order, which is
    /// also their stamp order. Page 0 is written too when this is not
    /// empty.
    pub pages: Vec<u32>,
    /// Existing pages moved into freed slots: (from, to), §2.4.
    pub moved: Vec<(u32, u32)>,
}

/// Inserts or replaces leaf item `key` with `value` (empty for a marker).
/// Nothing is written when the item already holds `value`.
pub fn put(
    file: &mut Vec<u8>,
    key: ItemKey,
    value: Vec<u8>,
    layout: Layout,
) -> Result<Written, UpdateError> {
    apply(file, &Changes::from([(key, Some(value))]), layout)
}

/// Deletes leaf item `key`. Nothing is written when it is absent.
pub fn delete(file: &mut Vec<u8>, key: &ItemKey, layout: Layout) -> Result<Written, UpdateError> {
    apply(file, &Changes::from([(key.clone(), None)]), layout)
}

/// Leaf items to put (`Some` value, empty for a marker) or delete (`None`).
pub type Changes = BTreeMap<ItemKey, Option<Vec<u8>>>;

/// [`put`] and [`delete`] for many items in one write: each leaf that
/// holds, or would hold, a changed item is rewritten with its neighbours
/// as for one change, run by run from the highest leaf down (a run that
/// reaches a lower leaf with changes takes them along); then the root,
/// the compaction and page 0 once. An end left open ([`closed`]) is closed
/// too; otherwise nothing is written when no item changes.
pub fn apply(
    file: &mut Vec<u8>,
    changes: &Changes,
    layout: Layout,
) -> Result<Written, UpdateError> {
    for (i, (key, value)) in changes.iter().enumerate() {
        let bad = match (key.kind, value) {
            (ItemKind::Marker, Some(v)) => !v.is_empty(),
            (ItemKind::Value, Some(_)) => key.full.is_empty(),
            (_, None) => false,
        };
        if bad {
            return Err(EncodeError::BadEntry(i).into());
        }
    }
    change(file, changes, layout)
}

/// [`apply`] for a writer of file content: the nodes above a put item are
/// declared when they are not yet. FileMaker's consistency check refuses a
/// page with an item below a node that has no marker (error 805).
pub fn commit(
    file: &mut Vec<u8>,
    changes: &Changes,
    layout: Layout,
) -> Result<Written, UpdateError> {
    let mut all = Changes::new();
    // Keys come sorted: the nodes shared with the previous one are done.
    let mut done: &[Key] = &[];
    for (key, _) in changes.iter().filter(|(_, v)| v.is_some()) {
        let known = lcp(done, key.path());
        done = key.path();
        for n in known + 1..=key.path().len() {
            let node = ItemKey::marker(key.path()[..n].to_vec());
            if !matches!(changes.get(&node), Some(Some(_))) && !has_item(file, &node)? {
                all.insert(node, Some(Vec::new()));
            }
        }
    }
    if all.is_empty() {
        return apply(file, changes, layout);
    }
    for (k, v) in changes {
        all.entry(k.clone()).or_insert_with(|| v.clone());
    }
    apply(file, &all, layout)
}

/// Declares the nodes `file` uses without a marker
/// ([`crate::tree::undeclared_nodes`]: BaseCraft 0.1.0 and 0.1.1 left some
/// out), in place, and closes the end of the file ([`closed`]). Returns the
/// number of nodes.
pub fn declare(file: &mut Vec<u8>, layout: Layout) -> Result<usize, UpdateError> {
    let nodes = crate::tree::undeclared_nodes(file)?;
    let changes: Changes = nodes
        .into_iter()
        .map(|(_, node)| (node, Some(Vec::new())))
        .collect();
    // (Without a change, only an open end is written.)
    apply(file, &changes, layout)?;
    Ok(changes.len())
}

/// One page of the tree being rewritten.
#[derive(Debug, Clone, Default)]
struct Node {
    /// Its number (before compaction).
    page: u32,
    /// The page whose data it keeps, unchanged but for the child fields of
    /// an index page; `None` for new data.
    orig: Option<u32>,
    /// New leaf data.
    data: Vec<u8>,
    /// An index page's entries, and for an unchanged one the offset of each
    /// child field in its data.
    entries: Vec<(Start, u32)>,
    fields: Vec<usize>,
}

/// The tree: `levels[0]` the leaves, … `levels[top]` = [page 1], each level
/// in ascending key order. The entries of level k + 1, concatenated, name
/// the pages of level k in order.
struct Tree {
    levels: Vec<Vec<Node>>,
    /// Next page number to append.
    next: u32,
    freed: Vec<u32>,
    /// Leaves with data that no index entry names, now and once written: a
    /// commit cut by a crash leaves some, damage too. Kept for Recover.
    lost: Vec<(u32, u32)>,
}

/// Offset of an entry's 4-byte child page number in its page's data.
fn child_field(e: &IndexEntry) -> usize {
    match &e.start {
        Start::Sentinel { .. } => e.offset + 3,
        Start::Key(k) => {
            let n = k.last().map_or(0, Vec::len);
            e.offset + 1 + usize::from(!(1..=3).contains(&n)) + n
        }
    }
}

/// An index page as a node that keeps its data, child fields patched in
/// place; a page not in the shortest forms (rule 5), whose child fields
/// are not where [`child_field`] puts them, is re-encoded from its entries
/// instead (spec silent on such pages; patching would corrupt them).
fn index_node(p: &Page<'_>) -> Result<Node, FileError> {
    let es = index_entries(p)?;
    let fields: Vec<usize> = es.iter().map(child_field).collect();
    let d = p.data();
    let kept = fields
        .iter()
        .zip(&es)
        .all(|(&f, e)| d.get(f..f + 4) == Some(&e.child.to_be_bytes()[..]));
    Ok(Node {
        page: p.number(),
        orig: kept.then_some(p.number()),
        fields,
        entries: es.into_iter().map(|e| (e.start, e.child)).collect(),
        ..Node::default()
    })
}

impl Tree {
    /// Reads the whole index (not the leaves).
    ///
    /// ponytail: reads every index page on each change, about one page in
    /// 80; a cached tree would avoid it if changes come in bulk.
    fn load(file: &[u8]) -> Result<Self, FileError> {
        let root = Page::read(file, ROOT_PAGE)?;
        let top = usize::from(root.kind());
        let mut levels = vec![Vec::new(); top + 1];
        levels[top].push(index_node(&root)?);
        let mut seen = vec![false; page_count(file)];
        for k in (0..top).rev() {
            let mut level = Vec::new();
            for parent in &levels[k + 1] {
                let pp = Page::read(file, parent.page)?;
                for &(_, c) in &parent.entries {
                    let p = child_page(file, &pp, c)?;
                    if std::mem::replace(&mut seen[c as usize], true) {
                        return Err(FileError::Shared { page: c });
                    }
                    level.push(if k == 0 {
                        Node {
                            page: c,
                            orig: Some(c),
                            ..Node::default()
                        }
                    } else {
                        index_node(&p)?
                    });
                }
            }
            levels[k] = level;
        }
        let lost = (2..page_count(file) as u32)
            .filter(|&p| !seen[p as usize])
            .filter(|&p| Page::at(file, p).is_some_and(|x| x.lost_leaf()));
        Ok(Self {
            levels,
            next: page_count(file) as u32,
            freed: Vec::new(),
            lost: lost.map(|p| (p, p)).collect(),
        })
    }

    fn top(&self) -> usize {
        self.levels.len() - 1
    }

    /// The separators of level k's pages, in order.
    fn seps(&self, k: usize) -> Vec<(Start, u32)> {
        self.levels[k + 1]
            .iter()
            .flat_map(|n| n.entries.iter().cloned())
            .collect()
    }

    fn alloc(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    /// Replaces pages `a..b` of level k with `new` (separator, node): the
    /// old numbers are reused in order, extra pages are appended, unused
    /// ones freed. The lowest page of a level gets the empty sentinel
    /// (rule 3). Returns the parent entries for the new pages.
    fn replace(
        &mut self,
        k: usize,
        a: usize,
        b: usize,
        new: Vec<(Start, Node)>,
    ) -> Vec<(Start, u32)> {
        let mut old: Vec<u32> = self.levels[k][a..b].iter().map(|n| n.page).collect();
        old.reverse();
        let mut nodes = Vec::new();
        let mut entries = Vec::new();
        for (i, (start, mut node)) in new.into_iter().enumerate() {
            node.page = old.pop().unwrap_or_else(|| self.alloc());
            entries.push((
                if a == 0 && i == 0 {
                    Start::LOWEST
                } else {
                    start
                },
                node.page,
            ));
            nodes.push(node);
        }
        self.freed.extend(old);
        self.levels[k].splice(a..b, nodes);
        entries
    }
}

fn leaf_node(data: Vec<u8>) -> Node {
    Node {
        data,
        ..Node::default()
    }
}

fn index_new(entries: Vec<(Start, u32)>) -> Node {
    Node {
        entries,
        ..Node::default()
    }
}

/// Pops from `from`, then pushes to `to`.
fn moves(out: &mut Vec<u8>, from: &[Key], to: &[Key]) -> Result<(), EncodeError> {
    let c = lcp(from, to);
    out.resize(out.len() + from.len() - c, 0x40);
    for k in &to[c..] {
        push(out, k, 0)?;
    }
    Ok(())
}

/// The instruction of one item in the shortest form (rule 5).
fn item_bytes(k: &ItemKey, v: &[u8]) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    match k.kind {
        ItemKind::Marker => out.push(0x80),
        ItemKind::Value => {
            let (key, _) = k.full.split_last().ok_or(EncodeError::BadEntry(0))?;
            if key.is_empty() && v.len() == 4 {
                return Err(EncodeError::SentinelInLeaf);
            }
            encode_event(
                &mut out,
                &Event::Value {
                    key: key.clone(),
                    value: v.to_vec(),
                    flags: 0,
                },
            )?;
        }
    }
    Ok(out)
}

/// Leaf pages for `items` (in order), each with the separator of its first
/// item (rule 1). Each page restates exactly the path of its first item;
/// before the next page it pops down to the common prefix with the next
/// item's path, or with `after` (the path the following page restates)
/// after the last item (rule 2, the tested practice). Without `after` the
/// last page is the file's last one: it closes every level and the root
/// ([`closed`]). Pages are filled up to `cap` bytes; a page with a single
/// item may use the whole data area.
pub(crate) fn pack_leaves(
    items: &[Item],
    after: Option<&[Key]>,
    cap: usize,
) -> Result<Vec<(Start, Vec<u8>)>, EncodeError> {
    let mut pages: Vec<(Start, Vec<u8>)> = Vec::new();
    let mut path: &[Key] = &[];
    for (i, (k, v)) in items.iter().enumerate() {
        let p = k.path();
        let body = item_bytes(k, v)?;
        let next = items.get(i + 1).map(|n| n.0.path()).or(after);
        let tail = next.map_or(p.len() + 1, |n| p.len() - lcp(p, n));
        if let Some((_, data)) = pages.last_mut() {
            let mut b = Vec::new();
            moves(&mut b, path, p)?;
            b.extend_from_slice(&body);
            if data.len() + b.len() + tail <= cap {
                data.extend_from_slice(&b);
                path = p;
                continue;
            }
            data.resize(data.len() + path.len() - lcp(path, p), 0x40);
        }
        if k.kind == ItemKind::Value && k.full.last().is_some_and(Vec::is_empty) {
            return Err(EncodeError::EmptyIndexKey);
        }
        let mut data = Vec::new();
        moves(&mut data, &[], p)?;
        data.extend_from_slice(&body);
        if data.len() + tail > DATA_LEN {
            return Err(EncodeError::DoesNotFit);
        }
        pages.push((k.start(), data));
        path = p;
    }
    if let Some((_, data)) = pages.last_mut() {
        let tail = after.map_or(path.len() + 1, |n| path.len() - lcp(path, n));
        data.resize(data.len() + tail, 0x40);
    }
    Ok(pages)
}

/// Whether the file's last leaf, `instrs`, closes every level it opened and
/// then the root, with one `40` more, as in all 66 FileMaker templates.
/// BaseCraft up to 0.1.5 left these out, and FileMaker then put the next
/// branch it added at the end of the file below the last open node.
fn closed(instrs: &[Instr]) -> bool {
    let pops = |i: &&Instr| i.event == Event::Pop;
    let n = instrs.iter().rev().take_while(pops).count();
    instrs.is_empty() || n > end_path(&instrs[..instrs.len() - n]).len()
}

/// An index page's (start, child page) entries.
type Entries = Vec<(Start, u32)>;

/// Index pages for `entries`, each with its first entry as separator.
fn pack_index(entries: &[(Start, u32)], cap: usize) -> Result<Vec<(Start, Entries)>, EncodeError> {
    Ok(split_entries(entries, cap)?
        .into_iter()
        .map(|r| (entries[r.start].0.clone(), entries[r].to_vec()))
        .collect())
}

/// Adds the levels above `entries` (the separators of the pages of the top
/// level) until one page holds them; that page is page 1.
fn grow(t: &mut Tree, mut entries: Vec<(Start, u32)>, cap: usize) -> Result<(), EncodeError> {
    loop {
        let pages = pack_index(&entries, cap)?;
        if pages.len() == 1 {
            let mut root = index_new(entries);
            root.page = ROOT_PAGE;
            t.levels.push(vec![root]);
            return Ok(());
        }
        if pages.len() >= entries.len() {
            return Err(EncodeError::DoesNotFit);
        }
        let mut level = Vec::new();
        entries = Vec::new();
        for (start, es) in pages {
            let mut node = index_new(es);
            node.page = t.alloc();
            entries.push((start, node.page));
            level.push(node);
        }
        t.levels.push(level);
    }
}

/// [`crate::tree::build_items`].
pub(crate) fn build(
    mut header: Header,
    items: &[Item],
    layout: Layout,
) -> Result<Vec<u8>, EncodeError> {
    for (i, (k, v)) in items.iter().enumerate() {
        let bad = match k.kind {
            ItemKind::Marker => !v.is_empty(),
            ItemKind::Value => k.full.is_empty(),
        };
        if bad || (i > 0 && items[i - 1].0 >= *k) {
            return Err(EncodeError::BadEntry(i));
        }
    }
    let mut pages = pack_leaves(items, None, layout.leaf)?;
    if pages.is_empty() {
        pages.push((Start::LOWEST, Vec::new()));
    }
    let mut t = Tree {
        levels: vec![Vec::new()],
        next: 2,
        freed: Vec::new(),
        lost: Vec::new(),
    };
    let new = pages.into_iter().map(|(s, d)| (s, leaf_node(d))).collect();
    let entries = t.replace(0, 0, 0, new);
    grow(&mut t, entries, layout.index)?;
    let n = t.next as usize;
    Ok(write(&t, &mut header, &[], n)?.0)
}

/// The items and decoded stream of leaf `i` of the tree: its page in
/// `file`, or the data an earlier run of the same write gave it.
fn leaf(t: &Tree, file: &[u8], i: usize) -> Result<(Vec<Item>, Vec<Instr>), FileError> {
    let node = &t.levels[0][i];
    let (page, data) = match node.orig {
        Some(p) => (p, Page::read(file, p)?.data()),
        None => (node.page, node.data.as_slice()),
    };
    let instrs = decode(data).map_err(|error| FileError::Stream { page, error })?;
    Ok((stream_items(&instrs), instrs))
}

/// A change to one item: its key and new value, `None` to delete it.
type Change<'a> = (&'a ItemKey, Option<&'a Vec<u8>>);

/// Applies `changes` to the sorted `items`; true when one of them changed.
fn edit(items: &mut Vec<Item>, changes: &[Change<'_>]) -> bool {
    let mut changed = false;
    for &(key, value) in changes {
        match (items.binary_search_by(|(k, _)| k.cmp(key)), value) {
            (Ok(j), Some(v)) if items[j].1 != *v => items[j].1 = v.clone(),
            (Ok(j), None) => {
                items.remove(j);
            }
            (Err(j), Some(v)) => items.insert(j, (key.clone(), v.clone())),
            _ => continue,
        }
        changed = true;
    }
    changed
}

fn change(file: &mut Vec<u8>, changes: &Changes, layout: Layout) -> Result<Written, UpdateError> {
    let mut header = Header::open(file)?;
    let old_n = page_count(file);
    let mut t = Tree::load(file)?;

    // Each change by the leaf that holds, or would hold, it (STO-03b §2.6).
    let mut pending: BTreeMap<usize, Vec<Change<'_>>> = BTreeMap::new();
    let seps = t.seps(0);
    for (key, value) in changes {
        let i = seps.partition_point(|(s, _)| s.le_item(key));
        pending
            .entry(i.saturating_sub(1))
            .or_default()
            .push((key, value.as_ref()));
    }
    // An open end is closed, too.
    let last = t.levels[0].len().saturating_sub(1);
    let mut open = !t.levels[0].is_empty() && !closed(&leaf(&t, file, last)?.1);
    if open {
        pending.entry(last).or_default();
    }
    // Leaf i's items with its own pending changes, which go with it.
    let take = |t: &Tree, pending: &mut BTreeMap<usize, Vec<Change<'_>>>, i: usize| {
        let mut items = leaf(t, file, i)?.0;
        if let Some(c) = pending.remove(&i) {
            edit(&mut items, &c);
        }
        Ok::<_, FileError>(items)
    };
    let mut written = false;
    while let Some((i, mine)) = pending.pop_last() {
        let mut items = leaf(&t, file, i)?.0;
        let close = std::mem::take(&mut open);
        if !edit(&mut items, &mine) && !close {
            continue;
        }
        written = true;
        let n = t.levels[0].len();

        // Leaves a..b are rewritten: the changed one, a neighbour when the
        // last page would be under-filled (once), and lower neighbours
        // until their end path is a prefix of the run's restated path
        // (rule 2). Higher leaves have no pending change left.
        let (mut a, mut b, mut merged) = (i, i + 1, false);
        let pages = loop {
            let after = match b < n {
                true => Some(restated_path(&leaf(&t, file, b)?.1)),
                false => None,
            };
            let packed = pack_leaves(&items, after.as_deref(), layout.leaf)?;
            let low = packed.last().is_none_or(|p| p.1.len() < layout.leaf / 4);
            if low && !merged && (a > 0 || b < n) {
                merged = true;
                if b < n {
                    items.extend(leaf(&t, file, b)?.0);
                    b += 1;
                } else {
                    a -= 1;
                    items.splice(0..0, take(&t, &mut pending, a)?);
                }
                continue;
            }
            if a > 0 {
                // Nothing left at the end: the leaf before is the last one now.
                if packed.is_empty() && b == n {
                    a -= 1;
                    items.splice(0..0, take(&t, &mut pending, a)?);
                    continue;
                }
                let r = items.first().map(|i| i.0.path().to_vec()).or(after);
                let e = end_path(&leaf(&t, file, a - 1)?.1);
                if r.is_some_and(|r| !r.starts_with(&e)) {
                    a -= 1;
                    items.splice(0..0, take(&t, &mut pending, a)?);
                    continue;
                }
            }
            break packed;
        };
        let mut pages: Vec<(Start, Node)> =
            pages.into_iter().map(|(s, d)| (s, leaf_node(d))).collect();
        if pages.is_empty() && b - a == n {
            // The last item of the file is gone: one empty leaf.
            pages.push((Start::LOWEST, leaf_node(Vec::new())));
        }
        let mut repl = t.replace(0, a, b, pages);
        let (mut lo, mut hi) = (a, b);

        // Up the index: the parents of the replaced pages are rewritten, with
        // a neighbour when the last one would be under-filled.
        for p in 1..=t.top() {
            let (mut start, mut pa, mut pb, mut base) = (0, None, 0, 0);
            for (j, node) in t.levels[p].iter().enumerate() {
                let end = start + node.entries.len();
                if pa.is_none() && lo < end {
                    pa = Some(j);
                    base = start;
                }
                pb = j;
                if hi <= end {
                    break;
                }
                start = end;
            }
            let pa = pa.unwrap_or(0);
            let mut union: Vec<(Start, u32)> = t.levels[p][pa..=pb]
                .iter()
                .flat_map(|n| n.entries.iter().cloned())
                .collect();
            union.splice(lo - base..hi - base, repl);
            if p == t.top() {
                t.levels[p][0] = Node {
                    page: ROOT_PAGE,
                    ..index_new(union)
                };
                break;
            }
            let (mut a, mut b, mut merged) = (pa, pb + 1, false);
            let len = t.levels[p].len();
            let pages = loop {
                let pages = pack_index(&union, layout.index)?;
                let size = match pages.last() {
                    Some((_, es)) => encode_entries(es)?.len(),
                    None => 0,
                };
                if size < layout.index / 4 && !merged && (a > 0 || b < len) {
                    merged = true;
                    if b < len {
                        union.extend(t.levels[p][b].entries.iter().cloned());
                        b += 1;
                    } else {
                        a -= 1;
                        union.splice(0..0, t.levels[p][a].entries.iter().cloned());
                    }
                    continue;
                }
                break pages;
            };
            let new = pages
                .into_iter()
                .map(|(s, es)| (s, index_new(es)))
                .collect();
            repl = t.replace(p, a, b, new);
            (lo, hi) = (a, b);
        }
    }
    if !written {
        return Ok(Written::default());
    }

    // The root: one level less while it has a single child index page, one
    // more while it does not fit (§2.4, Y1).
    while t.top() >= 2 && t.levels[t.top()][0].entries.len() == 1 {
        let below = t.top() - 1;
        let child = t.levels.remove(below).remove(0);
        t.freed.push(child.page);
        let top = t.top();
        t.levels[top][0] = Node {
            page: ROOT_PAGE,
            ..index_new(child.entries)
        };
    }
    let root = t.levels.pop().and_then(|mut l| l.pop()).unwrap_or_default();
    grow(&mut t, root.entries, layout.index)?;

    // Compaction (§2.4): the last pages fill the freed slots in ascending
    // order, and the file is truncated.
    let total = t.next;
    let freed: BTreeSet<u32> = t.freed.iter().copied().collect();
    let n2 = total - freed.len() as u32;
    let holes: Vec<u32> = freed.iter().copied().filter(|&p| p < n2).collect();
    let movers: Vec<u32> = (n2..total).filter(|p| !freed.contains(p)).collect();
    let rename = |p: u32| movers.iter().position(|&m| m == p).map_or(p, |i| holes[i]);
    for node in t.levels.iter_mut().flatten() {
        node.page = rename(node.page);
        for e in &mut node.entries {
            e.1 = rename(e.1);
        }
    }
    for l in &mut t.lost {
        l.1 = rename(l.1);
    }
    let moved = movers
        .iter()
        .zip(&holes)
        .filter(|(m, _)| (**m as usize) < old_n)
        .map(|(m, h)| (*m, *h))
        .collect();

    let (out, pages) = write(&t, &mut header, file, n2 as usize)?;
    if !pages.is_empty() {
        *file = out;
    }
    Ok(Written { pages, moved })
}

/// Writes the tree as a file of `n` pages: links from each level's order
/// (§2.2, §2.5), page 1's 0x08 field N − 1, data new or kept from `old`.
/// A page whose bytes, stamp aside, equal those of `old` at the same
/// number keeps its stamp; the others are stamped in ascending order with
/// the next counter values (STO-03c §2.4). Returns the file and those
/// pages.
///
/// ponytail: builds the whole file in memory; a caller writing to disk
/// only needs the returned pages and page 0.
fn write(
    t: &Tree,
    header: &mut Header,
    old: &[u8],
    n: usize,
) -> Result<(Vec<u8>, Vec<u32>), EncodeError> {
    let mut out = vec![0u8; n * PAGE_SIZE];
    let top = t.top();
    for (k, level) in t.levels.iter().enumerate() {
        for (i, node) in level.iter().enumerate() {
            let (next, prev) = if k == top {
                (0, n as u32 - 1)
            } else {
                let next = i.checked_sub(1).map_or(0, |j| level[j].page);
                (next, level.get(i + 1).map_or(0, |x| x.page))
            };
            let src = node.orig.and_then(|o| Page::at(old, o));
            let data = match src {
                Some(s) => {
                    let mut d = s.data().to_vec();
                    for (f, (_, c)) in node.fields.iter().zip(&node.entries) {
                        d[*f..*f + 4].copy_from_slice(&c.to_be_bytes());
                    }
                    d
                }
                None if k == 0 => node.data.clone(),
                None => encode_entries(&node.entries)?,
            };
            if data.len() > DATA_LEN {
                return Err(EncodeError::DoesNotFit);
            }
            let p = &mut out[node.page as usize * PAGE_SIZE..][..PAGE_SIZE];
            if let Some(s) = src {
                p[..4].copy_from_slice(&s.bytes()[..4]);
            }
            p[4..8].copy_from_slice(&next.to_be_bytes());
            p[8..12].copy_from_slice(&prev.to_be_bytes());
            p[12..14].copy_from_slice(&(k as u16).to_be_bytes());
            p[14..16].copy_from_slice(&((DATA_LEN - data.len()) as u16).to_be_bytes());
            p[PAGE_HEADER_LEN..][..data.len()].copy_from_slice(&data);
        }
    }
    for &(from, to) in &t.lost {
        if let Some(s) = Page::at(old, from) {
            let p = &mut out[to as usize * PAGE_SIZE..][..PAGE_SIZE];
            p.copy_from_slice(s.bytes());
            // Links to pages that may be gone or others now.
            p[4..12].fill(0);
        }
    }
    let mut dirty = Vec::new();
    for p in 1..n as u32 {
        let o = p as usize * PAGE_SIZE;
        let new = &out[o..o + PAGE_SIZE];
        match Page::at(old, p).map(|x| x.bytes()) {
            Some(b) if b[..16] == new[..16] && b[20..] == new[20..] => {
                let stamp = [b[16], b[17], b[18], b[19]];
                out[o + 16..o + 20].copy_from_slice(&stamp);
            }
            _ => dirty.push(p),
        }
    }
    for &p in &dirty {
        let o = p as usize * PAGE_SIZE;
        out[o + 16..o + 20].copy_from_slice(&header.next_stamp().to_be_bytes());
    }
    header.close();
    out[..PAGE_SIZE].copy_from_slice(header.page());
    Ok((out, dirty))
}

/// What FileMaker Pro does with a file that breaks a rule (§3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Refused at opening with this message: *access permissions* for
    /// rules 2 (M1, first attempt) and 4 (T1).
    Refused(Damage),
    /// Opens without a message but shows no layout (rule 1, V5). A warning.
    NoLayout,
    /// Opens and displays, but FileMaker Pro stops responding when it
    /// reopens the file after writing to it (rule 3, WA4, WA5). A warning.
    HangsAfterWrite,
    /// FileMaker Pro never writes it; the consequence was not observed (or
    /// differs between tests, N3/N4).
    Unknown,
}

/// A rule of §2.2 broken at `page`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Violation {
    /// 1 … 5.
    pub rule: u8,
    pub page: u32,
    pub outcome: Outcome,
}

/// Rules 4 and 5 on one decoded stream: no `40`/`80` in an index page,
/// shortest forms, no sentinel form in a leaf.
fn forms(out: &mut Vec<Violation>, page: u32, data: &[u8], instrs: &[Instr], index: bool) {
    let mut v = |rule, outcome| {
        out.push(Violation {
            rule,
            page,
            outcome,
        })
    };
    for (j, i) in instrs.iter().enumerate() {
        match &i.event {
            Event::Pop if index => v(4, Outcome::Refused(Damage::AccessPermissions)),
            Event::Marker if index => v(4, Outcome::Unknown),
            Event::Value { key, value, .. } if !index && key.is_empty() && value.len() == 4 => {
                v(5, Outcome::Unknown)
            }
            _ => {}
        }
        let end = instrs.get(j + 1).map_or(data.len(), |n| n.offset);
        let mut b = Vec::new();
        if encode_event(&mut b, &i.event).is_err() || b != data[i.offset..end] {
            v(5, Outcome::Unknown);
        }
    }
}

/// The reader-side check of rules 1–5 (§2.2) over the whole tree, each
/// violation with the outcome of §3.2:
/// - rule 1, a separator that is not the child's first item: an exact key
///   in front of a page that begins with a node marker is
///   [`Outcome::NoLayout`] (V5); any other mismatch [`Outcome::Unknown`];
/// - rule 2, between leaves in key order: a restated path that does not
///   extend the lower page's end path is *access permissions* (M1, first
///   attempt); a restated path that is not the path of the page's first
///   item (a pop before it) is [`Outcome::Unknown`] (N3 showed no layout,
///   N4 was refused, and FileMaker Pro's own files sometimes do it, 🔸);
/// - rule 3: a page of an index level other than the lowest that starts
///   with the empty sentinel is [`Outcome::HangsAfterWrite`] (WA4, WA5); a
///   lowest page that does not is [`Outcome::Unknown`] (page 1 is
///   [`crate::tree::check_root`]'s business, Z1);
/// - rule 4: `40` in an index page is *access permissions* (T1); `80` is
///   [`Outcome::Unknown`];
/// - rule 5: an instruction not in its shortest form, or the sentinel form
///   `1B 00` in a leaf, is [`Outcome::Unknown`].
///
/// Only rules 2 and 4 refuse the file; [`Header::open`] already refuses
/// rule 4, and does not read the leaves (spec silent on when FileMaker
/// reads them; chosen: this check is separate). Pages that cannot be read
/// are errors. The list has one item per broken rule and page.
pub fn check_layout(file: &[u8]) -> Result<Vec<Violation>, FileError> {
    let mut out = Vec::new();
    let root = Page::read(file, ROOT_PAGE)?;
    let mut level = vec![(ROOT_PAGE, entries_of(&root, true)?)];
    let mut kind = root.kind();
    let leaves = loop {
        for (pos, (p, es)) in level.iter().enumerate() {
            let page = Page::read(file, *p)?;
            let instrs =
                decode_index(page.data()).map_err(|error| FileError::Stream { page: *p, error })?;
            forms(&mut out, *p, page.data(), &instrs, true);
            let lowest = es.first().is_some_and(|e| e.start == Start::LOWEST);
            let outcome = match (pos == 0, lowest) {
                (false, true) => Some(Outcome::HangsAfterWrite),
                (true, false) => Some(Outcome::Unknown),
                _ => None,
            };
            if let Some(outcome) = outcome.filter(|_| kind < root.kind()) {
                out.push(Violation {
                    rule: 3,
                    page: *p,
                    outcome,
                });
            }
        }
        let children: Vec<(Start, u32)> = level
            .iter()
            .flat_map(|(_, es)| es.iter().map(|e| (e.start.clone(), e.child)))
            .collect();
        for (start, child) in children.iter().skip(1) {
            let c = Page::read(file, *child)?;
            let first = if c.kind() == KIND_LEAF {
                leaf_items(&c)?.first().map(|i| i.0.start())
            } else {
                entries_of(&c, true)?.first().map(|e| e.start.clone())
            };
            if first.as_ref() != Some(start) {
                let node = c.kind() == KIND_LEAF && matches!(first, Some(Start::Sentinel { .. }));
                let outcome = if node && matches!(start, Start::Key(_)) {
                    Outcome::NoLayout
                } else {
                    Outcome::Unknown
                };
                out.push(Violation {
                    rule: 1,
                    page: *child,
                    outcome,
                });
            }
        }
        kind -= 1;
        if kind == KIND_LEAF {
            break children;
        }
        let mut next = Vec::new();
        for (_, c) in children {
            next.push((c, entries_of(&Page::read(file, c)?, true)?));
        }
        level = next;
    };
    let mut end: Option<Vec<Key>> = None;
    for (_, p) in leaves {
        let page = Page::read(file, p)?;
        let instrs = decode(page.data()).map_err(|error| FileError::Stream { page: p, error })?;
        forms(&mut out, p, page.data(), &instrs, false);
        let restated = restated_path(&instrs);
        let mut v = |outcome| {
            out.push(Violation {
                rule: 2,
                page: p,
                outcome,
            })
        };
        if end.as_ref().is_some_and(|e| !restated.starts_with(e)) {
            v(Outcome::Refused(Damage::AccessPermissions));
        }
        let first = instrs
            .iter()
            .find(|i| matches!(i.event, Event::Value { .. } | Event::Marker));
        if first.is_some_and(|i| i.path != restated) {
            v(Outcome::Unknown);
        }
        end = Some(end_path(&instrs));
    }
    out.dedup();
    Ok(out)
}
