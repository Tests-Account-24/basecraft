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

/// One page per STO-02 §2.1: header, then `data`, then zeros; the free
/// count is `4076 − data.len()`.
pub fn spec_page(next: u32, prev: u32, kind: u16, stamp: u32, data: &[u8]) -> Vec<u8> {
    let mut p = vec![0u8; PAGE];
    p[4..8].copy_from_slice(&next.to_be_bytes());
    p[8..12].copy_from_slice(&prev.to_be_bytes());
    p[12..14].copy_from_slice(&kind.to_be_bytes());
    p[14..16].copy_from_slice(&((4076 - data.len()) as u16).to_be_bytes());
    p[16..20].copy_from_slice(&stamp.to_be_bytes());
    p[0x14..0x14 + data.len()].copy_from_slice(data);
    p
}

/// The 2-byte path key of the leaf of rank `r` (0 = lowest keys).
pub fn rank_key(r: u32) -> [u8; 2] {
    [(r >> 8) as u8, r as u8]
}

/// Leaf data of rank `r`, written from STO-03a §2.2–§2.4: push `28 hi lo`,
/// then one L2 value `07 01 LLLL` of 0xAA bytes, `4076 − FREE` bytes in all.
pub fn leaf_data(r: u32) -> Vec<u8> {
    let n = 4076 - FREE as usize - 7;
    let mut d = vec![0x28];
    d.extend_from_slice(&rank_key(r));
    d.extend_from_slice(&[0x07, 0x01]);
    d.extend_from_slice(&(n as u16).to_be_bytes());
    d.resize(d.len() + n, 0xAA);
    d
}

/// Page-1 data written from STO-03b §2.3: the sentinel `1B 00 01` naming
/// `leaves[0]`, then for each further leaf `28 hi lo C3 01 PPPPPPPP`
/// (push its path, flagged value with its first key, implicit pop).
/// `leaves` is in ascending key order.
pub fn root_data(leaves: &[u32]) -> Vec<u8> {
    let mut d = vec![0x1B, 0x00, 0x01];
    d.extend_from_slice(&leaves.first().copied().unwrap_or(2).to_be_bytes());
    for (r, p) in leaves.iter().enumerate().skip(1) {
        d.push(0x28);
        d.extend_from_slice(&rank_key(r as u32));
        d.extend_from_slice(&[0xC3, 0x01]);
        d.extend_from_slice(&p.to_be_bytes());
    }
    d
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

/// A valid single-level file of `n` pages whose leaf chain visits `order`
/// (pages 2 … n−1, highest keys first, STO-03b §2.2). Stamps rise to
/// `counter`; page 1 is the root (kind 1, 0x08 = n − 1) indexing every
/// leaf. Leaf of rank r holds the single entry ([hi lo], 01).
pub fn build(n: u32, order: &[u32], counter: u32, eafi: Option<&[u8]>) -> Vec<u8> {
    let mut f = spec_page0(counter, eafi);
    let mut links = vec![(0u32, 0u32, 0u32); n as usize];
    let ascending: Vec<u32> = order.iter().rev().copied().collect();
    for (i, &p) in order.iter().enumerate() {
        let prev = if i == 0 { 0 } else { order[i - 1] };
        let next = order.get(i + 1).copied().unwrap_or(0);
        links[p as usize] = (next, prev, (order.len() - 1 - i) as u32);
    }
    for p in 1..n {
        let stamp = counter - (n - 1 - p);
        let page = if p == 1 {
            spec_page(0, n - 1, 1, stamp, &root_data(&ascending))
        } else {
            let (next, prev, rank) = links[p as usize];
            spec_page(next, prev, 0, stamp, &leaf_data(rank))
        };
        f.extend_from_slice(&page);
    }
    f
}

/// `loc_de.fmp12`-like base: 54 pages, counter 0x08C4.
pub fn base() -> Vec<u8> {
    build(54, &loc_de_order(54), 0x08C4, None)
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

/// Small std-only generator (xorshift).
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn byte(&mut self) -> u8 {
        self.next() as u8
    }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.byte()).collect()
    }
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

/// Makes `file`, built from nothing, one of French formats (`02 0D`, those
/// of the blank file): without them its values read as US ones.
#[allow(dead_code)]
pub fn french(file: &mut Vec<u8>) {
    let blank = include_bytes!("../../../fmp12/assets/blank.fmp12");
    let v = fmstore::tree::lookup(blank, &[vec![2]], &[13]);
    let Ok(Some(v)) = v else {
        panic!("blank file: {v:?}")
    };
    let key = fmstore::tree::ItemKey::value(vec![vec![2], vec![13]]);
    let put = fmstore::update::put(file, key, v, fmstore::update::Layout::default());
    assert!(put.is_ok(), "{put:?}");
}
