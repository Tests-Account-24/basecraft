//! LAY-07 v1.0 §3 (views, View As, preview) and §2.5 (key `F1`), on the
//! synthetic file of `prn01_vectors.rs`: table `fnd` with the 50 records
//! of CAL-41a annex A, layout `PR` (header 110, body 44: 4 pages in Form
//! view, PRN-01 P01). « Open » is entering `PR` in a new runtime. Each
//! step is a one-step script; the log after it is `Get ( LastError )`,
//! `WindowMode`, `LayoutViewState`, `PageNumber`, `RecordNumber`,
//! `FoundCount`. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::header::Header;
use fmstore::layouts::{
    NewKind, PART_BODY, PART_HEADER, Part, Views, create_layout, read_layout_header, read_layouts,
    set_layout_views, set_parts,
};
use fmstore::occurrences::read_occurrences;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, GoTo, ScriptDef, Step, VIEW_AS, VIEW_CYCLE, VIEW_FORM, VIEW_LIST, VIEW_TABLE,
    enter_browse_mode, enter_find_mode, enter_preview_mode, go_to_record, window_option,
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

struct Lit;

impl Calc for Lit {
    fn eval(&mut self, f: &scripts::Calc, _rt: &mut Runtime) -> Result<Value, u16> {
        Ok(Value::Text(String::from_utf8_lossy(&f.source).into_owned()))
    }
    fn text(&self, v: &Value) -> String {
        v.to_text(fmlocale::fr_fr())
    }
    fn truth(&self, _v: &Value) -> bool {
        false
    }
}

#[derive(Clone, Copy)]
enum S {
    Form,
    List,
    Table,
    Cycle,
    Preview,
    Find,
    Browse,
    Next,
    Last,
    First,
}

const ALL: [S; 10] = [
    S::Form,
    S::List,
    S::Table,
    S::Cycle,
    S::Preview,
    S::Find,
    S::Browse,
    S::Next,
    S::Last,
    S::First,
];

fn step_of(s: S) -> Step {
    match s {
        S::Form => window_option(VIEW_AS, VIEW_FORM),
        S::List => window_option(VIEW_AS, VIEW_LIST),
        S::Table => window_option(VIEW_AS, VIEW_TABLE),
        S::Cycle => window_option(VIEW_AS, VIEW_CYCLE),
        S::Preview => enter_preview_mode(false),
        S::Find => enter_find_mode(),
        S::Browse => enter_browse_mode(false),
        S::Next => go_to_record(GoTo::Next {
            exit_after_last: false,
        }),
        S::Last => go_to_record(GoTo::Last),
        S::First => go_to_record(GoTo::First),
    }
}

/// The file `lv` with `views` on `PR` (none: `F1` absent), opened on `PR`.
struct Lv {
    rt: Runtime,
    ids: [u32; 10],
}

impl Lv {
    fn open(views: Option<Views>) -> Self {
        let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
        ok(create_table(&mut f, "fnd", WHO, Layout::default()));
        let info = ok(FieldInfo::from_catalog(&f, T));
        for _ in 0..50 {
            ok(create_record(
                &mut f,
                T,
                &Record::default(),
                &info,
                Layout::default(),
            ));
        }
        let occ = ok(read_occurrences(&f))
            .into_iter()
            .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("no occurrence"));
        let pr = ok(create_layout(
            &mut f,
            "PR",
            occ,
            NewKind::Form,
            true,
            None,
            WHO,
            Layout::default(),
        ));
        let parts = [
            Part::new(PART_HEADER, 0.0, 110.0),
            Part::new(PART_BODY, 110.0, 44.0),
        ];
        ok(set_parts(&mut f, pr, &parts, WHO, Layout::default()));
        if let Some(v) = views {
            ok(set_layout_views(&mut f, pr, v, WHO, Layout::default()));
        }
        let mut ids = [0; 10];
        for (i, s) in ALL.into_iter().enumerate() {
            let def = ScriptDef {
                name: format!("s{i}"),
                in_menu: true,
                full_access: false,
                steps: vec![step_of(s)],
            };
            ids[i] = ok(scripts::create_script(
                &mut f,
                &def,
                None,
                WHO,
                Layout::default(),
            ));
        }
        let mut rt = ok(Runtime::new(f, Layout::default(), T));
        assert_eq!(ok(rt.enter_layout(pr)), 0);
        Self { rt, ids }
    }

    fn run(&mut self, s: S) -> &mut Self {
        let id = self.ids[s as usize];
        ok(self.rt.run(id, Value::empty(), &mut Lit));
        self
    }

    /// error, mode, view, page, record number, found count.
    fn log(&self) -> (u16, u8, u8, usize, usize, usize) {
        let r = &self.rt;
        (
            r.last_error(),
            r.window_mode(),
            r.layout_view_state(),
            r.get_page_number(),
            r.record_number(),
            r.found_count(),
        )
    }

    fn view(&self) -> u8 {
        self.rt.layout_view_state()
    }
}

fn views(default: u8, allowed: [bool; 3]) -> Views {
    Views { default, allowed }
}

const ALL_OK: [bool; 3] = [true, true, true];

#[test]
fn lay07_vectors() {
    let mut t = Tally::default();

    // V01: open, default List.
    let mut lv = Lv::open(Some(views(1, ALL_OK)));
    let l = lv.log();
    t.check("V01", (l.1, l.2, l.3) == (0, 1, 0), || format!("{l:?}"));
    // V02: Form, List, Table.
    let got: Vec<u8> = [S::Form, S::List, S::Table]
        .into_iter()
        .map(|s| lv.run(s).view())
        .collect();
    t.check("V02", got == [0, 1, 2], || format!("{got:?}"));
    // V03: Cycle from Table, all allowed.
    let v = lv.run(S::Cycle).view();
    t.check("V03", v == 0, || v.to_string());

    // V04: preview in Form view.
    lv.run(S::Preview);
    let l = lv.log();
    t.check("V04", (l.1, l.2, l.3) == (2, 0, 1), || format!("{l:?}"));
    // V05: List in preview.
    lv.run(S::List);
    let l = lv.log();
    t.check("V05", (l.0, l.1, l.2, l.3) == (0, 2, 1, 1), || {
        format!("{l:?}")
    });
    // V06: Find after a Table preview.
    lv.run(S::Table).run(S::Find);
    let l = lv.log();
    t.check("V06", (l.1, l.2, l.5) == (1, 2, 1), || format!("{l:?}"));
    // §2.4: Browse from Find gives the found set back, view kept;
    // CAL-32: the page number is the highest page reached (1) + 1.
    lv.run(S::Browse);
    let l = lv.log();
    t.check(
        "browse after find",
        (l.1, l.2, l.3, l.5) == (0, 2, 2, 50),
        || format!("{l:?}"),
    );

    // V10: preview in Form view, then Next, Last, First.
    let mut lv = Lv::open(None);
    let l = lv.log();
    t.check("page 0 before preview", l.3 == 0, || format!("{l:?}"));
    lv.run(S::Preview);
    let mut pages = vec![];
    for s in [S::Next, S::Last, S::First] {
        let l = lv.run(s).log();
        pages.push((l.0, l.3, l.4));
    }
    t.check("V10", pages == [(0, 2, 1), (0, 4, 1), (0, 1, 1)], || {
        format!("{pages:?}")
    });
    // §2.4, CAL-32: after reaching page 4, PageNumber is 5 outside preview.
    lv.run(S::Last).run(S::Browse);
    let l = lv.log();
    t.check("page kept in browse", (l.1, l.3) == (0, 5), || {
        format!("{l:?}")
    });
    lv.run(S::Find);
    let l = lv.log();
    t.check("page kept in find", (l.1, l.3) == (1, 5), || {
        format!("{l:?}")
    });
    // View As works in find mode too (§2.2).
    let v = lv.run(S::List).view();
    t.check("view in find", v == 1, || v.to_string());

    // V07–V09: default Table, Form not allowed.
    let no_form = [false, true, true];
    let mut lv = Lv::open(Some(views(2, no_form)));
    t.check("V07", lv.view() == 2, || lv.view().to_string());
    lv.run(S::Form);
    let l = lv.log();
    t.check("V08", (l.0, l.2) == (0, 0), || format!("{l:?}"));
    lv.run(S::List);
    let got: Vec<u8> = (0..3).map(|_| lv.run(S::Cycle).view()).collect();
    t.check("V09", got == [2, 1, 2], || format!("{got:?}"));
    // From the forbidden Form, Cycle goes to List.
    let before = lv.rt.file.clone();
    let v = lv.run(S::Form).run(S::Cycle).view();
    t.check("cycle from forbidden Form", v == 1, || v.to_string());
    // §2.1: the view switched to is not saved in the file.
    t.check("view not saved", lv.rt.file == before, String::new);

    // §2.5 storage samples: decode, then encode on the sample itself.
    let samples: [(u64, Views); 6] = [
        (0x0000_000F_18F3_0A21, views(1, ALL_OK)),
        (0x0000_000F_18F3_0829, views(0, [true, true, false])),
        (0x0000_000F_18D3_0821, views(0, ALL_OK)),
        (0x0000_000F_18D3_4A21, views(2, ALL_OK)),
        (0x0000_000F_18D3_4A25, views(2, [true, false, true])),
        (0x0000_000F_18D3_4A23, views(2, [false, true, true])),
    ];
    for (i, (f1, v)) in samples.iter().enumerate() {
        let d = Views::decode(*f1);
        let e = v.encode(*f1);
        t.check(&format!("F1 sample {}", i + 1), d == *v && e == *f1, || {
            format!("{d:?} {e:016X}")
        });
    }
    // V11: from the file as made, Table not allowed and default Form.
    let e = views(0, [true, true, false]).encode(samples[0].0);
    t.check("V11", e == 0x0000_000F_18F3_0829, || format!("{e:016X}"));
    // Each sample encoded on the previous one (bytes 1–6 kept).
    let chain = samples
        .windows(2)
        .all(|w| w[1].1.encode(w[1].0 & !0xFFFF | (w[0].0 & 0xFFFF)) == w[1].0);
    t.check("F1 chain keeps bytes 1-6", chain, String::new);

    // Both copies written, equal, through the file.
    let lv = Lv::open(Some(views(1, ALL_OK)));
    let file = &lv.rt.file;
    let pr = lv.rt.window().layout.unwrap_or(0);
    let entry = ok(read_layouts(file)).get(&pr).map(|l| l.f1);
    let summary = ok(read_layout_header(file))
        .summaries
        .get(&pr)
        .map(|s| s.f1);
    t.check(
        "F1 entry and catalogue",
        // (The layout stored none: the usual ones, `F1_USUAL`, kept.)
        entry == Some(0x0000_000F_00F3_0A01) && summary == entry,
        || format!("{entry:X?} {summary:X?}"),
    );
    let mut f = file.to_vec();
    let v11 = views(0, [true, true, false]);
    ok(set_layout_views(&mut f, pr, v11, WHO, Layout::default()));
    let entry = ok(read_layouts(&f)).get(&pr).map(|l| l.f1);
    let summary = ok(read_layout_header(&f)).summaries.get(&pr).map(|s| s.f1);
    t.check(
        "V11 in the file",
        entry == Some(0x0000_000F_00F3_0809) && summary == entry,
        || format!("{entry:X?} {summary:X?}"),
    );
    // §2.1: the current view is not saved; a new layout has no F1 (Form).
    let fresh = Lv::open(None);
    let f1 = ok(read_layouts(&fresh.rt.file)).get(&pr).map(|l| l.f1);
    t.check("no F1 on a new layout", f1 == Some(0), || {
        format!("{f1:X?}")
    });

    t.report("LAY-07");
}
