//! LOC-02 v1.0 §2.1 / §3 G01: `Get ( ApplicationLanguage )` and
//! `Get ( SystemLanguage )` come from the host setting
//! ([`fmlocale::languages`]), the same in fr, de-DE and ja-JP files. One
//! test only: it changes the process-wide setting. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

use cal01::{MemoryContext, Value, evaluate};
use fmlocale::LocaleElements;

fn get(p: &str, loc: &'static LocaleElements) -> String {
    let mut c = MemoryContext {
        current_year: 2026,
        ..MemoryContext::default()
    };
    match evaluate(&format!("Get ( {p} )"), loc, &mut c).result {
        Ok(Value::Text(t)) => t.to_string(),
        r => panic!("{p}: {r:?}"),
    }
}

#[test]
fn loc02_vectors() {
    let files = [fmlocale::fr_fr(), fmlocale::de_de(), fmlocale::ja_jp()];
    let mut n = 0;
    // G01: French in every file, by default.
    for loc in files {
        assert_eq!(get("ApplicationLanguage", loc), "French");
        assert_eq!(get("SystemLanguage", loc), "French");
        n += 1;
    }
    // The host setting, not the file, decides.
    fmlocale::set_languages(fmlocale::Languages {
        application: "English".into(),
        system: "German".into(),
    });
    for loc in files {
        assert_eq!(get("ApplicationLanguage", loc), "English");
        assert_eq!(get("SystemLanguage", loc), "German");
        n += 1;
    }
    fmlocale::set_languages(fmlocale::Languages::default());
    println!("LOC-02 (cal01) vectors: {n} passed, 0 failed, 0 skipped");
}
