//! Relationship matching through an index, so that following a
//! relationship from many records (a find or sort on a related field, an
//! export, a lookup on import) does not read the whole other table for
//! each of them. The index only proposes records, in record order;
//! [`Database::hop`] then checks each one as it checks a whole table, so
//! the answer is the same.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use calc::Value;
use fmp12::graph::{JoinOp, Predicate};
use fmp12::schema::{DataType, FieldKind};
use fmp12::valuelists::Source;

use crate::{Database, Table};

/// What is worked out from the records and kept until they are written.
#[derive(Default)]
pub struct JoinIndexes {
    equal: Slots<Index>,
    /// For the nearest value below or above ([`Database::nearest`]).
    ordered: Slots<Ordered>,
    /// The last large related sets ([`Database::hop`]), newest first.
    sets: Mutex<Vec<RelatedSet>>,
    pub(crate) sums: crate::summary::KeptSums,
    /// The items sorts by a value list read from a field, by list
    /// ([`Database::value_list_typed`]).
    pub(crate) lists: Mutex<BTreeMap<u32, KeptList>>,
}

/// A value list's typed items, and what they were made from: the records'
/// stamp, the field's table, the definition, the file's and the active
/// formats.
type ListOf = (u64, u32, Source, calc::Locale, calc::Locale);
pub(crate) type KeptList = (ListOf, Arc<Vec<String>>);

/// Related sets kept, and the fewest records of one: a smaller one is
/// found again as fast. 8 bytes a record each: 4 MB in all for tables of
/// 100 000 records.
const SETS: usize = 4;
const LARGE: usize = 1000;

struct RelatedSet {
    /// The other side's table and its records' stamp.
    table: u32,
    stamp: u64,
    /// Seen from the relationship's left side, its criteria, and this
    /// side's match values.
    from_left: bool,
    predicates: Vec<Predicate>,
    keys: Vec<Vec<Line>>,
    records: Vec<usize>,
}

/// Per (table, field), its index and the records' stamp
/// ([`crate::Tracked`]) it is right for; no index yet after a first
/// lookup. Records written one by one since are put in it
/// ([`Kept::follow`]); other changes have it built again.
/// Memory: a key and a number per record, about 5 MB for 60 000 records.
type Slots<T> = Mutex<BTreeMap<(u32, u32), Slot<T>>>;
type Slot<T> = (u64, Option<Option<Arc<T>>>);

impl Clone for JoinIndexes {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl std::fmt::Debug for JoinIndexes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JoinIndexes")
    }
}

/// An index that follows the writes of single records.
trait Kept: Clone {
    /// Record `r`, whose value is now `v`, was written; whether the index
    /// is right again.
    fn follow(&mut self, r: usize, v: &Value, target: &Target, records: usize) -> bool;
}

/// The records holding each key of a match field, and maybe some that no
/// longer hold it.
#[derive(Default, Clone)]
struct Index {
    /// By compared text: every key.
    text: HashMap<Vec<u8>, Vec<usize>>,
    /// By value: keys that are exact numbers.
    number: HashMap<String, Vec<usize>>,
    /// Records with a key of another kind: proposed for any value.
    other: Vec<usize>,
    /// Records put in again since it was built.
    followed: usize,
}

/// How a match field whose records are sought reads match values, its own
/// and the other side's (REL-D1 R1): by its type, a text one by its index
/// language.
#[derive(Clone, Copy)]
pub(crate) struct Target {
    ty: DataType,
    language: Option<calc::collate::Language>,
    /// The formats the values are written in.
    formats: calc::Locale,
}

/// One line of a match value, as its [`Target`] reads it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Line {
    /// Its key in the target's index language.
    Text(Vec<u8>),
    /// For a target that is no text.
    Value(Value),
    /// What the target cannot read: equal to nothing, before and after
    /// nothing (REL-D1 R4, R5).
    Unread,
}

impl Target {
    /// This target for values written as in `other`'s file.
    pub(crate) fn written_as(self, other: &Target) -> Target {
        Target {
            formats: other.formats,
            ..self
        }
    }

    /// `v` as a whole; `None` when empty.
    pub(crate) fn line(&self, v: &Value) -> Option<Line> {
        if v.is_empty() {
            return None;
        }
        if let Some(lang) = self.language {
            let key = calc::collate::index_key(lang, &v.plain_ref().to_text());
            return Some(key.map_or(Line::Unread, Line::Text));
        }
        let read = match v.plain_ref() {
            Value::Date(_) | Value::Time(_) | Value::Timestamp(_) => true,
            Value::Number(_) if self.ty == DataType::Number => true,
            // As the field's index reads it (IDX-D1 R12).
            _ => {
                let _file = calc::value::LocaleScope::enter(self.formats);
                let ty = crate::export::store_type(self.ty);
                let keys = fmstore::index::typed_keys(&v.to_text(), ty, self.formats);
                keys.last()
                    .is_some_and(|k| *k != fmstore::index::INVALID_KEY)
            }
        };
        Some(if read {
            Line::Value(v.clone())
        } else {
            Line::Unread
        })
    }

    /// [`Self::line`], `None` for one it cannot read too.
    pub(crate) fn read(&self, v: &Value) -> Option<Line> {
        self.line(v).filter(|l| *l != Line::Unread)
    }

    /// Each line of `v` (a multi-key), but the empty ones.
    pub(crate) fn lines(&self, v: &Value) -> Vec<Line> {
        // ponytail: the value of a number field has lost its lines (`1¶2` is
        // 12, not 1 and 2 as in REL-D1 R7); its stored text has them.
        (key_lines(v).iter()).filter_map(|l| self.line(l)).collect()
    }
}

impl Line {
    /// `None` when either is unread.
    pub(crate) fn order(&self, other: &Line) -> Option<Ordering> {
        match (self, other) {
            (Line::Text(a), Line::Text(b)) => Some(a.cmp(b)),
            (Line::Value(a), Line::Value(b)) => Some(calc::eval::compare(a, b)),
            _ => None,
        }
    }

    pub(crate) fn textual(&self) -> bool {
        match self {
            Line::Text(_) => true,
            Line::Value(v) => crate::textual(v),
            Line::Unread => false,
        }
    }

    pub(crate) fn numeric(&self) -> bool {
        matches!(self, Line::Value(v) if matches!(v.plain_ref(), Value::Number(_)))
    }
}

/// The keys of a match value: one per line (a multi-key).
fn key_lines(v: &Value) -> Vec<Value> {
    // CAL-10b §2.1, as `fmstore::relations`.
    const ENDS: [char; 4] = ['\r', '\n', '\u{2028}', '\u{2029}'];
    let t = v.to_text();
    if t.contains(ENDS) {
        t.split(ENDS)
            .filter(|l| !l.is_empty())
            .map(Value::text)
            .collect()
    } else {
        vec![v.clone()]
    }
}

enum Key {
    Text(Vec<u8>),
    /// Compared text, and value.
    Number(Vec<u8>, String),
    Other,
}

/// How [`Line::order`] finds `line` equal to another one: by text when
/// either is one, else by number. Numbers known to some decimals only,
/// dates and containers have no key. `None`: it equals nothing.
fn key(line: &Line) -> Option<Key> {
    let v = match line {
        Line::Text(k) => return Some(Key::Text(k.clone())),
        Line::Value(v) => v.plain_ref(),
        Line::Unread => return None,
    };
    let text = || compared(line);
    Some(match v {
        Value::Text(_) | Value::Json { .. } | Value::Styled { .. } => Key::Text(text()),
        Value::Number(n) if n.is_exact() => {
            let d = n.value();
            let exact = if d.is_zero() {
                String::new()
            } else {
                let (digits, exp) = d.digits();
                let sign = if d.is_negative() { "-" } else { "" };
                format!("{sign}{digits}e{exp}")
            };
            Key::Number(text(), exact)
        }
        _ => Key::Other,
    })
}

impl Index {
    fn build(db: &Database, t: &Table, field: u32) -> Index {
        let mut x = Index::default();
        let target = db.target(t.id, field);
        for r in 0..t.records.len() {
            x.put(r, &target.lines(&db.open_value(t.id, r, field, 1, None)));
        }
        x
    }

    fn put(&mut self, r: usize, lines: &[Line]) {
        // A record once per key, whatever its lines repeat.
        let put = |l: &mut Vec<usize>| {
            if l.last() != Some(&r) {
                l.push(r);
            }
        };
        for key in lines.iter().filter_map(key) {
            match key {
                Key::Text(t) => put(self.text.entry(t).or_default()),
                Key::Number(t, n) => {
                    put(self.text.entry(t).or_default());
                    put(self.number.entry(n).or_default());
                }
                Key::Other => put(&mut self.other),
            }
        }
    }

    /// Adds the records that may equal one of `lines`; `None` when only
    /// reading them all can tell.
    fn propose(&self, lines: &[Line], out: &mut Vec<usize>) -> Option<()> {
        for key in lines.iter().filter_map(key) {
            let (text, number) = match key {
                Key::Text(t) => (t, None),
                Key::Number(t, n) => (t, Some(n)),
                Key::Other => return None,
            };
            out.extend(self.text.get(&text).into_iter().flatten());
            if let Some(n) = number {
                out.extend(self.number.get(&n).into_iter().flatten());
            }
        }
        Some(())
    }
}

impl Kept for Index {
    /// The record stays under its old key too: what is proposed is
    /// checked. Built again before those take much room.
    fn follow(&mut self, r: usize, v: &Value, target: &Target, records: usize) -> bool {
        self.put(r, &target.lines(v));
        self.followed += 1;
        self.followed <= LARGE.max(records / 4)
    }
}

/// The values of a match field that its type reads, in the order of
/// [`Line::order`], equal ones in record order.
#[derive(Clone)]
enum Ordered {
    /// By compared text.
    Text(Vec<(Vec<u8>, usize)>),
    /// All of one other type.
    Typed(Vec<(Line, usize)>),
}

impl Ordered {
    /// `None` when the values have no single order: a text among numbers
    /// or dates is compared by its text with each of them.
    fn build(db: &Database, t: &Table, field: u32) -> Option<Self> {
        let target = db.target(t.id, field);
        let read = |r| target.read(&db.open_value(t.id, r, field, 1, None));
        let mut v: Vec<(Line, usize)> = (0..t.records.len())
            .filter_map(|r| Some((read(r)?, r)))
            .collect();
        if v.iter().all(|(v, _)| v.textual()) {
            let text = |(v, r): (Line, usize)| (compared(&v), r);
            let mut v: Vec<_> = v.into_iter().map(text).collect();
            v.sort();
            return Some(Ordered::Text(v));
        }
        if !v.iter().all(|(x, _)| like(x, &v[0].0)) {
            return None;
        }
        v.sort_by(|a, b| in_order(&a.0, &b.0));
        Some(Ordered::Typed(v))
    }

    /// The first record, among those `seen`, of the value closest below
    /// (above) `key`; the outer `None`: only reading them all can tell.
    fn nearest(
        &self,
        key: &Line,
        lower: bool,
        seen: impl Fn(usize) -> bool,
    ) -> Option<Option<usize>> {
        match self {
            Ordered::Text(v) => {
                let key = compared(key);
                Some(closest(v, |a| a.cmp(&key), Ord::cmp, lower, seen))
            }
            Ordered::Typed(v) => {
                let cmp = in_order;
                like(key, &v.first()?.0).then(|| closest(v, |a| cmp(a, key), cmp, lower, seen))
            }
        }
    }
}

impl Kept for Ordered {
    fn follow(&mut self, r: usize, v: &Value, target: &Target, _: usize) -> bool {
        fn put<K>(l: &mut Vec<(K, usize)>, r: usize, k: Option<K>, cmp: fn(&K, &K) -> Ordering) {
            if let Some(at) = l.iter().position(|x| x.1 == r) {
                l.remove(at);
            }
            if let Some(k) = k {
                let before = |x: &(K, usize)| cmp(&x.0, &k).then(x.1.cmp(&r)).is_lt();
                l.insert(l.partition_point(before), (k, r));
            }
        }
        let v = target.read(v);
        match self {
            Ordered::Text(l) => {
                if v.as_ref().is_some_and(|v| !v.textual()) {
                    return false;
                }
                put(l, r, v.as_ref().map(compared), Ord::cmp);
            }
            Ordered::Typed(l) => {
                if (v.as_ref()).is_some_and(|v| l.first().is_none_or(|x| !like(v, &x.0))) {
                    return false;
                }
                put(l, r, v, in_order);
            }
        }
        true
    }
}

/// The text [`Line::order`] compares a line by, next to a text.
fn compared(line: &Line) -> Vec<u8> {
    match line {
        Line::Text(k) => k.clone(),
        Line::Value(v) => calc::eval::base_key(&v.plain_ref().to_text()).into_bytes(),
        Line::Unread => Vec::new(),
    }
}

/// [`Line::order`] of two lines that are read.
pub(crate) fn in_order(a: &Line, b: &Line) -> Ordering {
    a.order(b).unwrap_or(Ordering::Equal)
}

/// Whether two values that are no text are of the same type, and exact:
/// they then have one order.
fn like(a: &Line, b: &Line) -> bool {
    let (Line::Value(a), Line::Value(b)) = (a, b) else {
        return false;
    };
    match (a.plain_ref(), b.plain_ref()) {
        (Value::Date(_), Value::Date(_)) => true,
        (Value::Number(a), Value::Number(b))
        | (Value::Time(a), Value::Time(b))
        | (Value::Timestamp(a), Value::Timestamp(b)) => a.is_exact() && b.is_exact(),
        _ => false,
    }
}

/// In `v`, sorted by `cmp` then by record: the first `seen` record of the
/// closest value `to` the key on the side asked.
fn closest<K>(
    v: &[(K, usize)],
    to: impl Fn(&K) -> Ordering,
    cmp: impl Fn(&K, &K) -> Ordering,
    lower: bool,
    seen: impl Fn(usize) -> bool,
) -> Option<usize> {
    let first = |v: &[(K, usize)]| v.iter().map(|x| x.1).find(|r| seen(*r));
    if !lower {
        return first(&v[v.partition_point(|x| to(&x.0).is_le())..]);
    }
    let mut below = &v[..v.partition_point(|x| to(&x.0).is_lt())];
    while let Some(last) = below.last() {
        let start = below.partition_point(|x| cmp(&x.0, &last.0).is_lt());
        if let Some(r) = first(&below[start..]) {
            return Some(r);
        }
        below = &below[..start];
    }
    None
}

impl Database {
    /// How match field `field` of `table` reads match values.
    pub(crate) fn target(&self, table: u32, field: u32) -> Target {
        let language = crate::find::text_language(self, table, field);
        let f = self.table(table).and_then(|t| t.field(field));
        Target {
            ty: f.map_or(DataType::Text, |f| f.data_type),
            language,
            formats: crate::format::elements(&self.foreign(table).unwrap_or(self).locale),
        }
    }

    /// The records of `tb` that may match one of `values` (this side's
    /// `=` match values) in `field`, in record order. `None`: read them all.
    pub(crate) fn proposed<'a>(
        &self,
        tb: &Table,
        field: u32,
        values: impl ExactSizeIterator<Item = &'a Vec<Line>>,
    ) -> Option<Vec<usize>> {
        let build = |db: &Database| Some(Index::build(db, tb, field));
        let index = self.index(&self.joins.equal, tb, field, values.len() > 1, build)?;
        let mut out = index.other.clone();
        for v in values {
            index.propose(v, &mut out)?;
        }
        out.sort_unstable();
        out.dedup();
        Some(out)
    }

    /// The record of `tb` whose value of `field` is the closest below
    /// (above) `key`, as reading them all gives it ([`Database::nearest`]);
    /// of the records `among` (in record order) when given. The outer
    /// `None`: read them all.
    pub(crate) fn nearest_kept(
        &self,
        tb: &Table,
        field: u32,
        key: &Line,
        lower: bool,
        among: Option<&[usize]>,
    ) -> Option<Option<usize>> {
        let build = |db: &Database| Ordered::build(db, tb, field);
        let index = self.index(&self.joins.ordered, tb, field, false, build)?;
        index.nearest(key, lower, |r| {
            among.is_none_or(|a| a.binary_search(&r).is_ok()) && !self.hides(tb.id, r, field)
        })
    }

    /// The index of `field` in `slots`, built at the second lookup (`many`:
    /// at the first).
    fn index<T: Kept>(
        &self,
        slots: &Slots<T>,
        tb: &Table,
        field: u32,
        many: bool,
        build: impl FnOnce(&Database) -> Option<T>,
    ) -> Option<Arc<T>> {
        let slots = || slots.lock().unwrap_or_else(PoisonError::into_inner);
        let (at, stamp) = ((tb.id, field), tb.records.stamp());
        let mut known = slots().get(&at).filter(|s| s.0 == stamp).cloned();
        if known.is_none() {
            // Taken out: changed in place when no one else reads it.
            let slot = slots().remove(&at);
            known = slot.and_then(|s| self.followed(s, tb, field));
            if let Some(k) = &known {
                slots().insert(at, k.clone());
            }
        }
        match known {
            Some((_, Some(x))) => return x,
            None if !many => {
                slots().insert(at, (stamp, None));
                return None;
            }
            _ => {}
        }
        // Only values the records hold are indexed. The lock is not held
        // meanwhile.
        let x = (self.held(tb, field).then(|| build(self)).flatten()).map(Arc::new);
        slots().insert(at, (stamp, Some(x.clone())));
        x
    }

    /// An index made for older records brought to those of `tb`, when only
    /// some of them were written since.
    fn followed<T: Kept>(&self, (was, x): Slot<T>, tb: &Table, field: u32) -> Option<Slot<T>> {
        let written: BTreeSet<usize> = tb.records.since(was)?.collect();
        let mut x = x;
        // None could be made of the older records (one was being typed in):
        // asked again.
        if matches!(x, Some(None)) {
            return None;
        }
        if let Some(Some(x)) = &mut x {
            let (x, target) = (Arc::make_mut(x), self.target(tb.id, field));
            for r in written {
                if !self.held_in(tb, field, r)
                    || !x.follow(
                        r,
                        &self.open_value(tb.id, r, field, 1, None),
                        &target,
                        tb.records.len(),
                    )
                {
                    return None;
                }
            }
        }
        Some((tb.records.stamp(), x))
    }

    /// The records of `tb` that `fits` keeps among those `proposed`, for
    /// one record on this side of the relationship, whose match lines are
    /// `keys`: a large set is kept, and only the records written since are
    /// asked about again. (The criteria that look at `tb`'s records are on
    /// the fields `read`.)
    pub(crate) fn kept_set(
        &self,
        tb: &Table,
        (from_left, predicates, read): (bool, &[Predicate], &[u32]),
        keys: &[Vec<Line>],
        proposed: impl FnOnce() -> Vec<usize>,
        fits: impl Fn(usize) -> bool,
    ) -> Vec<usize> {
        let slots = || (self.joins.sets.lock()).unwrap_or_else(PoisonError::into_inner);
        let known = {
            let mut all = slots();
            let same = |s: &RelatedSet| {
                (
                    s.table,
                    s.from_left,
                    s.predicates.as_slice(),
                    s.keys.as_slice(),
                ) == (tb.id, from_left, predicates, keys)
                    && tb.records.since(s.stamp).is_some()
            };
            all.iter().position(same).map(|i| all.remove(i))
        };
        let stamp = tb.records.stamp();
        let set = match known {
            Some(mut s) => {
                let written: BTreeSet<usize> =
                    tb.records.since(s.stamp).into_iter().flatten().collect();
                if !(written.iter()).all(|&r| read.iter().all(|f| self.held_in(tb, *f, r))) {
                    return proposed().into_iter().filter(|&r| fits(r)).collect();
                }
                for r in written {
                    match (s.records.binary_search(&r), fits(r)) {
                        (Ok(at), false) => drop(s.records.remove(at)),
                        (Err(at), true) => s.records.insert(at, r),
                        _ => {}
                    }
                }
                s.stamp = stamp;
                s
            }
            None => {
                let all = proposed();
                let _held = crate::list(&all);
                let records: Vec<usize> = all.into_iter().filter(|&r| fits(r)).collect();
                if records.len() < LARGE || !read.iter().all(|f| self.held(tb, *f)) {
                    return records;
                }
                RelatedSet {
                    table: tb.id,
                    stamp,
                    from_left,
                    predicates: predicates.to_vec(),
                    keys: keys.to_vec(),
                    records,
                }
            }
        };
        let records = set.records.clone();
        let mut all = slots();
        all.insert(0, set);
        all.truncate(SETS);
        records
    }

    /// The typed items of value list `id`, `make`n once for the records as
    /// they are when its fields are held in them: a relationship sorted by
    /// the list asks for each record it is followed from.
    pub(crate) fn kept_list(
        &self,
        id: u32,
        make: impl FnOnce() -> Vec<String>,
    ) -> Arc<Vec<String>> {
        let list = self.value_lists.iter().find(|v| v.id == id);
        let Some(Source::Field {
            to, field, second, ..
        }) = list.map(|v| &v.source)
        else {
            return Arc::new(make());
        };
        let (Some(v), Some(tb)) = (list, self.table_of(*to)) else {
            return Arc::new(make());
        };
        let formats = (self.file_locale(), self.active_locale());
        let of = (
            tb.records.stamp(),
            tb.id,
            v.source.clone(),
            formats.0,
            formats.1,
        );
        let slots = || (self.joins.lists.lock()).unwrap_or_else(PoisonError::into_inner);
        if let Some((_, items)) = slots().get(&id).filter(|k| k.0 == of) {
            return items.clone();
        }
        // The lock is not held meanwhile.
        let items = Arc::new(make());
        let held = second.is_none_or(|(o, f)| {
            self.table_of(o).is_some_and(|t| t.id == tb.id) && self.held(tb, f)
        });
        if held && self.held(tb, *field) {
            slots().insert(id, (of, items.clone()));
        }
        items
    }

    /// [`Self::held`] for record `r` alone, once it was so for all.
    pub(crate) fn held_in(&self, tb: &Table, field: u32, r: usize) -> bool {
        let owner = self.foreign(tb.id).unwrap_or(self);
        tb.field(field)
            .is_some_and(|f| f.kind != FieldKind::Calculated || owner.holds(tb.id, r, field))
    }

    /// Whether the values of `field` change only when `tb`'s records do: a
    /// calculation evaluated when read may change with none written, a
    /// global is not in the records.
    pub(crate) fn held(&self, tb: &Table, field: u32) -> bool {
        let owner = self.foreign(tb.id).unwrap_or(self);
        tb.field(field).is_some_and(|f| match f.kind {
            FieldKind::Normal => !tb.is_global(field),
            FieldKind::Calculated => (0..tb.records.len()).all(|r| owner.holds(tb.id, r, field)),
            _ => false,
        })
    }
}

/// Whether a predicate `left op right` holds, as FileMaker matches
/// relationships: an empty value matches nothing, except through ×. A
/// value of several lines is a multi-key: each line is a key (as the
/// field's index has it), and the predicate holds when one line of the
/// left holds with one line of the right (each predicate on its own: the
/// "type-ahead" range `low¶high ≥ x` and `low¶high ≤ x`); « ≠ » when no
/// line equals another (REL-D1 R8).
pub(crate) fn joins(op: JoinOp, left: &[Line], right: &[Line]) -> bool {
    let any = |holds: fn(Ordering) -> bool| {
        (left.iter()).any(|l| right.iter().any(|r| l.order(r).is_some_and(holds)))
    };
    match op {
        JoinOp::Equal => any(Ordering::is_eq),
        JoinOp::NotEqual => !left.is_empty() && !right.is_empty() && !any(Ordering::is_eq),
        JoinOp::Less => any(Ordering::is_lt),
        JoinOp::LessOrEqual => any(Ordering::is_le),
        JoinOp::Greater => any(Ordering::is_gt),
        JoinOp::GreaterOrEqual => any(Ordering::is_ge),
        JoinOp::Cartesian => true,
        JoinOp::Unknown(_) => false,
    }
}
