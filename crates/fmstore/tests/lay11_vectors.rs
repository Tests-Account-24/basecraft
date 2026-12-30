//! LAY-11 v1.3 vectors (E01–E15) through [`fmstore::labels`], on a new
//! file built through the API, then read back with the layout readers.
//! E05 (the envelope wizard has no format screen) is the API's shape:
//! [`create_envelope_layout`] takes no format. The object's bounds are
//! read back from the object block (layout key `07`, §2.4), the print
//! setup from the property block (`02` fields 8, 10, 11, 12) and the
//! check boxes from `F1` (§2.4.1). Run with `--nocapture` for the
//! summary.
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmstore::header::Header;
use fmstore::labels::{
    Direction, LabelFormat, Margins, PrintFlags, StoredPrint, WizardLayout, create_envelope_layout,
    create_label_layout, label_plan, merge_text, read_print_flags, read_print_setup,
    set_print_flags, set_print_setup,
};
use fmstore::layouts::{
    Block, Bounds, NewKind, OBJ_TEXT, PART_BODY, PART_HEADER, Prop, Views, create_layout,
    read_layout_header, read_layouts, read_objects, set_layout_views,
};
use fmstore::runtime::quickfind::{quick_find_enabled, set_quick_find};
use fmstore::tables::Author;
use fmstore::themes::{PROP_VERTICAL_ALIGN, object_style};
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
            && width == Some(559.0)
            && flags(&f, et.id)
                == PrintFlags {
                    columns: true,
                    vertical: true,
                    fixed_margins: true,
                    duplex: false,
                },
        || format!("{:?} width {width:?} {:?}", et.print, flags(&f, et.id)),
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
        env.print.columns.is_none()
            && env.print.fixed_margins.is_none()
            && ewidth == Some(571.0)
            && flags(&f, env.id) == PrintFlags::default(),
        || format!("{:?} {ewidth:?}", env.print),
    );

    // Without fixed margins; the heights by LAY-D12 R20 (T15, T18).
    let p = label_plan(&LabelFormat::custom(2, 10.0, 5.0, None));
    t.check(
        "custom",
        p.parts[1].height() == Some(142.0)
            && p.bounds == b(130.0, 6.0, 272.0, 274.0)
            && p.print.fixed_margins.is_none()
            && p.print.columns.map(|c| (c.count, c.width)) == Some((2, 283.0))
            && p.stored.column_width == 283.0
            && p.stored.layout_width == 571.0,
        || format!("{p:?}"),
    );
    // v1.4 E16–E18.
    let heights = [2.54, 2.5, 0.42].map(|h| {
        let p = label_plan(&LabelFormat::custom(3, 6.985, h, None));
        let spans = p.parts.iter().map(|p| (p.top(), p.height()));
        spans.collect::<Vec<_>>()
    });
    let span = |top, height| (Some(top), Some(height));
    t.check(
        "heights",
        heights
            == [
                vec![span(0.0, 60.0), span(60.0, 72.0)],
                vec![span(0.0, 59.0), span(59.0, 71.0)],
                vec![span(0.0, 12.0)],
            ],
        || format!("{heights:?}"),
    );
    let wizard = |per_row, width, cm: Option<f64>| {
        let f = LabelFormat::custom(per_row, width, 2.54, cm.map(Margins::all));
        label_plan(&f).stored
    };
    let widths = [6.703, 7.0, 5.0, 2.54].map(|w| {
        let s = wizard(3, w, None);
        (s.column_width, s.layout_width)
    });
    t.check(
        "E16",
        widths == [190.0, 198.0, 141.0, 72.0].map(|w| (w, 571.0)),
        || format!("{widths:?}"),
    );
    let widths = [wizard(2, 6.703, None), wizard(1, 10.0, None)].map(|s| s.column_width);
    t.check("E17", widths == [190.0, 283.0], || format!("{widths:?}"));
    for (cm, top, side, width) in [(1.0, 28.35, 28.0, 539.0), (0.42, 11.91, 12.0, 571.0)] {
        let s = wizard(3, 6.703, Some(cm));
        let m = s.margins;
        t.check(
            "E18",
            (m.top - top).abs() < 0.01
                && m.bottom == m.top
                && (m.left, m.right) == (side, side)
                && (s.layout_width, s.column_width) == (width, 190.0),
            || format!("{s:?}"),
        );
    }
    // §2.2: `TextObj flags="10"`: placeholders, wrapped in the object.
    let objects = read_objects(&f, et.id).unwrap_or_else(|e| panic!("{e:?}"));
    let kept = fmstore::layouts::text_flags(&objects.objects[0]);
    t.check("E02 flags", kept == Some(10), || format!("{kept:?}"));
    // The address is centred down its label; the envelope's is as before.
    let centred = |id| {
        let objects = read_objects(&f, id).unwrap_or_else(|e| panic!("{e:?}"));
        let style = object_style(&objects.objects[0]);
        style.and_then(|s| s.local.get(&PROP_VERTICAL_ALIGN).cloned())
    };
    t.check(
        "centred",
        centred(et.id) == Some(Prop::Int(1)) && centred(env.id).is_none(),
        || format!("{:?}", centred(et.id)),
    );
    t.check(
        "returns",
        merge_text("a\r\nb\nc\rd") == "a\rb\rc\rd",
        || merge_text("a\r\nb\nc\rd"),
    );
    t.report("LAY-11");
}

fn flags(f: &[u8], id: u32) -> PrintFlags {
    read_print_flags(f, id)
        .unwrap_or_else(|e| panic!("{e:?}"))
        .unwrap_or_else(|| panic!("no layout {id}"))
}

/// v1.2 E11–E14 on a plain form layout whose `F1` is the analyst's
/// `00 00 00 0F 10 F3 08 01` (set through LAY-07's Form view first; bytes
/// 1–6 and 8 of a BaseCraft layout are its own), then each setting on in
/// turn. Quick Find (FND-07) and the views keep their bits throughout.
#[test]
fn lay11_v12_f1() {
    let st = Layout::default();
    let mut t = Tally::default();
    let mut f = build_items(Header::new(0x1000), &[], st).unwrap_or_else(|e| panic!("{e:?}"));
    let id = create_layout(&mut f, "fnd", D1, NewKind::Form, true, None, WHO, st)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let form = Views {
        default: 0,
        allowed: [true; 3],
    };
    set_layout_views(&mut f, id, form, WHO, st).unwrap_or_else(|e| panic!("{e:?}"));
    let f1 = |f: &[u8]| {
        let l = read_layouts(f).unwrap_or_else(|e| panic!("{e:?}"));
        let s = read_layout_header(f).unwrap_or_else(|e| panic!("{e:?}"));
        let v = l[&id].f1;
        assert_eq!(s.summaries[&id].f1, v, "summary copy");
        v.to_be_bytes()
    };
    let b0 = f1(&f);
    t.check(
        "default",
        flags(&f, id) == PrintFlags::default() && b0[6] == 0x08,
        || format!("{b0:02X?}"),
    );
    let base = (b0[6], b0[7]);

    // E11: columns on, A4, 2 columns, the dialog's 12 pt margins.
    let mut p = PrintFlags {
        columns: true,
        ..PrintFlags::default()
    };
    set_print_setup(&mut f, id, p, 2, Margins::all(12.0), WHO, st)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let b = f1(&f);
    let props = read_layouts(&f).unwrap_or_else(|e| panic!("{e:?}"))[&id]
        .props
        .clone()
        .unwrap_or_default();
    let blk = Block::decode(&props).unwrap_or_else(|| panic!("props"));
    let m = blk.block(12).unwrap_or_else(|| panic!("field 12"));
    t.check(
        "E11",
        (b[6], b[7]) == (base.0 | 0x04, base.1)
            && blk.float(10) == Some(285.5)
            && blk.int(11) == Some(2)
            && (1..=4).all(|n| m.float(n) == Some(12.0)),
        || format!("{b:02X?} {blk:?}"),
    );
    // E12–E14, one bit each.
    for (name, b6, b7) in [
        ("E12", 0x01, 0),
        ("E13", 0x01, 0x40),
        ("E14", 0x01, 0x40 | 0x80),
    ] {
        match name {
            "E12" => p.vertical = true,
            "E13" => p.fixed_margins = true,
            _ => p.duplex = true,
        }
        set_print_flags(&mut f, id, p, WHO, st).unwrap_or_else(|e| panic!("{e:?}"));
        let b = f1(&f);
        t.check(
            name,
            (b[6], b[7]) == (base.0 | 0x04 | b6, base.1 | b7) && flags(&f, id) == p,
            || format!("{b:02X?}"),
        );
    }
    // Independent of Quick Find and the views.
    set_quick_find(&mut f, id, false, WHO, st).unwrap_or_else(|e| panic!("{e:?}"));
    let list = Views {
        default: 1,
        allowed: [true, true, false],
    };
    set_layout_views(&mut f, id, list, WHO, st).unwrap_or_else(|e| panic!("{e:?}"));
    let b = f1(&f);
    let e = &read_layouts(&f).unwrap_or_else(|e| panic!("{e:?}"))[&id];
    t.check(
        "independent",
        flags(&f, id) == p && !quick_find_enabled(e) && e.views() == list && b[6] & 0x80 != 0,
        || format!("{b:02X?}"),
    );
    // Columns off: field 10 back to 0, the other bits kept.
    let off = PrintFlags {
        columns: false,
        ..p
    };
    set_print_setup(&mut f, id, off, 2, Margins::all(12.0), WHO, st)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let s = read_print_setup(&f, id).unwrap_or_else(|e| panic!("{e:?}"));
    t.check(
        "off",
        flags(&f, id) == off && s.is_some_and(|s| s.column_width == 0.0),
        || format!("{s:?}"),
    );
    t.report("LAY-11 v1.2");
}

/// v1.3 E15: *OK* on the wizard's `ET` keeps field 10 at 189, with no
/// change and after columns off/on in the same dialog (one *OK*, columns
/// on); `F1` and field 12 unchanged.
#[test]
fn lay11_v13_e15() {
    let st = Layout::default();
    let mut t = Tally::default();
    let (mut f, et, _) = built();
    let f1 = |f: &[u8]| read_layouts(f).unwrap_or_else(|e| panic!("{e:?}"))[&et.id].f1;
    let before = (
        f1(&f),
        read_print_setup(&f, et.id).unwrap_or_else(|e| panic!("{e:?}")),
    );
    let p = flags(&f, et.id);
    let m = et.stored.margins;
    for name in ["E15 OK", "E15 off/on"] {
        set_print_setup(&mut f, et.id, p, 3, m, WHO, st).unwrap_or_else(|e| panic!("{e:?}"));
        let after = (
            f1(&f),
            read_print_setup(&f, et.id).unwrap_or_else(|e| panic!("{e:?}")),
        );
        t.check(
            name,
            after == before && after.1.is_some_and(|s| s.column_width == 189.0),
            || format!("{before:?} -> {after:?}"),
        );
    }
    t.report("LAY-11 v1.3");
}
