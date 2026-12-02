//! SCR-18 v1.0: the *Comptes* script steps, non-sensitive envelope only —
//! *Ajouter compte* (134), *Supprimer compte* (135), *Réinit. mot de passe
//! compte* (136), *Activer compte* (137), *Modifier mot de passe* (83) and
//! *Reconnexion* (138).
//!
//! - [`AccountStep`]: a step's options; `AccountStep<String>` is its
//!   clipboard XML ([`AccountStep::to_xml`] / [`AccountStep::from_xml`],
//!   the name as calculation text), `AccountStep<Calc>` its stored record
//!   ([`AccountStep::to_step`] / [`AccountStep::from_step`], §2.3);
//! - [`AccountStore`]: the account operations, abstract; [`MemAccounts`]
//!   keeps fictitious accounts in memory (no passwords at all);
//! - [`run`]: one step's error code (§2.4).
//!
//! Out of scope by design: passwords. A password option is an opaque
//! calculation: never evaluated, never written to XML (pasted ones are
//! dropped, as observed), and in a stored step left in its own part,
//! which [`AccountStep`] neither reads nor writes (its part number is not
//! specified; the script catalog keeps every part as read).
//!
//! Choices (spec silent or 🔸):
//! - 🔸 Re-Login and Change Password only store and parse; running them
//!   gives 0 and touches nothing;
//! - Add Account checks, in order: empty name 5, no privilege set 5,
//!   existing name 12; Delete and deactivate check 217 before 212;
//! - account names are compared as given (case included) by
//!   [`MemAccounts`];
//! - XML order: `NoInteract` (83, 138) then `DisableStepCollapsed`, then
//!   §2.2's list; `PrivilegeSet` is written when the set is not 0 or a
//!   name is given (a fresh step has none, §2.2);
//! - stored Add Account: bytes 6–8 are written under the same condition,
//!   zeros otherwise (the default, §2.3);
//! - flag `0002` is [`AccountStep::option_given`]: kept, never read for
//!   meaning (SCR-12 §2.7).

use std::collections::BTreeMap;

use crate::runtime::COMMAND_INVALID;
use crate::scripts::{Calc, HAS_CALC, NO_DIALOG, ObjRef, Part, Step};
use crate::textio::xml_escape;
use crate::xmlimport::{Element, parse};

pub const CHANGE_PASSWORD: u16 = 83;
pub const ADD_ACCOUNT: u16 = 134;
pub const DELETE_ACCOUNT: u16 = 135;
pub const RESET_ACCOUNT_PASSWORD: u16 = 136;
pub const ENABLE_ACCOUNT: u16 = 137;
pub const RE_LOGIN: u16 = 138;
/// The six steps.
pub const ACCOUNT_STEPS: [u16; 6] = [
    ADD_ACCOUNT,
    DELETE_ACCOUNT,
    RESET_ACCOUNT_PASSWORD,
    ENABLE_ACCOUNT,
    CHANGE_PASSWORD,
    RE_LOGIN,
];

/// The name already exists.
pub const NAME_EXISTS: u16 = 12;
/// Invalid user account or password.
pub const INVALID_ACCOUNT: u16 = 212;
/// Insufficient privileges to modify the administrator account.
pub const ADMIN_ACCOUNT: u16 = 217;

/// Flag `0002`: the option element was pasted (🔸 meaning; ignored).
pub const OPTION_GIVEN: u16 = 0x0002;

/// The standard privilege sets: number, name in the French application
/// (clipboard XML), and `Get ( AccountPrivilegeSetName )`. Only
/// `[Full Access]` was observed (🔸 the other two English names).
pub const PRIVILEGE_SETS: [(u32, &str, &str); 3] = [
    (1, "[Accès intégral]", "[Full Access]"),
    (2, "[Saisie de données uniquement]", "[Data Entry Only]"),
    (3, "[Accès en lecture seule]", "[Read-Only Access]"),
];

/// The clipboard XML name of set `id`; `""` for 0 or unknown.
pub fn privilege_set_name(id: u32) -> &'static str {
    PRIVILEGE_SETS
        .iter()
        .find(|s| s.0 == id)
        .map_or("", |s| s.1)
}

/// `Get ( AccountPrivilegeSetName )` of a standard set: English in the
/// French application (§2.2).
pub fn account_privilege_set_name(id: u32) -> Option<&'static str> {
    PRIVILEGE_SETS.iter().find(|s| s.0 == id).map(|s| s.2)
}

/// A pasted `PrivilegeSet`: by number, else by exact name; unknown → 0.
pub fn privilege_set_ref(id: Option<&str>, name: Option<&str>) -> u32 {
    let by_id = id
        .and_then(|i| i.trim().parse::<u32>().ok())
        .filter(|i| PRIVILEGE_SETS.iter().any(|s| s.0 == *i));
    let by_name = || {
        PRIVILEGE_SETS
            .iter()
            .find(|s| Some(s.1) == name)
            .map(|s| s.0)
    };
    by_id.or_else(by_name).unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountAction {
    /// `set` 0 = no privilege set.
    Add {
        set: u32,
        change_on_next_login: bool,
    },
    Delete,
    ResetPassword {
        change_on_next_login: bool,
    },
    Enable {
        deactivate: bool,
    },
    /// 🔸 store and parse only.
    ChangePassword,
    /// 🔸 store and parse only.
    ReLogin,
}

impl AccountAction {
    pub fn code(&self) -> u16 {
        match self {
            Self::Add { .. } => ADD_ACCOUNT,
            Self::Delete => DELETE_ACCOUNT,
            Self::ResetPassword { .. } => RESET_ACCOUNT_PASSWORD,
            Self::Enable { .. } => ENABLE_ACCOUNT,
            Self::ChangePassword => CHANGE_PASSWORD,
            Self::ReLogin => RE_LOGIN,
        }
    }

    /// The default options of `code`.
    pub fn default_for(code: u16) -> Option<Self> {
        Some(match code {
            ADD_ACCOUNT => Self::Add {
                set: 0,
                change_on_next_login: false,
            },
            DELETE_ACCOUNT => Self::Delete,
            RESET_ACCOUNT_PASSWORD => Self::ResetPassword {
                change_on_next_login: false,
            },
            ENABLE_ACCOUNT => Self::Enable { deactivate: false },
            CHANGE_PASSWORD => Self::ChangePassword,
            RE_LOGIN => Self::ReLogin,
            _ => return None,
        })
    }

    fn param(&self) -> u16 {
        match *self {
            Self::Add {
                change_on_next_login: c,
                ..
            }
            | Self::ResetPassword {
                change_on_next_login: c,
            }
            | Self::Enable { deactivate: c } => u16::from(c),
            _ => 0,
        }
    }

    fn has_dialog_option(&self) -> bool {
        matches!(self, Self::ChangePassword | Self::ReLogin)
    }
}

/// One account step. `N` is the account name calculation: its text in
/// XML, a [`Calc`] when stored (part `0000`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountStep<N> {
    pub enabled: bool,
    /// `DisableStepCollapsed`.
    pub collapsed: bool,
    pub action: AccountAction,
    /// Not for Change Password.
    pub name: Option<N>,
    /// `NoInteract` / flag `0080` (83, 138).
    pub no_dialog: bool,
    /// Flag `0002` (134, 136, 137).
    pub option_given: bool,
}

impl<N> AccountStep<N> {
    pub fn new(action: AccountAction) -> Self {
        Self {
            enabled: true,
            collapsed: false,
            action,
            name: None,
            no_dialog: false,
            option_given: false,
        }
    }

    pub fn code(&self) -> u16 {
        self.action.code()
    }

    /// Add Account names its privilege set (XML element, bytes 6–8).
    fn set_written(&self) -> Option<u32> {
        match self.action {
            AccountAction::Add { set, .. } if set != 0 || self.name.is_some() => Some(set),
            _ => None,
        }
    }
}

fn tf(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

impl AccountStep<String> {
    /// The clipboard XML, in the order of §2.2.
    pub fn to_xml(&self) -> String {
        let code = self.code();
        let a = &self.action;
        let mut x = String::new();
        if a.has_dialog_option() {
            x += &format!("<NoInteract state=\"{}\"></NoInteract>", tf(self.no_dialog));
        }
        x += &format!(
            "<DisableStepCollapsed state=\"{}\"></DisableStepCollapsed>",
            tf(self.collapsed)
        );
        if let AccountAction::Add {
            change_on_next_login: c,
            ..
        }
        | AccountAction::ResetPassword {
            change_on_next_login: c,
        } = *a
        {
            x += &format!(
                "<ChgPwdOnNextLogin value=\"{}\"></ChgPwdOnNextLogin>",
                tf(c)
            );
        }
        if let Some(n) = self.name.as_ref().filter(|_| code != CHANGE_PASSWORD) {
            x += &format!("<AccountName><Calculation><![CDATA[{n}]]></Calculation></AccountName>");
        }
        if let Some(set) = self.set_written() {
            x += &format!(
                "<PrivilegeSet id=\"{set}\" name=\"{}\"></PrivilegeSet>",
                xml_escape(privilege_set_name(set))
            );
        }
        match *a {
            AccountAction::Add { .. } => {
                x += "<AddAccount><AccountType>FileMaker</AccountType></AddAccount>";
            }
            AccountAction::Enable { deactivate } => {
                x += &format!(
                    "<AccountOperation value=\"{}\"></AccountOperation>",
                    if deactivate { "Deactivate" } else { "Activate" }
                );
            }
            _ => {}
        }
        format!(
            "<Step enable=\"{}\" id=\"{code}\" name=\"{}\">{x}</Step>",
            tf(self.enabled),
            step_name(code)
        )
    }

    /// A pasted step; password elements are dropped (§2.2).
    pub fn from_xml(xml: &str) -> Option<Self> {
        let root = parse(xml).ok()?;
        let st = if root.name == "Step" {
            &root
        } else {
            find(&root, "Step")?
        };
        let code: u16 = st.attr("id")?.parse().ok()?;
        let child = |n: &'static str| st.all(n).next();
        let is = |n: &'static str, k: &str, v: &str| child(n).and_then(|e| e.attr(k)) == Some(v);
        let chg = is("ChgPwdOnNextLogin", "value", "True");
        let op = child("AccountOperation").and_then(|e| e.attr("value"));
        let action = match code {
            ADD_ACCOUNT => AccountAction::Add {
                set: child("PrivilegeSet")
                    .map_or(0, |e| privilege_set_ref(e.attr("id"), e.attr("name"))),
                change_on_next_login: chg,
            },
            RESET_ACCOUNT_PASSWORD => AccountAction::ResetPassword {
                change_on_next_login: chg,
            },
            ENABLE_ACCOUNT => AccountAction::Enable {
                deactivate: op == Some("Deactivate"),
            },
            c => AccountAction::default_for(c)?,
        };
        let name = child("AccountName")
            .and_then(|e| e.all("Calculation").next())
            .map(Element::text)
            .filter(|_| code != CHANGE_PASSWORD);
        Some(Self {
            enabled: st.attr("enable") != Some("False"),
            collapsed: is("DisableStepCollapsed", "state", "True"),
            action,
            name,
            no_dialog: action.has_dialog_option() && is("NoInteract", "state", "True"),
            option_given: match code {
                ADD_ACCOUNT | RESET_ACCOUNT_PASSWORD => child("ChgPwdOnNextLogin").is_some(),
                ENABLE_ACCOUNT => op.is_some(),
                _ => false,
            },
        })
    }
}

fn find<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    e.children.iter().find_map(|c| match c {
        crate::xmlimport::Node::El(k) if k.name == name => Some(k),
        crate::xmlimport::Node::El(k) => find(k, name),
        _ => None,
    })
}

/// The step's name in the French application.
pub fn step_name(code: u16) -> &'static str {
    match code {
        ADD_ACCOUNT => "Ajouter compte",
        DELETE_ACCOUNT => "Supprimer compte",
        RESET_ACCOUNT_PASSWORD => "Réinit. mot de passe compte",
        ENABLE_ACCOUNT => "Activer compte",
        CHANGE_PASSWORD => "Modifier mot de passe",
        RE_LOGIN => "Reconnexion",
        _ => "",
    }
}

impl AccountStep<Calc> {
    /// The stored step (§2.3): bytes 6–8, parameter, flags and part
    /// `0000`.
    pub fn to_step(&self) -> Step {
        let name = self.name.clone().filter(|_| self.code() != CHANGE_PASSWORD);
        let mut flags = 0;
        if name.is_some() {
            flags |= HAS_CALC;
        }
        if self.no_dialog && self.action.has_dialog_option() {
            flags |= NO_DIALOG;
        }
        if self.option_given && !self.action.has_dialog_option() {
            flags |= OPTION_GIVEN;
        }
        let parts = name
            .map(|c| {
                BTreeMap::from([(
                    0,
                    Part {
                        calc: Some(c),
                        ..Part::default()
                    },
                )])
            })
            .unwrap_or_default();
        Step {
            code: self.code(),
            enabled: self.enabled,
            param: self.action.param(),
            reference: self.set_written().map(ObjRef::Object),
            flags,
            parts,
            ..Step::default()
        }
    }

    /// A stored step's options; `None` for another step. Flag `0002` is
    /// kept, not interpreted; other parts (passwords) are not read.
    pub fn from_step(s: &Step) -> Option<Self> {
        let c = s.param != 0;
        let action = match s.code {
            ADD_ACCOUNT => AccountAction::Add {
                set: match s.reference {
                    Some(ObjRef::Object(n)) => n,
                    _ => 0,
                },
                change_on_next_login: c,
            },
            RESET_ACCOUNT_PASSWORD => AccountAction::ResetPassword {
                change_on_next_login: c,
            },
            ENABLE_ACCOUNT => AccountAction::Enable { deactivate: c },
            code => AccountAction::default_for(code)?,
        };
        Some(Self {
            enabled: s.enabled,
            collapsed: false,
            action,
            name: s
                .parts
                .get(&0)
                .and_then(|p| p.calc.clone())
                .filter(|_| s.code != CHANGE_PASSWORD),
            no_dialog: s.flags & NO_DIALOG != 0,
            option_given: s.flags & OPTION_GIVEN != 0,
        })
    }
}

// ------------------------------------------------------------ runtime

/// The account catalogue, abstract. No password ever crosses it.
pub trait AccountStore {
    fn exists(&self, name: &str) -> bool;
    fn add(&mut self, name: &str, privilege_set_id: u32, change_on_next_login: bool);
    fn delete(&mut self, name: &str);
    fn set_active(&mut self, name: &str, active: bool);
    fn reset_password_flag(&mut self, name: &str, change_on_next_login: bool);
    /// `name` is the session's own full-access account.
    fn is_current_admin(&self, name: &str) -> bool;
}

/// One fictitious account of [`MemAccounts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemAccount {
    pub privilege_set: u32,
    pub active: bool,
    pub change_on_next_login: bool,
}

/// Fictitious accounts in memory, with no passwords; `current` is the
/// session's account.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemAccounts {
    pub accounts: BTreeMap<String, MemAccount>,
    pub current: String,
}

impl MemAccounts {
    /// One account `name` with full access (set 1), logged in.
    pub fn logged_in(name: &str) -> Self {
        let mut m = Self {
            current: name.into(),
            ..Self::default()
        };
        m.add(name, 1, false);
        m
    }
}

impl AccountStore for MemAccounts {
    fn exists(&self, name: &str) -> bool {
        self.accounts.contains_key(name)
    }
    fn add(&mut self, name: &str, privilege_set: u32, change_on_next_login: bool) {
        self.accounts.insert(
            name.into(),
            MemAccount {
                privilege_set,
                active: true,
                change_on_next_login,
            },
        );
    }
    fn delete(&mut self, name: &str) {
        self.accounts.remove(name);
    }
    fn set_active(&mut self, name: &str, active: bool) {
        if let Some(a) = self.accounts.get_mut(name) {
            a.active = active;
        }
    }
    fn reset_password_flag(&mut self, name: &str, change_on_next_login: bool) {
        if let Some(a) = self.accounts.get_mut(name) {
            a.change_on_next_login = change_on_next_login;
        }
    }
    fn is_current_admin(&self, name: &str) -> bool {
        name == self.current
            && self
                .accounts
                .get(name)
                .is_some_and(|a| a.privilege_set == 1)
    }
}

/// One step's error code (§2.4); `name` is the evaluated account name
/// (`None` without one).
pub fn run(action: &AccountAction, name: Option<&str>, store: &mut dyn AccountStore) -> u16 {
    let name = name.unwrap_or("");
    match *action {
        AccountAction::Add {
            set,
            change_on_next_login,
        } => {
            if name.is_empty() || account_privilege_set_name(set).is_none() {
                COMMAND_INVALID
            } else if store.exists(name) {
                NAME_EXISTS
            } else {
                store.add(name, set, change_on_next_login);
                0
            }
        }
        // 🔸 not run (§1): nothing is touched.
        AccountAction::ChangePassword | AccountAction::ReLogin => 0,
        AccountAction::Delete | AccountAction::Enable { deactivate: true }
            if store.is_current_admin(name) =>
        {
            ADMIN_ACCOUNT
        }
        _ if !store.exists(name) => INVALID_ACCOUNT,
        AccountAction::Delete => {
            store.delete(name);
            0
        }
        AccountAction::Enable { deactivate } => {
            store.set_active(name, !deactivate);
            0
        }
        AccountAction::ResetPassword {
            change_on_next_login,
        } => {
            store.reset_password_flag(name, change_on_next_login);
            0
        }
    }
}
