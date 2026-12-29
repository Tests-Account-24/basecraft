//! Themes in Layout mode (LAY-04, ADD-02) through `fmstore::themes`:
//! the file's default theme on new layouts, Layouts › Change Theme… with
//! Import Themes… (a [`ThemeDialog`]: Cancel drops the import, OK keeps
//! it and gives the layout the selected theme), and the Inspector's Save
//! as New Style… (`with_new_style`). Claris themes are never copied:
//! only a source file's personal themes are offered.
//!
//! LAY-04 v1.2 §2.7: the Inspector's style menu ([`Designer::style_menu`])
//! and theme menu ([`Designer::theme_menu`]) with their observed enabled
//! states, the name dialogs (*Définir le nom du style* / *du thème*),
//! *Restaurer modif. dans Style* (`themes::without_local`), *Enreg. sous
//! nv thème…* (`themes::save_as_new_theme`, the current layout only
//! switches) and *Renommer thème…* (`themes::rename_theme`). A theme
//! has unsaved changes (shown `Name*`) while the layout holds some: a new
//! style too, until Save Changes to Theme or Save as New Theme.
//!
//! LAY-04 v1.4 §2.9: the style menu acts on the row whose badge was
//! clicked. *Supprimer style* is held by the layout (key `21`,
//! `themes::with_deleted_style`) and hides the row; *Restaurer
//! modifications thème* empties key `21`; *Enreg. modif. dans thème*
//! asks, then rewrites the theme in place (`themes::save_theme_changes`).
//!
//! LAY-04 v1.6 §2.11: *Enregistrer modif. dans style actuel* moves the
//! object's overrides into its style, *Renommer style…* names the row's
//! style; the layout holds both (keys `21` and `17`,
//! [`fmp12::theme::of_layout`] applies them to what is drawn) until the
//! theme is saved or reverted. 🔸 Two layouts with changes of the same
//! theme each keep theirs: the one saved last wins, property by property.

use eframe::egui::{self, Color32};
use fmstore::themes::{self as th, ThemeDialog};
use fmstore::undo::Action;

use super::Designer;
use crate::Doc;
use crate::i18n::tr;

/// The preference *Ne plus afficher* of §2.9's alert sets.
const NO_ASK: &str = "theme_save_no_alert";
/// A layout whose key `21` or `17` does not decode: it is left as it is.
const UNREADABLE: &str = "The theme changes this layout holds cannot be read.";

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
    /// Rename Style (§2.11): the style's key, the other styles' names in
    /// its list, its name, the name typed.
    rename: Option<(String, Vec<String>, String, String)>,
    /// The theme Change Theme's list was last scrolled to.
    shown: Option<u32>,
    /// The layout's theme, and whether it was made in the file (§2.9: only
    /// such a theme is renamed).
    personal: Option<(u32, bool)>,
    /// What needs the document: OK in Change Theme, a style to save.
    todo: Option<Todo>,
    /// §2.9 the Save Changes to Theme alert is open: its *Ne plus
    /// afficher* box.
    confirm: Option<bool>,
    /// A theme change that failed.
    failed: Option<String>,
}

/// A source file for Import Themes: name, bytes, offered themes and boxes.
pub(crate) type Import = (String, Vec<u8>, Vec<(th::Theme, bool)>);

/// A row of Change Theme's list: a theme, or a family's heading.
type ListRow = (Option<u32>, String);

enum Todo {
    Commit(ThemeDialog),
    Style(u64, String),
    /// Save as New Theme (`false`) or Rename Theme (`true`), the name.
    Theme(bool, String),
    /// §2.9 Save Changes to Theme, confirmed.
    SaveTheme,
    /// §2.9 Revert Theme Changes.
    Revert,
}

/// A small modal window `title` over the window `ctx` is drawing, a
/// dialog's own on the desktop. Whether Escape was pressed in it.
fn small_window(ctx: &egui::Context, title: &str, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let r = egui::Modal::new(egui::Id::NULL.with(("bc_theme_window", title))).show(ctx, |ui| {
        // Named as a window, its title painted.
        ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
            n.set_role(egui::accesskit::Role::Window);
            n.set_label(title);
        });
        let ink = ui.visuals().strong_text_color();
        let g = ui.painter().layout_no_wrap(
            title.to_owned(),
            egui::TextStyle::Heading.resolve(ui.style()),
            ink,
        );
        let (_, at) = ui.allocate_space(g.size());
        ui.painter().galley(at.min, g, ink);
        add(ui);
    });
    // (Not `should_close`: a click outside would drop what was typed.)
    r.is_top_modal
        && !r.any_popup_open
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// A name dialog (§2.7): `title`, `label`, the name box, an error, then
/// Cancel and OK (greyed while the name is empty, unless `empty`).
/// `Some(ok)` once closed.
pub(crate) fn name_window(
    ctx: &egui::Context,
    title: &'static str,
    label: &'static str,
    name: &mut String,
    error: Option<&String>,
    empty: bool,
) -> Option<bool> {
    let mut done = None;
    let escape = small_window(ctx, tr(title), |ui| {
        ui.label(tr(label));
        ui.text_edit_singleline(name);
        if let Some(e) = error {
            ui.colored_label(Color32::from_rgb(190, 40, 40), e);
        }
        ui.horizontal(|ui| {
            if ui.button(tr("Cancel")).clicked() {
                done = Some(false);
            }
            let ok = empty || !name.trim().is_empty();
            if ui.add_enabled(ok, egui::Button::new(tr("OK"))).clicked() {
                done = Some(true);
            }
        });
    });
    done.or(escape.then_some(false))
}

/// « Importer thèmes » (§2.8): the themes of the source file with their
/// boxes, Cancel and OK (greyed until a box is checked). `Some(ok)` once
/// closed.
pub(crate) fn import_window(ctx: &egui::Context, (name, _, list): &mut Import) -> Option<bool> {
    let mut done = None;
    let escape = small_window(ctx, tr("Import Themes"), |ui| {
        ui.label(format!("{} “{name}”", tr("Themes in")));
        ui.strong(tr("Name"));
        egui::ScrollArea::vertical()
            .max_height(150.0)
            .show(ui, |ui| {
                for (t, on) in list.iter_mut() {
                    ui.checkbox(on, &t.name);
                }
            });
        ui.horizontal(|ui| {
            if ui.button(tr("Cancel")).clicked() {
                done = Some(false);
            }
            let any = list.iter().any(|x| x.1);
            if ui.add_enabled(any, egui::Button::new(tr("OK"))).clicked() {
                done = Some(true);
            }
        });
    });
    done.or(escape.then_some(false))
}

/// The themes checked in « Importer thèmes ».
pub(crate) fn checked((_, _, list): &Import) -> Vec<u32> {
    list.iter().filter(|x| x.1).map(|x| x.0.id).collect()
}

/// VIS-81: « Ouvrir fichier », for a FileMaker file: its name and bytes.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pick_source() -> Option<(String, Vec<u8>)> {
    let p = rfd::FileDialog::new()
        .set_title(tr("Open File"))
        .add_filter("FileMaker", &["fmp12"])
        .pick_file()?;
    let data = std::fs::read(&p).ok()?;
    Some((p.file_name()?.to_string_lossy().into_owned(), data))
}

// ponytail: the browser build has no synchronous file dialogs.
#[cfg(target_arch = "wasm32")]
pub(crate) fn pick_source() -> Option<(String, Vec<u8>)> {
    None
}

/// Re-reads what the file's themes change: the layouts and the themes.
fn reload(d: &mut Doc, bytes: Vec<u8>) -> Result<(), String> {
    d.file = d.file.replaced(bytes).map_err(|e| err(&e))?;
    d.db.layouts = fmp12::layouts::layouts(&d.file).map_err(|e| err(&e))?;
    d.db.themes = fmp12::theme::themes(&d.file).map_err(|e| err(&e))?;
    super::reload_layouts(d);
    Ok(())
}

/// LAY-04 v1.5 §2.10: new layout `id` gets the file's default theme, or
/// BaseCraft's in a file with none.
pub(crate) fn theme_new_layout(d: &mut Doc, id: u32) -> Result<(), String> {
    let mut bytes = d.file.bytes().to_vec();
    let who = fmp12::save::AUTHOR;
    let t = match th::default_theme(&bytes).map_err(|e| err(&e))? {
        Some(t) => t,
        None => th::add_theme(&mut bytes, &th::basecraft_theme(), who, storage())
            .map_err(|e| err(&e))?,
    };
    fmstore::layouts::set_layout_theme(&mut bytes, id, t, who, storage()).map_err(|e| err(&e))?;
    reload(d, bytes)
}

impl Designer {
    /// Layouts › Change Theme…
    pub fn open_change_theme(&mut self, d: &Doc) {
        let dlg = ThemeDialog::begin(d.file.bytes(), Some(self.layout.theme));
        self.themes.change = Some((dlg, None));
        self.themes.shown = None;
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
        self.style_dialog(ctx);
        self.save_theme_alert(ctx);
    }

    /// §2.9 *Enreg. modif. dans thème*'s alert: *Non*, *Enregistrer*,
    /// *Annuler* and *Ne plus afficher* (kept in the preferences). 🔸 *Non*
    /// is taken as *Annuler*: what it does is not specified.
    fn save_theme_alert(&mut self, ctx: &egui::Context) {
        if let Some(e) = self.themes.failed.take() {
            let ok = [(tr("OK"), [338.0, 124.0, 75.0, 23.0])];
            if crate::wpf::alert(
                ctx,
                "bc_theme_failed",
                [434.0, 190.0],
                (&e, [62.0, 22.0]),
                None,
                &ok,
            )
            .is_none()
            {
                self.themes.failed = Some(e);
            }
        }
        let Some(mut again) = self.themes.confirm.take() else {
            return;
        };
        let msg =
            tr("Changes will apply to all layouts using this theme. This action cannot be undone.");
        let buttons = [
            (tr("No"), [172.0, 124.0, 75.0, 23.0]),
            (tr("Save"), [255.0, 124.0, 75.0, 23.0]),
            (tr("Cancel"), [338.0, 124.0, 75.0, 23.0]),
        ];
        let check = (
            tr("Don't show again"),
            [62.0, 92.0, 160.0, 16.0],
            &mut again,
        );
        match crate::wpf::alert(
            ctx,
            "bc_theme_save",
            [434.0, 190.0],
            (msg, [62.0, 22.0]),
            Some(check),
            &buttons,
        ) {
            None => self.themes.confirm = Some(again),
            Some(1) => {
                if again {
                    let mut p = crate::prefs::get();
                    p.extra.insert(NO_ASK.into(), "true".into());
                    crate::prefs::set(p);
                }
                self.themes.todo = Some(Todo::SaveTheme);
            }
            Some(_) => {}
        }
    }

    fn change_theme_dialog(&mut self, ctx: &egui::Context) {
        let Some((mut dlg, error)) = self.themes.change.take() else {
            return;
        };
        let cat = th::read_theme_catalogue(&dlg.work).unwrap_or_default();
        let mut done = None;
        let mut import = false;
        let mut source = self.themes.import.take();
        let mut imported = None;
        let mut scrolled = self.themes.shown;
        // VIS-80: a 588 × 407 px WPF dialog. BaseCraft draws no theme
        // preview: its box says so, as FileMaker's does without one.
        let shut = crate::wpf::dialog(
            ctx,
            "change_theme",
            tr("Change Theme"),
            [588.0, 407.0],
            |ui| {
                use crate::wpf::{self, INK, ROW_INK, at};
                let o = wpf::origin(ui);
                wpf::text(ui, o, 215.0, 53.0, tr("Preview"), INK);
                let list = at(o, [11.0, 71.0, 195.0, 320.0]);
                crate::chrome::region(ui, list, tr("Themes"));
                wpf::list_box(ui, list, crate::chrome::rgb(0x828790));
                // §2.1: the file's own first, then the others by family.
                let mut groups: Vec<(&str, Vec<ListRow>)> = Vec::new();
                for personal in [true, false] {
                    for (id, t) in cat.iter().filter(|t| t.1.personal() == personal) {
                        let family = if personal {
                            tr("Custom themes")
                        } else {
                            &t.family
                        };
                        let i = groups.iter().position(|g| g.0 == family);
                        let i = i.unwrap_or_else(|| {
                            groups.push((family, vec![(None, family.to_string())]));
                            groups.len() - 1
                        });
                        groups[i].1.push((Some(*id), t.name.clone()));
                    }
                }
                let rows: Vec<_> = groups.into_iter().flat_map(|g| g.1).collect();
                let inner = list.shrink(1.0);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                egui::ScrollArea::vertical()
                    .id_salt("theme_rows")
                    .auto_shrink(false)
                    .show(&mut child, |ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        ui.add_space(1.0);
                        for (i, (id, name)) in rows.iter().enumerate() {
                            let (rr, _) = ui.allocate_exact_size(
                                egui::vec2(inner.width(), 20.0),
                                egui::Sense::hover(),
                            );
                            let r = egui::Rect::from_min_size(
                                rr.min + egui::vec2(1.0, 0.0),
                                egui::vec2(174.0, 19.0),
                            );
                            let on = id.is_some() && dlg.selected == *id;
                            if on {
                                ui.painter()
                                    .rect_filled(r, 0.0, crate::chrome::rgb(0xCCE8FF));
                                if scrolled != *id {
                                    ui.scroll_to_rect(rr, None);
                                    scrolled = *id;
                                }
                            }
                            let resp = wpf::row(ui, r, ("theme", i));
                            resp.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::accesskit::Role::ListItem,
                                    true,
                                    on,
                                    name,
                                )
                            });
                            let ink = if id.is_some() { ROW_INK } else { wpf::INK_OFF };
                            let g = ui.painter().layout_no_wrap(
                                name.clone(),
                                crate::chrome::font(wpf::PX),
                                ink,
                            );
                            ui.painter().galley(r.min + egui::vec2(8.0, 1.0), g, ink);
                            if resp.clicked() && id.is_some() {
                                dlg.selected = *id;
                            }
                        }
                    });
                let preview = at(o, [215.0, 71.0, 363.0, 302.0]);
                ui.painter().rect_filled(preview, 0.0, Color32::WHITE);
                ui.painter().rect_stroke(
                    preview,
                    0.0,
                    egui::Stroke::new(1.0, crate::chrome::rgb(0xABADB3)),
                    egui::StrokeKind::Inside,
                );
                let none = tr("Theme preview not found");
                wpf::text(ui, o, 335.0, 225.0, none, INK);
                if let Some(e) = &error {
                    wpf::text(ui, o, 215.0, 380.0, e, crate::chrome::rgb(0xBE2828));
                }
                if wpf::button(
                    ui,
                    at(o, [11.0, 404.0, 127.0, 22.0]),
                    tr("Import Themes..."),
                    true,
                    false,
                )
                .clicked()
                {
                    import = true;
                }
                if wpf::button(ui, at(o, [419.0, 404.0, 75.0, 22.0]), tr("OK"), true, true)
                    .clicked()
                {
                    done = Some(true);
                }
                if wpf::button(
                    ui,
                    at(o, [503.0, 404.0, 75.0, 22.0]),
                    tr("Cancel"),
                    true,
                    false,
                )
                .clicked()
                {
                    done = Some(false);
                }
                if let Some(s) = &mut source {
                    imported = import_window(ui.ctx(), s);
                }
            },
        );
        self.themes.shown = scrolled;
        let mut error = error;
        if imported == Some(true)
            && let Some(s) = &source
        {
            let who = fmp12::save::AUTHOR;
            let r = dlg.import(&s.1, &checked(s), who, storage());
            error = r.err().map(|x| err(&x));
        }
        self.themes.import = source.filter(|_| imported.is_none());
        if shut {
            done = Some(false);
        }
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
        if import && let Some((name, bytes)) = pick_source() {
            self.import_themes_from(name, bytes);
        }
    }

    fn style_dialog(&mut self, ctx: &egui::Context) {
        if let Some((id, mut name, error)) = self.themes.style.take() {
            let (title, label) = ("Set Style Name", "Enter a name for the style:");
            match name_window(ctx, title, label, &mut name, error.as_ref(), false) {
                Some(true) => self.themes.todo = Some(Todo::Style(id, name.trim().to_string())),
                Some(false) => {}
                None => self.themes.style = Some((id, name, error)),
            }
        }
        if let Some((rename, mut name, error)) = self.themes.theme_name.take() {
            let (title, label) = ("Set Theme Name", "Enter a name for the theme:");
            match name_window(ctx, title, label, &mut name, error.as_ref(), false) {
                Some(true) => {
                    self.themes.todo = Some(Todo::Theme(rename, name.trim().to_string()));
                }
                Some(false) => {}
                None => self.themes.theme_name = Some((rename, name, error)),
            }
        }
        if let Some((key, others, was, mut name)) = self.themes.rename.take() {
            let (title, label) = ("Set Style Name", "Enter a name for the style:");
            match name_window(ctx, title, label, &mut name, None, true) {
                Some(true) if name.trim() != was => self.rename_style(&key, &others, name.trim()),
                Some(_) => {}
                None => self.themes.rename = Some((key, others, was, name)),
            }
        }
    }

    /// §2.11 *Renommer style…*: the layout holds `name` for the style
    /// `key` (key `17`). A refused name shows its alert, the dialog closed
    /// and nothing changed; the case of `others` is ignored.
    fn rename_style(&mut self, key: &str, others: &[String], name: &str) {
        let same = |o: &String| o.to_lowercase() == name.to_lowercase();
        self.themes.failed = if name.is_empty() || name.chars().count() > 100 {
            Some(tr("You must specify a name of no more than 100 characters for this item.").into())
        } else if others.iter().any(same) {
            Some(tr("This name is already in use. Please specify a unique name.").into())
        } else if let Some(names) = th::with_style_renamed(&self.layout.names_raw, key, name) {
            self.checkpoint_as(Action::Format);
            self.layout.names_raw = names;
            self.settle();
            None
        } else {
            Some(tr(UNREADABLE).into())
        };
    }

    /// §2.11 *Enregistrer modif. dans style actuel*: asks nothing; object
    /// `id`'s overrides (but its rotation) go into the style `key` of
    /// `class`, which the layout holds (key `21`).
    fn save_current_style(&mut self, id: u64, key: &str, class: u32) {
        let Some(style) = self.object(id).map(|o| o.style_raw.clone()) else {
            return;
        };
        let held = &self.layout.styles_raw;
        let Some(raw) = th::with_style_change(held, key, u64::from(class), &style) else {
            self.themes.failed = Some(tr(UNREADABLE).into());
            return;
        };
        self.checkpoint_as(Action::Format);
        self.layout.styles_raw = raw;
        if let Some(o) = self.object_mut(id) {
            o.style_raw = th::without_local(&style);
        }
        self.settle();
    }

    /// The name shown for the style `key`: the theme's (with the names
    /// the layout holds), else the copy an object has, else the key.
    pub(super) fn style_shown(&self, theme: Option<&fmp12::theme::Theme>, key: &str) -> String {
        theme
            .and_then(|t| t.names.get(key))
            .or_else(|| self.displays.get(key))
            .cloned()
            .unwrap_or_else(|| key.to_string())
    }

    /// §2.7 / §2.9 the style menu of the row `row` (its style key and
    /// class; an empty key is *Default*) among `names` (displayed name,
    /// key, class) for the selected objects `ids`; `mine` when the row is
    /// their style. `own` when the (1, 1) block
    /// has local properties (Save as New Style, §2.5), `local` with any
    /// override (Save Changes to Current Style, Revert Changes to Style).
    ///
    /// Conflict kept: §2.9 T24 greys *Enreg. sous Nv style…* on a shape
    /// with a local radius; BaseCraft keeps it enabled there, as it is
    /// how a style is made (§2.5). 🔸 T24 greys *Enregistrer modif. dans
    /// style actuel* there too, T29 enables it on a field made bold;
    /// BaseCraft enables it for any override.
    pub(super) fn style_menu(
        &mut self,
        ui: &mut egui::Ui,
        ids: &[u64],
        row: (&str, u32),
        names: &[(String, String, u32)],
        mine: bool,
        (local, own): (bool, bool),
    ) {
        let item = |ui: &mut egui::Ui, on: bool, label| {
            ui.add_enabled(on, egui::Button::new(tr(label))).clicked()
        };
        if item(
            ui,
            mine && local && ids.len() == 1,
            "Save Changes to Current Style",
        ) {
            self.save_current_style(ids[0], row.0, row.1);
        }
        if item(ui, mine && own && ids.len() == 1, "Save as New Style…") {
            self.open_save_style(ids[0]);
        }
        // §2.11: always greyed for *Par défaut*, as Delete Style.
        let named = !row.0.is_empty();
        if item(ui, named, "Rename Style…") {
            // Par défaut's own name is accepted (T39).
            let (own, others): (Vec<_>, Vec<_>) = (names.iter())
                .filter(|n| !n.1.is_empty())
                .partition(|n| n.1 == row.0);
            let was = own.first().map_or_else(String::new, |n| n.0.clone());
            let others = others.into_iter().map(|n| n.0.clone()).collect();
            self.themes.rename = Some((row.0.to_string(), others, was.clone(), was));
        }
        ui.separator();
        if item(ui, mine && local, "Revert Changes to Style") {
            self.set_styles(ids, "revert", th::without_local);
        }
        if item(ui, named, "Delete Style") {
            self.delete_style(row.0, row.1);
        }
    }

    /// §2.9 *Supprimer style*: asks nothing; the layout holds it (key
    /// `21`) until the theme is saved or reverted.
    pub(crate) fn delete_style(&mut self, key: &str, class: u32) {
        self.checkpoint_as(Action::Format);
        self.layout.styles_raw =
            th::with_deleted_style(&self.layout.styles_raw, key, u64::from(class));
        self.settle();
    }

    /// The styles the layout deleted (§2.9), not saved to the theme yet.
    pub(crate) fn deleted_styles(&self) -> Vec<String> {
        th::deleted_styles(&self.layout.styles_raw)
            .into_iter()
            .map(|(k, _)| k)
            .collect()
    }

    /// Whether the layout's theme has unsaved changes: what the layout
    /// holds (§2.5, §2.9, §2.11).
    pub(crate) fn theme_dirty(&self) -> bool {
        let l = &self.layout;
        !l.styles_raw.is_empty() || !l.names_raw.is_empty()
    }

    /// §2.9 *Restaurer modifications thème*: keys `21` and `17` emptied;
    /// the objects on a style that was not in the theme yet keep its look
    /// as their own.
    fn revert_theme_changes(&mut self, d: &Doc) {
        let theme = d.db.themes.iter().find(|t| t.number == self.layout.theme);
        let known = |k: &str| theme.is_some_and(|t| t.styles.keys().any(|s| s.1 == k));
        self.checkpoint_as(Action::Format);
        for o in &mut self.layout.objects {
            let key = fmp12::theme::ObjectStyle::parse(&o.style_raw).name;
            if !key.is_empty()
                && !known(&key)
                && let Some(raw) = th::without_new_style(&o.style_raw, &self.layout.styles_raw)
            {
                o.style_raw = raw;
            }
        }
        self.layout.styles_raw.clear();
        self.layout.names_raw.clear();
        self.settle();
    }

    /// The theme has what the layout held: the keys are emptied and the
    /// renamed styles' objects take the new name (5.4, T42).
    fn theme_took_changes(&mut self) {
        for (key, name) in th::style_names(&self.layout.names_raw) {
            for o in &mut self.layout.objects {
                if fmp12::theme::ObjectStyle::parse(&o.style_raw).name == key {
                    o.style_raw = fmp12::theme::with_style_name(&o.style_raw, &key, &name);
                }
            }
        }
        let l = &mut self.layout;
        (l.styles_raw, l.names_raw) = th::unknown_changes(&l.styles_raw, &l.names_raw);
    }

    /// §2.7 the theme menu of the layout's theme `name`.
    pub(super) fn theme_menu(&mut self, ui: &mut egui::Ui, name: &str) {
        let dirty = self.theme_dirty();
        let item = |ui: &mut egui::Ui, on: bool, label| {
            ui.add_enabled(on, egui::Button::new(tr(label))).clicked()
        };
        // §2.9: asks first, unless *Ne plus afficher* was checked.
        if item(ui, dirty, "Save Changes to Theme") {
            self.ask_save_theme();
        }
        if item(ui, dirty, "Save as New Theme…") {
            self.themes.theme_name = Some((false, String::new(), None));
        }
        // §2.9, T27: never a theme supplied with the application.
        let own = self.themes.personal == Some((self.layout.theme, true));
        if item(ui, !dirty && own, "Rename Theme…") {
            self.themes.theme_name = Some((true, name.to_string(), None));
        }
        ui.separator();
        if item(ui, dirty, "Revert Theme Changes") {
            self.themes.todo = Some(Todo::Revert);
        }
    }

    /// §2.9 Save Changes to Theme: the alert, or straight on.
    pub(crate) fn ask_save_theme(&mut self) {
        if crate::prefs::get().flag(NO_ASK) {
            self.themes.todo = Some(Todo::SaveTheme);
        } else {
            self.themes.confirm = Some(false);
        }
    }

    /// What the theme dialogs left for the document: the Change Theme
    /// commit (the imports, then the selected theme on the layout, one
    /// « Formatage » step), or a style saved to the layout's theme.
    /// Whether there was something to do: the file may have changed.
    pub fn theme_actions(&mut self, d: &mut Doc) -> bool {
        let any = self.themes.todo.is_some();
        self.theme_action(d);
        let id = self.layout.theme;
        if any || self.themes.personal.is_none_or(|p| p.0 != id) {
            let cat = th::read_theme_catalogue(d.file.bytes()).unwrap_or_default();
            let own = cat.get(&id).is_some_and(th::Theme::personal);
            self.themes.personal = Some((id, own));
        }
        any
    }

    fn theme_action(&mut self, d: &mut Doc) {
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
                Ok(()) => {}
                Err(e) => self.themes.style = Some((id, name, Some(e))),
            },
            Some(Todo::Theme(rename, name)) => {
                if let Err(e) = self.theme_named(d, rename, &name) {
                    self.themes.theme_name = Some((rename, name, Some(e)));
                }
            }
            Some(Todo::SaveTheme) => {
                if let Err(e) = self.save_theme(d) {
                    self.themes.failed = Some(e);
                }
            }
            Some(Todo::Revert) => self.revert_theme_changes(d),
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
            let l = &self.layout;
            th::save_theme_changes(&mut bytes, id, &l.styles_raw, &l.names_raw, who, storage())
                .map_err(|e| err(&e))?;
            Some(id)
        };
        d.file = d.file.replaced(bytes).map_err(|e| err(&e))?;
        d.db.themes = fmp12::theme::themes(&d.file).map_err(|e| err(&e))?;
        if let Some(id) = new {
            self.checkpoint_as(Action::Format);
            self.layout.theme = id;
            self.theme_took_changes();
            self.settle();
        }
        Ok(())
    }

    /// §2.9 *Enregistrer*: `fmstore::themes::save_theme_changes` with
    /// what the layout holds, which is then changed (T33: leaving it
    /// asks) by one « Formatage » step.
    pub(crate) fn save_theme(&mut self, d: &mut Doc) -> Result<(), String> {
        let (l, who) = (&self.layout, fmp12::save::AUTHOR);
        let theme = l.theme;
        let mut bytes = d.file.bytes().to_vec();
        th::save_theme_changes(
            &mut bytes,
            theme,
            &l.styles_raw,
            &l.names_raw,
            who,
            storage(),
        )
        .map_err(|e| err(&e))?;
        d.file = d.file.replaced(bytes).map_err(|e| err(&e))?;
        d.db.themes = fmp12::theme::themes(&d.file).map_err(|e| err(&e))?;
        self.checkpoint_as(Action::Format);
        self.theme_took_changes();
        self.settle();
        Ok(())
    }

    /// LAY-04 §2.5 on object `id`: its look is a new style `name`, held by
    /// the layout until the theme is saved (§2.9), and the object takes it
    /// (one « Formatage » step). Neither the file nor the layout's other
    /// edits are touched.
    fn save_style(&mut self, d: &Doc, id: u64, name: &str) -> Result<(), String> {
        let Some(o) = self.object(id) else {
            return Ok(());
        };
        let l = &self.layout;
        let held = (&l.styles_raw[..], &l.names_raw[..]);
        let new = th::with_new_style(d.file.bytes(), l.theme, held, &o.style_raw, name)
            .map_err(|e| err(&e))?;
        self.checkpoint_as(Action::Format);
        self.layout.styles_raw = new.styles;
        self.layout.names_raw = new.names;
        if let Some(o) = self.object_mut(id) {
            o.style_raw = new.object;
        }
        self.settle();
        Ok(())
    }
}
