//! SEC-06 v1.0: file access protection, the non-sensitive envelope.
//!
//! The *Accès au fichier* tab (§2.1) as a data model, [`FileAccess`]: the
//! protection « Exiger les privilèges d'accès intégral pour l'utilisation
//! de références à ce fichier », its sub-option « Tous les fichiers doivent
//! être sur le même hôte », and the authorized rows (*Fichiers*, *Date
//! d'autorisation*, *Autorisé par*).
//!
//! Storage (SCH-05 v1.8 §2.9), read only: [`is_protected`] reads the option
//! from node `17/04/01`. The authorized rows (`17/04/05/<n>`) are not read:
//! how FileMaker pairs one with the file that refers is not specified, and
//! a name is easily imitated. The application therefore asks at every
//! opening and never writes an authorization (`external_ui.rs`); the rows,
//! [`check_open`] and [`AccessStore`] (a `BTreeMap` by file name) model the
//! observed behaviour, in memory only.
//!
//! §2.2 (🔸 inferred): a new file is protected and authorizes its own
//! identity ([`FileAccess::new_file`]). Rows are keyed by a file identity
//! kept by copies; a row lists the names that identity was seen under,
//! newest first (« sb ; fnd »).
//!
//! §2.3: [`check_open`] runs when file B opens protected file A. A file
//! already open in the [`AccessSession`] is not checked again (a revoked
//! row has no effect until the next opening). Refused with error capture:
//! [`NOT_AUTHORIZED`] (825), no dialog. Without: [`prompt_text`] with
//! *Oui* / *Non*; *Oui* (with full access in both files, asked through
//! [`AccessPrompt::full_access`], no password) adds B's row dated
//! [`AccessSession::now`] by [`AccessSession::account`]. Choices (🔸):
//! *Non* gives 825; the same-host option refuses with 825 when the hosts
//! differ, without a prompt; *Tout réinitialiser* empties the list.
//!
//! A's script runs under A's own account: the caller runs it in A's
//! context ([`crate::runtime::Runtime::check_reference`] only gates the
//! opening; a script of another file is not run by the runtime).
//!
//! Out of scope by agreement: encryption, credentials, the « Se connecter
//! avec » file option and any password.

use std::collections::{BTreeMap, BTreeSet};

use crate::tables::items_under;
use crate::tree::ItemKey;

/// §2.3: B is not authorized to open protected file A.
pub const NOT_AUTHORIZED: u16 = 825;
/// §2.2: the author of a new file's own row.
pub const ADMIN: &str = "Admin";

/// SCH-05 §2.9: whether the file `bytes` requires full access to be used
/// by reference: key `f0` of `17/04/01`, `00000001` when on and absent when
/// off. Any other value but zero, or a node that cannot be read, counts as
/// protected (🔸).
pub fn is_protected(bytes: &[u8]) -> bool {
    let node = vec![vec![0x17], vec![0x04], vec![0x01]];
    let Ok(m) = items_under(bytes, &node) else {
        return true;
    };
    let key = [node, vec![vec![0xF0]]].concat();
    m.get(&ItemKey::value(key))
        .is_some_and(|v| v.is_empty() || v.iter().any(|b| *b != 0))
}

/// One row of the authorized list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthRow {
    /// 🔸 The file identity kept by copies.
    pub identity: String,
    /// The names the identity was seen under, newest first.
    pub names: Vec<String>,
    /// *Date d'autorisation*, as shown.
    pub date: String,
    /// *Autorisé par*: an account name.
    pub by: String,
}

impl AuthRow {
    /// The *Fichiers* column: « sb ; fnd ».
    pub fn files(&self) -> String {
        self.names.join(" ; ")
    }
}

/// The *Accès au fichier* settings of one file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileAccess {
    /// « Exiger les privilèges d'accès intégral… ».
    pub protected: bool,
    /// « Tous les fichiers doivent être sur le même hôte » (🔸).
    pub same_host: bool,
    pub rows: Vec<AuthRow>,
}

impl FileAccess {
    /// §2.2: a new file: protected, its own identity authorized, dated
    /// `created`, by `Admin`.
    pub fn new_file(identity: &str, name: &str, created: &str) -> Self {
        let mut a = Self {
            protected: true,
            ..Self::default()
        };
        a.authorize(identity, name, created, ADMIN);
        a
    }

    fn row(&mut self, identity: &str) -> Option<&mut AuthRow> {
        self.rows.iter_mut().find(|r| r.identity == identity)
    }

    pub fn is_authorized(&self, identity: &str) -> bool {
        self.rows.iter().any(|r| r.identity == identity)
    }

    /// *Autoriser…* / *Oui*: a row for `identity`; already there: `name`
    /// is noted on it.
    pub fn authorize(&mut self, identity: &str, name: &str, date: &str, by: &str) {
        if self.is_authorized(identity) {
            self.note_name(identity, name);
        } else {
            self.rows.push(AuthRow {
                identity: identity.into(),
                names: vec![name.into()],
                date: date.into(),
                by: by.into(),
            });
        }
    }

    /// Notes that `identity` was seen as `name` (put first when new).
    pub fn note_name(&mut self, identity: &str, name: &str) {
        if let Some(r) = self.row(identity)
            && !r.names.iter().any(|n| n == name)
        {
            r.names.insert(0, name.into());
        }
    }

    /// *Annuler l'autorisation*; `false` when no such row.
    pub fn revoke(&mut self, identity: &str) -> bool {
        let n = self.rows.len();
        self.rows.retain(|r| r.identity != identity);
        self.rows.len() != n
    }

    /// *Tout réinitialiser…* (🔸 not tried: empties the list).
    pub fn reset_all(&mut self) {
        self.rows.clear();
    }
}

/// A file as seen by the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRef {
    /// The name without `.fmp12`.
    pub name: String,
    /// 🔸 The identity kept by copies.
    pub identity: String,
    /// The host; `None` for a local file.
    pub host: Option<String>,
}

/// A file with its *Accès au fichier* settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedFile {
    pub file: FileRef,
    pub access: FileAccess,
}

/// Persistence of the settings in the model: never the file's own bytes.
pub trait AccessStore {
    fn load(&self, name: &str) -> Option<ProtectedFile>;
    fn save(&mut self, file: &ProtectedFile);
}

impl AccessStore for BTreeMap<String, ProtectedFile> {
    fn load(&self, name: &str) -> Option<ProtectedFile> {
        self.get(name).cloned()
    }
    fn save(&mut self, file: &ProtectedFile) {
        self.insert(file.file.name.clone(), file.clone());
    }
}

/// The application session.
#[derive(Debug, Clone, Default)]
pub struct AccessSession {
    /// Names of the files open; they are not checked again.
    pub open: BTreeSet<String>,
    /// The date and time an authorization given now shows.
    pub now: String,
    /// The account an authorization given now shows.
    pub account: String,
}

/// The user side of the prompt.
pub trait AccessPrompt {
    /// Shows `message` with *Oui* / *Non*; `true` for *Oui*.
    fn ask(&mut self, message: &str) -> bool;
    /// Whether the session has full access in file `name` (SEC-02).
    fn full_access(&self, name: &str) -> bool;
}

/// §2.4: the alert after *Non*, also the prompt's first sentence.
pub fn refused_text(opener: &str, protected: &str) -> String {
    format!(
        "\u{201C}{opener}.fmp12\u{201D} n'est pas autorisé à ouvrir le fichier protégé \
         \u{201C}{protected}.fmp12\u{201D}."
    )
}

/// §2.3: the prompt, word for word.
pub fn prompt_text(opener: &str, protected: &str) -> String {
    format!(
        "{} Voulez-vous l'autoriser? (L'autorisation est une \
         opération unique qui requiert des privilèges d'accès intégral pour les deux fichiers)",
        refused_text(opener, protected)
    )
}

/// §2.3: `opener` opens `protected`. On success `protected` is open in
/// `session`; `capture` is *Gestion erreurs*.
pub fn check_open(
    protected: &mut ProtectedFile,
    opener: &FileRef,
    session: &mut AccessSession,
    capture: bool,
    prompt: &mut dyn AccessPrompt,
) -> Result<(), u16> {
    let name = protected.file.name.clone();
    if session.open.contains(&name) {
        return Ok(());
    }
    let a = &mut protected.access;
    if a.protected {
        if a.same_host && opener.host != protected.file.host {
            return Err(NOT_AUTHORIZED);
        }
        if a.is_authorized(&opener.identity) {
            a.note_name(&opener.identity, &opener.name);
        } else if capture
            || !prompt.ask(&prompt_text(&opener.name, &name))
            || !prompt.full_access(&name)
            || !prompt.full_access(&opener.name)
        {
            return Err(NOT_AUTHORIZED);
        } else {
            a.authorize(
                &opener.identity,
                &opener.name,
                &session.now,
                &session.account,
            );
        }
    }
    session.open.insert(name);
    Ok(())
}

/// [`check_open`] on the file `name` of `store`, saved back. A file the
/// store does not know is not protected (🔸).
pub fn check_stored(
    store: &mut dyn AccessStore,
    name: &str,
    opener: &FileRef,
    session: &mut AccessSession,
    capture: bool,
    prompt: &mut dyn AccessPrompt,
) -> Result<(), u16> {
    let Some(mut p) = store.load(name) else {
        return Ok(());
    };
    let r = check_open(&mut p, opener, session, capture, prompt);
    store.save(&p);
    r
}
