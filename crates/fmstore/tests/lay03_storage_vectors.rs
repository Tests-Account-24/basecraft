//! LAY-03 v1.1 §2.7: the samples of a field object's key `0D` decoded by
//! [`decode_format`]. The spec gives offsets, not whole values: each sample
//! is a 179-byte value with §2.7's fixed parts and the bytes read after
//! that change. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

use cal01::display::{
    DateFormat as D, FieldFormat, Negative, NumberStyle as N, TimeFormat, TimeStyle as T,
};
use fmstore::layouts::decode_format;

/// The fixed parts: `00 0C`, Décimal (`40 00`), symbol `€`, separators
/// U+202F and `,`, 2 decimals, `Oui` / `Non`, date as entered, time
/// `9F` (as entered).
fn base() -> Vec<u8> {
    let mut v = vec![0u8; 179];
    v[..4].copy_from_slice(&[0x00, 0x0C, 0x40, 0x00]);
    v[6..8].copy_from_slice(&[0x20, 0xAC]);
    v[18..22].copy_from_slice(&[0x20, 0x2F, 0x00, 0x2C]);
    v[27] = 2;
    v[31..37].copy_from_slice(&[0x00, 0x4F, 0x00, 0x75, 0x00, 0x69]);
    v[60] = 0;
    v[151] = 0x9F;
    v
}

fn with(changes: &[(usize, u8)]) -> Vec<u8> {
    let mut v = base();
    for &(i, b) in changes {
        v[i] = b;
    }
    v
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

    // Number format type: bytes 2 and 3.
    for (id, b2, b3, want) in [
        ("Décimal", 0x40, 0x00, N::Decimal),
        ("Général", 0x41, 0x00, N::General),
        ("Booléen", 0x40, 0x20, N::Boolean),
        ("Devise", 0x42, 0x04, N::Currency),
        ("Pourcentage", 0x40, 0x14, N::Percent),
        ("Notation scientifique", 0xC1, 0x04, N::Scientific),
        ("Tel que saisi", 0x40, 0x05, N::AsEntered),
    ] {
        let f = dec(&with(&[(2, b2), (3, b3)]));
        check(id, f.number.style == want, format!("{:?}", f.number.style));
    }
    // Zero hidden: byte 2 bit 20.
    let f = dec(&with(&[(2, 0x60)]));
    check(
        "zero hidden 60",
        f.number.hide_zero && f.number.style == N::Decimal,
        format!("{:?}", f.number),
    );
    check(
        "zero shown 40",
        !dec(&base()).number.hide_zero,
        String::new(),
    );
    // Fixed decimals: byte 3 bit 08, count at 27.
    let f = dec(&with(&[(3, 0x08)]));
    check(
        "fixed 2",
        f.number.decimals == Some(2),
        format!("{:?}", f.number.decimals),
    );
    let f = dec(&with(&[(3, 0x08), (27, 3)]));
    check(
        "fixed 3",
        f.number.decimals == Some(3),
        format!("{:?}", f.number.decimals),
    );
    check(
        "not fixed",
        dec(&base()).number.decimals.is_none(),
        String::new(),
    );
    // Negative form: byte 5.
    for (b, want) in [
        (0, Negative::Minus),
        (1, Negative::Trailing),
        (2, Negative::Parens),
    ] {
        let f = dec(&with(&[(5, b)]));
        check(
            &format!("negative {b:02X}"),
            f.number.negative == want,
            format!("{:?}", f.number.negative),
        );
    }
    // Symbol: bytes 6–7.
    check("symbol €", dec(&base()).number.symbol == "€", String::new());
    let f = dec(&with(&[(6, 0x00), (7, 0x23)]));
    check("symbol #", f.number.symbol == "#", f.number.symbol.clone());
    // Date: byte 60.
    for (b, want) in [
        (0x00, D::AsEntered),
        (0x02, D::Short2),
        (0x04, D::LongMonth),
        (0x07, D::Short4),
        (0x09, D::SystemLong),
    ] {
        let f = dec(&with(&[(60, b)]));
        check(
            &format!("date {b:02X}"),
            f.date == want,
            format!("{:?}", f.date),
        );
    }
    // Time: byte 151.
    for (b, style, twelve) in [
        (0x97, T::Hms, false),
        (0x87, T::Hms, true),
        (0x93, T::Hm, false),
        (0x9F, T::AsEntered, false),
    ] {
        let f = dec(&with(&[(151, b)]));
        let want = TimeFormat {
            style,
            twelve_hour: twelve,
            ..TimeFormat::default()
        };
        // As entered has no 12-hour meaning.
        let good = f.time.style == style && (style == T::AsEntered || f.time == want);
        check(&format!("time {b:02X}"), good, format!("{:?}", f.time));
    }
    check(
        "short value",
        decode_format(&[0; 100]).is_none(),
        String::new(),
    );

    println!("LAY-03 §2.7 storage: {pass}/{} pass", pass + fails.len());
    for f in &fails {
        println!("  FAIL {f}");
    }
    assert!(fails.is_empty(), "{fails:#?}");
}
