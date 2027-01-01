//! Script triggers that run before their event and can cancel it ("pre"
//! triggers: the script runs at once and an `Exit Script [ False ]`
//! cancels), and the ones the app detects itself: keystrokes, panel
//! switches, window size, window open and close, transactions. The
//! queued "post" triggers are `App::fire` and `App::fire_object`.
//!
//! Never fired, because a desktop client never sees their event:
//! OnObjectAVPlayerChange and OnFileAVPlayerChange (the AVPlayer steps
//! play media on FileMaker Go only), OnGestureTap (touch gestures,
//! FileMaker Go) and OnExternalCommandReceived (lock screen and remote
//! controls, FileMaker Go).

use std::collections::BTreeMap;

use eframe::egui;
use fmp12::scripts::Calc;
use fmp12::triggers::{Trigger, event};

use crate::{App, Mode, windows};

/// A trigger that runs: its event and the layout object it is on (`None`:
/// the layout's or the file's).
pub(crate) type Fired = (u16, Option<u64>);

/// A queued trigger's parameter: a formula, evaluated as its script starts,
/// or what the app gives it.
pub(crate) enum Param {
    Calc(Calc),
    Ready(calc::Value),
}

impl From<Calc> for Param {
    fn from(c: Calc) -> Self {
        Param::Calc(c)
    }
}

impl App {
    /// The current layout's trigger for `ev` in the current mode (none in
    /// Layout mode).
    pub(crate) fn layout_trigger(&self, ev: u16) -> Option<Trigger> {
        // SCR-D1 R15: in a paused script's transaction the record joins it,
        // neither committed nor reverted now.
        let block = self.engine.as_ref().and_then(|e| e.transaction_window());
        if matches!(ev, event::RECORD_COMMIT | event::RECORD_REVERT) && block == Some(self.win.id) {
            return None;
        }
        let d = self.doc.as_ref().filter(|_| !self.triggers_off())?;
        let l = d.layouts.get(self.layout)?;
        d.triggers.layout(l.id, ev, self.mode_bit()?).cloned()
    }

    /// The trigger mode bit of the current mode (SCR-04 §2.5); `None` in
    /// Layout mode, where nothing fires.
    fn mode_bit(&self) -> Option<u32> {
        Some(match self.mode() {
            Mode::Find => fmp12::triggers::mode::FIND,
            Mode::Preview => fmp12::triggers::mode::PREVIEW,
            Mode::Browse => fmp12::triggers::mode::BROWSE,
            Mode::Layout => return None,
        })
    }

    /// The trigger of `object` for `ev` in the current mode.
    pub(crate) fn object_trigger(&self, object: u64, ev: u16) -> Option<Trigger> {
        let d = self.doc.as_ref().filter(|_| !self.triggers_off())?;
        let l = d.layouts.get(self.layout)?;
        d.triggers
            .object(l.id, object, ev, self.mode_bit()?)
            .cloned()
    }

    /// The file's trigger for `ev` (File Options).
    fn file_trigger(&self, ev: u16) -> Option<Trigger> {
        let d = self.doc.as_ref().filter(|_| !self.triggers_off())?;
        d.triggers.file(ev).cloned()
    }

    /// Closing the file runs a script.
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn closing_runs(&self) -> bool {
        self.layout_trigger(event::LAYOUT_EXIT).is_some()
            || self.file_trigger(event::WINDOW_CLOSE).is_some()
            || self.file_trigger(event::LAST_WINDOW_CLOSE).is_some()
    }

    /// Queues the file's trigger for `ev`.
    pub(crate) fn fire_file(&mut self, ev: u16) {
        if let Some(t) = self.file_trigger(ev) {
            self.trigger_queue
                .push_back((t.script, t.parameter.map(Into::into), (ev, None)));
        }
    }

    /// A trigger's optional parameter, evaluated on the current record and
    /// the active portal row.
    pub(crate) fn trigger_value(&mut self, param: Option<Calc>) -> Option<calc::Value> {
        let c = param?;
        let t = self.table()?;
        let rec = self.current_record();
        let row = self.seen_row();
        let d = self.doc.as_mut()?;
        let to = (d.layouts.get(self.layout)?.table_occurrence & 0xFFF) as u32;
        d.db.windows.portal_row = row;
        let v = d.db.eval_tokens(&c.0, t, to, rec);
        d.db.windows.portal_row = None;
        Some(v)
    }

    /// Runs a "pre" trigger's script now, before its event. False when the
    /// script returns False (a non-empty result that is not true), which
    /// cancels the event, as in FileMaker, and when it waits (a dialog, a
    /// pause): the event is then held back ([`App::pre_runs`]) and the
    /// caller gives [`App::or_later`] what does it again once the script
    /// ended. No trigger, or a script already running that is not paused or
    /// runs for this event, lets the event happen.
    pub(crate) fn run_pre(
        &mut self,
        t: Option<Trigger>,
        object: Option<u64>,
        info: script::TriggerInfo,
    ) -> bool {
        let Some(t) = t else { return true };
        let key = (t.event, object);
        if self.leaving.passed.contains(&key) {
            return true;
        }
        if !self.may_run() || self.engine.is_none() {
            return !self.pre_asks();
        }
        if self.runs_for(key) {
            return true;
        }
        let value = self.trigger_value(t.parameter);
        self.hold(false);
        if let Some(e) = self.engine.as_mut() {
            e.trigger = info;
        }
        let r = self.with_host(|e, h| {
            let mut run = e.start(h, t.script, value);
            run.fired_by(h, key.0, key.1);
            let mut st = run.resume(e, h, script::Answer::Start);
            // A long pre-trigger runs to its end: its result decides.
            while matches!(st, script::Status::Suspended(script::Suspend::Busy)) {
                st = run.resume(e, h, script::Answer::Continue);
            }
            (run, st)
        });
        let Some((run, st)) = r else {
            self.unhold(0.0);
            return true;
        };
        let (ok, waits) = match &st {
            script::Status::Finished(o) => (o.result.is_empty() || o.result.truth(), None),
            script::Status::Suspended(_) => (false, Some(key)),
        };
        self.after(run, st, 0.0, waits);
        ok
    }

    /// [`App::run_pre`] for the triggers of one event, until one says no.
    fn run_pres(
        &mut self,
        list: impl IntoIterator<Item = (Option<Trigger>, Option<u64>)>,
        info: &script::TriggerInfo,
    ) -> bool {
        let mut ran = Vec::new();
        for (t, object) in list {
            let key = t.as_ref().map(|t| (t.event, object));
            if !self.run_pre(t, object, info.clone()) {
                if self.pre_runs() {
                    self.leaving.passed.append(&mut ran);
                }
                return false;
            }
            ran.extend(key);
        }
        true
    }

    /// The script of a "pre" trigger waits, and its event with it.
    pub(crate) fn pre_runs(&self) -> bool {
        self.active.as_ref().is_some_and(|a| a.pre.is_some())
    }

    /// [`App::pre_runs`], for the user: what he does meanwhile that such an
    /// event comes before is not done. Not so for the script's own
    /// requests to the application (Save a Copy as, Print).
    pub(crate) fn pre_asks(&self) -> bool {
        let user = |w: &script::Suspend| {
            matches!(w, script::Suspend::Dialog(_) | script::Suspend::Pause(_))
        };
        self.pre_runs() && self.active.as_ref().is_some_and(|a| user(&a.wait))
    }

    /// The script the event of trigger `key` waited for ended: `ok`, what
    /// was held back is done again, without running the trigger again.
    pub(crate) fn pre_done(&mut self, key: Fired, ok: bool) {
        // Its False is ignored: the record is reverted already.
        let ok = ok || key.0 == event::RECORD_REVERT;
        let again = self.leaving.again.take();
        let refused = self.leaving.refused.take();
        let clicked = std::mem::take(&mut self.leaving.clicked);
        if !ok {
            windows::forget_closing();
            self.leaving.passed.clear();
            self.leaving.shortcut = None;
            self.leaving.was_in = None;
            if let Some(f) = refused {
                f(self);
            }
            return;
        }
        self.leaving.passed.push(key);
        // The commit itself, then what it was for. Another window's record
        // is another event, asked about on its own.
        let done = key.0 != event::RECORD_COMMIT || self.commit_record();
        self.leaving.passed.retain(|k| k.0 != event::RECORD_COMMIT);
        if done {
            if let Some(f) = again {
                f(self);
            }
        } else if self.asking() {
            // A validation alert now, answered first.
            self.leaving.again = again;
        }
        if self.pre_runs() {
            // Another trigger of the same action waits now.
            self.leaving.clicked = clicked;
        } else {
            if self.leaving.replay.is_none() {
                self.leaving.passed.clear();
            }
            (self.pending_step, self.pending_script) = clicked;
        }
    }

    /// OnModeExit, before leaving the current mode: false keeps it;
    /// `again` changes the mode once the script has been answered.
    pub(crate) fn mode_exit(&mut self, again: impl FnOnce(&mut App) + 'static) -> bool {
        let t = self.layout_trigger(event::MODE_EXIT);
        let ok = self.run_pre(t, None, Default::default());
        self.or_later(ok, again)
    }

    /// Before window `id` closes: OnLayoutExit when it is the front one,
    /// OnWindowClose, and OnLastWindowClose for the file's last window.
    /// False keeps it open; `again` closes it once a script has been
    /// answered.
    ///
    /// ponytail: the scripts run in the front window, also when a
    /// background window closes (without OnLayoutExit then).
    pub(crate) fn window_close(&mut self, id: u32, again: impl FnOnce(&mut App) + 'static) -> bool {
        let last = id == self.win.id && self.window_names().len() == 1;
        let ok = self.window_triggers(id, last);
        self.or_later(ok, again)
    }

    /// The triggers of [`Self::window_close`]; `last`: no window of the
    /// file stays open.
    pub(crate) fn window_triggers(&mut self, id: u32, last: bool) -> bool {
        let front = id == self.win.id;
        let list = [
            self.layout_trigger(event::LAYOUT_EXIT).filter(|_| front),
            self.file_trigger(event::WINDOW_CLOSE),
            self.file_trigger(event::LAST_WINDOW_CLOSE).filter(|_| last),
        ];
        let ok = self.run_pres(list.map(|t| (t, None)), &Default::default());
        if ok {
            // Another window's are other events.
            let its = [
                event::LAYOUT_EXIT,
                event::WINDOW_CLOSE,
                event::LAST_WINDOW_CLOSE,
            ];
            self.leaving.passed.retain(|k| !its.contains(&k.0));
        }
        ok
    }

    /// The events of field objects, in order: OnObjectValidate, OnObjectSave
    /// and OnObjectExit, which can keep the field, then the others; and the
    /// commit a click on the background asks for once the field is left
    /// (SCR-04 §2.4).
    pub(crate) fn object_events(&mut self, ctx: &egui::Context, events: Vec<(u64, u16)>) {
        let mut kept = None;
        let mut entered = Vec::new();
        let tabbed = self.objs.left;
        let mut events = events.into_iter();
        while let Some((o, ev)) = events.next() {
            if kept == Some(o) {
                continue;
            }
            match ev {
                event::OBJECT_VALIDATE | event::OBJECT_SAVE | event::OBJECT_EXIT => {
                    // ponytail: OnObjectSave waits for no other script.
                    if ev == event::OBJECT_SAVE && !self.may_run() {
                        self.fire_object(o, ev);
                        continue;
                    }
                    let t = self.object_trigger(o, ev);
                    let ok = self.run_pre(t, Some(o), Default::default());
                    if self.pre_runs() {
                        // This event and what follows it wait.
                        let enter = |o| (o, event::OBJECT_ENTER);
                        let rest = [(o, ev)].into_iter().chain(events);
                        let rest = rest.chain(entered.into_iter().map(enter)).collect();
                        self.objs.left = tabbed;
                        return self.hold_events(ctx, o, ev, rest);
                    }
                    match ev {
                        event::OBJECT_VALIDATE if ok => {
                            if !self.tab_valid(ctx, o) {
                                kept = Some(o);
                            }
                        }
                        event::OBJECT_VALIDATE | event::OBJECT_SAVE if !ok => {
                            // The field keeps the focus and stays modified;
                            // its later events do not fire (SCR-04 §2.4).
                            kept = Some(o);
                            self.stay_in_field();
                            self.still_modified(ctx, o);
                            self.keep_left(ctx, o);
                        }
                        event::OBJECT_EXIT => {
                            // OnObjectExit's False keeps the focus in the field.
                            self.objs.left.take_if(|l| l.0 == o);
                            if !ok {
                                kept = Some(o);
                                self.stay_in_field();
                                self.keep_left(ctx, o);
                            }
                        }
                        _ => {}
                    }
                }
                event::OBJECT_ENTER => entered.push(o),
                // The click on the background that left the field.
                event::RECORD_COMMIT => {
                    if kept.is_none() {
                        self.commit();
                    }
                }
                _ => self.fire_object(o, ev),
            }
        }
        // Entering another field, unless the one left kept the focus.
        for o in entered.into_iter().filter(|_| kept.is_none()) {
            self.m8.focus = Some(o);
            self.m8.focus_rep = crate::focused_rep(ctx, o);
            self.m8.portal_row = self.m8.entered_row;
            self.fire_object(o, event::OBJECT_ENTER);
        }
    }

    /// The trigger `ev` of field object `o` waits: `rest`, that event first,
    /// goes on once its script lets it, with the click or the shortcut that
    /// left the field. Its False gives the field the focus back.
    fn hold_events(&mut self, ctx: &egui::Context, o: u64, ev: u16, rest: Vec<(u64, u16)>) {
        self.leaving.clicked = (self.pending_step.take(), self.pending_script.take());
        self.leaving.shortcut = self.edits.held.take();
        self.stay_in_field();
        let c = ctx.clone();
        self.leaving.again = Some(Box::new(move |a| {
            let tabbed = a.objs.left.filter(|l| l.0 == o);
            let mut queue = rest.iter().chain(&a.obj_events);
            match queue.find(|e| e.1 == event::OBJECT_ENTER).map(|e| e.0) {
                // The field entered lost the focus to the dialog.
                Some(next) => {
                    let out = (next, event::OBJECT_EXIT);
                    if a.obj_events.contains(&out) {
                        a.obj_events.retain(|e| *e != out);
                        a.back_to(&c, next);
                    }
                }
                // Tab's next field took no focus under the dialog.
                None => a.leaving.back = tabbed.map(|(_, next, row)| (next, row, None)),
            }
            a.object_events(&c, rest);
        }));
        let c = ctx.clone();
        self.leaving.refused = Some(Box::new(move |a| {
            a.obj_events.clear();
            a.objs.left = None;
            if ev != event::OBJECT_EXIT {
                a.still_modified(&c, o);
            }
            // The next field was not entered: nothing leaves it.
            if let Some(f) = crate::toolbar::last_focus(&c) {
                c.data_mut(|d| d.remove_temp::<String>(f.id.with("before")));
                c.memory_mut(|m| m.surrender_focus(f.id));
            }
            a.back_to(&c, o);
        }));
    }

    /// Field object `o`, left: its editor and its portal row.
    fn left_at(ctx: &egui::Context, o: u64) -> Option<(egui::Id, Option<usize>)> {
        ctx.data(|d| d.get_temp(egui::Id::NULL.with(("bc_exit", o))))
    }

    fn keep_left(&mut self, ctx: &egui::Context, o: u64) {
        if let Some((edit, row)) = Self::left_at(ctx, o) {
            self.keep_field(ctx, o, edit, row);
        }
    }

    /// [`App::keep_left`] once no dialog is open.
    pub(crate) fn back_to(&mut self, ctx: &egui::Context, o: u64) {
        self.leaving.back = Self::left_at(ctx, o).map(|(edit, row)| (o, row, Some(edit)));
        ctx.request_repaint();
    }

    /// Field object `o`, whose value was not accepted, is validated again
    /// when it is left again.
    pub(crate) fn still_modified(&self, ctx: &egui::Context, o: u64) {
        type Left = (egui::Id, egui::Id, Option<usize>);
        let v = egui::Id::NULL.with(("bc_validate", o));
        if let Some((_, m, _)) = ctx.data(|d| d.get_temp::<Left>(v)) {
            ctx.data_mut(|d| d.insert_temp(m, true));
        }
    }

    /// OnObjectKeystroke (the field with the focus) then OnLayoutKeystroke,
    /// before each keystroke of this frame reaches the layout; a False
    /// result drops the keystroke (and an object's False skips the layout's
    /// trigger). `Get ( TriggerKeystroke )` is the character, or FileMaker's
    /// control character for Enter, Tab, arrows…; menu shortcuts (Ctrl or
    /// Cmd) do not count.
    pub(crate) fn keystrokes(&mut self, ctx: &egui::Context) {
        if !self.may_run() {
            return;
        }
        // The keystrokes held back, their trigger answered.
        let replay = self.leaving.replay.take();
        if let Some((edit, keys)) = replay.clone() {
            if let Some(edit) = edit {
                ctx.memory_mut(|m| m.request_focus(edit));
            }
            ctx.input_mut(|i| drop(i.events.splice(0..0, keys)));
        }
        self.filter_keystrokes(ctx);
        if replay.is_some() && !self.pre_runs() {
            self.leaving.passed.clear();
        }
    }

    fn filter_keystrokes(&mut self, ctx: &egui::Context) {
        let focused =
            crate::toolbar::last_focus(ctx).is_some_and(|f| ctx.memory(|m| m.has_focus(f.id)));
        let obj = self
            .objs
            .focus
            .filter(|_| focused)
            .and_then(|o| self.object_trigger(o, event::OBJECT_KEYSTROKE));
        let lay = self.layout_trigger(event::LAYOUT_KEYSTROKE);
        if obj.is_none() && lay.is_none() {
            return;
        }
        let (events, mods) = ctx.input(|i| (i.events.clone(), i.modifiers));
        let mut drop = Vec::new();
        for (n, e) in events.iter().enumerate() {
            let Some((key, m)) = keystroke(e, mods) else {
                continue;
            };
            let info = script::TriggerInfo {
                keystroke: key,
                modifier_keys: modifier_keys(m),
                ..Default::default()
            };
            let list = [(obj.clone(), self.objs.focus), (lay.clone(), None)];
            if self.run_pres(list, &info) {
                // The next one is another keystroke.
                self.leaving.passed.clear();
                continue;
            }
            drop.push(n);
            if self.pre_runs() {
                // This keystroke and the next ones wait for the answer.
                let more = (n + 1..events.len()).filter(|&k| keystroke(&events[k], mods).is_some());
                drop.extend(more);
                self.hold_keys(ctx, drop.iter().map(|&k| events[k].clone()));
                break;
            }
        }
        if !drop.is_empty() {
            ctx.input_mut(|i| {
                let mut n = 0;
                i.events.retain(|_| {
                    n += 1;
                    !drop.contains(&(n - 1))
                });
            });
        }
    }

    /// The keystrokes `keys` wait for a trigger's script; the field keeps
    /// the focus whatever it answers.
    fn hold_keys(&mut self, ctx: &egui::Context, keys: impl Iterator<Item = egui::Event>) {
        let edit = crate::toolbar::last_focus(ctx).map(|f| f.id);
        let edit = edit.filter(|e| ctx.memory(|m| m.has_focus(*e)));
        let keys: Vec<_> = keys.collect();
        let c = ctx.clone();
        let stay = move |a: &mut App| {
            // Its editor lost the focus to the dialog.
            let left = |e: &(u64, u16)| {
                e.1 == event::OBJECT_EXIT
                    && Self::left_at(&c, e.0).is_some_and(|x| Some(x.0) == edit)
            };
            let Some(o) = a.obj_events.iter().find(|e| left(e)).map(|e| e.0) else {
                return;
            };
            if a.obj_events.contains(&(o, event::OBJECT_VALIDATE)) {
                a.still_modified(&c, o);
            }
            a.obj_events.retain(|e| e.0 != o);
            a.objs.left = None;
            a.back_to(&c, o);
        };
        let again = stay.clone();
        self.leaving.again = Some(Box::new(move |a| {
            again(a);
            a.leaving.replay = Some((edit, keys));
        }));
        self.leaving.refused = Some(Box::new(stay));
    }

    /// OnPanelSwitch of the tab and slide controls whose front panel changed
    /// this frame (`before` is the choice before drawing); False puts the
    /// panel back. `Get ( TriggerCurrentPanel )` and `Get ( TriggerTargetPanel )`
    /// are "index¶name".
    pub(crate) fn panel_switches(&mut self, before: &BTreeMap<u64, u64>) {
        let changed: Vec<(u64, u64)> = self
            .tabs
            .iter()
            .filter(|(k, v)| before.get(k) != Some(v))
            .map(|(k, v)| (*k, *v))
            .collect();
        for (tc, to) in changed {
            let Some(l) = self.doc.as_ref().and_then(|d| d.layouts.get(self.layout)) else {
                return;
            };
            let mut panels: Vec<&fmp12::layouts::LayoutObject> =
                l.objects.iter().filter(|x| x.parent == Some(tc)).collect();
            panels.sort_by_key(|p| p.id);
            let from = before
                .get(&tc)
                .copied()
                .or_else(|| l.objects.iter().find(|x| x.id == tc)?.active_child)
                .or_else(|| panels.first().map(|p| p.id));
            if from == Some(to) {
                continue;
            }
            let info = |id: Option<u64>| {
                panels
                    .iter()
                    .position(|p| Some(p.id) == id)
                    .map(|i| format!("{}\r{}", i + 1, panels[i].name))
                    .unwrap_or_default()
            };
            let info = script::TriggerInfo {
                current_panel: info(from),
                target_panel: info(Some(to)),
                ..Default::default()
            };
            let t = self.object_trigger(tc, event::PANEL_SWITCH);
            if !self.run_pre(t, Some(tc), info) {
                self.or_later(false, move |a| {
                    a.tabs.insert(tc, to);
                });
                match before.get(&tc) {
                    Some(p) => self.tabs.insert(tc, *p),
                    None => self.tabs.remove(&tc),
                };
            }
        }
    }

    /// OnLayoutSizeChange after the window's content size changed.
    pub(crate) fn layout_size(&mut self, size: egui::Vec2) {
        let id = self.win.id.to_string();
        if self.sizes.insert(id, size).is_some_and(|s| s != size) {
            self.fire(event::LAYOUT_SIZE_CHANGE);
        }
    }

    /// OnWindowTransaction after records were committed or deleted: the
    /// script parameter is FileMaker's JSON, `{ "file": { "base table":
    /// [ [ "Modified" | "Deleted", record id, field ] ] } }`, the field being
    /// the table's field named OnWindowTransaction (else "").
    ///
    /// ponytail: a commit is always "Modified" (a new record's first commit
    /// is "New" in FileMaker); a field's JSON goes as text; the trigger's
    /// Field Name option is not decoded.
    pub(crate) fn window_transaction(&mut self, op: &str, t: u32, records: &[usize]) {
        let Some(trig) = self.file_trigger(event::WINDOW_TRANSACTION) else {
            return;
        };
        let Some(d) = self.doc.as_ref() else { return };
        let Some(tbl) = d.db.table(t) else { return };
        let field = tbl.field_by_name("OnWindowTransaction").map(|f| f.id);
        let rows: Vec<String> = records
            .iter()
            .filter_map(|&r| {
                let id = tbl.records.get(r)?.id;
                let v = field
                    .map(|f| d.db.field_text(t, r, f, 1))
                    .unwrap_or_default();
                Some(format!("[{},{id},{}]", json(op), json(&v)))
            })
            .collect();
        let file = d.name.trim_end_matches(".fmp12");
        let param = format!(
            "{{{}:{{{}:[{}]}}}}",
            json(file),
            json(&tbl.name),
            rows.join(",")
        );
        let script = trig.script;
        let param = Param::Ready(calc::Value::text(param));
        self.trigger_queue
            .push_back((script, Some(param), (event::WINDOW_TRANSACTION, None)));
    }
}

/// A JSON string.
fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `Get ( TriggerKeystroke )` of an input event and its modifiers.
fn keystroke(e: &egui::Event, mods: egui::Modifiers) -> Option<(String, egui::Modifiers)> {
    use egui::Key::*;
    match e {
        egui::Event::Text(s) if !mods.command => Some((s.clone(), mods)),
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } if !modifiers.command => {
            let c = match key {
                // (Pressed in FileMaker Pro 26.0.1 on a Mac.)
                Home => 1,
                PageUp => 2,
                PageDown => 3,
                End => 4,
                Backspace => 8,
                Tab => 9,
                Enter if crate::editing::keypad_enter() => 10,
                Enter => 13,
                Escape => 27,
                // In the order of FileMaker's help on `Code`.
                ArrowLeft => 28,
                ArrowUp => 29,
                ArrowRight => 30,
                ArrowDown => 31,
                Delete => 127,
                // macOS's own character for a function key, as FileMaker
                // gives it for F5 (🔸 the others, and other systems).
                k if cfg!(target_os = "macos") && (F1..=F35).contains(k) => {
                    0xF704 + (*k as u32 - F1 as u32)
                }
                _ => return None,
            };
            Some((char::from_u32(c)?.to_string(), *modifiers))
        }
        _ => None,
    }
}

/// `Get ( TriggerModifierKeys )`: Shift 1, Ctrl 4, Alt 8, Cmd 16 (Caps
/// Lock, 2, is not known to egui).
fn modifier_keys(m: egui::Modifiers) -> u32 {
    u32::from(m.shift) | u32::from(m.ctrl) << 2 | u32::from(m.alt) << 3 | u32::from(m.mac_cmd) << 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keystrokes_and_json() {
        let none = egui::Modifiers::NONE;
        let k = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: none,
        };
        assert_eq!(
            keystroke(&k(egui::Key::Enter), none).map(|x| x.0),
            Some("\r".into())
        );
        assert_eq!(keystroke(&k(egui::Key::A), none), None);
        // Home, Page Up, Page Down and End; a function key on a Mac.
        let code = |key| keystroke(&k(key), none).map(|x| x.0.chars().map(u32::from).sum());
        use egui::Key::{End, F1, F5, Home, PageDown, PageUp};
        assert_eq!(
            [Home, PageUp, PageDown, End].map(code),
            [1, 2, 3, 4].map(Some)
        );
        let mac = cfg!(target_os = "macos");
        assert_eq!([F1, F5].map(code), [63236, 63240].map(|c| mac.then_some(c)));
        assert_eq!(
            keystroke(&egui::Event::Text("é".into()), none).map(|x| x.0),
            Some("é".into())
        );
        assert_eq!(
            modifier_keys(egui::Modifiers::SHIFT | egui::Modifiers::ALT),
            9
        );
        assert_eq!(json("a\"b\r"), "\"a\\\"b\\r\"");
    }
}
