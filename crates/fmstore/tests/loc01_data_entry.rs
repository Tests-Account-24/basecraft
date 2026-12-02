//! LOC-01 v1.3 §2.4.1: storage of the File Options *Data entry* choice
//! (FL07: key `02 18` byte 2 `84` → `80`; FL08: « Ask » `82`, key `02 06`
//! byte 17 `05`), and §2.4.2 / §3.7 FL09–FL11: which locale parses a
//! formula (cal01).
#![allow(clippy::unwrap_used)]

use fmlocale::DataEntryOption;
use fmstore::file_options::{
    FileOptions, KEY_06, TextEntry, data_entry, data_entry_06, read_data_entry, set_data_entry,
    set_data_entry_06, set_data_entry_choice, write_data_entry, write_file_options,
};
use fmstore::header::Header;
use fmstore::tree::{ItemKey, build_items, lookup};
use fmstore::update::{Layout, put};

#[test]
fn raw_02_18() {
    let mut v = FileOptions::default().encode();
    let before = v.clone();
    assert_eq!(v[2], 0x84);
    assert_eq!(data_entry(&v), Some(TextEntry::System));
    assert!(set_data_entry(&mut v, TextEntry::File));
    let mut want = before.clone();
    want[2] = 0x80;
    assert_eq!(v, want, "FL07");
    assert_eq!(data_entry(&v), Some(TextEntry::File));
    assert!(set_data_entry(&mut v, TextEntry::Ask));
    assert_eq!(v[2], 0x82, "FL08");
    assert_eq!(data_entry(&v), Some(TextEntry::Ask));
    assert!(set_data_entry(&mut v, TextEntry::System));
    assert_eq!(v, before);
    assert_eq!(data_entry(&[0, 0, 0x84]), None);
    assert!(!set_data_entry(&mut [0, 0, 0x84], TextEntry::File));
    assert_eq!(TextEntry::System.option(), DataEntryOption::AlwaysSystem);
    assert_eq!(TextEntry::File.option(), DataEntryOption::AlwaysFile);
}

#[test]
fn raw_02_06() {
    let mut v: Vec<u8> = (0..46u8).map(|i| i.wrapping_mul(37)).collect();
    v[17] = 0x05;
    let before = v.clone();
    assert_eq!(data_entry_06(&v), Some(true));
    assert!(set_data_entry_06(&mut v, false));
    let mut want = before.clone();
    want[17] = 0x01;
    assert_eq!(v, want);
    assert_eq!(data_entry_06(&v), Some(false));
    assert!(set_data_entry_06(&mut v, true));
    assert_eq!(v, before);
    assert_eq!(data_entry_06(&[0x05; 17]), None);
    assert!(!set_data_entry_06(&mut [0x05; 17], true));
}

#[test]
fn in_file() {
    let lay = Layout::default();
    let mut f = build_items(Header::new(0x1000), &[], lay).unwrap();
    assert!(
        write_data_entry(&mut f, TextEntry::File, lay)
            .unwrap()
            .is_none()
    );
    write_file_options(&mut f, &FileOptions::default(), lay).unwrap();
    let raw = |f: &[u8]| lookup(f, &[vec![0x02]], &[0x18]).unwrap().unwrap();
    let a = raw(&f);
    assert_eq!(read_data_entry(&f).unwrap(), Some(TextEntry::System));
    write_data_entry(&mut f, TextEntry::File, lay).unwrap();
    let b = raw(&f);
    let changed: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
    assert_eq!((changed, a[2], b[2]), (vec![2], 0x84, 0x80));
    assert_eq!(read_data_entry(&f).unwrap(), Some(TextEntry::File));
}

/// FL07 / FL08: one call writes both keys; byte 17 of `02 06` is `05`
/// for system and « Ask », `01` only for the file's settings.
#[test]
fn choice_both_keys() {
    let lay = Layout::default();
    let mut f = build_items(Header::new(0x1000), &[], lay).unwrap();
    assert!(!set_data_entry_choice(&mut f, TextEntry::File, lay).unwrap());
    write_file_options(&mut f, &FileOptions::default(), lay).unwrap();
    let mut k06: Vec<u8> = (0..46u8).collect();
    k06[17] = 0x05;
    let key = ItemKey::value(vec![vec![0x02], vec![KEY_06]]);
    put(&mut f, key, k06.clone(), lay).unwrap();
    let get = |f: &[u8], k: u8| lookup(f, &[vec![0x02]], &[k]).unwrap().unwrap();
    for (e, b18, b06) in [
        (TextEntry::File, 0x80, 0x01),
        (TextEntry::Ask, 0x82, 0x05),
        (TextEntry::System, 0x84, 0x05),
        (TextEntry::File, 0x80, 0x01),
    ] {
        assert!(set_data_entry_choice(&mut f, e, lay).unwrap());
        assert_eq!(get(&f, 0x18)[2], b18, "{e:?}");
        let mut want = k06.clone();
        want[17] = b06;
        assert_eq!(get(&f, KEY_06), want, "{e:?}: byte 17, other bytes kept");
        assert_eq!(read_data_entry(&f).unwrap(), Some(e));
    }
}

/// FL09–FL11 (§2.4.2), fr-custom file on the French system, state 1:
/// `Evaluate` reads with the file locale, a pasted formula with the
/// active one.
#[test]
fn parse_paths() {
    use cal01::{MemoryContext, evaluate, parse};
    use fmlocale::{active_locale, system_locale};
    let fc = fmlocale::fr_custom();
    let mut c = MemoryContext::default();
    let o = evaluate("Date ( 1 , 2 , 2019 )", fc, &mut c);
    assert_eq!((o.text(fc), o.error), ("2019-01-02".to_string(), 0), "FL09");
    let o = evaluate("1,5 + 0", fc, &mut c);
    assert_eq!((o.text(fc), o.error), ("?".to_string(), 1212), "FL10");
    // FL11: the active locale (the system's) cannot parse `1.5 + 0`, so
    // a pasted step keeps it commented out, `/*1.5 + 0*/`.
    let active = active_locale(fc, system_locale(), DataEntryOption::AlwaysSystem);
    assert!(parse("1.5 + 0", active, &c).is_err(), "FL11");
    assert!(parse("1,5 + 0", active, &c).is_ok());
}
