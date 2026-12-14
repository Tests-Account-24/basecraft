//! LAY-04 v1.3 §2.8: File › Manage › Themes… (« Gérer thèmes pour
//! "<file>" »), in Browse and Layout mode. The list (*Nom du thème*,
//! *# de modèles*, *Thème par défaut*), a theme supplied with the
//! application (not made in the file, `18` absent) shown in brackets;
//! *Importer...*, *Renommer...*, *Dupliquer*, *Supprimer*, *Définir par
//! défaut*, *OK*, *Annuler*. Every action works on a copy of the file
//! (`fmstore::themes`); *OK* writes it back, *Annuler* drops it.

use eframe::egui::{self, Color32};
use fmstore::themes as th;

use crate::{App, i18n, tr};

fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

fn storage() -> fmstore::update::Layout {
    fmstore::update::Layout::default()
}

/// A source file for *Importer...*: name, bytes, its themes and boxes.
type Import = (String, Vec<u8>, Vec<(th::Theme, bool)>);

/// The dialog while open.
#[derive(Default)]
pub struct Dialog {
    /// The file as the dialog sees it.
    work: Vec<u8>,
    sel: Option<u32>,
    /// *Renommer...*: the theme and the name being typed.
    rename: Option<(u32, String)>,
    /// *Importer...*: the source file's name, bytes, its themes and boxes.
    import: Option<Import>,
    /// *Supprimer* refused: the alert's text.
    alert: Option<String>,
    error: Option<String>,
}

/// One row of the list.
pub(crate) struct Row {
    pub id: u32,
    /// As shown: `[name]` for a theme supplied with the application.
    pub name: String,
    pub layouts: usize,
    pub default: bool,
    /// Made in a file (duplicated, saved as new, imported): `18` present.
    pub personal: bool,
}

/// T18: *Renommer...*, *Dupliquer*, *Supprimer*, *Définir par défaut*
/// enabled for the row selected (`None`: all greyed). A bracketed theme
/// cannot be renamed; the default cannot be made default again.
pub(crate) fn buttons(sel: Option<&Row>) -> [bool; 4] {
    match sel {
        None => [false; 4],
        Some(r) => [r.personal, true, true, !r.default],
    }
}

/// « “<theme>” ne peut pas être supprimé car il est utilisé par
/// “<layout>”. » (T21).
pub(crate) fn in_use_message(theme: &str, layout: &str) -> String {
    if i18n::french() {
        format!("“{theme}” ne peut pas être supprimé car il est utilisé par “{layout}”.")
    } else {
        format!("“{theme}” cannot be deleted because it is used by “{layout}”.")
    }
}

impl App {
    /// File › Manage › Themes…
    pub(crate) fn open_manage_themes(&mut self) {
        let Some(d) = self.doc.as_ref() else { return };
        self.manage_themes = Some(Dialog {
            work: d.file.bytes().to_vec(),
            ..Default::default()
        });
    }

    /// The file's layouts in order with their theme, the one being edited
    /// in Layout mode as it is now.
    fn layout_themes(&self) -> Vec<(String, u32)> {
        let Some(d) = self.doc.as_ref() else {
            return Vec::new();
        };
        d.db.layouts
            .iter()
            .filter(|l| l.is_layout())
            .map(|l| match self.designer.as_ref() {
                Some(ds) if ds.layout.id == l.id => (l.name.clone(), ds.layout.theme),
                _ => (l.name.clone(), l.theme),
            })
            .collect()
    }

    pub(crate) fn theme_rows(&self, work: &[u8]) -> Vec<Row> {
        let users = self.layout_themes();
        let default = th::default_theme(work).ok().flatten();
        th::read_theme_catalogue(work)
            .unwrap_or_default()
            .into_values()
            .map(|t| Row {
                id: t.id,
                name: if t.personal() {
                    t.name.clone()
                } else {
                    format!("[{}]", t.name)
                },
                layouts: users.iter().filter(|u| u.1 == t.id).count(),
                default: default == Some(t.id),
                personal: t.personal(),
            })
            .collect()
    }

    pub(crate) fn manage_themes_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dl) = self.manage_themes.take() else {
            return;
        };
        let rows = self.theme_rows(&dl.work);
        let file = self.doc.as_ref().map_or(String::new(), |d| d.name.clone());
        let title = if i18n::french() {
            format!("Gérer thèmes pour \"{file}\"")
        } else {
            format!("Manage Themes for \"{file}\"")
        };
        let blocked = dl.rename.is_some() || dl.import.is_some() || dl.alert.is_some();
        let sel = rows.iter().find(|r| Some(r.id) == dl.sel);
        let [rename, duplicate, delete, default] = buttons(sel);
        let mut act = None;
        egui::Window::new(title)
            .id(egui::Id::NULL.with("bc_manage_themes"))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                if blocked {
                    ui.disable();
                }
                ui.set_min_width(460.0);
                ui.label(if i18n::french() {
                    format!("{} élément(s)", rows.len())
                } else {
                    format!("{} item(s)", rows.len())
                });
                egui::Grid::new("bc_theme_rows")
                    .striped(true)
                    .num_columns(3)
                    .min_col_width(80.0)
                    .show(ui, |ui| {
                        ui.strong(l("Nom du thème", "Theme Name"));
                        ui.strong(l("# de modèles", "# of Layouts"));
                        ui.strong(l("Thème par défaut", "Default Theme"));
                        ui.end_row();
                        for r in &rows {
                            if ui.selectable_label(dl.sel == Some(r.id), &r.name).clicked() {
                                dl.sel = Some(r.id);
                            }
                            ui.label(r.layouts.to_string());
                            ui.label(if r.default { l("Oui", "Yes") } else { "" });
                            ui.end_row();
                        }
                    });
                if let Some(e) = &dl.error {
                    ui.colored_label(Color32::from_rgb(190, 40, 40), e);
                }
                ui.horizontal(|ui| {
                    let b = |ui: &mut egui::Ui, on: bool, s: &str| {
                        ui.add_enabled(on, egui::Button::new(s)).clicked()
                    };
                    if b(ui, true, l("Importer...", "Import...")) {
                        act = Some(Act::Import);
                    }
                    if b(ui, rename, l("Renommer...", "Rename...")) {
                        act = Some(Act::Rename);
                    }
                    if b(ui, duplicate, l("Dupliquer", "Duplicate")) {
                        act = Some(Act::Duplicate);
                    }
                    if b(ui, delete, l("Supprimer", "Delete")) {
                        act = Some(Act::Delete);
                    }
                    if b(ui, default, l("Définir par défaut", "Set as Default")) {
                        act = Some(Act::Default);
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        act = Some(Act::Ok);
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        act = Some(Act::Cancel);
                    }
                });
            });
        let who = fmp12::save::AUTHOR;
        let sel_row = rows.iter().find(|r| Some(r.id) == dl.sel);
        match (act, sel_row) {
            (Some(Act::Ok), _) => {
                self.commit_themes(dl.work);
                return;
            }
            (Some(Act::Cancel), _) => return,
            (Some(Act::Import), _) => {
                if let Some((name, bytes)) = crate::container::pick_file(false) {
                    // ADD-02: a file's own themes only (Claris themes are
                    // never copied).
                    match th::importable_themes(&bytes) {
                        Ok(cat) => {
                            let list = cat.into_iter().map(|t| (t, false)).collect();
                            dl.import = Some((name, bytes, list));
                            dl.error = None;
                        }
                        Err(e) => dl.error = Some(e.to_string()),
                    }
                }
            }
            (Some(Act::Rename), Some(r)) => {
                let name = r.name.clone();
                dl.rename = Some((r.id, name));
            }
            (Some(Act::Duplicate), Some(r)) => {
                match th::duplicate_theme(&mut dl.work, r.id, l("Copie", "Copy"), who, storage()) {
                    Ok(id) => dl.sel = Some(id),
                    Err(e) => dl.error = Some(e.to_string()),
                }
            }
            (Some(Act::Delete), Some(r)) => {
                let bare = match r.personal {
                    true => r.name.as_str(),
                    false => &r.name[1..r.name.len() - 1],
                };
                let user = self.layout_themes().into_iter().find(|u| u.1 == r.id);
                match user {
                    Some((layout, _)) => dl.alert = Some(in_use_message(bare, &layout)),
                    None => match th::delete_theme(&mut dl.work, r.id, storage()) {
                        Ok(Some(layout)) => dl.alert = Some(in_use_message(bare, &layout)),
                        Ok(None) => dl.sel = None,
                        Err(e) => dl.error = Some(e.to_string()),
                    },
                }
            }
            (Some(Act::Default), Some(r)) => {
                if let Err(e) = th::set_default_theme(&mut dl.work, r.id, storage()) {
                    dl.error = Some(e.to_string());
                }
            }
            _ => {}
        }
        self.theme_subdialogs(ctx, &mut dl);
        self.manage_themes = Some(dl);
    }

    /// *Définir le nom du thème*, « Importer thèmes » and the refusal
    /// alert, over the dialog.
    fn theme_subdialogs(&mut self, ctx: &egui::Context, dl: &mut Dialog) {
        let who = fmp12::save::AUTHOR;
        if let Some((id, mut name)) = dl.rename.take() {
            let (title, label) = ("Set Theme Name", "Enter a name for the theme:");
            let err = dl.error.clone();
            match crate::design::themes::name_window(ctx, title, label, &mut name, err.as_ref()) {
                Some(true) => {
                    let r = th::rename_theme(&mut dl.work, id, name.trim(), who, storage());
                    dl.error = r.err().map(|e| e.to_string());
                }
                Some(false) => {}
                None => dl.rename = Some((id, name)),
            }
        }
        if let Some((name, bytes, mut list)) = dl.import.take() {
            let mut done = None;
            egui::Window::new(tr("Import Themes"))
                .id(egui::Id::NULL.with("bc_manage_themes_import"))
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label(format!("{} “{name}”", tr("Themes in")));
                    ui.strong(l("Nom", "Name"));
                    for (t, on) in list.iter_mut() {
                        ui.checkbox(on, &t.name);
                    }
                    ui.horizontal(|ui| {
                        if ui.button(tr("Cancel")).clicked() {
                            done = Some(false);
                        }
                        // OK stays greyed until a box is checked.
                        let any = list.iter().any(|x| x.1);
                        if ui.add_enabled(any, egui::Button::new("OK")).clicked() {
                            done = Some(true);
                        }
                    });
                });
            match done {
                Some(true) => {
                    let ids: Vec<u32> = list.iter().filter(|x| x.1).map(|x| x.0.id).collect();
                    match th::import_themes(&bytes, &mut dl.work, &ids, who, storage()) {
                        Ok(new) => dl.sel = new.last().copied().or(dl.sel),
                        Err(e) => dl.error = Some(e.to_string()),
                    }
                }
                Some(false) => {}
                None => dl.import = Some((name, bytes, list)),
            }
        }
        if let Some(msg) = dl.alert.clone() {
            let mut ok = false;
            egui::Modal::new(egui::Id::NULL.with("bc_manage_themes_alert")).show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.label(&msg);
                ok = ui.button("OK").clicked();
            });
            if ok {
                dl.alert = None;
            }
        }
    }

    /// *OK*: the file takes the dialog's copy, when it changed.
    pub(crate) fn commit_themes(&mut self, work: Vec<u8>) {
        let Some(d) = self.doc.as_mut() else { return };
        if work == d.file.bytes() {
            return;
        }
        match d.file.replaced(work) {
            Ok(f) => {
                d.file = f;
                match fmp12::theme::themes(&d.file) {
                    Ok(t) => d.db.themes = t,
                    Err(e) => self.error = Some(e.to_string()),
                }
                self.dirty = true;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
}

#[derive(Clone, Copy)]
enum Act {
    Import,
    Rename,
    Duplicate,
    Delete,
    Default,
    Ok,
    Cancel,
}
