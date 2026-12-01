//! CAL-37 v1.0 §3: the device and hardware `Get` functions, from synthetic
//! host values (the masked network addresses become made-up ones; never
//! the machine's), plus the neutral defaults without a host. Annex A is
//! `uuid_number_annex_a` in `cal31_35_39.rs`. Run with `--nocapture` for
//! the summary.

use cal01::{MemoryContext, Value, evaluate};

/// A 200 % screen of 3600 × 2260 physical pixels, reported in logical
/// units (§2.3), and seven synthetic interfaces (§2.2).
fn host() -> MemoryContext {
    let nics: Vec<String> = (0..7)
        .map(|i| format!("0a:1b:2c:3d:4e:{:02x}", 0x5a + i))
        .collect();
    let t = |s: &str| Value::Text(s.into());
    MemoryContext {
        gets: vec![
            ("ScreenDepth".into(), t("32")),
            ("ScreenScaleFactor".into(), t("2")),
            ("ScreenWidth".into(), t(&(3600 / 2).to_string())),
            ("ScreenHeight".into(), t(&(2260 / 2).to_string())),
            ("SystemNICAddress".into(), t(&nics.join("\r"))),
        ],
        current_year: 2026,
        ..MemoryContext::default()
    }
}

const VECTORS: &[(&str, &str, &str)] = &[
    ("K01", "Get ( ActiveModifierKeys )", "0"),
    ("K02", "Get ( GuidedAccessState )", ""),
    ("K03", "Get ( HighContrastState )", "0"),
    ("K04", "Get ( RegionMonitorEvents )", ""),
    ("K05", "Get ( ScreenDepth )", "32"),
    ("K06", "Get ( ScreenScaleFactor )", "2"),
    (
        "K07",
        "ValueCount ( Get ( SystemNICAddress ) ) & \";\" & Length ( GetValue ( Get ( SystemNICAddress ) ; 1 ) )",
        "7;17",
    ),
    ("K08", "Get ( TouchKeyboardState )", "0"),
    (
        "K09",
        "Get ( ScreenWidth ) & \";\" & Get ( ScreenHeight )",
        "1800;1130",
    ),
    (
        "K10",
        "Exact ( Get ( SystemNICAddress ) ; Lower ( Get ( SystemNICAddress ) ) )",
        "1",
    ),
    // The numeric results are numbers (`v < 10 ^ Length ( v )`, CAL-31).
    (
        "types",
        "( Get ( ScreenDepth ) < 10 ^ Length ( Get ( ScreenDepth ) ) ) & ( Get ( ScreenScaleFactor ) < 10 ) & ( Get ( ActiveModifierKeys ) < 0,5 )",
        "111",
    ),
];

/// Without a host: a neutral desktop, nothing of the machine.
const DEFAULTS: &[(&str, &str)] = &[
    ("ActiveModifierKeys", "0"),
    ("GuidedAccessState", ""),
    ("HighContrastState", "0"),
    ("RegionMonitorEvents", ""),
    ("ScreenDepth", ""),
    ("ScreenScaleFactor", ""),
    ("SystemNICAddress", ""),
    ("TouchKeyboardState", "0"),
];

#[test]
fn cal37_device() {
    let loc = fmlocale::fr_fr();
    let mut fail = vec![];
    for (id, src, want) in VECTORS {
        let out = evaluate(src, loc, &mut host());
        let got = out.text(loc);
        if got != *want || out.error != 0 {
            fail.push(format!(
                "{id}: {src} = {got:?} #{}, want {want:?}",
                out.error
            ));
        }
    }
    for (p, want) in DEFAULTS {
        let mut c = MemoryContext {
            current_year: 2026,
            ..MemoryContext::default()
        };
        let out = evaluate(&format!("Get ( {p} )"), loc, &mut c);
        let got = out.text(loc);
        if got != *want || out.error != 0 {
            fail.push(format!("default {p}: {got:?} #{}", out.error));
        }
    }
    let total = VECTORS.len() + DEFAULTS.len();
    println!(
        "CAL-37 vectors: {} passed, {} failed, 0 skipped",
        total - fail.len(),
        fail.len()
    );
    for f in &fail {
        println!("  FAILED: {f}");
    }
    assert!(fail.is_empty());
}
