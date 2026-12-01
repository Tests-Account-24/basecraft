//! Character codes, URL/Base64/hex encodings, digests and text encodings.

use super::txt;
use crate::error::{EvalError, code};
use crate::eval::{Evaluator, R};
use crate::num;
use crate::value::{Container, Value};
use sha2::Digest;

/// Bytes of a value: container data, or the UTF-8 text.
pub(crate) fn bytes(v: &Value) -> Vec<u8> {
    match v {
        Value::Container(c) => c.data.clone(),
        v => v.to_text().into_bytes(),
    }
}

/// Char ( 9800097 ) = "ab": five decimal digits per UTF-16 code unit,
/// first unit in the lowest digits (an emoji takes two).
// ponytail: a lone surrogate becomes U+FFFD; FileMaker keeps it.
pub fn char(_: &mut Evaluator, a: &[Value]) -> R {
    let n = num::shown(&a[0].num_or_zero()).truncate(0);
    if n.value().is_negative() {
        return Ok(Value::empty());
    }
    let digits = num::plain(n.value());
    let mut units = Vec::new();
    let mut end = digits.len();
    while end > 0 {
        let start = end.saturating_sub(5);
        let code: u32 = digits[start..end].parse().unwrap_or(0);
        if code != 0 && code <= 0xFFFF {
            units.push(code as u16);
        }
        end = start;
    }
    Ok(Value::Text(String::from_utf16_lossy(&units)))
}

/// UTF-16 code units, five decimal digits each, first in the lowest digits:
/// Code ( "😀" ) = 5683255357.
pub fn code(_: &mut Evaluator, a: &[Value]) -> R {
    let s = txt(a, 0);
    if s.is_empty() {
        return Ok(Value::empty());
    }
    let units: Vec<u16> = s.encode_utf16().collect();
    let digits: String = units.iter().rev().map(|c| format!("{c:05}")).collect();
    num::parse(&digits)
        .map(Value::num)
        .ok_or_else(|| num::err(cal02::CalcError::OutOfRange))
}

/// Percent-encodes UTF-8 bytes except letters, digits and `-_.!~*'():`.
pub fn url_encode(_: &mut Evaluator, a: &[Value]) -> R {
    let mut out = String::new();
    for b in txt(a, 0).bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'():".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Ok(Value::Text(out))
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn b64(data: &[u8]) -> String {
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, &b)| acc | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Standard or URL-safe Base64; other characters (line breaks, padding)
/// are skipped.
pub(crate) fn b64_decode(s: &str) -> Vec<u8> {
    let mut bits = 0u32;
    let mut nbits = 0;
    let mut out = Vec::new();
    for c in s.bytes() {
        let v = match c {
            b'-' => 62,
            b'_' => 63,
            c => match B64.iter().position(|&x| x == c) {
                Some(v) => v as u32,
                None => continue,
            },
        };
        bits = bits << 6 | v;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((bits >> nbits) as u8);
        }
    }
    out
}

pub(crate) fn hex_bytes(s: &str) -> Vec<u8> {
    let digits: Vec<u8> = s
        .chars()
        .filter_map(|c| c.to_digit(16))
        .map(|d| d as u8)
        .collect();
    digits
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| p[0] << 4 | p[1])
        .collect()
}

/// (digest, block size) for an algorithm name.
fn digest(alg: &str, data: &[u8]) -> Option<(Vec<u8>, usize)> {
    Some(match alg.to_ascii_uppercase().as_str() {
        "MD5" => (md5::Md5::digest(data).to_vec(), 64),
        "SHA1" => (sha1::Sha1::digest(data).to_vec(), 64),
        "SHA224" => (sha2::Sha224::digest(data).to_vec(), 64),
        "SHA256" => (sha2::Sha256::digest(data).to_vec(), 64),
        "SHA384" => (sha2::Sha384::digest(data).to_vec(), 128),
        "SHA512" => (sha2::Sha512::digest(data).to_vec(), 128),
        _ => return None,
    })
}

/// Digests are containers named "digest.data".
fn bin(data: Vec<u8>) -> R {
    Ok(Value::Container(Container {
        name: "digest.data".into(),
        data,
        ..Default::default()
    }))
}

fn bad_alg(alg: &str) -> EvalError {
    EvalError::new(code::BAD_OPTION, format!("unsupported algorithm {alg}"))
}

/// HMAC (RFC 2104). With an empty key FileMaker returns the data as is.
pub fn crypt_auth_code(_: &mut Evaluator, a: &[Value]) -> R {
    let alg = txt(a, 1);
    let (data, mut key) = (bytes(&a[0]), bytes(&a[2]));
    let (_, block) = digest(&alg, b"").ok_or_else(|| bad_alg(&alg))?;
    if key.is_empty() {
        return bin(data);
    }
    if key.len() > block {
        key = digest(&alg, &key).ok_or_else(|| bad_alg(&alg))?.0;
    }
    key.resize(block, 0);
    let pad = |p: u8| key.iter().map(|k| k ^ p).collect::<Vec<u8>>();
    let inner = digest(&alg, &[pad(0x36), data].concat())
        .ok_or_else(|| bad_alg(&alg))?
        .0;
    bin(digest(&alg, &[pad(0x5C), inner].concat())
        .ok_or_else(|| bad_alg(&alg))?
        .0)
}
