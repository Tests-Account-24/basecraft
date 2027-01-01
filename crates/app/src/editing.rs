//! Editing in Browse mode: Edit › Undo / Redo of the field being edited
//! (APP-04, `fmstore::undo`; egui's own TextEdit undo never sees Ctrl+Z),
//! the Insert menu
//! (Current Date, Time, User Name, From Index, From Last Visited Record)
//! at the cursor of the field last edited, and Edit › Preferences.

use eframe::egui;
use fmp12::schema::DataType;
use fmp12::triggers::event;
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
        "Index list" => "liste Liste d'index",
        "Show individual words" => "Mots un par un",
        "Re-sort values based on:" => "Trier de nouveau les valeurs en fonction de :",
        "Paste" => "Coller",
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
        Some(a) => (format!("{} {}", tx(verb), tx(a.english_name())), true),
        None => (tx(none).to_string(), false),
    };
    [
        item(undo, "Undo", "Can't Undo"),
        item(redo, "Redo", "Can't Redo"),
    ]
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
    /// A shortcut kept for the next frame, the field being ended first
    /// ([`App::end_field_first`]), and its window ([`script::Window::id`]).
    /// Dropped when a trigger's False keeps the field.
    pub held: Option<(u32, Vec<egui::Event>)>,
    /// The refused entry to go back to once its alert is gone: its editor
    /// and where its text ends.
    pub back: Option<(egui::Id, usize)>,
    /// APP-04 §2.3: the layout history kept over a trip to Browse mode
    /// (the layout as it was left, history).
    pub layout: Option<crate::design::KeptUndo>,
    /// The editor that Undo or Redo changed: the click on the menu item
    /// takes the focus from it later in the same frame.
    refocus: Option<egui::Id>,
    /// The field to go back to once the « not modifiable » alert is gone.
    refused: Option<egui::Id>,
    /// Where the menu bar was drawn last.
    pub menu_bar: Option<egui::Rect>,
    /// Record shown now and the one shown before (From Last Visited).
    now: Option<(u32, usize)>,
    pub last: Option<(u32, usize)>,
    /// Insert › From Index…: the field, its values, the one picked,
    /// *Mots un par un*.
    index: Option<(Focus, Vec<String>, Option<usize>, bool)>,
    /// The field typed in and not left yet ([`App::leave_field`]).
    typing: Option<Typing>,
    /// A trigger's script starts: the field typed in is not left for it.
    pub stays: bool,
    /// A window behind is being drawn: the field typed in is not its own.
    pub behind: bool,
}

/// A field typed in: what [`App::leave_field`] needs to leave it from
/// anywhere, its editor drawn again or not.
struct Typing {
    ctx: egui::Context,
    /// Its window ([`script::Window::id`]).
    window: u32,
    edit: egui::Id,
    at: FieldKey,
    /// The id of its record, which may move (none: a global's table may
    /// have no record).
    record: Option<u32>,
    /// The layout and the record shown (by id) while it is typed in.
    shown: (usize, Option<u32>),
    /// Its object and portal row; none in Table view.
    object: Option<(u64, Option<usize>)>,
    /// Its text is set; which of [`LEFT`] is to happen next.
    left: Option<usize>,
}

/// What leaving a changed field runs, in order.
const LEFT: [u16; 3] = [
    event::OBJECT_VALIDATE,
    event::OBJECT_SAVE,
    event::OBJECT_EXIT,
];

/// Our wording.
const TYPED_NOT_SAVED: &str = "A script left a record that does not pass its validation. The value being typed was not saved.";

/// Editor `edit` of value `at` holds nothing typed any more: what it kept
/// must not be written later.
pub(crate) fn forget_typing(ctx: &egui::Context, edit: egui::Id, at: FieldKey) {
    ctx.data_mut(|d| {
        d.remove_temp::<bool>(crate::modified_id(at));
        d.remove_temp::<(String, String)>(edit.with("system_form"));
        d.remove_temp::<String>(edit.with("refused_was"));
    });
}

impl Typing {
    /// The text typed, with that it started from in the system's form, or
    /// alone in the record. `None`: the field was left, or its record is
    /// gone. The place of the record is brought up to date.
    fn text(&mut self, db: &engine::Database) -> Option<(Option<String>, String)> {
        let m = crate::modified_id(self.at);
        self.ctx.data(|d| d.get_temp::<bool>(m))?;
        let (t, rec, key) = self.at;
        let table = db.table(t)?;
        if table.records.get(rec).map(|r| r.id) != self.record {
            self.ctx.data_mut(|d| d.remove_temp::<bool>(m));
            self.at.1 = crate::records::index_of(db, t, self.record?)?;
            let m = crate::modified_id(self.at);
            self.ctx.data_mut(|d| d.insert_temp(m, true));
        }
        let form = self.edit.with("system_form");
        let kept = self.ctx.data(|d| d.get_temp::<(String, String)>(form));
        Some(match kept {
            Some((init, typed)) => (Some(init), typed),
            None => (None, table.raw(self.at.1, key).cloned().unwrap_or_default()),
        })
    }
}

impl State {
    /// The stored text of the field typed in.
    pub(crate) fn typed_text(&self, db: &engine::Database) -> Option<String> {
        let (t, rec, key) = self.typing.as_ref()?.at;
        db.table(t)?.raw(rec, key).cloned()
    }
}

/// Whether the Enter key pressed is the keypad's. Only a Mac tells
/// (`crate::mac`): elsewhere both are Return.
pub(crate) fn keypad_enter() -> bool {
    #[cfg(target_os = "macos")]
    let keypad = crate::mac::keypad_enter();
    #[cfg(not(target_os = "macos"))]
    let keypad = false;
    keypad
}

/// The Table view cell being edited.
pub(crate) fn cell_id() -> egui::Id {
    egui::Id::NULL.with("bc_table_cell")
}

fn new_edits_id() -> egui::Id {
    egui::Id::NULL.with("bc_new_edits")
}

/// A change typed into field `key` while drawing (collected by
/// [`App::editing_frame`]): a cut or a paste this frame, a selection
/// cleared (Edit › Clear, the Delete key), else typing. Both
/// texts as its edit box shows them; the history keeps them as they are
/// stored, as a script's steps do.
pub fn record(ctx: &egui::Context, key: FieldKey, before: FieldState, after: FieldState) {
    let action = ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Cut => Some(Action::Cut),
            egui::Event::Paste(_) => Some(Action::Paste),
            egui::Event::Key {
                key: egui::Key::Delete,
                pressed: true,
                ..
            } if before.1.1 > 0 => Some(Action::Clear),
            _ => None,
        })
    });
    let c = (action.unwrap_or(Action::Typing), key, before, after);
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Change>>(new_edits_id())
            .push(c)
    });
}

/// SCH-03 v1.4 §2.8: the alert for a change refused in a field with
/// « Prohibit modification ».
pub(crate) const NOT_MODIFIABLE: &str =
    "This operation could not be completed because the target field is not modifiable.";

/// The same alert when the file itself is read-only on disk.
pub(crate) const FILE_NOT_MODIFIABLE: &str =
    "This action cannot be performed because this file is not modifiable.";

fn new_refusal_id() -> egui::Id {
    egui::Id::NULL.with("bc_new_refusal")
}

fn refused_in_id() -> egui::Id {
    egui::Id::NULL.with("bc_refused_in")
}

/// The editor the « not modifiable » alert keeps active while it is open.
pub(crate) fn refused_in(ui: &egui::Ui) -> Option<egui::Id> {
    ui.data(|d| d.get_temp(refused_in_id()))
}

fn told_id() -> egui::Id {
    egui::Id::NULL.with("bc_told")
}

/// Asks for an alert with `msg`, shown by [`App::take_refusal`].
pub(crate) fn tell(ctx: &egui::Context, msg: String) {
    ctx.data_mut(|d| d.insert_temp(told_id(), msg));
    ctx.request_repaint();
}

/// Asks for [`NOT_MODIFIABLE`]'s alert, shown by [`App::take_refusal`];
/// after it, editor `edit` has the keyboard again.
pub(crate) fn refuse(ctx: &egui::Context, edit: Option<egui::Id>) {
    ctx.data_mut(|d| d.insert_temp(new_refusal_id(), edit));
    ctx.request_repaint();
}

/// Before the editor `id` (field flags `flags`) of a field with « Prohibit
/// modification »: this frame's typing, Delete and Backspace are taken from
/// it and raise the alert; Cut and Paste do nothing (SCH-03 v1.4 §2.8).
pub(crate) fn refuse_entry(ui: &egui::Ui, id: egui::Id, flags: u64) {
    use egui::{Event, ImeEvent, Key};
    use fmp12::layouts::field_flags as ff;
    if !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    let mut refused = false;
    ui.input_mut(|i| {
        i.events.retain(|e| {
            let typing = match e {
                Event::Cut | Event::Paste(_) => return false,
                Event::Text(s)
                | Event::Ime(ImeEvent::Commit(s) | ImeEvent::Preedit { text: s, .. }) => {
                    !s.is_empty()
                }
                Event::Ime(ImeEvent::DeleteSurrounding { .. }) => true,
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => match key {
                    Key::Delete | Key::Backspace => true,
                    // They type a character unless they go to the next field.
                    Key::Enter => modifiers.is_none() && flags & ff::FO_NEXT_RETURN == 0,
                    Key::Tab => modifiers.is_none() && flags & ff::FO_NEXT_TAB == 0,
                    _ => false,
                },
                Event::AccessKitActionRequest(r) => {
                    r.action == egui::accesskit::Action::ReplaceSelectedText
                        && r.target_node == id.accesskit_id()
                }
                _ => false,
            };
            refused |= typing;
            !typing
        });
    });
    if refused {
        // Neither left nor entered again.
        ui.data_mut(|d| d.insert_temp(id.with("refocus"), true));
        refuse(ui.ctx(), Some(id));
    }
}

/// The field being edited in Browse mode: its text edit has the focus.
fn field_here(ctx: &egui::Context) -> Option<FieldKey> {
    last_focus(ctx)
        .filter(|f| ctx.memory(|m| m.has_focus(f.id)))
        .and_then(|f| f.record)
}

/// `text` becomes the value `at`: `here`, in the field entered
/// ([`field_here`]), to be set when it is left, as what is typed; else
/// (opening a menu left it) set at once.
fn put_text(
    ctx: &egui::Context,
    db: &mut engine::Database,
    at: FieldKey,
    here: bool,
    text: String,
) -> Option<()> {
    let (t, rec, key) = at;
    let s = db.table_mut(t, rec)?.raw_mut(rec, key)?;
    if here {
        // Edited in the system's form ([`crate::system_edit`]): there.
        let form = last_focus(ctx).map(|f| f.id.with("system_form"));
        let edited = form.and_then(|x| Some((x, ctx.data(|d| d.get_temp::<(String, String)>(x))?)));
        let was = match edited {
            Some((x, (init, _))) => {
                let was = s.clone();
                let text = db.edit_text(t, key, &text);
                ctx.data_mut(|d| d.insert_temp(x, (init, text)));
                was
            }
            None => std::mem::replace(s, text),
        };
        crate::note_modified(ctx, db, at, was);
    } else {
        db.set_typed(at, text);
    }
    Some(())
}

impl App {
    /// Each frame: changes typed while drawing join the field's history;
    /// the record shown is remembered (From Last Visited Record).
    pub fn editing_frame(&mut self, ctx: &egui::Context) {
        let new: Vec<Change> = ctx.data_mut(|d| d.remove_temp(new_edits_id()).unwrap_or_default());
        let h = &mut self.edits.undo;
        for (action, key, mut before, mut after) in new {
            let (t, _, k) = key;
            if let Some(d) = self.doc.as_ref()
                && crate::system_type(&d.db, t, engine::split_rep_key(k).0).is_some()
            {
                for x in [&mut before.0, &mut after.0] {
                    if let Ok(s) = d.db.entered_text(t, k, x) {
                        *x = s;
                    }
                }
            }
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

    /// What the alert of a refused change says.
    fn refusal(&self) -> &'static str {
        let file = (self.doc.as_ref()).is_some_and(|d| d.db.access.read_only);
        crate::tr(if file {
            FILE_NOT_MODIFIABLE
        } else {
            NOT_MODIFIABLE
        })
    }

    /// The alert of a change refused this frame ([`refuse`]), once.
    pub(crate) fn take_refusal(&mut self, ctx: &egui::Context) {
        if let Some(msg) = ctx.data_mut(|d| d.remove_temp::<String>(told_id())) {
            self.messages.push((String::new(), msg));
        }
        let new = ctx.data_mut(|d| d.remove_temp::<Option<egui::Id>>(new_refusal_id()));
        let Some(edit) = new else { return };
        let msg = self.refusal();
        if !self.messages.iter().any(|m| m.1 == msg) {
            self.messages.push((String::new(), msg.to_string()));
        }
        if let Some(edit) = edit {
            self.edits.refused = Some(edit);
            ctx.data_mut(|d| d.insert_temp(refused_in_id(), edit));
        }
    }

    /// That alert closed, its field is active again (egui gives a field no
    /// focus while the alert is the top layer).
    pub(crate) fn back_after_refusal(&mut self, ctx: &egui::Context) {
        let msg = self.refusal();
        if self.edits.refused.is_none() || self.messages.iter().any(|m| m.1 == msg) {
            return;
        }
        ctx.request_repaint();
        if ctx.memory(|m| m.top_modal_layer().is_none())
            && let Some(edit) = self.edits.refused.take()
        {
            ctx.data_mut(|d| d.remove::<egui::Id>(refused_in_id()));
            ctx.memory_mut(|m| m.request_focus(edit));
        }
    }

    /// Whether the user may not change field `f`'s value (« Prohibit
    /// modification »).
    pub(crate) fn prohibited(&self, f: Focus) -> bool {
        let field = |(t, _, key)| (t, engine::split_rep_key(key).0);
        let d = self.doc.as_ref();
        f.record
            .map(field)
            .is_some_and(|(t, f)| d.is_some_and(|d| d.db.entry_refused(t, f)))
    }

    /// After drawing: the field's history is emptied once the field is
    /// left (APP-04 §2.2: Tab, a click elsewhere, a mode change), not for
    /// the menus (the field gets the focus back after Undo).
    pub fn editing_end_frame(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.edits.refocus.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        let here = field_here(ctx).filter(|_| self.mode() == Mode::Browse);
        let menu = ctx.any_popup_open()
            || ctx
                .pointer_latest_pos()
                .is_some_and(|p| self.edits.menu_bar.is_some_and(|r| r.contains(p)));
        let h = &mut self.edits.undo;
        if h.top_key().is_some_and(|k| Some(k) != here.as_ref()) && !menu {
            h.clear();
        }
        // The shortcut did not go to another record or Find mode.
        let waits = self.asking() || self.pre_runs() || self.leaving.shortcut.is_some();
        if self.edits.held.is_none() && !waits {
            self.leaving.was_in = None;
        }
    }

    /// After a window is drawn: the field typed in, for
    /// [`Self::leave_field`]. One no longer drawn (its tab panel, the view
    /// or the scroll changed) is left, if its text reads.
    pub(crate) fn note_typing(&mut self, ctx: &egui::Context) {
        if self.edits.behind {
            return;
        }
        let window = self.win.id;
        let typed = |at| ctx.data(|d| d.get_temp::<bool>(crate::modified_id(at)).is_some());
        // Its editor told that it was left.
        let left =
            (self.edits.typing).take_if(|x| x.window == window && x.left.is_none() && !typed(x.at));
        if left.is_some() {
            // Its object may be hidden now.
            ctx.request_repaint();
        }
        if self.mode() == Mode::Browse
            && let Some(f) = last_focus(ctx).filter(|f| ctx.memory(|m| m.has_focus(f.id)))
            && let Some(at) = f.record
            && typed(at)
        {
            let table = self.doc.as_ref().and_then(|d| d.db.table(at.0));
            let record = table.and_then(|t| Some(t.records.get(at.1)?.id));
            if self.edits.typing.as_ref().is_some_and(|x| x.edit != f.id) {
                self.leave_field();
            }
            let shown = self.shown_now();
            self.edits.typing = Some(Typing {
                ctx: ctx.clone(),
                window,
                edit: f.id,
                at,
                record,
                shown,
                object: crate::object_of(ctx, f.id),
                left: None,
            });
            return;
        }
        let hidden = |x: &Typing| x.window == window && ctx.read_response(x.edit).is_none();
        if self.edits.typing.as_ref().is_some_and(hidden) && self.typed_reads() {
            self.leave_once();
        }
    }

    /// The object typed in and its row, until its editor told that it was
    /// left.
    pub(crate) fn typed_in(&self, ctx: &egui::Context) -> Option<(u64, crate::RowKey)> {
        let mut x = self.edits.typing.iter();
        let x = x.find(|x| x.window == self.win.id && x.left.is_none())?;
        crate::object_row(ctx, x.edit)
    }

    /// [`Self::leave_field`] for what is looked at in each frame: a trigger
    /// whose script asked goes on with its answer, and does not ask again.
    fn leave_once(&mut self) {
        let ok = self.leave_field();
        self.or_later(ok, Self::leave_once);
    }

    /// The record is reverted: so is what is being typed in it.
    pub(crate) fn revert_typing(&mut self) {
        let window = self.win.id;
        if let Some(x) = self.edits.typing.take_if(|x| x.window == window) {
            forget_typing(&x.ctx, x.edit, x.at);
        }
    }

    /// The layout and the record shown (by id).
    fn shown_now(&mut self) -> (usize, Option<u32>) {
        let r = self.current_record();
        let id = || {
            let t = self.doc.as_ref()?.db.table(self.table()?)?;
            Some(t.records.get(r?)?.id)
        };
        (self.layout, id())
    }

    /// Whether the text typed is no refused entry.
    fn typed_reads(&mut self) -> bool {
        let (Some(x), Some(d)) = (self.edits.typing.as_mut(), self.doc.as_ref()) else {
            return true;
        };
        let text = x.text(&d.db);
        text.is_none_or(|(_, s)| d.db.entered_text(x.at.0, x.at.2, &s).is_ok())
    }

    /// Leaves the field typed in, if there is one: whatever leaves the
    /// record or its window comes through here, since its editor may never
    /// be drawn again. As when Tab leaves it, its text is read and set,
    /// with what follows it, then OnObjectValidate, OnObjectSave and
    /// OnObjectExit run. False when the entry is refused (its alert shows)
    /// or a trigger keeps the field or waits.
    pub(crate) fn leave_field(&mut self) -> bool {
        // (So does the name typed in a heading of Table view.)
        if !self.edits.stays && !self.end_naming(false, false) {
            return false;
        }
        // Drawn while another window has it, or for a script.
        if self.edits.stays
            || self
                .edits
                .typing
                .as_ref()
                .is_none_or(|x| x.window != self.win.id)
        {
            return true;
        }
        // One of its triggers waits for an answer: not run again meanwhile.
        if self.pre_runs() && self.edits.typing.as_ref().is_some_and(|x| x.left.is_some()) {
            return false;
        }
        let (Some(mut x), Some(d)) = (self.edits.typing.take(), self.doc.as_mut()) else {
            return true;
        };
        let ctx = x.ctx.clone();
        if x.left.is_none() {
            if crate::entry_refused(&ctx) {
                self.edits.typing = Some(x);
                return false;
            }
            let Some((init, typed)) = x.text(&d.db) else {
                forget_typing(&ctx, x.edit, x.at);
                return true;
            };
            let (t, rec, key) = x.at;
            if init.as_ref() == Some(&typed) {
                // Unchanged: the stored text stays.
                forget_typing(&ctx, x.edit, x.at);
                return true;
            }
            // Left, a drop-down list takes the completion too.
            let typed = crate::controls::take_completed(&ctx, x.edit, &typed).unwrap_or(typed);
            let read = init.is_some() || !calc::functions::use_system_formats().0;
            let form = x.edit.with("system_form");
            ctx.data_mut(|d| d.remove_temp::<(String, String)>(form));
            let mut was = None;
            if let Some(s) = d.db.table_mut(t, rec).and_then(|y| y.raw_mut(rec, key)) {
                let raw = std::mem::replace(s, typed);
                was = init.is_some().then_some(raw);
            }
            let field = engine::split_rep_key(key).0;
            let ty = crate::system_type(&d.db, t, field).map(|y| (y, d.db.locale.clone()));
            let state = (false, true, read, false);
            let edit = (x.edit, was, None, ty.as_ref());
            crate::commit_entry(&ctx, &mut d.db, x.at, state, edit);
            if crate::entry_refused(&ctx) {
                self.edits.typing = Some(x);
                return false;
            }
            let mut global = false;
            if let Some(tb) = d.db.tables.iter_mut().find(|y| y.id == t) {
                tb.held_globals.remove(&key);
                global = tb.is_global(key);
            }
            // A trigger's script may have committed the record meanwhile.
            self.committed(t);
            if !global && self.editing.is_none() {
                self.editing = self.table().zip(self.current_record());
            }
            // The editor, if it is drawn again, has nothing left to tell.
            let entered = x.edit.with("before");
            let entered = ctx.data_mut(|d| d.remove_temp::<String>(entered));
            ctx.memory_mut(|m| m.surrender_focus(x.edit));
            if x.object.is_none() || entered.is_none() {
                return true;
            }
        }
        let Some((o, row)) = x.object else {
            return true;
        };
        let m = crate::modified_id(x.at);
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::NULL.with(("bc_validate", o)), (x.edit, m, row));
            d.insert_temp(egui::Id::NULL.with(("bc_exit", o)), (x.edit, row));
        });
        for (i, ev) in LEFT.into_iter().enumerate().skip(x.left.unwrap_or(0)) {
            // As in `object_events`: OnObjectSave waits for no other script.
            if ev == event::OBJECT_SAVE && !self.may_run() {
                self.fire_object(o, ev);
                continue;
            }
            let t = self.object_trigger(o, ev);
            if self.run_pre(t, Some(o), Default::default()) {
                continue;
            }
            let keep = move |a: &mut App| {
                a.edits.typing = None;
                a.leaving.still = (ev != event::OBJECT_EXIT).then_some(o);
                a.back_to(&ctx, o);
            };
            if self.pre_runs() {
                x.left = Some(i);
                self.edits.typing = Some(x);
                self.leaving.refused = Some(Box::new(keep));
            } else {
                keep(self);
            }
            return false;
        }
        true
    }

    /// A script ran while a field was typed in, `was` its stored text
    /// before. The script's own value of the field stays; a field the
    /// script took away from the user is left, and its record committed.
    pub(crate) fn typing_after_script(&mut self, was: Option<String>) {
        let Some(mut x) = self.edits.typing.take_if(|x| x.left.is_none()) else {
            return;
        };
        let ctx = x.ctx.clone();
        let (old, same) = (x.at, self.edits_value(x.at) == was);
        let text = self.doc.as_ref().and_then(|d| x.text(&d.db));
        let Some((init, typed)) = text else {
            forget_typing(&ctx, x.edit, old);
            return;
        };
        let here = self.win.id == x.window && self.mode() == Mode::Browse;
        let here = here && self.shown_now() == x.shown && old == x.at;
        if !same && old == x.at {
            // Its editor shows it.
            forget_typing(&ctx, x.edit, old);
            return;
        }
        if here {
            self.edits.typing = Some(x);
            return;
        }
        forget_typing(&ctx, x.edit, old);
        forget_typing(&ctx, x.edit, x.at);
        if init.as_ref() == Some(&typed) {
            return;
        }
        let read = init.is_some() || !calc::functions::use_system_formats().0;
        let (t, rec, key) = x.at;
        let Some(d) = self.doc.as_mut() else { return };
        let typed = match read.then(|| d.db.entered_text(t, key, &typed)) {
            Some(Err(e)) => {
                self.messages.push((String::new(), crate::refusal_text(&e)));
                return;
            }
            Some(Ok(v)) => v,
            None => typed,
        };
        let before = d.db.table(t).and_then(|y| y.records.get(rec).cloned());
        d.db.set_typed(x.at, typed);
        if let Some(tb) = d.db.tables.iter_mut().find(|y| y.id == t) {
            tb.held_globals.remove(&key);
        }
        let global = d.db.table(t).is_some_and(|y| y.is_global(key));
        if global || fmp12::graph::external_source(t).is_some() {
            self.changed(t);
            self.commit_foreign();
        } else if d.db.validate_commit(t, rec, false, true).is_empty() {
            d.db.commit_record(t, rec);
            self.changed(t);
        } else {
            let y = d.db.table_mut(t, rec);
            if let (Some(y), Some(b)) = (y.and_then(|y| y.records.get_mut(rec)), before) {
                *y = b;
            }
            self.messages
                .push((String::new(), crate::tr(TYPED_NOT_SAVED).into()));
        }
    }

    fn edits_value(&self, (t, rec, key): FieldKey) -> Option<String> {
        self.doc.as_ref()?.db.table(t)?.raw(rec, key).cloned()
    }

    /// A shortcut that leaves the record or its mode while a field is
    /// being edited: the field is left first, as Tab leaves it (its text
    /// read, lookups, a refusal), and the shortcut acts on the next frame.
    /// `keys`: this window takes the keyboard. A refused entry drops the
    /// shortcut.
    pub(crate) fn end_field_first(&mut self, ctx: &egui::Context, keys: bool) {
        use egui::{Event, Key, Modifiers as M};
        const LEAVE: [Key; 14] = [
            Key::N,
            Key::D,
            Key::T,
            Key::J,
            Key::R,
            Key::F,
            Key::U,
            Key::L,
            Key::S,
            Key::W,
            Key::Q,
            Key::P,
            Key::ArrowUp,
            Key::ArrowDown,
        ];
        // Only in the window it was typed in: every window of the file is
        // drawn through here.
        let window = self.win.id;
        if let Some((_, held)) = self.edits.held.take_if(|h| h.0 == window)
            && keys
            && !crate::entry_refused(ctx)
        {
            ctx.input_mut(|i| i.events.extend(held));
        }
        if !keys || self.mode() != Mode::Browse || self.active.is_some() && !self.paused() {
            return;
        }
        let focus = ctx.memory(|m| m.focused());
        let cell = ctx.data(|d| d.get_temp::<egui::Id>(cell_id()));
        let field = last_focus(ctx).filter(|f| f.record.is_some()).map(|f| f.id);
        let Some(id) = focus.filter(|f| Some(*f) == field || Some(*f) == cell) else {
            return;
        };
        // On a Mac the arrows take Control (`crate::menus::pressed_keys`);
        // with Command they stay in the field's text.
        let mac = ctx.os().is_mac();
        let with = |k: &Key| match k {
            Key::ArrowUp | Key::ArrowDown if mac => M::CTRL,
            _ => M::COMMAND,
        };
        let leaves = |e: &Event| {
            matches!(e, Event::Key { key, pressed: true, modifiers, .. }
                if LEAVE.contains(key) && modifiers.matches_exact(with(key)))
        };
        let held: Vec<Event> = ctx.input_mut(|i| {
            let (held, rest) = std::mem::take(&mut i.events).into_iter().partition(leaves);
            i.events = rest;
            held
        });
        if held.is_empty() {
            return;
        }
        self.edits.held = Some((window, held));
        // Not a portal's: which row would it be (not observed).
        let l = self.doc.as_ref().and_then(|d| d.layouts.get(self.layout));
        let in_portal = |id: u64| {
            let of = |id: u64| l?.objects.iter().find(|o| o.id == id);
            std::iter::successors(of(id), |o| of(o.parent?)).any(|o| o.kind == 9)
        };
        self.leaving.was_in = self.m8.focus.filter(|o| !in_portal(*o));
        ctx.request_repaint();
        // Text typed in this very frame goes into the field first.
        if !ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::Text(_) | Event::Paste(_) | Event::Ime(_)))
        }) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }

    /// Undo or Redo of the field being edited: its text and selection
    /// come back, and it keeps the focus.
    pub(crate) fn undo_redo(&mut self, ctx: &egui::Context, redo: bool) {
        let h = &mut self.edits.undo;
        let Some(e) = (if redo { h.redo() } else { h.undo() }) else {
            return;
        };
        let (t, rec, key) = e.key;
        // The option may have been set since.
        let field = engine::split_rep_key(key).0;
        if (self.doc.as_ref()).is_some_and(|d| d.db.entry_refused(t, field)) {
            return;
        }
        let (text, (a, n)) = if redo { &e.after } else { &e.before }.clone();
        let Some(d) = self.doc.as_mut() else { return };
        let here = field_here(ctx) == Some((t, rec, key));
        if put_text(ctx, &mut d.db, (t, rec, key), here, text).is_none() {
            return;
        }
        // A global's value is the table's: no record is opened (REC-02 §2.2).
        let global = d.db.table(t).is_some_and(|x| x.is_global(key));
        if !global {
            d.db.touch(t, rec);
        }
        self.changed(t);
        if !global {
            self.editing = self.layout_record().or(Some((t, rec)));
        }
        if let Some(f) = last_focus(ctx).filter(|f| f.record == Some((t, rec, key))) {
            use egui::text::{CCursor, CCursorRange};
            let mut st = egui::TextEdit::load_state(ctx, f.id).unwrap_or_default();
            let range = CCursorRange::two(CCursor::new(a), CCursor::new(a + n));
            st.cursor.set_char_range(Some(range));
            st.store(ctx, f.id);
            ctx.memory_mut(|m| m.request_focus(f.id));
            self.edits.refocus = Some(f.id);
        }
    }

    /// The field last edited, if it shows on the current record.
    pub(crate) fn insert_target(&mut self, ctx: &egui::Context) -> Option<Focus> {
        let f = last_focus(ctx)?;
        let (t, rec, _) = f.record?;
        (self.mode() == Mode::Browse
            && self.table() == Some(t)
            && self.current_record() == Some(rec))
        .then_some(f)
    }

    /// [`Self::insert_target`] unless its value may not be changed: what
    /// the Insert menu's date, time, user name and last visited record need.
    pub(crate) fn insert_writable(&mut self, ctx: &egui::Context) -> Option<Focus> {
        self.insert_target(ctx).filter(|f| !self.prohibited(*f))
    }

    /// Inserts `text` at the cursor of the field last edited (in Find
    /// mode, the request field).
    pub(crate) fn insert_text(&mut self, ctx: &egui::Context, f: Focus, text: &str) {
        self.insert_value(ctx, f, text, None);
    }

    /// [`Self::insert_text`] of a value of type `ty`, in the file's form
    /// (`None`: the field's own type).
    fn insert_value(&mut self, ctx: &egui::Context, f: Focus, text: &str, ty: Option<DataType>) {
        if let Some(field) = f.find {
            // Read as typed there: a date in the file's form could be
            // another day. A related field's key holds its occurrence.
            let home = self.table().unwrap_or(0);
            let Some(d) = self.doc.as_ref() else { return };
            let table = match field >> 16 {
                0 => home,
                to => d.db.table_of(to).map_or(0, |t| t.id),
            };
            let own = (d.db.table(table)).and_then(|t| t.field(field & 0xFFFF));
            let ty = ty.or(own.map(|x| x.data_type));
            let loc = &d.db.locale;
            let text = ty.map_or_else(|| text.into(), |x| crate::system_form(text, x, loc));
            let s = self.request.entry(field).or_default();
            return insert_at_cursor(ctx, f.id, s, &text);
        }
        let Some((t, rec, key)) = f.record else {
            return;
        };
        let Some(d) = self.doc.as_mut() else { return };
        let field = engine::split_rep_key(key).0;
        if !d.db.can_edit_field(t, rec, field) {
            return;
        }
        if d.db.entry_refused(t, field) {
            // 🔸 From the index, or a suggested spelling.
            return refuse(ctx, Some(f.id));
        }
        if self.open_elsewhere(t, rec) {
            return;
        }
        let Some(d) = self.doc.as_mut() else { return };
        // The field could be modified before; a global opens no record.
        let global = d.db.table(t).is_some_and(|x| x.is_global(key));
        if !global {
            d.db.hold(t, rec);
        }
        let here = field_here(ctx) == f.record;
        let own = d.db.table(t).and_then(|x| x.field(field));
        let ty = ty.or(own.map(|x| x.data_type));
        let shown = ty.map_or_else(
            || text.into(),
            |x| crate::system_form(text, x, &d.db.locale),
        );
        let Some(tbl) = d.db.table_mut(t, rec) else {
            return;
        };
        let Some(s) = tbl.raw_mut(rec, key) else {
            return;
        };
        let sel = selection(ctx, f.id);
        let form = f.id.with("system_form");
        let edited = ctx.data(|x| x.get_temp::<(String, String)>(form));
        let before = edited.as_ref().map_or(&*s, |e| &e.1).clone();
        let mut after = before.clone();
        insert_at_cursor(
            ctx,
            f.id,
            &mut after,
            edited.as_ref().map_or(text, |_| &shown),
        );
        if here || edited.is_some() {
            // Set when the field is left, as what is typed.
            let was = s.clone();
            match edited {
                // A date or time edited in the system's form
                // ([`crate::system_edit`]): in its edit box.
                Some((init, _)) => {
                    ctx.data_mut(|x| x.insert_temp(form, (init, after.clone())));
                }
                None => s.clone_from(&after),
            }
            crate::note_modified(ctx, &mut d.db, (t, rec, key), was);
        } else {
            // The menu or the index had left it, and it may not come back.
            d.db.set_typed((t, rec, key), after.clone());
        }
        let (mut before, mut after) = ((before, sel), (after, selection(ctx, f.id)));
        if ctx.data(|x| x.get_temp::<(String, String)>(form).is_none()) {
            for x in [&mut before.0, &mut after.0] {
                *x = d.db.edit_text(t, key, x);
            }
        }
        if !global {
            d.db.touch(t, rec);
        }
        self.changed(t);
        if !global {
            self.editing = Some((t, rec));
        }
        record(ctx, (t, rec, key), before, after);
    }

    /// Insert › Current Date, Current Time, Current User Name. In Find
    /// mode the text itself goes into the request field, never an
    /// operator such as `//` (FND-01 §2.9).
    pub(crate) fn insert_now(&mut self, ctx: &egui::Context, what: &str) {
        let (flag, ty) = match what {
            "Current Date" => ("CurrentDate", DataType::Date),
            "Current Time" => ("CurrentTime", DataType::Time),
            _ => ("UserName", DataType::Text),
        };
        if self.mode() == Mode::Find {
            let Some(f) = last_focus(ctx) else { return };
            let (Some(_), Some(d)) = (f.find, self.doc.as_ref()) else {
                return;
            };
            let t = self.table().unwrap_or(0);
            let v = d.db.eval_source(&format!("Get ( {flag} )"), t, 0, None);
            let text = engine::stored_text(&v, &d.db.locale);
            return self.insert_value(ctx, f, &text, Some(ty));
        }
        let Some(f) = self.insert_writable(ctx) else {
            return;
        };
        let Some(d) = self.doc.as_ref() else { return };
        let Some((t, rec, _)) = f.record else { return };
        let v =
            d.db.eval_source(&format!("Get ( {flag} )"), t, 0, Some(rec));
        let text = engine::stored_text(&v, &d.db.locale);
        self.insert_value(ctx, f, &text, Some(ty));
    }

    /// The table and field whose index Insert › From Index… lists for
    /// `f`, a field entered or a request field; `None` for a global field
    /// (REC-02 v1.2 J10).
    pub(crate) fn index_field(&self, f: Focus) -> Option<(u32, u32)> {
        let db = &self.doc.as_ref()?.db;
        let (t, key) = match (f.find, f.record) {
            // A related field ([`engine::related_key`]).
            (Some(k), _) if k >> 16 != 0 => (db.table_of(k >> 16)?.id, k & 0xFFFF),
            (Some(k), _) => (self.table()?, k),
            (None, r) => r.map(|(t, _, key)| (t, key))?,
        };
        (!db.table(t)?.is_global(key)).then(|| (t, engine::split_rep_key(key).0))
    }

    /// Insert › From Index…: the field's values in all records, sorted.
    /// In a find request the value goes in as it is: an operator in it
    /// acts as one (FND-01 v1.6, J20).
    pub(crate) fn open_index(&mut self, ctx: &egui::Context) {
        let f = match self.mode() {
            Mode::Find => last_focus(ctx).filter(|f| f.find.is_some()),
            _ => self.insert_target(ctx),
        };
        let Some((f, (t, field))) = f.and_then(|f| Some((f, self.index_field(f)?))) else {
            return;
        };
        let Some(d) = self.doc.as_ref() else { return };
        let values = d.db.index_values(t, field);
        self.edits.index = Some((f, values, None, false));
    }

    /// « Index » at VIS-52's rectangles: a resizable 279 × 281 px WPF
    /// dialog; *Mots un par un* lists the values' words.
    fn index_dialog(&mut self, ctx: &egui::Context) {
        use crate::wpf::{self, INK, ROW_INK, at};
        let Some((f, values, pick, words)) = self.edits.index.as_mut() else {
            return;
        };
        let shown: Vec<String> = if *words {
            let mut w: Vec<String> = values
                .iter()
                .flat_map(|v| v.split(|c: char| !c.is_alphanumeric()))
                .filter(|w| !w.is_empty())
                .map(str::to_string)
                .collect();
            let lang = self.doc.as_ref().map(crate::file_language);
            w.sort_by_cached_key(|x| (lang.map(|l| calc::collate::primary(l, x)), x.clone()));
            w.dedup();
            w
        } else {
            values.clone()
        };
        let mut answer = None;
        let shut = wpf::sizable_dialog(ctx, "bc_insert_index", tx("Index"), [279.0, 281.0], |ui| {
            let o = wpf::origin(ui);
            // Anchored to the client area's right and bottom edges.
            let (dw, dh) = (
                ui.max_rect().width() - 279.0,
                ui.max_rect().height() - 281.0,
            );
            let list = at(o, [11.0, 41.0, 259.0 + dw, 179.0 + dh]);
            wpf::list_box(ui, list, egui::Color32::from_rgb(0x82, 0x87, 0x90));
            crate::chrome::region(ui, list, tx("Index list"));
            let inner = list.shrink(1.0);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            egui::ScrollArea::vertical()
                .id_salt("index_rows")
                .auto_shrink(false)
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    ui.add_space(2.0);
                    for (i, v) in shown.iter().enumerate() {
                        let size = egui::vec2(inner.width(), 20.0);
                        let (rr, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        if *pick == Some(i) {
                            ui.painter().rect_filled(
                                rr,
                                0.0,
                                egui::Color32::from_rgb(0xCC, 0xE8, 0xFF),
                            );
                        }
                        let w = wpf::width(ui, v).min(inner.width() - 12.0);
                        let tr = egui::Rect::from_min_size(
                            rr.min + egui::vec2(9.0, 2.0),
                            egui::vec2(w, 15.0),
                        );
                        let hits = [
                            wpf::row(ui, rr, ("index", i)),
                            wpf::text_in(ui, tr, v, v, ROW_INK),
                        ];
                        if hits.iter().any(|h| h.clicked()) {
                            *pick = Some(i);
                        }
                        if hits.iter().any(|h| h.double_clicked()) {
                            answer = Some(true);
                        }
                    }
                });
            let by = 225.0 + dh;
            let before = *words;
            wpf::check_in(
                ui,
                at(o, [11.0, by, 235.0, 15.0]),
                tx("Show individual words"),
                true,
                words,
                true,
            );
            if *words != before {
                *pick = None;
            }
            wpf::text(ui, o, 11.0, by + 18.0, tx("Re-sort values based on:"), INK);
            // The language menu button, cut by the right edge at this width.
            // ponytail: greyed, no menu (the index is sorted in the file's order).
            let lang = at(o, [256.0 + dw, by + 16.0, 22.0, 22.0]);
            wpf::tool_button(
                ui,
                lang,
                "▸",
                false,
                [
                    egui::Color32::from_rgb(0xDD, 0xDD, 0xDD),
                    egui::Color32::from_rgb(0x70, 0x70, 0x70),
                ],
                |p, r, ink| {
                    let c = r.center();
                    p.add(egui::Shape::convex_polygon(
                        vec![
                            c + egui::vec2(-2.0, -4.0),
                            c + egui::vec2(2.0, 0.0),
                            c + egui::vec2(-2.0, 4.0),
                        ],
                        ink,
                        egui::Stroke::NONE,
                    ));
                },
            );
            let b = |x: f32| at(o, [x + dw, 280.0 + dh, 75.0, 22.0]);
            if wpf::button(ui, b(115.0), tx("Paste"), pick.is_some(), true).clicked() {
                answer = Some(true);
            }
            if wpf::button(ui, b(195.0), tx("Cancel"), true, false).clicked() {
                answer = Some(false);
            }
            wpf::grip(ui);
        });
        if shut {
            answer = Some(false);
        }
        let f = *f;
        let v = pick.and_then(|i| shown.get(i).cloned());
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
    pub(crate) fn insert_last_visited(&mut self, ctx: &egui::Context) {
        let Some(f) = self.insert_writable(ctx) else {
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

    /// Browse mode: the keypad's Enter leaves the field and commits the
    /// record, as a click outside every field does. A field whose options
    /// name *Enter* goes on to the next one
    /// ([`crate::objects::tab_navigation`]), and an open list takes the key.
    pub(crate) fn commit_key(&mut self, ctx: &egui::Context) {
        use egui::{Event, Key};
        if !keypad_enter()
            || self.mode() != Mode::Browse
            || self.active.is_some()
            || crate::controls::drop_shown(ctx)
        {
            return;
        }
        let entered = |f: &Focus| f.record.is_some() && ctx.memory(|m| m.has_focus(f.id));
        let Some(field) = last_focus(ctx).filter(entered) else {
            return;
        };
        let goes_on = crate::edited_object(ctx).is_some_and(|(id, _)| {
            let l = self.doc.as_ref().and_then(|d| d.layouts.get(self.layout));
            let o = l.and_then(|l| l.objects.iter().find(|o| o.id == id));
            o.is_some_and(|o| o.field_flags & fmp12::layouts::field_flags::FO_NEXT_ENTER != 0)
        });
        if goes_on {
            return;
        }
        let enter = |e: &Event| {
            matches!(e, Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
                if modifiers.is_none())
        };
        let text = |e: &Event| matches!(e, Event::Text(_) | Event::Paste(_) | Event::Ime(_));
        let (pressed, typed) = ctx.input_mut(|i| {
            let at = i.events.iter().position(enter);
            (at.map(|n| i.events.remove(n)), i.events.iter().any(text))
        });
        let Some(pressed) = pressed else { return };
        if typed {
            // Text typed in this very frame goes into the field first.
            self.edits.held = Some((self.win.id, vec![pressed]));
            ctx.request_repaint();
            return;
        }
        ctx.memory_mut(|m| m.surrender_focus(field.id));
        self.commit();
    }

    /// Ctrl+Z / Ctrl+Y (Ctrl+Shift+Z) in or out of a field, taken before
    /// the field's text edit sees them, and Ctrl+C; the other shortcuts are
    /// the menus' ([`App::menu_keys`]).
    pub fn edit_keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers as M};
        crate::fmclip::flush_rtf(ctx);
        if self.mode() != Mode::Browse || self.active.is_some() {
            return;
        }
        // APP-11 v1.1 §2.6: what was typed after a style set at the
        // insertion point takes it.
        self.typing_style(ctx);
        let key = |m: M, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let field = last_focus(ctx).filter(|f| f.record.is_some()).map(|f| f.id);
        let focus = ctx.memory(|m| m.focused());
        // APP-11 §2.5: Copy or Cut in a field also puts the selection on
        // the clipboard as Rich Text Format.
        if let Some(f) = last_focus(ctx).filter(|f| f.record.is_some() && Some(f.id) == focus)
            && ctx.input(|i| {
                let cut = !self.prohibited(f);
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Copy) || cut && matches!(e, egui::Event::Cut))
            })
            && let Some(r) = self.selection_rtf(ctx, f)
        {
            crate::fmclip::add_rtf_later(ctx, r);
        }
        if focus.is_none() || focus == field {
            if key(M::COMMAND | M::SHIFT, Key::Z) || key(M::COMMAND, Key::Y) {
                self.undo_redo(ctx, true);
            } else if key(M::COMMAND, Key::Z) {
                self.undo_redo(ctx, false);
            }
        }
        // Ctrl+C with no field active: Edit › Copy copies the record.
        if focus.is_none()
            && self.copy_record_on()
            && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
        {
            self.copy_record();
        }
    }
}

/// Text of the value at `key` (field and repetition) of a record, in the
/// file's formats.
fn value_of(db: &engine::Database, t: u32, r: usize, key: u32) -> String {
    let (field, rep) = engine::split_rep_key(key);
    db.field_text(t, r, field, rep)
}
