//! SCR-16 §3 (W01–W08, the §2.2 storage table, the §2.3 effects),
//! SCR-20 §3 (M01–M03), SCR-21 §3 (D01–D04, §2.4) and SCH-05 v1.1 §3
//! (X01–X06, v1.2 X10, v1.3 X12, v1.4 X13, the §2.2 path examples, the §2.4 resolution table, the §2.3
//! step storage) through [`fmstore::scripts`], [`fmstore::occurrences`]
//! and [`fmstore::runtime`] on a synthetic file: table `fnd` with a text
//! field `t` and one record.
//!
//! The test [`Calc`] returns a formula's source as text (quotes removed),
//! so `c("400")` is 400 and `c("")` an empty value.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::occurrences::{SourcePath, add_source, encode_paths, parse_paths, read_occurrences};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::runtime::{Calc, DialogAnswer, FileSystem, Runtime, ShownDialog};
use fmstore::scripts::{
    self, CustomDialog, DialogButton, DialogInput, FieldRef, Geometry, InputTarget, ScriptDef,
    Step, Target, close_file, close_window_target, comment, create_script, custom_dialog_of,
    decode_steps, empty_step, encode_step, move_resize_window, new_window_with, open_file,
    read_scripts, select_window, set_error_capture, set_window_title, show_custom_dialog,
    window_option, zoom_index,
};
use fmstore::stream::FullKey;
use fmstore::tables::{Author, create_table, key_number};
use fmstore::text::encode_text;
use fmstore::tree::{ItemKey, build_items, scan_items};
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

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| ok(u8::from_str_radix(&s[i..i + 2], 16)))
        .collect()
}

fn h(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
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

/// Bytes 20–27 as `cccc pppppppp ffff`.
fn tail(s: &Step) -> String {
    let r = ok(encode_step(s));
    format!("{} {} {}", h(&r[20..22]), h(&r[22..26]), h(&r[26..28]))
}

struct Lit;

impl Calc for Lit {
    fn eval(&mut self, f: &scripts::Calc, _rt: &mut Runtime) -> Result<Value, u16> {
        let s = String::from_utf8_lossy(&f.source);
        Ok(Value::Text(s.trim_matches('"').to_string()))
    }
    fn text(&self, v: &Value) -> String {
        text(v)
    }
    fn truth(&self, v: &Value) -> bool {
        !text(v).is_empty() && text(v) != "0"
    }
}

/// The synthetic file and the field `fnd::t`.
fn file() -> (Vec<u8>, FieldRef, u16) {
    let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
    ok(create_table(&mut f, "fnd", WHO, lay()));
    let occ = ok(read_occurrences(&f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"));
    let (field, _) = ok(create_field(
        &mut f,
        T,
        "t",
        &NewField::standard(DataType::Text),
        WHO,
        lay(),
    ));
    let tf = ok(u16::try_from(field));
    let info = ok(FieldInfo::from_catalog(&f, T));
    let mut r = Record::default();
    r.fields.entry(tf).or_default().insert(1, "avant".into());
    ok(create_record(&mut f, T, &r, &info, lay()));
    (
        f,
        FieldRef {
            occurrence: occ,
            field,
        },
        tf,
    )
}

/// One script per step list, in order; their ids.
fn scripts(f: &mut Vec<u8>, lists: Vec<Vec<Step>>) -> Vec<u32> {
    lists
        .into_iter()
        .enumerate()
        .map(|(i, steps)| {
            let def = ScriptDef {
                name: format!("s{i}"),
                in_menu: true,
                full_access: false,
                steps,
            };
            ok(create_script(f, &def, None, WHO, lay()))
        })
        .collect()
}

/// Runs `id` with error capture on (the script's first step).
fn run(rt: &mut Runtime, id: u32) -> u16 {
    ok(rt.run(id, Value::empty(), &mut Lit));
    rt.last_error()
}

fn captured(s: Step) -> Vec<Step> {
    vec![set_error_capture(true), s]
}

fn geo(h: &str, w: &str, t: &str, l: &str) -> Geometry {
    Geometry {
        height: Some(c(h)),
        width: Some(c(w)),
        top: Some(c(t)),
        left: Some(c(l)),
    }
}

fn names(rt: &Runtime) -> String {
    rt.window_names().join(",")
}

fn geom(rt: &Runtime) -> String {
    let (t, l, w, h) = rt.window_geometry();
    format!("{t},{l},{w},{h}")
}

fn item(f: &[u8], key: FullKey) -> Option<Vec<u8>> {
    ok(scan_items(f))
        .into_iter()
        .collect::<BTreeMap<_, _>>()
        .get(&ItemKey::value(key))
        .cloned()
}

/// `11/05/<script>/05/<step>` + `rest`.
fn step_key(script: u32, step: u32, rest: &[&[u8]]) -> FullKey {
    let mut k = vec![
        vec![0x11],
        vec![0x05],
        ok(key_number(script).ok_or("key")),
        vec![0x05],
        ok(key_number(step).ok_or("key")),
    ];
    k.extend(rest.iter().map(|r| r.to_vec()));
    k
}

#[test]
fn scr16_windows() {
    let mut t = Tally::default();
    let (mut f, _, _) = file();
    let named = |n: &str| Target::named(c(n));
    let cur = Target::current;
    let steps = vec![
        // 0 W01
        new_window_with(Some(c("w2")), geo("400", "600", "50", "70")),
        // 1
        move_resize_window(named("w2"), geo("350", "500", "60", "80")),
        // 2 W02
        move_resize_window(named("w2"), geo("5", "5", "-100", "-100")),
        // 3 W03
        move_resize_window(
            named("w2"),
            Geometry {
                width: Some(c("700")),
                height: Some(c("")),
                top: Some(c("")),
                left: Some(c("")),
            },
        ),
        // 4
        set_window_title(cur(), c("T2")),
        // 5 W04
        set_window_title(cur(), c("")),
        // 6
        set_window_title(cur(), c("T2")),
        // 7..9 zoom 150, 400 (W05), 25
        window_option(scripts::SET_ZOOM_LEVEL, zoom_index(150).unwrap_or(0)),
        window_option(scripts::SET_ZOOM_LEVEL, zoom_index(400).unwrap_or(0)),
        window_option(scripts::SET_ZOOM_LEVEL, zoom_index(25).unwrap_or(0)),
        // 10..12 View As List, Table (W06), Form
        window_option(scripts::VIEW_AS, scripts::VIEW_LIST),
        window_option(scripts::VIEW_AS, scripts::VIEW_TABLE),
        window_option(scripts::VIEW_AS, scripts::VIEW_FORM),
        // 13, 14 text ruler show, toggle
        window_option(scripts::SHOW_HIDE_TEXT_RULER, scripts::SHOW),
        window_option(scripts::SHOW_HIDE_TEXT_RULER, scripts::TOGGLE),
        // 15 Adjust Window, Resize to Fit
        window_option(scripts::ADJUST_WINDOW, scripts::RESIZE_TO_FIT),
        // 16 Select misc
        select_window(named("misc")),
        // 17 W07 Select zz
        select_window(named("zz")),
        // 18 Close zz
        close_window_target(named("zz")),
        // 19 Close T2
        close_window_target(named("T2")),
        // 20 Freeze, Refresh, Arrange, Menubar: no visible effect
        window_option(scripts::FREEZE_WINDOW, 0),
    ];
    let ids = scripts(&mut f, steps.into_iter().map(captured).collect());
    let mut rt = ok(Runtime::new(f, lay(), T));
    rt.path = PathBuf::from("misc.fmp12");

    let e = run(&mut rt, ids[0]);
    let g = geom(&rt);
    let n = names(&rt);
    t.check(
        "W01",
        e == 0 && g == "50,70,600,400" && n == "w2,misc",
        || format!("{e} {g} {n}"),
    );
    let e = run(&mut rt, ids[1]);
    let g = geom(&rt);
    t.check("§2.3 move/resize", e == 0 && g == "60,80,500,350", || {
        format!("{e} {g}")
    });
    let e = run(&mut rt, ids[2]);
    let g = geom(&rt);
    t.check("W02", e == 0 && g == "-100,-100,136,144", || {
        format!("{e} {g}")
    });
    let e = run(&mut rt, ids[3]);
    let g = geom(&rt);
    t.check("W03", e == 0 && g == "-100,-100,700,144", || {
        format!("{e} {g}")
    });
    let e = run(&mut rt, ids[4]);
    let n = names(&rt);
    let wn = rt.name_of(rt.window());
    t.check(
        "§2.3 title T2",
        e == 0 && wn == "T2" && n == "T2,misc",
        || format!("{e} {wn} {n}"),
    );
    let e = run(&mut rt, ids[5]);
    let n = names(&rt);
    let wn = rt.name_of(rt.window());
    t.check(
        "W04",
        e == 0 && wn.is_empty() && !n.contains("T2") && n == "misc",
        || format!("{e} '{wn}' {n}"),
    );
    run(&mut rt, ids[6]);
    let mut z = vec![];
    for &id in &ids[7..=9] {
        run(&mut rt, id);
        z.push(rt.window_zoom_level());
    }
    t.check("W05 (150, 400, 25)", z == [150, 400, 25], || {
        format!("{z:?}")
    });
    let mut v = vec![];
    for &id in &ids[10..=12] {
        run(&mut rt, id);
        v.push(rt.layout_view_state());
    }
    t.check("W06 (List, Table, Form)", v == [1, 2, 0], || {
        format!("{v:?}")
    });
    run(&mut rt, ids[13]);
    let on = rt.text_ruler_visible();
    run(&mut rt, ids[14]);
    t.check(
        "§2.3 text ruler",
        on && !rt.text_ruler_visible(),
        String::new,
    );
    let e = run(&mut rt, ids[15]);
    let g = geom(&rt);
    t.check(
        "§2.3 resize to fit (0, 0)",
        e == 0 && g.starts_with("0,0,"),
        || g,
    );
    let e = run(&mut rt, ids[16]);
    let n = names(&rt);
    t.check("§2.3 select misc", e == 0 && n == "misc,T2", || {
        format!("{e} {n}")
    });
    let e = run(&mut rt, ids[17]);
    let n = names(&rt);
    t.check("W07", e == 112 && n == "misc,T2", || format!("{e} {n}"));
    let e = run(&mut rt, ids[18]);
    t.check("§2.3 close zz", e == 112, || format!("{e}"));
    let e = run(&mut rt, ids[19]);
    let n = names(&rt);
    let wn = rt.name_of(rt.window());
    t.check(
        "§2.3 close T2",
        e == 0 && n == "misc" && wn == "misc" && rt.windows().len() == 1,
        || format!("{e} {n} {wn}"),
    );
    let e = run(&mut rt, ids[20]);
    t.check("§2.3 freeze", e == 0, || format!("{e}"));

    // W08 and the §2.2 table.
    let nw = new_window_with(Some(c("w2")), geo("400", "600", "50", "70"));
    let rows: Vec<(&str, Step, &str)> = vec![
        ("W08 New Window", nw.clone(), "007A 00010000 4002"),
        (
            "W08 Set Zoom Level 150",
            window_option(scripts::SET_ZOOM_LEVEL, 5),
            "0061 00050000 0002",
        ),
        (
            "§2.2 Move/Resize by name, limited",
            move_resize_window(named("w2"), geo("1", "1", "1", "1")),
            "0077 00018000 4002",
        ),
        (
            "§2.2 Set Window Title current, limited",
            set_window_title(cur(), c("T2")),
            "007C 00008000 4002",
        ),
        (
            "§2.2 Select Window by name, limited",
            select_window(named("misc")),
            "007B 00018000 4002",
        ),
        (
            "§2.2 View As List",
            window_option(scripts::VIEW_AS, scripts::VIEW_LIST),
            "001E 00020000 0002",
        ),
        (
            "§2.2 Toolbars Hide",
            window_option(scripts::SHOW_HIDE_TOOLBARS, scripts::HIDE),
            "001D 00020000 0002",
        ),
        (
            "§2.2 Text Ruler Show",
            window_option(scripts::SHOW_HIDE_TEXT_RULER, scripts::SHOW),
            "005C 00010000 0002",
        ),
        (
            "§2.2 Menubar Hide",
            window_option(scripts::SHOW_HIDE_MENUBAR, scripts::HIDE),
            "00A6 00020000 0002",
        ),
        (
            "§2.2 Adjust Window fit",
            window_option(scripts::ADJUST_WINDOW, scripts::RESIZE_TO_FIT),
            "001F 00010000 0002",
        ),
        (
            "§2.2 Scroll Window Home",
            window_option(scripts::SCROLL_WINDOW, scripts::SCROLL_HOME),
            "0051 00010000 0002",
        ),
    ];
    for (id, s, want) in rows {
        let got = tail(&s);
        t.check(id, got == want, || got);
    }
    // New Window's parts round-trip with the style in part 0000 key 03.
    let (mut f, _, _) = file();
    let sid = scripts(&mut f, vec![vec![nw.clone()]])[0];
    let back = &ok(read_scripts(&f))[&sid].steps[0];
    let style = item(&f, step_key(sid, 1, &[&[0, 0], &[0x03]]));
    t.check(
        "§2.2 New Window parts and style 40270602 (v1.2)",
        back.parts == nw.parts && style == Some(hex("40270602")),
        || format!("{:?}", style.map(|s| h(&s))),
    );
    let tgt = scripts::target_of(&move_resize_window(named("x"), Geometry::default()));
    t.check(
        "§4 target from bytes 23-24",
        tgt.name == Some(c("x")) && tgt.this_file,
        || format!("{tgt:?}"),
    );
    t.report("SCR-16");
}

#[test]
fn scr20_menu_items() {
    let mut t = Tally::default();
    let codes: HashSet<u16> = scripts::OPEN_MENU_ITEMS.iter().map(|m| m.0).collect();
    t.check("§2.1 17 distinct codes", codes.len() == 17, || {
        format!("{}", codes.len())
    });
    let name = |c: u16| {
        scripts::OPEN_MENU_ITEMS
            .iter()
            .find(|m| m.0 == c)
            .map(|m| m.1)
    };
    t.check(
        "M01",
        name(38) == Some("Open Manage Database") && scripts::OPEN_MANAGE_DATABASE == 38,
        String::new,
    );
    t.check(
        "M02",
        name(88) == Some("Open Script Workspace") && scripts::OPEN_SCRIPT_WORKSPACE == 88,
        String::new,
    );
    t.check(
        "M03",
        name(184) == Some("Open Starter Solution") && scripts::OPEN_STARTER_SOLUTION == 184,
        String::new,
    );
    let all_empty = scripts::OPEN_MENU_ITEMS.iter().all(|m| {
        let r = ok(encode_step(&empty_step(m.0)));
        r[6..16].iter().all(|&b| b == 0) && r[22..28].iter().all(|&b| b == 0)
    });
    t.check("§2.1 empty records", all_empty, String::new);
    let (mut f, _, _) = file();
    let ids = scripts(
        &mut f,
        vec![captured(empty_step(38)), captured(empty_step(184))],
    );
    let mut rt = ok(Runtime::new(f, lay(), T));
    let e1 = run(&mut rt, ids[0]);
    let e2 = run(&mut rt, ids[1]);
    t.check(
        "§2.2 runs as a dialog (🔸)",
        e1 == 0 && e2 == 0 && rt.dialogs == ["Open Manage Database", "Open Starter Solution"],
        || format!("{e1} {e2} {:?}", rt.dialogs),
    );
    t.report("SCR-20");
}

fn dialog(input: FieldRef) -> Step {
    let b = |text: &str, commit: bool| {
        Some(DialogButton {
            text: text.into(),
            label: Some(c(&format!("\"{text}\""))),
            commit,
        })
    };
    show_custom_dialog(CustomDialog {
        title: Some(c("\"titre\"")),
        message: Some(c("\"message\"")),
        buttons: [b("Oui", true), b("Non", false), b("Peut-être", false)],
        inputs: [
            Some(DialogInput {
                target: InputTarget::Field(input),
                label: Some(c("\"libellé\"")),
                password: false,
            }),
            None,
            None,
        ],
    })
}

#[test]
fn scr21_misc() {
    let mut t = Tally::default();
    let (mut f, fr, tf) = file();
    let d = dialog(fr);
    let ids = scripts(
        &mut f,
        vec![
            captured(d.clone()),
            captured(d.clone()),
            vec![comment("un commentaire")],
            captured(empty_step(scripts::BEEP)),
            captured(empty_step(193)),
        ],
    );
    let saved = f.clone();
    let mut rt = ok(Runtime::new(f, lay(), T));
    let value = |rt: &Runtime| {
        ok(rt.window().record.record(&rt.file))
            .fields
            .get(&tf)
            .and_then(|r| r.get(&1).cloned())
            .unwrap_or_default()
    };
    let seen = std::rc::Rc::new(std::cell::RefCell::new(ShownDialog::default()));
    let s2 = std::rc::Rc::clone(&seen);
    rt.respond = Box::new(move |d| {
        *s2.borrow_mut() = d.clone();
        DialogAnswer {
            button: 1,
            input: Some("saisi-Oui".into()),
        }
    });
    let e = run(&mut rt, ids[0]);
    let shown = seen.borrow().clone();
    let v = value(&rt);
    t.check(
        "D01",
        e == 0 && rt.last_message_choice() == 1 && v == "saisi-Oui",
        || format!("{e} {} {v}", rt.last_message_choice()),
    );
    t.check(
        "§2.3 layout: right to left, input shows the value",
        shown.left_to_right() == ["Peut-être", "Non", "Oui"]
            && shown.input == Some(("libellé".into(), "avant".into()))
            && shown.title == "titre"
            && shown.message == "message",
        || format!("{shown:?}"),
    );
    // D02 from a fresh session (field back to `avant`).
    let mut rt = ok(Runtime::new(saved.clone(), lay(), T));
    rt.respond = Box::new(|_| DialogAnswer {
        button: 2,
        input: Some("saisi-Non".into()),
    });
    let e = run(&mut rt, ids[1]);
    let v = value(&rt);
    t.check(
        "D02",
        e == 0 && rt.last_message_choice() == 2 && v == "avant",
        || format!("{e} {} {v}", rt.last_message_choice()),
    );
    // D03: the comment text, plain XOR-5A in part 0000 key 01.
    let k = item(&saved, step_key(ids[2], 1, &[&[0, 0], &[0x01]]));
    t.check(
        "D03",
        k == Some(hex("2F347A393537373F342E3B33283F")),
        || format!("{:?}", k.map(|v| h(&v))),
    );
    let back = &ok(read_scripts(&saved))[&ids[2]].steps[0];
    t.check(
        "§2.2 comment flags 0004, text back",
        scripts::comment_text(back) == Some("un commentaire") && tail(back).ends_with("0004"),
        || tail(back),
    );
    let before = rt.last_error();
    run(&mut rt, ids[2]);
    t.check(
        "§2.2 comment does nothing",
        rt.last_error() == before,
        String::new,
    );
    // D04: the record, byte 11 a leftover (written 00, SCR-01 §4).
    let dec = ok(decode_steps(&hex(
        "02010100 0000 0403D000017F02010600 0000 0001 0057 00000000 4005",
    )));
    let mine = ok(encode_step(&dialog(FieldRef {
        occurrence: 1_065_089,
        field: 6,
    })));
    t.check(
        "D04",
        dec[0].code == 87
            && dec[0].flags == 0x4005
            && dec[0].repetition == 1
            && dec[0].reference
                == Some(scripts::ObjRef::Field(FieldRef {
                    occurrence: 1_065_089,
                    field: 6,
                }))
            && mine[6..] == hex("0403D000010002010600 0000 0001 0057 00000000 4005")[..],
        || format!("{:?} {}", dec[0], h(&mine)),
    );
    let back = &ok(read_scripts(&saved))[&ids[0]].steps[1];
    let commit = item(&saved, step_key(ids[0], 2, &[&[0, 3], &[0x03]]));
    let text3 = item(&saved, step_key(ids[0], 2, &[&[0, 2], &[0x01]]));
    t.check(
        "§2.3 storage round trip",
        custom_dialog_of(back) == custom_dialog_of(&d)
            && commit == Some(vec![1])
            && text3 == Some(encode_text("Peut-être"))
            && back.parts[&5].calc == Some(c("\"Oui\""))
            && back.parts[&5].k03 == Some(vec![0]),
        || format!("{commit:?} {text3:?}"),
    );
    // §2.4 and the others.
    let rows: Vec<(&str, Step, &str)> = vec![
        (
            "§2.4 Allow Formatting Bar Oui",
            scripts::allow_formatting_bar(true),
            "0073 00000003 0000",
        ),
        (
            "§2.4 Refresh Object",
            scripts::named_step(scripts::REFRESH_OBJECT, c("\"fn\"")),
            "00A7 00000000 4000",
        ),
        (
            "§2.4 Refresh Portal",
            scripts::named_step(scripts::REFRESH_PORTAL, c("\"po\"")),
            "00B4 00000000 4000",
        ),
        (
            "§2.4 Set Session Identifier",
            scripts::named_step(scripts::SET_SESSION_IDENTIFIER, c("\"sess\"")),
            "00D0 00000000 4000",
        ),
        ("§2.4 Beep", empty_step(scripts::BEEP), "005D 00000000 0000"),
        (
            "§2.4 Flush Cache",
            empty_step(scripts::FLUSH_CACHE_TO_DISK),
            "0066 00000000 0000",
        ),
        (
            "§2.1 Install Menu Set flags 0008",
            scripts::install_menu_set(),
            "008E 00000000 0008",
        ),
    ];
    for (id, s, want) in rows {
        let got = tail(&s);
        t.check(id, got == want, || got);
    }
    let codes: HashSet<u16> = scripts::MISC_CODES.iter().copied().collect();
    t.check(
        "§2.1 28 distinct codes (+ one not found)",
        codes.len() == 28 && codes.contains(&87) && codes.contains(&208),
        String::new,
    );
    let e = run(&mut rt, ids[3]);
    t.check("§2.4 Beep", e == 0 && rt.events == ["Beep"], || {
        format!("{e} {:?}", rt.events)
    });
    let e = run(&mut rt, ids[4]);
    t.check(
        "annex A: 191-195 with empty options refused",
        e == 5
            && scripts::options_missing(&empty_step(191))
            && !scripts::options_missing(&empty_step(190)),
        || format!("{e}"),
    );
    t.report("SCR-21");
}

/// A file system holding `files`.
struct Fake(Vec<PathBuf>);

impl FileSystem for Fake {
    fn is_file(&self, path: &Path) -> bool {
        self.0.iter().any(|p| p == path)
    }
}

fn x(s: &str) -> Vec<u8> {
    encode_text(s)
}

#[test]
fn sch05_sources() {
    let mut t = Tally::default();
    // X06 and the §2.2 examples, byte for byte.
    let x06 = hex("00000001 04 3C33363F 05 4132DBDA3E29DA 09 3E2922743C372A6B68");
    let rel = SourcePath::parse("file:../ds/dsx.fmp12");
    let got = parse_paths(&x06);
    t.check(
        "X06",
        got.as_deref() == Some(std::slice::from_ref(&rel))
            && encode_paths(std::slice::from_ref(&rel)) == Some(x06.clone())
            && rel.display() == "file:../ds/dsx.fmp12",
        || format!("{got:?}"),
    );
    let two = [
        hex("00000002 04"),
        x("file"),
        hex("00 06"),
        x("absent"),
        hex("04"),
        x("file"),
        hex("00 03"),
        x("dsx"),
    ]
    .concat();
    let lines = vec![SourcePath::file("absent"), SourcePath::file("dsx")];
    t.check(
        "§2.2 two lines",
        encode_paths(&lines) == Some(two.clone()) && parse_paths(&two) == Some(lines),
        String::new,
    );
    let var = [hex("00000001 00 00 08"), x("$$chemin")].concat();
    let v = SourcePath::parse("$$chemin");
    t.check(
        "§2.2 variable",
        encode_paths(std::slice::from_ref(&v)) == Some(var.clone())
            && parse_paths(&var) == Some(vec![v.clone()])
            && v.is_variable()
            && v.display() == "$$chemin",
        String::new,
    );
    let mac_dir: Vec<u8> = hex("1B68 80 566F6C 80 646972 80")
        .iter()
        .map(|b| b ^ 0x5A)
        .collect();
    let mac = [
        hex("00000001 07"),
        x("filemac"),
        hex("09"),
        mac_dir,
        hex("09"),
        x("dsx.fmp12"),
    ]
    .concat();
    let m = SourcePath::parse("filemac:/Vol/dir/dsx.fmp12");
    t.check(
        "§2.2 filemac",
        encode_paths(std::slice::from_ref(&m)) == Some(mac.clone())
            && parse_paths(&mac) == Some(vec![m.clone()])
            && m.display() == "filemac:/Vol/dir/dsx.fmp12",
        || {
            format!(
                "{:?}",
                encode_paths(std::slice::from_ref(&m)).map(|b| h(&b))
            )
        },
    );
    let w = SourcePath::parse("filewin:/C:/a/ds/dsx.fmp12");
    t.check(
        "§2.2 filewin",
        w.dir.starts_with("\u{E000}C:\u{E000}")
            && parse_paths(&encode_paths(std::slice::from_ref(&w)).unwrap_or_default())
                == Some(vec![w]),
        String::new,
    );

    // §2.4: a file `ds` whose folder holds `dsx.fmp12` only.
    let (mut f, _, _) = file();
    let p = SourcePath::parse;
    let mut src =
        |name: &str, lines: Vec<SourcePath>| ok(add_source(&mut f, name, &lines, WHO, lay()));
    let vlx = src("vlx", vec![p("file:vlx")]);
    let multi = src("multi", vec![p("file:absent"), p("file:dsx")]);
    let abs = src("abs", vec![p("filewin:/C:/a/ds/dsx.fmp12")]);
    let relp = src("rel", vec![p("file:../ds/dsx.fmp12")]);
    let varp = src("var", vec![p("$$chemin")]);
    let macp = src("mac", vec![p("filemac:/Vol/dir/dsx.fmp12")]);
    t.check("§3 multi is source 2", multi == 2, || format!("{multi}"));
    let ids = scripts(
        &mut f,
        vec![
            captured(open_file(multi, true)),
            captured(close_file(multi)),
            captured(open_file(vlx, true)),
            captured(open_file(varp, true)),
            captured(open_file(macp, true)),
            captured(open_file(multi, false)),
            captured(new_window_with(
                Some(c("dsb")),
                geo("400", "600", "50", "70"),
            )),
            captured(select_window(Target::named(c("dsx")))),
        ],
    );
    let mut rt = ok(Runtime::new(f, lay(), T));
    rt.path = PathBuf::from("base/ds/ds.fmp12");
    rt.fs = Box::new(Fake(vec![
        PathBuf::from("base/ds/dsx.fmp12"),
        PathBuf::from("C:/a/ds/dsx.fmp12"),
    ]));
    let e = run(&mut rt, ids[0]);
    let (db, wn) = (rt.database_names().join(","), names(&rt));
    let hidden = rt.other_windows().is_empty();
    t.check(
        "X01",
        e == 0 && db == "ds,dsx" && wn == "ds" && hidden,
        || format!("{e} {db} {wn}"),
    );
    let e = run(&mut rt, ids[1]);
    let db = rt.database_names().join(",");
    t.check("X02", e == 0 && db == "ds", || format!("{e} {db}"));
    // v1.2 X10/X11: « masqué » off: a window `dsx`, the script's window
    // stays `ds` (the `WindowNames` argument rules are cal01's).
    let e = run(&mut rt, ids[5]);
    let ow = rt.other_windows();
    t.check(
        "X10 window opened, script stays",
        e == 0 && names(&rt) == "ds" && ow == [("dsx".to_string(), "dsx".to_string())],
        || format!("{e} {} {ow:?}", names(&rt)),
    );
    // v1.4 X13: the stacking order across files, front first; Select
    // Window on the other file's window leaves the script in its own.
    let stack = |rt: &Runtime| {
        let all = rt.all_windows("ds");
        let v: Vec<&str> = all.iter().map(|(_, w)| w.as_str()).collect();
        v.join(",")
    };
    t.check("X13 after Open File", stack(&rt) == "dsx,ds", || stack(&rt));
    let e = run(&mut rt, ids[6]);
    t.check(
        "X13 after New Window",
        e == 0 && stack(&rt) == "dsb,dsx,ds" && names(&rt) == "dsb,ds",
        || format!("{e} {}", stack(&rt)),
    );
    let e = run(&mut rt, ids[7]);
    t.check(
        "X13 after Select Window [dsx]",
        e == 0 && stack(&rt) == "dsx,dsb,ds" && rt.name_of(rt.window()) == "dsb",
        || format!("{e} {}", stack(&rt)),
    );
    let e = run(&mut rt, ids[1]);
    t.check(
        "X10/X12 Close File removes the window",
        e == 0 && rt.other_windows().is_empty() && stack(&rt) == "dsb,ds",
        || format!("{e} {}", stack(&rt)),
    );
    let e = run(&mut rt, ids[2]);
    t.check("X03", e == 100 && rt.open_files.is_empty(), || {
        format!("{e}")
    });
    rt.set_variable("$$chemin", 1, Value::Text(String::new()));
    let e = run(&mut rt, ids[3]);
    t.check("X04", e == 802, || format!("{e}"));
    let e = run(&mut rt, ids[4]);
    t.check("X05", e == 100, || format!("{e}"));
    // SEC-06: the check gates Open File through a source.
    let seen = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
    let s2 = seen.clone();
    rt.check_reference = Some(Box::new(move |p: &Path, capture: bool| {
        s2.borrow_mut().push((p.to_path_buf(), capture));
        Err(825)
    }));
    let e = run(&mut rt, ids[0]);
    t.check(
        "SEC-06 hook",
        e == 825
            && rt.open_files.is_empty()
            && *seen.borrow() == vec![(PathBuf::from("base/ds/dsx.fmp12"), true)],
        || format!("{e} {:?}", seen.borrow()),
    );
    rt.check_reference = None;
    let dsx = Ok(PathBuf::from("base/ds/dsx.fmp12"));
    t.check(
        "§2.4 abs",
        rt.resolve_source(abs) == Ok(PathBuf::from("C:/a/ds/dsx.fmp12")),
        || format!("{:?}", rt.resolve_source(abs)),
    );
    t.check("§2.4 rel", rt.resolve_source(relp) == dsx, || {
        format!("{:?}", rt.resolve_source(relp))
    });
    rt.set_variable("$$chemin", 1, Value::Text("file:dsx".into()));
    t.check(
        "§2.4 var file:dsx",
        rt.resolve_source(varp) == dsx,
        String::new,
    );
    rt.set_variable("$$chemin", 1, Value::Text("file:absent".into()));
    t.check(
        "§2.4 var file:absent",
        rt.resolve_source(varp) == Err(100),
        String::new,
    );

    // §2.3 v1.1: the source in 05/<step> key 20, flags 0010 / 0110.
    let file = &rt.file;
    let k = item(file, step_key(ids[0], 2, &[&[0x20]]));
    let read = ok(read_scripts(file));
    let (o, cl) = (&read[&ids[0]].steps[1], &read[&ids[1]].steps[1]);
    t.check(
        "§2.3 source reference",
        k == Some(hex("0102"))
            && o.source == Some(2)
            && o.reference.is_none()
            && tail(o) == "0021 00000000 0110"
            && tail(cl) == "0022 00000000 0010"
            && tail(&open_file(2, false)).ends_with("0010"),
        || format!("{k:?} {} {}", tail(o), tail(cl)),
    );
    t.report("SCH-05");
}

/// SCR-16 v1.1: W09 (the five Adjust Window values), W10 (window names
/// without regard to case) and W11 (Close Window on the file's last window
/// closes the file).
#[test]
fn scr16_v11() {
    for n in 1..=5u16 {
        let r = ok(encode_step(&window_option(scripts::ADJUST_WINDOW, n)));
        assert_eq!(h(&r[22..28]), format!("000{n}00000002"), "W09 {n}");
    }
    assert_eq!(fmstore::windows::ADJUST_HIDE, 5);
    let (mut f, _, _) = file();
    let named = |n: &str| Target::named(c(n));
    let ids = scripts(
        &mut f,
        vec![
            vec![
                set_error_capture(true),
                new_window_with(Some(c("Abc")), geo("400", "600", "50", "70")),
            ],
            captured(select_window(named("W"))),
            captured(select_window(named("abc"))),
            captured(select_window(named("ABC "))),
            captured(select_window(named("Ab"))),
            captured(close_window_target(named("ABC"))),
            captured(close_window_target(Target::current())),
        ],
    );
    let mut rt = ok(Runtime::new(f, lay(), T));
    rt.path = PathBuf::from("w.fmp12");
    let got: Vec<String> = ids
        .iter()
        .map(|&id| format!("{}/{}", run(&mut rt, id), names(&rt)))
        .collect();
    assert_eq!(
        got,
        [
            "0/Abc,w",
            "0/w,Abc",
            "0/Abc,w",
            "112/Abc,w",
            "112/Abc,w",
            "0/w",
            "0/w"
        ]
    );
    assert!(rt.file_closed, "W11: the last window closed the file");
}

/// A Show Custom Dialog part with key `10` and/or `03` and/or a name.
fn dpart(k10: Option<&str>, k03: Option<u8>, name: Option<&str>) -> scripts::Part {
    scripts::Part {
        k10: k10.map(hex),
        k03: k03.map(|b| vec![b]),
        name: name.map(String::from),
        ..scripts::Part::default()
    }
}

/// SCR-21 v1.1 §2.3.1 (D05, D06): the three input fields, variable
/// targets and « mot de passe », decoded from the spec's bytes, then
/// written and read back through a file.
#[test]
fn scr21_v11_inputs() {
    let mut t = Tally::default();
    let fr = |field| FieldRef {
        occurrence: 1_065_089,
        field,
    };
    let field = |f| InputTarget::Field(fr(f));
    let var = |v: &str| InputTarget::Variable(v.into());
    let shape = |d: &CustomDialog| {
        d.inputs
            .iter()
            .map(|i| i.as_ref().map(|i| (i.target.clone(), i.password)))
            .collect::<Vec<_>>()
    };
    // D05: `sE` (162), `sC` (164, password), `sK` (165).
    let mut d05 = ok(decode_steps(&hex(
        "02010100 0000 0403D000017F03028022 3CA2 0001 0057 00000000 4005",
    )))
    .remove(0);
    d05.parts = BTreeMap::from([
        (0, dpart(None, Some(0), None)),
        (
            1,
            dpart(Some("0403D000017F03028024 3CA2 0001"), Some(1), None),
        ),
        (
            2,
            dpart(Some("0403D000017F03028025 3CA2 0001"), Some(0), None),
        ),
        (3, dpart(None, Some(1), None)),
        (4, dpart(None, Some(0), None)),
        (5, dpart(None, Some(0), None)),
    ]);
    let got = custom_dialog_of(&d05);
    t.check(
        "D05 decoded",
        shape(&got)
            == [
                Some((field(162), false)),
                Some((field(164), true)),
                Some((field(165), false)),
            ]
            && got
                .buttons
                .iter()
                .map(|b| b.as_ref().map(|b| b.commit))
                .collect::<Vec<_>>()
                == [Some(true), Some(false), Some(false)],
        || format!("{got:?}"),
    );
    // D06: `$v1` (password), `sC`, `$$g3`.
    let mut d06 = ok(decode_steps(&hex(
        "02010100 0000 02010000FB7F02012000 3CA2 0001 0057 00000000 4005",
    )))
    .remove(0);
    d06.parts = BTreeMap::from([
        (0, dpart(None, Some(1), None)),
        (
            1,
            dpart(Some("0403D000017F03028024 3CA2 0001"), Some(0), None),
        ),
        (
            2,
            dpart(Some("020100000 17F02012000 3CA2 0001"), Some(0), None),
        ),
        (0x20, dpart(None, None, Some("$v1"))),
        (0x22, dpart(None, None, Some("$$g3"))),
    ]);
    let got = custom_dialog_of(&d06);
    t.check(
        "D06 decoded",
        shape(&got)
            == [
                Some((var("$v1"), true)),
                Some((field(164), false)),
                Some((var("$$g3"), false)),
            ],
        || format!("{got:?}"),
    );
    // Written by `show_custom_dialog`, stored, read back.
    let (mut f, fe, _) = file();
    let mk = |f: &mut Vec<u8>, n: &str| {
        let (id, _) = ok(create_field(
            f,
            T,
            n,
            &NewField::standard(DataType::Text),
            WHO,
            lay(),
        ));
        InputTarget::Field(FieldRef {
            occurrence: fe.occurrence,
            field: id,
        })
    };
    let (sc, sk) = (mk(&mut f, "sC"), mk(&mut f, "sK"));
    let input = |target, password, label: &str| {
        Some(DialogInput {
            target,
            label: Some(c(&format!("\"{label}\""))),
            password,
        })
    };
    let b = |text: &str, commit| {
        Some(DialogButton {
            text: text.into(),
            label: Some(c(&format!("\"{text}\""))),
            commit,
        })
    };
    let buttons = [b("OK", true), b("Annuler", false), None];
    let dialogs = [
        CustomDialog {
            inputs: [
                input(InputTarget::Field(fe), false, "a"),
                input(sc.clone(), true, "b"),
                input(sk, false, "c"),
            ],
            buttons: buttons.clone(),
            ..CustomDialog::default()
        },
        CustomDialog {
            inputs: [
                input(var("$v1"), true, "a"),
                input(sc, false, "b"),
                input(var("$$g3"), false, "c"),
            ],
            buttons,
            ..CustomDialog::default()
        },
    ];
    let steps: Vec<Step> = dialogs.iter().cloned().map(show_custom_dialog).collect();
    let id = scripts(&mut f, vec![steps.clone()])[0];
    let back = &ok(read_scripts(&f))[&id].steps;
    let k = |step: u32, part: u8, key: u8| item(&f, step_key(id, step, &[&[0, part], &[key]]));
    let k03: Vec<_> = (0..6).map(|p| k(1, p, 3).map(|v| h(&v))).collect();
    let rec = ok(encode_step(&back[1]));
    t.check(
        "D05 stored: key 03 of parts 0000–0005, key 10, round trip",
        k03 == [
            Some("00"),
            Some("01"),
            Some("00"),
            Some("01"),
            Some("00"),
            None,
        ]
        .map(|x| x.map(String::from))
            && k(1, 1, 0x10).is_some_and(|v| v.len() == 14 && v[12..] == [0, 1])
            && k(1, 0, 0x10).is_none()
            && custom_dialog_of(&back[0]) == dialogs[0],
        || format!("{k03:?} {:?}", custom_dialog_of(&back[0])),
    );
    t.check(
        "D06 stored: variable reference, names in parts 0020 / 0022",
        rec[6..9] == [2, 1, 0]
            && rec[12..15] == [2, 1, 0x20]
            && k(2, 0x20, 1) == Some(encode_text("$v1"))
            && k(2, 0x22, 1) == Some(encode_text("$$g3"))
            && k(2, 2, 0x10).is_some_and(|v| v[..3] == [2, 1, 0] && v[6..9] == [2, 1, 0x20])
            && k(2, 0, 3) == Some(vec![1])
            && custom_dialog_of(&back[1]) == dialogs[1],
        || format!("{} {:?}", h(&rec), custom_dialog_of(&back[1])),
    );
    t.report("SCR-21 v1.1");
}

/// SCR-16 v1.4 §2.4.1 (W20, W21): Go to Related Record [new window]
/// stores the style value in part `0000` key `03`, beside the occurrence
/// (key `11`); never set, no key `03`. §2.5.1 (W22, W23): the option of
/// Arrange All Windows and Scroll Window in bytes 22–23 with flags
/// `0002`; a new step 0 and `0000`.
#[test]
fn scr16_v14() {
    use fmstore::scripts::{
        ARRANGE_ALL_WINDOWS, Related, SCROLL_WINDOW, go_to_related_record, related_of,
    };
    let mut t = Tally::default();
    let (mut f, fr, _) = file();
    let gtrr = |style| {
        go_to_related_record(Related {
            table: fr.occurrence,
            new_window: true,
            style,
            ..Related::default()
        })
    };
    let steps = vec![gtrr(Some(0x4027_0602)), gtrr(Some(0xC011_0010)), gtrr(None)];
    let id = scripts(&mut f, vec![steps])[0];
    let back = &ok(read_scripts(&f))[&id].steps;
    let k = |step: u32, key: u8| item(&f, step_key(id, step, &[&[0, 0], &[key]])).map(|v| h(&v));
    t.check(
        "W20 Document / Card in part 0000 key 03, occurrence in key 11",
        k(1, 3).as_deref() == Some("40270602")
            && k(2, 3).as_deref() == Some("C0110010")
            && k(1, 0x11).is_some()
            && related_of(&back[0]).style == Some(0x4027_0602)
            && related_of(&back[1]).style == Some(0xC011_0010),
        || format!("{:?} {:?}", k(1, 3), k(2, 3)),
    );
    t.check(
        "W21 never set: no key 03",
        k(3, 3).is_none() && related_of(&back[2]).style.is_none() && k(3, 0x11).is_some(),
        || format!("{:?}", k(3, 3)),
    );
    for (code, n, id) in [(ARRANGE_ALL_WINDOWS, 4, "W22"), (SCROLL_WINDOW, 5, "W23")] {
        let mut got = vec![tail(&empty_step(code))];
        got.extend((1..=n).map(|p| tail(&window_option(code, p))));
        let want: Vec<String> = std::iter::once(format!("{code:04X} 00000000 0000"))
            .chain((1..=n).map(|p| format!("{code:04X} {p:04X}0000 0002")))
            .collect();
        t.check(id, got == want, || format!("{got:?}"));
    }
    t.report("SCR-16 v1.4");
}
