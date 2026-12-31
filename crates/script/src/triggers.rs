//! Script triggers fired by script steps, as in FileMaker: a step that
//! changes the mode, the record, the layout, the window or the active
//! object fires the triggers a user doing the same would fire.
//!
//! "Pre" triggers (OnObjectExit, OnRecordCommit, OnLayoutExit,
//! OnModeExit, OnWindowClose, OnLastWindowClose) run their script before
//! the step; an `Exit Script [ False ]` cancels the step, which fails with
//! error 20 (`Get ( LastError )`, shown only without Set Error Capture). "Post" triggers (OnObjectEnter, OnLayoutEnter,
//! OnModeEnter, OnRecordLoad, OnViewChange, OnWindowOpen,
//! OnRecordRevert) run after the step, before the next one: the running
//! script waits for them (it is not interrupted in the middle of a step). For errors a trigger's
//! script is a sub-script of the step (SCR-04 v1.2 §2.7, SCR-03 v1.2
//! §2.2): `Get ( LastError )` is 0 at its start, and nothing is restored
//! after it: the caller reads the trigger script's last error.
//!
//! Not fired by steps, as FileMaker documents ("Actions that don't
//! activate script triggers"): OnObjectModify for Set Field, Set Field By
//! Name and Show Custom Dialog's input fields (they change the data, not
//! a layout object).
//!
//! A triggered script's own steps fire triggers too, as do those of the
//! opening and OnTimer scripts; the host's [`Host::trigger`] finds the
//! scripts. ponytail: not one whose script still runs for the same event
//! on the same layout (🔸 FileMaker may loop there; not observed).

use fmp12::layouts::{LayoutObject, front_panel, kind, panels};
use fmp12::scripts::{Calc, LayoutDest, Step, StepParams, id};
use fmp12::triggers::event;
use fmstore::runtime::navsteps;

use crate::steps::sid;
use crate::{Engine, Frame, Host, Mode, Run, View, Window};

/// FileMaker's "Command was canceled" (a pre trigger returned False).
pub const CANCELED: u32 = 20;

/// What kind of call a run's call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Kind {
    /// A script (Perform Script, or the run's own).
    #[default]
    Script,
    /// A pre trigger's script: its result lets the step run or cancels it.
    Pre,
    /// A post trigger's script.
    Post,
}

/// What a step may change that fires post triggers.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seen {
    window: u32,
    windows: usize,
    layout: u32,
    mode: Mode,
    /// Table and record id: a record that takes a deleted one's place is
    /// another record.
    record: Option<(u32, u32)>,
    view: View,
    focus: Option<u64>,
}

impl Seen {
    /// `now`, but for what a mode step changed.
    pub(crate) fn but_for(self, now: Seen) -> Seen {
        Seen {
            mode: self.mode,
            record: self.record.and(now.record),
            ..now
        }
    }
}

/// An event and the layout object it is on (`None`: the layout's or the
/// file's).
pub(crate) type Ev = (u16, Option<u64>);

/// The trigger a script runs for: its event, and the layout it is on (0
/// for the file's).
pub(crate) type Fired = (Ev, u32);

fn fired(ev: Ev, host: &mut dyn Host) -> Fired {
    fired_on(ev, host.window().layout)
}

pub(crate) fn fired_on(ev: Ev, layout: u32) -> Fired {
    let file = ev.0 >= event::FIRST_WINDOW_OPEN;
    (ev, if file { 0 } else { layout })
}

impl Run {
    /// The host started this run's script for a trigger: event `ev` of
    /// `object` (`None`: the layout's or the file's).
    pub fn fired_by(&mut self, host: &mut dyn Host, ev: u16, object: Option<u64>) {
        if let Some(f) = self.stack.top_mut() {
            f.body.fired = Some(fired((ev, object), host));
        }
    }
}

/// The layout object with the focus: Go to Object's, else the first one
/// showing the active field.
fn focus(host: &mut dyn Host) -> Option<u64> {
    let w = host.window().clone();
    let l = crate::seen_layout(host.db(), w.layout)?;
    if !w.object.is_empty() {
        return l.objects.iter().find(|o| o.name == w.object).map(|o| o.id);
    }
    let f = w.field?;
    l.objects
        .iter()
        .find(|o| {
            o.field
                .is_some_and(|(to, fd, _)| (to & 0xFFF) as u32 == f.to && fd as u32 == f.field)
        })
        .map(|o| o.id)
}

/// Whether `o` shows field `f` (its repetition, when one is given).
pub(crate) fn shows_field(f: crate::FieldRef) -> impl Fn(&LayoutObject) -> bool {
    move |o| {
        o.field.is_some_and(|(to, fd, first)| {
            (to & 0xFFF) as u32 == f.to
                && fd as u32 == f.field
                && (f.repetition == 0 || crate::object_shows(first, o.repetitions, f.repetition))
        })
    }
}

/// The panels to bring to the front, (control, panel) from the innermost,
/// to see the object a step goes to, or that panel itself (SCR-D4 R4).
/// None when one of the objects it may be is in sight.
fn hidden_panels(host: &mut dyn Host, target: impl Fn(&LayoutObject) -> bool) -> Vec<(u64, u64)> {
    let w = host.window();
    let (layout, fronts) = (w.layout, w.panels.clone());
    let Some(l) = crate::seen_layout(host.db(), layout) else {
        return Vec::new();
    };
    let object = |id: Option<u64>| l.objects.iter().find(|o| Some(o.id) == id);
    let behind = |o: &LayoutObject| {
        let mut v = Vec::new();
        let mut at = Some(o);
        // A layout's groups are not deeper; one that turns in circles ends.
        for _ in 0..l.objects.len() {
            let Some(o) = at else { break };
            at = object(o.parent);
            if let Some(control) =
                at.filter(|_| matches!(o.kind, kind::TAB_PANEL | kind::SLIDE_PANEL))
                && front_panel(l, control, &fronts) != Some(o.id)
            {
                v.push((control.id, o.id));
            }
        }
        v
    };
    let all = l.objects.iter().filter(|o| target(o)).map(behind);
    all.min_by_key(Vec::len).unwrap_or_default()
}

/// Brings them to the front.
pub(crate) fn show_panels(host: &mut dyn Host, target: impl Fn(&LayoutObject) -> bool) {
    let hidden = hidden_panels(host, target);
    host.window().panels.extend(hidden);
}

/// OnPanelSwitch of a control whose panel ([`hidden_panels`]) comes.
fn switch(&(control, _): &(u64, u64)) -> Ev {
    (event::PANEL_SWITCH, Some(control))
}

/// Whether a control of the layout has an OnPanelSwitch.
fn switches(host: &mut dyn Host) -> bool {
    let layout = host.window().layout;
    let controls: Vec<u64> = crate::seen_layout(host.db(), layout)
        .into_iter()
        .flat_map(|l| &l.objects)
        .filter(|o| matches!(o.kind, kind::TAB_CONTROL | kind::SLIDE_CONTROL))
        .map(|o| o.id)
        .collect();
    let mut controls = controls.into_iter();
    controls.any(|o| host.trigger(event::PANEL_SWITCH, Some(o)).is_some())
}

/// The events of a Revert Record, which the values are back for: nothing
/// is refused any more.
pub(crate) fn reverted(host: &mut dyn Host) -> Vec<Ev> {
    let mut v = Vec::new();
    if let Some(o) = focus(host) {
        v.push((event::OBJECT_EXIT, Some(o)));
    }
    v.push((event::RECORD_REVERT, None));
    v
}

/// Layout `to` exists and is not the one shown.
fn other_layout(host: &mut dyn Host, to: u32) -> bool {
    to != host.window().layout && crate::layout_table(host.db(), to).is_some()
}

fn seen(e: &Engine, host: &mut dyn Host) -> Seen {
    let focus = focus(host);
    let record = Engine::place(host);
    let w: &Window = host.window();
    Seen {
        window: w.id,
        windows: e.windows.len(),
        layout: w.layout,
        mode: w.mode,
        record: record.filter(|_| w.mode != Mode::Find),
        view: w.view,
        focus,
    }
}

impl Engine {
    /// Before the top call's current step: runs its next pre trigger.
    /// True when a trigger's script was pushed (the step waits for it).
    pub(crate) fn pre_trigger(&mut self, run: &mut Run, host: &mut dyn Host) -> bool {
        let Some(top) = run.stack.top_mut() else {
            return false;
        };
        if top.body.pres.is_none() {
            let s = top.body.code.steps[top.pc].clone();
            let evs = self.pre_events(host, top, &s);
            top.body.left = None;
            top.body.leaves = evs.iter().any(|e| e.0 == event::OBJECT_EXIT);
            top.body.pres = Some(evs);
        }
        loop {
            let Some(top) = run.stack.top_mut() else {
                return false;
            };
            let Some(ev) = top
                .body
                .pres
                .as_mut()
                .filter(|v| !v.is_empty())
                .map(|v| v.remove(0))
            else {
                // Nothing refused: the step deals with the field itself.
                let w = host.window();
                if let Some(was) = top.body.left.take()
                    && (was.id, was.layout, w.field) == (w.id, w.layout, None)
                {
                    (w.field, w.object, w.selection) = (was.field, was.object, was.selection);
                    w.portal_row = was.portal_row;
                }
                return false;
            };
            // SCR-04 §2.3, §2.4: OnRecordCommit's script runs with the field
            // already left, and it stays left when the script refuses.
            if ev.0 == event::RECORD_COMMIT
                && std::mem::take(&mut top.body.leaves)
                && host.trigger(ev.0, ev.1).is_some()
            {
                top.body.left = Some(host.window().clone());
                host.window().leave_field();
            }
            // Get ( TriggerCurrentPanel ) and TriggerTargetPanel.
            let to = top.body.panels.iter().find(|p| Some(p.0) == ev.1);
            if let Some(&(control, to)) = to.filter(|_| ev.0 == event::PANEL_SWITCH) {
                let w = host.window();
                let (layout, fronts) = (w.layout, w.panels.clone());
                if let Some(l) = crate::seen_layout(host.db(), layout) {
                    let text = |id: Option<u64>| {
                        let ids = panels(l, control);
                        let i = ids.iter().position(|p| Some(*p) == id)?;
                        let o = l.objects.iter().find(|o| Some(o.id) == id)?;
                        Some(format!("{}\r{}", i + 1, o.name))
                    };
                    let o = l.objects.iter().find(|o| o.id == control);
                    let from = o.and_then(|o| front_panel(l, o, &fronts));
                    self.trigger.current_panel = text(from).unwrap_or_default();
                    self.trigger.target_panel = text(Some(to)).unwrap_or_default();
                }
            }
            if self.push_trigger(run, host, ev, Kind::Pre) {
                return true;
            }
        }
    }

    /// The pre events of step `s`, in FileMaker's order (object, record,
    /// layout, mode, window).
    fn pre_events(&mut self, host: &mut dyn Host, frame: &mut Frame, s: &Step) -> Vec<Ev> {
        let open = !(self.open.is_empty() && self.removed.is_empty());
        let obj = focus(host);
        let mode = host.window().mode;
        let leave = |v: &mut Vec<Ev>| {
            if let Some(o) = obj {
                v.push((event::OBJECT_EXIT, Some(o)));
            }
        };
        let commit = |v: &mut Vec<Ev>| {
            if open {
                v.push((event::RECORD_COMMIT, None));
            }
        };
        let mut v = Vec::new();
        match (&s.params, s.id) {
            (_, id::ENTER_BROWSE_MODE | id::ENTER_FIND_MODE | id::ENTER_PREVIEW_MODE) => {
                let to = match s.id {
                    id::ENTER_BROWSE_MODE => Mode::Browse,
                    id::ENTER_FIND_MODE => Mode::Find,
                    _ => Mode::Preview,
                };
                if to != mode {
                    leave(&mut v);
                    commit(&mut v);
                    v.push((event::MODE_EXIT, None));
                }
            }
            (_, id::COMMIT) => {
                leave(&mut v);
                commit(&mut v);
            }
            (StepParams::GoToRecord { .. }, _) => {
                leave(&mut v);
                commit(&mut v);
            }
            (StepParams::GoToLayout { dest, .. }, _) => {
                // Its calculation is worked out here only for a trigger.
                let calc = matches!(
                    dest,
                    LayoutDest::NameByCalc(_) | LayoutDest::NumberByCalc(_)
                );
                let evs = [
                    (event::OBJECT_EXIT, obj),
                    (event::RECORD_COMMIT, None),
                    (event::LAYOUT_EXIT, None),
                ];
                if calc && !evs.iter().any(|e| host.trigger(e.0, e.1).is_some()) {
                    return v;
                }
                let Ok(to) = self.layout_dest(host, frame, dest) else {
                    return v;
                };
                // The layout shown, or none (105): the record is committed
                // and nothing else happens.
                let goes = other_layout(host, to);
                if goes {
                    leave(&mut v);
                }
                commit(&mut v);
                if goes {
                    v.push((event::LAYOUT_EXIT, None));
                }
            }
            // The steps that commit the open record first. 🔸 That they
            // leave the active object too, as Go to Record.
            (_, id::DUPLICATE_RECORD)
                if mode != Mode::Find && Self::related_row(host).is_some() => {}
            (
                _,
                id::NEW_RECORD
                | id::DUPLICATE_RECORD
                | id::OMIT_RECORD
                | id::OMIT_MULTIPLE
                | id::SHOW_OMITTED
                | id::SORT
                | id::UNSORT
                | id::RELOOKUP
                | id::REPLACE_FIELD_CONTENTS
                | id::PERFORM_FIND_REPLACE
                | sid::SORT_BY_FIELD
                | sid::QUICK_FIND
                | sid::FIND_MATCHING
                | sid::IMPORT_RECORDS
                | sid::EXPORT_RECORDS,
            ) => {
                leave(&mut v);
                commit(&mut v);
            }
            (_, id::SHOW_ALL) => {
                leave(&mut v);
                commit(&mut v);
                if mode != Mode::Browse {
                    v.push((event::MODE_EXIT, None));
                }
            }
            (_, sid::MODIFY_LAST_FIND) => {
                leave(&mut v);
                commit(&mut v);
                if mode != Mode::Find {
                    v.push((event::MODE_EXIT, None));
                }
            }
            (_, id::PERFORM_FIND | sid::CONSTRAIN | sid::EXTEND) => {
                leave(&mut v);
                commit(&mut v);
                // No criteria (400): Find mode stays.
                let finds = s.options & fmp12::scripts::opt::RESTORE != 0
                    || matches!(&s.params, StepParams::Find { restore: true, .. })
                    || host
                        .window()
                        .requests
                        .iter()
                        .any(|r| !r.criteria.is_empty());
                if mode != Mode::Browse && finds {
                    v.push((event::MODE_EXIT, None));
                }
            }
            (_, sid::GO_TO_RELATED_RECORD) => {
                let Ok((target, layout, fits)) = Self::related_to(host, s) else {
                    return v;
                };
                // A new window: the one left behind keeps its layout.
                let stays = s.options & crate::steps::bit::NEW_WINDOW != 0 && fits.is_ok();
                if !stays {
                    leave(&mut v);
                }
                commit(&mut v);
                if !stays
                    && other_layout(host, layout)
                    && host.trigger(event::LAYOUT_EXIT, None).is_some()
                    && Self::related_records(host, s, target).is_ok()
                {
                    v.push((event::LAYOUT_EXIT, None));
                }
            }
            (_, crate::datafiles::GO_TO_LIST_OF_RECORDS) => {
                // A new window: the one left behind keeps its layout.
                if s.options & crate::steps::bit::NEW_WINDOW != 0 {
                    return v;
                }
                leave(&mut v);
                commit(&mut v);
                // Its calculation is worked out here only for the trigger.
                if host.trigger(event::LAYOUT_EXIT, None).is_none() {
                    return v;
                }
                let to = self.layout_dest(host, frame, &crate::datafiles::list_layout(s));
                if to.is_ok_and(|l| {
                    other_layout(host, l)
                        && host.db().layout_access(l) != fmp12::security::NO_ACCESS
                }) {
                    v.push((event::LAYOUT_EXIT, None));
                }
            }
            // The field stays active in the window left behind.
            (_, sid::SELECT_WINDOW) if open => {
                let name = self.window_name(host, frame, s).ok().flatten();
                if name.is_some_and(|n| matches!(self.window_at(host, &n), Ok(Some(_)))) {
                    commit(&mut v);
                }
            }
            (StepParams::GoToField { field, .. }, _) => {
                let w = host.window();
                let (at, named) = (w.field, w.object.clone());
                let own = |f| crate::field_object(host, f).is_some_and(|n| n == named);
                if *field != at || !(named.is_empty() || at.is_some_and(own)) {
                    leave(&mut v);
                }
                if let Some(f) = field.filter(|_| switches(host)) {
                    frame.body.panels = hidden_panels(host, shows_field(f));
                    v.extend(frame.body.panels.iter().map(switch));
                }
            }
            (StepParams::GoToObject { name, .. }, _) => {
                leave(&mut v);
                // Its calculation is worked out here only for a trigger.
                if switches(host)
                    && let Ok(Some(n)) = self.eval_opt(host, frame, name)
                {
                    let n = n.to_text();
                    frame.body.panels = hidden_panels(host, |o| {
                        navsteps::object_named([((), Some(&o.name))], &n).is_ok()
                    });
                    v.extend(frame.body.panels.iter().map(switch));
                }
            }
            (_, sid::NEXT_FIELD | sid::PREVIOUS_FIELD) => leave(&mut v),
            (_, sid::CLOSE_WINDOW) => {
                // SCR-16 §2.3: no such window (112), nothing closes.
                let front = match self.window_name(host, frame, s) {
                    Ok(Some(n)) => self.window_at(host, &n).map(|i| i.is_none()),
                    Ok(None) => Ok(true),
                    Err(e) => Err(e),
                };
                let Ok(front) = front else {
                    return v;
                };
                if front {
                    leave(&mut v);
                    commit(&mut v);
                    v.push((event::LAYOUT_EXIT, None));
                }
                v.push((event::WINDOW_CLOSE, None));
                if front && self.windows.is_empty() {
                    v.push((event::LAST_WINDOW_CLOSE, None));
                }
            }
            _ => {}
        }
        v
    }

    /// What the post triggers compare after the step about to run.
    pub(crate) fn watch(&self, host: &mut dyn Host) -> Seen {
        seen(self, host)
    }

    /// After a step: pushes the post triggers of what it changed (the
    /// first event's script on top, so it runs first). True if any.
    pub(crate) fn post_triggers(&mut self, run: &mut Run, host: &mut dyn Host, was: Seen) -> bool {
        let mut evs = std::mem::take(&mut self.reverted_events);
        if run.stack.is_empty() {
            return false;
        }
        let now = seen(self, host);
        if now.windows > was.windows {
            // 🔸 OnWindowOpen first: the order of the two kinds was not seen.
            evs.push((event::WINDOW_OPEN, None));
            evs.push((event::LAYOUT_ENTER, None));
            evs.push((event::MODE_ENTER, None));
            if now.record.is_some() {
                evs.push((event::RECORD_LOAD, None));
            }
        } else if now.window == was.window && now.windows == was.windows {
            let layout = now.layout != was.layout;
            if layout {
                evs.push((event::LAYOUT_ENTER, None));
            }
            if now.mode != was.mode {
                evs.push((event::MODE_ENTER, None));
            }
            if now.record.is_some() && (layout || now.record != was.record) {
                evs.push((event::RECORD_LOAD, None));
            }
            if now.view != was.view {
                evs.push((event::VIEW_CHANGE, None));
            }
            // Another record: its field is entered again (SCR-04 §2.6). Not
            // after a step that moved nothing: its error stays the last one.
            let again = now.mode == was.mode && now.record != was.record;
            let entered = now.focus != was.focus || layout || again;
            if let Some(o) = now.focus.filter(|_| entered) {
                evs.push((event::OBJECT_ENTER, Some(o)));
            }
        }
        let mut any = false;
        for ev in evs.into_iter().rev() {
            any |= self.push_trigger(run, host, ev, Kind::Post);
        }
        any
    }

    /// Pushes the script of the trigger set for `ev`, if any.
    fn push_trigger(&mut self, run: &mut Run, host: &mut dyn Host, ev: Ev, kind: Kind) -> bool {
        let Some((script, param)) = host.trigger(ev.0, ev.1) else {
            return false;
        };
        let by = Some(fired(ev, host));
        if run.stack.frames.iter().any(|f| f.body.fired == by) {
            return false;
        }
        let Some(i) = self.scripts.iter().position(|s| s.id == script) else {
            return false;
        };
        // As a missing script: the event goes on.
        if host.db().script_access(script) == fmp12::security::NO_ACCESS {
            return false;
        }
        let value = param
            .and_then(|c: Calc| {
                let mut frame = crate::bare_frame(host.window().layout);
                self.eval(host, &mut frame, &c).ok()
            })
            .unwrap_or_else(calc::Value::empty);
        self.push(host, run, i, value);
        // A file trigger's script (APP-02, as `fmstore::runtime` runs it)
        // starts as a launch and leaves the error state as it found it.
        let file = ev.0 >= event::FIRST_WINDOW_OPEN;
        let saved = file.then(|| self.session.save());
        if let Some(c) = run.stack.top_mut() {
            c.body.kind = kind;
            c.body.fired = by;
            c.body.saved = saved;
        }
        if file {
            self.session.launch();
        } else {
            self.session.last_error = 0;
        }
        true
    }

    /// A triggered call returned with `result`: a pre trigger's False
    /// cancels its step (error 20).
    pub(crate) fn trigger_returned(
        &mut self,
        run: &mut Run,
        host: &mut dyn Host,
        kind: Kind,
        result: &calc::Value,
    ) {
        if kind == Kind::Pre && !(result.is_empty() || result.truth()) {
            self.complete(run, host, crate::Flow::Next, CANCELED)
        }
    }
}
