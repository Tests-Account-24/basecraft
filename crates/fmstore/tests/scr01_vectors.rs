//! SCR-01 v1.0 storage vectors: the catalog `11` of the test file `sc1`
//! (§3, 17 entries) rebuilt in memory through the API, each entry its own
//! test, plus the `scr` Set Next Serial Value sample, the header, the
//! display tree and round trips; `scr01_summary` prints them all
//! (`--nocapture`). Formula bytes are written from CAL-42a §2.3.
#![allow(clippy::panic, clippy::type_complexity)]

mod common;

use std::collections::BTreeMap;

use fmstore::header::Header;
use fmstore::scripts::{
    Calc, FieldRef, GoTo, Kind, ScriptDef, Step, TreeNode, commit_records, create_folder,
    create_script, create_separator, decode_steps, else_, encode_step, end_if, go_to_record, if_,
    link_branches, read_script_header, read_script_tree, read_scripts, replace_steps, set_field,
    set_next_serial, set_variable,
};
use fmstore::stream::FullKey;
use fmstore::tables::Author;
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

type R = Result<(), String>;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

fn e<T, E: std::fmt::Debug>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{e:?}"))
}

/// Hex with any spacing; `Z<n>` is `n` zero bytes.
fn hex(s: &str) -> Vec<u8> {
    let mut h = String::new();
    for w in s.split_whitespace() {
        match w.strip_prefix('Z') {
            Some(n) => h += &"00".repeat(n.parse().unwrap_or(0)),
            None => h += w,
        }
    }
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

fn p(s: &str) -> FullKey {
    s.split('/').map(hex).collect()
}

fn val(f: &[u8], s: &str) -> Result<Option<Vec<u8>>, String> {
    Ok(e(scan_items(f))?
        .into_iter()
        .collect::<BTreeMap<_, _>>()
        .get(&ItemKey::value(p(s)))
        .cloned())
}

/// `path` holds `want` (hex), or nothing when `want` is `None`.
fn is(f: &[u8], path: &str, want: Option<&str>) -> R {
    let got = val(f, path)?;
    match got == want.map(hex) {
        true => Ok(()),
        false => Err(format!(
            "{path}: {:?}, want {want:?}",
            got.as_deref().map(x)
        )),
    }
}

/// CAL-42a number constant `k`: executable form, source adds `00 20`.
fn num(k: u32) -> Calc {
    let exec = hex(&format!("10 02 0001 0010 {k:08X} Z8"));
    Calc {
        source: [&exec[..], &[0x00, 0x20]].concat(),
        exec,
    }
}

/// `"x"`: `13 01 22 00` in both forms.
fn text_x() -> Calc {
    Calc {
        source: hex("13012200"),
        exec: hex("13012200"),
    }
}

const FND: u32 = 1_065_089;

fn fref(field: u32) -> FieldRef {
    FieldRef {
        occurrence: FND,
        field,
    }
}

fn op(s: Step, o: &str) -> Step {
    let b = hex(o);
    let mut opaque = [0; 6];
    opaque[..b.len()].copy_from_slice(&b);
    Step { opaque, ..s }
}

/// The step records of §3, full forms.
const ZLEARN: &str = "02010D00 5602 Z14 008D 00000000 4004";
const S1: &str = "02010100 08B5 0403D000017F02010600 279B 0001 004C 00000000 4001";
const S3: &str = "02010100 5602 Z14 0010 00010000 0082";
const S4: &str = "02010100 5602 Z14 0010 00020000 0082";
const S5: &str = "02010100 5602 Z14 0010 00050000 4082";
const SNSV: &str = "02010100 F77F 0403D000017F02011300 3C53 0001 0074 00000000 4001";

fn script(name: &str, steps: Vec<Step>) -> ScriptDef {
    ScriptDef {
        name: name.into(),
        in_menu: true,
        full_access: false,
        steps,
    }
}

fn s8_steps() -> Vec<Step> {
    let mut v = vec![
        if_(num(1)),
        set_variable("$a", num(1), num(1)),
        else_(),
        set_variable("$a", num(2), num(1)),
        end_if(),
    ];
    link_branches(&mut v);
    v
}

/// `sc1`, in creation order (ids 1–17).
fn sc1() -> Result<Vec<u8>, String> {
    let mut f = e(build_items(Header::new(0x1000), &[], Layout::default()))?;
    let l = Layout::default();
    let zl = Step {
        number: 13,
        ..op(set_variable("$z", num(0), num(1)), "5602")
    };
    let mut disabled = op(set_field(fref(6), text_x()), "08B5279B");
    disabled.enabled = false;
    let defs = vec![
        script("zlearn", vec![zl]),
        script("s1", vec![op(set_field(fref(6), text_x()), "08B5279B")]),
        script("s2", vec![op(set_field(fref(7), num(5)), "08B5279B")]),
        script("s3", vec![op(go_to_record(GoTo::First), "5602")]),
        script("s4", vec![op(go_to_record(GoTo::Last), "5602")]),
        script("s5", vec![op(go_to_record(GoTo::ByCalc(num(3))), "5602")]),
        ScriptDef {
            in_menu: false,
            ..script("s6", vec![set_variable("$a", num(1), num(1))])
        },
        ScriptDef {
            full_access: true,
            ..script("s7", vec![commit_records(false)])
        },
        script("s7b", vec![commit_records(true)]),
        script("s8", s8_steps()),
        script(
            "s9",
            vec![set_field(fref(6), text_x()), commit_records(false)],
        ),
        script("s10", vec![disabled]),
        script("e0", vec![]),
    ];
    for (i, d) in defs.iter().enumerate() {
        let id = e(create_script(&mut f, d, None, WHO, l))?;
        if id != i as u32 + 1 {
            return Err(format!("{} got id {id}", d.name));
        }
    }
    if e(create_separator(&mut f, None, WHO, l))? != 14 {
        return Err("separator id".into());
    }
    if e(create_folder(&mut f, "F1", None, WHO, l))? != (15, 16) {
        return Err("folder ids".into());
    }
    if e(create_script(
        &mut f,
        &script("inF", vec![]),
        Some(15),
        WHO,
        l,
    ))? != 17
    {
        return Err("inF id".into());
    }
    Ok(f)
}

fn steps_of(f: &[u8], id: u8) -> Result<String, String> {
    Ok(x(
        &val(f, &format!("11/05/{id:02X}/04"))?.unwrap_or_default()
    ))
}

fn rec(id: u8, want: &[&str]) -> R {
    let f = sc1()?;
    let got = steps_of(&f, id)?;
    let want = x(&hex(&want.join(" ")));
    (got == want)
        .then_some(())
        .ok_or(format!("04 of {id}: {got}, want {want}"))
}

/// A record decodes and re-encodes byte for byte.
fn round(h: &str) -> Result<Step, String> {
    let b = hex(h);
    let s = e(decode_steps(&b))?.pop().ok_or("no step")?;
    let back = e(encode_step(&s))?;
    (back[..] == b[..])
        .then_some(s)
        .ok_or(format!("{h} → {}", x(&back)))
}

fn t_header() -> R {
    let f = sc1()?;
    is(&f, "11/01/00", Some("0111"))?;
    is(&f, "11/01/04", Some("00000011"))?;
    is(&f, "11/01/20", Some("04"))?;
    let h = e(read_script_header(&f))?;
    if h.order.len() != 17 || h.names.len() != 17 {
        return Err(format!(
            "{} positions, {} names",
            h.order.len(),
            h.names.len()
        ));
    }
    is(&f, "11/01/07/07/F0", Some("0000000000000008"))?;
    is(&f, "11/01/07/08/F1", Some("0000000000000001"))?;
    is(&f, "11/01/07/0F/F0", Some("0000000000000001"))?;
    is(&f, "11/01/07/10/F0", Some("0000000000000002"))
}

fn t_v01() -> R {
    rec(1, &[ZLEARN])?;
    round(ZLEARN)?;
    let f = sc1()?;
    is(&f, "11/05/01/05/00", Some("010D"))?;
    is(&f, "11/05/01/05/0D/0000/01", Some("7E20"))?;
    is(&f, "11/05/01/05/0D/0001/05/04", Some("0100"))?;
    is(&f, "11/05/01/05/0D/0001/05/06", Some(&x(&num(0).exec)))?;
    is(&f, "11/05/01/13", Some("00000000"))
}

fn t_v02() -> R {
    rec(2, &[S1])?;
    let s = round(S1)?;
    if s.field != Some(fref(6)) || s.code != 76 || !s.enabled || s.repetition != 1 {
        return Err(format!("{s:?}"));
    }
    let f = sc1()?;
    is(&f, "11/05/02/05/01/0000/05/05", Some("13012200"))?;
    is(&f, "11/05/02/05/01/0000/05/06", Some("13012200"))?;
    is(&f, "11/05/02/05/01/0000/05/04", Some("0100"))
}

fn t_v03() -> R {
    rec(3, &[&S1.replace("020106", "020107")])
}

fn t_v04() -> R {
    rec(4, &[S3])?;
    round(S3)?;
    let f = sc1()?;
    is(&f, "11/05/04/05/01/0000/03", Some("FFFFFFFF"))?;
    is(&f, "11/05/04/05/01/0000/05/06", None)
}

fn t_v05() -> R {
    rec(5, &[S4])?;
    round(S4)?;
    is(&sc1()?, "11/05/05/05/01/0000/03", Some("FFFFFFFF"))
}

fn t_v06() -> R {
    rec(6, &[S5])?;
    round(S5)?;
    let f = sc1()?;
    is(&f, "11/05/06/05/01/0000/03", Some("FFFFFFFF"))?;
    is(&f, "11/05/06/05/01/0000/05/06", Some(&x(&num(3).exec)))
}

fn t_v07() -> R {
    rec(7, &["02010100 0000 Z14 008D 00000000 4004"])?;
    let f = sc1()?;
    is(&f, "11/05/07/F0", Some("0000000000000008"))?;
    is(&f, "11/05/07/F1", None)?;
    is(&f, "11/05/07/05/01/0000/01", Some("7E3B"))?;
    is(&f, "11/05/07/05/01/0001/05/06", Some(&x(&num(1).exec)))?;
    is(&f, "11/05/07/05/01/0002/05/06", Some(&x(&num(1).exec)))?;
    let s = &e(read_scripts(&f))?[&7];
    (!s.in_menu() && !s.full_access())
        .then_some(())
        .ok_or("s6 flags".into())
}

fn t_v08() -> R {
    rec(8, &["02010100 Z16 004B 00000000 0080"])?;
    let f = sc1()?;
    is(&f, "11/05/08/F1", Some("0000000000000001"))?;
    is(&f, "11/05/08/F0", None)?;
    is(&f, "11/05/08/05/01", None)?;
    let s = &e(read_scripts(&f))?[&8];
    (s.in_menu() && s.full_access())
        .then_some(())
        .ok_or("s7 flags".into())
}

fn t_v09() -> R {
    rec(9, &["02010100 Z16 004B 00000000 0000"])
}

fn t_v10() -> R {
    rec(
        10,
        &[
            "02010100 Z16 0044 00020000 4000",
            "02010200 Z16 008D 00000000 4004",
            "02010300 Z16 0045 00040000 0000",
            "02010400 Z16 008D 00000000 4004",
            "02010500 Z16 0046 00000000 0000",
        ],
    )?;
    let f = sc1()?;
    for s in ["01", "02", "04"] {
        if val(&f, &format!("11/05/0A/05/{s}/0000/05/06"))?.is_none()
            && val(&f, &format!("11/05/0A/05/{s}/0000/01"))?.is_none()
        {
            return Err(format!("no 05/{s}"));
        }
    }
    is(&f, "11/05/0A/05/02/0001/05/06", Some(&x(&num(1).exec)))?;
    is(&f, "11/05/0A/05/04/0001/05/06", Some(&x(&num(2).exec)))?;
    is(&f, "11/05/0A/05/00", Some("0105"))?;
    let read = &e(read_scripts(&f))?[&10].steps;
    if read.iter().map(|s| s.param).collect::<Vec<_>>() != [2, 0, 4, 0, 0] {
        return Err(format!("params {read:?}"));
    }
    (scan(&f, "11/05/0A/05/03")? == 0 && scan(&f, "11/05/0A/05/05")? == 0)
        .then_some(())
        .ok_or("Else / End If have a node".into())
}

/// Items at or under `path`.
fn scan(f: &[u8], path: &str) -> Result<usize, String> {
    let at = p(path);
    Ok(e(scan_items(f))?
        .into_iter()
        .filter(|(k, _)| k.full.starts_with(&at))
        .count())
}

fn t_v11() -> R {
    rec(
        11,
        &[
            "02010100 0000 0403D000017F02010600 0000 0001 004C 00000000 4001",
            "02010200 Z16 004B 00000000 0080",
        ],
    )
}

fn t_v12() -> R {
    let d = S1.replace("004C", "FFB4");
    rec(12, &[&d])?;
    let s = round(&d)?;
    (s.code == 76 && !s.enabled)
        .then_some(())
        .ok_or(format!("{s:?}"))
}

fn t_v13() -> R {
    let f = sc1()?;
    is(&f, "11/05/0D/04", Some(""))?;
    is(&f, "11/05/0D/13", Some("00000000"))?;
    is(&f, "11/05/0D/05/00", None)
}

fn t_v14() -> R {
    let f = sc1()?;
    is(&f, "11/05/0E/10", Some("77"))?;
    is(&f, "11/05/0E/13", None)?;
    is(&f, "11/05/0E/F0", None)?;
    is(&f, "11/05/0E/04", None)?;
    let k = e(read_scripts(&f))?[&14].kind();
    (k == Kind::Separator).then_some(()).ok_or(format!("{k:?}"))
}

fn t_v15() -> R {
    let f = sc1()?;
    is(
        &f,
        "11/05/0F/10",
        Some(&x(&fmstore::text::encode_text("F1"))),
    )?;
    is(&f, "11/05/0F/F0", Some("0000000000000001"))?;
    is(&f, "11/05/0F/13", None)
}

fn t_v16() -> R {
    let f = sc1()?;
    is(&f, "11/05/10/10", Some("7777"))?;
    is(&f, "11/05/10/F0", Some("0000000000000002"))?;
    is(&f, "11/05/10/13", None)
}

fn t_v17() -> R {
    let f = sc1()?;
    is(&f, "11/05/11/04", Some(""))?;
    is(&f, "11/01/03/0000000F", Some("010F"))?;
    is(&f, "11/01/03/00000010", Some("0111"))?;
    is(&f, "11/01/03/00000011", Some("0110"))?;
    let t = e(read_script_tree(&f))?;
    let want: Vec<TreeNode> = (1..=13)
        .map(TreeNode::Script)
        .chain([
            TreeNode::Separator(14),
            TreeNode::Folder {
                id: 15,
                end: Some(16),
                children: vec![TreeNode::Script(17)],
            },
        ])
        .collect();
    (t == want).then_some(()).ok_or(format!("{t:?}"))
}

fn t_snsv() -> R {
    let s = round(SNSV)?;
    let built = Step {
        number: 1,
        ..op(set_next_serial(fref(0x13), num(100)), "F77F3C53")
    };
    if e(encode_step(&built))?[..] != hex(SNSV)[..] {
        return Err(format!("constructor {}", x(&e(encode_step(&built))?)));
    }
    (s.code == 116 && s.field == Some(fref(0x13)))
        .then_some(())
        .ok_or(format!("{s:?}"))
}

/// Every entry read back and written again into a fresh file gives the
/// same `04` and `05` bytes; `replace_steps` with what was read changes
/// nothing.
fn t_roundtrip() -> R {
    let f = sc1()?;
    let all = e(read_scripts(&f))?;
    let mut g = f.clone();
    for s in all.values().filter(|s| s.kind() == Kind::Script) {
        e(replace_steps(
            &mut g,
            s.id,
            &s.steps,
            WHO,
            Layout::default(),
        ))?;
        let b: Vec<u8> = s
            .steps
            .iter()
            .map(encode_step)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("{e:?}"))?
            .concat();
        if x(&b) != steps_of(&f, s.id as u8)? {
            return Err(format!("{} 04", s.name));
        }
    }
    if g != f {
        return Err("replace_steps with the same steps changed the file".into());
    }
    let mut h = e(build_items(Header::new(0x1000), &[], Layout::default()))?;
    for s in all.values().filter(|s| s.kind() == Kind::Script) {
        let d = ScriptDef {
            name: s.name.clone(),
            in_menu: s.in_menu(),
            full_access: s.full_access(),
            steps: s.steps.clone(),
        };
        let id = e(create_script(&mut h, &d, None, WHO, Layout::default()))?;
        let dump = |file: &[u8], id: u32| -> Result<Vec<(FullKey, Vec<u8>)>, String> {
            let at = p(&format!("11/05/{id:02X}"));
            Ok(e(scan_items(file))?
                .into_iter()
                .filter(|(k, _)| k.full.starts_with(&at))
                .filter(|(k, _)| k.full.len() > 3)
                .filter(|(k, _)| matches!(k.full[3][..], [0x04] | [0x05] | [0xF0] | [0xF1]))
                .map(|(k, v)| (k.full[3..].to_vec(), v))
                .collect())
        };
        if dump(&f, s.id)? != dump(&h, id)? {
            return Err(format!("{} differs", s.name));
        }
    }
    Ok(())
}

/// add_steps numbers after `05/00`; a field reference that does not fit
/// is refused.
fn t_edits() -> R {
    let mut f = sc1()?;
    e(fmstore::scripts::add_steps(
        &mut f,
        1,
        &[commit_records(true)],
        WHO,
        Layout::default(),
    ))?;
    is(&f, "11/05/01/05/00", Some("010E"))?;
    let s = &e(read_scripts(&f))?[&1].steps;
    if s.iter().map(|s| s.number).collect::<Vec<_>>() != [13, 14] {
        return Err(format!("{s:?}"));
    }
    let far = FieldRef {
        occurrence: FND,
        field: 200,
    };
    if far.encode().is_err() {
        return Err("2-byte field key fits in 10 bytes".into());
    }
    let too = FieldRef {
        occurrence: FND,
        field: 20_000,
    };
    if too.encode().is_ok() {
        return Err("oversized reference accepted".into());
    }
    let mut g = sc1()?;
    match create_folder(&mut g, "s1", None, WHO, Layout::default()) {
        Err(_) => Ok(()),
        Ok(_) => Err("duplicate name accepted".into()),
    }
}

const ALL: &[(&str, fn() -> R)] = &[
    ("header", t_header),
    ("V01 zlearn", t_v01),
    ("V02 s1", t_v02),
    ("V03 s2", t_v03),
    ("V04 s3", t_v04),
    ("V05 s4", t_v05),
    ("V06 s5", t_v06),
    ("V07 s6", t_v07),
    ("V08 s7", t_v08),
    ("V09 s7b", t_v09),
    ("V10 s8", t_v10),
    ("V11 s9", t_v11),
    ("V12 s10", t_v12),
    ("V13 e0", t_v13),
    ("V14 separator", t_v14),
    ("V15 folder", t_v15),
    ("V16 folder end", t_v16),
    ("V17 inF", t_v17),
    ("scr SNSV", t_snsv),
    ("roundtrip", t_roundtrip),
    ("edits", t_edits),
];

fn check(id: &str) {
    match ALL.iter().find(|a| a.0.starts_with(id)).map(|a| a.1()) {
        Some(Ok(())) => {}
        Some(Err(m)) => panic!("{id}: {m}"),
        None => panic!("no vector {id}"),
    }
}

macro_rules! tests {
    ($($n:ident = $id:literal),*) => {$(
        #[test]
        fn $n() {
            check($id);
        }
    )*};
}

tests!(
    header = "header",
    v01 = "V01",
    v02 = "V02",
    v03 = "V03",
    v04 = "V04",
    v05 = "V05",
    v06 = "V06",
    v07 = "V07",
    v08 = "V08",
    v09 = "V09",
    v10 = "V10",
    v11 = "V11",
    v12 = "V12",
    v13 = "V13",
    v14 = "V14",
    v15 = "V15",
    v16 = "V16",
    v17 = "V17",
    snsv = "scr SNSV",
    roundtrip = "roundtrip",
    edits = "edits"
);

#[test]
fn scr01_summary() {
    let mut t = common::Tally::default();
    for (id, f) in ALL {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("FC count 0x36, header 08, catalog 19: not specified (🔸)");
    t.skip("bytes 4–5, 16–17 of steps: opaque, preserved only");
    t.report("SCR-01 storage");
}
