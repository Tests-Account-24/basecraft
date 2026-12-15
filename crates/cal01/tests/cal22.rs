//! CAL-22 v1.0: the Mobile functions on a desktop, through the Data Viewer
//! text and `EvaluationError`. Run with `--nocapture` for the summary.

use cal01::{MemoryContext, data_viewer};

fn dv(src: &str) -> String {
    data_viewer(src, fmlocale::fr_fr(), &mut MemoryContext::default())
}

/// Every expression: (expression, Data Viewer text, `EvaluationError`).
const VECTORS: &[(&str, &str, &str)] = &[
    // §3
    ("Location ( 100 ; 5 )", "", "0"),
    ("LocationValues ( 100 ; 5 )", "", "0"),
    ("GetSensor ( \"battery\" )", "?", "1208"),
    ("GetSensor ( \"batteryLevel\" )", "", "0"),
    ("GetSensor ( \"location\" ; 100 )", "", "0"),
    ("GetSensor ( \"zzz\" )", "?", "1208"),
    ("GetSensor ( \"\" )", "?", "1208"),
    (
        "RangeBeacons ( \"E2C56DB5-DFFB-48D2-B060-D0F5A71096E0\" ; 2 )",
        "",
        "0",
    ),
    ("GetAVPlayerAttribute ( \"playbackState\" )", "", "0"),
    ("GetAVPlayerAttribute ( \"zzz\" )", "", "0"),
    ("GetSensor ( \"BATTERYLEVEL\" )", "", "0"),
    ("GetSensor ( \" attitude\" )", "", "0"),
    ("GetSensor ( \"heading\" )", "", "0"),
    // §2: no argument checked.
    ("Location ( -1 ; -1 )", "", "0"),
    ("Location ( \"\" ; \"\" )", "", "0"),
    ("RangeBeacons ( \"zz\" )", "", "0"),
    ("RangeBeacons ( \"\" )", "", "0"),
    ("GetAVPlayerAttribute ( \"position\" )", "", "0"),
    ("GetAVPlayerAttribute ( \"duration\" )", "", "0"),
    ("GetAVPlayerAttribute ( \"state\" )", "", "0"),
    ("GetAVPlayerAttribute ( \"\" )", "", "0"),
    // §2.1: the other recognised names, case and spaces.
    ("GetSensor ( \"locationValues\" )", "", "0"),
    ("GetSensor ( \"rotationRate\" )", "", "0"),
    ("GetSensor ( \"magneticField\" )", "", "0"),
    ("GetSensor ( \"airPressure\" )", "", "0"),
    ("GetSensor ( \"stepCount\" ; 1 )", "", "0"),
    ("GetSensor ( \"location\" ; \"abc\" )", "", "0"),
    ("GetSensor ( \"batterylevel\" )", "", "0"),
    ("GetSensor ( \"attitude \" )", "", "0"),
    // §2.1: rejected names.
    ("GetSensor ( \"battery\" ; \"x\" )", "?", "1208"),
    ("GetSensor ( \"batteryState\" )", "?", "1208"),
    ("GetSensor ( \"magneticHeading\" )", "?", "1208"),
    ("GetSensor ( \"trueHeading\" )", "?", "1208"),
    ("GetSensor ( \"acceleration\" )", "?", "1208"),
    ("GetSensor ( \"gravity\" )", "?", "1208"),
    ("GetSensor ( \"relativeAltitude\" )", "?", "1208"),
    ("GetSensor ( \"pressure\" )", "?", "1208"),
    ("GetSensor ( \"stepCountFromDate\" )", "?", "1208"),
    ("GetSensor ( \"pedometer\" )", "?", "1208"),
    ("GetSensor ( \"gyroscope\" )", "?", "1208"),
];

/// Derived checks: (expression, Data Viewer text).
const DERIVED: &[(&str, &str)] = &[
    ("IsEmpty ( Location ( 100 ; 5 ) )", "1"),
    ("Length ( Location ( 100 ; 5 ) )", "0"),
    ("ValueCount ( LocationValues ( 100 ; 5 ) )", "0"),
    ("GetAsText ( GetSensor ( \"battery\" ) )", "?"),
    ("GetAsNumber ( GetSensor ( \"battery\" ) )", "?"),
];

#[test]
fn cal22() {
    for (src, want, err) in VECTORS {
        assert_eq!(dv(src), *want, "{src}");
        assert_eq!(dv(&format!("EvaluationError ( {src} )")), *err, "{src}");
    }
    for (src, want) in DERIVED {
        assert_eq!(dv(src), *want, "{src}");
    }
    let n = VECTORS.len() + DERIVED.len();
    println!("CAL-22: {n}/{n} expressions pass");
}

/// CAL-01 v1.4.1 §2.9: the Data Viewer shows no error message; a refused
/// formula is blank, and an unknown name reads `<Table manquante>`.
#[test]
fn cal01_v141_refused_formulas_blank() {
    for src in [
        "Zzz ( 1 )",
        "1 2",
        "Abs ( 1 ; 2 )",
        "Abs ( 1",
        "\"abc",
        "1 +",
    ] {
        assert_eq!(dv(src), "", "{src}");
    }
    assert_eq!(dv("zzzField"), "<Table manquante>");
}
