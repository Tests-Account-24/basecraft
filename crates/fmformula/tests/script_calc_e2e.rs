//! End to end: a subset of fmstore's runtime vectors (SCR-02 V01–V03,
//! SCR-03 A01–D01, REC-07 X17/X18/X19, SCR-10 C01–C04, SCR-14 W01–W09)
//! with every step formula compiled from text by [`fmformula::compile`]
//! and evaluated by [`ScriptCalc`] over the live runtime, instead of the
//! fake `Calc` of `crates/fmstore/tests`. The expected logs are the
//! fake-Calc tests' own. Plus a related field. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

use std::collections::HashMap;

use cal01::{LocaleElements, Value};
use fmformula::script_calc::{ScriptCalc, file_names};
use fmformula::{NameTable, compile};
use fmstore::fields::{DataType, Kind, NewField, SideKeys, create_calc_field, create_field};
use fmstore::header::Header;
use fmstore::occurrences::read_occurrences;
use fmstore::options::Options;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record, delete_record as drop_record, record_ids};
use fmstore::relations::{Criterion, Op, RelDef, create_relationship};
use fmstore::runtime::Runtime;
use fmstore::scripts::{
    self, FieldRef, GoTo, ScriptDef, Step, commit_records, commit_records_skip_validation,
    commit_transaction, create_script, delete_record, duplicate_record, else_, else_if, end_if,
    end_loop, exit_loop_if, exit_script, go_to_layout, go_to_record, halt_script, if_,
    insert_calculated_result, link_branches, loop_, new_record, open_record, open_transaction,
    perform_script, replace_steps, revert_record, set_error_capture, set_field, set_field_by_name,
    set_revert_on_error, set_variable,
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

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

#[derive(Default)]
struct Tally {
    pass: usize,
    fail: Vec<String>,
}

impl Tally {
    fn check(&mut self, id: &str, good: bool, got: impl FnOnce() -> String) {
        if good {
            self.pass += 1;
        } else {
            self.fail.push(format!("{id}: {}", got()));
        }
    }
    fn report(self, what: &str) {
        println!(
            "{what}: {}/{} pass (real Calc)",
            self.pass,
            self.pass + self.fail.len()
        );
        assert!(self.fail.is_empty(), "{what}: {:#?}", self.fail);
    }
}

/// A synthetic file with table `fnd` and helpers that compile formulas
/// against its names.
struct File {
    f: Vec<u8>,
    fr: HashMap<&'static str, FieldRef>,
    names: NameTable,
}

impl File {
    /// `fnd` with `t`, `vR` (range 1–10, always), `vU` (unique, always)
    /// and the calculation `id`; `n` records (`t`: `values(i)`), the
    /// records past `keep` deleted.
    fn new(n: u32, keep: u32, values: fn(u32) -> String) -> Self {
        let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
        ok(create_table(&mut f, "fnd", WHO, lay()));
        let mut ids = HashMap::new();
        let always = Options::PLAIN
            .with_validate_always(true)
            .with_no_override(true);
        let specs = [
            ("t", NewField::standard(DataType::Text)),
            (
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
            ),
            (
                "vU",
                NewField {
                    options: always.with_unique(true),
                    ..NewField::standard(DataType::Text)
                },
            ),
        ];
        for (name, spec) in specs {
            ids.insert(name, ok(create_field(&mut f, T, name, &spec, WHO, lay())).0);
        }
        let calc = NewField {
            kind: Kind::Calculation,
            ..NewField::standard(DataType::Number)
        };
        ids.insert(
            "id",
            ok(create_calc_field(&mut f, T, "id", &calc, &[], WHO, lay())).0,
        );
        let info = ok(FieldInfo::from_catalog(&f, T));
        let (tf, uf) = (ok(u16::try_from(ids["t"])), ok(u16::try_from(ids["vU"])));
        for i in 1..=n {
            let mut r = Record::default();
            r.fields.entry(tf).or_default().insert(1, values(i));
            if i == 6 {
                r.fields.entry(uf).or_default().insert(1, "dup".into());
            }
            ok(create_record(&mut f, T, &r, &info, lay()));
        }
        for i in keep + 1..=n {
            ok(drop_record(&mut f, T, i, lay()));
        }
        let mut file = File {
            f,
            fr: HashMap::new(),
            names: NameTable::default(),
        };
        let occ = file.occ("fnd");
        file.fr = ids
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
        file.reload();
        file
    }

    fn occ(&self, name: &str) -> u32 {
        ok(read_occurrences(&self.f))
            .into_iter()
            .find(|(_, o)| o.name == name)
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("no occurrence {name}"))
    }

    /// Re-reads the names after a schema change.
    fn reload(&mut self) {
        self.names = ok(file_names(&self.f));
        self.names.context = self.occ("fnd");
    }

    /// A formula, compiled.
    fn c(&self, src: &str) -> scripts::Calc {
        let c = compile(src, loc(), &self.names).unwrap_or_else(|e| panic!("{src}: {e}"));
        scripts::Calc {
            source: c.source,
            exec: c.exec,
        }
    }

    fn sv(&self, name: &str, src: &str) -> Step {
        set_variable(name, self.c(src), self.c("1"))
    }

    /// Appends `label=Get ( LastError );` to `$$L`.
    fn log(&self, label: &str) -> Step {
        self.sv(
            "$$L",
            &format!(r#"$$L & "{label}=" & Get ( LastError ) & ";""#),
        )
    }

    /// `label=LastError/RecordOpenState/RecordID/t;`.
    fn logr(&self, label: &str) -> Step {
        self.sv(
            "$$L",
            &format!(
                r#"$$L & "{label}=" & Get ( LastError ) & "/" & Get ( RecordOpenState ) & "/" & Get ( RecordID ) & "/" & t & ";""#
            ),
        )
    }

    /// `label=LastError/TransactionOpenState;`.
    fn logx(&self, label: &str) -> Step {
        self.sv(
            "$$L",
            &format!(
                r#"$$L & "{label}=" & Get ( LastError ) & "/" & Get ( TransactionOpenState ) & ";""#
            ),
        )
    }

    fn set(&self, field: &str, src: &str) -> Step {
        set_field(self.fr[field], self.c(src))
    }

    fn go(&self, n: u32) -> Step {
        go_to_record(GoTo::ByCalc(self.c(&n.to_string())))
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

    fn runtime(&self) -> Runtime {
        ok(Runtime::new(self.f.clone(), lay(), T))
    }
}

fn er() -> File {
    File::new(65, 65, |i| {
        if i == 5 {
            "marié".into()
        } else {
            format!("nom {i}")
        }
    })
}

fn rec14() -> File {
    File::new(96, 69, |i| match i {
        1 => String::new(),
        2 => "Jean Dupont".into(),
        3 => "jean-pierre Martin".into(),
        4 => "Marie".into(),
        5 => "marié".into(),
        _ => format!("nom {i}"),
    })
}

fn var(rt: &Runtime, n: &str) -> String {
    rt.variable(n, 1).to_text(loc())
}

fn run(rt: &mut Runtime, id: u32) {
    rt.set_variable("$$L", 1, Value::empty());
    ok(rt.run(id, Value::empty(), &mut ScriptCalc::new(loc(), "gt")));
}

fn count(rt: &Runtime) -> usize {
    ok(record_ids(&rt.file, T)).len()
}

#[test]
fn scr02_call_stack() {
    let mut tally = Tally::default();
    let mut f = er();
    let cb = f.script(
        "cB",
        vec![
            f.sv(
                "$$inB",
                r#"Get ( ScriptParameter ) & "|" & Get ( ScriptName ) & "|" & $loc & "|" & $$g & "|" & Get ( ScriptResult )"#,
            ),
            f.sv("$$g", r#""G2""#),
            f.sv("$loc", r#""B""#),
            exit_script(Some(f.c(r#""rB""#))),
            f.sv("$$afterExit", r#""yes""#),
        ],
    );
    let ca = f.script(
        "cA",
        vec![
            f.sv("$loc", r#""A""#),
            f.sv("$$g", r#""G1""#),
            perform_script(cb, Some(f.c(r#""p1""#))),
            f.sv(
                "$$R",
                r#"$loc & "|" & Get ( ScriptResult ) & "|" & $$g & "|" & Get ( ScriptName ) & "|" & Get ( ScriptParameter ) & "|" & $$afterExit"#,
            ),
        ],
    );
    let cd = f.script(
        "cD",
        vec![
            f.sv("$$d1", r#""D""#),
            halt_script(),
            f.sv("$$d2", r#""after halt""#),
        ],
    );
    let cc = f.script(
        "cC",
        vec![
            f.sv("$$c", r#""c1""#),
            perform_script(cd, None),
            f.sv("$$c", r#""c2""#),
        ],
    );
    let ce = f.script(
        "cE",
        vec![
            perform_script(cb, None),
            f.sv("$$R2", r#"Get ( ScriptResult ) & "||" & $$inB"#),
        ],
    );
    let cf = f.script(
        "cF",
        vec![
            go_to_layout(1),
            f.sv("$$R3", r#"Get ( LayoutName ) & "|" & Get ( LastError )"#),
        ],
    );
    let cg = f.script("cG", vec![]);
    let mut cg_steps = vec![
        f.sv("$$n", "$$n + 1"),
        if_(f.c("$$n < 100000")),
        perform_script(cg, None),
        end_if(),
    ];
    link_branches(&mut cg_steps);
    ok(replace_steps(&mut f.f, cg, &cg_steps, WHO, lay()));
    let cgo = f.script(
        "cGo",
        vec![
            set_error_capture(true),
            f.sv("$$n", "0"),
            perform_script(cg, None),
            f.sv("$$R4", r#"$$n & "|" & Get ( LastError )"#),
        ],
    );
    let mut rt = f.runtime();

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
        rt.script_result().to_text(loc()),
        rt.script_name()
    );
    tally.check(
        "V02",
        got == "p1|cB||G1|##A|rB|G2|cA||##after=##res= sn=" && rt.depth() == 0,
        || got.clone(),
    );

    let start = std::time::Instant::now();
    run(&mut rt, cgo);
    let got = format!("{} n={}", var(&rt, "$$R4"), var(&rt, "$$n"));
    println!("V03: 100 000 nested calls in {:?}", start.elapsed());
    tally.check("V03", got == "100000|0 n=100000", || got.clone());

    tally.report("SCR-02");
}

#[test]
fn scr03_errors() {
    let mut tally = Tally::default();
    let mut f = er();
    let g9 = |f: &File| f.go(9999);
    let ea = f.script(
        "eA",
        vec![
            set_error_capture(true),
            g9(&f),
            f.log("a"),
            f.log("b"),
            g9(&f),
            if_(f.c("1")),
            f.log("inIf"),
            end_if(),
            g9(&f),
            set_error_capture(true),
            f.log("afterErrCap"),
            g9(&f),
            commit_records(false),
            f.log("afterCommit"),
        ],
    );
    let es1 = f.script("eS1", vec![g9(&f)]);
    let es2 = f.script("eS2", vec![g9(&f), f.sv("$$x", "1")]);
    let eb = f.script(
        "eB",
        vec![
            set_error_capture(true),
            perform_script(es1, None),
            f.log("afterS1"),
            perform_script(es2, None),
            f.log("afterS2"),
            g9(&f),
            perform_script(es2, None),
            f.log("afterS2b"),
        ],
    );
    let es3 = f.script("eS3", vec![set_error_capture(true), f.sv("$$x", "1")]);
    let ec = f.script(
        "eC",
        vec![
            set_error_capture(false),
            perform_script(es3, None),
            g9(&f),
            f.log("parentGo"),
        ],
    );
    let es4 = f.script(
        "eS4",
        vec![
            set_error_capture(false),
            g9(&f),
            f.sv("$$s4", r#""sub went on""#),
        ],
    );
    let ed = f.script(
        "eD",
        vec![
            set_error_capture(true),
            perform_script(es4, None),
            f.log("afterS4"),
            g9(&f),
            f.log("parentGo"),
        ],
    );
    let mut rt = f.runtime();
    let mut vector = |id: &str, script: u32, want: &str| {
        let before = rt.alerts.len();
        run(&mut rt, script);
        let got = var(&rt, "$$L");
        let alerts = rt.alerts.len() - before;
        tally.check(id, got == want && alerts == 0, || format!("{got} {alerts}"));
    };
    vector("A01", ea, "a=101;b=0;inIf=101;afterErrCap=0;afterCommit=0;");
    vector("B01", eb, "afterS1=101;afterS2=0;afterS2b=0;");
    vector("C01", ec, "parentGo=101;");
    vector("D01", ed, "afterS4=0;parentGo=101;");
    let s4 = var(&rt, "$$s4");
    tally.check("D01 sub", s4 == "sub went on", || s4.clone());
    tally.report("SCR-03");
}

#[test]
fn rec07_transactions() {
    let mut tally = Tally::default();
    let mut f = er();
    let new = new_record;
    let x17 = f.script(
        "X17",
        vec![
            set_error_capture(true),
            open_transaction(),
            new(),
            f.log("new"),
            f.set("vR", "50"),
            commit_records(false),
            new(),
            commit_transaction(),
            f.log("commit"),
        ],
    );
    let x18 = f.script(
        "X18",
        vec![
            set_error_capture(true),
            open_transaction(),
            new(),
            f.log("new"),
            f.set("vR", "50"),
            commit_transaction(),
            f.log("commit"),
        ],
    );
    let x_no = f.script(
        "Xno",
        vec![
            set_error_capture(true),
            set_revert_on_error(false),
            open_transaction(),
            new(),
            f.set("vR", "50"),
            f.sv("$$in", "Get ( TransactionOpenState )"),
            commit_transaction(),
            f.log("commit"),
        ],
    );
    let sub_t = f.script(
        "subT",
        vec![
            f.sv("$$tos", "Get ( TransactionOpenState )"),
            f.set("id", r#""9""#),
            f.sv("$$subAfter", r#""ran""#),
        ],
    );
    let t1 = f.script(
        "t1",
        vec![
            set_error_capture(true),
            open_transaction(),
            new(),
            f.logx("new"),
            perform_script(sub_t, None),
            f.logx("afterSub"),
            new(),
            f.logx("new2"),
            commit_transaction(),
            f.logx("commit"),
        ],
    );
    let mut rt = f.runtime();
    let n0 = count(&rt);

    run(&mut rt, x17);
    let got = var(&rt, "$$L");
    tally.check(
        "X17",
        got == "new=0;commit=503;" && count(&rt) == n0,
        || format!("{got} n={}", count(&rt)),
    );
    run(&mut rt, x18);
    let got = var(&rt, "$$L");
    tally.check(
        "X18",
        got == "new=0;commit=503;" && count(&rt) == n0,
        || format!("{got} n={}", count(&rt)),
    );
    run(&mut rt, x_no);
    let got = format!("{} in={}", var(&rt, "$$L"), var(&rt, "$$in"));
    tally.check(
        "503 without revert on error",
        got == "commit=0; in=1" && count(&rt) == n0 + 1,
        || format!("{got} n={}", count(&rt)),
    );
    let n1 = count(&rt);
    run(&mut rt, t1);
    let got = format!(
        "{} tos={} subAfter={}",
        var(&rt, "$$L"),
        var(&rt, "$$tos"),
        var(&rt, "$$subAfter")
    );
    tally.check(
        "X19",
        got == "new=0/1;commit=201/0; tos=1 subAfter=" && count(&rt) == n1,
        || format!("{got} n={}", count(&rt)),
    );
    tally.report("REC-07");
}

#[test]
fn scr10_control() {
    let mut tally = Tally::default();
    let mut f = rec14();
    let k1 = f.script(
        "k1",
        vec![
            if_(f.c("$$a = 1")),
            f.sv("$$b", r#""one""#),
            else_if(f.c("$$a = 2")),
            if_(f.c("1")),
            f.sv("$$b", r#""two""#),
            end_if(),
            else_if(f.c("$$a = 3")),
            f.sv("$$b", r#""three""#),
            else_(),
            f.sv("$$b", r#""other""#),
            end_if(),
            f.sv("$$R", "$$b"),
        ],
    );
    let k2 = f.script(
        "k2",
        vec![
            f.sv("$$i", "0"),
            f.sv("$$j", "0"),
            loop_(),
            f.sv("$$i", "$$i + 1"),
            loop_(),
            f.sv("$$j", "$$j + 1"),
            exit_loop_if(f.c("$$j >= 3")),
            end_loop(),
            exit_loop_if(f.c("$$i >= 4")),
            f.sv("$$j", "0"),
            end_loop(),
            f.sv("$$R", r#"$$i & "|" & $$j"#),
        ],
    );
    let app = |f: &File, s: &str| f.sv("$$L", &format!(r#"$$L & "{s}""#));
    let k3 = f.script(
        "k3",
        vec![
            f.sv("$$a", "2"),
            if_(f.c("$$a = 1")),
            app(&f, "if1;"),
            else_if(f.c("$$a = 2")),
            app(&f, "elseif2;"),
            else_if(f.c("$$a >= 2")),
            app(&f, "elseif3;"),
            else_(),
            app(&f, "else;"),
            end_if(),
            f.sv("$$R", "$$L"),
        ],
    );
    // `$v[3]` in a formula has no stored form (fmformula: « variable
    // repetition » unsupported): the repetitions are read from the runtime,
    // on a `$$` so they outlive the script.
    let k4 = f.script(
        "k4",
        vec![
            set_variable("$$v", f.c(r#""c""#), f.c("3")),
            f.sv("$$v", r#""a""#),
            f.sv("$$R", r#"$$v & "|" & ValueCount ( $$v )"#),
        ],
    );
    let k6 = f.script(
        "k6",
        vec![
            f.sv("$$a", "7"),
            if_(f.c("$$a = 1")),
            app(&f, "if1;"),
            else_if(f.c("$$a = 2")),
            app(&f, "elseif2;"),
            else_(),
            app(&f, "else;"),
            end_if(),
            if_(f.c("$$a = 7")),
            app(&f, "if7;"),
            else_if(f.c("1")),
            app(&f, "no;"),
            end_if(),
            f.sv("$$R", "$$L"),
        ],
    );
    let mut rt = f.runtime();
    let mut vector = |id: &str, script: u32, want: &str| {
        run(&mut rt, script);
        let got = var(&rt, "$$R");
        tally.check(id, got == want, || got.clone());
    };
    vector("C03", k3, "elseif2;");
    vector("C01", k1, "two");
    vector("C02", k2, "4|3");
    vector("Else and first true If", k6, "else;if7;");
    run(&mut rt, k4);
    let v = |r| rt.variable("$$v", r).to_text(loc());
    let got = format!("{}|{}|{}|{}", v(3), v(1), v(2), var(&rt, "$$R"));
    tally.check("C04", got == "c|a||a|1", || got.clone());
    tally.report("SCR-10");
}

#[test]
fn scr14_records() {
    let mut tally = Tally::default();
    let mut f = rec14();
    let r1 = f.script(
        "r1",
        vec![
            new_record(),
            f.logr("new"),
            f.set("t", r#""nr""#),
            f.logr("set"),
            commit_records(false),
            f.logr("commit"),
        ],
    );
    let r2 = f.script(
        "r2",
        vec![
            duplicate_record(),
            f.logr("dup"),
            commit_records(false),
            f.logr("commit"),
        ],
    );
    let r3 = f.script(
        "r3",
        vec![f.go(1), f.logr("at1"), delete_record(false), f.logr("del")],
    );
    let r3b = f.script(
        "r3b",
        vec![
            f.go(1),
            f.logr("at1"),
            delete_record(true),
            f.logr("delDlg"),
        ],
    );
    let r4 = f.script(
        "r4",
        vec![
            f.go(2),
            open_record(),
            f.logr("open"),
            revert_record(false),
            f.logr("revert"),
        ],
    );
    let r5 = f.script(
        "r5",
        vec![
            f.go(2),
            f.set("t", r#""chg""#),
            f.logr("set"),
            revert_record(false),
            f.logr("revert"),
        ],
    );
    let r6 = f.script(
        "r6",
        vec![
            new_record(),
            f.set("vU", r#""dup""#),
            commit_records(false),
            f.logr("commitPlain"),
            commit_records_skip_validation(false),
            f.logr("commitSkip"),
            revert_record(false),
            f.logr("revert"),
        ],
    );
    let r7 = f.script(
        "r7",
        vec![
            f.go(3),
            set_field_by_name(f.c(r#""fnd::t""#), f.c(r#""byname""#)),
            f.logr("byname"),
            set_field_by_name(f.c(r#""fnd::nope""#), f.c(r#""x""#)),
            f.logr("bynameBad"),
            revert_record(false),
        ],
    );
    let r8 = f.script(
        "r8",
        vec![
            f.go(3),
            insert_calculated_result(f.fr["t"], f.c(r#""ins""#)),
            f.logr("insert"),
            revert_record(false),
            f.logr("revert"),
        ],
    );
    // Set Field by calculation over the record's own pending value.
    let r9 = f.script(
        "r9",
        vec![
            f.go(4),
            f.set(
                "t",
                r#"Upper ( t ) & "-" & Get ( RecordNumber ) & "/" & Get ( FoundCount )"#,
            ),
            f.set("t", r#"t & "+""#),
            f.logr("calc"),
            revert_record(false),
        ],
    );
    let mut rt = f.runtime();
    let mut vector = |id: &str, script: u32, want: &str| {
        run(&mut rt, script);
        let ids = ok(record_ids(&rt.file, T));
        let pos = ids
            .iter()
            .position(|&i| i == rt.window().record.id)
            .map_or(0, |p| p + 1);
        let got = format!(
            "{} n={} rec={pos}/{}",
            var(&rt, "$$L"),
            ids.len(),
            ids.len()
        );
        tally.check(id, got == want, || got.clone());
    };
    vector(
        "W01",
        r1,
        "new=0/1/97/;set=0/1/97/nr;commit=0/0/97/nr; n=70 rec=70/70",
    );
    vector("W02", r2, "dup=0/1/98/nr;commit=0/0/98/nr; n=71 rec=71/71");
    vector("W03", r3, "at1=0/0/1/;del=0/0/2/Jean Dupont; n=70 rec=1/70");
    vector(
        "W04",
        r3b,
        "at1=0/0/2/Jean Dupont;delDlg=0/0/3/jean-pierre Martin; n=69 rec=1/69",
    );
    vector(
        "W05",
        r4,
        "open=0/2/4/Marie;revert=0/0/4/Marie; n=69 rec=2/69",
    );
    vector("W06", r5, "set=0/2/4/chg;revert=0/0/4/Marie; n=69 rec=2/69");
    vector(
        "W07",
        r6,
        "commitPlain=504/1/99/;commitSkip=504/1/99/;revert=0/0/98/nr; n=69 rec=69/69",
    );
    vector(
        "W08",
        r7,
        "byname=0/2/5/byname;bynameBad=102/2/5/byname; n=69 rec=3/69",
    );
    vector(
        "W09",
        r8,
        "insert=0/2/5/ins;revert=0/0/5/marié; n=69 rec=3/69",
    );
    vector(
        "Set Field by calculation",
        r9,
        "calc=0/2/6/NOM 6-4/69+; n=69 rec=4/69",
    );
    tally.report("SCR-14");
}

/// A related field: `fnd::t` = `rel::k`, read as `rel::v` from `fnd`.
#[test]
fn related_field() {
    let mut f = er();
    ok(create_table(&mut f.f, "rel", WHO, lay()));
    let rt_id = ok(read_occurrences(&f.f))[&f.occ("rel")]
        .def
        .map(|d| d.table)
        .unwrap_or_else(|| panic!("rel table"));
    let k = ok(create_field(
        &mut f.f,
        rt_id,
        "k",
        &NewField::standard(DataType::Text),
        WHO,
        lay(),
    ))
    .0;
    let v = ok(create_field(
        &mut f.f,
        rt_id,
        "v",
        &NewField::standard(DataType::Number),
        WHO,
        lay(),
    ))
    .0;
    let info = ok(FieldInfo::from_catalog(&f.f, rt_id));
    for (key, val) in [("nom 1", "11"), ("marié", "55"), ("marié", "56")] {
        let mut r = Record::default();
        r.fields
            .entry(ok(u16::try_from(k)))
            .or_default()
            .insert(1, key.into());
        r.fields
            .entry(ok(u16::try_from(v)))
            .or_default()
            .insert(1, val.into());
        ok(create_record(&mut f.f, rt_id, &r, &info, lay()));
    }
    let def = RelDef::new(
        f.occ("fnd"),
        f.occ("rel"),
        vec![Criterion {
            op: Op::Eq,
            field1: f.fr["t"].field,
            field2: k,
        }],
    );
    ok(create_relationship(&mut f.f, &def, WHO, lay()));
    f.reload();
    let s = f.script(
        "rel",
        vec![
            f.go(5),
            f.sv("$$a", "rel::v + 1"),
            f.go(2),
            f.sv("$$b", r#""[" & rel::v & "]""#),
        ],
    );
    let mut rt = f.runtime();
    run(&mut rt, s);
    let got = format!("{} {}", var(&rt, "$$a"), var(&rt, "$$b"));
    println!("related field: {got}");
    assert_eq!(got, "56 []");
}

/// LAY-01 Y01 through the runtime: Go to Layout, then the layout Gets.
#[test]
fn lay01_layout_gets() {
    use fmstore::layouts::{NewKind, create_layout, create_layout_folder, create_layout_separator};
    let mut tally = Tally::default();
    let mut f = File::new(3, 3, |i| format!("nom {i}"));
    ok(create_table(&mut f.f, "C", WHO, lay()));
    ok(create_table(&mut f.f, "D", WHO, lay()));
    f.reload();
    let (fnd, c, d) = (f.occ("fnd"), f.occ("C"), f.occ("D"));
    let mut mk = |name: &str, occ: u32, kind: NewKind, menu: bool| {
        ok(create_layout(
            &mut f.f,
            name,
            occ,
            kind,
            menu,
            None,
            WHO,
            lay(),
        ))
    };
    mk("fnd", fnd, NewKind::Form, true);
    let l2 = mk("L2", c, NewKind::Form, false);
    mk("L3", fnd, NewKind::List, true);
    let l4 = mk("L4", d, NewKind::Table, true);
    ok(create_layout_separator(&mut f.f, None, WHO, lay()));
    ok(create_layout_folder(&mut f.f, "D1", None, WHO, lay()));
    let l5 = ok(create_layout(
        &mut f.f,
        "L5",
        fnd,
        NewKind::Form,
        true,
        None,
        WHO,
        lay(),
    ));
    let get = r#"$$L & Get ( LayoutName ) & "/" & Get ( LayoutNumber ) & "/" & Get ( LayoutTableName ) & ";""#;
    let s = f.script(
        "lay",
        vec![
            f.sv("$$L", get),
            go_to_layout(l5),
            f.sv("$$L", get),
            go_to_layout(l2),
            f.sv("$$L", get),
            go_to_layout(l4),
            f.sv("$$L", get),
        ],
    );
    let mut rt = f.runtime();
    run(&mut rt, s);
    let got = var(&rt, "$$L");
    tally.check(
        "Y01",
        got == "fnd/1/fnd;L5/6/fnd;L2/2/C;L4/4/D;" && rt.layout_count() == 6,
        || got.clone(),
    );
    tally.report("LAY-01 Get functions");
}

#[test]
fn scr16_scr21_window_gets() {
    use fmstore::runtime::DialogAnswer;
    use fmstore::scripts::{
        CustomDialog, DialogButton, Geometry, Target, new_window_with, set_window_title,
        show_custom_dialog,
    };
    let mut tally = Tally::default();
    let mut f = File::new(3, 3, |i| format!("nom {i}"));
    f.reload();
    let get = r#"$$L & Get ( WindowName ) & "/" & Get ( LastMessageChoice ) & ";""#;
    let button = |text: &str| {
        Some(DialogButton {
            text: text.into(),
            label: None,
            commit: false,
        })
    };
    let s = f.script(
        "win",
        vec![
            f.sv("$$L", get),
            new_window_with(Some(f.c(r#""w2""#)), Geometry::default()),
            f.sv("$$L", get),
            set_window_title(Target::current(), f.c(r#""""#)),
            f.sv("$$L", get),
            show_custom_dialog(CustomDialog {
                title: Some(f.c(r#""t""#)),
                buttons: [button("a"), button("b"), None],
                ..CustomDialog::default()
            }),
            f.sv("$$L", get),
        ],
    );
    let mut rt = f.runtime();
    rt.respond = Box::new(|_| DialogAnswer {
        button: 2,
        input: None,
    });
    run(&mut rt, s);
    let got = var(&rt, "$$L");
    tally.check(
        "WindowName / LastMessageChoice",
        got == "gt/0;w2/0;/0;/2;",
        || got.clone(),
    );
    tally.report("SCR-16 / SCR-21 Get functions");
}

#[test]
fn scr12_selection_gets() {
    use fmstore::editing::set_selection;
    let mut tally = Tally::default();
    let mut f = File::new(3, 3, |i| format!("nom {i}"));
    let get = r#"$$L & Get ( ActiveSelectionStart ) & "/" & Get ( ActiveSelectionSize ) & ";""#;
    let s = f.script(
        "sel",
        vec![
            f.sv("$$L", get),
            set_selection(Some(f.fr["t"]), Some(f.c("2")), Some(f.c("4"))),
            f.sv("$$L", get),
        ],
    );
    let mut rt = f.runtime();
    run(&mut rt, s);
    let got = var(&rt, "$$L");
    tally.check(
        "ActiveSelectionStart / ActiveSelectionSize",
        got == "/;2/3;", // empty without an active field (SCR-12 v1.1 annex A, N0)
        || got.clone(),
    );
    tally.report("SCR-12 Get functions");
}
