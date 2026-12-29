//! Calculations that need themselves. A calculation evaluated when it is
//! read may come back to itself on the same record: by its own formula, the
//! match field or the sort of a relationship it reads through, a summary, a
//! value list, a query… Every such path passes [`Database::once`], which
//! does not start it a second time: there it reads as empty, as a member of
//! a circle not evaluated yet does (CAL-03 §2.5). (🔸 The spec saw this for
//! calculations naming each other; the other paths are not measured.)

use std::cell::RefCell;
use std::collections::HashMap;

use calc::Value;

use crate::{Database, access, rep_key};

/// Calculations evaluated one inside the other: past it, or past the memory
/// they may hold ([`calc::MOST_HELD`]), the whole one is `?`, as
/// FileMaker's own recursion limits give (SCH-07 §2.5: 50,000 too).
/// 🔸 FileMaker's limit here is not measured. In the browser the stack does
/// not grow ([`calc::with_stack`]).
#[cfg(not(target_arch = "wasm32"))]
const DEEPEST: usize = 50_000;
#[cfg(target_arch = "wasm32")]
const DEEPEST: usize = 64;

/// The most times one evaluation may come back to what is being evaluated,
/// then it is `?`: where every record needs every other, following each way
/// round would never end.
// ponytail: a calculation reading more records than this, each reading it
// back, is `?` too; count per record if a real file has one.
const CUTS: u32 = 200_000;

/// The most bytes of results kept in one evaluation, and what one takes.
const KEPT: usize = 128 * 1024 * 1024;
const ENTRY: usize = 2 * size_of::<((Key, bool, Option<Circle>), Value)>();

/// The bytes `v` has besides its own.
fn size(v: &Value) -> usize {
    match v {
        Value::Text(s) => s.len(),
        Value::Number(_) | Value::Date(_) => 0,
        v => v.to_text().len(),
    }
}

/// A repetition of a calculation on a record: the database, the table, the
/// record, the value's key.
type Key = (usize, u32, usize, u32);

/// Calculations of a table that name each other: the database, the table,
/// and [`Database::circle`].
type Circle = (usize, u32, u32);

struct Now {
    /// Being evaluated, and how many were before it.
    open: HashMap<Key, usize>,
    cuts: u32,
    /// Past a limit: nothing more is evaluated.
    spent: bool,
    /// Where the outermost calculation read back since [`apart`] began is
    /// in `open`: what is worked out meanwhile is not whole before that one
    /// is. `usize::MAX`: none was.
    back_to: usize,
    /// The calculations naming each other that did come back to themselves:
    /// evaluated in their order meanwhile (CAL-03 §2.5).
    ordered: Option<Circle>,
    /// Where the one that did so just now is in `open`: it is evaluated
    /// again, `ordered`, and nothing until then.
    again: Option<usize>,
    /// The bytes `done` takes, about: at [`KEPT`] nothing more is put in.
    kept: usize,
    /// Results met inside the outermost evaluation, which writes nothing:
    /// of calculations that read only records, and are whole. By key, and
    /// for the file or an account.
    done: HashMap<(Key, bool, Option<Circle>), Value>,
    /// The calculations (database, table, field) past [`CUTS`], and the
    /// data's stamp then: not tried again on each record. (Not those past
    /// [`DEEPEST`]: the records before in a running total have theirs.)
    lost: HashMap<(usize, u32, u32), u64>,
}

thread_local! {
    static NOW: RefCell<Now> = RefCell::new(Now {
        open: HashMap::new(),
        cuts: 0,
        spent: false,
        back_to: usize::MAX,
        ordered: None,
        again: None,
        kept: 0,
        done: HashMap::new(),
        lost: HashMap::new(),
    });
}

/// While held, its calculation is being evaluated.
struct Open(Key);

impl Drop for Open {
    fn drop(&mut self) {
        NOW.with_borrow_mut(|n| {
            n.open.remove(&self.0);
            if n.open.is_empty() {
                (n.cuts, n.spent, n.back_to) = (0, false, usize::MAX);
                (n.ordered, n.again) = (None, None);
                // (Clearing takes as long as it once was large.)
                if !n.done.is_empty() {
                    (n.done, n.kept) = (HashMap::new(), 0);
                }
            }
        });
    }
}

/// `f`, and the outermost calculation it read back ([`Now::back_to`]).
fn apart<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = NOW.with_borrow_mut(|n| std::mem::replace(&mut n.back_to, usize::MAX));
    let v = f();
    let to = NOW.with_borrow_mut(|n| {
        let to = if n.spent { 0 } else { n.back_to };
        let to = to.min(n.again.unwrap_or(usize::MAX));
        n.back_to = before.min(to);
        to
    });
    (v, to)
}

/// Another schema: a calculation given up may have another formula now.
pub(crate) fn forget() {
    NOW.with_borrow_mut(|n| n.lost.clear());
}

/// `f`, and whether what it gives is whole: it read nothing that is still
/// being evaluated, so it is the same whoever asks, and may be kept.
pub(crate) fn whole<T>(f: impl FnOnce() -> T) -> (T, bool) {
    let (v, to) = apart(f);
    (v, to == usize::MAX)
}

/// Whether the calculations of `circle` are evaluated in their order.
pub(crate) fn ordered(circle: Circle) -> bool {
    NOW.with_borrow(|n| n.ordered == Some(circle))
}

impl Database {
    /// The value `eval` gives calculation `field` on a record, unless it is
    /// being evaluated already.
    pub(crate) fn once(
        &self,
        (table, record, field, rep): (u32, usize, u32, u32),
        eval: impl Fn() -> Value,
    ) -> Value {
        let db = std::ptr::from_ref(self) as usize;
        let key = (db, table, record, rep_key(field, rep));
        let file = access::for_file();
        let refused = || Value::text("?");
        let depth = NOW.with_borrow(|n| n.open.len());
        if depth == 0 {
            let lost = NOW.with_borrow(|n| n.lost.get(&(db, table, field)).copied());
            if lost.is_some_and(|s| s == self.data_stamp()) {
                return refused();
            }
        }
        let keep = depth > 0 && self.only_records(table, field);
        let circle = self.circle(table, field).map(|c| (db, table, c));
        let known = NOW.with_borrow_mut(|n| {
            if n.spent {
                return Some(refused());
            }
            if n.again.is_some() {
                return Some(Value::empty());
            }
            if let Some(&at) = n.open.get(&key) {
                n.back_to = n.back_to.min(at);
                n.cuts += 1;
                n.spent = n.cuts > CUTS;
                if circle.is_some() && circle != n.ordered {
                    n.again = Some(at);
                }
                return Some(Value::empty());
            }
            if let Some(v) = n.done.get(&(key, file, n.ordered)).filter(|_| keep) {
                return Some(v.clone());
            }
            if depth == DEEPEST || calc::held() > calc::MOST_HELD {
                n.spent = true;
                return Some(refused());
            }
            n.open.insert(key, depth);
            None
        });
        if let Some(v) = known {
            return v;
        }
        let _open = Open(key);
        let (mut v, mut to) = apart(|| calc::with_stack(&eval));
        let again = NOW.with_borrow_mut(|n| {
            let again = !n.spent && n.again == Some(depth);
            again.then(|| {
                n.again = None;
                std::mem::replace(&mut n.ordered, circle)
            })
        });
        if let Some(was) = again {
            (v, to) = apart(|| calc::with_stack(&eval));
            NOW.with_borrow_mut(|n| n.ordered = was);
        }
        NOW.with_borrow_mut(|n| {
            if n.spent {
                if depth == 0 && n.cuts > CUTS {
                    // (One per calculation that is asked for.)
                    n.lost.insert((db, table, field), self.data_stamp());
                }
                return refused();
            }
            // What came back to this one ends with it.
            if to >= depth && n.back_to >= depth {
                n.back_to = usize::MAX;
            }
            if keep && to >= depth && n.kept < KEPT {
                n.kept += ENTRY + size(&v);
                n.done.insert((key, file, n.ordered), v.clone());
            }
            v
        })
    }
}
