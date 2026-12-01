//! LAY-02 v1.4 §2.9 through the design hook, names read from the file
//! (no runtime map): `objectType`, `enclosingObject`, `containedObjects`,
//! `isFrontTabPanel` / `isFrontPanel` and `LayoutObjectNames` on the
//! §2.8 layout with a field `ft` on the tab « Un ». `lay02v14_attributes`
//! prints the summary (`--nocapture`).
#![allow(clippy::panic)]

use cal01::Value;
use fmformula::compile;
use fmformula::script_calc::{ScriptCalc, file_names};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, DISPLAY_EDIT, NewKind, OBJ_RECTANGLE, Place, add_button_bar, add_object, add_popover,
    add_slide_control, add_tab_control, add_web_viewer, create_layout, field_record,
    set_default_tab, set_object_name, shape_record, text_calc,
};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{self, FieldRef, GoTo, go_to_record};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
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

fn b(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

/// The §2.9 layout, « Deux » the default tab when `deux`; each
/// `(expression, expected)` evaluated in browse mode.
fn run(deux: bool, cases: &[(String, &str)]) -> Vec<String> {
    let l = Layout::default();
    let loc = fmlocale::fr_fr();
    let mut f = ok(build_items(Header::new(0x1000), &[], l));
    let c = ok(create_table(&mut f, "C", WHO, l));
    let t = FieldRef {
        occurrence: c.occurrence,
        field: ok(create_field(
            &mut f,
            c.id,
            "t",
            &NewField::standard(DataType::Text),
            WHO,
            l,
        ))
        .0,
    };
    let lc = ok(create_layout(
        &mut f,
        "LC",
        c.occurrence,
        NewKind::Form,
        true,
        None,
        WHO,
        l,
    ));
    let at = Place::Auto;
    let r = shape_record(b(20.0, 10.0, 40.0, 60.0), OBJ_RECTANGLE);
    ok(add_object(&mut f, lc, r, at, WHO, l));
    let tabs = [("Un", 54), ("Deux", 71)];
    let tb = b(190.0, 291.0, 360.0, 581.0);
    let (tc, panels) = ok(add_tab_control(&mut f, lc, tb, &tabs, at, WHO, l));
    let sb = b(400.0, 20.0, 570.0, 310.0);
    let (sc, slides) = ok(add_slide_control(&mut f, lc, sb, 3, at, WHO, l));
    let pb = (b(600.0, 20.0, 620.0, 120.0), b(630.0, 20.0, 730.0, 220.0));
    let (pbtn, pop) = ok(add_popover(&mut f, lc, pb, None, at, WHO, l));
    let step = go_to_record(GoTo::First);
    let steps = [step.clone(), step.clone(), step];
    let bb = b(750.0, 20.0, 772.0, 319.0);
    let (bar, segs) = ok(add_button_bar(&mut f, lc, bb, &steps, at, WHO, l));
    let addr = ok(text_calc("data:text/html,hi"));
    let wb = b(100.0, 700.0, 400.0, 1000.0);
    let wv = ok(add_web_viewer(&mut f, lc, wb, addr, at, WHO, l));
    let fr = field_record(b(89.0, 4.5, 111.0, 204.5), t, DISPLAY_EDIT, None);
    let ft = ok(add_object(
        &mut f,
        lc,
        fr,
        Place::Container(panels[0]),
        WHO,
        l,
    ));
    for (o, n) in [
        (panels[0], "n0"),
        (panels[1], "n1"),
        // Typed with the slide control selected: its first panel.
        (sc, "sc"),
        (slides[1], "n3"),
        (slides[2], "n4"),
        (pbtn, "n5"),
        (pop, "n6"),
        (bar, "n7"),
        (segs[0], "n8"),
        (segs[1], "n9"),
        (segs[2], "n10"),
        (wv, "n11"),
        (ft, "ft"),
    ] {
        ok(set_object_name(&mut f, lc, o, Some(n), WHO, l));
    }
    if deux {
        ok(set_default_tab(&mut f, lc, tc, panels[1], WHO, l));
    }
    let mut names = ok(file_names(&f));
    names.context = c.occurrence;
    let mut rt = ok(Runtime::new(f, l, c.id));
    ok(rt.enter_layout(lc));
    let mut calc = ScriptCalc::new(loc, "lay");
    cases
        .iter()
        .map(|(src, _)| {
            let cc = compile(src, loc, &names).unwrap_or_else(|e| panic!("{src}: {e}"));
            let cc = scripts::Calc {
                source: cc.source,
                exec: cc.exec,
            };
            calc.eval(&cc, &mut rt)
                .unwrap_or_else(|e| Value::Text(format!("ERR {e}")))
                .to_text(loc)
        })
        .collect()
}

fn attr(o: &str, a: &str) -> String {
    format!("GetLayoutObjectAttribute ( \"{o}\" ; \"{a}\" )")
}

#[test]
fn lay02v14_attributes() {
    let mut cases: Vec<(String, &str, bool)> = vec![];
    for (o, want) in [
        ("n0", "tab panel"),
        ("n1", "tab panel"),
        ("sc", "slide panel"),
        ("n5", "popover button"),
        ("n6", "popover"),
        ("n7", "button bar"),
        ("n8", "button"),
        ("n11", "web viewer"),
        ("ft", "field"),
    ] {
        cases.push((attr(o, "objectType"), want, true));
    }
    for (o, enc, con) in [
        ("n0", "", "ft"),
        ("n1", "", ""),
        ("ft", "n0", ""),
        ("n5", "", "n6\r<\r>"),
        ("n6", "n5", ""),
        ("n7", "", "n8\rn9\rn10"),
        ("n8", "n7", ""),
    ] {
        cases.push((attr(o, "enclosingObject"), enc, true));
        cases.push((attr(o, "containedObjects"), con, true));
    }
    let lon = "n0|<|ft|>|n1|<|>|sc|<|>|n3|<|>|n4|<|>|n5|<|n6|<|>|>|n7|<|n8|n9|n10|>|n11";
    let lon = lon.replace('|', "\r");
    cases.push((
        "LayoutObjectNames ( Get ( FileName ) ; \"LC\" )".into(),
        &lon,
        true,
    ));
    // The default front tab: « Un » (deux = false), then « Deux ».
    for deux in [false, true] {
        let (un, de) = if deux { ("0", "1") } else { ("1", "0") };
        for a in ["isFrontTabPanel", "isFrontPanel"] {
            cases.push((attr("n0", a), un, deux));
            cases.push((attr("n1", a), de, deux));
        }
    }
    for a in ["isFrontPanel", "isFrontTabPanel"] {
        for (o, want) in [("sc", "1"), ("n3", "0"), ("n4", "0")] {
            cases.push((attr(o, a), want, true));
        }
    }
    let mut fails = vec![];
    let mut pass = 0;
    for deux in [false, true] {
        let mine: Vec<(String, &str)> = cases
            .iter()
            .filter(|c| c.2 == deux)
            .map(|c| (c.0.clone(), c.1))
            .collect();
        for ((src, want), got) in mine.iter().zip(run(deux, &mine)) {
            if got == *want {
                pass += 1;
            } else {
                fails.push(format!("deux={deux} {src}: {got:?}, want {want:?}"));
            }
        }
    }
    println!(
        "LAY-02 v1.4 §2.9 attributes: {pass} passed, {} failed, 1 skipped (objectType of the controls 🔸)",
        fails.len()
    );
    assert!(fails.is_empty(), "{fails:#?}");
}
