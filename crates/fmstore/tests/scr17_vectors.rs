//! SCR-17 §3 (F01–F09), the §2.2 storage table and the §2.3 behaviour,
//! through [`fmstore::scripts`] and [`fmstore::runtime`] on a synthetic
//! file `fl` (table `fnd`) with an in-memory file system
//! ([`fmstore::runtime::MemFs`]).
//!
//! The test [`Calc`] returns a formula's source as text (quotes removed),
//! or the variable it names when it starts with `$`. Each step runs as
//! its own script with error capture on; targets are `$$` variables so
//! they outlive the script.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cal01::Value;
use common::Tally;
use fmstore::header::Header;
use fmstore::occurrences::{SourcePath, encode_paths};
use fmstore::runtime::{Calc, MemFs, Runtime, decode_data, encode_data};
use fmstore::scripts::{
    self, CLOSE_DATA_FILE, CREATE_DATA_FILE, DELETE_FILE, GET_DATA_FILE_POSITION, GET_FILE_EXISTS,
    GET_FILE_SIZE, OPEN_DATA_FILE, ObjRef, Part, READ_FROM_DATA_FILE, RENAME_FILE, ScriptDef, Step,
    VARIABLE_REF, WRITE_TO_DATA_FILE, create_script, encode_step, read_scripts, set_error_capture,
};
use fmstore::tables::{Author, create_table};
use fmstore::text::encode_text;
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

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| ok(u8::from_str_radix(&s[i..i + 2], 16)))
        .collect()
}

fn h(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

fn c(src: &str) -> scripts::Calc {
    scripts::Calc {
        source: src.as_bytes().to_vec(),
        exec: src.as_bytes().to_vec(),
    }
}

fn text(v: &Value) -> String {
    v.to_text(fmlocale::fr_fr())
}

/// Bytes 20–27 as `cccc pppppppp ffff`.
fn tail(s: &Step) -> String {
    let r = ok(encode_step(s));
    format!("{} {} {}", h(&r[20..22]), h(&r[22..26]), h(&r[26..28]))
}

struct Lit;

impl Calc for Lit {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let s = String::from_utf8_lossy(&f.source);
        if s.starts_with('$') {
            return Ok(rt.variable(&s, 1));
        }
        Ok(Value::Text(s.trim_matches('"').to_string()))
    }
    fn text(&self, v: &Value) -> String {
        text(v)
    }
    fn truth(&self, v: &Value) -> bool {
        !text(v).is_empty() && text(v) != "0"
    }
}

fn step(code: u16, param: u16, flags: u16) -> Step {
    Step {
        code,
        enabled: true,
        param,
        flags,
        ..Step::default()
    }
}

/// Adds a variable target `var` (ref, repetition 1, part `0020`).
fn target(mut s: Step, var: &str) -> Step {
    s.reference = Some(ObjRef::Variable);
    s.repetition = 1;
    s.parts.insert(
        scripts::TARGET_PART,
        Part {
            name: Some(var.into()),
            ..Part::default()
        },
    );
    s
}

/// A step on file `name` (part `0000`, key `82`).
fn on_path(code: u16, flags: u16, name: &str) -> Step {
    let mut s = step(code, 0, flags);
    s.parts.insert(
        0,
        Part {
            paths: Some(vec![SourcePath::file(name)]),
            ..Part::default()
        },
    );
    s
}

/// A step on the data file `id` (part `0001`), with part `0002`.
fn on_id(code: u16, param: u16, flags: u16, id: &str, p2: Option<&str>) -> Step {
    let mut s = step(code, param, flags);
    s.parts.insert(
        1,
        Part {
            calc: Some(c(id)),
            ..Part::default()
        },
    );
    if let Some(p) = p2 {
        s.parts.insert(
            2,
            Part {
                calc: Some(c(p)),
                ..Part::default()
            },
        );
    }
    s
}

fn exists(f: &str, var: &str) -> Step {
    target(on_path(GET_FILE_EXISTS, 0x0025, f), var)
}
fn size(f: &str, var: &str) -> Step {
    target(on_path(GET_FILE_SIZE, 0x0025, f), var)
}
fn open(f: &str, var: &str) -> Step {
    target(on_path(OPEN_DATA_FILE, 0x0025, f), var)
}
fn position(id: &str, var: &str) -> Step {
    target(on_id(GET_DATA_FILE_POSITION, 0, 0x4005, id, None), var)
}
fn close(id: &str) -> Step {
    on_id(CLOSE_DATA_FILE, 0, 0x4000, id, None)
}
fn write(id: &str, format: u16, nl: bool, data: &str) -> Step {
    let flags = if nl { 0x4207 } else { 0x4007 };
    on_id(WRITE_TO_DATA_FILE, format, flags, id, Some(data))
}
fn read(id: &str, format: u16, amount: Option<&str>, var: &str) -> Step {
    let flags = if amount.is_some() { 0xC007 } else { 0x4007 };
    target(on_id(READ_FROM_DATA_FILE, format, flags, id, amount), var)
}
fn rename(f: &str, to: &str) -> Step {
    let mut s = on_path(RENAME_FILE, 0x4020, f);
    s.parts.insert(
        1,
        Part {
            calc: Some(c(to)),
            ..Part::default()
        },
    );
    s
}

fn codes(s: &str) -> String {
    s.chars()
        .map(|c| u32::from(c).to_string())
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn scr17_data_files() {
    let mut t = Tally::default();

    // §2.2 storage.
    let st = [
        (
            "create",
            on_path(CREATE_DATA_FILE, 0x0220, "t1.txt"),
            "00BE 00000000 0220",
        ),
        ("open", open("t1.txt", "$id"), "00BF 00000000 0025"),
        ("exists", exists("t1.txt", "$e"), "00BC 00000000 0025"),
        ("size", size("t1.txt", "$s"), "00BD 00000000 0025"),
        (
            "write utf16 lf",
            write("$id", 1, true, "aé€"),
            "00C0 00010000 4207",
        ),
        (
            "write utf8",
            write("$id", 2, false, "xé"),
            "00C0 00020000 4007",
        ),
        (
            "read 4",
            read("$id", 2, Some("4"), "$r"),
            "00C1 00020000 C007",
        ),
        ("read all", read("$id", 2, None, "$r"), "00C1 00020000 4007"),
        ("position", position("$id", "$p"), "00C2 00000000 4005"),
        ("close", close("$id"), "00C4 00000000 4000"),
        ("rename", rename("t1.txt", "t2.txt"), "00C7 00000000 4020"),
        (
            "delete",
            on_path(DELETE_FILE, 0x0020, "t1.txt"),
            "00C5 00000000 0020",
        ),
    ];
    for (id, s, want) in &st {
        t.check(&format!("§2.2 {id}"), tail(s) == *want, || tail(s));
    }
    let var = &st[2].1;
    let r = ok(encode_step(var));
    t.check(
        "§2.2 variable target",
        r[6..16] == VARIABLE_REF && r[18..20] == [0, 1],
        || h(&r),
    );
    t.check(
        "§2.2 variable ref decodes",
        scripts::decode_ref(&VARIABLE_REF) == Ok((Some(ObjRef::Variable), 0)),
        String::new,
    );
    let path = [
        hex("00000001 04"),
        encode_text("file"),
        hex("00 06"),
        encode_text("t1.txt"),
    ]
    .concat();
    t.check(
        "§2.2 path list",
        encode_paths(&[SourcePath::file("t1.txt")]) == Some(path),
        String::new,
    );
    // Codes of §2.1.
    t.check(
        "§2.1 codes",
        [
            scripts::GET_FILE_EXISTS,
            scripts::GET_FILE_SIZE,
            scripts::CREATE_DATA_FILE,
            scripts::OPEN_DATA_FILE,
            scripts::WRITE_TO_DATA_FILE,
            scripts::READ_FROM_DATA_FILE,
            scripts::GET_DATA_FILE_POSITION,
            scripts::SET_DATA_FILE_POSITION,
            scripts::CLOSE_DATA_FILE,
            scripts::DELETE_FILE,
            scripts::RENAME_FILE,
            scripts::NEW_FILE,
            scripts::CONVERT_FILE,
            scripts::RECOVER_FILE,
            scripts::SAVE_A_COPY_AS,
            scripts::SAVE_A_COPY_AS_XML,
            scripts::PRINT,
            scripts::PRINT_SETUP,
            scripts::SET_MULTI_USER,
            scripts::SET_USE_SYSTEM_FORMATS,
        ] == [
            188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 199, 82, 139, 95, 37, 3, 43, 42, 84,
            94,
        ],
        String::new,
    );

    // §2.3, in order: (label, step, expected error).
    let plan: Vec<(&str, Step, u16)> = vec![
        ("F01 exists before", exists("t1.txt", "$$e0"), 0),
        ("create", on_path(CREATE_DATA_FILE, 0x0220, "t1.txt"), 0),
        (
            "create again",
            on_path(CREATE_DATA_FILE, 0x0220, "t1.txt"),
            0,
        ),
        ("exists", exists("t1.txt", "$$e1"), 0),
        ("size", size("t1.txt", "$$s0"), 0),
        ("F02 open", open("t1.txt", "$$id"), 0),
        ("open 2", open("t1.txt", "$$idb"), 0),
        ("close 2", close("$$idb"), 0),
        ("write utf16", write("$$id", 1, true, "aé€"), 0),
        ("F03 position", position("$$id", "$$p1"), 0),
        ("write utf8", write("$$id", 2, false, "xé"), 0),
        ("F04 position", position("$$id", "$$p2"), 0),
        ("close", close("$$id"), 0),
        ("size after", size("t1.txt", "$$s1"), 0),
        ("open again", open("t1.txt", "$$id2"), 0),
        ("F06 read 4", read("$$id2", 2, Some("4"), "$$r4"), 0),
        ("position 4", position("$$id2", "$$p3"), 0),
        ("F07 read all", read("$$id2", 2, None, "$$ra"), 0),
        ("close id2", close("$$id2"), 0),
        ("F08 close again", close("$$id2"), 100),
        ("F09 open missing", open("absent.txt", "$$ida"), 100),
        ("rename", rename("t1.txt", "t2.txt"), 0),
        ("exists t1", exists("t1.txt", "$$e2"), 0),
        ("exists t2", exists("t2.txt", "$$e3"), 0),
        ("F09 rename missing", rename("absent.txt", "x.txt"), 100),
        (
            "F09 delete missing",
            on_path(DELETE_FILE, 0x0020, "absent.txt"),
            100,
        ),
        ("format 4 write", write("$$id", 4, false, "x"), 5),
        ("format 4 read", read("$$id", 4, None, "$$rx"), 5),
        ("format 0 write", write("$$id", 0, false, "x"), 5),
    ];
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "fnd", WHO, Layout::default()));
    let ids: Vec<u32> = plan
        .iter()
        .enumerate()
        .map(|(i, (_, s, _))| {
            let def = ScriptDef {
                name: format!("s{i}"),
                in_menu: true,
                full_access: false,
                steps: vec![set_error_capture(true), s.clone()],
            };
            ok(create_script(&mut f, &def, None, WHO, Layout::default()))
        })
        .collect();
    // Storage round trip: every step reads back as written (but its number).
    let back = ok(read_scripts(&f));
    let same = plan.iter().zip(&ids).all(|((_, s, _), id)| {
        let b = &back[id].steps[1];
        b.code == s.code
            && b.param == s.param
            && b.flags == s.flags
            && b.reference == s.reference
            && b.repetition == s.repetition
            && b.parts
                .iter()
                .map(|(k, p)| (*k, p.clone()))
                .collect::<BTreeMap<_, _>>()
                == s.parts
    });
    t.check("§2.2 round trip", same, String::new);

    let mut rt = ok(Runtime::new(f, Layout::default(), T));
    rt.path = PathBuf::from("/db/fl.fmp12");
    rt.fs = Box::new(MemFs::default());
    for ((label, _, want), id) in plan.iter().zip(&ids) {
        ok(rt.run(*id, Value::empty(), &mut Lit));
        let e = rt.last_error();
        t.check(label, e == *want, || format!("error {e}, want {want}"));
    }
    let v = |n: &str| text(&rt.variable(n, 1));
    t.check("F01", v("$$e0") == "0", || v("$$e0"));
    t.check(
        "§2.3 exists, size",
        v("$$e1") == "1" && v("$$s0") == "0",
        || format!("{} {}", v("$$e1"), v("$$s0")),
    );
    t.check(
        "F02 ids 1, 2, 3",
        v("$$id") == "1" && v("$$idb") == "2" && v("$$id2") == "3",
        || format!("{} {} {}", v("$$id"), v("$$idb"), v("$$id2")),
    );
    t.check(
        "F02 id is a number",
        matches!(rt.variable("$$id", 1), Value::Number(_)),
        String::new,
    );
    t.check("F03", v("$$p1") == "8", || v("$$p1"));
    t.check("F04", v("$$p2") == "11", || v("$$p2"));
    t.check("§2.3 size 11", v("$$s1") == "11", || v("$$s1"));
    let t2 = Path::new("/db").join("t2.txt");
    // F05 through the encoder too (the file itself was renamed).
    let want = hex("61 00 E9 00 AC 20 0A 00 78 C3 A9");
    let enc = [encode_data("aé€", 1, true), encode_data("xé", 2, false)].concat();
    t.check("F05 encoder", enc == want, || h(&enc));
    let r4 = v("$$r4");
    t.check("F06", codes(&r4) == "97,0,65533,0", || codes(&r4));
    t.check("§2.3 position 4", v("$$p3") == "4", || v("$$p3"));
    let ra = v("$$ra");
    t.check(
        "F07",
        ra.chars().count() == 10 && ra.starts_with('a') && ra.ends_with("xé"),
        || codes(&ra),
    );
    t.check("F09 open leaves target", v("$$ida").is_empty(), || {
        v("$$ida")
    });
    t.check("§2.3 rename", v("$$e2") == "0" && v("$$e3") == "1", || {
        format!("{} {}", v("$$e2"), v("$$e3"))
    });
    t.check(
        "UTF-16 read",
        decode_data(&want[..8], 1) == "aé€\n",
        || decode_data(&want[..8], 1),
    );
    // The bytes of t2.txt (t1.txt renamed).
    let disk = rt.fs.read(&t2);
    t.check("F05", disk.as_deref() == Some(&want[..]), || {
        format!("{:?}", disk.map(|d| h(&d)))
    });
    t.report("SCR-17");
}
