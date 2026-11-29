//! STO-01 v1.1 §3 test vectors, on synthetic buffers built from the spec.
//!
//! The §3.1 table was transcribed by hand: its "alteration" column is prose
//! (byte offsets, "+1", ranges), so each row becomes one closure below.
//! Opening uses `Header::open` with every page 1 … 53 of the original file
//! as the block tree's references (see `common::referenced`).
//! Run with `--nocapture` to see the summary; any mismatch fails the test.
#![allow(clippy::panic)]

mod common;

use common::{PAGE, Tally, base, build, loc_de_order, referenced};
use fmstore::header::{Damage, Header, HeaderError, max_page_stamp};

fn file(pages: u32, counter: u32, eafi: Option<&[u8]>) -> Vec<u8> {
    build(pages, &loc_de_order(pages), counter, eafi)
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

type Alter = Box<dyn Fn(&mut Vec<u8>)>;

fn bump(at: usize) -> Alter {
    Box::new(move |f| f[at] = f[at].wrapping_add(1))
}
fn set(at: usize, v: u8) -> Alter {
    Box::new(move |f| f[at] = v)
}
fn page_size(v: u32) -> Alter {
    Box::new(move |f| f[0x14..0x18].copy_from_slice(&v.to_be_bytes()))
}
fn cut(n: usize) -> Alter {
    Box::new(move |f| f.truncate(f.len() - n))
}
fn zero_page1() -> Alter {
    Box::new(|f| f[PAGE..2 * PAGE].fill(0))
}
fn all(alters: Vec<Alter>) -> Alter {
    Box::new(move |f| alters.iter().for_each(|a| a(f)))
}

/// §3.1 (plus the §2.3 table rows), one row each.
fn opening_vectors() -> Vec<(&'static str, Alter, Want)> {
    vec![
        ("C00", Box::new(|_: &mut Vec<u8>| {}), Opens),
        ("C01", set(0x00, 0x01), VERSION),
        ("C02", set(0x01, 0x02), VERSION),
        ("B02", bump(0x02), VERSION),
        ("B03", bump(0x03), VERSION),
        ("B04", bump(0x04), VERSION),
        ("B05", bump(0x05), VERSION),
        ("B06", bump(0x06), NOT_FM),
        ("B07", bump(0x07), NOT_FM),
        ("B08", bump(0x08), VERSION),
        ("B09", bump(0x09), VERSION),
        ("B0A", bump(0x0A), NOT_FM),
        ("C18", set(0x0B, 0x03), NOT_FM),
        ("B0C", bump(0x0C), VERSION),
        ("B0D", bump(0x0D), VERSION),
        ("C14", set(0x0E, 0x00), VERSION),
        ("C03", set(0x13, b'8'), VERSION),
        // C04: the first attempt crashed FileMaker (see skips); repeated
        // attempts gave the Récupérer message (§2.3), tested here.
        ("C04", page_size(0x2000), RECOVER),
        ("B15", bump(0x15), RECOVER),
        ("B16", bump(0x16), RECOVER),
        ("B17", bump(0x17), RECOVER),
        ("P0", page_size(0), RECOVER),
        ("P2048", page_size(2048), RECOVER),
        ("P4097", page_size(4097), RECOVER),
        ("C05", set(0x200 + 25, b'2'), Opens),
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
        ("C09", cut(1000), ACCESS),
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
        ("C16", zero_page1(), RECOVER),
        ("C17", Box::new(|f: &mut Vec<u8>| f.truncate(PAGE)), VERSION),
        ("V0F", bump(0x0F), VERSION),
        ("V10", bump(0x10), VERSION),
        ("V11", bump(0x11), VERSION),
        ("V12", bump(0x12), VERSION),
        ("M01", all(vec![bump(0x06), cut(1000)]), NOT_FM),
        ("M02", all(vec![bump(0x00), cut(1000)]), VERSION),
        // M03: FileMaker quit (see skips); §4 says an implementation must
        // simply refuse, and by the check order that is Récupérer.
        ("M03", all(vec![page_size(8192), cut(1000)]), RECOVER),
        ("M04", all(vec![bump(0x06), bump(0x00)]), NOT_FM),
        ("M05", all(vec![bump(0x00), page_size(2048)]), VERSION),
        ("M06", all(vec![bump(0x06), page_size(2048)]), NOT_FM),
        (
            "M07",
            Box::new(|f: &mut Vec<u8>| f.extend_from_slice(&[0; 100])),
            Opens,
        ),
        ("M08", all(vec![page_size(2048), zero_page1()]), RECOVER),
        ("M09", all(vec![zero_page1(), cut(1000)]), RECOVER),
        ("M11", all(vec![page_size(2048), cut(1000)]), RECOVER),
        ("M12", all(vec![bump(0x00), zero_page1()]), VERSION),
        (
            "M13",
            Box::new(|f: &mut Vec<u8>| {
                f.truncate(f.len() - PAGE);
                f.extend_from_slice(&[0; 100]);
            }),
            ACCESS,
        ),
    ]
}

fn parse(f: &[u8]) -> Header {
    match Header::parse(f) {
        Ok(h) => h,
        Err(e) => panic!("base file refused: {e}"),
    }
}

/// Writes a file the way the §3.2 experiments did: open for write, stamp
/// `pages` with `counter`'s low 32 bits, set the counter, close.
fn write_pages(f: &mut [u8], pages: &[usize], counter: u128) -> (Header, Vec<u8>) {
    let mut h = parse(f);
    h.begin_write();
    let dirty = h.page().to_vec();
    for &p in pages {
        f[p * PAGE + 0x10..p * PAGE + 0x14].copy_from_slice(&(counter as u32).to_be_bytes());
    }
    h.set_counter(counter);
    h.close();
    f[..PAGE].copy_from_slice(h.page());
    (h, dirty)
}

fn changed_offsets(a: &[u8], b: &[u8]) -> Vec<usize> {
    (0..a.len()).filter(|&i| a[i] != b[i]).collect()
}

#[test]
fn sto01_vectors() {
    let mut t = Tally::default();

    // §3.1 openings.
    for (id, alter, want) in opening_vectors() {
        let mut f = base();
        alter(&mut f);
        let got = match Header::open(&f, referenced(54)) {
            Ok(_) => Opens,
            Err(e) => Refused(e),
        };
        t.check(id, got == want, || format!("want {want:?}, got {got:?}"));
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
        t.check(id, f[0x200..0x228] == before[..], || {
            "version block rewritten".into()
        });
    }
    {
        let mut f = base();
        f[0x200..0x230].fill(0);
        write_pages(&mut f, &[2], 0x0900);
        let h = parse(&f);
        t.check(
            "C15/keep",
            f[0x200..0x230].iter().all(|&b| b == 0) && h.build_name().is_none(),
            || "zeroed block not kept zero".into(),
        );
    }

    // C07: flag 00 on opening = not closed cleanly; after FileMaker's write
    // the flag is AC and the counter 0x08ED.
    {
        let mut f = base();
        f[0x800] = 0;
        let h = parse(&f);
        t.check("C07/flag", !h.closed_cleanly(), || {
            "00 read as clean".into()
        });
        let (h, _) = write_pages(&mut f, &[2, 3], 0x08ED);
        t.check(
            "C07/after",
            f[0x800] == 0xAC && h.counter() == 0x08ED,
            || format!("flag {:02X}, counter {:#X}", f[0x800], h.counter()),
        );
    }

    // C08: counter 0xFFFF opens and is left unchanged when nothing is written.
    {
        let mut f = base();
        f[0x806..0x80A].copy_from_slice(&[0, 0, 0xFF, 0xFF]);
        let before = f.clone();
        let mut h = parse(&f);
        h.close();
        t.check(
            "C08/keep",
            h.counter() == 0xFFFF && h.page()[..] == before[..PAGE],
            || format!("counter {:#X}", h.counter()),
        );
    }

    // C10: the appended zero page is accepted; the header never resizes.
    {
        let mut f = base();
        f.extend_from_slice(&[0; PAGE]);
        parse(&f).close();
        t.check("C10/size", f.len() == 55 * PAGE, || "size changed".into());
    }

    t.skip("C04/B15/M03 first attempt (FileMaker quit / hung): FileMaker's own crash, not reproducible; refusal tested instead");
    t.skip(
        "§2.3 multi-file prompt « Souhaitez-vous poursuivre… »: FileMaker UI, not a storage rule",
    );

    // §3.2 E1, E5: open, close (twice) leaves the file identical.
    for id in ["E1", "E5"] {
        let f = file(56, 0x08C4, None);
        let mut g = f.clone();
        for _ in 0..2 {
            let mut h = parse(&g);
            h.close();
            g[..PAGE].copy_from_slice(h.page());
        }
        t.check(id, g == f, || "file changed".into());
    }

    // E4: a file with an EAFI block; open/close keeps the creation name.
    {
        let f = file(56, 0x08C4, Some(b"cal03_test"));
        let mut h = parse(&f);
        h.close();
        t.check(
            "E4",
            h.page()[..] == f[..PAGE] && h.eafi_name() == Some(&b"cal03_test"[..]),
            || format!("{:?}", h.eafi_name()),
        );
    }

    // E2: create a record: counter 0x1423 → 0x1473, only 0x809 changes.
    {
        let mut f = file(56, 0x1423, None);
        let before = f[..PAGE].to_vec();
        let (h, _) = write_pages(&mut f, &[2, 3, 49, 52, 53], 0x1473);
        let diff = changed_offsets(&before, h.page());
        t.check("E2", diff == [0x809], || format!("changed {diff:X?}"));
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
            || format!("changed {diff:X?}"),
        );
    }

    // F1: flag on disk: closed AC / open AC / after a change 00 / closed AC.
    {
        let mut f = base();
        let closed = f[0x800];
        let opened = parse(&f).flag();
        let (_, dirty) = write_pages(&mut f, &[2], 0x08C5);
        let seq = [closed, opened, dirty[0x800], f[0x800]];
        t.check("F1", seq == [0xAC, 0xAC, 0x00, 0xAC], || {
            format!("{seq:02X?}")
        });
    }

    // F2: counter 0x0000FFFF; one write → 0x00010036.
    {
        let mut f = base();
        f[0x806..0x80A].copy_from_slice(&0xFFFFu32.to_be_bytes());
        let (h, _) = write_pages(&mut f, &[2], 0x0001_0036);
        t.check(
            "F2",
            h.counter() == 0x0001_0036 && f[0x806..0x80A] == [0x00, 0x01, 0x00, 0x36],
            || format!("{:#X}", h.counter()),
        );
    }

    // F3: counter 0xFFFFFFFF; one write carries into 0x805: 01 00000036,
    // read back as a 5+ byte counter; pages keep the low 32 bits.
    {
        let mut f = base();
        f[0x806..0x80A].copy_from_slice(&[0xFF; 4]);
        let read = parse(&f).counter();
        let (h, _) = write_pages(&mut f, &[2, 3, 4, 5], 0x01_0000_0036);
        t.check(
            "F3",
            read == 0xFFFF_FFFF
                && f[0x805..0x80A] == [0x01, 0, 0, 0, 0x36]
                && f[0x801..0x805] == [0; 4]
                && parse(&f).counter() == 0x01_0000_0036
                && h.counter() as u32 == 0x36,
            || format!("{:02X?}", &f[0x801..0x80A]),
        );
    }

    // §3.3 statistics that state a rule.
    {
        let fresh = Header::new(0x08C4);
        t.check(
            "S/fresh-header",
            fresh.page()[..] == common::spec_page0(0x08C4, None)[..],
            || "Header::new differs from §2.2".into(),
        );
        t.check(
            "S/version-block",
            fresh.build_name() == Some("HBAM2125JAN11") && fresh.min_version() == Some("Pro 12.0"),
            || format!("{:?} {:?}", fresh.build_name(), fresh.min_version()),
        );
        t.check("S/flag-AC", fresh.closed_cleanly(), || {
            "fresh header not clean".into()
        });
        let f = file(69, 0x2000, Some(b"x"));
        t.check(
            "S/counter=max-stamp",
            parse(&f).counter() == u128::from(max_page_stamp(&f)),
            || "counter != max stamp".into(),
        );
        let mut f = base();
        write_pages(&mut f, &[5], 0x0950);
        t.check(
            "S/counter-kept",
            parse(&f).counter() == u128::from(max_page_stamp(&f)),
            || "writer broke counter = max stamp".into(),
        );
        // EAFI is optional for a reader: accepted with or without.
        t.check(
            "S/eafi-optional",
            Header::open(&file(54, 0x900, Some(b"tpl")), referenced(54)).is_ok()
                && Header::open(&base(), referenced(54)).is_ok(),
            || "EAFI presence changed acceptance".into(),
        );
        // A trailing partial page is ignored, as long as nothing referenced
        // falls into it (M07 vs C09).
        let mut f = base();
        f.extend_from_slice(&[0xEE; 100]);
        t.check(
            "S/trailing-bytes",
            Header::open(&f, referenced(54)).is_ok(),
            || "trailing bytes refused".into(),
        );
    }

    t.report("STO-01");
}
