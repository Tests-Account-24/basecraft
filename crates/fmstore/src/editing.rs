//! SCR-12 v1.1 (Editing) and SCR-19 (Spelling): step codes, constructors
//! and options (§2.7 storage), and the clipboard the editing steps use.
//! The runtime is in [`crate::runtime`].
//!
//! Storage (§2.7):
//! - Undo/Redo: bytes 22–23 `0001` undo, `0002` redo, `0003` toggle;
//! - Cut, Copy, Clear, Check Selection: flag `1000` = select entire
//!   contents (Check Selection: parameter `00010000`); Paste: `1000`,
//!   `0200` = without style, bytes 24–25 `0004` = link if available;
//! - Set Selection: flags `4000` (calculations) + `0001` (a field), the
//!   start in part `0000`, the end in part `0001`;
//! - Set Dictionary: bytes 22–23 the dictionary number (`000B` US
//!   English, `000D` UK English);
//! - Perform Find/Replace: flag `0080` = without dialog, parts
//!   `0000`–`0005` key `03` (operation, direction, across records, within
//!   fields: 4 bytes; match case, whole words: 1 byte);
//! - flag `0002` is ignored when reading and kept in [`Step::flags`];
//!   the constructors write it on Undo/Redo and Set Dictionary only, as
//!   FileMaker did in every test.
//!
//! Choices (🔸):
//! - a field (Cut, Copy, Paste, Clear, Check Selection) adds flag `0001`
//!   and the field reference on repetition 1, as Set Selection and the
//!   insert steps;
//! - a dictionary name other than US English and UK English is stored as
//!   UK English (`000D`); a number other than `000D` reads as US English;
//! - Perform Find/Replace's find and replace texts are not stored (their
//!   storage is unknown).

use std::collections::BTreeMap;

use crate::scripts::{Calc, FieldRef, HAS_CALC, NO_DIALOG, ObjRef, Part, SELECT_ALL, Step};

/// Editing steps (SCR-12 §2.1).
pub const UNDO_REDO: u16 = 45;
pub const CUT: u16 = 46;
pub const COPY: u16 = 47;
pub const PASTE: u16 = 48;
pub const CLEAR: u16 = 49;
pub const SELECT_ALL_STEP: u16 = 50;
pub const SET_SELECTION: u16 = 130;
pub const PERFORM_FIND_REPLACE: u16 = 128;
/// Spelling steps (SCR-19, SCR-12 §2.1).
pub const CHECK_SELECTION: u16 = 18;
pub const CHECK_RECORD: u16 = 19;
pub const CHECK_FOUND_SET: u16 = 20;
pub const CORRECT_WORD: u16 = 106;
pub const SPELLING_OPTIONS: u16 = 107;
pub const SELECT_DICTIONARIES: u16 = 108;
pub const EDIT_USER_DICTIONARY: u16 = 109;
pub const SET_DICTIONARY: u16 = 209;

/// The steps the runtime only records as an event (SCR-12 §1 🔸), with
/// their English names.
pub const EVENT_STEPS: [(u16, &str); 9] = [
    (PERFORM_FIND_REPLACE, "Perform Find/Replace"),
    (CHECK_SELECTION, "Check Selection"),
    (CHECK_RECORD, "Check Record"),
    (CHECK_FOUND_SET, "Check Found Set"),
    (CORRECT_WORD, "Correct Word"),
    (SPELLING_OPTIONS, "Spelling Options"),
    (SELECT_DICTIONARIES, "Select Dictionaries"),
    (EDIT_USER_DICTIONARY, "Edit User Dictionary"),
    (SET_DICTIONARY, "Set Dictionary"),
];

/// Paste « without style » (flag).
pub const PASTE_NO_STYLE: u16 = 0x0200;
/// Paste « link if available » (bytes 24–25).
pub const PASTE_LINK: u16 = 0x0004;
/// Flag `0002` (🔸), written on Undo/Redo and Set Dictionary.
pub const FLAG_0002: u16 = 0x0002;
/// Set Dictionary's default (SCR-12 §2.6).
pub const DEFAULT_DICTIONARY: &str = "US English";
/// The dictionary numbers seen (§2.7).
pub const DICTIONARIES: [(u16, &str); 2] = [(0x0B, "US English"), (0x0D, "UK English")];

/// Error 3: the command is unavailable (no active field, SCR-12 §2.5).
pub const COMMAND_UNAVAILABLE: u16 = 3;

/// The text clipboard of Cut, Copy and Paste (SCR-12 §2.3: the system
/// clipboard, as plain text).
pub trait Clipboard {
    fn text(&self) -> Option<String>;
    fn set_text(&mut self, text: &str);
}

/// A clipboard in memory (the runtime's default; tests read it back).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemClipboard(pub Option<String>);

impl Clipboard for MemClipboard {
    fn text(&self) -> Option<String> {
        self.0.clone()
    }
    fn set_text(&mut self, text: &str) {
        self.0 = Some(text.into());
    }
}

fn step(code: u16, param: u16, param2: u16, flags: u16) -> Step {
    Step {
        code,
        enabled: true,
        param,
        param2,
        flags,
        ..Step::default()
    }
}

/// A step with « select entire contents » and an optional field.
fn on_field(code: u16, field: Option<FieldRef>, select_all: bool, more: u16) -> Step {
    let mut flags = more;
    if select_all {
        flags |= SELECT_ALL;
    }
    if field.is_some() {
        flags |= 1;
    }
    Step {
        reference: field.map(ObjRef::Field),
        repetition: u16::from(field.is_some()),
        ..step(code, 0, 0, flags)
    }
}

/// Undo/Redo's action (bytes 22–23).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UndoAction {
    #[default]
    Undo = 1,
    Redo = 2,
    /// *Inverser*.
    Toggle = 3,
}

/// Undo/Redo [`action`].
pub fn undo_redo(action: UndoAction) -> Step {
    step(UNDO_REDO, action as u16, 0, FLAG_0002)
}

/// An Undo/Redo step's action (an unknown value is Undo).
pub fn undo_action(s: &Step) -> UndoAction {
    UndoAction::of(s.param)
}

impl UndoAction {
    /// Undo/Redo's parameter (bytes 22–23): 2 redo, 3 toggle, else undo.
    pub fn of(param: u16) -> UndoAction {
        match param {
            2 => UndoAction::Redo,
            3 => UndoAction::Toggle,
            _ => UndoAction::Undo,
        }
    }
}

/// Cut [select; field].
pub fn cut(field: Option<FieldRef>, select_all: bool) -> Step {
    on_field(CUT, field, select_all, 0)
}

/// Copy [select; field].
pub fn copy(field: Option<FieldRef>, select_all: bool) -> Step {
    on_field(COPY, field, select_all, 0)
}

/// Clear [select; field].
pub fn clear(field: Option<FieldRef>, select_all: bool) -> Step {
    on_field(CLEAR, field, select_all, 0)
}

/// Paste [select; no style; link; field] (defaults: on, on, off).
pub fn paste(field: Option<FieldRef>, select_all: bool, no_style: bool, link: bool) -> Step {
    let more = if no_style { PASTE_NO_STYLE } else { 0 };
    Step {
        param2: if link { PASTE_LINK } else { 0 },
        ..on_field(PASTE, field, select_all, more)
    }
}

/// Paste's « without style ».
pub fn pastes_without_style(s: &Step) -> bool {
    s.flags & PASTE_NO_STYLE != 0
}

/// Paste's « link if available ».
pub fn pastes_link(s: &Step) -> bool {
    s.param2 & PASTE_LINK != 0
}

/// Select All (no option).
pub fn select_all() -> Step {
    step(SELECT_ALL_STEP, 0, 0, 0)
}

/// Whether a step has « select entire contents ».
pub fn selects_all(s: &Step) -> bool {
    s.flags & SELECT_ALL != 0
}

fn calc_part(c: Calc) -> Part {
    Part {
        calc: Some(c),
        ..Part::default()
    }
}

/// Set Selection [field; start; end].
pub fn set_selection(field: Option<FieldRef>, start: Option<Calc>, end: Option<Calc>) -> Step {
    let parts: BTreeMap<u16, Part> = [start, end]
        .into_iter()
        .zip(0u16..)
        .filter_map(|(c, i)| Some((i, calc_part(c?))))
        .collect();
    let more = if parts.is_empty() { 0 } else { HAS_CALC };
    Step {
        parts,
        ..on_field(SET_SELECTION, field, false, more)
    }
}

/// Perform Find/Replace's operation (part `0000`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FindReplaceOp {
    #[default]
    FindNext = 0,
    ReplaceAndFind = 1,
    Replace = 2,
    ReplaceAll = 3,
}

/// Perform Find/Replace's direction (part `0001`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Forward = 0,
    Backward = 1,
    All = 2,
}

/// Perform Find/Replace's options (SCR-12 §2.1, §2.7); the texts are not
/// stored (🔸).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindReplace {
    pub dialog: bool,
    pub op: FindReplaceOp,
    pub direction: Direction,
    pub match_case: bool,
    pub whole_words: bool,
    /// « within » (part `0003`): `false` = all fields (default), `true` =
    /// current field.
    pub current_field: bool,
    /// « across » (part `0002`): `false` = all records (default), `true` =
    /// current record.
    pub current_record: bool,
}

/// Perform Find/Replace [`o`].
pub fn perform_find_replace(o: &FindReplace) -> Step {
    let four = |v: u32| v.to_be_bytes().to_vec();
    let values = [
        four(o.op as u32),
        four(o.direction as u32),
        four(u32::from(o.current_record)),
        four(u32::from(o.current_field)),
        vec![u8::from(o.match_case)],
        vec![u8::from(o.whole_words)],
    ];
    let parts = (0u16..)
        .zip(values)
        .map(|(i, v)| {
            let p = Part {
                k03: Some(v),
                ..Part::default()
            };
            (i, p)
        })
        .collect();
    let flags = if o.dialog { 0 } else { NO_DIALOG };
    Step {
        parts,
        ..step(PERFORM_FIND_REPLACE, 0, 0, flags)
    }
}

/// A Perform Find/Replace step's options (a missing part is 0).
pub fn find_replace_of(s: &Step) -> FindReplace {
    let v = |p: u16| {
        s.parts
            .get(&p)
            .and_then(|p| p.k03.as_deref())
            .map_or(0, |b| b.iter().fold(0u32, |a, &x| a << 8 | u32::from(x)))
    };
    FindReplace {
        dialog: s.flags & NO_DIALOG == 0,
        op: match v(0) {
            1 => FindReplaceOp::ReplaceAndFind,
            2 => FindReplaceOp::Replace,
            3 => FindReplaceOp::ReplaceAll,
            _ => FindReplaceOp::FindNext,
        },
        direction: match v(1) {
            1 => Direction::Backward,
            2 => Direction::All,
            _ => Direction::Forward,
        },
        current_record: v(2) == 1,
        current_field: v(3) == 1,
        match_case: v(4) != 0,
        whole_words: v(5) != 0,
    }
}

/// Check Selection [select; field].
pub fn check_selection(field: Option<FieldRef>, select_all: bool) -> Step {
    Step {
        param: 1,
        ..on_field(CHECK_SELECTION, field, select_all, 0)
    }
}

/// Check Record, Check Found Set, Correct Word, Spelling Options, Select
/// Dictionaries, Edit User Dictionary: no option.
pub fn spelling_step(code: u16) -> Step {
    step(code, 0, 0, 0)
}

/// Set Dictionary [`name`] (module notes: an unknown name is UK English).
pub fn set_dictionary(name: &str) -> Step {
    let n = DICTIONARIES
        .iter()
        .find(|d| d.1.eq_ignore_ascii_case(name))
        .map_or(0x0D, |d| d.0);
    step(SET_DICTIONARY, n, 0, FLAG_0002)
}

/// A Set Dictionary step's dictionary ([`DEFAULT_DICTIONARY`] for a number
/// not seen).
pub fn dictionary(s: &Step) -> &'static str {
    DICTIONARIES
        .iter()
        .find(|d| d.0 == s.param)
        .map_or(DEFAULT_DICTIONARY, |d| d.1)
}
