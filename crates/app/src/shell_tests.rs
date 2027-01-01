//! The application shell: what is saved and when, the last find, the menus'
//! shortcuts, the Data Viewer, the toolbars. On the Shop file of
//! `ui_tests::shop_app` (Invoices: ClientId, ClientName, Size).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui::{Key, Modifiers as M};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use fmp12::scripts::{Script, Step, StepParams, id};

use super::*;
use crate::lay02_tests::painted;
use crate::trigger_tests::{global, on_object, script as add_script, trigger};
use crate::ui_tests::{click_input, harness_for, retype, shop_app};

fn run(app: App) -> Harness<'static, App> {
    let mut h = harness_for(app);
    h.run_steps(3);
    h
}

fn press(h: &mut Harness<'_, App>, m: M, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(4);
}

const CTRL: M = M::COMMAND;
fn alt() -> M {
    M::COMMAND | M::ALT
}
fn shift() -> M {
    M::COMMAND | M::SHIFT
}

/// The Shop file on disk, open on Invoices.
fn on_disk(name: &str) -> (std::path::PathBuf, App) {
    let dir = std::env::temp_dir().join(format!("bc_shell_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("Shop.fmp12");
    let bytes = saved_bytes(shop_app().doc.as_ref().unwrap(), None).unwrap();
    std::fs::write(&p, bytes).unwrap();
    let mut app = App::default();
    app.open_path(&p);
    let d = app.doc.as_ref().unwrap();
    app.layout = d.layouts.iter().position(|l| l.name == "Invoices").unwrap();
    (p, app)
}

/// The Size of the first invoice in the file at `p`, read from a copy.
fn size_in(p: &std::path::Path) -> String {
    let copy = p.with_file_name("peek.bin");
    std::fs::copy(p, &copy).unwrap();
    let f = fmp12::File::from_bytes(std::fs::read(&copy).unwrap()).unwrap();
    size(&Database::load(&f).unwrap())
}

fn size(db: &Database) -> String {
    let t = db.tables.iter().find(|t| t.name == "Invoices").unwrap();
    db.value(t.id, 0, t.field_by_name("Size").unwrap().id)
        .to_text()
}

/// A new text field in the place of Size (object 102): its table and id.
fn third_field(app: &mut App, set: impl FnOnce(&mut fmp12::schema_edit::FieldSpec)) -> (u32, u32) {
    let (li, tid) = (app.layout, app.table().unwrap());
    let d = app.doc.as_mut().unwrap();
    let mut f = fmp12::schema_edit::FieldSpec::new("Third", fmp12::schema::DataType::Text);
    set(&mut f);
    let f = d.db.add_field(&mut d.file, tid, &f).unwrap();
    let o = d.layouts[li].objects.iter_mut().find(|o| o.id == 102);
    o.unwrap().field.as_mut().unwrap().1 = f.into();
    (tid, f)
}

fn criterion(h: &Harness<'_, App>) -> Vec<String> {
    let all = h.state().typed_requests();
    all.into_iter()
        .flat_map(|r| r.criteria.into_iter().map(|c| c.1))
        .collect()
}

/// The Shop file on disk, a script waiting inside Open Transaction: Size
/// was set to S and committed before it, to L in it.
fn in_a_transaction(name: &str) -> (std::path::PathBuf, Harness<'static, App>) {
    let (p, mut app) = on_disk(name);
    let d = app.doc.as_ref().unwrap();
    let names = script::text::Names {
        db: &d.db,
        scripts: &[],
    };
    let o = d.db.occurrences.iter().find(|o| o.name == "Invoices");
    let to = o.unwrap().id;
    let field = d.db.table_of(to).unwrap().field_by_name("Size").unwrap().id;
    let set = |v: &str| {
        let mut set = Step::new(id::SET_FIELD);
        set.params = StepParams::SetField {
            field: Some(fmp12::scripts::FieldRef {
                to,
                field,
                repetition: 1,
            }),
            value: Some(names.compile(v).unwrap()),
            repetition: None,
        };
        set
    };
    let (small, large) = (set("\"S\""), set("\"L\""));
    let mut commit = Step::new(id::COMMIT);
    commit.params = StepParams::Commit {
        skip_validation: false,
        dialog: false,
        force: false,
    };
    let mut pause = Step::new(id::PAUSE_RESUME);
    pause.params = StepParams::Pause(None);
    app.engine.as_mut().unwrap().scripts = vec![Script {
        id: 1,
        name: "S".into(),
        steps: vec![
            small,
            commit.clone(),
            Step::new(id::OPEN_TRANSACTION),
            large,
            commit,
            pause,
            Step::new(id::COMMIT_TRANSACTION),
        ],
        ..Default::default()
    }];
    let mut h = run(app);
    h.state_mut().start_run(|e, h| e.start(h, 1, None));
    h.run_steps(4);
    assert!(h.state().active.is_some() && h.state().in_transaction());
    (p, h)
}

/// REC-07 §2.2: a script that waits inside Open Transaction: nothing of it
/// is in the file, by itself nor by File › Save, until its Commit
/// Transaction.
#[test]
fn an_open_transaction_is_not_saved() {
    let (p, mut h) = in_a_transaction("transaction");
    let a = h.state_mut();
    a.dirty = true;
    a.flush();
    assert_eq!(size_in(&p), "M", "written by itself");
    let ctx = h.ctx.clone();
    h.state_mut().save(&ctx);
    assert_eq!(size_in(&p), "M", "written by Save");
    assert!(h.state().error.is_some() && h.state().dirty);
    h.state_mut().open_manage_database();
    assert!(h.state().manage_db.is_none(), "its OK writes the file");
    h.state_mut().answer(script::Answer::Continue, 0.0);
    h.run_steps(4);
    assert_eq!(size_in(&p), "L", "committed");
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

/// Quitting, or closing the file or its last window, ends the script that
/// waits inside a transaction, which is reverted (REC-07 §2.7); what was
/// committed before it is saved.
#[test]
fn quitting_reverts_an_open_transaction() {
    type Way = (&'static str, fn(&mut App));
    let ways: [Way; 4] = [
        ("quit", |a| assert!(a.quit(), "nothing to ask")),
        ("close_all", App::close_all),
        ("close_window", App::close_window),
        // Close File of another file's script.
        ("asked", |a| {
            let p = a.doc.as_ref().unwrap().path.clone().unwrap();
            a.others.push(shop_app());
            a.others[0].other_files_changed(&[], &[p]);
        }),
    ];
    for (way, close) in ways {
        let (p, mut h) = in_a_transaction(way);
        close(h.state_mut());
        h.run_steps(2);
        let a = h.state();
        assert!(!a.in_transaction() && a.active.is_none() && !a.dirty);
        assert_eq!(a.doc.is_some(), matches!(way, "quit" | "asked"), "{way}");
        assert_eq!(size_in(&p), "S", "{way}");
        drop(h);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}

/// REC-07 §2.1: File › Save refuses the Script Workspace's unbalanced
/// transaction blocks as its own Save does.
#[test]
fn save_refuses_an_unbalanced_transaction() {
    let mut app = shop_app();
    app.open_workspace();
    app.workspace.scripts = vec![Script {
        id: 1,
        name: "S".into(),
        steps: vec![Step::new(id::OPEN_TRANSACTION)],
        ..Default::default()
    }];
    app.workspace.dirty = true;
    app.save_to(&egui::Context::default(), false, None, CopyKind::Copy, true);
    assert_eq!(app.messages.len(), 1);
    assert!(app.workspace.dirty && app.workspace.open);
    let d = app.doc.as_ref().unwrap();
    assert!(app.engine.as_ref().unwrap().scripts.is_empty());
    assert!(d.path.is_none());
}

/// A write that fails for a passing cause (here the place of the temporary
/// file is taken) is tried again at the next commit.
#[test]
fn a_failed_write_is_tried_again() {
    let (p, mut app) = on_disk("retry");
    prefs::set(prefs::Prefs {
        extra: [("in_place_saves".to_string(), "false".to_string())].into(),
        ..Default::default()
    });
    let tmp = p.with_file_name("Shop.fmp12.basecraft-tmp");
    std::fs::create_dir(&tmp).unwrap();
    app.view = View::Form;
    let mut h = run(app);
    retype(&mut h, 2, "S");
    assert!(h.state_mut().commit_record());
    h.run_steps(2);
    assert!(h.state().dirty && !h.state().write_failed);
    assert!(h.state().error.is_some(), "told");
    assert_eq!(size_in(&p), "M");
    std::fs::remove_dir(&tmp).unwrap();
    retype(&mut h, 2, "L");
    assert!(h.state_mut().commit_record());
    h.run_steps(2);
    assert_eq!(size_in(&p), "L");
    assert!(!h.state().dirty && h.state().error.is_none());
    prefs::set(prefs::Prefs::default());
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

/// A file another program has open is not opened, as in FileMaker.
#[test]
fn a_file_in_use_is_not_opened() {
    let (p, app) = on_disk("in_use");
    drop(app);
    let other = external_ui::alone(&p).unwrap();
    let mut app = App::default();
    app.open_path(&p);
    assert!(app.doc.is_none() && app.error.is_none());
    let said = tr("“{name}” is currently in use and could not be opened.");
    assert_eq!(app.messages.len(), 1);
    assert_eq!(app.messages[0].1, said.replace("{name}", "Shop.fmp12"));
    drop(other);
    app.messages.clear();
    app.open_path(&p);
    assert!(app.doc.is_some() && app.messages.is_empty());
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

/// No other program opens a file that is open here, changed or not, as with
/// FileMaker. One that nobody can write is open to all who read it.
#[test]
fn an_open_file_is_locked() {
    use external_ui::in_use;
    let (p, mut app) = on_disk("locked");
    assert!(in_use(&p), "not once it is open");
    for (in_place, now) in [("false", "S"), ("true", "L")] {
        prefs::set(prefs::Prefs {
            extra: [("in_place_saves".to_string(), in_place.to_string())].into(),
            ..Default::default()
        });
        let d = app.doc.as_mut().unwrap();
        let t = d.db.tables.iter().find(|t| t.name == "Invoices").unwrap();
        let (t, f) = (t.id, t.field_by_name("Size").unwrap().id);
        d.db.set_values(t, 0, &[(f, now.into())]);
        app.dirty = true;
        app.flush();
        assert!(!app.dirty && app.error.is_none(), "{in_place}");
        assert!(in_use(&p), "{in_place}: not once it is saved");
        app.disk.close();
        assert!(in_use(&p), "{in_place}: not between two saves");
        assert_eq!(size_in(&p), now);
    }
    prefs::set(prefs::Prefs::default());
    // This window may open it again, and lets go of it with the file.
    app.open_path(&p);
    assert!(app.messages.is_empty() && app.doc.is_some() && in_use(&p));
    drop(app);
    assert!(!in_use(&p), "still locked");
    let mut rights = std::fs::metadata(&p).unwrap().permissions();
    rights.set_readonly(true);
    std::fs::set_permissions(&p, rights).unwrap();
    let apps = [(); 2].map(|()| {
        let mut app = App::default();
        app.open_path(&p);
        app
    });
    assert!(
        apps.iter()
            .all(|a| a.doc.is_some() && a.messages.is_empty())
    );
    #[cfg(unix)]
    {
        let alone = std::fs::File::open(&p).unwrap().try_lock();
        assert!(alone.is_err(), "not locked at all");
    }
    drop(apps);
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

/// A file another program opened later is not saved, in place or whole: that
/// program would go on writing into a file that is gone. It is once closed.
#[test]
fn a_file_in_use_is_not_replaced() {
    let (p, mut app) = on_disk("not_replaced");
    let mut was = "M";
    for (in_place, now) in [("false", "S"), ("true", "L")] {
        prefs::set(prefs::Prefs {
            extra: [("in_place_saves".to_string(), in_place.to_string())].into(),
            ..Default::default()
        });
        // (Our own lock keeps it out, where the disk knows locks.)
        app.disk.unlock();
        let other = external_ui::alone(&p).unwrap();
        let d = app.doc.as_mut().unwrap();
        let t = d.db.tables.iter().find(|t| t.name == "Invoices").unwrap();
        let (t, f) = (t.id, t.field_by_name("Size").unwrap().id);
        d.db.set_values(t, 0, &[(f, now.into())]);
        app.dirty = true;
        app.flush();
        assert!(app.dirty && !app.write_failed, "{in_place}");
        assert_eq!(app.error, Some(external_ui::busy("Shop").text));
        drop(other);
        assert_eq!(size_in(&p), was, "{in_place}");
        app.error = None;
        app.save(&egui::Context::default());
        assert!(!app.dirty && app.error.is_none(), "{in_place}");
        assert_eq!(size_in(&p), now);
        was = now;
    }
    prefs::set(prefs::Prefs::default());
    drop(app);
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

/// A read-only file opens without a message, and the first character typed
/// in it is refused. Any other change is not written, with the same words,
/// and the file it is then saved to takes typing again.
#[test]
fn a_read_only_file_refuses_what_is_typed() {
    let (p, app) = on_disk("read_only");
    let at = app.layout;
    drop(app);
    let mut perm = std::fs::metadata(&p).unwrap().permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&p, perm.clone()).unwrap();
    let mut app = App::default();
    app.open_path(&p);
    assert!(app.messages.is_empty() && app.error.is_none());
    (app.layout, app.view) = (at, View::Form);
    let mut h = run(app);
    retype(&mut h, 2, "S");
    h.run_steps(2);
    let said = tr(editing::FILE_NOT_MODIFIABLE);
    assert_eq!(h.state().messages.len(), 1);
    assert_eq!(h.state().messages[0].1, said);
    h.get_by_label("OK").click();
    h.run_steps(5);
    assert!(h.state().messages.is_empty(), "no alert loop");
    assert!(h.state_mut().commit_record());
    assert!(!h.state().dirty && h.state().error.is_none());
    assert_eq!(size(&h.state().doc.as_ref().unwrap().db), "M");

    h.state_mut().new_record();
    h.run_steps(2);
    assert!(h.state_mut().commit_record());
    h.run_steps(2);
    assert!(h.state().dirty && h.state().write_failed);
    assert_eq!(h.state().error.as_deref(), Some(said));
    h.state_mut().error = None;
    let mine = p.with_file_name("Mine.fmp12");
    launch::SAVE_AS.with(|s| *s.borrow_mut() = Some(mine.clone()));
    h.state_mut().save(&egui::Context::default());
    assert!(!h.state().dirty && h.state().error.is_none());
    h.state_mut().go_to_number(browse::GoTo::Record, 1);
    h.run_steps(2);
    retype(&mut h, 2, "L");
    assert!(h.state_mut().commit_record());
    h.run_steps(2);
    assert_eq!((size_in(&mine), size_in(&p)), ("L".into(), "M".into()));
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    std::fs::set_permissions(&p, perm).unwrap();
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

/// SCR-12 §2.3: Paste reads the system's clipboard, not the text a script
/// copied last; Copy puts its text there.
#[test]
fn a_scripts_paste_reads_the_system_clipboard() {
    TEST_CLIPBOARD.with(|c| *c.borrow_mut() = Some("L".into()));
    let mut app = shop_app();
    app.engine.as_mut().unwrap().clipboard = Some("S".into());
    let mut h = run(app);
    click_input(&mut h, 2);
    h.run_steps(3);
    let mut paste = Step::new(id::PASTE);
    paste.options = fmp12::scripts::opt::SELECT;
    h.state_mut().start_run(move |e, h| e.start_step(h, &paste));
    h.run_steps(3);
    assert_eq!(size(&h.state().doc.as_ref().unwrap().db), "L");
    h.state_mut().with_host(|_, h| {
        use script::Host;
        h.set_clipboard("new".into());
    });
    assert_eq!(
        TEST_CLIPBOARD.with(|c| c.borrow_mut().take()).as_deref(),
        Some("new")
    );
}

/// FND-08: Modify Last Find gives the last find performed, whatever was
/// typed in Find mode and dropped since.
#[test]
fn the_last_find_is_the_one_performed() {
    let mut h = run(shop_app());
    let find = |h: &mut Harness<'_, App>, s: &str| {
        press(h, CTRL, Key::F);
        retype(h, 2, s);
    };
    find(&mut h, "M");
    h.state_mut().perform_find();
    h.run_steps(3);
    assert!(h.state().mode() == Mode::Browse);
    find(&mut h, "L");
    press(&mut h, CTRL, Key::B);
    assert!(h.state().mode() == Mode::Browse);
    press(&mut h, CTRL, Key::R);
    assert!(h.state().mode() == Mode::Find);
    assert_eq!(criterion(&h), ["M"], "left by Ctrl+B");
    // What is typed is what a script finds.
    retype(&mut h, 2, "S");
    let mut find = Step::new(id::PERFORM_FIND);
    find.params = StepParams::Find {
        pause: false,
        requests: Vec::new(),
        restore: false,
    };
    h.state_mut().start_run(move |e, h| e.start_step(h, &find));
    h.run_steps(3);
    assert_eq!(criterion(&h), ["S"], "a script's find");
}

/// REC-02 §2.2: undoing in a global field opens no record.
#[test]
fn undo_in_a_global_opens_no_record() {
    let mut app = shop_app();
    let (tid, size) = third_field(&mut app, |f| f.storage.global = true);
    let mut h = run(app);
    retype(&mut h, 2, "x");
    press(&mut h, CTRL, Key::Z);
    assert!(h.state().editing.is_none(), "undo");
    let ctx = h.ctx.clone();
    h.state_mut().insert_now(&ctx, "Current User Name");
    h.run_steps(1);
    assert!(h.state().editing.is_none(), "Insert");
    let held = |h: &Harness<'_, App>| {
        let d = h.state().doc.as_ref().unwrap();
        d.db.table(tid).unwrap().held_globals.contains_key(&size)
    };
    assert!(held(&h), "relationships keep the old value");
    click_input(&mut h, 0);
    h.run_steps(3);
    assert!(!held(&h), "until the field is left");
}

/// The same in Table view: typing in a global stamps no record.
#[test]
fn a_global_in_table_view_opens_no_record() {
    for global in [true, false] {
        let mut app = shop_app();
        let (tid, third) = third_field(&mut app, |f| f.storage.global = global);
        let d = app.doc.as_mut().unwrap();
        let mut by = fmp12::schema_edit::FieldSpec::new("By", fmp12::schema::DataType::Text);
        by.auto_enter.stamp = Some(fmp12::schema::AutoStamp::ModificationAccountName);
        let by = d.db.add_field(&mut d.file, tid, &by).unwrap();
        let mut h = run(app);
        h.state_mut().set_view(View::Table);
        h.run_steps(3);
        retype(&mut h, 2, "x");
        assert!(h.state().view == View::Table);
        let db = &h.state().doc.as_ref().unwrap().db;
        assert_eq!(db.field_text(tid, 0, third, 1), "x", "global: {global}");
        let stamp = if global { "" } else { "Admin" };
        assert_eq!(db.field_text(tid, 0, by, 1), stamp, "global: {global}");
    }
}

/// A shortcut acts with its own modifiers only, and as its menu item:
/// greyed, it does nothing.
#[test]
fn shortcuts_have_their_modifiers_exactly() {
    let mut h = run(shop_app());
    let records = |h: &Harness<'_, App>| {
        let d = h.state().doc.as_ref().unwrap();
        let t = h.state().table().unwrap();
        d.db.table(t).unwrap().records.len()
    };
    press(&mut h, shift(), Key::N);
    press(&mut h, alt(), Key::N);
    assert_eq!(records(&h), 1, "no field: Ctrl+Shift+N");
    press(&mut h, shift(), Key::R);
    press(&mut h, alt(), Key::U);
    assert!(h.state().mode() == Mode::Browse);
    press(&mut h, M::NONE, Key::F3);
    let near = h.state().win.zoom;
    assert!(near > 100);
    press(&mut h, M::SHIFT, Key::F3);
    assert_eq!(h.state().win.zoom, 100, "Shift+F3 zooms out");
    press(&mut h, CTRL, Key::P);
    assert!(h.state().steps_ui.print_dialog.is_some(), "Ctrl+P");
    h.state_mut().steps_ui.print_dialog = None;
    // In a field, Ctrl+Shift+L aligns.
    click_input(&mut h, 2);
    press(&mut h, shift(), Key::L);
    assert!(h.state().mode() == Mode::Browse, "Ctrl+Shift+L");
    // One request: Delete Request is greyed.
    press(&mut h, CTRL, Key::F);
    retype(&mut h, 2, "M");
    press(&mut h, CTRL, Key::E);
    assert_eq!(criterion(&h), ["M"], "Ctrl+E");
}

/// On a Mac, Control and Command together are the system's (⌃⌘F: full
/// screen).
#[test]
fn a_macs_control_and_command_are_no_shortcut() {
    let mut h = run(shop_app());
    h.ctx.set_os(egui::os::OperatingSystem::Mac);
    let command = M::MAC_CMD | M::COMMAND;
    press(&mut h, command | M::CTRL, Key::F);
    assert!(h.state().mode() == Mode::Browse);
    press(&mut h, command, Key::F);
    assert!(h.state().mode() == Mode::Find);
}

/// Ctrl+J with every record found keeps the sort: Show All is greyed.
#[test]
fn show_all_greyed_keeps_the_sort() {
    let mut app = shop_app();
    let o = app.occ().unwrap();
    app.sorted.insert(o, true);
    let mut h = run(app);
    press(&mut h, CTRL, Key::J);
    assert_eq!(h.state().sorted.get(&o), Some(&true));
}

/// Layout mode leaves the arrows to a text box that has the keyboard, and
/// every shortcut to Set Tab Order while it is open.
#[test]
fn layout_mode_leaves_keys_to_what_is_open() {
    let mut h = run(shop_app());
    press(&mut h, CTRL, Key::L);
    let layout = |h: &Harness<'_, App>| (h.state().mode() == Mode::Layout, h.state().layout);
    let was = layout(&h);
    assert!(was.0);
    h.state_mut().designer.as_mut().unwrap().open_tab_order();
    h.run_steps(2);
    for k in [Key::L, Key::B, Key::ArrowUp, Key::ArrowDown] {
        press(&mut h, CTRL, k);
        assert_eq!(layout(&h), was, "{k:?} in Set Tab Order");
    }
    press(&mut h, M::NONE, Key::Escape);
    assert!(!h.state().designer.as_ref().unwrap().asking());
    let on = |b: &egui_kittest::Node<'_>| !b.accesskit_node().is_disabled();
    h.get_all_by_role(egui::accesskit::Role::TextInput)
        .rfind(on)
        .unwrap()
        .focus();
    h.run_steps(2);
    assert!(h.ctx.memory(|m| m.focused()).is_some());
    for k in [Key::ArrowUp, Key::ArrowDown] {
        press(&mut h, CTRL, k);
        assert_eq!(layout(&h), was, "{k:?} in a text box");
    }
    press(&mut h, CTRL, Key::L);
    assert!(!layout(&h).0, "Ctrl+L leaves Layout mode");
    press(&mut h, CTRL, Key::L);
    press(&mut h, CTRL, Key::W);
    assert!(h.state().doc.is_none(), "Ctrl+W closes from Layout mode");
}

/// APP-01's French annexes: `$` and `*` of a French keyboard, which egui
/// names by their place on a US one.
#[test]
fn french_keys_insert_as_their_menu_says() {
    let mut h = run(shop_app());
    i18n::set_french(Some(true));
    click_input(&mut h, 2);
    h.run_steps(2);
    press(&mut h, CTRL, Key::CloseBracket);
    let shown = painted(&h);
    i18n::set_french(None);
    assert!(shown.iter().any(|s| s.contains("/20")), "a date: {shown:?}");
}

/// CAL-01 §2.6: what the Data Viewer shows for an expression, read when
/// something changed and not at each frame.
#[test]
fn the_data_viewers_values() {
    let mut app = shop_app();
    app.watches = [
        "\"x\" & Evaluate ( \"nope\" )",
        "Nowhere::x",
        "1 +",
        "\"x\" & 1/0",
        "Let ( $$n = $$n + 1 ; $$n )",
        "Longueur ( \"abc\" )",
    ]
    .map(String::from)
    .to_vec();
    app.data_viewer = true;
    app.debugger.current_tab = false;
    let mut h = run(app);
    h.run_steps(5);
    let values = |h: &Harness<'_, App>| h.state().watched.clone().unwrap().1;
    let first = values(&h);
    let want = ["<Field Missing>", "<Table Missing>", "", "x?"];
    assert_eq!(first[..4], want);
    assert_eq!(first[5], "3", "a French name");
    h.run_steps(5);
    assert_eq!(values(&h), first, "nothing changed");
    let n: u32 = first[4].parse().unwrap();
    h.get_by_label(debugger::t("Refresh Values")).click();
    h.run_steps(5);
    assert_eq!(
        values(&h)[4],
        (n + 1).to_string(),
        "Refresh Values reads once more"
    );
}

/// The Data Viewer's expressions are back after a restart, in the order the
/// handles gave them.
#[test]
fn the_data_viewer_keeps_its_expressions() {
    prefs::set(prefs::Prefs::default());
    let mut app = shop_app();
    app.data_viewer = true;
    app.debugger.current_tab = false;
    app.watches = vec!["11".into(), "12".into(), "13".into()];
    let mut h = run(app);
    let cells: Vec<_> = ["11", "12", "13"]
        .map(|s| {
            let cell = egui_kittest::kittest::by().value(s);
            let mut all = h.get_all(cell).map(|n| n.rect());
            all.find(|r| r.width() < 60.0).unwrap()
        })
        .to_vec();
    let grip = |i: usize| cells[i].left_center() - egui::vec2(10.0, 0.0);
    h.drag_at(grip(0));
    h.run_steps(1);
    h.hover_at(grip(1));
    h.run_steps(1);
    h.hover_at(grip(2));
    h.run_steps(1);
    h.drop_at(grip(2));
    h.run_steps(3);
    assert_eq!(h.state().watches, ["12", "13", "11"]);
    let mut again = shop_app();
    again.data_viewer = true;
    let h = run(again);
    assert_eq!(h.state().watches, ["12", "13", "11"]);
    prefs::set(prefs::Prefs::default());
}

/// SCR-04 §2.3: object triggers set for Find mode.
#[test]
fn object_triggers_in_find_mode() {
    let mut app = shop_app();
    for (id, ev, letter) in [
        (90, event::OBJECT_ENTER, "E"),
        (91, event::OBJECT_MODIFY, "M"),
        (92, event::OBJECT_VALIDATE, "V"),
        (93, event::OBJECT_SAVE, "S"),
        (94, event::OBJECT_EXIT, "X"),
    ] {
        add_script(&mut app, id, "log", &format!("$$log & \"{letter}\""), None);
        let mut t = trigger(ev, id);
        t.modes = fmp12::triggers::mode::FIND;
        on_object(&mut app, 102, t);
    }
    let mut h = run(app);
    click_input(&mut h, 2);
    h.run_steps(2);
    assert_eq!(global(&h, "$$log"), "", "not in Browse mode");
    press(&mut h, CTRL, Key::F);
    click_input(&mut h, 2);
    h.run_steps(2);
    assert_eq!(global(&h, "$$log"), "E");
    h.event(egui::Event::Text("M".into()));
    h.run_steps(3);
    click_input(&mut h, 0);
    h.run_steps(4);
    assert_eq!(global(&h, "$$log"), "EMVSX");
}

/// SCR-12: a script hides the menu bar; its shortcuts still work, and
/// Layout mode shows it.
#[test]
fn a_hidden_menu_bar() {
    let mut app = shop_app();
    app.win.menubar = false;
    let mut h = run(app);
    assert!(h.query_by_label(tr("File")).is_none());
    press(&mut h, CTRL, Key::L);
    assert!(h.query_by_label(tr("File")).is_some());
}

/// The dialog of Show Custom Dialog opens in its first input, selected:
/// typing replaces it.
#[test]
fn a_custom_dialog_opens_in_its_input() {
    use fmp12::scripts::{Calc, DialogButton, DialogInput, Target};
    let mut app = shop_app();
    let e = app.engine.as_mut().unwrap();
    e.session
        .globals
        .insert(("$$v".into(), 1), calc::Value::text("old"));
    let lit = |s: &str| Some(Calc(fmp12::save::text_literal_tokens(s)));
    let mut ask = Step::new(id::SHOW_CUSTOM_DIALOG);
    ask.params = StepParams::ShowCustomDialog {
        title: lit("Ask"),
        message: lit("What?"),
        buttons: vec![DialogButton {
            label: lit("OK"),
            commit: true,
        }],
        inputs: [
            DialogInput {
                target: Target::Variable("$$v".into()),
                label: lit("V"),
                password: false,
            },
            Default::default(),
            Default::default(),
        ],
    };
    let mut h = run(app);
    h.state_mut().start_run(move |e, h| e.start_step(h, &ask));
    h.run_steps(3);
    h.event(egui::Event::Text("new".into()));
    h.run_steps(2);
    assert_eq!(h.state().active.as_ref().unwrap().inputs[0], "new");
}

/// Field 8.3: a repeating field's object shows as many repetitions as it
/// stores, whatever its height.
#[test]
fn the_repetitions_shown_are_the_stored_ones() {
    let mut app = shop_app();
    let (tid, size) = third_field(&mut app, |f| f.storage.repetitions = 5);
    let d = app.doc.as_mut().unwrap();
    let t = d.db.tables.iter_mut().find(|t| t.id == tid).unwrap();
    for (rep, v) in [(2, "two"), (3, "three")] {
        let r = &mut t.records[0];
        r.values.insert(engine::rep_key(size, rep), v.into());
    }
    let li = app.layout;
    let o = &mut app.doc.as_mut().unwrap().layouts[li].objects[2];
    o.repetitions = 2;
    o.bounds.bottom = o.bounds.top + 200.0;
    let h = run(app);
    let shown = painted(&h);
    assert!(shown.iter().any(|s| s == "two"), "{shown:?}");
    assert!(!shown.iter().any(|s| s == "three"), "{shown:?}");
}

/// Emptying a sorted found set leaves it unsorted (FND-05 §2.2).
#[test]
fn an_emptied_found_set_is_unsorted() {
    let mut app = shop_app();
    let o = app.occ().unwrap();
    app.sorted.insert(o, true);
    app.omit_record();
    assert!(app.found(o).is_empty());
    assert!(!app.sorted.get(&o).copied().unwrap_or(false));
    // Omit Multiple too.
    let mut h = run(shop_app());
    h.state_mut().sorted.insert(o, true);
    h.state_mut().ask_omit_multiple();
    h.run_steps(2);
    press(&mut h, M::NONE, Key::Enter);
    assert!(h.state_mut().found(o).is_empty());
    assert!(!h.state().sorted.get(&o).copied().unwrap_or(false));
}

/// A copy asked to open once saved: refused by a validation, it is neither
/// written nor opened.
#[test]
fn a_copy_not_written_is_not_opened() {
    let (p, app) = on_disk("copy");
    let to = p.with_file_name("Copy.fmp12");
    let mut h = run(app);
    retype(&mut h, 2, "nope");
    crate::launch::SAVE_AS.with(|s| *s.borrow_mut() = Some(to.clone()));
    let ctx = h.ctx.clone();
    h.state_mut().run_item(&ctx, &["File", "Save a Copy As…"]);
    h.run_steps(2);
    h.get_by_label("Automatically open file").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(3);
    assert!(h.state().alert.is_some(), "the validation's alert");
    assert!(h.state().others.is_empty() && !to.exists());
    let _ = std::fs::remove_dir_all(p.parent().unwrap());
}

/// APP-01 §2.2 and VIS-34: Preview greys the View As buttons, and keeps the
/// number of pages once counted.
#[test]
fn previews_toolbars() {
    let mut h = run(shop_app());
    press(&mut h, CTRL, Key::U);
    assert!(h.state().mode() == Mode::Preview);
    for v in ["Form View", "List View", "Table View"] {
        let n = h.get_by_label(toolbar::tx(v));
        assert!(n.accesskit_node().is_disabled(), "{v}");
    }
    assert_eq!(h.state().pages, 1);
    assert!(!painted(&h).iter().any(|s| s == "?"), "one page");
}

/// The unsaved mark is not drawn over Quick Find in a window 1060 pt wide.
#[test]
fn the_unsaved_mark_has_its_own_place() {
    let mut app = shop_app();
    app.dirty = true;
    let h = run(app);
    let mark = h.get_by_label(tr("Unsaved changes")).rect();
    assert!(mark.right() < 1060.0 - 150.0, "{mark:?}");
    assert!(mark.top() > chrome::TOOLBAR, "in the layout bar: {mark:?}");
}

/// Layout mode's View › Go to Layout lists the layouts kept out of the
/// layout menus too.
#[test]
fn layout_mode_lists_every_layout() {
    let mut app = shop_app();
    let li = app.layout;
    let d = app.doc.as_mut().unwrap();
    let other = (0..d.layouts.len()).find(|i| *i != li).unwrap();
    d.layouts[other].flags |= fmp12::layouts::setup::HIDDEN;
    let name = d.layouts[other].name.clone();
    let mut h = run(app);
    let ctx = h.ctx.clone();
    let lists = |h: &mut Harness<'_, App>| {
        let bar = h.state_mut().menu_bar_model(&ctx);
        fn any(v: &[menus::Node], s: &str) -> bool {
            v.iter().any(|n| match n {
                menus::Node::Item(i) => i.label == s,
                menus::Node::Sub { items, .. } | menus::Node::Dyn(items) => any(items, s),
                menus::Node::Sep => false,
            })
        }
        any(&bar[2].items, &name)
    };
    assert!(!lists(&mut h));
    h.state_mut().enter_layout();
    h.run_steps(2);
    assert!(lists(&mut h));
}

/// Edit › Undo names a selection cleared « Clear » (APP-04 §2.1); one
/// character deleted is typing.
#[test]
fn a_cleared_selection_is_its_own_step() {
    use fmstore::undo::Action;
    let mut h = run(shop_app());
    retype(&mut h, 2, "abcd");
    press(&mut h, M::NONE, Key::ArrowLeft);
    press(&mut h, M::NONE, Key::Delete);
    let last = |h: &Harness<'_, App>| h.state().edits.undo.next_actions().0;
    assert_eq!(last(&h), Some(Action::Typing));
    press(&mut h, CTRL, Key::A);
    press(&mut h, M::NONE, Key::Delete);
    assert_eq!(last(&h), Some(Action::Clear));
}

/// The keys held are known in Layout mode too (Get ( ActiveModifierKeys )).
#[test]
fn layout_mode_knows_the_keys_held() {
    let mut h = run(shop_app());
    press(&mut h, CTRL, Key::L);
    assert!(h.state().mode() == Mode::Layout);
    h.event(egui::Event::ModifiersChanged(M::SHIFT));
    h.run_steps(1);
    assert_eq!(h.state().seen.modifier_keys, Some(1));
}
