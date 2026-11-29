//! STO-01 v1.0 §3 test vectors, on synthetic buffers built from the spec.
//!
//! The §3.1 table was transcribed by hand: its "alteration" column is prose
//! (byte offsets, "+1", ranges), so each row becomes one closure below.
//! Run with `--nocapture` to see the summary; any mismatch fails the test.
#![allow(clippy::panic)]

use fmstore::header::{Damage, Header, HeaderError, max_page_stamp};

const PAGE: usize = 4096;

/// Page 0 exactly as §2.2 lists it, independent of the crate's constants.
fn spec_page0(counter: u32, eafi: Option<&[u8]>) -> Vec<u8> {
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

/// A valid file of `pages` pages; page stamps rise to `counter`.
fn file(pages: usize, counter: u32, eafi: Option<&[u8]>) -> Vec<u8> {
    let mut f = spec_page0(counter, eafi);
    for i in 1..pages {
        let mut p = vec![0xAAu8; PAGE];
        let stamp = counter - (pages - 1 - i) as u32;
        p[0x10..0x14].copy_from_slice(&stamp.to_be_bytes());
        f.extend_from_slice(&p);
    }
    f
}

/// `loc_de.fmp12`-like base for the C/B/P vectors: 54 pages, counter 0x08C4.
fn base() -> Vec<u8> {
    file(54, 0x08C4, None)
}

#[derive(Debug, PartialEq)]
enum Want {
    Opens,
    Refused(HeaderError),
}
use Want::*;
const VERSION: Want = Refused(HeaderError::UnsupportedVersion);
const NOT_FM: Want = Refused(HeaderError::NotFileMaker);
const RECOVER: Want = Refused(HeaderError::Damaged(Damage::NeedsRecovery));
const ACCESS: Want = Refused(HeaderError::Damaged(Damage::AccessPermissions));

fn bump(at: usize) -> impl Fn(&mut Vec<u8>) {
    move |f| f[at] = f[at].wrapping_add(1)
}

fn page_size(v: u32) -> impl Fn(&mut Vec<u8>) {
    move |f| f[0x14..0x18].copy_from_slice(&v.to_be_bytes())
}

type Alter = Box<dyn Fn(&mut Vec<u8>)>;

/// §3.1 (plus the §2.3 table rows), one row each.
fn opening_vectors() -> Vec<(&'static str, Alter, Want)> {
    let set = |at: usize, v: u8| -> Alter { Box::new(move |f: &mut Vec<u8>| f[at] = v) };
    vec![
        ("C00", Box::new(|_: &mut Vec<u8>| {}), Opens),
        ("C01", set(0x00, 0x01), VERSION),
        ("C02", set(0x01, 0x02), VERSION),
        ("B02", Box::new(bump(0x02)), VERSION),
        ("B03", Box::new(bump(0x03)), VERSION),
        ("B04", Box::new(bump(0x04)), VERSION),
        ("B05", Box::new(bump(0x05)), VERSION),
        ("B06", Box::new(bump(0x06)), NOT_FM),
        ("B07", Box::new(bump(0x07)), NOT_FM),
        ("B08", Box::new(bump(0x08)), VERSION),
        ("B09", Box::new(bump(0x09)), VERSION),
        ("B0A", Box::new(bump(0x0A)), NOT_FM),
        ("C18", set(0x0B, 0x03), NOT_FM),
        ("B0C", Box::new(bump(0x0C)), VERSION),
        ("B0D", Box::new(bump(0x0D)), VERSION),
        ("C14", set(0x0E, 0x00), VERSION),
        ("C03", set(0x13, b'8'), VERSION),
        // C04: first attempt crashed FileMaker (not reproducible here); per
        // §2.3 repeated attempts gave the Récupérer message, tested here.
        ("C04", Box::new(page_size(0x2000)), RECOVER),
        ("B15", Box::new(bump(0x15)), RECOVER),
        ("B16", Box::new(bump(0x16)), RECOVER),
        ("B17", Box::new(bump(0x17)), RECOVER),
        ("P0", Box::new(page_size(0)), RECOVER),
        ("P2048", Box::new(page_size(2048)), RECOVER),
        ("P4097", Box::new(page_size(4097)), RECOVER),
        (
            "C05",
            Box::new(|f: &mut Vec<u8>| f[0x200 + 25] = b'2'),
            Opens,
        ),
        (
            "C06",
            Box::new(|f: &mut Vec<u8>| f[0x200 + 34..0x200 + 36].copy_from_slice(b"99")),
            Opens,
        ),
        (
            "C15",
            Box::new(|f: &mut Vec<u8>| f[0x200..0x230].fill(0)),
            Opens,
        ),
        ("C07", set(0x800, 0x00), Opens),
        (
            "C08",
            Box::new(|f: &mut Vec<u8>| f[0x806..0x80A].copy_from_slice(&[0, 0, 0xFF, 0xFF])),
            Opens,
        ),
        (
            "C09",
            Box::new(|f: &mut Vec<u8>| f.truncate(f.len() - 1000)),
            ACCESS,
        ),
        (
            "C10",
            Box::new(|f: &mut Vec<u8>| f.extend_from_slice(&[0; PAGE])),
            Opens,
        ),
        ("C11", Box::new(|f: &mut Vec<u8>| f[..PAGE].fill(0)), NOT_FM),
        ("C12", Box::new(|f: &mut Vec<u8>| f.clear()), NOT_FM),
        (
            "C13",
            Box::new(|f: &mut Vec<u8>| *f = b"Hello, this is a text file.\r\n".repeat(200)),
            NOT_FM,
        ),
        (
            "C16",
            Box::new(|f: &mut Vec<u8>| f[PAGE..2 * PAGE].fill(0)),
            RECOVER,
        ),
        ("C17", Box::new(|f: &mut Vec<u8>| f.truncate(PAGE)), VERSION),
    ]
}

struct Tally {
    pass: Vec<String>,
    fail: Vec<String>,
    skip: Vec<String>,
}

impl Tally {
    fn check(&mut self, id: &str, ok: bool, detail: String) {
        if ok {
            self.pass.push(id.into());
        } else {
            self.fail.push(format!("{id}: {detail}"));
        }
    }
}

fn parse(f: &[u8]) -> Header {
    match Header::parse(f) {
        Ok(h) => h,
        Err(e) => panic!("base file refused: {e}"),
    }
}

/// Writes a file the way the §3.2 experiments did: open for write, stamp
/// `pages` with `stamp`, close.
fn write_pages(f: &mut [u8], pages: &[usize], stamp: u32) -> (Header, Vec<u8>) {
    let mut h = parse(f);
    h.begin_write();
    let dirty = h.page().to_vec();
    for &p in pages {
        f[p * PAGE + 0x10..p * PAGE + 0x14].copy_from_slice(&stamp.to_be_bytes());
    }
    h.close(max_page_stamp(f));
    f[..PAGE].copy_from_slice(h.page());
    (h, dirty)
}

fn changed_offsets(a: &[u8], b: &[u8]) -> Vec<usize> {
    (0..a.len()).filter(|&i| a[i] != b[i]).collect()
}

#[test]
fn sto01_vectors() {
    let mut t = Tally {
        pass: vec![],
        fail: vec![],
        skip: vec![],
    };

    // §3.1 openings.
    for (id, alter, want) in opening_vectors() {
        let mut f = base();
        alter(&mut f);
        let got = match Header::parse(&f) {
            Ok(_) => Opens,
            Err(e) => Refused(e),
        };
        t.check(id, got == want, format!("want {want:?}, got {got:?}"));
    }

    // C05, C06, C15: block is not rewritten by a write/close cycle.
    for (id, at, v) in [
        ("C05/keep", 0x200 + 25, b'2'),
        ("C06/keep", 0x200 + 34, b'9'),
    ] {
        let mut f = base();
        f[at] = v;
        f[at + usize::from(id == "C06/keep")] = v;
        let before = f[0x200..0x228].to_vec();
        write_pages(&mut f, &[2], 0x0900);
        t.check(
            id,
            f[0x200..0x228] == before[..],
            "version block rewritten".into(),
        );
    }
    {
        let mut f = base();
        f[0x200..0x230].fill(0);
        write_pages(&mut f, &[2], 0x0900);
        let h = parse(&f);
        t.check(
            "C15/keep",
            f[0x200..0x230].iter().all(|&b| b == 0) && h.build_name().is_none(),
            "zeroed block not kept zero".into(),
        );
    }

    // C07: flag 00 on opening = not closed cleanly; after FileMaker's write
    // the flag is AC and the counter 0x08ED.
    {
        let mut f = base();
        f[0x800] = 0;
        let h = parse(&f);
        t.check("C07/flag", !h.closed_cleanly(), "00 read as clean".into());
        let (h, _) = write_pages(&mut f, &[2, 3], 0x08ED);
        t.check(
            "C07/after",
            f[0x800] == 0xAC && h.counter() == 0x08ED,
            format!("flag {:02X}, counter {:#X}", f[0x800], h.counter()),
        );
    }

    // C08: counter 0xFFFF opens and is left unchanged when nothing is written.
    {
        let mut f = base();
        f[0x806..0x80A].copy_from_slice(&[0, 0, 0xFF, 0xFF]);
        let before = f.clone();
        let mut h = parse(&f);
        h.close(max_page_stamp(&f));
        t.check(
            "C08/keep",
            h.counter() == 0xFFFF && h.page()[..] == before[..PAGE],
            format!("counter {:#X}", h.counter()),
        );
    }

    // C10: the appended zero page is accepted; the header never resizes.
    {
        let mut f = base();
        f.extend_from_slice(&[0; PAGE]);
        parse(&f).close(max_page_stamp(&f));
        t.check("C10/size", f.len() == 55 * PAGE, "size changed".into());
    }

    t.skip.push(
        "C04/B15 first attempt (FileMaker quit / hung): FileMaker behaviour, not reproducible"
            .into(),
    );
    t.skip
        .push("§2.3 multi-file prompt « Souhaitez-vous poursuivre… »: FileMaker UI".into());

    // §3.2 E1, E5: open, close (twice) leaves page 0 identical.
    for id in ["E1", "E5"] {
        let f = file(56, 0x08C4, None);
        let mut g = f.clone();
        for _ in 0..2 {
            let mut h = parse(&g);
            h.close(max_page_stamp(&g));
            g[..PAGE].copy_from_slice(h.page());
        }
        t.check(id, g == f, "file changed".into());
    }

    // E4: a file with an EAFI block; open/close keeps the creation name.
    {
        let f = file(56, 0x08C4, Some(b"cal03_test"));
        let mut h = parse(&f);
        h.close(max_page_stamp(&f));
        t.check(
            "E4",
            h.page()[..] == f[..PAGE] && h.eafi_name() == Some(&b"cal03_test"[..]),
            format!("{:?}", h.eafi_name()),
        );
    }

    // E2: create a record: counter 0x1423 → 0x1473, only 0x809 changes.
    {
        let mut f = file(56, 0x1423, None);
        let before = f[..PAGE].to_vec();
        let (h, _) = write_pages(&mut f, &[2, 3, 49, 52, 53], 0x1473);
        let diff = changed_offsets(&before, h.page());
        t.check("E2", diff == [0x809], format!("changed {diff:X?}"));
    }

    // E3: add a table: counter 0x08BD → 0x0A7C, only 0x808–0x809 change, no EAFI.
    {
        let mut f = file(56, 0x08BD, None);
        let before = f[..PAGE].to_vec();
        let (h, _) = write_pages(&mut f, &[1, 2, 3, 49, 50, 51, 52, 53], 0x0A7C);
        let diff = changed_offsets(&before, h.page());
        t.check(
            "E3",
            diff == [0x808, 0x809] && h.eafi_name().is_none(),
            format!("changed {diff:X?}"),
        );
    }

    // F1: flag on disk: closed AC / open AC / after a change 00 / closed AC.
    {
        let mut f = base();
        let closed = f[0x800];
        let opened = parse(&f).flag();
        let (_, dirty) = write_pages(&mut f, &[2], 0x08C5);
        let seq = [closed, opened, dirty[0x800], f[0x800]];
        t.check("F1", seq == [0xAC, 0xAC, 0x00, 0xAC], format!("{seq:02X?}"));
    }

    // F2: counter 0x0000FFFF; one write → 0x00010036 (4-byte width).
    {
        let mut f = base();
        f[0x806..0x80A].copy_from_slice(&0xFFFFu32.to_be_bytes());
        let (h, _) = write_pages(&mut f, &[2], 0x0001_0036);
        t.check(
            "F2",
            h.counter() == 0x0001_0036 && f[0x806..0x80A] == [0x00, 0x01, 0x00, 0x36],
            format!("{:#X}", h.counter()),
        );
    }

    // §3.3 statistics that state a rule.
    {
        let fresh = Header::new(0x08C4);
        t.check(
            "S/fresh-header",
            fresh.page()[..] == spec_page0(0x08C4, None)[..],
            "Header::new differs from §2.2".into(),
        );
        t.check(
            "S/version-block",
            fresh.build_name() == Some("HBAM2125JAN11") && fresh.min_version() == Some("Pro 12.0"),
            format!("{:?} {:?}", fresh.build_name(), fresh.min_version()),
        );
        t.check(
            "S/flag-AC",
            fresh.closed_cleanly(),
            "fresh header not clean".into(),
        );
        let f = file(69, 0x2000, Some(b"x"));
        t.check(
            "S/counter=max-stamp",
            parse(&f).counter() == max_page_stamp(&f),
            "counter != max stamp".into(),
        );
        let mut f = base();
        write_pages(&mut f, &[5], 0x0950);
        t.check(
            "S/counter-kept",
            parse(&f).counter() == max_page_stamp(&f),
            "writer broke counter = max stamp".into(),
        );
        // EAFI is optional for a reader: accepted with or without.
        t.check(
            "S/eafi-optional",
            Header::parse(&file(54, 0x900, Some(b"tpl"))).is_ok() && Header::parse(&base()).is_ok(),
            "EAFI presence changed acceptance".into(),
        );
    }

    println!(
        "STO-01 vectors: {} passed, {} failed, {} skipped",
        t.pass.len(),
        t.fail.len(),
        t.skip.len()
    );
    println!("  passed: {}", t.pass.join(" "));
    for s in &t.skip {
        println!("  skipped: {s}");
    }
    for s in &t.fail {
        println!("  FAILED: {s}");
    }
    assert!(t.fail.is_empty(), "{} vector(s) failed", t.fail.len());
}
