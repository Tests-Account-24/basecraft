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

fn global(h: &Harness<'_, App>, var: &str) -> String {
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

/// OnRecordRevert runs before Revert Record…; False keeps the changes.
#[test]
fn record_revert_trigger() {
    let mut app = shop_app();
    script(&mut app, 90, "reverts", "$$reverts + 1", Some("$$allow"));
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
    assert_eq!(global(&h, "$$reverts"), "1");
    assert_eq!(invoice(&h, "Size"), "L");
    h.state_mut()
        .engine
        .as_mut()
        .unwrap()
        .session
        .globals
        .insert(("$$allow".into(), 1), calc::Value::int(1));
    revert(&mut h);
    assert_eq!(global(&h, "$$reverts"), "2");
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
    h.state_mut().view = View::Form;
    h.get_by_label(crate::toolbar::tx("Table View")).click();
    h.run_steps(3);
    assert_eq!(global(&h, "$$view"), "1");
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
    let names = a.window_names();
    let root = egui::ViewportId::ROOT;
    let first = a.window_at(root, root, false).unwrap();
    let second = names.into_iter().find(|n| *n != first).unwrap();
    let vp = egui::ViewportId::from_hash_of(("bc_window", a.wins.file, second.as_str()));
    assert_eq!(a.window_at(root, root, true), Some(a.front_name()));
    assert_eq!(a.window_at(vp, root, false), Some(second.clone()));
    assert_eq!(
        a.window_at(egui::ViewportId::from_hash_of("x"), root, false),
        None
    );
    crate::webview::put_back((vp, "Trigger 90".into(), String::new()));
    a.web_calls(false);
    h.run_steps(4);
    assert_eq!(h.state().front_name(), second);
    assert_eq!(global(&h, "$$mark"), second);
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
fn asker(app: &mut App, sid: u32, var: &str) {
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

/// OnRecordRevert's script asks: the values stay until Yes.
#[test]
fn revert_waits_for_a_dialog() {
    let mut app = shop_app();
    asker(&mut app, 90, "r");
    on_layout(&mut app, trigger(event::RECORD_REVERT, 90));
    let mut h = harness_for(app);
    h.run_steps(3);
    retype(&mut h, 2, "S");
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    for (answer, size) in [("No", "S"), ("Yes", "M")] {
        h.state_mut().revert_record();
        h.run_steps(3);
        assert_eq!(invoice(&h, "Size"), "S");
        choose(&mut h, answer);
        assert_eq!(invoice(&h, "Size"), size);
    }
    assert!(h.state().editing.is_none());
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
