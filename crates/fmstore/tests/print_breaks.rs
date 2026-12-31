//! Where a report's parts go when they break pages, as FileMaker Pro 26.0.1
//! prints them on a Mac: its PDFs of these 12 records, sorted by kind and bed.
#![allow(clippy::unwrap_used)]

use fmfind::sort::{FoundSet, Order, SortKey, SortSpec, SortState};
use fmfind::{FieldType, Language, MemTable};
use fmstore::layouts::{
    PART_PAGE_BREAK_AFTER as AFTER, PART_PAGE_BREAK_BEFORE as BEFORE,
    PART_RESTART_PAGE_NUMBERS as RESTART,
};
use fmstore::paginate::{Page, PageSetup, PartKind, Placed, PlacedPart, ReportPart, paginate};

const PLANTS: [(&str, &str, &str); 12] = [
    ("Fern", "A", "f1"),
    ("Fern", "A", "f2"),
    ("Fern", "A", "f3"),
    ("Fern", "B", "f4"),
    ("Fern", "B", "f5"),
    ("Moss", "A", "m1"),
    ("Moss", "A", "m2"),
    ("Moss", "B", "m3"),
    ("Reed", "A", "r1"),
    ("Reed", "A", "r2"),
    ("Reed", "A", "r3"),
    ("Reed", "A", "r4"),
];

/// A part of the report: its options, and after how many it breaks.
fn part(kind: PartKind, height: f64, options: u64, every: u64) -> ReportPart {
    ReportPart {
        options,
        every,
        ..ReportPart::new(kind, height)
    }
}

fn above(field: &str, height: f64, options: u64, every: u64) -> ReportPart {
    part(
        PartKind::LeadingSubSummary(field.into()),
        height,
        options,
        every,
    )
}

fn below(field: &str, height: f64, options: u64, every: u64) -> ReportPart {
    part(
        PartKind::TrailingSubSummary(field.into()),
        height,
        options,
        every,
    )
}

/// The pages of a report with `parts` between a header and a footer of 40
/// points, on paper with 720 points between its margins.
fn pages(parts: &[ReportPart]) -> Vec<Page> {
    let mut mt = MemTable::new(fmlocale::fr_fr());
    mt.add_field("Kind", FieldType::Text, Language::French);
    mt.add_field("Bed", FieldType::Text, Language::French);
    for (id, (kind, bed, _)) in (1..).zip(PLANTS) {
        mt.add_record(id, &[("Kind", kind), ("Bed", bed)]);
    }
    let mut found = FoundSet::new((1..=12).collect());
    found.state = SortState::Sorted;
    let keys = ["Kind", "Bed"].map(|f| SortKey::new(f, Order::Ascending));
    found.spec = Some(SortSpec::new(keys.to_vec()));
    let mut all = vec![ReportPart::new(PartKind::Header, 40.0)];
    all.extend_from_slice(parts);
    all.push(ReportPart::new(PartKind::Footer, 40.0));
    let setup = PageSetup {
        height: 720.0,
        margin: 0.0,
        ..PageSetup::default()
    };
    paginate(&all, &mt, &found, &setup)
}

/// What each page holds, in order: records, `+` and `-` before the group
/// whose sub-summary stands above or below its records, `+all` and `-all`
/// for the grand summaries.
fn printed(parts: &[ReportPart]) -> Vec<String> {
    let word = |p: &PlacedPart| match &p.placed {
        Placed::Body(r) => Some(PLANTS[*r as usize - 1].2.to_string()),
        Placed::SubSummary {
            field,
            record,
            leading,
        } => {
            let (kind, bed, _) = PLANTS[*record as usize - 1];
            let group = if field == "Kind" { kind } else { bed };
            Some(format!("{}{group}", if *leading { '+' } else { '-' }))
        }
        Placed::LeadingGrandSummary => Some("+all".into()),
        Placed::GrandSummary => Some("-all".into()),
        _ => None,
    };
    let page = |p: &Page| {
        p.parts
            .iter()
            .filter_map(word)
            .collect::<Vec<_>>()
            .join(" ")
    };
    pages(parts).iter().map(page).collect()
}

/// "Page break before each occurrence" starts a page for a part of any kind,
/// its first occurrence too, once something is printed below the header.
#[test]
fn breaks_before() {
    let body = part(PartKind::Body, 60.0, 0, 0);
    let one_each: Vec<_> = PLANTS.iter().map(|p| p.2).collect();
    assert_eq!(printed(&[part(PartKind::Body, 60.0, BEFORE, 0)]), one_each);
    let grand = part(PartKind::LeadingGrandSummary, 60.0, 0, 0);
    assert_eq!(
        printed(&[grand, above("Kind", 40.0, BEFORE, 0), body.clone()]),
        [
            "+all",
            "+Fern f1 f2 f3 f4 f5",
            "+Moss m1 m2 m3",
            "+Reed r1 r2 r3 r4"
        ]
    );
    assert_eq!(
        printed(&[body.clone(), below("Kind", 40.0, BEFORE, 0)]),
        [
            "f1 f2 f3 f4 f5",
            "-Fern m1 m2 m3",
            "-Moss r1 r2 r3 r4",
            "-Reed"
        ]
    );
    assert_eq!(
        printed(&[
            above("Kind", 40.0, 0, 0),
            above("Bed", 30.0, BEFORE, 0),
            body.clone()
        ]),
        [
            "+Fern",
            "+A f1 f2 f3",
            "+B f4 f5 +Moss",
            "+A m1 m2",
            "+B m3 +Reed",
            "+A r1 r2 r3 r4"
        ]
    );
    assert_eq!(
        printed(&[body, part(PartKind::GrandSummary, 40.0, BEFORE, 0)]),
        ["f1 f2 f3 f4 f5 m1 m2 m3 r1 r2", "r3 r4", "-all"]
    );
}

/// "Page break after every n occurrences": the trailing grand summary stays
/// on the last page. A break before the next part starts no second page, and
/// a part that breaks before each occurrence doesn't break after it.
#[test]
fn breaks_after() {
    let body = part(PartKind::Body, 60.0, 0, 0);
    let total = part(PartKind::GrandSummary, 40.0, 0, 0);
    assert_eq!(
        printed(&[part(PartKind::Body, 60.0, AFTER, 3), total.clone()]),
        ["f1 f2 f3", "f4 f5 m1", "m2 m3 r1", "r2 r3 r4 -all"]
    );
    let groups = [
        "+Fern f1 f2 f3 f4 f5 -Fern",
        "+Moss m1 m2 m3 -Moss",
        "+Reed r1 r2 r3 r4 -Reed",
    ];
    let last = below("Kind", 40.0, AFTER, 1);
    assert_eq!(
        printed(&[above("Kind", 40.0, BEFORE, 0), body.clone(), last]),
        groups
    );
    assert_eq!(
        printed(&[body.clone(), below("Kind", 40.0, BEFORE | AFTER, 1)]),
        [
            "f1 f2 f3 f4 f5",
            "-Fern m1 m2 m3",
            "-Moss r1 r2 r3 r4",
            "-Reed"
        ]
    );
    let grand = part(PartKind::LeadingGrandSummary, 60.0, BEFORE | AFTER, 1);
    assert_eq!(
        printed(&[grand, body.clone()]),
        ["+all f1 f2 f3 f4 f5 m1 m2 m3 r1", "r2 r3 r4"]
    );
    assert_eq!(
        printed(&[
            body,
            below("Bed", 30.0, AFTER, 1),
            below("Kind", 40.0, BEFORE, 0),
            total
        ]),
        [
            "f1 f2 f3 -A",
            "f4 f5 -B",
            "-Fern m1 m2 -A",
            "m3 -B",
            "-Moss r1 r2 r3 r4 -A",
            "-Reed -all"
        ]
    );
}

/// "Restart page numbers after each occurrence": the page after the part is
/// page 1, and so is the page that the part starts by its own break. When an
/// earlier part's break started the page, its number goes on.
#[test]
fn page_numbers_restart() {
    let numbers = |parts: &[ReportPart]| pages(parts).iter().map(|p| p.printed).collect::<Vec<_>>();
    // Three records a page.
    let body = part(PartKind::Body, 200.0, 0, 0);
    let first = above("Kind", 40.0, BEFORE | RESTART, 0);
    assert_eq!(numbers(&[first.clone(), body.clone()]), [1, 1, 1, 1, 1]);
    let last = |options, every| below("Kind", 40.0, options, every);
    assert_eq!(
        numbers(&[body.clone(), last(BEFORE | RESTART, 0)]),
        [1, 2, 1, 1, 1, 1]
    );
    assert_eq!(
        numbers(&[body.clone(), last(AFTER | RESTART, 1)]),
        [1, 2, 1, 1, 2]
    );
    assert_eq!(
        numbers(&[first, body.clone(), last(AFTER, 1)]),
        [1, 1, 2, 1, 2, 1]
    );
    let total = part(PartKind::GrandSummary, 40.0, BEFORE | RESTART, 0);
    assert_eq!(numbers(&[body, total]), [1, 2, 3, 4, 1]);
}
