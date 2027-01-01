//! Table occurrences of another file's tables (SCH-04 §2.5, SCH-05). The
//! other file is a whole [`Database`] with its own login, kept beside this
//! one's tables, never among them: a save sees this file's tables alone.
//! Its table ids are made by [`fmp12::graph::external_id`], so they never
//! meet this file's.
//!
//! What this file reads is a view ([`Database::into_external`]). Changes
//! go to the [`Origin`] beside it, the other file's own database: it
//! applies its account's privileges, its auto-enter, lookups and
//! calculations, and the view is made again from it. They stay pending
//! until [`Database::save_foreign`] writes them to that file, or
//! [`Database::revert_foreign`] drops them. Without an origin
//! ([`Database::into_external`] alone) the tables are read-only.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use fmp12::graph::{
    JoinOp, Predicate, Relationship, TableOccurrence, external_id, external_source, native_id,
};
use fmp12::schema::{DataType, Locale};
use fmp12::security;

use fmstore::styled::Styled;

use crate::access::ForFile;
use crate::import::{Options, Report, import_from};
use crate::{
    Action, DENIED_MESSAGE, Database, FIELD_DENIED, Invalid, RECORD_DENIED, Record, Rule, Table,
    split_rep_key, stored_text, typed_in,
};

/// The files of the FileMaker data sources in use, by source id, or the
/// error that keeps one closed: 100 file missing, 212 login refused…
pub type ExternalFiles = BTreeMap<u32, Result<Arc<Database>, u32>>;

/// FileMaker's error for a deletion whose related records are in a file
/// that is missing (SCH-05 §2.10, X45).
pub const TABLES_MISSING: u32 = 110;

/// 🔸 The error of a deletion that a relationship without any match
/// criterion would spread to related records (DEL-D1 R7, medium).
pub const NO_CRITERION: u32 = 103;

/// The further files a cascading delete reached (SCH-05 §2.10): this file
/// shows none of their tables, another file's relationships lead to them.
/// Each is in [`Database::external`] under a key no data source here has,
/// so its changes are written, reverted and rolled back with the others'.
#[derive(Debug, Clone, Default)]
pub struct Reached {
    files: BTreeSet<u32>,
    /// The file a data source leads to, by (file it is defined in, source);
    /// `None` when it cannot be used. A file is 0 for this one, else its
    /// key in [`Database::external`].
    routes: BTreeMap<(u32, u32), Option<u32>>,
}

/// A file for a data source of another one ([`Database::reach`]): its key,
/// and its database when it was not open yet.
pub type Further = Option<(u32, Option<Database>)>;

/// Why the records a deletion takes are not known.
pub(crate) enum Stop {
    /// The data source (file, source) was not looked for yet.
    Unopened(u32, u32),
    Missing,
    /// A relationship that deletes has no match criterion: which records
    /// are related is not known.
    NoCriterion,
}

/// The table id here of table `table` of file `file` (0: this one).
fn table_in(file: u32, table: u32) -> u32 {
    match file {
        0 => native_id(table),
        _ => external_id(file, native_id(table)),
    }
}

/// Follows the relationships that delete related records, each file by its
/// own graph (SCH-05 §2.10). What the accounts may not view is followed
/// too: their file refuses its deletion, no record is left with no parent.
// ponytail: a file whose relationships leave it is copied once per
// deletion; follow them in place if large files make that slow.
pub(crate) struct Chains<'a> {
    db: &'a Database,
    /// The files copied with the real records of those they lead to, and
    /// which of their data sources have them.
    graphs: BTreeMap<u32, Database>,
    shown: BTreeSet<(u32, u32)>,
}

impl<'a> Chains<'a> {
    pub(crate) fn new(db: &'a Database) -> Self {
        Chains {
            db,
            graphs: BTreeMap::new(),
            shown: BTreeSet::new(),
        }
    }

    fn file(&self, file: u32) -> Option<&'a Database> {
        match file {
            0 => Some(self.db),
            _ => Some(&self.db.view(file)?.1.now),
        }
    }

    /// The file data source `source` of `file` leads to.
    fn route(&self, file: u32, source: u32) -> Result<u32, Stop> {
        let to = match (file, source) {
            (_, 0) => Some(file),
            (0, _) => matches!(self.db.external.get(&source), Some(Ok(_))).then_some(source),
            _ => (*(self.db.reached.routes.get(&(file, source)))
                .ok_or(Stop::Unopened(file, source))?)
            .filter(|k| self.file(*k).is_some()),
        };
        to.ok_or(Stop::Missing)
    }

    /// `records` of `table`, then every record that goes with them, once
    /// each: (table, index, record id).
    pub(crate) fn follow(
        &mut self,
        table: u32,
        records: &[usize],
    ) -> Result<Vec<(u32, usize, u32)>, Stop> {
        let mut gone: Vec<(u32, usize, u32)> = Vec::new();
        let mut at: BTreeMap<u32, BTreeSet<usize>> = BTreeMap::new();
        let db = self.db;
        let mut add = |gone: &mut Vec<(u32, usize, u32)>, t: u32, r: usize| {
            if let Some(rec) = db.table(t).and_then(|t| t.records.get(r))
                && at.entry(t).or_default().insert(r)
            {
                gone.push((t, r, rec.id));
            }
        };
        records.iter().for_each(|&r| add(&mut gone, table, r));
        // Nothing moves until the end: indexes stay good while following.
        // The records found last are followed together, one pass over a
        // related table for all of them.
        let _file = ForFile::enter();
        let mut done = 0;
        while done < gone.len() {
            let mut last: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
            for &(t, r, _) in &gone[done..] {
                last.entry(t).or_default().push(r);
            }
            done = gone.len();
            let mut files: BTreeSet<u32> = last
                .keys()
                .map(|t| external_source(*t).unwrap_or(0))
                .collect();
            // This file's relationships hold for the other files' records it
            // shows; another file's for its own.
            files.insert(0);
            for file in files {
                let Some(own) = self.file(file) else { continue };
                for rel in &own.relationships {
                    for (a, b, delete) in [
                        (rel.left, rel.right, rel.right_cascade_delete()),
                        (rel.right, rel.left, rel.left_cascade_delete()),
                    ] {
                        let to = |id: u32| own.occurrences.iter().find(|o| o.id == id);
                        let (Some(oa), Some(ob), true) = (to(a), to(b), delete) else {
                            continue;
                        };
                        if file != 0 && oa.source() != 0 {
                            continue;
                        }
                        let Ok(at) = self.route(file, oa.source()) else {
                            continue;
                        };
                        let Some(from) = last.get(&table_in(at, oa.base_table)) else {
                            continue;
                        };
                        if rel.predicates.is_empty() {
                            return Err(Stop::NoCriterion);
                        }
                        let into = self.route(file, ob.source())?;
                        if self.unsure(rel, [(oa, at), (ob, into)]) {
                            return Err(Stop::Missing);
                        }
                        let ends = [oa.source(), ob.source()];
                        let graph = self.graph(file, own, ends);
                        for j in graph.hop(a, from, b, rel) {
                            add(&mut gone, table_in(into, ob.base_table), j);
                        }
                    }
                }
            }
        }
        Ok(gone)
    }

    /// Whether a match field of `rel`, between the occurrences `ends` (each
    /// with the file its table is in), may read a file its calculation is
    /// not given: another file's a further one, this file's one not open.
    fn unsure(&self, rel: &Relationship, ends: [(&TableOccurrence, u32); 2]) -> bool {
        let open = |s| s == 0 || matches!(self.db.external.get(&s), Some(Ok(_)));
        let all = self.db.occurrences.iter().all(|o| open(o.source()));
        ends.into_iter().any(|(o, file)| {
            let field = |p: &Predicate| match o.id == rel.left {
                true => p.left_field,
                false => p.right_field,
            };
            let keys = (rel.predicates.iter()).filter(|p| p.op != JoinOp::Cartesian);
            let mut keys = keys.map(field);
            self.file(file)
                .filter(|_| file != 0 || !all)
                .is_some_and(|db| keys.any(|f| db.reads_further(native_id(o.base_table), f)))
        })
    }

    /// `file` (`own`) with the real records of the files its data sources
    /// `ends` lead to, by the ids `own` has for them.
    fn graph(&mut self, file: u32, own: &'a Database, ends: [u32; 2]) -> Cow<'_, Database> {
        for source in ends.into_iter().filter(|s| *s != 0) {
            let Ok(to) = self.route(file, source) else {
                continue;
            };
            let whole = file == 0 && !self.db.view(source).is_some_and(|(v, o)| o.conceals(v));
            let Some(other) = self.file(to).filter(|_| !whole) else {
                continue;
            };
            if self.shown.insert((file, source)) {
                let mut other = other.clone();
                other.external.clear();
                let g = self.graphs.entry(file).or_insert_with(|| own.clone());
                let other = other.shown_to(source, &g.locale, true);
                g.external.insert(source, Ok(Arc::new(other)));
                g.joins = Default::default();
                g.recalc = Default::default();
            }
        }
        Cow::Borrowed(self.graphs.get(&file).unwrap_or(own))
    }
}

/// The other file as it is written.
#[derive(Debug, Clone)]
pub struct Origin {
    source: u32,
    /// Its database (its own table ids and formats), pending changes in.
    now: Database,
    /// `now` before the pending changes; `None` when there are none.
    before: Option<Database>,
    /// The last commit inside a script's transaction, which waits for the
    /// transaction's to be written ([`Database::settle_foreign`]).
    settled: Option<(Database, Opened)>,
    /// The records those changes edited or made, by (table, record id).
    open: Opened,
    /// How many times one was opened: the last [`Open::at`].
    opens: usize,
    /// Records of the view (table, index) given out to be typed into.
    drafts: BTreeSet<(u32, usize)>,
    /// Many records are being changed ([`Database::foreign_batch`]).
    batch: bool,
    /// How far down a cascading delete it is: written before the files that
    /// led to it.
    depth: usize,
}

type Opened = BTreeMap<(u32, u32), Open>;

#[derive(Debug, Clone, Default)]
struct Open {
    created: bool,
    /// Auto-enter applies (a new record's serials on commit).
    auto: bool,
    /// When it was last opened for editing, from 1; 0: only imported, or
    /// in [`Database::visited`] since [`Database::settle_foreign`].
    at: usize,
    /// The required serial fields its import left empty, which do not
    /// refuse it (REC-06 v1.5 §2.1b).
    unnumbered: Vec<u32>,
}

/// Values about to be set: table, record, values by key.
type Setting<'a> = (u32, usize, &'a [(u32, String)]);

/// What was typed into a record of the view.
struct Typed {
    table: u32,
    record: usize,
    /// The texts that differ, by value key.
    values: Vec<(u32, String)>,
    /// The style runs that differ, by value key.
    styles: Vec<(u32, Option<Styled>)>,
}

impl Origin {
    /// Whether records of `table` (its own id) can be changed. Not when its
    /// field options or record privileges may read a third file, which is
    /// not opened: a lookup would find nothing, a check pass or fail
    /// wrongly.
    fn writes(&self, table: u32) -> bool {
        use fmp12::valuelists::Source;
        let db = &self.now;
        let Some(t) = db.table(table) else {
            return false;
        };
        let other_list = |id: u32| {
            let l = db.value_lists.iter().find(|l| l.id == id);
            l.is_some_and(|l| matches!(l.source, Source::External { .. }))
        };
        let lists = |f: &crate::Field| f.def.validation_value_list();
        if t.fields.iter().any(|f| lists(f).is_some_and(other_list)) {
            return false;
        }
        if db.occurrences.iter().all(|o| o.source() == 0) {
            return true;
        }
        let limited = db
            .session()
            .is_some_and(|s| (0..4).any(|a| s.privileges().limit(table, a).is_some()));
        !limited
            && !t.fields.iter().any(|f| {
                f.def.lookup().is_some()
                    || f.auto_calc.is_some()
                    || f.validation_calc.is_some()
                    || lists(f).is_some()
            })
    }

    /// Whether records of `table` can be deleted: not when the privilege
    /// that decides may read a further file, which its calculation is not
    /// given.
    fn deletes(&self, table: u32) -> bool {
        let limit = |s: &security::Session| {
            let set = s.privileges();
            set.limit(table, Action::Delete as usize).is_some()
        };
        self.now.alone() || !self.now.session().is_some_and(limit)
    }

    /// Whether `view`, this file as shown, lacks some of its records or
    /// values.
    fn conceals(&self, view: &Database) -> bool {
        let no = |t: u32, f: u32| self.now.field_access(t, f) == security::NO_ACCESS;
        !view.access.hidden.is_empty()
            || (self.now.tables.iter()).any(|t| t.fields.iter().any(|f| no(t.id, f.id)))
    }

    /// [`Database::validation_message`] of the view's `table`.
    pub(crate) fn message(&self, table: u32, record: usize, field: u32) -> Option<String> {
        self.now.validation_message(native_id(table), record, field)
    }

    /// The index of record `id` of `table`, `None` once deleted.
    fn position(db: &Database, table: u32, id: u32) -> Option<usize> {
        db.table(table)?.records.iter().position(|r| r.id == id)
    }

    /// The index in `db` of every record of the tables of [`Self::open`],
    /// by table and id.
    fn positions(&self, db: &Database) -> BTreeMap<u32, HashMap<u32, usize>> {
        let tables: BTreeSet<u32> = self.open.keys().map(|k| k.0).collect();
        let rows = |t: &u32| {
            let rows = db.table(*t).map_or(&[][..], |t| &t.records);
            (
                *t,
                rows.iter().enumerate().map(|(i, r)| (r.id, i)).collect(),
            )
        };
        tables.iter().map(rows).collect()
    }

    fn id(&self, table: u32, record: usize) -> Option<u32> {
        Some(self.now.table(table)?.records.get(record)?.id)
    }

    /// Record `record` was changed or made, unless it was refused.
    fn opened(&mut self, table: u32, record: usize, open: Open) {
        if self.now.access.denied.is_none()
            && let Some(id) = self.id(table, record)
        {
            self.opens += 1;
            self.open.entry((table, id)).or_insert(open).at = self.opens;
        }
    }

    /// [`Database::visited`] once the open records are committed.
    fn visited(&self) -> BTreeMap<u32, u32> {
        let mut out = self.now.visited.clone();
        let mut open: Vec<_> = self.open.iter().filter(|(_, o)| o.at > 0).collect();
        open.sort_by_key(|(_, o)| o.at);
        out.extend(open.into_iter().map(|(k, _)| *k));
        out
    }

    fn type_of(&self, table: u32, key: u32) -> Option<DataType> {
        let f = self.now.table(table)?.field(split_rep_key(key).0)?;
        Some(f.data_type)
    }
}

/// A value of a file whose formats are `own`, in the formats `to`; a number
/// keeps its other characters (`0120`, `12 kg`).
pub(crate) fn converted(v: &str, ty: DataType, own: &Locale, to: &Locale) -> String {
    match ty {
        DataType::Text | DataType::Container => v.to_string(),
        _ if own == to => v.to_string(),
        DataType::Number => typed_for(v, ty, own, to),
        _ => stored_text(&typed_in(v, ty, own), to),
    }
}

/// How another file's records show the fields of one of its tables.
struct Outside {
    /// Its file's formats, and those of the file that shows it.
    own: Locale,
    to: Locale,
    /// The fields its account may not view.
    denied: BTreeSet<u32>,
    /// Records keep dates, times and numbers in their file's formats.
    types: BTreeMap<u32, DataType>,
}

impl Outside {
    fn new(db: &Database, t: &Table, to: &Locale) -> Outside {
        let no = |f: &&crate::Field| db.field_access(t.id, f.id) == security::NO_ACCESS;
        let typed =
            |f: &&crate::Field| !matches!(f.data_type, DataType::Text | DataType::Container);
        Outside {
            own: db.locale.clone(),
            to: to.clone(),
            denied: t.fields.iter().filter(no).map(|f| f.id).collect(),
            types: (t.fields.iter().filter(typed))
                .map(|f| (f.id, f.data_type))
                .collect(),
        }
    }

    fn shows(&self, key: u32) -> bool {
        !self.denied.contains(&split_rep_key(key).0)
    }

    fn convert(&self, key: u32, v: &mut String) {
        if self.own != self.to
            && let Some(ty) = self.types.get(&split_rep_key(key).0)
        {
            *v = converted(v, *ty, &self.own, &self.to);
        }
    }

    fn record(&self, r: &mut Record, hidden: bool) {
        // Results stay those the file keeps, not made again from what is
        // left of the record.
        if r.calc_basis
            .is_some_and(|b| b == crate::values_print(&r.values))
        {
            r.calc_basis = Some(crate::stored::FROM_FILE);
        }
        if hidden {
            r.values.clear();
        }
        r.values.retain(|k, _| self.shows(*k));
        r.styles.retain(|k, _| r.values.contains_key(k));
        r.calc_styles.retain(|k, _| r.values.contains_key(k));
        r.values.iter_mut().for_each(|(k, v)| self.convert(*k, v));
    }
}

/// [`converted`] for a value typed here: a number keeps its other
/// characters (`12 kg`).
pub(crate) fn typed_for(v: &str, ty: DataType, here: &Locale, own: &Locale) -> String {
    if ty != DataType::Number {
        return converted(v, ty, here, own);
    }
    with_decimal(v, here.decimal, own.decimal)
}

/// The number text `typed` on a computer whose formats are not known, read
/// with the decimal separator `active`: a point and a comma are both decimal
/// ones there, and the text comes back with none but the decimal one, so
/// that what shows is what was read. `1.5` and `1,5` are one and a half;
/// with both, the last one is the decimal one; one that comes twice groups,
/// and so does one alone, not `active`, before three digits (`1.234`).
/// BaseCraft's choice.
pub(crate) fn number_anywhere(typed: &str, active: char) -> String {
    let cs: Vec<char> = typed.chars().collect();
    let digit = |i: usize| cs.get(i).is_some_and(char::is_ascii_digit);
    let at = |sep: char| -> Vec<usize> {
        (0..cs.len())
            .filter(|&i| cs[i] == sep && digit(i + 1))
            .collect()
    };
    // `1.234`, `-12.345 €`: a whole group of three after one to three.
    let groups = |i: usize| {
        let head: Vec<&char> = cs[..i].iter().skip_while(|c| !c.is_ascii_digit()).collect();
        (1..=3).contains(&head.len())
            && *head[0] != '0'
            && head.iter().all(|c| c.is_ascii_digit())
            && digit(i + 2)
            && digit(i + 3)
            && !digit(i + 4)
    };
    let decimal = match (at('.').as_slice(), at(',').as_slice()) {
        ([.., p], [.., c]) => Some(*p.max(c)),
        ([one], []) | ([], [one]) if cs[*one] == active || !groups(*one) => Some(*one),
        _ => None,
    };
    let kept = |(i, c): (usize, &char)| match c {
        _ if Some(i) == decimal => Some(active),
        '.' | ',' => None,
        c => Some(*c),
    };
    cs.iter().enumerate().filter_map(kept).collect()
}

/// [`number_anywhere`] for each number of a find criterion (`>1,5`,
/// `1.5...3`).
pub(crate) fn criterion_anywhere(typed: &str, active: char) -> String {
    let part = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',');
    let mut out = String::new();
    let mut rest = typed;
    while !rest.is_empty() {
        // An operator, `..` and `...` included; then a number.
        let other = rest.find(|c| part(c) && c != '.').unwrap_or(rest.len());
        let point = rest[..other].ends_with('.') && !rest[..other].ends_with("..");
        let (op, from) = rest.split_at(other - usize::from(point));
        out.push_str(op);
        let end = from.find(|c| !part(c)).unwrap_or(from.len());
        let end = from.find("..").map_or(end, |r| r.min(end));
        let (number, after) = from.split_at(end);
        out.push_str(&number_anywhere(number, active));
        rest = after;
    }
    out
}

/// The number text `v` with the decimal separator `to` in place of `from`:
/// what `to` stood for in it (a thousands separator, nothing) goes, it would
/// be read as the decimal one.
pub(crate) fn with_decimal(v: &str, from: char, to: char) -> String {
    if from == to {
        return v.to_string();
    }
    v.chars()
        .filter(|c| *c != to)
        .map(|c| if c == from { to } else { c })
        .collect()
}

impl Database {
    /// [`Database::into_external`], its records open to changes.
    // ponytail: the other file is held twice (its database and the view);
    // keep only the records apart if large files make memory short.
    pub fn into_writable_external(self, source: u32, locale: &Locale) -> Database {
        let origin = Origin {
            source,
            now: self.clone(),
            before: None,
            settled: None,
            open: BTreeMap::new(),
            opens: 0,
            drafts: BTreeSet::new(),
            batch: false,
            depth: 0,
        };
        let mut view = self.into_external(source, locale);
        view.origin = Some(Box::new(origin));
        view
    }

    /// The view made again from its origin.
    // ponytail: the whole file each time, as each commit saves it whole;
    // only the changed records if large files make edits slow.
    fn show(&mut self, o: Box<Origin>) {
        let locale = self.locale.clone();
        *self = o.now.clone().into_external(o.source, &locale);
        self.origin = Some(o);
    }

    /// [`Self::show`] when only the values of record `record` of the
    /// file's own `table` may have changed.
    fn show_record(&mut self, o: Box<Origin>, table: u32, record: usize) {
        let now = &o.now;
        // What may be viewed of the others can depend on it.
        let limited = now.tables.iter().any(|t| now.limits_view(t.id));
        let Some((t, rec)) = (now.table(table).filter(|_| !limited || o.batch))
            .and_then(|t| Some((t, t.records.get(record)?)))
        else {
            return self.show(o);
        };
        let mut rec = rec.clone();
        let id = external_id(o.source, table);
        if limited {
            match now.can(Action::View, table, Some(record)) {
                true => self.access.hidden.remove(&(id, record)),
                false => self.access.hidden.insert((id, record)),
            };
        }
        let hidden = self.access.hidden.contains(&(id, record));
        Outside::new(now, t, &self.locale).record(&mut rec, hidden);
        let shown = self.tables.iter_mut().find(|t| t.id == id);
        if let Some(r) = shown.and_then(|t| t.records.get_mut(record)) {
            *r = rec;
        }
        self.origin = Some(o);
    }

    /// Around the changes of many records of `table`, another file's, one
    /// after the other: what an account with a limited view sees of the
    /// records not changed is worked out again at the end (`on` false),
    /// not after each one.
    pub fn foreign_batch(&mut self, table: u32, on: bool) {
        let view = external_source(table).and_then(|s| self.foreign_mut(s));
        let Some((view, mut o)) = view.and_then(|v| v.origin.take().map(|o| (v, o))) else {
            return;
        };
        o.batch = on;
        if !on && o.before.is_some() && o.now.tables.iter().any(|t| o.now.limits_view(t.id)) {
            view.show(o);
        } else {
            view.origin = Some(o);
        }
    }

    fn foreign_mut(&mut self, source: u32) -> Option<&mut Database> {
        let view = self.external.get_mut(&source)?.as_mut().ok()?;
        Some(Arc::make_mut(view))
    }

    /// The origin of `table`, another file's, when its records can be
    /// changed.
    pub(crate) fn origin_of(&self, table: u32) -> Option<&Origin> {
        let o = self.any_origin(table)?;
        o.writes(native_id(table)).then_some(o)
    }

    fn any_origin(&self, table: u32) -> Option<&Origin> {
        external_source(table)?;
        self.foreign(table).unwrap_or(self).origin.as_deref()
    }

    pub(crate) fn origin_can(&self, action: Action, table: u32, record: Option<usize>) -> bool {
        let t = native_id(table);
        let o = match action {
            Action::Delete => self.any_origin(table).filter(|o| o.deletes(t)),
            _ => self.origin_of(table),
        };
        o.is_some_and(|o| o.now.can(action, t, record))
    }

    /// The access of a field that can be changed; `None` where it is only
    /// read: globals too.
    // ponytail: setting a global opens no record, so neither a commit nor
    // Revert Record would settle one here; they need a rule of their own.
    pub(crate) fn origin_access(&self, table: u32, field: u32) -> Option<u8> {
        let (o, t) = (self.origin_of(table)?, native_id(table));
        let f = o.now.table(t)?.field(field)?;
        (!f.def.global()).then(|| o.now.field_access(t, field))
    }

    /// Runs `f` on the origin of `table` (given its own id), after what was
    /// typed into the view, then shows the result.
    fn change<T>(&mut self, table: u32, f: impl FnOnce(&mut Origin, u32) -> T) -> Option<T> {
        self.change_in(table, None, f)
    }

    /// [`Self::change`]; `one`: only this record's values.
    fn change_in<T>(
        &mut self,
        table: u32,
        one: Option<usize>,
        f: impl FnOnce(&mut Origin, u32) -> T,
    ) -> Option<T> {
        let source = external_source(table)?;
        self.absorb(source, None);
        let view = self.foreign_mut(source)?;
        let mut o = view.origin.take()?;
        let first = o.before.is_none();
        if first {
            o.before = Some(o.now.clone());
        }
        o.now.access.denied = None;
        let out = f(&mut o, native_id(table));
        let denied = o.now.access.denied.take();
        // A refusal changed nothing.
        if first && denied.is_some() {
            o.before = None;
        }
        match one {
            Some(r) => view.show_record(o, native_id(table), r),
            None => view.show(o),
        }
        if denied.is_some() {
            self.access.denied = denied;
        }
        Some(out)
    }

    /// [`Database::set_values_with`] on another file's table.
    pub(crate) fn set_foreign(
        &mut self,
        table: u32,
        record: usize,
        values: &[(u32, String)],
        auto: bool,
    ) {
        if let Some(source) = external_source(table) {
            self.absorb(source, Some((table, record, values)));
        }
        let here = self.locale.clone();
        self.change_in(table, Some(record), |o, t| {
            let own: Vec<(u32, String)> = values
                .iter()
                .filter_map(|(k, v)| {
                    let ty = o.type_of(t, *k)?;
                    Some((*k, typed_for(v, ty, &here, &o.now.locale)))
                })
                .collect();
            o.now.set_values_with(t, record, &own, auto);
            let open = Open {
                auto,
                ..Default::default()
            };
            o.opened(t, record, open);
        });
    }

    /// [`Database::store_value`] in another file's table. A file no record
    /// refers to is not saved, so nothing is pending yet.
    pub(crate) fn store_foreign(&mut self, table: u32, field: u32, v: &calc::Value) -> String {
        let source = external_source(table).unwrap_or(0);
        let Some(view) = self.foreign_mut(source) else {
            return String::new();
        };
        let Some(mut o) = view.origin.take() else {
            return String::new();
        };
        let t = native_id(table);
        let text = o.now.store_value(t, field, v);
        let shown = view.tables.iter_mut().find(|x| x.id == table);
        if let (Some(shown), Some(now)) = (shown, o.now.table(t)) {
            shown.containers.clone_from(&now.containers);
        }
        view.origin = Some(o);
        text
    }

    /// [`Database::store_styles`] on another file's table, after the value
    /// was set: nothing when that was refused, or the field is not to be
    /// changed. (Not the record's own privilege: the value just set may
    /// have closed it.)
    pub(crate) fn foreign_styles(&mut self, table: u32, record: usize, key: u32, v: &calc::Value) {
        let field = split_rep_key(key).0;
        if self.access.denied.is_some() || self.field_access(table, field) != security::MODIFIABLE {
            return;
        }
        self.change(table, |o, t| o.now.store_styles(t, record, key, v));
    }

    /// [`Database::new_record_with`], or the duplicate of record `of`, in
    /// another file's table.
    pub(crate) fn new_foreign(
        &mut self,
        table: u32,
        of: Option<usize>,
        auto: bool,
    ) -> Option<usize> {
        self.change(table, |o, t| {
            let r = match of {
                Some(r) => o.now.duplicate_record(t, r),
                None => o.now.new_record_with(t, auto),
            }?;
            let open = Open {
                created: true,
                auto,
                ..Default::default()
            };
            o.opened(t, r, open);
            Some(r)
        })?
    }

    /// [`Database::visit`] in another file's table: nothing is pending.
    pub(crate) fn visit_foreign(&mut self, table: u32, record: usize) {
        let view = external_source(table).and_then(|s| self.foreign_mut(s));
        if let Some(o) = view.and_then(|v| v.origin.as_mut()) {
            o.now.visit(native_id(table), record);
        }
    }

    /// Whether record `record` of another file's table was made since that
    /// file was last saved.
    pub fn is_new_foreign(&self, table: u32, record: usize) -> bool {
        let t = native_id(table);
        self.origin_of(table).is_some_and(|o| {
            o.id(t, record)
                .and_then(|id| o.open.get(&(t, id)))
                .is_some_and(|x| x.created)
        })
    }

    /// Drops record `record` of another file's table, just made.
    pub(crate) fn drop_new_foreign(&mut self, table: u32, record: usize) {
        if !self.is_new_foreign(table, record) {
            return;
        }
        self.change(table, |o, t| {
            let Some(id) = o.id(t, record) else { return };
            o.open.remove(&(t, id));
            if let Some(x) = o.now.tables.iter_mut().find(|x| x.id == t) {
                x.records.remove(record);
            }
        });
    }

    /// Whether no occurrence shows another file's table.
    pub(crate) fn alone(&self) -> bool {
        self.occurrences.iter().all(|o| o.source() == 0)
    }

    /// Whether nothing can refuse a deletion: full access, no other file,
    /// and no relationship that deletes without a match criterion.
    pub(crate) fn deletes_freely(&self) -> bool {
        let deletes = |r: &Relationship| r.left_cascade_delete() || r.right_cascade_delete();
        self.full_access()
            && self.alone()
            && !(self.relationships.iter()).any(|r| r.predicates.is_empty() && deletes(r))
    }

    /// Whether a relationship deletes records of another file's table.
    pub fn deletes_further(&self) -> bool {
        let other = |id: u32| (self.occurrences.iter()).any(|o| o.id == id && o.source() != 0);
        self.relationships.iter().any(|r| {
            r.right_cascade_delete() && other(r.right) || r.left_cascade_delete() && other(r.left)
        })
    }

    /// Before a deletion of `records` of `table`: `open` is asked for each
    /// further file its cascades lead to (SCH-05 §2.10), given the file
    /// that has the data source, the source, and the key the file takes if
    /// it was not open. It answers with the key of the file (0: this one).
    /// Nothing is deleted.
    pub fn reach(
        &mut self,
        table: u32,
        records: &[usize],
        open: &mut dyn FnMut(u32, u32, u32) -> Further,
    ) {
        if self.alone() {
            return;
        }
        for s in self.pending_sources() {
            self.absorb(s, None);
        }
        let can = |r: &usize| self.can(Action::Delete, table, Some(*r));
        let records: Vec<usize> = records.iter().copied().filter(can).collect();
        while let Err(Stop::Unopened(file, source)) = Chains::new(self).follow(table, &records) {
            let taken = |k: &u32| {
                self.external.contains_key(k) || self.occurrences.iter().any(|o| o.source() == *k)
            };
            let key = (1..=0x7FFF).rev().find(|k| !taken(k));
            let to = key.and_then(|key| open(file, source, key));
            let to = to.map(|(key, db)| {
                if let Some(db) = db {
                    let view = db.into_writable_external(key, &self.locale);
                    self.external.insert(key, Ok(Arc::new(view)));
                    self.reached.files.insert(key);
                }
                key
            });
            self.reached.routes.insert((file, source), to);
        }
    }

    /// Lets the files of [`Self::reach`] with nothing pending go, so that
    /// the next deletion opens them again as they are by then: their keys.
    pub fn forget_reached(&mut self) -> Vec<u32> {
        if self.reached.files.is_empty() && self.reached.routes.is_empty() {
            return Vec::new();
        }
        let pending = self.pending_sources();
        let Reached { files, routes } = &mut self.reached;
        let gone: Vec<u32> = files.extract_if(.., |k| !pending.contains(k)).collect();
        routes.retain(|_, to| to.is_some_and(|k| files.contains(&k)));
        for k in &gone {
            self.external.remove(k);
        }
        gone
    }

    /// Every record deleting `records` of `table` takes, as (table, index,
    /// record id), whoever may delete them; `None` when a file is missing.
    pub fn chain(&self, table: u32, records: &[usize]) -> Option<Vec<(u32, usize, u32)>> {
        Chains::new(self).follow(table, records).ok()
    }

    /// The error of a deletion of `records` that are not all
    /// [`Self::deletable`]: [`TABLES_MISSING`] when a file their cascades
    /// lead to is, [`NO_CRITERION`].
    pub fn delete_error(&self, table: u32, records: &[usize]) -> u32 {
        let can = |r: &usize| self.can(Action::Delete, table, Some(*r));
        if !records.iter().all(can) {
            return RECORD_DENIED;
        }
        match Chains::new(self).follow(table, records) {
            Ok(_) => RECORD_DENIED,
            Err(Stop::NoCriterion) => NO_CRITERION,
            Err(_) => TABLES_MISSING,
        }
    }

    /// [`Database::relookup`] in another file's table.
    pub(crate) fn relookup_foreign(&mut self, table: u32, records: &[usize], field: u32) {
        let can = |r: &usize| self.can(Action::Edit, table, Some(*r));
        let may: Vec<usize> = records.iter().copied().filter(can).collect();
        let mut denied = may.len() < records.len();
        self.change_some(table, |o, t| {
            let mut any = false;
            for r in may {
                let values = |o: &Origin| Some(o.now.table(t)?.records.get(r)?.values.clone());
                let was = values(o);
                o.now.relookup(t, &[r], field);
                denied |= o.now.access.denied.take().is_some();
                if values(o) != was {
                    any = true;
                    let open = Open {
                        auto: true,
                        ..Default::default()
                    };
                    o.opened(t, r, open);
                }
            }
            ((), any)
        });
        if denied {
            self.access.denied = Some(RECORD_DENIED);
        }
    }

    /// [`Database::set_next_serial`] in another file's table.
    pub(crate) fn change_serial_foreign(&mut self, table: u32, field: u32, next: String) {
        self.change(table, |o, t| o.now.set_next_serial(t, field, next));
    }

    /// [`Self::change`] by an `f` that tells whether it changed anything:
    /// if not, nothing is pending.
    fn change_some<T>(
        &mut self,
        table: u32,
        f: impl FnOnce(&mut Origin, u32) -> (T, bool),
    ) -> Option<T> {
        let was = self.external.clone();
        let (out, any) = self.change(table, f)?;
        if !any {
            self.external = was;
        }
        Some(out)
    }

    /// [`crate::import::import`] into another file's table: the source's
    /// values are read in this file's formats. Refused, nothing changes.
    pub(crate) fn import_foreign(
        &mut self,
        table: u32,
        found: &[usize],
        rows: Vec<Vec<String>>,
        opts: &Options,
    ) -> Result<Report, String> {
        if self.origin_of(table).is_none() || self.through() != security::MODIFIABLE {
            self.access.denied = Some(RECORD_DENIED);
            return Err(DENIED_MESSAGE.into());
        }
        let here = self.locale.clone();
        let mut denied = None;
        let out = self.change_some(table, |o, t| {
            let out = import_from(&mut o.now, t, found, rows, opts, Some(&here));
            denied = o.now.access.denied.take();
            let mut any = false;
            if let Ok(rep) = &out {
                any = !(rep.added.is_empty() && rep.updated.is_empty());
                for (ids, created) in [(&rep.added, true), (&rep.updated, false)] {
                    for id in ids {
                        // The import gave the new records their serials on
                        // commit already.
                        let own = rep.unnumbered.iter().filter(|x| x.0 == *id);
                        let open = Open {
                            created,
                            unnumbered: own.map(|x| x.1).collect(),
                            ..Default::default()
                        };
                        o.open.entry((t, *id)).or_insert(open);
                    }
                }
            }
            (out, any)
        });
        if denied.is_some() {
            self.access.denied = denied;
        }
        out.unwrap_or_else(|| Err(DENIED_MESSAGE.into()))
    }

    /// Deletes the records of other files among `doomed`
    /// ([`Database::doomed_records`], which followed every cascade):
    /// pending there. Those gone, as (table, record id); `None` when a file
    /// refuses one, and then none goes.
    pub fn delete_doomed_foreign(
        &mut self,
        doomed: &[(u32, usize, u32)],
    ) -> Option<Vec<(u32, u32)>> {
        // By table, how far down it is and the records.
        let mut ids: BTreeMap<u32, (usize, BTreeSet<u32>)> = BTreeMap::new();
        for (i, (t, _, id)) in doomed.iter().enumerate() {
            if external_source(*t).is_some() {
                ids.entry(*t)
                    .or_insert_with(|| (i + 1, BTreeSet::new()))
                    .1
                    .insert(*id);
            }
        }
        if ids.is_empty() {
            return Some(Vec::new());
        }
        let (was, denied) = (self.external.clone(), self.access.denied.take());
        for (table, (depth, ids)) in ids {
            let del = self.change(table, |o, t| {
                let rows = o.now.table(t).map_or(&[][..], |t| &t.records);
                let at = rows.iter().enumerate().filter(|(_, r)| ids.contains(&r.id));
                let at: Vec<usize> = at.map(|(i, _)| i).collect();
                if !(at.iter()).all(|&r| o.now.can(Action::Delete, t, Some(r))) {
                    o.now.access.denied = Some(RECORD_DENIED);
                    return;
                }
                o.now.remove_records(t, &at, false);
                o.depth = o.depth.max(depth);
            });
            if del.is_none() {
                self.access.denied = Some(RECORD_DENIED);
            }
            if self.access.denied.is_some() {
                self.external = was;
                return None;
            }
        }
        self.access.denied = denied;
        let gone = doomed.iter().filter(|d| external_source(d.0).is_some());
        Some(gone.map(|&(t, _, id)| (t, id)).collect())
    }

    /// The records other files have on disk that are open here, changed or
    /// deleted and not saved: (table, record id).
    pub fn open_foreign(&self) -> Vec<(u32, u32)> {
        let mut out = BTreeSet::new();
        for (&s, (_, o)) in (self.external.keys()).filter_map(|s| Some((s, self.view(*s)?))) {
            let made = |t: u32, id: u32| o.open.get(&(t, id)).is_some_and(|x| x.created);
            let mut add = |t: u32, id: u32| {
                if !made(t, id) {
                    out.insert((external_id(s, t), id));
                }
            };
            for &(t, id) in o.open.keys() {
                add(t, id);
            }
            for x in self.typed_foreign(s) {
                let t = native_id(x.table);
                if let Some(id) = o.id(t, x.record) {
                    add(t, id);
                }
            }
            for was in o.before.iter().flat_map(|b| &b.tables) {
                let now = o.now.table(was.id).map_or(&[][..], |t| &t.records);
                let new = now.iter().filter(|r| made(was.id, r.id)).count();
                if now.len() - new < was.records.len() {
                    let now: BTreeSet<u32> = now.iter().map(|r| r.id).collect();
                    let gone = was.records.iter().filter(|r| !now.contains(&r.id));
                    gone.for_each(|r| add(was.id, r.id));
                }
            }
        }
        out.into_iter().collect()
    }

    /// Drops the pending changes of record `id` of another file's `table`,
    /// what was typed included; the others stay pending.
    pub fn revert_foreign_record(&mut self, table: u32, id: u32) {
        self.forget_foreign_typed();
        let Some(source) = external_source(table) else {
            return;
        };
        self.absorb(source, None);
        let Some(view) = self.foreign_mut(source) else {
            return;
        };
        let Some(mut o) = view.origin.take() else {
            return;
        };
        let t = native_id(table);
        let was = o.before.as_ref().and_then(|b| {
            let r = Origin::position(b, t, id)?;
            b.table(t)?.records.get(r).cloned()
        });
        let at = Origin::position(&o.now, t, id);
        if let (Some(was), Some(r)) = (was, at)
            && let Some(x) = o.now.tables.iter_mut().find(|x| x.id == t)
        {
            x.records[r] = was;
            o.open.remove(&(t, id));
        }
        let rows = |db: &Database| -> usize { db.tables.iter().map(|t| t.records.len()).sum() };
        if o.open.is_empty() && o.before.as_ref().is_some_and(|b| rows(b) == rows(&o.now)) {
            (o.before, o.settled) = (None, None);
        }
        view.show(o);
    }

    /// The table whose texts are typed into in place, for record `record`:
    /// this file's, or the view of another file's when its records can be
    /// changed (what is typed goes there at the next change or commit).
    pub fn table_mut(&mut self, table: u32, record: usize) -> Option<&mut Table> {
        let Some(source) = external_source(table) else {
            return self.tables.iter_mut().find(|t| t.id == table);
        };
        self.origin_of(table)?;
        let view = self.foreign_mut(source)?;
        view.origin.as_mut()?.drafts.insert((table, record));
        view.tables.iter_mut().find(|t| t.id == table)
    }

    /// The view of data source `source`'s file with its origin.
    fn view(&self, source: u32) -> Option<(&Database, &Origin)> {
        let view = self.external.get(&source)?.as_deref().ok()?;
        Some((view, view.origin.as_deref()?))
    }

    /// What was typed into the view of `source` and is not in its origin.
    fn typed_foreign(&self, source: u32) -> Vec<Typed> {
        let Some((view, o)) = self.view(source) else {
            return Vec::new();
        };
        let typed = |&(table, record): &(u32, usize)| {
            if view.access.hidden.contains(&(table, record)) {
                return None;
            }
            let t = native_id(table);
            let own = o.now.table(t)?.records.get(record)?;
            let rec = view.table(table)?.records.get(record)?;
            let seen = |k: &u32| o.now.field_access(t, split_rep_key(*k).0) != security::NO_ACCESS;
            let was: BTreeMap<u32, String> = own
                .values
                .iter()
                .filter(|(k, _)| seen(k))
                .filter_map(|(k, v)| {
                    let ty = o.type_of(t, *k)?;
                    Some((*k, converted(v, ty, &o.now.locale, &view.locale)))
                })
                .collect();
            let styles: BTreeMap<u32, Option<Styled>> = rec
                .styles
                .keys()
                .chain(own.styles.keys())
                .filter(|k| seen(k) && rec.styles.get(k) != own.styles.get(k))
                .map(|k| (*k, rec.styles.get(k).cloned()))
                .collect();
            let mut keys = crate::stored::changed_keys(&was, &rec.values);
            keys.extend(styles.keys());
            keys.sort_unstable();
            keys.dedup();
            let text = |k: u32| (k, rec.values.get(&k).cloned().unwrap_or_default());
            (!keys.is_empty()).then(|| Typed {
                table,
                record,
                values: keys.into_iter().map(text).collect(),
                styles: styles.into_iter().collect(),
            })
        };
        o.drafts.iter().filter_map(typed).collect()
    }

    /// What was typed into the view goes to the origin, as data entry
    /// does, except the `values` about to be set in record `(table, record)`.
    fn absorb(&mut self, source: u32, but: Option<Setting>) {
        if self.view(source).is_none_or(|(_, o)| o.drafts.is_empty()) {
            return;
        }
        let typed = self.typed_foreign(source);
        if let Some(o) = self.foreign_mut(source).and_then(|v| v.origin.as_mut()) {
            o.drafts.clear();
        }
        for mut x in typed {
            let (t, r) = (x.table, x.record);
            if let Some((_, _, set)) = but.filter(|b| (b.0, b.1) == (t, r)) {
                x.values.retain(|(k, _)| !set.iter().any(|(s, _)| s == k));
            }
            if x.values.is_empty() {
                continue;
            }
            let keys: Vec<u32> = x.values.iter().map(|(k, _)| *k).collect();
            if self.refuse_edit(t, r, &keys) {
                continue;
            }
            self.set_foreign(t, r, &x.values, true);
            if x.styles.is_empty() {
                continue;
            }
            self.change(t, |o, t| {
                for (k, s) in x.styles {
                    o.now.set_styled(t, r, k, s);
                }
            });
        }
    }

    /// The data sources whose file has changes not saved.
    pub fn pending_sources(&self) -> Vec<u32> {
        let changed = |s: &u32| {
            self.view(*s)
                .is_some_and(|(_, o)| o.before.is_some() || !self.typed_foreign(*s).is_empty())
        };
        self.external.keys().copied().filter(changed).collect()
    }

    /// Whether records of other files have changes not saved.
    pub fn foreign_pending(&self) -> bool {
        !self.pending_sources().is_empty()
    }

    /// The fields of the pending records of other files that fail their
    /// file's validation: [`Database::validate`] after data entry
    /// (`entry`), else [`Database::validate_script`].
    pub fn validate_foreign(&mut self, entry: bool) -> Vec<(u32, usize, Invalid)> {
        let mut out = Vec::new();
        for s in self.pending_sources() {
            self.absorb(s, None);
            let Some((_, o)) = self.view(s) else {
                continue;
            };
            let at = o.positions(&o.now);
            // Read once when there are several records to check.
            let known = |t: &u32| {
                let _file = ForFile::enter();
                let several = o.open.keys().filter(|k| k.0 == *t).nth(1).is_some();
                (*t, several.then(|| o.now.known(*t)))
            };
            let known: BTreeMap<u32, _> = at.keys().map(known).collect();
            // A copy to try new records' serials on commit in, all of them
            // together, in the order [`Self::save_foreign`] gives them.
            let row = |t: &u32, id: &u32| at.get(t).and_then(|at| at.get(id)).copied();
            let serial = |f: &crate::Field| f.def.store_options().serial_on_commit();
            let numbered = |t: u32| o.now.table(t).is_some_and(|t| t.fields.iter().any(serial));
            let new = |t: u32, x: &Open| x.created && x.auto && numbered(t);
            let all = o.open.iter().filter(|((t, _), x)| new(*t, x));
            let all: Vec<_> = all
                .filter_map(|((t, id), _)| Some((*t, row(t, id)?, true)))
                .collect();
            let mut trial = (!all.is_empty()).then(|| o.now.clone());
            let tried = trial.as_mut().map(|d| d.validate_commits(&all, entry));
            let tried = tried.unwrap_or_default();
            for ((t, id), open) in &o.open {
                let Some(r) = row(t, id) else {
                    continue;
                };
                let known = known.get(t).and_then(Option::as_ref);
                let mut errs = match new(*t, open) {
                    true => {
                        let own = tried.iter().filter(|e| (e.0, e.1) == (*t, r));
                        own.map(|e| e.2).collect()
                    }
                    false => o.now.validate_with(*t, r, entry, known),
                };
                errs.retain(|e| e.rule != Rule::NotEmpty || !open.unnumbered.contains(&e.field));
                out.extend(errs.into_iter().map(|e| (external_id(s, *t), r, e)));
            }
            // A number refused is used up here too.
            let Some(trial) = trial else { continue };
            if let Some(o) = self.foreign_mut(s).and_then(|v| v.origin.as_mut()) {
                for (t, tried) in o.now.tables.iter_mut().zip(&trial.tables) {
                    t.restore_serials(tried.next_serials(), &[]);
                }
            }
        }
        out
    }

    /// Commits the pending changes of the other files: their records'
    /// serials on commit and modification counts, then `save` writes each
    /// file (its data source, its database), those furthest down a
    /// cascading delete first: were BaseCraft to stop in between, the same
    /// deletion made again finds what is left. When `save` refuses one, all
    /// stay pending: it is to put back those it wrote.
    pub fn save_foreign<E>(
        &mut self,
        mut save: impl FnMut(u32, &Database) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut sources = self.pending_sources();
        let depth = |s: &u32| self.view(*s).map_or(0, |(_, o)| o.depth);
        sources.sort_by_key(|s| std::cmp::Reverse(depth(s)));
        let was = (sources.len() > 1).then(|| self.external.clone());
        for s in sources {
            self.absorb(s, None);
            let Some(view) = self.foreign_mut(s) else {
                continue;
            };
            // Privileges may have refused all that was typed.
            let Some(mut o) = view.origin.take_if(|o| o.before.is_some()) else {
                continue;
            };
            let mut next = o.now.clone();
            let at = o.positions(&next);
            for ((t, id), open) in &o.open {
                match at.get(t).and_then(|at| at.get(id)).copied() {
                    Some(r) if !open.created => next.commit_record(*t, r),
                    Some(r) if open.auto => next.assign_serials(*t, r, crate::When::Commit),
                    _ => {}
                }
            }
            next.visited = o.visited();
            if let Err(e) = save(s, &next) {
                view.origin = Some(o);
                if let Some(was) = was {
                    self.external = was;
                }
                return Err(e);
            }
            next.containers_placed();
            o.now = next;
            o.before = None;
            o.settled = None;
            o.open.clear();
            o.depth = 0;
            view.show(o);
        }
        self.forget_foreign_typed();
        Ok(())
    }

    /// [`Database::delete_unused_container_files`] of the other file
    /// `source`, in folder `dir`, just written as `saved`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn delete_unused_foreign_files(
        &mut self,
        source: u32,
        saved: &fmp12::File,
        dir: &std::path::Path,
    ) -> Result<(), fmp12::Error> {
        let Some(view) = self.foreign_mut(source) else {
            return Ok(());
        };
        let Some(mut o) = view.origin.take() else {
            return Ok(());
        };
        let done = match o.before.is_none() {
            true => o.now.delete_unused_container_files(saved, dir),
            false => Ok(false),
        };
        match done {
            Ok(true) => view.show(o),
            _ => view.origin = Some(o),
        }
        done.map(|_| ())
    }

    /// The pending changes are committed inside a script's transaction:
    /// [`Database::undo_foreign`] goes back to here, while
    /// [`Database::revert_foreign`] drops them all.
    pub fn settle_foreign(&mut self) {
        for s in self.pending_sources() {
            self.absorb(s, None);
            if let Some(o) = self.foreign_mut(s).and_then(|v| v.origin.as_mut()) {
                o.now.visited = o.visited();
                // One only opened next comes after them.
                o.open.values_mut().for_each(|x| x.at = 0);
                o.settled = o.before.is_some().then(|| (o.now.clone(), o.open.clone()));
            }
        }
    }

    /// Drops the pending changes of the other files, what was typed
    /// included. Serial numbers and record ids taken stay taken (REC-06
    /// §2.1), as in this file.
    pub fn revert_foreign(&mut self) {
        self.rewind(true);
    }

    /// [`Database::revert_foreign`], up to the last
    /// [`Database::settle_foreign`].
    pub fn undo_foreign(&mut self) {
        self.rewind(false);
    }

    fn rewind(&mut self, all: bool) {
        self.forget_foreign_typed();
        for s in self.pending_sources() {
            let Some(view) = self.foreign_mut(s) else {
                continue;
            };
            let Some(mut o) = view.origin.take() else {
                continue;
            };
            if all {
                o.settled = None;
            }
            let was = match &o.settled {
                Some(settled) => Some(settled.clone()),
                None => o.before.take().map(|b| (b, Opened::new())),
            };
            if let Some((mut was, open)) = was {
                for (t, n) in was.tables.iter_mut().zip(&o.now.tables) {
                    t.next_record_id = n.next_record_id;
                    for (f, g) in t.fields.iter_mut().zip(&n.fields) {
                        f.def.serial_next.clone_from(&g.def.serial_next);
                    }
                }
                (o.now, o.open) = (was, open);
            }
            o.drafts.clear();
            view.show(o);
        }
    }

    /// The database of data source `source` as `file`, its new state on
    /// disk, has it: for the same account, with its privileges as they are
    /// now. [`fmp12::Error::LoginRequired`] when the account is gone.
    pub fn reload_foreign(
        &self,
        source: u32,
        file: &fmp12::File,
    ) -> Result<Database, fmp12::Error> {
        match self.external.get(&source).and_then(|v| v.as_ref().ok()) {
            Some(view) => view.read_again(file),
            None => Database::load(file),
        }
    }

    /// This database as the file of data source `source` of a file whose
    /// formats are `locale`: its tables take that file's ids for them, and
    /// what the account logged in may not view is dropped.
    // ponytail: its own data sources are not followed (their occurrences
    // have no table), so two files that refer to each other cannot loop.
    pub fn into_external(self, source: u32, locale: &Locale) -> Database {
        self.shown_to(source, locale, false)
    }

    /// [`Self::into_external`]; `all`: with what the account may not view.
    fn shown_to(mut self, source: u32, locale: &Locale, all: bool) -> Database {
        let hidden: BTreeSet<(u32, usize)> = self
            .tables
            .iter()
            .filter(|_| !all)
            .flat_map(|t| (0..t.records.len()).map(|r| (t.id, r)))
            .filter(|(t, r)| !self.can(Action::View, *t, Some(*r)))
            .collect();
        let mut shown: Vec<Outside> = (self.tables.iter())
            .map(|t| Outside::new(&self, t, locale))
            .collect();
        if all {
            shown.iter_mut().for_each(|x| x.denied.clear());
        }
        for (t, shown) in self.tables.iter_mut().zip(shown) {
            let id = t.id;
            for (i, r) in t.records.iter_mut().enumerate() {
                shown.record(r, hidden.contains(&(id, i)));
            }
            t.globals.retain(|k, _| shown.shows(*k));
            t.global_styles.retain(|k, _| t.globals.contains_key(k));
            let kept = |k: &u32, _: &mut _| t.globals.contains_key(k);
            t.global_calc_styles.retain(kept);
            t.globals.iter_mut().for_each(|(k, v)| shown.convert(*k, v));
            t.id = external_id(source, id);
        }
        for o in self.occurrences.iter_mut() {
            o.base_table = match o.source() {
                0 => external_id(source, o.base_table),
                _ => 0,
            };
        }
        self.access.hidden = hidden
            .into_iter()
            .map(|(t, r)| (external_id(source, t), r))
            .collect();
        self.locale = locale.clone();
        self
    }

    /// The other file holding `table`, when it is not this file's.
    pub fn foreign(&self, table: u32) -> Option<&Database> {
        self.external.get(&external_source(table)?)?.as_deref().ok()
    }

    /// Why occurrence `to` cannot be changed, when its table is in another
    /// file: the error that keeps that file closed, else 201, for what is
    /// not done on another file's tables (Set Next Serial Value).
    /// [`Database::write_error`] is for changes of records.
    pub fn external_error(&self, to: u32) -> Option<u32> {
        let o = self.occurrences.iter().find(|o| o.id == to)?;
        match self.external.get(&external_source(o.base_table)?) {
            Some(Err(code)) => Some(*code),
            Some(Ok(_)) => Some(FIELD_DENIED),
            None => Some(100),
        }
    }

    /// What stands in place of field `field` of occurrence `to` when the file
    /// has no such field or table any more, as FileMaker shows and prints it
    /// (26.0.1, on a Mac). `None` where the file it is in can't be opened
    /// ([`Self::file_missing`]).
    pub fn missing_text(&self, to: u32, field: u32) -> Option<&'static str> {
        match self.table_of(to) {
            _ if self.file_missing(to) => None,
            None => Some("<Table Missing>"),
            Some(t) => t.field(field).is_none().then_some("<Field Missing>"),
        }
    }

    /// Whether occurrence `to` shows a table of a file that could not be
    /// opened (SCH-05 §2.7: missing, or its login refused).
    pub fn file_missing(&self, to: u32) -> bool {
        let o = self.occurrences.iter().find(|o| o.id == to);
        o.is_some_and(|o| self.closed.iter().any(|t| t.id == o.base_table))
    }

    /// Takes the records of `fresh`, this file as another window of
    /// BaseCraft just wrote it; the rest (layouts, session…) stays.
    pub fn take_data(&mut self, fresh: Database) {
        for mut t in fresh.tables {
            let Some(own) = self.tables.iter_mut().find(|o| o.id == t.id) else {
                continue;
            };
            own.records = std::mem::take(&mut t.records);
            own.containers = std::mem::take(&mut t.containers);
            own.next_record_id = own.next_record_id.max(t.next_record_id);
            own.missing_containers = std::mem::take(&mut t.missing_containers);
            for f in t.fields {
                if let Some(o) = own.fields.iter_mut().find(|o| o.id == f.id) {
                    o.def.serial_next = f.def.serial_next;
                }
            }
        }
        self.saved = fresh.saved;
        self.recalc = Default::default();
        self.joins = Default::default();
    }

    /// This file as `file`, its new state on disk, has it, for the account
    /// logged in. [`fmp12::Error::LoginRequired`] when the account is gone.
    pub fn read_again(&self, file: &fmp12::File) -> Result<Database, fmp12::Error> {
        let mut db = match &self.access.session {
            Some(s) => Database::load_resumed(file, s),
            None => Database::load(file),
        }?;
        // The session goes on. (A view's tables have other ids.)
        let own = self.origin.as_ref().map_or(self, |o| &o.now);
        db.visited.clone_from(&own.visited);
        Ok(db)
    }

    /// `file` for the account of `s`, logged in to it before.
    /// [`fmp12::Error::LoginRequired`] when the account is gone.
    pub fn load_resumed(
        file: &fmp12::File,
        s: &fmp12::security::Session,
    ) -> Result<Database, fmp12::Error> {
        let sec = crate::access::load_security(file)?;
        let s = sec.resume(s).ok_or(fmp12::Error::LoginRequired)?;
        Database::load_except(file, Some(s), &BTreeSet::new())
    }

    /// Why no record of occurrence `to` can be edited, whatever the
    /// account: the other file is closed, or its table is only read (201).
    pub fn write_error(&self, to: u32) -> Option<u32> {
        let code = self.external_error(to)?;
        let o = self.occurrences.iter().find(|o| o.id == to)?;
        (code != FIELD_DENIED || self.origin_of(o.base_table).is_none()).then_some(code)
    }

    /// Gives this file the other files its occurrences show; `file` is the
    /// one it was loaded from. Formulas naming their fields read again;
    /// all else stays as it is in memory (records, layouts not saved yet),
    /// and no byte of either file changes.
    pub fn attach_external(
        &mut self,
        file: &mut fmp12::File,
        external: ExternalFiles,
    ) -> Result<(), fmp12::schema_edit::EditError> {
        let own = std::mem::replace(&mut self.external, external);
        let reached = own
            .into_iter()
            .filter(|(k, _)| self.reached.files.contains(k));
        self.external.extend(reached);
        let closed = |o: &&fmp12::graph::TableOccurrence| {
            matches!(self.external.get(&o.source()), Some(Err(_)))
        };
        let ids: BTreeSet<u32> = (self.occurrences.iter().filter(closed))
            .map(|o| o.base_table)
            .collect();
        self.closed = (ids.into_iter())
            .map(|id| Table::new(id, "", Vec::new()))
            .collect();
        file.set_external_tables(self.external_schema());
        let kept = self.tables.iter().map(|t| t.id).collect();
        let fresh = Database::load_except(file, self.access.session.clone(), &kept)?;
        for t in fresh.tables {
            let Some(own) = self.tables.iter_mut().find(|o| o.id == t.id) else {
                continue;
            };
            for f in t.fields {
                if let Some(o) = own.fields.iter_mut().find(|o| o.id == f.id) {
                    o.calc = f.calc;
                    o.auto_calc = f.auto_calc;
                    o.validation_calc = f.validation_calc;
                    o.def.check_contexts = f.def.check_contexts;
                }
            }
        }
        self.custom_functions = fresh.custom_functions;
        self.recalc = Default::default();
        // A calculation may no longer be stored.
        self.joins = Default::default();
        Ok(())
    }

    /// The other files' tables, for names.
    pub fn external_schema(&self) -> Vec<fmp12::schema::Table> {
        self.external
            .iter()
            .filter(|(k, _)| !self.reached.files.contains(k))
            .filter_map(|(_, d)| d.as_ref().ok())
            .flat_map(|d| &d.tables)
            .map(crate::Table::schema)
            .collect()
    }
}
