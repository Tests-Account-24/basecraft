//! REC-01 v1.2 vectors: the record set `t/0D` of large tables (V09–V29,
//! entry level: growth, the 3 968 grid, deletions and later additions),
//! the record counter forms of §2.2.1, and V27–V29 through the record
//! writer on a synthetic file; v1.3 V30 (`FC` past 255) and V31 (record
//! keys past 16 511). Names "user1ab" / "Admin".
#![allow(clippy::panic)]

use std::collections::BTreeSet;

use fmstore::header::Header;
use fmstore::postings::{
    RecordSet, add_id, edit_set, grid_set, is_valid, remove_id, set_ids, set_items,
};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record, delete_record, last_record_id};
use fmstore::tables::{Author, create_table, id_value, key_number, parse_id_value};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| ok(u8::from_str_radix(&s[i..i + 2], 16)))
        .collect()
}

/// Records 1 … n added one by one, as a script loop does.
fn grown(n: u32) -> RecordSet {
    let mut s = RecordSet::new();
    for x in 1..=n {
        add_id(&mut s, x);
    }
    s
}

/// The entries as (key hex, value length).
fn shape(s: &RecordSet) -> Vec<(String, usize)> {
    set_items(s)
        .into_iter()
        .map(|(k, v)| (k.iter().map(|b| format!("{b:02X}")).collect(), v.len()))
        .collect()
}

fn value(s: &RecordSet, key: &str) -> Option<Vec<u8>> {
    set_items(s)
        .into_iter()
        .find(|(k, _)| *k == hex(key))
        .map(|(_, v)| v)
}

fn range(a: u32, b: u32) -> BTreeSet<u32> {
    (a..=b).collect()
}

#[test]
fn growth_v09_v19() {
    // V09–V11, V13.
    assert_eq!(value(&grown(1), "01"), Some(vec![]));
    assert_eq!(value(&grown(2), "00"), Some(hex("00000006")));
    assert_eq!(value(&grown(31), "00"), Some(hex("FFFFFFFE")));
    assert_eq!(value(&grown(32), "00"), Some(hex("FFFFFFFE00000001")));
    let v = ok(value(&grown(1000), "00").ok_or("no 00"));
    assert!(v.len() == 128 && v.ends_with(&hex("000001FF")));
    // V15–V16: 9 pieces on the grid.
    let keys = [
        "00", "8F00", "9E80", "AE00", "BD80", "C00D00", "C01C80", "C02C00", "C03B80",
    ];
    let s = grown(32_767);
    let want: Vec<(String, usize)> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.to_string(), if i < 8 { 496 } else { 128 }))
        .collect();
    assert_eq!(shape(&s), want);
    let s = grown(32_768);
    assert_eq!(shape(&s).last(), Some(&("C03B80".to_string(), 132)));
    assert!(ok(value(&s, "C03B80").ok_or("no piece")).ends_with(&hex("00000001")));
    // V14, V17–V19.
    for (n, entries, last, len) in [
        (16_512, 5, "BD80", 84),
        (40_000, 11, "C05A80", 44),
        (65_536, 17, "C0B780", 260),
        (100_000, 26, "C14300", 104),
    ] {
        let s = grown(n);
        let sh = shape(&s);
        assert_eq!(sh.len(), entries, "{n}");
        assert_eq!(sh.last(), Some(&(last.to_string(), len)), "{n}");
        assert!(sh[..entries - 1].iter().all(|(_, l)| *l == 496), "{n}");
    }
    // A fresh layout on the grid is what growth gives, every size.
    for n in [
        1, 2, 31, 32, 127, 128, 1000, 3967, 3968, 3969, 16_511, 16_512, 32_767, 40_000, 100_000,
    ] {
        let s = grown(n);
        assert_eq!(grid_set(&range(1, n)), s, "{n}");
        assert!(is_valid(&s) && set_ids(&s) == range(1, n), "{n}");
    }
    // 3 968 does not fit piece 0: a single entry, a piece from 3 969.
    assert_eq!(
        shape(&grown(3968)),
        [("00".into(), 496), ("8F00".into(), 0)]
    );
    assert_eq!(value(&grown(3969), "8F00"), Some(hex("00000003")));
}

#[test]
fn deletions_v20_v23() {
    // V20: records 4 000–11 999 of 40 000 deleted.
    let v17 = grown(40_000);
    let mut s = v17.clone();
    for x in 4000..=11_999 {
        remove_id(&mut s, x);
    }
    assert_eq!(value(&s, "00").map(|v| v.len()), Some(496));
    assert_eq!(value(&s, "8F00"), Some(hex("FFFFFFFF")));
    assert_eq!(value(&s, "9E80"), None);
    assert_eq!(value(&s, "AE00"), None);
    assert_eq!(value(&s, "AE60").map(|v| v.len()), Some(484));
    let rest = |s: &RecordSet| -> Vec<(String, usize)> {
        shape(s)
            .into_iter()
            .skip_while(|(k, _)| k != "BD80")
            .collect()
    };
    assert_eq!(rest(&s)[..7], rest(&v17)[..7]);
    // edit_set gives the same entries.
    let after = &range(1, 40_000) - &range(4000, 11_999);
    assert_eq!(edit_set(Some(v17), &after), s);
    // V21: then 39 601–40 000.
    for x in 39_601..=40_000 {
        remove_id(&mut s, x);
    }
    assert_eq!(value(&s, "C05A80"), None);
    assert_eq!(value(&s, "C04B00").map(|v| v.len()), Some(488));
    // V22: then 3 969–3 999: record 3 968 alone.
    for x in 3969..=3999 {
        remove_id(&mut s, x);
    }
    assert_eq!(value(&s, "8F00"), Some(vec![]));
    // V23: 40 001 … 40 431 created: a new piece at 40 000.
    for x in 40_001..=40_431 {
        add_id(&mut s, x);
    }
    assert_eq!(value(&s, "C05BC0").map(|v| v.len()), Some(56));
    assert_eq!(value(&s, "C04B00").map(|v| v.len()), Some(488));
    assert!(is_valid(&s));
}

#[test]
fn deletions_v24_v29() {
    // V24: zero words inside a piece stay.
    let mut s = grown(100_000);
    for x in (50_000..=50_099).chain(99_970..=100_000) {
        remove_id(&mut s, x);
    }
    let p = ok(value(&s, "C07980").ok_or("no piece"));
    let zeros = p
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|w| **w == [0; 4])
        .count();
    assert_eq!((p.len(), zeros), (496, 2));
    assert_eq!(shape(&s).last(), Some(&("C14300".to_string(), 100)));
    // V25–V26: trailing words trimmed; 1 001 becomes a single entry.
    let mut s = grown(1000);
    for x in 501..=1000 {
        remove_id(&mut s, x);
    }
    assert_eq!(shape(&s), [("00".into(), 64)]);
    add_id(&mut s, 1001);
    assert_eq!(shape(&s), [("00".into(), 64), ("8369".into(), 0)]);
    // V27–V29.
    let mut s = grown(1);
    remove_id(&mut s, 1);
    assert!(s.is_empty());
    add_id(&mut s, 2);
    assert_eq!(shape(&s), [("02".into(), 0)]);
    add_id(&mut s, 3);
    assert_eq!(value(&s, "00"), Some(hex("0000000C")));
    // Entries an older writer left (one oversized value) are laid out
    // afresh.
    let big = RecordSet::from([(0, vec![u32::MAX; 300])]);
    assert!(!is_valid(&big));
    let fresh = edit_set(Some(big), &range(1, 9599));
    assert_eq!(fresh, grid_set(&range(1, 9599)));
}

#[test]
fn counter_forms() {
    for (n, v) in [
        (1, "0101"),
        (127, "017F"),
        (128, "028000"),
        (1000, "028368"),
        (16_511, "02BFFF"),
        (16_512, "03C00000"),
        (32_767, "03C03F7F"),
        (32_768, "03C03F80"),
        (65_535, "03C0BF7F"),
        (65_536, "03C0BF80"),
        (100_000, "03C14620"),
    ] {
        assert_eq!(id_value(n), Some(hex(v)), "{n}");
        assert_eq!(parse_id_value(&hex(v)), Some(n), "{n}");
    }
    assert_eq!(key_number(40_000), Some(hex("C05BC0")));
}

/// `t/0D`'s entries as (key, value).
type Entries = Vec<(Vec<u8>, Vec<u8>)>;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

/// V27–V29 through the record writer: the node `t/0D` stays with no
/// entry, then `02`, then `00` = `0000000C`; the counter `01 03`.
#[test]
fn writer_v27_v29() {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "t", WHO, Layout::default()));
    let t = 129;
    let info = FieldInfo::default();
    let rec = Record::default();
    let id = ok(create_record(&mut f, t, &rec, &info, Layout::default()));
    ok(delete_record(&mut f, t, id, Layout::default()));
    let set_of = |f: &[u8]| -> (bool, Entries) {
        let items = ok(scan_items(f));
        let node = vec![hex("8001"), vec![0x0D]];
        let marker = items
            .iter()
            .any(|(k, _)| *k == ItemKey::marker(node.clone()));
        let values = items
            .into_iter()
            .filter(|(k, _)| k.full.len() == 3 && k.full.starts_with(&node))
            .filter(|(k, _)| *k == ItemKey::value(k.full.clone()))
            .map(|(k, v)| (k.full[2].clone(), v))
            .collect();
        (marker, values)
    };
    assert_eq!(set_of(&f), (true, vec![]));
    ok(create_record(&mut f, t, &rec, &info, Layout::default()));
    assert_eq!(set_of(&f), (true, vec![(vec![2], vec![])]));
    ok(create_record(&mut f, t, &rec, &info, Layout::default()));
    assert_eq!(set_of(&f), (true, vec![(vec![0], hex("0000000C"))]));
    assert_eq!(ok(last_record_id(&f, t)), 3);
}

// ---------------------------------------------------------------- v1.3

/// V30: one record modified 300 times: the count reads 255, 256, 300 and
/// `FC` = `02 80AC` (a length byte, then the key number; no cap at 255).
#[test]
fn v13_v30_mod_count_past_255() {
    use fmstore::records::{mod_count, read_record_of, update_record};
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "t", WHO, Layout::default()));
    let t = 129;
    let info = FieldInfo::default();
    let id = ok(create_record(
        &mut f,
        t,
        &Record::default(),
        &info,
        Layout::default(),
    ));
    let mut seen = Vec::new();
    for n in 1..=300u32 {
        ok(update_record(
            &mut f,
            t,
            id,
            &Record::default(),
            &info,
            Layout::default(),
        ));
        if [127, 128, 255, 256, 300].contains(&n) {
            let r = ok(read_record_of(&f, t, id)).unwrap_or_default();
            let fc = r.other.get(&vec![vec![0xFC]]).cloned();
            seen.push((ok(mod_count(&r)), fc));
        }
    }
    assert_eq!(
        seen,
        [
            (127, Some(hex("017F"))),
            (128, Some(hex("028000"))),
            (255, Some(hex("02807F"))),
            (256, Some(hex("028080"))),
            (300, Some(hex("0280AC"))),
        ]
    );
}

/// V31: a table filled to record id 16 640: one-byte keys up to `7F`,
/// two-byte `8000`–`BFFF` (16 384 keys), three-byte `C00000`–`C00080`
/// (129 keys); the counter `03 C00080`.
#[test]
fn v13_v31_record_keys_past_16_511() {
    use fmstore::records::record_path;
    let width = |n: u32| key_number(n).map_or(0, |k| k.len());
    let count = |w: usize| (1..=16_640u32).filter(|&n| width(n) == w).count();
    assert_eq!((count(1), count(2), count(3)), (127, 16_384, 129));
    assert_eq!(key_number(16_511), Some(hex("BFFF")));
    assert_eq!(key_number(16_512), Some(hex("C00000")));
    assert_eq!(key_number(16_640), Some(hex("C00080")));
    assert_eq!(id_value(16_640), Some(hex("03C00080")));
    assert_eq!(parse_id_value(&hex("03C00080")), Some(16_640));
    assert_eq!(
        record_path(129, 16_640),
        Some(vec![hex("8001"), vec![0x05], hex("C00080")])
    );
}
