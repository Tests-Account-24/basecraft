//! Edit › Preferences… (FileMaker's « Réglages… »): interface language,
//! user name (`Get ( UserName )`), layout units, the light or dark theme,
//! recent files and their number. Kept on desktop in a small text file
//! (`%APPDATA%\BaseCraft\preferences.txt`, `~/.config/basecraft/…`, or
//! `BASECRAFT_CONFIG`); in the browser for the session only. The dialog
//! is FileMaker's WPF « Réglages » as measured (VIS-10, `wpf.rs`); its
//! General-tab options BaseCraft has no use for (update notices, font
//! smoothing, the startup file…) are kept in [`Prefs::extra`].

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
        "Layout" => "Schéma",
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
        "Light smoothing" => "Clair",
        "Medium smoothing" => "Moyen",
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
    /// Other settings by key (`name=value` lines), kept as written.
    pub extra: BTreeMap<String, String>,
}

impl Prefs {
    /// Setting `key` of [`Prefs::extra`] as a check box (`default` if unset).
    fn flag(&self, key: &str, default: bool) -> bool {
        self.extra.get(key).map_or(default, |v| v == "true")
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

/// Whether the open file is saved in place, page by page, as FileMaker
/// does (STO-05, `fmstore::session`): `in_place_saves=true` in the
/// settings file. Off by default: a save writes a whole new file and
/// swaps it in, so a crash never damages the file.
/// ponytail: in-place becomes the default once crash recovery (STO-05
/// recovery) is written.
#[cfg(not(target_arch = "wasm32"))]
pub fn in_place_saves() -> bool {
    get().flag("in_place_saves", false)
}

/// Changes the preferences: applied at once and written to the settings file.
pub fn set(prefs: Prefs) {
    apply(&prefs);
    if let Some(f) = path() {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, prefs.to_text());
    }
    PREFS.with(|p| *p.borrow_mut() = Some(prefs));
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
                t("Layout"),
                t("Memory"),
                t("Plug-ins"),
                t("Permitted"),
            ];
            let page = at(o, [11.0, 61.0, 699.0, 454.0]);
            wpf::tab_captions(ui, o, 13.0, 41.0, &names, tab);
            if let Some(i) = wpf::tabs(ui, o, 13.0, 41.0, &names, tab, page) {
                tab = i;
            }
            // A check box kept in `extra`.
            let flag = |ui: &egui::Ui, p: &mut Prefs, y: f32, key: &str, label, default, x| {
                let mut on = p.flag(key, default);
                let enabled = key != "upgrade_notice" || p.flag("update_notice", true);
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
                    let mut recent = p.recent_max > 0;
                    if wpf::check(
                        ui,
                        o,
                        33.0,
                        115.0,
                        t("Recent files list:"),
                        &mut recent,
                        true,
                    )
                    .clicked()
                    {
                        p.recent_max = if recent { 10 } else { 0 };
                    }
                    let mut n = p.recent_max.to_string();
                    let r = at(o, [209.0, 111.0, 30.0, 22.0]);
                    wpf::text_box(ui, r, &mut n, t("Recent files count"), recent);
                    if let Ok(n) = n.trim().parse::<usize>() {
                        p.recent_max = n.min(30);
                    }
                    let label = t("Use Manage Database dialog to create files");
                    flag(ui, p, 138.0, "manage_db_new", label, true, 33.0);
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
                    let styles = [
                        ("light", t("Light smoothing")),
                        ("medium", t("Medium smoothing")),
                        ("dark", t("Dark smoothing")),
                    ];
                    let now = p.extra.get("smoothing").map_or("dark", |s| s.as_str());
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
                        flag(ui, p, y, key, t(label), true, x);
                    }
                    let start = flag(
                        ui,
                        p,
                        421.0,
                        "open_at_start",
                        t("Open file at startup"),
                        false,
                        33.0,
                    );
                    let mut path = p.extra.get("start_file").cloned().unwrap_or_default();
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
                    flag(
                        ui,
                        p,
                        470.0,
                        "https_tunnel",
                        t("HTTPS tunneling"),
                        false,
                        33.0,
                    );
                }
                1 => {
                    wpf::text(ui, o, 33.0, 80.0, t("Ruler units:"), INK);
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
                            101.0 + 20.0 * i as f32,
                            label,
                            p.units == u,
                            true,
                        ) {
                            p.units = u;
                        }
                    }
                    wpf::text(ui, o, 33.0, 170.0, t("Theme:"), INK);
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
                            33.0,
                            191.0 + 20.0 * i as f32,
                            label,
                            p.dark == d,
                            true,
                        ) {
                            p.dark = d;
                        }
                    }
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
            extra: [("https_tunnel".into(), "true".into())].into(),
        };
        assert_eq!(Prefs::from_text(&p.to_text()), p);
        assert_eq!(Prefs::from_text(""), Prefs::default());
    }
}
