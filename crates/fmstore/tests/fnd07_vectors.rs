//! FND-07 through [`fmstore::runtime`]: step 150 on a synthetic `qf`-like
//! file (records 1-33 of FND-01 §3.1 with `t`, `n`, `d`, `id`, `g` =
//! `Div ( id ; 10 )`, the occurrence `C` related by `id = C::g`), a layout
//! with the field objects `t n d id C::t C::n`, and the layout's `F1`
//! bit (S02). The runtime has no unstored calculations, so terms that
//! need `un` / `uR` (Q06) are checked against the stored fields only.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, NewKind, Place, Views, add_object, create_layout, field_record, read_layout_header,
    read_layouts, set_layout_views,
};
use fmstore::occurrences::{OccDef, create_occurrence};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::relations::{Criterion, Op, RelDef, create_relationship};
use fmstore::runtime::quickfind::{
    PERFORM_QUICK_FIND, perform_quick_find, quick_find_enabled, set_quick_find,
};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, FieldRef, ScriptDef, create_script, read_scripts, set_error_capture, show_all,
};
use fmstore::tables::{Author, create_table};
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user",
    account: "Admin",
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn c(src: &str) -> scripts::Calc {
    scripts::Calc {
        source: src.as_bytes().to_vec(),
        exec: src.as_bytes().to_vec(),
    }
}

/// The calculation's source is its text.
struct Eval;

impl Calc for Eval {
    fn eval(&mut self, f: &scripts::Calc, _rt: &mut Runtime) -> Result<Value, u16> {
        Ok(Value::Text(String::from_utf8_lossy(&f.source).into_owned()))
    }
    fn text(&self, v: &Value) -> String {
        match v {
            Value::Text(s) => s.clone(),
            v => v.to_text(fmlocale::fr_fr()),
        }
    }
    fn truth(&self, _v: &Value) -> bool {
        false
    }
}

struct Qf {
    file: Vec<u8>,
    table: u32,
    layout: u32,
    /// Field object ids by field name.
    objects: BTreeMap<&'static str, u32>,
}

fn qf() -> Qf {
    let lay = Layout::default();
    let f = &mut ok(fmstore::tree::build_items(Header::new(0x1000), &[], lay));
    let t = ok(create_table(f, "fnd", WHO, lay));
    let mut ids = BTreeMap::new();
    for (name, ty) in [
        ("t", DataType::Text),
        ("n", DataType::Number),
        ("d", DataType::Date),
        ("id", DataType::Number),
        ("g", DataType::Number),
    ] {
        let (id, _) = ok(create_field(
            f,
            t.id,
            name,
            &NewField::standard(ty),
            WHO,
            lay,
        ));
        ids.insert(name, id);
    }
    let info = ok(FieldInfo::from_catalog(f, t.id));
    let data = include_str!("../../find/tests/fnd_data.tsv");
    for line in data.lines().skip(1) {
        let col: Vec<&str> = line.split('\t').collect();
        let i: u32 = col[0].parse().unwrap_or(0);
        if i > 33 {
            continue;
        }
        let mut r = Record::default();
        let g = (i / 10).to_string();
        for (name, v) in [
            ("id", col[0]),
            ("g", g.as_str()),
            ("t", col[1]),
            ("n", col[2]),
            ("d", col[3]),
        ] {
            if !v.is_empty() {
                let fid = ok(u16::try_from(ids[name]));
                r.fields.entry(fid).or_default().insert(1, v.to_string());
            }
        }
        assert_eq!(ok(create_record(f, t.id, &r, &info, lay)), i);
    }
    let cocc = ok(create_occurrence(f, "C", &OccDef::new(0, t.id), WHO, lay));
    ok(create_relationship(
        f,
        &RelDef::new(
            t.occurrence,
            cocc,
            vec![Criterion {
                op: Op::Eq,
                field1: ids["id"],
                field2: ids["g"],
            }],
        ),
        WHO,
        lay,
    ));
    let layout = ok(create_layout(
        f,
        "fnd",
        t.occurrence,
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));
    let mut objects = BTreeMap::new();
    for (i, (key, occ, name)) in [
        ("t", t.occurrence, "t"),
        ("n", t.occurrence, "n"),
        ("d", t.occurrence, "d"),
        ("id", t.occurrence, "id"),
        ("C::t", cocc, "t"),
        ("C::n", cocc, "n"),
    ]
    .into_iter()
    .enumerate()
    {
        let top = 20.0 + 30.0 * i as f64;
        let b = Bounds {
            top,
            left: 10.0,
            bottom: top + 22.0,
            right: 200.0,
        };
        let fr = FieldRef {
            occurrence: occ,
            field: ids[name],
        };
        let id = ok(add_object(
            f,
            layout,
            field_record(b, fr, 0, None),
            Place::Auto,
            WHO,
            lay,
        ));
        objects.insert(key, id);
    }
    Qf {
        file: f.clone(),
        table: t.id,
        layout,
        objects,
    }
}

fn script(f: &mut Vec<u8>, name: &str, steps: Vec<scripts::Step>) -> u32 {
    let def = ScriptDef {
        name: name.into(),
        in_menu: true,
        full_access: false,
        steps,
    };
    ok(create_script(f, &def, None, WHO, Layout::default()))
}

/// Runs Quick Find on `text` (after Show All when `show_all`), and gives
/// (`Get ( LastError )`, found ids).
fn run(rt: &mut Runtime, sid: u32) -> (u16, String) {
    ok(rt.run(sid, Value::Text(String::new()), &mut Eval));
    let ids: Vec<String> = rt.found_ids().iter().map(u32::to_string).collect();
    (rt.last_error(), ids.join(" "))
}

#[test]
fn fnd07_runtime() {
    let mut q = qf();
    let all: String = (1..=33)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let y2020: String = [2, 3, 4, 5]
        .into_iter()
        .chain(14..=32)
        .map(|i: u32| i.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    // (id, text, error, found); no Show All before the S01 lines.
    let terms: Vec<(&str, &str, u16, String)> = vec![
        ("Q01", "jean", 0, "2 3 31".into()),
        ("Q02", "Jean Dupont", 0, "2 3".into()),
        ("Q03", "\"Jean Dupont\"", 0, "2".into()),
        ("Q04", "dup", 0, "2 3 7 30".into()),
        ("Q05", "pont", 401, all.clone()),
        // Q06 without `un` and `uR`: n, id, C::n, C::t.
        ("Q06", "10", 0, "2 4 10 25".into()),
        // Q07 without record 56.
        ("Q07", "1,5", 0, "2 5 22".into()),
        ("Q08", "15/01/2020", 0, "2".into()),
        ("Q09", "élève", 0, "1 15 16".into()),
        ("Q11", "*", 0, "1 13".into()),
        ("Q12", "=jean", 401, all.clone()),
        ("Q13", ">15", 0, "2 15 28".into()),
        ("Q16", "strasse", 0, "1 2 19 20".into()),
        ("Q17", "", 400, all.clone()),
        ("Q19", "jean martin", 0, "3".into()),
        ("Q21", "Dupontel", 0, "3 30".into()),
        ("Q23", "2020", 0, y2020),
        ("S01a", "jean", 0, "2 3 31".into()),
        ("S01b", "Dupont", 0, "2 3 7 30".into()),
        ("S01c", "zzzz", 401, "2 3 7 30".into()),
    ];
    let sids: Vec<u32> = terms
        .iter()
        .map(|(id, text, ..)| {
            let mut steps = vec![set_error_capture(true)];
            if !id.starts_with('S') {
                steps.push(show_all());
            }
            steps.push(perform_quick_find(c(text)));
            script(&mut q.file, id, steps)
        })
        .collect();
    // The step is stored with its calculation.
    let stored = ok(read_scripts(&q.file));
    let step = stored[&sids[0]]
        .steps
        .iter()
        .find(|s| s.code == PERFORM_QUICK_FIND)
        .unwrap_or_else(|| panic!("no step 150"));
    assert_eq!(
        step.parts.get(&0).and_then(|p| p.calc.as_ref()),
        Some(&c("jean"))
    );

    let mut rt = ok(Runtime::new(q.file.clone(), Layout::default(), q.table));
    ok(rt.enter_layout(q.layout));
    let mut tally = Tally::default();
    for ((id, text, err, want), sid) in terms.iter().zip(&sids) {
        let got = run(&mut rt, *sid);
        tally.check(id, got == (*err, want.clone()), || {
            format!("`{text}`: want {err} [{want}], got {got:?}")
        });
    }

    // Excluding `t` (in memory): `jean` is found through C::t only.
    rt.quick_find_excluded.insert((q.layout, q.objects["t"]));
    let got = run(&mut rt, sids[0]);
    tally.check("X01", got == (0, "3".into()), || format!("{got:?}"));
    rt.quick_find_excluded.clear();

    // S02: Quick Find off, F1 byte 6 08 → 88, entry and index alike (a
    // stored F1 first: Form view, as the test layout).
    let mut f = q.file.clone();
    let form = Views {
        default: 0,
        allowed: [true; 3],
    };
    ok(set_layout_views(
        &mut f,
        q.layout,
        form,
        WHO,
        Layout::default(),
    ));
    let before = ok(read_layouts(&f))[&q.layout].clone();
    ok(set_quick_find(
        &mut f,
        q.layout,
        false,
        WHO,
        Layout::default(),
    ));
    let after = ok(read_layouts(&f))[&q.layout].clone();
    let summary = ok(read_layout_header(&f)).summaries[&q.layout].clone();
    let b6 = |v: u64| v.to_be_bytes()[6];
    tally.check(
        "S02",
        quick_find_enabled(&before)
            && !quick_find_enabled(&after)
            && (b6(before.f1), b6(after.f1)) == (0x08, 0x88)
            && after.f1 == before.f1 | 0x8000
            && summary.f1 == after.f1,
        || {
            format!(
                "{:016X} → {:016X} / {:016X}",
                before.f1, after.f1, summary.f1
            )
        },
    );
    // LAY-07's views keep the bit.
    let v = Views {
        default: 1,
        allowed: [true; 3],
    };
    ok(set_layout_views(
        &mut f,
        q.layout,
        v,
        WHO,
        Layout::default(),
    ));
    let e = ok(read_layouts(&f))[&q.layout].clone();
    tally.check(
        "S02views",
        !quick_find_enabled(&e) && e.views() == v,
        || format!("{:016X}", e.f1),
    );
    // 🔸 A disabled layout: 400, found set unchanged.
    let mut rt2 = ok(Runtime::new(f.clone(), Layout::default(), q.table));
    ok(rt2.enter_layout(q.layout));
    let got = run(&mut rt2, sids[0]);
    tally.check("S02off", got == (400, all.clone()), || format!("{got:?}"));
    // Back on.
    ok(set_quick_find(
        &mut f,
        q.layout,
        true,
        WHO,
        Layout::default(),
    ));
    let e = ok(read_layouts(&f))[&q.layout].clone();
    tally.check("S02on", quick_find_enabled(&e) && e.views() == v, || {
        format!("{:016X}", e.f1)
    });

    tally.report("FND-07 runtime");
    assert!(tally.fail.is_empty());
}
