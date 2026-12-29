//! The account script steps: Add Account, Delete Account, Reset Account
//! Password, Enable Account, Change Password and Re-Login. Each is allowed
//! only as FileMaker allows it (`engine::Database` checks the privileges:
//! full access, or "manage accounts" for accounts outside [Full Access];
//! Change Password needs the set's "change password" privilege), and
//! returns FileMaker's error codes (9, 12, 206, 208, 209, 212, 217…).
//!
//! Parameter storage, as FileMaker 26 writes these steps (`docs/FORMAT.md`
//! §8): the account name (Change Password: the old password) at
//! `[128].[5]`, the password (the new one) at `[129].[5]`, Add Account's
//! privilege set inline at byte 6, and in bytes 22–23 "user must change
//! password" (Add Account, Reset Account Password) or "deactivate"
//! (Enable Account). Option `0x80` = without dialog (Re-Login, Change
//! Password).

use fmp12::scripts::{Calc, FieldRef, Step};

use crate::{Engine, Frame, Host};

pub const CHANGE_PASSWORD: u16 = 83;
pub const ADD_ACCOUNT: u16 = 134;
pub const DELETE_ACCOUNT: u16 = 135;
pub const RESET_ACCOUNT_PASSWORD: u16 = 136;
pub const ENABLE_ACCOUNT: u16 = 137;
pub const RE_LOGIN: u16 = 138;

/// The login dialog's labels and button (SEC-01 §2.3).
const LOGIN_LABELS: [&str; 2] = ["Nom de compte :", "Mot de passe :"];
const LOGIN_BUTTON: &str = "Se connecter";

/// Bytes 22–23 of the step: 1 = must change password / deactivate.
fn flag(s: &Step) -> bool {
    s.raw.get(22..24).is_some_and(|b| b != [0, 0])
}

/// The privilege set of Add Account: inline reference at byte 6
/// (`01` + path integer).
fn inline_set(s: &Step) -> Option<u32> {
    let len = *s.raw.get(6)? as usize;
    let b = s.raw.get(7..7 + len)?;
    match b {
        [1, rest @ ..] => fmp12::path_int(rest),
        _ => None,
    }
}

impl Engine {
    /// Text of calculation parameter `p`.
    fn param_text(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        s: &Step,
        p: u32,
    ) -> Result<String, u32> {
        Ok(match s.raw_params.calc(p) {
            Some(Calc(t)) => self.eval(host, frame, &Calc(t))?.to_text(),
            None => String::new(),
        })
    }

    /// Change Password with its dialog (SEC-01 v1.4 L27): the dialog is
    /// shown first, whatever the file; its answer is
    /// [`Engine::answer_change_password`]. v1.5 (L29): pre-filled with the
    /// step's old password, and its new one as new and confirmation.
    pub(crate) fn change_password_dialog(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        s: &Step,
    ) -> Result<crate::Flow, u32> {
        let old = self.param_text(host, frame, s, 0)?;
        let new = self.param_text(host, frame, s, 1)?;
        use fmstore::accounts::{CHANGE_LABELS as L, CHANGE_STEP_TEXT, CHANGE_TITLE};
        let account = host.db().session().map(|s| s.account_name().to_string());
        let input = |label: &str, v: &str| (FieldRef::default(), label.into(), v.into());
        let d = crate::Dialog {
            title: CHANGE_TITLE.into(),
            message: CHANGE_STEP_TEXT.into(),
            buttons: vec!["OK".into(), "Annuler".into()],
            inputs: vec![input(L[1], &old), input(L[2], &new), input(L[4], &new)],
            password: vec![true; 3],
            account: Some(account.unwrap_or_default()),
            ..Default::default()
        };
        Ok(crate::Flow::Suspend(
            crate::Suspend::Dialog(d),
            crate::Pending::ChangePassword { old, new },
        ))
    }

    /// Re-Login with its dialog: the login dialog (SEC-01 §2.3, « Ouvrir
    /// "<file>" »), pre-filled with the step's account and password, with
    /// the guest button while `[Guest]` is active. Its answer is
    /// [`Engine::answer_relogin`].
    pub(crate) fn relogin_dialog(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        s: &Step,
    ) -> Result<crate::Flow, u32> {
        let name = self.param_text(host, frame, s, 0)?;
        let password = self.param_text(host, frame, s, 1)?;
        let file = host.window().host.file_name.clone();
        let guest = host
            .db()
            .security()
            .is_some_and(|s| s.login_guest().is_ok());
        let input = |label: &str, v: &str| (FieldRef::default(), label.into(), v.into());
        let mut buttons = vec![LOGIN_BUTTON.to_string(), "Annuler".into()];
        if guest {
            buttons.push(fmstore::accounts::GUEST_BUTTON.into());
        }
        let d = crate::Dialog {
            title: format!("Ouvrir \"{file}\""),
            message: format!("Connectez-vous pour ouvrir \"{file}\"."),
            buttons,
            inputs: vec![
                input(LOGIN_LABELS[0], &name),
                input(LOGIN_LABELS[1], &password),
            ],
            password: vec![false, true],
            ..Default::default()
        };
        Ok(crate::Flow::Suspend(
            crate::Suspend::Dialog(d),
            crate::Pending::Relogin,
        ))
    }

    /// The login dialog's answer: *Se connecter* logs in with what was
    /// typed, one attempt (a refusal gives the code with no alert, the
    /// account logged in stays: SEC-01 v1.2 L15); the guest button logs
    /// in as `[Guest]`; *Annuler* returns 1 (🔸 not observed).
    pub(crate) fn answer_relogin(host: &mut dyn Host, answer: &crate::Answer) -> u32 {
        let db = host.db();
        let r = match answer {
            crate::Answer::Dialog(d) if d.button == 3 => db.relogin_guest(),
            crate::Answer::Dialog(d) if d.button == 1 && d.inputs.len() >= 2 => {
                db.relogin(&d.inputs[0], &d.inputs[1])
            }
            _ => Err(crate::error::USER_CANCELED),
        };
        r.err().unwrap_or(0)
    }

    /// The dialog's answer: Cancel returns 1; OK changes the password with
    /// what the old and new fields hold (v1.5 L29; the step's values when
    /// the answer has none), 6 on a read-only file, with no alert; a wrong
    /// old password 212 and new = old 209, also with no alert (v1.6 L30).
    pub(crate) fn answer_change_password(
        host: &mut dyn Host,
        answer: &crate::Answer,
        old: &str,
        new: &str,
    ) -> u32 {
        match answer {
            crate::Answer::Dialog(d) if d.button != 1 => crate::error::USER_CANCELED,
            crate::Answer::Cancel => crate::error::USER_CANCELED,
            crate::Answer::Dialog(d) if d.inputs.len() >= 2 => host
                .db()
                .change_password(&d.inputs[0], &d.inputs[1])
                .err()
                .unwrap_or(0),
            _ => host.db().change_password(old, new).err().unwrap_or(0),
        }
    }

    /// Runs an account step.
    pub(crate) fn account_step(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        s: &Step,
    ) -> Result<(), u32> {
        let name = self.param_text(host, frame, s, 0)?;
        let password = self.param_text(host, frame, s, 1)?;
        let db = host.db();
        match s.id {
            ADD_ACCOUNT => {
                let set = inline_set(s)
                    .and_then(|id| db.privilege_sets.iter().find(|p| p.id == id))
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                db.add_account(&name, &password, &set, flag(s))
            }
            DELETE_ACCOUNT => db.delete_account(&name),
            RESET_ACCOUNT_PASSWORD => db.reset_account_password(&name, &password, flag(s)),
            ENABLE_ACCOUNT => db.enable_account(&name, !flag(s)),
            // Change Password: old password, then the new one.
            // SCR-18 §2.4: with neither set, 0 and nothing changes.
            CHANGE_PASSWORD if s.raw_params.calc(0).is_none() && s.raw_params.calc(1).is_none() => {
                Ok(())
            }
            CHANGE_PASSWORD => db.change_password(&name, &password),
            // Without dialog (with it: `relogin_dialog`).
            RE_LOGIN => db.relogin(&name, &password),
            _ => Err(crate::error::UNAVAILABLE),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::{Database, Script, Window};
    use fmp12::security::Security;

    struct H {
        db: Database,
        win: Window,
        errors: Vec<u32>,
    }

    impl Host for H {
        fn db(&mut self) -> &mut Database {
            &mut self.db
        }
        fn window(&mut self) -> &mut Window {
            &mut self.win
        }
        fn error(&mut self, _: &Step, code: u32) -> bool {
            self.errors.push(code);
            true
        }
    }

    /// An account step as FileMaker 26 stores it: name and password
    /// calculations, the set inline, the flag in bytes 22–23.
    fn step(id: u16, name: &str, password: Option<&str>, set: u8, flag: bool) -> Step {
        let mut s = Step::new(id);
        for (p, v) in [(128u32, Some(name)), (129, password)] {
            if let Some(v) = v {
                let t = fmp12::save::text_literal_tokens(v);
                s.raw_params.kv.insert((vec![p, 5], 5), t);
            }
        }
        if set != 0 {
            s.raw[6..9].copy_from_slice(&[2, 1, set]);
        }
        s.raw[23] = flag as u8;
        s
    }

    /// The steps FileMaker 26 ran in `tools/oracle/account_steps.xml`, with
    /// the error codes it gave: 212 for a missing account and a wrong
    /// Re-Login, 12 for a duplicate name, 9 for Add Account without the
    /// privilege. The file BaseCraft then writes logs in with the new
    /// passwords and its digests match.
    #[test]
    fn account_steps_as_in_filemaker() {
        let blank =
            fmp12::File::from_bytes(include_bytes!("../../fmp12/assets/blank.fmp12").to_vec())
                .unwrap();
        let db = Database::load(&blank).unwrap();
        let layout = db.layouts.first().map_or(0, |l| l.id);
        let win = Window::new(&db, layout);
        let mut h = H {
            db,
            win,
            errors: Vec::new(),
        };
        let steps = vec![
            step(ADD_ACCOUNT, "vec1", Some("test123"), 2, false),
            step(ADD_ACCOUNT, "vec2", Some("Test-é123"), 3, true),
            step(ADD_ACCOUNT, "vec3", Some("test123"), 2, false),
            step(ENABLE_ACCOUNT, "vec3", None, 0, true),
            step(ADD_ACCOUNT, "vec4", Some("test123"), 2, false),
            step(RESET_ACCOUNT_PASSWORD, "vec4", Some("test456"), 0, false),
            step(ADD_ACCOUNT, "vec5", Some("test123"), 2, false),
            step(DELETE_ACCOUNT, "vec5", None, 0, false),
            step(DELETE_ACCOUNT, "nobody", None, 0, false),
            step(ADD_ACCOUNT, "vec1", Some("test123"), 2, false),
            step(RE_LOGIN, "vec1", Some("wrong1"), 0, false),
            step(RE_LOGIN, "vec1", Some("test123"), 0, false),
            step(ADD_ACCOUNT, "vec6", Some("test123"), 2, false),
            step(CHANGE_PASSWORD, "test123", Some("test789"), 0, false),
        ];
        let mut e = Engine::new(vec![Script {
            id: 1,
            name: "accounts".into(),
            options: 8,
            steps,
        }]);
        e.perform(&mut h, 1, None);
        assert_eq!(h.errors, [212, 12, 212, 9]);
        let s = h.db.session().unwrap();
        assert_eq!(s.account_name(), "vec1");

        let out = fmp12::File::from_bytes(h.db.save(&blank).unwrap()).unwrap();
        assert!(Security::check(&out).unwrap().is_empty());
        let sec = Security::load(&out).unwrap();
        let a = |n: &str| sec.account_named(n).unwrap();
        assert!(a("vec1").check_password("test789"));
        assert!(a("vec2").check_password("Test-é123") && a("vec2").must_change);
        assert!(!a("vec3").active);
        assert!(a("vec4").check_password("test456"));
        assert!(sec.account_named("vec5").is_none() && sec.account_named("vec6").is_none());
    }

    /// SCR-18 §2.4 (A05): Add Account with no privilege set gives 5.
    #[test]
    fn add_account_without_a_set() {
        let blank =
            fmp12::File::from_bytes(include_bytes!("../../fmp12/assets/blank.fmp12").to_vec())
                .unwrap();
        let db = Database::load(&blank).unwrap();
        let win = Window::new(&db, db.layouts.first().map_or(0, |l| l.id));
        let mut h = H {
            db,
            win,
            errors: Vec::new(),
        };
        let mut e = Engine::new(vec![Script {
            id: 1,
            name: "accounts".into(),
            options: 8,
            steps: vec![
                step(ADD_ACCOUNT, "vec1", Some("test123"), 0, false),
                step(ENABLE_ACCOUNT, "Admin", None, 0, true),
                step(DELETE_ACCOUNT, "Admin", None, 0, false),
            ],
        }]);
        e.perform(&mut h, 1, None);
        assert_eq!(h.errors, [5, 217, 217]);
    }

    /// CAL-30 G02 / G06: inside a full-access script the current set is
    /// [Full Access] and its keywords, the account's values stay.
    #[test]
    fn full_access_script_gets() {
        let blank =
            fmp12::File::from_bytes(include_bytes!("../../fmp12/assets/blank.fmp12").to_vec())
                .unwrap();
        let s = Security::load(&blank).unwrap();
        let admin = s.login("Admin", "").unwrap();
        let mut new = s.clone();
        new.add_account(fmp12::security::Account::new("k5", "", 3));
        let f =
            fmp12::File::from_bytes(fmp12::security::save(&blank, &admin, &new).unwrap()).unwrap();
        let db = Database::load_as(&f, "k5", "").unwrap();
        let layout = db.layouts.first().map_or(0, |l| l.id);
        let win = Window::new(&db, layout);
        let full = db.full_access_extended();
        let src = "Get ( AccountName ) & \"|\" & Get ( AccountPrivilegeSetName ) & \"|\" & Get ( CurrentPrivilegeSetName ) & \"|\" & Get ( CurrentExtendedPrivileges )";
        let c = crate::text::Names {
            db: &db,
            scripts: &[],
        }
        .compile(src)
        .unwrap();
        let exit = Step {
            id: crate::id::EXIT_SCRIPT,
            enabled: true,
            params: crate::StepParams::ExitScript(Some(c)),
            ..Default::default()
        };
        let mut h = H {
            db,
            win,
            errors: Vec::new(),
        };
        let mut e = Engine::new(vec![Script {
            id: 1,
            name: "F5".into(),
            options: 8,
            steps: vec![exit],
        }]);
        let own = cal01::extended_privileges_get(h.db.session().unwrap().extended());
        let out = e.perform(&mut h, 1, None).result.to_text();
        assert_eq!(
            out,
            format!("k5|[Read-Only Access]|[Read-Only Access]|{own}")
        );
        e.full_access.insert(1);
        let out = e.perform(&mut h, 1, None).result.to_text();
        assert_eq!(out, format!("k5|[Read-Only Access]|[Full Access]|{full}"));
    }

    /// CAL-30 v1.1 G21: full access is not passed on through Perform
    /// Script: a sub-script and its sub-script run with the account's own
    /// set; back in the full-access script it is [Full Access] again.
    #[test]
    fn full_access_not_passed_to_subscripts() {
        let blank =
            fmp12::File::from_bytes(include_bytes!("../../fmp12/assets/blank.fmp12").to_vec())
                .unwrap();
        let s = Security::load(&blank).unwrap();
        let mut new = s.clone();
        new.add_account(fmp12::security::Account::new("k5", "", 3));
        let admin = s.login("Admin", "").unwrap();
        let f =
            fmp12::File::from_bytes(fmp12::security::save(&blank, &admin, &new).unwrap()).unwrap();
        let db = Database::load_as(&f, "k5", "").unwrap();
        let layout = db.layouts.first().map_or(0, |l| l.id);
        let win = Window::new(&db, layout);
        let names = crate::text::Names {
            db: &db,
            scripts: &[],
        };
        let exit = |src: &str| Step {
            id: crate::id::EXIT_SCRIPT,
            enabled: true,
            params: crate::StepParams::ExitScript(Some(names.compile(src).unwrap())),
            ..Default::default()
        };
        let perform = |script: u32| Step {
            id: crate::id::PERFORM_SCRIPT,
            enabled: true,
            params: crate::StepParams::PerformScript {
                script: Some(script),
                parameter: None,
            },
            ..Default::default()
        };
        let back = "Get ( ScriptResult ) & \"|\" & Get ( CurrentPrivilegeSetName )";
        let script = |id: u32, steps: Vec<Step>| Script {
            id,
            name: format!("S{id}"),
            options: 8,
            steps,
        };
        let scripts = vec![
            script(1, vec![perform(2), exit(back)]),
            script(2, vec![perform(3), exit(back)]),
            script(3, vec![exit("Get ( CurrentPrivilegeSetName )")]),
        ];
        let mut h = H {
            db,
            win,
            errors: Vec::new(),
        };
        let mut e = Engine::new(scripts);
        e.full_access.insert(1);
        let out = e.perform(&mut h, 1, None).result.to_text();
        assert_eq!(out, "[Read-Only Access]|[Read-Only Access]|[Full Access]");
    }

    /// SEC-01 v1.4 L27: Change Password with its dialog on a read-only
    /// file: the dialog is shown; Cancel returns 1; OK with a valid new
    /// password returns 6, with no alert, and changes nothing. Without the
    /// dialog it returns 6 (L20).
    #[test]
    fn change_password_dialog_on_read_only_file() {
        struct Answering {
            h: H,
            button: usize,
            shown: Vec<String>,
        }
        impl Host for Answering {
            fn db(&mut self) -> &mut Database {
                &mut self.h.db
            }
            fn window(&mut self) -> &mut Window {
                &mut self.h.win
            }
            fn error(&mut self, s: &Step, code: u32) -> bool {
                self.h.error(s, code)
            }
            fn dialog(&mut self, d: &crate::Dialog) -> crate::DialogAnswer {
                self.shown.push(d.title.clone());
                crate::DialogAnswer {
                    button: self.button,
                    inputs: Vec::new(),
                }
            }
        }
        let blank =
            fmp12::File::from_bytes(include_bytes!("../../fmp12/assets/blank.fmp12").to_vec())
                .unwrap();
        let mut db = Database::load(&blank).unwrap();
        db.access.read_only = true;
        let before = db.security().cloned();
        let layout = db.layouts.first().map_or(0, |l| l.id);
        let win = Window::new(&db, layout);
        let mut a = Answering {
            h: H {
                db,
                win,
                errors: Vec::new(),
            },
            button: 2,
            shown: Vec::new(),
        };
        let with_dialog = step(CHANGE_PASSWORD, "", Some("new1"), 0, false);
        let mut without = with_dialog.clone();
        without.options |= crate::io::NO_DIALOG;
        let mut e = Engine::new(vec![Script {
            id: 1,
            name: "cp".into(),
            options: 8,
            steps: vec![with_dialog],
        }]);
        e.perform(&mut a, 1, None);
        a.button = 1;
        e.perform(&mut a, 1, None);
        let mut e2 = Engine::new(vec![Script {
            id: 1,
            name: "cp".into(),
            options: 8,
            steps: vec![without],
        }]);
        e2.perform(&mut a, 1, None);
        assert_eq!(a.shown, [fmstore::accounts::CHANGE_TITLE; 2]);
        assert_eq!(a.h.errors, [1, 6, 6]);
        assert_eq!(a.h.db.security().cloned(), before);
        assert_eq!(a.h.db.session().unwrap().account_name(), "Admin");
    }

    /// Re-Login with its dialog (SCR-18 §2.3: no `0080`): the login
    /// dialog of SEC-01 §2.3, pre-filled with the step's values; one
    /// attempt, a refusal 212 with the account kept (L15); *Annuler* 1;
    /// the guest button while `[Guest]` is active. Test accounts only.
    #[test]
    fn relogin_dialog() {
        struct Answering {
            h: H,
            answers: Vec<crate::DialogAnswer>,
            shown: Vec<crate::Dialog>,
        }
        impl Host for Answering {
            fn db(&mut self) -> &mut Database {
                &mut self.h.db
            }
            fn window(&mut self) -> &mut Window {
                &mut self.h.win
            }
            fn error(&mut self, s: &Step, code: u32) -> bool {
                self.h.error(s, code)
            }
            fn dialog(&mut self, d: &crate::Dialog) -> crate::DialogAnswer {
                self.shown.push(d.clone());
                self.answers.remove(0)
            }
        }
        let blank =
            fmp12::File::from_bytes(include_bytes!("../../fmp12/assets/blank.fmp12").to_vec())
                .unwrap();
        let s = Security::load(&blank).unwrap();
        let admin = s.login("Admin", "").unwrap();
        let mut new = s.clone();
        new.add_account(fmp12::security::Account::new("k1", "pw1", 3));
        for g in new.accounts.iter_mut().filter(|a| a.id == 1) {
            g.active = true;
        }
        let f =
            fmp12::File::from_bytes(fmp12::security::save(&blank, &admin, &new).unwrap()).unwrap();
        let db = Database::load_as(&f, "Admin", "").unwrap();
        let layout = db.layouts.first().map_or(0, |l| l.id);
        let mut win = Window::new(&db, layout);
        win.host.file_name = "t".into();
        let answer = |button: usize, inputs: &[&str]| crate::DialogAnswer {
            button,
            inputs: inputs.iter().map(|s| s.to_string()).collect(),
        };
        let mut a = Answering {
            h: H {
                db,
                win,
                errors: Vec::new(),
            },
            answers: vec![
                answer(1, &["k1", "wrong"]),
                answer(2, &["k1", "pw1"]),
                answer(1, &["K1", "pw1"]),
                answer(3, &["", ""]),
            ],
            shown: Vec::new(),
        };
        let relogin = step(RE_LOGIN, "k1", Some("pw0"), 0, false);
        let mut e = Engine::new(vec![Script {
            id: 1,
            name: "rl".into(),
            options: 8,
            steps: vec![relogin],
        }]);
        let account = |a: &mut Answering| a.h.db.session().unwrap().account_name().to_string();
        e.perform(&mut a, 1, None);
        assert_eq!(account(&mut a), "Admin");
        e.perform(&mut a, 1, None);
        assert_eq!(account(&mut a), "Admin");
        e.perform(&mut a, 1, None);
        assert_eq!(account(&mut a).to_lowercase(), "k1");
        e.perform(&mut a, 1, None);
        assert_eq!(a.h.errors, [212, 1]);
        assert_ne!(account(&mut a).to_lowercase(), "k1");
        let d = &a.shown[0];
        assert_eq!(d.title, "Ouvrir \"t\"");
        assert_eq!(d.message, "Connectez-vous pour ouvrir \"t\".");
        assert_eq!(d.inputs[0].2, "k1");
        assert_eq!(d.inputs[1].2, "pw0");
        assert_eq!(d.password, [false, true]);
        assert_eq!(d.buttons[2], fmstore::accounts::GUEST_BUTTON);
    }
}
