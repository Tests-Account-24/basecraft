//! CAL-32 v1.0 §3: the layout and window `Get` functions after the window
//! steps, through [`ScriptCalc`]. A synthetic `c32`: table `fnd`, layouts
//! `fnd`, `P`, `LC` (`P` second, on `fnd`), the window starting at
//! 1400 × 984. 🔸 `P` here has 154 records of one page each (the spec's
//! file had 77 records on 154 pages). Each scenario is one script on `P`
//! logging its `Get` values after the steps. Run with `--nocapture` for
//! the summary.
#![allow(clippy::panic)]

use cal01::{LocaleElements, Value};
use fmformula::NameTable;
use fmformula::compile;
use fmformula::script_calc::{ScriptCalc, file_names};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, PART_BODY, Part, create_layout, read_layout_list, set_parts};
use fmstore::occurrences::read_occurrences;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::runtime::Runtime;
use fmstore::scripts::{
    self, ADJUST_WINDOW, ALLOW_FORMATTING_BAR, CLOSE_WINDOW, Geometry, GoTo, HIDE,
    INSTALL_MENU_SET, MOVE_RESIZE_WINDOW, NEW_WINDOW, SELECT_WINDOW, SET_ZOOM_LEVEL,
    SHOW_HIDE_MENUBAR, SHOW_HIDE_TOOLBARS, ScriptDef, Step, Target, allow_formatting_bar,
    close_window_target, create_script, enter_browse_mode, enter_preview_mode, go_to_record,
    install_menu_set, move_resize_window, select_window, set_error_capture, set_variable,
    window_option, zoom_index,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;
use fmstore::windows::{
    ADJUST_HIDE, STYLE_CARD, STYLE_DIALOG, STYLE_DOCUMENT, STYLE_FLOATING, new_window_styled,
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

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

struct C32 {
    file: Vec<u8>,
    p: u32,
    names: NameTable,
}

impl C32 {
    fn new() -> Self {
        let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
        ok(create_table(&mut f, "fnd", WHO, Layout::default()));
        let info = ok(FieldInfo::from_catalog(&f, T));
        for _ in 0..154 {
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
        let have: Vec<String> = ok(read_layout_list(&f)).into_iter().map(|l| l.1).collect();
        let mut p = 0;
        for name in ["fnd", "P", "LC"] {
            if have.iter().any(|h| h == name) {
                continue;
            }
            let id = ok(create_layout(
                &mut f,
                name,
                occ,
                NewKind::Form,
                true,
                None,
                WHO,
                Layout::default(),
            ));
            if name == "P" {
                p = id;
            }
        }
        // One record per A4 page (818 points printable).
        let parts = [Part::new(PART_BODY, 0.0, 500.0)];
        ok(set_parts(&mut f, p, &parts, WHO, Layout::default()));
        let names = ok(file_names(&f));
        Self { file: f, p, names }
    }

    fn calc(&self, src: &str) -> scripts::Calc {
        let c = compile(src, loc(), &self.names).unwrap_or_else(|e| panic!("{src}: {e}"));
        scripts::Calc {
            source: c.source,
            exec: c.exec,
        }
    }

    /// A step appending `Get ( p )` for each of `ps`, `|`-separated, and
    /// `;` to `$$L`.
    fn log(&self, ps: &[&str]) -> Step {
        let body: Vec<String> = ps.iter().map(|p| format!("Get ( {p} )")).collect();
        let src = format!(r#"$$L & {} & ";""#, body.join(r#" & "|" & "#));
        set_variable("$$L", self.calc(&src), self.calc("1"))
    }

    fn geometry(&self, h: i32, w: i32, t: i32, l: i32) -> Geometry {
        Geometry {
            height: Some(self.calc(&h.to_string())),
            width: Some(self.calc(&w.to_string())),
            top: Some(self.calc(&t.to_string())),
            left: Some(self.calc(&l.to_string())),
        }
    }

    /// Runs `steps` on `P` in a fresh runtime; the logged lines.
    fn run(&self, steps: Vec<Step>, system: Vec<(String, Value)>) -> Vec<String> {
        let mut f = self.file.clone();
        let def = ScriptDef {
            name: "s".into(),
            in_menu: true,
            full_access: false,
            steps: [vec![set_error_capture(true)], steps].concat(),
        };
        let id = ok(create_script(&mut f, &def, None, WHO, Layout::default()));
        let mut rt = ok(Runtime::new(f, Layout::default(), T));
        rt.path = "c32.fmp12".into();
        ok(rt.enter_layout(self.p));
        let mut sc = ScriptCalc::new(loc(), "c32");
        sc.system = system;
        ok(rt.run(id, Value::empty(), &mut sc));
        rt.variable("$$L", 1)
            .to_text(loc())
            .split(';')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect()
    }
}

#[derive(Default)]
struct Tally {
    pass: usize,
    fail: Vec<String>,
}

impl Tally {
    fn check(&mut self, id: &str, got: Option<&String>, want: &str) {
        if got.map(String::as_str) == Some(want) {
            self.pass += 1;
        } else {
            self.fail.push(format!("{id}: {got:?} != {want}"));
        }
    }
}

const GEOM: &[&str] = &[
    "WindowHeight",
    "WindowWidth",
    "WindowTop",
    "WindowLeft",
    "WindowContentHeight",
    "WindowContentWidth",
];

#[test]
fn cal32_vectors() {
    let mut t = Tally::default();

    // §2.1: the step codes.
    let codes = [
        (MOVE_RESIZE_WINDOW, 119),
        (NEW_WINDOW, 122),
        (SHOW_HIDE_TOOLBARS, 29),
        (SHOW_HIDE_MENUBAR, 166),
        (ADJUST_WINDOW, 31),
        (SET_ZOOM_LEVEL, 97),
        (INSTALL_MENU_SET, 142),
        (ALLOW_FORMATTING_BAR, 115),
        (CLOSE_WINDOW, 121),
        (SELECT_WINDOW, 123),
    ];
    for (c, want) in codes {
        t.check(
            &format!("code {want}"),
            Some(&c.to_string()),
            &want.to_string(),
        );
    }

    let c = C32::new();
    let all = [
        "LayoutName",
        "LayoutNumber",
        "LayoutCount",
        "LayoutTableName",
        "LayoutAccess",
        "LayoutViewState",
        "StatusAreaState",
        "MenubarState",
        "AllowFormattingBarState",
        "CustomMenuSetName",
        "WindowStyle",
        "WindowZoomLevel",
        "WindowOrientation",
        "WindowVisible",
        "WindowName",
        "PageNumber",
        "PageCount",
        "PrinterName",
        "WindowMode",
    ];
    let printer = vec![(
        "PrinterName".to_string(),
        Value::Text("HP LaserJet,winspool,Ne01:".into()),
    )];

    // G01 and the defaults, at the start.
    let l = c.run(vec![c.log(&all)], printer.clone());
    t.check(
        "G01 + defaults",
        l.first(),
        "P|2|3|fnd|2|0|1|1|1||0|100|-1|1|c32|0||HP LaserJet,winspool,Ne01:|0",
    );
    let l = c.run(vec![c.log(&["PrinterName", "WindowOrientation"])], vec![]);
    t.check("PrinterName without host", l.first(), "|-1");

    // G02–G06 on the first window.
    let hide = |code| window_option(code, HIDE);
    let show = |code| window_option(code, scripts::SHOW);
    let steps = vec![
        move_resize_window(Target::current(), c.geometry(500, 700, 50, 60)),
        c.log(GEOM),
        window_option(SET_ZOOM_LEVEL, zoom_index(150).unwrap_or(0)),
        c.log(&["WindowZoomLevel"]),
        hide(SHOW_HIDE_TOOLBARS),
        c.log(&[
            "StatusAreaState",
            "WindowContentHeight",
            "WindowContentWidth",
        ]),
        show(SHOW_HIDE_TOOLBARS),
        hide(SHOW_HIDE_MENUBAR),
        c.log(&["MenubarState", "WindowContentHeight", "WindowContentWidth"]),
        show(SHOW_HIDE_MENUBAR),
        allow_formatting_bar(false),
        c.log(&["AllowFormattingBarState"]),
        enter_preview_mode(false),
        c.log(&["WindowContentHeight", "WindowContentWidth", "WindowMode"]),
    ];
    let l = c.run(steps, vec![]);
    t.check("G02", l.first(), "500|700|50|60|340|667");
    t.check("G03", l.get(1), "150");
    t.check("G04", l.get(2), "0|424|667");
    t.check("G05", l.get(3), "0|360|667");
    t.check("G06", l.get(4), "0");
    t.check("content in Preview", l.get(5), "357|667|2");

    // G07, G08 and the 300 × 400 content areas.
    let id = [
        "WindowName",
        "WindowStyle",
        "StatusAreaState",
        "MenubarState",
    ];
    let size = ["WindowContentHeight", "WindowContentWidth"];
    let mut steps = vec![];
    for (style, name) in [
        (STYLE_FLOATING, "F1"),
        (STYLE_DIALOG, "D1"),
        (STYLE_CARD, "C1"),
        (STYLE_DOCUMENT, "N1"),
    ] {
        let name = c.calc(&format!("\"{name}\""));
        steps.push(new_window_styled(
            Some(name),
            c.geometry(300, 400, 120, 130),
            style,
        ));
        steps.push(c.log(&id));
        steps.push(c.log(&size));
        steps.push(c.log(&["WindowTop", "WindowLeft"]));
    }
    let l = c.run(steps, vec![]);
    t.check("G07", l.first(), "F1|1|1|1");
    t.check("300 x 400 floating", l.get(1), "121|367");
    t.check("new window at 120, 130", l.get(2), "120|130");
    t.check("G08 dialog", l.get(3), "D1|2|1|1");
    t.check("300 x 400 dialog", l.get(4), "121|367");
    t.check("G08 card", l.get(6), "C1|3|3|0");
    t.check("300 x 400 card", l.get(7), "283|383");
    t.check("300 x 400 document", l.get(10), "121|367");

    // G09: a hidden new window stays current; closing it brings back the
    // previous one; Select Window.
    let named = |n: &str| Target::named(c.calc(&format!("\"{n}\"")));
    let steps = vec![
        new_window_styled(Some(c.calc("\"H1\"")), Geometry::default(), STYLE_DOCUMENT),
        window_option(ADJUST_WINDOW, ADJUST_HIDE),
        c.log(&["WindowVisible", "WindowName"]),
        close_window_target(Target::current()),
        c.log(&["WindowVisible", "WindowName"]),
        new_window_styled(Some(c.calc("\"W2\"")), Geometry::default(), STYLE_DOCUMENT),
        select_window(named("c32")),
        c.log(&["WindowName"]),
        select_window(named("zz")),
        c.log(&["LastError", "WindowName"]),
        close_window_target(named("W2")),
        c.log(&["LastError", "WindowName"]),
    ];
    let l = c.run(steps, vec![]);
    t.check("G09", l.first(), "0|H1");
    t.check("close: previous current", l.get(1), "1|c32");
    t.check("Select Window", l.get(2), "c32");
    t.check("Select Window missing", l.get(3), "112|c32");
    t.check("Close Window by name", l.get(4), "0|c32");

    // G10, G11.
    let steps = vec![
        enter_preview_mode(false),
        go_to_record(GoTo::Last),
        c.log(&["LastError", "PageNumber"]),
        go_to_record(GoTo::Next {
            exit_after_last: false,
        }),
        c.log(&["LastError", "PageNumber"]),
        go_to_record(GoTo::First),
        enter_browse_mode(false),
        c.log(&["PageNumber", "WindowMode"]),
    ];
    let l = c.run(steps, vec![]);
    t.check("G10 last", l.first(), "0|154");
    t.check("G10 next", l.get(1), "101|154");
    t.check("G11", l.get(2), "155|0");

    // G12.
    let steps = vec![set_variable(
        "$$L",
        c.calc(r#"Get ( PageCount ) & "|" & EvaluationError ( Get ( PageCount ) ) & ";""#),
        c.calc("1"),
    )];
    let l = c.run(steps, vec![]);
    t.check("G12", l.first(), "|0");

    // G13: 32 upper-case hex digits, the same on each call, another for
    // another window.
    let steps = vec![
        c.log(&["WindowUUID"]),
        c.log(&["WindowUUID"]),
        new_window_styled(None, Geometry::default(), STYLE_DOCUMENT),
        c.log(&["WindowUUID"]),
    ];
    let l = c.run(steps, vec![]);
    let u = l.first().cloned().unwrap_or_default();
    let hex = u.len() == 32
        && u.chars()
            .all(|ch| ch.is_ascii_digit() || ('A'..='F').contains(&ch));
    t.check("G13 form", Some(&hex.to_string()), "true");
    t.check("G13 stable", l.get(1), &u);
    t.check(
        "G13 per window",
        Some(&(l.get(2) != Some(&u)).to_string()),
        "true",
    );

    // G14.
    let l = c.run(
        vec![
            install_menu_set(),
            c.log(&["CustomMenuSetName", "LastError"]),
        ],
        vec![],
    );
    t.check("G14", l.first(), "|0");

    println!("CAL-32 vectors: {} passed, {} failed", t.pass, t.fail.len());
    for f in &t.fail {
        println!("  FAILED: {f}");
    }
    assert!(t.fail.is_empty(), "{:?}", t.fail);
}
