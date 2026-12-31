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
use fmstore::addons::{self, AddonError, Files, Manifest};
use fmstore::runtime::{FileSystem, RealFs};

use crate::{App, i18n, prefs};

fn l(fr: &'static str, en: &'static str) -> &'static str {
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

/// The add-ons chooser: the folder listed, the tile selected (group,
/// index) and the search box.
pub struct Chooser {
    folder: PathBuf,
    sel: Option<(usize, usize)>,
    search: String,
}

/// Tools › Add-ons…
#[derive(Default)]
pub struct State {
    /// The dialog.
    open: Option<Chooser>,
    /// Add-ons installed in this session, newest last.
    pub installed: Vec<Manifest>,
    /// Uninstall asked for this one: « Supprimer définitivement… ».
    confirm: Option<(usize, bool)>,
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
        let Some(d) = self.doc.as_ref() else { return };
        let bytes = match crate::saved_bytes(d, None) {
            Ok(b) => b,
            Err(e) => return self.error = Some(e.to_string()),
        };
        let path = d
            .path
            .clone()
            .unwrap_or_else(|| PathBuf::from(format!("{}.fmp12", d.name)));
        let now = calc::functions::unix_now().as_secs();
        let title = l("Créer une extension", "Create Add-on").to_string();
        match addons::create_package(&bytes, &path, folder, &addons::utc_timestamp(now), fs) {
            Ok(p) => self.messages.push((title, p.display().to_string())),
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
        self.addons.open = Some(Chooser {
            folder,
            sel: None,
            search: String::new(),
        });
    }

    /// Installs `files` into the open file; returns its manifest's index.
    pub(crate) fn install_addon(&mut self, files: &Files) -> Result<usize, String> {
        let d = self.doc.as_mut().ok_or("no file")?;
        let mut b = crate::saved_bytes(d, None).map_err(|e| e.to_string())?;
        let (user, account) = crate::author_names(d);
        let who = fmstore::tables::Author {
            user: &user,
            account: &account,
        };
        let lang = if i18n::french() { "fr" } else { "en" };
        let st = fmstore::update::Layout::default();
        let m = addons::install(&mut b, files, lang, who, st).map_err(|e| describe(&e))?;
        d.db.reload_schema(&mut d.file, b)
            .map_err(|e| e.to_string())?;
        crate::design::reload_layouts(d);
        self.dirty = true;
        self.addons.installed.push(m);
        Ok(self.addons.installed.len() - 1)
    }

    /// Uninstalls add-on `i` of this session (« Supprimer définitivement
    /// les tables… » checked); returns how many items were left because
    /// they changed since.
    pub(crate) fn uninstall_addon(&mut self, i: usize) -> Result<usize, String> {
        let d = self.doc.as_mut().ok_or("no file")?;
        let m = self.addons.installed.get(i).ok_or("no add-on")?;
        let mut b = crate::saved_bytes(d, None).map_err(|e| e.to_string())?;
        let st = fmstore::update::Layout::default();
        let left = addons::uninstall(&mut b, m, st).map_err(|e| describe(&e))?;
        let shown = d.layouts.get(self.layout).map(|l| l.id);
        d.db.reload_schema(&mut d.file, b)
            .map_err(|e| e.to_string())?;
        crate::design::reload_layouts(d);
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
        self.dirty = true;
        self.addons.installed.remove(i);
        Ok(left)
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
        let list = packages(&st.folder, &RealFs);
        let (mut install, mut uninstall, mut close) = (None, None, false);
        let installed: Vec<String> = self
            .addons
            .installed
            .iter()
            .map(|m| m.title.clone())
            .collect();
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
            let groups = [
                (
                    l("Dans le dossier", "In the folder"),
                    list.iter().map(|x| x.0.clone()).collect::<Vec<_>>(),
                    false,
                ),
                (
                    l("Installées dans ce fichier", "Installed in this file"),
                    installed.clone(),
                    true,
                ),
            ];
            let mut y = 84.0;
            for (gi, (name, items, done)) in groups.iter().enumerate() {
                let items: Vec<(usize, &String)> =
                    items.iter().enumerate().filter(|(_, n)| shown(n)).collect();
                if *done && items.is_empty() {
                    continue;
                }
                let rows = items.len().div_ceil(per_row).max(1);
                let gh = 35.0 + 170.0 * rows as f32;
                wpf::region(ui, at(o, [2.0, y, px - 3.0, gh]), name);
                wpf::text(ui, o, 17.0, y + 8.0, name, INK);
                if items.is_empty() {
                    let none = l(
                        "Aucune extension dans ce dossier.",
                        "No add-on in this folder.",
                    );
                    wpf::text(ui, o, 17.0, y + 40.0, none, crate::chrome::rgb(0x6D6D6D));
                }
                for (k, (i, n)) in items.iter().enumerate() {
                    let tx = 17.0 + 180.0 * (k % per_row) as f32;
                    let ty = y + 35.0 + 170.0 * (k / per_row) as f32;
                    let tile = at(o, [tx, ty, 160.0, 160.0]);
                    let sel = st.sel == Some((gi, *i));
                    let resp = ui.interact(
                        tile,
                        ui.scope_id().with(("addon_tile", gi, *i)),
                        egui::Sense::click(),
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Tab, true, sel, n.as_str())
                    });
                    if resp.clicked() {
                        st.sel = Some((gi, *i));
                    }
                    if resp.double_clicked() && !done {
                        install = Some(*i);
                    }
                    if sel || resp.hovered() {
                        let fill = if sel { 0xF0 } else { 0xF7 };
                        p.rect_filled(tile, 0.0, egui::Color32::from_gray(fill));
                    }
                    package_icon(&p, at(tile.min, [32.0, 21.0, 96.0, 96.0]));
                    // The caption, on a blue label when selected.
                    let w = (wpf::width(ui, n) + 6.0).min(156.0);
                    let cap = egui::Rect::from_min_size(
                        egui::pos2((tile.center().x - w / 2.0).round(), tile.top() + 124.0),
                        egui::vec2(w, 19.0),
                    );
                    let ink = if sel {
                        p.rect_filled(cap, 0.0, crate::chrome::rgb(0x0078D7));
                        egui::Color32::WHITE
                    } else {
                        INK
                    };
                    wpf::text_in(ui, cap.shrink2(egui::vec2(3.0, 2.0)), n, n, ink);
                }
                y += gh;
            }
            // The detail panel: the selected add-on.
            let sel = st
                .sel
                .and_then(|(g, i)| groups.get(g)?.1.get(i).map(|n| (g, i, n.clone())));
            if let Some((g, i, name)) = &sel {
                package_icon(&p, at(o, [px + 14.0, 44.0, 299.0, 177.0]));
                let r = at(o, [px + 15.0, 258.0, 286.0, 15.0]);
                wpf::styled(ui, r, name, INK, [true, false]);
                let about = if *g == 1 {
                    l(
                        "Installée dans ce fichier pendant cette session.",
                        "Installed in this file during this session.",
                    )
                } else {
                    l(
                        "Extension du dossier des extensions de BaseCraft.",
                        "Add-on of BaseCraft's extensions folder.",
                    )
                };
                wpf::para(ui, at(o, [px + 15.0, 281.0, 286.0, 30.0]), about);
                if *g == 1 {
                    let r = at(o, [px + 15.0, 320.0, 160.0, 23.0]);
                    if wpf::button(
                        ui,
                        r,
                        l("Désinstaller extension", "Uninstall Add-on"),
                        true,
                        false,
                    )
                    .clicked()
                    {
                        uninstall = Some(*i);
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
                st.folder = f;
                st.sel = None;
            }
            let avail = matches!(sel, Some((0, ..)));
            let r = at(o, [w - 179.0, h - 1.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Choisir", "Choose"), avail, true).clicked() {
                install = sel.as_ref().map(|s| s.1);
            }
            let r = at(o, [w - 98.0, h - 1.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Annuler", "Cancel"), true, false).clicked() {
                close = true;
            }
            wpf::grip(ui);
        });
        if let Some(i) = uninstall {
            self.addons.confirm = Some((i, true));
            st.sel = None;
        }
        self.confirm_uninstall(ctx);
        if let Some(i) = install {
            close = true;
            self.error = match self.install_addon(&list[i].1) {
                Ok(m) => {
                    let title = l(
                        "Ces éléments de l'extension n'ont pas été installés entièrement :",
                        "These parts of the add-on were not fully installed:",
                    );
                    crate::xml_ui::left_out(title, &self.addons.installed[m].skipped)
                }
                Err(e) => Some(e),
            };
        }
        self.addons.open = (!close && !shut).then_some(st);
    }

    /// *Désinstaller extension "<name>"* (§2.6).
    fn confirm_uninstall(&mut self, ctx: &egui::Context) {
        let Some((i, mut purge)) = self.addons.confirm else {
            return;
        };
        let Some(name) = self.addons.installed.get(i).map(|m| m.title.clone()) else {
            self.addons.confirm = None;
            return;
        };
        let mut done = None;
        egui::Modal::new(egui::Id::NULL.with("addon_uninstall")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.heading(format!("{} \"{name}\"", l("Désinstaller extension", "Uninstall Add-on")));
            ui.checkbox(
                &mut purge,
                l(
                    "Supprimer définitivement les tables, rubriques et données d'enreg. utilisées par cette extension",
                    "Permanently delete tables, fields and record data used by this add-on",
                ),
            );
            ui.horizontal(|ui| {
                // Unchecked is not known (ADD-01 §5): nothing to do.
                if ui
                    .add_enabled(purge, egui::Button::new(l("Désinstaller extension", "Uninstall Add-on")))
                    .clicked()
                {
                    done = Some(true);
                }
                if ui.button(l("Annuler", "Cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        self.addons.confirm = done.is_none().then_some((i, purge));
        if done == Some(true)
            && let Err(e) = self.uninstall_addon(i)
        {
            self.error = Some(e);
        }
    }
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
        assert_eq!(dst.addons.installed[i].title, "Kit");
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
        assert_eq!(dst.uninstall_addon(i).unwrap(), 0);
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
        dst.uninstall_addon(i).unwrap();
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
