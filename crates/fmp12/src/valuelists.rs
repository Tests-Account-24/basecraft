//! Value lists (`[33]`, FORMAT.md §9), read and encoded by
//! `fmstore::valuelists` (SCH-06).

use std::collections::BTreeMap;

use fmstore::valuelists::{CUSTOM, FIELD, FieldRef, VlDef};

use crate::{Error, File, store_id, text};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Custom values, separated by CR.
    Custom(String),
    /// Values from a field: (table occurrence id, field id).
    Field {
        to: u32,
        field: u32,
        /// Also display values from a second field (occurrence, field).
        second: Option<(u32, u32)>,
        /// Show only the second field's values.
        second_only: bool,
        /// Sort by the second field.
        sort_by_second: bool,
        /// Include only values related from this occurrence.
        related_from: Option<u32>,
    },
    Unknown(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueList {
    pub id: u32,
    pub name: String,
    pub source: Source,
    pub raw: Vec<u8>,
}

/// Option bits of the definition.
pub const RELATED_ONLY: u16 = 0x01;
pub const SECOND_ONLY: u16 = 0x04;
pub const SORT_BY_SECOND: u16 = 0x02;

/// `fmstore`'s id of occurrence `to` (`D0 hi lo` as a key number).
pub(crate) fn occ(to: u32) -> u32 {
    fmstore::tables::parse_key_number(&crate::graph::len_to(to)[2..]).unwrap_or(0)
}

/// Definition (key 2), encoded by `fmstore` ([`VlDef::encode`]): the
/// second field's options in byte 2 (SCH-06 v1.2).
///
/// Kept outside SCH-06 (conflict): the related-values bit `01` goes in
/// byte 2 too, where FileMaker Pro 26 wrote it in
/// `definitions_match_filemaker`; SCH-06 v1.2 keeps it in byte 1 (🔸).
pub fn definition(source: &Source) -> Vec<u8> {
    let r = |(to, f): (u32, u32)| FieldRef::new(occ(to), f);
    let d = match source {
        Source::Field {
            to,
            field,
            second,
            second_only,
            sort_by_second,
            related_from,
        } => VlDef {
            second_options: (related_from.map_or(0, |_| RELATED_ONLY)
                | if *second_only { SECOND_ONLY } else { 0 }
                | if *sort_by_second { SORT_BY_SECOND } else { 0 })
                as u8,
            second: second.map(r).unwrap_or_default(),
            related_from: related_from.map_or(0, occ),
            ..VlDef::field(r((*to, *field)))
        },
        _ => VlDef::new(CUSTOM),
    };
    d.encode().unwrap_or_default()
}

/// The [`Source`] of a definition `02` decoded by [`VlDef::parse`], with
/// the custom values (`03`, one per line). The second field's options are
/// read in byte 2 only (SCH-06 v1.2); the related-values bit in byte 1
/// (SCH-06) or byte 2 (kept, see [`definition`]).
fn source(raw: &[u8], custom: impl FnOnce() -> String) -> Source {
    let Some(d) = VlDef::parse(raw) else {
        return Source::Unknown(raw.first().copied().unwrap_or(0));
    };
    let pair = |r: FieldRef| {
        (!r.is_none() && r.occurrence != 0).then(|| (store_id(r.occurrence), store_id(r.field)))
    };
    let second = u16::from(d.second_options);
    let related = u16::from(d.options | d.second_options) & RELATED_ONLY != 0;
    match d.kind {
        CUSTOM => Source::Custom(custom()),
        FIELD => match pair(d.first) {
            Some((to, field)) => Source::Field {
                to,
                field,
                second: pair(d.second),
                second_only: second & SECOND_ONLY != 0,
                sort_by_second: second & SORT_BY_SECOND != 0,
                related_from: (related && d.related_from != 0).then(|| store_id(d.related_from)),
            },
            None => Source::Unknown(FIELD),
        },
        n => Source::Unknown(n),
    }
}

/// A value list from the keys of its node `[33].[5].[V]`.
pub fn from_keys(id: u32, kv: &BTreeMap<u32, Vec<u8>>) -> ValueList {
    let raw = kv.get(&2).cloned().unwrap_or_default();
    ValueList {
        id,
        name: kv.get(&16).map(|t| text(t)).unwrap_or_default(),
        source: source(&raw, || kv.get(&3).map(|t| text(t)).unwrap_or_default()),
        raw,
    }
}

/// The file's value lists, read by `fmstore` from the catalog `[33]`.
pub fn value_lists(file: &File) -> Result<Vec<ValueList>, Error> {
    let lists = fmstore::valuelists::read_value_lists(file.bytes())?;
    Ok(lists
        .into_values()
        .map(|l| {
            let raw = l.def.as_ref().and_then(VlDef::encode).unwrap_or_default();
            ValueList {
                id: store_id(l.id),
                name: l.name,
                source: source(&raw, || l.values.join("\r")),
                raw,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn definitions_match_filemaker() {
        // Written by FileMaker Pro 26.
        for (h, src) in [
            (
                "00000002010002010000010201000201000001020100020100020100017a",
                Source::Custom(String::new()),
            ),
            (
                "0100060403d0000102010600010403d000010201070001020100020100020100017a",
                Source::Field {
                    to: 129,
                    field: 6,
                    second: Some((129, 7)),
                    second_only: true,
                    sort_by_second: true,
                    related_from: None,
                },
            ),
            (
                "0100010403d00002020101000102010002010000010403d00001020100020100017a",
                Source::Field {
                    to: 130,
                    field: 1,
                    second: None,
                    second_only: false,
                    sort_by_second: false,
                    related_from: Some(129),
                },
            ),
        ] {
            assert_eq!(source(&hex(h), String::new), src);
            assert_eq!(definition(&src), hex(h));
        }
    }

    /// SCH-06 v1.2 V31: the second field's options in byte 1 are not
    /// read (`01 06 00`, `01 02 00` read as no option); byte 2 is.
    #[test]
    fn second_field_options_in_byte_2_only() {
        let rest = "0403d0000102010600010403d000010201070001020100020100020100017a";
        for (head, only, sort) in [
            ("010600", false, false),
            ("010200", false, false),
            ("010006", true, true),
            ("010002", false, true),
        ] {
            let Source::Field {
                second_only,
                sort_by_second,
                ..
            } = source(&hex(&format!("{head}{rest}")), String::new)
            else {
                panic!("{head}");
            };
            assert_eq!((second_only, sort_by_second), (only, sort), "{head}");
        }
    }
}
