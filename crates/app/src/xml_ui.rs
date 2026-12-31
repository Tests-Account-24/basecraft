//! IO-07 §2.1, §2.5.7: Tools › Save a Copy as XML…, the dialog, each
//! file's XML and the summary of several files.
//!
//! ponytail: the options whose effect the spec leaves open (analysis
//! details, binary data, one file per catalogue) are greyed. No VIS sheet:
//! the rectangles are BaseCraft's.

// The browser build has one file, and no file system.
#![cfg_attr(target_arch = "wasm32", allow(dead_code, unused_imports))]

use std::path::{Path, PathBuf};

use eframe::egui;

use crate::wpf::{self, at};
use crate::{App, i18n};

fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

/// The checklist's labels, by catalogue. Read in FileMaker (§2.1): file
/// access, accounts, library, functions, menu sets, relationships, value
/// lists, menus, layouts, metadata, occurrences, privileges; 🔸 the
/// others. The two that make no part of BaseCraft's document are left out,
/// except the library, read in the list.
const LABELS: [(&str, &str, &str); 19] = [
    ("FileAccessCatalog", "Accès au fichier", "File Access"),
    ("AccountsCatalog", "Comptes", "Accounts"),
    ("LibraryCatalog", "Données de bibliothèque", "Library Data"),
    ("CustomFunctionsCatalog", "Fonctions", "Functions"),
    (
        "CustomMenuSetCatalog",
        "Jeux de menus personnalisés",
        "Custom Menu Sets",
    ),
    ("RelationshipCatalog", "Liens", "Relationships"),
    ("ValueListCatalog", "Listes de valeurs", "Value Lists"),
    ("CustomMenuCatalog", "Menus personnalisés", "Custom Menus"),
    ("LayoutCatalog", "Modèles", "Layouts"),
    ("Metadata", "Métadonnées", "Metadata"),
    (
        "TableOccurrenceCatalog",
        "Occurrences de table",
        "Table Occurrences",
    ),
    ("PrivilegeSetsCatalog", "Privilèges", "Privilege Sets"),
    (
        "ExtendedPrivilegesCatalog",
        "Privilèges étendus",
        "Extended Privileges",
    ),
    (
        "BaseDirectoryCatalog",
        "Répertoires de base",
        "Base Directories",
    ),
    ("FieldCatalog", "Rubriques", "Fields"),
    ("ScriptCatalog", "Scripts", "Scripts"),
    (
        "ExternalDataSourceCatalog",
        "Sources de données externes",
        "External Data Sources",
    ),
    ("BaseTableCatalog", "Tables", "Tables"),
    ("ThemeCatalog", "Thèmes", "Themes"),
];

/// The dialog: the files that can be saved and the catalogues, checked.
pub(crate) struct Dialog {
    files: Vec<crate::ddr::Listed>,
    catalogs: [bool; LABELS.len()],
}

impl Dialog {
    fn without(&self) -> Vec<&'static str> {
        let off = LABELS.iter().zip(self.catalogs).filter(|(_, on)| !on);
        off.map(|(x, _)| x.0).collect()
    }
}

/// §2.5.7: the summary, each `(file, its XML)`. LF line ends as §2.2.
fn summary(files: &[(PathBuf, PathBuf)], date: &str, time: &str) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('"', "&quot;")
    };
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<FMPReport CreationDate=\"{}\" CreationTime=\"{}\" type=\"Summary\" version=\"{}\" membercount=\"{}\">\n",
        esc(date),
        esc(time),
        fmstore::xmlcopy::VERSION,
        files.len()
    );
    for (f, xml) in files {
        let mut dir = f
            .parent()
            .unwrap_or(Path::new(""))
            .to_string_lossy()
            .into_owned();
        dir.push(std::path::MAIN_SEPARATOR);
        let name = f.file_name().unwrap_or_default().to_string_lossy();
        s += &format!(
            "\t<File name=\"{}\" path=\"{}\">\n\t\t<XML path=\"{}\"></XML>\n\t</File>\n",
            esc(&name),
            esc(&dir),
            esc(&xml.to_string_lossy())
        );
    }
    s + "</FMPReport>\n"
}

impl App {
    /// Tools › Save a Copy as XML… (IO-07 §2.1).
    pub(crate) fn save_xml(&mut self) {
        // IO-07 §2: files open with full access only.
        if self.doc.as_ref().is_some_and(|d| !d.db.full_access()) {
            return self.deny();
        }
        let ok = self.commit_record();
        if !self.or_later(ok, App::save_xml) {
            return;
        }
        let Some(d) = self.doc.as_mut() else { return };
        if let Some(ds) = self.designer.as_mut() {
            ds.apply(d);
        }
        self.with_open_files(|a| {
            a.app15.xml = Some(Dialog {
                files: a.listed_files(),
                catalogs: [true; LABELS.len()],
            });
        });
    }

    /// This window's file as it would be saved, as `fmstore::xmlcopy`
    /// writes it, with its incomplete steps; the open file is not written.
    fn xml_copy(&self, without: &[&str]) -> Result<(String, Vec<String>), String> {
        let d = self.doc.as_ref().ok_or("")?;
        let scripts = match (&self.engine, self.workspace.dirty) {
            (_, true) => Some(&self.workspace.scripts),
            (Some(e), false) => Some(&e.scripts),
            (None, false) => None,
        };
        let f = crate::saved_bytes(d, scripts.map(Vec::as_slice))
            .and_then(|b| d.file.replaced(b))
            .map_err(|e| e.to_string())?;
        let name = format!("{}.fmp12", d.name);
        script::xmlcopy::save_as_xml_listing(&f, &name, false, false, without)
    }

    pub(crate) fn xml_copy_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.app15.xml.take() else {
            return;
        };
        let mut done = None;
        let title = l("Enregistrer une copie au format XML", "Save a Copy as XML");
        let shut = wpf::dialog(ctx, "app15_xml", title, [585.0, 470.0], |ui| {
            let o = wpf::origin(ui);
            let intro = l(
                "Créez un fichier XML pour chaque base de données sélectionnée afin de détailler son schéma. Seules les bases de données ouvertes avec des privilèges Accès intégral peuvent être enregistrées. Sélectionnez les catalogues à inclure et s'il faut également diviser les fichiers XML par catalogue.",
                "Create an XML file for each selected database to detail its schema. Only databases opened with Full Access privileges can be saved. Select the catalogs to include and whether to also split the XML files by catalog.",
            );
            wpf::para_lines(ui, at(o, [11.0, 42.0, 560.0, 45.0]), intro, intro);
            let files = l("Fichiers disponibles :", "Available Files:");
            let cats = l("Catalogues à inclure :", "Catalogs to Include:");
            let b = &mut dlg.catalogs;
            let rows = LABELS.iter().zip(b).map(|(x, on)| (l(x.1, x.2), on));
            let names = (dlg.files.iter_mut()).map(|f| (f.name.as_str(), &mut f.on));
            list(ui, at(o, [11.0, 115.0, 276.0, 225.0]), files, names);
            list(ui, at(o, [299.0, 115.0, 276.0, 225.0]), cats, rows);
            for (y, s, mut on) in [
                (
                    352.0,
                    l(
                        "Inclure les détails pour les outils d'analyse",
                        "Include details for analysis tools",
                    ),
                    false,
                ),
                (
                    374.0,
                    l(
                        "Enregistrer les données binaires de chaque objet de modèle sous son nœud",
                        "Save binary data of each layout object under its node",
                    ),
                    false,
                ),
                (
                    396.0,
                    l(
                        "Pour chaque base de données, créer un fichier XML distinct pour chaque catalogue",
                        "For each database, create a separate XML file for each catalog",
                    ),
                    false,
                ),
                (
                    418.0,
                    l(
                        "Ouvrir automatiquement le récapitulatif après sa création",
                        "Automatically open summary when done",
                    ),
                    true,
                ),
            ] {
                wpf::check(ui, o, 11.0, y, s, &mut on, false);
            }
            let any = dlg.files.iter().any(|f| f.on);
            let b = |x: f32, s: &str, on: bool, default: bool| {
                wpf::button(ui, at(o, [x, 459.0, 75.0, 22.0]), s, on, default).clicked()
            };
            if b(419.0, l("Créer", "Create"), any, true) {
                done = Some(true);
            }
            if b(500.0, l("Annuler", "Cancel"), true, false) {
                done = Some(false);
            }
        });
        if shut {
            done = Some(false);
        }
        match done {
            Some(true) => self.with_open_files(move |a| a.create_xml(&dlg)),
            Some(false) => {}
            None => self.app15.xml = Some(dlg),
        }
    }

    /// *Créer*: « Enregistrer le rapport »; one file goes there, several
    /// go beside their files and their summary there (§2.5.7).
    #[cfg(not(target_arch = "wasm32"))]
    fn create_xml(&mut self, dlg: &Dialog) {
        let without = dlg.without();
        let mut out = Vec::new();
        let mut incomplete = Vec::new();
        for a in self.checked_files(&dlg.files) {
            let Some(d) = a.doc.as_ref() else { continue };
            match a.xml_copy(&without) {
                Ok((x, steps)) => {
                    out.push((d.name.clone(), d.path.clone(), x));
                    incomplete.extend(steps);
                }
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        }
        let Some(first) = out.first() else { return };
        let Some(to) = crate::launch::save_file(
            rfd::FileDialog::new()
                .set_title(l("Enregistrer le rapport", "Save Report"))
                .add_filter("XML (*.xml)", &["xml"])
                .set_file_name(format!("{}.xml", first.0)),
        ) else {
            return;
        };
        let write = |p: &Path, s: &str| {
            fmstore::session::write_atomic(p, s.as_bytes()).map_err(|e| e.to_string())
        };
        if let [(_, _, xml)] = out.as_slice() {
            match write(&to, xml) {
                Ok(()) => self.error = incomplete_steps(&incomplete),
                Err(e) => self.error = Some(e),
            }
            return;
        }
        // A file never saved has no folder: the summary's.
        let files: Vec<PathBuf> = out
            .iter()
            .map(|(name, path, _)| {
                let p = path.clone();
                let p = p.unwrap_or_else(|| to.with_file_name(format!("{name}.fmp12")));
                std::path::absolute(&p).unwrap_or(p)
            })
            .collect();
        let paths = fmstore::xmlcopy::report_xml_paths(&files, &|p| p.exists());
        let (date, time) = self.ddr_now();
        let pairs: Vec<_> = files.into_iter().zip(paths).collect();
        let done = pairs
            .iter()
            .zip(&out)
            .try_for_each(|((_, p), (_, _, xml))| write(p, xml))
            .and_then(|()| write(&to, &summary(&pairs, &date, &time)));
        match done {
            Ok(()) => {
                self.error = incomplete_steps(&incomplete);
                crate::script_ui::open_file(&to);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// The browser saves this window's file.
    #[cfg(target_arch = "wasm32")]
    fn create_xml(&mut self, dlg: &Dialog) {
        let name = self.doc.as_ref().map_or("", |d| d.name.as_str());
        let name = format!("{name}.xml");
        match self.xml_copy(&dlg.without()) {
            Ok((xml, incomplete)) => {
                self.error = incomplete_steps(&incomplete);
                wasm_bindgen_futures::spawn_local(async move {
                    if let Some(h) = rfd::AsyncFileDialog::new()
                        .set_file_name(&name)
                        .save_file()
                        .await
                    {
                        let _ = h.write(xml.as_bytes()).await;
                    }
                });
            }
            Err(e) => self.error = Some(e),
        }
    }
}

/// What the user is told of the steps the copy does not hold whole (XML-D1
/// R30); `None` without any.
fn incomplete_steps(steps: &[String]) -> Option<String> {
    let title = l(
        "Certaines options de ces étapes de script ne sont pas dans la copie XML :",
        "Some options of these script steps are not in the XML copy:",
    );
    left_out(title, steps)
}

/// `title` with the first of `items` under it; `None` without any.
pub(crate) fn left_out(title: &str, items: &[String]) -> Option<String> {
    const SHOWN: usize = 8;
    let mut lines = vec![title.to_string()];
    lines.extend(items.iter().take(SHOWN).cloned());
    if items.len() > SHOWN {
        lines.push(format!("… (+{})", items.len() - SHOWN));
    }
    (!items.is_empty()).then(|| {
        lines.join(
            "
",
        )
    })
}

/// A captioned list of checked lines.
fn list<'a>(
    ui: &mut egui::Ui,
    r: egui::Rect,
    caption: &str,
    rows: impl Iterator<Item = (&'a str, &'a mut bool)>,
) {
    let o = r.min;
    wpf::ink(ui, o, 0.0, -17.0, caption, wpf::INK);
    wpf::list_box(ui, r, crate::chrome::rgb(0x828790));
    crate::chrome::region(ui, r, caption);
    let inner = r.shrink(2.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt(caption)
        .auto_shrink(false)
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            for (s, on) in rows {
                let size = egui::vec2(inner.width() - 17.0, 22.0);
                let (rr, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                wpf::check_bare(ui, at(rr.min, [4.0, 4.0, 16.0, 15.0]), s, on, true);
                wpf::text(ui, rr.min, 24.0, 3.0, s, wpf::ROW_INK);
            }
        });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    /// Every label's catalogue is one of the step's.
    #[test]
    fn labels_name_catalogs() {
        for (c, ..) in LABELS {
            assert!(fmstore::xmlcopy::CATALOGS.contains(&c), "{c}");
        }
    }

    /// §2.1, §2.5.7: one file without a catalogue unchecked; two files,
    /// each XML beside its file (a taken name gets « Copie ») and the
    /// summary in the file chosen.
    #[test]
    fn dialog_saves_files_and_summary() {
        let dir = std::env::temp_dir().join(format!("bc_xml_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = crate::ui_tests::shop_app();
        app.doc.as_mut().unwrap().path = Some(dir.join("a.fmp12"));
        app.doc.as_mut().unwrap().name = "a".into();
        let mut h = crate::ui_tests::harness_for(app);
        h.run_steps(2);
        let save = |h: &mut egui_kittest::Harness<'_, App>, off: Option<&str>, to: &Path| {
            use egui_kittest::kittest::Queryable;
            h.state_mut().save_xml();
            h.run_steps(3);
            if let Some(s) = off {
                let is_box = egui::accesskit::Role::CheckBox;
                h.get_by_role_and_label(is_box, s).click();
                h.run_steps(2);
            }
            crate::launch::SAVE_AS.with(|s| *s.borrow_mut() = Some(to.to_path_buf()));
            h.get_by_label(l("Créer", "Create")).click();
            h.run_steps(3);
            assert!(h.state().app15.xml.is_none());
            assert_eq!(h.state().error, None);
            std::fs::read_to_string(to).unwrap()
        };
        let all = save(&mut h, None, &dir.join("one.xml"));
        assert!(all.contains("<ValueListCatalog") && all.contains("<StepsForScripts"));
        let some = save(
            &mut h,
            Some(l("Listes de valeurs", "Value Lists")),
            &dir.join("one.xml"),
        );
        assert!(!some.contains("<ValueListCatalog") && some.contains("<StepsForScripts"));

        let mut other = crate::ui_tests::shop_app();
        other.doc.as_mut().unwrap().path = Some(dir.join("b.fmp12"));
        other.doc.as_mut().unwrap().name = "b".into();
        h.state_mut().others.push(other);
        std::fs::write(dir.join("b.xml"), "kept").unwrap();
        let s = save(&mut h, None, &dir.join("sum.xml"));
        assert!(s.contains("type=\"Summary\" version=\"2.3.0.0\" membercount=\"2\""));
        assert!(s.contains("<File name=\"b.fmp12\"") && s.contains("b Copie.xml"));
        for (f, name) in [("a.xml", "a.fmp12"), ("b Copie.xml", "b.fmp12")] {
            let x = std::fs::read_to_string(dir.join(f)).unwrap();
            assert!(x.contains(&format!("File=\"{name}\"")), "{f}");
        }
        assert_eq!(std::fs::read(dir.join("b.xml")).unwrap(), b"kept");
        h.state_mut().others.clear();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Files a, b and c open, saved in a folder of their own.
    fn three_files(test: &str) -> (PathBuf, egui_kittest::Harness<'static, App>) {
        let dir = std::env::temp_dir().join(format!("bc_{test}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let [mut a, b, c] = ["a", "b", "c"].map(|n| {
            let mut app = crate::ui_tests::shop_app();
            let d = app.doc.as_mut().unwrap();
            d.path = Some(dir.join(format!("{n}.fmp12")));
            d.name = n.into();
            app
        });
        a.others = vec![b, c];
        let mut h = crate::ui_tests::harness_for(a);
        h.run_steps(2);
        (dir, h)
    }

    /// Clicks *Créer* and gives the folder's files, sorted.
    fn create(h: &mut egui_kittest::Harness<'_, App>, dir: &Path, to: &str) -> Vec<String> {
        use egui_kittest::kittest::Queryable;
        crate::launch::SAVE_AS.with(|s| *s.borrow_mut() = Some(dir.join(to)));
        h.get_by_label(l("Créer", "Create")).click();
        h.run_steps(3);
        let mut all: Vec<_> = (std::fs::read_dir(dir).unwrap())
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }

    type Open = fn(&mut App);
    const DIALOGS: [(&str, Open); 2] = [("xml", App::save_xml), ("ddr", App::open_ddr)];

    /// A file closed while the dialog is open takes no other file's check
    /// mark with it: c, unchecked, is not saved.
    #[test]
    fn closed_file_keeps_the_others_checks() {
        use egui_kittest::kittest::Queryable;
        for (what, open) in DIALOGS {
            let (dir, mut h) = three_files(&format!("closed_{what}"));
            open(h.state_mut());
            h.run_steps(3);
            let is_box = egui::accesskit::Role::CheckBox;
            h.get_by_role_and_label(is_box, "c.fmp12").click();
            h.run_steps(2);
            h.state_mut().others[0].close_window();
            h.run_steps(2);
            assert_eq!(h.state().others.len(), 1);
            let all = create(&mut h, &dir, "one.out");
            assert!(!all.iter().any(|f| f.starts_with("c")), "{all:?}");
            match what {
                "xml" => assert_eq!(all, ["one.out"]),
                _ => assert!(all.contains(&"a_ddr".into()), "{all:?}"),
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// §2.1, §2.5.7: from the second file's window, the dialogs list and
    /// save every open file, and each file stays in its own window.
    #[test]
    fn second_window_lists_every_file() {
        use egui_kittest::kittest::Queryable;
        for (what, open) in DIALOGS {
            let (dir, mut h) = three_files(&format!("second_{what}"));
            open(&mut h.state_mut().others[0]);
            h.run_steps(3);
            let is_box = egui::accesskit::Role::CheckBox;
            for f in ["a.fmp12", "b.fmp12", "c.fmp12"] {
                h.get_by_role_and_label(is_box, f);
            }
            let all = create(&mut h, &dir, "sum.out");
            for f in ["a", "b", "c"] {
                let f = match what {
                    "xml" => format!("{f}.xml"),
                    _ => format!("{f}_ddr"),
                };
                assert!(all.contains(&f), "{f}: {all:?}");
            }
            let a = h.state();
            let apps = std::iter::once(a).chain(&a.others);
            let names: Vec<_> = apps.map(|a| &a.doc.as_ref().unwrap().name).collect();
            assert_eq!(names, ["a", "b", "c"]);
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
