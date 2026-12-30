//! The time separator of a field object's key `0D` is at bytes 156–157, as
//! in the record FileMaker writes on a new field (LAY-02 v1.10 §2.10).
#![allow(clippy::unwrap_used)]

use fmstore::layouts::{decode_format, encode_format};

/// LAY-02 v1.10 §2.10, as observed.
const OBSERVED: &str = "000c0100000020ac00000000000000000000202f002cdd0000000002004f0075006900000000000000000000004e006f006e0000000000000000000000000101002f030106080000000000000000000000000000000000200000000000000000000000000000002000000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000009f00000100003a00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000500";

fn observed() -> Vec<u8> {
    let digits = (0..OBSERVED.len()).step_by(2);
    digits
        .map(|i| u8::from_str_radix(&OBSERVED[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn filemakers_own_record() {
    let v = observed();
    let f = decode_format(&v).unwrap();
    assert_eq!(f.time.separator, ':');
    // Another setting changed: the time bytes stay.
    let mut other = f.clone();
    other.number.decimals = Some(3);
    assert_eq!(encode_format(&other, Some(&v))[151..], v[151..]);
    // Another separator: those two bytes only.
    let mut other = f.clone();
    other.time.separator = 'h';
    let mut want = v.clone();
    want[157] = b'h';
    assert_eq!(encode_format(&other, Some(&v)), want);
    assert_eq!(decode_format(&want).unwrap().time.separator, 'h');
    // A new record.
    assert_eq!(encode_format(&f, None)[155..158], [0, 0, 0x3A]);
}

#[test]
fn files_saved_by_basecraft_before() {
    for last in [0, 0x3A] {
        let mut old = observed();
        old[155..158].copy_from_slice(&[0, 0x3A, last]);
        let f = decode_format(&old).unwrap();
        assert_eq!(f.time.separator, ':', "{last}");
        // Written right, its other bytes kept.
        assert_eq!(encode_format(&f, Some(&old)), observed(), "{last}");
    }
}
