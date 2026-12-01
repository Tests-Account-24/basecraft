//! CAL-19 v1.0: container, encoding and digest functions.
//!
//! - Binary results are [`Value::Container`]s with a name (§2.1); text
//!   input is its UTF-8 bytes, a container its own bytes.
//! - Invalid input gives `?` with error 0 (`Err(0)`).
//! - The recognition functions (`GetLiveText`, …, 🔸 not covered) give `?`
//!   with [`UNSUPPORTED`]. The `Crypt*` encryption, signature and
//!   authentication functions are out of scope (security): unknown to the
//!   parser.
//!
//! Choices (🔸):
//! - `Base64Decode` keeps only alphabet and `=` characters (so `@@@` is
//!   empty, CR LF is accepted, `Pz8_` reads `Pz8`: padding missing, `?`);
//!   bytes that are not UTF-8 read lossily as text;
//! - `TextEncode` knows `utf-8` and `windows-1252` (case ignored); a
//!   character outside windows-1252 is written `?`;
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
                // 4648, 3501 and unknown numbers (🔸).
                _ => base64(&data, None),
            })
        }
        "Base64Decode" => named(base64_decode(&text(&v[0])).ok_or(0u32)?),
        "HexEncode" => Value::Text(data().iter().map(|b| format!("{b:02X}")).collect()),
        "HexDecode" => named(hex_decode(&text(&v[0])).ok_or(0u32)?),
        "TextEncode" => {
            let enc = text(&v[1]);
            let nl = match int(&v[2])? {
                3 => "\n",
                4 => "\r\n",
                _ => "\r",
            };
            let t = text(&v[0]).replace('\r', nl);
            container(&format!("{enc}.txt"), encode(&t, &enc).ok_or(0u32)?)
        }
        "TextDecode" => Value::Text(decode(&data(), &text(&v[1])).ok_or(0u32)?),
        "CryptDigest" => container(
            "digest.data",
            digest::digest(&text(&v[1]), &data()).ok_or(0u32)?,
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
        _ => return Err(UNSUPPORTED),
    })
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

/// The bytes of a Base64 text; `None` when its length or padding is wrong.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let s: Vec<u8> = s
        .bytes()
        .filter(|b| B64.contains(b) || *b == b'=')
        .collect();
    if !s.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    for (i, q) in s.chunks(4).enumerate() {
        let pad = q.iter().rev().take_while(|b| **b == b'=').count();
        if pad > 2 || q[..4 - pad].contains(&b'=') || (pad > 0 && (i + 1) * 4 != s.len()) {
            return None;
        }
        let n = q[..4 - pad].iter().enumerate().fold(0u32, |n, (j, b)| {
            let d = B64.iter().position(|x| x == b).unwrap_or(0) as u32;
            n | d << (18 - 6 * j)
        });
        out.extend_from_slice(&n.to_be_bytes()[1..4 - pad]);
    }
    Some(out)
}

/// Pairs of hex digits, either case; `None` for any other character or an
/// odd count.
pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let d: Vec<u8> = s
        .chars()
        .map(|c| c.to_digit(16).map(|x| x as u8))
        .collect::<Option<_>>()?;
    if !d.len().is_multiple_of(2) {
        return None;
    }
    Some(d.chunks(2).map(|p| p[0] << 4 | p[1]).collect())
}

/// Windows-1252 bytes 80–9F; the five unassigned ones read as C1 controls.
const CP1252: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
];

fn is_utf8(enc: &str) -> bool {
    enc.eq_ignore_ascii_case("utf-8")
}

fn is_cp1252(enc: &str) -> bool {
    enc.eq_ignore_ascii_case("windows-1252")
}

pub fn encode(t: &str, enc: &str) -> Option<Vec<u8>> {
    if is_utf8(enc) {
        return Some(t.as_bytes().to_vec());
    }
    is_cp1252(enc).then(|| {
        t.chars()
            .map(|c| {
                let u = c as u32;
                match CP1252.iter().position(|&x| u32::from(x) == u) {
                    Some(i) if !(0x80..0xA0).contains(&u) => 0x80 + i as u8,
                    _ if u < 0x80 || (0xA0..0x100).contains(&u) => u as u8,
                    _ => b'?',
                }
            })
            .collect()
    })
}

pub fn decode(b: &[u8], enc: &str) -> Option<String> {
    if is_utf8(enc) {
        return Some(String::from_utf8_lossy(b).into_owned());
    }
    is_cp1252(enc).then(|| {
        b.iter()
            .map(|&x| match x {
                0x80..=0x9F => {
                    char::from_u32(u32::from(CP1252[usize::from(x - 0x80)])).unwrap_or('?')
                }
                x => char::from(x),
            })
            .collect()
    })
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
        assert_eq!(base64_decode("YQ==YQ=="), None);
        assert_eq!(hex_decode("48656c6c6f"), Some(b"Hello".to_vec()));
        assert_eq!(hex_decode("486"), None);
        assert_eq!(hex_decode("zz"), None);
        assert_eq!(encode("aé€", "windows-1252"), Some(vec![0x61, 0xE9, 0x80]));
        assert_eq!(
            decode(&[0x61, 0xE9, 0x80], "Windows-1252").as_deref(),
            Some("aé€")
        );
        assert_eq!(encode("a", "utf-16"), None);
    }
}
