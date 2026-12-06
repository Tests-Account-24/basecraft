//! Decoding of tables, fields and records from the path store.

use std::collections::BTreeMap;

use crate::path_int;
use crate::{Chunk, Error, File, int_path, store_id, text};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// Internal id (path element, >= 128).
    pub id: u32,
    pub name: String,
    pub fields: BTreeMap<u32, Field>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub comment: String,
    /// Raw 26-byte option block (key 2), kept for lossless writing.
    pub options: Vec<u8>,
    /// Raw summary definition of a summary field (key 9), see [`Field::summary`].
    pub summary_raw: Vec<u8>,
    /// Raw lookup definition (key 8), see [`Field::lookup`].
    pub lookup_raw: Vec<u8>,
    /// Value copied when a lookup finds no match (key 11).
    pub lookup_constant: String,
    /// Value list of "member of value list" validation (key 7).
    pub value_list_raw: Vec<u8>,
    /// Custom validation message: the calculation's text (key 24).
    pub message: String,
    /// Next value of a serial number (key 12, text).
    pub serial_next: String,
}

/// What a lookup copies when no related record matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoMatch {
    DontCopy,
    /// The value of the record with the next lower match value.
    Lower,
    /// The value of the record with the next higher match value.
    Higher,
    Constant(String),
}

/// Auto-enter lookup of a field (key 8): copy `field` of the first record
/// related through occurrence `from`, starting from occurrence `context`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    /// Occurrence the lookup starts from ("Starting with table").
    pub context: u32,
    /// Related occurrence to copy from.
    pub from: u32,
    pub field: u32,
    pub no_match: NoMatch,
    /// Copy an empty value too ("Don't copy contents if empty" off).
    pub copy_empty: bool,
}

/// Field id in a 4-byte reference slot `len 01 path-int` at `b[at..]`.
fn slot_field(b: &[u8], at: usize) -> Option<u32> {
    let n = *b.get(at)? as usize;
    crate::path_int(b.get(at + 2..at + 1 + n)?)
}

/// Occurrence in a 5-byte reference slot `len 03 D0 hi lo` at `b[at..]`.
fn slot_to(b: &[u8], at: usize) -> Option<u32> {
    let n = *b.get(at)? as usize;
    crate::graph::to_ref(b.get(at + 1..at + 1 + n)?)
}

/// Operation of a summary field ("Total of", "Count of"...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryOp {
    Total,
    Average,
    Count,
    Minimum,
    Maximum,
    StandardDeviation,
    FractionOfTotal,
    List,
}

/// Definition of a summary field: the operation and the summarized field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub op: SummaryOp,
    /// Field id in the same table.
    pub field: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Normal,
    Calculated,
    Summary,
    Unknown(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataType {
    Text,
    Number,
    Date,
    Time,
    Timestamp,
    Container,
    Unknown(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Indexing {
    None,
    Minimal,
    All,
}

/// Auto-entered creation/modification value (option byte 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoStamp {
    CreationDate,
    CreationTime,
    CreationTimestamp,
    CreationName,
    CreationAccountName,
    ModificationDate,
    ModificationTime,
    ModificationTimestamp,
    ModificationName,
    ModificationAccountName,
}

/// Validation flags (option bytes 14–15).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Validation {
    pub always: bool,
    pub allow_override: bool,
    pub not_empty: bool,
    pub unique: bool,
    pub existing: bool,
    pub range: bool,
    pub value_list: bool,
    pub max_size: bool,
    pub calculation: bool,
    pub custom_message: bool,
    pub strict_numeric: bool,
    pub strict_four_digit_year: bool,
    pub strict_time: bool,
}

impl Field {
    /// A bit `fmstore` does not type: byte `byte` of the definition.
    fn bit(&self, byte: usize, bit: u8) -> bool {
        self.options.get(byte).is_some_and(|b| b & (1 << bit) != 0)
    }
    fn byte(&self, i: usize) -> u8 {
        self.options.get(i).copied().unwrap_or(0)
    }

    /// The 26-byte definition (key 2) as `fmstore` types it (SCH-02),
    /// zero-padded when shorter.
    pub fn definition(&self) -> fmstore::fields::Definition {
        let mut b = [0; fmstore::fields::DEFINITION_LEN];
        let n = self.options.len().min(b.len());
        b[..n].copy_from_slice(&self.options[..n]);
        fmstore::fields::Definition(b)
    }

    /// The options, words W1–W11 of the definition (SCH-03).
    pub fn store_options(&self) -> fmstore::options::Options {
        self.definition().options()
    }

    pub fn kind(&self) -> FieldKind {
        use fmstore::fields::Kind;
        match self.definition().kind() {
            Some(Kind::Standard) => FieldKind::Normal,
            Some(Kind::Calculation) => FieldKind::Calculated,
            Some(Kind::Summary) => FieldKind::Summary,
            None => FieldKind::Unknown(self.byte(0)),
        }
    }

    pub fn data_type(&self) -> DataType {
        use fmstore::fields::DataType as T;
        match self.definition().data_type() {
            Some(T::Text) => DataType::Text,
            Some(T::Number) => DataType::Number,
            Some(T::Date) => DataType::Date,
            Some(T::Time) => DataType::Time,
            Some(T::Timestamp) => DataType::Timestamp,
            Some(T::Container) => DataType::Container,
            None => DataType::Unknown(self.byte(1)),
        }
    }

    /// Index language id (W3: 21 = English, Unicode ids above).
    pub fn language(&self) -> u32 {
        let o = self.store_options();
        u32::from(o.word(2)) << 16 | u32::from(o.index_lang().code())
    }

    pub fn indexing(&self) -> Indexing {
        let o = self.store_options();
        // ponytail: W4 `0800` also reads as Minimal (BaseCraft's reading,
        // not typed by SCH-03); its exact role is unknown.
        if o.word_index() {
            Indexing::All
        } else if o.value_index() || o.word(4) & 0x0800 != 0 {
            Indexing::Minimal
        } else {
            Indexing::None
        }
    }

    pub fn auto_index(&self) -> bool {
        !self.store_options().auto_index_off()
    }
    pub fn global(&self) -> bool {
        self.store_options().global()
    }
    /// Calculation results are stored (unstored calcs clear this).
    pub fn stored(&self) -> bool {
        !self.store_options().unstored()
    }
    /// Container data stored outside the file ("Store container data
    /// externally"): byte 10 bit 4, open storage bit 5; secure storage
    /// "with fewer folders" byte 8 bit 2 (FORMAT.md §13; not typed by
    /// SCH-03).
    pub fn external_storage(&self) -> Option<crate::containers::Storage> {
        use crate::containers::Storage;
        let b = self.byte(10);
        (b & 0x10 != 0).then(|| {
            if b & 0x20 != 0 {
                Storage::Open
            } else {
                Storage::Secure {
                    fewer_folders: self.byte(8) & 0x04 != 0,
                }
            }
        })
    }
    pub fn max_repetitions(&self) -> u16 {
        self.definition().repetitions()
    }

    pub fn prohibit_modification(&self) -> bool {
        self.store_options().prohibit_modification()
    }
    /// Serial number generated on commit or on creation.
    pub fn auto_serial(&self) -> bool {
        let o = self.store_options();
        o.serial_on_commit() || o.serial_on_create()
    }
    /// Looked-up value (W5 `0400`, not typed by SCH-03).
    pub fn auto_lookup(&self) -> bool {
        self.bit(10, 2)
    }
    pub fn auto_stamp(&self) -> Option<AutoStamp> {
        use AutoStamp::*;
        use fmstore::options::AutoValue as V;
        Some(match self.store_options().auto_value()? {
            V::CreationDate => CreationDate,
            V::CreationTime => CreationTime,
            V::CreationTimestamp => CreationTimestamp,
            V::CreationName => CreationName,
            V::CreationAccount => CreationAccountName,
            V::ModificationDate => ModificationDate,
            V::ModificationTime => ModificationTime,
            V::ModificationTimestamp => ModificationTimestamp,
            V::ModificationName => ModificationName,
            V::ModificationAccount => ModificationAccountName,
        })
    }
    pub fn auto_constant(&self) -> bool {
        self.store_options().auto_data()
    }
    pub fn auto_calculation(&self) -> bool {
        self.store_options().auto_calc()
    }
    pub fn auto_last_visited(&self) -> bool {
        self.store_options().last_visited()
    }
    /// W5 `0020` as BaseCraft reads it on an auto-enter calculation:
    /// evaluate even when the referenced fields are empty. SCH-03 names
    /// the same bit « do not evaluate if all referenced fields are empty »
    /// on calculation fields (an open conflict), so it is read raw.
    pub fn auto_always_evaluate(&self) -> bool {
        self.bit(11, 5)
    }
    pub fn auto_overwrite(&self) -> bool {
        self.store_options().calc_replaces()
    }
    /// W5 `0040` (not typed by SCH-03).
    pub fn furigana(&self) -> bool {
        self.bit(11, 6)
    }

    /// Summary definition (key 9): byte 0 = operation, bytes 8.. = `02 len
    /// path-int field`. Operations 1 (Total) and 3 (Count) and the field
    /// position are seen in the templates (FORMAT.md §5).
    /// ponytail: the other operation numbers follow FileMaker's dialog order
    /// and are unverified. Options: [`Field::summary_running`],
    /// [`Field::summary_restart`], [`Field::summary_by`].
    pub fn summary(&self) -> Option<Summary> {
        use SummaryOp::*;
        if self.kind() != FieldKind::Summary {
            return None;
        }
        let b = &self.summary_raw;
        let op = match b.first()? {
            1 => Total,
            2 => Average,
            3 => Count,
            4 => Minimum,
            5 => Maximum,
            6 => StandardDeviation,
            7 => FractionOfTotal,
            // 8 shows a count in FileMaker; not an option of its dialog.
            9 => List,
            _ => return None,
        };
        // Bytes 8… are a field reference: length, 01, path integer.
        let n = (*b.get(8)? as usize).checked_sub(1)?;
        let field = crate::path_int(b.get(10..10 + n)?)?;
        Some(Summary { op, field })
    }

    /// Encodes a summary definition the way [`Field::summary`] reads it
    /// (databases built in code, tests).
    pub fn summary_bytes(s: Summary) -> Vec<u8> {
        use SummaryOp::*;
        let op = match s.op {
            Total => 1,
            Average => 2,
            Count => 3,
            Minimum => 4,
            Maximum => 5,
            StandardDeviation => 6,
            FractionOfTotal => 7,
            List => 9,
        };
        let mut b = vec![op, 0, 2, 1, 0, 0, 0xFE, 0x7F, 2, 1];
        b.push(s.field.min(127) as u8);
        b
    }

    /// Summary options (key 9 byte 1): 0x04 running total or count, 0x10
    /// restart for each sorted group, 0x01 a second field is given.
    pub fn summary_running(&self) -> bool {
        self.summary_raw.get(1).is_some_and(|b| b & 0x04 != 0)
    }

    /// "Restart summary for each sorted group" of a running summary.
    pub fn summary_restart(&self) -> bool {
        self.summary_raw.get(1).is_some_and(|b| b & 0x10 != 0)
    }

    /// Standard deviation "by population": operation 6 with option 0x01
    /// (checked in FileMaker's Table view).
    pub fn summary_population(&self) -> bool {
        let b = &self.summary_raw;
        self.kind() == FieldKind::Summary
            && b.first() == Some(&6)
            && b.get(1).is_some_and(|f| f & 0x01 != 0)
    }

    /// The summary's second field: the sort field a running summary
    /// restarts on, the weight of a weighted average, or the field a
    /// fraction of total is subtotaled by.
    pub fn summary_by(&self) -> Option<u32> {
        let b = &self.summary_raw;
        b.get(1).filter(|f| **f & 0x01 != 0)?;
        if self.summary_population() {
            return None;
        }
        slot_field(b, 22)
    }

    /// The summary's second field as stored (FND-06 §2.2, bytes 22–29),
    /// whether or not its options use it.
    pub fn summary_second(&self) -> Option<u32> {
        slot_field(&self.summary_raw, 22).filter(|f| *f != 0)
    }

    /// Increment of the serial number (W9, at least 1).
    pub fn serial_increment(&self) -> u32 {
        u32::from(self.store_options().serial_increment()).max(1)
    }

    /// Maximum number of characters of "maximum size" validation (W11).
    pub fn max_size(&self) -> Option<u32> {
        self.validation()
            .max_size
            .then(|| u32::from(self.store_options().max_length()))
    }

    /// Value list of "member of value list" validation (key 7 starts with
    /// `len 01 path-int`).
    pub fn validation_value_list(&self) -> Option<u32> {
        self.validation().value_list.then_some(())?;
        slot_field(&self.value_list_raw, 0)
    }

    /// Lookup definition (key 8): no-match option (0 don't copy, 1 next
    /// lower, 2 next higher, 3 constant), copy empty (1), then the source
    /// as a field reference (occurrence slot, `7F`, field slot, u16, u16
    /// repetition) and the starting occurrence slot.
    pub fn lookup(&self) -> Option<Lookup> {
        if !self.auto_lookup() {
            return None;
        }
        let b = &self.lookup_raw;
        Some(Lookup {
            no_match: match b.first()? {
                1 => NoMatch::Lower,
                2 => NoMatch::Higher,
                3 => NoMatch::Constant(self.lookup_constant.clone()),
                _ => NoMatch::DontCopy,
            },
            copy_empty: *b.get(1)? == 1,
            from: slot_to(b, 2)?,
            field: slot_field(b, 8)?,
            context: slot_to(b, 16)?,
        })
    }

    /// Validation options: W7 as SCH-03 types it; value list (`0100`),
    /// strict time (`4000`), custom message (`8000`) and calculation
    /// (`0001`) are not typed by SCH-03 and read raw.
    pub fn validation(&self) -> Validation {
        let o = self.store_options();
        Validation {
            value_list: self.bit(14, 0),
            max_size: o.max_chars(),
            always: o.validate_always(),
            strict_numeric: o.numeric_only(),
            strict_four_digit_year: o.four_digit_year(),
            strict_time: self.bit(14, 6),
            custom_message: self.bit(14, 7),
            calculation: self.bit(15, 0),
            allow_override: !o.no_override(),
            not_empty: o.not_empty(),
            unique: o.unique(),
            existing: o.existing(),
            range: o.in_range(),
        }
    }
}

/// Record id → (field id → value). Repetition n ≥ 2 of field f is at key
/// [`rep_key`]`(f, n)`.
pub type Records = BTreeMap<u32, BTreeMap<u32, String>>;

/// Key of repetition `rep` of field `field` in a record's value map:
/// the field id for repetition 1, `field | rep << 16` beyond.
pub fn rep_key(field: u32, rep: u32) -> u32 {
    if rep <= 1 { field } else { field | rep << 16 }
}

/// Inverse of [`rep_key`]: (field, repetition).
pub fn split_rep_key(key: u32) -> (u32, u32) {
    (key & 0xFFFF, (key >> 16).max(1))
}

/// Key bytes of a value in a record node (FORMAT.md §13): the field id
/// (one byte below 128, else a 2-byte path integer with its top bit set),
/// then for repetition n ≥ 2 a byte n (`07 02` = field 7, repetition 2;
/// `80 03 03` = field 131, repetition 3). The same bytes name the sub-path
/// of a long value.
// ponytail: repetitions above 255 not observed; their spelling is a guess.
pub fn value_key_bytes(field: u32, rep: u32) -> Vec<u8> {
    let mut k = crate::save::path_elem(field);
    if rep > 1 {
        k.push(rep as u8);
    }
    k
}

/// The [`rep_key`] a record key spelled `raw` stores, if it is a value of
/// one of the table's fields (not a record key such as 252).
pub fn value_key(raw: &[u8], table: &Table) -> Option<u32> {
    let has = |f: u32| table.fields.contains_key(&f);
    let repeats = |f: u32, r: u8| {
        r >= 2
            && table
                .fields
                .get(&f)
                .is_some_and(|d| d.max_repetitions() >= r as u16)
    };
    match *raw {
        [f] => has(f as u32).then_some(f as u32),
        // A field below 128 and a repetition (top bit clear).
        [f, r] if f < 0x80 => repeats(f as u32, r).then(|| rep_key(f as u32, r as u32)),
        [_, _] => crate::path_int(raw).filter(|f| has(*f)),
        [_, _, r] => {
            let f = crate::path_int(&raw[..2])?;
            repeats(f, r).then(|| rep_key(f, r as u32))
        }
        _ => None,
    }
}

/// [`value_key`] of a record item whose 2-byte key the reader gave as the
/// integer `key`: the top bit telling a field ≥ 128 (`81 02`) from a
/// repetition (`01 02`) is lost, so a repetition of a repeating field wins.
fn int_value_key(key: u32, table: &Table) -> Option<u32> {
    if key < 0x80 {
        return value_key(&[key as u8], table);
    }
    let v = key - 0x80;
    let (hi, lo) = ((v >> 8) as u8 & 0x7F, v as u8);
    value_key(&[hi, lo], table).or_else(|| value_key(&[hi | 0x80, lo], table))
}
/// The base tables and their fields, read by `fmstore`: the catalog
/// `[3].[16]` (SCH-01) and each table's field catalog `[T].[3]` (SCH-02:
/// name, definition, comment, next serial). The keys `fmstore` does not
/// type (7 value list, 8 lookup, 9 summary, 11 lookup constant, 24
/// validation message) are read here.
pub fn tables(file: &File) -> Result<Vec<Table>, Error> {
    if let Some(t) = file.tables.get() {
        return Ok(t.clone());
    }
    let t = read_tables(file)?;
    Ok(file.tables.get_or_init(|| t).clone())
}

fn read_tables(file: &File) -> Result<Vec<Table>, Error> {
    // `fmstore` reads each catalog through the index: not the leaves of
    // the records.
    let catalog = fmstore::tables::read_catalog(file.bytes(), &fmstore::tables::TABLES)?;
    let mut raw: BTreeMap<(u32, u32), Field> = BTreeMap::new();
    file.walk_where(
        |a, b| a >= 128 && b == Some(3),
        |path, c| {
            let p = int_path(path);
            let (Some([t, 3, 5, f]), Chunk::Kv { key, data }) = (p.as_deref(), c) else {
                return;
            };
            if ![7, 8, 9, 11, 24].contains(key) {
                return;
            }
            let field = raw.entry((*t, *f)).or_default();
            match key {
                9 => field.summary_raw = data.to_vec(),
                8 => field.lookup_raw = data.to_vec(),
                11 => field.lookup_constant = text(data),
                7 => field.value_list_raw = data.to_vec(),
                24 => field.message = text(data),
                _ => {}
            }
        },
    )?;
    let mut out = Vec::new();
    for e in catalog.entries.into_values() {
        let id = store_id(e.id);
        if id < 128 || e.name.is_empty() {
            continue;
        }
        let fields = fmstore::fields::read_fields(file.bytes(), e.id)?
            .fields
            .into_values()
            .filter(|f| !f.name.is_empty())
            .map(|f| {
                let fid = store_id(f.id);
                let field = Field {
                    name: f.name,
                    comment: f.comment.unwrap_or_default(),
                    options: f.definition.map(|d| d.0.to_vec()).unwrap_or_default(),
                    serial_next: f.side.next_serial.unwrap_or_default(),
                    ..raw.remove(&(id, fid)).unwrap_or_default()
                };
                (fid, field)
            })
            .collect();
        out.push(Table {
            id,
            name: e.name,
            fields,
        });
    }
    Ok(out)
}

/// Stored values of a table's records, as text (FileMaker stores numbers,
/// dates, times and timestamps as text too, FORMAT.md §13). Keys of a
/// record that are not fields of the table (e.g. 252, a modification
/// count) are left out.
pub fn records(file: &File, table: &Table) -> Result<Records, Error> {
    Ok(raw_values(file, table, true)?
        .into_iter()
        .map(|(r, vals)| (r, vals.into_iter().map(|(f, b)| (f, text(&b))).collect()))
        .collect())
}

/// [`records`] for record `id` alone, `None` when the file has no such
/// record: reads only the leaves that hold it (`fmstore::tree::scan_under`).
pub fn record(file: &File, table: &Table, id: u32) -> Result<Option<BTreeMap<u32, String>>, Error> {
    use crate::save::path_elem;
    let rec = [path_elem(table.id), vec![5], path_elem(id)];
    let items =
        fmstore::tree::scan_under(file.bytes(), &rec).map_err(|e| Error::Index(e.into()))?;
    if items.is_empty() {
        return Ok(None);
    }
    // A key as the reader's chunks give it: an integer up to 2 bytes.
    let int = |k: &[u8]| match k {
        [x] => Some(u32::from(*x)),
        [_, _] => path_int(k),
        _ => None,
    };
    let mut raw: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    for (k, v) in items {
        if k.kind != fmstore::tree::ItemKind::Value {
            continue;
        }
        match &k.full[rec.len()..] {
            [key] if key.len() == 3 => {
                if let Some(f) = value_key(key, table) {
                    raw.insert(f, v);
                }
            }
            [key] if !v.is_empty() => {
                if let Some(f) = int(key).and_then(|k| int_value_key(k, table)) {
                    raw.insert(f, v);
                }
            }
            // Long value: chunks 1…n (FORMAT.md §13).
            [f, key] => {
                if let (Some(f), Some(n @ 1..)) = (value_key(f, table), int(key)) {
                    let e = raw.entry(f).or_default();
                    if n == 1 {
                        e.clear();
                    }
                    e.extend_from_slice(&v);
                }
            }
            _ => {}
        }
    }
    Ok(Some(raw.into_iter().map(|(f, b)| (f, text(&b))).collect()))
}

/// Record key 252 of table `table`'s records, by record id: the number of
/// committed modifications, a length-prefixed big-endian integer (`01 03`
/// = 3). Records without it have never been modified (FORMAT.md §13).
pub fn modification_counts(file: &File, table: u32) -> Result<BTreeMap<u32, u32>, Error> {
    let mut counts = BTreeMap::new();
    file.walk_where(
        |a, b| a == table && b == Some(5),
        |path, c| {
            // (A table occurrence element `D0 hi lo` is 3 bytes long.)
            let ([tp, _, _], Chunk::Kv { key: 252, data }) = (path, c) else {
                return;
            };
            if tp.len() > 2 {
                return;
            }
            if let (Some([t, 5, _]), Some(r), Some((n, digits))) = (
                int_path(path).as_deref(),
                crate::save::key_int(path[2]),
                data.split_first(),
            ) && *t == table
                && digits.len() == *n as usize
                && digits.len() <= 4
            {
                counts.insert(r, digits.iter().fold(0u32, |a, b| a << 8 | *b as u32));
            }
        },
    )?;
    Ok(counts)
}

/// Values of the table's global fields, by value key (as a record's):
/// FileMaker keeps them once per table at `[T].[8]`, stored like a
/// record's values (FORMAT.md §13, "Global fields").
pub fn globals(file: &File, table: &Table) -> Result<BTreeMap<u32, String>, Error> {
    Ok(raw_values(file, table, false)?
        .remove(&0)
        .unwrap_or_default()
        .into_iter()
        .map(|(f, b)| (f, text(&b)))
        .collect())
}

/// Raw values under `[T].[5].[R]` (`records`, by record id) or `[T].[8]`
/// (the globals, as record 0).
fn raw_values(
    file: &File,
    table: &Table,
    records: bool,
) -> Result<BTreeMap<u32, BTreeMap<u32, Vec<u8>>>, Error> {
    let t = table.id;
    let mut raw: BTreeMap<u32, BTreeMap<u32, Vec<u8>>> = BTreeMap::new();
    let want = if records { 5 } else { 8 };
    file.walk_where(
        |a, b| a == t && b == Some(want),
        |path, c| {
            let [tp, sub, rest @ ..] = path else {
                return;
            };
            // (A table occurrence element `D0 hi lo` is 3 bytes long.)
            if tp.len() > 2 || path_int(tp) != Some(t) || path_int(sub) != Some(want) {
                return;
            }
            let (r, rest) = match rest {
                [rec, rest @ ..] if records => match crate::save::key_int(rec) {
                    Some(r) => (r, rest),
                    None => return,
                },
                _ if records => return,
                _ => (0, rest),
            };
            match (rest, c) {
                ([], Chunk::Kv { key, data }) => {
                    if let Some(k) = int_value_key(*key, table) {
                        raw.entry(r).or_default().insert(k, data.to_vec());
                    }
                }
                // Repetitions of fields ≥ 128: 3-byte keys (ops 10–17).
                ([], Chunk::Data(d)) if d.len() >= 3 => {
                    if let Some(k) = value_key(&d[..3], table) {
                        raw.entry(r).or_default().insert(k, d[3..].to_vec());
                    }
                }
                ([], Chunk::KvLong { key, data }) if key.len() == 3 => {
                    if let Some(k) = value_key(key, table) {
                        raw.entry(r).or_default().insert(k, data.to_vec());
                    }
                }
                ([], Chunk::Marker) => {
                    raw.entry(r).or_default();
                }
                // Long value: chunks 1…n, concatenated before decoding (a
                // chunk may end inside an SCSU sequence).
                ([f], Chunk::Kv { key, data }) if *key >= 1 => {
                    if let Some(k) = value_key(f, table) {
                        let e = raw.entry(r).or_default().entry(k).or_default();
                        if *key == 1 {
                            e.clear();
                        }
                        e.extend_from_slice(data);
                    }
                }
                _ => {}
            }
        },
    )?;
    Ok(raw)
}

/// Order of day, month and year in the file's date format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateOrder {
    #[default]
    Mdy,
    Dmy,
    Ymd,
}

/// The file's saved formats (`[2]` key 13). Records store dates, times,
/// timestamps and numbers as text in these formats (FORMAT.md §13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locale {
    /// Language id, as in field option bytes 4–7 (21 = English).
    pub language: u32,
    pub list_separator: char,
    pub thousands: char,
    pub decimal: char,
    pub date_separator: char,
    pub time_separator: char,
    pub date_order: DateOrder,
    /// Suffixes of 12-hour times, e.g. " AM"; empty for a 24-hour locale.
    pub am: String,
    pub pm: String,
    /// The file's data formats (`[2]` key 134; empty when the file has
    /// none): what FileMaker gives a new field object (`formats::Format::for_new_object`).
    pub formats: Vec<u8>,
    /// The file's LOC-01 elements with its own stored names, quarters and
    /// long-date separators (LAY-03 v1.5 §2.11), set by the engine when
    /// the file holds them; `None`: its language's preset.
    pub elements: Option<&'static fmlocale::LocaleElements>,
    /// Date-order byte 6 to 255 (LAY-03 v1.11 §2.11.1, V61–V62): dates
    /// are written empty, a timestamp only its time.
    pub no_dates: bool,
}

impl Default for Locale {
    /// English (United States), the format of the English templates.
    fn default() -> Self {
        Locale {
            language: 21,
            list_separator: ',',
            thousands: ',',
            decimal: '.',
            date_separator: '/',
            time_separator: ':',
            date_order: DateOrder::Mdy,
            am: " AM".into(),
            pm: " PM".into(),
            formats: Vec::new(),
            elements: None,
            no_dates: false,
        }
    }
}

/// Decodes the locale block: u32 language, 6 bytes, list separator (1 byte),
/// then UTF-16 BE quotes (2), thousands, decimal, date and time separators,
/// `02`, date order (0 MDY, 1 DMY, 2 YMD), 4 format bytes, then the AM and
/// PM strings (length byte + XOR-ed text).
pub fn parse_locale(b: &[u8]) -> Option<Locale> {
    use fmstore::locale_data::DateOrderByte;
    let u16c = |i: usize| char::from_u32(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]) as u32);
    let mut i = 29;
    let mut pascal = || {
        let n = *b.get(i)? as usize;
        let s = text(b.get(i + 1..i + 1 + n)?);
        i += 1 + n;
        Some(s)
    };
    let (am, pm) = (pascal()?, pascal()?);
    Some(Locale {
        language: u32::from_be_bytes(b.get(..4)?.try_into().ok()?),
        list_separator: *b.get(10)? as char,
        thousands: u16c(15)?,
        decimal: u16c(17)?,
        date_separator: u16c(19)?,
        time_separator: u16c(21)?,
        // LAY-03 v1.10 V55: 3 and 4 as 0; 5 (refused at open) and 6–255
        // (no dates, v1.11) read as 0 here.
        date_order: match DateOrderByte::decode(*b.get(24)?) {
            DateOrderByte::Order(fmlocale::DateOrder::Dmy) => DateOrder::Dmy,
            DateOrderByte::Order(fmlocale::DateOrder::Ymd) => DateOrder::Ymd,
            _ => DateOrder::Mdy,
        },
        am,
        pm,
        formats: Vec::new(),
        elements: None,
        no_dates: DateOrderByte::decode(*b.get(24)?) == DateOrderByte::NoDates,
    })
}

/// The file's locale, or English (US) when the block is missing. A
/// date-order byte 5 is refused as FileMaker refuses it, with the
/// « version 1.0 » message (LAY-03 v1.10 V55).
pub fn locale(file: &File) -> Result<Locale, Error> {
    use fmstore::locale_data::DateOrderByte;
    let mut out = None;
    let mut refused = false;
    let mut formats = Vec::new();
    file.walk_where(
        |a, _| a == 2,
        |path, c| match (int_path(path).as_deref(), c) {
            (Some([2]), Chunk::Kv { key: 13, data }) => {
                refused = data.get(24).copied().map(DateOrderByte::decode)
                    == Some(DateOrderByte::Refused);
                out = parse_locale(data);
            }
            (Some([2]), Chunk::Kv { key: 134, data }) => formats = data.to_vec(),
            _ => {}
        },
    )?;
    if refused {
        return Err(Error::Header(
            fmstore::header::HeaderError::UnsupportedVersion,
        ));
    }
    Ok(Locale {
        formats,
        ..out.unwrap_or_default()
    })
}
