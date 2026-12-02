//! LOC-01 v1.2 §2.4.1 / §3.7: a formula typed in the Data Viewer is read
//! with the active locale (the French system in state 1, the file in
//! state 0); conversions always follow the file. Also CU03 and CU09
//! (§3.2b) under both states.

use cal01::{MemoryContext, TABLE_MISSING, data_viewer, evaluate};
use fmlocale::{DataEntryOption, LocaleElements, active_locale, system_locale};

const SYSTEM: DataEntryOption = DataEntryOption::AlwaysSystem;
const FILE: DataEntryOption = DataEntryOption::AlwaysFile;

fn dv(src: &str, loc: &'static LocaleElements, data_entry: DataEntryOption) -> String {
    let mut c = MemoryContext {
        current_year: 2026,
        data_entry,
        ..MemoryContext::default()
    };
    data_viewer(src, loc, &mut c)
}

fn all() -> [&'static LocaleElements; 4] {
    [
        fmlocale::fr_fr(),
        fmlocale::de_de(),
        fmlocale::ja_jp(),
        fmlocale::fr_custom(),
    ]
}

fn dot() -> [&'static LocaleElements; 2] {
    [fmlocale::ja_jp(), fmlocale::fr_custom()]
}

#[test]
fn stored_separators() {
    for (l, d, s) in [
        (fmlocale::fr_fr(), ',', ';'),
        (fmlocale::de_de(), ',', ';'),
        (fmlocale::ja_jp(), '.', ','),
        (fmlocale::fr_custom(), '.', ','),
    ] {
        assert_eq!((l.decimal_sep, l.list_sep), (d, s), "{}", l.id_str);
    }
    let sys = system_locale();
    assert_eq!((sys.decimal_sep, sys.list_sep), (',', ';'));
    let (ja, fr) = (fmlocale::ja_jp(), fmlocale::fr_fr());
    assert!(std::ptr::eq(active_locale(ja, fr, SYSTEM), fr));
    assert!(std::ptr::eq(active_locale(ja, fr, FILE), ja));
    // 🔸 "Ask" is taken as state 1.
    assert!(std::ptr::eq(
        active_locale(ja, fr, DataEntryOption::Ask),
        fr
    ));
}

#[test]
fn state_1_system() {
    for l in all() {
        let id = &l.id_str;
        assert_eq!(dv("1.5 + 0", l, SYSTEM), TABLE_MISSING, "FL01 {id}");
        assert_eq!(dv("1,5 + 0", l, SYSTEM), "1,5", "FL02 {id}");
        assert_eq!(dv("Date ( 1 , 2 , 2019 )", l, SYSTEM), "", "{id}");
        assert_ne!(dv("Date ( 1 ; 2 ; 2019 )", l, SYSTEM), "", "{id}");
        assert_eq!(dv("Round ( 1,256 ; 2 )", l, SYSTEM), "1,26", "{id}");
    }
    for l in dot() {
        assert_eq!(dv("GetAsText ( 1,5 )", l, SYSTEM), "1.5", "FL06");
    }
    for l in [fmlocale::fr_fr(), fmlocale::de_de()] {
        assert_eq!(dv("GetAsText ( 1,5 )", l, SYSTEM), "1,5");
    }
    let fc = fmlocale::fr_custom();
    assert_eq!(dv("1.5 + 1", fc, SYSTEM), TABLE_MISSING, "CU03");
    assert_eq!(dv("Date(1,2,2019)", fc, SYSTEM), "", "CU09");
}

#[test]
fn state_0_file() {
    for (l, date) in dot().into_iter().zip(["2019/01/02", "2019-01-02"]) {
        assert_eq!(dv("1.5 + 0", l, FILE), "1.5", "FL03");
        assert_eq!(dv("1,5 + 0", l, FILE), "", "FL04");
        assert_eq!(dv("Date ( 1 , 2 , 2019 )", l, FILE), date, "FL05");
        assert_eq!(dv("Date ( 1 ; 2 ; 2019 )", l, FILE), date);
        assert_eq!(dv("Round ( 1.256 ; 2 )", l, FILE), "1.26");
        assert_eq!(dv("GetAsNumber ( \"1.5\" )", l, FILE), "1.5");
        assert_eq!(dv("GetAsNumber ( \"1,5\" )", l, FILE), "15");
    }
    let fc = fmlocale::fr_custom();
    assert_eq!(dv("1.5 + 1", fc, FILE), "2.5", "CU03");
    assert_eq!(dv("Date(1,2,2019)", fc, FILE), "2019-01-02", "CU09");
}

/// `Evaluate` reads with the file locale whatever the state (CAL-01 §2.5).
#[test]
fn evaluate_uses_file() {
    let fc = fmlocale::fr_custom();
    let mut c = MemoryContext::default();
    assert_eq!(evaluate("1.5 + 1", fc, &mut c).text(fc), "2.5");
    assert_eq!(
        dv("Evaluate ( \"1.5 + 1\" )", fc, SYSTEM),
        "2,5",
        "a number result shows the system decimal in state 1"
    );
}
