//! PRN-01 v1.12 §2.8.1, PR35, PR36, PR38, PR39: the page setup a file
//! keeps in key `02 87`, on a synthetic file. The `W_PM` block (a
//! printer's settings in a real file) is made up here.
#![allow(clippy::unwrap_used)]

use fmstore::copies::{CopyKind, save_copy};
use fmstore::file_options::{
    FileOptions, has_mac_page_setup, read_file_options, read_page_setup, write_file_options,
    write_page_margins, write_page_setup,
};
use fmstore::header::Header;
use fmstore::recover::check;
use fmstore::scripts::{PageComm, encode_print_blocks, print_blocks};
use fmstore::tree::{ItemKey, build_items, scan_under, undeclared_nodes};
use fmstore::update::{Changes, Layout, commit};

const A4: (f32, f32) = (595.0, 842.0);
const LETTER: (f32, f32) = (612.0, 792.0);

/// `Comm` as the vectors give it: byte 0, then the floats' bytes
/// (1.0, −12, −12, then the four that vary).
fn comm(orientation: u8, rest: [u32; 4]) -> Vec<u8> {
    let mut v = vec![orientation];
    for f in [0x3F80_0000, 0xC140_0000, 0xC140_0000].iter().chain(&rest) {
        v.extend(u32::to_be_bytes(*f));
    }
    v
}

// 583, 830, 571, 818, 600, 780, 588, 768 as float32.
const F583: u32 = 0x4411_C000;
const F830: u32 = 0x444F_8000;
const F571: u32 = 0x440E_C000;
const F818: u32 = 0x444C_8000;
const F600: u32 = 0x4416_0000;
const F780: u32 = 0x4443_0000;
const F588: u32 = 0x4413_0000;
const F768: u32 = 0x4440_0000;

fn w_pm() -> Vec<u8> {
    (0..3448u32).map(|i| (i * 7 % 251) as u8).collect()
}

/// A file whose `02/87` holds `value` in 1000-byte pieces.
fn file(value: Option<&[u8]>) -> Vec<u8> {
    let lay = Layout::default();
    let mut f = build_items(Header::new(0x1000), &[], lay).unwrap();
    write_file_options(&mut f, &FileOptions::default(), lay).unwrap();
    let Some(value) = value else { return f };
    let at = |n: u8| ItemKey::value(vec![vec![2], vec![0x87], vec![n]]);
    let len = (value.len() as u32).to_be_bytes().to_vec();
    let mut c = Changes::from([(at(0), Some(len))]);
    for (n, p) in (1..).zip(value.chunks(1000)) {
        c.insert(at(n), Some(p.to_vec()));
    }
    commit(&mut f, &c, lay).unwrap();
    f
}

/// The value of `02/87`: its pieces joined in key order.
fn stored(f: &[u8]) -> Vec<u8> {
    let node = [vec![2], vec![0x87]];
    let items = scan_under(f, &node).unwrap();
    let whole = items
        .iter()
        .find(|(k, _)| *k == ItemKey::value(node.to_vec()));
    match whole {
        Some((_, v)) => v.clone(),
        None => (items.iter())
            .filter(|(k, _)| k.full.len() == 3 && k.full[2] != [0])
            .flat_map(|(_, v)| v.clone())
            .collect(),
    }
}

/// The margins stored beside a Mac's `M_PM` (made up here): a new paper
/// takes the ones it is given or keeps the file's, and the rest stays.
#[test]
fn margins_of_the_file() {
    let lay = Layout::default();
    let value = |c: &PageComm| encode_print_blocks(&[(*b"Comm", c.encode()), (*b"M_PM", w_pm())]);
    let own = [50.0, 70.0, 90.0, 30.0];
    let comm = PageComm::default().with(612.0, 792.0, false).unwrap();
    assert_eq!(comm.margins(), [12.0; 4]);
    let comm = comm.with_margins(own).unwrap();
    assert_eq!(comm.paper, [-30.0, -50.0, 582.0, 742.0]);
    assert_eq!(comm.printable, [512.0, 652.0]);
    let mut f = file(Some(&value(&comm)));
    assert!(has_mac_page_setup(&f));
    write_page_setup(&mut f, LETTER, true, lay).unwrap();
    let wide = read_page_setup(&f).unwrap();
    assert_eq!((wide.margins(), wide.printable), (own, [652.0, 512.0]));
    write_page_margins(&mut f, A4, true, Some([18.0, 18.0, 41.0, 18.0]), lay).unwrap();
    let c = read_page_setup(&f).unwrap();
    assert_eq!((c.size(), c.margins()), (A4, [18.0, 18.0, 41.0, 18.0]));
    // No room left: those the file has.
    write_page_margins(&mut f, A4, true, Some([500.0; 4]), lay).unwrap();
    assert_eq!(read_page_setup(&f), Some(c));
    assert_eq!(stored(&f), value(&c));
    assert!(check(&f).ok());
    // Windows' setup, none, a damaged one.
    let w = encode_print_blocks(&[(*b"Comm", c.encode()), (*b"W_PM", w_pm())]);
    for v in [Some(&w[..]), None, Some(b"M_PM")] {
        assert!(!has_mac_page_setup(&file(v)));
    }
}

#[test]
fn page_setup_of_the_file() {
    let lay = Layout::default();
    let value = |c: Vec<u8>| encode_print_blocks(&[(*b"Comm", c), (*b"W_PM", w_pm())]);
    // PR35: as created, A4 portrait.
    let pr35 = comm(0, [F583, F830, F571, F818]);
    let mut f = file(Some(&value(pr35.clone())));
    let c = read_page_setup(&f).unwrap();
    assert_eq!((c.size(), c.landscape), (A4, false));
    assert_eq!((c, c.encode()), (PageComm::default(), pr35));
    // PR36, PR38, PR39, each on the file before: `Comm` as FileMaker
    // wrote it, `W_PM` byte for byte, nothing else changed.
    for (name, size, landscape, want) in [
        ("PR36", A4, true, comm(2, [F583, F830, F818, F571])),
        ("PR38", LETTER, false, comm(0, [F600, F780, F588, F768])),
        ("PR39", LETTER, true, comm(2, [F600, F780, F768, F588])),
    ] {
        write_page_setup(&mut f, size, landscape, lay).unwrap();
        assert_eq!(stored(&f), value(want), "{name}");
        let c = read_page_setup(&f).unwrap();
        assert_eq!((c.size(), c.landscape), (size, landscape), "{name}");
        assert_eq!(undeclared_nodes(&f).unwrap(), [], "{name}");
        let r = check(&f);
        assert!(r.ok() && r.errors.is_empty(), "{name}: {:?}", r.errors);
        let o = read_file_options(&f).unwrap();
        assert_eq!(o, Some(FileOptions::default()), "{name}");
    }
    for kind in [CopyKind::Copy, CopyKind::Compacted, CopyKind::Clone] {
        let copy = save_copy(&f, kind).unwrap();
        assert_eq!(stored(&copy), stored(&f), "{kind:?}");
    }
}

/// A printer's own margins stay when the paper or orientation changes.
#[test]
fn margins_are_kept() {
    let c = PageComm {
        landscape: false,
        paper: [-10.0, -20.0, 585.0, 822.0],
        printable: [565.0, 802.0],
    };
    let c = c.with(LETTER.0, LETTER.1, true).unwrap();
    assert_eq!(c.paper, [-10.0, -20.0, 602.0, 772.0]);
    assert_eq!(c.printable, [752.0, 582.0]);
}

/// No value, or a damaged one: no setup, and a choice writes `Comm`, the
/// other blocks kept when they can be told apart.
#[test]
fn absent_or_damaged() {
    let nan = f32::NAN.to_bits();
    let inf = f32::INFINITY.to_bits();
    let huge = 1.0e30f32.to_bits();
    let blocks = |c: Vec<u8>| encode_print_blocks(&[(*b"Comm", c), (*b"W_PM", w_pm())]);
    let good = [F583, F830, F571, F818];
    let mut scale = comm(0, good);
    scale[1..5].copy_from_slice(&2f32.to_be_bytes());
    let values = [
        blocks(comm(1, good)),
        blocks(comm(0, [nan, F830, F571, F818])),
        blocks(comm(0, [F583, inf, F571, F818])),
        blocks(comm(0, [huge, huge, F571, F818])),
        blocks(comm(0, [0, 0, F571, F818])),
        blocks(comm(0, [F583, F830, nan, F818])),
        blocks(comm(0, [F583, F830, F571, huge])),
        blocks(scale),
        blocks(vec![0; 28]),
        blocks(vec![]),
        encode_print_blocks(&[(*b"W_PM", w_pm())]),
    ];
    let want = comm(2, [F600, F780, F768, F588]);
    for (i, v) in values.iter().enumerate() {
        let mut f = file(Some(v));
        assert_eq!(read_page_setup(&f), None, "{i}");
        write_page_setup(&mut f, LETTER, true, Layout::default()).unwrap();
        assert_eq!(stored(&f), blocks(want.clone()), "{i}");
        assert!(check(&f).ok(), "{i}");
    }
    // Not blocks at all, a length past the end, no value.
    let cut = [&b"Comm"[..], &[0xFF; 4], &[0; 9]].concat();
    for v in [None, Some(&b"xx"[..]), Some(&cut[..])] {
        let mut f = file(v);
        assert_eq!(read_page_setup(&f), None);
        write_page_setup(&mut f, LETTER, true, Layout::default()).unwrap();
        let b = print_blocks(&stored(&f)).unwrap();
        assert_eq!(b, [(*b"Comm", want.clone())]);
        assert_eq!(undeclared_nodes(&f).unwrap(), []);
        assert!(check(&f).ok());
    }
    // A paper of no possible size is not written.
    let mut f = file(None);
    let was = f.clone();
    assert!(write_page_setup(&mut f, (0.0, f32::NAN), false, Layout::default()).is_err());
    assert_eq!(f, was);
}
