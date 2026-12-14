//! SCH-08 v1.5: *Gérer les menus personnalisés*:
//! - the *Jeux de menus personnalisés* tab (§2.1): the sets, *Créer…* and
//!   *Modifier…* open *Modifier le jeu de menus personnalisés* (name,
//!   comment, the menus with *Ajouter…* (« Sélectionner un menu ») and
//!   *Supprimer*);
//! - the *Menus personnalisés* tab: the custom menus, *Créer…* (an empty
//!   menu or one started from a standard menu, §2.5) and *Modifier le menu
//!   personnalisé* (name, comment, title, *Inclure dans le mode*, §2.6, and
//!   the items: type, « En fonction de la commande existante » with
//!   *Spécifier une commande FileMaker*, *Nom de l'élément*, *Installer
//!   si*);
//! - *Menus par défaut du fichier* at the bottom (§2.4).
//!
//! Each OK writes into the file in memory (`fmstore::menus`).
//!
//! Not here (no rule in SCH-08): *Dupliquer* and *Supprimer* of a set,
//! *Modifier…* in the set editor, *Mettre à jour*, the menu's own
//! *Installer si* (its key is not given), sub-menu items, an item's
//! *Raccourci clavier* and *Action* (🔸, shown only), moving items.

use eframe::egui::{self, Stroke, StrokeKind::Inside};
use fmstore::menus::{self as mn, StdKind, opt};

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
        "View by: creation order" => "Afficher par : ordre de création",
        "Create…" => "Créer…",
        "Edit…" => "Modifier…",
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
        "Browse" => "Utilisation",
        "Find" => "Recherche",
        "Preview" => "Prévisualisation",
        "Menu Items:" => "Eléments de menu :",
        "Menu Item Type:" => "Type d'élément de menu :",
        "Command" => "Commande",
        "Submenu" => "Sous-menu",
        "Separator" => "Séparateur",
        "Based on existing command" => "En fonction de la commande existante",
        "Specify…" => "Spécifier…",
        "Item Name:" => "Nom de l'élément :",
        "Keyboard Shortcut:" => "Raccourci clavier :",
        "Action:" => "Action :",
        "Install when:" => "Installer si :",
        "Normally Appears On" => "Apparaît normalement sur",
        "Menus in" => "Menus dans",
        "Standard FileMaker menus (shown in brackets \"[ ]\") can be included, but cannot be customized." => {
            "Les menus standard de FileMaker (indiqués entre crochets \"[ ]\") peuvent être inclus, mais ne sont pas personnalisables."
        }
        "Cancel" => "Annuler",
        _ => key,
    }
}

/// §2.1: a new item's *Action*, as the editor shows it (🔸 not editable).
const DEFAULT_ACTION: &str = "Exécuter script [ \"<inconnu>\" ; Spécifié: Depuis liste ]";

/// *Créer…*'s choice: empty, or the standard menu at this place of
/// [`mn::CREATE_LIST`].
#[derive(Clone, Debug)]
struct Create {
    standard: bool,
    pick: usize,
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
    kind: Kind,
    /// The standard command (0 = none).
    command: u32,
    /// *Nom de l'élément*'s calculation text when overridden.
    name: Option<String>,
    /// *Installer si*'s calculation text.
    install: String,
    /// The standard item it was copied from (name, shortcut), §2.5.
    std: Option<(String, String)>,
    changed: bool,
}

impl Row {
    fn new() -> Self {
        Self {
            orig: None,
            kind: Kind::Command,
            command: 0,
            name: None,
            install: "1".to_string(),
            std: None,
            changed: true,
        }
    }

    /// The command's default name (`&` removed) and shortcut.
    fn default_name(&self) -> Option<(String, String)> {
        mn::command_info(self.command)
            .map(|(n, k)| (n.replace('&', ""), k.to_string()))
            .or_else(|| self.std.clone())
    }

    /// The row as the list shows it (« <inconnu> » for an item with no
    /// settings, §2.1).
    fn label(&self) -> String {
        if self.kind == Kind::Separator {
            return "-".to_string();
        }
        let def = self.default_name();
        let name = match &self.name {
            Some(n) => unquote(n).replace('&', ""),
            None => def
                .as_ref()
                .map_or("<inconnu>".to_string(), |d| d.0.clone()),
        };
        match (self.kind, def) {
            (Kind::Submenu, _) => format!("{name} ▸"),
            (_, Some((_, k))) if !k.is_empty() => format!("{name}    {k}"),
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
    rows: Vec<Row>,
    /// Stored items deleted (their places in the stored table).
    removed: Vec<usize>,
    sel: Option<usize>,
    /// *Spécifier une commande FileMaker* while open: the command picked.
    specify: Option<Option<u32>>,
}

impl Edit {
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
}

impl Dialog {
    fn menu_name(&self, id: u32) -> String {
        self.names
            .iter()
            .find(|n| n.0 == id)
            .map_or_else(|| id.to_string(), |n| n.1.clone())
    }
}

fn dialog_id() -> egui::Id {
    egui::Id::NULL.with("manage_custom_menus")
}

const MODE_BITS: [u32; 3] = [opt::BROWSE, opt::FIND, opt::PREVIEW];

impl App {
    /// Opens *Gérer les menus personnalisés* for the open file.
    pub(crate) fn open_custom_menus(&mut self, ctx: &egui::Context) {
        let mut dlg = Dialog {
            tab: 1,
            ..Dialog::default()
        };
        self.read_custom_menus(&mut dlg);
        dlg.selected = dlg.menus.first().map(|m| m.0);
        dlg.set_selected = dlg.sets.first().map(|s| s.0);
        ctx.data_mut(|m| m.insert_temp(dialog_id(), dlg));
    }

    fn read_custom_menus(&self, dlg: &mut Dialog) {
        let Some(d) = self.doc.as_ref() else { return };
        let menus = mn::read_menus(d.file.bytes()).unwrap_or_default();
        dlg.menus = menus
            .values()
            .filter(|m| !m.standard)
            .map(|m| (m.id, m.name.clone(), self.menu_title_text(m)))
            .collect();
        dlg.names = menus
            .values()
            .map(|m| {
                let n = if m.standard {
                    format!("[{}]", m.name)
                } else {
                    m.name.clone()
                };
                (m.id, n)
            })
            .collect();
        let sets = mn::read_menu_sets(d.file.bytes()).unwrap_or_default();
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
        dlg.default_set = mn::read_default_set(d.file.bytes()).unwrap_or(mn::STANDARD_SET);
    }

    /// The title as the list shows it: the calculation's text, else the
    /// standard menu's name.
    fn menu_title_text(&self, m: &mn::Menu) -> String {
        match (&m.title, self.doc.as_ref()) {
            (Some(c), Some(d)) => crate::design::objects::calc_text(d, &c.source),
            _ => mn::standard_base(m.base())
                .map_or("", |b| b.name)
                .to_string(),
        }
    }

    /// Shows the dialog and its sub-dialogs while it is open.
    pub(crate) fn custom_menus_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = ctx.data(|m| m.get_temp::<Dialog>(dialog_id())) else {
            return;
        };
        let title = self.doc.as_ref().map_or(String::new(), |d| {
            format!("{} « {} »", t("Manage Custom Menus"), d.name)
        });
        let mut click = None;
        let shut = wpf::dialog(ctx, "manage_custom_menus", &title, [560.0, 400.0], |ui| {
            click = main_page(ui, &mut dlg);
        });
        let done = shut || matches!(click, Some(Click::Ok));
        match click {
            Some(Click::Edit) => {
                if let Some(id) = dlg.selected {
                    dlg.edit = self.begin_edit(id);
                }
            }
            Some(Click::Default(set)) => {
                match self.write_file(|b| mn::write_default_set(b, set, Default::default())) {
                    Ok(()) => dlg.default_set = set,
                    Err(e) => dlg.error = Some(e),
                }
            }
            _ => {}
        }
        if dlg.create.is_some() {
            self.create_dialog(ctx, &mut dlg);
        }
        if dlg.edit.is_some() {
            self.edit_dialog(ctx, &mut dlg);
        }
        if dlg.set_edit.is_some() {
            self.set_dialog(ctx, &mut dlg);
        }
        ctx.data_mut(|m| {
            if done {
                m.remove::<Dialog>(dialog_id());
            } else {
                m.insert_temp(dialog_id(), dlg);
            }
        });
    }

    /// Runs `f` on a copy of the file's bytes, then reloads the schema.
    fn write_file(
        &mut self,
        f: impl FnOnce(&mut Vec<u8>) -> Result<(), fmstore::scripts::ScriptError>,
    ) -> Result<(), String> {
        let d = self.doc.as_mut().ok_or("no file")?;
        let mut b = d.file.bytes().to_vec();
        f(&mut b).map_err(|e| format!("{e:?}"))?;
        d.db.reload_schema(&mut d.file, b)
            .map_err(|e| e.to_string())?;
        self.menu_state.custom = None;
        self.dirty = true;
        Ok(())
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
            t("Custom Menus"),
            [380.0, 300.0],
            |ui| {
                let o = wpf::origin(ui);
                if wpf::radio(
                    ui,
                    o,
                    12.0,
                    12.0,
                    t("Start with an empty menu"),
                    !c.standard,
                    true,
                ) {
                    c.standard = false;
                }
                let std = t("Start with a standard FileMaker menu");
                if wpf::radio(ui, o, 12.0, 34.0, std, c.standard, true) {
                    c.standard = true;
                }
                wpf::list_box(ui, at(o, [30.0, 56.0, 338.0, 180.0]), rgb(0xB7D9ED));
                for (i, name) in mn::CREATE_LIST.iter().enumerate() {
                    let known = STD.iter().any(|b| b.name == *name);
                    let rr = at(o, [32.0, 58.0 + 20.0 * i as f32, 334.0, 20.0]);
                    if c.standard && c.pick == i {
                        fill_selected(ui, rr);
                    }
                    let ink = if known && c.standard {
                        ROW_INK
                    } else {
                        wpf::INK_OFF
                    };
                    let hit = wpf::cell(
                        ui,
                        at(o, [36.0, 60.0 + 20.0 * i as f32, 320.0, 15.0]),
                        320.0,
                        name,
                        ink,
                    );
                    if known && c.standard && (hit.clicked() || wpf::row(ui, rr, i).clicked()) {
                        c.pick = i;
                    }
                }
                ok = ok_cancel(ui, o, 196.0, 260.0);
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
                        dlg.edit = self.begin_edit(id);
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
        let d = self.doc.as_mut().ok_or("no file")?;
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let mut b = d.file.bytes().to_vec();
        let id = match number {
            Some(n) => mn::create_menu_from_standard(&mut b, n, who, st),
            None => {
                let title = crate::design::objects::compile(d, "\"Sans titre\"")?;
                let new = mn::NewMenu {
                    name: "Sans titre",
                    comment: "",
                    title: Some(calc(title)),
                    options: mn::encode_options(0, opt::TITLE | opt::STARTED_EMPTY | opt::MODES),
                };
                mn::create_menu(&mut b, &new, who, st)
            }
        }
        .map_err(|e| format!("{e:?}"))?;
        d.db.reload_schema(&mut d.file, b)
            .map_err(|e| e.to_string())?;
        self.menu_state.custom = None;
        self.dirty = true;
        Ok(id)
    }

    fn begin_edit(&self, id: u32) -> Option<Edit> {
        let d = self.doc.as_ref()?;
        let m = mn::read_menus(d.file.bytes()).ok()?.remove(&id)?;
        let base = mn::standard_base(m.base());
        let text = |c: &fmstore::scripts::Calc| crate::design::objects::calc_text(d, &c.source);
        let rows = m
            .items
            .iter()
            .enumerate()
            .map(|(n, i)| {
                let std = m.std_item(i);
                let kind = match std {
                    _ if i.separator() => Kind::Separator,
                    Some(s) if s.2 == StdKind::Submenu => Kind::Submenu,
                    _ => Kind::Command,
                };
                Row {
                    orig: Some(n),
                    kind,
                    command: i.command(),
                    name: i.name.as_ref().map(text),
                    install: i.install.as_ref().map_or("1".to_string(), text),
                    std: std.map(|&(n, k, _, _)| (n.replace('&', ""), k.to_string())),
                    changed: false,
                }
            })
            .collect();
        Some(Edit {
            id,
            base: m.base(),
            name: m.name.clone(),
            comment: m.comment.clone(),
            override_title: m.title.is_some(),
            // §2.5: *Ignorer le titre* offers `"&Edition"`.
            title: match (&m.title, base) {
                (Some(c), _) => text(c),
                (None, Some(b)) => b.title.to_string(),
                (None, None) => "\"Sans titre\"".to_string(),
            },
            modes: MODE_BITS.map(|b| m.in_mode(b)),
            rows,
            removed: Vec::new(),
            sel: None,
            specify: None,
        })
    }

    /// *Modifier le menu personnalisé*.
    fn edit_dialog(&mut self, ctx: &egui::Context, dlg: &mut Dialog) {
        let Some(mut e) = dlg.edit.clone() else {
            return;
        };
        let mut ok = None;
        let shut = wpf::dialog(
            ctx,
            "edit_custom_menu",
            t("Edit Custom Menu"),
            [720.0, 470.0],
            |ui| {
                let o = wpf::origin(ui);
                wpf::text(ui, o, 12.0, 14.0, t("Menu Name"), INK);
                wpf::text_box(
                    ui,
                    at(o, [130.0, 10.0, 378.0, 22.0]),
                    &mut e.name,
                    "cm_name",
                    true,
                );
                wpf::text(ui, o, 12.0, 44.0, t("Comment:"), INK);
                wpf::text_box(
                    ui,
                    at(o, [130.0, 40.0, 378.0, 22.0]),
                    &mut e.comment,
                    "cm_comment",
                    true,
                );
                wpf::text(ui, o, 12.0, 74.0, t("Menu Title:"), INK);
                // An empty menu has no default title (§2.1: « "<Aucun>" »).
                let default = match mn::standard_base(e.base) {
                    Some(b) => format!("{} \"{}\"", t("Default:"), b.name),
                    None => format!("{} \"<Aucun>\"", t("Default:")),
                };
                if wpf::radio(ui, o, 130.0, 74.0, &default, !e.override_title, e.base != 0) {
                    e.override_title = false;
                }
                if wpf::radio(ui, o, 130.0, 98.0, t("Override:"), e.override_title, true) {
                    e.override_title = true;
                }
                let on = e.override_title;
                wpf::text_box(
                    ui,
                    at(o, [270.0, 94.0, 238.0, 22.0]),
                    &mut e.title,
                    "cm_title",
                    on,
                );
                wpf::text(ui, o, 12.0, 130.0, t("Include in mode:"), INK);
                for (i, (x, label)) in [(130.0, "Browse"), (240.0, "Find"), (350.0, "Preview")]
                    .into_iter()
                    .enumerate()
                {
                    wpf::check(ui, o, x, 130.0, t(label), &mut e.modes[i], true);
                }
                wpf::text(ui, o, 12.0, 160.0, t("Menu Items:"), INK);
                wpf::list_box(ui, at(o, [12.0, 178.0, 360.0, 210.0]), rgb(0xB7D9ED));
                let rows_r = at(o, [14.0, 180.0, 356.0, 206.0]);
                let mut rows_ui = ui.new_child(egui::UiBuilder::new().max_rect(rows_r));
                let labels = e.labels();
                egui::ScrollArea::vertical()
                    .id_salt("cm_items")
                    .auto_shrink(false)
                    .show(&mut rows_ui, |ui| {
                        for (i, s) in labels.iter().enumerate() {
                            let text = egui::RichText::new(s).color(ROW_INK);
                            if ui.selectable_label(e.sel == Some(i), text).clicked() {
                                e.sel = Some(i);
                            }
                        }
                    });
                let b = |x: f32, s: &str, on: bool| {
                    wpf::button(ui, at(o, [x, 396.0, 90.0, 22.0]), s, on, false)
                };
                if b(12.0, t("Create"), true).clicked() {
                    e.rows.push(Row::new());
                    e.sel = Some(e.rows.len() - 1);
                }
                if b(110.0, t("Delete"), e.sel.is_some()).clicked()
                    && let Some(i) = e.sel.take()
                {
                    let r = e.rows.remove(i);
                    e.removed.extend(r.orig);
                }
                item_panel(ui, o, &mut e);
                ok = ok_cancel(ui, o, 536.0, 432.0);
            },
        );
        if e.specify.is_some() {
            specify_dialog(ctx, &mut e);
        }
        dlg.edit = Some(e.clone());
        match ok.or(shut.then_some(false)) {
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

    /// Writes the edit: key `02` = the base, the §2.6 bits (0x06 as an
    /// empty menu has it), the title calculation when overridden; then
    /// the items: those deleted, those changed, those created (appended).
    fn apply_menu_edit(&mut self, e: &Edit) -> Result<(), String> {
        let d = self.doc.as_mut().ok_or("no file")?;
        let compile = |s: &str| crate::design::objects::compile(&*d, s).map(calc);
        let title = if e.override_title {
            Some(compile(&e.title)?)
        } else {
            None
        };
        let mut bits = MODE_BITS
            .iter()
            .zip(e.modes)
            .filter(|(_, on)| *on)
            .fold(0, |a, (b, _)| a | b);
        if e.base == 0 {
            bits |= opt::STARTED_EMPTY;
        }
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
        let mut items = Vec::new();
        for r in &e.rows {
            let item = match r.kind {
                Kind::Separator => mn::NewItem::Separator,
                _ => mn::NewItem::Command {
                    command: r.command,
                    name: match r.name.as_deref().map(str::trim) {
                        Some(n) if !n.is_empty() => Some(compile(n)?),
                        _ => None,
                    },
                },
            };
            let install = match r.install.trim() {
                "1" | "" => None,
                s => Some(compile(s)?),
            };
            items.push((item, install));
        }
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let mut b = d.file.bytes().to_vec();
        let err = |x: fmstore::scripts::ScriptError| format!("{x:?}");
        mn::update_menu(&mut b, e.id, &new, who, st).map_err(err)?;
        let mut removed = e.removed.clone();
        removed.sort_unstable();
        for &p in removed.iter().rev() {
            mn::remove_menu_item(&mut b, e.id, p, who, st).map_err(err)?;
        }
        for (r, (item, install)) in e.rows.iter().zip(items) {
            match r.orig {
                Some(p) if r.changed => {
                    let pos = p - removed.iter().filter(|&&x| x < p).count();
                    mn::update_menu_item(&mut b, e.id, pos, &item, install, who, st)
                        .map_err(err)?;
                }
                Some(_) => {}
                None => {
                    mn::add_menu_item(&mut b, e.id, &item, install, who, st).map_err(err)?;
                }
            }
        }
        d.db.reload_schema(&mut d.file, b)
            .map_err(|x| x.to_string())?;
        self.menu_state.custom = None;
        self.dirty = true;
        Ok(())
    }

    /// *Modifier le jeu de menus personnalisés* (§2.1, §2.4).
    fn set_dialog(&mut self, ctx: &egui::Context, dlg: &mut Dialog) {
        let Some(mut s) = dlg.set_edit.clone() else {
            return;
        };
        let mut ok = None;
        let shut = wpf::dialog(
            ctx,
            "edit_custom_menu_set",
            t("Edit Custom Menu Set"),
            [460.0, 400.0],
            |ui| {
                let o = wpf::origin(ui);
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
                for (i, id) in s.menus.iter().enumerate() {
                    let y = 94.0 + 20.0 * i as f32;
                    if y > 262.0 {
                        break;
                    }
                    let rr = at(o, [14.0, y, 432.0, 20.0]);
                    if s.sel == Some(i) {
                        fill_selected(ui, rr);
                    }
                    let name = dlg.menu_name(*id);
                    let hit = wpf::cell(
                        ui,
                        at(o, [18.0, y + 2.0, 420.0, 15.0]),
                        420.0,
                        &name,
                        ROW_INK,
                    );
                    if hit.clicked() || wpf::row(ui, rr, ("set_menu", i)).clicked() {
                        s.sel = Some(i);
                    }
                }
                let b = |x: f32, l: &str, on: bool| {
                    wpf::button(ui, at(o, [x, 290.0, 90.0, 22.0]), l, on, false)
                };
                if b(12.0, t("Add…"), true).clicked() {
                    s.pick = Some(None);
                }
                b(110.0, t("Edit…"), false);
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
            pick_menu_dialog(ctx, &dlg.names, &mut s);
        }
        dlg.set_edit = Some(s.clone());
        match ok.or(shut.then_some(false)) {
            Some(true) => {
                let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
                let mut made = None;
                let r = self.write_file(|b| match s.id {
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

/// The item part of *Modifier le menu personnalisé* (§2.1) for the
/// selected row.
fn item_panel(ui: &mut egui::Ui, o: egui::Pos2, e: &mut Edit) {
    let x = 384.0;
    let Some(r) = e.sel.and_then(|i| e.rows.get_mut(i)) else {
        wpf::text(ui, o, x, 160.0, t("Menu Item Type:"), wpf::INK_OFF);
        return;
    };
    let before = (r.kind, r.command, r.name.clone(), r.install.clone());
    wpf::text(ui, o, x, 160.0, t("Menu Item Type:"), INK);
    // 🔸 a sub-menu's link is not given: only copied sub-menus are kept.
    let sub = r.kind == Kind::Submenu;
    if wpf::radio(
        ui,
        o,
        x + 12.0,
        180.0,
        t("Command"),
        r.kind == Kind::Command,
        !sub,
    ) {
        r.kind = Kind::Command;
    }
    wpf::radio(ui, o, x + 12.0, 200.0, t("Submenu"), sub, false);
    if wpf::radio(
        ui,
        o,
        x + 12.0,
        220.0,
        t("Separator"),
        r.kind == Kind::Separator,
        !sub,
    ) {
        r.kind = Kind::Separator;
        r.command = 0;
        r.name = None;
    }
    let cmd = r.kind == Kind::Command;
    let mut based = r.command != 0;
    wpf::check(
        ui,
        o,
        x,
        248.0,
        t("Based on existing command"),
        &mut based,
        cmd,
    );
    if !based {
        r.command = 0;
    }
    let spec = wpf::button(
        ui,
        at(o, [x + 18.0, 268.0, 90.0, 22.0]),
        t("Specify…"),
        cmd,
        false,
    );
    if spec.clicked() || (based && r.command == 0) {
        e.specify = Some(None);
    }
    let def = r.default_name();
    if let Some((n, _)) = def.as_ref().filter(|_| r.command != 0) {
        wpf::text(ui, o, x + 118.0, 272.0, n, INK);
    }
    let mut over = r.name.is_some();
    wpf::check(
        ui,
        o,
        x,
        300.0,
        t("Item Name:"),
        &mut over,
        !sub && r.kind != Kind::Separator,
    );
    match (over, r.name.is_some()) {
        // M08: a command's default name, `"Copi&er"`.
        (true, false) => {
            let n = mn::command_info(r.command).map_or(String::new(), |(n, _)| n.to_string());
            r.name = Some(format!("\"{n}\""));
        }
        (false, true) => r.name = None,
        _ => {}
    }
    let mut name = r.name.clone().unwrap_or_else(|| {
        def.as_ref()
            .map_or(String::new(), |d| format!("\"{}\"", d.0))
    });
    wpf::text_box(
        ui,
        at(o, [x + 18.0, 318.0, 306.0, 22.0]),
        &mut name,
        "cm_item_name",
        over,
    );
    if over {
        r.name = Some(name);
    }
    let shortcut = def.map(|d| d.1).unwrap_or_default();
    wpf::text(ui, o, x, 350.0, t("Keyboard Shortcut:"), INK);
    wpf::text(ui, o, x + 130.0, 350.0, &shortcut, wpf::INK_OFF);
    wpf::text(ui, o, x, 370.0, t("Action:"), INK);
    let action = if cmd && r.command == 0 && !sub {
        DEFAULT_ACTION
    } else {
        ""
    };
    wpf::text(ui, o, x + 18.0, 388.0, action, wpf::INK_OFF);
    wpf::text(ui, o, x, 410.0, t("Install when:"), INK);
    wpf::text_box(
        ui,
        at(o, [x + 100.0, 406.0, 224.0, 22.0]),
        &mut r.install,
        "cm_item_install",
        true,
    );
    if before != (r.kind, r.command, r.name.clone(), r.install.clone()) {
        r.changed = true;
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

/// *Spécifier une commande FileMaker* (§2.1): every known command with
/// « Apparaît normalement sur »; OK sets the selected row's command.
fn specify_dialog(ctx: &egui::Context, e: &mut Edit) {
    let Some(mut pick) = e.specify else { return };
    let mut ok = None;
    let shut = wpf::dialog(
        ctx,
        "specify_fm_command",
        t("Specify FileMaker Command"),
        [460.0, 400.0],
        |ui| {
            let o = wpf::origin(ui);
            wpf::text(ui, o, 12.0, 10.0, t("Command"), INK);
            wpf::text(ui, o, 250.0, 10.0, t("Normally Appears On"), INK);
            wpf::list_box(ui, at(o, [12.0, 28.0, 436.0, 320.0]), rgb(0xB7D9ED));
            let r = at(o, [14.0, 30.0, 432.0, 316.0]);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            egui::ScrollArea::vertical()
                .id_salt("cm_commands")
                .auto_shrink(false)
                .show(&mut child, |ui| {
                    egui::Grid::new("cm_command_grid")
                        .num_columns(2)
                        .min_col_width(220.0)
                        .show(ui, |ui| {
                            for (id, name, _) in mn::STANDARD_COMMANDS {
                                let text =
                                    egui::RichText::new(name.replace('&', "")).color(ROW_INK);
                                if ui.selectable_label(pick == Some(id), text).clicked() {
                                    pick = Some(id);
                                }
                                ui.label(egui::RichText::new(appears_on(id)).color(ROW_INK));
                                ui.end_row();
                            }
                        });
                });
            ok = ok_cancel_enabled(ui, o, 276.0, 364.0, pick.is_some());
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

/// « Sélectionner un menu »: the standard menus as `[Name]`, then the
/// custom menus (§2.1); OK appends the one picked to the set.
fn pick_menu_dialog(ctx: &egui::Context, names: &[(u32, String)], s: &mut SetEdit) {
    let Some(mut pick) = s.pick else { return };
    let mut ok = None;
    let shut = wpf::dialog(
        ctx,
        "select_a_menu",
        t("Select a Menu"),
        [320.0, 400.0],
        |ui| {
            let o = wpf::origin(ui);
            wpf::list_box(ui, at(o, [12.0, 12.0, 296.0, 336.0]), rgb(0xB7D9ED));
            let r = at(o, [14.0, 14.0, 292.0, 332.0]);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            egui::ScrollArea::vertical()
                .id_salt("cm_pick_menu")
                .auto_shrink(false)
                .show(&mut child, |ui| {
                    for (id, name) in names {
                        let text = egui::RichText::new(name).color(ROW_INK);
                        if ui.selectable_label(pick == Some(*id), text).clicked() {
                            pick = Some(*id);
                        }
                    }
                });
            ok = ok_cancel_enabled(ui, o, 136.0, 364.0, pick.is_some());
        },
    );
    s.pick = Some(pick);
    match ok.or(shut.then_some(false)) {
        Some(true) => {
            s.pick = None;
            if let Some(id) = pick {
                s.menus.push(id);
                s.sel = Some(s.menus.len() - 1);
            }
        }
        Some(false) => s.pick = None,
        None => {}
    }
}

/// OK and *Annuler* from `(x, y)`: `Some(true)` for OK.
fn ok_cancel(ui: &egui::Ui, o: egui::Pos2, x: f32, y: f32) -> Option<bool> {
    ok_cancel_enabled(ui, o, x, y, true)
}

fn ok_cancel_enabled(ui: &egui::Ui, o: egui::Pos2, x: f32, y: f32, on: bool) -> Option<bool> {
    if wpf::button(ui, at(o, [x, y, 80.0, 22.0]), "OK", on, true).clicked() {
        return Some(true);
    }
    let cancel = wpf::button(
        ui,
        at(o, [x + 92.0, y, 80.0, 22.0]),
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

fn fill_selected(ui: &egui::Ui, r: egui::Rect) {
    ui.painter().rect_filled(r, 0.0, rgb(0xDFF5FF));
    ui.painter()
        .rect_stroke(r, 0.0, Stroke::new(1.0, rgb(0x98DDFB)), Inside);
}

#[derive(Clone, Copy)]
enum Click {
    Ok,
    Edit,
    /// *Menus par défaut du fichier* changed to this set.
    Default(u32),
}

/// The two tabs, *Menus par défaut du fichier* and OK.
fn main_page(ui: &mut egui::Ui, dlg: &mut Dialog) -> Option<Click> {
    let o = wpf::origin(ui);
    let labels = [t("Custom Menu Sets"), t("Custom Menus")];
    let page = at(o, [8.0, 30.0, 544.0, 290.0]);
    wpf::tab_captions(ui, o, 10.0, 8.0, &labels, dlg.tab);
    if let Some(i) = wpf::tabs(ui, o, 10.0, 8.0, &labels, dlg.tab, page) {
        dlg.tab = i;
    }
    let mut click = if dlg.tab == 0 {
        sets_tab(ui, o, dlg);
        None
    } else {
        list(ui, o, dlg)
    };
    if let Some(e) = &dlg.error {
        wpf::text(ui, o, 12.0, 300.0, e, rgb(0xC00000));
    }
    wpf::text(
        ui,
        o,
        12.0,
        336.0,
        t("Default menu set for this file:"),
        INK,
    );
    let names: Vec<(u32, &str, bool)> = dlg
        .sets
        .iter()
        .map(|s| (s.0, s.1.as_str(), s.0 == dlg.default_set))
        .collect();
    let current = names
        .iter()
        .find(|n| n.2)
        .map_or(String::new(), |n| n.1.to_string());
    let r = at(o, [220.0, 332.0, 230.0, 22.0]);
    if let Some(set) = wpf::combo(ui, r, "cm_default_set", &current, true, &names)
        && set != dlg.default_set
    {
        click = Some(Click::Default(set));
    }
    if wpf::button(ui, at(o, [462.0, 368.0, 90.0, 22.0]), "OK", true, true).clicked() {
        click = Some(Click::Ok);
    }
    click
}

/// The *Jeux de menus personnalisés* tab (§2.1).
fn sets_tab(ui: &mut egui::Ui, o: egui::Pos2, dlg: &mut Dialog) {
    wpf::text(ui, o, 20.0, 40.0, t("View by: creation order"), INK);
    wpf::list_box(ui, at(o, [20.0, 60.0, 520.0, 220.0]), rgb(0xB7D9ED));
    for (x, title) in [(24.0, t("Menu Set Name")), (220.0, t("Menus/Comments"))] {
        wpf::text(ui, o, x, 64.0, title, INK);
    }
    for (i, (id, name, comment)) in dlg.sets.iter().enumerate() {
        let y = 84.0 + 20.0 * i as f32;
        if y > 260.0 {
            break;
        }
        let rr = at(o, [22.0, y, 516.0, 20.0]);
        if dlg.set_selected == Some(*id) {
            fill_selected(ui, rr);
        }
        let hits = [
            wpf::row(ui, rr, ("set", id)),
            wpf::cell(
                ui,
                at(o, [24.0, y + 2.0, 190.0, 15.0]),
                190.0,
                name,
                ROW_INK,
            ),
            wpf::cell(
                ui,
                at(o, [220.0, y + 2.0, 310.0, 15.0]),
                310.0,
                comment,
                ROW_INK,
            ),
        ];
        if hits.iter().any(|h| h.clicked()) {
            dlg.set_selected = Some(*id);
        }
    }
    let b =
        |x: f32, s: &str, on: bool| wpf::button(ui, at(o, [x, 286.0, 90.0, 22.0]), s, on, false);
    if b(20.0, t("Create…"), true).clicked() {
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
    let custom = dlg.set_selected.filter(|&s| s > mn::STANDARD_SET);
    if b(118.0, t("Edit…"), custom.is_some()).clicked()
        && let Some(id) = custom
        && let Some(d) = dlg.doc_set(id)
    {
        dlg.error = None;
        dlg.set_edit = Some(d);
    }
    // No rule in SCH-08 for what these write.
    b(216.0, t("Duplicate"), false);
    b(314.0, t("Delete"), false);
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

/// The *Menus personnalisés* tab: the list, *Créer…*, *Modifier…*.
fn list(ui: &mut egui::Ui, o: egui::Pos2, dlg: &mut Dialog) -> Option<Click> {
    wpf::list_box(ui, at(o, [20.0, 40.0, 520.0, 240.0]), rgb(0xB7D9ED));
    for (x, title) in [(24.0, t("Menu Name")), (220.0, t("Display Title"))] {
        wpf::text(ui, o, x, 44.0, title, INK);
    }
    for (i, (id, name, title)) in dlg.menus.iter().enumerate() {
        let y = 64.0 + 20.0 * i as f32;
        if y > 260.0 {
            break;
        }
        let rr = at(o, [22.0, y, 516.0, 20.0]);
        if dlg.selected == Some(*id) {
            fill_selected(ui, rr);
        }
        let hits = [
            wpf::row(ui, rr, id),
            wpf::cell(
                ui,
                at(o, [24.0, y + 2.0, 190.0, 15.0]),
                190.0,
                name,
                ROW_INK,
            ),
            wpf::cell(
                ui,
                at(o, [220.0, y + 2.0, 310.0, 15.0]),
                310.0,
                title,
                ROW_INK,
            ),
        ];
        if hits.iter().any(|h| h.clicked()) {
            dlg.selected = Some(*id);
        }
    }
    let b =
        |x: f32, s: &str, on: bool| wpf::button(ui, at(o, [x, 286.0, 90.0, 22.0]), s, on, false);
    if b(20.0, t("Create…"), true).clicked() {
        dlg.error = None;
        dlg.create = Some(Create {
            standard: true,
            pick: 0,
        });
    }
    let sel = dlg
        .selected
        .is_some_and(|s| dlg.menus.iter().any(|m| m.0 == s));
    b(118.0, t("Edit…"), sel).clicked().then_some(Click::Edit)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn dlg(h: &Harness<'_, App>) -> Dialog {
        h.ctx.data(|m| m.get_temp::<Dialog>(dialog_id())).unwrap()
    }

    fn put(h: &mut Harness<'_, App>, d: Dialog) {
        h.ctx.data_mut(|m| m.insert_temp(dialog_id(), d));
        h.run_steps(2);
    }

    fn click_last(h: &mut Harness<'_, App>, label: &str) {
        h.get_all_by_label(label).last().unwrap().click();
        h.run_steps(2);
    }

    fn opened() -> Harness<'static, App> {
        let mut app = App::default();
        app.open("cm".into(), fmp12::schema_edit::new_file("cm").unwrap());
        let mut h = crate::ui_tests::harness_for(app);
        h.run_steps(2);
        let ctx = h.ctx.clone();
        h.state_mut().open_custom_menus(&ctx);
        h.run_steps(2);
        h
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
        let d = h.state().doc.as_ref().unwrap();
        let m = mn::read_menus(d.file.bytes()).unwrap().remove(&25).unwrap();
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
        h.get_by_label(t("Separator")).click();
        h.run_steps(2);
        // Item 3: *Copier* from *Spécifier une commande FileMaker*.
        let mut d = dlg(&h);
        d.edit.as_mut().unwrap().sel = Some(2);
        put(&mut h, d);
        h.get_by_label(t("Specify…")).click();
        h.run_steps(2);
        h.get_by_label("Copier").click();
        h.run_steps(2);
        click_last(&mut h, "OK");
        let e = dlg(&h).edit.unwrap();
        assert!(e.specify.is_none());
        assert_eq!(e.labels(), ["It1", "-", "Copier    Ctrl+C"]);
        click_last(&mut h, "OK");
        assert!(dlg(&h).edit.is_none(), "{:?}", dlg(&h).error);
        let bytes = h.state().doc.as_ref().unwrap().file.bytes().to_vec();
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
            click_last(&mut h, "OK");
        }
        assert_eq!(dlg(&h).set_edit.unwrap().menus, [25, 3]);
        click_last(&mut h, "OK");
        let d = dlg(&h);
        assert!(d.set_edit.is_none(), "{:?}", d.error);
        assert_eq!(d.set_selected, Some(2));
        let bytes = h.state().doc.as_ref().unwrap().file.bytes().to_vec();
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
            .write_file(|b| mn::write_default_set(b, 2, Default::default()))
            .unwrap();
        let bytes = h.state().doc.as_ref().unwrap().file.bytes().to_vec();
        assert_eq!(mn::read_default_set(&bytes).unwrap(), 2);
        // *Modifier…* reopens the set with its menus.
        h.get_by_label(t("Edit…")).click();
        h.run_steps(2);
        let s = dlg(&h).set_edit.expect("the set editor");
        assert_eq!((s.id, s.menus), (Some(2), vec![25, 3]));
    }
}
