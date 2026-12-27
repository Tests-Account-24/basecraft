//! SEC-06 v1.0 §3 (F1–F6) and the §2.2 / §2.3 rules through
//! [`fmstore::fileaccess`], on two synthetic copies `sa` (A) and `sb` (B)
//! of a file `fnd` sharing its identity. No passwords: full access is a
//! flag of the test prompt.
//!
//! B's script `T` is modelled as: *Exécuter script* [`S` of `sa`] =
//! [`check_stored`] on `sa`, then `S` in A's context (A's account and
//! name); `$$R` gets `LastError/ScriptResult;`.
//! Run with `--nocapture` for the summary.

mod common;

use std::collections::BTreeMap;

use common::Tally;
use fmstore::fileaccess::{
    AccessPrompt, AccessSession, AccessStore, FileAccess, FileRef, NOT_AUTHORIZED, ProtectedFile,
    check_open, check_stored, is_protected, prompt_text,
};
use fmstore::tree::ItemKey;

const CREATED: &str = "30/11/2026 10:00:00";
const F5_NOW: &str = "02/12/2026 15:30:00";
const SPEC_PROMPT: &str = "“sb.fmp12” n'est pas autorisé à ouvrir le fichier protégé “sa.fmp12”. Voulez-vous l'autoriser? (L'autorisation est une opération unique qui requiert des privilèges d'accès intégral pour les deux fichiers)";

#[derive(Default)]
struct Prompt {
    shown: Vec<String>,
    yes: bool,
    no_full_access: bool,
}

impl AccessPrompt for Prompt {
    fn ask(&mut self, message: &str) -> bool {
        self.shown.push(message.into());
        self.yes
    }
    fn full_access(&self, _name: &str) -> bool {
        !self.no_full_access
    }
}

fn file(name: &str) -> FileRef {
    FileRef {
        name: name.into(),
        identity: "fnd".into(),
        host: None,
    }
}

fn store(protected: bool) -> BTreeMap<String, ProtectedFile> {
    let mut access = FileAccess::new_file("fnd", "fnd", CREATED);
    access.protected = protected;
    let mut s = BTreeMap::new();
    s.save(&ProtectedFile {
        file: file("sa"),
        access,
    });
    s
}

fn session(open: &[&str], now: &str) -> AccessSession {
    AccessSession {
        open: open.iter().map(|s| s.to_string()).collect(),
        now: now.into(),
        account: "Admin".into(),
    }
}

/// B runs `T` (`capture`) or `T2`: `$$R` after one run.
fn run_t(
    st: &mut BTreeMap<String, ProtectedFile>,
    ses: &mut AccessSession,
    capture: bool,
    p: &mut Prompt,
) -> String {
    let a_account = "Admin";
    match check_stored(st, "sa", &file("sb"), ses, capture, p) {
        Ok(()) => format!("0/ok:{a_account}:sa;"),
        Err(c) => format!("{c}/;"),
    }
}

fn rows(st: &BTreeMap<String, ProtectedFile>) -> Vec<(String, String, String)> {
    st.load("sa")
        .map(|p| p.access.rows)
        .unwrap_or_default()
        .iter()
        .map(|r| (r.files(), r.date.clone(), r.by.clone()))
        .collect()
}

#[test]
fn sec06_vectors() {
    let mut t = Tally::default();
    let t_ = |s: &str| s.to_string();

    // §2.2: a new file.
    let n = FileAccess::new_file("fnd", "fnd", CREATED);
    t.check(
        "§2.2 new file",
        n.protected && !n.same_host && n.rows.len() == 1 && n.rows[0].files() == "fnd",
        || format!("{n:?}"),
    );
    t.check(
        "§2.2 row",
        n.rows[0].date == CREATED && n.rows[0].by == "Admin",
        || format!("{n:?}"),
    );

    // F1: protection off, A and B open.
    let mut st = store(false);
    let mut p = Prompt::default();
    let r = run_t(&mut st, &mut session(&["sa", "sb"], ""), true, &mut p);
    t.check("F1", r == "0/ok:Admin:sa;" && p.shown.is_empty(), || r);

    // F2: on; sb seen under the shared identity → « sb ; fnd ».
    let mut st = store(true);
    let mut p = Prompt::default();
    let first = run_t(&mut st, &mut session(&["sb"], ""), true, &mut p);
    let r = run_t(&mut st, &mut session(&["sa", "sb"], ""), true, &mut p);
    let rw = rows(&st);
    t.check(
        "F2",
        first == "0/ok:Admin:sa;"
            && r == "0/ok:Admin:sa;"
            && rw == vec![(t_("sb ; fnd"), t_(CREATED), t_("Admin"))]
            && p.shown.is_empty(),
        || format!("{first} {r} {rw:?}"),
    );

    // F3: revoked while A and B are still open.
    let mut ses = session(&["sb"], "");
    let opened = run_t(&mut st, &mut ses, true, &mut p);
    let mut sa = st.load("sa").unwrap_or_else(|| ProtectedFile {
        file: file("sa"),
        access: FileAccess::default(),
    });
    let revoked = sa.access.revoke("fnd");
    st.save(&sa);
    let r = run_t(&mut st, &mut ses, true, &mut p);
    t.check(
        "F3",
        opened == "0/ok:Admin:sa;" && revoked && rows(&st).is_empty() && r == "0/ok:Admin:sa;",
        || format!("{opened} {revoked} {r}"),
    );

    // F4: restarted, only B open, with error capture.
    let mut ses = session(&["sb"], F5_NOW);
    let r = run_t(&mut st, &mut ses, true, &mut p);
    t.check(
        "F4",
        r == "825/;" && p.shown.is_empty() && !ses.open.contains("sa"),
        || format!("{r} {:?}", p.shown),
    );

    // F5: T2, without error capture, Oui.
    p.yes = true;
    let r = run_t(&mut st, &mut ses, false, &mut p);
    t.check(
        "F5",
        r == "0/ok:Admin:sa;" && p.shown == vec![SPEC_PROMPT.to_string()],
        || format!("{r} {:?}", p.shown),
    );
    t.check("F5 text", prompt_text("sb", "sa") == SPEC_PROMPT, || {
        prompt_text("sb", "sa")
    });

    // F6: A's list after F5; the revoked `fnd` name does not come back.
    let rw = rows(&st);
    t.check(
        "F6",
        rw == vec![(t_("sb"), t_(F5_NOW), t_("Admin"))],
        || format!("{rw:?}"),
    );

    // §2.3: the check is not repeated on a file already open.
    let mut sa = ProtectedFile {
        file: file("sa"),
        access: FileAccess::new_file("other", "x", CREATED),
    };
    let mut ses = session(&["sb"], F5_NOW);
    let mut p = Prompt::default();
    let a = check_open(&mut sa, &file("sb"), &mut ses, true, &mut p);
    t.check(
        "§2.3 refused, not opened",
        a == Err(NOT_AUTHORIZED),
        || format!("{a:?}"),
    );
    ses.open.insert("sa".into());
    let b = check_open(&mut sa, &file("sb"), &mut ses, true, &mut p);
    t.check("§2.3 already open", b == Ok(()), || format!("{b:?}"));

    // 🔸 Non: 825, no row.
    let mut ses = session(&["sb"], F5_NOW);
    let c = check_open(&mut sa, &file("sb"), &mut ses, false, &mut p);
    t.check(
        "🔸 Non",
        c == Err(NOT_AUTHORIZED) && p.shown.len() == 1 && sa.access.rows.len() == 1,
        || format!("{c:?}"),
    );
    // 🔸 Oui without full access in a file: 825, no row.
    p.yes = true;
    p.no_full_access = true;
    let c = check_open(&mut sa, &file("sb"), &mut ses, false, &mut p);
    t.check(
        "🔸 no full access",
        c == Err(NOT_AUTHORIZED) && sa.access.rows.len() == 1,
        || format!("{c:?}"),
    );

    // 🔸 Same host: a different host is refused even when authorized.
    let mut sa = ProtectedFile {
        file: file("sa"),
        access: FileAccess::new_file("fnd", "fnd", CREATED),
    };
    sa.access.same_host = true;
    let mut remote = file("sb");
    remote.host = Some("h1".into());
    let d = check_open(&mut sa, &remote, &mut session(&[], ""), true, &mut p);
    let e = check_open(&mut sa, &file("sb"), &mut session(&[], ""), true, &mut p);
    t.check(
        "🔸 same host",
        d == Err(NOT_AUTHORIZED) && e == Ok(()),
        || format!("{d:?} {e:?}"),
    );

    // 🔸 Tout réinitialiser; authorize an extra file.
    sa.access.authorize("id2", "autre", F5_NOW, "Admin");
    let two = sa.access.rows.len();
    sa.access.reset_all();
    t.check(
        "🔸 reset all",
        two == 2 && sa.access.rows.is_empty(),
        || format!("{two}"),
    );

    t.report("SEC-06");
    assert!(t.fail.is_empty(), "{:?}", t.fail);
}

/// SCH-05 X40, X41: the option in node `17/04/01`.
#[test]
fn the_option_is_read_from_the_file() {
    let new = common::base();
    assert!(!is_protected(&new));
    let with = |v: &[u8]| {
        let mut b = new.clone();
        let key = [0x17, 0x04, 0x01, 0xF0].map(|k| vec![k]).to_vec();
        fmstore::update::put(&mut b, ItemKey::value(key), v.into(), Default::default()).unwrap();
        is_protected(&b)
    };
    assert!(with(&[0, 0, 0, 1]));
    assert!(with(&[0, 0, 0, 2]), "an unknown value");
    assert!(!with(&[0; 4]));
    assert!(is_protected(b"not a file"));
}
