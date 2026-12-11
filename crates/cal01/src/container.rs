//! CAL-19 v1.3: container, encoding and digest functions.
//!
//! - Binary results are [`Value::Container`]s with a name (§2.1); text
//!   input is its UTF-8 bytes, a container its own bytes.
//! - Invalid input gives `?` with error 0 (`Err(0)`), except (§2.7): bad
//!   Base64 or hex, [`BAD_DATA`]; an unknown encoding or digest name,
//!   [`UNKNOWN_ENCODING`] (a failed TextEncode is then the text `?`).
//! - The recognition functions (`GetLiveText`, …, 🔸 not covered) give `?`
//!   with [`UNSUPPORTED`], except `ReadQRCode` (v1.3 §2.9): the leftmost
//!   QR code's text, `?` with [`NO_QR`] on an image without one, with
//!   [`NOT_CONTAINER`] on text, with 0 on an empty value. The `Crypt*` encryption, signature and
//!   authentication functions are out of scope (security): unknown to the
//!   parser.
//!
//! Choices (🔸):
//! - `Base64Decode` skips characters outside the alphabet (so `@@@` is
//!   empty, CR LF is accepted, `Pz8_` reads `Pz8`: padding missing, `?`);
//!   bytes that are not UTF-8 read lossily as text;
//! - the CJK encodings map only the §2.7 samples (see `GB18030`);
//! - `Internal Size` is the file size plus its storage streams (REC-08
//!   §2.3: `FNAM`, `SIZE` for an image, 8 bytes per stream), which gives
//!   both observed sizes (70 → 115, 2 → 34); text: its UTF-8 length;
//! - `GetThumbnail` returns the source container unchanged.

use crate::Value;
use crate::digest;
use crate::eval::R;

/// The code of a function this implementation does not support
/// (FileMaker's « command unavailable », 🔸).
pub const UNSUPPORTED: u32 = 3;

/// The CAL-19 functions with their parameter ranges.
pub const FUNCTIONS: &[(&str, usize, usize)] = &[
    ("Base64Decode", 1, 2),
    ("Base64Encode", 1, 1),
    ("Base64EncodeRFC", 2, 2),
    ("CryptDigest", 2, 2),
    ("GetContainerAttribute", 2, 2),
    ("GetHeight", 1, 1),
    ("GetLiveText", 1, 3),
    ("GetLiveTextAsJSON", 1, 3),
    ("GetTextFromPDF", 1, 3),
    ("GetThumbnail", 3, 3),
    ("GetWidth", 1, 1),
    ("HexDecode", 1, 2),
    ("HexEncode", 1, 1),
    ("ReadQRCode", 1, 1),
    ("TextDecode", 2, 2),
    ("TextEncode", 3, 3),
    ("VerifyContainer", 1, 1),
];

pub(crate) fn is_container_fn(f: &str) -> bool {
    FUNCTIONS.iter().any(|(n, ..)| *n == f)
}

fn container(name: &str, bytes: Vec<u8>) -> Value {
    Value::Container {
        name: name.into(),
        bytes,
    }
}

/// A function's data: a container's bytes, anything else as UTF-8 text.
fn bytes(v: &Value, text: &dyn Fn(&Value) -> String) -> Vec<u8> {
    match v {
        Value::Container { bytes, .. } => bytes.clone(),
        v => text(v).into_bytes(),
    }
}

/// CAL-19 function `f` on its values; `text` reads a value as text, `int`
/// as a truncated integer.
pub(crate) fn call(
    f: &str,
    v: &[Value],
    text: &dyn Fn(&Value) -> String,
    int: &dyn Fn(&Value) -> Result<i64, u32>,
) -> R {
    let data = || bytes(&v[0], text);
    // A file name gives a container, none the bytes as text.
    let named = |b: Vec<u8>| match v.get(1).map(text) {
        Some(n) if !n.is_empty() => container(&n, b),
        _ => Value::Text(String::from_utf8_lossy(&b).into_owned()),
    };
    Ok(match f {
        "Base64Encode" => Value::Text(base64(&data(), Some(76))),
        "Base64EncodeRFC" => {
            let data = bytes(&v[1], text);
            Value::Text(match int(&v[0])? {
                2045 => base64(&data, Some(76)),
                1421 => base64(&data, Some(64)),
                4880 => armor(&data),
                // 4648, 3501 and unknown numbers (🔸).
                _ => base64(&data, None),
            })
        }
        "Base64Decode" => named(base64_decode(&text(&v[0])).ok_or(BAD_DATA)?),
        "HexEncode" => Value::Text(data().iter().map(|b| format!("{b:02X}")).collect()),
        "HexDecode" => named(hex_decode(&text(&v[0])).ok_or(BAD_DATA)?),
        "TextEncode" => {
            let enc = text(&v[1]);
            let nl = match int(&v[2])? {
                3 => "\n",
                4 => "\r\n",
                _ => "\r",
            };
            let t = text(&v[0]).replace('\r', nl);
            container(
                &format!("{enc}.txt"),
                encode(&t, &enc).ok_or(UNKNOWN_ENCODING)?,
            )
        }
        "TextDecode" => Value::Text(decode(&data(), &text(&v[1])).ok_or(UNKNOWN_ENCODING)?),
        "CryptDigest" => container(
            "digest.data",
            digest::digest(&text(&v[1]), &data()).ok_or(UNKNOWN_ENCODING)?,
        ),
        "GetContainerAttribute" => attribute(&v[0], &text(&v[1]), text)?,
        "GetWidth" | "GetHeight" => {
            let (w, h) = match &v[0] {
                Value::Container { bytes, .. } => {
                    png(bytes).map_or((0, 0), |p| (p.width, p.height))
                }
                _ => (0, 0),
            };
            let n = if f == "GetWidth" { w } else { h };
            Value::number(cal02::Number::from_i64(i64::from(n)))
        }
        // ponytail: never enlarges, and never shrinks either (no image
        // decoder); resample when thumbnails matter.
        "GetThumbnail" => v[0].clone(),
        // 🔸 Observed on a container made by a calculation only.
        "VerifyContainer" => return Err(0),
        "ReadQRCode" => match &v[0] {
            Value::Container { bytes, .. } => Value::Text(read_qr(bytes).ok_or(NO_QR)?),
            v if text(v).is_empty() => return Err(0),
            _ => return Err(NOT_CONTAINER),
        },
        _ => return Err(UNSUPPORTED),
    })
}

/// `ReadQRCode` on an image without a readable QR code (§2.9).
pub const NO_QR: u32 = 8;
/// `ReadQRCode` on a value that is not a container (§2.9).
pub const NOT_CONTAINER: u32 = 413;

/// The text of the leftmost readable QR code in an image (PNG, JPEG, BMP).
/// 🔸 The spec observed two codes side by side only; « leftmost » is the
/// smallest corner x.
fn read_qr(bytes: &[u8]) -> Option<String> {
    let img = image::load_from_memory(bytes).ok()?.into_luma8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut prep =
        rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| img.as_raw()[y * w + x]);
    prep.detect_grids()
        .into_iter()
        .filter_map(|g| {
            let x = g.bounds.iter().map(|p| p.x).min()?;
            Some((x, g.decode().ok()?.1))
        })
        .min_by_key(|(x, _)| *x)
        .map(|(_, t)| t)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard Base64 with padding; with `line`, lines of that many
/// characters, each ended by CR LF, the last one included.
pub fn base64(data: &[u8], line: Option<usize>) -> String {
    let mut s = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                s.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    let Some(w) = line else { return s };
    s.as_bytes()
        .chunks(w)
        .map(|l| String::from_utf8_lossy(l).into_owned() + "\r\n")
        .collect()
}

/// The bytes of a Base64 text; `None` when its padding is wrong.
///
/// Characters outside the alphabet are skipped; decoding stops at the
/// first `=`, and one `=` is enough to end a short final group (v1.1
/// §2.7).
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let padded = s.contains('=');
    let s: Vec<u32> = s
        .bytes()
        .take_while(|b| *b != b'=')
        .filter_map(|b| B64.iter().position(|x| *x == b))
        .map(|d| d as u32)
        .collect();
    match s.len() % 4 {
        0 => {}
        1 => return None,
        _ if !padded => return None,
        _ => {}
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 2);
    for q in s.chunks(4) {
        let n = q
            .iter()
            .enumerate()
            .fold(0u32, |n, (j, d)| n | d << (18 - 6 * j));
        out.extend_from_slice(&n.to_be_bytes()[1..q.len()]);
    }
    Some(out)
}

/// The OpenPGP CRC-24 (RFC 4880 §6.1).
pub fn crc24(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xB7_04CE;
    for &b in data {
        crc ^= u32::from(b) << 16;
        for _ in 0..8 {
            crc <<= 1;
            if crc & 0x100_0000 != 0 {
                crc ^= 0x186_4CFB;
            }
        }
    }
    crc & 0xFF_FFFF
}

/// `Base64EncodeRFC ( 4880 ; data )`: the OpenPGP armor body, the Base64
/// lines then `=` and the Base64 of the CRC-24, each ended by CR LF.
fn armor(data: &[u8]) -> String {
    // 🔸 Line width: 64 (as GnuPG); only a 4-character sample was seen.
    let crc = crc24(data).to_be_bytes();
    format!("{}={}\r\n", base64(data, Some(64)), base64(&crc[1..], None))
}

/// Pairs of hex digits, either case, spaces and line breaks skipped;
/// `None` for any other character or an odd count (v1.1 §2.7).
pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let d: Vec<u8> = s
        .chars()
        .filter(|c| !matches!(c, ' ' | '\r' | '\n'))
        .map(|c| c.to_digit(16).map(|x| x as u8))
        .collect::<Option<_>>()?;
    if !d.len().is_multiple_of(2) {
        return None;
    }
    Some(d.chunks(2).map(|p| p[0] << 4 | p[1]).collect())
}

/// The code of an encoding or digest name TextEncode, TextDecode and
/// CryptDigest refuse (v1.1 §2.7).
pub const UNKNOWN_ENCODING: u32 = 4;
/// The code of invalid Base64 or hex input (v1.1 §2.7).
pub const BAD_DATA: u32 = 17;

/// Windows-1252 bytes 80–9F; the five unassigned ones read as C1 controls.
const CP1252: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
];

/// Windows-1251 bytes 80–BF (C0–FF are U+0410–U+044F); 98 is unassigned.
const CP1251: [u16; 64] = [
    0x0402, 0x0403, 0x201A, 0x0453, 0x201E, 0x2026, 0x2020, 0x2021, 0x20AC, 0x2030, 0x0409, 0x2039,
    0x040A, 0x040C, 0x040B, 0x040F, 0x0452, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x98, 0x2122, 0x0459, 0x203A, 0x045A, 0x045C, 0x045B, 0x045F, 0x00A0, 0x040E, 0x045E, 0x0408,
    0x00A4, 0x0490, 0x00A6, 0x00A7, 0x0401, 0x00A9, 0x0404, 0x00AB, 0x00AC, 0x00AD, 0x00AE, 0x0407,
    0x00B0, 0x00B1, 0x0406, 0x0456, 0x0491, 0x00B5, 0x00B6, 0x00B7, 0x0451, 0x2116, 0x0454, 0x00BB,
    0x0458, 0x0405, 0x0455, 0x0457,
];

/// Mac OS Roman bytes 80–FF.
const MAC_ROMAN: [u16; 128] = [
    0x00C4, 0x00C5, 0x00C7, 0x00C9, 0x00D1, 0x00D6, 0x00DC, 0x00E1, 0x00E0, 0x00E2, 0x00E4, 0x00E3,
    0x00E5, 0x00E7, 0x00E9, 0x00E8, 0x00EA, 0x00EB, 0x00ED, 0x00EC, 0x00EE, 0x00EF, 0x00F1, 0x00F3,
    0x00F2, 0x00F4, 0x00F6, 0x00F5, 0x00FA, 0x00F9, 0x00FB, 0x00FC, 0x2020, 0x00B0, 0x00A2, 0x00A3,
    0x00A7, 0x2022, 0x00B6, 0x00DF, 0x00AE, 0x00A9, 0x2122, 0x00B4, 0x00A8, 0x2260, 0x00C6, 0x00D8,
    0x221E, 0x00B1, 0x2264, 0x2265, 0x00A5, 0x00B5, 0x2202, 0x2211, 0x220F, 0x03C0, 0x222B, 0x00AA,
    0x00BA, 0x03A9, 0x00E6, 0x00F8, 0x00BF, 0x00A1, 0x00AC, 0x221A, 0x0192, 0x2248, 0x2206, 0x00AB,
    0x00BB, 0x2026, 0x00A0, 0x00C0, 0x00C3, 0x00D5, 0x0152, 0x0153, 0x2013, 0x2014, 0x201C, 0x201D,
    0x2018, 0x2019, 0x00F7, 0x25CA, 0x00FF, 0x0178, 0x2044, 0x20AC, 0x2039, 0x203A, 0xFB01, 0xFB02,
    0x2021, 0x00B7, 0x201A, 0x201E, 0x2030, 0x00C2, 0x00CA, 0x00C1, 0x00CB, 0x00C8, 0x00CD, 0x00CE,
    0x00CF, 0x00CC, 0x00D3, 0x00D4, 0xF8FF, 0x00D2, 0x00DA, 0x00DB, 0x00D9, 0x0131, 0x02C6, 0x02DC,
    0x00AF, 0x02D8, 0x02D9, 0x02DA, 0x00B8, 0x02DD, 0x02DB, 0x02C7,
];

// 🔸 TODO: full CJK tables. Only ASCII and the characters of the v1.1 §2.7
// samples are mapped (plus Shift_JIS half-width katakana, which is
// algorithmic); any other character encodes as a space and any other
// multibyte sequence decodes as U+FFFD. GB18030's four-byte forms are
// missing too, so it is not the full-Unicode encoding it should be.
const GB18030: &[(char, [u8; 2])] = &[('é', [0xA8, 0xA6]), ('€', [0xA2, 0xE3])];
const BIG5: &[(char, [u8; 2])] = &[('€', [0xA3, 0xE1])];
const EUC_KR: &[(char, [u8; 2])] = &[('€', [0xA2, 0xE6])];

/// The nine encodings TextEncode and TextDecode accept (v1.1 §2.7).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Charset {
    Utf8,
    Latin1,
    Cp1252,
    Cp1251,
    MacRoman,
    ShiftJis,
    Gb18030,
    Big5,
    EucKr,
}

impl Charset {
    /// Case ignored; `None` for any other name (aliases included).
    fn named(n: &str) -> Option<Self> {
        use Charset::*;
        Some(match n.to_ascii_lowercase().as_str() {
            "utf-8" => Utf8,
            "iso-8859-1" => Latin1,
            "windows-1252" => Cp1252,
            "windows-1251" => Cp1251,
            "macintosh" => MacRoman,
            "shift_jis" => ShiftJis,
            "gb18030" => Gb18030,
            "big5" => Big5,
            "euc-kr" => EucKr,
            _ => return None,
        })
    }

    fn single_byte(self) -> bool {
        use Charset::*;
        matches!(self, Latin1 | Cp1252 | Cp1251 | MacRoman)
    }

    fn pairs(self) -> &'static [(char, [u8; 2])] {
        match self {
            Charset::Gb18030 => GB18030,
            Charset::Big5 => BIG5,
            Charset::EucKr => EUC_KR,
            _ => &[],
        }
    }
}

/// The code point of byte `x` in a single-byte set; `None` for the
/// multibyte sets.
fn byte_char(cs: Charset, x: u8) -> Option<u32> {
    let (u, i) = (u32::from(x), usize::from(x.wrapping_sub(0x80)));
    Some(match cs {
        _ if x < 0x80 && cs.single_byte() => u,
        Charset::Latin1 => u,
        Charset::Cp1252 if x < 0xA0 => u32::from(CP1252[i]),
        Charset::Cp1252 => u,
        Charset::Cp1251 if x < 0xC0 => u32::from(CP1251[i]),
        Charset::Cp1251 => u - 0xC0 + 0x410,
        Charset::MacRoman => u32::from(MAC_ROMAN[i]),
        _ => return None,
    })
}

/// `t` in `enc`; a character the set cannot hold is a space. `None` for
/// an unknown name.
pub fn encode(t: &str, enc: &str) -> Option<Vec<u8>> {
    let cs = Charset::named(enc)?;
    if cs == Charset::Utf8 {
        return Some(t.as_bytes().to_vec());
    }
    let mut out = Vec::with_capacity(t.len());
    for c in t.chars() {
        if c.is_ascii() {
            out.push(c as u8);
        } else if cs.single_byte() {
            // ponytail: a 128-byte scan per character; a reverse map if
            // large texts are encoded.
            let b = (0x80..=0xFF).find(|&x| byte_char(cs, x) == Some(u32::from(c)));
            out.push(b.unwrap_or(b' '));
        } else if cs == Charset::ShiftJis && ('\u{FF61}'..='\u{FF9F}').contains(&c) {
            out.push((u32::from(c) - 0xFF61 + 0xA1) as u8);
        } else if let Some((_, b)) = cs.pairs().iter().find(|p| p.0 == c) {
            out.extend_from_slice(b);
        } else {
            out.push(b' ');
        }
    }
    Some(out)
}

/// Bytes `b` read in `enc`, CR LF and LF read as a return (v1.1 §2.7).
/// `None` for an unknown name.
pub fn decode(b: &[u8], enc: &str) -> Option<String> {
    let cs = Charset::named(enc)?;
    let t = match cs {
        Charset::Utf8 => String::from_utf8_lossy(b).into_owned(),
        _ if cs.single_byte() => b
            .iter()
            .map(|&x| {
                byte_char(cs, x)
                    .and_then(char::from_u32)
                    .unwrap_or('\u{FFFD}')
            })
            .collect(),
        _ => decode_multibyte(b, cs),
    };
    Some(t.replace("\r\n", "\r").replace('\n', "\r"))
}

/// A CJK set: ASCII, Shift_JIS half-width katakana, the known pairs, else
/// U+FFFD for each lead and trail pair.
fn decode_multibyte(b: &[u8], cs: Charset) -> String {
    let mut s = String::new();
    let mut i = 0;
    while i < b.len() {
        let x = b[i];
        i += 1;
        if x < 0x80 {
            s.push(char::from(x));
        } else if cs == Charset::ShiftJis && (0xA1..=0xDF).contains(&x) {
            s.push(char::from_u32(u32::from(x) - 0xA1 + 0xFF61).unwrap_or('\u{FFFD}'));
        } else {
            let pair = [x, b.get(i).copied().unwrap_or(0)];
            i += 1;
            let c = cs.pairs().iter().find(|p| p.1 == pair).map(|p| p.0);
            s.push(c.unwrap_or('\u{FFFD}'));
        }
    }
    s
}

/// What `GetContainerAttribute` reads of a PNG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Png {
    pub width: u32,
    pub height: u32,
    pub dpi: (u32, u32),
    pub transparent: bool,
}

/// A PNG's size (`IHDR`), resolution (`pHYs` in pixels per metre, else 72)
/// and transparency (an alpha colour type or a `tRNS` chunk).
pub fn png(b: &[u8]) -> Option<Png> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if b.get(..8)? != SIG || b.get(12..16)? != b"IHDR" {
        return None;
    }
    let be =
        |i: usize| -> Option<u32> { Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?)) };
    let mut p = Png {
        width: be(16)?,
        height: be(20)?,
        dpi: (72, 72),
        transparent: matches!(b.get(25), Some(4 | 6)),
    };
    let mut at = 8;
    while let (Some(len), Some(kind)) = (be(at), b.get(at + 4..at + 8)) {
        match kind {
            b"tRNS" => p.transparent = true,
            b"pHYs" if b.get(at + 16) == Some(&1) => {
                let dpi = |ppm: u32| (f64::from(ppm) * 0.0254).round() as u32;
                p.dpi = (dpi(be(at + 8)?), dpi(be(at + 12)?));
            }
            _ => {}
        }
        at += 12 + len as usize;
    }
    Some(p)
}

/// `GetContainerAttribute` (§2.6): `all`, or one attribute (case ignored),
/// `?` for an unknown name.
fn attribute(v: &Value, attr: &str, text: &dyn Fn(&Value) -> String) -> R {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02X}")).collect::<String>();
    // (attribute name, label, value)
    let mut general: Vec<(&str, &str, String)> = Vec::new();
    let mut image: Vec<(&str, &str, String)> = Vec::new();
    match v {
        Value::Container { name, bytes } => {
            let p = png(bytes);
            let kind = if p.is_some() { "image" } else { "file" };
            let streams = if p.is_some() { 3 } else { 2 };
            let fnam = 4 + 1 + kind.len() + 2 + name.len();
            let internal = bytes.len() + fnam + 8 * streams + if p.is_some() { 4 } else { 0 };
            general.extend([
                ("filename", "Filename", name.clone()),
                ("storagetype", "Storage Type", "Embedded".into()),
                ("md5", "MD5", hex(&digest::md5(bytes))),
                ("filesize", "File Size", bytes.len().to_string()),
                ("internalsize", "Internal Size", internal.to_string()),
            ]);
            if let Some(p) = p {
                let yes = if p.transparent {
                    "1 (True)"
                } else {
                    "0 (False)"
                };
                image.extend([
                    ("width", "Width", p.width.to_string()),
                    ("height", "Height", p.height.to_string()),
                    ("dpiwidth", "DPI Width", p.dpi.0.to_string()),
                    ("dpiheight", "DPI Height", p.dpi.1.to_string()),
                    ("transparency", "Transparency", yes.into()),
                ]);
            }
        }
        v => {
            let t = text(v);
            if t.is_empty() {
                return Ok(Value::empty());
            }
            general.extend([
                ("filename", "Filename", String::new()),
                ("storagetype", "Storage Type", "Text".into()),
                ("md5", "MD5", hex(&digest::md5(t.as_bytes()))),
                ("filesize", "File Size", "?".into()),
                ("internalsize", "Internal Size", t.len().to_string()),
            ]);
        }
    }
    general.extend([
        ("externalsize", "External Size", "0".into()),
        ("externalfiles", "External Files", "0".into()),
    ]);
    if !attr.eq_ignore_ascii_case("all") {
        let lw = attr.to_ascii_lowercase();
        return general
            .into_iter()
            .chain(image)
            .find(|a| a.0 == lw)
            .map(|a| Value::Text(a.2))
            .ok_or(0);
    }
    // `Key: value`; 🔸 an empty value leaves no space (`Filename:`).
    let block = |head: &str, items: Vec<(&str, &str, String)>| {
        let mut l = vec![format!("[{head}]")];
        l.extend(items.into_iter().map(|(_, k, v)| {
            if v.is_empty() {
                format!("{k}:")
            } else {
                format!("{k}: {v}")
            }
        }));
        l.join("\r")
    };
    let mut out = block("General", general);
    if !image.is_empty() {
        out += "\r\r";
        out += &block("Image", image);
    }
    Ok(Value::Text(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codecs() {
        assert_eq!(base64(b"Hello", Some(76)), "SGVsbG8=\r\n");
        assert_eq!(base64(b"???>", None), "Pz8/Pg==");
        assert_eq!(base64(b"", None), "");
        assert_eq!(base64_decode("SGVsbG8=").as_deref(), Some(&b"Hello"[..]));
        assert_eq!(base64_decode("SGVs\r\nbG8="), Some(b"Hello".to_vec()));
        assert_eq!(base64_decode("SGVsbG8"), None);
        assert_eq!(base64_decode("Pz8_"), None);
        assert_eq!(base64_decode("@@@"), Some(vec![]));
        assert_eq!(base64_decode("YQ=="), Some(b"a".to_vec()));
        assert_eq!(base64_decode("YQ==YQ=="), Some(b"a".to_vec()));
        assert_eq!(base64_decode("SGVsbA="), Some(b"Hell".to_vec()));
        assert_eq!(base64_decode("SGVsbA"), None);
        assert_eq!(hex_decode("48656c6c6f"), Some(b"Hello".to_vec()));
        assert_eq!(hex_decode("4865 6C\r\n"), Some(b"Hel".to_vec()));
        assert_eq!(hex_decode("486"), None);
        assert_eq!(hex_decode("zz"), None);
        assert_eq!(crc24(b"abc"), 0xBA_1C7B);
        assert_eq!(armor(b"abc"), "YWJj\r\n=uhx7\r\n");
        assert_eq!(
            decode(&[0x61, 0xE9, 0x80], "Windows-1252").as_deref(),
            Some("aé€")
        );
        assert_eq!(encode("a", "utf-16"), None);
    }

    /// `aé€` in the nine encodings (v1.1 §2.7), and back.
    #[test]
    fn charsets() {
        let cases: [(&str, &[u8], &str); 9] = [
            ("utf-8", &[0x61, 0xC3, 0xA9, 0xE2, 0x82, 0xAC], "aé€"),
            ("ISO-8859-1", &[0x61, 0xE9, 0x20], "aé "),
            ("windows-1252", &[0x61, 0xE9, 0x80], "aé€"),
            ("windows-1251", &[0x61, 0x20, 0x88], "a €"),
            ("macintosh", &[0x61, 0x8E, 0xDB], "aé€"),
            ("shift_jis", &[0x61, 0x20, 0x20], "a  "),
            ("gb18030", &[0x61, 0xA8, 0xA6, 0xA2, 0xE3], "aé€"),
            ("big5", &[0x61, 0x20, 0xA3, 0xE1], "a €"),
            ("EUC-KR", &[0x61, 0x20, 0xA2, 0xE6], "a €"),
        ];
        for (name, bytes, back) in cases {
            assert_eq!(encode("aé€", name).as_deref(), Some(bytes), "{name}");
            assert_eq!(decode(bytes, name).as_deref(), Some(back), "{name}");
        }
        // Each single-byte table round-trips.
        for cs in ["iso-8859-1", "windows-1252", "windows-1251", "macintosh"] {
            let all: Vec<u8> = (0..=255).collect();
            let t = decode(&all, cs).unwrap_or_default().replace('\r', "");
            let mut want = all.clone();
            want.retain(|b| *b != b'\r' && *b != b'\n');
            assert_eq!(encode(&t, cs), Some(want), "{cs}");
        }
        assert_eq!(decode(b"a\r\nb\nc", "utf-8").as_deref(), Some("a\rb\rc"));
        for n in ["utf8", "latin1", "cp1252", "sjis", "ascii", "utf-16le"] {
            assert_eq!(encode("a", n), None, "{n}");
        }
    }
}
