//! BaseCraft data engine: an in-memory database loaded from a `.fmp12`
//! file, with FileMaker's record, found-set, find, sort and calculation
//! semantics.

mod access;
mod calc_styles;
pub mod charset;
#[cfg(test)]
mod circle_tests;
mod dbf;
pub mod export;
mod external;
mod find;
pub mod format;
mod host;
pub mod import;
mod joins;
#[cfg(test)]
mod large_tests;
pub mod odbc;
mod once;
pub mod replace;
mod stored;
pub mod summary;
mod tracked;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use calc::Value;
use fmp12::schema::{DataType, FieldKind};
use fmp12::schema_edit::{CustomFunctionSpec, EditError, Editor, FieldSpec, RelationshipSpec};
pub use fmstore::records::When;
use fmstore::runtime::callstack;

/// Why [`Database::entered_text`] refuses an entry, with the example of the
/// form asked for (LAY-03 v1.12 §2.11.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Date(String),
    Time(String),
    Timestamp(String),
}

pub use find::Scope as FindScope;
pub use find::{
    Found, Request, SortedBy, find, find_from, find_in, omit, quick_find, related_key, show_all,
    show_omitted, sort, sort_from, sort_stored,
};
pub use fmfind;
pub use fmp12::containers::Stored;
pub use fmp12::schema::{rep_key, split_rep_key};
pub use joins::JoinIndexes;
use joins::{Line, Target, in_order, joins};
pub use stored::{FROM_FILE, Recalc};
pub use summary::{Measures, Summaries, groups, paginate, summarize, summarize_sorted, summary_at};
pub use tracked::{Tracked, work};

#[derive(Debug, Clone)]
pub struct Field {
    pub id: u32,
    pub name: String,
    pub kind: FieldKind,
    pub data_type: DataType,
    /// Calculation source for calculated fields, in a form `calc` parses
    /// (field names wrapped as `${…}`).
    pub calc: Option<String>,
    /// Auto-enter calculation of a normal field.
    pub auto_calc: Option<String>,
    /// "Validated by calculation" (`calc` source; `Self` is the value).
    pub validation_calc: Option<String>,
    /// "In range" validation: low and high, as text in the file's formats.
    pub range: Option<(String, String)>,
    /// Table occurrence a calculation is evaluated from (0 if none).
    pub context: u32,
    pub def: fmp12::schema::Field,
}

#[derive(Debug, Clone, Default)]
pub struct Record {
    pub id: u32,
    /// Stored values as text, by field id ([`rep_key`] for repetitions
    /// after the first). A container value is a store id
    /// (`fmstore::containers::Value`, REC-08 §2.2) or a reference path.
    pub values: BTreeMap<u32, String>,
    /// `Get ( RecordModificationCount )`: commits of changes since the
    /// record was created (the file's record key 252, FORMAT.md §13).
    /// Written back on save (`Database::save`; an edited record counts at
    /// least one commit more than the file had).
    pub modifications: u32,
    /// Whether `values` holds the results of the stored calculations
    /// (CAL-03): [`FROM_FILE`] as read from the file, else the
    /// fingerprint of `values` when they were last evaluated here (a
    /// record changed since without [`Database::set_values`] has its
    /// calculations evaluated when read, and all evaluated again at its
    /// next change). `None` for a record built in code
    /// ([`Table::new_record`]): its calculations are evaluated when read.
    pub calc_basis: Option<u64>,
    /// APP-11: style runs of values stored styled, by value key. Each is
    /// made for its own text ([`Styled::text`]); a value changed since is
    /// read with the runs fitted to it ([`Table::styled`]).
    pub styles: BTreeMap<u32, Styled>,
    /// CAL-11 v1.2 §2.8: the styled calculation result last stored in a
    /// value, with the runs it was stored with, so that the styles and
    /// fonts APP-11 gives no stored form survive while the file is open
    /// ([`Database::store_styles`]). Not saved.
    // ponytail: in memory only; write them once their byte form is known
    // (CAL-11 🔸).
    pub calc_styles: BTreeMap<u32, (calc::Value, Option<Styled>)>,
}

pub use fmstore::styled::Styled;

/// Makes the JPEG that shows a HEIC or a TIFF, which BaseCraft cannot draw.
type MakePreview = fn(&[u8]) -> Option<Vec<u8>>;
static PREVIEWS: std::sync::OnceLock<MakePreview> = std::sync::OnceLock::new();

/// Who makes the JPEG kept beside a HEIC or a TIFF put into a container
/// ([`Database::store_value`]): the application's system, if it can read
/// them. Without it, and in external storage, they are kept as files. The
/// first call wins.
pub fn set_previews(make: fn(&[u8]) -> Option<Vec<u8>>) {
    let _ = PREVIEWS.set(make);
}

#[derive(Debug, Clone)]
pub struct Table {
    pub id: u32,
    pub name: String,
    pub comment: String,
    pub fields: Vec<Field>,
    pub records: Tracked<Vec<Record>>,
    /// Container data by store id (FORMAT.md §13, "Containers").
    pub containers: BTreeMap<u32, Stored>,
    /// Store ids the file's values name and its store lacks (BaseCraft
    /// 0.1.2 dropped some): no new file takes one, it would show there.
    missing_containers: BTreeSet<u32>,
    /// Values of the global fields, by value key (`rep_key`): one per
    /// table, whatever the record (FORMAT.md §13, "Global fields").
    pub globals: Tracked<BTreeMap<u32, String>>,
    /// REC-02 v1.1/v1.2 §2.2: a global being typed or pasted into in the
    /// app, by value key: the value relationships keep using until the
    /// field is exited (the app sets and clears it; a script's Set Field
    /// is seen at once).
    pub held_globals: Tracked<BTreeMap<u32, String>>,
    /// APP-11: style runs of the global values, as [`Record::styles`].
    pub global_styles: BTreeMap<u32, Styled>,
    /// The styled results stored in global fields, as
    /// [`Record::calc_styles`].
    pub(crate) global_calc_styles: BTreeMap<u32, (Value, Option<Styled>)>,
    next_record_id: u32,
}

/// Why auto-entered values are filled ([`Database::auto_enter`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Enter {
    /// A new record: every calculation and lookup.
    New,
    /// Fields were given a value: what reads them follows, a calculation
    /// into an empty field or when it replaces the existing value.
    Set,
    /// A lookup was asked for again on a match field.
    Relookup,
    /// An import gave a new record its values: what was calculated on
    /// the empty record is calculated again, a replacing calculation over
    /// the value imported (SCH-03 §2.10).
    Imported,
    /// An import updated a record: as [`Self::Set`], a replacing
    /// calculation over the value imported (SCH-03 v1.6.1).
    Updated,
    /// A duplicated record, `set` being the fields that are the copy's own:
    /// the calculations that replace the existing value.
    Copied,
}

/// Tells whether two texts of a field are one value, as its value index
/// does (REC-03a, REC-04): `1,50` and `1,5`, `É` and `é`.
pub(crate) struct Same {
    dt: DataType,
    language: Option<calc::collate::Language>,
    locale: fmp12::schema::Locale,
}

impl Same {
    /// The same for equal values.
    pub(crate) fn key(&self, text: &str) -> Vec<u8> {
        let lower = |s: &str| s.to_lowercase().into_bytes();
        // Characters without a weight only (`-`): told by themselves.
        let weighed = |l, s: &str| match calc::collate::primary(l, s) {
            k if k.is_empty() => [&[0], lower(s).as_slice()].concat(),
            k => k,
        };
        match self.language {
            // 🔸 Line breaks and tabs have no weight either, but `a¶b` is
            // not `ab`: the key goes from one to the next.
            Some(l) => (text.split_inclusive(char::is_control))
                .flat_map(|s| {
                    let k = weighed(l, s.trim_end_matches(char::is_control));
                    let end = s.chars().next_back().filter(|c| c.is_control());
                    let end = end.map_or(0, |c| c as u8);
                    [(k.len() as u32).to_be_bytes().as_slice(), &k, &[end]].concat()
                })
                .collect(),
            None => lower(&typed_in(text.trim(), self.dt, &self.locale).to_text()),
        }
    }
}

/// What a value list's items allow: each item and each of its lines, in
/// lower case (ASCII).
fn members(items: &[String]) -> HashSet<String> {
    let lines = items.iter().flat_map(|s| s.split('\r'));
    let all = lines.chain(items.iter().map(String::as_str));
    all.map(str::to_ascii_lowercase).collect()
}

/// Whether `text` is in a list of these [`members`]: each of its lines
/// (check boxes), but for a return at the end (SCH-D2 R6b).
fn is_member(members: &HashSet<String>, text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let lines = text.strip_suffix('\r').unwrap_or(&text);
    let mut lines = lines.split('\r');
    members.contains(&text) || lines.all(|l| !l.is_empty() && members.contains(l))
}

/// [`Database::known`]: by unique or existing-value field, how many records
/// hold each value ([`Same::key`]); by value list, its [`members`].
#[derive(Default)]
pub(crate) struct Known {
    values: HashMap<u32, (Same, HashMap<Vec<u8>, usize>)>,
    lists: HashMap<u32, HashSet<String>>,
}

impl Known {
    /// A record's values went from `old` to `new` (none: no record).
    pub(crate) fn moved(
        &mut self,
        old: Option<&BTreeMap<u32, String>>,
        new: Option<&BTreeMap<u32, String>>,
    ) {
        for (f, (same, n)) in &mut self.values {
            let old = old.and_then(|v| v.get(f));
            let new = new.and_then(|v| v.get(f));
            if old == new {
                continue;
            }
            if let Some(c) = old.and_then(|s| n.get_mut(&same.key(s))) {
                *c = c.saturating_sub(1);
            }
            if let Some(s) = new {
                *n.entry(same.key(s)).or_default() += 1;
            }
        }
    }
}

/// Table `table`'s global values (REC-02 §2.1, `t/08`, read by
/// `fmstore`), by value key ([`rep_key`]), and their style runs (APP-11).
type Globals = (BTreeMap<u32, String>, BTreeMap<u32, Styled>);
fn read_globals(bytes: &[u8], table: u32) -> Result<Globals, fmp12::Error> {
    let g = fmstore::records::read_globals(bytes, table).map_err(fmp12::Error::Record)?;
    let keyed = |f: u16, r: u16| rep_key(u32::from(f), u32::from(r));
    let styles = g
        .styles
        .into_iter()
        .flat_map(|(f, reps)| reps.into_iter().map(move |(r, s)| (keyed(f, r), s)))
        .collect();
    let values = g
        .fields
        .into_iter()
        .flat_map(|(f, reps)| reps.into_iter().map(move |(r, t)| (keyed(f, r), t)))
        .collect();
    Ok((values, styles))
}

/// The styles of `values` worth storing: fitted to their text, with an
/// attribute, on a non-empty value (APP-11 §4).
fn fitted(values: &BTreeMap<u32, String>, styles: &BTreeMap<u32, Styled>) -> BTreeMap<u32, Styled> {
    styles
        .iter()
        .filter_map(|(k, s)| {
            let v = values.get(k).filter(|v| !v.is_empty())?;
            Some((*k, s.fit(v).filter(|s| !s.is_plain())?))
        })
        .collect()
}

/// Writes the global values of `globals` that differ from `bytes`'s, with
/// `fmstore` (REC-02 §4: an empty value removes its key).
fn write_globals(
    bytes: &mut Vec<u8>,
    table: u32,
    globals: &BTreeMap<u32, String>,
    styles: &BTreeMap<u32, Styled>,
) -> Result<(), fmp12::Error> {
    let (disk, disk_styles) = read_globals(bytes, table)?;
    let want: BTreeMap<u32, String> = globals
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (*k, v.clone()))
        .collect();
    let want_styles = fitted(&want, styles);
    if disk == want && disk_styles == want_styles {
        return Ok(());
    }
    let keys: BTreeSet<u32> = disk.keys().chain(want.keys()).copied().collect();
    let differs = |k: &u32| disk.get(k) != want.get(k) || disk_styles.get(k) != want_styles.get(k);
    let mut values = Vec::new();
    for k in keys.into_iter().filter(differs) {
        let (field, rep) = split_rep_key(k);
        if rep > import::LAST_REPETITION {
            return Err(fmp12::Error::Repetition { field, rep });
        }
        let (Ok(field), Ok(rep)) = (u16::try_from(field), u16::try_from(rep)) else {
            continue;
        };
        values.push(fmstore::records::GlobalValue {
            field,
            rep,
            text: want.get(&k).map_or("", String::as_str),
            styled: want_styles.get(&k),
        });
    }
    fmstore::records::write_global_values(bytes, table, &values, Default::default())
        .map_err(fmp12::Error::Record)
}

impl Table {
    /// Every field's next serial number, for [`Self::restore_serials`].
    pub(crate) fn next_serials(&self) -> Vec<String> {
        let next = |f: &Field| f.def.serial_next.clone();
        self.fields.iter().map(next).collect()
    }

    /// Gives back the numbers taken since, but those of the fields `used`.
    pub(crate) fn restore_serials(&mut self, next: Vec<String>, used: &[u32]) {
        for (f, n) in self.fields.iter_mut().zip(next) {
            if !used.contains(&f.id) {
                f.def.serial_next = n;
            }
        }
    }

    /// Whether value key `key` is a global field's (REC-02).
    pub fn is_global(&self, key: u32) -> bool {
        let f = split_rep_key(key).0;
        self.fields.iter().any(|x| x.id == f && x.def.global())
    }

    /// Stored text of value key `key` (`rep_key`) as record `record` sees
    /// it: a global field's is the table's.
    pub fn raw(&self, record: usize, key: u32) -> Option<&String> {
        if self.is_global(key) {
            return self.globals.get(&key);
        }
        self.records.get(record)?.values.get(&key)
    }

    /// APP-11: the style runs of value `key` of record `record` (a
    /// global's are the table's), fitted to its current text; `None`
    /// without an attribute.
    pub fn styled(&self, record: usize, key: u32) -> Option<Styled> {
        let text = self.raw(record, key)?;
        let s = if self.is_global(key) {
            self.global_styles.get(&key)
        } else {
            self.records.get(record)?.styles.get(&key)
        }?;
        s.fit(text).filter(|s| !s.is_plain() && !text.is_empty())
    }

    /// Sets the style runs of value `key` of record `record`; `None`, or
    /// runs without an attribute, makes the value plain (APP-11 T15).
    pub fn set_styled(&mut self, record: usize, key: u32, s: Option<Styled>) {
        let map = if self.is_global(key) {
            &mut self.global_styles
        } else {
            match self.records.get_mut(record) {
                Some(r) => &mut r.styles,
                None => return,
            }
        };
        match s.filter(|s| !s.is_plain()) {
            Some(s) => {
                map.insert(key, s);
            }
            None => {
                map.remove(&key);
            }
        }
    }

    /// [`Self::raw_mut`] for an editor drawn on every frame: the table
    /// counts as unchanged until [`Self::changed`] says the text did.
    pub fn raw_edit(&mut self, record: usize, key: u32) -> Option<&mut String> {
        if self.is_global(key) {
            return Some(self.globals.quiet().entry(key).or_default());
        }
        let r = self.records.quiet().get_mut(record)?;
        Some(r.values.entry(key).or_default())
    }

    /// Gives the records and globals new stamps ([`Tracked`]).
    pub fn changed(&mut self) {
        self.records.changed();
        self.globals.changed();
    }

    /// Gives a new stamp after value `key` of `record` was edited in place
    /// ([`Self::raw_edit`]).
    pub fn changed_at(&mut self, record: usize, key: u32) {
        if self.is_global(key) {
            self.globals.changed();
        } else {
            self.records.changed_at(record);
        }
    }

    /// The stored text to edit in place (created empty).
    pub fn raw_mut(&mut self, record: usize, key: u32) -> Option<&mut String> {
        if self.is_global(key) {
            return Some(self.globals.entry(key).or_default());
        }
        Some(self.records.get_mut(record)?.values.entry(key).or_default())
    }

    /// An empty table (databases built in code, tests).
    pub fn new(id: u32, name: &str, fields: Vec<Field>) -> Table {
        Table {
            id,
            name: name.to_string(),
            comment: String::new(),
            fields,
            records: Tracked::default(),
            containers: BTreeMap::new(),
            missing_containers: BTreeSet::new(),
            globals: Tracked::default(),
            held_globals: Tracked::default(),
            global_styles: BTreeMap::new(),
            global_calc_styles: BTreeMap::new(),
            next_record_id: 0,
        }
    }

    pub fn field(&self, id: u32) -> Option<&Field> {
        self.fields.iter().find(|f| f.id == id)
    }

    pub fn schema(&self) -> fmp12::schema::Table {
        fmp12::schema::Table {
            id: self.id,
            name: self.name.clone(),
            comment: self.comment.clone(),
            fields: self.fields.iter().map(|f| (f.id, f.def.clone())).collect(),
        }
    }

    pub fn field_by_name(&self, name: &str) -> Option<&Field> {
        self.fields
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(name))
    }

    /// New Record: returns its index.
    pub fn new_record(&mut self) -> usize {
        // A damaged file may say that every id is taken.
        self.next_record_id = self.next_record_id.saturating_add(1);
        self.records.push(Record {
            id: self.next_record_id,
            ..Record::default()
        });
        self.records.len() - 1
    }
}

/// Whether `f` is a field with « Value from last visited record ».
fn copies_visited(f: &Field) -> bool {
    f.kind == FieldKind::Normal && f.def.auto_last_visited() && !f.def.global()
}

#[derive(Debug, Clone)]
pub struct Database {
    pub tables: Vec<Table>,
    pub occurrences: Vec<fmp12::graph::TableOccurrence>,
    pub relationships: Vec<fmp12::graph::Relationship>,
    pub layouts: Vec<fmp12::layouts::Layout>,
    /// The scripts' (id, name) in script order, no folder or separator:
    /// ScriptNames, ScriptIDs ([`Self::set_scripts`]).
    pub scripts: Vec<(u32, String)>,
    pub themes: Vec<fmp12::theme::Theme>,
    pub value_lists: Vec<fmp12::valuelists::ValueList>,
    pub accounts: Vec<fmp12::security::Account>,
    pub privilege_sets: Vec<fmp12::security::PrivilegeSet>,
    /// Formats the file stores dates, times and numbers in.
    pub locale: fmp12::schema::Locale,
    /// File Options › Text › *Data entry* (LOC-01 v1.3 §2.4.1, key 02/18).
    pub data_entry: fmlocale::DataEntryOption,
    /// The logged-in account and the last action its privileges refused.
    pub access: Access,
    /// File › Manage › Custom Functions.
    pub custom_functions: CustomFunctions,
    /// The base folder of external container storage, relative to the
    /// database's folder (REC-08 v1.3 §2.1,
    /// [`fmstore::containers::base_folder`]).
    pub base_folder: String,
    /// The database's folder, once external storage was read from there
    /// ([`Database::read_external_containers`]): a new file takes no name
    /// in use there.
    pub container_dir: Option<std::path::PathBuf>,
    /// Folders outside the database's own where the user agreed to keep
    /// container files ([`Database::outside_container_folders`]).
    pub container_folders: Vec<std::path::PathBuf>,
    pub open_folders: OpenFolders,
    /// The file is protected with encryption at rest (FORMAT.md §17): new
    /// secure-storage containers then take AES-256 keys (`REMO` flag 2).
    pub encrypted_at_rest: bool,
    /// Pictures of graphic layout objects, by store id (`[31].[5]`).
    pub pictures: BTreeMap<u32, fmp12::containers::Stored>,
    /// What the file last loaded or saved holds, so that a save reads
    /// only the records changed since ([`Database::save`]).
    pub saved: SavedRecords,
    /// What the stored calculations depend on, per table (CAL-03).
    pub recalc: Recalc,
    /// SCH-05 v1.4: the open files' windows, for `WindowNames` in any
    /// calculation; set by the application and a running script.
    pub windows: Windows,
    /// SCH-06 §2.3 (`e1`, `e2`): the items of the other files' value lists
    /// that this file's « liste d'un autre fichier » lists show, by (data
    /// source, list id); set by the application.
    // ponytail: a snapshot taken when the file opens and when its value
    // lists change; the other file's later edits show at the next one.
    pub external_lists: BTreeMap<(u32, u32), Vec<String>>,
    /// The other files whose tables this file's occurrences show, set by
    /// the application ([`Database::attach_external`]).
    pub external: ExternalFiles,
    /// The further files a cascading delete reached, kept in
    /// [`Self::external`] too ([`Database::reach`]).
    pub reached: Reached,
    /// SCH-05 §2.7: for each occurrence of a file that could not be opened,
    /// a table with no field and no record, so that its layouts show 0 / 0.
    pub closed: Vec<Table>,
    /// In the view of another file whose records can be changed: that file
    /// as it is written ([`Database::into_writable_external`]).
    pub origin: Option<Box<Origin>>,
    /// Match field indexes, built as relationships are followed.
    pub joins: JoinIndexes,
    /// By table, the id of the record last opened for editing and committed
    /// in this session ([`Database::visit`]), changed or not: a new record
    /// copies its « last visited » fields (SCH-03 v1.7 §2.11).
    pub visited: BTreeMap<u32, u32>,
    /// During an import: the target table's fields whose auto-enter options
    /// it leaves out ([`import::Options::auto_off`]).
    pub auto_off: BTreeSet<u32>,
    /// The fields typed in since their record was opened, by table, record
    /// id and value key ([`Database::set_typed`]).
    pub typed: BTreeMap<(u32, u32, u32), Typed>,
}

/// A field typed in, in an edit not committed yet.
#[derive(Debug, Clone, Default)]
pub struct Typed {
    /// Typed in and not left yet: the record holds what was typed, not set.
    now: bool,
    /// The value it was last set to, or had before: the one the
    /// calculations and lookups reading it have seen.
    was: String,
    /// The auto-enter calculations and lookups of its record before it was
    /// first set and after it was last ([`Database::revert_typed`]).
    followed: Option<(BTreeMap<u32, String>, BTreeMap<u32, String>)>,
}

/// SCH-05 v1.4 (X13): this file's name and every open file's windows as
/// `(file, window)`, in stacking order, front first.
#[derive(Debug, Clone, Default)]
pub struct Windows {
    pub file: String,
    pub all: Vec<(String, String)>,
    /// The files open without a window (SCH-05 §2.4), for `DatabaseNames`.
    pub hidden: Vec<String>,
    /// The front window as last drawn, for calculations no script runs
    /// (layout calculations, calculation fields): CAL-21
    /// GetLayoutObjectAttribute, the window's `Get` flags.
    pub front: Front,
    /// The session's `$$` variables as last drawn, for the same
    /// calculations (hide conditions, labels, portal filters).
    pub globals: fmstore::runtime::callstack::Vars<Value>,
    /// The `$$` variables set since: see [`SetGlobals`].
    pub set: SetGlobals,
    /// The active portal row as (occurrence, record): a related field of
    /// that occurrence reads that record, not the first related one. On
    /// [`CREATION_ROW`] it reads none.
    pub portal_row: Option<(u32, usize)>,
    /// The portal row being drawn, for its objects' fields and calculations.
    pub drawn: DrawnRow,
    /// The related records made and not committed yet, as (table, record
    /// id): see [`Database::is_uncommitted`].
    pub made: Vec<(u32, u32)>,
}

/// A row of a portal on occurrence `to`, on `record` ([`CREATION_ROW`]: the
/// empty last one), and the layout's occurrence and record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowOf {
    pub to: u32,
    pub record: usize,
    pub layout: (u32, usize),
}

/// [`Windows::drawn`]: set by what draws a row, through `&Database` (print).
#[derive(Debug, Default)]
pub struct DrawnRow(std::sync::Mutex<Option<RowOf>>);

impl Clone for DrawnRow {
    fn clone(&self) -> Self {
        DrawnRow(std::sync::Mutex::new(self.get()))
    }
}

impl DrawnRow {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<RowOf>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn get(&self) -> Option<RowOf> {
        *self.lock()
    }
    /// The row at `(occurrence, record)` of a layout on `layout`; none
    /// without a layout record, or when `at` is the layout's own.
    pub fn set(&self, layout: (u32, Option<usize>), at: (u32, Option<usize>)) {
        let row = layout.1.filter(|_| at.0 != layout.0).map(|r| RowOf {
            to: at.0,
            record: at.1.unwrap_or(CREATION_ROW),
            layout: (layout.0, r),
        });
        *self.lock() = row;
    }
    pub fn clear(&self) {
        *self.lock() = None;
    }
}

/// The `$$` variables calculation fields set as they are evaluated (CAL-03
/// §1, §2), over [`Windows::globals`]; whoever keeps the session's takes
/// them ([`SetGlobals::take`]).
#[derive(Debug, Default)]
pub struct SetGlobals(std::sync::Mutex<fmstore::runtime::callstack::Vars<Value>>);

impl Clone for SetGlobals {
    fn clone(&self) -> Self {
        SetGlobals(std::sync::Mutex::new(self.lock().clone()))
    }
}

impl SetGlobals {
    fn lock(&self) -> std::sync::MutexGuard<'_, fmstore::runtime::callstack::Vars<Value>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn get(&self, name: &str, rep: usize) -> Option<Value> {
        let key = fmstore::runtime::callstack::key(name, rep as i64);
        self.lock().get(&key).cloned()
    }
    pub fn set(&self, name: &str, rep: usize, v: Value) {
        let key = fmstore::runtime::callstack::key(name, rep as i64);
        self.lock().insert(key, v);
    }
    pub fn take(&self) -> fmstore::runtime::callstack::Vars<Value> {
        std::mem::take(&mut self.lock())
    }
}

/// [`Windows::portal_row`]'s record on the portal's empty last row, where
/// setting a field creates a related record.
pub const CREATION_ROW: usize = usize::MAX;

impl Windows {
    /// The active portal row's record when it is one of `records`, the
    /// related records of occurrence `to`; else the first of them.
    fn portal_row_in(&self, to: u32, records: &[usize]) -> Option<usize> {
        if self.portal_row == Some((to, CREATION_ROW)) {
            return None;
        }
        self.portal_row
            .filter(|(o, r)| *o == to && records.contains(r))
            .map(|(_, r)| r)
            .or(records.first().copied())
    }
}

/// What the front window answers for calculation `(table, occurrence,
/// record)`; `None` leaves the calculation engine's default.
pub trait FrontWindow: Send + Sync {
    fn function(
        &self,
        db: &Database,
        at: (u32, u32, Option<usize>),
        name: &str,
        args: &[Value],
    ) -> Option<Value>;
    fn get(&self, db: &Database, at: (u32, u32, Option<usize>), flag: &str) -> Option<Value>;
}

/// [`Windows::front`]: set by the application.
#[derive(Clone, Default)]
pub struct Front(pub Option<std::sync::Arc<dyn FrontWindow>>);

impl std::fmt::Debug for Front {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "Front(set)"
        } else {
            "Front(none)"
        })
    }
}

thread_local! {
    /// Inside a [`FrontWindow`] call: a calculation it evaluates (a hide
    /// condition) does not ask it again.
    static IN_FRONT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with the front window of `db`, unless already inside it.
fn with_front<T>(db: &Database, f: impl FnOnce(&dyn FrontWindow) -> Option<T>) -> Option<T> {
    let w = db.windows.front.0.as_ref()?;
    if IN_FRONT.with(std::cell::Cell::get) {
        return None;
    }
    IN_FRONT.with(|c| c.set(true));
    let out = f(w.as_ref());
    IN_FRONT.with(|c| c.set(false));
    out
}

impl Windows {
    /// `WindowNames` (no argument: every file's windows; `""`: this
    /// file's; a name: that file's).
    pub fn names(&self, file: Option<&str>) -> String {
        let want = match file {
            Some("") => Some(self.file.as_str()),
            f => f,
        };
        let names: Vec<&str> = self
            .all
            .iter()
            .filter(|(f, _)| want.is_none_or(|w| w.eq_ignore_ascii_case(f)))
            .map(|(_, w)| w.as_str())
            .collect();
        names.join("\r")
    }

    /// `DatabaseNames` (CAL-20 §2.2): `first`, then every open file, the
    /// hidden ones last, each once.
    fn files(&self, first: &str) -> String {
        let mut out: Vec<&str> = Vec::new();
        let open = self.all.iter().map(|(f, _)| f).chain(&self.hidden);
        for f in first.split('\r').chain(open.map(String::as_str)) {
            if !f.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(f)) {
                out.push(f);
            }
        }
        out.join("\r")
    }
}

/// Fingerprints of the records of the last file images loaded or saved
/// ([`Database::save`]): per image (keyed by the fingerprint of its
/// bytes), per table, record id → fingerprint of its stored values. A
/// save from an image not listed reads every record. The flag: written by
/// a save, so every node is declared ([`fmstore::update::declare`]), and
/// the next save does not walk the whole file again. Shared by clones;
/// the last two images are kept (a clone saved apart does not evict the
/// image the original goes on from).
#[derive(Debug, Clone, Default)]
pub struct SavedRecords(std::sync::Arc<std::sync::Mutex<Vec<(u64, Prints, bool)>>>);

/// Per table, record id → fingerprint of its stored values, and its
/// modification count (REC-01 §4: a commit that changes no value counts).
type Prints = BTreeMap<u32, std::collections::HashMap<u32, (u64, u32)>>;

impl SavedRecords {
    /// The fingerprints of image `file` (a fingerprint of its bytes), and
    /// whether its nodes are known to be declared.
    fn get(&self, file: u64) -> (Prints, bool) {
        let l = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        l.iter()
            .find(|(f, ..)| *f == file)
            .map(|(_, p, declared)| (p.clone(), *declared))
            .unwrap_or_default()
    }

    fn put(&self, file: u64, prints: Prints, declared: bool) {
        let mut l = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        l.retain(|(f, ..)| *f != file);
        l.push((file, prints, declared));
        if l.len() > 2 {
            l.remove(0);
        }
    }
}

fn fingerprint<H: std::hash::Hash>(x: &H) -> u64 {
    use std::hash::Hasher;
    let mut h = std::hash::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

/// Fingerprint of a record's stored values (empty ones are not stored).
fn values_print(values: &BTreeMap<u32, String>) -> u64 {
    let stored: Vec<_> = values.iter().filter(|(_, s)| !s.is_empty()).collect();
    fingerprint(&stored)
}

/// The style runs of value `key` fitted to its new text `v` (APP-11:
/// typing keeps the runs; a value replaced as a whole loses them).
fn refit(styles: &mut BTreeMap<u32, Styled>, key: u32, v: &str) {
    if let Some(s) = styles.get(&key) {
        match s.fit(v) {
            Some(n) => {
                styles.insert(key, n);
            }
            None => {
                styles.remove(&key);
            }
        }
    }
}

/// [`values_print`] with the style runs stored with them (APP-11): the
/// same as `values_print` for a record without any.
fn record_print(values: &BTreeMap<u32, String>, styles: &BTreeMap<u32, Styled>) -> u64 {
    let p = values_print(values);
    let s = fitted(values, styles);
    if s.is_empty() {
        p
    } else {
        fingerprint(&(p, s))
    }
}

/// Where the files of external storage lie, beside [`Database::base_folder`].
#[derive(Debug, Clone, Default)]
pub struct OpenFolders {
    /// The folder each (table, field) with open storage keeps its files in,
    /// under the base folder (REC-08 §2.1), when it is a text constant.
    pub fields: BTreeMap<(u32, u32), String>,
    /// The base folders but the first, by identifier (CNT-D1 R6): each
    /// stored file names its own.
    pub other_bases: BTreeMap<u32, String>,
}

/// [`OpenFolders::fields`] of `file`.
fn open_folders(
    file: &fmp12::File,
    tables: &[fmp12::schema::Table],
) -> Result<BTreeMap<(u32, u32), String>, fmp12::Error> {
    let mut out = BTreeMap::new();
    for t in tables {
        let open = |f: &&fmp12::schema::Field| {
            f.external_storage() == Some(fmp12::containers::Storage::Open)
        };
        let mut catalog = None;
        for (id, _) in t.fields.iter().filter(|(_, f)| open(f)) {
            // The table's catalog alone: its records may be many.
            let c = match &catalog {
                Some(c) => c,
                None => catalog.insert(file.subset(|a, b| a == t.id && b == Some(3))?),
            };
            let folder = fmstore::containers::external_folder(c.bytes(), t.id, *id);
            if let Ok(Some(mut dir)) = folder {
                if !dir.is_empty() && !dir.ends_with('/') {
                    dir.push('/');
                }
                out.insert((t.id, *id), dir);
            }
        }
    }
    Ok(out)
}

/// What [`Prints`] keeps of `r`.
fn print_of(r: &Record) -> (u64, u32) {
    (record_print(&r.values, &r.styles), r.modifications)
}

/// The file's custom functions, as listed and as the calculation engine
/// calls them.
#[derive(Debug, Clone, Default)]
pub struct CustomFunctions {
    /// Folders included, in display order.
    pub list: Vec<fmp12::custom_functions::CustomFunction>,
    /// Calculation of each function (by id) as FileMaker shows it.
    pub formulas: BTreeMap<u32, String>,
    /// By lower-case name, parsed.
    pub by_name: std::collections::HashMap<String, std::sync::Arc<calc::CustomFunction>>,
}

impl CustomFunctions {
    fn load(file: &fmp12::File, names: &EvalNames) -> Result<Self, fmp12::Error> {
        use fmp12::custom_functions::Kind;
        let list = fmp12::custom_functions::read(file)?;
        let fns: Vec<_> = list.iter().filter(|f| f.kind == Kind::Function).collect();
        let shown = fmp12::calc::FileNames::load(file)?;
        let mut out = CustomFunctions::default();
        for f in &fns {
            out.formulas.insert(f.id, f.formula(&shown));
            // The engine's spelling of field names (`${…}`).
            let src = fmp12::calc::decompile(&f.tokens, 0, names).unwrap_or_default();
            let c = calc::CustomFunction::new(&f.name, f.params.clone(), &src, &|n| {
                fns.iter()
                    .find(|g| g.name.eq_ignore_ascii_case(n))
                    .map(|g| g.params.len())
            });
            out.by_name
                .insert(f.name.to_lowercase(), std::sync::Arc::new(c));
        }
        out.list = list;
        Ok(out)
    }
}

pub use external::{ExternalFiles, Further, NO_CRITERION, Origin, Reached, TABLES_MISSING};

pub use access::{
    ADMIN_ACCOUNT, Action, DENIED_MESSAGE, FIELD_DENIED, NO_ACCESS_TEXT, NO_ACCOUNT, PRIVILEGES,
    READ_ONLY, RECORD_DENIED,
};

/// Who is logged in (`None`: a database built in memory, no restrictions)
/// and the error of the last refused action.
#[derive(Debug, Clone, Default)]
pub struct Access {
    pub session: Option<fmp12::security::Session>,
    pub denied: Option<u32>,
    /// The file's accounts and privileges, with the changes script steps
    /// made (Add Account, Change Password…).
    pub security: Option<fmp12::security::Security>,
    /// Those changes, each with the account that made it: FileMaker
    /// commits a step's change as the account running it, so
    /// [`Database::save`] writes them in order, each authorized by its own
    /// session.
    pub pending: Vec<(fmp12::security::Session, fmp12::security::Security)>,
    /// The file is read-only on disk: the account steps give 6 and write
    /// nothing (SEC-01 v1.2 L20).
    pub read_only: bool,
    /// A file hosted elsewhere, of which only the records are here: its
    /// schema is not changed ([`Database::may_edit_schema`]).
    pub hosted: bool,
    /// The records (table, index) the account may not view, in a file
    /// another one shows ([`Database::into_external`]).
    pub hidden: BTreeSet<(u32, usize)>,
    /// A script with full access privileges is running a step (CAL-30
    /// §2.3): nothing is refused.
    pub elevated: bool,
    /// The layout the user, or a Data API request, works on records
    /// through: its « Records via this layout » privilege applies too.
    /// `None` while a script runs (Claris help: layout privileges do not
    /// protect the data from scripts).
    pub layout: Option<u32>,
    /// The records (table, record id) this account made, or was let edit,
    /// and has not committed: a limited right is judged on the committed
    /// record, not on the open edit (FileMaker 26; 🔸 for a new record).
    pub open: BTreeSet<(u32, u32)>,
}

/// Names for decompiling calculations into `calc`-parsable source.
struct EvalNames<'a> {
    tables: &'a [fmp12::schema::Table],
    tos: &'a [fmp12::graph::TableOccurrence],
    customs: Vec<(u32, String)>,
    /// [`Database::closed`]'s tables: no field name is known there.
    closed: &'a [Table],
}

/// Calculation token streams: (table, field) -> (key 4, key 5).
type Streams = BTreeMap<(u32, u32), (Vec<u8>, Vec<u8>)>;

/// The token streams of the fields' calculations (sub-node 5), of their
/// validation calculations (sub-node 25) and of their custom messages
/// (sub-node 32). (Range bounds, keys 33 and 34, come with the schema:
/// SCH-03.)
fn calc_streams(file: &fmp12::File) -> Result<[Streams; 3], fmp12::Error> {
    let [mut streams, mut checks, mut messages] = [const { Streams::new() }; 3];
    file.walk_where(
        |_, b| b == Some(3),
        |path, c| {
            let (Some(p), fmp12::Chunk::Kv { key, data }) = (fmp12::int_path(path), c) else {
                return;
            };
            let e = match p.as_slice() {
                [t, 3, 5, f, 5] => streams.entry((*t, *f)).or_default(),
                [t, 3, 5, f, 25] => checks.entry((*t, *f)).or_default(),
                [t, 3, 5, f, 32] => messages.entry((*t, *f)).or_default(),
                _ => return,
            };
            match key {
                4 => e.0 = data.to_vec(),
                5 => e.1.extend_from_slice(data),
                _ => {}
            }
        },
    )?;
    Ok([streams, checks, messages])
}

/// The formulas of `file`'s calculated fields spelled with the names of
/// `named`, a later state of the same file: they differ from that state's
/// only where the formula itself changed, not where a name did.
fn formulas_named_in(
    file: &fmp12::File,
    named: &fmp12::File,
) -> Result<BTreeMap<(u32, u32), String>, fmp12::Error> {
    let names = EvalNames {
        tables: &[&fmp12::schema::tables(named)?[..], named.external_tables()].concat(),
        tos: &fmp12::graph::table_occurrences(named)?,
        customs: fmp12::custom_functions::read(named)?
            .into_iter()
            .map(|f| (f.id, f.name))
            .collect(),
        closed: &[],
    };
    let [streams, ..] = calc_streams(file)?;
    let text = |(at, (k4, k5)): ((u32, u32), (Vec<u8>, Vec<u8>))| {
        let to = fmp12::calc::context(&k4).unwrap_or(0);
        Some((at, fmp12::calc::decompile(&k5, to, &names).ok()?))
    };
    Ok(streams.into_iter().filter_map(text).collect())
}

impl fmp12::calc::Names for EvalNames<'_> {
    fn field(&self, to: u32, field: u32) -> Option<String> {
        let bt = self.tos.iter().find(|t| t.id == to)?.base_table;
        if self.closed.iter().any(|t| t.id == bt) {
            return Some(format!("${{field {field}}}"));
        }
        let t = self.tables.iter().find(|t| t.id == bt)?;
        Some(format!("${{{}}}", t.fields.get(&field)?.name))
    }
    fn occurrence(&self, to: u32) -> Option<String> {
        Some(format!(
            "${{{}}}",
            self.tos.iter().find(|t| t.id == to)?.name
        ))
    }
    fn custom_function(&self, id: u32) -> Option<String> {
        let (_, n) = self.customs.iter().find(|(i, _)| *i == id)?;
        Some(n.clone())
    }
}

impl Database {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self, fmp12::Error> {
        Self::load(&fmp12::File::open(path)?)
    }

    /// Loads a file, logged in by its File Options ("Log in using").
    /// A protected file gives [`fmp12::Error::LoginRequired`]: open it with
    /// [`Database::load_as`].
    pub fn load(file: &fmp12::File) -> Result<Self, fmp12::Error> {
        let sec = crate::access::load_security(file)?;
        if sec.accounts.is_empty() {
            return Self::load_with(file, None);
        }
        let session = sec.login_auto().ok_or(fmp12::Error::LoginRequired)?;
        Self::load_with(file, Some(session))
    }

    fn load_with(
        file: &fmp12::File,
        session: Option<fmp12::security::Session>,
    ) -> Result<Self, fmp12::Error> {
        Self::load_except(file, session, &BTreeSet::new())
    }

    /// [`Database::load_with`] without the records and containers of the
    /// tables `kept` ([`Database::reload_schema`] keeps the ones in memory).
    pub(crate) fn load_except(
        file: &fmp12::File,
        session: Option<fmp12::security::Session>,
        kept: &BTreeSet<u32>,
    ) -> Result<Self, fmp12::Error> {
        let schema = fmp12::schema::tables(file)?;
        let occurrences = fmp12::graph::table_occurrences(file)?;
        let [streams, checks, messages] = calc_streams(file)?;
        let named = [&schema, file.external_tables()].concat();
        let names = EvalNames {
            tables: &named,
            tos: &occurrences,
            customs: fmp12::custom_functions::read(file)?
                .into_iter()
                .map(|f| (f.id, f.name))
                .collect(),
            closed: &[],
        };
        let custom_functions = CustomFunctions::load(file, &names)?;
        let mut tables = Vec::new();
        for t in &schema {
            let fields = t
                .fields
                .iter()
                .map(|(id, f)| {
                    let stream = streams.get(&(t.id, *id));
                    let context = stream
                        .and_then(|(k4, _)| fmp12::calc::context(k4))
                        .unwrap_or(0);
                    let source =
                        stream.and_then(|(_, k5)| fmp12::calc::decompile(k5, context, &names).ok());
                    // The same node holds a calculated field's formula or an auto-enter calculation.
                    let (calc, auto_calc) = if f.kind() == FieldKind::Calculated {
                        (source, None)
                    } else {
                        (None, source.filter(|_| f.auto_calculation()))
                    };
                    let v = f.validation();
                    let check_contexts = [&checks, &messages].map(|s| {
                        let k4 = s.get(&(t.id, *id)).map(|(k4, _)| k4);
                        k4.and_then(|k| fmp12::calc::context(k)).unwrap_or(context)
                    });
                    let validation_calc = checks
                        .get(&(t.id, *id))
                        .filter(|_| v.calculation)
                        .and_then(|(_, k5)| {
                            fmp12::calc::decompile(k5, check_contexts[0], &names).ok()
                        });
                    Field {
                        id: *id,
                        name: f.name.clone(),
                        kind: f.kind(),
                        data_type: f.data_type(),
                        calc,
                        auto_calc,
                        validation_calc,
                        range: v.range.then(|| f.range.clone()),
                        context,
                        def: fmp12::schema::Field {
                            check_contexts,
                            ..f.clone()
                        },
                    }
                })
                .collect();
            let skip = kept.contains(&t.id);
            let mut records: Vec<Record> = if skip {
                Vec::new()
            } else {
                fmp12::schema::records_counted(file, t)?
                    .into_iter()
                    .map(|(id, (values, modifications, styles))| Record {
                        id,
                        values,
                        modifications,
                        // FileMaker stores the results in the record.
                        calc_basis: Some(FROM_FILE),
                        styles,
                        calc_styles: BTreeMap::new(),
                    })
                    .collect()
            };
            let last = fmp12::save::last_record_id(file, t.id)?;
            let mut globals = read_globals(file.bytes(), t.id)?;
            let containers = if skip {
                BTreeMap::new()
            } else {
                fmp12::containers::read(file, t.id)?
            };
            let texts = records.iter_mut().map(|r| &mut r.values);
            let texts = texts.chain([&mut globals.0]);
            let missing_containers = container_texts(t, &containers, texts);
            tables.push(Table {
                id: t.id,
                name: t.name.clone(),
                comment: t.comment.clone(),
                // FileMaker never reuses the id of a deleted record.
                next_record_id: records.iter().map(|r| r.id).fold(last, u32::max),
                fields,
                records: records.into(),
                containers,
                missing_containers,
                globals: globals.0.into(),
                held_globals: Tracked::default(),
                global_styles: globals.1,
                global_calc_styles: BTreeMap::new(),
            });
        }
        let saved = SavedRecords::default();
        let prints = tables
            .iter()
            .filter(|t| !kept.contains(&t.id))
            .map(|t| {
                let p = t.records.iter().map(|r| (r.id, print_of(r)));
                (t.id, p.collect())
            })
            .collect();
        saved.put(fingerprint(&file.bytes()), prints, false);
        Ok(Database {
            saved,
            recalc: Recalc::default(),
            windows: Windows::default(),
            external_lists: Default::default(),
            external: Default::default(),
            reached: Default::default(),
            closed: Vec::new(),
            origin: None,
            joins: Default::default(),
            visited: Default::default(),
            auto_off: Default::default(),
            typed: Default::default(),
            tables,
            relationships: fmp12::graph::relationships(file)?,
            layouts: fmp12::layouts::layouts(file)?,
            // [`Self::reload`] keeps those in memory.
            scripts: if kept.is_empty() {
                script_names(&fmp12::scripts::scripts_outline(file)?)
            } else {
                Vec::new()
            },
            themes: fmp12::theme::themes(file)?,
            value_lists: fmp12::valuelists::value_lists(file)?,
            accounts: fmp12::security::accounts(file)?,
            privilege_sets: fmp12::security::privilege_sets(file)?,
            locale: {
                let mut l = fmp12::schema::locale(file)?;
                l.elements = format::read_elements(file.bytes(), l.language).or(l.elements);
                l
            },
            data_entry: fmstore::file_options::read_data_entry(file.bytes())
                .ok()
                .flatten()
                .map(fmstore::file_options::TextEntry::option)
                .unwrap_or_default(),
            occurrences,
            custom_functions,
            base_folder: fmstore::containers::base_folder(file.bytes()).unwrap_or_default(),
            container_dir: None,
            container_folders: Vec::new(),
            open_folders: OpenFolders {
                fields: open_folders(file, &schema)?,
                other_bases: fmstore::containers::base_folders(file.bytes())
                    .unwrap_or_default()
                    .split_off(&1),
            },
            encrypted_at_rest: file.is_encrypted(),
            pictures: fmp12::containers::layout_pictures(file)?,
            access: Access {
                session,
                denied: None,
                security: Some(fmp12::security::Security::load(file)?),
                pending: Vec::new(),
                read_only: false,
                hosted: false,
                hidden: BTreeSet::new(),
                elevated: false,
                layout: None,
                open: BTreeSet::new(),
            },
        })
    }

    /// A table of this file, or of another file it shows.
    pub fn table(&self, id: u32) -> Option<&Table> {
        self.tables
            .iter()
            .find(|t| t.id == id)
            .or_else(|| self.foreign(id)?.table(id))
            .or_else(|| self.closed.iter().find(|t| t.id == id))
    }

    /// The file locale (LOC-01): the preset nearest the file's language.
    /// Conversions and `Evaluate` follow it.
    pub fn file_locale(&self) -> calc::Locale {
        format::elements(&self.locale)
    }

    /// The Use System Formats state on opening the file (LOC-01 §2.3):
    /// from its *Data entry* choice.
    // ponytail: « Ask » shows no dialog and takes the system's settings,
    // as `fmlocale::active_locale` does.
    pub fn system_formats_on_open(&self) -> bool {
        let system = fmlocale::system_locale();
        fmlocale::UseSystemFormats::on_open(self.data_entry, self.file_locale(), system, || {
            fmlocale::AskChoice::System
        })
        .0
    }

    /// Whether the file's formats differ from the system's, in what a file
    /// holds of them: Format › Use System Formats is shown only then
    /// (LOC-01 v1.4 §2.10).
    pub fn formats_differ(&self) -> bool {
        let held = |el: calc::Locale| {
            let language = u32::try_from(el.id_num).unwrap_or(21);
            fmstore::locale_data::LocaleData::of(el).apply(calc::value::preset(language))
        };
        held(self.file_locale()) != held(fmlocale::system_locale())
    }

    /// The active locale (LOC-01 §2.4.1): the system's in Use System
    /// Formats state 1, the file's in state 0. A formula the user types is
    /// read with it (its decimal separator).
    pub fn active_locale(&self) -> calc::Locale {
        calc::functions::use_system_formats().active(self.file_locale(), fmlocale::system_locale())
    }

    /// Applies a schema edit ("Manage Database") to `file`, which must be
    /// the file this database was loaded from, and reloads the schema
    /// (tables, fields, occurrences, layouts). Records not saved yet are
    /// kept; values of deleted fields and tables are dropped.
    pub fn edit_schema<T>(
        &mut self,
        file: &mut fmp12::File,
        edit: impl FnOnce(&mut Editor) -> Result<T, EditError>,
    ) -> Result<T, EditError> {
        self.may_edit_schema()?;
        self.edit_file(file, edit)
    }

    /// The schema editor of `file`, its changes signed as FileMaker does
    /// (SCH-01 §2.4): the user name and the session's account.
    pub fn editor(&self, file: &fmp12::File) -> Result<Editor, fmp12::Error> {
        let mut ed = Editor::open(file)?;
        let account = self.session().map_or("Admin", |s| s.account_name());
        ed.sign(&calc::functions::user_name(), account);
        Ok(ed)
    }

    fn edit_file<T>(
        &mut self,
        file: &mut fmp12::File,
        edit: impl FnOnce(&mut Editor) -> Result<T, EditError>,
    ) -> Result<T, EditError> {
        let mut ed = self.editor(file)?;
        let out = edit(&mut ed)?;
        self.reload(file, ed.finish()?)?;
        Ok(out)
    }

    /// Replaces `file` with `bytes`, the same file with its schema changed
    /// (a schema edit, or a paste through `fmstore::clipboard`), and
    /// reloads the schema as [`Database::edit_schema`] does.
    pub fn reload_schema(
        &mut self,
        file: &mut fmp12::File,
        bytes: Vec<u8>,
    ) -> Result<(), EditError> {
        self.may_edit_schema()?;
        self.reload(file, bytes)
    }

    /// SEC-02 §2.1: the schema is changed with full access only, as the
    /// Manage dialogs and script steps open.
    pub fn may_edit_schema(&self) -> Result<(), EditError> {
        if self.access.hosted {
            let why = "The schema of a hosted file cannot be changed through the Data API.";
            return Err(EditError::Invalid(why.into()));
        }
        if self.full_access() {
            return Ok(());
        }
        Err(EditError::Invalid(DENIED_MESSAGE.into()))
    }

    /// The scripts were edited: `list` is what the file will hold.
    pub fn set_scripts(&mut self, list: &[fmp12::scripts::Script]) {
        self.scripts = script_names(list);
    }

    fn reload(&mut self, file: &mut fmp12::File, bytes: Vec<u8>) -> Result<(), EditError> {
        // The accounts changed by script steps go in with the edit: the new
        // database reads them from the file.
        let new = file.replaced(self.save_security(bytes)?)?;
        let kept = self.tables.iter().map(|t| t.id).collect();
        let mut fresh = Database::load_except(&new, self.access.session.clone(), &kept)?;
        // Calculations defined or changed, by table (CAL-03 §2.1).
        let mut defined = Vec::new();
        // The formulas before the edit, with the names after it: the same
        // text may name another field once two were renamed.
        let mut was = None;
        for t in fresh.tables.iter_mut() {
            let Some(old) = self.tables.iter_mut().find(|o| o.id == t.id) else {
                continue;
            };
            let mut reworded = |f: &Field| {
                let was = was.get_or_insert_with(|| formulas_named_in(file, &new));
                let was = was.as_ref().ok().and_then(|w| w.get(&(t.id, f.id)));
                was != f.calc.as_ref()
            };
            let changed: Vec<u32> = t
                .fields
                .iter()
                .filter(|f| f.kind == FieldKind::Calculated)
                .filter(|f| {
                    old.field(f.id).is_none_or(|o| {
                        o.kind != f.kind
                            || o.data_type != f.data_type
                            || reworded(f)
                            || o.def.stored() != f.def.stored()
                            || o.def.global() != f.def.global()
                            || repetitions(o) != repetitions(f)
                            || o.def.store_options().skip_if_refs_empty()
                                != f.def.store_options().skip_if_refs_empty()
                    })
                })
                .map(|f| f.id)
                .collect();
            defined.push((t.id, changed));
            // The results of a calculation made unstored go (GLB-D1 R12).
            let ids: BTreeSet<u32> = (t.fields.iter())
                .filter(|f| {
                    let stored = |f: &Field| f.def.stored() || f.def.global();
                    f.kind != FieldKind::Calculated
                        || stored(f)
                        || old
                            .field(f.id)
                            .is_none_or(|o| o.kind != f.kind || !stored(o))
                })
                .map(|f| f.id)
                .collect();
            t.records = std::mem::take(&mut old.records);
            for r in t.records.iter_mut() {
                r.values.retain(|f, _| ids.contains(&split_rep_key(*f).0));
            }
            // Repetitions a field has now hold what the file kept there when
            // it had fewer: else the next save empties them.
            let more: BTreeMap<u32, u32> = (t.fields.iter())
                .filter_map(|f| Some((f.id, repetitions(old.field(f.id)?))))
                .filter(|(f, was)| t.field(*f).is_some_and(|f| repetitions(f) > *was))
                .collect();
            // (No `?`: the records are already out of `self`.)
            if !more.is_empty()
                && let Ok(defs) = fmp12::schema::tables(&new)
                && let Some(def) = defs.iter().find(|s| s.id == t.id)
                && let Ok(mut held) = fmp12::schema::records_counted(&new, def)
            {
                for r in t.records.iter_mut() {
                    let Some((values, _, styles)) = held.remove(&r.id) else {
                        continue;
                    };
                    let hidden = |k: &u32| {
                        let (f, n) = split_rep_key(*k);
                        more.get(&f).is_some_and(|was| n > *was) && !r.values.contains_key(k)
                    };
                    let keys: Vec<u32> = values.keys().copied().filter(hidden).collect();
                    for k in keys {
                        r.values.insert(k, values[&k].clone());
                        r.styles.extend(styles.get(&k).map(|s| (k, s.clone())));
                    }
                }
            }
            t.containers = std::mem::take(&mut old.containers);
            t.missing_containers = std::mem::take(&mut old.missing_containers);
            // Global values typed since the last save stay (REC-02 §2.3),
            // for the fields still global.
            let globals = std::mem::take(&mut old.globals);
            t.globals = globals
                .into_iter()
                .filter(|(k, _)| t.is_global(*k))
                .collect::<BTreeMap<_, _>>()
                .into();
            t.global_styles = std::mem::take(&mut old.global_styles);
            t.global_styles.retain(|k, _| t.globals.contains_key(k));
            t.global_calc_styles = std::mem::take(&mut old.global_calc_styles);
            // Serial next values advanced in memory (REC-06 §2.2) stay,
            // unless the edit set the field's next value itself.
            let mut before_fields = None;
            for f in t.fields.iter_mut().filter(|f| f.def.auto_serial()) {
                let Some(o) = old
                    .field(f.id)
                    .filter(|o| o.def.serial_next != f.def.serial_next)
                else {
                    continue;
                };
                // The file's catalog before the edit, read when needed.
                let before = before_fields
                    .get_or_insert_with(|| {
                        fmstore::fields::read_fields(file.bytes(), t.id).unwrap_or_default()
                    })
                    .fields
                    .get(&f.id)
                    .and_then(|x| x.side.next_serial.clone());
                // (A missing one counts as 1, SCH-03 S01, and an edit writes it.)
                if before.as_deref().unwrap_or("1") == f.def.serial_next {
                    f.def.serial_next = o.def.serial_next.clone();
                }
            }
            t.next_record_id = t.next_record_id.max(old.next_record_id);
        }
        // The values in memory were read in these.
        let formats = std::mem::take(&mut fresh.locale.formats);
        fresh.locale = fmp12::schema::Locale {
            formats,
            ..self.locale.clone()
        };
        fresh.visited = std::mem::take(&mut self.visited);
        fresh.external_lists = std::mem::take(&mut self.external_lists);
        fresh.external = std::mem::take(&mut self.external);
        fresh.reached = std::mem::take(&mut self.reached);
        fresh.scripts = std::mem::take(&mut self.scripts);
        fresh.closed = std::mem::take(&mut self.closed);
        // A full-access script's step or a layout command may reload twice.
        fresh.access.elevated = self.access.elevated;
        fresh.access.layout = self.access.layout;
        fresh.access.read_only = self.access.read_only;
        fresh.access.hosted = self.access.hosted;
        // Where container files lie, and what the user agreed to.
        fresh.container_dir = self.container_dir.take();
        fresh.container_folders = std::mem::take(&mut self.container_folders);
        *self = fresh;
        *file = new;
        for (t, fields) in defined {
            self.redefine(t, &fields);
        }
        Ok(())
    }

    /// Erases every value of field `field` of `table`, global or in the
    /// records (GLB-D1 R10, R11): in the file at the next save.
    pub fn erase_field(&mut self, table: u32, field: u32) {
        let Some(t) = self.tables.iter_mut().find(|t| t.id == table) else {
            return;
        };
        let kept = |k: &u32| split_rep_key(*k).0 != field;
        for r in t.records.iter_mut() {
            r.values.retain(|k, _| kept(k));
            r.styles.retain(|k, _| kept(k));
        }
        t.globals.retain(|k, _| kept(k));
        t.global_styles.retain(|k, _| kept(k));
    }

    /// Adds a custom function; returns its id.
    pub fn add_custom_function(
        &mut self,
        file: &mut fmp12::File,
        spec: &CustomFunctionSpec,
    ) -> Result<u32, EditError> {
        self.edit_schema(file, |ed| ed.add_custom_function(spec))
    }

    /// Replaces custom function `id`.
    pub fn set_custom_function(
        &mut self,
        file: &mut fmp12::File,
        id: u32,
        spec: &CustomFunctionSpec,
    ) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.set_custom_function(id, spec))
    }

    /// Deletes custom function `id`.
    pub fn delete_custom_function(
        &mut self,
        file: &mut fmp12::File,
        id: u32,
    ) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.delete_custom_function(id))
    }

    /// Reads the files of containers kept in open external storage, from
    /// the folder `dir` of the database (FORMAT.md §13). Files that are
    /// missing, or whose size or MD5 is not the stored one (as
    /// `fmstore::containers::read` refuses them), stay unread (FileMaker
    /// then shows the file name only). Secure storage files are read at
    /// their SEC-04 path and decrypted (the stored MD5 refuses nothing,
    /// SEC-04 §2.5). A file outside `dir` is not looked for, unless the
    /// user agreed to its folder ([`Self::container_folders`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_external_containers(&mut self, dir: &std::path::Path) {
        use fmstore::containers::md5;
        let places = self.container_places(dir);
        self.container_dir = Some(dir.to_path_buf());
        let read = |base, p: String| std::fs::read(places.at(base, &p).ok()?).ok();
        for t in self.tables.iter_mut() {
            for s in t.containers.values_mut() {
                let Some(x) = s.external() else { continue };
                // Inserted since, not written yet: not on disk.
                if s.uid.is_none() && s.external_data.is_some() {
                    continue;
                }
                if x.path().is_some() {
                    let whole = |x: fmp12::containers::External| {
                        read(x.base, x.path()?)
                            .filter(|b| b.len() as u64 == x.size && md5(b) == x.md5)
                    };
                    let previews = s.outside_previews().into_iter();
                    s.external_previews =
                        previews.filter_map(|(k, x)| Some((k, whole(x)?))).collect();
                    s.external_data = whole(x);
                    continue;
                }
                s.external_data = s
                    .secure_path()
                    .and_then(|p| read(x.base, p))
                    .and_then(|b| s.decrypt_secure(&b));
            }
        }
    }

    /// The folders outside `dir`, the database's, where the file says its
    /// container files lie, and the user has not agreed to
    /// ([`Self::container_folders`]): nothing is read or written there.
    pub fn outside_container_folders(&self, dir: &std::path::Path) -> BTreeSet<std::path::PathBuf> {
        let places = self.container_places(dir);
        let fields = self.tables.iter().flat_map(|t| &t.fields);
        let new = fields
            .filter(|f| f.def.external_storage().is_some())
            .filter_map(|_| places.at(0, "").err());
        let stored = self.tables.iter().flat_map(|t| t.containers.values());
        stored
            .filter_map(|s| {
                let x = s.external()?;
                let path = x.path().or_else(|| s.secure_path())?;
                places.at(x.base, &path).err()
            })
            .chain(new)
            // In a folder already allowed: a name that is no file name.
            .filter(|f| !places.allowed().any(|a| f.starts_with(a)))
            .collect()
    }

    /// The base folder of external storage for a database in `dir`, in full.
    pub fn container_base(&self, dir: &std::path::Path) -> std::path::PathBuf {
        self.container_places(dir).base
    }

    fn container_places(&self, dir: &std::path::Path) -> ContainerPlaces {
        let bases = (self.base_folder.as_str(), &self.open_folders.other_bases);
        ContainerPlaces::new(dir, bases, &self.container_folders)
    }

    /// The containers whose files a copy of the database to `dir`, not the
    /// folder it was read from, would leave behind: they were not read
    /// (missing, changed, or in a folder the user did not agree to), so
    /// [`Self::write_external_containers`] has nothing to write. Their paths
    /// under the base folder.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn containers_left_behind(&self, dir: &std::path::Path) -> Vec<String> {
        let root = self.container_places(dir).root;
        let own = self.container_dir.as_ref();
        if own.is_none_or(|d| full_path(&d.join(".")) == root) {
            return Vec::new();
        }
        let all = self.tables.iter().flat_map(|t| t.containers.values());
        all.filter(|s| s.streams.contains_key(b"REMO"))
            .flat_map(|s| {
                let content = s.external_data.is_none().then(|| {
                    let path = s.external().and_then(|x| x.path());
                    path.or_else(|| s.secure_path())
                        .unwrap_or_else(|| s.name.clone())
                });
                let previews = s.outside_previews().into_iter();
                let previews = previews.filter(|(k, _)| !s.external_previews.contains_key(k));
                content
                    .into_iter()
                    .chain(previews.filter_map(|(_, x)| x.path()))
            })
            .collect()
    }

    /// The first file that would keep a container's from its place when the
    /// database, or a copy, goes to `dir`, not the folder it was read from:
    /// another file has its name there, and the container would be lost. To
    /// be asked before the database is written there.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn container_in_the_way(
        &self,
        dir: &std::path::Path,
    ) -> std::io::Result<Option<std::path::PathBuf>> {
        let places = self.container_places(dir);
        let own = self.container_dir.as_ref();
        if own.is_some_and(|d| full_path(&d.join(".")) == places.root) {
            return Ok(None);
        }
        for s in self.tables.iter().flat_map(|t| t.containers.values()) {
            let secure = s.streams.contains_key(b"ENCR");
            // [`Self::place_external_containers`] replaces the file of a
            // new secure one: its name is made from its key.
            let (Some(x), Some(data), false) =
                (s.external(), &s.external_data, secure && s.uid.is_none())
            else {
                continue;
            };
            let place = x.path().or_else(|| s.secure_path());
            let Some(path) = place.and_then(|p| places.at(x.base, &p).ok()) else {
                continue;
            };
            if !path.exists() {
                continue;
            }
            let there = std::fs::read(&path)?;
            let same = match secure {
                true => s.decrypt_secure(&there).as_ref() == Some(data),
                false => there == *data,
            };
            if !same {
                return Ok(Some(path));
            }
        }
        for s in self.tables.iter().flat_map(|t| t.containers.values()) {
            for (k, x) in s.outside_previews() {
                let path = x.path().and_then(|p| places.at(x.base, &p).ok());
                let path = path.filter(|p| p.exists());
                if let (Some(path), Some(data)) = (path, s.external_previews.get(&k))
                    && std::fs::read(&path)? != *data
                {
                    return Ok(Some(path));
                }
            }
        }
        Ok(None)
    }

    /// Writes the files of containers kept in external storage into the
    /// folder `dir` of the database the records were saved to, in
    /// FileMaker's layout (`<base directory>/<Table>/<Field>/<name>`, or
    /// encrypted under `<base directory>/Secure/…`).
    /// Files already there are left alone. Returns the files written.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn write_external_containers(
        &self,
        dir: &std::path::Path,
    ) -> std::io::Result<Vec<std::path::PathBuf>> {
        let mut out = Vec::new();
        self.place_external_containers(dir, &mut out)?;
        Ok(out.into_iter().map(|x| x.0).collect())
    }

    /// [`Self::write_external_containers`]; the files written go to `out`,
    /// with the bytes they replaced, also when one fails
    /// ([`remove_placed`] undoes them). `Err` too, once the others are
    /// written, when a new file finds another one under its name, or has
    /// its place in a folder the user did not agree to: neither is lost
    /// without a word.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn place_external_containers(
        &self,
        dir: &std::path::Path,
        out: &mut Placed,
    ) -> std::io::Result<()> {
        let places = self.container_places(dir);
        let mut taken = None;
        for t in &self.tables {
            for s in t.containers.values() {
                let (Some((base, p)), Some(data)) = (
                    s.external()
                        .and_then(|x| Some((x.base, x.path().or_else(|| s.secure_path())?))),
                    s.external_data
                        .as_ref()
                        .and_then(|d| match s.streams.get(b"ENCR") {
                            Some(_) => s.encrypt_secure(),
                            None => Some(d.clone()),
                        }),
                ) else {
                    continue;
                };
                let path = match places.at(base, &p) {
                    Ok(path) => path,
                    Err(folder) => {
                        let e = std::io::ErrorKind::PermissionDenied;
                        let why = format!(
                            "container files not written outside the file's folder: {}",
                            folder.display()
                        );
                        taken = Some(std::io::Error::new(e, why));
                        continue;
                    }
                };
                let mut old = None;
                if path.exists() {
                    // Read from there, or seen there since.
                    if s.uid.is_some() {
                        continue;
                    }
                    let there = std::fs::read(&path)?;
                    if s.streams.contains_key(b"ENCR") {
                        // The same content, left by a deleted record under
                        // a key nothing holds any more.
                        if s.decrypt_secure(&there) == s.external_data {
                            continue;
                        }
                        old = Some(there);
                    } else {
                        if there != data {
                            let e = std::io::ErrorKind::AlreadyExists;
                            let why = format!("another file is there: {}", path.display());
                            taken = Some(std::io::Error::new(e, why));
                        }
                        continue;
                    }
                }
                if let Some(folder) = path.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                // Never a partial file under the final name.
                fmstore::session::write_atomic(&path, &data)?;
                out.push((path, old));
            }
            // The previews go with their content (CNT-D2 R4); its folder was
            // refused above when theirs is.
            for s in t.containers.values() {
                for (k, x) in s.outside_previews() {
                    let Some(path) = x.path().and_then(|p| places.at(x.base, &p).ok()) else {
                        continue;
                    };
                    let Some(data) = s.external_previews.get(&k).filter(|_| !path.exists()) else {
                        continue;
                    };
                    if let Some(folder) = path.parent() {
                        std::fs::create_dir_all(folder)?;
                    }
                    fmstore::session::write_atomic(&path, data)?;
                    out.push((path, None));
                }
            }
        }
        taken.map_or(Ok(()), Err)
    }

    /// The files of the external containers were written with the database
    /// ([`Self::place_external_containers`]): not looked at again.
    pub fn containers_placed(&mut self) {
        for t in self.tables.iter_mut() {
            let new = |s: &Stored| s.uid.is_none() && s.external_data.is_some();
            if t.containers.values().any(new) {
                let all = t.containers.values_mut();
                all.filter(|s| new(s)).for_each(|s| s.uid = Some(s.hash()));
            }
        }
    }

    /// Deletes the files of the containers that nothing holds any more, as
    /// FileMaker does when a record is deleted or a container emptied
    /// (REC-08 v1.10 §2.5.1), and the folders this leaves empty. To be
    /// called once the database, in folder `dir`, was written as `saved`,
    /// while no change can be taken back: no record or transaction is open.
    ///
    /// A deletion is for good, so a file goes only when no other container
    /// names it, it has the content the container says, and it lies in a
    /// folder the user agreed to. One that can't be deleted stays. Returns
    /// whether a container went.
    // ponytail: a deleted table's files stay (not observed).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn delete_unused_container_files(
        &mut self,
        saved: &fmp12::File,
        dir: &std::path::Path,
    ) -> Result<bool, fmp12::Error> {
        let places = self.container_places(dir);
        let outside = |s: &Stored| s.streams.contains_key(b"REMO");
        let mut gone = Vec::new();
        for t in self.tables.iter_mut() {
            let own = fmp12::graph::external_source(t.id).is_none();
            if !own || !t.containers.values().any(outside) {
                continue;
            }
            let values = (t.records.iter().flat_map(|r| r.values.values()))
                .chain(t.globals.values())
                .chain(t.held_globals.values());
            let used: BTreeSet<u32> = values
                .flat_map(|v| fmstore::containers::entry_ids(v))
                .collect();
            let unused = t.containers.iter();
            let mut unused: Vec<u32> = unused
                .filter(|(id, s)| outside(s) && !used.contains(id))
                .map(|(id, _)| *id)
                .collect();
            if !unused.is_empty() {
                // The file keeps one when in doubt.
                let kept = fmp12::containers::read(saved, t.id)?;
                unused.retain(|id| !kept.contains_key(id));
                gone.extend(unused.iter().filter_map(|id| t.containers.remove(id)));
            }
        }
        // With what the file holds, unless it is a secure one.
        let files = |s: &Stored| {
            let previews = s.outside_previews().into_iter().map(|(_, x)| x);
            let named = (s.external().into_iter().chain(previews)).filter_map(|x| {
                let (path, open) = match x.path() {
                    Some(p) => (p, true),
                    None => (s.secure_path()?, false),
                };
                Some((places.at(x.base, &path).ok()?, open.then_some(x)))
            });
            named.collect::<Vec<_>>()
        };
        // (`A.txt` counts as `a.txt`, which it is on Windows and on a Mac.)
        let name = |p: &std::path::Path| p.to_string_lossy().to_lowercase();
        if gone.is_empty() {
            return Ok(false);
        }
        let held: BTreeSet<String> = (self.tables.iter())
            .flat_map(|t| t.containers.values())
            .flat_map(files)
            .map(|(p, _)| name(&p))
            .collect();
        for s in &gone {
            for (path, is) in files(s) {
                if held.contains(&name(&path)) {
                    continue;
                }
                let Ok(there) = std::fs::read(&path) else {
                    continue;
                };
                let same = match (is, &s.external_data) {
                    (Some(x), _) => {
                        there.len() as u64 == x.size && fmstore::containers::md5(&there) == x.md5
                    }
                    (None, Some(data)) => s.decrypt_secure(&there).as_ref() == Some(data),
                    // A secure file never read: its MD5 is the encrypted one's.
                    (None, None) => s
                        .external()
                        .is_some_and(|x| fmstore::containers::md5(&there) == x.md5),
                };
                if same && std::fs::remove_file(&path).is_ok() {
                    remove_empty_folders(&path, |x| {
                        places.allowed().any(|a| x != a && x.starts_with(a))
                    });
                }
            }
        }
        Ok(true)
    }

    /// Carries the containers kept outside over to a copy with
    /// (`at_rest`) or without encryption at rest, as FileMaker Server 26's
    /// FMDeveloperTool `--enableEncryption` / `--removeEncryption` do
    /// (FORMAT.md §13): secure storage gets new keys (`REMO` flag 1 ↔ 2)
    /// and with encryption at rest open storage moves into secure storage
    /// unless `keep_open` (Keep Open Storage). The files must have been
    /// read ([`Self::read_external_containers`]); `Err` names one that
    /// was not. `Ok(true)` when a container changed.
    pub fn rekey_external_containers(
        &mut self,
        at_rest: bool,
        keep_open: bool,
    ) -> Result<bool, String> {
        use fmp12::containers::Storage;
        self.encrypted_at_rest = at_rest;
        let mut changed = false;
        for t in self.tables.iter_mut() {
            for s in t.containers.values_mut() {
                let Some(x) = s.external() else { continue };
                let fewer_folders = match x.storage {
                    Storage::Open if !at_rest || keep_open => continue,
                    Storage::Open => false,
                    Storage::Secure { fewer_folders } => {
                        let flag = s.streams.get(b"REMO").and_then(|r| r.first()).copied();
                        if flag.is_some_and(|f| (f & 3 == 2) == at_rest) {
                            continue;
                        }
                        fewer_folders
                    }
                };
                if s.external_data.is_none() {
                    return Err(format!("{}: {}", s.name, x.path().unwrap_or(x.file)));
                }
                *s = s
                    .clone()
                    .into_secure(t.id, fewer_folders, at_rest)
                    .ok_or_else(|| s.name.clone())?;
                changed = true;
            }
        }
        Ok(changed)
    }

    /// Adds a table (with its occurrence and layout); returns its id.
    pub fn add_table(&mut self, file: &mut fmp12::File, name: &str) -> Result<u32, EditError> {
        self.edit_schema(file, |ed| ed.add_table(name).map(|(t, _, _)| t))
    }

    /// Adds a field to table `table`; returns its id.
    pub fn add_field(
        &mut self,
        file: &mut fmp12::File,
        table: u32,
        spec: &FieldSpec,
    ) -> Result<u32, EditError> {
        self.edit_schema(file, |ed| ed.add_field(table, spec))
    }

    /// Replaces a field's definition (name, type, options).
    pub fn set_field(
        &mut self,
        file: &mut fmp12::File,
        table: u32,
        field: u32,
        spec: &FieldSpec,
    ) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.set_field(table, field, spec))
    }

    pub fn rename_table(
        &mut self,
        file: &mut fmp12::File,
        table: u32,
        name: &str,
    ) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.rename_table(table, name))
    }

    /// [`Editor::delete_table`].
    pub fn delete_table(
        &mut self,
        file: &mut fmp12::File,
        table: u32,
        drop_occurrences: bool,
    ) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.delete_table(table, drop_occurrences))
    }

    pub fn rename_field(
        &mut self,
        file: &mut fmp12::File,
        table: u32,
        field: u32,
        name: &str,
    ) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.rename_field(table, field, name))
    }

    pub fn delete_field(
        &mut self,
        file: &mut fmp12::File,
        table: u32,
        field: u32,
    ) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.delete_field(table, field))
    }

    /// Adds a table occurrence of `table`; returns its id.
    pub fn add_occurrence(
        &mut self,
        file: &mut fmp12::File,
        table: u32,
        name: &str,
    ) -> Result<u32, EditError> {
        self.edit_schema(file, |ed| ed.add_occurrence(table, name))
    }

    pub fn rename_occurrence(
        &mut self,
        file: &mut fmp12::File,
        to: u32,
        name: &str,
    ) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.rename_occurrence(to, name))
    }

    pub fn delete_occurrence(&mut self, file: &mut fmp12::File, to: u32) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.delete_occurrence(to))
    }

    /// Adds a relationship; returns its id.
    pub fn add_relationship(
        &mut self,
        file: &mut fmp12::File,
        spec: &RelationshipSpec,
    ) -> Result<u32, EditError> {
        self.edit_schema(file, |ed| ed.add_relationship(spec))
    }

    pub fn set_relationship(
        &mut self,
        file: &mut fmp12::File,
        id: u32,
        spec: &RelationshipSpec,
    ) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.set_relationship(id, spec))
    }

    pub fn delete_relationship(
        &mut self,
        file: &mut fmp12::File,
        id: u32,
    ) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.delete_relationship(id))
    }

    /// Adds a value list; returns its id.
    pub fn add_value_list(
        &mut self,
        file: &mut fmp12::File,
        name: &str,
        source: &fmp12::valuelists::Source,
    ) -> Result<u32, EditError> {
        self.edit_schema(file, |ed| ed.add_value_list(name, source))
    }

    /// Changes a value list, one the account may modify: a field's
    /// « Modifier… » entry needs no full access.
    pub fn set_value_list(
        &mut self,
        file: &mut fmp12::File,
        id: u32,
        name: &str,
        source: &fmp12::valuelists::Source,
    ) -> Result<(), EditError> {
        if self.value_list_access(id) != fmp12::security::MODIFIABLE {
            self.may_edit_schema()?;
        }
        self.edit_file(file, |ed| ed.set_value_list(id, name, source))
    }

    pub fn delete_value_list(&mut self, file: &mut fmp12::File, id: u32) -> Result<(), EditError> {
        self.edit_schema(file, |ed| ed.delete_value_list(id))
    }

    /// The bytes of `original` (the file this database was loaded from)
    /// with the current records of every table: new, edited and deleted
    /// records are written, everything else is kept. Stored calculations
    /// of new and edited records are evaluated first, as FileMaker does on
    /// commit (it does not recompute them when opening a file).
    /// ponytail: results are written in US formats (`Value::to_text`).
    pub fn save(&self, original: &fmp12::File) -> Result<Vec<u8>, fmp12::Error> {
        let schema = fmp12::schema::tables(original)?;
        // The records the file holds, as fingerprints: those of the last
        // load or save when `original` is that image, else read here.
        let (saved, declared) = self.saved.get(fingerprint(&original.bytes()));
        let mut data = BTreeMap::new();
        let mut counts = BTreeMap::new();
        let mut prints = BTreeMap::new();
        let mut styled = fmp12::save::StyledChanges::new();
        for t in &self.tables {
            let Some(s) = schema.iter().find(|s| s.id == t.id) else {
                continue;
            };
            let known = saved.get(&t.id);
            // A record whose values are those of the file is unchanged.
            let same = |r: &Record| known.is_some_and(|k| k.get(&r.id) == Some(&print_of(r)));
            let same: Vec<bool> = t.records.iter().map(same).collect();
            // The file's values of the other records.
            let old = match known {
                Some(_) => {
                    let ids: Vec<u32> = t
                        .records
                        .iter()
                        .zip(&same)
                        .filter(|(_, same)| !**same)
                        .map(|(r, _)| r.id)
                        .collect();
                    fmp12::schema::records_of(original, s, &ids)?
                }
                None => BTreeMap::new(),
            };
            let (old, mut print) = match known {
                Some(k) => (old, k.clone()),
                None => fmp12::schema::records_counted(original, s)?
                    .into_iter()
                    .map(|(r, (v, n, st))| {
                        let print = (record_print(&v, &st), n);
                        ((r, (v, st)), (r, print))
                    })
                    .unzip(),
            };
            let calcs: Vec<&Field> = t
                .fields
                .iter()
                .filter(|f| f.calc.is_some() && f.def.stored() && !f.def.global())
                .collect();
            // The values typed in (not calculated), compared without copies.
            let input = |(f, s): &(&u32, &String)| {
                !s.is_empty() && !calcs.iter().any(|c| c.id == split_rep_key(**f).0)
            };
            let mut changed = BTreeMap::new();
            for (i, r) in t.records.iter().enumerate() {
                if same[i] {
                    continue;
                }
                let mut values = r.values.clone();
                let typed = |o: &BTreeMap<u32, String>| {
                    o.iter().filter(input).eq(values.iter().filter(input))
                };
                if !old.get(&r.id).is_some_and(|(o, _)| typed(o)) {
                    for c in &calcs {
                        // One the file stores but this model does not (it
                        // reads a related field through Lookup, or in a
                        // custom function): the file's result stays, which
                        // evaluated now may be another (SCH-D4 R5, SCH-D7
                        // R13).
                        if let Some((o, _)) = old.get(&r.id)
                            && !self.is_stored(t.id, c.id)
                        {
                            values.retain(|k, _| split_rep_key(*k).0 != c.id);
                            let own = o.iter().filter(|(k, _)| split_rep_key(**k).0 == c.id);
                            values.extend(own.map(|(k, v)| (*k, v.clone())));
                            continue;
                        }
                        // Results the record keeps are read at once: the
                        // check hashes the whole record, too much for each
                        // of 32 000 repetitions.
                        let held = self.foreign(t.id).is_none()
                            && !self.reads_empty(t.id, i, c.id)
                            && self.holds(t.id, i, c.id);
                        for n in 1..=repetitions(c) {
                            let key = rep_key(c.id, n);
                            if held && values.get(&key).is_none_or(String::is_empty) {
                                continue;
                            }
                            // The text kept, as it is (CAL-15 SF01).
                            let v = match values.get(&key).filter(|_| held) {
                                Some(v) => v.clone(),
                                // Whoever is logged in, as `stored::run`.
                                None => {
                                    let _file = access::ForFile::enter();
                                    self.field_text(t.id, i, c.id, n)
                                }
                            };
                            // Refused by the writer below, but only after
                            // the others (up to 65535, minutes).
                            if n > import::LAST_REPETITION && !v.is_empty() {
                                let (field, rep) = (c.id, n);
                                return Err(fmp12::Error::Repetition { field, rep });
                            }
                            values.insert(key, v);
                        }
                    }
                }
                // Empty values are not stored.
                values.retain(|_, s| !s.is_empty());
                let stored = |o: &BTreeMap<u32, String>| {
                    o.iter().filter(|(_, s)| !s.is_empty()).eq(values.iter())
                };
                let styles = fitted(&values, &r.styles);
                let counted = print.get(&r.id).is_some_and(|p| p.1 >= r.modifications);
                if !old
                    .get(&r.id)
                    .is_some_and(|(o, st)| counted && stored(o) && fitted(o, st) == styles)
                {
                    print.insert(r.id, (record_print(&values, &r.styles), r.modifications));
                    changed.insert(r.id, Some(values));
                    styled.entry(t.id).or_default().insert(r.id, styles);
                }
            }
            let ids: BTreeSet<u32> = t.records.iter().map(|r| r.id).collect();
            for gone in print.keys().filter(|r| !ids.contains(r)) {
                changed.insert(*gone, None);
            }
            print.retain(|r, _| ids.contains(r));
            prints.insert(t.id, print);
            if !changed.is_empty() {
                let mods = t.records.iter().map(|r| (r.id, r.modifications));
                counts.insert(t.id, mods.collect());
                data.insert(t.id, (ids, changed));
            }
        }
        // The formats the values are in, for every other computer, and for
        // the keys of the indexes.
        let formatted;
        let original = if self.locale.adopted {
            let mut b = original.bytes().to_vec();
            fmp12::schema_edit::write_locale(&mut b, self.file_locale())
                .map_err(|e| fmp12::Error::Record(e.into()))?;
            formatted = original.with_records(b)?;
            &formatted
        } else {
            original
        };
        let bytes = fmp12::save::save_record_changes_styled(original, &data, &styled, &counts)?;
        // Global values (REC-02): `t/08`, written by fmstore.
        let mut bytes = bytes;
        for t in &self.tables {
            write_globals(&mut bytes, t.id, &t.globals, &t.global_styles)?;
        }
        // Container data: files inserted since, use counts, unused files.
        let stores = self
            .tables
            .iter()
            .map(|t| (t.id, t.containers.clone()))
            .collect();
        let bytes = fmp12::containers::save_containers(&original.with_records(bytes)?, &stores)?;
        // Serial numbers (REC-06 §2.2): the next value in memory, advanced
        // by every assignment and by Set Next Serial Value, is the field's
        // `0C`.
        let saved = original.with_records(bytes)?;
        let mut moves = Vec::new();
        for t in &self.tables {
            let serial = t
                .fields
                .iter()
                .filter(|f| f.def.auto_serial() && !f.def.global());
            let mut on_disk = None;
            for f in serial {
                // Read without an editor: opening one costs seconds on a
                // large file; the catalog alone is cheap.
                let fc = match &on_disk {
                    Some(fc) => fc,
                    None => on_disk.insert(
                        fmstore::fields::read_fields(saved.bytes(), t.id)
                            .map_err(fmp12::Error::Store)?,
                    ),
                };
                let next = fc
                    .fields
                    .get(&f.id)
                    .and_then(|x| x.side.next_serial.clone());
                // An emptied next value (Set Next Serial Value `""`) is
                // written: `0C` present, empty (REC-06 v1.2 V03).
                // A missing one counts as 1 (SCH-03 S01).
                if next.as_deref().unwrap_or("1") != f.def.serial_next {
                    moves.push((t.id, f.id, f.def.serial_next.clone()));
                }
            }
        }
        let mut out = saved.bytes().to_vec();
        // Record ids given to records deleted since are not given again
        // (REC-01 §2.2.1).
        for t in &self.tables {
            if t.next_record_id > 0
                && schema.iter().any(|s| s.id == t.id)
                && t.next_record_id > fmp12::save::last_record_id(&saved, t.id)?
            {
                // A damaged file where that cannot be done is saved as it is.
                let _ = fmstore::records::raise_last_id(
                    &mut out,
                    t.id,
                    t.next_record_id,
                    Default::default(),
                );
            }
        }
        for (t, f, next) in moves {
            fmstore::records::set_next_serial_value(&mut out, t, f, &next, Default::default())
                .map_err(fmp12::Error::Record)?;
        }
        let mut out = self.save_security(out)?;
        // Nodes BaseCraft 0.1.0 and 0.1.1 left undeclared. A damaged file
        // where that cannot be done is saved as it is.
        if !declared {
            let _ = fmstore::update::declare(&mut out, Default::default());
            // As the index keys BaseCraft wrote up to 0.1.2 in a file whose
            // formats are not the French ones: once a session.
            let _ = fmstore::index::repair_typed_indexes(&mut out, Default::default());
            // As the themes BaseCraft wrote up to 0.1.4, which FileMaker
            // cannot read.
            let _ = fmstore::themes::repair_private_themes(&mut out, Default::default());
        }
        // The records of `out`.
        self.saved.put(fingerprint(&out.as_slice()), prints, true);
        Ok(out)
    }

    /// Occurrence and field id of the merge field `<<name>>` on a layout
    /// of occurrence `layout_to`: `TO::Field`, `Field`, or the reference
    /// FileMaker stores ([`fmp12::layouts::merge_ref`]).
    pub fn merge_field(&self, name: &str, layout_to: u32) -> Option<(u32, u32)> {
        if let Some(r) = fmp12::layouts::merge_ref(name) {
            return Some(r);
        }
        let (to, field) = match name.split_once("::") {
            Some((to, field)) => {
                let to = to.to_lowercase();
                let named = |o: &&fmp12::graph::TableOccurrence| o.name.to_lowercase() == to;
                (self.occurrences.iter().find(named)?.id, field)
            }
            None => (layout_to, name),
        };
        Some((to, self.table_of(to)?.field_by_name(field)?.id))
    }

    /// `text` with its stored merge references spelled as Layout mode
    /// shows them: `<<Field>>` for a field of `layout_to`, else
    /// `<<TO::Field>>`, as for one written so (§2.4, second character
    /// U+0002). Merge fields by name and unknown ones stay as is
    /// (LAY-09 §2.3, placeholders found by `fmstore::merge::scan`).
    pub fn merge_names(&self, text: &str, layout_to: u32) -> String {
        fmstore::merge::scan(text, |open, inner| {
            let (to, f) = fmp12::layouts::merge_ref(inner).filter(|_| open == '<')?;
            let field = &self.table_of(to)?.field(f)?.name;
            if to == layout_to && !inner.starts_with("\u{1}\u{2}") {
                return Some(format!("<<{field}>>"));
            }
            let o = self.occurrences.iter().find(|o| o.id == to)?;
            Some(format!("<<{}::{field}>>", o.name))
        })
    }

    /// `text` typed in Layout mode with its merge fields by name
    /// (`<<Field>>`, `<<TO::Field>>`) stored by reference, as FileMaker
    /// stores typed and plain pasted text (LAY-09 v1.2 §2.4): the prefix
    /// says whether the occurrence was written. References already stored,
    /// variables and unknown names stay as they are. Symbols typed under
    /// their names are stored as numbers (`{{NuméroPage}}` → `{{1015}}`,
    /// §2.3).
    pub fn merge_stored(&self, text: &str, layout_to: u32) -> String {
        fmstore::merge::scan(text, |open, inner| {
            if open == '{' {
                return fmstore::merge::symbol_number(inner).map(|n| format!("{{{{{n}}}}}"));
            }
            if fmp12::layouts::merge_ref(inner).is_some() {
                return None;
            }
            let qualified = inner.contains("::");
            if qualified
                && !self.occurrences.iter().any(|o| {
                    inner
                        .split("::")
                        .next()
                        .is_some_and(|n| o.name.eq_ignore_ascii_case(n))
                })
            {
                return None;
            }
            let (to, f) = self.merge_field(inner, layout_to)?;
            Some(format!(
                "<<{}>>",
                fmp12::layouts::merge_ref_text(to, f, qualified)
            ))
        })
    }

    /// Changes whenever a record or a global of a table does, the other
    /// files' tables included ([`Tracked`]);
    /// the same as before means the same data.
    pub fn data_stamp(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for t in &self.tables {
            (
                t.id,
                t.records.stamp(),
                t.globals.stamp(),
                t.held_globals.stamp(),
            )
                .hash(&mut h);
        }
        for d in self.external.values().flatten() {
            d.data_stamp().hash(&mut h);
        }
        h.finish()
    }

    /// Base table of a table occurrence; none for an occurrence of
    /// another file's table (SCH-04 §2.5) while that file is not open; an
    /// empty one once it could not be ([`Database::file_missing`]).
    pub fn table_of(&self, to: u32) -> Option<&Table> {
        let o = self.occurrences.iter().find(|o| o.id == to)?;
        self.table(o.base_table)
    }

    /// Typed value of a field in a record (calculated fields are evaluated).
    pub fn value(&self, table: u32, record: usize, field: u32) -> Value {
        self.value_rep(table, record, field, 1)
    }

    /// Typed value of repetition `rep` (1-based) of a field; empty beyond
    /// the field's repetitions.
    /// APP-11: the style runs of repetition `rep` of a field's value
    /// ([`Table::styled`]); `None` for a plain value.
    pub fn styled_rep(&self, table: u32, record: usize, field: u32, rep: u32) -> Option<Styled> {
        self.table(table)?.styled(record, rep_key(field, rep))
    }

    pub fn value_rep(&self, table: u32, record: usize, field: u32, rep: u32) -> Value {
        self.value_in(table, record, field, rep, None)
    }

    /// Like [`Database::value_rep`], as a window showing `found` sees it:
    /// a summary field summarizes the found set in its sort order (running
    /// totals, subtotaled fractions), and calculations see the found set
    /// (GetSummary, GetNthRecord, `Get ( RecordNumber )`…). `None`, or a
    /// found set of another table: every record, unsorted.
    /// Empty where the account may not see the value, so that nothing it
    /// asks for (a find, a sort, a summary, a script's calculation,
    /// ExecuteSQL) tells it; the real value for the file's own work
    /// ([`access::ForFile`]).
    pub fn value_in(
        &self,
        table: u32,
        record: usize,
        field: u32,
        rep: u32,
        found: Option<FoundSet>,
    ) -> Value {
        if self.reads_empty(table, record, field) {
            work::read();
            return Value::empty();
        }
        self.open_value(table, record, field, rep, found)
    }

    /// [`Database::value_in`] of a value known not to be hidden; what an
    /// unstored calculation reads is still checked.
    pub(crate) fn open_value(
        &self,
        table: u32,
        record: usize,
        field: u32,
        rep: u32,
        found: Option<FoundSet>,
    ) -> Value {
        match self.worked_out(table, record, field, rep, found) {
            Value::Shown { value, .. } if matches!(*value, Value::Number(_)) => *value,
            v => v,
        }
    }

    /// [`Database::open_value`], the number an unstored calculation gives
    /// with the text it was read from (`6,35¶4,2`), which a record does not
    /// hold: what computes with a value takes the number alone, what shows
    /// or copies it that text ([`Database::text_kept`]).
    fn worked_out(
        &self,
        table: u32,
        record: usize,
        field: u32,
        rep: u32,
        found: Option<FoundSet>,
    ) -> Value {
        work::read();
        // Another file's field is that file's to evaluate, as the account
        // logged in there.
        if let Some(db) = self.foreign(table) {
            if db.field_access(table, field) == fmp12::security::NO_ACCESS
                || db.access.hidden.contains(&(table, record))
            {
                return Value::empty();
            }
            return match db.worked_out(table, record, field, rep, found) {
                Value::Shown { value, text } if matches!(*value, Value::Number(_)) => {
                    let to = self.locale.decimal;
                    let text = external::with_decimal(&text, db.locale.decimal, to);
                    Value::Shown { value, text }
                }
                v => v,
            };
        }
        let found = found.filter(|f| f.table == table);
        let Some(t) = self.table(table) else {
            return Value::empty();
        };
        let Some(f) = t.field(field) else {
            return Value::empty();
        };
        if f.kind == FieldKind::Summary && rep > 0 {
            let at = |set: &[usize], sort: &[SortedBy]| match rep {
                1 => summary::kept_at(self, (table, field), record, set, sort),
                // ponytail: worked out again each time; keep them as the
                // first ones are if layouts show many.
                _ if rep > summary::results(self, table, field) => Value::empty(),
                _ => summary::repetition_at(self, (table, field, rep), record, set, sort),
            };
            return match found {
                Some(fs) => at(fs.records, fs.sort),
                None => {
                    let all: Vec<usize> = (0..t.records.len()).collect();
                    let _held = list(&all);
                    at(&all, &[])
                }
            };
        }
        if rep == 0 || rep > repetitions(f) {
            return Value::empty();
        }
        // A stored calculation's result is read from the record (CAL-03
        // §2.2); an unstored one is evaluated.
        if let Some(src) = &f.calc
            && !self.holds(table, record, field)
        {
            // The calculation's own access decides, not that of the fields
            // it reads (FileMaker 26); one the record would keep is the
            // same for every account.
            let _calc = access::ForCalc::enter();
            let _file =
                (!self.full_access() && self.is_stored(table, field)).then(access::ForFile::enter);
            let scope = Scope {
                found,
                self_value: None,
            };
            return self.once((table, record, field, rep), || {
                let to = f.context;
                let mut ctx = RecordContext::new(self, table, to, Some(record), &scope, None);
                ctx.rep = rep;
                ctx.of_field = true;
                ctx.pending = self.later(table, field);
                let mut skip = false;
                if f.def.store_options().skip_if_refs_empty() {
                    let (refs, elsewhere) = self.skip_refs(table, field);
                    skip = ctx.all_empty(&refs);
                    if skip && !elsewhere {
                        return Value::empty();
                    }
                }
                let v = calc::evaluate(src, &mut ctx).unwrap_or_else(|_| Value::text("?"));
                if skip && !ctx.read {
                    return Value::empty();
                }
                match calc_result(v, f.data_type, &self.locale) {
                    v if f.data_type == DataType::Number => match v.plain_ref() {
                        Value::Number(_) | Value::Container(_) => v,
                        // As a record that holds the text gives it.
                        _ => {
                            let s = v.to_text();
                            with_text(typed_in(&s, f.data_type, &self.locale), &s, &self.locale)
                        }
                    },
                    Value::Text(s) => typed_in(&s, f.data_type, &self.locale),
                    v => v.plain(),
                }
            });
        }
        self.raw_value(table, record, field, rep)
    }

    /// [`Database::value_in`] for a calculation: a number field's value
    /// also has the text it holds (`01234`, `A8`; REC-06 §2.4) or that its
    /// calculation gives, a date or a time what [`with_text`] keeps of it.
    pub(crate) fn text_kept(
        &self,
        table: u32,
        record: usize,
        f: &Field,
        rep: u32,
        found: Option<FoundSet>,
    ) -> Value {
        if self.reads_empty(table, record, f.id) {
            return self.value_in(table, record, f.id, rep, found);
        }
        let v = self.worked_out(table, record, f.id, rep, found);
        if !(f.kind == FieldKind::Normal || self.holds(table, record, f.id)) {
            return v;
        }
        let raw = (self.table(table)).and_then(|t| t.raw(record, rep_key(f.id, rep)));
        match raw {
            Some(raw) => with_text(v, raw, &self.locale),
            None => v,
        }
    }

    /// [`Database::value_in`] to be shown: a number has its text
    /// ([`Database::text_kept`]).
    pub(crate) fn number_kept(
        &self,
        table: u32,
        record: usize,
        field: u32,
        rep: u32,
        found: Option<FoundSet>,
    ) -> Value {
        let f = self.table(table).and_then(|t| t.field(field));
        match f.filter(|f| f.data_type == DataType::Number) {
            Some(f) => self.text_kept(table, record, f, rep, found),
            None => self.value_in(table, record, field, rep, found),
        }
    }

    /// The typed value of the text a record holds for a field.
    fn raw_value(&self, table: u32, record: usize, field: u32, rep: u32) -> Value {
        let Some((t, f)) = self.table(table).and_then(|t| Some((t, t.field(field)?))) else {
            return Value::empty();
        };
        let raw = t
            .raw(record, rep_key(field, rep))
            .map_or("", |s| s.as_str());
        if f.data_type == DataType::Container {
            return container_value(t, raw);
        }
        typed_in(raw, f.data_type, &self.locale)
    }

    /// The text to store for `v` in repetition `rep` of a field: for a
    /// container field given a file, the file joins the table's container
    /// store (once per distinct content, as FileMaker keeps it) and the
    /// text refers to it; anything else in the field's type ([`as_type`])
    /// as [`stored_text`]. A file of external storage whose place is
    /// outside the database's folder, by its name or the base folder, and
    /// not agreed to by the user is kept in the database.
    pub fn store_value(&mut self, table: u32, field: u32, v: &Value) -> String {
        if let (Value::Container(_), Some(_)) = (v, self.origin_of(table)) {
            return self.store_foreign(table, field, v);
        }
        let loc = self.locale.clone();
        let dt = (self.table(table).and_then(|t| t.field(field)))
            .map_or(DataType::Text, |f| f.data_type);
        let Some(t) = self.tables.iter_mut().find(|t| t.id == table) else {
            // Another file's: its formats are for when it is set there.
            return stored_text(&as_type(v.clone(), dt, &loc), &loc);
        };
        let container = dt == DataType::Container;
        match v {
            Value::Container(c) if container && c.path.is_empty() && !c.data.is_empty() => {
                use fmp12::containers::Storage;
                let known = self.container_dir.as_deref();
                // ponytail: a database without a folder yet is taken to be
                // in the current one; its first save checks again.
                let places = ContainerPlaces::new(
                    known.unwrap_or(std::path::Path::new("")),
                    (&self.base_folder, &self.open_folders.other_bases),
                    &self.container_folders,
                );
                let storage = (t.field(field).and_then(|f| f.def.external_storage()))
                    .filter(|_| places.at(0, "").is_ok());
                let s = if let Some(Storage::Secure { fewer_folders }) = storage {
                    Stored::new_secure(
                        &c.name,
                        table,
                        fewer_folders,
                        self.encrypted_at_rest,
                        c.data.clone(),
                    )
                    .unwrap_or_else(|| Stored::new(&c.name, c.data.clone()))
                } else if storage == Some(Storage::Open) {
                    // ponytail: the field's own folder when it is a text
                    // constant (REC-08 §2.1); another calculation is not
                    // evaluated: FileMaker's default one ("Table/Field/").
                    let dir = match self.open_folders.fields.get(&(table, field)) {
                        Some(dir) => dir.clone(),
                        None => {
                            let name = t.field(field).map(|f| f.name.clone());
                            format!("{}/{}/", t.name, name.unwrap_or_default())
                        }
                    };
                    let on_disk = known.map(|_| &places);
                    let file = external_name(t, on_disk, &dir, &c.name, &c.data);
                    match places.at(0, &format!("{dir}{file}")) {
                        Ok(_) => Stored::new_open(&c.name, &file, &dir, c.data.clone()),
                        Err(_) => Stored::new(&c.name, c.data.clone()),
                    }
                } else {
                    Stored::new(&c.name, c.data.clone())
                };
                let inside = |o: &Stored| !o.streams.contains_key(b"REMO");
                let s = if inside(&s) && fmstore::containers::shown_by_jpeg(&c.data).is_some() {
                    // A copy brings its JPEG along.
                    let jpeg = match &c.preview[..] {
                        [] => PREVIEWS.get().and_then(|make| make(&c.data)),
                        kept => Some(kept.to_vec()),
                    };
                    s.with_preview(&jpeg.unwrap_or_default())
                } else {
                    s
                };
                // Hashing them all for each new file took minutes: only one
                // of the same name and bytes can be the same.
                // ponytail: still looks at each entry's name and size; an
                // index by hash if tables of 100,000 files get slow.
                let same = |o: &Stored| {
                    o.streams.get(b"FNAM") == s.streams.get(b"FNAM")
                        && o.data() == s.data()
                        && o.hash() == s.hash()
                        // A copy of a PDF or a TIFF kept with its preview: the
                        // entry it came from, which a new one is less than.
                        || !c.preview.is_empty()
                            && inside(o)
                            && inside(&s)
                            && o.name == s.name
                            && o.data() == s.data()
                            && o.preview() == c.preview
                };
                // Key `04` alone finds an entry whose file is lost (§2.3):
                // the file is put back in its place.
                let lost = |o: &Stored| {
                    o.external_data.is_none()
                        && o.uid.is_some_and(|u| u == s.hash())
                        && (o.external().and_then(|x| Some((x.base, x.path()?))))
                            .is_some_and(|(b, p)| places.at(b, &p).is_ok_and(|p| !p.exists()))
                };
                let found = t.containers.iter().find(|(_, o)| same(o));
                let found = found.or_else(|| {
                    let known = known.filter(|_| s.external_data.is_some());
                    known.and_then(|_| t.containers.iter().find(|(_, o)| lost(o)))
                });
                let id = match found.map(|(id, _)| *id) {
                    Some(id) => {
                        if let Some(o) = t.containers.get_mut(&id)
                            && o.external_data.is_none()
                            && s.external_data.is_some()
                        {
                            (o.external_data, o.uid) = (s.external_data, None);
                        }
                        id
                    }
                    None => {
                        // ponytail: a store id freed by FileMaker above the
                        // highest one kept may be handed out again.
                        let last = t.containers.keys().next_back();
                        let mut id = last.map_or(1, |m| m + 1);
                        while t.missing_containers.contains(&id) {
                            id += 1;
                        }
                        t.containers.insert(id, s);
                        id
                    }
                };
                fmstore::containers::Value::Entry(id).text()
            }
            Value::Container(c) if container => c.path.clone(),
            _ => stored_text(&as_type(v.clone(), dt, &loc), &loc),
        }
    }

    /// The text stored when the user types `typed` into value key `key`
    /// (`rep_key`) of `table` and leaves it (LAY-03 v1.11 §2.11.1). Under
    /// the file's settings a complete value is kept as typed (V57); a date
    /// with a one- or two-digit year or none is completed and the whole
    /// value written again in the file's form; a timestamp without a time
    /// is refused. Under the system's settings the value is read in the
    /// system's form and written in the file's (V59). With date-order
    /// byte 6–255 a date stores nothing and a timestamp its time after a
    /// space; under the file's settings both are refused (V62). Text that
    /// does not read is refused (V76).
    pub fn entered_text(&self, table: u32, key: u32, typed: &str) -> Result<String, Refusal> {
        use cal15::text as ct;
        let kept = Ok(typed.to_string());
        let dt = self
            .table(table)
            .and_then(|t| t.field(fmp12::schema::split_rep_key(key).0))
            .map(|f| f.data_type);
        let loc = &self.locale;
        let system = calc::functions::use_system_formats().0;
        // LOC-01 §3.4 (DE02): under the system's settings `1,5` typed on a
        // French computer is 1.5 in an English file. A text without a
        // number is kept.
        if dt == Some(DataType::Number) && system && typed.chars().any(|c| c.is_ascii_digit()) {
            let from = fmlocale::system_locale().decimal_sep;
            if fmlocale::computer_locale().is_none() {
                let read = external::number_anywhere(typed, from);
                return Ok(external::with_decimal(&read, from, loc.decimal));
            }
            return Ok(external::with_decimal(typed, from, loc.decimal));
        }
        let Some(dt @ (DataType::Date | DataType::Time | DataType::Timestamp)) = dt else {
            return kept;
        };
        if typed.trim().is_empty() {
            return kept;
        }
        let ctx = calc::value::cal_ctx(if system {
            fmlocale::system_locale()
        } else {
            self.file_locale()
        });
        let parsed = match dt {
            DataType::Date => ct::parse_date(typed, &ctx).map(|(s, _)| Value::Date(s)),
            DataType::Time => {
                ct::parse_time(typed, &ctx).map(|(us, _)| Value::Time(calc::value::seconds(us)))
            }
            _ => ct::parse_timestamp(typed, &ctx)
                .map(|us| Value::Timestamp(calc::value::seconds(us))),
        };
        // The examples are 12/25/2013 11:09:03 PM, in the file's form
        // under the file's settings, the system's under the system's (V64).
        let refuse = || {
            let secs = calc::num::int(23 * 3600 + 9 * 60 + 3);
            let day = calc::value::day_number(2013, 12, 25);
            let (v, why): (_, fn(String) -> Refusal) = match dt {
                DataType::Date => (Value::Date(day), Refusal::Date),
                DataType::Time => (Value::Time(secs), Refusal::Time),
                _ => {
                    let ts = Value::Timestamp(calc::value::make_ts(day, &secs));
                    (ts, Refusal::Timestamp)
                }
            };
            let mut example = if system {
                self.plain_text(&v)
            } else {
                stored_text(&v, loc)
            };
            if !system && loc.no_dates && dt == DataType::Timestamp {
                example.insert(0, ' ');
            }
            Err(why(example))
        };
        // Formats that read no time at all (LOC-01 §2.7) refuse none.
        let no_times = dt != DataType::Date && ctx.locale.time_sep == ctx.locale.decimal_sep;
        let date = typed.trim().split(char::is_whitespace).next().unwrap_or("");
        let date_only = date.len() == typed.trim().len() && ct::parse_date(typed, &ctx).is_some();
        if dt == DataType::Timestamp && (date_only || !system && loc.no_dates) {
            return refuse();
        }
        if system {
            // `12/25/2026` on a day-first computer: with its year's four
            // digits a date of the file's order can only be that one.
            let whole = date
                .split(|c: char| !c.is_ascii_digit())
                .any(|g| g.len() == 4);
            let own = calc::value::cal_ctx(self.file_locale());
            let day = ct::parse_date(date, &own).filter(|_| parsed.is_none() && whole);
            let parsed = parsed.or_else(|| {
                let day = Value::Date(day?.0);
                if dt == DataType::Date {
                    return Some(day);
                }
                let text = calc::value::to_cal(&day).to_text(ctx.locale);
                let rest = typed.trim().get(date.len()..)?;
                ct::parse_timestamp(&format!("{text}{rest}"), &ctx)
                    .map(|us| Value::Timestamp(calc::value::seconds(us)))
            });
            return match parsed {
                Some(v) if loc.no_dates && dt == DataType::Timestamp => {
                    Ok(format!(" {}", stored_text(&v, loc)))
                }
                Some(v) => Ok(stored_text(&v, loc)),
                // Kept, the file could read another day (`31/4/12`, year
                // first).
                None if !no_times || ct::parse_date(date, &own).is_some() => refuse(),
                None => kept,
            };
        }
        if dt == DataType::Date && loc.no_dates || parsed.is_none() && !no_times {
            return refuse();
        }
        // A time is kept as typed, out of the clock too (`25:00`, `8:75`:
        // durations, v1.12 §2.11.2 V65), and never written again.
        if dt == DataType::Time {
            return kept;
        }
        let groups: Vec<&str> = date
            .split(|c: char| !c.is_ascii_digit())
            .filter(|g| !g.is_empty())
            .collect();
        let year = match (ctx.locale.date_order, groups.as_slice()) {
            (fmlocale::DateOrder::Ymd, [y, _, _]) | (_, [_, _, y]) => *y,
            _ => "",
        };
        match parsed {
            Some(v) if year.len() < 3 => Ok(stored_text(&v, loc)),
            // A 3-digit year is that year, written with four digits
            // (`1/2/203` → `1/2/0203`, v1.12 V65).
            Some(_) if year.len() == 3 => {
                let lead = typed.len() - typed.trim_start().len();
                let at = if ctx.locale.date_order == fmlocale::DateOrder::Ymd {
                    date.find(year)
                } else {
                    date.rfind(year)
                };
                let mut s = typed.to_string();
                s.insert(lead + at.unwrap_or(0), '0');
                Ok(s)
            }
            _ => kept,
        }
    }

    /// The stored text of repetition `rep` of a normal field or of a
    /// calculation whose result the record holds (a date keeps its
    /// separator there, CAL-15 SF01); `None` for other fields.
    pub fn stored_rep(&self, table: u32, record: usize, field: u32, rep: u32) -> Option<&str> {
        let t = self.table(table)?;
        if t.field(field)?.kind != FieldKind::Normal && !self.holds(table, record, field) {
            return None;
        }
        t.raw(record, rep_key(field, rep)).map(String::as_str)
    }

    /// The text of repetition `rep` of a field in the file's formats: the
    /// record's own text, a calculation's as [`stored_text`]. Written back
    /// as it is, it is the same value. Empty where the account may not see
    /// the value, as [`Database::value_in`].
    pub fn field_text(&self, table: u32, record: usize, field: u32, rep: u32) -> String {
        let v = self.number_kept(table, record, field, rep, None);
        match self.stored_rep(table, record, field, rep) {
            Some(s) if !v.is_empty() && !matches!(v, Value::Container(_)) => s.to_string(),
            _ => stored_text(&v, &self.locale),
        }
    }

    /// `v` as the user would type it: in the active locale's formats
    /// (LOC-01 §2.4.1), those find criteria are read in.
    pub fn typed_text(&self, v: &Value) -> String {
        let el = format::readable(self.active_locale());
        match v.plain_ref() {
            Value::Date(_) | Value::Time(_) | Value::Timestamp(_) => {
                calc::value::to_cal(v).to_text(el)
            }
            Value::Number(_) => {
                // A number field's own text is in the file's formats, another
                // number's in the running calculation's.
                let own = match v {
                    Value::Shown { .. } => self.locale.decimal,
                    _ => calc::value::current_locale().decimal_sep,
                };
                let to = el.decimal_sep;
                let text = v.to_text();
                let kept = text.chars().filter(|c| *c == own || *c != to);
                kept.map(|c| if c == own { to } else { c }).collect()
            }
            _ => v.to_text(),
        }
    }

    /// The stored text `raw` of value key `key` of `table` as its edit box
    /// shows it ([`format::edit_text`]): what [`Database::entered_text`]
    /// reads.
    pub fn edit_text(&self, table: u32, key: u32, raw: &str) -> String {
        let f = self
            .table(table)
            .and_then(|t| t.field(split_rep_key(key).0));
        f.map_or_else(
            || raw.to_string(),
            |f| format::edit_text(raw, f.data_type, &self.locale),
        )
    }

    /// [`Database::entered_text`] of an edit box that showed the stored text
    /// `was`: left as it was, that text stays.
    pub fn retyped(&self, table: u32, key: u32, was: &str, typed: &str) -> Result<String, Refusal> {
        if typed == self.edit_text(table, key, was) {
            return Ok(was.to_string());
        }
        self.entered_text(table, key, typed)
    }

    /// `v` as a layout shows it where no format applies: in the active
    /// locale's form (LOC-01 §2.4).
    pub fn plain_text(&self, v: &Value) -> String {
        let raw = stored_text(v, &self.locale);
        let f = fmp12::formats::Format::new_default();
        format::apply_stored(&f, v, DataType::Text, Some(&raw), &self.locale).map_or(raw, |x| x.0)
    }

    /// The type a field object's data formats apply to: that of its field
    /// (occurrence reference, field, repetition), text for a summary.
    pub fn shown_type(&self, field: Option<(u64, u64, u64)>) -> DataType {
        field
            .and_then(|(to, f, _)| self.table_of((to & 0xFFF) as u32)?.field(f as u32))
            .filter(|f| f.kind != FieldKind::Summary)
            .map_or(DataType::Text, |f| f.data_type)
    }

    /// Whether `typed` is in field `f`'s « in range » bounds: typed values
    /// compare by type, text fields as text. 🔸 An empty bound is none.
    pub fn in_range(&self, f: &Field, typed: &Value) -> bool {
        let bound =
            |s: &str| (!s.trim().is_empty()).then(|| typed_in(s, f.data_type, &self.locale));
        f.range.as_ref().is_none_or(|(lo, hi)| {
            bound(lo).is_none_or(|b| calc::eval::compare(typed, &b).is_ge())
                && bound(hi).is_none_or(|b| calc::eval::compare(typed, &b).is_le())
        })
    }

    /// Insert Picture / Insert File: stores `data` named `name` in a
    /// container field's repetition.
    pub fn insert_file(
        &mut self,
        table: u32,
        record: usize,
        field: u32,
        rep: u32,
        name: &str,
        data: Vec<u8>,
    ) {
        let v = Value::Container(calc::value::Container {
            name: name.to_string(),
            data,
            ..Default::default()
        });
        let text = self.store_value(table, field, &v);
        self.set_values(table, record, &[(rep_key(field, rep), text)]);
    }
}

impl Database {
    /// Auto-complete using previously entered values: the distinct values
    /// of `field` in `table` that start with `prefix` (ignoring case),
    /// sorted, `prefix` itself excluded.
    // ponytail: scans every record; read the field's index if tables get large.
    pub fn completions(&self, table: u32, field: u32, prefix: &str) -> Vec<String> {
        let p = prefix.to_lowercase();
        let n = self.table(table).map_or(0, |t| t.records.len());
        let mut v: Vec<String> = (0..n)
            .filter(|&r| self.shown_value(table, r, field, 1, None).is_some())
            .map(|r| self.field_text(table, r, field, 1))
            .filter(|s| {
                let l = s.to_lowercase();
                !p.is_empty() && l.starts_with(&p) && l != p
            })
            .collect();
        v.sort_by_key(|s| s.to_lowercase());
        v.dedup_by_key(|s| s.to_lowercase());
        v
    }

    /// Insert › From Index: one line per key of `field`'s index, in key
    /// order, written as the first value that gives it, `?` for what does
    /// not read (REC-04 §2.4). A text field's keys are its lines' (REC-05
    /// §2.6), by its index language.
    // ponytail: every repetition is listed; FileMaker's index holds the
    // last one written (REC-04 §2.5), which the records do not tell.
    pub fn index_values(&self, table: u32, field: u32) -> Vec<String> {
        use fmstore::fields::DataType as Ty;
        let Some((t, f)) = self.table(table).and_then(|t| Some((t, t.field(field)?))) else {
            return Vec::new();
        };
        let lang = find::text_language(self, table, field);
        let mut texts = Vec::new();
        for r in 0..t.records.len() {
            for n in 1..=repetitions(f) {
                if self.shown_value(table, r, field, n, None).is_some() {
                    texts.push(self.field_text(table, r, field, n));
                }
            }
        }
        let ty = match f.data_type {
            DataType::Number => Ty::Number,
            DataType::Date => Ty::Date,
            DataType::Time => Ty::Time,
            DataType::Timestamp => Ty::Timestamp,
            _ => {
                let mut by_key: BTreeMap<Vec<u8>, &str> = BTreeMap::new();
                for line in texts.iter().flat_map(|t| t.split(['\r', '\n'])) {
                    let key = lang.map_or_else(Vec::new, |l| calc::collate::primary(l, line));
                    // Without a weight (`-`): told by itself.
                    let key = match key.is_empty() {
                        true => line.to_lowercase().into_bytes(),
                        false => key,
                    };
                    by_key.entry(key).or_insert(line);
                }
                return (by_key.into_values().filter(|l| !l.is_empty()))
                    .map(String::from)
                    .collect();
            }
        };
        let texts = texts.iter().map(String::as_str);
        fmstore::index::index_lines(texts, ty, format::elements(&self.locale))
    }

    /// Values of value list `id`: custom values, or the distinct values of
    /// its field (the values stored, sorted by the first or the second
    /// field). To show them: none of a list, field or record the account
    /// has no access to.
    pub fn value_list_values(&self, id: u32) -> Vec<String> {
        self.value_list_shown(id, None)
    }

    /// [`Database::value_list_values`], those of a list of related values
    /// only for `record` ([`Database::value_list_record`]).
    pub fn value_list_shown(&self, id: u32, record: Option<(u32, usize)>) -> Vec<String> {
        if self.value_list_access(id) == fmp12::security::NO_ACCESS {
            return Vec::new();
        }
        self.list_items(id, record, true)
    }

    /// [`Database::value_list_shown`], each with the second field's value it
    /// stands for when the list is sorted by that field: the same value may
    /// come back for another one (SCH-06 §2.3).
    pub fn value_list_rows(
        &self,
        id: u32,
        record: Option<(u32, usize)>,
    ) -> Vec<(String, Option<String>)> {
        if self.value_list_access(id) == fmp12::security::NO_ACCESS {
            return Vec::new();
        }
        self.rows_in(id, record, true, false)
    }

    /// The occurrence value list `id` takes its related values from
    /// (« Include only related values starting from »).
    pub(crate) fn list_from(&self, id: u32) -> Option<u32> {
        use fmp12::valuelists::Source;
        match self.value_lists.iter().find(|v| v.id == id)?.source {
            // 🔸 With no starting table chosen, every value is listed.
            Source::Field { related_from, .. } => related_from.filter(|o| *o != 0),
            _ => None,
        }
    }

    /// The record value list `id` takes its related values from, on record
    /// `at` (occurrence, record) of a layout or a portal row: what a field
    /// of its starting occurrence shows there ([`Database::drawn_from`],
    /// [`Database::row_record`]). `None` for a list that depends on no
    /// record, and where there is none (a find request, a creation row).
    /// 🔸 From another occurrence than the record's: the first related one.
    pub fn value_list_record(&self, id: u32, at: Option<(u32, usize)>) -> Option<(u32, usize)> {
        let start = self.list_from(id)?;
        let (from, record) = at?;
        let (from, record) = self.drawn_from(from, record, start);
        self.start_record(start, (from, record), Self::row_record)
    }

    fn start_record(
        &self,
        start: u32,
        (from, record): (u32, usize),
        pick: fn(&Self, u32, usize, u32) -> Option<usize>,
    ) -> Option<(u32, usize)> {
        let exists = |to, r: usize| {
            let t = self.table_of(to);
            t.is_some_and(|t| r < t.records.len())
        };
        if !exists(from, record) {
            return None;
        }
        let r = pick(self, from, record, start)?;
        exists(start, r).then_some((start, r))
    }

    /// The values `record` of `table` is validated against (« member of
    /// value list »). ponytail: a list starting from another table takes
    /// the first occurrence of `table` related to it; the layout's if a
    /// file needs two.
    fn list_to_validate(&self, id: u32, table: u32, record: usize) -> Vec<String> {
        let of = |to: u32| self.table_of(to).is_some_and(|t| t.id == table);
        let at = self.list_from(id).and_then(|start| {
            if of(start) {
                return Some(start);
            }
            let mut own = self.occurrences.iter().map(|o| o.id).filter(|o| of(*o));
            own.find(|o| self.path(*o, start).is_some())
        });
        let at = self.value_list_record(id, at.map(|to| (to, record)));
        self.value_list_values_from(id, at)
    }

    /// Every value of value list `id`, whatever the account sees
    /// (validation, sort orders, calculations); a list of related values only
    /// takes the records related to `record` (occurrence, record index),
    /// none without it. SCH-06's `ValueListItems`
    /// (`fmstore::valuelists::items_of`) over the records in memory.
    pub fn value_list_values_from(&self, id: u32, record: Option<(u32, usize)>) -> Vec<String> {
        let _file = access::ForFile::enter();
        self.list_items(id, record, false)
    }

    /// The values of value list `id` as the user types them, for a sort by
    /// the list: numbers and dates of a field in the active locale, where a
    /// sort reads values.
    pub(crate) fn value_list_typed(&self, id: u32) -> Vec<String> {
        let _file = access::ForFile::enter();
        let _plain = calc::value::LocaleScope::enter(fmlocale::en_us());
        let items = self.items_in(id, None, false, true);
        let list = self.value_lists.iter().find(|v| v.id == id);
        let ty = list.and_then(|v| match &v.source {
            fmp12::valuelists::Source::Field { to, field, .. } => {
                Some(self.table_of(*to)?.field(*field)?.data_type)
            }
            _ => None,
        });
        match ty {
            Some(ty) if ty != DataType::Text => (items.iter())
                .map(|s| self.typed_text(&typed(s, ty)))
                .collect(),
            _ => items,
        }
    }

    /// The formats a value list's items are written in: the file's, its
    /// times in a form that reads back ([`format::readable`]).
    fn list_locale(&self) -> fmp12::schema::Locale {
        fmp12::schema::Locale {
            elements: Some(format::readable(format::elements(&self.locale))),
            ..self.locale.clone()
        }
    }

    fn list_items(&self, id: u32, record: Option<(u32, usize)>, shown: bool) -> Vec<String> {
        self.items_in(id, record, shown, false)
    }

    fn items_in(
        &self,
        id: u32,
        record: Option<(u32, usize)>,
        shown: bool,
        plain: bool,
    ) -> Vec<String> {
        let rows = self.rows_in(id, record, shown, plain);
        rows.into_iter().map(|r| r.0).collect()
    }

    fn rows_in(
        &self,
        id: u32,
        record: Option<(u32, usize)>,
        shown: bool,
        plain: bool,
    ) -> Vec<(String, Option<String>)> {
        let view = ValueListView {
            db: self,
            record,
            shown,
            plain,
            locale: self.list_locale(),
        };
        let lists = fmstore::valuelists::ValueListFile::value_lists(&view);
        let Some(l) = lists.get(&id) else {
            return Vec::new();
        };
        fmstore::valuelists::rows_of(&view, l, 0)
    }

    /// Whether fields showing value list `id` display other texts than
    /// their values ([`Database::value_list_labels`]).
    pub fn shows_second_only(&self, id: u32) -> bool {
        use fmp12::valuelists::Source;
        let list = self.value_lists.iter().find(|v| v.id == id);
        list.is_some_and(|v| matches!(&v.source, Source::Field { second_only, .. } if *second_only))
    }

    /// What fields showing value list `id` display for their stored values
    /// when the list shows only its second field's values: stored value
    /// (first field) → second field's value, from the same record. `None`
    /// for any other list. `record`: as [`Database::value_list_shown`]; 🔸 a
    /// value that is not among the related ones is shown as it is stored.
    pub fn value_list_labels(
        &self,
        id: u32,
        record: Option<(u32, usize)>,
    ) -> Option<BTreeMap<String, String>> {
        self.shows_second_only(id)
            .then(|| self.value_list_texts(id, record))?
    }

    /// What a pop-up menu, a checkbox set or a radio button set of value
    /// list `id` prints for each of its values, when the list has a second
    /// field: that field's value, after the value itself and a space unless
    /// the list shows only its second field (FileMaker Pro 26). `None` for a
    /// list without one. `record`: as [`Database::value_list_labels`].
    pub fn value_list_texts(
        &self,
        id: u32,
        record: Option<(u32, usize)>,
    ) -> Option<BTreeMap<String, String>> {
        let vl = self.value_lists.iter().find(|v| v.id == id)?;
        let fmp12::valuelists::Source::Field {
            to,
            field,
            second: Some((_, second)),
            second_only,
            related_from,
            ..
        } = &vl.source
        else {
            return None;
        };
        // ponytail: the second field is read from the same record (as in
        // `value_list_values_from`).
        let t = self.table_of(*to)?;
        let mut out = BTreeMap::new();
        let locale = self.list_locale();
        if self.value_list_access(id) == fmp12::security::NO_ACCESS {
            return None;
        }
        let records: Vec<usize> = match (related_from, record) {
            (None | Some(0), _) => (0..t.records.len()).collect(),
            (Some(from), Some((at, r))) if at == *from => {
                let mut related = self.related(at, r, *to);
                related.sort_unstable();
                related
            }
            _ => Vec::new(),
        };
        for r in records {
            if !self.can_see(t.id, r, *field) || !self.can_see(t.id, r, *second) {
                continue;
            }
            let text = |f| stored_text(&self.value(t.id, r, f), &locale);
            let v = text(*field);
            if v.is_empty() || out.contains_key(&v) {
                continue;
            }
            let label = text(*second);
            let shown = if *second_only {
                label
            } else if label.is_empty() {
                v.clone()
            } else {
                format!("{v} {label}")
            };
            out.insert(v, shown);
        }
        Some(out)
    }

    /// Evaluates calculation source text for `record` of `table`, from
    /// occurrence `to` (Data Viewer style).
    pub fn eval_source(&self, src: &str, table: u32, to: u32, record: Option<usize>) -> Value {
        self.eval_source_in(src, table, to, record, &Scope::default())
            .unwrap_or_else(|_| Value::text("?"))
    }

    /// Like [`Database::eval_source`], in a window's found set and with
    /// `Self` ([`Scope`]), and the error FileMaker would report.
    pub fn eval_source_in(
        &self,
        src: &str,
        table: u32,
        to: u32,
        record: Option<usize>,
        scope: &Scope,
    ) -> Result<Value, calc::EvalError> {
        self.eval_source_scoped(src, table, to, record, scope, None)
    }

    /// [`Database::eval_tokens_scoped`] of a source already read
    /// ([`Database::calc_source`], which is slow in a file of many tables).
    pub fn eval_source_scoped(
        &self,
        src: &str,
        table: u32,
        to: u32,
        record: Option<usize>,
        scope: &Scope,
        env: Option<&mut dyn Env>,
    ) -> Result<Value, calc::EvalError> {
        let mut ctx = RecordContext::new(self, table, to, record, scope, env);
        calc::evaluate(src, &mut ctx)
    }

    /// A layout object's calculation where `Self` is the object's value:
    /// conditional formatting, "hide object when", tooltips.
    /// `found`: the window's found set (GetSummary, `Get ( RecordNumber )`).
    pub fn eval_with_self(
        &self,
        tokens: &[u8],
        table: u32,
        to: u32,
        record: Option<usize>,
        self_value: &Value,
        found: Option<FoundSet>,
    ) -> Value {
        let scope = Scope {
            found,
            self_value: Some(self_value.clone()),
        };
        self.eval_tokens_scoped(tokens, table, to, record, &scope, None)
            .unwrap_or_else(|_| Value::text("?"))
    }

    /// Evaluates a calculation stored as a token stream (layout labels,
    /// script parameters…) for `record` of `table`, from occurrence `to`.
    pub fn eval_tokens(&self, tokens: &[u8], table: u32, to: u32, record: Option<usize>) -> Value {
        self.eval_tokens_in(tokens, table, to, record, None)
            .unwrap_or_else(|_| Value::text("?"))
    }

    /// Like [`Database::eval_tokens`], with a script's variables and `Get`
    /// flags (`env`), and the error FileMaker would report.
    pub fn eval_tokens_in(
        &self,
        tokens: &[u8],
        table: u32,
        to: u32,
        record: Option<usize>,
        env: Option<&mut dyn Env>,
    ) -> Result<Value, calc::EvalError> {
        self.eval_tokens_scoped(tokens, table, to, record, &Scope::default(), env)
    }

    /// The general form of the token evaluations: in a window's found set
    /// and with `Self` ([`Scope`]), with a script's variables and flags.
    pub fn eval_tokens_scoped(
        &self,
        tokens: &[u8],
        table: u32,
        to: u32,
        record: Option<usize>,
        scope: &Scope,
        env: Option<&mut dyn Env>,
    ) -> Result<Value, calc::EvalError> {
        let src = self.calc_source(tokens, to)?;
        self.eval_layout_source(&src, table, to, record, scope, env)
    }

    /// [`Database::eval_source_scoped`] of a layout object's calculation: in
    /// a portal row, a field of the layout's occurrence is its record's.
    pub fn eval_layout_source(
        &self,
        src: &str,
        table: u32,
        to: u32,
        record: Option<usize>,
        scope: &Scope,
        env: Option<&mut dyn Env>,
    ) -> Result<Value, calc::EvalError> {
        let mut ctx = RecordContext::new(self, table, to, record, scope, env);
        ctx.of_layout = true;
        calc::evaluate(src, &mut ctx)
    }

    /// [`Database::eval_tokens`] for a point of a chart: a summary field
    /// has its value for `group`, records of `found`, but a running one its
    /// value at `record` (CHT-D1 R15a).
    pub fn eval_tokens_grouped(
        &self,
        tokens: &[u8],
        to: u32,
        record: Option<usize>,
        found: FoundSet,
        group: &[usize],
    ) -> Value {
        let scope = Scope {
            found: Some(found),
            ..Scope::default()
        };
        let v = self.calc_source(tokens, to).and_then(|src| {
            let mut ctx = RecordContext::new(self, found.table, to, record, &scope, None);
            ctx.of_layout = true;
            ctx.group = Some(group);
            calc::evaluate(&src, &mut ctx)
        });
        v.unwrap_or_else(|_| Value::text("?"))
    }

    /// The source of a calculation stored as a token stream, in context
    /// occurrence `to`.
    pub fn calc_source(&self, tokens: &[u8], to: u32) -> Result<String, calc::EvalError> {
        let mut schema: Vec<_> = self.tables.iter().map(Table::schema).collect();
        schema.extend(self.external_schema());
        let names = EvalNames {
            tables: &schema,
            tos: &self.occurrences,
            customs: self
                .custom_functions
                .list
                .iter()
                .map(|f| (f.id, f.name.clone()))
                .collect(),
            closed: &self.closed,
        };
        fmp12::calc::decompile(tokens, to, &names)
            .map_err(|e| calc::EvalError::new(calc::error::code::GENERIC, e.to_string()))
    }

    /// New Record with FileMaker's auto-enter options applied (creation
    /// stamps, serial numbers, auto-enter calculations). Returns its index.
    pub fn new_record(&mut self, table: u32) -> Option<usize> {
        self.new_record_with(table, true)
    }

    /// A copy with one more, empty record in `table` (no auto-enter), which
    /// may be another file's; and that record.
    pub fn with_blank_record(&self, table: u32) -> Option<(Self, usize)> {
        let mut db = self.clone();
        let holder = match fmp12::graph::external_source(table) {
            Some(s) => std::sync::Arc::make_mut(db.external.get_mut(&s)?.as_mut().ok()?),
            None => &mut db,
        };
        let r = (holder.tables.iter_mut())
            .find(|t| t.id == table)?
            .new_record();
        Some((db, r))
    }

    /// New record; `auto` = false skips auto-enter, lookups and stamps
    /// (Open Transaction [Skip auto-enter options]). Privileges still apply.
    pub fn new_record_with(&mut self, table: u32, auto: bool) -> Option<usize> {
        if !self.can(Action::Create, table, None) {
            self.access.denied = Some(RECORD_DENIED);
            return None;
        }
        if self.foreign(table).is_some() {
            return self.new_foreign(table, None, auto);
        }
        let ti = self.tables.iter().position(|t| t.id == table)?;
        let r = self.tables[ti].new_record();
        self.hold(table, r);
        if auto {
            self.assign_serials(table, r, When::Create);
            let fields = self.tables[ti].fields.clone();
            for f in &fields {
                if let Some(v) = self.auto_value(table, r, f, true)
                    && let Some(x) = self.tables[ti].records.get_mut(r)
                {
                    x.values.insert(f.id, v);
                }
            }
            self.copy_visited(ti, r);
            self.auto_enter(table, r, &[], &[], Enter::New);
            self.touch(table, r);
        }
        self.settle(table, r);
        Some(r)
    }

    /// Record `record` of `table` was opened for editing and is committed:
    /// it is the table's last visited one. 🔸 One opened then reverted, or
    /// made by an import, is not.
    pub fn visit(&mut self, table: u32, record: usize) {
        self.forget_typed(table, record);
        if self.foreign(table).is_some() {
            return self.visit_foreign(table, record);
        }
        let t = self.tables.iter().find(|t| t.id == table);
        if let Some(r) = t.and_then(|t| t.records.get(record)) {
            self.visited.insert(table, r.id);
        }
    }

    /// The record « Value from last visited record » reads in `t`. 🔸 None
    /// once it is deleted.
    fn visited_in(&self, t: &Table) -> Option<usize> {
        let id = self.visited.get(&t.id)?;
        // A table's records are in the order of their ids.
        t.records.binary_search_by_key(id, |r| r.id).ok()
    }

    /// Whether field `f` of a new record of `table` takes its value from
    /// the last visited one, not from its calculation (SCH-03 v1.7 §2.11).
    fn takes_visited(&self, table: u32, f: &Field) -> bool {
        copies_visited(f)
            && (self.table(table).and_then(|t| self.visited_in(t)))
                .is_some_and(|r| self.can_see(table, r, f.id))
    }

    /// « Value from last visited record »: new record `r` of table `ti`
    /// takes the values of the last visited one the account may see, unless
    /// « Data », a stamp or a serial number is there.
    fn copy_visited(&mut self, ti: usize, r: usize) {
        let t = &self.tables[ti];
        let Some(from) = self.visited_in(t) else {
            return;
        };
        let (src, new) = (&t.records[from], &t.records[r]);
        let on = |f: &&Field| {
            copies_visited(f) && !new.values.contains_key(&f.id) && !self.auto_off.contains(&f.id)
        };
        let ids: Vec<u32> = (t.fields.iter().filter(on).map(|f| f.id))
            .filter(|&f| self.can_see(t.id, from, f))
            .collect();
        let values: Vec<_> = (src.values.iter())
            .filter(|(k, _)| ids.contains(&split_rep_key(**k).0))
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        if let Some(new) = self.tables[ti].records.get_mut(r) {
            new.values.extend(values);
        }
    }

    /// Duplicate Record: a new record with the values of `record`, except
    /// its own serial numbers on creation and stamps; then the auto-enter
    /// calculations that replace an existing value are evaluated on it,
    /// `Self` being the copied value, and the others keep theirs (SCH-03
    /// v1.5 §2.9). 🔸 A copied value whose calculation is not evaluated
    /// (every field it reads is empty) stays, and so does an empty one that
    /// does not replace. A serial on commit keeps the copied value until
    /// the commit replaces it (REC-06 §2.1, N07–N08). Returns its index.
    pub fn duplicate_record(&mut self, table: u32, record: usize) -> Option<usize> {
        // The copy could be one the account may view.
        if !self.can(Action::View, table, Some(record)) {
            self.access.denied = Some(RECORD_DENIED);
            return None;
        }
        let from = self.table(table)?.records.get(record)?;
        if self.origin_of(table).is_some() {
            return self.new_foreign(table, Some(record), true);
        }
        // REC-01 v1.1: the copy keeps the modification count (`FC`).
        let (src, mods) = (from.values.clone(), from.modifications);
        let (styles, calc_styles) = (from.styles.clone(), from.calc_styles.clone());
        let r = self.new_record_with(table, false)?;
        let t = self.tables.iter_mut().find(|t| t.id == table)?;
        let own =
            |f: &&Field| f.def.store_options().serial_on_create() || f.def.auto_stamp().is_some();
        let own: Vec<Field> = t.fields.iter().filter(own).cloned().collect();
        let ids: Vec<u32> = own.iter().map(|f| f.id).collect();
        let new = t.records.get_mut(r)?;
        new.values = src;
        new.values.retain(|f, _| !ids.contains(f));
        new.styles = styles;
        new.styles.retain(|f, _| !ids.contains(f));
        new.calc_styles = calc_styles;
        new.calc_styles.retain(|f, _| !ids.contains(f));
        new.modifications = mods;
        self.assign_serials(table, r, When::Create);
        for f in &own {
            if let Some(v) = self.auto_value(table, r, f, true)
                && let Some(x) = self.table_mut(table, r).and_then(|t| t.records.get_mut(r))
            {
                x.values.insert(f.id, v);
            }
        }
        self.touch(table, r);
        self.auto_enter(table, r, &ids, &[], Enter::Copied);
        // Its stored calculations follow its own values.
        self.settle(table, r);
        Some(r)
    }

    /// Sets field values of a record as data entry does: lookups whose
    /// match field changed copy their value again, then modification
    /// stamps are applied.
    pub fn set_values(&mut self, table: u32, record: usize, values: &[(u32, String)]) {
        self.set_values_with(table, record, values, true);
    }

    /// [`Self::set_values`]; `auto` = false skips lookups, auto-enter
    /// calculations and modification stamps (privileges still apply).
    pub fn set_values_with(
        &mut self,
        table: u32,
        record: usize,
        values: &[(u32, String)],
        auto: bool,
    ) {
        let keys: Vec<u32> = values.iter().map(|(f, _)| *f).collect();
        if self.refuse_edit(table, record, &keys) {
            return;
        }
        // The fields being typed in, set by a script or left empty: the
        // record already holds the text typed, what follows them has seen
        // the value before.
        let mut seen = Vec::new();
        if !self.typed.is_empty() {
            for (k, v) in values {
                let at = self.typed_at(table, record, *k);
                if let Some(x) = self.typed.get_mut(&at) {
                    if x.now && !x.was.is_empty() {
                        seen.push(*k);
                    }
                    x.was.clone_from(v);
                }
            }
        }
        if self.foreign(table).is_some() {
            return self.set_foreign(table, record, values, auto);
        }
        let Some(ti) = self.tables.iter().position(|t| t.id == table) else {
            return;
        };
        // Global fields keep one value for the table, records or not.
        let t = &mut self.tables[ti];
        let (globals, values): (Vec<_>, Vec<_>) = values.iter().partition(|(f, _)| t.is_global(*f));
        for (f, v) in globals {
            t.globals.insert(*f, v.clone());
            refit(&mut t.global_styles, *f, v);
        }
        let Some(rec) = t.records.get_mut(record) else {
            return;
        };
        let mut emptied = Vec::new();
        for (f, v) in &values {
            let was = rec.values.insert(*f, v.clone());
            if v.is_empty() && (seen.contains(f) || was.is_some_and(|w| !w.is_empty())) {
                emptied.push(*f);
            }
            refit(&mut rec.styles, *f, v);
        }
        let mut changed: Vec<u32> = values.iter().map(|(f, _)| *f).collect();
        if changed.is_empty() {
            return;
        }
        if auto {
            // What lookups, auto-enter and stamps change too.
            let before = rec.calc_basis.map(|_| rec.values.clone());
            self.auto_enter(table, record, &changed, &emptied, Enter::Set);
            self.touch(table, record);
            if let Some(before) = before
                && let Some(after) = self.table(table).and_then(|t| t.records.get(record))
            {
                changed.extend(stored::changed_keys(&before, &after.values));
            }
        }
        self.recalc(table, record, &changed);
    }

    fn typed_at(&self, table: u32, record: usize, key: u32) -> (u32, u32, u32) {
        (table, self.id_of(table, record).unwrap_or(0), key)
    }

    /// Value `at` (table, record, key) is typed in, in place, to be set by
    /// [`Self::set_typed`] when the field is left. `was`: its text before,
    /// kept from the `first` change on.
    pub fn typing(&mut self, at: (u32, usize, u32), was: String, first: bool) {
        let at = self.typed_at(at.0, at.1, at.2);
        if first || !self.typed.contains_key(&at) {
            self.typed.entry(at).or_default().was = was;
        }
        if let Some(x) = self.typed.get_mut(&at) {
            x.now = true;
        }
    }

    /// Sets value `at` (table, record, key) as typed: its record may hold
    /// the text already ([`Self::typing`]).
    pub fn set_typed(&mut self, at: (u32, usize, u32), v: String) {
        let (table, record, key) = at;
        let id = self.typed_at(table, record, key);
        // A field emptied is seen as such by the calculations that read it
        // only from its former value.
        let was = self.typed.get(&id).filter(|x| x.now);
        let was = was.map(|x| x.was.clone());
        if let Some(w) = was.filter(|w| v.is_empty() && !w.is_empty())
            && let Some(s) = self
                .table_mut(table, record)
                .and_then(|x| x.raw_mut(record, key))
        {
            *s = w;
        }
        let now = self.followers(table, record);
        self.set_values(table, record, &[(key, v.clone())]);
        let after = self.followers(table, record);
        let before = match self.typed.get(&id).and_then(|x| x.followed.as_ref()) {
            None => now,
            // Set again: the values from before the first time, but those
            // typed since; one calculated since from another field is
            // calculated again.
            Some((before, after)) => (now.into_iter())
                .filter_map(|(k, v)| {
                    if self.is_typed(table, record, k, &v) {
                        Some((k, v))
                    } else if after.get(&k) == Some(&v) {
                        Some((k, before.get(&k)?.clone()))
                    } else {
                        None
                    }
                })
                .collect(),
        };
        let x = self.typed.entry(id).or_default();
        x.was = v;
        x.now = false;
        x.followed = Some((before, after));
    }

    /// Whether field `key`'s value `v` is the one last typed there.
    fn is_typed(&self, table: u32, record: usize, key: u32, v: &str) -> bool {
        let x = self.typed.get(&self.typed_at(table, record, key));
        x.is_some_and(|x| x.followed.is_some() && x.was == v)
    }

    /// The values of a record that follow others: its auto-enter
    /// calculations and lookups.
    fn followers(&self, table: u32, record: usize) -> BTreeMap<u32, String> {
        let Some(t) = self.table(table) else {
            return BTreeMap::new();
        };
        let follows = |f: &&Field| f.auto_calc.is_some() || f.def.lookup().is_some();
        let text = |f: &Field| (f.id, t.raw(record, f.id).cloned().unwrap_or_default());
        t.fields.iter().filter(follows).map(text).collect()
    }

    /// Revert Field: `values` (by value key) are those from before the
    /// edit. What follows them is calculated again, but 🔸 a value typed
    /// earlier over a calculation, which the reverted entry had replaced,
    /// comes back, and one typed since stays.
    pub fn revert_typed(&mut self, table: u32, record: usize, values: &[(u32, String)]) {
        let now = self.followers(table, record);
        let mut back = BTreeMap::new();
        for (key, _) in values {
            let x = self.typed.get(&self.typed_at(table, record, *key));
            let Some((before, after)) = x.and_then(|x| x.followed.as_ref()) else {
                continue;
            };
            let same = before.iter().filter(|(k, _)| after.get(k) == now.get(k));
            back.extend(same.map(|(k, v)| (*k, v.clone())));
        }
        for (k, v) in now {
            if self.is_typed(table, record, k, &v) {
                back.insert(k, v);
            }
        }
        self.set_values(table, record, values);
        let now = self.followers(table, record);
        let may = |k: u32| self.field_access(table, k) == fmp12::security::MODIFIABLE;
        back.retain(|k, v| now.get(k) != Some(v) && !values.iter().any(|x| x.0 == *k) && may(*k));
        if !back.is_empty() {
            let back: Vec<_> = back.into_iter().collect();
            self.set_values_with(table, record, &back, false);
        }
    }

    /// Fills the auto-enter calculations and the lookups `how` calls for,
    /// `set` being the fields just given a value: one follows a field
    /// another has just filled, so they go in the order they read each
    /// other, each at most once. `emptied`: the keys of `set` that had a
    /// value and have none now. A calculation that replaces the existing
    /// value and is not evaluated because the last field it reads was
    /// emptied is emptied too (SCH-03 v1.5 §2.9); fields that were already
    /// empty empty nothing, but for a value imported with them.
    fn auto_enter(&mut self, table: u32, record: usize, set: &[u32], emptied: &[u32], how: Enter) {
        let mut emptied = emptied.to_vec();
        let set: Vec<u32> = set.iter().map(|k| split_rep_key(*k).0).collect();
        let mut dirty = set.clone();
        let plan = self.plan(table);
        for a in &plan.auto {
            if self.auto_off.contains(&a.id) {
                continue;
            }
            let Some(f) = self.table(table).and_then(|t| t.field(a.id)).cloned() else {
                continue;
            };
            let held = |db: &Self| {
                let t = db.table(table)?;
                t.raw(record, f.id).cloned().filter(|v| !v.is_empty())
            };
            let was = held(self);
            // What a Relookup is asked for has not changed itself.
            let hit = |ids: &[u32]| {
                let mut ids = ids.iter();
                ids.any(|i| dirty.contains(i) && !(how == Enter::Relookup && set.contains(i)))
            };
            let imported = set.contains(&f.id);
            let over = matches!(how, Enter::Imported | Enter::Updated) && f.def.auto_overwrite();
            // `Self` is the value imported.
            let hit_self = imported && a.reads_self;
            let calc = f.auto_calc.is_some()
                && (!imported || over || how == Enter::Copied)
                && match how {
                    Enter::New => f.def.auto_stamp().is_none() && !self.takes_visited(table, &f),
                    Enter::Set | Enter::Relookup => {
                        hit(&a.reads) && (f.def.auto_overwrite() || was.is_none())
                    }
                    Enter::Imported => {
                        (hit(&a.reads) || hit_self) && !self.takes_visited(table, &f)
                    }
                    Enter::Updated => {
                        (hit(&a.reads) || hit_self) && (f.def.auto_overwrite() || was.is_none())
                    }
                    // (One that makes the copy's own serial number into
                    // another value, reading no field, does so again.)
                    Enter::Copied => {
                        f.def.auto_stamp().is_none()
                            && (f.def.auto_overwrite() || set.contains(&f.id) && a.refs.is_empty())
                    }
                };
            if calc {
                let v = self.auto_calc_value(table, record, &f, a);
                let empties = || {
                    how != Enter::New
                        && f.def.auto_overwrite()
                        && was.is_some()
                        && a.empties
                        // Over a value imported, fields that were empty
                        // already or in a new record count too (§2.10).
                        && (over && imported || a.reads.iter().any(|i| emptied.contains(i)))
                };
                if let Some(v) = v.or_else(|| empties().then(Value::empty)) {
                    self.put(table, record, &f, &v);
                }
            }
            // A value given with the match field is looked up again too.
            let keys: &[u32] = if set.contains(&f.id) { &set } else { &dirty };
            if let Some(l) = f.def.lookup()
                && (how == Enter::New || a.keys.iter().any(|k| keys.contains(k)))
                && let Some(v) = self.looked_up(record, &l, f.data_type)
                && (!v.is_empty() || l.copy_empty)
            {
                self.put(table, record, &f, &v);
            }
            let is = held(self);
            if is != was {
                dirty.push(f.id);
                if is.is_none() {
                    emptied.push(f.id);
                }
            }
        }
    }

    /// Stores `v` in field `f` of a record, as [`Self::store_value`] does.
    /// A container whose file was not read ([`Self::read_external_containers`])
    /// has nothing to store: the field stays as it is.
    fn put(&mut self, table: u32, record: usize, f: &Field, v: &Value) {
        if f.data_type == DataType::Container
            && matches!(v, Value::Container(c) if c.data.is_empty() && c.path.is_empty() && !c.name.is_empty())
        {
            return;
        }
        let text = self.store_value(table, f.id, v);
        if let Some(r) =
            (self.tables.iter_mut().find(|t| t.id == table)).and_then(|t| t.records.get_mut(record))
        {
            r.values.insert(f.id, text);
        }
    }

    /// Relookup Field Contents: the lookups matching on `field` copy their
    /// value again in each of `records`; records that change get their
    /// modification stamps.
    pub fn relookup(&mut self, table: u32, records: &[usize], field: u32) {
        if self.foreign(table).is_some() {
            return self.relookup_foreign(table, records, field);
        }
        for &r in records {
            if !self.can(Action::Edit, table, Some(r)) {
                self.access.denied = Some(RECORD_DENIED);
                continue;
            }
            let values = |db: &Self| {
                db.table(table)
                    .and_then(|t| t.records.get(r))
                    .map(|x| x.values.clone())
            };
            let before = values(self);
            self.auto_enter(table, r, &[field], &[], Enter::Relookup);
            if before != values(self) {
                self.touch(table, r);
                let after = values(self).unwrap_or_default();
                let keys = stored::changed_keys(&before.unwrap_or_default(), &after);
                self.recalc(table, r, &keys);
                self.visit(table, r);
            }
        }
    }

    /// The match fields of lookup `l`: this record's side of the first
    /// relationship. `None` when its table is not related.
    pub(crate) fn lookup_keys(&self, l: &fmp12::schema::Lookup) -> Option<Vec<u32>> {
        let &(a, _, i) = self.path(l.context, l.from)?.first()?;
        let rel = &self.relationships[i];
        let mine = |p: &fmp12::graph::Predicate| match rel.left == a {
            true => p.left_field,
            false => p.right_field,
        };
        Some(rel.predicates.iter().map(mine).collect())
    }

    /// What lookup `l` gives a field of type `dt` of `record`; `None`:
    /// nothing is copied.
    fn looked_up(&self, record: usize, l: &fmp12::schema::Lookup, dt: DataType) -> Option<Value> {
        use fmp12::schema::NoMatch;
        let hops = self.path(l.context, l.from).filter(|h| !h.is_empty())?;
        let src = self.table_of(l.from)?.id;
        // No lookup through or from a field the account may not view;
        // records it may not view are skipped (Claris help, « Editing
        // record access privileges »).
        if self.field_access(src, l.field) == fmp12::security::NO_ACCESS
            || !hops.iter().all(|h| self.follows(&self.relationships[h.2]))
        {
            return None;
        }
        // The text as stored, unless the types differ: a container is in
        // its own table's store.
        let from = self.table(src)?.field(l.field).map(|f| f.data_type);
        let read = |r: usize| match from {
            Some(x) if x != DataType::Container && (x == dt || dt == DataType::Text) => {
                Value::Text(self.stored(src, r, l.field))
            }
            _ => self.value(src, r, l.field),
        };
        match self.related(l.context, record, l.from).first() {
            Some(&r) => Some(read(r)),
            None => match &l.no_match {
                NoMatch::DontCopy => None,
                NoMatch::Constant(c) => Some(Value::text(c.clone())),
                NoMatch::Lower | NoMatch::Higher => self
                    .nearest(&hops, record, l.no_match == NoMatch::Lower)
                    .map(read),
            },
        }
    }

    /// A field's value as stored: the text of a normal field, the result
    /// of a calculation in the file's formats; empty where the account may
    /// not see it.
    fn stored(&self, table: u32, record: usize, field: u32) -> String {
        if self.hides(table, record, field) {
            return String::new();
        }
        let Some(t) = self.table(table) else {
            return String::new();
        };
        match t.field(field) {
            Some(f) if f.kind == FieldKind::Normal => {
                t.raw(record, field).cloned().unwrap_or_default()
            }
            _ => self.field_text(table, record, field, 1),
        }
    }

    /// "Copy next lower / higher value", LookupNext, when no record matches
    /// (FileMaker 26): the criteria are taken in the relationship's order,
    /// each keeping the records it holds for. The first that keeps none is
    /// the one that moves: the record, among those kept before it, whose
    /// value is closest below (above) this record's, the first created of
    /// several. The criteria after it are ignored. An empty key moves
    /// nothing, wherever it is.
    /// ponytail: one hop only.
    fn nearest(&self, hops: &[(u32, u32, usize)], record: usize, lower: bool) -> Option<usize> {
        let [(a, b, i)] = hops else {
            return None;
        };
        let rel = &self.relationships[*i];
        if !self.follows(rel) {
            return None;
        }
        let (ta, tb) = (self.table_of(*a)?.id, self.table_of(*b)?);
        let fields = |p: &fmp12::graph::Predicate| match rel.left == *a {
            true => (p.left_field, p.right_field),
            false => (p.right_field, p.left_field),
        };
        // × and a global on the other side hold whatever the key.
        let keyed = |p: &&fmp12::graph::Predicate| {
            p.op != fmp12::graph::JoinOp::Cartesian && !tb.is_global(fields(p).1)
        };
        let mut keys = rel.predicates.iter().filter(keyed);
        if keys.any(|p| self.value(ta, record, fields(p).0).is_empty()) {
            return None;
        }
        // The records kept by the criteria before `k`, in record order.
        let (mut held, mut k) = (None, 0);
        let mut before = rel.clone();
        while k + 1 < rel.predicates.len() {
            before.predicates = rel.predicates[..=k].to_vec();
            let kept = self.hop(*a, &[record], *b, &before);
            if kept.is_empty() {
                break;
            }
            (held, k) = (Some(kept), k + 1);
        }
        let (fa, fb) = fields(rel.predicates.get(k).filter(keyed)?);
        let (ours, theirs) = self.targets((ta, tb.id), (fa, fb));
        let key = ours.read(&self.value(ta, record, fa))?;
        // A few records are read faster than the order of the whole table.
        if held.as_ref().is_none_or(|h| h.len() > 1000)
            && let Some(kept) = self.nearest_kept(tb, fb, &key, lower, held.as_deref())
        {
            return kept;
        }
        let among = held.unwrap_or_else(|| (0..tb.records.len()).collect());
        let mut best: Option<(Line, usize)> = None;
        for j in among {
            if self.hides(tb.id, j, fb) {
                continue;
            }
            let Some(v) = theirs.line(&self.value(tb.id, j, fb)) else {
                continue;
            };
            let (below, above) = (
                Some(std::cmp::Ordering::Less),
                Some(std::cmp::Ordering::Greater),
            );
            let (side, closer) = if lower {
                (below, above)
            } else {
                (above, below)
            };
            if v.order(&key) == side && best.as_ref().is_none_or(|b| v.order(&b.0) == closer) {
                best = Some((v, j));
            }
        }
        best.map(|(_, j)| j)
    }

    /// [`Self::delete_records`] for one record.
    pub fn delete_record(&mut self, table: u32, record: usize) -> Vec<(u32, u32)> {
        self.delete_records(table, &[record])
    }

    /// Deletes `records` of `table` and, as FileMaker does, the records
    /// related through relationships set to delete them (and so on), in
    /// other files too (pending there). One the account may not delete, or
    /// whose related records may not all go, stays. Returns the deleted
    /// records as (table, record id).
    pub fn delete_records(&mut self, table: u32, records: &[usize]) -> Vec<(u32, u32)> {
        let n = self.table(table).map_or(0, |t| t.records.len());
        let records: Vec<usize> = records.iter().copied().filter(|&r| r < n).collect();
        let doomed = self.doomed_records(table, &records, true);
        if self.delete_doomed_foreign(&doomed).is_none() {
            return Vec::new();
        }
        self.take_doomed(&doomed);
        doomed.into_iter().map(|(t, _, id)| (t, id)).collect()
    }

    /// Those of `records` (indexes) of `table` the account may delete: none
    /// of them when their relationships delete a record, in this file or
    /// another, that its file's account may not (SCH-05 §2.10, X46–X48:
    /// nothing goes, whatever the others lead to), or lead to a missing
    /// file. Why: [`Self::delete_error`].
    // 🔸 The records it may not delete themselves stay and the others go:
    // the specs do not say.
    pub fn deletable(&self, table: u32, records: &[usize]) -> Vec<usize> {
        let may = |t: u32, r: usize| self.can(Action::Delete, t, Some(r));
        let mut out: Vec<usize> = records.iter().copied().filter(|&r| may(table, r)).collect();
        // Another file has its own account.
        let full = self.full_access();
        if self.deletes_freely() {
            return out;
        }
        let asked: BTreeSet<usize> = out.iter().copied().collect();
        let chain = external::Chains::new(self).follow(table, &out);
        let free = chain.is_ok_and(|all| {
            all.iter().all(|&(t, r, _)| {
                t == table && asked.contains(&r)
                    || full && fmp12::graph::external_source(t).is_none()
                    || self.may(Action::Delete, t, Some(r))
            })
        });
        if !free {
            out.clear();
        }
        out
    }

    /// Removes `records` (indexes) of `table`, with `cascade` also the
    /// records their relationships delete, and so on. A cascade keeps the
    /// records that are not [`Self::deletable`] ([`Self::last_denied`]);
    /// without it (a new record reverted, Truncate Table) the account's
    /// privileges are the caller's to check. Returns each record removed
    /// as (table, index it had, record id).
    pub fn remove_records(
        &mut self,
        table: u32,
        records: &[usize],
        cascade: bool,
    ) -> Vec<(u32, usize, u32)> {
        let gone = self.take_records(table, records, cascade);
        gone.into_iter().map(|(t, r, x)| (t, r, x.id)).collect()
    }

    /// [`Self::remove_records`], giving the records themselves, for
    /// [`Self::restore_records`]. Those of other files, which are pending
    /// there, are not given.
    pub fn take_records(
        &mut self,
        table: u32,
        records: &[usize],
        cascade: bool,
    ) -> Vec<(u32, usize, Record)> {
        let doomed = self.doomed_records(table, records, cascade);
        match self.delete_doomed_foreign(&doomed) {
            Some(_) => self.take_doomed(&doomed),
            None => Vec::new(),
        }
    }

    /// What [`Self::take_records`] takes, as (table, index, record id): a
    /// caller that writes the other files at once deletes theirs first
    /// ([`Self::delete_doomed_foreign`]), then [`Self::take_doomed`]s.
    pub fn doomed_records(
        &mut self,
        table: u32,
        records: &[usize],
        cascade: bool,
    ) -> Vec<(u32, usize, u32)> {
        let may;
        let records = if cascade && !self.deletes_freely() {
            may = self.deletable(table, records);
            if may.len() < records.len() {
                self.access.denied = Some(self.delete_error(table, records));
            }
            &may
        } else {
            records
        };
        if cascade {
            let chains = external::Chains::new(self).follow(table, records);
            return chains.unwrap_or_default();
        }
        let own = self.tables.iter().find(|t| t.id == table);
        let rows = own.map_or(&[][..], |t| &t.records);
        let row = |&r: &usize| Some((table, r, rows.get(r)?.id));
        records.iter().filter_map(row).collect()
    }

    /// Takes this file's records of `gone`.
    pub fn take_doomed(&mut self, gone: &[(u32, usize, u32)]) -> Vec<(u32, usize, Record)> {
        let mut at: BTreeMap<u32, BTreeSet<usize>> = BTreeMap::new();
        for &(t, r, id) in gone {
            at.entry(t).or_default().insert(r);
            self.access.open.remove(&(t, id));
        }
        let mut taken: BTreeMap<(u32, usize), Record> = BTreeMap::new();
        for t in self.tables.iter_mut() {
            if let Some(del) = at.get(&t.id) {
                let (id, mut n) = (t.id, 0);
                t.records.retain_mut(|r| {
                    n += 1;
                    let goes = del.contains(&(n - 1));
                    if goes {
                        taken.insert((id, n - 1), std::mem::take(r));
                    }
                    !goes
                });
            }
        }
        gone.iter()
            .filter_map(|&(t, r, _)| Some((t, r, taken.remove(&(t, r))?)))
            .collect()
    }

    /// Puts records [`Self::take_records`] gave back into `table`, at their
    /// place: a table's records are in the order of their ids. One whose id
    /// is there is left as it is.
    pub fn restore_records(&mut self, table: u32, records: Vec<Record>) {
        let Some(t) = self.tables.iter_mut().find(|t| t.id == table) else {
            return;
        };
        let there: BTreeSet<u32> = t.records.iter().map(|r| r.id).collect();
        let back = records.into_iter().filter(|r| !there.contains(&r.id));
        t.records.extend(back);
        t.records.sort_by_key(|r| r.id);
    }

    /// REC-06 §2.1, with `fmstore`'s rule ([`fmstore::records::serials`]):
    /// the fields serialised at `when` (on creation: a new or duplicated
    /// record; on commit: the commit of a new record) take their next
    /// value, replacing a copied one, and the next value advances by
    /// `SerialIncrement`. It never goes back: a revert or a delete gives
    /// no number back. The file gets it at the next save (`0C`).
    pub fn assign_serials(&mut self, table: u32, record: usize, when: When) {
        if when == When::Commit {
            self.visit(table, record);
        }
        self.take_serials(table, record, when);
    }

    /// [`Self::assign_serials`] for an imported record, which is not opened
    /// for editing.
    pub(crate) fn take_serials(&mut self, table: u32, record: usize, when: When) {
        let Some(t) = self.tables.iter_mut().find(|t| t.id == table) else {
            return;
        };
        let Some(rec) = t.records.get_mut(record) else {
            return;
        };
        if when == When::Commit {
            self.access.open.remove(&(table, rec.id));
        }
        let mut fields: Vec<fmstore::records::AutoField> = t
            .fields
            .iter()
            .filter(|f| f.kind == FieldKind::Normal && f.def.auto_serial() && !f.def.global())
            .filter(|f| !self.auto_off.contains(&f.id))
            .filter_map(|f| {
                Some(fmstore::records::AutoField {
                    id: u16::try_from(f.id).ok()?,
                    options: f.def.store_options(),
                    side: fmstore::fields::SideKeys {
                        next_serial: Some(f.def.serial_next.clone()),
                        ..Default::default()
                    },
                })
            })
            .collect();
        if fields.is_empty() {
            return;
        }
        let mut values = fmstore::record::Record::default();
        fmstore::records::serials(&mut values, &mut fields, when);
        for a in fields {
            if let (Some(next), Some(f)) = (
                a.side.next_serial,
                t.fields.iter_mut().find(|f| f.id == u32::from(a.id)),
            ) {
                f.def.serial_next = next;
            }
        }
        for (f, reps) in values.fields {
            for (r, v) in reps {
                rec.values.insert(rep_key(u32::from(f), u32::from(r)), v);
            }
        }
    }

    /// Sets the next serial number of `field`, if it has them.
    pub fn set_next_serial(&mut self, table: u32, field: u32, next: String) {
        if self.foreign(table).is_some() {
            self.change_serial_foreign(table, field, next);
        } else if let Some(f) = (self.tables.iter_mut().find(|t| t.id == table))
            .and_then(|t| t.fields.iter_mut().find(|f| f.id == field))
            .filter(|f| f.def.auto_serial())
        {
            f.def.serial_next = next;
        }
    }

    /// Changes to an existing record were committed: its modification
    /// count goes up (the commit that creates a record does not count;
    /// callers skip it).
    pub fn commit_record(&mut self, table: u32, record: usize) {
        self.release(table, record);
        self.visit(table, record);
        if let Some(r) = self
            .tables
            .iter_mut()
            .find(|t| t.id == table)
            .and_then(|t| t.records.get_mut(record))
        {
            r.modifications += 1;
        }
    }

    /// Applies modification stamps after a record changed.
    pub fn touch(&mut self, table: u32, record: usize) {
        let Some(ti) = self.tables.iter().position(|t| t.id == table) else {
            return;
        };
        let fields = self.tables[ti].fields.clone();
        for f in fields.iter().filter(|f| {
            f.def
                .auto_stamp()
                .is_some_and(|s| (s as u8) >= fmp12::schema::AutoStamp::ModificationDate as u8)
        }) {
            if let Some(v) = self.auto_value(table, record, f, false)
                && let Some(x) = self.tables[ti].records.get_mut(record)
            {
                x.values.insert(f.id, v);
            }
        }
    }

    fn auto_value(&self, table: u32, record: usize, f: &Field, creating: bool) -> Option<String> {
        use fmp12::schema::AutoStamp::*;
        // 🔸 A global field takes none: its value is the table's, not the
        // record's (REC-02 §2.2).
        if self.auto_off.contains(&f.id) || f.def.global() {
            return None;
        }
        let now = |what: &str| {
            let v = self.eval_source(&format!("Get ( {what} )"), table, f.context, Some(record));
            stored_text(&v, &self.locale)
        };
        if let Some(stamp) = f.def.auto_stamp() {
            let is_creation = (stamp as u8) < ModificationDate as u8;
            if is_creation != creating {
                return None;
            }
            return Some(match stamp {
                CreationDate | ModificationDate => now("CurrentDate"),
                CreationTime | ModificationTime => now("CurrentTime"),
                CreationTimestamp | ModificationTimestamp => now("CurrentTimestamp"),
                CreationName | ModificationName => now("UserName"),
                CreationAccountName | ModificationAccountName => self
                    .session()
                    .map_or("Admin", |s| s.account_name())
                    .to_string(),
            });
        }
        if !creating {
            return None;
        }
        // « Data »: a value given as is, unless a serial number is there.
        let on = f.def.auto_constant() && !f.def.auto_data.is_empty();
        (on && self.value(table, record, f.id).is_empty()).then(|| f.def.auto_data.clone())
    }

    /// The auto-enter calculation of `f` for `record`; `Self` is the
    /// field's current value. `None` while every field it reads is empty,
    /// unless it is always evaluated (FORMAT.md, byte 11 bit 5).
    fn auto_calc_value(
        &self,
        table: u32,
        record: usize,
        f: &Field,
        auto: &stored::Auto,
    ) -> Option<Value> {
        let src = f.auto_calc.as_ref()?;
        let _file = access::ForFile::enter();
        // (Not those of the scope below, which has `Self`.)
        let none = Scope::default();
        let skip = !f.def.auto_always_evaluate()
            && RecordContext::new(self, table, f.context, Some(record), &none, None)
                .all_empty(&auto.refs);
        if skip && !auto.elsewhere {
            return None;
        }
        let scope = Scope {
            found: None,
            self_value: Some(self.text_kept(table, record, f, 1, None)),
        };
        let mut ctx = RecordContext::new(self, table, f.context, Some(record), &scope, None);
        let v = calc::evaluate(src, &mut ctx);
        (!skip || ctx.read).then(|| v.unwrap_or_else(|_| Value::text("?")))
    }

    /// Checks a record against its fields' validation options, as FileMaker
    /// does when the record is committed. Returns the failing fields.
    pub fn validate(&self, table: u32, record: usize) -> Vec<Invalid> {
        self.validate_with(table, record, true, None)
    }

    /// [`Database::validate`] for a record a script changed (Set Field…,
    /// then a commit): FileMaker 26 only checks not empty, unique, existing
    /// and calculations then; value lists, ranges and maximum characters
    /// are checked on data entry only (whatever "validate always" says).
    /// The first failing field (by field id) is the error FileMaker reports.
    pub fn validate_script(&self, table: u32, record: usize) -> Vec<Invalid> {
        self.validate_with(table, record, false, None)
    }

    /// The validation the commit of a record makes: [`Database::validate`]
    /// after data entry (`entry`), else [`Database::validate_script`]. A
    /// `new` one is checked with the serial numbers on commit it is about to
    /// take (REC-06 v1.5 §2.1b); they are given and used up by
    /// [`Database::assign_serials`], once nothing fails. 🔸 A number that is
    /// refused itself (it is taken) is used up: the next commit tries
    /// another.
    pub fn validate_commit(
        &mut self,
        table: u32,
        record: usize,
        new: bool,
        entry: bool,
    ) -> Vec<Invalid> {
        let all = self.validate_commits(&[(table, record, new)], entry);
        all.into_iter().map(|e| e.2).collect()
    }

    /// [`Self::validate_commit`] of the records (table, record, new) one
    /// commit takes, in the order [`Database::assign_serials`] will be
    /// called: each new one is checked with the numbers it will get, not
    /// all with the same next one.
    pub fn validate_commits(
        &mut self,
        records: &[(u32, usize, bool)],
        entry: bool,
    ) -> Vec<(u32, usize, Invalid)> {
        let on_commit = |f: &Field| f.def.store_options().serial_on_commit();
        let mut next = BTreeMap::new();
        let mut kept = Vec::new();
        for &(table, r, _) in records.iter().filter(|x| x.2) {
            let t = self.tables.iter().find(|t| t.id == table);
            if let Some(t) = t.filter(|t| t.fields.iter().any(on_commit))
                && let Some(x) = t.records.get(r)
            {
                next.entry(table).or_insert_with(|| t.next_serials());
                kept.push((table, r, x.values.clone()));
            }
        }
        if !kept.is_empty() {
            let open = self.access.open.clone();
            // (Not committed yet: not visited.)
            for &(table, r, _) in &kept {
                self.take_serials(table, r, When::Commit);
            }
            // What the account made it may still read.
            self.access.open = open;
        }
        let mut out = Vec::new();
        for &(table, r, _) in records {
            let errs = self.validate_with(table, r, entry, None);
            out.extend(errs.into_iter().map(|e| (table, r, e)));
        }
        for (table, next) in next {
            let new = |e: &&(u32, usize, Invalid)| records.contains(&(table, e.1, true));
            let refused = out.iter().filter(|e| e.0 == table).filter(new);
            let refused: Vec<u32> = refused.map(|e| e.2.field).collect();
            if let Some(t) = self.tables.iter_mut().find(|t| t.id == table) {
                t.restore_serials(next, &refused);
            }
        }
        for (table, r, values) in kept {
            if let Some(t) = self.tables.iter_mut().find(|t| t.id == table) {
                t.records[r].values = values;
            }
        }
        out
    }

    /// [`Database::validate`] with [`Database::known`] kept up to date.
    pub(crate) fn validate_known(&self, table: u32, record: usize, k: &Known) -> Vec<Invalid> {
        self.validate_with(table, record, true, Some(k))
    }

    pub(crate) fn same_values(&self, table: u32, f: &Field) -> Same {
        Same {
            dt: f.data_type,
            language: find::text_language(self, table, f.id),
            locale: self.locale.clone(),
        }
    }

    /// What validating many records of `table` one after the other needs,
    /// read once.
    pub(crate) fn known(&self, table: u32) -> Known {
        use fmp12::valuelists::Source;
        let mut k = Known::default();
        let Some(t) = self.table(table) else {
            return k;
        };
        for f in t.fields.iter().filter(|f| f.kind == FieldKind::Normal) {
            let v = f.def.validation();
            if v.unique || v.existing {
                let same = self.same_values(table, f);
                let mut n: HashMap<Vec<u8>, usize> = HashMap::new();
                for s in t.records.iter().filter_map(|r| r.values.get(&f.id)) {
                    *n.entry(same.key(s)).or_default() += 1;
                }
                k.values.insert(f.id, (same, n));
            }
            // ponytail: a list of this very table's values follows the
            // records written, one of related values the record: they are
            // read again for each.
            let fixed = |id: &u32| {
                let of = self.value_lists.iter().find(|l| l.id == *id);
                of.is_some_and(|l| match &l.source {
                    Source::Custom(_) | Source::External { .. } => true,
                    Source::Field {
                        to,
                        related_from: None,
                        ..
                    } => self.table_of(*to).is_some_and(|x| x.id != table),
                    _ => false,
                })
            };
            if let Some(vl) = f.def.validation_value_list().filter(fixed) {
                let items = self.value_list_values_from(vl, None);
                k.lists.insert(vl, members(&items));
            }
        }
        k
    }

    fn validate_with(
        &self,
        table: u32,
        record: usize,
        entry: bool,
        known: Option<&Known>,
    ) -> Vec<Invalid> {
        // Its own file checks it ([`Database::validate_foreign`]).
        if self.foreign(table).is_some() {
            return Vec::new();
        }
        let Some(t) = self.table(table) else {
            return Vec::new();
        };
        let _file = access::ForFile::enter();
        // « Allow user to override data validation warnings » (SEC-02 §2.1).
        let may_override = self.allows(fmp12::security::flag::OVERRIDE_VALIDATION);
        let mut out = Vec::new();
        for f in &t.fields {
            if f.kind != FieldKind::Normal {
                continue;
            }
            let v = f.def.validation();
            // (A global field's value is the table's.)
            let raw = match f.def.global() {
                true => t.globals.get(&f.id),
                false => t.records.get(record).and_then(|r| r.values.get(&f.id)),
            };
            let text = raw.map_or("", |s| s.as_str());
            if let Some(rule) = self.failed_rule(t, f, record, text, entry, known) {
                out.push(Invalid {
                    field: f.id,
                    rule,
                    can_override: v.allow_override && may_override,
                    always: v.always,
                });
            }
        }
        out
    }

    /// The first validation rule `text` (the stored value of field `f` in
    /// `record`) fails, in the order of FileMaker's Field Options dialog:
    /// strict data type, not empty, unique, existing, value list, range,
    /// calculation, maximum characters. Empty values only fail "not empty".
    /// Without `entry`, only the rules a script's commit
    /// checks ([`Database::validate_script`]).
    fn failed_rule(
        &self,
        t: &Table,
        f: &Field,
        record: usize,
        text: &str,
        entry: bool,
        known: Option<&Known>,
    ) -> Option<Rule> {
        let v = f.def.validation();
        let typed = typed_in(text, f.data_type, &self.locale);
        let set = !text.trim().is_empty();
        // Whether another record holds the value (this one does).
        // ponytail: every record's key is made each time; look in the
        // field's index if committing into large tables gets slow.
        let elsewhere = || match known.and_then(|k| k.values.get(&f.id)) {
            Some((same, n)) => n.get(&same.key(text)).is_some_and(|n| *n > 1),
            None => {
                let by = self.same_values(t.id, f);
                let key = by.key(text);
                let same = |o: &Record| {
                    let x = o.values.get(&f.id);
                    x.is_some_and(|x| x == text || by.key(x) == key)
                };
                let mut others = t.records.iter().enumerate().filter(|(i, _)| *i != record);
                others.any(|(_, o)| {
                    work::read();
                    same(o)
                })
            }
        };
        // In turn: a rule reading the whole table is not looked at when an
        // earlier one fails, nor on an empty value (FileMaker 26).
        let fails = |rule: Rule| match rule {
            Rule::NotEmpty => v.not_empty && !set,
            _ if !set => false,
            Rule::Numeric => v.strict_numeric && calc::value::text_to_num(text).is_none(),
            Rule::Date => v.strict_four_digit_year && !four_digit_date(text, &typed),
            Rule::Time => {
                v.strict_time
                    && !match &typed {
                        Value::Time(s) => time_of_day(s),
                        _ => calc::value::parse_time(text).is_some_and(|s| time_of_day(&s)),
                    }
            }
            // No other record has a global field's value.
            Rule::Unique | Rule::Existing if f.def.global() => false,
            Rule::Unique => v.unique && elsewhere(),
            Rule::Existing => v.existing && !elsewhere(),
            Rule::ValueList => f.def.validation_value_list().is_some_and(|vl| {
                match known.and_then(|k| k.lists.get(&vl)) {
                    Some(items) => !is_member(items, text),
                    None => {
                        let items = self.list_to_validate(vl, t.id, record);
                        !is_member(&members(&items), text)
                    }
                }
            }),
            Rule::Range => !self.in_range(f, &typed),
            Rule::Calculation => f.validation_calc.as_ref().is_some_and(|src| {
                let scope = Scope {
                    found: None,
                    self_value: Some(with_text(typed.clone(), text, &self.locale)),
                };
                !self
                    .eval_source_in(src, t.id, f.def.check_contexts[0], Some(record), &scope)
                    .is_ok_and(|r| r.truth())
            }),
            Rule::MaxChars => f
                .def
                .max_size()
                .is_some_and(|n| text.chars().count() > n as usize),
        };
        [
            Rule::Numeric,
            Rule::Date,
            Rule::Time,
            Rule::NotEmpty,
            Rule::Unique,
            Rule::Existing,
            Rule::ValueList,
            Rule::Range,
            Rule::Calculation,
            Rule::MaxChars,
        ]
        .into_iter()
        .filter(|r| entry || !matches!(r, Rule::ValueList | Rule::Range | Rule::MaxChars))
        .find(|r| fails(*r))
    }

    /// The custom message of a field's validation ("Display custom message
    /// if validation fails"), evaluated for `record`; `None` without one.
    pub fn validation_message(&self, table: u32, record: usize, field: u32) -> Option<String> {
        if let Some(o) = self.origin_of(table) {
            return o.message(table, record, field);
        }
        let f = self.table(table)?.field(field)?;
        if !f.def.validation().custom_message || f.def.message.is_empty() {
            return None;
        }
        Some(
            self.eval_source(&f.def.message, table, f.def.check_contexts[1], Some(record))
                .to_text(),
        )
    }

    fn to_named(&self, name: &str) -> Option<&fmp12::graph::TableOccurrence> {
        self.occurrences
            .iter()
            .find(|o| o.name.eq_ignore_ascii_case(name))
    }

    /// Records related to record `record` of table occurrence `from`, seen
    /// through table occurrence `to` (following the shortest relationship
    /// path), in the relationship's sort order when it has one.
    pub fn related(&self, from: u32, record: usize, to: u32) -> Vec<usize> {
        let Some(hops) = self.path(from, to) else {
            return Vec::new();
        };
        let mut set = vec![record];
        for &(a, b, i) in &hops {
            set = self.hop(a, &set, b, &self.relationships[i]);
        }
        if let Some(&(_, b, i)) = hops.last() {
            let r = &self.relationships[i];
            let keys = if r.right == b {
                &r.right_sort
            } else {
                &r.left_sort
            };
            if !keys.is_empty() && set.len() > 1 {
                sort_stored(self, to, &mut set, keys, false);
            }
        }
        set
    }

    /// The record a reference to occurrence `to` stands for, seen from
    /// `record` of `from`: that record itself for its own occurrence, else
    /// the active portal row's, else the first related one. Reading and
    /// writing a field use the same one.
    /// 🔸 An occurrence of the same table without a relationship stands for
    /// `record` itself.
    pub fn field_record(&self, from: u32, record: usize, to: u32) -> Option<usize> {
        if self.same_record(from, to) {
            return Some(record);
        }
        let v = self.related(from, record, to);
        self.active_record(from, record, to, &v)
    }

    /// Whether a field of `to` is one of a record of `from` itself. Another
    /// occurrence of the same table without a relationship shows nothing
    /// (SCR-12 v1.6 F21).
    pub fn same_record(&self, from: u32, to: u32) -> bool {
        from == to
    }

    /// [`Self::field_record`] without the active portal row: what a field
    /// of occurrence `to` shows on a layout's or a portal row's `record`.
    pub fn row_record(&self, from: u32, record: usize, to: u32) -> Option<usize> {
        if self.same_record(from, to) {
            return Some(record);
        }
        self.related(from, record, to).first().copied()
    }

    /// Whether a field of `to` in a row of a portal on `portal` is the
    /// layout's record's, not the row's (LAY-02 §2.12): the layout's own
    /// occurrence `layout`, or 🔸 one the row reaches only through it.
    pub fn row_shows_layout(&self, layout: u32, portal: u32, to: u32) -> bool {
        portal != layout
            && portal != to
            && (to == layout
                || (self.path(portal, to)).is_some_and(|p| p.iter().any(|h| h.1 == layout)))
    }

    /// The record of `to` a field shows in the row on `row.1` of a portal on
    /// `row.0`, the layout being on record `layout.1` of `layout.0`.
    pub fn row_field_record(
        &self,
        layout: (u32, usize),
        row: (u32, usize),
        to: u32,
    ) -> Option<usize> {
        let through = self.row_shows_layout(layout.0, row.0, to);
        let (from, record) = if through { layout } else { row };
        self.row_record(from, record, to)
    }

    /// Where what is drawn on `record` of `from` looks for `to`: there, or on
    /// the layout's record from the row [`Windows::drawn`].
    pub fn drawn_from(&self, from: u32, record: usize, to: u32) -> (u32, usize) {
        let row = self.windows.drawn.get();
        row.filter(|d| (d.to, d.record) == (from, record))
            .filter(|d| self.row_shows_layout(d.layout.0, from, to))
            .map_or((from, record), |d| d.layout)
    }

    /// What field `field` of occurrence `to` shows in a portal row on
    /// `record` of occurrence `from`: the row's own value, or the first
    /// related one from that record (as [`Self::field_record`], without
    /// the active row); the layout's record's for a field of its own
    /// occurrence ([`Self::drawn_from`]). Empty: no such record; `None`:
    /// the account may not see it. A summary field is that of `found`, the
    /// layout's found set, for the layout's own record, of every record the
    /// portal is related to for the row's, else of those related to the row.
    pub fn row_value(
        &self,
        from: u32,
        record: usize,
        to: u32,
        field: u32,
        found: FoundSet,
    ) -> Option<Value> {
        let Some(t) = self.table_of(to) else {
            return Some(Value::empty());
        };
        let (table, row) = (t.id, (from, record));
        if t.is_global(field) {
            // The table's, related record or not.
            return self.shown_value(table, 0, field, 1, None);
        }
        let summary = (t.field(field)).is_some_and(|f| f.kind == FieldKind::Summary);
        let over = |record, set: &[usize]| {
            let seen = self.can_see(table, record, field);
            seen.then(|| summarize(self, table, field, set, set))
        };
        let (from, record) = self.drawn_from(from, record, to);
        if self.same_record(from, to) {
            let drawn = self.windows.drawn.get();
            let Some(d) = drawn.filter(|d| (d.to, d.record) == row && row == (from, record)) else {
                return self.shown_value(table, record, field, 1, Some(found));
            };
            if summary {
                return over(record, &self.related(d.layout.0, d.layout.1, from));
            }
            return self.shown_value(table, record, field, 1, None);
        }
        let related = self.related(from, record, to);
        let Some(&first) = related.first() else {
            return Some(Value::empty());
        };
        if summary {
            return over(first, &related);
        }
        let set = FoundSet {
            table,
            records: &related,
            sort: &[],
        };
        self.shown_value(table, first, field, 1, Some(set))
    }

    /// Of `records`, those of `to` related to `record` of `from`: the
    /// active portal row's; for an occurrence reached through the
    /// portal's, the first one related to that row's record (as the row
    /// shows it); else the first.
    fn active_record(&self, from: u32, record: usize, to: u32, records: &[usize]) -> Option<usize> {
        if let Some((pto, row)) = self.windows.portal_row.filter(|p| p.0 != from && p.0 != to)
            && let Some(hops) = self.path(from, to)
            && hops.iter().any(|h| h.1 == pto)
        {
            if row == CREATION_ROW {
                return None;
            }
            if self.related(from, record, pto).contains(&row) {
                return self.row_record(pto, row, to);
            }
        }
        self.windows.portal_row_in(to, records)
    }

    /// The total field `field` of occurrence `to` shows on the record
    /// `layout` of a layout, or in the portal row on `row` there
    /// ([`Self::row_value`]); `None` for a field that is no summary.
    pub fn summary_shown(
        &self,
        layout: (u32, usize),
        row: Option<(u32, usize)>,
        (to, field): (u32, u32),
        found: FoundSet,
    ) -> Option<Value> {
        let f = self.table_of(to)?.field(field)?;
        if f.kind != FieldKind::Summary {
            return None;
        }
        let drawn = &self.windows.drawn;
        let was = drawn.get();
        let (from, record) = row.unwrap_or(layout);
        drawn.set((layout.0, Some(layout.1)), (from, Some(record)));
        let v = self.row_value(from, record, to, field, found);
        *drawn.lock() = was;
        Some(v.unwrap_or_else(Value::empty))
    }

    /// Whether record `r` of `table` was made through a relationship and is
    /// not committed yet.
    pub fn is_uncommitted(&self, table: u32, r: usize) -> bool {
        if fmp12::graph::external_source(table).is_some() {
            return self.is_new_foreign(table, r);
        }
        let mut made = self.windows.made.iter().filter(|m| m.0 == table);
        let id = || Some(self.table(table)?.records.get(r)?.id);
        made.any(|m| Some(m.1) == id())
    }

    /// Whether `table` may have such records.
    pub fn any_uncommitted(&self, table: u32) -> bool {
        match fmp12::graph::external_source(table) {
            Some(_) => self.foreign_pending(),
            None => self.windows.made.iter().any(|m| m.0 == table),
        }
    }

    /// Keeps the related records `rows` a portal shows, in its order: its
    /// filter when it is on, its sort. In the filter, a field of the
    /// layout's occurrence is that of its record `layout`, not of the first
    /// record the row is related to. Until they are committed, the records
    /// just made are shown whatever the filter says, last and as they were
    /// made (REL-D2 R13).
    pub fn filter_portal(
        &self,
        o: &fmp12::layouts::LayoutObject,
        to: u32,
        layout: (u32, Option<usize>),
        rows: &mut Vec<usize>,
    ) {
        let Some(t) = self.table_of(to).map(|t| t.id) else {
            return;
        };
        let mut made = Vec::new();
        if self.any_uncommitted(t) {
            (made, *rows) = rows.iter().partition(|&&r| self.is_uncommitted(t, r));
        }
        if o.portal_flags & fmp12::layouts::portal_flags::FILTER != 0
            && let Some(f) = &o.portal_filter
        {
            match self.calc_source(f, to) {
                Ok(src) => {
                    let drawn = &self.windows.drawn;
                    let was = drawn.get();
                    rows.retain(|&r| {
                        drawn.set(layout, (to, Some(r)));
                        let at = Scope::default();
                        let v = self.eval_layout_source(&src, t, to, Some(r), &at, None);
                        v.unwrap_or_else(|_| Value::text("?")).truth()
                    });
                    *drawn.lock() = was;
                }
                // Not readable: `?` for each, which is no.
                Err(_) => rows.retain(|_| Value::text("?").truth()),
            }
        }
        if !o.portal_sort.is_empty() {
            sort_stored(self, to, rows, &o.portal_sort, false);
        }
        made.sort_unstable();
        rows.append(&mut made);
    }

    /// Whether a relationship path leads from occurrence `from` to `to`.
    pub fn is_related(&self, from: u32, to: u32) -> bool {
        from != to && self.path(from, to).is_some()
    }

    /// The relationship joining `from` to `to` directly when it allows
    /// creating `to`'s records through it; none toward another file's
    /// table that is only read.
    pub fn creates_related(&self, from: u32, to: u32) -> Option<&fmp12::graph::Relationship> {
        if self.write_error(to).is_some() {
            return None;
        }
        self.relationships.iter().find(|r| {
            r.left == from && r.right == to && r.right_cascade_create()
                || r.right == from && r.left == to && r.left_cascade_create()
        })
    }

    /// Whether the `=` match fields on `to`'s side of the relationship
    /// creating its records can take a value (APP-07 §2.3: a calculation
    /// cannot). False when no relationship creates `to`'s records.
    pub fn related_keys_settable(&self, from: u32, to: u32) -> bool {
        let (Some(rel), Some(t)) = (self.creates_related(from, to), self.table_of(to)) else {
            return false;
        };
        rel.predicates
            .iter()
            .filter(|p| p.op == fmp12::graph::JoinOp::Equal)
            .map(|p| {
                if rel.left == from {
                    p.right_field
                } else {
                    p.left_field
                }
            })
            .all(|f| t.field(f).is_some_and(|f| f.kind == FieldKind::Normal))
    }

    /// A record of `to`'s table created through a relationship that allows
    /// it, related to `record` of `from`: each `=` match field takes the
    /// record's value, as FileMaker does when data is entered in a
    /// portal's last row. `None` when the relationship does not allow it
    /// or a match value is empty. ponytail: one relationship between the
    /// two occurrences, not a longer path. `auto` as in
    /// [`Self::new_record_with`].
    pub fn new_related_record(
        &mut self,
        from: u32,
        record: usize,
        to: u32,
        auto: bool,
    ) -> Option<usize> {
        if !self.related_keys_settable(from, to) {
            return None;
        }
        let rel = self.creates_related(from, to)?.clone();
        let (ta, tb) = (self.table_of(from)?.id, self.table_of(to)?.id);
        let forward = rel.left == from;
        let keys: Vec<(u32, String)> = rel
            .predicates
            .iter()
            .filter(|p| p.op == fmp12::graph::JoinOp::Equal)
            .map(|p| {
                let (a, b) = if forward {
                    (p.left_field, p.right_field)
                } else {
                    (p.right_field, p.left_field)
                };
                (b, self.stored(ta, record, a))
            })
            .collect();
        if keys.is_empty() || keys.iter().any(|k| k.1.is_empty()) {
            return None;
        }
        self.access.denied = None;
        let r = self.new_record_with(tb, auto)?;
        self.set_values_with(tb, r, &keys, auto);
        // No record without its match values.
        if self.access.denied.is_some() {
            self.drop_new(tb, r);
            return None;
        }
        Some(r)
    }

    /// Drops record `record` of `table`, just made: the table's last one.
    pub fn drop_new(&mut self, table: u32, record: usize) {
        if self.foreign(table).is_some() {
            self.drop_new_foreign(table, record);
        } else if let Some(t) = self.tables.iter_mut().find(|t| t.id == table) {
            t.records.truncate(record);
        }
    }

    /// The fields of `from`'s own record which its first related record of
    /// `to` depends on; `None`: any of them, when the way there goes
    /// through the same table again.
    pub fn match_fields(&self, from: u32, to: u32) -> Option<Vec<u32>> {
        let hops = self.path(from, to).unwrap_or_default();
        let table = |to: u32| self.occurrences.iter().find(|o| o.id == to);
        let table = |to: u32| table(to).map(|o| o.base_table);
        if hops.iter().any(|h| table(h.1) == table(from)) {
            return None;
        }
        let first = hops.first().map(|h| &self.relationships[h.2]);
        let fields = first.iter().flat_map(|r| {
            let left = r.left == from;
            r.predicates
                .iter()
                .map(move |p| if left { p.left_field } else { p.right_field })
        });
        Some(fields.collect())
    }

    /// The relationships from occurrence `from` to `to`: (a, b, index in
    /// `relationships`) per hop. `None` when they are not related.
    fn path(&self, from: u32, to: u32) -> Option<Vec<(u32, u32, usize)>> {
        // Breadth-first search over the relationship graph.
        let mut prev: BTreeMap<u32, (u32, usize)> = BTreeMap::new();
        let mut queue = std::collections::VecDeque::from([from]);
        while let Some(a) = queue.pop_front() {
            if a == to {
                break;
            }
            for (i, r) in self.relationships.iter().enumerate() {
                let b = if r.left == a {
                    r.right
                } else if r.right == a {
                    r.left
                } else {
                    continue;
                };
                if b != from && !prev.contains_key(&b) {
                    prev.insert(b, (a, i));
                    queue.push_back(b);
                }
            }
        }
        let mut hops = Vec::new();
        let mut cur = to;
        while cur != from {
            let &(a, i) = prev.get(&cur)?;
            hops.push((a, cur, i));
            cur = a;
        }
        hops.reverse();
        Some(hops)
    }

    /// How this side's match values and the other's are read: by the other
    /// side's field, each in its own file's formats.
    fn targets(&self, (ta, tb): (u32, u32), (fa, fb): (u32, u32)) -> (Target, Target) {
        let theirs = self.target(tb, fb);
        (theirs.written_as(&self.target(ta, fa)), theirs)
    }

    fn hop(
        &self,
        a: u32,
        records: &[usize],
        b: u32,
        rel: &fmp12::graph::Relationship,
    ) -> Vec<usize> {
        let (Some(ta), Some(tb)) = (self.table_of(a), self.table_of(b)) else {
            return Vec::new();
        };
        // Without a criterion no record is related, rather than all.
        if rel.predicates.is_empty() || !self.follows(rel) {
            return Vec::new();
        }
        let forward = rel.left == a;
        let fields = |p: &fmp12::graph::Predicate| {
            if forward {
                (p.left_field, p.right_field)
            } else {
                (p.right_field, p.left_field)
            }
        };
        // REC-02 §2.5: a global on the other side holds for every record
        // there, whatever its value (and this side's), like ×.
        let always = |p: &fmp12::graph::Predicate| {
            p.op == fmp12::graph::JoinOp::Cartesian || tb.is_global(fields(p).1)
        };
        // This side's values once per record, not once per candidate; a
        // global being typed in the app counts with its value before.
        let key = |r: usize, f: u32| match ta.held_globals.get(&f) {
            Some(v) => ta
                .field(f)
                .map_or_else(Value::empty, |x| typed_in(v, x.data_type, &self.locale)),
            None => self.value(ta.id, r, f),
        };
        let targets: Vec<_> = (rel.predicates.iter())
            .map(|p| self.targets((ta.id, tb.id), fields(p)))
            .collect();
        let sources: Vec<Vec<Vec<Line>>> = records
            .iter()
            .filter_map(|&r| {
                let ours = rel.predicates.iter().zip(&targets).map(|(p, t)| {
                    if always(p) {
                        return Some(Vec::new());
                    }
                    let mut lines = t.0.lines(&key(r, fields(p).0));
                    lines.retain(|l| *l != Line::Unread);
                    // An empty or unread key matches nothing (except
                    // through ×), « ≠ » included.
                    (!lines.is_empty()).then_some(lines)
                });
                ours.collect()
            })
            .collect();
        if sources.is_empty() {
            return Vec::new();
        }
        // From many records, also the keys of an « = » in order: a candidate is
        // looked up, not compared with each. Only keys that compare alike.
        let equal = |p: &fmp12::graph::Predicate| p.op == fmp12::graph::JoinOp::Equal && !always(p);
        let k = rel.predicates.iter().position(equal);
        let index = k.filter(|_| sources.len() > 1).and_then(|k| {
            let keys = sources.iter().enumerate();
            let mut keys: Vec<(&Line, usize)> = keys
                .flat_map(|(i, vals)| vals[k].iter().map(move |l| (l, i)))
                .collect();
            let text = keys.iter().all(|(v, _)| v.textual());
            if !text && !keys.iter().all(|(v, _)| v.numeric()) {
                return None;
            }
            keys.sort_by(|a, b| in_order(a.0, b.0));
            Some((k, text, keys))
        });
        // A first `=` match field picks the candidates through its index;
        // when they are many, the next ones may pick fewer.
        let proposed = || {
            let mut best: Option<Vec<usize>> = None;
            for (k, p) in rel.predicates.iter().enumerate() {
                if !equal(p) || best.as_ref().is_some_and(|b| b.len() < 1000) {
                    continue;
                }
                let f = fields(p).1;
                let p = self.proposed(tb, f, sources.iter().map(|v| &v[k]));
                if let Some(p) = p.filter(|p| best.as_ref().is_none_or(|b| p.len() < b.len())) {
                    best = Some(p);
                }
            }
            best.unwrap_or_else(|| (0..tb.records.len()).collect())
        };
        // The match fields can be viewed ([`Self::follows`]); records that
        // cannot are taken out at the end.
        let lines = |j: usize, k: usize| {
            let f = fields(&rel.predicates[k]).1;
            targets[k].1.lines(&self.open_value(tb.id, j, f, 1, None))
        };
        let fits = |j: usize| {
            // The other side's values once per candidate.
            let mut theirs: Vec<Option<Vec<Line>>> = vec![None; rel.predicates.len()];
            let mut some: Option<Vec<usize>> = None;
            if let Some((k, text, keys)) = &index {
                let mut v = lines(j, *k);
                v.retain(|l| *l != Line::Unread);
                if *text || v.iter().all(Line::numeric) {
                    let of = |l: &Line| {
                        let at = keys.partition_point(|s| in_order(s.0, l).is_lt());
                        let n = keys[at..].partition_point(|s| in_order(s.0, l).is_eq());
                        &keys[at..at + n]
                    };
                    some = Some(v.iter().flat_map(of).map(|s| s.1).collect());
                }
                theirs[*k] = Some(v);
            }
            let mut holds = |vals: &Vec<Vec<Line>>| {
                rel.predicates.iter().enumerate().all(|(k, p)| {
                    if always(p) {
                        return true;
                    }
                    let vb = theirs[k].get_or_insert_with(|| lines(j, k));
                    // The predicate reads left op right.
                    let (l, r) = if forward {
                        (&vals[k], &*vb)
                    } else {
                        (&*vb, &vals[k])
                    };
                    joins(p.op, l, r)
                })
            };
            match some {
                Some(s) => s.into_iter().any(|i| holds(&sources[i])),
                None => sources.iter().any(holds),
            }
        };
        let mut out = match sources.as_slice() {
            [keys] if self.foreign(tb.id).is_none() => {
                let theirs = rel.predicates.iter().filter(|p| !always(p));
                let read: Vec<u32> = theirs.map(|p| fields(p).1).collect();
                let by = (forward, rel.predicates.as_slice(), read.as_slice());
                self.kept_set(tb, by, keys, proposed, fits)
            }
            _ => {
                let all = proposed();
                let _held = list(&all);
                all.into_iter().filter(|&j| fits(j)).collect()
            }
        };
        self.retain_viewable(tb.id, &mut out);
        out
    }
}

fn textual(v: &Value) -> bool {
    matches!(
        v.plain_ref(),
        Value::Text(_) | Value::Json { .. } | Value::Styled { .. }
    )
}

/// Converts text stored in a file with the given formats to a typed value:
/// FileMaker stores `14/07/2025` in a French file, `7/14/2025` in an
/// English one.
/// Formats a value the way FileMaker stores it in this file's formats
/// (`2/1/2026 2:13:33 PM` in an English file, `01/02/2026 14:35:26` in a
/// French one). Dates and timestamps are written in the form they are
/// produced in, the file locale's (its header's order, leading zeros and
/// 12-hour form), and keep it (LAY-03 v1.10 §2.11, V56). A timestamp
/// omits zero seconds; a time keeps them and has no AM/PM text, even in a
/// 12-hour file (`8:30:00`, `20:15:00`; v1.11 §2.11.1, V58–V60). With
/// date-order byte 6–255 a date is written empty and a timestamp as its
/// time only (`1:45 PM`, V62).
pub fn stored_text(v: &Value, loc: &fmp12::schema::Locale) -> String {
    let el = format::elements(loc);
    match v {
        Value::Date(_) if loc.no_dates => String::new(),
        Value::Timestamp(t) if loc.no_dates => cal15::Value::Time {
            micros: calc::value::micros(t).rem_euclid(86_400_000_000),
            twelve_hour: true,
            hour_only: false,
        }
        .to_text(el),
        Value::Date(_) | Value::Timestamp(_) | Value::Time(_) => calc::value::to_cal(v).to_text(el),
        Value::Number(_) if loc.decimal != '.' => {
            v.to_text().replace('.', &loc.decimal.to_string())
        }
        _ => v.to_text(),
    }
}

/// File name for `data` in folder `dir` of open external storage: its own
/// name, or `name_1.ext`, `name_2.ext`… when another file has it (as
/// FileMaker Pro 26 names a second red.png red_1.png).
/// One left on disk under `places` by a deleted record keeps its name too.
fn external_name(
    t: &Table,
    places: Option<&ContainerPlaces>,
    dir: &str,
    name: &str,
    data: &[u8],
) -> String {
    let on_disk = |f: &str| {
        let p = places.and_then(|x| x.at(0, &format!("{dir}{f}")).ok());
        p.filter(|p| p.exists())
            .is_some_and(|p| std::fs::read(p).ok().as_deref() != Some(data))
    };
    let taken = |f: &str| {
        on_disk(f)
            || t.containers.values().any(|s| {
                s.external().is_some_and(|x| {
                    x.base == 0
                        && x.dir == dir
                        && x.file.eq_ignore_ascii_case(f)
                        && s.external_data.as_deref() != Some(data)
                })
            })
    };
    // REC-08 v1.3 §2.5 (H06): `p_1.png`.
    fmstore::containers::free_name(name, taken)
}

/// Where the files of external storage may lie. The base folder, the
/// folder and the name of each file are the database file's own words: they
/// may lead anywhere (`../`, a full path, another computer, which would get
/// the user's credentials), so only [`ContainerPlaces::at`] makes a path of
/// them.
struct ContainerPlaces {
    /// The database's folder.
    root: std::path::PathBuf,
    base: std::path::PathBuf,
    /// [`OpenFolders::other_bases`].
    others: BTreeMap<u32, std::path::PathBuf>,
    /// [`Database::container_folders`].
    agreed: Vec<std::path::PathBuf>,
}

impl ContainerPlaces {
    fn new(
        dir: &std::path::Path,
        (first, others): (&str, &BTreeMap<u32, String>),
        agreed: &[std::path::PathBuf],
    ) -> ContainerPlaces {
        let base = |folder: &str| full_path(&dir.join(".").join(folder));
        ContainerPlaces {
            root: full_path(&dir.join(".")),
            base: base(first),
            others: others.iter().map(|(id, f)| (*id, base(f))).collect(),
            // One given as `../files` too.
            agreed: agreed.iter().map(|f| full_path(f)).collect(),
        }
    }

    fn allowed(&self) -> impl Iterator<Item = &std::path::Path> {
        std::iter::once(&self.root)
            .chain(&self.agreed)
            .map(|f| f.as_path())
    }

    /// The file `path` of base folder `base` in full, when it lies in the
    /// database's folder or in one the user agreed to; else the folder to
    /// ask about, the database's own (never asked) for a base folder the
    /// file does not have. The disk is not touched.
    fn at(&self, base: u32, path: &str) -> Result<std::path::PathBuf, std::path::PathBuf> {
        let base = match base {
            0 => &self.base,
            id => self.others.get(&id).ok_or_else(|| self.root.clone())?,
        };
        let p = full_path(&base.join(path));
        let within = |f: &std::path::Path| {
            // `a.txt:b` is a hidden stream of `a.txt` on Windows.
            p.strip_prefix(f)
                .is_ok_and(|r| !cfg!(windows) || !r.to_string_lossy().contains(':'))
        };
        if self.allowed().any(within) {
            Ok(p)
        } else if within(base) {
            Err(base.clone())
        } else {
            Err(p.parent().unwrap_or(&p).to_path_buf())
        }
    }
}

/// `p` in full, without `.` and `..`; the disk is not touched.
fn full_path(p: &std::path::Path) -> std::path::PathBuf {
    use std::path::Component;
    let p = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// Files written outside the database, each with the bytes it replaced.
pub type Placed = Vec<(std::path::PathBuf, Option<Vec<u8>>)>;

/// Undoes [`Database::place_external_containers`] in folder `dir`, the
/// folders left empty included.
#[cfg(not(target_arch = "wasm32"))]
pub fn remove_placed(dir: &std::path::Path, files: Placed) {
    for (p, old) in files {
        if let Some(old) = old {
            let _ = fmstore::session::write_atomic(&p, &old);
            continue;
        }
        let _ = std::fs::remove_file(&p);
        remove_empty_folders(&p, |x| x != dir && x.starts_with(dir));
    }
}

/// Removes the folders of `file`, just deleted, that are empty now, the
/// innermost first, as long as `may` lets one go.
#[cfg(not(target_arch = "wasm32"))]
fn remove_empty_folders(file: &std::path::Path, may: impl Fn(&std::path::Path) -> bool) {
    let mut up = file.parent();
    while let Some(x) = up.filter(|x| may(x) && std::fs::remove_dir(x).is_ok()) {
        up = x.parent();
    }
}

/// Number of repetitions of a field (1 for a non-repeating one).
pub fn repetitions(f: &Field) -> u32 {
    (f.def.max_repetitions() as u32).max(1)
}

/// Reads the container texts of table `t`: one naming an entry of `store`
/// only as BaseCraft wrote ids up to 0.1.2 (`80` = 128) takes the form of
/// today, and is written so with its record; the ids the others name are
/// returned.
fn container_texts<'a>(
    t: &fmp12::schema::Table,
    store: &BTreeMap<u32, Stored>,
    values: impl Iterator<Item = &'a mut BTreeMap<u32, String>>,
) -> BTreeSet<u32> {
    let container = |f: &fmp12::schema::Field| f.data_type() == DataType::Container;
    let fields: BTreeSet<u32> = (t.fields.iter())
        .filter_map(|(id, f)| container(f).then_some(*id))
        .collect();
    let mut missing = BTreeSet::new();
    if fields.is_empty() {
        return missing;
    }
    for (k, v) in values.flatten() {
        if !fields.contains(&split_rep_key(*k).0) {
            continue;
        }
        let ids = fmstore::containers::entry_ids(v);
        match ids.iter().find(|id| store.contains_key(id)) {
            Some(id) if ids.len() == 1 => {
                let text = fmstore::containers::Value::Entry(*id).text();
                if *v != text {
                    *v = text;
                }
            }
            Some(_) => {}
            None => missing.extend(ids),
        }
    }
    missing
}

/// A container field's stored text as a value (REC-08 §2.2): the file it
/// refers to in the table's store, or the path of a file stored by
/// reference.
// ponytail: referenced files are not read here (no bytes or MD5): their
// readers do (`script::files::reference_files`).
fn container_value(t: &Table, raw: &str) -> Value {
    if raw.is_empty() {
        return Value::empty();
    }
    let ids = fmstore::containers::entry_ids(raw);
    let entry = ids.iter().find_map(|id| t.containers.get(id));
    let c = match entry {
        Some(s) => calc::value::Container {
            name: s.name.clone(),
            data: s.data().to_vec(),
            preview: s.preview().to_vec(),
            path: String::new(),
            remote: remote_text(s),
        },
        None => calc::value::Container {
            path: raw.to_string(),
            ..Default::default()
        },
    };
    Value::Container(c)
}

/// `GetAsText` of a file in open external storage (REC-08 §2.6, the form
/// of `fmstore::containers::get_as_text`, which reads a saved file):
/// `remote:<name>¶[size:<w>,<h>¶][DPI:<x>¶]<TAG>:<folder><file>`; empty for any
/// other storage (secure storage is not in the spec).
fn remote_text(s: &Stored) -> String {
    use fmstore::containers::{SIZE, swap_case};
    let (Some(x), Some(tag)) = (s.external(), s.tag()) else {
        return String::new();
    };
    if x.storage != fmp12::containers::Storage::Open {
        return String::new();
    }
    let size = match s.streams.get(&SIZE).map(Vec::as_slice) {
        Some(&[a, b, c, d]) => format!(
            "size:{},{}\r",
            u16::from_be_bytes([a, b]),
            u16::from_be_bytes([c, d])
        ),
        _ => String::new(),
    };
    let dpi = match s.streams.get(b"DPI_").map(Vec::as_slice) {
        Some(&[a, b, ..]) => format!("DPI:{}\r", u16::from_be_bytes([a, b])),
        _ => String::new(),
    };
    let tag = String::from_utf8_lossy(&swap_case(tag)).into_owned();
    format!("remote:{}\r{size}{dpi}{tag}:{}{}", s.name, x.dir, x.file)
}

/// `v` as a field of type `dt` holds it (CAL-02 §2.10, CAL-15 §2.3): a
/// date, time or timestamp as a number is its day number or its seconds,
/// a number as a date, time or timestamp the reverse. Text stays as
/// given (a number field keeps it, REC-06 §2.4), and so does a value
/// that has no such form.
fn as_type(v: Value, dt: DataType, loc: &fmp12::schema::Locale) -> Value {
    let get = match (dt, v.plain_ref()) {
        (DataType::Number, Value::Date(_) | Value::Time(_) | Value::Timestamp(_)) => {
            return v.to_num().map_or(v, Value::Number);
        }
        (DataType::Date, Value::Number(_) | Value::Time(_) | Value::Timestamp(_)) => "GetAsDate",
        (DataType::Time, Value::Number(_) | Value::Date(_) | Value::Timestamp(_)) => "GetAsTime",
        (DataType::Timestamp, Value::Number(_) | Value::Date(_) | Value::Time(_)) => {
            "GetAsTimestamp"
        }
        _ => return v,
    };
    let el = format::elements(loc);
    let got = cal15::call(
        get,
        &[calc::value::to_cal(v.plain_ref())],
        &calc::value::cal_ctx(el),
    );
    calc::value::from_cal(got, el).map_or(v, Value::plain)
}

/// The result `v` of a calculation of type `dt`: [`as_type`], a text
/// result as text, and `?` where a date, time or timestamp cannot be had
/// (CAL-04 §2.5).
/// The separator or the 12-hour form a date or a time keeps from the text
/// it was read in is kept in a text and in a value of its type (CAL-15
/// §2.1, SF01, SF02, SF08, SF09).
fn calc_result(v: Value, dt: DataType, loc: &fmp12::schema::Locale) -> Value {
    let v = match as_type(v, dt, loc) {
        Value::Shown { text, .. } if dt == DataType::Text => return Value::Text(text),
        Value::Shown { value, .. } if loc.no_dates && !matches!(*value, Value::Number(_)) => *value,
        v => v,
    };
    match (dt, v.plain_ref()) {
        (
            DataType::Text,
            Value::Number(_) | Value::Date(_) | Value::Time(_) | Value::Timestamp(_),
        ) => Value::text(stored_text(&v, loc)),
        (DataType::Date, Value::Date(_))
        | (DataType::Time, Value::Time(_))
        | (DataType::Timestamp, Value::Timestamp(_)) => v,
        (DataType::Date | DataType::Time | DataType::Timestamp, _) if !v.is_empty() => {
            match typed_in(&stored_text(&v, loc), dt, loc) {
                Value::Date(_) | Value::Time(_) | Value::Timestamp(_) => v,
                _ => Value::text("?"),
            }
        }
        _ => v,
    }
}

pub fn typed_in(raw: &str, dt: DataType, loc: &fmp12::schema::Locale) -> Value {
    // Date-order byte 6–255 (LAY-03 v1.12 V68): a timestamp stored as its
    // time alone (` 1:45 PM`) reads as that time on 1/1/0001; one stored
    // earlier with its date gives `?`.
    // V70, V74: a date (or a timestamp with its date) stored earlier no
    // longer reads as one: `?` as a date, its stored text as text.
    let unread = || Value::Shown {
        value: Box::new(Value::text("?")),
        text: raw.to_string(),
    };
    if dt == DataType::Timestamp && loc.no_dates && !raw.trim().is_empty() {
        return calc::value::parse_time(&to_us(raw, DataType::Time, loc))
            .map_or_else(unread, |t| Value::Timestamp(calc::value::make_ts(1, &t)));
    }
    if dt == DataType::Date && loc.no_dates && !raw.trim().is_empty() {
        return unread();
    }
    // As the file's own formats read it, which is what its indexes hold
    // (`fmstore::index::typed_keys`): `1.5e3` is 153 where the comma is the
    // decimal separator, `2:30 PM` no time in a file of 24 hours.
    let el = format::elements(loc);
    let ctx = || calc::value::cal_ctx(el);
    let seconds = calc::value::seconds;
    let own = match dt {
        DataType::Number => {
            let _file = calc::value::LocaleScope::enter(el);
            Value::text(raw).to_num().map(Value::Number)
        }
        DataType::Date => cal15::text::parse_date(raw, &ctx()).map(|(d, _)| Value::Date(d)),
        DataType::Time => {
            cal15::text::parse_time(raw, &ctx()).map(|(us, _)| Value::Time(seconds(us)))
        }
        DataType::Timestamp => {
            cal15::text::parse_timestamp(raw, &ctx()).map(|us| Value::Timestamp(seconds(us)))
        }
        _ => None,
    };
    if let Some(v) = own {
        return v;
    }
    match dt {
        // A date field's text that is no date (CAL-04 §2.5, FE07): `?`,
        // its text as text.
        DataType::Date if !raw.trim().is_empty() => unread(),
        // Where the time separator is the decimal one too, the file's
        // formats read no time (LOC-01 §2.7), not even those written in
        // them.
        DataType::Time | DataType::Timestamp if el.time_sep == el.decimal_sep => {
            typed(&to_us(raw, dt, loc), dt)
        }
        _ => Value::text(raw),
    }
}

/// The day of a date typed in the system's form.
pub fn system_day(typed: &str) -> Option<i64> {
    let ctx = calc::value::cal_ctx(fmlocale::system_locale());
    cal15::text::parse_date(typed, &ctx).map(|(day, _)| day)
}

/// A value `v` read from the text `raw`, showing what it keeps of it: a
/// number that text, when it is not the number's own; a date its separator,
/// a time its 12-hour form (CAL-15 §2.1, SF01, SF08).
fn with_text(v: Value, raw: &str, loc: &fmp12::schema::Locale) -> Value {
    let n = match &v {
        Value::Number(n) => n,
        Value::Date(_) | Value::Time(_) | Value::Timestamp(_) if !loc.no_dates => {
            let get = match &v {
                Value::Date(_) => "GetAsDate",
                Value::Time(_) => "GetAsTime",
                _ => "GetAsTimestamp",
            };
            let el = format::elements(loc);
            let text = [cal15::Value::Text(raw.to_string())];
            let got = cal15::call(get, &text, &calc::value::cal_ctx(el));
            let got = calc::value::from_cal(got, el);
            return got.ok().filter(|g| *g.plain_ref() == v).unwrap_or(v);
        }
        _ => return v,
    };
    let plain = |b: &[u8]| b.len() < 16 && b[0] != b'0' && b.iter().all(u8::is_ascii_digit);
    if raw.is_empty()
        || plain(raw.as_bytes())
        || n.to_text(&calc::value::cal02_locale(format::elements(loc))) == raw
    {
        return v;
    }
    Value::Shown {
        value: Box::new(v),
        text: raw.to_string(),
    }
}

/// The value `v` where a number is written as one (JSON): not the digits of
/// several lines taken for one number.
pub fn as_number(v: &Value) -> &Value {
    match v {
        Value::Shown { text, .. } if text.contains(['\r', '\n']) => v,
        v => v.plain_ref(),
    }
}

/// Rewrites a stored time or timestamp from the file's formats into the US
/// formats `typed` reads (M/D/Y dates, `.` decimal point, AM/PM).
fn to_us(raw: &str, dt: DataType, loc: &fmp12::schema::Locale) -> String {
    let date = |d: &str| {
        if d.trim().is_empty() {
            return d.to_string();
        }
        let ctx = calc::value::cal_ctx(format::elements(loc));
        let us = |(day, _)| cal15::text::format_date(day, None, fmlocale::en_us());
        cal15::text::parse_date(d, &ctx).map_or("?".into(), us)
    };
    let time = |t: &str| {
        // Written with the file's own separator. Where it is its decimal one
        // too, `13.04.05` is still a time, `4.5` seconds.
        let el = format::elements(loc);
        let ts = el.time_sep;
        let t = match ts == el.decimal_sep && t.matches(ts).count() < 2 {
            true => t.to_string(),
            false => t.replacen(ts, ":", 2),
        };
        let t = t.replace(el.decimal_sep, ".");
        let t = t.trim();
        for (suffix, us) in [(&loc.am, "AM"), (&loc.pm, "PM")] {
            let s = suffix.trim();
            if let Some(rest) = t.strip_suffix(s).filter(|_| !s.is_empty()) {
                return format!("{} {us}", rest.trim_end());
            }
        }
        t.to_string()
    };
    match dt {
        DataType::Time => time(raw),
        DataType::Timestamp => match raw.trim().split_once(' ') {
            Some((d, t)) => format!("{} {}", date(d), time(t)),
            None => date(raw),
        },
        _ => raw.to_string(),
    }
}

/// Converts stored text in US formats to a typed value.
pub fn typed(raw: &str, dt: DataType) -> Value {
    if raw.is_empty() {
        return Value::empty();
    }
    match dt {
        DataType::Number => {
            calc::value::text_to_num(raw).map_or_else(|| Value::text(raw), Value::Number)
        }
        DataType::Date => {
            calc::value::parse_date(raw).map_or_else(|| Value::text(raw), Value::Date)
        }
        DataType::Time => {
            calc::value::parse_time(raw).map_or_else(|| Value::text(raw), Value::Time)
        }
        DataType::Timestamp => {
            calc::value::parse_timestamp(raw).map_or_else(|| Value::text(raw), Value::Timestamp)
        }
        _ => Value::text(raw),
    }
}

/// What a running script adds to calculations: its `$local` and `$$global`
/// variables and `Get` flags (ScriptParameter, LastError, FoundCount…).
pub trait Env {
    fn variable(&mut self, name: &str, repetition: usize) -> Value;
    fn set_variable(&mut self, name: &str, repetition: usize, value: Value);
    /// `None` falls back to the calculation engine's built-in flags.
    fn get(&mut self, flag: &str) -> Option<Value>;
    /// [`calc::Context::host_function`]: functions only the window or the
    /// running script can answer (GetLayoutObjectAttribute, persistent data).
    fn host_function(
        &mut self,
        name: &str,
        args: &[Value],
    ) -> Option<Result<Value, calc::EvalError>> {
        let _ = (name, args);
        None
    }
}

fn script_names(list: &[fmp12::scripts::Script]) -> Vec<(u32, String)> {
    list.iter()
        .filter(|s| !s.is_folder() && !s.is_separator())
        .map(|s| (s.id, s.name.clone()))
        .collect()
}

/// A window's found set: record indexes of `table` in the order shown, and
/// the fields it is sorted by (empty when unsorted).
#[derive(Debug, Clone, Copy)]
pub struct FoundSet<'a> {
    pub table: u32,
    pub records: &'a [usize],
    pub sort: &'a [SortedBy],
}

/// What a calculation sees besides its record: the window's found set
/// (`None`: every record, unsorted) and `Self` (the value of the field
/// being validated or auto-entered, or of the layout object).
#[derive(Debug, Clone, Default)]
pub struct Scope<'a> {
    pub found: Option<FoundSet<'a>>,
    pub self_value: Option<Value>,
}

/// Counts a list of records kept while calculations are evaluated.
fn list(records: &[usize]) -> calc::Held {
    calc::hold(size_of_val(records))
}

/// Evaluation context bound to one record.
struct RecordContext<'a, 'e> {
    db: &'a Database,
    table: u32,
    /// Context table occurrence of the calculation.
    to: u32,
    record: usize,
    /// Repetition of a repeating calculation being evaluated (1 otherwise).
    rep: u32,
    vars: callstack::Vars<Value>,
    env: Option<&'e mut dyn Env>,
    found: Option<FoundSet<'a>>,
    /// The records of `found` its own summary fields are read over.
    group: Option<&'a [usize]>,
    self_value: Option<Value>,
    /// Calculations of this record still to evaluate, in a recalculation or
    /// a circle: they read as empty (CAL-03 §2.5).
    pending: Vec<u32>,
    /// The references [`RecordContext::all_empty`] read: the formula does
    /// not evaluate them again. (Along a chain of calculations, twice each
    /// would be twice as long at every one.)
    known: Vec<(cal01::recalc::Ref, Value)>,
    /// Whether the formula read a field that is not empty.
    read: bool,
    /// A calculation field's: the `$$` variables it sets stay set.
    of_field: bool,
    /// A layout object's: it sees what the row [`Windows::drawn`] shows.
    of_layout: bool,
}

impl<'a, 'e> RecordContext<'a, 'e> {
    fn new(
        db: &'a Database,
        table: u32,
        to: u32,
        record: Option<usize>,
        scope: &Scope<'a>,
        env: Option<&'e mut dyn Env>,
    ) -> Self {
        RecordContext {
            db,
            table,
            to,
            record: record.unwrap_or(usize::MAX),
            rep: 1,
            vars: callstack::Vars::new(),
            env,
            found: scope.found.filter(|f| f.table == table),
            group: None,
            self_value: scope.self_value.clone(),
            pending: Vec::new(),
            known: Vec::new(),
            read: false,
            of_field: false,
            of_layout: false,
        }
    }

    /// The found set of this calculation's table, in order.
    fn found_records(&self) -> std::borrow::Cow<'a, [usize]> {
        match self.found {
            Some(f) => f.records.into(),
            None => {
                let n = self.db.table(self.table).map_or(0, |t| t.records.len());
                (0..n).collect()
            }
        }
    }

    /// `Get` flags of the window's found set and record.
    fn found_flag(&self, flag: &str) -> Option<Value> {
        let t = self.db.table(self.table)?;
        let pos = || match self.found {
            Some(f) => f.records.iter().position(|r| *r == self.record),
            None => (self.record < t.records.len()).then_some(self.record),
        };
        let count = self.found.map_or(t.records.len(), |f| f.records.len());
        let int = |n: usize| Some(Value::int(n as i64));
        match flag.to_ascii_lowercase().as_str() {
            "foundcount" => int(count),
            "totalrecordcount" => int(t.records.len()),
            "recordnumber" => int(pos().map_or(0, |p| p + 1)),
            "recordid" => int(t.records.get(self.record).map_or(0, |r| r.id as usize)),
            "recordmodificationcount" => int(t
                .records
                .get(self.record)
                .map_or(0, |r| r.modifications as usize)),
            // The privilege set's record access: 2 edit, 1 view, 0 none.
            "recordaccess" => {
                let r = (self.record < t.records.len()).then_some(self.record);
                let can = |a| self.db.may(a, self.table, r);
                int(if can(Action::Edit) {
                    2
                } else {
                    can(Action::View) as usize
                })
            }
            // 0 unsorted, 1 sorted (2, semi-sorted, after records were added).
            "sortstate" => int(self.found.is_some_and(|f| !f.sort.is_empty()) as usize),
            "layoutcount" => int(self.db.layouts.iter().filter(|l| !l.is_folder()).count()),
            // Outside a script.
            "lasterror"
            | "errorcapturestate"
            | "recordopenstate"
            | "recordopencount"
            | "transactionopenstate"
            | "windowmode" => int(0),
            "allowabortstate" => int(1),
            "scriptname" | "scriptparameter" | "scriptresult" | "lasterrordetail"
            | "lasterrorlocation" => Some(Value::empty()),
            _ => None,
        }
    }
}

impl RecordContext<'_, '_> {
    /// `v`, read by the formula from a field.
    fn note(&mut self, v: Result<Value, calc::EvalError>) -> Result<Value, calc::EvalError> {
        self.read |= v.as_ref().is_ok_and(|v| !v.is_empty());
        v
    }

    /// Whether every field `refs` is empty (none is not).
    fn all_empty(&mut self, refs: &[cal01::recalc::Ref]) -> bool {
        !refs.is_empty()
            && refs.iter().all(|r| {
                let v = self.rep_value(r.table.as_deref(), &r.name, 0, false);
                v.is_ok_and(|v| {
                    let empty = v.is_empty();
                    self.known.push((r.clone(), v));
                    empty
                })
            })
    }

    /// The records of occurrence `to` this one is related to.
    fn related(&self, to: u32) -> Vec<usize> {
        let (from, record) = match self.of_layout {
            true => self.db.drawn_from(self.to, self.record, to),
            false => (self.to, self.record),
        };
        self.db.related(from, record, to)
    }

    /// The items of value list `id`: of a list of related values only
    /// (SCH-06 §2.3), seen from this record as a field of its starting
    /// occurrence is.
    fn list_items(&self, id: u32) -> Vec<String> {
        // Its values may be calculated from this very list.
        let Some(_here) = find::Resolving::enter(self.db, (0, id)) else {
            return Vec::new();
        };
        let Some(start) = self.db.list_from(id) else {
            return self.db.value_list_values(id);
        };
        let at = match self.of_layout {
            true => self.db.drawn_from(self.to, self.record, start),
            false if self.to == 0 => (start, self.record),
            false => (self.to, self.record),
        };
        let own = self.to != 0 || self.db.table_of(start).is_some_and(|t| t.id == self.table);
        let at = (self.db.start_record(start, at, Database::field_record)).filter(|_| own);
        self.db.value_list_shown(id, at)
    }

    /// (table, records, field, own record) a field reference stands for:
    /// this record, or the related records.
    fn resolve(
        &self,
        table: Option<&str>,
        name: &str,
    ) -> Result<(u32, Vec<usize>, &Field, bool), calc::EvalError> {
        let missing = |what: &str| calc::EvalError::new(102, format!("{what} missing"));
        let (t, records, own) = match table {
            Some(to_name) => {
                let no_table = || calc::EvalError::new(106, format!("table {to_name} missing"));
                let to = self.db.to_named(to_name).ok_or_else(no_table)?;
                if to.id == self.to || (self.to == 0 && to.base_table == self.table) {
                    (to.base_table, vec![self.record], true)
                } else {
                    let rel = self.related(to.id);
                    (to.base_table, rel, false)
                }
            }
            None => (self.table, vec![self.record], true),
        };
        let tbl = self.db.table(t).ok_or_else(|| missing("table"))?;
        let f = tbl.field_by_name(name).ok_or_else(|| missing(name))?;
        Ok((t, records, f, own))
    }

    /// The calculation's table, occurrence and record, for [`FrontWindow`].
    fn at(&self) -> (u32, u32, Option<usize>) {
        let r = (self.record != usize::MAX).then_some(self.record);
        (self.table, self.to, r)
    }

    /// Repetition `repetition` of a field; in repetition n of a repeating
    /// calculation, a plain reference (`repetition` 0) means repetition n
    /// of a repeating field, and nothing for a non-repeating one unless
    /// `extended`.
    fn rep_value(
        &self,
        table: Option<&str>,
        name: &str,
        repetition: usize,
        extended: bool,
    ) -> Result<Value, calc::EvalError> {
        // SCH-05 §2.7: a field of a file that could not be opened is empty.
        let named = table.and_then(|n| self.db.to_named(n));
        let id = named.map_or(self.table, |to| to.base_table);
        if self.db.closed.iter().any(|t| t.id == id) {
            return Ok(Value::empty());
        }
        let (t, records, f, own) = self.resolve(table, name)?;
        let _held = list(&records);
        if own && self.pending.contains(&f.id) {
            return Ok(Value::empty());
        }
        let rep = match (repetition, self.rep) {
            (0, n) if repetitions(f) > 1 => n,
            (0, n) if n > 1 && !extended => return Ok(Value::empty()),
            (r, _) => r.max(1) as u32,
        };
        // A related summary field summarizes the related records.
        let found = if own {
            self.found
        } else {
            Some(FoundSet {
                table: t,
                records: &records,
                sort: &[],
            })
        };
        let to = table.filter(|_| !own).and_then(|n| self.db.to_named(n));
        let pick = match to {
            Some(to) => (self.db).active_record(self.to, self.record, to.id, &records),
            None => records.first().copied(),
        };
        // A global field's value is its table's, related record or not
        // (CAL-D4 R12, CAL-D10 R5).
        let pick = pick.or_else(|| f.def.global().then_some(0));
        let Some(r) = pick.as_ref() else {
            return Ok(Value::empty());
        };
        if self.db.reads_empty(t, *r, f.id) {
            return Ok(Value::empty());
        }
        // CAL-11: a styled text value is styled text (APP-11 §2.4), as
        // the calculation stored it when nothing changed since (v1.2 §2.8).
        if f.data_type == DataType::Text {
            if let Some(v) = self.db.calc_styled(t, *r, rep_key(f.id, rep)) {
                return Ok(v);
            }
            if let Some(s) = self.db.styled_rep(t, *r, f.id, rep) {
                return Ok(self.db.styled_value(&s));
            }
        }
        if let (Some(group), Some(set), true) = (self.group, found, own && rep == 1)
            && f.kind == FieldKind::Summary
        {
            let (at, all) = ((t, f.id), set.records);
            return Ok(summary::kept_part(self.db, at, *r, group, all, set.sort));
        }
        Ok(self.db.text_kept(t, *r, f, rep, found))
    }
}

impl calc::Context for RecordContext<'_, '_> {
    /// The LOC-01 preset nearest the file's language (French, German,
    /// Japanese, else en-US).
    fn locale(&self) -> calc::Locale {
        crate::format::elements(&self.db.locale)
    }

    fn custom_function(&self, name: &str) -> Option<std::sync::Arc<calc::CustomFunction>> {
        self.db
            .custom_functions
            .by_name
            .get(&name.to_lowercase())
            .cloned()
    }

    fn field(
        &mut self,
        table: Option<&str>,
        name: &str,
        repetition: usize,
    ) -> Result<Value, calc::EvalError> {
        let same = |r: &cal01::recalc::Ref| r.table.as_deref() == table && r.name == name;
        if repetition == 0
            && let Some((_, v)) = self.known.iter().find(|(r, _)| same(r))
        {
            return Ok(v.clone());
        }
        let v = self.rep_value(table, name, repetition, false);
        self.note(v)
    }

    fn extended(&mut self, table: Option<&str>, name: &str) -> Result<Value, calc::EvalError> {
        let v = self.rep_value(table, name, 0, true);
        self.note(v)
    }

    /// The related records' values, or a repeating field's repetitions.
    fn field_values(
        &mut self,
        table: Option<&str>,
        name: &str,
    ) -> Result<Vec<Value>, calc::EvalError> {
        let (t, records, f, own) = self.resolve(table, name)?;
        if own && self.pending.contains(&f.id) {
            return Ok(vec![Value::empty(); repetitions(f) as usize]);
        }
        if own && repetitions(f) > 1 {
            let all: Vec<Value> = (1..=repetitions(f))
                .map(|n| self.db.text_kept(t, self.record, f, n, None))
                .collect();
            self.read |= all.iter().any(|v| !v.is_empty());
            return Ok(all);
        }
        let _held = calc::hold(records.len() * (size_of::<usize>() + size_of::<Value>()));
        let all: Vec<Value> = (records.into_iter())
            .map(|r| self.db.text_kept(t, r, f, 1, None))
            .collect();
        self.read |= all.iter().any(|v| !v.is_empty());
        Ok(all)
    }

    fn repetitions(&mut self, table: Option<&str>, name: &str) -> usize {
        self.resolve(table, name)
            .map_or(1, |(t, _, f, _)| match f.kind {
                FieldKind::Summary => summary::results(self.db, t, f.id) as usize,
                _ => repetitions(f) as usize,
            })
    }

    /// An occurrence other than the current one (or another occurrence of
    /// its table when there is none).
    fn is_related(&mut self, table: &str) -> bool {
        self.db
            .to_named(table)
            .is_some_and(|to| !(to.id == self.to || (self.to == 0 && to.base_table == self.table)))
    }

    /// (A field of a file that could not be opened tells nothing.)
    fn no_related_record(&mut self, table: &str, name: &str) -> bool {
        let base = self.db.to_named(table).map(|to| to.base_table);
        !self.db.closed.iter().any(|t| Some(t.id) == base)
            && self
                .resolve(Some(table), name)
                .is_ok_and(|(_, records, f, own)| {
                    let stored = match f.kind {
                        FieldKind::Normal => true,
                        FieldKind::Calculated => f.def.stored(),
                        _ => false,
                    };
                    !own && records.is_empty() && stored && !f.def.global()
                })
    }

    /// The related records of `table`, or the found set.
    fn record_count(&mut self, table: Option<&str>) -> Result<usize, calc::EvalError> {
        match table {
            Some(t) if self.is_related(t) => {
                let to = self
                    .db
                    .to_named(t)
                    .ok_or_else(|| calc::EvalError::new(106, format!("{t} missing")))?;
                Ok(self.related(to.id).len())
            }
            _ => Ok(self.found_records().len()),
        }
    }

    fn is_number_field(&mut self, table: Option<&str>, name: &str) -> bool {
        self.resolve(table, name)
            .is_ok_and(|(_, _, f, _)| f.data_type == DataType::Number)
    }

    fn schema(&mut self, file: &str) -> Option<std::sync::Arc<calc::schema::Schema>> {
        // ponytail: only the current file is known; rebuilt on each call.
        (file.is_empty()).then(|| std::sync::Arc::new(self.db.calc_schema("")))
    }

    fn schema_with_objects(&mut self) -> Option<std::sync::Arc<calc::schema::Schema>> {
        let mut s = self.db.calc_schema("");
        self.db.describe_objects(&mut s);
        Some(std::sync::Arc::new(s))
    }

    fn value_list_items(&mut self, id: u64) -> Option<Vec<String>> {
        Some(self.list_items(u32::try_from(id).ok()?))
    }

    fn current_occurrence(&mut self) -> Option<String> {
        self.db
            .occurrences
            .iter()
            .find(|o| o.id == self.to)
            .map(|o| o.name.clone())
    }

    fn nth_record(
        &mut self,
        table: Option<&str>,
        name: &str,
        _repetition: usize,
        n: usize,
    ) -> Result<Value, calc::EvalError> {
        // A related field: the n-th related record; otherwise the n-th
        // record of the found set.
        if table.is_some()
            && let Ok((t, records, f, false)) = self.resolve(table, name)
        {
            let r = records.get(n.wrapping_sub(1)).copied();
            drop(records);
            let v = r.map_or_else(Value::empty, |r| self.db.text_kept(t, r, f, 1, None));
            return self.note(Ok(v));
        }
        let (t, _, f, _) = self.resolve(table, name)?;
        // (The list is not kept meanwhile: a running total comes back here
        // for each record.)
        let r = self.found_records().get(n.wrapping_sub(1)).copied();
        let v = r.map_or_else(Value::empty, |r| self.db.text_kept(t, r, f, 1, self.found));
        self.note(Ok(v))
    }

    fn denied(&mut self, table: Option<&str>, name: &str, n: Option<usize>) -> bool {
        let Ok((t, records, f, own)) = self.resolve(table, name) else {
            return false;
        };
        let Some(n) = n else {
            return self.db.refuses(t, f.id);
        };
        let at = match own {
            true => self.found_records().get(n.wrapping_sub(1)).copied(),
            false => records.get(n.wrapping_sub(1)).copied(),
        };
        self.db.refuses(t, f.id) || at.is_some_and(|r| self.db.hides(t, r, f.id))
    }

    /// CAL-17 §2.9, LK11, LK15: with no related record, the first record
    /// (in creation order) with the nearest key below or above this
    /// record's; 401 when there is none.
    /// 🔸 A longer path is not specified: unavailable.
    fn lookup_next(
        &mut self,
        table: Option<&str>,
        name: &str,
        higher: bool,
    ) -> Result<Value, calc::EvalError> {
        let db = self.db;
        let to = table.and_then(|n| db.to_named(n)).map_or(0, |t| t.id);
        let hops = db.path(self.to, to).unwrap_or_default();
        if hops.len() != 1 {
            return Err(calc::eval::unavailable("LookupNext"));
        }
        let (t, _, f, _) = self.resolve(table, name)?;
        match db.nearest(&hops, self.record, !higher) {
            Some(r) => {
                let v = db.text_kept(t, r, f, 1, None);
                self.note(Ok(v))
            }
            None => Err(calc::EvalError::new(401, "no lower or higher key")),
        }
    }

    /// The summary of the found set (break field = summary field), or of
    /// the record's group when the found set is sorted by the break field;
    /// empty otherwise, as in FileMaker.
    fn summary(
        &mut self,
        summary: (Option<&str>, &str),
        break_field: (Option<&str>, &str),
    ) -> Result<Value, calc::EvalError> {
        let (_, _, s, own) = self.resolve(summary.0, summary.1)?;
        let (t, _, b, own_break) = self.resolve(break_field.0, break_field.1)?;
        // CAL-17 §2.10 (GS05): an error whatever the sort.
        if s.kind != FieldKind::Summary {
            return Err(calc::EvalError::new(1216, "not a summary field"));
        }
        // GS06: a related break field groups nothing (🔸 nor does this
        // table's group a related summary field).
        if !(own && own_break) {
            return Ok(Value::empty());
        }
        let (sf, bf) = (s.id, b.id);
        let found = self.found_records();
        let _held = list(&found);
        let sort = self.found.map_or(&[][..], |f| f.sort);
        if sf == bf {
            return Ok(summary::kept_total(self.db, (t, sf), &found, sort));
        }
        let Some(level) = sort.iter().position(|k| k.own() == Some(bf)) else {
            return Ok(Value::empty());
        };
        let at = (t, sf);
        Ok(summary::kept_group(
            self.db,
            at,
            level,
            self.record,
            &found,
            sort,
        ))
    }

    fn self_value(&mut self) -> Result<Value, calc::EvalError> {
        self.self_value
            .clone()
            .ok_or_else(|| calc::eval::unavailable("Self"))
    }

    /// The found set's record IDs, or the related records' of another
    /// occurrence (CAL-21 v1.1.2 §2.3, R01).
    fn record_ids(&mut self, table: Option<&str>) -> Result<Vec<u64>, calc::EvalError> {
        let related = table
            .filter(|t| self.is_related(t))
            .and_then(|t| self.db.to_named(t));
        let (table, records) = match related {
            Some(to) => (to.base_table, self.related(to.id)),
            None => (self.table, self.found_records().to_vec()),
        };
        let Some(t) = self.db.table(table) else {
            return Ok(Vec::new());
        };
        Ok(records
            .iter()
            .filter_map(|r| t.records.get(*r).map(|r| r.id as u64))
            .collect())
    }

    fn rows(
        &mut self,
        table: &str,
        read: &dyn Fn(&str) -> bool,
    ) -> Result<calc::schema::Rows, calc::EvalError> {
        self.db
            .calc_rows(table, read)
            .ok_or_else(|| calc::EvalError::new(106, format!("table {table} missing")))
    }

    fn get(&mut self, flag: &str) -> Option<Value> {
        if flag.eq_ignore_ascii_case("CalculationRepetitionNumber") {
            return Some(Value::int(self.rep as i64));
        }
        if let Some(v) = self.env.as_mut().and_then(|e| e.get(flag)) {
            return Some(v);
        }
        if let Some(v) = with_front(self.db, |w| w.get(self.db, self.at(), flag)) {
            return Some(v);
        }
        self.db.account_flag(flag).or_else(|| self.found_flag(flag))
    }

    fn host_function(
        &mut self,
        name: &str,
        args: &[Value],
    ) -> Option<Result<Value, calc::EvalError>> {
        let r = self.env.as_mut().and_then(|e| e.host_function(name, args));
        // Every open file, to those a script's own data sources opened.
        let w = &self.db.windows;
        if name == "DatabaseNames" && !(w.all.is_empty() && w.hidden.is_empty()) {
            let own = match &r {
                Some(Ok(v)) => v.to_text(),
                _ => w.file.clone(),
            };
            return Some(Ok(Value::text(w.files(&own))));
        }
        if r.is_some() {
            return r;
        }
        if let Some(v) = with_front(self.db, |w| w.function(self.db, self.at(), name, args)) {
            return Some(Ok(v));
        }
        // 🔸 Anything but a readable PDF is empty; a file stored by
        // reference is not opened.
        if name == "GetTextFromPDF" {
            return Some(Ok(match args.first() {
                Some(Value::Container(c)) => Value::text(fmstore::pdf::text::text(&c.data)),
                // (🔸 An empty container field too.)
                _ => Value::text("?"),
            }));
        }
        // SCH-05 v1.4: every open file's windows, a calculation field too.
        (name == "WindowNames" && !w.all.is_empty()).then(|| {
            let file = args.first().map(Value::to_text);
            Ok(Value::text(w.names(file.as_deref())))
        })
    }

    fn variable(&mut self, name: &str, repetition: usize) -> Value {
        if let Some(e) = self.env.as_mut() {
            return e.variable(name, repetition);
        }
        let w = &self.db.windows;
        let global =
            || fmstore::runtime::callstack::variable(&w.globals, None, name, repetition as i64);
        (self
            .vars
            .get(&callstack::key(name, repetition as i64))
            .cloned())
        .or_else(|| {
            name.starts_with("$$")
                .then(|| w.set.get(name, repetition))?
        })
        .or_else(|| global().cloned())
        .unwrap_or_else(Value::empty)
    }

    fn set_variable(&mut self, name: &str, repetition: usize, value: Value) {
        if let Some(e) = self.env.as_mut() {
            return e.set_variable(name, repetition, value);
        }
        if self.of_field && name.starts_with("$$") {
            // A calculation read before may read it.
            self.known.clear();
            return self.db.windows.set.set(name, repetition, value);
        }
        self.vars
            .insert(callstack::key(name, repetition as i64), value);
    }
}

/// A date (or timestamp) with a four-digit year ("Strict data type: 4-digit
/// year date").
fn four_digit_date(text: &str, typed: &Value) -> bool {
    let date = text.split_whitespace().next().unwrap_or("");
    (matches!(typed, Value::Date(_) | Value::Timestamp(_))
        || calc::value::parse_date(date).is_some())
        && date
            .split(|c: char| !c.is_ascii_digit())
            .any(|p| p.len() == 4)
}

/// A time of day, 0:00:00 to 23:59:59 ("Strict data type: time of day").
fn time_of_day(secs: &calc::num::Num) -> bool {
    let n = |i| calc::num::cmp(secs, &calc::num::int(i));
    n(0).is_ge() && n(86_400).is_lt()
}

/// A failed validation rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    NotEmpty,
    Unique,
    Existing,
    /// Strict data type: numeric only.
    Numeric,
    /// Strict data type: 4-digit year date.
    Date,
    /// Strict data type: time of day.
    Time,
    /// Not a value of the field's "member of value list".
    ValueList,
    /// Outside the field's "in range" bounds.
    Range,
    /// The field's validation calculation is false.
    Calculation,
    /// More characters than the field's maximum.
    MaxChars,
}

impl Rule {
    /// FileMaker's error code (`Get ( LastError )` after a commit fails).
    pub fn code(self) -> u32 {
        match self {
            Rule::Date => 500,
            Rule::Time => 501,
            Rule::Numeric => 502,
            Rule::Range => 503,
            Rule::Unique => 504,
            Rule::Existing => 505,
            Rule::ValueList => 506,
            Rule::Calculation => 507,
            Rule::NotEmpty => 509,
            Rule::MaxChars => 511,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid {
    pub field: u32,
    pub rule: Rule,
    /// The user may accept the value anyway ("Allow user to override").
    pub can_override: bool,
    /// Validated always, not only during data entry: imports and Commit
    /// Records' "skip data entry validation" still check it.
    pub always: bool,
}

/// FileMaker's sort order for one field: ascending or descending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Ascending,
    Descending,
}

/// The database as SCH-06's `ValueListItems` reads a file
/// (`fmstore::valuelists::ValueListFile`): occurrences and fields by the
/// engine's ids, records by index in creation order, the related records
/// of `record` (occurrence, record index).
struct ValueListView<'a> {
    db: &'a Database,
    record: Option<(u32, usize)>,
    /// Only the values the account may see.
    shown: bool,
    /// Numbers, dates and times without the text they were typed as.
    plain: bool,
    /// What the other ones are written in ([`Database::list_locale`]).
    locale: fmp12::schema::Locale,
}

impl fmstore::valuelists::ValueListFile for ValueListView<'_> {
    fn value_lists(&self) -> BTreeMap<u32, fmstore::valuelists::ValueList> {
        use fmp12::valuelists::Source;
        use fmstore::valuelists::{
            BY_SECOND, CUSTOM, FieldRef, RELATED, RESORT_BLOCK, Resort, SECOND_ONLY, ValueList,
            VlDef,
        };
        let r = |(to, f): (u32, u32)| FieldRef::new(to, f);
        self.db
            .value_lists
            .iter()
            .filter_map(|v| {
                let (def, values) = match &v.source {
                    Source::Custom(text) => (
                        VlDef::new(CUSTOM),
                        text.split('\r').map(String::from).collect(),
                    ),
                    // The options as `fmp12::valuelists` reads them (SCH-06
                    // v1.3: all three in byte 2); the ids are the engine's.
                    Source::Field {
                        to,
                        field,
                        second,
                        second_only,
                        sort_by_second,
                        related_from,
                        resort,
                    } => (
                        VlDef {
                            second_options: related_from.filter(|o| *o != 0).map_or(0, |_| RELATED)
                                | if *sort_by_second { BY_SECOND } else { 0 }
                                | if *second_only { SECOND_ONLY } else { 0 },
                            second: second.map(r).unwrap_or_default(),
                            related_from: related_from.unwrap_or(0),
                            resort: resort.map(|language| Resort {
                                block: RESORT_BLOCK,
                                language,
                            }),
                            ..VlDef::field(r((*to, *field)))
                        },
                        Vec::new(),
                    ),
                    // SCH-06 §2.3: the other file's list, read as in that
                    // file (its items, taken by the application).
                    Source::External { source, list } => (
                        VlDef::new(CUSTOM),
                        self.db
                            .external_lists
                            .get(&(*source, *list))
                            .cloned()
                            .unwrap_or_default(),
                    ),
                    Source::Unknown(_) => return None,
                };
                let list = ValueList {
                    id: v.id,
                    name: v.name.clone(),
                    def: Some(def),
                    values,
                    uid: None,
                    meta: Default::default(),
                };
                Some((v.id, list))
            })
            .collect()
    }

    fn field(
        &self,
        occurrence: u32,
        field: u32,
    ) -> Option<(fmstore::fields::DataType, fmstore::index::Lang)> {
        let f = self.db.table_of(occurrence)?.field(field)?;
        let d = f.def.definition();
        let lang = d.options().index_lang().lang();
        Some((
            d.data_type()?,
            lang.unwrap_or(fmstore::index::Lang::Default),
        ))
    }

    fn records(&self, occurrence: u32) -> Vec<fmstore::valuelists::RecordId> {
        let n = self.db.table_of(occurrence).map_or(0, |t| t.records.len());
        (0..n as u64).collect()
    }

    fn value(&self, occurrence: u32, record: fmstore::valuelists::RecordId, field: u32) -> String {
        let Some(t) = self.db.table_of(occurrence) else {
            return String::new();
        };
        let r = record as usize;
        if self.shown && !self.db.can_see(t.id, r, field) {
            return String::new();
        }
        let v = self.db.value(t.id, r, field);
        match self.plain {
            true => v.plain().to_text(),
            false => stored_text(&v, &self.locale),
        }
    }

    fn related(&self, from: u32, occurrence: u32) -> Vec<fmstore::valuelists::RecordId> {
        match self.record {
            Some((to, r)) if to == from => self
                .db
                .related(to, r, occurrence)
                .into_iter()
                .map(|r| r as u64)
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The file's formats, those of what a pick stores (SCH-06 §2.3);
    /// `plain`, en-US ([`Database::value_list_typed`]).
    fn locale(&self) -> calc::Locale {
        match self.plain {
            true => fmlocale::en_us(),
            false => format::elements(&self.locale),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use fmp12::schema::{DateOrder, Locale};

    pub const T: u32 = 130;
    pub const PETS: u32 = 131;
    pub const NAME: u32 = 1;
    pub const AMOUNT: u32 = 2;
    pub const CITY: u32 = 3;
    pub const BORN: u32 = 4;
    pub const NOTE: u32 = 5;

    /// A sort by the table's own `fields`.
    pub fn by(fields: &[u32]) -> Vec<SortedBy> {
        let key = |f: &u32| (*f, Order::Ascending).into();
        fields.iter().map(key).collect()
    }

    /// `options` byte 0 = kind, 1 = data type.
    pub fn field(id: u32, name: &str, kind: u8, dt: u8) -> Field {
        let def = fmp12::schema::Field {
            name: name.into(),
            options: vec![kind, dt],
            ..Default::default()
        };
        Field {
            id,
            name: name.into(),
            kind: def.kind(),
            data_type: def.data_type(),
            calc: None,
            auto_calc: None,
            validation_calc: None,
            range: None,
            context: 0,
            def,
        }
    }

    /// LOC-01 v1.4 §2.10: Use System Formats is offered only when the
    /// file's formats differ from the system's.
    #[test]
    fn formats_differ_from_the_system() {
        let mut db = sample();
        let system = fmlocale::system_locale();
        db.locale.elements = Some(system);
        assert!(!db.formats_differ());
        let mut other = system.clone();
        other.currency_symbol = format!("{}x", other.currency_symbol);
        db.locale.elements = Some(Box::leak(Box::new(other)));
        assert!(db.formats_differ());
    }

    /// People (Name, Amount, City, Born, Note) and their Pets, related by name.
    pub fn sample() -> Database {
        let mut t = Table::new(
            T,
            "People",
            vec![
                field(NAME, "Name", 1, 1),
                field(AMOUNT, "Amount", 1, 2),
                field(CITY, "City", 1, 1),
                field(BORN, "Born", 1, 3),
                field(NOTE, "Note", 1, 1),
            ],
        );
        let rows = [
            ["Ada", "10", "Rome", "12/10/1815", "line 1\rline 2"],
            ["Bob \"B\"", "20", "Paris", "", ""],
            ["Cy", "30", "Rome", "", "a,b"],
            ["Di", "40", "Oslo", "", "tab\there"],
            ["Ed", "", "Rome", "", ""],
        ];
        for row in rows {
            let r = t.new_record();
            for (i, v) in row.iter().enumerate() {
                if !v.is_empty() {
                    t.records[r].values.insert(i as u32 + 1, v.to_string());
                }
            }
        }
        let mut pets = Table::new(
            PETS,
            "Pets",
            vec![field(1, "Owner", 1, 1), field(2, "Pet", 1, 1)],
        );
        for (o, p) in [("Ada", "Cat"), ("Ada", "Dog"), ("Cy", "Fish")] {
            let r = pets.new_record();
            pets.records[r].values = [(1, o.to_string()), (2, p.to_string())].into();
        }
        let to = |id: u32, name: &str| fmp12::graph::TableOccurrence {
            id,
            name: name.into(),
            base_table: id,
            ..Default::default()
        };
        Database {
            tables: vec![t, pets],
            occurrences: vec![to(T, "People"), to(PETS, "Pets")],
            relationships: vec![fmp12::graph::Relationship {
                left: T,
                right: PETS,
                predicates: vec![fmp12::graph::Predicate {
                    op: fmp12::graph::JoinOp::Equal,
                    left_field: NAME,
                    right_field: 1,
                }],
                ..Default::default()
            }],
            layouts: vec![],
            scripts: vec![],
            themes: vec![],
            value_lists: vec![],
            accounts: vec![],
            access: Default::default(),
            privilege_sets: vec![],
            locale: Locale::default(),
            data_entry: Default::default(),
            custom_functions: Default::default(),
            base_folder: String::new(),
            container_dir: None,
            container_folders: Vec::new(),
            open_folders: OpenFolders::default(),
            encrypted_at_rest: false,
            pictures: BTreeMap::new(),
            saved: Default::default(),
            recalc: Default::default(),
            windows: Default::default(),
            external_lists: Default::default(),
            external: Default::default(),
            reached: Default::default(),
            closed: Vec::new(),
            origin: None,
            joins: Default::default(),
            visited: Default::default(),
            auto_off: Default::default(),
            typed: Default::default(),
        }
    }

    /// CAL-17 §2.10, GS05, GS06: a first field that is no summary is error
    /// 1216; a related break field gives nothing.
    #[test]
    fn get_summary_reads_its_fields() {
        let mut db = sample();
        summary_field(&mut db, fmp12::schema::SummaryOp::Total, AMOUNT);
        db.tables[PETS as usize - T as usize].fields[0].name = "City".into();
        let ev = |sort: &[u32], src: &str| {
            let scope = Scope {
                found: Some(FoundSet {
                    table: T,
                    records: &[0, 2, 1],
                    sort: &by(sort),
                }),
                self_value: None,
            };
            db.eval_source_in(src, T, T, Some(0), &scope)
                .map_or_else(|e| format!("error {}", e.code), |v| v.to_text())
        };
        for sort in [&[][..], &[CITY]] {
            let bad = "EvaluationError ( Evaluate ( \"GetSummary ( Name ; City )\" ) )";
            assert_eq!(ev(sort, bad), "1216");
            assert_eq!(ev(sort, "GetSummary ( Total ; Pets::City )"), "");
        }
        assert_eq!(ev(&[CITY], "GetSummary ( People::Total ; City )"), "40");
    }

    /// LAY-09 §2.4, MF03: a field written with its occurrence shows it.
    #[test]
    fn merge_names_keep_the_occurrence_written() {
        let db = sample();
        let text = db.merge_stored("<<Name>> <<People::Name>>", T);
        assert_eq!(db.merge_names(&text, T), "<<Name>> <<People::Name>>");
    }

    #[test]
    fn merge_names_spell_references() {
        let db = sample();
        let r = |to, f| fmp12::layouts::merge_ref_text(to, f, to != T);
        let text = format!("Hi <<{}>>, <<{}>> <<Nope>>", r(T, NAME), r(PETS, 1));
        assert_eq!(
            db.merge_names(&text, T),
            "Hi <<Name>>, <<Pets::Owner>> <<Nope>>"
        );
        assert_eq!(db.merge_field(&r(PETS, 1), T), Some((PETS, 1)));
        // LAY-09 §2.2: a name before `::` that is no occurrence's finds
        // nothing, not the layout's own field.
        assert_eq!(db.merge_field("people::Name", T), db.merge_field("Name", T));
        assert!(db.merge_field("Name", T).is_some());
        assert_eq!(db.merge_field("Nobody::Name", T), None);
        // LAY-09 v1.2 MF03: typed names stored with U+0001 / U+0002.
        assert_eq!(
            db.merge_stored("Hi <<Name>>, <<Pets::Owner>> <<Nope>> <<$$v>>", T),
            format!("{text} <<$$v>>")
        );
    }

    /// Adds a summary field of `op` over `target` to People; returns its id.
    pub fn summary_field(db: &mut Database, op: fmp12::schema::SummaryOp, target: u32) -> u32 {
        let t = &mut db.tables[0];
        let id = t.fields.iter().map(|f| f.id).max().unwrap_or(0) + 1;
        let mut f = field(id, &format!("{op:?}"), 3, 2);
        f.def.summary_raw =
            fmp12::schema::Field::summary_bytes(fmp12::schema::Summary { op, field: target });
        t.fields.push(f);
        id
    }

    /// REC-01 v1.1: a duplicate keeps the modification count (`FC`), so
    /// `Get ( RecordModificationCount )` (CAL-33) reads the same.
    #[test]
    fn duplicate_keeps_the_modification_count() {
        let mut db = sample();
        db.tables[0].records[0].modifications = 3;
        let r = db.duplicate_record(T, 0).unwrap();
        assert_eq!(db.tables[0].records[r].modifications, 3);
        let v = db.eval_source("Get ( RecordModificationCount )", T, T, Some(r));
        assert_eq!(v.to_text(), "3");
    }

    #[test]
    fn stored_text_follows_file_formats() {
        let ts = calc::value::make_ts(
            calc::value::day_number(2026, 2, 1),
            &calc::num::int(14 * 3600 + 5 * 60 + 9),
        );
        let en = Locale::default();
        assert_eq!(
            stored_text(&Value::Timestamp(ts.clone()), &en),
            "2/1/2026 2:05:09 PM"
        );
        // A French file: its locale (and so its dates' form) is French.
        let fr = Locale {
            language: 24,
            date_order: DateOrder::Dmy,
            decimal: ',',
            am: String::new(),
            pm: String::new(),
            ..Locale::default()
        };
        assert_eq!(
            stored_text(&Value::Timestamp(ts), &fr),
            "01/02/2026 14:05:09"
        );
        assert_eq!(
            stored_text(&Value::Number(calc::num::parse("12.75").unwrap()), &fr),
            "12,75"
        );
    }

    /// LAY-03 v1.11 §2.11.1: the stored text of times, timestamps and
    /// dates in the English file `n9` (M-D-Y, 12-hour, ` AM`/` PM`), the
    /// system French.
    #[test]
    fn stored_text_of_dates_and_times() {
        let mut db = sample();
        let t = db.tables.iter_mut().find(|t| t.id == T).unwrap();
        t.fields.extend([
            field(10, "T", 1, 4),
            field(11, "TS", 1, 5),
            field(12, "D", 1, 3),
        ]);
        let (tm, ts, d) = (10, 11, 12);
        let time = |h: i64, m: i64| Value::Time(calc::num::int(h * 3600 + m * 60));
        let jan31 = calc::value::make_ts(
            calc::value::day_number(2024, 1, 31),
            &calc::num::int(13 * 3600 + 45 * 60),
        );
        let dec6 = Value::Date(calc::value::day_number(2026, 12, 6));
        // V58, V60: set by a script (and auto-entered).
        let en = &db.locale;
        assert_eq!(stored_text(&time(8, 30), en), "8:30:00");
        assert_eq!(stored_text(&time(20, 15), en), "20:15:00");
        assert_eq!(
            stored_text(&Value::Timestamp(jan31.clone()), en),
            "1/31/2024 1:45 PM"
        );
        assert_eq!(stored_text(&dec6, en), "12/6/2026");
        let creation = calc::value::make_ts(
            calc::value::day_number(2026, 12, 6),
            &calc::num::int(9 * 3600 + 25 * 60 + 49),
        );
        assert_eq!(
            stored_text(&Value::Timestamp(creation), en),
            "12/6/2026 9:25:49 AM"
        );
        // V57: typed under the file's settings.
        calc::functions::set_use_system_formats(false);
        let year = calc::value::cal_ctx(db.file_locale()).current_year;
        let typed = |f, s: &str| db.entered_text(T, f, s);
        for (f, s) in [
            (tm, "8:30"),
            (tm, "8:30:00 AM"),
            (tm, "8:30:00 am"),
            (tm, "20:15"),
            (tm, "0:00"),
            (d, "06/12/2026"),
            (d, "6-12-2026"),
            (ts, "1/31/2024 1:45 PM"),
            (ts, "1/31/2024 13:45:00"),
            (ts, "1/31/2024 1:45:00 PM"),
            (ts, "1/31/2024 0:00"),
        ] {
            assert_eq!(typed(f, s).as_deref(), Ok(s), "{s}");
        }
        for (f, s, want) in [
            (d, "6/12/26", "6/12/2026".to_string()),
            (d, "1/2/3", "1/2/2003".to_string()),
            (d, "12/6", format!("12/6/{year}")),
            (ts, "1/31/24 1:45:00 PM", "1/31/2024 1:45 PM".to_string()),
        ] {
            assert_eq!(typed(f, s), Ok(want), "{s}");
        }
        assert_eq!(
            typed(ts, "1/31/2024"),
            Err(Refusal::Timestamp("12/25/2013 11:09:03 PM".into()))
        );
        // V59: typed under the system's settings (French: D-M-Y, 24 hours).
        calc::functions::set_use_system_formats(true);
        let typed = |f, s: &str| db.entered_text(T, f, s).unwrap();
        assert_eq!(typed(tm, "8:30"), "8:30:00");
        assert_eq!(typed(tm, "20:15:00"), "20:15:00");
        assert_eq!(typed(ts, "31/01/2024 13:45"), "1/31/2024 1:45 PM");
        assert_eq!(typed(ts, "31/01/24 13:45:00"), "1/31/2024 1:45 PM");
        assert_eq!(typed(d, "06/12/26"), "12/6/2026");
        assert_eq!(typed(d, "6/12/2026"), "12/6/2026");
        // V62: date-order byte 6.
        db.locale.no_dates = true;
        let n96 = &db.locale;
        assert_eq!(stored_text(&dec6, n96), "");
        assert_eq!(stored_text(&Value::Timestamp(jan31), n96), "1:45 PM");
        assert_eq!(db.entered_text(T, d, "06/12/2026").as_deref(), Ok(""));
        assert_eq!(
            db.entered_text(T, ts, "31/01/2024 13:45").as_deref(),
            Ok(" 1:45 PM")
        );
        calc::functions::set_use_system_formats(false);
        assert_eq!(
            db.entered_text(T, d, "6/12/2026"),
            Err(Refusal::Date(String::new()))
        );
        assert_eq!(
            db.entered_text(T, ts, "1/31/2024 1:45 PM"),
            Err(Refusal::Timestamp(" 11:09:03 PM".into()))
        );
        calc::functions::set_use_system_formats(true);
    }

    /// LAY-03 v1.12 §2.11.2 (V64, V65, V68), file `n10` (M-D-Y, 12-hour),
    /// the system French.
    #[test]
    fn entry_details_and_refusals() {
        let mut db = sample();
        let t = db.tables.iter_mut().find(|t| t.id == T).unwrap();
        t.fields.extend([
            field(10, "T", 1, 4),
            field(11, "TS", 1, 5),
            field(12, "D", 1, 3),
        ]);
        let (tm, ts, d) = (10, 11, 12);
        // V64: a timestamp with no time is refused under system settings
        // too, the example in the system's form.
        calc::functions::set_use_system_formats(true);
        assert_eq!(
            db.entered_text(T, ts, "31/01/2024"),
            Err(Refusal::Timestamp("25/12/2013 23:09:03".into()))
        );
        // V65: out-of-range times kept as typed, read as durations; a
        // 3-digit year padded to four digits.
        calc::functions::set_use_system_formats(false);
        let loc = db.locale.clone();
        for (s, n) in [("25:00", 90000), ("24:00", 86400), ("8:75", 33300)] {
            assert_eq!(db.entered_text(T, tm, s).as_deref(), Ok(s));
            let v = typed_in(s, DataType::Time, &loc);
            assert_eq!(v, Value::Time(calc::num::int(n)), "{s}");
        }
        assert_eq!(db.entered_text(T, d, "1/2/203").as_deref(), Ok("1/2/0203"));
        assert_eq!(db.entered_text(T, d, "1/2/0203").as_deref(), Ok("1/2/0203"));
        assert_eq!(
            typed_in("1/2/0203", DataType::Date, &loc),
            Value::Date(calc::value::day_number(203, 1, 2))
        );
        assert_eq!(calc::value::day_number(203, 1, 2), 73780);
        // V68: byte 24 = 6, a timestamp stored as its time alone.
        db.locale.no_dates = true;
        let compile = |s: &str| fmp12::calc::compile(s, 0, &NoNames).unwrap().tokens;
        let tokens = compile(
            "GetAsNumber ( Self ) & \"|\" & Hour ( Self ) & \":\" & Minute ( Self ) & \"|\" & \
             Day ( Self ) & \"|\" & Year ( Self ) & \"|\" & IsEmpty ( Self )",
        );
        for raw in [" 1:45 PM", "1:45 PM"] {
            let v = typed_in(raw, DataType::Timestamp, &db.locale);
            assert_eq!(v, Value::Timestamp(calc::num::int(49500)), "{raw:?}");
            let got = db
                .eval_with_self(&tokens, T, 0, Some(0), &v, None)
                .to_text();
            assert_eq!(got, "49500|13:45|1|1|0", "{raw:?}");
        }
        // V74: it keeps its stored text (its other uses `?`, see
        // stored_text_and_timestamps_with_no_date_order).
        assert_eq!(
            typed_in("1/31/2024 1:45 PM", DataType::Timestamp, &db.locale).to_text(),
            "1/31/2024 1:45 PM"
        );
        calc::functions::set_use_system_formats(true);
    }

    /// Many records followed at once relate to what each relates to alone
    /// (one is compared, many are looked up): numbers, texts, both, several
    /// lines, empty.
    #[test]
    fn hop_from_many_records() {
        use fmp12::graph::JoinOp;
        let numbers = ["1", "2", "2", "", "10", "3"];
        let mixed = ["1", "b", "2\r10", "B", "", "é"];
        let texts = ["a", "b", "2\r10", "B", "1", "e"];
        for (l, r) in [
            (numbers, numbers),
            (numbers, mixed),
            (texts, numbers),
            (mixed, texts),
            (texts, texts),
        ] {
            let mut db = sample();
            let (mut a, mut b) = (db.tables[0].clone(), db.tables[0].clone());
            (a.id, b.id) = (901, 902);
            let mut n = 0;
            for (t, vals) in [(&mut a, l), (&mut b, r)] {
                let number = vals == numbers;
                let f = t.fields.iter_mut().find(|f| f.id == CITY).unwrap();
                f.data_type = if number {
                    DataType::Number
                } else {
                    DataType::Text
                };
                t.records.clear();
                for v in vals {
                    n += 1;
                    let mut rec = Record {
                        id: n,
                        ..Default::default()
                    };
                    rec.values.insert(CITY, v.into());
                    t.records.push(rec);
                }
            }
            let mut rel = fmp12::graph::Relationship {
                left: 901,
                right: 902,
                ..Default::default()
            };
            rel.predicates = vec![fmp12::graph::Predicate {
                left_field: CITY,
                right_field: CITY,
                op: JoinOp::Equal,
            }];
            for t in [&a, &b] {
                let mut o = db.occurrences[0].clone();
                (o.id, o.base_table) = (t.id, t.id);
                db.occurrences.push(o);
            }
            db.tables.extend([a, b]);
            let all: Vec<usize> = (0..6).collect();
            let mut each: Vec<usize> = all
                .iter()
                .flat_map(|&i| db.hop(901, &[i], 902, &rel))
                .collect();
            each.sort_unstable();
            each.dedup();
            assert!(!each.is_empty());
            assert_eq!(db.hop(901, &all, 902, &rel), each, "{l:?} {r:?}");
        }
    }

    #[test]
    fn completions_offer_entered_values() {
        let db = sample();
        assert_eq!(db.completions(T, CITY, "r"), ["Rome"]);
        assert_eq!(db.completions(T, CITY, "O"), ["Oslo"]);
        assert!(db.completions(T, CITY, "rome").is_empty());
        assert!(db.completions(T, CITY, "").is_empty());
    }

    struct NoNames;
    impl fmp12::calc::Resolve for NoNames {
        fn occurrences(&self) -> Vec<(u32, String)> {
            Vec::new()
        }
        fn fields(&self, _: u32) -> Vec<(u32, String)> {
            Vec::new()
        }
    }

    /// A layout object's stored formula sees the object's value as `Self`
    /// (conditional formats, hide conditions, tooltips) and the window's
    /// found set.
    #[test]
    fn eval_with_self() {
        let db = sample();
        let compile = |s: &str| fmp12::calc::compile(s, 0, &NoNames).unwrap().tokens;
        let tokens = compile("Self > 40 and Self < 100");
        let ev = |v: i64| db.eval_with_self(&tokens, T, 0, Some(0), &Value::int(v), None);
        assert_eq!(ev(50).to_text(), "1");
        assert_eq!(ev(30).to_text(), "0");
        // Without a value, Self is not available.
        assert_eq!(db.eval_source("Self", T, 0, Some(0)).to_text(), "?");
        let found = [2, 0];
        let fs = FoundSet {
            table: T,
            records: &found,
            sort: &by(&[NAME]),
        };
        let tokens = compile("Get ( RecordNumber ) & \"/\" & Get ( FoundCount )");
        let v = db.eval_with_self(&tokens, T, 0, Some(0), &Value::empty(), Some(fs));
        assert_eq!(v.to_text(), "2/2");
    }

    /// LOC-02 §2.3: a new field's index language (option bytes 4–7) is
    /// the file locale's, `fmlocale::default_index_language`; a new file
    /// has no data-entry choice stored, so the system's settings apply.
    #[test]
    fn new_field_index_language() {
        let bytes = fmp12::schema_edit::new_file("T").unwrap();
        let mut file = fmp12::File::from_bytes(bytes).unwrap();
        let mut db = Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let spec = FieldSpec::new("x", fmp12::schema::DataType::Text);
        let f = db.add_field(&mut file, t, &spec).unwrap();
        let o = &db.table(t).unwrap().field(f).unwrap().def.options;
        let lang = u32::from_be_bytes(o[4..8].try_into().unwrap());
        let want = fmlocale::default_index_language(db.file_locale());
        assert_eq!(lang, u32::from(want));
        assert_eq!(db.data_entry, fmlocale::DataEntryOption::AlwaysSystem);
    }

    /// LAY-03 v1.13 V70, byte 24 = 6 (`n116`): a date text stored earlier
    /// no longer reads as a date; a date made by a calculation is valid
    /// but its text is empty.
    #[test]
    fn get_as_date_with_no_date_order() {
        let mut db = sample();
        db.locale.no_dates = true;
        let compile = |s: &str| fmp12::calc::compile(s, 0, &NoNames).unwrap().tokens;
        let stored = typed_in("6/12/2026", DataType::Date, &db.locale);
        let probe = "\"[\" & GetAsDate ( Self ) & \"]\" & GetAsNumber ( GetAsDate ( Self ) ) & \
                     \"|\" & GetAsNumber ( Self ) & \"|\" & Day ( Self )";
        let got = db
            .eval_with_self(&compile(probe), T, 0, Some(0), &stored, None)
            .to_text();
        assert_eq!(got, "[?]?|0|?");
        let text = compile("GetAsDate ( \"6/12/2026\" )");
        let got = db.eval_with_self(&text, T, 0, Some(0), &Value::empty(), None);
        assert_eq!(got.to_text(), "?");
        for made in ["Date ( 6 ; 12 ; 2026 )", "GetAsDate ( 739779 )"] {
            let f = format!(
                "Let ( d = {made} ; \"[\" & d & \"]\" & IsEmpty ( d ) & \"|\" & \
                 GetAsNumber ( d ) & \"|\" & Day ( d ) )"
            );
            let got = db.eval_with_self(&compile(&f), T, 0, Some(0), &Value::empty(), None);
            assert_eq!(got.to_text(), "[]0|739779|12", "{made}");
        }
        // The other files read and write dates as before.
        db.locale.no_dates = false;
        let got = db.eval_with_self(&text, T, 0, Some(0), &Value::empty(), None);
        assert_eq!(got.to_text(), "6/12/2026");
    }

    /// LAY-03 v1.14 V74, V75, byte 24 = 6 (`n126`): a stored date or
    /// timestamp field gives its stored text as text, `?` only as a date;
    /// a timestamp's text is the empty date, a space and the time.
    #[test]
    fn stored_text_and_timestamps_with_no_date_order() {
        let mut db = sample();
        db.locale.no_dates = true;
        let compile = |s: &str| fmp12::calc::compile(s, 0, &NoNames).unwrap().tokens;
        let eval = |db: &Database, f: &str, v: &Value| {
            db.eval_with_self(&compile(f), T, 0, Some(0), v, None)
                .to_text()
        };
        // V74
        for raw in ["6/12/2026", "11/25/2020"] {
            let d = typed_in(raw, DataType::Date, &db.locale);
            let probe = "Self & \"|\" & GetAsText ( Self ) & \"|\" & Length ( Self ) & \"|\" & \
                         GetAsDate ( Self ) & \"|\" & GetAsNumber ( Self )";
            let want = format!("{raw}|{raw}|{}|?|0", raw.len());
            assert_eq!(eval(&db, probe, &d), want);
            assert_eq!(eval(&db, "Self", &d), raw);
        }
        let ts = typed_in("1/31/2024 1:45 PM", DataType::Timestamp, &db.locale);
        assert_eq!(
            eval(&db, "Self & \"|\" & GetAsText ( Self )", &ts),
            "1/31/2024 1:45 PM|1/31/2024 1:45 PM"
        );
        // V68: the timestamp stored with its date is `?` otherwise.
        let probe = "GetAsNumber ( Self ) & \"|\" & Day ( Self ) & \"|\" & GetAsDate ( Self )";
        assert_eq!(eval(&db, probe, &ts), "?|?|?");
        // V75
        let e = Value::empty();
        assert_eq!(
            eval(&db, "GetAsTimestamp ( \"1/31/2024 1:45 PM\" )", &e),
            "?"
        );
        for arg in ["\"1:45 PM\"", "\" 1:45 PM\"", "49500"] {
            let f = format!(
                "Let ( t = GetAsTimestamp ( {arg} ) ; \"[\" & t & \"]\" & GetAsNumber ( t ) & \
                 \"|\" & Year ( t ) )"
            );
            assert_eq!(eval(&db, &f, &e), "[ 1:45 PM]49500|1", "{arg}");
        }
        let f = "Let ( t = Timestamp ( Date ( 1 ; 31 ; 2024 ) ; Time ( 13 ; 45 ; 0 ) ) ; \
                 \"[\" & t & \"]\" & GetAsNumber ( t ) )";
        assert_eq!(eval(&db, f, &e), "[ 1:45 PM]63842305500");
    }
}
