//! Leaving the record being edited. An action that has to commit it
//! (another record, mode, layout or window, a script…) may raise the save
//! alert, then the validation alert: it is kept in [`App::leaving`] and
//! done, or dropped, according to the answers (FileMaker 26). The edit a
//! window left open keeps while another window is worked in is here too.

use crate::*;

/// An action to do again once the record is left.
pub(crate) type Again = Box<dyn FnOnce(&mut App)>;

/// A field left by Tab: its object, the next one and the portal row of
/// both when it is the same.
pub(crate) type Tabbed = (u64, u64, Option<usize>);

/// The record a background window has open, uncommitted. The database has
/// its committed values meanwhile: finds, scripts, the other windows and
/// the file see those.
pub(crate) struct Parked {
    /// [`script::Window::id`].
    window: u32,
    table: u32,
    typed: engine::Record,
    was: engine::Record,
    /// A new record nobody typed in: there as it is.
    new: bool,
}

/// What an alert's answer goes back to, once no alert is open: a field
/// object, its portal row, and its editor when it was not really left.
type Back = (u64, Option<usize>, Option<egui::Id>);

#[derive(Default)]
pub(crate) struct State {
    pub again: Option<Again>,
    /// The fields the validation alert is about: table, record id, field.
    at_fault: Vec<(u32, u32, u32)>,
    /// The alert came from Tab: nothing is committed.
    tabbed: Option<Tabbed>,
    pub back: Option<Back>,
    /// The field object to go back to, whose value was not accepted.
    pub still: Option<u64>,
    /// The field a shortcut left: active again where the shortcut goes.
    pub was_in: Option<u64>,
    /// An alert that stopped quitting was answered: quit again.
    pub quit: bool,
    /// The "pre" triggers whose event may happen: not run again while the
    /// action they held back is done again.
    pub passed: Vec<triggers::Fired>,
    /// What a held back event's False does.
    pub refused: Option<Again>,
    /// The button step, script and shortcut that made the user leave the
    /// field whose trigger waits.
    pub clicked: (Option<fmp12::scripts::Step>, Option<u32>),
    pub shortcut: Option<(u32, Vec<egui::Event>)>,
    /// Keystrokes a trigger held back, for the editor that had the focus.
    pub replay: Option<(Option<egui::Id>, Vec<egui::Event>)>,
    /// The window ([`script::Window::id`]) whose background was clicked: its
    /// record is committed after the events of the field left.
    pub background: Option<u32>,
    parked: Vec<Parked>,
}

fn record_of(app: &App, t: u32, r: usize) -> Option<&engine::Record> {
    app.doc.as_ref()?.db.table(t)?.records.get(r)
}

/// The value keys in which `a` and `b` differ.
fn differing(a: &engine::Record, b: &engine::Record) -> Vec<u32> {
    let text = |r: &engine::Record, k: &u32| r.values.get(k).cloned().unwrap_or_default();
    let keys: std::collections::BTreeSet<u32> = [&a.values, &b.values]
        .into_iter()
        .flat_map(|v| v.keys().copied())
        .chain(
            [&a.styles, &b.styles]
                .into_iter()
                .flat_map(|s| s.keys().copied()),
        )
        .collect();
    let differ = |k: &u32| text(a, k) != text(b, k) || a.styles.get(k) != b.styles.get(k);
    keys.into_iter().filter(differ).collect()
}

/// `to` takes the values and styles of `from` in `keys`.
fn copy_values(to: &mut engine::Record, from: &engine::Record, keys: &[u32]) {
    for k in keys {
        match from.values.get(k) {
            Some(v) => drop(to.values.insert(*k, v.clone())),
            None => drop(to.values.remove(k)),
        }
        match from.styles.get(k) {
            Some(s) => drop(to.styles.insert(*k, s.clone())),
            None => drop(to.styles.remove(k)),
        }
    }
}

impl App {
    /// The save alert or a validation alert waits for its answer.
    pub(crate) fn asking(&self) -> bool {
        self.m5.ask_save || self.alert.is_some()
    }

    /// `ok` is what a commit or a "pre" trigger gave. When an alert says
    /// why not, or the trigger's script waits, `again` is done once it is
    /// answered: the whole action from its start, whose commit then has
    /// nothing left to do.
    pub(crate) fn or_later(&mut self, ok: bool, again: impl FnOnce(&mut App) + 'static) -> bool {
        if !ok && (self.asking() || self.pre_runs()) && self.leaving.again.is_none() {
            self.leaving.again = Some(Box::new(again));
        }
        ok
    }

    /// [`App::commit`] for an action: false, it is not done now
    /// ([`Self::or_later`]).
    pub(crate) fn commit_then(&mut self, again: impl FnOnce(&mut App) + 'static) -> bool {
        let ok = self.commit();
        self.or_later(ok, again)
    }

    /// The record was left (`ok`): the action kept is done. Refused, it
    /// waits for the next alert, or is dropped when none came.
    pub(crate) fn go_on(&mut self, ok: bool) {
        if ok {
            if let Some(f) = self.leaving.again.take() {
                f(self);
            }
        } else if !self.asking() && !self.pre_runs() {
            self.leaving.again = None;
        }
    }

    /// The user stays in the record: the field he was in, or the one at
    /// `fault`, is active again and the action is dropped.
    fn stay(&mut self, ctx: &egui::Context, fault: bool) {
        windows::forget_closing();
        self.leaving.again = None;
        self.leaving.was_in = None;
        let at = |id: egui::Id| ctx.data(|d| d.get_temp::<(egui::Id, Option<usize>)>(id));
        let exit = |o: u64| at(egui::Id::NULL.with(("bc_exit", o)));
        let mut back = self.m8.focus.map(|o| (o, exit(o)));
        if fault && let Some(&(t, id, f)) = self.leaving.at_fault.first() {
            let record = self.layout_record();
            let d = self.doc.as_ref();
            let on = |o: &fmp12::layouts::LayoutObject| {
                o.kind == 1
                    && o.field.is_some_and(|(to, x, _)| {
                        x as u32 == f
                            && d.and_then(|d| d.db.table_of((to & 0xFFF) as u32))
                                .is_some_and(|x| x.id == t)
                    })
            };
            let l = d.and_then(|d| d.layouts.get(self.layout));
            let objects = l.map_or(&[][..], |l| &l.objects);
            let here = |o: &u64| objects.iter().any(|x| x.id == *o && on(x));
            let o = self.m8.focus.filter(here);
            if let Some(o) = o.or_else(|| Some(objects.iter().find(|o| on(o))?.id)) {
                let r = d.and_then(|d| records::index_of(&d.db, t, id));
                let at = r.map(|r| (t, r));
                // The row left when it shows that record, else the first
                // one that does.
                let own = record.map(|x| x.1);
                let shows = |row| self.field_owner(own, o, row) == at;
                let left = exit(o).filter(|e| shows(e.1));
                let row = r.filter(|_| !shows(None) && shows(r));
                back = Some((o, left));
                if left.is_none() {
                    self.leaving.back = Some((o, row, None));
                    return;
                }
            }
        }
        let Some((o, left)) = back else { return };
        if fault {
            // Left again without a change, it is asked about again.
            type Left = (egui::Id, egui::Id, Option<usize>);
            let v = egui::Id::NULL.with(("bc_validate", o));
            if let Some((_, m, _)) = ctx.data(|d| d.get_temp::<Left>(v)) {
                ctx.data_mut(|d| d.insert_temp(m, true));
            }
        }
        self.leaving.back = left.map(|(edit, row)| (o, row, Some(edit)));
    }

    /// Gives the focus an answer asked for ([`Self::stay`]); egui gives a
    /// field none while an alert is the top layer.
    pub(crate) fn back_in_field(&mut self, ctx: &egui::Context) {
        if self.asking() || self.pre_runs() {
            return;
        }
        // An alert taken away without an answer.
        self.leaving.again = None;
        if ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        if let Some(held) = self.leaving.shortcut.take() {
            self.edits.held = Some(held);
        }
        let Some((o, row, edit)) = self.leaving.back.take() else {
            return;
        };
        if self.leaving.still.take() == Some(o) {
            self.still_modified(ctx, o);
        }
        match edit {
            Some(edit) if ctx.memory(|m| m.has_focus(edit)) => self.objs.focus = Some(o),
            Some(edit) => self.keep_field(ctx, o, edit, row),
            None => {
                self.objs.focus = Some(o);
                ctx.data_mut(|d| {
                    d.insert_temp(objects::focus_id(), o);
                    match row {
                        Some(r) => drop(d.insert_temp(objects::focus_row_id(), r)),
                        None => drop(d.remove_temp::<usize>(objects::focus_row_id())),
                    }
                });
            }
        }
        ctx.request_repaint();
    }

    /// The record is reverted, OnRecordRevert runs on it, then the action
    /// kept is done, unless the script opened a record.
    fn revert_and_go_on(&mut self) {
        // (Behind a paused script it may run too: that one is not it.)
        let (free, held) = (self.active.is_none(), self.held.len());
        self.revert_record();
        for _ in 0..self.trigger_queue.len() {
            self.run_triggers();
        }
        if (free || self.held.len() > held)
            && self.leaving.again.is_some()
            && let Some(a) = self.active.as_mut()
        {
            // The script asks something: the action waits for its end.
            a.pre.get_or_insert((event::RECORD_REVERT, None));
            return;
        }
        self.go_on(self.editing.is_none());
    }

    /// The save alert's answer: 0 Don't Save, 1 Save, 2 Cancel.
    pub(crate) fn save_answer(&mut self, ctx: &egui::Context, i: usize) {
        match i {
            1 => {
                let ok = self.commit_record();
                self.go_on(ok);
            }
            0 => self.revert_and_go_on(),
            _ => self.stay(ctx, false),
        }
    }

    /// Notes the fields `errs` (table, record) of a validation alert.
    pub(crate) fn note_faults(&mut self, errs: &[(u32, usize, engine::Invalid)]) {
        let id = |t, r| record_of(self, t, r).map(|x| x.id);
        let faults = errs
            .iter()
            .filter_map(|(t, r, e)| Some((*t, id(*t, *r)?, e.field)));
        self.leaving.at_fault = faults.collect();
    }

    /// The fields at fault that differ from their value before the edit,
    /// with that value: (table, record, key, value).
    fn faulty_edits(&self) -> Vec<(u32, usize, engine::Record, Vec<u32>)> {
        let find = |&(t, id, f): &(u32, u32, u32)| {
            let r = records::index_of(&self.doc.as_ref()?.db, t, id)?;
            let own = self
                .m5
                .snapshot
                .as_ref()
                .filter(|s| s.2.id == id && s.0 == t);
            let line = self.m8.lines.iter().find(|l| (l.0, l.1) == (t, id));
            let was = own.map(|s| &s.2).or(line.and_then(|l| l.2.as_ref()))?;
            let mut keys = differing(record_of(self, t, r)?, was);
            keys.retain(|k| engine::split_rep_key(*k).0 == f);
            (!keys.is_empty()).then(|| (t, r, was.clone(), keys))
        };
        self.leaving.at_fault.iter().filter_map(find).collect()
    }

    /// The validation alert (VIS-57: 293 × 145 px): « Rétablir la
    /// rubrique » on the left, Oui (leave the value) and Non (back to the
    /// field), or OK alone when the value may not stay. A field at fault
    /// that this edit did not change has nothing to go back to: the record
    /// is reverted instead.
    pub(crate) fn validation_alert(&mut self, ctx: &egui::Context) {
        let Some((msg, can_override)) = self.alert.clone() else {
            return;
        };
        let edits = self.faulty_edits();
        let label = match edits.is_empty() {
            true => tr("Revert Record"),
            false => tr("Revert Field"),
        };
        let mut buttons = vec![(label, [11.0, 115.0, 137.0, 22.0])];
        let no = [224.0, 115.0, 60.0, 22.0];
        if can_override {
            buttons.push((tr("Yes"), [157.0, 115.0, 60.0, 22.0]));
            buttons.push((tr("No"), no));
        } else {
            buttons.push(("OK", no));
        }
        let text = (msg.as_str(), [61.0, 42.0]);
        let hit = wpf::alert(ctx, "validation", [293.0, 145.0], text, None, &buttons);
        let Some(i) = hit else { return };
        self.alert = None;
        let tabbed = self.leaving.tabbed.take();
        match i {
            0 if edits.is_empty() => {
                self.revert_and_go_on();
                return;
            }
            0 => {
                let Some(d) = self.doc.as_mut() else { return };
                for (t, r, was, keys) in &edits {
                    let old = |k: &u32| (*k, was.values.get(k).cloned().unwrap_or_default());
                    // As typed again: lookups and calculations follow.
                    d.db.revert_typed(*t, *r, &keys.iter().map(old).collect::<Vec<_>>());
                    if let Some(x) = d.db.table_mut(*t, *r).and_then(|t| t.records.get_mut(*r)) {
                        copy_values(x, was, keys);
                    }
                }
            }
            1 if can_override => {}
            _ => return self.stay(ctx, true),
        }
        // Left by Tab: the next field, the record still open.
        if let Some((o, next, row)) = tabbed {
            self.obj_events.push((o, event::OBJECT_SAVE));
            self.obj_events.push((o, event::OBJECT_EXIT));
            self.leaving.back = Some((next, row, None));
            return;
        }
        let ok = match (self.editing, i) {
            (Some(_), 0) => self.commit_checked(),
            (Some((t, r)), _) => self.finish_commit(t, r),
            (None, 0) => self.commit_foreign(),
            (None, _) => self.save_foreign(),
        };
        self.go_on(ok);
    }

    /// Table and record field object `o` shows with the layout on record
    /// `own`, in its portal's row on record `row` (`None`: on `own` too).
    fn field_owner(&self, own: Option<usize>, o: u64, row: Option<usize>) -> Option<(u32, usize)> {
        let d = self.doc.as_ref()?;
        let l = d.layouts.get(self.layout)?;
        let of = |id: u64| l.objects.iter().find(|x| x.id == id);
        let o = of(o)?;
        let portal = std::iter::successors(Some(o), |x| of(x.parent?)).find_map(|x| x.portal);
        let lto = (l.table_occurrence & 0xFFF) as u32;
        let to = portal.map_or(lto, |p| (p.0 & 0xFFF) as u32);
        let table = d.db.table_of(to)?.id;
        let record = own;
        let own = own.filter(|_| d.db.table_of(lto).is_some_and(|x| x.id == table));
        let rec = if portal.is_some() { row.or(own) } else { own };
        d.db.windows.drawn.set((lto, record), (to, rec));
        let shown = crate::owner_of(d, o, table, to, rec);
        d.db.windows.drawn.clear();
        shown.and_then(|(t, r)| Some((t, r?)))
    }

    /// Field object `o`, changed, was left by Tab: its value is validated
    /// at once (FileMaker 26). False with the alert, the field active.
    // ponytail: a validation calculation waits for the commit, since it can
    // depend on fields not entered yet; not observed in FileMaker.
    pub(crate) fn tab_valid(&mut self, ctx: &egui::Context, o: u64) -> bool {
        let Some(tabbed) = self.objs.left.take_if(|l| l.0 == o) else {
            return true;
        };
        type Left = (egui::Id, egui::Id, Option<usize>);
        let v = egui::Id::NULL.with(("bc_validate", o));
        let row = ctx.data(|d| d.get_temp::<Left>(v)).and_then(|l| l.2);
        let own = self.current_record();
        let at = self.field_owner(own, o, row);
        let Some(d) = self.doc.as_ref() else {
            return true;
        };
        let l = d.layouts.get(self.layout);
        let field = l.and_then(|l| l.objects.iter().find(|x| x.id == o)?.field);
        let (Some((_, f, _)), Some((t, r))) = (field, at) else {
            return true;
        };
        // The commit gives a new record's serial number on commit.
        let serial = |f: &engine::Field| f.def.store_options().serial_on_commit();
        let given =
            d.db.table(t)
                .and_then(|x| x.field(f as u32))
                .is_some_and(serial);
        if given && self.created == Some((t, r)) {
            return true;
        }
        let mut errs = d.db.validate(t, r);
        errs.retain(|e| e.field == f as u32 && e.rule != engine::Rule::Calculation);
        if errs.is_empty() {
            return true;
        }
        let errs: Vec<_> = errs.into_iter().map(|e| (t, r, e)).collect();
        self.invalid(&errs);
        self.leaving.tabbed = Some(tabbed);
        self.leaving.back = None;
        // The next field was not entered: nothing leaves it.
        if let Some(f) = toolbar::last_focus(ctx) {
            ctx.data_mut(|d| d.remove_temp::<String>(f.id.with("before")));
            ctx.memory_mut(|m| m.surrender_focus(f.id));
        }
        false
    }

    /// Whether what the user starts, script `id` or button `step`, has a
    /// step that commits or reverts the record itself: the save alert does
    /// not come before it.
    // ponytail: FileMaker asks at the step that leaves the record, ours
    // before the script; sub-scripts are not looked into.
    pub(crate) fn settles_record(
        &self,
        id: Option<u32>,
        step: Option<&fmp12::scripts::Step>,
    ) -> bool {
        use fmp12::scripts::{StepParams, id as sid};
        let settles = |s: &fmp12::scripts::Step| matches!(s.id, sid::COMMIT | sid::REVERT_RECORD);
        let id = id.or(match step.map(|s| &s.params) {
            Some(StepParams::PerformScript { script, .. }) => *script,
            _ => None,
        });
        let scripts = self.engine.iter().flat_map(|e| &e.scripts);
        let mut steps = scripts.filter(|s| Some(s.id) == id).flat_map(|s| &s.steps);
        step.is_some_and(settles) || steps.any(settles)
    }

    /// Whether the open edit can stay with its window while another one is
    /// worked in: typing in this file's record alone. A new record, related
    /// records and other files' are committed as the window is left.
    fn can_park(&self) -> bool {
        let snapshot = self.m5.snapshot.as_ref().map(|s| (s.0, s.1));
        self.editing
            .is_some_and(|e| Some(e) == snapshot && fmp12::graph::external_source(e.0).is_none())
            && self.created.is_none()
            && self.m8.lines.is_empty()
            && self.m8.removed.is_empty()
            && !self.foreign_pending()
            && !self.hosted()
    }

    /// Whether leaving this window needs no commit ([`Self::park`]).
    pub(crate) fn may_leave_window(&self) -> bool {
        self.mode() == Mode::Layout || self.can_park()
    }

    /// A record is open in the front window.
    pub(crate) fn any_open(&self) -> bool {
        self.editing.is_some()
            || self.created.is_some()
            || !self.m8.lines.is_empty()
            || !self.m8.removed.is_empty()
            || self.foreign_pending()
    }

    /// The front window goes to the back: its open edit goes with it.
    pub(crate) fn park(&mut self) {
        if let Some((t, r)) = self.created.filter(|_| self.editing.is_none())
            && self.park_new(self.win.id, t, r)
        {
            self.created = None;
        }
        if !self.can_park() {
            return;
        }
        let window = self.win.id;
        let (Some((t, r)), Some((.., was))) = (self.editing.take(), self.m5.snapshot.clone())
        else {
            return;
        };
        let Some(d) = self.doc.as_mut() else { return };
        d.db.release(t, r);
        if let Some(x) = d.db.table_mut(t, r).and_then(|t| t.records.get_mut(r)) {
            let typed = std::mem::replace(x, was.clone());
            let table = t;
            self.leaving.parked.push(Parked {
                window,
                table,
                typed,
                was,
                new: false,
            });
        }
    }

    /// The new record `r` of `t`, which nobody typed in, stays open in
    /// `window`, left behind: it is committed when that window's record is.
    /// False for another file's, saved with that file's records.
    pub(crate) fn park_new(&mut self, window: u32, t: u32, r: usize) -> bool {
        let native = fmp12::graph::external_source(t).is_none();
        if let Some(x) = record_of(self, t, r).filter(|_| native).cloned() {
            self.leaving.parked.push(Parked {
                window,
                table: t,
                typed: x.clone(),
                was: x,
                new: true,
            });
            return true;
        }
        false
    }

    /// The front window's own open edit comes back. What was committed
    /// elsewhere since stays in the fields it did not type in.
    pub(crate) fn unpark(&mut self) {
        let window = self.win.id;
        let Some(i) = self.leaving.parked.iter().position(|p| p.window == window) else {
            return;
        };
        let p = self.leaving.parked.remove(i);
        if let Some(at) = self.merge(&p) {
            if p.new {
                self.created = Some(at);
                return;
            }
            let now = record_of(self, at.0, at.1).cloned();
            self.m5.snapshot = now.map(|x| (at.0, at.1, x));
            if let Some(d) = self.doc.as_mut() {
                d.db.hold(at.0, at.1);
                let keys = differing(&p.typed, &p.was);
                if let Some(x) =
                    d.db.table_mut(at.0, at.1)
                        .and_then(|t| t.records.get_mut(at.1))
                {
                    match differing(x, &p.was).is_empty() {
                        true => *x = p.typed,
                        false => copy_values(x, &p.typed, &keys),
                    }
                }
            }
            self.editing = Some(at);
        }
    }

    /// Where the record of `p` is; gone, the user is told.
    fn merge(&mut self, p: &Parked) -> Option<(u32, usize)> {
        let d = self.doc.as_ref()?;
        let at = records::index_of(&d.db, p.table, p.typed.id);
        if at.is_none() {
            self.messages.push((String::new(), tr(RECORD_GONE).into()));
        }
        Some((p.table, at?))
    }

    /// After a script: the front window's edit comes back, and those of
    /// the windows it closed are saved.
    pub(crate) fn settle_parked(&mut self) {
        if self.leaving.parked.is_empty() {
            return;
        }
        if self.editing.is_none() {
            self.unpark();
            self.dirty |= self.editing.is_some();
        }
        let back = self.engine.iter().flat_map(|e| &e.windows);
        let open: Vec<u32> = back.map(|w| w.id).chain([self.win.id]).collect();
        let all = std::mem::take(&mut self.leaving.parked);
        let (kept, gone): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|p| open.contains(&p.window));
        self.leaving.parked = kept;
        for p in gone {
            let Some((t, r)) = self.merge(&p) else {
                continue;
            };
            let keys = differing(&p.typed, &p.was);
            let Some(d) = self.doc.as_mut() else { return };
            let now = d.db.table(t).and_then(|x| x.records.get(r).cloned());
            if let Some(x) = d.db.table_mut(t, r).and_then(|t| t.records.get_mut(r)) {
                copy_values(x, &p.typed, &keys);
            }
            if d.db.validate_commit(t, r, p.new, true).is_empty() {
                match p.new {
                    true => d.db.assign_serials(t, r, engine::When::Commit),
                    false => d.db.commit_record(t, r),
                }
                self.changed(t);
                continue;
            }
            if p.new {
                // The front window's own related records stay as they are.
                let lines = std::mem::take(&mut self.m8.lines);
                let removed = std::mem::take(&mut self.m8.removed);
                self.revert_lines(Some((t, r)));
                (self.m8.lines, self.m8.removed) = (lines, removed);
                self.changed(t);
                self.messages.push((String::new(), tr(NOT_SAVED).into()));
                continue;
            }
            if let (Some(x), Some(now)) =
                (d.db.table_mut(t, r).and_then(|t| t.records.get_mut(r)), now)
            {
                *x = now;
            }
            self.messages.push((String::new(), tr(NOT_SAVED).into()));
        }
    }

    /// Commits the record open in each window, the front one first; the
    /// alert of another one's shows with that window in front.
    pub(crate) fn commit_windows(&mut self) -> bool {
        loop {
            if !self.commit() {
                return false;
            }
            let back = self.engine.iter().flat_map(|e| &e.windows);
            let mut back = back.map(|w| w.id);
            let Some(window) = back.find(|w| self.has_parked(*w)) else {
                // Those of a window that is gone.
                self.settle_parked();
                return true;
            };
            self.select_id(window);
            if self.win.id != window {
                return false;
            }
        }
    }

    /// [`Self::commit_windows`] without the save alert.
    pub(crate) fn commit_windows_unasked(&mut self) -> bool {
        self.commit_record() && (!self.any_parked() || self.commit_windows())
    }

    /// A trigger keeps the field: the next one is not entered.
    pub(crate) fn stay_in_field(&mut self) {
        self.leaving.back = None;
    }

    /// Window id `w` has a record open in the background.
    pub(crate) fn has_parked(&self, w: u32) -> bool {
        self.leaving.parked.iter().any(|p| p.window == w)
    }

    /// Any background window has a record open.
    pub(crate) fn any_parked(&self) -> bool {
        !self.leaving.parked.is_empty()
    }

    /// The existing records open, uncommitted, in this file's windows: by
    /// table and record id.
    pub(crate) fn open_here(&self) -> Vec<(u32, u32)> {
        let Some(d) = self.doc.as_ref() else {
            return Vec::new();
        };
        let id = |(t, r): (u32, usize)| Some((t, d.db.table(t)?.records.get(r)?.id));
        let mut out = d.db.open_foreign();
        out.extend(
            self.editing
                .filter(|e| self.created != Some(*e))
                .and_then(id),
        );
        let lines = self.m8.lines.iter().filter(|l| l.2.is_some());
        out.extend(lines.map(|l| (l.0, l.1)));
        out.extend(self.m8.removed.iter().map(|(t, x)| (*t, x.id)));
        let parked = self.leaving.parked.iter().filter(|p| !p.new);
        out.extend(parked.map(|p| (p.table, p.typed.id)));
        // What a script that ended left open is saved.
        if self.active.is_some() || !self.held.is_empty() {
            let open = self.engine.iter().flat_map(|e| e.open_records());
            let own = open.filter(|o| fmp12::graph::external_source(o.0).is_none());
            out.extend(own.filter_map(id));
        }
        out
    }

    /// The records open in another window, of this file or of another one:
    /// by table and record id.
    fn taken(&self) -> Vec<(u32, u32)> {
        let parked = self.leaving.parked.iter().map(|p| (p.table, p.typed.id));
        parked.chain(self.open_in_other_files()).collect()
    }

    /// Record `r` of table `t` is open in another window: the user is told
    /// it cannot be modified here.
    pub(crate) fn open_elsewhere(&mut self, t: u32, r: usize) -> bool {
        self.any_elsewhere(t, &[r])
    }

    /// Those of `records` of table `t` open in another window.
    pub(crate) fn held_elsewhere(&self, t: u32, records: &[usize]) -> Vec<usize> {
        let taken = self.taken();
        if taken.is_empty() {
            return Vec::new();
        }
        let open = |r: &usize| record_of(self, t, *r).is_some_and(|x| taken.contains(&(t, x.id)));
        records.iter().copied().filter(open).collect()
    }

    /// [`Self::open_elsewhere`] for one of `records`.
    pub(crate) fn any_elsewhere(&mut self, t: u32, records: &[usize]) -> bool {
        let hit = !self.held_elsewhere(t, records).is_empty();
        if hit {
            self.messages.push((String::new(), tr(ELSEWHERE).into()));
        }
        hit
    }

    /// [`Self::open_elsewhere`] for the records a deletion takes here and
    /// in other files.
    pub(crate) fn chain_elsewhere(&mut self, doomed: &[(u32, usize, u32)]) -> bool {
        let taken = self.taken();
        let open = |&(t, _, id): &(u32, usize, u32)| taken.contains(&(t, id));
        let hit = !taken.is_empty() && doomed.iter().any(open);
        if hit {
            self.messages.push((String::new(), tr(ELSEWHERE).into()));
        }
        hit
    }

    /// Typing changed record `at` of the layout or one of its related
    /// records while another window has it open: the values come back.
    /// True when nothing typed is left.
    pub(crate) fn undo_elsewhere(&mut self, ctx: &egui::Context, at: (u32, usize)) -> bool {
        let taken = self.taken();
        if taken.is_empty() {
            return false;
        }
        let line = |l: &records::Line| taken.contains(&(l.0, l.1));
        let bad = self.m8.lines.iter().find(|l| line(l)).cloned();
        let own = self.editing.is_none()
            && record_of(self, at.0, at.1).is_some_and(|x| taken.contains(&(at.0, x.id)));
        let mut foreign = (self.doc.as_ref()).map_or(Vec::new(), |d| d.db.open_foreign());
        foreign.retain(|x| taken.contains(x));
        if bad.is_none() && foreign.is_empty() && !own {
            return false;
        }
        if own {
            self.open_elsewhere(at.0, at.1);
            self.revert_lines(None);
            // Rows of other files typed into with it; not a script's edits.
            if self.active.is_none() && self.held.is_empty() {
                self.revert_foreign();
            }
            let native = fmp12::graph::external_source(at.0).is_none();
            let was = self.m5.snapshot.clone();
            let was = was.filter(|s| native && (s.0, s.1) == at);
            if let (Some((t, r, was)), Some(d)) = (was, self.doc.as_mut()) {
                d.db.release(t, r);
                if let Some(x) = d.db.table_mut(t, r).and_then(|t| t.records.get_mut(r)) {
                    *x = was;
                }
            }
        } else if let Some(&(t, id)) = foreign.first() {
            let r = (self.doc.as_ref()).and_then(|d| records::index_of(&d.db, t, id));
            if let Some(r) = r {
                self.open_elsewhere(t, r);
            }
        } else if let Some((t, id, Some(was))) = bad {
            let r = self
                .doc
                .as_ref()
                .and_then(|d| records::index_of(&d.db, t, id));
            if let Some(r) = r {
                self.open_elsewhere(t, r);
                if let Some(d) = self.doc.as_mut() {
                    d.db.release(t, r);
                    if let Some(x) = d.db.table_mut(t, r).and_then(|t| t.records.get_mut(r)) {
                        *x = was;
                    }
                }
            }
            self.m8.lines.retain(|l| (l.0, l.1) != (t, id));
        }
        for (t, id) in foreign {
            self.change_foreign(|db| db.revert_foreign_record(t, id));
        }
        if let Some(f) = toolbar::last_focus(ctx) {
            if let Some(at) = f.record {
                editing::forget_typing(ctx, f.id, at);
            }
            ctx.memory_mut(|m| m.surrender_focus(f.id));
        }
        own || self.editing.is_none() && self.m8.lines.is_empty() && !self.foreign_pending()
    }
}

/// FileMaker 26's alert (observed in French).
const ELSEWHERE: &str = "This record cannot be modified in this window because it is already being modified in a different window.";
/// Our wording.
const RECORD_GONE: &str =
    "The record being modified in this window was deleted. Its changes are lost.";
const NOT_SAVED: &str = "A window was closed with a record that does not pass its validation. Its changes were not saved.";
