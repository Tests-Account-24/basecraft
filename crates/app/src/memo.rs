//! What drawing works out from the data and keeps until it changes: on a
//! file of tens of thousands of records, matching a portal, listing a
//! value list or summing a column again on every frame is what makes the
//! window slow. Everything here is dropped as soon as a record or a
//! global is written ([`engine::Database::data_stamp`]).
//!
//! ponytail: values calculated from the clock or from Get functions are
//! not tracked (a portal filter using them is never kept); they follow at
//! the next change.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use engine::{Database, Order, Summaries};
use fmp12::layouts::{Layout, LayoutObject, Part};

use crate::{Doc, Globals};

/// Related records by (from occurrence, record, to occurrence).
type RelatedSets = BTreeMap<(u32, usize, u32), Vec<usize>>;

/// The values of a value list, what a drop-down list shows for each (its
/// second field's value when it shows that field only), the longest of
/// these, and what a pop-up menu shows for each.
pub(crate) type Items = Rc<(Vec<String>, Vec<String>, String, Vec<String>)>;

/// What a pop-up menu, checkboxes and radio buttons show for a value list's
/// values ([`Database::value_list_texts`]); a value not in it, as it is.
pub(crate) type Texts = Rc<BTreeMap<String, String>>;

/// [`Database::value_list_record`].
type Start = Option<(u32, usize)>;

#[derive(Default)]
pub(crate) struct Memo {
    kept: RefCell<Kept>,
    /// The data's stamp and [`crate::data_fingerprint`].
    print: Cell<Option<(u64, u64)>>,
    /// [`Doc::drop_items`]'s, by editor, and the record they start from.
    dropped: RefCell<Option<(eframe::egui::Id, Start, Items)>>,
}

#[derive(Default)]
struct Kept {
    /// The formats values are shown in: the *Use System Formats* state and
    /// the system's locale.
    formats: Option<(bool, calc::Locale)>,
    /// The data's stamp, whether a full-access script's step ran: it
    /// sees more than the account ([`engine::Access::elevated`]), and the
    /// layout, which may show less ([`engine::Access::layout`]).
    stamp: (u64, bool, Option<u32>),
    /// Who all this was made for: another account sees other values.
    session: Option<fmp12::security::Session>,
    globals: Globals,
    lists: Lists,
    related: RelatedSets,
    /// By value list and, for one of related values only, the record it
    /// starts from.
    items: BTreeMap<(u32, Start), Items>,
    texts: BTreeMap<(u32, Start), Texts>,
    completions: Option<((u32, u32, String), Vec<String>)>,
    /// By portal object, from, record, to.
    portals: HashMap<(u64, u32, usize, u32), Portal>,
    shown: Option<Rc<Shown>>,
}

/// The value lists' definitions and other files' items.
type Lists = (
    Vec<fmp12::valuelists::ValueList>,
    BTreeMap<(u32, u32), Vec<String>>,
);

/// A portal's rows, and what they were made from.
struct Portal {
    object: LayoutObject,
    found: Vec<usize>,
    rows: Vec<usize>,
}

/// List view's flow ([`crate::list_flow`]).
pub(crate) type Flow = Rc<(f64, Vec<usize>, Vec<(usize, usize, f64)>)>;

/// What depends on the found set on screen, and its sort.
#[derive(Default)]
pub(crate) struct Shown {
    table: u32,
    found: Vec<usize>,
    sort: Vec<(u32, Order)>,
    pub(crate) sums: Summaries,
    /// Table view's totals, by field.
    pub(crate) totals: RefCell<BTreeMap<u32, String>>,
    flow: RefCell<Option<(u64, Vec<Part>, Flow)>>,
    pages: RefCell<Option<(Drawn, Rc<Vec<print::Page>>)>>,
    /// The page Preview shows.
    pub(crate) sheet: RefCell<crate::preview::Sheet>,
}

/// What pages are laid out from: the layout, its theme, the paper.
type Drawn = (Layout, Option<fmp12::theme::Theme>, print::Paper);

impl Kept {
    /// What the `$$` variables change goes when they did.
    fn see_globals(&mut self, db: &Database) {
        if self.globals != db.windows.globals {
            self.globals = db.windows.globals.clone();
            self.portals.clear();
            self.shown = None;
        }
    }
}

impl Memo {
    /// [`crate::data_fingerprint`], hashed only when a record or a global
    /// was written since the last time.
    pub(crate) fn fingerprint(&self, db: &Database) -> u64 {
        let stamp = db.data_stamp();
        if let Some((s, print)) = self.print.get()
            && s == stamp
        {
            return print;
        }
        let print = crate::data_fingerprint(db);
        self.print.set(Some((stamp, print)));
        print
    }

    /// `f` on what is kept for the data as it is now.
    fn now<R>(&self, db: &Database, f: impl FnOnce(&mut Kept) -> R) -> R {
        let mut k = self.kept.borrow_mut();
        let stamp = (db.data_stamp(), db.access.elevated, db.access.layout);
        let formats = Some((
            calc::functions::use_system_formats().0,
            calc::functions::system_locale(),
        ));
        // A script may log in again between two frames.
        if k.stamp != stamp || k.formats != formats || k.session != db.access.session {
            *k = Kept {
                formats,
                stamp,
                session: db.access.session.clone(),
                globals: std::mem::take(&mut k.globals),
                lists: std::mem::take(&mut k.lists),
                ..Default::default()
            };
        }
        f(&mut k)
    }

    /// Before each frame: what a `$$` variable or a value list's
    /// definition changes goes too.
    pub(crate) fn refresh(&self, db: &Database) {
        self.now(db, |k| {
            k.see_globals(db);
            if k.lists.0 != db.value_lists || k.lists.1 != db.external_lists {
                k.lists = (db.value_lists.clone(), db.external_lists.clone());
                k.items.clear();
                k.texts.clear();
                k.shown = None;
            }
        });
    }
}

impl Doc {
    /// [`Database::related`] for drawing ([`Database::drawn_from`]).
    pub(crate) fn related(&self, from: u32, record: usize, to: u32) -> Vec<usize> {
        let (from, record) = self.db.drawn_from(from, record, to);
        let (memo, key) = (&self.related_cache, (from, record, to));
        if let Some(v) = memo.now(&self.db, |k| k.related.get(&key).cloned()) {
            return v;
        }
        let v = self.db.related(from, record, to);
        memo.now(&self.db, |k| k.related.insert(key, v.clone()));
        v
    }

    /// Value list `id`'s [`Items`], for drawing on record `at`
    /// (occurrence, record) of the layout or a portal row, none in a find
    /// request ([`Database::value_list_record`]).
    pub(crate) fn list_items(&self, id: u32, at: Option<(u32, usize)>) -> Items {
        let memo = &self.related_cache;
        let at = self.db.value_list_record(id, at);
        if let Some(v) = memo.now(&self.db, |k| k.items.get(&(id, at)).cloned()) {
            return v;
        }
        let (only, texts) = (self.db.shows_second_only(id), self.list_texts(id, at));
        let (mut values, mut labels, mut menu) = (Vec::new(), Vec::new(), Vec::new());
        // Each row's own text: the same value may come back for another
        // value of the second field (SCH-06 §2.3).
        for (v, second) in self.db.value_list_rows(id, at) {
            let text = match second {
                Some(s) if only || v.is_empty() => s,
                Some(s) => format!("{v} {s}"),
                None => texts.get(&v).unwrap_or(&v).clone(),
            };
            labels.push(if only { text.clone() } else { v.clone() });
            menu.push(text);
            values.push(v);
        }
        let longest = labels.iter().max_by_key(|s| s.chars().count()).cloned();
        let v = Rc::new((values, labels, longest.unwrap_or_default(), menu));
        memo.now(&self.db, |k| k.items.insert((id, at), v.clone()));
        v
    }

    /// What fields with value list `id` show for its values, on record `at`
    /// ([`Doc::list_items`]).
    pub(crate) fn list_texts(&self, id: u32, at: Option<(u32, usize)>) -> Texts {
        let memo = &self.related_cache;
        let at = self.db.value_list_record(id, at);
        if let Some(v) = memo.now(&self.db, |k| k.texts.get(&(id, at)).cloned()) {
            return v;
        }
        let v = Rc::new(self.db.value_list_texts(id, at).unwrap_or_default());
        memo.now(&self.db, |k| k.texts.insert((id, at), v.clone()));
        v
    }

    /// The items of the drop-down list `id` under editor `edit`, on record
    /// `at` ([`Doc::list_items`]): read when it opens and kept while it is
    /// `open` (the text being typed is in the record, not in its list).
    pub(crate) fn drop_items(
        &self,
        edit: eframe::egui::Id,
        (id, at): (u32, Option<(u32, usize)>),
        open: bool,
    ) -> Items {
        // (A creation row's editor is the same one on every record.)
        let from = self.db.value_list_record(id, at);
        let mut kept = self.related_cache.dropped.borrow_mut();
        let mine = kept.as_ref().filter(|k| k.0 == edit);
        let mine = mine.map(|k| (k.1, k.2.clone()));
        match (open, mine) {
            (true, Some((f, items))) if f == from => items,
            (true, _) => {
                let items = self.list_items(id, at);
                *kept = Some((edit, from, items.clone()));
                items
            }
            (false, mine) => {
                if mine.is_some() {
                    *kept = None;
                }
                Items::default()
            }
        }
    }

    /// [`Database::completions`] for drawing.
    pub(crate) fn completions(&self, table: u32, field: u32, prefix: &str) -> Vec<String> {
        let (memo, key) = (&self.related_cache, (table, field, prefix.to_string()));
        let known = memo.now(&self.db, |k| {
            let c = k.completions.as_ref().filter(|c| c.0 == key);
            c.map(|c| c.1.clone())
        });
        known.unwrap_or_else(|| {
            let v = self.db.completions(table, field, prefix);
            memo.now(&self.db, |k| k.completions = Some((key, v.clone())));
            v
        })
    }

    /// A portal's rows: `make`'s, unless they are known for `o` and the
    /// found set `found` (of a portal on the layout's own occurrence).
    pub(crate) fn portal(
        &self,
        o: &LayoutObject,
        (from, record, to): (u32, usize, u32),
        found: &[usize],
        make: impl FnOnce() -> Vec<usize>,
    ) -> Vec<usize> {
        let (memo, key) = (&self.related_cache, (o.id, from, record, to));
        let known = memo.now(&self.db, |k| {
            // A script may ask between two frames, its `$$` just set.
            k.see_globals(&self.db);
            let p = k.portals.get(&key);
            p.filter(|p| p.object == *o && p.found == found)
                .map(|p| p.rows.clone())
        });
        known.unwrap_or_else(|| {
            let rows = make();
            let p = Portal {
                object: o.clone(),
                found: found.to_vec(),
                rows: rows.clone(),
            };
            memo.now(&self.db, |k| k.portals.insert(key, p));
            rows
        })
    }

    /// What is kept for the found set `found` of `table` in its sort.
    pub(crate) fn shown(&self, table: u32, found: &[usize], sort: &[(u32, Order)]) -> Rc<Shown> {
        self.related_cache.now(&self.db, |k| {
            if let Some(s) = &k.shown
                && (s.table, s.found.as_slice(), s.sort.as_slice()) == (table, found, sort)
            {
                return s.clone();
            }
            let s = Rc::new(Shown {
                table,
                found: found.to_vec(),
                sort: sort.to_vec(),
                ..Default::default()
            });
            k.shown = Some(s.clone());
            s
        })
    }
}

impl Shown {
    /// [`crate::list_flow`] of this found set, `sort` its fields.
    pub(crate) fn flow(&self, db: &Database, layout: &Layout, sort: &[u32]) -> Flow {
        if let Some((to, parts, f)) = &*self.flow.borrow()
            && (*to, parts) == (layout.table_occurrence, &layout.parts)
        {
            return f.clone();
        }
        let f = Rc::new(crate::list_flow(db, layout, &self.found, sort));
        let kept = (layout.table_occurrence, layout.parts.clone(), f.clone());
        *self.flow.borrow_mut() = Some(kept);
        f
    }

    /// [`print::paginate`] of this found set.
    pub(crate) fn pages(
        &self,
        db: &Database,
        layout: &Layout,
        paper: &print::Paper,
    ) -> Rc<Vec<print::Page>> {
        let theme = db.themes.iter().find(|t| t.number == layout.theme);
        if let Some(((l, t, p), pages)) = &*self.pages.borrow()
            && (l, t.as_ref(), p) == (layout, theme, paper)
        {
            return pages.clone();
        }
        let pages = Rc::new(print::paginate(db, layout, &self.found, &self.sort, paper));
        *self.pages.borrow_mut() = Some(((layout.clone(), theme.cloned(), *paper), pages.clone()));
        pages
    }
}
