//! PRN-01 v1.5 §2.7: a leading sub-summary with « Autoriser le
//! chevauchement » (64) is cut across pages like the body (PR11), and a
//! text crossing the cut reaches into both pieces (PR12).
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmfind::sort::{FoundSet, Order, SortKey, SortSpec, SortState};
use fmfind::{FieldType, Language, MemTable};
use fmstore::paginate::{PageSetup, PartKind, Placed, PlacedPart, ReportPart, paginate};

#[test]
fn prn01_v15_vectors() {
    let mut t = Tally::default();
    let setup = PageSetup::default();

    // PR11: a leading sub-summary by `g`, 322 points, option 64.
    let mut mt = MemTable::new(fmlocale::fr_fr());
    mt.add_field("g", FieldType::Number, Language::French);
    let ids: Vec<u64> = (1..=40).collect();
    for &id in &ids {
        mt.add_record(id, &[("g", &(id / 10).to_string())]);
    }
    let mut found = FoundSet::new(ids);
    found.state = SortState::Sorted;
    found.spec = Some(SortSpec::new(vec![SortKey::new("g", Order::Ascending)]));
    let parts = [
        ReportPart::new(PartKind::Header, 68.0),
        ReportPart {
            options: 64,
            ..ReportPart::new(PartKind::LeadingSubSummary("g".into()), 322.0)
        },
        ReportPart::new(PartKind::Body, 30.0),
    ];
    let pages = paginate(&parts, &mt, &found, &setup);
    let subs: Vec<(usize, f64, f64, bool)> = pages
        .iter()
        .enumerate()
        .flat_map(|(n, p)| {
            let first = p.parts.iter().position(|x| x.placed != Placed::Header);
            p.parts
                .iter()
                .enumerate()
                .filter_map(move |(k, x)| match x.placed {
                    Placed::SubSummary { .. } => Some((n, x.from, x.height, Some(k) == first)),
                    _ => None,
                })
        })
        .collect();
    let cut = subs.windows(2).any(|w| {
        w[0].1 == 0.0 && w[0].2 < 322.0 && w[1].1 == w[0].2 && w[1].0 == w[0].0 + 1 && w[1].3
    });
    t.check(
        "PR11 a leading sub-summary is cut, its rest first on the next page after the header",
        cut,
        || format!("{subs:?}"),
    );

    // PR12: a text crossing the cut reaches into both pieces (v1.6: each
    // draws it clipped; lines in `prn02_vectors`'s `prn01_v16_cut`).
    let p = |from, height| PlacedPart {
        placed: Placed::Body(7),
        y: 0.0,
        from,
        height,
        clip: height,
        column: 0,
    };
    let (p1, p2) = (p(0.0, 100.0), p(100.0, 300.0));
    t.check(
        "PR12 a text crossing the cut meets both pieces",
        p1.meets(90.0, 110.0, 400.0) && p2.meets(90.0, 110.0, 400.0) && !p2.holds(90.0, 400.0),
        String::new,
    );

    t.report("PRN-01 v1.5");
}
