//! Script triggers fired by script steps (`triggers.rs`): pre triggers
//! run before the step and a False result cancels it (error 20); post
//! triggers run after the step, before the next one.

use super::*;
use crate::steps::sid;
use fmp12::scripts::{LayoutDest, RecordDest};
use fmp12::triggers::event;

/// The People host with triggers: (event, object, script).
struct Trig {
    h: TestHost,
    on: Vec<(u16, Option<u64>, u32)>,
}

impl Host for Trig {
    fn db(&mut self) -> &mut Database {
        &mut self.h.db
    }
    fn window(&mut self) -> &mut Window {
        &mut self.h.win
    }
    fn error(&mut self, s: &Step, code: u32) -> bool {
        self.h.error(s, code)
    }
    fn trigger(&mut self, ev: u16, object: Option<u64>) -> Option<(u32, Option<Calc>)> {
        self.on
            .iter()
            .find(|t| t.0 == ev && t.1 == object)
            .map(|t| (t.2, None))
    }
}

/// Script `id`: `$$log` gets `tag` appended, then Exit Script [ `$$ok` ].
fn logger(id: u32, tag: &str) -> Script {
    script(
        id,
        vec![var("$$log", &format!("$$log & \"{tag}\"")), exit("$$ok")],
    )
}

fn host(on: &[(u16, Option<u64>, u32)]) -> Trig {
    let mut h = TestHost::new(PEOPLE);
    // Name and Age field objects on layout 1.
    for (id, f) in [(10, NAME), (11, AGE)] {
        h.db.layouts[0].objects.push(fmp12::layouts::LayoutObject {
            id,
            kind: 1,
            field: Some((0x104000 | T as u64, f as u64, 1)),
            ..Default::default()
        });
    }
    Trig { h, on: on.to_vec() }
}

fn engine(main: Vec<Step>, ok: bool) -> Engine {
    let mut scripts = vec![script(1, main)];
    for (id, tag) in [(2, "A"), (3, "B"), (4, "C"), (5, "D")] {
        scripts.push(logger(id, tag));
    }
    let mut e = Engine::new(scripts);
    e.session
        .globals
        .insert(("$$ok".into(), 1), Value::int(i64::from(ok)));
    e
}

fn next_record() -> Step {
    step(
        id::GO_TO_RECORD,
        StepParams::GoToRecord {
            dest: RecordDest::Next,
            exit_after_last: false,
            dialog: false,
        },
    )
}

fn global(e: &Engine, name: &str) -> String {
    e.session
        .globals
        .get(&(name.to_lowercase(), 1))
        .map(|v| v.to_text())
        .unwrap_or_default()
}

/// Go to Record on a modified record: OnRecordCommit before it (False
/// cancels with error 20, the record stays), OnRecordLoad after it and
/// before the next step.
#[test]
fn record_commit_and_load() {
    let main = vec![
        set_field(NAME, "\"Zed\""),
        next_record(),
        var("$$err", "Get(LastError)"),
        var("$$seen", "$$log"),
    ];
    let on = [
        (event::RECORD_COMMIT, None, 2),
        (event::RECORD_LOAD, None, 3),
    ];
    let mut h = host(&on);
    let mut e = engine(main.clone(), false);
    e.session.capture = true;
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$log"), "A");
    assert_eq!(global(&e, "$$err"), "20");
    assert_eq!(h.h.win.current, 0, "the step was canceled");
    assert!(!e.open.is_empty(), "still uncommitted");

    let mut h = host(&on);
    let mut e = engine(main, true);
    e.perform(&mut h, 1, None);
    assert_eq!(
        global(&e, "$$seen"),
        "AB",
        "OnRecordLoad ran before the next step"
    );
    assert_eq!(global(&e, "$$err"), "0");
    assert_eq!(h.h.win.current, 1);
    assert!(h.h.errors.is_empty());
}

/// SCR-04 v1.2 §2.7 (G09): a trigger fired by a step is a sub-script
/// for errors: `Get ( LastError )` is 0 at its start, and the caller then
/// reads its last error (here 102), not the step's own 0.
#[test]
fn trigger_last_error_is_passed_back() {
    let no_field = || {
        step(
            id::SET_FIELD,
            StepParams::SetField {
                field: None,
                value: None,
                repetition: None,
            },
        )
    };
    let main = vec![
        step(id::SET_ERROR_CAPTURE, StepParams::Switch(true)),
        next_record(),
        var("$$err", "Get(LastError)"),
    ];
    let mut e = engine(main, true);
    e.scripts
        .push(script(6, vec![var("$$in", "Get(LastError)"), no_field()]));
    let mut h = host(&[(event::RECORD_LOAD, None, 6)]);
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$in"), "0");
    assert_eq!(global(&e, "$$err"), error::FIELD_MISSING.to_string());
}

/// Enter Find Mode: OnModeExit (False keeps Browse mode), OnModeEnter
/// after; Enter Browse Mode back fires both again.
#[test]
fn mode_exit_and_enter() {
    let find = step(
        id::ENTER_FIND_MODE,
        StepParams::Find {
            pause: false,
            restore: false,
            requests: vec![],
        },
    );
    let browse = step(id::ENTER_BROWSE_MODE, StepParams::Mode { pause: false });
    let on = [(event::MODE_EXIT, None, 2), (event::MODE_ENTER, None, 3)];
    let mut h = host(&on);
    let mut e = engine(vec![find.clone()], false);
    e.perform(&mut h, 1, None);
    assert_eq!(h.h.win.mode, Mode::Browse);
    assert_eq!(global(&e, "$$log"), "A");
    // Without Set Error Capture, FileMaker reports the canceled step.
    assert_eq!(h.h.errors, [20]);

    let mut h = host(&on);
    let mut e = engine(vec![find, browse], true);
    e.perform(&mut h, 1, None);
    assert_eq!(h.h.win.mode, Mode::Browse);
    assert_eq!(global(&e, "$$log"), "ABAB");
}

/// Revert Record: OnRecordRevert runs once the values are back, and its
/// False changes nothing (SCR-04 §2.4).
#[test]
fn record_revert() {
    let main = vec![set_field(NAME, "\"Zed\""), plain(id::REVERT_RECORD)];
    let on = [(event::RECORD_REVERT, None, 2)];
    let mut h = host(&on);
    let mut e = engine(main.clone(), false);
    e.perform(&mut h, 1, None);
    assert_eq!(h.h.db.tables[0].records[0].values[&NAME], "Ann");
    assert_eq!(h.h.win.field, None);
    let mut h = host(&on);
    let mut e = engine(main, true);
    e.perform(&mut h, 1, None);
    assert_eq!(h.h.db.tables[0].records[0].values[&NAME], "Ann");
    assert_eq!(global(&e, "$$log"), "A");
}

/// Go to Layout: OnLayoutExit before (False stays), then OnLayoutEnter
/// and OnRecordLoad in that order.
#[test]
fn layout_exit_enter_load() {
    let go = step(
        id::GO_TO_LAYOUT,
        StepParams::GoToLayout {
            dest: LayoutDest::Layout(2),
            animation: 0,
        },
    );
    let on = [
        (event::LAYOUT_EXIT, None, 2),
        (event::LAYOUT_ENTER, None, 3),
        (event::RECORD_LOAD, None, 4),
    ];
    let mut h = host(&on);
    let mut e = engine(vec![go.clone()], false);
    e.perform(&mut h, 1, None);
    assert_eq!(h.h.win.layout, 1);
    let mut h = host(&on);
    let mut e = engine(vec![go], true);
    e.perform(&mut h, 1, None);
    assert_eq!(h.h.win.layout, 2);
    assert_eq!(global(&e, "$$log"), "ABC");
}

/// Go to Field: OnObjectExit of the active field (False keeps it), then
/// OnObjectEnter of the new one. A triggered script's own steps fire
/// triggers too, but not the one it runs for.
#[test]
fn object_exit_keeps_focus() {
    let go = |f| {
        step(
            id::GO_TO_FIELD,
            StepParams::GoToField {
                field: Some(field(f)),
                select: false,
            },
        )
    };
    let on = [
        (event::OBJECT_EXIT, Some(10), 2),
        (event::OBJECT_ENTER, Some(10), 3),
        (event::OBJECT_ENTER, Some(11), 4),
    ];
    let mut h = host(&on);
    let mut e = engine(vec![go(NAME), go(AGE)], false);
    e.session.capture = true;
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$log"), "BA");
    assert_eq!(h.h.win.field, Some(field(NAME)), "the focus stays");
    let mut h = host(&on);
    let mut e = engine(vec![go(NAME), go(AGE)], true);
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$log"), "BAC");
    assert_eq!(h.h.win.field, Some(field(AGE)));

    // Script 2 (OnObjectExit) itself goes to Age: OnObjectEnter fires, and
    // the step then finds the focus already there.
    let mut h = host(&on);
    let mut e = engine(vec![go(NAME), go(AGE)], true);
    e.scripts[1].steps.insert(0, go(AGE));
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$log"), "BCA");
    assert_eq!(h.h.win.field, Some(field(AGE)));
}

/// Close Window after New Window: OnWindowOpen after New Window,
/// OnWindowClose before Close Window (False keeps the window open).
#[test]
fn window_open_close() {
    let main = vec![plain(sid::NEW_WINDOW), plain(sid::CLOSE_WINDOW)];
    let on = [
        (event::WINDOW_OPEN, None, 2),
        (event::WINDOW_CLOSE, None, 3),
    ];
    let mut h = host(&on);
    let mut e = engine(main.clone(), false);
    e.session.globals.insert(("$$ok".into(), 1), Value::empty());
    // Script 3 returns False; script 2's empty result does not cancel.
    e.scripts[2].steps[1] = exit("0");
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$log"), "AB");
    assert_eq!(e.windows.len(), 1, "kept open");
    let mut h = host(&on);
    let mut e = engine(main, true);
    e.perform(&mut h, 1, None);
    assert_eq!(e.windows.len(), 0);
}

/// Set Field does not fire OnObjectModify (FileMaker: it changes the
/// data, not the layout object).
#[test]
fn set_field_fires_no_modify() {
    let go = step(
        id::GO_TO_FIELD,
        StepParams::GoToField {
            field: Some(field(NAME)),
            select: false,
        },
    );
    let mut h = host(&[(event::OBJECT_MODIFY, Some(10), 2)]);
    let mut e = engine(vec![go, set_field(NAME, "\"Zed\"")], true);
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$log"), "");
}

/// FileMaker 26: the triggers of a layout the account has no access to
/// run as on any other.
#[test]
fn a_layout_without_access_has_its_triggers() {
    use fmp12::security::{LAYOUTS, NO_ACCESS};
    let mut h = host(&[
        (event::LAYOUT_ENTER, None, 2),
        (event::RECORD_LOAD, None, 3),
        (event::VIEW_CHANGE, None, 4),
        (event::LAYOUT_EXIT, None, 5),
    ]);
    h.h.db.access = super::privileges::access(|s| s.set_item(LAYOUTS, Some(2), NO_ACCESS, 0));
    let to = |l| {
        let dest = LayoutDest::Layout(l);
        step(
            id::GO_TO_LAYOUT,
            StepParams::GoToLayout { dest, animation: 0 },
        )
    };
    let main = vec![to(2), super::steps::rawp(sid::VIEW_AS, &[], 2, 3), to(1)];
    let mut e = engine(main, true);
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$log"), "DABCDAB");
}

/// Every step that commits the open record runs OnRecordCommit first;
/// False cancels the step, the record stays open.
#[test]
fn steps_that_commit_fire_record_commit() {
    let find = |id, restore| {
        step(
            id,
            StepParams::Find {
                pause: false,
                restore,
                requests: vec![],
            },
        )
    };
    let omit = step(
        id::OMIT_MULTIPLE,
        StepParams::Records {
            dialog: false,
            count: None,
        },
    );
    let sort = step(
        id::SORT,
        StepParams::Sort {
            dialog: false,
            restore: true,
            keys: vec![],
        },
    );
    let steps = [
        plain(id::NEW_RECORD),
        plain(id::DUPLICATE_RECORD),
        plain(id::SHOW_ALL),
        plain(id::SHOW_OMITTED),
        plain(id::OMIT_RECORD),
        omit,
        sort,
        plain(id::UNSORT),
        find(id::PERFORM_FIND, true),
        plain(sid::MODIFY_LAST_FIND),
        plain(id::RELOOKUP),
        plain(sid::QUICK_FIND),
    ];
    for s in steps {
        let what = s.id;
        let main = vec![
            set_field(NAME, "\"Zed\""),
            s,
            var("$$err", "Get(LastError)"),
        ];
        let mut h = host(&[(event::RECORD_COMMIT, None, 2)]);
        let mut e = engine(main, false);
        e.session.capture = true;
        e.perform(&mut h, 1, None);
        assert_eq!(global(&e, "$$log"), "A", "step {what}");
        assert_eq!(global(&e, "$$err"), "20", "step {what}");
        assert!(!e.open.is_empty(), "step {what}: still uncommitted");
        assert_eq!(h.h.db.tables[0].records.len(), 4, "step {what}");
        assert_eq!(h.h.win.mode, Mode::Browse, "step {what}");
    }
}

/// Show All and Perform Find from Find mode leave it: OnModeExit, then
/// OnModeEnter. A find without criteria (400) stays there.
#[test]
fn finds_leave_find_mode() {
    let enter = |id, restore| {
        step(
            id,
            StepParams::Find {
                pause: false,
                restore,
                requests: vec![],
            },
        )
    };
    let on = [(event::MODE_EXIT, None, 2), (event::MODE_ENTER, None, 3)];
    let run = |then: Vec<Step>| {
        let mut h = host(&on);
        let mut main = vec![enter(id::ENTER_FIND_MODE, false)];
        main.extend(then);
        let mut e = engine(main, true);
        e.session.capture = true;
        e.perform(&mut h, 1, None);
        (global(&e, "$$log"), h.h.win.mode)
    };
    assert_eq!(
        run(vec![plain(id::SHOW_ALL)]),
        ("ABAB".into(), Mode::Browse)
    );
    let find = enter(id::PERFORM_FIND, false);
    let all = vec![set_field(NAME, "\"Ann\""), find.clone()];
    assert_eq!(run(all), ("ABAB".into(), Mode::Browse));
    assert_eq!(run(vec![find]), ("AB".into(), Mode::Find));
}

/// Go to Layout by a name no layout has (105) fires nothing (seen in
/// FileMaker); by the name of another one it does.
#[test]
fn go_to_layout_by_name_fires_when_it_goes() {
    let by = |n: &str| {
        let dest = LayoutDest::NameByCalc(c(&format!("\"{n}\"")));
        step(
            id::GO_TO_LAYOUT,
            StepParams::GoToLayout { dest, animation: 0 },
        )
    };
    let mut h = host(&[(event::LAYOUT_EXIT, None, 2)]);
    let other =
        h.h.db
            .layouts
            .iter()
            .find(|l| l.id == 2)
            .unwrap()
            .name
            .clone();
    let mut e = engine(vec![by("No such layout")], true);
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$log"), "");
    let mut e = engine(vec![by(&other)], true);
    e.perform(&mut h, 1, None);
    assert_eq!((global(&e, "$$log"), h.h.win.layout), ("A".into(), 2));
}

/// New Window: OnLayoutEnter, OnModeEnter and OnRecordLoad in the new
/// window, no OnLayoutExit; Close Window: OnLayoutExit only (seen in
/// FileMaker), whose False keeps the window.
#[test]
fn new_window_enters_its_layout() {
    let on = [
        (event::LAYOUT_ENTER, None, 2),
        (event::MODE_ENTER, None, 3),
        (event::RECORD_LOAD, None, 4),
        (event::LAYOUT_EXIT, None, 5),
    ];
    let main = vec![
        plain(sid::NEW_WINDOW),
        var("$$new", "$$log"),
        plain(sid::CLOSE_WINDOW),
    ];
    let mut h = host(&on);
    let mut e = engine(main.clone(), true);
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$new"), "ABC");
    assert_eq!(global(&e, "$$log"), "ABCD");
    assert_eq!(e.windows.len(), 0);
    let mut h = host(&on);
    let mut e = engine(main, false);
    e.session.capture = true;
    e.perform(&mut h, 1, None);
    assert_eq!(e.windows.len(), 1, "kept open");
}

/// SCR-04 §2.6: Go to Record with a field active: OnObjectExit,
/// OnRecordCommit, OnRecordLoad, OnObjectEnter. Delete Record: the record
/// that takes its place is loaded.
#[test]
fn another_record_is_loaded_and_its_field_entered() {
    let go = step(
        id::GO_TO_FIELD,
        StepParams::GoToField {
            field: Some(field(NAME)),
            select: false,
        },
    );
    let on = [
        (event::OBJECT_EXIT, Some(10), 2),
        (event::RECORD_COMMIT, None, 3),
        (event::RECORD_LOAD, None, 4),
        (event::OBJECT_ENTER, Some(10), 5),
    ];
    let mut h = host(&on);
    let mut e = engine(vec![go, set_field(NAME, "\"Zed\""), next_record()], true);
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$log"), "DABCD");
    let delete = step(
        id::DELETE_RECORD,
        StepParams::Records {
            dialog: false,
            count: None,
        },
    );
    let mut h = host(&on);
    let mut e = engine(vec![delete], true);
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$log"), "C");
}

/// Go to Related Record: OnLayoutExit when it changes the layout, not when
/// nothing is related (101) nor from the window a new one leaves behind.
#[test]
fn go_to_related_record_leaves_the_layout() {
    let (h, _) = lookup_host();
    let to = |n: &str| h.db.occurrences.iter().find(|o| o.name == n).unwrap().id;
    let layout = |n: &str| h.db.layouts.iter().find(|l| l.name == n).unwrap().id;
    let (cto, clients, invoices) = (to("Clients"), layout("Clients"), layout("Invoices"));
    let gtrr = |options| {
        let lo = (cto - 128) as u16;
        let mut s = super::steps::rawp(sid::GO_TO_RELATED_RECORD, &[], options, 5);
        s.raw[6..9].copy_from_slice(&[2, 1, clients as u8]);
        s.raw_params
            .kv
            .insert((vec![128], 17), vec![3, 0xD0, (lo >> 8) as u8, lo as u8]);
        s
    };
    let on = vec![
        (event::LAYOUT_EXIT, None, 2),
        (event::LAYOUT_ENTER, None, 3),
    ];
    let mut t = Trig { h, on };
    let win = t.h.win.clone();
    for (options, related, log) in [
        (0x200_0000, true, "AB"),
        (0x202_0000, true, "B"),
        (0x200_0000, false, ""),
    ] {
        t.h.win = win.clone();
        assert_eq!(t.h.win.layout, invoices);
        if !related {
            t.h.win.found.clear();
        }
        let mut e = engine(vec![gtrr(options)], true);
        e.session.capture = true;
        e.perform(&mut t, 1, None);
        assert_eq!(global(&e, "$$log"), log, "{options:#x} {related}");
    }
}

/// A loop that ends on error 101 ends with OnObjectEnter on the active
/// field: a Go to Record that went nowhere does not enter it again, so
/// its error stays the last one.
#[test]
fn a_go_to_record_that_fails_enters_nothing() {
    let go = step(
        id::GO_TO_FIELD,
        StepParams::GoToField {
            field: Some(field(NAME)),
            select: false,
        },
    );
    let mut h = host(&[(event::OBJECT_ENTER, Some(10), 2)]);
    let main = vec![go, next_record(), next_record(), next_record()];
    let main = [main, vec![next_record(), var("$$err", "Get(LastError)")]].concat();
    let mut e = engine(main, true);
    e.session.capture = true;
    e.perform(&mut h, 1, None);
    assert_eq!(h.h.win.current, 3);
    assert_eq!(global(&e, "$$err"), "101");
    assert_eq!(global(&e, "$$log"), "AAAA", "the field, then three records");
}

/// The user's move to another record during Pause/Resume Script is not the
/// step's: OnRecordLoad is the application's to fire. The next step's own
/// move fires it.
#[test]
fn a_pause_fires_no_trigger_for_the_users_move() {
    let pause = step(id::PAUSE_RESUME, StepParams::Pause(None));
    let mut h = host(&[(event::RECORD_LOAD, None, 2)]);
    let mut e = engine(vec![pause, var("$$log", "$$log & \"-\"")], true);
    let mut run = e.start(&mut h, 1, None);
    let st = run.resume(&mut e, &mut h, Answer::Start);
    assert_eq!(st, Status::Suspended(Suspend::Pause(None)));
    h.h.win.current = 2;
    let st = run.resume(&mut e, &mut h, Answer::Continue);
    assert!(matches!(st, Status::Finished(_)), "{st:?}");
    let log = &e.session.globals[&("$$log".to_string(), 1)];
    assert_eq!(log.to_text(), "-");
}

/// SCR-04 §2.3, §2.4: OnRecordCommit's script sees no active field, and none
/// is active when it refuses the commit.
#[test]
fn record_commit_runs_with_the_field_left() {
    let go = step(
        id::GO_TO_FIELD,
        StepParams::GoToField {
            field: Some(field(NAME)),
            select: false,
        },
    );
    let mut h = host(&[(event::RECORD_COMMIT, None, 6)]);
    let see = super::steps::var_c(&h.h, "$$seen", "\"[\" & Get ( ActiveFieldName ) & \"]\"");
    let main = vec![go, set_field(NAME, "\"Zed\""), plain(id::COMMIT)];
    let mut e = engine(main, true);
    e.scripts.push(script(6, vec![see, exit("0")]));
    e.session.capture = true;
    e.perform(&mut h, 1, None);
    assert_eq!(global(&e, "$$seen"), "[]");
    assert_eq!(h.h.win.field, None);
    assert_eq!(e.open.len(), 1, "not committed");
}

/// SCR-16 §2.3: Close Window on a window that is not there is 112 and runs
/// no OnWindowClose script; names compare whatever their case.
#[test]
fn closing_a_missing_window_fires_nothing() {
    let on = [
        (event::WINDOW_CLOSE, None, 2),
        (event::LAST_WINDOW_CLOSE, None, 3),
    ];
    for (name, error, log) in [("zz", 112, ""), ("ÉTÉ", 0, "AB")] {
        let mut h = host(&on);
        h.h.win.name = "Été".into();
        let name = super::steps::calc(&h.h, &format!("\"{name}\""));
        let close = super::steps::rawp(sid::CLOSE_WINDOW, &[name], 0, 1);
        let mut e = engine(vec![close], true);
        let o = e.perform(&mut h, 1, None);
        assert_eq!(global(&e, "$$log"), log);
        if error != 0 {
            assert_eq!(o.last_error, error);
        }
    }
}
