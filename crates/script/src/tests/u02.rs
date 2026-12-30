//! Steps that changed or erased data without a word (lot U02): each is
//! refused with its error, or changes only what it names.

use super::datafiles::{host, run, st};
use super::steps::{go, rawp, with_fields};
use super::*;
use crate::files::encode_path_list;
use crate::steps::sid;
use fmp12::schema::DataType;

const NO_DIALOG: u32 = 0x80;
const PIC: u32 = 4;
const PIC2: u32 = 5;
const DAY: u32 = 6;

fn picture(name: &str) -> Value {
    Value::Container(calc::value::Container {
        name: name.into(),
        data: name.as_bytes().to_vec(),
        ..Default::default()
    })
}

/// PEOPLE with two containers and a date, every field on the layout; the
/// first record holds `a.png` in Pic, the second `b.png` in Pic2.
fn album() -> TestHost {
    let mut h = TestHost::new(PEOPLE);
    let fields = &mut h.db.tables[0].fields;
    for (id, name, ty) in [
        (PIC, "Pic", DataType::Container),
        (PIC2, "Pic2", DataType::Container),
        (DAY, "Day", DataType::Date),
    ] {
        let mut f = fields[0].clone();
        (f.id, f.name, f.data_type) = (id, name.into(), ty);
        fields.push(f);
    }
    with_fields(&mut h);
    show(&mut h, &[PIC, PIC2, DAY]);
    for (r, f, n) in [(0, PIC, "a.png"), (1, PIC2, "b.png")] {
        let v = h.db.store_value(T, f, &picture(n));
        h.db.set_values(T, r, &[(f, v)]);
    }
    h
}

fn show(h: &mut TestHost, fields: &[u32]) {
    for &f in fields {
        h.db.layouts[0].objects.push(fmp12::layouts::LayoutObject {
            id: u64::from(f) + 10,
            kind: 1,
            field: Some((u64::from(T), u64::from(f), 1)),
            ..Default::default()
        });
    }
}

/// The file a container holds, or the field's text.
fn held(h: &TestHost, r: usize, f: u32) -> String {
    match h.db.value(T, r, f) {
        Value::Container(c) => String::from_utf8(c.data).unwrap(),
        v => v.to_text(),
    }
}

fn column(h: &TestHost, f: u32) -> Vec<String> {
    (0..h.db.tables[0].records.len())
        .map(|r| held(h, r, f))
        .collect()
}

fn one(h: &mut TestHost, s: &Step) -> u32 {
    Engine::new(vec![]).run_step(h, s).last_error
}

fn cancel(h: &mut TestHost) {
    h.answers.push_back(DialogAnswer {
        button: 2,
        inputs: Vec::new(),
    });
}

/// SCH-D6 R8: with a data source the number names another file's script.
#[test]
fn a_script_of_another_file_is_not_looked_for_here() {
    for (source, code, name) in [(vec![1, 2], 104, "Ann"), (vec![1, 0], 0, "here")] {
        let mut h = TestHost::new(PEOPLE);
        let mut call = perform(3, None);
        call.raw_params.put(&[], 0x20, source);
        let steps = vec![
            step(id::SET_ERROR_CAPTURE, StepParams::Switch(true)),
            call.clone(),
            exit("Get(LastError)"),
        ];
        let scripts = vec![
            script(1, steps),
            script(3, vec![set_field(NAME, "\"here\"")]),
        ];
        let shown = |s: &Step, fr| {
            let n = text::Names {
                db: &h.db,
                scripts: &scripts,
            };
            text::step_text_in(s, &n, fr)
        };
        for fr in [false, true] {
            assert_eq!(shown(&call, fr).contains("S3"), code == 0);
        }
        call.use_own_script();
        assert!(shown(&call, false).contains("S3"));
        let o = Engine::new(scripts).perform(&mut h, 1, None);
        assert_eq!(o.result.to_text(), code.to_string());
        assert_eq!(held(&h, 0, NAME), name);
    }
    // Install OnTimer Script too.
    let mut s = rawp(sid::INSTALL_ON_TIMER, &[], 0, 0);
    s.raw_params.put(&[], 0x20, vec![1, 2]);
    assert_eq!(one(&mut TestHost::new(PEOPLE), &s), 104);
}

/// SCR-D2 R13–R15: a formula gives the repetition when none is fixed; one
/// the field does not have is 111, and nothing is written.
#[test]
fn set_field_to_a_repetition_that_does_not_exist() {
    let set = |fixed, rep: Option<&str>| {
        let mut f = field(NAME);
        f.repetition = fixed;
        let params = StepParams::SetField {
            field: Some(f),
            value: Some(c("\"new\"")),
            repetition: rep.map(c),
        };
        step(id::SET_FIELD, params)
    };
    // (fixed, formula, error, repetition written)
    for (fixed, rep, code, at) in [
        (0, Some("2"), 0, 2),
        (0, Some("\"2.9\""), 0, 2),
        (0, Some("0"), 111, 0),
        (0, Some("\"x\""), 111, 0),
        (0, Some("4"), 111, 0),
        (0, Some("70000"), 111, 0),
        (4, None, 111, 0),
        (3, Some("2"), 0, 3),
    ] {
        let mut h = TestHost::new(PEOPLE);
        h.db.tables[0].fields[0].def.options.resize(26, 0);
        h.db.tables[0].fields[0].def.options[25] = 3;
        let was = h.db.tables[0].records[0].values.clone();
        let s = set(fixed, rep);
        assert_eq!(one(&mut h, &s), code, "{fixed} {rep:?}");
        let mut want = was;
        if at > 0 {
            want.insert(engine::rep_key(NAME, at), "new".into());
        }
        assert_eq!(h.db.tables[0].records[0].values, want, "{fixed} {rep:?}");
    }
}

/// SCR-D2 §2.6, REC-D4 R13: 406 without anything to put in the field, and
/// for serial numbers in a field that is neither text nor number.
#[test]
fn replace_field_contents_that_is_refused() {
    let replace = |f, how: Option<u8>, options| {
        let mut s = raw_step(id::REPLACE_FIELD_CONTENTS, T, f, &[], options);
        if let Some(b) = how {
            set_byte(&mut s, 1, b);
        }
        s.raw_params.kv.insert(
            (vec![131], 1),
            "1".bytes().map(|b| b ^ fmp12::XOR).collect(),
        );
        s
    };
    for (f, how) in [
        (NAME, None),
        (NAME, Some(3)),
        (PIC, Some(2)),
        (PIC2, Some(2)),
        (DAY, Some(2)),
    ] {
        let mut h = album();
        let was = column(&h, f);
        assert_eq!(one(&mut h, &replace(f, how, NO_DIALOG)), 406, "{f} {how:?}");
        assert_eq!(column(&h, f), was, "{f} {how:?}");
        assert!(h.dialogs.is_empty());
        // Its dialog opens all the same; Cancel changes nothing.
        cancel(&mut h);
        assert_eq!(
            one(&mut h, &replace(f, how, 0)),
            error::USER_CANCELED,
            "{f} {how:?}"
        );
        assert_eq!((h.dialogs.len(), column(&h, f)), (1, was));
    }
    let mut h = album();
    assert_eq!(one(&mut h, &replace(AGE, Some(2), NO_DIALOG)), 0);
    assert_eq!(column(&h, AGE), ["1", "2", "3", "4"]);
    assert_eq!(one(&mut h, &replace(NAME, Some(1), NO_DIALOG)), 0);
    assert_eq!(column(&h, NAME), ["Ann"; 4]);
}

/// SCR-D2 R1: 301 while a record of the table is being edited, here or
/// elsewhere, and nothing goes.
#[test]
fn truncate_table_waits_for_open_records() {
    let truncate = || {
        let mut s = rawp(sid::TRUNCATE_TABLE, &[], NO_DIALOG, 1);
        s.raw[6..10].copy_from_slice(&[3, 2, 0x80, (T - 128) as u8]);
        s
    };
    let mut h = TestHost::new(PEOPLE);
    let (_, o) = go(&mut h, vec![set_field(NAME, "\"x\""), truncate()]);
    assert_eq!((o.last_error, h.db.tables[0].records.len()), (301, 4));
    let mut h = TestHost::new(PEOPLE);
    h.elsewhere = Some(h.db.tables[0].records[2].id);
    assert_eq!(one(&mut h, &truncate()), 301);
    assert_eq!((h.db.tables[0].records.len(), h.win.found.len()), (4, 4));
    h.elsewhere = None;
    assert_eq!(one(&mut h, &truncate()), 0);
    assert!(h.db.tables[0].records.is_empty());
}

/// Perform Find/Replace of `find` by `new`; `op` 1 replace and find, 2
/// replace, 3 replace all.
fn find_replace(find: &str, new: &str, op: u8, options: u32) -> Step {
    let calcs = [c(&format!("\"{find}\"")), c(&format!("\"{new}\""))];
    let mut s = rawp(id::PERFORM_FIND_REPLACE, &calcs, options, 0);
    set_byte(&mut s, 0, op);
    s
}

#[test]
fn replace_all_asks_first() {
    let mut h = album();
    let was = column(&h, NAME);
    cancel(&mut h);
    let s = find_replace("n", "N", 3, 0);
    assert_eq!(one(&mut h, &s), error::USER_CANCELED);
    assert_eq!((h.dialogs.len(), column(&h, NAME)), (1, was));
    assert_eq!(one(&mut h, &s), 0);
    assert_eq!((h.dialogs.len(), held(&h, 0, NAME)), (2, "ANN".into()));
    // Only Replace All has a dialog (APP-D2 R25).
    let mut h = album();
    assert_eq!(one(&mut h, &find_replace("Bob", "x", 2, 0)), 0);
    assert!(h.dialogs.is_empty());
}

/// APP-D2: what the step may not touch stays, and says so.
#[test]
fn find_replace_changes_only_what_it_may() {
    let all = |find, new| find_replace(find, new, 3, NO_DIALOG);
    // The name of a container's file is not a text to replace.
    let mut h = album();
    let pictures = |h: &TestHost| [column(h, PIC), column(h, PIC2)].concat();
    let was = pictures(&h);
    let raw = |h: &TestHost| h.db.stored_rep(T, 0, PIC, 1).unwrap().to_string();
    let stored = raw(&h);
    // Whatever stands there for the file, even one character of it.
    for n in stored.chars().filter(|c| c.is_ascii_alphanumeric()) {
        let s = find_replace(&n.to_string(), "z", 3, NO_DIALOG);
        assert_eq!(one(&mut h, &s), 0);
        assert_eq!(raw(&h), stored);
    }
    assert_eq!(pictures(&h), was);

    // A related field: its number is another field here.
    let mut h = TestHost::new(PEOPLE);
    h.db.layouts[0].objects = vec![fmp12::layouts::LayoutObject {
        kind: 1,
        field: Some((u64::from(T) + 1, u64::from(NAME), 1)),
        ..Default::default()
    }];
    let was = column(&h, NAME);
    one(&mut h, &all("n", "N"));
    assert_eq!(column(&h, NAME), was);
    // A layout without any field.
    h.db.layouts[0].objects.clear();
    one(&mut h, &all("n", "N"));
    assert_eq!(column(&h, NAME), was);

    // « Current field » without one.
    let mut h = album();
    let mut s = all("n", "N");
    set_byte(&mut s, 3, 1);
    assert_eq!(one(&mut h, &s), 905);
    assert_eq!(column(&h, NAME), was);
    h.win.field = Some(field(NAME));
    assert_eq!(one(&mut h, &s), 0);
    assert_eq!(held(&h, 0, NAME), "ANN");
    assert_eq!(held(&h, 0, CITY), "Paris");

    // Preview and Find modes.
    for mode in [Mode::Preview, Mode::Find] {
        let mut h = album();
        h.win.mode = mode;
        assert_eq!(one(&mut h, &all("n", "N")), 3);
        assert_eq!(column(&h, NAME), was);
    }

    // A record open in another window: the others change.
    let mut h = album();
    h.elsewhere = Some(h.db.tables[0].records[0].id);
    assert_eq!(one(&mut h, &all("n", "N")), 2036);
    assert_eq!(column(&h, NAME), was);
    assert_eq!(one(&mut h, &all("Paris", "Nice")), 2036);
    assert_eq!(column(&h, CITY), ["Paris", "Oslo", "Rome", "Nice"]);
    assert_eq!(one(&mut h, &find_replace("Ann", "x", 2, 0)), 301);
    assert_eq!(column(&h, NAME), was);

    // A field that prohibits modification: the others change.
    let mut h = album();
    let def = &mut h.db.tables[0].fields[0].def;
    def.options.resize(26, 0);
    def.options[10] |= 1;
    assert!(h.db.entry_prohibited(T, NAME));
    assert_eq!(one(&mut h, &all("o", "0")), 2038);
    assert_eq!(column(&h, NAME), was);
    assert_eq!(column(&h, CITY), ["Paris", "0sl0", "R0me", "Paris"]);
    assert_eq!(one(&mut h, &find_replace("Ann", "x", 2, 0)), 201);
    assert_eq!(column(&h, NAME), was);
}

fn insert(sid: u16, f: u32) -> Step {
    let mut s = raw_step(sid, T, f, &[], 0x20);
    s.raw_params
        .kv
        .insert((vec![128], 130), encode_path_list(&["file:new.txt"]));
    s
}

/// SCR-24 §2.4: only a container of the layout takes a file.
#[test]
fn files_go_in_containers_of_the_layout() {
    for sid in [INSERT_PICTURE, INSERT_FILE, 158, 159] {
        let mut h = host(&format!("u02-insert-{sid}"));
        h.h = album();
        let dir = h.disk.folder.clone().unwrap();
        std::fs::write(dir.join("new.txt"), "new").unwrap();
        let mut e = Engine::new(vec![]);
        assert_eq!(run(&mut e, &mut h, insert(sid, NAME)), 3, "{sid}");
        assert_eq!(held(&h.h, 0, NAME), "Ann");
        h.h.db.layouts[0].objects.retain(|o| {
            let f = o.field.unwrap().1;
            f != u64::from(PIC)
        });
        assert_eq!(run(&mut e, &mut h, insert(sid, PIC)), 102, "{sid}");
        assert_eq!(held(&h.h, 0, PIC), "a.png");
        assert!(h.asked.is_empty(), "{sid}");
    }
}

/// SCR-D2 §2.4: a field without an index of its own is refused.
#[test]
fn insert_from_index_refuses_fields_without_an_index() {
    let index = |f| raw_step(sid::INSERT_FROM_INDEX, T, f, &[], 0x1000);
    let mut h = album();
    for f in [PIC, PIC2] {
        assert_eq!(one(&mut h, &index(f)), 3);
    }
    assert_eq!(
        (held(&h, 0, PIC), held(&h, 1, PIC2)),
        ("a.png".into(), "b.png".into())
    );
    let mut s = index(NAME);
    s.raw[6..20].fill(0);
    assert_eq!(one(&mut h, &s), 3);
    h.db.layouts[0].objects.clear();
    assert_eq!(one(&mut h, &index(NAME)), 102);
}

/// A container's file is not lost to a text: its name copied, pasted over
/// another, cut, or joined to a calculated result.
#[test]
fn text_steps_leave_the_file_of_a_container() {
    let mut h = album();
    let mut e = Engine::new(vec![]);
    let select = fmp12::scripts::opt::SELECT;
    let edit = |sid, f, o| raw_step(sid, T, f, &[], o);
    let mut last = |h: &mut TestHost, s: Step| e.run_step(h, &s).last_error;
    for o in [0, select] {
        assert_eq!(last(&mut h, edit(sid::CUT, PIC, o)), 3);
        assert_eq!(held(&h, 0, PIC), "a.png");
    }
    assert_eq!(last(&mut h, edit(sid::CLEAR, PIC, 0)), 0);
    assert_eq!(held(&h, 0, PIC), "a.png");
    let join = raw_step(id::INSERT_CALCULATED_RESULT, T, PIC, &[c("\"x\"")], 0);
    assert_eq!(last(&mut h, join), 3);
    assert_eq!(held(&h, 0, PIC), "a.png");
    assert_eq!(last(&mut h, edit(sid::COPY, PIC, select)), 0);
    h.win.current = 1;
    assert_eq!(last(&mut h, edit(id::PASTE, PIC2, select)), 3);
    assert_eq!(held(&h, 1, PIC2), "b.png");
    // Its name goes in a text, and Clear with the option empties it.
    assert_eq!(last(&mut h, edit(id::PASTE, NAME, select)), 0);
    assert_eq!(held(&h, 1, NAME), "a.png");
    assert_eq!(last(&mut h, edit(sid::CLEAR, PIC2, select)), 0);
    assert_eq!(held(&h, 1, PIC2), "");
}

/// « Append to existing PDF » is not done: the file there is not replaced.
#[test]
fn a_pdf_to_append_to_is_not_replaced() {
    let mut h = host("u02-pdf");
    let dir = h.disk.folder.clone().unwrap();
    let s = |o| {
        st(
            sid::SAVE_AS_PDF,
            NO_DIALOG | o,
            1,
            Some("file:a.pdf"),
            None,
            &[],
        )
    };
    let mut e = Engine::new(vec![]);
    assert_eq!(run(&mut e, &mut h, s(0x100)), 0);
    assert_eq!(h.ui.len(), 1);
    std::fs::write(dir.join("a.pdf"), "old").unwrap();
    assert_eq!(run(&mut e, &mut h, s(0x100)), 3);
    assert_eq!(h.ui.len(), 1);
    assert_eq!(run(&mut e, &mut h, s(0)), 0);
}

/// SCR-D2 R1: 9 for an account that may delete every record but has not
/// full access.
#[test]
fn truncate_table_needs_full_access() {
    use fmp12::security::{Account, Security};
    let blank = include_bytes!("../../../fmp12/assets/blank.fmp12").to_vec();
    let mut sec = Security::load(&fmp12::File::from_bytes(blank).unwrap()).unwrap();
    // [Data Entry Only].
    let id = sec.add_set(sec.sets[1].clone());
    sec.add_account(Account::new("v", "test123", id));
    let mut h = TestHost::new(PEOPLE);
    h.db.access = engine::Access {
        session: Some(sec.login("v", "test123").unwrap()),
        ..Default::default()
    };
    assert!(h.db.can(engine::Action::Delete, T, Some(0)));
    let mut s = rawp(sid::TRUNCATE_TABLE, &[], NO_DIALOG, 1);
    s.raw[6..10].copy_from_slice(&[3, 2, 0x80, (T - 128) as u8]);
    assert_eq!(one(&mut h, &s), 9);
    assert_eq!(h.db.tables[0].records.len(), 4);
}
