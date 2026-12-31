//! REC-D2 R1: no entry of a record set crosses a multiple of 3 968, in the
//! table's set `t/0D` and in an index key's set. Checked against a brute
//! force reading of the entries, window by window as FileMaker does (R5).

use std::collections::BTreeSet;

use fmstore::postings::{
    GRID, RecordSet, add_id, edit_set, grid_set, is_valid, parse_set, remove_id, set_entries,
    set_ids, set_items,
};
use fmstore::stream::Key;

/// The records FileMaker sees in `s` (REC-D2 R5): per window, the entries
/// whose key lies in it, cut at its end.
fn seen(s: &RecordSet) -> BTreeSet<u32> {
    s.iter()
        .flat_map(|(&k, w)| {
            let one = set_ids(&RecordSet::from([(k, w.clone())]));
            one.into_iter().filter(move |id| id / GRID == k / GRID)
        })
        .collect()
}

fn entries(ids: &BTreeSet<u32>) -> Vec<(Key, Vec<u8>)> {
    set_entries(ids)
}

fn as_set(e: &[(Key, Vec<u8>)]) -> RecordSet {
    parse_set(e.iter().map(|(k, v)| (k, v))).unwrap_or_default()
}

fn shape(e: &[(Key, Vec<u8>)]) -> Vec<(String, usize)> {
    e.iter()
        .map(|(k, v)| (k.iter().map(|b| format!("{b:02X}")).collect(), v.len()))
        .collect()
}

fn check(s: &RecordSet, want: &BTreeSet<u32>, what: &str) {
    assert!(is_valid(s), "{what}: cut wrongly");
    assert_eq!(&seen(s), want, "{what}: records not seen");
}

#[test]
fn an_index_set_is_cut_at_the_windows() {
    // V03, V06, V09.
    let e = entries(&BTreeSet::from([3967, 3968]));
    assert_eq!(shape(&e), [("8EFF".into(), 0), ("8F00".into(), 0)]);
    let e = entries(&(1..=5000).collect());
    assert_eq!(shape(&e), [("00".into(), 496), ("8F00".into(), 132)]);
    let e = entries(&(40_001..=43_700).collect());
    assert_eq!(shape(&e), [("C05BC0".into(), 456), ("C06A00".into(), 8)]);
}

#[test]
fn a_table_set_is_cut_at_the_windows() {
    // A table grown to 6 000 whose first 1 000 records then went, and one
    // whose first 40 000 went before it grew.
    let after: BTreeSet<u32> = (1001..=6000).collect();
    for start in [1000, 1001, 40_000, 40_001] {
        let mut s = RecordSet::new();
        for x in start..start + 5000 {
            add_id(&mut s, x);
        }
        check(&s, &(start..start + 5000).collect(), "grown");
    }
    let mut s = grid_set(&(1..=6000).collect());
    for x in 1..=1000 {
        remove_id(&mut s, x);
    }
    check(&s, &after, "deleted");
    let mut s = RecordSet::new();
    for x in 40_000..=43_700 {
        add_id(&mut s, x);
    }
    assert_eq!(
        shape(&set_items(&s)),
        [("C05BC0".into(), 456), ("C06A00".into(), 8)]
    );
}

/// A piece over two windows, as BaseCraft 0.1.4 wrote it, reads whole and
/// is cut again when the set changes.
#[test]
fn a_crossing_piece_is_repaired_on_write() {
    let mut ids: BTreeSet<u32> = (1024..1024 + 32 * 124).collect();
    let old = RecordSet::from([(1024, vec![u32::MAX; 124])]);
    assert_eq!(set_ids(&old), ids);
    assert!(!is_valid(&old));
    ids.insert(4992);
    check(&edit_set(Some(old), &ids), &ids, "repaired");
}

#[test]
fn random_sets_equal_brute_force() {
    // xorshift: the same sets on every run.
    let mut x = 0x2545_F491u32;
    let mut rnd = |n: u32| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x % n
    };
    for round in 0..300 {
        let base = rnd(60_000) + 1;
        let mut want = BTreeSet::new();
        let mut s = RecordSet::new();
        for step in 0..40 {
            // Runs of 1 to 2 000 records, some added, some removed.
            let (a, bits) = (base + rnd(12_000), rnd(12));
            let n = 1 + rnd(1 << bits);
            let gone = step % 3 == 2;
            for id in a..a + n {
                if gone {
                    want.remove(&id);
                    remove_id(&mut s, id);
                } else {
                    want.insert(id);
                    add_id(&mut s, id);
                }
            }
        }
        check(&s, &want, &format!("edited, round {round}"));
        check(&grid_set(&want), &want, &format!("fresh, round {round}"));
        let e = as_set(&entries(&want));
        check(&e, &want, &format!("index, round {round}"));
    }
}
