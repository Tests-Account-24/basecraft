//! PRN-01 v1.3 §2.6 (PR01–PR07) and LAY-01 v1.4 §2.6 (P01): layout `PP`
//! with every part type, on the 50 records of `fnd` (`g` = `Div ( id ;
//! 10 )`) sorted by `g`, then `t`.
//!
//! The spec gives the records' order only where its vectors show it: in
//! group 0, 5 (`t` empty), 2 and 8 (`a`), 1 and 7 (`b`); the last record
//! of each group is 9, 15, 27, 33, 57, 63 (PR06). The other `t` values
//! here only keep that order. Part heights are not given: 30 points each
//! in `r1`, 10 in `r2` so that only the options break pages.
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmfind::sort::{FoundSet, Order, SortKey, SortSpec, SortState};
use fmfind::{FieldType, Language, MemTable, RecordId};
use fmstore::layouts::{
    PART_BODY, PART_FOOTER, PART_HEADER, PART_LEADING_SUMMARY, PART_SUB_SUMMARY_ABOVE,
    PART_SUB_SUMMARY_BELOW, PART_TITLE_FOOTER, PART_TITLE_HEADER, PART_TOP_NAVIGATION,
    PART_TRAILING_SUMMARY, Part,
};
use fmstore::paginate::{PageSetup, PartKind, Placed, ReportPart, paginate, report_parts};
use fmstore::scripts::FieldRef;

/// `t` of record `id` (module notes).
fn t_of(id: u64) -> &'static str {
    match id {
        2 | 8 => "a",
        1 | 7 => "b",
        3 | 4 | 6 => "c",
        9 | 15 | 27 | 33 | 57 | 63 => "z",
        _ => "",
    }
}

/// The table and the found set sorted by `g`, then `t`.
fn data() -> (MemTable, FoundSet) {
    let mut mt = MemTable::new(fmlocale::fr_fr());
    mt.add_field("g", FieldType::Number, Language::French);
    mt.add_field("t", FieldType::Text, Language::French);
    let ids: Vec<u64> = (1..=33).chain(52..=68).collect();
    for &id in &ids {
        let g = (id / 10).to_string();
        mt.add_record(id, &[("g", &g), ("t", t_of(id))]);
    }
    let mut sorted = ids;
    sorted.sort_by_key(|&id| (id / 10, t_of(id), id));
    let mut found = FoundSet::new(sorted);
    found.state = SortState::Sorted;
    found.spec = Some(SortSpec::new(vec![
        SortKey::new("g", Order::Ascending),
        SortKey::new("t", Order::Ascending),
    ]));
    (mt, found)
}

/// Layout `PP`'s parts in layout order (the sub-summary by `t` above the
/// one by `g`), with `r2`'s options when `r2`.
fn parts(r2: bool) -> Vec<ReportPart> {
    let p = |kind| ReportPart::new(kind, if r2 { 10.0 } else { 30.0 });
    let opt = |kind, options, every| ReportPart {
        options,
        every,
        ..p(kind)
    };
    vec![
        p(PartKind::Other(PART_TOP_NAVIGATION)),
        p(PartKind::TitleHeader),
        p(PartKind::Header),
        p(PartKind::LeadingGrandSummary),
        p(PartKind::LeadingSubSummary("t".into())),
        opt(
            PartKind::LeadingSubSummary("g".into()),
            if r2 { 4 } else { 0 },
            0,
        ),
        opt(
            PartKind::Body,
            if r2 { 2 } else { 0 },
            if r2 { 5 } else { 0 },
        ),
        opt(
            PartKind::TrailingSubSummary("g".into()),
            if r2 { 320 } else { 0 },
            0,
        ),
        p(PartKind::GrandSummary),
        p(PartKind::Footer),
        p(PartKind::TitleFooter),
    ]
}

/// A page's parts as the PDF texts of PR01–PR04 name them.
fn names(p: &fmstore::paginate::Page) -> Vec<String> {
    p.parts
        .iter()
        .map(|x| match &x.placed {
            Placed::TitleHeader => "TH".into(),
            Placed::Header => "H".into(),
            Placed::LeadingGrandSummary => "LG".into(),
            Placed::Body(r) => format!("B {r}"),
            Placed::SubSummary {
                field,
                record,
                leading: true,
            } => format!("S{} {record}", field.to_uppercase()),
            Placed::SubSummary { record, .. } => format!("TS {record}"),
            Placed::GrandSummary => "F".into(),
            Placed::Footer => "TF".into(),
            Placed::TitleFooter => "XF".into(),
        })
        .collect()
}

#[test]
fn prn01_v13_vectors() {
    let mut t = Tally::default();
    let (mt, found) = data();
    let setup = PageSetup::default();

    // P01 / PR07: part types and options as stored, read back.
    let f = FieldRef {
        occurrence: 1,
        field: 1,
    };
    let by = |p: Part| p.with_sort_field(f).unwrap_or_else(|| panic!("sort field"));
    let stored = [
        Part::new(PART_TOP_NAVIGATION, 0.0, 10.0),
        Part::new(PART_TITLE_HEADER, 10.0, 10.0),
        Part::new(PART_HEADER, 20.0, 10.0),
        Part::new(PART_LEADING_SUMMARY, 30.0, 10.0),
        by(Part::new(PART_SUB_SUMMARY_ABOVE, 40.0, 10.0).with_options(1)),
        by(Part::new(PART_SUB_SUMMARY_ABOVE, 50.0, 10.0).with_options(4)),
        Part::new(PART_BODY, 60.0, 10.0)
            .with_options(2)
            .with_every(5),
        by(Part::new(PART_SUB_SUMMARY_BELOW, 70.0, 10.0).with_options(320)),
        Part::new(PART_TRAILING_SUMMARY, 80.0, 10.0),
        Part::new(PART_FOOTER, 90.0, 10.0),
        Part::new(PART_TITLE_FOOTER, 100.0, 10.0),
    ];
    let types: Vec<u64> = stored.iter().filter_map(Part::kind).collect();
    t.check(
        "P01 types 12 0 1 2 3 3 4 5 6 7 8",
        types == [12, 0, 1, 2, 3, 3, 4, 5, 6, 7, 8],
        || format!("{types:?}"),
    );
    let rp = report_parts(&stored, |_| Some("g".into()));
    let kinds: Vec<PartKind> = rp.iter().map(|p| p.kind.clone()).collect();
    t.check(
        "P01 title header 0, title footer 8, leading grand 2",
        kinds[1] == PartKind::TitleHeader
            && kinds[3] == PartKind::LeadingGrandSummary
            && kinds[10] == PartKind::TitleFooter
            && kinds[0] == PartKind::Other(12),
        || format!("{kinds:?}"),
    );
    let opts: Vec<(u64, u64)> = rp.iter().map(|p| (p.options, p.every)).collect();
    t.check(
        "PR07 options 1, 4, 2 + n = 5 in field 3, 320",
        opts[4..8] == [(1, 0), (4, 0), (2, 5), (320, 0)]
            && rp[4].page_break_before()
            && rp[5].restarts_page_numbers()
            && rp[6].break_after() == Some(5)
            && !rp[7].page_break_before()
            && rp[7].break_after().is_none(),
        || format!("{opts:?}"),
    );

    // r1: no options.
    let pages = paginate(&parts(false), &mt, &found, &setup);
    let p1 = names(&pages[0]);
    t.check(
        "PR01 page 1: TH LG SG 5 ST 5 B 5 ST 2 B 2 B 8 ST 1 (no H)",
        p1[..9]
            == [
                "TH", "LG", "SG 5", "ST 5", "B 5", "ST 2", "B 2", "B 8", "ST 1",
            ],
        || format!("{p1:?}"),
    );
    t.check(
        "PR01/§2.6 title footer in the footer's place on page 1",
        p1.last().map(String::as_str) == Some("XF") && !p1.iter().any(|x| x == "TF" || x == "H"),
        || format!("{p1:?}"),
    );
    let rest_ok = pages[1..].iter().all(|p| {
        let n = names(p);
        n.first().map(String::as_str) == Some("H")
            && n.last().map(String::as_str) == Some("TF")
            && !n.iter().any(|x| x == "TH" || x == "XF" || x == "LG")
    });
    t.check("PR02 later pages: H … TF", rest_ok, || {
        format!("{:?}", pages.iter().map(names).collect::<Vec<_>>())
    });
    let last = pages.last().map(names).unwrap_or_default();
    t.check(
        "PR02 last page ends TS 63 F TF",
        last.ends_with(&["TS 63".into(), "F".into(), "TF".into()]),
        || format!("{last:?}"),
    );
    let ts: Vec<String> = pages
        .iter()
        .flat_map(names)
        .filter(|x| x.starts_with("TS"))
        .collect();
    t.check(
        "PR06 trailing sub-summaries show the group's last record",
        ts == ["TS 9", "TS 15", "TS 27", "TS 33", "TS 57", "TS 63"],
        || format!("{ts:?}"),
    );
    let lg = pages
        .iter()
        .flat_map(|p| &p.parts)
        .filter(|x| x.placed == Placed::LeadingGrandSummary)
        .count();
    t.check("§2.6 leading grand summary once", lg == 1, || {
        lg.to_string()
    });
    let numbers: Vec<usize> = pages.iter().map(|p| p.printed).collect();
    t.check(
        "r1 printed numbers 1…n",
        numbers.iter().copied().eq(1..=pages.len()),
        || format!("{numbers:?}"),
    );

    // r2: body break after 5, sub-summary by g restarts the numbers.
    let pages = paginate(&parts(true), &mt, &found, &setup);
    let p1 = names(&pages[0]);
    let want = [
        "TH", "LG", "SG 5", "ST 5", "B 5", "ST 2", "B 2", "B 8", "ST 1", "B 1", "B 7", "XF",
    ];
    t.check("PR03 r2 page 1", p1 == want, || format!("{p1:?}"));
    let per: Vec<usize> = pages.iter().map(|p| p.records().len()).collect();
    t.check(
        "PR04 5 records on pages 1–10, 11 pages",
        per == [5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 0],
        || format!("{per:?}"),
    );
    let p11 = pages.last().map(names).unwrap_or_default();
    t.check(
        "PR04 page 11: H TS 63 F TF",
        p11 == ["H", "TS 63", "F", "TF"],
        || format!("{p11:?}"),
    );
    let printed: Vec<usize> = pages.iter().map(|p| p.printed).collect();
    t.check(
        "PR05 printed 1 1 1 2 1 2 1 1 2 1 2",
        printed == [1, 1, 1, 2, 1, 2, 1, 1, 2, 1, 2],
        || format!("{printed:?}"),
    );
    let places: Vec<usize> = pages.iter().map(|p| p.number).collect();
    t.check(
        "PG01 page places 1…11 (Get ( PageNumber ) in preview)",
        places.iter().copied().eq(1..=11),
        || format!("{places:?}"),
    );

    // An empty title footer still replaces the footer on page 1.
    let mut no_title = parts(false);
    no_title.retain(|p| p.kind != PartKind::TitleHeader);
    let pages = paginate(&no_title, &mt, &found, &setup);
    let p1 = names(&pages[0]);
    t.check(
        "no title header: page 1 starts H LG",
        p1[..2] == ["H", "LG"],
        || format!("{p1:?}"),
    );

    // Unsorted: no sub-summary.
    let unsorted = FoundSet::new(found.records.clone());
    let pages = paginate(&parts(false), &mt, &unsorted, &setup);
    let subs = pages
        .iter()
        .flat_map(names)
        .filter(|x| x.starts_with('S') || x.starts_with("TS"))
        .count();
    t.check("unsorted: no sub-summary", subs == 0, || subs.to_string());
    let rec: Vec<RecordId> = pages.iter().flat_map(|p| p.records()).collect();
    t.check("50 records", rec.len() == 50, || rec.len().to_string());

    t.report("PRN-01 v1.3");
}
