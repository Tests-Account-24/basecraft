//! LAY-02 v1.14 §2.5 vectors X31–X33: a Perform Script button's « current
//! script » option, 16.3.2 = 1 … 4 = `<CurrentScript value="Halt|Exit|
//! Resume|Pause">`, on a new file built through the API (layout `fnd`,
//! script `a0`): set as the panel does (X33), copied (X31), pasted back
//! (X32). `lay02v114_summary` prints the tally (`--nocapture`).
#![allow(clippy::panic)]

mod common;

use fmstore::clipboard::{Selection, Target, copy, paste};
use fmstore::header::Header;
use fmstore::layouts::{
    Block, Bounds, NewKind, Place, Value, add_object, button_record, create_layout, read_objects,
};
use fmstore::scripts::{ObjRef, PERFORM_SCRIPT, ScriptDef, Step, create_script};
use fmstore::tables::Author;
use fmstore::tree::build_items;
use fmstore::update::Layout;

type R = Result<(), String>;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const NAMES: [&str; 4] = ["Halt", "Exit", "Resume", "Pause"];

fn e<T, E: std::fmt::Debug>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{e:?}"))
}

fn check(ok: bool, what: impl FnOnce() -> String) -> R {
    if ok { Ok(()) } else { Err(what()) }
}

/// A new file with layout `fnd` and script `a0`: (file, layout, script).
fn file() -> Result<(Vec<u8>, u32, u32), String> {
    let mut f = e(build_items(Header::new(0x1000), &[], Layout::default()))?;
    let l = e(create_layout(
        &mut f,
        "fnd",
        1_065_089,
        NewKind::Form,
        true,
        None,
        WHO,
        Layout::default(),
    ))?;
    let def = ScriptDef {
        name: "a0".into(),
        in_menu: true,
        full_access: false,
        steps: Vec::new(),
    };
    let s = e(create_script(&mut f, &def, None, WHO, Layout::default()))?;
    Ok((f, l, s))
}

/// A button performing `script` with option `v`, as the panel sets it
/// (flags `0040`).
fn button(f: &mut Vec<u8>, l: u32, script: u32, v: u16) -> Result<u32, String> {
    let step = Step {
        code: PERFORM_SCRIPT,
        enabled: true,
        param: v,
        flags: 0x0040,
        reference: Some(ObjRef::Object(script)),
        ..Step::default()
    };
    let b = Bounds {
        top: 10.0,
        left: 10.0,
        bottom: 40.0,
        right: 90.0,
    };
    let o = e(button_record(b, &step, Some("Lancer")))?;
    e(add_object(f, l, o, Place::Auto, WHO, Layout::default()))
}

fn field16(f: &[u8], l: u32, o: u32) -> Result<Block, String> {
    let objs = e(read_objects(f, l))?;
    let obj = objs.get(o).ok_or("no object")?;
    obj.record.block(16).ok_or("no field 16".into())
}

fn copied(f: &[u8], l: u32, o: u32) -> Result<String, String> {
    let ids = [o];
    let sel = Selection::LayoutObjects {
        layout: l,
        ids: &ids,
    };
    Ok(e(copy(f, sel, None))?.ok_or("nothing copied")?.1)
}

/// X33: set in the panel (Pause), not pasted: 16.3.2 = 4, 16.3.3 = 64;
/// read back as the step's option.
fn x33() -> R {
    let (mut f, l, s) = file()?;
    let o = button(&mut f, l, s, 4)?;
    let st = field16(&f, l, o)?.block(3).ok_or("16.3")?;
    check((st.int(2), st.int(3)) == (Some(4), Some(64)), || {
        format!("{st:?}")
    })?;
    let objs = e(read_objects(&f, l))?;
    let step = objs.get(o).and_then(|o| o.step.clone()).ok_or("step")?;
    check((step.param, step.flags) == (4, 64), || format!("{step:?}"))
}

/// X31: each choice copied as `<CurrentScript value=…>`.
fn x31() -> R {
    let (mut f, l, s) = file()?;
    for (i, n) in NAMES.iter().enumerate() {
        let o = button(&mut f, l, s, i as u16 + 1)?;
        let xml = copied(&f, l, o)?;
        let want = format!("<CurrentScript value=\"{n}\"></CurrentScript>");
        check(xml.contains(&want), || format!("{n}: {xml}"))?;
    }
    // No option (0): no element.
    let o = button(&mut f, l, s, 0)?;
    let xml = copied(&f, l, o)?;
    check(!xml.contains("CurrentScript"), || xml)
}

/// X32: the four copies pasted back: field 16 = `{1: 0, 2: 2, 3: {1: 1,
/// 2: 1/2/3/4, 3: 66, 4: 020101…}, 5: 16, 6: 0}`.
fn x32() -> R {
    let (mut f, l, s) = file()?;
    for v in 1..=4u16 {
        let o = button(&mut f, l, s, v)?;
        let xml = copied(&f, l, o)?;
        let snippet = format!("<fmxmlsnippet type=\"LayoutObjectList\">{xml}</fmxmlsnippet>");
        let p = e(paste(
            &mut f,
            &snippet,
            Target::Layout(l),
            None,
            WHO,
            Layout::default(),
        ))?;
        check(p.skipped.is_empty(), || format!("{:?}", p.skipped))?;
        let n = p.created.first().map(|c| c.1).ok_or("nothing pasted")?;
        let b = field16(&f, l, n)?;
        let st = b.block(3).ok_or("16.3")?;
        let head: Vec<(u8, Value)> = b.0.iter().filter(|x| x.0 != 3).cloned().collect();
        let ints = |v: &[(u8, u64)]| -> Vec<(u8, Value)> {
            v.iter().map(|&(n, x)| (n, Value::Int(x))).collect()
        };
        check(head == ints(&[(1, 0), (2, 2), (5, 16), (6, 0)]), || {
            format!("{v}: {b:?}")
        })?;
        let r = match st.get(4) {
            Some(Value::Bytes(r)) => r.clone(),
            _ => Vec::new(),
        };
        check(
            (st.int(1), st.int(2), st.int(3)) == (Some(1), Some(u64::from(v)), Some(66))
                && r.len() == 14
                && r.starts_with(&[0x02, 0x01, 0x01]),
            || format!("{v}: {st:?}"),
        )?;
        // Copied again, the same option.
        let again = copied(&f, l, n)?;
        let n = NAMES[usize::from(v) - 1];
        check(again.contains(&format!("value=\"{n}\"")), || again)?;
    }
    Ok(())
}

type Vector = (&'static str, fn() -> R);

const LAY02V114: &[Vector] = &[("X31", x31), ("X32", x32), ("X33", x33)];

#[test]
fn lay02v114_summary() {
    let mut t = common::Tally::default();
    for (id, f) in LAY02V114 {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("16.2 = 2 and 16.5: 🔸 meaning; the hand cursor's storage: 🔸");
    t.skip("the fourth action entry: 🔸");
    t.report("LAY-02 v1.14 §2.5");
}
