//! PRN-01 v1.7 §2.7 (PR14): no text line is split between two pages; the
//! cut is raised to the top of the highest line crossing the page's
//! printable bottom, across the part's texts.
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmfind::sort::FoundSet;
use fmfind::{FieldType, Language, MemTable};
use fmstore::paginate::{PageSetup, PartKind, Placed, PlacedPart, ReportPart, paginate_lines};

/// `n` lines `h` tall from `top`.
fn text(top: f64, h: f64, n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|k| (top + h * k as f64, top + h * (k + 1) as f64))
        .collect()
}

/// The body pieces of a one-record report: header 100, body 400 with
/// option 64, 105 points of room per page.
fn pieces(lines: &[(f64, f64)]) -> Vec<PlacedPart> {
    let mut mt = MemTable::new(fmlocale::fr_fr());
    mt.add_field("t", FieldType::Text, Language::French);
    mt.add_record(1, &[("t", "x")]);
    let parts = [
        ReportPart::new(PartKind::Header, 100.0),
        ReportPart {
            options: 64,
            ..ReportPart::new(PartKind::Body, 400.0)
        },
    ];
    let setup = PageSetup {
        width: 595.0,
        height: 205.0,
        margin: 0.0,
        ..PageSetup::default()
    };
    let pages = paginate_lines(&parts, &mt, &FoundSet::new(vec![1]), &setup, &|p| {
        if *p == Placed::Body(1) {
            lines.to_vec()
        } else {
            Vec::new()
        }
    });
    pages
        .into_iter()
        .flat_map(|p| p.parts)
        .filter(|p| p.placed == Placed::Body(1))
        .collect()
}

#[test]
fn prn01_v17_vectors() {
    let mut t = Tally::default();

    // PR13 without `G`: L01…L20, 18-point lines from 10; the page bottom
    // (105) falls inside L06 (100–118): the cut is raised to its top.
    let l = text(10.0, 18.0, 20);
    let p = pieces(&l);
    t.check(
        "PR13 the cut raised to L06's top",
        p.first()
            .is_some_and(|x| x.height == 100.0 && x.clip == 105.0)
            && p.get(1).is_some_and(|x| x.from == 100.0),
        || format!("{p:?}"),
    );

    // PR14: `G01…G12` 9 points lower; the page bottom falls inside G05
    // (91–109): the cut is G05's top, L05 (82–100) stays on page 1 and
    // L06 starts 9 points below the top of the free area on page 2.
    let mut lg = l.clone();
    lg.extend(text(19.0, 18.0, 12));
    let p = pieces(&lg);
    let first = p.first();
    let rest = p.get(1);
    t.check(
        "PR14 cut at G05's top, page 1 clipped at the page bottom",
        first.is_some_and(|x| x.from == 0.0 && x.height == 91.0 && x.clip == 105.0),
        || format!("{p:?}"),
    );
    t.check(
        "PR14 page 2 starts with G05 at the top, L06 9 points lower",
        // G05 (91) at the free area's top (100), L06 (100) at 109.
        rest.is_some_and(|x| x.from == 91.0 && x.y == 100.0),
        || format!("{p:?}"),
    );
    // No line split: each line fits the clip of the piece holding its top.
    let whole = lg.iter().all(|&(a, b)| {
        p.iter()
            .find(|x| x.from <= a && a < x.from + x.height)
            .is_some_and(|x| b <= x.from + x.clip)
    });
    t.check("PR14 no line split", whole && p.len() > 2, || {
        format!("{p:?}")
    });

    // 🔸 Different heights: a 30-point line from 80 (80–110) crossing the
    // bottom raises the cut to its top, above the 18-point ones.
    let mut big = l.clone();
    big.push((80.0, 110.0));
    let p = pieces(&big);
    t.check(
        "PR14 a taller line raises the cut the same way",
        p.first().is_some_and(|x| x.height == 80.0) && p.get(1).is_some_and(|x| x.from == 80.0),
        || format!("{p:?}"),
    );

    t.report("PRN-01 v1.7");
}
