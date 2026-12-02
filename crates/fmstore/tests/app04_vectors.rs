//! APP-04 v1.2 §3 (U01–U17) through [`fmstore::undo`] and
//! [`fmstore::runtime`], on a synthetic file: table `fnd` with a text
//! field `n`; record 1 holds `1`, record 2 `xa`. The menu items are read
//! with [`Runtime::undo_labels`] (browse mode) and
//! [`fmstore::undo::LayoutHistory`] (layout mode); step 45 runs in a
//! script that logs `n|LastError` after each step. Run with `--nocapture`
//! for the summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::editing::{CLEAR, COPY, CUT, PASTE, SELECT_ALL_STEP, UndoAction, undo_redo};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::occurrences::read_occurrences;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, FieldRef, GoTo, SELECT_ALL, ScriptDef, Step, commit_records, create_script, go_to_field,
    go_to_record, insert_text, set_error_capture, set_field, set_variable,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::undo::{self, Action, History, LayoutHistory, MAX_DEPTH};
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

/// The file and its field `n`.
fn u4() -> (Vec<u8>, FieldRef) {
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
        "n",
        &NewField::standard(DataType::Text),
        WHO,
        lay(),
    ));
    let info = ok(FieldInfo::from_catalog(&f, T));
    for t in ["1", "xa"] {
        let mut r = Record::default();
        r.fields
            .entry(ok(u16::try_from(fid)))
            .or_default()
            .insert(1, t.into());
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

/// `LOG label` appends `label=n|LastError;` to `$$L`; any other source is
/// its text, quotes trimmed.
struct Eval {
    fid: u16,
}

impl Eval {
    fn n(&self, rt: &Runtime) -> String {
        rt.window()
            .record
            .record(&rt.file)
            .ok()
            .and_then(|r| r.fields.get(&self.fid)?.get(&1).cloned())
            .unwrap_or_default()
    }
}

impl Calc for Eval {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let src = String::from_utf8_lossy(&f.source).into_owned();
        let Some(label) = src.strip_prefix("LOG ") else {
            return Ok(Value::Text(src.trim_matches('"').to_string()));
        };
        let l = text(&rt.variable("$$L", 1));
        Ok(Value::Text(format!(
            "{l}{label}={}|{};",
            self.n(rt),
            rt.last_error()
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

fn script(f: &mut Vec<u8>, name: &str, steps: Vec<Step>) -> u32 {
    let def = ScriptDef {
        name: name.into(),
        in_menu: true,
        full_access: false,
        steps,
    };
    ok(create_script(f, &def, None, WHO, lay()))
}

/// Both menu items as one line: `undo / redo`, a greyed item in brackets.
fn menu(items: [(String, bool); 2]) -> String {
    let one = |(l, on): &(String, bool)| if *on { l.clone() } else { format!("[{l}]") };
    format!("{} / {}", one(&items[0]), one(&items[1]))
}

const NONE: &str = "[Impossible d'annuler] / [Impossible de rétablir]";

#[test]
fn app04_vectors() {
    let mut s = Tally::default();
    let (mut f, n) = u4();
    let fid = ok(u16::try_from(n.field));
    let gf = || go_to_field(Some((n, 1)), false, None);
    let enter = script(&mut f, "enter", vec![gf()]);
    let mut ins = insert_text(n, "zz");
    ins.flags &= !SELECT_ALL;
    let plan: Vec<(Step, &str)> = vec![
        (ins, "insert zz"),
        (undo_redo(UndoAction::Undo), "undo"),
        (undo_redo(UndoAction::Redo), "redo"),
        (undo_redo(UndoAction::Toggle), "toggle undoes"),
        (undo_redo(UndoAction::Toggle), "toggle redoes"),
        (set_field(n, c("\"SF\"")), "set field"),
        (undo_redo(UndoAction::Undo), "undo after set field"),
        (commit_records(false), "commit"),
        (undo_redo(UndoAction::Undo), "undo after commit"),
    ];
    let mut steps = vec![
        set_error_capture(true),
        go_to_record(GoTo::ByCalc(c("2"))),
        gf(),
    ];
    for (st, label) in plan {
        steps.push(st);
        steps.push(lg(label));
    }
    let s45 = script(&mut f, "s45", steps);
    let mut rt = ok(Runtime::new(f, lay(), T));
    let mut ev = Eval { fid };

    // ---- U01: the window opened ----
    s.check("U01 window opened", menu(rt.undo_labels()) == NONE, || {
        menu(rt.undo_labels())
    });

    // ---- U02/U03: typing ab, then cd, in n (holding 1) ----
    ok(rt.run(enter, Value::empty(), &mut ev));
    s.check(
        "U01 after entering the field",
        menu(rt.undo_labels()) == NONE,
        || menu(rt.undo_labels()),
    );
    for ch in "abcd".chars() {
        ok(rt.user_type(ch, &mut ev));
    }
    let m = menu(rt.undo_labels());
    s.check(
        "U02 Annuler Frappe",
        m == "Annuler Frappe / [Impossible de rétablir]",
        || m.clone(),
    );
    ok(rt.user_undo_redo(UndoAction::Undo));
    s.check("U02 one undo gives 1", ev.n(&rt) == "1", || ev.n(&rt));
    let m = menu(rt.undo_labels());
    s.check(
        "U03 Rétablir Frappe",
        m == "[Impossible d'annuler] / Rétablir Frappe",
        || m.clone(),
    );
    ok(rt.user_undo_redo(UndoAction::Redo));
    s.check("U03 redo gives 1abcd", ev.n(&rt) == "1abcd", || ev.n(&rt));

    // ---- U04: select all, Cut, Paste, select all, Clear ----
    let mut seen = vec![];
    for code in [SELECT_ALL_STEP, CUT, PASTE, SELECT_ALL_STEP, CLEAR] {
        ok(rt.user_edit(code, &mut ev));
        if code != SELECT_ALL_STEP {
            seen.push(rt.undo_labels()[0].0.clone());
        }
    }
    s.check(
        "U04 Couper, Coller, Effacer",
        seen == ["Annuler Couper", "Annuler Coller", "Annuler Effacer"],
        || format!("{seen:?}"),
    );
    ok(rt.user_undo_redo(UndoAction::Undo));
    let m = menu(rt.undo_labels());
    s.check(
        "U04 undo → Annuler Coller",
        m == "Annuler Coller / Rétablir Effacer" && ev.n(&rt) == "1abcd",
        || format!("{m} {}", ev.n(&rt)),
    );
    ok(rt.user_type('e', &mut ev));
    let m = menu(rt.undo_labels());
    s.check(
        "§2.2 new action after undo empties redo",
        m == "Annuler Frappe / [Impossible de rétablir]",
        || m.clone(),
    );

    // ---- U05: Tab to the next field ----
    ok(rt.user_tab(&mut ev));
    s.check("U05 Tab", menu(rt.undo_labels()) == NONE, || {
        menu(rt.undo_labels())
    });

    // ---- U06: click outside (commit) ----
    ok(rt.run(enter, Value::empty(), &mut ev));
    ok(rt.user_type('f', &mut ev));
    ok(rt.user_click_outside(&mut ev));
    s.check("U06 commit", menu(rt.undo_labels()) == NONE, || {
        menu(rt.undo_labels())
    });
    ok(rt.run(enter, Value::empty(), &mut ev));
    s.check(
        "U06 back in the field: nothing to undo",
        menu(rt.undo_labels()) == NONE,
        || menu(rt.undo_labels()),
    );

    // ---- U07: x, Cut, Paste, y, Copy, End, Paste, Home, w → 6 steps ----
    ok(rt.user_edit(SELECT_ALL_STEP, &mut ev));
    ok(rt.user_type('x', &mut ev));
    ok(rt.user_edit(SELECT_ALL_STEP, &mut ev));
    ok(rt.user_edit(CUT, &mut ev));
    ok(rt.user_edit(PASTE, &mut ev));
    ok(rt.user_type('y', &mut ev));
    ok(rt.user_edit(SELECT_ALL_STEP, &mut ev));
    ok(rt.user_edit(COPY, &mut ev));
    rt.user_home_end(true);
    ok(rt.user_edit(PASTE, &mut ev));
    rt.user_home_end(false);
    ok(rt.user_type('w', &mut ev));
    let mut undone = vec![];
    for _ in 0..10 {
        let (label, on) = rt.undo_labels()[0].clone();
        if !on {
            break;
        }
        undone.push(label.trim_start_matches("Annuler ").to_string());
        ok(rt.user_undo_redo(UndoAction::Undo));
    }
    s.check(
        "U07 six undos",
        undone == ["Frappe", "Coller", "Frappe", "Coller", "Couper", "Frappe"],
        || format!("{undone:?}"),
    );
    s.check(
        "U07 then Impossible d'annuler",
        rt.undo_labels()[0] == ("Impossible d'annuler".into(), false),
        || menu(rt.undo_labels()),
    );
    ok(rt.user_click_outside(&mut ev));

    // ---- U08: a, Home, b, Backspace → one step ----
    ok(rt.run(enter, Value::empty(), &mut ev));
    let before = ev.n(&rt);
    ok(rt.user_type('a', &mut ev));
    rt.user_home_end(false);
    ok(rt.user_type('b', &mut ev));
    ok(rt.user_backspace());
    ok(rt.user_undo_redo(UndoAction::Undo));
    s.check(
        "U08 one step",
        ev.n(&rt) == before && menu(rt.undo_labels()) == "[Impossible d'annuler] / Rétablir Frappe",
        || format!("{} {}", ev.n(&rt), menu(rt.undo_labels())),
    );

    // ---- §2.2: undo never reaches back past a mode change ----
    ok(rt.user_type('q', &mut ev));
    ok(rt.user_enter_find_mode(&mut ev));
    ok(rt.enter_browse_mode(&mut ev));
    s.check("§2.2 mode change", menu(rt.undo_labels()) == NONE, || {
        menu(rt.undo_labels())
    });

    // ---- U09: layout: draw a rectangle, 3 arrow presses, delete ----
    let mut lh: LayoutHistory<(i32, i32)> = History::default();
    let mut seen = vec![];
    lh.created(7, (10, 10));
    seen.push(lh.labels()[0].0.clone());
    for x in 10..13 {
        lh.moved(7, (x, 10), (x + 1, 10));
    }
    seen.push(lh.labels()[0].0.clone());
    lh.deleted(7, (13, 10));
    seen.push(lh.labels()[0].0.clone());
    s.check(
        "U09 Nouveau, Déplacer, Supprimer",
        seen == ["Annuler Nouveau", "Annuler Déplacer", "Annuler Supprimer"],
        || format!("{seen:?}"),
    );
    let mut undone = vec![];
    while let Some(e) = lh.undo() {
        undone.push((e.action, e.before));
    }
    s.check(
        "U09 3 undos, the move as one",
        undone
            == [
                (Action::Delete, Some((13, 10))),
                (Action::Move, Some((10, 10))),
                (Action::New, None),
            ]
            && lh.labels()[0] == ("Impossible d'annuler".into(), false),
        || format!("{undone:?} {}", menu(lh.labels())),
    );
    let redone: Vec<_> = std::iter::from_fn(|| lh.redo().map(|e| e.after)).collect();
    s.check(
        "U09 redo in order",
        redone == [Some((10, 10)), Some((13, 10)), None],
        || format!("{redone:?}"),
    );

    // ---- U10: layout → browse → layout ----
    let _ = lh.undo();
    let m_layout = menu(lh.labels());
    ok(rt.user_leave_layout_mode(&mut ev));
    let m_browse = menu(rt.undo_labels());
    s.check(
        "U10 browse: Impossible d'annuler; layout: Annuler Déplacer again",
        m_browse == NONE
            && m_layout == "Annuler Déplacer / Rétablir Supprimer"
            && menu(lh.labels()) == m_layout,
        || format!("{m_browse} | {}", menu(lh.labels())),
    );

    // ---- U11/U12: step 45 ----
    rt.set_variable("$$L", 1, Value::empty());
    ok(rt.run(s45, Value::empty(), &mut ev));
    let got = text(&rt.variable("$$L", 1));
    let want = "insert zz=xazz|0;undo=xa|0;redo=xazz|0;toggle undoes=xa|0;\
                toggle redoes=xazz|0;set field=SF|0;undo after set field=xa|0;\
                commit=xa|0;undo after commit=xa|0;";
    let (g, w): (Vec<&str>, Vec<&str>) = (got.split(';').collect(), want.split(';').collect());
    for (i, line) in w.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
        let label = line.split('=').next().unwrap_or_default();
        let have = g.get(i).copied().unwrap_or_default();
        let id = if label.ends_with("commit") {
            "U12"
        } else {
            "U11"
        };
        s.check(&format!("{id} {label}"), have == *line, || have.into());
    }

    // ---- §2.4: clipboard XML ----
    let xml = undo::step_xml(UndoAction::Undo, true);
    s.check(
        "§2.4 clipboard XML",
        xml == "<Step enable=\"True\" id=\"45\" name=\"Annuler/Rétablir\"><UndoRedo value=\"Undo\"></UndoRedo></Step>",
        || xml.clone(),
    );
    let back: Vec<_> = [UndoAction::Undo, UndoAction::Redo, UndoAction::Toggle]
        .into_iter()
        .map(|a| undo::step_from_xml(&undo::step_xml(a, false)))
        .collect();
    s.check(
        "§2.4 XML read back",
        back == [
            Some((UndoAction::Undo, false)),
            Some((UndoAction::Redo, false)),
            Some((UndoAction::Toggle, false)),
        ],
        || format!("{back:?}"),
    );

    // ---- 🔸 the depth bound ----
    let mut h: History<u8, usize> = History::default();
    for i in 0..MAX_DEPTH + 5 {
        h.push(
            if i % 2 == 0 {
                Action::Cut
            } else {
                Action::Paste
            },
            0,
            i,
            i,
        );
    }
    s.check("🔸 depth bounded", h.depth() == MAX_DEPTH, || {
        h.depth().to_string()
    });

    // ---- U13: §2.3.1 action names, each undone then redone ----
    let cases = [
        (
            "Largeur maximale",
            Action::Resize,
            "Redimensionner",
            "Resize",
        ),
        ("Aligner bords droits", Action::Align, "Aligner", "Align"),
        ("Associer", Action::Group, "Associer", "Group"),
        ("Premier plan", Action::Arrange, "Réorganiser", "Arrange"),
        ("Arrière-plan", Action::Arrange, "Réorganiser", "Arrange"),
        ("Verrouiller", Action::Lock, "Verrouiller", "Lock"),
        ("Rotation", Action::Format, "Formatage", "Format"),
        (
            "Format › Taille › 24",
            Action::Format,
            "Formatage",
            "Format",
        ),
        (
            "Format › Style › Gras",
            Action::Format,
            "Formatage",
            "Format",
        ),
        (
            "inspecteur taille 20",
            Action::Format,
            "Formatage",
            "Format",
        ),
        ("Format de modèle", Action::Format, "Formatage", "Format"),
        ("U15 poignée", Action::Resize, "Redimensionner", "Resize"),
        (
            "U16 hauteur de partie",
            Action::Resize,
            "Redimensionner",
            "Resize",
        ),
        (
            "U17 Format › Couleur de texte",
            Action::Format,
            "Formatage",
            "Format",
        ),
        (
            "🔸 couleur inspecteur",
            Action::Format,
            "Formatage",
            "Format",
        ),
    ];
    for (case, action, fr, en) in cases {
        let mut lh: LayoutHistory<u32> = History::default();
        lh.changed(action, 1, 272, 558);
        let after = menu(lh.labels());
        let undone = lh.undo().map(|e| e.before);
        let after_undo = menu(lh.labels());
        let redone = lh.redo().map(|e| e.after);
        let after_redo = menu(lh.labels());
        let want_after = format!("Annuler {fr} / [Impossible de rétablir]");
        let want_undo = format!("[Impossible d'annuler] / Rétablir {fr}");
        s.check(
            &if case.starts_with('U') {
                case.to_string()
            } else {
                format!("U13 {case}")
            },
            after == want_after
                && after_undo == want_undo
                && after_redo == want_after
                && undone == Some(Some(272))
                && redone == Some(Some(558))
                && action.english_name() == en,
            || format!("{after} | {after_undo} | {after_redo} | {undone:?} {redone:?}"),
        );
    }

    // ---- §2.3.1: no merging, except arrow moves ----
    let mut lh: LayoutHistory<u32> = History::default();
    lh.changed(Action::Format, 1, 16, 20);
    lh.changed(Action::Format, 1, 20, 24);
    lh.changed(Action::Align, 1, 0, 1);
    lh.changed(Action::Align, 1, 1, 2);
    lh.moved(1, 0, 1);
    lh.moved(1, 1, 2);
    s.check(
        "§2.3.1 Formatage, Aligner do not merge",
        lh.depth() == 5,
        || lh.depth().to_string(),
    );

    // ---- U14: Verrouiller, Format de modèle, Undo, Undo ----
    let mut lh: LayoutHistory<u32> = History::default();
    lh.changed(Action::Lock, 1, 8, 10);
    lh.changed(Action::Format, 0, 0, 1);
    let m0 = menu(lh.labels());
    let _ = lh.undo();
    let m1 = menu(lh.labels());
    let _ = lh.undo();
    let m2 = menu(lh.labels());
    s.check(
        "U14 multi-level",
        m0 == "Annuler Formatage / [Impossible de rétablir]"
            && m1 == "Annuler Verrouiller / Rétablir Formatage"
            && m2 == "[Impossible d'annuler] / Rétablir Verrouiller",
        || format!("{m0} | {m1} | {m2}"),
    );

    s.report("APP-04");
    assert!(s.fail.is_empty(), "{:?}", s.fail);
}
