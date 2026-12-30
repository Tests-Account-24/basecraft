//! STO-01 v1.1: the `.fmp12` header page (page 0).
//!
//! Reading: [`Header::open`] runs every opening check in the observed order
//! (signature, page size, page 1, missing content) and decodes page 0;
//! [`Header::parse`] is the same without the page-1 index check and the
//! missing-content step, which read the index (STO-03b). Writing: a [`Header`]
//! is either a copy of an existing page 0 or a fresh one from
//! [`Header::new`]; the consistency flag is maintained by
//! [`Header::begin_write`] and [`Header::close`], the counter by
//! [`Header::next_stamp`] (used by [`crate::pages::Writer`]).
//!
//! Choices where the spec is silent are marked "spec silent" below.

use std::fmt;

use crate::pages::{KIND_LEAF, Page, ROOT_PAGE, page_count};

/// Size of every page, and of the header page (STO-01 §2.1).
pub const PAGE_SIZE: usize = 4096;

/// The 20-byte format signature at 0x000 (§2.2).
pub const SIGNATURE: [u8; 20] = [
    0x00, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x05, 0x00, 0x02, 0x00, 0x02, 0xC0, b'H',
    b'B', b'A', b'M', b'7',
];

/// Signature bytes whose change makes FileMaker answer "not a FileMaker
/// document" (§2.3, *structure* group). Every other signature byte,
/// `HBAM` at 0x0F–0x12 included (V0F–V12), answers "version 1.0".
const STRUCTURE_BYTES: [usize; 4] = [0x06, 0x07, 0x0A, 0x0B];

/// Offset of the page-size field (§2.2).
pub const PAGE_SIZE_OFFSET: usize = 0x014;
/// Offset and length of the version block (§2.2).
pub const VERSION_BLOCK_OFFSET: usize = 0x200;
/// The version block as written by FileMaker Pro 26.0.1 (§2.2).
pub const VERSION_BLOCK: [u8; 0x28] = *b"\x00\x00\x00\x00\x00\x00\x00\x01\x00\x1E\x00\x0E\x00HBAM2125JAN11\xC1\x02\x48\x08Pro 12.0\xC0\xC0";
/// Offset of the consistency flag (§2.4).
pub const FLAG_OFFSET: usize = 0x800;
/// Flag value of a consistently closed file.
pub const FLAG_CLEAN: u8 = 0xAC;
/// Flag value while unsaved changes are pending.
pub const FLAG_DIRTY: u8 = 0x00;
/// Offset of the change counter, read big-endian over 0x801–0x809 (§2.5).
/// It is at least 5 bytes wide (F3). 🔸 Whether it starts at 0x801 or
/// 0x802 cannot be observed; 0x801 is assumed, as the spec recommends.
pub const COUNTER_OFFSET: usize = 0x801;
/// Width of the counter field in bytes (0x801–0x809).
pub const COUNTER_LEN: usize = 9;
/// Offset of the optional `EAFI` block, which runs to the end of page 0 (§2.6).
pub const EAFI_OFFSET: usize = 0xC00;
/// Offset, in every non-header page, of the 4-byte page stamp (§2.5, §3.3).
pub const PAGE_STAMP_OFFSET: usize = 0x10;

const EAFI_HEAD: &[u8] = b"EAFI:RC\rR,";
const EAFI_TAIL: &[u8] = b"\rCR:IFAE";

/// Why a file was refused: the reader's four outcomes (§2.3), the two
/// "damaged" ones under [`HeaderError::Damaged`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderError {
    /// « … n'est pas un document FileMaker ou ne peut être ouvert car il est
    /// très endommagé. »
    NotFileMaker,
    /// « … a été créé par la version 1.0 de FileMaker et ne peut pas être
    /// ouvert par cette version. »
    UnsupportedVersion,
    /// The file is a FileMaker document but is damaged.
    Damaged(Damage),
    /// Format numbers 1 to 1207 (STO-D3 R2, error 816): an `.fp7`, or an
    /// early `.fmp12`, which FileMaker converts first.
    OldFormat,
    /// A format number above [`LAST_FORMAT`] (STO-D3 R2, error 806): made
    /// by this later version.
    LaterFormat(Made),
}

/// The version that made a file, as its alert names it: the text of key
/// `03` of root node `02`, or the format number.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Made([u8; 24]);

impl Made {
    fn new(text: &str) -> Option<Self> {
        let mut b = [0; 24];
        b.get_mut(..text.len())?.copy_from_slice(text.as_bytes());
        Some(Self(b))
    }
}

impl fmt::Display for Made {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = std::str::from_utf8(&self.0).unwrap_or_default();
        f.write_str(text.trim_end_matches('\0'))
    }
}

impl fmt::Debug for Made {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// The format number of a new file, and the first one opened as it is
/// (STO-D3 R2): FileMaker 12 to 26.
pub const FORMAT: u16 = 1208;
/// The last format number opened.
pub const LAST_FORMAT: u16 = 2600;

/// The format number of `file`, the first two bytes of key `05` of root
/// node `02` (STO-D3 R2); `None` without one, or when it cannot be read.
pub fn format_number(file: &[u8]) -> Option<u16> {
    let v = crate::tree::lookup(file, &[vec![2]], &[5]).ok()??;
    v.first_chunk().map(|b| u16::from_be_bytes(*b))
}

/// Refuses a file of a format this code does not know, to read or to
/// write (STO-D3 R2): 0 and [`FORMAT`] to [`LAST_FORMAT`] pass. A file
/// without a number passes too: parts of a file are read as one; who
/// opens a user's file looks at [`format_number`].
pub fn check_format(file: &[u8]) -> Result<(), HeaderError> {
    match format_number(file) {
        None | Some(0 | FORMAT..=LAST_FORMAT) => Ok(()),
        Some(1..FORMAT) => Err(HeaderError::OldFormat),
        Some(n) => {
            let text = crate::tree::lookup(file, &[vec![2]], &[3]).ok().flatten();
            let text = text.and_then(|v| crate::text::decode_text(&v).ok());
            // The number for no text, or one no version has.
            let made = text
                .filter(|t| !t.is_empty() && !t.contains(char::is_control))
                .and_then(|t| Made::new(&t));
            let made = made.or_else(|| Made::new(&n.to_string()));
            Err(made.map_or(HeaderError::UnsupportedVersion, HeaderError::LaterFormat))
        }
    }
}

/// The two "damaged" messages FileMaker gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    /// « … ne peut être ouvert car il est endommagé. Utilisez la commande
    /// Récupérer … » (bad page size, bad page 1, or a damaged page found
    /// when it is used, STO-02 §2.5).
    NeedsRecovery,
    /// « Les autorisations d'accès du fichier ont été endommagées ou
    /// altérées. … » (missing content: a referred page is absent, C09, K13,
    /// M13). A size that is not a multiple of 4096 is not enough (M07).
    AccessPermissions,
}

impl fmt::Display for HeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::NotFileMaker => "not a FileMaker document, or badly damaged",
            Self::UnsupportedVersion => "created by another FileMaker version",
            Self::Damaged(Damage::NeedsRecovery) => "damaged; use Recover",
            Self::Damaged(Damage::AccessPermissions) => "access permissions damaged or altered",
            Self::OldFormat => "in an older FileMaker format: convert it in FileMaker first",
            Self::LaterFormat(v) => {
                return write!(
                    f,
                    "created by version {v} of FileMaker, too recent to be opened"
                );
            }
        };
        f.write_str(text)
    }
}

impl std::error::Error for HeaderError {}

impl HeaderError {
    /// The alert FileMaker shows for it (§2.3; STO-D3 R2, CNV-D1 R3), with
    /// one OK button; `file_name` with its extension. In French
    /// ([`crate::english::shown`]).
    pub fn alert(&self, file_name: &str) -> String {
        let made = |v: &dyn fmt::Display| {
            format!(
                "“{file_name}” a été créé par la version {v} de FileMaker et ne peut pas être ouvert par cette version. Utilisez la version {v} pour afficher ce fichier."
            )
        };
        match self {
            Self::NotFileMaker => format!(
                "“{file_name}” n'est pas un document FileMaker ou ne peut être ouvert car il est très endommagé."
            ),
            Self::UnsupportedVersion => made(&"1.0"),
            Self::LaterFormat(v) => made(v),
            Self::OldFormat => format!(
                "Le fichier “{file_name}” n'a pu être ouvert car il doit être converti dans cette version de FileMaker Pro."
            ),
            Self::Damaged(Damage::NeedsRecovery) => crate::session::damaged_alert(file_name),
            Self::Damaged(Damage::AccessPermissions) => crate::recover::ACCESS_DAMAGED.into(),
        }
    }

    /// FileMaker's error number for a format it does not open (STO-D3 R2);
    /// `None` for the other refusals.
    pub fn format_error(&self) -> Option<u16> {
        match self {
            Self::LaterFormat(_) => Some(806),
            Self::OldFormat => Some(816),
            _ => None,
        }
    }
}

/// A decoded header page. It owns a copy of page 0, so writing it back
/// preserves every byte the implementation does not own (the "copy" path).
#[derive(Clone, PartialEq, Eq)]
pub struct Header {
    page: Box<[u8; PAGE_SIZE]>,
}

impl fmt::Debug for Header {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Header")
            .field("flag", &self.flag())
            .field("counter", &self.counter())
            .field("eafi_name", &self.eafi_name())
            .finish()
    }
}

impl Header {
    /// Every opening check (§2.3), in the observed order (M01–M13):
    /// 1. structure bytes → *not a FileMaker file*;
    /// 2. version bytes, or no page after page 0 → *unsupported version*;
    /// 3. page size, then page 1 (STO-02 §2.2) → *needs recovery*;
    ///    The page-1 index check of STO-03b §2.7 answer 6 follows
    ///    ([`crate::tree::check_root`]: sentinel present and right, Z1, Z3);
    /// 4. missing content → *access permissions*: every child page named
    ///    by the index must be a full page of the file (STO-02 §2.5,
    ///    STO-03b §2.7 answer 5, [`crate::tree::referenced_pages`]). An
    ///    index page below page 1 that cannot be decoded → *needs recovery*;
    ///    an index page that pops with `40` → *access permissions* (STO-03c
    ///    rule 4, T1; page 1 included, in step 3).
    ///
    /// The other rules of STO-03c (1, 2, 3, 5) read the leaves and every
    /// index page; [`crate::update::check_layout`] checks them.
    ///
    /// Chain links and page 1's last-page field are not used: a link beyond
    /// the file (K04) and a last-page field of N + 5 (M10) both open.
    /// Leaf pages are not read. Trailing bytes after the last full page are
    /// ignored (M07).
    pub fn open(file: &[u8]) -> Result<Self, HeaderError> {
        let h = Self::parse(file)?;
        crate::tree::check_root(file)?;
        let n = page_count(file);
        if crate::tree::referenced_pages(file)?
            .iter()
            .any(|&p| p as usize >= n)
        {
            return Err(HeaderError::Damaged(Damage::AccessPermissions));
        }
        Ok(h)
    }

    /// Steps 1–3 of [`Header::open`]: page 0 and page 1 only.
    pub fn parse(file: &[u8]) -> Result<Self, HeaderError> {
        signature(file)?;
        // Page 0 alone (C17). Spec silent on where this sits against the
        // page size, and on a file with fewer than two *full* pages plus
        // some trailing bytes. Chosen: before the page size (it is the
        // *version* answer, step 2), and trailing bytes are ignored, so such
        // a file is "page 0 alone" too.
        let Some(root) = Page::at(file, ROOT_PAGE) else {
            return Err(HeaderError::UnsupportedVersion);
        };
        if read_u32(file, PAGE_SIZE_OFFSET) != Some(PAGE_SIZE as u32) {
            return Err(HeaderError::Damaged(Damage::NeedsRecovery));
        }
        // Page 1 must be an index page, kind 1 or more (C16 all zeros, K09). Its data is not
        // checked (K18), nor its other header fields (spec silent; K08, M10
        // show the last-page field is not).
        if root.kind() == KIND_LEAF {
            return Err(HeaderError::Damaged(Damage::NeedsRecovery));
        }
        let mut page = Box::new([0u8; PAGE_SIZE]);
        page.copy_from_slice(&file[..PAGE_SIZE]);
        Ok(Self { page })
    }

    /// Page 0 alone, for a writer that keeps it over a new body: steps 1
    /// and 3 of [`Header::open`] without page 1 (signature, page size).
    pub fn from_page(page0: &[u8]) -> Result<Self, HeaderError> {
        signature(page0)?;
        let Some(bytes) = page0.get(..PAGE_SIZE) else {
            return Err(HeaderError::UnsupportedVersion);
        };
        if read_u32(bytes, PAGE_SIZE_OFFSET) != Some(PAGE_SIZE as u32) {
            return Err(HeaderError::Damaged(Damage::NeedsRecovery));
        }
        let mut page = Box::new([0u8; PAGE_SIZE]);
        page.copy_from_slice(bytes);
        Ok(Self { page })
    }

    /// A fresh header for a new file (§2.3 writer rule): signature, page
    /// size, version block, flag `AC`, the given counter, zeros elsewhere.
    /// No `EAFI` block (optional, §2.6).
    pub fn new(counter: u128) -> Self {
        let mut page = Box::new([0u8; PAGE_SIZE]);
        page[..SIGNATURE.len()].copy_from_slice(&SIGNATURE);
        page[PAGE_SIZE_OFFSET..PAGE_SIZE_OFFSET + 4]
            .copy_from_slice(&(PAGE_SIZE as u32).to_be_bytes());
        page[VERSION_BLOCK_OFFSET..VERSION_BLOCK_OFFSET + VERSION_BLOCK.len()]
            .copy_from_slice(&VERSION_BLOCK);
        page[FLAG_OFFSET] = FLAG_CLEAN;
        let mut h = Self { page };
        h.set_counter(counter);
        h
    }

    /// The raw page 0, ready to be written at offset 0.
    pub fn page(&self) -> &[u8; PAGE_SIZE] {
        &self.page
    }

    /// The raw version block at 0x200. Not checked on reading (C05, C06,
    /// C15) and never rewritten by the copy path.
    pub fn version_block(&self) -> &[u8] {
        &self.page[VERSION_BLOCK_OFFSET..VERSION_BLOCK_OFFSET + VERSION_BLOCK.len()]
    }

    /// Format build name (`HBAM2125JAN11` in 26.0.1), read at its fixed
    /// position in the version block, if it is printable ASCII.
    pub fn build_name(&self) -> Option<&str> {
        ascii(&self.version_block()[13..26])
    }

    /// Minimum version text (`Pro 12.0` in 26.0.1), at its fixed position.
    pub fn min_version(&self) -> Option<&str> {
        ascii(&self.version_block()[30..38])
    }

    /// Raw consistency flag at 0x800.
    pub fn flag(&self) -> u8 {
        self.page[FLAG_OFFSET]
    }

    /// `false` when the flag is not `AC`: the file was not closed cleanly
    /// (§2.4). Such a file is still accepted.
    pub fn closed_cleanly(&self) -> bool {
        self.flag() == FLAG_CLEAN
    }

    /// The change counter, unsigned big-endian over 0x801–0x809 (§2.5).
    /// Never a reason to refuse (C08).
    pub fn counter(&self) -> u128 {
        self.page[COUNTER_OFFSET..COUNTER_OFFSET + COUNTER_LEN]
            .iter()
            .fold(0, |acc, &b| (acc << 8) | u128::from(b))
    }

    /// The file's creation name from the `EAFI` block, if page 0 has a
    /// well-formed one (§2.6). Anything else in 0xC00–0xFFF is ignored.
    pub fn eafi_name(&self) -> Option<&[u8]> {
        let block = &self.page[EAFI_OFFSET..];
        let body = block.strip_prefix(EAFI_HEAD)?.strip_suffix(EAFI_TAIL)?;
        let end = body.windows(2).position(|w| w == b"/\r")?;
        body[end + 2..]
            .iter()
            .all(|&b| b == b' ')
            .then_some(&body[..end])
    }

    /// Call before changing any page of an open file: flag ← `00` (§2.4).
    pub fn begin_write(&mut self) {
        self.page[FLAG_OFFSET] = FLAG_DIRTY;
    }

    /// Call after a complete, consistent close (§2.4): flag ← `AC`. The
    /// counter is left alone: each page write advanced it
    /// ([`Header::next_stamp`]), so a close with no write leaves page 0
    /// identical (E1, E5, C08).
    pub fn close(&mut self) {
        self.page[FLAG_OFFSET] = FLAG_CLEAN;
    }

    /// Advances the counter by one and returns the stamp of the page about
    /// to be written: the counter's low 32 bits (STO-02 §2.1). The counter
    /// then equals the highest stamp written, modulo 2^32 (§2.5).
    pub fn next_stamp(&mut self) -> u32 {
        let c = self.counter() + 1;
        self.set_counter(c);
        c as u32
    }

    /// Sets the counter over 0x801–0x809. Bits above 72 are dropped (spec
    /// silent; unreachable in practice).
    pub fn set_counter(&mut self, counter: u128) {
        let b = counter.to_be_bytes();
        self.page[COUNTER_OFFSET..COUNTER_OFFSET + COUNTER_LEN]
            .copy_from_slice(&b[b.len() - COUNTER_LEN..]);
    }
}

/// The largest 4-byte page stamp at offset 0x10 of pages 1…n (§2.5). The
/// counter of a consistent file equals this value while it is below 2^32
/// (§3.3); above, stamps keep only its low 32 bits (STO-02 §2.1), so this
/// plain maximum no longer applies. A trailing partial page is ignored.
pub fn max_page_stamp(file: &[u8]) -> u32 {
    file.as_chunks::<PAGE_SIZE>()
        .0
        .iter()
        .skip(1)
        .filter_map(|p| read_u32(p, PAGE_STAMP_OFFSET))
        .max()
        .unwrap_or(0)
}

/// Step 1 and the signature part of step 2 of [`Header::open`].
fn signature(file: &[u8]) -> Result<(), HeaderError> {
    // Too short to hold signature + page size: empty or text file (C12).
    let Some(head) = file.get(..PAGE_SIZE_OFFSET + 4) else {
        return Err(HeaderError::NotFileMaker);
    };
    let differs = |i: &usize| head[*i] != SIGNATURE[*i];
    if STRUCTURE_BYTES.iter().any(differs) {
        return Err(HeaderError::NotFileMaker);
    }
    if (0..SIGNATURE.len()).any(|i| differs(&i)) {
        return Err(HeaderError::UnsupportedVersion);
    }
    Ok(())
}

pub(crate) fn read_u32(b: &[u8], at: usize) -> Option<u32> {
    let s: [u8; 4] = b.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_be_bytes(s))
}

fn ascii(b: &[u8]) -> Option<&str> {
    b.iter()
        .all(|c| c.is_ascii_graphic() || *c == b' ')
        .then(|| std::str::from_utf8(b).ok())
        .flatten()
}
