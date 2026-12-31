//! The last leaf of a file closes every level it opened, then the root: one
//! `40` more than its path is deep (all 66 FileMaker templates). Without
//! them FileMaker puts the next branch it adds at the end of the file below
//! the last open node (reported in issue 2 against BaseCraft 0.1.5).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmstore::header::Header;
use fmstore::pages::{DATA_LEN, Page};
use fmstore::stream::{Event, decode, end_path};
use fmstore::tree::{Item, ItemKey, build_items, leaf_starts, scan_items};
use fmstore::update::{Changes, Layout, apply, check_layout, declare, delete, put};

const LAY: Layout = Layout {
    leaf: 200,
    index: 200,
};

fn last_leaf(file: &[u8]) -> u32 {
    leaf_starts(file).unwrap().last().unwrap().1
}

/// How many `40` end the last leaf, less the depth they close.
fn surplus(file: &[u8]) -> i64 {
    let page = Page::read(file, last_leaf(file)).unwrap();
    let is = decode(page.data()).unwrap();
    let n = is
        .iter()
        .rev()
        .take_while(|i| i.event == Event::Pop)
        .count();
    n as i64 - end_path(&is[..is.len() - n]).len() as i64
}

/// `file` as BaseCraft up to 0.1.5 wrote it.
fn opened(mut file: Vec<u8>) -> Vec<u8> {
    let p = last_leaf(&file);
    let len = Page::read(&file, p).unwrap().data().len();
    let o = p as usize * 4096;
    let cut = file[o + 20..o + 20 + len].iter().rev();
    let cut = cut.take_while(|b| **b == 0x40).count();
    file[o + 20 + len - cut..o + 20 + len].fill(0);
    let free = (DATA_LEN - len + cut) as u16;
    file[o + 14..o + 16].copy_from_slice(&free.to_be_bytes());
    file
}

fn items(n: u8) -> Vec<Item> {
    let mut out = Vec::new();
    for i in 1..=n {
        let node = |d: usize| ItemKey::marker(vec![vec![i], vec![5], vec![7]][..d].to_vec());
        out.extend((1..=3).map(|d| (node(d), vec![])));
        out.push((
            ItemKey::value(vec![vec![i], vec![5], vec![7], vec![1]]),
            vec![i; 30],
        ));
    }
    out
}

fn all(file: &[u8]) -> Vec<Item> {
    scan_items(file).unwrap()
}

#[test]
fn every_write_closes_the_end() {
    for n in [1, 3, 4, 5, 30] {
        let f = build_items(Header::new(0x1000), &items(n), LAY).unwrap();
        assert_eq!(surplus(&f), 1, "{n} built");
        // More at the end, less at the end, and a change far from it.
        let mut g = f.clone();
        let key = ItemKey::value(vec![vec![200], vec![2]]);
        put(&mut g, key.clone(), vec![9; 150], LAY).unwrap();
        assert_eq!(surplus(&g), 1, "{n} appended");
        delete(&mut g, &key, LAY).unwrap();
        assert_eq!((surplus(&g), all(&g)), (1, items(n)), "{n} deleted");
        for keep in 0..n {
            let gone = |i: &Item| i.0.full[0][0] > keep;
            let gone = items(n).into_iter().filter(gone);
            let changes: Changes = gone.map(|(k, _)| (k, None)).collect();
            let mut g = f.clone();
            apply(&mut g, &changes, LAY).unwrap();
            assert_eq!(all(&g), items(keep), "{n} cut to {keep}");
            assert!(keep == 0 || surplus(&g) == 1, "{n} cut to {keep}");
            assert_eq!(check_layout(&g).unwrap(), [], "{n} cut to {keep}");
        }
    }
}

#[test]
fn an_open_end_is_closed_once() {
    for n in [1, 3, 4, 5, 30] {
        let old = opened(build_items(Header::new(0x1000), &items(n), LAY).unwrap());
        assert_eq!(surplus(&old), -3);
        // By a change elsewhere, and by a save's repair.
        let mut g = old.clone();
        let key = ItemKey::value(vec![vec![1], vec![5], vec![7], vec![1]]);
        put(&mut g, key.clone(), vec![7], LAY).unwrap();
        assert_eq!(surplus(&g), 1, "{n}");
        let mut g = old.clone();
        assert_eq!(declare(&mut g, LAY).unwrap(), 0);
        assert_eq!((surplus(&g), all(&g)), (1, items(n)), "{n}");
        let once = g.clone();
        declare(&mut g, LAY).unwrap();
        assert!(g == once, "{n}: written again");
    }
}
