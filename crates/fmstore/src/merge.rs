//! LAY-09 v1.0: merge fields, merge variables and symbols in a text
//! object's text (`05/<object>/01`, XOR-5A).
//!
//! What is stored is not what layout mode shows:
//! - `<<C::n>>` is `<<` U+0001 U+0002 U+000E `0003D000020107>>` (v1.2
//!   §2.4): a prefix, then 5 bytes for the occurrence (`00` + its
//!   [`id_value`], `03 D00002`), then 2 for the field (`01 07`), in
//!   upper-case hex ([`encode_ref`], [`decode_ref`]). The prefix's second
//!   character is U+0001 for a field written without its occurrence
//!   (`<<t>>`, [`MERGE_OWN`]), U+0002 with it ([`MERGE_QUALIFIED`]). Both
//!   prefixes and the bare hex are read; the prefix is always written;
//! - symbols are numbers: `{{1015}}` page, `{{1020}}` record, `{{1002}}`
//!   date, `{{1029}}` time ([`SYMBOLS`], French names);
//! - everything else (`<<$$v>>`, an unknown `<<v>>`, `{{PageNumber}}`) is
//!   kept as typed.
//!
//! [`scan`] finds the `<<…>>` / `{{…}}` placeholders; [`to_stored`] and
//! [`to_display`] convert between the two forms over the file's names.
//! Choices (🔸): names match without case; an unqualified `<<field>>`
//! is a field of the layout's occurrence (`own`); a field id above 127
//! (3-byte key) is written unpadded (16 digits) after the same prefix;
//! `{{NomUtilisateur}}`'s number is unknown, so it stays as typed.

use crate::fields::read_fields;
use crate::occurrences::read_occurrences;
use crate::scripts::FieldRef;
use crate::tables::{id_value, parse_id_value};

/// LAY-09 §2.3: the known symbols, number and French name.
pub const SYMBOLS: [(u32, &str); 4] = [
    (SYM_DATE, "DateActuelle"),
    (SYM_PAGE, "NuméroPage"),
    (SYM_RECORD, "NuméroEnreg"),
    (SYM_TIME, "HeureActuelle"),
];
pub const SYM_DATE: u32 = 1002;
pub const SYM_PAGE: u32 = 1015;
pub const SYM_RECORD: u32 = 1020;
pub const SYM_TIME: u32 = 1029;

/// `text` with each `<<inner>>` (`open` = `'<'`) or `{{inner}}` (`'{'`)
/// replaced by `f(open, inner)`; `None` keeps it as it is.
pub fn scan(text: &str, mut f: impl FnMut(char, &str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(['<', '{']) {
        let open = if rest[i..].starts_with("<<") {
            Some(('<', ">>"))
        } else if rest[i..].starts_with("{{") {
            Some(('{', "}}"))
        } else {
            None
        };
        let hit = open.and_then(|(c, close)| {
            let inner = &rest[i + 2..];
            let end = inner.find(close)?;
            Some((f(c, &inner[..end])?, i + 2 + end + 2))
        });
        out.push_str(&rest[..i]);
        match hit {
            Some((v, next)) => {
                out.push_str(&v);
                rest = &rest[next..];
            }
            None => {
                out.push_str(&rest[i..i + 1]);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The stored hex of a merge field (`0003D000020107`).
pub fn encode_ref(r: FieldRef) -> Option<String> {
    let pad = |v: Vec<u8>, n: usize| [vec![0; n.saturating_sub(v.len())], v].concat();
    let b = [pad(id_value(r.occurrence)?, 5), pad(id_value(r.field)?, 2)].concat();
    Some(b.iter().map(|b| format!("{b:02X}")).collect())
}

/// LAY-09 v1.2 §2.4: the prefix of a merge field written without its
/// occurrence name (`<<t>>`).
pub const MERGE_OWN: &str = "\u{1}\u{1}\u{e}";
/// The prefix of a merge field written with it (`<<fnd::t>>`).
pub const MERGE_QUALIFIED: &str = "\u{1}\u{2}\u{e}";

/// The stored inside of `<<…>>` for field `r`: the prefix (`qualified`:
/// written with its occurrence name) and the hex.
pub fn encode_merge(r: FieldRef, qualified: bool) -> Option<String> {
    let prefix = if qualified {
        MERGE_QUALIFIED
    } else {
        MERGE_OWN
    };
    Some(format!("{prefix}{}", encode_ref(r)?))
}

/// The field of a stored merge field's hex, after [`MERGE_OWN`],
/// [`MERGE_QUALIFIED`] or bare; `None` when it is not one.
pub fn decode_ref(s: &str) -> Option<FieldRef> {
    let s = [MERGE_OWN, MERGE_QUALIFIED]
        .iter()
        .find_map(|p| s.strip_prefix(p))
        .unwrap_or(s);
    if s.len() < 14 || !s.len().is_multiple_of(2) || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let b: Vec<u8> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect::<Option<_>>()?;
    let id = |b: &[u8]| parse_id_value(&b[b.iter().position(|&x| x != 0)?..]);
    Some(FieldRef {
        occurrence: id(&b[..5])?,
        field: id(&b[5..])?,
    })
}

/// A symbol's number from its French name.
pub fn symbol_number(name: &str) -> Option<u32> {
    SYMBOLS.iter().find(|s| s.1 == name).map(|s| s.0)
}

/// A symbol's French name from its number.
pub fn symbol_name(n: u32) -> Option<&'static str> {
    SYMBOLS.iter().find(|s| s.0 == n).map(|s| s.1)
}

/// Display form → stored form; `field` resolves `<<occurrence::field>>`
/// (`Some(occurrence)`) and `<<field>>` (`None`).
pub fn to_stored_with(
    display: &str,
    field: impl Fn(Option<&str>, &str) -> Option<FieldRef>,
) -> String {
    scan(display, |open, inner| match open {
        '<' => {
            let (o, f) = match inner.split_once("::") {
                Some((o, f)) => (Some(o), f),
                None => (None, inner),
            };
            Some(format!("<<{}>>", encode_merge(field(o, f)?, o.is_some())?))
        }
        _ => Some(format!("{{{{{}}}}}", symbol_number(inner)?)),
    })
}

/// Stored form → display form; `name` gives `(occurrence, field)`. A
/// field stored after [`MERGE_OWN`] shows without its occurrence.
pub fn to_display_with(
    stored: &str,
    name: impl Fn(FieldRef) -> Option<(String, String)>,
) -> String {
    scan(stored, |open, inner| match open {
        '<' => {
            let (o, f) = name(decode_ref(inner)?)?;
            Some(if inner.starts_with(MERGE_OWN) {
                format!("<<{f}>>")
            } else {
                format!("<<{o}::{f}>>")
            })
        }
        _ => Some(format!("{{{{{}}}}}", symbol_name(inner.parse().ok()?)?)),
    })
}

/// An occurrence: (id, name, its fields as (id, name)).
type Named = (u32, String, Vec<(u32, String)>);

/// The occurrences of `file` with their fields.
fn names(file: &[u8]) -> Vec<Named> {
    read_occurrences(file)
        .unwrap_or_default()
        .into_values()
        .map(|o| {
            let fields = o
                .def
                .filter(|d| d.source == 0)
                .and_then(|d| read_fields(file, d.table).ok())
                .map(|c| c.list().iter().map(|f| (f.id, f.name.clone())).collect())
                .unwrap_or_default();
            (o.id, o.name, fields)
        })
        .collect()
}

/// [`to_stored_with`] over `file`'s occurrences and fields; `own` is
/// the layout's occurrence, for `<<field>>`.
pub fn to_stored(file: &[u8], own: Option<u32>, display: &str) -> String {
    let all = names(file);
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    to_stored_with(display, |o, f| {
        let (occ, _, fields) = all.iter().find(|x| match o {
            Some(o) => same(&x.1, o),
            None => Some(x.0) == own,
        })?;
        let (field, _) = fields.iter().find(|x| same(&x.1, f))?;
        Some(FieldRef {
            occurrence: *occ,
            field: *field,
        })
    })
}

/// [`to_display_with`] over `file`'s occurrences and fields.
pub fn to_display(file: &[u8], stored: &str) -> String {
    let all = names(file);
    to_display_with(stored, |r| {
        let (_, o, fields) = all.iter().find(|x| x.0 == r.occurrence)?;
        let (_, f) = fields.iter().find(|x| x.0 == r.field)?;
        Some((o.clone(), f.clone()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs_and_scan() {
        let c = FieldRef {
            occurrence: 1_065_090,
            field: 7,
        };
        assert_eq!(encode_ref(c).as_deref(), Some("0003D000020107"));
        assert_eq!(decode_ref("0003D000020107"), Some(c));
        // v1.1 §2.4, MF01: the prefixed form of the starter solutions.
        let tasks = FieldRef {
            occurrence: parse_id_value(&[3, 0xD0, 0, 4]).unwrap_or(0),
            field: 9,
        };
        assert_eq!(decode_ref("\u{1}\u{1}\u{e}0003D000040109"), Some(tasks));
        // v1.2 §2.4, MF03: U+0002 for a field written with its occurrence;
        // the writer writes the prefix.
        assert_eq!(decode_ref("\u{1}\u{2}\u{e}0003D000040109"), Some(tasks));
        assert_eq!(
            to_stored_with("QD <<n>> <<C::t>>", |_, _| Some(c)),
            "QD <<\u{1}\u{1}\u{e}0003D000020107>> <<\u{1}\u{2}\u{e}0003D000020107>>"
        );
        let shown = to_display_with(
            "<<\u{1}\u{1}\u{e}0003D000020107>> <<\u{1}\u{2}\u{e}0003D000020107>>",
            |_| Some(("C".into(), "n".into())),
        );
        assert_eq!(shown, "<<n>> <<C::n>>");
        assert_eq!(decode_ref("v"), None);
        let s = scan("a<<<x>> {{y}} <<z", |o, i| Some(format!("[{o}{i}]")));
        assert_eq!(s, "a[<<x] [{y] <<z");
    }
}
