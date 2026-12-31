//! The storage-independent rules of the navigation steps (SCR-11 §2.1–2.5):
//! which layout Go to Layout goes to and the found set it shows there,
//! the repetition Go to Field enters, the rows Go to Portal Row reaches,
//! the object Go to Object finds, and the found set Go to Related Record
//! leaves. The layouts, objects and records are the host's.

use super::foundsteps::Dest;
use super::{COMMAND_INVALID, OBJECT_MISSING};

/// Go to Layout by name: the first layout (`true`; folders and
/// separators are `false`) named `name`, case ignored, not trimmed.
pub fn layout_named<S: AsRef<str>>(
    layouts: impl IntoIterator<Item = (u32, S, bool)>,
    name: &str,
) -> Option<u32> {
    let name = name.to_lowercase();
    layouts
        .into_iter()
        .find(|(_, n, is)| *is && n.as_ref().to_lowercase() == name)
        .map(|l| l.0)
}

/// Go to Layout by number: entry `n` of `layouts` (separators count,
/// folders are not in it: LAY-01 §2.4) when it is a layout; `n` a whole number from 1.
pub fn layout_numbered(
    layouts: impl IntoIterator<Item = (u32, bool)>,
    n: Option<f64>,
) -> Option<u32> {
    let n = n.filter(|n| *n >= 1.0 && n.fract() == 0.0)?;
    layouts
        .into_iter()
        .nth(n as usize - 1)
        .filter(|l| l.1)
        .map(|l| l.0)
}

/// Records `back` came to a table (made, or given back by a revert), `n`
/// with them: a found set of all the others was every record and still is
/// (FileMaker 26); one found or omitted stays without them. A sorted set
/// takes them last. The current record stays.
pub fn take_back<T: Ord + Copy>(
    found: &mut Vec<T>,
    current: &mut usize,
    sorted: bool,
    back: &[T],
    n: usize,
) {
    if back.is_empty() || found.len() + back.len() != n {
        return;
    }
    let at = found.get(*current).copied();
    // New records are above the others: creation order needs no sort.
    let between = found.last().is_some_and(|l| back.iter().any(|b| b < l));
    let in_order = between && !sorted && found.is_sorted();
    found.extend(back);
    if in_order {
        found.sort_unstable();
        let at = at.and_then(|r| found.iter().position(|x| *x == r));
        *current = at.unwrap_or(0);
    } else if at.is_none() {
        *current = 0;
    }
}

/// Where a record just made goes in the found set it is made in (FileMaker
/// 26): last, but just after the current record of a sorted set, whatever
/// its sorted place.
pub fn new_place(len: usize, current: usize, sorted: bool) -> usize {
    if sorted { (current + 1).min(len) } else { len }
}

/// The repetition a field object showing `count` repetitions from
/// `first` enters: `rep`, or its first one for `None`; `None` when it
/// does not show `rep` (§2.2, §2.4).
pub fn shown_repetition(rep: Option<u16>, first: u16, count: u16) -> Option<u16> {
    let rep = rep.unwrap_or(first);
    (rep >= first && rep - first < count.max(1)).then_some(rep)
}

/// The rows a portal reaches among `related` records: its initial row to
/// initial row + rows − 1 (§2.3); `first_row` and `rows` from 1.
pub fn reachable(first_row: u32, rows: u32, related: usize) -> (u32, u32) {
    let first = first_row.max(1);
    let n = u32::try_from(related).unwrap_or(u32::MAX);
    (first, (first + rows.max(1) - 1).min(n))
}

/// Go to Portal Row's row from row `cur` (0 = none) within `reach`; by
/// calculation the number is truncated. `None` is 101, the row unchanged.
pub fn portal_row(to: Dest, cur: u32, (first, last): (u32, u32)) -> Option<u32> {
    let row = match to {
        Dest::First => Some(first),
        Dest::Last => Some(last),
        Dest::Previous => cur.checked_sub(1),
        Dest::Next => Some(cur + 1),
        Dest::Nth(n) => u32::try_from(n.trunc() as i64).ok(),
    };
    row.filter(|r| first <= *r && *r <= last)
}

/// Next with « exit after last » from the last row leaves the portal.
pub fn leaves_portal(to: Dest, exit_after_last: bool, cur: u32, last: u32) -> bool {
    to == Dest::Next && exit_after_last && cur == last
}

/// Go to Object: the first object named `name`, case ignored (§2.4);
/// 5 for an empty name, 116 when none is.
pub fn object_named<I, S: AsRef<str>>(
    objects: impl IntoIterator<Item = (I, Option<S>)>,
    name: &str,
) -> Result<I, u16> {
    if name.is_empty() {
        return Err(COMMAND_INVALID);
    }
    let name = name.to_lowercase();
    objects
        .into_iter()
        .find(|(_, n)| {
            n.as_ref()
                .is_some_and(|n| n.as_ref().to_lowercase() == name)
        })
        .map(|o| o.0)
        .ok_or(OBJECT_MISSING)
}

/// The found set Go to Related Record leaves on the layout (§2.5): the
/// related records `set` with « show only »; else `all` records when the
/// record made current (`chosen`) is not in the layout's `found` set
/// (FileMaker 26); `None` keeps `found`.
pub fn related_set<T: PartialEq>(
    found: &[T],
    set: Vec<T>,
    all: impl FnOnce() -> Vec<T>,
    chosen: &T,
    show_only: bool,
) -> Option<Vec<T>> {
    if show_only {
        Some(set)
    } else {
        (!found.contains(chosen)).then(all)
    }
}

/// Go to Related Record's « table de l'occurrence liée » error
/// (SCR-11 v1.2 §2.5).
pub const WRONG_LAYOUT_TABLE: u16 = 414;

/// Go to Related Record onto a layout whose table is `layout`, for
/// related records of table `related` (SCR-11 v1.2 §2.5): 414 when the
/// tables differ. FileMaker 26: with no related record it is 101 instead,
/// and a chosen layout is shown all the same.
pub fn related_layout(layout: Option<u32>, related: Option<u32>) -> Result<(), u16> {
    (layout.is_some() && layout == related)
        .then_some(())
        .ok_or(WRONG_LAYOUT_TABLE)
}

/// The repetition Go to Field and Go to Object activate (SCR-11 v1.3
/// §2.2, §2.4): the one given, or 1, provided it is one of the field's
/// own `count` repetitions and some object on the layout `shown` it;
/// `None` otherwise (102, no field active).
pub fn wanted_repetition(rep: Option<u16>, count: u16, shown: impl Fn(u16) -> bool) -> Option<u16> {
    let rep = rep.unwrap_or(1);
    ((1..=count.max(1)).contains(&rep) && shown(rep)).then_some(rep)
}

/// The repetition Go to Object activates in a field object showing `n`
/// repetitions from `first` (SCR-11 v1.4 §2.9): the one given, or the
/// object's first shown one (where Go to Field takes 1), provided it is
/// one of the field's own `count` and the object shows it; `None` is 102
/// with no field, object or portal row active.
pub fn object_repetition(rep: Option<u16>, count: u16, first: u16, n: u16) -> Option<u16> {
    let shows = |r| shown_repetition(Some(r), first, n).is_some();
    wanted_repetition(Some(rep.unwrap_or(first)), count, shows)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SCR-11 v1.2 N20, N21; v1.3 N22, N23.
    #[test]
    fn repetitions_and_related_layouts() {
        // N20: `orp` shows the 3 repetitions of `rp`.
        let all = |r| shown_repetition(Some(r), 1, 3).is_some();
        assert_eq!(wanted_repetition(None, 3, all), Some(1));
        assert_eq!(wanted_repetition(Some(2), 3, all), Some(2));
        assert_eq!(wanted_repetition(Some(3), 3, all), Some(3));
        assert_eq!(wanted_repetition(Some(5), 3, all), None);
        // N22: objects showing one repetition, of `t` (1) and `rp` (3).
        let one = |r| shown_repetition(Some(r), 1, 1).is_some();
        assert_eq!(wanted_repetition(Some(2), 1, one), None);
        for r in 2..=4 {
            assert_eq!(wanted_repetition(Some(r), 3, one), None);
        }
        assert_eq!(wanted_repetition(None, 3, one), Some(1));
        // v1.4 N23: `rpB` shows repetition 2 only of `rp` (3).
        let rp_b = |r| shown_repetition(Some(r), 2, 1).is_some();
        assert_eq!(wanted_repetition(None, 3, rp_b), None);
        assert_eq!(wanted_repetition(Some(2), 3, rp_b), Some(2));
        assert_eq!(wanted_repetition(Some(1), 3, rp_b), None);
        assert_eq!(object_repetition(None, 3, 2, 1), Some(2));
        assert_eq!(object_repetition(Some(1), 3, 2, 1), None);
        assert_eq!(object_repetition(Some(2), 3, 2, 1), Some(2));
        // N24: `cn` of the single-repetition `n`, repetition 2.
        assert_eq!(object_repetition(Some(2), 1, 1, 1), None);
        // N23: a chosen layout of another table, either way.
        assert_eq!(related_layout(Some(7), Some(7)), Ok(()));
        assert_eq!(related_layout(Some(7), Some(8)), Err(414));
        assert_eq!(related_layout(None, Some(8)), Err(414));
    }

    #[test]
    fn rules() {
        // §2.1: case ignored, not trimmed; by number among folders.
        let l = [(1, "P", true), (2, "dir", false), (3, "fnd", true)];
        assert_eq!(layout_named(l, "FND"), Some(3));
        assert_eq!(layout_named(l, " P "), None);
        let n = l.map(|x| (x.0, x.2));
        assert_eq!(layout_numbered(n, Some(3.0)), Some(3));
        assert_eq!(layout_numbered(n, Some(2.0)), None);
        assert_eq!(layout_numbered(n, Some(1.7)), None);
        // §2.2: repetition 2 of an object showing one.
        assert_eq!(shown_repetition(Some(2), 1, 1), None);
        assert_eq!(shown_repetition(None, 1, 1), Some(1));
        // §2.3: initial row 2, 5 rows, 10 related.
        let r = reachable(2, 5, 10);
        assert_eq!(r, (2, 6));
        assert_eq!(portal_row(Dest::First, 0, r), Some(2));
        assert_eq!(portal_row(Dest::Last, 0, r), Some(6));
        assert_eq!(portal_row(Dest::Next, 6, r), None);
        assert_eq!(portal_row(Dest::Previous, 2, r), None);
        assert_eq!(portal_row(Dest::Nth(2.6), 0, r), Some(2));
        assert_eq!(portal_row(Dest::Nth(-1.0), 0, r), None);
        assert_eq!(portal_row(Dest::First, 0, reachable(2, 5, 0)), None);
        assert!(leaves_portal(Dest::Next, true, 6, 6));
        // §2.4.
        let o = [(4, Some("fn")), (5, None)];
        assert_eq!(object_named(o, "FN"), Ok(4));
        assert_eq!(object_named(o, ""), Err(5));
        assert_eq!(object_named(o, "zz"), Err(116));
        // §2.5: show only, or a record outside the found set.
        let all = || vec![1, 2, 3, 9];
        assert_eq!(related_set(&[1, 2, 3], vec![3, 9], all, &3, false), None);
        assert_eq!(
            related_set(&[1, 2], vec![3, 9], all, &3, false),
            Some(all())
        );
        assert_eq!(
            related_set(&[1, 2, 3], vec![9, 3], all, &3, true),
            Some(vec![9, 3])
        );
    }
}
