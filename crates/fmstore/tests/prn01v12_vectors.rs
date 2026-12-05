//! PRN-01 v1.2 §2.5 (q1–q5, part storage, object print options, Enter
//! Preview Mode) on the synthetic file of `prn01_vectors.rs`: table `fnd`
//! with the 50 records of CAL-41a annex A and `g` = `Div ( id ; 10 )`,
//! layout `PR` with the §2.5 parts, each case on a fresh file.
//! Run with `--nocapture` for the summary.
//!
//! Text measurer: fonts are out of scope, so the slide test measures 28
//! points per character. The spec gives one width: `n` (75 wide, holding
//! `1`) shrank by 47 points, so `1` measures 75 − 47 = 28; other widths
//! are not observed.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, DISPLAY_EDIT, NewKind, OBJ_FLAGS, OBJ_HIDE_WHEN_PRINTING, OBJ_SLIDE_LEFT, Object,
    PART_BODY, PART_FOOTER, PART_HEADER, PART_SUB_SUMMARY_ABOVE, PART_SUB_SUMMARY_BELOW,
    PART_TRAILING_SUMMARY, Part, Place, Value as BlockValue, add_object, create_layout,
    field_record, read_layouts, read_objects, set_parts,
};
use fmstore::occurrences::read_occurrences;
use fmstore::paginate::{PartKind, Placed, print_objects, report_parts};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::relations::SortEntry;
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, ENTER_PREVIEW_MODE, FieldRef, ScriptDef, encode_step, enter_preview_mode, sort_records,
};
use fmstore::tables::{Author, create_table, parse_id_value};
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

/// Which §2.5 changes a case has.
#[derive(Clone, Copy, Default)]
struct Case {
    page_break: bool,
    trailing: bool,
    hide_t: bool,
    slide: bool,
}

/// The ids of the body objects `t`, `n`, `g`.
struct Objs {
    t: u32,
    n: u32,
    g: u32,
}

/// The runtime on layout `PR` with `c`'s parts (footer and grand summary
/// always, q1), sorted by `g` unless `sorted` is false, in preview; and
/// the body objects.
fn setup(c: Case, sorted: bool) -> (Runtime, Vec<Object>, Objs) {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "fnd", WHO, Layout::default()));
    let text = NewField::standard(DataType::Text);
    let num = NewField::standard(DataType::Number);
    let g = ok(create_field(&mut f, T, "g", &num, WHO, Layout::default())).0;
    let t = ok(create_field(&mut f, T, "t", &text, WHO, Layout::default())).0;
    let n = ok(create_field(&mut f, T, "n", &num, WHO, Layout::default())).0;
    let info = ok(FieldInfo::from_catalog(&f, T));
    for id in (1..=33).chain(52..=68) {
        let mut r = Record::default();
        let fid = ok(u16::try_from(g));
        r.fields
            .entry(fid)
            .or_default()
            .insert(1, (id / 10).to_string());
        ok(create_record(&mut f, T, &r, &info, Layout::default()));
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
    let by_g = |p: Part| {
        p.with_sort_field(FieldRef {
            occurrence: occ,
            field: g,
        })
        .unwrap_or_else(|| panic!("sort field"))
    };
    let mut parts = vec![
        Part::new(PART_HEADER, 0.0, 110.0),
        by_g(Part::new(PART_SUB_SUMMARY_ABOVE, 110.0, 48.0).with_options(u64::from(c.page_break))),
        // 🔸 the body's 128, kept opaque.
        Part::new(PART_BODY, 158.0, 44.0).with_options(128),
    ];
    if c.trailing {
        parts.push(by_g(Part::new(PART_SUB_SUMMARY_BELOW, 202.0, 22.0)));
    }
    let top = if c.trailing { 224.0 } else { 202.0 };
    parts.push(Part::new(PART_TRAILING_SUMMARY, top, 22.0));
    parts.push(Part::new(PART_FOOTER, top + 22.0, 24.0));
    ok(set_parts(&mut f, pr, &parts, WHO, Layout::default()));

    // Body objects: t, then n at 262–337 (75 wide) and g at 338, one
    // point apart; on the page, x + 12 = 274 and 350.
    let mut add = |field, left, right, flags: u64| {
        let b = Bounds {
            top: 160.0,
            left,
            bottom: 180.0,
            right,
        };
        let mut r = field_record(
            b,
            FieldRef {
                occurrence: occ,
                field,
            },
            DISPLAY_EDIT,
            None,
        );
        r.set(3, BlockValue::Int(OBJ_FLAGS | flags));
        ok(add_object(
            &mut f,
            pr,
            r,
            Place::Auto,
            WHO,
            Layout::default(),
        ))
    };
    let slide = if c.slide { OBJ_SLIDE_LEFT } else { 0 };
    let hide = if c.hide_t { OBJ_HIDE_WHEN_PRINTING } else { 0 };
    let ids = Objs {
        t: add(t, 10.0, 250.0, hide),
        n: add(n, 262.0, 337.0, slide),
        g: add(g, 338.0, 413.0, slide),
    };
    let objects = ok(read_objects(&f, pr)).objects;

    let def = ScriptDef {
        name: "s".into(),
        in_menu: true,
        full_access: false,
        steps: vec![
            sort_records(Some(vec![SortEntry::new(occ, g, false)]), false),
            enter_preview_mode(false),
        ],
    };
    let unsorted = ScriptDef {
        name: "u".into(),
        steps: vec![enter_preview_mode(false)],
        ..def.clone()
    };
    let s = ok(scripts::create_script(
        &mut f,
        if sorted { &def } else { &unsorted },
        None,
        WHO,
        Layout::default(),
    ));
    let mut rt = ok(Runtime::new(f, Layout::default(), T));
    assert_eq!(ok(rt.enter_layout(pr)), 0);
    ok(rt.run(s, Value::empty(), &mut Lit));
    (rt, objects, ids)
}

/// `g` of record `r` (records were created in annex order).
fn record_g(r: u64) -> u32 {
    let annex: Vec<u32> = (1..=33).chain(52..=68).collect();
    annex[usize::try_from(r).unwrap_or(0) - 1] / 10
}

fn find(p: &fmstore::paginate::Page, f: impl Fn(&Placed) -> bool) -> Vec<f64> {
    p.parts
        .iter()
        .filter(|x| f(&x.placed))
        .map(|x| x.y)
        .collect()
}

#[test]
fn prn01_v12_vectors() {
    let mut t = Tally::default();

    // Part storage (§2.5).
    let d1 = parse_id_value(&[3, 0xD0, 0, 1]).unwrap_or_else(|| panic!("D00001"));
    let sub = Part::new(PART_SUB_SUMMARY_ABOVE, 110.0, 48.0)
        .with_options(1)
        .with_sort_field(FieldRef {
            occurrence: d1,
            field: 14,
        })
        .unwrap_or_else(|| panic!("sort field"));
    t.check(
        "field 6 = 08 07 00 03D00001 01 0E",
        sub.block.bytes(6) == Some(&[8, 7, 0, 3, 0xD0, 0, 1, 1, 0x0E][..]),
        || format!("{:02X?}", sub.block.bytes(6)),
    );
    t.check(
        "top 110 / height 48 as f64",
        110f64.to_bits() == 0x405B_8000_0000_0000
            && 48f64.to_bits() == 0x4048_0000_0000_0000
            && (sub.top(), sub.height()) == (Some(110.0), Some(48.0)),
        String::new,
    );
    let body = Part::new(PART_BODY, 158.0, 44.0).with_options(128);
    t.check(
        "options: 1 = page break, body 128 opaque",
        sub.page_break_before() && sub.options() == 1 && !body.page_break_before(),
        || format!("{} {}", sub.options(), body.options()),
    );
    let kinds: Vec<PartKind> = report_parts(
        &[
            Part::new(PART_HEADER, 0.0, 110.0),
            sub.clone(),
            body,
            Part::new(PART_SUB_SUMMARY_BELOW, 202.0, 22.0)
                .with_sort_field(FieldRef {
                    occurrence: d1,
                    field: 14,
                })
                .unwrap_or_else(|| panic!("sort field")),
            Part::new(PART_TRAILING_SUMMARY, 224.0, 22.0),
            Part::new(PART_FOOTER, 246.0, 24.0),
            Part::new(2, 270.0, 22.0),
        ],
        |_| Some("g".into()),
    )
    .into_iter()
    .map(|p| p.kind)
    .collect();
    let want = [
        PartKind::Header,
        PartKind::LeadingSubSummary("g".into()),
        PartKind::Body,
        PartKind::TrailingSubSummary("g".into()),
        PartKind::GrandSummary,
        PartKind::Footer,
        PartKind::LeadingGrandSummary,
    ];
    t.check("types 1/3/4/5/6/7/2", kinds == want, || {
        format!("{kinds:?}")
    });

    // q1: footer and grand summary.
    let (rt, _, _) = setup(Case::default(), true);
    let pages = ok(rt.paginate());
    t.check("q1 4 pages", pages.len() == 4, || pages.len().to_string());
    let footers: Vec<Vec<f64>> = pages
        .iter()
        .map(|p| find(p, |x| *x == Placed::Footer))
        .collect();
    t.check(
        "q1 footer at 806 on every page",
        footers.iter().all(|f| f == &[806.0]),
        || format!("{footers:?}"),
    );
    let end1 = pages[0]
        .parts
        .iter()
        .rfind(|x| matches!(x.placed, Placed::Body(_)))
        .map(|x| (x.y, x.y + x.height));
    t.check(
        "q1 page 1 ends 746–790",
        end1 == Some((746.0, 790.0)),
        || format!("{end1:?}"),
    );
    let gs: Vec<(usize, Vec<f64>)> = pages
        .iter()
        .map(|p| (p.number, find(p, |x| *x == Placed::GrandSummary)))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    t.check(
        "q1 GS once, page 4 at 610",
        gs == [(4, vec![610.0])],
        || format!("{gs:?}"),
    );
    let total: usize = pages.iter().map(|p| p.records().len()).sum();
    t.check("q1 50 records", total == 50, || total.to_string());
    t.check(
        "q1 preview page count",
        rt.window_mode() == 2 && rt.page_number() == Some(1),
        || format!("{} {:?}", rt.window_mode(), rt.page_number()),
    );

    // q2: page break before each occurrence.
    let q2 = Case {
        page_break: true,
        ..Case::default()
    };
    let (rt, _, _) = setup(q2, true);
    let pages = ok(rt.paginate());
    t.check("q2 6 pages", pages.len() == 6, || pages.len().to_string());
    let firsts: Vec<(f64, Option<u32>)> = pages
        .iter()
        .map(|p| match &p.parts[1].placed {
            Placed::SubSummary {
                record,
                leading: true,
                ..
            } => (p.parts[1].y, Some(record_g(*record))),
            _ => (p.parts[1].y, None),
        })
        .collect();
    let want: Vec<(f64, Option<u32>)> = [0, 1, 2, 3, 5, 6]
        .into_iter()
        .map(|g| (122.0, Some(g)))
        .collect();
    t.check(
        "q2 each group starts a page (0 1 2 3 5 6)",
        firsts == want,
        || format!("{firsts:?}"),
    );
    let gs = find(&pages[5], |x| *x == Placed::GrandSummary);
    t.check("q2 GS page 6 at 566", gs == [566.0], || format!("{gs:?}"));

    // Unsorted with the page break: no sub-summary, no break.
    let (rt, _, _) = setup(q2, false);
    let pages = ok(rt.paginate());
    let subs = pages
        .iter()
        .flat_map(|p| &p.parts)
        .filter(|x| matches!(x.placed, Placed::SubSummary { .. }))
        .count();
    t.check("q2 unsorted: no sub-summary", subs == 0, || {
        subs.to_string()
    });
    let counts: Vec<usize> = pages.iter().map(|p| p.records().len()).collect();
    // (806 − 122) / 44 = 15 records per page above the footer.
    t.check(
        "q2 unsorted: 15 per page above the footer",
        counts == [15, 15, 15, 5],
        || format!("{counts:?}"),
    );

    // q3: t hidden when printing; q4: n and g slide left.
    let measure = |s: &str| 28.0 * s.chars().count() as f64;
    for (name, c) in [
        ("q3", Case { hide_t: true, ..q2 }),
        (
            "q4",
            Case {
                hide_t: true,
                slide: true,
                ..q2
            },
        ),
    ] {
        let (rt, objects, ids) = setup(c, true);
        let pages = ok(rt.paginate()).len();
        t.check(&format!("{name} 6 pages"), pages == 6, || pages.to_string());
        let content = |o: &Object| Some(if o.id == ids.n { "1" } else { "0" }.to_string());
        let drawn = print_objects(&objects, content, &measure);
        let x = |id: u32| {
            drawn
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.bounds.left + 12.0)
        };
        let g_x = if name == "q3" { 350.0 } else { 303.0 };
        t.check(&format!("{name} t not drawn"), x(ids.t).is_none(), || {
            format!("{drawn:?}")
        });
        t.check(
            &format!("{name} n at 274, g at {g_x}"),
            (x(ids.n), x(ids.g)) == (Some(274.0), Some(g_x)),
            || format!("{:?} {:?}", x(ids.n), x(ids.g)),
        );
        if name == "q4" {
            let n_w = drawn
                .iter()
                .find(|d| d.id == ids.n)
                .map(|d| d.bounds.right - d.bounds.left);
            t.check("q4 n shrinks 75 → 28 (47)", n_w == Some(28.0), || {
                format!("{n_w:?}")
            });
        }
    }
    // Without the hidden t, n still has nothing shrinking on its left.
    let (_, objects, ids) = setup(Case { slide: true, ..q2 }, true);
    let drawn = print_objects(&objects, |_| Some("1".into()), &measure);
    let lefts: Vec<f64> = drawn.iter().map(|d| d.bounds.left + 12.0).collect();
    t.check(
        "slide: t drawn, n stays, g 303",
        lefts == [22.0, 274.0, 303.0] && drawn[0].id == ids.t,
        || format!("{lefts:?}"),
    );

    // q5: trailing sub-summary END.
    let q5 = Case {
        trailing: true,
        hide_t: true,
        slide: true,
        ..q2
    };
    let (rt, _, _) = setup(q5, true);
    let pages = ok(rt.paginate());
    t.check("q5 6 pages", pages.len() == 6, || pages.len().to_string());
    let mut ends = vec![];
    for p in &pages {
        for w in p.parts.windows(2) {
            if let Placed::SubSummary {
                record,
                leading: false,
                ..
            } = w[1].placed
            {
                let after = w[0].placed == Placed::Body(record) && w[1].y == w[0].y + 44.0;
                ends.push((record_g(record), after, w[1].height));
            }
        }
    }
    let want: Vec<(u32, bool, f64)> = [0, 1, 2, 3, 5, 6]
        .into_iter()
        .map(|g| (g, true, 22.0))
        .collect();
    t.check(
        "q5 END after each group's last record",
        ends == want,
        || format!("{ends:?}"),
    );
    let last_rec = pages
        .iter()
        .map(|p| p.records().last().map(|&r| record_g(r)).unwrap_or(u32::MAX));
    t.check(
        "q5 END is at each group's last record",
        last_rec.eq([0, 1, 2, 3, 5, 6]),
        String::new,
    );
    let last = &pages[5];
    let end = find(last, |x| {
        matches!(x, Placed::SubSummary { leading: false, .. })
    });
    let gs = find(last, |x| *x == Placed::GrandSummary);
    t.check(
        "q5 END 566, GS 588",
        (end, gs) == (vec![566.0], vec![588.0]),
        || format!("{:?}", last.parts),
    );

    // Storage read back: the stored options survive.
    let parts = ok(read_layouts(&rt.file))
        .into_values()
        .find(|l| l.name == "PR")
        .and_then(|l| l.parts)
        .unwrap_or_default();
    let opts: Vec<u64> = parts.iter().map(Part::options).collect();
    t.check("q5 stored options", opts == [0, 1, 128, 0, 0, 0], || {
        format!("{opts:?}")
    });

    // Enter Preview Mode (code 41) [Pause:Off]: param 00000000, flags 0000.
    let off = ok(encode_step(&enter_preview_mode(false)));
    t.check(
        "step 41 no pause",
        off[20..] == [0x00, 0x29, 0, 0, 0, 0, 0, 0] && ENTER_PREVIEW_MODE == 41,
        || format!("{:02X?}", &off[20..]),
    );
    let on = ok(encode_step(&enter_preview_mode(true)));
    t.check(
        "step 41 pause 🔸 00000100",
        on[20..] == [0x00, 0x29, 0, 0, 0x01, 0, 0, 0],
        || format!("{:02X?}", &on[20..]),
    );

    t.report("PRN-01 v1.2");
}
