//! REC-05 v1.0 vectors: the index subtree, its counters and record sets,
//! kept up by the record writer (§2.3 V0–V11, §3 X01–X10), and the
//! property incremental update = full rebuild, byte for byte. Synthetic
//! buffers only. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{Rng, Tally};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::index::{Lang, Sub, build_index, read_index, set_entries};
use fmstore::options::{IndexLang, Options};
use fmstore::postings::{Counters, SPLIT_GAP, init_index, lookup, read_counters};
use fmstore::record::Record;
use fmstore::records::{
    WriteWith, create_record_with, delete_record, record_bitmap, record_ids, update_record_with,
};
use fmstore::stream::FullKey;
use fmstore::tables::{Author, create_table, id_value};
use fmstore::tree::{ItemKey, ItemKind, build_items, scan_items};
use fmstore::update::{Layout, put};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
/// Field `k` (REC-05 §3: field `13`).
const K: u16 = 0x13;
/// An indexed number field next to it (🔸 §5).
const N: u16 = 0x14;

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

fn p(s: &str) -> FullKey {
    s.split('/').map(hex).collect()
}

fn under(f: &[u8], prefix: &str) -> BTreeMap<ItemKey, Vec<u8>> {
    let pre = p(prefix);
    ok(scan_items(f))
        .into_iter()
        .filter(|(k, _)| k.full.starts_with(&pre))
        .collect()
}

/// The value entries directly under `node`, as (hex key, hex value).
fn entries(f: &[u8], node: &str) -> Vec<(String, String)> {
    let n = p(node);
    under(f, node)
        .into_iter()
        .filter(|(k, _)| k.kind == ItemKind::Value && k.full.len() == n.len() + 1)
        .map(|(k, v)| (to_hex(&k.full[n.len()]), to_hex(&v)))
        .collect()
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

fn e(k: &str, v: &str) -> (String, String) {
    (k.into(), v.into())
}

fn counters(f: &[u8], field: u16) -> [Option<(u64, u64)>; 2] {
    ok(read_counters(f, 129, field)).map(|c| c.map(|c| (c.postings, c.keys)))
}

fn rec(vals: &[(u16, &str)]) -> Record {
    let mut r = Record::default();
    for &(f, t) in vals.iter().filter(|(_, t)| !t.is_empty()) {
        r.fields.entry(f).or_default().insert(1, t.to_string());
    }
    r
}

/// Table `8001` with text field `k` = 0x13 (*Toutes*, *Français*) and
/// number field `n` = 0x14 (value index), no record; the next record id
/// is `next`.
fn setup(next: u32) -> (Vec<u8>, u32) {
    let lay = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], lay));
    let tid = ok(create_table(&mut f, "r5", WHO, lay)).id;
    let mut id = 0;
    while id + 1 < u32::from(K) {
        let name = format!("f{id}");
        id = ok(create_field(
            &mut f,
            tid,
            &name,
            &NewField::standard(DataType::Text),
            WHO,
            lay,
        ))
        .0;
    }
    let fr = IndexLang::Known(Lang::French);
    let toutes = Options::PLAIN
        .with_value_index(true)
        .with_word_index(true)
        .with_index_lang(fr);
    let k = NewField {
        options: toutes,
        ..NewField::standard(DataType::Text)
    };
    let n = NewField {
        options: Options::PLAIN.with_value_index(true).with_index_lang(fr),
        ..NewField::standard(DataType::Number)
    };
    assert_eq!(
        ok(create_field(&mut f, tid, "k", &k, WHO, lay)).0,
        u32::from(K)
    );
    assert_eq!(
        ok(create_field(&mut f, tid, "n", &n, WHO, lay)).0,
        u32::from(N)
    );
    set_counter(&mut f, next - 1);
    (f, tid)
}

/// The last record id assigned (`t` key `00`).
fn set_counter(f: &mut Vec<u8>, last: u32) {
    let v = id_value(last).unwrap_or_default();
    ok(put(f, ItemKey::value(p("8001/00")), v, Layout::default()));
}

fn create(f: &mut Vec<u8>, t: u32, k: &str) -> u32 {
    let lay = Layout::default();
    ok(create_record_with(
        f,
        t,
        &rec(&[(K, k)]),
        WriteWith::default(),
        lay,
    ))
}

const KN: &str = "8001/01/13";
const ABC: &str = "8001/01/13/00/01120F1225123D";
const ZZ: &str = "8001/01/13/00/0114AD14AD";

#[test]
fn rec05_vectors() {
    let mut t = Tally::default();
    let lay = Layout::default();
    let (mut f, tid) = setup(173);

    // §2.2 record keys and forms.
    let set = |v: &[u32]| v.iter().copied().collect::<BTreeSet<u32>>();
    let ent = |v: &[u32]| {
        set_entries(&set(v))
            .into_iter()
            .map(|(k, v)| (to_hex(&k), to_hex(&v)))
            .collect::<Vec<_>>()
    };
    let range = |a: u32, b: u32| (a..=b).collect::<Vec<_>>();
    t.check(
        "§2.2 forms",
        ent(&[173]) == [e("802D", "")]
            && ent(&[173, 175]) == [e("8020", "0000A000")]
            && ent(&[173, 174]) == [e("8020", "00006000")]
            && ent(&range(177, 217)) == [e("8020", "FFFE000003FFFFFF")]
            && ent(&range(381, 517))
                == [e(
                    "80E0",
                    &format!("E0000000{}0000003F", "FFFFFFFF".repeat(4)),
                )]
            && ent(&[range(381, 391), range(509, 519)].concat())
                == [e(
                    "80E0",
                    "E0000000000000FF0000000000000000E0000000000000FF",
                )],
        || format!("{:?}", ent(&[173, 175])),
    );
    // The split threshold (🔸 3–11 empty words): one constant.
    let gap = |w: u32| ent(&[0, 32 * (w + 1)]).len();
    t.check(
        "§2.2 split at SPLIT_GAP",
        (3..=11).contains(&SPLIT_GAP) && gap(SPLIT_GAP - 1) == 1 && gap(SPLIT_GAP) == 2,
        || format!("{SPLIT_GAP}"),
    );

    // V0 / X01: indexed on an empty table, counters only, at zero.
    ok(init_index(&mut f, tid, K, lay));
    let v0 = entries(&f, KN);
    t.check(
        "X01 (V0)",
        v0 == [e("10", &"00".repeat(16)), e("11", &"00".repeat(16))] && under(&f, KN).len() == 3,
        || format!("{v0:?}"),
    );

    // V1 / X02.
    let id = create(&mut f, tid, "abc");
    t.check(
        "X02 (V1)",
        id == 173
            && entries(&f, ABC) == [e("802D", "")]
            && entries(&f, "8001/01/13/01/01120F1225123D") == [e("802D", "")]
            && counters(&f, K) == [Some((1, 1)), Some((1, 1))]
            && entries(&f, KN)[0] == e("10", "00000000000000010000000000000001")
            && entries(&f, "8001/0D") == [e("802D", "")],
        || format!("{:?} {:?}", entries(&f, ABC), counters(&f, K)),
    );

    // V2.
    create(&mut f, tid, "abd");
    t.check(
        "V2",
        entries(&f, "8001/01/13/00/01120F12251250") == [e("802E", "")]
            && counters(&f, K) == [Some((2, 2)), Some((2, 2))],
        || format!("{:?}", counters(&f, K)),
    );

    // V3 / X03: a second `abc` makes a bitmap.
    create(&mut f, tid, "abc");
    t.check(
        "X03 (V3)",
        entries(&f, ABC) == [e("8020", "0000A000")]
            && counters(&f, K) == [Some((3, 2)), Some((3, 2))]
            && ok(lookup(&f, tid, K, Sub::Whole, &hex("01120F1225123D"))) == set(&[173, 175]),
        || format!("{:?} {:?}", entries(&f, ABC), counters(&f, K)),
    );

    // V4 / X04: 173 → `xyz`, `abc` back to one record.
    ok(update_record_with(
        &mut f,
        tid,
        173,
        &rec(&[(K, "xyz")]),
        WriteWith::default(),
        lay,
    ));
    let xyz = ok(read_index(&f, tid, K))
        .into_iter()
        .filter(|((s, _), ids)| *s == Sub::Whole && ids == &set(&[173]))
        .count();
    t.check(
        "X04 (V4)",
        entries(&f, ABC) == [e("802F", "")]
            && xyz == 1
            && counters(&f, K) == [Some((3, 3)), Some((3, 3))],
        || format!("{:?} {:?}", entries(&f, ABC), counters(&f, K)),
    );

    // V5 / X05: deleting 174 removes the node `abd`.
    ok(delete_record(&mut f, tid, 174, lay));
    t.check(
        "X05 (V5)",
        under(&f, "8001/01/13/00/01120F12251250").is_empty()
            && under(&f, "8001/01/13/01/01120F12251250").is_empty()
            && counters(&f, K) == [Some((2, 2)), Some((2, 2))],
        || format!("{:?}", counters(&f, K)),
    );

    // V6 / X06: `ab cd ab`, one whole key, two distinct words.
    create(&mut f, tid, "ab cd ab");
    t.check(
        "X06 (V6)",
        entries(&f, "8001/01/13/00/01120F1225020A123D1250020A120F1225") == [e("8030", "")]
            && entries(&f, "8001/01/13/01/01120F1225") == [e("8030", "")]
            && entries(&f, "8001/01/13/01/01123D1250") == [e("8030", "")]
            && counters(&f, K) == [Some((3, 3)), Some((4, 4))]
            && entries(&f, "8001/0D") == [e("8020", "0001A000")],
        || format!("{:?} {:?}", counters(&f, K), entries(&f, "8001/0D")),
    );

    // V7 / X07: 41 × `zz`.
    for _ in 0..41 {
        create(&mut f, tid, "zz");
    }
    t.check(
        "X07 (V7)",
        entries(&f, ZZ) == [e("8020", "FFFE000003FFFFFF")]
            && counters(&f, K) == [Some((44, 4)), Some((45, 5))],
        || format!("{:?} {:?}", entries(&f, ZZ), counters(&f, K)),
    );
    // 🔸 §5: the number field, every record under its empty key `01`.
    t.check(
        "number index (🔸)",
        counters(&f, N) == [Some((44, 1)), Some((0, 0))]
            && ok(lookup(&f, tid, N, Sub::Whole, &[0x01])).len() == 44,
        || format!("{:?}", counters(&f, N)),
    );

    // V8 / X08: deleting every record removes both subtrees and `t/0D`.
    for id in ok(record_ids(&f, tid)) {
        ok(delete_record(&mut f, tid, id, lay));
    }
    t.check(
        "X08 (V8)",
        under(&f, KN).is_empty()
            && under(&f, "8001/01/14").is_empty()
            && under(&f, "8001/0D").is_empty()
            && counters(&f, K) == [None, None]
            && ok(record_bitmap(&f, tid)).is_empty(),
        || format!("{:?}", under(&f, KN).keys().collect::<Vec<_>>()),
    );

    // V9 (inferred from §2.2): 381 … 517, one 6-word chunk.
    set_counter(&mut f, 380);
    for _ in 381..=517 {
        create(&mut f, tid, "zz");
    }
    let v9 = format!("E0000000{}0000003F", "FFFFFFFF".repeat(4));
    t.check(
        "V9",
        entries(&f, ZZ) == [e("80E0", &v9)] && entries(&f, "8001/0D") == [e("80E0", &v9)],
        || format!("{:?}", entries(&f, ZZ)),
    );

    // V10 / X09: 392 … 508 deleted, two empty words kept in the chunk.
    for id in 392..=508 {
        ok(delete_record(&mut f, tid, id, lay));
    }
    let x09 = "E0000000000000FF0000000000000000E00000000000003F";
    t.check(
        "X09 (V10)",
        entries(&f, ZZ) == [e("80E0", x09)] && entries(&f, "8001/0D") == [e("80E0", x09)],
        || format!("{:?}", entries(&f, ZZ)),
    );

    // V11 / X10: 518, 519, then 931 … 937 after twelve empty words.
    create(&mut f, tid, "zz");
    create(&mut f, tid, "zz");
    set_counter(&mut f, 930);
    for _ in 931..=937 {
        create(&mut f, tid, "zz");
    }
    let x10 = [
        e("80E0", "E0000000000000FF0000000000000000E0000000000000FF"),
        e("8320", "000003F8"),
    ];
    t.check(
        "X10 (V11)",
        entries(&f, ZZ) == x10
            && entries(&f, "8001/0D") == x10
            && counters(&f, K) == [Some((29, 1)), Some((29, 1))]
            && ok(lookup(&f, tid, K, Sub::Words, &hex("0114AD14AD"))).len() == 29,
        || format!("{:?} {:?}", entries(&f, ZZ), counters(&f, K)),
    );
    t.report("REC-05");
}

const TEXTS: [&str; 9] = [
    "abc", "abd", "ab cd ab", "zz", "xyz", "", "Été", "a-b", "zz zz",
];
const NUMS: [&str; 6] = ["1", "2,5", "abc", "", "-3", "1000"];

fn random_rec(rng: &mut Rng) -> Record {
    rec(&[
        (K, TEXTS[rng.below(TEXTS.len())]),
        (N, NUMS[rng.below(NUMS.len())]),
    ])
}

/// After each random insert, edit or delete (and jumps of the record
/// counter, for chunk splits), the indexes kept up by the record writer
/// equal a full rebuild byte for byte, counters included, and `t/0D`
/// equals the record set's entries.
#[test]
fn incremental_equals_rebuild() {
    let lay = Layout::default();
    let (mut f, tid) = setup(1);
    let mut rng = Rng(0x5EED_0505_2026_1201);
    let mut live: BTreeSet<u32> = BTreeSet::new();
    let mut splits = 0;
    for step in 0..300 {
        let ids: Vec<u32> = live.iter().copied().collect();
        match rng.below(12) {
            0 => {
                let last = ok(fmstore::records::last_record_id(&f, tid));
                set_counter(&mut f, last + 32 * (1 + rng.below(16)) as u32);
            }
            1..=5 => {
                let r = random_rec(&mut rng);
                live.insert(ok(create_record_with(
                    &mut f,
                    tid,
                    &r,
                    WriteWith::default(),
                    lay,
                )));
            }
            6..=8 if !ids.is_empty() => {
                let id = ids[rng.below(ids.len())];
                ok(delete_record(&mut f, tid, id, lay));
                live.remove(&id);
            }
            _ if !ids.is_empty() => {
                let id = ids[rng.below(ids.len())];
                let r = random_rec(&mut rng);
                ok(update_record_with(
                    &mut f,
                    tid,
                    id,
                    &r,
                    WriteWith::default(),
                    lay,
                ));
            }
            _ => continue,
        }
        let mut full = f.clone();
        ok(build_index(&mut full, tid, K, Lang::French, lay));
        ok(build_index(&mut full, tid, N, Lang::French, lay));
        for node in ["8001/01/13", "8001/01/14"] {
            assert_eq!(under(&f, node), under(&full, node), "step {step}: {node}");
        }
        let idx = ok(read_index(&f, tid, K));
        let want = [Sub::Whole, Sub::Words].map(|s| Counters::of(&idx, s));
        let got = ok(read_counters(&f, tid, K));
        if !idx.is_empty() {
            assert_eq!(got, want.map(Some), "step {step}: counters");
        }
        let d: Vec<(Vec<u8>, Vec<u8>)> = under(&f, "8001/0D")
            .into_iter()
            .filter(|(k, _)| k.kind == ItemKind::Value)
            .map(|(k, v)| (k.full[2].clone(), v))
            .collect();
        assert_eq!(d, set_entries(&live), "step {step}: t/0D");
        assert_eq!(
            ok(record_ids(&f, tid)),
            live.iter().copied().collect::<Vec<_>>()
        );
        splits += usize::from(d.len() > 1);
    }
    assert!(splits > 0, "no split chunk exercised");
}
