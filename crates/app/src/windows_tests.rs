//! Windows, files and the steps the application does for a script, through
//! `egui_kittest` on the Shop file of `ui_tests`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::{ViewportCommand, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use fmp12::scripts::{Script, Step, StepParams, id};
use fmp12::triggers::event;

use super::*;
use crate::trigger_tests::{asker, global, script, trigger};
use crate::ui_tests::{harness_for, shop_app};
use crate::{Mode, tr};

type H = Harness<'static, App>;

fn calc(app: &App, src: &str) -> fmp12::scripts::Calc {
    let names = script::text::Names {
        db: &app.doc.as_ref().unwrap().db,
        scripts: &[],
    };
    names.compile(src).unwrap()
}

/// Runs `steps` as script 950.
fn run(h: &mut H, steps: Vec<Step>) {
    let e = h.state_mut().engine.as_mut().unwrap();
    e.scripts.retain(|s| s.id != 950);
    e.scripts.push(Script {
        id: 950,
        name: "Steps".into(),
        options: 0,
        steps,
    });
    h.state_mut().pending_script = Some(950);
    h.run_steps(4);
}

fn set(app: &App, var: &str, src: &str) -> Step {
    let mut s = Step::new(id::SET_VARIABLE);
    s.params = StepParams::SetVariable {
        name: var.into(),
        value: Some(calc(app, src)),
        repetition: None,
    };
    s
}

/// The Shop file, or `name`, saved in a folder of its own and opened.
fn on_disk(name: &str) -> (App, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("bc-win-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.fmp12"));
    let app = shop_app();
    let d = app.doc.as_ref().unwrap();
    std::fs::write(&path, d.db.save(&d.file).unwrap()).unwrap();
    let mut app = App::default();
    app.load_path(&path);
    assert!(app.doc.is_some(), "{:?}", app.error);
    app.trigger_queue.clear();
    (app, path)
}

fn size_at(path: &std::path::Path) -> String {
    let file = fmp12::File::from_bytes(std::fs::read(path).unwrap()).unwrap();
    let db = engine::Database::load(&file).unwrap();
    let t = db.tables.iter().find(|t| t.name == "Invoices").unwrap();
    db.field_text(t.id, 0, t.field_by_name("Size").unwrap().id, 1)
}

/// The commands window `vp` gets in the next frames.
fn sent(h: &mut H, vp: ViewportId) -> Vec<ViewportCommand> {
    let mut all = Vec::new();
    for _ in 0..4 {
        h.step();
        if let Some(o) = h.output().viewport_output.get(&vp) {
            all.extend(o.commands.clone());
        }
    }
    all
}

/// The close box of the application's first OS window.
fn close_box(h: &mut H) {
    let root = h.input_mut().viewports.entry(ViewportId::ROOT);
    let events = &mut root.or_default().events;
    events.push(egui::ViewportEvent::Close);
}

/// FileMaker Pro 26.0.1: the close box of the first window closes that
/// window only while another one, or another file, is open. The last one's
/// quits, and so does File › Exit at any time.
#[test]
fn the_first_close_box_closes_one_window() {
    let quits = |h: &mut H| {
        let all = sent(h, ViewportId::ROOT);
        all.contains(&ViewportCommand::Close) || !all.contains(&ViewportCommand::CancelClose)
    };
    let mut h = harness_for(shop_app());
    h.run_steps(3);
    let first = h.state().win.id;
    h.state_mut().new_window();
    h.state_mut().others.push(shop_app());
    h.run_steps(3);
    close_box(&mut h);
    assert!(!quits(&mut h));
    assert_eq!(h.state().window_ids().len(), 1);
    assert!(h.state().by_id(first).is_none());
    assert_eq!(h.state().others.len(), 1);
    h.state_mut().dirty = false;
    close_box(&mut h);
    assert!(!quits(&mut h));
    assert!(h.state().doc.is_some() && h.state().others.is_empty());
    h.state_mut().new_window();
    super::ask_quit(&h.ctx);
    close_box(&mut h);
    assert!(quits(&mut h), "Exit");
    h.state_mut().close_front();
    close_box(&mut h);
    assert!(quits(&mut h), "the last window");
}

/// Close File, Close Window on the last window and Exit Application write
/// the changes; a file that has no place yet is asked about, not dropped.
#[test]
fn closing_steps_keep_the_changes() {
    for step in [
        fmstore::scripts::CLOSE_FILE,
        id::CLOSE_WINDOW,
        fmstore::scripts::EXIT_APPLICATION,
    ] {
        let (app, path) = on_disk(&format!("closes{step}"));
        let set_field = |app: &App| {
            let db = &app.doc.as_ref().unwrap().db;
            let t = db.tables.iter().find(|t| t.name == "Invoices").unwrap();
            let to = db.occurrences.iter().find(|o| o.base_table == t.id);
            let mut s = Step::new(id::SET_FIELD);
            s.params = StepParams::SetField {
                field: Some(fmp12::scripts::FieldRef {
                    to: to.unwrap().id,
                    field: t.field_by_name("Size").unwrap().id,
                    repetition: 1,
                }),
                value: Some(calc(app, "\"XL\"")),
                repetition: None,
            };
            s
        };
        let steps = vec![set_field(&app), Step::new(step)];
        let mut h = harness_for(app);
        h.run_steps(3);
        assert_eq!(size_at(&path), "M");
        run(&mut h, steps);
        assert_eq!(size_at(&path), "XL", "step {step}");
        let quits = step == fmstore::scripts::EXIT_APPLICATION;
        assert_eq!(h.state().doc.is_none(), !quits, "step {step}");
        drop(h);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();

        // Made in memory: where to save it is asked.
        let app = shop_app();
        let steps = vec![set_field(&app), Step::new(step)];
        let mut h = harness_for(app);
        h.run_steps(3);
        run(&mut h, steps);
        if quits {
            assert!(!h.state_mut().quit());
        }
        assert!(h.state().doc.is_some() && h.state().ask_close, "{step}");
    }
}

/// APP-02 §2.3: closing the file or quitting runs OnWindowClose for each
/// window, then OnLastWindowClose; False keeps the file open, and the next
/// try asks again.
#[test]
fn closing_a_file_runs_its_close_triggers() {
    for quits in [false, true] {
        let mut app = shop_app();
        script(&mut app, 91, "closing", "$$closing + 1", Some("$$allow"));
        script(&mut app, 92, "last", "$$last + 1", None);
        app.doc.as_mut().unwrap().triggers.file = vec![
            trigger(event::WINDOW_CLOSE, 91),
            trigger(event::LAST_WINDOW_CLOSE, 92),
        ];
        app.new_window();
        app.dirty = true;
        let allow = |h: &mut H, v| {
            let g = &mut h.state_mut().engine.as_mut().unwrap().session.globals;
            g.insert(("$$allow".into(), 1), calc::Value::int(v));
        };
        let mut h = harness_for(app);
        h.run_steps(3);
        allow(&mut h, 0);
        let close = |h: &mut H| {
            match quits {
                true => assert!(!h.state_mut().quit()),
                false => h.state_mut().close_all(),
            }
            h.run_steps(2);
        };
        close(&mut h);
        assert!(!h.state().ask_close);
        assert_eq!(h.state().window_names().len(), 2);
        assert_eq!(
            (&*global(&h, "$$closing"), &*global(&h, "$$last")),
            ("1", "")
        );
        allow(&mut h, 1);
        close(&mut h);
        // In memory: asked where to save.
        assert!(h.state().ask_close);
        assert_eq!(
            (&*global(&h, "$$closing"), &*global(&h, "$$last")),
            ("3", "1")
        );
        // Cancel, then again: the scripts run again.
        h.get_by_label(tr("Cancel")).click();
        h.run_steps(2);
        close(&mut h);
        let windows = h.state().window_names().len();
        let more = (3 + windows).to_string();
        assert_eq!(global(&h, "$$closing"), more, "quits: {quits}");
        assert_eq!(global(&h, "$$last"), "2");
    }
}

/// OnWindowClose asks a question for each window on quitting: Yes to all
/// goes on to the end, each script run once.
#[test]
fn close_triggers_that_wait() {
    let mut app = shop_app();
    asker(&mut app, 91, "n");
    app.doc.as_mut().unwrap().triggers.file = vec![trigger(event::WINDOW_CLOSE, 91)];
    app.new_window();
    app.dirty = true;
    let mut h = harness_for(app);
    h.run_steps(3);
    assert!(!h.state_mut().quit());
    for n in ["1", "2"] {
        h.run_steps(2);
        assert_eq!(global(&h, "$$n"), n);
        assert!(h.state().active.is_some());
        h.get_by_label("Yes").click();
        h.run_steps(1);
    }
    h.run_steps(3);
    assert!(!h.state_mut().quit());
    assert!(h.state().ask_close, "all that is left is where to save");
    assert_eq!(global(&h, "$$n"), "2");
}

/// Two windows of one name: each keeps its own state, one is closed, and
/// both have their own widgets.
#[test]
fn windows_of_one_name() {
    let mut app = shop_app();
    app.new_window();
    let (first, second) = (app.engine.as_ref().unwrap().windows[0].id, app.win.id);
    let name = app.engine.as_ref().unwrap().windows[0].name.clone();
    app.win.name = name.clone();
    app.enter_layout();
    let mut h = harness_for(app);
    h.run_steps(3);
    assert_eq!(h.state().window_names(), [&*name, &*name]);
    let entries = h.state().window_entries(&h.ctx);
    assert_eq!(entries.iter().filter(|e| e.1).count(), 1, "{entries:?}");
    h.state_mut().select_id(first);
    h.run_steps(3);
    assert_eq!((h.state().win.id, h.state().mode()), (first, Mode::Browse));
    h.state_mut().select_id(second);
    h.run_steps(3);
    assert_eq!((h.state().win.id, h.state().mode()), (second, Mode::Layout));
    h.state_mut().close_id(first);
    h.run_steps(2);
    assert_eq!(h.state().win.id, second);
    assert_eq!(h.state().window_names().len(), 1);
}

/// Close on a window in Layout mode closes it: at once, or once its
/// question is answered; Cancel keeps it.
#[test]
fn closing_a_window_in_layout_mode() {
    let mut app = shop_app();
    app.new_window();
    app.enter_layout();
    let mut h = harness_for(app);
    h.run_steps(3);
    h.state_mut().close_window();
    h.run_steps(3);
    assert_eq!(h.state().window_names().len(), 1);

    let mut app = shop_app();
    app.new_window();
    app.enter_layout();
    let ds = app.designer.as_mut().unwrap();
    ds.insert_new_text("unsaved".into(), 0);
    let mut h = harness_for(app);
    h.run_steps(3);
    for answer in ["Cancel", "Save"] {
        h.state_mut().close_window();
        h.run_steps(3);
        assert_eq!(h.state().window_names().len(), 2);
        h.get_by_label(tr(answer)).click();
        h.run_steps(4);
    }
    assert_eq!(h.state().window_names().len(), 1);
    let d = h.state().doc.as_ref().unwrap();
    let mut objects = d.layouts.iter().flat_map(|l| &l.objects);
    assert!(objects.any(|o| o.text.as_deref() == Some("unsaved")));
}

/// SCH-05 X10, X12: a script of the second open file shows and closes the
/// first one's window: no second copy of it, and its changes are written.
#[test]
fn a_file_shows_and_closes_another() {
    let (first, path) = on_disk("first");
    let (second, path2) = on_disk("second");
    let mut h = harness_for(first);
    h.state_mut().others.push(second);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    let show = script::UiRequest::ShowFile { path: path.clone() };
    h.state_mut().others[0].ui_request(&ctx, &show);
    h.run_steps(3);
    let app = h.state();
    assert_eq!(app.others.len(), 1, "not opened twice");
    assert!(app.others[0].others.is_empty());
    assert!(app.win.z > app.others[0].win.z, "in front");

    let app = h.state_mut();
    let db = &mut app.doc.as_mut().unwrap().db;
    let t = db.tables.iter_mut().find(|t| t.name == "Invoices").unwrap();
    let f = t.field_by_name("Size").unwrap().id;
    let t = t.id;
    db.set_values(t, 0, &[(f, "XL".into())]);
    app.dirty = true;
    app.others[0].other_files_changed(&[], std::slice::from_ref(&path));
    h.run_steps(3);
    assert_eq!(size_at(&path), "XL");
    assert!(h.state().others.is_empty());
    assert_eq!(h.state().doc.as_ref().unwrap().name, "second");
    drop(h);
    for p in [path, path2] {
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}

/// OS windows: the size and place on screen are what Get ( Window… )
/// gives; Move/Resize Window asks for an outer size and a place; Resize to
/// Fit counts the bars and the frame.
#[test]
fn os_window_geometry() {
    let mut h = harness_for(shop_app());
    h.ctx.set_embed_viewports(false);
    let rect = |l: f32, t: f32, w: f32, hgt: f32| {
        egui::Rect::from_min_size(egui::pos2(l, t), egui::vec2(w, hgt))
    };
    let place = |h: &mut H, outer: egui::Rect| {
        let v = h.input_mut().viewports.entry(ViewportId::ROOT).or_default();
        v.outer_rect = Some(outer);
        // 8 px borders, 31 px of title bar.
        let inner = outer.min + egui::vec2(8.0, 31.0);
        let size = outer.size() - egui::vec2(16.0, 39.0);
        v.inner_rect = Some(egui::Rect::from_min_size(inner, size));
    };
    place(&mut h, rect(30.0, 20.0, 1076.0, 939.0));
    h.run_steps(3);
    let geo = "Get ( WindowTop ) & \",\" & Get ( WindowLeft ) & \",\" & Get ( WindowWidth ) & \",\" & Get ( WindowHeight )";
    let get = set(h.state(), "$$geo", geo);
    run(&mut h, vec![get.clone()]);
    assert_eq!(global(&h, "$$geo"), "20,30,1076,939");
    // By hand.
    place(&mut h, rect(35.0, 25.0, 1000.0, 900.0));
    h.run_steps(2);
    run(&mut h, vec![get.clone()]);
    assert_eq!(global(&h, "$$geo"), "25,35,1000,900");

    let mut resize = Step::new(119);
    for (p, v) in [(1, "500"), (2, "700"), (3, "40"), (4, "60")] {
        let c = calc(h.state(), v).0;
        resize.raw_params.kv.insert((vec![128 + p, 5], 5), c);
    }
    h.state_mut().engine.as_mut().unwrap().scripts.push(Script {
        id: 951,
        name: "Resize".into(),
        options: 0,
        steps: vec![resize, get],
    });
    h.state_mut().pending_script = Some(951);
    let commands = sent(&mut h, ViewportId::ROOT);
    assert_eq!(global(&h, "$$geo"), "40,60,700,500");
    let inner = ViewportCommand::InnerSize(egui::vec2(684.0, 461.0));
    let at = ViewportCommand::OuterPosition(egui::pos2(60.0, 40.0));
    let count = |c: &ViewportCommand| commands.iter().filter(|x| *x == c).count();
    assert_eq!((count(&inner), count(&at)), (1, 1), "{commands:?}");
    // The system gives a little less: that is the size.
    place(&mut h, rect(60.0, 40.0, 690.0, 500.0));
    h.run_steps(2);
    assert_eq!(h.state().win.width, 690.0);

    let mut fit = Step::new(31);
    fit.arg = 1;
    run(&mut h, vec![fit]);
    let d = h.state().doc.as_ref().unwrap();
    let layout = d.layouts[h.state().layout].width.round();
    let chrome = h.state().wins.chrome.unwrap().x.round();
    assert_eq!(h.state().win.width, layout + f64::from(chrome) + 16.0);
}

/// SCR-16 §2.3, CAL-32: Adjust Window [Hide] hides the window, listed
/// under Show Window, which stays the current one; shown again it is
/// visible to scripts.
#[test]
fn adjust_window_hides() {
    let mut app = shop_app();
    app.new_window();
    let name = app.front_name();
    let mut h = harness_for(app);
    h.run_steps(3);
    let mut hide = Step::new(31);
    hide.arg = fmstore::scripts::ADJUST_HIDE;
    let seen = "Get ( WindowName ) & Get ( WindowVisible )";
    let get = set(h.state(), "$$seen", seen);
    run(&mut h, vec![hide, get.clone()]);
    assert_eq!(global(&h, "$$seen"), format!("{name}0"));
    assert_eq!(h.state().hidden_windows(), [&*name]);
    h.state_mut().show_window(&name);
    h.run_steps(2);
    assert!(h.state().hidden_windows().is_empty());
    run(&mut h, vec![get]);
    assert_eq!(global(&h, "$$seen"), format!("{name}1"));
}

/// Without error capture, a find that fails and a PDF step without a PDF
/// show FileMaker's alert (FND-01 §2.8, SCR-23 §2.5); Annuler stops the
/// script.
#[test]
fn step_errors_show_their_alert() {
    use crate::script_ui::step_alerts;
    let text = |id, code| {
        let a = step_alerts(&Step::new(id), code);
        a.into_iter().map(|d| d.message).collect::<Vec<_>>()
    };
    for (id, code, n) in [
        (id::PERFORM_FIND, 401, 1),
        (id::PERFORM_FIND, 400, 1),
        (id::SET_VARIABLE, 401, 0),
        (35, 708, 1),
        (244, 829, 1),
        (244, 830, 1),
        (243, 833, 1),
        (246, 100, 2),
        (245, 800, 1),
        (245, 5, 0),
    ] {
        assert_eq!(text(id, code).len(), n, "step {id} error {code}");
    }
    let mut h = harness_for(shop_app());
    h.run_steps(3);
    let after = set(h.state(), "$$after", "1");
    run(&mut h, vec![Step::new(244), after]);
    let msg = &text(244, 829)[0];
    h.get_by_label(msg);
    assert_eq!(global(&h, "$$after"), "");
    h.get_all_by_label("OK").last().unwrap().click();
    h.run_steps(3);
    assert_eq!(global(&h, "$$after"), "1");
}

/// Open URL with its dialog opens the address as the user changed it;
/// without, BaseCraft's own question comes first; an address of another
/// kind typed there is not opened.
#[test]
fn open_url_dialog() {
    use script::{Answer, UiRequest};
    let mut h = harness_for(shop_app());
    h.run_steps(3);
    for (dialog, typed, opened) in [
        (true, "https://example.org/b", Some("https://example.org/b")),
        (true, "file:///C:/x", None),
        (false, "", Some("https://example.com")),
    ] {
        h.state_mut().steps_ui.opened = None;
        let mut url = Step::new(111);
        let c = calc(h.state(), "\"https://example.com\"").0;
        url.raw_params.kv.insert((vec![128, 5], 5), c);
        if !dialog {
            url.options |= 0x80;
        }
        run(&mut h, vec![url]);
        let wait = h.state().active.as_ref().map(|a| a.wait.clone());
        let Some(script::Suspend::Ui(UiRequest::OpenUrl { dialog: d, .. })) = wait else {
            panic!("Open URL waits");
        };
        assert_eq!(d, dialog);
        if dialog {
            let boxes = h.get_all_by_role(egui::accesskit::Role::TextInput);
            let field = boxes.last().unwrap();
            field.click();
            h.run_steps(2);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.event(egui::Event::Text(typed.into()));
            h.run_steps(2);
            h.get_all_by_label("OK").last().unwrap().click();
        } else {
            h.get_by_label(crate::script_ui::t("Allow")).click();
        }
        h.run_steps(3);
        assert_eq!(h.state().steps_ui.opened.as_deref(), opened);
        assert!(h.state().active.is_none());
    }
    let ctx = h.ctx.clone();
    let bad = UiRequest::OpenUrl {
        url: "file:///C:/x".into(),
        dialog: false,
    };
    let a = h.state_mut().ui_request(&ctx, &bad);
    assert!(matches!(a, Some(Answer::Cancel)));
}

/// PRN-01 §2.9: Save Records as PDF asks which records first; the menu's
/// and the step's.
#[test]
fn pdf_dialog() {
    use crate::script_ui::PrintRecords;
    let dir = std::env::temp_dir().join(format!("bc-win-pdf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.pdf");
    let mut h = harness_for(shop_app());
    h.run_steps(3);
    let ctx = h.ctx.clone();
    for step in [false, true] {
        let _ = std::fs::remove_file(&path);
        match step {
            true => {
                let steps = vec![Step::new(144), set(h.state(), "$$err", "Get ( LastError )")];
                run(&mut h, steps);
                assert!(h.state().active.is_some(), "the step waits");
            }
            false => h.state_mut().save_records_as(&ctx, false),
        }
        h.run_steps(2);
        assert!(!path.exists());
        let c = h.state_mut().steps_ui.print_dialog.as_mut().unwrap();
        c.records = PrintRecords::Blank;
        crate::launch::SAVE_AS.with(|s| *s.borrow_mut() = Some(path.clone()));
        h.get_all_by_label("OK").last().unwrap().click();
        h.run_steps(2);
        let pdf = std::fs::read(&path).unwrap();
        let n = |k: &[u8]| pdf.windows(k.len()).filter(|w| *w == k).count();
        assert_eq!(n(b"/Type /Page") - n(b"/Type /Pages"), 1);
        assert!(h.state().active.is_none());
    }
    assert_eq!(global(&h, "$$err"), "0");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Export Field Contents writes UTF-16 with its byte order mark, as Export
/// Field Contents of the menu.
#[test]
fn export_field_contents_text() {
    let path = std::env::temp_dir().join(format!("bc-win-{}.txt", std::process::id()));
    let mut app = shop_app();
    let request = script::UiRequest::ExportField {
        path: Some(path.display().to_string()),
        text: "é\rb".into(),
    };
    app.ui_request(&egui::Context::default(), &request);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(bytes, script::io::utf16_text("é\rb"));
    assert_eq!(bytes[..4], [0xFF, 0xFE, 0xE9, 0]);
}

/// A script shows an open file and closes it at once: it is not opened
/// again at the end of the frame.
#[test]
fn shown_then_closed_stays_closed() {
    let (first, path) = on_disk("sc1");
    let (second, path2) = on_disk("sc2");
    let mut h = harness_for(first);
    h.state_mut().others.push(second);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    // From the second file, then from the first.
    for (from, p) in [(1, &path), (0, &path2)] {
        let show = script::UiRequest::ShowFile { path: p.clone() };
        let app = h.state_mut();
        let app = match from {
            1 => &mut app.others[0],
            _ => app,
        };
        app.ui_request(&ctx, &show);
        app.other_files_changed(&[], std::slice::from_ref(p));
        h.run_steps(4);
        assert!(h.state().others.is_empty(), "{from}");
        if from == 1 {
            assert!(h.state().is_file(&path2));
            let mut a = App::default();
            a.load_path(&path);
            // The first file again, `sc2` the other one.
            let app = h.state_mut();
            let b = std::mem::replace(app, a);
            app.others.push(b);
            h.run_steps(3);
        }
    }
    assert!(h.state().is_file(&path));
    drop(h);
    for p in [path, path2] {
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}

/// Open File on a file whose login is asked already: nothing more is asked,
/// and nothing is tried again each frame.
#[test]
fn a_file_waiting_for_its_login_is_not_opened_again() {
    let (first, path) = on_disk("lg1");
    let (mut second, path2) = on_disk("lg2");
    let mut a = App::default();
    let file = second.doc.take().unwrap().file;
    a.security.login = Some(crate::security_ui::Login {
        name: "lg2".into(),
        file,
        path: Some(path2.clone()),
        account: String::new(),
        password: String::new(),
        attempts: 0,
        guest: false,
        change: None,
        error: None,
        source: None,
        full: false,
    });
    let mut h = harness_for(first);
    h.state_mut().others.push(a);
    h.run_steps(3);
    let ctx = h.ctx.clone();
    let show = script::UiRequest::ShowFile {
        path: path2.clone(),
    };
    h.state_mut().ui_request(&ctx, &show);
    h.run_steps(3);
    assert_eq!(h.state().others.len(), 1);
    assert!(ASKED.with_borrow(|x| x.shown.is_empty()));
    drop(h);
    for p in [path, path2] {
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}

/// The first file closed by another one's script: the file that takes its
/// place reads what is typed in its own formats.
#[test]
fn the_next_file_keeps_its_formats() {
    let (first, path) = on_disk("fm1");
    let (mut second, path2) = on_disk("fm2");
    let mine = crate::Formats::now();
    let its = crate::Formats(!mine.0, mine.1);
    second.formats = Some(its);
    let mut h = harness_for(first);
    h.state_mut().others.push(second);
    h.run_steps(3);
    h.state_mut().others[0].other_files_changed(&[], std::slice::from_ref(&path));
    h.run_steps(3);
    assert!(h.state().is_file(&path2));
    let now = crate::Formats::now().0;
    mine.set();
    assert_eq!(now, its.0);
    drop(h);
    for p in [path, path2] {
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}

/// OnWindowClose's script brings another window forward: OnLastWindowClose
/// still runs, once, last. A Save that is cancelled ends the try: the next
/// one runs them again.
#[test]
fn close_triggers_and_window_changes() {
    let mut app = shop_app();
    script(&mut app, 91, "log", "$$log & \"w\"", None);
    script(&mut app, 92, "log", "$$log & \"L\"", None);
    let mut select = Step::new(fmstore::scripts::SELECT_WINDOW);
    let first = app.front_name();
    let name = calc(&app, &format!("\"{first}\"")).0;
    select.raw_params.kv.insert((vec![128, 5], 5), name);
    let e = app.engine.as_mut().unwrap();
    let s = e.scripts.iter_mut().find(|s| s.id == 91).unwrap();
    s.steps.insert(0, select);
    app.doc.as_mut().unwrap().triggers.file = vec![
        trigger(event::WINDOW_CLOSE, 91),
        trigger(event::LAST_WINDOW_CLOSE, 92),
    ];
    app.new_window();
    app.new_window();
    app.dirty = true;
    let mut h = harness_for(app);
    h.run_steps(3);
    for log in ["wwwL", "wwwLwwwL"] {
        assert!(!h.state_mut().quit());
        assert_eq!(global(&h, "$$log"), log);
        h.run_steps(2);
        assert!(h.state().ask_close);
        h.get_by_label(tr("Save")).click();
        h.run_steps(3);
        assert!(!h.state().ask_close && h.state().doc.is_some());
        assert_eq!(h.state().window_names().len(), 3);
    }
}

/// OnLastWindowClose's script runs Close File itself: it runs once per try,
/// the question comes once and Cancel ends it.
#[test]
fn a_close_trigger_that_closes_the_file() {
    for step in [
        fmstore::scripts::CLOSE_FILE,
        fmstore::scripts::EXIT_APPLICATION,
    ] {
        for quits in [false, true] {
            let mut app = shop_app();
            script(&mut app, 92, "n", "$$n + 1", None);
            let e = app.engine.as_mut().unwrap();
            let s = e.scripts.iter_mut().find(|s| s.id == 92).unwrap();
            s.steps.push(Step::new(step));
            app.doc.as_mut().unwrap().triggers.file = vec![trigger(event::LAST_WINDOW_CLOSE, 92)];
            app.dirty = true;
            let mut h = harness_for(app);
            h.run_steps(3);
            match quits {
                true => drop(h.state_mut().quit()),
                false => h.state_mut().close_window(),
            }
            h.run_steps(12);
            if step == fmstore::scripts::EXIT_APPLICATION {
                // What the application's frame does.
                h.state_mut().quit();
                h.run_steps(2);
            }
            let n = global(&h, "$$n");
            assert!(["1", "2"].contains(&&*n), "{step} {quits}: {n}");
            assert!(h.state().ask_close, "{step} {quits}");
            h.get_by_label(tr("Cancel")).click();
            h.run_steps(12);
            assert!(!h.state().ask_close, "{step} {quits}");
            assert_eq!(global(&h, "$$n"), n);
        }
    }
}

/// Don't Save before quitting, with an OnRecordRevert script that asks: the
/// application waits for its answer, whatever it is, then goes on.
#[test]
fn an_action_waits_for_the_revert_trigger() {
    for answer in ["Yes", "No"] {
        let mut app = shop_app();
        asker(&mut app, 90, "r");
        let l = app.doc.as_ref().unwrap().layouts[app.layout].id;
        let d = app.doc.as_mut().unwrap();
        let t = trigger(event::RECORD_REVERT, 90);
        d.triggers.layouts.entry(l).or_default().push(t);
        let l = app.layout;
        app.doc.as_mut().unwrap().layouts[l].options |= fmp12::layouts::setup::NO_AUTO_SAVE;
        let mut h = harness_for(app);
        h.run_steps(3);
        crate::ui_tests::retype(&mut h, 2, "S");
        h.key_press(egui::Key::Tab);
        h.run_steps(3);
        assert!(h.state().editing.is_some());
        assert!(!h.state_mut().quit());
        h.run_steps(2);
        h.get_by_label(tr("Don't Save")).click();
        let quits = |h: &mut H| sent(h, ViewportId::ROOT).contains(&ViewportCommand::Close);
        assert!(!quits(&mut h), "waits");
        assert!(h.state().active.is_some());
        h.get_by_label(answer).click();
        assert!(quits(&mut h), "goes on");
        assert!(h.state().active.is_none());
        assert_eq!(global(&h, "$$r"), "1");
    }
}

/// Select Window shows a window Adjust Window hid.
#[test]
fn a_script_selects_a_hidden_window() {
    let mut app = shop_app();
    app.new_window();
    let name = app.front_name();
    let first = app.engine.as_ref().unwrap().windows[0].name.clone();
    let mut h = harness_for(app);
    h.run_steps(3);
    let mut hide = Step::new(31);
    hide.arg = fmstore::scripts::ADJUST_HIDE;
    let select = |h: &H, n: Option<&str>| {
        let mut s = Step::new(fmstore::scripts::SELECT_WINDOW);
        if let Some(n) = n {
            let c = calc(h.state(), &format!("\"{n}\"")).0;
            s.raw_params.kv.insert((vec![128, 5], 5), c);
        }
        s
    };
    let steps = vec![
        hide.clone(),
        select(&h, Some(&first)),
        select(&h, Some(&name)),
    ];
    run(&mut h, steps);
    assert_eq!(h.state().front_name(), name);
    assert!(h.state().hidden_windows().is_empty());
    let steps = vec![hide, select(&h, None)];
    run(&mut h, steps);
    assert!(h.state().hidden_windows().is_empty());
}

/// Annuler in a failed find's alert stops the script, with no other
/// message.
#[test]
fn cancel_in_a_step_alert() {
    let mut h = harness_for(shop_app());
    h.run_steps(3);
    let mut find = Step::new(crate::script_ui::PERFORM_QUICK_FIND);
    let c = calc(h.state(), "\"zzqqzz\"").0;
    find.raw_params.kv.insert((vec![128, 5], 5), c);
    let steps = vec![find, set(h.state(), "$$after", "1")];
    run(&mut h, steps);
    assert!(h.state().active.is_some());
    let label = match crate::i18n::french() {
        true => "Annuler",
        false => "Cancel",
    };
    h.get_all_by_label(label).last().unwrap().click();
    h.run_steps(3);
    let a = h.state();
    assert!(a.active.is_none() && a.messages.is_empty());
    assert_eq!(a.error, None);
    assert_eq!(global(&h, "$$after"), "");
}

/// New Window from Find mode: the window left keeps its request.
#[test]
fn a_window_left_in_find_mode_keeps_its_request() {
    let mut app = shop_app();
    app.start_find();
    app.request.insert(7, "abc".into());
    let was = app.win.id;
    app.new_window();
    assert_eq!(app.request[&7], "abc", "copied");
    app.request.clear();
    app.select_id(was);
    assert_eq!(app.mode(), Mode::Find);
    assert_eq!(app.request[&7], "abc");
}

/// Any order of new, closed, hidden, shown, renamed and selected windows,
/// by the user or by scripts: each window keeps its own state.
#[test]
fn windows_at_random() {
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for _ in 0..12 {
        let mut h = harness_for(shop_app());
        h.run_steps(2);
        let mut mark = 0;
        let mut marks = BTreeMap::new();
        for _ in 0..25 {
            let ids = h.state().window_ids();
            let some = ids[next(ids.len())];
            let what = next(9);
            match what {
                0 | 1 if ids.len() < 6 => h.state_mut().new_window(),
                2 if ids.len() > 1 => {
                    h.state_mut().close_id(some);
                }
                3 => h.state_mut().select_id(some),
                4 => h.state_mut().hide_window(),
                5 => {
                    let hidden = h.state().hidden_windows();
                    if let Some(n) = hidden.first() {
                        h.state_mut().show_window(n);
                    }
                }
                6 => h.state_mut().win.name = "Same".into(),
                7 if h.state().designer.is_none() => h.state_mut().enter_layout(),
                8 if ids.len() > 1 => {
                    let close = Step::new(id::CLOSE_WINDOW);
                    run(&mut h, vec![close]);
                }
                _ => {}
            }
            let was: Vec<u32> = ids;
            let ids = h.state().window_ids();
            // Its page is marked once, as it opens.
            let front = h.state().win.id;
            marks.retain(|id, _| was.contains(id) && ids.contains(id));
            marks.entry(front).or_insert_with(|| {
                mark += 1;
                h.state_mut().tabs.insert(9999, mark);
                mark
            });
            h.run_steps(2);
            assert_eq!(
                ids.iter().collect::<BTreeSet<_>>().len(),
                ids.len(),
                "{what}"
            );
            let app = h.state();
            for id in app.window_ids() {
                let tabs = match id == app.win.id {
                    true => Some(&app.tabs),
                    false => app.wins.extras.get(&id).map(|x| &x.tabs),
                };
                let mine = tabs.and_then(|t| t.get(&9999));
                assert_eq!(mine, marks.get(&id), "window {id} after {what}");
            }
        }
    }
}

/// The first object of the Shop file's Invoices layout, in the file at
/// `path`: its left edge.
fn left_at(path: &std::path::Path) -> f64 {
    let file = fmp12::File::from_bytes(std::fs::read(path).unwrap()).unwrap();
    let db = engine::Database::load(&file).unwrap();
    let l = db.layouts.iter().find(|l| l.name == "Invoices").unwrap();
    l.objects[0].bounds.left
}

/// Issue 57, FileMaker Pro 26.0.1: in Layout mode move an object, Window ›
/// New Window, then the close box of the first window, now behind. The
/// question about the layout comes; Cancel keeps all, Save writes it.
#[test]
fn the_close_box_of_a_window_behind_asks_about_its_layout() {
    // As an OS window of its own, and as the application's first one.
    for first_os_window in [false, true] {
        let (mut app, path) = on_disk(&format!("behind{first_os_window}"));
        let was = left_at(&path);
        let d = app.doc.as_ref().unwrap();
        app.layout = d.layouts.iter().position(|l| l.name == "Invoices").unwrap();
        app.enter_layout();
        let ds = app.designer.as_mut().unwrap();
        ds.select([ds.layout.objects[0].id]);
        ds.nudge(5.0, 0.0);
        let first = app.win.id;
        let mut h = harness_for(app);
        h.run_steps(3);
        h.get_by_label(tr("Window")).click();
        h.run_steps(2);
        h.get_by_label(tr("New Window")).click();
        h.run_steps(4);
        assert_eq!(h.state().window_names().len(), 2);
        assert_ne!(h.state().win.id, first, "behind");
        for answer in ["Cancel", "Save"] {
            if first_os_window {
                close_box(&mut h);
            } else {
                h.state_mut().wins.close = Some(first);
            }
            h.run_steps(3);
            h.get_by_label(crate::i18n::save_layout_question());
            assert_eq!(h.state().win.id, first, "in front, to be seen");
            assert_eq!(left_at(&path), was);
            h.get_by_label(tr(answer)).click();
            h.run_steps(4);
            if answer == "Cancel" {
                assert_eq!(h.state().window_names().len(), 2);
                assert!(h.state().designer.as_ref().unwrap().changed());
                // The other window in front again.
                let other = h.state().engine.as_ref().unwrap().windows[0].id;
                h.state_mut().select_id(other);
                h.run_steps(2);
            }
        }
        assert_eq!(left_at(&path), was + 5.0);
        assert_eq!(h.state().window_ids().len(), 1);
        assert_ne!(h.state().win.id, first);
        assert_eq!(h.state().mode(), Mode::Layout, "the other one stays");
        drop(h);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}

/// SCR-D7 R29: a script that closes a window behind in Layout mode asks
/// about its layout, with error capture on too. Cancel: 1, it stays.
#[test]
fn a_script_closing_a_window_asks_about_its_layout() {
    for (answer, windows, by) in [("Cancel", 2, 0.0), ("No", 1, 0.0), ("Save", 1, 5.0)] {
        let mut app = shop_app();
        app.enter_layout();
        let ds = app.designer.as_mut().unwrap();
        let object = ds.layout.objects[0].id;
        ds.select([object]);
        ds.nudge(5.0, 0.0);
        let was = ds.layout.objects[0].bounds.left - 5.0;
        app.win.name = "First".into();
        let layout = app.layout;
        app.new_window();
        let (name, error) = (calc(&app, "\"First\""), calc(&app, "Get ( LastError )"));
        let mut h = harness_for(app);
        h.run_steps(3);
        let mut capture = Step::new(id::SET_ERROR_CAPTURE);
        capture.params = StepParams::Switch(true);
        let mut close = Step::new(id::CLOSE_WINDOW);
        (close.options, close.arg) = (0x4002, 1);
        close.raw_params.kv.insert((vec![128, 5], 5), name.0);
        let mut seen = Step::new(id::SET_VARIABLE);
        seen.params = StepParams::SetVariable {
            name: "$$error".into(),
            value: Some(error),
            repetition: None,
        };
        run(&mut h, vec![capture, close, seen]);
        h.get_by_label(crate::i18n::save_layout_question());
        assert_eq!(h.state().window_names().len(), 2);
        h.get_by_label(tr(answer)).click();
        h.run_steps(4);
        let a = h.state();
        assert_eq!(a.window_names().len(), windows, "{answer}");
        let l = &a.doc.as_ref().unwrap().layouts[layout];
        assert_eq!(l.objects[0].bounds.left, was + by, "{answer}");
        assert_eq!(global(&h, "$$error"), if windows == 2 { "1" } else { "0" });
    }
}

/// Two windows of one name on one layout: a change in the front one is
/// refused while the one behind has unsaved changes, which stay.
#[test]
fn windows_of_one_name_share_no_layout_change() {
    let mut app = shop_app();
    app.enter_layout();
    let nudge = |a: &mut App| {
        let ds = a.designer.as_mut().unwrap();
        ds.select([ds.layout.objects[0].id]);
        ds.nudge(5.0, 0.0);
    };
    nudge(&mut app);
    let first = app.win.id;
    app.new_window();
    app.engine.as_mut().unwrap().windows[0].name = "Same".into();
    app.win.name = "Same".into();
    let mut h = harness_for(app);
    h.run_steps(3);
    nudge(h.state_mut());
    h.run_steps(2);
    let a = h.state();
    assert_eq!(a.messages.len(), 1);
    assert!(!a.designer.as_ref().unwrap().changed());
    let behind = a.wins.extras[&first].designer.as_ref().unwrap();
    assert!(behind.changed());
}

/// What the user typed during a pause is written when the script then
/// closes the last window; a value refused keeps the file open, with its
/// alert.
#[test]
fn typed_during_a_pause_then_closed() {
    for (typed, closes) in [("S", true), ("XS", false)] {
        let (mut app, path) = on_disk("paused");
        let d = app.doc.as_ref().unwrap();
        app.layout = d.layouts.iter().position(|l| l.name == "Invoices").unwrap();
        let mut h = harness_for(app);
        h.run_steps(3);
        let mut pause = Step::new(id::PAUSE_RESUME);
        pause.params = StepParams::Pause(None);
        run(&mut h, vec![pause, Step::new(id::CLOSE_WINDOW)]);
        assert!(h.state().active.is_some());
        crate::ui_tests::retype(&mut h, 2, typed);
        h.run_steps(2);
        h.state_mut().answer(script::Answer::Continue, 0.0);
        h.run_steps(4);
        let a = h.state();
        assert_eq!(a.doc.is_none(), closes);
        assert_eq!((a.alert.is_some(), a.ask_close), (!closes, false));
        assert_eq!(size_at(&path), if closes { "S" } else { "M" });
        drop(h);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}

/// Don't Save while a script is paused: the action goes on at once, not
/// after that script.
#[test]
fn a_revert_does_not_wait_for_a_paused_script() {
    let mut app = shop_app();
    let l = app.layout;
    app.doc.as_mut().unwrap().layouts[l].options |= fmp12::layouts::setup::NO_AUTO_SAVE;
    let mut h = harness_for(app);
    h.run_steps(3);
    let mut pause = Step::new(id::PAUSE_RESUME);
    pause.params = StepParams::Pause(None);
    run(&mut h, vec![pause]);
    crate::ui_tests::retype(&mut h, 2, "S");
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    assert!(h.state().editing.is_some());
    assert!(!h.state_mut().quit());
    h.run_steps(2);
    h.get_by_label(tr("Don't Save")).click();
    h.run_steps(1);
    let a = h.state();
    assert!(a.active.as_ref().is_some_and(|x| x.pre.is_none()));
    assert!(a.editing.is_none() && a.leaving.again.is_none());
}

/// A Mac's Quit does not end at once a file whose closing runs a script.
#[test]
fn a_close_trigger_is_not_saved_yet() {
    let mut app = shop_app();
    app.dirty = false;
    assert!(app.saved());
    app.doc.as_mut().unwrap().triggers.file = vec![trigger(event::LAST_WINDOW_CLOSE, 92)];
    assert!(!app.saved());
}

/// Select Window, Close Window and Go to Layout in a script: each window has
/// its own front panels and sort directions back.
#[test]
fn a_script_brings_back_a_windows_panels_and_sorts() {
    let mut app = shop_app();
    app.new_window();
    let name = app.front_name();
    let first = app.engine.as_ref().unwrap().windows[0].name.clone();
    let mut h = harness_for(app);
    h.run_steps(3);
    let field = {
        let db = &h.state().doc.as_ref().unwrap().db;
        let t = db.tables.iter().find(|t| t.name == "Invoices").unwrap();
        t.field_by_name("Size").unwrap().id
    };
    let mark = |h: &mut H, panel: u64, order: engine::Order| {
        let a = h.state_mut();
        let o = a.occ().unwrap();
        a.tabs.insert(9999, panel);
        a.sorted.insert(o, true);
        a.last_sort.insert(o, vec![(field, order).into()]);
    };
    let marked = |h: &H| {
        let a = h.state();
        let sort = a
            .last_sort
            .get(&a.occ().unwrap())
            .cloned()
            .unwrap_or_default();
        (a.tabs.get(&9999).copied(), sort.first().copied())
    };
    let select = |h: &H, n: &str| {
        let mut s = Step::new(fmstore::scripts::SELECT_WINDOW);
        let c = calc(h.state(), &format!("\"{n}\"")).0;
        s.raw_params.kv.insert((vec![128, 5], 5), c);
        s.arg = 1;
        s
    };
    let (up, down) = (engine::Order::Ascending, engine::Order::Descending);
    mark(&mut h, 2, down);
    let steps = vec![select(&h, &first)];
    run(&mut h, steps);
    assert_eq!(h.state().front_name(), first);
    assert_eq!(marked(&h).0, None, "not the panel of the window left");
    mark(&mut h, 1, up);
    let steps = vec![select(&h, &name)];
    run(&mut h, steps);
    assert_eq!(marked(&h), (Some(2), Some((field, down).into())));
    run(&mut h, vec![Step::new(id::CLOSE_WINDOW)]);
    assert_eq!(h.state().front_name(), first);
    assert_eq!(marked(&h), (Some(1), Some((field, up).into())));
}

/// Exit Application on a button, with no script, quits: the file is not
/// closed first.
#[test]
fn exit_application_on_a_button() {
    let mut h = harness_for(shop_app());
    h.run_steps(3);
    let step = Step::new(fmstore::scripts::EXIT_APPLICATION);
    h.state_mut().start_run(move |e, x| e.start_step(x, &step));
    let asked = sent(&mut h, ViewportId::ROOT);
    assert!(asked.contains(&ViewportCommand::Close));
    assert!(h.state().doc.is_some());
}

/// REC-07 §2.9 (X35): Revert Transaction with a code of its own shows its
/// message, and the script goes on after OK.
#[test]
fn a_custom_revert_error_shows_its_message() {
    let mut h = harness_for(shop_app());
    h.run_steps(3);
    let mut revert = Step::new(207);
    revert.options = 0x300;
    for (i, src) in [(0u32, "1"), (1, "5002"), (2, "\"boom5002\"")] {
        let c = calc(h.state(), src).0;
        (revert.raw_params.kv).insert((vec![128 + i, 5], 5), c);
    }
    let after = set(h.state(), "$$after", "Get ( LastError )");
    run(&mut h, vec![Step::new(205), revert, Step::new(206), after]);
    h.get_by_label_contains("[5002] boom5002");
    assert_eq!(global(&h, "$$after"), "");
    h.get_all_by_label("OK").last().unwrap().click();
    h.run_steps(3);
    assert_eq!(global(&h, "$$after"), "5002");
}

/// A script's find, made on another layout than the one left in front, is
/// kept as a find on that layout's table; Saved Finds and Modify Last Find
/// have it (FND-08).
#[test]
fn a_scripts_find_keeps_its_own_table() {
    use fmp12::scripts::{FieldRef, FindRequest, LayoutDest};
    let mut h = harness_for(shop_app());
    h.run_steps(3);
    let d = h.state().doc.as_ref().unwrap();
    let c = d.db.tables.iter().find(|t| t.name == "Clients").unwrap();
    let name = c.field_by_name("Name").unwrap().id;
    let to = d.db.occurrences.iter().find(|o| o.name == "Clients");
    let to = to.unwrap().id;
    let go = |name: &str| {
        let mut s = Step::new(id::GO_TO_LAYOUT);
        s.params = StepParams::GoToLayout {
            dest: LayoutDest::Layout(d.layouts.iter().find(|l| l.name == name).unwrap().id),
            animation: 0,
        };
        s
    };
    let mut find = Step::new(id::PERFORM_FIND);
    let field = FieldRef {
        to,
        field: name,
        repetition: 1,
    };
    find.params = StepParams::Find {
        pause: false,
        restore: true,
        requests: vec![FindRequest {
            omit: false,
            criteria: vec![(field, "Ada".into())],
        }],
    };
    let steps = vec![go("Clients"), find, go("Invoices")];
    run(&mut h, steps);
    let app = h.state_mut();
    let d = app.doc.as_ref().unwrap();
    assert_eq!(d.layouts[app.layout].name, "Invoices");
    let f = fmstore::savedfinds::read_finds(d.file.bytes()).unwrap();
    let (at, text) = &f.finds[&f.recent[0]].requests[0].criteria[0];
    assert_eq!((at.occurrence & 0xFFF, at.field), (to, name));
    assert_eq!(text, "Ada");
    assert_eq!(app.win.last_find_to, to);
    // Saved from the Invoices layout, it is still a find on Clients.
    app.ask_save_find();
    let at = app.m5.save_reqs[0].criteria[0].0;
    assert_eq!((at.occurrence & 0xFFF, at.field), (to, name));
}
