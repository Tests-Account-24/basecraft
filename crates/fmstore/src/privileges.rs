//! SEC-02 v1.0: privilege sets, the non-sensitive envelope — the three
//! standard sets (§2.1), the editor's choices and a new set's defaults
//! (§2.2), and the record access they give (§2.4).
//!
//! - [`PrivilegeSet`]: one set; [`standard`] / [`STANDARD_IDS`] the
//!   standard ones, [`PrivilegeSet::new`] a set made by *Créer…*;
//! - [`PrivilegeSet::allows`]: the record operations of §2.4, read by the
//!   runtime's record write paths (error [`ACCESS_DENIED`]).
//!
//! Out of scope by design: passwords. The password-policy options are
//! labels and defaults only ([`PASSWORD_EXPIRY_LABEL`] …).
//!
//! 🔸 hooks, no behaviour yet (§4): custom access (*Autorisations d'accès
//! personnalisées…*) per table, calculation, field, layout, value list or
//! script; the menu items kept by *Commandes disponibles*; the design
//! actions under a limited set.

use crate::accountsteps::PRIVILEGE_SETS;

/// Record access denied (§2.4).
pub const ACCESS_DENIED: u16 = 200;
/// The extended privilege every set has by default (§2.1, §2.2).
pub const REAUTHENTICATE: &str = "fmreauthenticate10";
/// The standard sets: full access, data entry only, read-only access.
pub const STANDARD_IDS: [u32; 3] = [1, 2, 3];
/// A new set's name (§2.2).
pub const NEW_SET_NAME: &str = "Jeu de privilèges";

/// Password policy, labels and defaults only (§2.2).
pub const PASSWORD_EXPIRY_LABEL: &str = "Doit être changé tous les [30] jours";
pub const PASSWORD_EXPIRY_DAYS: u16 = 30;
pub const PASSWORD_MIN_LENGTH_LABEL: &str = "Longueur minimale du mot de passe : [5] caractères";
pub const PASSWORD_MIN_LENGTH: u16 = 5;

/// *Enregistrements* (§2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordAccess {
    CreateEditDelete,
    CreateEdit,
    ViewOnly,
    NoAccess,
    /// 🔸 hook: per table / calculation / field (§4).
    Custom,
}

impl RecordAccess {
    pub const ALL: [Self; 5] = [
        Self::CreateEditDelete,
        Self::CreateEdit,
        Self::ViewOnly,
        Self::NoAccess,
        Self::Custom,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::CreateEditDelete => "Créer, modif. et suppr. dans toutes les tables",
            Self::CreateEdit => "Créer et modif. dans toutes les tables",
            Self::ViewOnly => "Lecture seule dans toutes les tables",
            Self::NoAccess => "Accès refusé pour tous",
            Self::Custom => "Autorisations d'accès personnalisées...",
        }
    }
}

/// *Modèles*, *Listes de valeurs* and *Scripts* (§2.2); `ViewOnly` is
/// « exécutables uniquement » for scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Modifiable,
    ViewOnly,
    NoAccess,
    /// 🔸 hook: per layout / value list / script (§4).
    Custom,
}

/// Which of the three drop-downs an [`Access`] label is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessList {
    Layouts,
    ValueLists,
    Scripts,
}

impl Access {
    pub const ALL: [Self; 4] = [
        Self::Modifiable,
        Self::ViewOnly,
        Self::NoAccess,
        Self::Custom,
    ];
    pub fn label(self, list: AccessList) -> &'static str {
        use AccessList::*;
        match (self, list) {
            (Self::Modifiable, Layouts | Scripts) => "Tous modifiables",
            (Self::Modifiable, ValueLists) => "Toutes modifiables",
            (Self::ViewOnly, Layouts) => "Tous visualisables uniquement",
            (Self::ViewOnly, ValueLists) => "Toutes visualisables uniquement",
            (Self::ViewOnly, Scripts) => "Tous exécutables uniquement",
            (Self::NoAccess, ValueLists) => "Accès refusé pour toutes",
            (Self::NoAccess, _) => "Accès refusé pour tous",
            (Self::Custom, _) => "Autorisations d'accès personnalisées...",
        }
    }
}

/// *Commandes disponibles* (🔸 the menu items each keeps).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Commands {
    All,
    Editing,
    Minimum,
}

impl Commands {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Toutes",
            Self::Editing => "Edition",
            Self::Minimum => "Minimum de",
        }
    }
}

/// The *Autres privilèges* check boxes, in §2.1's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OtherPrivileges {
    pub print: bool,
    pub export: bool,
    pub manage_extended_privileges: bool,
    pub manage_accounts: bool,
    pub manage_database: bool,
    pub manage_custom_menus: bool,
    pub override_validation: bool,
    pub disconnect_when_idle: bool,
    pub quick_open: bool,
    pub change_own_password: bool,
}

impl OtherPrivileges {
    /// The boxes with their labels, in order.
    pub fn labelled(&self) -> [(&'static str, bool); 10] {
        [
            ("Autoriser l'impression", self.print),
            ("Autoriser l'exportation", self.export),
            (
                "Gérer les privilèges étendus",
                self.manage_extended_privileges,
            ),
            (
                "Gérer les comptes qui ne disposent pas d'un accès intégral",
                self.manage_accounts,
            ),
            (
                "Gérer la base de données, les sources de données, les conteneurs et les fonctions personnalisées",
                self.manage_database,
            ),
            ("Gérer les menus personnalisés", self.manage_custom_menus),
            (
                "Autoriser le non-respect des alertes de validation",
                self.override_validation,
            ),
            (
                "Déconnecter les utilisateurs du serveur en cas d'inactivité",
                self.disconnect_when_idle,
            ),
            (
                "Autoriser Ouvrir rapidement à accéder aux modèles et aux scripts",
                self.quick_open,
            ),
            (
                "Autoriser les utilisateurs à modifier leur mot de passe",
                self.change_own_password,
            ),
        ]
    }
}

/// A record operation checked by [`PrivilegeSet::allows`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordOp {
    Edit,
    Create,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivilegeSet {
    pub id: u32,
    /// The name in the UI (French for the standard sets).
    pub name: String,
    pub description: String,
    pub records: RecordAccess,
    /// 🔸 hook: what [`RecordAccess::Custom`] gives every table until the
    /// per-table permissions are specified. The read-only set's custom
    /// access is read for all records (global fields stay writable: the
    /// runtime never checks them).
    pub custom_records: RecordAccess,
    pub layouts: Access,
    pub value_lists: Access,
    pub scripts: Access,
    pub other: OtherPrivileges,
    pub commands: Commands,
    /// Extended privilege keywords, in NET-06's order.
    pub extended: Vec<String>,
    /// `false` for the standard sets (§2.1: greyed, not deletable).
    pub editable: bool,
}

impl PrivilegeSet {
    /// A set made by *Créer…* (§2.2): every list *Accès refusé*, only
    /// « Déconnecter … en cas d'inactivité » checked, `fmreauthenticate10`,
    /// commands *Minimum*.
    pub fn new(id: u32) -> Self {
        Self {
            id,
            name: NEW_SET_NAME.into(),
            description: String::new(),
            records: RecordAccess::NoAccess,
            custom_records: RecordAccess::NoAccess,
            layouts: Access::NoAccess,
            value_lists: Access::NoAccess,
            scripts: Access::NoAccess,
            other: OtherPrivileges {
                print: false,
                export: false,
                manage_extended_privileges: false,
                manage_accounts: false,
                manage_database: false,
                manage_custom_menus: false,
                override_validation: false,
                disconnect_when_idle: true,
                quick_open: false,
                change_own_password: false,
            },
            commands: Commands::Minimum,
            extended: vec![REAUTHENTICATE.into()],
            editable: true,
        }
    }

    /// `Get ( AccountPrivilegeSetName )` / `Get ( CurrentPrivilegeSetName )`:
    /// a standard set's English name, even in the French application.
    pub fn get_name(&self) -> &str {
        crate::accountsteps::account_privilege_set_name(self.id)
            .filter(|_| !self.editable)
            .unwrap_or(&self.name)
    }

    /// `Get ( AccountExtendedPrivileges )`: one keyword per line.
    pub fn get_extended(&self) -> String {
        self.extended.join("\r")
    }

    /// May a non-global field of a record be written, a record created or
    /// deleted (§2.4)? Going to, validating and reverting a record are
    /// always allowed.
    pub fn allows(&self, op: RecordOp) -> bool {
        let access = match self.records {
            RecordAccess::Custom => self.custom_records,
            a => a,
        };
        match access {
            RecordAccess::CreateEditDelete => true,
            RecordAccess::CreateEdit => op != RecordOp::Delete,
            // 🔸 a custom custom: deny.
            RecordAccess::ViewOnly | RecordAccess::NoAccess | RecordAccess::Custom => false,
        }
    }
}

/// Standard set `id` (§2.1), `None` for another id.
pub fn standard(id: u32) -> Option<PrivilegeSet> {
    let &(_, name, _) = PRIVILEGE_SETS.iter().find(|s| s.0 == id)?;
    let full = id == 1;
    let (records, custom, description) = match id {
        1 => (
            RecordAccess::CreateEditDelete,
            RecordAccess::NoAccess,
            "accès à tout",
        ),
        2 => (
            RecordAccess::CreateEditDelete,
            RecordAccess::NoAccess,
            "accès en écriture à tous les enregistrements, aucun accès aux fonctions de conception",
        ),
        _ => (
            RecordAccess::Custom,
            RecordAccess::ViewOnly,
            "accès en lecture à tous les enreg., aucun accès aux fonctions de conception, accès en écriture à toutes les rubriques de type Global",
        ),
    };
    let design = if full {
        Access::Modifiable
    } else {
        Access::ViewOnly
    };
    Some(PrivilegeSet {
        id,
        name: name.into(),
        description: description.into(),
        records,
        custom_records: custom,
        layouts: design,
        value_lists: design,
        scripts: design,
        other: OtherPrivileges {
            print: true,
            export: true,
            manage_extended_privileges: full,
            manage_accounts: full,
            manage_database: full,
            manage_custom_menus: full,
            override_validation: full,
            disconnect_when_idle: !full,
            quick_open: full,
            change_own_password: true,
        },
        commands: Commands::All,
        extended: vec![REAUTHENTICATE.into()],
        editable: false,
    })
}
