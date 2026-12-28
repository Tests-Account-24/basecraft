//! STO-07 §3 (C01–C06) and §2.3–2.5, through [`fmstore::copies`] and the
//! Save a Copy As step of [`fmstore::runtime`] on a synthetic file `s7`
//! (table `s7` with records, an index, a layout, a value-less occurrence
//! memory, recent finds, locale texts) and an in-memory file system. The
//! four steps are stored in one script, read back and run.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cal01::Value;
use common::Tally;
use fmstore::copies::{COPY_FLAGS, CopyKind, LOW_COUNTER, clone_items, kind_of, save_copy_step};
use fmstore::fields::{DataType, NewField, create_field, read_fields};
use fmstore::header::{Header, PAGE_SIZE, max_page_stamp};
use fmstore::layouts::{NewKind, create_layout, read_layouts};
use fmstore::occurrences::{SourcePath, read_occurrences};
use fmstore::pages::{DATA_LEN, KIND_LEAF, Page, chain, check_links, page_count};
use fmstore::record::{Record, read_record};
use fmstore::records::{FieldInfo, create_record, record_ids, record_path};
use fmstore::runtime::{Calc, MemFs, Runtime};
use fmstore::scripts::{self, SAVE_A_COPY_AS, ScriptDef, create_script, read_scripts};
use fmstore::tables::{Author, OCCURRENCES, TABLES, create_table, key_number, read_catalog};
use fmstore::tree::{Item, ItemKey, build_items, scan_items};
use fmstore::update::{Layout, check_layout, put};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
const RECS: usize = 400;
/// The original is written about 75 % full (§2.2: 75.5 %).
const LOOSE: Layout = Layout {
    leaf: 3000,
    index: 3000,
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

struct Lit;

impl Calc for Lit {
    fn eval(&mut self, f: &scripts::Calc, _rt: &mut Runtime) -> Result<Value, u16> {
        Ok(Value::Text(String::from_utf8_lossy(&f.source).into_owned()))
    }
    fn text(&self, v: &Value) -> String {
        v.to_text(fmlocale::fr_fr())
    }
    fn truth(&self, _v: &Value) -> bool {
        false
    }
}

fn k(b: &[u8]) -> Vec<u8> {
    b.to_vec()
}

fn set(f: &mut Vec<u8>, full: Vec<Vec<u8>>, v: &[u8]) {
    ok(put(f, ItemKey::value(full), v.to_vec(), LOOSE));
}

/// XOR-5A text, as `02` keys `08` / `09` hold it.
fn xor(s: &str) -> Vec<u8> {
    s.bytes().map(|b| b ^ 0x5A).collect()
}

/// The file `s7` and its table key, field ids and occurrence key.
struct S7 {
    f: Vec<u8>,
    t: Vec<u8>,
    fields: Vec<u32>,
    occ: Vec<u8>,
}

fn s7() -> S7 {
    let mut f = ok(build_items(Header::new(0x7000), &[], LOOSE));
    ok(create_table(&mut f, "s7", WHO, LOOSE));
    let mut fields = vec![];
    for n in ["a", "b"] {
        let spec = NewField::standard(DataType::Text);
        fields.push(ok(create_field(&mut f, T, n, &spec, WHO, LOOSE)).0);
    }
    let info = ok(FieldInfo::from_catalog(&f, T));
    for i in 0..RECS {
        let mut r = Record::default();
        for (j, &fid) in fields.iter().enumerate() {
            let text = format!("record {i} field {j} {}", "x".repeat(40 + i % 30));
            r.fields
                .entry(ok(u16::try_from(fid)))
                .or_default()
                .insert(1, text);
        }
        ok(create_record(&mut f, T, &r, &info, LOOSE));
    }
    let occ_id = ok(read_occurrences(&f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"));
    ok(create_layout(
        &mut f,
        "Formulaire",
        occ_id,
        NewKind::Form,
        true,
        None,
        WHO,
        LOOSE,
    ));
    let t = key_number(T).unwrap_or_default();
    let occ = key_number(occ_id).unwrap_or_default();
    // An index (REC-03, `t/01/f/…`), raw.
    for i in 0..20u8 {
        let key = vec![t.clone(), k(&[1]), k(&[6]), k(&[0x10 + i])];
        set(&mut f, key, &[1, i + 1]);
    }
    // The remembered find and import / export settings (§2.5).
    for sub in [0x07u8, 0x84, 0x85] {
        set(&mut f, vec![occ.clone(), k(&[sub])], b"TABS");
    }
    // `02` keys `08` / `09`, the version texts with their byte (§2.3).
    let mut v08 = vec![0x0E];
    v08.extend(xor("Pro 26.0.1"));
    let mut v09 = vec![0x0E];
    v09.extend(xor("26001005"));
    set(&mut f, vec![k(&[2]), k(&[8])], &v08);
    set(&mut f, vec![k(&[2]), k(&[9])], &v09);
    // The locale texts and the recent finds.
    set(&mut f, vec![k(&[2]), k(&[0x0D])], b"janvier fevrier mars");
    for i in 0..10u8 {
        set(&mut f, vec![k(&[2]), k(&[0x5D]), k(&[i + 1])], b"crit");
    }
    // Byte 7 of each field definition set to 18 (§2.5).
    for &fid in &fields {
        let full = vec![
            t.clone(),
            k(&[3]),
            k(&[5]),
            ok(key_number(fid).ok_or(())),
            k(&[2]),
        ];
        let m: BTreeMap<_, _> = ok(scan_items(&f)).into_iter().collect();
        let mut def = m
            .get(&ItemKey::value(full.clone()))
            .cloned()
            .unwrap_or_else(|| panic!("no definition"));
        def[7] = 0x18;
        set(&mut f, full, &def);
    }
    S7 { f, t, fields, occ }
}

fn items(f: &[u8]) -> Vec<Item> {
    ok(scan_items(f))
}

fn records(f: &[u8]) -> Vec<(u32, Record)> {
    ok(record_ids(f, T))
        .into_iter()
        .map(|id| {
            (
                id,
                ok(read_record(f, &record_path(T, id).unwrap_or_default())),
            )
        })
        .collect()
}

/// Schema, scripts and layouts as the readers see them.
fn schema(f: &[u8]) -> String {
    format!(
        "{:?}{:?}{:?}{:?}{:?}{:?}",
        ok(read_catalog(f, &TABLES)).entries,
        ok(read_catalog(f, &OCCURRENCES)).entries,
        ok(read_fields(f, T))
            .fields
            .values()
            .map(|x| (x.id, x.name.clone()))
            .collect::<Vec<_>>(),
        ok(read_scripts(f)),
        ok(read_layouts(f)),
        ok(read_occurrences(f)).len(),
    )
}

/// The data area use over the chain pages 2 … N−1.
fn fill(f: &[u8]) -> f64 {
    let n = page_count(f);
    let used: usize = (2..n as u32)
        .map(|p| DATA_LEN - usize::from(ok(Page::read(f, p)).free()))
        .sum();
    used as f64 / ((n - 2) * DATA_LEN) as f64
}

fn descending(f: &[u8]) -> bool {
    let got: Vec<u32> = chain(f, KIND_LEAF).map(|p| p.number()).collect();
    let n = page_count(f) as u32;
    got == (2..n).rev().collect::<Vec<_>>()
}

fn has(m: &[Item], pred: impl Fn(&[Vec<u8>]) -> bool) -> bool {
    m.iter().any(|(k, _)| pred(&k.full))
}

/// Re-opens `f`, adds a record, and checks it reads back.
fn accepts_writes(f: &[u8]) -> Option<u32> {
    let mut f = f.to_vec();
    Header::open(&f).ok()?;
    let info = FieldInfo::from_catalog(&f, T).ok()?;
    let mut r = Record::default();
    r.fields.entry(6).or_default().insert(1, "nouveau".into());
    let id = create_record(&mut f, T, &r, &info, Layout::default()).ok()?;
    let back = read_record(&f, &record_path(T, id)?).ok()?;
    (back.fields.get(&6)?.get(&1)? == "nouveau" && check_layout(&f).ok()?.is_empty()).then_some(id)
}

#[test]
fn sto07_save_a_copy() {
    let mut t = Tally::default();
    let s = s7();
    let kinds = [
        CopyKind::Copy,
        CopyKind::Compacted,
        CopyKind::Clone,
        CopyKind::SelfContained,
    ];
    let names = ["conforme", "compactee", "clone", "autonome"];

    // C01: one script, four steps, stored and read back.
    let mut f = s.f.clone();
    let steps: Vec<_> = kinds
        .iter()
        .zip(names)
        .map(|(&kd, n)| save_copy_step(kd, vec![SourcePath::file(n)]))
        .collect();
    let def = ScriptDef {
        name: "copies".into(),
        in_menu: true,
        full_access: false,
        steps: steps.clone(),
    };
    let sid = ok(create_script(&mut f, &def, None, WHO, LOOSE));
    let back = ok(read_scripts(&f))
        .remove(&sid)
        .map(|e| e.steps)
        .unwrap_or_default();
    let params: Vec<u16> = back.iter().map(|s| s.param).collect();
    t.check(
        "C01 step parameter for the 4 kinds",
        params == [1, 2, 3, 4]
            && back
                .iter()
                .all(|s| s.code == SAVE_A_COPY_AS && s.flags == COPY_FLAGS)
            && back.iter().zip(&steps).all(|(a, b)| a.parts == b.parts)
            && back.iter().map(kind_of).collect::<Vec<_>>() == kinds.map(Some),
        || format!("{back:?}"),
    );

    // Run it: every step returns 0 and writes its file.
    let mut rt = ok(Runtime::new(f, Layout::default(), T));
    rt.path = PathBuf::from("/db/s7.fmp12");
    rt.fs = Box::new(MemFs::default());
    ok(rt.run(sid, Value::empty(), &mut Lit));
    let orig = rt.file.clone();
    let out: Vec<Vec<u8>> = names
        .iter()
        .map(|n| {
            rt.fs
                .read(Path::new(&format!("/db/{n}.fmp12")))
                .unwrap_or_default()
        })
        .collect();
    t.check(
        "§2.1 all four kinds return error 0",
        rt.last_error() == 0 && out.iter().all(|o| !o.is_empty()),
        || format!("error {}", rt.last_error()),
    );
    let [copy, compact, clone, autonome] = &out[..] else {
        panic!("four files")
    };
    let n = page_count(&orig);

    // C02 / §2.3: page-for-page image, counter at copy time.
    let same_pages = (1..n).all(|p| {
        let r = p * PAGE_SIZE..(p + 1) * PAGE_SIZE;
        copy.get(r.clone()) == orig.get(r)
    });
    let hc = ok(Header::open(copy));
    t.check(
        "C02 copy: same pages and chain, counter at copy time, flag AC",
        copy.len() == orig.len()
            && same_pages
            && hc.closed_cleanly()
            && hc.counter() == ok(Header::open(&orig)).counter()
            && hc.counter() >= u128::from(max_page_stamp(copy)),
        || format!("{} vs {} bytes", copy.len(), orig.len()),
    );
    let v08 = |f: &[u8]| {
        items(f)
            .into_iter()
            .find(|(k, _)| k.full == [vec![2], vec![8]])
            .map(|(_, v)| v)
    };
    t.check(
        "C03 copy: node content equal, ids included, 02/08 byte 0E",
        items(copy) == items(&orig) && v08(copy).and_then(|v| v.first().copied()) == Some(0x0E),
        String::new,
    );
    t.check(
        "§2.3 self-contained copy = plain copy (no external data)",
        autonome == copy,
        String::new,
    );

    // C04 / §2.4: compacted.
    let hk = ok(Header::open(compact));
    let stamps: Vec<u32> = (1..page_count(compact) as u32)
        .map(|p| ok(Page::read(compact, p)).stamp())
        .collect();
    let (lo, hi) = (
        stamps.iter().min().copied().unwrap_or(0),
        stamps.iter().max().copied().unwrap_or(0),
    );
    t.check(
        "C04 compacted: fewer pages, fill ≥ 90 %, chain N−1 → 2, nodes equal",
        page_count(compact) < n
            && fill(compact) >= 0.90
            && descending(compact)
            && ok(Page::read(compact, 1)).last_page() == page_count(compact) as u32 - 1
            && ok(Page::read(compact, 1)).kind() == 1
            && items(compact) == items(&orig)
            && check_links(compact).is_ok()
            && ok(check_layout(compact)).is_empty(),
        || {
            format!(
                "{} → {} pages, fill {:.3} → {:.3}, chain {:?}",
                n,
                page_count(compact),
                fill(&orig),
                fill(compact),
                chain(compact, KIND_LEAF)
                    .map(|p| p.number())
                    .collect::<Vec<_>>()
            )
        },
    );
    t.check(
        "§2.4 counter and stamps restart low (first stamp 0161)",
        lo == LOW_COUNTER as u32 + 1 && u128::from(hi) == hk.counter() && hk.closed_cleanly(),
        || format!("stamps {lo:X}–{hi:X}, counter {:X}", hk.counter()),
    );

    // C05 / §2.5: clone.
    let ci = items(clone);
    let tk = s.t.clone();
    let under = |m: &[Item], sub: u8| has(m, |p| p.len() > 1 && p[0] == tk && p[1] == [sub]);
    let removed = !under(&ci, 0x05)
        && !under(&ci, 0x01)
        && !under(&ci, 0x0D)
        && !under(&ci, 0x00)
        && ![0x07u8, 0x84, 0x85]
            .iter()
            .any(|&x| has(&ci, |p| p.len() > 1 && p[0] == s.occ && p[1] == [x]))
        && !has(&ci, |p| p.len() > 1 && p[0] == [2] && p[1] == [0x5D])
        && has(&ci, |p| p == [vec![2], vec![0x0D]]);
    let present_before = under(&items(&orig), 0x05)
        && under(&items(&orig), 0x01)
        && under(&items(&orig), 0x0D)
        && under(&items(&orig), 0x00);
    let defs_ok = s.fields.iter().all(|&fid| {
        let full = vec![
            tk.clone(),
            vec![3],
            vec![5],
            key_number(fid).unwrap_or_default(),
            vec![2],
        ];
        let b7 = |m: &[Item]| {
            m.iter()
                .find(|(k, _)| k.full == full)
                .and_then(|(_, v)| v.get(7).copied())
        };
        b7(&items(&orig)) == Some(0x18) && b7(&ci) == Some(0x18)
    });
    let mut expect: BTreeMap<_, _> = items(&orig).into_iter().collect();
    clone_items(&mut expect);
    t.check(
        "C05 clone: no t/05, t/01, t/0D, t key 00, occ 07/84/85, 02/5D; its formats kept (BaseCraft)",
        present_before
            && removed
            && defs_ok
            && ci == expect.into_iter().collect::<Vec<_>>()
            && page_count(clone) < page_count(compact)
            && descending(clone)
            && check_links(clone).is_ok(),
        || format!("{} pages", page_count(clone)),
    );
    t.check(
        "§2.5 clone keeps schema, scripts, layouts and ids",
        schema(clone) == schema(&orig) && records(clone).is_empty(),
        String::new,
    );

    // C06: a new record in the clone gets RecordID 1.
    let mut crt = ok(Runtime::new(clone.clone(), Layout::default(), T));
    let c = ok(crt.new_record());
    let c2 = ok(crt.commit_records());
    t.check(
        "C06 new record in the clone: Get ( RecordID ) = 1",
        c == 0 && c2 == 0 && ok(record_ids(&crt.file, T)) == [1] && crt.window().record.id == 1,
        || format!("{:?}", record_ids(&crt.file, T)),
    );

    // Round trips through the readers.
    t.check(
        "round trip: copy and compacted keep schema, scripts, layouts, records",
        [copy, compact, autonome]
            .iter()
            .all(|c| schema(c) == schema(&orig) && records(c) == records(&orig))
            && records(&orig).len() == RECS,
        String::new,
    );
    let next = |f: &[u8]| accepts_writes(f);
    t.check(
        "compacted copy and clone re-open and accept writes",
        next(compact) == Some(RECS as u32 + 1)
            && next(clone) == Some(1)
            && next(copy) == Some(RECS as u32 + 1),
        || format!("{:?} {:?}", next(compact), next(clone)),
    );

    // Error cases of the step.
    let def = |s: scripts::Step| ScriptDef {
        name: format!("x{}", s.param),
        in_menu: true,
        full_access: false,
        steps: vec![scripts::set_error_capture(true), s],
    };
    let mut f2 = s.f.clone();
    let id1 = ok(create_script(
        &mut f2,
        &def(save_copy_step(CopyKind::Copy, vec![])),
        None,
        WHO,
        LOOSE,
    ));
    let mut bad = save_copy_step(CopyKind::Copy, vec![SourcePath::file("z")]);
    bad.param = 9;
    let id2 = ok(create_script(&mut f2, &def(bad), None, WHO, LOOSE));
    let mut rt2 = ok(Runtime::new(f2, Layout::default(), T));
    rt2.path = PathBuf::from("/db/s7.fmp12");
    rt2.fs = Box::new(MemFs::default());
    ok(rt2.run(id1, Value::empty(), &mut Lit));
    let e1 = rt2.last_error();
    ok(rt2.run(id2, Value::empty(), &mut Lit));
    let e2 = rt2.last_error();
    t.check(
        "step: no path → 100, unknown kind → 5",
        e1 == 100 && e2 == 5,
        || format!("{e1} {e2}"),
    );

    println!(
        "  original {} pages fill {:.1} %; compacted {} pages fill {:.1} %; clone {} pages",
        n,
        fill(&orig) * 100.0,
        page_count(compact),
        fill(compact) * 100.0,
        page_count(clone)
    );
    t.report("STO-07");
}
