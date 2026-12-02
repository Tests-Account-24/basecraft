//! NET-05 v1.0 vectors: a file `w5` with a web viewer `n11` and the
//! scripts `G` (*Définir Web Viewer* GoToURL `$$U`, then `$$E = Get (
//! LastError )`), `B` (GoBack) and `JS` (`$$J = $$J & param & ";"`), run
//! by [`fmstore::runtime`]. `content` needs a browser engine: only the
//! body the host is given is checked. Run with `--nocapture` for the
//! summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::fmpurl::NO_SCRIPT;
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, NewKind, Place, add_web_viewer, create_layout, read_objects, set_object_name, text_calc,
};
use fmstore::occurrences::read_occurrences;
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{self, ScriptDef, create_script, read_scripts, set_variable};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;
use fmstore::webviewer::{
    ABOUT_BLANK, Action, Bridge, Options, WebOption, action_of, encode_url, perform_script,
    set_web_options, set_web_viewer,
};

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

fn c(src: &str) -> scripts::Calc {
    scripts::Calc {
        source: src.as_bytes().to_vec(),
        exec: src.as_bytes().to_vec(),
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        v => v.to_text(fmlocale::fr_fr()),
    }
}

/// `"x"`: the text x; `LE`: `Get ( LastError )`; `J`: `$$J & param &
/// ";"`; a `$` name: that variable.
struct Eval;

impl Calc for Eval {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let src = String::from_utf8_lossy(&f.source).into_owned();
        Ok(Value::Text(match src.as_str() {
            "LE" => rt.last_error().to_string(),
            "J" => format!(
                "{}{};",
                text(&rt.variable("$$J", 1)),
                text(&rt.script_parameter())
            ),
            s if s.starts_with('"') => s.trim_matches('"').to_string(),
            v => text(&rt.variable(v, 1)),
        }))
    }
    fn text(&self, v: &Value) -> String {
        text(v)
    }
    fn truth(&self, v: &Value) -> bool {
        let s = text(v);
        !s.is_empty() && s != "0"
    }
}

struct W5 {
    rt: Runtime,
    layout: u32,
    wv: u32,
    g: u32,
    b: u32,
}

fn w5() -> W5 {
    let lay = Layout::default;
    let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
    ok(create_table(&mut f, "fnd", WHO, lay()));
    let occ = ok(read_occurrences(&f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"));
    let layout = ok(create_layout(
        &mut f,
        "fnd",
        occ,
        NewKind::Form,
        true,
        None,
        WHO,
        lay(),
    ));
    let wb = Bounds {
        top: 100.0,
        left: 100.0,
        bottom: 400.0,
        right: 500.0,
    };
    let addr = ok(text_calc("data:text/html,hi"));
    let wv = ok(add_web_viewer(
        &mut f,
        layout,
        wb,
        addr,
        Place::Auto,
        WHO,
        lay(),
    ));
    ok(set_object_name(&mut f, layout, wv, Some("n11"), WHO, lay()));
    let mut script = |name: &str, steps| {
        let def = ScriptDef {
            name: name.into(),
            in_menu: true,
            full_access: false,
            steps,
        };
        ok(create_script(&mut f, &def, None, WHO, lay()))
    };
    let g = script(
        "G",
        vec![
            set_web_viewer(c("\"n11\""), Action::GoToUrl, Some(c("$$U"))),
            set_variable("$$E", c("LE"), c("\"1\"")),
        ],
    );
    let b = script(
        "B",
        vec![set_web_viewer(c("\"n11\""), Action::GoBack, None)],
    );
    script("JS", vec![set_variable("$$J", c("J"), c("\"1\""))]);
    let mut rt = ok(Runtime::new(f, lay(), T));
    rt.path = "w5.fmp12".into();
    ok(rt.enter_layout(layout));
    W5 {
        rt,
        layout,
        wv,
        g,
        b,
    }
}

impl W5 {
    fn var(&self, n: &str) -> String {
        text(&self.rt.variable(n, 1))
    }
    /// `$$U` set, `$$J` cleared, `G` run.
    fn go(&mut self, url: &str) {
        self.rt.set_variable("$$U", 1, Value::Text(url.into()));
        self.rt.set_variable("$$J", 1, Value::Text(String::new()));
        ok(self.rt.run(self.g, Value::empty(), &mut Eval));
    }
    fn source(&self) -> String {
        self.rt
            .web_viewer_source(self.layout, self.wv)
            .unwrap_or_default()
    }
    /// The body the host serves for the current page.
    fn body(&self) -> Vec<u8> {
        self.rt
            .web_viewers
            .get(&(self.layout, self.wv))
            .and_then(|v| v.current.as_ref()?.data.clone())
            .unwrap_or_default()
    }
    fn js(&mut self, script: &str, param: &str, option: Option<&str>) -> Bridge {
        let (l, o) = (self.layout, self.wv);
        ok(perform_script(
            &mut self.rt,
            l,
            o,
            script,
            param,
            option,
            &mut Eval,
        ))
    }
    fn set_js(&mut self, on: bool) {
        let mut o = self.options();
        o.set(WebOption::JsScripts, on);
        ok(set_web_options(
            &mut self.rt.file,
            self.layout,
            self.wv,
            o,
            WHO,
            Layout::default(),
        ));
    }
    fn options(&self) -> Options {
        ok(read_objects(&self.rt.file, self.layout))
            .get(self.wv)
            .and_then(Options::of)
            .unwrap_or_else(|| panic!("not a web viewer"))
    }
}

/// `http://localfm.assets/w5/<32 hex>/LocalThumbs/<2>/<2>/<8>/<8>/<8>/<4>/data.<ext>`.
fn asset(s: &str, ext: &str) -> bool {
    let Some(rest) = s.strip_prefix("http://localfm.assets/w5/") else {
        return false;
    };
    let p: Vec<&str> = rest.split('/').collect();
    let hex = |x: &str, n: usize| x.len() == n && x.bytes().all(|b| b.is_ascii_hexdigit());
    p.len() == 9
        && hex(p[0], 32)
        && p[1] == "LocalThumbs"
        && [(2, 2), (3, 2), (4, 8), (5, 8), (6, 8), (7, 4)]
            .iter()
            .all(|&(i, n)| hex(p[i], n))
        && p[8] == format!("data.{ext}")
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&x| char::from(x)).collect()
}

const FILE: &str = "file:///C:/folder/page.html";
const W7: &str = "data:text/html,<script>FileMaker.PerformScript('JS','p1')</script>";

fn vectors(t: &mut Tally) {
    let mut w = w5();
    t.check("O1 default 0x800D", w.options() == Options(0x800D), || {
        format!("{:?}", w.options())
    });
    t.check(
        "§2.2 initial source: the constant address",
        asset(&w.source(), "htm"),
        || w.source(),
    );

    w.go("data:text/html,<p>a b</p>");
    let w1 = w.source();
    t.check(
        "W1 data:text/html → localfm.assets …/data.htm",
        asset(&w1, "htm") && w.body() == b"<p>a b</p>" && w.var("$$E") == "0",
        || format!("{w1} {:?} E={}", latin1(&w.body()), w.var("$$E")),
    );
    w.go("data:text/html,<p>a b</p>");
    t.check("§2.2 same content, same path", w.source() == w1, || {
        w.source()
    });

    w.go(FILE);
    t.check(
        "W2 file: loaded directly",
        w.source() == FILE && w.var("$$E") == "0",
        || w.source(),
    );

    ok(w.rt.run(w.b, Value::empty(), &mut Eval));
    t.check(
        "W3 GoBack → W1's page",
        w.source() == w1 && w.body() == b"<p>a b</p>" && w.rt.last_error() == 0,
        || w.source(),
    );

    w.go("data:text/plain,plain text");
    t.check(
        "W4 data:text/plain → …/data.txt",
        asset(&w.source(), "txt") && w.body() == b"plain text",
        || w.source(),
    );

    w.go("data:text/html,<p>100%25 é</p>");
    t.check(
        "W5 %25 literal, é as UTF-8 (Latin-1 shows Ã©)",
        asset(&w.source(), "htm") && latin1(&w.body()) == "<p>100%25 Ã©</p>",
        || latin1(&w.body()),
    );
    let w5src = w.source();

    w.go("data:text/html,<script>document.write(typeof FileMaker)</script>");
    t.check(
        "W6 page source (FileMaker object: host)",
        asset(&w.source(), "htm") && w.source() != w5src,
        || w.source(),
    );

    w.go(W7);
    let w7 = w.source();
    let r = w.js("JS", "p1", None);
    t.check(
        "W7 JS option off: nothing, no alert",
        asset(&w7, "htm") && r == Bridge::Ignored && w.var("$$J").is_empty(),
        || format!("{r:?} J={}", w.var("$$J")),
    );

    let before = w.source();
    w.go("nope:zzz");
    t.check(
        "W8 unknown scheme ignored, LastError 0",
        w.source() == before && w.var("$$E") == "0",
        || format!("{} E={}", w.source(), w.var("$$E")),
    );

    w.go("");
    t.check(
        "W9 empty → about:blank",
        w.source() == ABOUT_BLANK && w.body().is_empty(),
        || w.source(),
    );

    w.set_js(true);
    t.check(
        "O1 JS option alone → 0x804D",
        w.options() == Options(0x804D),
        || format!("{:?}", w.options()),
    );
    w.go(W7);
    let r = w.js("JS", "p1", None);
    t.check(
        "W10 JS option on: same path as W7, $$J = p1;",
        w.source() == w7 && r == Bridge::Ran && w.var("$$J") == "p1;",
        || format!("{} {r:?} J={}", w.source(), w.var("$$J")),
    );

    w.go("data:text/html,<script>FileMaker.PerformScriptWithOption('JS','p2','0')</script>");
    let r = w.js("JS", "p2", Some("0"));
    t.check(
        "W11 PerformScriptWithOption → p2;",
        asset(&w.source(), "htm") && r == Bridge::Ran && w.var("$$J") == "p2;",
        || format!("{r:?} J={}", w.var("$$J")),
    );

    w.go("data:text/html,<script>FileMaker.PerformScript('Nope','p3')</script>");
    let r = w.js("Nope", "p3", None);
    t.check(
        "W12 unknown script: alert « Ce script n'existe pas… »",
        r == Bridge::Alert(NO_SCRIPT) && w.var("$$J").is_empty(),
        || format!("{r:?}"),
    );

    w.go("data:text/html,<meta charset=utf-8><p>é</p>");
    t.check(
        "W13 body as UTF-8 (meta charset shows é)",
        asset(&w.source(), "htm")
            && String::from_utf8(w.body()).is_ok_and(|s| s == "<meta charset=utf-8><p>é</p>"),
        || latin1(&w.body()),
    );
    t.check("W1–W13 $$E = 0", w.var("$$E") == "0", || w.var("$$E"));

    // O1: each option over and back from the defaults.
    let bits = [
        (WebOption::Interaction, false, 0x800C),
        (WebOption::FindMode, true, 0x800F),
        (WebOption::ProgressBar, false, 0x8009),
        (WebOption::StatusMessages, false, 0x8005),
        (WebOption::EncodeUrl, false, 0x802D),
        (WebOption::JsScripts, true, 0x804D),
    ];
    let mut all = true;
    for (o, turned, want) in bits {
        let mut x = Options::default();
        x.set(o, turned);
        let there = x.0 == want && x.get(o) == turned;
        x.set(o, !turned);
        all &= there && x == Options::default();
    }
    t.check("O1 one bit per option, encoding inverted", all, String::new);

    // Stored: another bit and 11.1 / 11.2 are kept.
    ok(set_web_options(
        &mut w.rt.file,
        w.layout,
        w.wv,
        Options(0x0141),
        WHO,
        Layout::default(),
    ));
    t.check(
        "O1 setter keeps other bits, 0x8000 always",
        w.options() == Options(0x8141),
        || format!("{:?}", w.options()),
    );
}

fn steps(t: &mut Tally) {
    for (name, want) in [
        ("Reset", Action::Reset),
        ("Reload", Action::Reload),
        ("GoForward", Action::GoForward),
        ("GoBack", Action::GoBack),
        ("GoToURL", Action::GoToUrl),
        ("Back", Action::Reset),
        ("Forward", Action::Reset),
        ("OpenURL", Action::Reset),
    ] {
        t.check(
            &format!("§2.3 action {name}"),
            Action::from_name(name) == want && Action::from_code(want.code()) == want,
            String::new,
        );
    }
    let s = set_web_viewer(c("\"n11\""), Action::GoToUrl, Some(c("\"x\"")));
    t.check(
        "§2.3 step 146 stored",
        s.code == 146 && action_of(&s) == Action::GoToUrl && s.parts.len() == 2,
        || format!("{s:?}"),
    );

    let mut w = w5();
    let names: Vec<String> = ok(read_scripts(&w.rt.file))
        .into_values()
        .map(|s| s.name)
        .collect();
    t.check("fixture scripts", names.len() == 3, || names.join(","));
    let (l, o) = (w.layout, w.wv);
    w.go("data:text/html,1");
    let one = w.source();
    w.go("data:text/html,2");
    let two = w.source();
    w.rt.web_viewer_action(l, o, Action::GoBack, "");
    let back = w.source();
    w.rt.web_viewer_action(l, o, Action::GoForward, "");
    let fwd = w.source();
    let loads = w.rt.web_viewers[&(l, o)].loads;
    w.rt.web_viewer_action(l, o, Action::Reload, "");
    let reload = w.rt.web_viewers[&(l, o)].loads == loads + 1 && w.source() == two;
    w.rt.web_viewer_action(l, o, Action::Reset, "data:text/html,hi");
    t.check(
        "§2.3 GoBack, GoForward, Reload, Reset",
        back == one && fwd == two && reload && asset(&w.source(), "htm") && w.source() != two,
        || format!("{back} {fwd} {reload}"),
    );
    t.check(
        "§2.2 « Encoder l'URL » off: address as is 🔸",
        encode_url("a%25 é", false) == "a%25 é" && encode_url("a%25 é", true) == "a%2525%20%C3%A9",
        String::new,
    );
}

#[test]
fn net05_vectors() {
    let mut t = Tally::default();
    vectors(&mut t);
    steps(&mut t);
    t.skip(
        "W1–W13 `content`: the DOM after scripts needs the host's engine (Runtime::web_content)",
    );
    t.skip("W6 `typeof FileMaker`: the host defines the object in every page");
    t.report("NET-05");
}
