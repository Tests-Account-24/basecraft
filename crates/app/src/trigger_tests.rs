//! Script triggers fired by the app (`triggers.rs`), driven through
//! `egui_kittest` on the Shop file of `ui_tests` (Invoices layout: fields
//! ClientId, ClientName, Size, objects 100–102).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use fmp12::scripts::{Script, Step, StepParams, id};
use fmp12::triggers::{Trigger, event};

use super::*;
use crate::ui_tests::{click_input, harness_for, retype, shop_app};

fn calc(app: &App, src: &str) -> fmp12::scripts::Calc {
    let names = script::text::Names {
        db: &app.doc.as_ref().unwrap().db,
        scripts: &app.engine.as_ref().unwrap().scripts,
    };
    names.compile(src).unwrap()
}

/// Script `id`: `$$<var>` = `value`, then Exit Script [ `result` ].
pub(crate) fn script(app: &mut App, sid: u32, var: &str, value: &str, result: Option<&str>) {
    let mut set = Step::new(id::SET_VARIABLE);
    set.params = StepParams::SetVariable {
        name: format!("$${var}"),
        value: Some(calc(app, value)),
        repetition: None,
    };
    let mut steps = vec![set];
    if let Some(r) = result {
        let mut exit = Step::new(id::EXIT_SCRIPT);
        exit.params = StepParams::ExitScript(Some(calc(app, r)));
        steps.push(exit);
    }
    let e = app.engine.as_mut().unwrap();
    e.scripts.retain(|s| s.id != sid);
    e.scripts.push(Script {
        id: sid,
        name: format!("Trigger {sid}"),
        options: 0,
        steps,
    });
}

pub(crate) fn trigger(event: u16, script: u32) -> Trigger {
    Trigger {
        event,
        script,
        modes: fmp12::triggers::mode::BROWSE,
        parameter: None,
    }
}

fn layout_id(app: &App) -> u32 {
    app.doc.as_ref().unwrap().layouts[app.layout].id
}

pub(crate) fn on_object(app: &mut App, object: u64, t: Trigger) {
    let l = layout_id(app);
    let d = app.doc.as_mut().unwrap();
    d.triggers.objects.entry((l, object)).or_default().push(t);
}

fn on_layout(app: &mut App, t: Trigger) {
    let l = layout_id(app);
    let d = app.doc.as_mut().unwrap();
    d.triggers.layouts.entry(l).or_default().push(t);
}

pub(crate) fn global(h: &Harness<'_, App>, var: &str) -> String {
    let g = &h.state().engine.as_ref().unwrap().session.globals;
    g.get(&(var.to_lowercase(), 1))
        .map(|v| v.to_text())
        .unwrap_or_default()
}

fn invoice(h: &Harness<'_, App>, field: &str) -> String {
    let db = &h.state().doc.as_ref().unwrap().db;
    let t = db.tables.iter().find(|t| t.name == "Invoices").unwrap();
    let f = t.field_by_name(field).unwrap().id;
    db.value(t.id, 0, f).to_text()
}

/// The field being edited has the keyboard focus.
fn in_field(h: &Harness<'_, App>) -> bool {
    let ctx = &h.ctx;
    toolbar::last_focus(ctx).is_some_and(|f| ctx.memory(|m| m.has_focus(f.id)))
}

/// OnObjectValidate returning False keeps the focus in the modified field
/// (no OnObjectSave, no OnObjectExit); returning True lets it go.
#[test]
fn object_validate_cancels() {
    let mut app = shop_app();
    script(&mut app, 90, "v", "$$v + 1", Some("$$allow"));
    script(&mut app, 91, "saved", "$$saved + 1", None);
    script(&mut app, 92, "exited", "$$exited + 1", None);
    on_object(&mut app, 100, trigger(event::OBJECT_VALIDATE, 90));
    on_object(&mut app, 100, trigger(event::OBJECT_SAVE, 91));
    on_object(&mut app, 100, trigger(event::OBJECT_EXIT, 92));
    let mut h = harness_for(app);
    h.run_steps(3);
    // Leaving without a change: no validation.
    click_input(&mut h, 0);
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    assert_eq!(
        (global(&h, "$$v"), global(&h, "$$exited")),
        ("".into(), "1".into())
    );
    // $$allow is empty: Exit Script [ "" ] would not cancel, so set it to 0.
    h.state_mut()
        .engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(0));
    retype(&mut h, 0, "2");
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    assert_eq!(global(&h, "$$v"), "1");
    assert_eq!(global(&h, "$$saved"), "");
    assert_eq!(global(&h, "$$exited"), "1");
    assert!(in_field(&h), "the field keeps the focus");
    // Allowed: saved and exited, in that order after the validation.
    h.state_mut()
        .engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(1));
    h.key_press(egui::Key::Tab);
    h.run_steps(4);
    assert_eq!(global(&h, "$$v"), "2", "still modified: validated again");
    assert_eq!(global(&h, "$$saved"), "1");
    assert_eq!(global(&h, "$$exited"), "2");
    assert_eq!(invoice(&h, "ClientId"), "2");
}

/// OnObjectKeystroke sees each keystroke (Get ( TriggerKeystroke )) and a
/// False result drops it.
#[test]
fn object_keystroke_filters() {
    let mut app = shop_app();
    script(
        &mut app,
        90,
        "keys",
        "$$keys & Get ( TriggerKeystroke )",
        Some("Get ( TriggerKeystroke ) <> \"x\""),
    );
    on_object(&mut app, 101, trigger(event::OBJECT_KEYSTROKE, 90));
    let mut h = harness_for(app);
    h.run_steps(3);
    let before = invoice(&h, "ClientName");
    click_input(&mut h, 1);
    for c in ["a", "x", "b"] {
        h.event(egui::Event::Text(c.into()));
        h.run_steps(1);
    }
    h.run_steps(2);
    assert_eq!(global(&h, "$$keys"), "axb");
    let after = invoice(&h, "ClientName");
    assert_eq!(after.len(), before.len() + 2, "{before:?} -> {after:?}");
    assert!(!after.contains('x') && after.contains('a') && after.contains('b'));
}

/// A keystroke trigger gets each arrow key's code as FileMaker's help on
/// `Code` lists them.
#[test]
fn the_arrows_have_their_own_codes() {
    use egui::Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
    let mut app = shop_app();
    let codes = "$$codes & Code ( Get ( TriggerKeystroke ) ) & \" \"";
    script(&mut app, 90, "codes", codes, None);
    on_layout(&mut app, trigger(event::LAYOUT_KEYSTROKE, 90));
    let mut h = harness_for(app);
    h.run_steps(3);
    for key in [ArrowLeft, ArrowUp, ArrowRight, ArrowDown] {
        h.key_press(key);
        h.run_steps(2);
    }
    assert_eq!(global(&h, "$$codes"), "28 29 30 31 ");
}

/// SCR-04 §2.2, G03: back in Browse mode from Find or Layout mode by hand,
/// OnModeEnter then OnRecordLoad; not for a layout left to close the file.
#[test]
fn back_in_browse_mode_loads_the_record() {
    let mut app = shop_app();
    script(&mut app, 90, "log", "$$log & \"M\"", None);
    script(&mut app, 91, "log", "$$log & \"R\"", None);
    let l = app.doc.as_ref().unwrap().layouts[app.layout].id;
    // OnModeEnter runs in Find mode too, by default.
    let mut enter = trigger(event::MODE_ENTER, 90);
    enter.modes |= fmp12::triggers::mode::FIND;
    let both = vec![enter, trigger(event::RECORD_LOAD, 91)];
    app.doc.as_mut().unwrap().triggers.layouts.insert(l, both);
    let mut h = harness_for(app);
    h.run_steps(3);
    let mut was = global(&h, "$$log");
    let mut now = |h: &mut Harness<'static, App>, more: &str| {
        h.run_steps(4);
        was += more;
        assert_eq!(global(h, "$$log"), was);
    };
    h.state_mut().start_find();
    now(&mut h, "M");
    h.state_mut().browse_mode();
    now(&mut h, "MR");
    h.state_mut().start_find();
    now(&mut h, "M");
    h.state_mut().cancel_find();
    now(&mut h, "MR");
    h.state_mut().enter_layout();
    now(&mut h, "");
    h.state_mut().browse_mode();
    now(&mut h, "MR");
    h.state_mut().enter_layout();
    let ds = h.state_mut().designer.as_mut().unwrap();
    ds.insert_new_text("x".into(), 0);
    assert!(!h.state_mut().quit());
    now(&mut h, "");
    h.get_by_label(tr("No")).click();
    now(&mut h, "");
    assert_eq!(h.state().mode(), Mode::Browse);
}

/// OnModeExit returning False keeps Browse mode (Ctrl+F does nothing).
#[test]
fn mode_exit_cancels() {
    let mut app = shop_app();
    script(&mut app, 90, "left", "$$left + 1", Some("$$allow"));
    on_layout(&mut app, trigger(event::MODE_EXIT, 90));
    app.engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(0));
    let mut h = harness_for(app);
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(3);
    assert_eq!(h.state().mode(), Mode::Browse);
    assert_eq!(global(&h, "$$left"), "1");
    h.state_mut()
        .engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(1));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(3);
    assert_eq!(h.state().mode(), Mode::Find);
}

/// SCR-04 §2.4: OnRecordRevert runs once the values are back; False keeps
/// nothing.
#[test]
fn record_revert_trigger() {
    let mut app = shop_app();
    script(
        &mut app,
        90,
        "reverts",
        "$$reverts & Invoices::Size",
        Some("$$allow"),
    );
    on_layout(&mut app, trigger(event::RECORD_REVERT, 90));
    app.engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(0));
    let mut h = harness_for(app);
    h.run_steps(3);
    let revert = |h: &mut Harness<'_, App>| {
        // A change to the record, as ui_tests' Revert test makes it.
        let app = h.state_mut();
        let d = app.doc.as_mut().unwrap();
        let t =
            d.db.tables
                .iter_mut()
                .find(|t| t.name == "Invoices")
                .unwrap();
        let f = t.field_by_name("Size").unwrap().id;
        t.records[0].values.insert(f, "L".into());
        app.editing = Some((t.id, 0));
        h.get_by_label(tr("Records")).click();
        h.run_steps(2);
        h.get_by_label_contains("Revert Record").click();
        h.run_steps(1);
        h.run_steps(2);
        h.get_by_label("Revert").click();
        h.run_steps(3);
    };
    revert(&mut h);
    assert_eq!(global(&h, "$$reverts"), "M");
    assert_eq!(invoice(&h, "Size"), "M");
    h.state_mut()
        .engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(1));
    revert(&mut h);
    assert_eq!(global(&h, "$$reverts"), "MM");
    assert_eq!(invoice(&h, "Size"), "M");
}

/// OnWindowOpen after Window › New Window; OnWindowClose and
/// OnLastWindowClose can keep a window open.
#[test]
fn window_open_and_close() {
    let mut app = shop_app();
    script(&mut app, 90, "opened", "$$opened + 1", None);
    script(&mut app, 91, "closing", "$$closing + 1", Some("$$allow"));
    script(&mut app, 92, "last", "$$last + 1", Some("0"));
    let d = app.doc.as_mut().unwrap();
    d.triggers.file = vec![
        trigger(event::WINDOW_OPEN, 90),
        trigger(event::WINDOW_CLOSE, 91),
        trigger(event::LAST_WINDOW_CLOSE, 92),
    ];
    app.engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(0));
    let mut h = harness_for(app);
    h.run_steps(3);
    h.get_by_label(tr("Window")).click();
    h.run_steps(2);
    h.get_by_label(tr("New Window")).click();
    h.run_steps(4);
    assert_eq!(h.state().window_names().len(), 2);
    assert_eq!(global(&h, "$$opened"), "1");
    // Kept open by OnWindowClose.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    h.run_steps(3);
    assert_eq!(h.state().window_names().len(), 2);
    assert_eq!(global(&h, "$$closing"), "1");
    h.state_mut()
        .engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(1));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    h.run_steps(3);
    assert_eq!(h.state().window_names().len(), 1);
    assert_eq!(global(&h, "$$last"), "");
    // The last window: OnLastWindowClose returns False, the file stays open.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    h.run_steps(3);
    assert_eq!(global(&h, "$$last"), "1");
    assert!(h.state().doc.is_some());
}

/// OnPanelSwitch: Get ( TriggerCurrentPanel ) / Get ( TriggerTargetPanel )
/// are "index¶name"; False keeps the front panel.
#[test]
fn panel_switch() {
    let mut app = shop_app();
    let l = app.layout;
    let d = app.doc.as_mut().unwrap();
    let objs = &mut d.layouts[l].objects;
    objs.push(fmp12::layouts::LayoutObject {
        id: 200,
        kind: 11,
        ..Default::default()
    });
    for (n, name) in [(201, "One"), (202, "Two")] {
        objs.push(fmp12::layouts::LayoutObject {
            id: n,
            kind: 12,
            parent: Some(200),
            name: name.into(),
            ..Default::default()
        });
    }
    script(
        &mut app,
        90,
        "panels",
        "Get ( TriggerCurrentPanel ) & \"|\" & Get ( TriggerTargetPanel )",
        Some("$$allow"),
    );
    on_object(&mut app, 200, trigger(event::PANEL_SWITCH, 90));
    let g = |app: &App| {
        let g = &app.engine.as_ref().unwrap().session.globals;
        g.get(&("$$panels".into(), 1)).map(|v| v.to_text())
    };
    app.engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(0));
    let before = app.tabs.clone();
    app.tabs.insert(200, 202);
    app.panel_switches(&before);
    assert_eq!(g(&app).as_deref(), Some("1\rOne|2\rTwo"));
    assert_eq!(app.tabs.get(&200), None);
    app.engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(1));
    app.tabs.insert(200, 202);
    app.panel_switches(&before);
    assert_eq!(app.tabs.get(&200), Some(&202));
}

/// OnWindowTransaction after a commit gets FileMaker's JSON; OnViewChange
/// after View as Table.
#[test]
fn window_transaction_and_view_change() {
    let mut app = shop_app();
    script(&mut app, 90, "json", "Get ( ScriptParameter )", None);
    script(&mut app, 91, "view", "$$view + 1", None);
    app.doc.as_mut().unwrap().triggers.file = vec![trigger(event::WINDOW_TRANSACTION, 90)];
    on_layout(&mut app, trigger(event::VIEW_CHANGE, 91));
    let mut h = harness_for(app);
    h.run_steps(3);
    retype(&mut h, 2, "S");
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert!(h.state_mut().commit());
    h.run_steps(3);
    let id = {
        let db = &h.state().doc.as_ref().unwrap().db;
        db.tables
            .iter()
            .find(|t| t.name == "Invoices")
            .unwrap()
            .records[0]
            .id
    };
    assert_eq!(
        global(&h, "$$json"),
        format!("{{\"Shop\":{{\"Invoices\":[[\"Modified\",{id},\"\"]]}}}}")
    );
    // However many records: more than one text constant holds.
    let t = h.state().table().unwrap();
    h.state_mut().window_transaction("Deleted", t, &[0; 3000]);
    h.run_steps(3);
    let json = global(&h, "$$json");
    let row = format!("[\"Deleted\",{id},\"\"]");
    assert!(json.len() > 0x8000 && json.ends_with(&format!(",{row}]}}}}")));
    assert_eq!(json.matches(&row).count(), 3000);
    // LAY-D6 R30: another view shows the default panels.
    h.state_mut().view = View::Form;
    h.state_mut().tabs.insert(9999, 1);
    h.get_by_label(crate::toolbar::tx("Table View")).click();
    h.run_steps(3);
    assert_eq!(global(&h, "$$view"), "1");
    assert!(h.state().tabs.is_empty());
}

/// OnRecordCommit runs before the commit, the record still open: False
/// keeps it open and uncommitted (no OnWindowTransaction), True commits.
#[test]
fn record_commit_runs_before_and_cancels() {
    let mut app = shop_app();
    script(
        &mut app,
        90,
        "open",
        "$$open & \"[\" & $$tx & \"]\" & Invoices::Size & Get ( RecordOpenState )",
        Some("$$allow"),
    );
    script(&mut app, 91, "tx", "$$tx + 1", None);
    on_layout(&mut app, trigger(event::RECORD_COMMIT, 90));
    app.doc.as_mut().unwrap().triggers.file = vec![trigger(event::WINDOW_TRANSACTION, 91)];
    app.engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(0));
    let mut h = harness_for(app);
    h.run_steps(3);
    retype(&mut h, 2, "S");
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert!(h.state().editing.is_some());
    assert!(!h.state_mut().commit());
    h.run_steps(3);
    assert!(
        h.state().editing.is_some(),
        "a False result keeps the record open"
    );
    assert_eq!(global(&h, "$$tx"), "", "nothing was committed");
    h.state_mut()
        .engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(1));
    assert!(h.state_mut().commit());
    h.run_steps(3);
    assert!(h.state().editing.is_none());
    assert_eq!(global(&h, "$$tx"), "1");
    // Both runs saw the record open (2, modified) with its new value,
    // before any transaction.
    assert_eq!(global(&h, "$$open"), "[]S2[]S2");
}

/// OnObjectExit returning False keeps the focus in the field (no other
/// field is entered); True lets it go.
#[test]
fn object_exit_cancels() {
    let mut app = shop_app();
    script(&mut app, 90, "exited", "$$exited + 1", Some("$$allow"));
    on_object(&mut app, 100, trigger(event::OBJECT_EXIT, 90));
    app.engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(0));
    let mut h = harness_for(app);
    h.run_steps(3);
    click_input(&mut h, 0);
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    assert_eq!(global(&h, "$$exited"), "1");
    assert_eq!(h.state().m8.focus, Some(100), "no other field entered");
    assert!(in_field(&h), "the field keeps the focus");
    h.state_mut()
        .engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(1));
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    assert_eq!(global(&h, "$$exited"), "2");
    assert_ne!(h.state().m8.focus, Some(100));
}

/// Script steps fire triggers inside the run: OnModeExit's False cancels
/// Enter Find Mode (error 20 for the next step), OnViewChange runs after
/// View As and before the next step; nothing is left queued.
#[test]
fn script_steps_fire_triggers() {
    let mut app = shop_app();
    script(&mut app, 90, "left", "$$left + 1", Some("0"));
    script(&mut app, 91, "view", "$$view + 1", None);
    on_layout(&mut app, trigger(event::MODE_EXIT, 90));
    on_layout(&mut app, trigger(event::VIEW_CHANGE, 91));
    let mut find = Step::new(id::ENTER_FIND_MODE);
    find.params = StepParams::Find {
        pause: false,
        restore: false,
        requests: vec![],
    };
    // View As [ Table ] (step 30).
    let mut view = Step::new(30);
    view.arg = 3;
    let set = |app: &App, var: &str, src: &str| {
        let mut s = Step::new(id::SET_VARIABLE);
        s.params = StepParams::SetVariable {
            name: var.into(),
            value: Some(calc(app, src)),
            repetition: None,
        };
        s
    };
    let steps = vec![
        find,
        set(&app, "$$err", "Get ( LastError )"),
        view,
        set(&app, "$$after", "$$view"),
    ];
    app.engine.as_mut().unwrap().scripts.push(Script {
        id: 95,
        name: "Main".into(),
        options: 0,
        steps,
    });
    app.trigger_queue.clear();
    app.start_run(move |e, h| e.start(h, 95, None));
    assert_eq!(app.mode(), Mode::Browse);
    let g =
        |app: &App, v: &str| app.engine.as_ref().unwrap().session.globals[&(v.into(), 1)].to_text();
    assert_eq!(g(&app, "$$left"), "1");
    assert_eq!(g(&app, "$$err"), "20");
    assert_eq!(app.view, View::Table);
    assert_eq!(
        g(&app, "$$after"),
        "1",
        "OnViewChange ran before the next step"
    );
    assert!(app.trigger_queue.is_empty());
}

/// Get ( RecordModificationCount ): a commit of an existing record counts,
/// the commit that creates a record does not.
#[test]
fn record_modification_count() {
    let mut app = shop_app();
    let t = app.table().unwrap();
    let count = |app: &App, r: usize| {
        app.doc.as_ref().unwrap().db.table(t).unwrap().records[r].modifications
    };
    app.editing = Some((t, 0));
    assert!(app.commit_record());
    assert_eq!(count(&app, 0), 1);
    app.new_record();
    let r = app.current_record().unwrap();
    app.editing = Some((t, r));
    assert!(app.commit_record());
    assert_eq!(count(&app, r), 0);
}

/// A web viewer page's `FileMaker.PerformScript` runs in its own window:
/// the OS window of the call picks the file's window, brought forward.
#[test]
fn web_calls_run_in_their_window() {
    let mut app = shop_app();
    script(&mut app, 90, "mark", "Get ( WindowName )", None);
    let mut h = harness_for(app);
    h.run_steps(3);
    h.get_by_label(tr("Window")).click();
    h.run_steps(2);
    h.get_by_label(tr("New Window")).click();
    h.run_steps(4);
    let a = h.state_mut();
    // Both have one name.
    let name = "Same".to_string();
    a.win.name.clone_from(&name);
    let first = a.engine.as_ref().unwrap().windows[0].id;
    a.engine.as_mut().unwrap().windows[0].name.clone_from(&name);
    let second = a.win.id;
    a.select_id(first);
    let root = egui::ViewportId::ROOT;
    let vp = egui::ViewportId::from_hash_of(("bc_window", a.wins.file, second));
    assert_eq!(a.window_at(root, root, false), Some(first));
    assert_eq!(a.window_at(root, root, true), Some(first));
    assert_eq!(a.window_at(vp, root, false), Some(second));
    assert_eq!(
        a.window_at(egui::ViewportId::from_hash_of("x"), root, false),
        None
    );
    crate::webview::put_back((vp, "Trigger 90".into(), String::new()));
    a.web_calls(false);
    h.run_steps(4);
    assert_eq!(h.state().win.id, second);
    assert_eq!(global(&h, "$$mark"), name);
}

/// APP-02 through the file: key `02 18` written by `fmstore::file_options`
/// and read back on opening. A02: « Activer le modèle » on a layout and
/// the toolbars hidden; A14: OnFirstWindowOpen then OnWindowOpen on
/// opening, OnWindowClose then OnLastWindowClose on closing the last
/// window; A15: New Window runs OnWindowOpen only, closing it
/// OnWindowClose only.
#[test]
fn file_options_from_the_file() {
    use fmstore::file_options::{FileOptions, Flags, write_file_options};
    let shop = shop_app();
    let d = shop.doc.as_ref().unwrap();
    let to = d.layouts.iter().find(|l| l.name == "Clients").unwrap().id;
    let mut b = d.file.bytes().to_vec();
    let o = FileOptions {
        flags: Flags::from_word(0xC443),
        open_layout: Some(to),
        on_first_window_open: Some(90),
        on_window_open: Some(91),
        on_window_close: Some(92),
        on_last_window_close: Some(93),
        ..FileOptions::default()
    };
    write_file_options(&mut b, &o, Default::default()).unwrap();
    let mut app = App::default();
    app.open("Shop".into(), b);
    assert_eq!(layout_id(&app), to, "A02 open layout");
    assert!(!app.win.toolbar, "A02 toolbars hidden");
    for (id, name, result) in [
        (90, "TFW", None),
        (91, "TWO", None),
        (92, "TWC", None),
        // False keeps the last window, so the log can be read.
        (93, "TLW", Some("0")),
    ] {
        script(&mut app, id, "log", &format!("$$log & \"{name} \""), result);
    }
    let mut h = harness_for(app);
    h.run_steps(4);
    assert_eq!(global(&h, "$$log"), "TFW TWO ", "A14 opening");
    h.get_by_label(tr("Window")).click();
    h.run_steps(2);
    h.get_by_label(tr("New Window")).click();
    h.run_steps(4);
    assert_eq!(global(&h, "$$log"), "TFW TWO TWO ", "A15 New Window");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    h.run_steps(3);
    assert_eq!(global(&h, "$$log"), "TFW TWO TWO TWC ", "A15 Close Window");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    h.run_steps(3);
    assert_eq!(
        global(&h, "$$log"),
        "TFW TWO TWO TWC TWC TLW ",
        "A14 closing"
    );
}

/// A layout script that clears an already empty field (Set Field "") or
/// global changes no data: the file has nothing unsaved. A real value
/// does.
#[test]
fn clearing_an_empty_field_is_not_a_change() {
    let app = shop_app();
    let mut db = app.doc.as_ref().unwrap().db.clone();
    let t = db.tables[0].id;
    let r = db.new_record(t).unwrap();
    let f = db.tables[0].fields[1].id;
    let before = data_fingerprint(&db);
    db.tables[0].records[r].values.insert(f, String::new());
    db.tables[0].globals.insert(f, String::new());
    assert_eq!(data_fingerprint(&db), before);
    db.tables[0].records[r].values.insert(f, "x".into());
    assert_ne!(data_fingerprint(&db), before);
}

/// Script `sid`: `$$<var>` + 1, « Yes » / « No », then
/// Exit Script [ Yes was chosen ].
pub(crate) fn asker(app: &mut App, sid: u32, var: &str) {
    script(
        app,
        sid,
        var,
        &format!("$${var} + 1"),
        Some("Get ( LastMessageChoice ) = 1"),
    );
    let button = |l: &str| fmp12::scripts::DialogButton {
        label: Some(calc(app, l)),
        commit: true,
    };
    let mut ask = Step::new(id::SHOW_CUSTOM_DIALOG);
    ask.params = StepParams::ShowCustomDialog {
        title: None,
        message: Some(calc(app, "\"Sure?\"")),
        buttons: vec![button("\"Yes\""), button("\"No\"")],
        inputs: Default::default(),
    };
    let e = app.engine.as_mut().unwrap();
    let s = e.scripts.iter_mut().find(|s| s.id == sid).unwrap();
    s.steps.insert(1, ask);
}

fn choose(h: &mut Harness<'_, App>, button: &str) {
    assert!(h.state().active.is_some(), "the script asks");
    h.get_by_label(button).click();
    h.run_steps(5);
    assert!(h.state().active.is_none());
}

fn ctrl(h: &mut Harness<'_, App>, k: egui::Key) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, k);
    h.run_steps(5);
}

/// OnRecordCommit's script asks: nothing is committed before the answer.
/// No keeps the record open and drops what was to follow the commit; Yes
/// commits and does it, the script run once.
#[test]
fn record_commit_waits_for_a_dialog() {
    let mut app = shop_app();
    asker(&mut app, 90, "asked");
    script(&mut app, 91, "tx", "$$tx + 1", None);
    on_layout(&mut app, trigger(event::RECORD_COMMIT, 90));
    app.doc.as_mut().unwrap().triggers.file = vec![trigger(event::WINDOW_TRANSACTION, 91)];
    let mut h = harness_for(app);
    h.run_steps(3);
    let (here, there) = (h.state().layout, usize::from(h.state().layout == 0));
    retype(&mut h, 2, "S");
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    // A click on the background commits, and nothing else.
    assert!(!h.state_mut().commit());
    h.run_steps(3);
    assert!(h.state().editing.is_some());
    assert_eq!(global(&h, "$$tx"), "", "not committed before the answer");
    choose(&mut h, "No");
    assert!(h.state().editing.is_some());
    assert_eq!(global(&h, "$$tx"), "");
    // Another layout: No stays on this one.
    h.state_mut().go_to_layout(there);
    h.run_steps(3);
    assert_eq!(h.state().layout, here);
    choose(&mut h, "No");
    assert_eq!(h.state().layout, here);
    assert!(h.state().editing.is_some());
    h.state_mut().go_to_layout(there);
    h.run_steps(3);
    choose(&mut h, "Yes");
    assert_eq!(h.state().layout, there);
    assert!(h.state().editing.is_none());
    assert_eq!(
        (global(&h, "$$asked"), global(&h, "$$tx")),
        ("3".into(), "1".into())
    );
    assert_eq!(invoice(&h, "Size"), "S");
}

/// The same with a background click alone: Yes commits.
#[test]
fn a_commit_alone_follows_the_answer() {
    let mut app = shop_app();
    asker(&mut app, 90, "asked");
    on_layout(&mut app, trigger(event::RECORD_COMMIT, 90));
    let mut h = harness_for(app);
    h.run_steps(3);
    retype(&mut h, 2, "S");
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    assert!(!h.state_mut().commit());
    h.run_steps(3);
    choose(&mut h, "Yes");
    assert!(h.state().editing.is_none());
    assert_eq!(global(&h, "$$asked"), "1");
}

/// OnModeExit, OnLayoutExit and the window's triggers wait for their
/// script's answer too.
#[test]
fn mode_layout_and_window_wait_for_a_dialog() {
    let mut app = shop_app();
    asker(&mut app, 90, "mode");
    asker(&mut app, 91, "layout");
    script(&mut app, 92, "close", "$$close + 1", None);
    asker(&mut app, 93, "last");
    on_layout(&mut app, trigger(event::MODE_EXIT, 90));
    on_layout(&mut app, trigger(event::LAYOUT_EXIT, 91));
    app.doc.as_mut().unwrap().triggers.file = vec![
        trigger(event::WINDOW_CLOSE, 92),
        trigger(event::LAST_WINDOW_CLOSE, 93),
    ];
    let mut h = harness_for(app);
    h.run_steps(3);
    ctrl(&mut h, egui::Key::F);
    assert_eq!(h.state().mode(), Mode::Browse, "not before the answer");
    choose(&mut h, "No");
    assert_eq!(h.state().mode(), Mode::Browse);
    ctrl(&mut h, egui::Key::F);
    choose(&mut h, "Yes");
    assert_eq!(h.state().mode(), Mode::Find);
    assert_eq!(global(&h, "$$mode"), "2");
    h.state_mut().cancel_find();
    h.run_steps(3);
    let (here, there) = (h.state().layout, usize::from(h.state().layout == 0));
    h.state_mut().go_to_layout(there);
    h.run_steps(3);
    assert_eq!(h.state().layout, here);
    choose(&mut h, "Yes");
    assert_eq!(h.state().layout, there);
    assert_eq!(global(&h, "$$layout"), "1");
    h.state_mut().show_layout(here);
    // Closing: the layout's trigger, the window's (no question), the last
    // window's; those that let it are not run again.
    ctrl(&mut h, egui::Key::W);
    choose_first(&mut h, "Yes");
    assert_eq!(global(&h, "$$close"), "1");
    choose(&mut h, "No");
    assert!(h.state().doc.is_some());
    assert_eq!(
        (
            global(&h, "$$layout"),
            global(&h, "$$close"),
            global(&h, "$$last")
        ),
        ("2".into(), "1".into(), "1".into())
    );
}

/// [`choose`] when another trigger asks after it.
fn choose_first(h: &mut Harness<'_, App>, button: &str) {
    h.get_by_label(button).click();
    h.run_steps(5);
    assert!(h.state().active.is_some());
}

/// OnObjectValidate's script asks after Tab: No keeps the field, modified;
/// Yes goes on with OnObjectSave, OnObjectExit and the next field.
#[test]
fn object_validate_waits_for_a_dialog() {
    let mut app = shop_app();
    asker(&mut app, 90, "v");
    script(&mut app, 91, "log", "$$log & \"S\"", None);
    script(&mut app, 92, "log", "$$log & \"X\"", None);
    script(&mut app, 93, "log", "$$log & \"E\"", None);
    on_object(&mut app, 100, trigger(event::OBJECT_VALIDATE, 90));
    on_object(&mut app, 100, trigger(event::OBJECT_SAVE, 91));
    on_object(&mut app, 100, trigger(event::OBJECT_EXIT, 92));
    on_object(&mut app, 101, trigger(event::OBJECT_ENTER, 93));
    let mut h = harness_for(app);
    h.run_steps(3);
    retype(&mut h, 0, "2");
    h.key_press(egui::Key::Tab);
    h.run_steps(4);
    assert_eq!(global(&h, "$$log"), "");
    choose(&mut h, "No");
    assert_eq!(
        (global(&h, "$$v"), global(&h, "$$log")),
        ("1".into(), "".into())
    );
    assert_eq!(h.state().m8.focus, Some(100));
    assert!(in_field(&h), "the field keeps the focus");
    h.key_press(egui::Key::Tab);
    h.run_steps(4);
    choose(&mut h, "Yes");
    assert_eq!(
        (global(&h, "$$v"), global(&h, "$$log")),
        ("2".into(), "SXE".into())
    );
    assert_eq!(h.state().m8.focus, Some(101));
    assert!(in_field(&h), "the next field has the focus");
}

/// OnObjectKeystroke's script asks: the character waits for the answer,
/// in the field where it was typed.
#[test]
fn a_keystroke_waits_for_a_dialog() {
    let mut app = shop_app();
    asker(&mut app, 90, "k");
    script(&mut app, 91, "x", "$$x + 1", None);
    on_object(&mut app, 101, trigger(event::OBJECT_KEYSTROKE, 90));
    on_object(&mut app, 101, trigger(event::OBJECT_EXIT, 91));
    let mut h = harness_for(app);
    h.run_steps(3);
    let before = invoice(&h, "ClientName");
    click_input(&mut h, 1);
    for (c, answer) in [("q", "No"), ("w", "Yes")] {
        h.event(egui::Event::Text(c.into()));
        h.run_steps(3);
        assert_eq!(invoice(&h, "ClientName"), before);
        choose(&mut h, answer);
    }
    assert_eq!(global(&h, "$$k"), "2");
    assert_eq!(invoice(&h, "ClientName").len(), before.len() + 1);
    assert!(invoice(&h, "ClientName").contains('w'));
    assert!(in_field(&h));
    assert_eq!(global(&h, "$$x"), "", "the field was not left");
}

/// OnRecordRevert's script asks: the values are back already (SCR-04
/// §2.4), whatever the answer.
#[test]
fn revert_waits_for_a_dialog() {
    let mut app = shop_app();
    asker(&mut app, 90, "r");
    on_layout(&mut app, trigger(event::RECORD_REVERT, 90));
    let mut h = harness_for(app);
    h.run_steps(3);
    for answer in ["No", "Yes"] {
        retype(&mut h, 2, "S");
        h.key_press(egui::Key::Tab);
        h.run_steps(3);
        assert_eq!(invoice(&h, "Size"), "S");
        h.state_mut().revert_record();
        h.run_steps(3);
        assert_eq!(invoice(&h, "Size"), "M");
        choose(&mut h, answer);
        assert_eq!(invoice(&h, "Size"), "M");
        assert!(h.state().editing.is_none());
    }
    assert_eq!(global(&h, "$$r"), "2");
}

/// A French file (D/M/Y, decimal comma), saved and read again: Prix and
/// Le unique, Nom not empty, always and without override; one record.
fn strict_app() -> App {
    use fmp12::schema::DataType;
    use fmp12::schema_edit::{FieldSpec, new_file};
    let mut file = fmp12::File::from_bytes(new_file("Strict").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut add = |n: &str, ty, unique| {
        let mut f = FieldSpec::new(n, ty);
        f.validation.always = true;
        f.validation.allow_override = false;
        f.validation.unique = unique;
        f.validation.not_empty = !unique;
        db.add_field(&mut file, t, &f).unwrap()
    };
    let prix = add("Prix", DataType::Number, true);
    let le = add("Le", DataType::Date, true);
    let nom = add("Nom", DataType::Text, false);
    let r = db.new_record(t).unwrap();
    db.set_values(
        t,
        r,
        &[
            (prix, "1,5".into()),
            (le, "31/12/2026".into()),
            (nom, "A".into()),
        ],
    );
    let mut app = App::default();
    app.open("Strict".into(), db.save(&file).unwrap());
    app.trigger_queue.clear();
    app
}

fn records(h: &Harness<'_, App>) -> usize {
    h.state().doc.as_ref().unwrap().db.tables[0].records.len()
}

/// A new or duplicated record left without typing is committed as any
/// other: OnRecordCommit, then validation, whose alert keeps it open.
#[test]
fn an_untouched_new_record_is_validated() {
    let mut app = strict_app();
    script(&mut app, 90, "rc", "$$rc + 1", None);
    on_layout(&mut app, trigger(event::RECORD_COMMIT, 90));
    let mut h = harness_for(app);
    h.run_steps(3);
    for (n, key) in [egui::Key::D, egui::Key::N].into_iter().enumerate() {
        ctrl(&mut h, key);
        assert_eq!(records(&h), 2);
        ctrl(&mut h, egui::Key::ArrowUp);
        let msg = h.state().alert.clone().expect("a validation alert").0;
        let fields = [&["Prix", "Le"][..], &["Nom"][..]][n];
        assert!(fields.iter().all(|f| msg.contains(f)), "{msg}");
        assert_eq!(global(&h, "$$rc"), (n + 1).to_string());
        assert!(h.state().created.is_some(), "still open");
        h.get_by_label(tr("Revert Record")).click();
        h.run_steps(4);
        assert_eq!(records(&h), 1, "the record went");
        assert!(h.state().created.is_none() && h.state().editing.is_none());
    }
}

/// A script started on such a record finds it open (state 1): OnRecordLoad
/// commits nothing, Revert Record removes it, Commit Records leaves
/// nothing open.
#[test]
fn a_script_finds_an_untouched_new_record_open() {
    let mut app = strict_app();
    script(&mut app, 90, "state", "Get ( RecordOpenState )", None);
    on_layout(&mut app, trigger(event::RECORD_LOAD, 90));
    let mut h = harness_for(app);
    h.run_steps(3);
    ctrl(&mut h, egui::Key::N);
    assert_eq!(global(&h, "$$state"), "1");
    assert!(h.state().alert.is_none());
    assert!(h.state().created.is_some());
    h.state_mut().pending_step = Some(Step::new(id::REVERT_RECORD));
    h.run_steps(4);
    assert_eq!(records(&h), 1);
    assert!(h.state().created.is_none());
    ctrl(&mut h, egui::Key::N);
    let app = h.state_mut();
    let nom = app.doc.as_ref().unwrap().db.tables[0]
        .field_by_name("Nom")
        .unwrap()
        .id;
    let mut set = Step::new(id::SET_FIELD);
    set.params = StepParams::SetField {
        field: Some(fmp12::scripts::FieldRef {
            to: app.occ().unwrap().0,
            field: nom,
            repetition: 1,
        }),
        value: Some(calc(app, "\"B\"")),
        repetition: None,
    };
    let steps = vec![set, Step::new(id::COMMIT)];
    app.engine.as_mut().unwrap().scripts.push(Script {
        id: 95,
        name: "Fill".into(),
        options: 0,
        steps,
    });
    app.run_script(95);
    h.run_steps(3);
    assert_eq!(records(&h), 2);
    assert!(h.state().created.is_none() && h.state().editing.is_none());
    let r = &h.state().doc.as_ref().unwrap().db.tables[0].records[1];
    assert_eq!(r.modifications, 0, "the commit that made it");
}

/// The opening script and an OnTimer script fire layout triggers, and so
/// does a script a trigger started; none starts itself again.
#[test]
fn started_scripts_fire_triggers() {
    use fmp12::scripts::LayoutDest;
    let mut app = shop_app();
    let home = usize::from(app.layout == 0);
    let to = app.doc.as_ref().unwrap().layouts[home].id;
    let back = layout_id(&app);
    script(&mut app, 90, "enter", "$$enter + 1", None);
    script(&mut app, 91, "start", "$$enter", None);
    let go = |l| {
        let mut s = Step::new(id::GO_TO_LAYOUT);
        s.params = StepParams::GoToLayout {
            dest: LayoutDest::Layout(l),
            animation: 0,
        };
        s
    };
    let e = app.engine.as_mut().unwrap();
    e.scripts
        .iter_mut()
        .find(|s| s.id == 91)
        .unwrap()
        .steps
        .insert(0, go(to));
    // OnLayoutEnter goes there again: not run inside itself.
    let s = e.scripts.iter_mut().find(|s| s.id == 90).unwrap();
    s.steps.extend([go(back), go(to)]);
    let d = app.doc.as_mut().unwrap();
    d.triggers.file = vec![trigger(event::FIRST_WINDOW_OPEN, 91)];
    d.triggers
        .layouts
        .insert(to, vec![trigger(event::LAYOUT_ENTER, 90)]);
    app.trigger_queue.clear();
    app.fire_file(event::FIRST_WINDOW_OPEN);
    let mut h = harness_for(app);
    h.run_steps(3);
    assert_eq!(h.state().layout, home);
    assert_eq!(
        (global(&h, "$$enter"), global(&h, "$$start")),
        ("1".into(), "1".into())
    );
}

/// Yes to OnRecordCommit's question on closing the application commits the
/// record and quits, the script run once; No stays.
#[test]
fn quitting_goes_on_after_the_answer() {
    use egui::{ViewportCommand, ViewportEvent, ViewportId};
    let mut app = shop_app();
    asker(&mut app, 90, "asked");
    on_layout(&mut app, trigger(event::RECORD_COMMIT, 90));
    let mut h = harness_for(app);
    h.run_steps(3);
    retype(&mut h, 2, "S");
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    // The commands the application window gets in the next frames.
    let sent = |h: &mut Harness<'_, App>| {
        let mut all = Vec::new();
        for _ in 0..5 {
            h.step();
            let out = &h.output().viewport_output;
            all.extend(out.get(&ViewportId::ROOT).unwrap().commands.clone());
        }
        all
    };
    let close = |h: &mut Harness<'_, App>| {
        let root = h.input_mut().viewports.entry(ViewportId::ROOT);
        root.or_default().events.push(ViewportEvent::Close);
        sent(h)
    };
    for (n, answer) in ["No", "Yes"].into_iter().enumerate() {
        assert!(close(&mut h).contains(&ViewportCommand::CancelClose));
        assert!(h.state().active.is_some() && h.state().editing.is_some());
        h.get_by_label(answer).click();
        let quits = sent(&mut h).contains(&ViewportCommand::Close);
        assert_eq!(quits, answer == "Yes");
        assert_eq!(h.state().editing.is_none(), quits);
        assert_eq!(global(&h, "$$asked"), (n + 1).to_string());
    }
    // All that is left is where to save this file, made in memory.
    close(&mut h);
    assert!(h.state().ask_close);
    assert_eq!(global(&h, "$$asked"), "2");
    assert_eq!(invoice(&h, "Size"), "S");
}

/// Without automatic saving: Save, then Yes to OnRecordCommit's question,
/// and the action is done, each asked once.
#[test]
fn the_save_alert_then_the_question_are_asked_once() {
    let mut app = shop_app();
    asker(&mut app, 90, "asked");
    on_layout(&mut app, trigger(event::RECORD_COMMIT, 90));
    let l = app.layout;
    app.doc.as_mut().unwrap().layouts[l].options |= fmp12::layouts::setup::NO_AUTO_SAVE;
    let mut h = harness_for(app);
    h.run_steps(3);
    let there = usize::from(l == 0);
    retype(&mut h, 2, "S");
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    h.state_mut().go_to_layout(there);
    h.run_steps(3);
    h.get_by_label("Save").click();
    h.run_steps(4);
    choose(&mut h, "Yes");
    assert!(!h.state().asking() && h.state().editing.is_none());
    assert_eq!(h.state().layout, there);
    assert_eq!(global(&h, "$$asked"), "1");
}

/// One question for each window's record on closing the file.
#[test]
fn each_window_s_record_is_asked_about() {
    let mut app = shop_app();
    asker(&mut app, 90, "asked");
    on_layout(&mut app, trigger(event::RECORD_COMMIT, 90));
    let t = app.table().unwrap();
    app.new_record();
    app.created = None;
    app.trigger_queue.clear();
    let mut h = harness_for(app);
    h.run_steps(3);
    let first = h.state().front_name();
    h.state_mut().new_window();
    h.run_steps(4);
    // Size typed in the front window's record.
    let size = |h: &mut Harness<'_, App>, v: &str| {
        let app = h.state_mut();
        let r = app.current_record().unwrap();
        let tb = app.doc.as_mut().unwrap().db.table_mut(t, r).unwrap();
        let f = tb.field_by_name("Size").unwrap().id;
        tb.records[r].values.insert(f, v.into());
        app.editing = Some((t, r));
        h.run_steps(3);
        r
    };
    let one = size(&mut h, "S");
    h.state_mut().select_window(&first);
    h.run_steps(3);
    h.state_mut().go_to(1 - one);
    h.run_steps(3);
    let other = size(&mut h, "L");
    assert_eq!(h.state().editing, Some((t, other)));
    assert!(h.state().any_parked());
    h.state_mut().close_file();
    h.run_steps(3);
    choose_first(&mut h, "Yes");
    assert_eq!(global(&h, "$$asked"), "2");
    assert_eq!(
        h.state().editing,
        Some((t, one)),
        "the other record is asked about"
    );
    choose(&mut h, "No");
    assert!(h.state().doc.is_some() && h.state().editing == Some((t, one)));
}

/// A button on a new record nobody typed in, which its validation refuses:
/// the alert shows, and Revert Record goes on with the button's step. A
/// script stops at the step that commits the record.
#[test]
fn a_button_on_an_untouched_new_record_shows_the_alert() {
    let mut app = strict_app();
    script(&mut app, 95, "after", "1", None);
    let e = app.engine.as_mut().unwrap();
    let s = e.scripts.iter_mut().find(|s| s.id == 95).unwrap();
    s.steps.insert(0, Step::new(id::SHOW_ALL));
    let mut h = harness_for(app);
    h.run_steps(3);
    ctrl(&mut h, egui::Key::D);
    h.state_mut().pending_script = Some(95);
    h.run_steps(4);
    let alert = h.state().alert.clone().expect("the script's alert").0;
    assert!(alert.contains("Prix") && alert.contains("Le"), "{alert}");
    assert_eq!(global(&h, "$$after"), "", "the script stops");
    assert!(h.state().error.is_none() && h.state().active.is_none());
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().created.is_some() && h.state().alert.is_none());
    h.state_mut().revert_record();
    h.run_steps(4);
    assert_eq!(records(&h), 1);
    // A button's own step.
    ctrl(&mut h, egui::Key::D);
    h.state_mut().pending_step = Some(Step::new(id::NEW_RECORD));
    h.run_steps(4);
    assert!(h.state().alert.is_some(), "the button's alert");
    assert_eq!(records(&h), 2);
    let dup = h.state().created;
    h.get_by_label(tr("Revert Record")).click();
    h.run_steps(5);
    assert_eq!(records(&h), 2, "the duplicate went, New Record was done");
    assert!(dup.is_some() && h.state().alert.is_none());
    let d = h.state().doc.as_ref().unwrap();
    let nom = d.db.tables[0].field_by_name("Nom").unwrap().id;
    assert_eq!(d.db.value(d.db.tables[0].id, 1, nom).to_text(), "");
}

/// Window › New Window on such a record: it stays open in its own window,
/// and is validated when it is left there, or when the application quits.
#[test]
fn a_new_window_leaves_the_new_record_open() {
    let mut h = harness_for(strict_app());
    h.run_steps(3);
    ctrl(&mut h, egui::Key::D);
    let new = h.state().created;
    assert!(new.is_some());
    h.state_mut().new_window();
    h.run_steps(4);
    let s = h.state();
    assert_eq!(
        (s.created, s.any_parked(), s.window_names().len()),
        (None, true, 2)
    );
    assert!(!h.state_mut().quit(), "asked about on quitting");
    h.run_steps(3);
    assert!(h.state().alert.is_some());
    h.get_by_label("OK").click();
    h.run_steps(4);
    // In its window again; the other one closes.
    assert_eq!(h.state().created, new);
    let other = h.state().window_names()[1].clone();
    h.state_mut().close_named(&other);
    h.run_steps(3);
    assert_eq!(h.state().window_names().len(), 1);
    ctrl(&mut h, egui::Key::ArrowUp);
    assert!(h.state().alert.is_some(), "validated when left");
    h.get_by_label(tr("Revert Record")).click();
    h.run_steps(4);
    assert_eq!(records(&h), 1);

    // The new window closed first.
    ctrl(&mut h, egui::Key::D);
    h.state_mut().new_window();
    h.run_steps(4);
    h.state_mut().close_window();
    h.run_steps(3);
    assert!(h.state().created.is_some() && !h.state().any_parked());
    ctrl(&mut h, egui::Key::ArrowUp);
    assert!(h.state().alert.is_some());
}

/// SCR-04 §2.4: a click on the background leaves the field first
/// (OnObjectValidate, OnObjectSave, OnObjectExit), then commits. No to any
/// of the three keeps the field, the record uncommitted.
#[test]
fn a_background_click_leaves_the_field_then_commits() {
    let field = [
        (event::OBJECT_VALIDATE, "V"),
        (event::OBJECT_SAVE, "S"),
        (event::OBJECT_EXIT, "X"),
    ];
    for asked in 0..3 {
        let mut app = shop_app();
        for (n, (ev, tag)) in field.into_iter().enumerate() {
            let sid = 90 + n as u32;
            asker(&mut app, sid, "log");
            script(&mut app, 99, "log", &format!("$$log & \"{tag}\""), None);
            let e = app.engine.as_mut().unwrap();
            let log = e.scripts.pop().unwrap().steps;
            let s = e.scripts.iter_mut().find(|s| s.id == sid).unwrap();
            s.steps[0] = log[0].clone();
            if n != asked {
                s.steps.truncate(1);
            }
            on_object(&mut app, 100, trigger(ev, sid));
        }
        script(&mut app, 95, "log", "$$log & \"C\"", None);
        on_layout(&mut app, trigger(event::RECORD_COMMIT, 95));
        let mut h = harness_for(app);
        h.run_steps(3);
        let background = |h: &mut Harness<'_, App>| {
            let inputs = h.get_all_by_role(egui::accesskit::Role::TextInput);
            let low = inputs.map(|i| i.rect().bottom()).fold(0.0, f32::max);
            let pos = egui::pos2(300.0, low + 60.0);
            h.hover_at(pos);
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            h.run_steps(5);
        };
        retype(&mut h, 0, "2");
        background(&mut h);
        let before = &"VSX"[..=asked];
        assert_eq!(global(&h, "$$log"), before);
        assert!(h.state().editing.is_some(), "not committed yet");
        choose(&mut h, "No");
        assert_eq!(global(&h, "$$log"), before);
        assert!(h.state().editing.is_some(), "No: still open");
        assert!(in_field(&h) && h.state().m8.focus == Some(100));
        background(&mut h);
        choose(&mut h, "Yes");
        let log = global(&h, "$$log");
        assert!(log.ends_with(&"VSXC"[asked..]), "{asked}: {log}");
        assert_eq!(log.matches('C').count(), 1);
        assert!(h.state().editing.is_none(), "{asked}");
        assert_eq!(invoice(&h, "ClientId"), "2");
    }
}

/// SCR-D4 R4: Go to Object and Go to Field bring a hidden panel to the
/// front, once OnPanelSwitch let it; refused: 20, nothing active.
#[test]
fn steps_show_a_hidden_panel() {
    let mut app = shop_app();
    let i = app.layout;
    let d = app.doc.as_mut().unwrap();
    let objs = &mut d.layouts[i].objects;
    // Size (102) on the second panel.
    objs[2].parent = Some(202);
    let (to, size, _) = objs[2].field.unwrap();
    for (n, kind, parent, name) in [
        (200, 11, None, ""),
        (201, 12, Some(200), "One"),
        (202, 12, Some(200), "Two"),
    ] {
        objs.push(fmp12::layouts::LayoutObject {
            id: n,
            kind,
            parent,
            name: name.into(),
            ..Default::default()
        });
    }
    d.db.layouts = d.layouts.clone();
    let panels = "Get ( TriggerCurrentPanel ) & \"|\" & Get ( TriggerTargetPanel )";
    script(&mut app, 90, "panels", panels, Some("$$allow"));
    on_object(&mut app, 200, trigger(event::PANEL_SWITCH, 90));
    let mut object = Step::new(id::GO_TO_OBJECT);
    object.params = StepParams::GoToObject {
        name: Some(calc(&app, "\"Two\"")),
        repetition: None,
    };
    let mut field = Step::new(id::GO_TO_FIELD);
    field.params = StepParams::GoToField {
        field: Some(fmp12::scripts::FieldRef {
            to: (to & 0xFFF) as u32,
            field: size as u32,
            repetition: 1,
        }),
        select: false,
    };
    for step in [object, field] {
        for (allow, code) in [(0, 20), (1, 0)] {
            app.tabs.clear();
            app.win.field = None;
            app.win.object.clear();
            let e = app.engine.as_mut().unwrap();
            let g = &mut e.session.globals;
            g.remove(&("$$panels".into(), 1));
            g.insert(("$$allow".into(), 1), calc::Value::int(allow));
            let run = [step.clone()];
            let error = app.with_host(|e, h| e.run_step(h, &run[0]).last_error);
            assert_eq!(error, Some(code));
            let g = &app.engine.as_ref().unwrap().session.globals;
            assert_eq!(g[&("$$panels".into(), 1)].to_text(), "1\rOne|2\rTwo");
            assert_eq!(app.tabs.get(&200).copied(), (allow == 1).then_some(202));
            assert_eq!(
                app.win.field.is_some() || !app.win.object.is_empty(),
                allow == 1
            );
        }
        // In front already: no event.
        let e = app.engine.as_mut().unwrap();
        e.session.globals.remove(&("$$panels".into(), 1));
        app.with_host(|e, h| e.run_step(h, &step).last_error);
        let g = &app.engine.as_ref().unwrap().session.globals;
        assert!(!g.contains_key(&("$$panels".into(), 1)));
    }
}

/// Script 80, paused: error capture on, user abort as `abort`, `$own` = 7,
/// Pause, then `$$end` = its `$own`, capture and abort states. Started.
fn paused(mut app: App, abort: bool) -> Harness<'static, App> {
    let switch = |id, on| {
        let mut s = Step::new(id);
        s.params = StepParams::Switch(on);
        s
    };
    let set = |app: &App, name: &str, v: &str| {
        let mut s = Step::new(id::SET_VARIABLE);
        s.params = StepParams::SetVariable {
            name: name.into(),
            value: Some(calc(app, v)),
            repetition: None,
        };
        s
    };
    let end = "$own & \" \" & Get ( ErrorCaptureState ) & Get ( AllowAbortState )";
    let steps = vec![
        switch(id::SET_ERROR_CAPTURE, true),
        switch(id::ALLOW_USER_ABORT, abort),
        set(&app, "$own", "7"),
        pause(),
        set(&app, "$$end", end),
    ];
    app.engine.as_mut().unwrap().scripts.push(Script {
        id: 80,
        name: "Paused".into(),
        options: 0,
        steps,
    });
    let mut h = harness_for(app);
    h.run_steps(3);
    h.state_mut().run_script(80);
    h.run_steps(3);
    assert!(h.state().paused());
    h
}

fn pause() -> Step {
    let mut s = Step::new(id::PAUSE_RESUME);
    s.params = StepParams::Pause(None);
    s
}

/// SCR-D1 R11, R12: a button's step and a script of the Scripts menu run
/// while a script is paused, which stays paused with its own settings and
/// variables; Pause/Resume, Exit and Halt Script act on the paused one.
#[test]
fn buttons_and_scripts_run_in_a_pause() {
    for (way, end) in [
        (id::PAUSE_RESUME, "7 10"),
        (id::EXIT_SCRIPT, ""),
        (id::HALT_SCRIPT, ""),
    ] {
        let mut app = shop_app();
        script(&mut app, 90, "ran", "$$ran + 1", None);
        let mut h = paused(app, false);
        let since = h.state().active.as_ref().unwrap().since;
        h.state_mut().pending_script = Some(90);
        h.run_steps(3);
        assert_eq!(global(&h, "$$ran"), "1", "the script of the menu");
        let step = h.state().engine.as_ref().unwrap().scripts.iter();
        let step = step.clone().find(|s| s.id == 90).unwrap().steps[0].clone();
        h.state_mut().pending_step = Some(step);
        h.run_steps(3);
        assert_eq!(global(&h, "$$ran"), "2", "the button's step");
        let a = h.state().active.as_ref().unwrap();
        assert!(h.state().paused() && a.since == since && h.state().held.is_empty());
        assert_eq!(global(&h, "$$end"), "");
        h.state_mut().pending_step = Some(Step::new(way));
        h.run_steps(3);
        assert!(h.state().active.is_none(), "{way}");
        assert_eq!(global(&h, "$$end"), end, "{way}");
    }
}

/// SCR-D1 R16: a trigger that refuses a value refuses it during a pause
/// too, and the others run then, not after the paused script.
#[test]
fn triggers_run_in_a_pause() {
    let mut app = shop_app();
    script(&mut app, 90, "v", "$$v + 1", Some("False"));
    script(&mut app, 91, "in", "$$in + 1", None);
    script(&mut app, 92, "key", "$$key + 1", None);
    on_object(&mut app, 100, trigger(event::OBJECT_VALIDATE, 90));
    on_object(&mut app, 101, trigger(event::OBJECT_ENTER, 91));
    on_object(&mut app, 102, trigger(event::OBJECT_KEYSTROKE, 92));
    let mut h = paused(app, true);
    retype(&mut h, 0, "2");
    h.key_press(egui::Key::Tab);
    h.run_steps(4);
    assert_eq!(global(&h, "$$v"), "1");
    assert!(in_field(&h) && h.state().paused(), "the value is refused");
    // A value refused holds the script back, never its Cancel.
    h.state_mut().answer(script::Answer::Continue, 0.0);
    h.run_steps(2);
    assert!(h.state().paused());
    h.state_mut()
        .doc
        .as_mut()
        .unwrap()
        .triggers
        .objects
        .retain(|k, _| k.1 != 100);
    click_input(&mut h, 1);
    h.run_steps(3);
    assert_eq!(global(&h, "$$in"), "1");
    retype(&mut h, 2, "S");
    assert_eq!(global(&h, "$$key"), "1");
    assert!(h.state().paused());
    h.get_by_label(tr("Cancel")).click();
    h.run_steps(3);
    assert!(h.state().active.is_none());
    assert_eq!(global(&h, "$$end"), "");
}

/// SCR-D1 R18: a trigger whose script pauses does not start itself again
/// for the same event; each pause is gone on with in turn.
#[test]
fn a_trigger_that_pauses_does_not_nest() {
    let mut app = shop_app();
    script(&mut app, 90, "load", "$$load + 1", None);
    let e = app.engine.as_mut().unwrap();
    let s = e.scripts.iter_mut().find(|s| s.id == 90).unwrap();
    s.steps.push(pause());
    on_layout(&mut app, trigger(event::RECORD_LOAD, 90));
    let mut h = paused(app, true);
    for _ in 0..3 {
        h.state_mut().fire(event::RECORD_LOAD);
        h.run_steps(3);
    }
    assert_eq!(global(&h, "$$load"), "1");
    assert_eq!(h.state().held.len(), 1);
    h.get_by_label(tr("Continue")).click();
    h.run_steps(3);
    assert!(h.state().paused() && h.state().held.is_empty());
    assert_eq!(global(&h, "$$end"), "");
    h.get_by_label(tr("Continue")).click();
    h.run_steps(3);
    assert!(h.state().active.is_none());
    assert_eq!(global(&h, "$$end"), "7 11");
}

/// SCR-D1 R14, R15: a record left while a paused script has a transaction
/// open joins it, without its triggers; once another script has reverted
/// it, no script runs until the paused one goes on.
#[test]
fn a_pause_in_a_transaction() {
    let mut app = shop_app();
    script(&mut app, 90, "commit", "$$commit + 1", None);
    script(&mut app, 91, "ran", "$$ran + 1", None);
    on_layout(&mut app, trigger(event::RECORD_COMMIT, 90));
    let e = app.engine.as_mut().unwrap();
    let steps = vec![
        Step::new(id::OPEN_TRANSACTION),
        pause(),
        Step::new(id::COMMIT_TRANSACTION),
    ];
    for (id, name, steps) in [(70, "Block", steps), (71, "Revert", vec![Step::new(207)])] {
        let name = name.into();
        e.scripts.push(Script {
            id,
            name,
            options: 0,
            steps,
        });
    }
    let mut h = harness_for(app);
    h.run_steps(3);
    h.state_mut().run_script(70);
    h.run_steps(3);
    retype(&mut h, 2, "S");
    assert!(h.state_mut().commit());
    h.run_steps(3);
    assert_eq!(invoice(&h, "Size"), "S");
    assert_eq!(global(&h, "$$commit"), "");
    h.state_mut().run_script(91);
    h.run_steps(3);
    assert_eq!(global(&h, "$$ran"), "1");
    assert!(h.state().paused() && h.state().in_transaction());
    h.state_mut().run_script(71);
    h.run_steps(3);
    assert_eq!(invoice(&h, "Size"), "M", "reverted with the block");
    h.state_mut().run_script(91);
    h.run_steps(3);
    assert_eq!(global(&h, "$$ran"), "1", "no step runs");
    assert!(h.state().paused());
    h.get_by_label(tr("Continue")).click();
    h.run_steps(3);
    assert!(h.state().active.is_none());
    h.state_mut().run_script(91);
    assert_eq!(global(&h, "$$ran"), "2");
}

/// MNU-D1 R18, R19: while a script is paused the menus, their shortcuts and
/// the toolbar offer only what the user may do to it; the modes too when
/// it does not allow to be cancelled.
#[test]
fn commands_greyed_in_a_pause() {
    fn on(app: &mut App, ctx: &egui::Context, want: fn(&menus::Act) -> bool) -> bool {
        fn any(nodes: &[menus::Node], want: fn(&menus::Act) -> bool) -> bool {
            nodes.iter().any(|n| match n {
                menus::Node::Item(i) => i.on && want(&i.act),
                menus::Node::Sub { items, .. } | menus::Node::Dyn(items) => any(items, want),
                menus::Node::Sep => false,
            })
        }
        let bar = app.menu_bar_model(ctx);
        bar.iter().any(|m| any(&m.items, want))
    }
    use menus::Act;
    for abort in [true, false] {
        let mut app = shop_app();
        script(&mut app, 90, "ran", "$$ran + 1", None);
        let mut h = paused(app, abort);
        let ctx = h.ctx.clone();
        let n = records(&h);
        let a = h.state_mut();
        assert!(!on(a, &ctx, |a| matches!(
            a,
            Act::NewRecord | Act::Delete { .. } | Act::Sort | Act::Export | Act::SetView(_)
        )));
        assert!(on(a, &ctx, |a| matches!(a, Act::ModifyLastFind)));
        assert!(on(a, &ctx, |a| matches!(a, Act::RunScript(_))));
        assert_eq!(on(a, &ctx, |a| matches!(a, Act::Mode(_))), abort);
        assert!(!a.offers("New Record") && !a.offers("Sort"));
        assert_eq!(a.offers("Find"), abort);
        ctrl(&mut h, egui::Key::N);
        ctrl(&mut h, egui::Key::S);
        assert_eq!(records(&h), n, "Ctrl+N");
        assert!(h.state().m5.sort.is_none(), "Ctrl+S");
        ctrl(&mut h, egui::Key::F);
        assert_eq!(h.state().mode() == Mode::Find, abort, "Ctrl+F");
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert_eq!(h.state().active.is_none(), abort);
        h.state_mut().answer(script::Answer::Cancel, 0.0);
        assert!(h.state().active.is_none());
    }
}

/// MNU-D1 R18: an account with the fewest menu commands still goes from
/// record to record, by the menu, its keys and the toolbar; reverting and
/// the current date come with *Editing only*.
#[test]
fn the_fewest_menus_still_move_between_records() {
    use fmp12::security::{Menus, RecordAccess};
    for menus in [Menus::Minimum, Menus::EditingOnly] {
        let mut app = shop_app();
        crate::ui_tests::restrict(&mut app, |s| {
            s.records = Some(RecordAccess::ALL);
            s.set_menus(menus);
        });
        let d = app.doc.as_mut().unwrap();
        let t =
            d.db.tables
                .iter()
                .find(|t| t.name == "Invoices")
                .unwrap()
                .id;
        d.db.new_record(t).unwrap();
        let mut h = harness_for(app);
        h.run_steps(3);
        let at = |h: &mut Harness<'_, App>| h.state_mut().current_record().unwrap();
        assert_eq!(at(&mut h), 0);
        ctrl(&mut h, egui::Key::ArrowDown);
        assert_eq!(at(&mut h), 1);
        let a = h.state();
        assert!(a.offers("Next") && a.offers("Previous") && !a.offers("Sort"));
        h.get_by_label(toolbar::tx("Previous record")).click();
        h.run_steps(3);
        assert_eq!(at(&mut h), 0);
        retype(&mut h, 2, "S");
        assert!(h.state().editing.is_some());
        let ctx = h.ctx.clone();
        h.state_mut().run_menu(&ctx, menus::Act::Revert);
        h.run_steps(2);
        let asked = h.query_by_label(tr("Revert")).is_some();
        assert_eq!(asked, menus == Menus::EditingOnly);
    }
}
