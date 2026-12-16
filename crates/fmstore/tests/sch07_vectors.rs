//! SCH-07 v1.0 storage vectors: the catalog `10` of the test file `cf`
//! rebuilt in memory through the API (session 1: five functions; session
//! 2: G01–G04), checked against the §2.1 and §3 bytes, each vector its own
//! test, and `sch07_summary` printing them all (`--nocapture`). The
//! formula forms are the spec's bytes; their meaning is `fmformula`'s.
#![allow(clippy::panic, clippy::type_complexity)]

mod common;

use std::collections::BTreeMap;

use fmstore::customfunctions::{
    CfDef, create_custom_function, delete_custom_function, encode_param_count, parse_param_count,
    read_custom_function_header, read_custom_functions, update_custom_function,
};
use fmstore::header::Header;
use fmstore::stream::FullKey;
use fmstore::tables::Author;
use fmstore::text::{decode_text, encode_text};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::{Layout, check_layout};

type R = Result<(), String>;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

fn e<T, E: std::fmt::Debug>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{e:?}"))
}

/// Hex with any spacing; `N<k>` the `06` number constant `k`, `_` the
/// `05` space token.
fn hex(s: &str) -> Vec<u8> {
    let mut h = String::new();
    for w in s.split_whitespace() {
        if let Some(k) = w.strip_prefix('N') {
            let k: u32 = k.parse().unwrap_or(0);
            h += &format!("1002 0001 0010 {k:08X} 00000000 00000000");
        } else if w == "_" {
            h += "0C13017A00";
        } else {
            h += w;
        }
    }
    let h: String = h.chars().filter(|c| !c.is_whitespace()).collect();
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

const CFB_SRC: &str = "0B01220000 _ 50 _ 13017700 _ 50 _ 0B01230000";
const CFB_EXEC: &str = "50 50 180000 13017700 180001";
const CFR_EXEC: &str = "4B 42 180000 N0 N0 25 180000 1B 0001 14020103 26 180000 N1";

fn def(name: &str, params: &[&str], source: &str, exec: &str, all: bool) -> CfDef {
    CfDef {
        name: name.into(),
        params: params.iter().map(|p| p.to_string()).collect(),
        source: hex(source),
        exec: hex(exec),
        all_accounts: all,
    }
}

/// The five functions of session 1, in creation order (§3).
fn session1_defs() -> Vec<CfDef> {
    vec![
        def("cfA", &[], "", "25 N1 N2", true),
        def("cfB", &["x", "y"], CFB_SRC, CFB_EXEC, false),
        def("cfR", &["n"], "", CFR_EXEC, true),
        def("cfC", &[], "", "27 1B 0000 14020101 N10", true),
        def("Écho", &["élément"], "", "180000", true),
    ]
}

fn session1() -> Result<Vec<u8>, String> {
    let mut f = e(build_items(Header::new(0x1000), &[], Layout::default()))?;
    for (i, d) in session1_defs().iter().enumerate() {
        let id = e(create_custom_function(&mut f, d, WHO, Layout::default()))?;
        if id != i as u32 + 1 {
            return Err(format!("{} got id {id}", d.name));
        }
    }
    Ok(f)
}

/// Session 2: G01 rename, G02 availability, G03 parameter, G04 create /
/// delete / create.
fn session2() -> Result<Vec<u8>, String> {
    let mut f = session1()?;
    let l = Layout::default();
    let fs = e(read_custom_functions(&f))?;
    let get = |id: u32| fs.get(&id).map(|f| f.def.clone()).ok_or("missing");
    let mut a = e(get(1))?;
    a.name = "cfZ".into();
    e(update_custom_function(&mut f, 1, &a, WHO, l))?;
    a.all_accounts = false;
    e(update_custom_function(&mut f, 1, &a, WHO, l))?;
    let mut b = e(get(2))?;
    b.params[0] = "p".into();
    b.source = hex("0B012A0000 _ 50 _ 13017700 _ 50 _ 0B01230000");
    e(update_custom_function(&mut f, 2, &b, WHO, l))?;
    let d = def("cfD", &[], "", "1C 0002 14020102 13013800 13013B00", true);
    let id_d = e(create_custom_function(&mut f, &d, WHO, l))?;
    e(delete_custom_function(&mut f, 4, WHO, l))?;
    let id_e = e(create_custom_function(
        &mut f,
        &def("cfE", &[], "", "13013F00", true),
        WHO,
        l,
    ))?;
    if (id_d, id_e) != (6, 7) {
        return Err(format!("cfD = {id_d}, cfE = {id_e}"));
    }
    let v = e(check_layout(&f))?;
    if !v.is_empty() {
        return Err(format!("layout: {v:?}"));
    }
    Ok(f)
}

// ---------------------------------------------------------------- vectors

/// §1 / §2.1 text and value samples: `cfA` = `39 3C 1B`, `x;y` =
/// `22 61 23`, `élément` = `B336B3373F342E`, `20` = `02 0002`.
fn t_encodings() -> R {
    for (t, h) in [
        ("cfA", "393C1B"),
        ("cfZ", "393C00"),
        ("x;y", "226123"),
        ("p;y", "2A6123"),
        ("n", "34"),
        ("élément", "B336B3373F342E"),
    ] {
        if x(&encode_text(t)) != h || e(decode_text(&hex(h)))? != t {
            return Err(format!("{t} ≠ {h}"));
        }
    }
    for (n, h) in [(0, "020000"), (1, "020001"), (2, "020002")] {
        if x(&encode_param_count(n)) != h || parse_param_count(&hex(h)) != Some(n) {
            return Err(format!("count {n} ≠ {h}"));
        }
    }
    Ok(())
}

/// §2.1 header after session 1: `00` = `01 05`, `04` = 5, `cfA` in the
/// name index under `123D 12A3 120F 000000`, `03`, `07/01/10`, `20`.
fn t_header() -> R {
    let f = session1()?;
    is(&f, "10/01/00", Some("0105"))?;
    is(&f, "10/01/04", Some("00000005"))?;
    is(&f, "10/01/01/123D12A3120F000000", Some("0101"))?;
    is(&f, "10/01/03/00000001", Some("0101"))?;
    is(&f, "10/01/03/00000005", Some("0105"))?;
    is(&f, "10/01/07/01/10", Some("393C1B"))?;
    is(&f, "10/01/20", Some("01"))?;
    let h = e(read_custom_function_header(&f))?;
    if h.last_id != Some(5) || h.count != 5 || h.names.get(&5).map(String::as_str) != Some("Écho")
    {
        return Err(format!("{h:?}"));
    }
    Ok(())
}

/// §3 table, session 1 (ids 1–5): `10`, `20`, `21`, `23/06`, `24`.
fn t_table() -> R {
    let f = session1()?;
    let rows: [(u8, &str, &str, Option<&str>, &str, &str); 5] = [
        (1, "393C1B", "020000", None, "25 N1 N2", "01"),
        (2, "393C18", "020002", Some("226123"), CFB_EXEC, "00"),
        (3, "393C08", "020001", Some("34"), CFR_EXEC, "01"),
        (4, "393C19", "020000", None, "27 1B 0000 14020101 N10", "01"),
        (
            5,
            &x(&encode_text("Écho")),
            "020001",
            Some("B336B3373F342E"),
            "180000",
            "01",
        ),
    ];
    for (id, name, count, params, exec, avail) in rows {
        let at = format!("10/05/{id:02X}");
        is(&f, &format!("{at}/10"), Some(name))?;
        is(&f, &format!("{at}/20"), Some(count))?;
        is(&f, &format!("{at}/21"), params)?;
        is(&f, &format!("{at}/23/06"), Some(&x(&hex(exec))))?;
        is(&f, &format!("{at}/24"), Some(avail))?;
    }
    is(&f, "10/05/02/23/05", Some(&x(&hex(CFB_SRC))))?;
    let fs = e(read_custom_functions(&f))?;
    let got: Vec<CfDef> = fs.into_values().map(|f| f.def).collect();
    match got == session1_defs() {
        true => Ok(()),
        false => Err(format!("read back {got:?}")),
    }
}

/// G01: `cfA` → `cfZ`: `10` in the entry and in `07` = `39 3C 00`, the
/// name index key `123D 12A3 14AD 000000`, id still 1.
fn t_g01() -> R {
    let f = session2()?;
    is(&f, "10/05/01/10", Some("393C00"))?;
    is(&f, "10/01/07/01/10", Some("393C00"))?;
    is(&f, "10/01/01/123D12A314AD000000", Some("0101"))?;
    is(&f, "10/01/01/123D12A3120F000000", None)?;
    is(&f, "10/01/03/00000001", Some("0101"))
}

/// G02: `cfZ` « full access only »: `24` = `00`.
fn t_g02() -> R {
    is(&session2()?, "10/05/01/24", Some("00"))
}

/// G03: parameter `x` → `p`: `21` = `2A 61 23`, `05` starts
/// `0B 01 2A 00 00`, `06` and `20` unchanged.
fn t_g03() -> R {
    let (a, b) = (session1()?, session2()?);
    is(&b, "10/05/02/21", Some("2A6123"))?;
    let src = val(&b, "10/05/02/23/05")?.unwrap_or_default();
    if !src.starts_with(&hex("0B012A0000")) {
        return Err(format!("05 = {}", x(&src)));
    }
    for k in ["10", "20", "23/06", "24"] {
        let path = format!("10/05/02/{k}");
        if val(&a, &path)? != val(&b, &path)? {
            return Err(format!("{path} changed"));
        }
    }
    Ok(())
}

/// G04: `cfD` = 6, `cfE` = 7, `10/05/04` and its index entries removed,
/// `00` = `01 07`, `04` = 6.
fn t_g04() -> R {
    let f = session2()?;
    is(&f, "10/01/00", Some("0107"))?;
    is(&f, "10/01/04", Some("00000006"))?;
    is(&f, "10/05/04/10", None)?;
    is(&f, "10/01/03/00000004", None)?;
    is(&f, "10/01/07/04/10", None)?;
    let h = e(read_custom_function_header(&f))?;
    if h.by_name.values().any(|&i| i == 4) || h.names.contains_key(&4) {
        return Err("cfC still indexed".into());
    }
    is(&f, "10/05/06/23/06", Some("1C0002140201021301380013013B00"))?;
    is(&f, "10/05/07/23/06", Some("13013F00"))?;
    let ids: Vec<u32> = e(read_custom_functions(&f))?.into_keys().collect();
    match ids == [1, 2, 3, 5, 6, 7] {
        true => Ok(()),
        false => Err(format!("ids {ids:?}")),
    }
}

/// Every entry read back re-creates the same bytes in a fresh file.
fn t_roundtrip() -> R {
    let f = session2()?;
    let mut g = e(build_items(Header::new(0x1000), &[], Layout::default()))?;
    for cf in e(read_custom_functions(&f))?.values() {
        e(create_custom_function(
            &mut g,
            &cf.def,
            WHO,
            Layout::default(),
        ))?;
    }
    let (a, b) = (e(read_custom_functions(&f))?, e(read_custom_functions(&g))?);
    for ((_, x1), (_, x2)) in a.iter().zip(&b) {
        let at = |id: u32, k: &str| format!("10/05/{id:02X}/{k}");
        for k in ["10", "20", "21", "23/05", "23/06", "24"] {
            if val(&f, &at(x1.id, k))? != val(&g, &at(x2.id, k))? {
                return Err(format!("{} {k}", x1.def.name));
            }
        }
    }
    Ok(())
}

const ALL: &[(&str, fn() -> R)] = &[
    ("encodings", t_encodings),
    ("header", t_header),
    ("table", t_table),
    ("G01", t_g01),
    ("G02", t_g02),
    ("G03", t_g03),
    ("G04", t_g04),
    ("roundtrip", t_roundtrip),
];

fn check(id: &str) {
    match ALL.iter().find(|a| a.0 == id).map(|a| a.1()) {
        Some(Ok(())) => {}
        Some(Err(m)) => panic!("{id}: {m}"),
        None => panic!("no vector {id}"),
    }
}

#[test]
fn encodings() {
    check("encodings");
}
#[test]
fn header() {
    check("header");
}
#[test]
fn table() {
    check("table");
}
#[test]
fn g01() {
    check("G01");
}
#[test]
fn g02() {
    check("G02");
}
#[test]
fn g03() {
    check("G03");
}
#[test]
fn g04() {
    check("G04");
}
#[test]
fn roundtrip() {
    check("roundtrip");
}

#[test]
fn sch07_summary() {
    let mut t = common::Tally::default();
    for (id, f) in ALL {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("G05: the callers' bytes, in fmformula's sch07_vectors");
    t.skip("K01–K11: evaluation, in cal01's and fmformula's sch07 tests");
    t.report("SCH-07 storage");
}

/// A formula longer than 1000 bytes is stored cut in pieces (`23/05/00`
/// the length, then `01`, `02`…) and reads back whole (issue #1: such a
/// function read as empty).
#[test]
fn long_formula_is_cut_and_read_back() {
    let run = || -> R {
        let mut f = e(build_items(Header::new(0x1000), &[], Layout::default()))?;
        let source: Vec<u8> = (0..1619u32).map(|i| (i % 251) as u8).collect();
        let long = CfDef {
            source: source.clone(),
            ..def("Long", &["a"], "", "25 N1 N2", true)
        };
        let id = e(create_custom_function(
            &mut f,
            &long,
            WHO,
            Layout::default(),
        ))?;
        is(&f, "10/05/01/23/05/00", Some("00000653"))?;
        let back = e(read_custom_functions(&f))?;
        let d = &back.get(&id).ok_or("missing")?.def;
        if d.source != source || d.exec != hex("25 N1 N2") {
            return Err(format!("read back {} bytes", d.source.len()));
        }
        Ok(())
    };
    if let Err(m) = run() {
        panic!("{m}");
    }
}
