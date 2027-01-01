//! Edit › Preferences… (FileMaker's « Réglages… »): interface language,
//! user name (`Get ( UserName )`), layout units, the light or dark theme,
//! recent files and their number. Kept on desktop in a small text file
//! (`%APPDATA%\BaseCraft\preferences.txt`, `~/.config/basecraft/…`, or
//! `BASECRAFT_CONFIG`); in the browser for the session only. The dialog
//! is FileMaker's WPF « Réglages » as measured (VIS-10, `wpf.rs`).
//!
//! APP-03: the five tabs hold the spec's settings with its defaults
//! ([`TABLE`] for those kept in [`Prefs::extra`]), applied on OK, dropped
//! on Cancel. BaseCraft keeps its own file (`key=value` lines, not the
//! registry); as there, a setting is written once changed and a missing
//! one is its default. Effects: the recent files list and its size,
//! drag and drop, the user name, the language, the default fields of new
//! files (their file option bit `8000`, APP-02), automatic layout saves
//! (the VIS-58 check box's setting), the file opened at startup. The
//! others are stored only (§5: their effects were not observed).
//! BaseCraft's own: the layout units, the theme, « Same as system » for
//! the language, the dictionary, favourites, `in_place_saves` (STO-05).
//! APP-03 v1.1 §2.7: the English labels of « Font smoothing style » and
//! of the Schema tab are the Claris help's; the smoothing choices keep
//! BaseCraft's own English (🔸 not in the help).

use std::cell::RefCell;
use std::collections::BTreeMap;

use eframe::egui;

use crate::{App, i18n, wpf};

pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Preferences…" => "Réglages…",
        "Preferences" => "Réglages",
        "General" => "Général",
        "Schema" => "Schéma",
        "Memory" => "Mémoire",
        "Plug-ins" => "Plug-ins",
        "Permitted" => "Autorisés",
        "User interface options" => "Options d'interface utilisateur",
        "Recent files count" => "Nombre de fichiers récents",
        "Use Manage Database dialog to create files" => {
            "Util. boîte dial. Gérer la base de données pour créer fichiers"
        }
        "Reset dialog sizes and positions:" => {
            "Rétablir la taille et l'emplacement des boîtes de dialogue :"
        }
        "Reset" => "Rétablir",
        "User name" => "Utilisateur",
        "Font smoothing style:" => "Style de lissage de police :",
        "Always lock layout tools" => "Verrouiller systématiquement les outils de modèle",
        "Save layout changes automatically (do not ask)" => {
            "Enregistrer automatiquement les modifications de modèle (sans confirmation)"
        }
        "Update layouts when the schema changes" => {
            "Mettre à jour le modèle en cas de modification du schéma"
        }
        "Add newly defined fields to current layout" => {
            "Ajouter toutes les nouvelles rubriques au modèle actif"
        }
        "Save layout view changes as the default for all users:" => {
            "Enregistrer les modifications de la vue du modèle en tant que vue par défaut pour tous les utilisateurs :"
        }
        "Ask" => "Demander",
        "Yes" => "Oui",
        "No" => "Non",
        "Add default fields to newly defined tables in new files" => {
            "Ajouter des rubriques par défaut aux tables nouvellement définis dans les nouveaux fichiers"
        }
        "File cache settings" => "Paramètres de cache de fichier",
        "Set cache to:" => "Fixer le cache à :",
        "Cache size" => "Taille du cache",
        "MB" => "Mo",
        "The cache is always on. The current size is" => {
            "Mémoire cache activée en permanence. La taille actuelle est de"
        }
        "(or as needed)" => "(ou si nécessaire)",
        "Enabled plug-ins" => "Plug-ins activés",
        "Select an item to see its description. Click a check box to enable it." => {
            "Sélectionnez un élément pour en obtenir la description. Cliquez sur une case à cocher pour l'activer."
        }
        "Configure..." => "Configurer...",
        "Show Plug-ins Folder" => "Afficher le dossier plug-in",
        "The default size is 128 MB." => "La taille par défaut est de 128 Mo.",
        "Save cache contents:" => "Enregistrer le contenu du cache :",
        "During idle time" => "Lorsque l'ordinateur est inactif",
        "Every" => "Toutes les",
        "10 minutes" => "10 minutes",
        "15 minutes" => "15 minutes",
        "30 minutes" => "30 minutes",
        "1 hour" => "1 heure",
        "Allow solutions to install files" => "Autoriser les solutions à installer des fichiers",
        "Host address or plug-in" => "Adresse de l'hôte ou plug-in",
        "Message" => "Message",
        "Clear All" => "Tout effacer",
        "Warn me before an fmp URL opens a file" => {
            "M'avertir avant qu'une URL fmp n'ouvre un fichier"
        }
        "Light smoothing" => "Lisse, léger",
        "Darker smoothing" => "Plus foncé",
        "Dark smoothing" => "Foncé",
        "Delete temporary cache files:" => "Supprimer les fichiers temporaires du cache :",
        "Delete" => "Supprimer",
        "Notify me when an update is available" => {
            "M'avertir lorsqu'une mise à jour est disponible"
        }
        "Notify me when a major upgrade is available" => {
            "M'avertir lorsqu'une mise à niveau majeure est disponible"
        }
        "Notify me when a new version is available" => {
            "M'avertir lorsqu'une nouvelle version est disponible"
        }
        "Show product announcements in the Launch Center" => {
            "Afficher les annonces de produits dans la fenêtre Accueil"
        }
        "Use advanced tools" => "Utiliser les outils avancés",
        "Open file at startup" => "Ouvrir fichier au démarrage",
        "Startup file path" => "Chemin du fichier au démarrage",
        "Browse..." => "Parcourir...",
        "HTTPS tunneling" => "Tunnellisation HTTPS",
        "User name:" => "Utilisateur :",
        "User interface language:" => "Langue de l'interface utilisateur :",
        "System" => "Système",
        "Same as system" => "Comme le système",
        "Recent files list:" => "Liste des fichiers récents :",
        "Allow drag and drop" => "Autoriser Glisser-déposer",
        "Ruler units:" => "Unités de la règle :",
        "Points" => "Points",
        "Inches" => "Pouces",
        "Centimeters" => "Centimètres",
        "Theme:" => "Thème :",
        "Light" => "Clair",
        "Dark" => "Sombre",
        "OK" => "OK",
        "Cancel" => "Annuler",
        _ => key,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Units {
    #[default]
    Points,
    Inches,
    Centimeters,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    /// `None`: the system's language; `Some(true)`: French.
    pub french: Option<bool>,
    /// `Get ( UserName )`; empty: the system account's name.
    pub user: String,
    pub units: Units,
    /// `None`: the system's; `Some(true)`: dark.
    pub dark: Option<bool>,
    pub drag_drop: bool,
    pub recent_max: usize,
    /// Most recent first.
    pub recent: Vec<String>,
    /// Launch Center › Favorites (paths).
    pub favorites: Vec<String>,
    /// Edit › Spelling › Select Dictionaries: the main dictionary, a word
    /// list file (empty: none installed).
    pub dictionary: String,
    /// Folders outside a file's own where the user agreed that it keeps
    /// container files: the file, a tab, the folder.
    pub container_folders: Vec<String>,
    /// Other settings by key (`name=value` lines), kept as written.
    pub extra: BTreeMap<String, String>,
}

/// APP-03's preferences kept in [`Prefs::extra`]: key, default (§2.2–2.5,
/// the values seen), FileMaker's registry value in the comment. A missing
/// key is its default; a key is written once it has been changed (§2.6).
/// The others are [`Prefs`]' own fields: `Drag and Drop Text`
/// ([`Prefs::drag_drop`]), `Recent Files Max` ([`Prefs::recent_max`]),
/// *Utilisateur* ([`Prefs::user`]), `Language` ([`Prefs::french`]).
const TABLE: &[(&str, &str)] = &[
    // General.
    ("show_recent", "true"),    // Show Recent Files
    ("manage_db_new", "true"),  // Use Manage Database dialog to create new files
    ("smoothing", "dark"),      // Font Smoothing: darker, dark, light
    ("update_notice", "true"),  // Hide Update Notification Dialog (inverted)
    ("upgrade_notice", "true"), // Notify Major Upgrade
    ("version_notice", "true"), // Hide New Version Notification Dialog (inverted)
    ("announcements", "true"),  // Show Product Announcements
    ("advanced_tools", "true"), // Use Advanced Tools (🔸 default)
    ("open_at_start", "false"), // UseInitialfile
    ("start_file", ""),         // Initialfile
    ("https_tunnel", "false"),  // Use HTTP protocol
    // Layout.
    ("lock_tools", "false"),            // Lock Tools
    ("save_layouts_silently", "false"), // Automatically Save Layout
    ("update_layout", "true"),          // No Auto Update (inverted)
    ("add_fields_to_layout", "true"),   // Add Fields to Layout
    ("view_changes", "ask"),            // Default View Changes: ask, yes, no
    ("default_fields", "true"),         // Add default fields to newly defined tables in new files
    // Memory.
    ("cache_mb", "128"),    // Cache Size (KB in the registry)
    ("save_cache", "idle"), // Save Changes: idle, or the minutes (10, 15, 30, 60)
    // Plug-ins, Permitted.
    ("install_plugins", "true"), // Allow To Install Plugins
    ("warn_fmp_url", "false"),   // Warn me before an fmp URL opens a file
];

impl Prefs {
    /// Setting `key` of [`Prefs::extra`], else its [`TABLE`] default
    /// (BaseCraft's own settings: empty).
    pub fn value(&self, key: &str) -> &str {
        self.extra
            .get(key)
            .map(String::as_str)
            .or_else(|| TABLE.iter().find(|(k, _)| *k == key).map(|(_, v)| *v))
            .unwrap_or("")
    }

    /// [`Prefs::value`] as a check box.
    pub fn flag(&self, key: &str) -> bool {
        self.value(key) == "true"
    }
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            french: None,
            user: String::new(),
            units: Units::Points,
            dark: Some(false),
            drag_drop: true,
            recent_max: 10,
            recent: Vec::new(),
            favorites: Vec::new(),
            dictionary: String::new(),
            container_folders: Vec::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl Prefs {
    fn to_text(&self) -> String {
        let mut s = String::new();
        let opt = |b: Option<bool>, yes: &str, no: &str| match b {
            None => "system".to_string(),
            Some(true) => yes.into(),
            Some(false) => no.into(),
        };
        s += &format!("language={}\n", opt(self.french, "fr", "en"));
        s += &format!("user={}\n", self.user);
        let u = match self.units {
            Units::Points => "pt",
            Units::Inches => "in",
            Units::Centimeters => "cm",
        };
        s += &format!("units={u}\n");
        s += &format!("theme={}\n", opt(self.dark, "dark", "light"));
        s += &format!("drag_drop={}\n", self.drag_drop);
        s += &format!("recent_max={}\n", self.recent_max);
        for r in &self.recent {
            s += &format!("recent={r}\n");
        }
        for r in &self.favorites {
            s += &format!("favorite={r}\n");
        }
        if !self.dictionary.is_empty() {
            s += &format!("dictionary={}\n", self.dictionary);
        }
        for r in &self.container_folders {
            s += &format!("container_folder={r}\n");
        }
        for (k, v) in &self.extra {
            s += &format!("{k}={v}\n");
        }
        s
    }

    fn from_text(text: &str) -> Prefs {
        let mut p = Prefs::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                "language" => p.french = (v != "system").then_some(v == "fr"),
                "user" => p.user = v.to_string(),
                "units" => {
                    p.units = match v {
                        "in" => Units::Inches,
                        "cm" => Units::Centimeters,
                        _ => Units::Points,
                    }
                }
                "theme" => p.dark = (v != "system").then_some(v == "dark"),
                "drag_drop" => p.drag_drop = v != "false",
                "recent_max" => p.recent_max = v.parse().unwrap_or(10),
                "recent" => p.recent.push(v.to_string()),
                "favorite" => p.favorites.push(v.to_string()),
                "dictionary" => p.dictionary = v.to_string(),
                "container_folder" => p.container_folders.push(v.to_string()),
                _ => {
                    p.extra.insert(k.into(), v.into());
                }
            }
        }
        p
    }
}

thread_local! {
    static PREFS: RefCell<Option<Prefs>> = const { RefCell::new(None) };
}

/// The settings file (none in the tests and the browser).
fn path() -> Option<std::path::PathBuf> {
    if cfg!(test) || cfg!(target_arch = "wasm32") {
        return None;
    }
    if let Some(p) = std::env::var_os("BASECRAFT_CONFIG") {
        return Some(p.into());
    }
    let dir = std::env::var_os("APPDATA")
        .map(|d| std::path::PathBuf::from(d).join("BaseCraft"))
        .or_else(|| {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(std::path::PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config"))
                })
                .map(|d| d.join("basecraft"))
        })?;
    Some(dir.join("preferences.txt"))
}

/// BaseCraft's settings folder (also the web viewers' cookies and cache).
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub fn dir() -> Option<std::path::PathBuf> {
    path()?.parent().map(Into::into)
}

/// The preferences (read from the settings file the first time).
pub fn get() -> Prefs {
    PREFS.with(|p| {
        p.borrow_mut()
            .get_or_insert_with(|| {
                let prefs = path()
                    .and_then(|f| std::fs::read_to_string(f).ok())
                    .map(|s| Prefs::from_text(&s))
                    .unwrap_or_default();
                apply(&prefs);
                prefs
            })
            .clone()
    })
}

/// APP-13 v1.1 §2.4: View › Inspectors' floating windows, open or closed
/// across restarts (kept by the application, not in the file).
pub const NEW_INSPECTOR: &str = "new_inspector";
pub const A11Y_INSPECTOR: &str = "accessibility_inspector";

/// LAY-14 v1.3 §2.9: Layout mode's *Sauts de page*, *Règles*, *Afficher
/// la grille*, kept across restarts.
pub const LAYOUT_VIEW: [&str; 3] = ["layout_page_breaks", "layout_rulers", "layout_grid"];
/// VIS-02 §2: Layout mode's panes, kept too: whether the Objects pane and
/// the Inspector are hidden (1), the tab of each.
pub const LAYOUT_PANES: &str = "layout_panes";
/// APP-15 v1.2 §2.6.1: Browse mode's *Affichage › Règle*.
pub const BROWSE_RULER: &str = "browse_ruler";

/// Sets check box `key` of [`Prefs::extra`] and writes the settings file.
pub fn set_flag(key: &str, on: bool) {
    let mut p = get();
    if p.flag(key) != on {
        p.extra.insert(key.into(), on.to_string());
        set(p);
    }
}

/// Sets [`LAYOUT_PANES`] and writes the settings file (nothing to apply).
pub fn set_panes(text: String) {
    let mut p = get();
    p.extra.insert(LAYOUT_PANES.into(), text);
    if let Some(f) = path() {
        write(&f, &p);
    }
    PREFS.with(|x| *x.borrow_mut() = Some(p));
}

/// Whether the open file is saved in place, page by page, as FileMaker
/// does (STO-05, `fmstore::session`). On by default, like FileMaker (no
/// journal: a crash in the middle of a commit can leave it half written,
/// v1.1 §2.4.1). `in_place_saves=false` in the settings file turns it
/// off: each save then writes a whole new file and swaps it in.
#[cfg(not(target_arch = "wasm32"))]
pub fn in_place_saves() -> bool {
    get().value("in_place_saves") != "false"
}

/// Changes the preferences: applied at once and written to the settings file.
pub fn set(prefs: Prefs) {
    apply(&prefs);
    if let Some(f) = path() {
        write(&f, &prefs);
    }
    PREFS.with(|p| *p.borrow_mut() = Some(prefs));
}

fn write(file: &std::path::Path, prefs: &Prefs) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, prefs.to_text());
}

/// Keeps `key` of [`Prefs::extra`] in the settings file, without the user
/// asking for it: the file's other settings stay as they are now, since
/// another BaseCraft may have changed them.
#[cfg(not(target_arch = "wasm32"))]
pub fn keep(key: &str, value: &str) {
    let mut p = get();
    p.extra.insert(key.into(), value.into());
    PREFS.set(Some(p));
    if let Some(f) = path() {
        keep_in(&f, key, value);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn keep_in(file: &std::path::Path, key: &str, value: &str) {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        // Not to be read: not to be replaced.
        Err(_) => return,
    };
    let mut p = Prefs::from_text(&text);
    p.extra.insert(key.into(), value.into());
    write(file, &p);
}

fn apply(p: &Prefs) {
    i18n::set_french(p.french);
    calc::functions::set_application_language(if i18n::french() { "French" } else { "English" });
    let user = p.user.trim();
    calc::functions::set_user_name((!user.is_empty()).then(|| user.to_string()));
}

/// Light or dark visuals, as the preferences say.
pub fn visuals(ctx: &egui::Context) {
    let dark = get()
        .dark
        .unwrap_or_else(|| ctx.system_theme() == Some(egui::Theme::Dark));
    ctx.set_visuals(if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    });
}

/// Layout units: points per unit and the unit's suffix.
pub fn unit() -> (f64, &'static str) {
    match get().units {
        Units::Points => (1.0, " pt"),
        Units::Inches => (72.0, " in"),
        Units::Centimeters => (72.0 / 2.54, " cm"),
    }
}

/// The recent files shown (File › Open Recent, the Launch Center): none
/// while « Liste des fichiers récents » is off (APP-03 §2.2); the list is
/// kept.
pub fn recent() -> Vec<String> {
    let p = get();
    if p.flag("show_recent") {
        p.recent
    } else {
        Vec::new()
    }
}

/// A new file with table `table`: « Ajouter des rubriques par défaut aux
/// tables nouvellement définis dans les nouveaux fichiers » (APP-03 §2.3)
/// becomes its file option bit `8000` (APP-02 §2.2), which Manage
/// Database's *Créer* follows.
pub fn new_file(table: &str) -> Result<Vec<u8>, String> {
    let mut b = fmp12::schema_edit::new_file(table).map_err(|e| e.to_string())?;
    if !get().flag("default_fields")
        && let Some(mut o) = fmp12::triggers::file_options(&b).map_err(|e| e.to_string())?
    {
        o.flags.default_fields = false;
        let lay = fmstore::update::Layout::default();
        fmstore::file_options::write_file_options(&mut b, &o, lay).map_err(|e| format!("{e:?}"))?;
    }
    Ok(b)
}

/// File › Open Recent: a file opened (most recent first).
#[cfg(not(target_arch = "wasm32"))]
pub fn add_recent(p: &std::path::Path) {
    let mut prefs = get();
    let s = p.to_string_lossy().into_owned();
    prefs.recent.retain(|r| *r != s);
    prefs.recent.insert(0, s);
    prefs.recent.truncate(prefs.recent_max);
    set(prefs);
}

impl App {
    /// The Preferences dialog: OK applies and saves, Cancel drops.
    pub fn prefs_dialog(&mut self, ctx: &egui::Context) {
        use crate::chrome::rgb;
        use wpf::{INK, at};
        let Some(p) = self.prefs.as_mut() else { return };
        let mut done = None;
        let tab_id = egui::Id::NULL.with("prefs_tab");
        let mut tab = ctx.data(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0);
        // VIS-10: a 719 × 531 px client area.
        let shut = wpf::dialog(ctx, "preferences", t("Preferences"), [719.0, 531.0], |ui| {
            let o = wpf::origin(ui);
            let names = [
                t("General"),
                t("Schema"),
                t("Memory"),
                t("Plug-ins"),
                t("Permitted"),
            ];
            let page = at(o, [11.0, 61.0, 699.0, 454.0]);
            wpf::tab_captions(ui, o, 13.0, 41.0, &names, tab);
            if let Some(i) = wpf::tabs(ui, o, 13.0, 41.0, &names, tab, page) {
                tab = i;
            }
            // A check box kept in `extra`; a sub-option is greyed while
            // its option is off (§2.2, §2.3).
            let flag = |ui: &egui::Ui, p: &mut Prefs, y: f32, key: &str, label, x| {
                let mut on = p.flag(key);
                let enabled = match key {
                    "upgrade_notice" => p.flag("update_notice"),
                    "add_fields_to_layout" => p.flag("update_layout"),
                    _ => true,
                };
                if wpf::check(ui, o, x, y, label, &mut on, enabled).clicked() {
                    p.extra.insert(key.into(), on.to_string());
                }
                on
            };
            match tab {
                0 => {
                    // The group box: its title on its border.
                    let pt = ui.painter();
                    let frame = at(o, [24.0, 84.0, 674.0, 419.0]);
                    let line = egui::Stroke::new(1.0, rgb(0xD5DFE5));
                    pt.rect_stroke(frame, 0.0, line, egui::StrokeKind::Inside);
                    let title = t("User interface options");
                    let w = wpf::width(ui, title);
                    pt.rect_filled(
                        at(o, [31.0, 77.0, w + 4.0, 15.0]),
                        0.0,
                        egui::Color32::WHITE,
                    );
                    wpf::text(ui, o, 33.0, 77.0, title, INK);
                    wpf::check(
                        ui,
                        o,
                        33.0,
                        94.0,
                        t("Allow drag and drop"),
                        &mut p.drag_drop,
                        true,
                    );
                    // `Show Recent Files` and `Recent Files Max` (§2.2).
                    let recent = flag(ui, p, 115.0, "show_recent", t("Recent files list:"), 33.0);
                    let mut n = p.recent_max.to_string();
                    let r = at(o, [209.0, 111.0, 30.0, 22.0]);
                    wpf::text_box(ui, r, &mut n, t("Recent files count"), recent);
                    if let Ok(n) = n.trim().parse::<usize>() {
                        p.recent_max = n.min(30);
                    }
                    let label = t("Use Manage Database dialog to create files");
                    flag(ui, p, 138.0, "manage_db_new", label, 33.0);
                    wpf::text(
                        ui,
                        o,
                        33.0,
                        162.0,
                        t("Reset dialog sizes and positions:"),
                        INK,
                    );
                    if wpf::button(
                        ui,
                        at(o, [360.0, 158.0, 78.0, 22.0]),
                        t("Reset"),
                        true,
                        false,
                    )
                    .clicked()
                    {
                        ui.ctx().memory_mut(|m| m.reset_areas());
                    }
                    wpf::text(ui, o, 35.0, 192.0, t("User name:"), INK);
                    let r = at(o, [106.0, 188.0, 534.0, 22.0]);
                    wpf::text_box(ui, r, &mut p.user, t("User name"), true);
                    // VIS-10 §2: the session's name while none is set; grey,
                    // and not stored.
                    if p.user.is_empty() && get().user.trim().is_empty() {
                        let name = calc::functions::user_name();
                        wpf::caption(ui, o, 110.0, 192.0, &name, wpf::INK_OFF);
                    }
                    wpf::text(ui, o, 35.0, 223.0, t("User interface language:"), INK);
                    let langs = [
                        (None, t("Same as system")),
                        (Some(false), "English"),
                        (Some(true), "Français"),
                    ];
                    let cur = langs.iter().find(|l| l.0 == p.french).map_or("", |l| l.1);
                    let items: Vec<_> = langs.iter().map(|&(v, n)| (v, n, v == p.french)).collect();
                    let r = at(o, [232.0, 219.0, 206.0, 21.0]);
                    if let Some(v) = wpf::combo(ui, r, "prefs_language", cur, true, &items) {
                        p.french = v;
                    }
                    wpf::text(ui, o, 35.0, 252.0, t("Font smoothing style:"), INK);
                    // §2.2's choices, in its order.
                    let styles = [
                        ("darker", t("Darker smoothing")),
                        ("dark", t("Dark smoothing")),
                        ("light", t("Light smoothing")),
                    ];
                    let now = p.value("smoothing").to_string();
                    let now = now.as_str();
                    let cur = styles.iter().find(|s| s.0 == now).map_or("", |s| s.1);
                    let items: Vec<_> = styles.iter().map(|&(v, n)| (v, n, v == now)).collect();
                    let r = at(o, [232.0, 248.0, 206.0, 21.0]);
                    if let Some(v) = wpf::combo(ui, r, "prefs_smoothing", cur, true, &items) {
                        p.extra.insert("smoothing".into(), v.into());
                    }
                    wpf::text(ui, o, 33.0, 279.0, t("Delete temporary cache files:"), INK);
                    // ponytail: BaseCraft keeps no temporary cache files yet.
                    wpf::button(
                        ui,
                        at(o, [293.0, 275.0, 78.0, 22.0]),
                        t("Delete"),
                        true,
                        false,
                    );
                    for (y, key, label, x) in [
                        (
                            305.0,
                            "update_notice",
                            "Notify me when an update is available",
                            33.0,
                        ),
                        (
                            328.0,
                            "upgrade_notice",
                            "Notify me when a major upgrade is available",
                            54.0,
                        ),
                        (
                            351.0,
                            "version_notice",
                            "Notify me when a new version is available",
                            33.0,
                        ),
                        (
                            374.0,
                            "announcements",
                            "Show product announcements in the Launch Center",
                            33.0,
                        ),
                        (397.0, "advanced_tools", "Use advanced tools", 33.0),
                    ] {
                        flag(ui, p, y, key, t(label), x);
                    }
                    let start = flag(
                        ui,
                        p,
                        421.0,
                        "open_at_start",
                        t("Open file at startup"),
                        33.0,
                    );
                    let mut path = p.value("start_file").to_string();
                    let r = at(o, [53.0, 441.0, 543.0, 22.0]);
                    if wpf::text_box(ui, r, &mut path, t("Startup file path"), start).changed() {
                        p.extra.insert("start_file".into(), path);
                    }
                    let r = at(o, [607.0, 441.0, 78.0, 22.0]);
                    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
                    let browse = wpf::button(ui, r, t("Browse..."), start, false);
                    #[cfg(not(target_arch = "wasm32"))]
                    if browse.clicked()
                        && let Some(f) = rfd::FileDialog::new()
                            .add_filter("FileMaker", &["fmp12"])
                            .pick_file()
                    {
                        p.extra
                            .insert("start_file".into(), f.to_string_lossy().into_owned());
                    }
                    flag(ui, p, 470.0, "https_tunnel", t("HTTPS tunneling"), 33.0);
                }
                1 => {
                    // §2.3: Options de modèle, Options de la base de données.
                    for (y, key, label, x) in [
                        (80.0, "lock_tools", "Always lock layout tools", 33.0),
                        (
                            103.0,
                            "save_layouts_silently",
                            "Save layout changes automatically (do not ask)",
                            33.0,
                        ),
                        (
                            126.0,
                            "update_layout",
                            "Update layouts when the schema changes",
                            33.0,
                        ),
                        (
                            149.0,
                            "add_fields_to_layout",
                            "Add newly defined fields to current layout",
                            54.0,
                        ),
                    ] {
                        flag(ui, p, y, key, t(label), x);
                    }
                    let caption = t("Save layout view changes as the default for all users:");
                    wpf::text(ui, o, 33.0, 176.0, caption, INK);
                    let views = [("ask", t("Ask")), ("yes", t("Yes")), ("no", t("No"))];
                    let now = p.value("view_changes").to_string();
                    let cur = views.iter().find(|v| v.0 == now).map_or("", |v| v.1);
                    let items: Vec<_> = views.iter().map(|&(v, n)| (v, n, v == now)).collect();
                    let r = at(
                        o,
                        [33.0 + wpf::width(ui, caption) + 8.0, 172.0, 120.0, 21.0],
                    );
                    if let Some(v) = wpf::combo(ui, r, "prefs_view_changes", cur, true, &items) {
                        p.extra.insert("view_changes".into(), v.into());
                    }
                    let label = t("Add default fields to newly defined tables in new files");
                    flag(ui, p, 203.0, "default_fields", label, 33.0);
                    // BaseCraft's own: layout units and the theme.
                    wpf::text(ui, o, 33.0, 250.0, t("Ruler units:"), INK);
                    for (i, (u, label)) in [
                        (Units::Points, t("Points")),
                        (Units::Inches, t("Inches")),
                        (Units::Centimeters, t("Centimeters")),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if wpf::radio(
                            ui,
                            o,
                            33.0,
                            271.0 + 20.0 * i as f32,
                            label,
                            p.units == u,
                            true,
                        ) {
                            p.units = u;
                        }
                    }
                    wpf::text(ui, o, 300.0, 250.0, t("Theme:"), INK);
                    for (i, (d, label)) in [
                        (Some(false), t("Light")),
                        (Some(true), t("Dark")),
                        (None, t("System")),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if wpf::radio(
                            ui,
                            o,
                            300.0,
                            271.0 + 20.0 * i as f32,
                            label,
                            p.dark == d,
                            true,
                        ) {
                            p.dark = d;
                        }
                    }
                }
                // §2.4: the file cache (BaseCraft keeps none: stored only).
                2 => {
                    let title = t("File cache settings");
                    wpf::group(
                        ui,
                        o,
                        [24.0, 84.0, 674.0, 150.0],
                        title,
                        egui::Color32::WHITE,
                    );
                    wpf::text(ui, o, 35.0, 110.0, t("Set cache to:"), INK);
                    let mut mb = p.value("cache_mb").to_string();
                    let r = at(o, [160.0, 106.0, 60.0, 22.0]);
                    if wpf::text_box(ui, r, &mut mb, t("Cache size"), true).changed()
                        && let Ok(n) = mb.trim().parse::<u32>()
                    {
                        p.extra.insert("cache_mb".into(), n.max(1).to_string());
                    }
                    wpf::text(ui, o, 226.0, 110.0, t("MB"), INK);
                    let note = t("The cache is always on. The current size is");
                    let note = format!("{note} {} {}.", get().value("cache_mb"), t("MB"));
                    wpf::text(ui, o, 35.0, 132.0, &note, INK);
                    let note = t("The default size is 128 MB.");
                    wpf::text(ui, o, 35.0, 148.0, note, INK);
                    wpf::text(ui, o, 35.0, 168.0, t("Save cache contents:"), INK);
                    let idle = p.value("save_cache") == "idle";
                    if wpf::radio(ui, o, 35.0, 188.0, t("During idle time"), idle, true) {
                        p.extra.insert("save_cache".into(), "idle".into());
                    }
                    let every = t("Every");
                    if wpf::radio(ui, o, 35.0, 210.0, every, !idle, true) && idle {
                        p.extra.insert("save_cache".into(), "10".into());
                    }
                    let mins = [
                        ("10", t("10 minutes")),
                        ("15", t("15 minutes")),
                        ("30", t("30 minutes")),
                        ("60", t("1 hour")),
                    ];
                    let now = if idle {
                        "10".to_string()
                    } else {
                        p.value("save_cache").to_string()
                    };
                    let cur = mins.iter().find(|m| m.0 == now).map_or("", |m| m.1);
                    let items: Vec<_> = mins.iter().map(|&(v, n)| (v, n, v == now)).collect();
                    let x = 60.0 + wpf::width(ui, every) + 4.0;
                    wpf::text(ui, o, x + 116.0, 210.0, t("(or as needed)"), INK);
                    let r = at(o, [x, 206.0, 110.0, 21.0]);
                    if let Some(v) = wpf::combo(ui, r, "prefs_save_cache", cur, !idle, &items) {
                        p.extra.insert("save_cache".into(), v.into());
                    }
                }
                // §2.5: BaseCraft runs no plug-in, the list is empty.
                3 => {
                    wpf::text(ui, o, 24.0, 76.0, t("Enabled plug-ins"), INK);
                    wpf::list_box(ui, at(o, [24.0, 96.0, 674.0, 250.0]), rgb(0x828790));
                    let s =
                        t("Select an item to see its description. Click a check box to enable it.");
                    wpf::para(ui, at(o, [24.0, 356.0, 674.0, 45.0]), s);
                    let r = at(o, [24.0, 412.0, 90.0, 22.0]);
                    wpf::button(ui, r, t("Configure..."), false, false);
                    let r = at(o, [120.0, 412.0, 180.0, 22.0]);
                    wpf::button(ui, r, t("Show Plug-ins Folder"), false, false);
                    let label = t("Allow solutions to install files");
                    flag(ui, p, 448.0, "install_plugins", label, 24.0);
                }
                // §2.5: the host and plug-in list is not kept (empty).
                4 => {
                    wpf::list_box(ui, at(o, [24.0, 80.0, 674.0, 330.0]), rgb(0x828790));
                    let r = at(o, [25.0, 81.0, 336.0, 22.0]);
                    wpf::header_cell(ui, r, t("Host address or plug-in"));
                    wpf::header_cell(ui, at(o, [361.0, 81.0, 336.0, 22.0]), t("Message"));
                    let r = at(o, [24.0, 420.0, 90.0, 22.0]);
                    wpf::button(ui, r, t("Clear All"), false, false);
                    let label = t("Warn me before an fmp URL opens a file");
                    flag(ui, p, 456.0, "warn_fmp_url", label, 24.0);
                }
                _ => {}
            }
            let ok = at(o, [555.0, 530.0, 75.0, 22.0]);
            if wpf::button(ui, ok, t("OK"), true, false).clicked() {
                done = Some(true);
            }
            // The default button's dotted focus rectangle, 2 px inside.
            let f = ok.shrink(2.5);
            let pts = [
                f.left_top(),
                f.right_top(),
                f.right_bottom(),
                f.left_bottom(),
                f.left_top(),
            ];
            ui.painter().extend(egui::Shape::dashed_line(
                &pts,
                egui::Stroke::new(1.0, rgb(0x6E6E6E)),
                1.0,
                1.0,
            ));
            if wpf::button(
                ui,
                at(o, [635.0, 530.0, 75.0, 22.0]),
                t("Cancel"),
                true,
                false,
            )
            .clicked()
            {
                done = Some(false);
            }
        });
        if shut {
            done = Some(false);
        }
        ctx.data_mut(|d| d.insert_temp(tab_id, tab));
        match done {
            Some(true) => {
                if let Some(mut p) = self.prefs.take() {
                    p.recent.truncate(p.recent_max);
                    set(p);
                    visuals(ctx);
                }
            }
            Some(false) => self.prefs = None,
            None => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// What BaseCraft keeps by itself leaves the file's other settings as
    /// another BaseCraft wrote them, and a file it cannot read.
    #[test]
    fn keeping_a_setting_leaves_the_others() {
        let dir = std::env::temp_dir().join(format!("basecraft-keep-{}", std::process::id()));
        let file = dir.join("preferences.txt");
        keep_in(&file, "window", "1");
        assert_eq!(
            Prefs::from_text(&std::fs::read_to_string(&file).unwrap()),
            Prefs {
                extra: [("window".into(), "1".into())].into(),
                ..Default::default()
            }
        );
        let other = Prefs {
            user: "Ada".into(),
            recent: vec!["Plants.fmp12".into()],
            extra: [
                ("later".into(), "yes".into()),
                ("window".into(), "1".into()),
            ]
            .into(),
            ..Default::default()
        };
        std::fs::write(&file, other.to_text()).unwrap();
        keep_in(&file, "window", "2");
        let now = Prefs::from_text(&std::fs::read_to_string(&file).unwrap());
        assert_eq!(now.value("window"), "2");
        assert_eq!((now.user, now.recent), (other.user, other.recent));
        assert_eq!(now.extra["later"], "yes");
        std::fs::write(&file, b"user=\xff\n").unwrap();
        keep_in(&file, "window", "3");
        assert_eq!(std::fs::read(&file).unwrap(), b"user=\xff\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn text_round_trip() {
        let p = Prefs {
            french: Some(true),
            user: "Ada".into(),
            units: Units::Centimeters,
            dark: None,
            drag_drop: false,
            recent_max: 3,
            recent: vec!["C:\\a.fmp12".into(), "/b/c.fmp12".into()],
            favorites: vec!["/d.fmp12".into()],
            dictionary: "C:\\words.txt".into(),
            container_folders: vec!["C:\\a.fmp12\tD:\\files".into()],
            extra: [("https_tunnel".into(), "true".into())].into(),
        };
        assert_eq!(Prefs::from_text(&p.to_text()), p);
        assert_eq!(Prefs::from_text(""), Prefs::default());
    }

    /// APP-03 through the Preferences dialog's OK and Cancel (P01–P09 in
    /// BaseCraft's file: a setting at its default is not written, a
    /// changed one is, §2.6), then the two verified effects: the recent
    /// files list (§2.2) and the default fields of new files (§2.3).
    #[test]
    fn preferences_vectors() {
        #![allow(clippy::unwrap_used)]
        use egui_kittest::kittest::Queryable;
        let fresh = Prefs::default();
        // §2.2–2.5: the values seen, a missing setting being its default.
        for (key, want) in [
            ("show_recent", "true"),
            ("smoothing", "dark"),
            ("advanced_tools", "true"),
            ("open_at_start", "false"),
            ("lock_tools", "false"),
            ("update_layout", "true"),
            ("view_changes", "ask"),
            ("default_fields", "true"),
            ("cache_mb", "128"),
            ("save_cache", "idle"),
            ("install_plugins", "true"),
            ("warn_fmp_url", "false"),
        ] {
            assert_eq!(fresh.value(key), want, "{key}");
        }
        assert!(fresh.drag_drop && fresh.recent_max == 10);
        assert!(!fresh.to_text().contains("lock_tools"), "§2.6");
        let mut h = crate::ui_tests::harness_for(App::default());
        let mut dialog = |change: &dyn Fn(&mut Prefs), button: &'static str| {
            let mut p = get();
            change(&mut p);
            h.state_mut().prefs = Some(p);
            h.run_steps(2);
            h.get_by_label(t(button)).click();
            h.run_steps(2);
            get()
        };
        let set = |k: &'static str, v: &'static str| {
            move |p: &mut Prefs| {
                p.extra.insert(k.into(), v.into());
            }
        };
        let got = dialog(&|p| p.recent_max = 7, "OK");
        assert!(got.to_text().contains("recent_max=7\n"), "P01");
        for (id, key, value) in [
            ("P02", "cache_mb", "256"),
            ("P03", "lock_tools", "true"),
            ("P04", "save_cache", "10"),
            ("P05", "update_layout", "false"),
            ("P06", "smoothing", "light"),
            ("P07", "view_changes", "no"),
            ("P08", "warn_fmp_url", "true"),
        ] {
            let got = dialog(&set(key, value), "OK");
            assert!(got.to_text().contains(&format!("{key}={value}\n")), "{id}");
            assert_eq!(got.value(key), value, "{id}");
        }
        let before = get();
        let got = dialog(&|p| p.recent_max = 3, "Cancel");
        assert_eq!(got, before, "P09");
        // VIS-10 §2: the session's name shown while none is set, not stored.
        let system = calc::functions::user_name();
        let shown = |user: &str| {
            let mut h = crate::ui_tests::harness_for(App::default());
            h.state_mut().prefs = Some(Prefs {
                user: user.into(),
                ..get()
            });
            h.run_steps(2);
            let shown = h.query_by_label(&system).is_some();
            h.get_by_label(t("OK")).click();
            h.run_steps(2);
            (shown, get().user)
        };
        assert_eq!(shown(""), (true, String::new()));
        assert_eq!(shown("Ada"), (false, "Ada".into()));
        shown("");
        // The recent files list: hidden while off, kept.
        set_recent_for_test(vec!["C:\\a.fmp12".into()]);
        assert_eq!(recent().len(), 1);
        dialog(&set("show_recent", "false"), "OK");
        assert!(
            recent().is_empty() && !get().recent.is_empty(),
            "§2.2 recent off"
        );
        // New files: the file option bit `8000` and Create › Blank's fields.
        let bits = |b: &[u8]| {
            let o = fmp12::triggers::file_options(b).unwrap().unwrap();
            o.flags.default_fields
        };
        assert!(bits(&new_file("T").unwrap()));
        dialog(&set("default_fields", "false"), "OK");
        assert!(!bits(&new_file("T").unwrap()), "§2.3 default fields off");
        let blank =
            fmp12::File::from_bytes(crate::launch::blank_file("Sans titre").unwrap()).unwrap();
        let db = engine::Database::load(&blank).unwrap();
        assert!(db.tables[0].fields.is_empty(), "§2.3 Create › Blank");
    }

    fn set_recent_for_test(recent: Vec<String>) {
        let mut p = get();
        p.recent = recent;
        set(p);
    }
}
