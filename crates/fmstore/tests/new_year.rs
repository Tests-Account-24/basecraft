//! On New Year's Eve the computer's year and UTC's differ: a date typed
//! without its year takes the computer's, as calc's `Get ( CurrentDate )`.

use std::time::Duration;

#[test]
fn the_year_is_the_computers() {
    // 2026-12-31 23:30 UTC, an hour ahead of UTC: 00:30 in 2027.
    fmlocale::set_clock(|| Duration::from_secs(1_798_759_800));
    assert_eq!(fmstore::relations::current_year(), 2026);
    fmlocale::set_utc_offset(|| 3600);
    assert_eq!(fmstore::relations::current_year(), 2027);
}
