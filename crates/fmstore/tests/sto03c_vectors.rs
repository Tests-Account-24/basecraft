//! STO-03c v1.0 vectors and observations (§2, §3), on synthetic buffers,
//! and the in-place update property test.
//!
//! STO-03c has almost no byte strings: each §3 row is a file that the
//! analyst rebuilt or changed in FileMaker Pro. Each row is reproduced
//! here on files from the crate's builder, altered by hand for the rows
//! that break a rule, and changed with [`put`] / [`delete`] for the rows of
//! §3.1. Run with `--nocapture` to see the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{PAGE, Rng, Tally};
use fmstore::header::{Damage, Header, HeaderError, max_page_stamp};
use fmstore::pages::{Page, check_links, page_count};
use fmstore::stream::{
    EncodeError, Event, FileError, Key, SLICE_LEN, SliceHeader, decode, decode_index, encode,
    reassemble, slice_value,
};
use fmstore::tree::{
    IndexEntry, Item, ItemKey, Start, build_items, encode_entries, encode_index_page,
    index_entries, leaf_items, lookup, lowest_leaf, scan_items,
};
use fmstore::update::{
    Layout, Outcome, UpdateError, Violation, Written, check_layout, delete, put,
};

const ACCESS: Outcome = Outcome::Refused(Damage::AccessPermissions);
const FULL: Layout = Layout {
    leaf: 4076,
    index: 4076,
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn lay(leaf: usize, index: usize) -> Layout {
    Layout { leaf, index }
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

fn segs(s: &[&[u8]]) -> Vec<Key> {
    s.iter().map(|k| k.to_vec()).collect()
}

fn v(s: &[&[u8]]) -> ItemKey {
    ItemKey::value(segs(s))
}

fn m(s: &[&[u8]]) -> ItemKey {
    ItemKey::marker(segs(s))
}

type Items = BTreeMap<ItemKey, Vec<u8>>;

fn file(items: &Items, layout: Layout) -> Vec<u8> {
    let list: Vec<Item> = items.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    ok(build_items(Header::new(0x1000), &list, layout))
}

/// A small database-like item set: two table nodes, then `records`
/// records under (05, 01, rr): a marker and three fields of `len` … `len`
/// + 49 bytes.
fn sample(records: u16, len: usize) -> Items {
    let mut it = Items::new();
    it.insert(m(&[&[3]]), vec![]);
    for t in 1..=2u8 {
        it.insert(m(&[&[3], &[t]]), vec![]);
        it.insert(v(&[&[3], &[t], &[1]]), b"table".to_vec());
    }
    for r in 0..records {
        let rk = r.to_be_bytes();
        it.insert(m(&[&[5], &[1], &rk]), vec![]);
        for f in 1..=3u8 {
            let n = len + (usize::from(r) * 37 + usize::from(f) * 11) % 50;
            let val = (0..n).map(|i| (i as u8) ^ f ^ (r as u8)).collect();
            it.insert(v(&[&[5], &[1], &rk, &[f]]), val);
        }
    }
    it
}

/// Opens, passes the link check, and breaks no rule.
fn clean(f: &[u8]) -> Result<(), String> {
    Header::open(f).map_err(|e| format!("open: {e:?}"))?;
    check_links(f).map_err(|e| format!("links: {e:?}"))?;
    match check_layout(f) {
        Ok(v) if v.is_empty() => Ok(()),
        r => Err(format!("layout: {r:?}")),
    }
}

fn has(f: &[u8], rule: u8, page: u32, outcome: Outcome) -> bool {
    check_layout(f).is_ok_and(|v| {
        v.contains(&Violation {
            rule,
            page,
            outcome,
        })
    })
}

/// The pages of each index level, from page 1 down, and the leaves, in key
/// order.
fn levels(f: &[u8]) -> Vec<Vec<u32>> {
    let mut out = vec![vec![1u32]];
    while page(f, out[out.len() - 1][0]).kind() > 0 {
        let next = out[out.len() - 1]
            .iter()
            .flat_map(|&p| ok(index_entries(&page(f, p))).into_iter().map(|e| e.child))
            .collect();
        out.push(next);
    }
    out
}

fn leaves(f: &[u8]) -> Vec<u32> {
    levels(f).pop().unwrap_or_default()
}

fn counter(f: &[u8]) -> u32 {
    ok(Header::parse(f)).counter() as u32
}

/// §2.4 on one change: the written pages are exactly the changed ones,
/// with distinct stamps above the old counter, the highest equal to the
/// new counter (one step per page, 🔸 FileMaker's step is larger); other
/// pages keep their bytes; no free page (every page 2 … N−1 is named once
/// by the index) and page 1's 0x08 is N − 1.
fn written_ok(before: &[u8], after: &[u8], w: &Written) -> Result<(), String> {
    if w.pages.is_empty() {
        return (before == after)
            .then_some(())
            .ok_or_else(|| "changed without written pages".into());
    }
    let (c0, c1) = (counter(before), counter(after));
    let (n0, n1) = (page_count(before) as u32, page_count(after) as u32);
    let stamps: Vec<u32> = w.pages.iter().map(|&p| page(after, p).stamp()).collect();
    let distinct: BTreeSet<u32> = stamps.iter().copied().collect();
    if distinct.len() != stamps.len()
        || stamps.iter().any(|&s| s <= c0 || s > c1)
        || stamps.iter().max() != Some(&c1)
        || c1 != c0 + stamps.len() as u32
        || max_page_stamp(after) != c1
    {
        return Err(format!("stamps {stamps:?}, counter {c0} → {c1}"));
    }
    for p in 1..n1 {
        let o = p as usize * PAGE;
        let changed = p >= n0 || before[o..o + PAGE] != after[o..o + PAGE];
        if changed != w.pages.contains(&p) {
            return Err(format!(
                "page {p}: changed {changed}, written {:?}",
                w.pages
            ));
        }
    }
    if page(after, 1).last_page() != n1 - 1 {
        return Err("page 1's 0x08".into());
    }
    let mut named: Vec<u32> = levels(after).concat();
    named.sort_unstable();
    if named != (1..n1).collect::<Vec<_>>() {
        return Err(format!("pages named by the index: {named:?}"));
    }
    Ok(())
}

/// [`put`] (`Some`) or [`delete`] (`None`), checked with [`written_ok`].
fn step(f: &mut Vec<u8>, key: &ItemKey, value: Option<Vec<u8>>, layout: Layout) -> Written {
    let before = f.clone();
    let w = match value {
        Some(v) => ok(put(f, key.clone(), v, layout)),
        None => ok(delete(f, key, layout)),
    };
    if let Err(e) = written_ok(&before, f, &w) {
        panic!("{key:?}: {e}");
    }
    w
}

fn same_items(f: &[u8], items: &Items) -> bool {
    let want: Vec<Item> = items.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    scan_items(f).is_ok_and(|got| got == want)
}

/// Renumbers pages 2 … N−1 at random, fixing links and index entries
/// (§2.3: any page numbering).
fn shuffle(f: &[u8], rng: &mut Rng) -> Vec<u8> {
    let n = page_count(f) as u32;
    let mut perm: Vec<u32> = (2..n).collect();
    for i in (1..perm.len()).rev() {
        perm.swap(i, rng.below(i + 1));
    }
    // The lowest leaf must move away from page 2 (M6).
    let lowest = ok(lowest_leaf(f));
    while perm[lowest as usize - 2] == 2 {
        perm.rotate_left(1);
    }
    let map = |p: u32| if p < 2 { p } else { perm[p as usize - 2] };
    let mut g = f.to_vec();
    for p in 1..n {
        let src = page(f, p);
        let mut bytes = src.bytes().to_vec();
        if p != 1 {
            bytes[4..8].copy_from_slice(&map(src.next()).to_be_bytes());
            bytes[8..12].copy_from_slice(&map(src.previous()).to_be_bytes());
        }
        let to = map(p) as usize * PAGE;
        g[to..to + PAGE].copy_from_slice(&bytes);
        if src.kind() > 0 {
            let es: Vec<IndexEntry> = ok(index_entries(&src))
                .into_iter()
                .map(|mut e| {
                    e.child = map(e.child);
                    e
                })
                .collect();
            set_data(&mut g, map(p), &ok(encode_index_page(&es)));
        }
    }
    g
}

/// The parent page and entry position of `child`.
fn parent_of(f: &[u8], child: u32) -> (u32, usize) {
    for p in levels(f).concat() {
        if page(f, p).kind() == 0 {
            continue;
        }
        if let Some(i) = ok(index_entries(&page(f, p)))
            .iter()
            .position(|e| e.child == child)
        {
            return (p, i);
        }
    }
    panic!("no parent for {child}")
}

/// Rewrites entry `i` of index page `p` with `start`.
fn set_entry(f: &mut [u8], p: u32, i: usize, start: Start) {
    let mut es: Vec<(Start, u32)> = ok(index_entries(&page(f, p)))
        .into_iter()
        .map(|e| (e.start, e.child))
        .collect();
    es[i].0 = start;
    let d = ok(encode_entries(&es));
    set_data(f, p, &d);
}

fn pushes(path: &[Key]) -> Vec<Event> {
    path.iter()
        .map(|k| Event::Push {
            key: k.clone(),
            flags: 0,
        })
        .collect()
}

/// An index page written with `40` pops instead of flags (T1, W1–W6):
/// after each entry, pop to the common prefix with the next one.
fn pops_index(es: &[(Start, u32)]) -> Vec<u8> {
    let mut ev = Vec::new();
    let mut path: Vec<Key> = Vec::new();
    for (start, child) in es {
        let (p, e) = match start {
            Start::Key(k) => (
                k[..k.len() - 1].to_vec(),
                Event::Value {
                    key: k[k.len() - 1].clone(),
                    value: child.to_be_bytes().to_vec(),
                    flags: 0,
                },
            ),
            Start::Sentinel { path, mode } => (
                path.clone(),
                Event::Sentinel {
                    mode: *mode,
                    page: *child,
                    flags: 0,
                },
            ),
        };
        let c = path.iter().zip(&p).take_while(|(a, b)| a == b).count();
        ev.extend(std::iter::repeat_n(Event::Pop, path.len() - c));
        ev.extend(pushes(&p[c..]));
        ev.push(e);
        path = p;
    }
    ok(encode(&ev))
}

/// 100 nodes with no value under (06, i), to get leaves of markers only.
fn with_nodes(mut it: Items) -> Items {
    for i in 0..100u8 {
        it.insert(m(&[&[6], &[i]]), vec![]);
        it.insert(m(&[&[6], &[i], &[1]]), vec![]);
    }
    it
}

/// A record of `len` bytes, sliced, with a new field and its node (the
/// "5 000-character record and a new field" of §2.3 and X7).
fn add_record(f: &mut Vec<u8>, items: &mut Items, len: usize, layout: Layout) -> Vec<Key> {
    let path = segs(&[&[5], &[1], &[0xFF, 0x00], &[1]]);
    let mut new = vec![(m(&[&[5], &[1], &[0xFF, 0x00]]), vec![])];
    for e in ok(slice_value(
        &vec![0x41; len],
        SliceHeader::Text { chars: len as u32 },
    )) {
        if let Event::Value { key, value, .. } = e {
            let mut full = path.clone();
            full.push(key);
            new.push((ItemKey::value(full), value));
        }
    }
    new.push((v(&[&[3], &[1], &[2]]), b"field".to_vec()));
    for (k, val) in new {
        step(f, &k, Some(val.clone()), layout);
        items.insert(k, val);
    }
    path
}

#[test]
fn sto03c_vectors() {
    let mut t = Tally::default();
    let mut rng = Rng(0x03C0_FFEE);

    // §2.1: `… 20 08 80 40 …` declares the node (04, 05, 01, 08), which
    // holds nothing; a marker at P sorts before every entry and sub-node
    // of P (and, chosen, before a value whose full key is P).
    {
        let mut it = Items::new();
        it.insert(v(&[&[4], &[5], &[1], &[7]]), vec![]);
        it.insert(m(&[&[4], &[5], &[1], &[8]]), vec![]);
        it.insert(v(&[&[4], &[5], &[1], &[9]]), vec![]);
        let f = file(&it, FULL);
        let data = page(&f, 2).data().to_vec();
        let items = ok(leaf_items(&page(&f, 2)));
        let order = m(&[&[4]]) < v(&[&[4], &[0]])
            && m(&[&[4], &[0]]) < v(&[&[4], &[0]])
            && m(&[&[4], &[0]]) < v(&[&[4], &[0], &[0]])
            && v(&[&[3], &[0xFF]]) < m(&[&[4]]);
        t.check(
            "§2.1",
            data == [
                0x20, 4, 0x20, 5, 0x20, 1, 0x00, 7, 0x20, 8, 0x80, 0x40, 0x00, 9, 0x40, 0x40, 0x40,
                0x40,
            ] && items[1].0 == m(&[&[4], &[5], &[1], &[8]])
                && order
                && same_items(&f, &it)
                && clean(&f).is_ok(),
            || format!("{data:02X?}"),
        );
    }

    // Rule 1: the separator is the first item; a page that starts with a
    // marker at P has the sentinel `1B 00 01` on P.
    let base = sample(60, 30);
    let small = file(&base, lay(300, 4076));
    {
        let mut by_value = 0;
        let mut by_node = None;
        let ls = leaves(&small);
        for &leaf in &ls[1..] {
            let first = ok(leaf_items(&page(&small, leaf)))[0].0.clone();
            let (p, i) = parent_of(&small, leaf);
            let start = ok(index_entries(&page(&small, p)))[i].start.clone();
            match &start {
                Start::Key(k) if *k == first.full => by_value += 1,
                Start::Sentinel { path, mode: 1 } if *path == first.full => {
                    by_node = Some((leaf, p, i));
                }
                _ => by_value = -1000,
            }
        }
        t.check(
            "rule 1",
            by_value > 0 && by_node.is_some() && clean(&small).is_ok(),
            || format!("{by_value} {by_node:?}"),
        );
        // V5: an exact key in front of a page that begins with a node.
        if let Some((leaf, p, i)) = by_node {
            let mut g = small.clone();
            let next = ok(leaf_items(&page(&g, leaf)))
                .into_iter()
                .find(|i| i.0.kind == fmstore::tree::ItemKind::Value);
            let key = next.map(|i| i.0.full).unwrap_or_default();
            set_entry(&mut g, p, i, Start::Key(key));
            t.check(
                "V5",
                Header::open(&g).is_ok() && has(&g, 1, leaf, Outcome::NoLayout),
                || format!("{:?}", check_layout(&g)),
            );
        }
    }

    // Rule 2: the lower leaf pops at its end down to a prefix of the path
    // the higher leaf restates, which is its first item's path.
    {
        let ls = leaves(&small);
        let ends_popped = |p: u32| {
            let d = ok(decode(page(&small, p).data()));
            d.last().is_some_and(|i| i.event == Event::Pop)
        };
        let pair = ls.windows(2).find(|w| ends_popped(w[0]));
        if let Some(&[lo, hi]) = pair {
            // M1, first attempt: the pops removed, so the restated path no
            // longer extends the lower page's end.
            let mut g = small.clone();
            let instrs = ok(decode(page(&g, lo).data()));
            let kept = instrs.iter().rposition(|i| i.event != Event::Pop);
            let cut = kept.map_or(0, |k| instrs[k + 1].offset);
            let d = page(&g, lo).data()[..cut].to_vec();
            set_data(&mut g, lo, &d);
            t.check("M1 (first attempt)", has(&g, 2, hi, ACCESS), || {
                format!("{:?}", check_layout(&g))
            });
        } else {
            t.check("M1 (first attempt)", false, || "no pair".into());
        }
        // N3: a page restates an older, longer path and pops before its
        // first item (a marker, with a correct sentinel separator).
        let at = ls.windows(2).find(|w| {
            ok(leaf_items(&page(&small, w[1])))[0].0.kind == fmstore::tree::ItemKind::Marker
        });
        if let Some(&[lo, hi]) = at {
            let mut g = small.clone();
            let end = fmstore::stream::end_path(&ok(decode(page(&g, lo).data())));
            let instrs = ok(decode(page(&g, hi).data()));
            let restated = fmstore::stream::restated_path(&instrs);
            let mut ev = pushes(&end);
            ev.push(Event::Push {
                key: vec![0xEE],
                flags: 0,
            });
            ev.push(Event::Pop);
            ev.extend(pushes(&restated[end.len()..]));
            let mut d = ok(encode(&ev));
            d.extend_from_slice(&page(&g, hi).data()[instrs[restated.len()].offset..]);
            set_data(&mut g, hi, &d);
            t.check(
                "N3",
                restated.starts_with(&end)
                    && Header::open(&g).is_ok()
                    && has(&g, 2, hi, Outcome::Unknown)
                    && !has(&g, 2, hi, ACCESS)
                    && same_items(&g, &base),
                || format!("{:?}", check_layout(&g)),
            );
        } else {
            t.check("N3", false, || "no marker page".into());
        }
        t.skip(
            "N4: same cutting as N3 but refused by FileMaker; not distinguishable \
             from N3, reported as rule 2 Outcome::Unknown",
        );
    }

    // Rule 3, on two-level files.
    let two = file(&with_nodes(base.clone()), lay(150, 150));
    {
        let lv = levels(&two);
        let starts: Vec<Start> = lv[1]
            .iter()
            .map(|&p| ok(index_entries(&page(&two, p)))[0].start.clone())
            .collect();
        t.check(
            "rule 3",
            lv.len() == 3
                && starts[0] == Start::LOWEST
                && starts[1..].iter().all(|s| *s != Start::LOWEST)
                && clean(&two).is_ok(),
            || format!("{} levels", lv.len()),
        );
        // WA4, WA5: every level-1 page starts with the empty sentinel.
        let mut g = two.clone();
        for &p in &lv[1][1..] {
            set_entry(&mut g, p, 0, Start::LOWEST);
        }
        t.check(
            "WA4/WA5",
            Header::open(&g).is_ok()
                && lv[1][1..]
                    .iter()
                    .all(|&p| has(&g, 3, p, Outcome::HangsAfterWrite))
                && check_layout(&g).is_ok_and(|v| v.iter().all(|v| v.outcome != ACCESS)),
            || format!("{:?}", check_layout(&g)),
        );
    }

    // Rule 4: index pages pop only with flags.
    {
        let es: Vec<(Start, u32)> = ok(index_entries(&page(&small, 1)))
            .into_iter()
            .map(|e| (e.start, e.child))
            .collect();
        let mut t1 = small.clone();
        set_data(&mut t1, 1, &pops_index(&es));
        let refused = Some(HeaderError::Damaged(Damage::AccessPermissions));
        let t1_open = Header::open(&t1).err();
        t.check(
            "T1",
            t1_open == refused
                && has(&t1, 4, 1, ACCESS)
                && matches!(
                    index_entries(&page(&t1, 1)),
                    Err(FileError::IndexPop { .. })
                ),
            || format!("{t1_open:?}"),
        );
        // W1–W6: exact first keys and `40` pops.
        let mut w = es.clone();
        let first = ok(leaf_items(&page(&small, w[0].1)))[0].0.start();
        w[0].0 = first;
        let mut w1 = small.clone();
        set_data(&mut w1, 1, &pops_index(&w));
        t.check("W1–W6", Header::open(&w1).err() == refused, || {
            format!("{:?}", Header::open(&w1).err())
        });
        // T4: the same index written with flags.
        let mut t4 = t1.clone();
        set_data(&mut t4, 1, &ok(encode_entries(&es)));
        let flags_only = ok(decode_index(page(&t4, 1).data()))
            .iter()
            .all(|i| !matches!(i.event, Event::Pop | Event::Marker));
        t.check(
            "T4",
            flags_only && t4 == small && clean(&t4).is_ok(),
            || "flags".into(),
        );
    }

    // Rule 5: shortest forms; no sentinel form in a leaf.
    {
        let lf = leaves(&small)[0];
        let mut g = small.clone();
        let mut d = page(&g, lf).data().to_vec();
        d.extend_from_slice(&[0x06, 0xF0, 2, 0xAB, 0xCD]); // 2 bytes as L1
        set_data(&mut g, lf, &d);
        let mut s = small.clone();
        let mut d = page(&s, lf).data().to_vec();
        d.extend_from_slice(&[0x1B, 0, 0, 0, 0, 1]); // empty key, 4 bytes
        set_data(&mut s, lf, &d);
        let sentinel = ItemKey::value(segs(&[&[9], &[]]));
        let refused = build_items(Header::new(1), &[(sentinel.clone(), vec![0; 4])], FULL);
        let mut p = small.clone();
        let put_refused = put(&mut p, sentinel, vec![1, 2, 3, 4], FULL);
        t.check(
            "rule 5",
            has(&g, 5, lf, Outcome::Unknown)
                && has(&s, 5, lf, Outcome::Unknown)
                && refused == Err(EncodeError::SentinelInLeaf)
                && put_refused == Err(UpdateError::Encode(EncodeError::SentinelInLeaf))
                && p == small,
            || format!("{refused:?} {put_refused:?}"),
        );
        // X9: 3 000 bytes are 3 slices of 1 000, no empty slice; X7: 5 000.
        let lens = |n| -> Vec<usize> {
            ok(slice_value(
                &vec![1; n],
                SliceHeader::Text { chars: n as u32 },
            ))
            .iter()
            .skip(1)
            .map(|e| match e {
                Event::Value { value, .. } => value.len(),
                _ => 0,
            })
            .collect()
        };
        t.check(
            "X9",
            lens(3000) == [SLICE_LEN; 3] && lens(5000) == [SLICE_LEN; 5] && lens(2999).len() == 3,
            || format!("{:?}", lens(3000)),
        );
        // §2.4 slice headers: 12 bytes for text, 4 bytes elsewhere (🔸),
        // both joined back.
        let mut it = Items::new();
        for (path, form) in [
            (1u8, SliceHeader::Text { chars: 2500 }),
            (2, SliceHeader::Length),
        ] {
            for e in ok(slice_value(&vec![path; 2500], form)) {
                if let Event::Value { key, value, .. } = e {
                    it.insert(ItemKey::value(vec![vec![path], key]), value);
                }
            }
        }
        let f = file(&it, FULL);
        let view = ok(reassemble(&f));
        let heads = (
            it.get(&v(&[&[1], &[0]])).map(Vec::len),
            it.get(&v(&[&[2], &[0]])).map(Vec::len),
        );
        t.check(
            "§2.4/slices",
            heads == (Some(12), Some(4))
                && view.get(&segs(&[&[1], &[0]])) == Some(&vec![1; 2500])
                && view.get(&segs(&[&[2], &[0]])) == Some(&vec![2; 2500])
                && view.len() == 2,
            || format!("{heads:?}"),
        );
    }

    // §2.3, §3.2: the writer's freedom.
    let nodes = with_nodes(base.clone());
    {
        // M1, M2, M3: full leaves, 600 and 300 bytes.
        for (id, cap) in [("M1", 4076), ("M2", 600), ("M3", 300)] {
            let f = file(&nodes, lay(cap, 4076));
            let biggest = leaves(&f).iter().map(|&p| page(&f, p).data().len()).max();
            t.check(
                id,
                clean(&f).is_ok() && same_items(&f, &nodes) && biggest <= Some(cap),
                || format!("{:?}", clean(&f)),
            );
        }
        // M4: 150 bytes, 2 levels, leaves without values.
        let no_values = leaves(&two)
            .iter()
            .filter(|&&p| {
                ok(leaf_items(&page(&two, p)))
                    .iter()
                    .all(|i| i.0.kind == fmstore::tree::ItemKind::Marker)
            })
            .count();
        t.check(
            "M4",
            no_values >= 3 && page(&two, 1).kind() == 2 && clean(&two).is_ok(),
            || format!("{no_values} leaves without values"),
        );
        // M5, M6, G1, G2: shuffled page numbers; the lowest leaf is not
        // page 2. G1/G2 use the §2.3 example keys of STO-03b (`loc_de`).
        let mut loc = nodes.clone();
        for k in [
            v(&[&[2], &[0x87], &[3]]),
            v(&[&[2], &[0x88], &[2]]),
            v(&[&[3], &[0x11], &[1], &[0xFC, 2]]),
        ] {
            loc.insert(k, vec![7; 40]);
        }
        for (id, items, layout) in [
            ("M5", &nodes, lay(300, 150)),
            ("M6", &nodes, FULL),
            ("G1", &loc, lay(300, 150)),
            ("G2", &loc, FULL),
        ] {
            let f = shuffle(&file(items, layout), &mut rng);
            let lowest = ok(lowest_leaf(&f));
            let found = lookup(&f, &segs(&[&[5], &[1], &[0, 7]]), &[2]);
            t.check(
                id,
                lowest != 2 && clean(&f).is_ok() && same_items(&f, items) && found.is_ok(),
                || format!("lowest {lowest}, {:?}", clean(&f)),
            );
        }
        // Depth: 1 or 2 levels for the same items.
        let one = file(&nodes, lay(300, 4076));
        t.check(
            "depth",
            page(&one, 1).kind() == 1
                && page(&two, 1).kind() == 2
                && same_items(&one, &nodes)
                && same_items(&two, &nodes),
            || "levels".into(),
        );
        // T2: each leaf re-encoded from its events gives the same page.
        let t2 = leaves(&small).iter().all(|&p| {
            let d = page(&small, p).data();
            let ev: Vec<Event> = ok(decode(d)).into_iter().map(|i| i.event).collect();
            ok(encode(&ev)) == d
        });
        t.check("T2", t2, || "re-encoded".into());
        // T3: every stamp set to the header counter.
        let mut t3 = small.clone();
        let c = counter(&t3);
        for p in 1..page_count(&t3) {
            t3[p * PAGE + 16..p * PAGE + 20].copy_from_slice(&c.to_be_bytes());
        }
        t.check("T3", clean(&t3).is_ok(), || "stamps".into());
        // WA1, WA2, WA6, WC1–WC3: a 5 000-character record and a new field
        // written into M1, M3, M6 and the WB files; rule 3 still holds.
        let wb: Vec<(&str, Vec<u8>)> = vec![
            ("WA1", file(&nodes, FULL)),
            ("WA2", file(&nodes, lay(300, 4076))),
            ("WA6", shuffle(&file(&nodes, FULL), &mut rng)),
            ("WB1/WC1", file(&nodes, lay(150, 150))),
            ("WB2/WC2", shuffle(&file(&nodes, lay(300, 150)), &mut rng)),
            ("WB3/WC3", file(&nodes, lay(4076, 150))),
        ];
        for (id, mut f) in wb {
            let opened = clean(&f).is_ok();
            let mut items = nodes.clone();
            let path = add_record(&mut f, &mut items, 5000, FULL);
            let mut head = path.clone();
            head.push(vec![0]);
            let joined = ok(reassemble(&f)).get(&head).map(Vec::len);
            t.check(
                id,
                opened && clean(&f).is_ok() && same_items(&f, &items) && joined == Some(5000),
                || format!("{:?} {joined:?}", clean(&f)),
            );
        }
    }

    // §2.4 and §3.1: what a change writes.
    {
        // E2, X6: a small record created in place, in the middle of the
        // keys. Leaves at 3/4 so that it fits.
        let mut f = file(&base, lay(3000, 4076));
        let n = page_count(&f);
        let mut items = base.clone();
        let mut written = BTreeSet::new();
        let rk = [0, 30, 0x80];
        let mut record = vec![(m(&[&[5], &[1], &rk]), vec![])];
        for f in 1..=3u8 {
            record.push((v(&[&[5], &[1], &rk, &[f]]), vec![f; 20]));
        }
        for (k, val) in &record {
            written.extend(step(&mut f, k, Some(val.clone()), FULL).pages);
            items.insert(k.clone(), val.clone());
        }
        t.check(
            "E2/X6",
            page_count(&f) == n
                && written.len() <= 3
                && clean(&f).is_ok()
                && same_items(&f, &items),
            || format!("{written:?}"),
        );
        // X5: the same record deleted.
        let mut written = BTreeSet::new();
        for (k, _) in &record {
            written.extend(step(&mut f, k, None, FULL).pages);
            items.remove(k);
        }
        t.check(
            "X5",
            page_count(&f) == n
                && written.len() <= 3
                && clean(&f).is_ok()
                && same_items(&f, &items),
            || format!("{written:?}"),
        );
        // E3: a table added (a node and its name).
        let mut written = BTreeSet::new();
        for (k, val) in [
            (m(&[&[3], &[3]]), vec![]),
            (v(&[&[3], &[3], &[1]]), b"table".to_vec()),
        ] {
            written.extend(step(&mut f, &k, Some(val.clone()), FULL).pages);
            items.insert(k, val);
        }
        t.check(
            "E3",
            page_count(&f) == n && written.len() <= 3 && same_items(&f, &items),
            || format!("{written:?}"),
        );
        // X4: a field added to every record: leaves split, the new pages
        // are appended at the end and linked at their key position.
        let n = page_count(&f) as u32;
        let mut appended = BTreeSet::new();
        for r in 0..60u16 {
            let k = v(&[&[5], &[1], &r.to_be_bytes(), &[4]]);
            let w = step(&mut f, &k, Some(vec![4; 150]), FULL);
            appended.extend(w.pages.into_iter().filter(|&p| p >= n));
            items.insert(k, vec![4; 150]);
        }
        let n2 = page_count(&f) as u32;
        t.check(
            "X4",
            n2 > n
                && (n..n2).all(|p| appended.contains(&p))
                && clean(&f).is_ok()
                && same_items(&f, &items),
            || format!("{n} → {n2}, appended {appended:?}"),
        );
        // X2: a record of 200 000 characters, X2b: deleted again.
        let n = page_count(&f);
        let before = items.clone();
        let path = add_record(&mut f, &mut items, 200_000, FULL);
        let n_big = page_count(&f);
        let single = page(&f, 1).kind() == 1;
        let ok_big = clean(&f).is_ok() && same_items(&f, &items);
        let mut moved = 0;
        let doomed: Vec<ItemKey> = items
            .keys()
            .filter(|k| k.full.starts_with(&path))
            .cloned()
            .collect();
        for k in &doomed {
            moved += step(&mut f, k, None, FULL).moved.len();
            items.remove(k);
        }
        t.check(
            "X2",
            n_big >= n + 200_000 / 4076 && single && ok_big,
            || format!("{n} → {n_big}"),
        );
        t.check(
            "X2b",
            page_count(&f) <= n + 2
                && moved > 0
                && clean(&f).is_ok()
                && items.len() == before.len() + 2,
            || format!("{n_big} → {}", page_count(&f)),
        );
    }
    {
        // Y1 (scaled): a large record makes the root grow a level, page 1
        // stays the root, its 0x08 field N − 1.
        let mut f = file(&base, FULL);
        let mut items = base.clone();
        let kind = page(&f, 1).kind();
        add_record(&mut f, &mut items, 100_000, lay(4076, 120));
        let n = page_count(&f) as u32;
        t.check(
            "Y1",
            kind == 1
                && page(&f, 1).kind() == 2
                && page(&f, 1).last_page() == n - 1
                && clean(&f).is_ok()
                && same_items(&f, &items),
            || format!("root kind {}", page(&f, 1).kind()),
        );
    }
    {
        // X3: a table deleted; the last pages move into the freed slots, in
        // ascending order, and the file is truncated.
        let mut it = base.clone();
        for r in 0..40u16 {
            for t in [2u8, 3] {
                it.insert(v(&[&[5], &[t], &r.to_be_bytes()]), vec![t; 60]);
            }
        }
        let mut f = file(&it, lay(300, 4076));
        let n = page_count(&f);
        let doomed: Vec<ItemKey> = it
            .keys()
            .filter(|k| k.full.starts_with(&[vec![5], vec![2]]))
            .cloned()
            .collect();
        let mut moves = Vec::new();
        for k in &doomed {
            let n1 = page_count(&f) as u32;
            let w = step(&mut f, k, None, lay(300, 4076));
            let n2 = page_count(&f) as u32;
            let ordered = w
                .moved
                .windows(2)
                .all(|p| p[0].0 < p[1].0 && p[0].1 < p[1].1);
            if !ordered || w.moved.iter().any(|&(a, b)| a < n2 || b >= n2 || a >= n1) {
                moves.push((0, 0));
            }
            moves.extend(w.moved);
            it.remove(k);
        }
        t.check(
            "X3",
            page_count(&f) < n
                && !moves.is_empty()
                && !moves.contains(&(0, 0))
                && clean(&f).is_ok()
                && same_items(&f, &it),
            || format!("{n} → {}, {moves:?}", page_count(&f)),
        );
    }
    {
        // X8: 300-byte leaves, one level, minus a record: leaves merge
        // only where the change is; the other small leaves stay as they are.
        let mut f = file(&base, lay(300, 4076));
        let n = page_count(&f);
        let mut written = BTreeSet::new();
        let mut items = base.clone();
        for (k, _) in base.range(m(&[&[5], &[1], &[0, 30]])..m(&[&[5], &[1], &[0, 31]])) {
            written.extend(step(&mut f, k, None, FULL).pages);
            items.remove(k);
        }
        t.check(
            "X8",
            page_count(&f) < n
                && written.len() <= 12
                && page_count(&f) - written.len() >= 8
                && clean(&f).is_ok()
                && same_items(&f, &items),
            || format!("{n} → {}, {written:?}", page_count(&f)),
        );
        // X7: two levels with small pages; a 5 000-character record and a
        // field written with full pages merge leaves near the change, then
        // deletions shrink the index level.
        let mut f = shuffle(&file(&nodes, lay(150, 150)), &mut rng);
        let mut items = nodes.clone();
        let n = page_count(&f);
        add_record(&mut f, &mut items, 5000, FULL);
        let merged = page_count(&f) < n;
        let l1 = levels(&f)[1].len();
        let doomed: Vec<ItemKey> = items
            .keys()
            .filter(|k| k.full.first() == Some(&vec![5]))
            .take(120)
            .cloned()
            .collect();
        for k in &doomed {
            step(&mut f, k, None, lay(150, 150));
            items.remove(k);
        }
        let l2 = levels(&f).get(1).map_or(0, Vec::len);
        t.check(
            "X7",
            merged && l2 < l1 && clean(&f).is_ok() && same_items(&f, &items),
            || format!("{n} → merged {merged}; level 1: {l1} → {l2}"),
        );
    }
    {
        // An absent key deleted, or a value put again, writes nothing.
        let mut f = small.clone();
        let w1 = step(&mut f, &v(&[&[7]]), None, FULL);
        let k = v(&[&[3], &[1], &[1]]);
        let w2 = step(&mut f, &k, base.get(&k).cloned(), FULL);
        let marker = put(&mut f, m(&[&[7]]), vec![1], FULL);
        t.check(
            "no-op",
            w1.pages.is_empty() && w2.pages.is_empty() && f == small && marker.is_err(),
            || format!("{w1:?} {w2:?}"),
        );
        // Every item deleted: one empty leaf is left.
        let mut f = file(&base, lay(300, 150));
        for k in base.keys() {
            step(&mut f, k, None, lay(300, 150));
        }
        t.check(
            "empty",
            page_count(&f) == 3 && clean(&f).is_ok() && ok(scan_items(&f)).is_empty(),
            || format!("{} pages", page_count(&f)),
        );
    }

    t.report("STO-03c");
}

fn segment(rng: &mut Rng) -> Key {
    (0..1 + rng.below(2))
        .map(|_| [1, 2, 3, 0x80][rng.below(4)])
        .collect()
}

fn random_key(rng: &mut Rng) -> ItemKey {
    let full: Vec<Key> = (0..1 + rng.below(4)).map(|_| segment(rng)).collect();
    if rng.below(5) == 0 {
        ItemKey::marker(full)
    } else {
        ItemKey::value(full)
    }
}

fn random_value(rng: &mut Rng, k: &ItemKey, big: usize) -> Vec<u8> {
    if k.kind == fmstore::tree::ItemKind::Marker {
        return vec![];
    }
    let n = match rng.below(10) {
        0 => [0, 1, 2, 3, 4, 6, 8][rng.below(7)],
        1..=6 => rng.below(60),
        7 | 8 => 60 + rng.below(300),
        _ => rng.below(big),
    };
    rng.bytes(n)
}

/// Random puts and deletes on multi-level files. After each change the
/// file opens, passes `check_links`, breaks none of the five rules
/// (`check_layout`), holds the same items as a `BTreeMap`, finds its
/// values by lookup, and has consistent stamps and counter, with no free
/// page ([`written_ok`]).
#[test]
fn update_property() {
    for (seed, n, layout, ops, big) in [
        (1u64, 150usize, lay(200, 90), 500usize, 500usize),
        (2, 400, lay(600, 300), 300, 1500),
        (3, 250, lay(4076, 120), 200, 3500),
    ] {
        let mut rng = Rng(0xA5A5_5A5A_0F0F_F0F0 ^ seed);
        let mut items = Items::new();
        while items.len() < n {
            let k = random_key(&mut rng);
            let val = random_value(&mut rng, &k, big);
            items.insert(k, val);
        }
        let mut f = file(&items, layout);
        assert!(page(&f, 1).kind() >= 2, "seed {seed}: not multi-level");
        let mut deepest = 0;
        let mut pages = (usize::MAX, 0);
        for i in 0..ops {
            let insert = if i < ops / 2 { 6 } else { 2 };
            let r = rng.below(10);
            let keys: Vec<&ItemKey> = items.keys().collect();
            let (key, value) = if r < insert || keys.is_empty() {
                let k = random_key(&mut rng);
                let val = random_value(&mut rng, &k, big);
                (k, Some(val))
            } else if r < insert + 1 {
                let k = keys[rng.below(keys.len())].clone();
                let val = random_value(&mut rng, &k, big);
                (k, Some(val))
            } else if r < 9 {
                (keys[rng.below(keys.len())].clone(), None)
            } else {
                (random_key(&mut rng), None)
            };
            step(&mut f, &key, value.clone(), layout);
            match value {
                Some(val) => items.insert(key, val),
                None => items.remove(&key),
            };
            if let Err(e) = clean(&f) {
                panic!("seed {seed} step {i}: {e}");
            }
            assert!(same_items(&f, &items), "seed {seed} step {i}");
            for (k, val) in items.iter().step_by(7) {
                if let Some((key, path)) = k.full.split_last()
                    && k.kind == fmstore::tree::ItemKind::Value
                {
                    assert_eq!(ok(lookup(&f, path, key)).as_ref(), Some(val), "{k:?}");
                }
            }
            deepest = deepest.max(page(&f, 1).kind());
            pages = (pages.0.min(page_count(&f)), pages.1.max(page_count(&f)));
        }
        println!(
            "seed {seed}: {ops} changes, {} items left, root level up to {deepest}, {} … {} pages",
            items.len(),
            pages.0,
            pages.1
        );
    }
}

/// [`fmstore::update::apply`]: batches of puts and deletes scattered over
/// the file (as a record commit writes them) give the items expected and
/// break no rule.
#[test]
fn apply_property() {
    use fmstore::update::{Changes, apply};
    for (seed, n, layout, batches, big) in [
        (11u64, 150usize, lay(200, 90), 120usize, 500usize),
        (12, 400, lay(600, 300), 80, 1500),
        (13, 250, lay(4076, 120), 60, 3500),
    ] {
        let mut rng = Rng(0x5A5A_A5A5_F0F0_0F0F ^ seed);
        let mut items = Items::new();
        while items.len() < n {
            let k = random_key(&mut rng);
            let val = random_value(&mut rng, &k, big);
            items.insert(k, val);
        }
        let mut f = file(&items, layout);
        for b in 0..batches {
            let mut changes = Changes::new();
            for _ in 0..1 + rng.below(12) {
                let keys: Vec<&ItemKey> = items.keys().collect();
                let r = rng.below(10);
                let (key, value) = if r < 5 || keys.is_empty() {
                    let k = random_key(&mut rng);
                    let val = random_value(&mut rng, &k, big);
                    (k, Some(val))
                } else if r < 7 {
                    let k = keys[rng.below(keys.len())].clone();
                    let val = random_value(&mut rng, &k, big);
                    (k, Some(val))
                } else {
                    (keys[rng.below(keys.len())].clone(), None)
                };
                changes.insert(key, value);
            }
            ok(apply(&mut f, &changes, layout));
            for (k, v) in changes {
                match v {
                    Some(val) => items.insert(k, val),
                    None => items.remove(&k),
                };
            }
            if let Err(e) = clean(&f) {
                panic!("seed {seed} batch {b}: {e}");
            }
            assert!(same_items(&f, &items), "seed {seed} batch {b}");
        }
    }
}

/// An index page below page 1 with a 3-byte key in the length-prefixed
/// form `1B 03 …` (not the shortest, rule 5; BaseCraft's fmp12 writer made
/// such pages): a change elsewhere must not patch its child numbers one
/// byte off. The page is re-encoded; the file opens and keeps its items.
#[test]
fn long_form_index_key_is_not_patched() {
    let mut items = Items::new();
    for i in 0..400u16 {
        let [a, b] = i.to_be_bytes();
        items.insert(v(&[&[5], &[0xC0, a, b]]), vec![a, b, 1, 2, 3]);
    }
    let layout = lay(150, 60);
    let mut f = file(&items, layout);
    let lv = levels(&f);
    assert!(lv.len() >= 3, "{lv:?}");
    // The last level-1 page: its first entry with a 3-byte key, rewritten
    // as `1B 03 key child`.
    let ones = &lv[lv.len() - 2];
    let p = ones[ones.len() - 1];
    let pg = page(&f, p);
    let e = ok(index_entries(&pg))
        .into_iter()
        .find(|e| matches!(&e.start, Start::Key(k) if k.last().is_some_and(|k| k.len() == 3)))
        .unwrap_or_else(|| panic!("no 3-byte key in page {p}"));
    let mut data = pg.data().to_vec();
    assert_eq!(data[e.offset] & 0x3F, 0x13);
    data[e.offset] = (data[e.offset] & 0xC0) | 0x1B;
    data.insert(e.offset + 1, 3);
    set_data(&mut f, p, &data);
    let entries = |f: &[u8]| -> Vec<(Start, u32)> {
        ok(index_entries(&page(f, p)))
            .into_iter()
            .map(|e| (e.start, e.child))
            .collect()
    };
    let before = entries(&f);
    ok(Header::open(&f));
    // A change in the lowest leaf, under another level-1 page.
    let first = ok(items.keys().next().cloned().ok_or("empty"));
    items.insert(first.clone(), b"changed".to_vec());
    ok(put(&mut f, first, b"changed".to_vec(), layout));
    ok(Header::open(&f));
    assert!(same_items(&f, &items));
    assert_eq!(entries(&f), before);
}
