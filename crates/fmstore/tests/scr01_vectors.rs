//! SCR-01 v1.1 storage vectors: the catalog `11` of the test file `sc1`
//! (§3, 17 entries) rebuilt in memory through the API, each entry its own
//! test, the v1.1 `sc2` scripts (W19–W28), the `scr` Set Next Serial Value
//! sample, the header, the
//! display tree and round trips; `scr01_summary` prints them all
//! (`--nocapture`). Formula bytes are written from CAL-42a §2.3.
#![allow(clippy::panic, clippy::type_complexity)]

mod common;

use std::collections::BTreeMap;

use fmstore::header::Header;
use fmstore::scripts::{
    Calc, FieldRef, GoTo, Kind, ObjRef, SET_FIELD, ScriptDef, Step, TreeNode, commit_records,
    create_folder, create_script, create_separator, decode_ref, decode_steps, else_, encode_ref,
    encode_step, end_if, exit_script, go_to_layout, go_to_record, halt_script, if_, link_branches,
    perform_script, read_script_header, read_script_tree, read_scripts, replace_steps,
    set_error_capture, set_field, set_next_serial, set_variable,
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
    let mut leftovers = [0; 5];
    leftovers[..b.len()].copy_from_slice(&b);
    Step { leftovers, ..s }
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
    let mut disabled = op(set_field(fref(6), text_x()), "08B5279B7F");
    disabled.enabled = false;
    let defs = vec![
        script("zlearn", vec![zl]),
        script("s1", vec![op(set_field(fref(6), text_x()), "08B5279B7F")]),
        script("s2", vec![op(set_field(fref(7), num(5)), "08B5279B7F")]),
        script("s3", vec![op(go_to_record(GoTo::First), "5602")]),
        script("s4", vec![op(go_to_record(GoTo::Last), "5602")]),
        script("s5", vec![op(go_to_record(GoTo::ByCalc(num(3))), "5602")]),
        ScriptDef {
            in_menu: false,
            ..script("s6", vec![set_variable("$a", num(1), num(1))])
        },
        script("s7", vec![commit_records(false)]),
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

/// [`sc1`] with `s7` run with full access, set last: nothing can be
/// created once a script has the flag.
fn sc1_full_access() -> Result<Vec<u8>, String> {
    let on = 1u64.to_be_bytes().to_vec();
    with(
        &sc1()?,
        vec![
            (ItemKey::value(p("11/05/08/F1")), on.clone()),
            (ItemKey::value(p("11/01/07/08/F1")), on),
        ],
    )
}

/// `f` with `add` put in.
fn with(f: &[u8], add: Vec<(ItemKey, Vec<u8>)>) -> Result<Vec<u8>, String> {
    let mut m: BTreeMap<_, _> = e(scan_items(f))?.into_iter().collect();
    m.extend(add);
    let all: Vec<_> = m.into_iter().collect();
    e(build_items(Header::new(0x1000), &all, Layout::default()))
}

/// In a file where a script has the full-access flag, nothing is created,
/// and the steps can still be edited.
#[test]
fn nothing_is_created_beside_a_full_access_script() {
    let l = Layout::default();
    let f = sc1_full_access().unwrap_or_default();
    let mut g = f.clone();
    let refused = Err(fmstore::scripts::ScriptError::FullAccess);
    assert_eq!(
        create_script(&mut g, &script("new", vec![]), None, WHO, l),
        refused
    );
    assert_eq!(create_separator(&mut g, None, WHO, l), refused);
    assert!(create_folder(&mut g, "new", None, WHO, l).is_err());
    assert!(g == f, "nothing written");
    assert_eq!(replace_steps(&mut g, 1, &[halt_script()], WHO, l), Ok(()));
    // The flag is known even when a step does not read.
    let bad = (ItemKey::value(p("11/05/01/04")), hex("0201050100"));
    let g = with(&g, vec![bad]).unwrap_or_default();
    assert!(read_scripts(&g).is_err());
    let on = fmstore::scripts::full_access_scripts(&g);
    assert_eq!(on.map(Vec::from_iter), Ok(vec![8]));
}

/// What a step node holds that [`Step`] does not model (here the PDF
/// steps' key `00 0B`), a formula cut in pieces and a last record without
/// its trailing zeros: all come through an edit of another step.
#[test]
fn an_edit_keeps_what_the_other_steps_hold() -> R {
    let l = Layout::default();
    let mut f = e(build_items(Header::new(0x1000), &[], l))?;
    let long = Calc {
        source: vec![7; 2500],
        exec: vec![8; 2400],
    };
    let steps = vec![set_field(fref(6), long.clone()), halt_script()];
    let id = e(create_script(&mut f, &script("a", steps), None, WHO, l))?;
    // Cut as STO-03b does.
    is(&f, "11/05/01/05/01/0000/05/05/00", Some("000009C4"))?;
    is(&f, "11/05/01/05/01/0000/05/05", None)?;
    let k = "11/05/01/05/01/000B";
    let list = val(&f, "11/05/01/04")?.ok_or("no list")?;
    let mut f = with(
        &f,
        vec![
            (ItemKey::value(p(k)), vec![0, 0, 0, 1]),
            (ItemKey::value(p("11/05/01/04")), list[..50].to_vec()),
        ],
    )?;
    let mut steps = e(read_scripts(&f))?[&id].steps.clone();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].parts.len(), 1);
    steps.insert(1, set_error_capture(true));
    e(replace_steps(&mut f, id, &steps, WHO, l))?;
    is(&f, k, Some("00000001"))?;
    let s = &e(read_scripts(&f))?[&id].steps;
    assert_eq!(s[0].parts[&0].calc, Some(long));
    assert_eq!(s[2].code, steps[2].code);
    Ok(())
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
    let f = sc1_full_access()?;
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
    if s.reference != Some(ObjRef::Field(fref(6)))
        || s.code != 76
        || !s.enabled
        || s.repetition != 1
    {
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
    let f = sc1_full_access()?;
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
            "02010100 0000 0403D000010002010600 0000 0001 004C 00000000 4001",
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
        ..op(set_next_serial(fref(0x13), num(100)), "F77F3C537F")
    };
    if e(encode_step(&built))?[..] != hex(SNSV)[..] {
        return Err(format!("constructor {}", x(&e(encode_step(&built))?)));
    }
    (s.code == 116 && s.reference == Some(ObjRef::Field(fref(0x13))))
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

/// SCR-11 §2.6: bytes 0–3 are a length-prefixed number; the step node
/// key and `05/00` take the same form (`02 80 3B` = 187).
fn t_step_numbers() -> R {
    for (n, head) in [
        (127u16, "02017F00"),
        (128, "03028000"),
        (187, "0302803B"),
        (300, "030280AC"),
    ] {
        let st = Step {
            number: n,
            ..set_variable("$a", num(1), num(1))
        };
        let r = e(encode_step(&st))?;
        if hex(head) != r[..4] {
            return Err(format!("{n}: {:02X?}", &r[..4]));
        }
        if e(decode_steps(&r))?.first().map(|s| s.number) != Some(n) {
            return Err(format!("{n}: decode"));
        }
    }
    // A padded or overlong form is refused.
    for bad in ["03 01 05 00", "02 01 80 00", "02 01 05 01", "03 02 00 05"] {
        let mut r = e(encode_step(&halt_script()))?.to_vec();
        r[..4].copy_from_slice(&hex(bad));
        if decode_steps(&r).is_ok() {
            return Err(format!("{bad} accepted"));
        }
    }
    // A step without parts may have no number at all (older files, issue
    // #1): it reads as 0, a step the next save numbers.
    let mut r = e(encode_step(&halt_script()))?.to_vec();
    r[..6].copy_from_slice(&hex("00 00 00 00 00 55"));
    let s = e(decode_steps(&r))?.pop().ok_or("no step")?;
    if s.number != 0 || s.code != halt_script().code {
        return Err(format!("numberless step: {} {}", s.number, s.code));
    }
    let mut f = sc1()?;
    let steps: Vec<Step> = [127u16, 187, 300]
        .into_iter()
        .map(|n| Step {
            number: n,
            ..set_variable("$a", num(1), num(1))
        })
        .collect();
    e(replace_steps(&mut f, 1, &steps, WHO, Layout::default()))?;
    is(&f, "11/05/01/05/00", Some("02 80AC"))?;
    for k in ["7F", "803B", "80AC"] {
        if val(&f, &format!("11/05/01/05/{k}/D8"))?.is_none() {
            return Err(format!("node 05/{k}"));
        }
    }
    let back: Vec<u16> = e(read_scripts(&f))?[&1]
        .steps
        .iter()
        .map(|s| s.number)
        .collect();
    if back != [127, 187, 300] {
        return Err(format!("{back:?}"));
    }
    // LAY-02 v1.2: a long step list is cut like the object block. 40
    // steps = 1 120 bytes: `04/00` = the length, pieces of 1 000 and 120.
    let many = vec![halt_script(); 40];
    e(replace_steps(&mut f, 1, &many, WHO, Layout::default()))?;
    is(&f, "11/05/01/04/00", Some("00000460"))?;
    let sizes: Vec<usize> = ["01", "02", "03"]
        .iter()
        .map(|k| val(&f, &format!("11/05/01/04/{k}")).map(|v| v.map_or(0, |v| v.len())))
        .collect::<Result<_, _>>()?;
    if sizes != [1000, 120, 0] || val(&f, "11/05/01/04")?.is_some() {
        return Err(format!("pieces {sizes:?}"));
    }
    let n = e(read_scripts(&f))?[&1].steps.len();
    if n != 40 {
        return Err(format!("{n} steps read back"));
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
    if encode_ref(Some(ObjRef::Field(far)), 0).is_err() {
        return Err("2-byte field key fits in 10 bytes".into());
    }
    let too = FieldRef {
        occurrence: FND,
        field: 20_000,
    };
    if encode_ref(Some(ObjRef::Field(too)), 0).is_ok() {
        return Err("oversized reference accepted".into());
    }
    let mut g = sc1()?;
    match create_folder(&mut g, "s1", None, WHO, Layout::default()) {
        Err(_) => Ok(()),
        Ok(_) => Err("duplicate name accepted".into()),
    }
}

/// CAL-42a text constant (ASCII): `13`, count, bytes XOR `5A`, `00`.
fn text(t: &str) -> Calc {
    let b: Vec<u8> = [0x13, t.len() as u8]
        .into_iter()
        .chain(t.bytes().map(|c| c ^ 0x5A))
        .chain([0])
        .collect();
    Calc {
        source: b.clone(),
        exec: b,
    }
}

fn sv() -> Step {
    set_variable("$a", num(1), num(1))
}

/// `sc2` (v1.1): `sc1` plus ids 19–28; 18, 23 and 26 are not in the spec
/// and are filled with separators.
fn sc2() -> Result<Vec<u8>, String> {
    let mut f = sc1()?;
    let l = Layout::default();
    let mut cg = vec![sv(), if_(num(1)), perform_script(25, None), end_if()];
    link_branches(&mut cg);
    let plan: Vec<(u32, Option<ScriptDef>)> = vec![
        (18, None),
        (
            19,
            Some(script(
                "cB",
                vec![sv(), sv(), sv(), exit_script(Some(text("rB"))), sv()],
            )),
        ),
        (20, Some(script("cD", vec![sv(), halt_script(), sv()]))),
        (
            21,
            Some(script(
                "cA",
                vec![sv(), sv(), perform_script(19, Some(text("p1"))), sv()],
            )),
        ),
        (
            22,
            Some(script("cC", vec![sv(), perform_script(20, None), sv()])),
        ),
        (23, None),
        (24, Some(script("cF", vec![go_to_layout(1), sv()]))),
        (25, Some(script("cG", cg))),
        (26, None),
        (
            27,
            Some(script(
                "b1",
                vec![set_field(fref(6), text_x()), set_field(fref(6), text_x())],
            )),
        ),
        (28, Some(script("b2", vec![set_field(fref(6), text_x())]))),
    ];
    for (want, d) in plan {
        let id = match d {
            Some(d) => e(create_script(&mut f, &d, None, WHO, l))?,
            None => e(create_separator(&mut f, None, WHO, l))?,
        };
        if id != want {
            return Err(format!("id {id}, want {want}"));
        }
    }
    Ok(f)
}

/// Record `i` (from 0) of script `id` in `f`.
fn record(f: &[u8], id: u8, i: usize) -> Result<String, String> {
    let all = steps_of(f, id)?;
    all.get(i * 56..(i + 1) * 56)
        .map(String::from)
        .ok_or(format!("no record {i} in {id}"))
}

/// Record `i` of `id`: code, bytes 6–9, parameter and flags as `want`.
fn fields(f: &[u8], id: u8, i: usize, code: &str, b6: &str, param: &str, flags: &str) -> R {
    let r = record(f, id, i)?;
    let got = (&r[40..44], &r[12..20], &r[44..52], &r[52..56]);
    let want = (code, b6, param, flags);
    (got == want)
        .then_some(())
        .ok_or(format!("{id:02X}[{i}]: {got:?}, want {want:?}"))
}

fn t_w19() -> R {
    let f = sc2()?;
    fields(&f, 0x13, 3, "0067", "00000000", "00000000", "4000")?;
    is(&f, "11/05/13/05/04/0000/05/06", Some("1302281800"))?;
    is(&f, "11/05/13/05/04/0000/05/04", Some("0100"))
}

fn t_w20() -> R {
    fields(&sc2()?, 0x14, 1, "005A", "00000000", "00000000", "0000")
}

fn t_w21() -> R {
    let f = sc2()?;
    fields(&f, 0x15, 2, "0001", "02011300", "00000000", "4040")?;
    is(&f, "11/05/15/05/03/0000/05/06", Some("13022A6B00"))?;
    let b: [u8; 10] = hex("020113DE Z6").try_into().unwrap_or_default();
    let (r, left) = e(decode_ref(&b))?;
    (r == Some(ObjRef::Object(19)) && left == 0xDE && e(encode_ref(r, left))? == b)
        .then_some(())
        .ok_or(format!("02 01 13 DE: {r:?} {left:02X}"))
}

fn t_w22() -> R {
    let f = sc2()?;
    fields(&f, 0x16, 1, "0001", "02011400", "00000000", "0040")?;
    is(&f, "11/05/16/05/02/0000/05/06", None)?;
    let b: [u8; 10] = hex("020114F9 Z6").try_into().unwrap_or_default();
    let (r, left) = e(decode_ref(&b))?;
    (r == Some(ObjRef::Object(20)) && left == 0xF9 && e(encode_ref(r, left))? == b)
        .then_some(())
        .ok_or(format!("02 01 14 F9: {r:?}"))
}

fn t_w24() -> R {
    let f = sc2()?;
    fields(&f, 0x18, 0, "0006", "02010100", "00050000", "000A")?;
    let b: [u8; 10] = hex("020101F9 Z6").try_into().unwrap_or_default();
    let (r, left) = e(decode_ref(&b))?;
    (r == Some(ObjRef::Object(1)) && left == 0xF9 && e(encode_ref(r, left))? == b)
        .then_some(())
        .ok_or(format!("02 01 01 F9: {r:?}"))
}

fn t_w25() -> R {
    let f = sc2()?;
    fields(&f, 0x19, 1, "0044", "00000000", "00030000", "4000")?;
    fields(&f, 0x19, 2, "0001", "02011900", "00000000", "0040")?;
    fields(&f, 0x19, 3, "0046", "00000000", "00000000", "0000")
}

const B1_1: &str = "02010100 DE01 0403D000017F02010600 D86A 0001 004C 00000000 4001";
const B1_2: &str = "02010200 0000 0403D000010002010600 0000 0001 004C 00000000 4001";
const B2: &str = "02010100 F77F 0403D000017F02010600 D86A 0001 004C 00000000 4001";

fn t_w27() -> R {
    let s = round(B1_1)?;
    if s.leftovers != [0xDE, 0x01, 0xD8, 0x6A, 0x7F] {
        return Err(format!("leftovers {:?}", s.leftovers));
    }
    let s2 = round(B1_2)?;
    if s2.leftovers != [0; 5] || s2.reference != s.reference {
        return Err(format!("{s2:?}"));
    }
    // A writer's copy is FileMaker's second copy, byte for byte.
    let f = sc2()?;
    let want = x(&hex(B1_2));
    (record(&f, 0x1B, 1)? == want)
        .then_some(())
        .ok_or(format!("written {}", record(&f, 0x1B, 1)?))
}

fn t_w28() -> R {
    round(B2)?;
    let f = sc2()?;
    (record(&f, 0x1C, 0)? == x(&hex(&B1_2.replace("02010200", "02010100"))))
        .then_some(())
        .ok_or("b2 as written".into())
}

/// Set Error Capture [On]: code 86, parameter `0000 0003`, flags `0000`.
fn t_error_capture() -> R {
    let mut s = set_error_capture(true);
    s.number = 1;
    let want = x(&hex("02010100 Z16 0056 00000003 0000"));
    let got = x(&e(encode_step(&s))?);
    if got != want {
        return Err(format!("{got}, want {want}"));
    }
    let back = round(&want)?;
    (back.param2 == 3).then_some(()).ok_or("param2".into())
}

/// Each step node `05/<step>` holds a 16-byte `D8` (v1.1).
fn t_step_uid() -> R {
    let f = sc1()?;
    for path in [
        "11/05/01/05/0D/D8",
        "11/05/0A/05/01/D8",
        "11/05/0A/05/04/D8",
    ] {
        match val(&f, path)? {
            Some(v) if v.len() == 16 => {}
            v => return Err(format!("{path}: {v:?}")),
        }
    }
    is(&f, "11/05/0A/05/03/D8", None)?;
    let s = &e(read_scripts(&f))?[&1].steps[0];
    (s.uid.as_deref() == val(&f, "11/05/01/05/0D/D8")?.as_deref())
        .then_some(())
        .ok_or("uid not read".into())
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
    ("W19 cB Exit Script", t_w19),
    ("W20 cD Halt Script", t_w20),
    ("W21 cA Perform Script + parameter", t_w21),
    ("W22 cC Perform Script", t_w22),
    ("W24 cF Go to Layout", t_w24),
    ("W25 cG If without Else", t_w25),
    ("W27 b1 leftovers", t_w27),
    ("W28 b2", t_w28),
    ("Set Error Capture", t_error_capture),
    ("step D8", t_step_uid),
    ("SCR-11 §2.6 step numbers", t_step_numbers),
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
    edits = "edits",
    w19 = "W19",
    w20 = "W20",
    w21 = "W21",
    w22 = "W22",
    w24 = "W24",
    w25 = "W25",
    w27 = "W27",
    w28 = "W28",
    error_capture = "Set Error Capture",
    step_uid = "step D8",
    step_numbers = "SCR-11 §2.6 step numbers"
);

#[test]
fn scr01_summary() {
    let mut t = common::Tally::default();
    for (id, f) in ALL {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("FC count 0x36, header 08: not specified (🔸); catalog 19: out of scope");
    t.skip("sc2 ids 18, 23, 26: not in the spec, filled with separators");
    t.report("SCR-01 storage");
}

/// v1.2 §2.3.1, V1202: the Tasks starter solution's Set Field, with the
/// fillers `BE` (bytes 4, 5, 15) and `BF EF` (bytes 16–17), is Set Field
/// [occurrence `D00004`, field 11].
#[test]
fn v1202_fillers_are_not_checked() {
    let r = hex("02011700BEBE0403D000047F02010BBEBFEF0001004C000000004001");
    let s = decode_steps(&r).unwrap_or_default();
    let Some(st) = s.first() else {
        panic!("not decoded")
    };
    let want = ObjRef::Field(FieldRef {
        occurrence: 1_065_092,
        field: 11,
    });
    assert_eq!(st.reference, Some(want));
    assert_eq!((st.code, st.number, st.repetition), (SET_FIELD, 23, 1));
    // Written back, the fillers after the reference are zeros.
    let back = encode_step(st).unwrap_or([0; 28]);
    assert_eq!(x(&back[6..16]), "0403D000047F02010B00");
}

/// v1.2 §2.3.1, V1201: the references of `st1` (fields 19, 128, 158;
/// scripts 127, 128, 141; Go to Field 158), fillers `FB` and `00`.
#[test]
fn v1201_references() {
    let field = |n| {
        Some(ObjRef::Field(FieldRef {
            occurrence: 1_065_089,
            field: n,
        }))
    };
    for (b, want) in [
        ("0403D000017F02011300", field(19)),
        ("0403D000017F03028000", field(128)),
        ("0403D000017F0302801E", field(158)),
        ("02017FFB000000000000", Some(ObjRef::Object(127))),
        ("03028000000000000000", Some(ObjRef::Object(128))),
        ("0302800D000000000000", Some(ObjRef::Object(141))),
        ("0403D00001000302801E", field(158)),
        // Fillers that look like one after a script: still a script.
        ("02011300020106000000", Some(ObjRef::Object(19))),
        // Fillers that do not form an identifier after a script.
        ("020113BEBFEF00000000", Some(ObjRef::Object(19))),
    ] {
        let a: [u8; 10] = hex(b).try_into().unwrap_or_default();
        assert_eq!(decode_ref(&a).map(|r| r.0), Ok(want), "{b}");
    }
}

/// v1.2 §2.3, V1203: the step numbers are kept in the record order
/// given (5, 1, 3, 4), and `05/00` is the highest.
#[test]
fn v1203_step_numbers_kept() {
    let mut f = sc1().unwrap_or_default();
    let steps: Vec<Step> = [5u16, 1, 3, 4]
        .into_iter()
        .map(|n| Step {
            number: n,
            ..set_variable("$a", num(1), num(1))
        })
        .collect();
    assert_eq!(
        replace_steps(&mut f, 1, &steps, WHO, Layout::default()),
        Ok(())
    );
    let back: Vec<u16> = read_scripts(&f).unwrap_or_default()[&1]
        .steps
        .iter()
        .map(|s| s.number)
        .collect();
    assert_eq!(back, [5, 1, 3, 4]);
    assert_eq!(is(&f, "11/05/01/05/00", Some("01 0D")), Ok(()));
}

/// SCR-D8 R4: what follows a missing reference is not checked, and a last
/// record may be cut anywhere: the script still reads.
#[test]
fn fillers_and_a_short_last_record_do_not_stop_the_reader() {
    let whole = "0201010000000001010000000000000000000001005D000000000000";
    let mut r = hex(whole);
    r.extend(hex("02010200000000FBEF"));
    let s = decode_steps(&r).unwrap_or_default();
    assert_eq!(s.len(), 2);
    assert!(s.iter().all(|s| s.reference.is_none()));
    assert_eq!((s[0].code, s[1].number), (93, 2));
    // A number from 16 512 on (R5) takes byte 4.
    let mut far = hex(whole);
    far[..9].copy_from_slice(&hex("0403C0000500000000"));
    let s = decode_steps(&far).unwrap_or_default();
    assert_eq!(s.first().map(|s| s.number), Some(16_517));
    assert_eq!(
        s.first().map(encode_step),
        Some(Ok(far.try_into().unwrap_or([0; 28])))
    );
}

/// SCR-15 §2.4: three requests are numbered `0E`, not as two; requests
/// that do not read are written back as they were.
#[test]
fn requests_are_counted_and_kept() {
    use fmstore::tree::{build_items, scan_items};
    let mut f = sc1().unwrap_or_default();
    let mut s = set_variable("$a", num(1), num(1));
    s.requests = Some(vec![Default::default(); 3]);
    let w = |f: &mut Vec<u8>, s: &[Step]| replace_steps(f, 1, s, WHO, Layout::default());
    assert_eq!(w(&mut f, &[s]), Ok(()));
    let at = |k: &fmstore::tree::ItemKey, end: &[u8]| {
        k.full.len() == 8 && k.full[5] == [6] && k.full[6..].concat() == end
    };
    let mut m = scan_items(&f).unwrap_or_default();
    let count = m.iter().find(|(k, _)| at(k, &[5, 0]));
    assert_eq!(count.map(|(_, v)| v.clone()), Some(vec![0, 0, 0, 0x0E]));
    // Without their number they do not read.
    m.retain(|(k, _)| !at(k, &[6, 0]));
    let header = fmstore::header::Header::new(0x1000);
    let mut f = build_items(header, &m, Layout::default()).unwrap_or_default();
    let steps = read_scripts(&f).unwrap_or_default()[&1].steps.clone();
    assert_eq!(steps[0].requests, None);
    let under = |f: &[u8]| {
        let mut m = scan_items(f).unwrap_or_default();
        m.retain(|(k, _)| k.full.len() > 5 && k.full[5] == [6]);
        m
    };
    let before = under(&f);
    assert!(!before.is_empty());
    let more = [steps[0].clone(), set_variable("$b", num(1), num(1))];
    assert_eq!(w(&mut f, &more), Ok(()));
    assert_eq!(under(&f), before);
}
