//! The storage-independent rules of the steps that move in or cut the
//! found set: where Go to Record goes (SCR-11 §2.8), how many records
//! Omit Multiple omits, what a stored sort entry's order is, the stored
//! requests a find runs and what Modify Last Find starts from (SCR-15).
//! Positions are 0-based; the found set, the page list and the fields are
//! the host's.

use super::FIELD_MISSING;
use crate::scripts::{FieldRef, SortEntry, StoredRequest};
use fmfind::sort::stored::DESCENDING;

/// A stored sort entry's order (SCR-15 §2.2, FND-04 §2.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Ascending,
    Descending,
    /// By the order of this value list.
    ValueList(u32),
    /// The exact reverse of [`SortDir::ValueList`] (FND-04 v1.2 §2.9.1).
    ReversedValueList(u32),
}

/// The order of entry `e` (FND-04 v1.2 §2.9.1): with a value list,
/// direction `00` or `02` is the list's order and `01` its reverse;
/// without one, its direction.
pub fn sort_order(e: &SortEntry) -> SortDir {
    match (e.value_list, e.direction) {
        (Some(v), DESCENDING) => SortDir::ReversedValueList(v),
        (Some(v), _) => SortDir::ValueList(v),
        (None, DESCENDING) => SortDir::Descending,
        // 🔸 `02` without a value list: ascending.
        (None, _) => SortDir::Ascending,
    }
}

/// One request as a find runs it: omit, then (field key, criterion).
pub type Criteria<K> = (bool, Vec<(K, String)>);

/// The stored requests of a step (SCR-15 §2.3), in order, each field as
/// `key` gives it; a field `key` cannot give (`Ok(None)`: one of another
/// table) makes the step 102.
pub fn requests<K, E>(
    stored: &[StoredRequest],
    mut key: impl FnMut(FieldRef) -> Result<Option<K>, E>,
) -> Result<Result<Vec<Criteria<K>>, u16>, E> {
    let mut out = Vec::with_capacity(stored.len());
    for q in stored {
        let mut criteria = Vec::with_capacity(q.criteria.len());
        for (f, text) in &q.criteria {
            let Some(k) = key(*f)? else {
                return Ok(Err(FIELD_MISSING));
            };
            criteria.push((k, text.clone()));
        }
        out.push((q.omit, criteria));
    }
    Ok(Ok(out))
}

/// Modify Last Find's requests: those of the last Perform Find, Constrain
/// or Extend (SCR-15 §2.4), one empty request without any.
pub fn modify_last_find<R: Clone + Default>(last: &[R]) -> Vec<R> {
    if last.is_empty() {
        vec![R::default()]
    } else {
        last.to_vec()
    }
}

/// Go to Record's destination.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dest {
    First,
    Last,
    Previous,
    Next,
    /// By calculation: its number, from 1.
    Nth(f64),
}

/// The position Go to Record goes to among `len` from `cur`; `None`
/// when there is none (101, or out of the loop with « Exit after last »
/// for Previous and Next).
pub fn record_target(to: Dest, len: usize, cur: usize) -> Option<usize> {
    match to {
        Dest::First => (len > 0).then_some(0),
        Dest::Last => len.checked_sub(1),
        Dest::Previous => cur.checked_sub(1).filter(|_| len > 0),
        Dest::Next => Some(cur + 1).filter(|&n| n < len),
        Dest::Nth(n) => (n >= 1.0 && (n as usize) <= len).then(|| n as usize - 1),
    }
}

/// How many records Omit Multiple omits from `current` among `len`:
/// `count`, the calculation's number truncated (1 without a
/// calculation, `None` when it is no number), at most what remains; 0
/// for nothing (below 1, no number).
pub fn omit_count(count: Option<f64>, len: usize, current: usize) -> usize {
    let count = count.unwrap_or(0.0);
    let max = len.saturating_sub(current);
    if count >= 1.0 {
        (count as usize).min(max)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_and_counts() {
        assert_eq!(record_target(Dest::First, 0, 0), None);
        assert_eq!(record_target(Dest::Last, 3, 0), Some(2));
        assert_eq!(record_target(Dest::Previous, 3, 0), None);
        assert_eq!(record_target(Dest::Next, 3, 2), None);
        assert_eq!(record_target(Dest::Next, 3, 1), Some(2));
        assert_eq!(record_target(Dest::Nth(2.7), 3, 0), Some(1));
        assert_eq!(record_target(Dest::Nth(0.5), 3, 0), None);
        assert_eq!(record_target(Dest::Nth(4.0), 3, 0), None);
        // SCR-15: Omit Multiple [2] from position 3 of 68.
        assert_eq!(omit_count(Some(2.0), 68, 2), 2);
        assert_eq!(omit_count(Some(9.0), 3, 1), 2);
        assert_eq!(omit_count(Some(0.0), 3, 0), 0);
        assert_eq!(omit_count(None, 3, 0), 0);
    }

    #[test]
    fn stored_orders_and_requests() {
        let mut e = SortEntry::new(1_065_089, 7, true);
        assert_eq!(sort_order(&e), SortDir::Descending);
        e.value_list = Some(3);
        // FND-04 v1.2 §2.9.1: `01` with a value list is the reverse; `00`
        // (Tasks' « Sort by Status ») is the same as `02`.
        assert_eq!(sort_order(&e), SortDir::ReversedValueList(3));
        for d in [0, 2] {
            e.direction = d;
            assert_eq!(sort_order(&e), SortDir::ValueList(3));
        }
        // SCR-15 §2.3: include t = jean, then omit n > 5.
        let f = |field| FieldRef {
            occurrence: 1_065_089,
            field,
        };
        let stored = [
            StoredRequest {
                omit: false,
                criteria: vec![(f(6), "jean".into())],
            },
            StoredRequest {
                omit: true,
                criteria: vec![(f(7), ">5".into())],
            },
        ];
        let local = |r: FieldRef| Ok::<_, ()>(Some(r.field));
        let want = vec![
            (false, vec![(6, "jean".to_string())]),
            (true, vec![(7, ">5".to_string())]),
        ];
        assert_eq!(requests(&stored, local), Ok(Ok(want)));
        let other = |r: FieldRef| Ok::<_, ()>((r.field == 6).then_some(r.field));
        assert_eq!(requests(&stored, other), Ok(Err(FIELD_MISSING)));
        assert_eq!(modify_last_find::<u8>(&[]), vec![0]);
        assert_eq!(modify_last_find(&[4u8, 5]), vec![4, 5]);
    }
}
