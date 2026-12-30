//! PRN-01 v1.8 §2.7: the band between a raised cut and the page bottom
//! is drawn on both pages (PR17); a part that can never fit is cut across
//! pages even without « Autoriser le chevauchement » (PR18).
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmfind::sort::FoundSet;
use fmfind::{FieldType, Language, MemTable};
use fmstore::paginate::{Page, PageSetup, PartKind, Placed, ReportPart, paginate_lines};

/// `n` lines `h` tall from `top`.
fn text(top: f64, h: f64, n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|k| (top + h * k as f64, top + h * (k + 1) as f64))
        .collect()
}

/// Records `1..=n` over `parts` on a page `height` tall, no margins,
/// the body's text lines `lines`.
fn report(parts: &[ReportPart], n: u64, height: f64, lines: &[(f64, f64)]) -> Vec<Page> {
    let mut mt = MemTable::new(fmlocale::fr_fr());
    mt.add_field("t", FieldType::Text, Language::French);
    for r in 1..=n {
        mt.add_record(r, &[("t", "x")]);
    }
    let setup = PageSetup {
        width: 842.0,
        height,
        margin: 0.0,
        ..PageSetup::default()
    };
    let found = FoundSet::new((1..=n).collect());
    paginate_lines(parts, &mt, &found, &setup, &|p| match p {
        Placed::Body(_) => lines.to_vec(),
        _ => Vec::new(),
    })
}

/// Each page's body pieces of record `r`: (y, from, height).
fn body(pages: &[Page], r: u64) -> Vec<Vec<(f64, f64, f64)>> {
    pages
        .iter()
        .map(|p| {
            p.parts
                .iter()
                .filter(|x| x.placed == Placed::Body(r))
                .map(|x| (x.y, x.from, x.height))
                .collect()
        })
        .collect()
}

#[test]
fn prn01_v18_vectors() {
    let mut t = Tally::default();

    // PR17: the PR14 layout (`L` lines 18 pt from 10, `G` 9 pt lower),
    // header 100, body 400 with option 64, 105 points of room: the cut
    // is raised to G05's top (91); page 1 is clipped at the printable
    // bottom (105), page 2 starts at the raised cut.
    let mut lines = text(10.0, 18.0, 20);
    lines.extend(text(19.0, 18.0, 12));
    let parts = [
        ReportPart::new(PartKind::Header, 100.0),
        ReportPart {
            options: 64,
            ..ReportPart::new(PartKind::Body, 400.0)
        },
    ];
    let pages = report(&parts, 1, 205.0, &lines);
    let p: Vec<_> = pages
        .iter()
        .flat_map(|p| p.parts.iter())
        .filter(|x| x.placed == Placed::Body(1))
        .collect();
    t.check(
        "PR17 page 1 clipped at the printable bottom, page 2 from the raised cut",
        p.first()
            .is_some_and(|x| x.from == 0.0 && x.height == 91.0 && x.clip == 105.0)
            && p.get(1).is_some_and(|x| x.from == 91.0 && x.y == 100.0),
        || format!("{p:?}"),
    );
    // A filled box from 80 to 120 crosses the band 91–105: it reaches
    // into both pieces' clips, so its fill and sides show there twice.
    let band = |x: &&&fmstore::paginate::PlacedPart| x.from < 105.0 && x.from + x.clip > 91.0;
    t.check(
        "PR17 the band drawn on both pages",
        p.iter().take(2).filter(band).count() == 2
            && p.iter().take(2).all(|x| x.meets(80.0, 120.0, 400.0)),
        || format!("{p:?}"),
    );
    // Each line is written on the one page holding its top.
    let once = lines.iter().all(|&(top, _)| {
        p.iter()
            .filter(|x| x.from <= top && top < x.from + x.height)
            .count()
            == 1
    });
    t.check("PR17 no text line repeated", once, || format!("{p:?}"));

    // PR18: landscape A4, 571 points inside the margins, header 110 (461
    // free), body 528 without option 64; a leading grand summary of 60
    // before it. The record moves whole to page 2, is cut there at the
    // page bottom, and its rest continues under page 3's header.
    let parts = [
        ReportPart::new(PartKind::Header, 110.0),
        ReportPart::new(PartKind::LeadingGrandSummary, 60.0),
        ReportPart::new(PartKind::Body, 528.0),
    ];
    let pages = report(&parts, 2, 571.0, &[]);
    let b1 = body(&pages, 1);
    t.check(
        "PR18 page 1: header and the summary only",
        pages.first().is_some_and(|p| {
            p.parts.len() == 2 && p.parts[1].placed == Placed::LeadingGrandSummary
        }),
        || format!("{:?}", pages.first()),
    );
    t.check(
        "PR18 cut on a new page, the rest under the next header",
        b1.get(1) == Some(&vec![(110.0, 0.0, 461.0)])
            && b1.get(2) == Some(&vec![(110.0, 461.0, 67.0)]),
        || format!("{b1:?}"),
    );
    let inside = |pages: &[Page]| {
        pages
            .iter()
            .flat_map(|p| p.parts.iter())
            .all(|x| x.y + x.clip <= 571.0)
    };
    t.check(
        "PR18 nothing past the printable bottom",
        inside(&pages) && body(&pages, 2).get(3).is_some_and(|v| v.len() == 1),
        || format!("{pages:?}"),
    );

    // 🔸 A part taller than the whole printable area (1200 > 571): the
    // same rule, cut on every page under the header.
    let parts = [
        ReportPart::new(PartKind::Header, 110.0),
        ReportPart::new(PartKind::Body, 1200.0),
    ];
    let pages = report(&parts, 1, 571.0, &[]);
    let pieces: Vec<f64> = body(&pages, 1).iter().flatten().map(|x| x.2).collect();
    t.check(
        "PR18 a part taller than the page cut the same way",
        pieces == [461.0, 461.0, 278.0] && inside(&pages),
        || format!("{pieces:?}"),
    );

    t.report("PRN-01 v1.8");
}
