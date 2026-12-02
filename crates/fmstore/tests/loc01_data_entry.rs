//! LOC-01 v1.2 §2.4.1: storage of the File Options *Data entry* choice
//! (FL07: key `02 18` byte 2 `84` → `80`; key `02 06` `05` → `01`).
#![allow(clippy::unwrap_used)]

use fmlocale::DataEntryOption;
use fmstore::file_options::{
    FileOptions, TextEntry, data_entry, data_entry_06, read_data_entry, set_data_entry,
    set_data_entry_06, write_data_entry, write_file_options,
};
use fmstore::header::Header;
use fmstore::tree::{build_items, lookup};
use fmstore::update::Layout;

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
    assert!(set_data_entry(&mut v, TextEntry::System));
    assert_eq!(v, before);
    assert_eq!(data_entry(&[0, 0, 0x84]), None);
    assert!(!set_data_entry(&mut [0, 0, 0x84], TextEntry::File));
    assert_eq!(TextEntry::System.option(), DataEntryOption::AlwaysSystem);
    assert_eq!(TextEntry::File.option(), DataEntryOption::AlwaysFile);
}

#[test]
fn raw_02_06() {
    let mut v = vec![0xAA, 0x05, 0x55];
    assert_eq!(data_entry_06(&v, 1), Some(true));
    assert!(set_data_entry_06(&mut v, 1, false));
    assert_eq!(v, [0xAA, 0x01, 0x55]);
    assert_eq!(data_entry_06(&v, 1), Some(false));
    assert!(set_data_entry_06(&mut v, 1, true));
    assert_eq!(v, [0xAA, 0x05, 0x55]);
    assert_eq!(data_entry_06(&v, 3), None);
    assert!(!set_data_entry_06(&mut v, 3, true));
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
