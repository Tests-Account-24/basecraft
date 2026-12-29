//! APP-04 v1.2 (Undo and Redo): the undo history of *Edition › Annuler*
//! and *Edition › Rétablir*, without a UI, and the clipboard XML of step
//! 45 *Annuler/Rétablir* (its binary storage is in [`crate::editing`]).
//!
//! A [`History`] holds steps `(action, key, before, after)`: undo gives
//! back `before`, redo `after`; the caller applies the state. Two are kept
//! (§4):
//! - **the field-editing history** (browse mode), in
//!   [`crate::runtime::Runtime`]: keyed by window, record, field and
//!   repetition; a typing run is one `Frappe` step, Cut, Paste and Clear
//!   one step each (Copy and insertion-point moves are not recorded); it
//!   is emptied when the field is left (Tab, a click elsewhere, a commit,
//!   a mode change) — [`crate::runtime::Runtime::undo_labels`];
//! - **the layout history** (layout mode), a [`LayoutHistory`] the
//!   layout-mode UI owns: keyed by object id, `before` / `after` the
//!   object's state (`None` = absent), so [`LayoutHistory::created`],
//!   [`LayoutHistory::moved`], [`LayoutHistory::deleted`] record
//!   `Nouveau`, `Déplacer`, `Supprimer`; consecutive moves of one object
//!   are one step. Nothing in browse mode touches it, so it survives a
//!   round trip to browse mode (§2.3). The *Organiser* commands and every
//!   property change are one step each (§2.3.1), recorded with
//!   [`LayoutHistory::changed`]: `Redimensionner`, `Aligner`, `Associer`,
//!   `Réorganiser`, `Verrouiller`, and `Formatage` for the *Format* menu
//!   (text colour included), the inspector, *Format de modèle* and
//!   rotation. A handle resize and a part-height drag (the body's objects
//!   move with it) are `Redimensionner` too (v1.2).
//!
//! Choices (🔸):
//! - the depth is bounded by [`MAX_DEPTH`] steps per history (the spec
//!   saw at least 6); the oldest step is dropped beyond it;
//! - after an Undo or a Redo, the next typing (or move) starts a new step;
//! - *Inverser* (toggle) redoes when the last operation on the history was
//!   an undo, else undoes;
//! - §2.3.1 not observed: the inspector's colour swatch is `Formatage`
//!   ([`Action::Format`]), as the inspector font size is;
//! - only `Typing` and `Move` merge; every §2.3.1 action is its own step;
//! - Set Field is not recorded and does not empty the field history
//!   (§2.4: Undo after Set Field gave back the text before Insert Text).

/// 🔸 The most steps one history keeps (APP-04 §5: at least 6 observed).
pub const MAX_DEPTH: usize = 100;

/// The action a step records; [`Action::name`] is its menu name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Typing (and Insert Text): `Frappe`.
    Typing,
    Cut,
    Paste,
    Clear,
    /// Layout: an object drawn.
    New,
    /// Layout: an object moved with the arrow keys.
    Move,
    /// Layout: an object deleted.
    Delete,
    /// Layout: *Redimensionner sur*, a handle resize, a part-height drag.
    Resize,
    /// Layout: *Aligner*.
    Align,
    /// Layout: *Associer* (group).
    Group,
    /// Layout: *Premier plan* / *Arrière-plan* (`Réorganiser`).
    Arrange,
    /// Layout: *Verrouiller*.
    Lock,
    /// Layout: any property change — *Format* menu, inspector, *Format de
    /// modèle*, rotation, text colour (and, 🔸, the inspector colour
    /// swatch): `Formatage`.
    Format,
}

impl Action {
    /// The menu's action name (§2.1).
    pub fn name(self) -> &'static str {
        match self {
            Action::Typing => "Frappe",
            Action::Cut => "Couper",
            Action::Paste => "Coller",
            Action::Clear => "Effacer",
            Action::New => "Nouveau",
            Action::Move => "Déplacer",
            Action::Delete => "Supprimer",
            Action::Resize => "Redimensionner",
            Action::Align => "Aligner",
            Action::Group => "Associer",
            Action::Arrange => "Réorganiser",
            Action::Lock => "Verrouiller",
            Action::Format => "Formatage",
        }
    }

    /// The English action name, for the app's localisation.
    pub fn english_name(self) -> &'static str {
        match self {
            Action::Typing => "Typing",
            Action::Cut => "Cut",
            Action::Paste => "Paste",
            Action::Clear => "Clear",
            Action::New => "New",
            Action::Move => "Move",
            Action::Delete => "Delete",
            Action::Resize => "Resize",
            Action::Align => "Align",
            Action::Group => "Group",
            Action::Arrange => "Arrange",
            Action::Lock => "Lock",
            Action::Format => "Format",
        }
    }

    /// Consecutive steps of this action on one key merge.
    fn merges(self) -> bool {
        matches!(self, Action::Typing | Action::Move)
    }
}

/// The two menu items, `(label, enabled)`: « Annuler *action* » /
/// « Rétablir *action* », or « Impossible d'annuler » / « Impossible de
/// rétablir », greyed.
pub fn labels(undo: Option<Action>, redo: Option<Action>) -> [(String, bool); 2] {
    let item = |a: Option<Action>, verb: &str, none: &str| match a {
        Some(a) => (format!("{verb} {}", a.name()), true),
        None => (none.to_string(), false),
    };
    [
        item(undo, "Annuler", "Impossible d'annuler"),
        item(redo, "Rétablir", "Impossible de rétablir"),
    ]
}

/// One recorded step.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<K, S> {
    pub action: Action,
    pub key: K,
    pub before: S,
    pub after: S,
}

/// The last operation on a history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Last {
    Push,
    Undo,
    Redo,
}

/// An undo history: steps to undo (last on top) and undone steps to redo.
#[derive(Debug, Clone, PartialEq)]
pub struct History<K, S> {
    undo: Vec<Entry<K, S>>,
    redo: Vec<Entry<K, S>>,
    last: Last,
}

impl<K, S> Default for History<K, S> {
    fn default() -> Self {
        Self {
            undo: vec![],
            redo: vec![],
            last: Last::Push,
        }
    }
}

impl<K: PartialEq, S> History<K, S> {
    /// Records a step; a new step empties the redo side. A typing or move
    /// step right after one of the same action and key extends it.
    pub fn push(&mut self, action: Action, key: K, before: S, after: S) {
        self.redo.clear();
        let merge = self.last == Last::Push && action.merges();
        self.last = Last::Push;
        if let Some(top) = self.undo.last_mut()
            && merge
            && top.action == action
            && top.key == key
        {
            top.after = after;
            return;
        }
        self.undo.push(Entry {
            action,
            key,
            before,
            after,
        });
        if self.undo.len() > MAX_DEPTH {
            self.undo.remove(0);
        }
    }

    /// Pops the last step to undo: the caller restores its `before`.
    pub fn undo(&mut self) -> Option<&Entry<K, S>> {
        let e = self.undo.pop()?;
        self.last = Last::Undo;
        self.redo.push(e);
        self.redo.last()
    }

    /// Pops the last undone step: the caller restores its `after`.
    pub fn redo(&mut self) -> Option<&Entry<K, S>> {
        let e = self.redo.pop()?;
        self.last = Last::Redo;
        self.undo.push(e);
        self.undo.last()
    }

    /// *Inverser* (🔸): redo when the last operation was an undo, else
    /// undo.
    pub fn toggle_redoes(&self) -> bool {
        self.last == Last::Undo && !self.redo.is_empty()
    }

    /// Empties both sides.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Every state kept, to undo and to redo.
    pub fn states_mut(&mut self) -> impl Iterator<Item = &mut S> {
        let all = self.undo.iter_mut().chain(&mut self.redo);
        all.flat_map(|e| [&mut e.before, &mut e.after])
    }

    /// The key of the most recent step (undo side first).
    pub fn top_key(&self) -> Option<&K> {
        self.undo.last().or(self.redo.last()).map(|e| &e.key)
    }

    /// The number of steps to undo.
    pub fn depth(&self) -> usize {
        self.undo.len()
    }

    /// The two menu items ([`labels`]).
    pub fn labels(&self) -> [(String, bool); 2] {
        let (u, r) = self.next_actions();
        labels(u, r)
    }

    /// The steps the next undo and the next redo would take back.
    pub fn next_entries(&self) -> [Option<&Entry<K, S>>; 2] {
        [self.undo.last(), self.redo.last()]
    }

    /// The actions the next undo and the next redo would take back.
    pub fn next_actions(&self) -> (Option<Action>, Option<Action>) {
        (
            self.undo.last().map(|e| e.action),
            self.redo.last().map(|e| e.action),
        )
    }
}

/// The layout-mode history: object id (or what `K` names several objects
/// by) → its state (`None` = absent).
pub type LayoutHistory<S, K = u32> = History<K, Option<S>>;

impl<K: PartialEq, S> History<K, Option<S>> {
    /// `Nouveau`: object `id` drawn as `state`.
    pub fn created(&mut self, id: K, state: S) {
        self.push(Action::New, id, None, Some(state));
    }
    /// `Déplacer`: object `id` moved from `from` to `to`.
    pub fn moved(&mut self, id: K, from: S, to: S) {
        self.push(Action::Move, id, Some(from), Some(to));
    }
    /// `Supprimer`: object `id`, which was `state`, deleted.
    pub fn deleted(&mut self, id: K, state: S) {
        self.push(Action::Delete, id, Some(state), None);
    }
    /// A §2.3.1 step (`Redimensionner` … `Formatage`) on `id`: never
    /// merged with the step before it.
    pub fn changed(&mut self, action: Action, id: K, before: S, after: S) {
        self.push(action, id, Some(before), Some(after));
    }
}

/// Step 45's clipboard XML (§2.4), `value` = `Undo`, `Redo` or `Toggle`.
pub fn step_xml(action: crate::editing::UndoAction, enabled: bool) -> String {
    use crate::editing::UndoAction;
    let value = match action {
        UndoAction::Undo => "Undo",
        UndoAction::Redo => "Redo",
        UndoAction::Toggle => "Toggle",
    };
    let on = if enabled { "True" } else { "False" };
    format!(
        "<Step enable=\"{on}\" id=\"45\" name=\"Annuler/Rétablir\"><UndoRedo value=\"{value}\"></UndoRedo></Step>"
    )
}

/// Step 45 read back from its clipboard XML: (action, enabled); `None`
/// when `xml` is not an *Annuler/Rétablir* step.
pub fn step_from_xml(xml: &str) -> Option<(crate::editing::UndoAction, bool)> {
    use crate::editing::UndoAction;
    if !xml.contains("id=\"45\"") {
        return None;
    }
    let value = xml.split("<UndoRedo value=\"").nth(1)?.split('"').next()?;
    let action = match value {
        "Undo" => UndoAction::Undo,
        "Redo" => UndoAction::Redo,
        "Toggle" => UndoAction::Toggle,
        _ => return None,
    };
    Some((action, !xml.contains("enable=\"False\"")))
}
