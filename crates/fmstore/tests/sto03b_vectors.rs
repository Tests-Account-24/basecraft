//! STO-03b v1.1 test vectors (§3), on synthetic buffers.
//!
//! The byte strings of §2.3 and §3 are transcribed by `tests/gen_sto03b.py`
//! into `tests/sto03b/tables.rs`; the rest of each row is prose and is
//! written below. Files are either `common::build` (a hand-written
//! single-level tree) or the crate's tree builder. Run with `--nocapture`
//! to see the summary.
#![allow(clippy::panic)]

mod common;

mod tables {
    include!("sto03b/tables.rs");
}

use std::collections::BTreeMap;

use common::{PAGE, Rng, Tally, base, rank_key};
use fmstore::header::{Damage, Header, HeaderError};
use fmstore::pages::{Page, ascending, chain, check_links, page_count};
use fmstore::stream::{
    EncodeError, Event, FileError, FullKey, Key, SliceHeader, decode_index, encode, slice_value,
};
use fmstore::tree::{
    IndexEntry, Start, build, encode_index_page, index_entries, leaf_entries, lookup,
};
use fmstore::update::check_layout;

const RECOVER: HeaderError = HeaderError::Damaged(Damage::NeedsRecovery);

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

/// The first byte group of a §3 row.
fn row(id: &str) -> &'static [u8] {
    match tables::ROWS.iter().find(|r| r.0 == id) {
        Some((_, [(b, _), ..])) => b,
        _ => panic!("no bytes for {id}"),
    }
}

fn page<'a>(f: &'a [u8], p: u32) -> Page<'a> {
    match Page::at(f, p) {
        Some(p) => p,
        None => panic!("no page {p}"),
    }
}

/// Replaces page `p`'s data and free count (STO-02 §2.1).
fn set_data(f: &mut [u8], p: u32, data: &[u8]) {
    let o = p as usize * PAGE;
    f[o + 0x0E..o + 0x10].copy_from_slice(&((4076 - data.len()) as u16).to_be_bytes());
    f[o + 0x14..o + PAGE].fill(0);
    f[o + 0x14..o + 0x14 + data.len()].copy_from_slice(data);
}

fn k(segs: &[&[u8]]) -> FullKey {
    segs.iter().map(|s| s.to_vec()).collect()
}

fn entry(start: Start, child: u32) -> (Start, u32) {
    (start, child)
}

fn starts(e: &[IndexEntry]) -> Vec<(Start, u32)> {
    e.iter().map(|e| (e.start.clone(), e.child)).collect()
}

/// A leaf holding one value under `full`.
fn leaf(full: &FullKey, value: &[u8]) -> Vec<u8> {
    let (key, path) = match full.split_last() {
        Some(s) => s,
        None => panic!("empty key"),
    };
    let mut ev: Vec<Event> = path
        .iter()
        .map(|k| Event::Push {
            key: k.clone(),
            flags: 0,
        })
        .collect();
    ev.push(Event::Value {
        key: key.clone(),
        value: value.to_vec(),
        flags: 0,
    });
    ok(encode(&ev))
}

/// The first full key of a page: a leaf's first entry, or an index page's
/// first start.
fn first_key(f: &[u8], p: u32) -> Option<FullKey> {
    let pg = page(f, p);
    if pg.kind() == 0 {
        ok(leaf_entries(&pg)).first().map(|e| e.0.clone())
    } else {
        ok(index_entries(&pg))
            .first()
            .map(|e| e.start.key().to_vec())
    }
}

/// O02/O03 for a whole file: every real-key index entry equals its
/// child's first full key, and the leaves named by the index, in entry
/// order, are the ascending leaf walk.
fn index_matches(f: &[u8]) -> Result<(), String> {
    let mut leaves = Vec::new();
    let mut todo = vec![1u32];
    // Depth-first in entry order.
    while let Some(p) = todo.pop() {
        let pg = page(f, p);
        if pg.kind() == 0 {
            leaves.push(p);
            continue;
        }
        let es = ok(index_entries(&pg));
        for e in &es {
            if let Start::Key(key) = &e.start
                && first_key(f, e.child).as_ref() != Some(key)
            {
                return Err(format!("entry {key:?} → {} mismatch", e.child));
            }
        }
        todo.extend(es.iter().rev().map(|e| e.child));
    }
    let walk: Vec<u32> = ascending(f).map(|p| p.number()).collect();
    if walk == leaves {
        Ok(())
    } else {
        Err(format!("index leaves {leaves:?} vs walk {walk:?}"))
    }
}

/// A loc_de-like 54-page file whose page 1 is O04 followed by the §2.3
/// example, with leaves 2, 51, 52, 53 holding keys that fit it.
fn loc_de_example() -> Vec<u8> {
    let mut f = base();
    let mut p1 = row("O04").to_vec();
    p1.extend_from_slice(tables::EXAMPLE);
    set_data(&mut f, 1, &p1);
    for (p, full) in [
        (2, k(&[&[1], &[1]])),
        (52, k(&[&[2], &[0x87], &[3]])),
        (53, k(&[&[2], &[0x88], &[2]])),
        (51, k(&[&[3], &[0x11], &[1], &[0xFC, 2]])),
    ] {
        set_data(&mut f, p, &leaf(&full, &[p as u8]));
    }
    f
}

#[test]
fn sto03b_vectors() {
    let mut t = Tally::default();

    // §2.1: segment by segment, unsigned bytes, a prefix first; the key
    // form plays no part.
    t.check(
        "§2.1",
        k(&[&[0x20]]) > k(&[&[0x1F, 0xFF]])
            && k(&[&[1, 2]]) < k(&[&[1, 2, 0]])
            && k(&[&[3], &[0x11]]) < k(&[&[3], &[0x11], &[0]])
            && k(&[&[0x80]]) > k(&[&[0x7F, 0xFF, 0xFF]]),
        || "order".into(),
    );

    // O04 and the §2.3 example: entries and paths as the table gives them,
    // and the writer gives the same bytes back.
    {
        let f = loc_de_example();
        let p1 = page(&f, 1);
        let es = ok(index_entries(&p1));
        let want = vec![
            entry(
                Start::Sentinel {
                    path: vec![],
                    mode: 1,
                },
                2,
            ),
            entry(Start::Key(k(&[&[2], &[0x87], &[3]])), 52),
            entry(Start::Key(k(&[&[2], &[0x88], &[2]])), 53),
            entry(Start::Key(k(&[&[3], &[0x11], &[1], &[0xFC, 2]])), 51),
        ];
        t.check("O04", starts(&es) == want, || format!("{es:?}"));
        let paths: Vec<Vec<Key>> = ok(decode_index(p1.data()))
            .iter()
            .filter(|i| matches!(i.event, Event::Value { .. }))
            .map(|i| i.path.clone())
            .collect();
        let after = ok(decode_index(p1.data()));
        let after: Vec<_> = after.iter().map(|i| i.path.len()).collect();
        t.check(
            "§2.3/paths",
            paths
                == [
                    k(&[&[2], &[0x87]]),
                    k(&[&[2], &[0x88]]),
                    k(&[&[3], &[0x11], &[1]]),
                ]
                && after == [0, 1, 2, 2, 2, 2, 1, 2, 3, 3],
            || format!("{paths:?} {after:?}"),
        );
        let re = ok(encode_index_page(&es));
        t.check("§2.3/re-encode", re == p1.data(), || format!("{re:02X?}"));
        // Lookup (§2.6) through that page, and O09: (03, 11, 01, FC02)
        // comes before the subtree (04, …).
        let found = [
            (k(&[&[2], &[0x87]]), vec![3], Some(vec![52])),
            (k(&[&[2], &[0x88]]), vec![2], Some(vec![53])),
            (k(&[&[3], &[0x11], &[1]]), vec![0xFC, 2], Some(vec![51])),
            (k(&[&[1]]), vec![1], Some(vec![2])),
            (k(&[&[2], &[0x87]]), vec![4], None),
        ]
        .iter()
        .all(|(p, key, want)| ok(lookup(&f, p, key)) == *want);
        t.check("§2.6/lookup", found && Header::open(&f).is_ok(), || {
            "lookup".into()
        });
        t.check(
            "O09",
            k(&[&[3], &[0x11], &[1], &[0xFC, 2]]) < k(&[&[4]])
                && es[3].start.le(&k(&[&[4], &[0]]))
                && ok(lookup(&f, &k(&[&[4]]), &[0])).is_none(),
            || "order".into(),
        );
    }

    // O05: page 1 of Y1: the sentinel names page 574, then 4 entries.
    {
        let mut d = row("O05").to_vec();
        for (i, p) in [575u32, 1017, 1459, 1895].iter().enumerate() {
            d.extend_from_slice(&[0x20, 0x80 + i as u8, 0xC3, 0x01]);
            d.extend_from_slice(&p.to_be_bytes());
        }
        let mut f = vec![0u8; 2 * PAGE];
        f[PAGE + 0x0C..PAGE + 0x0E].copy_from_slice(&2u16.to_be_bytes());
        set_data(&mut f, 1, &d);
        let es = ok(index_entries(&page(&f, 1)));
        let children: Vec<u32> = es.iter().map(|e| e.child).collect();
        t.check(
            "O05",
            children == [574, 575, 1017, 1459, 1895]
                && matches!(&es[0].start, Start::Sentinel { mode: 1, .. }),
            || format!("{children:?}"),
        );
    }

    // O06: an index page that starts with flagged pushes, then one entry
    // per leaf page.
    {
        let mut f = vec![0u8; 2 * PAGE];
        set_data(&mut f, 1, row("O06"));
        let es = ok(index_entries(&page(&f, 1)));
        let path = k(&[&[0x80, 1], &[5], &[4], &[0x0C]]);
        let mut a = path.clone();
        a.push(vec![0x81, 0x2A]);
        let mut b = path.clone();
        b.push(vec![0x81, 0x2D]);
        t.check(
            "O06",
            starts(&es) == [entry(Start::Key(a), 0x371), entry(Start::Key(b), 0x372)],
            || format!("{es:?}"),
        );
    }

    // O10: `DB 00 FF PPPPPPPP` (page number filled in), and the 🔸 "after
    // the end of the path" reading used by lookup.
    {
        let mut d = vec![0x20, 0x05];
        d.extend_from_slice(row("O10"));
        d.extend_from_slice(&7u32.to_be_bytes());
        let ev = ok(decode_index(&d));
        let s = Start::Sentinel {
            path: k(&[&[5]]),
            mode: 0xFF,
        };
        t.check(
            "O10",
            ev[1].event
                == Event::Sentinel {
                    mode: 0xFF,
                    page: 7,
                    flags: 0xC0,
                }
                && ev[1].path == k(&[&[5]])
                && !s.le(&k(&[&[5], &[0xFF]]))
                && s.le(&k(&[&[6]]))
                && !s.le(&k(&[&[4]])),
            || format!("{ev:?}"),
        );
    }

    // O12, O13: slice headers of 200 001 and 2 000 001 bytes.
    for (id, len, slices, last) in [
        ("O12", 200_001usize, 201usize, vec![0x80, 0x49]),
        ("O13", 2_000_001, 2001, vec![0x87, 0x51]),
    ] {
        let ev = ok(slice_value(
            &vec![7; len],
            SliceHeader::Text { chars: len as u32 },
        ));
        let keys: Vec<(Key, usize)> = ev
            .iter()
            .filter_map(|e| match e {
                Event::Value { key, value, .. } => Some((key.clone(), value.len())),
                _ => None,
            })
            .collect();
        let head = match &ev[0] {
            Event::Value { value, .. } => value.clone(),
            _ => vec![],
        };
        let ordered = keys.windows(2).all(|w| k(&[&w[0].0]) < k(&[&w[1].0]));
        t.check(
            id,
            head.starts_with(row(id))
                && head.len() == 12
                && keys.len() == slices + 1
                && keys[0].0 == [0]
                && keys[127] == (vec![0x7F], 1000)
                && keys[128].0 == [0x80, 0x00]
                && keys.last() == Some(&(last, 1))
                && ordered,
            || format!("{:02X?} {:?}", head, keys.last()),
        );
    }

    // O01, O02, O03, O07, O11 on a two-level file from the tree builder.
    {
        let entries: Vec<(FullKey, Vec<u8>)> = (0..700u16)
            .map(|i| {
                (
                    k(&[&[0x80, 1], &[5], &i.to_be_bytes()]),
                    vec![i as u8; 2500],
                )
            })
            .collect();
        let f = ok(build(Header::new(1), &entries));
        let scan = ok(fmstore::tree::scan(&f));
        let increasing = scan.windows(2).all(|w| w[0].0 < w[1].0);
        t.check("O01", increasing && scan == entries, || "scan".into());
        let m = index_matches(&f);
        t.check("O02/O03", m.is_ok(), || format!("{m:?}"));
        let n = page_count(&f) as u32;
        let leaves: Vec<u32> = chain(&f, 0).map(|p| p.number()).collect();
        let index: Vec<u32> = chain(&f, 1).map(|p| p.number()).collect();
        let lowest = ok(index_entries(&page(&f, 1)))[0].child;
        t.check(
            "O07",
            leaves.len() == 700
                && leaves.last() == Some(&2)
                && index.last() == Some(&lowest)
                && index.len() as u32 == n - 702
                && check_links(&f).is_ok(),
            || format!("index chain {index:?}"),
        );
        let kids = ok(index_entries(&page(&f, 1)));
        t.check(
            "O11",
            page(&f, 1).kind() == 2 && kids.iter().all(|e| page(&f, e.child).kind() == 1),
            || "kinds".into(),
        );
    }

    // O08: a 269-leaf file stays single-level (page 1 < 4076 bytes).
    {
        let entries: Vec<(FullKey, Vec<u8>)> = (0..269u16)
            .map(|i| (k(&[&[0x10], &i.to_be_bytes()]), vec![1; 3000]))
            .collect();
        let f = ok(build(Header::new(1), &entries));
        let used = page(&f, 1).data().len();
        t.check(
            "O08",
            page(&f, 1).kind() == 1 && page_count(&f) == 271 && used < 4076,
            || format!("page 1 uses {used}"),
        );
    }

    // Z0–Z3 on the base file (page 1: sentinel, then 9-byte entries).
    {
        let f = base();
        let z0 = Header::open(&f).is_ok()
            && (0..52)
                .all(|r| ok(lookup(&f, &[rank_key(r).to_vec()], &[1])) == Some(vec![0xAA; 3969]));
        t.check("Z0", z0, || "base".into());

        let mut z1 = base();
        let d = page(&z1, 1).data()[7..].to_vec();
        set_data(&mut z1, 1, &d);
        let e = Header::open(&z1).err();
        t.check("Z1", e == Some(RECOVER), || format!("{e:?}"));

        // Children of the first two real-key entries swapped.
        let mut z2 = base();
        let at = PAGE + 0x14 + 7 + 5;
        let (a, b) = (z2[at..at + 4].to_vec(), z2[at + 9..at + 13].to_vec());
        z2[at..at + 4].copy_from_slice(&b);
        z2[at + 9..at + 13].copy_from_slice(&a);
        let moved = ok(lookup(&z2, &[rank_key(1).to_vec()], &[1]));
        t.check("Z2", Header::open(&z2).is_ok() && moved.is_none(), || {
            "swapped entries".into()
        });

        let mut z3 = base();
        z3[PAGE + 0x14 + 3..PAGE + 0x14 + 7].copy_from_slice(&3u32.to_be_bytes());
        let e = Header::open(&z3).err();
        t.check("Z3", e == Some(RECOVER), || format!("{e:?}"));
    }

    // v1.1 §2.6 writer (STO-03c rule 4): an index that pops with `40` is
    // refused with *access permissions*; this replaces v1.0's "accept
    // both". Page 1 of the base file rewritten with `40` pops instead of
    // flags (T1).
    {
        let mut f = base();
        let mut d = vec![0x1B, 0, 1, 0, 0, 0, 2];
        let leaves: Vec<u32> = ascending(&f).map(|p| p.number()).collect();
        for (r, p) in leaves.iter().enumerate().skip(1) {
            d.extend_from_slice(&[0x28, (r >> 8) as u8, r as u8, 0x03, 0x01]);
            d.extend_from_slice(&p.to_be_bytes());
            d.push(0x40);
        }
        set_data(&mut f, 1, &d);
        let e = Header::open(&f).err();
        let entries = index_entries(&page(&f, 1)).err();
        let found = lookup(&f, &[rank_key(3).to_vec()], &[1]).err();
        t.check(
            "§2.6/40 refused",
            e == Some(HeaderError::Damaged(Damage::AccessPermissions))
                && matches!(
                    entries,
                    Some(FileError::IndexPop {
                        page: 1,
                        offset: 16
                    })
                )
                && matches!(found, Some(FileError::IndexPop { .. })),
            || format!("{e:?} {entries:?}"),
        );
    }

    // v1.1 §2.6 writer: flags only, and each index page but the lowest of
    // its level starts with its first child's real separator (STO-03c
    // rules 3 and 4), checked on a three-level file.
    {
        let mut rng = Rng(0x0BAD_5EED);
        let entries = generate(&mut rng, 6000, true);
        let f = ok(build(Header::new(1), &entries));
        let v = ok(check_layout(&f));
        t.check(
            "§2.6/writer",
            page(&f, 1).kind() >= 3 && v.is_empty(),
            || format!("{v:?}"),
        );
    }

    // §2.3 levels: a child must have its parent's kind minus 1.
    {
        let mut f = base();
        f[PAGE + 0x0C..PAGE + 0x0E].copy_from_slice(&2u16.to_be_bytes());
        let e = lookup(&f, &[rank_key(3).to_vec()], &[1]).err();
        t.check(
            "§2.3/levels",
            matches!(
                e,
                Some(FileError::Level {
                    kind: 0,
                    expected: 1,
                    ..
                })
            ) && Header::open(&f).err() == Some(RECOVER),
            || format!("{e:?}"),
        );
    }

    // §2.7 answer 5: the missing-pages check uses the index only.
    {
        let mut f = base();
        let at = PAGE + 0x14 + 7 + 5;
        f[at..at + 4].copy_from_slice(&54u32.to_be_bytes());
        let e = Header::open(&f).err();
        t.check(
            "§2.7/5",
            e == Some(HeaderError::Damaged(Damage::AccessPermissions)),
            || format!("{e:?}"),
        );
    }

    // Builder refusals and the empty file.
    {
        let one = |key: FullKey| (key, vec![1]);
        let unsorted = build(Header::new(1), &[one(k(&[&[2]])), one(k(&[&[1]]))]);
        let empty_key = build(Header::new(1), &[one(vec![])]);
        let too_big = build(Header::new(1), &[(k(&[&[1]]), vec![0; 4073])]);
        let f = ok(build(Header::new(1), &[]));
        t.check(
            "W/build-edges",
            unsorted == Err(EncodeError::BadEntry(1))
                && empty_key == Err(EncodeError::BadEntry(0))
                && too_big == Err(EncodeError::DoesNotFit)
                && page_count(&f) == 3
                && Header::open(&f).is_ok()
                && ok(fmstore::tree::scan(&f)).is_empty(),
            || format!("{unsorted:?} {empty_key:?} {too_big:?}"),
        );
    }

    t.report("STO-03b");
}

/// A full key segment: short keys over a small alphabet (shared prefixes),
/// or long ones that make index entries big.
fn segment(rng: &mut Rng, long: bool) -> Key {
    let n = if long {
        200 + rng.below(56)
    } else {
        1 + rng.below(3)
    };
    (0..n).map(|_| [0, 1, 2, 0xFF][rng.below(4)]).collect()
}

fn generate(rng: &mut Rng, n: usize, long: bool) -> Vec<(FullKey, Vec<u8>)> {
    let mut m = BTreeMap::new();
    while m.len() < n {
        let depth = 1 + rng.below(4);
        let key: FullKey = (0..depth).map(|_| segment(rng, long)).collect();
        let len = if long { rng.below(50) } else { rng.below(1500) };
        m.insert(key, rng.bytes(len));
    }
    m.into_iter().collect()
}

/// Build over N generated entries, look each one up, and walk them in
/// order; the index matches its children at every level.
#[test]
fn multi_level_property() {
    for (seed, n, long, min_levels) in [
        (1u64, 50usize, false, 1u16),
        (2, 3000, false, 2),
        (3, 6000, true, 3),
    ] {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ seed);
        let entries = generate(&mut rng, n, long);
        let f = ok(build(Header::new(0x100), &entries));
        let levels = page(&f, 1).kind();
        println!(
            "seed {seed}: {n} entries, {} pages, root level {levels}",
            page_count(&f)
        );
        assert!(levels >= min_levels, "root level {levels}");
        assert!(Header::open(&f).is_ok());
        assert_eq!(check_links(&f), Ok(()));
        for l in 0..levels {
            assert!(chain(&f, l).count() > 0);
        }
        assert_eq!(index_matches(&f), Ok(()));
        assert_eq!(check_layout(&f), Ok(vec![]));
        for (full, value) in &entries {
            let (key, path) = match full.split_last() {
                Some(s) => s,
                None => panic!("empty key"),
            };
            assert_eq!(ok(lookup(&f, path, key)).as_ref(), Some(value), "{full:?}");
            let mut absent = key.clone();
            absent.push(0x7F);
            assert_eq!(ok(lookup(&f, path, &absent)), None);
        }
        assert_eq!(ok(fmstore::tree::scan(&f)), entries);
        // Every page is readable when used, and the header counter equals
        // the highest stamp (STO-01).
        assert!((1..page_count(&f) as u32).all(|p| Page::read(&f, p).is_ok()));
        assert_eq!(
            ok(Header::parse(&f)).counter(),
            u128::from(fmstore::header::max_page_stamp(&f))
        );
    }
}
