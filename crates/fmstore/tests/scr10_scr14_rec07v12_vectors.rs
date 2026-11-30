//! SCR-10 §3 (C01–C06), SCR-14 §3 (W01–W09, the §2.1 storage table) and
//! REC-07 v1.2 (§2.6 storage, X19–X21), through [`fmstore::scripts`] and
//! [`fmstore::runtime`] on a synthetic `rec14`-like file: table `fnd`,
//! 69 records with ids 1–69 and the record counter at 96 (so the next new
//! record is 97, as in W01), `t` (1 empty, 2 `Jean Dupont`, 3
//! `jean-pierre Martin`, 4 `Marie`, 5 `marié`), `vU` (unique, « always »,
//! no override; record 6 = `dup`) and the calculation `id`. The SCR-14
//! vectors run in the spec's order on one session, as observed.
//!
//! The test [`Calc`] knows the vectors' formulas: literals, `$x OP n`
//! (`=`, `>=`, `+`), a bare variable, `APPEND s` (`$$L & "s"`), `LOGR
//! label` (`label=LastError/RecordOpenState/RecordID/t;`), `LOGX label`
//! (`label=LastError/TransactionOpenState;`) and a few named closures.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::HashMap;

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, Kind, NewField, create_calc_field, create_field};
use fmstore::header::Header;
use fmstore::occurrences::read_occurrences;
use fmstore::options::Options;
use fmstore::record::Record;
use fmstore::records::{
    FieldInfo, create_record, delete_record as drop_record, last_record_id, record_ids,
};
use fmstore::runtime::{Calc, DELETE_DIALOG, Runtime};
use fmstore::scripts::{
    self, FieldRef, GoTo, ScriptDef, Step, allow_user_abort, close_window, commit_records,
    commit_records_skip_validation, commit_transaction, create_script, delete_record,
    duplicate_record, else_, else_if, encode_step, end_if, end_loop, enter_find_mode, exit_loop_if,
    exit_script, go_to_record, halt_script, if_, insert_calculated_result, install_ontimer,
    link_branches, loop_, new_record, new_window, open_record, open_transaction, pause,
    perform_find, perform_script, read_scripts, revert_record, revert_transaction,
    set_error_capture, set_field, set_field_by_name, set_revert_on_error, set_variable,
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

fn sv(name: &str, src: &str) -> Step {
    set_variable(name, c(src), c("1"))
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

fn num(s: &str) -> f64 {
    s.trim().parse().unwrap_or(0.0)
}

/// Bytes 20–27 (code, param, flags) as `cccc pppppppp ffff`.
fn tail(s: &Step) -> String {
    let r = ok(encode_step(s));
    let h = |b: &[u8]| b.iter().map(|x| format!("{x:02X}")).collect::<String>();
    format!("{} {} {}", h(&r[20..22]), h(&r[22..26]), h(&r[26..28]))
}

type Fun = fn(&mut Runtime) -> Value;

struct Table {
    named: HashMap<&'static str, Fun>,
    /// The field `t`.
    tf: u16,
}

impl Table {
    fn new(tf: u16) -> Self {
        let mut m: HashMap<&'static str, Fun> = HashMap::new();
        m.insert(r#"$$i & "|" & $$j"#, |rt| {
            t(format!(
                "{}|{}",
                text(&rt.variable("$$i", 1)),
                text(&rt.variable("$$j", 1))
            ))
        });
        m.insert(
            r#"$v[3] & "|" & $v & "|" & $v[2] & "|" & $v[1] & "|" & ValueCount ( $v )"#,
            |rt| {
                let v = |r| text(&rt.variable("$v", r));
                let count = v(1).split(['\r', '\n']).filter(|s| !s.is_empty()).count();
                t(format!("{}|{}|{}|{}|{count}", v(3), v(1), v(2), v(1)))
            },
        );
        m.insert("Get ( TransactionOpenState )", |rt| {
            t(rt.transaction_open_state().to_string())
        });
        m.insert("Get ( LastError )", |rt| t(rt.last_error().to_string()));
        m.insert("USERABORT", |rt| t(u8::from(rt.user_abort()).to_string()));
        m.insert("NEWID", |rt| {
            let n = ok(record_ids(&rt.file, T)).len();
            t(format!(
                "{}/{}/{n}",
                rt.window().record.id,
                rt.window().record.open_state()
            ))
        });
        Table { named: m, tf }
    }
}

impl Calc for Table {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let src = String::from_utf8_lossy(&f.source).into_owned();
        if let Some(g) = self.named.get(src.as_str()) {
            return Ok(g(rt));
        }
        let l = text(&rt.variable("$$L", 1));
        if let Some(s) = src.strip_prefix("APPEND ") {
            return Ok(t(format!("{l}{s}")));
        }
        if let Some(label) = src.strip_prefix("LOGX ") {
            let st = rt.transaction_open_state();
            return Ok(t(format!("{l}{label}={}/{st};", rt.last_error())));
        }
        if let Some(label) = src.strip_prefix("LOGR ") {
            let b = &rt.window().record;
            let v = b
                .record(&rt.file)
                .ok()
                .and_then(|r| r.fields.get(&self.tf)?.get(&1).cloned())
                .unwrap_or_default();
            let (e, s, id) = (rt.last_error(), b.open_state(), b.id);
            return Ok(t(format!("{l}{label}={e}/{s}/{id}/{v};")));
        }
        let w: Vec<&str> = src.split(' ').collect();
        if let [var, op, n] = w[..]
            && var.starts_with('$')
        {
            let x = num(&text(&rt.variable(var, 1)));
            let n = num(n);
            let b = |b: bool| t(if b { "1" } else { "0" });
            return Ok(match op {
                "=" => b(x == n),
                ">=" => b(x >= n),
                _ => t((x + n).to_string()),
            });
        }
        if src.starts_with('$') {
            return Ok(rt.variable(&src, 1));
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
}

/// The `rec14`-like file.
struct Rec14 {
    f: Vec<u8>,
    fr: HashMap<&'static str, FieldRef>,
}

impl Rec14 {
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
            ids.insert(name, ok(create_field(&mut f, T, name, &spec, WHO, lay())).0);
        };
        add("t", NewField::standard(DataType::Text));
        add(
            "vU",
            NewField {
                options: Options::PLAIN
                    .with_validate_always(true)
                    .with_no_override(true)
                    .with_unique(true),
                ..NewField::standard(DataType::Text)
            },
        );
        let calc = NewField {
            kind: Kind::Calculation,
            ..NewField::standard(DataType::Number)
        };
        ids.insert(
            "id",
            ok(create_calc_field(&mut f, T, "id", &calc, &[], WHO, lay())).0,
        );
        let info = ok(FieldInfo::from_catalog(&f, T));
        let tf = ok(u16::try_from(ids["t"]));
        let uf = ok(u16::try_from(ids["vU"]));
        for i in 1..=96u32 {
            let mut r = Record::default();
            let v = match i {
                1 => String::new(),
                2 => "Jean Dupont".into(),
                3 => "jean-pierre Martin".into(),
                4 => "Marie".into(),
                5 => "marié".into(),
                _ => format!("nom {i}"),
            };
            r.fields.entry(tf).or_default().insert(1, v);
            if i == 6 {
                r.fields.entry(uf).or_default().insert(1, "dup".into());
            }
            ok(create_record(&mut f, T, &r, &info, lay()));
        }
        for i in 70..=96 {
            ok(drop_record(&mut f, T, i, lay()));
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
        Rec14 { f, fr }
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

    fn tf(&self) -> u16 {
        ok(u16::try_from(self.fr["t"].field))
    }
}

fn var(rt: &Runtime, n: &str) -> String {
    text(&rt.variable(n, 1))
}

fn run(rt: &mut Runtime, id: u32, tf: u16) {
    rt.set_variable("$$L", 1, Value::empty());
    ok(rt.run(id, Value::empty(), &mut Table::new(tf)));
}

fn go(n: u32) -> Step {
    go_to_record(GoTo::ByCalc(c(&n.to_string())))
}

/// `n=… rec=pos/n`.
fn where_(rt: &Runtime) -> String {
    let ids = ok(record_ids(&rt.file, T));
    let pos = ids
        .iter()
        .position(|&i| i == rt.window().record.id)
        .map_or(0, |p| p + 1);
    format!("n={} rec={pos}/{}", ids.len(), ids.len())
}

fn params(file: &[u8], id: u32) -> Vec<u16> {
    ok(read_scripts(file))[&id]
        .steps
        .iter()
        .map(|s| s.param)
        .collect()
}

#[test]
fn scr10_control() {
    let mut tally = Tally::default();
    let mut f = Rec14::new();
    let tf = f.tf();
    let k1 = f.script(
        "k1",
        vec![
            if_(c("$$a = 1")),
            sv("$$b", r#""one""#),
            else_if(c("$$a = 2")),
            if_(c("1")),
            sv("$$b", r#""two""#),
            end_if(),
            else_if(c("$$a = 3")),
            sv("$$b", r#""three""#),
            else_(),
            sv("$$b", r#""other""#),
            end_if(),
            sv("$$R", "$$b"),
        ],
    );
    let k2 = f.script(
        "k2",
        vec![
            sv("$$i", "0"),
            sv("$$j", "0"),
            loop_(),
            sv("$$i", "$$i + 1"),
            loop_(),
            sv("$$j", "$$j + 1"),
            exit_loop_if(c("$$j >= 3")),
            end_loop(),
            exit_loop_if(c("$$i >= 4")),
            sv("$$j", "0"),
            end_loop(),
            sv("$$R", r#"$$i & "|" & $$j"#),
        ],
    );
    let k3 = f.script(
        "k3",
        vec![
            sv("$$a", "2"),
            if_(c("$$a = 1")),
            sv("$$L", "APPEND if1;"),
            else_if(c("$$a = 2")),
            sv("$$L", "APPEND elseif2;"),
            else_if(c("$$a >= 2")),
            sv("$$L", "APPEND elseif3;"),
            else_(),
            sv("$$L", "APPEND else;"),
            end_if(),
            sv("$$R", "$$L"),
        ],
    );
    let k4 = f.script(
        "k4",
        vec![
            set_variable("$v", c(r#""c""#), c("3")),
            sv("$v", r#""a""#),
            sv(
                "$$R",
                r#"$v[3] & "|" & $v & "|" & $v[2] & "|" & $v[1] & "|" & ValueCount ( $v )"#,
            ),
        ],
    );
    let s1 = f.script("s1", vec![]);
    let k5_steps = vec![
        pause(Some(c("1"))),
        allow_user_abort(false),
        sv("$$ua", "USERABORT"),
        install_ontimer(Some(s1), Some(c("5"))),
        install_ontimer(None, None),
        pause(None),
        sv("$$k5", "Get ( LastError )"),
    ];
    let k5 = f.script("k5", k5_steps.clone());
    // The rest of the If chain, for the Else / false-everything paths.
    let k6 = f.script(
        "k6",
        vec![
            sv("$$a", "7"),
            if_(c("$$a = 1")),
            sv("$$L", "APPEND if1;"),
            else_if(c("$$a = 2")),
            sv("$$L", "APPEND elseif2;"),
            else_(),
            sv("$$L", "APPEND else;"),
            end_if(),
            if_(c("$$a = 7")),
            sv("$$L", "APPEND if7;"),
            else_if(c("1")),
            sv("$$L", "APPEND no;"),
            end_if(),
            sv("$$R", "$$L"),
        ],
    );
    let mut rt = Runtime::new(f.f.clone(), lay(), T).unwrap_or_else(|e| panic!("{e:?}"));

    run(&mut rt, k3, tf);
    let got = var(&rt, "$$R");
    tally.check("C03", got == "elseif2;", || got.clone());

    run(&mut rt, k1, tf);
    let got = var(&rt, "$$R");
    tally.check("C01", got == "two", || got.clone());

    run(&mut rt, k2, tf);
    let got = var(&rt, "$$R");
    tally.check("C02", got == "4|3", || got.clone());

    run(&mut rt, k4, tf);
    let got = var(&rt, "$$R");
    tally.check("C04", got == "c|a||a|1", || got.clone());

    // C05: the stored records (code, param, flags; the timer's reference).
    let stored = &ok(read_scripts(&rt.file))[&k5].steps;
    let tails: Vec<String> = stored.iter().map(tail).collect();
    let want = [
        "003E 00010000 4002",
        "0055 00000001 0000",
        "008D 00000000 4004",
        "0094 00000000 4040",
        "0094 00000000 0000",
        "003E 00000000 0002",
        "008D 00000000 4004",
    ];
    let timer = ok(encode_step(&stored[3]));
    let s1b = ok(u8::try_from(s1));
    let none = ok(encode_step(&stored[4]));
    tally.check(
        "C05",
        tails == want
            && timer[6..9] == [0x02, 0x01, s1b]
            && none[6..16] == [0; 10]
            && stored[0].parts.contains_key(&0)
            && stored[3].parts.contains_key(&0),
        || format!("{tails:?} {:02X?}", &timer[6..9]),
    );
    run(&mut rt, k5, tf);
    let got = format!("ua={} err={}", var(&rt, "$$ua"), var(&rt, "$$k5"));
    tally.check(
        "C05 run (Pause / OnTimer no-ops, abort flag)",
        got == "ua=0 err=0",
        || got.clone(),
    );

    let p1 = params(&rt.file, k1);
    let p2 = params(&rt.file, k2);
    tally.check(
        "C06",
        p1 == [2, 0, 6, 5, 0, 0, 8, 0, 10, 0, 0, 0] && p2 == [0, 0, 10, 0, 7, 0, 7, 4, 10, 0, 2, 0],
        || format!("{p1:?} {p2:?}"),
    );
    let ifs: Vec<String> = ok(read_scripts(&rt.file))[&k1]
        .steps
        .iter()
        .take(4)
        .map(tail)
        .collect();
    let loops: Vec<String> = ok(read_scripts(&rt.file))[&k2].steps[2..=10]
        .iter()
        .filter(|s| s.code != 141)
        .map(tail)
        .collect();
    tally.check(
        "§2.1 block step records",
        ifs == [
            "0044 00020000 4000",
            "008D 00000000 4004",
            "007D 00060000 4000",
            "0044 00050000 4000",
        ] && loops
            == [
                "0047 000A0000 0100",
                "0047 00070000 0100",
                "0048 00070000 4000",
                "0049 00040000 0000",
                "0048 000A0000 4000",
                "0049 00020000 0000",
            ],
        || format!("{ifs:?} {loops:?}"),
    );
    let tails: Vec<String> = [else_(), end_if()].iter().map(tail).collect();
    tally.check(
        "§2.1 Else / End If",
        tails == ["0045 00000000 0000", "0046 00000000 0000"],
        || format!("{tails:?}"),
    );

    run(&mut rt, k6, tf);
    let got = var(&rt, "$$R");
    tally.check("Else and first true If", got == "else;if7;", || got.clone());

    tally.report("SCR-10");
}

#[test]
fn scr14_records() {
    let mut tally = Tally::default();
    let mut f = Rec14::new();
    let tf = f.tf();

    // §2.1 storage.
    let sf = ok(encode_step(&set_field(f.fr["t"], c("1"))));
    let ins = ok(encode_step(&insert_calculated_result(f.fr["t"], c("1"))));
    let rows = [
        (new_record(), "0007 00000000 0000"),
        (duplicate_record(), "0008 00000000 0000"),
        (delete_record(true), "0009 00000000 0000"),
        (delete_record(false), "0009 00000000 0080"),
        (open_record(), "0085 00000000 0000"),
        (revert_record(false), "0033 00000000 0080"),
        (commit_records(false), "004B 00000000 0080"),
        (commit_records_skip_validation(false), "004B 00000000 0180"),
        (commit_records(true), "004B 00000000 0000"),
        (
            set_field_by_name(c(r#""fnd::t""#), c("1")),
            "0093 00000800 4000",
        ),
        (
            insert_calculated_result(f.fr["t"], c("1")),
            "004D 00000000 5001",
        ),
        (new_window(), "007A 00010000 0002"),
        (close_window(), "0079 00008000 0002"),
        (enter_find_mode(), "0016 00000000 0000"),
        (perform_find(), "001C 00000000 0000"),
    ];
    let bad: Vec<String> = rows
        .iter()
        .filter(|(s, w)| tail(s) != *w)
        .map(|(s, w)| format!("{} != {w}", tail(s)))
        .collect();
    tally.check(
        "§2.1 storage",
        bad.is_empty() && ins[6..16] == sf[6..16],
        || format!("{bad:?}"),
    );

    let r1 = f.script(
        "r1",
        vec![
            new_record(),
            sv("$$L", "LOGR new"),
            f.set("t", r#""nr""#),
            sv("$$L", "LOGR set"),
            commit_records(false),
            sv("$$L", "LOGR commit"),
        ],
    );
    let r2 = f.script(
        "r2",
        vec![
            duplicate_record(),
            sv("$$L", "LOGR dup"),
            commit_records(false),
            sv("$$L", "LOGR commit"),
        ],
    );
    let r3 = f.script(
        "r3",
        vec![
            go(1),
            sv("$$L", "LOGR at1"),
            delete_record(false),
            sv("$$L", "LOGR del"),
        ],
    );
    let r3b = f.script(
        "r3b",
        vec![
            go(1),
            sv("$$L", "LOGR at1"),
            delete_record(true),
            sv("$$L", "LOGR delDlg"),
        ],
    );
    let r4 = f.script(
        "r4",
        vec![
            go(2),
            open_record(),
            sv("$$L", "LOGR open"),
            revert_record(false),
            sv("$$L", "LOGR revert"),
        ],
    );
    let r5 = f.script(
        "r5",
        vec![
            go(2),
            f.set("t", r#""chg""#),
            sv("$$L", "LOGR set"),
            revert_record(false),
            sv("$$L", "LOGR revert"),
        ],
    );
    let r6 = f.script(
        "r6",
        vec![
            new_record(),
            f.set("vU", r#""dup""#),
            commit_records(false),
            sv("$$L", "LOGR commitPlain"),
            commit_records_skip_validation(false),
            sv("$$L", "LOGR commitSkip"),
            revert_record(false),
            sv("$$L", "LOGR revert"),
        ],
    );
    let r7 = f.script(
        "r7",
        vec![
            go(3),
            set_field_by_name(c(r#""fnd::t""#), c(r#""byname""#)),
            sv("$$L", "LOGR byname"),
            set_field_by_name(c(r#""fnd::nope""#), c(r#""x""#)),
            sv("$$L", "LOGR bynameBad"),
            revert_record(false),
        ],
    );
    let r8 = f.script(
        "r8",
        vec![
            go(3),
            insert_calculated_result(f.fr["t"], c(r#""ins""#)),
            sv("$$L", "LOGR insert"),
            revert_record(false),
            sv("$$L", "LOGR revert"),
        ],
    );
    let mut rt = Runtime::new(f.f, lay(), T).unwrap_or_else(|e| panic!("{e:?}"));
    let mut vector = |rt: &mut Runtime, id: &str, script: u32, want: &str| {
        run(rt, script, tf);
        let got = format!("{} {}", var(rt, "$$L"), where_(rt));
        tally.check(id, got == want, || got.clone());
    };
    vector(
        &mut rt,
        "W01",
        r1,
        "new=0/1/97/;set=0/1/97/nr;commit=0/0/97/nr; n=70 rec=70/70",
    );
    vector(
        &mut rt,
        "W02",
        r2,
        "dup=0/1/98/nr;commit=0/0/98/nr; n=71 rec=71/71",
    );
    vector(
        &mut rt,
        "W03",
        r3,
        "at1=0/0/1/;del=0/0/2/Jean Dupont; n=70 rec=1/70",
    );
    let dialogs = rt.dialogs.len();
    vector(
        &mut rt,
        "W04",
        r3b,
        "at1=0/0/2/Jean Dupont;delDlg=0/0/3/jean-pierre Martin; n=69 rec=1/69",
    );
    vector(
        &mut rt,
        "W05",
        r4,
        "open=0/2/4/Marie;revert=0/0/4/Marie; n=69 rec=2/69",
    );
    vector(
        &mut rt,
        "W06",
        r5,
        "set=0/2/4/chg;revert=0/0/4/Marie; n=69 rec=2/69",
    );
    vector(
        &mut rt,
        "W07",
        r6,
        "commitPlain=504/1/99/;commitSkip=504/1/99/;revert=0/0/98/nr; n=69 rec=69/69",
    );
    vector(
        &mut rt,
        "W08",
        r7,
        "byname=0/2/5/byname;bynameBad=102/2/5/byname; n=69 rec=3/69",
    );
    vector(
        &mut rt,
        "W09",
        r8,
        "insert=0/2/5/ins;revert=0/0/5/marié; n=69 rec=3/69",
    );
    let shown = rt.dialogs[dialogs..].to_vec();
    tally.check(
        "W04 dialog",
        shown == ["Souhaitez-vous supprimer définitivement la TOTALITE de cet enregistrement ?"]
            && DELETE_DIALOG == shown[0],
        || format!("{shown:?}"),
    );

    tally.report("SCR-14");
}

#[test]
fn rec07_v12() {
    let mut tally = Tally::default();
    let mut f = Rec14::new();
    let tf = f.tf();

    // §2.6 storage: tx2 (Open 2, Commit 8) and tx3 (Open 3, Commit 11).
    let filler = || sv("$$x", "1");
    let mut tx2 = vec![filler(), filler(), open_transaction()];
    tx2.extend((0..2).map(|_| filler()));
    tx2.push(revert_transaction());
    tx2.extend((0..2).map(|_| filler()));
    tx2.push(commit_transaction());
    let mut tx3 = vec![
        set_revert_on_error(true),
        set_revert_on_error(false),
        filler(),
    ];
    tx3.push(open_transaction());
    tx3.extend((0..7).map(|_| filler()));
    tx3.push(commit_transaction());
    let tx2 = f.script("tx2", tx2);
    let tx3 = f.script("tx3", tx3);
    let all = ok(read_scripts(&f.f));
    let at = |id: u32, i: usize| tail(&all[&id].steps[i]);
    let got = [
        at(tx2, 2),
        at(tx2, 8),
        at(tx2, 5),
        at(tx3, 3),
        at(tx3, 11),
        at(tx3, 0),
        at(tx3, 1),
    ];
    tally.check(
        "§2.6 storage",
        got == [
            "00CD 00080000 0000",
            "00CE 00080000 0000",
            "00CF 00000000 0000",
            "00CD 000B0000 0000",
            "00CE 000B0000 0000",
            "00DF 00000003 0000",
            "00DF 00000001 0000",
        ],
        || format!("{got:?}"),
    );
    let tails: Vec<String> = [set_error_capture(true), set_error_capture(false)]
        .iter()
        .map(tail)
        .collect();
    tally.check(
        "§2.6 Set Error Capture [Oui] / [Non]",
        tails == ["0056 00000003 0000", "0056 00000001 0000"],
        || format!("{tails:?}"),
    );

    let sub_t = f.script(
        "subT",
        vec![
            sv("$$tos", "Get ( TransactionOpenState )"),
            f.set("id", r#""9""#),
            sv("$$subAfter", r#""ran""#),
        ],
    );
    let t1 = f.script(
        "t1",
        vec![
            set_error_capture(true),
            open_transaction(),
            new_record(),
            sv("$$L", "LOGX new"),
            perform_script(sub_t, None),
            sv("$$L", "LOGX afterSub"),
            new_record(),
            sv("$$L", "LOGX new2"),
            commit_transaction(),
            sv("$$L", "LOGX commit"),
        ],
    );
    let t4 = f.script(
        "t4",
        vec![
            set_error_capture(true),
            open_transaction(),
            new_record(),
            sv("$$newid", "NEWID"),
            f.set("t", r#""t4val""#),
            exit_script(None),
            commit_transaction(),
        ],
    );
    let t3 = f.script(
        "t3",
        vec![
            set_error_capture(true),
            open_transaction(),
            new_record(),
            f.set("t", r#""leftHalt""#),
            halt_script(),
            commit_transaction(),
        ],
    );
    // Not in the spec: a sub-script's Exit Script inside the caller's
    // block leaves the block open (only the block's own script ending
    // reverts it).
    let sub_exit = f.script("subExit", vec![exit_script(None)]);
    let t5 = f.script(
        "t5",
        vec![
            open_transaction(),
            new_record(),
            perform_script(sub_exit, None),
            sv("$$in", "Get ( TransactionOpenState )"),
            commit_transaction(),
        ],
    );
    let mut rt = Runtime::new(f.f, lay(), T).unwrap_or_else(|e| panic!("{e:?}"));
    let n = |rt: &Runtime| ok(record_ids(&rt.file, T)).len();
    let n0 = n(&rt);

    run(&mut rt, t1, tf);
    let got = format!(
        "{} tos={} subAfter={}",
        var(&rt, "$$L"),
        var(&rt, "$$tos"),
        var(&rt, "$$subAfter")
    );
    tally.check(
        "X19",
        got == "new=0/1;commit=201/0; tos=1 subAfter=" && n(&rt) == n0,
        || format!("{got} n={}", n(&rt)),
    );

    run(&mut rt, t4, tf);
    let newid = var(&rt, "$$newid");
    let want_new = format!("{}/1/{}", ok(last_record_id(&rt.file, T)), n0 + 1);
    tally.check(
        "X20",
        newid == want_new && rt.transaction_open_state() == 0 && n(&rt) == n0,
        || format!("{newid} (want {want_new}) n={}", n(&rt)),
    );

    run(&mut rt, t3, tf);
    tally.check(
        "X21",
        rt.transaction_open_state() == 0 && n(&rt) == n0,
        || format!("n={}", n(&rt)),
    );

    run(&mut rt, t5, tf);
    tally.check(
        "sub-script Exit Script keeps the caller's block",
        var(&rt, "$$in") == "1" && n(&rt) == n0 + 1 && rt.transaction_open_state() == 0,
        || format!("in={} n={}", var(&rt, "$$in"), n(&rt)),
    );

    tally.report("REC-07 v1.2");
}
