//! STO-04 v1.0–v1.3 vectors (§2.1, §2.3, §2.4, §3, E37–E42), UTS #6 decoder cases, and
//! the round-trip property test. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use common::{Rng, Tally};
use fmstore::header::Header;
use fmstore::record::{
    LAST_REPETITION, MOD_COUNT_KEY, Record, current_key, field_key, parse_field_key, read_record,
    write_record,
};
use fmstore::records::{GlobalValue, read_global_rep, write_global_values};
use fmstore::stream::{FullKey, Key, SliceHeader, View, join_slices, parse_header, slice_value};
use fmstore::tables::{Author, create_table};
use fmstore::text::{
    TextError, TextValue, char_count, decode_text, encode_text, fm_line_breaks, load_text,
    scsu_decode, scsu_encode, store_text,
};
use fmstore::tree::{Item, ItemKey, build_items, scan, scan_items};
use fmstore::update::{Layout, put};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn xor(b: &[u8]) -> Vec<u8> {
    b.iter().map(|x| x ^ 0x5A).collect()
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

/// The record node of the analyst's single-table files: (8001, 05, r).
fn rec_path(r: u8) -> Vec<Key> {
    vec![vec![0x80, 0x01], vec![0x05], vec![r]]
}

fn empty_file() -> Vec<u8> {
    let items: Vec<Item> = vec![(ItemKey::marker(rec_path(1)), vec![])];
    ok(build_items(Header::new(0x1000), &items, Layout::default()))
}

/// The record entries of `file` under `path`, relative, raw.
fn raw(file: &[u8], path: &[Key]) -> BTreeMap<FullKey, Vec<u8>> {
    ok(scan(file))
        .into_iter()
        .filter(|(k, _)| k.len() > path.len() && k.starts_with(path))
        .map(|(k, v)| (k[path.len()..].to_vec(), v))
        .collect()
}

/// §2.3 table: text, SCSU bytes (before the XOR).
const SCSU_TABLE: &[(&str, &str, &str)] = &[
    ("E21", "éàü€", "E9 E0 FC 06 2C"),
    ("E22", "a€b€c", "61 06 2C 62 06 2C 63"),
    ("E23", "€€€€", "06 2C 06 2C 06 2C 06 2C"),
    ("E24", "Привет", "12 9F C0 B8 B2 B5 C2"),
    ("E25", "Ωmega", "1B FB B9 6D 65 67 61"),
    ("E26", "Ωαβγ", "1B FB B9 C1 C2 C3"),
    ("E27", "ÿĀ", "FF 11 C0"),
    ("E28", "日本語", "0F 65 E5 67 2C 8A 9E"),
    ("E29", "x日y", "78 0F 65 E5 00 79"),
    ("E29b", "😀x", "0B 61 EC 80 78"),
];

#[test]
fn sto04_vectors() {
    let mut t = Tally::default();

    // §2.3: FileMaker's SCSU choices, both ways, and the XOR.
    for &(id, text, bytes) in SCSU_TABLE {
        let b = hex(bytes);
        t.check(id, scsu_encode(text) == b, || {
            format!("{:02X?}", scsu_encode(text))
        });
        t.check(
            &format!("{id} decode"),
            scsu_decode(&b).as_deref() == Ok(text),
            || format!("{:?}", scsu_decode(&b)),
        );
        t.check(
            &format!("{id} xor"),
            encode_text(text) == xor(&b),
            String::new,
        );
    }
    t.check("§2.3 é ÿ", scsu_encode("éÿ") == [0xE9, 0xFF], String::new);
    t.check("§2.3 tab", scsu_encode("\t") == [0x09], String::new);

    // §3.1 direct values: ASCII text of any field type, unchanged.
    for (id, s) in [
        ("E02", "0"),
        ("E03", "01/01/0001"),
        ("E04", "00:00:00"),
        ("E05", "15/01/2024 13:45:30,25"),
        ("E06", "3,14"),
        ("E07", "123456789012345678901234567890"),
        ("E08", "0,00000000000000000001"),
        ("E09", "1e300"),
        ("E10", "12abc"),
        ("E11", "25:00:00"),
        ("E30", ",3333333333333333"),
        ("E31", ",333333333333333333333333333333"),
        ("E32", "1,0E+30"),
        ("E34", "2,0E-20"),
        ("E35", "15/01/2024 13:45:30"),
        ("E37", "11/29/2026 9:55:50 AM"),
    ] {
        let st = ok(store_text(s));
        t.check(id, st == TextValue::Direct(xor(s.as_bytes())), || {
            format!("{st:?}")
        });
    }
    t.check(
        "E01",
        ok(store_text("Hello")) == TextValue::Direct(vec![0x12, 0x3F, 0x36, 0x36, 0x35]),
        String::new,
    );
    t.check(
        "E12",
        ok(store_text("a\rb")) == TextValue::Direct(xor(&[0x61, 0x0D, 0x62])),
        String::new,
    );
    t.check(
        "E12 line breaks",
        fm_line_breaks("a\nb\r\nc") == "a\rb\rc",
        String::new,
    );
    t.check(
        "E17",
        ok(store_text("é")) == TextValue::Direct(xor(&[0xE9])),
        String::new,
    );
    t.check(
        "E15",
        ok(store_text(&"L".repeat(1000))) == TextValue::Direct(xor(&[b'L'; 1000])),
        String::new,
    );
    t.check(
        "E19",
        ok(store_text(&"é".repeat(300))) == TextValue::Direct(xor(&[0xE9; 300])),
        String::new,
    );

    // §3.1 nodes: 8-byte header, data under 01.
    let node = |s: &str| match ok(store_text(s)) {
        TextValue::Node(c) => c,
        d => panic!("{s}: {d:?}"),
    };
    for (id, s, header, data) in [
        ("E13", "éàü€", "00000005 00000004", "E9 E0 FC 06 2C"),
        ("E14", "😀x", "00000005 00000003", "0B 61 EC 80 78"),
        ("E18", "€", "00000002 00000001", "06 2C"),
        ("E20", "ab€", "00000004 00000003", "61 62 06 2C"),
    ] {
        let want = vec![(vec![0], hex(header)), (vec![1], xor(&hex(data)))];
        let got = node(s);
        t.check(id, got == want, || format!("{got:02X?}"));
    }
    // E16: 1 001 bytes, 12-byte header, slices 1 000 + 1.
    let c = node(&"L".repeat(1001));
    t.check(
        "E16",
        c.len() == 3
            && c[0] == (vec![0], hex("000003E9 000003E9 00000004"))
            && c[1].0 == [1]
            && c[1].1.len() == 1000
            && c[2] == (vec![2], vec![b'L' ^ 0x5A]),
        || format!("{:02X?}", c[0]),
    );
    // The 1 000-byte boundary with non-ASCII: 500 × € is 1 000 bytes (8),
    // 501 × € is 1 002 bytes (12).
    let c = node(&"€".repeat(500));
    t.check(
        "1000 boundary 8",
        c.len() == 2 && c[0].1 == hex("000003E8 000001F4"),
        String::new,
    );
    let c = node(&"€".repeat(501));
    t.check(
        "1000 boundary 12",
        c.len() == 3 && c[0].1 == hex("000003EA 000001F5 00000004") && c[2].1.len() == 2,
        String::new,
    );

    // §2.4: both text header forms are read; 🔸 `ÿĀ` had the 12-byte form.
    let data = xor(&hex("FF 11 C0"));
    for (id, h) in [
        ("ÿĀ 12", "00000003 00000002 00000004"),
        ("ÿĀ 8", "00000003 00000002"),
    ] {
        t.check(
            id,
            load_text(Some(&hex(h)), &data).as_deref() == Ok("ÿĀ"),
            String::new,
        );
    }
    t.check(
        "header length mismatch",
        load_text(Some(&hex("00000004 00000002")), &data) == Err(TextError::BadHeader),
        String::new,
    );
    t.check(
        "header forms",
        parse_header(&hex("00000003 00000002 00000004"))
            == Some((3, SliceHeader::Text { chars: 2 }))
            && parse_header(&hex("00000005 00000004"))
                == Some((5, SliceHeader::ShortText { chars: 4 }))
            && parse_header(&hex("00010871")) == Some((67697, SliceHeader::Length))
            && parse_header(&hex("00000003 00000002 00000005")).is_none(),
        String::new,
    );

    // §2.4 binary: the PNG of a theme, 4-byte header, 1 000-byte slices.
    let png: Vec<u8> = (0..67697u32).map(|i| (i * 7) as u8).collect();
    let ev = ok(slice_value(&png, SliceHeader::Length));
    let mut view: View = ev
        .into_iter()
        .filter_map(|e| match e {
            fmstore::stream::Event::Value { key, value, .. } => {
                Some((vec![b"PNGf".to_vec(), key], value))
            }
            _ => None,
        })
        .collect();
    let first = view.get(&vec![b"PNGf".to_vec(), vec![0]]).cloned();
    t.check("PNGf header", first == Some(hex("00010871")), String::new);
    t.check("PNGf slices", view.len() == 1 + 68, String::new);
    let heads = join_slices(&mut view);
    t.check(
        "PNGf joined",
        heads.len() == 1 && view.len() == 1 && view.values().next() == Some(&png),
        String::new,
    );

    // §2.2 / §3.2 A5: a direct value with no header, read as text.
    t.check(
        "A5",
        decode_text(&xor(&[0x48, 0xE9, 0x6C, 0x6C, 0x6F])).as_deref() == Ok("Héllo"),
        String::new,
    );
    t.check(
        "A1",
        decode_text(&xor(b"Jello")).as_deref() == Ok("Jello"),
        String::new,
    );

    // §2.4 character count: UTF-16 units.
    t.check(
        "😀 counts 2",
        char_count("😀") == 2 && char_count("😀x") == 3,
        String::new,
    );

    // §2.1 / E36: repetitions under (field, n); an empty field has no
    // value; FC kept.
    let path = rec_path(1);
    let mut f = empty_file();
    let mut rec = Record::default();
    rec.fields.insert(
        0x11,
        BTreeMap::from([(1, "2".into()), (2, "4".into()), (3, "6".into())]),
    );
    rec.fields
        .insert(0x06, BTreeMap::from([(1, String::new())]));
    rec.fields
        .insert(0x07, BTreeMap::from([(1, "éàü€".into())]));
    rec.other
        .insert(vec![vec![MOD_COUNT_KEY]], vec![0x01, 0x15]);
    ok(write_record(&mut f, &path, &rec, Layout::default()));
    let r = raw(&f, &path);
    let want: BTreeMap<FullKey, Vec<u8>> = [
        (vec![vec![0x07], vec![0]], hex("00000005 00000004")),
        (vec![vec![0x07], vec![1]], xor(&hex("E9 E0 FC 06 2C"))),
        (vec![vec![0x11]], xor(b"2")),
        (vec![vec![0x11, 0x02]], xor(b"4")),
        (vec![vec![0x11, 0x03]], xor(b"6")),
        (vec![vec![0xFC]], vec![0x01, 0x15]),
    ]
    .into_iter()
    .collect();
    t.check("E36 / E13 / FC stored", r == want, || format!("{r:02X?}"));
    let back = ok(read_record(&f, &path));
    rec.fields.remove(&0x06);
    t.check("E36 read back", back == rec, || format!("{back:?}"));
    t.check(
        "field keys",
        field_key(0x11, 1) == Ok(vec![0x11])
            && field_key(0x11, 3) == Ok(vec![0x11, 0x03])
            && field_key(200, 1) == Ok(vec![0x80, 0x48])
            && field_key(0, 1).is_err()
            && parse_field_key(&[0x80, 0x48]) == Some((200, 1))
            && parse_field_key(&[0xFC]).is_none()
            && parse_field_key(&[0x11, 0x01]).is_none(),
        String::new,
    );

    // v1.2 E37–E39: field 159 (`801F`), repetition n → key `801F` + n;
    // repetition 1 under `801F`; field 131 repetition 3 → `80 03 03`.
    t.check(
        "E37 field keys from 128",
        field_key(159, 1) == Ok(hex("801F"))
            && field_key(159, 3) == Ok(hex("801F03"))
            && field_key(131, 3) == Ok(hex("800303"))
            && parse_field_key(&hex("801F03")) == Some((159, 3))
            && parse_field_key(&hex("801F")) == Some((159, 1))
            && parse_field_key(&hex("801F01")).is_none(),
        String::new,
    );
    let p3 = rec_path(3);
    let mut h = empty_file();
    let mut r3 = Record::default();
    r3.fields
        .insert(159, BTreeMap::from([(1, "x1".into()), (3, "x3".into())]));
    ok(write_record(&mut h, &p3, &r3, Layout::default()));
    let got = raw(&h, &p3);
    let want: BTreeMap<FullKey, Vec<u8>> = [
        (vec![hex("801F")], xor(b"x1")),
        (vec![hex("801F03")], xor(b"x3")),
    ]
    .into_iter()
    .collect();
    t.check("E37 stored", got == want, || format!("{got:02X?}"));
    // E38: 300 × `L` in repetition 3, a plain value; E39: `€x` in
    // repetition 2 a node `801F02` (`00000003 00000002`), 1 200 × `L` in
    // repetition 3 a node `801F03` (12-byte header, slices 1 000 + 200).
    let mut r38 = Record::default();
    r38.fields
        .insert(159, BTreeMap::from([(3, "L".repeat(300))]));
    let mut h38 = empty_file();
    ok(write_record(&mut h38, &p3, &r38, Layout::default()));
    let got = raw(&h38, &p3);
    t.check(
        "E38 plain value",
        got.len() == 1 && got.get(&vec![hex("801F03")]).map(Vec::len) == Some(300),
        || format!("{:02X?}", got.keys().collect::<Vec<_>>()),
    );
    let mut r39 = Record::default();
    r39.fields.insert(
        159,
        BTreeMap::from([(2, "€x".into()), (3, "L".repeat(1200))]),
    );
    let mut h39 = empty_file();
    ok(write_record(&mut h39, &p3, &r39, Layout::default()));
    let got = raw(&h39, &p3);
    let at = |k: &str, s: u8| got.get(&vec![hex(k), vec![s]]).cloned();
    t.check(
        "E39 nodes",
        at("801F02", 0) == Some(hex("00000003 00000002"))
            && at("801F02", 1).map(|v| v.len()) == Some(3)
            && at("801F03", 0) == Some(hex("000004B0 000004B0 00000004"))
            && at("801F03", 1).map(|v| v.len()) == Some(1000)
            && at("801F03", 2).map(|v| v.len()) == Some(200),
        || format!("{:02X?}", got.keys().collect::<Vec<_>>()),
    );
    let back = ok(read_record(&h39, &p3));
    t.check("E39 read back", back == r39, || format!("{back:?}"));

    // v1.3 E40: field 05, repetitions 254 to 300 holding their number.
    let mut r40 = Record::default();
    r40.fields
        .insert(5, (254..=300).map(|n| (n, n.to_string())).collect());
    let mut h40 = empty_file();
    ok(write_record(&mut h40, &p3, &r40, Layout::default()));
    let got = raw(&h40, &p3);
    let want = [
        ("05807E", "254"),
        ("05807F", "255"),
        ("058080", "256"),
        ("0580AC", "300"),
    ];
    t.check(
        "E40 stored",
        got.len() == 47
            && want
                .iter()
                .all(|(k, v)| got.get(&vec![hex(k)]) == Some(&xor(v.as_bytes()))),
        || format!("{got:02X?}"),
    );
    let back = ok(read_record(&h40, &p3));
    t.check("E40 read back", back == r40, || format!("{back:?}"));
    // v1.3.1 E41: the same keys in the table's globals, `t/08`.
    let texts: Vec<String> = (254..=300).map(|n| n.to_string()).collect();
    let values: Vec<_> = (254u16..)
        .zip(&texts)
        .map(|(rep, text)| GlobalValue {
            field: 6,
            rep,
            text,
            styled: None,
        })
        .collect();
    let mut h41 = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    let t41 = ok(create_table(&mut h41, "fnd", WHO, Layout::default())).id;
    ok(write_global_values(
        &mut h41,
        t41,
        &values,
        Layout::default(),
    ));
    let got = raw(&h41, &[vec![0x80, 0x01], vec![0x08]]);
    t.check(
        "E41 globals",
        got.len() == 47
            && [("06807E", "254"), ("0680AC", "300")]
                .iter()
                .all(|(k, v)| got.get(&vec![hex(k)]) == Some(&xor(v.as_bytes())))
            && ok(read_global_rep(&h41, t41, 6, 300)).as_deref() == Some("300"),
        || format!("{got:02X?}"),
    );
    // v1.3.1 E42: 2 000 characters in repetition 300 of field 09, a node.
    let mut r42 = Record::default();
    r42.fields
        .insert(9, BTreeMap::from([(300, "L".repeat(2000))]));
    let mut h42 = empty_file();
    ok(write_record(&mut h42, &p3, &r42, Layout::default()));
    let got = raw(&h42, &p3);
    let at = |s: u8| got.get(&vec![hex("0980AC"), vec![s]]).cloned();
    let slice = Some(vec![b'L' ^ 0x5A; 1000]);
    t.check(
        "E42 node",
        got.len() == 3
            && at(0) == Some(hex("000007D0 000007D0 00000004"))
            && at(1) == slice
            && at(2) == slice
            && ok(read_record(&h42, &p3)) == r42,
        || format!("{:02X?}", got.keys().collect::<Vec<_>>()),
    );
    // 🔸 Both numbers from 128 on; the last repetition; the old one-byte
    // spelling, read only.
    t.check(
        "field keys, repetitions from 128",
        field_key(5, 127) == Ok(hex("057F"))
            && field_key(5, 128) == Ok(hex("058000"))
            && field_key(159, 254) == Ok(hex("801F807E"))
            && field_key(5, LAST_REPETITION) == Ok(hex("05C03C80"))
            && field_key(5, LAST_REPETITION + 1).is_err()
            && [(5, 128), (159, 254), (5, LAST_REPETITION), (17_000, 200)]
                .iter()
                .all(|&(f, r)| {
                    let k = ok(field_key(f, r));
                    parse_field_key(&k) == Some((f, r)) && current_key(&k).is_none()
                })
            && parse_field_key(&hex("05FE")) == Some((5, 254))
            && parse_field_key(&hex("801F80")) == Some((159, 128))
            && current_key(&hex("05FE")) == Some(hex("05807E"))
            && current_key(&hex("801F80")) == Some(hex("801F8000"))
            && current_key(&hex("801F")).is_none()
            && parse_field_key(&hex("05807E00")).is_none(),
        String::new,
    );

    // A record written by FileMaker with the 12-byte form on a short text
    // (`ÿĀ`) and a 1 001-byte text, read back.
    let mut g = empty_file();
    let p2 = rec_path(2);
    let mut put_rel = |rel: &[&[u8]], v: Vec<u8>| {
        let full: FullKey = p2
            .iter()
            .cloned()
            .chain(rel.iter().map(|k| k.to_vec()))
            .collect();
        ok(put(&mut g, ItemKey::value(full), v, Layout::default()));
    };
    put_rel(&[&[6], &[0]], hex("00000003 00000002 00000004"));
    put_rel(&[&[6], &[1]], xor(&hex("FF 11 C0")));
    put_rel(&[&[8], &[0]], hex("000003E9 000003E9 00000004"));
    put_rel(&[&[8], &[1]], vec![b'L' ^ 0x5A; 1000]);
    put_rel(&[&[8], &[2]], vec![b'L' ^ 0x5A]);
    put_rel(&[&[0xFC]], vec![0x01, 0x02]);
    let back = ok(read_record(&g, &p2));
    t.check(
        "ÿĀ 12-byte record",
        back.fields
            .get(&6)
            .and_then(|r| r.get(&1))
            .map(String::as_str)
            == Some("ÿĀ")
            && back.fields.get(&8).and_then(|r| r.get(&1)).map(String::len) == Some(1001)
            && back.other == BTreeMap::from([(vec![vec![0xFC]], vec![0x01, 0x02])]),
        || format!("{back:?}"),
    );
    // Rewriting it unchanged keeps the file; rewriting field 6 uses the
    // observed rule (8-byte header).
    let before = g.clone();
    ok(write_record(&mut g, &p2, &back, Layout::default()));
    let r = raw(&g, &p2);
    t.check(
        "rewrite",
        r.get(&vec![vec![6], vec![0]]) == Some(&hex("00000003 00000002"))
            && r.get(&vec![vec![8], vec![0]]) == raw(&before, &p2).get(&vec![vec![8], vec![0]])
            && ok(read_record(&g, &p2)) == back,
        || format!("{r:02X?}"),
    );
    // Clearing a field removes its node.
    let mut cleared = back.clone();
    cleared.fields.remove(&8);
    ok(write_record(&mut g, &p2, &cleared, Layout::default()));
    t.check(
        "clear field",
        !raw(&g, &p2).keys().any(|k| k[0] == [8]) && ok(read_record(&g, &p2)) == cleared,
        String::new,
    );
    t.check(
        "record marker kept",
        ok(scan_items(&g))
            .iter()
            .any(|(k, _)| *k == ItemKey::marker(rec_path(1))),
        String::new,
    );

    t.skip("E33: same text as E30, a calc result type (CAL-02)");
    // §3.2: altered stored texts read back as stored (display is CAL/LOC).
    for (id, s) in [
        ("A3", "2,71"),
        ("A2", "3.14"),
        ("A7", "26:30:00"),
        ("A6", "30/11/3999 23:59:59"),
        ("A4", "4000-12-31 23:59:59"),
    ] {
        t.check(
            id,
            decode_text(&xor(s.as_bytes())).as_deref() == Ok(s),
            String::new,
        );
    }
    t.report("STO-04");
}

/// UTS #6 decoder cases: the standard's samples 9.1 and 9.2, and one case
/// per tag, worked by hand from the UTS #6 tables.
#[test]
fn uts6_decoder() {
    let d = |s: &str| scsu_decode(&hex(s));
    let cases: &[(&str, &str)] = &[
        // §9.1 German, §9.2 Russian.
        ("D6 6C 20 66 6C 69 65 DF 74", "Öl fließt"),
        ("12 9C BE C1 BA B2 B0", "Москва"),
        // SQU, SQn static / dynamic, SCn, SDn (codes 01–67, 68–A7, F9–FF).
        ("0E 20 AC", "€"),
        ("01 41 02 41", "AÁ"),
        ("05 C0", "\u{0940}"),
        ("17 E1", "\u{FF61}"),
        ("12 9F 41 9F", "ПAП"),
        ("18 68 80", "\u{E000}"),
        ("1A 08 85", "\u{0405}"),
        ("1F FF 80 FF", "\u{FF60}\u{FFDF}"),
        // SDX at the top of the code space.
        ("0B FF FF FF", "\u{10FFFF}"),
        // Unicode mode: UCn, UDn, UQU, UDX.
        ("0F 00 41 E0 E9", "Aé"),
        ("0F E9 FB B9", "Ω"),
        ("0F F0 E0 00 00 41", "\u{E000}A"),
        ("0F F1 61 EC 80", "😀"),
        ("0F D8 3D DE 00", "😀"),
        // A pair split across two quotes.
        ("0E D8 3D 0E DE 00", "😀"),
        // NUL, LF, CR pass through.
        ("00 0A 0D", "\0\n\r"),
    ];
    for &(bytes, text) in cases {
        assert_eq!(d(bytes).as_deref(), Ok(text), "{bytes}");
    }
    assert_eq!(
        d("0C"),
        Err(TextError::ReservedTag {
            offset: 0,
            tag: 0x0C
        })
    );
    assert_eq!(
        d("0F F2"),
        Err(TextError::ReservedTag {
            offset: 1,
            tag: 0xF2
        })
    );
    assert_eq!(
        d("18 00"),
        Err(TextError::ReservedOffset { offset: 0, code: 0 })
    );
    assert_eq!(
        d("41 18 A8"),
        Err(TextError::ReservedOffset {
            offset: 1,
            code: 0xA8
        })
    );
    assert_eq!(d("01"), Err(TextError::Truncated { offset: 0 }));
    assert_eq!(d("0F 00"), Err(TextError::Truncated { offset: 1 }));
    assert_eq!(d("0B 00"), Err(TextError::Truncated { offset: 0 }));
    assert_eq!(d("0E D8 3D"), Err(TextError::LoneSurrogate));
}

fn random_text(rng: &mut Rng) -> String {
    let len = match rng.below(10) {
        0 => 990 + rng.below(30),
        1 => 1000 + rng.below(3000),
        _ => rng.below(40),
    };
    let mut s = String::new();
    // Each text draws from a few scripts, so windows are reused and redefined.
    let scripts: Vec<usize> = (0..1 + rng.below(4)).map(|_| rng.below(9)).collect();
    while s.chars().count() < len {
        let c = match scripts[rng.below(scripts.len())] {
            0 => 0x20 + rng.below(0x5F) as u32,
            1 => [0x0D, 0x09, 0x0A, 0x00, 0x01, 0x1F][rng.below(6)],
            2 => 0x80 + rng.below(0x180) as u32,
            3 => 0x0370 + rng.below(0x300) as u32,
            4 => 0x2000 + rng.below(0x1400) as u32,
            5 => 0x3400 + rng.below(0x6000) as u32,
            6 => 0xE000 + rng.below(0x2000) as u32,
            7 => 0xF000 + rng.below(0x1000) as u32,
            _ => 0x10000 + rng.below(0x100000) as u32,
        };
        if let Some(ch) = char::from_u32(c) {
            s.push(ch);
        }
    }
    s
}

#[test]
fn round_trip_property() {
    let mut rng = Rng(0x5704_0001);
    for i in 0..3000 {
        let s = random_text(&mut rng);
        let b = scsu_encode(&s);
        assert_eq!(
            scsu_decode(&b).as_deref(),
            Ok(s.as_str()),
            "case {i}: {s:?}"
        );
        assert_eq!(decode_text(&encode_text(&s)).as_deref(), Ok(s.as_str()));
        // The direct form only when bytes == UTF-16 units and ≤ 1000.
        let direct = matches!(ok(store_text(&s)), TextValue::Direct(_));
        assert_eq!(
            direct,
            b.len() == char_count(&s) && b.len() <= 1000,
            "case {i}"
        );
    }

    // Through the record helpers: a few records, rewritten in turn.
    let mut f = empty_file();
    let mut model: BTreeMap<u8, Record> = BTreeMap::new();
    for round in 0..60 {
        let r = 1 + rng.below(4) as u8;
        let mut rec = Record::default();
        for _ in 0..rng.below(5) {
            let field = 1 + rng.below(20) as u16;
            let rep = if rng.below(3) == 0 {
                2 + rng.below(4) as u16
            } else {
                1
            };
            let s = random_text(&mut rng);
            if !s.is_empty() {
                rec.fields.entry(field).or_default().insert(rep, s);
            }
        }
        if rng.below(2) == 0 {
            rec.other
                .insert(vec![vec![MOD_COUNT_KEY]], vec![1, round as u8]);
        }
        ok(write_record(&mut f, &rec_path(r), &rec, Layout::default()));
        model.insert(r, rec);
        for (&r, want) in &model {
            let got = ok(read_record(&f, &rec_path(r)));
            assert_eq!(&got, want, "round {round}, record {r}");
        }
    }
}
