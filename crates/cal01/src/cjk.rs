//! The double-byte character sets of `TextEncode` and `TextDecode` (CAL-19
//! §2.7). Each file of `cjk/` has one line per lead byte from 81, holding
//! the characters of the trail bytes from 40 (a space: none); they come
//! from the published code page tables.

use std::collections::HashMap;
use std::sync::OnceLock;

const TRAILS: usize = 0xFF - 0x40;
/// GB 18030's four-byte number of U+10000.
const SUPPLEMENTARY: u32 = 189_000;

pub(crate) struct Table {
    /// By lead and trail byte; a space where there is none.
    chars: Vec<char>,
    codes: HashMap<char, [u8; 2]>,
    /// GB 18030: the other characters up to U+FFFF, by four-byte number.
    four: Vec<char>,
}

impl Table {
    /// `skip`: the codes that only decode, their character having another.
    fn new(text: &str, skip: impl Fn(u16) -> bool) -> Table {
        let mut chars = vec![' '; 126 * TRAILS];
        let mut codes = HashMap::new();
        for (lead, line) in text.lines().enumerate() {
            for (trail, c) in line.chars().enumerate().filter(|(_, c)| *c != ' ') {
                chars[lead * TRAILS + trail] = c;
                let b = [0x81 + lead as u8, 0x40 + trail as u8];
                if !skip(u16::from_be_bytes(b)) {
                    codes.entry(c).or_insert(b);
                }
            }
        }
        Table {
            chars,
            codes,
            four: Vec::new(),
        }
    }

    /// Writes `c`; false when the set does not have it.
    pub(crate) fn encode(&self, c: char, out: &mut Vec<u8>) -> bool {
        if let Some(b) = self.codes.get(&c) {
            out.extend_from_slice(b);
            return true;
        }
        if self.four.is_empty() {
            return false;
        }
        let n = match self.four.binary_search(&c) {
            Ok(i) => i as u32,
            Err(_) if c >= '\u{10000}' => c as u32 - 0x10000 + SUPPLEMENTARY,
            Err(_) => return false,
        };
        out.extend([
            0x81 + (n / 12600) as u8,
            0x30 + (n / 1260 % 10) as u8,
            0x81 + (n / 10 % 126) as u8,
            0x30 + (n % 10) as u8,
        ]);
        true
    }

    /// The character `b` starts with and its length in bytes.
    pub(crate) fn decode(&self, b: &[u8]) -> Option<(char, usize)> {
        let lead = usize::from(b.first()?.checked_sub(0x81)?);
        let trail = *b.get(1)?;
        if !self.four.is_empty() && trail.is_ascii_digit() {
            let (c, d) = (b.get(2)?.checked_sub(0x81)?, b.get(3)?.checked_sub(0x30)?);
            if c > 125 || d > 9 {
                return None;
            }
            let n = ((lead as u32 * 10 + u32::from(trail - 0x30)) * 126 + u32::from(c)) * 10
                + u32::from(d);
            let c = match n.checked_sub(SUPPLEMENTARY) {
                Some(n) => char::from_u32(0x10000 + n),
                None => self.four.get(n as usize).copied(),
            };
            return c.map(|c| (c, 4));
        }
        let trail = usize::from(trail.checked_sub(0x40)?);
        let c = *self.chars.get(lead * TRAILS + trail)?;
        (trail < TRAILS && c != ' ').then_some((c, 2))
    }
}

/// Code page 932. Rows ED and EE repeat FA to FC, which Windows writes.
pub(crate) fn shift_jis() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let ed = |b: u16| matches!(b >> 8, 0xED | 0xEE);
        Table::new(include_str!("cjk/shift_jis.txt"), ed)
    })
}

pub(crate) fn gb18030() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Table::new(include_str!("cjk/gb18030.txt"), |_| false);
        t.four = ('\u{80}'..='\u{FFFF}')
            .filter(|c| !t.codes.contains_key(c))
            .collect();
        t
    })
}

/// Code page 950.
pub(crate) fn big5() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let numerals = |b: u16| matches!(b, 0xA2CC | 0xA2CE);
        Table::new(include_str!("cjk/big5.txt"), numerals)
    })
}

/// Code page 949, which holds all of EUC-KR.
pub(crate) fn euc_kr() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| Table::new(include_str!("cjk/euc-kr.txt"), |_| false))
}

#[cfg(test)]
mod tests {
    use crate::container::{decode, encode};

    #[test]
    fn known_codes_both_ways() {
        for (enc, text, hex) in [
            ("shift_jis", "日本語 ｱ－", "93fa967b8cea20b1817c"),
            ("gb18030", "中文é€😀한", "d6d0cec4a8a6a2e39439fc3683368433"),
            ("big5", "中文€十", "a4a4a4e5a3e1a451"),
            ("euc-kr", "한국힣똠€", "c7d1b1b9c6528c63a2e6"),
        ] {
            let b = encode(text, enc).unwrap();
            let got: String = b.iter().map(|x| format!("{x:02x}")).collect();
            assert_eq!(got, hex, "{enc}");
            assert_eq!(decode(&b, enc).unwrap(), text, "{enc}");
        }
        // Not in the set (§2.7), nor its look-alike (CAL-D13 R7).
        assert_eq!(encode("é−", "shift_jis").unwrap(), b"  ");
        // A lone lead byte keeps the ASCII after it.
        assert_eq!(decode(b"\x81\x20a", "shift_jis").unwrap(), "\u{FFFD} a");
        assert_eq!(decode(b"\x93", "shift_jis").unwrap(), "\u{FFFD}");
    }

    /// Every character of GB 18030, and every one a table reads.
    #[test]
    fn round_trips() {
        let all: String = ('\u{80}'..='\u{2FFFF}').collect();
        assert_eq!(
            decode(&encode(&all, "gb18030").unwrap(), "gb18030").unwrap(),
            all
        );
        for (enc, t) in [
            ("shift_jis", super::shift_jis()),
            ("big5", super::big5()),
            ("euc-kr", super::euc_kr()),
        ] {
            let all: String = t.chars.iter().filter(|c| **c != ' ').collect();
            assert_eq!(
                decode(&encode(&all, enc).unwrap(), enc).unwrap(),
                all,
                "{enc}"
            );
        }
    }
}
