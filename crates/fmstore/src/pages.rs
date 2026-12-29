//! STO-02 v1.1: page headers, page 1 and the page chains (one per tree
//! level, STO-03b §2.5).
//!
//! - [`Page`]: a read-only view of one page (1 … N−1) and its 20-byte
//!   header. [`Page::at`] never checks anything; [`Page::read`] is the
//!   "when used" check of §2.5.
//! - [`chain`]: walks one level's chain from its first page (descending
//!   keys); [`ascending`] walks the leaf chain from page 2 along the
//!   previous links (STO-03b §2.2); [`check_links`] is the separate,
//!   optional link validation. None of them runs at opening (§2.5).
//! - [`Writer`]: appends, rewrites and removes pages, keeping the links,
//!   page 1's last-page field and the stamps consistent with the STO-01
//!   counter. There is no free list: removing a page shrinks the file
//!   (§2.4).
//!
//! The opening checks (page 1, missing pages) live in
//! [`crate::header::Header::open`]. Choices where the spec is silent are
//! marked "spec silent".

use std::fmt;

use crate::header::{Damage, Header, HeaderError, PAGE_SIZE, read_u32};

/// Length of every page header (§2.1).
pub const PAGE_HEADER_LEN: usize = 0x14;
/// Size of the data area that follows it: 4076 bytes.
pub const DATA_LEN: usize = PAGE_SIZE - PAGE_HEADER_LEN;
/// The root page (§2.2).
pub const ROOT_PAGE: u32 = 1;
/// Page kind of a leaf page; the kind of an index page is its tree level
/// (1 or more), and page 1 is always an index page (STO-03b §2.3).
pub const KIND_LEAF: u16 = 0;

const RESERVED: usize = 0x00;
const NEXT: usize = 0x04;
const PREVIOUS: usize = 0x08;
const KIND: usize = 0x0C;
const FREE: usize = 0x0E;
const STAMP: usize = 0x10;

/// N: the number of full pages. Trailing bytes after the last full page
/// are ignored (STO-01 M07).
pub fn page_count(file: &[u8]) -> usize {
    file.len() / PAGE_SIZE
}

/// A view of page `number` (1 … N−1).
#[derive(Clone, Copy)]
pub struct Page<'a> {
    number: u32,
    bytes: &'a [u8],
}

impl fmt::Debug for Page<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Page")
            .field("number", &self.number)
            .field("next", &self.next())
            .field("previous", &self.previous())
            .field("kind", &self.kind())
            .field("free", &self.free())
            .field("stamp", &self.stamp())
            .finish()
    }
}

impl<'a> Page<'a> {
    /// Page `number`, unchecked, if it is a full page of the file. Page 0
    /// has no page header and is never returned (see STO-01).
    pub fn at(file: &'a [u8], number: u32) -> Option<Self> {
        let start = (number as usize).checked_mul(PAGE_SIZE)?;
        if number == 0 {
            return None;
        }
        let bytes = file.get(start..start.checked_add(PAGE_SIZE)?)?;
        Some(Self { number, bytes })
    }

    /// Page `number` checked as it is about to be used (§2.5): it must be
    /// present, have a kind that fits its position (page 1: 1 or more; any
    /// other page: below page 1's kind), a header that is not all zeros
    /// (K10: every written page has a stamp), and a free-byte count
    /// whose tail is all zeros (§2.1 data length). Spec silent on the exact
    /// test FileMaker runs (it depends on decoding the data, STO-03); this
    /// catches K05 when the shifted end held data. The reserved field and
    /// the stamp are not checked (K06, K07).
    pub fn read(file: &'a [u8], number: u32) -> Result<Self, PageError> {
        let p = Self::at(file, number).ok_or(PageError::Missing(number))?;
        if p.bytes[..PAGE_HEADER_LEN].iter().all(|&b| b == 0) {
            return Err(PageError::Zeroed { page: number });
        }
        let fits = if number == ROOT_PAGE {
            p.kind() != KIND_LEAF
        } else {
            Self::at(file, ROOT_PAGE).is_none_or(|r| p.kind() < r.kind())
        };
        if !fits {
            return Err(PageError::Kind {
                page: number,
                kind: p.kind(),
            });
        }
        if usize::from(p.free()) > DATA_LEN {
            return Err(PageError::Free {
                page: number,
                free: p.free(),
            });
        }
        if p.bytes[PAGE_HEADER_LEN + p.data().len()..]
            .iter()
            .any(|&b| b != 0)
        {
            return Err(PageError::Tail { page: number });
        }
        Ok(p)
    }

    pub fn number(&self) -> u32 {
        self.number
    }
    /// The whole 4096-byte page.
    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }
    /// Bytes 0x00–0x03, always 0 (§3.3), never checked (K07).
    pub fn reserved(&self) -> u32 {
        self.u32(RESERVED)
    }
    /// Next page in the chain, 0 for the last. 0 in page 1.
    pub fn next(&self) -> u32 {
        self.u32(NEXT)
    }
    /// Previous page in the chain, 0 for the first. In page 1, the last
    /// page number in use, N − 1 (§2.2); see [`Page::last_page`].
    pub fn previous(&self) -> u32 {
        self.u32(PREVIOUS)
    }
    /// Page 1's reading of the 0x08 field: the last page in use.
    pub fn last_page(&self) -> u32 {
        self.previous()
    }
    /// The tree level: 0 for a leaf, 1 or more for an index page.
    pub fn kind(&self) -> u16 {
        u16::from_be_bytes([self.bytes[KIND], self.bytes[KIND + 1]])
    }
    /// Free bytes in the data area.
    pub fn free(&self) -> u16 {
        u16::from_be_bytes([self.bytes[FREE], self.bytes[FREE + 1]])
    }
    /// Low 32 bits of the change counter at the last write of this page.
    pub fn stamp(&self) -> u32 {
        self.u32(STAMP)
    }
    /// Whether this page, which the index does not name, is a leaf in use:
    /// a page of zeros (STO-01 C10) or a deleted one holds nothing.
    pub fn lost_leaf(&self) -> bool {
        self.kind() == KIND_LEAF && self.bytes[0] == 0 && self.bytes.iter().any(|&b| b != 0)
    }
    /// The whole 4076-byte data area.
    pub fn data_area(&self) -> &'a [u8] {
        &self.bytes[PAGE_HEADER_LEN..]
    }
    /// The data: the first `4076 − free` bytes of the data area (§2.1).
    /// A free count above 4076 gives an empty slice.
    pub fn data(&self) -> &'a [u8] {
        let len = DATA_LEN.saturating_sub(usize::from(self.free()));
        &self.data_area()[..len]
    }

    fn u32(&self, at: usize) -> u32 {
        read_u32(self.bytes, at).unwrap_or(0)
    }
}

/// A page found damaged when it was used (§2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageError {
    /// The page is not a full page of the file.
    Missing(u32),
    /// Wrong kind for its position.
    Kind { page: u32, kind: u16 },
    /// Free-byte count above 4076.
    Free { page: u32, free: u16 },
    /// Non-zero bytes after the data.
    Tail { page: u32 },
    /// A header of zeros: nothing FileMaker wrote.
    Zeroed { page: u32 },
}

impl From<PageError> for HeaderError {
    /// A missing page is *access permissions*, like at opening; any other
    /// damage is *needs recovery* (K05, K10).
    fn from(e: PageError) -> Self {
        Self::Damaged(match e {
            PageError::Missing(_) => Damage::AccessPermissions,
            _ => Damage::NeedsRecovery,
        })
    }
}

impl fmt::Display for PageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(p) => write!(f, "page {p} is missing"),
            Self::Kind { page, kind } => write!(f, "page {page} has kind {kind}"),
            Self::Free { page, free } => write!(f, "page {page} has {free} free bytes"),
            Self::Tail { page } => write!(f, "page {page} has data after its end"),
            Self::Zeroed { page } => write!(f, "page {page} is filled with zeros"),
        }
    }
}

impl std::error::Error for PageError {}

/// The first page of level `level`'s chain (the highest keys): the lowest
/// page 2 … N−1 of that kind whose previous field is 0. Spec silent on a
/// broken chain with several such pages; the lowest is taken.
pub fn first_chain_page(file: &[u8], level: u16) -> Option<u32> {
    (2..page_count(file) as u32)
        .find(|&p| Page::at(file, p).is_some_and(|p| p.kind() == level && p.previous() == 0))
}

/// Walks level `level`'s chain from [`first_chain_page`] along the next
/// links, in descending key order (§2.3, STO-03b §2.5). Links are not
/// validated (see [`check_links`]); the walk simply stops at a 0 link, a
/// link outside 2 … N−1, a page already visited, or (spec silent, chosen)
/// a page of another kind, so a damaged chain (K03, K04, K15) always
/// terminates.
pub fn chain(file: &[u8], level: u16) -> Chain<'_> {
    Chain::new(
        file,
        first_chain_page(file, level).unwrap_or(0),
        level,
        true,
    )
}

/// Walks the leaf chain in ascending key order: page 2, then the previous
/// links (STO-03b §2.2). Stops as [`chain`] does.
pub fn ascending(file: &[u8]) -> Chain<'_> {
    ascending_from(file, 2, KIND_LEAF)
}

/// Walks level `level`'s chain in ascending key order from page `start`
/// along the previous links. Any page may hold the lowest keys (STO-03c
/// §2.3, M6): [`crate::tree::lowest_leaf`].
pub fn ascending_from(file: &[u8], start: u32, level: u16) -> Chain<'_> {
    Chain::new(file, start, level, false)
}

/// Iterator returned by [`chain`] and [`ascending`].
pub struct Chain<'a> {
    file: &'a [u8],
    next: u32,
    level: u16,
    forward: bool,
    seen: Vec<bool>,
}

impl<'a> Chain<'a> {
    fn new(file: &'a [u8], next: u32, level: u16, forward: bool) -> Self {
        Self {
            file,
            next,
            level,
            forward,
            seen: vec![false; page_count(file)],
        }
    }
}

impl<'a> Iterator for Chain<'a> {
    type Item = Page<'a>;

    fn next(&mut self) -> Option<Page<'a>> {
        if self.next < 2 {
            return None;
        }
        let page = Page::at(self.file, self.next).filter(|p| p.kind() == self.level)?;
        let seen = self.seen.get_mut(self.next as usize)?;
        if std::mem::replace(seen, true) {
            return None;
        }
        self.next = if self.forward {
            page.next()
        } else {
            page.previous()
        };
        Some(page)
    }
}

/// What [`check_links`] found wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainError {
    /// Page 1 is missing, or its next is not 0, or its last-page field is
    /// not N − 1 (§2.2; K08, M10).
    Root { next: u32, last: u32, expected: u32 },
    /// Not exactly one page of this level with previous = 0 (§2.3).
    Starts { level: u16, count: usize },
    /// `page` links forward to `next`, outside 2 … N−1 (K04).
    OutOfRange { page: u32, next: u32 },
    /// `page`, reached along level `level`'s chain, has another kind.
    Kind { page: u32, kind: u16, level: u16 },
    /// `page`'s previous field is not the page that leads to it (K01, K02,
    /// K10, K12, K14).
    BackLink {
        page: u32,
        previous: u32,
        expected: u32,
    },
    /// The walk came back to `page` (K15).
    Loop { page: u32 },
    /// The chain does not cover every page of its level (K03).
    Uncovered {
        level: u16,
        visited: usize,
        expected: usize,
    },
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "page chain: {self:?}")
    }
}

impl std::error::Error for ChainError {}

/// The optional link check: page 1's fields, and for each kind found in
/// pages 2 … N−1 one doubly linked chain covering exactly the pages of
/// that kind (§2.2, §2.3, STO-03b §2.5). FileMaker does not run it at
/// opening (§2.5), so a reader must not refuse a file on it. The leaf
/// chain ending at page 2 is only an observation and is not checked.
pub fn check_links(file: &[u8]) -> Result<(), ChainError> {
    let n = page_count(file);
    let expected = (n as u32).saturating_sub(1);
    let root = Page::at(file, ROOT_PAGE);
    let (next, last) = root.map_or((0, 0), |r| (r.next(), r.last_page()));
    if root.is_none() || next != 0 || last != expected {
        return Err(ChainError::Root {
            next,
            last,
            expected,
        });
    }
    let mut levels = std::collections::BTreeMap::<u16, usize>::new();
    for p in 2..n as u32 {
        if let Some(p) = Page::at(file, p) {
            *levels.entry(p.kind()).or_default() += 1;
        }
    }
    let mut seen = vec![false; n];
    for (&level, &count) in &levels {
        let starts: Vec<u32> = (2..n as u32)
            .filter(|&p| Page::at(file, p).is_some_and(|p| p.kind() == level && p.previous() == 0))
            .collect();
        let &[start] = starts.as_slice() else {
            return Err(ChainError::Starts {
                level,
                count: starts.len(),
            });
        };
        let (mut prev, mut p, mut visited) = (0u32, start, 0usize);
        loop {
            let page = match Page::at(file, p) {
                Some(page) if p >= 2 => page,
                _ => {
                    return Err(ChainError::OutOfRange {
                        page: prev,
                        next: p,
                    });
                }
            };
            if page.kind() != level {
                return Err(ChainError::Kind {
                    page: p,
                    kind: page.kind(),
                    level,
                });
            }
            if std::mem::replace(&mut seen[p as usize], true) {
                return Err(ChainError::Loop { page: p });
            }
            if page.previous() != prev {
                return Err(ChainError::BackLink {
                    page: p,
                    previous: page.previous(),
                    expected: prev,
                });
            }
            visited += 1;
            (prev, p) = (p, page.next());
            if p == 0 {
                break;
            }
        }
        if visited != count {
            return Err(ChainError::Uncovered {
                level,
                visited,
                expected: count,
            });
        }
    }
    Ok(())
}

/// Why a [`Writer`] call was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteError {
    /// More than 4076 bytes of data.
    DataTooLong(usize),
    /// The page is not one the call can act on (absent, or page 0/1 where
    /// a chain page is needed).
    NoSuchPage(u32),
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DataTooLong(n) => write!(f, "{n} bytes do not fit in a page"),
            Self::NoSuchPage(p) => write!(f, "no page {p} to act on"),
        }
    }
}

impl std::error::Error for WriteError {}

/// Page-level writer over a whole file held in memory (§2.4 writer rules,
/// STO-01 §2.4–2.5).
///
/// [`Writer::begin`] sets the consistency flag to `00` in the file before
/// any page changes; every page whose bytes change gets a fresh stamp from
/// [`Header::next_stamp`], so the counter stays equal to the highest stamp
/// written; [`Writer::finish`] sets the flag back to `AC`.
///
/// ponytail: one counter step per page touched, and a page touched twice
/// is stamped twice. FileMaker's own step size is not specified (E2 shows
/// larger jumps); only "counter = highest stamp" is kept.
pub struct Writer<'a> {
    file: &'a mut Vec<u8>,
    header: Header,
}

impl<'a> Writer<'a> {
    /// Opens `file` for writing: page 0 and page 1 must pass
    /// [`Header::parse`]. Bytes after the last full page are dropped (spec
    /// silent; a written file is a whole number of pages, §2.1).
    pub fn begin(file: &'a mut Vec<u8>) -> Result<Self, HeaderError> {
        let mut header = Header::parse(file)?;
        file.truncate(page_count(file) * PAGE_SIZE);
        header.begin_write();
        file[..PAGE_SIZE].copy_from_slice(header.page());
        Ok(Self { file, header })
    }

    /// The header as it stands (flag `00`, current counter).
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// N, the current number of pages.
    pub fn page_count(&self) -> usize {
        page_count(self.file)
    }

    /// Rewrites the data of page `number` (1 … N−1), sets its free-byte
    /// count and stamp. Links and kind are kept.
    pub fn write_page(&mut self, number: u32, data: &[u8]) -> Result<(), WriteError> {
        if data.len() > DATA_LEN {
            return Err(WriteError::DataTooLong(data.len()));
        }
        let page = self.page_mut(number)?;
        page[PAGE_HEADER_LEN..].fill(0);
        page[PAGE_HEADER_LEN..PAGE_HEADER_LEN + data.len()].copy_from_slice(data);
        let free = (DATA_LEN - data.len()) as u16;
        page[FREE..FREE + 2].copy_from_slice(&free.to_be_bytes());
        self.stamp(number)
    }

    /// Appends page N of kind `level` with `data` and links it into that
    /// level's chain right after page `after` (which must have that kind),
    /// or at the head of the chain when `after` is 0 (STO-03b §2.5).
    /// Page 1's last-page field becomes the new N − 1. Returns the new
    /// page's number. Where FileMaker inserts a page is STO-03c's
    /// business; the caller chooses.
    pub fn append_page(&mut self, level: u16, after: u32, data: &[u8]) -> Result<u32, WriteError> {
        if data.len() > DATA_LEN {
            return Err(WriteError::DataTooLong(data.len()));
        }
        let new = self.page_count() as u32;
        let next = if after == 0 {
            first_chain_page(self.file, level).unwrap_or(0)
        } else {
            self.chain_page(after)?;
            if Page::at(self.file, after).map(|p| p.kind()) != Some(level) {
                return Err(WriteError::NoSuchPage(after));
            }
            self.get(after, NEXT)
        };
        self.file.resize(self.file.len() + PAGE_SIZE, 0);
        self.page_mut(new)?[KIND..KIND + 2].copy_from_slice(&level.to_be_bytes());
        self.set(new, PREVIOUS, after)?;
        self.set(new, NEXT, next)?;
        self.write_page(new, data)?;
        self.relink(after, NEXT, new)?;
        self.relink(next, PREVIOUS, new)?;
        self.set_link(ROOT_PAGE, PREVIOUS, new)?;
        Ok(new)
    }

    /// Removes chain page `number`: unlinks it from its level's chain, moves the last page into
    /// its slot (relinking that page's neighbours), truncates the file and
    /// sets page 1's last-page field to the new N − 1. No free page is
    /// left (§2.4). Returns `Some((from, to))` when page `from` was moved
    /// to `to`, so the caller can update the block tree's references
    /// (STO-03).
    pub fn remove_page(&mut self, number: u32) -> Result<Option<(u32, u32)>, WriteError> {
        self.chain_page(number)?;
        let (prev, next) = (self.get(number, PREVIOUS), self.get(number, NEXT));
        self.relink(prev, NEXT, next)?;
        self.relink(next, PREVIOUS, prev)?;
        let last = self.page_count() as u32 - 1;
        let moved = (number != last).then_some((last, number));
        if moved.is_some() {
            let src = last as usize * PAGE_SIZE;
            self.file
                .copy_within(src..src + PAGE_SIZE, number as usize * PAGE_SIZE);
            self.stamp(number)?;
            let (lp, ln) = (self.get(number, PREVIOUS), self.get(number, NEXT));
            self.relink(lp, NEXT, number)?;
            self.relink(ln, PREVIOUS, number)?;
        }
        self.file.truncate(last as usize * PAGE_SIZE);
        self.set_link(ROOT_PAGE, PREVIOUS, last - 1)?;
        Ok(moved)
    }

    /// Ends the write: flag ← `AC` (STO-01 §2.4), page 0 written back.
    pub fn finish(mut self) -> Header {
        self.header.close();
        self.file[..PAGE_SIZE].copy_from_slice(self.header.page());
        self.header
    }

    fn chain_page(&self, number: u32) -> Result<(), WriteError> {
        if number >= 2 && (number as usize) < self.page_count() {
            Ok(())
        } else {
            Err(WriteError::NoSuchPage(number))
        }
    }

    fn page_mut(&mut self, number: u32) -> Result<&mut [u8], WriteError> {
        if number == 0 {
            return Err(WriteError::NoSuchPage(0));
        }
        let start = number as usize * PAGE_SIZE;
        self.file
            .get_mut(start..start + PAGE_SIZE)
            .ok_or(WriteError::NoSuchPage(number))
    }

    fn get(&self, number: u32, field: usize) -> u32 {
        Page::at(self.file, number).map_or(0, |p| p.u32(field))
    }

    fn set(&mut self, number: u32, field: usize, v: u32) -> Result<(), WriteError> {
        self.page_mut(number)?[field..field + 4].copy_from_slice(&v.to_be_bytes());
        Ok(())
    }

    /// [`Writer::set_link`] on a chain neighbour; a 0 link, or one outside
    /// 2 … N−1 (a broken chain), is skipped so the operation never stops
    /// halfway.
    fn relink(&mut self, number: u32, field: usize, v: u32) -> Result<(), WriteError> {
        if self.chain_page(number).is_ok() {
            self.set_link(number, field, v)?;
        }
        Ok(())
    }

    /// Sets a link field and restamps the page.
    fn set_link(&mut self, number: u32, field: usize, v: u32) -> Result<(), WriteError> {
        self.set(number, field, v)?;
        self.stamp(number)
    }

    fn stamp(&mut self, number: u32) -> Result<(), WriteError> {
        self.page_mut(number)?;
        let s = self.header.next_stamp();
        self.set(number, STAMP, s)
    }
}
