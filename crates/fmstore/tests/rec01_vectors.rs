//! REC-01 v1.1 vectors (§3 V01–V08, the bitmap beyond 31, `FC` on a
//! same-value commit and on duplication) and the create / duplicate /
//! delete / edit property test. Synthetic buffers only; names "user1ab" / "Admin".
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{Rng, Tally};
use fmstore::header::Header;
use fmstore::index::bitmap_ids;
use fmstore::pages::check_links;
use fmstore::record::{Record, read_record};
use fmstore::records::{
    FieldInfo, RecordError, create_record, delete_record, duplicate_record, last_record_id,
    mod_count, read_global, record_bitmap, record_ids, record_path, update_record, write_global,
};
use fmstore::stream::FullKey;
use fmstore::tables::{Author, create_table};
use fmstore::text::decode_text;
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::{Layout, check_layout};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
/// Field `rid` (a stored `Get ( RecordID )`, its text written by the test).
const RID: u16 = 6;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| ok(u8::from_str_radix(&s[i..i + 2], 16)))
        .collect()
}

fn p(s: &str) -> FullKey {
    s.split('/').map(hex).collect()
}

fn items(f: &[u8]) -> BTreeMap<ItemKey, Vec<u8>> {
    ok(scan_items(f)).into_iter().collect()
}

fn val(f: &[u8], s: &str) -> Option<Vec<u8>> {
    items(f).get(&ItemKey::value(p(s))).cloned()
}

fn has_node(f: &[u8], s: &str) -> bool {
    let pre = p(s);
    items(f).keys().any(|k| k.full.starts_with(&pre))
}

fn clean(f: &[u8]) -> Result<(), String> {
    Header::open(f).map_err(|e| format!("open: {e:?}"))?;
    check_links(f).map_err(|e| format!("links: {e:?}"))?;
    match check_layout(f) {
        Ok(v) if v.is_empty() => Ok(()),
        r => Err(format!("layout: {r:?}")),
    }
}

fn file_with_tables(n: usize) -> Vec<u8> {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    for i in 0..n {
        ok(create_table(
            &mut f,
            &format!("t{i}"),
            WHO,
            Layout::default(),
        ));
    }
    f
}

fn rec(vals: &[(u16, &str)]) -> Record {
    let mut r = Record::default();
    for &(f, t) in vals {
        r.fields.entry(f).or_default().insert(1, t.to_string());
    }
    r
}

fn none() -> FieldInfo {
    FieldInfo::default()
}

fn globals(g: &[u16]) -> FieldInfo {
    FieldInfo {
        globals: g.iter().copied().collect(),
        ..FieldInfo::default()
    }
}

fn fields_of(f: &[u8], table: u32, id: u32) -> Record {
    ok(read_record(f, &record_path(table, id).unwrap_or_default()))
}

#[test]
fn rec01_vectors() {
    let mut t = Tally::default();
    let lay = Layout::default();

    // V01: 13 records, each storing its own id in `rid`.
    let mut f = file_with_tables(1);
    for i in 1..=13u32 {
        let id = ok(create_record(
            &mut f,
            T,
            &rec(&[(RID, &i.to_string())]),
            &none(),
            lay,
        ));
        assert_eq!(id, i);
    }
    let keys: Vec<u32> = ok(record_ids(&f, T));
    let rids_ok = (1..=13u32).all(|i| {
        fields_of(&f, T, i).fields[&RID][&1] == i.to_string()
            && has_node(&f, &format!("8001/05/{i:02X}"))
    });
    t.check(
        "V01",
        keys == (1..=13).collect::<Vec<_>>() && rids_ok,
        || format!("{keys:?}"),
    );

    // V02: counter and bitmap.
    let c = val(&f, "8001/00");
    let b = val(&f, "8001/0D/00");
    t.check(
        "V02",
        c == Some(hex("010D")) && b == Some(hex("00003FFE")) && ok(last_record_id(&f, T)) == 13,
        || format!("{c:02X?} {b:02X?}"),
    );

    // V03: global gl (12) = GV, no record holds key 0C, and records refuse it.
    ok(write_global(&mut f, T, 12, "GV", lay));
    let g = val(&f, "8001/08/0C").and_then(|v| decode_text(&v).ok());
    let in_rec = items(&f)
        .keys()
        .any(|k| k.full.len() == 4 && k.full.starts_with(&p("8001/05")) && k.full[3] == [0x0C]);
    let globals = globals(&[12]);
    let refused = create_record(&mut f.clone(), T, &rec(&[(12, "x")]), &globals, lay)
        == Err(RecordError::GlobalValue(12))
        && update_record(&mut f.clone(), T, 1, &rec(&[(12, "x")]), &globals, lay)
            == Err(RecordError::GlobalValue(12));
    t.check(
        "V03",
        g.as_deref() == Some("GV")
            && ok(read_global(&f, T, 12)).as_deref() == Some("GV")
            && !in_rec
            && refused,
        || format!("{g:?} in_rec={in_rec} refused={refused}"),
    );

    // V04: cal03_test-like: 3 records, global g (8) = 11.
    let mut f4 = file_with_tables(1);
    for _ in 0..3 {
        ok(create_record(&mut f4, T, &Record::default(), &none(), lay));
    }
    ok(write_global(&mut f4, T, 8, "11", lay));
    let g4 = val(&f4, "8001/08/08").and_then(|v| decode_text(&v).ok());
    t.check(
        "V04",
        g4.as_deref() == Some("11")
            && val(&f4, "8001/0D/00") == Some(hex("0000000E"))
            && val(&f4, "8001/00") == Some(hex("0103")),
        || format!("{g4:?}"),
    );

    // V05: delete 5 and 13, then create: id 14, no FC.
    ok(update_record(
        &mut f,
        T,
        2,
        &rec(&[(RID, "2"), (7, "edited")]),
        &none(),
        lay,
    ));
    ok(delete_record(&mut f, T, 5, lay));
    ok(delete_record(&mut f, T, 13, lay));
    let id14 = ok(create_record(&mut f, T, &rec(&[(RID, "14")]), &none(), lay));
    let r14 = fields_of(&f, T, 14);
    t.check(
        "V05",
        id14 == 14
            && has_node(&f, "8001/05/0E")
            && r14.fields[&RID][&1] == "14"
            && val(&f, "8001/05/0E/FC").is_none(),
        || format!("{id14} {r14:?}"),
    );

    // V06: duplicate record 2 (FC 0101): id 15, values and FC copied, last.
    let id15 = ok(duplicate_record(&mut f, T, 2, lay));
    let r15 = fields_of(&f, T, 15);
    let ids = ok(record_ids(&f, T));
    t.check(
        "V06",
        id15 == 15
            && r15.fields == fields_of(&f, T, 2).fields
            && val(&f, "8001/05/0F/FC") == Some(hex("0101"))
            && ids.len() == 13
            && ids.last() == Some(&15),
        || format!("{id15} {r15:?} {ids:?}"),
    );

    // V07: counter, bitmap, nodes gone.
    let c = val(&f, "8001/00");
    let b = val(&f, "8001/0D/00");
    t.check(
        "V07",
        c == Some(hex("010F"))
            && b == Some(hex("0000DFDE"))
            && ok(record_bitmap(&f, T)) == [0xDFDE]
            && !has_node(&f, "8001/05/05")
            && !has_node(&f, "8001/05/0D"),
        || format!("{c:02X?} {b:02X?}"),
    );

    // V08: 21 modifications → FC 0115, count 21.
    for i in 0..21 {
        ok(update_record(
            &mut f4,
            T,
            1,
            &rec(&[(RID, &format!("v{i}"))]),
            &none(),
            lay,
        ));
    }
    t.check(
        "V08",
        val(&f4, "8001/05/01/FC") == Some(hex("0115"))
            && mod_count(&fields_of(&f4, T, 1)) == Ok(21),
        || format!("{:02X?}", val(&f4, "8001/05/01/FC")),
    );

    // v1.1 §4: committing the same text counts: FC +1, values unchanged.
    let cur = fields_of(&f4, T, 1);
    ok(update_record(&mut f4, T, 1, &cur, &none(), lay));
    let same = fields_of(&f4, T, 1);
    t.check(
        "same-value commit",
        val(&f4, "8001/05/01/FC") == Some(hex("0116")) && same.fields == cur.fields,
        || format!("{:02X?}", val(&f4, "8001/05/01/FC")),
    );

    // v1.1 §2.6: duplicating a record with FC 0103 gives 0103.
    let mut d = file_with_tables(1);
    ok(create_record(&mut d, T, &rec(&[(RID, "1")]), &none(), lay));
    for _ in 0..3 {
        ok(update_record(
            &mut d,
            T,
            1,
            &rec(&[(RID, "1")]),
            &none(),
            lay,
        ));
    }
    let dup = ok(duplicate_record(&mut d, T, 1, lay));
    t.check(
        "duplicate FC 0103",
        val(&d, "8001/05/01/FC") == Some(hex("0103"))
            && val(&d, "8001/05/02/FC") == Some(hex("0103"))
            && dup == 2,
        || format!("{:02X?}", val(&d, "8001/05/02/FC")),
    );

    // v1.1 §2.3 / REC-03a K13: 607 records → 76 bytes, FFFFFFFE then
    // 18 × FFFFFFFF; ids 32 and above get their own words.
    let mut g = file_with_tables(1);
    let mut last_words = Vec::new();
    for i in 1..=607u32 {
        ok(create_record(&mut g, T, &Record::default(), &none(), lay));
        if i == 31 || i == 32 || i == 33 {
            last_words.push(val(&g, "8001/0D/00").unwrap_or_default().len());
        }
    }
    let b607 = val(&g, "8001/0D/00").unwrap_or_default();
    let want = hex(&format!("FFFFFFFE{}", "FFFFFFFF".repeat(18)));
    let ids607 = bitmap_ids(0, &b607).unwrap_or_default();
    t.check(
        "607 records: 76-byte bitmap",
        b607.len() == 76
            && b607 == want
            && ids607 == (1..=607).collect::<Vec<_>>()
            && last_words == [4, 8, 8]
            && val(&g, "8001/00") == Some(hex("0281DF"))
            && ok(record_bitmap(&g, T)).len() == 19,
        || format!("{} {:02X?} {last_words:?}", b607.len(), val(&g, "8001/00")),
    );
    // Delete 32, 100 and 607: bits cleared, the value keeps its 19 words.
    for id in [32, 100, 607] {
        ok(delete_record(&mut g, T, id, lay));
    }
    let words = ok(record_bitmap(&g, T));
    t.check(
        "607 then deletions",
        words.len() == 19
            && words[1] == 0xFFFF_FFFE
            && words[3] == !(1 << 4)
            && words[18] == 0x7FFF_FFFF
            && ok(create_record(&mut g, T, &Record::default(), &none(), lay)) == 608
            && ok(record_bitmap(&g, T)).len() == 20,
        || format!("{words:08X?}"),
    );

    for (id, file) in [
        ("clean V01–V07", &f),
        ("clean V04/V08", &f4),
        ("clean 607", &g),
        ("clean duplicate", &d),
    ] {
        let r = clean(file);
        t.check(id, r.is_ok(), || format!("{r:?}"));
    }
    t.report("REC-01");
}

type Fields = BTreeMap<u16, BTreeMap<u16, String>>;

#[derive(Default, Clone)]
struct Model {
    counter: u32,
    ever: BTreeSet<u32>,
    /// id → (fields, FC count).
    recs: BTreeMap<u32, (Fields, u32)>,
    global: Option<String>,
}

fn random_text(rng: &mut Rng) -> String {
    match rng.below(10) {
        0 => String::new(),
        1 => "x".repeat(200 + rng.below(400)),
        _ => format!("v{}", rng.next() % 10_000),
    }
}

fn random_fields(rng: &mut Rng) -> Fields {
    let mut m: Fields = BTreeMap::new();
    for _ in 0..rng.below(4) {
        let f = 6 + rng.below(4) as u16;
        let rep = if rng.below(4) == 0 { 2 } else { 1 };
        let t = random_text(rng);
        if !t.is_empty() {
            m.entry(f).or_default().insert(rep, t);
        }
    }
    m
}

fn verify(f: &[u8], table: u32, m: &Model) -> Result<(), String> {
    let ids = record_ids(f, table).map_err(|e| format!("{e:?}"))?;
    if ids != m.recs.keys().copied().collect::<Vec<_>>() {
        return Err(format!("ids {ids:?}"));
    }
    if !ids.windows(2).all(|w| w[0] < w[1]) {
        return Err("order".into());
    }
    let got = record_bitmap(f, table).map_err(|e| format!("{e:?}"))?;
    // REC-05 §2.2: the bitmap ends at the word of the last record.
    let words = m.recs.keys().max().map_or(0, |&i| i as usize / 32 + 1);
    let mut bits = vec![0u32; words];
    m.recs
        .keys()
        .for_each(|&i| bits[i as usize / 32] |= 1 << (i % 32));
    if got != bits {
        return Err(format!("bitmap {got:08X?} != {bits:08X?}"));
    }
    let c = last_record_id(f, table).map_err(|e| format!("{e:?}"))?;
    if c != m.counter || m.ever.iter().max().copied().unwrap_or(0) != c {
        return Err(format!("counter {c} model {}", m.counter));
    }
    for (&id, (fields, fc)) in &m.recs {
        let r = fields_of(f, table, id);
        if &r.fields != fields || mod_count(&r) != Ok(*fc) {
            return Err(format!("record {id}: {r:?} vs {fields:?} fc {fc}"));
        }
        if *fc == 0 && r.other.contains_key(&vec![vec![0xFC]]) {
            return Err(format!("record {id}: FC present at 0"));
        }
    }
    let g = read_global(f, table, 12).map_err(|e| format!("{e:?}"))?;
    if g != m.global {
        return Err(format!("global {g:?} vs {:?}", m.global));
    }
    clean(f)
}

#[test]
fn record_property() {
    let lay = Layout::default();
    let globals = globals(&[12]);
    let mut beyond = false;
    for seed in 1..=3u64 {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ seed);
        let mut f = file_with_tables(2);
        let mut models = [Model::default(), Model::default()];
        for step in 0..250 {
            let ti = rng.below(2);
            let table = T + ti as u32;
            let m = &mut models[ti];
            let live: Vec<u32> = m.recs.keys().copied().collect();
            let pick = |rng: &mut Rng| live.get(rng.below(live.len().max(1))).copied();
            match rng.below(10) {
                0..=2 => {
                    let fields = random_fields(&mut rng);
                    let r = Record {
                        fields: fields.clone(),
                        ..Record::default()
                    };
                    match create_record(&mut f, table, &r, &globals, lay) {
                        Ok(id) => {
                            assert!(id == m.counter + 1 && !m.ever.contains(&id), "reuse {id}");
                            m.counter = id;
                            m.ever.insert(id);
                            m.recs.insert(id, (fields, 0));
                            beyond |= id >= 32;
                        }
                        Err(e) => panic!("seed {seed} step {step} create: {e:?}"),
                    }
                }
                3 => {
                    let Some(src) = pick(&mut rng) else { continue };
                    match duplicate_record(&mut f, table, src, lay) {
                        Ok(id) => {
                            assert!(id == m.counter + 1 && !m.ever.contains(&id), "reuse {id}");
                            m.counter = id;
                            m.ever.insert(id);
                            let copy = m.recs[&src].clone();
                            m.recs.insert(id, copy);
                        }
                        Err(e) => panic!("seed {seed} step {step} duplicate: {e:?}"),
                    }
                }
                4 | 5 => {
                    let Some(id) = pick(&mut rng) else { continue };
                    ok(delete_record(&mut f, table, id, lay));
                    m.recs.remove(&id);
                }
                6..=8 => {
                    let Some(id) = pick(&mut rng) else { continue };
                    let mut r = fields_of(&f, table, id);
                    r.fields = random_fields(&mut rng);
                    if rng.below(6) == 0 {
                        let mut bad = r.clone();
                        bad.fields.entry(12).or_default().insert(1, "g".into());
                        assert_eq!(
                            update_record(&mut f, table, id, &bad, &globals, lay),
                            Err(RecordError::GlobalValue(12))
                        );
                    }
                    ok(update_record(&mut f, table, id, &r, &globals, lay));
                    let entry = m.recs.entry(id).or_default();
                    entry.0 = r.fields;
                    entry.1 += 1;
                }
                _ => {
                    let g = random_text(&mut rng);
                    ok(write_global(&mut f, table, 12, &g, lay));
                    m.global = (!g.is_empty()).then_some(g);
                }
            }
            for (i, m) in models.iter().enumerate() {
                if let Err(e) = verify(&f, T + i as u32, m) {
                    panic!("seed {seed} step {step} table {i}: {e}");
                }
            }
        }
    }
    assert!(beyond, "no id of 32 or above was created");
}
