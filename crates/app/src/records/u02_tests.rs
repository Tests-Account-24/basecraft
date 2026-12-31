//! Find/Replace and deletions that changed or erased data without a word
//! (lot U02), in the app.

use super::*;
use crate::entry_tests::{bills, run, values};
use egui_kittest::kittest::Queryable;
use fmp12::scripts::{Script, Step, StepParams, id};

fn table(app: &App, name: &str) -> (u32, u32) {
    let db = &app.doc.as_ref().unwrap().db;
    let t = db.tables.iter().find(|t| t.name == name).unwrap();
    (t.id, t.fields[0].id)
}

fn field(app: &App, t: u32, name: &str) -> u32 {
    let db = &app.doc.as_ref().unwrap().db;
    db.table(t).unwrap().field_by_name(name).unwrap().id
}

/// Replace All of `find` by `new`, already confirmed.
fn all(app: &mut App, find: &str, new: &str, current_field: bool) {
    let mut st = FindDialog::new();
    (st.q.find, st.q.replace) = (find.into(), new.into());
    st.current_field = current_field;
    app.messages.clear();
    app.find_replace_do(&egui::Context::default(), &mut st, 3);
}

/// APP-D2 R7, R13, R14, R19.
#[test]
fn replace_all_leaves_what_it_may_not_change() {
    let mut h = run(bills(3, 1, 1));
    let (t, _) = table(h.state(), "Bills");
    // « Current field » and no field is active.
    all(h.state_mut(), "B", "X", true);
    assert_eq!(values(&h, "Bills", "Nom"), ["B1", "B2", "B3"]);
    assert_eq!(h.state().messages.len(), 1);
    // A record open in another window.
    let front = h.state().win.id;
    assert!(h.state_mut().park_new(front + 1, t, 1));
    all(h.state_mut(), "B", "X", false);
    assert_eq!(values(&h, "Bills", "Nom"), ["X1", "B2", "X3"]);
    let said = h.state().messages[0].1.clone();
    assert!(said.contains("1 records were skipped"), "{said}");
    // Replace alone.
    let app = h.state_mut();
    let nom = field(app, t, "Nom");
    let mut st = FindDialog::new();
    (st.q.find, st.q.replace) = ("B".into(), "X".into());
    st.last = Some(Hit {
        pos: 1,
        field: nom,
        range: 0..1,
    });
    let o = app.occ().unwrap();
    let r = app.found(o)[1];
    let r = app.doc.as_ref().unwrap().db.table(t).unwrap().records[r].id;
    app.current.insert(o, 1);
    st.last_at = Some((o, r, app.m8.focus));
    app.find_replace_do(&egui::Context::default(), &mut st, 2);
    assert_eq!(values(&h, "Bills", "Nom"), ["X1", "B2", "X3"]);
    // A field that prohibits modification.
    let app = h.state_mut();
    app.leaving = Default::default();
    let tables = &mut app.doc.as_mut().unwrap().db.tables;
    let f = tables.iter_mut().find(|x| x.id == t).unwrap();
    let f = f.fields.iter_mut().find(|f| f.id == nom).unwrap();
    f.def.options[10] |= 1;
    all(app, "3", "9", false);
    assert_eq!(values(&h, "Bills", "Nom"), ["X1", "B2", "X3"]);
    assert_eq!(values(&h, "Bills", "Ville"), ["V9", "V2", "V1"]);
    let said = &h.state().messages[0].1;
    assert!(said.contains("1 fields were skipped"), "{said}");
}

/// A field of another occurrence of the layout's table is a related one:
/// its number is not taken for the record's own.
#[test]
fn replace_all_keeps_to_the_records_own_fields() {
    let mut app = bills(1, 0, 1);
    let d = app.doc.as_mut().unwrap();
    let mut o = d.db.occurrences[0].clone();
    (o.id, o.name) = (o.id + 50, "Bills 2".into());
    let l = &mut d.layouts[app.layout];
    for x in &mut l.objects {
        x.field = x.field.map(|(_, f, r)| (0x104000 | u64::from(o.id), f, r));
    }
    d.db.occurrences.push(o);
    let mut h = run(app);
    all(h.state_mut(), "B", "X", false);
    assert_eq!(values(&h, "Bills", "Nom"), ["B1"]);
}

/// The step « With dialog: On » asks; Cancel changes nothing.
#[test]
fn the_step_asks_before_it_replaces_all() {
    let mut app = bills(2, 0, 1);
    // The scripts read the engine's copy of the layouts.
    let d = app.doc.as_mut().unwrap();
    d.db.layouts.clone_from(&d.layouts);
    let mut h = run(app);
    let names = |a: &str| {
        let d = h.state().doc.as_ref().unwrap();
        let names = script::text::Names {
            db: &d.db,
            scripts: &[],
        };
        names.compile(&format!("\"{a}\"")).unwrap()
    };
    let mut after = Step::new(id::SET_VARIABLE);
    after.params = StepParams::SetVariable {
        name: "$$after".into(),
        value: Some({
            let d = h.state().doc.as_ref().unwrap();
            let names = script::text::Names {
                db: &d.db,
                scripts: &[],
            };
            names.compile("Get ( LastError )").unwrap()
        }),
        repetition: None,
    };
    let mut s = Step::new(id::PERFORM_FIND_REPLACE);
    s.params = StepParams::Other;
    s.raw_params.set_calc(0, Some(&names("B")));
    s.raw_params.set_calc(1, Some(&names("X")));
    s.raw_params.put(&[128], 3, vec![0, 0, 0, 3]);
    s.options &= !0x80;
    for (button, code, want) in [("Cancel", "1", ["B1", "B2"]), ("OK", "0", ["X1", "X2"])] {
        let app = h.state_mut();
        let e = app.engine.as_mut().unwrap();
        e.scripts.retain(|s| s.id != 970);
        e.scripts.push(Script {
            id: 970,
            name: "Asks".into(),
            options: 0,
            steps: vec![s.clone(), after.clone()],
        });
        app.pending_script = Some(970);
        h.run_steps(3);
        assert_eq!(values(&h, "Bills", "Nom"), ["B1", "B2"]);
        h.get_by_label(button).click();
        h.run_steps(3);
        let error = crate::ui_tests::global(&h, "$$after");
        assert_eq!(error.as_deref(), Some(code), "{button}");
        assert_eq!(values(&h, "Bills", "Nom"), want);
    }
}

/// DEL-D1 R7: a relationship without a match criterion that deletes: 103,
/// nothing goes, and the message says why.
#[test]
fn a_cascade_without_a_criterion_deletes_nothing() {
    let mut app = bills(2, 2, 1);
    let r = &mut app.doc.as_mut().unwrap().db.relationships[0];
    *r.raw.last_mut().unwrap() |= fmp12::graph::RIGHT_DELETE;
    r.predicates.clear();
    let mut h = run(app);
    let (t, _) = table(h.state(), "Bills");
    assert!(h.state_mut().remove_records(t, &[0]).is_none());
    assert_eq!(values(&h, "Bills", "Nom"), ["B1", "B2"]);
    assert_eq!(values(&h, "Lines", "Item"), ["L1", "L2"]);
    let m = &h.state().messages;
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].1, crate::external_ui::no_criterion());
}

/// Import Records with a folder: the step opens the field mapping of the
/// folder it stores, or the folder dialog.
#[test]
fn the_step_imports_a_folder() {
    let mut h = run(bills(1, 0, 1));
    let dir = std::env::temp_dir().join(format!("basecraft-step-folder-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "hello").unwrap();
    let mut s = Step::new(35);
    s.arg = script::io::FOLDER;
    s.options &= !0x80;
    let bare = s.clone();
    let folder = dir.display().to_string().replace('\\', "/");
    let path = format!("file:/{}/", folder.trim_start_matches('/'));
    let list = script::files::encode_path_list(&[path.as_str()]);
    s.raw_params.put(&[128], 130, list);
    s.raw_params
        .put(&[], 134, b"BTCH\x00\x01\x00\x00\x00".to_vec());
    for (step, stored) in [(s, true), (bare, false)] {
        let app = h.state_mut();
        let e = app.engine.as_mut().unwrap();
        e.scripts.retain(|s| s.id != 970);
        e.scripts.push(Script {
            id: 970,
            name: "Folder".into(),
            options: 0,
            steps: vec![step],
        });
        app.pending_script = Some(970);
        h.run_steps(3);
        let m = &mut h.state_mut().m8;
        assert_eq!(m.folder.take().is_some(), !stored);
        let rows = m.import.take().map(|i| i.rows[1][0].clone());
        assert_eq!(rows.as_deref(), stored.then_some("hello"));
    }
    std::fs::remove_dir_all(&dir).ok();
}
