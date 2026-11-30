//! FND-04 §2.9 (completing SCH-04 §2.3): the stored sort entry, one per
//! line of a relationship's *Tri* dialog. Variable length:
//!
//! | Part | Bytes |
//! |---|---|
//! | occurrence, field | `04 03 D0000y`, `02 01 ff` |
//! | 🔸 | `00 01` |
//! | summary field | its occurrence and field; unset: `02 01 00` `02 01 00` |
//! | 🔸 | `00 01` |
//! | value list | `00` none, `02 01 nn` list *nn* |
//! | direction | `00`, `01`, `02` by value list |
//! | language | 4 bytes big-endian, REC-03c code (`00000018` Français), `0` none |
//!
//! Identifiers are length-prefixed SCH-01 key numbers (`02 01 07` = 7).
//! The same encoding lives in fmstore (`occurrences::lp`); fmfind does not
//! depend on fmstore, so it is duplicated here.

use fmcollate::Language;

pub const ASCENDING: u8 = 0;
pub const DESCENDING: u8 = 1;
/// « Tri selon liste de valeurs ».
pub const VALUE_LIST: u8 = 2;
/// The two 🔸 `00 01` parts, as observed on every entry.
pub const OBSERVED: [u8; 2] = [0x00, 0x01];

/// One stored sort entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortEntry {
    /// The sorted occurrence.
    pub occ: u32,
    pub field: u32,
    /// 🔸 `00 01`, probably the repetition.
    pub rep: [u8; 2],
    /// « Retrier selon rubrique de type Statistique »: the summary field's
    /// occurrence and field.
    pub summary: Option<(u32, u32)>,
    /// 🔸 `00 01`, a flag.
    pub flag: [u8; 2],
    /// The value list's identifier.
    pub value_list: Option<u32>,
    /// [`ASCENDING`], [`DESCENDING`] or [`VALUE_LIST`].
    pub direction: u8,
    /// « Ignorer la langue de la rubrique »: the REC-03c (W3) code, 0 for
    /// none. 🔸 The dialog copies it onto non-text keys, where it is
    /// ignored.
    pub language: u32,
}

impl SortEntry {
    /// `field` of `occ`, no option.
    pub fn new(occ: u32, field: u32, descending: bool) -> Self {
        SortEntry {
            occ,
            field,
            rep: OBSERVED,
            summary: None,
            flag: OBSERVED,
            value_list: None,
            direction: if descending { DESCENDING } else { ASCENDING },
            language: 0,
        }
    }

    /// The language, `None` when unset or unknown.
    pub fn lang(&self) -> Option<Language> {
        Language::from_w3(u16::try_from(self.language).ok()?)
    }

    /// Appends the entry; `None` for an identifier too large to encode.
    pub fn encode(&self, out: &mut Vec<u8>) -> Option<()> {
        out.extend(lp(self.occ)?);
        out.extend(lp(self.field)?);
        out.extend_from_slice(&self.rep);
        let (so, sf) = self.summary.unwrap_or((0, 0));
        out.extend(lp(so)?);
        out.extend(lp(sf)?);
        out.extend_from_slice(&self.flag);
        match self.value_list {
            Some(v) => out.extend(lp(v)?),
            None => out.push(0),
        }
        out.push(self.direction);
        out.extend_from_slice(&self.language.to_be_bytes());
        Some(())
    }

    /// Reads an entry at the start of `b`: the entry and the rest.
    pub fn take(b: &[u8]) -> Option<(Self, &[u8])> {
        let (occ, r) = take_lp(b)?;
        let (field, r) = take_lp(r)?;
        let (rep, r) = r.split_first_chunk::<2>()?;
        let (so, r) = take_lp(r)?;
        let (sf, r) = take_lp(r)?;
        let (flag, r) = r.split_first_chunk::<2>()?;
        let (value_list, r) = match r.split_first()? {
            (0, r) => (None, r),
            _ => take_lp(r).map(|(v, r)| (Some(v), r))?,
        };
        let (&direction, r) = r.split_first()?;
        let (lang, r) = r.split_first_chunk::<4>()?;
        Some((
            SortEntry {
                occ,
                field,
                rep: *rep,
                summary: (so, sf).ne(&(0, 0)).then_some((so, sf)),
                flag: *flag,
                value_list,
                direction,
                language: u32::from_be_bytes(*lang),
            },
            r,
        ))
    }
}

/// SCH-01 key number: 1, 2 or 3 bytes.
fn key_number(n: u32) -> Option<Vec<u8>> {
    match n {
        0..=127 => Some(vec![n as u8]),
        128..=16_511 => Some((0x8000 + (n - 128) as u16).to_be_bytes().to_vec()),
        _ if n - 16_512 <= 0x3F_FFFF => Some((0xC0_0000 + n - 16_512).to_be_bytes()[1..].to_vec()),
        _ => None,
    }
}

fn parse_key_number(k: &[u8]) -> Option<u32> {
    match *k {
        [a @ 0..=0x7F] => Some(u32::from(a)),
        [a @ 0x80..=0xBF, b] => Some(128 + (u32::from(a & 0x3F) << 8 | u32::from(b))),
        [a @ 0xC0..=0xFF, b, c] => {
            Some(16_512 + (u32::from(a & 0x3F) << 16 | u32::from(b) << 8 | u32::from(c)))
        }
        _ => None,
    }
}

/// `n` length-prefixed twice: `02 01 07`, `04 03 D00004`.
fn lp(n: u32) -> Option<Vec<u8>> {
    let k = key_number(n)?;
    Some([&[k.len() as u8 + 1, k.len() as u8][..], &k].concat())
}

fn take_lp(b: &[u8]) -> Option<(u32, &[u8])> {
    let (&l, r) = b.split_first()?;
    let (v, rest) = r.split_at_checked(usize::from(l))?;
    let (&n, k) = v.split_first()?;
    (usize::from(n) == k.len()).then_some(())?;
    Some((parse_key_number(k)?, rest))
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let s: String = s.split_whitespace().collect();
        (0..s.len())
            .step_by(2)
            .map(|i| {
                u8::from_str_radix(&s[i..i + 2], 16)
                    .ok()
                    .unwrap_or_else(|| panic!("bad entry"))
            })
            .collect()
    }

    /// The five entries of §2.9, decoded and re-encoded.
    #[test]
    fn fnd04_stored_entries() {
        // `D0 00 04`: occurrence 4 of the catalog.
        let occ = parse_key_number(&[0xD0, 0, 4]).unwrap_or_else(|| panic!("bad entry"));
        let e = |field, summary, value_list, direction, language| SortEntry {
            summary,
            value_list,
            direction,
            language,
            ..SortEntry::new(occ, field, false)
        };
        let cases = [
            (
                "0403D00004 020106 0001 020100 020100 0001 020101 02 00000000",
                e(6, None, Some(1), VALUE_LIST, 0),
            ),
            (
                "0403D00004 020107 0001 020100 020100 0001 00 01 00000000",
                e(7, None, None, DESCENDING, 0),
            ),
            (
                "0403D00004 02010C 0001 020100 020100 0001 00 00 00000018",
                e(12, None, None, ASCENDING, 0x18),
            ),
            (
                "0403D00004 02010E 0001 0403D00004 020110 0001 00 00 00000018",
                e(14, Some((occ, 16)), None, ASCENDING, 0x18),
            ),
            (
                "0403D00004 02010F 0001 020100 020100 0001 00 00 00000018",
                e(15, None, None, ASCENDING, 0x18),
            ),
        ];
        let mut all = Vec::new();
        for (h, want) in cases {
            let b = hex(h);
            let (got, rest) = SortEntry::take(&b).unwrap_or_else(|| panic!("bad entry"));
            assert_eq!(got, want, "{h}");
            assert!(rest.is_empty());
            let mut out = Vec::new();
            want.encode(&mut out).unwrap_or_else(|| panic!("bad entry"));
            assert_eq!(out, b, "{h}");
            all.extend(b);
        }
        assert_eq!(cases[2].1.lang(), Some(Language::French));
        // Back to back, as in a definition.
        let mut r = &all[..];
        for (_, want) in cases {
            let (got, rest) = SortEntry::take(r).unwrap_or_else(|| panic!("bad entry"));
            assert_eq!(got, want);
            r = rest;
        }
        // 24 bytes without a value list or summary field.
        let mut out = Vec::new();
        SortEntry::new(occ, 7, false)
            .encode(&mut out)
            .unwrap_or_else(|| panic!("bad entry"));
        assert_eq!(out.len(), 24);
    }
}
