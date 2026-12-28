//! Data that knows when it changed. The records and globals of a table
//! are public and written from many places; [`Tracked`] gives them a stamp
//! that every write raises, so that what is computed from them (related
//! sets, value lists, totals, "did the script change data?") is kept until
//! they change instead of being computed again.

use std::collections::VecDeque;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// `T` with a stamp: taking it mutably gives it a new one, never used
/// before in the process. Two with the same stamp hold the same data. A
/// clone shares the data until one of the two is written.
#[derive(Default)]
pub struct Tracked<T> {
    inner: Arc<T>,
    stamp: u64,
    /// Of a list: its last writes that each changed one element, or added
    /// one at the end: the stamp before, and the element. In a row, up to
    /// now: any other write empties it.
    writes: VecDeque<(u64, usize)>,
}

/// Writes remembered ([`Tracked::since`]): a record given values takes
/// about ten (its calculations, its stamps).
const WRITES: usize = 64;

fn next() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl<T> Tracked<T> {
    pub fn stamp(&self) -> u64 {
        self.stamp
    }
    /// Gives a new stamp, after a change made through [`Self::quiet`].
    pub fn changed(&mut self) {
        self.stamp = next();
        self.writes.clear();
    }
}

impl<T: Clone> Tracked<T> {
    /// The data itself.
    pub fn into_inner(self) -> T {
        Arc::unwrap_or_clone(self.inner)
    }
    /// The data to edit without a new stamp: the caller must call
    /// [`Self::changed`] when it did change something.
    pub fn quiet(&mut self) -> &mut T {
        Arc::make_mut(&mut self.inner)
    }
}

impl<E: Clone> Tracked<Vec<E>> {
    /// [`Self::changed`], for element `i` alone.
    pub fn changed_at(&mut self, i: usize) {
        if self.writes.len() == WRITES {
            self.writes.pop_front();
        }
        self.writes.push_back((self.stamp, i));
        self.stamp = next();
    }
    /// The elements changed or added since the stamp was `stamp`, the
    /// others being as they were; `None` when that is not known.
    pub fn since(&self, stamp: u64) -> Option<impl Iterator<Item = usize> + '_> {
        let at = match stamp == self.stamp {
            true => self.writes.len(),
            false => self.writes.iter().position(|w| w.0 == stamp)?,
        };
        Some(self.writes.range(at..).map(|w| w.1))
    }
    /// `Vec`'s, but only element `i` counts as written.
    pub fn get_mut(&mut self, i: usize) -> Option<&mut E> {
        if i >= self.len() {
            return None;
        }
        self.changed_at(i);
        self.quiet().get_mut(i)
    }
    /// `Vec`'s, but only the new element counts as written.
    pub fn push(&mut self, e: E) {
        self.changed_at(self.len());
        self.quiet().push(e);
    }
}

impl<T> Clone for Tracked<T> {
    fn clone(&self) -> Self {
        Tracked {
            inner: self.inner.clone(),
            stamp: self.stamp,
            writes: self.writes.clone(),
        }
    }
}

impl<T> From<T> for Tracked<T> {
    fn from(v: T) -> Self {
        Tracked {
            inner: Arc::new(v),
            stamp: next(),
            writes: VecDeque::new(),
        }
    }
}

impl<T> Deref for Tracked<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.inner
    }
}

impl<T: Clone> DerefMut for Tracked<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.changed();
        self.quiet()
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Tracked<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl<T: PartialEq> PartialEq for Tracked<T> {
    fn eq(&self, o: &Self) -> bool {
        **self == **o
    }
}

impl<'a, T> IntoIterator for &'a Tracked<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        (&**self).into_iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut Tracked<T>
where
    &'a mut T: IntoIterator,
{
    type Item = <&'a mut T as IntoIterator>::Item;
    type IntoIter = <&'a mut T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        (&mut **self).into_iter()
    }
}

impl<T: Clone + IntoIterator> IntoIterator for Tracked<T> {
    type Item = T::Item;
    type IntoIter = T::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        self.into_inner().into_iter()
    }
}

/// How much work was done, for the tests on large files: they count field
/// values read, not seconds. Nothing is counted in a release build.
pub mod work {
    use std::cell::Cell;
    thread_local!(static READS: Cell<u64> = const { Cell::new(0) });

    pub(crate) fn read() {
        if cfg!(debug_assertions) {
            READS.with(|c| c.set(c.get() + 1));
        }
    }

    /// Field values read on this thread while `f` ran, and its result.
    pub fn reads<R>(f: impl FnOnce() -> R) -> (u64, R) {
        let before = READS.with(Cell::get);
        let r = f();
        (READS.with(Cell::get) - before, r)
    }
}

#[cfg(test)]
mod tests {
    use super::Tracked;

    #[test]
    fn every_write_gives_a_new_stamp_and_a_clone_is_not_copied() {
        let mut a: Tracked<Vec<i32>> = vec![1, 2].into();
        let kept = a.clone();
        assert_eq!((a.stamp(), a.as_ptr()), (kept.stamp(), kept.as_ptr()));
        a[0] = 5;
        assert_ne!(a.stamp(), kept.stamp());
        assert_eq!((a[0], kept[0]), (5, 1));
        let s = a.stamp();
        a.quiet()[0] = 6;
        assert_eq!(a.stamp(), s);
        a.changed();
        assert_ne!(a.stamp(), s);
        // Put back as it was (a reverted transaction): the old stamp.
        a = kept.clone();
        assert_eq!(a.stamp(), kept.stamp());
    }

    #[test]
    fn writes_of_one_element_are_told() {
        let mut a: Tracked<Vec<i32>> = vec![1, 2, 3].into();
        let since = |a: &Tracked<Vec<i32>>, s| a.since(s).map(Vec::from_iter);
        let s = a.stamp();
        assert_eq!(since(&a, s), Some(vec![]));
        *a.get_mut(1).unwrap() = 7;
        let kept = a.clone();
        a.push(4);
        assert_eq!(since(&a, s), Some(vec![1, 3]));
        assert_eq!(since(&a, kept.stamp()), Some(vec![3]));
        assert_eq!(
            (a.to_vec(), kept.to_vec()),
            (vec![1, 7, 3, 4], vec![1, 7, 3])
        );
        let last = a.stamp();
        assert!(a.get_mut(9).is_none() && a.stamp() == last);
        // A copy written apart knows nothing of the other's writes.
        let mut b = kept.clone();
        b.push(5);
        assert_eq!(since(&b, last), None);
        // Any other write, or too many: not known.
        for _ in 0..super::WRITES {
            a.get_mut(0);
        }
        assert_eq!(since(&a, last).map(|v| v.len()), Some(super::WRITES));
        a.get_mut(0);
        assert_eq!(since(&a, last), None);
        let s = a.stamp();
        a.retain(|x| *x != 7);
        assert_eq!(since(&a, s), None);
    }
}
