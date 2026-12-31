//! STO-03a v1.2 test vectors (§3) and §2.4 table, on synthetic buffers.
//!
//! The vector bytes and the length table are transcribed by
//! `tests/gen_sto03a.py` into `tests/sto03a/tables.rs`; the expected
//! decodings below are written from the "Decoding" column, read with the
//! v1.1 table, which v1.2 now also writes for V04 and V11. Run with
//! `--nocapture` to see the summary.
#![allow(clippy::panic)]

mod common;

mod tables {
    include!("sto03a/tables.rs");
}

use common::{PAGE, Rng, Tally, build};
use fmstore::header::Header;
use fmstore::pages::{DATA_LEN, Writer};
use fmstore::stream::{
    EncodeError, Event, FileError, Instr, Key, SLICE_LEN, SliceHeader, StreamErrorKind, decode,
    decode_index, encode, encode_pages, reassemble, slice_key, slice_value,
};
use fmstore::tree::{Start, encode_entries};

/// A §2.4 cell as the spec writes it.
#[derive(Debug, Clone, Copy)]
pub enum Cell {
    Fixed(usize),
    L1,
    L2,
}

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn push(key: &[u8]) -> Event {
    Event::Push {
        key: key.to_vec(),
        flags: 0,
    }
}

fn val(key: &[u8], value: &[u8]) -> Event {
    flagged(0, key, value)
}

fn flagged(flags: u8, key: &[u8], value: &[u8]) -> Event {
    Event::Value {
        key: key.to_vec(),
        value: value.to_vec(),
        flags,
    }
}

fn events(i: &[Instr]) -> Vec<Event> {
    i.iter().map(|i| i.event.clone()).collect()
}

/// Deterministic filler for the "+ n bytes" parts.
fn filler(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 + 3) as u8).collect()
}

/// V14 is cut at `…`; completed with a 6-byte key and a 3-byte L1 value
/// (3 is not a fixed length, so L1 is the shortest form).
const V14_TAIL: [u8; 10] = [0x00, 0x72, 0x00, 0x8A, 0x00, 0x01, 0x03, 0xAB, 0xCD, 0xEF];

fn vector_bytes(bytes: &[u8], fill: usize, cut: bool) -> Vec<u8> {
    let mut b = bytes.to_vec();
    b.extend(filler(fill));
    if cut {
        b.extend_from_slice(&V14_TAIL);
    }
    b
}

/// Expected events (and, for V01, the final path) per vector.
fn expected(id: &str) -> (Vec<Event>, Option<Vec<Key>>) {
    let f = filler;
    match id {
        "V01" => (
            vec![
                push(&[6]),
                push(&[5]),
                push(&[1]),
                push(&[0x0E]),
                push(b"PNGf"),
            ],
            Some(vec![
                vec![6],
                vec![5],
                vec![1],
                vec![0x0E],
                b"PNGf".to_vec(),
            ]),
        ),
        "V02" => (vec![val(&[3], &f(1000))], None),
        "V03" => (vec![val(&[0xFC, 2], &[0x1B, 0x3E, 0x37, 0x33, 0x34])], None),
        // v1.2: `0D` is the 8-byte form, `07 9F AA DD 80 04 34 81`.
        "V04" => (
            vec![
                val(
                    &[0xFC, 3],
                    &[0x07, 0x9F, 0xAA, 0xDD, 0x80, 0x04, 0x34, 0x81],
                ),
                Event::Pop,
            ],
            None,
        ),
        "V05" => (vec![val(&[0xFC, 1], &f(6))], None),
        "V06" => (
            vec![val(&[0, 0x72, 0, 0x8A, 0, 1], &[0, 2, 1, 2, 0, 0, 0, 0, 1])],
            None,
        ),
        "V07" => (vec![val(b"GLPH", &[1])], None),
        "V08" => (vec![val(b"SVG ", &f(321))], None),
        "V09" => (vec![val(b"SIZE", &[2, 0xE0, 2, 0x64]), Event::Pop], None),
        "V10" => (
            vec![
                val(&[0, 0, 0, 1], &[1, 1]),
                val(&[0, 0, 0, 2], &[1, 2]),
                Event::Pop,
            ],
            None,
        ),
        // v1.2: node marker, then `12`, the 2-byte form under a 3-byte key.
        "V11" => (
            vec![
                push(&[0xD0, 0, 2]),
                push(&[0xFB]),
                Event::Marker,
                val(&[0xD0, 0, 1], &[1, 1]),
                Event::Pop,
            ],
            None,
        ),
        "V12" => (vec![val(&[3], &68u32.to_be_bytes())], None),
        "V13" => (vec![flagged(0xC0, &[4], &67u32.to_be_bytes())], None),
        "V14" => (
            vec![
                push(&[0x0A]),
                Event::Marker,
                val(&V14_TAIL[..6], &V14_TAIL[7..]),
            ],
            None,
        ),
        "V15" => (
            vec![
                push(&[0x80, 0x01, 0x80]),
                Event::Marker,
                val(&[0], &[0, 0, 0, 6]),
                Event::Pop,
            ],
            None,
        ),
        "V16" => (
            vec![Event::Sentinel {
                mode: 1,
                page: 2,
                flags: 0,
            }],
            None,
        ),
        _ => (vec![], None),
    }
}

#[test]
fn sto03a_vectors() {
    let mut t = Tally::default();
    for &(id, bytes, fill, cut, page1, text) in tables::VECTORS {
        let b = vector_bytes(bytes, fill, cut);
        let (want, path) = expected(id);
        let dec = if page1 { decode_index } else { decode };
        let got = match dec(&b) {
            Ok(i) => i,
            Err(e) => {
                t.check(id, false, || format!("{text}: {e}"));
                continue;
            }
        };
        let path_ok = path.is_none_or(|p| got.last().is_some_and(|i| i.path == p));
        t.check(
            id,
            !want.is_empty() && events(&got) == want && path_ok,
            || format!("{text}: got {:?}", events(&got)),
        );
        // v1.1: the writer's shortest form gives back every vector exactly.
        let re = ok(encode(&want));
        t.check(&format!("{id} re-encode"), re == b, || {
            format!("{re:02X?} vs {b:02X?}")
        });
    }
    // V09: `1B` is a length-prefixed key with a 4-byte value (§2.4 v1.1),
    // and `DB 04 'GLPH' 00000003` points to page 3.
    let v = ok(decode(&[0xDB, 4, b'G', b'L', b'P', b'H', 0, 0, 0, 3]));
    t.check(
        "§2.4/1B",
        events(&v) == [flagged(0xC0, b"GLPH", &[0, 0, 0, 3])],
        || format!("{v:?}"),
    );
    // V16: the sentinel is an index-page form; in a leaf the same bytes
    // read as an empty key with 4 bytes, leaving `02`, a cut value.
    let leaf = decode(&[0x1B, 0, 1, 0, 0, 0, 2]).err();
    let six = decode(&[0x1B, 0, 1, 0, 0, 0]).map(|d| events(&d));
    t.check(
        "V16 leaf reading",
        leaf.is_some_and(|e| e.offset == 6 && e.kind == StreamErrorKind::Truncated)
            && six == Ok(vec![val(&[], &[1, 0, 0, 0])]),
        || format!("{leaf:?} {six:?}"),
    );
    // V16 then the rest of page 1: the stream continues after 7 bytes.
    let d = ok(decode_index(&[0x1B, 0, 1, 0, 0, 0, 2, 0x20, 0x01]));
    t.check(
        "V16 stream after sentinel",
        d.len() == 2 && d[1].offset == 7,
        || format!("{d:?}"),
    );
    // V11's path reconstruction: the value sits inside [D00002, FB].
    let v11 = ok(decode(&vector_bytes(tables::VECTORS[10].1, 0, false)));
    t.check(
        "V11 path",
        v11[3].path == vec![vec![0xD0, 0, 2], vec![0xFB]] && v11[4].path == vec![vec![0xD0, 0, 2]],
        || format!("{v11:?}"),
    );
    // V13's flags: an implicit pop in page 1 (STO-03b §2.3).
    let d = ok(decode_index(&[0x20, 9, 0xC3, 4, 0, 0, 0, 0x43, 0x01, 7, 1]));
    t.check(
        "V13 implicit pop",
        d[1].path == vec![vec![9]] && d[2].path.is_empty(),
        || format!("{d:?}"),
    );
    // v1.2: `80` declares a node at the current path without changing it
    // (STO-03c §2.1): V11 declares (D00002, FB), and `… 20 08 80 40 …`
    // declares (04, 05, 01, 08), which holds nothing.
    let node = |i: &Instr| matches!(i.event, Event::Marker).then(|| i.path.clone());
    let v11_node: Vec<_> = v11.iter().filter_map(node).collect();
    let d = ok(decode(&[0x20, 4, 0x20, 5, 0x20, 1, 0x20, 8, 0x80, 0x40]));
    let empty: Vec<_> = d.iter().filter_map(node).collect();
    t.check(
        "v1.2/80 node",
        v11_node == [vec![vec![0xD0, 0, 2], vec![0xFB]]]
            && empty == [vec![vec![4], vec![5], vec![1], vec![8]]]
            && d.last().is_some_and(|i| i.path.len() == 3),
        || format!("{v11_node:?} {empty:?}"),
    );
    t.report("STO-03a");
}

/// §2.4: every value base of every key form, with every flag combination
/// that is not `40` or `80` alone, reads exactly the tabled length.
#[test]
fn length_table() {
    assert_eq!(tables::LENGTHS.len(), 8);
    for form in 0..4u8 {
        let key: &[u8] = match form {
            0 => &[0xA1],
            1 => &[0xA1, 0xA2],
            2 => &[0xA1, 0xA2, 0xA3],
            _ => &[0x04, 0xA1, 0xA2, 0xA3, 0xA4],
        };
        for &(low, cell) in tables::LENGTHS {
            let base = (form << 3) | low;
            let (n, prefix): (usize, Vec<u8>) = match cell {
                Cell::Fixed(n) => (n, vec![]),
                Cell::L1 => (200, vec![200]),
                Cell::L2 => (300, 300u16.to_be_bytes().to_vec()),
            };
            for flags in [0x00u8, 0x40, 0x80, 0xC0] {
                let op = base | flags;
                if op == 0x40 || op == 0x80 {
                    continue;
                }
                let mut b = vec![op];
                b.extend_from_slice(key);
                b.extend_from_slice(&prefix);
                b.extend(filler(n));
                b.push(0x40);
                for d in [ok(decode(&b)), ok(decode_index(&b))] {
                    assert_eq!(d.len(), 2, "op {op:02X}");
                    let Event::Value {
                        value, flags: f, ..
                    } = &d[0].event
                    else {
                        panic!("op {op:02X}: {:?}", d[0]);
                    };
                    assert_eq!((value.len(), *f), (n, flags), "op {op:02X}");
                    assert_eq!(d[1].event, Event::Pop);
                }
                // Re-encoding is byte-identical where the cell is the
                // shortest form for that length (all but L1 of ≤ 8 bytes,
                // which these lengths never are), and flags are allowed.
                if base != 0 || flags == 0 {
                    assert_eq!(
                        ok(encode(&[ok(decode(&b))[0].event.clone()]))[..],
                        b[..b.len() - 1]
                    );
                }
            }
        }
    }
    // Push forms and their flags: path grows.
    for op in [0x20u8, 0x28, 0x30, 0x38, 0x60, 0xA8, 0xF0] {
        let mut b = vec![op];
        b.extend_from_slice(match (op >> 3) & 3 {
            0 => &[1][..],
            1 => &[1, 2],
            2 => &[1, 2, 3],
            _ => &[0],
        });
        let d = ok(decode(&b));
        assert!(d[0].path.len() == 1, "op {op:02X}");
    }
}

#[test]
fn errors_and_edges() {
    let err = |b: &[u8]| decode(b).err().map(|e| (e.offset, e.kind));
    // A length that crosses the end, with the instruction's offset.
    assert_eq!(
        err(&[0x20, 1, 0x07, 3, 0x03, 0xE8, 0]),
        Some((2, StreamErrorKind::Truncated))
    );
    assert_eq!(
        err(&[0x80, 0x38, 5, 1]),
        Some((1, StreamErrorKind::Truncated))
    );
    assert_eq!(err(&[0x06, 1]), Some((0, StreamErrorKind::Truncated)));
    assert_eq!(err(&[0x28, 1]), Some((0, StreamErrorKind::Truncated)));
    // An unknown base: a push with low bits set.
    assert_eq!(
        err(&[0x40, 0x21, 1]),
        Some((1, StreamErrorKind::UnknownOp(0x21)))
    );
    // A truncated sentinel, and offsets after a sentinel.
    let e = decode_index(&[0x1B, 0, 1, 0, 0])
        .err()
        .map(|e| (e.offset, e.kind));
    assert_eq!(e, Some((0, StreamErrorKind::Truncated)));
    let e = decode_index(&[0x1B, 0, 1, 0, 0, 0, 2, 0x20, 1, 0x29])
        .err()
        .map(|e| (e.offset, e.kind));
    assert_eq!(e, Some((9, StreamErrorKind::UnknownOp(0x29))));
    // Pop below the path: no error, the path stays empty (§2.5).
    let d = ok(decode(&[0x40, 0x40, 0x20, 7, 0x40, 0x40, 0x01, 9, 1]));
    assert!(d.last().is_some_and(|i| i.path.is_empty()));
    assert_eq!(ok(decode(&[])), vec![]);
    // Never panics on arbitrary bytes.
    let mut rng = Rng(0x5EED);
    for _ in 0..20_000 {
        let n = rng.below(64);
        let b: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
        if let Ok(d) = decode(&b) {
            // The reader accepts flags on base 00, the writer refuses them.
            match encode(&events(&d)) {
                Ok(e) => assert_eq!(e.is_empty(), d.is_empty()),
                Err(e) => assert!(matches!(e, EncodeError::BadFlags(_)), "{e:?}"),
            }
        }
        let _ = decode_index(&b);
    }
}

/// Short keys only when `big`, so deep restated paths still fit a page.
fn key(rng: &mut Rng, big: bool) -> Vec<u8> {
    let n = [0, 1, 1, 2, 2, 3, 3, 4, 6, 255][rng.below(if big { 9 } else { 10 })];
    rng.bytes(n)
}

fn flags(rng: &mut Rng) -> u8 {
    [0x00, 0x40, 0x80, 0xC0][rng.below(4)]
}

fn event(rng: &mut Rng, big: bool) -> Event {
    match rng.below(10) {
        0..=2 => Event::Push {
            key: key(rng, big),
            flags: flags(rng),
        },
        3 | 4 => Event::Pop,
        5 => Event::Marker,
        _ => {
            let n = match rng.below(4) {
                0 => [0, 1, 2, 3, 4, 5, 6, 8, 16][rng.below(9)],
                1 => rng.below(256),
                2 => rng.below(if big { 2000 } else { 300 }),
                _ => [255, 256, SLICE_LEN, 65_535][rng.below(4)],
            };
            let key = key(rng, big);
            let value = rng.bytes(if big { n.min(2000) } else { n });
            // Never flags on base 00 (STO-03b §2.7 answer 2).
            let flags = if key.len() == 1 && value.is_empty() {
                0
            } else {
                flags(rng)
            };
            Event::Value { key, value, flags }
        }
    }
}

/// (path, key, value, flags) of every value, in order.
type Triple = (Vec<Key>, Key, Vec<u8>, u8);

fn triples(i: &[Instr]) -> Vec<Triple> {
    i.iter()
        .filter_map(|i| match &i.event {
            Event::Value { key, value, flags } => {
                Some((i.path.clone(), key.clone(), value.clone(), *flags))
            }
            _ => None,
        })
        .collect()
}

/// decode(encode(events)) == events, and the shortest form makes
/// encode(decode(bytes)) == bytes.
#[test]
fn round_trip_property() {
    let mut rng = Rng(0x0123_4567_89AB_CDEF);
    for _ in 0..500 {
        let n = rng.below(40);
        let ev: Vec<Event> = (0..n).map(|_| event(&mut rng, false)).collect();
        let bytes = ok(encode(&ev));
        let d = ok(decode(&bytes));
        assert_eq!(events(&d), ev);
        assert_eq!(ok(encode(&events(&d))), bytes);
    }
    // Refused events.
    let big = val(&[1], &vec![0; 65_536]);
    assert_eq!(encode(&[big]), Err(EncodeError::ValueTooLong(65_536)));
    assert_eq!(
        encode(&[val(&[0; 256], &[])]),
        Err(EncodeError::KeyTooLong(256))
    );
    assert_eq!(
        encode(&[flagged(0x41, &[1], &[])]),
        Err(EncodeError::BadFlags(0x41))
    );
    // No flags on base 00 (STO-03b §2.7 answer 2).
    for f in [0x40, 0x80, 0xC0] {
        assert_eq!(
            encode(&[flagged(f, &[1], &[])]),
            Err(EncodeError::BadFlags(f))
        );
    }
    // Shortest form (STO-03b §2.7 answer 1): fixed, then L1, then L2.
    for (len, op) in [
        (0usize, 0x00u8),
        (1, 0x01),
        (2, 0x02),
        (3, 0x06),
        (4, 0x03),
        (5, 0x06),
        (6, 0x04),
        (7, 0x06),
        (8, 0x05),
        (9, 0x06),
        (255, 0x06),
        (256, 0x07),
    ] {
        assert_eq!(ok(encode(&[val(&[1], &vec![0; len])]))[0], op, "{len}");
    }
}

/// The path after a page, replayed from §2.2 and STO-03b §2.3.
fn path_after(d: &[Instr]) -> Vec<Key> {
    let mut path: Vec<(Key, u8)> = Vec::new();
    for i in d {
        match &i.event {
            Event::Push { key, flags } => path.push((key.clone(), *flags)),
            Event::Pop => {
                path.pop();
            }
            Event::Value { flags, .. } | Event::Sentinel { flags, .. } if *flags != 0 => {
                while let Some((_, f)) = path.pop() {
                    if f == 0 {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    path.into_iter().map(|(k, _)| k).collect()
}

/// Pages restate their path; the values seen are those of one stream.
#[test]
fn pages_property() {
    let mut rng = Rng(42);
    for _ in 0..100 {
        let n = rng.below(400);
        let ev: Vec<Event> = (0..n).map(|_| event(&mut rng, true)).collect();
        let pages = ok(encode_pages(&ev, DATA_LEN));
        let mut all = Vec::new();
        let mut path_before: Vec<Key> = Vec::new();
        for (i, p) in pages.iter().enumerate() {
            assert!(p.len() <= DATA_LEN);
            let d = ok(decode(p));
            // The page opens with pushes that rebuild the path in effect.
            let restated: Vec<Key> = d
                .iter()
                .take(path_before.len())
                .filter_map(|i| match &i.event {
                    Event::Push { key, .. } => Some(key.clone()),
                    _ => None,
                })
                .collect();
            if i > 0 {
                assert_eq!(restated, path_before);
            }
            path_before = path_after(&d);
            all.extend(triples(&d));
        }
        assert_eq!(all, triples(&ok(decode(&ok(encode(&ev))))));
    }
    // An instruction that cannot fit any page.
    let e = [val(&[1], &[0; 5000])];
    assert_eq!(encode_pages(&e, DATA_LEN), Err(EncodeError::DoesNotFit));
}

/// A file whose leaves are filled with `encode_pages`, the first stream
/// page in page 2 (lowest keys, STO-03b §2.2) and the others along the
/// previous links; page 1 names them all.
fn file_with(ev: &[Event]) -> (Vec<u8>, usize) {
    let pages = ok(encode_pages(ev, DATA_LEN));
    let n = pages.len() as u32 + 2;
    let order: Vec<u32> = (2..n).rev().collect();
    let mut f = build(n, &order, 0x100, None);
    let mut w = match Writer::begin(&mut f) {
        Ok(w) => w,
        Err(e) => panic!("{e:?}"),
    };
    let mut index = vec![(Start::LOWEST, 2)];
    for (p, data) in order.iter().rev().zip(&pages).skip(1) {
        let mut items = ok(decode(data)).into_iter();
        let first = items.find_map(|i| match i.event {
            Event::Value { key, .. } => Some([i.path, vec![key]].concat()),
            _ => None,
        });
        index.push((Start::Key(first.unwrap_or_default()), *p));
    }
    ok(w.write_page(1, &ok(encode_entries(&index))));
    for (p, data) in order.iter().rev().zip(&pages) {
        ok(w.write_page(*p, data));
    }
    let _: Header = w.finish();
    assert_eq!(f.len(), n as usize * PAGE);
    (f, pages.len())
}

#[test]
fn reassembly() {
    // A 5 500-byte image sliced as STO-03b §2.7 answer 4 says, then other
    // values in the same and in another path.
    let image = filler(5500);
    let png: Vec<Key> = vec![vec![6], vec![5], vec![1], vec![0x0E], b"PNGf".to_vec()];
    let mut ev: Vec<Event> = png.iter().map(|k| push(k)).collect();
    ev.extend(ok(slice_value(&image, SliceHeader::Text { chars: 5500 })));
    ev.push(val(&[0x10], &[9]));
    ev.push(Event::Pop);
    ev.push(val(&[3], &filler(SLICE_LEN)));
    ev.push(val(&[2], &[7]));
    let (f, n) = file_with(&ev);
    assert!(n >= 2, "the image must span pages");
    let view = ok(reassemble(&f));
    let at = |path: &[Key], key: u8| {
        let mut k = path.to_vec();
        k.push(vec![key]);
        view.get(&k).cloned()
    };
    assert_eq!(at(&png, 0), Some(image));
    assert_eq!(at(&png, 1), None, "slices are joined under key 00");
    assert_eq!(at(&png, 0x10), Some(vec![9]));
    assert_eq!(at(&png[..4], 3), Some(filler(SLICE_LEN)));
    assert_eq!(at(&png[..4], 2), Some(vec![7]));
    assert_eq!(view.len(), 4);

    // A header whose slices do not add up is kept as stored.
    let mut ev = ok(slice_value(
        &filler(2500),
        SliceHeader::Text { chars: 2500 },
    ));
    ev.pop();
    let (f, _) = file_with(&ev);
    let view = ok(reassemble(&f));
    assert_eq!(view.len(), 3);
    assert_eq!(view.get(&vec![vec![0]]).map(Vec::len), Some(12));

    // Slices are L2 instructions `07 kk 03 E8` after the L1 header.
    let s = ok(encode(&ok(slice_value(
        &filler(1500),
        SliceHeader::Text { chars: 1500 },
    ))));
    assert_eq!(&s[..3], &[0x06, 0x00, 0x0C]);
    assert_eq!(&s[15..19], &[0x07, 0x01, 0x03, 0xE8]);
    assert_eq!(slice_key(127), Ok(vec![0x7F]));
    assert_eq!(slice_key(128), Ok(vec![0x80, 0x00]));
    // STO-04 §2.5: slice numbers are key numbers.
    assert_eq!(slice_key(16_511), Ok(vec![0xBF, 0xFF]));
    assert_eq!(slice_key(16_512), Ok(vec![0xC0, 0, 0]));
    assert_eq!(slice_key(16_512 + 0x40_0000), Err(EncodeError::KeyOverflow));

    // A 17 MB value joins again, also with the two-byte keys (`C000`…)
    // BaseCraft 0.1.2 wrote from slice 16 512 on.
    let big = filler(17_000_000);
    let events = ok(slice_value(&big, SliceHeader::Length));
    for old in [false, true] {
        let mut view = std::collections::BTreeMap::new();
        for (n, e) in events.iter().enumerate() {
            let Event::Value { key, value, .. } = e else {
                panic!("a value")
            };
            let key = match old && n >= 16_512 {
                true => (0x8000 + (n - 128) as u16).to_be_bytes().to_vec(),
                false => key.clone(),
            };
            view.insert(vec![key], value.clone());
        }
        fmstore::stream::join_slices(&mut view);
        assert_eq!(view.len(), 1, "old keys: {old}");
        assert!(view[&vec![vec![0]]] == big, "old keys: {old}");
    }

    // A damaged stream is reported with its page.
    let (mut f, _) = file_with(&[push(&[1]), val(&[1], &[1])]);
    let data = 2 * PAGE + 0x14;
    f[data] = 0x21;
    let e = reassemble(&f).err();
    assert!(
        matches!(e, Some(FileError::Stream { page: 2, error }) if error.offset == 0),
        "{e:?}"
    );
}
