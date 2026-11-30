//! SCH-04 v1.2 vectors (§2.1–§2.6, §3 T01–T14, R01–R12, §3.1 V01–V10), the graph
//! property test and the resolution property test. Synthetic buffers only.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use cal02::Locale;
use common::{Rng, Tally};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::occurrences::{
    CYCLE_MESSAGE, GRAPH_ADDED, GraphError, OccDef, SourcePath, add_source, create_occurrence,
    delete_occurrence, lp, read_occurrences, read_sources, rename_occurrence,
};
use fmstore::pages::check_links;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record, record_ids};
use fmstore::relations::{
    CREATE_1, CREATE_2, Criterion, DELETE_1, DELETE_2, Op, RelDef, SORT_1, SORT_2, SortEntry,
    TableData, VALUE_LIST, cascade, create_relationship, delete_record_cascade,
    delete_relationship, link_via_new_occurrence, proposed_occurrence_name, read_relationships,
    related, resolve, table_data, update_relationship,
};
use fmstore::stream::FullKey;
use fmstore::tables::{Author, OCCURRENCES, create_table, id_value, key_number, read_catalog};
use fmstore::text::{decode_text, encode_text};
use fmstore::tree::{ItemKey, ItemKind, build_items, scan_items};
use fmstore::update::{Layout, check_layout};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const D1: u32 = 1_065_089;
const D2: u32 = 1_065_090;
const D3: u32 = 1_065_091;
const L: Locale = Locale::FR_FR;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace()
        .flat_map(|w| {
            (0..w.len())
                .step_by(2)
                .map(move |i| ok(u8::from_str_radix(&w[i..i + 2], 16)))
        })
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

fn has_marker(f: &[u8], s: &str) -> bool {
    items(f).contains_key(&ItemKey::marker(p(s)))
}

fn under(f: &[u8], s: &str) -> usize {
    let pre = p(s);
    items(f).keys().filter(|k| k.full.starts_with(&pre)).count()
}

fn empty() -> Vec<u8> {
    ok(build_items(Header::new(0x1000), &[], Layout::default()))
}

fn clean(f: &[u8]) -> Result<(), String> {
    Header::open(f).map_err(|e| format!("open: {e:?}"))?;
    check_links(f).map_err(|e| format!("links: {e:?}"))?;
    match check_layout(f) {
        Ok(v) if v.is_empty() => Ok(()),
        r => Err(format!("layout: {r:?}")),
    }
}

fn num_field(f: &mut Vec<u8>, table: u32, name: &str, lay: Layout) -> u32 {
    ok(create_field(
        f,
        table,
        name,
        &NewField::standard(DataType::Number),
        WHO,
        lay,
    ))
    .0
}

fn rec(vals: &[(u16, &str)]) -> Record {
    let mut r = Record::default();
    for &(f, v) in vals {
        r.fields.entry(f).or_default().insert(1, v.into());
    }
    r
}

/// The §3 base: `cal03_test` (8001, D1) with `a` = 6, `b` = 7 and `rel`
/// (8002, D2) with `k` = 6, `v` = 7, all Number; relationship 1 `a = k`.
fn base() -> Vec<u8> {
    let lay = Layout::default();
    let mut f = empty();
    ok(create_table(&mut f, "cal03_test", WHO, lay));
    ok(create_table(&mut f, "rel", WHO, lay));
    assert_eq!(num_field(&mut f, 129, "a", lay), 6);
    assert_eq!(num_field(&mut f, 129, "b", lay), 7);
    assert_eq!(num_field(&mut f, 130, "k", lay), 6);
    assert_eq!(num_field(&mut f, 130, "v", lay), 7);
    ok(create_relationship(&mut f, &eq_ak(), WHO, lay));
    f
}

fn crit(op: Op, f1: u32, f2: u32) -> Criterion {
    Criterion {
        op,
        field1: f1,
        field2: f2,
    }
}

fn eq_ak() -> RelDef {
    RelDef::new(D1, D2, vec![crit(Op::Eq, 6, 6)])
}

/// Items without metadata (`FC…`) and the relationship header `00`.
fn structure(f: &[u8]) -> BTreeMap<ItemKey, Vec<u8>> {
    items(f)
        .into_iter()
        .filter(|(k, _)| !k.full.iter().any(|s| s.first() == Some(&0xFC)))
        .filter(|(k, _)| k.full != p("03/FB/01/00"))
        .collect()
}

#[test]
fn sch04_vectors() {
    let mut t = Tally::default();
    let lay = Layout::default();

    // §2.1 notation.
    t.check(
        "§2.1 length-prefixed",
        lp(D2) == Some(hex("0403D00002"))
            && lp(130) == Some(hex("03028002"))
            && lp(7) == Some(hex("020107"))
            && id_value(2) == Some(hex("0102")),
        || format!("{:02X?}", lp(D2)),
    );

    // §2.2 definition decoding.
    let t11 = hex("02 0100 03028002 437A0000 42940000 43030000 42DE0000 0000005000000000 787878FF");
    let d = OccDef::parse(&t11);
    t.check(
        "§2.2 definition decode",
        d.is_some_and(|d| {
            d.source == 0
                && d.table == 130
                && d.frame == [250.0, 74.0, 131.0, 111.0]
                && d.unknown == GRAPH_ADDED
                && d.color == [0x78, 0x78, 0x78, 0xFF]
                && d.encode() == Some(t11.clone())
        }),
        || format!("{d:?}"),
    );
    let f0 = base();
    t.check(
        "§2.2 table occurrence (20, 20, 131, 111)",
        val(&f0, "03/11/05/D00001/02")
            == Some(hex(
                "02 0100 03028001 41A00000 41A00000 43030000 42DE0000 0000000000000000 787878FF",
            )),
        || format!("{:02X?}", val(&f0, "03/11/05/D00001/02")),
    );
    let oc = ok(read_catalog(&f0, &OCCURRENCES));
    t.check(
        "§2.2 header, newest first",
        oc.last_id == Some(D2)
            && oc.count == 2
            && oc.order == BTreeMap::from([(1, D2), (2, D1)])
            && val(&f0, "03/11/01/00") == Some(hex("03D00002")),
        || format!("{:?}", oc.order),
    );

    // T01.
    t.check(
        "T01",
        val(&f0, "03/FB/05/01/02") == Some(hex("0403D00001 0403D00002 00000000 00000000 00000000"))
            && val(&f0, "03/FB/05/01/03/01") == Some(hex("00 020106 020106"))
            && val(&f0, "03/FB/01/00") == Some(hex("0101"))
            && val(&f0, "03/FB/01/04") == Some(hex("00000001")),
        || format!("{:02X?}", val(&f0, "03/FB/05/01/02")),
    );
    t.check(
        "T01 derived",
        val(&f0, "03/11/05/D00001/FB/D00002") == Some(hex("0101"))
            && val(&f0, "03/11/05/D00002/FB/D00001") == Some(hex("0101"))
            && val(&f0, "03/11/01/08/D00001/D00002") == Some(hex("0101"))
            && val(&f0, "03/11/01/08/D00002/D00001") == Some(hex("0101"))
            && val(&f0, "03/11/01/0E/8001/06/00") == Some(hex("0321020106"))
            && val(&f0, "03/11/01/0E/8002/06/00") == Some(hex("0321020106"))
            && has_marker(&f0, "03/11/01/0E/8001/00/06/D00001/D00002")
            && has_marker(&f0, "03/11/01/0E/8002/00/06/D00002/D00001"),
        String::new,
    );

    // T02–T05 options.
    for (id, flag, want) in [
        ("T02", CREATE_2, "00000010"),
        ("T03", CREATE_1, "00000020"),
        ("T04", DELETE_2, "00000001"),
        ("T05", DELETE_1, "00000002"),
    ] {
        let mut f = f0.clone();
        let def = RelDef {
            flags: flag,
            ..eq_ak()
        };
        ok(update_relationship(&mut f, 1, &def, WHO, lay));
        let v = val(&f, "03/FB/05/01/02").unwrap_or_default();
        t.check(id, v.len() == 22 && v.ends_with(&hex(want)), || {
            format!("{v:02X?}")
        });
    }

    // T06 operators: only the first byte changes.
    for (op, code) in [
        (Op::Ne, 1u8),
        (Op::Lt, 2),
        (Op::Le, 3),
        (Op::Gt, 4),
        (Op::Ge, 5),
        (Op::All, 6),
    ] {
        let mut f = f0.clone();
        let before = structure(&f);
        ok(update_relationship(
            &mut f,
            1,
            &RelDef::new(D1, D2, vec![crit(op, 6, 6)]),
            WHO,
            lay,
        ));
        let after = structure(&f);
        let changed: Vec<&ItemKey> = after
            .iter()
            .filter(|(k, v)| before.get(*k) != Some(v))
            .map(|(k, _)| k)
            .collect();
        t.check(
            &format!("T06 {op:?}"),
            val(&f, "03/FB/05/01/03/01") == Some([vec![code], hex("020106 020106")].concat())
                && changed == [&ItemKey::value(p("03/FB/05/01/03/01"))]
                && Op::from_code(code) == op
                && op.code() == code,
            || format!("{changed:?}"),
        );
    }

    // T07–T09 sorts.
    let mut f = f0.clone();
    let def = RelDef {
        sort2: vec![SortEntry::new(D2, 7, false)],
        flags: SORT_2,
        ..eq_ak()
    };
    ok(update_relationship(&mut f, 1, &def, WHO, lay));
    t.check(
        "T07",
        val(&f, "03/FB/05/01/02")
            == Some(hex(
                "0403D00001 0403D00002 00000001 0403D00002 020107 0001 020100 020100 0001 00 00 00000000 00000000 00000040",
            ))
            && has_marker(&f, "03/11/01/0E/8002/00/07/D00002/D00001")
            && val(&f, "03/11/01/0E/8002/07/00") == Some(hex("0321020107")),
        || format!("{:02X?}", val(&f, "03/FB/05/01/02")),
    );
    let def = RelDef {
        sort2: vec![SortEntry::new(D2, 7, false), SortEntry::new(D2, 6, true)],
        flags: SORT_2,
        ..eq_ak()
    };
    ok(update_relationship(&mut f, 1, &def, WHO, lay));
    let v = val(&f, "03/FB/05/01/02").unwrap_or_default();
    t.check(
        "T08",
        v.len() == 70
            && v[10..14] == hex("00000002")
            && v[38..62] == hex("0403D00002 020106 0001 020100 020100 0001 00 01 00000000")
            && ok(read_relationships(&f)).rels[&1].def == def,
        || format!("{v:02X?}"),
    );
    let mut f = f0.clone();
    let def = RelDef {
        sort1: vec![SortEntry::new(D1, 1, false)],
        flags: SORT_1,
        ..eq_ak()
    };
    ok(update_relationship(&mut f, 1, &def, WHO, lay));
    let v = val(&f, "03/FB/05/01/02").unwrap_or_default();
    t.check(
        "T09",
        v[10..26] == hex("00000000 00000001 0403D00001 020101")
            && v.ends_with(&hex("00000080"))
            && v.len() == 46,
        || format!("{v:02X?}"),
    );
    // FND-04 §2.9: the five entries of `srt3` (variable length), on D2.
    let entries = "0403D00002 020106 0001 020100 020100 0001 020101 02 00000000 \
         0403D00002 020107 0001 020100 020100 0001 00 01 00000000 \
         0403D00002 02010C 0001 020100 020100 0001 00 00 00000018 \
         0403D00002 02010E 0001 0403D00002 020110 0001 00 00 00000018 \
         0403D00002 02010F 0001 020100 020100 0001 00 00 00000018";
    let b = hex(&format!(
        "0403D00001 0403D00002 00000005 {entries} 00000000 00000040"
    ));
    let def = RelDef::parse(&b);
    let s = def.as_ref().map(|d| d.sort2.clone()).unwrap_or_default();
    t.check(
        "FND-04 §2.9 sort entries",
        s.len() == 5
            && (s[0].value_list, s[0].direction) == (Some(1), VALUE_LIST)
            && s[1].direction == 1
            && s[2].lang() == Some(fmcollate::Language::French)
            && s[3].summary == Some((D2, 16))
            && s.iter().map(|e| e.field).eq([6, 7, 12, 14, 15])
            && def.and_then(|d| d.encode()) == Some(b),
        || format!("{s:?}"),
    );

    // T10 a second criterion.
    let mut f = f0.clone();
    ok(update_relationship(
        &mut f,
        1,
        &RelDef::new(D1, D2, vec![crit(Op::Eq, 6, 6), crit(Op::Lt, 7, 7)]),
        WHO,
        lay,
    ));
    t.check(
        "T10",
        val(&f, "03/FB/05/01/03/02") == Some(hex("02 020107 020107"))
            && val(&f, "03/11/01/0E/8001/07/00") == Some(hex("0321020107"))
            && has_marker(&f, "03/11/01/0E/8001/00/07/D00001/D00002"),
        String::new,
    );

    // T11 add occurrence `rel 2`.
    let mut f = f0.clone();
    let def = OccDef {
        frame: [250.0, 74.0, 131.0, 111.0],
        unknown: GRAPH_ADDED,
        ..OccDef::new(0, 130)
    };
    let d3 = ok(create_occurrence(&mut f, "rel 2", &def, WHO, lay));
    let oc = ok(read_catalog(&f, &OCCURRENCES));
    t.check(
        "T11",
        d3 == D3
            && val(&f, "03/11/05/D00003/02") == Some(t11.clone())
            && val(&f, "03/11/01/00") == Some(hex("03D00003"))
            && oc.count == 3
            && oc.order == BTreeMap::from([(1, D3), (2, D2), (3, D1)])
            && oc.names.values().filter(|&&i| i == D3).count() == 1
            && decode_text(&val(&f, "03/11/05/D00003/10").unwrap_or_default()).ok()
                == Some("rel 2".into()),
        || format!("{:?}", oc.order),
    );
    let pre12 = f.clone();

    // T12 relationship 2 `cal03_test::a = rel 2::k`.
    let r2 = ok(create_relationship(
        &mut f,
        &RelDef::new(D1, D3, vec![crit(Op::Eq, 6, 6)]),
        WHO,
        lay,
    ));
    let route = |f: &[u8], a: &str, b: &str| val(f, &format!("03/11/01/08/{a}/{b}"));
    let table = [
        ("D00001", "D00002", "0101"),
        ("D00001", "D00003", "0102"),
        ("D00002", "D00001", "0101"),
        ("D00002", "D00003", "0101"),
        ("D00003", "D00001", "0102"),
        ("D00003", "D00002", "0102"),
    ];
    t.check(
        "T12",
        r2 == 2
            && table
                .iter()
                .all(|(a, b, v)| route(&f, a, b) == Some(hex(v)))
            && under(&f, "03/11/01/08") == 3 + 1 + 6
            && val(&f, "03/11/05/D00001/FB/D00003") == Some(hex("0102"))
            && val(&f, "03/11/05/D00003/FB/D00001") == Some(hex("0102"))
            && val(&f, "03/FB/01/00") == Some(hex("0102"))
            && val(&f, "03/FB/01/04") == Some(hex("00000002"))
            && has_marker(&f, "03/11/01/0E/8001/00/06/D00001/D00003")
            && has_marker(&f, "03/11/01/0E/8002/00/06/D00003/D00001"),
        || format!("{:?}", under(&f, "03/11/01/08")),
    );

    // T13 delete it: the inverse.
    ok(delete_relationship(&mut f, 2, WHO, lay));
    t.check(
        "T13",
        structure(&f) == structure(&pre12)
            && val(&f, "03/FB/01/00") == Some(hex("0102"))
            && val(&f, "03/FB/01/04") == Some(hex("00000001")),
        String::new,
    );
    let r3 = ok(create_relationship(
        &mut f,
        &RelDef::new(D3, D1, vec![crit(Op::Eq, 6, 6)]),
        WHO,
        lay,
    ));
    t.check("T13 id not reused", r3 == 3, || format!("{r3}"));

    // T14 external occurrence.
    let mut f = f0.clone();
    let s = ok(add_source(
        &mut f,
        "s4_extsrc",
        &[SourcePath::file("s4_extsrc")],
        WHO,
        lay,
    ));
    let x = ok(create_occurrence(
        &mut f,
        "ext",
        &OccDef::new(s, 129),
        WHO,
        lay,
    ));
    let paths = [
        hex("00000001 04"),
        encode_text("file"),
        hex("00 09"),
        encode_text("s4_extsrc"),
    ]
    .concat();
    let srcs = ok(read_sources(&f));
    t.check(
        "T14",
        s == 1
            && val(&f, "03/11/05/D00003/02")
                .is_some_and(|v| v.starts_with(&hex("02 0101 03028001")))
            && x == D3
            && val(&f, "20/05/01/10") == Some(encode_text("s4_extsrc"))
            && val(&f, "20/05/01/82") == Some(paths)
            && val(&f, "20/01/00") == Some(hex("0101"))
            && val(&f, "20/01/04") == Some(hex("00000001"))
            && srcs[&1].paths[0].display() == "file:s4_extsrc",
        || format!("{:02X?}", val(&f, "20/05/01/82")),
    );
    t.check(
        "T14 relationship to external",
        create_relationship(
            &mut f,
            &RelDef::new(D1, D3, vec![crit(Op::Eq, 6, 6)]),
            WHO,
            lay,
        ) == Ok(2)
            && val(&f, "03/11/01/08/D00001/D00003") == Some(hex("0102"))
            && under(&f, "03/11/01/0E/8001/00/06") == 1 + 1 + 2,
        String::new,
    );
    t.check(
        "errors",
        create_occurrence(&mut f, "x", &OccDef::new(5, 129), WHO, lay)
            == Err(GraphError::NoSource(5))
            && create_occurrence(&mut f, "x", &OccDef::new(0, 140), WHO, lay)
                == Err(GraphError::NoTable(140))
            && create_relationship(
                &mut f,
                &RelDef::new(D2, D3, vec![crit(Op::Eq, 6, 6)]),
                WHO,
                lay,
            ) == Err(GraphError::Cycle(D2, D3))
            && create_relationship(
                &mut f,
                &RelDef::new(D2, D2, vec![crit(Op::Eq, 6, 6)]),
                WHO,
                lay,
            ) == Err(GraphError::SameOccurrence)
            && create_relationship(&mut f, &RelDef::new(D1, 9, vec![]), WHO, lay)
                == Err(GraphError::NoOccurrence(9)),
        String::new,
    );

    // R01–R10, on the §3 data.
    let src = TableData {
        globals: Default::default(),
        types: typed(&[(6, DataType::Number), (7, DataType::Number)]),
        records: (1..=3).map(|i| (i, rec(&[(6, "100")]))).collect(),
    };
    let dst = TableData {
        globals: Default::default(),
        types: typed(&[(6, DataType::Number), (7, DataType::Number)]),
        records: vec![
            (1, rec(&[(6, "7"), (7, "20")])),
            (2, rec(&[(6, "7"), (7, "5")])),
            (3, rec(&[(6, "100"), (7, "1")])),
        ],
    };
    let data = BTreeMap::from([(D1, &src), (D2, &dst)]);
    let kv = |ids: &[u32], f: u16| -> Vec<String> {
        ids.iter()
            .map(|i| dst.records[*i as usize - 1].1.fields[&f][&1].clone())
            .collect()
    };
    let r = |def: &RelDef| related(def, D1, &src.records[0].1, &data, &L).unwrap_or_default();
    let one = |op| RelDef::new(D1, D2, vec![crit(op, 6, 6)]);
    let sorted = |op, e: SortEntry| RelDef {
        sort2: vec![e],
        flags: SORT_2,
        ..one(op)
    };
    for (id, def, first, vs) in [
        ("R01", one(Op::Eq), "100:1", vec!["1"]),
        ("R02", one(Op::Ne), "7:20", vec!["20", "5"]),
        ("R03", one(Op::All), "7:20", vec!["20", "5", "1"]),
        ("R04", one(Op::Le), "100:1", vec!["1"]),
        ("R05", one(Op::Gt), "7:20", vec!["20", "5"]),
        ("R06", one(Op::Ge), "7:20", vec!["20", "5", "1"]),
        (
            "R07",
            RelDef::new(D1, D2, vec![crit(Op::Eq, 6, 6), crit(Op::Lt, 7, 7)]),
            "",
            vec![],
        ),
        (
            "R08",
            sorted(Op::Ne, SortEntry::new(D2, 7, false)),
            "7:5",
            vec!["5", "20"],
        ),
        (
            "R09",
            sorted(Op::Ne, SortEntry::new(D2, 7, true)),
            "7:20",
            vec!["20", "5"],
        ),
        (
            "R10",
            sorted(Op::All, SortEntry::new(D2, 6, true)),
            "100:1",
            vec!["1", "20", "5"],
        ),
    ] {
        let ids = r(&def);
        let got_first = ids
            .first()
            .map(|&i| format!("{}:{}", kv(&[i], 6)[0], kv(&[i], 7)[0]))
            .unwrap_or_default();
        t.check(
            id,
            got_first == first && kv(&ids, 7) == vs && ids.len() == vs.len(),
            || format!("{got_first} {:?}", kv(&ids, 7)),
        );
    }
    t.check(
        "R10 k order",
        kv(&r(&sorted(Op::All, SortEntry::new(D2, 6, true))), 6) == ["100", "7", "7"],
        String::new,
    );
    t.check(
        "reverse side (CAL-03 §2.6)",
        related(&eq_ak(), D2, &dst.records[2].1, &data, &L) == Some(vec![1, 2, 3])
            && related(&eq_ak(), D2, &dst.records[0].1, &data, &L) == Some(vec![])
            && related(&one(Op::Gt), D2, &dst.records[0].1, &data, &L) == Some(vec![1, 2, 3]),
        String::new,
    );
    t.check(
        "resolve one hop",
        resolve(&[&eq_ak()], D1, &src.records[0].1, &data, &L) == Some(vec![3]),
        String::new,
    );
    let hop2 = RelDef::new(D1, D3, vec![crit(Op::Eq, 6, 6)]);
    let data3 = BTreeMap::from([(D1, &src), (D2, &dst), (D3, &dst)]);
    t.check(
        "resolve two hops (🔸)",
        resolve(&[&eq_ak(), &hop2], D2, &dst.records[2].1, &data3, &L) == Some(vec![3])
            && resolve(&[&eq_ak(), &hop2], D2, &dst.records[0].1, &data3, &L) == Some(vec![])
            && resolve(&[&hop2], D2, &dst.records[0].1, &data3, &L).is_none(),
        String::new,
    );

    // R11 / R12 cascade.
    let del = RelDef {
        flags: DELETE_2,
        ..eq_ak()
    };
    t.check(
        "R11 pure",
        cascade(&del, D1, &src.records[0].1, &data, &L) == [3]
            && cascade(&eq_ak(), D1, &src.records[0].1, &data, &L).is_empty()
            && cascade(&del, D2, &dst.records[2].1, &data, &L).is_empty(),
        String::new,
    );
    for (id, flags, want) in [("R11", DELETE_2, vec![1u32, 2]), ("R12", 0, vec![1, 2, 3])] {
        let mut f = f0.clone();
        ok(update_relationship(
            &mut f,
            1,
            &RelDef { flags, ..eq_ak() },
            WHO,
            lay,
        ));
        for _ in 0..3 {
            ok(create_record(
                &mut f,
                129,
                &rec(&[(6, "100")]),
                &FieldInfo::default(),
                lay,
            ));
        }
        for (k, v) in [("7", "20"), ("7", "5"), ("100", "1")] {
            ok(create_record(
                &mut f,
                130,
                &rec(&[(6, k), (7, v)]),
                &FieldInfo::default(),
                lay,
            ));
        }
        let td = ok(table_data(&f, 130));
        let done = ok(delete_record_cascade(&mut f, D1, 1, &L, lay));
        t.check(
            id,
            ok(record_ids(&f, 130)) == want
                && ok(record_ids(&f, 129)) == [2, 3]
                && [6, 7].map(|f| td.types.get(&f)) == [Some(&DataType::Number); 2]
                && done.len() == 1 + 3 - want.len()
                && clean(&f).is_ok(),
            || format!("{:?} {done:?}", ok(record_ids(&f, 130))),
        );
    }

    // Occurrence rename and delete.
    let mut f = pre12.clone();
    ok(create_relationship(
        &mut f,
        &RelDef::new(D1, D3, vec![crit(Op::Eq, 6, 6)]),
        WHO,
        lay,
    ));
    ok(rename_occurrence(&mut f, D3, "rel bis", WHO, lay));
    let renamed = ok(read_occurrences(&f))[&D3].name == "rel bis";
    ok(delete_occurrence(&mut f, D3, WHO, lay));
    let oc = ok(read_catalog(&f, &OCCURRENCES));
    t.check(
        "occurrence rename / delete",
        renamed
            && rename_occurrence(&mut f.clone(), D2, "CAL03_TEST", WHO, lay).is_err()
            && structure(&f)
                .keys()
                .all(|k| !k.full.contains(&hex("D00003")))
            && oc.order == BTreeMap::from([(1, D2), (2, D1)])
            && oc.count == 2
            && oc.last_id == Some(D3)
            && ok(read_relationships(&f)).rels.len() == 1
            && clean(&f).is_ok(),
        || format!("{:?}", oc.order),
    );

    t.report("SCH-04 v1.0");
}

fn typed(fs: &[(u16, DataType)]) -> BTreeMap<u16, DataType> {
    fs.iter().copied().collect()
}

/// SCH-04 v1.1 §3.1 V01–V09, on the `s41` data. Fields of `cal03_test`:
/// a 6, d1 8, m1 9, at 10, id1 11; of `rel`: k 6, d2 8, kt 9, m2 10,
/// cmap 11, ve 12, id2 13.
#[test]
fn sch04_v11_vectors() {
    use DataType::{Date, Number, Text};
    let mut t = Tally::default();
    let lay = Layout::default();
    let a = TableData {
        globals: Default::default(),
        types: typed(&[(6, Number), (8, Date), (9, Text), (10, Text), (11, Number)]),
        records: (1..=3)
            .map(|i| {
                let id = i.to_string();
                let r = rec(&[
                    (6, "100"),
                    (8, "15/01/2020"),
                    (9, "7\rx"),
                    (10, "100"),
                    (11, &id),
                ]);
                (i, r)
            })
            .collect(),
    };
    let b = TableData {
        globals: Default::default(),
        types: typed(&[
            (6, Number),
            (8, Date),
            (9, Text),
            (10, Text),
            (11, Number),
            (12, Number),
            (13, Number),
        ]),
        records: [
            ("7", "01/02/2020", "7", "100\rx", "3", "1"),
            ("7", "20/01/2020", "7", "y\r100", "1", ""),
            ("100", "10/01/2020", "100", "z", "2", "3"),
        ]
        .into_iter()
        .zip(1u32..)
        .map(|((k, d2, kt, m2, cmap, ve), i)| {
            let id = i.to_string();
            let r = rec(&[
                (6, k),
                (8, d2),
                (9, kt),
                (10, m2),
                (11, cmap),
                (12, ve),
                (13, &id),
            ]);
            (i, r)
        })
        .collect(),
    };
    let data = BTreeMap::from([(D1, &a), (D2, &b), (D3, &a)]);
    let s = &a.records[0].1;
    let from_a = |def: &RelDef| related(def, D1, s, &data, &L);
    let one = |op, f1, f2| RelDef::new(D1, D2, vec![crit(op, f1, f2)]);

    t.check(
        "V01 dates compare as dates",
        from_a(&one(Op::Lt, 8, 8)) == Some(vec![1, 2]),
        || format!("{:?}", from_a(&one(Op::Lt, 8, 8))),
    );
    let gt = one(Op::Gt, 6, 6);
    let v03: Vec<_> = b
        .records
        .iter()
        .map(|r| related(&gt, D2, &r.1, &data, &L))
        .collect();
    t.check(
        "V03 from the other side",
        v03 == [Some(vec![1, 2, 3]), Some(vec![1, 2, 3]), Some(vec![])],
        || format!("{v03:?}"),
    );
    t.check(
        "V04 multi-line left",
        from_a(&one(Op::Eq, 9, 9)) == Some(vec![1, 2]),
        || format!("{:?}", from_a(&one(Op::Eq, 9, 9))),
    );
    t.check(
        "V05 multi-line right",
        from_a(&one(Op::Eq, 10, 10)) == Some(vec![1, 2]),
        || format!("{:?}", from_a(&one(Op::Eq, 10, 10))),
    );
    let v06 = RelDef {
        sort2: vec![SortEntry::new(D2, 12, false)],
        flags: SORT_2,
        ..one(Op::All, 6, 6)
    };
    let desc = RelDef {
        sort2: vec![SortEntry::new(D2, 12, true)],
        ..v06.clone()
    };
    let by_list = RelDef {
        sort2: vec![SortEntry {
            direction: VALUE_LIST,
            ..SortEntry::new(D2, 12, false)
        }],
        ..v06.clone()
    };
    t.check(
        "V06 empty sorts first",
        from_a(&v06) == Some(vec![2, 1, 3])
            && from_a(&desc) == Some(vec![3, 1, 2])
            && from_a(&by_list) == Some(vec![2, 1, 3]),
        || format!("{:?} {:?}", from_a(&v06), from_a(&desc)),
    );
    let ab = one(Op::Ne, 6, 6);
    let bc = RelDef::new(D2, D3, vec![crit(Op::Eq, 11, 11)]);
    let v07 = resolve(&[&ab, &bc], D1, s, &data, &L);
    t.check(
        "V07 A → B → C",
        from_a(&ab) == Some(vec![1, 2])
            && v07 == Some(vec![1, 3])
            && v07.as_ref().and_then(|v| v.first()) == Some(&1),
        || format!("{v07:?}"),
    );
    // Through every B record, each C once, in C's sort.
    let all_bc = RelDef {
        sort2: vec![SortEntry::new(D3, 11, true)],
        flags: SORT_2,
        ..RelDef::new(D2, D3, vec![crit(Op::All, 11, 11)])
    };
    t.check(
        "V07 union once, sorted (🔸)",
        resolve(&[&one(Op::All, 6, 6), &all_bc], D1, s, &data, &L) == Some(vec![3, 2, 1]),
        String::new,
    );

    // V08 on a file: cal03_test → rel → Cc, then cal03_test = Cc.
    let mut f = base();
    let cc = ok(create_occurrence(
        &mut f,
        "Cc",
        &OccDef::new(0, 129),
        WHO,
        lay,
    ));
    ok(create_relationship(
        &mut f,
        &RelDef::new(D2, cc, vec![crit(Op::Eq, 6, 6)]),
        WHO,
        lay,
    ));
    let cyc = RelDef::new(D1, cc, vec![crit(Op::Eq, 6, 6)]);
    let before = f.clone();
    let err = create_relationship(&mut f, &cyc, WHO, lay);
    let linked = link_via_new_occurrence(&mut f, &cyc, WHO, lay);
    let occs = ok(read_occurrences(&f));
    t.check(
        "V08 cycle refused",
        err == Err(GraphError::Cycle(D1, cc))
            && err.as_ref().err().map(ToString::to_string).as_deref() == Some(CYCLE_MESSAGE)
            && CYCLE_MESSAGE.starts_with("Il ne peut y avoir plus d'un chemin")
            && ok(proposed_occurrence_name(&before, cc)) == "Cc 2"
            && linked.as_ref().is_ok_and(|&(o, _)| {
                occs[&o].name == "Cc 2" && occs[&o].def.map(|d| d.table) == Some(129)
            })
            && clean(&f).is_ok(),
        || format!("{err:?} {linked:?}"),
    );

    // V09: cascades chain, cal03_test → rel (a = k) → Cy (cmap = id1).
    let mut f = base();
    let id1 = num_field(&mut f, 129, "id1", lay);
    let cmap = num_field(&mut f, 130, "cmap", lay);
    let cy = ok(create_occurrence(
        &mut f,
        "Cy",
        &OccDef::new(0, 129),
        WHO,
        lay,
    ));
    ok(update_relationship(
        &mut f,
        1,
        &RelDef {
            flags: DELETE_2,
            ..eq_ak()
        },
        WHO,
        lay,
    ));
    ok(create_relationship(
        &mut f,
        &RelDef {
            flags: DELETE_2,
            ..RelDef::new(D2, cy, vec![crit(Op::Eq, cmap, id1)])
        },
        WHO,
        lay,
    ));
    let (id1, cmap) = (id1 as u16, cmap as u16);
    for i in ["1", "2", "3"] {
        ok(create_record(
            &mut f,
            129,
            &rec(&[(6, "100"), (id1, i)]),
            &FieldInfo::default(),
            lay,
        ));
    }
    for (k, c) in [("7", "3"), ("7", "1"), ("100", "2")] {
        ok(create_record(
            &mut f,
            130,
            &rec(&[(6, k), (cmap, c)]),
            &FieldInfo::default(),
            lay,
        ));
    }
    let done = ok(delete_record_cascade(&mut f, D1, 1, &L, lay));
    t.check(
        "V09 cascades chain",
        ok(record_ids(&f, 129)) == [3]
            && ok(record_ids(&f, 130)) == [1, 2]
            && done == [(129, 1), (130, 3), (129, 2)]
            && clean(&f).is_ok(),
        || format!("{done:?}"),
    );

    // V10 (v1.2): the cascade follows the delete options of every
    // occurrence of the deleted record's table. `Ad` (cal03_test) to `Rz`
    // (rel) by `a = k`, delete on `Rz`; relationship 1 has none.
    let mut f = base();
    let ad = ok(create_occurrence(
        &mut f,
        "Ad",
        &OccDef::new(0, 129),
        WHO,
        lay,
    ));
    let rz = ok(create_occurrence(
        &mut f,
        "Rz",
        &OccDef::new(0, 130),
        WHO,
        lay,
    ));
    ok(create_relationship(
        &mut f,
        &RelDef {
            flags: DELETE_2,
            ..RelDef::new(ad, rz, vec![crit(Op::Eq, 6, 6)])
        },
        WHO,
        lay,
    ));
    for _ in 0..3 {
        ok(create_record(
            &mut f,
            129,
            &rec(&[(6, "100")]),
            &FieldInfo::default(),
            lay,
        ));
    }
    for k in ["7", "7", "100"] {
        ok(create_record(
            &mut f,
            130,
            &rec(&[(6, k)]),
            &FieldInfo::default(),
            lay,
        ));
    }
    let done = ok(delete_record_cascade(&mut f, D1, 1, &L, lay));
    t.check(
        "V10 other occurrences",
        ok(record_ids(&f, 129)) == [2, 3]
            && ok(record_ids(&f, 130)) == [1, 2]
            && done == [(129, 1), (130, 3)]
            && clean(&f).is_ok(),
        || format!("{done:?}"),
    );

    t.report("SCH-04 v1.2");
}

/// Reference graph state.
#[derive(Default)]
struct Model {
    /// occurrence → (name, table)
    occs: BTreeMap<u32, (String, u32)>,
    rels: BTreeMap<u32, RelDef>,
}

impl Model {
    fn connected(&self, a: u32, b: u32, except: Option<u32>) -> bool {
        let mut seen = BTreeSet::from([a]);
        let mut stack = vec![a];
        while let Some(o) = stack.pop() {
            for (id, r) in &self.rels {
                if Some(*id) == except {
                    continue;
                }
                if let Some(n) = r.other(o)
                    && seen.insert(n)
                {
                    stack.push(n);
                }
            }
        }
        seen.contains(&b)
    }

    /// The first relationship on the unique path a → b, by depth-first
    /// search.
    fn first(&self, a: u32, b: u32) -> Option<u32> {
        fn walk(m: &Model, at: u32, b: u32, from: Option<u32>) -> bool {
            at == b
                || m.rels
                    .iter()
                    .filter(|(id, _)| Some(**id) != from)
                    .any(|(id, r)| r.other(at).is_some_and(|n| walk(m, n, b, Some(*id))))
        }
        self.rels
            .iter()
            .find(|(id, r)| r.other(a).is_some_and(|n| walk(self, n, b, Some(**id))))
            .map(|(id, _)| *id)
    }
}

fn key(n: u32) -> Vec<u8> {
    key_number(n).unwrap_or_default()
}

fn check_model(f: &[u8], m: &Model, ever_o: &BTreeSet<u32>, ever_r: &BTreeSet<u32>, step: usize) {
    if let Err(e) = clean(f) {
        panic!("step {step}: {e}");
    }
    let it = items(f);
    let occs = ok(read_occurrences(f));
    let got: BTreeMap<u32, (String, u32)> = occs
        .values()
        .map(|o| (o.id, (o.name.clone(), o.def.map_or(0, |d| d.table))))
        .collect();
    assert_eq!(got, m.occs, "step {step}");
    let oc = ok(read_catalog(f, &OCCURRENCES));
    assert_eq!(oc.count as usize, m.occs.len(), "step {step}");
    assert_eq!(oc.last_id, ever_o.last().copied(), "step {step}");
    let order: Vec<u32> = oc.order.values().copied().collect();
    let mut want_order: Vec<u32> = m.occs.keys().copied().collect();
    want_order.reverse();
    assert_eq!(order, want_order, "step {step}: newest first");
    assert_eq!(
        oc.order.keys().copied().collect::<Vec<_>>(),
        (1..=m.occs.len() as u32).collect::<Vec<_>>()
    );
    let rc = ok(read_relationships(f));
    let got: BTreeMap<u32, RelDef> = rc.rels.iter().map(|(&i, r)| (i, r.def.clone())).collect();
    assert_eq!(got, m.rels, "step {step}");
    assert_eq!(rc.count as usize, m.rels.len(), "step {step}");
    assert_eq!(rc.last_id, ever_r.last().copied(), "step {step}");

    // Route table.
    let r08 = p("03/11/01/08");
    let got: BTreeMap<(u32, u32), Vec<u8>> = it
        .iter()
        .filter(|(k, _)| k.kind == ItemKind::Value && k.full.starts_with(&r08))
        .map(|(k, v)| {
            assert_eq!(k.full.len(), 6, "step {step}");
            let n = |s: &[u8]| fmstore::tables::parse_key_number(s).unwrap_or(0);
            ((n(&k.full[4]), n(&k.full[5])), v.clone())
        })
        .collect();
    let mut want = BTreeMap::new();
    for &a in m.occs.keys() {
        for &b in m.occs.keys() {
            if let (true, Some(r)) = (a != b, m.first(a, b)) {
                want.insert((a, b), id_value(r).unwrap_or_default());
            }
        }
    }
    assert_eq!(got, want, "step {step}: routes");
    assert_eq!(
        it.contains_key(&ItemKey::marker(r08)),
        !want.is_empty(),
        "step {step}"
    );

    // FB.
    for &o in m.occs.keys() {
        let fb: FullKey = [p("03/11/05"), vec![key(o)], vec![vec![0xFB]]].concat();
        let got: BTreeMap<Vec<u8>, Vec<u8>> = it
            .iter()
            .filter(|(k, _)| k.kind == ItemKind::Value && k.full.starts_with(&fb))
            .map(|(k, v)| (k.full[fb.len()].clone(), v.clone()))
            .collect();
        let want: BTreeMap<Vec<u8>, Vec<u8>> = m
            .rels
            .iter()
            .filter_map(|(&id, r)| Some((key(r.other(o)?), id_value(id).unwrap_or_default())))
            .collect();
        assert_eq!(got, want, "step {step}: FB of {o}");
    }

    // 0E use nodes.
    let mut want = BTreeSet::new();
    for r in m.rels.values() {
        for (o, x, fs) in [
            (
                r.occ1,
                r.occ2,
                r.criteria
                    .iter()
                    .map(|c| c.field1)
                    .chain(r.sort1.iter().map(|s| s.field))
                    .collect::<Vec<_>>(),
            ),
            (
                r.occ2,
                r.occ1,
                r.criteria
                    .iter()
                    .map(|c| c.field2)
                    .chain(r.sort2.iter().map(|s| s.field))
                    .collect(),
            ),
        ] {
            for f in fs {
                want.insert((m.occs[&o].1, f, o, x));
            }
        }
    }
    let base = p("03/11/01/0E");
    let n = |s: &[u8]| fmstore::tables::parse_key_number(s).unwrap_or(0);
    let got: BTreeSet<(u32, u32, u32, u32)> = it
        .keys()
        .filter(|k| k.kind == ItemKind::Marker && k.full.starts_with(&base) && k.full.len() == 9)
        .map(|k| (n(&k.full[4]), n(&k.full[6]), n(&k.full[7]), n(&k.full[8])))
        .collect();
    assert_eq!(got, want, "step {step}: 0E uses");
    let got: BTreeSet<(u32, u32)> = it
        .iter()
        .filter(|(k, _)| {
            k.kind == ItemKind::Value && k.full.starts_with(&base) && k.full.len() == 7
        })
        .map(|(k, v)| {
            assert_eq!(
                *v,
                [vec![3, 0x21], lp(n(&k.full[5])).unwrap_or_default()].concat()
            );
            (n(&k.full[4]), n(&k.full[5]))
        })
        .collect();
    let want: BTreeSet<(u32, u32)> = want.iter().map(|u| (u.0, u.1)).collect();
    assert_eq!(got, want, "step {step}: 0E fields");
    // No empty use node left behind.
    for k in it.keys().filter(|k| {
        k.kind == ItemKind::Marker
            && k.full.starts_with(&base)
            && k.full.len() > 5
            && k.full.len() < 9
    }) {
        assert!(
            it.keys()
                .any(|o| o.full.len() > k.full.len() && o.full.starts_with(&k.full)),
            "step {step}: empty {k:?}"
        );
    }
}

#[test]
fn graph_property() {
    let mut rng = Rng(0x5C04_0001);
    let lay = Layout {
        leaf: 300,
        index: 300,
    };
    let mut f = empty();
    let mut m = Model::default();
    let tables = [129u32, 130, 131];
    for (i, &tb) in tables.iter().enumerate() {
        let c = ok(create_table(&mut f, &format!("t{i}"), WHO, lay));
        assert_eq!(c.id, tb);
        m.occs.insert(c.occurrence, (format!("t{i}"), tb));
        for j in 0..3 {
            num_field(&mut f, tb, &format!("f{j}"), lay);
        }
    }
    let mut ever_o: BTreeSet<u32> = m.occs.keys().copied().collect();
    let mut ever_r: BTreeSet<u32> = BTreeSet::new();
    let random_def = |rng: &mut Rng, a: u32, b: u32| {
        let crits = (0..1 + rng.below(2))
            .map(|_| {
                crit(
                    Op::from_code(rng.below(7) as u8),
                    6 + rng.below(3) as u32,
                    6 + rng.below(3) as u32,
                )
            })
            .collect();
        let sort = |rng: &mut Rng, o| {
            (0..rng.below(2))
                .map(|_| SortEntry::new(o, 1 + rng.below(8) as u32, rng.below(2) == 1))
                .collect()
        };
        RelDef {
            sort2: sort(rng, b),
            sort1: sort(rng, a),
            flags: [0, DELETE_1, DELETE_2 | CREATE_1, SORT_1 | SORT_2][rng.below(4)],
            ..RelDef::new(a, b, crits)
        }
    };
    for step in 0..90 {
        let occs: Vec<u32> = m.occs.keys().copied().collect();
        let rels: Vec<u32> = m.rels.keys().copied().collect();
        match rng.below(7) {
            0 => {
                let tb = tables[rng.below(3)];
                let name = format!("o{step}");
                let id = ok(create_occurrence(
                    &mut f,
                    &name,
                    &OccDef::new(0, tb),
                    WHO,
                    lay,
                ));
                assert!(ever_o.iter().all(|&e| e < id), "step {step}: reused {id}");
                ever_o.insert(id);
                m.occs.insert(id, (name, tb));
            }
            1 if !occs.is_empty() => {
                let o = occs[rng.below(occs.len())];
                let name = format!("r{step}");
                ok(rename_occurrence(&mut f, o, &name, WHO, lay));
                if let Some(e) = m.occs.get_mut(&o) {
                    e.0 = name;
                }
            }
            2 if occs.len() > 2 && rng.below(2) == 0 => {
                let o = occs[rng.below(occs.len())];
                ok(delete_occurrence(&mut f, o, WHO, lay));
                m.occs.remove(&o);
                m.rels.retain(|_, r| r.occ1 != o && r.occ2 != o);
            }
            3 | 4 if occs.len() > 1 => {
                let a = occs[rng.below(occs.len())];
                let b = occs[rng.below(occs.len())];
                let def = random_def(&mut rng, a, b);
                let got = create_relationship(&mut f, &def, WHO, lay);
                if a == b {
                    assert_eq!(got, Err(GraphError::SameOccurrence), "step {step}");
                } else if m.connected(a, b, None) {
                    assert_eq!(got, Err(GraphError::Cycle(a, b)), "step {step}");
                } else {
                    let id = ok(got);
                    assert!(ever_r.iter().all(|&e| e < id), "step {step}: reused {id}");
                    ever_r.insert(id);
                    m.rels.insert(id, def);
                }
            }
            5 if !rels.is_empty() => {
                let id = rels[rng.below(rels.len())];
                let (a, b) = (m.rels[&id].occ1, m.rels[&id].occ2);
                let (a, b) = if rng.below(4) == 0 { (b, a) } else { (a, b) };
                let def = random_def(&mut rng, a, b);
                ok(update_relationship(&mut f, id, &def, WHO, lay));
                m.rels.insert(id, def);
            }
            6 if !rels.is_empty() => {
                let id = rels[rng.below(rels.len())];
                ok(delete_relationship(&mut f, id, WHO, lay));
                m.rels.remove(&id);
            }
            _ => continue,
        }
        check_model(&f, &m, &ever_o, &ever_r, step);
    }
    assert!(ever_r.len() > 8, "too few relationships: {}", ever_r.len());
    assert!(fmstore::pages::page_count(&f) > 4, "pages not split");
}

/// Reference resolution (SCH-04 v1.1): integers, `DD/MM/2020` dates or
/// digit texts, possibly several lines (field 9 only); two fields compare
/// as their common type, else as ASCII text; a criterion holds when any
/// line pair satisfies it; filtered then insertion-sorted (stable by
/// construction), empty values first ascending.
fn reference(def: &RelDef, src: &TableData, s: &Record, dst: &TableData) -> Vec<u32> {
    let get = |r: &Record, f: u32| {
        r.fields
            .get(&(f as u16))
            .and_then(|x| x.get(&1))
            .filter(|v| !v.is_empty())
            .cloned()
    };
    let ty = |t: &TableData, f: u32| t.types.get(&(f as u16)).copied();
    let date = |v: &str| {
        let p: Vec<i64> = v.split('/').map(|x| x.parse().unwrap_or(0)).collect();
        (p[2], p[1], p[0])
    };
    let cmp = |a: &str, b: &str, t: Option<DataType>| match t {
        Some(DataType::Number) => a
            .parse::<i64>()
            .unwrap_or(0)
            .cmp(&b.parse::<i64>().unwrap_or(0)),
        Some(DataType::Date) => date(a).cmp(&date(b)),
        _ => a.cmp(b),
    };
    let mut out: Vec<&(u32, Record)> = Vec::new();
    for d in &dst.records {
        let mut all = true;
        for c in &def.criteria {
            if c.op == Op::All {
                continue;
            }
            let (t1, t2) = (ty(src, c.field1), ty(dst, c.field2));
            let t = if t1 == t2 { t1 } else { None };
            let (a, b) = (get(s, c.field1), get(&d.1, c.field2));
            let (a, b) = (a.unwrap_or_default(), b.unwrap_or_default());
            let mut any = false;
            for x in a.split('\r').filter(|x| !x.is_empty()) {
                for y in b.split('\r').filter(|y| !y.is_empty()) {
                    let o = cmp(x, y, t);
                    any |= match c.op {
                        Op::Eq => o.is_eq(),
                        Op::Ne => o.is_ne(),
                        Op::Lt => o.is_lt(),
                        Op::Le => o.is_le(),
                        Op::Gt => o.is_gt(),
                        Op::Ge => o.is_ge(),
                        _ => false,
                    };
                }
            }
            all &= any;
        }
        if !all {
            continue;
        }
        if def.flags & SORT_2 == 0 {
            out.push(d);
            continue;
        }
        let before = |x: &Record, y: &Record| {
            for e in &def.sort2 {
                let t = ty(dst, e.field);
                let o = match (get(x, e.field), get(y, e.field)) {
                    (None, None) => std::cmp::Ordering::Equal,
                    (None, _) => std::cmp::Ordering::Less,
                    (_, None) => std::cmp::Ordering::Greater,
                    (Some(a), Some(b)) => cmp(&a, &b, t),
                };
                let o = if e.direction == 1 { o.reverse() } else { o };
                if o.is_ne() {
                    return o.is_lt();
                }
            }
            false
        };
        let at = out
            .iter()
            .position(|o| before(&d.1, &o.1))
            .unwrap_or(out.len());
        out.insert(at, d);
    }
    out.into_iter().map(|r| r.0).collect()
}

#[test]
fn resolution_property() {
    let mut rng = Rng(0x5C04_00F1);
    let mut cases = 0;
    const TYPES: [DataType; 3] = [DataType::Number, DataType::Text, DataType::Date];
    for _ in 0..400 {
        let table = |rng: &mut Rng, n: usize| {
            let mut types = BTreeMap::new();
            for f in 6..10u16 {
                if rng.below(4) > 0 {
                    types.insert(f, TYPES[rng.below(3)]);
                }
            }
            let one = |rng: &mut Rng, t: Option<&DataType>| match t {
                Some(DataType::Date) => {
                    format!("{:02}/{:02}/2020", 1 + rng.below(28), 1 + rng.below(12))
                }
                _ => rng.below(25).to_string(),
            };
            let records = (1..=n as u32)
                .map(|i| {
                    let mut r = Record::default();
                    for f in 6..10u16 {
                        if rng.below(5) > 0 {
                            let t = types.get(&f);
                            let mut v = one(rng, t);
                            // Multi-line keys in field 9 (not a sort field).
                            if f == 9 {
                                for _ in 0..rng.below(3) {
                                    v = format!("{v}\r{}", one(rng, t));
                                }
                            }
                            r.fields.entry(f).or_default().insert(1, v);
                        }
                    }
                    (i * 2, r)
                })
                .collect();
            TableData {
                types,
                records,
                globals: Default::default(),
            }
        };
        let src = table(&mut rng, 1);
        let n = 1 + rng.below(12);
        let dst = table(&mut rng, n);
        let crits = (0..1 + rng.below(3))
            .map(|_| {
                crit(
                    Op::from_code(rng.below(7) as u8),
                    6 + rng.below(4) as u32,
                    6 + rng.below(4) as u32,
                )
            })
            .collect();
        let def = RelDef {
            sort2: (0..rng.below(3))
                .map(|_| SortEntry::new(D2, 6 + rng.below(3) as u32, rng.below(2) == 1))
                .collect(),
            flags: if rng.below(2) == 0 { SORT_2 } else { 0 },
            ..RelDef::new(D1, D2, crits)
        };
        let data = BTreeMap::from([(D1, &src), (D2, &dst)]);
        let s = &src.records[0].1;
        let got = related(&def, D1, s, &data, &L);
        let want = reference(&def, &src, s, &dst);
        assert_eq!(got.as_ref(), Some(&want), "{def:?}\n{src:?}\n{dst:?}");
        // Cascade deletes exactly the related set when flagged.
        let del = RelDef {
            flags: def.flags | DELETE_2,
            ..def.clone()
        };
        assert_eq!(cascade(&del, D1, s, &data, &L), want);
        cases += usize::from(!want.is_empty());
    }
    assert!(cases > 100, "too few non-empty cases: {cases}");
}
