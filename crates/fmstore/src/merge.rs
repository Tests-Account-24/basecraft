//! LAY-09 v1.0: merge fields, merge variables and symbols in a text
//! object's text (`05/<object>/01`, XOR-5A).
//!
//! What is stored is not what layout mode shows:
//! - `<<C::n>>` is `<<` U+0001 U+0002 U+000E `0003D000020107>>` (v1.2
//!   §2.4): a prefix, then 5 bytes for the occurrence (`00` + its
//!   [`id_value`], `03 D00002`), then 2 for the field (`01 07`), in
//!   upper-case hex ([`encode_ref`], [`decode_ref`]). The prefix's second
//!   character is U+0001 for a field written without its occurrence
//!   (`<<t>>`), U+0002 with it; the third is the number of hex digits
//!   ([`merge_prefix`], v1.3: U+0010 when a field id above 127 takes two
//!   bytes, `02 80 7F` for field 255). Both prefixes and the bare hex are
//!   read; the prefix is always written;
//! - symbols are numbers: `{{1015}}` page, `{{1020}}` record, `{{1002}}`
//!   date, `{{1029}}` time ([`SYMBOLS`], French names);
//! - everything else (`<<$$v>>`, an unknown `<<v>>`, `{{PageNumber}}`) is
//!   kept as typed.
//!
//! [`scan`] finds the `<<…>>` / `{{…}}` placeholders; [`to_stored`] and
//! [`to_display`] convert between the two forms over the file's names.
//! Choices (🔸): names match without case; an unqualified `<<field>>`
//! is a field of the layout's occurrence (`own`).
//! v1.11 §2.1.3: every symbol is `{{1000 + the Get code}}` (CAL-42b), so
//! `{{NomUtilisateur}}` is `{{1031}}` (`UserName`, `1F`): deduced by the
//! spec, not observed.

use crate::fields::read_fields;
use crate::occurrences::read_occurrences;
use crate::scripts::FieldRef;
use crate::tables::{id_value, parse_id_value};

/// LAY-09 §2.3: the known symbols, number and French name.
pub const SYMBOLS: [(u32, &str); 5] = [
    (SYM_DATE, "DateActuelle"),
    (SYM_PAGE, "NuméroPage"),
    (SYM_RECORD, "NuméroEnreg"),
    (SYM_TIME, "HeureActuelle"),
    (SYM_USER, "NomUtilisateur"),
];
pub const SYM_DATE: u32 = 1002;
pub const SYM_PAGE: u32 = 1015;
pub const SYM_RECORD: u32 = 1020;
pub const SYM_TIME: u32 = 1029;
/// v1.11 §2.1.3: *Symbole du nom*, `UserName` (`1F`) + 1000. Deduced by
/// the spec from the other symbols, not observed.
pub const SYM_USER: u32 = 1031;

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

/// LAY-09 v1.5 §2.5: whether `text` holds a placeholder (`<<…>>` or
/// `{{…}}`, not empty), which sets bit `08` of the text object's 7.1 when
/// written. Merge fields by name count too (🔸 FileMaker writes them by
/// reference; BaseCraft's own name forms stay live).
pub fn has_placeholder(text: &str) -> bool {
    let mut hit = false;
    scan(text, |_, inner| {
        hit |= !inner.is_empty();
        None
    });
    hit
}

/// §2.5: whether a text object's placeholders are replaced when drawn:
/// bit `08` of its 7.1 (`flags`); not stored (an object not read from a
/// file), whether its text holds one ([`has_placeholder`]).
pub fn live(flags: Option<u64>, text: &str) -> bool {
    flags.map_or_else(|| has_placeholder(text), |f| f & 8 != 0)
}

/// §2.5 (P06): text pasted as layout XML with `<TextObj flags="8">`,
/// converted as typed text is: symbol names to numbers, merge fields by
/// name to references ([`to_stored`]); `own` is the layout's occurrence.
pub fn pasted(file: &[u8], own: Option<u32>, flags: u64, text: &str) -> String {
    if flags & 8 != 0 {
        to_stored(file, own, text)
    } else {
        text.to_string()
    }
}

/// The stored hex of a merge field (`0003D000020107`).
pub fn encode_ref(r: FieldRef) -> Option<String> {
    let pad = |v: Vec<u8>, n: usize| [vec![0; n.saturating_sub(v.len())], v].concat();
    let b = [pad(id_value(r.occurrence)?, 5), pad(id_value(r.field)?, 2)].concat();
    Some(b.iter().map(|b| format!("{b:02X}")).collect())
}

/// LAY-09 v1.3 §2.4: the prefix before `digits` hex digits: U+0001,
/// then U+0001 for a field written without its occurrence name (`<<t>>`)
/// or U+0002 with it (`<<fnd::t>>`), then the number of hex digits
/// (U+000E for 14, U+0010 for 16).
pub fn merge_prefix(qualified: bool, digits: usize) -> String {
    let len = char::from_u32(digits as u32).unwrap_or('\u{e}');
    format!("\u{1}{}{len}", if qualified { '\u{2}' } else { '\u{1}' })
}

/// The stored inside of `<<…>>` for field `r`: the prefix (`qualified`:
/// written with its occurrence name) and the hex.
pub fn encode_merge(r: FieldRef, qualified: bool) -> Option<String> {
    let hex = encode_ref(r)?;
    Some(format!("{}{hex}", merge_prefix(qualified, hex.len())))
}

/// The hex of a stored merge field and whether it was written without
/// its occurrence name: after a [`merge_prefix`] whose length character
/// matches, or bare (`false`).
fn strip_prefix(s: &str) -> (&str, bool) {
    let mut c = s.chars();
    match (c.next(), c.next(), c.next()) {
        (Some('\u{1}'), Some(q @ ('\u{1}' | '\u{2}')), Some(n))
            if n as usize == c.as_str().len() =>
        {
            (c.as_str(), q == '\u{1}')
        }
        _ => (s, false),
    }
}

/// The field of a stored merge field's hex, after [`merge_prefix`] or
/// bare; `None` when it is not one.
pub fn decode_ref(s: &str) -> Option<FieldRef> {
    let s = strip_prefix(s).0;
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
/// field stored after U+0001 U+0001 shows without its occurrence.
pub fn to_display_with(
    stored: &str,
    name: impl Fn(FieldRef) -> Option<(String, String)>,
) -> String {
    scan(stored, |open, inner| match open {
        '<' => {
            let (o, f) = name(decode_ref(inner)?)?;
            Some(if strip_prefix(inner).1 {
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
        // v1.3 §2.4, MF06: a two-byte field id takes U+0010 and 16 digits.
        let at = |field| FieldRef {
            occurrence: parse_id_value(&[3, 0xD0, 0, 1]).unwrap_or(0),
            field,
        };
        for (f, hex) in [
            (255, "0003D0000102807F"),
            (256, "0003D00001028080"),
            (259, "0003D00001028083"),
        ] {
            let want = format!("\u{1}\u{2}\u{10}{hex}");
            assert_eq!(encode_merge(at(f), true).as_deref(), Some(want.as_str()));
            assert_eq!(decode_ref(&want), Some(at(f)));
        }
        let id = encode_merge(at(11), true);
        assert_eq!(id.as_deref(), Some("\u{1}\u{2}\u{e}0003D00001010B"));
        // A length character that does not match is not a prefix.
        assert_eq!(decode_ref("\u{1}\u{2}\u{e}0003D0000102807F"), None);
        let s = scan("a<<<x>> {{y}} <<z", |o, i| Some(format!("[{o}{i}]")));
        assert_eq!(s, "a[<<x] [{y] <<z");
        // v1.5 §2.5: the bit, or (not stored) a placeholder in the text.
        assert!(has_placeholder("PA {{1015}}") && has_placeholder("V=<<$$v>>"));
        assert!(!has_placeholder("a < b {x} <<>>"));
        assert!(live(Some(8), "x") && live(Some(10), "x"));
        assert!(!live(Some(0), "PA {{1015}}") && !live(Some(2), "<<t>>"));
        assert!(live(None, "PA {{1015}}") && !live(None, "PA"));
    }
}
