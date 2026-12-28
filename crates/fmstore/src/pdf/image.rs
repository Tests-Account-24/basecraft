//! PRN-02 v1.1 §2.8.2: the image sources a container can hold.
//!
//! - JPEG: only the frame header (SOF) is read, for the size and the
//!   number of components; the file goes into the PDF unchanged.
//! - PNG: a small decoder (chunks, zlib, unfiltering), 8 bits per
//!   sample, colour types 0, 2, 3, 4, 6, not interlaced. 🔸 16-bit and
//!   sub-byte depths, Adam7 and a transparent colour (`tRNS` of types 0
//!   and 2) are refused (`None`).

use crate::xlsx::{MAX_INFLATED, inflate_max};

/// Decoded pixels: `color` has `channels` samples per pixel (1 grey,
/// 3 RGB, 4 CMYK for JPEG); `alpha` one per pixel when the source has
/// transparency.
#[derive(Debug, Clone, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub channels: u8,
    pub color: Vec<u8>,
    pub alpha: Option<Vec<u8>>,
}

/// A JPEG's width, height and components, from its first SOF marker;
/// `None` for one of no size.
pub fn jpeg_info(d: &[u8]) -> Option<(u32, u32, u8)> {
    if d.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut at = 2;
    loop {
        if *d.get(at)? != 0xFF {
            return None;
        }
        let m = *d.get(at + 1)?;
        if m == 0xFF {
            at += 1;
            continue;
        }
        if m == 0xD8 || (0xD0..=0xD7).contains(&m) || m == 0x01 {
            at += 2;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([*d.get(at + 2)?, *d.get(at + 3)?]));
        // SOF0–SOF15 except DHT (C4), JPG (C8), DAC (CC).
        if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            let s = d.get(at + 4..at + 2 + len).filter(|s| s.len() >= 6)?;
            let h = u16::from_be_bytes([s[1], s[2]]);
            let w = u16::from_be_bytes([s[3], s[4]]);
            return (w > 0 && h > 0).then_some((u32::from(w), u32::from(h), s[5]));
        }
        at += 2 + len;
    }
}

/// A PNG's width and height (IHDR); `None` for one of no size.
pub fn png_size(d: &[u8]) -> Option<(u32, u32)> {
    if d.get(..8)? != b"\x89PNG\r\n\x1a\n" || d.get(12..16)? != b"IHDR" {
        return None;
    }
    let be = |o: usize| Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?));
    Some((be(16)?, be(20)?)).filter(|(w, h)| *w > 0 && *h > 0)
}

/// The rows of `stride` bytes under PNG's filters (a byte before each
/// row), `bpp` bytes a pixel; bytes past the last whole row are left out.
pub(super) fn unfilter(raw: &[u8], stride: usize, bpp: usize) -> Option<Vec<u8>> {
    let mut px = vec![0u8; raw.len() / (stride + 1) * stride];
    for (y, row) in raw.chunks_exact(stride + 1).enumerate() {
        let (f, src) = row.split_first()?;
        let (done, cur) = px.split_at_mut(y * stride);
        let prev = if y > 0 {
            &done[(y - 1) * stride..]
        } else {
            &[][..]
        };
        let cur = &mut cur[..stride];
        for i in 0..stride {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev.get(i).copied().unwrap_or(0);
            let c = if i >= bpp {
                prev.get(i - bpp).copied().unwrap_or(0)
            } else {
                0
            };
            cur[i] = src[i].wrapping_add(match f {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => paeth(a, b, c),
                _ => return None,
            });
        }
    }
    Some(px)
}

/// Decodes a PNG (see the module notes for what is supported).
pub fn decode_png(d: &[u8]) -> Option<Pixels> {
    let (width, height) = png_size(d)?;
    let (mut ihdr, mut plte, mut trns, mut idat) = (None, None, None, vec![]);
    let mut at = 8;
    while at + 8 <= d.len() {
        let len = u32::from_be_bytes(d[at..at + 4].try_into().ok()?) as usize;
        let tag = &d[at + 4..at + 8];
        let body = d.get(at + 8..at + 8 + len)?;
        match tag {
            b"IHDR" => ihdr = Some(body),
            b"PLTE" => plte = Some(body),
            b"tRNS" => trns = Some(body),
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + len;
    }
    let ihdr = ihdr?;
    let (depth, kind, interlace) = (*ihdr.get(8)?, *ihdr.get(9)?, *ihdr.get(12)?);
    if depth != 8 || interlace != 0 || matches!(kind, 0 | 2) && trns.is_some() {
        return None;
    }
    let bpp: usize = match kind {
        0 | 3 => 1,
        4 => 2,
        2 => 3,
        6 => 4,
        _ => return None,
    };
    let (w, h) = (width as usize, height as usize);
    let stride = w.checked_mul(bpp)?;
    let need = h
        .checked_mul(stride.checked_add(1)?)
        .filter(|n| *n <= MAX_INFLATED)?;
    // A little more than the pixels is ignored.
    let raw = inflate_max(idat.get(2..)?, need + 0x1_0000)?;
    if raw.len() < need {
        return None;
    }
    let px = unfilter(&raw[..need], stride, bpp)?;
    let split = |n: usize| -> (Vec<u8>, Vec<u8>) {
        let mut color = Vec::with_capacity(w * h * n);
        let mut alpha = Vec::with_capacity(w * h);
        for p in px.chunks(n + 1) {
            color.extend_from_slice(&p[..n]);
            alpha.push(p[n]);
        }
        (color, alpha)
    };
    let (channels, color, alpha) = match kind {
        0 => (1, px, None),
        2 => (3, px, None),
        4 => {
            let (c, a) = split(1);
            (1, c, Some(a))
        }
        6 => {
            let (c, a) = split(3);
            (3, c, Some(a))
        }
        _ => {
            let pal = plte?;
            let mut color = Vec::with_capacity(w * h * 3);
            let mut alpha = Vec::with_capacity(w * h);
            for &i in &px {
                let i = usize::from(i);
                color.extend_from_slice(pal.get(3 * i..3 * i + 3)?);
                alpha.push(trns.and_then(|t| t.get(i).copied()).unwrap_or(255));
            }
            (3, color, trns.map(|_| alpha))
        }
    };
    Some(Pixels {
        width,
        height,
        channels,
        color,
        alpha,
    })
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let (pa, pb, pc) = (
        (p - i16::from(a)).abs(),
        (p - i16::from(b)).abs(),
        (p - i16::from(c)).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}
