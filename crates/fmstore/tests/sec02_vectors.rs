//! SEC-02 v1.1 §3 (S1–S13), the §2.1 standard sets, the §2.2 new set and
//! the §2.3 step XML, through [`fmstore::privileges`],
//! [`fmstore::accountsteps`] and [`fmstore::runtime`] on a synthetic file
//! (table `fnd`, 50 records, a text field `t` and a global `g`) with the
//! fictitious accounts `Admin`, `u2` and `u3` and no passwords at all; a
//! wrong password is [`MemAccounts::reject_passwords`]. Each action runs
//! as its own script with error capture on. Run with `--nocapture` for
//! the summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::accountsteps::{AccountAction, AccountStep, MemAccounts, Secret};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::occurrences::read_occurrences;
use fmstore::options::Options;
use fmstore::privileges::{
    Access, AccessList, Commands, NEW_SET_NAME, PrivilegeSet, RecordAccess, RecordOp, standard,
};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record, record_ids};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, FieldRef, GoTo, ScriptDef, Step, commit_records, create_script, delete_record,
    go_to_record, new_record, revert_record, set_error_capture, set_field,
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

/// A calculation whose source is a literal: `"x"` → x. Passwords never
/// reach it.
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

fn add(name: &str, set: u32) -> Step {
    AccountStep {
        name: Some(calc(&format!("\"{name}\""))),
        ..AccountStep::new(AccountAction::Add {
            set,
            change_on_next_login: false,
        })
    }
    .to_step()
}

fn relogin(name: &str, password: Option<&str>) -> Step {
    AccountStep {
        name: Some(calc(&format!("\"{name}\""))),
        password: password.map(|p| Secret(calc(&format!("\"{p}\"")))),
        no_dialog: true,
        ..AccountStep::new(AccountAction::ReLogin)
    }
    .to_step()
}

// ------------------------------------------------------------ §2.1, §2.2

fn sets(t: &mut Tally) {
    let [full, entry, read] = [1, 2, 3].map(|i| some(standard(i), "standard set"));
    t.check(
        "§2.1 names",
        full.name == "[Accès intégral]"
            && entry.name == "[Saisie de données uniquement]"
            && read.name == "[Accès en lecture seule]"
            && [&full, &entry, &read].map(|s| s.get_name())
                == ["[Full Access]", "[Data Entry Only]", "[Read-Only Access]"]
            && standard(4).is_none(),
        String::new,
    );
    t.check(
        "§2.1 not editable",
        [&full, &entry, &read].iter().all(|s| !s.editable),
        String::new,
    );
    t.check(
        "§2.1 four lists",
        full.records == RecordAccess::CreateEditDelete
            && [full.layouts, full.value_lists, full.scripts] == [Access::Modifiable; 3]
            && entry.records == RecordAccess::CreateEditDelete
            && [entry.layouts, entry.value_lists, entry.scripts] == [Access::ViewOnly; 3]
            && read.records == RecordAccess::Custom
            && read.records.label() == "Autorisations d'accès personnalisées..."
            && [read.layouts, read.value_lists, read.scripts] == [Access::ViewOnly; 3]
            && Access::ViewOnly.label(AccessList::Scripts) == "Tous exécutables uniquement"
            && Access::ViewOnly.label(AccessList::ValueLists) == "Toutes visualisables uniquement",
        || format!("{full:?}\n{entry:?}\n{read:?}"),
    );
    // Autres privilèges: ✔ rows of §2.1, in order.
    let want_full = full.other.labelled().map(|l| l.1)
        == [true, true, true, true, true, true, true, false, true, true];
    let limited = [
        true, true, false, false, false, false, false, true, false, true,
    ];
    t.check(
        "§2.1 autres privilèges",
        want_full
            && entry.other.labelled().map(|l| l.1) == limited
            && read.other.labelled().map(|l| l.1) == limited,
        || format!("{:?}", full.other.labelled()),
    );
    t.check(
        "§2.1 commands and extended privileges",
        [&full, &entry, &read]
            .iter()
            .all(|s| s.commands == Commands::All && s.extended == ["fmreauthenticate10"]),
        String::new,
    );
    t.check(
        "§2.1 record access: full and data entry all, read-only none",
        [RecordOp::Edit, RecordOp::Create, RecordOp::Delete]
            .iter()
            .all(|&o| full.allows(o) && entry.allows(o) && !read.allows(o)),
        String::new,
    );

    let n = PrivilegeSet::new(7);
    t.check(
        "§2.2 new set defaults",
        n.name == NEW_SET_NAME
            && n.editable
            && n.records == RecordAccess::NoAccess
            && [n.layouts, n.value_lists, n.scripts] == [Access::NoAccess; 3]
            && n.other.labelled().iter().all(|(l, b)| {
                *b == (*l == "Déconnecter les utilisateurs du serveur en cas d'inactivité")
            })
            && n.extended == ["fmreauthenticate10"]
            && n.commands == Commands::Minimum
            && n.commands.label() == "Minimum de"
            && n.get_name() == NEW_SET_NAME
            && !n.allows(RecordOp::Edit),
        || format!("{n:?}"),
    );
}

// ------------------------------------------------------------ §2.3 XML

fn xml(t: &mut Tally) {
    let add = |set: &str| {
        format!(
            r#"<Step enable="True" id="134" name="Ajouter compte"><DisableStepCollapsed state="False"></DisableStepCollapsed><ChgPwdOnNextLogin value="False"></ChgPwdOnNextLogin><AccountName><Calculation><![CDATA["u2"]]></Calculation></AccountName>{set}<AddAccount><AccountType>FileMaker</AccountType></AddAccount></Step>"#
        )
    };
    let by_id = some(
        AccountStep::from_xml(&add(
            r#"<PrivilegeSet id="2" name="autre nom"></PrivilegeSet>"#,
        )),
        "add by id",
    );
    t.check(
        "§2.3 PrivilegeSet by id, name rewritten",
        by_id.to_xml()
            == add(r#"<PrivilegeSet id="2" name="[Saisie de données uniquement]"></PrivilegeSet>"#),
        || by_id.to_xml(),
    );
    // v1.1: without id, the UI name in any case; "[Lecture seule]" and the
    // English Get name are lost; an id alone takes the current name.
    let set2 = r#"id="2" name="[Saisie de données uniquement]""#;
    let lost = r#"id="0" name="""#;
    for (what, attrs, want) in [
        ("§2.3 unknown name", r#"name="[Lecture seule]""#, lost),
        (
            "S10 UI name",
            r#"name="[Saisie de données uniquement]""#,
            set2,
        ),
        (
            "S11 lower case",
            r#"name="[saisie de données uniquement]""#,
            set2,
        ),
        ("S12 Get name lost", r#"name="[Data Entry Only]""#, lost),
        ("S13 id, no name", r#"id="2""#, set2),
    ] {
        let s = some(
            AccountStep::from_xml(&add(&format!("<PrivilegeSet {attrs}></PrivilegeSet>"))),
            what,
        );
        t.check(
            what,
            s.to_xml() == add(&format!("<PrivilegeSet {want}></PrivilegeSet>")),
            || s.to_xml(),
        );
    }

    let rl = r#"<Step enable="True" id="138" name="Reconnexion"><NoInteract state="True"></NoInteract><DisableStepCollapsed state="False"></DisableStepCollapsed><AccountName><Calculation><![CDATA["u3"]]></Calculation></AccountName><Password><Calculation><![CDATA["<mot de passe fictif>"]]></Calculation></Password></Step>"#;
    let r = some(AccountStep::from_xml(rl), "re-login");
    let shown = format!("{:?}{}", r, r.to_xml());
    t.check(
        "§2.3 re-login: name and opaque password, never shown",
        r.name.as_deref() == Some("\"u3\"")
            && r.password.is_some()
            && r.no_dialog
            && !shown.contains("mot de passe")
            && !shown.contains("Password"),
        || shown.clone(),
    );
    let st = relogin("u3", Some("<mot de passe fictif>"));
    let back = some(AccountStep::from_step(&st), "stored re-login");
    t.check(
        "re-login stored: password kept opaque",
        back.password.is_some() && back.to_step() == st,
        || format!("{back:?}"),
    );
}

// ------------------------------------------------------------ §3

struct File {
    f: Vec<u8>,
    t: FieldRef,
    g: FieldRef,
}

fn file() -> File {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "fnd", WHO, Layout::default()));
    let occurrence = ok(read_occurrences(&f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"));
    let mut field = |name: &str, spec: NewField| {
        let field = ok(create_field(&mut f, T, name, &spec, WHO, Layout::default())).0;
        FieldRef { occurrence, field }
    };
    let t = field("t", NewField::standard(DataType::Text));
    let g = field(
        "g",
        NewField {
            options: Options::PLAIN.with_global(true),
            ..NewField::standard(DataType::Text)
        },
    );
    let info = ok(FieldInfo::from_catalog(&f, T));
    let tf = ok(u16::try_from(t.field));
    for i in 1..=50u32 {
        let mut r = Record::default();
        r.fields
            .entry(tf)
            .or_default()
            .insert(1, format!("nom {i}"));
        ok(create_record(&mut f, T, &r, &info, Layout::default()));
    }
    File { f, t, g }
}

/// Runs each step as its own script (capture on) and logs
/// `label=Get ( LastError )`.
fn run(rt: &mut Runtime, ids: &[(String, u32)], steps: &[&str]) -> String {
    steps
        .iter()
        .map(|label| {
            let id = some(ids.iter().find(|(l, _)| l == label), label).1;
            ok(rt.run(id, Value::empty(), &mut Lit));
            format!("{label}={}", rt.last_error())
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn who(rt: &Runtime) -> String {
    format!(
        "{}/{}/{}",
        rt.account_name(),
        rt.account_privilege_set_name(),
        rt.account_extended_privileges()
    )
}

#[test]
fn sec02_vectors() {
    let mut t = Tally::default();
    sets(&mut t);
    xml(&mut t);

    let File { mut f, t: tf, g } = file();
    let script: Vec<(&str, Step)> = vec![
        ("add_u2", add("u2", 2)),
        ("add_u3", add("u3", 3)),
        ("login_u2", relogin("u2", None)),
        ("login_u3", relogin("u3", None)),
        ("login_U3", relogin("U3", None)),
        ("login_nope", relogin("nope", None)),
        (
            "login_u3_wrong",
            relogin("u3", Some("<mot de passe fictif>")),
        ),
        ("back", relogin("Admin", None)),
        ("goto", go_to_record(GoTo::First)),
        ("set", set_field(tf, calc("\"x\""))),
        ("setg", set_field(g, calc("\"x\""))),
        ("commit", commit_records(false)),
        ("new", new_record()),
        ("revert", revert_record(false)),
        ("del", delete_record(false)),
        ("add_u3_again", add("u3", 3)),
        ("add_U3", add("U3", 3)),
        ("add_empty", add("", 2)),
    ];
    let ids: Vec<(String, u32)> = script
        .iter()
        .enumerate()
        .map(|(i, (label, s))| {
            let def = ScriptDef {
                name: format!("s{i}"),
                in_menu: true,
                full_access: false,
                steps: vec![set_error_capture(true), s.clone()],
            };
            let id = ok(create_script(&mut f, &def, None, WHO, Layout::default()));
            ((*label).to_string(), id)
        })
        .collect();

    let mut rt = ok(Runtime::new(f, Layout::default(), T));
    let total = |rt: &Runtime| ok(record_ids(&rt.file, T)).len();

    // No account store session: everything allowed, as before SEC-02.
    t.check(
        "no session account: no privilege set",
        rt.account_privilege_set_name().is_empty(),
        String::new,
    );

    rt.accounts = Box::new(MemAccounts::logged_in("Admin"));
    let s1 = run(&mut rt, &ids, &["add_u2", "add_u3"]);
    t.check("S1 A", s1 == "add_u2=0; add_u3=0", || s1.clone());

    let r = |rt: &mut Runtime, login: &str| {
        let l = run(rt, &ids, &[login]);
        let w = who(rt);
        let acts = run(
            rt,
            &ids,
            &["goto", "set", "commit", "new", "revert", "del", "back"],
        );
        format!(
            "{}; who={w}; {acts}; now={}",
            l.replace(login, "login"),
            rt.account_name()
        )
    };
    let s2 = r(&mut rt, "login_u3");
    t.check(
        "S2 R as u3",
        s2 == "login=0; who=u3/[Read-Only Access]/fmreauthenticate10; goto=0; set=200; commit=0; new=200; revert=0; del=200; back=0; now=Admin",
        || s2.clone(),
    );
    t.check("S2 nothing changed", total(&rt) == 50, || {
        total(&rt).to_string()
    });

    // §2.1: read-only still writes global fields.
    let g3 = format!(
        "{}; {}; {}",
        run(&mut rt, &ids, &["login_u3"]),
        run(&mut rt, &ids, &["setg"]),
        run(&mut rt, &ids, &["back"])
    );
    t.check(
        "§2.1 read-only writes a global field",
        g3 == "login_u3=0; setg=0; back=0",
        || g3.clone(),
    );

    let s3 = r(&mut rt, "login_u2");
    t.check(
        "S3 R as u2",
        s3 == "login=0; who=u2/[Data Entry Only]/fmreauthenticate10; goto=0; set=0; commit=0; new=0; revert=0; del=0; back=0; now=Admin",
        || s3.clone(),
    );
    t.check("S3 total records 50 → 49", total(&rt) == 49, || {
        total(&rt).to_string()
    });

    let s4 = run(&mut rt, &ids, &["login_nope"]);
    t.check(
        "S4 unknown account",
        s4 == "login_nope=212" && rt.account_name() == "Admin",
        || s4.clone(),
    );

    // S5: the store has no passwords; its flag stands for a wrong one.
    let mut wrong = MemAccounts::logged_in("Admin");
    wrong
        .accounts
        .extend([("u2", 2), ("u3", 3)].map(|(n, set)| {
            (
                n.to_string(),
                fmstore::accountsteps::MemAccount {
                    privilege_set: set,
                    active: true,
                    change_on_next_login: false,
                },
            )
        }));
    let kept = std::mem::replace(
        &mut rt.accounts,
        Box::new(MemAccounts {
            reject_passwords: true,
            ..wrong
        }),
    );
    let s5 = run(&mut rt, &ids, &["login_u3_wrong"]);
    t.check(
        "S5 wrong password",
        s5 == "login_u3_wrong=212" && who(&rt) == "Admin/[Full Access]/fmreauthenticate10",
        || format!("{s5} {}", who(&rt)),
    );
    rt.accounts = kept;

    let s6 = run(&mut rt, &ids, &["login_U3"]);
    t.check(
        "S6 U3, Get ( AccountName ) as typed",
        s6 == "login_U3=0" && rt.account_name() == "U3",
        || format!("{s6} {}", rt.account_name()),
    );
    let again = run(&mut rt, &ids, &["login_U3"]);
    t.check(
        "re-login to the current account",
        again == "login_U3=0",
        || again.clone(),
    );
    let s7 = format!(
        "{}; {}",
        run(&mut rt, &ids, &["back"]),
        run(&mut rt, &ids, &["add_u3_again", "add_U3"])
    );
    t.check(
        "S7 duplicate, any case",
        s7 == "back=0; add_u3_again=12; add_U3=12",
        || s7.clone(),
    );
    let s8 = run(&mut rt, &ids, &["add_empty"]);
    t.check("S8 empty name", s8 == "add_empty=5", || s8.clone());
    t.check(
        "S9 Admin",
        rt.account_privilege_set_name() == "[Full Access]"
            && rt.account_extended_privileges() == "fmreauthenticate10",
        || who(&rt),
    );
    t.check("no alert (capture on)", rt.alerts.is_empty(), String::new);

    t.report("SEC-02 v1.1");
}
