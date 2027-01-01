//! Import Records from comma-separated text, tab-separated text, custom-
//! separated text, Merge, Excel `.xlsx`, FMPXMLRESULT XML, dBASE DBF,
//! another FileMaker file or a folder of files: map source columns to fields
//! by name or by order, then add records, update matching records, or
//! replace the found set's data.
//!
//! A source value holding group separators (0x1D, as FileMaker exports a
//! repeating field) or several `DATA` elements (FMPXMLRESULT) goes into the
//! target field's repetitions, or into separate records with
//! [`Options::split_repetitions`].

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use fmp12::schema::{DataType, FieldKind, Locale};
use fmstore::runtime::FileSystem;
use fmstore::textio::FolderOptions;
pub use xslt::xslt;

use crate::charset::{self, Charset};
use crate::export::{Format, GROUP_SEPARATOR};
use crate::external::converted;
use crate::{Database, Enter, Rule, rep_key, repetitions, stored_text};

/// Parses a UTF-8 source file into rows of cells (see [`read_rows_in`]).
pub fn read_rows(format: Format, bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    read_rows_in(format, bytes, Charset::Utf8, None)
}

/// Parses a source file in `charset` (a byte order mark overrides it) into
/// rows of cells. A vertical tab inside a value becomes a return again.
/// `delimiter`: custom-separated text, values separated by that character
/// (quoted values as in CSV). XML (FMPXMLRESULT) and DBF sources start with
/// a row of their field names; a repeating value's repetitions are joined
/// with the group separator.
pub fn read_rows_in(
    format: Format,
    bytes: &[u8],
    cs: Charset,
    delimiter: Option<char>,
) -> Result<Vec<Vec<String>>, String> {
    let text = || charset::decode(bytes, cs);
    match (format, delimiter) {
        (Format::Csv | Format::Merge | Format::Tab, Some(d)) => {
            // IO-01 §2.3: quotes are data in tab-separated text.
            let quotes = (format, d) != (Format::Tab, '\t');
            Ok(fmstore::textio::parse_with(&text(), d, quotes))
        }
        (Format::Csv, None) => Ok(fmstore::textio::parse(
            &text(),
            fmstore::textio::Format::Csv,
        )),
        (Format::Merge, None) => Ok(fmstore::textio::parse(
            &text(),
            fmstore::textio::Format::Merge,
        )),
        (Format::Tab, None) => Ok(fmstore::textio::parse(
            &text(),
            fmstore::textio::Format::Tab,
        )),
        (Format::Xlsx, _) => xlsx_rows(bytes, None),
        (Format::Xml, _) => xml_rows(bytes).map_err(|e| e.alert()),
        (Format::Dbf, _) => crate::dbf::read(bytes, cs),
        (Format::Json | Format::Html | Format::Fmp12, _) => Err(format!(
            "importing {format:?} is not supported here (FileMaker files: fmp12_source)"
        )),
    }
}

/// Rows of an Excel file's sheet `name`, or of its first one (IO-02 §2.6):
/// a cell as written (a number's digits), typed per field in `convert`. A
/// missing cell is empty.
pub fn xlsx_rows(bytes: &[u8], name: Option<&str>) -> Result<Vec<Vec<String>>, String> {
    xlsx_cells(bytes, name).map(|x| x.0)
}

/// Text cells, by source line (from 1) and column (from 0).
pub type TextCells = BTreeSet<(usize, usize)>;

/// [`xlsx_rows`], with its text cells that look like numbers: give them to
/// [`Options::text_cells`].
pub fn xlsx_cells(
    bytes: &[u8],
    name: Option<&str>,
) -> Result<(Vec<Vec<String>>, TextCells), String> {
    use fmstore::xlsx::{CONVERT_ALERT, XCell, read_sheet};
    let wb = read_sheet(bytes, name).ok_or(CONVERT_ALERT)?;
    let mut texts = TextCells::new();
    let mut rows = Vec::with_capacity(wb.rows.len());
    for (line, row) in wb.rows.into_iter().enumerate() {
        let cell = |(col, c)| match c {
            Some(XCell::Text(s)) => {
                if s.parse::<f64>().is_ok() {
                    texts.insert((line + 1, col));
                }
                s
            }
            Some(XCell::Num(s)) => s,
            None => String::new(),
        };
        rows.push(row.into_iter().enumerate().map(cell).collect());
    }
    Ok((rows, texts))
}

/// Rows of an FMPXMLRESULT document (IO-03 v1.2 §2.4, read by
/// [`fmstore::xmlimport`]): the `METADATA` field names, then one row per
/// `ROW`, a `COL`'s `DATA` texts joined with the group separator. The
/// text is kept as written (no conversion); CR LF and LF become returns.
/// Another grammar is 717, a document that does not parse 718.
pub fn xml_rows(bytes: &[u8]) -> Result<Vec<Vec<String>>, fmstore::xmlimport::XmlImportError> {
    let doc = fmstore::xmlimport::read_fmpxmlresult(bytes)?;
    let cell = |data: Vec<String>| {
        let mut v = data.join(&GROUP_SEPARATOR.to_string());
        v.truncate(v.trim_end_matches(GROUP_SEPARATOR).len());
        v.replace("\r\n", "\r").replace('\n', "\r")
    };
    let mut rows = vec![doc.fields];
    rows.extend(
        doc.rows
            .into_iter()
            .map(|r| r.into_iter().map(cell).collect()),
    );
    Ok(rows)
}

/// A folder source (IO-06, listed by [`fmstore::folderimport::scan`]): a
/// row of the source field names, then one row per file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FolderSource {
    pub rows: Vec<Vec<String>>,
    /// The embedded pictures (name, bytes) by source line (the names row
    /// is line 1); give them to [`Options::pictures`]. Their cell holds
    /// the file name.
    pub pictures: BTreeMap<usize, (String, Vec<u8>)>,
    /// Files of the other kind, not imported (error 700).
    pub skipped: usize,
    /// The text files' bytes, in the order of `rows` without its names row
    /// ([`FolderSource::read_as`]); none for pictures.
    pub texts: Vec<Vec<u8>>,
}

impl FolderSource {
    /// The text files read in `cs`, the character set of the step (IO-06
    /// §2.3), instead of each one's own ([`charset::detect`]). 🔸 A file
    /// that is no UTF-8 keeps what was detected: its letters would be lost.
    pub fn read_as(&mut self, cs: Charset) {
        for (row, bytes) in self.rows.iter_mut().skip(1).zip(&self.texts) {
            if cs != Charset::Utf8 {
                row[0] = fmstore::folderimport::returns(&charset::decode(bytes, cs));
            }
        }
    }
}

/// Reads folder `dir` with IO-06's options: 100 when it is missing, 708
/// when it holds no file of the kind.
pub fn read_folder(fs: &dyn FileSystem, dir: &Path, o: FolderOptions) -> Result<FolderSource, u16> {
    use fmstore::folderimport::{Cell, PICTURE_SOURCES, TEXT_SOURCES, scan};
    let scan = scan(fs, dir, o)?;
    let names: &[&str] = if o.pictures {
        &PICTURE_SOURCES
    } else {
        &TEXT_SOURCES
    };
    let mut src = FolderSource {
        rows: vec![names.iter().map(|s| s.to_string()).collect()],
        skipped: scan.skipped,
        ..Default::default()
    };
    for row in scan.rows {
        let line = src.rows.len() + 1;
        let mut cells = Vec::new();
        for c in row {
            cells.push(match c {
                Cell::Text(t) => t,
                Cell::File(bytes) => {
                    let text = charset::decode(&bytes, charset::detect(&bytes));
                    src.texts.push(bytes);
                    fmstore::folderimport::returns(&text)
                }
                Cell::Embed { name, bytes } => {
                    src.pictures.insert(line, (name.clone(), bytes));
                    name
                }
            });
        }
        src.rows.push(cells);
    }
    Ok(src)
}

/// The files of a source's container cells, by source line (the names row
/// is line 1), column (from 0) and repetition (from 1): name and bytes.
pub type Files = BTreeMap<(usize, usize, u32), (String, Vec<u8>)>;

/// A table of a FileMaker import source.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SourceTable {
    pub name: String,
    /// A row of field names, then one row per record.
    pub rows: Vec<Vec<String>>,
    /// Give them to [`Options::containers`]; their cells hold their names.
    pub containers: Files,
    /// The container fields with a file that cannot be read from here
    /// (kept in external storage).
    pub unread: BTreeSet<String>,
}

/// A FileMaker file as an import source: its tables. Values are written in
/// `locale` (the destination file's formats), so dates and numbers keep
/// their meaning between files of different languages, a number the text
/// typed with it; a repeating field's repetitions are joined with the
/// group separator. Summary fields are left out.
pub fn fmp12_source(
    bytes: &[u8],
    locale: &fmp12::schema::Locale,
) -> Result<Vec<SourceTable>, String> {
    let src = fmp12_open(bytes)?;
    let tables = src.tables.iter().map(|t| {
        let fields: Vec<_> = t
            .fields
            .iter()
            .filter(|f| readable(&src, t, f))
            .map(Some)
            .collect();
        source_table(&src, t, &fields, locale)
    });
    Ok(tables.collect())
}

/// A FileMaker import source, opened with the account it logs in by itself.
fn fmp12_open(bytes: &[u8]) -> Result<Database, String> {
    let file = fmp12::File::from_bytes(bytes.to_vec()).map_err(|e| e.to_string())?;
    let src = Database::load(&file).map_err(|e| e.to_string())?;
    // Claris help, « Editing other privileges »: importing from a
    // FileMaker file is one of the things « Allow exporting » allows.
    if !src.can_export() {
        return Err(crate::DENIED_MESSAGE.into());
    }
    Ok(src)
}

/// The fields an import can read: no summary, and none that the source's
/// account may not see (their values are read raw).
fn readable(src: &Database, t: &crate::Table, f: &crate::Field) -> bool {
    f.kind != FieldKind::Summary && src.field_access(t.id, f.id) != fmp12::security::NO_ACCESS
}

/// `fields` of table `t` of `src` as an import source; `None`: a column
/// with no name, that has nothing.
fn source_table(
    src: &Database,
    t: &crate::Table,
    fields: &[Option<&crate::Field>],
    locale: &Locale,
) -> SourceTable {
    let (mut containers, mut unread) = (Files::new(), BTreeSet::new());
    let name = |f: &Option<&crate::Field>| f.map_or(String::new(), |f| f.name.clone());
    let mut rows = vec![fields.iter().map(name).collect::<Vec<_>>()];
    let mut seen: Vec<usize> = (0..t.records.len()).collect();
    src.retain_viewable(t.id, &mut seen);
    rows.extend(seen.into_iter().enumerate().map(|(line, r)| {
        let columns = fields.iter().enumerate();
        columns
            .map(|(col, f)| {
                let Some(f) = f else { return String::new() };
                let mut cell = |n: u32| {
                    if f.kind == FieldKind::Normal && f.data_type != DataType::Container {
                        let raw = t.raw(r, rep_key(f.id, n)).map_or("", String::as_str);
                        return converted(raw, f.data_type, &src.locale, locale);
                    }
                    if f.data_type == DataType::Number {
                        let text = src.field_text(t.id, r, f.id, n);
                        return converted(&text, f.data_type, &src.locale, locale);
                    }
                    let v = src.value_rep(t.id, r, f.id, n);
                    if let calc::Value::Container(c) = &v
                        && c.path.is_empty()
                    {
                        if c.data.is_empty() {
                            unread.insert(f.name.clone());
                        }
                        let file = (c.name.clone(), c.data.clone());
                        containers.insert((line + 2, col, n), file);
                        return c.name.clone();
                    }
                    stored_text(&v, locale)
                };
                let mut reps: Vec<String> = (1..=repetitions(f)).map(&mut cell).collect();
                while reps.len() > 1
                    && reps.last().is_some_and(|s| s.is_empty())
                    && !containers.contains_key(&(line + 2, col, reps.len() as u32))
                {
                    reps.pop();
                }
                reps.join(&GROUP_SEPARATOR.to_string())
            })
            .collect()
    }));
    SourceTable {
        name: t.name.clone(),
        rows,
        containers,
        unread,
    }
}

/// The source ([`fmp12_source`]'s) of an Import Records step's stored one
/// (IO-04 §2.3): the fields of its occurrence, in the mapping's order. A
/// field that is gone or a summary cannot be read: its name is empty, and
/// the caller must not write its column.
pub fn fmp12_rows(
    bytes: &[u8],
    from: &fmstore::textio::FmSource,
    locale: &Locale,
) -> Result<SourceTable, String> {
    let src = fmp12_open(bytes)?;
    let t = src
        .table_of(from.occurrence & 0xFFF)
        .ok_or("no such occurrence")?;
    let of = |&f: &_| t.field(f).filter(|f| readable(&src, t, f));
    let fields: Vec<Option<&crate::Field>> = from.fields.iter().map(of).collect();
    Ok(source_table(&src, t, &fields, locale))
}

/// Which field each source column goes to.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Mapping {
    /// Columns go to the fields named in the first row (needs
    /// `first_row_names`); unknown names are skipped.
    #[default]
    ByName,
    /// Column *i* goes to the *i*-th of these field names (an empty name
    /// skips the column), or, when the list is empty, to the *i*-th field
    /// of the table in definition order.
    ByOrder(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Mode {
    /// Add every row as a new record.
    #[default]
    Add,
    /// Update the records of the found set whose match fields equal the
    /// row's; rows without a match are added when `add_remaining`. 🔸 A row
    /// whose match fields are all empty matches no record.
    Update {
        match_fields: Vec<String>,
        add_remaining: bool,
    },
    /// Replace the data of the found set's records, row *i* into record *i*;
    /// rows beyond the found set are added when `add_remaining`.
    Replace { add_remaining: bool },
}

/// Import Records' options, as its dialogs and the script step's stored
/// options give them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Options {
    pub format: Format,
    pub first_row_names: bool,
    pub mapping: Mapping,
    pub mode: Mode,
    /// Apply auto-enter options (serials, stamps, calculations) to new and
    /// changed records.
    pub auto_enter: bool,
    /// With `auto_enter`: the target fields it leaves out (IO-01 v1.2
    /// §2.6.1, the switch is per field). Their imported value is stored as
    /// it is, and one that is not mapped stays empty.
    pub auto_off: BTreeSet<u32>,
    /// Source character set (text formats, DBF); a byte order mark wins.
    pub charset: Charset,
    /// Custom-separated values: the field delimiter.
    pub delimiter: Option<char>,
    /// "Split values into separate records": a source value's repetitions
    /// become one record each (the other fields repeated in each), instead
    /// of "Keep values in the original record" (into the field's repetitions).
    pub split_repetitions: bool,
    /// A folder import's embedded pictures ([`FolderSource::pictures`]):
    /// the first column of their line goes into a container field as the
    /// picture, into another field as its name.
    pub pictures: BTreeMap<usize, (String, Vec<u8>)>,
    /// A FileMaker source's container files ([`SourceTable::containers`]).
    pub containers: Files,
    /// Excel source: its text cells that look like numbers
    /// ([`xlsx_cells`]), stored as they are (IO-02 §2.6).
    pub text_cells: TextCells,
    /// Excel source: the sheet read (the first one when not given).
    pub sheet: Option<String>,
    /// XML source: the XSL style sheet applied before reading (its text).
    pub stylesheet: Option<String>,
    /// An ODBC source (IO-05 §2.5): text into a date, time or timestamp
    /// field is read as typed entry ([`crate::odbc::entry`]).
    pub odbc: bool,
}

/// Parses a source file with `opts`' format, character set and delimiter.
/// An XML source with a style sheet is transformed first.
pub fn read_source(opts: &Options, bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    if let (Format::Xml, Some(xsl)) = (opts.format, &opts.stylesheet) {
        let out = xslt(&charset::decode(bytes, opts.charset), xsl)?;
        return xml_rows(out.as_bytes()).map_err(|e| e.alert());
    }
    if opts.format == Format::Xlsx {
        return xlsx_rows(bytes, opts.sheet.as_deref());
    }
    read_rows_in(opts.format, bytes, opts.charset, opts.delimiter)
}

/// A validation failure on one source row.
#[derive(Debug, Clone, PartialEq)]
pub struct RowError {
    /// 1-based row number in the source (header row included).
    pub row: usize,
    pub field: u32,
    pub rule: Rule,
    /// The record was not imported (the field validates "always").
    pub skipped: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// Record ids of the added and updated records.
    pub added: Vec<u32>,
    pub updated: Vec<u32>,
    /// Rows not imported (no match, no room, or failed validation).
    pub skipped: usize,
    pub errors: Vec<RowError>,
    /// Replace: [`SOURCE_LONGER`], [`SOURCE_SHORTER`], or 0.
    pub length: u32,
    /// The required serial fields left empty with their auto-enter options
    /// off (record id, field), which did not refuse the record.
    pub unnumbered: Vec<(u32, u32)>,
    /// The found set FileMaker shows after an import: the imported records;
    /// after Replace, the one there was and the records added (IO-04 §2.2).
    pub found: Vec<usize>,
}

impl Report {
    /// `Get ( LastError )` after the import (ERR-D1 R24); `last`: what it
    /// was when the import began.
    pub fn code(&self, last: u32) -> u32 {
        match self.errors.iter().any(|e| e.skipped) {
            _ if last == 0 && self.length != 0 => self.length,
            true => REFUSED,
            false => 0,
        }
    }
}

/// `Get ( LastError )` after an import that refused records: they failed
/// validation (SCH-03 v1.6.1 §2.10, O67).
pub const REFUSED: u32 = 729;
/// Replace: the source has more records than the found set, and the rest is
/// not added; it has fewer, by two or more (IOX-D1 R21).
pub const SOURCE_LONGER: u32 = 726;
pub const SOURCE_SHORTER: u32 = 727;

/// The refusal of a source value the file has no key for.
pub const TOO_MANY_REPETITIONS: &str = "A source value has more than 32000 repetitions, more than a file can store: nothing is imported.";

/// The last repetition a file can store (`fmstore::record::field_key`).
pub(crate) const LAST_REPETITION: u32 = fmstore::record::LAST_REPETITION as u32;

/// Imports `rows` into `table`. `found` is the found set that Update and
/// Replace act on.
pub fn import(
    db: &mut Database,
    table: u32,
    found: &[usize],
    rows: Vec<Vec<String>>,
    opts: &Options,
) -> Result<Report, String> {
    if db.foreign(table).is_some() {
        return db.import_foreign(table, found, rows, opts);
    }
    import_from(db, table, found, rows, opts, None)
}

/// [`import`] into a table of `db` itself; `from`: the formats of the
/// other file that imports into this one.
pub(crate) fn import_from(
    db: &mut Database,
    table: u32,
    found: &[usize],
    rows: Vec<Vec<String>>,
    opts: &Options,
    from: Option<&Locale>,
) -> Result<Report, String> {
    db.auto_off.clone_from(&opts.auto_off);
    let out = import_rows(db, table, found, rows, opts, from);
    db.auto_off.clear();
    out
}

fn import_rows(
    db: &mut Database,
    table: u32,
    found: &[usize],
    mut rows: Vec<Vec<String>>,
    opts: &Options,
    from: Option<&Locale>,
) -> Result<Report, String> {
    let t = db.table(table).ok_or("no such table")?;
    let header = if opts.first_row_names && !rows.is_empty() {
        Some(rows.remove(0))
    } else {
        None
    };
    let first_row = if header.is_some() { 2 } else { 1 };
    let importable = |name: &str| {
        t.field_by_name(name)
            .filter(|f| f.kind == FieldKind::Normal)
            .map(|f| (f.id, f.data_type, repetitions(f)))
    };
    // Target (field, type, repetitions) per source column.
    let targets: Vec<Option<(u32, DataType, u32)>> = match &opts.mapping {
        Mapping::ByName => header
            .as_ref()
            .ok_or("mapping by name needs the first row to hold field names")?
            .iter()
            .map(|n| importable(n.trim()))
            .collect(),
        Mapping::ByOrder(names) if names.is_empty() => t
            .fields
            .iter()
            .filter(|f| f.kind == FieldKind::Normal)
            .map(|f| Some((f.id, f.data_type, repetitions(f))))
            .collect(),
        Mapping::ByOrder(names) => names
            .iter()
            .map(|n| {
                if n.is_empty() {
                    return Ok(None);
                }
                importable(n)
                    .map(Some)
                    .ok_or_else(|| format!("no importable field {n:?} in table {:?}", t.name))
            })
            .collect::<Result<_, String>>()?,
    };
    let match_ids: Vec<u32> = match &opts.mode {
        Mode::Update { match_fields, .. } => {
            if match_fields.is_empty() {
                return Err("update needs at least one match field".into());
            }
            match_fields
                .iter()
                .map(|n| {
                    let id = importable(n).ok_or_else(|| format!("no field {n:?}"))?.0;
                    targets
                        .iter()
                        .any(|x| x.is_some_and(|(f, _, _)| f == id))
                        .then_some(id)
                        .ok_or_else(|| format!("match field {n:?} is not mapped to a column"))
                })
                .collect::<Result<_, String>>()?
        }
        _ => Vec::new(),
    };
    let adds = match &opts.mode {
        Mode::Add => true,
        Mode::Update { add_remaining, .. } | Mode::Replace { add_remaining } => *add_remaining,
    };
    // A mapped field that may not be modified is left as it is, with no
    // message (FileMaker 26). 🔸 A match field with no access is refused:
    // the rows that match would tell its values.
    let access = |f: u32| db.field_access(table, f);
    let fixed: BTreeSet<u32> = (targets.iter().flatten().map(|x| x.0))
        .filter(|&f| access(f) != fmp12::security::MODIFIABLE || from.is_some() && t.is_global(f))
        .collect();
    let no_access = |&f: &u32| access(f) == fmp12::security::NO_ACCESS;
    let denied = if match_ids.iter().any(no_access) {
        Some(crate::FIELD_DENIED)
    } else if db.in_read_only_file(table) {
        Some(crate::READ_ONLY)
    } else {
        (adds && !db.can(crate::Action::Create, table, None)).then_some(crate::RECORD_DENIED)
    };
    if denied.is_some() {
        db.access.denied = denied;
        return Err(crate::DENIED_MESSAGE.into());
    }
    let ti = db
        .tables
        .iter()
        .position(|x| x.id == table)
        .ok_or("no such table")?;
    // Source line of each row (1-based, header included).
    let mut lines: Vec<usize> = (0..rows.len()).map(|k| first_row + k).collect();
    // Which repetition of its line a row split off holds (from 0).
    let mut parts = vec![0; rows.len()];
    if opts.split_repetitions {
        let mut split = Vec::new();
        let mut split_lines = Vec::new();
        parts.clear();
        for (row, line) in rows.iter().zip(&lines) {
            let cells: Vec<Vec<&str>> = row
                .iter()
                .map(|c| c.split(GROUP_SEPARATOR).collect())
                .collect();
            let n = cells.iter().map(|p| p.len()).max().unwrap_or(1);
            for i in 0..n {
                split.push(
                    cells
                        .iter()
                        .map(|p| match p.as_slice() {
                            [one] => one.to_string(),
                            _ => p.get(i).map_or(String::new(), |s| s.to_string()),
                        })
                        .collect(),
                );
                split_lines.push(*line);
                parts.push(i);
            }
        }
        rows = split;
        lines = split_lines;
    }
    // Before any record changes: a field may be defined with more
    // repetitions than its records can store.
    let beyond = |(tg, v): (&Option<(u32, DataType, u32)>, &String)| {
        tg.is_some_and(|(_, _, reps)| reps > LAST_REPETITION)
            && v.split(GROUP_SEPARATOR)
                .skip(LAST_REPETITION as usize)
                .any(|p| !p.is_empty())
    };
    if rows.iter().any(|r| targets.iter().zip(r).any(beyond)) {
        return Err(TOO_MANY_REPETITIONS.into());
    }
    let own = db.locale.clone();
    let loc = from.unwrap_or(&own).clone();
    let mut report = Report::default();
    if let Mode::Replace { add_remaining } = opts.mode {
        report.length = match rows.len() {
            n if n > found.len() && !add_remaining => SOURCE_LONGER,
            n if n + 1 < found.len() => SOURCE_SHORTER,
            _ => 0,
        };
        // Records with no row, or that refuse theirs, stay in it.
        report.found = found.to_vec();
    }
    let mut known = db.known(table);
    // IO-01 v1.3 §2.6.1: a text match field is compared as its index has
    // it, in the field's language (French: case and accents ignored; 🔸 the
    // other languages). 🔸 A typed one by value (`01200` and `1200`).
    let same: Vec<crate::Same> = match_ids
        .iter()
        .filter_map(|id| db.table(table)?.field(*id))
        .map(|f| db.same_values(table, f))
        .collect();
    // Update mode: the found set's positions by match values, in order, so
    // that a row does not look at every record.
    let key_of = |vals: &BTreeMap<u32, String>| -> Vec<Vec<u8>> {
        let ids = match_ids.iter().zip(&same);
        ids.map(|(f, same)| same.key(vals.get(f).map_or("", |s| s.as_str())))
            .collect()
    };
    let mut by_key: HashMap<Vec<Vec<u8>>, BTreeSet<usize>> = HashMap::new();
    let mut place: HashMap<usize, Vec<usize>> = HashMap::new();
    if matches!(opts.mode, Mode::Update { .. }) {
        for (i, &r) in found.iter().enumerate() {
            if !db.can(crate::Action::View, table, Some(r)) {
                continue;
            }
            by_key
                .entry(key_of(&db.tables[ti].records[r].values))
                .or_default()
                .insert(i);
            place.entry(r).or_default().push(i);
        }
    }
    // An Excel row ends at its last filled cell: the columns after it are
    // empty, and empty their fields (🔸 a text line that is too short, and
    // a row with no cell at all, leave them as they are).
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let columns = columns.max(header.as_ref().map_or(0, Vec::len));
    let mut found_now: HashSet<usize> = report.found.iter().copied().collect();
    for (k, row) in rows.iter().enumerate() {
        let line = lines[k];
        let short = opts.format == Format::Xlsx && !row.is_empty();
        let missing = if short { columns - row.len() } else { 0 };
        let row = row.iter().map(String::as_str);
        let row = row.chain(std::iter::repeat_n("", missing));
        // (field, repetitions, stored text per repetition)
        let mut values: Vec<(u32, u32, Vec<String>)> = Vec::new();
        for (col, (tg, v)) in targets.iter().zip(row).enumerate() {
            let Some((f, dt, reps)) = *tg else { continue };
            // A file that could not be read leaves the field as it is.
            let mut files = opts
                .containers
                .range((line, col, 0)..=(line, col, u32::MAX));
            if dt == DataType::Container && files.any(|(_, c)| c.1.is_empty()) {
                continue;
            }
            let picture = opts
                .pictures
                .get(&line)
                .filter(|_| col == 0 && dt == DataType::Container);
            let mut texts = Vec::new();
            for (i, p) in v.split(GROUP_SEPARATOR).take(reps as usize).enumerate() {
                // The file of this repetition, or the one repeated in every
                // record a row was split into.
                let file = |n: usize| {
                    let c = opts.containers.get(&(line, col, n as u32));
                    c.filter(|c| dt == DataType::Container && c.0 == p)
                };
                let file = picture
                    .or_else(|| file(parts[k] + i + 1))
                    .or_else(|| file(1));
                let text = match file {
                    Some((name, data)) => {
                        let c = calc::value::Container {
                            name: name.clone(),
                            data: data.clone(),
                            ..Default::default()
                        };
                        db.store_value(table, f, &calc::Value::Container(c))
                    }
                    None if opts.odbc
                        && matches!(dt, DataType::Date | DataType::Time | DataType::Timestamp) =>
                    {
                        crate::odbc::entry(p, dt, &loc)
                    }
                    None if opts.text_cells.contains(&(line, col)) => match dt {
                        // A number all the same: `0.5` is a half in a file
                        // with a decimal comma too.
                        DataType::Number => crate::external::with_decimal(p, '.', loc.decimal),
                        _ => p.to_string(),
                    },
                    None => convert(p, dt, opts.format, &loc),
                };
                // (A container's text stays as it is.)
                texts.push(crate::external::typed_for(&text, dt, &loc, &own));
            }
            values.push((f, reps, texts));
        }
        let get = |f: u32| {
            values
                .iter()
                .find(|(x, _, _)| *x == f)
                .and_then(|(_, _, v)| v.first())
                .map_or("", |v| v.as_str())
        };
        let ids = match_ids.iter().zip(&same);
        let key: Vec<Vec<u8>> = ids.map(|(&f, same)| same.key(get(f))).collect();
        // Blank as the field reads it: a space in a number field too.
        let no_match = key.iter().zip(&same).all(|(k, same)| *k == same.key(""));
        // Records this row goes to; None = add a new one.
        let dest: Vec<usize> = match &opts.mode {
            Mode::Add => Vec::new(),
            Mode::Update { .. } if no_match => Vec::new(),
            Mode::Update { .. } => {
                let hits = by_key.get(&key).into_iter().flatten();
                hits.map(|&i| found[i]).collect()
            }
            Mode::Replace { .. } => found.get(k).copied().into_iter().collect(),
        };
        let add = dest.is_empty() && adds;
        if dest.is_empty() && !add {
            report.skipped += 1;
            continue;
        }
        let targets_now: Vec<(usize, bool)> = if add {
            let r = db
                .new_record_with(table, opts.auto_enter)
                .ok_or(crate::DENIED_MESSAGE)?;
            vec![(r, true)]
        } else {
            dest.into_iter().map(|r| (r, false)).collect()
        };
        let mut skipped_row = false;
        for (r, new) in targets_now {
            if !new && !db.can(crate::Action::Edit, table, Some(r)) {
                db.access.denied = Some(crate::RECORD_DENIED);
                skipped_row = true;
                continue;
            }
            let before = db.tables[ti].records[r].values.clone();
            values.retain(|v| !fixed.contains(&v.0));
            for (f, reps, texts) in &values {
                for n in 1..=*reps {
                    let key = rep_key(*f, n);
                    let vals = &mut db.tables[ti].records[r].values;
                    match texts.get(n as usize - 1).filter(|s| !s.is_empty()) {
                        Some(v) => vals.insert(key, v.clone()),
                        None => vals.remove(&key),
                    };
                }
            }
            if opts.auto_enter {
                // What reads the imported fields follows, as FileMaker does.
                let changed: Vec<u32> = values.iter().map(|(f, _, _)| *f).collect();
                let how = if new { Enter::Imported } else { Enter::Updated };
                let empty = |v: Option<&String>| v.is_none_or(|v| v.is_empty());
                let now = &db.tables[ti].records[r].values;
                let emptied = |f: &&u32| !empty(before.get(f)) && empty(now.get(f));
                let emptied: Vec<u32> = changed.iter().filter(emptied).copied().collect();
                db.auto_enter(table, r, &changed, &emptied, how);
                if !new {
                    db.touch(table, r);
                }
            }
            // The row's serials on commit, over the value imported and
            // before validation (REC-06 v1.5 §2.1b). 🔸 A refused row gives
            // them back, but for a number refused itself.
            let next = (new && opts.auto_enter).then(|| {
                let next = db.tables[ti].next_serials();
                db.take_serials(table, r, crate::When::Commit);
                next
            });
            // Stored calculations follow the values imported (CAL-03).
            let keys = crate::stored::changed_keys(&before, &db.tables[ti].records[r].values);
            db.recalc(table, r, &keys);
            let old = (!new).then_some(&before);
            known.moved(old, Some(&db.tables[ti].records[r].values));
            db.release(table, r);
            let (mut rejected, mut used) = (false, Vec::new());
            for e in db.validate_known(table, r, &known) {
                // §2.1b: a required serial field left empty, its auto-enter
                // options off, does not refuse the row. 🔸 Not observed for
                // other fields.
                let serial = db.tables[ti].field(e.field);
                let serial = serial.is_some_and(|f| f.def.auto_serial());
                let off = !opts.auto_enter || opts.auto_off.contains(&e.field);
                if new && off && serial && e.rule == Rule::NotEmpty {
                    let id = db.tables[ti].records[r].id;
                    report.unnumbered.push((id, e.field));
                    continue;
                }
                rejected |= e.always;
                if e.always && !off {
                    used.push(e.field);
                }
                report.errors.push(RowError {
                    row: line,
                    field: e.field,
                    rule: e.rule,
                    skipped: e.always,
                });
            }
            if rejected {
                skipped_row = true;
                known.moved(Some(&db.tables[ti].records[r].values), old);
                if new {
                    db.tables[ti].records.remove(r);
                    if let Some(next) = next {
                        db.tables[ti].restore_serials(next, &used);
                    }
                } else {
                    db.tables[ti].records[r].values = before;
                }
                continue;
            }
            // A lookup or an auto-enter calculation may write a match field.
            if let Some(at) = place.get(&r) {
                let (was, is) = (key_of(&before), key_of(&db.tables[ti].records[r].values));
                if was != is {
                    for i in at {
                        by_key.entry(was.clone()).or_default().remove(i);
                        by_key.entry(is.clone()).or_default().insert(*i);
                    }
                }
            }
            let id = db.tables[ti].records[r].id;
            if new {
                report.added.push(id);
            } else {
                report.updated.push(id);
            }
            // Several source rows may match it: found once.
            if found_now.insert(r) {
                report.found.push(r);
            }
        }
        if skipped_row {
            report.skipped += 1;
        }
    }
    Ok(report)
}

/// A source value as stored text: the first repetition only, Excel serials
/// and numbers rewritten in the file's formats.
fn convert(v: &str, dt: DataType, format: Format, loc: &fmp12::schema::Locale) -> String {
    let v = v.split(GROUP_SEPARATOR).next().unwrap_or("");
    // DBF dates are `YYYYMMDD`.
    if format == Format::Dbf && dt == DataType::Date && v.len() == 8 {
        let n = |r: std::ops::Range<usize>| v.get(r).and_then(|s| s.parse::<i64>().ok());
        if let (Some(y), Some(m), Some(d)) = (n(0..4), n(4..6), n(6..8)) {
            let day = calc::value::day_number(y, m, d);
            return stored_text(&calc::Value::Date(day), loc);
        }
    }
    // Its numbers are written with a point, whatever the file's locale.
    if format == Format::Dbf && dt == DataType::Number && v.trim().parse::<f64>().is_ok() {
        return crate::external::with_decimal(v, '.', loc.decimal);
    }
    // (A text cell holding a number is in `Options::text_cells`.)
    if format != Format::Xlsx || v.parse::<f64>().is_err() {
        return v.to_string();
    }
    let cell = fmstore::xlsx::XCell::Num(v.to_string());
    let ty = crate::export::store_type(dt);
    fmstore::xlsx::import_text(&cell, ty, crate::format::elements(loc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{Export, columns};
    use crate::tests::{AMOUNT, CITY, NAME, NOTE, T, sample};
    use fmfind::Language;

    fn opts(format: Format, mode: Mode) -> Options {
        Options {
            format,
            first_row_names: true,
            mapping: Mapping::ByName,
            mode,
            auto_enter: true,
            ..Default::default()
        }
    }

    #[test]
    fn parses_each_format() {
        type Case = (Format, &'static [u8], Vec<Vec<&'static str>>);
        let cases: [Case; 4] = [
            (
                Format::Csv,
                b"\"a\",\"b,c\"\r\n\"d \"\"q\"\"\",\"x\x0by\"\r\n",
                vec![vec!["a", "b,c"], vec!["d \"q\"", "x\ry"]],
            ),
            (
                Format::Csv,
                b"1,2\n3,\"4\n5\"",
                // IO-01: a line break inside quotes is a return (¶).
                vec![vec!["1", "2"], vec!["3", "4\r5"]],
            ),
            (
                Format::Tab,
                b"a\tb\r\nc\t\r\n",
                vec![vec!["a", "b"], vec!["c", ""]],
            ),
            (
                Format::Merge,
                b"\"N\"\r\n\"v\"\r\n",
                vec![vec!["N"], vec!["v"]],
            ),
        ];
        for (f, bytes, want) in cases {
            assert_eq!(read_rows(f, bytes).unwrap(), want, "{f:?}");
        }
        assert!(read_rows(Format::Json, b"[]").is_err());
    }

    /// Export every format that can be imported, import it into an empty
    /// copy, and compare the records.
    #[test]
    fn round_trip() {
        for format in [Format::Csv, Format::Tab, Format::Merge, Format::Xlsx] {
            let src = sample();
            let cols = columns(&src, T, &[]).unwrap();
            let found: Vec<usize> = (0..5).collect();
            let bytes = Export {
                db: &src,
                to: T,
                found: &found,
                columns: &cols,
                formatted: false,
                file_name: "",
                group_by: &[],
                sort: &[],
                charset: Default::default(),
                layout: None,
            }
            .write(format)
            .unwrap();
            let mut dst = sample();
            dst.tables[0].records.clear();
            let header = matches!(format, Format::Merge | Format::Xlsx);
            let o = Options {
                format,
                first_row_names: header,
                mapping: if header {
                    Mapping::ByName
                } else {
                    Mapping::ByOrder(Vec::new())
                },
                mode: Mode::Add,
                auto_enter: false,
                ..Default::default()
            };
            let rows = read_rows(format, &bytes).unwrap();
            let r = import(&mut dst, T, &[], rows, &o).unwrap();
            assert_eq!(r.added.len(), 5, "{format:?}");
            let want: Vec<_> = src.tables[0].records.iter().map(|r| &r.values).collect();
            let got: Vec<_> = dst.tables[0].records.iter().map(|r| &r.values).collect();
            // Tabs inside fields become spaces in tab-separated text, as in FileMaker.
            if format == Format::Tab {
                assert_eq!(got[3][&NOTE], "tab here");
                assert_eq!(got[..3], want[..3]);
            } else {
                assert_eq!(got, want, "{format:?}");
            }
        }
    }

    #[test]
    fn update_and_replace() {
        let mut db = sample();
        let rows = read_rows(Format::Csv, b"Name,City\r\nada,Turin\r\nZed,Nice\r\n").unwrap();
        let all: Vec<usize> = (0..5).collect();
        let mode = Mode::Update {
            match_fields: vec!["Name".into()],
            add_remaining: false,
        };
        let r = import(&mut db, T, &all, rows.clone(), &opts(Format::Csv, mode)).unwrap();
        assert_eq!((r.updated, r.added.len(), r.skipped), (vec![1], 0, 1));
        assert_eq!(db.tables[0].records[0].values[&CITY], "Turin");
        assert_eq!(db.tables[0].records[0].values[&AMOUNT], "10");

        let mode = Mode::Update {
            match_fields: vec!["Name".into()],
            add_remaining: true,
        };
        let r = import(&mut db, T, &all, rows.clone(), &opts(Format::Csv, mode)).unwrap();
        assert_eq!(r.added, vec![6]);

        let mut db = sample();
        let r = import(
            &mut db,
            T,
            &[3, 4],
            rows,
            &opts(
                Format::Csv,
                Mode::Replace {
                    add_remaining: false,
                },
            ),
        )
        .unwrap();
        assert_eq!(r.updated, vec![4, 5]);
        assert_eq!(db.tables[0].records[3].values[&NAME], "ada");
        assert_eq!(db.tables[0].records[4].values[&CITY], "Nice");
    }

    /// ERR-D1 R24, IOX-D1 R16: a source longer or shorter than the found
    /// set, which keeps the records it did not reach.
    #[test]
    fn replace_keeps_the_found_set() {
        let run = |n: usize, found: &[usize], add_remaining, last| {
            let rows = vec![vec!["x".to_string()]; n];
            let mut o = opts(Format::Csv, Mode::Replace { add_remaining });
            (o.first_row_names, o.mapping) = (false, Mapping::ByOrder(vec!["Name".into()]));
            let r = import(&mut sample(), T, found, rows, &o).unwrap();
            (r.code(last), r.found)
        };
        assert_eq!(run(1, &[4, 2, 0], false, 0), (727, vec![4, 2, 0]));
        assert_eq!(run(1, &[4, 2, 0], false, 9), (0, vec![4, 2, 0]));
        assert_eq!(run(2, &[4, 2, 0], false, 0), (0, vec![4, 2, 0]));
        assert_eq!(run(3, &[4, 2], false, 0), (726, vec![4, 2]));
        assert_eq!(run(3, &[4, 2], true, 0), (0, vec![4, 2, 5]));
    }

    /// IO-01 v1.3 §2.6.1: a text match field in a French index.
    #[test]
    fn update_matches_as_the_index_does() {
        let mut db = sample();
        let name = &mut db.tables[0].fields[0].def;
        name.options.resize(26, 0);
        let french = fmstore::options::IndexLang::Known(Language::French);
        let set = name.store_options().with_index_lang(french);
        name.options[2..24].copy_from_slice(&set.bytes());
        let names = ["Dupont", "Martin*", "Élodie", "Neuf", ""];
        for (r, n) in db.tables[0].records.iter_mut().zip(names) {
            r.values = [(NAME, n.to_string()), (CITY, "keepme".into())].into();
        }
        let mode = Mode::Update {
            match_fields: vec!["Name".into()],
            add_remaining: true,
        };
        let csv = "Name,City\r\ndupont,m-case\r\nÉLODIE,first\r\nelodie,m-noacc\r\n\
                   Zoé,new\r\nNeuf,\r\n,nobody\r\n";
        let rows = read_rows(Format::Csv, csv.as_bytes()).unwrap();
        let mut o = opts(Format::Csv, mode);
        o.auto_enter = false;
        let r = import(&mut db, T, &[0, 1, 2, 3, 4], rows, &o).unwrap();
        let now = |db: &Database, r: usize| {
            let v = &db.tables[0].records[r].values;
            [NAME, CITY].map(|f| v.get(&f).cloned().unwrap_or_default())
        };
        let got: Vec<_> = (0..7).map(|r| now(&db, r)).collect();
        let want = [
            ["dupont", "m-case"],
            ["Martin*", "keepme"],
            ["elodie", "m-noacc"],
            ["Neuf", ""],
            // 🔸 An empty match value matches no record, not even this one.
            ["", "keepme"],
            ["Zoé", "new"],
            ["", "nobody"],
        ];
        assert_eq!(got, want);
        assert_eq!(r.found, [0, 2, 5, 3, 6], "each record once");
        // An auto-enter calculation changes the match field: the next row
        // sees the new value.
        o.auto_enter = true;
        o.mode = Mode::Update {
            match_fields: vec!["City".into()],
            add_remaining: false,
        };
        let city = &mut db.tables[0].fields[2];
        city.auto_calc = Some("${Name}".into());
        city.def.options.resize(26, 0);
        let set = city.def.store_options().with_calc_replaces(true);
        city.def.options[2..24].copy_from_slice(&set.bytes());
        db.recalc = Default::default();
        let rows = read_rows(Format::Csv, b"Name,City\r\nA,M-CASE\r\nB,m-case\r\nC,a\r\n");
        let r = import(&mut db, T, &[0, 1, 2, 3, 4], rows.unwrap(), &o).unwrap();
        assert_eq!((now(&db, 0), r.skipped), (["C".into(), "C".into()], 1));
        db.tables[0].fields[2].auto_calc = None;
        o.auto_enter = false;
        o.first_row_names = false;
        o.mapping = Mapping::ByOrder(vec!["Name".into(), "City".into()]);
        // An Excel row ends at its last filled cell: the rest is empty.
        for (format, city) in [(Format::Xlsx, ""), (Format::Csv, "C")] {
            let mut db = db.clone();
            o.format = format;
            o.mode = Mode::Update {
                match_fields: vec!["Name".into()],
                add_remaining: false,
            };
            let rows = vec![vec!["c".into()], vec!["x".into(), "y".into()]];
            import(&mut db, T, &[0], rows, &o).unwrap();
            assert_eq!(now(&db, 0), ["c", city], "{format:?}");
        }
    }

    /// A space in a number match field is no value: the row does not go to
    /// the records whose field is empty.
    #[test]
    fn a_blank_number_matches_no_record() {
        let mut db = sample();
        db.tables[0].records[0].values.remove(&AMOUNT);
        let city = |db: &Database| db.tables[0].records[0].values[&CITY].clone();
        let before = city(&db);
        let mode = Mode::Update {
            match_fields: vec!["Amount".into()],
            add_remaining: false,
        };
        let rows = read_rows(
            Format::Csv,
            b"Amount,City
\" \",Wrong
",
        )
        .unwrap();
        let r = import(&mut db, T, &[0, 1, 2], rows, &opts(Format::Csv, mode)).unwrap();
        assert_eq!((city(&db), r.updated.len(), r.skipped), (before, 0, 1));
    }

    #[test]
    fn validation_and_auto_enter() {
        let mut db = sample();
        // Name: not empty, validated always; Amount: auto-enter serial.
        let name = &mut db.tables[0].fields[0].def.options;
        name.resize(26, 0);
        name[14] |= 1 << 2;
        name[15] |= 1 << 3;
        let amount = &mut db.tables[0].fields[1].def.options;
        amount.resize(26, 0);
        amount[11] |= 1 << 1;
        // Its next value (REC-06 `0C`).
        db.tables[0].fields[1].def.serial_next = "41".into();
        let rows = read_rows(Format::Csv, b"Name,City\r\nNew,Oslo\r\n,Nowhere\r\n").unwrap();
        let r = import(&mut db, T, &[], rows.clone(), &opts(Format::Csv, Mode::Add)).unwrap();
        assert_eq!(r.added, vec![6]);
        assert_eq!(r.skipped, 1);
        assert_eq!(
            r.errors,
            vec![RowError {
                row: 3,
                field: NAME,
                rule: Rule::NotEmpty,
                skipped: true
            }]
        );
        assert_eq!(db.tables[0].records.len(), 6);
        assert_eq!(db.tables[0].records[5].values[&AMOUNT], "41");
        let mut o = opts(Format::Csv, Mode::Add);
        o.auto_enter = false;
        import(&mut db, T, &[], rows, &o).unwrap();
        assert!(!db.tables[0].records[6].values.contains_key(&AMOUNT));
        // On commit (REC-06 §2.1): the row's commit gives it, a refused
        // row takes none.
        let amount = &mut db.tables[0].fields[1].def.options;
        amount[11] &= !(1 << 1);
        amount[10] |= 1 << 1;
        let rows = read_rows(
            Format::Csv,
            b"Name,City
,No
A,Oslo
B,Oslo
",
        )
        .unwrap();
        import(&mut db, T, &[], rows, &opts(Format::Csv, Mode::Add)).unwrap();
        let got = |r: usize| db.tables[0].records[r].values[&AMOUNT].clone();
        assert_eq!((got(7), got(8)), ("43".into(), "44".into()));
        // Over the value imported (REC-06 v1.5 §2.1b), in an added record
        // and in a remaining one of an update.
        let rows = read_rows(
            Format::Csv,
            b"Name,Amount
C,501
D,502
",
        )
        .unwrap();
        import(&mut db, T, &[], rows, &opts(Format::Csv, Mode::Add)).unwrap();
        let rows = read_rows(
            Format::Csv,
            b"Name,Amount
E,503
",
        )
        .unwrap();
        let update = Mode::Update {
            match_fields: vec!["Amount".into()],
            add_remaining: true,
        };
        import(&mut db, T, &[9, 10], rows, &opts(Format::Csv, update)).unwrap();
        let got = |r: usize| db.tables[0].records[r].values[&AMOUNT].as_str();
        assert_eq!([got(9), got(10), got(11)], ["45", "46", "47"]);
    }

    #[test]
    fn xml_dbf_delimiters_and_charsets() {
        // FMPXMLRESULT as exported, back into an empty copy (repetitions too).
        let src = crate::export::tests::repeating_sample();
        let o = crate::export::Options {
            format: Format::Xml,
            fields: vec!["Name".into(), "Note".into()],
            ..Default::default()
        };
        let xml = crate::export::export(&src, T, &[0, 1], None, "", &o).unwrap();
        let rows = read_rows(Format::Xml, &xml).unwrap();
        assert_eq!(rows[0], ["Name", "Note"]);
        assert_eq!(rows[1], ["Ada", "line 1\rline 2\u{1d}\u{1d}third"]);
        assert_eq!(rows[2], ["Bob \"B\"", ""]);
        let mut dst = crate::export::tests::repeating_sample();
        dst.tables[0].records.clear();
        let r = import(&mut dst, T, &[], rows, &opts(Format::Xml, Mode::Add)).unwrap();
        assert_eq!(r.added.len(), 2);
        assert_eq!(dst.tables[0].records[0].values, {
            let mut v = src.tables[0].records[0].values.clone();
            v.retain(|k, _| [NAME, NOTE, rep_key(NOTE, 3)].contains(k));
            v
        });
        assert!(read_rows(Format::Xml, b"<FMPDSORESULT/>").is_err());

        // DBF: names and dates as dBASE writes them.
        let o = crate::export::Options {
            format: Format::Dbf,
            fields: vec!["Name".into(), "Born".into()],
            ..Default::default()
        };
        let dbf = crate::export::export(&src, T, &[0], None, "", &o).unwrap();
        let rows = read_rows(Format::Dbf, &dbf).unwrap();
        assert_eq!(rows[1], ["Ada", "18151210"]);
        let mut dst = sample();
        let mut op = opts(Format::Dbf, Mode::Add);
        op.mapping = Mapping::ByOrder(vec!["Name".into(), "Born".into()]);
        import(&mut dst, T, &[], rows, &op).unwrap();
        assert_eq!(
            dst.tables[0].records[5].values[&crate::tests::BORN],
            "12/10/1815"
        );

        // Custom delimiter and Windows ANSI.
        let mut o = Options {
            format: Format::Tab,
            delimiter: Some(';'),
            charset: Charset::WindowsAnsi,
            ..Default::default()
        };
        let rows = read_source(&o, b"Zo\xEB;\"a;b\"\r\nx;y").unwrap();
        assert_eq!(rows, [vec!["Zoë", "a;b"], vec!["x", "y"]]);
        o.delimiter = None;
        o.charset = Charset::MacRoman;
        assert_eq!(read_source(&o, b"Zo\x91\tb").unwrap(), [vec!["Zoë", "b"]]);
    }

    #[test]
    fn repetitions_keep_or_split_and_empty_matches() {
        let mut db = crate::export::tests::repeating_sample();
        let rows = vec![
            vec!["Name".to_string(), "Note".to_string()],
            vec!["Zed".into(), "a\u{1d}b\u{1d}c\u{1d}d".into()],
        ];
        // Kept in one record: as many repetitions as the field has.
        let r = import(&mut db, T, &[], rows.clone(), &opts(Format::Csv, Mode::Add)).unwrap();
        let rec = &db.tables[0].records[r.found[0]].values;
        assert_eq!(
            [
                &rec[&NOTE],
                &rec[&rep_key(NOTE, 2)],
                &rec[&rep_key(NOTE, 3)]
            ],
            ["a", "b", "c"]
        );
        // Split: one record per value, the other fields repeated.
        let mut o = opts(Format::Csv, Mode::Add);
        o.split_repetitions = true;
        let r = import(&mut db, T, &[], rows, &o).unwrap();
        assert_eq!(r.added.len(), 4);
        let notes: Vec<_> = r
            .found
            .iter()
            .map(|&i| db.tables[0].records[i].values[&NOTE].clone())
            .collect();
        assert_eq!(notes, ["a", "b", "c", "d"]);
        assert!(
            r.found
                .iter()
                .all(|&i| db.tables[0].records[i].values[&NAME] == "Zed")
        );
        // Value 32 001 has no key in the file (🔸 the limit).
        let mut db = crate::export::tests::repeating_sample();
        db.tables[0].fields[4].def.options[24..26].copy_from_slice(&u16::MAX.to_be_bytes());
        assert_eq!(repetitions(&db.tables[0].fields[4]), 65_535);
        let count = db.tables[0].records.len();
        let mut of = |n: usize| {
            let rows = vec![vec!["Note".into()], vec![vec!["a"; n].join("\u{1d}")]];
            import(&mut db, T, &[], rows, &opts(Format::Csv, Mode::Add)).map(|r| r.added.len())
        };
        assert_eq!(of(32_001), Err(TOO_MANY_REPETITIONS.into()));
        assert_eq!(of(32_000), Ok(1));
        assert_eq!(db.tables[0].records.len(), count + 1);
        // A row with empty match fields updates nothing.
        let mut db = sample();
        let all: Vec<usize> = (0..5).collect();
        let mode = Mode::Update {
            match_fields: vec!["Born".into()],
            add_remaining: false,
        };
        let rows = read_rows(Format::Csv, b"Born,City\r\n,Nowhere\r\n").unwrap();
        let r = import(&mut db, T, &all, rows, &opts(Format::Csv, mode)).unwrap();
        assert_eq!((r.updated.len(), r.skipped), (0, 1));
    }

    /// IO-02 §2.6: only a number cell is a day count or a time of day; a
    /// text cell of digits is stored as it is.
    #[test]
    fn excel_text_cells_stay_text() {
        let part = |n: &'static str, x: &str| (n, x.as_bytes().to_vec());
        let parts = [
            part(
                "[Content_Types].xml",
                r#"<Types><Override PartName="/xl/workbook.xml" ContentType="a.sheet.main+xml"/></Types>"#,
            ),
            part(
                "xl/workbook.xml",
                r#"<workbook><sheets><sheet name="A" r:id="r1"/></sheets></workbook>"#,
            ),
            part(
                "xl/_rels/workbook.xml.rels",
                r#"<R><Relationship Id="r1" Target="a.xml"/></R>"#,
            ),
            part(
                "xl/a.xml",
                r#"<worksheet><row r="1"><c t="str"><v>2024</v></c></row><row r="2"><c><v>43845</v></c></row><row r="3"><c t="str"><v>inf</v></c></row></worksheet>"#,
            ),
        ];
        let bytes = fmstore::xlsx::zip(&parts, (0, 0));
        let (rows, text_cells) = xlsx_cells(&bytes, None).unwrap();
        let mut db = sample();
        let mut o = opts(Format::Xlsx, Mode::Add);
        o.mapping = Mapping::ByOrder(vec!["Born".into()]);
        o.first_row_names = false;
        o.text_cells = text_cells;
        let had = db.tables[0].records.len();
        import(&mut db, T, &[], rows, &o).unwrap();
        let got: Vec<_> = db.tables[0].records[had..]
            .iter()
            .map(|r| r.values[&crate::tests::BORN].as_str())
            .collect();
        assert_eq!(got, ["2024", "1/15/2020", "inf"]);
        // In a file with a decimal comma, the text `0.5` is a half.
        db.locale.decimal = ',';
        o.mapping = Mapping::ByOrder(vec!["Amount".into(), "Note".into()]);
        o.text_cells = [(1, 0), (1, 1)].into();
        let had = db.tables[0].records.len();
        let row = vec!["0.5".to_string(), "0.50".into()];
        import(&mut db, T, &[], vec![row], &o).unwrap();
        let r = &db.tables[0].records[had].values;
        assert_eq!((r[&AMOUNT].as_str(), r[&NOTE].as_str()), ("0,5", "0.50"));
    }

    /// IO-06 through `fmstore::folderimport` on an in-memory folder:
    /// pictures by name then subfolders, the other kind skipped, embedded
    /// or by reference.
    #[test]
    fn folder_of_files() {
        use fmstore::runtime::MemFs;
        let dir = Path::new("/imp");
        let png = b"\x89PNG\r\n\x1a\n rest".to_vec();
        let mut fs = MemFs::default();
        for (p, b) in [
            ("/imp/b.png", png.clone()),
            ("/imp/a.png", png.clone()),
            ("/imp/t.txt", b"l1\r\nl2".to_vec()),
            ("/imp/sub/c.png", png.clone()),
        ] {
            fs.files.insert(p.into(), b);
        }
        let mut o = FolderOptions {
            subfolders: true,
            pictures: true,
            by_reference: false,
        };
        let src = read_folder(&fs, dir, o).unwrap();
        assert_eq!(src.rows[0], fmstore::folderimport::PICTURE_SOURCES);
        let names: Vec<&str> = src.rows[1..].iter().map(|r| r[1].as_str()).collect();
        assert_eq!(names, ["a.png", "b.png", "c.png"]);
        assert_eq!((src.skipped, src.pictures.len()), (1, 3));
        assert_eq!(src.rows[1][2], "file://imp/a.png");

        // The picture into a container field, the name and path as text.
        let mut db = sample();
        db.tables[0].fields[4] = crate::tests::field(NOTE, "Photo", 1, 6);
        let mut io = opts(Format::Tab, Mode::Add);
        io.mapping = Mapping::ByOrder(vec!["Photo".into(), "Name".into(), "City".into()]);
        io.pictures = src.pictures.clone();
        let r = import(&mut db, T, &[], src.rows.clone(), &io).unwrap();
        assert_eq!(r.added.len(), 3);
        let rec = r.found[0];
        let calc::Value::Container(p) = db.value(T, rec, NOTE) else {
            panic!("not a container");
        };
        assert_eq!((p.name.as_str(), p.data.as_slice()), ("a.png", &png[..]));
        assert_eq!(db.tables[0].records[rec].values[&NAME], "a.png");

        // Only a reference: `image:/` and the path.
        o.by_reference = true;
        let src = read_folder(&fs, dir, o).unwrap();
        assert!(src.pictures.is_empty());
        assert_eq!(src.rows[1][0], "image:/imp/a.png");

        // Text files; none in the subfolder (708); a missing folder (100).
        o.pictures = false;
        let src = read_folder(&fs, dir, o).unwrap();
        assert_eq!(src.rows[0], fmstore::folderimport::TEXT_SOURCES);
        assert_eq!(src.rows[1][..2], ["l1\rl2", "t.txt"]);
        assert_eq!(src.skipped, 3);
        // A file that is not UTF-8 is read as the import dialog reads one,
        // or in the character set asked for.
        fs.files.insert("/ansi/t.txt".into(), b"\xE9t\x8E".to_vec());
        let mut src = read_folder(&fs, Path::new("/ansi"), o).unwrap();
        assert_eq!(src.rows[1][0], "étŽ");
        src.read_as(Charset::MacRoman);
        assert_eq!(src.rows[1][0], "Èté");
        assert_eq!(read_folder(&fs, Path::new("/imp/sub"), o), Err(708));
        assert_eq!(read_folder(&fs, Path::new("/nope"), o), Err(100));
    }

    #[test]
    fn mapping_errors() {
        let mut db = sample();
        let rows = vec![vec!["x".to_string()]];
        let mut o = opts(Format::Csv, Mode::Add);
        o.first_row_names = false;
        assert!(import(&mut db, T, &[], rows.clone(), &o).is_err());
        o.mapping = Mapping::ByOrder(vec!["Nope".into()]);
        assert!(import(&mut db, T, &[], rows, &o).is_err());
    }

    /// An XML source of another grammar, turned into FMPXMLRESULT by a
    /// style sheet (for-each, value-of on attributes and children).
    #[test]
    fn xml_with_style_sheet() {
        let xml = r#"<?xml version="1.0"?>
<people>
  <person city="Paris"><name>Ann</name></person>
  <person city="Lyon"><name>Bob</name></person>
</people>"#;
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <FMPXMLRESULT xmlns="http://www.filemaker.com/fmpxmlresult">
      <METADATA>
        <FIELD NAME="Name"/>
        <FIELD NAME="City"/>
      </METADATA>
      <RESULTSET>
        <xsl:for-each select="people/person">
          <ROW>
            <COL><DATA><xsl:value-of select="name"/></DATA></COL>
            <COL><DATA><xsl:value-of select="@city"/></DATA></COL>
          </ROW>
        </xsl:for-each>
      </RESULTSET>
    </FMPXMLRESULT>
  </xsl:template>
</xsl:stylesheet>"#;
        let mut o = opts(Format::Xml, Mode::Add);
        o.stylesheet = Some(xsl.into());
        assert_eq!(
            read_source(&o, xml.as_bytes()).unwrap(),
            vec![
                vec!["Name", "City"],
                vec!["Ann", "Paris"],
                vec!["Bob", "Lyon"]
            ]
        );
        let mut db = sample();
        let rows = read_source(&o, xml.as_bytes()).unwrap();
        let rep = import(&mut db, T, &[], rows, &o).unwrap();
        assert_eq!(rep.added.len(), 2);
        // Not a style sheet, or not FMPXMLRESULT once transformed.
        o.stylesheet = Some("<x/>".into());
        assert!(read_source(&o, xml.as_bytes()).is_err());
        o.stylesheet = Some(xsl.replace("FMPXMLRESULT", "OTHER"));
        assert!(read_source(&o, xml.as_bytes()).is_err());
    }

    /// IO-03 v1.2 §2.4 (M04–M08): only FMPXMLRESULT is read. FMPDSORESULT
    /// and other vocabularies are 717, a malformed document 718 with the
    /// parser's line and column; values are kept as written; a COL with
    /// several DATA keeps them as repetitions.
    #[test]
    fn xml_grammar_and_errors() {
        let dso = br#"<FMPDSORESULT><ROW><Name>Ann</Name></ROW></FMPDSORESULT>"#;
        assert_eq!(xml_rows(dso).unwrap_err().code(), 717);
        assert_eq!(xml_rows(b"<root><item/></root>").unwrap_err().code(), 717);
        let bad = "<FMPXMLRESULT><METADATA><FIELD NAME=\"t\">\n</METADATA></FMPXMLRESULT>";
        let e = xml_rows(bad.as_bytes()).unwrap_err();
        assert_eq!(e.code(), 718);
        assert!(
            e.alert().starts_with("Erreur d'analyse XML : "),
            "{}",
            e.alert()
        );
        assert_eq!(xml_rows(b"").unwrap_err().code(), 718);
        assert_eq!(
            read_rows(Format::Xml, dso).unwrap_err(),
            fmstore::xmlimport::GRAMMAR_ALERT
        );
        let ok = "<FMPXMLRESULT><METADATA><FIELD NAME=\"zz\"/><FIELD NAME=\"Amount\"/></METADATA>\
            <RESULTSET><ROW><COL><DATA>A</DATA><DATA>r2</DATA></COL><COL><DATA>1.5</DATA></COL></ROW>\
            </RESULTSET></FMPXMLRESULT>";
        let rows = xml_rows(ok.as_bytes()).unwrap();
        assert_eq!(rows, [vec!["zz", "Amount"], vec!["A\u{1d}r2", "1.5"]]);
    }
}
