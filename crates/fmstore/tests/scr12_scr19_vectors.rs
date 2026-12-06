//! SCR-12 v1.1 §2.1–§2.7, §3 (E01–E09) and annex A through
//! [`fmstore::editing`] and [`fmstore::runtime`], on a synthetic `ed`-like
//! file: table `fnd` with a text field `t`; record 2 holds `Jean Dupont`,
//! record 3 `Paul`.
//!
//! §2.7: each step record and the Perform Find/Replace parts, byte for
//! byte, then read back from the file. Annex A: one script with error
//! capture on runs the 22 logged groups of steps in the spec's order, each
//! followed by a log line `fnd::t|start,size|ActiveFieldName|LastError`
//! (§3's E01–E09 are among them). Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::editing::{
    self, CHECK_FOUND_SET, CHECK_RECORD, CORRECT_WORD, DEFAULT_DICTIONARY, Direction,
    EDIT_USER_DICTIONARY, FindReplace, FindReplaceOp, MemClipboard, SELECT_DICTIONARIES,
    SPELLING_OPTIONS, UndoAction, check_selection, clear, copy, cut, dictionary, find_replace_of,
    paste, pastes_link, pastes_without_style, perform_find_replace, select_all, selects_all,
    set_dictionary, set_selection, spelling_step, undo_action, undo_redo,
};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::occurrences::read_occurrences;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, FieldRef, GoTo, ScriptDef, Step, commit_records, create_script, encode_step, go_to_field,
    go_to_record, read_scripts, set_error_capture, set_variable,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn lay() -> Layout {
    Layout::default()
}

fn c(src: &str) -> scripts::Calc {
    scripts::Calc {
        source: src.as_bytes().to_vec(),
        exec: src.as_bytes().to_vec(),
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        v => v.to_text(fmlocale::fr_fr()),
    }
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

/// Bytes 18–27 as `rrrr cccc pppppppp ffff`.
fn tail(s: &Step) -> String {
    let r = ok(encode_step(s));
    format!(
        "{} {} {} {}",
        x(&r[18..20]),
        x(&r[20..22]),
        x(&r[22..26]),
        x(&r[26..28])
    )
}

/// A step's parts `0000`–`0005` key `03`, as hex.
fn k03(s: &Step) -> Vec<String> {
    s.parts
        .values()
        .map(|p| x(p.k03.as_deref().unwrap_or_default()))
        .collect()
}

/// The `ed`-like file and its field `t`.
fn ed() -> (Vec<u8>, FieldRef) {
    let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
    ok(create_table(&mut f, "fnd", WHO, lay()));
    let occ = ok(read_occurrences(&f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"));
    let (fid, _) = ok(create_field(
        &mut f,
        T,
        "t",
        &NewField::standard(DataType::Text),
        WHO,
        lay(),
    ));
    let info = ok(FieldInfo::from_catalog(&f, T));
    for t in ["", "Jean Dupont", "Paul"] {
        let mut r = Record::default();
        if !t.is_empty() {
            r.fields
                .entry(ok(u16::try_from(fid)))
                .or_default()
                .insert(1, t.into());
        }
        ok(create_record(&mut f, T, &r, &info, lay()));
    }
    (
        f,
        FieldRef {
            occurrence: occ,
            field: fid,
        },
    )
}

/// The test evaluator: `LOG label` appends the log line to `$$L`; any
/// other source is its text, quotes trimmed.
struct Eval {
    fid: u16,
}

impl Calc for Eval {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let src = String::from_utf8_lossy(&f.source).into_owned();
        let Some(label) = src.strip_prefix("LOG ") else {
            return Ok(Value::Text(src.trim_matches('"').to_string()));
        };
        let t = rt
            .window()
            .record
            .record(&rt.file)
            .ok()
            .and_then(|r| r.fields.get(&self.fid)?.get(&1).cloned())
            .unwrap_or_default();
        let l = text(&rt.variable("$$L", 1));
        let n = |v: Option<u32>| v.map_or_else(String::new, |n| n.to_string());
        Ok(Value::Text(format!(
            "{l}{label}={t}|{},{}|{}|{};",
            n(rt.active_selection_start()),
            n(rt.active_selection_size()),
            rt.active_field_name(),
            rt.last_error(),
        )))
    }
    fn text(&self, v: &Value) -> String {
        text(v)
    }
    fn truth(&self, v: &Value) -> bool {
        let s = text(v);
        !s.is_empty() && s != "0"
    }
}

fn lg(label: &str) -> Step {
    set_variable("$$L", c(&format!("LOG {label}")), c("1"))
}

fn go(n: u32) -> Step {
    go_to_record(GoTo::ByCalc(c(&n.to_string())))
}

fn sel(a: &str, b: &str) -> Step {
    set_selection(None, Some(c(a)), Some(c(b)))
}

fn script(f: &mut Vec<u8>, name: &str, steps: Vec<Step>) -> u32 {
    let def = ScriptDef {
        name: name.into(),
        in_menu: true,
        full_access: false,
        steps,
    };
    ok(create_script(f, &def, None, WHO, lay()))
}

#[test]
fn scr12_scr19_vectors() {
    let mut s = Tally::default();
    let (mut f, t) = ed();

    // ---- §2.1: codes ----
    let codes = [
        ("Undo/Redo", editing::UNDO_REDO, 45),
        ("Cut", editing::CUT, 46),
        ("Copy", editing::COPY, 47),
        ("Paste", editing::PASTE, 48),
        ("Clear", editing::CLEAR, 49),
        ("Select All", editing::SELECT_ALL_STEP, 50),
        ("Set Selection", editing::SET_SELECTION, 130),
        ("Perform Find/Replace", editing::PERFORM_FIND_REPLACE, 128),
        ("Check Selection", editing::CHECK_SELECTION, 18),
        ("Check Record", CHECK_RECORD, 19),
        ("Check Found Set", CHECK_FOUND_SET, 20),
        ("Correct Word", CORRECT_WORD, 106),
        ("Spelling Options", SPELLING_OPTIONS, 107),
        ("Select Dictionaries", SELECT_DICTIONARIES, 108),
        ("Edit User Dictionary", EDIT_USER_DICTIONARY, 109),
        ("Set Dictionary", editing::SET_DICTIONARY, 209),
    ];
    for (name, got, want) in codes {
        s.check(&format!("§2.1 code {name}"), got == want, || {
            got.to_string()
        });
    }

    // ---- §2.7: the step records ----
    let fr = FindReplace {
        dialog: true,
        op: FindReplaceOp::ReplaceAll,
        direction: Direction::Backward,
        match_case: true,
        whole_words: false,
        current_field: true,
        current_record: false,
    };
    let mut inserted = copy(None, true);
    inserted.flags |= 0x0002;
    let built: Vec<(&str, Step, &str)> = vec![
        (
            "Undo",
            undo_redo(UndoAction::Undo),
            "0000 002D 00010000 0002",
        ),
        (
            "Redo",
            undo_redo(UndoAction::Redo),
            "0000 002D 00020000 0002",
        ),
        (
            "Undo/Redo toggle",
            undo_redo(UndoAction::Toggle),
            "0000 002D 00030000 0002",
        ),
        ("Cut, select", cut(None, true), "0000 002E 00000000 1000"),
        (
            "Copy, field",
            copy(Some(t), false),
            "0001 002F 00000000 0001",
        ),
        (
            "Paste, select, without style",
            paste(None, true, true, false),
            "0000 0030 00000000 1200",
        ),
        (
            "Paste, link",
            paste(None, false, false, true),
            "0000 0030 00000004 0000",
        ),
        ("Clear", clear(None, false), "0000 0031 00000000 0000"),
        ("Select All", select_all(), "0000 0032 00000000 0000"),
        (
            "Set Selection",
            set_selection(Some(t), Some(c("2")), Some(c("4"))),
            "0001 0082 00000000 4001",
        ),
        (
            "Find/Replace, no dialog, find next, forward",
            perform_find_replace(&FindReplace::default()),
            "0000 0080 00000000 0080",
        ),
        (
            "Find/Replace, dialog",
            perform_find_replace(&fr),
            "0000 0080 00000000 0000",
        ),
        (
            "Check Selection, select",
            check_selection(None, true),
            "0000 0012 00010000 1000",
        ),
        (
            "Check Record",
            spelling_step(CHECK_RECORD),
            "0000 0013 00000000 0000",
        ),
        (
            "Set Dictionary US",
            set_dictionary("US English"),
            "0000 00D1 000B0000 0002",
        ),
        (
            "Set Dictionary UK",
            set_dictionary("UK English"),
            "0000 00D1 000D0000 0002",
        ),
        (
            "Set Dictionary unknown → UK",
            set_dictionary("Français"),
            "0000 00D1 000D0000 0002",
        ),
        (
            "Copy inserted (flag 0002)",
            inserted,
            "0000 002F 00000000 1002",
        ),
    ];
    for (name, st, want) in &built {
        let got = tail(st);
        s.check(&format!("§2.7 record {name}"), got == *want, || got);
    }
    let fr_default = &built[10].1;
    s.check(
        "§2.7 Find/Replace parts 0000–0005 = 0 (example)",
        k03(fr_default) == ["00000000", "00000000", "00000000", "00000000", "00", "00"],
        || format!("{:?}", k03(fr_default)),
    );
    s.check(
        "§2.7 Find/Replace parts: replace all, backward, all records, current field, case",
        k03(&built[11].1) == ["00000003", "00000001", "00000000", "00000001", "01", "00"],
        || format!("{:?}", k03(&built[11].1)),
    );
    let mut fr2 = FindReplace {
        op: FindReplaceOp::ReplaceAndFind,
        direction: Direction::All,
        current_record: true,
        whole_words: true,
        ..FindReplace::default()
    };
    s.check(
        "§2.7 Find/Replace parts: replace & find, all, current record, whole words",
        k03(&perform_find_replace(&fr2))
            == ["00000001", "00000002", "00000001", "00000000", "00", "01"],
        || format!("{:?}", k03(&perform_find_replace(&fr2))),
    );
    fr2.op = FindReplaceOp::Replace;
    s.check(
        "§2.7 Find/Replace operation 2 = replace",
        k03(&perform_find_replace(&fr2))[0] == "00000002",
        String::new,
    );

    // ---- §2.7: read back from the file ----
    let steps: Vec<Step> = built.iter().map(|b| b.1.clone()).collect();
    let id = script(&mut f, "opts", steps.clone());
    let back = ok(read_scripts(&f))
        .remove(&id)
        .map(|e| e.steps)
        .unwrap_or_default();
    s.check("§2.7 read back", back.len() == steps.len(), || {
        back.len().to_string()
    });
    if back.len() == steps.len() {
        let tails_kept = back.iter().zip(&steps).all(|(a, b)| tail(a) == tail(b));
        s.check(
            "§2.7 records round-trip (flag 0002 kept)",
            tails_kept,
            || format!("{back:?}"),
        );
        s.check(
            "§2.7 options",
            undo_action(&back[0]) == UndoAction::Undo
                && undo_action(&back[1]) == UndoAction::Redo
                && undo_action(&back[2]) == UndoAction::Toggle
                && selects_all(&back[3])
                && !selects_all(&back[4])
                && back[4].reference == Some(scripts::ObjRef::Field(t))
                && pastes_without_style(&back[5])
                && !pastes_link(&back[5])
                && selects_all(&back[5])
                && pastes_link(&back[6])
                && !pastes_without_style(&back[6])
                && !selects_all(&back[6])
                && back[9].reference == Some(scripts::ObjRef::Field(t))
                && back[9].parts.get(&0).and_then(|p| p.calc.clone()) == Some(c("2"))
                && back[9].parts.get(&1).and_then(|p| p.calc.clone()) == Some(c("4"))
                && find_replace_of(&back[10]) == FindReplace::default()
                && find_replace_of(&back[11]) == fr
                && selects_all(&back[12])
                && dictionary(&back[14]) == "US English"
                && dictionary(&back[15]) == "UK English"
                && dictionary(&back[16]) == "UK English"
                && dictionary(&spelling_step(editing::SET_DICTIONARY)) == DEFAULT_DICTIONARY,
            || format!("{back:?}"),
        );
        s.check(
            "§2.7 flag 0002 ignored on read",
            selects_all(&back[17]) && back[17].reference.is_none(),
            String::new,
        );
    }

    // ---- Annex A: the full log (§3 E01–E09 among it) ----
    let gf = || go_to_field(Some((t, 1)), false, None);
    let plan: Vec<(Vec<Step>, &str, &str)> = vec![
        (vec![go(2), gf(), sel("2", "4")], "A", "Jean Dupont|2,3|t|0"),
        (vec![copy(None, false)], "B", "Jean Dupont|2,3|t|0"),
        (
            vec![go(3), gf(), paste(None, true, true, false)],
            "C",
            "ean|4,0|t|0",
        ),
        (vec![go(2), gf()], "C2", "Jean Dupont|12,0|t|0"),
        (
            vec![sel("1", "4"), cut(None, false)],
            "D",
            " Dupont|1,0|t|0",
        ),
        (
            vec![undo_redo(UndoAction::Undo)],
            "E",
            "Jean Dupont|1,4|t|0",
        ),
        (vec![undo_redo(UndoAction::Redo)], "F", " Dupont|1,0|t|0"),
        (vec![select_all()], "G", " Dupont|1,7|t|0"),
        (vec![clear(None, false)], "H", "|1,0|t|0"),
        (vec![undo_redo(UndoAction::Undo)], "I", " Dupont|1,7|t|0"),
        (vec![sel("5", "4")], "J", " Dupont|5,0|t|0"),
        (vec![sel("0", "100")], "K", " Dupont|8,0|t|0"),
        (vec![sel("", "")], "K2", " Dupont|1,0|t|0"),
        (vec![go(3), gf()], "L0", "ean|4,0|t|0"),
        (
            vec![paste(None, false, true, false)],
            "L",
            "eanJean|8,0|t|0",
        ),
        (vec![clear(None, true)], "M", "|1,0|t|0"),
        (vec![commit_records(false)], "N0", "|,||0"),
        (vec![copy(None, false)], "N", "|,||3"),
        (vec![paste(None, true, true, false)], "O", "|,||3"),
        (vec![clear(None, true)], "P", "|,||3"),
        (vec![select_all()], "Q", "|,||3"),
        (vec![undo_redo(UndoAction::Undo)], "R", "|,||0"),
    ];
    s.check("annex A: 22 log entries", plan.len() == 22, || {
        plan.len().to_string()
    });
    let mut steps = vec![set_error_capture(true)];
    let mut want = String::new();
    for (group, label, line) in plan {
        steps.extend(group);
        steps.push(lg(label));
        want.push_str(&format!("{label}={line};"));
    }
    let n_steps = steps.len();
    let id = script(&mut f, "ed", steps);

    // Field option, toggle (🔸), spelling and Find/Replace events, after.
    let ev_steps = vec![
        go(2),
        copy(Some(t), true),
        lg("field option"),
        sel("1", "4"),
        cut(None, false),
        undo_redo(UndoAction::Toggle),
        lg("toggle undoes"),
        undo_redo(UndoAction::Toggle),
        lg("toggle redoes"),
        undo_redo(UndoAction::Toggle),
        lg("toggle undoes again"),
        check_selection(None, true),
        perform_find_replace(&fr),
        set_dictionary("UK English"),
        spelling_step(CORRECT_WORD),
    ];
    let ev_id = script(&mut f, "ev", ev_steps);
    let mut rt = ok(Runtime::new(f, lay(), T));
    rt.clipboard = Box::new(MemClipboard::default());
    let mut ev = Eval {
        fid: ok(u16::try_from(t.field)),
    };
    rt.set_variable("$$L", 1, Value::empty());
    ok(rt.run(id, Value::empty(), &mut ev));
    let got = text(&rt.variable("$$L", 1));
    let (g, w): (Vec<&str>, Vec<&str>) = (got.split(';').collect(), want.split(';').collect());
    for (i, line) in w.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
        let label = line.split('=').next().unwrap_or_default();
        let have = g.get(i).copied().unwrap_or_default();
        s.check(&format!("annex A {label}"), have == *line, || have.into());
    }
    s.check(
        "annex A: system clipboard after the run",
        rt.clipboard.text().as_deref() == Some("Jean"),
        || format!("{:?}", rt.clipboard.text()),
    );
    println!("script: {n_steps} steps");

    rt.set_variable("$$L", 1, Value::empty());
    ok(rt.run(ev_id, Value::empty(), &mut ev));
    let got = text(&rt.variable("$$L", 1));
    s.check(
        "copy [select; t], toggle",
        got == "field option= Dupont|1,7|t|0;\
                toggle undoes= Dupont|1,4|t|0;\
                toggle redoes=ont|1,0|t|0;\
                toggle undoes again= Dupont|1,4|t|0;"
            && rt.clipboard.text().as_deref() == Some(" Dup"),
        || got.clone(),
    );
    let want = [
        "Check Selection",
        "Perform Find/Replace",
        "Set Dictionary: UK English",
        "Correct Word",
    ];
    s.check("events", rt.events == want, || format!("{:?}", rt.events));
    s.check("events error 0", rt.last_error() == 0, || {
        rt.last_error().to_string()
    });

    s.report("SCR-12/SCR-19");
}

/// (label, steps, log, clipboard after, open state)
type Case<'a> = (&'a str, Vec<Step>, &'a str, Option<&'a str>, u8);

const TABBED: &str = "\t\t\t\t\tJean Dupont";

/// SCR-12 v1.2 F01–F08 (§2.5, §2.5.1) and SCR-13 v1.1 §2.3: Copy with no
/// field, a named field that is not active, and where Insert Text writes.
#[test]
fn v12_named_fields_and_no_field() {
    let (mut f, t) = ed();
    let gf = || go_to_field(Some((t, 1)), false, None);
    let ins = |select: bool| {
        let mut s = scripts::insert_text(t, "XX");
        if !select {
            s.flags &= !scripts::SELECT_ALL;
        }
        s
    };
    let cases: Vec<Case> = vec![
        // (label, steps, log, clipboard after, open state)
        // The table's five default fields come before `t` (🔸 the order).
        (
            "F01",
            vec![copy(None, true)],
            "Jean Dupont|,||0",
            Some(TABBED),
            0,
        ),
        (
            "F02",
            vec![copy(None, false)],
            "Jean Dupont|,||3",
            Some(TABBED),
            0,
        ),
        (
            "F03",
            vec![copy(Some(t), false)],
            "Jean Dupont|12,0|t|0",
            Some(""),
            0,
        ),
        (
            "F03 paste",
            vec![paste(None, false, true, false)],
            "Jean Dupont|12,0|t|3",
            Some(""),
            0,
        ),
        (
            "F04",
            vec![cut(Some(t), false)],
            "Jean Dupont|12,0|t|0",
            Some(""),
            0,
        ),
        (
            "F05",
            vec![clear(Some(t), false)],
            "Jean Dupont|12,0|t|0",
            Some(""),
            2,
        ),
        (
            "F08",
            vec![gf(), sel("1", "4"), copy(Some(t), false)],
            "Jean Dupont|1,4|t|0",
            Some("Jean"),
            0,
        ),
        (
            "F06",
            vec![paste(Some(t), false, true, false)],
            "Jean DupontJean|16,0|t|0",
            Some("Jean"),
            2,
        ),
        (
            "V insert at end",
            vec![ins(false)],
            "Jean DupontXX|14,0|t|0",
            Some("Jean"),
            2,
        ),
        (
            "V insert at point",
            vec![gf(), sel("6", ""), ins(false)],
            "Jean XXDupont|8,0|t|0",
            Some("Jean"),
            2,
        ),
        (
            "V insert on selection",
            vec![gf(), sel("1", "4"), ins(false)],
            "XX Dupont|3,0|t|0",
            Some("Jean"),
            2,
        ),
        (
            "V insert all",
            vec![gf(), ins(true)],
            "XX|3,0|t|0",
            Some("Jean"),
            2,
        ),
    ];
    let mut ids = vec![];
    for (label, steps, ..) in &cases {
        let mut all = vec![
            set_error_capture(true),
            scripts::revert_record(false),
            go(2),
            commit_records(false),
        ];
        if *label == "F03 paste" {
            all.clear();
            all.push(set_error_capture(true));
        }
        all.extend(steps.iter().cloned());
        all.push(lg("x"));
        ids.push(script(&mut f, label, all));
    }
    let mut rt = ok(Runtime::new(f, lay(), T));
    rt.clipboard = Box::new(MemClipboard::default());
    let mut ev = Eval {
        fid: ok(u16::try_from(t.field)),
    };
    for ((label, _, log, clip, open), id) in cases.iter().zip(ids) {
        rt.set_variable("$$L", 1, Value::empty());
        ok(rt.run(id, Value::empty(), &mut ev));
        let got = text(&rt.variable("$$L", 1));
        let state = rt.window().record.open_state();
        assert_eq!(
            (got.as_str(), rt.clipboard.text().as_deref(), state),
            (format!("x={log};").as_str(), *clip, *open),
            "{label}"
        );
    }
}

/// (label, layout, steps, error, active field/repetition, open state)
type LayoutCase<'a> = (&'a str, u32, Vec<Step>, u16, &'a str, u8);

/// SCR-11 v1.3 N22, SCR-13 v1.2 V13 and SCR-12 v1.3 F10, F11 on layouts:
/// `PP` shows `t` and `rp` (3 repetitions) one repetition each, not
/// `f001`; `CP` holds `n`, `t`, `d`, placed top to bottom `t`, `d`, `n`.
#[test]
fn v13_layout_cases() {
    use fmstore::layouts::{
        Bounds, NewKind, Place, Value as LValue, add_object, create_layout, field_record,
        set_object_name,
    };
    let (mut f, t) = ed();
    let field = |f: &mut Vec<u8>, name: &str, reps: u16| {
        let def = NewField {
            repetitions: reps,
            ..NewField::standard(DataType::Text)
        };
        FieldRef {
            occurrence: t.occurrence,
            field: ok(create_field(f, T, name, &def, WHO, lay())).0,
        }
    };
    let rp = field(&mut f, "rp", 3);
    let f001 = field(&mut f, "f001", 1);
    let n = field(&mut f, "n", 1);
    let d = field(&mut f, "d", 1);
    let b = |top: f64| Bounds {
        top,
        left: 10.0,
        bottom: top + 22.0,
        right: 200.0,
    };
    let layout = |f: &mut Vec<u8>, name: &str, objs: &[(f64, FieldRef)]| {
        let kind = NewKind::Form;
        let l = ok(create_layout(
            f,
            name,
            t.occurrence,
            kind,
            true,
            None,
            WHO,
            lay(),
        ));
        let mut ids = vec![];
        for &(top, fr) in objs {
            let o = field_record(b(top), fr, 0, None);
            ids.push(ok(add_object(f, l, o, Place::Auto, WHO, lay())));
        }
        (l, ids)
    };
    let (pp, ids) = layout(&mut f, "PP", &[(130.0, t), (160.0, rp)]);
    ok(set_object_name(
        &mut f,
        pp,
        ids[1],
        Some("orp1"),
        WHO,
        lay(),
    ));
    let (cp, _) = layout(&mut f, "CP", &[(90.0, n), (10.0, t), (50.0, d)]);
    // v1.4: `G3` shows `t` at the top and the bottom, and `rp` only
    // through `rpB`, which shows its repetition 2 (8.2.3 = 2).
    let (g3, _) = layout(&mut f, "G3", &[(10.0, t), (300.0, t)]);
    let mut o = field_record(b(100.0), rp, 0, None);
    let mut f8 = ok(o.block(8).ok_or("8"));
    let mut rf = ok(f8.block(2).ok_or("8.2"));
    rf.set(3, LValue::Int(2));
    f8.set(2, LValue::Bytes(rf.encode()));
    o.set(8, LValue::Bytes(f8.encode()));
    let rp_b = ok(add_object(&mut f, g3, o, Place::Auto, WHO, lay()));
    ok(set_object_name(&mut f, g3, rp_b, Some("rpB"), WHO, lay()));
    let start = |l: u32| {
        vec![
            set_error_capture(true),
            scripts::go_to_layout(l),
            go(2),
            scripts::revert_record(false),
            commit_records(false),
        ]
    };
    let gtf = |fr: FieldRef, rep: u16| go_to_field(Some((fr, rep)), false, None);
    let gto = |rep: &str| scripts::go_to_object(c("\"orp1\""), Some(c(rep)));
    let ins_calc = scripts::insert_calculated_result(f001, c("\"YY\""));
    let rpb = |rep: Option<&str>| scripts::go_to_object(c("\"rpB\""), rep.map(c));
    let other = |code: u16, fr: FieldRef| Step {
        code,
        parts: Default::default(),
        ..scripts::insert_current_date(fr)
    };
    let (url, device, last) = (
        scripts::INSERT_FROM_URL,
        scripts::INSERT_FROM_DEVICE,
        scripts::INSERT_FROM_LAST_VISITED,
    );
    let cases: Vec<LayoutCase> = vec![
        // SCR-11 v1.4 N23, N24.
        ("N23 rp", g3, vec![gtf(rp, 0)], 102, "/0", 0),
        ("N23 rp[2]", g3, vec![gtf(rp, 2)], 0, "rp/2", 0),
        ("N23 rp[1]", g3, vec![gtf(rp, 1)], 102, "/0", 0),
        ("N23 rpB", g3, vec![rpb(None)], 0, "rp/2", 0),
        ("N23 rpB 1", g3, vec![rpb(Some("1"))], 102, "/0", 0),
        ("N23 rpB 2", g3, vec![rpb(Some("2"))], 0, "rp/2", 0),
        ("N24", pp, vec![gtf(t, 1), gto("2")], 102, "/0", 0),
        // SCR-13 v1.3 V14.
        ("V14 url", pp, vec![other(url, f001)], 102, "/0", 0),
        ("V14 last", pp, vec![other(last, f001)], 102, "/0", 0),
        ("V14 device", pp, vec![other(device, f001)], 3, "/0", 0),
        ("V14 device [t]", pp, vec![other(device, t)], 3, "/0", 0),
        ("N22 t[2]", pp, vec![gtf(t, 2)], 102, "/0", 0),
        ("N22 rp[1]", pp, vec![gtf(rp, 1)], 0, "rp/1", 0),
        ("N22 rp[2]", pp, vec![gtf(rp, 1), gtf(rp, 2)], 102, "/0", 0),
        ("N22 rp[3]", pp, vec![gtf(rp, 3)], 102, "/0", 0),
        ("N22 rp[4]", pp, vec![gtf(rp, 4)], 102, "/0", 0),
        ("N22 gto 2", pp, vec![gto("2")], 102, "/0", 0),
        ("N22 gto 3", pp, vec![gto("3")], 102, "/0", 0),
        (
            "V13 insert text",
            pp,
            vec![scripts::insert_text(f001, "ZZ")],
            102,
            "/0",
            0,
        ),
        ("V13 insert calc", pp, vec![ins_calc], 102, "/0", 0),
        ("F11", pp, vec![gtf(t, 1), clear(None, false)], 0, "t/1", 2),
        (
            "F11 [t]",
            pp,
            vec![gtf(t, 1), clear(Some(t), false)],
            0,
            "t/1",
            2,
        ),
    ];
    let mut ids = vec![];
    for (label, l, steps, ..) in &cases {
        let mut all = start(*l);
        all.extend(steps.iter().cloned());
        ids.push(script(&mut f, label, all));
    }
    let mut all = start(cp);
    all.extend([
        scripts::set_field(n, c("\"77\"")),
        scripts::set_field(d, c("\"04/03/2021\"")),
        scripts::set_field(t, c("\"TT\"")),
        copy(None, true),
    ]);
    let copy_id = script(&mut f, "F10", all);
    let mut all = start(g3);
    all.extend([
        scripts::set_field(t, c("\"TT\"")),
        Step {
            repetition: 2,
            ..scripts::set_field(rp, c("\"R2\""))
        },
        copy(None, true),
    ]);
    let copy_g3 = script(&mut f, "F11 v1.4", all);
    let mut rt = ok(Runtime::new(f, lay(), T));
    rt.clipboard = Box::new(MemClipboard::default());
    let mut ev = Eval {
        fid: ok(u16::try_from(t.field)),
    };
    let f001_id = ok(u16::try_from(f001.field));
    for ((label, _, _, err, af, open), id) in cases.iter().zip(ids) {
        ok(rt.run(id, Value::empty(), &mut ev));
        let got = (
            rt.last_error(),
            format!(
                "{}/{}",
                rt.active_field_name(),
                rt.active_repetition_number()
            ),
            rt.window().record.open_state(),
        );
        assert_eq!(got, (*err, af.to_string(), *open), "{label}");
        // V13: nothing written to `f001`.
        let rec = ok(rt.window().record.record(&rt.file));
        assert!(!rec.fields.contains_key(&f001_id), "{label}");
    }
    ok(rt.run(copy_id, Value::empty(), &mut ev));
    assert_eq!(rt.last_error(), 0);
    assert_eq!(rt.clipboard.text().as_deref(), Some("TT\t04/03/2021\t77"));
    // SCR-12 v1.4 F11: one value per field object, `rpB` its repetition.
    ok(rt.run(copy_g3, Value::empty(), &mut ev));
    assert_eq!(rt.last_error(), 0);
    assert_eq!(rt.clipboard.text().as_deref(), Some("TT\tR2\tTT"));
}
