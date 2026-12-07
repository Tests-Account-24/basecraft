//! CAL-31, CAL-35 and CAL-39 v1.0 §3: the shapes and types of the file,
//! system, clock and network `Get` functions, from fixed hook values
//! (the spec's examples; never the machine's). The stored codes (F10,
//! D06, O07) are checked in fmformula. Run with `--nocapture` for the
//! summary.
#![allow(clippy::panic)]

use cal01::{MemoryContext, Value, evaluate, get_default};

fn ctx(gets: Vec<(&str, Value)>) -> MemoryContext {
    MemoryContext {
        gets: gets.into_iter().map(|(p, v)| (p.into(), v)).collect(),
        current_year: 2026,
        ..MemoryContext::default()
    }
}

fn t(s: &str) -> Value {
    Value::Text(s.into())
}

/// 01/12/2026 (CAL-15 day 739951).
const DAY: i64 = 739_951;
/// 00:44:51 local, the CAL-35 §2.2 timestamp's time.
const SECS: i64 = 2691;
/// The milliseconds lost by the timestamp's whole seconds.
const MS: i64 = 306;

/// Fixed values, as text where the spec saw text (numbers become numbers
/// through the parameter's type).
fn fixture() -> MemoryContext {
    let ts_us = i128::from((DAY - 1) * 86_400 + SECS) * 1_000_000;
    let utc_ms = (i128::from((DAY - 1) * 86_400 + SECS) - 3600) * 1000 + i128::from(MS);
    ctx(vec![
        ("FileName", t("gs")),
        ("FilePath", t("file:/C:/Users/u/gs.fmp12")),
        ("FileSize", t("450560")),
        ("DocumentsPath", t("/C:/Users/u/Documents/")),
        ("DesktopPath", t("/C:/Users/u/Desktop/")),
        ("TemporaryPath", t("/C:/Users/u/AppData/Local/Temp/S11/")),
        ("PreferencesPath", t("/C:/Users/u/AppData/Local/")),
        (
            "FileMakerPath",
            t("/C:/Program Files/FileMaker/FileMaker Pro/"),
        ),
        ("SystemDrive", t("/C:/")),
        ("ApplicationVersion", t("Pro 26.0.1")),
        ("ApplicationArchitecture", t("x86_64")),
        ("SystemPlatform", t("-2")),
        ("SystemVersion", t("10.0")),
        ("SystemLanguage", t("French")),
        ("SystemStorageAvailable", t("12345678901")),
        ("Device", t("2")),
        ("ScreenWidth", t("5120")),
        ("ScreenHeight", t("1440")),
        ("CacheFileName", t("FMTEMPFM32924_2.tmp")),
        ("CacheFilePath", t("/C:/Users/u/AppData/Local/Temp/")),
        ("ApplicationLanguage", t("French")),
        ("HostName", t("HOST")),
        (
            "CurrentDate",
            Value::Temporal(cal15::Value::Date {
                serial: DAY,
                sep: None,
            }),
        ),
        (
            "CurrentTime",
            Value::Temporal(cal15::Value::Time {
                micros: 2715 * 1_000_000,
                twelve_hour: false,
                hour_only: false,
            }),
        ),
        (
            "CurrentTimestamp",
            Value::Temporal(cal15::Value::Timestamp(ts_us, None)),
        ),
        (
            "CurrentHostTimestamp",
            Value::Temporal(cal15::Value::Timestamp(ts_us, None)),
        ),
        ("CurrentTimeUTCMilliseconds", t(&utc_ms.to_string())),
        (
            "CurrentTimeUTCMicroseconds",
            t(&(utc_ms * 1000 + 476).to_string()),
        ),
    ])
}

const VECTORS: &[(&str, &str, &str)] = &[
    // CAL-31.
    ("F01", "Get ( FileName )", "gs"),
    ("F02", "Left ( Get ( FilePath ) ; 6 )", "file:/"),
    (
        "F03",
        "Right ( Get ( DocumentsPath ) ; 1 ) & Left ( Get ( DocumentsPath ) ; 1 )",
        "//",
    ),
    ("F04", "Get ( SystemDrive )", "/C:/"),
    ("F05", "Get ( ApplicationVersion )", "Pro 26.0.1"),
    ("F05 +0", "Get ( ApplicationVersion ) + 0", "2601"),
    (
        "architecture +0",
        "Get ( ApplicationArchitecture ) + 0",
        "8664",
    ),
    ("F06", "Get ( SystemPlatform )", "-2"),
    ("F06 number", "Get ( SystemPlatform ) < -1,5", "1"),
    ("F07", "Get ( Device )", "2"),
    ("F07 text", "Get ( Device ) < 10", "0"),
    ("F08", "Get ( SystemVersion )", "10.0"),
    ("F08 +0", "Get ( SystemVersion ) + 0", "100"),
    ("F09", "Get ( SystemLanguage )", "French"),
    (
        "ScreenWidth number",
        "Get ( ScreenWidth ) < 10 ^ Length ( Get ( ScreenWidth ) )",
        "1",
    ),
    (
        "FileSize number",
        "Get ( FileSize ) < 10 ^ Length ( Get ( FileSize ) )",
        "1",
    ),
    (
        "storage number",
        "Get ( SystemStorageAvailable ) < 10 ^ Length ( Get ( SystemStorageAvailable ) )",
        "1",
    ),
    (
        "folders end with /",
        "Right ( Get ( FileMakerPath ) ; 1 )",
        "/",
    ),
    ("SystemAppearance empty", "Get ( SystemAppearance )", ""),
    ("InstalledFMPlugins empty", "Get ( InstalledFMPlugins )", ""),
    // PLG-02 G2 (§2.3): tab-indented, ¶ line breaks.
    (
        "PLG-02 G2",
        "Get ( InstalledFMPluginsAsJSON )",
        "{\r\t\"APIVers\" : 2,\r\t\"environment\" : \r\t{\r\t\t\"architecture\" : \"x86_64\",\r\t\t\"platform\" : -2,\r\t\t\"version\" : \"10.0\"\r\t},\r\t\"plugins\" : null\r}",
    ),
    (
        "PLG-02 G2 parsed",
        "JSONGetElement ( Get ( InstalledFMPluginsAsJSON ) ; \"environment.platform\" ) & JSONGetElement ( Get ( InstalledFMPluginsAsJSON ) ; \"plugins\" )",
        "-2",
    ),
    (
        "PLG-02 G1",
        "\"[\" & Get ( InstalledFMPlugins ) & \"]\"",
        "[]",
    ),
    ("OpenDataFileInfo empty", "Get ( OpenDataFileInfo )", ""),
    (
        "CacheFileName",
        "Left ( Get ( CacheFileName ) ; 8 )",
        "FMTEMPFM",
    ),
    // CAL-35.
    ("D01", "Get ( CurrentDate ) + 1", "02/12/2026"),
    ("D02", "Get ( CurrentTime ) + 0,75", "00:45:15,75"),
    ("D03", "GetAsNumber ( Get ( CurrentDate ) )", "739951"),
    ("time number", "GetAsNumber ( Get ( CurrentTime ) )", "2715"),
    (
        "timestamp number",
        "GetAsNumber ( Get ( CurrentTimestamp ) )",
        "63931682691",
    ),
    (
        "D04",
        "Let ( [ ts = Get ( CurrentTimestamp ) ; ms = Get ( CurrentTimeUTCMilliseconds ) ] ; GetAsNumber ( ts ) * 1000 - ms )",
        "3599694",
    ),
    (
        "D05",
        "Get ( CurrentTimestamp ) - Get ( CurrentHostTimestamp )",
        "00:00:00",
    ),
    (
        "us after ms",
        "Get ( CurrentTimeUTCMicroseconds ) - Get ( CurrentTimeUTCMilliseconds ) * 1000",
        "476",
    ),
    (
        "ms number",
        "Get ( CurrentTimeUTCMilliseconds ) < 10 ^ Length ( Get ( CurrentTimeUTCMilliseconds ) )",
        "1",
    ),
    // CAL-39.
    ("O01", "Get ( NetworkProtocol )", "TCP/IP"),
    (
        "O02",
        "Get ( UserCount ) & \";\" & Get ( MultiUserState )",
        "1;0",
    ),
    ("O03 MultiUserState", "Get ( MultiUserState ) < 0,5", "1"),
    (
        "O03 TextRulerVisible",
        "Get ( TextRulerVisible ) < 0,5",
        "1",
    ),
    ("O04", "Get ( ApplicationLanguage )", "French"),
    // The spec allows 57–58 digits: the number is random, so either passes.
    (
        "O05",
        // CAL-37 Annex A: at most 58 digits, not a fixed length (the bits
        // are checked by `uuid_number_annex_a`).
        "Length ( Get ( UUID ) ) & \";\" & ( Length ( Get ( UUIDNumber ) ) ≤ 58 )",
        "36;1",
    ),
    (
        "O06",
        "JSONGetElement ( Get ( FileLocaleElements ) ; \"LocaleID.IDNum\" )",
        "24",
    ),
    (
        "FileLocaleElements",
        "JSONGetElement ( Get ( FileLocaleElements ) ; \"Date.DMQ.Months.AbbrvList[1]\" ) & JSONGetElement ( Get ( FileLocaleElements ) ; \"Num.Decimal\" ) & JSONGetElement ( Get ( FileLocaleElements ) ; \"Misc.Active\" )",
        "févr.,0",
    ),
    ("HostName", "Get ( HostName )", "HOST"),
];

#[test]
fn cal31_35_39_get() {
    let loc = fmlocale::fr_fr();
    let (mut pass, mut fail) = (0, vec![]);
    for (id, src, want) in VECTORS {
        let mut c = fixture();
        let out = evaluate(src, loc, &mut c);
        let got = out.text(loc);
        if got == *want && out.error == 0 {
            pass += 1;
        } else {
            fail.push(format!(
                "{id}: {src} = {got:?} #{}, want {want:?}",
                out.error
            ));
        }
    }
    // The types: numbers are numbers, texts stay text.
    let mut c = fixture();
    for (p, number) in [
        ("SystemPlatform", true),
        ("ScreenWidth", true),
        ("FileSize", true),
        ("CurrentTimeUTCMilliseconds", true),
        ("CurrentTimeUTCMicroseconds", true),
        ("UserCount", true),
        ("MultiUserState", true),
        ("TextRulerVisible", true),
        ("Device", false),
        ("SystemVersion", false),
        ("FileName", false),
    ] {
        let out = evaluate(&format!("Get ( {p} )"), loc, &mut c);
        let is_number = matches!(out.result, Ok(Value::Number(_)));
        if is_number == number {
            pass += 1;
        } else {
            fail.push(format!("type of {p}: {:?}", out.result));
        }
    }
    // Neutral defaults: the machine's values are empty without a hook.
    for (p, want) in [
        ("HostName", ""),
        ("DocumentsPath", ""),
        ("CurrentDate", ""),
        ("NetworkProtocol", "TCP/IP"),
        ("UserCount", "1"),
        ("WindowTop", ""),
    ] {
        let got = get_default(p).to_text(loc);
        if got == want {
            pass += 1;
        } else {
            fail.push(format!("default {p}: {got:?}"));
        }
    }
    println!(
        "CAL-31/35/39 vectors: {pass} passed, {} failed, 0 skipped",
        fail.len()
    );
    for f in &fail {
        println!("  FAILED: {f}");
    }
    assert!(fail.is_empty());
}

/// CAL-39 v1.1 O08: with Use System Formats off (state 0), `Misc.Active`
/// of FileLocaleElements is true (state 1: false, the vector above).
#[test]
fn cal39_o08_misc_active() {
    let loc = fmlocale::fr_fr();
    let mut c = ctx(vec![("UseSystemFormatsState", t("0"))]);
    let src = "JSONGetElement ( Get ( FileLocaleElements ) ; \"Misc.Active\" )";
    assert_eq!(evaluate(src, loc, &mut c).text(loc), "1");
}

/// `n` in decimal as three 64-bit limbs, least significant first; `None`
/// at 2^192 or above.
fn limbs(n: &str) -> Option<[u64; 3]> {
    let mut l = [0u64; 3];
    for d in n.bytes() {
        let mut carry = u128::from(d - b'0');
        for x in &mut l {
            let v = u128::from(*x) * 10 + carry;
            *x = v as u64;
            carry = v >> 64;
        }
        if carry != 0 {
            return None;
        }
    }
    Some(l)
}

/// CAL-37 Annex A over 2 000 unseeded draws: digits only, no leading
/// zero, at most 58 digits, below 2^192, bits 71–68 `0100` and 63–62
/// `10`, two calls in one `Let` differ (U02, U03), and the U01 length
/// shares.
#[test]
fn uuid_number_annex_a() {
    let loc = fmlocale::fr_fr();
    let mut c = MemoryContext::default();
    let mut lengths = [0usize; 59];
    for _ in 0..2000 {
        let pair = evaluate(
            "Let ( [ a = Get ( UUIDNumber ) ; b = Get ( UUIDNumber ) ] ; a & \" \" & b )",
            loc,
            &mut c,
        )
        .text(loc);
        let (a, b) = pair.split_once(' ').unwrap_or_else(|| panic!("{pair:?}"));
        assert_ne!(a, b, "U03");
        for n in [a, b] {
            assert!(n.bytes().all(|d| d.is_ascii_digit()), "U02 {n}");
            assert!(!n.starts_with('0') && n.len() <= 58, "length {n}");
            let l = limbs(n).unwrap_or_else(|| panic!("2^192 or above: {n}"));
            assert_eq!((l[1] >> 4) & 0xF, 0b0100, "version bits 71-68 of {n}");
            assert_eq!(l[0] >> 62, 0b10, "variant bits 63-62 of {n}");
            lengths[n.len()] += 1;
        }
    }
    // 4 000 values: 58 digits ≈ 84.1 %, 57 ≈ 14.3 % (wide bounds, > 6 σ).
    assert!((3200..=3520).contains(&lengths[58]), "{lengths:?}");
    assert!((420..=740).contains(&lengths[57]), "{lengths:?}");
    println!(
        "CAL-37 Annex A: 4000 UUIDNumber values ok; lengths 58: {}, 57: {}, 56: {}, 55: {}, <=54: {}",
        lengths[58],
        lengths[57],
        lengths[56],
        lengths[55],
        lengths[..55].iter().sum::<usize>()
    );
}
