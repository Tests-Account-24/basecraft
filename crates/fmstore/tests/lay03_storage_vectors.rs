//! LAY-03 §2.7 (v1.1, with the v1.2 corrections) and §2.8 (v1.2): a field
//! object's key `0D` read by [`decode_format`] and written by
//! [`encode_format`]. The spec gives offsets, not whole values: each sample
//! is built from the fixed parts and the bytes of one setting. The v1.2
//! objects are also shown through `cal01::display` against V01–V26. Run
//! with `--nocapture` for the summary.
#![allow(clippy::panic)]

use cal01::display::{
    DateFormat as D, FieldFormat, Lead, Negative, Notation, NumberStyle as N, TimeFormat,
    TimeStyle as T, display,
};
use fmstore::layouts::{FORMAT_LEN, decode_format, encode_format};

/// The fixed parts in `len` bytes: `00 0C`, Décimal with system separators
/// (`40 00`), symbol `€`, separators U+202F and `,`, colour `DD`, 2
/// decimals, `Oui` / `Non` at 28 and 44 (§2.8.1's correction), date as
/// entered with zero leading characters and `/`, time `9F` with `:`.
fn base(len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    v[..4].copy_from_slice(&[0x00, 0x0C, 0x40, 0x00]);
    v[6..8].copy_from_slice(&[0x20, 0xAC]);
    v[18..22].copy_from_slice(&[0x20, 0x2F, 0x00, 0x2C]);
    v[22] = 0xDD;
    v[27] = 2;
    v[28..34].copy_from_slice(&[0x00, 0x4F, 0x00, 0x75, 0x00, 0x69]);
    v[44..50].copy_from_slice(&[0x00, 0x4E, 0x00, 0x6F, 0x00, 0x6E]);
    v[62] = 1;
    v[63] = 1;
    v[64..66].copy_from_slice(&[0x00, 0x2F]);
    v[151] = 0x9F;
    v[154] = 1;
    v[155..157].copy_from_slice(&[0x00, 0x3A]);
    v
}

fn with(len: usize, changes: &[(usize, u8)]) -> Vec<u8> {
    let mut v = base(len);
    for &(i, b) in changes {
        v[i] = b;
    }
    v
}

fn utf16(v: &mut [u8], at: usize, s: &str) {
    for (k, u) in s.encode_utf16().enumerate() {
        v[at + 2 * k..at + 2 * k + 2].copy_from_slice(&u.to_be_bytes());
    }
}

fn dec(v: &[u8]) -> FieldFormat {
    decode_format(v).unwrap_or_else(|| panic!("no format"))
}

#[test]
fn lay03_storage() {
    let mut pass = 0;
    let mut fails = vec![];
    let mut check = |id: &str, good: bool, got: String| {
        if good {
            pass += 1;
        } else {
            fails.push(format!("{id}: {got}"));
        }
    };

    // §2.7 (179 bytes): number format type, bytes 2 and 3.
    for (id, b2, b3, want) in [
        ("Décimal", 0x40, 0x00, N::Decimal),
        ("Général", 0x41, 0x00, N::General),
        ("Booléen", 0x40, 0x20, N::Boolean),
        ("Devise", 0x42, 0x04, N::Currency),
        ("Pourcentage", 0x40, 0x14, N::Percent),
        ("Notation scientifique", 0xC1, 0x04, N::Scientific),
        ("Tel que saisi", 0x40, 0x05, N::AsEntered),
    ] {
        let f = dec(&with(179, &[(2, b2), (3, b3)]));
        check(id, f.number.style == want, format!("{:?}", f.number.style));
    }
    let f = dec(&base(179));
    check(
        "179: system separators, labels at 28, symbol",
        f.number.system_separators
            && f.number.true_label == "Oui"
            && f.number.false_label == "Non"
            && f.number.symbol == "€"
            && f.number.thousands_sep == '\u{202F}'
            && f.number.decimal_sep == ',',
        format!("{:?}", f.number),
    );
    check(
        "179: separators and time as entered",
        f.date_opts.separator == '/' && f.time.separator == ':' && f.time.style == T::AsEntered,
        format!("{:?} {:?}", f.date_opts, f.time),
    );
    // Zero hidden: bit 2000 (byte 2 `60`).
    let f = dec(&with(179, &[(2, 0x60)]));
    check(
        "zero hidden 60",
        f.number.hide_zero && f.number.style == N::Decimal,
        format!("{:?}", f.number),
    );
    check(
        "zero shown 40",
        !dec(&base(179)).number.hide_zero,
        String::new(),
    );
    // Fixed decimals: bit 0008, count at 27.
    let f = dec(&with(179, &[(3, 0x08)]));
    check(
        "fixed 2",
        f.number.decimals == Some(2),
        format!("{:?}", f.number.decimals),
    );
    let f = dec(&with(179, &[(3, 0x08), (27, 3)]));
    check(
        "fixed 3",
        f.number.decimals == Some(3),
        format!("{:?}", f.number.decimals),
    );
    check(
        "not fixed",
        dec(&base(179)).number.decimals.is_none(),
        String::new(),
    );
    // Negative styles 0–7: byte 5 in the list order.
    for (b, want) in [
        (0, Negative::Minus),
        (1, Negative::Trailing),
        (2, Negative::Parens),
        (3, Negative::Angle),
        (4, Negative::Cr),
        (5, Negative::Triangle),
        (6, Negative::Absolute6),
        (7, Negative::Absolute7),
    ] {
        let f = dec(&with(213, &[(5, b)]));
        check(
            &format!("negative {b:02X}"),
            f.number.negative == want,
            format!("{:?}", f.number.negative),
        );
    }
    let f = dec(&with(179, &[(6, 0x00), (7, 0x23)]));
    check("symbol #", f.number.symbol == "#", f.number.symbol.clone());
    // Date: byte 60, 0–9.
    for (b, want) in [
        (0, D::AsEntered),
        (1, D::Custom),
        (2, D::Short2),
        (3, D::AbbrevMonth),
        (4, D::LongMonth),
        (5, D::AbbrevWeekday),
        (6, D::LongWeekday),
        (7, D::Short4),
        (8, D::SystemShort),
        (9, D::SystemLong),
    ] {
        let f = dec(&with(179, &[(60, b)]));
        check(
            &format!("date {b:02X}"),
            f.date == want,
            format!("{:?}", f.date),
        );
    }
    // Time: byte 151; `08` as entered, `10` 24 hours.
    for (b, style, twelve) in [
        (0x97, T::Hms, false),
        (0x87, T::Hms, true),
        (0x93, T::Hm, false),
        (0x96, T::Ms, false),
        (0x91, T::H, false),
        (0x92, T::M, false),
        (0x94, T::S, false),
        (0x90, T::SystemShort, false),
        (0x9F, T::AsEntered, false),
    ] {
        let f = dec(&with(179, &[(151, b)]));
        let want = TimeFormat {
            style,
            twelve_hour: twelve,
            ..TimeFormat::default()
        };
        check(
            &format!("time {b:02X}"),
            f.time == want,
            format!("{:?}", f.time),
        );
    }
    check(
        "short value",
        decode_format(&[0; 100]).is_none(),
        String::new(),
    );

    // §2.8.2: flags.
    for (flags, style, notation) in [
        (0x0204, N::Currency, Notation::After),
        (0x0A04, N::Currency, Notation::SignSymbol),
        (0x0E04, N::Currency, Notation::SymbolSign),
        (0x0004, N::Decimal, Notation::After),
        (0x0000, N::Decimal, Notation::None),
        (0x0100, N::General, Notation::None),
        (0x0001, N::AsEntered, Notation::None),
        (0x8104, N::Scientific, Notation::After),
        // v1.4 §2.10 (V45): without `0004` it is the same.
        (0x8100, N::Scientific, Notation::None),
    ] {
        let [b2, b3] = u16::to_be_bytes(flags);
        let f = dec(&with(213, &[(2, b2), (3, b3)]));
        check(
            &format!("flags {flags:04X}"),
            f.number.style == style && f.number.notation == notation,
            format!("{:?} {:?}", f.number.style, f.number.notation),
        );
    }
    let f = dec(&with(213, &[(2, 0x10), (3, 0x02)]));
    check(
        "flags 1002: grouping, colour, object separators",
        f.number.thousands && f.number.negative_color && !f.number.system_separators,
        format!("{:?}", f.number),
    );

    // Round trip: unchanged values come back as read, 🔸 bytes included.
    let mut odd = with(179, &[(4, 0x55), (152, 0x33), (157, 0x44)]);
    odd[61] = 0x66;
    check(
        "179 unchanged",
        encode_format(&dec(&odd), Some(&odd)) == odd,
        String::new(),
    );
    let mut f = dec(&odd);
    f.number.true_label = "VRAI".into();
    let b = encode_format(&f, Some(&odd));
    check(
        "179 changed: 213 bytes, 🔸 kept",
        b.len() == FORMAT_LEN && b[..28] == odd[..28] && b[60..179] == odd[60..179] && dec(&b) == f,
        format!("{b:02X?}"),
    );
    // The stored bits of a type are kept (Tel que saisi `40 05`).
    let mut f = dec(&with(213, &[(3, 0x05)]));
    f.number.false_label = "FAUX".into();
    let b = encode_format(&f, Some(&with(213, &[(3, 0x05)])));
    check(
        "flags kept",
        b[2..4] == [0x40, 0x05],
        format!("{:02X?}", &b[2..4]),
    );
    f.number.style = N::Percent;
    let b = encode_format(&f, Some(&with(213, &[(3, 0x05)])));
    check(
        "flags written",
        b[2..4] == [0x40, 0x14],
        format!("{:02X?}", &b[2..4]),
    );

    // A new value: `00 0C`, zeros in the 🔸 bytes.
    let f = FieldFormat::default();
    let b = encode_format(&f, None);
    let zero = |r: std::ops::Range<usize>| b[r].iter().all(|x| *x == 0);
    check(
        "new value",
        b.len() == FORMAT_LEN
            && b[..2] == [0x00, 0x0C]
            && b[2..4] == [0x00, 0x01]
            && b[22..26] == [0xDD, 0, 0, 0]
            && b[27] == 2
            && b[151] == 0x9F
            && b[155..157] == [0x00, 0x3A]
            && zero(8..18)
            && b[4] == 0
            && b[26] == 0
            && b[61] == 0
            && b[150] == 0
            && b[152] == 0
            && b[157] == 0
            && zero(190..213)
            && dec(&b)
                == FieldFormat {
                    number: cal01::display::NumberFormat {
                        notation: Notation::None,
                        ..f.number.clone()
                    },
                    ..f.clone()
                },
        format!("{b:02X?}"),
    );
    // Every field written is read back.
    let mut g = FieldFormat::default();
    g.number.style = N::Currency;
    g.number.notation = Notation::SymbolSign;
    g.number.negative = Negative::Absolute7;
    g.number.decimals = Some(3);
    g.number.system_separators = false;
    g.number.thousands_sep = '.';
    g.number.decimal_sep = '_';
    g.number.negative_color = true;
    g.number.color = [0xFF, 0, 0, 0];
    g.date = D::Custom;
    g.date_opts.elements = [9, 10, 2, 5];
    g.date_opts.separators = ["[", "|", "|", "|", "]"].map(String::from);
    g.date_opts.day_lead = Lead::Space;
    g.time.style = T::Hms;
    g.time.twelve_hour = true;
    g.time.am = "AM".into();
    g.time.pm = "12345678".into();
    let b = encode_format(&g, None);
    check(
        "all fields",
        dec(&b) == g && b[2..4] == [0x1E, 0x0C] && b[151] == 0x87,
        format!("{:?}", dec(&b)),
    );

    // v1.2 objects (§3) shown through cal01::display.
    let loc = fmlocale::fr_fr();
    let ns = ["-1234,5", "1234,5", "0"];
    let mut obj = |id: &str, v: Vec<u8>, ty: &str, values: [&str; 3], wants: [&str; 3]| {
        let f = dec(&v);
        for (x, w) in values.iter().zip(wants) {
            if !w.is_empty() {
                let got = display(x, ty, &f, 2026, loc, loc, true);
                check(&format!("{id} [{x}]"), got == w, got);
            }
        }
    };
    let mut n01 = with(213, &[(2, 0x00), (3, 0x0A)]);
    utf16(&mut n01, 18, "._");
    obj("V01", n01, "Number", ns, ["-1.234_50", "1.234_50", "0_00"]);
    obj(
        "V02",
        with(213, &[(2, 0x40), (3, 0x0A)]),
        "Number",
        ns,
        ["-1\u{202F}234,50", "1\u{202F}234,50", "0,00"],
    );
    obj(
        "V05",
        with(213, &[(2, 0x0A), (3, 0x0C)]),
        "Number",
        ns,
        ["-€1234,50", "€1234,50", "€0,00"],
    );
    obj(
        "V08",
        with(213, &[(2, 0x0E), (3, 0x0C), (5, 2)]),
        "Number",
        ns,
        ["€(1234,50)", "€1234,50", "€0,00"],
    );
    obj(
        "V10",
        with(213, &[(2, 0x00), (3, 0x08), (5, 6)]),
        "Number",
        ns,
        ["1234,50", "1234,50", "0,00"],
    );
    obj(
        "V10",
        with(213, &[(2, 0x00), (3, 0x08), (5, 7)]),
        "Number",
        ns,
        ["1234,50", "", ""],
    );
    let ds = ["05/01/2020", "25/11/2020", "31/12/2019"];
    obj(
        "V14",
        with(213, &[(60, 2), (62, 2), (63, 2)]),
        "Date",
        ds,
        [" 5/ 1/20", "25/11/20", "31/12/19"],
    );
    let mut d09 = with(213, &[(60, 1), (66, 1), (67, 4), (68, 7)]);
    utf16(&mut d09, 86, "-");
    utf16(&mut d09, 102, "-");
    obj("V21", d09, "Date", ds, ["05-01-20", "25-11-20", "31-12-19"]);
    let hs = ["08:05:03,25", "00:05:03", "13:45:30"];
    let mut t01 = with(213, &[(151, 0x87)]);
    utf16(&mut t01, 158, "AM");
    utf16(&mut t01, 174, "PM");
    obj(
        "V23",
        t01,
        "Time",
        hs,
        ["8:05:03AM", "12:05:03AM", "1:45:30PM"],
    );
    obj(
        "V26",
        with(213, &[(3, 0x08), (151, 0x97)]),
        "Time",
        hs,
        ["8:05:3,00", "0:05:3,00", "13:45:30,00"],
    );

    // v1.3 (§2.9): V33–V37 and V41; n = 1500,5 / −0,25 / −1234,5.
    let mut late: Vec<(String, bool, String)> = vec![];
    let flags = |f: u16, more: &[(usize, u8)]| {
        let [b2, b3] = f.to_be_bytes();
        let mut v = with(213, &[(2, b2), (3, b3)]);
        for &(i, b) in more {
            v[i] = b;
        }
        v
    };
    let ns = ["1500,5", "-0,25", "-1234,5"];
    for (f, want) in [
        (0x4A0C, ["€1\u{202F}500,50", "", ""]),
        (0x4A0E, ["€1\u{202F}500,50", "", ""]),
        (0x4008, ["1\u{202F}500,50", "", ""]),
        (0x400A, ["1\u{202F}500,50", "", ""]),
        (0x0A0C, ["€1500,50", "", ""]),
        (0x0A0E, ["€1\u{202F}500,50", "", ""]),
        (0x0200, ["1500,5", "", "-1234,5"]),
        (0x0208, ["1500,50", "", "-1234,50"]),
        (0x0A08, ["1500,50", "", "-1234,50"]),
        (0x0E08, ["1500,50", "", "-1234,50"]),
        (0x001C, ["150050,00%", "-25,00%", ""]),
        (0x081C, ["150050,00%", "-25,00%", ""]),
        (0x0C1C, ["150050,00%", "-25,00%", ""]),
        (0x0018, ["1500,50", "-0,25", ""]),
    ] {
        obj(
            &format!("V33–V35 {f:04X}"),
            flags(f, &[]),
            "Number",
            ns,
            want,
        );
    }
    obj(
        "V35 0014",
        flags(0x0014, &[(27, 0)]),
        "Number",
        ns,
        ["150050%", "-25%", ""],
    );
    // V36: the symbol is bytes 6–17, up to 6 characters.
    for (sym, kept, want) in [
        ("EUR", "EUR", "1500,50EUR"),
        ("ABCDEFGH", "ABCDEF", "1500,50ABCDEF"),
        ("$", "$", "1500,50$"),
    ] {
        let mut v = flags(0x020C, &[]);
        v[6..18].fill(0);
        utf16(&mut v, 6, kept);
        obj(
            &format!("V36 {sym}"),
            v.clone(),
            "Number",
            ns,
            [want, "", ""],
        );
        let mut g = dec(&flags(0x020C, &[]));
        g.number.symbol = sym.into();
        let b = encode_format(&g, Some(&flags(0x020C, &[])));
        late.push((
            format!("V36 {sym} written"),
            b[6..18] == v[6..18] && dec(&b).number.symbol == kept,
            format!("{:02X?}", &b[6..18]),
        ));
    }
    // V37: bytes 150–151 `0290` / `0490`; h = 8:05:03,99 / 13:45:30 /
    // 23:59:59,5.
    let hs = ["08:05:03,99", "13:45:30", "23:59:59,5"];
    for (b150, style, want) in [
        (0x02, T::SystemShort, ["08:05", "13:45", "23:59"]),
        (0x04, T::SystemLong, ["08:05:03", "13:45:30", "23:59:59"]),
    ] {
        let v = with(213, &[(150, b150), (151, 0x90)]);
        let f = dec(&v);
        late.push((
            format!("V37 {b150:02X} read"),
            f.time.style == style && !f.time.twelve_hour,
            format!("{:?}", f.time),
        ));
        obj(&format!("V37 {b150:02X}"), v.clone(), "Time", hs, want);
        let b = encode_format(&f, Some(&with(213, &[(151, 0x97)])));
        late.push((
            format!("V37 {b150:02X} written"),
            b[150..152] == [b150, 0x90] && dec(&b) == f,
            format!("{:02X?}", &b[150..152]),
        ));
    }
    // V41: fixed decimals on seconds are always zeros.
    obj(
        "V41 1",
        with(213, &[(3, 0x08), (27, 1), (151, 0x97)]),
        "Time",
        ["08:05:03,99", "13:45:30", "23:59:59,5"],
        ["8:05:3,0", "13:45:30,0", "23:59:59,0"],
    );
    obj(
        "V41 3",
        with(213, &[(3, 0x08), (27, 3), (151, 0x97)]),
        "Time",
        ["00:05:03,456", "", ""],
        ["0:05:3,000", "", ""],
    );
    for (id, good, got) in late {
        check(&id, good, got);
    }

    println!("LAY-03 storage: {pass}/{} pass", pass + fails.len());
    for f in &fails {
        println!("  FAIL {f}");
    }
    assert!(fails.is_empty(), "{fails:#?}");
}
