//! ADD-01 §2.2: the `.fmaddon` archive, the subset of the xar format it
//! needs. A 28-byte big-endian header (magic `xar!`, header size, version
//! 1, the table of contents' compressed and plain lengths, checksum
//! algorithm 1 = SHA-1), the table of contents (XML, zlib), then the heap:
//! the TOC's SHA-1 at offset 0, then each file zlib-compressed (encoding
//! `application/x-gzip`, as xar names it) with its archived and extracted
//! SHA-1.
//!
//! Choices (the spec gives only the outline): no timestamps, modes or
//! owners in the TOC; an empty file has no `data`; ids from 1 in archive
//! order; the reader takes only these elements and verifies every
//! checksum.

use crate::xlsx::{MAX_INFLATED, inflate_max};
use crate::xmlimport::{Element, parse};

const MAGIC: &[u8; 4] = b"xar!";
const HEADER_LEN: u16 = 28;
const SHA1: u32 = 1;
const GZIP: &str = "application/x-gzip";

/// One archive member: a path with `/` separators, and its bytes (`None`
/// for a folder).
pub type Member = (String, Option<Vec<u8>>);

fn sha1(data: &[u8]) -> Vec<u8> {
    cal01::digest("sha1", data).unwrap_or_default()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

/// A zlib stream (RFC 1950) of `data`.
fn zlib(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    out.extend(crate::xlsx::deflate(data));
    out.extend(adler32(data).to_be_bytes());
    out
}

fn unzlib(data: &[u8], max: usize) -> Option<Vec<u8>> {
    let out = inflate_max(data.get(2..)?, max)?;
    let tail = data.get(data.len().checked_sub(4)?..)?;
    (tail == adler32(&out).to_be_bytes()).then_some(out)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The archive of `members`. A member's folder must come before it.
pub fn write(members: &[Member]) -> Vec<u8> {
    let mut heap = vec![0u8; 20];
    let mut toc = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xar>\n <toc>\n  <checksum style=\"sha1\">\n   <offset>0</offset>\n   <size>20</size>\n  </checksum>\n",
    );
    let mut next_id = 1;
    emit(members, "", 2, &mut toc, &mut heap, &mut next_id);
    toc.push_str(" </toc>\n</xar>\n");
    let ztoc = zlib(toc.as_bytes());
    heap[..20].copy_from_slice(&sha1(&ztoc));
    let mut out = MAGIC.to_vec();
    out.extend(HEADER_LEN.to_be_bytes());
    out.extend(1u16.to_be_bytes());
    out.extend((ztoc.len() as u64).to_be_bytes());
    out.extend((toc.len() as u64).to_be_bytes());
    out.extend(SHA1.to_be_bytes());
    out.extend(ztoc);
    out.extend(heap);
    out
}

/// The TOC entries of the members directly in folder `parent`.
fn emit(
    members: &[Member],
    parent: &str,
    depth: usize,
    toc: &mut String,
    heap: &mut Vec<u8>,
    next_id: &mut u32,
) {
    let pad = " ".repeat(depth);
    for (path, data) in members {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        if dir != parent {
            continue;
        }
        toc.push_str(&format!("{pad}<file id=\"{next_id}\">\n"));
        *next_id += 1;
        toc.push_str(&format!("{pad} <name>{}</name>\n", esc(name)));
        match data {
            None => {
                toc.push_str(&format!("{pad} <type>directory</type>\n"));
                emit(members, path, depth + 1, toc, heap, next_id);
            }
            Some(d) => {
                toc.push_str(&format!("{pad} <type>file</type>\n"));
                if !d.is_empty() {
                    let z = zlib(d);
                    toc.push_str(&format!(
                        "{pad} <data>\n{pad}  <length>{}</length>\n{pad}  <offset>{}</offset>\n{pad}  <size>{}</size>\n{pad}  <encoding style=\"{GZIP}\"/>\n{pad}  <archived-checksum style=\"sha1\">{}</archived-checksum>\n{pad}  <extracted-checksum style=\"sha1\">{}</extracted-checksum>\n{pad} </data>\n",
                        z.len(),
                        heap.len(),
                        d.len(),
                        hex(&sha1(&z)),
                        hex(&sha1(d)),
                    ));
                    heap.extend(z);
                }
            }
        }
        toc.push_str(&format!("{pad}</file>\n"));
    }
}

fn child<'a>(e: &'a Element, name: &'a str) -> Option<&'a Element> {
    e.all(name).next()
}

fn num(e: &Element, name: &str) -> Option<usize> {
    child(e, name)?.text().trim().parse().ok()
}

/// The members of archive `bytes`, folders first, in archive order; an
/// error names what does not hold.
pub fn read(bytes: &[u8]) -> Result<Vec<Member>, &'static str> {
    let be = |at: usize, n: usize| -> Option<u64> {
        Some(
            bytes
                .get(at..at + n)?
                .iter()
                .fold(0u64, |v, &b| (v << 8) | u64::from(b)),
        )
    };
    if bytes.get(..4) != Some(MAGIC) {
        return Err("not a xar archive");
    }
    let hlen = be(4, 2).ok_or("short header")? as usize;
    if hlen < 28 || be(6, 2) != Some(1) {
        return Err("unsupported header");
    }
    let zlen = be(8, 8).ok_or("short header")? as usize;
    let plain = be(16, 8).ok_or("short header")? as usize;
    if be(24, 4) != Some(u64::from(SHA1)) {
        return Err("unsupported checksum");
    }
    let ztoc = bytes.get(hlen..).and_then(|b| b.get(..zlen));
    let ztoc = ztoc.ok_or("short toc")?;
    let toc = unzlib(ztoc, plain.min(MAX_INFLATED)).ok_or("bad toc")?;
    if toc.len() != plain {
        return Err("toc length");
    }
    let heap = &bytes[hlen + zlen..];
    let toc = String::from_utf8(toc).map_err(|_| "toc not UTF-8")?;
    let root = parse(&toc).map_err(|_| "toc not XML")?;
    let toc = child(&root, "toc").ok_or("no toc")?;
    let ck = child(toc, "checksum").ok_or("no toc checksum")?;
    let (o, n) = (num(ck, "offset"), num(ck, "size"));
    let stored = o.zip(n).and_then(|(o, n)| heap.get(o..)?.get(..n));
    if stored != Some(&sha1(ztoc)[..]) {
        return Err("toc checksum");
    }
    let (mut left, mut out) = (MAX_INFLATED, vec![]);
    collect(toc, "", heap, &mut left, &mut out)?;
    Ok(out)
}

fn collect(
    at: &Element,
    parent: &str,
    heap: &[u8],
    left: &mut usize,
    out: &mut Vec<Member>,
) -> Result<(), &'static str> {
    for f in at.all("file") {
        let name = child(f, "name").ok_or("no name")?.text();
        let path = if parent.is_empty() {
            name
        } else {
            format!("{parent}/{name}")
        };
        let kind = child(f, "type").map(Element::text).unwrap_or_default();
        if kind == "directory" {
            out.push((path.clone(), None));
            collect(f, &path, heap, left, out)?;
            continue;
        }
        let Some(d) = child(f, "data") else {
            out.push((path, Some(vec![])));
            continue;
        };
        let (len, off, size) = (num(d, "length"), num(d, "offset"), num(d, "size"));
        let (len, off, size) = (
            len.ok_or("no length")?,
            off.ok_or("no offset")?,
            size.ok_or("no size")?,
        );
        let z = heap.get(off..).and_then(|h| h.get(..len));
        let z = z.ok_or("data outside the heap")?;
        // Members may share their heap data: the total is bounded too.
        *left = left.checked_sub(size).ok_or("too large")?;
        let sum = |tag: &str| child(d, tag).map(|c| c.text().trim().to_ascii_lowercase());
        if sum("archived-checksum").is_some_and(|s| s != hex(&sha1(z))) {
            return Err("archived checksum");
        }
        let style = child(d, "encoding").and_then(|e| e.attr("style"));
        let data = match style {
            Some(GZIP) => unzlib(z, size).ok_or("bad data")?,
            None | Some("application/octet-stream") => z.to_vec(),
            Some(_) => return Err("unsupported encoding"),
        };
        if data.len() != size || sum("extracted-checksum").is_some_and(|s| s != hex(&sha1(&data))) {
            return Err("extracted checksum");
        }
        out.push((path, Some(data)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let members: Vec<Member> = vec![
            ("A".into(), None),
            ("A/info.json".into(), Some(b"{ \"x\" : 1 }".to_vec())),
            ("A/icon.png".into(), Some(vec![])),
            ("A/sub".into(), None),
            ("A/sub/b&c.xml".into(), Some("é<>".repeat(500).into_bytes())),
        ];
        let x = write(&members);
        assert_eq!(&x[..8], b"xar!\x00\x1c\x00\x01");
        assert_eq!(read(&x), Ok(members));
        let mut bad = x.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        assert!(read(&bad).is_err());
    }

    #[test]
    fn adler() {
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }
}
