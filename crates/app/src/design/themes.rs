//! Themes in Layout mode (LAY-04, ADD-02) through `fmstore::themes`:
//! BaseCraft's own theme on new layouts, Layouts › Change Theme… with
//! Import Themes… (a [`ThemeDialog`]: Cancel drops the import, OK keeps
//! it and gives the layout the selected theme), and the Inspector's Save
//! as New Style… (`save_style_to_theme`). Claris themes are never copied:
//! only a source file's personal themes are offered.
//!
//! LAY-04 v1.2 §2.7: the Inspector's style menu ([`Designer::style_menu`])
//! and theme menu ([`Designer::theme_menu`]) with their observed enabled
//! states, the name dialogs (*Définir le nom du style* / *du thème*),
//! *Restaurer modif. dans Style* (`themes::without_local`), *Enreg. sous
//! nv thème…* (`themes::save_as_new_theme`, the current layout only
//! switches) and *Renommer thème…* (`themes::rename_theme`). A theme
//! has unsaved changes (shown `Name*`) after Save as New Style until Save
//! Changes to Theme or Save as New Theme. 🔸 What *Enregistrer modif.
//! dans style actuel*, *Renommer style…*, *Supprimer style* and
//! *Restaurer modifications thème* store is not specified: the first is
//! greyed, the others shown as observed but do nothing.

use eframe::egui::{self, Color32};
use fmstore::themes::{self as th, ThemeDialog};
use fmstore::undo::Action;

use super::Designer;
use crate::Doc;
use crate::i18n::tr;

fn storage() -> fmstore::update::Layout {
    fmstore::update::Layout::default()
}

fn err(e: &dyn std::fmt::Display) -> String {
    e.to_string()
}

/// The dialogs' state.
#[derive(Default)]
pub(crate) struct Themes {
    /// Change Theme: the dialog, and its error.
    change: Option<(ThemeDialog, Option<String>)>,
    /// Import Themes: the source file's name and bytes, its personal
    /// themes with their boxes.
    import: Option<Import>,
    /// Save as New Style: object, name, error.
    style: Option<(u64, String, Option<String>)>,
    /// Set Theme Name: Rename Theme (else Save as New Theme), name, error.
    theme_name: Option<(bool, String, Option<String>)>,
    /// Themes with unsaved changes (§2.5: the Inspector shows `Name*`).
    pub(crate) dirty: std::collections::BTreeSet<u32>,
    /// What needs the document: OK in Change Theme, a style to save.
    todo: Option<Todo>,
}

/// A source file for Import Themes: name, bytes, offered themes and boxes.
type Import = (String, Vec<u8>, Vec<(th::Theme, bool)>);

enum Todo {
    Commit(ThemeDialog),
    Style(u64, String),
    /// Save as New Theme (`false`) or Rename Theme (`true`), the name.
    Theme(bool, String),
}

/// A name dialog (§2.7): `title`, `label`, the name box, an error, then
/// Cancel and OK (greyed while the name is empty). `Some(ok)` once closed.
pub(crate) fn name_window(
    ctx: &egui::Context,
    title: &'static str,
    label: &'static str,
    name: &mut String,
    error: Option<&String>,
) -> Option<bool> {
    let mut done = None;
    egui::Window::new(tr(title))
        .collapsible(false)
        .show(ctx, |ui| {
            ui.label(tr(label));
            ui.text_edit_singleline(name);
            if let Some(e) = error {
                ui.colored_label(Color32::from_rgb(190, 40, 40), e);
            }
            ui.horizontal(|ui| {
                if ui.button(tr("Cancel")).clicked() {
                    done = Some(false);
                }
                let ok = !name.trim().is_empty();
                if ui.add_enabled(ok, egui::Button::new(tr("OK"))).clicked() {
                    done = Some(true);
                }
            });
        });
    done
}

/// The file's theme for new layouts: BaseCraft's own
/// ([`th::basecraft_theme`]), added to the catalogue the first time.
fn basecraft_theme(bytes: &mut Vec<u8>) -> Result<u32, String> {
    let cat = th::read_theme_catalogue(bytes).map_err(|e| err(&e))?;
    if let Some((id, _)) = cat.iter().find(|(_, t)| t.internal_id == th::BASECRAFT_ID) {
        return Ok(*id);
    }
    th::add_theme(
        bytes,
        &th::basecraft_theme(),
        fmp12::save::AUTHOR,
        storage(),
    )
    .map_err(|e| err(&e))
}

/// Re-reads what the file's themes change: the layouts and the themes.
fn reload(d: &mut Doc, bytes: Vec<u8>) -> Result<(), String> {
    d.file = d.file.replaced(bytes).map_err(|e| err(&e))?;
    d.db.layouts = fmp12::layouts::layouts(&d.file).map_err(|e| err(&e))?;
    d.db.themes = fmp12::theme::themes(&d.file).map_err(|e| err(&e))?;
    super::reload_layouts(d);
    Ok(())
}

/// LAY-04: new layout `id` gets BaseCraft's theme.
pub(crate) fn theme_new_layout(d: &mut Doc, id: u32) -> Result<(), String> {
    let mut bytes = d.file.bytes().to_vec();
    let t = basecraft_theme(&mut bytes)?;
    fmstore::layouts::set_layout_theme(&mut bytes, id, t, fmp12::save::AUTHOR, storage())
        .map_err(|e| err(&e))?;
    reload(d, bytes)
}

impl Designer {
    /// Layouts › Change Theme…
    pub fn open_change_theme(&mut self, d: &Doc) {
        let dlg = ThemeDialog::begin(d.file.bytes(), Some(self.layout.theme));
        self.themes.change = Some((dlg, None));
    }

    /// Import Themes… from the file `name` (`bytes`): its personal themes.
    pub(crate) fn import_themes_from(&mut self, name: String, bytes: Vec<u8>) {
        let Some((_, e)) = self.themes.change.as_mut() else {
            return;
        };
        match th::importable_themes(&bytes) {
            Ok(list) => {
                let list = list.into_iter().map(|t| (t, false)).collect();
                self.themes.import = Some((name, bytes, list));
                *e = None;
            }
            Err(x) => *e = Some(err(&x)),
        }
    }

    /// The Inspector's Save as New Style… for object `id`.
    pub(super) fn open_save_style(&mut self, id: u64) {
        self.themes.style = Some((id, String::new(), None));
    }

    /// Change Theme, Import Themes and Save as New Style.
    pub(super) fn theme_dialogs(&mut self, ctx: &egui::Context) {
        self.change_theme_dialog(ctx);
        self.import_dialog(ctx);
        self.style_dialog(ctx);
    }

    fn change_theme_dialog(&mut self, ctx: &egui::Context) {
        let Some((mut dlg, error)) = self.themes.change.take() else {
            return;
        };
        let cat = th::read_theme_catalogue(&dlg.work).unwrap_or_default();
        let mut done = None;
        let mut import = false;
        egui::Window::new(tr("Change Theme"))
            .collapsible(false)
            .show(ctx, |ui| {
                ui.set_min_width(320.0);
                for personal in [false, true] {
                    if personal && cat.values().any(th::Theme::personal) {
                        ui.separator();
                        ui.label(tr("Custom themes"));
                    }
                    for (id, t) in cat.iter().filter(|t| t.1.personal() == personal) {
                        let on = dlg.selected == Some(*id);
                        if ui.selectable_label(on, &t.name).clicked() {
                            dlg.selected = Some(*id);
                        }
                    }
                }
                if let Some(e) = &error {
                    ui.colored_label(Color32::from_rgb(190, 40, 40), e);
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Import Themes…")).clicked() {
                        import = true;
                    }
                    if ui.button(tr("OK")).clicked() {
                        done = Some(true);
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        done = Some(false);
                    }
                });
            });
        match done {
            Some(true) => {
                self.themes.import = None;
                self.themes.todo = Some(Todo::Commit(dlg));
            }
            // ADD-02 §2.2: Cancel drops what was imported.
            Some(false) => {
                self.themes.import = None;
                dlg.cancel();
            }
            None => self.themes.change = Some((dlg, error)),
        }
        if import && let Some((name, bytes)) = crate::container::pick_file(false) {
            self.import_themes_from(name, bytes);
        }
    }

    fn import_dialog(&mut self, ctx: &egui::Context) {
        let Some((name, bytes, mut list)) = self.themes.import.take() else {
            return;
        };
        let mut done = None;
        egui::Window::new(tr("Import Themes"))
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(format!("{} “{name}”", tr("Themes in")));
                for (t, on) in list.iter_mut() {
                    ui.checkbox(on, &t.name);
                }
                ui.horizontal(|ui| {
                    // OK stays greyed until a box is checked.
                    let any = list.iter().any(|x| x.1);
                    if ui.add_enabled(any, egui::Button::new(tr("OK"))).clicked() {
                        done = Some(true);
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        done = Some(false);
                    }
                });
            });
        match done {
            Some(true) => {
                let ids: Vec<u32> = list.iter().filter(|x| x.1).map(|x| x.0.id).collect();
                if let Some((dlg, e)) = self.themes.change.as_mut() {
                    let who = fmp12::save::AUTHOR;
                    *e = dlg
                        .import(&bytes, &ids, who, storage())
                        .err()
                        .map(|x| err(&x));
                }
            }
            Some(false) => {}
            None => self.themes.import = Some((name, bytes, list)),
        }
    }

    fn style_dialog(&mut self, ctx: &egui::Context) {
        if let Some((id, mut name, error)) = self.themes.style.take() {
            let (title, label) = ("Set Style Name", "Enter a name for the style:");
            match name_window(ctx, title, label, &mut name, error.as_ref()) {
                Some(true) => self.themes.todo = Some(Todo::Style(id, name.trim().to_string())),
                Some(false) => {}
                None => self.themes.style = Some((id, name, error)),
            }
        }
        if let Some((rename, mut name, error)) = self.themes.theme_name.take() {
            let (title, label) = ("Set Theme Name", "Enter a name for the theme:");
            match name_window(ctx, title, label, &mut name, error.as_ref()) {
                Some(true) => {
                    self.themes.todo = Some(Todo::Theme(rename, name.trim().to_string()));
                }
                Some(false) => {}
                None => self.themes.theme_name = Some((rename, name, error)),
            }
        }
    }

    /// §2.7 the style menu of the selected objects `ids`: `own` when the
    /// (1, 1) block has local properties (Save as New Style, §2.5), `local`
    /// with any override (Revert Changes to Style).
    pub(super) fn style_menu(&mut self, ui: &mut egui::Ui, ids: &[u64], local: bool, own: bool) {
        let item = |ui: &mut egui::Ui, on: bool, label| {
            ui.add_enabled(on, egui::Button::new(tr(label))).clicked()
        };
        item(ui, false, "Save Changes to Current Style");
        if item(ui, own && ids.len() == 1, "Save as New Style…") {
            self.open_save_style(ids[0]);
        }
        item(ui, true, "Rename Style…");
        ui.separator();
        if item(ui, local, "Revert Changes to Style") {
            self.set_styles(ids, "revert", th::without_local);
        }
        item(ui, true, "Delete Style");
    }

    /// §2.7 the theme menu of the layout's theme `name`.
    pub(super) fn theme_menu(&mut self, ui: &mut egui::Ui, name: &str) {
        let theme = self.layout.theme;
        let dirty = self.themes.dirty.contains(&theme);
        let item = |ui: &mut egui::Ui, on: bool, label| {
            ui.add_enabled(on, egui::Button::new(tr(label))).clicked()
        };
        // BaseCraft stored the style in the theme already (§2.5).
        if item(ui, dirty, "Save Changes to Theme") {
            self.themes.dirty.remove(&theme);
        }
        if item(ui, dirty, "Save as New Theme…") {
            self.themes.theme_name = Some((false, String::new(), None));
        }
        if item(ui, !dirty, "Rename Theme…") {
            self.themes.theme_name = Some((true, name.to_string(), None));
        }
        ui.separator();
        item(ui, dirty, "Revert Theme Changes");
    }

    /// What the theme dialogs left for the document: the Change Theme
    /// commit (the imports, then the selected theme on the layout, one
    /// « Formatage » step), or a style saved to the layout's theme.
    pub fn theme_actions(&mut self, d: &mut Doc) {
        match self.themes.todo.take() {
            Some(Todo::Commit(dlg)) => {
                let selected = dlg.selected;
                let mut bytes = d.file.bytes().to_vec();
                let r = dlg
                    .commit(&mut bytes, None, fmp12::save::AUTHOR, storage())
                    .map_err(|e| err(&e))
                    .and_then(|()| {
                        d.file = d.file.replaced(bytes).map_err(|e| err(&e))?;
                        d.db.themes = fmp12::theme::themes(&d.file).map_err(|e| err(&e))?;
                        Ok(())
                    });
                if let Err(e) = r {
                    self.themes.change =
                        Some((ThemeDialog::begin(d.file.bytes(), selected), Some(e)));
                    return;
                }
                if let Some(t) = selected.filter(|t| *t != self.layout.theme) {
                    self.checkpoint_as(Action::Format);
                    self.layout.theme = t;
                    self.settle();
                }
            }
            Some(Todo::Style(id, name)) => match self.save_style(d, id, &name) {
                Ok(()) => {
                    self.themes.dirty.insert(self.layout.theme);
                }
                Err(e) => self.themes.style = Some((id, name, Some(e))),
            },
            Some(Todo::Theme(rename, name)) => {
                if let Err(e) = self.theme_named(d, rename, &name) {
                    self.themes.theme_name = Some((rename, name, Some(e)));
                }
            }
            None => {}
        }
    }

    /// §2.7 *Renommer thème…* (`rename`) or *Enreg. sous nv thème…*
    /// `name` on the layout's theme; a new theme goes to this layout only
    /// (« Formatage »), written with the layout.
    fn theme_named(&mut self, d: &mut Doc, rename: bool, name: &str) -> Result<(), String> {
        let (from, who) = (self.layout.theme, fmp12::save::AUTHOR);
        let mut bytes = d.file.bytes().to_vec();
        let new = if rename {
            th::rename_theme(&mut bytes, from, name, who, storage()).map_err(|e| err(&e))?;
            None
        } else {
            let id = th::save_as_new_theme(&mut bytes, from, name, who, storage())
                .map_err(|e| err(&e))?;
            Some(id)
        };
        d.file = d.file.replaced(bytes).map_err(|e| err(&e))?;
        d.db.themes = fmp12::theme::themes(&d.file).map_err(|e| err(&e))?;
        if let Some(id) = new {
            self.themes.dirty.remove(&from);
            self.checkpoint_as(Action::Format);
            self.layout.theme = id;
            self.settle();
        }
        Ok(())
    }

    /// LAY-04 §2.5 on object `id`: the layout is saved into the file, then
    /// `fmstore::themes::save_style_to_theme` makes the style and the
    /// object takes it (one « Formatage » step).
    fn save_style(&mut self, d: &mut Doc, id: u64, name: &str) -> Result<(), String> {
        let before = self.layout.clone();
        self.apply(d);
        let base = fmp12::save::save_layouts_with_icons(&d.file, &d.db.layouts, &d.db.pictures)
            .map_err(|e| err(&e))?;
        let file = fmp12::File::from_bytes(base).map_err(|e| err(&e))?;
        let mut bytes = fmp12::containers::save_layout_pictures(&file, &d.file, &d.db.pictures)
            .map_err(|e| err(&e))?;
        let l = self.layout.id;
        th::save_style_to_theme(
            &mut bytes,
            l,
            id as u32,
            name,
            fmp12::save::AUTHOR,
            storage(),
        )
        .map_err(|e| match e.to_string() {
            s if s.contains("not a BaseCraft theme") => {
                tr("Only a BaseCraft theme takes new styles.").to_string()
            }
            s => s,
        })?;
        reload(d, bytes)?;
        if let Some(fresh) = d.db.layouts.iter().find(|x| x.id == l).cloned() {
            self.layout = fresh;
            self.saved = self.layout.clone();
            self.record(before, Some(Action::Format));
        }
        Ok(())
    }
}
