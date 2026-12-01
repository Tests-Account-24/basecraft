//! CAL-34 v1.0 (field and object `Get` functions): the §2.1 table, 10 states
//! × 11 values, on the file `c34` rebuilt through the API (a copy of
//! SCR-11's `nav` with the §2.1 data): layout `P` on `fnd` with `fnd::n`
//! named `fn`, an unnamed `fnd::t`, and a portal `po` on `C` holding `C::t`
//! named `pt`. The script logs every state; the find criterion is typed
//! between two scripts; the Data Viewer is an evaluation outside any script.
//! `cal34_summary` prints a tally (`--nocapture`).
#![allow(clippy::panic)]

use cal01::{LocaleElements, Value};
use fmformula::script_calc::{ScriptCalc, file_names};
use fmformula::{NameTable, compile};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, DISPLAY_EDIT, NewKind, NewObject, Place, add_object, create_layout, field_record,
    portal_record,
};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::relations::{Criterion, Op, RelDef, create_relationship};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, FieldRef, GoTo, PortalRow, ScriptDef, Step, create_script, enter_browse_mode,
    enter_find_mode, go_to_field, go_to_object, go_to_portal_row, go_to_record, link_branches,
    set_error_capture, set_variable,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

/// The 11 values of a §2.1 row, in its column order, then
/// `CalculationRepetitionNumber`.
const GETS: [&str; 11] = [
    "ActiveFieldContents",
    "ActiveFieldName",
    "ActiveFieldTableName",
    "ActiveLayoutObjectName",
    "ActivePortalRowNumber",
    "ActiveRecordNumber",
    "ActiveRepetitionNumber",
    "ActiveSelectionStart",
    "ActiveSelectionSize",
    "CalculationRepetitionNumber",
    "RecordNumber",
];

/// §2.1, one line per state (`|`-separated, plus `Get ( RecordNumber )`).
const TABLE: [(&str, &str); 10] = [
    ("no active field", "||||0|2|0|||1|2"),
    ("Go to Field fnd::n", "1|n|fnd|fn|0|2|1|2|0|1|2"),
    ("same, select all", "1|n|fnd|fn|0|2|1|1|1|1|2"),
    ("Go to Field fnd::t", "Jean Dupont|t|fnd||0|2|1|12|0|1|2"),
    ("Go to Object pt", "strasse|t|C|pt|0|2|1|8|0|1|2"),
    ("Go to Portal Row 2", "o'neil|t|C||2|2|1|7|0|1|2"),
    ("Go to Portal Row last", "2|t|C||6|2|1|2|0|1|2"),
    ("record 5, Go to Field fnd::n", "1,5|n|fnd|fn|0|5|1|4|0|1|5"),
    ("Find mode, >5 in n", ">5|n|fnd|fn|0|1|1|3|0|1|1"),
    ("back to Browse", "||||0|5|0|||1|5"),
];

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

fn b(top: f64) -> Bounds {
    Bounds {
        top,
        left: 10.0,
        bottom: top + 20.0,
        right: 200.0,
    }
}

struct C34 {
    f: Vec<u8>,
    names: NameTable,
    fnd_table: u32,
    p: u32,
    n: FieldRef,
    t: FieldRef,
    /// `P`'s named objects.
    named: Vec<(u32, &'static str)>,
}

impl C34 {
    fn new() -> Self {
        let lay = Layout::default;
        let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
        let fnd = ok(create_table(&mut f, "fnd", WHO, lay()));
        let c = ok(create_table(&mut f, "C", WHO, lay()));
        let add = |f: &mut Vec<u8>, t: &fmstore::tables::Created, n: &str, ty| FieldRef {
            occurrence: t.occurrence,
            field: ok(create_field(
                f,
                t.id,
                n,
                &NewField::standard(ty),
                WHO,
                lay(),
            ))
            .0,
        };
        let id = add(&mut f, &fnd, "id", DataType::Number);
        let t = add(&mut f, &fnd, "t", DataType::Text);
        let n = add(&mut f, &fnd, "n", DataType::Number);
        let ct = add(&mut f, &c, "t", DataType::Text);
        let cg = add(&mut f, &c, "g", DataType::Number);
        let u = |r: FieldRef| u16::try_from(r.field).unwrap_or(0);
        let rec = |vals: &[(FieldRef, String)]| {
            let mut r = Record::default();
            for (k, v) in vals {
                r.fields.entry(u(*k)).or_default().insert(1, v.clone());
            }
            r
        };
        let info = ok(FieldInfo::from_catalog(&f, fnd.id));
        for i in 1..=5u32 {
            let mut vals = vec![(id, i.to_string()), (t, format!("f{i}"))];
            match i {
                2 => vals.extend([(t, "Jean Dupont".into()), (n, "1".into())]),
                5 => vals.push((n, "1,5".into())),
                _ => {}
            }
            ok(create_record(&mut f, fnd.id, &rec(&vals), &info, lay()));
        }
        // Record 2's six related records, in portal order (no sort).
        let info = ok(FieldInfo::from_catalog(&f, c.id));
        for v in ["strasse", "o'neil", "c3", "c4", "c5", "2"] {
            let r = rec(&[(ct, v.into()), (cg, "2".into())]);
            ok(create_record(&mut f, c.id, &r, &info, lay()));
        }
        let def = RelDef::new(
            fnd.occurrence,
            c.occurrence,
            vec![Criterion {
                op: Op::Eq,
                field1: id.field,
                field2: cg.field,
            }],
        );
        ok(create_relationship(&mut f, &def, WHO, lay()));
        let p = ok(create_layout(
            &mut f,
            "P",
            fnd.occurrence,
            NewKind::Form,
            true,
            None,
            WHO,
            lay(),
        ));
        let field =
            |r: FieldRef, top: f64| NewObject::from(field_record(b(top), r, DISPLAY_EDIT, None));
        let put =
            |f: &mut Vec<u8>, o: NewObject, at: Place| ok(add_object(f, p, o, at, WHO, lay()));
        let o_fn = put(&mut f, field(n, 120.0), Place::Auto);
        put(&mut f, field(t, 150.0), Place::Auto);
        let po = NewObject::from(portal_record(
            Bounds {
                top: 300.0,
                left: 10.0,
                bottom: 480.0,
                right: 300.0,
            },
            c.occurrence,
            1,
            6.0,
            0x18,
        ));
        let o_po = put(&mut f, po, Place::Auto);
        let o_pt = put(&mut f, field(ct, 300.0), Place::Portal(o_po));
        let mut names = ok(file_names(&f));
        names.context = fnd.occurrence;
        C34 {
            f,
            names,
            fnd_table: fnd.id,
            p,
            n,
            t,
            named: vec![(o_fn, "fn"), (o_po, "po"), (o_pt, "pt")],
        }
    }

    fn c(&self, src: &str) -> scripts::Calc {
        let c = compile(src, loc(), &self.names).unwrap_or_else(|e| panic!("{src}: {e}"));
        scripts::Calc {
            source: c.source,
            exec: c.exec,
        }
    }

    /// The 11 values joined by `|`.
    fn gets(&self) -> scripts::Calc {
        let src = GETS.map(|g| format!("Get ( {g} )")).join(r#" & "|" & "#);
        self.c(&src)
    }

    /// Appends the 11 values and `;` to `$$L`.
    fn lg(&self) -> Step {
        set_variable("$$L", self.c(r#"$$L & $$G & ";""#), self.c("1"))
    }

    fn logged(&self) -> Vec<Step> {
        vec![set_variable("$$G", self.gets(), self.c("1")), self.lg()]
    }

    fn script(&self, f: &mut Vec<u8>, name: &str, steps: Vec<Step>) -> u32 {
        let mut all = vec![set_error_capture(true)];
        all.extend(steps);
        link_branches(&mut all);
        let def = ScriptDef {
            name: name.into(),
            in_menu: true,
            full_access: false,
            steps: all,
        };
        ok(create_script(f, &def, None, WHO, Layout::default()))
    }
}

/// Runs the §2.1 states; the log's lines and the runtime after (field
/// `n` active on record 5, browse mode).
fn run(c: &C34) -> (Vec<String>, Runtime) {
    let mut f = c.f.clone();
    let gf = |r: FieldRef, all: bool| go_to_field(Some((r, 1)), all, None);
    let mut a = vec![go_to_record(GoTo::ByCalc(c.c("2")))];
    for s in [
        vec![],
        vec![gf(c.n, false)],
        vec![gf(c.n, true)],
        vec![gf(c.t, false)],
        vec![go_to_object(c.c(r#""pt""#), None)],
        vec![go_to_portal_row(PortalRow::ByCalc(c.c("2")), false, false)],
        vec![go_to_portal_row(PortalRow::Last, false, false)],
        vec![go_to_record(GoTo::ByCalc(c.c("5"))), gf(c.n, false)],
    ] {
        a.extend(s);
        a.extend(c.logged());
    }
    a.extend([enter_find_mode(), gf(c.n, false)]);
    let mut bsteps = c.logged();
    bsteps.push(enter_browse_mode(false));
    bsteps.extend(c.logged());
    bsteps.push(gf(c.n, false));
    let sa = c.script(&mut f, "A", a);
    let sb = c.script(&mut f, "B", bsteps);
    let mut rt = ok(Runtime::new(f, Layout::default(), c.fnd_table));
    for &(id, n) in &c.named {
        rt.object_names.insert((c.p, id), n.into());
    }
    ok(rt.enter_layout(c.p));
    rt.set_variable("$$L", 1, Value::empty());
    let mut calc = ScriptCalc::new(loc(), "c34");
    ok(rt.run(sa, Value::empty(), &mut calc));
    for ch in ['>', '5'] {
        ok(rt.user_type(ch, &mut calc));
    }
    ok(rt.run(sb, Value::empty(), &mut calc));
    let log = rt.variable("$$L", 1).to_text(loc());
    let lines = log
        .split(';')
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    (lines, rt)
}

#[test]
fn cal34_summary() {
    let c = C34::new();
    let (lines, mut rt) = run(&c);
    let mut fails = vec![];
    let mut pass = 0;
    for (i, (state, want)) in TABLE.iter().enumerate() {
        let got = lines.get(i).map_or("<missing>", String::as_str);
        if got == *want {
            pass += 1;
        } else {
            fails.push(format!("{state}: want {want}, got {got}"));
        }
    }
    // §2.2 Data Viewer: field `n` is active (after script B), no script
    // runs: the field values are empty, the numbers 0, the record 5 and
    // CalculationRepetitionNumber 1.
    let mut calc = ScriptCalc::new(loc(), "c34");
    let dv = calc
        .eval(&c.gets(), &mut rt)
        .map(|v| v.to_text(loc()))
        .unwrap_or_else(|e| format!("error {e}"));
    let want_dv = "||||0|5|0|||1|5";
    if dv == want_dv {
        pass += 1;
    } else {
        fails.push(format!("Data Viewer: want {want_dv}, got {dv}"));
    }
    println!(
        "CAL-34 §2.1: {pass}/{} states ({} values each)",
        TABLE.len() + 1,
        GETS.len()
    );
    for f in &fails {
        println!("  FAIL {f}");
    }
    assert!(fails.is_empty(), "{fails:#?}");
}
