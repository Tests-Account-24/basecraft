//! SCR-02 §3 (V01–V03), SCR-03 §3 (A01–G01), REC-07 v1.1 (X16–X18 and
//! `reverts_on_error`) and SCR-05 E01, run through [`fmstore::runtime`]
//! on a synthetic `er`-like file: table `fnd`, 65 records, `t` (record 5
//! `marié`), the calculation `id`, `vR` (range 1–10, « always », no
//! override), `vU` (unique, « always », no override) and the serial `sN`.
//!
//! The test [`Calc`] is a table: each formula's source text maps to a
//! closure over the [`Runtime`]; a quoted literal or a bare number is its
//! own value; `LOG label` appends `label=Get ( LastError );` to `$$L`.
//! A failing find (find mode, Set Field, Perform Find) is one *Exécuter
//! la recherche* step that [`Calc::step`] answers with 401; record and
//! window steps are the runtime's own (SCR-14). Run with `--nocapture` for
//! the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::HashMap;

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, Kind, NewField, SideKeys, create_calc_field, create_field};
use fmstore::header::Header;
use fmstore::occurrences::read_occurrences;
use fmstore::options::Options;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, RecordError, create_record, next_serial_value, record_ids};
use fmstore::runtime::{
    Calc, NO_RECORDS, Runtime, commit_transaction, open_transaction, set_revert_on_error,
};
use fmstore::scripts::{
    self, FieldRef, GoTo, PERFORM_FIND, ScriptDef, Step, close_window, commit_records,
    create_script, else_, else_if, end_if, end_loop, exit_loop_if, exit_script, go_to_layout,
    go_to_record, halt_script, if_, link_branches, loop_, new_record, new_window, open_record,
    perform_find, perform_script, replace_steps, revert_record, set_error_capture, set_field,
    set_next_serial, set_variable,
};
use fmstore::tables::{Author, create_table};
use fmstore::transactions::reverts_on_error;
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

fn sv(name: &str, src: &str) -> Step {
    set_variable(name, c(src), c("1"))
}

fn log(label: &str) -> Step {
    sv("$$L", &format!("LOG {label}"))
}

fn go(n: u32) -> Step {
    go_to_record(GoTo::ByCalc(c(&n.to_string())))
}

fn text(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        v => v.to_text(fmlocale::fr_fr()),
    }
}

fn t(s: impl Into<String>) -> Value {
    Value::Text(s.into())
}

type Fun = fn(&mut Runtime) -> Value;

/// The formula table.
struct Table(HashMap<&'static str, Fun>);

impl Table {
    fn new() -> Self {
        let mut m: HashMap<&'static str, Fun> = HashMap::new();
        m.insert(
            r#"Get ( ScriptParameter ) & "|" & Get ( ScriptName ) & "|" & $loc & "|" & $$g & "|" & Get ( ScriptResult )"#,
            |rt| {
                t(format!(
                    "{}|{}|{}|{}|{}",
                    text(&rt.script_parameter()),
                    rt.script_name(),
                    text(&rt.variable("$loc", 1)),
                    text(&rt.variable("$$g", 1)),
                    text(&rt.script_result())
                ))
            },
        );
        m.insert(
            r#"$loc & "|" & Get ( ScriptResult ) & "|" & $$g & "|" & Get ( ScriptName ) & "|" & Get ( ScriptParameter ) & "|" & $$afterExit"#,
            |rt| {
                t(format!(
                    "{}|{}|{}|{}|{}|{}",
                    text(&rt.variable("$loc", 1)),
                    text(&rt.script_result()),
                    text(&rt.variable("$$g", 1)),
                    rt.script_name(),
                    text(&rt.script_parameter()),
                    text(&rt.variable("$$afterExit", 1))
                ))
            },
        );
        m.insert(r#"Get ( ScriptResult ) & "||" & $$inB"#, |rt| {
            t(format!(
                "{}||{}",
                text(&rt.script_result()),
                text(&rt.variable("$$inB", 1))
            ))
        });
        m.insert(r#"Get ( LayoutName ) & "|" & Get ( LastError )"#, |rt| {
            let name = match rt.window().layout {
                Some(1) => "fnd",
                _ => "",
            };
            t(format!("{name}|{}", rt.last_error()))
        });
        m.insert("$$n + 1", |rt| {
            let n: i64 = text(&rt.variable("$$n", 1)).parse().unwrap_or(0);
            t((n + 1).to_string())
        });
        m.insert("$$n < 100000", |rt| {
            let n: i64 = text(&rt.variable("$$n", 1)).parse().unwrap_or(0);
            t(if n < 100000 { "1" } else { "0" })
        });
        m.insert(r#"$$n & "|" & Get ( LastError )"#, |rt| {
            t(format!(
                "{}|{}",
                text(&rt.variable("$$n", 1)),
                rt.last_error()
            ))
        });
        m.insert("Get ( LastError )", |rt| t(rt.last_error().to_string()));
        m.insert("Get ( TransactionOpenState )", |rt| {
            t(rt.transaction_open_state().to_string())
        });
        Table(m)
    }
}

impl Calc for Table {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let src = String::from_utf8_lossy(&f.source).into_owned();
        if let Some(g) = self.0.get(src.as_str()) {
            return Ok(g(rt));
        }
        // SCR-03 v1.2 §2.5: a condition that fails to evaluate.
        if src == r#"Evaluate ( "1+" )"# {
            return Err(1204);
        }
        if let Some(label) = src.strip_prefix("LOG ") {
            let l = text(&rt.variable("$$L", 1));
            return Ok(t(format!("{l}{label}={};", rt.last_error())));
        }
        Ok(t(src.trim_matches('"')))
    }
    fn text(&self, v: &Value) -> String {
        text(v)
    }
    fn truth(&self, v: &Value) -> bool {
        let s = text(v);
        !s.is_empty() && s != "0"
    }
    fn step(&mut self, step: &Step, _rt: &mut Runtime) -> Result<Option<u16>, RecordError> {
        Ok((step.code == PERFORM_FIND).then_some(NO_RECORDS))
    }
}

/// The file and its field references.
struct Er {
    f: Vec<u8>,
    fr: HashMap<&'static str, FieldRef>,
}

impl Er {
    fn new() -> Self {
        let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
        ok(create_table(&mut f, "fnd", WHO, lay()));
        let occ = ok(read_occurrences(&f))
            .into_iter()
            .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("no occurrence"));
        let mut ids = HashMap::new();
        let mut add = |name: &'static str, spec: NewField| {
            let id = ok(create_field(&mut f, T, name, &spec, WHO, lay())).0;
            ids.insert(name, id);
        };
        add("t", NewField::standard(DataType::Text));
        let always = Options::PLAIN
            .with_validate_always(true)
            .with_no_override(true);
        add(
            "vR",
            NewField {
                options: always.with_in_range(true),
                side: SideKeys {
                    range_low: Some("1".into()),
                    range_high: Some("10".into()),
                    ..SideKeys::default()
                },
                ..NewField::standard(DataType::Number)
            },
        );
        add(
            "vU",
            NewField {
                options: always.with_unique(true),
                ..NewField::standard(DataType::Text)
            },
        );
        add(
            "sN",
            NewField {
                options: Options::PLAIN
                    .with_serial_on_create(true)
                    .with_serial_increment(1),
                ..NewField::standard(DataType::Number)
            },
        );
        let calc = NewField {
            kind: Kind::Calculation,
            ..NewField::standard(DataType::Number)
        };
        let id = ok(create_calc_field(&mut f, T, "id", &calc, &[], WHO, lay())).0;
        ids.insert("id", id);
        let info = ok(FieldInfo::from_catalog(&f, T));
        let tf = ok(u16::try_from(ids["t"]));
        for i in 1..=65u32 {
            let mut r = Record::default();
            let v = if i == 5 {
                "marié".into()
            } else {
                format!("nom {i}")
            };
            r.fields.entry(tf).or_default().insert(1, v);
            ok(create_record(&mut f, T, &r, &info, lay()));
        }
        let fr = ids
            .into_iter()
            .map(|(n, field)| {
                (
                    n,
                    FieldRef {
                        occurrence: occ,
                        field,
                    },
                )
            })
            .collect();
        Er { f, fr }
    }

    fn script(&mut self, name: &str, mut steps: Vec<Step>) -> u32 {
        link_branches(&mut steps);
        let def = ScriptDef {
            name: name.into(),
            in_menu: true,
            full_access: false,
            steps,
        };
        ok(create_script(&mut self.f, &def, None, WHO, lay()))
    }

    fn set(&self, field: &str, src: &str) -> Step {
        set_field(self.fr[field], c(src))
    }

    fn runtime(self) -> Runtime {
        ok(Runtime::new(self.f, lay(), T))
    }
}

fn var(rt: &Runtime, n: &str) -> String {
    text(&rt.variable(n, 1))
}

fn run(rt: &mut Runtime, id: u32) {
    rt.set_variable("$$L", 1, Value::empty());
    ok(rt.run(id, Value::empty(), &mut Table::new()));
}

fn n(rt: &Runtime) -> usize {
    ok(record_ids(&rt.file, T)).len()
}

#[test]
fn scr02_call_stack() {
    let mut tally = Tally::default();
    let mut er = Er::new();
    let cb = er.script(
        "cB",
        vec![
            sv(
                "$$inB",
                r#"Get ( ScriptParameter ) & "|" & Get ( ScriptName ) & "|" & $loc & "|" & $$g & "|" & Get ( ScriptResult )"#,
            ),
            sv("$$g", r#""G2""#),
            sv("$loc", r#""B""#),
            exit_script(Some(c(r#""rB""#))),
            sv("$$afterExit", r#""yes""#),
        ],
    );
    let ca = er.script(
        "cA",
        vec![
            sv("$loc", r#""A""#),
            sv("$$g", r#""G1""#),
            perform_script(cb, Some(c(r#""p1""#))),
            sv(
                "$$R",
                r#"$loc & "|" & Get ( ScriptResult ) & "|" & $$g & "|" & Get ( ScriptName ) & "|" & Get ( ScriptParameter ) & "|" & $$afterExit"#,
            ),
        ],
    );
    let cd = er.script(
        "cD",
        vec![
            sv("$$d1", r#""D""#),
            halt_script(),
            sv("$$d2", r#""after halt""#),
        ],
    );
    let cc = er.script(
        "cC",
        vec![
            sv("$$c", r#""c1""#),
            perform_script(cd, None),
            sv("$$c", r#""c2""#),
        ],
    );
    // v1.1.2 §2.7: without *Fin de script*, `cB`'s result stays.
    let quiet = er.script("cQ", vec![sv("$$q", r#""D""#)]);
    let ce = er.script(
        "cE",
        vec![
            perform_script(cb, None),
            perform_script(quiet, None),
            sv("$$R2", r#"Get ( ScriptResult ) & "||" & $$inB"#),
        ],
    );
    let cf = er.script(
        "cF",
        vec![
            go_to_layout(1),
            sv("$$R3", r#"Get ( LayoutName ) & "|" & Get ( LastError )"#),
        ],
    );
    let cg = er.script("cG", vec![]);
    let cg_steps = {
        let mut s = vec![
            sv("$$n", "$$n + 1"),
            if_(c("$$n < 100000")),
            perform_script(cg, None),
            end_if(),
        ];
        link_branches(&mut s);
        s
    };
    ok(replace_steps(&mut er.f, cg, &cg_steps, WHO, lay()));
    let cgo = er.script(
        "cGo",
        vec![
            set_error_capture(true),
            sv("$$n", "0"),
            perform_script(cg, None),
            sv("$$R4", r#"$$n & "|" & Get ( LastError )"#),
        ],
    );
    let mut disabled = sv("$$dis", r#""ran""#);
    disabled.enabled = false;
    let cx = er.script("cX", vec![disabled, sv("$$dis2", r#""ran""#)]);
    let mut rt = er.runtime();

    for id in [ca, cc, ce, cf] {
        run(&mut rt, id);
    }
    let got = [
        var(&rt, "$$R"),
        var(&rt, "$$inB"),
        format!(
            "c={} d1={} d2={}",
            var(&rt, "$$c"),
            var(&rt, "$$d1"),
            var(&rt, "$$d2")
        ),
        var(&rt, "$$R2"),
        var(&rt, "$$R3"),
        format!("g={} loc={}", var(&rt, "$$g"), var(&rt, "$loc")),
    ]
    .join("##");
    tally.check(
        "V01",
        got == "A|rB|G2|cA||##|cB||G2|##c=c1 d1=D d2=##rB|||cB||G2|##fnd|0##g=G2 loc=",
        || got.clone(),
    );

    run(&mut rt, ca);
    let got = format!(
        "{}##{}##after={}##res={} sn={}",
        var(&rt, "$$inB"),
        var(&rt, "$$R"),
        var(&rt, "$$afterExit"),
        text(&rt.script_result()),
        rt.script_name()
    );
    tally.check(
        "V02",
        got == "p1|cB||G1|##A|rB|G2|cA||##after=##res= sn=" && rt.depth() == 0,
        || got.clone(),
    );

    run(&mut rt, cgo);
    let got = format!("{} n={}", var(&rt, "$$R4"), var(&rt, "$$n"));
    tally.check("V03", got == "100000|0 n=100000", || got.clone());

    run(&mut rt, cx);
    let got = format!("{}/{}", var(&rt, "$$dis"), var(&rt, "$$dis2"));
    tally.check("disabled step", got == "/ran", || got.clone());

    tally.report("SCR-02");
}

#[test]
fn scr03_errors() {
    let mut tally = Tally::default();
    let mut er = Er::new();
    let g9 = || go(9999);
    let find = perform_find;
    let ea = er.script(
        "eA",
        vec![
            set_error_capture(true),
            g9(),
            log("a"),
            log("b"),
            g9(),
            if_(c("1")),
            log("inIf"),
            end_if(),
            g9(),
            set_error_capture(true),
            log("afterErrCap"),
            g9(),
            commit_records(false),
            log("afterCommit"),
        ],
    );
    let es1 = er.script("eS1", vec![g9()]);
    let es2 = er.script("eS2", vec![g9(), sv("$$x", "1")]);
    let eb = er.script(
        "eB",
        vec![
            set_error_capture(true),
            perform_script(es1, None),
            log("afterS1"),
            perform_script(es2, None),
            log("afterS2"),
            g9(),
            perform_script(es2, None),
            log("afterS2b"),
        ],
    );
    let es3 = er.script("eS3", vec![set_error_capture(true), sv("$$x", "1")]);
    let ec = er.script(
        "eC",
        vec![
            set_error_capture(false),
            perform_script(es3, None),
            g9(),
            log("parentGo"),
        ],
    );
    let es4 = er.script(
        "eS4",
        vec![
            set_error_capture(false),
            g9(),
            sv("$$s4", r#""sub went on""#),
        ],
    );
    let ed = er.script(
        "eD",
        vec![
            set_error_capture(true),
            perform_script(es4, None),
            log("afterS4"),
            g9(),
            log("parentGo"),
        ],
    );
    let ec2 = er.script(
        "eC2",
        vec![
            set_error_capture(false),
            perform_script(es3, None),
            find(),
            log("parentFind"),
        ],
    );
    let es5 = er.script(
        "eS5",
        vec![
            set_error_capture(false),
            find(),
            sv("$$s5", r#""sub went on""#),
        ],
    );
    let ed2 = er.script(
        "eD2",
        vec![
            set_error_capture(true),
            perform_script(es5, None),
            log("afterS5"),
            find(),
            log("parentFind"),
        ],
    );
    let es6 = er.script("eS6", vec![find(), sv("$$s6", "Get ( LastError )")]);
    let eg = er.script(
        "eG",
        vec![
            set_error_capture(true),
            perform_script(es6, None),
            log("afterS6"),
        ],
    );
    // v1.2 H01: the sub-script's failing find shows one alert; the
    // caller reads 401 and shows none.
    let e8s = er.script("e8s", vec![find()]);
    let e8 = er.script(
        "e8",
        vec![
            set_error_capture(false),
            perform_script(e8s, None),
            log("after"),
        ],
    );
    // v1.2 H02: a condition that fails to evaluate (`?`, an evaluation
    // error) is true for If, Else If and Exit Loop If, and leaves
    // `Get ( LastError )`.
    let mut h02 = vec![set_error_capture(true)];
    for (tag, before) in [("E0", sv("$$x", "1")), ("E1", go(9999))] {
        for (c0, cond) in [("e", r#"Evaluate ( "1+" )"#), ("q", r#""?""#)] {
            let k = format!("{tag}{c0}");
            h02.extend([
                before.clone(),
                if_(c(cond)),
                log(&format!("{k}.ifT")),
                else_(),
                log(&format!("{k}.ifF")),
                end_if(),
                log(&format!("{k}.after")),
                before.clone(),
                if_(c("0")),
                else_if(c(cond)),
                log(&format!("{k}.eiT")),
                else_(),
                log(&format!("{k}.eiF")),
                end_if(),
                sv("$$i", "0"),
                loop_(),
                exit_loop_if(c(cond)),
                sv("$$i", "1"),
                end_loop(),
                log(&format!("{k}.loop$$i")),
            ]);
        }
    }
    let h02 = er.script("q7", h02);
    let mut rt = er.runtime();
    let vector = |rt: &mut Runtime, script: u32| {
        let before = rt.alerts.len();
        run(rt, script);
        (var(rt, "$$L"), rt.alerts[before..].to_vec())
    };

    let (got, alerts) = vector(&mut rt, ea);
    let want = "a=101;b=0;inIf=101;afterErrCap=0;afterCommit=0;";
    tally.check("A01", got == want && alerts.is_empty(), || {
        format!("{got} {alerts:?}")
    });

    let (got, alerts) = vector(&mut rt, eb);
    let want = "afterS1=101;afterS2=0;afterS2b=0;";
    tally.check("B01", got == want && alerts.is_empty(), || {
        format!("{got} {alerts:?}")
    });

    let (got, alerts) = vector(&mut rt, ec);
    tally.check("C01", got == "parentGo=101;" && alerts.is_empty(), || {
        format!("{got} {alerts:?}")
    });

    let (got, alerts) = vector(&mut rt, ed);
    let s4 = var(&rt, "$$s4");
    tally.check(
        "D01",
        got == "afterS4=0;parentGo=101;" && s4 == "sub went on" && alerts.is_empty(),
        || format!("{got} {s4} {alerts:?}"),
    );

    let (got, alerts) = vector(&mut rt, ec2);
    tally.check("C02", got == "parentFind=401;" && alerts.is_empty(), || {
        format!("{got} {alerts:?}")
    });

    let (got, alerts) = vector(&mut rt, ed2);
    let s5 = var(&rt, "$$s5");
    let text = "Aucun enregistrement ne correspond à ces critères de recherche.";
    let two = alerts.len() == 2
        && alerts
            .iter()
            .all(|a| a.code == 401 && a.text.as_deref() == Some(text))
        && alerts[0].script == es5
        && alerts[1].script == ed2;
    tally.check(
        "D02",
        got == "afterS5=0;parentFind=401;" && s5 == "sub went on" && two,
        || format!("{got} {s5} {alerts:?}"),
    );

    let (got, alerts) = vector(&mut rt, eg);
    let s6 = var(&rt, "$$s6");
    tally.check(
        "G01",
        got == "afterS6=0;" && s6 == "401" && alerts.is_empty(),
        || format!("{got} {s6} {alerts:?}"),
    );

    // v1.1: capture on in one run does not reach the next one.
    run(&mut rt, es3);
    let on = rt.error_capture();
    rt.set_variable("$$s6", 1, Value::empty());
    let (_, alerts) = vector(&mut rt, es6);
    let s6 = var(&rt, "$$s6");
    tally.check(
        "G02",
        on && s6 == "401"
            && alerts.len() == 1
            && alerts[0].code == 401
            && alerts[0].text.as_deref() == Some(text),
        || format!("{on} {s6} {alerts:?}"),
    );

    let (got, alerts) = vector(&mut rt, e8);
    tally.check(
        "H01",
        got == "after=401;" && alerts.len() == 1 && alerts[0].script == e8s,
        || format!("{got} {alerts:?}"),
    );

    let (got, alerts) = vector(&mut rt, h02);
    let i = var(&rt, "$$i");
    let want = "E0e.ifT=0;E0e.after=0;E0e.eiT=0;E0e.loop$$i=0;E0q.ifT=0;E0q.after=0;E0q.eiT=0;E0q.loop$$i=0;E1e.ifT=101;E1e.after=0;E1e.eiT=101;E1e.loop$$i=0;E1q.ifT=101;E1q.after=0;E1q.eiT=101;E1q.loop$$i=0;";
    tally.check("H02", got == want && i == "0" && alerts.is_empty(), || {
        format!("{got} {i} {alerts:?}")
    });

    tally.report("SCR-03");
}

#[test]
fn rec07_v11_and_scr05() {
    let mut tally = Tally::default();
    tally.check(
        "reverts_on_error",
        reverts_on_error(201)
            && reverts_on_error(301)
            && reverts_on_error(503)
            && !reverts_on_error(101)
            && !reverts_on_error(0),
        String::new,
    );
    let mut er = Er::new();
    let new = new_record;
    let x16 = er.script(
        "X16",
        vec![
            set_error_capture(true),
            go(5),
            open_record(),
            log("open1"),
            new_window(),
            open_record(),
            log("open2"),
            open_transaction(),
            er.set("t", r#""w3""#),
            new(),
            commit_transaction(),
            log("commit"),
            close_window(),
            commit_records(false),
        ],
    );
    let x17 = er.script(
        "X17",
        vec![
            set_error_capture(true),
            open_transaction(),
            new(),
            log("new"),
            er.set("vR", "50"),
            commit_records(false),
            new(),
            commit_transaction(),
            log("commit"),
        ],
    );
    let x18 = er.script(
        "X18",
        vec![
            set_error_capture(true),
            open_transaction(),
            new(),
            log("new"),
            er.set("vR", "50"),
            commit_transaction(),
            log("commit"),
        ],
    );
    let x_no = er.script(
        "Xno",
        vec![
            set_error_capture(true),
            set_revert_on_error(false),
            open_transaction(),
            new(),
            er.set("vR", "50"),
            sv("$$in", "Get ( TransactionOpenState )"),
            commit_transaction(),
            log("commit"),
        ],
    );
    let ee = er.script(
        "eE",
        vec![
            set_error_capture(true),
            go(9999),
            log("goto9999"),
            er.set("id", r#""9""#),
            log("setCalc"),
            new(),
            er.set("vR", "50"),
            log("setRange"),
            commit_records(false),
            log("commitRange"),
            revert_record(false),
            log("revertRec"),
            new(),
            er.set("vU", r#""dup""#),
            commit_records(false),
            log("commitU1"),
            new(),
            er.set("vU", r#""dup""#),
            commit_records(false),
            log("commitU2"),
            revert_record(false),
            log("revertU2"),
            perform_script(9999, None),
            log("performMissing"),
        ],
    );
    let misc = er.script(
        "misc",
        vec![
            go_to_record(GoTo::Last),
            sv("$$last", "Get ( LastError )"),
            go_to_record(GoTo::First),
            set_next_serial(er.fr["sN"], c("100")),
        ],
    );
    let mut rt = er.runtime();
    let rec_t = |rt: &Runtime| {
        ok(rt.window().record.record(&rt.file))
            .fields
            .values()
            .find_map(|r| r.get(&1).filter(|v| v.as_str() == "marié").cloned())
            .unwrap_or_default()
    };

    let n0 = n(&rt);
    run(&mut rt, x16);
    let got = var(&rt, "$$L");
    let kept = rec_t(&rt);
    tally.check(
        "X16",
        got == "open1=0;open2=301;commit=301;"
            && n(&rt) == n0
            && rt.window().record.id == 5
            && kept == "marié",
        || format!("{got} n={} t={kept}", n(&rt)),
    );

    run(&mut rt, x17);
    let got = var(&rt, "$$L");
    tally.check("X17", got == "new=0;commit=503;" && n(&rt) == n0, || {
        format!("{got} n={}", n(&rt))
    });

    run(&mut rt, x18);
    let got = var(&rt, "$$L");
    tally.check("X18", got == "new=0;commit=503;" && n(&rt) == n0, || {
        format!("{got} n={}", n(&rt))
    });

    run(&mut rt, x_no);
    let got = format!("{} in={}", var(&rt, "$$L"), var(&rt, "$$in"));
    tally.check(
        "503 without revert on error",
        got == "commit=0; in=1" && n(&rt) == n0 + 1,
        || format!("{got} n={}", n(&rt)),
    );

    let n1 = n(&rt);
    run(&mut rt, ee);
    let got = var(&rt, "$$L");
    tally.check(
        "SCR-05 E01",
        got == "goto9999=101;setCalc=201;setRange=503;commitRange=0;revertRec=0;\
                commitU1=0;commitU2=504;revertU2=0;performMissing=104;"
            && n(&rt) == n1 + 2,
        || format!("{got} n {n1} → {}", n(&rt)),
    );

    run(&mut rt, misc);
    let first = ok(record_ids(&rt.file, T))[0];
    let next = ok(next_serial_value(&rt.file, T, "sN"));
    tally.check(
        "Go to Record first/last, Set Next Serial Value",
        var(&rt, "$$last") == "0" && rt.window().record.id == first && next == "100",
        || format!("{} {} {next}", var(&rt, "$$last"), rt.window().record.id),
    );

    tally.report("REC-07 v1.1 / SCR-05");
}
