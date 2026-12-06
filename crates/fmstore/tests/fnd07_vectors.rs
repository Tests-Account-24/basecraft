//! FND-07 through [`fmstore::runtime`]: step 150 on a synthetic `qf`-like
//! file (records 1-33 of FND-01 §3.1 with `t`, `n`, `d`, `id`, `g` =
//! `Div ( id ; 10 )`, the occurrence `C` related by `id = C::g`), a layout
//! with the field objects `t n d id C::t C::n`, and the layout's `F1`
//! bits (S02, S07), stored field exclusion and *Réinitialiser* (S03–S06).
//! The runtime has no unstored calculations, so terms that need `un` /
//! `uR` (Q06, Q20, S03, S04) are checked against the stored fields only.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, NewKind, Place, Value as BlockValue, Views, add_object, create_layout, field_record,
    read_layout_header, read_layouts, read_objects, set_layout_views,
};
use fmstore::occurrences::{OccDef, create_occurrence};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::relations::{Criterion, Op, RelDef, create_relationship};
use fmstore::runtime::quickfind::{
    PERFORM_QUICK_FIND, RESET_PROMPT, field_quick_find, perform_quick_find, quick_find_enabled,
    quick_find_reset_enabled, reset_quick_find, set_field_quick_find, set_quick_find,
};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, FieldRef, ScriptDef, create_script, read_scripts, set_error_capture, show_all,
};
use fmstore::tables::{Author, create_table};
use fmstore::themes::set_local_bold;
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
        // Q20 without `un` (record 20).
        ("Q20", "18", 0, "3 18 31".into()),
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

    let q20 = terms.iter().position(|t| t.0 == "Q20").unwrap_or_default();
    let mut rt = ok(Runtime::new(q.file.clone(), Layout::default(), q.table));
    ok(rt.enter_layout(q.layout));
    let mut tally = Tally::default();
    for ((id, text, err, want), sid) in terms.iter().zip(&sids) {
        let got = run(&mut rt, *sid);
        tally.check(id, got == (*err, want.clone()), || {
            format!("`{text}`: want {err} [{want}], got {got:?}")
        });
    }

    // Excluding `t` (stored): `jean` is found through C::t only.
    let x = |rt: &mut Runtime, key: &str, include: bool| {
        let lay = Layout::default();
        ok(set_field_quick_find(
            &mut rt.file,
            q.layout,
            q.objects[key],
            include,
            WHO,
            lay,
        ));
    };
    x(&mut rt, "t", false);
    let got = run(&mut rt, sids[0]);
    tally.check("X01", got == (0, "3".into()), || format!("{got:?}"));
    x(&mut rt, "t", true);

    // S05: excluding `n` from 32 (8.1 only; LAY-06 v1.7: the flags'
    // 00400000 marks the objects selected at saving and is kept as read,
    // here a new object's).
    let obj = |f: &[u8], key: &str| {
        let objs = ok(read_objects(f, q.layout));
        objs.objects
            .into_iter()
            .find(|o| o.id == q.objects[key])
            .unwrap_or_else(|| panic!("no object {key}"))
    };
    x(&mut rt, "n", true);
    let a = obj(&rt.file, "n");
    tally.check(
        "S05in",
        field_quick_find(&a)
            && a.flags == 0x3040_0000
            && a.field.as_ref().and_then(|f| f.flags) == Some(32),
        || format!("{:#X}", a.flags),
    );
    let objs = ok(read_objects(&rt.file, q.layout)).objects;
    tally.check("S06grey", !quick_find_reset_enabled(&objs), String::new);
    x(&mut rt, "n", false);
    let b = obj(&rt.file, "n");
    tally.check(
        "S05",
        !field_quick_find(&b)
            && b.flags == 0x3040_0000
            && b.field.as_ref().and_then(|f| f.flags) == Some(32800)
            && {
                // Nothing else in the record changed.
                let mut r = b.record.clone();
                r.set(8, a.record.get(8).cloned().unwrap_or(BlockValue::Int(0)));
                r == a.record
            },
        || format!("{:#X} {:?}", b.flags, b.field),
    );
    // S08 (v1.2): the exclusion is stored in 8.1 alone; the object flags
    // are the same before and after.
    tally.check(
        "S08",
        b.flags == a.flags && b.field.as_ref().and_then(|f| f.flags) == Some(32800),
        || format!("{:#X} → {:#X}", a.flags, b.flags),
    );
    // S03 / S04 (without `un`, `uR`): record 4 (n = 10) and 31 (n = 18)
    // are no longer found; `C::n` still is searched.
    for (id, sid, want) in [("S03", sids[5], "2 10 25"), ("S04", sids[q20], "3 18")] {
        let got = run(&mut rt, sid);
        tally.check(id, got == (0, want.into()), || format!("{got:?}"));
    }
    // LAY-04: a local style leaves the flags as they are (LAY-06 v1.7).
    ok(set_local_bold(
        &mut rt.file,
        q.layout,
        q.objects["n"],
        None,
        WHO,
        Layout::default(),
    ));
    let c1 = obj(&rt.file, "n").flags;
    // S06: *Réinitialiser* is enabled, *Oui* puts every field back; a
    // locked object is skipped.
    x(&mut rt, "t", false);
    let objs = ok(read_objects(&rt.file, q.layout)).objects;
    let enabled = quick_find_reset_enabled(&objs);
    ok(reset_quick_find(
        &mut rt.file,
        q.layout,
        &[q.objects["t"]],
        WHO,
        Layout::default(),
    ));
    let objs = ok(read_objects(&rt.file, q.layout)).objects;
    let left: Vec<u32> = objs
        .iter()
        .filter(|o| !field_quick_find(o))
        .map(|o| o.id)
        .collect();
    ok(reset_quick_find(
        &mut rt.file,
        q.layout,
        &[],
        WHO,
        Layout::default(),
    ));
    let objs = ok(read_objects(&rt.file, q.layout)).objects;
    let n = obj(&rt.file, "n");
    tally.check(
        "S06",
        c1 == 0x3040_0000
            && enabled
            && left == [q.objects["t"]]
            && objs.iter().all(field_quick_find)
            && !quick_find_reset_enabled(&objs)
            && n.flags == 0x3040_0000,
        || format!("{c1:#X} {left:?} {:#X}", n.flags),
    );
    ok(set_local_bold(
        &mut rt.file,
        q.layout,
        q.objects["n"],
        Some(("Arial", "Bold")),
        WHO,
        Layout::default(),
    ));
    x(&mut rt, "n", false);
    x(&mut rt, "n", true);
    let n = obj(&rt.file, "n");
    tally.check(
        "LAY04",
        n.flags == 0x3040_0000 && field_quick_find(&n),
        || format!("{:#X}", n.flags),
    );
    tally.check(
        "RESET_PROMPT",
        RESET_PROMPT.starts_with("Rétablir") && RESET_PROMPT.ends_with("rétablies.)"),
        String::new,
    );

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
    // S07: a disabled layout still searches (error 0).
    let mut rt2 = ok(Runtime::new(f.clone(), Layout::default(), q.table));
    ok(rt2.enter_layout(q.layout));
    let got = run(&mut rt2, sids[0]);
    tally.check("S07", got == (0, "2 3 31".into()), || format!("{got:?}"));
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
