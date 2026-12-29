//! LAY-04 v1.3 §2.8: File › Manage › Themes… (« Gérer thèmes pour
//! "<file>" »), in Browse and Layout mode. The list (*Nom du thème*,
//! *# de modèles*, *Thème par défaut*), a theme supplied with the
//! application (not made in the file, `18` absent) shown in brackets;
//! *Importer...*, *Renommer...*, *Dupliquer*, *Supprimer*, *Définir par
//! défaut*, *OK*, *Annuler*. Every action works on a copy of the file
//! (`fmstore::themes`); *OK* writes it back, *Annuler* drops it.

use std::hash::Hasher;

use eframe::egui::{self, Color32};
use fmstore::themes as th;

use crate::design::themes::{Import, checked, import_window, name_window, pick_source};
use crate::wpf::{self, at};
use crate::{App, i18n, tr};

fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

fn storage() -> fmstore::update::Layout {
    fmstore::update::Layout::default()
}

/// A file's bytes, to tell whether they changed.
fn digest(b: &[u8]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    h.write(b);
    h.finish()
}

/// The dialog while open.
#[derive(Default)]
pub struct Dialog {
    /// The file as the dialog sees it.
    work: Vec<u8>,
    /// The [`digest`] of the file it was opened on.
    opened: u64,
    sel: Option<u32>,
    /// The row last scrolled to.
    shown: Option<u32>,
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
        if self.remote_refuses(l("Gérer les thèmes", "Manage Themes")) {
            return;
        }
        let Some(d) = self.doc.as_ref() else { return };
        self.manage_themes = Some(Dialog {
            work: d.file.bytes().to_vec(),
            opened: digest(d.file.bytes()),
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
        let sel = rows.iter().find(|r| Some(r.id) == dl.sel);
        let [rename, duplicate, delete, default] = buttons(sel);
        let mut act = None;
        // VIS-84: capture pixels from `wpf::origin`. Modal (§2.8): OK
        // writes back a copy of the whole file.
        let shut = wpf::dialog(ctx, "bc_manage_themes", &title, [610.0, 336.0], |ui| {
            let o = wpf::origin(ui);
            let count = if i18n::french() {
                format!("{} élément(s)", rows.len())
            } else {
                format!("{} item(s)", rows.len())
            };
            crate::chrome::region(ui, at(o, [11.0, 42.0, 150.0, 15.0]), &count);
            wpf::text(ui, o, 11.0, 42.0, &count, wpf::INK);
            if let Some(e) = &dl.error {
                wpf::text(ui, o, 180.0, 42.0, e, Color32::from_rgb(190, 40, 40));
            }
            let frame = at(o, [11.0, 70.0, 589.0, 253.0]);
            wpf::list_box(ui, frame, crate::chrome::rgb(0x828790));
            crate::chrome::region(ui, frame, l("Liste de thèmes", "Theme list"));
            let columns = [
                (15.0, 259.0, l("Nom du thème", "Theme Name")),
                (274.0, 160.0, l("# de modèles", "# of Layouts")),
                (434.0, 160.0, l("Thème par défaut", "Default Theme")),
            ];
            wpf::header(ui, o, [15.0, 72.0, 581.0, 20.0], &columns);
            let list = at(o, [13.0, 92.0, 585.0, 230.0]);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
            egui::ScrollArea::vertical()
                .id_salt("bc_manage_themes_rows")
                .auto_shrink(false)
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    for r in &rows {
                        let size = egui::vec2(list.width(), 20.0);
                        let (line, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        let rr = line.with_max_y(line.bottom() - 1.0);
                        if dl.sel == Some(r.id) {
                            ui.painter()
                                .rect_filled(rr, 0.0, crate::chrome::rgb(0xDFF5FF));
                            if dl.shown != dl.sel {
                                ui.scroll_to_rect(line, None);
                                dl.shown = dl.sel;
                            }
                        }
                        let n = r.layouts.to_string();
                        let yes = if r.default { l("Oui", "Yes") } else { "" };
                        let name = format!("{} {n} {yes}", r.name);
                        let row = wpf::row(ui, rr, r.id);
                        row.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::ListItem, true, name.trim_end())
                        });
                        let mut hit = row.clicked();
                        for (x, w, s) in [
                            (10.0, 243.0, r.name.as_str()),
                            (269.0, 144.0, &n),
                            (429.0, 144.0, yes),
                        ] {
                            let c = egui::Rect::from_min_size(
                                rr.min + egui::vec2(x, 2.0),
                                egui::vec2(w, 15.0),
                            );
                            hit |= wpf::cell(ui, c, w, s, wpf::ROW_INK).clicked();
                        }
                        if hit {
                            dl.sel = Some(r.id);
                        }
                    }
                });
            let b = |x: f32, w: f32, s: &str, on: bool, default: bool| {
                wpf::button(ui, at(o, [x, 333.0, w, 22.0]), s, on, default).clicked()
            };
            if b(11.0, 72.0, l("Importer...", "Import..."), true, false) {
                act = Some(Act::Import);
            }
            if b(88.0, 82.0, l("Renommer...", "Rename..."), rename, false) {
                act = Some(Act::Rename);
            }
            if b(174.0, 72.0, l("Dupliquer", "Duplicate"), duplicate, false) {
                act = Some(Act::Duplicate);
            }
            if b(251.0, 72.0, l("Supprimer", "Delete"), delete, false) {
                act = Some(Act::Delete);
            }
            if b(
                329.0,
                110.0,
                l("Définir par défaut", "Set as Default"),
                default,
                false,
            ) {
                act = Some(Act::Default);
            }
            if b(452.0, 72.0, "OK", true, true) {
                act = Some(Act::Ok);
            }
            if b(529.0, 72.0, tr("Cancel"), true, false) {
                act = Some(Act::Cancel);
            }
            // In this dialog's own window on the desktop.
            sub_dialogs(ui.ctx(), &mut dl);
        });
        if shut {
            act = Some(Act::Cancel);
        }
        let who = fmp12::save::AUTHOR;
        let sel_row = rows.iter().find(|r| Some(r.id) == dl.sel);
        match (act, sel_row) {
            (Some(Act::Ok), _) => {
                let now = self.doc.as_ref().map(|d| digest(d.file.bytes()));
                if digest(&dl.work) == dl.opened {
                    return;
                }
                if now != Some(dl.opened) {
                    self.error = Some(
                        tr("The file has changed since Manage Themes was opened: the changes made to the themes were not kept.")
                            .into(),
                    );
                    return;
                }
                self.commit_themes(dl.work);
                return;
            }
            (Some(Act::Cancel), _) => return,
            (Some(Act::Import), _) => {
                if let Some((name, bytes)) = pick_source() {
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
        self.manage_themes = Some(dl);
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

/// *Définir le nom du thème*, « Importer thèmes » and the refusal alert,
/// over the dialog whose window `ctx` is drawing.
fn sub_dialogs(ctx: &egui::Context, dl: &mut Dialog) {
    let who = fmp12::save::AUTHOR;
    if let Some((id, mut name)) = dl.rename.take() {
        let (title, label) = ("Set Theme Name", "Enter a name for the theme:");
        match name_window(ctx, title, label, &mut name, dl.error.as_ref(), false) {
            Some(true) => {
                let r = th::rename_theme(&mut dl.work, id, name.trim(), who, storage());
                dl.error = r.err().map(|e| e.to_string());
            }
            Some(false) => {}
            None => dl.rename = Some((id, name)),
        }
    }
    if let Some(mut source) = dl.import.take() {
        match import_window(ctx, &mut source) {
            Some(true) => {
                let ids = checked(&source);
                match th::import_themes(&source.1, &mut dl.work, &ids, who, storage()) {
                    Ok(new) => dl.sel = new.last().copied().or(dl.sel),
                    Err(e) => dl.error = Some(e.to_string()),
                }
            }
            Some(false) => {}
            None => dl.import = Some(source),
        }
    }
    if let Some(msg) = dl.alert.clone() {
        let mut ok = false;
        egui::Modal::new(egui::Id::NULL.with("bc_manage_themes_alert")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label(&msg);
            ok = ui.button("OK").clicked();
            ok |= ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        });
        if ok {
            dl.alert = None;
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

#[cfg(test)]
#[path = "themes_tests.rs"]
mod tests;
