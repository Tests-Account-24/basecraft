//! IO-01 v1.1: text export (tab, CSV, merge) and import (tab, CSV).
//!
//! Storage (§2.6: [`export_records_step`], [`import_records_step`],
//! [`transfer_of`]): the path list in part `0000` key `82`, the options in
//! the step node's keys `84` / `85` / `86` / `87` / `F0` ([`Step::raw`],
//! kept as read, so the 🔸 bytes and flags round-trip). Only the Windows
//! and UTF-8 character set values are read; another one makes the options
//! unreadable (the step gives 5). The stored occurrences are not used: the
//! steps act on the front window's table. The import character set is
//! stored only; the text is still detected ([`decode`]).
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

use std::collections::BTreeMap;

use cal02::Locale;
use fmlocale::{DateOrder, LocaleElements};

use crate::fields::{DataType, read_fields};
use crate::occurrences::SourcePath;
use crate::record::read_record;
use crate::records::{RecordError, record_path};
use crate::relations::{Typed, typed};
use crate::scripts::{
    EXPORT_RECORDS, IMPORT_RECORDS, NEWLINE_OR_FOLDERS, NO_DIALOG, Part, Step, length_prefixed,
};
use crate::tables::parse_id_value;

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

/// Export Records' options, stored in the step node (IO-01 v1.1 §2.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOptions {
    pub format: Format,
    pub charset: Charset,
    /// The occurrence of the exported fields (key `85`).
    pub occurrence: u32,
    /// The fields of the current table, in order.
    pub fields: Vec<u32>,
    /// « Formater selon le modèle actif ».
    pub layout_formats: bool,
}

/// Import Records' options, « Ajouter » only, stored in the step node
/// (§2.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOptions {
    /// [`Format::Tab`] or [`Format::Csv`].
    pub format: Format,
    /// The source character set (stored only: the text is detected, see
    /// [`decode`]).
    pub charset: Charset,
    /// The target occurrence.
    pub occurrence: u32,
    /// Every field of the table in the mapping dialog's order, with
    /// whether it is imported: source column `i` goes to entry `i` when
    /// that entry is imported.
    pub mapping: Vec<(u32, bool)>,
    /// Key `F0`: each field's auto-enter option byte (🔸 `02` for the five
    /// fields made with the table, `00` for the others).
    pub auto_enter: Vec<(u32, u8)>,
}

impl ImportOptions {
    /// An import of `columns` (in source column order) into a table whose
    /// fields are `fields` (id order): the mapped fields first, then the
    /// others not imported; `F0` in id order, `02` for ids 1–5.
    /// ponytail: ids 1–5 are the fields `create_table` makes; a table whose
    /// first fields were deleted would need the real list.
    pub fn new(
        format: Format,
        charset: Charset,
        occurrence: u32,
        columns: &[u32],
        fields: &[u32],
    ) -> Self {
        let others = fields.iter().filter(|f| !columns.contains(f));
        Self {
            format,
            charset,
            occurrence,
            mapping: columns
                .iter()
                .map(|&f| (f, true))
                .chain(others.map(|&f| (f, false)))
                .collect(),
            auto_enter: fields
                .iter()
                .map(|&f| (f, if f <= 5 { 2 } else { 0 }))
                .collect(),
        }
    }
}

/// The options of one Import / Export Records step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transfer {
    Import(ImportOptions),
    Export(ExportOptions),
}

/// Step record flags (§2.6): `8000` and `0002` 🔸 as observed,
/// [`NO_DIALOG`], `0200` « Créer des dossiers » (export); [`HAS_PATH`]
/// when a path is given.
const EXPORT_FLAGS: u16 = 0x8000 | NEWLINE_OR_FOLDERS | NO_DIALOG;
const IMPORT_FLAGS: u16 = 0x8000 | NO_DIALOG | 0x0002;
pub const HAS_PATH: u16 = 0x0020;
/// Key `87` in every test (🔸).
const K87: [u8; 8] = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01, 0x53];
/// The 10 bytes after each exported field (🔸 constant in the tests).
const FIELD_TAIL: [u8; 10] = [0x00, 0x01, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x00, 0x01];

fn format_code(f: Format) -> Vec<u8> {
    let code = match f {
        Format::Tab => b"TABS",
        Format::Csv => b"COMS",
        Format::Merge => b"MRGE",
    };
    [&code[..], &[0, 1]].concat()
}

fn format_of(v: &[u8]) -> Option<Format> {
    match v.get(..4)? {
        b"TABS" => Some(Format::Tab),
        b"COMS" => Some(Format::Csv),
        b"MRGE" => Some(Format::Merge),
        _ => None,
    }
}

fn path_step(code: u16, flags: u16, paths: Vec<SourcePath>) -> Step {
    let mut s = Step {
        code,
        enabled: true,
        param: u16::from(code == IMPORT_RECORDS),
        param2: 0x0200,
        flags,
        ..Step::default()
    };
    if !paths.is_empty() {
        s.flags |= HAS_PATH;
        let part = Part {
            paths: Some(paths),
            ..Part::default()
        };
        s.parts.insert(0, part);
    }
    s
}

/// Reads a [`length_prefixed`] identifier at the start of `r`.
fn take_lp(r: &mut &[u8]) -> Option<u32> {
    let n = usize::from(*r.first()?);
    parse_id_value(take(r, n + 1)?.get(1..)?)
}

fn take<'a>(r: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (v, rest) = r.split_at_checked(n)?;
    *r = rest;
    Some(v)
}

fn take_u16(r: &mut &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes(take(r, 2)?.try_into().ok()?))
}

fn count(n: usize) -> Option<[u8; 2]> {
    Some(u16::try_from(n).ok()?.to_be_bytes())
}

/// Export Records [`paths`; `o`], without dialog, « Créer des dossiers »
/// on, as the tests stored it. `None` when an id does not fit.
pub fn export_records_step(paths: Vec<SourcePath>, o: &ExportOptions) -> Option<Step> {
    let mut k85 = count(o.fields.len())?.to_vec();
    for &f in &o.fields {
        k85.extend(length_prefixed(o.occurrence)?);
        k85.extend(length_prefixed(f)?);
        k85.extend(FIELD_TAIL);
    }
    let cs = match o.charset {
        Charset::Windows => 0,
        Charset::Utf8 => 4,
    };
    k85.extend([0, 0, u8::from(o.layout_formats), cs, 1]);
    let mut s = path_step(EXPORT_RECORDS, EXPORT_FLAGS, paths);
    s.raw = BTreeMap::from([
        (0x85, k85),
        (0x86, format_code(o.format)),
        (0x87, K87.to_vec()),
    ]);
    Some(s)
}

/// Import Records [`paths`; `o`], without dialog, as the tests stored it.
pub fn import_records_step(paths: Vec<SourcePath>, o: &ImportOptions) -> Option<Step> {
    let cs = match o.charset {
        Charset::Windows => 0,
        Charset::Utf8 => 5,
    };
    let mut k84 = length_prefixed(o.occurrence)?;
    k84.extend([0, 2, cs]);
    k84.extend(count(o.mapping.len())?);
    for &(f, on) in &o.mapping {
        k84.extend(length_prefixed(f)?);
        k84.push(u8::from(!on));
    }
    let mut f0 = vec![0];
    f0.extend(count(o.auto_enter.len())?);
    for &(f, b) in &o.auto_enter {
        f0.extend(length_prefixed(f)?);
        f0.push(b);
    }
    let mut s = path_step(IMPORT_RECORDS, IMPORT_FLAGS, paths);
    s.raw = BTreeMap::from([
        (0x84, k84),
        (0x86, format_code(o.format)),
        (0x87, K87.to_vec()),
        (0xF0, f0),
    ]);
    Some(s)
}

/// The options stored in an Import / Export Records step; `None` for
/// another step, a missing key, or a form not read (🔸 a character set
/// other than Windows and UTF-8).
pub fn transfer_of(s: &Step) -> Option<Transfer> {
    let format = format_of(s.raw.get(&0x86)?)?;
    match s.code {
        EXPORT_RECORDS => {
            let mut r = s.raw.get(&0x85)?.as_slice();
            let mut fields = vec![];
            let mut occurrence = 0;
            for _ in 0..take_u16(&mut r)? {
                occurrence = take_lp(&mut r)?;
                fields.push(take_lp(&mut r)?);
                take(&mut r, FIELD_TAIL.len())?;
            }
            let [_, _, layout, cs, _] = <[u8; 5]>::try_from(r).ok()?;
            let charset = match cs {
                0 => Charset::Windows,
                4 => Charset::Utf8,
                _ => return None,
            };
            Some(Transfer::Export(ExportOptions {
                format,
                charset,
                occurrence,
                fields,
                layout_formats: layout != 0,
            }))
        }
        IMPORT_RECORDS => {
            let mut r = s.raw.get(&0x84)?.as_slice();
            let occurrence = take_lp(&mut r)?;
            let charset = match take(&mut r, 3)?[2] {
                0 => Charset::Windows,
                5 => Charset::Utf8,
                _ => return None,
            };
            let mut mapping = vec![];
            for _ in 0..take_u16(&mut r)? {
                let f = take_lp(&mut r)?;
                mapping.push((f, take(&mut r, 1)?[0] == 0));
            }
            let mut auto_enter = vec![];
            if let Some(mut r) = s.raw.get(&0xF0).map(Vec::as_slice) {
                take(&mut r, 1)?;
                for _ in 0..take_u16(&mut r)? {
                    let f = take_lp(&mut r)?;
                    auto_enter.push((f, take(&mut r, 1)?[0]));
                }
            }
            Some(Transfer::Import(ImportOptions {
                format,
                charset,
                occurrence,
                mapping,
                auto_enter,
            }))
        }
        _ => None,
    }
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
