//! Editing in Browse mode: Edit › Undo / Redo of the field being edited
//! (APP-04, `fmstore::undo`; egui's own TextEdit undo never sees Ctrl+Z),
//! the Insert menu
//! (Current Date, Time, User Name, From Index, From Last Visited Record)
//! at the cursor of the field last edited, and Edit › Preferences.

use eframe::egui;
use fmstore::undo::Action;
use script::{FieldKey, FieldState};

use crate::toolbar::{Focus, insert_at_cursor, last_focus};
use crate::{App, Mode, i18n, tr};

pub fn tx(key: &'static str) -> &'static str {
    if !i18n::french() {
        return tr(key);
    }
    match key {
        "Current Date" => "Date du jour",
        "Current Time" => "Heure actuelle",
        "Current User Name" => "Nom de l'utilisateur actuel",
        "From Index…" => "Index…",
        "From Last Visited Record" => "Du dernier enregistrement consulté",
        "Insert from Index" => "Insérer depuis l'index",
        "OK" => "OK",
        "Cancel" => "Annuler",
        k => tr(k),
    }
}

/// Edit › Undo and Redo, `(label, enabled)` (APP-04 §2.1): fmstore's
/// French labels, or their English equivalents.
pub fn undo_labels((undo, redo): (Option<Action>, Option<Action>)) -> [(String, bool); 2] {
    if i18n::french() {
        return fmstore::undo::labels(undo, redo);
    }
    let item = |a: Option<Action>, verb: &'static str, none: &'static str| match a {
        Some(a) => (format!("{} {}", tx(verb), tx(english(a))), true),
        None => (tx(none).to_string(), false),
    };
    [
        item(undo, "Undo", "Can't Undo"),
        item(redo, "Redo", "Can't Redo"),
    ]
}

/// Layout mode's Undo and Redo items ([`crate::design::Designer::undo_steps`]):
/// as [`undo_labels`], and the bare verb for an edit APP-04 names no
/// action for (`Some(None)`).
pub fn step_labels([undo, redo]: [Option<Option<Action>>; 2]) -> [(String, bool); 2] {
    let named = undo_labels((undo.flatten(), redo.flatten()));
    // 🔸 ponytail: FileMaker's wording for resize, Inspector, parts,
    // groups, z-order and Layout Setup steps is not observed yet; the bare
    // « Annuler » / « Rétablir » until APP-04 v1.1 gives it.
    let verbs = if i18n::french() {
        ["Annuler", "Rétablir"]
    } else {
        [tx("Undo"), tx("Redo")]
    };
    let mut out = named;
    for (i, s) in [undo, redo].into_iter().enumerate() {
        if s == Some(None) {
            out[i] = (verbs[i].to_string(), true);
        }
    }
    out
}

fn english(a: Action) -> &'static str {
    match a {
        Action::Typing => "Typing",
        Action::Cut => "Cut",
        Action::Paste => "Paste",
        Action::Clear => "Clear",
        Action::New => "New",
        Action::Move => "Move",
        Action::Delete => "Delete",
    }
}

/// The selection of text edit `id`: start and size, in characters.
pub fn selection(ctx: &egui::Context, id: egui::Id) -> (usize, usize) {
    egui::TextEdit::load_state(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map_or((0, 0), |r| {
            let (a, b) = (r.primary.index.0, r.secondary.index.0);
            (a.min(b), a.abs_diff(b))
        })
}

/// A change of the field being edited, recorded while drawing.
type Change = (Action, FieldKey, FieldState, FieldState);

#[derive(Default)]
pub struct State {
    /// APP-04: the history of the field being edited (shared with
    /// scripts' step 45 while they run).
    pub undo: script::FieldHistory,
    /// APP-04 §2.3: the layout history kept over a trip to Browse mode
    /// (layout id, history).
    pub layout: Option<(u32, crate::design::LayoutUndo)>,
    /// Where the menu bar was drawn last.
    pub menu_bar: Option<egui::Rect>,
    /// Record shown now and the one shown before (From Last Visited).
    now: Option<(u32, usize)>,
    last: Option<(u32, usize)>,
    /// Insert › From Index…: the field, its values, the one picked.
    index: Option<(Focus, Vec<String>, Option<usize>)>,
}

fn new_edits_id() -> egui::Id {
    egui::Id::NULL.with("bc_new_edits")
}

/// A change typed into field `key` while drawing (collected by
/// [`App::editing_frame`]): a cut or a paste this frame, else typing.
pub fn record(ctx: &egui::Context, key: FieldKey, before: FieldState, after: FieldState) {
    let action = ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Cut => Some(Action::Cut),
            egui::Event::Paste(_) => Some(Action::Paste),
            _ => None,
        })
    });
    let c = (action.unwrap_or(Action::Typing), key, before, after);
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Change>>(new_edits_id())
            .push(c)
    });
}

/// The field being edited in Browse mode: its text edit has the focus.
fn field_here(ctx: &egui::Context) -> Option<FieldKey> {
    last_focus(ctx)
        .filter(|f| ctx.memory(|m| m.has_focus(f.id)))
        .and_then(|f| f.record)
}

impl App {
    /// Each frame: changes typed while drawing join the field's history;
    /// the record shown is remembered (From Last Visited Record).
    pub fn editing_frame(&mut self, ctx: &egui::Context) {
        let new: Vec<Change> = ctx.data_mut(|d| d.remove_temp(new_edits_id()).unwrap_or_default());
        let h = &mut self.edits.undo;
        for (action, key, before, after) in new {
            if h.top_key() != Some(&key) {
                h.clear();
            }
            h.push(action, key, before, after);
        }
        if self.mode() == Mode::Browse
            && let (Some(t), Some(r)) = (self.table(), self.current_record())
            && self.edits.now != Some((t, r))
        {
            self.edits.last = self.edits.now.replace((t, r));
        }
        self.index_dialog(ctx);
    }

    /// After drawing: the field's history is emptied once the field is
    /// left (APP-04 §2.2: Tab, a click elsewhere, a mode change), not for
    /// the menus (the field gets the focus back after Undo).
    pub fn editing_end_frame(&mut self, ctx: &egui::Context) {
        let here = field_here(ctx).filter(|_| self.mode() == Mode::Browse);
        let menu = ctx.any_popup_open()
            || ctx
                .pointer_latest_pos()
                .is_some_and(|p| self.edits.menu_bar.is_some_and(|r| r.contains(p)));
        let h = &mut self.edits.undo;
        if h.top_key().is_some_and(|k| Some(k) != here.as_ref()) && !menu {
            h.clear();
        }
    }

    /// Undo or Redo of the field being edited: its text and selection
    /// come back, and it keeps the focus.
    fn undo_redo(&mut self, ctx: &egui::Context, redo: bool) {
        let h = &mut self.edits.undo;
        let Some(e) = (if redo { h.redo() } else { h.undo() }) else {
            return;
        };
        let (t, rec, key) = e.key;
        let (text, (a, n)) = if redo { &e.after } else { &e.before }.clone();
        let Some(d) = self.doc.as_mut() else { return };
        let Some(s) =
            d.db.tables
                .iter_mut()
                .find(|x| x.id == t)
                .and_then(|x| x.raw_mut(rec, key))
        else {
            return;
        };
        *s = text;
        d.db.touch(t, rec);
        self.dirty = true;
        self.editing = Some((t, rec));
        if let Some(f) = last_focus(ctx).filter(|f| f.record == Some((t, rec, key))) {
            use egui::text::{CCursor, CCursorRange};
            let mut st = egui::TextEdit::load_state(ctx, f.id).unwrap_or_default();
            let range = CCursorRange::two(CCursor::new(a), CCursor::new(a + n));
            st.cursor.set_char_range(Some(range));
            st.store(ctx, f.id);
            ctx.memory_mut(|m| m.request_focus(f.id));
        }
    }

    /// Edit menu outside Layout mode: Undo, Redo, Find/Replace, Preferences.
    pub fn edit_menu(&mut self, ui: &mut egui::Ui) {
        let [undo, redo] = undo_labels(self.edits.undo.next_actions());
        for ((label, on), key, is_redo) in [(undo, "Ctrl+Z", false), (redo, "Ctrl+Y", true)] {
            if ui
                .add_enabled(on, egui::Button::new(label).shortcut_text(key))
                .clicked()
            {
                ui.close();
                self.undo_redo(ui.ctx(), is_redo);
            }
        }
        ui.separator();
        self.edit_menu_items(ui);
        ui.separator();
        self.prefs_menu(ui);
    }

    /// The field last edited, if it shows on the current record.
    fn insert_target(&mut self, ctx: &egui::Context) -> Option<Focus> {
        let f = last_focus(ctx)?;
        let (t, rec, _) = f.record?;
        (self.mode() == Mode::Browse
            && self.table() == Some(t)
            && self.current_record() == Some(rec))
        .then_some(f)
    }

    /// Insert menu entries of Browse mode.
    pub fn insert_menu_items(&mut self, ui: &mut egui::Ui) {
        let on = self.insert_target(ui.ctx()).is_some();
        ui.separator();
        for (what, key) in [
            ("Current Date", "Ctrl+-"),
            ("Current Time", "Ctrl+;"),
            ("Current User Name", "Ctrl+Shift+N"),
        ] {
            if ui
                .add_enabled(on, egui::Button::new(tx(what)).shortcut_text(key))
                .clicked()
            {
                ui.close();
                self.insert_now(ui.ctx(), what);
            }
        }
        ui.separator();
        if ui
            .add_enabled(
                on,
                egui::Button::new(tx("From Index…")).shortcut_text("Ctrl+I"),
            )
            .clicked()
        {
            ui.close();
            self.open_index(ui.ctx());
        }
        let last = on
            && self
                .edits
                .last
                .is_some_and(|(t, _)| Some(t) == self.table());
        if ui
            .add_enabled(
                last,
                egui::Button::new(tx("From Last Visited Record")).shortcut_text("Ctrl+'"),
            )
            .clicked()
        {
            ui.close();
            self.insert_last_visited(ui.ctx());
        }
    }

    /// Inserts `text` at the cursor of the field last edited.
    fn insert_text(&mut self, ctx: &egui::Context, f: Focus, text: &str) {
        let Some((t, rec, key)) = f.record else {
            return;
        };
        let Some(d) = self.doc.as_mut() else { return };
        if !d.db.can_edit_field(t, rec, engine::split_rep_key(key).0) {
            return;
        }
        let Some(tbl) = d.db.tables.iter_mut().find(|x| x.id == t) else {
            return;
        };
        let Some(s) = tbl.raw_mut(rec, key) else {
            return;
        };
        let before = (s.clone(), selection(ctx, f.id));
        insert_at_cursor(ctx, f.id, s, text);
        let after = (s.clone(), selection(ctx, f.id));
        d.db.touch(t, rec);
        self.dirty = true;
        self.editing = Some((t, rec));
        record(ctx, (t, rec, key), before, after);
    }

    /// Insert › Current Date, Current Time, Current User Name.
    fn insert_now(&mut self, ctx: &egui::Context, what: &str) {
        let Some(f) = self.insert_target(ctx) else {
            return;
        };
        let flag = match what {
            "Current Date" => "CurrentDate",
            "Current Time" => "CurrentTime",
            _ => "UserName",
        };
        let Some(d) = self.doc.as_ref() else { return };
        let Some((t, rec, _)) = f.record else { return };
        let v =
            d.db.eval_source(&format!("Get ( {flag} )"), t, 0, Some(rec));
        let text = engine::stored_text(&v, &d.db.locale);
        self.insert_text(ctx, f, &text);
    }

    /// Insert › From Index…: the field's values in all records, sorted.
    fn open_index(&mut self, ctx: &egui::Context) {
        let Some(f) = self.insert_target(ctx) else {
            return;
        };
        let (Some((t, _, key)), Some(d)) = (f.record, self.doc.as_ref()) else {
            return;
        };
        let values = d.db.index_values(t, engine::split_rep_key(key).0);
        self.edits.index = Some((f, values, None));
    }

    fn index_dialog(&mut self, ctx: &egui::Context) {
        let Some((f, values, pick)) = self.edits.index.as_mut() else {
            return;
        };
        let mut answer = None;
        egui::Modal::new(egui::Id::NULL.with("bc_insert_index")).show(ctx, |ui| {
            ui.set_min_width(280.0);
            ui.heading(tx("Insert from Index"));
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for (i, v) in values.iter().enumerate() {
                        let r = ui.selectable_label(*pick == Some(i), v);
                        if r.clicked() {
                            *pick = Some(i);
                        }
                        if r.double_clicked() {
                            answer = Some(true);
                        }
                    }
                });
            ui.horizontal(|ui| {
                if ui.button(tx("OK")).clicked() {
                    answer = Some(true);
                }
                if ui.button(tx("Cancel")).clicked() {
                    answer = Some(false);
                }
            });
        });
        let f = *f;
        let v = pick.and_then(|i| values.get(i).cloned());
        match (answer, v) {
            (Some(true), Some(v)) => {
                self.edits.index = None;
                self.insert_text(ctx, f, &v);
            }
            (Some(_), _) => self.edits.index = None,
            _ => {}
        }
    }

    /// Insert › From Last Visited Record: the field's value there.
    fn insert_last_visited(&mut self, ctx: &egui::Context) {
        let Some(f) = self.insert_target(ctx) else {
            return;
        };
        let (Some((t, _, key)), Some((lt, lr)), Some(d)) =
            (f.record, self.edits.last, self.doc.as_ref())
        else {
            return;
        };
        if lt != t {
            return;
        }
        let v = value_of(&d.db, t, lr, key);
        self.insert_text(ctx, f, &v);
    }

    /// Ctrl+Z / Ctrl+Y (Ctrl+Shift+Z) in or out of a field, taken before
    /// the field's text edit sees them, and the Insert menu's shortcuts.
    pub fn edit_keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers as M};
        if self.mode() != Mode::Browse || self.active.is_some() {
            return;
        }
        let key = |m: M, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let field = last_focus(ctx).filter(|f| f.record.is_some()).map(|f| f.id);
        let focus = ctx.memory(|m| m.focused());
        if focus.is_none() || focus == field {
            if key(M::COMMAND | M::SHIFT, Key::Z) || key(M::COMMAND, Key::Y) {
                self.undo_redo(ctx, true);
            } else if key(M::COMMAND, Key::Z) {
                self.undo_redo(ctx, false);
            }
        }
        if self.insert_target(ctx).is_none() {
            return;
        }
        if key(M::COMMAND, Key::Minus) {
            self.insert_now(ctx, "Current Date");
        } else if key(M::COMMAND, Key::Semicolon) {
            self.insert_now(ctx, "Current Time");
        } else if key(M::COMMAND | M::SHIFT, Key::N) {
            self.insert_now(ctx, "Current User Name");
        } else if key(M::COMMAND, Key::I) {
            self.open_index(ctx);
        } else if key(M::COMMAND, Key::Quote) {
            self.insert_last_visited(ctx);
        }
    }
}

/// Text of the value at `key` (field and repetition) of a record.
fn value_of(db: &engine::Database, t: u32, r: usize, key: u32) -> String {
    let (field, rep) = engine::split_rep_key(key);
    db.value_rep(t, r, field, rep).to_text()
}
