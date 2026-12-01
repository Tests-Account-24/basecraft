//! SCR-12 v1.0 (Editing) and SCR-19 (Spelling): step codes, constructors
//! and options, and the clipboard the editing steps use. The runtime is in
//! [`crate::runtime`].
//!
//! Choices, each 🔸 (the spec gives no byte storage for the options):
//! - « select entire contents » is flag `1000` ([`SELECT_ALL`], as Go to
//!   Field and the insert steps), a field adds flag `0001` and the field
//!   reference on repetition 1 (as the insert steps);
//! - Paste « without style » is flag `0800`, « link if available » `0400`;
//! - Undo/Redo: bytes 22–23 = 0 undo, 1 redo;
//! - Set Selection: start in part `0000`, end in part `0001`;
//! - Perform Find/Replace: bytes 22–23 the operation (1–4), bytes 24–25
//!   the direction (0 forward, 1 backward, 2 all), flags `0001` match case,
//!   `0002` whole words, `0004` within the current field only, `0008`
//!   across the current record only, [`NO_DIALOG`] without dialog; the find
//!   and replace texts are parts `0000` and `0001`;
//! - Set Dictionary: the dictionary name in part `0000` key `01`.

use std::collections::BTreeMap;

use crate::scripts::{Calc, FieldRef, NO_DIALOG, ObjRef, Part, SELECT_ALL, Step};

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

/// Paste « without style » (🔸).
pub const PASTE_NO_STYLE: u16 = 0x0800;
/// Paste « link if available » (🔸).
pub const PASTE_LINK: u16 = 0x0400;
/// Set Dictionary's default (SCR-12 §2.6).
pub const DEFAULT_DICTIONARY: &str = "US English";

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

/// Undo/Redo [`redo`].
pub fn undo_redo(redo: bool) -> Step {
    step(UNDO_REDO, u16::from(redo), 0, 0)
}

/// Whether an Undo/Redo step redoes.
pub fn is_redo(s: &Step) -> bool {
    s.param == 1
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
    let mut more = 0;
    if no_style {
        more |= PASTE_NO_STYLE;
    }
    if link {
        more |= PASTE_LINK;
    }
    on_field(PASTE, field, select_all, more)
}

/// Select All (no option).
pub fn select_all() -> Step {
    step(SELECT_ALL_STEP, 0, 0, 0)
}

/// Whether a step has « select entire contents ».
pub fn selects_all(s: &Step) -> bool {
    s.flags & SELECT_ALL != 0
}

fn calc_parts(calcs: [Option<Calc>; 2]) -> BTreeMap<u16, Part> {
    (0u16..)
        .zip(calcs)
        .filter_map(|(i, c)| {
            c.map(|c| {
                (
                    i,
                    Part {
                        calc: Some(c),
                        ..Part::default()
                    },
                )
            })
        })
        .collect()
}

/// Set Selection [field; start; end].
pub fn set_selection(field: Option<FieldRef>, start: Option<Calc>, end: Option<Calc>) -> Step {
    Step {
        parts: calc_parts([start, end]),
        ..on_field(SET_SELECTION, field, false, 0)
    }
}

/// Perform Find/Replace's operation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FindReplaceOp {
    #[default]
    FindNext = 1,
    ReplaceAndFind = 2,
    Replace = 3,
    ReplaceAll = 4,
}

/// Perform Find/Replace's direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Forward = 0,
    Backward = 1,
    All = 2,
}

/// Perform Find/Replace's options (SCR-12 §2.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindReplace {
    pub dialog: bool,
    pub op: FindReplaceOp,
    pub direction: Direction,
    pub match_case: bool,
    pub whole_words: bool,
    /// « within »: `false` = all fields (default), `true` = current field.
    pub current_field: bool,
    /// « across »: `false` = all records (default), `true` = current
    /// record.
    pub current_record: bool,
    pub find: Option<Calc>,
    pub replace: Option<Calc>,
}

const MATCH_CASE: u16 = 0x0001;
const WHOLE_WORDS: u16 = 0x0002;
const CURRENT_FIELD: u16 = 0x0004;
const CURRENT_RECORD: u16 = 0x0008;

/// Perform Find/Replace [`o`].
pub fn perform_find_replace(o: &FindReplace) -> Step {
    let bits = [
        (!o.dialog, NO_DIALOG),
        (o.match_case, MATCH_CASE),
        (o.whole_words, WHOLE_WORDS),
        (o.current_field, CURRENT_FIELD),
        (o.current_record, CURRENT_RECORD),
    ];
    let flags = bits.iter().filter(|b| b.0).fold(0, |f, b| f | b.1);
    Step {
        parts: calc_parts([o.find.clone(), o.replace.clone()]),
        ..step(PERFORM_FIND_REPLACE, o.op as u16, o.direction as u16, flags)
    }
}

/// A Perform Find/Replace step's options.
pub fn find_replace_of(s: &Step) -> FindReplace {
    let calc = |p: u16| s.parts.get(&p).and_then(|p| p.calc.clone());
    let on = |b: u16| s.flags & b != 0;
    FindReplace {
        dialog: !on(NO_DIALOG),
        op: match s.param {
            2 => FindReplaceOp::ReplaceAndFind,
            3 => FindReplaceOp::Replace,
            4 => FindReplaceOp::ReplaceAll,
            _ => FindReplaceOp::FindNext,
        },
        direction: match s.param2 {
            1 => Direction::Backward,
            2 => Direction::All,
            _ => Direction::Forward,
        },
        match_case: on(MATCH_CASE),
        whole_words: on(WHOLE_WORDS),
        current_field: on(CURRENT_FIELD),
        current_record: on(CURRENT_RECORD),
        find: calc(0),
        replace: calc(1),
    }
}

/// Check Selection [select; field].
pub fn check_selection(field: Option<FieldRef>, select_all: bool) -> Step {
    on_field(CHECK_SELECTION, field, select_all, 0)
}

/// Check Record, Check Found Set, Correct Word, Spelling Options, Select
/// Dictionaries, Edit User Dictionary: no option.
pub fn spelling_step(code: u16) -> Step {
    step(code, 0, 0, 0)
}

/// Set Dictionary [`name`].
pub fn set_dictionary(name: &str) -> Step {
    Step {
        parts: BTreeMap::from([(
            0,
            Part {
                name: Some(name.into()),
                ..Part::default()
            },
        )]),
        ..step(SET_DICTIONARY, 0, 0, 0)
    }
}

/// A Set Dictionary step's dictionary ([`DEFAULT_DICTIONARY`] when none).
pub fn dictionary(s: &Step) -> &str {
    s.parts
        .get(&0)
        .and_then(|p| p.name.as_deref())
        .unwrap_or(DEFAULT_DICTIONARY)
}
