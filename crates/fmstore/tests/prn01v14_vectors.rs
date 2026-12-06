//! PRN-01 v1.4 §2.7: several trailing sub-summaries (PR08) and parts that
//! do not fit, with « Autoriser le chevauchement » (64) and « Ne pas
//! placer le reste » (256) (PR09).
//!
//! PR08 reuses v1.3's data (`g` = id / 10, sorted by `g`, then `t`). PR09:
//! the spec gives the body (339 points) but not the other parts' heights;
//! the ones here (title header 40, leading grand summary 20, title footer
//! 40, header 68, footer 68, grand summary 20) leave 718 points for
//! records on page 1 and 682 on the others, so that a record starting at
//! the bottom of page 2 has 4 points (§2.7: « the last few points »).
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmfind::sort::{FoundSet, Order, SortKey, SortSpec, SortState};
use fmfind::{FieldType, Language, MemTable, RecordId};
use fmstore::paginate::{Page, PageSetup, PartKind, Placed, ReportPart, paginate};

fn t_of(id: u64) -> &'static str {
    match id {
        2 | 8 => "a",
        1 | 7 => "b",
        3 | 4 | 6 => "c",
        _ => "y",
    }
}

fn names(p: &Page) -> Vec<String> {
    p.parts
        .iter()
        .map(|x| match &x.placed {
            Placed::Body(r) => format!("B {r}"),
            Placed::SubSummary {
                field,
                record,
                leading: true,
            } => format!("S{} {record}", field.to_uppercase()),
            Placed::SubSummary { field, record, .. } if field == "t" => format!("TU {record}"),
            Placed::SubSummary { record, .. } => format!("TS {record}"),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn prn01_v14_vectors() {
    let mut t = Tally::default();
    let setup = PageSetup::default();

    // PR08: trailing by `g` above trailing by `t` in the layout.
    let mut mt = MemTable::new(fmlocale::fr_fr());
    mt.add_field("g", FieldType::Number, Language::French);
    mt.add_field("t", FieldType::Text, Language::French);
    let ids: Vec<u64> = (1..=30).collect();
    for &id in &ids {
        mt.add_record(id, &[("g", &(id / 10).to_string()), ("t", t_of(id))]);
    }
    let mut sorted = ids;
    sorted.sort_by_key(|&id| (id / 10, t_of(id), id));
    let mut found = FoundSet::new(sorted);
    found.state = SortState::Sorted;
    found.spec = Some(SortSpec::new(vec![
        SortKey::new("g", Order::Ascending),
        SortKey::new("t", Order::Ascending),
    ]));
    let p = |kind| ReportPart::new(kind, 10.0);
    let parts = [
        p(PartKind::LeadingSubSummary("t".into())),
        p(PartKind::LeadingSubSummary("g".into())),
        p(PartKind::Body),
        p(PartKind::TrailingSubSummary("g".into())),
        p(PartKind::TrailingSubSummary("t".into())),
    ];
    let all: Vec<String> = paginate(&parts, &mt, &found, &setup)
        .iter()
        .flat_map(names)
        .collect();
    let has = |seq: &[&str]| all.windows(seq.len()).any(|w| w == seq);
    t.check(
        "PR08 end of a g group: B 9 TU 9 TS 9 SG 10",
        has(&["B 9", "TU 9", "TS 9", "SG 10"]),
        || format!("{all:?}"),
    );
    t.check(
        "PR08 end of a t group only: B 8 TU 8 ST 1",
        has(&["B 8", "TU 8", "ST 1"]),
        || format!("{all:?}"),
    );

    // PR09: body 339 points, unsorted, options 0 / 64 / 320.
    let mut mt = MemTable::new(fmlocale::fr_fr());
    mt.add_field("g", FieldType::Number, Language::French);
    let ids: Vec<u64> = (1..=51).collect();
    for &id in &ids {
        mt.add_record(id, &[("g", "0")]);
    }
    let found = FoundSet::new(ids);
    let report = |options| {
        vec![
            ReportPart::new(PartKind::TitleHeader, 40.0),
            ReportPart::new(PartKind::Header, 68.0),
            ReportPart::new(PartKind::LeadingGrandSummary, 20.0),
            ReportPart {
                options,
                ..ReportPart::new(PartKind::Body, 339.0)
            },
            ReportPart::new(PartKind::GrandSummary, 20.0),
            ReportPart::new(PartKind::Footer, 68.0),
            ReportPart::new(PartKind::TitleFooter, 40.0),
        ]
    };
    // (record, from, height) of each body piece on a page.
    let bodies = |p: &Page| -> Vec<(RecordId, f64, f64)> {
        p.parts
            .iter()
            .filter_map(|x| match x.placed {
                Placed::Body(r) => Some((r, x.from, x.height)),
                _ => None,
            })
            .collect()
    };

    let pages = paginate(&report(0), &mt, &found, &setup);
    t.check(
        "PR09 0: 26 pages, two whole records per page",
        pages.len() == 26
            && bodies(&pages[0]) == [(1, 0.0, 339.0), (2, 0.0, 339.0)]
            && bodies(&pages[1]) == [(3, 0.0, 339.0), (4, 0.0, 339.0)],
        || {
            format!(
                "{} {:?}",
                pages.len(),
                pages.iter().take(2).map(bodies).collect::<Vec<_>>()
            )
        },
    );

    let pages = paginate(&report(64), &mt, &found, &setup);
    t.check(
        "PR09 64: 26 pages; 3 cut at the bottom of page 1, continued after page 2's header",
        pages.len() == 26
            && bodies(&pages[0]) == [(1, 0.0, 339.0), (2, 0.0, 339.0), (3, 0.0, 40.0)]
            && bodies(&pages[1]) == [(3, 40.0, 299.0), (4, 0.0, 339.0), (5, 0.0, 44.0)]
            && names(&pages[1])[0] == "Header",
        || {
            format!(
                "{} {:?}",
                pages.len(),
                pages.iter().take(2).map(bodies).collect::<Vec<_>>()
            )
        },
    );

    let pages = paginate(&report(320), &mt, &found, &setup);
    let p3 = bodies(&pages[2]);
    t.check(
        "PR09 320: 18 pages; the rest of 3 not printed, 6 only its last 4 points of page 2",
        pages.len() == 18
            && bodies(&pages[0]) == [(1, 0.0, 339.0), (2, 0.0, 339.0), (3, 0.0, 40.0)]
            && bodies(&pages[1]) == [(4, 0.0, 339.0), (5, 0.0, 339.0), (6, 0.0, 4.0)]
            && p3.first().map(|b| b.0) == Some(7),
        || {
            format!(
                "{} {:?}",
                pages.len(),
                pages.iter().take(3).map(bodies).collect::<Vec<_>>()
            )
        },
    );

    t.report("PRN-01 v1.4");
}
