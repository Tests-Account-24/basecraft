//! REC-02 v1.1 vectors (§3: G01–G23, P01–P04, H03–H11, the three `t/08`
//! dumps and the field definitions), replayed on a synthetic copy of the `glb` file:
//! table `fnd` with records 1–50 (ids 51–68 deleted, so the next is 69),
//! fields `id` (6), `t` (7), the globals `gT` 13, `gN` 14, `gR` 15 (3
//! repetitions), `gD` 16, and the calculations `kG` 17 / `kL` 18.
//! `kG` and `kL` are evaluated here from their formulas; `kL`'s related
//! records come from [`fmstore::relations::related`], over the table data
//! as the window sees it ([`Browse::relation_view`]). Record 5's `t` is
//! `marié` (H07). A `…` in an expected
//! line stands for any text, as in the spec. Run with `--nocapture` for the
//! summaries.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use cal02::Locale;
use common::Tally;
use fmfind::{FieldType, FindError, Language, MemTable, Request, Scope, find};
use fmstore::fields::{DataType, Kind, NewField, create_calc_field, create_field};
use fmstore::header::Header;
use fmstore::options::Options;
use fmstore::record::Record;
use fmstore::records::{
    Browse, FieldInfo, create_record, delete_record, read_global_rep, record_ids,
};
use fmstore::relations::{Criterion, Op, RelDef, TableData, related, table_data};
use fmstore::stream::FullKey;
use fmstore::tables::{Author, create_table};
use fmstore::tree::{ItemKey, ItemKind, build_items, scan_items};
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
const ID: u16 = 6;
const TXT: u16 = 7;
const GT: u16 = 13;
const GN: u16 = 14;
const GR: u16 = 15;
const GD: u16 = 16;
const KG: u16 = 17;
const KL: u16 = 18;
/// Occurrences `fnd`, `H` (`fnd::gN = H::id`), `K` (`fnd::id = K::gN`),
/// and v1.1's `P` (`fnd::id ≠ P::gN`), `Q` (`fnd::id < Q::gN`).
const FND: u32 = 1;
const H: u32 = 2;
const K: u32 = 3;
const P: u32 = 4;
const Q: u32 = 5;
const L: Locale = Locale::FR_FR;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

/// STO-04 §2.3: ASCII text is stored as itself XOR 5A.
fn enc(s: &str) -> Vec<u8> {
    s.bytes().map(|b| b ^ 0x5A).collect()
}

/// The value items under `8001/08`: relative key → bytes.
fn dump(f: &[u8]) -> BTreeMap<FullKey, Vec<u8>> {
    let pre: FullKey = vec![vec![0x80, 0x01], vec![0x08]];
    ok(scan_items(f))
        .into_iter()
        .filter(|(k, _)| k.kind == ItemKind::Value && k.full.starts_with(&pre))
        .map(|(k, v)| (k.full[2..].to_vec(), v))
        .collect()
}

fn expected_dump(kv: &[(&[u8], &str)]) -> BTreeMap<FullKey, Vec<u8>> {
    kv.iter().map(|(k, v)| (vec![k.to_vec()], enc(v))).collect()
}

/// `expected`, where `…` matches any text, against `got`.
fn fits(expected: &str, got: &str) -> bool {
    let parts: Vec<&str> = expected.split('…').collect();
    let mut rest = got;
    for (i, p) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(p) else {
                return false;
            };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(p);
        } else {
            let Some(at) = rest.find(p) else { return false };
            rest = &rest[at + p.len()..];
        }
    }
    rest.is_empty()
}

/// Definition word W4 (bytes 8–9) and the repetitions (last word) of `f`.
fn w4_reps(f: &[u8], field: u16) -> (u16, u16) {
    let key = ItemKey::value(vec![
        vec![0x80, 0x01],
        vec![0x03],
        vec![0x05],
        vec![field as u8],
        vec![0x02],
    ]);
    let items: BTreeMap<_, _> = ok(scan_items(f)).into_iter().collect();
    let d = items.get(&key).cloned().unwrap_or_default();
    if d.len() != 26 {
        return (0xFFFF, 0);
    }
    (
        u16::from_be_bytes([d[8], d[9]]),
        u16::from_be_bytes([d[24], d[25]]),
    )
}

fn rec(vals: &[(u16, &str)]) -> Record {
    let mut r = Record::default();
    for &(f, t) in vals {
        r.fields.entry(f).or_default().insert(1, t.to_string());
    }
    r
}

/// The `glb` file before any global value.
fn glb() -> Vec<u8> {
    let lay = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], lay));
    ok(create_table(&mut f, "fnd", WHO, lay));
    let std = |ty| NewField::standard(ty);
    let mut add = |name: &str, spec: NewField, refs: Option<&[u32]>| -> u32 {
        match refs {
            Some(r) => ok(create_calc_field(&mut f, T, name, &spec, r, WHO, lay)).0,
            None => ok(create_field(&mut f, T, name, &spec, WHO, lay)).0,
        }
    };
    assert_eq!(add("id", std(DataType::Number), None), u32::from(ID));
    assert_eq!(add("t", std(DataType::Text), None), u32::from(TXT));
    for i in 8..=12 {
        add(&format!("x{i}"), std(DataType::Text), None);
    }
    let global = |ty, reps| NewField {
        repetitions: reps,
        options: Options::PLAIN.with_global(true),
        ..std(ty)
    };
    assert_eq!(add("gT", global(DataType::Text, 1), None), u32::from(GT));
    add("gN", global(DataType::Number, 1), None);
    add("gR", global(DataType::Text, 3), None);
    add("gD", global(DataType::Date, 1), None);
    let calc = |o: Options| NewField {
        kind: Kind::Calculation,
        options: o,
        ..std(DataType::Text)
    };
    // kG = gT & "!", asked stored; kL asked « Non mémorisé » (W4 000A as
    // FileMaker wrote it).
    assert_eq!(
        add(
            "kG",
            calc(Options::PLAIN.with_skip_if_refs_empty(true)),
            Some(&[u32::from(GT)])
        ),
        u32::from(KG)
    );
    let mut lo = Options::PLAIN;
    lo.0[3] = 0x000A;
    add("kL", calc(lo), Some(&[]));
    let info = ok(FieldInfo::from_catalog(&f, T));
    for i in 1..=68u32 {
        let t = match i {
            3 => "jean-pierre Martin".to_string(),
            5 => "marié".to_string(),
            _ => format!("nom {i}"),
        };

        ok(create_record(
            &mut f,
            T,
            &rec(&[(ID, &i.to_string()), (TXT, &t)]),
            &info,
            lay,
        ));
    }
    for i in 51..=68 {
        ok(delete_record(&mut f, T, i, lay));
    }
    f
}

/// The Data Viewer line of §3 for the record `b` shows.
fn line(f: &[u8], b: &Browse) -> String {
    let found = ok(record_ids(f, T));
    let n = found.iter().position(|&i| i == b.id).map_or(0, |p| p + 1);
    let g = |fl: u16, rep: u16| ok(read_global_rep(f, T, fl, rep)).unwrap_or_default();
    let gt = g(GT, 1);
    // kG = gT & "!", not evaluated when gT is empty (P02).
    let kg = if gt.is_empty() {
        String::new()
    } else {
        format!("{gt}!")
    };
    let (list, count, ..) = rels(f, b);
    format!(
        "{}|{}/{}|id={}|gT={}|gN={}|gR={},{},{}|gD={}|kG={}|kL={}|{}",
        b.open_state(),
        n,
        found.len(),
        b.id,
        gt,
        g(GN, 1),
        g(GR, 1),
        g(GR, 2),
        g(GR, 3),
        g(GD, 1),
        kg,
        list,
        count
    )
}

/// From the record `b` shows: `List ( H::t )`, `Count ( K::id )`,
/// `Count ( P::id )`, `Count ( Q::id )`, `Count ( H::id )`, with the
/// globals as the window's relationships see them.
fn rels(f: &[u8], b: &Browse) -> (String, usize, usize, usize, usize) {
    let mut data: TableData = ok(table_data(f, T));
    b.relation_view(&mut data);
    let mut src = ok(b.record(f));
    src.other.clear();
    let map = BTreeMap::from([(FND, &data), (H, &data), (K, &data), (P, &data), (Q, &data)]);
    let crit = |op: Op, a: u16, b: u16| {
        vec![Criterion {
            op,
            field1: u32::from(a),
            field2: u32::from(b),
        }]
    };
    let field_of = |id: u32, fl: u16| {
        data.records
            .iter()
            .find(|x| x.0 == id)
            .and_then(|x| x.1.fields.get(&fl)?.get(&1).cloned())
            .unwrap_or_default()
    };
    let to =
        |occ: u32, c| related(&RelDef::new(FND, occ, c), FND, &src, &map, &L).unwrap_or_default();
    let count = |ids: Vec<u32>| ids.iter().filter(|&&i| !field_of(i, ID).is_empty()).count();
    let hs = to(H, crit(Op::Eq, GN, ID));
    let list: Vec<String> = hs
        .iter()
        .map(|&i| field_of(i, TXT))
        .filter(|s| !s.is_empty())
        .collect();
    (
        list.join("\n"),
        count(to(K, crit(Op::Eq, ID, GN))),
        count(to(P, crit(Op::Ne, ID, GN))),
        count(to(Q, crit(Op::Lt, ID, GN))),
        count(hs),
    )
}

/// The v1.1 probe: `id=… gN=… kL=… kM=… H=… open=…`.
fn h_line(f: &[u8], b: &Browse) -> String {
    let (list, k, p, q, h) = rels(f, b);
    let gn = ok(read_global_rep(f, T, GN, 1)).unwrap_or_default();
    format!(
        "id={} gN={gn} kL={list}|{k} kM={p}|{q} H={h} open={}",
        b.id,
        b.open_state()
    )
}

/// No record node holds a value for a global field or for `kG`.
fn no_record_values(f: &[u8]) -> bool {
    ok(scan_items(f)).into_iter().all(|(k, _)| {
        !(k.full.len() >= 4
            && k.full[..2] == [vec![0x80, 0x01], vec![0x05]]
            && matches!(k.full[3].first(), Some(&x) if (13..=17).contains(&x)))
    })
}

#[test]
fn rec02_vectors() {
    let lay = Layout::default();
    let mut st = Tally::default(); // §2.1 storage and the dumps
    let mut se = Tally::default(); // §2.2–2.3 record state, persistence
    let mut sc = Tally::default(); // §2.4 calculations, definitions
    let mut sr = Tally::default(); // §2.5 relationships
    let mut sf = Tally::default(); // §2.6 find

    let mut f = glb();
    let info = ok(FieldInfo::from_catalog(&f, T));
    let a = dump(&f);
    st.check("glb_a", a.is_empty(), || format!("{a:02X?}"));

    // Definitions (§3).
    let defs = [
        (GT, (1, 1)),
        (GN, (1, 1)),
        (GD, (1, 1)),
        (GR, (1, 3)),
        (KG, (2, 1)),
        (KL, (0x000A, 1)),
    ];
    for (fl, want) in defs {
        let got = w4_reps(&f, fl);
        sc.check(&format!("W4 field {fl}"), got == want, || {
            format!("{got:04X?}")
        });
    }

    // Each step: (id, tally, expected line) after the action.
    let mut b = Browse::go(T, 11);
    let step = |t: &mut Tally, id: &str, f: &[u8], b: &Browse, want: &str| {
        let got = line(f, b);
        t.check(id, fits(want, &got), || format!("got {got}"));
    };
    step(
        &mut sr,
        "G01",
        &f,
        &b,
        "0|11/50|id=11|gT=|gN=|gR=,,|gD=|kG=|kL=|50",
    );
    b = Browse::go(T, 1);
    step(
        &mut se,
        "G02",
        &f,
        &b,
        "0|1/50|id=1|gT=|gN=|gR=,,|gD=|kG=|kL=|50",
    );
    ok(b.type_value(&mut f, &info, GT, 1, "alpha", lay));
    step(
        &mut se,
        "G03",
        &f,
        &b,
        "0|1/50|id=1|gT=alpha|…|kG=alpha!|kL=|50",
    );
    ok(b.commit(&mut f, lay));
    step(
        &mut se,
        "G04",
        &f,
        &b,
        "0|1/50|id=1|gT=alpha|…|kG=alpha!|kL=|50",
    );
    b = Browse::go(T, 7);
    step(
        &mut se,
        "G05",
        &f,
        &b,
        "0|7/50|id=7|gT=alpha|gN=|…|kG=alpha!|kL=|50",
    );
    ok(b.type_value(&mut f, &info, GN, 1, "3", lay));
    // G06: the relationship still uses the old (empty) gN until the field
    // is exited (v1.1 §2.2).
    step(&mut se, "G06", &f, &b, "0|7/50|id=7|gT=alpha|gN=3|…|kL=|50");
    ok(b.commit(&mut f, lay));
    step(&mut sr, "G07", &f, &b, "…|gN=3|…|kL=jean-pierre Martin|50");
    ok(b.type_value(&mut f, &info, GD, 1, "05/03/2026", lay));
    step(&mut se, "G08", &f, &b, "0|…|gD=05/03/2026|…");
    ok(b.commit(&mut f, lay)); // G09
    for (i, (txt, want)) in [("r1", "r1,,"), ("r2", "r1,r2,"), ("r3", "r1,r2,r3")]
        .into_iter()
        .enumerate()
    {
        ok(b.type_value(&mut f, &info, GR, i as u16 + 1, txt, lay));
        step(
            &mut se,
            &format!("G{}", 10 + i),
            &f,
            &b,
            &format!("0|…|gR={want}|…"),
        );
    }
    ok(b.commit(&mut f, lay));
    let full = "gT=alpha|gN=3|gR=r1,r2,r3|gD=05/03/2026|kG=alpha!|kL=jean-pierre Martin";
    step(&mut se, "G13", &f, &b, &format!("0|7/50|id=7|{full}|50"));
    let id = ok(create_record(&mut f, T, &rec(&[(ID, "69")]), &info, lay));
    b = Browse::created(T, id);
    step(&mut se, "G14", &f, &b, &format!("1|51/51|id=69|{full}|51"));
    ok(b.commit(&mut f, lay));
    step(&mut se, "G15", &f, &b, "0|51/51|id=69|…|51");
    b = Browse::go(T, 7);
    step(
        &mut sr,
        "G16",
        &f,
        &b,
        "0|7/51|id=7|…|kG=alpha!|kL=jean-pierre Martin|51",
    );
    ok(b.type_value(&mut f, &info, TXT, 1, "zz", lay));
    step(&mut se, "G17", &f, &b, "2|7/51|id=7|…");
    ok(b.commit(&mut f, lay));
    step(&mut sc, "G18", &f, &b, "0|7/51|id=7|…|kG=alpha!|…");
    b = Browse::go(T, 2);
    step(&mut se, "G19", &f, &b, "0|2/51|id=2|gT=alpha|…");
    ok(b.type_value(&mut f, &info, GT, 1, "beta", lay));
    step(&mut sc, "G20", &f, &b, "0|2/51|id=2|gT=beta|…|kG=beta!|…");
    se.check("G21", !b.can_revert(), || "revert available".into());
    let id = ok(create_record(&mut f, T, &rec(&[(ID, "70")]), &info, lay));
    b = Browse::created(T, id);
    let full = "gT=beta|gN=3|gR=r1,r2,r3|gD=05/03/2026|kG=beta!|kL=jean-pierre Martin";
    step(&mut sr, "G21b", &f, &b, &format!("1|52/52|id=70|{full}|52"));

    // G22: find gT = alpha on fnd.
    let mut mt = MemTable::new(fmlocale::fr_fr());
    mt.add_field("id", FieldType::Number, Language::French);
    mt.add_field("t", FieldType::Text, Language::French);
    mt.add_field("gT", FieldType::Text, Language::French);
    mt.set_global("gT");
    let data = ok(table_data(&f, T));
    for (i, r) in &data.records {
        let v = |fl: u16| r.fields.get(&fl).and_then(|x| x.get(&1)).cloned();
        mt.add_record(u64::from(*i), &[]);
        for (name, fl) in [("id", ID), ("t", TXT)] {
            mt.set(u64::from(*i), name, &v(fl).unwrap_or_default());
        }
        mt.set(u64::from(*i), "gT", &data.globals[&GT]);
    }
    let req = |c: &[(&str, &str)]| Request {
        omit: false,
        criteria: c
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect(),
    };
    let g22 = find(&mt, &[req(&[("gT", "alpha")])], Scope::New, 0);
    // With another criterion, gT's is still ignored (gT is beta here).
    let with_id = find(&mt, &[req(&[("gT", "alpha"), ("id", "3")])], Scope::New, 0);
    sf.check(
        "G22",
        g22 == Err(FindError::EmptyRequest) && with_id == Ok(vec![3]),
        || format!("{g22:?} {with_id:?}"),
    );
    ok(b.commit(&mut f, lay));
    step(&mut sf, "G23", &f, &b, "0|52/52|id=70|gT=beta|…|52");

    let glb_b = expected_dump(&[
        (&[0x0D], "beta"),
        (&[0x0E], "3"),
        (&[0x0F], "r1"),
        (&[0x0F, 0x02], "r2"),
        (&[0x0F, 0x03], "r3"),
        (&[0x10], "05/03/2026"),
    ]);
    let d = dump(&f);
    st.check("glb_b", d == glb_b && no_record_values(&f), || {
        format!("{d:02X?}")
    });

    // P01: close and reopen (the bytes are the file).
    let mut f = f.clone();
    let reopened = Header::open(&f).is_ok();
    b = Browse::go(T, 70);
    se.check("P01 reopen", reopened, String::new);
    step(&mut se, "P01", &f, &b, &format!("0|52/52|id=70|{full}|52"));
    ok(b.type_value(&mut f, &info, GT, 1, "", lay));
    step(&mut sc, "P02", &f, &b, "0|…|gT=|…|kG=|…");
    ok(b.commit(&mut f, lay));
    ok(b.type_value(&mut f, &info, GR, 2, "", lay));
    step(&mut st, "P04", &f, &b, "0|…|gR=r1,,r3|…");
    ok(b.commit(&mut f, lay));
    let glb_c = expected_dump(&[
        (&[0x0E], "3"),
        (&[0x0F], "r1"),
        (&[0x0F, 0x03], "r3"),
        (&[0x10], "05/03/2026"),
    ]);
    let d = dump(&f);
    st.check("glb_c", d == glb_c && no_record_values(&f), || {
        format!("{d:02X?}")
    });

    // §2.5, beyond the vectors: an empty global on the source side gives
    // nothing, a target-side global matches whatever its value.
    let mut tr = TableData {
        globals: BTreeMap::from([(GN, String::new())]),
        ..TableData::default()
    };
    tr.records = (1..=3).map(|i| (i, rec(&[(ID, &i.to_string())]))).collect();
    let m = BTreeMap::from([(FND, &tr), (H, &tr), (K, &tr)]);
    let src = rec(&[(ID, "7")]);
    let crit = |a: u16, b: u16| {
        vec![Criterion {
            op: Op::Eq,
            field1: u32::from(a),
            field2: u32::from(b),
        }]
    };
    let left = related(&RelDef::new(FND, H, crit(GN, ID)), FND, &src, &m, &L);
    let right = related(&RelDef::new(FND, K, crit(ID, GN)), FND, &src, &m, &L);
    sr.check(
        "empty source global / target global",
        left == Some(vec![]) && right == Some(vec![1, 2, 3]),
        || format!("{left:?} {right:?}"),
    );

    // v1.1 (third session): record 7, gN = 3, P and Q added.
    b = Browse::go(T, 7);
    let hstep = |t: &mut Tally, id: &str, f: &[u8], b: &Browse, want: &str| {
        let got = h_line(f, b);
        t.check(id, got == want, || format!("got {got}"));
    };
    let jp = "id=7 gN=3 kL=jean-pierre Martin|52 kM=52|52 H=1 open=0";
    hstep(&mut sr, "H03", &f, &b, jp);
    ok(b.type_value(&mut f, &info, GN, 1, "5", lay));
    let h05 = "id=7 gN=5 kL=jean-pierre Martin|52 kM=52|52 H=1 open=0";
    hstep(&mut sr, "H04", &f, &b, h05);
    hstep(&mut sr, "H05", &f, &b, h05);
    hstep(&mut sr, "H06", &f, &b, h05);
    b.field_exit();
    let h08 = "id=7 gN=5 kL=marié|52 kM=52|52 H=1 open=0";
    hstep(&mut sr, "H07", &f, &b, h08);
    hstep(&mut sr, "H08", &f, &b, h08);
    ok(b.type_value(&mut f, &info, GN, 1, "", lay));
    b.field_exit();
    hstep(
        &mut sr,
        "H11",
        &f,
        &b,
        "id=7 gN= kL=|52 kM=52|52 H=0 open=0",
    );

    for (name, t) in [
        ("REC-02 §2.1 storage and dumps", &st),
        ("REC-02 §2.2–2.3 record state and persistence", &se),
        ("REC-02 §2.4 calculations and definitions", &sc),
        ("REC-02 §2.5 relationships", &sr),
        ("REC-02 §2.6 find", &sf),
    ] {
        t.report(name);
    }
}
