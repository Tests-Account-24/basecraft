//! Lot U02: a rewrite of a JSON text keeps the digits of the integers it
//! does not touch (CAL-18 §2.2, 64 bits); a number put in from a FileMaker
//! value is still written as before (§2.7).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cal01::MemoryContext;

fn dv(src: &str) -> String {
    let loc = fmlocale::fr_fr();
    let mut ctx = MemoryContext {
        table: "t".into(),
        ..MemoryContext::default()
    };
    cal01::evaluate(src, loc, &mut ctx).text(loc)
}

#[test]
fn a_rewrite_keeps_large_integers() {
    for n in [
        "999999999999999999",
        "1000000000000000000",
        "1234567890123456789",
        "-9223372036854775808",
        "18446744073709551615",
    ] {
        let json = format!("{{\\\"id\\\":{n}}}");
        let set = dv(&format!("JSONSetElement ( \"{json}\" ; \"x\" ; 1 ; 2 )"));
        assert_eq!(set, format!("{{\"id\":{n},\"x\":1}}"));
        let deleted = dv(&format!(
            "JSONDeleteElement ( \"{{\\\"a\\\":[{n}],\\\"b\\\":2}}\" ; \"b\" )"
        ));
        assert_eq!(deleted, format!("{{\"a\":[{n}]}}"));
        let sub = dv(&format!(
            "JSONGetElement ( \"{{\\\"a\\\":[{n}]}}\" ; \"a\" )"
        ));
        assert_eq!(sub, format!("[{n}]"));
        assert!(dv(&format!("JSONFormatElements ( \"{json}\" )")).contains(n));
    }
    // Beyond 64 bits, exponents and decimals: as before.
    for (n, want) in [
        ("18446744073709551616", "1.84467440737096e+19"),
        ("1e20", "1e+20"),
        ("2.50", "2.5"),
    ] {
        let set = dv(&format!(
            "JSONSetElement ( \"{{\\\"id\\\":{n}}}\" ; \"x\" ; 1 ; 2 )"
        ));
        assert_eq!(set, format!("{{\"id\":{want},\"x\":1}}"));
    }
    let put = dv("JSONSetElement ( \"{}\" ; \"x\" ; 1234567890123456789 ; 2 )");
    assert_eq!(put, "{\"x\":1.23456789012346e+18}");
}
