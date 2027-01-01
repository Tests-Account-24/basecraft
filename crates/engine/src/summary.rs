//! Summary fields: Total, Average, Count, Minimum, Maximum, Standard
//! Deviation, Fraction of Total and List, over a found set or over the
//! groups a sorted found set forms on a break field. Computed by the
//! clean-room `fmfind::summary` (FND-06); this module maps the database's
//! summary fields and found sets to it.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use calc::Value;
use calc::num;
use fmfind::sort::SortKey;
use fmfind::summary::{self as fs, Operation, Summary};
use fmfind::{FieldType, Language, RecordId};
use fmp12::schema::{DataType, FieldKind, SummaryOp};

use crate::find::{Tbl, ids, order_of};
use crate::{Database, SortedBy, Table};

/// The table as `fmfind` summarises it: a date, time or timestamp field
/// summarised (out of FND-06's scope, 🔸 §5) reads as its serial number,
/// so Total, Average, Minimum and Maximum work on days or seconds.
struct Src<'a> {
    tbl: Tbl<'a>,
    /// The summarised field and its type, when it is a date or time.
    serial: Option<(u32, DataType)>,
    /// The field of a list: its entries as entered (FND-06 §2.3).
    listed: Option<u32>,
    /// The result wanted of a field summarised by repetition (from 1).
    rep: usize,
}

impl fmfind::Table for Src<'_> {
    fn records(&self) -> Vec<RecordId> {
        self.tbl.records()
    }
    fn field(&self, name: &str) -> Option<(FieldType, Language)> {
        match self.serial {
            Some((f, _)) if name == f.to_string() => Some((FieldType::Number, Language::English)),
            _ => self.tbl.field(name),
        }
    }
    fn value(&self, record: RecordId, field: &str) -> String {
        self.repetition(record, field, 1)
    }
    fn repetitions(&self, field: &str) -> usize {
        self.tbl.repetitions(field)
    }
    fn repetition(&self, record: RecordId, field: &str, rep: usize) -> String {
        let (db, table, r) = (self.tbl.db, self.tbl.table, record as usize);
        let is = |f: u32| field == f.to_string();
        match (self.serial, self.listed) {
            (Some((f, _)), _) if is(f) => (!db.hides(table, r, f))
                .then(|| db.value_rep(table, r, f, rep as u32).to_num())
                .flatten()
                .map(|n| num::format(&n))
                .unwrap_or_default(),
            (_, Some(f)) if is(f) => (db.table(table))
                .and_then(|t| t.field(f))
                .filter(|_| !db.hides(table, r, f))
                .map(|x| db.typed_text(&db.text_kept(table, r, x, rep as u32, None)))
                .unwrap_or_default(),
            _ => self.tbl.repetition(record, field, rep),
        }
    }
    fn locale(&self) -> &'static fmlocale::LocaleElements {
        self.tbl.locale()
    }
    fn global(&self, name: &str) -> bool {
        self.tbl.global(name)
    }
}

impl Src<'_> {
    /// An `fmfind` result as a calculation value, that of repetition
    /// [`Src::rep`]. The minimum, maximum or average of dates or times is
    /// one again, and so is a total of times (CAL-D6 R13).
    fn value(&self, s: &Summary, v: Vec<fs::Value>) -> Value {
        let serial = self.serial.map(|(_, ty)| ty);
        let typed = match s.operation {
            Operation::Minimum | Operation::Maximum | Operation::Average => serial,
            Operation::Total => serial.filter(|ty| *ty == DataType::Time),
            _ => None,
        };
        match (v.into_iter().nth(self.rep - 1), typed) {
            // (An average of dates has a fraction of a day: cut.)
            (Some(fs::Value::Number(n)), Some(DataType::Date)) => {
                n.floor().to_i64().map_or_else(Value::empty, Value::Date)
            }
            (Some(fs::Value::Number(n)), Some(DataType::Time)) => Value::Time(n),
            (Some(fs::Value::Number(n)), Some(_)) => Value::Timestamp(n),
            (Some(fs::Value::Number(n)), _) => Value::Number(n),
            (Some(fs::Value::Text(t)), _) => Value::text(t),
            (Some(fs::Value::Error), _) => Value::text("?"),
            _ => Value::empty(),
        }
    }
}

/// Summary field `field` of `table` as `fmfind` defines it (FND-06 §2.1),
/// fields named by their id in decimal, and the table to summarise it
/// in. `None`: not a summary field.
fn def(db: &Database, table: u32, field: u32) -> Option<(Summary, Src<'_>)> {
    let t = db.table(table)?;
    let f = t.field(field)?;
    // (A summary field of a summary field is a damaged file's: they could
    // be each other's.)
    let plain = |f| t.field(f).is_none_or(|f| f.kind != FieldKind::Summary);
    let s = f.def.summary().filter(|s| plain(s.field))?;
    let options = f.def.summary_raw.get(1).copied().unwrap_or(0);
    let ty = t.field(s.field).map(|f| f.data_type);
    let list = s.op == SummaryOp::List;
    let serial = ty
        .filter(|ty| matches!(ty, DataType::Date | DataType::Time | DataType::Timestamp))
        .filter(|_| !list)
        .map(|ty| (s.field, ty));
    let src = Src {
        tbl: Tbl { db, table },
        serial,
        listed: list.then_some(s.field),
        rep: 1,
    };
    Some((
        Summary {
            operation: match s.op {
                SummaryOp::Total => Operation::Total,
                SummaryOp::Average => Operation::Average,
                SummaryOp::Count => Operation::Count,
                SummaryOp::Minimum => Operation::Minimum,
                SummaryOp::Maximum => Operation::Maximum,
                SummaryOp::StandardDeviation => Operation::StdDev,
                SummaryOp::FractionOfTotal => Operation::Fraction,
                SummaryOp::List => Operation::List,
            },
            field: s.field.to_string(),
            running: f.def.summary_running(),
            restart: f.def.summary_restart(),
            variant: options & 0x01 != 0,
            individual: options & 0x02 != 0,
            second: (f.def.summary_second().filter(|b| plain(*b))).map(|b| b.to_string()),
        },
        src,
    ))
}

/// A running Total or Count (FND-06 §2.4).
fn running(s: &Summary) -> bool {
    s.running && matches!(s.operation, Operation::Total | Operation::Count)
}

/// The keys `sort`, as `fmfind` groups by them (the language doesn't change
/// the groups, a value list does).
fn keys(db: &Database, sort: &[SortedBy]) -> Vec<SortKey> {
    sort.iter()
        .map(|k| SortKey::new(&k.name(), order_of(db, k.key.order)))
        .collect()
}

/// Value of summary field `field` of `table` over the records `group`.
/// `found` is the whole found set, which Fraction of Total divides by.
/// Not a summary field: empty.
pub fn summarize(db: &Database, table: u32, field: u32, group: &[usize], found: &[usize]) -> Value {
    summarize_sorted(db, table, field, group, found, &[])
}

/// Like [`summarize`], for a found set sorted by the fields `sort` (in
/// order): a running summary restarts, and a fraction of total is
/// subtotaled, only when the found set is sorted by its second field. A
/// running summary over a group shows its value at the group's last
/// record, as in a sub-summary part.
pub fn summarize_sorted(
    db: &Database,
    table: u32,
    field: u32,
    group: &[usize],
    found: &[usize],
    sort: &[SortedBy],
) -> Value {
    let Some((s, t)) = def(db, table, field) else {
        return Value::empty();
    };
    if running(&s)
        && let Some(pos) = group.last().and_then(|l| found.iter().position(|r| r == l))
    {
        let mut per = fs::per_record(&t, &s, &ids(found), &keys(db, sort));
        return t.value(&s, per.swap_remove(pos));
    }
    if s.operation == Operation::Fraction && group.len() < found.len() {
        return t.value(&s, fraction(&t, &s, group, found, sort));
    }
    t.value(&s, fs::over(&t, &s, &ids(group)))
}

/// Fraction of Total over `group`, a part of `found` that `fmfind`
/// divides itself: a sort group of `found` (by one of the fields `sort`)
/// or a single record. Empty for any other part.
// ponytail: other parts (not a sort group) have no fmfind entry point and
// read as empty; nothing passes one today.
fn fraction(
    t: &Src,
    s: &Summary,
    group: &[usize],
    found: &[usize],
    sort: &[SortedBy],
) -> Vec<fs::Value> {
    let Some(start) = group
        .first()
        .and_then(|g| found.iter().position(|r| r == g))
        .filter(|&p| found.get(p..p + group.len()) == Some(group))
    else {
        return Vec::new();
    };
    let (records, keys) = (ids(found), keys(t.tbl.db, sort));
    let part = start..start + group.len();
    sort.iter()
        .filter_map(|by| fs::sub_summaries(t, s, &records, &keys, &by.name()))
        .flatten()
        .find(|(g, _)| *g == part)
        .map(|(_, v)| v)
        .or_else(|| {
            (group.len() == 1).then(|| fs::per_record(t, s, &records, &keys).swap_remove(start))
        })
        .unwrap_or_default()
}

/// What summary field `field` shows on the body of record `record` of a
/// found set sorted by `sort`: the running value up to the record, the
/// record's fraction of the total, or the summary of the found set.
pub fn summary_at(
    db: &Database,
    table: u32,
    field: u32,
    record: usize,
    found: &[usize],
    sort: &[SortedBy],
) -> Value {
    repetition_at(db, (table, field, 1), record, found, sort)
}

/// The results summary field `field` of `table` has: one, or one for each
/// repetition of the field it summarises individually (FND-06 §2.3).
pub(crate) fn results(db: &Database, table: u32, field: u32) -> u32 {
    let Some((s, t)) = def(db, table, field).filter(|x| x.0.individual) else {
        return 1;
    };
    u32::try_from(fmfind::Table::repetitions(&t, &s.field)).unwrap_or(1)
}

/// [`summary_at`], in repetition `rep` of the summary field.
pub(crate) fn repetition_at(
    db: &Database,
    (table, field, rep): (u32, u32, u32),
    record: usize,
    found: &[usize],
    sort: &[SortedBy],
) -> Value {
    let Some((s, mut t)) = def(db, table, field) else {
        return Value::empty();
    };
    t.rep = rep.max(1) as usize;
    let own = running(&s) || s.operation == Operation::Fraction;
    match found.iter().position(|r| *r == record) {
        Some(pos) if own => t.value(
            &s,
            fs::per_record(&t, &s, &ids(found), &keys(db, sort)).swap_remove(pos),
        ),
        _ => t.value(&s, fs::over(&t, &s, &ids(found))),
    }
}

/// The value of each sort group, by its range in the found set.
type GroupValues = HashMap<Range<usize>, Value>;

/// Summary values of one found set in one sort, each summary field worked
/// out once: what shows them record after record (an export, a print, a
/// list on screen) asks here instead of [`summary_at`] and
/// [`summarize_sorted`], which go through the whole found set each time.
/// The caller starts a new one when the data, the found set or its sort
/// changes.
#[derive(Default)]
pub struct Summaries {
    /// Position of each record in the found set.
    at: OnceCell<HashMap<usize, usize>>,
    /// Per field: the value on each record, or one for all of them.
    each: RefCell<HashMap<u32, Arc<Vec<Value>>>>,
    /// Per fraction field: the value of each sort group, by its range.
    parts: RefCell<HashMap<u32, Arc<GroupValues>>>,
    /// Per other field, the parts of the found set asked for so far.
    ranges: RefCell<HashMap<u32, GroupValues>>,
    /// The sort groups, by how many of the sort's fields make them.
    groups: RefCell<HashMap<usize, Arc<Vec<Range<usize>>>>>,
}

impl Summaries {
    fn position(&self, record: usize, found: &[usize]) -> Option<usize> {
        let at = self.at.get_or_init(|| {
            let mut at = HashMap::with_capacity(found.len());
            for (i, r) in found.iter().enumerate() {
                at.entry(*r).or_insert(i);
            }
            at
        });
        at.get(&record).copied()
    }

    /// [`summary_at`].
    pub fn at(
        &self,
        db: &Database,
        (table, field): (u32, u32),
        record: usize,
        found: &[usize],
        sort: &[SortedBy],
    ) -> Value {
        let known = self.each.borrow().get(&field).cloned();
        let each = known.unwrap_or_else(|| {
            let v = Arc::new(match def(db, table, field) {
                None => Vec::new(),
                Some((s, t)) if running(&s) || s.operation == Operation::Fraction => {
                    fs::per_record(&t, &s, &ids(found), &keys(db, sort))
                        .into_iter()
                        .map(|v| t.value(&s, v))
                        .collect()
                }
                Some((s, t)) => vec![t.value(&s, fs::over(&t, &s, &ids(found)))],
            });
            self.each.borrow_mut().insert(field, v.clone());
            v
        });
        if let [one] = each.as_slice() {
            return one.clone();
        }
        match self.position(record, found) {
            Some(i) => each.get(i).cloned().unwrap_or_else(Value::empty),
            None => summary_at(db, table, field, record, found, sort),
        }
    }

    /// [`summarize_sorted`].
    pub fn over(
        &self,
        db: &Database,
        (table, field): (u32, u32),
        group: &[usize],
        found: &[usize],
        sort: &[SortedBy],
    ) -> Value {
        let Some((s, t)) = def(db, table, field) else {
            return Value::empty();
        };
        if running(&s)
            && let Some(last) = group.last()
            && self.position(*last, found).is_some()
        {
            return self.at(db, (table, field), *last, found, sort);
        }
        if s.operation == Operation::Fraction
            && group.len() < found.len()
            && let Some(start) = group.first().and_then(|g| self.position(*g, found))
        {
            let known = self.parts.borrow().get(&field).cloned();
            let parts = known.unwrap_or_else(|| {
                let (records, keys) = (ids(found), keys(db, sort));
                let mut parts = HashMap::new();
                for (g, v) in sort
                    .iter()
                    .filter_map(|by| fs::sub_summaries(&t, &s, &records, &keys, &by.name()))
                    .flatten()
                {
                    parts.entry(g).or_insert_with(|| t.value(&s, v));
                }
                let parts = Arc::new(parts);
                self.parts.borrow_mut().insert(field, parts.clone());
                parts
            });
            let part = start..start + group.len();
            if found.get(part.clone()) == Some(group)
                && let Some(v) = parts.get(&part)
            {
                return v.clone();
            }
        }
        let plain = || summarize_sorted(db, table, field, group, found, sort);
        let start = group.first().and_then(|g| self.position(*g, found));
        let part = start.map_or(0..0, |s| s..s + group.len());
        if part.is_empty() || found.get(part.clone()) != Some(group) {
            return plain();
        }
        self.range(field, part, plain)
    }

    /// The summary of the whole found set, which headers, footers, grand
    /// summaries and `GetSummary ( S ; S )` show: a running one is its
    /// final value, restarted nowhere (PRT-D2 R20, CAL-D6 R3). Not that of
    /// a sort group that has all the records ([`Self::over`]).
    pub fn total(&self, db: &Database, (table, field): (u32, u32), found: &[usize]) -> Value {
        let whole = || summarize(db, table, field, found, found);
        self.range(field, 0..found.len(), whole)
    }

    /// The value kept for `part` of the found set, or else `make`d.
    fn range(&self, field: u32, part: Range<usize>, make: impl FnOnce() -> Value) -> Value {
        let known = |s: &Self| s.ranges.borrow().get(&field)?.get(&part).cloned();
        known(self).unwrap_or_else(|| {
            let v = make();
            let mut ranges = self.ranges.borrow_mut();
            ranges.entry(field).or_default().insert(part, v.clone());
            v
        })
    }

    /// GetSummary on `record`: summary field `field` over the record's
    /// group by the sort's field at `level`; empty outside the found set.
    pub fn of_group(
        &self,
        db: &Database,
        (table, field): (u32, u32),
        level: usize,
        record: usize,
        found: &[usize],
        sort: &[SortedBy],
    ) -> Value {
        let Some(at) = self.position(record, found) else {
            return Value::empty();
        };
        let known = self.groups.borrow().get(&level).cloned();
        let groups = known.unwrap_or_else(|| {
            let g = Arc::new(groups(db, table, found, &sort[..=level]));
            self.groups.borrow_mut().insert(level, g.clone());
            g
        });
        // In order, one after the other.
        let group = groups.get(groups.partition_point(|g| g.end <= at));
        let group = group.map_or(&[][..], |g| &found[g.clone()]);
        self.over(db, (table, field), group, found, sort)
    }
}

/// The [`Summaries`] of the last found sets asked about, for what has none
/// at hand: a calculation reads a summary field or calls GetSummary on one
/// record after the other. What depends on the table's records alone is
/// kept until they are written, and the groups a written record is not in
/// after that ([`KeptSet::follow`]); what calculations evaluated when read
/// make of the file's records, until any of them, or a global, is written
/// ([`Database::steady`]).
/// Memory, for each set of 60 000 records: 0.5 MB, 2 MB for the records'
/// positions, 2 MB for each running total or fraction.
#[derive(Default)]
pub(crate) struct KeptSums(Mutex<Vec<KeptSet>>);

/// Found sets kept: the window's stays while each of its records asks
/// about a few sets of related records.
const KEPT: usize = 4;

struct KeptSet {
    /// The table and the formats values are read in.
    of: (u32, calc::Locale, calc::Locale),
    /// The table's records' stamp.
    stamp: u64,
    /// When values are read that are not in the table's records: the whole
    /// file's stamp, and the active portal row.
    file: Option<(u64, Option<(u32, usize)>)>,
    found: Vec<usize>,
    sort: Vec<SortedBy>,
    /// Per field, [`Database::held`].
    held: HashMap<u32, bool>,
    sums: Summaries,
}

impl KeptSet {
    /// The set after some records of `t` were written: without the values
    /// they are in. `None` when the groups are no longer the same.
    fn follow(mut self, db: &Database, t: &Table) -> Option<KeptSet> {
        let written: BTreeSet<usize> = t.records.since(self.stamp)?.collect();
        let mut at = Vec::new();
        for r in written {
            let still =
                |(f, held): (&u32, &bool)| !held || t.field(*f).is_none() || db.held_in(t, *f, r);
            if !self.held.iter().all(still) {
                return None;
            }
            at.extend(self.sums.position(r, &self.found));
        }
        for (level, known) in self.sums.groups.get_mut() {
            for &p in &at {
                // A group starts or ends between two records.
                let near = p.saturating_sub(1)..(p + 2).min(self.found.len());
                let now = groups(db, t.id, &self.found[near.clone()], &self.sort[..=*level]);
                let was = known.partition_point(|g| g.end <= near.start);
                let was = known[was..].iter().take_while(|g| g.start < near.end);
                let was = was.map(|g| {
                    g.start.max(near.start) - near.start..g.end.min(near.end) - near.start
                });
                if !was.eq(now) {
                    return None;
                }
            }
        }
        if !at.is_empty() {
            self.sums.each.get_mut().clear();
            self.sums.parts.get_mut().clear();
            for (f, known) in self.sums.ranges.get_mut() {
                // A fraction divides by the whole found set.
                let own = def(db, t.id, *f)
                    .is_some_and(|(s, _)| !running(&s) && s.operation != Operation::Fraction);
                known.retain(|g, _| own && !at.iter().any(|p| g.contains(p)));
            }
        }
        self.stamp = t.records.stamp();
        Some(self)
    }
}

impl Database {
    /// `f` on the summaries kept for `found` in its `sort`; `None` when
    /// what `fields` hold may change, or be hidden, with nothing written.
    fn with_sums(
        &self,
        table: u32,
        fields: &[u32],
        found: &[usize],
        sort: &[SortedBy],
        f: impl FnOnce(&Summaries) -> Value,
    ) -> Option<Value> {
        let t = self.table(table)?;
        // A related sort key is read from other tables.
        let related = |f: &u32| f >> 16 != 0;
        let open = |f: &u32| related(f) || self.reads_open(t, *f);
        let followed =
            |k: &SortedBy| k.own().is_some() || !fields.contains(&k.id()) || self.follows_openly(k);
        if self.limits_view(table) || !fields.iter().all(open) || !sort.iter().all(followed) {
            return None;
        }
        let now = calc::value::current_locale();
        let of = (table, self.active_locale(), now);
        let stamp = t.records.stamp();
        // (No field of the table: always empty.)
        // (By the first record's: those built in code keep no result.)
        let owner = self.foreign(table).unwrap_or(self);
        let stored = |f: &u32| {
            !related(f)
                && (t.field(*f)).is_none_or(|x| {
                    x.kind == FieldKind::Normal && !t.is_global(*f)
                        || x.kind == FieldKind::Calculated && owner.holds(table, 0, *f)
                })
        };
        let file = if fields.iter().all(stored) {
            None
        } else if fields
            .iter()
            .all(|f| stored(f) || related(f) || self.steady(table, *f))
        {
            Some((self.data_stamp(), self.windows.portal_row))
        } else {
            return None;
        };
        // Taken out meanwhile: a calculation evaluated on the way may ask too.
        let slots = || (self.joins.sums.0.lock()).unwrap_or_else(PoisonError::into_inner);
        let known = {
            let mut all = slots();
            let same = |k: &KeptSet| {
                (k.of, k.file, k.sort.as_slice()) == (of, file, sort)
                    && (k.stamp == stamp || file.is_none() && t.records.since(k.stamp).is_some())
                    && k.found == found
            };
            all.iter().position(same).map(|i| all.remove(i))
        };
        let known = known.and_then(|k| match k.stamp == stamp {
            true => Some(k),
            false => k.follow(self, t),
        });
        let mut k = known.unwrap_or_else(|| KeptSet {
            of,
            stamp,
            file,
            found: found.to_vec(),
            sort: sort.to_vec(),
            held: HashMap::new(),
            sums: Summaries::default(),
        });
        let mut held = |f: &u32| {
            let held = || file.is_some() || t.field(*f).is_none() || self.held(t, *f);
            *k.held.entry(*f).or_insert_with(held)
        };
        let steady = fields.iter().all(&mut held);
        let (v, whole) = crate::once::whole(|| steady.then(|| f(&k.sums)));
        // Not what a calculation reading the summary it is in gives it.
        if !whole {
            return v;
        }
        let mut all = slots();
        all.insert(0, k);
        all.truncate(KEPT);
        v
    }

    /// Whether who reads now sees every value related sort key `k` is made
    /// of, each the same until a record or a global is written.
    fn follows_openly(&self, k: &SortedBy) -> bool {
        let plain = |to: u32, f: u32| {
            self.table_of(to).is_none_or(|t| {
                let owner = self.foreign(t.id).unwrap_or(self);
                let steady = (t.field(f)).is_none_or(|x| x.kind == FieldKind::Normal)
                    || owner.holds(t.id, 0, f)
                    || self.steady(t.id, f);
                steady && !self.limits_view(t.id) && self.reads_open(t, f)
            })
        };
        let joins = |r: &fmp12::graph::Relationship| {
            let by = r.left_sort.iter().chain(&r.right_sort);
            self.follows(r)
                && by.map(|s| (s.to, s.field)).all(|(to, f)| plain(to, f))
                && r.predicates.iter().all(|p| {
                    p.op == fmp12::graph::JoinOp::Cartesian
                        || plain(r.left, p.left_field) && plain(r.right, p.right_field)
                })
        };
        let hops = self.path(k.from, k.key.to).unwrap_or_default();
        plain(k.key.to, k.key.field) && hops.iter().all(|h| joins(&self.relationships[h.2]))
    }

    /// Whether who reads now sees every value of `field`, when the account
    /// views all the records of `t` or none.
    fn reads_open(&self, t: &Table, field: u32) -> bool {
        let other = self.foreign(t.id);
        other.unwrap_or(self).access.hidden.is_empty()
            && !self.hides(t.id, 0, field)
            && other.is_none_or(|d| d.field_access(t.id, field) != fmp12::security::NO_ACCESS)
    }
}

/// The fields ([`SortedBy::id`]) the value of summary field `field` is read
/// from: `sort` only for a group, a restart or a subtotal.
fn read(db: &Database, (table, field): (u32, u32), sort: &[SortedBy], by_group: bool) -> Vec<u32> {
    let f = db.table(table).and_then(|t| t.field(field));
    let of = f.and_then(|f| Some(f.def.summary()?.field));
    let by = f.and_then(|f| f.def.summary_second());
    let sorted = by_group || by.is_some();
    let sort = sort.iter().map(SortedBy::id).filter(|_| sorted);
    of.into_iter().chain(by).chain(sort).collect()
}

/// [`summary_at`], worked out once for all the records.
pub(crate) fn kept_at(
    db: &Database,
    at: (u32, u32),
    record: usize,
    found: &[usize],
    sort: &[SortedBy],
) -> Value {
    let fields = read(db, at, sort, false);
    db.with_sums(at.0, &fields, found, sort, |s| {
        s.at(db, at, record, found, sort)
    })
    .unwrap_or_else(|| summary_at(db, at.0, at.1, record, found, sort))
}

/// [`Summaries::total`], worked out once.
pub(crate) fn kept_total(
    db: &Database,
    at: (u32, u32),
    found: &[usize],
    sort: &[SortedBy],
) -> Value {
    let fields = read(db, at, sort, false);
    db.with_sums(at.0, &fields, found, sort, |s| s.total(db, at, found))
        .unwrap_or_else(|| summarize(db, at.0, at.1, found, found))
}

/// The value for `group`, a part of `found`; a running one's at `record`.
pub(crate) fn kept_part(
    db: &Database,
    at: (u32, u32),
    record: usize,
    group: &[usize],
    found: &[usize],
    sort: &[SortedBy],
) -> Value {
    let fields = read(db, at, sort, true);
    let part = |s: &Summaries| match def(db, at.0, at.1) {
        Some((f, _)) if running(&f) => s.at(db, at, record, found, sort),
        _ => s.over(db, at, group, found, sort),
    };
    db.with_sums(at.0, &fields, found, sort, part)
        .unwrap_or_else(|| part(&Summaries::default()))
}

/// GetSummary on `record` by the sort's field at `level`, each group worked
/// out once.
pub(crate) fn kept_group(
    db: &Database,
    at: (u32, u32),
    level: usize,
    record: usize,
    found: &[usize],
    sort: &[SortedBy],
) -> Value {
    let fields = read(db, at, sort, true);
    let group = |s: &Summaries| s.of_group(db, at, level, record, found, sort);
    db.with_sums(at.0, &fields, found, sort, group)
        .unwrap_or_else(|| group(&Summaries::default()))
}

/// Runs of consecutive records of a sorted found set with the same values
/// of `fields` (a break field and the sort fields before it), as index
/// ranges into `found`, by `fmfind`'s group equality (FND-06 §2.5: text
/// in its index language, case ignored and accents counted).
pub fn groups(
    db: &Database,
    table: u32,
    found: &[usize],
    fields: &[SortedBy],
) -> Vec<Range<usize>> {
    let Some(by) = fields.last() else {
        return std::iter::once(0..found.len())
            .filter(|g| !g.is_empty())
            .collect();
    };
    fs::groups(
        &Tbl { db, table },
        &ids(found),
        &keys(db, fields),
        &by.name(),
    )
    .unwrap_or_default()
}

/// What [`paginate`] asks about a placed part: its text lines, and its
/// height when its objects slid up (`fmstore::paginate::paginate_slid`).
pub type Measures<'a> = (
    &'a dyn Fn(&fmstore::paginate::Placed) -> Vec<(f64, f64)>,
    &'a dyn Fn(&fmstore::paginate::Placed) -> Option<f64>,
);

/// PRN-01: `found` (records of `table`, sorted by the keys `sort`) split
/// into pages by the clean-room `fmstore::paginate`, whose parts name their
/// fields as [`SortedBy::name`] does.
pub fn paginate(
    db: &Database,
    table: u32,
    found: &[usize],
    sort: &[SortedBy],
    parts: &[fmstore::paginate::ReportPart],
    setup: &fmstore::paginate::PageSetup,
    (lines, heights): Measures,
) -> Vec<fmstore::paginate::Page> {
    let mut set = fmfind::sort::FoundSet::new(ids(found));
    if !sort.is_empty() {
        set.state = fmfind::sort::SortState::Sorted;
        set.spec = Some(fmfind::sort::SortSpec::new(keys(db, sort)));
    }
    fmstore::paginate::paginate_slid(parts, &Tbl { db, table }, &set, setup, lines, heights)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tests::{AMOUNT, CITY, T, by, sample, summary_field};

    #[test]
    fn summary_operations() {
        // Amounts 10, 20, 30, 40, empty; cities Rome, Paris, Rome, Oslo, Rome.
        let cases = [
            (SummaryOp::Total, "100"),
            (SummaryOp::Count, "4"),
            (SummaryOp::Average, "25"),
            (SummaryOp::Minimum, "10"),
            (SummaryOp::Maximum, "40"),
            (SummaryOp::StandardDeviation, "12.9099444873580563"),
            (SummaryOp::FractionOfTotal, "1"),
            (SummaryOp::List, "10\r20\r30\r40"),
        ];
        for (op, want) in cases {
            let mut db = sample();
            let f = summary_field(&mut db, op, AMOUNT);
            let all: Vec<usize> = (0..5).collect();
            let got = summarize(&db, T, f, &all, &all).to_text();
            assert_eq!(got, want, "{op:?}");
        }
        let mut db = sample();
        let f = summary_field(&mut db, SummaryOp::FractionOfTotal, AMOUNT);
        let all: Vec<usize> = (0..5).collect();
        assert_eq!(summarize(&db, T, f, &[1], &all).to_text(), ".2"); // FileMaker shows no leading zero
    }

    #[test]
    fn date_summaries_use_day_numbers() {
        // Out of FND-06's scope (🔸 §5): a date reads as its day number,
        // and its minimum or maximum is a date again.
        let mut db = sample();
        let d = 99;
        db.tables[0].fields.push(crate::tests::field(d, "D", 1, 3));
        for (r, v) in [(0, "1/2/2024"), (1, "3/4/2024"), (2, "2/3/2024")] {
            db.tables[0].records[r].values.insert(d, v.into());
        }
        let all: Vec<usize> = (0..5).collect();
        let max = summary_field(&mut db, SummaryOp::Maximum, d);
        assert_eq!(summarize(&db, T, max, &all, &all).to_text(), "3/4/2024");
        let cnt = summary_field(&mut db, SummaryOp::Count, d);
        assert_eq!(summarize(&db, T, cnt, &all, &all).to_text(), "3");
        // CAL-D6 R13: an average of dates is a date, its fraction cut.
        let avg = summary_field(&mut db, SummaryOp::Average, d);
        let avg = summarize(&db, T, avg, &all, &all);
        assert!(matches!(avg, Value::Date(_)), "{avg:?}");
        assert_eq!(avg.to_text(), "2/2/2024");
        let sum = summary_field(&mut db, SummaryOp::Total, d);
        let sum = summarize(&db, T, sum, &all, &all);
        assert!(matches!(sum, Value::Number(_)), "{sum:?}");
    }

    /// CAL-D6 R13: a total or average of times is a time, an average of
    /// timestamps a timestamp and their total a number.
    #[test]
    fn summaries_of_times_are_times() {
        let mut db = sample();
        let (h, ts) = (98, 99);
        (db.tables[0].fields).extend([
            crate::tests::field(h, "H", 1, 4),
            crate::tests::field(ts, "TS", 1, 5),
        ]);
        for (r, a, b) in [
            (0, "8:30:00", "1/1/2024 10:00:00"),
            (1, "7:45:00", "1/1/2024 12:00:00"),
        ] {
            let v = &mut db.tables[0].records[r].values;
            v.extend([(h, a.into()), (ts, b.into())]);
        }
        let all: Vec<usize> = (0..5).collect();
        for (op, f, want) in [
            (SummaryOp::Total, h, "16:15:00"),
            (SummaryOp::Average, h, "8:07:30"),
            (SummaryOp::Average, ts, "1/1/2024 11:00 AM"),
        ] {
            let s = summary_field(&mut db, op, f);
            let v = summarize(&db, T, s, &all, &all);
            assert_eq!(v.to_text(), want, "{op:?}");
            assert!(!matches!(v, Value::Number(_)), "{op:?}: {v:?}");
        }
        let s = summary_field(&mut db, SummaryOp::Total, ts);
        assert!(matches!(summarize(&db, T, s, &all, &all), Value::Number(_)));
    }

    /// PRT-D2 R20, CAL-D6 R3: over the whole found set, a running total
    /// that restarts for each group is that of all the records.
    #[test]
    fn the_whole_found_set_restarts_nowhere() {
        let mut db = sample();
        // A running total of Amount, restarted for each City.
        let s = option_summary(&mut db, "Run", 1, AMOUNT, 0x15, CITY);
        let mut found: Vec<usize> = (0..5).collect();
        crate::sort(&db, T, &mut found, &[(CITY, crate::Order::Ascending)]);
        let last = summarize_sorted(&db, T, s, &found, &found, &by(&[CITY]));
        assert_eq!(last.to_text(), "40", "a group: Rome's own");
        assert_eq!(
            kept_total(&db, (T, s), &found, &by(&[CITY])).to_text(),
            "100"
        );
        let sums = Summaries::default();
        for _ in 0..2 {
            assert_eq!(sums.total(&db, (T, s), &found).to_text(), "100");
        }
        let scope = crate::Scope {
            found: Some(crate::FoundSet {
                table: T,
                records: &found,
                sort: &by(&[CITY]),
            }),
            self_value: None,
        };
        let get = db.eval_source_in("GetSummary ( Run ; Run )", T, T, Some(0), &scope);
        assert_eq!(get.unwrap().to_text(), "100");
    }

    #[test]
    fn groups_follow_break_values() {
        let db = sample();
        let mut found: Vec<usize> = (0..5).collect();
        crate::sort(&db, T, &mut found, &[(CITY, crate::Order::Ascending)]);
        let g = groups(&db, T, &found, &by(&[CITY]));
        assert_eq!(g, vec![0..1, 1..2, 2..5]);
    }

    #[test]
    fn groups_ignore_case_not_accents() {
        // FND-04 §2.7 (S40): `Rome` and `ROME` form one group, `Róme`
        // another, after them.
        let mut db = sample();
        db.tables[0].records[4].values.insert(CITY, "ROME".into());
        db.tables[0].records[2].values.insert(CITY, "Róme".into());
        let mut found: Vec<usize> = (0..5).collect();
        crate::sort(&db, T, &mut found, &[(CITY, crate::Order::Ascending)]);
        assert_eq!(found, [3, 1, 0, 4, 2]);
        let g = groups(&db, T, &found, &by(&[CITY]));
        assert_eq!(g, vec![0..1, 1..2, 2..4, 4..5]);
    }

    #[test]
    fn groups_by_a_value_list() {
        // FileMaker Pro 26.0.1 on a Mac: the records of one entry of the
        // list are one group, whatever their accents.
        let mut db = sample();
        let cities = ["Rome", "Róme", "(Rome", "Oslo", "ROME"];
        for (r, city) in cities.iter().enumerate() {
            let values = &mut db.tables[0].records[r].values;
            values.insert(CITY, city.to_string());
        }
        db.value_lists.push(fmp12::valuelists::ValueList {
            id: 1,
            name: "Cities".into(),
            source: fmp12::valuelists::Source::Custom("Rome".into()),
            raw: Vec::new(),
        });
        let count = summary_field(&mut db, SummaryOp::Count, CITY);
        let key = fmp12::graph::SortKey::new(T, CITY, fmp12::scripts::SortOrder::Custom(1));
        let mut found: Vec<usize> = (0..5).collect();
        crate::sort_stored(&db, T, &mut found, &[key], false);
        assert_eq!(found, [0, 1, 4, 3, 2]);
        let sort = SortedBy::all(T, &[key]);
        assert_eq!(groups(&db, T, &found, &sort), [0..3, 3..4, 4..5]);
        // GetSummary on the record with the accent.
        let get = kept_group(&db, (T, count), 0, 1, &found, &sort);
        assert_eq!(get.to_text(), "3");
    }

    /// Summary field of `op` over `field` with option byte `flags` and
    /// second field `by`, encoded as FileMaker stores them (FORMAT.md §5).
    pub(crate) fn option_summary(
        db: &mut Database,
        name: &str,
        op: u8,
        field: u32,
        flags: u8,
        by: u32,
    ) -> u32 {
        let t = &mut db.tables[0];
        let id = t.fields.iter().map(|f| f.id).max().unwrap_or(0) + 1;
        let mut f = crate::tests::field(id, name, 3, 2);
        let mut raw = vec![
            op,
            flags,
            2,
            1,
            0,
            0,
            0,
            0,
            2,
            1,
            field as u8,
            0,
            0,
            0,
            0,
            1,
        ];
        raw.extend([2, 1, 0, 0, 0, 0x7F, 2, 1, by as u8, 0, 0, 0, 0, 1]);
        f.def.summary_raw = raw;
        t.fields.push(f);
        id
    }

    /// The file of `tools/oracle/summary_demo.sh`, and the values FileMaker
    /// Pro 26 showed in its Table view (unsorted, then sorted by Region),
    /// The FileMaker 26 run of tools/oracle/validation_check.ps1 (records
    /// x 1, x 2, y (no amount), "" 5; Total and Count of the amount):
    /// unsorted GetSummary by G is empty; sorted by G, the empty group's is
    /// 5, x's 3, y's empty total and 0 count; GetNthRecord follows the sort.
    #[test]
    fn get_summary_matches_filemaker() {
        use crate::tests::{field, summary_field};
        use fmp12::schema::SummaryOp;
        let (g, a) = (1, 2);
        let mut db = sample();
        let mut t = crate::Table::new(T, "Tasks", vec![field(g, "G", 1, 1), field(a, "A", 1, 2)]);
        for (gv, av) in [("x", "1"), ("x", "2"), ("y", ""), ("", "5")] {
            let r = t.new_record();
            t.records[r].values = [(g, gv), (a, av)]
                .into_iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| (k, v.to_string()))
                .collect();
        }
        db.tables[0] = t;
        summary_field(&mut db, SummaryOp::Total, a);
        summary_field(&mut db, SummaryOp::Count, a);
        db.tables[0].fields[2].name = "T".into();
        db.tables[0].fields[3].name = "CNT".into();
        let ev = |found: &[usize], sort: &[u32], r: usize, src: &str| {
            let scope = crate::Scope {
                found: Some(crate::FoundSet {
                    table: T,
                    records: found,
                    sort: &by(sort),
                }),
                self_value: None,
            };
            db.eval_source_in(src, T, T, Some(r), &scope)
                .map_or_else(|e| format!("error {}", e.code), |v| v.to_text())
        };
        let all = [0, 1, 2, 3];
        let u1 =
            "GetSummary ( T ; G ) & \"/\" & GetSummary ( T ; T ) & \"/\" & Get ( RecordNumber )";
        assert_eq!(ev(&all, &[], 3, u1), "/8/4");
        let mut sorted = all.to_vec();
        crate::sort(&db, T, &mut sorted, &[(g, crate::Order::Ascending)]);
        assert_eq!(sorted, [3, 0, 1, 2]);
        let s1 = "GetSummary ( T ; G ) & \"/\" & GetSummary ( CNT ; G ) & \"/\" & G & \"/\" & GetNthRecord ( A ; 2 )";
        assert_eq!(ev(&sorted, &[g], 3, s1), "5/1//1");
        let s2 = "GetSummary ( T ; G ) & \"/\" & T & \"/\" & Get ( RecordNumber )";
        assert_eq!(ev(&sorted, &[g], 0, s2), "3/8/2");
        let s3 = "GetSummary ( T ; G ) & \"/\" & GetSummary ( CNT ; G ) & \"/\" & G";
        assert_eq!(ev(&sorted, &[g], 2, s3), "/0/y");
    }

    /// GetSummary by Region giving the sub-summary values.
    #[test]
    fn summary_options_match_filemaker() {
        use crate::tests::field;
        let (region, amount, weight) = (1, 2, 3);
        let mut db = sample();
        let mut t = crate::Table::new(
            T,
            "Sales",
            vec![
                field(region, "Region", 1, 1),
                field(amount, "Amount", 1, 2),
                field(weight, "Weight", 1, 2),
            ],
        );
        let rows = [
            ("A", "10", "1"),
            ("B", "5", "4"),
            ("A", "30", "2"),
            ("C", "40", "2"),
            ("B", "15", "1"),
            ("C", "", "1"),
            ("A", "20", "3"),
        ];
        for (g, a, w) in rows {
            let r = t.new_record();
            t.records[r].values = [(region, g), (amount, a), (weight, w)]
                .into_iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| (k, v.to_string()))
                .collect();
        }
        db.tables[0] = t;
        let run_tot = option_summary(&mut db, "RunTot", 1, amount, 0x04, 0);
        let run_tot_r = option_summary(&mut db, "RunTotR", 1, amount, 0x15, region);
        let run_cnt = option_summary(&mut db, "RunCnt", 3, amount, 0x04, 0);
        let run_cnt_r = option_summary(&mut db, "RunCntR", 3, amount, 0x15, region);
        let w_avg = option_summary(&mut db, "WAvg", 2, amount, 0x01, weight);
        let frac = option_summary(&mut db, "Frac", 7, amount, 0, 0);
        let frac_sub = option_summary(&mut db, "FracSub", 7, amount, 0x01, region);
        let sd = option_summary(&mut db, "SD", 6, amount, 0, 0);
        let sdp = option_summary(&mut db, "SDP", 6, amount, 0x01, 0);
        let num = |v: Value| v.to_num().map(|n| n.to_f64());
        let check = |got: Value, want: Option<f64>, what: &str| match (num(got.clone()), want) {
            (Some(g), Some(w)) => assert!((g - w).abs() < 1e-7, "{what}: {g} ≠ {w}"),
            (None, None) => {}
            _ => panic!("{what}: {} ≠ {want:?}", got.to_text()),
        };
        // Unsorted: no restart, no subtotal.
        let all: Vec<usize> = (0..7).collect();
        for (r, (tot, frac_v)) in [10.0, 15.0, 45.0, 85.0, 100.0, 100.0, 120.0]
            .iter()
            .zip([
                Some(10.0 / 120.0),
                Some(5.0 / 120.0),
                Some(0.25),
                Some(1.0 / 3.0),
                Some(0.125),
                None,
                Some(1.0 / 6.0),
            ])
            .enumerate()
        {
            check(
                summary_at(&db, T, run_tot, r, &all, &[]),
                Some(*tot),
                "RunTot",
            );
            check(
                summary_at(&db, T, run_tot_r, r, &all, &[]),
                Some(*tot),
                "RunTotR",
            );
            check(summary_at(&db, T, frac, r, &all, &[]), frac_v, "Frac");
            check(summary_at(&db, T, frac_sub, r, &all, &[]), None, "FracSub");
            check(
                summary_at(&db, T, w_avg, r, &all, &[]),
                Some(245.0 / 13.0),
                "WAvg",
            );
            check(
                summary_at(&db, T, sd, r, &all, &[]),
                Some(13.0384048104),
                "SD",
            );
            check(
                summary_at(&db, T, sdp, r, &all, &[]),
                Some(11.9023807142),
                "SDP",
            );
        }
        // Sorted by Region: A10 A30 A20 B5 B15 C40 C(empty).
        let mut found = all.clone();
        crate::sort(&db, T, &mut found, &[(region, crate::Order::Ascending)]);
        assert_eq!(found, vec![0, 2, 6, 1, 4, 3, 5]);
        let sort = by(&[region]);
        let body = [
            (10.0, 10.0, 1.0, 1.0, Some(1.0 / 6.0)),
            (40.0, 40.0, 2.0, 2.0, Some(0.5)),
            (60.0, 60.0, 3.0, 3.0, Some(1.0 / 3.0)),
            (65.0, 5.0, 4.0, 1.0, Some(0.25)),
            (80.0, 20.0, 5.0, 2.0, Some(0.75)),
            (120.0, 40.0, 6.0, 1.0, Some(1.0)),
            (120.0, 40.0, 6.0, 1.0, None),
        ];
        for (&r, (tot, tot_r, cnt, cnt_r, sub)) in found.iter().zip(body) {
            check(
                summary_at(&db, T, run_tot, r, &found, &sort),
                Some(tot),
                "RunTot",
            );
            check(
                summary_at(&db, T, run_tot_r, r, &found, &sort),
                Some(tot_r),
                "RunTotR",
            );
            check(
                summary_at(&db, T, run_cnt, r, &found, &sort),
                Some(cnt),
                "RunCnt",
            );
            check(
                summary_at(&db, T, run_cnt_r, r, &found, &sort),
                Some(cnt_r),
                "RunCntR",
            );
            check(
                summary_at(&db, T, frac_sub, r, &found, &sort),
                sub,
                "FracSub",
            );
        }
        // Sub-summaries by Region (GetSummary): A, B, C.
        let sub = [
            (0..3, 60.0, 60.0, 3.0, 130.0 / 6.0, 0.5, 8.16496581),
            (3..5, 80.0, 20.0, 2.0, 7.0, 1.0 / 6.0, 5.0),
            (5..7, 120.0, 40.0, 1.0, 40.0, 1.0 / 3.0, 0.0),
        ];
        for (g, tot, tot_r, cnt_r, wa, fr, sp) in sub {
            let group = &found[g];
            let s = |f: u32| summarize_sorted(&db, T, f, group, &found, &sort);
            check(s(run_tot), Some(tot), "GetSummary RunTot");
            check(s(run_tot_r), Some(tot_r), "GetSummary RunTotR");
            check(s(run_cnt_r), Some(cnt_r), "GetSummary RunCntR");
            check(s(w_avg), Some(wa), "GetSummary WAvg");
            check(s(frac), Some(fr), "GetSummary Frac");
            check(s(frac_sub), Some(1.0), "GetSummary FracSub");
            check(s(sdp), Some(sp), "GetSummary SDP");
        }
        // Worked out once for all of them, each is the same.
        let sums = Summaries::default();
        let fields = [
            run_tot, run_tot_r, run_cnt, run_cnt_r, w_avg, frac, frac_sub, sdp,
        ];
        for f in fields {
            for &r in &found {
                let one = summary_at(&db, T, f, r, &found, &sort);
                assert_eq!(sums.at(&db, (T, f), r, &found, &sort), one);
            }
            for g in [0..3, 3..5, 5..7, 0..7, 1..2] {
                let group = &found[g];
                let one = summarize_sorted(&db, T, f, group, &found, &sort);
                assert_eq!(sums.over(&db, (T, f), group, &found, &sort), one);
            }
        }
        // In a calculation: over the window's found set, by the break
        // field only when sorted by it (empty otherwise, as in FileMaker).
        let v = db.eval_source("GetSummary ( RunTotR ; Region )", T, T, Some(4));
        check(v, None, "GetSummary unsorted");
        let scope = crate::Scope {
            found: Some(crate::FoundSet {
                table: T,
                records: &found,
                sort: &sort,
            }),
            self_value: None,
        };
        let ev = |src: &str, r: usize| {
            db.eval_source_in(src, T, T, Some(r), &scope)
                .unwrap_or_else(|e| Value::text(format!("error {}", e.code)))
        };
        check(
            ev("GetSummary ( RunTotR ; Region )", 4),
            Some(20.0),
            "by Region",
        );
        check(
            ev("GetSummary ( RunTot ; RunTot )", 4),
            Some(120.0),
            "grand",
        );
        // Record 4 (B15) is the 5th of the sorted found set.
        check(ev("Get ( RecordNumber )", 4), Some(5.0), "RecordNumber");
        check(ev("RunTot", 4), Some(80.0), "running total");
        check(
            ev("GetNthRecord ( Amount ; 2 )", 4),
            Some(30.0),
            "GetNthRecord",
        );
        let few = [6, 0];
        let scope = crate::Scope {
            found: Some(crate::FoundSet {
                table: T,
                records: &few,
                sort: &[],
            }),
            self_value: None,
        };
        let ev = |src: &str| db.eval_source_in(src, T, T, Some(0), &scope);
        assert_eq!(ev("Get ( FoundCount )").unwrap().to_text(), "2");
        assert_eq!(ev("Get ( TotalRecordCount )").unwrap().to_text(), "7");
        assert_eq!(
            ev("GetSummary ( RunTot ; RunTot )").unwrap().to_text(),
            "30"
        );
        assert_eq!(
            ev("GetRecordIDsFromFoundSet ( 0 )").unwrap().to_text(),
            "7\r1"
        );
    }

    /// A found set of [`sample`] sorted by field `f` of occurrence `to`,
    /// then by City, its keys and their groups.
    fn sorted(db: &Database, to: u32, f: u32) -> (Vec<usize>, Vec<SortedBy>, Vec<Range<usize>>) {
        use fmp12::{graph::SortKey, scripts::SortOrder::Ascending};
        let keys = [
            SortKey::new(to, f, Ascending),
            SortKey::new(T, CITY, Ascending),
        ];
        let mut found: Vec<usize> = (0..5).collect();
        crate::sort_stored(db, T, &mut found, &keys, false);
        let sort = SortedBy::all(T, &keys);
        let groups = groups(db, T, &found, &sort);
        (found, sort, groups)
    }

    /// What `GetSummary ( Total ; by )` gives on record `r`.
    fn total_by(
        db: &Database,
        (found, sort): (&[usize], &[SortedBy]),
        by: &str,
        r: usize,
    ) -> String {
        let scope = crate::Scope {
            found: Some(crate::FoundSet {
                table: T,
                records: found,
                sort,
            }),
            self_value: None,
        };
        let src = format!("GetSummary ( Total ; {by} )");
        let v = db.eval_source_in(&src, T, T, Some(r), &scope).unwrap();
        v.to_text()
    }

    /// CAL-17 §2.10: a related sort key before the break field parts the
    /// groups, as it does the order, and after an edit of its table too.
    #[test]
    fn a_related_key_parts_the_groups() {
        use crate::tests::PETS;
        let mut db = sample();
        summary_field(&mut db, SummaryOp::Total, AMOUNT);
        // Ada has a cat, Cy a fish, both of Rome as Ed, who has none.
        let (found, sort, parts) = sorted(&db, PETS, 2);
        assert_eq!(found, [3, 1, 4, 0, 2]);
        assert_eq!(parts, [0..1, 1..2, 2..3, 3..4, 4..5]);
        let set = (&found[..], &sort[..]);
        assert_eq!(total_by(&db, set, "City", 0), "10");
        assert_eq!(total_by(&db, set, "City", 2), "30");
        // A related break field groups nothing (GS06).
        assert_eq!(total_by(&db, set, "Pets::Pet", 0), "");
        db.set_values(PETS, 2, &[(2, "CAT".into())]);
        assert_eq!(total_by(&db, set, "City", 2), "40");
    }

    /// A sort by a field of a self-join occurrence is not one by the
    /// table's own field of the same number.
    #[test]
    fn a_self_join_key_is_not_the_own_field() {
        let mut db = sample();
        summary_field(&mut db, SummaryOp::Total, AMOUNT);
        // Boss, by the Note: Ada's is Cy, Cy's and Di's are Ada.
        const BOSS: u32 = 140;
        let mut boss = db.occurrences[0].clone();
        (boss.id, boss.name) = (BOSS, "Boss".into());
        db.occurrences.push(boss);
        let mut rel = db.relationships[0].clone();
        (rel.left, rel.right) = (T, BOSS);
        rel.predicates.truncate(1);
        let by = &mut rel.predicates[0];
        (by.left_field, by.right_field) = (crate::tests::NOTE, crate::tests::NAME);
        db.relationships.push(rel);
        for (r, boss) in [(0, "Cy"), (1, ""), (2, "Ada"), (3, "Ada"), (4, "")] {
            db.set_values(T, r, &[(crate::tests::NOTE, boss.into())]);
        }
        let (found, sort, parts) = sorted(&db, BOSS, crate::tests::NAME);
        assert_eq!(found, [1, 4, 3, 2, 0]);
        assert_eq!(parts, [0..1, 1..2, 2..3, 3..4, 4..5]);
        assert_eq!(groups(&db, T, &found, &sort[..1]), [0..2, 2..4, 4..5]);
        let set = (&found[..], &sort[..]);
        assert_eq!(total_by(&db, set, "Name", 0), "");
        assert!(sort[0].is(BOSS, crate::tests::NAME) && !sort[0].is(T, crate::tests::NAME));
        // An edit of any field may change what the boss's record gives.
        assert_eq!(db.match_fields(T, BOSS), None);
    }

    /// Groups kept while an account saw everything are not given to one
    /// that may not view the related key's field: it is empty for all.
    #[test]
    fn a_hidden_related_key_parts_nothing() {
        use crate::tests::PETS;
        use fmp12::security;
        let mut db = sample();
        summary_field(&mut db, SummaryOp::Total, AMOUNT);
        let (found, sort, _) = sorted(&db, PETS, 2);
        db.access = crate::access::tests::access(|s| {
            for t in [T, PETS] {
                let mut a = security::TableAccess {
                    access: security::RecordAccess::ALL,
                    ..Default::default()
                };
                if t == PETS {
                    a.fields.insert(2, security::NO_ACCESS);
                }
                s.tables.insert(t, a);
            }
        });
        for (full, sum) in [(true, "10"), (false, "40"), (true, "10"), (false, "40")] {
            db.access.elevated = full;
            assert_eq!(total_by(&db, (&found, &sort), "City", 0), sum, "{full}");
        }
    }
}
