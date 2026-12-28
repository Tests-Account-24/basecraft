//! CAL-03 §3 vectors: definition time (§3.1, D01–D07), the recalculation
//! and context probes (§3.2, S0–R5) and the layout after the definitions
//! (§3.3), on a model of the file `cal03_test` built with
//! [`cal01::recalc`]. Each section prints a summary (`--nocapture`).
//!
//! The `$$` counters before S0, G0 and R2 come from steps the spec does not
//! give; they are set so that the first reading matches, and every later
//! reading follows from the model. A "layout" redraws the unstored
//! calculations it shows on a move to another record, on a new record, and
//! when a field they depend on changes (§2.2).
#![allow(clippy::panic, clippy::unwrap_used)]

use cal01::recalc::{Db, Def, DefineError, GLOBAL_TOGGLE_ALERT, Node};
use cal01::{CustomFunction, LocaleElements, Value};

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

fn n(i: i64) -> Value {
    Value::number(cal02::Number::from_i64(i))
}

fn data(db: &mut Db, t: usize, name: &str, reps: usize) -> usize {
    db.define(t, name, reps, Def::Data).unwrap()
}

fn calc(db: &mut Db, t: usize, name: &str, reps: usize, formula: &str) -> usize {
    calc_opt(db, t, name, reps, formula, true, false)
}

fn calc_opt(
    db: &mut Db,
    t: usize,
    name: &str,
    reps: usize,
    formula: &str,
    store: bool,
    skip: bool,
) -> usize {
    let def = Def::Calc {
        formula,
        store,
        skip_empty: skip,
    };
    db.define(t, name, reps, def)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// A vector outcome: id, expected, got.
struct Tally {
    section: &'static str,
    rows: Vec<(String, String, String)>,
}

impl Tally {
    fn new(section: &'static str) -> Self {
        Tally {
            section,
            rows: Vec::new(),
        }
    }
    fn check(&mut self, id: &str, expected: &str, got: &str) {
        self.rows.push((id.into(), expected.into(), got.into()));
    }
    fn finish(self) {
        let pass = self.rows.iter().filter(|r| r.1 == r.2).count();
        let total = self.rows.len();
        println!("CAL-03 {}: {pass}/{total} pass", self.section);
        for (id, e, g) in &self.rows {
            if e != g {
                println!("  FAIL {id}\n    expected {e}\n    got      {g}");
            }
        }
        assert_eq!(pass, total, "failures in {}", self.section);
    }
}

/// The file `cal03_test` (§3): fields in definition order.
struct File {
    db: Db,
    t: usize,
    rel: Option<usize>,
    /// The current record of the main layout.
    rec: usize,
    /// The unstored calculations the main layout shows.
    shown: Vec<usize>,
}

impl File {
    fn new() -> File {
        let mut db = Db::new(loc());
        let t = db.add_table("cal03_test");
        for (f, reps) in [("a", 1), ("b", 1), ("g", 1), ("r", 3)] {
            data(&mut db, t, f, reps);
        }
        let mut f = File {
            db,
            t,
            rel: None,
            rec: 0,
            shown: Vec::new(),
        };
        f.calcs();
        f
    }

    fn calcs(&mut self) {
        let (db, t) = (&mut self.db, self.t);
        let u = calc_opt(db, t, "uCnt", 1, "Let($$u=$$u+1; a + b)", false, false);
        calc(db, t, "sCnt", 1, "Let($$s=$$s+1; a + b)");
        calc_opt(db, t, "eOn", 1, "Let($$e=$$e+1; a & \"x\")", true, true);
        calc(db, t, "eOff", 1, "Let($$f=$$f+1; a & \"x\")");
        calc(db, t, "sG", 1, "g * 2");
        calc(db, t, "sDep", 1, "Let($$d=$$d+1; sCnt * 10)");
        calc(db, t, "cSrc", 3, "Get(CalculationRepetitionNumber)");
        calc(db, t, "cDbl", 3, "cSrc * 2");
        calc(db, t, "cMix", 3, "cSrc + a");
        calc(db, t, "cRr", 3, "r * 10");
        calc(db, t, "cOne", 1, "cSrc");
        calc(db, t, "cQ", 1, "1");
        calc(db, t, "cR", 1, "cQ + 1");
        calc(db, t, "cQ", 1, "cQ + 1"); // D02
        calc(db, t, "cQ", 1, "cR + 1"); // D03
        self.shown.push(u);
    }

    fn f(&self, name: &str) -> usize {
        self.db.field(self.t, name).unwrap()
    }

    fn text(&self, t: usize, rec: usize, name: &str) -> String {
        let f = self.db.field(t, name).unwrap();
        let vals = self.db.read_all(t, rec, f);
        vals.iter()
            .map(|v| v.to_text(loc()))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn var(&self, name: &str) -> String {
        let vars = self.db.vars.borrow();
        vars.get(&(name.to_lowercase(), 1))
            .map_or_else(String::new, |v| v.to_text(loc()))
    }

    fn set_var(&self, name: &str, v: i64) {
        self.db
            .vars
            .borrow_mut()
            .insert((name.to_lowercase(), 1), n(v));
    }

    fn redraw(&self, deps: &[Node]) {
        for &f in &self.shown {
            if deps.contains(&(self.t, f)) {
                self.db.read(self.t, self.rec, f, 1);
            }
        }
    }

    fn redraw_all(&self) {
        for &f in &self.shown {
            self.db.read(self.t, self.rec, f, 1);
        }
    }

    fn goto(&mut self, rec: usize) {
        self.rec = rec;
        self.redraw_all();
    }

    fn new_record(&mut self) {
        self.rec = self.db.new_record(self.t);
        self.redraw_all();
    }

    /// Types a value into the current record and commits it.
    fn set(&mut self, name: &str, rep: usize, v: Value) {
        let f = self.f(name);
        let deps = self.db.set(self.t, self.rec, f, rep, v);
        self.redraw(&deps);
    }

    fn set_rel(&mut self, rec: usize, name: &str, v: Value) {
        let rel = self.rel.unwrap();
        let f = self.db.field(rel, name).unwrap();
        let deps = self.db.set(rel, rec, f, 1, v);
        self.redraw(&deps);
    }

    /// The S probe; `uCnt` is read before `$$u`.
    fn probe_s(&self) -> String {
        let (t, r) = (self.t, self.rec);
        let mut s = format!("rec={}", r + 1);
        for f in [
            "a", "b", "g", "sCnt", "eOn", "eOff", "sG", "sDep", "cMix", "cRr", "cOne",
        ] {
            s += &format!(" {f}={}", self.text(t, r, f));
        }
        s += &format!(
            " | $$s={} $$e={} $$f={} $$d={} |",
            self.var("$$s"),
            self.var("$$e"),
            self.var("$$f"),
            self.var("$$d")
        );
        let u = self.text(t, r, "uCnt");
        s + &format!(" uCnt={u} $$u={}", self.var("$$u"))
    }

    fn probe_q(&self, rec: usize) -> String {
        let e = |src: &str| self.db.evaluate(self.t, rec, src).text(loc());
        format!(
            "cQ={} cR={} errQ={} errR={}",
            e("cal03_test::cQ"),
            e("cal03_test::cR"),
            e("EvaluationError ( cal03_test::cQ )"),
            e("EvaluationError ( cal03_test::cR )")
        )
    }

    fn probe_g(&self) -> String {
        let (t, r) = (self.t, self.rec);
        let mut s = format!("rec={}", r + 1);
        for f in ["a", "g", "sG", "rv", "rs", "rCnt"] {
            s += &format!(" {f}={}", self.text(t, r, f));
        }
        s += &format!(" $$r={}", self.var("$$r"));
        for f in ["cQ", "cR"] {
            s += &format!(" {f}={}", self.text(t, r, f));
        }
        s
    }

    fn probe_r(&self) -> String {
        let (t, r) = (self.t, self.rec);
        let mut s = format!("rec={}", r + 1);
        for f in ["a", "rv", "rs", "rCnt"] {
            s += &format!(" {f}={}", self.text(t, r, f));
        }
        let c = self.text(t, r, "sCnt");
        s + &format!(" $$r={} sCnt={c} $$s={}", self.var("$$r"), self.var("$$s"))
    }

    /// R0, R1: the `rel` layout, reading `cal03_test` through the relationship.
    fn probe_rel(&self, rec: usize) -> String {
        let rel = self.rel.unwrap();
        let e = |src: &str| self.db.evaluate(rel, rec, src).text(loc());
        format!(
            "layout table=rel rec={} k={} v={} | from rel: a={} sCnt={} rs={}",
            e("Get(RecordNumber)"),
            e("rel::k"),
            e("rel::v"),
            e("cal03_test::a"),
            e("cal03_test::sCnt"),
            e("cal03_test::rs")
        )
    }

    /// Makes `g` global and adds `rel` with its relationship and the
    /// related calculations (before G0).
    fn globals_and_rel(&mut self) {
        let g = self.f("g");
        self.db.set_global(self.t, g, true);
        let rel = self.db.add_table("rel");
        data(&mut self.db, rel, "k", 1);
        data(&mut self.db, rel, "v", 1);
        self.db.relationships.push(cal01::recalc::Relationship {
            left: ("cal03_test".into(), "a".into()),
            right: ("rel".into(), "k".into()),
        });
        self.rel = Some(rel);
        let t = self.t;
        calc(&mut self.db, t, "rv", 1, "rel::v");
        calc(&mut self.db, t, "rs", 1, "Sum(rel::v)");
        let r = calc(&mut self.db, t, "rCnt", 1, "Let($$r=$$r+1; rel::v)");
        self.shown.push(r);
    }
}

#[test]
fn cal03_probes() {
    let mut x = File::new();
    let mut tally = Tally::new("§3.2 probes");
    // Before S0: record 1 (a = 7, g = 3, r = 1, 2, 3), record 2 (a = 100).
    x.new_record();
    x.set("a", 1, n(7));
    x.set("g", 1, n(3));
    for i in 1..=3 {
        x.set("r", i, n(i as i64));
    }
    x.new_record();
    x.set("a", 1, n(100));
    x.goto(0);
    for (v, k) in [("$$s", 8), ("$$e", 5), ("$$f", 6), ("$$d", 8), ("$$u", 9)] {
        x.set_var(v, k);
    }
    let s = |x: &File, t: &mut Tally, id: &str, e: &str| t.check(id, e, &x.probe_s());
    s(
        &x,
        &mut tally,
        "S0",
        "rec=1 a=7 b= g=3 sCnt=7 eOn=7x eOff=7x sG=6 sDep=70 cMix=8,2,3 cRr=10,20,30 cOne=1 | $$s=8 $$e=5 $$f=6 $$d=8 | uCnt=7 $$u=10",
    );
    s(
        &x,
        &mut tally,
        "S0b",
        "rec=1 a=7 b= g=3 sCnt=7 eOn=7x eOff=7x sG=6 sDep=70 cMix=8,2,3 cRr=10,20,30 cOne=1 | $$s=8 $$e=5 $$f=6 $$d=8 | uCnt=7 $$u=11",
    );
    tally.check("S0q", "cQ=1 cR=2 errQ=0 errR=0", &x.probe_q(0));
    x.set("a", 1, n(5));
    s(
        &x,
        &mut tally,
        "S1",
        "rec=1 a=5 b= g=3 sCnt=5 eOn=5x eOff=5x sG=6 sDep=50 cMix=6,2,3 cRr=10,20,30 cOne=1 | $$s=9 $$e=6 $$f=7 $$d=9 | uCnt=5 $$u=13",
    );
    x.set("b", 1, n(2));
    s(
        &x,
        &mut tally,
        "S2",
        "rec=1 a=5 b=2 g=3 sCnt=7 eOn=5x eOff=5x sG=6 sDep=70 cMix=6,2,3 cRr=10,20,30 cOne=1 | $$s=10 $$e=6 $$f=7 $$d=10 | uCnt=7 $$u=15",
    );
    s(
        &x,
        &mut tally,
        "S2b",
        "rec=1 a=5 b=2 g=3 sCnt=7 eOn=5x eOff=5x sG=6 sDep=70 cMix=6,2,3 cRr=10,20,30 cOne=1 | $$s=10 $$e=6 $$f=7 $$d=10 | uCnt=7 $$u=16",
    );
    x.set("g", 1, n(3));
    s(
        &x,
        &mut tally,
        "S3",
        "rec=1 a=5 b=2 g=3 sCnt=7 eOn=5x eOff=5x sG=6 sDep=70 cMix=6,2,3 cRr=10,20,30 cOne=1 | $$s=10 $$e=6 $$f=7 $$d=10 | uCnt=7 $$u=17",
    );
    for i in 1..=3 {
        x.set("r", i, n(i as i64 + 3));
    }
    s(
        &x,
        &mut tally,
        "S4",
        "rec=1 a=5 b=2 g=3 sCnt=7 eOn=5x eOff=5x sG=6 sDep=70 cMix=6,2,3 cRr=40,50,60 cOne=1 | $$s=10 $$e=6 $$f=7 $$d=10 | uCnt=7 $$u=18",
    );
    x.set("a", 1, Value::empty());
    x.set("b", 1, Value::empty());
    // 🔸 $$e +1: the dropped evaluation of `eOn` (§2.3).
    s(
        &x,
        &mut tally,
        "S5",
        "rec=1 a= b= g=3 sCnt= eOn= eOff=x sG=6 sDep=0 cMix=1,2,3 cRr=40,50,60 cOne=1 | $$s=12 $$e=7 $$f=8 $$d=12 | uCnt= $$u=21",
    );
    x.set("a", 1, n(7));
    s(
        &x,
        &mut tally,
        "S6",
        "rec=1 a=7 b= g=3 sCnt=7 eOn=7x eOff=7x sG=6 sDep=70 cMix=8,2,3 cRr=40,50,60 cOne=1 | $$s=13 $$e=8 $$f=9 $$d=13 | uCnt=7 $$u=23",
    );
    tally.check("S6q", "cQ=1 cR=2 errQ=0 errR=0", &x.probe_q(0));
    x.new_record();
    // §2.7 (v1.1): only repetition 1 of `cRr` is computed at creation.
    s(
        &x,
        &mut tally,
        "S7",
        "rec=3 a= b= g= sCnt= eOn= eOff=x sG=0 sDep=0 cMix=1,2,3 cRr=0,, cOne=1 | $$s=14 $$e=8 $$f=10 $$d=14 | uCnt= $$u=25",
    );
    x.set("a", 1, n(100));
    s(
        &x,
        &mut tally,
        "S8",
        "rec=3 a=100 b= g= sCnt=100 eOn=100x eOff=100x sG=0 sDep=1000 cMix=101,2,3 cRr=0,, cOne=1 | $$s=15 $$e=9 $$f=11 $$d=15 | uCnt=100 $$u=27",
    );
    x.set("g", 1, n(9));
    s(
        &x,
        &mut tally,
        "S9",
        "rec=3 a=100 b= g=9 sCnt=100 eOn=100x eOff=100x sG=18 sDep=1000 cMix=101,2,3 cRr=0,, cOne=1 | $$s=15 $$e=9 $$f=11 $$d=15 | uCnt=100 $$u=28",
    );
    x.goto(0);
    s(
        &x,
        &mut tally,
        "S10",
        "rec=1 a=7 b= g=3 sCnt=7 eOn=7x eOff=7x sG=6 sDep=70 cMix=8,2,3 cRr=40,50,60 cOne=1 | $$s=15 $$e=9 $$f=11 $$d=15 | uCnt=7 $$u=30",
    );
    tally.check("S11q", "cQ=1 cR=2 errQ=0 errR=0", &x.probe_q(0));
    tally.check("S12q", "cQ=1 cR=2 errQ=0 errR=0", &x.probe_q(2));

    // G0–G4: `g` global, `rel` defined without records yet.
    x.globals_and_rel();
    x.goto(0);
    x.set_var("$$r", 1);
    tally.check(
        "G0",
        "rec=1 a=7 g= sG=0 rv= rs= rCnt= $$r=2 cQ=1 cR=2",
        &x.probe_g(),
    );
    x.goto(2);
    tally.check(
        "G1",
        "rec=3 a=100 g= sG=0 rv= rs= rCnt= $$r=4 cQ=1 cR=2",
        &x.probe_g(),
    );
    x.goto(0);
    x.set("g", 1, n(11));
    tally.check(
        "G2",
        "rec=1 a=7 g=11 sG=22 rv= rs= rCnt= $$r=6 cQ=1 cR=2",
        &x.probe_g(),
    );
    x.goto(2);
    tally.check(
        "G3",
        "rec=3 a=100 g=11 sG=22 rv= rs= rCnt= $$r=8 cQ=1 cR=2",
        &x.probe_g(),
    );
    x.goto(1);
    tally.check(
        "G4",
        "rec=2 a=100 g=11 sG=22 rv= rs= rCnt= $$r=10 cQ=1 cR=2",
        &x.probe_g(),
    );

    // R0–R5: `rel` records (k, v) = (7, 10), (7, 5), (100, 1).
    let rel = x.rel.unwrap();
    for (k, v) in [(7, 10), (7, 5), (100, 1)] {
        let r = x.db.new_record(rel);
        x.set_rel(r, "k", n(k));
        x.set_rel(r, "v", n(v));
    }
    tally.check(
        "R0",
        "layout table=rel rec=3 k=100 v=1 | from rel: a=100 sCnt=100 rs=1",
        &x.probe_rel(2),
    );
    tally.check(
        "R1",
        "layout table=rel rec=1 k=7 v=10 | from rel: a=7 sCnt=7 rs=15",
        &x.probe_rel(0),
    );
    x.goto(0);
    x.set_var("$$r", 12);
    tally.check(
        "R2",
        "rec=1 a=7 rv=10 rs=15 rCnt=10 $$r=13 sCnt=7 $$s=15",
        &x.probe_r(),
    );
    tally.check(
        "R2b",
        "rec=1 a=7 rv=10 rs=15 rCnt=10 $$r=14 sCnt=7 $$s=15",
        &x.probe_r(),
    );
    x.goto(2);
    tally.check(
        "R3",
        "rec=3 a=100 rv=1 rs=1 rCnt=1 $$r=16 sCnt=100 $$s=15",
        &x.probe_r(),
    );
    x.set_rel(0, "v", n(20));
    x.goto(0);
    tally.check(
        "R4",
        "rec=1 a=7 rv=20 rs=25 rCnt=20 $$r=19 sCnt=7 $$s=15",
        &x.probe_r(),
    );
    x.set("a", 1, n(100));
    tally.check(
        "R5",
        "rec=1 a=100 rv=1 rs=1 rCnt=1 $$r=21 sCnt=100 $$s=16",
        &x.probe_r(),
    );
    tally.finish();
}

#[test]
fn cal03_definitions() {
    let mut tally = Tally::new("§3.1 definitions");
    let mut x = File::new();
    let t = x.t;
    x.new_record();
    x.new_record();

    let e = x.db.define(
        t,
        "sSelf",
        1,
        Def::Calc {
            formula: "sSelf + 1",
            store: true,
            skip_empty: false,
        },
    );
    let got = format!(
        "{:?} {} created={}",
        e.as_ref().err(),
        e.as_ref()
            .err()
            .and_then(DefineError::message)
            .unwrap_or(""),
        x.db.field(t, "sSelf").is_some()
    );
    tally.check(
        "D01",
        "Some(SelfReference) La rubrique indiquée est introuvable. created=false",
        &got,
    );

    // D02, D03: cQ was changed in File::new (`cQ + 1`, then `cR + 1`).
    let d02 = x.db.define(
        t,
        "cQ",
        1,
        Def::Calc {
            formula: "cQ + 1",
            store: true,
            skip_empty: false,
        },
    );
    tally.check(
        "D02",
        "accepted",
        if d02.is_ok() { "accepted" } else { "refused" },
    );
    calc(&mut x.db, t, "cQ", 1, "cR + 1");
    x.new_record();
    let vals: Vec<String> = (0..3)
        .map(|r| format!("{}/{}", x.text(t, r, "cQ"), x.text(t, r, "cR")))
        .collect();
    tally.check("D03", "1/2 1/2 1/2", &vals.join(" "));

    x.globals_and_rel();
    let listing = |x: &File, f: &str| {
        let fi = x.f(f);
        let c = x.db.tables[t].fields[fi].calc.as_ref().unwrap();
        format!(
            "{f}:{}",
            if c.listed_unstored {
                "Non mémorisé"
            } else {
                "stored"
            }
        )
    };
    let d04 = ["rv", "rs", "rCnt"].map(|f| listing(&x, f)).join(" ");
    tally.check(
        "D04",
        "rv:Non mémorisé rs:Non mémorisé rCnt:Non mémorisé",
        &d04,
    );
    let sg = x.f("sG");
    tally.check(
        "D05",
        "sG:stored evaluated-unstored",
        &format!(
            "{} {}",
            listing(&x, "sG"),
            if x.db.stored((t, sg)) {
                "evaluated-stored"
            } else {
                "evaluated-unstored"
            }
        ),
    );

    // D06: on a fresh file, `g` set in two records, then made global.
    let mut y = File::new();
    y.new_record();
    y.set("g", 1, n(3));
    y.new_record();
    y.set("g", 1, n(9));
    let g = y.f("g");
    y.db.set_global(t, g, true);
    let d06 = format!(
        "{} global={} g={}/{}",
        GLOBAL_TOGGLE_ALERT,
        y.db.tables[t].fields[g].global,
        y.text(t, 0, "g"),
        y.text(t, 1, "g")
    );
    tally.check(
        "D06",
        "L'activation ou la désactivation du stockage global entraînera la perte de toutes les données existantes de la rubrique. Poursuivre malgré tout ? global=true g=/",
        &d06,
    );
    // D07: the listing's formula text in French belongs to LOC-02.
    tally.check("D07", "uCnt:Non mémorisé", &listing(&x, "uCnt"));
    tally.finish();
}

#[test]
fn cal03_layout_after_definitions() {
    let mut tally = Tally::new("§3.3 layout");
    // Record 1 exists, all data empty, before the calculations.
    let mut db = Db::new(loc());
    let t = db.add_table("cal03_test");
    for (f, reps) in [("a", 1), ("b", 1), ("g", 1), ("r", 3)] {
        data(&mut db, t, f, reps);
    }
    db.new_record(t);
    let mut x = File {
        db,
        t,
        rel: None,
        rec: 0,
        shown: Vec::new(),
    };
    x.calcs();
    let show = |f: &str| x.text(t, 0, f).replace(',', " ");
    for (f, e) in [
        ("uCnt", ""),
        ("sCnt", ""),
        ("eOn", ""),
        ("eOff", "x"),
        ("sG", "0"),
        ("sDep", "0"),
        ("cSrc", "1 2 3"),
        ("cDbl", "2 4 6"),
        ("cMix", "1 2 3"),
        ("cOne", "1"),
        ("cRr", "0 0 0"),
        ("cQ", "1"),
        ("cR", "2"),
    ] {
        tally.check(f, e, &show(f));
    }
    tally.finish();
}

/// §2.1–§2.7 rules beyond the probes: references, order, `field[n]`.
#[test]
fn cal03_dependencies() {
    let mut tally = Tally::new("§2 dependencies");
    let mut x = File::new();
    x.globals_and_rel();
    let t = x.t;
    x.db.custom_functions.push(CustomFunction {
        name: "cfA".into(),
        params: vec!["p".into()],
        body: "p + b + If ( 0 ; cfA ( p ) )".into(),
    });
    let refs = |x: &mut File, name: &str, formula: &str| {
        let f = calc(&mut x.db, t, name, 1, formula);
        let c = x.db.tables[t].fields[f].calc.as_ref().unwrap();
        c.refs
            .iter()
            .map(|r| match &r.table {
                Some(o) => format!("{o}::{}", r.name),
                None => r.name.clone(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    tally.check(
        "refs Let",
        "a b",
        &refs(&mut x, "k1", "Let($$s=$$s+1; a + b)"),
    );
    tally.check("refs related", "rel::v", &refs(&mut x, "k2", "Sum(rel::v)"));
    tally.check("refs custom body", "a b", &refs(&mut x, "k3", "cfA ( a )"));
    tally.check(
        "refs Evaluate",
        "a b",
        &refs(&mut x, "k4", "Evaluate ( \"g\" ; [a ; b] )"),
    );
    tally.check(
        "refs qualified",
        "cal03_test::r",
        &refs(&mut x, "k5", "cal03_test::r[2]"),
    );
    let order: Vec<String> =
        x.db.order()
            .iter()
            .map(|&(tb, f)| x.db.tables[tb].fields[f].name.clone())
            .filter(|n| ["sCnt", "sDep", "cQ", "cR", "cSrc", "cOne"].contains(&n.as_str()))
            .collect();
    tally.check("order", "sCnt sDep cSrc cOne cQ cR", &order.join(" "));
    let a = x.f("a");
    let deps: Vec<String> =
        x.db.dependents((t, a))
            .iter()
            .map(|&(tb, f)| x.db.tables[tb].fields[f].name.clone())
            .collect();
    tally.check(
        "dependents of a",
        "uCnt sCnt eOn eOff sDep cMix rv rs rCnt k1 k2 k3 k4",
        &deps.join(" "),
    );
    x.new_record();
    for (i, v) in [4, 5, 6].into_iter().enumerate() {
        x.set("r", i + 1, n(v));
    }
    x.set("a", 1, n(7));
    let e = |src: &str| x.db.evaluate(t, 0, src).text(loc());
    tally.check("cMix[2]", "2", &e("cal03_test::cMix[2]"));
    tally.check("r[3]", "6", &e("r[3]"));
    tally.check("cOne", "1", &e("cOne"));
    tally.check("k5 = r[2]", "5", &e("k5"));
    tally.finish();
}

/// CAL-03 v1.1 vectors X01–X03 on a model of the file `er`. 🔸 The spec
/// does not give `er`'s data: `C` is related by `k`, record 1 has 10
/// related `C` records (`cT` = 11), and `un = a + 1` is unstored. `Count`
/// is not in cal01 yet: `cRel` is `Sum ( C::id )` with every `id` = 1.
#[test]
fn cal03_v11() {
    let mut tally = Tally::new("v1.1 er");
    let mut db = Db::new(loc());
    let t = db.add_table("er");
    let c = db.add_table("C");
    for (f, reps) in [("a", 1), ("k", 1), ("r", 3)] {
        data(&mut db, t, f, reps);
    }
    for f in ["id", "k"] {
        data(&mut db, c, f, 1);
    }
    db.relationships.push(cal01::recalc::Relationship {
        left: ("er".into(), "k".into()),
        right: ("C".into(), "k".into()),
    });
    let r1 = db.new_record(t);
    db.set(t, r1, 1, 1, n(1));
    for _ in 0..10 {
        let r = db.new_record(c);
        db.set(c, r, 0, 1, n(1));
        db.set(c, r, 1, 1, n(1));
    }
    let defs = [
        ("cA1", 3, "r * 10", true, false),
        ("cA2", 3, "r * 10", true, true),
        ("c11", 1, "1 + 1", true, true),
        ("cRel", 1, "Sum ( C::id )", true, true),
        ("cT", 1, "cRel + 1", true, true),
        ("un", 1, "a + 1", false, true),
        ("cT2", 1, "un + 1", true, true),
    ];
    for (name, reps, formula, store, skip) in defs {
        calc_opt(&mut db, t, name, reps, formula, store, skip);
    }
    let r2 = db.new_record(t);
    let text = |db: &Db, rec: usize, name: &str| {
        let f = db.field(t, name).unwrap();
        let vals = db.read_all(t, rec, f);
        vals.iter()
            .map(|v| v.to_text(loc()))
            .collect::<Vec<_>>()
            .join(",")
    };
    let both = |db: &Db, name: &str| format!("{} / {}", text(db, r1, name), text(db, r2, name));
    let x01 = ["cA1", "cA2", "c11", "cT"]
        .map(|f| format!("{f}={}", both(&db, f)))
        .join("; ");
    tally.check(
        "X01",
        "cA1=0,0,0 / 0,,; cA2=,, / ,,; c11=2 / 2; cT=11 / ",
        &x01,
    );
    let flags = |db: &Db, names: &[&str]| {
        names
            .iter()
            .map(|f| format!("{f}={:04X}", db.w4((t, db.field(t, f).unwrap()))))
            .collect::<Vec<_>>()
            .join(" ")
    };
    tally.check(
        "X02",
        "cA1=0000 cA2=0000 c11=0008 cRel=000A cT=000A cT2=0002",
        &flags(&db, &["cA1", "cA2", "c11", "cRel", "cT", "cT2"]),
    );
    let listed = ["cRel", "cT", "cT2", "un"]
        .map(|f| {
            let fi = db.field(t, f).unwrap();
            let l = db.tables[t].fields[fi]
                .calc
                .as_ref()
                .unwrap()
                .listed_unstored;
            format!("{f}:{}", if l { "Non mémorisé" } else { "stored" })
        })
        .join(" ");
    tally.check(
        "X02 listing",
        "cRel:Non mémorisé cT:stored cT2:stored un:Non mémorisé",
        &listed,
    );
    let r = db.field(t, "r").unwrap();
    db.set(t, r2, r, 2, n(5));
    let x03 = ["r", "cA1", "cA2"]
        .map(|f| format!("{f}={}", text(&db, r2, f)))
        .join(" ");
    tally.check("X03", "r=,5, cA1=0,50, cA2=,50,", &x03);
    tally.finish();
}

/// A chain of calculations as long as a table: finding what is stored and
/// in what order takes no stack for each.
#[test]
fn a_chain_of_many_calculations() {
    let t = std::thread::Builder::new().stack_size(256 << 10);
    let t = t.spawn(|| {
        let mut db = Db::new(loc());
        let t = db.add_table("t");
        data(&mut db, t, "f0", 1);
        for i in 1..=2000 {
            let formula = format!("f{} + 1", i - 1);
            calc_opt(&mut db, t, &format!("f{i}"), 1, &formula, true, true);
        }
        let last = db.field(t, "f2000").unwrap();
        assert!(db.stored((t, last)));
        assert_eq!(db.order(), (1..=2000).map(|f| (t, f)).collect::<Vec<_>>());
    });
    t.unwrap().join().unwrap();
}
