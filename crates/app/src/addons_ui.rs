//! ADD-01 in the app: Tools › Create Add-on… and step 96 write a package
//! (`fmstore::addons::create_package`); Tools › Add-ons… lists the
//! packages of a folder and installs one into the open file, or
//! uninstalls one installed in this session.
//!
//! Packages go to BaseCraft's own extensions folder (`Extensions` in its
//! settings folder) or one the user picks, never FileMaker's. FileMaker's
//! record of installed add-ons is not known (ADD-01 §5): the install
//! manifests live for the session only.

use std::path::{Path, PathBuf};

use eframe::egui;
use fmstore::addons::{self, AddonError, Files, Info, Manifest};
use fmstore::runtime::{FileSystem, RealFs};

use crate::addons_remove::{self, Items};
use crate::{App, i18n, prefs};

pub(crate) fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

/// BaseCraft's own extensions folder.
pub fn dir() -> Option<PathBuf> {
    prefs::dir().map(|d| d.join("Extensions"))
}

pub fn describe(e: &AddonError) -> String {
    match e {
        AddonError::NotFound(alert) => alert.clone(),
        AddonError::Schema(s) => s.clone(),
        AddonError::Package(f) => format!("{}: {f}", l("Extension incorrecte", "Bad add-on")),
        AddonError::Write(p) => format!(
            "{} {}",
            l("Ecriture impossible :", "Cannot write:"),
            p.display()
        ),
    }
}

/// The packages of `dir`: folders holding `template.xml`, and
/// `.fmaddon` archives whose folder is not there too; sorted by name.
pub fn packages(dir: &Path, fs: &dyn FileSystem) -> Vec<(String, Files)> {
    let mut out: Vec<(String, Files)> = Vec::new();
    let mut entries = fs.list_dir(dir).unwrap_or_default();
    entries.sort();
    for (name, is_dir) in &entries {
        let p = dir.join(name);
        let files = if *is_dir {
            addons::read_folder(&p, fs).filter(|f| f.contains_key("template.xml"))
        } else if let Some(stem) = name.strip_suffix(".fmaddon") {
            if entries.iter().any(|(n, d)| *d && n == stem) {
                continue;
            }
            fs.read(&p).and_then(|b| addons::read_archive(&b).ok())
        } else {
            None
        };
        if let Some(f) = files {
            let n = name.trim_end_matches(".fmaddon").to_string();
            out.push((n, f));
        }
    }
    out
}

/// A package of the folder listed: its texts and its files.
type Package = (Info, Files);

/// A tile: whether the add-on is an installed one, its index, its title.
type Tile<'a> = (bool, usize, &'a str);

/// The add-ons chooser: the folder listed and its packages, the tile
/// selected (an installed add-on or not, index) and the search box.
pub struct Chooser {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    folder: PathBuf,
    list: Vec<Package>,
    sel: Option<(bool, usize)>,
    search: String,
}

/// The language packages are installed in, and their texts are shown in.
fn lang() -> &'static str {
    l("fr", "en")
}

impl Chooser {
    fn new(folder: PathBuf) -> Chooser {
        let mut list: Vec<Package> = packages(&folder, &RealFs)
            .into_iter()
            .map(|(name, files)| {
                let mut info = addons::info(&files, lang(), lang());
                if info.title.trim().is_empty() {
                    info.title = name;
                }
                (info, files)
            })
            .collect();
        list.sort_by_key(|p| (p.0.category.to_lowercase(), p.0.title.to_lowercase()));
        Chooser {
            folder,
            list,
            sel: None,
            search: String::new(),
        }
    }
}

/// An add-on installed in this session.
pub struct Installed {
    pub m: Manifest,
    info: Info,
    /// Its objects as they were installed.
    items: Items,
}

/// « Désinstaller extension », asked for an installed add-on.
struct Confirm {
    i: usize,
    /// « Supprimer définitivement… ».
    purge: bool,
    /// What the user changed or added in it.
    changed: Vec<String>,
}

/// Tools › Add-ons…
#[derive(Default)]
pub struct State {
    /// The dialog.
    open: Option<Chooser>,
    /// Add-ons installed in this session, newest last.
    pub installed: Vec<Installed>,
    confirm: Option<Confirm>,
}

impl App {
    /// Tools › Create Add-on…: the folder (BaseCraft's by default), then
    /// the package of the open file.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn create_addon(&mut self) {
        let start = dir();
        if let Some(d) = &start {
            let _ = std::fs::create_dir_all(d);
        }
        let mut pick = rfd::FileDialog::new();
        if let Some(d) = &start {
            pick = pick.set_directory(d);
        }
        if let Some(folder) = pick.pick_folder() {
            self.create_addon_in(&folder, &mut RealFs);
        }
    }

    /// Writes the open file's package into `folder`; the result is shown.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn create_addon_in(&mut self, folder: &Path, fs: &mut dyn FileSystem) {
        // The package has the file's whole structure, and its records.
        if self.doc.as_ref().is_some_and(|d| !d.db.full_access()) {
            return self.deny();
        }
        let Some(d) = self.doc.as_ref() else { return };
        let names = |f: fmp12::File| -> Result<_, String> {
            let names = fmp12::calc::FileNames::load(&f).map_err(|e| e.to_string())?;
            Ok((names, f))
        };
        let (names, file) = match self.whole_file().and_then(names) {
            Ok(x) => x,
            Err(e) => return self.error = Some(e),
        };
        let text = |src: &[u8]| script::xmlcopy::calc_text(src, &names);
        let path = d
            .path
            .clone()
            .unwrap_or_else(|| PathBuf::from(format!("{}.fmp12", d.name)));
        let now = calc::functions::unix_now().as_secs();
        let title = l("Créer une extension", "Create Add-on").to_string();
        let now = addons::utc_timestamp(now);
        match addons::create_package(file.bytes(), &path, folder, &now, Some(&text), fs) {
            Ok((p, lost)) => {
                self.messages.push((title, p.display().to_string()));
                let what = l(
                    "Ces éléments du fichier ne sont pas dans l'extension :",
                    "These parts of the file are not in the add-on:",
                );
                self.error = crate::xml_ui::left_out(what, &lost);
            }
            Err(e) => self.messages.push((title, describe(&e))),
        }
    }

    /// Tools › Add-ons…
    pub(crate) fn open_addons(&mut self) {
        if self.remote_refuses(l("Extensions", "Add-ons")) {
            return;
        }
        if let Some(d) = dir() {
            self.open_addons_in(d);
        }
    }

    /// The chooser on the packages of `folder`.
    pub(crate) fn open_addons_in(&mut self, folder: PathBuf) {
        self.addons.open = Some(Chooser::new(folder));
    }

    /// Whether add-ons can go in and out of the open file now.
    fn addons_allowed(&self) -> Result<(), String> {
        let d = self.doc.as_ref().ok_or("no file")?;
        if !d.db.full_access() {
            return Err(crate::security_ui::denied().into());
        }
        // Its list of scripts would replace the file's at the next save.
        if self.workspace.dirty {
            let first = l(
                "Enregistrez d'abord les scripts modifiés dans l'espace de travail de scripts.",
                "First save the scripts changed in the Script Workspace.",
            );
            return Err(first.into());
        }
        Ok(())
    }

    /// The open file as it would be saved.
    fn whole_file(&self) -> Result<fmp12::File, String> {
        let d = self.doc.as_ref().ok_or("no file")?;
        let scripts = self.engine.as_ref().map(|e| &e.scripts[..]);
        let b = crate::saved_bytes(d, scripts).map_err(|e| e.to_string())?;
        file_of(d, b)
    }

    /// The open file becomes `f`: its schema, layouts and scripts.
    pub(crate) fn reload_all(&mut self, f: &fmp12::File) -> Result<(), String> {
        let d = self.doc.as_mut().ok_or("no file")?;
        // What can fail is read before anything changes.
        let scripts = fmp12::scripts::scripts(f).map_err(|e| e.to_string())?;
        d.db.reload_schema(&mut d.file, f.bytes().to_vec())
            .map_err(|e| e.to_string())?;
        crate::design::reload_layouts(d);
        if let Some(e) = self.engine.as_mut() {
            e.scripts = scripts;
            d.db.set_scripts(&e.scripts);
            self.workspace.scripts.clone_from(&e.scripts);
        }
        self.dirty = true;
        Ok(())
    }

    /// Installs `files` into the open file; returns its index among the
    /// add-ons installed. The file is unchanged when it fails.
    pub(crate) fn install_addon(&mut self, files: &Files) -> Result<usize, String> {
        self.addons_allowed()?;
        let before = self.whole_file()?;
        let d = self.doc.as_ref().ok_or("no file")?;
        let info = addons::info(files, lang(), lang());
        let mut b = before.bytes().to_vec();
        let (mut m, out) =
            crate::fmclip::with_compiler(&mut b, &d.db, info.basecraft, |b, compile, who, st| {
                addons::install(b, files, lang(), Some(compile), who, st).map_err(|e| describe(&e))
            })?;
        m.skipped = out.skipped;
        let mut after = file_of(d, b)?;
        if !m.scripts.is_empty() {
            let b = fmp12::scripts_save::resign(&after).map_err(|e| e.to_string())?;
            after = file_of(d, b)?;
        }
        // Read before the file changes: a package that makes a file that
        // cannot be read is refused.
        let had = addons_remove::items(&before)?;
        addons_remove::items(&after)?;
        self.reload_all(&after)?;
        // As the file is written from now on.
        let mut items = addons_remove::items(&self.whole_file()?)?;
        items.retain(|k, _| !had.contains_key(k));
        self.addons.installed.push(Installed { m, info, items });
        Ok(self.addons.installed.len() - 1)
    }

    /// What the user changed or added in installed add-on `i`.
    fn addon_changes(&self, i: usize) -> Result<Vec<String>, String> {
        let now = addons_remove::items(&self.whole_file()?)?;
        let a = self.addons.installed.get(i).ok_or("no add-on")?;
        let own = addons_remove::still(&a.items, &now);
        Ok(addons_remove::changed(&now, &own))
    }

    /// Uninstalls add-on `i` of this session; `purge`: « Supprimer
    /// définitivement les tables… » is checked. Refused, with the list,
    /// when objects of the file that are not the add-on's use it.
    pub(crate) fn uninstall_addon(&mut self, i: usize, purge: bool) -> Result<(), String> {
        self.addons_allowed()?;
        let before = self.whole_file()?;
        let d = self.doc.as_ref().ok_or("no file")?;
        let a = self.addons.installed.get(i).ok_or("no add-on")?;
        let items = addons_remove::still(&a.items, &addons_remove::items(&before)?);
        let own = |id: u32| items.contains_key(&(0, "Layout".into(), id));
        // An unsaved layout could name what goes.
        if (self.designer.as_ref()).is_some_and(|ds| ds.changed() && !own(ds.layout.id)) {
            let first = l(
                "Enregistrez d'abord le modèle en cours de modification.",
                "First save the layout being changed.",
            );
            return Err(first.into());
        }
        if d.layouts.iter().all(|l| own(l.id)) {
            return Err(i18n::tr("A file needs at least one layout.").into());
        }
        let after = file_of(d, addons_remove::without(&before, &items, purge)?)?;
        let uses = addons_remove::uses(&before, &after, &items)?;
        let title = l(
            "Cette extension n'a pas été désinstallée : ces éléments du fichier l'utilisent.",
            "This add-on was not uninstalled: these parts of the file use it.",
        );
        if let Some(m) = crate::xml_ui::left_out(title, &uses) {
            return Err(m);
        }
        let shown = d.layouts.get(self.layout).map(|l| l.id);
        self.reload_all(&after)?;
        let d = self.doc.as_ref().ok_or("no file")?;
        self.layout = shown
            .and_then(|id| d.layouts.iter().position(|l| l.id == id))
            .unwrap_or(self.layout.min(d.layouts.len().saturating_sub(1)));
        // Layout mode was on a layout now gone: it goes on on the one shown.
        if let Some(ds) = &self.designer
            && d.layouts.iter().all(|l| l.id != ds.layout.id)
        {
            let new = d.layouts.get(self.layout);
            self.designer = new.map(|_| crate::design::Designer::new(d, self.layout));
            if self.designer.is_none() {
                self.mode = Some(crate::Mode::Browse);
            }
        }
        self.addons.installed.remove(i);
        Ok(())
    }

    /// « Extensions » with VIS-69's layout rules at a normal size: the
    /// title and the search box, 160 × 160 tiles in groups (the packages
    /// of BaseCraft's extensions folder, then those installed in this
    /// session), a 325 px detail panel at the right, *Choisir* / *Annuler*
    /// on a light blue bar. FileMaker's add-ons and Claris Marketplace
    /// link are Claris content: not shown.
    pub(crate) fn addons_dialog(&mut self, ctx: &egui::Context) {
        use crate::wpf::{self, INK, at};
        let Some(mut st) = self.addons.open.take() else {
            return;
        };
        let (mut install, mut uninstall, mut close) = (None, None, false);
        let installed: Vec<Info> = (self.addons.installed.iter())
            .map(|a| {
                let names = |l: &[(u32, String)]| l.iter().map(|x| x.1.clone()).collect();
                let mut i = a.info.clone();
                i.tables = names(&a.m.tables);
                i.layouts = names(&a.m.layouts);
                i.scripts = names(&a.m.scripts);
                i
            })
            .collect();
        let mut link = None;
        let size = [1000.0, 600.0];
        let shut = wpf::sizable_dialog(ctx, "addons", l("Extensions", "Add-ons"), size, |ui| {
            let o = wpf::origin(ui);
            let full = ui.max_rect();
            let (w, h) = (full.width(), full.height());
            let p = ui.painter().clone();
            p.rect_filled(full, 0.0, egui::Color32::WHITE);
            // The bottom bar, the detail panel's left edge.
            let bar = at(o, [1.0, h - 9.0, w, 40.0]);
            p.rect_filled(bar, 0.0, crate::chrome::rgb(0xE0EBF1));
            let px = 1.0 + w - 325.0;
            let line = egui::Stroke::new(1.0, crate::chrome::rgb(0xE3E3E3));
            p.vline(o.x + px - 0.5, full.top()..=bar.top(), line);
            // Title, bold 14 px.
            let title = l("Extensions", "Add-ons");
            let (bold, ..) = crate::fonts::family(Some("Segoe UI"), true, false);
            let big = egui::FontId::new(14.0, bold.clone());
            let g = p.layout_no_wrap(title.into(), big, INK);
            // Its box: the text as drawn (VIS-69 measures 66 × 17).
            let tr = egui::Rect::from_min_size(o + egui::vec2(23.0, 48.0), g.size().round());
            let id = ui.scope_id().with("addons_title");
            ui.interact(tr, id, egui::Sense::hover())
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
            crate::fonts::note(ui.ctx(), id, "Segoe UI", 14.0);
            p.galley(tr.min - egui::vec2(0.0, 1.0), g, INK);
            // The search box: a magnifier, the hint while empty.
            let sx = px - 260.0;
            let search = at(o, [sx, 43.0, 250.0, 24.0]);
            let find = l("Rechercher", "Search");
            wpf::region(ui, search, find);
            let ink = crate::chrome::rgb(0x5B5B5B);
            let c = search.min + egui::vec2(10.0, 11.0);
            p.circle_stroke(c, 4.5, egui::Stroke::new(1.5, ink));
            p.line_segment(
                [c + egui::vec2(3.5, 3.5), c + egui::vec2(7.5, 7.5)],
                egui::Stroke::new(1.5, ink),
            );
            let edit = egui::TextEdit::singleline(&mut st.search)
                .id(ui.scope_id().with("addons_search"))
                .font(egui::FontId::new(wpf::PX, egui::FontFamily::Proportional))
                .frame(egui::Frame::NONE)
                .desired_width(226.0);
            ui.put(at(o, [sx + 22.0, 47.0, 226.0, 17.0]), edit);
            if st.search.is_empty() {
                let hint = crate::chrome::rgb(0x6D6D6D);
                wpf::text_in(ui, at(o, [sx + 22.0, 48.0, 208.0, 15.0]), find, find, hint);
            }
            let q = st.search.to_lowercase();
            let shown = |n: &str| q.is_empty() || n.to_lowercase().contains(&q);
            // Groups of tiles, 180 px apart.
            let per_row = ((px - 17.0) / 180.0).floor().max(1.0) as usize;
            let folder = l("Dans le dossier", "In the folder");
            let mut groups: Vec<(&str, Vec<Tile<'_>>)> = vec![];
            for (i, (info, _)) in st.list.iter().enumerate() {
                let name = match info.category.trim() {
                    "" => folder,
                    c => c,
                };
                if groups.last().is_none_or(|g| g.0 != name) {
                    groups.push((name, vec![]));
                }
                if let Some(g) = groups.last_mut().filter(|_| shown(&info.title)) {
                    g.1.push((false, i, &info.title));
                }
            }
            groups.retain(|g| !g.1.is_empty());
            if groups.is_empty() {
                groups.push((folder, vec![]));
            }
            let here: Vec<_> = (installed.iter().enumerate())
                .filter(|(_, i)| shown(&i.title))
                .map(|(i, info)| (true, i, info.title.as_str()))
                .collect();
            if !here.is_empty() {
                let name = l("Installées dans ce fichier", "Installed in this file");
                groups.push((name, here));
            }
            let sel = &mut st.sel;
            let height = |n: usize| 35.0 + 170.0 * n.div_ceil(per_row).max(1) as f32;
            let total: f32 = groups.iter().map(|g| height(g.1.len())).sum();
            let area = at(o, [1.0, 83.0, px - 2.0, h - 9.0 - 83.0]);
            scrolled(ui, "addons_tiles", area, |ui, top| {
                // `at` as in the rest of the window, moved by the scrolling.
                let o = top - egui::vec2(1.0, 83.0);
                let p = ui.painter().clone();
                let mut y = 84.0;
                for (name, items) in &groups {
                    let gh = height(items.len());
                    wpf::region(ui, at(o, [2.0, y, px - 3.0, gh]), name);
                    let r = at(o, [17.0, y + 8.0, px - 40.0, 15.0]);
                    wpf::text_in(ui, r, name, name, INK);
                    if items.is_empty() {
                        let none = l(
                            "Aucune extension dans ce dossier.",
                            "No add-on in this folder.",
                        );
                        wpf::text(ui, o, 17.0, y + 40.0, none, crate::chrome::rgb(0x6D6D6D));
                    }
                    for (k, &(done, i, n)) in items.iter().enumerate() {
                        let tx = 17.0 + 180.0 * (k % per_row) as f32;
                        let ty = y + 35.0 + 170.0 * (k / per_row) as f32;
                        let tile = at(o, [tx, ty, 160.0, 160.0]);
                        let id = ui.scope_id().with(("addon_tile", done, i));
                        let resp = ui.interact(tile, id, egui::Sense::click());
                        let on = *sel == Some((done, i));
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::Tab, true, on, n)
                        });
                        if resp.clicked() {
                            *sel = Some((done, i));
                        }
                        if resp.double_clicked() && !done {
                            install = Some(i);
                        }
                        if on || resp.hovered() {
                            let fill = if on { 0xF0 } else { 0xF7 };
                            p.rect_filled(tile, 0.0, egui::Color32::from_gray(fill));
                        }
                        package_icon(&p, at(tile.min, [32.0, 21.0, 96.0, 96.0]));
                        // The caption, on a blue label when selected.
                        let w = (wpf::width(ui, n) + 6.0).min(156.0);
                        let cap = egui::Rect::from_min_size(
                            egui::pos2((tile.center().x - w / 2.0).round(), tile.top() + 124.0),
                            egui::vec2(w, 19.0),
                        );
                        let ink = if on {
                            p.rect_filled(cap, 0.0, crate::chrome::rgb(0x0078D7));
                            egui::Color32::WHITE
                        } else {
                            INK
                        };
                        wpf::text_in(ui, cap.shrink2(egui::vec2(3.0, 2.0)), n, n, ink);
                    }
                    y += gh;
                }
                total
            });
            // The detail panel: the selected add-on.
            let done = st.sel.is_some_and(|s| s.0);
            let chosen = st.sel.and_then(|(done, i)| match done {
                true => installed.get(i),
                false => st.list.get(i).map(|p| &p.0),
            });
            if let Some(info) = chosen {
                package_icon(&p, at(o, [px + 14.0, 44.0, 299.0, 177.0]));
                let foot = if done { 36.0 } else { 0.0 };
                let area = at(o, [px + 1.0, 250.0, 322.0, h - 259.0 - foot]);
                scrolled(ui, "addons_detail", area, |ui, top| {
                    let o = top - egui::vec2(px + 1.0, 250.0);
                    details(ui, o, px + 15.0, info, &mut link) - 250.0
                });
                if done {
                    let r = at(o, [px + 15.0, h - 38.0, 160.0, 23.0]);
                    let label = l("Désinstaller extension", "Uninstall Add-on");
                    if wpf::button(ui, r, label, true, false).clicked() {
                        uninstall = st.sel.map(|s| s.1);
                    }
                }
            }
            // BaseCraft's folder where FileMaker links to its marketplace.
            let r = at(o, [17.0, h - 1.0, 120.0, 22.0]);
            #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
            let pick = wpf::button(
                ui,
                r,
                l("Dossier...", "Folder..."),
                cfg!(not(target_arch = "wasm32")),
                false,
            );
            #[cfg(not(target_arch = "wasm32"))]
            if pick.clicked()
                && let Some(f) = rfd::FileDialog::new()
                    .set_directory(&st.folder)
                    .pick_folder()
            {
                st = Chooser::new(f);
            }
            let chosen = st.sel.filter(|s| !s.0 && s.1 < st.list.len());
            let r = at(o, [w - 179.0, h - 1.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Choisir", "Choose"), chosen.is_some(), true).clicked() {
                install = chosen.map(|s| s.1);
            }
            let r = at(o, [w - 98.0, h - 1.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Annuler", "Cancel"), true, false).clicked() {
                close = true;
            }
            wpf::grip(ui);
        });
        if let Some(i) = uninstall {
            match self.addon_changes(i) {
                Ok(changed) => {
                    self.addons.confirm = Some(Confirm {
                        i,
                        purge: true,
                        changed,
                    });
                }
                Err(e) => self.error = Some(e),
            }
            st.sel = None;
        }
        if link.is_some_and(|url| !crate::script_ui::open_url(&url)) {
            self.error = Some(crate::script_ui::url_refused());
        }
        self.confirm_uninstall(ctx);
        if let Some((_, files)) = install.and_then(|i| st.list.get(i)) {
            close = true;
            self.error = match self.install_addon(files) {
                Ok(m) => {
                    let title = l(
                        "Ces éléments de l'extension n'ont pas été installés entièrement :",
                        "These parts of the add-on were not fully installed:",
                    );
                    crate::xml_ui::left_out(title, &self.addons.installed[m].m.skipped)
                }
                Err(e) => Some(e),
            };
        }
        self.addons.open = (!close && !shut).then_some(st);
    }

    /// *Désinstaller extension "<name>"* (§2.6).
    fn confirm_uninstall(&mut self, ctx: &egui::Context) {
        let Some(mut c) = self.addons.confirm.take() else {
            return;
        };
        let (Some(a), Some(d)) = (self.addons.installed.get(c.i), self.doc.as_ref()) else {
            return;
        };
        let name = &a.info.title;
        let table = (a.info.tables.first()).map_or("", String::as_str);
        // 🔸 The English application's words are not known.
        let question = match i18n::french() {
            true => format!(
                "Voulez-vous vraiment désinstaller \"{name}\" et la supprimer de tous les modèles d'après l'occurrence trouvée dans la table \"{table}\" ?"
            ),
            false => format!(
                "Do you really want to uninstall \"{name}\" and remove it from all layouts based on the occurrence found in the table \"{table}\"?"
            ),
        };
        let records: usize = (d.db.tables.iter())
            .filter(|t| (a.m.tables.iter()).any(|x| fmp12::store_id(x.0) == t.id))
            .map(|t| t.records.len())
            .sum();
        // What goes that was not in the package.
        let mut also = vec![];
        if records > 0 && c.purge {
            also.push(format!("{records} {}", l("enregistrement(s)", "record(s)")));
        }
        also.extend(c.changed.iter().cloned());
        let title = match c.purge {
            true => l(
                "Seront aussi supprimés, ajoutés ou modifiés depuis l'installation :",
                "Also deleted, added or changed since it was installed:",
            ),
            false => l(
                "Ses liens, modèles et scripts seront supprimés. Modifiés depuis l'installation :",
                "Its relationships, layouts and scripts will be deleted. Changed since it was installed:",
            ),
        };
        let also = crate::xml_ui::left_out(title, &also);
        let mut done = None;
        egui::Modal::new(egui::Id::NULL.with("addon_uninstall")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            let label = l("Désinstaller extension", "Uninstall Add-on");
            ui.heading(format!("{label} \"{name}\""));
            ui.label(question);
            ui.checkbox(
                &mut c.purge,
                l(
                    "Supprimer définitivement les tables, rubriques et données d'enreg. utilisées par cette extension",
                    "Permanently delete tables, fields and record data used by this add-on",
                ),
            );
            if let Some(also) = also {
                ui.label(also);
            }
            ui.horizontal(|ui| {
                if ui.button(label).clicked() {
                    done = Some(true);
                }
                if ui.button(l("Annuler", "Cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        match done {
            None => self.addons.confirm = Some(c),
            Some(true) => {
                if let Err(e) = self.uninstall_addon(c.i, c.purge) {
                    self.error = Some(e);
                }
            }
            Some(false) => {}
        }
    }
}

/// `b` as a file, with the other files' tables the open file `d` knows.
fn file_of(d: &crate::Doc, b: Vec<u8>) -> Result<fmp12::File, String> {
    let mut f = fmp12::File::from_bytes(b).map_err(|e| e.to_string())?;
    f.set_external_tables(d.db.external_schema());
    Ok(f)
}

/// `add` in `area`, scrolled when it is higher: it gets the content's top
/// left corner and returns its height.
fn scrolled(
    ui: &mut egui::Ui,
    key: &str,
    area: egui::Rect,
    add: impl FnOnce(&mut egui::Ui, egui::Pos2) -> f32,
) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical()
            .id_salt(key)
            .auto_shrink(false)
            .show(ui, |ui| {
                let top = ui.max_rect().min;
                let height = add(ui, top);
                ui.allocate_space(egui::vec2(1.0, height));
            });
    });
}

/// Whether a click may open `url`: a package's text is anyone's.
fn web(url: &str) -> bool {
    let lower = url.to_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && !url.contains(|c: char| c.is_control() || c.is_whitespace())
}

/// The texts of `info` from column `x` (VIS-69); returns where they end.
fn details(ui: &egui::Ui, o: egui::Pos2, x: f32, info: &Info, link: &mut Option<String>) -> f32 {
    use crate::wpf::{self, INK, at};
    let (bold, ..) = crate::fonts::family(Some("Segoe UI"), true, false);
    let font = egui::FontId::new(wpf::PX, egui::FontFamily::Proportional);
    let para = |y: f32, s: &str| -> f32 {
        let g = (ui.painter()).layout(s.into(), font.clone(), INK, 284.0);
        let h = 15.0 * g.rows.len() as f32;
        wpf::para(ui, at(o, [x, y, 286.0, h]), s);
        y + h
    };
    let r = at(o, [x, 258.0, 286.0, 15.0]);
    wpf::styled(ui, r, &info.title, INK, [true, false]);
    let mut y = 281.0;
    if !info.description.is_empty() {
        y = para(y, &info.description) + 10.0;
    }
    if !info.attribution.is_empty() {
        y = para(y, l("Créé par", "Created by")) + 8.0;
        let r = at(o, [x, y, 286.0, 15.0]);
        let by = &info.attribution;
        if web(&info.url) {
            let blue = crate::chrome::rgb(0x0066CC);
            let resp = wpf::text_in(ui, r, by, by, blue).on_hover_text(&info.url);
            if resp.clicked() {
                *link = Some(info.url.clone());
            }
        } else {
            wpf::text_in(ui, r, by, by, INK);
        }
        y += 65.0;
    }
    for (title, names) in [
        ("TABLES", &info.tables),
        (l("MODÈLES", "LAYOUTS"), &info.layouts),
        ("SCRIPTS", &info.scripts),
    ] {
        if !names.is_empty() {
            let small = egui::FontId::new(10.0, bold.clone());
            let (at, top) = (o + egui::vec2(x, y), egui::Align2::LEFT_TOP);
            ui.painter().text(at, top, title, small, INK);
            y = para(y + 15.0, &names.join("\n")) + 14.0;
        }
    }
    y
}

/// BaseCraft's own picture of an add-on in its square `r`: a box.
fn package_icon(p: &egui::Painter, r: egui::Rect) {
    let s = r.width().min(r.height()) * 0.6;
    let b = egui::Rect::from_center_size(r.center(), egui::vec2(s, s * 0.8));
    let line = egui::Stroke::new(1.0, crate::chrome::rgb(0xA0A0A0));
    p.rect(
        b,
        4.0,
        crate::chrome::rgb(0xE3E3E3),
        line,
        egui::StrokeKind::Inside,
    );
    let lid = egui::Rect::from_min_size(b.min, egui::vec2(b.width(), b.height() * 0.25));
    p.rect(
        lid,
        4.0,
        crate::chrome::rgb(0xCFCFCF),
        line,
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// Create → install → uninstall in a temp folder: the package is
    /// written, listed, installed into another file (its table renamed
    /// « 2 ») and removed again.
    #[test]
    fn create_install_uninstall() {
        let tmp = std::env::temp_dir().join(format!("bc_addons_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let app_of = |table: &str, name: &str| {
            let mut file =
                fmp12::File::from_bytes(fmp12::schema_edit::new_file(table).unwrap()).unwrap();
            let mut db = engine::Database::load(&file).unwrap();
            let t = db.tables[0].id;
            let spec = fmp12::schema_edit::FieldSpec::new("Note", fmp12::schema::DataType::Text);
            db.add_field(&mut file, t, &spec).unwrap();
            let mut a = App::default();
            a.open(name.into(), db.save(&file).unwrap());
            a
        };
        // Create (Tools › Create Add-on…) from « Kit ».
        let mut src = app_of("Items", "Kit");
        src.create_addon_in(&tmp, &mut RealFs);
        assert!(tmp.join("Kit").join("template.xml").is_file());
        assert!(tmp.join("Kit.fmaddon").is_file());
        let list = packages(&tmp, &RealFs);
        assert_eq!(
            list.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(),
            ["Kit"]
        );
        // Install into a file that already has « Items ».
        let mut dst = app_of("Items", "Target");
        let tables = |a: &App| -> Vec<String> {
            let d = a.doc.as_ref().unwrap();
            d.db.tables.iter().map(|t| t.name.clone()).collect()
        };
        let before = tables(&dst);
        let i = dst.install_addon(&list[0].1).unwrap();
        assert_eq!(dst.addons.installed[i].m.title, "Kit");
        let after = tables(&dst);
        assert!(after.contains(&"Items 2".to_string()), "{after:?}");
        assert!(
            dst.doc
                .as_ref()
                .unwrap()
                .layouts
                .iter()
                .any(|l| l.name == "Items 2")
        );
        // Uninstall: back to the file's own tables; the package stays.
        dst.uninstall_addon(i, true).unwrap();
        assert_eq!(tables(&dst), before);
        assert!(dst.addons.installed.is_empty());
        assert!(tmp.join("Kit.fmaddon").is_file());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Layout mode on the layout an add-on brought, an edit there, then
    /// the add-on uninstalled from the Add-ons window: Save Layout does
    /// not crash and does not bring the removed layout back.
    #[test]
    fn uninstall_while_layout_mode_is_on_the_add_ons_layout() {
        let tmp = std::env::temp_dir().join(format!("bc_addons_lm_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let app_of = |name: &str| {
            let file = fmp12::schema_edit::new_file("Items").unwrap();
            let mut a = App::default();
            a.open(name.into(), file);
            a
        };
        app_of("Kit").create_addon_in(&tmp, &mut RealFs);
        let list = packages(&tmp, &RealFs);
        let mut dst = app_of("Target");
        let i = dst.install_addon(&list[0].1).unwrap();
        let _ = std::fs::remove_dir_all(&tmp);
        let names = |a: &App| -> Vec<String> {
            let d = a.doc.as_ref().unwrap();
            d.db.layouts.iter().map(|l| l.name.clone()).collect()
        };
        let own = names(&dst).iter().position(|n| n == "Items 2").unwrap();
        dst.layout = own;
        dst.enter_layout();
        let ds = dst.designer.as_mut().unwrap();
        assert_eq!(ds.layout.name, "Items 2");
        ds.insert_new_text("x".into(), 0);
        dst.uninstall_addon(i, true).unwrap();
        assert_eq!(names(&dst), ["Items"]);
        // The layout is gone: whatever Layout mode still shows, saving
        // it (when the menu offers it) leaves the file's layouts alone.
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        if dst.designer.as_ref().is_some_and(|ds| ds.changed()) {
            dst.run_item(&ctx, &["Layouts", "Save Layout"]);
        }
        assert_eq!(names(&dst), ["Items"]);
    }
}
