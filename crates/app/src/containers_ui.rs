//! REC-08 v1.6 §2.7: File › Manage › Containers (*Gérer les conteneurs*).
//!
//! - *Stockage*: the base folder (catalogue 38, entry 0) with *Créer…*,
//!   *Modifier…* (« Modifier le répertoire de base ») and *Supprimer*;
//!   *Transfert de données…* greyed on a local file (v1.8 §2.8).
//! - *Miniatures*: « Générer et stocker les miniatures des images » and
//!   *Stockage permanent* / *temporaire*, byte 16 of key `02 18`.
//!
//! Written to the file on OK, through `fmstore`.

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

impl App {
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
            selected: !folder.is_empty(),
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
        if new != old {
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
        if wpf::row(ui, r, "containers_folder").clicked() {
            dl.selected = true;
        }
        wpf::text_in(
            ui,
            r.shrink2(egui::vec2(4.0, 0.0)),
            &text,
            &text,
            wpf::ROW_INK,
        );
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
        h.get_by_label(l("Supprimer", "Delete")).click();
        h.run_steps(2);
        h.get_by_label("OK").click();
        h.run_steps(2);
        assert_eq!(file(&h).0, "");
    }
}
