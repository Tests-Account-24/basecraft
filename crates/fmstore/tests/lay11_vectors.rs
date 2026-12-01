//! LAY-11 v1.1 vectors (E01–E10) through [`fmstore::labels`], on a new
//! file built through the API, then read back with the layout readers.
//! E05 (the envelope wizard has no format screen) is the API's shape:
//! [`create_envelope_layout`] takes no format. The object's bounds are
//! read back from the object block (layout key `07`, §2.4), the print
//! setup from the property block (`02` fields 8, 10, 11, 12). Run `lay11_summary` with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmstore::header::Header;
use fmstore::labels::{
    Direction, LabelFormat, Margins, StoredPrint, WizardLayout, create_envelope_layout,
    create_label_layout, label_plan, merge_text, read_print_setup,
};
use fmstore::layouts::{Bounds, OBJ_TEXT, PART_BODY, PART_HEADER, read_layouts, read_objects};
use fmstore::tables::Author;
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const D1: u32 = 1_065_089;
const CONTENT: &str = "<<t>>\n<<n>>";

fn b(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

fn built() -> (Vec<u8>, WizardLayout, WizardLayout) {
    let st = Layout::default();
    let mut f = build_items(Header::new(0x1000), &[], st).unwrap_or_else(|e| panic!("{e:?}"));
    let et = create_label_layout(
        &mut f,
        "ET",
        D1,
        &LabelFormat::default(),
        CONTENT,
        true,
        None,
        WHO,
        st,
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    let env = create_envelope_layout(&mut f, "ENV", D1, CONTENT, true, None, WHO, st)
        .unwrap_or_else(|e| panic!("{e:?}"));
    (f, et, env)
}

/// (parts as (type, top, height), the one object's (kind, bounds, text),
/// the layout width), read back from the file.
type Read = (
    Vec<(u64, f64, f64)>,
    Vec<(u64, Bounds, String)>,
    Option<f64>,
);

fn read(f: &[u8], id: u32) -> Read {
    let l = read_layouts(f).unwrap_or_else(|e| panic!("{e:?}"));
    let l = &l[&id];
    let parts = l
        .parts
        .iter()
        .flatten()
        .map(|p| {
            (
                p.kind().unwrap_or(99),
                p.top().unwrap_or(-1.0),
                p.height().unwrap_or(-1.0),
            )
        })
        .collect();
    let objs = read_objects(f, id).unwrap_or_else(|e| panic!("{e:?}"));
    let objs = objs
        .objects
        .iter()
        .map(|o| {
            (
                o.kind,
                o.bounds.unwrap_or(b(0.0, 0.0, 0.0, 0.0)),
                o.text.clone().unwrap_or_default(),
            )
        })
        .collect();
    (parts, objs, l.width())
}

#[test]
fn lay11_summary() {
    let mut t = Tally::default();
    let (f, et, env) = built();
    let text = "<<t>>\r<<n>>".to_string();

    let j = LabelFormat::default();
    t.check(
        "E01",
        j == LabelFormat::J8159
            && j.reference == Some("J8159")
            && j.per_row == 3
            && j.width == 6.703
            && j.height == 2.540
            && j.margins
                == Some(Margins {
                    top: 0.42,
                    bottom: 0.42,
                    left: 0.42,
                    right: 0.42,
                }),
        || format!("{j:?}"),
    );
    t.skip("E01 count: 31 formats; only J8159 is recorded, the others are not invented");

    let (parts, objs, width) = read(&f, et.id);
    t.check(
        "E02",
        et.bounds == b(27.0, 6.0, 123.0, 181.0)
            && et.font_size == 16.0
            && objs == vec![(OBJ_TEXT, b(27.0, 6.0, 123.0, 181.0), text.clone())],
        || format!("{et:?} {objs:?}"),
    );
    let c = et.print.columns;
    t.check(
        "E03",
        c.map(|c| (c.count, c.width, c.direction)) == Some((3, 190.0, Direction::Vertical))
            && et.print.fixed_margins
                == Some(Margins {
                    top: 12.0,
                    bottom: 12.0,
                    left: 18.0,
                    right: 18.0,
                })
            && width == Some(559.0),
        || format!("{:?} width {width:?}", et.print),
    );
    t.check(
        "E04",
        parts == vec![(PART_HEADER, 0.0, 27.0), (PART_BODY, 27.0, 96.0)],
        || format!("{parts:?}"),
    );
    let stored = |id| read_print_setup(&f, id).unwrap_or_else(|e| panic!("{e:?}"));
    let s = stored(et.id);
    t.check(
        "E08",
        s == Some(StoredPrint {
            layout_width: 559.0,
            column_width: 189.0,
            columns: 3,
            margins: Margins {
                top: 12.0,
                left: 18.0,
                bottom: 12.0,
                right: 18.0,
            },
        }) && s == Some(et.stored),
        || format!("{s:?}"),
    );
    let s = stored(env.id);
    t.check(
        "E09",
        s == Some(StoredPrint {
            layout_width: 571.0,
            column_width: 0.0,
            columns: 2,
            margins: Margins::all(12.0),
        }) && s == Some(env.stored),
        || format!("{s:?}"),
    );

    let (eparts, eobjs, ewidth) = read(&f, env.id);
    // E05: no format argument; the content alone makes the layout.
    t.check("E05", eparts.len() == 2 && eobjs.len() == 1, || {
        format!("{eparts:?} {eobjs:?}")
    });
    t.check(
        "E10",
        parts == vec![(PART_HEADER, 0.0, 27.0), (PART_BODY, 27.0, 96.0)]
            && eparts == vec![(PART_HEADER, 0.0, 160.0), (PART_BODY, 160.0, 240.0)],
        || format!("{parts:?} {eparts:?}"),
    );
    t.check(
        "E06",
        eobjs == vec![(OBJ_TEXT, b(284.0, 285.0, 400.0, 583.0), text.clone())]
            && env.font_size == 16.0
            && eparts.iter().map(|p| p.0).collect::<Vec<_>>() == [PART_HEADER, PART_BODY],
        || format!("{eobjs:?} {eparts:?}"),
    );
    t.check(
        "E07",
        env.print.columns.is_none() && env.print.fixed_margins.is_none() && ewidth == Some(571.0),
        || format!("{:?} {ewidth:?}", env.print),
    );

    // Derived (🔸): a custom format without fixed margins.
    let p = label_plan(&LabelFormat::custom(2, 10.0, 5.0, None));
    t.check(
        "custom",
        p.parts[1].height() == Some(189.0)
            && p.bounds == b(27.0, 6.0, 216.0, 274.0)
            && p.print.fixed_margins.is_none()
            && p.print.columns.map(|c| (c.count, c.width)) == Some((2, 283.0))
            && p.stored.column_width == 282.0
            && p.stored.layout_width == 571.0,
        || format!("{p:?}"),
    );
    t.check(
        "returns",
        merge_text("a\r\nb\nc\rd") == "a\rb\rc\rd",
        || merge_text("a\r\nb\nc\rd"),
    );
    t.report("LAY-11");
}
