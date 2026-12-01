//! LOC-02 v1.0: host languages and the file locale's default index
//! language (§2.1, §2.3), day and month names of the files (§2.2).

#[test]
fn loc02_vectors() {
    // G01 default.
    let l = fmlocale::Languages::default();
    assert_eq!(
        (l.application.as_str(), l.system.as_str()),
        ("French", "French")
    );

    // G05: 24 fr / fr-custom, 25 de, 31 ja; G06: the key is 2.
    let idx = fmlocale::default_index_language;
    assert_eq!(idx(fmlocale::fr_fr()), 24);
    assert_eq!(idx(fmlocale::fr_custom()), 24);
    assert_eq!(idx(fmlocale::de_de()), 25);
    assert_eq!(idx(fmlocale::ja_jp()), 31);
    assert_eq!(fmlocale::INDEX_UNICODE, 2);

    // G02 / G03: Monday and February (Sunday-first, January-first).
    for (loc, day, month) in [
        (fmlocale::fr_fr(), "lundi", "février"),
        (fmlocale::de_de(), "Montag", "Februar"),
        (fmlocale::ja_jp(), "月曜日", "2月"),
    ] {
        assert_eq!(
            (loc.day_names[1].as_str(), loc.month_names[1].as_str()),
            (day, month)
        );
    }
    println!("LOC-02 (fmlocale) vectors: 9 passed, 0 failed, 0 skipped");
}
