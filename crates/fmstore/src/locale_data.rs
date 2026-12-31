//! LAY-03 v1.5–v1.9 §2.11: the file's own locale data, key `0D` of root
//! node `02`: a fixed 29-byte header (v1.8–v1.10: byte 5 the time flags,
//! 2-byte separators from byte 9, byte 24 the date order; byte 4 has no
//! visible role (V54); 🔸 the other bytes not decoded), then 57 texts in a
//! fixed order, the last ending the value: AM, PM, a third text (🔸),
//! the currency symbol, `+`, `-`, the 7 weekdays (Sunday first) and their
//! 7 abbreviations, the 12 months and their 12 abbreviations, the 4
//! quarters and their 4 abbreviations, then the five long-date separators
//! (before element 1, after elements 1–4). Each text is a length byte
//! counting characters, then the text as STO-04 stores it (SCSU XOR
//! `5A`). Bytes 25–28 are the four long-date elements (LOC-D1 R5).

use fmlocale::{DateOrder, LocaleElements};

use crate::stream::FileError;
use crate::text::{decode_text_chars, encode_text};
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
    /// Header byte 5 (v1.9): `08` 12-hour, `20` a leading zero on the
    /// month, `40` on the day; 🔸 `01`, `02`, `10` no visible effect.
    pub time_flags: u8,
    /// Header bytes 9–22, 2-byte characters (v1.8).
    pub list_sep: char,
    pub quote_lead: char,
    pub quote_trail: char,
    pub thousands_sep: char,
    pub decimal_sep: char,
    pub date_sep: char,
    pub time_sep: char,
    /// Header byte 24.
    pub date_order: DateOrderByte,
    /// Header bytes 25–28: the long date's elements ([`ELEMENTS`]).
    pub long_date_elements: [u8; 4],
}

/// The long-date elements by their code (LOC-D1 R5, R8), as
/// [`LocaleElements::format_order`] names them; 0 is none.
// ponytail: the quarters and Japanese forms (9 to 17) are in hand-made
// files only: `?` shows nothing but its separator.
const ELEMENTS: [&str; 9] = ["", "D#", "D-$", "D$", "M#", "M-$", "M$", "YY#", "YYYY#"];
/// Weekday, day, month, year: the French order.
const FRENCH: [u8; 4] = [3, 1, 6, 8];

/// Header byte 24, the date order (v1.8, v1.10 V55). A writer uses only
/// 0, 1 or 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateOrderByte {
    /// 0, 3 and 4: M-D-Y; 1: D-M-Y; 2: Y-M-D.
    Order(DateOrder),
    /// 5: FileMaker refuses to open the file (« … a été créé par la
    /// version 1.0 de FileMaker et ne peut pas être ouvert par cette
    /// version »).
    Refused,
    /// 6 to 255 (v1.11, V61): the file opens, but dates are written
    /// empty (a timestamp shows only its time) and date text does not
    /// parse.
    NoDates,
}

impl DateOrderByte {
    pub fn decode(b: u8) -> Self {
        match b {
            0 | 3 | 4 => Self::Order(DateOrder::Mdy),
            1 => Self::Order(DateOrder::Dmy),
            2 => Self::Order(DateOrder::Ymd),
            5 => Self::Refused,
            _ => Self::NoDates,
        }
    }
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
    /// The 57 texts of key `02 0D`; `None` when they do not end it exactly.
    fn texts(v: &[u8]) -> Option<Vec<String>> {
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
        (at == v.len()).then_some(all)
    }

    /// Decodes key `02 0D`; `None` when its texts are not readable.
    pub fn decode(v: &[u8]) -> Option<Self> {
        let all = Self::texts(v)?;
        let ch = |i: usize| char::from_u32(u32::from(u16::from_be_bytes([v[i], v[i + 1]])));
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
            time_flags: v[5],
            list_sep: ch(9)?,
            quote_lead: ch(11)?,
            quote_trail: ch(13)?,
            thousands_sep: ch(15)?,
            decimal_sep: ch(17)?,
            date_sep: ch(19)?,
            time_sep: ch(21)?,
            date_order: DateOrderByte::decode(v[24]),
            long_date_elements: [v[25], v[26], v[27], v[28]],
        })
    }

    /// What a file made on a computer of formats `el` holds of them.
    pub fn of(el: &LocaleElements) -> Self {
        let flag = |on: bool, bit: u8| if on { bit } else { 0 };
        let ch = |s: &str| s.chars().next().unwrap_or('\0');
        LocaleData {
            am: el.am.clone(),
            pm: el.pm.clone(),
            currency_symbol: el.currency_symbol.clone(),
            day_names: el.day_names.clone(),
            day_abbrevs: el.day_abbrevs.clone(),
            month_names: el.month_names.clone(),
            month_abbrevs: el.month_abbrevs.clone(),
            quarter_names: el.quarter_names.clone(),
            quarter_abbrevs: el.quarter_abbrevs.clone(),
            long_date_seps: el.format_seps.clone(),
            time_flags: flag(el.twelve_hour, 0x08)
                | flag(el.pad_month, 0x20)
                | flag(el.pad_day, 0x40),
            list_sep: el.list_sep,
            quote_lead: ch(&el.smart_quote_lead),
            quote_trail: ch(&el.smart_quote_trail),
            thousands_sep: ch(&el.thousands_sep),
            decimal_sep: el.decimal_sep,
            date_sep: el.date_sep,
            time_sep: el.time_sep,
            date_order: if el.no_dates {
                DateOrderByte::NoDates
            } else {
                DateOrderByte::Order(el.date_order)
            },
            long_date_elements: el.format_order.map(|e| {
                let code = ELEMENTS.iter().position(|x| *x == e);
                code.and_then(|c| u8::try_from(c).ok()).unwrap_or(0xFF)
            }),
        }
    }

    /// Key `02 0D` of a file of language `language` (`LocaleID.IDNum`)
    /// holding these formats. The bytes §2.11 leaves undecoded (4, 6–8, 23,
    /// the other bits of byte 5, the third text and the signs) are
    /// those of `base`, a file's own value. `None` when `base` is not one.
    pub fn encode(&self, language: u32, base: &[u8]) -> Option<Vec<u8>> {
        const FORMS: u8 = 0x08 | 0x20 | 0x40;
        let mut texts = Self::texts(base)?;
        let mut v = base.get(..HEADER)?.to_vec();
        v[..4].copy_from_slice(&language.to_be_bytes());
        v[5] = v[5] & !FORMS | self.time_flags & FORMS;
        let chars = [
            self.list_sep,
            self.quote_lead,
            self.quote_trail,
            self.thousands_sep,
            self.decimal_sep,
            self.date_sep,
            self.time_sep,
        ];
        for (at, c) in (9..).step_by(2).zip(chars) {
            // No thousands separator: how a file says so is not known, it
            // keeps `base`'s.
            if c == '\0' {
                continue;
            }
            let unit = u16::try_from(u32::from(c)).ok()?;
            v[at..at + 2].copy_from_slice(&unit.to_be_bytes());
        }
        v[24] = match self.date_order {
            DateOrderByte::Order(DateOrder::Mdy) => 0,
            DateOrderByte::Order(DateOrder::Dmy) => 1,
            DateOrderByte::Order(DateOrder::Ymd) => 2,
            _ => return None,
        };
        v[25..29].copy_from_slice(&self.long_date_elements);
        let names = (self.day_names.iter())
            .chain(&self.day_abbrevs)
            .chain(&self.month_names)
            .chain(&self.month_abbrevs)
            .chain(&self.quarter_names)
            .chain(&self.quarter_abbrevs)
            .chain(&self.long_date_seps);
        let own = [(0, &self.am), (1, &self.pm), (3, &self.currency_symbol)];
        for (i, t) in own.into_iter().chain((6..).zip(names)) {
            texts[i].clone_from(t);
        }
        for t in &texts {
            v.push(u8::try_from(t.chars().count()).ok()?);
            v.extend(encode_text(t));
        }
        Some(v)
    }

    /// `base` with this file's AM/PM texts, currency symbol, names,
    /// quarters, long-date elements and separators, and the header's 12-hour form,
    /// leading zeros, separators and date order (v1.8–v1.10): the form a
    /// value is produced in. An « as entered » value keeps its own form
    /// in the record's stored text (v1.10 V56), not this one.
    pub fn apply(&self, base: &LocaleElements) -> LocaleElements {
        // BaseCraft up to 0.1.5 wrote the French order in every new file,
        // with the language's own separators.
        let french = self.long_date_elements == FRENCH && self.long_date_seps == base.format_seps;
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
            format_order: match french {
                true => base.format_order,
                false => (self.long_date_elements)
                    .map(|c| ELEMENTS.get(usize::from(c)).copied().unwrap_or("?")),
            },
            twelve_hour: self.time_flags & 0x08 != 0,
            pad_month: self.time_flags & 0x20 != 0,
            pad_day: self.time_flags & 0x40 != 0,
            list_sep: self.list_sep,
            smart_quote_lead: self.quote_lead.into(),
            smart_quote_trail: self.quote_trail.into(),
            thousands_sep: self.thousands_sep.into(),
            decimal_sep: self.decimal_sep,
            date_sep: self.date_sep,
            time_sep: self.time_sep,
            // No order for « dates written empty » (6–255): the preset's;
            // the engine writes no date (v1.11 §2.11.1).
            date_order: match self.date_order {
                DateOrderByte::Order(o) => o,
                _ => base.date_order,
            },
            no_dates: self.date_order == DateOrderByte::NoDates,
            ..base.clone()
        }
    }
}

/// Reads key `02 0D` of `file`: `Ok(None)` when absent or not readable.
pub fn read(file: &[u8]) -> Result<Option<LocaleData>, FileError> {
    Ok(lookup(file, &[vec![NODE]], &[KEY])?.and_then(|v| LocaleData::decode(&v)))
}

/// The formats a file of locale data `own` reads its values in: English
/// (US) for one that has values and no data, as the engine reads it (the
/// records are written after the data).
pub(crate) fn elements(own: Option<LocaleData>) -> &'static LocaleElements {
    let us = fmlocale::en_us();
    own.and_then(|d| keep(d.apply(us))).unwrap_or(us)
}

/// [`elements`] of the file whose items are `m`.
pub(crate) fn elements_of(m: &crate::tables::Items) -> &'static LocaleElements {
    let own = crate::tables::get(m, vec![vec![NODE], vec![KEY]]);
    elements(own.and_then(|v| LocaleData::decode(v)))
}

/// `el` for the process's life, one copy per distinct locale.
pub fn keep(el: LocaleElements) -> Option<&'static LocaleElements> {
    use std::sync::Mutex;
    // ponytail: one copy per distinct locale, kept for the process.
    static SEEN: Mutex<Vec<&'static LocaleElements>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().ok()?;
    if let Some(&e) = seen.iter().find(|e| ***e == el) {
        return Some(e);
    }
    let e: &'static LocaleElements = Box::leak(Box::new(el));
    seen.push(e);
    Some(e)
}
