//! Lot U02: a Sort Records step keeps the options of its stored order
//! (FND-D2 R1: two bytes before the count) when its fields change.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmp12::graph::SortKey;
use fmp12::scripts::{SortOrder, Step, StepParams, id};

fn stored(s: &Step) -> Vec<u8> {
    s.raw_params.get(&[], 10).unwrap()
}

#[test]
fn a_sort_keeps_the_options_of_its_order() {
    let key = |f| SortKey::new(130, f, SortOrder::Ascending);
    let mut s = Step::new(id::SORT);
    let set = |s: &mut Step, keys| {
        s.params = StepParams::Sort {
            dialog: false,
            restore: true,
            keys,
        };
        s.sync();
    };
    set(&mut s, vec![key(1), key(2)]);
    let mut b = stored(&s);
    assert_eq!(b[..4], [0, 0, 0, 2]);
    b[1] = 3;
    s.raw_params.put(&[], 10, b.clone());
    // Read as the same two fields, so left as it is.
    s.sync();
    assert_eq!(stored(&s), b);
    set(&mut s, vec![key(2)]);
    assert_eq!(stored(&s)[..4], [0, 3, 0, 1]);
}
