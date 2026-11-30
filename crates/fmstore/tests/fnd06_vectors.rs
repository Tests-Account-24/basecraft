//! FND-06 §2.2: a summary field's options, key `09`. Every sample of the
//! table is decoded and encoded back byte for byte. A `…` of the spec is
//! taken as the matching bytes of `sTot`, the only complete sample.

#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmstore::fields::{
    DataType, FieldError, Kind, NewField, create_field, create_summary_field, read_fields,
};
use fmstore::header::Header;
use fmstore::options::{SummaryOp, SummaryOptions};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| ok(u8::from_str_radix(&s[i..i + 2], 16)))
        .collect()
}

/// The occurrence `D00001`.
const OCC: u32 = 1_065_089;
const MID: &str = "020100000000 0201070000000001";
const TAIL: &str = "020100005E01 0201000059190001";
const K_TAIL: &str = "0403D0000100 02010E0000000001";

type Want = (SummaryOp, [bool; 4], u32, Option<u32>, Option<u32>);

#[test]
fn fnd06_storage() {
    use SummaryOp::*;
    let mut t = Tally::default();
    let none = (None, None);
    let k = (Some(OCC), Some(14));
    let rows: Vec<(&str, String, Want)> = [
        (
            "sTot",
            format!("0100 {MID} {TAIL}"),
            Total,
            [false; 4],
            7,
            none,
        ),
        (
            "sRT",
            format!("0104 {MID} {TAIL}"),
            Total,
            [true, false, false, false],
            7,
            none,
        ),
        (
            "sAvg",
            format!("0200 {MID} {TAIL}"),
            Average,
            [false; 4],
            7,
            none,
        ),
        (
            "sWB",
            format!("0201 {MID} 020100000000 02010B0000000001"),
            Average,
            [false, false, true, false],
            7,
            (None, Some(11)),
        ),
        (
            "sCnt",
            format!("0300 {MID} {TAIL}"),
            Count,
            [false; 4],
            7,
            none,
        ),
        (
            "sRC",
            format!("0304 {MID} {TAIL}"),
            Count,
            [true, false, false, false],
            7,
            none,
        ),
        (
            "sMin",
            format!("0400 {MID} {TAIL}"),
            Minimum,
            [false; 4],
            7,
            none,
        ),
        (
            "sMax",
            format!("0500 {MID} {TAIL}"),
            Maximum,
            [false; 4],
            7,
            none,
        ),
        (
            "sSD",
            format!("0600 {MID} {TAIL}"),
            StdDev,
            [false; 4],
            7,
            none,
        ),
        (
            "sSDP",
            format!("0601 {MID} {TAIL}"),
            StdDev,
            [false, false, true, false],
            7,
            none,
        ),
        (
            "sF1",
            format!("0700 {MID} {TAIL}"),
            Fraction,
            [false; 4],
            7,
            none,
        ),
        (
            "sG3",
            format!("0701 {MID} 0403D000017F 02010E0000000001"),
            Fraction,
            [false, false, true, false],
            7,
            k,
        ),
        (
            "sRR",
            format!("0114 {MID} {K_TAIL}"),
            Total,
            [true, true, false, false],
            7,
            k,
        ),
        (
            "sCR",
            format!("0314 {MID} {K_TAIL}"),
            Count,
            [true, true, false, false],
            7,
            k,
        ),
        (
            "sL",
            format!("0900 020100000000 0201060000000001 {TAIL}"),
            List,
            [false; 4],
            6,
            none,
        ),
        (
            "sPT",
            format!("0100 020100000000 02010F0000000001 {TAIL}"),
            Total,
            [false; 4],
            15,
            none,
        ),
        (
            "sPI",
            format!("0102 020100000000 02010F0000000001 {TAIL}"),
            Total,
            [false, false, false, true],
            15,
            none,
        ),
        (
            "sPC",
            format!("0302 020100000000 02010F0000000001 {TAIL}"),
            Count,
            [false, false, false, true],
            15,
            none,
        ),
        (
            "stale k",
            format!("0100 {MID} {K_TAIL}"),
            Total,
            [false; 4],
            7,
            k,
        ),
    ]
    .into_iter()
    .map(|(n, h, op, bits, f, (o, s))| (n, h, (op, bits, f, o, s)))
    .collect();
    for (name, h, want) in &rows {
        let b = hex(h);
        let Some(s) = SummaryOptions::parse(&b) else {
            t.check(name, false, || "not parsed".into());
            continue;
        };
        let got: Want = (
            s.operation,
            [s.running, s.restart, s.variant, s.individual],
            s.field,
            s.occurrence,
            s.second,
        );
        t.check(&format!("{name} decode"), got == *want, || {
            format!("{got:?}")
        });
        t.check(
            &format!("{name} round trip"),
            s.bytes()[..] == b[..],
            || format!("{:02X?}", s.bytes()),
        );
    }

    // A new one, built field by field, is sRR exactly (no leftovers).
    let mut n = SummaryOptions::new(Total, 7);
    n.running = true;
    n.restart = true;
    n.occurrence = Some(OCC);
    n.second = Some(14);
    let want = hex(&format!("0114 {MID} {K_TAIL}"));
    t.check("new sRR", n.bytes()[..] == want[..], || {
        format!("{:02X?}", n.bytes())
    });
    let n = SummaryOptions::new(Total, 7);
    let want = hex(&format!("0100 {MID} 020100000000 0201000000000001"));
    t.check("new sTot", n.bytes()[..] == want[..], || {
        format!("{:02X?}", n.bytes())
    });
    // Dropping the second field of sRR: `02 01 00 00`, leftovers, `00 01`.
    let mut d = ok(SummaryOptions::parse(&hex(&format!("0114 {MID} {K_TAIL}"))).ok_or(()));
    d.second = None;
    d.occurrence = None;
    d.restart = false;
    let want = hex(&format!("0104 {MID} 020100000100 0201000000000001"));
    t.check("drop k", d.bytes()[..] == want[..], || {
        format!("{:02X?}", d.bytes())
    });
    t.check(
        "unknown op",
        SummaryOptions::parse(&hex(&format!("0800 {MID} {TAIL}"))).is_none(),
        String::new,
    );
    t.check(
        "short",
        SummaryOptions::parse(&[1, 0]).is_none(),
        String::new,
    );

    // Creating summary fields.
    let lay = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], lay));
    let tid = ok(create_table(&mut f, "fnd", WHO, lay)).id;
    let (nid, _) = ok(create_field(
        &mut f,
        tid,
        "n",
        &NewField::standard(DataType::Number),
        WHO,
        lay,
    ));
    let (kid, _) = ok(create_field(
        &mut f,
        tid,
        "k",
        &NewField::standard(DataType::Number),
        WHO,
        lay,
    ));
    let mut rr = SummaryOptions::new(Total, nid);
    rr.running = true;
    rr.restart = true;
    rr.second = Some(kid);
    let (sid, _) = ok(create_summary_field(&mut f, tid, "sRR", &rr, WHO, lay));
    let (lid, _) = ok(create_summary_field(
        &mut f,
        tid,
        "sL",
        &SummaryOptions::new(List, nid),
        WHO,
        lay,
    ));
    let c = ok(read_fields(&f, tid));
    let s = &c.fields[&sid];
    let def = s
        .definition
        .map(|d| (d.kind(), d.data_type(), d.repetitions(), d.0[7]));
    t.check(
        "create: definition",
        def == Some((Some(Kind::Summary), Some(DataType::Number), 1, 0x18)),
        || format!("{def:?}"),
    );
    t.check(
        "create: 09",
        s.summary.map(|s| s.bytes()) == Some(rr.bytes()),
        || format!("{:?}", s.summary),
    );
    let l = c.fields[&lid].definition.map(|d| d.0[..2].to_vec());
    t.check("create: List is text", l == Some(vec![3, 1]), || {
        format!("{l:?}")
    });
    let fs = rr.to_find(&c);
    let want = fmfind::summary::Summary {
        operation: fmfind::summary::Operation::Total,
        field: "n".into(),
        running: true,
        restart: true,
        variant: false,
        individual: false,
        second: Some("k".into()),
    };
    t.check("to_find", fs.as_ref() == Some(&want), || format!("{fs:?}"));
    let bad = create_summary_field(&mut f, tid, "sX", &SummaryOptions::new(Total, 99), WHO, lay);
    t.check(
        "create: missing field",
        bad == Err(FieldError::NotFound(99)),
        || format!("{bad:?}"),
    );

    t.report("FND-06 §2.2");
    assert!(t.fail.is_empty(), "{:?}", t.fail);
}
