//! Pages of [`fmstore::paginate`]: columns (LAY-11 §2.2, §2.4.1), a cut
//! raised to a line's top whose rest is discarded (PRN-01 PR09, PR14),
//! headers that restart the page numbers (§2.6), and title pages.
#![allow(clippy::panic)]

use fmfind::sort::FoundSet;
use fmfind::{FieldType, Language, MemTable};
use fmstore::paginate::{Page, PageSetup, PartKind, Placed, ReportPart, paginate_lines};

fn report(parts: &[ReportPart], n: u64, setup: PageSetup, lines: &[(f64, f64)]) -> Vec<Page> {
    let mut mt = MemTable::new(fmlocale::fr_fr());
    mt.add_field("t", FieldType::Text, Language::French);
    for r in 1..=n {
        mt.add_record(r, &[("t", "x")]);
    }
    let found = FoundSet::new((1..=n).collect());
    paginate_lines(parts, &mt, &found, &setup, &|p| match p {
        Placed::Body(_) => lines.to_vec(),
        _ => Vec::new(),
    })
}

fn page(height: f64) -> PageSetup {
    PageSetup {
        height,
        margin: 0.0,
        ..PageSetup::default()
    }
}

/// Each body of page `p`: (record, column, top).
fn cells(p: &Page) -> Vec<(u64, usize, f64)> {
    let cell = |x: &fmstore::paginate::PlacedPart| match x.placed {
        Placed::Body(r) => Some((r, x.column, x.y)),
        _ => None,
    };
    p.parts.iter().filter_map(cell).collect()
}

/// Bodies of 10 under a header of 5, two rows a page in three columns.
#[test]
fn bodies_fill_columns() {
    let parts = [
        ReportPart::new(PartKind::Header, 5.0),
        ReportPart::new(PartKind::Body, 10.0),
        ReportPart::new(PartKind::GrandSummary, 4.0),
    ];
    let setup = |down| PageSetup {
        columns: 3,
        down,
        ..page(28.0)
    };
    let down = report(&parts, 7, setup(true), &[]);
    let want = [
        (1, 0, 5.0),
        (2, 0, 15.0),
        (3, 1, 5.0),
        (4, 1, 15.0),
        (5, 2, 5.0),
        (6, 2, 15.0),
    ];
    assert_eq!(cells(&down[0]), want);
    assert_eq!(cells(&down[1]), [(7, 0, 5.0)]);
    let across = report(&parts, 7, setup(false), &[]);
    let want = [
        (1, 0, 5.0),
        (2, 1, 5.0),
        (3, 2, 5.0),
        (4, 0, 15.0),
        (5, 1, 15.0),
        (6, 2, 15.0),
    ];
    assert_eq!(cells(&across[0]), want);
    // The next part goes below the last body in its column, across below the
    // lowest one.
    let last = |n, down| {
        let pages = report(&parts, n, setup(down), &[]);
        assert_eq!(pages.len(), 1);
        let last = pages[0].parts.last();
        last.map(|p| (p.placed.clone(), p.column, p.y))
    };
    assert_eq!(last(3, true), Some((Placed::GrandSummary, 1, 15.0)));
    assert_eq!(last(2, false), Some((Placed::GrandSummary, 0, 15.0)));
    // One too tall for any page is cut as in one column; nothing is lost.
    let tall = [ReportPart::new(PartKind::Body, 50.0)];
    let tall = report(&tall, 2, setup(true), &[]);
    let of = |r| {
        let pieces = tall.iter().flat_map(|p| &p.parts);
        let pieces = pieces.filter(|p| p.placed == Placed::Body(r));
        pieces.map(|p| p.height).sum::<f64>()
    };
    assert_eq!((of(1), of(2)), (50.0, 50.0));
}

/// PR09 (option 320) with a text line crossing the limit: the next page
/// starts with the next record, not with the one after it.
#[test]
fn a_raised_cut_loses_no_record() {
    let body = ReportPart {
        options: 320,
        ..ReportPart::new(PartKind::Body, 40.0)
    };
    let pages = report(&[body], 5, page(100.0), &[(10.0, 29.0)]);
    let records: Vec<_> = pages.iter().map(Page::records).collect();
    assert_eq!(records, [vec![1, 2, 3], vec![4, 5]]);
}

/// §2.6: the page after one that holds a part with option 4 is page 1,
/// that part being a header or a footer too.
#[test]
fn title_parts_restart_the_page_numbers() {
    for title in [PartKind::TitleHeader, PartKind::TitleFooter] {
        let title = ReportPart {
            options: 4,
            ..ReportPart::new(title, 10.0)
        };
        let parts = [title, ReportPart::new(PartKind::Body, 90.0)];
        let pages = report(&parts, 3, page(100.0), &[]);
        let printed: Vec<usize> = pages.iter().map(|p| p.printed).collect();
        assert_eq!(printed, [1, 1, 2]);
    }
}

/// A title header that leaves no room makes page 1 a title page: the parts
/// start on page 2, under its header, also when the title footer takes the
/// room, or both do. Where a little room is left, the first part starts there
/// and is cut (all of it as FileMaker Pro 26.0.1 prints it).
#[test]
fn a_title_page_holds_no_records() {
    let title = |header, footer| {
        [
            ReportPart::new(PartKind::TitleHeader, header),
            ReportPart::new(PartKind::Header, 10.0),
            ReportPart::new(PartKind::LeadingGrandSummary, 20.0),
            ReportPart::new(PartKind::Body, 30.0),
            ReportPart::new(PartKind::Footer, 10.0),
            ReportPart::new(PartKind::TitleFooter, footer),
        ]
    };
    for (header, footer) in [
        // The page's height, more than it, and what the title footer leaves.
        (100.0, 0.0),
        (120.0, 0.0),
        (60.0, 40.0),
        (60.0, 60.0),
        (0.0, 100.0),
    ] {
        let pages = report(&title(header, footer), 3, page(100.0), &[]);
        let records: Vec<_> = pages.iter().map(Page::records).collect();
        assert_eq!(records, [vec![], vec![1, 2], vec![3]], "{header} {footer}");
        let tops: Vec<_> = pages[1].parts.iter().map(|p| (p.y, p.height)).collect();
        let want = [
            (0.0, 10.0),
            (10.0, 20.0),
            (30.0, 30.0),
            (60.0, 30.0),
            (90.0, 10.0),
        ];
        assert_eq!(tops, want, "{header} {footer}");
    }
    for (header, footer) in [(85.0, 0.0), (40.0, 45.0)] {
        let pages = report(&title(header, footer), 3, page(100.0), &[]);
        let parts = pages.iter().flat_map(|p| &p.parts);
        let summary = parts.filter(|p| p.placed == Placed::LeadingGrandSummary);
        let cut: Vec<_> = summary.map(|p| (p.from, p.height)).collect();
        assert_eq!(cut, [(0.0, 15.0), (15.0, 5.0)], "{header} {footer}");
    }
    // In columns too.
    let columns = PageSetup {
        columns: 2,
        down: true,
        ..page(100.0)
    };
    let pages = report(&title(100.0, 0.0), 3, columns, &[]);
    assert_eq!(cells(&pages[1]), [(1, 0, 30.0), (2, 0, 60.0), (3, 1, 10.0)]);
    // A header that leaves no room on any page: a record on each, over it.
    let full = [
        ReportPart::new(PartKind::Header, 100.0),
        ReportPart::new(PartKind::Body, 30.0),
    ];
    let pages = report(&full, 2, page(100.0), &[]);
    let records: Vec<_> = pages.iter().map(Page::records).collect();
    assert_eq!(records, [vec![1], vec![2]]);
}
