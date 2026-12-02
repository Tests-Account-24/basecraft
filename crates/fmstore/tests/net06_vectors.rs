//! NET-06 v1.0 vectors: `fmp://$/` URLs through [`fmstore::fmpurl`],
//! against a host holding one open file `n6` whose script `S` records,
//! as globals, a call counter `$$N`, `Get ( ScriptParameter )`, `$v`, `$w`,
//! `$$g` and `Get ( ScriptName )`, run by [`fmstore::runtime`]. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::fmpurl::{
    self, FmpUrl, NO_PRIVILEGE, NO_SCRIPT, Outcome, URL_PRIVILEGE, UrlError, UrlHost, not_found,
    open_url, parse,
};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, create_layout};
use fmstore::occurrences::read_occurrences;
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{self, ScriptDef, create_script, set_variable};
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

/// `N`: `$$N` + 1; `P`: the parameter; `SN`: the script name; a `$`
/// name: that variable.
struct Eval;

impl Calc for Eval {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let src = String::from_utf8_lossy(&f.source).into_owned();
        Ok(Value::Text(match src.as_str() {
            "N" => {
                let n: u32 = text(&rt.variable("$$N", 1)).parse().unwrap_or(0);
                (n + 1).to_string()
            }
            "P" => text(&rt.script_parameter()),
            "SN" => rt.script_name(),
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

/// The file `n6`: table `fnd`, layout `fnd`, script `S`.
fn n6() -> Runtime {
    let lay = Layout::default;
    let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
    ok(create_table(&mut f, "fnd", WHO, lay()));
    let occ = ok(read_occurrences(&f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"));
    ok(create_layout(
        &mut f,
        "fnd",
        occ,
        NewKind::Form,
        true,
        None,
        WHO,
        lay(),
    ));
    let sv = |n: &str, src: &str| set_variable(n, c(src), c("1"));
    let def = ScriptDef {
        name: "S".into(),
        in_menu: true,
        full_access: false,
        steps: vec![
            sv("$$N", "N"),
            sv("$$P", "P"),
            sv("$$V", "$v"),
            sv("$$W", "$w"),
            sv("$$G2", "$$g"),
            sv("$$S", "SN"),
        ],
    };
    ok(create_script(&mut f, &def, None, WHO, lay()));
    ok(Runtime::new(f, lay(), T))
}

/// The application with `n6` open (or not) and the privilege (or not).
struct Host {
    rt: Runtime,
    open: bool,
    granted: bool,
}

impl UrlHost for Host {
    fn is_open(&self, file: &str) -> bool {
        self.open && file == "n6"
    }
    fn script_names(&self, _file: &str) -> Vec<String> {
        fmpurl::script_names(&self.rt)
    }
    fn has_privilege(&self, _file: &str, privilege: &str) -> bool {
        self.granted && privilege == URL_PRIVILEGE
    }
    fn run_script(&mut self, _file: &str, script: &str, param: &str, locals: &[(String, String)]) {
        ok(fmpurl::run_in(
            &mut self.rt,
            script,
            param,
            locals,
            &mut Eval,
        ));
    }
}

impl Host {
    fn var(&self, n: &str) -> String {
        text(&self.rt.variable(n, 1))
    }
    /// `N=… P=… v=… w=… g=… S=…`.
    fn got(&self) -> String {
        format!(
            "N={} P={} v={} w={} g={} S={}",
            self.var("$$N"),
            self.var("$$P"),
            self.var("$$V"),
            self.var("$$W"),
            self.var("$$G2"),
            self.var("$$S")
        )
    }
}

fn host(granted: bool) -> Host {
    Host {
        rt: n6(),
        open: true,
        granted,
    }
}

fn parsing(t: &mut Tally) {
    let u = parse("fmp://$/n6?script=S&param=abc&$v=xyz&$w=12");
    t.check(
        "§2.2 syntax",
        u == Ok(FmpUrl {
            file: "n6".into(),
            script: Some("S".into()),
            param: "abc".into(),
            locals: vec![("$v".into(), "xyz".into()), ("$w".into(), "12".into())],
        }),
        || format!("{u:?}"),
    );
    let u = parse("fmp://$/n6.fmp12?script=S&param=ext");
    t.check(
        "§2.2 .fmp12 dropped",
        u.as_ref().is_ok_and(|u| u.file == "n6" && u.param == "ext"),
        || format!("{u:?}"),
    );
    let u = parse("fmp://$/n6?script=S&param=a%20b%26c+d&$v=%C3%A9t%C3%A9");
    t.check(
        "§2.2 %XX as UTF-8, + kept",
        u.as_ref()
            .is_ok_and(|u| u.param == "a b&c+d" && u.locals == [("$v".into(), "été".into())]),
        || format!("{u:?}"),
    );
    let u = parse("fmp://$/n6?script=S&param=p1&param=p2&$$g=7&$v=1");
    t.check(
        "§2.2 last param wins, $$ ignored",
        u.as_ref()
            .is_ok_and(|u| u.param == "p2" && u.locals == [("$v".into(), "1".into())]),
        || format!("{u:?}"),
    );
    let u = parse("fmp://$/n6");
    t.check(
        "§2.2 no query",
        u.as_ref()
            .is_ok_and(|u| u.file == "n6" && u.script.is_none() && u.param.is_empty()),
        || format!("{u:?}"),
    );
    let u = parse("fmp://$/n6?param=%zz%4");
    t.check(
        "bad % sequences kept",
        u.as_ref().is_ok_and(|u| u.param == "%zz%4"),
        || format!("{u:?}"),
    );
    let u = parse("fmp://server.example/n6?script=S");
    t.check(
        "§1 remote host unsupported",
        u == Err(UrlError::UnsupportedHost("server.example".into())),
        || format!("{u:?}"),
    );
    t.check(
        "§1 not fmp",
        parse("fmnet:/$/n6") == Err(UrlError::NotFmp),
        String::new,
    );
}

fn dispatch(t: &mut Tally) {
    const U1: &str = "fmp://$/n6?script=S&param=abc&$v=xyz&$w=12";
    let mut h = host(false);
    let o = open_url(U1, &mut h);
    t.check(
        "U1 no fmurlscript: alert, nothing runs",
        o == Outcome::Alert(NO_PRIVILEGE.into()) && h.var("$$N").is_empty(),
        || format!("{o:?} {}", h.got()),
    );

    let mut h = host(true);
    let o = open_url(U1, &mut h);
    t.check(
        "U1b granted: runs once",
        o == Outcome::Ran("S".into()) && h.got() == "N=1 P=abc v=xyz w=12 g= S=S",
        || format!("{o:?} {}", h.got()),
    );
    t.check(
        "U1b locals gone after the run",
        h.var("$v").is_empty() && h.rt.depth() == 0,
        || h.var("$v"),
    );

    let o = open_url(
        "fmp://$/n6?script=S&param=a%20b%26c+d&$v=%C3%A9t%C3%A9",
        &mut h,
    );
    t.check(
        "U2 decoding",
        o == Outcome::Ran("S".into()) && h.got() == "N=2 P=a b&c+d v=été w= g= S=S",
        || format!("{o:?} {}", h.got()),
    );

    let o = open_url("fmp://$/n6?script=Nope&param=x", &mut h);
    t.check(
        "U3 unknown script",
        o == Outcome::Alert(NO_SCRIPT.into()) && h.var("$$N") == "2",
        || format!("{o:?} {}", h.got()),
    );

    let o = open_url("fmp://$/n6", &mut h);
    t.check(
        "U4 no script: nothing runs",
        o == Outcome::Front && h.var("$$N") == "2",
        || format!("{o:?} {}", h.got()),
    );

    let o = open_url("fmp://$/n6.fmp12?script=S&param=ext", &mut h);
    t.check(
        "U5 with extension",
        o == Outcome::Ran("S".into()) && h.var("$$N") == "3" && h.var("$$P") == "ext",
        || format!("{o:?} {}", h.got()),
    );

    let o = open_url("fmp://$/n6?script=S&param=p1&param=p2&$$g=7&$v=1", &mut h);
    t.check(
        "U6 last param, $$g not set",
        o == Outcome::Ran("S".into())
            && h.got() == "N=4 P=p2 v=1 w= g= S=S"
            && h.var("$$g").is_empty(),
        || format!("{o:?} {} $$g={}", h.got(), h.var("$$g")),
    );

    let o = open_url("fmp://$/n6?script=s&param=lowercase", &mut h);
    t.check(
        "U7 case-insensitive: runs S",
        o == Outcome::Ran("S".into()) && h.got() == "N=5 P=lowercase v= w= g= S=S",
        || format!("{o:?} {}", h.got()),
    );

    h.open = false;
    let o = open_url("fmp://$/n6?script=S&param=closed", &mut h);
    t.check(
        "U8 file closed: Introuvable",
        o == Outcome::Alert("Le fichier “n6” n'a pas pu être ouvert. (Introuvable)".into())
            && o == Outcome::Alert(not_found("n6"))
            && h.var("$$N") == "5",
        || format!("{o:?}"),
    );

    let o = open_url("fmp://other/n6?script=S", &mut host(true));
    t.check(
        "§1 remote host: unsupported, nothing runs",
        matches!(o, Outcome::Unsupported(UrlError::UnsupportedHost(_))),
        || format!("{o:?}"),
    );
}

#[test]
fn net06_vectors() {
    let mut t = Tally::default();
    parsing(&mut t);
    dispatch(&mut t);
    t.skip("U8 application start (host/OS: the relay process)");
    t.report("NET-06 v1.0");
}
