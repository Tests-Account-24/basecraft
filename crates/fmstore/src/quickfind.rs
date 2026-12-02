//! FND-07 v1.1: Quick Find in a file and in the runtime. The matching is
//! fmfind's [`fmfind::quick_find`].
//!
//! - **Layout setting** (§2.1): « Activer la recherche rapide » is on when
//!   bit `80` of byte 6 (0-based; the 7th byte, `08` → `88`, S02) of the
//!   layout's `F1` is clear: [`quick_find_enabled`]. [`set_quick_find`]
//!   writes `F1` of the entry and of its catalogue copy `04/01/07/<id>`
//!   together, the other bits kept (without a stored `F1`, LAY-07's
//!   default bytes, 🔸).
//! - **Field objects** (§2.1, S05): a field object is left out of Quick
//!   Find when field 8.1 (the « FieldObj flags », 32 by default) has bit
//!   [`QF_EXCLUDED`] (`8000`, 32 → 32800): [`field_quick_find`].
//!   [`set_field_quick_find`] writes 8.1 and the object flags' bit
//!   [`HAS_LOCAL`] (`00400000`, `30000000` → `30400000`) together. That
//!   bit is also LAY-04's « has local properties » and LAY-02's
//!   [`crate::layouts::HOLDS_OBJECTS`], so it is **set** whenever any of
//!   the three reasons holds and **cleared only when none does**: a field
//!   put back into Quick Find keeps it when the object has a local
//!   property other than 613, children or a portal (🔸 the rule is ours;
//!   [`crate::themes::set_object_style`] keeps it for an excluded field).
//!   The undo label of the change is « Formatage » (APP-04); nothing of
//!   it is stored.
//! - **« Réinitialiser la recherche rapide »**: [`quick_find_reset_enabled`]
//!   when some field object is excluded; [`reset_quick_find`] (after the
//!   [`RESET_PROMPT`] confirmation, *Oui*) includes every field object
//!   again except the locked ones the caller names (🔸 how a lock is
//!   stored is not specified, so it is not read from the file).
//! - **Step 150** *Exécuter une recherche rapide*: [`perform_quick_find`]
//!   builds it, the text a calculation in part `0000` with
//!   [`HAS_CALC`] (🔸 flags not observed). It searches the whole table
//!   through the front window's layout fields that are not excluded:
//!   local ones, and related ones through the relationship graph
//!   (FND-03). 0 replaces the found set; 400 (empty text) and 401 (no
//!   match) keep it (§2.4). A layout with Quick Find off still searches
//!   (§2.5, S07): the setting only hides the status-toolbar box.
//!
//! ponytail: unstored calculations read as stored here (see
//! [`crate::found`]).

use std::collections::BTreeMap;

use fmfind::{FindContext, RecordId, Table};

use super::{Calc, Hops, Runtime};
use crate::found::StoreTable;
use crate::layouts::{
    Block, F1_BASE, LAYOUTS, LayoutEntry, OBJ_FLAGS, Object, Value, edit_layout, knum, objects_of,
    record_slot, write_object_bytes,
};
use crate::records::RecordError;
use crate::scripts::{self, HAS_CALC, ScriptError, Step};
use crate::tables::{Author, HEADER, TableError, get, join};
use crate::themes::{HAS_LOCAL, ObjectStyle};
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

/// Field 8.1 bit: the field object is left out of Quick Find (S05).
pub const QF_EXCLUDED: u64 = 0x8000;

/// The *Réinitialiser la recherche rapide* confirmation (*Oui* / *Non*).
pub const RESET_PROMPT: &str = "Rétablir le paramètre de recherche rapide par défaut de toutes les rubriques de ce modèle ? (Les rubriques verrouillées ne peuvent pas être rétablies.)";

/// Whether object `o` is searched by Quick Find: false only for a field
/// object whose 8.1 has [`QF_EXCLUDED`].
pub fn field_quick_find(o: &Object) -> bool {
    o.field
        .as_ref()
        .and_then(|f| f.flags)
        .is_none_or(|f| f & QF_EXCLUDED == 0)
}

/// « Réinitialiser la recherche rapide » is enabled: some field object of
/// `objects` is excluded.
pub fn quick_find_reset_enabled(objects: &[Object]) -> bool {
    objects.iter().any(|o| !field_quick_find(o))
}

/// Writes `include` into the record of field object `o` (module notes);
/// `false` when nothing changes.
fn put_field_quick_find(block: &mut Block, o: &Object, include: bool) -> Result<bool, ScriptError> {
    let malformed = || ScriptError::Malformed("field object");
    let slot = record_slot(block, o.id).ok_or(TableError::NotFound(o.id))?;
    let mut r = Block::decode(slot).ok_or_else(malformed)?;
    let mut f = r.block(8).ok_or_else(malformed)?;
    let ff = f.int(1).unwrap_or(32);
    let ff = if include {
        ff & !QF_EXCLUDED
    } else {
        ff | QF_EXCLUDED
    };
    f.set(1, Value::Int(ff));
    r.set(8, Value::Bytes(f.encode()));
    let keep = !include
        || !o.children.is_empty()
        || o.portal.is_some()
        || ObjectStyle::of(&o.record).is_some_and(|s| s.has_local());
    let flags = r.int(3).unwrap_or(OBJ_FLAGS);
    let flags = if keep {
        flags | HAS_LOCAL
    } else {
        flags & !HAS_LOCAL
    };
    r.set(3, Value::Int(flags));
    let new = r.encode();
    let changed = *slot != new;
    *slot = new;
    Ok(changed)
}

/// Includes field object `object` of layout `layout` in Quick Find or
/// leaves it out (inspector *Données* › *Comportement*, module notes).
pub fn set_field_quick_find(
    file: &mut Vec<u8>,
    layout: u32,
    object: u32,
    include: bool,
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    edit_layout(file, layout, who, storage, |m, e| {
        let mut objs = objects_of(m, e)?;
        let o = objs
            .get(object)
            .ok_or(TableError::NotFound(object))?
            .clone();
        if o.field.is_none() {
            return Err(TableError::NotFound(object).into());
        }
        if put_field_quick_find(&mut objs.block, &o, include)? {
            write_object_bytes(m, e, &objs.block.encode())?;
        }
        Ok(())
    })
}

/// *Réinitialiser la recherche rapide*, answered *Oui*: every excluded
/// field object of `layout` is included again, except those in `locked`.
pub fn reset_quick_find(
    file: &mut Vec<u8>,
    layout: u32,
    locked: &[u32],
    who: Author<'_>,
    storage: Storage,
) -> Result<(), ScriptError> {
    edit_layout(file, layout, who, storage, |m, e| {
        let mut objs = objects_of(m, e)?;
        let mut changed = false;
        for o in &objs.objects.clone() {
            if !field_quick_find(o) && !locked.contains(&o.id) {
                changed |= put_field_quick_find(&mut objs.block, o, true)?;
            }
        }
        if changed {
            write_object_bytes(m, e, &objs.block.encode())?;
        }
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
        let table = self.window().record.table;
        let st = StoreTable::read(&self.file, table, self.locale)?;
        let occs = crate::occurrences::read_occurrences(&self.file).unwrap_or_default();
        let home = self.context_occurrence();
        let mut fields = Vec::new();
        let mut ctx = Related {
            rt: self,
            tables: BTreeMap::new(),
        };
        if layout.is_some() {
            for o in self.layout_objects().map(|o| o.objects).unwrap_or_default() {
                let Some(f) = o.field.as_ref().filter(|_| field_quick_find(&o)) else {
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
