//! LAY-03 v1.5 §2.11: the file's own locale data, key `0D` of root node
//! `02`: a header of small values (🔸 not decoded), then length-prefixed
//! texts (a length byte, then the text's bytes as STO-04 stores text,
//! SCSU XOR `5A`): AM and PM (English and Japanese files only), the 7
//! weekdays (Sunday first) and their 7 abbreviations, the 12 months and
//! their 12 abbreviations, the 4 quarters and their 4 abbreviations, then
//! the five long-date separators (before element 1, after elements 1–4).
//!
//! Choices (🔸): the length counts bytes; the header's size is unknown,
//! so the texts are found as the 51 length-prefixed texts that end the
//! value exactly, starting as late as possible (AM and PM, when present, come before them and are not
//! needed). The order of the long-date elements is not stored where it
//! was looked for (§2.11 🔸): it stays the language preset's.

use fmlocale::LocaleElements;

use crate::stream::FileError;
use crate::text::decode_text;
use crate::tree::lookup;

/// The root node and key of the value.
pub const NODE: u8 = 0x02;
pub const KEY: u8 = 0x0D;

/// The names, quarters and long-date separators of a file (§2.11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleData {
    /// Sunday first.
    pub day_names: [String; 7],
    pub day_abbrevs: [String; 7],
    pub month_names: [String; 12],
    pub month_abbrevs: [String; 12],
    pub quarter_names: [String; 4],
    pub quarter_abbrevs: [String; 4],
    /// Before element 1, then after elements 1, 2, 3 and 4.
    pub long_date_seps: [String; 5],
}

/// 7 + 7 + 12 + 12 + 4 + 4 + 5.
const TEXTS: usize = 51;

/// The length-prefixed texts from `at` to the end, if they end the value
/// exactly and are no more than [`TEXTS`].
fn texts(v: &[u8], mut at: usize) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(TEXTS);
    while at < v.len() {
        let n = usize::from(v[at]);
        let s = v.get(at + 1..at + 1 + n)?;
        out.push(decode_text(s).ok()?);
        if out.len() > TEXTS {
            return None;
        }
        at += 1 + n;
    }
    Some(out)
}

fn take<const N: usize>(it: &mut impl Iterator<Item = String>) -> [String; N] {
    std::array::from_fn(|_| it.next().unwrap_or_default())
}

impl LocaleData {
    /// Decodes key `02 0D`; `None` when no 51 texts end it.
    pub fn decode(v: &[u8]) -> Option<Self> {
        // The last start that works: an earlier one can run a header byte
        // into the first name as one text.
        let all = (0..v.len())
            .rev()
            .find_map(|at| texts(v, at).filter(|t| t.len() == TEXTS))?;
        let it = &mut all.into_iter();
        Some(LocaleData {
            day_names: take(it),
            day_abbrevs: take(it),
            month_names: take(it),
            month_abbrevs: take(it),
            quarter_names: take(it),
            quarter_abbrevs: take(it),
            long_date_seps: take(it),
        })
    }

    /// `base` with this file's names, quarters and long-date separators.
    pub fn apply(&self, base: &LocaleElements) -> LocaleElements {
        LocaleElements {
            day_names: self.day_names.clone(),
            day_abbrevs: self.day_abbrevs.clone(),
            month_names: self.month_names.clone(),
            month_abbrevs: self.month_abbrevs.clone(),
            quarter_names: self.quarter_names.clone(),
            quarter_abbrevs: self.quarter_abbrevs.clone(),
            format_seps: self.long_date_seps.clone(),
            ..base.clone()
        }
    }
}

/// Reads key `02 0D` of `file`: `Ok(None)` when absent or not readable.
pub fn read(file: &[u8]) -> Result<Option<LocaleData>, FileError> {
    Ok(lookup(file, &[vec![NODE]], &[KEY])?.and_then(|v| LocaleData::decode(&v)))
}
