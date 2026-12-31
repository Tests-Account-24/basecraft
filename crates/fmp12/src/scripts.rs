//! Scripts (`[17]`): catalog entries, step lists and step parameters.
//!
//! * `[17].[5].[S]` key 16 = name, key 240 = options, key 4 (or, when longer
//!   than 1000 bytes, keys 1…n of `[S].[4]`) = step records of 28 bytes;
//! * `[17].[5].[S].[5].[n]` = parameters of step *n* (its record's own index):
//!   sub-node `[128 + p]` holds parameter *p* (XML `position`), as text in
//!   key 1 or as a calculation in `.[5]` (keys 4, 5, 6, see [`crate::calc`]).
//!
//! See `docs/FORMAT.md` §8 for the layout of each step kind.

use std::collections::{BTreeMap, BTreeSet};

use crate::graph::{SortKey, to_ref};
use crate::{Chunk, Error, File, int_path, path_int, pb::Msg, text};

/// Size of one step record in key 4 of a script node. The last record of
/// the list has its trailing zero bytes trimmed.
pub(crate) const STEP_LEN: usize = 28;

/// The step catalogue, `id<TAB>name` per line (see the file's header).
const CATALOGUE: &str = include_str!("../../../docs/reference/script_steps.txt");

/// FileMaker's English name of a script step id (XML `Step name`).
pub fn step_name(id: u16) -> Option<&'static str> {
    CATALOGUE
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .find(|(i, _)| i.parse() == Ok(id))
        .map(|(_, n)| n)
}

/// Step ids used by the typed decoding and the script engine.
pub mod id {
    pub const PERFORM_SCRIPT: u16 = 1;
    pub const GO_TO_LAYOUT: u16 = 6;
    pub const NEW_RECORD: u16 = 7;
    pub const DUPLICATE_RECORD: u16 = 8;
    pub const DELETE_RECORD: u16 = 9;
    pub const DELETE_ALL_RECORDS: u16 = 10;
    pub const GO_TO_RECORD: u16 = 16;
    pub const GO_TO_FIELD: u16 = 17;
    pub const UNSORT: u16 = 21;
    pub const ENTER_FIND_MODE: u16 = 22;
    pub const SHOW_ALL: u16 = 23;
    pub const OMIT_RECORD: u16 = 25;
    pub const OMIT_MULTIPLE: u16 = 26;
    pub const SHOW_OMITTED: u16 = 27;
    pub const PERFORM_FIND: u16 = 28;
    pub const SORT: u16 = 39;
    pub const ENTER_PREVIEW_MODE: u16 = 41;
    pub const REVERT_RECORD: u16 = 51;
    pub const ENTER_BROWSE_MODE: u16 = 55;
    pub const INSERT_TEXT: u16 = 61;
    pub const INSERT_CURRENT_DATE: u16 = 13;
    pub const INSERT_CURRENT_TIME: u16 = 14;
    pub const RELOOKUP: u16 = 40;
    pub const PASTE: u16 = 48;
    pub const INSERT_CURRENT_USER_NAME: u16 = 60;
    pub const INSERT_CALCULATED_RESULT: u16 = 77;
    pub const REPLACE_FIELD_CONTENTS: u16 = 91;
    pub const PERFORM_FIND_REPLACE: u16 = 128;
    pub const SET_FIELD_BY_NAME: u16 = 147;
    pub const PAUSE_RESUME: u16 = 62;
    pub const IF: u16 = 68;
    pub const ELSE: u16 = 69;
    pub const END_IF: u16 = 70;
    pub const LOOP: u16 = 71;
    pub const EXIT_LOOP_IF: u16 = 72;
    pub const END_LOOP: u16 = 73;
    pub const COMMIT: u16 = 75;
    pub const SET_FIELD: u16 = 76;
    pub const FREEZE_WINDOW: u16 = 79;
    pub const REFRESH_WINDOW: u16 = 80;
    pub const ALLOW_USER_ABORT: u16 = 85;
    pub const SET_ERROR_CAPTURE: u16 = 86;
    pub const SHOW_CUSTOM_DIALOG: u16 = 87;
    pub const COMMENT: u16 = 89;
    pub const HALT_SCRIPT: u16 = 90;
    pub const BEEP: u16 = 93;
    pub const GO_TO_PORTAL_ROW: u16 = 99;
    pub const COPY_RECORD: u16 = 101;
    pub const EXIT_SCRIPT: u16 = 103;
    pub const CLOSE_WINDOW: u16 = 121;
    pub const NEW_WINDOW: u16 = 122;
    pub const ELSE_IF: u16 = 125;
    pub const SET_VARIABLE: u16 = 141;
    pub const GO_TO_OBJECT: u16 = 145;
    pub const OPEN_TRANSACTION: u16 = 205;
    pub const COMMIT_TRANSACTION: u16 = 206;
    pub const SET_REVERT_ON_ERROR: u16 = 223;
    pub const INSTALL_MENU_SET: u16 = 142;
}

/// Step option bits (XML `<Options>`, record bytes 24–27).
pub mod opt {
    /// The step holds at least one calculation.
    pub const CALC: u32 = 0x4000;
    /// "With dialog: Off" (Delete/Revert/Commit/Sort/Go to Record…).
    pub const NO_DIALOG: u32 = 0x80;
    /// Set Error Capture / Allow User Abort / Set Revert Transaction on
    /// Error: On, with [`SWITCH`].
    pub const ON: u32 = 0x2_0000;
    /// The bit those steps have both On and Off (REC-07 v1.2 §2.6).
    pub const SWITCH: u32 = 0x1_0000;
    /// Go to Field / Insert Text: select (perform).
    pub const SELECT: u32 = 0x1000;
    /// Go to Record: exit after last.
    pub const EXIT_AFTER_LAST: u32 = 0x2000;
    /// Commit: skip data entry validation; force commit.
    pub const SKIP_VALIDATION: u32 = 0x100;
    pub const FORCE_COMMIT: u32 = 0x200;
    /// Refresh Window: flush cached join results; flush cached external data.
    pub const FLUSH_JOINS: u32 = 0x100;
    pub const FLUSH_EXTERNAL: u32 = 0x200;
    /// Enter Find/Browse Mode: pause; Perform Find/Sort/Enter Find Mode: restore.
    pub const PAUSE: u32 = 0x100_0000;
    pub const RESTORE: u32 = 0x200_0000;
    /// The step's data source is in node key `20` (SCR-D8 R18).
    pub const OTHER_FILE: u32 = 0x10;
    /// Script Debugger: a breakpoint on a script's step, record byte 25
    /// bit `10` (SCR-02 v1.3.1 §2.6.1; 🔸 seen on Go to Record only). No
    /// known step has an option there. In [`Step::breakpoint`](super::Step),
    /// never in its options.
    pub const BREAKPOINT: u32 = 0x10_0000;
}

/// The parameter sub-tree of one step: `[S].[5].[n]` (or `[obj].[17]` for a
/// button). Paths are relative to that node.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawParams {
    /// (relative path, key) → value. A long value (keys 1…n under
    /// `path + [key]`) is joined back into one.
    pub kv: BTreeMap<(Vec<u32>, u32), Vec<u8>>,
    /// Byte-string keys: (relative path, key, value), e.g. find criteria.
    pub long: Vec<(Vec<u32>, Vec<u8>, Vec<u8>)>,
    /// Nodes (relative paths) that carry a node marker; every node does.
    pub markers: BTreeSet<Vec<u32>>,
    /// How the file spells path elements above 127 (`80 00` or `00 00`
    /// both read 128), so that a rewrite keeps the bytes.
    pub spelling: BTreeMap<u32, Vec<u8>>,
}

impl RawParams {
    fn add(&mut self, rel: &[u32], c: &Chunk) {
        match c {
            Chunk::Kv { key, data } => {
                self.kv.insert((rel.to_vec(), *key), data.to_vec());
            }
            // `00 k` is key k with an empty value.
            Chunk::Data([k]) => {
                self.kv.insert((rel.to_vec(), *k as u32), Vec::new());
            }
            Chunk::KvLong { key, data } => {
                self.long.push((rel.to_vec(), key.to_vec(), data.to_vec()))
            }
            Chunk::Marker => {
                self.markers.insert(rel.to_vec());
            }
            _ => {}
        }
    }

    /// Value of `key` at `path`, joining a long value stored as keys 1…n
    /// of `path + [key]`.
    pub fn get(&self, path: &[u32], key: u32) -> Option<Vec<u8>> {
        if let Some(v) = self.kv.get(&(path.to_vec(), key)) {
            return Some(v.clone());
        }
        let mut sub = path.to_vec();
        sub.push(key);
        let parts: Vec<&Vec<u8>> = (1..)
            .map_while(|k| self.kv.get(&(sub.clone(), k)))
            .collect();
        (!parts.is_empty()).then(|| parts.into_iter().flatten().copied().collect())
    }

    /// Text in key 1 of parameter `p` (node `[128 + p]`).
    pub fn text(&self, p: u32) -> Option<String> {
        self.get(&[128 + p], 1).map(|b| text(&b))
    }

    /// Calculation of parameter `p` (node `[128 + p].[5]`).
    pub fn calc(&self, p: u32) -> Option<Calc> {
        self.get(&[128 + p, 5], 5).map(Calc)
    }

    /// Byte in key 3 of parameter `p` (button commit flags…).
    pub fn byte(&self, p: u32) -> Option<u8> {
        self.get(&[128 + p], 3)?.last().copied()
    }

    /// The whole number in key 3 of parameter `p`, its last four bytes.
    pub fn number(&self, p: u32) -> Option<u32> {
        let v = self.get(&[128 + p], 3)?;
        let tail = &v[v.len().saturating_sub(4)..];
        Some(tail.iter().fold(0, |a, &b| a << 8 | u32::from(b)))
    }
}

/// A calculation stored in a step: its token stream (key 5). The context
/// (key 4) of script calculations is `01 00`, the current layout's
/// occurrence, so every field reference shows as `TO::Field`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calc(pub Vec<u8>);

impl Calc {
    pub fn text(&self, names: &dyn crate::calc::Names) -> Result<String, crate::calc::CalcError> {
        crate::calc::decompile(&self.0, 0, names)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FieldRef {
    pub to: u32,
    pub field: u32,
    pub repetition: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutDest {
    /// « modèle actuel », a new step's (SCR-11 §2.1).
    Current,
    Original,
    Layout(u32),
    NameByCalc(Calc),
    NumberByCalc(Calc),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordDest {
    First,
    Last,
    Previous,
    Next,
    ByCalc(Calc),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Target {
    Field(FieldRef),
    Variable(String),
    #[default]
    None,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindRequest {
    pub omit: bool,
    /// (field, criterion text)
    pub criteria: Vec<(FieldRef, String)>,
}

/// fmstore's stored criterion field (SCR-15 §2.3), in fmstore's
/// identifiers: the same field, repetition 1.
impl From<fmstore::scripts::FieldRef> for FieldRef {
    fn from(f: fmstore::scripts::FieldRef) -> Self {
        FieldRef {
            to: crate::store_id(f.occurrence),
            field: crate::store_id(f.field),
            repetition: 1,
        }
    }
}

impl From<FieldRef> for fmstore::scripts::FieldRef {
    fn from(f: FieldRef) -> Self {
        fmstore::scripts::FieldRef {
            occurrence: crate::valuelists::occ(f.to),
            field: f.field,
        }
    }
}

/// fmstore's stored request: the same criteria in the same order.
impl From<&fmstore::scripts::StoredRequest> for FindRequest {
    fn from(q: &fmstore::scripts::StoredRequest) -> Self {
        FindRequest {
            omit: q.omit,
            criteria: q
                .criteria
                .iter()
                .map(|(f, t)| ((*f).into(), t.clone()))
                .collect(),
        }
    }
}

impl From<&FindRequest> for fmstore::scripts::StoredRequest {
    fn from(q: &FindRequest) -> Self {
        fmstore::scripts::StoredRequest {
            omit: q.omit,
            criteria: q
                .criteria
                .iter()
                .map(|(f, t)| ((*f).into(), t.clone()))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Ascending,
    Descending,
    /// By the order of a value list.
    Custom(u32),
    /// The exact reverse of [`SortOrder::Custom`]: a value-list key stored
    /// with direction `01` (FND-04 v1.2 §2.9.1).
    CustomReversed(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogButton {
    pub label: Option<Calc>,
    pub commit: bool,
}

/// One input field of Show Custom Dialog (SCR-21 v1.1 §2.3.1); unused
/// with [`Target::None`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DialogInput {
    pub target: Target,
    pub label: Option<Calc>,
    /// « Utiliser le caractère de mot de passe »: key 3 of parameter
    /// `n` (0–2).
    pub password: bool,
}

/// Typed parameters of the steps the engine runs. Anything else is
/// [`StepParams::Other`]; the raw tree stays in [`Step::raw_params`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum StepParams {
    #[default]
    None,
    Comment(String),
    /// Set Error Capture, Allow User Abort, Set Revert Transaction on
    /// Error: On/Off.
    Switch(bool),
    /// If, Else If, Exit Loop If.
    Condition(Option<Calc>),
    PerformScript {
        script: Option<u32>,
        parameter: Option<Calc>,
    },
    ExitScript(Option<Calc>),
    SetVariable {
        name: String,
        value: Option<Calc>,
        repetition: Option<Calc>,
    },
    SetField {
        field: Option<FieldRef>,
        value: Option<Calc>,
        repetition: Option<Calc>,
    },
    InsertText {
        target: Target,
        text: String,
        select: bool,
    },
    GoToLayout {
        dest: LayoutDest,
        animation: u32,
    },
    GoToRecord {
        dest: RecordDest,
        exit_after_last: bool,
        dialog: bool,
    },
    /// A repetition by calculation is in [`Step::raw_params`] at 10.
    GoToField {
        field: Option<FieldRef>,
        select: bool,
    },
    GoToObject {
        name: Option<Calc>,
        repetition: Option<Calc>,
    },
    ShowCustomDialog {
        title: Option<Calc>,
        message: Option<Calc>,
        buttons: Vec<DialogButton>,
        /// Input fields 1–3: field 1's target in the record, 2 and 3's in
        /// key 16 of parameters 1 and 2, a variable's name at parameter
        /// 32 + n; labels at parameters 2–4.
        inputs: [DialogInput; 3],
    },
    /// New/Duplicate/Delete/Revert Record, Omit Multiple Records…
    Records {
        dialog: bool,
        count: Option<Calc>,
    },
    Commit {
        dialog: bool,
        skip_validation: bool,
        force: bool,
    },
    /// Enter Find Mode, Perform Find.
    Find {
        pause: bool,
        restore: bool,
        requests: Vec<FindRequest>,
    },
    /// Enter Browse/Preview Mode.
    Mode {
        pause: bool,
    },
    Sort {
        dialog: bool,
        restore: bool,
        keys: Vec<SortKey>,
    },
    RefreshWindow {
        flush_joins: bool,
        flush_external: bool,
    },
    /// Pause/Resume Script: indefinitely (`None`, [`Step::arg`] 0) or for
    /// a duration in seconds (1; SCR-10 §2.1).
    Pause(Option<Calc>),
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Step {
    /// Script step type id (e.g. 39 = Sort Records), see [`step_name`].
    pub id: u16,
    pub enabled: bool,
    /// A breakpoint of the Script Debugger ([`opt::BREAKPOINT`]).
    pub breakpoint: bool,
    /// Step option bits as shown in FileMaker's XML `<Options>` ([`opt`]).
    pub options: u32,
    /// Record bytes 22–23: index (0-based) of the step closing the block for
    /// If/Else If/Else/Loop/Exit Loop If (and of the Loop for End Loop);
    /// the destination kind for Go to Layout (0 current, 1 original, 3 name,
    /// 4 number, 5 layout) and Go to Record (1 first … 5 by calculation).
    pub arg: u16,
    pub raw: Vec<u8>,
    pub raw_params: RawParams,
    pub params: StepParams,
}

impl Step {
    pub fn name(&self) -> Option<&'static str> {
        step_name(self.id)
    }

    /// The object reference of bytes 6–15, read by
    /// `fmstore::scripts::decode_ref` (SCR-01 §2.3.1: the fillers after
    /// it are not checked).
    fn reference(&self) -> Option<fmstore::scripts::ObjRef> {
        let mut b = [0; 10];
        if let Some(s) = self.raw.get(6..16.min(self.raw.len())) {
            b[..s.len()].copy_from_slice(s);
        }
        fmstore::scripts::decode_ref(&b).ok()?.0
    }

    /// The script or layout the step names.
    pub fn inline_id(&self) -> Option<u32> {
        match self.reference()? {
            fmstore::scripts::ObjRef::Object(id) => Some(crate::store_id(id)),
            _ => None,
        }
    }

    /// The data source of the script a step runs, when it is in another
    /// file: node key `20` (SCH-D6 R8, REC-D5 R5; `01 00` is this file).
    pub fn script_source(&self) -> Option<u32> {
        let v = self.raw_params.get(&[], 0x20)?;
        fmstore::tables::parse_id_value(&v).filter(|&id| id != 0)
    }

    /// Makes the step name a script of this file, picked by the user:
    /// no data source any more, nor the option that says there is one.
    pub fn use_own_script(&mut self) {
        self.raw_params.kv.remove(&(Vec::new(), 0x20));
        self.options &= !opt::OTHER_FILE;
    }

    /// The field the step names, with the repetition of bytes 18–19.
    pub fn inline_field(&self) -> Option<FieldRef> {
        let fmstore::scripts::ObjRef::Field(f) = self.reference()? else {
            return None;
        };
        let rep = self
            .raw
            .get(18..20)
            .map_or(0, |r| u16::from_be_bytes([r[0], r[1]]));
        Some(FieldRef {
            repetition: rep,
            ..FieldRef::from(f)
        })
    }

    /// Show Custom Dialog's input field `n` target (SCR-21 v1.1 §2.3.1):
    /// field 1 in the record, 2 and 3 in key 16 (the same 14 bytes) of
    /// parameter `n`; « occurrence 0, field 32 » is a variable named at
    /// parameter 32 + `n`.
    fn dialog_target(&self, n: u32) -> Target {
        use fmstore::scripts::ObjRef;
        let p = &self.raw_params;
        let (r, rep) = if n == 0 {
            (self.reference(), None)
        } else {
            let Some(b) = p.get(&[128 + n], 16).filter(|b| b.len() >= 10) else {
                return Target::None;
            };
            let mut r = [0; 10];
            r.copy_from_slice(&b[..10]);
            let rep = b.get(12..14).map(|x| u16::from_be_bytes([x[0], x[1]]));
            (fmstore::scripts::decode_ref(&r).ok().and_then(|x| x.0), rep)
        };
        match r {
            Some(ObjRef::Variable) => Target::Variable(p.text(32 + n).unwrap_or_default()),
            Some(ObjRef::Field(_)) if n == 0 => {
                self.inline_field().map_or(Target::None, Target::Field)
            }
            Some(ObjRef::Field(f)) => Target::Field(FieldRef {
                repetition: rep.unwrap_or(1),
                ..FieldRef::from(f)
            }),
            _ => Target::None,
        }
    }

    pub(crate) fn decode(&mut self) {
        let o = self.options;
        let p = &self.raw_params;
        let dialog = o & opt::NO_DIALOG == 0;
        self.params = match self.id {
            id::COMMENT => StepParams::Comment(p.text(0).unwrap_or_default()),
            id::SET_ERROR_CAPTURE | id::ALLOW_USER_ABORT | id::SET_REVERT_ON_ERROR => {
                StepParams::Switch(o & opt::ON != 0)
            }
            id::IF | id::ELSE_IF | id::EXIT_LOOP_IF => StepParams::Condition(p.calc(0)),
            id::PERFORM_SCRIPT => StepParams::PerformScript {
                script: self.inline_id(),
                parameter: p.calc(0),
            },
            id::EXIT_SCRIPT => StepParams::ExitScript(p.calc(0)),
            id::SET_VARIABLE => StepParams::SetVariable {
                name: p.text(0).unwrap_or_default(),
                value: p.calc(1),
                // FileMaker writes the default repetition too (SCR-01).
                repetition: p.calc(2).filter(|c| c != default_repetition()),
            },
            id::SET_FIELD => StepParams::SetField {
                field: self.inline_field(),
                value: p.calc(0),
                repetition: p.calc(10),
            },
            id::INSERT_TEXT => StepParams::InsertText {
                target: match (p.text(32), self.inline_field()) {
                    (Some(v), _) => Target::Variable(v),
                    (None, Some(f)) => Target::Field(f),
                    (None, None) => Target::None,
                },
                text: p.text(0).unwrap_or_default(),
                select: o & opt::SELECT != 0,
            },
            id::GO_TO_LAYOUT => StepParams::GoToLayout {
                // FileMaker keeps the calculation in parameter 5 (SCR-11
                // §2.1); BaseCraft wrote parameter 0 before 2026-12.
                dest: match (self.arg, p.calc(5).or_else(|| p.calc(0))) {
                    (3, Some(c)) => LayoutDest::NameByCalc(c),
                    (4, Some(c)) => LayoutDest::NumberByCalc(c),
                    (5, _) => LayoutDest::Layout(self.inline_id().unwrap_or(0)),
                    // 0 with these flags: a new step's « modèle d'origine »
                    // as BaseCraft stored it up to 0.1.4. FileMaker's
                    // « modèle actuel » has none (SCR-11 §2.1).
                    (0, _) if o & 0xA != 0xA => LayoutDest::Current,
                    _ => LayoutDest::Original,
                },
                animation: p.get(&[], 134).map_or(0, |b| be(&b)),
            },
            id::GO_TO_RECORD => StepParams::GoToRecord {
                dest: match self.arg {
                    1 => RecordDest::First,
                    2 => RecordDest::Last,
                    3 => RecordDest::Previous,
                    5 => RecordDest::ByCalc(p.calc(0).unwrap_or_default()),
                    _ => RecordDest::Next,
                },
                exit_after_last: o & opt::EXIT_AFTER_LAST != 0,
                dialog,
            },
            id::GO_TO_FIELD => StepParams::GoToField {
                field: self.inline_field(),
                select: o & opt::SELECT != 0,
            },
            id::GO_TO_OBJECT => StepParams::GoToObject {
                name: p.calc(0),
                repetition: p.calc(1),
            },
            id::SHOW_CUSTOM_DIALOG => StepParams::ShowCustomDialog {
                title: p.calc(0),
                message: p.calc(1),
                buttons: (0..3)
                    .map(|i| DialogButton {
                        label: p.calc(5 + i),
                        commit: p.byte(3 + i) == Some(1),
                    })
                    .collect(),
                inputs: [0u32, 1, 2].map(|n| DialogInput {
                    target: self.dialog_target(n),
                    label: p.calc(2 + n),
                    password: p.byte(n) == Some(1),
                }),
            },
            id::NEW_RECORD
            | id::DUPLICATE_RECORD
            | id::DELETE_RECORD
            | id::DELETE_ALL_RECORDS
            | id::REVERT_RECORD
            | id::OMIT_MULTIPLE => StepParams::Records {
                dialog,
                count: p.calc(0),
            },
            id::COMMIT => StepParams::Commit {
                dialog,
                skip_validation: o & opt::SKIP_VALIDATION != 0,
                force: o & opt::FORCE_COMMIT != 0,
            },
            id::ENTER_FIND_MODE | id::PERFORM_FIND => StepParams::Find {
                pause: o & opt::PAUSE != 0,
                restore: o & opt::RESTORE != 0,
                requests: find_requests(p),
            },
            id::ENTER_BROWSE_MODE | id::ENTER_PREVIEW_MODE => StepParams::Mode {
                pause: o & opt::PAUSE != 0,
            },
            id::SORT => StepParams::Sort {
                dialog,
                restore: o & opt::RESTORE != 0,
                keys: p.get(&[], 10).map(|b| sort_spec(&b)).unwrap_or_default(),
            },
            // BaseCraft up to 0.1.4 stored a duration without the 1, and
            // without flag 2 on its own steps; FileMaker's « indéfiniment »
            // is `0002`, without `CALC`.
            id::PAUSE_RESUME => StepParams::Pause(
                p.calc(0)
                    .filter(|_| self.arg == 1 || o & (opt::CALC | 0x2) != 0x2),
            ),
            id::REFRESH_WINDOW => StepParams::RefreshWindow {
                flush_joins: o & opt::FLUSH_JOINS != 0,
                flush_external: o & opt::FLUSH_EXTERNAL != 0,
            },
            id::ELSE
            | id::END_IF
            | id::LOOP
            | id::END_LOOP
            | id::UNSORT
            | id::SHOW_ALL
            | id::OMIT_RECORD
            | id::SHOW_OMITTED
            | id::FREEZE_WINDOW
            | id::BEEP
            | id::HALT_SCRIPT => StepParams::None,
            _ => StepParams::Other,
        };
    }
}

/// The calculation `1`: Set Variable's repetition when none is given.
pub(crate) fn default_repetition() -> &'static Calc {
    static ONE: std::sync::LazyLock<Calc> = std::sync::LazyLock::new(|| {
        let c = crate::calc::compile("1", 0, &crate::calc::FileNames::default());
        Calc(c.map(|c| c.tokens).unwrap_or_default())
    });
    &ONE
}

fn be(b: &[u8]) -> u32 {
    b.iter().fold(0, |a, x| (a << 8) | *x as u32)
}

/// Length + path integer: an object id (layout, script, field, value list).
fn id_ref(b: &[u8]) -> Option<u32> {
    match b {
        // `01 7F` = 127, `02 80 00` = 128; BaseCraft before Nov 2026 wrote
        // `01 80 00`, still read.
        [1 | 2, rest @ ..] => path_int(rest),
        _ => None,
    }
}

/// Stored find requests: `[6].[6]` key 0 = count; `[6].[6].[r]` = request
/// r, key 0 (empty) when it omits; byte-string keys
/// `00 | TO ref | 01 field` → criterion text.
pub fn find_requests(p: &RawParams) -> Vec<FindRequest> {
    let mut out: BTreeMap<u32, FindRequest> = BTreeMap::new();
    for (path, key) in p.kv.keys() {
        if let [6, 6, r] = path.as_slice() {
            out.entry(*r).or_default().omit |= *key == 0;
        }
    }
    for (path, key, value) in &p.long {
        let [6, 6, r] = path.as_slice() else { continue };
        let (Some(to), Some(field)) = (
            to_ref(key.get(1..5).unwrap_or_default()),
            id_ref(key.get(5..).unwrap_or_default()),
        ) else {
            continue;
        };
        let f = FieldRef {
            to,
            field,
            repetition: 1,
        };
        out.entry(*r).or_default().criteria.push((f, text(value)));
    }
    out.into_values().collect()
}

/// Sort specification (step key `0A`, SCR-15 §2.2): u16 options, u16
/// count (FND-D2 R1), then the stored sort entries, read by `fmstore` (FND-04 §2.9).
pub(crate) fn sort_spec(b: &[u8]) -> Vec<SortKey> {
    let mut r = b.get(4..).unwrap_or_default();
    let mut out = Vec::new();
    for _ in 0..be(b.get(2..4).unwrap_or_default()) {
        let Some((e, rest)) = fmstore::scripts::SortEntry::take(r) else {
            break;
        };
        r = rest;
        out.push(SortKey::read(&e));
    }
    out
}

/// Decodes a 28-byte step record (or a button's step message fields).
pub(crate) fn step_from(raw: Vec<u8>, raw_params: RawParams) -> Step {
    let mut r = raw.clone();
    r.resize(STEP_LEN, 0);
    // A disabled step stores its id negated.
    let signed = i16::from_be_bytes([r[20], r[21]]);
    let mut s = Step {
        id: signed.unsigned_abs(),
        enabled: signed >= 0,
        breakpoint: false,
        arg: u16::from_be_bytes([r[22], r[23]]),
        options: u32::from_be_bytes([r[24], r[25], r[26], r[27]]),
        raw,
        raw_params,
        params: StepParams::None,
    };
    s.decode();
    s
}

/// Number of the record's parameter node `[5].[n]`: bytes 0… are a
/// length-prefixed length + path integer (`03 C0 00 00` = 16 512, SCR-D8
/// R5).
pub(crate) fn step_number(r: &[u8]) -> Option<u32> {
    let b = r.get(1..1 + *r.first()? as usize)?;
    match b {
        [3, rest @ ..] => crate::save::key_int(rest),
        _ => id_ref(b),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
    pub id: u32,
    pub name: String,
    /// Key 240 (`F0`, SCR-01 §2.1), 0 when absent: `1` a folder, `2` a
    /// folder end `--`, `8` a script left out of the Scripts menu
    /// ([`Script::HIDDEN`]). A script or a separator `-` has none.
    pub options: u64,
    pub steps: Vec<Step>,
}

impl Script {
    /// `F0` bit: not shown in the Scripts menu (SCR-01 §2.1).
    pub const HIDDEN: u64 = 8;

    pub fn is_folder(&self) -> bool {
        self.options & 1 != 0
    }
    /// A separator `-` or a folder end `--` (SCR-01 §2.2): neither a
    /// script nor a folder.
    pub fn is_separator(&self) -> bool {
        self.options & 2 != 0
            || (self.options & 1 == 0 && self.name == "-" && self.steps.is_empty())
    }
    /// « Include in the Scripts menu »: `F0` without [`Script::HIDDEN`].
    pub fn in_menu(&self) -> bool {
        self.options & Self::HIDDEN == 0
    }
}

#[derive(Default)]
struct RawScript {
    list: Vec<u8>,
    long_name: Vec<u8>,
    long_list: BTreeMap<u32, Vec<u8>>,
    params: BTreeMap<u32, RawParams>,
}

pub fn scripts(file: &File) -> Result<Vec<Script>, Error> {
    read_scripts(file, true)
}

/// [`scripts`] without their steps' parameters: names, ids and folders.
pub fn scripts_outline(file: &File) -> Result<Vec<Script>, Error> {
    read_scripts(file, false)
}

fn read_scripts(file: &File, params: bool) -> Result<Vec<Script>, Error> {
    let mut out: BTreeMap<u32, Script> = BTreeMap::new();
    let mut raw: BTreeMap<u32, RawScript> = BTreeMap::new();
    // Display order: `[17].[1].[3]` maps a u32 position to a script id.
    let mut order: BTreeMap<Vec<u8>, u32> = BTreeMap::new();
    file.walk_where(
        |a, _| a == 17,
        |path, c| {
            let Some(p) = int_path(path) else { return };
            match (p.as_slice(), c) {
                ([17, 1, 3], Chunk::KvLong { key, data }) => {
                    if let Some(id) = crate::save::read_id_ref(data) {
                        order.insert(key.to_vec(), id);
                    }
                }
                ([17, 5, id], Chunk::Kv { key, data }) => {
                    let s = out.entry(*id).or_insert_with(|| Script {
                        id: *id,
                        ..Default::default()
                    });
                    match key {
                        16 => s.name = text(data),
                        240 => s.options = data.iter().fold(0, |a, b| (a << 8) | *b as u64),
                        4 => raw.entry(*id).or_default().list.extend_from_slice(data),
                        _ => {}
                    }
                }
                // Names that are not one byte per UTF-16 unit: keys 1…n of
                // `[S].[16]` (key 0 = counts), as record values (§13).
                ([17, 5, id, 16], Chunk::Kv { key, data }) if *key >= 1 => {
                    raw.entry(*id)
                        .or_default()
                        .long_name
                        .extend_from_slice(data);
                }
                // Step lists over 1000 bytes: keys 1…n (key 0 = total length).
                ([17, 5, id, 4], Chunk::Kv { key, data }) if *key >= 1 => {
                    raw.entry(*id)
                        .or_default()
                        .long_list
                        .insert(*key, data.to_vec());
                }
                ([17, 5, id, 5, n, rest @ ..], c) if params => {
                    // `C0 00 00`, 16 512, is not an occurrence's `D0`.
                    let n = &crate::save::key_int(path[4]).unwrap_or(*n);
                    raw.entry(*id)
                        .or_default()
                        .params
                        .entry(*n)
                        .or_default()
                        .add(rest, c);
                    if let Some(r) = raw.get_mut(id).and_then(|r| r.params.get_mut(n)) {
                        for (v, e) in rest.iter().zip(&path[path.len() - rest.len()..]) {
                            if *v > 127 {
                                r.spelling.entry(*v).or_insert_with(|| e.to_vec());
                            }
                        }
                    }
                }
                _ => {}
            }
        },
    )?;
    for (id, mut r) in raw {
        let Some(s) = out.get_mut(&id) else { continue };
        if !r.long_name.is_empty() {
            s.name = text(&r.long_name);
        }
        let list: Vec<u8> = if r.list.is_empty() {
            r.long_list.into_values().flatten().collect()
        } else {
            r.list
        };
        // A step without a number falls back to its position, unless
        // another step names that parameter node (older files number only
        // the steps that have parameters).
        let named: BTreeSet<u32> = list.chunks(STEP_LEN).filter_map(step_number).collect();
        s.steps = list
            .chunks(STEP_LEN)
            .enumerate()
            .map(|(i, c)| {
                let n = step_number(c).or(Some(i as u32 + 1).filter(|n| !named.contains(n)));
                let params = n.and_then(|n| r.params.remove(&n)).unwrap_or_default();
                let mut st = step_from(c.to_vec(), params);
                st.breakpoint = st.options & opt::BREAKPOINT != 0;
                st.options &= !opt::BREAKPOINT;
                st
            })
            .collect();
    }
    let mut list: Vec<Script> = order.values().filter_map(|id| out.remove(id)).collect();
    list.extend(out.into_values());
    Ok(list)
}

/// A layout object's button action (object field 16): field 3 holds the
/// step as a message {1 id, 2 arg, 3 options, 4 the 14-byte inline block};
/// `params` is the tree under `[4].[5].[L].[5].[obj].[17]`. A button that
/// performs a script is a Perform Script step. `None` for "Do nothing".
pub fn button_action(raw16: &[u8], params: RawParams) -> Option<Step> {
    action_step(Msg::parse(raw16)?.msg(3)?, params)
}

/// The action of a button made before buttons were their own object kind
/// (FileMaker 12 era: a group, object kind 8, or any object): object field
/// 12, whose field 1 is the step message of field 16.3.
pub fn legacy_button_action(raw12: &[u8], params: RawParams) -> Option<Step> {
    action_step(Msg::parse(raw12)?.msg(1)?, params)
}

fn action_step(m: Msg, params: RawParams) -> Option<Step> {
    let id = m.uint(1)? as u16;
    if id == 0 {
        return None;
    }
    let mut r = vec![0u8; STEP_LEN];
    if let Some(b) = m.bytes(4) {
        let n = b.len().min(14);
        r[6..6 + n].copy_from_slice(&b[..n]);
    }
    r[20..22].copy_from_slice(&id.to_be_bytes());
    r[22..24].copy_from_slice(&(m.uint(2).unwrap_or(0) as u16).to_be_bytes());
    r[24..28].copy_from_slice(&(m.uint(3).unwrap_or(0) as u32).to_be_bytes());
    Some(step_from(r, params))
}

/// The step a custom menu item's action runs (SCH-08 v1.8 §2.13): its
/// record and options as a script's. `None` when a part of it is not
/// understood ([`fmstore::menus::Item::step_record`]) or its code names no
/// known step: such an action is kept, never run.
pub fn menu_action(item: &fmstore::menus::Item) -> Option<Step> {
    use fmstore::tree::ItemKind;
    let r = item.step_record()?;
    let mut p = RawParams::default();
    for (k, v) in &item.params {
        let path: Vec<u32> = k
            .path()
            .iter()
            .map(|e| path_int(e))
            .collect::<Option<_>>()?;
        for (n, e) in path.iter().zip(k.path()).filter(|(n, _)| **n > 127) {
            p.spelling.entry(*n).or_insert_with(|| e.clone());
        }
        match (k.kind, k.full.last()) {
            (ItemKind::Marker, _) => {
                p.markers.insert(path);
            }
            // Keys of one or two bytes are numbers, as in [`Chunk::Kv`].
            (ItemKind::Value, Some(key)) if key.len() < 3 => {
                p.kv.insert((path, path_int(key)?), v.clone());
            }
            (ItemKind::Value, key) => p.long.push((path, key?.clone(), v.clone())),
        }
    }
    Some(step_from(r.to_vec(), p)).filter(|s| s.name().is_some())
}

/// A new step aimed at a layout (Go to Layout [layout]) or a script
/// (Perform Script [script]), as FileMaker writes them on buttons: the
/// target is the inline slot `len n path-int` (n = 1, or 2 from id 128 on).
/// The byte after the slot is
/// `BE` or `6F` in FileMaker's files whatever the target (unused).
pub fn targeted_step(step: u16, target: u32) -> Step {
    let (arg, options) = match step {
        id::GO_TO_LAYOUT => (5, 8),
        _ => (4, 0x40),
    };
    let mut r = vec![0u8; STEP_LEN];
    let e = crate::save::path_elem(target);
    r[6] = 1 + e.len() as u8;
    r[7] = e.len() as u8;
    r[8..8 + e.len()].copy_from_slice(&e);
    r[8 + e.len()] = 0xBE;
    r[20..22].copy_from_slice(&step.to_be_bytes());
    r[22..24].copy_from_slice(&(arg as u16).to_be_bytes());
    r[24..28].copy_from_slice(&(options as u32).to_be_bytes());
    step_from(r, RawParams::default())
}

/// Collects a button's parameter tree while walking a file.
pub(crate) fn add_param(p: &mut RawParams, rel: &[u32], c: &Chunk) {
    p.add(rel, c);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn stored_requests_convert_both_ways() {
        // SCR-15 §2.3: `fnd::t` is occurrence D00001, field 6 (`to` 129).
        let q = FindRequest {
            omit: true,
            criteria: vec![
                (
                    FieldRef {
                        to: 129,
                        field: 6,
                        repetition: 1,
                    },
                    ">5".into(),
                ),
                (
                    FieldRef {
                        to: 130,
                        field: 200,
                        repetition: 1,
                    },
                    "a".into(),
                ),
            ],
        };
        let stored = fmstore::scripts::StoredRequest::from(&q);
        assert_eq!(stored.criteria[0].0.occurrence, 1_065_089);
        assert_eq!(FindRequest::from(&stored), q);
    }

    #[test]
    fn catalogue_names() {
        assert_eq!(step_name(1), Some("Perform Script"));
        assert_eq!(step_name(89), Some("# (comment)"));
        assert_eq!(step_name(247), Some("Cancel PDF"));
        assert_eq!(step_name(2), None);
    }

    #[test]
    fn set_field_record_and_disabled_step() {
        // Set Field [Assignees::PrimaryKey] from the Tasks template.
        let r = hex("02011700bebe0403d000047f02010bbebfef0001004c000000004001");
        let s = step_from(r, RawParams::default());
        assert_eq!((s.id, s.enabled, s.options), (76, true, 0x4001));
        let StepParams::SetField { field, .. } = s.params else {
            panic!()
        };
        assert_eq!(
            field,
            Some(FieldRef {
                to: 132,
                field: 11,
                repetition: 1
            })
        );
        let d = step_from(
            hex(&["02013900", "0000", &"00".repeat(14), "ffa3"].concat()),
            RawParams::default(),
        );
        assert_eq!((d.id, d.enabled), (93, false));
    }

    #[test]
    fn sort_specs() {
        // Ascending Task, descending Due Date (Tasks), custom by value list 2.
        let b = hex(&[
            "00000002",
            // TO 130, field 1, rep 1, two empty refs, u16, no value list, ascending, u32
            "0403d00002",
            "020101",
            "0001",
            "020100020100",
            "0001",
            "00",
            "00",
            "00000000",
            // TO 130, field 4, rep 1, …, value list 2
            "0403d00002",
            "020104",
            "0001",
            "020100020100",
            "0001",
            "020102",
            "00",
            "00000000",
        ]
        .concat());
        assert_eq!(
            sort_spec(&b),
            [
                SortKey::new(130, 1, SortOrder::Ascending),
                SortKey::new(130, 4, SortOrder::Custom(2)),
            ]
        );
    }

    #[test]
    fn button_go_to_layout() {
        // Task List object 2: Go to Layout ["Task List"].
        let b = hex("080210001a16080610051808220e0201026f00000000000000000000280c3000");
        let s = button_action(&b, RawParams::default()).unwrap();
        assert_eq!(s.id, id::GO_TO_LAYOUT);
        assert_eq!(
            s.params,
            StepParams::GoToLayout {
                dest: LayoutDest::Layout(2),
                animation: 0
            }
        );
        // Perform Script 3 from a button.
        let b = hex("080010021a16080110041840220e020103be000000000000000000002006280d3001");
        let s = button_action(&b, RawParams::default()).unwrap();
        assert!(matches!(
            s.params,
            StepParams::PerformScript {
                script: Some(3),
                parameter: None
            }
        ));
    }
}

#[cfg(test)]
mod legacy_button_tests {
    /// Object field 12 of a FileMaker 12-era button (a group): Perform
    /// Script, script 133 (`02 80 05`).
    #[test]
    fn legacy_button_action_reads_field_12() {
        let raw = [
            0x0a, 0x16, 0x08, 0x01, 0x10, 0x04, 0x18, 0x40, 0x22, 0x0e, 0x03, 0x02, 0x80, 0x05, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let s = super::legacy_button_action(&raw, Default::default()).unwrap();
        assert_eq!(s.id, super::id::PERFORM_SCRIPT);
        assert_eq!(s.inline_id(), Some(133));
    }
}
