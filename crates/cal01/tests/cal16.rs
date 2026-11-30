//! CAL-16 §3 vectors (aggregate and repeating functions) and the CAL-33
//! v1.1 result types (T01), on a model of the file `agg` built with
//! [`cal01::recalc`]. Each section prints a summary (`--nocapture`).
//!
//! Fixture (FND-01/FND-03 data as far as CAL-16 gives it): table `fnd`
//! with 9 records, `id` = record number, `n`, `t`, `r` (3 repetitions) and
//! the calculation `cE` (3 repetitions); table `C` related by
//! `fnd::id = C::g`. Parent 1 has 10 children, the second (child 11) with
//! empty `n` and `t`; parent 3 has 4; parent 4 none. Stored values are the
//! texts as typed. `n` (both tables) and `r` have the number type.
//!
//! v1.1: R03 and B19 take the second session's values (Count 3, Average
//! 18 over the related `17, 18, 19, abc`); the first session's are kept
//! as 🔸 notes.
#![allow(clippy::panic, clippy::unwrap_used)]

use cal01::recalc::{Db, Def, Relationship};
use cal01::{CustomFunction, LocaleElements, MemoryContext, Value};

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

fn txt(s: &str) -> Value {
    Value::Text(s.into())
}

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
        println!("CAL-16 {}: {pass}/{total} pass", self.section);
        for (id, e, g) in &self.rows {
            if e != g {
                println!("  FAIL {id}\n    expected {e}\n    got      {g}");
            }
        }
        assert_eq!(pass, total, "failures in {}", self.section);
    }
}

struct File {
    db: Db,
    t: usize,
}

impl File {
    fn new() -> File {
        let mut db = Db::new(loc());
        let t = db.add_table("fnd");
        let c = db.add_table("C");
        for (f, reps) in [("id", 1), ("n", 1), ("t", 1), ("r", 3)] {
            db.define(t, f, reps, Def::Data).unwrap();
        }
        for f in ["g", "n", "t"] {
            db.define(c, f, 1, Def::Data).unwrap();
        }
        for (tb, name) in [(t, "n"), (t, "r"), (c, "n")] {
            let f = db.field(tb, name).unwrap();
            db.tables[tb].fields[f].number = true;
        }
        db.relationships.push(Relationship {
            left: ("fnd".into(), "id".into()),
            right: ("C".into(), "g".into()),
        });
        let f = |db: &Db, t: usize, name: &str| db.field(t, name).unwrap();
        let (id, n, tt, r) = (
            f(&db, t, "id"),
            f(&db, t, "n"),
            f(&db, t, "t"),
            f(&db, t, "r"),
        );
        for k in 1..=9 {
            let rec = db.new_record(t);
            db.set(t, rec, id, 1, txt(&k.to_string()));
        }
        db.set(t, 1, n, 1, txt("1"));
        db.set(t, 2, tt, 1, txt("jean-pierre Martin"));
        for (rec, vals) in [
            (0, ["2", "", "6"]),
            (1, ["1", "x", "3"]),
            (4, ["1", "2", "3"]),
        ] {
            for (i, v) in vals.iter().enumerate() {
                db.set(t, rec, r, i + 1, txt(v));
            }
        }
        let (g, cn, ct) = (f(&db, c, "g"), f(&db, c, "n"), f(&db, c, "t"));
        let children: [(&str, &[&str]); 2] = [
            (
                "1",
                &["12,5", "", "20", "-0,5", "3", "4", "5", "6", "7", "8"],
            ),
            ("3", &["17", "18", "19", "abc"]),
        ];
        for (parent, ns) in children {
            for v in ns {
                let rec = db.new_record(c);
                db.set(c, rec, g, 1, txt(parent));
                db.set(c, rec, cn, 1, txt(v));
                db.set(c, rec, ct, 1, txt(if v.is_empty() { "" } else { "t" }));
            }
        }
        let def = Def::Calc {
            formula: "Extend ( n ) * 10 + Get ( CalculationRepetitionNumber )",
            store: true,
            skip_empty: false,
        };
        db.define(t, "cE", 3, def).unwrap();
        let def = Def::Calc {
            formula: "n * 10 + Get ( CalculationRepetitionNumber )",
            store: true,
            skip_empty: false,
        };
        db.define(t, "cN", 3, def).unwrap();
        File { db, t }
    }

    /// The Data Viewer text on record `rec` (from 1), `¶` shown `/`.
    fn dv(&self, rec: usize, src: &str) -> String {
        self.db
            .evaluate(self.t, rec - 1, src)
            .text(loc())
            .replace('\r', "/")
    }

    fn reps(&self, rec: usize, name: &str) -> String {
        let f = self.db.field(self.t, name).unwrap();
        let vals = self.db.read_all(self.t, rec - 1, f);
        vals.iter()
            .map(|v| v.to_text(loc()))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// `name=value` for each function over `arg`, space-separated.
    fn row(&self, rec: usize, items: &[(&str, &str)], arg: &str) -> String {
        items
            .iter()
            .map(|(k, f)| format!("{k}={}", self.dv(rec, &format!("{f} ( {arg} )"))))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[test]
fn arguments() {
    let f = File::new();
    let mut s = Tally::new("§3 arguments (A, B)");
    let cases: &[(&str, &str, &str)] = &[
        (
            "A01",
            r#"Count ( 1 ; 2 ; "" ; "x" ; "3" ) & "|" & Sum ( 1 ; 2 ; "" ; "x" ; "3" ; "1,5" ) & "|" & Average ( 1 ; 2 ; "" ; "x" ; 3 )"#,
            "4|7,5|2",
        ),
        (
            "A03",
            "StDev ( 1;2;3;4 ) & \"|\" & StDevP ( 1;2;3;4 ) & \"|\" & Variance ( 1;2;3;4 ) & \"|\" & VarianceP ( 1;2;3;4 )",
            "1,2909944487358056|1,1180339887498948|1,6666666666666667|1,25",
        ),
        ("A05a", r#"List ( 1 ; "" ; "a" ; "b¶c" ; "" )"#, "1/a/b/c"),
        ("A05b", r#"ValueCount ( List ( 1 ; "" ; "a" ) )"#, "2"),
        ("B01", r#"Min ( 3;1;"";2 )"#, "1"),
        ("B02", r#"Max ( 3;1;"";2 )"#, "3"),
        ("B03", r#"Min ( "b";"a" )"#, "a"),
        ("B04", r#"Max ( "x";5 )"#, "5"),
        ("B05", r#"Min ( "";"" )"#, ""),
        ("B06", r#"Max ( "x";"y" )"#, "y"),
        ("B16", r#"Average ( "x" ; 1 ; 3 )"#, "2"),
        ("B18", "Min ( -0,5 ; 2 )", "-,5"),
        // v1.4: a constant text without a number sorts below every number.
        ("B40/Min a 1", r#"Min ( "a" ; 1 )"#, "a"),
        ("B40/Max a 1", r#"Max ( "a" ; 1 )"#, "1"),
        ("B40/Min a b", r#"Min ( "a" ; "b" )"#, "a"),
    ];
    for (id, src, want) in cases {
        s.check(id, want, &f.dv(1, src));
    }
    // v1.1 (🔸 the first session gave 13,5/13,5).
    s.check(
        "B19",
        "18/18",
        &f.dv(
            3,
            r#"Average ( C::n ) & "/" & Sum ( C::n ) / Count ( C::n )"#,
        ),
    );
    s.finish();
}

#[test]
fn refused_constant() {
    let f = File::new();
    let mut s = Tally::new("§3 one constant argument (E)");
    for (id, src) in [
        ("E01", "Count ( 5 )"),
        ("E02", r#"Count ( "" )"#),
        ("E03", r#"Sum ( "x" )"#),
        ("E04", "StDev ( 5 )"),
        ("E05", r#"Average ( "" )"#),
    ] {
        let out = f.db.evaluate(f.t, 1, src);
        let got = format!("{}|{}", out.error, out.text(loc()));
        s.check(id, "1214|?", &got);
    }
    s.check(
        "E01/Evaluate",
        "1214|?",
        &f.dv(
            2,
            r#"EvaluationError ( Evaluate ( "Count ( 5 )" ) ) & "|" & Evaluate ( "Count ( 5 )" )"#,
        ),
    );
    // v1.1: any single argument that is not a field (F01–F11, F13–F15;
    // the IDs follow the spec's list order).
    for (id, src) in [
        ("F01", "List ( 5 )"),
        ("F02", "Min ( 5 )"),
        ("F03", "Max ( 5 )"),
        ("F04", "Variance ( 5 )"),
        ("F05", "VarianceP ( 5 )"),
        ("F06", "StDevP ( 5 )"),
        ("F07", "Last ( 5 )"),
        ("F08", "GetRepetition ( 5 ; 1 )"),
        ("F09", "Extend ( 5 )"),
        ("F10", "Sum ( 1 + 2 )"),
        ("F11", "Count ( -5 )"),
        ("F13", "Average ( 2 * 3 )"),
        ("F14", r#"List ( "a" & "b" )"#),
        ("F15", "Sum ( fnd::n + 1 )"),
    ] {
        let out = f.db.evaluate(f.t, 1, src);
        let got = format!("{}|{}", out.error, out.text(loc()));
        s.check(id, "1214|?", &got);
    }
    for (id, src, want) in [
        ("E06", "Count ( 1 ; 2 )", "0|2"),
        ("E07", "Count ( fnd::n )", "0|1"),
        ("E08", "Sum ( fnd::r )", "0|4"),
    ] {
        let e = format!(r#"EvaluationError ( Evaluate ( "{src}" ) ) & "|" & Evaluate ( "{src}" )"#);
        s.check(id, want, &f.dv(2, &e));
    }
    s.finish();
}

#[test]
fn related() {
    let f = File::new();
    let mut s = Tally::new("§3 related values (R)");
    let items = [
        ("cnt", "Count"),
        ("sum", "Sum"),
        ("avg", "Average"),
        ("min", "Min"),
        ("max", "Max"),
        ("sd", "StDev"),
        ("sdp", "StDevP"),
        ("var", "Variance"),
        ("varp", "VarianceP"),
        ("list", "List"),
        ("last", "Last"),
    ];
    let row = |rec: usize| {
        let cnt_t = f.dv(rec, "Count ( C::t )");
        let all = f.row(rec, &items, "C::n");
        let (cnt, rest) = all.split_once(' ').unwrap();
        format!("{cnt} cntT={cnt_t} {rest}")
    };
    s.check(
        "R01",
        "cnt=9 cntT=9 sum=65 avg=7,2222222222222222 min=-,5 max=20 sd=5,9797110669700793 \
         sdp=5,637725659987718 var=35,7569444444444444 varp=31,7839506172839506 \
         list=12,5/20/-0,5/3/4/5/6/7/8 last=8",
        &row(1),
    );
    // v1.1 §2.2: Count 3 and Average 18 (🔸 the first session gave 4 and
    // 13,5); `C::t` is a text field, all four counted.
    s.check(
        "R03",
        "cnt=3 cntT=4 sum=54 avg=18 min=17 max=19 sd=1 sdp=,816496580927726 var=1 \
         varp=,6666666666666667 list=17/18/19/abc last=abc",
        &row(3),
    );
    s.check(
        "R04",
        "cnt=0 cntT=0 sum= avg= min= max= sd= sdp= var= varp= list= last=",
        &row(4),
    );
    s.finish();
}

#[test]
fn repetitions() {
    let f = File::new();
    let mut s = Tally::new("§3 repeating field (P, X)");
    let items = [
        ("cnt", "Count"),
        ("sum", "Sum"),
        ("avg", "Average"),
        ("min", "Min"),
        ("max", "Max"),
        ("list", "List"),
        ("last", "Last"),
        ("sd", "StDev"),
    ];
    for (id, rec, want) in [
        (
            "P01",
            1,
            "r=2,,6 cnt=2 sum=8 avg=4 min=2 max=6 list=2/6 last=6 sd=2,8284271247461901",
        ),
        (
            "P02",
            2,
            "r=1,x,3 cnt=3 sum=4 avg=2 min=1 max=3 list=1/x/3 last=3 sd=1,414213562373095",
        ),
    ] {
        let got = format!("r={} {}", f.reps(rec, "r"), f.row(rec, &items, "fnd::r"));
        s.check(id, want, &got);
    }
    s.check(
        "X01",
        "6|?|?|6|||?|jean-pierre Martin|?|?",
        &f.dv(
            1,
            "GetRepetition ( r;3 ) & \"|\" & GetRepetition ( r;4 ) & \"|\" & GetRepetition ( r;0 ) \
             & \"|\" & r[3] & \"|\" & Last ( fnd::n ) & \"|\" & GetNthRecord ( C::n;2 ) & \"|\" \
             & GetNthRecord ( C::n;99 ) & \"|\" & GetNthRecord ( fnd::t;3 ) & \"|\" \
             & GetNthRecord ( fnd::t;999 ) & \"|\" & GetNthRecord ( fnd::t;0 )",
        ),
    );
    let got = format!(
        "n={} cE={} ext={}",
        f.dv(2, "n"),
        f.reps(2, "cE"),
        f.dv(2, "Extend ( n )")
    );
    s.check("X02", "n=1 cE=11,12,13 ext=1", &got);
    // Without Extend, repetitions 2… read `n` as empty (CAL-03 §2.7).
    s.check("X02/no Extend", "11,2,3", &f.reps(2, "cN"));
    s.finish();
}

/// v1.1: one value (F20) and the same text in three forms (§2.2).
#[test]
fn one_value_and_text() {
    let mut f = File::new();
    let mut s = Tally::new("§2.1–§2.2 v1.1 one value, text in three forms (F20)");
    let r = f.db.field(f.t, "r").unwrap();
    for (i, v) in ["3", "", ""].iter().enumerate() {
        f.db.set(f.t, 2, r, i + 1, txt(v));
    }
    let items = [
        ("avg", "Average"),
        ("sdp", "StDevP"),
        ("sd", "StDev"),
        ("var", "Variance"),
        ("varp", "VarianceP"),
    ];
    s.check(
        "F20",
        "avg=3 sdp=0 sd=? var=? varp=?",
        &f.row(3, &items, "fnd::r"),
    );
    f.db.set(f.t, 1, r, 2, txt("abc"));
    let items = [("avg", "Average"), ("sum", "Sum"), ("cnt", "Count")];
    for (id, rec, arg, want) in [
        ("abc/arguments", 2, r#"1 ; "abc" ; 3"#, "avg=2 sum=4 cnt=3"),
        ("abc/repetitions", 2, "fnd::r", "avg=2 sum=4 cnt=3"),
        ("abc/related", 3, "C::n", "avg=18 sum=54 cnt=3"),
    ] {
        s.check(id, want, &f.row(rec, &items, arg));
    }
    s.finish();
}

/// v1.2 §2.1: a lone bare name is a field name (K03–K12).
#[test]
fn bare_name() {
    let mut f = File::new();
    let mut s = Tally::new("§2.1 v1.2 a single name (K)");
    // K03: `r[2]` alone sums the whole field (`1, x, 3` → 4).
    s.check("K03", "4", &f.dv(2, "Sum ( fnd::r[2] )"));
    s.check("K04", "4", &f.dv(2, "Sum ( fnd::r[1] ; fnd::r[3] )"));
    // v1.3 M01, record 5 `r` = 1, 2, 3: a lone `r[n]` is the whole field,
    // with two or more arguments the index counts.
    for (id, src, want) in [
        ("M01/Sum r[1]", "Sum ( r[1] )", "6"),
        ("M01/Sum r[2]", "Sum ( r[2] )", "6"),
        ("M01/Sum r[3]", "Sum ( r[3] )", "6"),
        ("M01/Count r[2]", "Count ( r[2] )", "3"),
        ("M01/List r[2]", "List ( r[2] )", "1/2/3"),
        ("M01/Max r[3]", "Max ( r[3] )", "3"),
        ("M01/Sum r[2];0", "Sum ( r[2] ; 0 )", "2"),
        ("M01/Sum r[2];r[3]", "Sum ( r[2] ; r[3] )", "5"),
    ] {
        s.check(id, want, &f.dv(5, src));
    }
    let mut mem = MemoryContext {
        table: "fnd".into(),
        ..MemoryContext::default()
    };
    for (id, src) in [
        ("K05", "Let ( x = 5 ; Sum ( x ) )"),
        ("K06", "Let ( $v = 5 ; Sum ( $v ) )"),
    ] {
        s.check(
            id,
            "<Rubrique manquante>",
            &cal01::data_viewer(src, loc(), &mut mem),
        );
        let e = format!(r#"EvaluationError ( Evaluate ( "{src}" ) )"#);
        s.check(&format!("{id}/Evaluate 🔸"), "102", &f.dv(1, &e));
    }
    s.check("K07", "6", &f.dv(1, "Let ( x = 5 ; Sum ( x ; 1 ) )"));
    // Custom functions: `Sum ( p )` is accepted when saved.
    let cf = |name: &str, body: &str| CustomFunction {
        name: name.into(),
        params: vec!["p".into()],
        body: body.into(),
    };
    let saved = cal01::parse_function("Sum ( p )", &["p".into()], loc(), &mem).is_ok();
    s.check("K10/saved", "true", &saved.to_string());
    f.db.custom_functions = vec![cf("cfS", "Sum ( p )"), cf("cfS2", "Sum ( p ; 0 )")];
    s.check("K10", "8", &f.dv(1, "cfS ( fnd::r )"));
    let out = f.db.evaluate(f.t, 0, "cfS ( 5 )");
    s.check(
        "K11",
        "102|?",
        &format!("{}|{}", out.error, out.text(loc())),
    );
    s.check("K12", "5", &f.dv(1, "cfS2 ( 5 )"));
    s.finish();
}

#[test]
fn result_types() {
    let f = File::new();
    let mut s = Tally::new("§3 result types (T01, CAL-33 v1.1)");
    s.check(
        "T01",
        "1|1|1|0|1",
        &f.dv(
            9,
            "(Get ( RecordNumber ) < 10) & \"|\" & (Get ( RecordID ) < 10) & \"|\" \
             & (Count ( 1;1;1;1;1;1;1;1;1 ) < 10) & \"|\" & (\"9\" < \"10\") & \"|\" & (9 < 10)",
        ),
    );
    // A context giving the values as text: `get.rs` types them as numbers.
    let mut ctx = MemoryContext {
        table: "fnd".into(),
        gets: vec![
            ("RecordNumber".into(), txt("9")),
            ("RecordID".into(), txt("9")),
        ],
        ..MemoryContext::default()
    };
    let out = cal01::evaluate(
        "(Get ( RecordNumber ) < 10) & (Get ( RecordID ) < 10)",
        loc(),
        &mut ctx,
    );
    s.check("T01/text context", "11", &out.text(loc()));
    s.finish();
}
