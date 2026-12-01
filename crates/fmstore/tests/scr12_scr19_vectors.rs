//! SCR-12 v1.0 §2.1–§2.6 and §3 (E01–E09) through [`fmstore::editing`]
//! and [`fmstore::runtime`], on a synthetic `ed`-like file: table `fnd`
//! with a text field `t`; record 2 holds `Jean Dupont`, record 3 `Paul`.
//!
//! One script with error capture on runs the steps of §2.2 to §2.5 in the
//! spec's order (E01 … E09 and the §2.2 / §2.4 rows), each followed by a
//! log line `fnd::t|start,size|ActiveFieldName|LastError|clipboard`, as
//! the analyst's script did. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::editing::{
    self, CHECK_FOUND_SET, CHECK_RECORD, CORRECT_WORD, DEFAULT_DICTIONARY, Direction,
    EDIT_USER_DICTIONARY, FindReplace, FindReplaceOp, MemClipboard, SELECT_DICTIONARIES,
    SPELLING_OPTIONS, check_selection, clear, copy, cut, dictionary, find_replace_of, is_redo,
    paste, perform_find_replace, select_all, selects_all, set_dictionary, set_selection,
    spelling_step, undo_redo,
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
        Ok(Value::Text(format!(
            "{l}{label}={t}|{},{}|{}|{}|{};",
            rt.active_selection_start(),
            rt.active_selection_size(),
            rt.active_field_name(),
            rt.last_error(),
            rt.clipboard.text().unwrap_or_default()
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

    // ---- §2.1: options (🔸 storage), through a stored script ----
    let fr = FindReplace {
        dialog: false,
        op: FindReplaceOp::ReplaceAll,
        direction: Direction::Backward,
        match_case: true,
        whole_words: false,
        current_field: true,
        current_record: false,
        find: Some(c("\"Jean\"")),
        replace: Some(c("\"Paul\"")),
    };
    let built = vec![
        undo_redo(false),
        undo_redo(true),
        cut(None, true),
        copy(Some(t), false),
        paste(Some(t), true, true, false),
        clear(None, false),
        select_all(),
        set_selection(Some(t), Some(c("2")), Some(c("4"))),
        perform_find_replace(&FindReplace::default()),
        perform_find_replace(&fr),
        check_selection(None, true),
        spelling_step(CHECK_RECORD),
        set_dictionary("Français"),
        set_dictionary(DEFAULT_DICTIONARY),
    ];
    let tails = [
        "0000 002D 00000000 0000",
        "0000 002D 00010000 0000",
        "0000 002E 00000000 1000",
        "0001 002F 00000000 0001",
        "0001 0030 00000000 1801",
        "0000 0031 00000000 0000",
        "0000 0032 00000000 0000",
        "0001 0082 00000000 0001",
        "0000 0080 00010000 0080",
        "0000 0080 00040001 0085",
        "0000 0012 00000000 1000",
        "0000 0013 00000000 0000",
        "0000 00D1 00000000 0000",
        "0000 00D1 00000000 0000",
    ];
    for (st, want) in built.iter().zip(tails) {
        let got = tail(st);
        s.check(&format!("§2.1 record {:03}", st.code), got == want, || got);
    }
    let def = ScriptDef {
        name: "opts".into(),
        in_menu: true,
        full_access: false,
        steps: built.clone(),
    };
    let id = ok(create_script(&mut f, &def, None, WHO, lay()));
    let back = ok(read_scripts(&f)).remove(&id).map(|e| e.steps);
    let back = back.unwrap_or_default();
    s.check("§2.1 read back", back.len() == built.len(), || {
        back.len().to_string()
    });
    if back.len() == built.len() {
        s.check(
            "§2.1 options",
            !is_redo(&back[0])
                && is_redo(&back[1])
                && selects_all(&back[2])
                && !selects_all(&back[3])
                && back[3].reference == Some(scripts::ObjRef::Field(t))
                && back[4].flags & editing::PASTE_NO_STYLE != 0
                && back[4].flags & editing::PASTE_LINK == 0
                && find_replace_of(&back[8]) == FindReplace::default()
                && find_replace_of(&back[9]) == fr
                && dictionary(&back[12]) == "Français"
                && dictionary(&back[13]) == DEFAULT_DICTIONARY
                && dictionary(&spelling_step(editing::SET_DICTIONARY)) == DEFAULT_DICTIONARY,
            || format!("{back:?}"),
        );
    }

    // ---- §3: the script log ----
    let gf = || go_to_field(Some((t, 1)), false, None);
    // (step, Some(expected log)) — no log after Go to Record.
    let plan: Vec<(Step, Option<(&str, &str)>)> = vec![
        (go(2), None),
        (gf(), Some(("§2.2 go to field", "Jean Dupont|12,0|t|0|"))),
        (sel("2", "4"), Some(("E01", "Jean Dupont|2,3|t|0|"))),
        (
            copy(None, false),
            Some(("E02 copy", "Jean Dupont|2,3|t|0|ean")),
        ),
        (sel("5", "4"), Some(("§2.2 5-4", "Jean Dupont|5,0|t|0|ean"))),
        (sel("", ""), Some(("§2.2 empty", "Jean Dupont|1,0|t|0|ean"))),
        (
            select_all(),
            Some(("§2.2 select all", "Jean Dupont|1,11|t|0|ean")),
        ),
        (go(3), None),
        (gf(), Some(("§2.2 go to field 3", "Paul|5,0|t|0|ean"))),
        (
            paste(None, true, true, false),
            Some(("E02", "ean|4,0|t|0|ean")),
        ),
        (go(2), None),
        (gf(), Some(("E03", "Jean Dupont|12,0|t|0|ean"))),
        (
            sel("1", "4"),
            Some(("E04 select", "Jean Dupont|1,4|t|0|ean")),
        ),
        (cut(None, false), Some(("E04", " Dupont|1,0|t|0|Jean"))),
        (
            sel("0", "100"),
            Some(("§2.2 0-100", " Dupont|8,0|t|0|Jean")),
        ),
        (undo_redo(false), Some(("E05", "Jean Dupont|1,4|t|0|Jean"))),
        (undo_redo(true), Some(("E06", " Dupont|1,0|t|0|Jean"))),
        (
            select_all(),
            Some(("E07 select all", " Dupont|1,7|t|0|Jean")),
        ),
        (clear(None, false), Some(("E07", "|1,0|t|0|Jean"))),
        (
            undo_redo(false),
            Some(("§2.4 undo clear", " Dupont|1,7|t|0|Jean")),
        ),
        (clear(None, true), Some(("§2.3 clear on", "|1,0|t|0|Jean"))),
        (go(3), None),
        (gf(), Some(("E08 go to field", "ean|4,0|t|0|Jean"))),
        (
            paste(None, false, true, false),
            Some(("E08", "eanJean|8,0|t|0|Jean")),
        ),
        (
            commit_records(false),
            Some(("E09 commit", "eanJean|0,0||0|Jean")),
        ),
        (copy(None, false), Some(("E09", "eanJean|0,0||3|Jean"))),
        (
            paste(None, true, true, false),
            Some(("§2.5 paste", "eanJean|0,0||3|Jean")),
        ),
        (
            clear(None, true),
            Some(("§2.5 clear", "eanJean|0,0||3|Jean")),
        ),
        (
            select_all(),
            Some(("§2.5 select all", "eanJean|0,0||3|Jean")),
        ),
        (
            undo_redo(false),
            Some(("§2.4 undo no field", "eanJean|0,0||0|Jean")),
        ),
    ];
    let mut steps = vec![set_error_capture(true)];
    let mut want = String::new();
    for (st, log) in plan {
        steps.push(st);
        if let Some((label, line)) = log {
            steps.push(lg(label));
            want.push_str(&format!("{label}={line};"));
        }
    }
    let n_steps = steps.len();
    let def = ScriptDef {
        name: "ed".into(),
        in_menu: true,
        full_access: false,
        steps,
    };
    let id = ok(create_script(&mut f, &def, None, WHO, lay()));
    // Field option, spelling and Find/Replace events (🔸), run after.
    let steps = vec![
        copy(Some(t), true),
        lg("field option"),
        check_selection(None, true),
        perform_find_replace(&fr),
        set_dictionary("Français"),
        spelling_step(CORRECT_WORD),
    ];
    let def = ScriptDef {
        name: "ev".into(),
        in_menu: true,
        full_access: false,
        steps,
    };
    let ev_id = ok(create_script(&mut f, &def, None, WHO, lay()));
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
        s.check(label, have == *line, || have.into());
    }
    s.check(
        "§2.3 system clipboard after the run",
        rt.clipboard.text().as_deref() == Some("Jean"),
        || format!("{:?}", rt.clipboard.text()),
    );
    println!("script: {n_steps} steps");

    rt.set_variable("$$L", 1, Value::empty());
    ok(rt.run(ev_id, Value::empty(), &mut ev));
    let got = text(&rt.variable("$$L", 1));
    s.check(
        "copy [select; t]",
        got == "field option=eanJean|1,7|t|0|eanJean;",
        || got.clone(),
    );
    let want = [
        "Check Selection",
        "Perform Find/Replace",
        "Set Dictionary: Français",
        "Correct Word",
    ];
    s.check("events", rt.events == want, || format!("{:?}", rt.events));
    s.check("events error 0", rt.last_error() == 0, || {
        rt.last_error().to_string()
    });

    s.report("SCR-12/SCR-19");
}
