//! Export Records: a found set, in its sort order, with a chosen list of
//! fields (related fields included), as comma-separated text, tab-separated
//! text, Merge, FMPXMLRESULT XML, HTML table, Excel `.xlsx`, dBASE DBF, a
//! new FileMaker Pro file or JSON.
//!
//! Output conventions follow FileMaker's: in CSV, tab and Merge files a
//! return inside a field becomes a vertical tab (0x0B), and the values of
//! a repeating field are joined with the group separator (0x1D). In CSV,
//! tab and Excel each related record after the first adds a line
//! ([`Export::lines`]); Merge joins them with the group separator (🔸).
//! Records end with CR LF. Text is in the
//! chosen character set (UTF-8 by default). A container exports as its file
//! name (embedded) or its path (stored by reference).

use std::ops::Range;

use calc::Value;
use fmp12::layouts::LayoutObject;
use fmp12::schema::{DataType, FieldKind};

use crate::charset::{self, Charset};
use crate::{Database, rep_key, repetitions, stored_text};

/// Value separator for repetitions and related records (ASCII GS).
pub const GROUP_SEPARATOR: char = '\u{1D}';
/// What a return inside a field becomes in text exports (ASCII VT).
pub const VERTICAL_TAB: char = '\u{0B}';

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Format {
    /// Comma-separated text (`.csv`).
    #[default]
    Csv,
    /// Tab-separated text (`.tab`, `.txt`).
    Tab,
    /// Merge (`.mer`): a row of field names first, values separated by `;`
    /// (IO-01).
    Merge,
    /// FMPXMLRESULT (`.xml`).
    Xml,
    /// Excel workbook (`.xlsx`).
    Xlsx,
    /// JSON array of records (a BaseCraft extra).
    Json,
    /// HTML table (`.htm`): a header row of field names, one row per record.
    Html,
    /// dBASE III DBF (`.dbf`).
    Dbf,
    /// A new FileMaker Pro file (`.fmp12`) with one table of the exported fields.
    Fmp12,
}

impl Format {
    /// Format from a name or file extension (`csv`, `tab`, `txt`, `mer`,
    /// `xml`, `xlsx`, `json`) or a path ending with one.
    pub fn from_name(s: &str) -> Option<Format> {
        let ext = s.rsplit('.').next().unwrap_or(s).to_ascii_lowercase();
        Some(match ext.as_str() {
            "csv" => Format::Csv,
            "tab" | "txt" | "tsv" => Format::Tab,
            "mer" | "merge" => Format::Merge,
            "xml" | "fmpxmlresult" => Format::Xml,
            "xlsx" | "excel" => Format::Xlsx,
            "json" => Format::Json,
            "htm" | "html" => Format::Html,
            "dbf" => Format::Dbf,
            "fmp12" => Format::Fmp12,
            _ => return None,
        })
    }
}

/// One exported field: a field of the context occurrence or of a related one.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// Table occurrence the field is seen through.
    pub to: u32,
    pub table: u32,
    pub field: u32,
    /// `Field`, or `Occurrence::Field` for a related field.
    pub name: String,
    pub data_type: DataType,
    /// A summary field's « by G » column: the sort field G.
    pub by: Option<u32>,
}

/// `Get ( LastError )` of an export with no field.
pub const NO_FIELD: u32 = 410;

/// The name of a summary field's column « by G » of table `t`. 🔸 As IOX-D1
/// R8 recommends in English.
pub fn name_by(db: &Database, t: &crate::Table, name: String, by: Option<u32>) -> String {
    let field = |g: u32| match g >> 16 {
        0 => t.field(g),
        to => db.table_of(to)?.field(g & 0xFFFF),
    };
    match by.and_then(field) {
        Some(g) => format!("{name} by {}", g.name),
        None => name,
    }
}

/// Resolves `Field` and `Occurrence::Field` names from occurrence `to`.
/// No names: every field of the occurrence's table, in definition order.
pub fn columns(db: &Database, to: u32, names: &[String]) -> Result<Vec<Column>, String> {
    let base = db
        .table_of(to)
        .ok_or_else(|| format!("no table occurrence {to}"))?;
    if names.is_empty() {
        return Ok(base
            .fields
            .iter()
            .map(|f| Column {
                to,
                table: base.id,
                field: f.id,
                name: f.name.clone(),
                data_type: f.data_type,
                by: None,
            })
            .collect());
    }
    names
        .iter()
        .map(|n| {
            let (occ, fname) = match n.split_once("::") {
                Some((o, f)) => {
                    let occ = db
                        .occurrences
                        .iter()
                        .find(|x| x.name.eq_ignore_ascii_case(o))
                        .ok_or_else(|| format!("no table occurrence named {o:?}"))?;
                    (occ.id, f)
                }
                None => (to, n.as_str()),
            };
            let t = db.table_of(occ).ok_or("occurrence without a table")?;
            let f = t
                .field_by_name(fname)
                .ok_or_else(|| format!("no field {fname:?} in table {:?}", t.name))?;
            let name = if occ == to {
                f.name.clone()
            } else {
                format!(
                    "{}::{}",
                    db.occurrences
                        .iter()
                        .find(|x| x.id == occ)
                        .map_or("", |x| &x.name),
                    f.name
                )
            };
            Ok(Column {
                to: occ,
                table: t.id,
                field: f.id,
                name,
                data_type: f.data_type,
                by: None,
            })
        })
        .collect()
}

/// Values of `field` of occurrence `field_to` for record `record` seen from
/// occurrence `from`: one value for the record's own field or a global one,
/// one per related record otherwise. Summary fields summarize `found`
/// (running ones up to the record), a related one the related records. A value the account may not see is empty (🔸 FileMaker's
/// own output is not in the specs). `found` is sorted by the fields `sort`.
pub fn values_through(
    db: &Database,
    from: u32,
    record: usize,
    field_to: u32,
    field: u32,
    (found, sort): (&[usize], &[crate::SortedBy]),
) -> Vec<Value> {
    let Some(t) = db.table_of(field_to) else {
        return Vec::new();
    };
    if field_to == from {
        if !db.can_see(t.id, record, field) {
            return vec![Value::empty()];
        }
        let summary = t.field(field).is_some_and(|f| f.kind == FieldKind::Summary);
        return vec![if summary {
            crate::summary_at(db, t.id, field, record, found, sort)
        } else {
            db.number_kept(t.id, record, field, 1, None)
        }];
    }
    if t.is_global(field) {
        // The table's one value, whatever the related records.
        let v = db.shown_value(t.id, 0, field, 1, None);
        return vec![v.unwrap_or_else(Value::empty)];
    }
    let related = db.related(from, record, field_to);
    if t.field(field).is_some_and(|f| f.kind == FieldKind::Summary) {
        // That of the related records, not of the whole table.
        let v = crate::summarize(db, t.id, field, &related, &related);
        let seen = |&r: &usize| db.can_see(t.id, r, field);
        let shown = |r| if seen(r) { v.clone() } else { Value::empty() };
        return related.iter().map(shown).collect();
    }
    related
        .into_iter()
        .map(|r| {
            db.shown_value(t.id, r, field, 1, None)
                .unwrap_or_else(Value::empty)
        })
        .collect()
}

/// Export Records' options, as its dialog and the script step's stored
/// options give them: what [`export`] needs besides the database.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Options {
    pub format: Format,
    /// Output file character set (CSV, tab, Merge, DBF).
    pub charset: Charset,
    /// "Apply current layout's data formatting".
    pub formatted: bool,
    /// `Field` or `Occurrence::Field` names, in export order; empty: every
    /// field of the context table.
    pub fields: Vec<String>,
    /// "Group by" fields (sort fields of the context table, outermost first).
    pub group_by: Vec<String>,
    /// The fields the found set is sorted by ([`Export::sort`]).
    pub sort: Vec<crate::SortedBy>,
}

/// The *Options Excel* (IO-02 §2.1), their calculations evaluated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excel {
    /// « Utiliser noms de rub. en noms de col. pour 1re ligne ».
    pub names_row: bool,
    /// Empty: `Sheet1`.
    pub sheet: String,
    pub title: String,
    pub subject: String,
    pub author: String,
}

impl Default for Excel {
    fn default() -> Self {
        Excel {
            names_row: true,
            sheet: String::new(),
            title: String::new(),
            subject: String::new(),
            author: String::new(),
        }
    }
}

/// Exports `found` (in sort order) of occurrence `to` with `opts`; `layout`
/// is the current layout's id (its field formats, when `opts.formatted`).
pub fn export(
    db: &Database,
    to: u32,
    found: &[usize],
    layout: Option<u32>,
    file_name: &str,
    opts: &Options,
) -> Result<Vec<u8>, String> {
    let cols = columns(db, to, &opts.fields)?;
    let table = db
        .table_of(to)
        .ok_or_else(|| format!("no table occurrence {to}"))?;
    let group: Vec<u32> = opts
        .group_by
        .iter()
        .map(|n| {
            table
                .field_by_name(n)
                .map(|f| f.id)
                .ok_or_else(|| format!("no field {n:?} in table {:?}", table.name))
        })
        .collect::<Result<_, String>>()?;
    Export {
        db,
        to,
        found,
        columns: &cols,
        formatted: opts.formatted,
        file_name,
        group_by: &group,
        sort: &opts.sort,
        charset: opts.charset,
        layout,
    }
    .write(opts.format)
}

/// An export job: what Export Records takes besides the format.
#[derive(Clone)]
pub struct Export<'a> {
    pub db: &'a Database,
    /// Context table occurrence (the layout's).
    pub to: u32,
    /// Found set, in sort order (record indexes).
    pub found: &'a [usize],
    pub columns: &'a [Column],
    /// "Apply current layout's data formatting": values as the field
    /// objects of `layout` format them (number, date, time formats), other
    /// values in the file's formats, instead of as stored.
    pub formatted: bool,
    /// File name for FMPXMLRESULT's `DATABASE NAME`.
    pub file_name: &'a str,
    /// The ticked "Group by" fields: a row per group ([`Self::rows`]).
    pub group_by: &'a [u32],
    /// The fields `found` is sorted by, outermost first; empty when it is
    /// not: where running totals restart and a subtotaled fraction's group
    /// (FND-06 §2.4).
    pub sort: &'a [crate::SortedBy],
    /// Output file character set (CSV, tab, Merge, DBF).
    pub charset: Charset,
    /// Current layout (its id): its field objects' data formats.
    pub layout: Option<u32>,
}

impl Export<'_> {
    /// Text of every cell: rows × columns × values. A repeating field's
    /// empty repetitions at the end are left out.
    pub fn cells(&self) -> Vec<Vec<Vec<String>>> {
        self.cells_with(false)
    }

    /// The groups of `found` by sort field `by`: a new one where it or a
    /// field before it in the sort changes, ticked or not (IOX-D1 R6).
    /// `None`: `found` is not sorted by it.
    fn groups_of(&self, by: u32) -> Option<Vec<Range<usize>>> {
        let last = self.sort.iter().position(|k| k.id() == by)?;
        let table = self.db.table_of(self.to).map_or(0, |t| t.id);
        let fields = &self.sort[..=last];
        Some(crate::groups(self.db, table, self.found, fields))
    }

    /// Where each row's record is in `found`: a row per record, or per
    /// group of the ticked field that comes last in the sort. A ticked
    /// field that is not in the sort does not count (R7).
    fn rows(&self) -> (Vec<usize>, bool) {
        let place = |f: &u32| self.sort.iter().position(|k| k.id() == *f);
        let finest = self.group_by.iter().filter_map(place).max();
        match finest.and_then(|i| self.groups_of(self.sort[i].id())) {
            Some(g) => (g.iter().map(|g| g.start).collect(), true),
            None => ((0..self.found.len()).collect(), false),
        }
    }

    /// Record exported on each row (a group's first record when grouped).
    fn row_records(&self) -> Vec<usize> {
        self.rows().0.iter().map(|&i| self.found[i]).collect()
    }

    /// `all_reps`: every repetition of a repeating field, empty ones included.
    fn cells_with(&self, all_reps: bool) -> Vec<Vec<Vec<String>>> {
        let sums = crate::Summaries::default();
        let row = |r: usize| -> Vec<Vec<String>> {
            self.columns
                .iter()
                .map(|c| self.texts(r, c, all_reps, &sums))
                .collect()
        };
        let (rows, grouped) = self.rows();
        // Grouped: one row per group, with the values of its first record;
        // summary fields hold the grand total on the first row only, or
        // their group's value on its first row (« summary by G »).
        let by: Vec<_> = (self.columns.iter())
            .map(|c| c.by.map(|g| self.groups_of(g).unwrap_or_default()))
            .collect();
        let cells = rows.iter().enumerate().map(|(i, &at)| {
            let mut cells = row(self.found[at]);
            for ((c, by), cell) in self.columns.iter().zip(&by).zip(&mut cells) {
                let group = match by {
                    Some(groups) => (groups.binary_search_by_key(&at, |g| g.start).ok())
                        .map(|i| groups[i].clone()),
                    None if grouped => (i == 0).then_some(0..self.found.len()),
                    None => continue,
                };
                if !self.summary(c) || !self.db.can_see(c.table, self.found[at], c.field) {
                    continue;
                }
                *cell = vec![group.map_or(String::new(), |g| {
                    let (group, sort) = match by {
                        Some(_) => (&self.found[g], self.sort),
                        None => (self.found, &[][..]),
                    };
                    let at = (c.table, c.field);
                    let v = crate::summarize_sorted(self.db, at.0, at.1, group, self.found, sort);
                    stored_text(&v, &self.db.locale)
                })];
            }
            cells
        });
        cells.collect()
    }

    /// Whether a column is a summary field of the context table.
    fn summary(&self, c: &Column) -> bool {
        let t = self.db.table(c.table).filter(|_| c.to == self.to);
        (t.and_then(|t| t.field(c.field))).is_some_and(|f| f.kind == FieldKind::Summary)
    }

    /// [`values_through`] for a column, its summaries kept in `sums`.
    fn through(&self, record: usize, c: &Column, sums: &crate::Summaries) -> Vec<Value> {
        if self.summary(c) {
            return vec![sums.at(self.db, (c.table, c.field), record, self.found, self.sort)];
        }
        let set = (self.found, self.sort);
        values_through(self.db, self.to, record, c.to, c.field, set)
    }

    /// The data format of the current layout's first object showing the
    /// column's field, when the export applies the layout's formatting.
    fn layout_format(&self, c: &Column) -> Option<&fmp12::formats::Format> {
        if !self.formatted {
            return None;
        }
        let l = self.db.layouts.iter().find(|l| Some(l.id) == self.layout)?;
        l.objects
            .iter()
            .find(|o| {
                o.format.is_some()
                    && o.field.is_some_and(|(to, f, _)| {
                        (to & 0xFFF) as u32 == c.to && f as u32 == c.field
                    })
            })?
            .format
            .as_ref()
    }

    /// Whether a column is a repeating field of the context table.
    fn repeating(&self, c: &Column) -> bool {
        c.to == self.to
            && self
                .db
                .table(c.table)
                .and_then(|t| t.field(c.field))
                .is_some_and(|f| repetitions(f) > 1)
    }

    fn texts(
        &self,
        record: usize,
        c: &Column,
        all_reps: bool,
        sums: &crate::Summaries,
    ) -> Vec<String> {
        let loc = &self.db.locale;
        let fmt = self.layout_format(c);
        let text = |v: &Value| match fmt.and_then(|f| crate::format::apply(f, v, loc)) {
            Some((s, _)) => s,
            None if self.formatted => stored_text(crate::as_number(v), loc),
            None => stored_text(v, loc),
        };
        let through = || self.through(record, c, sums);
        let (Some(t), true) = (self.db.table(c.table), c.to == self.to) else {
            return through().iter().map(text).collect();
        };
        let Some(f) = t.field(c.field) else {
            return vec![String::new()];
        };
        if !self.db.can_see(c.table, record, c.field) {
            let n = if all_reps { repetitions(f) } else { 1 };
            return vec![String::new(); n as usize];
        }
        // Unformatted, a normal field exports as stored (a container as
        // its file name or path).
        let raw =
            !self.formatted && f.kind == FieldKind::Normal && f.data_type != DataType::Container;
        let mut out: Vec<String> = (1..=repetitions(f))
            .map(|n| {
                if raw {
                    return t
                        .raw(record, rep_key(c.field, n))
                        .cloned()
                        .unwrap_or_default();
                }
                let v = if n == 1 {
                    through().into_iter().next().unwrap_or_else(Value::empty)
                } else {
                    self.db.number_kept(c.table, record, c.field, n, None)
                };
                text(&v)
            })
            .collect();
        if !all_reps {
            while out.len() > 1 && out.last().is_some_and(|s| s.is_empty()) {
                out.pop();
            }
        }
        out
    }

    /// The exported file. Fails for a DBF export beyond the format's limits
    /// and when the new FileMaker file cannot be built.
    pub fn write(&self, format: Format) -> Result<Vec<u8>, String> {
        let enc = |s: String| charset::encode(&s, self.charset);
        Ok(match format {
            Format::Csv => enc(self.text(fmstore::textio::Format::Csv)),
            Format::Merge => enc(self.text(fmstore::textio::Format::Merge)),
            Format::Tab => enc(self.text(fmstore::textio::Format::Tab)),
            Format::Xml => self.xml().into_bytes(),
            Format::Json => self.json().into_bytes(),
            Format::Xlsx => self.xlsx(&Excel::default()),
            Format::Html => self.html(),
            Format::Dbf => self.dbf()?,
            Format::Fmp12 => self.fmp12()?,
        })
    }

    /// dBASE DBF: the first repetition of each field, a row more per related
    /// record after the first ([`Self::lines`]), never formatted (FileMaker
    /// dims "Apply current layout's data formatting" for it).
    fn dbf(&self) -> Result<Vec<u8>, String> {
        let cols: Vec<(String, DataType)> = self
            .columns
            .iter()
            .map(|c| (c.name.clone(), c.data_type))
            .collect();
        let rows = self.lines(first).into_iter();
        let rows: Vec<Vec<String>> = rows
            .map(|r| r.into_iter().map(Option::unwrap_or_default).collect())
            .collect();
        crate::dbf::write(&cols, &rows, &self.db.locale, self.charset)
    }

    /// A new FileMaker Pro file: one table named after the context table,
    /// one field per column (its type; a repeating field keeps its
    /// repetitions; a related field named `Occurrence_Field`), one record
    /// per row, a related record after the first having its own, as in
    /// [`Self::lines`]. Global fields become normal fields, as FileMaker
    /// documents.
    // ponytail: the new file's layout shows no field objects (the file
    // builder does not place them); they can be added in Layout mode.
    fn fmp12(&self) -> Result<Vec<u8>, String> {
        use fmp12::schema_edit::{Editor, FieldSpec, new_file};
        let name = self
            .db
            .table_of(self.to)
            .map_or("Export".to_string(), |t| t.name.clone());
        let bytes = new_file(&name).map_err(|e| e.to_string())?;
        let file = fmp12::File::from_bytes(bytes).map_err(|e| e.to_string())?;
        let mut ed = Editor::open(&file).map_err(|e| e.to_string())?;
        let table = ed.table_id(&name).ok_or("the new file has no table")?;
        let mut ids = Vec::new();
        for c in self.columns {
            let mut spec = FieldSpec::new(&c.name.replace("::", "_"), c.data_type);
            if self.repeating(c) {
                spec.storage.repetitions = self
                    .db
                    .table(c.table)
                    .and_then(|t| t.field(c.field))
                    .map_or(1, |f| repetitions(f) as u16);
            }
            ids.push(ed.add_field(table, &spec).map_err(|e| e.to_string())?);
        }
        let file = fmp12::File::from_bytes(ed.finish().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let mut out = Database::load(&file).map_err(|e| e.to_string())?;
        let ti = out
            .tables
            .iter()
            .position(|t| t.id == table)
            .ok_or("the new file has no table")?;
        let grouped = self.rows().1;
        let set = (self.found, self.sort);
        for (&r, row) in self.row_records().iter().zip(self.plain().cells_with(true)) {
            let own = |c: &Column| c.to == self.to;
            let columns = self.columns.iter().zip(&ids).zip(&row);
            let related = columns.clone().filter(|((c, _), _)| !own(c));
            let lines = match related.map(|(_, texts)| texts.len()).max() {
                Some(n) if !grouped => n.max(1),
                _ => 1,
            };
            // The files of the related containers, read once.
            let files: Vec<Vec<Value>> = (self.columns.iter())
                .map(|c| match c.data_type {
                    DataType::Container if !own(c) => {
                        values_through(self.db, self.to, r, c.to, c.field, set)
                    }
                    _ => Vec::new(),
                })
                .collect();
            for line in 0..lines {
                let nr = out.tables[ti].new_record();
                for (((c, &id), texts), files) in columns.clone().zip(&files) {
                    // Own fields on the first line only, all repetitions.
                    let values = match own(c) {
                        true if line > 0 => 0..0,
                        true => 0..if self.repeating(c) { texts.len() } else { 1 },
                        false => line..line + 1,
                    };
                    for (rep, i) in (1..).zip(values) {
                        let Some(s) = texts.get(i) else { continue };
                        let v = match (c.data_type, own(c)) {
                            (DataType::Container, true) => self
                                .db
                                .shown_value(c.table, r, c.field, rep, None)
                                .unwrap_or_else(Value::empty),
                            (DataType::Container, false) => {
                                files.get(i).cloned().unwrap_or_else(Value::empty)
                            }
                            _ => {
                                let loc = &self.db.locale;
                                crate::with_text(crate::typed_in(s, c.data_type, loc), s, loc)
                            }
                        };
                        if v.is_empty() {
                            continue;
                        }
                        let text = out.store_value(table, id, &v);
                        out.tables[ti].records[nr]
                            .values
                            .insert(rep_key(id, rep), text);
                    }
                }
            }
        }
        out.save(&file).map_err(|e| e.to_string())
    }

    /// HTML table as FileMaker writes it (ISO-8859-1, CR LF): a row of
    /// field names, one row per record and per related record after the
    /// first; returns become `<BR>` and an empty
    /// value is `<BR>`. Characters outside Latin-1 become `&#n;`.
    fn html(&self) -> Vec<u8> {
        let cell = |s: &str| {
            let mut out = String::new();
            for c in s.chars() {
                match c {
                    '&' => out.push_str("&amp;"),
                    '<' => out.push_str("&lt;"),
                    '>' => out.push_str("&gt;"),
                    '"' => out.push_str("&quot;"),
                    '\r' | '\n' => out.push_str("<BR>"),
                    c if (c as u32) > 0xFF => out.push_str(&format!("&#{};", c as u32)),
                    c => out.push(c),
                }
            }
            out
        };
        let mut out = String::from(
            "<HTML>\r\n<HEAD><META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html;CHARSET=ISO-8859-1\"></HEAD>\r\n<BODY><TABLE BORDER=1>\r\n<TR>\r\n",
        );
        for c in self.columns {
            out.push_str(&format!("<TH>{}</TH>\r\n", cell(&c.name)));
        }
        out.push_str("</TR>\r\n");
        // A repeating field: a nested table, one column per value.
        let own = |v: Vec<String>| match v.as_slice() {
            [one] => one.clone(),
            v => {
                let tds: String = v.iter().map(|x| format!("<TD>{x}</TD>")).collect();
                format!("<TABLE><TR>{tds}</TR></TABLE>")
            }
        };
        let mut cells = self.cells();
        for v in cells.iter_mut().flatten().flatten() {
            *v = cell(v);
        }
        for row in self.expand(cells, own) {
            out.push_str("<TR>\r\n");
            for v in row {
                let v = v.filter(|v| !v.is_empty());
                out.push_str(&format!("<TD>{}</TD>\r\n", v.as_deref().unwrap_or("<BR>")));
            }
            out.push_str("</TR>\r\n");
        }
        out.push_str("</TABLE></BODY></HTML>\r\n");
        // Latin-1: every char is below 0x100 here.
        out.chars().map(|c| c as u32 as u8).collect()
    }

    /// Tab, CSV or merge text through fmstore's writer (IO-01): values
    /// unformatted, as the spec writes them whatever the layout option;
    /// repetitions joined with the group separator, beyond the spec's
    /// repetition 1. Merge joins related records too: IO-01 v1.4 gives
    /// their lines for tab and CSV only (🔸).
    fn text(&self, format: fmstore::textio::Format) -> String {
        let names: Vec<String> = self.columns.iter().map(|c| c.name.clone()).collect();
        let gs = GROUP_SEPARATOR.to_string();
        let join = |v: Vec<String>| v.join(&gs);
        let rows = match format {
            fmstore::textio::Format::Merge => (self.plain().cells().into_iter())
                .map(|r| r.into_iter().map(|v| Some(join(v))).collect())
                .collect(),
            _ => self.lines(join),
        };
        fmstore::textio::write_text(&names, &rows, format)
    }

    /// The same export, values as stored.
    fn plain(&self) -> Self {
        Export {
            formatted: false,
            ..self.clone()
        }
    }

    /// The lines of an Excel, tab or CSV export (IO-02 v1.4 §2.3.1, IO-01
    /// v1.4 §2.2.1): each record's, `own` making one text of a field's
    /// repetitions, then one more per related record after the first.
    fn lines(&self, own: impl Fn(Vec<String>) -> String) -> Vec<Vec<Option<String>>> {
        self.expand(self.plain().cells(), own)
    }

    /// The lines of `cells`. Grouped, a related field gives its first value
    /// only (IOX-D1 R6).
    fn expand(
        &self,
        cells: Vec<Vec<Vec<String>>>,
        own: impl Fn(Vec<String>) -> String,
    ) -> Vec<Vec<Option<String>>> {
        let grouped = self.rows().1;
        let line = |r: Vec<Vec<String>>| {
            let mut related = Vec::new();
            let cells = self.columns.iter().zip(r).enumerate();
            let cells = cells.map(|(i, (c, mut v))| match c.to == self.to {
                true => own(v),
                false => {
                    v.truncate(if grouped { 1 } else { usize::MAX });
                    related.push((i, v));
                    String::new()
                }
            });
            let cells = cells.collect();
            fmstore::textio::related_rows(cells, related)
        };
        cells.into_iter().flat_map(line).collect()
    }

    /// FMPXMLRESULT through fmstore's writer (IO-03): values unformatted,
    /// `LAYOUT` the current layout's name only with its formatting.
    /// Beyond the spec's repetition 1: one `DATA` per repetition or
    /// related record, `MAXREPEAT` and `EMPTYOK` from the field.
    fn xml(&self) -> String {
        self.xml_in(fmstore::textio::Grammar::Result)
    }

    /// The XML of a stored step's grammar (IO-03 §2.1).
    pub fn xml_in(&self, g: fmstore::textio::Grammar) -> String {
        use fmstore::textio::{XmlField, XmlMeta, XmlRow};
        let table = self.db.table_of(self.to);
        let layout = match self.formatted {
            true => self
                .db
                .layouts
                .iter()
                .find(|l| Some(l.id) == self.layout)
                .filter(|l| self.db.layout_access(l.id) != fmp12::security::NO_ACCESS)
                .map_or("", |l| l.name.as_str()),
            false => "",
        };
        let fields: Vec<XmlField> = self
            .columns
            .iter()
            .map(|c| {
                let def = self.db.table(c.table).and_then(|t| t.field(c.field));
                XmlField {
                    name: c.name.clone(),
                    ty: store_type(c.data_type),
                    empty_ok: def.is_none_or(|f| !f.def.validation().not_empty),
                    max_repeat: def.map_or(1, |f| u32::from(f.def.max_repetitions().max(1))),
                }
            })
            .collect();
        let plain = Export {
            formatted: false,
            ..self.clone()
        };
        let rows: Vec<XmlRow> = self
            .row_records()
            .iter()
            .zip(plain.cells_with(true))
            .map(|(&r, cols)| XmlRow {
                id: table.and_then(|t| t.records.get(r)).map_or(0, |x| x.id),
                mod_id: table
                    .and_then(|t| t.records.get(r))
                    .map_or(0, |x| x.modifications),
                cols,
            })
            .collect();
        let meta = XmlMeta {
            database: self.file_name,
            layout,
        };
        let total = table.map_or(0, |t| t.records.len());
        let loc = crate::format::elements(&self.db.locale);
        match g {
            fmstore::textio::Grammar::Dso => {
                fmstore::textio::write_dsoresult(&meta, &fields, &rows)
            }
            fmstore::textio::Grammar::Result => {
                fmstore::textio::write_xmlresult(&meta, loc, total, &fields, &rows)
            }
        }
    }

    fn json(&self) -> String {
        let value = |c: &Column, v: &str| {
            let numeric = c.data_type == DataType::Number && is_json_number(v);
            if numeric {
                v.to_string()
            } else {
                json_string(v)
            }
        };
        let rows: Vec<String> = self
            .cells()
            .into_iter()
            .map(|row| {
                let fields: Vec<String> = self
                    .columns
                    .iter()
                    .zip(row)
                    .map(|(c, vals)| {
                        let v = if c.to == self.to && vals.len() == 1 {
                            value(c, &vals[0])
                        } else {
                            let items: Vec<String> = vals.iter().map(|v| value(c, v)).collect();
                            format!("[{}]", items.join(","))
                        };
                        format!("{}:{v}", json_string(&c.name))
                    })
                    .collect();
                format!("{{{}}}", fields.join(","))
            })
            .collect();
        format!("[{}]\n", rows.join(",\n"))
    }

    /// Excel through fmstore's writer (IO-02): a row of field names, then
    /// each record's row (repetition 1), with a further row per related
    /// record after the first ([`Self::lines`]), unformatted, typed by the
    /// field in the file's locale preset.
    pub fn xlsx(&self, x: &Excel) -> Vec<u8> {
        self.sheet(x, self.lines(first))
    }

    /// Save Records as Excel (IO-02 §2.5): one column per field object,
    /// `portals` the portal each is in. A related field outside a portal
    /// gives its first value. A portal gives a row per row of its own
    /// ([`Self::portal_rows`]), two portals side by side, and each field in
    /// it what that row shows ([`Database::row_value`]): a field of the
    /// layout's own table is repeated on every one (v1.5 §2.5.2). `listed`:
    /// the records a portal on the layout's own occurrence lists.
    pub fn layout_xlsx(
        &self,
        x: &Excel,
        portals: &[Option<&LayoutObject>],
        listed: &[usize],
    ) -> Vec<u8> {
        let (db, plain) = (self.db, self.plain());
        let sums = crate::Summaries::default();
        let table = db.table_of(self.to).map_or(0, |t| t.id);
        let mut each: Vec<&LayoutObject> = Vec::new();
        for p in portals.iter().flatten() {
            if each.iter().all(|e| e.id != p.id) {
                each.push(p);
            }
        }
        let row = |&record: &usize| {
            let rows: Vec<(u32, Vec<usize>)> = (each.iter())
                .map(|p| self.portal_rows(p, record, listed))
                .collect();
            let mut related = Vec::new();
            let mut own = vec![String::new(); self.columns.len()];
            for (i, (c, p)) in self.columns.iter().zip(portals).enumerate() {
                let Some(n) = p.and_then(|p| each.iter().position(|e| e.id == p.id)) else {
                    own[i] = first(plain.texts(record, c, false, &sums));
                    continue;
                };
                let (to, rows) = &rows[n];
                let set = crate::FoundSet {
                    table,
                    records: if *to == self.to { listed } else { self.found },
                    sort: self.sort,
                };
                let value = |&r: &usize| {
                    let drawn = &db.windows.drawn;
                    drawn.set((self.to, Some(record)), (*to, Some(r)));
                    let v = db.row_value(*to, r, c.to, c.field, set);
                    drawn.clear();
                    v.map_or(String::new(), |v| stored_text(&v, &db.locale))
                };
                // The same on every row: summed once, not once per row.
                let same = *to != self.to
                    && (c.to == *to || c.to == self.to)
                    && (db.table(c.table).and_then(|t| t.field(c.field)))
                        .is_some_and(|f| f.kind == FieldKind::Summary)
                    && !db.limits_view(c.table);
                let values = match rows.first().filter(|_| same) {
                    Some(r) => vec![value(r); rows.len()],
                    None => rows.iter().map(value).collect(),
                };
                related.push((i, values));
            }
            fmstore::textio::related_rows(own, related)
        };
        self.sheet(x, self.found.iter().flat_map(row).collect())
    }

    /// The occurrence of portal `o` and its records exported with `record`,
    /// by its filter and sort: every one, whatever rows it shows. 🔸 A
    /// deliberate difference: without a scroll bar FileMaker sometimes
    /// leaves some out, by a rule not known (IO-02 v1.5.1 §2.5.2, X26: 3,
    /// 20 or 21 of 21); a row too many is seen, a missing one is not.
    /// 🔸 A portal on the layout's own occurrence lists the found set:
    /// with several records exported each gives itself there, not the
    /// whole set again.
    fn portal_rows(&self, o: &LayoutObject, record: usize, listed: &[usize]) -> (u32, Vec<usize>) {
        let to = o.portal.map_or(self.to, |p| (p.0 & 0xFFF) as u32);
        let mut rows = match to == self.to {
            true if self.found.len() > 1 => vec![record],
            true => listed.to_vec(),
            false => self.db.related(self.to, record, to),
        };
        self.db
            .filter_portal(o, to, (self.to, Some(record)), &mut rows);
        (to, rows)
    }

    /// The workbook of `rows`, under the columns' names.
    fn sheet(&self, x: &Excel, rows: Vec<Vec<Option<String>>>) -> Vec<u8> {
        let fields: Vec<(String, fmstore::fields::DataType)> = self
            .columns
            .iter()
            .map(|c| (c.name.clone(), store_type(c.data_type)))
            .collect();
        let rows: Vec<Vec<String>> = (rows.into_iter())
            .map(|r| r.into_iter().map(Option::unwrap_or_default).collect())
            .collect();
        let meta = fmstore::xlsx::XlsxMeta {
            names_row: x.names_row,
            sheet: x.sheet.clone(),
            title: x.title.clone(),
            subject: x.subject.clone(),
            author: x.author.clone(),
            utc: fmstore::xlsx::utc_now(),
        };
        let loc = crate::format::elements(&self.db.locale);
        fmstore::xlsx::xlsx_file(&fields, &rows, loc, &meta)
    }
}

/// The first of a field's values: an Excel cell holds one.
fn first(values: Vec<String>) -> String {
    values.into_iter().next().unwrap_or_default()
}

/// fmstore's type of a field type (another type as text).
pub(crate) fn store_type(dt: DataType) -> fmstore::fields::DataType {
    use fmstore::fields::DataType as S;
    match dt {
        DataType::Number => S::Number,
        DataType::Date => S::Date,
        DataType::Time => S::Time,
        DataType::Timestamp => S::Timestamp,
        DataType::Container => S::Container,
        _ => S::Text,
    }
}

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `-?digits[.digits]`, without leading zeros: valid as a JSON number.
fn is_json_number(s: &str) -> bool {
    let d = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = d.split_once('.').unwrap_or((d, "0"));
    let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    digits(int) && digits(frac) && (int == "0" || !int.starts_with('0'))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tests::{AMOUNT, T, sample};

    fn run(format: Format, names: &[&str], formatted: bool) -> String {
        let db = sample();
        let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let cols = columns(&db, T, &names).unwrap();
        let found = [0, 1, 2];
        let e = Export {
            db: &db,
            to: T,
            found: &found,
            columns: &cols,
            formatted,
            file_name: "People.fmp12",
            group_by: &[],
            sort: &[],
            charset: Default::default(),
            layout: None,
        };
        String::from_utf8(e.write(format).unwrap()).unwrap()
    }

    #[test]
    fn text_formats() {
        let cases: [(Format, &[&str], &str); 6] = [
            (
                Format::Csv,
                &["Name", "Amount"],
                "\"Ada\",\"10\"\r\n\"Bob \"\"B\"\"\",\"20\"\r\n\"Cy\",\"30\"\r\n",
            ),
            (
                Format::Csv,
                &["Note"],
                "\"line 1\u{b}line 2\"\r\n\"\"\r\n\"a,b\"\r\n",
            ),
            (
                Format::Csv,
                &["Name", "Pets::Pet"],
                // IO-01 v1.4 T12, T13: a line per related record, the own
                // field quoted on each; no related record, nothing.
                "\"Ada\",\"Cat\"\r\n\"\",\"Dog\"\r\n\"Bob \"\"B\"\"\",\r\n\"Cy\",\"Fish\"\r\n",
            ),
            (
                Format::Tab,
                &["Name", "Pets::Pet", "Amount"],
                "Ada\tCat\t10\r\n\tDog\t\r\nBob \"B\"\t\t20\r\nCy\tFish\t30\r\n",
            ),
            (
                Format::Tab,
                &["Name", "Note"],
                "Ada\tline 1\u{b}line 2\r\nBob \"B\"\t\r\nCy\ta,b\r\n",
            ),
            (
                Format::Merge,
                &["Name", "Pets::Pet"],
                // IO-01: unquoted names, `;` between values.
                "Name;Pets::Pet\r\n\"Ada\";\"Cat\u{1d}Dog\"\r\n\"Bob \"\"B\"\"\";\"\"\r\n\"Cy\";\"Fish\"\r\n",
            ),
        ];
        for (format, names, want) in cases {
            assert_eq!(run(format, names, false), want, "{format:?} {names:?}");
        }
    }

    /// A global field reached through a relationship is the table's one
    /// value on each record: related to none, to one or to several.
    #[test]
    fn a_global_of_another_occurrence() {
        use crate::tests::PETS;
        let mut db = sample();
        let pets = db.tables.iter_mut().find(|t| t.id == PETS).unwrap();
        let mut g = pets.fields[0].clone();
        (g.id, g.name) = (9, "G".into());
        let o = fmstore::options::Options::PLAIN.with_global(true);
        g.def.options.truncate(2);
        g.def.options.extend(o.bytes());
        pets.fields.push(g);
        pets.globals.insert(9, "all".into());
        for r in 0..3 {
            let v = values_through(&db, T, r, PETS, 9, (&[0, 1, 2], &[]));
            assert_eq!(v.iter().map(Value::to_text).collect::<Vec<_>>(), ["all"]);
        }
        let names = ["Name".to_string(), "Pets::G".into()];
        let cols = columns(&db, T, &names).unwrap();
        let e = Export {
            db: &db,
            to: T,
            found: &[0, 1],
            columns: &cols,
            formatted: false,
            file_name: "People.fmp12",
            group_by: &[],
            sort: &[],
            charset: Default::default(),
            layout: None,
        };
        let csv = String::from_utf8(e.write(Format::Csv).unwrap()).unwrap();
        assert_eq!(csv, "\"Ada\",\"all\"\r\n\"Bob \"\"B\"\"\",\"all\"\r\n");
    }

    #[test]
    fn html_and_grouped() {
        // As FileMaker 26 writes it (Latin-1, CR LF, <BR> for returns and empty values).
        let html = run(Format::Html, &["Name", "Note"], false);
        assert_eq!(
            html,
            "<HTML>\r\n<HEAD><META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html;CHARSET=ISO-8859-1\"></HEAD>\r\n<BODY><TABLE BORDER=1>\r\n<TR>\r\n<TH>Name</TH>\r\n<TH>Note</TH>\r\n</TR>\r\n\
             <TR>\r\n<TD>Ada</TD>\r\n<TD>line 1<BR>line 2</TD>\r\n</TR>\r\n\
             <TR>\r\n<TD>Bob &quot;B&quot;</TD>\r\n<TD><BR></TD>\r\n</TR>\r\n\
             <TR>\r\n<TD>Cy</TD>\r\n<TD>a,b</TD>\r\n</TR>\r\n</TABLE></BODY></HTML>\r\n"
        );
        // Grouped by City (sorted): one row per city, its first record's
        // values; a summary field holds the grand total on the first row.
        let mut db = sample();
        crate::tests::summary_field(&mut db, fmp12::schema::SummaryOp::Total, AMOUNT);
        let cols = columns(&db, T, &["City".into(), "Name".into(), "Total".into()]).unwrap();
        let mut found = vec![0, 1, 2, 3, 4];
        crate::sort(
            &db,
            T,
            &mut found,
            &[(crate::tests::CITY, crate::Order::Ascending)],
        );
        let e = Export {
            db: &db,
            to: T,
            found: &found,
            columns: &cols,
            formatted: false,
            file_name: "",
            group_by: &[crate::tests::CITY],
            sort: &crate::tests::by(&[crate::tests::CITY]),
            charset: Default::default(),
            layout: None,
        };
        let csv = String::from_utf8(e.write(Format::Csv).unwrap()).unwrap();
        assert_eq!(
            csv,
            "\"Oslo\",\"Di\",\"100\"\r\n\"Paris\",\"Bob \"\"B\"\"\",\"\"\r\n\"Rome\",\"Ada\",\"\"\r\n"
        );
    }

    /// FND-06 §2.4: a running total restarts, and a fraction is of its
    /// group, in a set sorted by their field, as on the screen.
    #[test]
    fn summaries_know_the_sort() {
        use crate::summary::tests::option_summary;
        use crate::tests::CITY;
        let mut db = sample();
        option_summary(&mut db, "Run", 1, AMOUNT, 0x15, CITY);
        option_summary(&mut db, "Part", 7, AMOUNT, 0x01, CITY);
        let names = ["City", "Amount", "Run", "Part"].map(String::from);
        let mut found = vec![0, 1, 2, 3, 4];
        crate::sort(&db, T, &mut found, &[(CITY, crate::Order::Ascending)]);
        let run = |format, sort: &[u32]| {
            let o = Options {
                format,
                fields: names.to_vec(),
                sort: crate::tests::by(sort),
                ..Default::default()
            };
            export(&db, T, &found, None, "", &o).unwrap()
        };
        for sort in [&[CITY][..], &[]] {
            let shown = |f: &str, r: usize| {
                let id = db.tables[0].field_by_name(f).unwrap().id;
                crate::summary::summary_at(&db, T, id, r, &found, &crate::tests::by(sort)).to_text()
            };
            let csv = String::from_utf8(run(Format::Csv, sort)).unwrap();
            for (line, &r) in csv.lines().zip(&found) {
                let end = format!("\"{}\",\"{}\"", shown("Run", r), shown("Part", r));
                assert!(line.ends_with(&end), "{sort:?} {line} {end}");
            }
        }
        assert_ne!(run(Format::Csv, &[CITY]), run(Format::Csv, &[]));
        assert_ne!(run(Format::Xlsx, &[CITY]), run(Format::Xlsx, &[]));
        assert_ne!(run(Format::Fmp12, &[CITY]), run(Format::Fmp12, &[]));
    }

    /// IO-03 §2.2: `MODID` is the record's modification count.
    #[test]
    fn xml_modification_count() {
        let mut db = sample();
        db.tables[0].records[0].modifications = 3;
        let o = Options {
            format: Format::Xml,
            fields: vec!["Name".into()],
            ..Default::default()
        };
        let xml = export(&db, T, &[0], None, "", &o).unwrap();
        let xml = String::from_utf8(xml).unwrap();
        assert!(xml.contains("<ROW MODID=\"3\" RECORDID=\"1\">"), "{xml}");
    }

    #[test]
    fn xml_and_json() {
        let xml = run(Format::Xml, &["Name", "Amount", "Pets::Pet"], false);
        // IO-03: one line, the DATEFORMAT and TIMEFORMAT of the file (US).
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" ?><FMPXMLRESULT xmlns=\"http://www.filemaker.com/fmpxmlresult\"><ERRORCODE>0</ERRORCODE>"));
        assert!(xml.contains("<DATABASE DATEFORMAT=\"M/d/yyyy\" LAYOUT=\"\" NAME=\"People.fmp12\" RECORDS=\"5\" TIMEFORMAT=\"h:mm:ss a\"/>"));
        assert!(
            xml.contains(
                "<FIELD EMPTYOK=\"YES\" MAXREPEAT=\"1\" NAME=\"Amount\" TYPE=\"NUMBER\"/>"
            )
        );
        assert!(xml.contains("<RESULTSET FOUND=\"3\"><ROW MODID=\"0\" RECORDID=\"1\"><COL><DATA>Ada</DATA></COL><COL><DATA>10</DATA></COL><COL><DATA>Cat</DATA><DATA>Dog</DATA></COL></ROW>"));
        assert!(xml.contains("<COL><DATA>Bob &quot;B&quot;</DATA></COL><COL><DATA>20</DATA></COL><COL><DATA></DATA></COL>"));
        roxmltree::Document::parse(&xml).unwrap();

        let json = run(Format::Json, &["Name", "Amount", "Pets::Pet"], false);
        assert_eq!(
            json.lines().next().unwrap(),
            r#"[{"Name":"Ada","Amount":10,"Pets::Pet":["Cat","Dog"]},"#
        );
        assert!(json.contains(r#"{"Name":"Bob \"B\"","Amount":20,"Pets::Pet":[]}"#));
    }

    #[test]
    fn formatted_and_raw_values() {
        let mut db = sample();
        db.tables[0].records[0]
            .values
            .insert(AMOUNT, "010.50".into());
        let cols = columns(&db, T, &["Amount".into(), "Born".into()]).unwrap();
        let found = [0];
        let mut e = Export {
            db: &db,
            to: T,
            found: &found,
            columns: &cols,
            formatted: false,
            file_name: "",
            group_by: &[],
            sort: &[],
            charset: Default::default(),
            layout: None,
        };
        assert_eq!(e.write(Format::Tab).unwrap(), b"010.50\t12/10/1815\r\n");
        // IO-01: text exports ignore the layout's formatting; HTML applies it.
        e.formatted = true;
        assert_eq!(e.write(Format::Tab).unwrap(), b"010.50\t12/10/1815\r\n");
        assert!(String::from_utf8_lossy(&e.write(Format::Html).unwrap()).contains("<TD>10.5</TD>"));
    }

    /// Note (field 5) with three repetitions.
    pub(crate) fn repeating_sample() -> Database {
        let mut db = sample();
        let o = &mut db.tables[0].fields[4].def.options;
        o.resize(26, 0);
        o[25] = 3;
        db.tables[0].records[0]
            .values
            .insert(rep_key(5, 3), "third".into());
        db
    }

    fn export_with(db: &Database, names: &[&str], format: Format, opts: Options) -> Vec<u8> {
        let o = Options {
            format,
            fields: names.iter().map(|s| s.to_string()).collect(),
            ..opts
        };
        export(db, T, &[0, 1], Some(1), "People.fmp12", &o).unwrap()
    }

    #[test]
    fn repeating_fields_per_format() {
        let db = repeating_sample();
        let txt =
            |f| String::from_utf8(export_with(&db, &["Note"], f, Options::default())).unwrap();
        // Group separator between repetitions; empty ones at the end left out.
        assert_eq!(
            txt(Format::Csv),
            "\"line 1\u{b}line 2\u{1d}\u{1d}third\"\r\n\"\"\r\n"
        );
        assert_eq!(
            txt(Format::Tab),
            "line 1\u{b}line 2\u{1d}\u{1d}third\r\n\r\n"
        );
        // XML: one DATA per repetition (MAXREPEAT of them); a return
        // stays a raw CR (IO-03).
        let xml = txt(Format::Xml);
        assert!(xml.contains("MAXREPEAT=\"3\" NAME=\"Note\""));
        assert!(
            xml.contains("<COL><DATA>line 1\rline 2</DATA><DATA></DATA><DATA>third</DATA></COL>")
        );
        assert!(xml.contains("<COL><DATA></DATA><DATA></DATA><DATA></DATA></COL>"));
        // HTML: a nested table, one column per value.
        let html = txt(Format::Html);
        assert!(html.contains(
            "<TD><TABLE><TR><TD>line 1<BR>line 2</TD><TD></TD><TD>third</TD></TR></TABLE></TD>"
        ));
        // DBF: the first repetition only.
        let dbf = export_with(&db, &["Note"], Format::Dbf, Options::default());
        let rows = crate::dbf::read(&dbf, Charset::Utf8).unwrap();
        assert_eq!(rows[0], ["NOTE"]);
        assert_eq!(rows[1], ["line 1\rline 2"]);
    }

    #[test]
    fn containers_charsets_and_layout_formats() {
        let mut db = sample();
        db.tables[0].fields[4] = crate::tests::field(5, "Photo", 1, 6);
        db.insert_file(T, 0, 5, 1, "cat.png", vec![1, 2, 3]);
        db.tables[0].records[1]
            .values
            .insert(5, "file:/C:/pics/dog.jpg".into());
        let csv = export_with(&db, &["Photo"], Format::Csv, Options::default());
        assert_eq!(csv, b"\"cat.png\"\r\n\"file:/C:/pics/dog.jpg\"\r\n");

        db.tables[0].records[0].values.insert(1, "Zoë".into());
        let cs = |c| Options {
            charset: c,
            ..Options::default()
        };
        assert_eq!(
            export_with(&db, &["Name"], Format::Tab, cs(Charset::WindowsAnsi)),
            b"Zo\xEB\r\nBob \"B\"\r\n"
        );
        assert_eq!(
            export_with(&db, &["Name"], Format::Tab, cs(Charset::MacRoman))[..3],
            *b"Zo\x91"
        );
        assert_eq!(
            export_with(&db, &["Name"], Format::Tab, cs(Charset::Utf16))[..4],
            [0xFF, 0xFE, b'Z', 0]
        );

        // Amount shown with two fixed decimals on layout 1.
        let mut f = fmp12::formats::Format::new_default();
        f.fmt.number.style = cal01::display::NumberStyle::Decimal;
        f.fmt.number.decimals = Some(2);
        f.fmt.number.system_separators = false;
        f.fmt.number.decimal_sep = '.';
        db.layouts.push(fmp12::layouts::Layout {
            id: 1,
            table_occurrence: T as u64,
            objects: vec![fmp12::layouts::LayoutObject {
                field: Some((T as u64, AMOUNT as u64, 1)),
                format: Some(f),
                ..Default::default()
            }],
            ..Default::default()
        });
        let formatted = Options {
            formatted: true,
            ..Options::default()
        };
        // IO-01: text exports write values unformatted whatever the
        // option; HTML still applies the layout's formats.
        assert_eq!(
            export_with(&db, &["Amount"], Format::Tab, formatted.clone()),
            b"10\r\n20\r\n"
        );
        let html = export_with(&db, &["Amount"], Format::Html, formatted.clone());
        assert!(String::from_utf8_lossy(&html).contains("<TD>10.00</TD>"));
        assert_eq!(
            export_with(&db, &["Amount"], Format::Tab, Options::default()),
            b"10\r\n20\r\n"
        );
        // DBF never applies the layout's formatting.
        let dbf = export_with(&db, &["Amount"], Format::Dbf, formatted);
        assert_eq!(crate::dbf::read(&dbf, Charset::Utf8).unwrap()[1], ["10"]);
    }

    /// A new FileMaker file holding the exported fields, read back as an
    /// import source.
    #[test]
    fn fmp12_export() {
        let db = repeating_sample();
        let o = Options {
            format: Format::Fmp12,
            fields: vec![
                "Name".into(),
                "Amount".into(),
                "Note".into(),
                "Pets::Pet".into(),
            ],
            ..Options::default()
        };
        let bytes = export(&db, T, &[0, 2], None, "People.fmp12", &o).unwrap();
        let tables = crate::import::fmp12_source(&bytes, &db.locale).unwrap();
        let rows = &tables.iter().find(|t| t.name == "People").unwrap().rows;
        let col = |n: &str| rows[0].iter().position(|x| x == n).unwrap();
        let (n, a, note, pet) = (col("Name"), col("Amount"), col("Note"), col("Pets_Pet"));
        // Ada's second pet has a record of its own (IOX-D1 R2).
        assert_eq!(rows.len(), 4);
        assert_eq!([&rows[2][n], &rows[2][pet]], ["", "Dog"]);
        assert_eq!(
            [&rows[1][n], &rows[1][a], &rows[1][note], &rows[1][pet]],
            ["Ada", "10", "line 1\rline 2\u{1d}\u{1d}third", "Cat"]
        );
        assert_eq!([&rows[3][n], &rows[3][note]], ["Cy", "a,b"]);
    }

    /// IO-02: the *Options Excel* and §2.3.1's row per related record.
    #[test]
    fn excel_options_and_related_rows() {
        let db = sample();
        let cols = columns(&db, T, &["Name".into(), "Pets::Pet".into()]).unwrap();
        let e = Export {
            db: &db,
            to: T,
            found: &[0, 1, 2],
            columns: &cols,
            formatted: false,
            file_name: "",
            group_by: &[],
            sort: &[],
            charset: Default::default(),
            layout: None,
        };
        let rows = |x: &Excel| crate::import::read_rows(Format::Xlsx, &e.xlsx(x)).unwrap();
        let all = rows(&Excel::default());
        assert_eq!(all[0], ["Name", "Pets::Pet"]);
        assert_eq!(all[1], ["Ada", "Cat"]);
        assert_eq!(all[2], ["", "Dog"]);
        assert_eq!(all[3][0], "Bob \"B\"");
        assert_eq!(all[4], ["Cy", "Fish"]);
        let x = Excel {
            names_row: false,
            sheet: "Fe1".into(),
            title: "Ti1".into(),
            subject: "Ob1".into(),
            author: "Au1".into(),
        };
        assert_eq!(rows(&x), all[1..]);
        let parts = fmstore::xlsx::unzip(&e.xlsx(&x)).unwrap();
        let part = |n: &str| {
            let p = parts.iter().find(|p| p.0 == n).unwrap();
            String::from_utf8_lossy(&p.1).into_owned()
        };
        assert!(part("xl/workbook.xml").contains("<sheet name=\"Fe1\""));
        assert!(part("docProps/core.xml").contains(
            "<dc:creator>Au1</dc:creator><dc:title>Ti1</dc:title><dc:subject>Ob1</dc:subject>"
        ));
    }

    /// IO-01 v1.4 §2.2.1, IO-02 v1.4 §2.3.1: CSV, tab and Excel have the
    /// same lines, which our import reads as they were. A related record
    /// whose field is empty is `\"\"` in CSV (🔸 as any empty value).
    #[test]
    fn related_lines_read_back() {
        let mut db = sample();
        for r in &mut db.tables[1].records {
            r.values.retain(|_, v| v != "Fish");
        }
        let names = ["Pets::Pet", "Name", "Amount"];
        let run = |format| {
            let o = Options {
                format,
                fields: names.map(String::from).to_vec(),
                ..Default::default()
            };
            export(&db, T, &[0, 1, 2], None, "", &o).unwrap()
        };
        let csv = String::from_utf8(run(Format::Csv)).unwrap();
        assert!(csv.contains("\r\n,\"Bob"), "{csv}");
        assert!(csv.ends_with("\r\n\"\",\"Cy\",\"30\"\r\n"), "{csv}");
        let want = [
            ["Cat", "Ada", "10"],
            ["Dog", "", ""],
            ["", "Bob \"B\"", "20"],
            ["", "Cy", "30"],
        ];
        for format in [Format::Csv, Format::Tab, Format::Xlsx] {
            let rows = crate::import::read_rows(format, &run(format)).unwrap();
            let rows = &rows[usize::from(format == Format::Xlsx)..];
            assert_eq!(rows.len(), want.len(), "{format:?}");
            for (row, want) in rows.iter().zip(&want) {
                let cell = |i: usize| row.get(i).map_or("", String::as_str);
                assert_eq!([cell(0), cell(1), cell(2)], *want, "{format:?}");
            }
        }
    }

    /// IOX-D1 R2: HTML, DBF and FileMaker files have the same lines.
    #[test]
    fn related_lines_in_every_format() {
        let db = sample();
        let cols = columns(&db, T, &["Name".into(), "Pets::Pet".into()]).unwrap();
        for grouped in [false, true] {
            let e = Export {
                db: &db,
                to: T,
                found: &[0, 1, 2],
                columns: &cols,
                formatted: false,
                file_name: "",
                group_by: if grouped { &[crate::tests::NAME] } else { &[] },
                sort: &crate::tests::by(&[crate::tests::NAME]),
                charset: Default::default(),
                layout: None,
            };
            let html = String::from_utf8(e.write(Format::Html).unwrap()).unwrap();
            let dog = "<TR>\r\n<TD><BR></TD>\r\n<TD>Dog</TD>\r\n</TR>";
            assert_eq!(html.contains(dog), !grouped, "{html}");
            let dbf = e.write(Format::Dbf).unwrap();
            let dbf = crate::dbf::read(&dbf, Charset::Utf8).unwrap();
            let out = e.write(Format::Fmp12).unwrap();
            let out = crate::import::fmp12_source(&out, &db.locale).unwrap();
            let mut want = vec![
                ["Ada", "Cat"],
                ["", "Dog"],
                ["Bob \"B\"", ""],
                ["Cy", "Fish"],
            ];
            if grouped {
                want.remove(1);
            }
            assert_eq!(dbf[1..], want);
            assert_eq!(out[0].rows[1..], want);
        }
    }

    /// IOX-D1 V4, V22, V23: the rows and the « summary by G » columns of a
    /// grouped export; sort fields before the ticked one count, ticked or
    /// not, and one the records are not sorted by does not.
    #[test]
    fn groups_follow_the_sort() {
        use crate::tests::CITY;
        let mut db = sample();
        // City, Note, Amount.
        let rows = [
            ("A", "p", "1"),
            ("A", "q", "2"),
            ("B", "p", "5"),
            ("B", "p", "7"),
        ];
        for (r, (city, note, n)) in db.tables[0].records.iter_mut().zip(rows) {
            r.values = [(CITY, city), (5, note), (AMOUNT, n)]
                .map(|(f, v)| (f, v.into()))
                .into();
        }
        crate::tests::summary_field(&mut db, fmp12::schema::SummaryOp::Total, AMOUNT);
        let names = ["City", "Note", "Total", "Total", "Total"].map(String::from);
        let mut cols = columns(&db, T, &names).unwrap();
        (cols[2].by, cols[3].by) = (Some(CITY), Some(5));
        let csv = |found: &[usize], group_by: &[u32], sort: &[u32]| {
            let e = Export {
                db: &db,
                to: T,
                found,
                columns: &cols,
                formatted: false,
                file_name: "",
                group_by,
                sort: &crate::tests::by(sort),
                charset: Default::default(),
                layout: None,
            };
            let csv = String::from_utf8(e.write(Format::Csv).unwrap()).unwrap();
            csv.replace('"', "").replace("\r\n", "|")
        };
        let all = [0, 1, 2, 3];
        let both = "A,p,3,1,15|A,q,,2,|B,p,12,12,|";
        assert_eq!(csv(&all, &[CITY, 5], &[CITY, 5]), both);
        assert_eq!(csv(&all, &[5], &[CITY, 5]), both, "City is not ticked");
        assert_eq!(csv(&all, &[CITY], &[CITY, 5]), "A,p,3,1,15|B,p,12,12,|");
        // (A, p) then (B, p): two groups of Note.
        assert_eq!(csv(&[0, 2], &[5], &[CITY, 5]), "A,p,1,1,6|B,p,5,5,|");
        for sort in [&[][..], &[AMOUNT]] {
            let every = csv(&all, &[CITY], sort);
            assert_eq!(every, "A,p,,,15|A,q,,,15|B,p,,,15|B,p,,,15|");
        }
    }

    #[test]
    fn unknown_fields_are_errors() {
        let db = sample();
        assert!(columns(&db, T, &["Nope".into()]).is_err());
        assert!(columns(&db, T, &["Zoo::Name".into()]).is_err());
        assert_eq!(columns(&db, T, &[]).unwrap().len(), 5);
        assert_eq!(Format::from_name("out.MER"), Some(Format::Merge));
    }
}
