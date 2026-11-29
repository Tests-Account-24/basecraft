//! Synthetic `.fmp12` buffers built from STO-01 §2.2 and STO-02 §2.1–2.3,
//! independent of the crate's constants, plus the summary tally.
#![allow(dead_code, clippy::panic)]

pub const PAGE: usize = 4096;
/// Free bytes of every synthetic page; the data before it is non-zero.
pub const FREE: u16 = 100;

/// Page 0 exactly as STO-01 §2.2 lists it.
pub fn spec_page0(counter: u32, eafi: Option<&[u8]>) -> Vec<u8> {
    let mut p = vec![0u8; PAGE];
    p[..20].copy_from_slice(&[
        0x00, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x05, 0x00, 0x02, 0x00, 0x02, 0xC0,
        0x48, 0x42, 0x41, 0x4D, 0x37,
    ]);
    p[0x14..0x18].copy_from_slice(&[0x00, 0x00, 0x10, 0x00]);
    let mut vb = vec![0, 0, 0, 0, 0, 0, 0, 1, 0, 0x1E, 0, 0x0E, 0];
    vb.extend_from_slice(b"HBAM2125JAN11");
    vb.extend_from_slice(&[0xC1, 0x02, 0x48, 0x08]);
    vb.extend_from_slice(b"Pro 12.0");
    vb.extend_from_slice(&[0xC0, 0xC0]);
    p[0x200..0x200 + vb.len()].copy_from_slice(&vb);
    p[0x800] = 0xAC;
    p[0x806..0x80A].copy_from_slice(&counter.to_be_bytes());
    if let Some(name) = eafi {
        let mut b = b"EAFI:RC\rR,".to_vec();
        b.extend_from_slice(name);
        b.extend_from_slice(b"/\r");
        b.resize(0xFF8 - 0xC00, b' ');
        b.extend_from_slice(b"\rCR:IFAE");
        p[0xC00..].copy_from_slice(&b);
    }
    p
}

/// One page per STO-02 §2.1: header, then `4076 − FREE` bytes of `fill`,
/// then zeros.
pub fn spec_page(next: u32, prev: u32, kind: u16, stamp: u32, fill: u8) -> Vec<u8> {
    let mut p = vec![0u8; PAGE];
    p[4..8].copy_from_slice(&next.to_be_bytes());
    p[8..12].copy_from_slice(&prev.to_be_bytes());
    p[12..14].copy_from_slice(&kind.to_be_bytes());
    p[14..16].copy_from_slice(&FREE.to_be_bytes());
    p[16..20].copy_from_slice(&stamp.to_be_bytes());
    p[0x14..0x14 + 4076 - FREE as usize].fill(fill);
    p
}

/// The chain order of STO-02 §2.3's example, for `n` pages: 3 → 4 → 5 → 6
/// → n−1 → … → 7 → 2. In the 54-page base, page 10 has next 9 and
/// previous 11, as in STO-02 §3 method.
pub fn loc_de_order(n: u32) -> Vec<u32> {
    let mut o = vec![3, 4, 5, 6];
    o.extend((7..n).rev());
    o.push(2);
    o
}

/// A valid file of `n` pages whose chain visits `order` (pages 2 … n−1).
/// Stamps rise to `counter`; page 1 is the root (kind 1, 0x08 = n − 1).
pub fn build(n: u32, order: &[u32], counter: u32, eafi: Option<&[u8]>) -> Vec<u8> {
    let mut f = spec_page0(counter, eafi);
    let mut links = vec![(0u32, 0u32); n as usize];
    for (i, &p) in order.iter().enumerate() {
        let prev = if i == 0 { 0 } else { order[i - 1] };
        let next = order.get(i + 1).copied().unwrap_or(0);
        links[p as usize] = (next, prev);
    }
    for p in 1..n {
        let stamp = counter - (n - 1 - p);
        let page = if p == 1 {
            spec_page(0, n - 1, 1, stamp, 0x11)
        } else {
            let (next, prev) = links[p as usize];
            spec_page(next, prev, 0, stamp, 0xAA)
        };
        f.extend_from_slice(&page);
    }
    f
}

/// `loc_de.fmp12`-like base: 54 pages, counter 0x08C4.
pub fn base() -> Vec<u8> {
    build(54, &loc_de_order(54), 0x08C4, None)
}

/// The pages a block tree would refer to in a file of `n` pages: since
/// there are no free pages (STO-02 §2.4), all of 1 … n−1. This stands in
/// for STO-03, which is not specified yet.
pub fn referenced(n: u32) -> impl Iterator<Item = u32> {
    1..n
}

pub fn get_u32(f: &[u8], page: u32, at: usize) -> u32 {
    let o = page as usize * PAGE + at;
    u32::from_be_bytes([f[o], f[o + 1], f[o + 2], f[o + 3]])
}

pub fn set_u32(f: &mut [u8], page: u32, at: usize, v: u32) {
    let o = page as usize * PAGE + at;
    f[o..o + 4].copy_from_slice(&v.to_be_bytes());
}

pub fn set_u16(f: &mut [u8], page: u32, at: usize, v: u16) {
    let o = page as usize * PAGE + at;
    f[o..o + 2].copy_from_slice(&v.to_be_bytes());
}

#[derive(Default)]
pub struct Tally {
    pub pass: Vec<String>,
    pub fail: Vec<String>,
    pub skip: Vec<String>,
}

impl Tally {
    pub fn check(&mut self, id: &str, ok: bool, detail: impl FnOnce() -> String) {
        if ok {
            self.pass.push(id.into());
        } else {
            self.fail.push(format!("{id}: {}", detail()));
        }
    }

    pub fn skip(&mut self, why: &str) {
        self.skip.push(why.into());
    }

    pub fn report(&self, spec: &str) {
        println!(
            "{spec} vectors: {} passed, {} failed, {} skipped",
            self.pass.len(),
            self.fail.len(),
            self.skip.len()
        );
        println!("  passed: {}", self.pass.join(" "));
        for s in &self.skip {
            println!("  skipped: {s}");
        }
        for s in &self.fail {
            println!("  FAILED: {s}");
        }
        assert!(self.fail.is_empty(), "{} vector(s) failed", self.fail.len());
    }
}
