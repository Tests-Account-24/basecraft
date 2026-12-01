//! LAY-02 v1.3 §2.8 through the design hook: CAL-21's `objectType`,
//! `enclosingObject`, `containedObjects` and absolute `bounds` on a tab
//! control (`tc`, panels `p1`, `p2`), a field `f1` placed in `p1`, and a
//! web viewer `wv`. 🔸 the type names and the nesting rule are not
//! observed (CAL-21 names only `field` and `portal`).
#![allow(clippy::panic)]

use cal01::Value;
use fmformula::compile;
use fmformula::script_calc::{ScriptCalc, file_names};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, DISPLAY_EDIT, NewKind, Place, add_object, add_tab_control, add_web_viewer,
    create_layout, field_record, text_calc,
};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{self, FieldRef};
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

#[test]
fn lay02v13_attributes() {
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
    let tabs = [("Un", 54), ("Deux", 71)];
    let at = Place::Auto;
    let (tc, panels) = ok(add_tab_control(
        &mut f,
        lc,
        b(100.0, 20.0, 270.0, 310.0),
        &tabs,
        at,
        WHO,
        l,
    ));
    let fld = field_record(b(30.0, 10.0, 52.0, 110.0), t, DISPLAY_EDIT, None);
    let f1 = ok(add_object(
        &mut f,
        lc,
        fld,
        Place::Container(panels[0]),
        WHO,
        l,
    ));
    let addr = ok(text_calc("data:text/html,hi"));
    let wv = ok(add_web_viewer(
        &mut f,
        lc,
        b(300.0, 20.0, 400.0, 220.0),
        addr,
        at,
        WHO,
        l,
    ));
    let mut names = ok(file_names(&f));
    names.context = c.occurrence;
    let mut rt = ok(Runtime::new(f, l, c.id));
    for (id, n) in [
        (tc, "tc"),
        (panels[0], "p1"),
        (panels[1], "p2"),
        (f1, "f1"),
        (wv, "wv"),
    ] {
        rt.object_names.insert((lc, id), n.into());
    }
    ok(rt.enter_layout(lc));
    let mut calc = ScriptCalc::new(loc, "lay");
    let mut eval = |src: &str| {
        let cc = compile(src, loc, &names).unwrap_or_else(|e| panic!("{src}: {e}"));
        let cc = scripts::Calc {
            source: cc.source,
            exec: cc.exec,
        };
        calc.eval(&cc, &mut rt)
            .unwrap_or_else(|e| Value::Text(format!("ERR {e}")))
            .to_text(loc)
    };
    let attr = |o: &str, a: &str| format!("GetLayoutObjectAttribute ( \"{o}\" ; \"{a}\" )");
    let mut fails = vec![];
    let mut pass = 0;
    for (o, a, want) in [
        ("tc", "objectType", "tab control"),
        ("p1", "objectType", "tab panel"),
        ("wv", "objectType", "web viewer"),
        ("f1", "objectType", "field"),
        ("f1", "enclosingObject", "p1"),
        ("p2", "enclosingObject", "tc"),
        ("tc", "enclosingObject", ""),
        // v1.4 §2.9: the content as LayoutObjectNames lists it.
        ("tc", "containedObjects", "p1\r<\rf1\r>\rp2\r<\r>"),
        ("p1", "containedObjects", "f1"),
        ("wv", "containedObjects", ""),
        // f1 at 10, 30 inside p1 (0, 0) inside tc (20, 100): window
        // origin (8, 135) added.
        ("f1", "bounds", "38 265 138 287 0"),
    ] {
        let got = eval(&attr(o, a));
        if got == want {
            pass += 1;
        } else {
            fails.push(format!("{o}.{a}: {got:?}, want {want:?}"));
        }
    }
    println!(
        "LAY-02 v1.3 §2.8 attributes: {pass} passed, {} failed",
        fails.len()
    );
    assert!(fails.is_empty(), "{fails:#?}");
}
