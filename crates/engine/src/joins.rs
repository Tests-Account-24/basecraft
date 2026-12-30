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
use fmp12::schema::FieldKind;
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
    keys: Vec<Value>,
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
    fn follow(&mut self, r: usize, v: &Value, records: usize) -> bool;
}

/// The records holding each key of a match field, and maybe some that no
/// longer hold it.
#[derive(Default, Clone)]
struct Index {
    /// By compared text: every key.
    text: HashMap<String, Vec<usize>>,
    /// By value: keys that are exact numbers.
    number: HashMap<String, Vec<usize>>,
    /// Records with a key of another kind: proposed for any value.
    other: Vec<usize>,
    /// Records put in again since it was built.
    followed: usize,
}

/// The keys of a match value: one per line (a multi-key).
pub(crate) fn key_lines(v: &Value) -> Vec<Value> {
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
    Text(String),
    /// Compared text, and value.
    Number(String, String),
    Other,
}

/// How [`calc::eval::compare`] finds `v` equal to another value: by text
/// when either is one, else by number. Numbers known to some decimals
/// only, dates and containers have no key.
fn key(v: &Value) -> Key {
    let v = v.plain_ref();
    let text = || calc::eval::base_key(&v.to_text());
    match v {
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
    }
}

impl Index {
    fn build(db: &Database, t: &Table, field: u32) -> Index {
        let mut x = Index::default();
        for r in 0..t.records.len() {
            x.put(r, &db.open_value(t.id, r, field, 1, None));
        }
        x
    }

    fn put(&mut self, r: usize, v: &Value) {
        // A record once per key, whatever its lines repeat.
        let put = |l: &mut Vec<usize>| {
            if l.last() != Some(&r) {
                l.push(r);
            }
        };
        for line in key_lines(v) {
            match key(&line) {
                Key::Text(t) => put(self.text.entry(t).or_default()),
                Key::Number(t, n) => {
                    put(self.text.entry(t).or_default());
                    put(self.number.entry(n).or_default());
                }
                Key::Other => put(&mut self.other),
            }
        }
    }

    /// Adds the records that may equal `v`; `None` when only reading them
    /// all can tell.
    fn propose(&self, v: &Value, out: &mut Vec<usize>) -> Option<()> {
        for line in key_lines(v) {
            let (text, number) = match key(&line) {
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
    fn follow(&mut self, r: usize, v: &Value, records: usize) -> bool {
        self.put(r, v);
        self.followed += 1;
        self.followed <= LARGE.max(records / 4)
    }
}

/// The non-empty values of a match field in the order of
/// [`calc::eval::compare`], equal ones in record order.
#[derive(Clone)]
enum Ordered {
    /// By compared text.
    Text(Vec<(String, usize)>),
    /// All of one other type.
    Typed(Vec<(Value, usize)>),
}

impl Ordered {
    /// `None` when the values have no single order: a text among numbers
    /// or dates is compared by its text with each of them.
    fn build(db: &Database, t: &Table, field: u32) -> Option<Self> {
        let mut v: Vec<(Value, usize)> = (0..t.records.len())
            .map(|r| (db.open_value(t.id, r, field, 1, None), r))
            .filter(|(v, _)| !v.is_empty())
            .collect();
        if v.iter().all(|(v, _)| crate::textual(v)) {
            let text = |(v, r): (Value, usize)| (compared(&v), r);
            let mut v: Vec<_> = v.into_iter().map(text).collect();
            v.sort();
            return Some(Ordered::Text(v));
        }
        if !v.iter().all(|(x, _)| like(x, &v[0].0)) {
            return None;
        }
        v.sort_by(|a, b| calc::eval::compare(&a.0, &b.0));
        Some(Ordered::Typed(v))
    }

    /// The first record, among those `seen`, of the value closest below
    /// (above) `key`; the outer `None`: only reading them all can tell.
    fn nearest(
        &self,
        key: &Value,
        lower: bool,
        seen: impl Fn(usize) -> bool,
    ) -> Option<Option<usize>> {
        match self {
            Ordered::Text(v) => {
                let key = compared(key);
                Some(closest(v, |a| a.cmp(&key), Ord::cmp, lower, seen))
            }
            Ordered::Typed(v) => {
                let cmp = calc::eval::compare;
                like(key, &v.first()?.0).then(|| closest(v, |a| cmp(a, key), cmp, lower, seen))
            }
        }
    }
}

impl Kept for Ordered {
    fn follow(&mut self, r: usize, v: &Value, _: usize) -> bool {
        fn put<K>(l: &mut Vec<(K, usize)>, r: usize, k: Option<K>, cmp: fn(&K, &K) -> Ordering) {
            if let Some(at) = l.iter().position(|x| x.1 == r) {
                l.remove(at);
            }
            if let Some(k) = k {
                let before = |x: &(K, usize)| cmp(&x.0, &k).then(x.1.cmp(&r)).is_lt();
                l.insert(l.partition_point(before), (k, r));
            }
        }
        let v = Some(v).filter(|v| !v.is_empty());
        match self {
            Ordered::Text(l) => {
                if v.is_some_and(|v| !crate::textual(v)) {
                    return false;
                }
                put(l, r, v.map(compared), Ord::cmp);
            }
            Ordered::Typed(l) => {
                if v.is_some_and(|v| l.first().is_none_or(|x| !like(v, &x.0))) {
                    return false;
                }
                put(l, r, v.cloned(), calc::eval::compare);
            }
        }
        true
    }
}

/// The text [`calc::eval::compare`] compares a value by, next to a text.
fn compared(v: &Value) -> String {
    calc::eval::base_key(&v.plain_ref().to_text())
}

/// Whether two values that are no text are of the same type, and exact:
/// they then have one order.
fn like(a: &Value, b: &Value) -> bool {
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
    /// The records of `tb` that may match one of `values` (this side's
    /// `=` match values) in `field`, in record order. `None`: read them all.
    pub(crate) fn proposed<'a>(
        &self,
        tb: &Table,
        field: u32,
        values: impl ExactSizeIterator<Item = &'a Value>,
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
        key: &Value,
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
            let x = Arc::make_mut(x);
            for r in written {
                if !self.held_in(tb, field, r)
                    || !x.follow(
                        r,
                        &self.open_value(tb.id, r, field, 1, None),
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
    /// one record on this side of the relationship, whose match values are
    /// `keys`: a large set is kept, and only the records written since are
    /// asked about again. (The criteria that look at `tb`'s records are on
    /// the fields `read`.)
    pub(crate) fn kept_set(
        &self,
        tb: &Table,
        (from_left, predicates, read): (bool, &[Predicate], &[u32]),
        keys: &[Value],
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
/// "type-ahead" range `low¶high ≥ x` and `low¶high ≤ x`).
pub(crate) fn joins(op: JoinOp, left: &Value, right: &Value) -> bool {
    if op == JoinOp::Cartesian {
        return true;
    }
    let rights = key_lines(right);
    key_lines(left)
        .iter()
        .any(|l| rights.iter().any(|r| joins_key(op, l, r)))
}

fn joins_key(op: JoinOp, left: &Value, right: &Value) -> bool {
    use JoinOp as J;
    use Ordering as O;
    if left.is_empty() || right.is_empty() {
        return false;
    }
    let c = calc::eval::compare(left, right);
    match op {
        J::Equal => c == O::Equal,
        J::NotEqual => c != O::Equal,
        J::Less => c == O::Less,
        J::LessOrEqual => c != O::Greater,
        J::Greater => c == O::Greater,
        J::GreaterOrEqual => c != O::Less,
        J::Cartesian => true,
        J::Unknown(_) => false,
    }
}
