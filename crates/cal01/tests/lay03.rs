//! LAY-03 v1.0: the §2 tables (every value × every format) and the §3
//! vectors F01–F11, through [`cal01::display::display`] in fr-FR. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

use cal01::display::{
    DateFormat as D, FieldFormat, Negative, Notation, NumberFormat, NumberStyle as N, TimeFormat,
    TimeStyle as T, display,
};

fn loc() -> &'static cal01::LocaleElements {
    fmlocale::fr_fr()
}

fn num(style: N) -> FieldFormat {
    numf(NumberFormat {
        style,
        ..NumberFormat::default()
    })
}

fn numf(number: NumberFormat) -> FieldFormat {
    FieldFormat {
        number,
        ..FieldFormat::default()
    }
}

fn date(date: D) -> FieldFormat {
    FieldFormat {
        date,
        ..FieldFormat::default()
    }
}

fn time(style: T, twelve_hour: bool) -> FieldFormat {
    FieldFormat {
        time: TimeFormat {
            style,
            twelve_hour,
            ..TimeFormat::default()
        },
        ..FieldFormat::default()
    }
}

#[derive(Default)]
struct Tally {
    pass: usize,
    fails: Vec<String>,
}

impl Tally {
    fn is(&mut self, id: &str, stored: &str, ty: &str, f: &FieldFormat, want: &str) {
        let got = display(stored, ty, f, 2026, loc(), loc(), true);
        if got == want {
            self.pass += 1;
        } else {
            self.fails
                .push(format!("{id} [{stored}]: got {got:?}, want {want:?}"));
        }
    }
}

#[test]
fn lay03_vectors() {
    let mut t = Tally::default();

    // §2.2: ten values × seven number formats.
    let styles = [
        N::AsEntered,
        N::General,
        N::Boolean,
        N::Decimal,
        N::Currency,
        N::Percent,
        N::Scientific,
    ];
    let rows: [(&str, [&str; 7]); 10] = [
        ("1", ["1", "1", "Oui", "1", "1€", "100%", "1,0E+0"]),
        ("10", ["10", "10", "Oui", "10", "10€", "1000%", "1,0E+1"]),
        (
            "1,5",
            ["1,5", "1,5", "Oui", "1,5", "1,5€", "150%", "1,5E+0"],
        ),
        ("-3", ["-3", "-3", "Oui", "-3", "-3€", "-300%", "-3,0E+0"]),
        ("0", ["0", "0", "Non", "0", "0€", "0%", "0,0E+0"]),
        (
            "1000",
            ["1000", "1000", "Oui", "1000", "1000€", "100000%", "1,0E+3"],
        ),
        (
            "12,5",
            ["12,5", "12,5", "Oui", "12,5", "12,5€", "1250%", "1,25E+1"],
        ),
        (
            "-0,5",
            ["-0,5", "-0,5", "Oui", "-0,5", "-0,5€", "-50%", "-5,0E-1"],
        ),
        (
            "1,50",
            ["1,50", "1,50", "Oui", "1,5", "1,5€", "150%", "1,5E+0"],
        ),
        ("abc", ["abc", "abc", "", "", "", "", ""]),
    ];
    for (v, wants) in rows {
        for (s, w) in styles.iter().zip(wants) {
            t.is(&format!("2.2 {s:?}"), v, "Number", &num(*s), w);
        }
    }

    // §2.3: Décimal options.
    let dec = |decimals, negative, notation| {
        numf(NumberFormat {
            style: N::Decimal,
            decimals,
            negative,
            notation,
            symbol: "#".into(),
            ..NumberFormat::default()
        })
    };
    let d2 = dec(Some(2), Negative::Minus, Notation::None);
    t.is("2.3 fixed", "1", "Number", &d2, "1,00");
    t.is("2.3 fixed", "12,5", "Number", &d2, "12,50");
    let zero = numf(NumberFormat {
        style: N::Decimal,
        hide_zero: true,
        ..NumberFormat::default()
    });
    t.is("2.3 zero hidden", "0", "Number", &zero, "");
    let sep = numf(NumberFormat {
        style: N::Decimal,
        decimals: Some(2),
        thousands: true,
        ..NumberFormat::default()
    });
    t.is("2.3 thousands", "1000", "Number", &sep, "1\u{202F}000,00");
    let forms = [
        (Negative::Minus, "-3,00", "-0,50", "-3,00#"),
        (Negative::Parens, "(3,00)", "(0,50)", "(3,00#)"),
        (Negative::Trailing, "3,00-", "0,50-", "3,00#-"),
        (Negative::Angle, "<3,00>", "<0,50>", "<3,00#>"),
        (Negative::Cr, "3,00 CR", "0,50 CR", "3,00# CR"),
        (Negative::Triangle, "▲3,00", "▲0,50", "▲3,00#"),
    ];
    for (n, a, b, c) in forms {
        let id = format!("2.3 {n:?}");
        t.is(&id, "-3", "Number", &dec(Some(2), n, Notation::None), a);
        t.is(&id, "-0,5", "Number", &dec(Some(2), n, Notation::None), b);
        t.is(&id, "-3", "Number", &dec(Some(2), n, Notation::After), c);
    }
    t.is(
        "2.3 -1234#",
        "1",
        "Number",
        &dec(Some(2), Negative::Minus, Notation::After),
        "1,00#",
    );

    // §2.4: four dates × nine formats.
    let dfs = [
        D::AsEntered,
        D::Short2,
        D::Short4,
        D::AbbrevMonth,
        D::LongMonth,
        D::AbbrevWeekday,
        D::LongWeekday,
        D::SystemShort,
        D::SystemLong,
    ];
    let dates: [(&str, [&str; 9]); 4] = [
        (
            "15/01/2020",
            [
                "15/01/2020",
                "15/01/20",
                "15/01/2020",
                "15 janv. 2020",
                "15 janvier 2020",
                "mer. 15 janv. 2020",
                "mercredi 15 janvier 2020",
                "15/01/2020",
                "mercredi 15 janvier 2020",
            ],
        ),
        (
            "01/02/2020",
            [
                "01/02/2020",
                "01/02/20",
                "01/02/2020",
                "01 févr. 2020",
                "01 février 2020",
                "sam. 01 févr. 2020",
                "samedi 01 février 2020",
                "01/02/2020",
                "samedi 1 février 2020",
            ],
        ),
        (
            "09/03/2020",
            [
                "09/03/2020",
                "09/03/20",
                "09/03/2020",
                "09 mars 2020",
                "09 mars 2020",
                "lun. 09 mars 2020",
                "lundi 09 mars 2020",
                "09/03/2020",
                "lundi 9 mars 2020",
            ],
        ),
        (
            "05/05/2023",
            [
                "05/05/2023",
                "05/05/23",
                "05/05/2023",
                "05 mai 2023",
                "05 mai 2023",
                "ven. 05 mai 2023",
                "vendredi 05 mai 2023",
                "05/05/2023",
                "vendredi 5 mai 2023",
            ],
        ),
    ];
    for (v, wants) in dates {
        for (f, w) in dfs.iter().zip(wants) {
            t.is(&format!("2.4 {f:?}"), v, "Date", &date(*f), w);
        }
    }
    t.is("2.4 not a date", "abc", "Date", &date(D::LongMonth), "");

    // §2.5: four times × nine formats, then 12 hours.
    let tfs = [
        T::AsEntered,
        T::Hms,
        T::Hm,
        T::Ms,
        T::H,
        T::M,
        T::S,
        T::SystemShort,
        T::SystemLong,
    ];
    let times: [(&str, [&str; 9]); 4] = [
        (
            "08:30:00",
            [
                "08:30:00", "8:30:00", "8:30", "510:00", "8", "510", "30600", "08:30", "08:30:00",
            ],
        ),
        (
            "00:00:00",
            [
                "00:00:00", "0:00:00", "0:00", "00:00", "0", "00", "00", "00:00", "00:00:00",
            ],
        ),
        (
            "23:59:59",
            [
                "23:59:59", "23:59:59", "23:59", "1439:59", "23", "1439", "86399", "23:59",
                "23:59:59",
            ],
        ),
        (
            "25:00:00",
            [
                "25:00:00", "25:00:00", "25:00", "1500:00", "25", "1500", "90000", "01:00",
                "01:00:00",
            ],
        ),
    ];
    for (v, wants) in times {
        for (f, w) in tfs.iter().zip(wants) {
            t.is(&format!("2.5 {f:?}"), v, "Time", &time(*f, false), w);
        }
    }
    let h12 = time(T::Hms, true);
    t.is("2.5 12h", "00:00:00", "Time", &h12, "12:00:00");
    t.is("2.5 12h", "13:45:30", "Time", &h12, "1:45:30");
    t.is("2.5 12h", "25:00:00", "Time", &h12, "1:00:00");

    // §2.6: timestamps.
    let ts = FieldFormat {
        date: D::LongMonth,
        ..time(T::Hm, false)
    };
    t.is(
        "2.6",
        "15/01/2020 08:30:00",
        "Timestamp",
        &ts,
        "15 janvier 2020 8:30",
    );
    t.is(
        "2.6",
        "31/12/2019 00:00:00",
        "Timestamp",
        &ts,
        "31 décembre 2019 0:00",
    );

    // §3: F01–F11.
    let f03 = numf(NumberFormat {
        style: N::Decimal,
        decimals: Some(2),
        thousands: true,
        negative: Negative::Parens,
        ..NumberFormat::default()
    });
    let vectors: [(&str, &str, &str, FieldFormat, &str); 12] = [
        ("F01", "0", "Number", num(N::Boolean), "Non"),
        ("F02", "-3", "Number", num(N::Currency), "-3€"),
        ("F03", "1000", "Number", f03.clone(), "1\u{202F}000,00"),
        ("F03", "-0,5", "Number", f03, "(0,50)"),
        ("F04", "0", "Number", zero, ""),
        ("F05", "12,5", "Number", num(N::Scientific), "1,25E+1"),
        (
            "F06",
            "01/02/2020",
            "Date",
            date(D::AbbrevWeekday),
            "sam. 01 févr. 2020",
        ),
        (
            "F07",
            "01/02/2020",
            "Date",
            date(D::SystemLong),
            "samedi 1 février 2020",
        ),
        ("F08", "08:30:00", "Time", time(T::Ms, false), "510:00"),
        (
            "F09",
            "25:00:00",
            "Time",
            time(T::SystemShort, false),
            "01:00",
        ),
        ("F10", "13:45:30", "Time", time(T::Hms, true), "1:45:30"),
        (
            "F11",
            "15/01/2020 08:30:00",
            "Timestamp",
            ts,
            "15 janvier 2020 8:30",
        ),
    ];
    let mut f_pass = 0;
    for (id, v, ty, f, w) in &vectors {
        let before = t.fails.len();
        t.is(id, v, ty, f, w);
        f_pass += usize::from(t.fails.len() == before);
    }

    println!(
        "LAY-03: {} / {} checks pass (§3 F01–F11: {f_pass} / {})",
        t.pass,
        t.pass + t.fails.len(),
        vectors.len()
    );
    for f in &t.fails {
        println!("  FAIL {f}");
    }
    assert!(t.fails.is_empty(), "{:#?}", t.fails);
}

/// LAY-03 v1.2 §2.8.3–2.8.6 (V01–V32): records n = −1234,5 / 1234,5 / 0;
/// d = 2020-01-05 / 2020-11-25 / 2019-12-31; h = 8:05:03,25 / 0:05:03 /
/// 13:45:30. An empty want is a cell the spec leaves blank.
#[test]
fn lay03_v12_vectors() {
    use cal01::display::{DateOptions, Lead};
    let mut t = Tally::default();
    let ns = ["-1234,5", "1234,5", "0"];
    let n2 = |f: NumberFormat| {
        numf(NumberFormat {
            decimals: Some(2),
            ..f
        })
    };
    let objsep = NumberFormat {
        system_separators: false,
        thousands_sep: '.',
        decimal_sep: '_',
        ..NumberFormat::default()
    };
    let cur = |notation, negative| NumberFormat {
        style: N::Currency,
        notation,
        negative,
        ..NumberFormat::default()
    };
    let rows: Vec<(&str, FieldFormat, [&str; 3])> = vec![
        (
            "V01",
            n2(NumberFormat {
                style: N::Decimal,
                thousands: true,
                ..objsep.clone()
            }),
            ["-1.234_50", "1.234_50", "0_00"],
        ),
        (
            "V02",
            n2(NumberFormat {
                style: N::Decimal,
                thousands: true,
                ..NumberFormat::default()
            }),
            ["-1\u{202F}234,50", "1\u{202F}234,50", "0,00"],
        ),
        (
            "V03",
            n2(NumberFormat {
                style: N::Decimal,
                ..objsep
            }),
            ["-1234_50", "1234_50", "0_00"],
        ),
        (
            "V04",
            n2(cur(Notation::After, Negative::Minus)),
            ["-1234,50€", "1234,50€", "0,00€"],
        ),
        (
            "V05",
            n2(cur(Notation::SignSymbol, Negative::Minus)),
            ["-€1234,50", "€1234,50", "€0,00"],
        ),
        (
            "V06",
            n2(cur(Notation::SymbolSign, Negative::Minus)),
            ["€-1234,50", "€1234,50", "€0,00"],
        ),
        (
            "V07",
            n2(cur(Notation::After, Negative::Parens)),
            ["(1234,50€)", "", ""],
        ),
        (
            "V08",
            n2(cur(Notation::SymbolSign, Negative::Parens)),
            ["€(1234,50)", "€1234,50", "€0,00"],
        ),
        (
            "V09",
            numf(NumberFormat {
                style: N::Boolean,
                true_label: "VRAI".into(),
                false_label: "FAUX".into(),
                ..NumberFormat::default()
            }),
            ["VRAI", "VRAI", "FAUX"],
        ),
        (
            "V10 6",
            n2(NumberFormat {
                style: N::Decimal,
                negative: Negative::Absolute6,
                ..NumberFormat::default()
            }),
            ["1234,50", "1234,50", "0,00"],
        ),
        (
            "V10 7",
            n2(NumberFormat {
                style: N::Decimal,
                negative: Negative::Absolute7,
                ..NumberFormat::default()
            }),
            ["1234,50", "", ""],
        ),
        (
            "V11",
            n2(NumberFormat {
                style: N::Decimal,
                negative_color: true,
                color: [0xFF, 0, 0, 0],
                ..NumberFormat::default()
            }),
            ["-1234,50", "", ""],
        ),
    ];
    for (id, f, wants) in &rows {
        for (v, w) in ns.iter().zip(wants) {
            if !w.is_empty() {
                t.is(id, v, "Number", f, w);
            }
        }
    }

    // §2.8.4–2.8.5: dates.
    let ds = ["05/01/2020", "25/11/2020", "31/12/2019"];
    let df = |date, day_lead, month_lead| FieldFormat {
        date,
        date_opts: DateOptions {
            day_lead,
            month_lead,
            ..DateOptions::default()
        },
        ..FieldFormat::default()
    };
    let custom = |elements, seps: [&str; 5], day_lead| FieldFormat {
        date: D::Custom,
        date_opts: DateOptions {
            day_lead,
            elements,
            separators: seps.map(String::from),
            ..DateOptions::default()
        },
        ..FieldFormat::default()
    };
    let (no, sp, z) = (Lead::None, Lead::Space, Lead::Zero);
    let rows: Vec<(&str, FieldFormat, [&str; 3])> = vec![
        ("V13", df(D::Short2, no, no), ["5/1/20", "25/11/20", ""]),
        (
            "V14",
            df(D::Short2, sp, sp),
            [" 5/ 1/20", "25/11/20", "31/12/19"],
        ),
        ("V15", df(D::Short4, no, no), ["5/1/2020", "25/11/2020", ""]),
        (
            "V16",
            df(D::Short4, sp, sp),
            [" 5/ 1/2020", "25/11/2020", ""],
        ),
        (
            "V17",
            df(D::AbbrevMonth, no, no),
            ["5 janv. 2020", "25 nov. 2020", ""],
        ),
        (
            "V18",
            df(D::AbbrevWeekday, no, no),
            ["dim. 5 janv. 2020", "mer. 25 nov. 2020", ""],
        ),
        (
            "V19",
            df(D::LongWeekday, sp, sp),
            ["dimanche  5 janvier 2020", "mercredi 25 novembre 2020", ""],
        ),
        (
            "V20",
            custom([3, 1, 6, 8], ["", ", ", " ", " ", ""], no),
            ["dimanche, 5 janvier 2020", "mercredi, 25 novembre 2020", ""],
        ),
        (
            "V21",
            custom([1, 4, 7, 0], ["", "-", "-", "", ""], z),
            ["05-01-20", "25-11-20", "31-12-19"],
        ),
        (
            "V22",
            custom([9, 10, 2, 5], ["[", "|", "|", "|", "]"], z),
            [
                "[T1|1er trimestre|dim.|janv.]",
                "[T4|4ème trimestre|mer.|nov.]",
                "",
            ],
        ),
    ];
    for (id, f, wants) in &rows {
        for (v, w) in ds.iter().zip(wants) {
            if !w.is_empty() {
                t.is(id, v, "Date", f, w);
            }
        }
    }

    // §2.8.6: times.
    let hs = ["08:05:03,25", "00:05:03", "13:45:30"];
    let tf = |style, twelve_hour, hour_lead, minsec_lead, decimals| FieldFormat {
        number: NumberFormat {
            decimals,
            ..NumberFormat::default()
        },
        time: TimeFormat {
            style,
            twelve_hour,
            am: "AM".into(),
            pm: "PM".into(),
            hour_lead,
            minsec_lead,
            ..TimeFormat::default()
        },
        ..FieldFormat::default()
    };
    let rows: Vec<(&str, FieldFormat, [&str; 3])> = vec![
        (
            "V23",
            tf(T::Hms, true, no, z, None),
            ["8:05:03AM", "12:05:03AM", "1:45:30PM"],
        ),
        (
            "V24",
            tf(T::Hms, true, z, z, None),
            ["08:05:03AM", "12:05:03AM", "01:45:30PM"],
        ),
        (
            "V25",
            tf(T::Hms, true, sp, no, None),
            [" 8:5:3AM", "12:5:3AM", " 1:45:30PM"],
        ),
        (
            "hms spaces",
            tf(T::Hms, false, sp, sp, None),
            [" 8: 5: 3", " 0: 5: 3", "13:45:30"],
        ),
        (
            "hms",
            tf(T::Hms, false, no, z, None),
            ["8:05:03", "0:05:03", "13:45:30"],
        ),
        (
            "V26",
            tf(T::Hms, false, no, z, Some(2)),
            ["8:05:3,00", "0:05:3,00", "13:45:30,00"],
        ),
        (
            "12 h fixed",
            tf(T::Hms, true, no, z, Some(2)),
            ["8:05:3,00AM", "12:05:3,00AM", "1:45:30,00PM"],
        ),
        (
            "mmss",
            tf(T::Ms, false, no, z, None),
            ["485:03", "05:03", "825:30"],
        ),
        (
            "mmss fixed",
            tf(T::Ms, false, no, z, Some(3)),
            ["485:3,000", "05:3,000", "825:30,000"],
        ),
        (
            "as entered",
            tf(T::AsEntered, false, no, z, None),
            ["08:05:03,25", "00:05:03", "13:45:30"],
        ),
    ];
    for (id, f, wants) in &rows {
        for (v, w) in hs.iter().zip(wants) {
            t.is(id, v, "Time", f, w);
        }
    }

    println!(
        "LAY-03 v1.2: {} / {} checks pass",
        t.pass,
        t.pass + t.fails.len()
    );
    for f in &t.fails {
        println!("  FAIL {f}");
    }
    assert!(t.fails.is_empty(), "{:#?}", t.fails);
}

/// LAY-03 v1.3 §2.9 (V33, V35, V38–V40, V42) in fr-FR: n = 1500,5; h =
/// 8:05:03,99 / 13:45:30 / 0:05:03,456 / 23:59:59,5; ts = 05/01/2020
/// 8:05:03 / 25/11/2020 13:45:30,5 / 31/12/2019 0:00:00.
#[test]
fn lay03_v13_vectors() {
    use cal01::display::{DateOptions, Lead};
    let mut t = Tally::default();

    // §2.9.1 (V33): « Paramètres système » groups without `0002`.
    let sys = |style, notation| {
        numf(NumberFormat {
            style,
            notation,
            decimals: Some(2),
            system_separators: true,
            ..NumberFormat::default()
        })
    };
    let g = "1\u{202F}500,50";
    t.is(
        "V33 4008",
        "1500,5",
        "Number",
        &sys(N::Decimal, Notation::None),
        g,
    );
    let cur = sys(N::Currency, Notation::SignSymbol);
    t.is("V33 4A0C", "1500,5", "Number", &cur, "€1\u{202F}500,50");
    let mut obj = cur.clone();
    obj.number.system_separators = false;
    t.is("V33 0A0C", "1500,5", "Number", &obj, "€1500,50");
    // §2.9.2 (V35): the position bits do not move the `%`.
    for notation in [Notation::After, Notation::SignSymbol, Notation::SymbolSign] {
        let mut p = sys(N::Percent, notation);
        p.number.system_separators = false;
        t.is("V35", "-0,25", "Number", &p, "-25,00%");
    }

    // §2.9.5 (V38): 12 hours, `AM` / `PM`, appended to every format.
    let hs = ["08:05:03,99", "13:45:30", "00:05:03,456", "23:59:59,5"];
    let twelve = |style| FieldFormat {
        time: TimeFormat {
            style,
            twelve_hour: true,
            am: "AM".into(),
            pm: "PM".into(),
            ..TimeFormat::default()
        },
        ..FieldFormat::default()
    };
    for (style, wants) in [
        (T::Ms, ["485:03AM", "825:30PM", "05:03AM", "1439:59PM"]),
        (T::M, ["485AM", "825PM", "05AM", "1439PM"]),
        (T::S, ["29103AM", "49530PM", "303AM", "86399PM"]),
        (T::Hm, ["8:05AM", "1:45PM", "12:05AM", "11:59PM"]),
    ] {
        for (v, w) in hs.iter().zip(wants) {
            t.is(&format!("V38 {style:?}"), v, "Time", &twelve(style), w);
        }
    }

    // §2.9.6 (V39): either part « as entered » shows the whole as entered.
    let ts = |date, style| FieldFormat {
        date,
        time: TimeFormat {
            style,
            ..TimeFormat::default()
        },
        ..FieldFormat::default()
    };
    for v in ["05/01/2020 08:05:03", "25/11/2020 13:45:30,5"] {
        t.is(
            "V39 4 + as entered",
            v,
            "Timestamp",
            &ts(D::LongMonth, T::AsEntered),
            v,
        );
        t.is(
            "V39 as entered + hms",
            v,
            "Timestamp",
            &ts(D::AsEntered, T::Hms),
            v,
        );
    }
    for (v, w) in [
        ("05/01/2020 08:05:03", "05 janvier 2020 8:05:03"),
        ("25/11/2020 13:45:30,5", "25 novembre 2020 13:45:30"),
        ("31/12/2019 00:00:00", "31 décembre 2019 0:00:00"),
    ] {
        t.is("V39 4 + hms", v, "Timestamp", &ts(D::LongMonth, T::Hms), w);
    }

    // §2.9.7 (V40): the quarter names.
    let q = FieldFormat {
        date: D::Custom,
        date_opts: DateOptions {
            elements: [9, 10, 0, 0],
            separators: ["", " ", "", "", ""].map(String::from),
            ..DateOptions::default()
        },
        ..FieldFormat::default()
    };
    for (v, w) in [
        ("15/02/2020", "T1 1er trimestre"),
        ("15/05/2020", "T2 2ème trimestre"),
        ("15/08/2020", "T3 3ème trimestre"),
        ("15/11/2020", "T4 4ème trimestre"),
    ] {
        t.is("V40", v, "Date", &q, w);
    }

    // §2.9.8 (V42): a German file on a French system, 25/11/2020; names
    // from the system or the file, the « système » formats always from
    // the system.
    let custom = FieldFormat {
        date: D::Custom,
        date_opts: DateOptions {
            day_lead: Lead::None,
            elements: [3, 1, 6, 8],
            separators: ["", ", ", " ", " ", ""].map(String::from),
            ..DateOptions::default()
        },
        ..FieldFormat::default()
    };
    for (id, f, use_system, want) in [
        (
            "custom, system",
            &custom,
            true,
            "mercredi, 25 novembre 2020",
        ),
        ("custom, file", &custom, false, "Mittwoch, 25 November 2020"),
        ("7, file", &date(D::Short4), false, "25/11/2020"),
        ("8, file", &date(D::SystemShort), false, "25/11/2020"),
        (
            "9, file",
            &date(D::SystemLong),
            false,
            "mercredi 25 novembre 2020",
        ),
    ] {
        let got = display(
            "25.11.2020",
            "Date",
            f,
            2026,
            fmlocale::de_de(),
            loc(),
            use_system,
        );
        if got == want {
            t.pass += 1;
        } else {
            t.fails
                .push(format!("V42 {id}: got {got:?}, want {want:?}"));
        }
    }

    println!(
        "LAY-03 v1.3: {} / {} checks pass",
        t.pass,
        t.pass + t.fails.len()
    );
    for f in &t.fails {
        println!("  FAIL {f}");
    }
    assert!(t.fails.is_empty(), "{:#?}", t.fails);
}

/// LAY-03 v1.4 §2.10 (V43, V45): an English file on a French system,
/// 25/11/2020 and 1234,5, system then file settings; objects with no
/// custom-date elements; quarters 9, 10.
#[test]
fn lay03_v14_vectors() {
    use cal01::display::DateOptions;
    let q = FieldFormat {
        date: D::Custom,
        date_opts: DateOptions {
            elements: [9, 10, 0, 0],
            separators: ["", " ", "", "", ""].map(String::from),
            ..DateOptions::default()
        },
        ..FieldFormat::default()
    };
    let en = fmlocale::en_us();
    let mut fails = Vec::new();
    for (f, system, file) in [
        (date(D::AsEntered), "25/11/2020", "11/25/2020"),
        (date(D::AbbrevMonth), "25 nov. 2020", "Nov 25, 2020"),
        (date(D::LongMonth), "25 novembre 2020", "November 25, 2020"),
        (
            date(D::AbbrevWeekday),
            "mer. 25 nov. 2020",
            "Wed, Nov 25, 2020",
        ),
        (
            date(D::LongWeekday),
            "mercredi 25 novembre 2020",
            "Wednesday, November 25, 2020",
        ),
        (q.clone(), "T4 4ème trimestre", "Q4 4th Quarter"),
    ] {
        for (use_system, want) in [(true, system), (false, file)] {
            let got = display("11/25/2020", "Date", &f, 2026, en, loc(), use_system);
            if got != want {
                fails.push(format!(
                    "V43 {:?} {use_system}: got {got:?}, want {want:?}",
                    f.date
                ));
            }
        }
    }
    // The German quarters with the file's settings.
    let got = display(
        "25.11.2020",
        "Date",
        &q,
        2026,
        fmlocale::de_de(),
        loc(),
        false,
    );
    if got != "Q4 4. Quartal" {
        fails.push(format!("V43 German quarters: got {got:?}"));
    }
    // V45: `8100` shows as `8104`, the decimal mark the file's.
    let sci = num(N::Scientific);
    for use_system in [true, false] {
        for (file, stored, want) in [
            (en, "1234.5", "1.2345E+3"),
            (fmlocale::de_de(), "1234,5", "1,2345E+3"),
        ] {
            let got = display(stored, "Number", &sci, 2026, file, loc(), use_system);
            if got != want {
                fails.push(format!("V45 {use_system}: got {got:?}, want {want:?}"));
            }
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// LAY-03 v1.5 §2.11 (V43, V46, V47): formats 3–6 in the locale's order,
/// each element followed by its separator, in German, English, Japanese
/// and French files with the file's settings; « as entered » and format 7
/// timestamps in the active locale's form.
#[test]
fn lay03_v15_vectors() {
    let mut fails = Vec::new();
    let mut is = |id: &str, got: String, want: &str| {
        if got != want {
            fails.push(format!("{id}: got {got:?}, want {want:?}"));
        }
    };
    let formats = [
        D::AbbrevMonth,
        D::LongMonth,
        D::AbbrevWeekday,
        D::LongWeekday,
    ];
    for (file, stored, wants) in [
        (
            starter(fmlocale::de_de(), ["D$", "D#", "M$", "D$"]),
            "25.11.2020",
            [
                "25. Nov ",
                "25. November ",
                "Mi, 25. Nov Mi",
                "Mittwoch, 25. November Mittwoch",
            ],
        ),
        (
            fmlocale::en_us(),
            "11/25/2020",
            [
                "Nov 25, 2020",
                "November 25, 2020",
                "Wed, Nov 25, 2020",
                "Wednesday, November 25, 2020",
            ],
        ),
        (
            starter(fmlocale::ja_jp(), ["YYYY#", "M#", "D#", "YYYY#"]),
            "2020/11/25",
            [
                "2020年11月25日2020",
                "令和2年11月25日令和2",
                "2020年11月25日2020",
                "令和2年11月25日令和2",
            ],
        ),
        (
            fmlocale::fr_fr(),
            "25/11/2020",
            [
                "25 nov. 2020",
                "25 novembre 2020",
                "mer. 25 nov. 2020",
                "mercredi 25 novembre 2020",
            ],
        ),
    ] {
        for (f, want) in formats.iter().zip(wants) {
            let got = display(stored, "Date", &date(*f), 2026, file, loc(), false);
            is(&format!("{} {f:?}", file.id_str), got, want);
        }
    }
    let ja = fmlocale::ja_jp();
    let got = display(
        "2020/11/25",
        "Date",
        &date(D::AsEntered),
        2026,
        ja,
        loc(),
        false,
    );
    is("V46 as entered", got, "2020/11/25");

    // V47: a Japanese file's creation timestamp, system then file settings.
    let ts = |date, style| FieldFormat {
        date,
        time: TimeFormat {
            style,
            ..TimeFormat::default()
        },
        ..FieldFormat::default()
    };
    let stored = "2026/12/06 3:57:14";
    for (f, system, file) in [
        (
            ts(D::AsEntered, T::AsEntered),
            "06/12/2026 03:57:14",
            "2026/12/06 3:57:14",
        ),
        (
            ts(D::Short4, T::Hms),
            "06/12/2026 3:57:14",
            "2026/12/06 3:57:14",
        ),
    ] {
        let got = display(stored, "Timestamp", &f, 2026, ja, loc(), true);
        is("V47 system", got, system);
        let got = display(stored, "Timestamp", &f, 2026, ja, loc(), false);
        is("V47 file", got, file);
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// LAY-03 v1.6 §2.11: the object's leading characters in a Japanese file's
/// formats 2–7 (V48), and « as entered » timestamps under system settings
/// with the rules of V39.
#[test]
fn lay03_v16_vectors() {
    use cal01::display::Lead;
    let mut fails = Vec::new();
    let ja = starter(fmlocale::ja_jp(), ["YYYY#", "M#", "D#", "YYYY#"]);
    for (lead, w3, w4, w2, w7) in [
        (
            Lead::Zero,
            "2020年01月05日2020",
            "令和2年01月05日令和2",
            "20/01/05",
            "2020/01/05",
        ),
        (
            Lead::None,
            "2020年1月5日2020",
            "令和2年1月5日令和2",
            "20/1/5",
            "2020/1/5",
        ),
        (
            Lead::Space,
            "2020年 1月 5日2020",
            "令和2年 1月 5日令和2",
            "20/ 1/ 5",
            "2020/ 1/ 5",
        ),
    ] {
        let wants = [
            (D::AbbrevMonth, w3),
            (D::LongMonth, w4),
            (D::AbbrevWeekday, w3),
            (D::LongWeekday, w4),
            (D::Short4, w7),
        ];
        for (f, want) in wants {
            let mut fmt = date(f);
            fmt.date_opts.day_lead = lead;
            fmt.date_opts.month_lead = lead;
            let got = display("2020/01/05", "Date", &fmt, 2026, ja, loc(), false);
            if got != want {
                fails.push(format!("V48 {lead:?} {f:?}: got {got:?}, want {want:?}"));
            }
        }
        // Format 2: the spec gives `20/01/05` (zero), and the other leads
        // in the same way as format 7.
        let mut fmt = date(D::Short2);
        fmt.date_opts.day_lead = lead;
        fmt.date_opts.month_lead = lead;
        let got = display("2020/01/05", "Date", &fmt, 2026, ja, loc(), false);
        if got != w2 {
            fails.push(format!("V48 {lead:?} Short2: got {got:?}, want {w2:?}"));
        }
    }
    // A French file under system settings: the stored fraction and the
    // `00:00` midnight form (V39).
    let entered = FieldFormat::default();
    for (v, want) in [
        ("25/11/2020 13:45:30,5", "25/11/2020 13:45:30,5"),
        ("31/12/2019 00:00:00", "31/12/2019 00:00"),
    ] {
        let got = display(v, "Timestamp", &entered, 2026, loc(), loc(), true);
        if got != want {
            fails.push(format!("V39 system: got {got:?}, want {want:?}"));
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// LAY-03 v1.7 §2.11 (V49, V50): a 12-hour object shows its own AM/PM
/// texts, appended with no space, and none when they are empty; the
/// file's texts (` AM`, ` 午前`, leading space included) appear only in
/// the English file's « as entered » form under file settings.
#[test]
fn lay03_v17_vectors() {
    let mut fails = Vec::new();
    let obj = |date, style, twelve_hour, am: &str, pm: &str| FieldFormat {
        date,
        time: TimeFormat {
            style,
            twelve_hour,
            am: am.into(),
            pm: pm.into(),
            ..TimeFormat::default()
        },
        ..FieldFormat::default()
    };
    let objs = [
        obj(D::Short4, T::Hms, true, "", ""),
        obj(D::Short4, T::Hms, true, "AM", "PM"),
        obj(D::Short4, T::Hms, true, "xa", "xp"),
        obj(D::AsEntered, T::AsEntered, false, "", ""),
        obj(D::Short4, T::Hms, false, "", ""),
    ];
    for (id, file, stored, wants_file, wants_system) in [
        (
            "V49",
            fmlocale::en_us(),
            "12/6/2026 2:03:51 AM",
            [
                "12/06/2026 2:03:51",
                "12/06/2026 2:03:51AM",
                "12/06/2026 2:03:51xa",
                "12/6/2026 2:03:51 AM",
                "12/06/2026 2:03:51",
            ],
            [
                "06/12/2026 2:03:51",
                "06/12/2026 2:03:51AM",
                "06/12/2026 2:03:51xa",
                "06/12/2026 02:03:51",
                "06/12/2026 2:03:51",
            ],
        ),
        (
            "V50",
            fmlocale::ja_jp(),
            "2026/12/06 3:57:14",
            [
                "2026/12/06 3:57:14",
                "2026/12/06 3:57:14AM",
                "2026/12/06 3:57:14xa",
                "2026/12/06 3:57:14",
                "2026/12/06 3:57:14",
            ],
            [
                "06/12/2026 3:57:14",
                "06/12/2026 3:57:14AM",
                "06/12/2026 3:57:14xa",
                "06/12/2026 03:57:14",
                "06/12/2026 3:57:14",
            ],
        ),
    ] {
        for (i, f) in objs.iter().enumerate() {
            for (use_system, want) in [(false, wants_file[i]), (true, wants_system[i])] {
                let got = display(stored, "Timestamp", f, 2026, file, loc(), use_system);
                if got != want {
                    fails.push(format!(
                        "{id} #{i} system={use_system}: got {got:?}, want {want:?}"
                    ));
                }
            }
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// The formats of a starter file, whose long date holds its first element
/// twice (LOC-D1 R6).
fn starter(
    el: &fmlocale::LocaleElements,
    format_order: [&'static str; 4],
) -> &'static fmlocale::LocaleElements {
    Box::leak(Box::new(fmlocale::LocaleElements {
        format_order,
        ..el.clone()
    }))
}

/// General format, as FileMaker Pro 26.0.1 printed these typed numbers on a
/// Mac with a US file: what eight digits can write shows as typed.
#[test]
fn general_numbers() {
    let shown = |typed: &str| {
        let us = fmlocale::en_us();
        display(typed, "Number", &num(N::General), 2026, us, us, true)
    };
    let short = [
        ("1234567890", "1.2346E+09"),
        ("12345678901", "1.2346E+10"),
        ("123456789012", "1.2346E+11"),
        ("1234567.891", "1234567.89"),
        ("1234567.896", "1234567.9"),
        ("12345678.91", "12345678.9"),
        ("123456789.1", "123456789"),
        ("123456789.5", "123456790"),
        ("0.1234567891234", ".123456789"),
        ("1.23456789123", "1.23456789"),
        ("123456.789123", "123456.789"),
        ("99999999.99", "100000000"),
        ("9999999999", "1E+10"),
        ("0.000012345", ".000012345"),
        ("0.0000012345", "1.2345E-6"),
        ("0.000000123456789", "1.23456789E-7"),
        ("0.00000000012345", "1.2345E-10"),
        ("1e10", "1E+10"),
        ("-123456789012", "-1.2346E+11"),
        ("-0.000012345", "-.000012345"),
        ("0.999999999999", "1"),
        ("5e-10", "5E-10"),
        ("100000000000", "1E+11"),
        ("120000000000", "1.2E+11"),
        ("123450000000", "1.2345E+11"),
        ("123456000000", "1.2346E+11"),
        ("1000000000", "1E+09"),
        ("10000000000", "1E+10"),
        ("-1234567890", "-1.2346E+09"),
        ("1000000000.5", "1E+09"),
        ("0.00012345678912", ".000123457"),
        ("0.0123456789123", ".012345679"),
        ("12345.678912345", "12345.6789"),
        ("1234567891.5", "1.2346E+09"),
        ("99999.999999", "100000"),
        ("19999999999", "2E+10"),
        ("1e100", "1E+100"),
        ("1e-100", "1E-100"),
        ("123456.7890", "123456.789"),
        ("0.123456789", ".123456789"),
        (".1234567891", ".123456789"),
        ("0.000123456", ".000123456"),
        ("+123456789", "123456789"),
        ("1,234,567.89", "1234567.89"),
        ("12,345,678.9", "12345678.9"),
        ("1,234,567,890", "1.2346E+09"),
        ("1 234 567 890", "1.2346E+09"),
        ("555-123-4567", "5.5512E+09"),
        ("(555) 123-4567", "-5.5512E+09"),
        ("5551234567", "5.5512E+09"),
        ("$1234567890", "1.2346E+09"),
        ("1234567890 apples", "1.2346E+09"),
        ("abc 1234567890", "1.2346E+09"),
        ("1.5e8", "150000000"),
        ("1.5e9", "1.5E+09"),
        ("1e9", "1E+09"),
        ("1e8", "100000000"),
        ("1.5e-8", ".000000015"),
        ("1.5e-9", "1.5E-9"),
        ("1e-9", ".000000001"),
        ("1.2345e-7", "1.2345E-7"),
        ("1.23456e-7", "1.23456E-7"),
        ("1.234567e-7", "1.234567E-7"),
        ("123456e-12", "1.23456E-7"),
        ("1234567890.0", "1.2346E+09"),
        ("123456789.0", "123456789"),
        ("0.0000000001", "1E-10"),
        ("0.000000001", ".000000001"),
        ("12345.678901", "12345.6789"),
        ("99999999.95", "100000000"),
        ("999999999.4", "999999999"),
        ("9999999999.9", "1E+10"),
        ("1234512345", "1.2345E+09"),
        ("1234550000", "1.2346E+09"),
        ("1234650000", "1.2347E+09"),
        ("0.00001234567", "1.234567E-5"),
        ("0.000001234567", "1.234567E-6"),
        ("0.0000009999999999", "9.999999999E-7"),
        ("1234567891e3", "1.2346E+12"),
        // FileMaker's own slip: it shows `1E-9`.
        ("999999999.9", "1E+09"),
    ];
    for (typed, want) in short {
        assert_eq!(shown(typed), want, "{typed}");
    }
    let as_typed = [
        "0",
        "0.5",
        "-0.5",
        "1.10",
        "100",
        "1000000",
        "12345678",
        "123456789",
        "0.00001",
        "1.5e-7",
        "1234567 apples",
        "abc",
        "12.",
        ".5",
        "+5",
        "007",
        "1,234.5",
        "1 234",
        "3.000",
        "0.1",
        "0.10",
        "2.50",
        "1234567.8",
        "12345678.9",
        "1234567.89",
        "1234567.80",
        "1.00000000",
        "1.000000000",
        "0.12345678",
        ".123456789",
        "0.00012345",
        "00000000012",
        "0000000012",
        "000000012",
        "-123456789",
        "-12345678.9",
        "-0.1234567",
        "1,234,567",
        "apples 12",
        "1e-5",
        "1.5E+3",
        "0.00000001",
        "0.0000001",
        "0.000001",
    ];
    for typed in as_typed {
        assert_eq!(shown(typed), typed);
    }
    // The file's decimal mark.
    let fr = display(
        "1234567,891",
        "Number",
        &num(N::General),
        2026,
        loc(),
        loc(),
        true,
    );
    assert_eq!(fr, "1234567,89");
}
