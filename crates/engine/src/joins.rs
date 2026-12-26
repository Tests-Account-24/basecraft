//! Relationship matching through an index, so that following a
//! relationship from many records (a find or sort on a related field, an
//! export, a lookup on import) does not read the whole other table for
//! each of them. The index only proposes records, in record order;
//! [`Database::hop`] then checks each one as it checks a whole table, so
//! the answer is the same.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use calc::Value;
use fmp12::graph::JoinOp;
use fmp12::schema::FieldKind;

use crate::{Database, Table};

/// What is worked out from the records and kept until they are written.
#[derive(Default)]
pub struct JoinIndexes {
    equal: Slots<Index>,
    /// For the nearest value below or above ([`Database::nearest`]).
    ordered: Slots<Ordered>,
    pub(crate) sums: crate::summary::KeptSums,
}

/// Per (table, field), its index and the records' stamp
/// ([`crate::Tracked`]) it was built for; no index yet after a first
/// lookup (records written between lookups would have it built each time).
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

/// The records holding each key of a match field.
#[derive(Default)]
struct Index {
    /// By compared text: every key.
    text: HashMap<String, Vec<usize>>,
    /// By value: keys that are exact numbers.
    number: HashMap<String, Vec<usize>>,
    /// Records with a key of another kind: proposed for any value.
    other: Vec<usize>,
}

/// The keys of a match value: one per line (a multi-key).
pub(crate) fn key_lines(v: &Value) -> Vec<Value> {
    let t = v.to_text();
    if t.contains(['\r', '\n']) {
        t.split(['\r', '\n'])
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
        // A record once per key, whatever its lines repeat.
        let put = |l: &mut Vec<usize>, r| {
            if l.last() != Some(&r) {
                l.push(r);
            }
        };
        for r in 0..t.records.len() {
            for line in key_lines(&db.open_value(t.id, r, field, 1, None)) {
                match key(&line) {
                    Key::Text(t) => put(x.text.entry(t).or_default(), r),
                    Key::Number(t, n) => {
                        put(x.text.entry(t).or_default(), r);
                        put(x.number.entry(n).or_default(), r);
                    }
                    Key::Other => put(&mut x.other, r),
                }
            }
        }
        x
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

/// The non-empty values of a match field in the order of
/// [`calc::eval::compare`], equal ones in record order.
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
    /// the outer `None`: read them all.
    pub(crate) fn nearest_kept(
        &self,
        tb: &Table,
        field: u32,
        key: &Value,
        lower: bool,
    ) -> Option<Option<usize>> {
        let build = |db: &Database| Ordered::build(db, tb, field);
        let index = self.index(&self.joins.ordered, tb, field, false, build)?;
        index.nearest(key, lower, |r| !self.hides(tb.id, r, field))
    }

    /// The index of `field` in `slots`, built at the second lookup (`many`:
    /// at the first).
    fn index<T>(
        &self,
        slots: &Slots<T>,
        tb: &Table,
        field: u32,
        many: bool,
        build: impl FnOnce(&Database) -> Option<T>,
    ) -> Option<Arc<T>> {
        let slots = || slots.lock().unwrap_or_else(PoisonError::into_inner);
        let (at, stamp) = ((tb.id, field), tb.records.stamp());
        let known = slots().get(&at).filter(|s| s.0 == stamp).cloned();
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
