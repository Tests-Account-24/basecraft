//! STO-03a v1.0: the instruction stream of a page's data area.
//!
//! - [`decode`] / [`decode_page`]: bytes → [`Instr`]s (event, byte offset
//!   and the full path after the instruction). Never panics; bad input
//!   gives a [`StreamError`] with the offset of the instruction.
//! - [`encode`] / [`encode_pages`]: events → bytes, with the confirmed
//!   forms of §2.4 only, each page restating its path (§2.5, §2.7).
//! - [`reassemble`]: the whole-file walk along the STO-02 chain, joining
//!   1000-byte slices (§2.5) into a path → value view.
//!
//! Values are raw bytes: text is not de-obfuscated (STO-04). Choices where
//! the spec is silent are marked "spec silent".

use std::collections::BTreeMap;
use std::fmt;

use crate::pages::{Page, PageError, chain};

/// A key: 1, 2 or 3 bytes, or any length 0 … 255 in the length-prefixed
/// form (§2.3). Compared as bytes.
pub type Key = Vec<u8>;

/// The 7 bytes page 1's data area starts with (§2.5, V16).
pub const ROOT_PREFIX: [u8; 7] = [0x1B, 0x00, 0x01, 0x00, 0x00, 0x00, 0x02];

/// Size of one slice of a large value (§2.5).
pub const SLICE_LEN: usize = 1000;

/// One instruction's effect (§2.2). `flags` is `op AND C0`; its meaning
/// belongs to STO-03b (🔸).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Append `key` to the path.
    Push { key: Key, flags: u8 },
    /// `40`: remove the last key; a no-op on an empty path (§2.5).
    Pop,
    /// `80`: no effect (🔸 meaning unknown).
    Marker,
    /// Store `value` under `key` inside the current path.
    Value { key: Key, value: Vec<u8>, flags: u8 },
}

/// A decoded instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instr {
    /// Offset of the op byte in the buffer given to the decoder.
    pub offset: usize,
    /// The op byte as read.
    pub op: u8,
    pub event: Event,
    /// The current path after this instruction: for a value, the path it
    /// is stored inside; for a push, the full path including the new key.
    pub path: Vec<Key>,
}

impl Instr {
    /// True when the op is a 🔸 form of §2.4 (rare, length not confirmed).
    pub fn uncertain(&self) -> bool {
        uncertain(self.op)
    }
}

/// Value length of a §2.4 cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Len {
    Fixed(u8),
    L1,
    L2,
}
use Len::{Fixed, L1, L2};

/// §2.4, indexed `[key form][low bits]`, with the 🔸 mark.
const LENGTHS: [[(Len, bool); 8]; 4] = [
    [
        (Fixed(0), false),
        (Fixed(1), false),
        (Fixed(2), false),
        (Fixed(4), false),
        (Fixed(6), false),
        (Fixed(8), false),
        (L1, false),
        (L2, false),
    ],
    [
        (Fixed(0), false),
        (Fixed(1), false),
        (Fixed(16), true),
        (Fixed(4), false),
        (Fixed(6), false),
        (L1, false),
        (L1, false),
        (Fixed(6), true),
    ],
    [
        (Fixed(16), true),
        (Fixed(3), true),
        (L1, false),
        (Fixed(2), true),
        (Fixed(2), true),
        (Fixed(0), true),
        (L1, true),
        (L2, true),
    ],
    [
        (Fixed(0), true),
        (Fixed(1), false),
        (Fixed(2), false),
        // `1B`: 0 or 4 bytes; 4 is chosen, it fits V09 (§2.4).
        (Fixed(4), true),
        (Fixed(6), true),
        (Fixed(8), true),
        (L1, false),
        (L2, false),
    ],
];

/// True when `op` is a value instruction whose §2.4 cell is 🔸.
pub fn uncertain(op: u8) -> bool {
    let b = op & 0x3F;
    !matches!(op, 0x40 | 0x80)
        && b & 0x20 == 0
        && LENGTHS[usize::from(b >> 3)][usize::from(b & 7)].1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamErrorKind {
    /// A push op whose 3 low bits are not 0 (§2.2): an unknown base.
    UnknownOp(u8),
    /// The key or value runs past the end of the data (§2.7 step 5).
    Truncated,
    /// Page 1's data does not start with [`ROOT_PREFIX`]. Spec silent on
    /// this case (seen in all 73 files); treated as damage.
    RootPrefix,
}

/// *Damaged, needs recovery* (§2.7 step 5, STO-02 §2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamError {
    /// Offset of the instruction's op byte (0 for [`StreamErrorKind::RootPrefix`]).
    pub offset: usize,
    pub kind: StreamErrorKind,
}

impl fmt::Display for StreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "page stream at byte {}: {:?}", self.offset, self.kind)
    }
}

impl std::error::Error for StreamError {}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.buf.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(s)
    }
    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }
    fn key(&mut self, form: u8) -> Option<Key> {
        let n = match form {
            0 => 1,
            1 => 2,
            2 => 3,
            _ => usize::from(self.byte()?),
        };
        self.take(n).map(<[u8]>::to_vec)
    }
    fn value(&mut self, len: Len) -> Option<Vec<u8>> {
        let n = match len {
            Fixed(n) => usize::from(n),
            L1 => usize::from(self.byte()?),
            L2 => usize::from(u16::from_be_bytes([self.byte()?, self.byte()?])),
        };
        self.take(n).map(<[u8]>::to_vec)
    }
}

/// Decodes a stream that starts with an empty path (§2.7 reader). Offsets
/// are relative to `stream`.
pub fn decode(stream: &[u8]) -> Result<Vec<Instr>, StreamError> {
    decode_from(stream, 0)
}

/// Decodes a page's data (STO-02 `Page::data`): for page 1 (`root`), the
/// 7-byte prefix is checked and skipped first (§2.5). Offsets are relative
/// to the start of the data area.
pub fn decode_page(data: &[u8], root: bool) -> Result<Vec<Instr>, StreamError> {
    if !root {
        return decode(data);
    }
    match data.strip_prefix(&ROOT_PREFIX[..]) {
        Some(rest) => decode_from(rest, ROOT_PREFIX.len()),
        None => Err(StreamError {
            offset: 0,
            kind: StreamErrorKind::RootPrefix,
        }),
    }
}

fn decode_from(stream: &[u8], base: usize) -> Result<Vec<Instr>, StreamError> {
    let mut r = Reader {
        buf: stream,
        pos: 0,
    };
    let mut path: Vec<Key> = Vec::new();
    let mut out = Vec::new();
    while r.pos < stream.len() {
        let offset = base + r.pos;
        let err = |kind| StreamError { offset, kind };
        let op = stream[r.pos];
        r.pos += 1;
        let (b, flags) = (op & 0x3F, op & 0xC0);
        let form = (b >> 3) & 3;
        let event = match op {
            0x40 => {
                path.pop();
                Event::Pop
            }
            0x80 => Event::Marker,
            _ if b & 0x20 != 0 => {
                if b & 7 != 0 {
                    return Err(err(StreamErrorKind::UnknownOp(op)));
                }
                let key = r.key(form).ok_or(err(StreamErrorKind::Truncated))?;
                path.push(key.clone());
                Event::Push { key, flags }
            }
            _ => {
                let len = LENGTHS[usize::from(form)][usize::from(b & 7)].0;
                let key = r.key(form).ok_or(err(StreamErrorKind::Truncated))?;
                let value = r.value(len).ok_or(err(StreamErrorKind::Truncated))?;
                Event::Value { key, value, flags }
            }
        };
        out.push(Instr {
            offset,
            op,
            event,
            path: path.clone(),
        });
    }
    Ok(out)
}

/// Why an event cannot be encoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeError {
    /// A key longer than 255 bytes.
    KeyTooLong(usize),
    /// A value longer than 65 535 bytes (use [`slice_value`]).
    ValueTooLong(usize),
    /// Flags other than `00`, `40`, `80`, `C0`.
    BadFlags(u8),
    /// One instruction, with the restated path, does not fit in a page.
    DoesNotFit,
    /// [`slice_value`]: the key cannot be incremented any further.
    KeyOverflow,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot encode: {self:?}")
    }
}

impl std::error::Error for EncodeError {}

/// Key form for the writer: the fixed form for 1–3 bytes, else
/// length-prefixed.
fn key_form(key: &[u8]) -> Result<u8, EncodeError> {
    match key.len() {
        1 => Ok(0),
        2 => Ok(1),
        3 => Ok(2),
        n if n <= 255 => Ok(3),
        n => Err(EncodeError::KeyTooLong(n)),
    }
}

fn put_key(out: &mut Vec<u8>, form: u8, key: &[u8]) {
    if form == 3 {
        out.push(key.len() as u8); // ≤ 255, checked by key_form
    }
    out.extend_from_slice(key);
}

/// The confirmed cell for a value: an exact fixed length, else L1, else L2
/// (lowest low bits first; spec silent on which FileMaker picks when
/// several fit, e.g. `0D`/`0E`). Returns `None` when the key form has no
/// confirmed cell for this length.
fn confirmed_cell(form: u8, len: usize, flags: u8) -> Option<u8> {
    let cells = &LENGTHS[usize::from(form)];
    let fits = |c: Len| match c {
        Fixed(n) => usize::from(n) == len,
        L1 => len <= 0xFF,
        L2 => len <= 0xFFFF,
    };
    // Base 00 with flag 40 or 80 alone would read as pop or marker.
    let clash = |low: u8| form == 0 && low == 0 && matches!(flags, 0x40 | 0x80);
    let pick = |want: fn(Len) -> bool| {
        (0..8u8).find(|&low| {
            let (c, unsure) = cells[usize::from(low)];
            !unsure && want(c) && fits(c) && !clash(low)
        })
    };
    pick(|c| matches!(c, Fixed(_)))
        .or_else(|| pick(|c| c == L1))
        .or_else(|| pick(|c| c == L2))
}

fn encode_event(out: &mut Vec<u8>, e: &Event) -> Result<(), EncodeError> {
    match e {
        Event::Pop => out.push(0x40),
        Event::Marker => out.push(0x80),
        Event::Push { key, flags } => {
            check_flags(*flags)?;
            let form = key_form(key)?;
            out.push(flags | 0x20 | (form << 3));
            put_key(out, form, key);
        }
        Event::Value { key, value, flags } => {
            check_flags(*flags)?;
            if value.len() > 0xFFFF {
                return Err(EncodeError::ValueTooLong(value.len()));
            }
            let mut form = key_form(key)?;
            // 2- and 3-byte keys have no confirmed L2 cell: those values
            // fall back to the length-prefixed key form (spec silent).
            let low = match confirmed_cell(form, value.len(), *flags) {
                Some(low) => low,
                None => {
                    form = 3;
                    confirmed_cell(3, value.len(), *flags)
                        .ok_or(EncodeError::ValueTooLong(value.len()))?
                }
            };
            out.push(flags | (form << 3) | low);
            put_key(out, form, key);
            match LENGTHS[usize::from(form)][usize::from(low)].0 {
                Fixed(_) => {}
                L1 => out.push(value.len() as u8),
                L2 => out.extend_from_slice(&(value.len() as u16).to_be_bytes()),
            }
            out.extend_from_slice(value);
        }
    }
    Ok(())
}

fn check_flags(flags: u8) -> Result<(), EncodeError> {
    if flags & 0x3F == 0 {
        Ok(())
    } else {
        Err(EncodeError::BadFlags(flags))
    }
}

/// Encodes events as one stream, using only confirmed forms (§2.4 writer
/// rule). `decode(&encode(e)?)` gives back the same events.
pub fn encode(events: &[Event]) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::new();
    for e in events {
        encode_event(&mut out, e)?;
    }
    Ok(out)
}

/// Splits events into page data of at most `capacity` bytes each (4076
/// for a chain page, STO-02). Every page after the first starts with
/// pushes restating the path in effect (§2.5, §2.7 writer); no instruction
/// crosses a page. The first page starts with an empty path; prepend
/// [`ROOT_PREFIX`] yourself for page 1. Pages do not pop back to an empty
/// path at their end (spec silent; the next page starts empty anyway).
pub fn encode_pages(events: &[Event], capacity: usize) -> Result<Vec<Vec<u8>>, EncodeError> {
    let mut pages = vec![Vec::new()];
    let mut path: Vec<Key> = Vec::new();
    for e in events {
        let mut instr = Vec::new();
        encode_event(&mut instr, e)?;
        let last = pages.len() - 1;
        if pages[last].len() + instr.len() > capacity {
            let mut page = Vec::new();
            for key in &path {
                encode_event(
                    &mut page,
                    &Event::Push {
                        key: key.clone(),
                        flags: 0,
                    },
                )?;
            }
            if page.len() + instr.len() > capacity {
                return Err(EncodeError::DoesNotFit);
            }
            pages.push(page);
        }
        let last = pages.len() - 1;
        pages[last].extend_from_slice(&instr);
        match e {
            Event::Push { key, .. } => path.push(key.clone()),
            Event::Pop => {
                path.pop();
            }
            _ => {}
        }
    }
    Ok(pages)
}

/// Splits a large value into [`SLICE_LEN`]-byte value events with keys
/// `first`, `first + 1`, … (big-endian, same length), as §2.5 describes.
/// Spec silent on the first key and the step; +1 is the simplest
/// increasing choice.
pub fn slice_value(first: &[u8], value: &[u8]) -> Result<Vec<Event>, EncodeError> {
    let mut key = first.to_vec();
    let mut out = Vec::new();
    for (i, chunk) in value.chunks(SLICE_LEN).enumerate() {
        if i > 0 {
            increment(&mut key).ok_or(EncodeError::KeyOverflow)?;
        }
        out.push(Event::Value {
            key: key.clone(),
            value: chunk.to_vec(),
            flags: 0,
        });
    }
    Ok(out)
}

fn increment(key: &mut [u8]) -> Option<()> {
    for b in key.iter_mut().rev() {
        let (v, carry) = b.overflowing_add(1);
        *b = v;
        if !carry {
            return Some(());
        }
    }
    None
}

/// A page that could not be read during [`reassemble`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileError {
    Page(PageError),
    Stream { page: u32, error: StreamError },
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Page(e) => e.fmt(f),
            Self::Stream { page, error } => write!(f, "page {page}: {error}"),
        }
    }
}

impl std::error::Error for FileError {}

/// Path → value view: the map key is the value's path followed by its key.
pub type View = BTreeMap<Vec<Key>, Vec<u8>>;

/// Walks the STO-02 chain, decodes each page (checked with `Page::read`)
/// and joins slices (§2.5): a value of exactly [`SLICE_LEN`] bytes is
/// continued by the next value instruction in chain order when that one
/// has the same path and a greater key (byte order); the joined value is
/// stored under the first slice's key.
///
/// Spec silent, chosen: page 1 is not included (it is the STO-03b index;
/// decode it with [`decode_page`]); a (path, key) seen twice keeps the last
/// value; a lone value of exactly 1000 bytes is kept as is.
pub fn reassemble(file: &[u8]) -> Result<View, FileError> {
    let mut view = View::new();
    // The entry being joined: its full map key, and the last slice's key
    // and length.
    let mut open: Option<(Vec<Key>, Key, usize)> = None;
    for page in chain(file) {
        let page = Page::read(file, page.number()).map_err(FileError::Page)?;
        let instrs = decode_page(page.data(), false).map_err(|error| FileError::Stream {
            page: page.number(),
            error,
        })?;
        for i in instrs {
            let Event::Value { key, value, .. } = i.event else {
                continue;
            };
            if let Some((full, last, len)) = &mut open {
                let same_path = full.len() == i.path.len() + 1 && full[..i.path.len()] == i.path;
                if *len == SLICE_LEN && same_path && key > *last {
                    if let Some(v) = view.get_mut(full) {
                        v.extend_from_slice(&value);
                    }
                    (*last, *len) = (key, value.len());
                    continue;
                }
            }
            let mut full = i.path;
            full.push(key.clone());
            open = Some((full.clone(), key, value.len()));
            view.insert(full, value);
        }
    }
    Ok(view)
}
