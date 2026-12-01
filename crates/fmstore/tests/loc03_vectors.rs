//! LOC-03 v1.0 vectors: the underline file option (S01–S03), the checker
//! on a synthetic record (S04, S05, *Enregistrer*), the word splitting
//! and the `.upr` user dictionary (S06–S08, round-trip). The main
//! dictionary is a tiny in-test word list. Run with `--nocapture` for the
//! summary.
#![allow(clippy::panic)]

mod common;

use std::collections::HashSet;

use common::Tally;
use fmstore::file_options::{
    FileOptions, read_underline_questionable, set_underline_questionable, underline_questionable,
    write_file_options, write_underline_questionable,
};
use fmstore::header::Header;
use fmstore::spelling::{
    Dictionary, DictionaryMode, STATUS_DONE, STATUS_QUESTIONABLE, SpellCheck, SpellSession,
    UPR_HEADER, UprError, UserDictionary, check, words,
};
use fmstore::tree::{build_items, lookup};
use fmstore::update::Layout;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

struct Words(&'static [&'static str]);

impl Dictionary for Words {
    fn contains(&self, w: &str) -> bool {
        self.0.contains(&w)
    }
    fn suggest(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
}

const MAIN: Words = Words(&[
    "Le", "le", "de", "la", "chat", "est", "sur", "table", "et", "chien", "dort", "dans", "maison",
    "ce",
]);

/// 23 words; questionable at 2, 3, 4, 5, 7 and 9 (§2.3).
const RECORD: &str = "Le o'neil @home e-mail a\"b de strasse la Dupont, \
                      le chat est sur la table et le chien dort dans la maison ce.";

fn option(t: &mut Tally) {
    let mut v = vec![
        0x00, 0x00, 0x84, 0x03, 0x01, 0x01, 0x00, 0x00, 0x02, 0x01, 0x02, 0x00,
    ];
    v.resize(36, 0);
    let before = v.clone();
    t.check(
        "§2.2 on",
        underline_questionable(&v) == Some(true),
        String::new,
    );
    set_underline_questionable(&mut v, false);
    let mut want = before.clone();
    want[3] = 0x13;
    t.check(
        "S01",
        v == want && underline_questionable(&v) == Some(false),
        || format!("{v:02X?}"),
    );
    set_underline_questionable(&mut v, true);
    t.check("S02", v == before, || format!("{v:02X?}"));

    let lay = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], lay));
    ok(write_file_options(&mut f, &FileOptions::default(), lay));
    let raw = |f: &[u8]| ok(lookup(f, &[vec![0x02]], &[0x18])).unwrap_or_default();
    let a = raw(&f);
    ok(write_underline_questionable(&mut f, false, lay));
    let b = raw(&f);
    let changed: Vec<usize> = (0..a.len().max(b.len()))
        .filter(|&i| a.get(i) != b.get(i))
        .collect();
    t.check(
        "S01 in file: only byte 3, 03 → 13",
        changed == [3] && a[3] == 0x03 && b[3] == 0x13,
        || format!("{a:02X?} → {b:02X?}"),
    );
    ok(write_underline_questionable(&mut f, true, lay));
    t.check(
        "S02 in file",
        raw(&f) == a && ok(read_underline_questionable(&f)) == Some(true),
        String::new,
    );
    // S03: the Bip choice is session state only.
    let s = SpellSession {
        beep: true,
        ..SpellSession::default()
    };
    t.check("S03 Bip not stored", s.beep && raw(&f) == a, String::new);
}

fn tokenizer(t: &mut Tally) {
    let cases: &[(&str, &[&str])] = &[
        ("o'neil", &["o'neil"]),
        ("e-mail", &["e-mail"]),
        ("@home", &["@home"]),
        ("a\"b", &["a\"b"]),
        ("jean-pierre Dupontel", &["jean-pierre", "Dupontel"]),
        ("l'école, la rue.", &["l'école", "la", "rue"]),
        ("12 ab - cd", &["ab", "cd"]),
        ("Élan\tzqé", &["Élan", "zqé"]),
    ];
    for (text, want) in cases {
        let got: Vec<&str> = words(text).into_iter().map(|r| &text[r]).collect();
        t.check(&format!("words {text:?}"), got == *want, || {
            format!("{got:?}")
        });
    }
}

fn checker(t: &mut Tally) {
    let mut session = SpellSession::default();
    let user = UserDictionary::default();
    let report = check(RECORD, &MAIN, session.mode.user(&user), &session.ignored);
    let mut dlg = SpellCheck::new(report);
    let want = [
        ("o'neil", 2, 1),
        ("@home", 3, 2),
        ("e-mail", 4, 3),
        ("a\"b", 5, 4),
        ("strasse", 7, 5),
        ("Dupont", 9, 6),
    ];
    for (w, n, d) in want {
        let cur = dlg.current().map(|q| q.word.clone());
        t.check(
            &format!("S04 {w}"),
            cur.as_deref() == Some(w)
                && dlg.checked_text() == format!("{n} mot(s) vérifié(s)")
                && dlg.questionable_text() == format!("{d} Douteux")
                && dlg.status() == STATUS_QUESTIONABLE,
            || format!("{cur:?} {} {}", dlg.checked_text(), dlg.questionable_text()),
        );
        dlg.ignore_all(&mut session);
    }
    t.check(
        "S04 end",
        dlg.finished()
            && dlg.checked_text() == "23 mot(s) vérifié(s)"
            && dlg.questionable_text() == "6 Douteux"
            && dlg.status() == STATUS_DONE
            && STATUS_DONE == "Vérification terminée",
        || format!("{} {}", dlg.checked_text(), dlg.questionable_text()),
    );
    let again = SpellCheck::new(check(
        RECORD,
        &MAIN,
        session.mode.user(&user),
        &session.ignored,
    ));
    t.check(
        "S05 0 Douteux",
        again.finished()
            && again.questionable_text() == "0 Douteux"
            && again.checked_text() == "23 mot(s) vérifié(s)",
        || again.questionable_text(),
    );

    // Enregistrer: Dupontel saved, next is jean-pierre; main-only ignores it.
    let mut user = UserDictionary::default();
    let none = HashSet::new();
    let mut dlg = SpellCheck::new(check("Dupontel jean-pierre", &MAIN, Some(&user), &none));
    ok(dlg.save(&mut user));
    t.check(
        "Enregistrer",
        user.words() == ["Dupontel"]
            && dlg.current().map(|q| q.word.as_str()) == Some("jean-pierre"),
        || format!("{:?}", user.words()),
    );
    let both = check(
        "Dupontel",
        &MAIN,
        DictionaryMode::MainAndUser.user(&user),
        &none,
    );
    let main_only = check(
        "Dupontel",
        &MAIN,
        DictionaryMode::MainOnly.user(&user),
        &none,
    );
    t.check(
        "§2.4 modes",
        both.questionable.is_empty() && main_only.questionable.len() == 1,
        String::new,
    );
}

fn upr(t: &mut Tally) {
    t.check("§2.5 header 47 bytes", UPR_HEADER.len() == 47, String::new);
    let mut d = UserDictionary::default();
    t.check("§2.5 empty", d.to_bytes() == UPR_HEADER, String::new);
    ok(d.add_word("zqxbasecraft"));
    let mut s06 = UPR_HEADER.to_vec();
    s06.extend_from_slice(b"#zqxbasecraft#0\r\n");
    t.check("S06", d.to_bytes() == s06, String::new);
    ok(d.add_word("Élanzqé"));
    let s07 = [
        0x23, 0xC9, 0x6C, 0x61, 0x6E, 0x7A, 0x71, 0xE9, 0x23, 0x30, 0x0D, 0x0A,
    ];
    t.check("S07", d.to_bytes().ends_with(&s07), String::new);
    ok(d.add_word("Dupontel"));
    let mut s08 = UPR_HEADER.to_vec();
    s08.extend_from_slice(b"#Dupontel#0\r\n#zqxbasecraft#0\r\n");
    s08.extend_from_slice(&s07);
    t.check("S08 sorted", d.to_bytes() == s08, || {
        format!("{:?}", d.words())
    });

    let back = UserDictionary::parse(&s08);
    t.check(
        "round-trip",
        back.as_ref().map(UserDictionary::to_bytes).as_deref() == Ok(&s08[..])
            && back.as_ref().map(UserDictionary::words)
                == Ok(vec![
                    "Dupontel".into(),
                    "zqxbasecraft".into(),
                    "Élanzqé".into(),
                ]),
        || format!("{back:?}"),
    );
    println!(
        "  .upr round-trip: {} bytes, words {:?}",
        s08.len(),
        back.as_ref().map(UserDictionary::words).unwrap_or_default()
    );

    t.check(
        "add twice, remove",
        d.add_word("Dupontel") == Ok(false) && d.remove_word("Dupontel") && !d.remove_word("x"),
        String::new,
    );
    t.check(
        "outside Windows-1252 refused",
        d.add_word("Ωmega") == Err(UprError::NotCp1252('Ω'))
            && d.add_word("a#b") == Err(UprError::BadWord)
            && d.add_word("€uro") == Ok(true)
            && d.to_bytes().windows(5).any(|w| w == b"#\x80uro"),
        String::new,
    );
    t.check(
        "bad header",
        UserDictionary::parse(b"#word#0\r\n") == Err(UprError::Header),
        String::new,
    );
}

#[test]
fn loc03_vectors() {
    let mut t = Tally::default();
    option(&mut t);
    tokenizer(&mut t);
    checker(&mut t);
    upr(&mut t);
    t.check(
        "§2.4 default mode",
        SpellSession::default().mode == DictionaryMode::MainAndUser,
        String::new,
    );
    t.report("LOC-03 v1.0");
}
