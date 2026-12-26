//! STO-04 v1.1 §2.3–§2.4: text values.
//!
//! - [`scsu_decode`]: a complete SCSU decoder (Unicode Technical Standard
//!   #6): single-byte and Unicode modes, static, dynamic and extended
//!   windows, quote tags.
//! - [`scsu_encode`]: an SCSU encoder making FileMaker Pro's observed
//!   choices (§2.3 table); where its heuristic is unknown (🔸), a simple
//!   valid choice, marked "chosen".
//! - [`encode_text`] / [`decode_text`]: SCSU, then every byte XOR `5A`;
//!   [`decode_text_chars`] stops after a number of characters.
//! - [`store_text`] / [`load_text`]: the three storage forms of §2.4;
//!   [`text_items`]: the leaf items of a text at a full key, a node with its
//!   `80` marker (v1.1). Headers are never XORed, only the text bytes.
//!
//! Text is stored exactly as given: FileMaker's line break is CR (`0D`,
//! §2.3), and [`fm_line_breaks`] converts LF and CR LF to it; neither
//! encoder nor decoder changes line breaks.

use std::fmt;

use crate::stream::{EncodeError, FullKey, Key, SLICE_LEN, SliceHeader, parse_header, slice_value};
use crate::tree::{Item, ItemKey};

/// The XOR applied to every SCSU byte (§2.3 step 2).
pub const XOR: u8 = 0x5A;

/// Largest text stored directly (§2.4).
pub const DIRECT_MAX: usize = 1000;

/// UTS #6 static windows 0–7.
const STATIC: [u32; 8] = [
    0x0000, 0x0080, 0x0100, 0x0300, 0x2000, 0x2080, 0x2100, 0x3000,
];

/// UTS #6 initial dynamic windows 0–7.
const DYNAMIC: [u32; 8] = [
    0x0080, 0x00C0, 0x0400, 0x0600, 0x0900, 0x3040, 0x30A0, 0xFF00,
];

/// UTS #6 window offset codes F9–FF.
const SPECIAL: [u32; 7] = [0x00C0, 0x0250, 0x0370, 0x0530, 0x3040, 0x30A0, 0xFF60];

// Single-byte mode tags.
const SQ0: u8 = 0x01;
const SDX: u8 = 0x0B;
const SQU: u8 = 0x0E;
const SCU: u8 = 0x0F;
const SC0: u8 = 0x10;
const SD0: u8 = 0x18;
// Unicode mode tags.
const UC0: u8 = 0xE0;
const UD0: u8 = 0xE8;
const UQU: u8 = 0xF0;
const UDX: u8 = 0xF1;

/// Why bytes are not valid SCSU text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    /// The bytes end inside a tag's arguments.
    Truncated { offset: usize },
    /// A reserved tag (`0C` in single-byte mode, `F2` in Unicode mode).
    ReservedTag { offset: usize, tag: u8 },
    /// A window definition with a reserved offset code (`00`, `A8`–`F8`).
    ReservedOffset { offset: usize, code: u8 },
    /// A character beyond U+10FFFF from an extended window.
    BadChar { offset: usize },
    /// A UTF-16 surrogate without its pair.
    LoneSurrogate,
    /// A node header that is not one of the [`SliceHeader`] forms, or
    /// whose byte length is not that of the data.
    BadHeader,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bad text value: {self:?}")
    }
}

impl std::error::Error for TextError {}

/// The window offset of define code `x` (UTS #6 table), `None` if
/// reserved.
fn offset_of(x: u8) -> Option<u32> {
    match x {
        0x01..=0x67 => Some(u32::from(x) * 0x80),
        0x68..=0xA7 => Some(u32::from(x) * 0x80 + 0xAC00),
        0xF9..=0xFF => Some(SPECIAL[usize::from(x - 0xF9)]),
        _ => None,
    }
}

fn push_cp(out: &mut Vec<u16>, cp: u32) {
    if cp >= 0x10000 {
        let v = cp - 0x10000;
        out.push(0xD800 | (v >> 10) as u16);
        out.push(0xDC00 | (v & 0x3FF) as u16);
    } else {
        out.push(cp as u16);
    }
}

/// Decodes SCSU `bytes` (UTS #6) from the initial state: single-byte mode,
/// window 0 active, default dynamic windows. UTF-16 pairs may be split
/// across quotes and modes; a lone surrogate is an error.
pub fn scsu_decode(bytes: &[u8]) -> Result<String, TextError> {
    scsu_decode_chars(bytes, usize::MAX).map(|(s, _)| s)
}

/// As [`scsu_decode`], stopping once `chars` characters are decoded:
/// the text and the number of bytes it took.
pub fn scsu_decode_chars(bytes: &[u8], chars: usize) -> Result<(String, usize), TextError> {
    scsu_decode_until(bytes, chars, |u| !(0xD800..0xDC00).contains(u))
}

/// [`scsu_decode`], stopping once `max` of the UTF-16 units that `counts`
/// are decoded.
fn scsu_decode_until(
    bytes: &[u8],
    max: usize,
    counts: impl Fn(&u16) -> bool,
) -> Result<(String, usize), TextError> {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut win = DYNAMIC;
    let mut active = 0usize;
    let mut unicode = false;
    let mut i = 0;
    let (mut seen, mut done) = (0, 0);
    while i < bytes.len() {
        done += units[seen..].iter().filter(|u| counts(u)).count();
        seen = units.len();
        if done >= max {
            break;
        }
        let at = i;
        let b = bytes[i];
        let arg = |n: usize| -> Result<&[u8], TextError> {
            bytes
                .get(at + 1..at + 1 + n)
                .ok_or(TextError::Truncated { offset: at })
        };
        let define =
            |code: u8| offset_of(code).ok_or(TextError::ReservedOffset { offset: at, code });
        let extended = |a: &[u8]| -> (usize, u32) {
            let v = u32::from(u16::from_be_bytes([a[0], a[1]]));
            ((v >> 13) as usize, 0x10000 + (v & 0x1FFF) * 0x80)
        };
        i += 1;
        if unicode {
            match b {
                UC0..=0xE7 => {
                    active = usize::from(b - UC0);
                    unicode = false;
                }
                UD0..=0xEF => {
                    let a = arg(1)?;
                    active = usize::from(b - UD0);
                    win[active] = define(a[0])?;
                    unicode = false;
                    i += 1;
                }
                UQU => {
                    let a = arg(2)?;
                    units.push(u16::from_be_bytes([a[0], a[1]]));
                    i += 2;
                }
                UDX => {
                    let a = arg(2)?;
                    let (n, off) = extended(a);
                    active = n;
                    win[n] = off;
                    unicode = false;
                    i += 2;
                }
                0xF2 => return Err(TextError::ReservedTag { offset: at, tag: b }),
                _ => {
                    let a = arg(1)?;
                    units.push(u16::from_be_bytes([b, a[0]]));
                    i += 1;
                }
            }
            continue;
        }
        let cp = match b {
            0x00 | 0x09 | 0x0A | 0x0D | 0x20..=0x7F => u32::from(b),
            0x80..=0xFF => win[active] + u32::from(b - 0x80),
            SQ0..=0x08 => {
                let a = arg(1)?;
                let n = usize::from(b - SQ0);
                i += 1;
                if a[0] < 0x80 {
                    STATIC[n] + u32::from(a[0])
                } else {
                    win[n] + u32::from(a[0] - 0x80)
                }
            }
            SDX => {
                let a = arg(2)?;
                let (n, off) = extended(a);
                active = n;
                win[n] = off;
                i += 2;
                continue;
            }
            0x0C => return Err(TextError::ReservedTag { offset: at, tag: b }),
            SQU => {
                let a = arg(2)?;
                units.push(u16::from_be_bytes([a[0], a[1]]));
                i += 2;
                continue;
            }
            SCU => {
                unicode = true;
                continue;
            }
            SC0..=0x17 => {
                active = usize::from(b - SC0);
                continue;
            }
            SD0..=0x1F => {
                let a = arg(1)?;
                active = usize::from(b - SD0);
                win[active] = define(a[0])?;
                i += 1;
                continue;
            }
        };
        if cp > 0x10FFFF {
            return Err(TextError::BadChar { offset: at });
        }
        push_cp(&mut units, cp);
    }
    let text = String::from_utf16(&units).map_err(|_| TextError::LoneSurrogate)?;
    Ok((text, i))
}

/// The window offset code for a window holding BMP character `c`, if one
/// exists: a special code F9–FF first (FileMaker used `FB` = U+0370 for
/// Greek), else `c / 80`; CJK and Hangul (U+3400–U+DFFF) have none.
fn define_code(c: u32) -> Option<u8> {
    if let Some(k) = SPECIAL.iter().position(|&o| (o..o + 0x80).contains(&c)) {
        return Some(0xF9 + k as u8);
    }
    match c {
        0x0080..=0x337F => Some((c >> 7) as u8),
        0xE000..=0xFFFF => Some(((c - 0xAC00) >> 7) as u8),
        _ => None,
    }
}

/// Encodes `text` as SCSU with FileMaker Pro's observed choices (§2.3), in
/// single-byte mode until a character needs Unicode mode:
/// - ASCII (`00`, tab, LF, CR, `20`–`7F`) as itself, whatever the window;
///   other C0 controls quoted from static window 0 (`01 xx`);
/// - a character in the active window as one byte;
/// - in another dynamic window: change to it (`ÿĀ` → `FF 11 C0`; chosen:
///   always change, never quote);
/// - in a static window: quote it each time (`€` → `06 2C`);
/// - other BMP characters with a window offset code: define a window and
///   use it (`Ω` → `1B FB B9`); supplementary characters: define an
///   extended window (`😀` → `0B 61 EC 80`). FileMaker used window 3 for
///   both; chosen: windows are redefined in turn 3, 4, … 7, 0, 1, 2, so a
///   single redefinition is window 3;
/// - anything else (CJK, Hangul): switch to Unicode mode (`0F`), UTF-16BE,
///   and stay there (`x日y` → `78 0F 65 E5 00 79`); a unit whose high byte
///   is a tag (`E0`–`F2`) is quoted with `F0`.
pub fn scsu_encode(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut win = DYNAMIC;
    let mut active = 0usize;
    let mut next = 3usize;
    let mut unicode = false;
    let in_win = |o: u32, c: u32| (o..o + 0x80).contains(&c);
    for ch in text.chars() {
        let c = u32::from(ch);
        if unicode {
            let mut buf = [0u16; 2];
            for u in ch.encode_utf16(&mut buf) {
                let [hi, lo] = u.to_be_bytes();
                if (UC0..=0xF2).contains(&hi) {
                    out.push(UQU);
                }
                out.extend_from_slice(&[hi, lo]);
            }
            continue;
        }
        if matches!(c, 0x00 | 0x09 | 0x0A | 0x0D | 0x20..=0x7F) {
            out.push(c as u8);
            continue;
        }
        if c < 0x20 {
            out.extend_from_slice(&[SQ0, c as u8]);
            continue;
        }
        if !in_win(win[active], c) {
            if let Some(n) = (0..8).find(|&n| in_win(win[n], c)) {
                active = n;
                out.push(SC0 + n as u8);
            } else if let Some(n) = (0..8).find(|&n| in_win(STATIC[n], c)) {
                out.extend_from_slice(&[SQ0 + n as u8, (c - STATIC[n]) as u8]);
                continue;
            } else if c >= 0x10000 {
                let off = (c - 0x10000) >> 7;
                let v = ((next as u32) << 13 | off) as u16;
                out.push(SDX);
                out.extend_from_slice(&v.to_be_bytes());
                win[next] = 0x10000 + off * 0x80;
                active = next;
                next = (next + 1) % 8;
            } else if let Some(code) = define_code(c) {
                out.extend_from_slice(&[SD0 + next as u8, code]);
                win[next] = offset_of(code).unwrap_or(0);
                active = next;
                next = (next + 1) % 8;
            } else {
                out.push(SCU);
                unicode = true;
                let [hi, lo] = (c as u16).to_be_bytes();
                out.extend_from_slice(&[hi, lo]);
                continue;
            }
        }
        out.push(0x80 + (c - win[active]) as u8);
    }
    out
}

/// The character count of §2.4: UTF-16 code units (`😀` counts 2).
pub fn char_count(text: &str) -> usize {
    text.encode_utf16().count()
}

/// LF and CR LF as CR, FileMaker's line break (§2.3).
pub fn fm_line_breaks(text: &str) -> String {
    text.replace("\r\n", "\r").replace('\n', "\r")
}

fn xor(bytes: &mut [u8]) {
    for b in bytes {
        *b ^= XOR;
    }
}

/// The stored bytes of `text`: [`scsu_encode`], then XOR `5A`. Latin-1
/// is one byte per character (`Clé` = `43 6C E9`, LOC-02 §2.4); 🔸 LOC-02
/// leaves other characters open, SCSU is kept for them.
pub fn encode_text(text: &str) -> Vec<u8> {
    let mut b = scsu_encode(text);
    xor(&mut b);
    b
}

/// Undoes [`encode_text`] on any valid SCSU.
pub fn decode_text(stored: &[u8]) -> Result<String, TextError> {
    decode_text_chars(stored, usize::MAX).map(|(s, _)| s)
}

/// As [`decode_text`], stopping once `chars` characters are decoded: the
/// text and the number of stored bytes it took.
pub fn decode_text_chars(stored: &[u8], chars: usize) -> Result<(String, usize), TextError> {
    let mut b = stored.to_vec();
    xor(&mut b);
    scsu_decode_chars(&b, chars)
}

/// As [`decode_text`], stopping once `units` UTF-16 units are decoded: the
/// text and the number of stored bytes it took.
pub fn decode_text_units(stored: &[u8], units: usize) -> Result<(String, usize), TextError> {
    // A unit takes at most four bytes, with the change of window before it:
    // the rest of a long value is not copied for each text in it.
    let most = units.saturating_mul(4).saturating_add(16);
    let mut b = stored[..most.min(stored.len())].to_vec();
    xor(&mut b);
    scsu_decode_until(&b, units, |_| true)
}

/// How a text value is stored under its field key (§2.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextValue {
    /// The value itself, under the field key.
    Direct(Vec<u8>),
    /// A node under the field key: (key, value) children, the header under
    /// `00`, then the data under `01`, `02`, … (1 000-byte slices). Written
    /// with the node marker `80` on its path (v1.1, [`text_items`]).
    Node(Vec<(Key, Vec<u8>)>),
}

/// The §2.4 form of `text` (stored bytes `b`, `n` UTF-16 units):
/// - `b.len() == n` and ≤ 1 000: direct;
/// - else ≤ 1 000 bytes: node, 8-byte header, data under `01`;
/// - else: node, 12-byte header, 1 000-byte slices.
///
/// FileMaker once wrote the 12-byte form for a 3-byte text (🔸 `ÿĀ`); the
/// rule above is the one observed everywhere else. The empty text is
/// `Direct([])`; an empty field has no value at all (§2.1), so a caller
/// does not store it.
pub fn store_text(text: &str) -> Result<TextValue, EncodeError> {
    let b = encode_text(text);
    let n = char_count(text);
    if b.len() == n && b.len() <= DIRECT_MAX {
        return Ok(TextValue::Direct(b));
    }
    let chars = u32::try_from(n).map_err(|_| EncodeError::ValueTooLong(b.len()))?;
    let form = if b.len() <= SLICE_LEN {
        SliceHeader::ShortText { chars }
    } else {
        SliceHeader::Text { chars }
    };
    Ok(TextValue::Node(
        slice_value(&b, form)?
            .into_iter()
            .filter_map(|e| match e {
                crate::stream::Event::Value { key, value, .. } => Some((key, value)),
                _ => None,
            })
            .collect(),
    ))
}

/// Reads a text value: a direct value as is, or a node's header and its
/// joined data ([`crate::stream::join_slices`]). Either text header form,
/// or the 4-byte form, is accepted; its byte length must be the data's.
/// Spec silent, chosen: the character count is not checked.
pub fn load_text(header: Option<&[u8]>, data: &[u8]) -> Result<String, TextError> {
    if let Some(h) = header {
        match parse_header(h) {
            Some((len, _)) if len == data.len() => {}
            _ => return Err(TextError::BadHeader),
        }
    }
    decode_text(data)
}

/// The leaf items of `text` stored at full key `at` (§2.4), in key order:
/// the direct value at `at`, or the node marker `80` at path `at` (v1.1:
/// every text node carries it) followed by the header and the slices.
pub fn text_items(at: &[Key], text: &str) -> Result<Vec<Item>, EncodeError> {
    Ok(match store_text(text)? {
        TextValue::Direct(b) => vec![(ItemKey::value(at.to_vec()), b)],
        TextValue::Node(children) => std::iter::once((ItemKey::marker(at.to_vec()), vec![]))
            .chain(children.into_iter().map(|(k, v)| {
                let mut full: FullKey = at.to_vec();
                full.push(k);
                (ItemKey::value(full), v)
            }))
            .collect(),
    })
}
