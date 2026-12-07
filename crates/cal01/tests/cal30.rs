//! CAL-30 v1.0 §3: the session and account `Get` functions. The host's
//! session (G01–G07) is built with cal01's rules (set names, sorted
//! keywords, account type, days remaining) and given through the context;
//! the types (G14, G15) and the local file's values (G10, G11) are cal01's.

use cal01::{MemoryContext, Value, evaluate};

/// A session as a host gives it: (account name, guest, set id, set name,
/// keywords, expiry days, seconds since the password was set, full-access
/// script with [Full Access]'s keywords).
struct S<'a> {
    name: &'a str,
    guest: bool,
    set: (u32, &'a str),
    keywords: &'a [&'a str],
    expiry: u32,
    elapsed: i64,
    full: Option<&'a [&'a str]>,
}

fn host(s: &S<'_>) -> MemoryContext {
    let name = if s.guest {
        cal01::GUEST_ACCOUNT_NAME
    } else {
        s.name
    };
    let set = cal01::privilege_set_get_name(s.set.0, s.set.1);
    let ext = cal01::extended_privileges_get(s.keywords);
    let (cur_set, cur_ext) = match s.full {
        Some(k) => (
            cal01::privilege_set_get_name(1, ""),
            cal01::extended_privileges_get(k),
        ),
        None => (set.clone(), ext.clone()),
    };
    let t = |v: &str| Value::Text(v.into());
    MemoryContext {
        gets: vec![
            ("AccountName".into(), t(name)),
            ("AccountType".into(), t(cal01::account_type(s.guest))),
            ("AccountPrivilegeSetName".into(), t(&set)),
            ("CurrentPrivilegeSetName".into(), t(&cur_set)),
            ("AccountExtendedPrivileges".into(), t(&ext)),
            ("CurrentExtendedPrivileges".into(), t(&cur_ext)),
            (
                "AccountPasswordDaysRemaining".into(),
                t(&cal01::password_days_remaining(s.expiry, s.elapsed).to_string()),
            ),
            ("PersistentID".into(), t(&cal01::persistent_id(&[0xAB; 16]))),
        ],
        current_year: 2026,
        ..MemoryContext::default()
    }
}

const ROW: &str = "Get ( AccountName ) & \"|\" & Get ( AccountType ) & \"|\" & Get ( AccountPrivilegeSetName ) & \"|\" & Get ( CurrentPrivilegeSetName ) & \"|\" & Substitute ( Get ( AccountExtendedPrivileges ) ; ¶ ; \",\" ) & \"|\" & Substitute ( Get ( CurrentExtendedPrivileges ) ; ¶ ; \",\" ) & \"|\" & Get ( AccountPasswordDaysRemaining )";

const RE: &[&str] = &["fmreauthenticate10"];
const PX: &[&str] = &["fmwebdirect", "fmapp", "fmreauthenticate10"];

#[test]
fn cal30_sessions() {
    let loc = fmlocale::fr_fr();
    let s = |name, guest, set, keywords, expiry, elapsed, full| S {
        name,
        guest,
        set,
        keywords,
        expiry,
        elapsed,
        full,
    };
    let day = 86_400 - 1; // set the day before, less than 24 h ago
    let cases = [
        (
            "G01",
            s("Admin", false, (1, "[Accès intégral]"), RE, 0, 0, None),
            "Admin|FileMaker File|[Full Access]|[Full Access]|fmreauthenticate10|fmreauthenticate10|-1",
        ),
        (
            "G02",
            s("k5", false, (3, "[Accès en lecture seule]"), RE, 0, 0, None),
            "k5|FileMaker File|[Read-Only Access]|[Read-Only Access]|fmreauthenticate10|fmreauthenticate10|-1",
        ),
        (
            "G03",
            s(
                "d2",
                false,
                (2, "[Saisie de données uniquement]"),
                RE,
                0,
                0,
                None,
            ),
            "d2|FileMaker File|[Data Entry Only]|[Data Entry Only]|fmreauthenticate10|fmreauthenticate10|-1",
        ),
        (
            "G04",
            s(
                "[Invité]",
                true,
                (3, "[Accès en lecture seule]"),
                RE,
                0,
                0,
                None,
            ),
            "[Guest]|Guest|[Read-Only Access]|[Read-Only Access]|fmreauthenticate10|fmreauthenticate10|-1",
        ),
        (
            "G05",
            s("k5", false, (4, "PX"), PX, 30, day, None),
            "k5|FileMaker File|PX|PX|fmapp,fmreauthenticate10,fmwebdirect|fmapp,fmreauthenticate10,fmwebdirect|30",
        ),
        (
            "G06",
            s("k5", false, (4, "PX"), PX, 30, day, Some(RE)),
            "k5|FileMaker File|PX|[Full Access]|fmapp,fmreauthenticate10,fmwebdirect|fmreauthenticate10|30",
        ),
    ];
    for (id, sess, want) in &cases {
        let out = evaluate(ROW, loc, &mut host(sess));
        assert_eq!((out.text(loc).as_str(), out.error), (*want, 0), "{id}");
    }
    // G07: Admin in G05's file (no expiry on [Full Access]).
    let g07 = s("Admin", false, (1, ""), RE, 0, 9_999_999, None);
    let out = evaluate("Get ( AccountPasswordDaysRemaining )", loc, &mut host(&g07));
    assert_eq!(out.text(loc), "-1");
    // G15: -1 is a number.
    let out = evaluate(
        "Get ( AccountPasswordDaysRemaining ) < 0,5",
        loc,
        &mut host(&g07),
    );
    assert_eq!(out.text(loc), "1");
    // G12: 32 upper-case hexadecimal digits.
    let out = evaluate("Get ( PersistentID )", loc, &mut host(&g07));
    let id = out.text(loc);
    assert_eq!(id.len(), 32);
    assert!(id.chars().all(|c| matches!(c, '0'..='9' | 'A'..='F')));
}

/// G10, G11, G14 and the types without a host: a local file.
#[test]
fn cal30_local_file() {
    let loc = fmlocale::fr_fr();
    let mut c = MemoryContext {
        current_year: 2026,
        ..MemoryContext::default()
    };
    for (src, want) in [
        ("Length ( Get ( AccountGroupName ) )", "0"),
        ("Length ( Get ( SessionIdentifier ) )", "0"),
        ("Get ( UseSystemFormatsState )", "1"),
        ("Get ( UseSystemFormatsState ) = 1,0", "1"),
    ] {
        let out = evaluate(src, loc, &mut c);
        assert_eq!((out.text(loc).as_str(), out.error), (want, 0), "{src}");
    }
    assert_eq!(cal01::password_days_remaining(30, 86_400), 29);
    assert_eq!(cal01::password_days_remaining(0, 86_400), -1);
}
