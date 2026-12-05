//! The storage-independent rules of the data file steps (SCR-17): the
//! Write and Read formats, where a write goes and which bytes a read
//! takes. The files and their positions are the host's.

/// « Requested data is missing »: a read that stops at the end of the
/// file short of its amount (SCR-17 v1.1 §2.4, F13).
pub const DATA_MISSING: u16 = 10;

/// SCR-17 Write formats (param): UTF-16 little-endian without BOM, UTF-8.
pub const WRITE_UTF16: u16 = 1;
pub const WRITE_UTF8: u16 = 2;
/// SCR-17 Read formats (param): UTF-16 (amount in characters), UTF-8
/// (amount in bytes), bytes.
pub const READ_UTF16: u16 = 1;
pub const READ_UTF8: u16 = 2;
pub const READ_BYTES: u16 = 3;

/// `data` read in `format` ([`READ_UTF16`] …): invalid sequences become
/// U+FFFD, a zero byte stays NUL; bytes map one to one onto U+0000–U+00FF
/// (🔸 a container is expected).
pub fn decode_data(data: &[u8], format: u16) -> String {
    match format {
        READ_UTF16 => {
            let units: Vec<u16> = data
                .chunks(2)
                .map(|c| match c {
                    [a, b] => u16::from_le_bytes([*a, *b]),
                    _ => 0xFFFD,
                })
                .collect();
            String::from_utf16_lossy(&units)
        }
        READ_UTF8 => String::from_utf8_lossy(data).into_owned(),
        _ => data.iter().map(|&b| char::from(b)).collect(),
    }
}

/// `text` in Write format `format`, with a LF when `newline`.
pub fn encode_data(text: &str, format: u16, newline: bool) -> Vec<u8> {
    let nl = if newline { "\n" } else { "" };
    let t = format!("{text}{nl}");
    if format == WRITE_UTF16 {
        t.encode_utf16().flat_map(u16::to_le_bytes).collect()
    } else {
        t.into_bytes()
    }
}

/// The bytes Read from Data File takes from a file of `len` bytes at
/// position `pos`: with no amount the whole file, from the start; else
/// `amount` characters (UTF-16, two bytes each) or bytes from `pos`, at
/// most to the end. The position moves to the end of the range.
pub fn read_range(len: usize, pos: usize, amount: Option<usize>, format: u16) -> (usize, usize) {
    match amount {
        None => (0, len),
        Some(n) => {
            let bytes = if format == READ_UTF16 {
                n.saturating_mul(2)
            } else {
                n
            };
            let at = pos.min(len);
            (at, at.saturating_add(bytes).min(len))
        }
    }
}

/// Write to Data File (SCR-17 v1.1 §2.4): `bytes` overwrite `data` from
/// `pos` (at most its end) and extend it past the end; the new position,
/// after them.
pub fn write_at(data: &mut Vec<u8>, pos: usize, bytes: &[u8]) -> usize {
    let at = pos.min(data.len());
    let end = (at + bytes.len()).min(data.len());
    data.splice(at..end, bytes.iter().copied());
    at + bytes.len()
}

/// Whether a read of `amount` that took `range` ([`read_range`]) stopped
/// short at the end of the file: error [`DATA_MISSING`] (v1.1 F13). A read
/// of exactly the bytes left gives 0 (v1.2 F14).
pub fn short_read(range: (usize, usize), amount: Option<usize>, format: u16) -> bool {
    let want = |n: usize| {
        if format == READ_UTF16 {
            n.saturating_mul(2)
        } else {
            n
        }
    };
    amount.is_some_and(|n| range.1 - range.0 < want(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.1 F10–F13.
    #[test]
    fn writes_and_short_reads() {
        let mut d = b"abcdef".to_vec();
        assert_eq!(write_at(&mut d, 0, b"XY"), 2);
        assert_eq!(write_at(&mut d, 2, b"XY"), 4);
        assert_eq!(d, b"XYXYef");
        assert_eq!(write_at(&mut d, 4, b"1234567"), 11);
        assert_eq!(d, b"XYXY1234567");
        assert_eq!(write_at(&mut d, 11, b"1234567"), 18);
        assert_eq!(d, b"XYXY12345671234567");
        let r = read_range(11, 0, Some(100), READ_UTF8);
        assert_eq!((r, short_read(r, Some(100), READ_UTF8)), ((0, 11), true));
        let r = read_range(11, 11, Some(5), READ_UTF8);
        assert_eq!((r, short_read(r, Some(5), READ_UTF8)), ((11, 11), true));
        let r = read_range(11, 0, Some(4), READ_UTF8);
        assert!(!short_read(r, Some(4), READ_UTF8));
        assert!(!short_read(
            read_range(11, 4, None, READ_UTF8),
            None,
            READ_UTF8
        ));
    }

    /// v1.2 F14: `abcdef`, Read 6; Read 4 then Read 2; Read 1 at the end;
    /// Read 7.
    #[test]
    fn read_to_the_end() {
        let read = |pos, n| {
            let r = read_range(6, pos, Some(n), READ_UTF8);
            (r, short_read(r, Some(n), READ_UTF8))
        };
        assert_eq!(read(0, 6), ((0, 6), false));
        assert_eq!(read(0, 4), ((0, 4), false));
        assert_eq!(read(4, 2), ((4, 6), false));
        assert_eq!(read(6, 1), ((6, 6), true));
        assert_eq!(read(0, 7), ((0, 6), true));
    }

    #[test]
    fn ranges() {
        // F05: no amount reads the whole file from the start.
        assert_eq!(read_range(10, 4, None, READ_UTF8), (0, 10));
        assert_eq!(read_range(10, 4, Some(2), READ_UTF16), (4, 8));
        assert_eq!(read_range(10, 12, Some(2), READ_UTF8), (10, 10));
        assert_eq!(encode_data("é", WRITE_UTF16, true), [0xE9, 0, 10, 0]);
        assert_eq!(decode_data(&[0x61, 0, 0x62], READ_UTF16), "a\u{FFFD}");
    }
}
