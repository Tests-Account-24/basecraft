//! SCH-08 v1.6: *Gérer les menus personnalisés*:
//! - the *Jeux de menus personnalisés* tab (§2.1, §2.9): the sets with
//!   their menus or comments (the column header switches), the count,
//!   *Créer…* and *Modifier…* open *Modifier le jeu de menus
//!   personnalisés* (name, comment, the menus with *Ajouter…*
//!   (« Sélectionner un menu ») and *Supprimer*), *Dupliquer*, *Supprimer*
//!   (at once, no question);
//! - the *Menus personnalisés* tab: the custom menus, *Créer…* (an empty
//!   menu or one started from a standard menu, §2.5) and *Modifier le menu
//!   personnalisé* (name, comment, title, *Installer si*, *Inclure dans le
//!   mode*, §2.6, §2.10, and the items: type (*Commande*, *Sous-menu* with
//!   « Sélectionner un menu », *Séparateur*), « En fonction de la commande
//!   existante » with *Spécifier une commande FileMaker*, *Nom de
//!   l'élément*, *Raccourci clavier* (« Définir un Raccourci »), *Action*
//!   (« Définir une action de script »), *Installer si*);
//! - *Menus par défaut du fichier* at the bottom (§2.4), *Mettre à jour*
//!   greyed (§2.9).
//!
//! Each OK, *Dupliquer* and *Supprimer* write into a copy of the file
//! (`menus::State::draft`, by `fmstore::menus`), which the dialogs read;
//! its menus and sets go into the file on the dialog's own *OK* only
//! (§2.9). *Annuler* and the close box forget it, 🔸 after the question
//! Manage Value Lists asks.
//!
//! Items, and the menus of a set, are moved by their ⬍ handle or Ctrl+↑ /
//! Ctrl+↓ (🔸 as BaseCraft's other lists; the order is the item table's,
//! §2.3). Every *Définir…* of a calculation opens « Calcul » (§2.10).
//!
//! An action's step (v1.8 §2.13) is a script's, read and written by
//! `fmp12`. A step whose storage in an item is not known is not taken
//! (one that names a field, a layout…, 🔸); one read but not understood
//! shows as « <étape inconnue> » and stays as it is until replaced.

use eframe::egui::{self, Stroke, StrokeKind::Inside};
use fmp12::scripts::Step;
use fmstore::menus::{self as mn, opt};

use crate::chrome::rgb;
use crate::wpf::{self, INK, ROW_INK, at};
use crate::{App, i18n};

/// UI strings: English keys, French as SCH-08 gives them.
pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Manage Custom Menus" => "Gérer les menus personnalisés",
        "Custom Menus" => "Menus personnalisés",
        "Custom Menu Sets" => "Jeux de menus personnalisés",
        "Menu Name" => "Nom de menu",
        "Display Title" => "Titre de l'écran",
        "Menu Set Name" => "Nom du jeu de menus",
        "Menus/Comments" => "Menus/Commentaires",
        "Create…" => "Créer...",
        "Edit…" => "Modifier...",
        "Duplicate" => "Dupliquer",
        "Delete" => "Supprimer",
        "Create" => "Créer",
        "Add…" => "Ajouter…",
        "Default menu set for this file:" => "Menus par défaut du fichier :",
        "[Standard FileMaker Menus]" => "[Menus FileMaker standard]",
        "Start with an empty menu" => "Commencer avec un menu vide",
        "Start with a standard FileMaker menu" => "Commencer avec un menu standard de FileMaker",
        "Edit Custom Menu" => "Modifier le menu personnalisé",
        "Edit Custom Menu Set" => "Modifier le jeu de menus personnalisés",
        "Select a Menu" => "Sélectionner un menu",
        "Specify FileMaker Command" => "Spécifier une commande FileMaker",
        "Comment:" => "Commentaire :",
        "Menu Title:" => "Titre du menu :",
        "Default:" => "Par défaut :",
        "Override:" => "Ignorer le titre :",
        "Include in mode:" => "Inclure dans le mode :",
        "Browse" => "Utilisation(z)",
        "Find" => "Recherche",
        "Preview" => "Prévisualisation",
        "Menu Items:" => "Eléments de menu(k) :",
        "Menu Item Type:" => "Type d'élément de menu :",
        "Command" => "Commande",
        "Submenu" => "Sous-menu",
        "Separator" => "Séparateur",
        "Based on existing command" => "En fonction de la commande existante :",
        "Specify…" => "Spécifier…",
        "Item Name:" => "Nom de l'élément :",
        "Keyboard Shortcut:" => "Raccourci clavier :",
        "Action:" => "Action:",
        "Install when:" => "Installer si :",
        "Normally Appears On" => "Apparaît normalement sur",
        "Menus in" => "Menus dans",
        "Standard FileMaker menus (shown in brackets \"[ ]\") can be included, but cannot be customized." => {
            "Les menus standard de FileMaker (indiqués entre crochets \"[ ]\") peuvent être inclus, mais ne sont pas personnalisables."
        }
        "Cancel" => "Annuler",
        "Are you sure you want to discard all changes made in this window?" => {
            "Souhaitez-vous vraiment supprimer toutes les modifications effectuées dans cette fenêtre ?"
        }
        "This change could not be made. Nothing was written." => {
            "Cette modification n'a pas pu être faite. Rien n'a été écrit."
        }
        "<None>" => "<Aucun>",
        "Menus/Comments (Click to toggle)" => "Menus/Commentaires (Cliquer pour permuter)",
        "Update" => "Mettre à jour",
        "Perform Script [ “<unknown>” ; Specified: From list ]" => {
            "Exécuter script [ “<inconnu>” ; Spécifié: Depuis liste ]"
        }
        "Menu sets" => "Jeux de menu",
        "Standard FileMaker menu list" => "Liste des menus FileMaker standard",
        "Specify options for this custom menu. Changes affect all menu sets that include it." => {
            "Spécifiez des options pour ce menu personnalisé. Les modifications affectent tous les jeux de menus dont il fait partie."
        }
        "Menu Name:" => "Nom de menu :",
        "Used in menu sets:" => "Utilisé dans les jeux de menus :",
        // FileMaker's own captions show their access keys this way.
        "Define…(h)" => "Définir...(h)",
        "Define…(w)" => "Définir...(w)",
        "Install when (b):" => "Installer si (b):",
        "Override default behaviors:" => "Remplacer les comportements par défaut :",
        "(Provides the default item name, shortcut, enabling and action.)" => {
            "(Fournit le nom d'élément par défaut, le raccourci, l'activation et l'action.)"
        }
        "Command list" => "Liste des commandes",
        "Select a menu to use:" => "Sélectionner un menu à utiliser :",
        "New" => "Nouveau",
        "Select a standard FileMaker command to provide default behavior for the menu item." => {
            "Sélectionnez une commande FileMaker standard pour indiquer un comportement par défaut pour l'élément de menu."
        }
        "Select a standard FileMaker command to provide default behavior for the\nmenu item." => {
            "Sélectionnez une commande FileMaker standard pour indiquer un comportement par\ndéfaut pour l'élément de menu."
        }
        "Menu Item:" => "Elément de menu :",
        "Shortcut:" => "Raccourci :",
        "Clear" => "Effacer",
        "Press Ctrl and another key to set the shortcut for this menu item. You can also include Shift and Alt." => {
            "Appuyez sur Ctrl et sur une autre touche pour définir le raccourci de cet élément de menu. Vous pouvez également inclure Maj et Alt."
        }
        "Press Ctrl and another key to set the shortcut for this menu item.
You can also include Shift and Alt." => {
            "Appuyez sur Ctrl et sur une autre touche pour définir le raccourci de
cet élément de menu. Vous pouvez également inclure Maj et Alt."
        }
        "Create Custom Menu" => "Créer un menu personnalisé",
        "Specify a standard FileMaker menu to use as the starting point for a custom menu, or create an empty menu." => {
            "Spécifier un menu FileMaker standard à utiliser comme point de départ d'un menu personnalisé ou créer un menu vide."
        }
        "Specify a standard FileMaker menu to use as the starting point
for a custom menu, or create an empty menu." => {
            "Spécifier un menu FileMaker standard à utiliser comme point de départ
d'un menu personnalisé ou créer un menu vide."
        }
        "Reorder" => "Réorganiser",
        "View by:" => "Afficher par :",
        "creation order" => "ordre de création",
        "Used in Menu Sets/Comments (Click to toggle)" => {
            "Utilisé dans les jeux de menus/commentaires (Cliquer pour permuter)"
        }
        "Custom menus are used in menu sets. Start with an empty menu or a copy of a standard FileMaker menu." => {
            "Les menus personnalisés sont utilisés dans les jeux de menus. Commencez avec un menu vide ou une copie d'un menu standard de FileMaker."
        }
        "Custom menus are used in menu sets. Start with an empty menu or a copy
of a standard FileMaker menu." => {
            "Les menus personnalisés sont utilisés dans les jeux de menus. Commencez avec un menu vide ou une copie
d'un menu standard de FileMaker."
        }
        "item(s)" => "élément(s)",
        "Define…" => "Définir...",
        "Specify Shortcut" => "Définir un Raccourci",
        "Specify Script Step Action" => "Définir une action de script",
        "Select" => "Sélectionner",
        "(Submenu)" => "(sous-menu)",
        "<unknown step>" => "<étape inconnue>",
        "Search steps" => "Rechercher une action",
        "BaseCraft cannot keep a step that names a field, a layout or another object in a menu item yet." => {
            "BaseCraft ne sait pas encore conserver dans un élément de menu une action qui désigne une rubrique, un modèle ou un autre objet."
        }
        "Menu sets are collections of custom menus. A custom menu set can be used in place of FileMaker's standard menu set in your database solution." => {
            "Les jeux de menus sont des ensembles de menus personnalisés. Un jeu de menus personnalisé peut être utilisé à la place du jeu de menus standard de FileMaker dans votre solution de base de données."
        }
        _ => key,
    }
}

/// §2.1: a new item's *Action*, as the editor shows it.
const DEFAULT_ACTION: &str = "Perform Script [ “<unknown>” ; Specified: From list ]";
/// An action whose stored step BaseCraft does not understand.
const UNKNOWN_STEP: &str = "<unknown step>";

/// *Créer…*'s choice: empty, or the standard menu at this place of
/// [`mn::CREATE_LIST`].
#[derive(Clone, Debug)]
struct Create {
    standard: bool,
    pick: usize,
}

impl Create {
    fn new() -> Self {
        Self {
            standard: true,
            pick: 0,
        }
    }
}

/// *Type d'élément de menu*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Command,
    Submenu,
    Separator,
}

/// One item of the menu being edited.
#[derive(Clone, Debug)]
struct Row {
    /// Its place in the stored table; `None` for a new item.
    orig: Option<usize>,
    /// The place of the stored item it was duplicated from: the
    /// calculations not retyped are that item's.
    like: Option<usize>,
    kind: Kind,
    /// The standard command (0 = none).
    command: u32,
    /// *Nom de l'élément*'s calculation text when overridden.
    name: Option<String>,
    /// *Installer si*'s calculation text.
    install: String,
    /// v1.6 §2.10: the sub-menu's menu (id, title shown).
    link: Option<(u32, String)>,
    /// v1.6 §2.10: the overriding shortcut (key, modifiers).
    shortcut: Option<(u8, u8)>,
    /// v1.6 §2.10: the action is overridden; its step (v1.8 §2.13;
    /// `None`: stored, not understood), and whether it is to be written.
    action: bool,
    step: Option<Step>,
    step_set: bool,
    changed: bool,
}

impl Row {
    fn new() -> Self {
        Self {
            orig: None,
            like: None,
            kind: Kind::Command,
            command: 0,
            name: None,
            install: "1".to_string(),
            link: None,
            shortcut: None,
            action: false,
            step: Some(Step::new(fmp12::scripts::id::PERFORM_SCRIPT)),
            step_set: false,
            changed: true,
        }
    }

    /// *Dupliquer* (VIS-87): a new item with this one's settings; `None`
    /// when its action's step is not understood, which it would lose.
    fn copy(&self) -> Option<Self> {
        let kept = |s| fmp12::scripts_save::menu_action_items(s).is_some();
        (!self.action || self.step.as_ref().is_some_and(kept)).then(|| Self {
            orig: None,
            like: self.orig.or(self.like),
            step_set: self.action,
            changed: true,
            ..self.clone()
        })
    }

    /// The shortcut shown: the overriding one, else the command's.
    fn keys(&self) -> String {
        let keys = match self.shortcut {
            Some((k, m)) => mn::shortcut_text(k, m).unwrap_or_default(),
            None => self.default_name().map(|d| d.1).unwrap_or_default(),
        };
        match i18n::french() {
            true => keys,
            false => keys.replace("Maj+", "Shift+").replace("Suppr", "Del"),
        }
    }

    /// The command's default name (`&` removed) and shortcut.
    fn default_name(&self) -> Option<(String, String)> {
        mn::command_info(self.command)
            .map(|(n, k)| (i18n::shown(&n.replace('&', "")), k.to_string()))
    }

    /// The row as the list shows it (« <inconnu> » for an item with no
    /// settings, §2.1).
    fn label(&self) -> String {
        if self.kind == Kind::Separator {
            return "-".to_string();
        }
        // §2.10: « Sans titre (sous-menu) ».
        if let Some((_, title)) = &self.link {
            return format!("{title} {}", t("(Submenu)"));
        }
        let def = self.default_name();
        let name = match &self.name {
            Some(n) => unquote(n).replace('&', ""),
            None => def
                .as_ref()
                .map_or_else(|| i18n::shown("<inconnu>"), |d| d.0.clone()),
        };
        let keys = self.keys();
        match self.kind {
            Kind::Submenu => format!("{name} ▸"),
            _ if !keys.is_empty() => format!("{name}    {keys}"),
            _ => name,
        }
    }
}

/// A text constant's text, else the calculation as typed.
fn unquote(s: &str) -> String {
    let s = s.trim();
    match s.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
        Some(x) if !x.contains('"') => x.to_string(),
        _ => s.to_string(),
    }
}

/// Which calculation box a « Calcul » dialog fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CalcBox {
    Title,
    Install,
    ItemName,
    ItemInstall,
}

/// « Définir une action de script » while open.
#[derive(Clone, Debug)]
struct StepDlg {
    /// The one step; `None`: the stored one is not understood.
    st: Option<Step>,
    ed: crate::workspace::StepEditor,
    /// The row picked in *Actions*, and its search.
    pick: Option<u16>,
    search: String,
}

impl StepDlg {
    fn new(st: Option<Step>) -> Self {
        Self {
            st,
            ed: Default::default(),
            pick: None,
            search: String::new(),
        }
    }
}

/// *Modifier le menu personnalisé* on menu `id`.
#[derive(Clone, Debug)]
struct Edit {
    id: u32,
    base: u32,
    name: String,
    comment: String,
    override_title: bool,
    title: String,
    modes: [bool; 3],
    /// v1.6 §2.10: the menu's own *Installer si*, and as read.
    install: String,
    install_was: String,
    rows: Vec<Row>,
    /// Stored items deleted (their places in the stored table).
    removed: Vec<usize>,
    sel: Option<usize>,
    /// *Spécifier une commande FileMaker* while open: the command picked.
    specify: Option<Option<u32>>,
    /// « Sélectionner un menu » for a sub-menu while open.
    pick: Option<Option<u32>>,
    /// « Définir un Raccourci » while open: the keys pressed.
    keys: Option<Option<(u8, u8)>>,
    /// « Définir une action de script » while open.
    step: Option<StepDlg>,
    /// « Calcul » while open: its box, then the text, occurrence and
    /// search of the calculation editor.
    calc: Option<(CalcBox, (String, u32, String))>,
    /// The occurrence it opens on: the current layout's.
    to: u32,
}

impl Edit {
    /// *Définir…* beside `which`: « Calcul » on its text.
    fn define(&mut self, which: CalcBox) {
        if let Some(s) = self.calc_text(which) {
            let s = s.clone();
            self.calc = Some((which, (s, self.to, String::new())));
        }
    }

    fn calc_text(&mut self, which: CalcBox) -> Option<&mut String> {
        let row = self.sel.and_then(|i| self.rows.get_mut(i));
        match which {
            CalcBox::Title => Some(&mut self.title),
            CalcBox::Install => Some(&mut self.install),
            CalcBox::ItemName => row?.name.as_mut(),
            CalcBox::ItemInstall => Some(&mut row?.install),
        }
    }

    /// No dialog of the editor's is open over it.
    fn in_front(&self) -> bool {
        self.specify.is_none()
            && self.pick.is_none()
            && self.keys.is_none()
            && self.step.is_none()
            && self.calc.is_none()
    }

    /// The items as the list shows them.
    fn labels(&self) -> Vec<String> {
        self.rows.iter().map(Row::label).collect()
    }
}

/// *Modifier le jeu de menus personnalisés*.
#[derive(Clone, Debug)]
struct SetEdit {
    /// `None` for *Créer…*.
    id: Option<u32>,
    name: String,
    comment: String,
    menus: Vec<u32>,
    sel: Option<usize>,
    /// « Sélectionner un menu » while open: the menu picked.
    pick: Option<Option<u32>>,
}

#[derive(Clone, Debug, Default)]
struct Dialog {
    /// 0 = *Jeux de menus personnalisés*, 1 = *Menus personnalisés*.
    tab: usize,
    /// (id, name, title shown).
    menus: Vec<(u32, String, String)>,
    /// The comments of `menus`.
    menu_comments: Vec<String>,
    /// Every menu, standard ones as `[Name]` (« Sélectionner un menu »).
    names: Vec<(u32, String)>,
    /// (id, name, comment), the standard set first.
    sets: Vec<(u32, String, String)>,
    /// Each custom set's menus, in order.
    set_menus: Vec<(u32, Vec<u32>)>,
    default_set: u32,
    selected: Option<u32>,
    set_selected: Option<u32>,
    create: Option<Create>,
    edit: Option<Edit>,
    set_edit: Option<SetEdit>,
    error: Option<String>,
    /// §2.9: each tab's last column shows the comments (header clicked).
    comments: [bool; 2],
    /// *Annuler* with changes: the question shows.
    discard: bool,
}

impl Dialog {
    fn menu_name(&self, id: u32) -> String {
        self.names
            .iter()
            .find(|n| n.0 == id)
            .map_or_else(|| id.to_string(), |n| n.1.clone())
    }

    /// A menu's title as the lists show it (`Sans titre`).
    fn menu_title(&self, id: u32) -> String {
        match self.menus.iter().find(|m| m.0 == id) {
            Some(m) => unquote(&m.2),
            None => self.menu_name(id).trim_matches(['[', ']']).to_string(),
        }
    }

    /// « Sélectionner un menu »'s rows (§2.9): « <name> <title> », the
    /// standard menus as « [Format] Format », without `except`.
    fn pick_rows(&self, except: Option<u32>) -> Vec<(u32, String, String)> {
        self.names
            .iter()
            .filter(|n| Some(n.0) != except)
            .map(|(id, n)| (*id, n.clone(), self.menu_title(*id)))
            .collect()
    }

    /// §2.9: the second column of set `id`: its menus, comma-separated,
    /// or its comment; nothing for the standard set.
    fn set_column(&self, id: u32, comment: &str) -> String {
        if self.comments[0] {
            return comment.to_string();
        }
        self.set_menus
            .iter()
            .find(|s| s.0 == id && id > mn::STANDARD_SET)
            .map_or(String::new(), |s| {
                let names: Vec<String> = s.1.iter().map(|m| self.menu_name(*m)).collect();
                names.join(", ")
            })
    }
}

/// Where the dialog of `file` (`windows::State::file`) is kept: the open
/// files' windows share one `Context`.
fn dialog_id(file: u64) -> egui::Id {
    egui::Id::NULL.with(("manage_custom_menus", file))
}

const MODE_BITS: [u32; 3] = [opt::BROWSE, opt::FIND, opt::PREVIEW];

impl App {
    /// Opens *Gérer les menus personnalisés* for the open file.
    pub(crate) fn open_custom_menus(&mut self, ctx: &egui::Context) {
        if self.remote_refuses(t("Manage Custom Menus")) {
            return;
        }
        self.menu_state.draft = None;
        let mut dlg = Dialog {
            tab: 1,
            ..Dialog::default()
        };
        self.read_custom_menus(&mut dlg);
        let id = dialog_id(self.wins.file);
        ctx.data_mut(|m| m.insert_temp(id, dlg));
    }

    /// The dialog is open.
    pub(crate) fn managing_menus(&self, ctx: &egui::Context) -> bool {
        ctx.data(|m| m.get_temp::<Dialog>(dialog_id(self.wins.file)))
            .is_some()
    }

    /// « Définir un Raccourci » is open: the window's own keys wait.
    pub(crate) fn capturing(&self, ctx: &egui::Context) -> bool {
        ctx.data(|m| m.get_temp::<Dialog>(dialog_id(self.wins.file)))
            .is_some_and(|d| d.edit.is_some_and(|e| e.keys.is_some()))
    }

    /// The file with the dialog's changes.
    fn draft(&self) -> &[u8] {
        let file = || self.doc.as_ref().map_or(&[][..], |d| d.file.bytes());
        self.menu_state.draft.as_deref().unwrap_or_else(file)
    }

    fn read_custom_menus(&self, dlg: &mut Dialog) {
        let menus = mn::read_menus(self.draft()).unwrap_or_default();
        dlg.menus = menus
            .values()
            .filter(|m| !m.standard)
            .map(|m| (m.id, m.name.clone(), self.menu_title_text(m)))
            .collect();
        dlg.menu_comments = menus
            .values()
            .filter(|m| !m.standard)
            .map(|m| m.comment.clone())
            .collect();
        dlg.names = menus
            .values()
            .map(|m| {
                let n = if m.standard {
                    format!("[{}]", i18n::shown(&m.name))
                } else {
                    m.name.clone()
                };
                (m.id, n)
            })
            .collect();
        let sets = mn::read_menu_sets(self.draft()).unwrap_or_default();
        dlg.set_menus = sets.values().map(|s| (s.id, s.menus.clone())).collect();
        dlg.sets = sets
            .into_values()
            .map(|s| {
                let name = if s.standard {
                    t("[Standard FileMaker Menus]").to_string()
                } else {
                    s.name
                };
                (s.id, name, s.comment)
            })
            .collect();
        dlg.default_set = mn::read_default_set(self.draft()).unwrap_or(mn::STANDARD_SET);
    }

    /// The title as the list shows it: the calculation's text, else the
    /// standard menu's name.
    fn menu_title_text(&self, m: &mn::Menu) -> String {
        match (&m.title, self.doc.as_ref()) {
            (Some(c), Some(d)) => crate::design::objects::calc_shown(d, &c.source),
            _ => mn::standard_base(m.base()).map_or(String::new(), |b| i18n::shown(b.name)),
        }
    }

    /// Shows the dialog and its sub-dialogs while it is open.
    pub(crate) fn custom_menus_dialog(&mut self, ctx: &egui::Context) {
        let id = dialog_id(self.wins.file);
        let Some(mut dlg) = ctx.data(|m| m.get_temp::<Dialog>(id)) else {
            return;
        };
        let title = self.doc.as_ref().map_or(String::new(), |d| {
            format!("{} {}", t("Manage Custom Menus"), i18n::quoted(&d.name))
        });
        let mut click = None;
        let front = dlg.edit.is_none()
            && dlg.set_edit.is_none()
            && dlg.create.is_none()
            && dlg.error.is_none()
            && !dlg.discard;
        let shut = wpf::dialog(ctx, "manage_custom_menus", &title, [620.0, 480.0], |ui| {
            behind(ui, !front);
            click = main_page(ui, &mut dlg);
        });
        let mut done = false;
        if matches!(click, Some(Click::Ok)) {
            match self.keep_menus() {
                Ok(()) => done = true,
                Err(e) => dlg.error = Some(e),
            }
        } else if (shut && front) || matches!(click, Some(Click::Cancel)) {
            dlg.discard = self.menus_changed().unwrap_or(true);
            done = !dlg.discard;
        }
        if dlg.discard {
            // An OS window of its own, over the dialog's.
            let msg = t("Are you sure you want to discard all changes made in this window?");
            let hit = wpf::alert(
                ctx,
                "cm_discard",
                [367.0, 172.0],
                (msg, [61.0, 41.0]),
                None,
                &[
                    (t("Delete"), [218.0, 139.0, 70.0, 22.0]),
                    (t("Cancel"), [296.0, 139.0, 60.0, 22.0]),
                ],
            );
            dlg.discard = hit.is_none();
            done |= hit == Some(0);
        }
        match click {
            Some(Click::Edit) => {
                if let Some(id) = dlg.selected {
                    dlg.edit = self.begin_edit(id);
                }
            }
            Some(Click::Default(set)) => {
                match self.write_draft(|b| mn::write_default_set(b, set, Default::default())) {
                    Ok(()) => dlg.default_set = set,
                    Err(e) => dlg.error = Some(e),
                }
            }
            // §2.9: *Dupliquer* adds « <name> Copie »; *Supprimer* removes
            // the set at once (the file default goes back to the standard
            // set, layouts keep the id).
            Some(Click::Duplicate(id)) => {
                let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
                let mut made = None;
                let r = self.write_draft(|b| {
                    made = Some(mn::duplicate_menu_set(b, id, who, st)?);
                    Ok(())
                });
                match r {
                    Ok(()) => {
                        self.read_custom_menus(&mut dlg);
                        dlg.set_selected = made;
                    }
                    Err(e) => dlg.error = Some(e),
                }
            }
            Some(Click::Delete(id)) => {
                let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
                match self.write_draft(|b| mn::delete_menu_set(b, id, who, st)) {
                    Ok(()) => {
                        self.read_custom_menus(&mut dlg);
                        dlg.set_selected = None;
                    }
                    Err(e) => dlg.error = Some(e),
                }
            }
            _ => {}
        }
        // Over « Sélectionner un menu » when its + opened it; else before
        // the editor it opens.
        let chooser = dlg.edit.is_some() || dlg.set_edit.is_some();
        if dlg.create.is_some() && !chooser {
            self.create_dialog(ctx, &mut dlg);
        }
        if dlg.set_edit.is_some() {
            self.set_dialog(ctx, &mut dlg);
        }
        // After the set editor, whose *Modifier…* opens it.
        if dlg.edit.is_some() {
            self.edit_dialog(ctx, &mut dlg);
        }
        if dlg.create.is_some() && chooser {
            self.create_dialog(ctx, &mut dlg);
        }
        // Over the dialog whose OK was refused, or whose write failed.
        if let Some(e) = &dlg.error {
            // What the file holds is not in a form BaseCraft can change.
            let e = &match e.strip_prefix("malformed ") {
                Some(what) => format!(
                    "{} ({what})",
                    t("This change could not be made. Nothing was written.")
                ),
                None => e.clone(),
            };
            // (It grows with the message.)
            let ok = ("OK", [331.0, 89.0, 75.0, 22.0]);
            let msg = (e.as_str(), [66.0, 41.0]);
            if wpf::alert(ctx, "cm_error", [420.0, 125.0], msg, None, &[ok]).is_some() {
                dlg.error = None;
            }
        }
        if done {
            self.menu_state.draft = None;
        }
        ctx.data_mut(|m| {
            if done {
                m.remove::<Dialog>(id);
            } else {
                m.insert_temp(id, dlg);
            }
        });
    }

    /// Whether the dialog's menus and sets are not the file's.
    fn menus_changed(&self) -> Result<bool, String> {
        let (Some(draft), Some(d)) = (&self.menu_state.draft, &self.doc) else {
            return Ok(false);
        };
        let read = |b| mn::read_state(b).map_err(|e| e.to_string());
        Ok(read(draft)? != read(d.file.bytes())?)
    }

    /// §2.9, the dialog's *OK*: its menus and sets go into the file, which
    /// is to be saved, and the menu bar's follow.
    fn keep_menus(&mut self) -> Result<(), String> {
        if !self.menus_changed()? {
            return Ok(());
        }
        let state = mn::read_state(self.draft()).map_err(|e| e.to_string())?;
        let d = self.doc.as_mut().ok_or("no file")?;
        crate::design::write_layouts(d)?;
        let mut b = d.file.bytes().to_vec();
        mn::restore(&mut b, &state, Default::default()).map_err(|e| e.to_string())?;
        d.db.reload_schema(&mut d.file, b)
            .map_err(|e| e.to_string())?;
        self.dirty = true;
        self.refresh_menus();
        Ok(())
    }

    /// Runs `f` on the dialog's copy of the file ([`Self::keep_menus`]).
    fn write_draft(
        &mut self,
        f: impl FnOnce(&mut Vec<u8>) -> Result<(), fmstore::scripts::ScriptError>,
    ) -> Result<(), String> {
        let mut b = self.draft().to_vec();
        f(&mut b).map_err(|e| e.to_string())?;
        self.menu_state.draft = Some(b);
        Ok(())
    }

    /// After the dialog: the bar's menus are read again, and the engine's
    /// sets and file default follow (the bar changes at once, §2.9).
    pub(crate) fn refresh_menus(&mut self) {
        self.menu_state.custom = None;
        let (Some(d), Some(e)) = (self.doc.as_ref(), self.engine.as_mut()) else {
            return;
        };
        let b = d.file.bytes();
        e.menu_sets = mn::read_menu_sets(b)
            .unwrap_or_default()
            .into_values()
            .filter(|s| !s.standard)
            .map(|s| (s.id, s.name))
            .collect();
        e.default_menu_set = mn::read_default_set(b).unwrap_or(mn::STANDARD_SET);
    }

    /// *Créer…*: « Commencer avec un menu standard de FileMaker » chosen
    /// by default (§2.5); only the standard menus whose number is known
    /// can be picked.
    fn create_dialog(&mut self, ctx: &egui::Context, dlg: &mut Dialog) {
        let Some(mut c) = dlg.create.clone() else {
            return;
        };
        let mut ok = None;
        let shut = wpf::dialog(
            ctx,
            "create_custom_menu",
            t("Create Custom Menu"),
            [424.0, 253.0],
            |ui| {
                // VIS-87c: capture pixels.
                let o = wpf::origin(ui);
                let intro = t(
                    "Specify a standard FileMaker menu to use as the starting point for a custom menu, or create an empty menu.",
                );
                let shown = t(
                    "Specify a standard FileMaker menu to use as the starting point
for a custom menu, or create an empty menu.",
                );
                wpf::para_lines(ui, at(o, [11.0, 41.0, 374.0, 30.0]), intro, shown);
                let empty = t("Start with an empty menu");
                if wpf::radio_in(
                    ui,
                    at(o, [11.0, 79.0, 400.0, 16.0]),
                    empty,
                    !c.standard,
                    true,
                ) {
                    c.standard = false;
                }
                let std = t("Start with a standard FileMaker menu");
                if wpf::radio_in(ui, at(o, [11.0, 99.0, 297.0, 16.0]), std, c.standard, true) {
                    c.standard = true;
                }
                let frame = at(o, [29.0, 122.0, 385.0, 117.0]);
                wpf::list_box(ui, frame, rgb(0xB7D9ED));
                crate::chrome::region(ui, frame, t("Standard FileMaker menu list"));
                let inner = at(o, [31.0, 124.0, 381.0, 113.0]);
                let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                rows.set_clip_rect(inner.intersect(ui.clip_rect()));
                egui::ScrollArea::vertical()
                    .id_salt("cm_create_rows")
                    .auto_shrink(false)
                    .show(&mut rows, |ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        for (i, name) in mn::CREATE_LIST.iter().enumerate() {
                            let (rr, _) = ui
                                .allocate_exact_size(egui::vec2(364.0, 20.0), egui::Sense::hover());
                            let rr = rr.with_max_y(rr.bottom() - 1.0);
                            let o = rr.min - egui::vec2(31.0, 124.0);
                            let known = STD.iter().any(|b| b.name == *name);
                            if c.standard && c.pick == i {
                                fill_selected(ui, rr);
                            }
                            let ink = if known && c.standard {
                                ROW_INK
                            } else {
                                wpf::INK_OFF
                            };
                            let name = &i18n::shown(name);
                            let row = wpf::named_row(ui, rr, name);
                            let hit =
                                wpf::cell(ui, at(o, [41.0, 126.0, 340.0, 15.0]), 340.0, name, ink);
                            if known && c.standard && (hit.clicked() || row.clicked()) {
                                c.pick = i;
                            }
                        }
                    });
                ok = ok_cancel(ui, o, 259.0, 250.0);
            },
        );
        dlg.create = Some(c.clone());
        match ok.or(shut.then_some(false)) {
            Some(true) => {
                dlg.create = None;
                let number = STD
                    .iter()
                    .find(|b| b.name == mn::CREATE_LIST[c.pick])
                    .map(|b| b.number)
                    .filter(|_| c.standard);
                match self.create_custom_menu(number) {
                    Ok(id) => {
                        self.read_custom_menus(dlg);
                        dlg.selected = Some(id);
                        // From « Sélectionner un menu »: picked there.
                        let sub = dlg.edit.as_mut().map(|e| &mut e.pick);
                        match sub.or(dlg.set_edit.as_mut().map(|s| &mut s.pick)) {
                            Some(pick) => *pick = pick.map(|_| Some(id)),
                            None => dlg.edit = self.begin_edit(id),
                        }
                    }
                    Err(e) => dlg.error = Some(e),
                }
            }
            Some(false) => dlg.create = None,
            None => {}
        }
    }

    /// Creates an empty menu (« Sans titre », title `"Sans titre"`, key
    /// `02` = `3F`) or one started from standard menu `number`.
    fn create_custom_menu(&mut self, number: Option<u32>) -> Result<u32, String> {
        let d = self.doc.as_ref().ok_or("no file")?;
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let mut b = self.draft().to_vec();
        let id = match number {
            Some(n) => mn::create_menu_from_standard(&mut b, n, who, st),
            None => {
                let title = crate::design::objects::compile(
                    d,
                    &format!("\"{}\"", i18n::shown("Sans titre")),
                )?;
                // v1.7 §2.12: `Sans titre`, then `Sans titre 2`.
                let taken = mn::read_menus(&b).map_err(|e| e.to_string())?;
                let taken = |n: &str| taken.values().any(|m| m.name.eq_ignore_ascii_case(n));
                let name = std::iter::once(i18n::shown("Sans titre"))
                    .chain((2..).map(|i| i18n::shown(&format!("Sans titre {i}"))))
                    .find(|n| !taken(n))
                    .unwrap_or_default();
                let new = mn::NewMenu {
                    name: &name,
                    comment: "",
                    title: Some(calc(title)),
                    options: mn::encode_options(0, opt::TITLE | opt::STARTED_EMPTY | opt::MODES),
                };
                mn::create_menu(&mut b, &new, who, st)
            }
        }
        .map_err(|e| e.to_string())?;
        self.menu_state.draft = Some(b);
        Ok(id)
    }

    fn begin_edit(&self, id: u32) -> Option<Edit> {
        let d = self.doc.as_ref()?;
        let mut all = mn::read_menus(self.draft()).ok()?;
        let m = all.remove(&id)?;
        let base = mn::standard_base(m.base());
        let text = |c: &fmstore::scripts::Calc| crate::design::objects::calc_text(d, &c.source);
        let rows = m
            .items
            .iter()
            .enumerate()
            .map(|(n, i)| {
                let link = m.submenu_of(i);
                let kind = match link {
                    _ if i.separator() => Kind::Separator,
                    Some(_) => Kind::Submenu,
                    None => Kind::Command,
                };
                Row {
                    orig: Some(n),
                    like: None,
                    kind,
                    command: i.command(),
                    name: i.name.as_ref().map(text),
                    install: i.install.as_ref().map_or("1".to_string(), text),
                    link: link.map(|l| {
                        let t = all.get(&l).map_or_else(
                            || i18n::shown("<inconnu>"),
                            |x| {
                                if x.standard {
                                    i18n::shown(&x.name)
                                } else {
                                    unquote(&self.menu_title_text(x))
                                }
                            },
                        );
                        (l, t)
                    }),
                    shortcut: i.shortcut(),
                    action: i.action(),
                    // (A sub-menu's reference is its menu, not a script.)
                    step: match link {
                        Some(_) => Row::new().step,
                        None => fmp12::scripts::menu_action(i),
                    },
                    step_set: false,
                    changed: false,
                }
            })
            .collect();
        let install = m.install.as_ref().map_or("1".to_string(), text);
        Some(Edit {
            id,
            base: m.base(),
            name: m.name.clone(),
            comment: m.comment.clone(),
            override_title: m.title.is_some(),
            // §2.5: *Ignorer le titre* offers `"&Edition"`.
            title: match (&m.title, base) {
                (Some(c), _) => text(c),
                (None, Some(b)) => i18n::shown(b.title),
                (None, None) => format!("\"{}\"", i18n::shown("Sans titre")),
            },
            modes: MODE_BITS.map(|b| m.in_mode(b)),
            install_was: install.clone(),
            install,
            rows,
            removed: Vec::new(),
            sel: None,
            specify: None,
            pick: None,
            keys: None,
            step: None,
            calc: None,
            to: d
                .layouts
                .get(self.layout)
                .map_or(0, |l| (l.table_occurrence & 0xFFF) as u32),
        })
    }

    /// *Modifier le menu personnalisé*.
    fn edit_dialog(&mut self, ctx: &egui::Context, dlg: &mut Dialog) {
        let Some(mut e) = dlg.edit.clone() else {
            return;
        };
        let used = dlg.set_menus.iter().filter(|s| s.1.contains(&e.id)).count();
        let mut ok = None;
        // (Or an alert, or « Créer un menu personnalisé » from a +.)
        let front = e.in_front() && dlg.create.is_none() && dlg.error.is_none();
        let scripts = self.engine.as_ref().map_or(&[][..], |x| &x.scripts);
        let shut = wpf::dialog(
            ctx,
            "edit_custom_menu",
            t("Edit Custom Menu"),
            [757.0, 520.0],
            |ui| {
                // What its dialogs fill in is for the item they were opened on.
                behind(ui, !front);
                // VIS-87: capture pixels.
                let o = wpf::origin(ui);
                let intro = t(
                    "Specify options for this custom menu. Changes affect all menu sets that include it.",
                );
                wpf::text(ui, o, 11.0, 42.0, intro, INK);
                let name = t("Menu Name:");
                wpf::ink(ui, o, 11.0, 68.0, name, INK);
                wpf::text_box(
                    ui,
                    at(o, [125.0, 64.0, 320.0, 22.0]),
                    &mut e.name,
                    name,
                    true,
                );
                let used = format!("({} {used})", t("Used in menu sets:"));
                crate::chrome::region(ui, at(o, [460.0, 64.0, 275.0, 22.0]), &used);
                wpf::text(ui, o, 460.0, 68.0, &used, INK);
                let comment = t("Comment:");
                wpf::ink(ui, o, 11.0, 95.0, comment, INK);
                let r = at(o, [125.0, 91.0, 616.0, 22.0]);
                wpf::text_box(ui, r, &mut e.comment, comment, true);
                let title = t("Menu Title:");
                crate::chrome::region(ui, at(o, [11.0, 118.0, 81.0, 22.0]), title);
                wpf::text(ui, o, 11.0, 122.0, title, INK);
                // An empty menu has no default title (§2.1: « "<Aucun>" »).
                let default = match mn::standard_base(e.base) {
                    Some(b) => format!("{} \"{}\"", t("Default:"), i18n::shown(b.name)),
                    None => format!("{} \"{}\"", t("Default:"), t("<None>")),
                };
                let r = at(o, [125.0, 118.0, 143.0, 22.0]);
                if wpf::radio_in(ui, r, &default, !e.override_title, e.base != 0) {
                    e.override_title = false;
                }
                let r = at(o, [331.0, 118.0, 99.0, 22.0]);
                if wpf::radio_in(ui, r, t("Override:"), e.override_title, true) {
                    e.override_title = true;
                }
                let on = e.override_title;
                wpf::text_box(
                    ui,
                    at(o, [441.0, 118.0, 221.0, 22.0]),
                    &mut e.title,
                    "cm_title",
                    on,
                );
                let r = at(o, [666.0, 118.0, 75.0, 22.0]);
                if wpf::button(ui, r, t("Define…(h)"), on, false).clicked() {
                    e.define(CalcBox::Title);
                }
                wpf::group(ui, o, [125.0, 141.0, 622.0, 68.0], "", wpf::BG);
                // v1.6 §2.10: the menu's own *Installer si*.
                let install = t("Install when:");
                wpf::ink(ui, o, 161.0, 163.0, install, INK);
                let r = at(o, [301.0, 159.0, 300.0, 22.0]);
                wpf::text_box(ui, r, &mut e.install, install, true);
                let r = at(o, [611.0, 159.0, 75.0, 22.0]);
                if wpf::button(ui, r, t("Define…(w)"), true, false).clicked() {
                    e.define(CalcBox::Install);
                }
                let modes = t("Include in mode:");
                crate::chrome::region(ui, at(o, [161.0, 186.0, 119.0, 15.0]), modes);
                wpf::text(ui, o, 161.0, 186.0, modes, INK);
                for (i, (x, w, label)) in [
                    (301.0, 86.0, "Browse"),
                    (406.0, 75.0, "Find"),
                    (501.0, 102.0, "Preview"),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = at(o, [x, 187.0, w, 15.0]);
                    wpf::check_in(ui, r, t(label), true, &mut e.modes[i], true);
                }
                let items = t("Menu Items:");
                wpf::ink(ui, o, 11.0, 230.0, items, INK);
                let frame = at(o, [11.0, 248.0, 262.0, 260.0]);
                wpf::list_box(ui, frame, rgb(0xB7D9ED));
                crate::chrome::region(ui, frame, items);
                let rows_r = at(o, [13.0, 250.0, 258.0, 256.0]);
                let mut rows_ui = ui.new_child(egui::UiBuilder::new().max_rect(rows_r));
                rows_ui.set_clip_rect(rows_r.intersect(ui.clip_rect()));
                let labels = e.labels();
                let mut to = moved_by_key(ui, front, e.sel, labels.len());
                egui::ScrollArea::vertical()
                    .id_salt("cm_items")
                    .auto_shrink(false)
                    .show(&mut rows_ui, |ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        let top = ui.cursor().top();
                        for (i, s) in labels.iter().enumerate() {
                            let size = egui::vec2(258.0, 20.0);
                            let (rr, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            if e.sel == Some(i) {
                                ui.painter().rect_filled(rr, 0.0, rgb(0xDDF5FE));
                                ui.painter().rect_stroke(
                                    rr,
                                    0.0,
                                    Stroke::new(1.0, rgb(0x98DDFB)),
                                    Inside,
                                );
                            }
                            let name = format!("{} {s}", t("Reorder"));
                            let mut hit = wpf::named_row(ui, rr, &name).clicked();
                            let ro = rr.min;
                            let r = at(ro, [4.0, 2.0, 16.0, 16.0]);
                            to = to.or(drag_handle(ui, r, i, labels.len(), top));
                            let r = at(ro, [22.0, 2.0, 132.0, 15.0]);
                            hit |= wpf::cell(ui, r, 132.0, s, ROW_INK).clicked();
                            if hit {
                                e.sel = Some(i);
                            }
                        }
                    });
                if let Some((from, to)) = to {
                    let row = e.rows.remove(from);
                    e.rows.insert(to, row);
                    e.sel = Some(to);
                }
                let b = |x: f32, s: &str, on: bool| {
                    wpf::button(ui, at(o, [x, 518.0, 75.0, 22.0]), s, on, false)
                };
                if b(23.0, t("Create"), true).clicked() {
                    e.rows.push(Row::new());
                    e.sel = Some(e.rows.len() - 1);
                }
                // VIS-87: enabled on an item. 🔸 The copy goes right after it.
                let copy = e.sel.and_then(|i| Some((i + 1, e.rows.get(i)?.copy()?)));
                if b(106.0, t("Duplicate"), copy.is_some()).clicked()
                    && let Some((i, row)) = copy
                {
                    e.rows.insert(i, row);
                    e.sel = Some(i);
                }
                if b(185.0, t("Delete"), e.sel.is_some()).clicked()
                    && let Some(i) = e.sel.take()
                {
                    let r = e.rows.remove(i);
                    e.removed.extend(r.orig);
                }
                wpf::group(ui, o, [289.0, 235.0, 458.0, 273.0], "", wpf::BG);
                let action = match (e.sel.and_then(|i| e.rows.get(i)), self.doc.as_ref()) {
                    (Some(r), Some(d)) => action_text(r, d, scripts),
                    _ => String::new(),
                };
                item_panel(ui, o, &mut e, &action);
                ok = ok_cancel(ui, o, 591.0, 518.0);
            },
        );
        if e.specify.is_some() {
            specify_dialog(ctx, &mut e);
        }
        if e.pick.is_some() {
            let rows = dlg.pick_rows(Some(e.id));
            if let Some(id) = pick_menu_dialog(ctx, &rows, &mut e.pick, &mut dlg.create)
                && let Some(r) = e.sel.and_then(|i| e.rows.get_mut(i))
            {
                r.link = Some((id, dlg.menu_title(id)));
                r.changed = true;
            }
        }
        if e.keys.is_some() {
            shortcut_dialog(ctx, &mut e);
        }
        if let Some(d) = self.doc.as_ref().filter(|_| e.step.is_some()) {
            action_dialog(ctx, d, scripts, &mut e);
        }
        if let (Some((which, c)), Some(d)) = (e.calc.take(), self.doc.as_ref()) {
            let title = if i18n::french() {
                "Calcul"
            } else {
                "Specify Calculation"
            };
            let mut open = Some(c);
            let done = crate::design::controls_ui::calc_dialog_titled(
                ctx,
                d,
                &mut open,
                title,
                None,
                None,
                &|s| crate::design::controls_ui::formula_ok(d, s),
            );
            e.calc = open.map(|c| (which, c));
            if let (Some(text), Some(s)) = (done, e.calc_text(which)) {
                *s = text;
                let item = matches!(which, CalcBox::ItemName | CalcBox::ItemInstall);
                if let Some(r) = e.sel.and_then(|i| e.rows.get_mut(i)).filter(|_| item) {
                    r.changed = true;
                }
            }
        }
        dlg.edit = Some(e.clone());
        match ok.or((shut && front).then_some(false)) {
            Some(true) => match self.apply_menu_edit(&e) {
                Ok(()) => {
                    dlg.edit = None;
                    self.read_custom_menus(dlg);
                }
                Err(x) => dlg.error = Some(x),
            },
            Some(false) => dlg.edit = None,
            None => {}
        }
    }

    /// Writes the edit: key `02` = the base, the §2.6 bits (the others as
    /// they are), the title calculation when overridden; then the items:
    /// those deleted, those changed, those created (appended), and the
    /// order the list shows. What was not changed is not written: a menu
    /// closed with OK as it was leaves the file as it was.
    fn apply_menu_edit(&mut self, e: &Edit) -> Result<(), String> {
        let was = self.begin_edit(e.id).ok_or("no menu")?;
        let d = self.doc.as_ref().ok_or("no file")?;
        let stored = mn::read_menus(self.draft())
            .map_err(|x| x.to_string())?
            .remove(&e.id)
            .ok_or("no menu")?;
        // (The calculation editor writes French function names.)
        let compile =
            |s: &str| crate::design::objects::compile(d, &crate::fr_names::english(s)).map(calc);
        let title = if e.override_title && was.override_title && e.title == was.title {
            stored.title.clone()
        } else if e.override_title {
            Some(compile(&e.title)?)
        } else {
            None
        };
        let mut bits = MODE_BITS
            .iter()
            .zip(e.modes)
            .filter(|(_, on)| *on)
            .fold(stored.bits() & !(opt::MODES | opt::TITLE), |a, (b, _)| {
                a | b
            });
        if title.is_some() {
            bits |= opt::TITLE;
        }
        let new = mn::NewMenu {
            name: &e.name,
            comment: &e.comment,
            title,
            options: mn::encode_options(e.base, bits),
        };
        // Each item as stored: its kind, command, name and *Installer si*
        // (`None` for the constant `1`, as a new item has it).
        let install = match e.install.trim() {
            s if s == e.install_was.trim() => None,
            "1" | "" => Some(None),
            s => Some(Some(compile(s)?)),
        };
        let mut items = Vec::new();
        for r in &e.rows {
            // (A calculation not retyped is given back as it is stored.)
            let old = r
                .orig
                .or(r.like)
                .and_then(|p| was.rows.get(p).zip(stored.items.get(p)));
            let item = match r.kind {
                Kind::Separator => mn::NewItem::Separator,
                // 🔸 0: a sub-menu whose menu was not chosen stays one.
                Kind::Submenu => mn::NewItem::Submenu(r.link.as_ref().map_or(0, |l| l.0)),
                Kind::Command => mn::NewItem::Command {
                    command: r.command,
                    name: match r.name.as_deref().map(str::trim) {
                        _ if old.is_some_and(|(w, _)| w.name == r.name) => {
                            old.and_then(|(_, i)| i.name.clone())
                        }
                        Some(n) if !n.is_empty() => Some(compile(n)?),
                        _ => None,
                    },
                },
            };
            let install = match r.install.trim() {
                _ if old.is_some_and(|(w, _)| w.install == r.install) => {
                    old.and_then(|(_, i)| i.install.clone())
                }
                "1" | "" => None,
                s => Some(compile(s)?),
            };
            items.push((item, install));
        }
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let mut b = self.draft().to_vec();
        let err = |x: fmstore::scripts::ScriptError| x.to_string();
        let head = |x: &Edit| {
            (
                x.name.clone(),
                x.comment.clone(),
                x.override_title,
                x.title.clone(),
                x.modes,
            )
        };
        if head(e) != head(&was) {
            mn::update_menu(&mut b, e.id, &new, who, st).map_err(err)?;
        }
        if let Some(c) = install {
            mn::set_menu_install(&mut b, e.id, c.as_ref(), who, st).map_err(err)?;
        }
        let mut removed = e.removed.clone();
        removed.sort_unstable();
        for &p in removed.iter().rev() {
            mn::remove_menu_item(&mut b, e.id, p, who, st).map_err(err)?;
        }
        let mut order = Vec::new();
        for (r, (item, install)) in e.rows.iter().zip(items) {
            let kept = r
                .orig
                .map(|p| p - removed.iter().filter(|&&x| x < p).count());
            let pos = match kept {
                Some(pos) if !r.changed => {
                    order.push(pos);
                    continue;
                }
                Some(pos) => {
                    mn::update_menu_item(&mut b, e.id, pos, &item, install, who, st)
                        .map_err(err)?;
                    pos
                }
                None => mn::add_menu_item(&mut b, e.id, &item, install, who, st).map_err(err)?,
            };
            order.push(pos);
            // §2.10: a separator or a sub-menu has neither.
            let command = r.kind == Kind::Command;
            let keys = r.shortcut.filter(|_| command);
            if let Some(step) = r.step.as_ref().filter(|_| r.step_set && command) {
                let (record, params) =
                    fmp12::scripts_save::menu_action_items(step).ok_or("menu item step")?;
                mn::set_item_action(&mut b, e.id, pos, &record, &params, who, st).map_err(err)?;
            }
            mn::set_item_overrides(&mut b, e.id, pos, keys, r.action && command, who, st)
                .map_err(err)?;
        }
        mn::order_menu_items(&mut b, e.id, &order, who, st).map_err(err)?;
        self.menu_state.draft = Some(b);
        Ok(())
    }

    /// *Modifier le jeu de menus personnalisés* (§2.1, §2.4).
    fn set_dialog(&mut self, ctx: &egui::Context, dlg: &mut Dialog) {
        let Some(mut s) = dlg.set_edit.clone() else {
            return;
        };
        let mut ok = None;
        let mut edit = false;
        let front =
            s.pick.is_none() && dlg.edit.is_none() && dlg.create.is_none() && dlg.error.is_none();
        // §2.1: a standard menu cannot be edited.
        let custom = |s: &SetEdit| {
            let id = s.sel.and_then(|i| s.menus.get(i)).copied()?;
            dlg.menus.iter().any(|m| m.0 == id).then_some(id)
        };
        let shut = wpf::dialog(
            ctx,
            "edit_custom_menu_set",
            t("Edit Custom Menu Set"),
            [460.0, 400.0],
            |ui| {
                behind(ui, !front);
                // Client coordinates (the title bar is above them).
                let o = ui.max_rect().min;
                wpf::text(ui, o, 12.0, 14.0, t("Menu Set Name"), INK);
                wpf::text_box(
                    ui,
                    at(o, [150.0, 10.0, 298.0, 22.0]),
                    &mut s.name,
                    "cms_name",
                    true,
                );
                wpf::text(ui, o, 12.0, 44.0, t("Comment:"), INK);
                wpf::text_box(
                    ui,
                    at(o, [150.0, 40.0, 298.0, 22.0]),
                    &mut s.comment,
                    "cms_comment",
                    true,
                );
                let head = format!("{} \"{}\"", t("Menus in"), s.name);
                wpf::text(ui, o, 12.0, 74.0, &head, INK);
                wpf::list_box(ui, at(o, [12.0, 92.0, 436.0, 190.0]), rgb(0xB7D9ED));
                let n = s.menus.len();
                let mut to = moved_by_key(ui, front, s.sel, n);
                let r = at(o, [14.0, 94.0, 432.0, 186.0]);
                scroll_rows(ui, "cms_menus", r, n, |ui, i, rr| {
                    if s.sel == Some(i) {
                        fill_selected(ui, rr);
                    }
                    let name = dlg.menu_name(s.menus[i]);
                    let row = wpf::row(ui, rr, ("set_menu", i));
                    let grip = at(rr.min, [4.0, 2.0, 16.0, 16.0]);
                    let top = rr.top() - 20.0 * i as f32;
                    to = to.or(drag_handle(ui, grip, i, n, top));
                    let r = at(rr.min, [22.0, 2.0, 402.0, 15.0]);
                    let hit = wpf::cell(ui, r, 402.0, &name, ROW_INK);
                    if hit.clicked() || row.clicked() {
                        s.sel = Some(i);
                    }
                });
                if let Some((from, to)) = to {
                    let id = s.menus.remove(from);
                    s.menus.insert(to, id);
                    s.sel = Some(to);
                }
                let b = |x: f32, l: &str, on: bool| {
                    wpf::button(ui, at(o, [x, 290.0, 90.0, 22.0]), l, on, false)
                };
                if b(12.0, t("Add…"), true).clicked() {
                    s.pick = Some(None);
                }
                edit = b(110.0, t("Edit…"), custom(&s).is_some()).clicked();
                if b(208.0, t("Delete"), s.sel.is_some()).clicked()
                    && let Some(i) = s.sel.take()
                {
                    s.menus.remove(i);
                }
                wpf::para(
                    ui,
                    at(o, [12.0, 320.0, 436.0, 32.0]),
                    t(
                        "Standard FileMaker menus (shown in brackets \"[ ]\") can be included, but cannot be customized.",
                    ),
                );
                ok = ok_cancel(ui, o, 276.0, 366.0);
            },
        );
        if s.pick.is_some() {
            let rows = dlg.pick_rows(None);
            if let Some(id) = pick_menu_dialog(ctx, &rows, &mut s.pick, &mut dlg.create) {
                s.menus.push(id);
                s.sel = Some(s.menus.len() - 1);
            }
        }
        if edit && let Some(id) = custom(&s) {
            dlg.edit = self.begin_edit(id);
        }
        dlg.set_edit = Some(s.clone());
        match ok.or((shut && front).then_some(false)) {
            Some(true) => {
                let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
                let mut made = None;
                let r = self.write_draft(|b| match s.id {
                    Some(id) => {
                        made = Some(id);
                        mn::update_menu_set(b, id, &s.name, &s.comment, &s.menus, who, st)
                    }
                    None => {
                        made = Some(mn::create_menu_set(
                            b, &s.name, &s.comment, &s.menus, who, st,
                        )?);
                        Ok(())
                    }
                });
                match r {
                    Ok(()) => {
                        dlg.set_edit = None;
                        self.read_custom_menus(dlg);
                        dlg.set_selected = made;
                    }
                    Err(x) => dlg.error = Some(x),
                }
            }
            Some(false) => dlg.set_edit = None,
            None => {}
        }
    }
}

/// A dialog under another of these takes no click: on the desktop it is an
/// OS window of its own, which the other does not cover. Not dimmed.
fn behind(ui: &mut egui::Ui, on: bool) {
    if on {
        ui.disable();
        ui.set_opacity(1.0);
    }
}

/// Rows of 20 px in `r`, scrolled: `row` draws the `i`-th in its place.
pub(crate) fn scroll_rows(
    ui: &mut egui::Ui,
    salt: &str,
    r: egui::Rect,
    n: usize,
    mut row: impl FnMut(&mut egui::Ui, usize, egui::Rect),
) {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink(false)
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            for i in 0..n {
                let size = egui::vec2(r.width(), 20.0);
                let (rr, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                row(ui, i, rr);
            }
        });
}

/// The ⬍ handle of row `i` of `n` (20 px each from `top`): when it is
/// dropped on another row, `i` and that row's place.
pub(crate) fn drag_handle(
    ui: &egui::Ui,
    r: egui::Rect,
    i: usize,
    n: usize,
    top: f32,
) -> Option<(usize, usize)> {
    wpf::handle(ui, r, INK);
    let id = ui.scope_id().with(("cm_drag", i));
    if !ui.interact(r, id, egui::Sense::drag()).drag_stopped() {
        return None;
    }
    let y = ui.ctx().pointer_interact_pos()?.y;
    let to = (((y - top) / 20.0).floor().max(0.0) as usize).min(n - 1);
    (to != i).then_some((i, to))
}

/// Ctrl+↑ / Ctrl+↓ on row `sel` of `n`: its place and the new one.
pub(crate) fn moved_by_key(
    ui: &egui::Ui,
    front: bool,
    sel: Option<usize>,
    n: usize,
) -> Option<(usize, usize)> {
    let i = sel.filter(|_| front)?;
    let key = |k| ui.input_mut(|x| x.consume_key(egui::Modifiers::COMMAND, k));
    if key(egui::Key::ArrowUp) {
        i.checked_sub(1).map(|to| (i, to))
    } else if key(egui::Key::ArrowDown) {
        Some((i, i + 1)).filter(|m| m.1 < n)
    } else {
        None
    }
}

/// A check box over `r`, widened to its caption when that is longer
/// (the English interface; the sheets' widths are French).
fn check_fit(ui: &egui::Ui, r: egui::Rect, label: &str, on: &mut bool, enabled: bool) {
    let w = r.width().max(19.0 + wpf::width(ui, label));
    wpf::check_in(ui, r.with_max_x(r.min.x + w), label, true, on, enabled);
}

/// The item part of *Modifier le menu personnalisé* (§2.1) for the
/// selected row; `action`: its [`action_text`].
fn item_panel(ui: &mut egui::Ui, o: egui::Pos2, e: &mut Edit, action: &str) {
    let kind_label = t("Menu Item Type:");
    crate::chrome::region(ui, at(o, [299.0, 256.0, 145.0, 22.0]), kind_label);
    let Some(r) = e.sel.and_then(|i| e.rows.get_mut(i)) else {
        wpf::text(ui, o, 299.0, 260.0, kind_label, wpf::INK_OFF);
        return;
    };
    let state = |r: &Row| {
        (
            r.kind,
            r.command,
            r.name.clone(),
            r.install.clone(),
            r.link.clone(),
            r.shortcut,
            r.action,
        )
    };
    let before = state(r);
    wpf::text(ui, o, 299.0, 260.0, kind_label, INK);
    let kinds = [
        (Kind::Command, t("Command"), r.kind == Kind::Command),
        (Kind::Submenu, t("Submenu"), r.kind == Kind::Submenu),
        (Kind::Separator, t("Separator"), r.kind == Kind::Separator),
    ];
    let cur = kinds.iter().find(|k| k.2).map_or("", |k| k.1);
    let kr = at(o, [451.0, 256.0, 150.0, 21.0]);
    let picked = wpf::combo(ui, kr, "cm_item_kind", cur, true, &kinds);
    match picked {
        Some(Kind::Command) if r.kind != Kind::Command => {
            r.kind = Kind::Command;
            r.link = None;
        }
        // v1.6 §2.10: *Sous-menu*, then *Définir…* (« Sélectionner un menu »).
        Some(Kind::Submenu) if r.kind != Kind::Submenu => {
            r.kind = Kind::Submenu;
            r.command = 0;
            r.name = None;
            e.pick = Some(None);
        }
        Some(Kind::Separator) => {
            r.kind = Kind::Separator;
            r.command = 0;
            r.name = None;
            r.link = None;
        }
        _ => {}
    }
    let sub = r.kind == Kind::Submenu;
    let cmd = r.kind == Kind::Command;
    let mut based = r.command != 0;
    let br = at(o, [299.0, 287.0, 228.0, 18.0]);
    check_fit(ui, br, t("Based on existing command"), &mut based, cmd);
    if !based {
        // Its default name and shortcut go too (§2.1: « <inconnu> »).
        r.command = 0;
    }
    // *Définir…*: the command (*Spécifier une commande FileMaker*), or the
    // sub-menu's menu (« Sélectionner un menu »).
    let on = (cmd && based) || sub;
    let define = wpf::button(
        ui,
        at(o, [662.0, 281.0, 75.0, 22.0]),
        t("Define…"),
        on,
        false,
    );
    if define.clicked() && sub {
        e.pick = Some(r.link.as_ref().map(|l| l.0).filter(|&id| id != 0));
    } else if (define.clicked() && cmd) || (based && r.command == 0) {
        e.specify = Some(None);
    }
    let def = r.default_name();
    if let Some((n, _)) = def.as_ref().filter(|_| r.command != 0) {
        let w = 657.0 - 531.0;
        wpf::text_in(ui, at(o, [531.0, 289.0, w, 15.0]), n, n, INK);
    }
    let hint = t("(Provides the default item name, shortcut, enabling and action.)");
    wpf::text_in(ui, at(o, [314.0, 307.0, 423.0, 15.0]), hint, hint, INK);
    let over_label = t("Override default behaviors:");
    wpf::text_in(
        ui,
        at(o, [299.0, 349.0, 360.0, 15.0]),
        over_label,
        over_label,
        INK,
    );
    let mut over = r.name.is_some();
    let nr = at(o, [299.0, 372.0, 121.0, 15.0]);
    check_fit(ui, nr, t("Item Name:"), &mut over, cmd);
    match (over, r.name.is_some()) {
        // M08: a command's default name, `"Copi&er"`.
        (true, false) => {
            let n = mn::command_info(r.command).map_or(String::new(), |(n, _)| i18n::shown(n));
            r.name = Some(format!("\"{n}\""));
        }
        (false, true) => r.name = None,
        _ => {}
    }
    let mut name = r.name.clone().unwrap_or_else(|| {
        def.as_ref()
            .map_or(String::new(), |d| format!("\"{}\"", d.0))
    });
    let name_r = at(o, [436.0, 369.0, 221.0, 22.0]);
    wpf::text_box(ui, name_r, &mut name, "cm_item_name", over);
    if over {
        r.name = Some(name);
    }
    let nr = at(o, [662.0, 369.0, 75.0, 22.0]);
    let mut define = wpf::button(ui, nr, t("Define…"), over, false)
        .clicked()
        .then_some(CalcBox::ItemName);
    // v1.6 §2.10: *Raccourci clavier* with « Définir un Raccourci ».
    let mut keys_on = r.shortcut.is_some();
    let kr = at(o, [299.0, 401.0, 115.0, 15.0]);
    check_fit(ui, kr, t("Keyboard Shortcut:"), &mut keys_on, cmd);
    if !keys_on {
        r.shortcut = None;
    }
    let ink = if keys_on { INK } else { rgb(0x6D6D6D) };
    let keys_text = match r.keys() {
        k if k.is_empty() => t("<None>").to_string(),
        k => k,
    };
    wpf::text_in(
        ui,
        at(o, [430.0, 401.0, 223.0, 15.0]),
        &keys_text,
        &keys_text,
        ink,
    );
    let keys = wpf::button(
        ui,
        at(o, [662.0, 398.0, 75.0, 22.0]),
        t("Define…"),
        cmd && keys_on,
        false,
    );
    if keys.clicked() || (keys_on && r.shortcut.is_none()) {
        e.keys = Some(r.shortcut);
    }
    // *Action* with « Définir une action de script ».
    let mut act_on = r.action;
    let ar = at(o, [299.0, 431.0, 58.0, 15.0]);
    check_fit(ui, ar, t("Action:"), &mut act_on, cmd);
    if act_on != r.action {
        r.action = act_on;
        if act_on {
            e.step = Some(StepDlg::new(r.step.clone()));
        }
    }
    let act = wpf::button(
        ui,
        at(o, [662.0, 427.0, 75.0, 22.0]),
        t("Define…"),
        cmd && r.action,
        false,
    );
    if act.clicked() {
        e.step = Some(StepDlg::new(r.step.clone()));
    }
    let ink = if r.action { INK } else { rgb(0x6D6D6D) };
    let ar = at(o, [373.0, 431.0, 280.0, 40.0]);
    crate::chrome::region(ui, ar, action);
    let mut cut = ui.new_child(egui::UiBuilder::new().max_rect(ar));
    cut.set_clip_rect(ar.intersect(ui.clip_rect()));
    wpf::ink(&cut, o, 373.0, 431.0, action, ink);
    let install = t("Install when (b):");
    wpf::ink(ui, o, 299.0, 480.0, install, INK);
    let ir = at(o, [386.0, 476.0, 271.0, 22.0]);
    wpf::text_box(ui, ir, &mut r.install, install, true);
    let ir = at(o, [662.0, 476.0, 75.0, 22.0]);
    if wpf::button(ui, ir, t("Define…"), true, false).clicked() {
        define = Some(CalcBox::ItemInstall);
    }
    if before != state(r) {
        r.changed = true;
    }
    if let Some(which) = define {
        e.define(which);
    }
}

/// The shortcut pressed: Ctrl, as « Définir un Raccourci » asks, and a
/// letter or a digit.
fn pressed_keys(ui: &egui::Ui) -> Option<(u8, u8)> {
    ui.input(|i| {
        i.events.iter().find_map(|ev| match ev {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if modifiers.command => {
                let c = key
                    .name()
                    .chars()
                    .next()
                    .filter(|_| key.name().len() == 1)?;
                let mut m = 0;
                for (on, bit) in [
                    (modifiers.command, mn::modifier::CTRL),
                    (modifiers.alt, mn::modifier::ALT),
                    (modifiers.shift, mn::modifier::SHIFT),
                ] {
                    if on {
                        m |= bit;
                    }
                }
                c.is_ascii_alphanumeric()
                    .then(|| (c.to_ascii_uppercase() as u8, m))
            }
            _ => None,
        })
    })
}

/// « Définir un Raccourci » (§2.10): the keys are pressed, then OK (with
/// none, after *Effacer*, the item keeps no shortcut of its own).
fn shortcut_dialog(ctx: &egui::Context, e: &mut Edit) {
    let Some(mut keys) = e.keys else { return };
    let item = e
        .sel
        .and_then(|i| e.rows.get(i))
        .map(Row::label)
        .unwrap_or_default();
    let mut ok = None;
    let shut = wpf::dialog(
        ctx,
        "cm_define_shortcut",
        t("Specify Shortcut"),
        [390.0, 133.0],
        |ui| {
            // (Asked here: on the desktop the dialog is its own window.)
            keys = pressed_keys(ui).or(keys);
            // VIS-88: capture pixels.
            let o = wpf::origin(ui);
            let intro = t(
                "Press Ctrl and another key to set the shortcut for this menu item. You can also include Shift and Alt.",
            );
            let shown = t(
                "Press Ctrl and another key to set the shortcut for this menu item.
You can also include Shift and Alt.",
            );
            wpf::para_lines(ui, at(o, [11.0, 42.0, 357.0, 30.0]), intro, shown);
            let keys_text = keys
                .and_then(|(k, m)| mn::shortcut_text(k, m))
                .unwrap_or_default();
            for (y, w, label, value) in [
                (79.0, 105.0, t("Menu Item:"), item.as_str()),
                (99.0, 89.0, t("Shortcut:"), keys_text.as_str()),
            ] {
                crate::chrome::region(ui, at(o, [29.0, y, w, 22.0]), label);
                wpf::text(ui, o, 29.0, y + 4.0, label, INK);
                let r = at(o, [138.0, y, 234.0, 22.0]);
                if y < 90.0 {
                    crate::chrome::region(ui, r, value);
                    wpf::text(ui, o, 138.0, y + 4.0, value, INK);
                } else {
                    crate::chrome::region(ui, r, "texte");
                    wpf::ink(ui, o, 138.0, y + 4.0, value, INK);
                }
            }
            if wpf::button(
                ui,
                at(o, [11.0, 130.0, 75.0, 22.0]),
                t("Clear"),
                true,
                false,
            )
            .clicked()
            {
                keys = None;
            }
            ok = pick_cancel(ui, o, [224.0, 130.0], "OK", true, false);
        },
    );
    e.keys = Some(keys);
    match ok.or(shut.then_some(false)) {
        Some(true) => {
            e.keys = None;
            if let Some(r) = e.sel.and_then(|i| e.rows.get_mut(i)) {
                r.shortcut = keys;
                r.changed = true;
            }
        }
        Some(false) => e.keys = None,
        None => {}
    }
}

/// « Définir une action de script » (v1.8 §2.13): the Script Workspace's
/// editor with one step: its text and options, and the *Actions* list
/// with its search box, where a double click (or Enter) replaces the step.
/// OK waits while the step names an object a menu item cannot keep.
fn action_dialog(
    ctx: &egui::Context,
    doc: &crate::Doc,
    scripts: &[fmp12::scripts::Script],
    e: &mut Edit,
) {
    let Some(mut d) = e.step.take() else { return };
    let list: Vec<(u32, String)> = scripts
        .iter()
        .filter(|s| !s.is_folder() && !s.is_separator())
        .map(|s| (s.id, s.name.clone()))
        .collect();
    let mut ok = None;
    let shut = wpf::dialog(
        ctx,
        "cm_define_action",
        t("Specify Script Step Action"),
        [760.0, 480.0],
        |ui| {
            // Client coordinates (the title bar is above them).
            let o = ui.max_rect().min;
            let shown = d.st.as_ref().map_or(t(UNKNOWN_STEP).to_string(), |st| {
                step_text(st, doc, scripts)
            });
            wpf::list_box(ui, at(o, [12.0, 12.0, 440.0, 416.0]), rgb(0xB7D9ED));
            wpf::para(ui, at(o, [20.0, 20.0, 424.0, 46.0]), &shown);
            let fits =
                d.st.as_ref()
                    .is_some_and(|s| fmp12::scripts_save::menu_action_items(s).is_some());
            if d.st.is_some() && !fits {
                let no = t(
                    "BaseCraft cannot keep a step that names a field, a layout or another object in a menu item yet.",
                );
                wpf::para(ui, at(o, [20.0, 384.0, 424.0, 36.0]), no);
            }
            let r = at(o, [20.0, 74.0, 424.0, 300.0]);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            child.set_clip_rect(r.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical()
                .id_salt("cm_step_options")
                .auto_shrink(false)
                .show(&mut child, |ui| {
                    if let Some(st) = d.st.as_mut() {
                        d.ed.ui(ui, st, doc, &list);
                    }
                });
            let search = t("Search steps");
            let r = at(o, [464.0, 12.0, 284.0, 22.0]);
            wpf::text_box(ui, r, &mut d.search, search, true);
            let frame = at(o, [464.0, 40.0, 284.0, 388.0]);
            wpf::list_box(ui, frame, rgb(0xB7D9ED));
            let r = frame.shrink(2.0);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            child.set_clip_rect(r.intersect(ui.clip_rect()));
            let find = d.search.trim().to_lowercase();
            egui::ScrollArea::vertical()
                .id_salt("cm_steps")
                .auto_shrink(false)
                .show(&mut child, |ui| {
                    for id in crate::workspace::palette_steps() {
                        let Some(name) = crate::workspace::step_label(id)
                            .filter(|n| n.to_lowercase().contains(&find))
                        else {
                            continue;
                        };
                        let text = egui::RichText::new(name).color(ROW_INK);
                        let r = ui.selectable_label(d.pick == Some(id), text);
                        if r.clicked() {
                            d.pick = Some(id);
                        }
                        let key = r.clicked() && !ui.input(|i| i.pointer.any_click());
                        if r.double_clicked() || key {
                            d.st = Some(crate::workspace::fresh_step(id));
                            d.ed.reset();
                        }
                    }
                });
            ok = pick_cancel(ui, o, [592.0, 444.0], "OK", fits, true);
            // The step's own dialogs, over this one.
            if let Some(st) = d.st.as_mut() {
                d.ed.calc_dialog(ui.ctx(), doc, st);
            }
        },
    );
    let shut = shut && !d.ed.dialog_open();
    match (
        ok.or(shut.then_some(false)),
        e.sel.and_then(|i| e.rows.get_mut(i)),
    ) {
        (Some(true), Some(r)) => {
            r.action = true;
            r.step_set |= r.step != d.st;
            r.step = d.st;
            r.changed = true;
        }
        (Some(_), _) => {}
        (None, _) => e.step = Some(d),
    }
}

/// The step as the Script Workspace writes it.
fn step_text(st: &Step, doc: &crate::Doc, scripts: &[fmp12::scripts::Script]) -> String {
    let names = script::text::Names {
        db: &doc.db,
        scripts,
    };
    script::text::step_text_with(st, &names, i18n::french(), &|c| {
        crate::fr_names::display(&c)
    })
}

/// The item editor's text beside *Action* (v1.8 §2.13).
fn action_text(r: &Row, doc: &crate::Doc, scripts: &[fmp12::scripts::Script]) -> String {
    use fmp12::scripts::StepParams::PerformScript;
    if r.kind != Kind::Command || !(r.action || r.command == 0) {
        return String::new();
    }
    match &r.step {
        None => t(UNKNOWN_STEP).to_string(),
        Some(st) => match st.params {
            PerformScript {
                script: None,
                parameter: None,
            } if st.enabled => t(DEFAULT_ACTION).to_string(),
            _ => step_text(st, doc, scripts),
        },
    }
}

/// Where a standard command normally appears (§2.8).
fn appears_on(command: u32) -> &'static str {
    use mn::cmd::*;
    if let Some(b) = mn::STANDARD_BASES
        .iter()
        .find(|b| b.items.iter().any(|i| i.3 == command))
    {
        return b.name;
    }
    match command {
        FIND_REPLACE | FIND_AGAIN | REPLACE_FIND_AGAIN | FIND_SELECTED => "Rechercher et remplacer",
        CHECK_SELECTION | CHECK_RECORD | CHECK_ALL | CORRECT_WORD | DICTIONARIES
        | USER_DICTIONARY => "Orthographe",
        _ => "Edition",
    }
}

/// A list of two columns (VIS-89, VIS-90): its frame named `name` at
/// `list` (capture pixels from `o`), the header, then 19 px rows at a
/// 20 px pitch named « <first> <second> », scrolled. Sets `pick`.
fn column_list<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    o: egui::Pos2,
    list: [f32; 4],
    name: &str,
    (titles, split): ([&str; 2], f32),
    rows: &[(T, String, String)],
    pick: &mut Option<T>,
) {
    let [x, y, w, h] = list;
    let frame = at(o, list);
    wpf::list_box(ui, frame, rgb(0xB7D9ED));
    crate::chrome::region(ui, frame, name);
    let columns = [
        (x + 4.0, split, titles[0]),
        (x + 4.0 + split, w - 25.0 - split, titles[1]),
    ];
    wpf::header(ui, o, [x + 4.0, y + 2.0, w - 25.0, 20.0], &columns);
    let inner = at(o, [x + 2.0, y + 22.0, w - 4.0, h - 24.0]);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt(("cm_column_list", name))
        .auto_shrink(false)
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            for (id, a, b) in rows {
                let size = egui::vec2(w - 21.0, 20.0);
                let (rr, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let rr = rr.with_max_y(rr.bottom() - 1.0);
                if *pick == Some(*id) {
                    fill_selected(ui, rr);
                }
                let o = rr.min;
                let mut hit = wpf::named_row(ui, rr, &format!("{a} {b}")).clicked();
                // The cells' text cut 5 px inside their zones (VIS-90).
                let (wa, wb) = (split - 17.0, w - 36.0 - split);
                hit |= wpf::cell_dots(ui, at(o, [10.0, 2.0, wa, 15.0]), wa, a, ROW_INK).clicked();
                let xb = split + 10.0;
                hit |= wpf::cell_dots(ui, at(o, [xb, 2.0, wb, 15.0]), wb, b, ROW_INK).clicked();
                if hit {
                    *pick = Some(*id);
                }
            }
        });
}

/// *Spécifier une commande FileMaker* (§2.1, VIS-89): every known
/// command by name with « Apparaît normalement sur »; *Sélectionner*
/// sets the selected row's command.
fn specify_dialog(ctx: &egui::Context, e: &mut Edit) {
    let Some(mut pick) = e.specify else { return };
    let mut rows: Vec<(u32, String, String)> = mn::STANDARD_COMMANDS
        .iter()
        .map(|&(id, name, _)| {
            let name = i18n::shown(&name.replace('&', ""));
            (id, name, i18n::shown(appears_on(id)))
        })
        .collect();
    rows.sort_by_key(|r| r.1.to_lowercase());
    let mut ok = None;
    let shut = wpf::dialog(
        ctx,
        "specify_fm_command",
        t("Specify FileMaker Command"),
        [504.0, 292.0],
        |ui| {
            let o = wpf::origin(ui);
            let intro = t(
                "Select a standard FileMaker command to provide default behavior for the menu item.",
            );
            let shown = t(
                "Select a standard FileMaker command to provide default behavior for the\nmenu item.",
            );
            wpf::para_lines(ui, at(o, [11.0, 36.0, 451.0, 30.0]), intro, shown);
            let titles = [t("Command"), t("Normally Appears On")];
            let name = t("Command list");
            column_list(
                ui,
                o,
                [13.0, 73.0, 480.0, 207.0],
                name,
                (titles, 200.0),
                &rows,
                &mut pick,
            );
            ok = pick_cancel(ui, o, [338.0, 294.0], t("Select"), pick.is_some(), false);
        },
    );
    e.specify = Some(pick);
    match ok.or(shut.then_some(false)) {
        Some(true) => {
            e.specify = None;
            if let (Some(c), Some(r)) = (pick, e.sel.and_then(|i| e.rows.get_mut(i))) {
                r.command = c;
                r.changed = true;
            }
        }
        Some(false) => e.specify = None,
        None => {}
    }
}

/// « Sélectionner un menu » (§2.9, VIS-90): one row per menu, its name
/// and title; returns the menu chosen on *Sélectionner*. Its + opens
/// « Créer un menu personnalisé » (🔸 what FileMaker's opens); − is greyed.
fn pick_menu_dialog(
    ctx: &egui::Context,
    rows: &[(u32, String, String)],
    state: &mut Option<Option<u32>>,
    create: &mut Option<Create>,
) -> Option<u32> {
    let mut pick = (*state)?;
    let mut ok = None;
    let shut = wpf::dialog(
        ctx,
        "select_a_menu",
        t("Select a Menu"),
        [442.0, 294.0],
        |ui| {
            let o = wpf::origin(ui);
            let label = t("Select a menu to use:");
            wpf::ink(ui, o, 11.0, 44.0, label, INK);
            let titles = [t("Menu Name"), t("Display Title")];
            column_list(
                ui,
                o,
                [11.0, 61.0, 421.0, 217.0],
                label,
                (titles, 140.0),
                rows,
                &mut pick,
            );
            for (x, name, sign) in [(11.0, t("New"), true), (34.0, t("Delete"), false)] {
                let r = at(o, [x, 279.0, 22.0, 22.0]);
                if wpf::bare_button(ui, r, name, sign).clicked() {
                    *create = Some(Create::new());
                }
                let (c, p) = (r.center(), ui.painter());
                let s = Stroke::new(1.0, rgb(if sign { 0x535353 } else { 0xC9C9C9 }));
                p.hline(
                    egui::Rangef::new(c.x - 5.0, c.x + 5.0),
                    c.y.floor() + 0.5,
                    s,
                );
                if sign {
                    let x = c.x.floor() + 0.5;
                    p.vline(x, egui::Rangef::new(c.y - 5.0, c.y + 5.0), s);
                }
            }
            ok = pick_cancel(ui, o, [277.0, 291.0], t("Select"), pick.is_some(), false);
        },
    );
    *state = Some(pick);
    match ok.or(shut.then_some(false)) {
        Some(true) => {
            *state = None;
            pick
        }
        Some(false) => {
            *state = None;
            None
        }
        None => None,
    }
}

/// OK (the default) and *Annuler* from `(x, y)`, 75 × 22 px, 81 px
/// apart: `Some(true)` for OK.
pub(crate) fn ok_cancel(ui: &egui::Ui, o: egui::Pos2, x: f32, y: f32) -> Option<bool> {
    pick_cancel(ui, o, [x, y], "OK", true, true)
}

/// `ok` (enabled if `on`, the default if `default`) and *Annuler*.
pub(crate) fn pick_cancel(
    ui: &egui::Ui,
    o: egui::Pos2,
    [x, y]: [f32; 2],
    ok: &str,
    on: bool,
    default: bool,
) -> Option<bool> {
    if wpf::button(ui, at(o, [x, y, 75.0, 22.0]), ok, on, default).clicked() {
        return Some(true);
    }
    let cancel = wpf::button(
        ui,
        at(o, [x + 81.0, y, 75.0, 22.0]),
        t("Cancel"),
        true,
        false,
    );
    cancel.clicked().then_some(false)
}

const STD: [mn::StandardBase; 2] = mn::STANDARD_BASES;

fn calc(source: Vec<u8>) -> fmstore::scripts::Calc {
    let exec = fmp12::calc::compiled(&source).unwrap_or_else(|_| source.clone());
    fmstore::scripts::Calc { source, exec }
}

pub(crate) fn fill_selected(ui: &egui::Ui, r: egui::Rect) {
    ui.painter().rect_filled(r, 0.0, rgb(0xDFF5FF));
    ui.painter()
        .rect_stroke(r, 0.0, Stroke::new(1.0, rgb(0x98DDFB)), Inside);
}

#[derive(Clone, Copy)]
enum Click {
    Ok,
    Cancel,
    Edit,
    /// *Menus par défaut du fichier* changed to this set.
    Default(u32),
    /// §2.9 *Dupliquer* / *Supprimer* on this set.
    Duplicate(u32),
    Delete(u32),
}

/// The two tabs, *Menus par défaut du fichier*, OK and *Annuler* (VIS-85,
/// VIS-86: capture pixels from [`wpf::origin`]).
fn main_page(ui: &mut egui::Ui, dlg: &mut Dialog) -> Option<Click> {
    let o = wpf::origin(ui);
    let labels = [t("Custom Menu Sets"), t("Custom Menus")];
    crate::chrome::region(ui, at(o, [11.0, 41.0, 600.0, 416.0]), "onglets");
    let page = at(o, [11.0, 62.0, 600.0, 395.0]);
    if let Some(i) = wpf::tabs(ui, o, 13.0, 41.0, &labels, dlg.tab, page) {
        dlg.tab = i;
    }
    let mut click = if dlg.tab == 0 {
        sets_tab(ui, o, dlg)
    } else {
        list(ui, o, dlg)
    };
    let names: Vec<(u32, &str, bool)> = dlg
        .sets
        .iter()
        .map(|s| (s.0, s.1.as_str(), s.0 == dlg.default_set))
        .collect();
    let current = names
        .iter()
        .find(|n| n.2)
        .map_or(String::new(), |n| n.1.to_string());
    let label = t("Default menu set for this file:");
    wpf::ink(ui, o, 11.0, 483.0, label, INK);
    let r = at(o, [171.0, 479.0, 195.0, 22.0]);
    crate::chrome::region(ui, r, label);
    if let Some(set) = wpf::combo(ui, r, "cm_default_set", &current, true, &names)
        && set != dlg.default_set
    {
        click = Some(Click::Default(set));
    }
    // §2.9: greyed in every state tried (🔸 what it does).
    let b = |x: f32, w: f32, s: &str, on: bool, default: bool| {
        wpf::button(ui, at(o, [x, 479.0, w, 22.0]), s, on, default)
    };
    b(371.0, 80.0, t("Update"), false, false);
    if b(456.0, 75.0, "OK", true, false).clicked() {
        click = Some(Click::Ok);
    }
    if b(536.0, 75.0, t("Cancel"), true, false).clicked() {
        click = Some(Click::Cancel);
    }
    click
}

/// The count, *Afficher par* (one order: creation) and the list's frame
/// and header (VIS-85, VIS-86).
fn list_top(
    ui: &mut egui::Ui,
    o: egui::Pos2,
    name: &str,
    n: usize,
    by_x: f32,
    columns: &[(f32, f32, &str)],
) {
    let count = format!("{n} {}", t("item(s)"));
    crate::chrome::region(ui, at(o, [24.0, 110.0, 178.0, 23.0]), &count);
    wpf::text(ui, o, 24.0, 114.0, &count, INK);
    let view_by = t("View by:");
    wpf::ink_right(ui, o, by_x - 8.0, 114.0, view_by);
    let r = at(o, [by_x, 110.0, 597.0 - by_x, 21.0]);
    crate::chrome::region(ui, r, view_by);
    let order = t("creation order");
    wpf::combo(ui, r, "cm_view_by", order, true, &[((), order, true)]);
    let frame = at(o, [24.0, 136.0, 573.0, 275.0]);
    wpf::list_box(ui, frame, rgb(0x828790));
    crate::chrome::region(ui, frame, name);
    wpf::header(ui, o, [28.0, 138.0, 565.0, 20.0], columns);
}

/// The list's rows (VIS-85, VIS-86), scrolled.
const LIST_ROWS: [f32; 4] = [26.0, 158.0, 569.0, 251.0];

/// List row `rr`: its ⬍ handle, then its cells `(x, w, text)`; named
/// « Réorganiser <first cell> » as WPF names it. Clicked?
fn list_row(ui: &egui::Ui, rr: egui::Rect, on: bool, cells: &[(f32, f32, &str)]) -> bool {
    let (o, y) = (rr.min - egui::vec2(26.0, 0.0), 0.0);
    if on {
        fill_selected(ui, rr);
    }
    let name = format!("{} {}", t("Reorder"), cells[0].2);
    let mut hit = wpf::named_row(ui, rr, &name).clicked();
    wpf::handle(ui, at(o, [30.0, y + 2.0, 16.0, 16.0]), INK);
    for &(x, w, s) in cells {
        hit |= wpf::cell(ui, at(o, [x, y + 2.0, w, 15.0]), w, s, ROW_INK).clicked();
    }
    hit
}

/// A click on the header cell `r` that switches to the comments (§2.9).
fn toggled(ui: &egui::Ui, r: egui::Rect) -> bool {
    let id = ui.scope_id().with("cm_toggle");
    ui.interact(r, id, egui::Sense::click()).clicked()
}

/// The *Jeux de menus personnalisés* tab (§2.1, §2.9).
fn sets_tab(ui: &mut egui::Ui, o: egui::Pos2, dlg: &mut Dialog) -> Option<Click> {
    let intro = t(
        "Menu sets are collections of custom menus. A custom menu set can be used in place of FileMaker's standard menu set in your database solution.",
    );
    wpf::para_lines(ui, at(o, [24.0, 74.0, 545.0, 30.0]), intro, intro);
    let head = t("Menus/Comments (Click to toggle)");
    let columns = [(28.0, 180.0, t("Menu Set Name")), (208.0, 383.0, head)];
    list_top(ui, o, t("Menu sets"), dlg.sets.len(), 450.0, &columns);
    dlg.comments[0] ^= toggled(ui, at(o, [208.0, 138.0, 383.0, 20.0]));
    let mut hit = None;
    scroll_rows(
        ui,
        "cm_sets",
        at(o, LIST_ROWS),
        dlg.sets.len(),
        |ui, i, rr| {
            let (id, name, comment) = &dlg.sets[i];
            let second = dlg.set_column(*id, comment);
            let cells = [
                (48.0, 147.0, name.as_str()),
                (216.0, 369.0, second.as_str()),
            ];
            if list_row(ui, rr, dlg.set_selected == Some(*id), &cells) {
                hit = Some(*id);
            }
        },
    );
    dlg.set_selected = hit.or(dlg.set_selected);
    let b = |x: f32, s: &str, on: bool, default: bool| {
        wpf::button(ui, at(o, [x, 422.0, 72.0, 22.0]), s, on, default)
    };
    if b(24.0, t("Create…"), true, true).clicked() {
        dlg.error = None;
        dlg.set_edit = Some(SetEdit {
            id: None,
            name: "Nouveau jeu de menus".to_string(),
            comment: String::new(),
            menus: Vec::new(),
            sel: None,
            pick: None,
        });
    }
    // Greyed until a custom set is selected (🔸 with the standard set).
    let custom = dlg
        .set_selected
        .filter(|&s| s > mn::STANDARD_SET && dlg.sets.iter().any(|x| x.0 == s));
    if b(101.0, t("Edit…"), custom.is_some(), false).clicked()
        && let Some(id) = custom
        && let Some(d) = dlg.doc_set(id)
    {
        dlg.error = None;
        dlg.set_edit = Some(d);
    }
    let dup = b(177.0, t("Duplicate"), custom.is_some(), false).clicked();
    let del = b(254.0, t("Delete"), custom.is_some(), false).clicked();
    let click = match custom? {
        id if dup => Click::Duplicate(id),
        id if del => Click::Delete(id),
        _ => return None,
    };
    dlg.error = None;
    Some(click)
}

/// The *Menus personnalisés* tab: the list, *Créer…*, *Modifier…*;
/// *Dupliquer* and *Supprimer* greyed (no rule for them in SCH-08).
fn list(ui: &mut egui::Ui, o: egui::Pos2, dlg: &mut Dialog) -> Option<Click> {
    let intro = t(
        "Custom menus are used in menu sets. Start with an empty menu or a copy of a standard FileMaker menu.",
    );
    let shown = t(
        "Custom menus are used in menu sets. Start with an empty menu or a copy
of a standard FileMaker menu.",
    );
    wpf::para_lines(ui, at(o, [24.0, 74.0, 567.0, 30.0]), intro, shown);
    let columns = [
        (28.0, 145.0, t("Menu Name")),
        (173.0, 145.0, t("Display Title")),
        (
            318.0,
            273.0,
            t("Used in Menu Sets/Comments (Click to toggle)"),
        ),
    ];
    list_top(ui, o, t("Custom Menus"), dlg.menus.len(), 453.0, &columns);
    dlg.comments[1] ^= toggled(ui, at(o, [318.0, 138.0, 273.0, 20.0]));
    let mut hit = None;
    scroll_rows(
        ui,
        "cm_menus",
        at(o, LIST_ROWS),
        dlg.menus.len(),
        |ui, i, rr| {
            let (id, name, title) = &dlg.menus[i];
            let sets: Vec<&str> = dlg
                .set_menus
                .iter()
                .filter(|s| s.1.contains(id))
                .filter_map(|s| dlg.sets.iter().find(|x| x.0 == s.0))
                .map(|s| s.1.as_str())
                .collect();
            let last = match dlg.menu_comments.get(i) {
                Some(c) if dlg.comments[1] => c.clone(),
                _ => sets.join(", "),
            };
            let cells = [
                (48.0, 119.0, name.as_str()),
                (175.0, 139.0, title.as_str()),
                (320.0, 267.0, last.as_str()),
            ];
            if list_row(ui, rr, dlg.selected == Some(*id), &cells) {
                hit = Some(*id);
            }
        },
    );
    dlg.selected = hit.or(dlg.selected);
    let b = |x: f32, s: &str, on: bool, default: bool| {
        wpf::button(ui, at(o, [x, 422.0, 72.0, 22.0]), s, on, default)
    };
    if b(24.0, t("Create…"), true, true).clicked() {
        dlg.error = None;
        dlg.create = Some(Create::new());
    }
    let sel = dlg
        .selected
        .is_some_and(|s| dlg.menus.iter().any(|m| m.0 == s));
    let edit = b(101.0, t("Edit…"), sel, false).clicked();
    b(178.0, t("Duplicate"), false, false);
    b(255.0, t("Delete"), false, false);
    edit.then_some(Click::Edit)
}

impl Dialog {
    /// The set editor on stored set `id`.
    fn doc_set(&self, id: u32) -> Option<SetEdit> {
        let (_, name, comment) = self.sets.iter().find(|s| s.0 == id)?;
        Some(SetEdit {
            id: Some(id),
            name: name.clone(),
            comment: comment.clone(),
            menus: self.set_menus.iter().find(|s| s.0 == id)?.1.clone(),
            sel: None,
            pick: None,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    fn dlg(h: &Harness<'_, App>) -> Dialog {
        h.ctx
            .data(|m| m.get_temp::<Dialog>(dialog_id(h.state().wins.file)))
            .unwrap()
    }

    fn put(h: &mut Harness<'_, App>, d: Dialog) {
        let id = dialog_id(h.state().wins.file);
        h.ctx.data_mut(|m| m.insert_temp(id, d));
        h.run_steps(2);
    }

    fn click_last(h: &mut Harness<'_, App>, label: &str) {
        h.get_all_by_label(label).last().unwrap().click();
        h.run_steps(2);
    }

    /// The item type drop-down set to `kind`.
    fn pick_kind(h: &mut Harness<'_, App>, kind: &str) {
        h.get_by_value(t("Command")).click();
        h.run_steps(2);
        h.get_all_by_label(kind).last().unwrap().click();
        h.run_steps(2);
    }

    /// (In French, as the spec's vectors, once the preferences are read.)
    fn opened() -> Harness<'static, App> {
        let mut app = App::default();
        app.open("cm".into(), fmp12::schema_edit::new_file("cm").unwrap());
        // Short frames: a double click is within 0.3 s.
        let mut h = crate::ui_tests::harness_dt(app, 0.02);
        h.run_steps(2);
        i18n::set_french(Some(true));
        let ctx = h.ctx.clone();
        h.state_mut().open_custom_menus(&ctx);
        h.run_steps(2);
        h
    }

    /// §2.9: nothing is kept before *OK*. *Annuler* after a menu made and
    /// the default set changed asks, then puts the file's menus back; the
    /// layouts saved in Layout mode stay.
    #[test]
    fn cancel_puts_the_menus_back() {
        let mut h = opened();
        let bytes = |h: &Harness<'_, App>| {
            let d = h.state().doc.as_ref().unwrap();
            d.file.bytes().to_vec()
        };
        let was = mn::read_state(&bytes(&h)).unwrap();
        let height = {
            let app = h.state_mut();
            let d = app.doc.as_mut().unwrap();
            let mut ds = crate::design::Designer::new(d, 0);
            ds.layout.parts[0].height += 20.0;
            ds.apply(d);
            ds.layout.parts[0].height
        };
        let who = fmp12::save::AUTHOR;
        let app = h.state_mut();
        app.create_custom_menu(None).unwrap();
        app.write_draft(|b| {
            let s = mn::create_menu_set(b, "S1", "", &[], who, Default::default())?;
            mn::write_default_set(b, s, Default::default())
        })
        .unwrap();
        assert_ne!(mn::read_state(h.state().draft()).unwrap(), was);
        // Not in the file yet, whatever saves it, nor in the menu bar.
        assert_eq!(mn::read_state(&bytes(&h)).unwrap(), was);
        assert_eq!(h.state().engine.as_ref().unwrap().default_menu_set, 1);
        assert!(!h.state().dirty);
        click_last(&mut h, "Annuler");
        assert!(
            h.ctx
                .data(|m| m.get_temp::<Dialog>(dialog_id(h.state().wins.file)))
                .is_some()
        );
        click_last(&mut h, "Supprimer");
        let open = h
            .ctx
            .data(|m| m.get_temp::<Dialog>(dialog_id(h.state().wins.file)))
            .is_some();
        let d = h.state().doc.as_ref().unwrap();
        let shown = d.db.layouts[0].parts[0].height;
        let now = mn::read_state(&bytes(&h)).unwrap();
        i18n::set_french(None);
        assert!(!open && now == was && !h.state().dirty);
        assert!(h.state().menu_state.draft.is_none());
        assert_eq!(shown, height);
    }

    /// v1.4 §2.5, CM10 through egui's input: *Créer…* starts from a
    /// standard menu by default; *Edition* gives « Edition Copie », its
    /// 16 items; *Ignorer le titre* offers `"&Edition"`; *Recherche* off
    /// and the title overridden give key `02` = `0000000300000029`.
    #[test]
    fn edition_copy_through_the_dialog() {
        let mut h = opened();
        h.get_by_label(t("Create…")).click();
        h.run_steps(2);
        let c = dlg(&h).create.unwrap();
        assert!(c.standard, "« Commencer avec un menu standard » by default");
        let mut d = dlg(&h);
        d.create.as_mut().unwrap().pick = mn::CREATE_LIST
            .iter()
            .position(|n| *n == "Edition")
            .unwrap();
        put(&mut h, d);
        click_last(&mut h, "OK");
        let e = dlg(&h).edit.expect("the editor opens on the new menu");
        assert_eq!(
            (
                e.name.as_str(),
                e.title.as_str(),
                e.override_title,
                e.labels().len()
            ),
            ("Edition Copie", "\"&Edition\"", false, 16)
        );
        assert_eq!(e.labels()[4], "Copier    Ctrl+C");
        h.get_by_label(t("Override:")).click();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::CheckBox, t("Find"))
            .click();
        h.run_steps(2);
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        let m = stored(&h, 25);
        let hex: String = m
            .options
            .unwrap()
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        assert_eq!(hex, "0000000300000029", "CM10 02");
        assert_eq!(m.name, "Edition Copie", "CM10 10");
        assert_eq!(
            m.title.as_ref().and_then(mn::constant_value).as_deref(),
            Some("&Edition"),
            "CM10 01"
        );
        // SCH-08 v1.5 §2.8: byte 3 `70`, `30` for the two sub-menus, `40`
        // for *Réglages…*; the items not edited are not rewritten.
        let b3: Vec<u8> = m.items.iter().map(|i| i.bytes[3]).collect();
        assert_eq!(b3.len(), 16);
        assert_eq!((b3[10], b3[11], b3[15]), (0x30, 0x30, 0x40));
        assert!(b3[..10].iter().all(|&b| b == 0x70), "{b3:?}");
        assert_eq!(
            dlg(&h).menus,
            [(25, "Edition Copie".into(), "\"&Edition\"".into())]
        );
        assert!(!h.state().dirty, "§2.9: on the dialog's OK");
        click_last(&mut h, "OK");
        assert!(h.state().dirty);
    }

    /// GAPS B8, §2.2 / §2.3 through the dialogs: an empty menu `MM`, its
    /// items `It1`, a separator and *Copier* made in the item editor
    /// (*Spécifier une commande FileMaker*), then set `MS1` = `MM` +
    /// `[Fenêtre]` made on the *Jeux de menus personnalisés* tab, and the
    /// file default set changed (§2.4).
    #[test]
    fn items_and_set_through_the_dialogs() {
        let mut h = opened();
        h.get_by_label(t("Create…")).click();
        h.run_steps(2);
        h.get_by_label(t("Start with an empty menu")).click();
        h.run_steps(2);
        click_last(&mut h, "OK");
        let mut d = dlg(&h);
        let e = d.edit.as_mut().expect("the editor opens on the new menu");
        assert_eq!((e.id, e.rows.len()), (25, 0));
        e.name = "MM".into();
        put(&mut h, d);
        // Three new items: « <inconnu> » each.
        for _ in 0..3 {
            click_last(&mut h, t("Create"));
        }
        assert_eq!(dlg(&h).edit.unwrap().labels(), ["<inconnu>"; 3]);
        // Item 1: its name overridden, `"It1"`.
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().sel = Some(0);
        put(&mut h, d);
        h.get_by_role_and_label(egui::accesskit::Role::CheckBox, t("Item Name:"))
            .click();
        h.run_steps(2);
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().rows[0].name = Some("\"It1\"".into());
        d.edit.as_mut().unwrap().sel = Some(1);
        put(&mut h, d);
        // Item 2: a separator.
        pick_kind(&mut h, t("Separator"));
        // Item 3: *Copier* from *Spécifier une commande FileMaker*.
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().sel = Some(2);
        put(&mut h, d);
        h.get_by_label(t("Based on existing command")).click();
        h.run_steps(2);
        // *Copier* picked (the list is sorted by name, scrolled).
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().specify = Some(Some(mn::cmd::COPY));
        put(&mut h, d);
        h.run_steps(2);
        click_last(&mut h, t("Select"));
        let e = dlg(&h).edit.unwrap();
        assert!(e.specify.is_none());
        assert_eq!(e.labels(), ["It1", "-", "Copier    Ctrl+C"]);
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        let bytes = h.state().draft().to_vec();
        let m = mn::read_menus(&bytes).unwrap().remove(&25).unwrap();
        let rows: Vec<(bool, u8, u32)> = m
            .items
            .iter()
            .map(|i| (i.separator(), i.bytes[3], i.command()))
            .collect();
        assert_eq!(
            rows,
            [(false, 0x41, 0), (true, 0x40, 0), (false, 0x40, mn::COPY)],
            "§2.3 bytes 0, 3, 4–7"
        );
        assert_eq!(
            m.items[0]
                .name
                .as_ref()
                .and_then(mn::constant_value)
                .as_deref(),
            Some("It1")
        );

        // The sets tab: *Créer…* opens « Nouveau jeu de menus ».
        h.get_by_role_and_label(egui::accesskit::Role::Tab, t("Custom Menu Sets"))
            .click();
        h.run_steps(2);
        assert_eq!(dlg(&h).tab, 0);
        h.get_by_label(t("Create…")).click();
        h.run_steps(2);
        let mut d = dlg(&h);
        let s = d.set_edit.as_mut().unwrap();
        assert_eq!(s.name, "Nouveau jeu de menus");
        s.name = "MS1".into();
        s.comment = "k1".into();
        put(&mut h, d);
        for id in [25, 3] {
            h.get_by_label(t("Add…")).click();
            h.run_steps(2);
            let mut d = dlg(&h);
            d.set_edit.as_mut().unwrap().pick = Some(Some(id));
            put(&mut h, d);
            click_last(&mut h, t("Select"));
        }
        assert_eq!(dlg(&h).set_edit.unwrap().menus, [25, 3]);
        click_last(&mut h, "OK");
        let d = dlg(&h);
        assert!(d.set_edit.is_none(), "{:?}", d.error);
        assert_eq!(d.set_selected, Some(2));
        let bytes = h.state().draft().to_vec();
        let set = mn::read_menu_sets(&bytes).unwrap().remove(&2).unwrap();
        assert_eq!(
            (
                set.name.as_str(),
                set.comment.as_str(),
                set.menus.as_slice()
            ),
            ("MS1", "k1", &[25, 3][..]),
            "M05"
        );
        // §2.4: the bottom pop-up writes key 40/01/18.
        assert_eq!(dlg(&h).default_set, 1);
        h.state_mut()
            .write_draft(|b| mn::write_default_set(b, 2, Default::default()))
            .unwrap();
        let bytes = h.state().draft().to_vec();
        assert_eq!(mn::read_default_set(&bytes).unwrap(), 2);
        // *Modifier…* reopens the set with its menus.
        h.get_by_label(t("Edit…")).click();
        h.run_steps(2);
        let s = dlg(&h).set_edit.expect("the set editor");
        assert_eq!((s.id, s.menus), (Some(2), vec![25, 3]));
    }

    /// SCH-08 v1.6 §2.9 (CM20–CM22) through the dialog: the second column
    /// lists `[Fenêtre]`, its header switches to `k1`; *Dupliquer* adds
    /// `S1 Copie` (« 3 élément(s) »); deleting the file's default set puts
    /// it back to the standard set at once; *Mettre à jour* greyed.
    #[test]
    fn sets_tab_v16() {
        let mut h = opened();
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        h.state_mut()
            .write_draft(|b| mn::create_menu_set(b, "S1", "k1", &[3], who, st).map(|_| ()))
            .unwrap();
        let mut d = dlg(&h);
        h.state().read_custom_menus(&mut d);
        d.tab = 0;
        d.set_selected = Some(2);
        put(&mut h, d);
        assert_eq!(dlg(&h).set_column(2, "k1"), "[Fenêtre]", "CM20");
        assert_eq!(dlg(&h).set_column(1, ""), "", "the standard set");
        h.get_by_label(t("Menus/Comments (Click to toggle)"))
            .click();
        h.run_steps(2);
        assert_eq!(dlg(&h).set_column(2, "k1"), "k1", "CM20 toggled");
        assert!(
            h.get_by_label(t("Update")).accesskit_node().is_disabled(),
            "CM24"
        );
        h.get_by_label(t("Duplicate")).click();
        h.run_steps(2);
        let d = dlg(&h);
        assert_eq!(d.error, None);
        assert_eq!(
            (d.sets.len(), d.sets[2].1.as_str(), d.set_selected),
            (3, "S1 Copie", Some(3)),
            "CM21"
        );
        assert!(h.get_all_by_label(&format!("3 {}", t("item(s)"))).count() > 0);
        // CM22: the copy is the file default; deleted at once.
        h.state_mut()
            .write_draft(|b| mn::write_default_set(b, 3, Default::default()))
            .unwrap();
        h.get_by_label(t("Delete")).click();
        h.run_steps(2);
        let d = dlg(&h);
        assert_eq!((d.sets.len(), d.set_selected), (2, None));
        let bytes = h.state().draft().to_vec();
        assert_eq!(mn::read_default_set(&bytes).unwrap(), 1, "CM22 0101");
        // §2.9: the default set chosen is the window's on *OK*.
        let now = |h: &Harness<'_, App>| h.state().engine.as_ref().unwrap().default_menu_set;
        let combo = t("[Standard FileMaker Menus]");
        h.get_all_by_value(combo).last().unwrap().click();
        h.run_steps(2);
        click_last(&mut h, "S1");
        assert_eq!((dlg(&h).default_set, now(&h)), (2, 1));
        click_last(&mut h, "OK");
        assert_eq!(now(&h), 2);
        assert!(h.state().dirty);
    }

    /// §2.9: *OK* puts the menus into the file as it is then: what else
    /// changed in it meanwhile (a timer's script) stays. *OK* on nothing
    /// changed writes nothing.
    #[test]
    fn ok_keeps_the_rest_of_the_file() {
        let mut h = opened();
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        h.state_mut().create_custom_menu(None).unwrap();
        let d = h.state_mut().doc.as_mut().unwrap();
        let mut b = d.file.bytes().to_vec();
        let def = fmstore::scripts::ScriptDef {
            name: "Meanwhile".into(),
            ..Default::default()
        };
        fmstore::scripts::create_script(&mut b, &def, None, who, st).unwrap();
        d.db.reload_schema(&mut d.file, b).unwrap();
        click_last(&mut h, "OK");
        assert!(h.state().dirty && h.state().menu_state.draft.is_none());
        let d = h.state().doc.as_ref().unwrap();
        assert!(mn::read_menus(d.file.bytes()).unwrap().contains_key(&25));
        let scripts = fmp12::scripts::scripts(&d.file).unwrap();
        assert!(scripts.iter().any(|s| s.name == "Meanwhile"));

        let was = d.file.bytes().to_vec();
        h.state_mut().dirty = false;
        let ctx = h.ctx.clone();
        h.state_mut().open_custom_menus(&ctx);
        h.run_steps(2);
        click_last(&mut h, "OK");
        assert!(!h.state().dirty);
        assert!(h.state().doc.as_ref().unwrap().file.bytes() == was);
    }

    /// The dialogs behind take no click (on the desktop each is an OS
    /// window), and a refusal says so in words. An item whose step a menu
    /// item cannot keep is not duplicated: *OK* would be refused.
    #[test]
    fn one_dialog_at_a_time_and_clear_refusals() {
        let mut h = opened();
        let create =
            |h: &Harness<'_, App>| h.get_by_label(t("Create…")).accesskit_node().is_disabled();
        assert!(!create(&h));
        assert_eq!(h.state_mut().create_custom_menu(None), Ok(25));
        edit_25(&mut h);
        assert!(create(&h), "under the editor");
        let mut d = dlg(&h);
        d.edit = None;
        d.error = Some("malformed item number".into());
        put(&mut h, d);
        assert!(create(&h), "under the message");
        let said = t("This change could not be made. Nothing was written.");
        h.get_by_label(&format!("{said} (item number)"));

        let step = |id| Some(fmp12::scripts::targeted_step(id, 2));
        let row = |step| Row {
            action: true,
            step,
            ..Row::new()
        };
        assert!(
            row(step(fmp12::scripts::id::PERFORM_SCRIPT))
                .copy()
                .is_some()
        );
        assert!(row(step(fmp12::scripts::id::GO_TO_LAYOUT)).copy().is_none());
    }

    /// With two files open the dialog changes its own file only.
    #[test]
    fn the_dialog_is_one_files() {
        let create = |h: &mut Harness<'_, App>| {
            h.run_steps(2);
            h.get_by_label(t("Create…")).click();
            h.run_steps(2);
            h.get_by_label(t("Start with an empty menu")).click();
            h.run_steps(2);
            click_last(h, "OK");
            let s = h.state();
            [s, &s.others[0]].map(|a| a.menu_state.draft.is_some())
        };
        let other = || {
            let mut a = App::default();
            a.open("b".into(), fmp12::schema_edit::new_file("b").unwrap());
            a
        };
        let mut h = opened();
        h.state_mut().others.push(other());
        assert_eq!(create(&mut h), [true, false]);

        let mut app = other();
        app.others.push(other());
        let mut h = crate::ui_tests::harness_for(app);
        let ctx = h.ctx.clone();
        h.state_mut().others[0].open_custom_menus(&ctx);
        assert_eq!(create(&mut h), [false, true]);
    }

    fn stored(h: &Harness<'_, App>, id: u32) -> mn::Menu {
        let b = h.state().draft();
        mn::read_menus(b).unwrap().remove(&id).unwrap()
    }

    /// VIS-86, SCH-08 §2.9: no set and no menu selected on opening.
    #[test]
    fn nothing_selected_on_opening() {
        let mut h = opened();
        assert_eq!(h.state_mut().create_custom_menu(None), Ok(25));
        h.state_mut().keep_menus().unwrap();
        let ctx = h.ctx.clone();
        h.state_mut().open_custom_menus(&ctx);
        h.run_steps(2);
        let d = dlg(&h);
        assert_eq!((d.menus.len(), d.selected, d.set_selected), (1, None, None));
        let edit = h.get_by_label(t("Edit…"));
        assert!(edit.accesskit_node().is_disabled());
    }

    /// §2.1, §2.5: « En fonction de la commande existante » unticked on
    /// the copied *Annuler*: no name, no shortcut, in the list, the file
    /// and the menu bar. The copied sub-menus open the application's own.
    #[test]
    fn a_copied_item_loses_its_command() {
        let mut h = opened();
        assert_eq!(h.state_mut().create_custom_menu(Some(3)), Ok(25));
        edit_25(&mut h);
        assert_eq!(dlg(&h).edit.unwrap().labels()[0], "Annuler    Ctrl+Z");
        h.get_by_label(t("Based on existing command")).click();
        h.run_steps(2);
        assert_eq!(dlg(&h).edit.unwrap().labels()[0], "<inconnu>");
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        let i = &stored(&h, 25).items[0];
        assert_eq!((i.command(), i.bytes[3]), (0, 0x40));
        let mut e = h.state().begin_edit(25).unwrap();
        assert_eq!(e.labels()[0], "<inconnu>");
        // Nor does its name give it one.
        let r = &mut e.rows[6];
        assert_eq!(r.label(), "Effacer    Suppr");
        (r.command, r.name, r.changed) = (0, Some("\"Effacer\"".into()), true);
        h.state_mut().apply_menu_edit(&e).unwrap();
        let mut h = reopened(&h);
        let ctx = h.ctx.clone();
        let bar = h.state_mut().menu_bar_model(&ctx);
        use crate::menus::Node;
        assert!(matches!(&bar[0].items[0],
            Node::Item(i) if i.keys.is_empty() && i.label == i18n::shown("<inconnu>")));
        assert!(matches!(&bar[0].items[6],
            Node::Item(i) if i.label == "Effacer" && matches!(i.act, crate::menus::Act::None)));
        assert!(
            matches!(&bar[0].items[10], Node::Sub { items, .. } if !items.is_empty()),
            "Find/Replace"
        );
    }

    /// §2.10: a sub-menu whose menu was not chosen stays a sub-menu.
    #[test]
    fn a_submenu_without_a_menu_stays_one() {
        let mut h = editor_with(vec![named("A")]);
        pick_kind(&mut h, t("Submenu"));
        assert_eq!(dlg(&h).edit.unwrap().pick, Some(None));
        click_last(&mut h, t("Cancel"));
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        let b = stored(&h, 25).items[0].bytes;
        assert_eq!((b[0], b[3], &b[23..26]), (0x40, 0x40, &[2, 1, 0][..]));
        let e = h.state().begin_edit(25).unwrap();
        assert_eq!(e.rows[0].kind, Kind::Submenu);
        assert!(e.labels()[0].starts_with("<inconnu>"));
    }

    /// VIS-87: *Dupliquer* copies the item, its action, shortcut and
    /// *Installer si* as stored, right after it.
    #[test]
    fn an_item_is_duplicated() {
        let mut h = editor_with(vec![
            Row {
                shortcut: Some((0x4B, 5)),
                install: "7 > 3".into(),
                step: Some(Step::new(fmp12::scripts::id::NEW_RECORD)),
                action: true,
                step_set: true,
                ..named("A")
            },
            named("B"),
        ]);
        click_last(&mut h, t("Duplicate"));
        let e = dlg(&h).edit.unwrap();
        assert_eq!((e.labels().len(), e.sel), (3, Some(1)));
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        let it = stored(&h, 25).items;
        let set = |i: &mn::Item| (i.name.clone(), i.install.clone(), i.bytes[..20].to_vec());
        assert_eq!(set(&it[0]), set(&it[1]));
        assert_ne!(it[0].sub_node(), it[1].sub_node());
        assert_ne!(it[1].name, it[2].name);
        assert_eq!(it.len(), 3);
    }

    /// VIS-90: + in « Sélectionner un menu » creates a menu and picks it;
    /// the menu being edited stays open.
    #[test]
    fn a_menu_is_created_from_the_chooser() {
        let mut h = editor_with(vec![named("A")]);
        pick_kind(&mut h, t("Submenu"));
        h.get_by_label(t("New")).click();
        h.run_steps(2);
        h.get_by_label(t("Start with an empty menu")).click();
        h.run_steps(2);
        click_last(&mut h, "OK");
        let d = dlg(&h);
        assert!(d.create.is_none(), "{:?}", d.error);
        let e = d.edit.unwrap();
        assert_eq!((e.id, e.pick), (25, Some(Some(26))));
        click_last(&mut h, t("Select"));
        click_last(&mut h, "OK");
        assert_eq!(stored(&h, 25).items[0].submenu(), Some(26));
    }

    /// An OK refused says why over the editor, which stays open.
    #[test]
    fn a_refused_ok_says_why() {
        let mut h = editor_with(vec![named("A")]);
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().install = "1 +".into();
        put(&mut h, d);
        click_last(&mut h, "OK");
        let why = dlg(&h).error.expect("an error");
        assert!(h.query_by_label(&i18n::shown(&why)).is_some(), "{why}");
        h.run_steps(1);
        click_last(&mut h, "OK");
        let d = dlg(&h);
        assert!(d.error.is_none() && d.edit.is_some());
    }

    /// VIS-88: the keys are read in the dialog's own OS window; OK is
    /// enabled after *Effacer*, and the item then has no shortcut.
    #[test]
    fn the_shortcut_dialog_as_a_window_and_cleared() {
        let mut h = editor_with(vec![Row {
            shortcut: Some((0x4B, 5)),
            ..named("A")
        }]);
        let mut e = h.state().begin_edit(25).unwrap();
        (e.sel, e.keys) = (Some(0), Some(None));
        // A desktop: the key goes to the dialog's window only.
        egui::Context::set_immediate_viewport_renderer(|ctx, mut v| {
            let key = egui::Event::Key {
                key: egui::Key::J,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            };
            let input = egui::RawInput {
                viewport_id: v.ids.this,
                viewports: std::iter::once((v.ids.this, Default::default())).collect(),
                events: vec![key],
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| (v.viewport_ui_cb)(ui));
            out.textures_delta.clear();
        });
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut out = ctx.run_ui(Default::default(), |ui| shortcut_dialog(ui.ctx(), &mut e));
        out.textures_delta.clear();
        assert_eq!(e.keys, Some(Some((0x4A, 5))));

        let define = h.get_all_by_label(t("Define…")).nth(2).unwrap();
        define.click();
        h.run_steps(2);
        assert_eq!(dlg(&h).edit.unwrap().keys, Some(Some((0x4B, 5))));
        click_last(&mut h, t("Clear"));
        click_last(&mut h, "OK");
        let e = dlg(&h).edit.unwrap();
        assert_eq!((e.keys, e.rows[0].shortcut), (None, None));
        click_last(&mut h, "OK");
        assert_eq!(stored(&h, 25).items[0].shortcut(), None);
    }

    /// Items moved by the ⬍ handle and Ctrl+↓, then a set's menus, saved
    /// and read back: each item keeps its own name and *Installer si*.
    #[test]
    fn items_and_menus_moved() {
        let mut h = opened();
        assert_eq!(h.state_mut().create_custom_menu(None), Ok(25));
        let mut e = h.state().begin_edit(25).unwrap();
        for (n, i) in [("A", "1"), ("B", "2"), ("C", "3")] {
            e.rows.push(Row {
                name: Some(format!("\"{n}\"")),
                install: i.into(),
                ..Row::new()
            });
        }
        h.state_mut().apply_menu_edit(&e).unwrap();
        let mut d = dlg(&h);
        h.state().read_custom_menus(&mut d);
        d.edit = h.state().begin_edit(25);
        put(&mut h, d);
        // C's handle dropped on A.
        let row = |h: &Harness<'_, App>, n: &str| {
            let label = format!("{} {n}", t("Reorder"));
            h.get_by_label(&label).rect().left_center() + egui::vec2(12.0, 0.0)
        };
        let (from, to) = (row(&h, "C"), row(&h, "A"));
        h.drag_at(from);
        h.run_steps(2);
        h.hover_at(to);
        h.run_steps(2);
        h.drop_at(to);
        h.run_steps(2);
        let e = dlg(&h).edit.unwrap();
        assert_eq!(
            (e.labels(), e.sel),
            (vec!["C".into(), "A".into(), "B".into()], Some(0))
        );
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowDown);
        h.run_steps(2);
        assert_eq!(dlg(&h).edit.unwrap().labels(), ["A", "C", "B"]);
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        let e = h.state().begin_edit(25).unwrap();
        let got: Vec<_> = e
            .rows
            .iter()
            .map(|r| (r.label(), r.install.clone()))
            .collect();
        let want =
            [("A", "1"), ("C", "3"), ("B", "2")].map(|(a, b)| (a.to_string(), b.to_string()));
        assert_eq!(got, want);

        // The set editor: *Modifier…* on a custom menu opens its editor;
        // the menus are moved too.
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        h.state_mut()
            .write_draft(|b| mn::create_menu_set(b, "S1", "", &[3, 25], who, st).map(|_| ()))
            .unwrap();
        let mut d = dlg(&h);
        h.state().read_custom_menus(&mut d);
        d.tab = 0;
        d.set_edit = d.doc_set(2);
        d.set_edit.as_mut().unwrap().sel = Some(1);
        put(&mut h, d);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowUp);
        h.run_steps(2);
        assert_eq!(dlg(&h).set_edit.unwrap().menus, [25, 3]);
        click_last(&mut h, t("Edit…"));
        assert_eq!(dlg(&h).edit.as_ref().map(|e| e.id), Some(25));
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none() && dlg(&h).set_edit.is_some());
        click_last(&mut h, "OK");
        let bytes = h.state().draft().to_vec();
        assert_eq!(mn::read_menu_sets(&bytes).unwrap()[&2].menus, [25, 3]);
    }

    /// v1.6 §2.10: *Définir…* beside the menu's *Installer si* opens
    /// « Calcul »; OK puts its text in the box. A key without Ctrl is no
    /// shortcut (the dialog's own words).
    #[test]
    fn define_calculation_and_ctrl() {
        let mut h = opened();
        assert_eq!(h.state_mut().create_custom_menu(None), Ok(25));
        let mut d = dlg(&h);
        h.state().read_custom_menus(&mut d);
        let mut e = h.state().begin_edit(25).unwrap();
        e.install = "7 > 3".into();
        e.rows.push(Row::new());
        e.sel = Some(0);
        d.edit = Some(e);
        put(&mut h, d);
        h.get_by_label(t("Define…(w)")).click();
        h.run_steps(2);
        // On the desktop the editor is a window of its own, which
        // « Calcul » does not cover: it takes no click meanwhile.
        let off = |h: &Harness<'_, App>| {
            let n = h.get_by_label(t("Define…(w)"));
            n.accesskit_node().is_disabled()
        };
        assert!(off(&h));
        let mut d = dlg(&h);
        let c = d.edit.as_mut().unwrap().calc.as_mut().expect("« Calcul »");
        assert_eq!((c.0, c.1.0.as_str()), (CalcBox::Install, "7 > 3"));
        c.1.0 = "1 > 3".into();
        put(&mut h, d);
        click_last(&mut h, "OK");
        let e = dlg(&h).edit.unwrap();
        assert!(e.calc.is_none());
        assert_eq!(e.install, "1 > 3");
        h.run_steps(1);
        assert!(!off(&h));
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().keys = Some(None);
        put(&mut h, d);
        h.key_press(egui::Key::K);
        h.run_steps(2);
        assert_eq!(dlg(&h).edit.unwrap().keys, Some(None));
    }

    /// §2.1: the *Menus personnalisés* tab's last column switches between
    /// the sets and the comments; the thirteenth menu can be reached.
    #[test]
    fn menus_tab_comments_and_scroll() {
        let mut h = opened();
        for id in 25..45 {
            assert_eq!(h.state_mut().create_custom_menu(None), Ok(id));
        }
        let mut e = h.state().begin_edit(25).unwrap();
        e.comment = "c1".into();
        h.state_mut().apply_menu_edit(&e).unwrap();
        let mut d = dlg(&h);
        h.state().read_custom_menus(&mut d);
        put(&mut h, d);
        assert!(h.query_by_label("c1").is_none());
        h.get_by_label(t("Used in Menu Sets/Comments (Click to toggle)"))
            .click();
        h.run_steps(2);
        assert!(h.query_by_label("c1").is_some());
        let last = format!("{} Sans titre 20", t("Reorder"));
        h.get_by_label(&last).scroll_to_me();
        h.run_steps(20);
        h.get_by_label(&last).click();
        h.run_steps(2);
        assert_eq!(dlg(&h).selected, Some(44));
    }

    /// SCH-08 v1.7 §2.12: two new empty menus are `Sans titre` and
    /// `Sans titre 2`; *Mettre à jour* is greyed with only the standard set.
    #[test]
    fn empty_menu_names_v17() {
        let mut h = opened();
        assert!(h.get_by_label(t("Update")).accesskit_node().is_disabled());
        assert_eq!(h.state_mut().create_custom_menu(None), Ok(25));
        assert_eq!(h.state_mut().create_custom_menu(None), Ok(26));
        let bytes = h.state().draft().to_vec();
        let all = mn::read_menus(&bytes).unwrap();
        assert_eq!(all[&25].name, "Sans titre");
        assert_eq!(all[&26].name, "Sans titre 2");
    }

    /// SCH-08 v1.6 §2.10 (CM25, CM26) through the menu editor: the menu's
    /// *Installer si* `7 > 3`, and items with a shortcut (« Définir un
    /// Raccourci »), an action (« Définir une action de script »), a
    /// sub-menu (« Sélectionner un menu »).
    #[test]
    fn item_settings_v16() {
        let mut h = opened();
        // The first empty menu is renamed `MS`.
        assert_eq!(h.state_mut().create_custom_menu(None), Ok(25));
        let mut ms = h.state().begin_edit(25).unwrap();
        ms.name = "MS".into();
        h.state_mut().apply_menu_edit(&ms).unwrap();
        assert_eq!(h.state_mut().create_custom_menu(None), Ok(26));
        let mut d = dlg(&h);
        h.state().read_custom_menus(&mut d);
        d.edit = h.state().begin_edit(26);
        let e = d.edit.as_mut().unwrap();
        e.install = "7 > 3".into();
        put(&mut h, d);
        for _ in 0..3 {
            click_last(&mut h, t("Create"));
        }
        // Item 1: the shortcut box opens « Définir un Raccourci »; the keys
        // pressed are taken.
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().sel = Some(0);
        put(&mut h, d);
        h.get_by_role_and_label(egui::accesskit::Role::CheckBox, t("Keyboard Shortcut:"))
            .click();
        h.run_steps(2);
        assert_eq!(dlg(&h).edit.unwrap().keys, Some(None));
        assert!(h.state().capturing(&h.ctx));
        h.key_press_modifiers(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::K,
        );
        h.run_steps(2);
        assert_eq!(dlg(&h).edit.unwrap().keys, Some(Some((0x4B, 5))));
        click_last(&mut h, "OK");
        assert_eq!(dlg(&h).edit.unwrap().labels()[0], "<inconnu>    Ctrl+Maj+K");
        // Item 2: an action.
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().sel = Some(1);
        put(&mut h, d);
        h.get_by_role_and_label(egui::accesskit::Role::CheckBox, t("Action:"))
            .click();
        h.run_steps(2);
        assert!(dlg(&h).edit.unwrap().step.is_some());
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.unwrap().rows[1].action);
        // Item 3: a sub-menu showing menu 25.
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().sel = Some(2);
        put(&mut h, d);
        pick_kind(&mut h, t("Submenu"));
        let mut d = dlg(&h);
        assert_eq!(d.edit.as_ref().unwrap().pick, Some(None));
        assert!(!d.pick_rows(Some(26)).iter().any(|r| r.0 == 26));
        assert_eq!(d.pick_rows(None)[0].1, "[Format]");
        assert_eq!(d.pick_rows(None)[0].2, "Format");
        d.edit.as_mut().unwrap().pick = Some(Some(25));
        put(&mut h, d);
        click_last(&mut h, t("Select"));
        assert_eq!(
            dlg(&h).edit.unwrap().labels()[2],
            format!("Sans titre {}", t("(Submenu)"))
        );
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        let bytes = h.state().draft().to_vec();
        let m = mn::read_menus(&bytes).unwrap().remove(&26).unwrap();
        assert!(m.install.is_some(), "CM25 41/05/1A/25");
        let got: Vec<(u8, u8, u8, u8, u8, u8)> = m
            .items
            .iter()
            .map(|i| {
                let x = i.bytes;
                (x[0], x[3], x[9], x[11], x[15], x[25])
            })
            .collect();
        assert_eq!(
            got,
            [
                (0, 0x42, 0x4B, 5, 0, 0),
                (0, 0x48, 0, 0, 0, 0),
                (0x40, 0x40, 0, 0, 0, 0x19)
            ],
            "CM26"
        );
    }

    /// The file of `h` opened again, its menu 25 in its default set.
    fn reopened(h: &Harness<'_, App>) -> Harness<'static, App> {
        let mut b = h.state().draft().to_vec();
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let name = format!("S{}", mn::read_menu_sets(&b).unwrap().len());
        let set = mn::create_menu_set(&mut b, &name, "", &[25, 1], who, st).unwrap();
        mn::write_default_set(&mut b, set, st).unwrap();
        let mut app = App::default();
        app.open("cm".into(), b);
        let mut h = crate::ui_tests::harness_for(app);
        h.run_steps(2);
        h
    }

    /// `rows` appended to a new custom menu, its editor open on the first.
    fn editor_with(rows: Vec<Row>) -> Harness<'static, App> {
        let mut h = opened();
        assert_eq!(h.state_mut().create_custom_menu(None), Ok(25));
        let mut e = h.state().begin_edit(25).unwrap();
        e.name = "MA".into();
        e.rows = rows;
        h.state_mut().apply_menu_edit(&e).unwrap();
        edit_25(&mut h);
        h
    }

    fn edit_25(h: &mut Harness<'_, App>) {
        let mut d = dlg(h);
        h.state().read_custom_menus(&mut d);
        d.edit = h.state().begin_edit(25);
        d.edit.as_mut().unwrap().sel = Some(0);
        put(h, d);
    }

    fn named(n: &str) -> Row {
        Row {
            name: Some(format!("\"{n}\"")),
            ..Row::new()
        }
    }

    /// v1.8 §2.13 (M40): the action chosen in « Définir une action de
    /// script » is written, read in a file opened again, and runs from the
    /// menu bar as a button's step, by its shortcut too, and in Find mode.
    #[test]
    fn an_action_is_set_saved_and_run() {
        use fmp12::scripts::{StepParams, id};
        let mut h = editor_with(vec![Row {
            shortcut: Some((0x4B, 5)),
            ..named("N")
        }]);
        h.get_by_role_and_label(egui::accesskit::Role::CheckBox, t("Action:"))
            .click();
        h.run_steps(2);
        // The one step is replaced by a double click in the list.
        let name = crate::workspace::step_label(id::NEW_RECORD).unwrap();
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().step.as_mut().unwrap().search = name.to_uppercase();
        put(&mut h, d);
        // (Past 0.3 s, or the box's click would make it a triple click.)
        h.run_steps(20);
        for _ in 0..2 {
            h.get_by_label(name).click();
        }
        h.run_steps(5);
        let st = dlg(&h).edit.unwrap().step.unwrap().st.unwrap();
        assert_eq!(st.id, id::NEW_RECORD);
        click_last(&mut h, "OK");
        let e = dlg(&h).edit.unwrap();
        assert!(e.step.is_none() && e.rows[0].action);
        assert!(h.query_all_by_label(name).count() > 0, "beside Action");
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        let b = h.state().draft().to_vec();
        let it = mn::read_menus(&b).unwrap().remove(&25).unwrap().items;
        assert_eq!(it[0].bytes[3], 0x4B);
        assert_eq!(
            it[0].bytes[12..26],
            [0, 7, 0, 0, 0, 0, 0, 0, 2, 1, 1, 0, 0, 0]
        );

        let mut h = reopened(&h);
        let ctx = h.ctx.clone();
        let count = |h: &Harness<'_, App>| {
            let db = &h.state().doc.as_ref().unwrap().db;
            db.tables.iter().map(|t| t.records.len()).sum::<usize>()
        };
        let n = count(&h);
        h.state_mut().run_item(&ctx, &["Sans titre", "N"]);
        h.run_steps(3);
        assert_eq!(count(&h), n + 1, "from the menu bar");
        h.key_press_modifiers(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::K,
        );
        h.run_steps(3);
        assert_eq!(count(&h), n + 2, "by its shortcut");

        // Another step with options, run in Find mode.
        h.state_mut().open_custom_menus(&ctx);
        edit_25(&mut h);
        let mut set = Step::new(id::SET_VARIABLE);
        let doc = h.state().doc.as_ref().unwrap();
        let names = script::text::Names {
            db: &doc.db,
            scripts: &[],
        };
        set.params = StepParams::SetVariable {
            name: "$$x".into(),
            value: Some(names.compile("\"Bonjour\"").unwrap()),
            repetition: None,
        };
        let mut e = h.state().begin_edit(25).unwrap();
        e.rows[0].step = Some(set.clone());
        (e.rows[0].step_set, e.rows[0].changed) = (true, true);
        h.state_mut().apply_menu_edit(&e).unwrap();
        let back = h.state().begin_edit(25).unwrap().rows.remove(0);
        assert_eq!(back.step.unwrap().params, set.params);
        let mut d = dlg(&h);
        d.edit = None;
        put(&mut h, d);
        let mut h = reopened(&h);
        let ctx = h.ctx.clone();
        h.state_mut().enter_find();
        h.run_steps(2);
        h.state_mut().run_item(&ctx, &["Sans titre", "N"]);
        h.run_steps(3);
        assert_eq!(h.state().mode(), crate::Mode::Find);
        let x = crate::ui_tests::global(&h, "$$x");
        assert_eq!(x.as_deref(), Some("Bonjour"));
    }

    /// Every step the list offers comes back as it was chosen; long texts
    /// and high script ids too.
    #[test]
    fn every_step_offered_is_kept() {
        use fmp12::scripts::{StepParams, id};
        let mut h = editor_with(vec![named("A")]);
        let mut steps: Vec<Step> = (crate::workspace::palette_steps())
            .map(crate::workspace::fresh_step)
            .collect();
        let doc = h.state().doc.as_ref().unwrap();
        let names = script::text::Names {
            db: &doc.db,
            scripts: &[],
        };
        let long = format!("\"{}\"", "Été ".repeat(400));
        let long = Some(names.compile(&long).unwrap());
        let mut set = Step::new(id::SET_VARIABLE);
        set.params = StepParams::SetVariable {
            name: "$$x".into(),
            value: long.clone(),
            repetition: None,
        };
        steps.push(set);
        for n in [1, 127, 128, 300, 16_000] {
            let mut p = Step::new(id::PERFORM_SCRIPT);
            p.params = StepParams::PerformScript {
                script: Some(n),
                parameter: long.clone(),
            };
            steps.push(p);
        }
        for st in steps {
            // As a script's: written once, a step reads back the same.
            let (record, params) = fmp12::scripts_save::menu_action_items(&st).unwrap();
            let mut e = h.state().begin_edit(25).unwrap();
            e.rows[0].step = Some(st.clone());
            (e.rows[0].action, e.rows[0].step_set, e.rows[0].changed) = (true, true, true);
            h.state_mut().apply_menu_edit(&e).unwrap();
            let back = h.state().begin_edit(25).unwrap().rows.remove(0).step;
            let back = back.unwrap_or_else(|| panic!("step {} not read", st.id));
            assert_eq!((back.id, back.arg), (st.id, st.arg));
            let (r, mut p) = fmp12::scripts_save::menu_action_items(&back).unwrap();
            let mut params = params;
            p.sort();
            params.sort();
            assert_eq!((r, p), (record, params), "step {}", st.id);
        }
    }

    /// An action BaseCraft does not understand: greyed in the bar, shown
    /// as unknown, and its bytes stay through OK, a new name and a move.
    /// A menu closed with OK as it was leaves the file as it was.
    #[test]
    fn an_unknown_action_is_kept() {
        let mut h = editor_with(vec![named("A"), named("B")]);
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        // An unknown step code with a part of its own.
        let mut r = [0; fmstore::scripts::STEP_LEN];
        r[20..].copy_from_slice(&[0x7F, 1, 9, 9, 9, 9, 1, 2]);
        let part = vec![vec![0, 3], vec![0x44]];
        let part = (fmstore::tree::ItemKey::value(part), vec![1, 2, 3]);
        h.state_mut()
            .write_draft(|b| {
                mn::set_item_action(b, 25, 0, &r, std::slice::from_ref(&part), who, st)
            })
            .unwrap();
        let stored = |h: &Harness<'_, App>| {
            let b = h.state().draft();
            mn::read_menus(b).unwrap().remove(&25).unwrap().items
        };
        let was = stored(&h);
        assert_eq!(was[0].params.last(), Some(&part), "after its node's marker");
        edit_25(&mut h);
        let file = h.state().draft().to_vec();
        h.state_mut().dirty = false;
        h.get_by_label(t(UNKNOWN_STEP));
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        assert_eq!(h.state().draft(), file);
        assert!(!h.state().dirty, "nothing to save");

        let mut e = h.state().begin_edit(25).unwrap();
        e.rows[0].name = Some("\"Z\"".into());
        e.rows[0].changed = true;
        e.rows.swap(0, 1);
        h.state_mut().apply_menu_edit(&e).unwrap();
        let now = stored(&h);
        assert_eq!(
            (now[1].bytes, &now[1].params),
            (was[0].bytes, &was[0].params)
        );
        assert_ne!(now[1].name, was[0].name);

        let mut h = reopened(&h);
        let ctx = h.ctx.clone();
        let bar = h.state_mut().menu_bar_model(&ctx);
        let ma = bar.iter().find(|m| m.label == "Sans titre").unwrap();
        assert!(matches!(
            &ma.items[1],
            crate::menus::Node::Item(i) if !i.on
        ));
    }

    /// v1.8 §2.13, M43: Ctrl+Bas and Ctrl+Haut in the list; the records
    /// keep their steps and their links.
    #[test]
    fn m43_a_move_keeps_the_steps() {
        let mut h = editor_with(vec![named("A"), named("B"), named("C")]);
        let mut e = h.state().begin_edit(25).unwrap();
        for (i, id) in [
            (1, fmp12::scripts::id::BEEP),
            (2, fmp12::scripts::id::NEW_RECORD),
        ] {
            e.rows[i].step = Some(Step::new(id));
            (e.rows[i].action, e.rows[i].step_set, e.rows[i].changed) = (true, true, true);
        }
        h.state_mut().apply_menu_edit(&e).unwrap();
        edit_25(&mut h);
        let items = |h: &Harness<'_, App>| {
            let b = h.state().draft();
            mn::read_menus(b).unwrap().remove(&25).unwrap().items
        };
        let was = items(&h);
        let mut key = |sel: usize, k, want: [&str; 3]| {
            let mut d = dlg(&h);
            d.edit.as_mut().unwrap().sel = Some(sel);
            put(&mut h, d);
            h.key_press_modifiers(egui::Modifiers::COMMAND, k);
            h.run_steps(2);
            assert_eq!(dlg(&h).edit.unwrap().labels(), want);
        };
        key(0, egui::Key::ArrowDown, ["B", "A", "C"]);
        key(1, egui::Key::ArrowUp, ["A", "B", "C"]);
        key(2, egui::Key::ArrowUp, ["A", "C", "B"]);
        click_last(&mut h, "OK");
        assert_eq!(items(&h), [was[0].clone(), was[2].clone(), was[1].clone()]);
    }

    /// The command's own shortcut runs the action set over it; an account
    /// whose menus are limited has the item greyed and the key idle.
    #[test]
    fn an_action_takes_the_commands_shortcut() {
        let mut h = opened();
        let id = h.state_mut().create_custom_menu(Some(3));
        assert_eq!(id, Ok(25));
        let mut e = h.state().begin_edit(25).unwrap();
        let r = &mut e.rows[0];
        assert_eq!(r.keys(), "Ctrl+Z");
        r.step = Some(Step::new(fmp12::scripts::id::NEW_RECORD));
        (r.action, r.step_set, r.changed) = (true, true, true);
        h.state_mut().apply_menu_edit(&e).unwrap();
        let mut h = reopened(&h);
        let count = |h: &Harness<'_, App>| {
            let db = &h.state().doc.as_ref().unwrap().db;
            db.tables.iter().map(|t| t.records.len()).sum::<usize>()
        };
        let n = count(&h);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(3);
        assert_eq!(count(&h), n + 1);
        crate::ui_tests::restrict(h.state_mut(), |s| {
            s.records = Some(fmp12::security::RecordAccess::ALL);
            s.set_menus(fmp12::security::Menus::EditingOnly);
        });
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(3);
        assert_eq!(count(&h), n + 1, "limited menus");
    }
}
