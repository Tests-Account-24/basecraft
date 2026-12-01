//! IO-01 v1.0: text export (tab, CSV, merge) and import (tab, CSV).
//!
//! Export ([`export_text`]): one line per record of the found set, in
//! order, each ended by CR LF (the last one too); no header for tab and
//! CSV, a header of the field names (unquoted) for merge. A return inside
//! a value is written VT (0x0B). Tab: no quotes, a TAB becomes a space.
//! CSV and merge: every value in double quotes, `"` doubled. Values use
//! the file's formats ([`display`]) whatever « Formater selon le modèle
//! actif ». Encoded in windows-1252 (the default) or UTF-8 without BOM.
//!
//! Import ([`parse`], [`decode`]): CSV per §2.3 (quoted values, `""`,
//! text after the closing quote appended, unquoted values kept as they
//! are); tab with quotes as data. LF and VT inside a value become ¶
//! (`\r`). The first line is data. The text is stored as it is; typed
//! fields read it with the file's locale (CAL-02, CAL-15).
//!
//! Choices, each 🔸 or silent in the spec:
//! - the merge separator is `;` whatever the locale (only fr-FR seen);
//! - only repetition 1 is exported (repeating fields are out of scope);
//! - numbers and text are written as stored; dates, times and timestamps
//!   as the locale's forms (`15/01/2020`, `08:30:00`, `15/01/2020
//!   08:30:00`), a value that does not read as its type as stored;
//! - a LF in a stored value is written VT like a return;
//! - a character outside windows-1252 is written `?`;
//! - import character set: valid UTF-8 (a BOM dropped) is read as UTF-8,
//!   anything else as windows-1252;
//! - import line ends: CR LF, LF or a lone CR; an empty line is skipped;
//!   inside CSV quotes a CR LF or a CR is one ¶; an unquoted VT is ¶ too;
//!   a quote opens a quoted CSV value only as its first character.

use cal02::Locale;
use fmlocale::{DateOrder, LocaleElements};

use crate::fields::{DataType, read_fields};
use crate::record::read_record;
use crate::records::{RecordError, record_path};
use crate::relations::{Typed, typed};

/// The file type (IO-01 §2.1); import takes tab and CSV.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Tab,
    Csv,
    /// *Mailing* (`.mer`), export only.
    Merge,
}

/// The character set of an export (§2.1), the default Windows (ANSI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Charset {
    #[default]
    Windows,
    Utf8,
}

/// Export Records' options (🔸 typed: their storage is not specified).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOptions {
    pub format: Format,
    pub charset: Charset,
    /// The fields of the current table, in order.
    pub fields: Vec<u32>,
}

/// Import Records' options, « Ajouter » only (🔸 typed, as above).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOptions {
    /// [`Format::Tab`] or [`Format::Csv`].
    pub format: Format,
    /// Source column `i` → a field of the current table, `None` skipped.
    pub mapping: Vec<Option<u32>>,
}

/// The options of one Import / Export Records step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transfer {
    Import(ImportOptions),
    Export(ExportOptions),
}

const VT: char = '\u{0B}';

/// The CAL-02 locale of LOC-01 elements.
pub fn calc_locale(loc: &LocaleElements) -> Locale {
    Locale {
        decimal: loc.decimal_sep,
        month_first: loc.date_order == DateOrder::Mdy,
    }
}

/// A stored value as written to a text file (module notes).
pub fn display(text: &str, ty: DataType, loc: &'static LocaleElements) -> String {
    const DAY: i128 = 86_400_000_000;
    let date = |serial: i64| cal15::text::format_date(serial, None, loc);
    let time = |us: i128| cal15::text::format_time(us, false, loc);
    match (ty, typed(text, ty, &calc_locale(loc))) {
        (DataType::Date, Some(Typed::Int(s))) => i64::try_from(s).map_or(text.into(), date),
        (DataType::Time, Some(Typed::Int(us))) => time(us),
        (DataType::Timestamp, Some(Typed::Int(us))) => {
            let serial = i64::try_from(us.div_euclid(DAY) + 1).unwrap_or(0);
            format!("{} {}", date(serial), time(us.rem_euclid(DAY)))
        }
        _ => text.into(),
    }
}

/// One value in `format`'s quoting, returns as VT.
fn quote(v: &str, format: Format) -> String {
    let v = v.replace(['\r', '\n'], "\u{0B}");
    match format {
        Format::Tab => v.replace('\t', " "),
        Format::Csv | Format::Merge => format!("\"{}\"", v.replace('"', "\"\"")),
    }
}

/// The export file of records `ids` of `table` (module notes).
pub fn export_text(
    file: &[u8],
    table: u32,
    ids: &[u32],
    o: &ExportOptions,
    loc: &'static LocaleElements,
) -> Result<Vec<u8>, RecordError> {
    let fc = read_fields(file, table)?;
    let fields: Vec<(u16, String, DataType)> = o
        .fields
        .iter()
        .map(|id| {
            let f = fc.fields.get(id).ok_or(RecordError::NoField(*id))?;
            let ty = f.definition.and_then(|d| d.data_type());
            let fid = u16::try_from(*id).map_err(|_| RecordError::NoField(*id))?;
            Ok((fid, f.name.clone(), ty.unwrap_or(DataType::Text)))
        })
        .collect::<Result<_, RecordError>>()?;
    let sep = match o.format {
        Format::Tab => "\t",
        Format::Csv => ",",
        Format::Merge => ";",
    };
    let mut out = String::new();
    if o.format == Format::Merge {
        let names: Vec<&str> = fields.iter().map(|f| f.1.as_str()).collect();
        out += &names.join(sep);
        out += "\r\n";
    }
    for &id in ids {
        let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
        let rec = read_record(file, &path)?;
        let line: Vec<String> = fields
            .iter()
            .map(|(fid, _, ty)| {
                let raw = rec.fields.get(fid).and_then(|r| r.get(&1));
                quote(&display(raw.map_or("", String::as_str), *ty, loc), o.format)
            })
            .collect();
        out += &line.join(sep);
        out += "\r\n";
    }
    Ok(encode(&out, o.charset))
}

/// Windows-1252 bytes 80–9F; the five unassigned ones map to C1 controls.
const CP1252: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
];

/// `text` in `cs`; a character outside windows-1252 is `?`.
pub fn encode(text: &str, cs: Charset) -> Vec<u8> {
    match cs {
        Charset::Utf8 => text.as_bytes().to_vec(),
        Charset::Windows => text
            .chars()
            .map(|c| {
                let u = u32::from(c);
                match CP1252.iter().position(|&x| u32::from(x) == u) {
                    Some(i) => 0x80 + i as u8,
                    None if u < 0x80 || (0xA0..0x100).contains(&u) => u as u8,
                    None => b'?',
                }
            })
            .collect(),
    }
}

/// Import bytes as text: UTF-8 when valid (🔸 a BOM dropped), else
/// windows-1252.
pub fn decode(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.strip_prefix('\u{FEFF}').unwrap_or(s).to_string(),
        Err(_) => b
            .iter()
            .map(|&x| match x {
                0x80..=0x9F => {
                    char::from_u32(u32::from(CP1252[usize::from(x - 0x80)])).unwrap_or('?')
                }
                x => char::from(x),
            })
            .collect(),
    }
}

/// The rows of an import file's text (module notes); `format` Merge is
/// read as CSV with `;`.
pub fn parse(text: &str, format: Format) -> Vec<Vec<String>> {
    let sep = match format {
        Format::Tab => '\t',
        Format::Csv => ',',
        Format::Merge => ';',
    };
    let quotes = format != Format::Tab;
    let mut rows = vec![];
    let mut row: Vec<String> = vec![];
    let mut field = String::new();
    let (mut fresh, mut in_q, mut any) = (true, false, false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if in_q {
            match c {
                '"' if it.peek() == Some(&'"') => {
                    it.next();
                    field.push('"');
                }
                '"' => in_q = false,
                '\r' | '\n' | VT => {
                    if c == '\r' && it.peek() == Some(&'\n') {
                        it.next();
                    }
                    field.push('\r');
                }
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' if quotes && fresh => {
                in_q = true;
                any = true;
            }
            c if c == sep => {
                row.push(std::mem::take(&mut field));
                any = true;
                fresh = true;
                continue;
            }
            '\r' | '\n' => {
                if c == '\r' && it.peek() == Some(&'\n') {
                    it.next();
                }
                if any || !field.is_empty() {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                any = false;
                fresh = true;
                continue;
            }
            VT => field.push('\r'),
            c => field.push(c),
        }
        fresh = false;
    }
    if any || !field.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_and_tab_parsing() {
        let r = parse(
            "\"x \"\"y\"\" z\"w, a ,\"m\nn\"\r\nb\x0Bc\n\nlast",
            Format::Csv,
        );
        assert_eq!(
            r,
            vec![
                vec!["x \"y\" zw".to_string(), " a ".into(), "m\rn".into()],
                vec!["b\rc".into()],
                vec!["last".into()],
            ]
        );
        let r = parse("\"q\"\tj1 \"q\"\x0Bz\r\n", Format::Tab);
        assert_eq!(r, vec![vec!["\"q\"".to_string(), "j1 \"q\"\rz".into()]]);
        assert_eq!(encode("é€?", Charset::Windows), vec![0xE9, 0x80, b'?']);
        assert_eq!(encode("中", Charset::Windows), vec![b'?']);
        assert_eq!(decode(&[0xE9, 0x80]), "é€");
        assert_eq!(decode("été".as_bytes()), "été");
    }
}
