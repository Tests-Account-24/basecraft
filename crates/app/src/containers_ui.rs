//! REC-08 v1.6 §2.7: File › Manage › Containers (*Gérer les conteneurs*).
//!
//! - *Stockage*: the base folder (catalogue 38, entry 0) with *Créer…*,
//!   *Modifier…* (« Modifier le répertoire de base ») and *Supprimer*;
//!   *Transfert de données…* greyed on a local file (v1.8 §2.8).
//! - *Miniatures*: « Générer et stocker les miniatures des images » and
//!   *Stockage permanent* / *temporaire*, byte 16 of key `02 18`.
//!
//! Written to the file on OK, through `fmstore`.

use std::path::{Path, PathBuf};

use eframe::egui;
use eframe::egui::Color32;

use crate::wpf::{self, INK, INK_OFF, at};
use crate::{App, i18n};

fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

/// The dialog while open.
#[derive(Debug, Clone, Default)]
pub struct Dialog {
    pub tab: usize,
    /// The base folder (entry 0's path), `None` when there is none.
    pub folder: Option<String>,
    pub selected: bool,
    /// « Modifier le répertoire de base » open, with its path text.
    pub edit: Option<String>,
    /// A field stores its data externally (*Supprimer* greyed).
    pub external: bool,
    /// `None`: the file has no key `02 18` (the tab is greyed).
    pub thumbnails: Option<fmstore::file_options::Thumbnails>,
}

/// The base folder as the list shows it.
pub fn shown(folder: &str) -> String {
    format!(
        "[{}]/{folder}",
        l("emplacement de base de données", "database location")
    )
}

/// The alert when another file, `p`, has the place of a container's where
/// the database, or its copy, was to be saved.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn in_the_way(p: &Path) -> String {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let folder = p.parent().unwrap_or(p).display();
    if crate::i18n::french() {
        format!(
            "Rien n'a été enregistré : un autre fichier nommé « {name} » se trouve déjà dans le dossier {folder}, où doit aller un fichier de conteneur. Choisissez un autre dossier, ou déplacez ce fichier."
        )
    } else {
        format!(
            "Nothing was saved: another file named “{name}” is already in the folder {folder}, where a container's file goes. Choose another folder, or move that file."
        )
    }
}

/// The alert once a copy is written without the files `left`
/// ([`engine::Database::containers_left_behind`]).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn left_behind(left: &[String]) -> String {
    let some = left.iter().take(10).map(|p| format!("\n{p}"));
    let more = if left.len() > 10 { "\n…" } else { "" };
    let some: String = some.chain([more.to_string()]).collect();
    let n = left.len();
    if crate::i18n::french() {
        format!(
            "Le fichier a été enregistré, mais {n} fichier(s) de conteneurs conservé(s) à l'extérieur n'ont pas pu être lus et ne sont pas dans le nouveau dossier. Copiez-les vous-même :{some}"
        )
    } else {
        format!(
            "The file was saved, but {n} container file(s) kept outside it could not be read and are not in the new folder. Copy them yourself:{some}"
        )
    }
}

/// Reads the container files the database `db`, the file `path`, keeps
/// outside: in its own folder and those the user agreed to for it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_outside(db: &mut engine::Database, path: &Path) {
    let agreed = crate::prefs::get().container_folders;
    let own = agreed.iter().filter_map(|l| l.split_once('\t'));
    db.container_folders = own
        .filter(|(f, _)| Path::new(f) == path)
        .map(|(_, d)| d.into())
        .collect();
    if let Some(dir) = path.parent() {
        db.read_external_containers(dir);
    }
}

impl App {
    /// The file open keeps container files in folders outside its own that
    /// the user has not agreed to: asked before anything is read there.
    pub(crate) fn container_question(&mut self, ctx: &egui::Context) {
        if !self.messages.is_empty() || self.security.login.is_some() {
            return;
        }
        let Some(folders) = &self.container_ask else {
            return;
        };
        let (mut yes, mut no) = (false, false);
        egui::Modal::new(egui::Id::NULL.with("container_folders")).show(ctx, |ui| {
            ui.set_max_width(480.0);
            ui.heading(l("Fichiers de conteneurs", "Container files"));
            ui.label(l(
                "Ce fichier conserve des fichiers de conteneurs hors de son dossier :",
                "This file keeps container files outside its own folder:",
            ));
            // ponytail: ten at most are asked about at once, the others
            // at the next opening.
            for f in folders {
                ui.monospace(f.display().to_string());
            }
            ui.label(l(
                "N'autorisez que des dossiers que vous connaissez. Un dossier d'un autre ordinateur reçoit votre identification Windows. Sans autorisation, ces fichiers ne sont pas affichés, leurs liens sont conservés et les nouveaux fichiers sont stockés dans la base de données.",
                "Allow only folders you know. A folder on another computer receives your Windows sign-in. Without it these files are not shown, their links are kept, and new files are stored in the database.",
            ));
            no = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            ui.horizontal(|ui| {
                yes = ui.button(l("Autoriser", "Allow")).clicked();
                no |= ui.button(l("Ne pas autoriser", "Don't Allow")).clicked();
            });
        });
        if !(yes || no) {
            return;
        }
        let folders = self.container_ask.take().unwrap_or_default();
        if yes {
            self.agree_container_folders(folders);
        }
    }

    /// The user chose or allowed `folders` for the open file's containers:
    /// remembered for this file, and read.
    fn agree_container_folders(&mut self, folders: Vec<PathBuf>) {
        let Some(d) = self.doc.as_mut() else { return };
        if let Some(path) = &d.path {
            let mut p = crate::prefs::get();
            for f in &folders {
                let line = format!("{}\t{}", path.display(), f.display());
                // One line of the settings file, or for this session only.
                let one = line.chars().filter(|c| c.is_control()).count() == 1;
                if one && !p.container_folders.contains(&line) {
                    p.container_folders.push(line);
                }
            }
            crate::prefs::set(p);
        }
        d.db.container_folders.extend(folders);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(dir) = d.path.as_deref().and_then(Path::parent) {
            d.db.read_external_containers(dir);
        }
    }

    /// File › Manage › Containers…: the dialog on the open file.
    pub(crate) fn open_containers(&mut self) {
        if self.remote_refuses(l("Gérer les conteneurs", "Manage Containers")) {
            return;
        }
        let Some(d) = self.doc.as_ref() else { return };
        let b = d.file.bytes();
        let folder = fmstore::containers::base_folder(b).unwrap_or_default();
        let external =
            d.db.tables
                .iter()
                .flat_map(|t| &t.fields)
                .any(|f| f.def.external_storage().is_some());
        self.containers = Some(Dialog {
            folder: (!folder.is_empty()).then_some(folder),
            external,
            thumbnails: fmp12::triggers::file_options(b)
                .ok()
                .flatten()
                .map(|o| o.thumbnails()),
            ..Dialog::default()
        });
    }

    pub(crate) fn containers_dialog(&mut self, ctx: &egui::Context) {
        let Some(dl) = self.containers.as_mut() else {
            return;
        };
        let mut close = None;
        let title = l("Gérer les conteneurs", "Manage Containers");
        let shut = wpf::dialog(ctx, "containers", title, [480.0, 360.0], |ui| {
            // Client coordinates (the title bar is above them).
            let o = ui.max_rect().min;
            let names = [l("Stockage", "Storage"), l("Miniatures", "Thumbnails")];
            let page = at(o, [11.0, 41.0, 458.0, 270.0]);
            wpf::tab_captions(ui, o, 13.0, 21.0, &names, dl.tab);
            if let Some(i) = wpf::tabs(ui, o, 13.0, 21.0, &names, dl.tab, page) {
                dl.tab = i;
            }
            if dl.tab == 0 {
                storage_tab(ui, o, dl);
            } else {
                thumbnails_tab(ui, o, dl);
            }
            if wpf::button(ui, at(o, [304.0, 326.0, 75.0, 22.0]), "OK", true, true).clicked() {
                close = Some(true);
            }
            let r = at(o, [389.0, 326.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Annuler", "Cancel"), true, false).clicked() {
                close = Some(false);
            }
        });
        if let Some(path) = self.containers.as_mut().and_then(|d| d.edit.as_mut()) {
            let mut done = None;
            let title = l("Modifier le répertoire de base", "Edit Base Directory");
            let shut = wpf::dialog(ctx, "containers_base", title, [430.0, 210.0], |ui| {
                done = base_directory(ui, path);
            });
            if shut {
                done = Some(false);
            }
            if let Some(ok) = done
                && let Some(d) = self.containers.as_mut()
            {
                let path = d.edit.take().unwrap_or_default();
                if ok && !path.trim().is_empty() {
                    d.folder = Some(path);
                    d.selected = true;
                }
            }
            return;
        }
        if shut {
            close = Some(false);
        }
        let Some(ok) = close else { return };
        let Some(dl) = self.containers.take() else {
            return;
        };
        if ok {
            self.save_containers(&dl);
        }
    }

    /// OK: the base folder and the thumbnails option into the file.
    fn save_containers(&mut self, dl: &Dialog) {
        let Some(d) = self.doc.as_mut() else { return };
        let lay = fmstore::update::Layout::default();
        let mut b = d.file.bytes().to_vec();
        let old = fmstore::containers::base_folder(&b).unwrap_or_default();
        let new = dl.folder.clone().unwrap_or_default();
        let mut changed = false;
        let changed_base = new != old;
        if changed_base {
            if let Err(e) = fmstore::containers::set_base_folder(&mut b, dl.folder.as_deref(), lay)
            {
                self.error = Some(e.to_string());
                return;
            }
            changed = true;
        }
        if let Some(t) = dl.thumbnails
            && let Some(mut o) = fmp12::triggers::file_options(&b).ok().flatten()
            && o.thumbnails() != t
        {
            o.set_thumbnails(t);
            if let Err(e) = fmstore::file_options::write_file_options(&mut b, &o, lay) {
                self.error = Some(format!("{e:?}"));
                return;
            }
            changed = true;
        }
        if !changed {
            return;
        }
        match d.file.replaced(b) {
            Ok(f) => {
                d.file = f;
                d.db.base_folder = new;
                self.dirty = true;
                // The base folder typed here is the user's own choice.
                let dir = d.path.as_deref().and_then(Path::parent);
                let dir = dir.unwrap_or(Path::new(""));
                let base = d.db.container_base(dir);
                let inside = std::path::absolute(dir).is_ok_and(|dir| base.starts_with(dir));
                if changed_base && !inside {
                    self.agree_container_folders(vec![base]);
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
}

fn storage_tab(ui: &mut egui::Ui, o: egui::Pos2, dl: &mut Dialog) {
    let caption = l("Répertoires de base :", "Base Directories:");
    wpf::text(ui, o, 24.0, 56.0, caption, INK);
    let list = at(o, [24.0, 76.0, 432.0, 150.0]);
    ui.painter().rect_filled(list, 0.0, Color32::WHITE);
    wpf::list_box(ui, list, wpf::TAB_LINE);
    if let Some(f) = &dl.folder {
        let r = at(o, [25.0, 77.0, 430.0, 20.0]);
        if dl.selected {
            ui.painter()
                .rect_filled(r, 0.0, crate::chrome::rgb(0xCCE8FF));
        }
        let text = shown(f);
        let row = wpf::row(ui, r, "containers_folder");
        // (Its text, over the row, takes the clicks there.)
        let r = r.shrink2(egui::vec2(4.0, 0.0));
        let name = wpf::text_in(ui, r, &text, &text, wpf::ROW_INK);
        if row.clicked() || name.clicked() {
            dl.selected = true;
        }
    }
    let sel = dl.selected && dl.folder.is_some();
    // ponytail: one base folder (entry 0); « Créer… » is greyed once it exists.
    let b = |x: f32| at(o, [x, 236.0, 90.0, 22.0]);
    if wpf::button(
        ui,
        b(24.0),
        l("Créer…", "Create…"),
        dl.folder.is_none(),
        false,
    )
    .clicked()
    {
        dl.edit = Some(String::new());
    }
    if wpf::button(ui, b(122.0), l("Modifier…", "Edit…"), sel, false).clicked() {
        dl.edit = dl.folder.clone();
    }
    // Removing it while a field stores externally would lose its files'
    // folder: greyed then.
    let del = sel && !dl.external;
    if wpf::button(ui, b(220.0), l("Supprimer", "Delete"), del, false).clicked() {
        dl.folder = None;
        dl.selected = false;
    }
    // v1.8 §2.8: greyed on a local file, even with external data (🔸
    // presumably enabled for a hosted file).
    let r = at(o, [316.0, 270.0, 140.0, 22.0]);
    let caption = l("Transfert de données…", "Transfer Data…");
    wpf::button(ui, r, caption, false, false);
}

fn thumbnails_tab(ui: &mut egui::Ui, o: egui::Pos2, dl: &mut Dialog) {
    let on = dl.thumbnails.is_some();
    let note = l(
        "Pour améliorer les performances, les miniatures sont générées et transférées sur le réseau lorsque vous accédez à des images volumineuses situées dans une base de données distante.",
        "To improve performance, thumbnails are generated and transferred over the network when you access large images in a remote database.",
    );
    wpf::para(ui, at(o, [24.0, 56.0, 432.0, 48.0]), note);
    let mut t = dl.thumbnails.unwrap_or_default();
    let caption = l(
        "Générer et stocker les miniatures des images",
        "Generate and store thumbnails of images",
    );
    wpf::check(ui, o, 24.0, 116.0, caption, &mut t.generate, on);
    let radios = on && t.generate;
    let caption = l("Stockage permanent", "Permanent storage");
    if wpf::radio(ui, o, 44.0, 142.0, caption, t.permanent, radios) {
        t.permanent = true;
    }
    let caption = l("Stockage temporaire", "Temporary storage");
    if wpf::radio(ui, o, 44.0, 164.0, caption, !t.permanent, radios) {
        t.permanent = false;
    }
    let note = l(
        "Le stockage temporaire est vidé à la fermeture de la base de données.",
        "Temporary storage is emptied when the database closes.",
    );
    wpf::text(ui, o, 64.0, 186.0, note, if radios { INK } else { INK_OFF });
    if on {
        dl.thumbnails = Some(t);
    }
}

/// « Modifier le répertoire de base »: the path and its examples. `Some`:
/// OK (`true`) or Annuler.
fn base_directory(ui: &mut egui::Ui, path: &mut String) -> Option<bool> {
    // Client coordinates (the title bar is above them).
    let o = ui.max_rect().min;
    let caption = l("Répertoire de base :", "Base directory:");
    wpf::text(ui, o, 16.0, 20.0, caption, INK);
    wpf::text_box(ui, at(o, [140.0, 17.0, 274.0, 21.0]), path, caption, true);
    wpf::text(ui, o, 16.0, 52.0, l("Exemples", "Examples"), INK);
    let lines = [
        (
            l("Chemin d'accès relatif", "Relative path"),
            l("nomRépertoire/", "folderName/"),
        ),
        (
            l("Chemin d'accès complet", "Full path"),
            l(
                "/Volumes/nomVolume/nomRépertoire/",
                "/Volumes/volumeName/folderName/",
            ),
        ),
        (
            "",
            l(
                "lettreLecteur:\\nomRépertoire\\",
                "driveLetter:\\folderName\\",
            ),
        ),
        (
            l("Chemin d'accès réseau", "Network path"),
            l(
                "\\\\nomOrdinateur\\nomPartage\\nomRépertoire\\",
                "\\\\computerName\\shareName\\folderName\\",
            ),
        ),
    ];
    for (i, (kind, ex)) in lines.into_iter().enumerate() {
        let y = 74.0 + 20.0 * i as f32;
        wpf::text(ui, o, 24.0, y, kind, INK_OFF);
        wpf::text(ui, o, 170.0, y, ex, INK_OFF);
    }
    if wpf::button(ui, at(o, [254.0, 176.0, 75.0, 22.0]), "OK", true, true).clicked() {
        return Some(true);
    }
    let r = at(o, [339.0, 176.0, 75.0, 22.0]);
    wpf::button(ui, r, l("Annuler", "Cancel"), true, false)
        .clicked()
        .then_some(false)
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::{NodeT, Queryable};

    use super::*;
    use crate::ui_tests::{harness_for, shop_app};

    /// REC-08 v1.6 B20–B22 through File › Manage › Containers: the
    /// defaults (no base folder in a new file, thumbnails on and
    /// temporary, *Transfert de données…* greyed); *Créer…* a base folder
    /// `fnd/`, thumbnails permanent (B22), OK; reopened, the folder and
    /// the option read back; thumbnails off (B21); *Supprimer*.
    #[test]
    fn manage_containers_flow() {
        use fmstore::file_options::Thumbnails;
        let mut h = harness_for(shop_app());
        h.run_steps(3);
        let file = |h: &egui_kittest::Harness<'_, App>| {
            let b = h.state().doc.as_ref().unwrap().file.bytes().to_vec();
            let o = fmp12::triggers::file_options(&b).unwrap().unwrap();
            (
                fmstore::containers::base_folder(&b).unwrap(),
                o.thumbnails(),
            )
        };
        assert_eq!(file(&h), (String::new(), Thumbnails::default()), "B20");
        h.state_mut().open_containers();
        h.run_steps(2);
        let d = h.state().containers.clone().unwrap();
        assert_eq!((d.folder, d.external), (None, false));
        let transfer = h.get_by_label(l("Transfert de données…", "Transfer Data…"));
        assert!(transfer.accesskit_node().is_disabled());
        h.get_by_label(l("Créer…", "Create…")).click();
        h.run_steps(2);
        assert_eq!(
            h.state().containers.as_ref().unwrap().edit.as_deref(),
            Some("")
        );
        h.get_by_label(l("Chemin d'accès relatif", "Relative path"));
        h.state_mut().containers.as_mut().unwrap().edit = Some("fnd/".into());
        // The second dialog's OK comes after the first's.
        h.get_all_by_label("OK").last().unwrap().click();
        h.run_steps(2);
        h.get_by_label(&shown("fnd/"));
        // REC-08 v1.8 §2.8: still greyed with a base folder selected.
        h.get_by_label(&shown("fnd/")).click();
        h.run_steps(2);
        let transfer = h.get_by_label(l("Transfert de données…", "Transfer Data…"));
        assert!(transfer.accesskit_node().is_disabled());
        h.get_all_by_label(l("Miniatures", "Thumbnails"))
            .last()
            .unwrap()
            .click();
        h.run_steps(2);
        h.get_by_label(l("Stockage permanent", "Permanent storage"))
            .click();
        h.run_steps(2);
        h.get_by_label("OK").click();
        h.run_steps(2);
        let b22 = Thumbnails {
            generate: true,
            permanent: true,
        };
        assert_eq!(file(&h), ("fnd/".into(), b22), "B22");
        assert!(h.state().dirty);
        assert_eq!(h.state().doc.as_ref().unwrap().db.base_folder, "fnd/");
        // B21: reopened, read back; thumbnails off.
        h.state_mut().open_containers();
        h.run_steps(2);
        let d = h.state().containers.clone().unwrap();
        assert_eq!(
            (d.folder.as_deref(), d.thumbnails),
            (Some("fnd/"), Some(b22))
        );
        h.get_all_by_label(l("Miniatures", "Thumbnails"))
            .last()
            .unwrap()
            .click();
        h.run_steps(2);
        let caption = l(
            "Générer et stocker les miniatures des images",
            "Generate and store thumbnails of images",
        );
        h.get_by_label(caption).click();
        h.run_steps(2);
        h.get_by_label("OK").click();
        h.run_steps(2);
        assert!(!file(&h).1.generate, "B21");
        // Supprimer, OK: no base folder.
        h.state_mut().open_containers();
        h.run_steps(2);
        // v1.8 §2.8: no folder is selected at first.
        for b in [l("Modifier…", "Edit…"), l("Supprimer", "Delete")] {
            assert!(h.get_by_label(b).accesskit_node().is_disabled(), "{b}");
        }
        h.get_by_label(&shown("fnd/")).click();
        h.run_steps(2);
        h.get_by_label(l("Supprimer", "Delete")).click();
        h.run_steps(2);
        h.get_by_label("OK").click();
        h.run_steps(2);
        assert_eq!(file(&h).0, "");
    }

    /// A database in `src` with one record, whose `a.txt` is in open storage:
    /// its path, its table and field, and where `a.txt` is.
    fn with_a_file_outside(src: &Path) -> (PathBuf, u32, u32, PathBuf) {
        use fmp12::containers::{Storage, set_field_storage};
        std::fs::create_dir_all(src).unwrap();
        let fix = fmp12::File::open(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fmp12/tests/fixtures/secure/plain/sec.fmp12"
        ))
        .unwrap();
        let secure = Storage::Secure {
            fewer_folders: false,
        };
        let open = set_field_storage(&fix, secure, Storage::Open).unwrap();
        let file = fmp12::File::from_bytes(open).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let (t, photo) = (db.tables[0].id, db.tables[0].fields[0].id);
        while !db.tables[0].records.is_empty() {
            db.tables[0].records.remove(0);
        }
        let r = db.new_record(t).unwrap();
        db.insert_file(t, r, photo, 1, "a.txt", b"mine".to_vec());
        let path = src.join("sec.fmp12");
        std::fs::write(&path, db.save(&file).unwrap()).unwrap();
        let placed = db.write_external_containers(src).unwrap();
        let a = placed.iter().find(|p| p.ends_with("a.txt")).unwrap();
        (path, t, photo, a.clone())
    }

    /// Save As, a copy and the Save a Copy as step where another file has
    /// a container's name: refused before anything is written. After a
    /// Save As, new files take their names from the new folder.
    #[test]
    fn another_file_in_a_containers_place_stops_the_save() {
        use fmstore::copies::CopyKind;
        let root = std::env::temp_dir().join(format!("basecraft-way-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (src, out) = (root.join("src"), root.join("out"));
        let (path, t, photo, a) = with_a_file_outside(&src);
        // Another `a.txt` where it goes in `out`.
        let theirs = out.join(a.strip_prefix(&src).unwrap());
        std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        std::fs::write(&theirs, "theirs").unwrap();

        let ctx = egui::Context::default();
        let mut app = App::default();
        app.open_path(&path);
        let target = out.join("sec.fmp12");
        let refused = |app: &mut App, what: &str| {
            let e = app.error.take().unwrap_or_default();
            let folder = theirs.parent().unwrap().display().to_string();
            assert!(e.contains("a.txt") && e.contains(&folder), "{what}: {e}");
            assert!(!target.exists(), "{what}");
            assert_eq!(std::fs::read(&theirs).unwrap(), b"theirs", "{what}");
            assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1, "{what}");
        };
        for kind in [CopyKind::Copy, CopyKind::Compacted, CopyKind::SelfContained] {
            app.save_to(&ctx, true, Some(target.clone()), kind, true);
            refused(&mut app, "copy");
        }
        let step = script::UiRequest::SaveCopy {
            path: Some(target.display().to_string()),
            kind: 1,
        };
        let answer = app.ui_request(&ctx, &step);
        assert!(matches!(
            answer,
            Some(script::Answer::Error(script::files::FILE_WRITE))
        ));
        refused(&mut app, "step");
        // Save asks where once the file could not be written.
        let save_as = |app: &mut App| {
            app.write_failed = true;
            crate::launch::SAVE_AS.with(|s| *s.borrow_mut() = Some(target.clone()));
            app.save_to(&ctx, false, None, CopyKind::Copy, true);
        };
        save_as(&mut app);
        refused(&mut app, "Save As");
        assert_eq!(app.doc.as_ref().unwrap().path.as_ref(), Some(&path));

        // The same file there is used.
        std::fs::write(&theirs, "mine").unwrap();
        save_as(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(app.doc.as_ref().unwrap().path.as_ref(), Some(&target));
        // A new file whose name only the new folder has.
        let taken = theirs.with_file_name("b.txt");
        std::fs::write(&taken, "theirs").unwrap();
        let d = app.doc.as_mut().unwrap();
        d.db.insert_file(t, 0, photo, 1, "b.txt", b"new".to_vec());
        app.save_to(&ctx, false, None, CopyKind::Copy, true);
        assert!(app.error.is_none(), "{:?}", app.error);
        assert_eq!(std::fs::read(&taken).unwrap(), b"theirs");
        assert_eq!(
            std::fs::read(theirs.with_file_name("b_1.txt")).unwrap(),
            b"new"
        );
        drop(app);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A deleted record's file goes when the database is written, not while
    /// a record is open, and not when the database is saved elsewhere.
    #[test]
    fn a_deleted_records_file_goes_with_it() {
        use fmstore::copies::CopyKind;
        let root = std::env::temp_dir().join(format!("basecraft-gone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (path, t, _, a) = with_a_file_outside(&root.join("src"));
        let ctx = egui::Context::default();
        let mut app = App::default();
        app.open_path(&path);
        app.doc.as_mut().unwrap().db.delete_records(t, &[0]);
        let r = app.doc.as_mut().unwrap().db.new_record(t).unwrap();
        app.save_to(
            &ctx,
            true,
            Some(root.join("src/copy.fmp12")),
            CopyKind::Copy,
            true,
        );
        assert!(a.exists(), "a copy");
        app.editing = Some((t, r));
        assert!(
            app.write(false, None, CopyKind::Copy, true),
            "{:?}",
            app.error
        );
        assert!(a.exists(), "a record is open");
        app.editing = None;
        app.dirty = true;
        app.flush();
        assert!(!app.dirty && !a.exists(), "{:?}", app.error);
        assert!(path.exists() && !a.parent().unwrap().exists());
        drop(app);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The file, or the folder it is in, moved while it is open: what it
    /// keeps outside goes where it is now. FileMaker makes the old folder
    /// again for it, where the moved file doesn't find it.
    #[test]
    fn files_outside_follow_a_moved_file() {
        use fmstore::copies::CopyKind;
        for what in ["folder", "file"] {
            let root = format!("basecraft-moved-{what}-{}", std::process::id());
            let root = std::env::temp_dir().join(root);
            let _ = std::fs::remove_dir_all(&root);
            let (src, out) = (root.join("src"), root.join("out"));
            let (path, t, photo, a) = with_a_file_outside(&src);
            let mut app = App::default();
            app.open_path(&path);
            let to = out.join("sec.fmp12");
            // (Windows keeps an open file where it is.)
            app.disk.unlock();
            if what == "folder" {
                std::fs::rename(&src, &out).unwrap();
            } else {
                std::fs::create_dir(&out).unwrap();
                std::fs::rename(&path, &to).unwrap();
            }
            let add = |app: &mut App, name: &str| {
                let d = app.doc.as_mut().unwrap();
                let r = d.db.new_record(t).unwrap();
                d.db.insert_file(t, r, photo, 1, name, b"new".to_vec());
                app.save_to(&egui::Context::default(), false, None, CopyKind::Copy, true);
                a.with_file_name(name)
            };
            let b = add(&mut app, "b.txt");
            assert!(!b.exists() && src.exists() == (what == "file"), "{what}");
            // Only the Mac and Linux say where the file is now.
            if !cfg!(unix) {
                assert!(app.error.is_some(), "{what}");
                std::fs::remove_dir_all(&root).unwrap();
                continue;
            }
            assert!(app.error.is_none(), "{what}: {:?}", app.error);
            let now = |p: &Path| out.join(p.strip_prefix(&src).unwrap());
            assert_eq!(std::fs::read(now(&b)).unwrap(), b"new", "{what}");
            assert_eq!(std::fs::read(now(&a)).unwrap(), b"mine", "{what}");
            // Also when another file has its old name by then.
            std::fs::create_dir_all(&src).unwrap();
            std::fs::write(&path, b"another").unwrap();
            let c = add(&mut app, "c.txt");
            assert!(app.error.is_none(), "{what}: {:?}", app.error);
            assert_eq!(std::fs::read(now(&c)).unwrap(), b"new", "{what}");
            assert!(!c.exists() && std::fs::read(&path).unwrap() == b"another");
            drop(app);
            // All are there when it is opened again.
            let mut app = App::default();
            app.open_path(&to);
            let all = &app.doc.as_ref().unwrap().db.tables[0].containers;
            let read = all.values().filter(|s| s.external_data.is_some());
            assert_eq!(read.count(), 3, "{what}");
            std::fs::remove_dir_all(&root).unwrap();
        }
    }

    /// A file whose base folder lies elsewhere on the disk: asked at
    /// opening, nothing read before; refused, asked again next time;
    /// allowed, read, and not asked again for this file.
    #[test]
    fn a_container_folder_elsewhere_is_asked_about() {
        const FIX: &str = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fmp12/tests/fixtures/secure/plain/sec.fmp12"
        );
        let root = std::env::temp_dir().join(format!("basecraft-elsewhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (dir, elsewhere) = (root.join("db"), root.join("elsewhere"));
        std::fs::create_dir_all(&dir).unwrap();
        let base = format!("{}/", elsewhere.display()).replace('\\', "/");
        // The fixture, its container files moved to `elsewhere`.
        let file = fmp12::File::open(FIX).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        db.read_external_containers(Path::new(FIX).parent().unwrap());
        db.base_folder.clone_from(&base);
        db.container_folders = vec![db.container_base(&dir)];
        assert!(!db.write_external_containers(&dir).unwrap().is_empty());
        let mut b = file.bytes().to_vec();
        fmstore::containers::set_base_folder(&mut b, Some(&base), Default::default()).unwrap();
        let path = dir.join("sec.fmp12");
        std::fs::write(&path, b).unwrap();

        let mut h = harness_for(App::default());
        let count = |db: &engine::Database| {
            let all = db.tables[0].containers.values();
            all.filter(|s| s.external_data.is_some()).count()
        };
        let whole = count(&db);
        assert!(whole > 0);
        let read = |h: &egui_kittest::Harness<'_, App>| count(&h.state().doc.as_ref().unwrap().db);
        let open = |h: &mut egui_kittest::Harness<'_, App>| {
            h.state_mut().load_path(&path);
            h.run_steps(3);
        };
        let title = l("Fichiers de conteneurs", "Container files");
        open(&mut h);
        h.get_by_label(title);
        h.get_by_label(&db.container_base(&dir).display().to_string());
        assert_eq!(read(&h), 0);
        h.get_by_label(l("Ne pas autoriser", "Don't Allow")).click();
        h.run_steps(3);
        assert!(h.query_by_label(title).is_none());
        assert_eq!(read(&h), 0);
        open(&mut h);
        h.get_by_label(l("Autoriser", "Allow")).click();
        h.run_steps(3);
        assert_eq!(read(&h), whole);
        open(&mut h);
        assert!(h.query_by_label(title).is_none());
        assert_eq!(read(&h), whole);
        drop(h);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
