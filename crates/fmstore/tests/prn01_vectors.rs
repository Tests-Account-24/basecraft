//! PRN-01 v1.1 §2.2–§3 through [`fmstore::paginate`] and the runtime's
//! preview mode, on a synthetic file: table `fnd` with the 50 records of
//! CAL-41a annex A (ids 1–33, 52–68) and `g` = `Div ( id ; 10 )` (FND-03),
//! and a layout `PR` with the spec's parts: header 110, leading
//! sub-summary by `g` 48, body 44.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, PART_BODY, PART_HEADER, Part, create_layout, set_parts};
use fmstore::occurrences::read_occurrences;
use fmstore::paginate::{Page, PageSetup, Placed};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::relations::SortEntry;
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{self, FieldRef, GoTo, ScriptDef, go_to_record, sort_records, unsort};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
/// 🔸 LAY-01 does not give the type of a sub-summary above the body;
/// the paginator goes by position.
const SUB_ABOVE: u64 = 3;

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

/// The runtime on layout `PR`, and the script ids: sort by `g`, unsort,
/// first page, last page.
fn setup() -> (Runtime, [u32; 4]) {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "fnd", WHO, Layout::default()));
    let spec = NewField::standard(DataType::Number);
    let g = ok(create_field(&mut f, T, "g", &spec, WHO, Layout::default())).0;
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
    let sub = Part::new(SUB_ABOVE, 110.0, 48.0)
        .with_sort_field(FieldRef {
            occurrence: occ,
            field: g,
        })
        .unwrap_or_else(|| panic!("sort field"));
    let parts = [
        Part::new(PART_HEADER, 0.0, 110.0),
        sub,
        Part::new(PART_BODY, 158.0, 44.0),
    ];
    ok(set_parts(&mut f, pr, &parts, WHO, Layout::default()));
    let steps = [
        sort_records(Some(vec![SortEntry::new(occ, g, false)]), false),
        unsort(),
        go_to_record(GoTo::First),
        go_to_record(GoTo::Last),
    ];
    let mut ids = [0; 4];
    for (i, s) in steps.into_iter().enumerate() {
        let def = ScriptDef {
            name: format!("s{i}"),
            in_menu: true,
            full_access: false,
            steps: vec![s],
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
    (rt, ids)
}

/// The tops of the parts after the header.
fn tops(p: &Page) -> Vec<f64> {
    p.parts.iter().skip(1).map(|x| x.y).collect()
}

fn subs(pages: &[Page]) -> Vec<String> {
    pages
        .iter()
        .flat_map(|p| &p.parts)
        .filter(|x| matches!(x.placed, Placed::SubSummary { .. }))
        .map(|x| format!("{}@{}", x.y, x.height))
        .collect()
}

fn run(rt: &mut Runtime, id: u32) {
    ok(rt.run(id, Value::empty(), &mut Lit));
}

#[test]
fn prn01_vectors() {
    let mut t = Tally::default();
    let (mut rt, [sort, unsorted, first, last]) = setup();
    run(&mut rt, unsorted);

    // Unsorted (P01–P03, §2.4).
    let pages = ok(rt.paginate());
    let counts: Vec<usize> = pages.iter().map(|p| p.records().len()).collect();
    t.check("P01", pages.len() == 4, || format!("{} pages", pages.len()));
    t.check("P02", counts == [16, 16, 16, 2], || format!("{counts:?}"));
    t.check("P03", subs(&pages).is_empty(), || {
        format!("{:?}", subs(&pages))
    });
    let full: Vec<f64> = (0..16).map(|i| 122.0 + 44.0 * f64::from(i)).collect();
    for p in &pages[..3] {
        t.check(
            &format!("fill unsorted p{}", p.number),
            tops(p) == full,
            || format!("{:?}", tops(p)),
        );
    }
    let last_end = pages[0].parts.last().map(|x| x.y + x.height);
    t.check("16th ends at 826", last_end == Some(826.0), || {
        format!("{last_end:?}")
    });
    t.check("unsorted p4", tops(&pages[3]) == [122.0, 166.0], || {
        format!("{:?}", tops(&pages[3]))
    });
    let headers = pages
        .iter()
        .all(|p| p.parts[0].placed == Placed::Header && p.parts[0].y == 12.0);
    t.check("header on every page", headers, String::new);
    let numbers: Vec<usize> = pages.iter().map(|p| p.number).collect();
    t.check("P06 page numbers", numbers == [1, 2, 3, 4], || {
        format!("{numbers:?}")
    });
    let s = PageSetup::default();
    t.check(
        "P07",
        (s.width, s.height, s.top(), s.bottom()) == (595.0, 842.0, 12.0, 830.0),
        || format!("{s:?}"),
    );

    // Sorted by g (P05, §2.4).
    run(&mut rt, sort);
    let pages = ok(rt.paginate());
    t.check("sorted pages", pages.len() == 4, || {
        format!("{} pages", pages.len())
    });
    let values: Vec<String> = pages
        .iter()
        .flat_map(|p| &p.parts)
        .filter_map(|x| match &x.placed {
            Placed::SubSummary { record, .. } => Some(record_g(*record).to_string()),
            _ => None,
        })
        .collect();
    t.check("P05", values == ["0", "1", "2", "3", "5", "6"], || {
        format!("{values:?}")
    });
    let total: usize = pages.iter().map(|p| p.records().len()).sum();
    t.check("sorted 50 records", total == 50, || total.to_string());
    let mut p2: Vec<f64> = (0..7).map(|i| 122.0 + 44.0 * f64::from(i)).collect();
    p2.pop();
    p2.push(386.0);
    p2.extend((0..9).map(|i| 434.0 + 44.0 * f64::from(i)));
    t.check("sorted p2", tops(&pages[1]) == p2, || {
        format!("{:?}", tops(&pages[1]))
    });
    let end2 = pages[1].parts.last().map(|x| (x.y, x.y + x.height));
    t.check(
        "sorted p2 ends 786–830",
        end2 == Some((786.0, 830.0)),
        || format!("{end2:?}"),
    );
    let mut p4 = vec![122.0];
    p4.extend((0..9).map(|i| 170.0 + 44.0 * f64::from(i)));
    t.check("sorted p4", tops(&pages[3]) == p4, || {
        format!("{:?}", tops(&pages[3]))
    });
    t.check(
        "sub-summary 48 (122 → 170)",
        subs(&pages[3..]) == ["122@48"],
        || format!("{:?}", subs(&pages[3..])),
    );
    let p3_last = pages[2].records().last().map(|&r| record_g(r));
    t.check("p3 ends with group 5", p3_last == Some(5), || {
        format!("{p3_last:?}")
    });

    // Preview (P04, §2.2).
    t.check(
        "browse mode",
        rt.window_mode() == 0 && rt.page_number().is_none(),
        || format!("{} {:?}", rt.window_mode(), rt.page_number()),
    );
    t.check(
        "preview entered",
        ok(rt.enter_preview_mode(&mut Lit)),
        String::new,
    );
    let state = (rt.window_mode(), rt.page_number(), rt.record_number());
    t.check("WindowMode 2, page 1", state == (2, Some(1), 1), || {
        format!("{state:?}")
    });
    run(&mut rt, last);
    let state = (rt.page_number(), rt.record_number(), rt.last_error());
    t.check("P04", state == (Some(4), 1, 0), || format!("{state:?}"));
    run(&mut rt, first);
    t.check("first page", rt.page_number() == Some(1), || {
        format!("{:?}", rt.page_number())
    });
    t.check(
        "browse again",
        ok(rt.enter_browse_mode(&mut Lit)),
        String::new,
    );
    let state = (rt.window_mode(), rt.page_number());
    t.check("leaves preview", state == (0, None), || {
        format!("{state:?}")
    });
    run(&mut rt, last);
    t.check("browse Last = record 50", rt.record_number() == 50, || {
        rt.record_number().to_string()
    });

    t.report("PRN-01");
}

/// `g` of record `r`: records were created in annex order, so record
/// id n holds annex row n.
fn record_g(r: u64) -> u32 {
    let annex: Vec<u32> = (1..=33).chain(52..=68).collect();
    annex[usize::try_from(r).unwrap_or(0) - 1] / 10
}
