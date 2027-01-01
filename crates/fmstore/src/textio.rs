//! IO-01 v1.1: text export (tab, CSV, merge) and import (tab, CSV);
//! IO-03: XML export ([`export_xml`]); IO-02: Excel export (storage
//! here: [`excel_step`], [`excel_options_of`]; the file in
//! [`crate::xlsx`]; v1.1 *Sauvegarder en Excel* [`save_excel_step`], `.xlsx`
//! import [`Format::Xlsx`] / [`XlsxSource`]); IO-04: import from a FileMaker
//! file (the options here, the run in [`crate::runtime`]).
//!
//! IO-02 v1.4 §2.3.1: key `85`'s entries each carry their own occurrence
//! ([`export_order_of`], [`set_export_order`]); a related one gives one
//! row per related record ([`related_rows`]), the same for `.xlsx` and
//! the text formats (the run: `Runtime::export_order_to`). The step XML's
//! `UseFieldNames` is inverted ([`names_row_of_use_field_names`]).
//! [`ExportOptions::occurrence`] stays the last entry's occurrence.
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
//!
//! XML (IO-03, [`export_xml`]): one line, UTF-8 without BOM whatever the
//! step's character set. `PRODUCT` names BaseCraft and its crate version
//! (deliberately not FileMaker's), with [`PRODUCT_BUILD`]. `MODID` is the
//! record's modification count (`FC`, [`mod_count`]). `&`, `'`, `"`, `<`,
//! `>` are entities; CR and TAB stay raw. Key `86` (IO-03 v1.1): `XMLE
//! 00 01`, the grammar `00 01` / `00 02`, `00 00` on export; `XML 00 01
//! 01`, the file name (length + XOR-5A), `00` on import (the import
//! itself: [`crate::xmlimport`], IO-03 v1.2). Choices (🔸):
//! `EMPTYOK` is always `YES`, `MAXREPEAT`
//! 1 (repetition 1 only); a container field is written `TEXT`; in
//! FMPDSORESULT a space in a field name becomes `_`.
//!
//! FileMaker import (IO-04, [`Format::FileMaker`]): key `84` gives the
//! [`Method`], the option bits ([`AUTO_ENTER`], [`BY_NAME`],
//! [`ADD_REMAINING`]) and a [`Map`] per target field; key `86` the source
//! ([`FmSource`]). Target entry `i` takes source field `i` of
//! [`FmSource::fields`]. Choices (🔸): the 4 unknown bytes of key `86` are
//! kept as read ([`FmSource::tag`]); with several match fields, records
//! match when every match field's stored text (repetition 1) is equal,
//! case and type included.

use std::collections::BTreeMap;

use cal02::Locale;
use fmlocale::{DateOrder, LocaleElements};

use crate::fields::{DataType, read_fields};
use crate::occurrences::SourcePath;
use crate::record::read_record;
use crate::records::{RecordError, record_path};
use crate::records::{mod_count, record_ids};
use crate::relations::{Typed, typed_in};
use crate::scripts::{
    Calc, EXPORT_RECORDS, IMPORT_RECORDS, NEWLINE_OR_FOLDERS, NO_DIALOG, Part,
    SAVE_RECORDS_AS_EXCEL, Step, length_prefixed,
};
use crate::tables::parse_id_value;

/// The file type (IO-01 §2.1); import takes tab, CSV and FileMaker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Tab,
    Csv,
    /// *Mailing* (`.mer`), export only.
    Merge,
    /// XML (IO-03); on import FMPXMLRESULT ([`crate::xmlimport`]), the
    /// file named in [`ImportOptions::xml_file`].
    Xml(Grammar),
    /// A FileMaker file (IO-04), import only; key `86` `FMPR`.
    FileMaker,
    /// *Classeur Excel* (IO-02, [`crate::xlsx`]), export only; key `86`
    /// `XLXE`, its options in [`ExcelOptions`].
    Excel,
    /// *Classeur Excel (\*.xlsx)* (IO-02 v1.1 §2.6), import only; key `86`
    /// `XLSX`, its source in [`ImportOptions::xlsx`].
    Xlsx,
    /// *Dossier…* (IO-06, [`crate::folderimport`]), import only; key `86`
    /// `BTCH` (🔸), the folder in the path list.
    Folder(FolderOptions),
}

/// *Options d'importation de dossiers* (IO-06 §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderOptions {
    /// *Inclure les sous-dossiers* (`IncludeEnclosedFolders`).
    pub subfolders: bool,
    /// *Fichiers image et vidéo* (`true`, `PictureAndMovieImport`) or
    /// *Fichiers texte*.
    pub pictures: bool,
    /// *Importer uniquement une référence à chaque fichier*
    /// (`ImportByReference`), checked by default.
    pub by_reference: bool,
}

impl Default for FolderOptions {
    fn default() -> Self {
        Self {
            subfolders: false,
            pictures: true,
            by_reference: true,
        }
    }
}

/// The XML grammar (IO-03 §2.1); the value is its code in key `86`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Grammar {
    /// `FMPXMLRESULT`.
    Result = 1,
    /// `FMPDSORESULT`.
    Dso = 2,
}

/// The import method (IO-04 §2.3, key `84`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Method {
    /// *Ajouter* (`00`).
    #[default]
    Add,
    /// *Remplacer* (`01`).
    Replace,
    /// *Mettre à jour* (`02`).
    Update,
}

/// A target field's mapping state (IO-04 §2.3, key `84`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Map {
    /// `00` *Importer cette rubrique*.
    Import,
    /// `01` *Ne pas importer cette rubrique*.
    Skip,
    /// `02` *Enreg. concordants en fonction de cette rubrique*.
    Match,
}

/// Key `84` option bits: auto-enter on.
pub const AUTO_ENTER: u8 = 0x02;
/// Fields matched by name (*Noms correspondants*).
pub const BY_NAME: u8 = 0x04;
/// *Ajouter données restantes en tant que nouv. enreg.*
pub const ADD_REMAINING: u8 = 0x08;

/// The alert of *Mettre à jour* without a match field (IO-04 §2.1).
pub const NO_MATCH_ALERT: &str =
    "Vous devez indiquer au moins deux rubriques concordantes pour l'option Mettre à jour.";

/// A FileMaker source (key `86` after `FMPR 00 01`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FmSource {
    /// The source occurrence, in the source file.
    pub occurrence: u32,
    /// 🔸 4 bytes after it (`F3DBDA7E` in the test), kept as read.
    pub tag: [u8; 4],
    /// The source field ids, in mapping order.
    pub fields: Vec<u32>,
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

/// Import Records' options, stored in the step node (IO-01 §2.6, IO-04
/// §2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOptions {
    /// [`Format::Tab`], [`Format::Csv`] or [`Format::FileMaker`].
    pub format: Format,
    /// The source character set (stored only: the text is detected, see
    /// [`decode`]).
    pub charset: Charset,
    /// The target occurrence.
    pub occurrence: u32,
    pub method: Method,
    /// Key `84` option bits ([`AUTO_ENTER`], [`BY_NAME`],
    /// [`ADD_REMAINING`]; others kept as read).
    pub options: u8,
    /// Every field of the table in the mapping dialog's order, with its
    /// state: source column (or source field) `i` goes to entry `i`.
    pub mapping: Vec<(u32, Map)>,
    /// Key `F0`: each field's auto-enter switch (IO-01 v1.2 §2.6.1), `02`
    /// its options are performed during the import, `00` they are not.
    pub auto_enter: Vec<(u32, u8)>,
    /// Key `86` of a [`Format::FileMaker`] import.
    pub source: Option<FmSource>,
    /// Key `86` of a [`Format::Xlsx`] import.
    pub xlsx: Option<XlsxSource>,
    /// Key `86` of an XML import ([`Format::Xml`]): the source file name.
    pub xml_file: Option<String>,
}

/// An `.xlsx` source (IO-02 v1.1 §2.6, key `86` after `XLSX`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct XlsxSource {
    /// *Première rangée*: *Noms de rubrique* (`true`) or *Données* (the
    /// dialog's default, source fields `f1`, `f2`…). 🔸 Stored as the first
    /// of the six bytes after `XLSX`: `00` names (the stored test), `01`
    /// data.
    pub names_row: bool,
    /// The sheet name (`Fe1`).
    pub sheet: String,
    /// The file name (`src.xlsx`).
    pub file: String,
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
            method: Method::Add,
            options: AUTO_ENTER,
            mapping: columns
                .iter()
                .map(|&f| (f, Map::Import))
                .chain(others.map(|&f| (f, Map::Skip)))
                .collect(),
            auto_enter: fields
                .iter()
                .map(|&f| (f, if f <= 5 { 2 } else { 0 }))
                .collect(),
            source: None,
            xlsx: None,
            xml_file: None,
        }
    }

    /// The dialog's check on OK (IO-04 §2.1): *Mettre à jour* needs a
    /// match field, else [`NO_MATCH_ALERT`].
    pub fn check(&self) -> Result<(), &'static str> {
        let matched = self.mapping.iter().any(|&(_, m)| m == Map::Match);
        if self.method == Method::Update && !matched {
            return Err(NO_MATCH_ALERT);
        }
        Ok(())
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

/// Key `86` of a FileMaker source, after the 4 unknown bytes (🔸).
const FM_MID: [u8; 8] = [0x00, 0x00, 0x00, 0x02, 0x03, 0x02, 0x80, 0x01];

/// Key `86`'s type code then `00 01`; an XML export then the grammar
/// (`00 01` / `00 02`) and `00 00` (IO-03 v1.1 §2.1).
fn format_code(f: Format) -> Vec<u8> {
    let code = match f {
        Format::Tab => b"TABS",
        Format::Csv => b"COMS",
        Format::Merge => b"MRGE",
        Format::Xml(g) => return [b"XMLE", &[0, 1, 0, g as u8, 0, 0][..]].concat(),
        Format::FileMaker => b"FMPR",
        Format::Excel => b"XLXE",
        Format::Xlsx => b"XLSX",
        // 🔸 IO-06 §2.5: `BTCH` expected, then (ours) `00 01` and one byte
        // per option: reference, pictures, subfolders.
        Format::Folder(o) => {
            let flags = [o.by_reference, o.pictures, o.subfolders].map(u8::from);
            return [&b"BTCH "[..], &flags].concat();
        }
    };
    [&code[..], &[0, 1]].concat()
}

/// The [`Format`] of a key `86`. An XML import (`XML `) reads as
/// [`Grammar::Result`] (🔸 the key holds no grammar).
pub fn format_of(v: &[u8]) -> Option<Format> {
    match v.get(..4)? {
        b"TABS" => Some(Format::Tab),
        b"COMS" => Some(Format::Csv),
        b"MRGE" => Some(Format::Merge),
        b"XMLE" => match v.get(6..8)? {
            [0, 1] => Some(Format::Xml(Grammar::Result)),
            [0, 2] => Some(Format::Xml(Grammar::Dso)),
            _ => None,
        },
        b"XML " => Some(Format::Xml(Grammar::Result)),
        b"FMPR" => Some(Format::FileMaker),
        b"XLXE" => Some(Format::Excel),
        b"BTCH" => Some(Format::Folder(match v.get(6..9)? {
            &[r, p, s] => FolderOptions {
                by_reference: r != 0,
                pictures: p != 0,
                subfolders: s != 0,
            },
            _ => return None,
        })),
        _ => None,
    }
}

/// The [`FolderOptions`] of a folder import's key `86` (IO-06 §2.5);
/// `None` for another source.
pub fn folder_options(k86: &[u8]) -> Option<FolderOptions> {
    match format_of(k86)? {
        Format::Folder(o) => Some(o),
        _ => None,
    }
}

/// Key `86` of an XML import from file `name`, no XSL (IO-03 v1.1 §2.1):
/// `XML `, `00 01`, `01` (🔸 the source kind *Fichier*), the name
/// (length + XOR-5A), `00` (🔸 no XSL).
fn xml_source_code(name: &str) -> Option<Vec<u8>> {
    let mut v = b"XML \x00\x01\x01".to_vec();
    v.extend(xor_text(name)?);
    v.push(0);
    Some(v)
}

pub(crate) fn xml_source_of(mut r: &[u8]) -> Option<String> {
    take(&mut r, 7)?;
    take_xor_text(&mut r)
}

/// Key `87` of an `.xlsx` import (🔸).
const K87_XLSX: [u8; 8] = [0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x01, 0x53];

/// A 1-byte length then the text in XOR-5A (STO-04's text form).
fn xor_text(s: &str) -> Option<Vec<u8>> {
    let t = crate::text::encode_text(s);
    let mut v = vec![u8::try_from(t.len()).ok()?];
    v.extend(t);
    Some(v)
}

fn take_xor_text(r: &mut &[u8]) -> Option<String> {
    let n = usize::from(*take(r, 1)?.first()?);
    crate::text::decode_text(take(r, n)?).ok()
}

/// Key `86` of an `.xlsx` import: `XLSX`, six bytes (the first 🔸 the
/// *Première rangée* choice), the sheet name, the file name.
fn xlsx_source_code(x: &XlsxSource) -> Option<Vec<u8>> {
    let mut v = b"XLSX".to_vec();
    v.extend([u8::from(!x.names_row), 0, 0, 0, 0, 0]);
    v.extend(xor_text(&x.sheet)?);
    v.extend(xor_text(&x.file)?);
    Some(v)
}

/// The sheet an Import Records step's key `86` names, if it is an `.xlsx`
/// import's.
pub fn xlsx_sheet(key: &[u8]) -> Option<String> {
    let source = key.starts_with(b"XLSX").then(|| xlsx_source_of(key))??;
    Some(source.sheet).filter(|s| !s.is_empty())
}

fn xlsx_source_of(mut r: &[u8]) -> Option<XlsxSource> {
    take(&mut r, 4)?;
    let names_row = take(&mut r, 6)?[0] == 0;
    Some(XlsxSource {
        names_row,
        sheet: take_xor_text(&mut r)?,
        file: take_xor_text(&mut r)?,
    })
}

/// Key `86` of a FileMaker import.
fn fm_source_code(s: &FmSource) -> Option<Vec<u8>> {
    let mut v = format_code(Format::FileMaker);
    v.extend(length_prefixed(s.occurrence)?);
    v.extend(s.tag);
    v.extend(FM_MID);
    v.extend(u32::try_from(s.fields.len()).ok()?.to_be_bytes());
    for &f in &s.fields {
        v.extend(length_prefixed(f)?);
    }
    Some(v)
}

/// The FileMaker source of an Import Records step's key `86`, if it is one.
pub fn fm_source(key: &[u8]) -> Option<FmSource> {
    key.starts_with(b"FMPR").then(|| fm_source_of(key))?
}

fn fm_source_of(mut r: &[u8]) -> Option<FmSource> {
    take(&mut r, 6)?;
    let occurrence = take_lp(&mut r)?;
    let tag = take(&mut r, 4)?.try_into().ok()?;
    take(&mut r, FM_MID.len())?;
    let n = u32::from_be_bytes(take(&mut r, 4)?.try_into().ok()?);
    let fields = (0..n).map(|_| take_lp(&mut r)).collect::<Option<_>>()?;
    Some(FmSource {
        occurrence,
        tag,
        fields,
    })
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

/// An export order: (occurrence, field) per entry.
type Order = Vec<(u32, u32)>;

/// Key `85`'s entries (occurrence, field) and what follows them.
pub(crate) fn take_order(mut r: &[u8]) -> Option<(Order, &[u8])> {
    let mut order = vec![];
    for _ in 0..take_u16(&mut r)? {
        let occ = take_lp(&mut r)?;
        order.push((occ, take_lp(&mut r)?));
        take(&mut r, FIELD_TAIL.len())?;
    }
    Some((order, r))
}

/// IO-02 v1.4 §2.3.1: the export order of an Export Records step, each
/// field with its own occurrence (a related field has the related one).
pub fn export_order_of(s: &Step) -> Option<Vec<(u32, u32)>> {
    Some(take_order(s.raw.get(&0x85)?)?.0)
}

/// Rewrites `s`'s export order as `order` (occurrence, field), each entry
/// its 18 bytes with its own occurrence; the options after it are kept.
pub fn set_export_order(s: &mut Step, order: &[(u32, u32)]) -> Option<()> {
    let tail = take_order(s.raw.get(&0x85)?)?.1.to_vec();
    let mut k85 = count(order.len())?.to_vec();
    for &(occ, f) in order {
        k85.extend(length_prefixed(occ)?);
        k85.extend(length_prefixed(f)?);
        k85.extend(FIELD_TAIL);
    }
    k85.extend(tail);
    s.raw.insert(0x85, k85);
    Some(())
}

/// IO-02 v1.4 §2.3.1: the step XML's `UseFieldNames` is inverted:
/// `state="False"` gives the name row (key `03` = `00`).
pub fn names_row_of_use_field_names(state: bool) -> bool {
    !state
}

/// The `UseFieldNames` state written for `names_row` (the inverse).
pub fn use_field_names_of_names_row(names_row: bool) -> bool {
    !names_row
}

/// IO-02 v1.4 §2.3.1: the rows of one record for an export order with
/// related fields. `own` is the record's row (its related columns
/// empty); `related` gives, per related column, its values in related
/// record order. Row 0 is `own` with each column's first related value;
/// each further related record adds a row holding only the related
/// columns. 🔸 several related occurrences: row *i* holds the *i*-th
/// related record of each. `None`: a related column with no record on
/// that row (IO-01 v1.4 §2.2.1, [`write_text`]).
pub fn related_rows(
    own: Vec<String>,
    related: Vec<(usize, Vec<String>)>,
) -> Vec<Vec<Option<String>>> {
    let count = related.iter().map(|r| r.1.len()).max().unwrap_or(0).max(1);
    let mut rows = vec![vec![Some(String::new()); own.len()]; count];
    rows[0] = own.into_iter().map(Some).collect();
    for (k, values) in related {
        let mut values = values.into_iter();
        for row in &mut rows {
            if let Some(c) = row.get_mut(k) {
                *c = values.next();
            }
        }
    }
    rows
}

/// The *Options Excel* dialog (IO-02 §2.1): part `0000` key `03` (`00`
/// names row, `01` none) and key `05` (the sheet), parts `0001`–`0003`
/// key `05` (title, subject, author).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExcelOptions {
    /// « Utiliser noms de rub. en noms de col. pour 1re ligne », on by
    /// default.
    pub names_row: bool,
    pub sheet: Option<Calc>,
    pub title: Option<Calc>,
    pub subject: Option<Calc>,
    pub author: Option<Calc>,
}

impl Default for ExcelOptions {
    fn default() -> Self {
        Self {
            names_row: true,
            sheet: None,
            title: None,
            subject: None,
            author: None,
        }
    }
}

/// Step record bit set when the Excel calculations are present (🔸 seen
/// `C2A0` with the four, `82A0` without).
pub const EXCEL_CALCS: u16 = 0x4000;

/// Export Records to Excel [`paths`; `o`; `x`]: [`export_records_step`]
/// with the *Options Excel* parts. `o.format` should be [`Format::Excel`].
pub fn excel_step(paths: Vec<SourcePath>, o: &ExportOptions, x: &ExcelOptions) -> Option<Step> {
    let mut s = export_records_step(paths, o)?;
    let p0 = s.parts.entry(0).or_default();
    p0.k03 = Some(vec![u8::from(!x.names_row)]);
    p0.calc.clone_from(&x.sheet);
    for (i, c) in [(1, &x.title), (2, &x.subject), (3, &x.author)] {
        if c.is_some() {
            s.parts.entry(i).or_default().calc.clone_from(c);
        }
    }
    if [&x.sheet, &x.title, &x.subject, &x.author]
        .iter()
        .any(|c| c.is_some())
    {
        s.flags |= EXCEL_CALCS;
    }
    Some(s)
}

/// The *Options Excel* stored in `s` (defaults for what is missing).
pub fn excel_options_of(s: &Step) -> ExcelOptions {
    let calc = |i: u16| s.parts.get(&i).and_then(|p| p.calc.clone());
    let k03 = s.parts.get(&0).and_then(|p| p.k03.as_deref());
    ExcelOptions {
        names_row: k03.is_none_or(|v| v.first() != Some(&1)),
        sheet: calc(0),
        title: calc(1),
        subject: calc(2),
        author: calc(3),
    }
}

/// *Sauvegarder en Excel* (IO-02 v1.1 §2.5): part `0000` key `03` (`00`
/// names row, `01` none), key `05` the sheet, key `82` the paths; part
/// `0001` key `03` = `0001` browsed records, `0002` the current record;
/// 🔸 *Titre*, *Objet*, *Auteur* in parts `0002`–`0004` key `05`. 🔸 The
/// step record is Export Records' (flags `82A0`, parameter 0, `0200`).
pub fn save_excel_step(paths: Vec<SourcePath>, current_only: bool, x: &ExcelOptions) -> Step {
    let mut s = path_step(SAVE_RECORDS_AS_EXCEL, EXPORT_FLAGS, paths);
    let p0 = s.parts.entry(0).or_default();
    p0.k03 = Some(vec![u8::from(!x.names_row)]);
    p0.calc.clone_from(&x.sheet);
    s.parts.entry(1).or_default().k03 = Some(vec![0, 1 + u8::from(current_only)]);
    for (i, c) in [(2, &x.title), (3, &x.subject), (4, &x.author)] {
        if c.is_some() {
            s.parts.entry(i).or_default().calc.clone_from(c);
        }
    }
    s
}

/// The options of a *Sauvegarder en Excel* step: (current record only,
/// the Excel options); defaults for what is missing.
pub fn save_excel_of(s: &Step) -> (bool, ExcelOptions) {
    let calc = |i: u16| s.parts.get(&i).and_then(|p| p.calc.clone());
    let k03 = |i: u16| s.parts.get(&i).and_then(|p| p.k03.as_deref());
    let x = ExcelOptions {
        names_row: k03(0).is_none_or(|v| v.first() != Some(&1)),
        sheet: calc(0),
        title: calc(2),
        subject: calc(3),
        author: calc(4),
    };
    (k03(1) == Some(&[0, 2][..]), x)
}

/// Import Records [`paths`; `o`], without dialog, as the tests stored it.
pub fn import_records_step(paths: Vec<SourcePath>, o: &ImportOptions) -> Option<Step> {
    let cs = match o.charset {
        Charset::Windows => 0,
        Charset::Utf8 => 5,
    };
    let method = match o.method {
        Method::Add => 0,
        Method::Replace => 1,
        Method::Update => 2,
    };
    let mut k84 = length_prefixed(o.occurrence)?;
    k84.extend([method, o.options, cs]);
    k84.extend(count(o.mapping.len())?);
    for &(f, m) in &o.mapping {
        k84.extend(length_prefixed(f)?);
        k84.push(m as u8);
    }
    let mut f0 = vec![0];
    f0.extend(count(o.auto_enter.len())?);
    for &(f, b) in &o.auto_enter {
        f0.extend(length_prefixed(f)?);
        f0.push(b);
    }
    let mut s = path_step(IMPORT_RECORDS, IMPORT_FLAGS, paths);
    let (k86, k87) = match (&o.source, o.format) {
        (Some(src), Format::FileMaker) => (fm_source_code(src)?, K87),
        (_, Format::Xlsx) => (
            xlsx_source_code(&o.xlsx.clone().unwrap_or_default())?,
            K87_XLSX,
        ),
        (_, Format::Xml(_)) => (
            xml_source_code(o.xml_file.as_deref().unwrap_or_default())?,
            K87,
        ),
        _ => (format_code(o.format), K87),
    };
    s.raw = BTreeMap::from([(0x84, k84), (0x86, k86), (0x87, k87.to_vec()), (0xF0, f0)]);
    Some(s)
}

/// The options stored in an Import / Export Records step; `None` for
/// another step, a missing key, or a form not read (🔸 a character set
/// other than Windows and UTF-8).
pub fn transfer_of(s: &Step) -> Option<Transfer> {
    let k86 = s.raw.get(&0x86)?;
    let format = match format_of(k86) {
        Some(f) => f,
        None if s.code == IMPORT_RECORDS && k86.starts_with(b"XLSX") => Format::Xlsx,
        None => return None,
    };
    match s.code {
        EXPORT_RECORDS => {
            let (order, r) = take_order(s.raw.get(&0x85)?)?;
            let occurrence = order.last().map_or(0, |e| e.0);
            let fields = order.iter().map(|e| e.1).collect();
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
            let &[method, options, cs] = take(&mut r, 3)? else {
                return None;
            };
            let method = match method {
                0 => Method::Add,
                1 => Method::Replace,
                2 => Method::Update,
                _ => return None,
            };
            let charset = match cs {
                0 => Charset::Windows,
                5 => Charset::Utf8,
                _ => return None,
            };
            let mut mapping = vec![];
            for _ in 0..take_u16(&mut r)? {
                let f = take_lp(&mut r)?;
                let m = match take(&mut r, 1)?[0] {
                    0 => Map::Import,
                    1 => Map::Skip,
                    2 => Map::Match,
                    _ => return None,
                };
                mapping.push((f, m));
            }
            let source = match format {
                Format::FileMaker => Some(fm_source_of(k86)?),
                _ => None,
            };
            let xlsx = match format {
                Format::Xlsx => Some(xlsx_source_of(k86)?),
                _ => None,
            };
            let xml_file = match format {
                Format::Xml(_) => Some(xml_source_of(k86)?),
                _ => None,
            };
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
                method,
                options,
                mapping,
                auto_enter,
                source,
                xlsx,
                xml_file,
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
    match (ty, typed_in(text, ty, loc)) {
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
        Format::Csv | Format::Merge => format!("\"{}\"", v.replace('"', "\"\"")),
        _ => v.replace('\t', " "),
    }
}

/// The id, name and type of each exported field.
pub(crate) fn export_fields(
    file: &[u8],
    table: u32,
    ids: &[u32],
) -> Result<Vec<(u16, String, DataType)>, RecordError> {
    let fc = read_fields(file, table)?;
    ids.iter()
        .map(|id| {
            let f = fc.fields.get(id).ok_or(RecordError::NoField(*id))?;
            let ty = f.definition.and_then(|d| d.data_type());
            let fid = u16::try_from(*id).map_err(|_| RecordError::NoField(*id))?;
            Ok((fid, f.name.clone(), ty.unwrap_or(DataType::Text)))
        })
        .collect()
}

/// IO-03 `PRODUCT BUILD`: BaseCraft's own build date (`MM-DD-YYYY`).
pub const PRODUCT_BUILD: &str = "12-01-2026";

/// What an XML export names besides the records.
#[derive(Debug, Clone, Copy, Default)]
pub struct XmlMeta<'a> {
    /// The file name with its extension (`x3.fmp12`).
    pub database: &'a str,
    /// The current layout's name with « Formater selon le modèle actif »,
    /// else empty.
    pub layout: &'a str,
}

/// `s` with `&`, `'`, `"`, `<`, `>` as entities.
pub fn xml_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o += "&amp;",
            '\'' => o += "&apos;",
            '"' => o += "&quot;",
            '<' => o += "&lt;",
            '>' => o += "&gt;",
            c => o.push(c),
        }
    }
    o
}

/// `DATEFORMAT` and `TIMEFORMAT` for a file of `loc` (IO-03 §2.2: French
/// `D/m/yyyy` and `k:mm:ss `, trailing space included). 🔸 The other
/// orders and the 12-hour form were not observed: written on the same model.
fn xml_formats(loc: &LocaleElements) -> (String, String) {
    use fmlocale::DateOrder as O;
    let (d, t) = (loc.date_sep, loc.time_sep);
    let date = match loc.date_order {
        O::Dmy => format!("D{d}m{d}yyyy"),
        O::Mdy => format!("M{d}d{d}yyyy"),
        O::Ymd => format!("yyyy{d}m{d}d"),
    };
    let time = match loc.twelve_hour {
        true => format!("h{t}mm{t}ss a"),
        false => format!("k{t}mm{t}ss "),
    };
    (xml_escape(&date), xml_escape(&time))
}

/// The start of an FMPDSORESULT document (IO-03 §2.3), escaped texts.
fn dso_start(db: &str, layout: &str) -> String {
    format!(
        "<!-- Cette grammaire n'est plus utilisée et a été remplacée par FMPXMLRESULT. -->\
         <FMPDSORESULT xmlns=\"http://www.filemaker.com/fmpdsoresult\">\
         <ERRORCODE>0</ERRORCODE><DATABASE>{db}</DATABASE><LAYOUT>{layout}</LAYOUT>"
    )
}

/// A field's element name in FMPDSORESULT. 🔸 Only plain names were
/// observed: a space becomes `_`, the `::` of a related field `.`, and what
/// no XML name can hold `_`.
fn dso_tag(name: &str) -> String {
    let ok = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
    let name = name.replace("::", ".");
    let mut tag: String = name.chars().map(|c| if ok(c) { c } else { '_' }).collect();
    if !tag.starts_with(|c: char| c.is_alphabetic() || c == '_') {
        tag.insert(0, '_');
    }
    tag
}

/// The FMPDSORESULT text (IO-03 §2.3) for a caller with its own record
/// model. 🔸 A field of several values has a `DATA` for each.
pub fn write_dsoresult(meta: &XmlMeta<'_>, fields: &[XmlField], rows: &[XmlRow]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>");
    out += &dso_start(&xml_escape(meta.database), &xml_escape(meta.layout));
    let tags: Vec<String> = fields.iter().map(|f| dso_tag(&f.name)).collect();
    for r in rows {
        out += &format!("<ROW MODID=\"{}\" RECORDID=\"{}\">", r.mod_id, r.id);
        for (tag, values) in tags.iter().zip(&r.cols) {
            let text = match values.as_slice() {
                [] => String::new(),
                [one] => xml_escape(one),
                all => (all.iter())
                    .map(|v| format!("<DATA>{}</DATA>", xml_escape(v)))
                    .collect(),
            };
            out += &format!("<{tag}>{text}</{tag}>");
        }
        out += "</ROW>";
    }
    out + "</FMPDSORESULT>"
}

/// The XML export of records `ids` of `table` in grammar `g` (IO-03,
/// module notes): one line, UTF-8 without BOM.
pub fn export_xml(
    file: &[u8],
    table: u32,
    ids: &[u32],
    g: Grammar,
    o: &ExportOptions,
    loc: &'static LocaleElements,
    meta: &XmlMeta<'_>,
) -> Result<Vec<u8>, RecordError> {
    let fields = export_fields(file, table, &o.fields)?;
    let (db, layout) = (xml_escape(meta.database), xml_escape(meta.layout));
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>");
    match g {
        Grammar::Result => {
            let total = record_ids(file, table)?.len();
            let (date, time) = xml_formats(loc);
            out += "<FMPXMLRESULT xmlns=\"http://www.filemaker.com/fmpxmlresult\">";
            out += "<ERRORCODE>0</ERRORCODE>";
            out += &format!(
                "<PRODUCT BUILD=\"{PRODUCT_BUILD}\" NAME=\"BaseCraft\" VERSION=\"{}\"/>",
                env!("CARGO_PKG_VERSION")
            );
            out += &format!(
                "<DATABASE DATEFORMAT=\"{date}\" LAYOUT=\"{layout}\" NAME=\"{db}\" \
                 RECORDS=\"{total}\" TIMEFORMAT=\"{time}\"/><METADATA>"
            );
            for (_, name, ty) in &fields {
                let ty = match ty {
                    DataType::Number => "NUMBER",
                    DataType::Date => "DATE",
                    DataType::Time => "TIME",
                    DataType::Timestamp => "TIMESTAMP",
                    _ => "TEXT",
                };
                out += &format!(
                    "<FIELD EMPTYOK=\"YES\" MAXREPEAT=\"1\" NAME=\"{}\" TYPE=\"{ty}\"/>",
                    xml_escape(name)
                );
            }
            out += &format!("</METADATA><RESULTSET FOUND=\"{}\">", ids.len());
        }
        Grammar::Dso => out += &dso_start(&db, &layout),
    }
    for &id in ids {
        let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
        let rec = read_record(file, &path)?;
        out += &format!("<ROW MODID=\"{}\" RECORDID=\"{id}\">", mod_count(&rec)?);
        for (fid, name, ty) in &fields {
            let raw = rec.fields.get(fid).and_then(|r| r.get(&1));
            let v = xml_escape(&display(raw.map_or("", String::as_str), *ty, loc));
            match g {
                Grammar::Result => out += &format!("<COL><DATA>{v}</DATA></COL>"),
                Grammar::Dso => {
                    let tag = dso_tag(name);
                    out += &format!("<{tag}>{v}</{tag}>");
                }
            }
        }
        out += "</ROW>";
    }
    out += match g {
        Grammar::Result => "</RESULTSET></FMPXMLRESULT>",
        Grammar::Dso => "</FMPDSORESULT>",
    };
    Ok(out.into_bytes())
}

/// The tab, CSV or merge text of rows already written as text (module
/// notes), for a caller with its own record model: `names` is merge's
/// header, each row one value per field. `None` is a related field with no
/// record on the line ([`related_rows`]): in CSV nothing between the
/// commas, where any other value is quoted, empty too (IO-01 v1.4
/// §2.2.1). Not encoded ([`encode`]).
pub fn write_text(names: &[String], rows: &[Vec<Option<String>>], format: Format) -> String {
    let sep = match format {
        Format::Csv => ",",
        Format::Merge => ";",
        _ => "\t",
    };
    let mut out = String::new();
    if format == Format::Merge {
        out += &names.join(sep);
        out += "\r\n";
    }
    for row in rows {
        let value = |v: &Option<String>| match v {
            None if format == Format::Csv => String::new(),
            v => quote(v.as_deref().unwrap_or_default(), format),
        };
        let line: Vec<String> = row.iter().map(value).collect();
        out += &line.join(sep);
        out += "\r\n";
    }
    out
}

/// A field of [`write_xmlresult`]. `empty_ok` and `max_repeat` are what a
/// caller with repeating fields and validation writes; the spec's export
/// gives `true` and 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlField {
    pub name: String,
    pub ty: DataType,
    pub empty_ok: bool,
    pub max_repeat: u32,
}

/// A record of [`write_xmlresult`]: its id, modification count and, per
/// field, its values as text (one `DATA` each; none writes one empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlRow {
    pub id: u32,
    pub mod_id: u32,
    pub cols: Vec<Vec<String>>,
}

/// The FMPXMLRESULT text of [`export_xml`] for a caller with its own
/// record model: `total` is the table's record count, `loc` the formats the
/// values are written in.
pub fn write_xmlresult(
    meta: &XmlMeta<'_>,
    loc: &LocaleElements,
    total: usize,
    fields: &[XmlField],
    rows: &[XmlRow],
) -> String {
    let (db, layout) = (xml_escape(meta.database), xml_escape(meta.layout));
    let (date, time) = xml_formats(loc);
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>");
    out += "<FMPXMLRESULT xmlns=\"http://www.filemaker.com/fmpxmlresult\">";
    out += "<ERRORCODE>0</ERRORCODE>";
    out += &format!(
        "<PRODUCT BUILD=\"{PRODUCT_BUILD}\" NAME=\"BaseCraft\" VERSION=\"{}\"/>",
        env!("CARGO_PKG_VERSION")
    );
    out += &format!(
        "<DATABASE DATEFORMAT=\"{date}\" LAYOUT=\"{layout}\" NAME=\"{db}\" \
         RECORDS=\"{total}\" TIMEFORMAT=\"{time}\"/><METADATA>"
    );
    for f in fields {
        let ty = match f.ty {
            DataType::Number => "NUMBER",
            DataType::Date => "DATE",
            DataType::Time => "TIME",
            DataType::Timestamp => "TIMESTAMP",
            _ => "TEXT",
        };
        out += &format!(
            "<FIELD EMPTYOK=\"{}\" MAXREPEAT=\"{}\" NAME=\"{}\" TYPE=\"{ty}\"/>",
            if f.empty_ok { "YES" } else { "NO" },
            f.max_repeat,
            xml_escape(&f.name)
        );
    }
    out += &format!("</METADATA><RESULTSET FOUND=\"{}\">", rows.len());
    for r in rows {
        out += &format!("<ROW MODID=\"{}\" RECORDID=\"{}\">", r.mod_id, r.id);
        for values in &r.cols {
            out += "<COL>";
            if values.is_empty() {
                out += "<DATA></DATA>";
            }
            for v in values {
                out += &format!("<DATA>{}</DATA>", xml_escape(v));
            }
            out += "</COL>";
        }
        out += "</ROW>";
    }
    out += "</RESULTSET></FMPXMLRESULT>";
    out
}

/// The export file of records `ids` of `table` (module notes); XML goes
/// to [`export_xml`] with an empty [`XmlMeta`], Excel to
/// [`crate::xlsx::export_xlsx`] with the dialog's defaults at the system
/// clock.
pub fn export_text(
    file: &[u8],
    table: u32,
    ids: &[u32],
    o: &ExportOptions,
    loc: &'static LocaleElements,
) -> Result<Vec<u8>, RecordError> {
    if let Format::Xml(g) = o.format {
        return export_xml(file, table, ids, g, o, loc, &XmlMeta::default());
    }
    if o.format == Format::Excel {
        let meta = crate::xlsx::XlsxMeta::default();
        return crate::xlsx::export_xlsx(file, table, ids, o, loc, &meta);
    }
    let fields = export_fields(file, table, &o.fields)?;
    let sep = match o.format {
        Format::Csv => ",",
        Format::Merge => ";",
        _ => "\t",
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
pub(crate) const CP1252: [u16; 32] = [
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
    match format {
        Format::Csv => parse_with(text, ',', true),
        Format::Merge => parse_with(text, ';', true),
        _ => parse_with(text, '\t', false),
    }
}

/// [`parse`] with values separated by `sep`, quoted as CSV's when `quotes`.
pub fn parse_with(text: &str, sep: char, quotes: bool) -> Vec<Vec<String>> {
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
