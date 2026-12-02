//! STO-07 v1.1 §2.3.1: the self-contained copy with external and
//! by-reference container data, on a synthetic `ctn` (REC-08 §3) whose
//! external files live in an in-memory file system. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::Tally;
use fmstore::containers::{
    self, FILE, FNAM, MemDisk, PNGF, REMO, Store, Value, create_container_field, insert,
    insert_reference, read, read_store_of,
};
use fmstore::copies::{CopyKind, run_step, save_copy, save_copy_step, self_contained_copy};
use fmstore::header::Header;
use fmstore::record::{Record, read_record, write_record};
use fmstore::records::record_path;
use fmstore::runtime::MemFs;
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const FND: u32 = 1_065_089;
const T: u32 = 129;
const FC: u16 = 6;
const FE: u16 = 7;
const RECS: u32 = 7;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

/// A 1 × 1 PNG of 70 bytes (REC-08 §2.3, entry 3).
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
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..],
        &chunk(b"IHDR", &ihdr),
        &chunk(b"IDAT", &[0x78; 13]),
        &chunk(b"IEND", &[]),
    ]
    .concat()
}

fn big() -> Vec<u8> {
    (0..2306u32).map(|i| b'a' + (i % 26) as u8).collect()
}

/// `ctn`: table `fnd`, `fC` (embedded) and `fE` (open storage
/// `fnd/fE/`). Entries 1–8 as in §2.3.1 (`02`/`04`/`06`/`07` external,
/// `07` = `é€.txt` holding `Hi`), 9 an external file with no embedded
/// twin (🔸), and record k3's `fC` by reference to `ref.txt`.
/// Returns the file and the original's folder as a [`MemDisk`].
fn build_ctn() -> (Vec<u8>, MemDisk) {
    let lay = Layout::default();
    let mut file = ok(build_items(Header::new(0x1000), &[], lay));
    ok(create_table(&mut file, "fnd", WHO, lay));
    ok(create_container_field(&mut file, T, "fC", None, WHO, lay));
    let folder = containers::default_folder("fnd", "fE");
    ok(create_container_field(
        &mut file,
        T,
        "fE",
        Some((&folder, FND)),
        WHO,
        lay,
    ));
    let mut disk = MemDisk::default();
    let mut put = |file: &mut Vec<u8>, name: &str, bytes: &[u8], ext: bool| {
        let f = ext.then_some(folder.as_str());
        ok(insert(file, T, name, bytes, f, &mut disk, lay)).text()
    };
    let hello = b"Hello world".to_vec();
    // record → (fC, fE)
    let mut recs: Vec<(Option<String>, Option<String>)> = Vec::new();
    for (name, bytes) in [
        ("hello.txt", &hello),
        ("p.png", &png()),
        ("big.txt", &big()),
    ] {
        let c = put(&mut file, name, bytes, false);
        let e = put(&mut file, name, bytes, true);
        recs.push((Some(c), Some(e)));
    }
    let r = insert_reference("ref.txt", "/C:/Users/analyst/ctn/ref.txt").text();
    recs.insert(2, (Some(r), None)); // k3
    // k5: the same hello.txt again, sharing k1's entries (REC-08 §2.4).
    let c = put(&mut file, "hello.txt", &hello, false);
    let e = put(&mut file, "hello.txt", &hello, true);
    recs.push((Some(c), Some(e)));
    let e7 = put(&mut file, "é€.txt", b"Hi", true);
    let c8 = put(&mut file, "é€.txt", b"Hi", false);
    recs.push((Some(c8), Some(e7))); // k6
    let e9 = put(&mut file, "lonely.txt", b"only outside", true);
    recs.push((None, Some(e9))); // k7
    assert_eq!(recs.len() as u32, RECS);
    for (n, (c, e)) in recs.into_iter().enumerate() {
        let mut r = Record::default();
        for (f, v) in [(FC, c), (FE, e)] {
            if let Some(v) = v {
                r.fields.entry(f).or_default().insert(1, v);
            }
        }
        let path = record_path(T, n as u32 + 1).unwrap_or_default();
        ok(write_record(&mut file, &path, &r, lay));
    }
    disk.0
        .insert("ref.txt".into(), b"reference data 12345".to_vec());
    (file, disk)
}

fn value(f: &[u8], rec: u32, field: u16) -> Option<Value> {
    let path = record_path(T, rec).unwrap_or_default();
    let r = ok(read_record(f, &path));
    r.fields.get(&field)?.get(&1).and_then(|t| Value::parse(t))
}

/// Every container value of the file, read back: (record, field) →
/// (name, bytes), or the error text.
type Contents = BTreeMap<(u32, u16), Result<(String, Vec<u8>), String>>;

fn contents(f: &[u8], disk: &MemDisk) -> Contents {
    let mut out = BTreeMap::new();
    for rec in 1..=RECS {
        for field in [FC, FE] {
            if let Some(v) = value(f, rec, field) {
                let c = read(f, T, &v, disk)
                    .map(|c| (c.name, c.bytes))
                    .map_err(|e| e.to_string());
                out.insert((rec, field), c);
            }
        }
    }
    out
}

fn refs(s: &Store) -> BTreeMap<u32, u32> {
    s.entries.iter().map(|(&id, e)| (id, e.refs)).collect()
}

#[test]
fn sto07_v11_self_contained() {
    let mut t = Tally::default();
    let (orig, disk) = build_ctn();
    let before = ok(read_store_of(&orig, T));
    let ext = |s: &Store| -> Vec<u32> {
        s.entries
            .values()
            .filter(|e| e.streams.contains_key(&REMO))
            .map(|e| e.id)
            .collect()
    };
    t.check(
        "setup: external entries",
        ext(&before) == [2, 4, 6, 7, 9],
        || format!("{:?}", ext(&before)),
    );
    let want_before = BTreeMap::from([
        (1, 2),
        (2, 2),
        (3, 1),
        (4, 1),
        (5, 1),
        (6, 1),
        (7, 1),
        (8, 1),
        (9, 1),
    ]);
    t.check("setup: counts", refs(&before) == want_before, || {
        format!("{:?}", refs(&before))
    });
    let originals = contents(&orig, &disk);
    t.check(
        "setup: all values read",
        originals.len() == 12 && originals.values().all(Result::is_ok),
        || format!("{originals:?}"),
    );

    // §2.3.1 through the step, on a file system: the original in C:/db.
    let dir = PathBuf::from("C:/db");
    let mut fs = MemFs::default();
    for (p, b) in &disk.0 {
        fs.files.insert(dir.join(p), b.clone());
    }
    fs.files.insert(dir.join("ctn.fmp12"), orig.clone());
    let files_before: Vec<PathBuf> = fs.files.keys().cloned().collect();
    let out = PathBuf::from("C:/out/ctn copie.fmp12");
    let step = save_copy_step(CopyKind::SelfContained, Vec::new());
    let code = run_step(&orig, &dir.join("ctn.fmp12"), &step, Some(&out), 0, &mut fs);
    t.check("step error 0", code == 0, || format!("{code}"));
    let copy = fs.files.get(&out).cloned().unwrap_or_default();
    let mut files_after: Vec<PathBuf> = fs.files.keys().cloned().collect();
    files_after.retain(|p| p != &out);
    t.check(
        "no folder or file written beside the copy",
        files_after == files_before,
        || format!("{files_after:?}"),
    );
    t.check("size = original's", copy.len() == orig.len(), || {
        format!("{} vs {}", copy.len(), orig.len())
    });
    let direct = ok(self_contained_copy(&orig, &disk));
    t.check(
        "self_contained_copy = step's bytes (store)",
        { refs(&ok(read_store_of(&direct, T))) == refs(&ok(read_store_of(&copy, T))) },
        String::new,
    );

    let s = ok(read_store_of(&copy, T));
    t.check("external entries gone", ext(&s).is_empty(), || {
        format!("{:?}", ext(&s))
    });
    for id in [2, 4, 6, 7] {
        t.check(
            &format!("merged entry {id:02} removed"),
            !s.entries.contains_key(&id),
            String::new,
        );
    }
    for (id, want) in [(1, 4), (3, 2), (5, 2), (8, 2)] {
        let got = s.entries.get(&id).map(|e| e.refs);
        t.check(
            &format!("entry {id:02} count → {want}"),
            got == Some(want),
            || format!("{got:?}"),
        );
    }
    let e9 = s.entries.get(&9);
    t.check(
        "🔸 unmatched external 09 embedded in place (FILE, no REMO)",
        e9.is_some_and(|e| {
            e.streams.get(&FILE).map(Vec::as_slice) == Some(b"only outside")
                && !e.streams.contains_key(&REMO)
                && !e.streams.contains_key(b"file")
        }),
        || format!("{e9:?}"),
    );
    let e10 = s.entries.get(&10);
    t.check(
        "by-reference → new entry 10 (FILE, FNAM, count 1)",
        e10.is_some_and(|e| {
            e.streams.get(&FILE).map(Vec::as_slice) == Some(b"reference data 12345")
                && e.streams.contains_key(&FNAM)
                && e.refs == 1
        }),
        || format!("{e10:?}"),
    );
    t.check("header count", s.count == 6 && s.entries.len() == 6, || {
        format!("{} / {:?}", s.count, s.entries.keys())
    });
    t.check(
        "PNG stays PNGf",
        s.entries
            .get(&3)
            .is_some_and(|e| e.streams.contains_key(&PNGF)),
        String::new,
    );
    for (rec, field, want) in [
        (1, FE, 1),
        (2, FE, 3),
        (3, FC, 10),
        (4, FE, 5),
        (5, FE, 1),
        (6, FE, 8),
        (7, FE, 9),
    ] {
        let got = value(&copy, rec, field);
        t.check(
            &format!("k{rec} field {field} → entry {want:02}"),
            got == Some(Value::Entry(want)),
            || format!("{got:?}"),
        );
    }
    // Every value reads its data with no external folder at all.
    let read_back = contents(&copy, &MemDisk::default());
    t.check(
        "every container reads its data without the folder",
        read_back == originals,
        || format!("{read_back:?}"),
    );

    // §2.3.1 plain copy: the store and records as they are.
    let plain = ok(save_copy(&orig, CopyKind::Copy));
    let ps = ok(read_store_of(&plain, T));
    t.check("plain copy: store identical", ps == before, String::new);
    t.check(
        "plain copy: REMO / file / pngF kept",
        {
            ext(&ps) == [2, 4, 6, 7, 9]
                && ps
                    .entries
                    .get(&2)
                    .is_some_and(|e| e.streams.contains_key(b"file"))
                && ps
                    .entries
                    .get(&4)
                    .is_some_and(|e| e.streams.contains_key(b"pngF"))
        },
        String::new,
    );
    t.check(
        "plain copy: reference kept",
        matches!(value(&plain, 3, FC), Some(Value::Reference { .. })),
        String::new,
    );
    let mut fs2 = MemFs::default();
    let code = run_step(
        &orig,
        Path::new("C:/db/ctn.fmp12"),
        &save_copy_step(CopyKind::Copy, Vec::new()),
        Some(&out),
        0,
        &mut fs2,
    );
    t.check(
        "plain copy step: only the file written",
        code == 0 && fs2.files.keys().eq([&out]),
        || format!("{code} {:?}", fs2.files.keys()),
    );
    t.check(
        "plain copy: external data missing without the folder",
        contents(&plain, &MemDisk::default())
            .values()
            .filter(|r| r.is_err())
            .count()
            == 7,
        String::new,
    );

    // §2.3.1 SaveAsType.
    let names = [
        (CopyKind::Copy, Some("Copy")),
        (CopyKind::Clone, Some("Clone")),
        (CopyKind::SelfContained, Some("SelfContainedCopy")),
        (CopyKind::Compacted, None),
    ];
    t.check(
        "SaveAsType names",
        names.iter().all(|(k, n)| k.save_as_type() == *n),
        String::new,
    );
    t.check(
        "SaveAsType round trip",
        names
            .iter()
            .filter_map(|(k, n)| n.map(|n| (k, n)))
            .all(|(k, n)| CopyKind::from_save_as_type(n) == *k),
        String::new,
    );
    t.check(
        "other names paste as Copy",
        ["Compacted", "SelfContained", "Compact", "CloneNoRecords"]
            .iter()
            .all(|n| CopyKind::from_save_as_type(n) == CopyKind::Copy),
        String::new,
    );

    // Without external data the self-contained copy is the plain copy.
    let mut lone = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut lone, "x", WHO, Layout::default()));
    t.check(
        "no external data: self-contained = plain",
        ok(self_contained_copy(&lone, &MemDisk::default())) == ok(save_copy(&lone, CopyKind::Copy)),
        String::new,
    );
    t.report("STO-07 v1.1 §2.3.1");
}
