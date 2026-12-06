//! LAY-03 v1.5–v1.6 §2.11: the file's own locale data, key `0D` of root
//! node `02`: a fixed 29-byte header (🔸 not decoded), then 57 texts in a
//! fixed order, the last ending the value: AM, PM, a third text (🔸),
//! the currency symbol, `+`, `-`, the 7 weekdays (Sunday first) and their
//! 7 abbreviations, the 12 months and their 12 abbreviations, the 4
//! quarters and their 4 abbreviations, then the five long-date separators
//! (before element 1, after elements 1–4). Each text is a length byte
//! counting characters, then the text as STO-04 stores it (SCSU XOR
//! `5A`). The order of the long-date elements is not stored where it was
//! looked for (§2.11 🔸): it stays the language preset's.

use fmlocale::LocaleElements;

use crate::stream::FileError;
use crate::text::decode_text_chars;
use crate::tree::lookup;

/// The root node and key of the value.
pub const NODE: u8 = 0x02;
pub const KEY: u8 = 0x0D;

/// The texts of a file's locale data (§2.11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleData {
    /// AM and PM as stored (empty in the German and French files).
    pub am: String,
    pub pm: String,
    pub currency_symbol: String,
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

/// The fixed header (v1.6).
const HEADER: usize = 29;
/// AM, PM, the third text, the currency symbol, `+`, `-`, then 7 + 7 +
/// 12 + 12 + 4 + 4 + 5.
const TEXTS: usize = 57;

fn take<const N: usize>(it: &mut impl Iterator<Item = String>) -> [String; N] {
    std::array::from_fn(|_| it.next().unwrap_or_default())
}

impl LocaleData {
    /// Decodes key `02 0D`; `None` when its 57 texts do not end it
    /// exactly.
    pub fn decode(v: &[u8]) -> Option<Self> {
        let mut at = HEADER;
        let mut all = Vec::with_capacity(TEXTS);
        for _ in 0..TEXTS {
            let n = usize::from(*v.get(at)?);
            let (s, len) = decode_text_chars(v.get(at + 1..)?, n).ok()?;
            if s.chars().count() != n {
                return None;
            }
            all.push(s);
            at += 1 + len;
        }
        if at != v.len() {
            return None;
        }
        let it = &mut all.into_iter();
        let [am, pm, _, currency_symbol, _, _] = take(it);
        Some(LocaleData {
            am,
            pm,
            currency_symbol,
            day_names: take(it),
            day_abbrevs: take(it),
            month_names: take(it),
            month_abbrevs: take(it),
            quarter_names: take(it),
            quarter_abbrevs: take(it),
            long_date_seps: take(it),
        })
    }

    /// `base` with this file's AM/PM texts, currency symbol, names,
    /// quarters and long-date separators.
    pub fn apply(&self, base: &LocaleElements) -> LocaleElements {
        LocaleElements {
            am: self.am.clone(),
            pm: self.pm.clone(),
            currency_symbol: self.currency_symbol.clone(),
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
