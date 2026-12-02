//! FND-07 v1.0: Quick Find in a file and in the runtime. The matching is
//! fmfind's [`fmfind::quick_find`].
//!
//! - **Layout setting** (§2.1): « Activer la recherche rapide » is on when
//!   bit `80` of byte 6 (0-based; the 7th byte, `08` → `88`, S02) of the
//!   layout's `F1` is clear: [`quick_find_enabled`]. [`set_quick_find`]
//!   writes `F1` of the entry and of its catalogue copy `04/01/07/<id>`
//!   together, the other bits kept (without a stored `F1`, LAY-07's
//!   default bytes, 🔸).
//! - **Field objects:** every field object is a quick-find field (§2.1,
//!   all had `quickFind="1"`). How an object is excluded, and where that
//!   is stored, is 🔸: [`Runtime::quick_find_excluded`] holds the
//!   excluded (layout, object) pairs **in memory only**; nothing is read
//!   from or written to the file.
//! - **Step 150** *Exécuter une recherche rapide*: [`perform_quick_find`]
//!   builds it, the text a calculation in part `0000` with
//!   [`HAS_CALC`] (🔸 flags not observed). It searches the whole table
//!   through the front window's layout fields: local ones, and related
//!   ones through the relationship graph (FND-03). 0 replaces the found
//!   set; 400 (empty text) and 401 (no match) keep it (§2.4). A layout
//!   with Quick Find off gives 400 (🔸 §5, not observed).
//!
//! ponytail: unstored calculations read as stored here (see
//! [`crate::found`]).

use std::collections::BTreeMap;

use fmfind::{FindContext, RecordId, Table};

use super::{Calc, EMPTY_REQUEST, Hops, Runtime};
use crate::found::StoreTable;
use crate::layouts::{F1_BASE, LAYOUTS, LayoutEntry, edit_layout, knum, read_layouts};
use crate::records::RecordError;
use crate::scripts::{self, HAS_CALC, ScriptError, Step};
use crate::tables::{Author, HEADER, get, join};
use crate::tree::ItemKey;
use crate::update::Layout as Storage;

/// *Exécuter une recherche rapide*.
pub const PERFORM_QUICK_FIND: u16 = 150;

/// `F1` byte 6 (0-based): Quick Find off.
const OFF: u64 = 0x80 << 8;

/// Perform Quick Find [`text`].
pub fn perform_quick_find(text: scripts::Calc) -> Step {
    Step {
        code: PERFORM_QUICK_FIND,
        enabled: true,
        flags: HAS_CALC,
        parts: BTreeMap::from([(
            0,
            scripts::Part {
                calc: Some(text),
                ..scripts::Part::default()
            },
        )]),
        ..Step::default()
    }
}

/// « Activer la recherche rapide » of a layout's `F1` (absent: on).
pub fn quick_find_enabled(entry: &LayoutEntry) -> bool {
    entry.f1 & OFF == 0
}

/// Turns Quick Find of layout `id` on or off.
pub fn set_quick_find(
    file: &mut Vec<u8>,
    id: u32,
    on: bool,
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    let summary = join(&[vec![LAYOUTS]], &[&[HEADER], &[0x07], &knum(id)?]);
    edit_layout(file, id, who, storage, |m, e| {
        let stored = |at: &[Vec<u8>]| {
            get(m, join(at, &[&[0xF1]]))
                .and_then(|v| Some(u64::from_be_bytes(v.as_slice().try_into().ok()?)))
        };
        let old = stored(e).or_else(|| stored(&summary)).unwrap_or(F1_BASE);
        let v = if on { old & !OFF } else { old | OFF };
        let v = v.to_be_bytes().to_vec();
        m.insert(ItemKey::value(join(e, &[&[0xF1]])), v.clone());
        m.insert(ItemKey::value(join(&summary, &[&[0xF1]])), v);
        Ok(())
    })
}

/// The related occurrences of a quick find, named by their id.
struct Related<'a> {
    rt: &'a Runtime,
    /// Occurrence id → its route from the layout's occurrence and table.
    tables: BTreeMap<String, (Option<Hops>, StoreTable)>,
}

impl FindContext for Related<'_> {
    fn occurrence(&self, occurrence: &str) -> Option<&dyn Table> {
        self.tables.get(occurrence).map(|(_, t)| t as &dyn Table)
    }
    fn related(&self, record: RecordId, occurrence: &str) -> Vec<RecordId> {
        let (Some((Some(h), _)), Ok(id)) = (self.tables.get(occurrence), u32::try_from(record))
        else {
            return Vec::new();
        };
        self.rt
            .follow_hops(h, &[id])
            .map(|ids| ids.into_iter().map(RecordId::from).collect())
            .unwrap_or_default()
    }
}

impl Runtime {
    /// Step 150 (module notes).
    pub(super) fn quick_find(
        &mut self,
        step: &Step,
        calc: &mut dyn Calc,
    ) -> Result<u16, RecordError> {
        let text = match self.eval(step, 0, calc) {
            Some(Ok(v)) => calc.text(&v),
            Some(Err(c)) => return Ok(c),
            None => String::new(),
        };
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let layout = self.window().layout;
        let on = layout
            .and_then(|l| read_layouts(&self.file).ok()?.remove(&l))
            .is_none_or(|e| quick_find_enabled(&e));
        if !on {
            return Ok(EMPTY_REQUEST);
        }
        let table = self.window().record.table;
        let st = StoreTable::read(&self.file, table, self.locale)?;
        let occs = crate::occurrences::read_occurrences(&self.file).unwrap_or_default();
        let home = self.context_occurrence();
        let mut fields = Vec::new();
        let mut ctx = Related {
            rt: self,
            tables: BTreeMap::new(),
        };
        if let Some(l) = layout {
            for o in self.layout_objects().map(|o| o.objects).unwrap_or_default() {
                let Some(f) = o
                    .field
                    .filter(|_| !self.quick_find_excluded.contains(&(l, o.id)))
                else {
                    continue;
                };
                let Some(def) = occs.get(&f.field.occurrence).and_then(|o| o.def.as_ref()) else {
                    continue;
                };
                if def.source != 0 {
                    continue;
                }
                if Some(f.field.occurrence) == home {
                    if let Some(n) = st.name(f.field.field) {
                        fields.push(n.to_string());
                    }
                    continue;
                }
                let key = f.field.occurrence.to_string();
                if !ctx.tables.contains_key(&key) {
                    let t = StoreTable::read(&self.file, def.table, self.locale)?;
                    ctx.tables
                        .insert(key.clone(), (self.hops(f.field.occurrence), t));
                }
                if let Some(n) = ctx.tables[&key].1.name(f.field.field) {
                    fields.push(format!("{key}::{n}"));
                }
            }
        }
        let names: Vec<&str> = fields.iter().map(String::as_str).collect();
        let today = (self.clock)().today;
        let r = fmfind::quick_find(&st, &ctx, &names, &text, today);
        match r {
            Ok(ids) => {
                let n = self.windows.len() - 1;
                self.windows[n].found.replace(ids);
                self.follow();
                Ok(0)
            }
            Err(e) => Ok(e.code()),
        }
    }
}
