//! Ranges in braces in the parts of a date or a time, as FileMaker Pro
//! 26.0.1 on a Mac finds them, in a file whose dates start with the day.

#![allow(clippy::unwrap_used)]

use fmfind::{FieldType, Language, MemTable, Request, Scope, Table, find};

/// The values of a field of type `ty` that `criterion` finds on the first of
/// January 2027, or the error's number.
fn found<'a>(ty: FieldType, values: &[&'a str], criterion: &str) -> Result<Vec<&'a str>, u16> {
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("f", ty, Language::Default);
    for (id, v) in (0..).zip(values) {
        t.add_record(id, &[("f", v)]);
    }
    let request = Request {
        omit: false,
        criteria: vec![("f".into(), criterion.into())],
    };
    let today = cal15::cal::serial(2027, 1, 1);
    let _ = t.records();
    find(&t, &[request], Scope::New, today)
        .map(|ids| ids.into_iter().map(|id| values[id as usize]).collect())
        .map_err(|e| e.code())
}

const DAYS: [&str; 12] = [
    "01/01/1999",
    "03/02/1999",
    "31/12/2018",
    "01/01/2019",
    "05/03/2019",
    "12/01/2020",
    "03/03/2020",
    "07/04/2021",
    "15/05/2021",
    "01/01/2027",
    "05/03/2027",
    "19/12/2027",
];

#[test]
fn a_range_in_a_part_of_a_date() {
    let found = |c| found(FieldType::Date, &DAYS, c);
    for c in [
        "*/*/{2019...2021}",
        "*/*/{19...21}",
        "{2019...2021}",
        "*/{2019...2021}",
    ] {
        assert_eq!(found(c).unwrap(), DAYS[3..9], "{c}");
    }
    for c in [
        "{1...5}/*/*",
        "{1..5}/*/*",
        "{1…5}/*/*",
        "{01...05}/*/*",
        "{...5}/*/*",
        "{1...5}.*.*",
    ] {
        assert_eq!(
            found(c).unwrap(),
            [
                "01/01/1999",
                "03/02/1999",
                "01/01/2019",
                "05/03/2019",
                "03/03/2020",
                "01/01/2027",
                "05/03/2027",
            ],
            "{c}"
        );
    }
    assert_eq!(found("{5...7}/{1...4}/2021").unwrap(), ["07/04/2021"]);
    assert_eq!(found("*/*/{2021...}").unwrap(), DAYS[7..]);
    assert_eq!(found("{...2018}").unwrap(), DAYS[..3]);
    assert_eq!(found("{...}/*/*").unwrap(), DAYS);
    // Months and a year.
    assert_eq!(found("{1...3}/2020").unwrap(), ["12/01/2020", "03/03/2020"]);
    assert_eq!(
        found("1/{2019...2021}").unwrap(),
        ["01/01/2019", "12/01/2020"]
    );
    // Without a year, this one.
    for c in [
        "*/{1...3}",
        "{1...5}/*",
        "{1...5}/{1...3}",
        "{1...3}",
        "{...5}",
    ] {
        assert_eq!(found(c).unwrap(), ["01/01/2027", "05/03/2027"], "{c}");
    }
    assert_eq!(found("3").unwrap(), ["05/03/2027"]);
    // The wrong way round.
    assert_eq!(found("{7...1}/*/*"), Err(401));
}

#[test]
fn refused_ranges_in_dates() {
    for c in [
        "{5}/*/*",
        "{}/*/*",
        "{1 ... 5}/*/*",
        "{1-5}/*/*",
        "{1...*}/*/*",
        "{1.....5}/*/*",
        "{1...3...5}/*/*",
        "{1...5/*/*",
        "1...5}/*/*",
        "1{0...5}/*/*",
        "{0...5}/*/*",
        "{1...40}/*/*",
        "{001...005}/*/*",
        "*/{1...13}/*",
        "{2019...2021}/*/*",
        "{1...5}/{19...21}",
        "{19...21}",
        "{1/1/2020...5/1/2020}",
        "40/*/*",
        "*/13/*",
    ] {
        assert_eq!(found(FieldType::Date, &DAYS, c), Err(400), "{c}");
    }
}

#[test]
fn a_range_in_a_part_of_a_time() {
    const TIMES: [&str; 7] = [
        "0:15:00", "7:59:59", "8:00:00", "8:30:20", "9:45:10", "10:30:00", "23:59:59",
    ];
    let found = |c| found(FieldType::Time, &TIMES, c);
    for c in ["{8...10}:*:*", "{8...10}:*", "{8...10}"] {
        assert_eq!(found(c).unwrap(), TIMES[2..6], "{c}");
    }
    assert_eq!(found("{8...}:*:*").unwrap(), TIMES[2..]);
    assert_eq!(found("{8...10}:30").unwrap(), ["8:30:20", "10:30:00"]);
    assert_eq!(found("*:*:{10...20}").unwrap(), ["8:30:20", "9:45:10"]);
    assert_eq!(found("{10...8}:*:*"), Err(401));
    for c in ["*:{0...75}:*", "{8...10}:", "{8...10}:*:*:*", "*:60:*"] {
        assert_eq!(found(c), Err(400), "{c}");
    }
}

/// The date's parts, then the time's.
#[test]
fn parts_of_a_timestamp() {
    const STAMPS: [&str; 6] = [
        "05/03/2019 09:00:10",
        "12/01/2020 08:00:00",
        "03/03/2020 08:30:20",
        "19/12/2020 17:59:00",
        "01/01/2027 08:15:00",
        "05/03/2027 23:59:59",
    ];
    let found = |c| found(FieldType::Timestamp, &STAMPS, c);
    for c in ["*/*/{2019...2021}", "{2019...2021}", "{2019...2021} *"] {
        assert_eq!(found(c).unwrap(), STAMPS[..4], "{c}");
    }
    for c in [
        "*/*/2020 {8...10}:*:*",
        "*/*/2020 8:*",
        "*/2020 8",
        "{1...3}/2020",
    ] {
        assert_eq!(found(c).unwrap(), STAMPS[1..3], "{c}");
    }
    assert_eq!(
        found("*/*/2020 *:{15...45}:*").unwrap(),
        ["03/03/2020 08:30:20"]
    );
    assert_eq!(found("* 8:*:*").unwrap(), ["01/01/2027 08:15:00"]);
    // A time alone finds nothing.
    for c in ["{8...10}:*:*", "{1...5}"] {
        assert_eq!(found(c), Err(401), "{c}");
    }
}
