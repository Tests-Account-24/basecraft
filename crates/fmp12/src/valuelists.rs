//! Value lists (`[33]`, FORMAT.md §9), read and encoded by
//! `fmstore::valuelists` (SCH-06).

use std::collections::BTreeMap;

use fmstore::valuelists::{CUSTOM, EXTERNAL, FIELD, FieldRef, RESORT_BLOCK, Resort, VlDef};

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
        /// Include only values related from this occurrence; 0 when none was
        /// chosen (SCH-06 v1.5 §2.3.2).
        related_from: Option<u32>,
        /// « Trier de nouveau les valeurs en fonction de »: the REC-03c
        /// language code (SCH-06 §2.2; Unicode 2, Français 0x18).
        resort: Option<u32>,
    },
    /// « Utiliser la liste d'un autre fichier » (SCH-06 §2.2, type `02`):
    /// list `list` of the file of external data source `source`.
    External {
        source: u32,
        list: u32,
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

/// Definition (key 2), encoded by `fmstore` ([`VlDef::encode`]): all
/// three option bits in byte 2 (SCH-06 v1.3).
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
            resort,
        } => VlDef {
            second_options: (related_from.map_or(0, |_| RELATED_ONLY)
                | if *second_only { SECOND_ONLY } else { 0 }
                | if *sort_by_second { SORT_BY_SECOND } else { 0 })
                as u8,
            second: second.map(r).unwrap_or_default(),
            related_from: related_from.filter(|o| *o != 0).map_or(0, occ),
            resort: resort.map(|language| Resort {
                block: RESORT_BLOCK,
                language,
            }),
            ..VlDef::field(r((*to, *field)))
        },
        Source::External { source, list } => VlDef::external(*source, *list),
        _ => VlDef::new(CUSTOM),
    };
    d.encode().unwrap_or_default()
}

/// The [`Source`] of a definition `02` decoded by [`VlDef::parse`], with
/// the custom values (`03`, one per line). The options are read in byte 2
/// only (SCH-06 v1.3). A list of older files may have values and no
/// definition: a custom one (its type is 0).
fn source(raw: &[u8], custom: impl FnOnce() -> String) -> Source {
    let Some(d) = VlDef::parse(raw) else {
        let values = raw.is_empty().then(custom);
        if let Some(v) = values.filter(|v| !v.is_empty()) {
            return Source::Custom(v);
        }
        return Source::Unknown(raw.first().copied().unwrap_or(0));
    };
    let pair = |r: FieldRef| {
        (!r.is_none() && r.occurrence != 0).then(|| (store_id(r.occurrence), store_id(r.field)))
    };
    let second = u16::from(d.second_options);
    let related = second & RELATED_ONLY != 0;
    match d.kind {
        CUSTOM => Source::Custom(custom()),
        FIELD => match pair(d.first) {
            Some((to, field)) => Source::Field {
                to,
                field,
                second: pair(d.second),
                second_only: second & SECOND_ONLY != 0,
                sort_by_second: second & SORT_BY_SECOND != 0,
                related_from: related.then(|| match d.related_from {
                    0 => 0,
                    o => store_id(o),
                }),
                resort: d.resort.map(|r| r.language),
            },
            None => Source::Unknown(FIELD),
        },
        EXTERNAL => Source::External {
            source: d.data_source,
            list: d.external_list,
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
                    resort: None,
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
                    resort: None,
                },
            ),
        ] {
            assert_eq!(source(&hex(h), String::new), src);
            assert_eq!(definition(&src), hex(h));
        }
    }

    /// SCH-06 §2.2: `f1`, `f5`, `f8`, `f9` (re-sort Unicode, Français,
    /// Suédois) and `e1`, `e2` (a list of the file of data source 1).
    #[test]
    fn resort_and_external_vectors() {
        let f1 = [
            "010000",
            "0403d00001",
            "020106",
            "0001",
            "020100",
            "020100",
            "0001",
            "020100",
            "020100",
            "020100",
            "017a",
        ]
        .concat();
        let ext = |list: &str| {
            [
                "020000", "020100", "020100", "0001", "020100", "020100", "0001", "020100",
                "020101", list, "017a",
            ]
            .concat()
        };
        let block = "00000001020100020100000102010002010000010000";
        let t = |resort| Source::Field {
            to: 129,
            field: 6,
            second: None,
            second_only: false,
            sort_by_second: false,
            related_from: None,
            resort,
        };
        let e = |list| Source::External { source: 1, list };
        for (h, src) in [
            (f1.clone(), t(None)),
            (format!("{f1}{block}00000002"), t(Some(2))),
            (format!("{f1}{block}00000018"), t(Some(0x18))),
            (format!("{f1}{block}00000029"), t(Some(0x29))),
            (ext("020101"), e(1)),
            (ext("020102"), e(2)),
        ] {
            assert_eq!(source(&hex(&h), String::new), src, "{h}");
            assert_eq!(definition(&src), hex(&h), "{h}");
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

    /// Values and no definition (a file of an earlier version): a custom
    /// list.
    #[test]
    fn custom_values_without_a_definition() {
        let text = crate::save::encode_text;
        let l = from_keys(1, &[(3, text("ON\rOFF")), (16, text("Switch"))].into());
        assert_eq!(l.source, Source::Custom("ON\rOFF".into()));
        assert_eq!(from_keys(1, &BTreeMap::new()).source, Source::Unknown(0));
    }
}
