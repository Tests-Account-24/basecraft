//! LAY-07 v1.0 §3's `Get` log through [`ScriptCalc`]: one script on a
//! layout `PR` of 50 records (header 110, body 44: 4 pages), default view
//! List, logging `WindowMode | LayoutViewState | PageNumber |
//! RecordNumber | FoundCount | LastError` after each step (V01, V04, V05,
//! V06, V10). Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

use cal01::{LocaleElements, Value};
use fmformula::compile;
use fmformula::script_calc::{ScriptCalc, file_names};
use fmstore::header::Header;
use fmstore::layouts::{
    NewKind, PART_BODY, PART_HEADER, Part, Views, create_layout, set_layout_views, set_parts,
};
use fmstore::occurrences::read_occurrences;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::runtime::Runtime;
use fmstore::scripts::{
    self, GoTo, ScriptDef, VIEW_AS, VIEW_LIST, VIEW_TABLE, create_script, enter_browse_mode,
    enter_find_mode, enter_preview_mode, go_to_record, set_variable, window_option,
};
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

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

#[test]
fn lay07_get_log() {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "fnd", WHO, Layout::default()));
    let info = ok(FieldInfo::from_catalog(&f, T));
    for _ in 0..50 {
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
    let parts = [
        Part::new(PART_HEADER, 0.0, 110.0),
        Part::new(PART_BODY, 110.0, 44.0),
    ];
    ok(set_parts(&mut f, pr, &parts, WHO, Layout::default()));
    let list = Views {
        default: 1,
        allowed: [true; 3],
    };
    ok(set_layout_views(&mut f, pr, list, WHO, Layout::default()));

    let names = ok(file_names(&f));
    let c = |src: &str| {
        let c = compile(src, loc(), &names).unwrap_or_else(|e| panic!("{src}: {e}"));
        scripts::Calc {
            source: c.source,
            exec: c.exec,
        }
    };
    let log = || {
        set_variable(
            "$$L",
            c(
                r#"$$L & Get ( WindowMode ) & "|" & Get ( LayoutViewState ) & "|" & Get ( PageNumber ) & "|" & Get ( RecordNumber ) & "|" & Get ( FoundCount ) & "|" & Get ( LastError ) & ";""#,
            ),
            c("1"),
        )
    };
    let form = window_option(VIEW_AS, scripts::VIEW_FORM);
    let steps = vec![
        log(), // V01
        form.clone(),
        enter_preview_mode(false),
        log(), // V04
        window_option(VIEW_AS, VIEW_LIST),
        log(), // V05
        form,
        go_to_record(GoTo::Next {
            exit_after_last: false,
        }),
        log(), // V10 Next
        go_to_record(GoTo::Last),
        log(), // V10 Last
        go_to_record(GoTo::First),
        log(), // V10 First
        window_option(VIEW_AS, VIEW_TABLE),
        go_to_record(GoTo::Last),
        enter_find_mode(),
        log(), // V06, highest page reached + 1 (CAL-32)
        enter_browse_mode(false),
        log(), // back to 50
    ];
    let def = ScriptDef {
        name: "s".into(),
        in_menu: true,
        full_access: false,
        steps,
    };
    let id = ok(create_script(&mut f, &def, None, WHO, Layout::default()));
    let mut rt = ok(Runtime::new(f, Layout::default(), T));
    ok(rt.enter_layout(pr));
    ok(rt.run(id, Value::empty(), &mut ScriptCalc::new(loc(), "lv")));
    let got = rt.variable("$$L", 1).to_text(loc());
    let want = [
        ("V01", "0|1|0|1|50|0"),
        ("V04", "2|0|1|1|50|0"),
        ("V05", "2|1|1|1|50|0"),
        ("V10 Next", "2|0|2|1|50|0"),
        ("V10 Last", "2|0|4|1|50|0"),
        ("V10 First", "2|0|1|1|50|0"),
        ("V06", "1|2|5|1|1|0"),
        ("browse", "0|2|5|1|50|0"),
    ];
    let lines: Vec<&str> = got.split(';').filter(|s| !s.is_empty()).collect();
    let mut fail = vec![];
    for (i, (label, w)) in want.iter().enumerate() {
        if lines.get(i) != Some(w) {
            fail.push(format!("{label}: {:?} != {w}", lines.get(i)));
        }
    }
    println!(
        "LAY-07 Get log: {} passed, {} failed",
        want.len() - fail.len(),
        fail.len()
    );
    for s in &fail {
        println!("  FAILED: {s}");
    }
    assert!(fail.is_empty(), "{got}");
}
