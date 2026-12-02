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

/// Tools › Add-ons…
#[derive(Default)]
pub struct State {
    /// The dialog: the folder listed and the selected package.
    open: Option<(PathBuf, Option<usize>)>,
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
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_secs());
        let title = l("Créer une extension", "Create Add-on").to_string();
        match addons::create_package(&bytes, &path, folder, &addons::utc_timestamp(now), fs) {
            Ok(p) => self.messages.push((title, p.display().to_string())),
            Err(e) => self.messages.push((title, describe(&e))),
        }
    }

    /// Tools › Add-ons…
    pub(crate) fn open_addons(&mut self) {
        if let Some(d) = dir() {
            self.addons.open = Some((d, None));
        }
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
        d.db.reload_schema(&mut d.file, b)
            .map_err(|e| e.to_string())?;
        crate::design::reload_layouts(d);
        self.layout = self.layout.min(d.layouts.len().saturating_sub(1));
        self.dirty = true;
        self.addons.installed.remove(i);
        Ok(left)
    }

    pub(crate) fn addons_dialog(&mut self, ctx: &egui::Context) {
        let Some((folder, sel)) = self.addons.open.clone() else {
            return;
        };
        let list = packages(&folder, &RealFs);
        let mut sel = sel.filter(|i| *i < list.len());
        let (mut install, mut uninstall, mut close) = (None, None, false);
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut folder2 = folder.clone();
        egui::Modal::new(egui::Id::NULL.with("addons")).show(ctx, |ui| {
            ui.set_min_width(460.0);
            ui.heading(l("Extensions", "Add-ons"));
            ui.horizontal(|ui| {
                ui.label(folder.display().to_string());
                #[cfg(not(target_arch = "wasm32"))]
                if ui.button(l("Dossier…", "Folder…")).clicked()
                    && let Some(f) = rfd::FileDialog::new().set_directory(&folder).pick_folder()
                {
                    folder2 = f;
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("addon_list")
                .max_height(160.0)
                .show(ui, |ui| {
                    if list.is_empty() {
                        ui.label(l(
                            "Aucune extension dans ce dossier.",
                            "No add-on in this folder.",
                        ));
                    }
                    for (i, (name, _)) in list.iter().enumerate() {
                        if ui.selectable_label(sel == Some(i), name).clicked() {
                            sel = Some(i);
                        }
                    }
                });
            if ui
                .add_enabled(
                    sel.is_some(),
                    egui::Button::new(l("Installer extension", "Install Add-on")),
                )
                .clicked()
            {
                install = sel;
            }
            ui.separator();
            ui.label(l("Installées dans ce fichier :", "Installed in this file:"));
            for (i, m) in self.addons.installed.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(&m.title);
                    if ui
                        .button(l("Désinstaller extension", "Uninstall Add-on"))
                        .clicked()
                    {
                        uninstall = Some(i);
                    }
                });
            }
            if ui.button(l("Fermer", "Close")).clicked() {
                close = true;
            }
        });
        if let Some(i) = uninstall {
            self.addons.confirm = Some((i, true));
        }
        self.confirm_uninstall(ctx);
        if let Some(i) = install
            && let Err(e) = self.install_addon(&list[i].1)
        {
            self.error = Some(e);
        }
        self.addons.open = (!close).then_some((folder2, sel));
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
}
