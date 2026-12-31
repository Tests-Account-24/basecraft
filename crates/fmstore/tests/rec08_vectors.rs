//! REC-08 v1.1 vectors (containers), SCH-02 v1.1 §2.8 (inline or node
//! text) and SCH-06 v1.2 (option byte 2, empty lines). Synthetic buffers only. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

// SEC-03 (encryption at rest) and SEC-04 (secure container storage) in
// this test binary: one more test target makes Windows' `cargo fmt --all`
// command line too long in a worktree.
#[path = "sec/sec03.rs"]
mod sec03;
#[path = "sec/sec04.rs"]
mod sec04;

use std::collections::BTreeMap;

use common::Tally;
use fmstore::containers::{
    self, Container, MemDisk, Storage, Value, create_container_field, encode_directory,
    encode_fnam, encode_remo, encode_remote, external_folder, get_as_text, insert,
    insert_reference, md5, parse_directory, parse_fnam, parse_remo, parse_remote, read,
    read_store_of, release,
};
use fmstore::fields::{DataType, NewField, create_field, read_fields};
use fmstore::header::Header;
use fmstore::record::{Record, write_record};
use fmstore::records::record_path;
use fmstore::stream::FullKey;
use fmstore::tables::{Author, TABLES, create_table, read_catalog};
use fmstore::text::{TextValue, store_text};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;
use fmstore::valuelists::{FieldRef, VlDef, create_value_list, read_value_lists};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const FND: u32 = 1_065_089;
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

fn x(s: &str) -> Vec<u8> {
    s.bytes().map(|b| b ^ 0x5A).collect()
}

/// A 1 × 1 PNG of 70 bytes: signature, `IHDR`, an `IDAT` of 13 bytes,
/// `IEND` (CRCs not checked by the store).
fn png() -> Vec<u8> {
    let chunk = |t: &[u8], d: &[u8]| {
        [
            &(d.len() as u32).to_be_bytes()[..],
            t,
            d,
            &[0xDE, 0xAD, 0xBE, 0xEF],
        ]
        .concat()
    };
    let ihdr = [0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0];
    [
        &hex("89504E470D0A1A0A")[..],
        &chunk(b"IHDR", &ihdr),
        &chunk(b"IDAT", &[0x78; 13]),
        &chunk(b"IEND", &[]),
    ]
    .concat()
}

fn big() -> Vec<u8> {
    (0..2306u32).map(|i| b'a' + (i % 26) as u8).collect()
}

struct Ctn {
    file: Vec<u8>,
    disk: MemDisk,
    /// record → (fC value, fE value).
    values: BTreeMap<&'static str, (Value, Option<Value>)>,
}

/// The base folder `fnd/` of the analyst's files: catalogue 38, entry 0,
/// key `10` (v1.3 §2.1).
fn base_folder_items(path: &str) -> Vec<(ItemKey, Vec<u8>)> {
    let e = vec![vec![38], vec![5], vec![0]];
    vec![
        (ItemKey::marker(e.clone()), vec![]),
        (
            ItemKey::value([e, vec![vec![0x10]]].concat()),
            fmstore::text::encode_text(path),
        ),
    ]
}

/// v1.3 B01: the base folder is catalogue 38's (`xyz/` here); v1.4 B08:
/// a new entry and the header get a 16-byte `D8`, the entry no `FC`, and
/// a rewritten entry keeps its `D8`; H08: `p_1.png`, `p_2.png`, `p_3.png`.
#[test]
fn rec08_v13_v14_base_folder_d8_clashes() {
    let items0 = base_folder_items("xyz/");
    let mut file = ok(build_items(Header::new(0x1000), &items0, Layout::default()));
    ok(create_table(&mut file, "fnd", WHO, Layout::default()));
    let folder = containers::default_folder("fnd", "fE");
    ok(create_container_field(
        &mut file,
        T,
        "fE",
        Some((&folder, FND)),
        WHO,
        Layout::default(),
    ));
    assert_eq!(ok(containers::base_folder(&file)), "xyz/");
    let mut disk = MemDisk::default();
    let mut ins = |file: &mut Vec<u8>, name: &str, bytes: &[u8]| {
        ok(insert(
            file,
            T,
            name,
            bytes,
            Some(&folder),
            &mut disk,
            Layout::default(),
        ))
    };
    ins(&mut file, "q.txt", b"q");
    for bytes in [b"p0", b"p1", b"p2", b"p3"] {
        ins(&mut file, "p.png", bytes);
    }
    let names: Vec<&str> = disk.0.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "xyz/fnd/fE/p.png",
            "xyz/fnd/fE/p_1.png",
            "xyz/fnd/fE/p_2.png",
            "xyz/fnd/fE/p_3.png",
            "xyz/fnd/fE/q.txt"
        ],
        "B01, H08"
    );
    let d8 = |f: &[u8], s: &str| val(f, s).map(|v| v.len());
    assert_eq!(d8(&file, "8001/1F/01/D8"), Some(16), "header D8");
    let e1 = d8(&file, "8001/1F/05/01/D8");
    assert_eq!(e1, Some(16), "B08: entry D8");
    assert_ne!(
        val(&file, "8001/1F/05/01/D8"),
        val(&file, "8001/1F/05/02/D8")
    );
    assert_eq!(val(&file, "8001/1F/05/01/FC"), None, "B08: no FC");
}

/// `ctn` (§3 method): table `fnd`, fields `fC` (6, embedded) and `fE`
/// (7, open storage `fnd/fE/`), records k1–k5.
fn build_ctn() -> Ctn {
    let items = base_folder_items("fnd/");
    let mut file = ok(build_items(Header::new(0x1000), &items, Layout::default()));
    let t = ok(create_table(&mut file, "fnd", WHO, Layout::default()));
    assert_eq!((t.id, t.occurrence), (T, FND));
    let (fc, _) = ok(create_container_field(
        &mut file,
        T,
        "fC",
        None,
        WHO,
        Layout::default(),
    ));
    let folder = containers::default_folder("fnd", "fE");
    let (fe, _) = ok(create_container_field(
        &mut file,
        T,
        "fE",
        Some((&folder, FND)),
        WHO,
        Layout::default(),
    ));
    assert_eq!((fc, fe), (6, 7));
    let mut disk = MemDisk::default();
    let mut values = BTreeMap::new();
    let hello = b"Hello world".to_vec();
    for (rec, name, bytes) in [
        ("k1", "hello.txt", hello.clone()),
        ("k2", "p.png", png()),
        ("k4", "big.txt", big()),
        ("k5", "hello.txt", hello),
    ] {
        let c = ok(insert(
            &mut file,
            T,
            name,
            &bytes,
            None,
            &mut disk,
            Layout::default(),
        ));
        let e = ok(insert(
            &mut file,
            T,
            name,
            &bytes,
            Some(&folder),
            &mut disk,
            Layout::default(),
        ));
        values.insert(rec, (c, Some(e)));
    }
    disk.0
        .insert("ref.txt".into(), b"a reference file....".to_vec());
    values.insert(
        "k3",
        (
            insert_reference("ref.txt", "/C:/Users/analyst/ctn/ref.txt"),
            None,
        ),
    );
    for (n, rec) in ["k1", "k2", "k3", "k4", "k5"].iter().enumerate() {
        let (c, e) = &values[rec];
        let mut r = Record::default();
        r.fields.entry(6).or_default().insert(1, c.text());
        if let Some(e) = e {
            r.fields.entry(7).or_default().insert(1, e.text());
        }
        let path = record_path(T, n as u32 + 1).unwrap_or_default();
        ok(write_record(&mut file, &path, &r, Layout::default()));
    }
    Ctn { file, disk, values }
}

fn rec08(t: &mut Tally) {
    let ctn = build_ctn();
    let f = &ctn.file;
    let store = ok(read_store_of(f, T));
    let e = |id: u32| store.entries.get(&id).cloned();
    let stream = |id: u32, tag: &[u8; 4]| e(id).and_then(|e| e.streams.get(tag).cloned());

    // §2.1 field definitions.
    let def = |fid: &str| val(f, &format!("8001/03/05/{fid}/02")).unwrap_or_default();
    let want_c = {
        let mut d = hex("0106 00000000 0018");
        d.resize(24, 0);
        d.extend(hex("0001"));
        d
    };
    t.check("§2.1 fC 02", def("06") == want_c, || {
        format!("{:02X?}", def("06"))
    });
    let mut want_e = want_c.clone();
    want_e[10] = 0x30;
    t.check("§2.1 fE 02 byte 10", def("07") == want_e, || {
        format!("{:02X?}", def("07"))
    });
    t.check(
        "§2.1 fE 26",
        val(f, "8001/03/05/07/26") == Some(hex("00000000")),
        || "26".into(),
    );
    let konst = [&[0x13, 7][..], &x("fnd/fE/"), &[0]].concat();
    t.check(
        "§2.1 fE 27",
        has_marker(f, "8001/03/05/07/27")
            && val(f, "8001/03/05/07/27/04") == Some(hex("03D00001"))
            && val(f, "8001/03/05/07/27/05") == Some(konst.clone())
            && val(f, "8001/03/05/07/27/06") == Some(konst),
        || "27".into(),
    );
    t.check(
        "§2.1 storage read back",
        ok(external_folder(f, T, 7)).as_deref() == Some("fnd/fE/")
            && ok(external_folder(f, T, 6)).is_none(),
        || "folder".into(),
    );
    let ft = ok(read_fields(f, T));
    t.check(
        "§2.1 FieldType",
        ft.fields
            .get(&6)
            .and_then(|x| x.definition)
            .and_then(|d| d.field_type())
            .as_deref()
            == Some("Standard Container Unindexed 1"),
        || "type".into(),
    );

    // C01: 6 entries for 8 non-reference values.
    t.check(
        "C01",
        val(f, "8001/1F/01/04") == Some(hex("00000006")) && store.entries.len() == 6,
        || format!("{:?}", store.count),
    );
    t.check(
        "§2.3 header 00 / 07 / 08",
        val(f, "8001/1F/01/00") == Some(hex("0106"))
            && (1..=6u8).all(|i| val(f, &format!("8001/1F/01/07/{i:02X}")) == Some(vec![]))
            && store.entries.values().all(|en| {
                let k = en
                    .uid
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<String>();
                en.uid.len() == 16
                    && val(f, &format!("8001/1F/01/08/{k}")) == Some(vec![1, en.id as u8])
            }),
        || "header".into(),
    );
    let uids: std::collections::BTreeSet<_> = store.entries.values().map(|e| &e.uid).collect();
    t.check("§2.3 04 differs per entry", uids.len() == 6, || {
        "uids".into()
    });
    // C02.
    t.check(
        "C02",
        val(f, "8001/1F/05/01/12") == Some(hex("00000002"))
            && (2..=6u8).all(|i| {
                val(f, &format!("8001/1F/05/{i:02X}/12"))
                    == Some(hex(if i == 2 { "00000002" } else { "00000001" }))
            }),
        || "refs".into(),
    );
    // C03.
    t.check(
        "C03",
        val(f, "8001/1F/05/01/46494C45") == Some(hex("48656C6C6F20776F726C64")),
        || "FILE".into(),
    );
    // C04.
    let remote = [
        &hex("0B00000000000000 3E25960A79DBC69B674CD4EC67A72C62")[..],
        b"hello.txt\0",
    ]
    .concat();
    t.check(
        "C04",
        val(f, "8001/1F/05/02/66696C65") == Some(remote.clone()),
        || format!("{:02X?}", val(f, "8001/1F/05/02/66696C65")),
    );
    // C05.
    let b = big();
    t.check(
        "C05",
        has_marker(f, "8001/1F/05/05/46494C45")
            && val(f, "8001/1F/05/05/46494C45/00") == Some(hex("00000902"))
            && val(f, "8001/1F/05/05/46494C45/01").as_deref() == Some(&b[..1000])
            && val(f, "8001/1F/05/05/46494C45/02").as_deref() == Some(&b[1000..2000])
            && val(f, "8001/1F/05/05/46494C45/03").as_deref() == Some(&b[2000..])
            && val(f, "8001/1F/05/05/46494C45/04").is_none(),
        || "pieces".into(),
    );
    // C06: record k1, fC.
    t.check(
        "C06",
        has_marker(f, "8001/05/01/06")
            && val(f, "8001/05/01/06/00") == Some(hex("00000005 00000003"))
            && val(f, "8001/05/01/06/01") == Some(hex("6A6B4132DA")),
        || format!("{:02X?}", val(f, "8001/05/01/06/01")),
    );
    // C07: record k3, inline two-line text.
    let k3 = "file:ref.txt\rfilewin:/C:/Users/analyst/ctn/ref.txt";
    t.check("C07", val(f, "8001/05/03/06") == Some(x(k3)), || {
        format!("{:02X?}", val(f, "8001/05/03/06"))
    });
    // C08.
    let fe = |r: &str| ctn.values[r].1.clone().unwrap_or(Value::Entry(0));
    let fc = |r: &str| ctn.values[r].0.clone();
    t.check(
        "C08",
        ok(get_as_text(f, T, &fe("k2"))) == "remote:p.png\rsize:1,1\rPNGf:fnd/fE/p.png",
        || ok(get_as_text(f, T, &fe("k2"))),
    );

    // §2.3 examples: streams and directories, entries 1–6.
    let fnam = |k: &str, n: &str| {
        let mut v = hex("00000001");
        v.push(k.len() as u8);
        v.extend(x(k));
        v.extend((n.len() as u16).to_be_bytes());
        v.extend(x(n));
        v
    };
    let remo = [&[0u8; 8][..], b"fnd/fE/\0"].concat();
    let dir = |id: u32| e(id).map(|e| e.directory).unwrap_or_default();
    let examples: [(u32, &str); 6] = [
        (1, "0002 46494C45 0000000B 464E414D 00000014"),
        (
            2,
            "0003 464E414D 00000014 52454D4F 00000010 66696C65 00000022",
        ),
        (
            3,
            "0003 464E414D 00000011 504E4766 00000046 53495A45 00000004",
        ),
        (
            4,
            "0004 464E414D 00000011 52454D4F 00000010 53495A45 00000004 706E6746 0000001E",
        ),
        (5, "0002 46494C45 00000902 464E414D 00000012"),
        (
            6,
            "0003 464E414D 00000012 52454D4F 00000010 66696C65 00000020",
        ),
    ];
    for (id, d) in examples {
        t.check(&format!("§2.3 entry {id} 02"), dir(id) == hex(d), || {
            format!("{:02X?}", dir(id))
        });
    }
    t.check(
        "§2.3 FNAM",
        stream(1, b"FNAM") == Some(fnam("file", "hello.txt"))
            && stream(1, b"FNAM").map(|v| v.len()) == Some(20)
            && stream(3, b"FNAM") == Some(fnam("image", "p.png"))
            && stream(5, b"FNAM").map(|v| v.len()) == Some(18),
        || "FNAM".into(),
    );
    t.check(
        "§2.3 REMO",
        [2, 4, 6]
            .iter()
            .all(|&i| stream(i, b"REMO") == Some(remo.clone())),
        || "REMO".into(),
    );
    t.check(
        "§2.3 PNGf / SIZE",
        stream(3, b"PNGf") == Some(png())
            && stream(3, b"SIZE") == Some(hex("00010001"))
            && stream(4, b"SIZE") == Some(hex("00010001")),
        || "png".into(),
    );
    let pngf_remote = [&70u64.to_le_bytes()[..], &md5(&png()), b"p.png\0"].concat();
    t.check(
        "§2.3 pngF",
        stream(4, b"pngF") == Some(pngf_remote) && stream(4, b"PNGf").is_none(),
        || "pngF".into(),
    );
    let big_remote = [&2306u64.to_le_bytes()[..], &md5(&b), b"big.txt\0"].concat();
    t.check(
        "§2.3 entry 6 file",
        stream(6, b"file") == Some(big_remote.clone()) && stream(6, b"FILE").is_none(),
        || "file".into(),
    );

    // Round-trips of each stream form.
    t.check(
        "§2.3 round-trip",
        parse_directory(&dir(4))
            .map(|d| {
                let m: BTreeMap<[u8; 4], Vec<u8>> = d
                    .into_iter()
                    .map(|(t, n)| (t, vec![0; n as usize]))
                    .collect();
                encode_directory(&m)
            })
            .as_deref()
            == Some(&dir(4)[..])
            && parse_fnam(&fnam("file", "hello.txt")).and_then(|(k, n)| encode_fnam(&k, &n))
                == Some(fnam("file", "hello.txt"))
            && parse_remo(&remo).map(|r| encode_remo(&r.1)) == Some(remo.clone())
            && parse_remote(&remote).map(|(s, h, n)| encode_remote(s, h, &n)) == Some(remote)
            && parse_remote(&big_remote).map(|(s, h, n)| encode_remote(s, h, &n))
                == Some(big_remote),
        || "round-trip".into(),
    );

    // §2.4 sharing.
    t.check(
        "§2.4 k5 shares k1",
        fc("k5") == Value::Entry(1)
            && fe("k5") == Value::Entry(2)
            && fc("k1") == Value::Entry(1)
            && fe("k1") == Value::Entry(2)
            && val(f, "8001/05/05/06/01") == val(f, "8001/05/01/06/01"),
        || format!("{:?}", ctn.values),
    );

    // §2.5 disk.
    let files: Vec<&str> = ctn
        .disk
        .0
        .keys()
        .map(String::as_str)
        .filter(|k| k.starts_with("fnd/"))
        .collect();
    t.check(
        "§2.5 files",
        files
            == [
                "fnd/fnd/fE/big.txt",
                "fnd/fnd/fE/hello.txt",
                "fnd/fnd/fE/p.png",
            ]
            && ctn.disk.0["fnd/fnd/fE/hello.txt"] == b"Hello world"
            && ctn.disk.0["fnd/fnd/fE/p.png"] == png()
            && ctn.disk.0["fnd/fnd/fE/big.txt"] == b,
        || format!("{files:?}"),
    );

    // §2.6 GetAsText and attributes.
    let gat = |v: &Value| ok(get_as_text(f, T, v));
    for (id, v, want) in [
        ("§2.6 embedded text", fc("k1"), "hello.txt"),
        ("§2.6 embedded image", fc("k2"), "p.png"),
        (
            "§2.6 external text",
            fe("k1"),
            "remote:hello.txt\rFILE:fnd/fE/hello.txt",
        ),
        (
            "§2.6 external image",
            fe("k2"),
            "remote:p.png\rsize:1,1\rPNGf:fnd/fE/p.png",
        ),
        ("§2.6 reference", fc("k3"), k3),
    ] {
        t.check(id, gat(&v) == want, || gat(&v));
    }
    let rd = |v: &Value| -> Container { ok(read(f, T, v, &ctn.disk)) };
    t.check(
        "§2.6 attributes",
        (rd(&fc("k1")).name.as_str(), rd(&fc("k1")).size()) == ("hello.txt", 11)
            && (rd(&fc("k2")).name.as_str(), rd(&fc("k2")).size()) == ("p.png", 70)
            && (rd(&fc("k3")).name.as_str(), rd(&fc("k3")).size()) == ("ref.txt", 20)
            && rd(&fc("k2")).image == Some((1, 1)),
        || "attributes".into(),
    );
    t.check(
        "§2.6 same length embedded / external",
        ["k1", "k2", "k4"].iter().all(|r| {
            let (a, b) = (rd(&fc(r)), rd(&fe(r)));
            a.bytes == b.bytes && a.name == b.name && a.image == b.image
        }) && rd(&fe("k4")).storage
            == Storage::External {
                entry: 6,
                folder: "fnd/fE/".into(),
            },
        || "read".into(),
    );
    let mut bad = ctn.disk.clone();
    bad.0.insert("fnd/fnd/fE/p.png".into(), vec![0; 70]);
    t.check(
        "read checks MD5",
        read(f, T, &fe("k2"), &bad).is_err(),
        || "no error".into(),
    );

    // Release.
    let mut f2 = ctn.file.clone();
    let mut disk = ctn.disk.clone();
    ok(release(&mut f2, T, &fe("k5"), &mut disk, Layout::default()));
    let one = val(&f2, "8001/1F/05/02/12") == Some(hex("00000001"))
        && disk.0.contains_key("fnd/fnd/fE/hello.txt");
    ok(release(&mut f2, T, &fe("k1"), &mut disk, Layout::default()));
    let s2 = ok(read_store_of(&f2, T));
    t.check(
        "release",
        one && !s2.entries.contains_key(&2)
            && s2.count == 5
            && val(&f2, "8001/1F/01/07/02").is_none()
            && val(&f2, "8001/1F/01/00") == Some(hex("0106"))
            && !disk.0.contains_key("fnd/fnd/fE/hello.txt")
            && release(&mut f2, T, &fe("k1"), &mut disk, Layout::default()).is_err(),
        || format!("{s2:?}"),
    );
    // A new content after a release takes a new id (header 00 kept).
    let v = ok(insert(
        &mut f2,
        T,
        "n.txt",
        b"new",
        None,
        &mut disk,
        Layout::default(),
    ));
    t.check("id after release", v == Value::Entry(7), || {
        format!("{v:?}")
    });
    t.check(
        "value text",
        Value::parse(&fc("k1").text()) == Some(fc("k1"))
            && Value::parse(k3) == Some(fc("k3"))
            && Value::Entry(1).text() == "01\u{E000}",
        || "value".into(),
    );
}

fn sch02(t: &mut Tally) {
    let direct = |s: &str| store_text(s).ok() == Some(TextValue::Direct(x_scsu(s)));
    t.check(
        "§2.8 é = B3",
        store_text("é").ok() == Some(TextValue::Direct(vec![0xB3])),
        || "é".into(),
    );
    for n in [10, 100, 200, 254, 255, 256, 300, 1000] {
        let s = "x".repeat(n);
        t.check(&format!("§2.8 comment {n} inline"), direct(&s), || {
            format!("{n}")
        });
    }
    for n in [50, 100] {
        t.check(
            &format!("§2.8 name {n} inline"),
            direct(&"n".repeat(n)),
            || format!("{n}"),
        );
    }
    let node = |s: &str| match store_text(s) {
        Ok(TextValue::Node(c)) => c,
        _ => Vec::new(),
    };
    let long = node(&"x".repeat(2000));
    t.check(
        "§2.8 2000 × x",
        long.len() == 3
            && long[0] == (vec![0], hex("000007D0 000007D0 00000004"))
            && long[1] == (vec![1], x(&"x".repeat(1000)))
            && long[2] == (vec![2], x(&"x".repeat(1000))),
        || format!("{} children", long.len()),
    );
    let ja = node("日本語");
    t.check(
        "§2.8 日本語",
        ja == [
            (vec![0], hex("00000007 00000003")),
            (vec![1], hex("553FBF3D76D0C4")),
        ],
        || format!("{ja:02X?}"),
    );
    // A 40-character Japanese comment of 70 bytes: the spec does not give
    // its text; a synthetic 40-character, 70-byte text checks the header.
    let s40 = format!("{}{}", "a".repeat(11), "日".repeat(29));
    let h40 = node(&s40);
    t.check(
        "§2.8 40 chars / 70 bytes",
        h40.first() == Some(&(vec![0], hex("00000046 00000028"))) && h40.len() == 2,
        || format!("{h40:02X?}"),
    );
    t.check(
        "§2.8 container value",
        node("01\u{E000}")
            == [
                (vec![0], hex("00000005 00000003")),
                (vec![1], hex("6A6B4132DA")),
            ],
        || "container".into(),
    );

    // Writers: table name, field name and comment, value list name.
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    let tb = ok(create_table(&mut f, "日本語", WHO, Layout::default()));
    let mut spec = NewField::standard(DataType::Text);
    spec.comment = Some("日本語".into());
    let (fid, _) = ok(create_field(
        &mut f,
        tb.id,
        "é日本",
        &spec,
        WHO,
        Layout::default(),
    ));
    let mut spec2 = NewField::standard(DataType::Text);
    spec2.comment = Some("x".repeat(2000));
    let (fid2, _) = ok(create_field(
        &mut f,
        tb.id,
        "élan",
        &spec2,
        WHO,
        Layout::default(),
    ));
    let vl = ok(create_value_list(
        &mut f,
        "日本語",
        &VlDef::new(0),
        &["a"],
        WHO,
        Layout::default(),
    ));
    let node_at = |at: &str, h: &str, d: &str| {
        has_marker(&f, at)
            && val(&f, &format!("{at}/00")) == Some(hex(h))
            && val(&f, &format!("{at}/01")) == Some(hex(d))
    };
    t.check(
        "§2.8 write table name",
        node_at("03/10/05/8001/10", "00000007 00000003", "553FBF3D76D0C4"),
        || "table".into(),
    );
    t.check(
        "§2.8 write field comment",
        node_at(
            &format!("8001/03/05/{fid:02X}/03"),
            "00000007 00000003",
            "553FBF3D76D0C4",
        ),
        || "comment".into(),
    );
    t.check(
        "§2.8 write field name é日本",
        has_marker(&f, &format!("8001/03/05/{fid:02X}/10"))
            && val(&f, &format!("8001/03/05/{fid:02X}/10/00")) == Some(hex("00000006 00000003")),
        || format!("{:02X?}", val(&f, &format!("8001/03/05/{fid:02X}/10/00"))),
    );
    t.check(
        "§2.8 write inline accented name",
        val(&f, &format!("8001/03/05/{fid2:02X}/10")) == Some(x_scsu("élan")),
        || "élan".into(),
    );
    t.check(
        "§2.8 write 2000-byte comment",
        val(&f, &format!("8001/03/05/{fid2:02X}/03/00")) == Some(hex("000007D0 000007D0 00000004"))
            && val(&f, &format!("8001/03/05/{fid2:02X}/03/02")).map(|v| v.len()) == Some(1000),
        || "long".into(),
    );
    t.check(
        "§2.8 write value list name",
        node_at(
            &format!("21/05/{vl:02X}/10"),
            "00000007 00000003",
            "553FBF3D76D0C4",
        ),
        || "vl".into(),
    );
    let fields = ok(read_fields(&f, tb.id));
    t.check(
        "§2.8 read back",
        ok(read_catalog(&f, &TABLES))
            .entries
            .get(&tb.id)
            .map(|e| e.name.as_str())
            == Some("日本語")
            && fields
                .fields
                .get(&fid)
                .map(|x| (x.name.as_str(), x.comment.as_deref()))
                == Some(("é日本", Some("日本語")))
            && fields.fields.get(&fid2).and_then(|x| x.comment.clone()) == Some("x".repeat(2000))
            && ok(read_value_lists(&f)).get(&vl).map(|l| l.name.as_str()) == Some("日本語"),
        || "read".into(),
    );
}

/// Inline stored bytes: SCSU (one byte per Latin-1 char) XOR `5A`.
fn x_scsu(s: &str) -> Vec<u8> {
    fmstore::text::encode_text(s)
}

/// SCH-06 v1.2 (correction of v1.1): the second field's options in byte
/// 2 (V30); the same bits in byte 1 are ignored (V31).
fn sch06(t: &mut Tally) {
    let rest = "0403D00001 020106 0001 0403D00001 020107 0001 020100 020100 020100 017A";
    for (id, head, byte2, second) in [
        // V30: p0–p3 as FileMaker Pro 26 wrote them.
        ("V30 p0", "01 00 00", 0x00, false),
        ("V30 p1", "01 00 06", 0x06, true),
        ("V30 p2", "01 00 02", 0x02, true),
        ("V30 p3", "01 00 06", 0x06, true),
        // V31: p1, p2 rewritten to the byte-1 form read as no option.
        ("V31 p1", "01 06 00", 0x00, false),
        ("V31 p2", "01 02 00", 0x00, false),
    ] {
        let b = hex(&format!("{head} {rest}"));
        let d = VlDef::parse(&b);
        t.check(
            &format!("SCH-06 v1.2 {id}"),
            d.as_ref().is_some_and(|d| {
                d.second_options == byte2
                    && d.by_second() == second
                    && d.encode().as_deref() == Some(&b[..])
            }),
            || format!("{d:?}"),
        );
    }
    // Written lists begin `01 00 <options>`.
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    let mut ok_all = true;
    for (i, o) in [0u8, 6, 2].into_iter().enumerate() {
        let mut d = VlDef::field(FieldRef::new(FND, 6));
        d.second = FieldRef::new(FND, 7);
        d.second_options = o;
        let id = ok(create_value_list(
            &mut f,
            &format!("q{i}"),
            &d,
            &[],
            WHO,
            Layout::default(),
        ));
        ok_all &=
            val(&f, &format!("21/05/{id:02X}/02")).map(|v| v[..3].to_vec()) == Some(vec![1, 0, o]);
    }
    t.check("SCH-06 v1.2 write", ok_all, || "write".into());
    // V32: a custom list typed empty, a, empty, b, empty, empty, c, empty:
    // `03` holds `0D 61 0D 0D 62 0D 0D 0D 63`; ValueListItems gives the 7
    // values (`¶a¶¶b¶¶¶c`, 9 characters).
    let typed = ["", "a", "", "b", "", "", "c", ""];
    let id = ok(create_value_list(
        &mut f,
        "cu",
        &VlDef::new(fmstore::valuelists::CUSTOM),
        &typed,
        WHO,
        Layout::default(),
    ));
    let stored = val(&f, &format!("21/05/{id:02X}/03"))
        .map(|v| v.iter().map(|b| b ^ 0x5A).collect::<Vec<u8>>());
    struct Lists(BTreeMap<u32, fmstore::valuelists::ValueList>);
    impl fmstore::valuelists::ValueListFile for Lists {
        fn value_lists(&self) -> BTreeMap<u32, fmstore::valuelists::ValueList> {
            self.0.clone()
        }
        fn field(&self, _: u32, _: u32) -> Option<(DataType, fmstore::index::Lang)> {
            None
        }
        fn records(&self, _: u32) -> Vec<u64> {
            Vec::new()
        }
        fn value(&self, _: u32, _: u64, _: u32) -> String {
            String::new()
        }
        fn related(&self, _: u32, _: u32) -> Vec<u64> {
            Vec::new()
        }
    }
    let lists = Lists(ok(read_value_lists(&f)));
    let l = &lists.0[&id];
    let items = fmstore::valuelists::value_list_items(&lists, "", "CU").join("\r");
    t.check(
        "SCH-06 v1.2 V32",
        stored == Some(hex("0D 61 0D 0D 62 0D 0D 0D 63"))
            && l.values.len() == 7
            && items == "\ra\r\rb\r\r\rc"
            && items.chars().count() == 9,
        || format!("{stored:02X?} {:?}", l.values),
    );
}

/// REC-08 v1.1: the marker and the name encodings (C09).
fn rec08_v11(t: &mut Tally) {
    let marker = fmstore::text::scsu_decode(&hex("1B 68 80"));
    t.check(
        "v1.1 §2.2 marker U+E000",
        containers::MARKER == '\u{E000}' && marker.as_deref() == Ok("\u{E000}"),
        || format!("{marker:?}"),
    );
    let name = "\u{E9}\u{20AC}.txt";
    let s = containers::streams_of(name, b"Hi", Some(("fnd/fE/", name)));
    let stream = |tag: &[u8; 4]| s.as_ref().and_then(|s| s.get(tag)).cloned();
    let fnam_tail = hex("0006 B35C76742E222E");
    t.check(
        "C09 FNAM 0006 + 7 bytes",
        stream(b"FNAM").is_some_and(|v| v.ends_with(&fnam_tail) && v.len() == 4 + 5 + 9)
            && stream(b"FNAM").and_then(|v| parse_fnam(&v)) == Some(("file".into(), name.into())),
        || format!("{:02X?}", stream(b"FNAM")),
    );
    t.check(
        "C09 file name raw UTF-8",
        stream(b"file").is_some_and(|v| v.ends_with(&hex("C3A9E282AC2E74787400")))
            && stream(b"file").and_then(|v| parse_remote(&v)).map(|r| r.2) == Some(name.into()),
        || format!("{:02X?}", stream(b"file")),
    );
    t.check(
        "C09 REMO raw UTF-8",
        stream(b"REMO") == Some([&[0u8; 8][..], b"fnd/fE/\0"].concat()),
        || format!("{:02X?}", stream(b"REMO")),
    );
}

#[test]
fn rec08_sch02_sch06_vectors() {
    let mut t = Tally::default();
    rec08(&mut t);
    rec08_v11(&mut t);
    sch02(&mut t);
    sch06(&mut t);
    t.report("REC-08 / SCH-02 §2.8 / SCH-06 v1.1");
}

/// REC-08 v1.6 B20–B22: *Gérer les conteneurs* › *Miniatures* in byte 16
/// of key `02 18` (with an open layout set, as in the analyst's files):
/// `01` by default, `00` off, `03` on and permanent; each written and read
/// back. The base folder of *Modifier le répertoire de base* written to
/// catalogue 38, made when absent (B10's form) and removed by *Supprimer*.
#[test]
fn rec08_v16_manage_containers() {
    use fmstore::file_options::{FileOptions, Thumbnails, read_file_options, write_file_options};
    let mut file = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    let mut o = FileOptions {
        open_layout: Some(1),
        ..FileOptions::default()
    };
    // B20: the defaults.
    assert_eq!(o.thumbnails(), Thumbnails::default());
    assert_eq!(o.encode()[16], 0x01, "B20");
    let cases = [
        ("B21", false, false, 0x00),
        ("B22", true, true, 0x03),
        ("B20", true, false, 0x01),
    ];
    for (id, generate, permanent, byte) in cases {
        let t = Thumbnails {
            generate,
            permanent,
        };
        o.set_thumbnails(t);
        assert_eq!(o.encode()[16], byte, "{id}");
        ok(write_file_options(&mut file, &o, Layout::default()));
        let back = ok(read_file_options(&file)).unwrap();
        assert_eq!((back.thumbnails(), back.encode()), (t, o.encode()), "{id}");
    }
    // Base folder: none, made, edited, removed.
    assert_eq!(ok(containers::base_folder(&file)), "");
    for path in ["fnd/", "xyz/"] {
        ok(containers::set_base_folder(
            &mut file,
            Some(path),
            Layout::default(),
        ));
        assert_eq!(ok(containers::base_folder(&file)), path);
    }
    ok(containers::set_base_folder(
        &mut file,
        None,
        Layout::default(),
    ));
    assert_eq!(ok(containers::base_folder(&file)), "");
    // An existing one-byte entry (the analyst's form) is edited in place.
    let mut file = ok(build_items(
        Header::new(0x1000),
        &base_folder_items("fnd/"),
        Layout::default(),
    ));
    ok(containers::set_base_folder(
        &mut file,
        Some("abc/"),
        Layout::default(),
    ));
    assert_eq!(ok(containers::base_folder(&file)), "abc/");
}
