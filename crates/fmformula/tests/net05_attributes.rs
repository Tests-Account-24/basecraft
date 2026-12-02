//! NET-05 through the design hook: `GetLayoutObjectAttribute ( "n11" ;
//! "source" | "content" )` of a web viewer in file `w5`. `content` comes
//! from the host's engine ([`Runtime::web_content`]), simulated here.
#![allow(clippy::panic)]

use cal01::Value;
use fmformula::compile;
use fmformula::script_calc::{ScriptCalc, file_names};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, NewKind, Place, add_web_viewer, create_layout, set_object_name, text_calc,
};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts;
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;
use fmstore::webviewer::Action;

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

#[test]
fn net05_attributes() {
    let l = Layout::default();
    let loc = fmlocale::fr_fr();
    let mut f = ok(build_items(Header::new(0x1000), &[], l));
    let c = ok(create_table(&mut f, "C", WHO, l));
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
    let wb = Bounds {
        top: 100.0,
        left: 100.0,
        bottom: 400.0,
        right: 500.0,
    };
    let addr = ok(text_calc("data:text/html,hi"));
    let wv = ok(add_web_viewer(&mut f, lc, wb, addr, Place::Auto, WHO, l));
    ok(set_object_name(&mut f, lc, wv, Some("n11"), WHO, l));
    let mut names = ok(file_names(&f));
    names.context = c.occurrence;
    let mut rt = ok(Runtime::new(f, l, c.id));
    rt.path = "w5.fmp12".into();
    ok(rt.enter_layout(lc));
    let mut calc = ScriptCalc::new(loc, "w5");
    let mut attr = |rt: &mut Runtime, a: &str| {
        let src = format!("GetLayoutObjectAttribute ( \"n11\" ; \"{a}\" )");
        let cc = ok(compile(&src, loc, &names));
        let cc = scripts::Calc {
            source: cc.source,
            exec: cc.exec,
        };
        calc.eval(&cc, rt)
            .unwrap_or_else(|e| Value::Text(format!("ERR {e}")))
            .to_text(loc)
    };
    let mut fails = vec![];
    let mut check = |id: &str, ok: bool, got: String| {
        if !ok {
            fails.push(format!("{id}: {got}"));
        }
    };
    let s = attr(&mut rt, "source");
    check(
        "initial source: the address, served locally",
        s.starts_with("http://localfm.assets/w5/") && s.ends_with("/data.htm"),
        s,
    );
    check(
        "content: empty without an engine",
        attr(&mut rt, "content").is_empty(),
        String::new(),
    );
    rt.web_viewer_action(lc, wv, Action::GoToUrl, "file:///C:/folder/page.html");
    rt.web_content = Box::new(|_, _| "<p id=\"p\">local +js</p>".into());
    let s = attr(&mut rt, "source");
    check("W2 source", s == "file:///C:/folder/page.html", s);
    let s = attr(&mut rt, "content");
    check(
        "W2 content from the host",
        s == "<p id=\"p\">local +js</p>",
        s,
    );
    let s = attr(&mut rt, "objectType");
    check("objectType", s == "web viewer", s);
    println!("NET-05 attributes: 5 checks, {} failed", fails.len());
    for f in &fails {
        println!("  FAILED: {f}");
    }
    assert!(fails.is_empty());
}
