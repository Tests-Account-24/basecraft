//! LOC-03 in the app: Edit › Spelling (*Orthographe*), File › File
//! Options › Spelling, and questionable words underlined while typing.
//!
//! - The main dictionary is a word list chosen at run time (Select
//!   Dictionaries, kept in the preferences); BaseCraft ships none. Without
//!   one, only the user dictionary is consulted and the dialogs say so.
//! - The user dictionary is `User.upr` in BaseCraft's own settings folder
//!   (`prefs::dir`), never FileMaker's. *Enregistrer* and the User
//!   Dictionary dialog's OK write it at once (FileMaker waits for quit).
//! - The check walks the text fields (normal, Text) of the current record,
//!   of the found set, or the selection of the field being edited; the
//!   replacements are written into the records on *Fin*, dropped on
//!   *Annuler*.
//! - The User Dictionary dialog's *Importer…* / *Exporter…* (LOC-03 v1.1
//!   §2.5.1): a Windows-1252 word list, merged into the dialog's list and
//!   written to the `.upr` on OK; « Importation terminée. » /
//!   « Exportation terminée. ».
//! - Not done: Check Layout, Correct Word, and the Spelling script steps.

use std::cell::RefCell;
use std::ops::Range;

use eframe::egui;
use fmstore::spelling::{
    Dictionary, DictionaryMode, SpellCheck, SpellSession, UserDictionary, WordList, check,
};

use eframe::egui::Color32;

use crate::{App, i18n, prefs, wpf};

fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

/// The dictionaries and the session of the spell checker (one per run).
#[derive(Default)]
struct Dicts {
    /// `None`: not loaded yet; `Some(None)`: no main dictionary.
    main: Option<Option<WordList>>,
    user: Option<UserDictionary>,
    session: SpellSession,
}

thread_local! {
    static DICTS: RefCell<Dicts> = RefCell::default();
    /// The open file's « underline questionable words » option, for the
    /// field being drawn (set each frame by [`App::spell_frame`]).
    static UNDERLINE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn user_path() -> Option<std::path::PathBuf> {
    prefs::dir().map(|d| d.join("User.upr"))
}

fn with<T>(f: impl FnOnce(&mut Dicts) -> T) -> T {
    DICTS.with(|d| {
        let mut d = d.borrow_mut();
        if d.main.is_none() {
            let p = prefs::get().dictionary;
            d.main = Some(
                (!p.is_empty())
                    .then(|| std::fs::read_to_string(&p).ok())
                    .flatten()
                    .map(|t| WordList::parse(&t)),
            );
        }
        if d.user.is_none() {
            d.user = Some(
                user_path()
                    .and_then(|p| std::fs::read(p).ok())
                    .and_then(|b| UserDictionary::parse(&b).ok())
                    .unwrap_or_default(),
            );
        }
        f(&mut d)
    })
}

/// Sets the main dictionary (Select Dictionaries, tests).
#[cfg(test)]
pub(crate) fn set_main(main: Option<WordList>) {
    DICTS.with(|d| d.borrow_mut().main = Some(main));
}

fn has_main() -> bool {
    with(|d| d.main.as_ref().is_some_and(|m| m.is_some()))
}

fn save_user(u: &UserDictionary) -> Result<(), String> {
    match user_path() {
        Some(p) => {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            std::fs::write(&p, u.to_bytes()).map_err(|e| e.to_string())
        }
        None => Ok(()),
    }
}

/// The words of `text` none of the dictionaries know.
fn questionable(text: &str) -> Vec<Range<usize>> {
    with(|d| {
        let empty = WordList::default();
        let main = d.main.as_ref().and_then(|m| m.as_ref()).unwrap_or(&empty);
        let user = d.user.as_ref().and_then(|u| d.session.mode.user(u));
        check(text, main, user, &d.session.ignored)
            .questionable
            .into_iter()
            .map(|q| q.range)
            .collect()
    })
}

pub fn underline_on() -> bool {
    UNDERLINE.with(|u| u.get())
}

/// A layouter for a field's editor: the field's font and colour, the
/// questionable words underlined in red.
pub fn layouter(
    font: egui::FontId,
    color: egui::Color32,
    halign: egui::Align,
) -> impl FnMut(&egui::Ui, &dyn egui::TextBuffer, f32) -> std::sync::Arc<egui::Galley> {
    move |ui, buf, _| {
        let text = buf.as_str();
        let line = ui.fonts_mut(|f| f.row_height(&font)) + ui.spacing().extra_text_line_spacing;
        let fmt = |bad: bool| egui::TextFormat {
            font_id: font.clone(),
            color,
            line_height: Some(line),
            underline: if bad {
                egui::Stroke::new(1.0, egui::Color32::RED)
            } else {
                egui::Stroke::NONE
            },
            ..Default::default()
        };
        let mut job = egui::text::LayoutJob {
            halign,
            keep_trailing_whitespace: true,
            ..Default::default()
        };
        let mut at = 0;
        for r in questionable(text) {
            job.append(&text[at..r.start], 0.0, fmt(false));
            job.append(&text[r.clone()], 0.0, fmt(true));
            at = r.end;
        }
        job.append(&text[at..], 0.0, fmt(false));
        ui.fonts_mut(|f| f.layout_job(job))
    }
}

/// Part of a field value being checked.
#[derive(Clone, Debug)]
struct Seg {
    table: u32,
    record: usize,
    key: u32,
    /// Byte range in the stored value.
    value: Range<usize>,
    /// Where it starts in the checked text.
    at: usize,
}

/// The *Orthographe* dialog.
pub struct Check {
    segs: Vec<Seg>,
    text: String,
    walk: SpellCheck,
    /// *Mot :*.
    word: String,
    suggestions: Vec<String>,
    /// The questionable word the box was filled from.
    shown: Option<usize>,
    /// Replacements in `text`, made on *Fin*.
    reps: Vec<(Range<usize>, String)>,
    error: Option<String>,
}

#[derive(Default)]
pub struct State {
    pub check: Option<Check>,
    /// Select Dictionaries: the word list path being chosen and the mode.
    dicts: Option<(String, DictionaryMode)>,
    /// Edit User Dictionary: the box and the list being edited.
    user: Option<(String, UserDictionary)>,
    /// « Exportation terminée. » / « Importation terminée. » over it.
    notice: Option<&'static str>,
    /// File Options › Spelling: underline, beep.
    options: Option<(bool, bool)>,
    /// File Options' tab.
    options_tab: usize,
    /// File Options › Open: the file's "Log in using" (shown, not edited).
    auto_login: Option<(String, String)>,
    /// The open file's underline option (read once).
    underline: Option<bool>,
}

/// What Edit › Spelling checks.
#[derive(Clone, Copy, Debug)]
pub enum Scope {
    Selection,
    Record,
    FoundSet,
}

fn suggest(word: &str) -> Vec<String> {
    with(|d| match d.main.as_ref().and_then(|m| m.as_ref()) {
        Some(m) => m.suggest(word),
        None => Vec::new(),
    })
}

impl Check {
    fn new(sources: Vec<(u32, usize, u32, Range<usize>, String)>) -> Self {
        let mut text = String::new();
        let mut segs = Vec::new();
        for (table, record, key, value, s) in sources {
            segs.push(Seg {
                table,
                record,
                key,
                value,
                at: text.len(),
            });
            text.push_str(&s);
            text.push('\n');
        }
        let report = with(|d| {
            let empty = WordList::default();
            let main = d.main.as_ref().and_then(|m| m.as_ref()).unwrap_or(&empty);
            let user = d.user.as_ref().and_then(|u| d.session.mode.user(u));
            check(&text, main, user, &d.session.ignored)
        });
        let mut c = Check {
            segs,
            text,
            walk: SpellCheck::new(report),
            word: String::new(),
            suggestions: Vec::new(),
            shown: None,
            reps: Vec::new(),
            error: None,
        };
        c.refresh();
        c
    }

    /// Fills *Mot :* and the suggestions when the current word changed.
    fn refresh(&mut self) {
        let cur = self.walk.current().map(|q| q.range.start);
        if cur != self.shown {
            self.shown = cur;
            self.word = self
                .walk
                .current()
                .map_or(String::new(), |q| q.word.clone());
            self.suggestions = suggest(&self.word);
        }
    }

    fn replace(&mut self) {
        if let Some(q) = self.walk.replace() {
            self.reps.push((q.range, self.word.clone()));
        }
        self.refresh();
    }

    fn ignore_all(&mut self) {
        with(|d| self.walk.ignore_all(&mut d.session));
        self.refresh();
    }

    fn save(&mut self) {
        let r = with(|d| {
            let u = d.user.get_or_insert_with(Default::default);
            self.walk.save(u).map_err(|e| e.to_string())?;
            save_user(u)
        });
        self.error = r.err();
        self.refresh();
    }

    /// The new values of the fields that changed: (table, record, key,
    /// value).
    fn changes(&self, db: &engine::Database) -> Vec<(u32, usize, u32, String)> {
        let mut out = Vec::new();
        for (i, s) in self.segs.iter().enumerate() {
            let end = self.segs.get(i + 1).map_or(self.text.len(), |n| n.at);
            let mut reps: Vec<_> = self
                .reps
                .iter()
                .filter(|(r, _)| r.start >= s.at && r.end < end)
                .collect();
            if reps.is_empty() {
                continue;
            }
            let Some(old) = db.table(s.table).and_then(|t| t.raw(s.record, s.key)) else {
                continue;
            };
            let mut v = old.clone();
            reps.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
            for (r, w) in reps {
                let at = s.value.start + r.start - s.at;
                let to = s.value.start + r.end - s.at;
                if v.is_char_boundary(at) && to <= v.len() && v.is_char_boundary(to) {
                    v.replace_range(at..to, w);
                }
            }
            out.push((s.table, s.record, s.key, v));
        }
        out
    }
}

impl App {
    /// Each frame: the file's underline option, for the fields drawn.
    pub(crate) fn spell_frame(&mut self) {
        let on = match (self.spell.underline, self.doc.as_ref()) {
            (Some(on), _) => on,
            (None, Some(d)) => {
                let on = fmstore::file_options::read_underline_questionable(d.file.bytes())
                    .ok()
                    .flatten()
                    .unwrap_or(false);
                self.spell.underline = Some(on);
                on
            }
            (None, None) => false,
        };
        UNDERLINE.with(|u| u.set(on));
    }

    /// The text fields of record `r` of table `t`: (table, record, key,
    /// whole value range, value).
    fn spell_record(&self, t: u32, r: usize) -> Vec<(u32, usize, u32, Range<usize>, String)> {
        let Some(tbl) = self.doc.as_ref().and_then(|d| d.db.table(t)) else {
            return Vec::new();
        };
        tbl.fields
            .iter()
            .filter(|f| {
                f.kind == fmp12::schema::FieldKind::Normal
                    && f.data_type == fmp12::schema::DataType::Text
            })
            .filter_map(|f| {
                let v = tbl.raw(r, f.id)?;
                Some((t, r, f.id, 0..v.len(), v.clone()))
            })
            .collect()
    }

    /// Edit › Spelling › Check Selection / Record / All: the dialog.
    pub(crate) fn open_spelling(&mut self, scope: Scope) {
        if !self.commit() {
            return;
        }
        let sources = match scope {
            Scope::Selection => {
                let (Some((t, r, key)), Some([a, b])) = (
                    self.menu_state.field.and_then(|f| f.record),
                    self.menu_state
                        .selection
                        .filter(|s| !s.is_empty())
                        .map(|s| s.sorted_cursors()),
                ) else {
                    return;
                };
                let sel = a.index.0..b.index.0;
                let Some(v) = self
                    .doc
                    .as_ref()
                    .and_then(|d| d.db.table(t))
                    .and_then(|x| x.raw(r, key))
                else {
                    return;
                };
                let byte = |c: usize| v.char_indices().nth(c).map_or(v.len(), |(b, _)| b);
                let range = byte(sel.start)..byte(sel.end);
                vec![(t, r, key, range.clone(), v[range].to_string())]
            }
            Scope::Record => match (self.table(), self.current_record()) {
                (Some(t), Some(r)) => self.spell_record(t, r),
                _ => Vec::new(),
            },
            Scope::FoundSet => match self.table() {
                Some(t) => self
                    .found(t)
                    .clone()
                    .into_iter()
                    .flat_map(|r| self.spell_record(t, r))
                    .collect(),
                None => Vec::new(),
            },
        };
        self.spell.check = Some(Check::new(sources));
    }

    /// Edit › Spelling › Select Dictionaries…
    pub(crate) fn open_dictionaries(&mut self) {
        let mode = with(|d| d.session.mode);
        self.spell.dicts = Some((prefs::get().dictionary, mode));
    }

    /// Edit › Spelling › Edit User Dictionary…
    pub(crate) fn open_user_dictionary(&mut self) {
        let u = with(|d| d.user.clone().unwrap_or_default());
        self.spell.user = Some((String::new(), u));
    }

    /// File › File Options… (its Spelling tab).
    pub(crate) fn open_file_options(&mut self) {
        let Some(d) = self.doc.as_ref() else { return };
        let on = fmstore::file_options::read_underline_questionable(d.file.bytes())
            .ok()
            .flatten()
            .unwrap_or(false);
        self.spell.options = Some((on, with(|d| d.session.beep)));
        self.spell.options_tab = 0;
        self.spell.auto_login = fmp12::security::Security::load(&d.file)
            .ok()
            .and_then(|s| s.auto_login);
    }

    /// The spelling dialogs while open.
    pub(crate) fn spelling_dialogs(&mut self, ctx: &egui::Context) {
        self.check_dialog(ctx);
        self.dictionaries_dialog(ctx);
        self.user_dictionary_dialog(ctx);
        self.file_options_dialog(ctx);
    }

    fn check_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = self.spell.check.as_mut() else {
            return;
        };
        let mut close = None;
        let main = has_main();
        egui::Modal::new(egui::Id::NULL.with("spelling")).show(ctx, |ui| {
            ui.set_min_width(420.0);
            ui.heading(l("Orthographe", "Spelling"));
            if !main {
                ui.label(no_main());
            }
            ui.horizontal(|ui| {
                ui.label(l("Mot :", "Word:"));
                ui.add_enabled(
                    !c.walk.finished(),
                    egui::TextEdit::singleline(&mut c.word).id_salt("spell_word"),
                );
            });
            ui.label(l("Liste des mots suggérés", "Suggestions"));
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_size(egui::vec2(380.0, 80.0));
                for s in c.suggestions.clone() {
                    if ui.selectable_label(c.word == s, &s).clicked() {
                        c.word = s;
                    }
                }
            });
            ui.label(format!("{} {}", l("Etat :", "Status:"), c.walk.status()));
            ui.label(format!(
                "{}   {}",
                c.walk.checked_text(),
                c.walk.questionable_text()
            ));
            if let Some(e) = &c.error {
                ui.colored_label(egui::Color32::RED, e);
            }
            let on = !c.walk.finished();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(on, egui::Button::new(l("Remplacer", "Replace")))
                    .clicked()
                {
                    c.replace();
                }
                if ui
                    .add_enabled(on, egui::Button::new(l("Vérifier", "Check")))
                    .clicked()
                {
                    c.suggestions = suggest(&c.word);
                }
                if ui
                    .add_enabled(on, egui::Button::new(l("Ignorer tout", "Skip")))
                    .clicked()
                {
                    c.ignore_all();
                }
                if ui
                    .add_enabled(on, egui::Button::new(l("Enregistrer", "Learn")))
                    .clicked()
                {
                    c.save();
                }
                if ui.button(l("Fin", "Done")).clicked() {
                    close = Some(true);
                }
                if ui.button(l("Annuler", "Cancel")).clicked() {
                    close = Some(false);
                }
            });
        });
        match close {
            Some(true) => {
                if let Some(c) = self.spell.check.take()
                    && let Some(d) = self.doc.as_mut()
                {
                    let changes = c.changes(&d.db);
                    for (t, r, key, v) in &changes {
                        d.db.set_values(*t, *r, &[(*key, v.clone())]);
                    }
                    if !changes.is_empty() {
                        self.dirty = true;
                    }
                }
            }
            Some(false) => self.spell.check = None,
            None => {}
        }
    }

    fn dictionaries_dialog(&mut self, ctx: &egui::Context) {
        let Some((path, mode)) = self.spell.dicts.as_mut() else {
            return;
        };
        let mut close = None;
        egui::Modal::new(egui::Id::NULL.with("spell_dicts")).show(ctx, |ui| {
            ui.set_min_width(420.0);
            ui.heading(l("Sélectionner des dictionnaires", "Select Dictionaries"));
            ui.label(l(
                "Dictionnaire principal (une liste de mots, un mot par ligne) :",
                "Main dictionary (a word list, one word per line):",
            ));
            ui.horizontal(|ui| {
                if path.is_empty() {
                    ui.label(no_main());
                } else {
                    ui.label(path.as_str());
                }
            });
            ui.horizontal(|ui| {
                #[cfg(not(target_arch = "wasm32"))]
                if ui.button(l("Sélectionner…", "Select…")).clicked()
                    && let Some(f) = rfd::FileDialog::new()
                        .add_filter(l("Liste de mots", "Word list"), &["txt", "dic", "lst"])
                        .pick_file()
                {
                    *path = f.to_string_lossy().into_owned();
                }
                if ui
                    .add_enabled(!path.is_empty(), egui::Button::new(l("Aucun", "None")))
                    .clicked()
                {
                    path.clear();
                }
            });
            ui.radio_value(
                mode,
                DictionaryMode::MainAndUser,
                l(
                    "Utiliser le dictionnaire principal et le dictionnaire utilisateur",
                    "Use main and user dictionaries",
                ),
            );
            ui.radio_value(
                mode,
                DictionaryMode::MainOnly,
                l(
                    "Utiliser uniquement le dictionnaire principal",
                    "Use main dictionary only",
                ),
            );
            if let Some(p) = user_path() {
                ui.label(format!(
                    "{} {}",
                    l("Dictionnaire utilisateur :", "User dictionary:"),
                    p.display()
                ));
            }
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    close = Some(true);
                }
                if ui.button(l("Annuler", "Cancel")).clicked() {
                    close = Some(false);
                }
            });
        });
        if close == Some(true)
            && let Some((path, mode)) = self.spell.dicts.clone()
        {
            let mut p = prefs::get();
            if p.dictionary != path {
                p.dictionary = path;
                prefs::set(p);
                DICTS.with(|d| d.borrow_mut().main = None);
            }
            with(|d| d.session.mode = mode);
        }
        if close.is_some() {
            self.spell.dicts = None;
        }
    }

    fn user_dictionary_dialog(&mut self, ctx: &egui::Context) {
        let Some((word, user)) = self.spell.user.as_mut() else {
            return;
        };
        let mut close = None;
        let mut error = None;
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut notice = None;
        egui::Modal::new(egui::Id::NULL.with("spell_user")).show(ctx, |ui| {
            ui.set_min_width(360.0);
            ui.heading(l("Dictionnaire utilisateur", "Edit User Dictionary"));
            ui.horizontal(|ui| {
                ui.label(l("Mot :", "Word:"));
                ui.add(egui::TextEdit::singleline(word).id_salt("spell_user_word"));
            });
            let some = !word.trim().is_empty();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(some, egui::Button::new(l("Ajouter", "Add")))
                    .clicked()
                {
                    match user.add_word(word.trim()) {
                        Ok(_) => word.clear(),
                        Err(e) => error = Some(e.to_string()),
                    }
                }
                if ui
                    .add_enabled(some, egui::Button::new(l("Supprimer", "Remove")))
                    .clicked()
                    && user.remove_word(word.trim())
                {
                    word.clear();
                }
            });
            egui::ScrollArea::vertical()
                .max_height(200.0)
                .show(ui, |ui| {
                    for w in user.words() {
                        if ui.selectable_label(*word == w, &w).clicked() {
                            *word = w;
                        }
                    }
                });
            // LOC-03 §2.5.1: the words reach the .upr only on OK.
            #[cfg(not(target_arch = "wasm32"))]
            ui.horizontal(|ui| {
                if ui.button(l("Importer…", "Import…")).clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .set_title(l("Importer", "Import"))
                        .pick_file()
                {
                    match std::fs::read(&p) {
                        Ok(b) => {
                            import_words(user, &b);
                            notice = Some(import_done());
                        }
                        Err(e) => error = Some(e.to_string()),
                    }
                }
                if ui.button(l("Exporter…", "Export…")).clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .set_title(l("Exporter", "Export"))
                        .set_file_name(l("Sans titre.txt", "Untitled.txt"))
                        .save_file()
                {
                    match std::fs::write(&p, user.export()) {
                        Ok(()) => notice = Some(export_done()),
                        Err(e) => error = Some(e.to_string()),
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    close = Some(true);
                }
                if ui.button(l("Annuler", "Cancel")).clicked() {
                    close = Some(false);
                }
            });
        });
        if let Some(e) = error {
            self.error = Some(e);
        }
        if notice.is_some() {
            self.spell.notice = notice;
        }
        if let Some(text) = self.spell.notice {
            egui::Modal::new(egui::Id::NULL.with("spell_notice")).show(ctx, |ui| {
                ui.label(text);
                if ui.button("OK").clicked() {
                    self.spell.notice = None;
                }
            });
            return;
        }
        if close == Some(true)
            && let Some((_, u)) = self.spell.user.clone()
        {
            if let Err(e) = save_user(&u) {
                self.error = Some(e);
            }
            with(|d| d.user = Some(u));
        }
        if close.is_some() {
            self.spell.user = None;
        }
    }

    fn file_options_dialog(&mut self, ctx: &egui::Context) {
        let Some((underline, beep)) = self.spell.options.as_mut() else {
            return;
        };
        let mut close = None;
        let name = self.doc.as_ref().map_or("", |d| d.name.as_str());
        let title = format!(
            "{} “{name}”",
            l("Options de fichier pour", "File Options for")
        );
        let tab = &mut self.spell.options_tab;
        let login = &self.spell.auto_login;
        // VIS-38: a 479 × 448 px client area, six tabs.
        let shut = wpf::dialog(ctx, "file_options", &title, [479.0, 448.0], |ui| {
            use wpf::{INK, at};
            let o = wpf::origin(ui);
            let names = [
                l("Ouvrir", "Open"),
                l("Schéma", "Graphics"),
                l("Icône", "Icon"),
                l("Orthographe", "Spelling"),
                l("Texte", "Text"),
                l("Déclencheurs de script", "Script Triggers"),
            ];
            let page = at(o, [11.0, 61.0, 459.0, 371.0]);
            wpf::tab_captions(ui, o, 13.0, 41.0, &names, *tab);
            if let Some(i) = wpf::tabs(ui, o, 13.0, 41.0, &names, *tab, page) {
                *tab = i;
            }
            match *tab {
                // Open: the file's "Log in using" as read; BaseCraft writes
                // none of this tab (greyed).
                0 => {
                    let caption = l(
                        "Version minimale autorisée à ouvrir ce fichier :",
                        "Minimum allowed version to open this file:",
                    );
                    wpf::text(ui, o, 24.0, 93.0, caption, INK);
                    let mut v = "12.0".to_string();
                    let name = l("Version minimale", "Minimum version");
                    wpf::text_box(ui, at(o, [279.0, 91.0, 90.0, 21.0]), &mut v, name, false);
                    let title = l("A l'ouverture", "File Opening");
                    wpf::group(ui, o, [24.0, 116.0, 435.0, 256.0], title, Color32::WHITE);
                    let mut on = login.is_some();
                    let caption = l("Connexion via :", "Log in using:");
                    wpf::check(ui, o, 35.0, 142.0, caption, &mut on, false);
                    let guest = login.as_ref().is_some_and(|(a, _)| a == "[\u{e002}]");
                    let caption = l("Compte Invité", "Guest Account");
                    wpf::radio(ui, o, 142.0, 142.0, caption, guest, false);
                    let caption = l("Nom de compte et Mot de passe", "Account Name and Password");
                    wpf::radio(ui, o, 142.0, 163.0, caption, on && !guest, false);
                    let (acc, pw) = login.clone().unwrap_or_default();
                    let mut acc = if guest { String::new() } else { acc };
                    let mut dots = "•".repeat(if guest { 0 } else { pw.chars().count() });
                    let account = l("Compte", "Account");
                    wpf::text(
                        ui,
                        o,
                        57.0,
                        188.0,
                        &format!("{account}{}", l(" :", ":")),
                        INK,
                    );
                    wpf::text_box(
                        ui,
                        at(o, [145.0, 184.0, 275.0, 22.0]),
                        &mut acc,
                        account,
                        false,
                    );
                    let password = l("Mot de passe", "Password");
                    wpf::text(
                        ui,
                        o,
                        57.0,
                        215.0,
                        &format!("{password}{}", l(" :", ":")),
                        INK,
                    );
                    let r = at(o, [145.0, 211.0, 275.0, 22.0]);
                    wpf::text_box(ui, r, &mut dots, password, false);
                    for (x, y, fr, en, mut on) in [
                        (
                            35.0,
                            248.0,
                            "Autoriser l'authentification avec les informations stockées",
                            "Allow authentication using stored credentials",
                            true,
                        ),
                        (
                            57.0,
                            272.0,
                            "Passcode iOS ou iPadOS requis",
                            "Require iOS or iPadOS passcode",
                            false,
                        ),
                        (
                            40.0,
                            296.0,
                            "Afficher les rubriques de connexion même si OAuth ou AD FS est activé",
                            "Show sign-in fields even if OAuth or AD FS is enabled",
                            true,
                        ),
                        (
                            40.0,
                            318.0,
                            "Activer le modèle :",
                            "Switch to layout:",
                            false,
                        ),
                        (
                            40.0,
                            340.0,
                            "Masquer toutes les barres d'outils",
                            "Hide all toolbars",
                            false,
                        ),
                    ] {
                        wpf::check(ui, o, x, y, l(fr, en), &mut on, false);
                    }
                    let r = at(o, [165.0, 316.0, 75.0, 22.0]);
                    wpf::button(ui, r, l("Définir...", "Specify..."), false, false);
                }
                3 => {
                    let title = l("Orthographe", "Spelling");
                    wpf::group(ui, o, [24.0, 74.0, 435.0, 94.0], title, Color32::WHITE);
                    let caption = l(
                        "Signaler les mots douteux par un soulignement spécial",
                        "Indicate questionable words with special underline",
                    );
                    wpf::check(ui, o, 35.0, 100.0, caption, underline, true);
                    if wpf::radio(ui, o, 35.0, 124.0, l("Non", "Off"), !*beep, true) {
                        *beep = false;
                    }
                    let caption = l(
                        "Bip sonore si orthographe douteuse",
                        "Beep on questionable spellings",
                    );
                    if wpf::radio(ui, o, 35.0, 145.0, caption, *beep, true) {
                        *beep = true;
                    }
                }
                _ => {
                    let s = l(
                        "BaseCraft n'enregistre pas encore ces options.",
                        "BaseCraft does not store these options yet.",
                    );
                    wpf::text(ui, o, 24.0, 76.0, s, wpf::INK_OFF);
                }
            }
            if wpf::button(ui, at(o, [315.0, 447.0, 75.0, 22.0]), "OK", true, true).clicked() {
                close = Some(true);
            }
            let r = at(o, [395.0, 447.0, 75.0, 22.0]);
            if wpf::button(ui, r, l("Annuler", "Cancel"), true, false).clicked() {
                close = Some(false);
            }
        });
        if shut {
            close = Some(false);
        }
        if close == Some(true)
            && let Some((on, beep)) = self.spell.options
        {
            with(|d| d.session.beep = beep);
            if let Some(d) = self.doc.as_mut() {
                let mut b = d.file.bytes().to_vec();
                let lay = fmstore::update::Layout::default();
                match fmstore::file_options::write_underline_questionable(&mut b, on, lay) {
                    Ok(Some(_)) => match d.file.replaced(b) {
                        Ok(f) => {
                            d.file = f;
                            self.dirty = true;
                            self.spell.underline = Some(on);
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    },
                    Ok(None) => {}
                    Err(e) => self.error = Some(format!("{e:?}")),
                }
            }
        }
        if close.is_some() {
            self.spell.options = None;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn export_done() -> &'static str {
    l("Exportation terminée.", "Export complete.")
}

#[cfg(not(target_arch = "wasm32"))]
fn import_done() -> &'static str {
    l("Importation terminée.", "Import complete.")
}

/// *Importer…*: the file's new words into `user`, skipping those the main
/// dictionary knows (LOC-03 §2.5.1).
#[cfg(not(target_arch = "wasm32"))]
fn import_words(user: &mut UserDictionary, file: &[u8]) {
    with(|d| {
        let none = WordList::default();
        let main = d.main.as_ref().and_then(Option::as_ref).unwrap_or(&none);
        user.import(file, main);
    });
}

fn no_main() -> &'static str {
    l(
        "Aucun dictionnaire principal n'est installé : seul le dictionnaire utilisateur est utilisé.",
        "No main dictionary is installed: only the user dictionary is used.",
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use egui_kittest::kittest::Queryable;

    use super::*;
    use crate::ui_tests::harness_for;

    /// A file with one text field and one record holding `text`.
    fn notes_app(text: &str) -> App {
        let mut file =
            fmp12::File::from_bytes(fmp12::schema_edit::new_file("Notes").unwrap()).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let spec = fmp12::schema_edit::FieldSpec::new("Body", fmp12::schema::DataType::Text);
        let f = db.add_field(&mut file, t, &spec).unwrap();
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(f, text.into())]);
        let mut app = App::default();
        app.open("Notes".into(), db.save(&file).unwrap());
        app
    }

    /// Edit › Spelling › Check Record on a sample record with a tiny word
    /// list: Replace with a suggestion, Learn, Skip, Done; the record gets
    /// the replacement and a second check finds nothing.
    #[test]
    fn spelling_dialog_flow() {
        set_main(Some(WordList::parse("bonjour\nle\nmonde\n")));
        let mut h = harness_for(notes_app("Bonjour le mond zqx mond"));
        h.run_steps(2);
        h.state_mut().open_spelling(Scope::Record);
        h.run_steps(2);
        let c = h.state().spell.check.as_ref().unwrap();
        assert_eq!(c.word, "mond");
        assert_eq!(c.suggestions, ["monde"]);
        assert_eq!(
            (c.walk.words_checked(), c.walk.questionable_count()),
            (3, 1)
        );
        h.get_by_label("monde").click();
        h.run_steps(2);
        h.get_by_label(l("Remplacer", "Replace")).click();
        h.run_steps(2);
        assert_eq!(h.state().spell.check.as_ref().unwrap().word, "zqx");
        h.get_by_label(l("Enregistrer", "Learn")).click();
        h.run_steps(2);
        assert_eq!(h.state().spell.check.as_ref().unwrap().word, "mond");
        h.get_by_label(l("Ignorer tout", "Skip")).click();
        h.run_steps(2);
        let c = h.state().spell.check.as_ref().unwrap();
        assert!(c.walk.finished());
        assert_eq!(c.walk.status(), fmstore::spelling::STATUS_DONE);
        assert_eq!(c.walk.checked_text(), "5 mot(s) vérifié(s)");
        assert_eq!(c.walk.questionable_text(), "3 Douteux");
        h.get_by_label(l("Fin", "Done")).click();
        h.run_steps(2);
        assert!(h.state().spell.check.is_none());
        let d = h.state().doc.as_ref().unwrap();
        let t = &d.db.tables[0];
        let f = t.fields.iter().find(|f| f.name == "Body").unwrap().id;
        assert_eq!(t.raw(0, f).unwrap(), "Bonjour le monde zqx mond");
        assert!(h.state().dirty);
        // Ignorer tout lasts for the session, Enregistrer is in the user
        // dictionary: nothing left.
        h.state_mut().open_spelling(Scope::Record);
        h.run_steps(2);
        let c = h.state().spell.check.as_ref().unwrap();
        assert!(c.walk.finished());
        assert_eq!(c.walk.questionable_count(), 0);
        assert!(with(|d| d.user.as_ref().unwrap().contains("zqx")));
    }

    /// LOC-03 S13 through the User Dictionary dialog: Importer… merges
    /// the file's new words, « Importation terminée. », and the user
    /// dictionary gets them only on OK.
    #[test]
    fn user_dictionary_import() {
        set_main(Some(WordList::parse("maison\nepsilon\n")));
        let mut app = notes_app("x");
        app.open_user_dictionary();
        let mut h = harness_for(app);
        h.run_steps(2);
        let user = &mut h.state_mut().spell.user.as_mut().unwrap().1;
        import_words(user, b"maison\r\nzqxomega\r\nepsilon\r\nzqx_under\r\n");
        h.state_mut().spell.notice = Some(import_done());
        h.run_steps(2);
        assert!(h.query_by_label(import_done()).is_some());
        assert!(h.query_by_label("zqxomega").is_some());
        assert!(h.query_by_label("maison").is_none());
        h.get_all_by_label("OK").last().unwrap().click();
        h.run_steps(2);
        assert!(h.state().spell.notice.is_none() && h.state().spell.user.is_some());
        assert!(!with(|d| d.user.as_ref().unwrap().contains("zqxomega")));
        h.get_by_label("OK").click();
        h.run_steps(2);
        assert!(h.state().spell.user.is_none());
        assert!(with(|d| {
            let u = d.user.as_ref().unwrap();
            u.contains("zqxomega") && u.contains("under") && !u.contains("epsilon")
        }));
    }

    /// File Options › Spelling writes the underline bit into the file, and
    /// the editor's layouter underlines what the dictionaries lack.
    #[test]
    fn underline_option() {
        let mut app = notes_app("x");
        let on = |a: &App| {
            fmstore::file_options::read_underline_questionable(a.doc.as_ref().unwrap().file.bytes())
                .unwrap()
        };
        let before = on(&app);
        app.open_file_options();
        app.spell.options.as_mut().unwrap().0 = !before.unwrap_or(false);
        let mut h = harness_for(app);
        h.run_steps(2);
        h.get_by_label("OK").click();
        h.run_steps(2);
        assert_eq!(on(h.state()), before.map(|b| !b));
        set_main(Some(WordList::parse("bonjour\n")));
        assert_eq!(questionable("Bonjour zqx"), vec![(8..11)]);
    }
}
