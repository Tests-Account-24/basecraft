//! SCR-04 v1.1 vectors: the stored triggers (§2.5, G06, G07) through
//! [`fmstore::triggers`], and the firing order (§2.2, G01–G05), the
//! False results (§2.4) and the triggers during a script (§2.6) through
//! [`fmstore::runtime`], on a synthetic `trg`: table `fnd` with a text
//! field `n` and three records, layouts `fnd` and `P` (field object `fn`
//! for `n`), the ten layout triggers of `P` and the six of `fn`, all
//! running `LG` with their code as parameter. `LG` appends
//! `code{keystroke|layout|mode|active field|n}` to `$$T` and returns False
//! when the code is in `$$NO` (a comma list). Run with `--nocapture` for
//! the summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, DISPLAY_EDIT, NewKind, Place, add_object, create_layout, field_record,
};
use fmstore::occurrences::{OccDef, create_occurrence, read_occurrences};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, RecordError, create_record};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, FieldRef, GoTo, ScriptDef, Step, commit_records, create_script, enter_browse_mode,
    enter_find_mode, exit_script, go_to_field, go_to_layout, go_to_record, select_window,
    set_error_capture, set_field, set_variable,
};
use fmstore::tables::{Author, create_table, key_number};
use fmstore::tree::{build_items, lookup};
use fmstore::triggers::{self as tr, Trigger, read_triggers, set_triggers, triggers_of};
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;

const LAYOUT_EVENTS: [(u16, &str); 10] = [
    (tr::ON_LAYOUT_ENTER, "LE"),
    (tr::ON_LAYOUT_KEYSTROKE, "LK"),
    (tr::ON_RECORD_LOAD, "RL"),
    (tr::ON_RECORD_COMMIT, "RC"),
    (tr::ON_RECORD_REVERT, "RR"),
    (tr::ON_MODE_ENTER, "ME"),
    (tr::ON_MODE_EXIT, "MX"),
    (tr::ON_LAYOUT_EXIT, "LX"),
    (tr::ON_VIEW_CHANGE, "VC"),
    (tr::ON_LAYOUT_SIZE_CHANGE, "LS"),
];
const OBJECT_EVENTS: [(u16, &str); 6] = [
    (tr::ON_OBJECT_ENTER, "OE"),
    (tr::ON_OBJECT_EXIT, "OX"),
    (tr::ON_OBJECT_MODIFY, "OM"),
    (tr::ON_OBJECT_SAVE, "OS"),
    (tr::ON_OBJECT_KEYSTROKE, "OK"),
    (tr::ON_OBJECT_VALIDATE, "OV"),
];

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

/// The test evaluator (module notes). `P:XX` is `XX`; `MARK` appends `#`
/// to `$$T`; `NEXT` is the next record number.
struct Lg {
    n: u16,
}

impl Lg {
    fn n(&self, rt: &Runtime) -> String {
        rt.window()
            .record
            .record(&rt.file)
            .ok()
            .and_then(|r| r.fields.get(&self.n)?.get(&1).cloned())
            .unwrap_or_default()
    }
}

impl Calc for Lg {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let src = String::from_utf8_lossy(&f.source).into_owned();
        let t = text(&rt.variable("$$T", 1));
        let p = text(&rt.script_parameter());
        let v = |s: String| Ok(Value::Text(s));
        if let Some(code) = src.strip_prefix("P:") {
            return v(code.into());
        }
        match src.as_str() {
            "LOG" => v(format!(
                "{t}{p}{{{}|{}|{}|{}|{}}}",
                rt.trigger_keystroke().replace('\t', "<TAB>"),
                rt.layout_name().unwrap_or_default(),
                rt.window_mode(),
                rt.active_field_name(),
                self.n(rt),
            )),
            "RESULT" => {
                let no = text(&rt.variable("$$NO", 1));
                v(if no.split(',').any(|x| x == p) {
                    "0"
                } else {
                    "1"
                }
                .into())
            }
            "MARK" => v(format!("{t}#")),
            "ERR" => v(rt.last_error().to_string()),
            "NEXT" => v((rt.record_number() + 1).to_string()),
            _ => v(src.trim_matches('"').into()),
        }
    }
    fn text(&self, v: &Value) -> String {
        text(v)
    }
    fn truth(&self, v: &Value) -> bool {
        let s = text(v);
        !s.is_empty() && s != "0"
    }
    fn step(&mut self, _step: &Step, _rt: &mut Runtime) -> Result<Option<u16>, RecordError> {
        Ok(None)
    }
}

struct Trg {
    f: Vec<u8>,
    n: FieldRef,
    fnd: u32,
    p: u32,
    obj: u32,
    lg: u32,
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

fn triggers(events: &[(u16, &str)], lg: u32) -> Vec<Trigger> {
    events
        .iter()
        .map(|&(e, code)| Trigger::new(e, lg, Some(c(&format!("P:{code}")))))
        .collect()
}

fn trg() -> Trg {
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
    for v in ["1", "2", "3"] {
        let mut r = Record::default();
        r.fields
            .entry(ok(u16::try_from(fid)))
            .or_default()
            .insert(1, v.into());
        ok(create_record(&mut f, T, &r, &info, lay()));
    }
    let n = FieldRef {
        occurrence: occ,
        field: fid,
    };
    let mk = |f: &mut Vec<u8>, name: &str| {
        ok(create_layout(
            f,
            name,
            occ,
            NewKind::Form,
            true,
            None,
            WHO,
            lay(),
        ))
    };
    let fnd = mk(&mut f, "fnd");
    let p = mk(&mut f, "P");
    let b = Bounds {
        top: 120.0,
        left: 20.0,
        bottom: 142.0,
        right: 220.0,
    };
    let obj = ok(add_object(
        &mut f,
        p,
        field_record(b, n, DISPLAY_EDIT, None),
        Place::Auto,
        WHO,
        lay(),
    ));
    let lg = script(
        &mut f,
        "LG",
        vec![
            set_variable("$$T", c("LOG"), c("1")),
            exit_script(Some(c("RESULT"))),
        ],
    );
    ok(set_triggers(
        &mut f,
        p,
        None,
        &triggers(&LAYOUT_EVENTS, lg),
        WHO,
        lay(),
    ));
    ok(set_triggers(
        &mut f,
        p,
        Some(obj),
        &triggers(&OBJECT_EVENTS, lg),
        WHO,
        lay(),
    ));
    Trg {
        f,
        n,
        fnd,
        p,
        obj,
        lg,
    }
}

/// `$$T`, cleared.
fn take(rt: &mut Runtime) -> String {
    let t = text(&rt.variable("$$T", 1));
    rt.set_variable("$$T", 1, Value::Text(String::new()));
    t
}

/// The codes of a log, space-separated, `#` markers kept.
fn codes(log: &str) -> String {
    let mut out = vec![];
    let mut depth = 0;
    let mut cur = String::new();
    for ch in log.chars() {
        match ch {
            '{' => depth += 1,
            '}' => depth -= 1,
            '#' if depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                out.push("#".into());
            }
            _ if depth == 0 => cur.push(ch),
            _ => {}
        }
        if ch == '}' && depth == 0 {
            out.push(std::mem::take(&mut cur));
        }
    }
    out.join(" ")
}

/// The `{…}` detail of the `i`-th entry with code `code`.
fn detail(log: &str, code: &str, i: usize) -> String {
    log.match_indices(&format!("{code}{{"))
        .nth(i)
        .and_then(|(at, m)| {
            let rest = &log[at + m.len()..];
            rest.find('}').map(|e| rest[..e].to_string())
        })
        .unwrap_or_default()
}

fn storage(t: &mut Tally, g: &Trg) {
    // G06, G07 and §2.5's example.
    let g06 = hex("0001 0201 09 00000000 01 000000000000");
    let g07 = hex("006A 0201 09 00000000 07 000000000000");
    let oe = Trigger::new(tr::ON_OBJECT_ENTER, 9, None);
    let me = Trigger::new(tr::ON_MODE_ENTER, 9, None);
    t.check(
        "G06 OnObjectEnter, script 9, browse: 16 bytes",
        oe.encode() == g06 && Trigger::decode(&g06, None) == Some(oe.clone()),
        || format!("{:02X?}", oe.encode()),
    );
    t.check(
        "G07 OnModeEnter, script 9, all modes (07)",
        me.encode() == g07 && Trigger::decode(&g07, None) == Some(me.clone()),
        || format!("{:02X?}", me.encode()),
    );
    // v1.2 G08: script 141 is `03 02 800D` (17 bytes); `03 02 80 23` is
    // script 163 in the key-number form, not 32 803.
    let g08 = hex("0001 0302800D 00000000 01 000000000000");
    let p141 = Trigger::new(tr::ON_OBJECT_ENTER, 141, None);
    t.check(
        "G08 script 141: 17 bytes, key-number form (v1.2)",
        p141.encode() == g08 && Trigger::decode(&g08, None) == Some(p141.clone()),
        || format!("{:02X?}", p141.encode()),
    );
    let s163 = hex("0065 03028023 00000000 01 000000000000");
    t.check(
        "§2.5 v1.2: 03 02 80 23 is script 163",
        Trigger::decode(&s163, None).map(|x| x.script) == Some(163),
        || format!("{:?}", Trigger::decode(&s163, None)),
    );
    let odd = hex("0065 0201 09 01020304 05 0A0B0C0D0E0F");
    t.check(
        "§2.5 🔸 bytes 5–8 and 10–15 kept",
        Trigger::decode(&odd, None).map(|x| x.encode()) == Some(odd.clone()),
        || "round trip".into(),
    );
    t.check(
        "malformed entry refused",
        Trigger::decode(&g06[..15], None).is_none()
            && Trigger::decode(&hex("0001 0202 09 00000000 01 000000000000"), None).is_none(),
        || "decode".into(),
    );
    // §2.5 counts, keyed entries, the parameter.
    let lk = key_number(g.p).unwrap_or_default();
    let count = |path: Vec<Vec<u8>>| ok(lookup(&g.f, &path, &[0x04]));
    let lp = vec![vec![4], vec![5], lk.clone(), vec![0x30]];
    let op = vec![
        vec![4],
        vec![5],
        lk.clone(),
        vec![5],
        key_number(g.obj).unwrap_or_default(),
        vec![0x30],
    ];
    t.check(
        "§2.5 layout node 30/04 = 000A",
        count(lp.clone()) == Some(vec![0, 10]),
        || format!("{:02X?}", count(lp.clone())),
    );
    t.check(
        "§2.5 object node 30/04 = 0006",
        count(op.clone()) == Some(vec![0, 6]),
        || format!("{:02X?}", count(op.clone())),
    );
    let mut e = lp.clone();
    e.extend([vec![5], vec![0, 0x65]]);
    let v = ok(lookup(&g.f, &e, &[0x01]));
    let want = Trigger::new(tr::ON_LAYOUT_ENTER, g.lg, None).encode();
    t.check(
        "§2.5 entry 05/0065/01 = OnLayoutEnter",
        v.as_deref() == Some(&want[..]) && want.len() == 16,
        || format!("{v:02X?}"),
    );
    e.push(vec![0x31]);
    let param = ok(lookup(&g.f, &e, &[0x06]));
    t.check(
        "§2.5 parameter 31/{04,05,06}",
        param.as_deref() == Some(b"P:LE".as_slice())
            && ok(lookup(&g.f, &e, &[0x04])) == Some(vec![1, 0]),
        || format!("{param:02X?}"),
    );
    // Round trips.
    let all = ok(read_triggers(&g.f));
    let sorted = |mut v: Vec<Trigger>| {
        v.sort_by_key(|t| t.event);
        v
    };
    t.check(
        "read: 10 layout triggers, 6 object triggers, as written",
        all.len() == 2
            && all.get(&(g.p, None)).cloned().map(sorted)
                == Some(sorted(triggers(&LAYOUT_EVENTS, g.lg)))
            && all.get(&(g.p, Some(g.obj))).cloned().map(sorted)
                == Some(sorted(triggers(&OBJECT_EVENTS, g.lg))),
        || format!("{all:?}"),
    );
    let mut f = g.f.clone();
    let sample = Trigger::new(
        tr::ON_OBJECT_ENTER,
        g.lg,
        Some(scripts::Calc {
            source: vec![],
            exec: hex("13 02 15 1F 00"),
        }),
    );
    ok(set_triggers(
        &mut f,
        g.p,
        Some(g.obj),
        std::slice::from_ref(&sample),
        WHO,
        lay(),
    ));
    let back = ok(triggers_of(&f, g.p, Some(g.obj)));
    t.check(
        "§2.5 parameter \"OE\" = 13 02 15 1F 00, round trip",
        back == [sample.clone()],
        || format!("{back:?}"),
    );
    ok(set_triggers(&mut f, g.p, None, &[], WHO, lay()));
    let left = ok(read_triggers(&f));
    t.check(
        "no trigger: node 30 removed",
        ok(lookup(&f, &lp, &[0x04])).is_none() && !left.contains_key(&(g.p, None)),
        || format!("{left:?}"),
    );
    t.check(
        "unknown object refused",
        set_triggers(&mut f, g.p, Some(999), &[sample], WHO, lay()).is_err(),
        || "set".into(),
    );
}

/// A runtime on layout `P`, record 2, log empty.
fn runtime(g: &Trg, lg: &mut Lg) -> Runtime {
    let mut rt = ok(Runtime::new(g.f.clone(), lay(), T));
    ok(rt.enter_layout(g.p));
    ok(rt.user_go_to_record(2, lg));
    take(&mut rt);
    rt
}

fn order(t: &mut Tally, g: &Trg) {
    let lg = &mut Lg {
        n: ok(u16::try_from(g.n.field)),
    };
    let mut rt = runtime(g, lg);

    ok(rt.user_leave_layout_mode(lg));
    let log = take(&mut rt);
    t.check(
        "§2.2 leave layout mode: ME, RL",
        codes(&log) == "ME RL",
        || log.clone(),
    );

    // G01
    ok(rt.user_click_field(g.obj, lg));
    ok(rt.user_type('7', lg));
    ok(rt.user_tab(lg));
    ok(rt.user_click_outside(lg));
    ok(rt.user_go_to_record(3, lg));
    let log = take(&mut rt);
    t.check(
        "G01 OE OK LK OM OK LK OV OS OX RC RL",
        codes(&log) == "OE OK LK OM OK LK OV OS OX RC RL",
        || log.clone(),
    );
    t.check(
        "G01 details (§2.3)",
        detail(&log, "OE", 0) == "|P|0|n|2"
            && detail(&log, "OK", 0) == "7|P|0|n|2"
            && detail(&log, "LK", 0) == "7|P|0|n|2"
            && detail(&log, "OM", 0) == "|P|0|n|27"
            && detail(&log, "OK", 1) == "<TAB>|P|0|n|27"
            && detail(&log, "LK", 1) == "<TAB>|P|0|n|27"
            && detail(&log, "OX", 0) == "|P|0|n|27"
            && detail(&log, "RC", 0) == "|P|0||27"
            && detail(&log, "RL", 0) == "|P|0||3",
        || log.clone(),
    );

    // G02, then a click outside an unmodified record.
    ok(rt.user_click_field(g.obj, lg));
    ok(rt.user_tab(lg));
    ok(rt.user_click_outside(lg));
    let log = take(&mut rt);
    t.check(
        "G02 OE OK LK OX (no OV, OS); no RC when unmodified",
        codes(&log) == "OE OK LK OX",
        || log.clone(),
    );

    // G03
    ok(rt.user_enter_find_mode(lg));
    ok(rt.enter_browse_mode(lg));
    let log = take(&mut rt);
    t.check(
        "G03 MX ME MX ME RL",
        codes(&log) == "MX ME MX ME RL"
            && detail(&log, "MX", 0).starts_with("|P|0|")
            && detail(&log, "ME", 0).starts_with("|P|1|n|")
            && detail(&log, "MX", 1).starts_with("|P|1||")
            && detail(&log, "ME", 1).starts_with("|P|0|"),
        || log.clone(),
    );

    ok(rt.user_resize(800, 600, lg));
    ok(rt.user_resize(900, 650, lg));
    let log = take(&mut rt);
    t.check("§2.2 resize twice: LS LS", codes(&log) == "LS LS", || {
        log.clone()
    });

    // G04
    ok(rt.user_click_field(g.obj, lg));
    ok(rt.user_type('9', lg));
    ok(rt.user_revert_record(lg));
    let log = take(&mut rt);
    t.check(
        "G04 OE OK LK OM OX RR, value already back",
        codes(&log) == "OE OK LK OM OX RR"
            && detail(&log, "OM", 0).ends_with("|39")
            && detail(&log, "OX", 0) == "|P|0|n|3"
            && detail(&log, "RR", 0) == "|P|0||3"
            && rt.window().record.open_state() == 0,
        || log.clone(),
    );

    // G05
    ok(rt.user_go_to_layout(g.fnd, lg));
    let a = take(&mut rt);
    ok(rt.user_go_to_layout(g.p, lg));
    let b = take(&mut rt);
    t.check(
        "G05 LX on the old layout; LE, RL on the new one",
        codes(&a) == "LX"
            && detail(&a, "LX", 0).starts_with("|P|0||")
            && codes(&b) == "LE RL"
            && detail(&b, "LE", 0).starts_with("|P|0||"),
        || format!("{a} / {b}"),
    );
}

fn refusals(t: &mut Tally, g: &Trg) {
    let lg = &mut Lg {
        n: ok(u16::try_from(g.n.field)),
    };
    let mut rt = runtime(g, lg);
    let no = |rt: &mut Runtime, codes: &str| {
        rt.set_variable("$$NO", 1, Value::Text(codes.into()));
    };
    let state = |rt: &Runtime| {
        (
            rt.active_field_name(),
            rt.window().record.open_state(),
            rt.layout_name().unwrap_or_default(),
            rt.window_mode(),
            lg_n(rt, g),
        )
    };
    let s = |a: &str, st: u8, l: &str, m: u8, v: &str| {
        (a.to_string(), st, l.to_string(), m, v.to_string())
    };

    // OnObjectEnter: no effect.
    no(&mut rt, "OE");
    ok(rt.user_click_field(g.obj, lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 OE false: ignored, field active",
        codes(&log) == "OE" && state(&rt) == s("n", 0, "P", 0, "2"),
        || format!("{log} {:?}", state(&rt)),
    );

    no(&mut rt, "OK");
    let typed = ok(rt.user_type('7', lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 OK false: not typed, no LK, open state 0",
        !typed && codes(&log) == "OK" && state(&rt) == s("n", 0, "P", 0, "2"),
        || format!("{log} {:?}", state(&rt)),
    );

    no(&mut rt, "LK");
    ok(rt.user_type('7', lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 LK false: not typed (OK ran)",
        codes(&log) == "OK LK" && state(&rt) == s("n", 0, "P", 0, "2"),
        || format!("{log} {:?}", state(&rt)),
    );

    no(&mut rt, "OM");
    ok(rt.user_type('4', lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 OM false: ignored, typed",
        codes(&log) == "OK LK OM" && state(&rt) == s("n", 2, "P", 0, "24"),
        || format!("{log} {:?}", state(&rt)),
    );

    no(&mut rt, "OV");
    ok(rt.user_tab(lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 OV false: field stays, no OS/OX, open state 2",
        codes(&log) == "OK LK OV" && state(&rt) == s("n", 2, "P", 0, "24"),
        || format!("{log} {:?}", state(&rt)),
    );

    no(&mut rt, "OS");
    ok(rt.user_tab(lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 OS false: field stays, no OX",
        codes(&log) == "OK LK OV OS" && state(&rt) == s("n", 2, "P", 0, "24"),
        || format!("{log} {:?}", state(&rt)),
    );

    // RC: the field exit runs, the record is not committed.
    no(&mut rt, "RC");
    let done = ok(rt.user_click_outside(lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 RC false: OV OS OX RC, no field, open state 2",
        !done && codes(&log) == "OV OS OX RC" && state(&rt) == s("", 2, "P", 0, "24"),
        || format!("{log} {:?}", state(&rt)),
    );

    // RR: the value is back when OX and RR run; open state 2 after.
    no(&mut rt, "RR");
    ok(rt.user_click_field(g.obj, lg));
    ok(rt.user_revert_record(lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 RR false: OX RR on the reverted value, then open state 2 (🔸)",
        codes(&log) == "OE OX RR"
            && detail(&log, "OX", 0).ends_with("|2")
            && state(&rt) == s("", 2, "P", 0, "2"),
        || format!("{log} {:?}", state(&rt)),
    );
    no(&mut rt, "");
    ok(rt.user_revert_record(lg));
    take(&mut rt);

    // OX: Tab without a change.
    no(&mut rt, "OX");
    ok(rt.user_click_field(g.obj, lg));
    ok(rt.user_tab(lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 OX false: field stays",
        codes(&log) == "OE OK LK OX" && state(&rt) == s("n", 0, "P", 0, "2"),
        || format!("{log} {:?}", state(&rt)),
    );
    no(&mut rt, "");
    ok(rt.user_tab(lg));
    take(&mut rt);

    no(&mut rt, "LX");
    let r = ok(rt.user_go_to_layout(g.fnd, lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 LX false: the layout stays",
        r.is_none() && codes(&log) == "LX" && state(&rt) == s("", 0, "P", 0, "2"),
        || format!("{log} {:?}", state(&rt)),
    );

    no(&mut rt, "MX");
    let r = ok(rt.user_enter_find_mode(lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 MX false: the mode stays (browse)",
        !r && codes(&log) == "MX" && state(&rt) == s("", 0, "P", 0, "2"),
        || format!("{log} {:?}", state(&rt)),
    );

    no(&mut rt, "LE,RL,ME");
    ok(rt.user_go_to_layout(g.fnd, lg));
    ok(rt.user_go_to_layout(g.p, lg));
    ok(rt.user_enter_find_mode(lg));
    let log = take(&mut rt);
    t.check(
        "§2.4 LE, RL, ME false: ignored (layout and mode changed)",
        codes(&log) == "LX LE RL MX ME"
            && rt.layout_name().as_deref() == Some("P")
            && rt.window_mode() == 1,
        || format!("{log} {:?}", state(&rt)),
    );
}

fn lg_n(rt: &Runtime, g: &Trg) -> String {
    Lg {
        n: u16::try_from(g.n.field).unwrap_or(0),
    }
    .n(rt)
}

fn during_script(t: &mut Tally, g: &mut Trg) {
    let mark = || set_variable("$$T", c("MARK"), c("1"));
    let steps = vec![
        go_to_field(Some((g.n, 1)), false, None),
        mark(),
        set_field(g.n, c("9")),
        mark(),
        go_to_record(GoTo::ByCalc(c("NEXT"))),
        mark(),
        go_to_field(Some((g.n, 1)), false, None),
        mark(),
        commit_records(false),
        mark(),
        go_to_layout(g.fnd),
        mark(),
        go_to_layout(g.p),
        mark(),
        enter_find_mode(),
        mark(),
        enter_browse_mode(false),
        mark(),
    ];
    let main = script(&mut g.f, "S", steps);
    let gl = script(&mut g.f, "GL", vec![go_to_layout(g.fnd)]);
    let lg = &mut Lg {
        n: ok(u16::try_from(g.n.field)),
    };
    let mut rt = ok(Runtime::new(g.f.clone(), lay(), T));
    ok(rt.enter_layout(g.p));
    ok(rt.run(main, Value::empty(), lg));
    let log = take(&mut rt);
    let got = codes(&log);
    let want = "OE # # OX RC RL OE # # OX # LX # LE RL # MX ME # MX ME RL #";
    t.check("§2.6 the steps and their triggers", got == want, || {
        format!("{got}\n    {log}")
    });
    t.check(
        "§2.6 Set Field: no OK, OM, OV, OS; RC sees the set value; ME in find with n active",
        detail(&log, "RC", 0) == "|P|0||9"
            && detail(&log, "RL", 0) == "|P|0||2"
            && detail(&log, "ME", 0).starts_with("|P|1|n|"),
        || log.clone(),
    );
    let mut rt = ok(Runtime::new(g.f.clone(), lay(), T));
    ok(rt.enter_layout(g.p));
    rt.set_variable("$$NO", 1, Value::Text("LX".into()));
    ok(rt.run(gl, Value::empty(), lg));
    let log = take(&mut rt);
    t.check(
        "§2.6 a refused trigger stops the step (LX false: Go to Layout stays)",
        codes(&log) == "LX" && rt.layout_name().as_deref() == Some("P") && rt.last_error() == 0,
        || log.clone(),
    );
}

/// v1.2 G09: OnObjectEnter fired by Go to Field runs as a sub-script for
/// errors: its `Get ( LastError )` starts at 0 although the caller's was
/// 112, and the caller then reads the trigger script's last error.
#[test]
fn g09_last_error_around_a_trigger() {
    let g = trg();
    for (ends, want) in [
        (go_to_record(GoTo::ByCalc(c("9999"))), "101"),
        (set_variable("$$x", c("1"), c("1")), "0"),
    ] {
        let mut f = g.f.clone();
        let t1 = script(
            &mut f,
            "T1",
            vec![set_variable("$$in", c("ERR"), c("1")), ends],
        );
        let oe = Trigger::new(tr::ON_OBJECT_ENTER, t1, None);
        ok(set_triggers(&mut f, g.p, Some(g.obj), &[oe], WHO, lay()));
        let caller = script(
            &mut f,
            "C",
            vec![
                set_error_capture(true),
                commit_records(false),
                select_window(scripts::Target::named(c("zz"))),
                set_variable("$$before", c("ERR"), c("1")),
                select_window(scripts::Target::named(c("zz"))),
                go_to_field(Some((g.n, 1)), false, None),
                set_variable("$$after", c("ERR"), c("1")),
            ],
        );
        let lg = &mut Lg {
            n: ok(u16::try_from(g.n.field)),
        };
        let mut rt = ok(Runtime::new(f, lay(), T));
        ok(rt.enter_layout(g.p));
        ok(rt.run(caller, Value::empty(), lg));
        let got = [
            text(&rt.variable("$$before", 1)),
            text(&rt.variable("$$in", 1)),
            text(&rt.variable("$$after", 1)),
        ];
        assert_eq!(got, ["112", "0", want]);
        assert!(rt.error_capture());
    }
}

#[test]
fn scr04_vectors() {
    let mut t = Tally::default();
    let mut g = trg();
    storage(&mut t, &g);
    order(&mut t, &g);
    refusals(&mut t, &g);
    during_script(&mut t, &mut g);
    t.skip("OnViewChange: not seen (🔸 §2.2), not fired");
    t.report("SCR-04");
}

/// FileMaker 26: an occurrence shown for the first time shows every record;
/// a record made joins, last, the sets of the other occurrences and windows
/// that show every record; in a sorted set it follows the current one.
#[test]
fn found_sets_of_two_occurrences() {
    let mut g = trg();
    let def = OccDef::new(0, T);
    let two = ok(create_occurrence(&mut g.f, "two", &def, WHO, lay()));
    let form = NewKind::Form;
    let second = |f: &mut Vec<u8>| create_layout(f, "Q", two, form, true, None, WHO, lay());
    let q = ok(second(&mut g.f));
    let key = fmstore::scripts::SortEntry::new(two, g.n.field, true);
    let sort = scripts::sort_records(Some(vec![key]), false);
    let sort = script(&mut g.f, "Sort", vec![sort]);
    let omit = script(&mut g.f, "Omit", vec![scripts::omit_record()]);
    let lg = &mut Lg { n: 0 };
    let mut rt = ok(Runtime::new(g.f.clone(), lay(), T));
    ok(rt.enter_layout(g.fnd));
    let all = rt.found_ids();
    let [a, b, c] = all[..] else {
        panic!("{all:?}")
    };
    // A find on `fnd`; `Q` shows all, `P`, of the same occurrence, the find.
    ok(rt.run(omit, Value::empty(), lg));
    ok(rt.enter_layout(q));
    assert_eq!((rt.found_ids(), rt.sort_state()), (all.clone(), 0));
    ok(rt.enter_layout(g.p));
    assert_eq!(rt.found_ids(), [b, c]);
    // `Q` sorted, on its second record; one made on `P` joins it last.
    ok(rt.enter_layout(q));
    ok(rt.run(sort, Value::empty(), lg));
    ok(rt.user_go_to_record(2, lg));
    ok(rt.enter_layout(g.p));
    ok(rt.new_record());
    let d = rt.found_ids()[2];
    assert_eq!(rt.found_ids(), [b, c, d]);
    ok(rt.enter_layout(q));
    assert_eq!(rt.found_ids(), [c, b, a, d]);
    assert_eq!((rt.record_number(), rt.sort_state()), (2, 1));
    // Made in a window on the sorted set: after its current record there,
    // last in the window behind; one deleted leaves both, and those kept.
    rt.new_window();
    assert_eq!((rt.record_number(), rt.sort_state()), (2, 1));
    ok(rt.duplicate_record());
    let e = rt.found_ids()[2];
    assert_eq!(rt.found_ids(), [c, b, e, a, d]);
    assert_eq!(rt.sort_state(), 1);
    ok(rt.commit_records());
    ok(rt.delete_record());
    rt.close_window();
    assert_eq!(rt.found_ids(), [c, b, a, d]);
    ok(rt.enter_layout(g.p));
    assert_eq!(rt.found_ids(), [b, c, d]);
}
