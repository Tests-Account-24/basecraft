//! SCR-11 v1.0 vectors (navigation steps) through the runtime, with every
//! formula compiled from text and evaluated by [`ScriptCalc`]: the file
//! `nav` of §3 rebuilt through the API (tables `fnd` and `C`, the
//! relationship `fnd::id = C::g`, layouts `fnd`, `P`, `LC`, `P`'s objects
//! `fn`, `po`, `pt`), each step followed by the §3 log line. Plus N18's
//! stored bytes and the §2.7 `Get` codes; v1.1 §2.8 (Go to Record next /
//! previous, Enter Browse Mode): the samples' bytes and their run.
//! `lay03_content` checks LAY-03's `GetLayoutObjectAttribute ( ; "content" )`
//! through the runtime's object formats. `scr11_summary` prints a tally
//! per section (`--nocapture`). `cal20_cal31_35_39_runtime` runs CAL-20's
//! design functions and the CAL-31/35/39 `Get` parameters on the same file
//! through [`ScriptCalc`], and checks their stored codes.
#![allow(clippy::panic)]

use std::collections::BTreeMap;

use cal01::{LocaleElements, Value};
use fmformula::script_calc::{ScriptCalc, file_names};
use fmformula::{NameTable, compile};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, DISPLAY_EDIT, NewKind, NewObject, Place, add_object, button_record, create_layout,
    field_record, portal_record,
};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::relations::{Criterion, Op, RelDef, create_relationship};
use fmstore::runtime::Runtime;
use fmstore::scripts::{
    self, FieldRef, GoTo, ObjRef, PortalRow, Related, ScriptDef, SortEntry, Step, create_script,
    encode_step, end_loop, enter_browse_mode, enter_find_mode, exit_loop_if, go_to_field,
    go_to_layout, go_to_layout_by_name, go_to_layout_by_number, go_to_object,
    go_to_original_layout, go_to_portal_row, go_to_record, go_to_related_record, link_branches,
    loop_, read_scripts, set_error_capture, set_field, set_variable,
};
use fmstore::tables::{Author, create_table, key_number};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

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

fn b(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

fn hex(s: &str) -> Vec<u8> {
    let h: String = s.split_whitespace().collect();
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

/// The file `nav` (§3).
struct Nav {
    f: Vec<u8>,
    names: NameTable,
    fnd_table: u32,
    fnd: u32,
    c: u32,
    fields: BTreeMap<&'static str, FieldRef>,
    /// Layouts `fnd`, `P`, `LC`.
    l_fnd: u32,
    p: u32,
    lc: u32,
    /// Objects of `P`.
    obj: BTreeMap<&'static str, u32>,
}

/// `C::g` of C record `i`: records 10–19 go with `fnd` record 1, 1–9
/// with none, 20–50 with `fnd` records 5–35; so record 1 has 10 related
/// records, record 4 none, and the 50 `fnd` records 41.
fn g_of(i: u32) -> String {
    match i {
        1..=9 => String::new(),
        10..=19 => "1".into(),
        _ => (i - 15).to_string(),
    }
}

impl Nav {
    fn new() -> Self {
        let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
        let fnd = ok(create_table(&mut f, "fnd", WHO, lay()));
        let c = ok(create_table(&mut f, "C", WHO, lay()));
        let mut fields = BTreeMap::new();
        let add = |f: &mut Vec<u8>, t: &fmstore::tables::Created, n: &'static str, ty| {
            let id = ok(create_field(
                f,
                t.id,
                n,
                &NewField::standard(ty),
                WHO,
                lay(),
            ))
            .0;
            (
                n,
                FieldRef {
                    occurrence: t.occurrence,
                    field: id,
                },
            )
        };
        for (n, ty) in [
            ("id", DataType::Number),
            ("t", DataType::Text),
            ("n", DataType::Number),
            ("d", DataType::Text),
        ] {
            let (k, r) = add(&mut f, &fnd, n, ty);
            fields.insert(k, r);
        }
        let ct = add(&mut f, &c, "t", DataType::Text).1;
        let cg = add(&mut f, &c, "g", DataType::Number).1;
        fields.insert("C::t", ct);
        fields.insert("C::g", cg);
        let u = |r: FieldRef| u16::try_from(r.field).unwrap_or(0);
        let info = ok(FieldInfo::from_catalog(&f, fnd.id));
        for i in 1..=50u32 {
            let mut r = Record::default();
            r.fields
                .entry(u(fields["id"]))
                .or_default()
                .insert(1, i.to_string());
            r.fields
                .entry(u(fields["t"]))
                .or_default()
                .insert(1, format!("f{i}"));
            ok(create_record(&mut f, fnd.id, &r, &info, lay()));
        }
        let info = ok(FieldInfo::from_catalog(&f, c.id));
        for i in 1..=50u32 {
            let mut r = Record::default();
            r.fields
                .entry(u(ct))
                .or_default()
                .insert(1, format!("c{i:02}"));
            r.fields.entry(u(cg)).or_default().insert(1, g_of(i));
            ok(create_record(&mut f, c.id, &r, &info, lay()));
        }
        let def = RelDef::new(
            fnd.occurrence,
            c.occurrence,
            vec![Criterion {
                op: Op::Eq,
                field1: fields["id"].field,
                field2: cg.field,
            }],
        );
        ok(create_relationship(&mut f, &def, WHO, lay()));
        let mk = |f: &mut Vec<u8>, name: &str, occ: u32| {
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
        let l_fnd = mk(&mut f, "fnd", fnd.occurrence);
        let p = mk(&mut f, "P", fnd.occurrence);
        let lc = mk(&mut f, "LC", c.occurrence);
        let mut obj = BTreeMap::new();
        let mut put = |f: &mut Vec<u8>, n: &'static str, o: NewObject, at: Place| {
            let id = ok(add_object(f, p, o, at, WHO, lay()));
            obj.insert(n, id);
            id
        };
        let field = |r: FieldRef, top: f64| {
            NewObject::from(field_record(
                b(top, 10.0, top + 20.0, 200.0),
                r,
                DISPLAY_EDIT,
                None,
            ))
        };
        put(&mut f, "fn", field(fields["n"], 120.0), Place::Auto);
        put(&mut f, "t1", field(fields["t"], 150.0), Place::Auto);
        put(&mut f, "t2", field(fields["t"], 180.0), Place::Auto);
        let po = NewObject {
            sort: Some(vec![SortEntry::new(c.occurrence, ct.field, true)]),
            ..NewObject::from(portal_record(
                b(300.0, 10.0, 420.0, 300.0),
                c.occurrence,
                2,
                5.0,
                0x18,
            ))
        };
        let po_id = put(&mut f, "po", po, Place::Auto);
        put(&mut f, "pt", field(ct, 300.0), Place::Portal(po_id));
        let btn = ok(button_record(
            b(500.0, 10.0, 530.0, 140.0),
            &go_to_record(GoTo::First),
            Some("Lancer"),
        ));
        put(&mut f, "button", btn, Place::Auto);
        let mut names = ok(file_names(&f));
        names.context = fnd.occurrence;
        Nav {
            f,
            names,
            fnd_table: fnd.id,
            fnd: fnd.occurrence,
            c: c.occurrence,
            fields,
            l_fnd,
            p,
            lc,
            obj,
        }
    }

    fn c(&self, src: &str) -> scripts::Calc {
        let c = compile(src, loc(), &self.names).unwrap_or_else(|e| panic!("{src}: {e}"));
        scripts::Calc {
            source: c.source,
            exec: c.exec,
        }
    }

    /// The §3 log line: LastError / LayoutName / ActiveFieldName /
    /// ActiveRepetitionNumber / ActivePortalRowNumber /
    /// ActiveLayoutObjectName / FoundCount / RecordNumber.
    fn lg(&self, label: &str) -> Step {
        let gets = [
            "LastError",
            "LayoutName",
            "ActiveFieldName",
            "ActiveRepetitionNumber",
            "ActivePortalRowNumber",
            "ActiveLayoutObjectName",
            "FoundCount",
            "RecordNumber",
        ]
        .map(|g| format!("Get ( {g} )"))
        .join(r#" & "/" & "#);
        let src = format!(r#"$$L & "{label}=" & {gets} & ";""#);
        set_variable("$$L", self.c(&src), self.c("1"))
    }

    fn go(&self, n: u32) -> Step {
        go_to_record(GoTo::ByCalc(self.c(&n.to_string())))
    }

    fn row(&self, to: PortalRow) -> Step {
        go_to_portal_row(to, false, false)
    }

    fn by_calc(&self, src: &str) -> Step {
        self.row(PortalRow::ByCalc(self.c(src)))
    }

    fn object(&self, name: &str, rep: Option<&str>) -> Step {
        go_to_object(self.c(name), rep.map(|r| self.c(r)))
    }

    fn related(&self, layout: Option<u32>, show_only: bool, match_all: bool) -> Step {
        go_to_related_record(Related {
            table: self.c,
            layout,
            show_only,
            match_all,
            ..Related::default()
        })
    }

    /// Runs `steps` (error capture on) from layout `P`, record 1; the
    /// runtime after.
    fn run(&self, steps: Vec<Step>) -> Runtime {
        let mut f = self.f.clone();
        let mut all = vec![set_error_capture(true)];
        all.extend(steps);
        link_branches(&mut all);
        let def = ScriptDef {
            name: "T1".into(),
            in_menu: true,
            full_access: false,
            steps: all,
        };
        let id = ok(create_script(&mut f, &def, None, WHO, lay()));
        let mut rt = ok(Runtime::new(f, lay(), self.fnd_table));
        for n in ["fn", "po", "pt"] {
            rt.object_names.insert((self.p, self.obj[n]), n.into());
        }
        ok(rt.enter_layout(self.p));
        rt.set_variable("$$L", 1, Value::empty());
        ok(rt.run(id, Value::empty(), &mut ScriptCalc::new(loc(), "nav")));
        rt
    }

    fn log(&self, steps: Vec<Step>) -> String {
        self.run(steps).variable("$$L", 1).to_text(loc())
    }
}

#[derive(Default)]
struct Tally {
    sections: Vec<(String, usize, Vec<String>)>,
}

impl Tally {
    fn section(&mut self, name: &str) {
        self.sections.push((name.into(), 0, vec![]));
    }
    fn check(&mut self, id: &str, good: bool, got: impl FnOnce() -> String) {
        let Some(s) = self.sections.last_mut() else {
            return;
        };
        if good {
            s.1 += 1;
        } else {
            s.2.push(format!("{id}: {}", got()));
        }
    }
    /// `log(steps) == want`.
    fn log(&mut self, nav: &Nav, id: &str, steps: Vec<Step>, want: &str) {
        let got = nav.log(steps);
        self.check(id, got == want, || got.clone());
    }
}

/// `label=` + `0/P//0/0//50/1`-style fields.
fn line(label: &str, s: &str) -> String {
    format!("{label}={s};")
}

const ON_P: &str = "0/P//0/0//50/1";

fn layouts(t: &mut Tally, nav: &Nav) {
    t.section("§2.1 Go to Layout");
    let name = |s: &str| go_to_layout_by_name(nav.c(s));
    let number = |s: &str| go_to_layout_by_number(nav.c(s));
    t.log(
        nav,
        "N01",
        vec![
            go_to_layout(nav.l_fnd),
            nav.lg("a"),
            go_to_original_layout(),
            nav.lg("b"),
        ],
        &(line("a", "0/fnd//0/0//50/1") + &line("b", ON_P)),
    );
    t.log(
        nav,
        "N02",
        vec![name(r#""FND""#), nav.lg("a")],
        &line("a", "0/fnd//0/0//50/1"),
    );
    t.log(
        nav,
        "N03",
        vec![
            name(r#""zzz""#),
            nav.lg("a"),
            name(r#"" P ""#),
            nav.lg("b"),
            name(r#""""#),
            nav.lg("c"),
        ],
        &["a", "b", "c"]
            .map(|l| line(l, "105/P//0/0//50/1"))
            .concat(),
    );
    t.log(
        nav,
        "N04",
        vec![
            go_to_layout(nav.l_fnd),
            number("2"),
            nav.lg("a"),
            go_to_layout(nav.l_fnd),
            number(r#""2x""#),
            nav.lg("b"),
        ],
        &(line("a", ON_P) + &line("b", ON_P)),
    );
    let bad = ["99", "0", r#""1,7""#, "-1", r#""""#];
    let mut steps = vec![];
    for (i, s) in bad.iter().enumerate() {
        steps.push(number(s));
        steps.push(nav.lg(&i.to_string()));
    }
    let want: String = (0..bad.len())
        .map(|i| line(&i.to_string(), "105/P//0/0//50/1"))
        .collect();
    t.log(nav, "N05", steps, &want);
    // Each layout keeps its found set: LC (table C) shows its own 50
    // records; back on P, record 7 is still current.
    t.log(
        nav,
        "found set per layout",
        vec![
            nav.go(7),
            go_to_layout(nav.lc),
            nav.go(3),
            nav.lg("a"),
            go_to_layout(nav.p),
            nav.lg("b"),
            go_to_layout(nav.lc),
            nav.lg("c"),
        ],
        &(line("a", "0/LC//0/0//50/3")
            + &line("b", "0/P//0/0//50/7")
            + &line("c", "0/LC//0/0//50/3")),
    );
}

fn fields(t: &mut Tally, nav: &Nav) {
    t.section("§2.2 Go to Field");
    let gf = |n: &str, rep: u16| go_to_field(Some((nav.fields[n], rep)), false, None);
    t.log(
        nav,
        "N06",
        vec![gf("d", 1), nav.lg("a")],
        &line("a", "102/P//0/0//50/1"),
    );
    t.log(
        nav,
        "§2.2 table; v1.3: n[2] not shown is 102 (N07 withdrawn)",
        vec![
            gf("n", 1),
            nav.lg("a"),
            gf("n", 2),
            nav.lg("b"),
            gf("t", 1),
            nav.lg("c"),
            gf("C::t", 1),
            nav.lg("d"),
            go_to_field(None, false, None),
            nav.lg("e"),
        ],
        &(line("a", "0/P/n/1/0/fn/50/1")
            + &line("b", "102/P//0/0//50/1")
            + &line("c", "0/P/t/1/0//50/1")
            + &line("d", "0/P/t/1/0/pt/50/1")
            + &line("e", ON_P)),
    );
}

fn portal_rows(t: &mut Tally, nav: &Nav) {
    t.section("§2.3 Go to Portal Row");
    // CAL-34 §2.2: no object name after Go to Portal Row (🔸).
    let row = |r: u32| format!("0/P/t/1/{r}//50/1");
    t.log(
        nav,
        "N08",
        vec![
            nav.row(PortalRow::First),
            nav.lg("a"),
            nav.row(PortalRow::Last),
            nav.lg("b"),
        ],
        &(line("a", &row(2)) + &line("b", &row(6))),
    );
    let stuck = |r: u32| format!("101/P/t/1/{r}//50/1");
    t.log(
        nav,
        "N09",
        vec![
            nav.row(PortalRow::Last),
            nav.row(PortalRow::Next),
            nav.lg("a"),
            nav.by_calc("99"),
            nav.lg("b"),
            nav.by_calc("0"),
            nav.lg("c"),
            nav.by_calc("-1"),
            nav.lg("d"),
            nav.row(PortalRow::First),
            nav.row(PortalRow::Previous),
            nav.lg("e"),
        ],
        &(["a", "b", "c", "d"].map(|l| line(l, &stuck(6))).concat() + &line("e", &stuck(2))),
    );
    t.log(
        nav,
        "N10",
        vec![nav.by_calc("2,6"), nav.lg("a")],
        &line("a", &row(2)),
    );
    t.log(
        nav,
        "N11",
        vec![nav.row(PortalRow::First), nav.lg("a")],
        &line("a", &row(2)),
    );
    t.log(
        nav,
        "no related record",
        vec![nav.go(4), nav.row(PortalRow::First), nav.lg("a")],
        &line("a", "101/P//0/0//50/4"),
    );
}

fn objects(t: &mut Tally, nav: &Nav) {
    t.section("§2.4 Go to Object");
    t.log(
        nav,
        "N12 + §2.4 table",
        vec![
            nav.object(r#""fn""#, None),
            nav.lg("a"),
            nav.object(r#""FN""#, None),
            nav.lg("b"),
            nav.object(r#""po""#, None),
            nav.lg("c"),
            nav.object(r#""pt""#, None),
            nav.lg("d"),
            nav.object(r#""fn""#, Some("2")),
            nav.lg("e"),
        ],
        &(line("a", "0/P/n/1/0/fn/50/1")
            + &line("b", "0/P/n/1/0/fn/50/1")
            + &line("c", "0/P//0/2/po/50/1")
            + &line("d", "0/P/t/1/0/pt/50/1")
            // v1.4 §2.9, N24: after 102 no object is active (the v1.0
            // row « po » withdrawn).
            + &line("e", "102/P//0/0//50/1")),
    );
    t.log(
        nav,
        "portal without related record",
        vec![nav.go(4), nav.object(r#""po""#, None), nav.lg("a")],
        &line("a", "0/P//0/0/po/50/4"),
    );
    t.log(
        nav,
        "N13",
        vec![
            nav.object(r#""fn""#, None),
            nav.object(r#""zz""#, None),
            nav.lg("a"),
            nav.object(r#""Lancer""#, None),
            nav.lg("b"),
            nav.object(r#""""#, None),
            nav.lg("c"),
        ],
        &(line("a", "116/P/n/1/0/fn/50/1")
            + &line("b", "116/P/n/1/0/fn/50/1")
            + &line("c", "5/P/n/1/0/fn/50/1")),
    );
}

fn related(t: &mut Tally, nav: &Nav) {
    t.section("§2.5 Go to Related Record");
    let lc = Some(nav.lc);
    t.log(
        nav,
        "N14",
        vec![
            nav.related(lc, true, false),
            nav.lg("a"),
            go_to_layout(nav.p),
            nav.lg("b"),
            go_to_layout(nav.lc),
            nav.lg("c"),
        ],
        &(line("a", "0/LC//0/0//10/1") + &line("b", ON_P) + &line("c", "0/LC//0/0//10/1")),
    );
    let rt = nav.run(vec![nav.related(lc, true, false)]);
    t.check(
        "N14 first related record",
        rt.window().record.id == 10,
        || format!("{:?}", rt.window().record.id),
    );
    t.log(
        nav,
        "N15",
        vec![
            nav.go(4),
            nav.related(lc, true, false),
            nav.lg("a"),
            nav.related(lc, false, false),
            nav.lg("b"),
        ],
        &(line("a", "101/P//0/0//50/4") + &line("b", "101/P//0/0//50/4")),
    );
    t.log(
        nav,
        "N16",
        vec![nav.related(lc, true, true), nav.lg("a")],
        &line("a", "0/LC//0/0//41/1"),
    );
    t.log(
        nav,
        "N17",
        vec![nav.related(lc, false, false), nav.lg("a")],
        &line("a", "0/LC//0/0//50/10"),
    );
    t.log(
        nav,
        "LC on record 30",
        vec![
            go_to_layout(nav.lc),
            nav.go(30),
            go_to_layout(nav.p),
            nav.related(lc, false, false),
            nav.lg("a"),
        ],
        &line("a", "0/LC//0/0//50/10"),
    );
    t.log(
        nav,
        "match all without show only",
        vec![nav.related(lc, false, true), nav.lg("a")],
        &line("a", "0/LC//0/0//50/10"),
    );
    // Rows sorted by C::t descending: c19, c18, c17, c16, …
    t.log(
        nav,
        "portal row 3, show only",
        vec![
            nav.row(PortalRow::First),
            nav.row(PortalRow::Next),
            nav.related(lc, true, false),
            nav.lg("a"),
        ],
        &line("a", "0/LC//0/0//10/3"),
    );
    t.log(
        nav,
        "portal row 4",
        vec![nav.by_calc("4"), nav.related(lc, false, false), nav.lg("a")],
        &line("a", "0/LC//0/0//50/16"),
    );
    let new_window = go_to_related_record(Related {
        table: nav.c,
        layout: lc,
        show_only: true,
        new_window: true,
        ..Related::default()
    });
    let rt = nav.run(vec![new_window]);
    let ok_new = rt.windows().len() == 2
        && rt.layout_name().as_deref() == Some("LC")
        && rt.found_count() == 10
        && rt.windows()[0].layout == Some(nav.p)
        && rt.windows()[0].found.records.len() == 50;
    t.check("new window", ok_new, || {
        format!("{} windows, {}", rt.windows().len(), rt.found_count())
    });
    // SCR-16 v1.4 §2.4.1 (W20, W21): the new window takes the step's style
    // value, as New Window's; never set, Document (🔸).
    use fmstore::windows::{DEFAULTS, STYLE_CARD, STYLE_DOCUMENT};
    for (style, want) in [(Some(DEFAULTS[3]), STYLE_CARD), (None, STYLE_DOCUMENT)] {
        let s = go_to_related_record(Related {
            table: nav.c,
            layout: lc,
            show_only: true,
            new_window: true,
            style,
            ..Related::default()
        });
        let rt = nav.run(vec![s]);
        t.check(
            "W20/W21 new window style",
            rt.windows().len() == 2 && rt.window().chrome.style == want,
            || format!("{style:?} {}", rt.window().chrome.style),
        );
    }
    // v1.2 N21: here `C` is a table of its own, so the current layout is
    // 414 and nothing changes (layout P, 50 records, record 1).
    let to = |table, layout, show_only, match_all| {
        go_to_related_record(Related {
            table,
            layout,
            show_only,
            match_all,
            ..Related::default()
        })
    };
    for external_layouts in [false, true] {
        let s = go_to_related_record(Related {
            table: nav.c,
            show_only: true,
            external_layouts,
            ..Related::default()
        });
        let id = format!("N21 current layout P, external {external_layouts}");
        t.log(
            nav,
            &id,
            vec![s, nav.lg("a")],
            &line("a", "414/P//0/0//50/1"),
        );
    }
    // As FileMaker 26 does (observed): a chosen layout of another table is
    // shown, its found set unchanged; with no related record 101 comes
    // first and nothing changes. The two layouts are of one occurrence, so
    // they share its found set and current record.
    t.log(
        nav,
        "FM26 chosen layout of another table",
        vec![
            go_to_layout(nav.l_fnd),
            nav.go(7),
            scripts::omit_record(),
            go_to_layout(nav.p),
            nav.go(4),
            to(nav.c, Some(nav.l_fnd), true, false),
            nav.lg("a"),
            nav.go(1),
            to(nav.c, Some(nav.l_fnd), true, false),
            nav.lg("b"),
        ],
        &(line("a", "101/P//0/0//49/4") + &line("b", "414/fnd//0/0//49/1")),
    );
    // The layout's own occurrence: found set and record stay.
    for (show_only, match_all) in [(false, false), (true, false), (false, true), (true, true)] {
        t.log(
            nav,
            &format!("FM26 own occurrence {show_only} {match_all}"),
            vec![
                nav.go(3),
                to(nav.fnd, None, show_only, match_all),
                nav.lg("a"),
            ],
            &line("a", "0/P//0/0//50/3"),
        );
    }
    // Without « show only », a record outside the found set there: all.
    t.log(
        nav,
        "FM26 record outside the found set there",
        vec![
            go_to_layout(nav.lc),
            nav.go(10),
            scripts::omit_record(),
            go_to_layout(nav.p),
            nav.related(lc, false, false),
            nav.lg("a"),
        ],
        &line("a", "0/LC//0/0//50/10"),
    );
}

/// The 28-byte record as `ref rep code param flags`.
fn rec(s: &Step) -> String {
    let r = ok(encode_step(s));
    format!(
        "{} {} {} {} {}",
        x(&r[6..16]),
        x(&r[18..20]),
        x(&r[20..22]),
        x(&r[22..26]),
        x(&r[26..28])
    )
}

fn storage(t: &mut Tally, nav: &Nav) {
    t.section("N18 + §2.1–2.5 storage");
    let z = "00000000000000000000";
    let mut is = |id: &str, s: &Step, want: &str| {
        let got = rec(s);
        t.check(id, got == want, || got.clone());
    };
    is(
        "Go to Layout [current]",
        &Step {
            code: 6,
            enabled: true,
            ..Step::default()
        },
        &format!("{z} 0000 0006 00000000 0000"),
    );
    is(
        "N18 Go to Layout [original]",
        &go_to_original_layout(),
        &format!("{z} 0000 0006 00010000 0002"),
    );
    is(
        "N18 Go to Layout [by name]",
        &go_to_layout_by_name(nav.c(r#""P""#)),
        "02010000000000000000 0000 0006 00030000 400A",
    );
    is(
        "Go to Layout [by number]",
        &go_to_layout_by_number(nav.c("2")),
        "02010000000000000000 0000 0006 00040000 400A",
    );
    is(
        "N18 Go to Layout [fnd]",
        &go_to_layout(nav.l_fnd),
        "02010100000000000000 0000 0006 00050000 000A",
    );
    let n = nav.fields["n"];
    let fref = format!("0403D00001000201{:02X}00", n.field);
    is(
        "Go to Field [fnd::n]",
        &go_to_field(Some((n, 1)), false, None),
        &format!("{fref} 0001 0011 00000000 0001"),
    );
    is(
        "Go to Field [select; rep calc]",
        &go_to_field(Some((n, 1)), true, Some(nav.c("2"))),
        &format!("{fref} 0001 0011 00000000 5001"),
    );
    is(
        "Go to Field []",
        &go_to_field(None, false, None),
        &format!("{z} 0000 0011 00000000 0000"),
    );
    for (id, to, param) in [
        ("First", PortalRow::First, "0001"),
        ("Last", PortalRow::Last, "0002"),
        ("Previous", PortalRow::Previous, "0003"),
        ("Next", PortalRow::Next, "0004"),
    ] {
        is(
            &format!("Go to Portal Row [{id}]"),
            &go_to_portal_row(to, false, false),
            &format!("{z} 0000 0063 {param}0000 0082"),
        );
    }
    is(
        "Go to Portal Row [by calc]",
        &go_to_portal_row(PortalRow::ByCalc(nav.c("2")), false, false),
        &format!("{z} 0000 0063 00050000 4082"),
    );
    is(
        "N18 Go to Portal Row [Next; exit after last]",
        &go_to_portal_row(PortalRow::Next, true, false),
        &format!("{z} 0000 0063 00040000 2082"),
    );
    is(
        "Go to Object",
        &go_to_object(nav.c(r#""fn""#), None),
        &format!("{z} 0000 0091 00000000 4000"),
    );
    let gtrr = |layout, match_all, external_layouts, new_window| {
        go_to_related_record(Related {
            table: nav.c,
            layout,
            show_only: true,
            new_window,
            match_all,
            external_layouts,
            style: None,
        })
    };
    is(
        "N18 Go to Related Record [show only; LC]",
        &gtrr(Some(nav.lc), false, false, false),
        "02010300000000000000 0000 004A 00050200 000A",
    );
    is(
        "Go to Related Record [current; match all; external; new window]",
        &gtrr(None, true, true, true),
        &format!("{z} 0000 004A 00010202 0302"),
    );
    // Stored: the table under `0000` key `11`, the by-calc parts.
    let mut f = nav.f.clone();
    let def = ScriptDef {
        name: "S".into(),
        in_menu: true,
        full_access: false,
        steps: vec![
            gtrr(Some(nav.lc), false, false, false),
            go_to_portal_row(PortalRow::ByCalc(nav.c("2")), false, false),
            go_to_layout_by_name(nav.c(r#""P""#)),
            go_to_field(Some((n, 1)), false, Some(nav.c("2"))),
            go_to_object(nav.c(r#""fn""#), Some(nav.c("1"))),
        ],
    };
    let id = ok(create_script(&mut f, &def, None, WHO, lay()));
    let items: BTreeMap<_, _> = ok(scan_items(&f)).into_iter().collect();
    let val = |path: &[&[u8]]| {
        let mut full = vec![vec![0x11], vec![0x05], vec![id as u8]];
        full.extend(path.iter().map(|p| p.to_vec()));
        items.get(&ItemKey::value(full)).cloned()
    };
    let mut is = |id: &str, got: Option<Vec<u8>>, want: &str| {
        t.check(id, got == Some(hex(want)), || {
            format!("{:?}", got.map(|g| x(&g)))
        });
    };
    is(
        "N18 0000 11 = 03D00002",
        val(&[&[5], &[1], &[0, 0], &[0x11]]),
        "03D00002",
    );
    is(
        "Go to Portal Row 0000 03",
        val(&[&[5], &[2], &[0, 0], &[3]]),
        "FFFFFFFF",
    );
    is(
        "Go to Layout calc under 0005",
        val(&[&[5], &[3], &[0, 5], &[5], &[4]]),
        "0100",
    );
    is(
        "Go to Field calc under 000A",
        val(&[&[5], &[4], &[0, 10], &[5], &[4]]),
        "0100",
    );
    is(
        "Go to Object calcs 0000 / 0001",
        val(&[&[5], &[5], &[0, 1], &[5], &[4]]),
        "0100",
    );
    let back = &ok(read_scripts(&f))[&id].steps;
    let r = scripts::related_of(&back[0]);
    t.check(
        "read back",
        r.table == nav.c
            && r.layout == Some(nav.lc)
            && r.show_only
            && back[0].reference == Some(ObjRef::Object(nav.lc)),
        || format!("{r:?}"),
    );
}

fn get_codes(t: &mut Tally, nav: &Nav) {
    t.section("§2.7 Get codes");
    for (name, code) in [
        ("LayoutCount", 0x09u8),
        ("ActiveFieldName", 0x04),
        ("ActiveRepetitionNumber", 0x15),
        ("ActivePortalRowNumber", 0x11),
        ("ActiveLayoutObjectName", 0x58),
        ("LastError", 0x03),
        ("LayoutName", 0x0A),
        ("FoundCount", 0x07),
        ("RecordNumber", 0x14),
        ("WindowName", 0x30),
    ] {
        let c = compile(&format!("Get ( {name} )"), loc(), &nav.names);
        let good = c
            .as_ref()
            .is_ok_and(|c| c.exec.windows(2).any(|w| w == [0x9B, code]));
        t.check(name, good, || format!("{c:?}"));
    }
    for name in ["PortalRowNumber", "WindowCount"] {
        let c = compile(&format!("Get ( {name} )"), loc(), &nav.names);
        t.check(&format!("{name} refused"), c.is_err(), || format!("{c:?}"));
    }
    // LayoutCount through the runtime: three layouts.
    t.log(
        nav,
        "LayoutCount",
        vec![set_variable(
            "$$L",
            nav.c("Get ( LayoutCount )"),
            nav.c("1"),
        )],
        "3",
    );
    let _ = nav.fnd;
}

fn v11(t: &mut Tally, nav: &Nav) {
    t.section("v1.1 §2.8 storage");
    let z = "00000000000000000000";
    let gtr = |to| go_to_record(to);
    let samples = [
        ("[Premier(e)]", gtr(GoTo::First), "00010000 0082"),
        (
            "[Suivant(e); Sortie:Non]",
            gtr(GoTo::Next {
                exit_after_last: false,
            }),
            "00040000 0082",
        ),
        (
            "[Suivant(e); Sortie:Oui]",
            gtr(GoTo::Next {
                exit_after_last: true,
            }),
            "00040000 2082",
        ),
        (
            "[Précédent(e); Sortie:Non]",
            gtr(GoTo::Previous {
                exit_after_last: false,
            }),
            "00030000 0082",
        ),
        (
            "[Précédent(e); Sortie:Oui]",
            gtr(GoTo::Previous {
                exit_after_last: true,
            }),
            "00030000 2082",
        ),
        (
            "[Suivant(e)] with dialog",
            Step {
                flags: 0x0002,
                ..gtr(GoTo::Next {
                    exit_after_last: false,
                })
            },
            "00040000 0002",
        ),
    ];
    for (id, s, want) in &samples {
        let got = rec(s);
        let want = format!("{z} 0000 0010 {want}");
        t.check(id, got == want, || got.clone());
    }
    for (id, pause, want) in [
        ("Enter Browse Mode [Pause:Non]", false, "00000000 0000"),
        ("Enter Browse Mode [Pause:Oui]", true, "00000100 0000"),
    ] {
        let got = rec(&enter_browse_mode(pause));
        let want = format!("{z} 0000 0037 {want}");
        t.check(id, got == want, || got.clone());
    }
    // The node 05/<step>: part 0000 key 03 = FFFFFFFF on all six.
    let mut f = nav.f.clone();
    let def = ScriptDef {
        name: "S11".into(),
        in_menu: true,
        full_access: false,
        steps: samples.iter().map(|s| s.1.clone()).collect(),
    };
    let id = ok(create_script(&mut f, &def, None, WHO, lay()));
    let items: BTreeMap<_, _> = ok(scan_items(&f)).into_iter().collect();
    for n in 1..=6u8 {
        let key = ItemKey::value(vec![
            vec![0x11],
            vec![0x05],
            vec![id as u8],
            vec![5],
            vec![n],
            vec![0, 0],
            vec![3],
        ]);
        let got = items.get(&key).cloned();
        t.check(
            &format!("step {n} 0000 03"),
            got == Some(hex("FFFFFFFF")),
            || format!("{:?}", got.map(|g| x(&g))),
        );
    }

    t.section("v1.1 §2.8 run");
    let next = |exit_after_last| go_to_record(GoTo::Next { exit_after_last });
    let prev = |exit_after_last| go_to_record(GoTo::Previous { exit_after_last });
    let rn = |r: u32| format!("0/P//0/0//50/{r}");
    t.log(
        nav,
        "Next / Previous",
        vec![
            nav.go(5),
            next(false),
            nav.lg("a"),
            prev(false),
            prev(false),
            nav.lg("b"),
        ],
        &(line("a", &rn(6)) + &line("b", &rn(4))),
    );
    t.log(
        nav,
        "past the ends: 101",
        vec![
            nav.go(50),
            next(false),
            nav.lg("a"),
            nav.go(1),
            prev(false),
            nav.lg("b"),
            nav.go(50),
            next(true),
            nav.lg("c"),
        ],
        &(line("a", "101/P//0/0//50/50")
            + &line("b", "101/P//0/0//50/1")
            + &line("c", "101/P//0/0//50/50")),
    );
    t.log(
        nav,
        "Loop: Next, exit after last",
        vec![
            nav.go(48),
            loop_(),
            next(true),
            nav.lg("i"),
            end_loop(),
            nav.lg("z"),
        ],
        &(line("i", &rn(49)) + &line("i", &rn(50)) + &line("z", &rn(50))),
    );
    t.log(
        nav,
        "Loop: Previous, exit after last leaves the inner loop only",
        vec![
            nav.go(3),
            loop_(),
            loop_(),
            prev(true),
            nav.lg("i"),
            end_loop(),
            nav.lg("o"),
            exit_loop_if(nav.c("1")),
            end_loop(),
            nav.lg("z"),
        ],
        &(line("i", &rn(2)) + &line("i", &rn(1)) + &line("o", &rn(1)) + &line("z", &rn(1))),
    );
    let mode = || {
        set_variable(
            "$$L",
            nav.c(r#"$$L & Get ( WindowMode ) & ";""#),
            nav.c("1"),
        )
    };
    t.log(
        nav,
        "Enter Browse Mode",
        vec![
            enter_find_mode(),
            mode(),
            enter_browse_mode(false),
            mode(),
            enter_browse_mode(true),
            mode(),
        ],
        "1;0;0;",
    );
}

#[test]
fn scr11_summary() {
    let nav = Nav::new();
    let mut t = Tally::default();
    layouts(&mut t, &nav);
    fields(&mut t, &nav);
    portal_rows(&mut t, &nav);
    objects(&mut t, &nav);
    related(&mut t, &nav);
    storage(&mut t, &nav);
    get_codes(&mut t, &nav);
    v11(&mut t, &nav);
    let mut failed = vec![];
    for (name, pass, fail) in &t.sections {
        println!("SCR-11 {name}: {pass}/{} pass", pass + fail.len());
        for f in fail {
            println!("  FAILED: {f}");
        }
        failed.extend(fail.iter().cloned());
    }
    println!(
        "  skipped: window names (« nav - 2 ») and styles, animations other than storage: 🔸 / out of scope"
    );
    assert!(failed.is_empty(), "{failed:#?}");
}

/// CAL-20 through the runtime's [`cal01::Design`] hook, on `nav` with a
/// custom value list `c1`; and the CAL-31/35/39 `Get` parameters through
/// [`ScriptCalc`] with a fixed clock and fixed system values. Each
/// expression is a Set Variable; returns shown as `|`.
#[test]
fn cal20_cal31_35_39_runtime() {
    use fmformula::script_calc::{Clock, UNIX_EPOCH_US, file_url};
    use fmstore::valuelists::{CUSTOM, VlDef, create_value_list};

    let mut nav = Nav::new();
    ok(create_value_list(
        &mut nav.f,
        "c1",
        &VlDef::new(CUSTOM),
        &["b", "a", "-", "Élan", "b", "10"],
        WHO,
        lay(),
    ));
    let cases: Vec<(&str, String, String)> = vec![
        ("G01", r#"TableNames ( "" )"#.into(), "C|fnd".into()),
        ("BaseTableNames", r#"BaseTableNames ( "" )"#.into(), "fnd|C".into()),
        (
            "G02",
            r#"TableIDs ( "" )"#.into(),
            format!("{}|{}", nav.c, nav.fnd),
        ),
        ("G03", r#"FieldNames ( "" ; "P" )"#.into(), "n|t|t|C::t".into()),
        (
            "FieldIDs",
            r#"FieldIDs ( "" ; "P" )"#.into(),
            format!(
                "{}|{}|{}|{}::{}",
                nav.fields["n"].field,
                nav.fields["t"].field,
                nav.fields["t"].field,
                nav.c,
                nav.fields["C::t"].field
            ),
        ),
        (
            "G04",
            r#"Left ( FieldType ( "" ; "fnd::id" ) ; 16 )"#.into(),
            "Standard Number ".into(),
        ),
        (
            "G05",
            r#"FieldBounds ( "" ; "P" ; "fnd::n" )"#.into(),
            "10 120 200 140 0".into(),
        ),
        (
            "G05 portal",
            r#"FieldBounds ( "" ; "P" ; "C::t" )"#.into(),
            "10 300 200 320 0".into(),
        ),
        (
            "G06",
            r#"LayoutObjectNames ( "" ; "P" )"#.into(),
            "fn|po|<|pt|>".into(),
        ),
        (
            "G07",
            r#"RelationInfo ( "" ; "C" )"#.into(),
            "Source:nav|Table:fnd|Options:|fnd::id = C::g".into(),
        ),
        (
            "G08",
            r#"ValueListItems ( "" ; "C1" )"#.into(),
            "b|a|-|Élan|b|10".into(),
        ),
        (
            "G09",
            r##"FieldNames ( "" ; "zz" ) & FieldType ( "" ; "fnd::zz" ) & "#" & Get ( LastError )"##
                .into(),
            "#0".into(),
        ),
        ("FieldNames occurrence", r#"RightValues ( FieldNames ( "" ; "C" ) ; 2 )"#.into(), "t|g|".into()),
        ("FieldStyle", r#"FieldStyle ( "" ; "P" ; "fnd::t" )"#.into(), "Standard".into()),
        ("LayoutNames", r#"LayoutNames ( "" )"#.into(), "fnd|P|LC".into()),
        (
            "LayoutIDs",
            r#"LayoutIDs ( "" )"#.into(),
            format!("{}|{}|{}", nav.l_fnd, nav.p, nav.lc),
        ),
        ("ScriptNames", r#"ScriptNames ( "" )"#.into(), "T1".into()),
        ("ValueListNames", r#"ValueListNames ( "" )"#.into(), "c1".into()),
        ("DatabaseNames", "DatabaseNames".into(), "nav".into()),
        ("WindowNames", r#"WindowNames ( "" )"#.into(), "nav".into()),
        ("other file", r#"LayoutNames ( "x" )"#.into(), "".into()),
        // SCR-16 window parameters (a new window: 0, 0, 1400 × 984 🔸 as built).
        (
            "Window*",
            r#"Get ( WindowZoomLevel ) & "/" & Get ( LayoutViewState ) & "/" & Get ( TextRulerVisible )"#
                .into(),
            "100/0/0".into(),
        ),
        (
            "WindowTop number",
            "Get ( WindowTop ) + Get ( WindowLeft ) + 0 < Get ( WindowWidth ) + Get ( WindowHeight )".into(),
            "1".into(),
        ),
        // CAL-31.
        ("FileName", "Get ( FileName )".into(), "nav".into()),
        ("FilePath", "Get ( FilePath )".into(), "file:/C:/db/nav.fmp12".into()),
        ("FileSize", "Get ( FileSize ) > 0".into(), "1".into()),
        ("system", "Get ( DocumentsPath ) & Get ( Device )".into(), "/C:/Users/u/Documents/2".into()),
        ("SystemPlatform number", "Get ( SystemPlatform ) < -1,5".into(), "1".into()),
        // CAL-35, 01/12/2026 00:44:51,306 local, UTC+1.
        ("D01", "Get ( CurrentDate ) + 1".into(), "02/12/2026".into()),
        ("D03", "GetAsNumber ( Get ( CurrentDate ) )".into(), "739951".into()),
        ("time", "Get ( CurrentTime )".into(), "00:44:51".into()),
        (
            "D04",
            "GetAsNumber ( Get ( CurrentTimestamp ) ) * 1000 - Get ( CurrentTimeUTCMilliseconds )"
                .into(),
            "3599694".into(),
        ),
        (
            "D05",
            "Get ( CurrentTimestamp ) - Get ( CurrentHostTimestamp )".into(),
            "00:00:00".into(),
        ),
        (
            "microseconds",
            "Get ( CurrentTimeUTCMicroseconds ) - Get ( CurrentTimeUTCMilliseconds ) * 1000".into(),
            "0".into(),
        ),
        // CAL-39.
        (
            "O01 O02",
            r#"Get ( NetworkProtocol ) & "/" & Get ( UserCount ) & "/" & Get ( MultiUserState )"#
                .into(),
            "TCP/IP/1/0".into(),
        ),
        (
            "O06",
            r#"JSONGetElement ( Get ( FileLocaleElements ) ; "LocaleID.IDNum" )"#.into(),
            "24".into(),
        ),
    ];
    let mut f = nav.f.clone();
    let steps: Vec<Step> = std::iter::once(set_error_capture(true))
        .chain(
            cases
                .iter()
                .enumerate()
                .map(|(i, (_, src, _))| set_variable(&format!("$$v{i}"), nav.c(src), nav.c("1"))),
        )
        .collect();
    let def = ScriptDef {
        name: "T1".into(),
        in_menu: true,
        full_access: false,
        steps,
    };
    let id = ok(create_script(&mut f, &def, None, WHO, lay()));
    let mut rt = ok(Runtime::new(f, lay(), nav.fnd_table));
    rt.path = std::path::PathBuf::from("C:/db/nav.fmp12");
    for n in ["fn", "po", "pt"] {
        rt.object_names.insert((nav.p, nav.obj[n]), n.into());
    }
    ok(rt.enter_layout(nav.p));
    let mut sc = ScriptCalc::new(loc(), "nav");
    // 01/12/2026 00:44:51,306 local = 23:44:51,306 UTC the day before.
    let local_s: i128 = (739_951 - 1) * 86_400 + 2691;
    let utc_us = (local_s - 3600) * 1_000_000 + 306_000;
    sc.clock = Box::new(move || Clock {
        utc_us,
        offset_secs: 3600,
    });
    sc.system = vec![
        (
            "DocumentsPath".into(),
            Value::Text("/C:/Users/u/Documents/".into()),
        ),
        ("Device".into(), Value::Text("2".into())),
        ("SystemPlatform".into(), Value::Text("-2".into())),
    ];
    ok(rt.run(id, Value::empty(), &mut sc));
    let (mut pass, mut fail) = (0, vec![]);
    for (i, (label, src, want)) in cases.iter().enumerate() {
        let got = rt
            .variable(&format!("$$v{i}"), 1)
            .to_text(loc())
            .replace('\r', "|");
        if got == *want {
            pass += 1;
        } else {
            fail.push(format!("{label}: {src} = {got:?}, want {want:?}"));
        }
    }
    // Helpers: the Unix epoch and the path form.
    let epoch_days = UNIX_EPOCH_US / 86_400_000_000;
    if epoch_days == 719_162
        && file_url(std::path::Path::new("C:\\a b\\gs.fmp12")) == "file:/C:/a b/gs.fmp12"
    {
        pass += 1;
    } else {
        fail.push("helpers".into());
    }
    // F10, D06, O07: the stored codes (CAL-42a `9B` + code).
    for (name, code) in [
        ("FileName", 0x05u8),
        ("FilePath", 0x28),
        ("FileSize", 0x06),
        ("DocumentsPath", 0x49),
        ("TemporaryPath", 0x59),
        ("DesktopPath", 0x48),
        ("PreferencesPath", 0x4D),
        ("FileMakerPath", 0x4A),
        ("SystemDrive", 0x51),
        ("ApplicationVersion", 0x01),
        ("ApplicationArchitecture", 0x73),
        ("SystemPlatform", 0x10),
        ("SystemVersion", 0x1C),
        ("SystemLanguage", 0x0C),
        ("SystemAppearance", 0x2D),
        ("SystemStorageAvailable", 0x89),
        ("Device", 0x69),
        ("ScreenWidth", 0x19),
        ("ScreenHeight", 0x18),
        ("InstalledFMPlugins", 0x64),
        ("CacheFileName", 0x82),
        ("CacheFilePath", 0x83),
        ("OpenDataFileInfo", 0x7B),
        ("CurrentDate", 0x02),
        ("CurrentTime", 0x1D),
        ("CurrentTimestamp", 0x3F),
        ("CurrentTimeUTCMilliseconds", 0x68),
        ("CurrentTimeUTCMicroseconds", 0x85),
        ("CurrentHostTimestamp", 0x3C),
        ("HostName", 0x08),
        ("NetworkProtocol", 0x24),
        ("UserCount", 0x1E),
        ("MultiUserState", 0x0E),
        ("ApplicationLanguage", 0x3B),
        ("FileLocaleElements", 0x7F),
        ("TextRulerVisible", 0x52),
        ("UUID", 0x65),
        ("UUIDNumber", 0x7A),
        ("WindowTop", 0x33),
        ("WindowLeft", 0x32),
        ("WindowWidth", 0x35),
        ("WindowHeight", 0x31),
        ("WindowZoomLevel", 0x55),
        ("LayoutViewState", 0x2F),
    ] {
        let c = compile(&format!("Get ( {name} )"), loc(), &nav.names);
        if c.as_ref().is_ok_and(|c| c.exec == [0x9B, code]) {
            pass += 1;
        } else {
            fail.push(format!("code {name}: {c:?}"));
        }
    }
    println!(
        "CAL-20/31/35/39 runtime vectors: {pass} passed, {} failed, 0 skipped",
        fail.len()
    );
    for f in &fail {
        println!("  FAILED: {f}");
    }
    assert!(fail.is_empty());
}

/// LAY-03 §2.1 through the runtime: `fnd::n` of record 1 set to the text
/// `1,50`, then `GetLayoutObjectAttribute ( "fn" ; "content" )` under each
/// format of [`Runtime::object_formats`] (none: the value's own text),
/// then from the object's stored key `0D` (v1.2 §2.8; the map wins).
#[test]
fn lay03_content() {
    use cal01::display::{FieldFormat, NumberFormat, NumberStyle as N};
    let nav = Nav::new();
    let fmt = |style| FieldFormat {
        number: NumberFormat {
            style,
            decimals: (style == N::Decimal).then_some(2),
            ..NumberFormat::default()
        },
        ..FieldFormat::default()
    };
    // A 179-byte `0D` with type bytes 2–3 = `b2 b3` (§2.7 fixed parts).
    let stored = |b2: u8, b3: u8| {
        let mut v = vec![0u8; 179];
        v[..4].copy_from_slice(&[0x00, 0x0C, b2, b3]);
        v[6..8].copy_from_slice(&[0x20, 0xAC]);
        v[18..22].copy_from_slice(&[0x20, 0x2F, 0x00, 0x2C]);
        v[27] = 2;
        // v1.2 §2.8.1: the Boolean labels at 28 and 44.
        v[28..34].copy_from_slice(&[0, b'O', 0, b'u', 0, b'i']);
        v[44..50].copy_from_slice(&[0, b'N', 0, b'o', 0, b'n']);
        v[151] = 0x9F;
        v
    };
    type Case = (Option<FieldFormat>, Option<Vec<u8>>, &'static str);
    let mut cases: Vec<Case> = [
        (None, "1,5"),
        (Some(fmt(N::AsEntered)), "1,50"),
        (Some(fmt(N::General)), "1,50"),
        (Some(fmt(N::Boolean)), "Oui"),
        (Some(fmt(N::Decimal)), "1,50"),
        (Some(fmt(N::Currency)), "1,5€"),
        (Some(fmt(N::Percent)), "150%"),
        (Some(fmt(N::Scientific)), "1,5E+0"),
    ]
    .into_iter()
    .map(|(f, w)| (f, None, w))
    .collect();
    cases.extend([
        (None, Some(stored(0x40, 0x14)), "150%"),
        (None, Some(stored(0x40, 0x20)), "Oui"),
        (None, Some(stored(0x40, 0x05)), "1,50"),
        (None, Some(stored(0x40, 0x08)), "1,50"),
        (Some(fmt(N::Currency)), Some(stored(0x40, 0x20)), "1,5€"),
    ]);
    let mut fails = vec![];
    for (format, raw, want) in &cases {
        let mut f = nav.f.clone();
        let k = |n: u32| ok(key_number(n).ok_or("key"));
        let key = ItemKey::value(vec![
            vec![0x04],
            vec![0x05],
            k(nav.p),
            vec![0x05],
            k(nav.obj["fn"]),
            vec![0x0D],
        ]);
        match raw {
            Some(raw) => {
                ok(fmstore::update::put(&mut f, key, raw.clone(), lay()));
            }
            // A field object without `0D` (LAY-02 v1.11 writes one on new
            // fields, so it is removed here).
            None if format.is_none() => {
                ok(fmstore::update::delete(&mut f, &key, lay()));
            }
            None => {}
        }
        let def = ScriptDef {
            name: "L3".into(),
            in_menu: true,
            full_access: false,
            steps: vec![
                set_field(nav.fields["n"], nav.c(r#""1,50""#)),
                set_variable(
                    "$$L",
                    nav.c(r#"GetLayoutObjectAttribute ( "fn" ; "content" )"#),
                    nav.c("1"),
                ),
            ],
        };
        let id = ok(create_script(&mut f, &def, None, WHO, lay()));
        let mut rt = ok(Runtime::new(f, lay(), nav.fnd_table));
        rt.object_names.insert((nav.p, nav.obj["fn"]), "fn".into());
        if let Some(fm) = format {
            rt.object_formats.insert((nav.p, nav.obj["fn"]), fm.clone());
        }
        ok(rt.enter_layout(nav.p));
        ok(rt.run(id, Value::empty(), &mut ScriptCalc::new(loc(), "nav")));
        let got = rt.variable("$$L", 1).to_text(loc());
        if got != *want {
            fails.push(format!(
                "{format:?} {}: got {got:?}, want {want:?}",
                raw.is_some()
            ));
        }
    }
    println!(
        "LAY-03 content through the runtime: {}/{} pass",
        cases.len() - fails.len(),
        cases.len()
    );
    assert!(fails.is_empty(), "{fails:#?}");
}
