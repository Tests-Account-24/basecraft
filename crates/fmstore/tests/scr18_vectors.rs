//! SCR-18 v1.0 §3 (A01–A06), the §2.2 clipboard XML and the §2.3
//! storage, through [`fmstore::accountsteps`] and [`fmstore::runtime`]
//! on a synthetic file with fictitious accounts and no passwords at all.
//! Each §2.4 step runs as its own script with error capture on. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::accountsteps::{
    ACCOUNT_STEPS, ADD_ACCOUNT, AccountAction, AccountStep, AccountStore, CHANGE_PASSWORD,
    DELETE_ACCOUNT, ENABLE_ACCOUNT, MemAccounts, RE_LOGIN, RESET_ACCOUNT_PASSWORD,
    account_privilege_set_name, privilege_set_ref,
};
use fmstore::header::Header;
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, ScriptDef, Step, create_script, encode_step, read_scripts, set_error_capture,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn some<T>(o: Option<T>, what: &str) -> T {
    o.unwrap_or_else(|| panic!("missing {what}"))
}

/// A calculation whose source is a literal: `"x"` → x.
struct Lit;

impl Calc for Lit {
    fn eval(&mut self, f: &scripts::Calc, _rt: &mut Runtime) -> Result<Value, u16> {
        let s = String::from_utf8_lossy(&f.source);
        Ok(Value::Text(s.trim_matches('"').to_string()))
    }
    fn text(&self, v: &Value) -> String {
        v.to_text(fmlocale::fr_fr())
    }
    fn truth(&self, _v: &Value) -> bool {
        false
    }
}

fn calc(s: &str) -> scripts::Calc {
    scripts::Calc {
        source: s.as_bytes().to_vec(),
        exec: s.as_bytes().to_vec(),
    }
}

fn stored(action: AccountAction, name: Option<&str>, given: bool, no_dialog: bool) -> Step {
    AccountStep {
        name: name.map(|n| calc(&format!("\"{n}\""))),
        option_given: given,
        no_dialog,
        ..AccountStep::new(action)
    }
    .to_step()
}

fn add(name: &str, set: u32, chg: bool) -> Step {
    stored(
        AccountAction::Add {
            set,
            change_on_next_login: chg,
        },
        Some(name),
        true,
        false,
    )
}

// ------------------------------------------------------------ §2.2

const DEFAULTS: [&str; 6] = [
    r#"<Step enable="True" id="83" name="Modifier mot de passe"><NoInteract state="False"></NoInteract><DisableStepCollapsed state="False"></DisableStepCollapsed></Step>"#,
    r#"<Step enable="True" id="134" name="Ajouter compte"><DisableStepCollapsed state="False"></DisableStepCollapsed><ChgPwdOnNextLogin value="False"></ChgPwdOnNextLogin><AddAccount><AccountType>FileMaker</AccountType></AddAccount></Step>"#,
    r#"<Step enable="True" id="135" name="Supprimer compte"><DisableStepCollapsed state="False"></DisableStepCollapsed></Step>"#,
    r#"<Step enable="True" id="136" name="Réinit. mot de passe compte"><DisableStepCollapsed state="False"></DisableStepCollapsed><ChgPwdOnNextLogin value="False"></ChgPwdOnNextLogin></Step>"#,
    r#"<Step enable="True" id="137" name="Activer compte"><DisableStepCollapsed state="False"></DisableStepCollapsed><AccountOperation value="Activate"></AccountOperation></Step>"#,
    r#"<Step enable="True" id="138" name="Reconnexion"><NoInteract state="False"></NoInteract><DisableStepCollapsed state="False"></DisableStepCollapsed></Step>"#,
];

fn xml(t: &mut Tally) {
    for d in DEFAULTS {
        let s = some(AccountStep::from_xml(d), "default step");
        t.check(
            &format!("default XML {}", s.code()),
            s.to_xml() == d && s.name.is_none(),
            || s.to_xml(),
        );
        // Defaults store all zeros, no flags, no part (§2.3).
        let r = AccountStep {
            name: None,
            ..AccountStep::new(s.action)
        }
        .to_step();
        let b = ok(encode_step(&Step { number: 1, ..r }));
        t.check(
            &format!("default record {}", s.code()),
            b[6..16] == [0; 10] && b[22..] == [0; 6],
            || format!("{b:02X?}"),
        );
    }

    // With options: order of §2.2, round trip.
    let add_xml = r#"<Step enable="True" id="134" name="Ajouter compte"><DisableStepCollapsed state="False"></DisableStepCollapsed><ChgPwdOnNextLogin value="True"></ChgPwdOnNextLogin><AccountName><Calculation><![CDATA["acc_t1"]]></Calculation></AccountName><PrivilegeSet id="3" name="[Accès en lecture seule]"></PrivilegeSet><AddAccount><AccountType>FileMaker</AccountType></AddAccount></Step>"#;
    let s = some(AccountStep::from_xml(add_xml), "add");
    t.check(
        "add with options round trip",
        s.to_xml() == add_xml
            && s.option_given
            && s.action
                == AccountAction::Add {
                    set: 3,
                    change_on_next_login: true,
                },
        || s.to_xml(),
    );
    // A password element pasted is not kept (§2.2).
    let with_pwd = add_xml.replace(
        "<AddAccount>",
        "<Password><Calculation><![CDATA[\"<mot de passe fictif>\"]]></Calculation></Password><AddAccount>",
    );
    let p = some(AccountStep::from_xml(&with_pwd), "add+pwd");
    t.check(
        "password element dropped",
        p.to_xml() == add_xml && !p.to_xml().contains("Password"),
        || p.to_xml(),
    );
    let en = r#"<Step enable="True" id="137" name="Activer compte"><DisableStepCollapsed state="False"></DisableStepCollapsed><AccountName><Calculation><![CDATA["acc_t1"]]></Calculation></AccountName><AccountOperation value="Deactivate"></AccountOperation></Step>"#;
    let e = some(AccountStep::from_xml(en), "enable");
    t.check(
        "enable deactivate round trip",
        e.to_xml() == en && e.action == AccountAction::Enable { deactivate: true },
        || e.to_xml(),
    );
    let rl = r#"<Step enable="True" id="138" name="Reconnexion"><NoInteract state="True"></NoInteract><DisableStepCollapsed state="False"></DisableStepCollapsed><AccountName><Calculation><![CDATA["acc_t1"]]></Calculation></AccountName></Step>"#;
    let r = some(AccountStep::from_xml(rl), "relogin");
    t.check(
        "re-login without dialog round trip",
        r.to_xml() == rl && r.no_dialog,
        || r.to_xml(),
    );

    // Privilege set by number or UI name, any case (SEC-02 v1.1); unknown
    // ones and the English Get names → id 0, name "".
    let refs = [
        (Some("1"), None, 1),
        (Some("2"), None, 2),
        (Some("3"), None, 3),
        (None, Some("[Accès intégral]"), 1),
        (None, Some("[Saisie de données uniquement]"), 2),
        (None, Some("[Accès en lecture seule]"), 3),
        (None, Some("[accès intégral]"), 1),
        (None, Some("[ACCÈS EN LECTURE SEULE]"), 3),
        (None, Some("[Full Access]"), 0),
        (Some("9"), None, 0),
    ];
    for (id, name, want) in refs {
        t.check(
            &format!("set ref {id:?}/{name:?}"),
            privilege_set_ref(id, name) == want,
            || privilege_set_ref(id, name).to_string(),
        );
    }
    let old = r#"id="3" name="[Accès en lecture seule]""#;
    let a05 = add_xml.replace(old, r#"id="0" name="""#);
    let s = some(
        AccountStep::from_xml(&add_xml.replace(old, r#"id="4""#)),
        "A05",
    );
    t.check("A05 id 4 → id 0 name \"\"", s.to_xml() == a05, || {
        s.to_xml()
    });
    t.check(
        "Get ( AccountPrivilegeSetName ) set 1",
        account_privilege_set_name(1) == Some("[Full Access]"),
        String::new,
    );
}

// ------------------------------------------------------------ §2.3

fn storage(t: &mut Tally) {
    t.check(
        "A01 codes",
        ACCOUNT_STEPS == [134, 135, 136, 137, 83, 138]
            && [
                ADD_ACCOUNT,
                DELETE_ACCOUNT,
                RESET_ACCOUNT_PASSWORD,
                ENABLE_ACCOUNT,
                CHANGE_PASSWORD,
                RE_LOGIN,
            ] == ACCOUNT_STEPS,
        String::new,
    );
    let rec = |s: &Step| {
        ok(encode_step(&Step {
            number: 1,
            ..s.clone()
        }))
    };

    let a02 = add("acc_t1", 3, true);
    let b = rec(&a02);
    t.check(
        "A02 add set 3, change on next login",
        b[6..9] == [0x02, 0x01, 0x03]
            && b[9..16] == [0; 7]
            && b[22..26] == [0, 1, 0, 0]
            && b[26..] == [0x40, 0x02]
            && a02.parts.keys().eq([&0]),
        || format!("{b:02X?}"),
    );
    let none = rec(&add("acc_t2", 0, false));
    t.check(
        "add with no set: 02 01 00",
        none[6..9] == [0x02, 0x01, 0x00],
        || format!("{none:02X?}"),
    );
    let en = |d| {
        rec(&stored(
            AccountAction::Enable { deactivate: d },
            Some("acc_t1"),
            true,
            false,
        ))
    };
    let (de, ac) = (en(true), en(false));
    t.check(
        "A03 enable deactivate / activate",
        de[22..26] == [0, 1, 0, 0] && ac[22..26] == [0; 4],
        || format!("{de:02X?} {ac:02X?}"),
    );
    let reset = rec(&stored(
        AccountAction::ResetPassword {
            change_on_next_login: true,
        },
        Some("acc_t1"),
        true,
        false,
    ));
    t.check(
        "reset change on next login",
        reset[22..26] == [0, 1, 0, 0] && reset[26..] == [0x40, 0x02],
        || format!("{reset:02X?}"),
    );
    let del = rec(&stored(AccountAction::Delete, Some("acc_t1"), false, false));
    t.check(
        "delete: zeros, flags 4000",
        del[6..20] == [0; 14] && del[22..26] == [0; 4] && del[26..] == [0x40, 0x00],
        || format!("{del:02X?}"),
    );
    let cp = rec(&stored(AccountAction::ChangePassword, None, false, true));
    let rl = rec(&stored(AccountAction::ReLogin, Some("acc_t1"), false, true));
    t.check(
        "A04 change password / re-login without dialog",
        cp[26..] == [0x00, 0x80] && rl[26..] == [0x40, 0x80],
        || format!("{cp:02X?} {rl:02X?}"),
    );

    // Reader: back to the same options; flag 0002 does not change them.
    let back = some(AccountStep::from_step(&a02), "A02 back");
    t.check(
        "reader A02",
        back.action
            == AccountAction::Add {
                set: 3,
                change_on_next_login: true,
            }
            && back.to_step() == a02,
        || format!("{back:?}"),
    );
    let mut no2 = a02.clone();
    no2.flags &= !0x0002;
    t.check(
        "flag 0002 ignored",
        AccountStep::from_step(&no2).map(|s| s.action) == Some(back.action),
        String::new,
    );
}

// ------------------------------------------------------------ §2.4

#[test]
fn scr18_vectors() {
    let mut t = Tally::default();
    xml(&mut t);
    storage(&mut t);

    let deact = |n: &str| {
        stored(
            AccountAction::Enable { deactivate: true },
            Some(n),
            true,
            false,
        )
    };
    let act = |n: &str| {
        stored(
            AccountAction::Enable { deactivate: false },
            Some(n),
            true,
            false,
        )
    };
    let reset = |n: &str| {
        stored(
            AccountAction::ResetPassword {
                change_on_next_login: true,
            },
            Some(n),
            true,
            false,
        )
    };
    let del = |n: &str| stored(AccountAction::Delete, Some(n), false, false);
    let plan: Vec<(&str, Step, u16)> = vec![
        ("add acc_t1 set 3", add("acc_t1", 3, false), 0),
        ("add acc_t1 again", add("acc_t1", 3, false), 12),
        ("add empty name", add("", 3, false), 5),
        ("add acc_t2 no set", add("acc_t2", 0, false), 5),
        ("reset acc_t1", reset("acc_t1"), 0),
        ("deactivate acc_t1", deact("acc_t1"), 0),
        ("activate acc_t1", act("acc_t1"), 0),
        ("deactivate nope", deact("nope"), 212),
        ("reset nope", reset("nope"), 212),
        ("delete nope", del("nope"), 212),
        ("delete acc_t1", del("acc_t1"), 0),
        ("delete acc_t1 again", del("acc_t1"), 212),
        ("delete acc_t2", del("acc_t2"), 212),
        (
            "change password (🔸)",
            stored(AccountAction::ChangePassword, None, false, true),
            0,
        ),
        // SEC-02 §2.3: Re-Login runs; acc_t1 is gone by now.
        (
            "re-login deleted acc_t1",
            stored(AccountAction::ReLogin, Some("acc_t1"), false, true),
            212,
        ),
        (
            "re-login current Admin",
            stored(AccountAction::ReLogin, Some("Admin"), false, true),
            0,
        ),
        ("deactivate current Admin", deact("Admin"), 217),
        ("delete current Admin", del("Admin"), 217),
    ];

    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "fnd", WHO, Layout::default()));
    let ids: Vec<u32> = plan
        .iter()
        .enumerate()
        .map(|(i, (_, s, _))| {
            let def = ScriptDef {
                name: format!("s{i}"),
                in_menu: true,
                full_access: false,
                steps: vec![set_error_capture(true), s.clone()],
            };
            ok(create_script(&mut f, &def, None, WHO, Layout::default()))
        })
        .collect();

    let back = ok(read_scripts(&f));
    let same = plan.iter().zip(&ids).all(|((_, s, _), id)| {
        let b = some(back[id].steps.last(), "step");
        AccountStep::from_step(b) == AccountStep::from_step(s) && b.parts == s.parts
    });
    t.check("stored steps round trip", same, String::new);

    let mut rt = ok(Runtime::new(f, Layout::default(), T));
    rt.accounts = Box::new(MemAccounts::logged_in("Admin"));
    for ((label, _, want), id) in plan.iter().zip(&ids) {
        ok(rt.run(*id, Value::empty(), &mut Lit));
        let e = rt.last_error();
        t.check(&format!("A06 {label} → {want}"), e == *want, || {
            format!("got {e}")
        });
    }
    t.check("no alert (capture on)", rt.alerts.is_empty(), String::new);

    // The in-memory catalogue: Admin kept, acc_t1 gone.
    let mut m = MemAccounts::logged_in("Admin");
    let codes: Vec<u16> = [add("acc_t1", 3, true), reset("acc_t1"), deact("acc_t1")]
        .iter()
        .map(|s| {
            let a = some(AccountStep::from_step(s), "step");
            fmstore::accountsteps::run(&a.action, Some("acc_t1"), &mut m)
        })
        .collect();
    let acc = m.accounts.get("acc_t1").copied();
    t.check(
        "catalogue effects",
        codes == [0, 0, 0]
            && acc.is_some_and(|a| a.privilege_set == 3 && !a.active && a.change_on_next_login),
        || format!("{codes:?} {acc:?}"),
    );

    // SEC-01 v1.2 L20: on a read-only file every account step but
    // Re-Login gives 6 and changes nothing.
    let mut ro = MemAccounts::logged_in("Admin");
    ro.add("acc_t2", 3, false);
    ro.read_only = true;
    let before = ro.clone();
    let add = AccountAction::Add {
        set: 3,
        change_on_next_login: false,
    };
    let mut codes: Vec<u16> = [
        AccountAction::Delete,
        AccountAction::ResetPassword {
            change_on_next_login: false,
        },
        AccountAction::Enable { deactivate: false },
        AccountAction::Enable { deactivate: true },
        AccountAction::ChangePassword,
    ]
    .iter()
    .map(|a| fmstore::accountsteps::run(a, Some("acc_t2"), &mut ro))
    .collect();
    codes.push(fmstore::accountsteps::run(&add, Some("zz1"), &mut ro));
    t.check(
        "L20 read-only file: 6 each, unchanged",
        codes == [6; 6] && ro == before,
        || format!("{codes:?}"),
    );
    // SEC-01 v1.4 L26: 6 is the last check: Add Account with an empty
    // name gives 5, Delete Account of an absent name 212.
    let l26 = [
        fmstore::accountsteps::run(&add, Some(""), &mut ro),
        fmstore::accountsteps::run(&AccountAction::Delete, Some("zz1"), &mut ro),
    ];
    t.check(
        "L26 read-only file: 5, 212 before 6",
        l26 == [5, 212] && ro == before,
        || format!("{l26:?}"),
    );
    t.check(
        "L20 Re-Login still runs",
        fmstore::accountsteps::run(&AccountAction::ReLogin, Some("acc_t2"), &mut ro) == 0,
        String::new,
    );

    t.report("SCR-18");
}
