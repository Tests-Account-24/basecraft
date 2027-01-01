//! Script engine: runs FileMaker scripts decoded by [`fmp12::scripts`]
//! against an [`engine::Database`], with FileMaker's semantics for control
//! flow, `$local`/`$$global` variables, script parameters and results,
//! `Get ( LastError )` with Set Error Capture, and found sets.
//!
//! Everything a window shows (layout, mode, found set, current record) is
//! a [`Window`] the [`Host`] owns; dialogs, field focus and redrawing go
//! through the [`Host`] trait, so the engine runs headless in tests.
//!
//! Scripts are resumable, so that a GUI that cannot block (egui, the web)
//! can wait for the user: [`Engine::start`] (or [`Engine::start_step`]
//! for a button) returns a [`Run`], and [`Run::resume`] runs it until it
//! finishes or stops on Show Custom Dialog, a confirmation, or Pause/Resume
//! Script ([`Status::Suspended`]); the next `resume` carries the user's
//! [`Answer`]. No threads, so it works on `wasm32` too.
//!
//! [`Engine::perform`], [`Engine::perform_named`] and [`Engine::run_step`]
//! run to the end, answering dialogs through [`Host::dialog`] (button 1 by
//! default) and continuing pauses: the CLI and MCP server use those.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use fmstore::layouts::shown_repetitions;
use fmstore::runtime::callstack::{self, Session, Stack};
use fmstore::runtime::foundsteps::{self, Dest};
use fmstore::runtime::navsteps::{self, take_back};
use fmstore::runtime::recordsteps as rs;
use fmstore::runtime::{editsteps, fieldsteps};
use fmstore::transactions::{Locks, reverts_on_error};
use recordsteps::Recs;

mod accounts;
pub mod datafiles;
pub mod files;
mod host_gets;
mod hostfns;
pub mod io;
mod net;
mod recordsteps;
pub mod snapshot;
mod steps;
pub mod text;
mod triggers;
pub mod xmlcopy;
pub use hostfns::FrontWindow;
pub use triggers::CANCELED;

pub use steps::{UNSUPPORTED, mailto};

/// A field being edited (APP-04): table, record index, value key (field
/// and repetition, `engine::rep_key`).
pub type FieldKey = (u32, usize, u32);
/// A field's text and selection (start, size; 0-based characters).
pub type FieldState = (String, (usize, usize));
/// The Browse mode field-editing undo history (`fmstore::undo`).
pub type FieldHistory = fmstore::undo::History<FieldKey, FieldState>;

use calc::Value;
use engine::replace::{
    Direction, FindReplace, Hit, ReplaceWith, find_next, replace_field_contents,
};
use engine::{Database, Request};
use fmp12::graph::{RecordList, SortKey};
use fmp12::scripts::{
    Calc, FieldRef, LayoutDest, RecordDest, Script, Step, StepParams, Target, id,
};

/// FileMaker error codes the engine reports.
/// Container steps (FileMaker step ids).
const INSERT_PICTURE: u16 = 56;
const INSERT_FILE: u16 = 131;
const EXPORT_FIELD_CONTENTS: u16 = 132;

pub mod error {
    pub const USER_CANCELED: u32 = 1;
    pub const UNAVAILABLE: u32 = 3;
    /// The step lacks what it needs to run.
    pub const COMMAND_INVALID: u32 = 5;
    /// Export Field Contents: the container holds no file.
    pub const DATA_MISSING: u32 = 10;
    pub const RECORD_MISSING: u32 = 101;
    pub const FIELD_MISSING: u32 = 102;
    pub const SCRIPT_MISSING: u32 = 104;
    pub const LAYOUT_MISSING: u32 = 105;
    /// The field has no such repetition (SCR-D2 R15).
    pub const REPETITION_MISSING: u32 = 111;
    /// Go to Object, Set Web Viewer: no object of that name (FileMaker 26).
    pub const OBJECT_MISSING: u32 = 116;
    /// Sort Records by a field of no access (FileMaker 26).
    pub const SORT_DENIED: u32 = 204;
    /// Insert Picture by reference of a file that is no picture.
    pub const NOT_A_PICTURE: u32 = 735;
    pub const NO_CRITERIA: u32 = 400;
    pub const NO_MATCH: u32 = 401;
    /// Replace Field Contents: serial numbers or a calculation chosen but
    /// not given, or serial numbers in a field that is neither text nor
    /// number (ERR-D1 R26, REC-D4 R13).
    pub const NOT_GIVEN: u32 = 406;
    /// Perform Find/Replace in the current field: no field is active.
    pub const NO_ACTIVE_FIELD: u32 = 905;
    /// 🔸 Replace All left matches alone: in a record another window has
    /// open, or in fields that cannot be modified (APP-D2 R19, medium).
    pub const LOCKED_LEFT: u32 = 2036;
    pub const FIELDS_LEFT: u32 = 2038;
    /// A dialog's text its date or timestamp field refuses.
    pub const NOT_A_DATE: u32 = 500;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Browse,
    Find,
    Preview,
}

/// The active portal row's record: record `record` of occurrence `to`, in
/// portal object `portal` of layout `layout`, on its record `parent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortalRecord {
    pub to: u32,
    /// The record's id: its index moves when others are deleted. 0 on the
    /// portal's empty last row, where Set Field creates a record.
    pub record: u32,
    pub portal: u64,
    pub layout: u32,
    pub parent: usize,
}

/// What a window shows. The host owns it; scripts change it.
#[derive(Debug, Clone)]
pub struct Window {
    /// Identifies the window among the file's windows: the record locks
    /// of REC-07 §2.5 ([`fmstore::transactions::Locks`]). New Window gives
    /// the next free one; the host's first window is 0.
    pub id: u32,
    /// Current layout id (`[4].[5].[L]`).
    pub layout: u32,
    pub mode: Mode,
    /// Found set: record indexes into the layout table's `records`, in
    /// display order. A copy of the window (each calculation takes one)
    /// shares it.
    pub found: engine::Tracked<Vec<usize>>,
    /// Current record: index into `found`.
    pub current: usize,
    /// The layout's tab and slide controls whose front panel was chosen:
    /// control → panel ([`fmp12::layouts::front_panel`]).
    pub panels: BTreeMap<u64, u64>,
    pub sorted: bool,
    /// A sort key of a record was changed and the found set not sorted
    /// again since: `Get ( SortState )` is 2 (FND-04 §2.8, M07).
    pub sort_stale: bool,
    /// The user's sort, « Keep records in sorted order » on: the host sorts
    /// the set again once the script is done, and the state stays 1 (§2.8,
    /// M03).
    pub sort_kept: bool,
    /// Fields of the layout's table the found set is sorted by, in order
    /// (GetSummary needs its break field among them); empty when unsorted.
    pub sort: Vec<u32>,
    /// A script sorted the found set since the host last read the window.
    pub sorted_now: bool,
    /// Find requests (Find mode) and the current one.
    pub requests: Vec<Request>,
    pub current_request: usize,
    /// Window name (`Get ( WindowName )`), set by New Window and Set
    /// Window Title; empty for the host's main window (the host shows
    /// the file name).
    pub name: String,
    /// View As: form, list or table (`Get ( LayoutViewState )` 0, 1, 2).
    pub view: View,
    /// Preview mode (PRN-01 §2.2, LAY-07 §2.4): the page shown (from 0)
    /// and the page count; Go to Record moves by page there.
    pub page: usize,
    pub pages: usize,
    /// Zoom percentage (Set Zoom Level), 100 by default.
    pub zoom: u32,
    /// Show/Hide Toolbars (`Get ( StatusAreaState )`), menu bar, text ruler.
    pub toolbar: bool,
    pub menubar: bool,
    pub ruler: bool,
    /// SCH-08 §2.7, §2.11: the set Install Menu Set or Tools › Custom Menus
    /// gave the window, over the layout's until it goes to another layout
    /// (MNU-D1 R3); 0 for the file's default set.
    pub menu_set: Option<u32>,
    /// Move/Resize Window: top, left, width, height in points.
    pub top: f64,
    pub left: f64,
    pub width: f64,
    pub height: f64,
    /// Adjust Window: hidden or minimized.
    pub hidden: bool,
    /// Field with the focus (Go to Field, Go to Next/Previous Field) and
    /// its selection (Set Selection: start, size; 0-based characters).
    pub field: Option<FieldRef>,
    pub selection: (usize, usize),
    /// Current portal row, 1-based (0: no portal row is active).
    pub portal_row: usize,
    /// That row's record and portal, while `portal_row` is not 0.
    pub portal_record: Option<PortalRecord>,
    /// Requests of the last find (Modify Last Find, Constrain/Extend).
    pub last_find: Vec<Request>,
    /// The occurrence it was made on (FND-08 §2.4); 0: none yet.
    pub last_find_to: u32,
    /// Layout object given the focus by Go to Object (`Get (
    /// ActiveLayoutObjectName )`); cleared when a field is entered otherwise.
    pub object: String,
    /// What only the application knows: the file, the screen, Quick Find.
    pub host: HostInfo,
    /// SCH-05 v1.4: its place in the stacking order of every open file's
    /// windows, higher in front ([`stack_stamp`]).
    pub z: u64,
    /// SCR-16 v1.2 §2.4: the style value New Window gave it
    /// ([`fmstore::windows::bits`]); 0 for a window no step opened
    /// (Document, `Get ( WindowStyle )` 0).
    pub style: u32,
    /// The window that was active when New Window opened it: the one a
    /// Dialog or Card keeps disabled.
    pub parent: Option<u32>,
    /// SCR-11 §2.1: the found sets of the layouts left, by their table
    /// occurrence, for when the window comes back to one. 🔸 The spec
    /// says one per layout and only saw layouts of different occurrences:
    /// layouts of one occurrence share theirs.
    pub saved: BTreeMap<u32, Arc<FoundState>>,
    /// What FileMaker left the other occurrences on (FORMAT.md §13), until
    /// the window shows them ([`FoundState::left`]). A copy of the window
    /// shares it.
    pub left_on: Arc<BTreeMap<u32, Arc<RecordList>>>,
}

/// A found set kept in [`Window::saved`]: its table, records, current
/// position and sort ([`Window::found`]…).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FoundState {
    pub table: u32,
    pub found: engine::Tracked<Vec<usize>>,
    pub current: usize,
    pub sorted: bool,
    /// [`Window::sort_stale`].
    pub sort_stale: bool,
    /// [`Window::sort_kept`].
    pub sort_kept: bool,
    pub sort: Vec<u32>,
    /// [`Window::sorted_now`].
    pub sorted_now: bool,
}

impl FoundState {
    /// What FileMaker left occurrence `to` on: the records found, still
    /// sorted, on the same current one. Every record when none of them is
    /// there, or once the table changed: BaseCraft does not write the list,
    /// and would open on it for ever.
    pub fn left(db: &Database, to: u32, l: &RecordList) -> Option<FoundState> {
        let t = db.table_of(to).filter(|t| t.id == l.table)?;
        let id = |r: usize| t.records[r].id;
        let mut found: Vec<usize> = (0..t.records.len()).collect();
        let ids = fmstore::postings::set_ids(&l.found);
        if !l.old && found.iter().any(|r| ids.contains(&id(*r))) {
            found.retain(|r| ids.contains(&id(*r)));
        }
        let keys = keys_left(db, &l.sort);
        let sorted = l.sorted && !keys.is_empty();
        if sorted {
            engine::sort_stored(db, to, &mut found, &keys, l.blank_last);
        }
        // The first one when the current record was deleted since.
        let at = found.iter().position(|r| Some(id(*r)) == l.current);
        let fields = keys.iter().map(|k| list_key(to, k));
        Some(FoundState {
            table: t.id,
            current: at.unwrap_or(0),
            found: found.into(),
            sorted,
            sort_kept: sorted && l.keep,
            sort: fields.filter(|_| sorted).collect(),
            ..Default::default()
        })
    }
}

/// The keys of a stored sort order whose field was not deleted since: that
/// one sorts nothing (FileMaker keeps the old order until the next sort).
pub fn keys_left(db: &Database, keys: &[SortKey]) -> Vec<SortKey> {
    let there = |k: &&SortKey| {
        db.table_of(k.to)
            .is_some_and(|t| t.field(k.field).is_some())
    };
    keys.iter().filter(there).cloned().collect()
}

/// The field of a stored sort key of occurrence `to`, in [`Window::sort`]:
/// a related one with its occurrence.
pub fn list_key(to: u32, k: &SortKey) -> u32 {
    match k.to == to {
        true => k.field,
        false => engine::related_key(k.to, k.field),
    }
}

/// Records of a found set's table moved: `f` gives each index its new
/// one, `None` when the record is gone. The current record stays; when it
/// is gone, the one that followed it.
pub fn renumber_set(
    found: &mut Vec<usize>,
    current: &mut usize,
    f: &dyn Fn(usize) -> Option<usize>,
) {
    let before = &found[..(*current).min(found.len())];
    let at = before.iter().filter(|&&r| f(r).is_some()).count();
    *found = found.iter().filter_map(|&r| f(r)).collect();
    *current = at.min(found.len().saturating_sub(1));
}

/// Where the records of a table went, from their ids before and after.
pub struct Moved {
    at: Vec<Option<usize>>,
    /// Those that were not there before.
    back: Vec<usize>,
    n: usize,
}

impl Moved {
    pub fn new(was: &[u32], now: &[u32]) -> Moved {
        let mut left: HashMap<u32, usize> = now.iter().copied().zip(0..).collect();
        let at = was.iter().map(|id| left.remove(id)).collect();
        let mut back: Vec<usize> = left.into_values().collect();
        back.sort_unstable();
        let n = now.len();
        Moved { at, back, n }
    }

    /// Record `r` of `table` was just made.
    fn made(db: &Database, table: u32, r: usize) -> Moved {
        let n = db.table(table).map_or(0, |t| t.records.len());
        let (at, back) = (Vec::new(), vec![r]);
        Moved { at, back, n }
    }

    /// The new index of record `r`; `None`: it is gone.
    pub fn at(&self, r: usize) -> Option<usize> {
        *self.at.get(r)?
    }

    /// [`renumber_set`], then [`take_back`].
    pub fn found_set(&self, found: &mut Vec<usize>, current: &mut usize, sorted: bool) {
        renumber_set(found, current, &|r| self.at(r));
        take_back(found, current, sorted, &self.back, self.n);
    }
}

/// The ids of `table`'s records, in order.
fn record_ids(db: &Database, table: u32) -> Vec<u32> {
    let t = db.table(table);
    t.map_or_else(Vec::new, |t| t.records.iter().map(|r| r.id).collect())
}

impl Window {
    /// `Get ( WindowStyle )`: 0 Document, 1 Floating, 2 Dialog, 3 Card.
    pub fn style(&self) -> u8 {
        fmstore::windows::style_of(self.style)
    }

    /// Whether a Dialog or Card window keeps its parent disabled.
    pub fn modal(&self) -> bool {
        self.style() >= fmstore::windows::STYLE_DIALOG
    }

    /// `Get ( SortState )`: 0 unsorted, 1 sorted, 2 partly sorted.
    pub(crate) fn sort_state(&self) -> usize {
        match (self.sorted, self.sort_stale && !self.sort_kept) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        }
    }

    /// The found set shown, on table `table`.
    pub fn found_state(&self, table: u32) -> FoundState {
        FoundState {
            table,
            found: self.found.clone(),
            current: self.current,
            sorted: self.sorted,
            sort_stale: self.sort_stale,
            sort_kept: self.sort_kept,
            sort: self.sort.clone(),
            sorted_now: self.sorted_now,
        }
    }

    /// What FileMaker left occurrence `to` on, the first time the window
    /// shows it.
    pub fn take_left(&mut self, to: u32) -> Option<Arc<RecordList>> {
        // Looked at first: the copies of the window share the map.
        self.left_on.get(&to)?;
        Arc::make_mut(&mut self.left_on).remove(&to)
    }

    /// From a layout on occurrence and table `old` to one on `to`, whose
    /// table `table` has `n` records. SCR-11 §2.1: the found set left is
    /// kept, the one of the layout entered comes back; an occurrence not
    /// shown yet shows every record, unsorted (FileMaker 26).
    fn change_occurrence(&mut self, old: Option<(u32, u32)>, (to, table, n): (u32, u32, usize)) {
        if let Some((from, t)) = old {
            let set = Arc::new(self.found_state(t));
            self.saved.insert(from, set);
        }
        let saved = self.saved.remove(&to).filter(|s| s.table == table);
        self.show_found(saved.map_or_else(
            || FoundState {
                found: (0..n).collect::<Vec<_>>().into(),
                ..Default::default()
            },
            Arc::unwrap_or_clone,
        ));
    }

    fn show_found(&mut self, s: FoundState) {
        self.pages = 0;
        self.found = s.found;
        self.current = s.current;
        self.sorted = s.sorted;
        self.sort_stale = s.sort_stale;
        self.sort_kept = s.sort_kept;
        self.sort = s.sort;
        self.sorted_now = s.sorted_now;
    }

    /// [`renumber_set`] on every found set of `table`; `shown`: the table
    /// of the window's layout.
    fn renumber(&mut self, shown: Option<u32>, table: u32, f: &dyn Fn(usize) -> Option<usize>) {
        if shown == Some(table) {
            renumber_set(&mut self.found, &mut self.current, f);
            // The active portal row hangs on the layout's record.
            self.portal_record = self
                .portal_record
                .and_then(|p| f(p.parent).map(|parent| PortalRecord { parent, ..p }));
            if self.portal_record.is_none() {
                self.portal_row = 0;
            }
        }
        for s in self.saved.values_mut().filter(|s| s.table == table) {
            let s = Arc::make_mut(s);
            renumber_set(&mut s.found, &mut s.current, f);
        }
    }

    /// The application removed records `del` (sorted indexes) of `table`.
    pub fn records_removed(&mut self, db: &Database, table: u32, del: &[usize]) {
        let shown = layout_table(db, self.layout).map(|(_, t)| t.id);
        self.renumber(shown, table, &|r| after_removal(del, r));
    }

    /// After [`Self::renumber`]: records of `table` came back.
    fn came_back(&mut self, shown: Option<u32>, table: u32, m: &Moved) {
        let (back, n) = (&m.back, m.n);
        // Looked at first: a set taken mutably counts as changed.
        let all = |found: &[usize]| found.len() + back.len() == n;
        if shown == Some(table) && all(&self.found) {
            take_back(&mut self.found, &mut self.current, self.sorted, back, n);
        }
        let saved = self.saved.values_mut();
        for s in saved.filter(|s| s.table == table && all(&s.found)) {
            let s = Arc::make_mut(s);
            take_back(&mut s.found, &mut s.current, s.sorted, back, n);
        }
    }

    /// The application moved the records of `table`.
    pub fn records_moved(&mut self, db: &Database, table: u32, m: &Moved) {
        let shown = layout_table(db, self.layout).map(|(_, t)| t.id);
        self.renumber(shown, table, &|r| m.at(r));
        self.came_back(shown, table, m);
    }

    /// The found set in another order: the current record stays current
    /// (FND-05 §2.5).
    fn reorder(&mut self, found: engine::Tracked<Vec<usize>>) {
        self.pages = 0;
        let r = self.record();
        self.found = found;
        let at = self.found.iter().position(|x| Some(*x) == r);
        self.current = at.unwrap_or(0);
    }

    /// An empty found set is unsorted (FND-05 §2.2, O23).
    fn unsort_empty(&mut self) {
        self.pages = 0;
        if self.found.is_empty() {
            self.current = 0;
            self.sorted = false;
            self.sort.clear();
        }
    }

    /// No field, object or portal row is active any more.
    fn leave_field(&mut self) {
        self.field = None;
        self.object.clear();
        self.portal_row = 0;
    }
}

/// SCH-05 v1.4: a stamp above every one given before, for the window
/// brought to the front ([`Window::z`]).
pub fn stack_stamp() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The host's answers to `Get ( FileName )`, `Get ( ScreenWidth )`…,
/// filled by the application for each script run. `None` (or an empty
/// file name): the flag needs a host.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HostInfo {
    /// File name without its extension.
    pub file_name: String,
    /// FileMaker path of the file (`file:/C:/dir/x.fmp12`); empty when it
    /// is not on disk.
    pub file_path: String,
    /// Size of the file in bytes.
    pub file_size: Option<u64>,
    /// Width and height in points of the window's content area (less the
    /// title bar, menu bar and toolbars).
    pub content: Option<(f64, f64)>,
    /// Width and height in points of the window's screen.
    pub screen: Option<(f64, f64)>,
    /// Pixels per point of the window's screen.
    pub scale: Option<f64>,
    /// Modifier keys held down: Shift 1, Caps Lock 2, Ctrl 4, Alt/Option
    /// 8, Command 16.
    pub modifier_keys: Option<u32>,
    /// Text of the window's Quick Find box.
    pub quick_find: String,
    /// The app's record being edited, if it is the window's current
    /// record: 1 new, 2 modified (`Get ( RecordOpenState )`); 0 none.
    /// A script started then sees it open (an OnRecordCommit script).
    pub record_open: u8,
    /// Pages shown by the layout's web viewers, by object name: (URL,
    /// HTML source), for GetLayoutObjectAttribute "source" and "content".
    pub web_pages: std::collections::BTreeMap<String, (String, String)>,
}

/// View As.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Form,
    List,
    Table,
}

impl Default for Window {
    /// 100 %, toolbar and menu bar shown, 800 × 600.
    fn default() -> Window {
        Window {
            id: 0,
            layout: 0,
            mode: Mode::Browse,
            found: Default::default(),
            current: 0,
            panels: BTreeMap::new(),
            sorted: false,
            sort_stale: false,
            sort_kept: false,
            sort: Vec::new(),
            sorted_now: false,
            requests: Vec::new(),
            current_request: 0,
            name: String::new(),
            view: View::Form,
            page: 0,
            pages: 0,
            zoom: 100,
            toolbar: true,
            menubar: true,
            ruler: false,
            menu_set: None,
            top: 0.0,
            left: 0.0,
            width: 800.0,
            height: 600.0,
            hidden: false,
            field: None,
            selection: (0, 0),
            portal_row: 0,
            portal_record: None,
            last_find: Vec::new(),
            last_find_to: 0,
            object: String::new(),
            host: HostInfo::default(),
            z: 0,
            style: 0,
            parent: None,
            saved: BTreeMap::new(),
            left_on: Default::default(),
        }
    }
}

impl Window {
    /// A window on `layout` showing every record of its table.
    pub fn new(db: &Database, layout: u32) -> Window {
        let mut w = Window {
            layout,
            ..Default::default()
        };
        if let Some(t) = layout_table(db, layout) {
            w.found = (0..t.1.records.len()).collect::<Vec<_>>().into();
        }
        w
    }

    /// Record index (in the table) of the current record.
    pub fn record(&self) -> Option<usize> {
        self.found.get(self.current).copied()
    }
}

/// Show Custom Dialog, as the host should display it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dialog {
    pub title: String,
    pub message: String,
    /// Button labels, left to right as FileMaker numbers them (1 = default).
    pub buttons: Vec<String>,
    /// By button, whether it writes the inputs (« valider »).
    pub commits: [bool; 3],
    /// Input fields: (field, label, current value).
    pub inputs: Vec<(FieldRef, String, String)>,
    /// Show Custom Dialog (SCR-21 v1.1 §2.3.1): the inputs shown with the
    /// password character, by input (missing = plain).
    pub password: Vec<bool>,
    /// Change Password's dialog (SEC-01 v1.5 L29): the account name, shown
    /// read-only; the inputs are the old, new and confirmation passwords,
    /// masked.
    pub account: Option<String>,
    /// The question of a step « With dialog: On » that a menu command asks
    /// too: the application shows that command's own dialog.
    pub ask: Option<Ask>,
}

/// What [`Dialog::ask`] asks (SCR-13 v1.6, SCR-14 v1.1).
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Revert Record/Request.
    Revert,
    /// Relookup Field Contents, on the match field of this name in this
    /// many records.
    Relookup { field: String, records: usize },
    /// Replace Field Contents: the field (occurrence, id), what the
    /// current record has in it, and the step's choice, which the user may
    /// change ([`Answer::Replace`]).
    Replace {
        field: (u32, u32),
        current: String,
        choice: ReplaceChoice,
    },
    /// Perform Find/Replace, Replace All: what it replaces, in the current
    /// record or field only, and the direction.
    ReplaceAll {
        q: FindReplace,
        current_only: bool,
        current_field: bool,
        dir: Direction,
    },
}

/// What Replace Field Contents puts in the field (SCR-13 v1.1 §2.1.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReplaceChoice {
    pub how: ReplaceHow,
    /// The serial numbers' first value and increment, and whether they
    /// update the field's next one.
    pub initial: String,
    pub increment: i64,
    pub update: bool,
    pub calc: Option<Calc>,
    /// `calc` is the user's own, typed in the dialog: it reads with his
    /// privileges, also in a full-access script.
    pub typed: bool,
    pub auto_enter: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReplaceHow {
    #[default]
    Current,
    Serial,
    Calc,
}

/// The questions of the commands and of their steps, in English.
pub fn replace_question(field: &str, records: usize) -> String {
    format!(
        "Permanently replace the contents of the field \"{field}\" in the {records} records of the current found set?"
    )
}

pub fn replace_all_question(q: &FindReplace) -> String {
    format!(
        "Do you want to permanently replace all occurrences of “{}” with “{}”?",
        q.find, q.replace
    )
}

pub fn relookup_question(field: &str, records: usize) -> String {
    format!(
        "In the {records} records of the current found set, copy new values into every lookup field based on the field “{field}”?"
    )
}

pub const REVERT_QUESTION: &str = "Revert record to last saved version?";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DialogAnswer {
    /// Button pressed, 1-based (`Get ( LastMessageChoice )`).
    pub button: usize,
    /// Values typed into the input fields.
    pub inputs: Vec<String>,
}

/// The application side of a running script.
pub trait Host {
    fn db(&mut self) -> &mut Database;
    fn window(&mut self) -> &mut Window;
    /// Show Custom Dialog (and confirmations). Headless default: the
    /// first button, inputs unchanged.
    fn dialog(&mut self, d: &Dialog) -> DialogAnswer {
        DialogAnswer {
            button: 1,
            inputs: d.inputs.iter().map(|i| i.2.clone()).collect(),
        }
    }
    /// Go to Field (`None`: leave every field). `false` if not on the layout.
    fn go_to_field(&mut self, field: Option<FieldRef>, select: bool) -> bool {
        let _ = (field, select);
        true
    }
    /// Go to Object. `false` if there is no such object.
    fn go_to_object(&mut self, name: &str, repetition: u32) -> bool {
        let _ = (name, repetition);
        true
    }
    /// Whether the window behind of that [`Window::id`] is in Layout mode
    /// with changes to ask about ([`UiRequest::SaveLayout`]).
    fn layout_unsaved(&self, window: u32) -> bool {
        let _ = window;
        false
    }
    /// Text on the clipboard, for Paste (`None`: nothing to paste).
    fn clipboard(&mut self) -> Option<String> {
        None
    }
    fn refresh(&mut self) {}
    /// A commit changed records of other files
    /// ([`engine::Database::foreign_pending`]): writes those files, all
    /// changes left pending in one that cannot be. A host that writes none
    /// (the default) refuses. The error, and why in words.
    fn save_external(&mut self) -> Result<(), (u32, String)> {
        match self.db().foreign_pending() {
            true => Err((engine::FIELD_DENIED, String::new())),
            false => Ok(()),
        }
    }
    /// [`Self::save_external`], then the open file without its records
    /// `gone` ([`Database::doomed_records`]): all the files, or none. (The
    /// default leaves the open file to its next save.)
    fn save_all(&mut self, gone: &[(u32, usize, u32)]) -> Result<(), (u32, String)> {
        let _ = gone;
        self.save_external()
    }
    /// Before a deletion of `records` of `table`: opens the further files
    /// its cascades lead to ([`Database::reach`]), asking the user nothing.
    /// A host that opens none (the default) has the deletion refused.
    fn reach(&mut self, table: u32, records: &[usize]) {
        let _ = (table, records);
    }
    /// Whether the open file itself cannot be written now.
    fn read_only(&mut self) -> bool {
        false
    }
    /// Perform Find found `found` records with `requests` on occurrence
    /// `to`: FND-08 records it in the recent finds (the host's file).
    fn find_performed(&mut self, to: u32, requests: &[Request], found: usize) {
        let _ = (to, requests, found);
    }
    fn freeze(&mut self) {}
    fn beep(&mut self) {}
    /// An error while Set Error Capture is off: FileMaker shows it and lets
    /// the user continue (`true`) or cancel the script (`false`).
    fn error(&mut self, step: &Step, code: u32) -> bool {
        let _ = (step, code);
        true
    }
    /// The alerts shown for `code` with error capture off (SCR-05 v1.1
    /// §2.1), in order, answered through [`Suspend::Dialog`]: button 1 of
    /// each goes on, another button halts the script. `text`: the alert the
    /// step words itself, in French. None by default.
    fn error_alerts(&mut self, step: &Step, code: u32, text: Option<&str>) -> Vec<Dialog> {
        let _ = (step, code, text);
        Vec::new()
    }
    /// Insert Picture / Insert File: the file to insert, as (name, bytes);
    /// `None` when cancelled (the default: no file system).
    fn pick_file(&mut self, picture: bool) -> Option<(String, Vec<u8>)> {
        let _ = picture;
        None
    }
    /// Export Field Contents: saves a container's file; `false` if cancelled.
    fn save_file(&mut self, name: &str, data: &[u8]) -> bool {
        let _ = (name, data);
        false
    }
    /// Steps the engine does not run itself: returns the error code
    /// (default 3, "command unavailable").
    fn other(&mut self, step: &Step) -> u32 {
        let _ = step;
        error::UNAVAILABLE
    }
    /// Cut, Copy, Copy Record, Copy All Records: text for the clipboard.
    fn set_clipboard(&mut self, text: String) {
        let _ = text;
    }
    /// Enter Preview Mode: the window's found set as pages on its layout
    /// (PRN-01); 1 without a host that paginates.
    fn preview_pages(&mut self) -> usize {
        1
    }
    /// Data file steps. Paths are FileMaker paths (`file:x.txt`, relative
    /// to the database file's folder; [`files::resolve`]). `None`: no
    /// such file or folder. A host with no file system (the default)
    /// answers 3; [`files::Disk`] is the local one.
    fn file_stat(&mut self, path: &str) -> Result<Option<FileStat>, u32> {
        let _ = path;
        Err(error::UNAVAILABLE)
    }
    fn file_read(&mut self, path: &str) -> Result<Vec<u8>, u32> {
        let _ = path;
        Err(error::UNAVAILABLE)
    }
    /// The database file's folder ([`files::Disk::folder`]): the relative
    /// line of an insert by reference (REC-08 v1.3 R01–R05). `None` for a
    /// file never saved.
    fn database_folder(&mut self) -> Option<std::path::PathBuf> {
        None
    }
    /// SCH-05 v1.2: the other open files' windows as `(file, window,`
    /// [`Window::z`]`)`, for `WindowNames`.
    fn other_windows(&mut self) -> Vec<(String, String, u64)> {
        Vec::new()
    }
    /// SCH-05 §2.8: record `id` of `table` is open, uncommitted, in the
    /// window of another open file that has the same table.
    fn open_elsewhere(&mut self, table: u32, id: u32) -> bool {
        let _ = (table, id);
        false
    }
    /// SCH-05 v1.4 (X13): Select Window on another file's window `name`
    /// brings it to the front; false when no such window.
    fn raise_window(&mut self, name: &str) -> bool {
        let _ = name;
        false
    }
    /// SCH-05 v1.3 (X12): Close File on a data source closes the window
    /// Open File opened for the file at `path`.
    fn close_source_file(&mut self, path: &std::path::Path) {
        let _ = path;
    }
    /// Import Records from a folder (IO-06): [`files::Disk::folder`].
    fn folder_source(
        &mut self,
        path: &str,
        o: fmstore::textio::FolderOptions,
    ) -> Result<engine::import::FolderSource, u32> {
        let _ = (path, o);
        Err(error::UNAVAILABLE)
    }
    /// The local path a step's file is written to by the host itself (Save
    /// a Copy as, Save Records as PDF): refusals as [`Host::file_write`].
    fn file_target(&mut self, path: &str, folders: bool) -> Result<std::path::PathBuf, u32> {
        let _ = (path, folders);
        Err(error::UNAVAILABLE)
    }
    /// Writes (replaces) a whole file; `folders` creates missing folders.
    /// [`files::CONFIRM`] when the path leaves the file's folder and the
    /// user has not agreed yet ([`Host::file_confirm`]).
    fn file_write(&mut self, path: &str, data: &[u8], folders: bool) -> Result<(), u32> {
        let _ = (path, data, folders);
        Err(error::UNAVAILABLE)
    }
    /// Writes `data` at `pos` in an existing file, in place
    /// ([`files::Disk::write_at`]); refusals as [`Host::file_write`].
    fn file_write_at(&mut self, path: &str, pos: usize, data: &[u8]) -> Result<(), u32> {
        let _ = (path, pos, data);
        Err(error::UNAVAILABLE)
    }
    fn file_delete(&mut self, path: &str) -> Result<(), u32> {
        let _ = path;
        Err(error::UNAVAILABLE)
    }
    fn file_rename(&mut self, from: &str, to: &str) -> Result<(), u32> {
        let _ = (from, to);
        Err(error::UNAVAILABLE)
    }
    /// The user agreed to let the script write `path`.
    fn file_confirm(&mut self, path: &str) {
        let _ = path;
    }
    /// Script triggers fired by steps (`triggers.rs`): the script and
    /// parameter of the trigger set for `event` (`fmp12::triggers::event`)
    /// on layout object `object` of the window's layout, else on the
    /// window's layout in its mode (events 100–199) or on the file (200 and
    /// up). `None` (the default): nothing runs.
    fn trigger(&mut self, event: u16, object: Option<u64>) -> Option<(u32, Option<Calc>)> {
        let _ = (event, object);
        None
    }
    /// The open file as saved now (not encrypted), for Save a Copy as XML.
    /// `None` (the default): the step answers 3.
    fn file_bytes(&mut self) -> Option<Vec<u8>> {
        None
    }
    /// Save a Copy as Add-on Package (step 96, ADD-01): writes the package
    /// of `bytes` (the file as saved now) into the host's add-on folder.
    /// The error: its code, and the alert it has of its own; the default:
    /// 3 (no folder).
    fn save_addon(&mut self, bytes: &[u8]) -> Result<(), (u32, Option<String>)> {
        let _ = bytes;
        Err((crate::error::UNAVAILABLE, None))
    }
    /// Insert from URL runs its request on another thread and the run
    /// waits ([`UiRequest::Fetch`]) so the window stays responsive.
    /// Default (CLI, MCP): the step waits for the answer itself.
    fn background_requests(&self) -> bool {
        false
    }
    /// What a headless host answers to a [`UiRequest`] when the run is
    /// finished with [`Run::finish`]: what only concerns the window goes
    /// on, pickers are cancelled, and the rest, not done, answers 3.
    fn ui(&mut self, r: &UiRequest) -> Answer {
        use UiRequest as U;
        match r {
            U::Index { .. } | U::FolderPath { .. } => Answer::Cancel,
            // Without a screen there is nothing to do.
            U::Sort
            | U::CloseFile
            | U::CloseLast
            | U::Quit
            | U::ShowFile { .. }
            | U::ClosePopover => Answer::Continue,
            U::Adjust(_) | U::Arrange(_) | U::Scroll(_) => Answer::Continue,
            U::ConfirmFile { .. } | U::Fetch { .. } => Answer::Continue,
            // As if the user had closed it at once.
            U::Dialog(_) => Answer::Continue,
            // Something the script counts on was not done.
            _ => Answer::Error(error::UNAVAILABLE),
        }
    }
    /// Set Web Viewer and Perform JavaScript in Web Viewer on the web
    /// viewer `name` of the window's layout (checked to exist), Flush Web
    /// Viewer Cookies (`name` empty). Returns an error code. Default (no
    /// web viewers): nothing happens, Perform JavaScript answers 3.
    fn web_viewer(&mut self, name: &str, action: WebAction) -> u32 {
        let _ = name;
        match action {
            WebAction::Js { .. } => error::UNAVAILABLE,
            _ => 0,
        }
    }
}

/// What a script asks of a web viewer ([`Host::web_viewer`]).
#[derive(Debug, Clone, PartialEq)]
pub enum WebAction {
    /// Set Web Viewer: back to its address calculation.
    Reset,
    Reload,
    Forward,
    Back,
    /// Set Web Viewer › Go to URL.
    Go(String),
    /// Perform JavaScript in Web Viewer: `function(parameters…)`, each
    /// parameter passed as a string.
    Js {
        function: String,
        parameters: Vec<String>,
    },
    FlushCookies,
}

/// Something only the application can do (a dialog, a file, the OS):
/// the run waits ([`Suspend::Ui`]) and goes on with [`Answer::Continue`]
/// (done), [`Answer::Cancel`] (error 1) or [`Answer::Text`] (a value).
#[derive(Debug, Clone, PartialEq)]
pub enum UiRequest {
    /// Open URL (and Send Mail as a `mailto:` URL): the host asks before
    /// handing it to the OS. `dialog` = "With dialog: On".
    OpenUrl {
        url: String,
        dialog: bool,
    },
    /// Sort Records with dialog (the stored order is already applied).
    Sort,
    /// Insert from Index: the values of the field's index; answer with
    /// the chosen one ([`Answer::Text`]).
    Index {
        values: Vec<String>,
    },
    /// Get Folder Path: answer with the folder ([`Answer::Text`]).
    FolderPath {
        title: String,
        default: String,
    },
    /// Print, Print Setup; Save Records as PDF / Excel; Export Field
    /// Contents (`text`); Save a Copy as; Import / Export Records. `path`
    /// is the stored output file, if any.
    Print {
        dialog: bool,
        /// PRN-02 v1.5 §2.1b: the first page's number (stored offset + 1).
        first_page: usize,
        /// The stored *From* / *To* pages; `None`: all.
        pages: Option<(usize, usize)>,
        /// The stored paper and orientation (value `87`), for this job.
        setup: Option<print::PageSetup>,
    },
    /// Print Setup (42): with dialog, BaseCraft's own Print Setup dialog
    /// (PRN-01 v1.9 §2.8).
    PrintSetup {
        dialog: bool,
        /// The stored paper and orientation (value `87`), if any.
        setup: Option<print::PageSetup>,
    },
    SavePdf {
        path: Option<String>,
        dialog: bool,
        /// « Append to existing PDF ».
        append: bool,
        /// PRN-02 v1.4 §2.1a: bytes 22–23, the records and appearance (1
        /// found set, 2 current record, 3–6 a blank record as formatted,
        /// with boxes, underlines, placeholder text; 0 as 1).
        source: u16,
        /// PRN-02 v1.5 §2.1b: *NumberFrom*, evaluated (1 without).
        first_page: usize,
        /// The *From* / *To* pages, evaluated; `None`: all pages.
        pages: Option<(usize, usize)>,
    },
    SaveExcel {
        path: Option<String>,
        dialog: bool,
        /// *Enregistrement actif* (IO-02 §2.5), else the found set.
        current: bool,
        /// The options, their calculations evaluated.
        excel: engine::export::Excel,
    },
    ExportField {
        path: Option<String>,
        text: String,
    },
    /// Save a Copy as: `kind` 1 copy, 2 compacted, 3 clone (no records),
    /// 4 self-contained.
    SaveCopy {
        path: Option<String>,
        kind: u16,
    },
    Import {
        dialog: bool,
        /// The stored source (bytes 22–23): 1 a file, 2 a folder, 4 XML,
        /// 5 ODBC.
        source: u16,
        /// The stored XML or ODBC source, to fill the dialog.
        stored: Option<io::ImportSource>,
    },
    Export {
        dialog: bool,
    },
    /// New File, Open File, Close File.
    NewFile,
    OpenFile,
    CloseFile,
    /// Close Window on the file's last window.
    CloseLast,
    /// Close Window on a window behind whose layout has unsaved changes
    /// ([`Host::layout_unsaved`]): asks what becomes of them.
    /// [`Answer::Continue`]: saved or dropped, the step closes the window.
    SaveLayout {
        window: u32,
    },
    /// Exit Application.
    Quit,
    /// SCH-05 v1.2 (X10): Open File on a data source without « masqué »
    /// opens the file's window in front; the script goes on in its own.
    ShowFile {
        path: std::path::PathBuf,
    },
    /// Adjust Window.
    Adjust(Adjust),
    /// Arrange All Windows, its option (`fmstore::scripts::ARRANGE_*`).
    Arrange(u16),
    /// Scroll Window, its option (`fmstore::scripts::SCROLL_*`).
    Scroll(u16),
    /// A data file step wants to write outside the database file's
    /// folder: [`Answer::Continue`] lets it ([`Host::file_confirm`]).
    ConfirmFile {
        path: String,
    },
    /// Insert from URL's request runs in the background
    /// ([`Host::background_requests`]): answer [`Answer::Continue`] once
    /// [`Engine::fetch_done`] (earlier blocks until it is), the step then
    /// takes the response.
    Fetch {
        url: String,
    },
    /// Close PDF / Print PDF: the PDF document a script built.
    /// `path` is where to save it (`None`: ask), `print` to print it.
    PdfDocument {
        path: Option<String>,
        data: Vec<u8>,
        print: bool,
    },
    /// The Open Menu Item steps (SCR-20) and the Spelling steps (SCR-12):
    /// the dialog of the same name, as its menu command opens it.
    Dialog(AppDialog),
    /// Close Popover (SCR-24 §2.3): the open popover closes; none open,
    /// nothing happens.
    ClosePopover,
}

/// FileMaker dialogs a script step opens that BaseCraft has (SCR-20 §2.1:
/// « each step opens the dialog or window of the same name, as the menu
/// command does »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppDialog {
    ScriptWorkspace,
    Preferences,
    FindReplace,
    /// Open Edit Saved Finds (step 149, FND-08).
    EditSavedFinds,
    /// Open Manage Database (38).
    ManageDatabase,
    /// Open Manage Value Lists (112).
    ManageValueLists,
    /// Open File Options (114).
    FileOptions,
    /// Open Manage Data Sources (140).
    ManageDataSources,
    /// Open Manage Layouts (151).
    ManageLayouts,
    /// Open Manage Containers (156).
    ManageContainers,
    /// Open Manage Themes (165).
    ManageThemes,
    /// Open Favorites (183): the Launch Center's Favorites.
    Favorites,
    /// Open Starter Solution (184): the Launch Center's Create tab.
    StarterSolution,
    /// Select Dictionaries (108).
    SelectDictionaries,
    /// Edit User Dictionary (109).
    UserDictionary,
    /// Spelling Options (107): File Options › Spelling (LOC-03 §2.1: the
    /// spelling options live there).
    SpellingOptions,
    /// Correct Word (106): the spelling dialog on the word of the field
    /// being edited.
    CorrectWord,
    /// Check Record (19): the spelling dialog on the current record.
    CheckRecord,
    /// Check Found Set (20): the spelling dialog on the found set.
    CheckFoundSet,
    /// Check Selection (18): the spelling dialog on characters `start ..
    /// start + len` (from 0) of `field` in record `record` (an index of
    /// table `table`'s records).
    CheckSelection {
        table: u32,
        record: usize,
        field: u32,
        start: usize,
        len: usize,
    },
}

/// A file or folder seen by [`Host::file_stat`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStat {
    pub folder: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adjust {
    ResizeToFit,
    Maximize,
    Minimize,
    Restore,
    Hide,
}

/// Why a run stopped before its end.
#[derive(Debug, Clone, PartialEq)]
pub enum Suspend {
    /// Show Custom Dialog or a confirmation: answer with [`Answer::Dialog`].
    Dialog(Dialog),
    /// Pause/Resume Script, or a mode entered with "Pause": answer with
    /// [`Answer::Continue`] or [`Answer::Cancel`]. The duration (seconds)
    /// when the pause ends by itself.
    Pause(Option<f64>),
    /// The debugger stopped before a step (a breakpoint, or stepping):
    /// [`Run::current`] is the step; answer with [`Answer::Continue`]
    /// after choosing how to go on ([`Run::set_stepping`]), or
    /// [`Answer::Cancel`] to halt.
    Breakpoint,
    /// The application has to do something: see [`UiRequest`].
    Ui(UiRequest),
    /// The run went through [`BUSY_STEPS`] steps without stopping: the
    /// application looks at its keys (Esc halts a script that allows user
    /// abort), then answers [`Answer::Continue`], or [`Answer::Cancel`] to
    /// halt (error 1).
    Busy,
}

/// Steps a run goes through before it lets the application look at the
/// keyboard ([`Suspend::Busy`]).
pub const BUSY_STEPS: u32 = 20_000;

/// How the debugger goes on from a [`Suspend::Breakpoint`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stepping {
    /// Run to the next breakpoint.
    #[default]
    Run,
    /// Step: the next step of this script or its callers.
    Over,
    /// Step Into: the next step, also inside a performed script.
    Into,
    /// Step Out: the next step of a calling script.
    Out,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Suspended(Suspend),
    Finished(Outcome),
}

/// The user's reply to a [`Suspend`].
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// First call of [`Run::resume`], nothing to answer.
    Start,
    Dialog(DialogAnswer),
    Continue,
    Cancel,
    /// [`Ask::Replace`] agreed to, with what the user chose.
    Replace(ReplaceChoice),
    /// A value for a [`UiRequest`] (index value, folder path).
    Text(String),
    /// A [`UiRequest`] that failed: the step's error.
    Error(u32),
}

/// What a suspended step does with the answer.
#[derive(Debug, Clone)]
enum Pending {
    /// Show Custom Dialog: input fields and whether each button commits.
    Dialog {
        inputs: Vec<Target>,
        commits: [bool; 3],
        /// The step's number (1 to 3) of each button shown.
        numbers: [u8; 3],
    },
    /// Delete Record's confirmation (button 1 deletes).
    DeleteRecord,
    /// [`Engine::confirm`]'s: button 1 runs the step again.
    Confirm,
    /// Change Password's dialog (button 1 changes it, SEC-01 v1.4 L27):
    /// the step's passwords, used when the answer has no inputs.
    ChangePassword {
        old: String,
        new: String,
    },
    /// Re-Login's login dialog (button 1 logs in, 3 as guest).
    Relogin,
    /// An error alert of [`Run::alerts`]: button 1 goes on.
    Alert,
    /// Delete All Records / Truncate Table confirmation (button 1 deletes).
    Delete {
        table: u32,
        records: Vec<usize>,
        /// The related records too ([`Engine::delete_records`]).
        cascade: bool,
    },
    /// Delete Portal Row's: record `.1` of table `.0`.
    DeleteRow(u32, usize),
    Pause,
    /// [`Suspend::Busy`]: nothing to finish, the run goes on.
    Busy,
    /// Stopped by the debugger before the current step.
    Break,
    /// A [`UiRequest`]: what to do with the answer.
    Ui(UiPending),
}

#[derive(Debug, Clone)]
enum UiPending {
    /// Nothing: Cancel is error 1.
    Done,
    /// Run the step again (Insert from URL, its response ready).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Rerun,
    /// Store the text in a variable (Get Folder Path).
    Variable(String, i64),
    /// Insert the text into a field (Insert from Index).
    Insert(FieldRef, bool),
    /// The last window closed: the script stops.
    Halt,
    /// The user agreed to a write outside the file's folder: run the
    /// step again.
    Retry(String),
}

/// A script's steps and their block links, shared by its calls.
struct Code {
    steps: Vec<Step>,
    links: Links,
}

impl Code {
    fn new(steps: Vec<Step>) -> Rc<Code> {
        Rc::new(Code {
            links: Links::new(&steps),
            steps,
        })
    }
}

impl callstack::Steps for Code {
    fn count(&self) -> usize {
        self.steps.len()
    }
    fn code(&self, i: usize) -> u16 {
        self.steps[i].id
    }
    fn enabled(&self, i: usize) -> bool {
        self.steps[i].enabled
    }
    fn target(&self, i: usize) -> Option<usize> {
        self.links.target(i)
    }
}

/// The engine's own data for one call on the run's stack
/// ([`callstack::Frame`]: script id, 0 for a button's step; name,
/// parameter, result, `$` variables; `pc` the step about to run).
struct Body {
    code: Rc<Code>,
    /// A script or a triggered script.
    kind: triggers::Kind,
    /// Pre triggers of the current step still to run (`None`: not
    /// looked at yet).
    pres: Option<Vec<(u16, Option<u64>)>>,
    /// The panels the current step brings to the front: (control, panel).
    panels: Vec<(u64, u64)>,
    /// The current step leaves the active field (OnObjectExit is one of
    /// its pre triggers).
    leaves: bool,
    /// The window as it was when OnRecordCommit's script ran without the
    /// field left: the step itself finds it again.
    left: Option<Window>,
    /// The trigger the script runs for.
    fired: Option<triggers::Fired>,
    /// The layout when the call started (Go to Layout [original layout]).
    original_layout: u32,
    /// The caller's revert on error, back when this call returns (REC-07
    /// §2.4: on at the start of every script).
    caller_revert_on_error: bool,
    /// A file trigger's script (APP-02): the error state it put aside,
    /// back when it returns ([`callstack::Session::restore`]).
    saved: Option<callstack::Saved>,
}

/// One script call.
type Frame = callstack::Frame<Value, Body>;

/// A call with no steps: the context of a calculation outside a script
/// (Data Viewer, a trigger's parameter).
fn bare_frame(layout: u32) -> Frame {
    let body = Body {
        code: Code::new(Vec::new()),
        kind: Default::default(),
        pres: None,
        panels: Vec::new(),
        leaves: false,
        left: None,
        fired: None,
        original_layout: layout,
        caller_revert_on_error: true,
        saved: None,
    };
    Frame::new(0, Rc::from(""), body, Value::empty())
}

/// A script run in progress ([`Engine::start`]).
pub struct Run {
    stack: Stack<Value, Body>,
    /// The steps of the scripts called, shared by their calls (SCR-02 §4).
    codes: BTreeMap<u32, Rc<Code>>,
    pending: Option<Pending>,
    result: Value,
    halted: bool,
    /// Error before anything ran (script missing).
    early: Option<u32>,
    /// Which run of the engine it is ([`Transaction::run`]).
    id: u32,
    /// [`Engine::revert_on_error`] of the paused run it was started in,
    /// back when it ends.
    outer_revert_on_error: bool,
    /// Debugger: breakpoints (script id, step index); how it goes on and
    /// the stack depth when it last stopped; `resumed` lets the step it
    /// stopped on run.
    pub breakpoints: std::collections::BTreeSet<(u32, usize)>,
    stepping: Option<(Stepping, usize)>,
    resumed: bool,
    /// Debugger: « Suspendre en cas d'erreur » (SCR-02 v1.1 §2.6): a
    /// failing step stops the run before the next one.
    pub pause_on_error: bool,
    /// The window before the running step, for its post triggers.
    seen: Option<triggers::Seen>,
    /// [`Host::error_alerts`] of the step that just ended, still to show.
    alerts: std::collections::VecDeque<Dialog>,
}

/// One level of a run's call stack ([`Run::stack`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub script: u32,
    pub name: String,
    /// Index of the step about to run (or running).
    pub step: usize,
}

impl Run {
    fn new(frames: Vec<Frame>) -> Run {
        Run {
            stack: Stack { frames },
            codes: BTreeMap::new(),
            pending: None,
            result: Value::empty(),
            halted: false,
            early: None,
            id: 0,
            outer_revert_on_error: true,
            breakpoints: Default::default(),
            stepping: None,
            resumed: false,
            pause_on_error: false,
            alerts: Default::default(),
            seen: None,
        }
    }

    /// Runs until the end or the next suspension. `answer` replies to the
    /// previous [`Status::Suspended`] ([`Answer::Start`] the first time).
    pub fn resume(&mut self, e: &mut Engine, host: &mut dyn Host, answer: Answer) -> Status {
        if let Some(code) = self.early.take() {
            e.session.last_error = code as u16;
        }
        e.elevate(self, host);
        // Layout privileges are the user's, not the script's.
        let through = host.db().access.layout.take();
        // The app may have moved to another record while the run waited.
        e.leave_open(host);
        e.take_globals(host.db());
        e.publish_globals(host);
        let pending = self.pending.take();
        match e.reverted.remove(&self.id) {
            // Another run reverted this one's block while it waited: on
            // after its end, as after a sub-script that did (REC-07 §2.7).
            Some(level) if !matches!(answer, Answer::Cancel) => {
                self.seen = None;
                e.after_revert(self, (self.id, level));
            }
            _ => {
                if let Some(p) = pending {
                    e.answer(self, host, p, answer);
                }
            }
        }
        let st = e.drive(self, host);
        // Between two runs the account's own privileges hold.
        host.db().access.elevated = false;
        host.db().access.layout = through;
        let at = Engine::place(host);
        e.left.insert(host.window().id, at);
        st
    }

    /// The file closes: the run ends where it waits, whatever it waits for,
    /// and the block it left open is reverted (REC-07 v1.2 §2.7).
    pub fn stop(&mut self, e: &mut Engine, host: &mut dyn Host) {
        self.alerts.clear();
        self.seen = None;
        self.pending = Some(Pending::Break);
        self.resume(e, host, Answer::Cancel);
    }

    /// Runs to the end, answering dialogs with [`Host::dialog`] and
    /// continuing pauses.
    pub fn finish(mut self, e: &mut Engine, host: &mut dyn Host) -> Outcome {
        let mut answer = Answer::Start;
        loop {
            match self.resume(e, host, answer) {
                Status::Finished(o) => return o,
                Status::Suspended(Suspend::Dialog(d)) => answer = Answer::Dialog(host.dialog(&d)),
                Status::Suspended(Suspend::Pause(_) | Suspend::Breakpoint | Suspend::Busy) => {
                    answer = Answer::Continue
                }
                Status::Suspended(Suspend::Ui(r)) => {
                    host.db().access.elevated = self.elevates(e, &r);
                    answer = host.ui(&r);
                    host.db().access.elevated = false;
                }
            }
        }
    }

    /// LAY-02 v1.14 §2.5 « Quitter le script actif »: a button clicked
    /// while this run is paused (Pause/Resume Script) ends the paused
    /// script as Exit Script would; its caller, if any, goes on after its
    /// Perform Script when the run is resumed. `false` when not paused.
    pub fn exit_paused(&mut self, e: &mut Engine, host: &mut dyn Host) -> bool {
        if !matches!(self.pending, Some(Pending::Pause)) {
            return false;
        }
        self.pending = None;
        e.ret(self, host, None, false);
        true
    }

    /// Whether the host does what `r` asks with [Full Access]: the waiting
    /// step is a full-access script's (CAL-30 §2.3). The host sets
    /// [`engine::Access::elevated`] while it does it, and no longer. Not
    /// for a dialog, which stays open for the user.
    pub fn elevates(&self, e: &Engine, r: &UiRequest) -> bool {
        !matches!(r, UiRequest::Dialog(_))
            && (self.stack.frames.last()).is_some_and(|f| e.full_access.contains(&f.script))
    }

    /// Whether a script of this run is in progress for event `ev` of
    /// `object` on layout `layout`.
    pub fn runs_for(&self, ev: u16, object: Option<u64>, layout: u32) -> bool {
        let by = Some(triggers::fired_on((ev, object), layout));
        self.stack.frames.iter().any(|f| f.body.fired == by)
    }

    /// Whether the run is waiting for an answer.
    pub fn is_suspended(&self) -> bool {
        self.pending.is_some()
    }

    /// Debugger on: the run stops before its next step (the first one of
    /// a new run), then as [`Run::set_stepping`] says. Off: it ignores
    /// breakpoints and runs to the end.
    pub fn set_debug(&mut self, on: bool) {
        self.stepping = on.then_some((Stepping::Into, 0));
    }

    /// Whether the debugger is on for this run.
    pub fn debugging(&self) -> bool {
        self.stepping.is_some()
    }

    /// How to go on after a [`Suspend::Breakpoint`] (debugger on).
    pub fn set_stepping(&mut self, s: Stepping) {
        self.stepping = Some((s, self.stack.depth()));
    }

    /// Set Next Step (SCR-02 v1.1 §2.6): while stopped in the debugger,
    /// step `step` of the innermost script becomes the current one; the
    /// steps in between do not run. `false` when not stopped or out of
    /// range.
    pub fn set_next_step(&mut self, step: usize) -> bool {
        if !matches!(self.pending, Some(Pending::Break)) {
            return false;
        }
        match self.stack.top_mut() {
            Some(top) if step < top.body.code.steps.len() => {
                top.pc = step;
                top.body.pres = None;
                true
            }
            _ => false,
        }
    }

    /// The call stack, outermost first.
    pub fn stack(&self) -> Vec<Level> {
        self.stack
            .frames
            .iter()
            .map(|c| Level {
                script: c.script,
                name: c.name.to_string(),
                step: c.pc,
            })
            .collect()
    }

    /// (script id, step index) about to run.
    pub fn current(&self) -> Option<(u32, usize)> {
        self.stack.top().map(|c| (c.script, c.pc))
    }

    /// `$local` variables of the innermost call: (name, repetition, value).
    pub fn locals(&self) -> Vec<(String, usize, Value)> {
        let mut v: Vec<_> = self
            .stack
            .top()
            .map(|c| {
                c.locals
                    .iter()
                    .map(|((n, r), x)| (n.clone(), *r as usize, x.clone()))
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        v
    }

    /// Whether the debugger stops before the step at the top of the stack.
    fn should_break(&self) -> bool {
        let (Some(c), Some((mode, d))) = (self.stack.top(), self.stepping) else {
            return false;
        };
        let depth = self.stack.depth();
        self.breakpoints.contains(&(c.script, c.pc))
            || match mode {
                Stepping::Into => true,
                Stepping::Over => depth <= d,
                Stepping::Out => depth < d,
                Stepping::Run => false,
            }
    }
}

/// The trigger that started a script, for `Get ( Trigger… )`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TriggerInfo {
    pub keystroke: String,
    pub modifier_keys: u32,
    pub current_panel: String,
    pub target_panel: String,
    pub external_event: String,
}

/// Result of a script run.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// Exit Script result (`Get ( ScriptResult )` for the caller).
    pub result: Value,
    /// `Get ( LastError )` after the last step.
    pub last_error: u32,
    /// Stopped by Halt Script or by cancelling an error.
    pub halted: bool,
}

type Vars = callstack::Vars<Value>;

/// A record being edited: table, index and values before the first change
/// (`None` for a new record), for Revert Record.
type Opened = (u32, usize, Option<engine::Record>);

pub struct Engine {
    pub scripts: Vec<Script>,
    /// `$$` variables (kept between runs), `Get ( LastError )`, error
    /// capture and Allow User Abort (`fmstore::runtime::callstack`).
    pub session: Session<Value>,
    last_choice: usize,
    /// The records being edited, the last one written to last. A record
    /// and the related ones Set Field reaches from it are open together,
    /// committed and reverted together (🔸 no spec for several).
    open: Vec<Opened>,
    /// The records Delete Portal Row took out, with the related ones
    /// deleted with them, by the window whose edit it is part of: Revert
    /// Record brings them back, as they were before the edit.
    removed: Vec<(u32, u32, engine::Record)>,
    /// Fields written in the open record (table, record, field), even
    /// with the value they had (`Get ( ModifiedFields )`, CAL-33 v1.2).
    written: Vec<(u32, usize, u32)>,
    /// REC-07 §2.5: the window holding each open record (record index).
    locks: Locks,
    /// Trigger information of the run (`Get ( TriggerKeystroke )`…), set
    /// by the host before [`Engine::start`].
    pub trigger: TriggerInfo,
    /// `Get ( LastErrorLocation )`: script, step and line of the last error.
    last_error_location: String,
    /// Windows behind the host's current one (New Window, Select Window),
    /// the most recently active last.
    pub windows: Vec<Window>,
    /// Install OnTimer Script: script, parameter calculation (evaluated
    /// when the timer fires) and interval in seconds. The host runs it.
    pub timer: Option<Timer>,
    /// Set Layout Object Animation (`Get ( ScriptAnimationState )`).
    animation: bool,
    /// Record committed or left last (Insert from Last Visited).
    last_visited: Option<(u32, usize)>,
    /// APP-04: the field-editing undo history, shared with the app's
    /// Browse mode (Undo/Redo, step 45).
    pub edits: FieldHistory,
    /// Text of the last Cut, Copy, Copy Record (also given to
    /// [`Host::set_clipboard`]); Paste uses it when the host has none.
    pub clipboard: Option<String>,
    /// The text [`Self::clipboard`] holds for a container that was copied:
    /// its file's name, not to be pasted over another container's file.
    container_copied: Option<String>,
    /// Open Transaction: the records as they were before it.
    transaction: Option<Transaction>,
    /// Runs started so far ([`Run::id`]).
    runs: u32,
    /// The paused runs whose block another run reverted, and the call
    /// level that opened it: each goes on after its block.
    // ponytail: a run started in the block by a button, paused in its turn
    // while a third one reverts it, goes on; end it too if that matters.
    reverted: BTreeMap<u32, usize>,
    /// Set Revert Transaction on Error: on at the start of every script,
    /// the caller's again when it returns (REC-07 §2.4, X12).
    revert_on_error: bool,
    /// The scripts run with full access privileges (SCR-01 `F1`): inside
    /// one, CurrentPrivilegeSetName is [Full Access] (CAL-30 §2.3).
    pub full_access: std::collections::BTreeSet<u32>,
    /// Revert Transaction's custom error message (`Get ( LastErrorDetail )`).
    error_detail: String,
    /// Insert Text is running in a block that skips data entry validation:
    /// « always » ranges wait for the commit (REC-07 v1.3 §2.10, X45).
    entry_skip: bool,
    /// The user agreed to the step about to run ([`Self::confirm`]).
    confirmed: bool,
    /// What the user chose in Replace Field Contents' dialog.
    chosen: Option<ReplaceChoice>,
    /// The `$$` variables steps set, not yet in `Database::windows` where
    /// calculation fields read them.
    unpublished: Vec<(String, i64)>,
    /// `Get ( LastErrorDetail )` a step sets for itself (Insert from URL,
    /// Execute FileMaker Data API); taken when the step ends.
    step_detail: String,
    /// The current step's own error alert, in French ([`Host::error_alerts`]).
    step_alert: Option<String>,
    /// The events of the Revert Record step that just ended.
    reverted_events: Vec<triggers::Ev>,
    /// Open data files, the PDF being built, persistent data.
    pub more: datafiles::State,
    /// Insert from URL's request running in the background.
    fetch: net::Fetch,
    /// `open` is the app's record ([`HostInfo::record_open`]), and the
    /// record it is when that record is new.
    host_open: bool,
    host_new: Option<(u32, usize)>,
    /// The table and record id each window was on when a run last gave it
    /// back to the app ([`Engine::leave_open`]).
    left: BTreeMap<u32, Option<(u32, u32)>>,
    /// SCH-08: `Get ( CustomMenuSetName )` of each menu set id, from
    /// `fmstore::menus::custom_menu_set_name` at load.
    pub menu_sets: BTreeMap<u32, String>,
    /// SCH-08 v1.1 §2.4: the file's default set, used by layouts with
    /// set 0 (`fmstore::menus::read_default_set`).
    /// Install Menu Set may replace it until the file closes.
    pub default_menu_set: u32,
    /// Allow Formatting Bar (SCR-21 §2.4): `false` once a script turned
    /// it off; the app then hides View › Formatting Bar.
    pub allow_formatting_bar: bool,
    /// The `$` variables of [`Engine::evaluate`] (the Data Viewer).
    viewer: Vars,
}

/// Install OnTimer Script.
#[derive(Debug, Clone, PartialEq)]
pub struct Timer {
    pub script: u32,
    pub parameter: Option<Calc>,
    pub interval: f64,
}

/// An open transaction (REC-07): each table's records before it, and the
/// call level of the script that opened it (0 until the step ends). Serial numbers, record ids and globals are not
/// in it: a revert keeps them (X02, X13).
// ponytail: the change set is the records as they were, not fmstore's undo
// log (`fmstore::transactions::Transaction` writes file bytes; the engine
// holds its records in memory). They are shared until a table is written,
// which copies that table once per transaction.
struct Transaction {
    /// The window it was opened in.
    window: u32,
    records: Vec<(u32, engine::Tracked<Vec<engine::Record>>)>,
    /// [`Database::visited`] before it.
    visited: BTreeMap<u32, u32>,
    level: usize,
    /// The run that opened it ([`Run::id`]). One started by a button while
    /// it is paused works in the block as a sub-script does (🔸), and does
    /// not end it by ending.
    run: u32,
    /// Open Transaction's "Skip auto-enter options" (`0x1000`) and "Skip
    /// data entry validation" (`0x100`).
    skip_auto: bool,
    skip_validation: bool,
    /// (table, record, field) put in by Insert Text, which counts as data
    /// entry: checked with the data-entry rules at commit (v1.3 §2.10).
    entered: Vec<(u32, usize, u32)>,
    /// The records (window, table, id) created, changed or deleted in the
    /// block and no longer in [`Engine::open`], and whether the block made
    /// them: open until it ends, for `Get ( RecordOpenState )` and
    /// `Get ( RecordOpenCount )`.
    touched: BTreeMap<(u32, u32, u32), bool>,
    /// How many times each window entered Find mode in the block: its
    /// request counts as an open record, after the find too.
    finds: BTreeMap<u32, usize>,
}

enum Flow {
    Next,
    /// Revert Transaction (the run and call level of the script that opened
    /// the block, the custom error code or 0): on after that script's
    /// Commit Transaction.
    Reverted((u32, usize), u32),
    Jump(usize),
    Exit(Value),
    Halt,
    /// Perform Script: script index and parameter.
    Call(usize, Value),
    /// Wait for the user.
    Suspend(Suspend, Pending),
}

/// The jump targets of a step list's block steps (SCR-10 §2.2), from
/// `fmp12::scripts_save::branch_targets` (`fmstore::scripts::link_branches`).
struct Links(Vec<u16>);

impl Links {
    fn new(steps: &[Step]) -> Links {
        Links(fmp12::scripts_save::branch_targets(steps))
    }

    /// Where block step `i` points; `None` in an unclosed block.
    fn target(&self, i: usize) -> Option<usize> {
        self.0
            .get(i)
            .filter(|&&t| t != fmp12::scripts_save::UNLINKED)
            .map(|&t| usize::from(t))
    }

    /// The End Loop of the innermost loop around step `i`.
    fn end_loop(&self, steps: &[Step], i: usize) -> Option<usize> {
        (0..i)
            .rev()
            .filter(|&j| steps[j].enabled && steps[j].id == id::LOOP)
            .filter_map(|j| self.target(j))
            .find(|&e| e > i)
    }
}

/// (table occurrence, base table) of a layout.
pub(crate) fn layout_table(db: &Database, layout: u32) -> Option<(u32, &engine::Table)> {
    let l = db.layouts.iter().find(|l| l.id == layout)?;
    let to = (l.table_occurrence & 0xFFF) as u32;
    Some((to, db.table_of(to)?))
}

/// Layout `id` with what it holds; `None` where the account has no access
/// to it: Go to Layout enters it all the same (FileMaker 26), but nothing
/// of it is seen.
fn seen_layout(db: &Database, id: u32) -> Option<&fmp12::layouts::Layout> {
    let l = db.layouts.iter().find(|l| l.id == id)?;
    layout_seen(db, id).then_some(l)
}

/// Whether the account has access to layout `id`.
fn layout_seen(db: &Database, id: u32) -> bool {
    db.layout_access(id) != fmp12::security::NO_ACCESS
}

/// Calculation environment of a step: the frame's locals, the engine's
/// globals and the `Get` flags only a script knows.
struct ScriptEnv<'a> {
    locals: &'a mut Vars,
    globals: &'a mut Vars,
    flags: HashMap<&'static str, Value>,
    seen: hostfns::Seen<'a>,
    /// SCH-05: the files Open File opened through a data source, after
    /// this one in `DatabaseNames`.
    sources: &'a [(u32, std::path::PathBuf)],
}

impl engine::Env for ScriptEnv<'_> {
    fn variable(&mut self, name: &str, repetition: usize) -> Value {
        // One a calculation field set in this very evaluation.
        let set = &self.seen.db.windows.set;
        (name
            .starts_with("$$")
            .then(|| set.get(name, repetition))
            .flatten())
        .or_else(|| {
            callstack::variable(self.globals, Some(self.locals), name, repetition as i64).cloned()
        })
        .unwrap_or_else(Value::empty)
    }
    fn set_variable(&mut self, name: &str, repetition: usize, value: Value) {
        if name.starts_with("$$") {
            // The calculation fields read after it see it.
            (self.seen.db.windows.set).set(name, repetition, value.clone());
        }
        let (g, l) = (&mut *self.globals, Some(&mut *self.locals));
        callstack::set_variable(g, l, name, repetition as i64, value);
    }
    fn get(&mut self, flag: &str) -> Option<Value> {
        // CAL-31 v1.1: the free bytes of the file's drive, read when asked.
        if flag.eq_ignore_ascii_case("SystemStorageAvailable") {
            let file = &self.seen.window.host.file_path;
            return Some(calc::functions::storage_available(file));
        }
        host_gets::get(&mut self.seen, flag)
            .or_else(|| host_gets::window_flag(&self.seen, flag))
            .or_else(|| self.flags.get(flag.to_lowercase().as_str()).cloned())
    }
    fn host_function(
        &mut self,
        name: &str,
        args: &[Value],
    ) -> Option<Result<Value, calc::EvalError>> {
        if name == "DatabaseNames" && !self.sources.is_empty() {
            let file = Some(self.seen.window.host.file_name.clone());
            let names: Vec<String> = file
                .filter(|f| !f.is_empty())
                .into_iter()
                .chain(self.sources.iter().map(|(_, p)| {
                    p.file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default()
                }))
                .collect();
            return Some(Ok(Value::text(names.join("\r"))));
        }
        self.seen.call(name, args, self.globals).map(Ok)
    }
}

/// Whether a field object showing `count` repetitions (field 8.3) from
/// `first` (8.2.3) shows repetition `r` (SCR-11 v1.3 §2.2).
fn object_shows(first: u64, count: u64, r: u16) -> bool {
    let first = u16::try_from(first.max(1)).unwrap_or(1);
    let count = shown_repetitions(count).0;
    navsteps::shown_repetition(Some(r), first, count).is_some()
}

/// The (first repetition, repetitions shown) of each object of the
/// current layout that shows field `field` of occurrence `to`.
fn field_objects(host: &mut dyn Host, to: u32, field: u32) -> Vec<(u64, u64)> {
    let layout = host.window().layout;
    let db = host.db();
    let Some(l) = seen_layout(db, layout) else {
        return vec![];
    };
    l.objects
        .iter()
        .filter_map(|o| Some((o.field?, o.repetitions)))
        .filter(|((t, f, _), _)| (t & 0xFFF) as u32 == to && *f as u32 == field)
        .map(|((_, _, first), n)| (first, n))
        .collect()
}

/// The name of the first object of the current layout that shows `f`.
pub(crate) fn field_object(host: &mut dyn Host, f: FieldRef) -> Option<String> {
    let layout = host.window().layout;
    let l = seen_layout(host.db(), layout)?;
    let shows = |(t, x, _): (u64, u64, u64)| (t & 0xFFF) as u32 == f.to && x as u32 == f.field;
    let o = l.objects.iter().find(|o| o.field.is_some_and(shows))?;
    Some(o.name.clone())
}

/// Whether field `f` is neither active nor shown by an object of the
/// layout: the insert steps give 102 and write nothing (SCR-13 v1.2 V13;
/// v1.3 §2.4, Insert from URL and Insert from Last Visited).
fn off_layout(host: &mut dyn Host, f: FieldRef) -> bool {
    host.window().field != Some(f) && field_objects(host, f.to, f.field).is_empty()
}

/// SCH-03 v1.4 §2.8 (O53, O55): a step that acts as data entry (Insert…,
/// 🔸 Cut, Paste, Clear) does not change a field with « Prohibit
/// modification »: 201, nothing written, the record not opened. In Find
/// mode the step writes the request.
pub(crate) fn may_enter(host: &mut dyn Host, f: FieldRef) -> Result<(), u32> {
    let find = host.window().mode == Mode::Find;
    let db = host.db();
    let refused = |t: &engine::Table| db.entry_prohibited(t.id, f.field);
    if !find && db.table_of(f.to).is_some_and(refused) {
        return Err(engine::FIELD_DENIED);
    }
    Ok(())
}

/// [`may_enter`] for the steps that need the field on the layout first
/// (102).
pub(crate) fn may_insert(host: &mut dyn Host, f: FieldRef) -> Result<(), u32> {
    if off_layout(host, f) {
        return Err(error::FIELD_MISSING);
    }
    may_enter(host, f)
}

/// Whether `f` is a container field.
pub(crate) fn is_container(host: &mut dyn Host, f: FieldRef) -> bool {
    let t = host.db().table_of(f.to);
    t.and_then(|t| t.field(f.field))
        .is_some_and(|x| x.data_type == fmp12::schema::DataType::Container)
}

/// The field Insert Picture, File, PDF and Audio/Video fill, checked before
/// the file is asked for: the step's own, on the layout (102), else the
/// active one; a container (3, SCR-24 §2.4) that data entry may change.
pub(crate) fn file_target(host: &mut dyn Host, s: &Step) -> Result<FieldRef, u32> {
    let active = host.window().field;
    let f = s.inline_field().or(active).ok_or(error::UNAVAILABLE)?;
    if off_layout(host, f) {
        return Err(error::FIELD_MISSING);
    }
    if !is_container(host, f) {
        return Err(error::UNAVAILABLE);
    }
    may_enter(host, f)?;
    Ok(f)
}

/// FileMaker 26: a sort by a field the account has no access to is 204 and
/// changes nothing.
fn may_sort(db: &Database, keys: impl IntoIterator<Item = FieldRef>) -> Result<(), u32> {
    let denied = |f: FieldRef| {
        db.table_of(f.to)
            // Another file's table: that file's rights, not seen yet.
            .filter(|t| fmp12::graph::external_source(t.id).is_none())
            .is_some_and(|t| db.field_access(t.id, f.field) == fmp12::security::NO_ACCESS)
    };
    if keys.into_iter().any(denied) {
        return Err(error::SORT_DENIED);
    }
    Ok(())
}

/// FileMaker's Get ( LastErrorLocation ), and Get ( LastErrorDetail ) of a
/// transaction that fails or reverts: script ¶ step ¶ line (REC-07 v1.3).
fn location(f: &Frame, s: &Step) -> String {
    // In the interface's language (REC-07 X32, X36: French names in the
    // French application).
    let name = french()
        .then(|| text::step_name_fr(s.id))
        .flatten()
        .or_else(|| s.name());
    format!("{}\r{}\r{}", f.name, name.unwrap_or_default(), f.pc + 1)
}

/// Whether this thread's interface is in French (`fmstore::english`).
pub(crate) fn french() -> bool {
    fmstore::english::shown("Fichier") == "Fichier"
}

/// The number a step's calculation gives (CAL-02 §2.3): in the file's
/// formats, a text's digits too; `None` for one without any.
pub(crate) fn number(db: &Database, v: &Value) -> Option<f64> {
    let _scope = calc::value::LocaleScope::enter(engine::format::elements(&db.locale));
    v.to_num().map(|n| n.to_f64())
}

fn num(n: usize) -> Value {
    Value::int(n as i64)
}

/// The first step that keeps a script from being saved: one that closes or
/// continues a block which is not the innermost open one (SCR-10 §2.4, C07:
/// the End Loop over an open If), a nested or unbalanced Open Transaction
/// (REC-07 §2.1, X14); else the innermost block left open.
pub fn invalid_step(steps: &[Step]) -> Option<usize> {
    use steps::sid::{COMMIT_TRANSACTION, OPEN_TRANSACTION};
    let mut open: Vec<(u16, usize)> = Vec::new();
    for (i, s) in steps.iter().enumerate() {
        let opener = match s.id {
            id::ELSE_IF | id::ELSE | id::END_IF => id::IF,
            id::END_LOOP => id::LOOP,
            COMMIT_TRANSACTION => OPEN_TRANSACTION,
            id::IF | id::LOOP | OPEN_TRANSACTION => {
                if s.id == OPEN_TRANSACTION && open.iter().any(|o| o.0 == OPEN_TRANSACTION) {
                    return Some(i);
                }
                open.push((s.id, i));
                continue;
            }
            _ => continue,
        };
        if open.last().map(|o| o.0) != Some(opener) {
            return Some(i);
        }
        if !matches!(s.id, id::ELSE_IF | id::ELSE) {
            open.pop();
        }
    }
    open.pop().map(|o| o.1)
}

impl Engine {
    pub fn new(scripts: Vec<Script>) -> Engine {
        Engine {
            scripts,
            session: Session::default(),
            last_choice: 0,
            open: Vec::new(),
            removed: Vec::new(),
            written: Vec::new(),
            locks: Locks::default(),
            trigger: TriggerInfo::default(),
            last_error_location: String::new(),
            windows: Vec::new(),
            timer: None,
            animation: true,
            last_visited: None,
            edits: FieldHistory::default(),
            clipboard: None,
            container_copied: None,
            transaction: None,
            runs: 0,
            reverted: BTreeMap::new(),
            revert_on_error: true,
            error_detail: String::new(),
            entry_skip: false,
            confirmed: false,
            chosen: None,
            unpublished: Vec::new(),
            step_detail: String::new(),
            step_alert: None,
            reverted_events: Vec::new(),
            full_access: Default::default(),
            more: Default::default(),
            fetch: Default::default(),
            host_open: false,
            host_new: None,
            left: BTreeMap::new(),
            menu_sets: BTreeMap::new(),
            default_menu_set: fmstore::menus::STANDARD_SET,
            allow_formatting_bar: true,
            viewer: Vars::new(),
        }
    }

    /// The table and id of the window's current record.
    fn place(host: &mut dyn Host) -> Option<(u32, u32)> {
        let (table, _, r) = Self::context(host);
        let r = host.db().table(table)?.records.get(r?)?;
        Some((table, r.id))
    }

    /// The records a run left open in this window were committed when the
    /// app went to another record: they are open no more.
    fn leave_open(&mut self, host: &mut dyn Host) {
        let me = host.window().id;
        let now = Self::place(host);
        if self.left.get(&me).is_some_and(|was| *was != now) {
            self.host_committed(host.db(), me, &[]);
        }
    }

    /// The app committed what is open in window `me`; `own` are the records
    /// it edited itself, whose modification it counts. Whether a script
    /// had left records open.
    pub fn host_committed(&mut self, db: &mut Database, me: u32, own: &[(u32, usize)]) -> bool {
        let open = self.opened(me);
        for o in &open {
            if o.2.is_none() || !own.contains(&(o.0, o.1)) {
                self.settle(db, me, o);
            }
        }
        self.close_open(me);
        self.host_open = false;
        self.host_new = None;
        !open.is_empty()
    }

    /// Record `r` of `table`, which the app made and nobody typed in, is
    /// open in the front window: the run's steps commit or revert it as
    /// one New Record made (SCR-14 §2.2, state 1).
    pub fn lend_new(&mut self, host: &mut dyn Host, table: u32, r: usize) {
        self.leave_open(host);
        self.open.push((table, r, None));
        let _ = self.lock(host, table, r);
        let at = Self::place(host);
        self.left.insert(host.window().id, at);
    }

    /// The record of [`Self::lend_new`] goes back to the app; false when a
    /// step committed it.
    pub fn take_new(&mut self, table: u32, r: usize) -> bool {
        let open = self.is_open(table, r);
        if let Some(w) = self.locks.holder(table, r as u32) {
            self.close_record(w, table, r);
        }
        open
    }

    /// The records this file's scripts have open, new ones aside: table,
    /// index.
    pub fn open_records(&self) -> impl Iterator<Item = (u32, usize)> + '_ {
        let old = self.open.iter().filter(|o| o.2.is_some());
        old.map(|o| (o.0, o.1))
    }

    /// The related records the scripts made and left open: table, id.
    pub fn related_made<'a>(&'a self, db: &'a Database) -> impl Iterator<Item = (u32, u32)> + 'a {
        let known = &db.windows.made;
        let open = self.open.iter().filter(|o| o.2.is_none());
        open.filter_map(|o| Some((o.0, db.table(o.0)?.records.get(o.1)?.id)))
            .filter(|x| known.contains(x))
    }

    /// Takes the app's open record ([`HostInfo::record_open`]) as the one
    /// the run has open, or drops the one taken earlier once the app has
    /// closed it.
    fn adopt_open(&mut self, host: &mut dyn Host) {
        self.leave_open(host);
        let open = host.window().host.record_open;
        if open == 0 {
            if std::mem::take(&mut self.host_open) {
                self.close_open(host.window().id);
                self.host_new = None;
            }
            return;
        }
        let (table, _, Some(r)) = Self::context(host) else {
            return;
        };
        if !self.is_open(table, r) {
            // Its values before the edit are the app's: Revert Record in
            // the script leaves them as they are.
            let now = host
                .db()
                .table(table)
                .and_then(|t| t.records.get(r))
                .cloned();
            self.open.push((table, r, now));
            self.host_open = true;
            let _ = self.lock(host, table, r);
        }
        self.host_new = (open == 1).then_some((table, r));
    }

    /// `Get ( LastError )` after the last step.
    pub fn last_error(&self) -> u32 {
        u32::from(self.session.last_error)
    }

    /// Sets variable `name` (`$` in `frame`, `$$` in the session).
    fn put_var(&mut self, frame: &mut Frame, name: &str, rep: i64, v: Value) {
        if name.starts_with("$$") {
            self.unpublished.push(callstack::key(name, rep));
        }
        callstack::set_variable(
            &mut self.session.globals,
            Some(&mut frame.locals),
            name,
            rep,
            v,
        );
    }

    /// The scripts of a file.
    pub fn load(file: &fmp12::File) -> Result<Engine, fmp12::Error> {
        let mut e = Engine::new(fmp12::scripts::scripts(file)?);
        e.full_access = fmstore::scripts::full_access_scripts(file.bytes()).unwrap_or_default();
        // Each read walks the whole tree: only when the catalogue has
        // entries (its header's key `04`, one lookup).
        let b = file.bytes();
        let above = |c: u8, min: u64| {
            fmstore::tree::lookup(b, &[vec![c], vec![0x01]], &[0x04])
                .ok()
                .flatten()
                .is_some_and(|v| v.iter().fold(0u64, |a, &x| a << 8 | u64::from(x)) > min)
        };
        if above(fmstore::occurrences::SOURCES, 0) {
            e.more.sources = fmstore::occurrences::read_sources(b)
                .map(|m| m.into_iter().map(|(id, s)| (id, s.paths)).collect())
                .unwrap_or_default();
        }
        // Set 1 is the standard one: no name (`custom_menu_set_name`).
        if above(
            fmstore::menus::MENU_SETS,
            u64::from(fmstore::menus::STANDARD_SET),
        ) {
            e.menu_sets = fmstore::menus::read_menu_sets(b)
                .unwrap_or_default()
                .into_values()
                .filter(|s| !s.standard && s.id > fmstore::menus::STANDARD_SET)
                .map(|s| (s.id, s.name))
                .collect();
            e.default_menu_set =
                fmstore::menus::read_default_set(b).unwrap_or(fmstore::menus::STANDARD_SET);
        }
        Ok(e)
    }

    /// Starts script `id` with an optional parameter; [`Run::resume`] runs it.
    pub fn start(&mut self, host: &mut dyn Host, id: u32, parameter: Option<Value>) -> Run {
        self.adopt_open(host);
        self.session.launch();
        let mut run = self.new_run(Vec::new());
        match self.scripts.iter().position(|s| s.id == id) {
            // SEC-02 §2.2: not with the account's « Accès refusé ».
            Some(_) if host.db().script_access(id) == fmp12::security::NO_ACCESS => {
                run.early = Some(engine::PRIVILEGES)
            }
            Some(i) => self.push(host, &mut run, i, parameter.unwrap_or_else(Value::empty)),
            None => run.early = Some(error::SCRIPT_MISSING),
        }
        run
    }

    fn new_run(&mut self, frames: Vec<Frame>) -> Run {
        self.runs += 1;
        let mut run = Run::new(frames);
        run.id = self.runs;
        run.outer_revert_on_error = std::mem::replace(&mut self.revert_on_error, true);
        run
    }

    /// Starts one step outside a script: a layout button's action
    /// (`LayoutObject::button`).
    pub fn start_step(&mut self, host: &mut dyn Host, step: &Step) -> Run {
        self.adopt_open(host);
        self.session.launch();
        let mut frame = bare_frame(host.window().layout);
        frame.body.code = Code::new(vec![step.clone()]);
        self.new_run(vec![frame])
    }

    /// Runs script `id` to the end (Perform Script): dialogs are answered
    /// by [`Host::dialog`], pauses continue.
    pub fn perform(&mut self, host: &mut dyn Host, id: u32, parameter: Option<Value>) -> Outcome {
        self.start(host, id, parameter).finish(self, host)
    }

    /// Runs the script named `name` (case-insensitive).
    pub fn perform_named(
        &mut self,
        host: &mut dyn Host,
        name: &str,
        parameter: Option<Value>,
    ) -> Outcome {
        let id = self.script_named(name).unwrap_or(0);
        self.perform(host, id, parameter)
    }

    /// Id of the script named `name` (case-insensitive), folders excluded.
    pub fn script_named(&self, name: &str) -> Option<u32> {
        self.scripts
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name) && !s.is_folder())
            .map(|s| s.id)
    }

    /// Evaluates a calculation outside any script, in the window's context
    /// (Data Viewer): Get functions see the window, `$$` variables the
    /// engine's globals.
    pub fn evaluate(&mut self, host: &mut dyn Host, c: &Calc) -> Result<Value, u32> {
        let mut frame = bare_frame(host.window().layout);
        // CAL-40 §2.3: with no script running `$` variables persist too.
        frame.locals = std::mem::take(&mut self.viewer);
        self.take_globals(host.db());
        self.publish_globals(host);
        let v = self.eval(host, &mut frame, c);
        self.viewer = frame.locals;
        v
    }

    /// Runs one step outside a script to the end (button actions).
    pub fn run_step(&mut self, host: &mut dyn Host, step: &Step) -> Outcome {
        self.start_step(host, step).finish(self, host)
    }

    /// Pushes a call of script index `i`.
    fn push(&mut self, host: &mut dyn Host, run: &mut Run, i: usize, parameter: Value) {
        let script = &self.scripts[i];
        // Compared: the script may have been edited while the run waited.
        let code = match run.codes.get(&script.id) {
            Some(c) if c.steps == script.steps => Rc::clone(c),
            _ => Code::new(script.steps.clone()),
        };
        run.codes.insert(script.id, Rc::clone(&code));
        let body = Body {
            code,
            kind: Default::default(),
            pres: None,
            panels: Vec::new(),
            leaves: false,
            left: None,
            fired: None,
            original_layout: host.window().layout,
            caller_revert_on_error: std::mem::replace(&mut self.revert_on_error, true),
            saved: None,
        };
        let name = Rc::from(script.name.as_str());
        run.stack.push(Frame::new(script.id, name, body, parameter));
    }

    /// CAL-30 §2.3: a full-access script's steps run with [Full Access],
    /// those of the scripts it calls with their own setting.
    fn elevate(&self, run: &mut Run, host: &mut dyn Host) {
        host.db().access.elevated = run
            .stack
            .top_mut()
            .is_some_and(|f| self.full_access.contains(&f.script));
    }

    /// Runs steps until the run ends or suspends.
    fn drive(&mut self, run: &mut Run, host: &mut dyn Host) -> Status {
        let mut busy = 0;
        loop {
            self.elevate(run, host);
            if let Some(d) = run.alerts.pop_front() {
                run.pending = Some(Pending::Alert);
                return Status::Suspended(Suspend::Dialog(d));
            }
            // Post triggers of the step that just ended run before the next.
            if let Some(was) = run.seen.take()
                && self.post_triggers(run, host, was)
            {
                continue;
            }
            let Some(top) = run.stack.top_mut() else {
                // A block left open when the run ends (Exit Script, Halt
                // Script, a cancel) is reverted (REC-07 v1.2 §2.7, X20, X21).
                self.close_block(host, run);
                self.revert_on_error = run.outer_revert_on_error;
                return Status::Finished(Outcome {
                    result: std::mem::replace(&mut run.result, Value::empty()),
                    last_error: self.last_error(),
                    halted: run.halted,
                });
            };
            let Some(s) = top.body.code.steps.get(top.pc) else {
                self.ret(run, host, None, false);
                continue;
            };
            if !s.enabled {
                top.pc += 1;
                continue;
            }
            let first = top.body.pres.is_none();
            // Between two steps, now and then: the application may halt it.
            busy += 1;
            if first && busy > BUSY_STEPS {
                run.pending = Some(Pending::Busy);
                return Status::Suspended(Suspend::Busy);
            }
            if !std::mem::take(&mut run.resumed) && first && run.should_break() {
                run.pending = Some(Pending::Break);
                return Status::Suspended(Suspend::Breakpoint);
            }
            // Pre triggers run first and may cancel the step.
            if self.pre_trigger(run, host) {
                continue;
            }
            run.seen = Some(self.watch(host));
            let Some(top) = run.stack.top_mut() else {
                continue;
            };
            let pc = top.pc;
            let code = Rc::clone(&top.body.code);
            for k in self.unpublished.drain(..) {
                if let Some(v) = self.session.globals.get(&k) {
                    host.db().windows.globals.insert(k, v.clone());
                }
            }
            let (mode, window) = (host.window().mode, host.window().id);
            let edited = self.in_edited_field(host);
            let r = self.exec(host, &code, pc, top);
            // CAL-34 §2.1 « back to Browse »: no field is active.
            let w = host.window();
            if mode != Mode::Browse && w.mode == Mode::Browse && w.id == window {
                w.leave_field();
            }
            // APP-04 §2.2: the history goes when its field is left.
            if edited && !self.in_edited_field(host) {
                self.edits.clear();
            }
            if let Some(t) = self.transaction.as_mut().filter(|t| t.level == 0) {
                (t.run, t.level) = (run.id, run.stack.depth());
            }
            // An action the account's privileges refused (FileMaker's 200,
            // 201): the step's error.
            let r = match (r, host.db().last_denied()) {
                (Ok(Flow::Next) | Err(_), Some(code)) => Err(code),
                (r, _) => r,
            };
            match r {
                Ok(Flow::Suspend(s, p)) => {
                    // Pause/Resume Script changes nothing: what the window
                    // shows after it is the user's doing, whose triggers
                    // the application fires.
                    if code.steps[pc].id == id::PAUSE_RESUME {
                        run.seen = None;
                    }
                    run.pending = Some(p);
                    return Status::Suspended(s);
                }
                Ok(Flow::Reverted(l, e)) => self.complete(run, host, Flow::Reverted(l, e), e),
                Ok(flow) => self.complete(run, host, flow, 0),
                Err(code) => self.complete(run, host, Flow::Next, code),
            }
        }
    }

    /// Ends the current step of the top call with `flow` and error `err`.
    fn complete(&mut self, run: &mut Run, host: &mut dyn Host, flow: Flow, err: u32) {
        let Some(top) = run.stack.top_mut() else {
            return;
        };
        top.body.pres = None;
        self.confirmed = false;
        self.chosen = None;
        self.more.rename_to = None;
        // A cancelled background request: its response is dropped.
        self.fetch = Default::default();
        let text = self.step_alert.take();
        // Those of the calculations the step's changes evaluated.
        self.take_globals(host.db());
        let code = Rc::clone(&top.body.code);
        let Some(s) = code.steps.get(top.pc) else {
            return;
        };
        let location = location(top, s);
        // Comment, and a block step that succeeds, leave it (SCR-03 §2.1).
        let set = callstack::step_error(s.id, err as u16);
        // Revert Transaction outside a block: 3 and no alert (REC-07 v1.3
        // §2.8, X30).
        let silent = s.id == steps::sid::REVERT_TRANSACTION
            && err == u32::from(fmstore::transactions::NO_TRANSACTION);
        let alert = self.session.finish(set) && !silent;
        if set.is_some() {
            let detail = std::mem::take(&mut self.step_detail);
            // A revert's detail is the step's own (REC-07 v1.3 §2.9, §2.10).
            if !matches!(flow, Flow::Reverted(..)) {
                self.error_detail = detail;
            }
        }
        if err != 0 {
            // Pause on Error: stop before the next step, wherever it is.
            if run.pause_on_error && run.stepping.is_some() {
                run.stepping = Some((Stepping::Into, 0));
            }
            self.last_error_location = location.clone();
            if alert && !host.error(s, err) {
                Self::halt(run);
                return;
            }
            if alert {
                let text = text.as_deref();
                run.alerts.extend(host.error_alerts(s, err, text));
            }
            // REC-07 v1.3 §2.4: an error of a step that changes data
            // reverts an open transaction, unless revert on error is off
            // (`fmstore::transactions::reverts_on_error`); the detail names
            // the step.
            // Not Rename File's refusal of a name (ERR-D1 R8): no data.
            if reverts_on_error(err as u16)
                && s.id != datafiles::RENAME_FILE
                && self.revert_on_error
                && let Some(opener) = self.revert_transaction(host)
            {
                self.error_detail = location;
                return self.after_revert(run, opener);
            }
        }
        match flow {
            Flow::Reverted(opener, _) => self.after_revert(run, opener),
            Flow::Next => top.pc += 1,
            Flow::Jump(j) => top.pc = j,
            Flow::Exit(v) => self.ret(run, host, Some(v), false),
            Flow::Halt => Self::halt(run),
            // The caller goes on after the Perform Script step when the
            // call returns ([`Engine::ret`]).
            Flow::Call(i, p) => self.push(host, run, i, p),
            Flow::Suspend(..) => top.pc += 1,
        }
    }

    /// Puts the data back as it was at Open Transaction; the opening
    /// script's run and call level, `None` when no transaction is open. The found
    /// sets stay the script's (FileMaker 26): what it found, omitted or
    /// deleted from a found set stays out, while a set of every record is
    /// every record again; the current record stays, or is the last one
    /// when it was a new record.
    fn revert_transaction(&mut self, host: &mut dyn Host) -> Option<(u32, usize)> {
        let t = self.transaction.take()?;
        // The front window's open records go; another window's stay open
        // there (X16).
        self.close_open(host.window().id);
        let foreign = foreign_ids(host.db());
        host.db().revert_foreign();
        self.moved_foreign(host, &foreign);
        host.db().visited = t.visited;
        for (id, records) in t.records {
            let Some(x) = host.db().tables.iter_mut().find(|x| x.id == id) else {
                continue;
            };
            let was = std::mem::replace(&mut x.records, records);
            if !was.iter().map(|r| r.id).eq(x.records.iter().map(|r| r.id)) {
                let was: Vec<u32> = was.iter().map(|r| r.id).collect();
                self.moved(host, id, &was);
            }
        }
        Some((t.run, t.level))
    }

    /// `Get ( RecordOpenCount )`: every record being edited, the related
    /// ones too, those deleted in the edit, and in a transaction those the
    /// block worked on and its finds; each window its own (FileMaker 26).
    fn open_count(&self, db: &Database, me: u32) -> usize {
        let t = self.transaction.as_ref();
        let id = |t: u32, r: usize| Some(db.table(t)?.records.get(r)?.id);
        let open = self.open_in(me).map(|o| (o.0, id(o.0, o.1)));
        let removed = self.removed.iter().filter(|x| x.0 == me);
        let removed = removed.map(|x| (x.1, Some(x.2.id)));
        let new = |&(table, id): &(u32, Option<u32>)| {
            !id.is_some_and(|id| t.is_some_and(|t| t.touched.contains_key(&(me, table, id))))
        };
        let block = t.map_or(0, |t| {
            let mine = t.touched.keys().filter(|k| k.0 == me).count();
            mine + t.finds.get(&me).copied().unwrap_or(0)
        });
        block + open.chain(removed).filter(new).count()
    }

    /// `Get ( RecordOpenState )` of record `r` of `table` in window `w`: 1
    /// new, 2 being edited. In a transaction a record it worked on stays so
    /// after its commit, and Find mode's request is a new record (FileMaker
    /// 26).
    fn open_state(&self, db: &Database, w: &Window, table: u32, r: Option<usize>) -> usize {
        if self.transaction.is_some() && w.mode == Mode::Find {
            return 1;
        }
        let Some(r) = r else { return 0 };
        let id = db.table(table).and_then(|t| t.records.get(r)).map(|r| r.id);
        let block = self.transaction.as_ref().zip(id);
        let made = block.and_then(|(t, id)| t.touched.get(&(w.id, table, id)).copied());
        // The record a script opened, or the app's one it was handed.
        let open = self.open_in(w.id).find(|o| (o.0, o.1) == (table, r));
        let new = open.map(|o| o.2.is_none() || self.host_new == Some((table, r)));
        match (made, new) {
            (None, None) => 0,
            (Some(true), _) | (_, Some(true)) => 1,
            _ => 2,
        }
    }

    /// The open transaction deleted, or committed in window `me` the edit
    /// of, `records`; `new`: it made them.
    fn touched(&mut self, me: u32, records: impl IntoIterator<Item = (u32, u32)>, new: bool) {
        if let Some(t) = &mut self.transaction {
            for (table, id) in records {
                *t.touched.entry((me, table, id)).or_default() |= new;
            }
        }
    }

    /// Whether record `r` of `table` is being edited.
    fn is_open(&self, table: u32, r: usize) -> bool {
        self.open.iter().any(|o| (o.0, o.1) == (table, r))
    }

    /// Record `r` of `table`, whose values are `was`, is open and the last
    /// one written to.
    fn reopen(&mut self, table: u32, r: usize, was: engine::Record) {
        let o = match self.open.iter().position(|o| (o.0, o.1) == (table, r)) {
            Some(i) => self.open.remove(i),
            None => (table, r, Some(was)),
        };
        self.open.push(o);
    }

    /// The records window `me` is editing: another window's are committed
    /// there (REC-07 §2.5).
    fn opened(&self, me: u32) -> Vec<Opened> {
        self.open_in(me).cloned().collect()
    }

    fn open_in(&self, me: u32) -> impl Iterator<Item = &Opened> {
        let held = move |o: &&Opened| self.locks.holder(o.0, o.1 as u32).is_none_or(|w| w == me);
        self.open.iter().filter(held)
    }

    /// Window `me`'s open records are committed or dropped: their locks go.
    fn close_open(&mut self, me: u32) {
        for (table, r, _) in self.opened(me) {
            self.close_record(me, table, r);
        }
        self.removed.retain(|x| x.0 != me);
    }

    fn close_record(&mut self, me: u32, table: u32, r: usize) {
        self.locks.release(me, table, r as u32);
        self.open.retain(|o| (o.0, o.1) != (table, r));
        self.written.retain(|w| (w.0, w.1) != (table, r));
    }

    /// The other files' records moved since `before` ([`foreign_ids`]).
    fn moved_foreign(&mut self, host: &mut dyn Host, before: &[(u32, Vec<u32>)]) {
        for (id, was) in before {
            self.moved(host, *id, was);
        }
    }

    /// The records of `table`, whose ids were `was`, moved, went or came
    /// back: every window's found sets follow.
    fn moved(&mut self, host: &mut dyn Host, table: u32, was: &[u32]) {
        let now = record_ids(host.db(), table);
        if was == now {
            return;
        }
        let m = Moved::new(was, &now);
        self.renumber(host, table, &|r| m.at(r));
        let layout = host.window().layout;
        let shown = layout_table(host.db(), layout).map(|(_, t)| t.id);
        host.window().came_back(shown, table, &m);
        self.came_back(host.db(), table, &m);
    }

    fn came_back(&mut self, db: &Database, table: u32, m: &Moved) {
        for w in &mut self.windows {
            let shown = layout_table(db, w.layout).map(|(_, t)| t.id);
            w.came_back(shown, table, m);
        }
    }

    /// Record `r` of `table` was made in the front window: the found sets
    /// of the windows behind it take it when they show every record.
    pub fn record_made(&mut self, db: &Database, table: u32, r: usize) {
        self.came_back(db, table, &Moved::made(db, table, r));
    }

    /// The application moved the records of `table` outside a script: the
    /// windows behind its front one follow.
    pub fn records_moved(&mut self, db: &Database, table: u32, m: &Moved) {
        self.renumber_back(db, table, &|r| m.at(r));
        self.came_back(db, table, m);
    }

    /// Records of `table` moved ([`renumber_set`]): every window's found
    /// sets, the open records and their locks follow.
    fn renumber(&mut self, host: &mut dyn Host, table: u32, f: &dyn Fn(usize) -> Option<usize>) {
        let layout = host.window().layout;
        let shown = layout_table(host.db(), layout).map(|(_, t)| t.id);
        host.window().renumber(shown, table, f);
        // An index too: [`Self::context`] finds the row again by its id.
        host.db().windows.portal_row = None;
        self.renumber_back(host.db(), table, f);
    }

    /// [`Engine::renumber`] without the host's window.
    fn renumber_back(&mut self, db: &Database, table: u32, f: &dyn Fn(usize) -> Option<usize>) {
        for w in &mut self.windows {
            let shown = layout_table(db, w.layout).map(|(_, t)| t.id);
            w.renumber(shown, table, f);
        }
        let at = |t: u32, r: usize| if t == table { f(r) } else { Some(r) };
        self.open = std::mem::take(&mut self.open)
            .into_iter()
            .filter_map(|(t, r, old)| Some((t, at(t, r)?, old)))
            .collect();
        let fields = |v: &mut Vec<(u32, usize, u32)>| {
            *v = v
                .iter()
                .filter_map(|&(t, r, x)| Some((t, at(t, r)?, x)))
                .collect();
        };
        fields(&mut self.written);
        if let Some(t) = &mut self.transaction {
            fields(&mut t.entered);
        }
        self.last_visited = self.last_visited.and_then(|(t, r)| Some((t, at(t, r)?)));
        self.host_new = self.host_new.and_then(|(t, r)| Some((t, at(t, r)?)));
        self.locks
            .renumber(table, |r| f(r as usize).map(|r| r as u32));
        // The undo history names its record by index.
        self.edits.clear();
    }

    /// The application removed records `del` (sorted indexes) of `table`
    /// outside a script: the windows behind its front one follow.
    pub fn records_removed(&mut self, db: &Database, table: u32, del: &[usize]) {
        self.renumber_back(db, table, &|r| after_removal(del, r));
    }

    /// Removes records (table indexes), with `cascade` those their
    /// relationships delete too; every window's found sets follow. The
    /// privileges are the caller's to check. The records, by table (those
    /// of other files by their ids alone).
    fn remove_records(
        &mut self,
        host: &mut dyn Host,
        table: u32,
        records: &[usize],
        cascade: bool,
    ) -> Vec<(u32, engine::Record)> {
        let doomed = host.db().doomed_records(table, records, cascade);
        self.remove_doomed(host, &doomed, true)
    }

    /// [`Self::remove_records`] of `doomed` ([`Database::doomed_records`]).
    /// Other files' records go first: with `now` their files are written
    /// (inside a transaction, by its commit), else they wait for the commit
    /// of the edit. Refused, nothing goes ([`Database::last_denied`]).
    fn remove_doomed(
        &mut self,
        host: &mut dyn Host,
        doomed: &[(u32, usize, u32)],
        now: bool,
    ) -> Vec<(u32, engine::Record)> {
        let foreign = |t: u32| fmp12::graph::external_source(t).is_some();
        let mut out = Vec::new();
        if doomed.iter().any(|d| foreign(d.0)) {
            // All of it is checked first, in every file.
            let free = match doomed.iter().any(|d| !foreign(d.0)) && host.read_only() {
                true => Err(fmstore::recover::FILE_LOCKED.into()),
                false => by_table(doomed)
                    .into_iter()
                    .try_for_each(|(t, rows)| self.free(host, t, &rows)),
            };
            let ready = free.and_then(|()| match now {
                true => self.commit_open_foreign(host),
                false => Ok(()),
            });
            if let Err(code) = ready {
                host.db().access.denied = Some(code);
                return out;
            }
            let (ids, was) = (foreign_ids(host.db()), host.db().external.clone());
            let Some(gone) = host.db().delete_doomed_foreign(doomed) else {
                return out;
            };
            if now && self.transaction.is_some() {
                host.db().settle_foreign();
            } else if now
                && let Err((code, _)) = match doomed.iter().all(|d| foreign(d.0)) {
                    true => host.save_external(),
                    false => host.save_all(doomed),
                }
            {
                host.db().external = was;
                host.db().access.denied = Some(code);
                return out;
            }
            self.moved_foreign(host, &ids);
            out.extend(gone.into_iter().map(id_alone));
        }
        let gone = host.db().take_doomed(doomed);
        let at: Vec<_> = gone.iter().map(|(t, r, x)| (*t, *r, x.id)).collect();
        for (t, del) in by_table(&at) {
            self.renumber(host, t, &|r| after_removal(&del, r));
        }
        out.extend(gone.into_iter().map(|(t, _, x)| (t, x)));
        out
    }

    /// Delete Portal Row's record, with those its relationships delete:
    /// the layout's record stays open and Revert Record brings them back.
    /// Another file's stay in that file until the commit; `removed` has
    /// their ids alone, [`Database::undo_foreign`] brings them back.
    fn delete_row(&mut self, host: &mut dyn Host, table: u32, r: usize) -> Result<(), u32> {
        host.reach(table, &[r]);
        let me = host.window().id;
        host.db().access.denied = None;
        let db = host.db();
        let before: Vec<_> = (self.opened(me).into_iter())
            .filter_map(|(t, r, was)| Some(((t, db.table(t)?.records.get(r)?.id), was)))
            .collect();
        let doomed = db.doomed_records(table, &[r], true);
        let gone = self.remove_doomed(host, &doomed, false);
        if let Some(code) = host.db().last_denied() {
            return Err(code);
        }
        for (t, rec) in gone {
            match before.iter().find(|o| o.0 == (t, rec.id)) {
                // Created in this edit: gone for good.
                Some((_, None)) => {}
                Some((_, Some(was))) => self.removed.push((me, t, was.clone())),
                None => self.removed.push((me, t, rec)),
            }
        }
        Ok(())
    }

    /// Delete Record on the window's current record. The rows of other
    /// files deleted in its edit are written first: they stay deleted.
    fn delete_current(&mut self, host: &mut dyn Host) -> Result<(), u32> {
        let me = host.window().id;
        let row = |x: &(u32, u32, engine::Record)| {
            x.0 == me && fmp12::graph::external_source(x.1).is_some()
        };
        let (table, _, r) = Self::context(host);
        if let Some(r) = r {
            host.reach(table, &[r]);
        }
        if self.removed.iter().any(row) && host.db().can(engine::Action::Delete, table, r) {
            self.commit_foreign(host, false)?;
            let done: Vec<_> = self.removed.extract_if(.., |x| row(x)).collect();
            self.touched(me, done.iter().map(|x| (x.1, x.2.id)), false);
        }
        recordsteps::code(rs::delete_record(&mut Recs::new(self, host)))
    }

    /// Revert Record: the records of [`Self::removed`] come back.
    fn put_back(&mut self, host: &mut dyn Host, back: Vec<(u32, u32, engine::Record)>) {
        let mut tables: BTreeMap<u32, Vec<engine::Record>> = BTreeMap::new();
        for (_, t, rec) in back {
            tables.entry(t).or_default().push(rec);
        }
        for (t, records) in tables {
            let was = record_ids(host.db(), t);
            host.db().restore_records(t, records);
            self.moved(host, t, &was);
        }
    }

    /// Deletes the records of `table` the account may delete; 200 when it
    /// may not delete them all (SEC-02 §2.4, §2.5). 🔸 A found set it may delete in part.
    fn delete_records(
        &mut self,
        host: &mut dyn Host,
        table: u32,
        records: &[usize],
        cascade: bool,
    ) -> Result<(), u32> {
        if cascade {
            host.reach(table, records);
        } else if host.db().foreign(table).is_some() {
            // Truncate Table names a table of its own file.
            return Err(engine::RECORD_DENIED);
        } else {
            // SCR-D2 R1: with a record of the table open, in this window
            // too (🔸 medium), nothing goes.
            self.free(host, table, records)?;
            let me = host.window().id;
            if self.opened(me).iter().any(|o| o.0 == table) {
                return Err(fmstore::transactions::RECORD_LOCKED.into());
            }
        }
        host.db().access.denied = None;
        let gone = self.remove_records(host, table, records, cascade);
        let me = host.window().id;
        self.touched(me, gone.iter().map(|(t, x)| (*t, x.id)), false);
        host.db().last_denied().map_or(Ok(()), Err)
    }

    /// Opens record `r` of `table` for editing in the front window: 301
    /// when another window holds it (REC-07 §2.5, `fmstore`'s [`Locks`]).
    fn lock(&mut self, host: &mut dyn Host, table: u32, r: usize) -> Result<(), u16> {
        let me = host.window().id;
        let id = host.db().table(table).and_then(|t| t.records.get(r));
        if let Some(id) = id.map(|r| r.id)
            && host.open_elsewhere(table, id)
        {
            return Err(fmstore::transactions::RECORD_LOCKED);
        }
        // A window closed by the host since holds nothing.
        if let Some(w) = self.locks.holder(table, r as u32)
            && w != me
            && !self.windows.iter().any(|x| x.id == w)
        {
            self.locks.close_window(w);
        }
        self.locks.open(me, table, r as u32)
    }

    /// A call was popped: the caller's revert on error is back.
    fn popped(&mut self, f: Option<Frame>) {
        if let Some(f) = f {
            self.revert_on_error = f.body.caller_revert_on_error;
            if let Some(s) = f.body.saved {
                self.session.restore(s);
            }
        }
    }

    /// The script that opened a block returned without closing it: the
    /// block is reverted (REC-07 v1.2 §2.7).
    fn close_block(&mut self, host: &mut dyn Host, run: &Run) {
        let ended = |t: &Transaction| t.run == run.id && t.level > run.stack.depth();
        if self.transaction.as_ref().is_some_and(ended) {
            self.revert_transaction(host);
        }
    }

    /// After a revert: back in the script that opened the transaction
    /// (call `level`), on after its Commit Transaction. When a paused run
    /// opened it, `run` ends, as a sub-script would, and that run goes on
    /// there once resumed.
    fn after_revert(&mut self, run: &mut Run, (opener, level): (u32, usize)) {
        if opener != run.id {
            self.reverted.insert(opener, level);
            run.stack.frames.clear();
            return;
        }
        let keep = level.max(1);
        if let Some(f) = run.stack.frames.get(keep) {
            self.revert_on_error = f.body.caller_revert_on_error;
        }
        run.stack.frames.truncate(keep);
        let Some(top) = run.stack.top_mut() else {
            return;
        };
        top.body.pres = None;
        let steps = &top.body.code.steps;
        // A failing Commit Transaction is itself the block's end (v1.3
        // §2.10).
        let at_commit = steps
            .get(top.pc)
            .is_some_and(|s| s.id == steps::sid::COMMIT_TRANSACTION);
        let from = top.pc + usize::from(!at_commit);
        top.pc = steps[from.min(steps.len())..]
            .iter()
            .position(|s| s.id == steps::sid::COMMIT_TRANSACTION)
            .map_or(steps.len(), |i| from + i + 1);
    }

    /// Halt Script (or a cancelled error): every level stops.
    fn halt(run: &mut Run) {
        run.stack.halt();
        run.result = Value::empty();
        run.halted = true;
    }

    /// Returns from the top call with `result` (`None`: it ended without
    /// *Fin de script*).
    fn ret(&mut self, run: &mut Run, host: &mut dyn Host, exit: Option<Value>, halted: bool) {
        let kind = run.stack.frames.last().map(|c| c.body.kind);
        if run.stack.depth() <= 1 {
            let f = run.stack.pop();
            self.popped(f);
            run.result = exit.unwrap_or_else(Value::empty);
            run.halted = halted;
            // Now, not at the run's end: a run left by a button's « exit »
            // ends after the button's script.
            self.close_block(host, run);
            return;
        }
        if kind != Some(triggers::Kind::Script) {
            let f = run.stack.pop();
            self.popped(f);
            self.close_block(host, run);
            let kind = kind.unwrap_or_default();
            let result = exit.unwrap_or_else(Value::empty);
            return self.trigger_returned(run, host, kind, &result);
        }
        // The caller reads the result and goes on after its Perform
        // Script, whose error is the sub-script's last one (SCR-03 §2.2).
        let f = run.stack.ret(exit);
        self.popped(f);
        self.close_block(host, run);
        if let Some(top) = run.stack.top_mut() {
            top.pc += 1;
            top.body.pres = None;
        }
    }

    /// Applies the user's answer to a suspended step, then ends the step.
    fn answer(&mut self, run: &mut Run, host: &mut dyn Host, p: Pending, a: Answer) {
        match (p, a) {
            (Pending::Pause | Pending::Busy, Answer::Cancel) => {
                self.session.last_error = error::USER_CANCELED as u16;
                Self::halt(run);
            }
            (Pending::Pause, _) => {
                // A mode step's own changes: those the user made in its
                // pause fired their triggers then.
                if let Some(was) = run.seen.take() {
                    run.seen = Some(was.but_for(self.watch(host)));
                }
                self.complete(run, host, Flow::Next, 0);
            }
            (Pending::Busy, _) => {}
            (Pending::Break, Answer::Cancel) => Self::halt(run),
            (Pending::Break, _) => run.resumed = true,
            (Pending::Ui(_), Answer::Cancel) => {
                self.complete(run, host, Flow::Next, error::USER_CANCELED)
            }
            (Pending::Ui(_), Answer::Error(e)) => self.complete(run, host, Flow::Next, e),
            (Pending::Ui(UiPending::Halt), _) => Self::halt(run),
            (Pending::Ui(UiPending::Rerun), _) => run.resumed = true,
            (Pending::Ui(UiPending::Retry(path)), _) => {
                host.file_confirm(&path);
                run.resumed = true;
            }
            (Pending::Ui(UiPending::Variable(name, rep)), Answer::Text(t)) => {
                if let Some(f) = run.stack.top_mut() {
                    self.put_var(f, &name, rep, Value::text(t));
                }
                self.complete(run, host, Flow::Next, 0);
            }
            (Pending::Ui(UiPending::Insert(f, select)), Answer::Text(t)) => {
                let err = self.insert(host, f, &t, select).err().unwrap_or(0);
                self.complete(run, host, Flow::Next, err);
            }
            (Pending::Ui(UiPending::Variable(..) | UiPending::Insert(..)), _) => {
                self.complete(run, host, Flow::Next, error::USER_CANCELED)
            }
            (Pending::Ui(UiPending::Done), _) => self.complete(run, host, Flow::Next, 0),
            (
                Pending::Dialog {
                    inputs,
                    commits,
                    numbers,
                },
                a,
            ) => {
                let a = match a {
                    Answer::Dialog(d) => d,
                    _ => DialogAnswer {
                        button: 1,
                        inputs: Vec::new(),
                    },
                };
                // SCR-21 §4: the button's own number, not its place among
                // those shown.
                let at = a.button.checked_sub(1).and_then(|i| numbers.get(i));
                let at = at.filter(|n| **n > 0);
                self.last_choice = at.map_or(a.button, |n| usize::from(*n));
                let mut err = 0;
                if fmstore::runtime::windowsteps::dialog_commits(&commits, a.button) {
                    for (t, v) in inputs.iter().zip(a.inputs) {
                        match t {
                            // Shown empty and left so: not a change.
                            Target::Field(f) if v.is_empty() && !Self::sees(host, *f) => {}
                            // Nor does it create a related record.
                            Target::Field(f)
                                if v.is_empty() && Self::field_record(host, *f).is_err() =>
                            {
                                err = error::RECORD_MISSING;
                            }
                            // Read as in the field's edit box.
                            Target::Field(f) => {
                                let v = self.retyped(host, *f, &v);
                                let set = |v| self.put_field(host, *f, &Value::text(v));
                                if let Err(e) = v.and_then(set) {
                                    err = e;
                                }
                            }
                            // SCR-21 v1.2 §2.3.2: set on a « valider »
                            // button like a field, the password text in clear.
                            Target::Variable(name) => {
                                if let Some(f) = run.stack.top_mut() {
                                    self.put_var(f, name, 1, Value::text(v));
                                }
                            }
                            Target::None => {}
                        }
                    }
                }
                self.complete(run, host, Flow::Next, err);
            }
            (Pending::ChangePassword { old, new }, a) => {
                let err = Self::answer_change_password(host, &a, &old, &new);
                self.complete(run, host, Flow::Next, err);
            }
            (Pending::Alert, Answer::Dialog(d)) if d.button == 1 => {}
            (Pending::Alert, Answer::Continue) => {}
            (Pending::Alert, _) => {
                run.alerts.clear();
                // The user knows why it stops.
                self.session.last_error = error::USER_CANCELED as u16;
                Self::halt(run);
            }
            (Pending::Confirm, Answer::Cancel) => {
                self.complete(run, host, Flow::Next, error::USER_CANCELED);
            }
            (Pending::Confirm, Answer::Dialog(d)) if d.button != 1 => {
                self.complete(run, host, Flow::Next, error::USER_CANCELED);
            }
            (Pending::Confirm, a) => {
                if let Answer::Replace(c) = a {
                    self.chosen = Some(c);
                }
                (self.confirmed, run.resumed) = (true, true);
            }
            (Pending::Relogin, a) => {
                let err = Self::answer_relogin(host, &a);
                self.complete(run, host, Flow::Next, err);
            }
            (p @ (Pending::Delete { .. } | Pending::DeleteRow(..) | Pending::DeleteRecord), a) => {
                let yes = match a {
                    Answer::Dialog(d) => d.button == 1,
                    Answer::Cancel => false,
                    _ => true,
                };
                let err = match p {
                    _ if !yes => error::USER_CANCELED,
                    Pending::Delete {
                        table,
                        records,
                        cascade,
                    } => self
                        .delete_records(host, table, &records, cascade)
                        .err()
                        .unwrap_or(0),
                    Pending::DeleteRow(table, r) => match self.delete_row(host, table, r) {
                        Ok(()) => {
                            host.window().portal_row = 0;
                            0
                        }
                        Err(e) => e,
                    },
                    _ => self.delete_current(host).err().unwrap_or(0),
                };
                let denied = host.db().last_denied();
                let err = if err == 0 { denied.unwrap_or(0) } else { err };
                self.complete(run, host, Flow::Next, err);
            }
        }
    }

    /// « With dialog » of a step that runs with one question: the question,
    /// `button` running it, Cancel being error 1; `None` without dialog or
    /// once the user agreed.
    fn confirm(&mut self, dialog: bool, message: &str, button: &str, ask: Ask) -> Option<Flow> {
        if std::mem::take(&mut self.confirmed) || !dialog {
            return None;
        }
        let d = Dialog {
            message: message.into(),
            buttons: vec![button.into(), "Cancel".into()],
            ask: Some(ask),
            ..Default::default()
        };
        Some(Flow::Suspend(Suspend::Dialog(d), Pending::Confirm))
    }

    /// Context of the current window: (table, occurrence, record).
    fn context(host: &mut dyn Host) -> (u32, u32, Option<usize>) {
        let w = host.window().clone();
        let db = host.db();
        // Another record, layout or mode, or the row's record deleted: no
        // portal row is active.
        let row = w.portal_record.filter(|p| {
            w.portal_row > 0
                && w.mode != Mode::Find
                && p.layout == w.layout
                && w.record() == Some(p.parent)
        });
        let row = row.and_then(|p| {
            if p.record == 0 {
                return Some((p.to, engine::CREATION_ROW));
            }
            let records = &db.table_of(p.to)?.records;
            // Where it was last, else searched.
            let last = db.windows.portal_row.map(|r| r.1);
            let last = last.filter(|&r| records.get(r).is_some_and(|x| x.id == p.record));
            let r = last.or_else(|| records.iter().position(|x| x.id == p.record))?;
            Some((p.to, r))
        });
        // Related fields read the active portal row of the front window.
        db.windows.portal_row = row;
        if row.is_none() {
            host.window().portal_row = 0;
        }
        let db = host.db();
        match layout_table(db, w.layout) {
            Some((to, t)) => (t.id, to, w.record().filter(|_| w.mode != Mode::Find)),
            None => (0, 0, None),
        }
    }

    /// The table and record field `f` stands for on the current record:
    /// what a calculation reading it sees ([`Database::field_record`]).
    pub(crate) fn field_record(host: &mut dyn Host, f: FieldRef) -> Result<(u32, usize), u32> {
        let (_, to, rec) = Self::context(host);
        let db = host.db();
        let t = db.table_of(f.to).ok_or(error::FIELD_MISSING)?.id;
        let rec = rec.ok_or(error::RECORD_MISSING)?;
        let r = db.field_record(to, rec, f.to);
        Ok((t, r.ok_or(error::RECORD_MISSING)?))
    }

    fn eval(&mut self, host: &mut dyn Host, frame: &mut Frame, c: &Calc) -> Result<Value, u32> {
        let (table, to, record) = Self::context(host);
        let w = host.window().clone();
        // SCH-05 v1.4 (X13): every open file's windows in stacking order,
        // front first, for `WindowNames` (the record's calculation fields
        // too, through the database).
        let own = w.host.file_name.clone();
        let mut all: Vec<(u64, String, String)> = std::iter::once(&w)
            .chain(self.windows.iter().rev())
            .map(|x| (x.z, own.clone(), x.name.clone()))
            .chain(host.other_windows().into_iter().map(|(f, n, z)| (z, f, n)))
            // SCR-16 W04: one with an empty title is not listed.
            .filter(|x| !x.2.is_empty())
            .collect();
        all.sort_by_key(|x| std::cmp::Reverse(x.0));
        let ws = &mut host.db().windows;
        ws.file = own;
        ws.all = all.into_iter().map(|(_, f, n)| (f, n)).collect();
        // The calculation fields read now see this window, not the one last
        // drawn (without its found set, as the application gives it).
        if ws.front.0.is_some() {
            let front = Window {
                found: Default::default(),
                saved: BTreeMap::new(),
                ..w.clone()
            };
            ws.front = engine::Front(Some(Arc::new(FrontWindow(front))));
        }
        let db = host.db();
        let layout = seen_layout(db, w.layout);
        let total = db.table(table).map_or(0, |t| t.records.len());
        let mut flags: HashMap<&'static str, Value> = HashMap::new();
        flags.insert("scriptparameter", frame.param.clone());
        flags.insert(
            "scriptresult",
            frame.result.clone().unwrap_or_else(Value::empty),
        );
        flags.insert("scriptname", Value::text(&*frame.name));
        // CAL-30 §2.3: a full-access script runs with [Full Access] (🔸 the
        // scripts it calls: their own setting).
        if self.full_access.contains(&frame.script) {
            flags.insert(
                "currentprivilegesetname",
                Value::text(cal01::privilege_set_get_name(1, "")),
            );
            flags.insert(
                "currentextendedprivileges",
                Value::text(db.full_access_extended()),
            );
        }
        flags.insert("lasterror", num(usize::from(self.session.last_error)));
        flags.insert("lasterrorlocation", Value::text(&self.last_error_location));
        flags.insert("lasterrordetail", Value::text(&self.error_detail));
        flags.insert(
            "transactionopenstate",
            num(self.transaction.is_some() as usize),
        );
        flags.insert(
            "reverttransactiononerrorstate",
            num(self.revert_on_error as usize),
        );
        flags.insert("scriptanimationstate", num(self.animation as usize));
        // SCH-08 §2.2 (CAL-32): the layout's menu set, empty for the
        // standard set; set 0 is the file's default (v1.1 §2.4).
        let set = w
            .menu_set
            .or_else(|| u32::try_from(layout?.menu_set).ok())
            .map(|s| fmstore::menus::layout_set(s, self.default_menu_set))
            .and_then(|s| self.menu_sets.get(&s));
        flags.insert(
            "custommenusetname",
            Value::text(set.map_or("", String::as_str)),
        );
        flags.insert("textrulervisible", num(w.ruler as usize));
        flags.insert(
            "requestomitstate",
            num(
                (w.mode == Mode::Find && w.requests.get(w.current_request).is_some_and(|r| r.omit))
                    as usize,
            ),
        );
        flags.insert("modifiedfields", Value::text(self.modified_fields(db)));
        flags.insert("quickfindtext", Value::text(&w.host.quick_find));
        flags.insert("triggerkeystroke", Value::text(&self.trigger.keystroke));
        flags.insert(
            "triggermodifierkeys",
            num(self.trigger.modifier_keys as usize),
        );
        flags.insert(
            "triggercurrentpanel",
            Value::text(&self.trigger.current_panel),
        );
        flags.insert(
            "triggertargetpanel",
            Value::text(&self.trigger.target_panel),
        );
        flags.insert(
            "triggerexternalevent",
            Value::text(&self.trigger.external_event),
        );
        flags.insert("lastmessagechoice", num(self.last_choice));
        flags.insert("errorcapturestate", num(self.session.capture as usize));
        flags.insert("allowabortstate", num(self.session.user_abort as usize));
        flags.insert("foundcount", num(w.found.len()));
        flags.insert("totalrecordcount", num(total));
        flags.insert(
            "recordnumber",
            num(if w.found.is_empty() { 0 } else { w.current + 1 }),
        );
        flags.insert(
            "recordid",
            num(record
                .and_then(|r| db.table(table)?.records.get(r).map(|r| r.id as usize))
                .unwrap_or(0)),
        );
        flags.insert("requestcount", num(w.requests.len()));
        if w.mode == Mode::Preview {
            // PRN-01 §2.2: the page shown.
            flags.insert("pagenumber", num(w.page + 1));
        }
        flags.insert("sortstate", num(w.sort_state()));
        let state = self.open_state(db, &w, table, record);
        flags.insert("recordopenstate", num(state));
        flags.insert("recordopencount", num(self.open_count(db, w.id)));
        let db: &Database = db;
        let mut env = ScriptEnv {
            locals: &mut frame.locals,
            globals: &mut self.session.globals,
            flags,
            seen: hostfns::Seen {
                db,
                window: &w,
                table,
                to,
                record,
                persistent: &self.more.persistent,
            },
            sources: &self.more.open_sources,
        };
        // The window's found set and sort: summary fields, GetSummary,
        // GetNthRecord.
        let scope = engine::Scope {
            found: Some(engine::FoundSet {
                table,
                records: &w.found,
                sort: &w.sort,
            }),
            self_value: None,
        };
        // A formula that cannot be read fails the step; one that gives an
        // error is « ? », and the step goes on with it (SCR-03 v1.2 §2.5,
        // H03: Set Variable, 0).
        let src = db.calc_source(&c.0, to).map_err(|e| e.code)?;
        let v = db.eval_source_scoped(&src, table, to, record, &scope, Some(&mut env));
        self.take_globals(host.db());
        Ok(v.unwrap_or_else(|_| Value::text("?")))
    }

    /// The `$$` variables calculation fields set since (CAL-03 §1), into
    /// the session's.
    pub fn take_globals(&mut self, db: &mut Database) {
        for (k, v) in db.windows.set.take() {
            db.windows.globals.insert(k.clone(), v.clone());
            self.session.globals.insert(k, v);
        }
    }

    fn eval_opt(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        c: &Option<Calc>,
    ) -> Result<Option<Value>, u32> {
        match c {
            Some(c) => self.eval(host, frame, c).map(Some),
            None => Ok(None),
        }
    }

    /// [`Self::eval_opt`] as text in the file's formats, empty without a
    /// calculation.
    fn eval_shown(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        c: &Option<Calc>,
    ) -> Result<String, u32> {
        let v = self.eval_opt(host, frame, c)?;
        Ok(v.map_or_else(String::new, |v| engine::stored_text(&v, &host.db().locale)))
    }

    /// Commits the record being edited (FileMaker does on navigation),
    /// after checking its fields' validation options: the error code of
    /// the first failing rule (509 not empty…) leaves the record open.
    fn commit(&mut self, host: &mut dyn Host) -> Result<(), u32> {
        self.commit_with(host, false)
    }

    /// `Get ( ModifiedFields )` (CAL-33 v1.2 §2.3): the fields of the
    /// record the script is editing that changed or were set (even to the
    /// value they had), with the stored calculations depending on them;
    /// for a new record, those given a value. Globals are left out, and
    /// on an existing record the modification auto-enter fields. One per
    /// line, in field-id order.
    // ponytail: only edits made by scripts open a record here; the app's
    // own typing is not seen until it hands its open record to the engine.
    fn modified_fields(&self, db: &Database) -> String {
        let Some((table, r, old)) = self.open.last() else {
            return String::new();
        };
        let Some(t) = db.table(*table) else {
            return String::new();
        };
        let Some(now) = t.records.get(*r) else {
            return String::new();
        };
        let values = |rec: Option<&engine::Record>, f: u32| -> Vec<(u32, String)> {
            rec.map(|rec| {
                rec.values
                    .iter()
                    .filter(|(k, v)| engine::split_rep_key(**k).0 == f && !v.is_empty())
                    .map(|(k, v)| (*k, v.clone()))
                    .collect()
            })
            .unwrap_or_default()
        };
        let written: Vec<u32> = self
            .written
            .iter()
            .filter(|w| (w.0, w.1) == (*table, *r))
            .map(|w| w.2)
            .collect();
        let deps = db.stored_dependents(*table, &written);
        let mut fields: Vec<&engine::Field> = t
            .fields
            .iter()
            .filter(|f| !f.def.global())
            .filter(|f| {
                written.contains(&f.id)
                    || deps.contains(&f.id)
                    || (values(Some(now), f.id) != values(old.as_ref(), f.id)
                        && !(old.is_some() && modification_stamp(f)))
            })
            .collect();
        fields.sort_by_key(|f| f.id);
        fields
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>()
            .join("\r")
    }

    /// Whether a script's transaction is open.
    pub fn in_transaction(&self) -> bool {
        self.transaction.is_some()
    }

    /// The window the open transaction was opened in.
    pub fn transaction_window(&self) -> Option<u32> {
        self.transaction.as_ref().map(|t| t.window)
    }

    /// Whether another run reverted the block of a paused one, which goes
    /// on after its end once resumed.
    pub fn block_reverted(&self) -> bool {
        !self.reverted.is_empty()
    }

    /// Auto-enter applies, unless Open Transaction skips it.
    fn auto_enter(&self) -> bool {
        !self.transaction.as_ref().is_some_and(|t| t.skip_auto)
    }

    /// Commits the changed records of other files: their files' validation,
    /// then the files are written; inside a transaction, by its commit.
    fn commit_foreign(&self, host: &mut dyn Host, skip: bool) -> Result<(), u32> {
        if !host.db().foreign_pending() {
            return Ok(());
        }
        let t = self.transaction.as_ref();
        let skip = skip || t.is_some_and(|t| t.skip_validation);
        let mut errs = host.db().validate_foreign(false);
        // Insert Text's fields, as in [`Self::commit_with`].
        if let Some(t) = t.filter(|t| !t.entered.is_empty()) {
            let entry = host.db().validate_foreign(true).into_iter();
            errs.extend(entry.filter(|(t2, r, e)| t.entered.contains(&(*t2, *r, e.field))));
        }
        if let Some((_, _, e)) = errs.iter().find(|(_, _, e)| rs::validates(skip, e.always)) {
            return Err(e.rule.code());
        }
        if self.transaction.is_some() {
            host.db().settle_foreign();
            return Ok(());
        }
        // Rows of this file deleted in this edit go with them.
        let own = |x: &(u32, u32, engine::Record)| fmp12::graph::external_source(x.1).is_none();
        match self.removed.iter().any(own) {
            true => host.save_all(&[]),
            false => host.save_external(),
        }
        .map_err(|e| e.0)
    }

    /// [`Self::commit_foreign`]: the front window's records of other files
    /// are open no more.
    fn commit_open_foreign(&mut self, host: &mut dyn Host) -> Result<(), u32> {
        self.commit_foreign(host, false)?;
        let me = host.window().id;
        for o in self.opened(me) {
            if fmp12::graph::external_source(o.0).is_some() {
                self.close_record(me, o.0, o.1);
            }
        }
        Ok(())
    }

    /// 301 when another window has one of `records` of `table` open.
    fn free(&self, host: &mut dyn Host, table: u32, records: &[usize]) -> Result<(), u32> {
        let me = host.window().id;
        for &r in records {
            let id = host.db().table(table).and_then(|t| t.records.get(r));
            let id = id.map(|r| r.id);
            let held = self.locks.holder(table, r as u32);
            if held.is_some_and(|w| w != me && self.windows.iter().any(|x| x.id == w))
                || id.is_some_and(|id| host.open_elsewhere(table, id))
            {
                return Err(fmstore::transactions::RECORD_LOCKED.into());
            }
        }
        Ok(())
    }

    /// Runs `f`, which changes many of the `records` of another file's
    /// `table`, then writes that file (inside a transaction, its commit
    /// does): with all of it, or nothing changes, when a record is open in
    /// another window, fails its validation (`skip` as in
    /// [`Self::commit_foreign`]) or the file cannot be written. Those the
    /// account may not change stay, as in this file
    /// ([`Database::last_denied`]).
    fn bulk_foreign(
        &mut self,
        host: &mut dyn Host,
        table: u32,
        records: &[usize],
        skip: bool,
        f: impl FnOnce(&mut Self, &mut dyn Host) -> Result<(), u32>,
    ) -> Result<(), u32> {
        self.free(host, table, records)?;
        self.commit_open_foreign(host)?;
        let (ids, was) = (foreign_ids(host.db()), host.db().external.clone());
        host.db().access.denied = None;
        host.db().foreign_batch(table, true);
        let r = f(self, host);
        host.db().foreign_batch(table, false);
        let denied = host.db().last_denied();
        let r = r.map_err(|e| denied.unwrap_or(e));
        if let Err(code) = r.and_then(|()| self.commit_foreign(host, skip)) {
            host.db().external = was;
            return Err(code);
        }
        self.moved_foreign(host, &ids);
        host.db().access.denied = denied;
        Ok(())
    }

    /// Replace Field Contents on field `f` of `records`
    /// ([`engine::replace::replaced_records`]).
    fn replace_contents(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        choice: &ReplaceChoice,
        f: FieldRef,
        records: &[(usize, usize)],
    ) -> Result<(), u32> {
        let to = Self::context(host).1;
        let auto_enter = choice.auto_enter;
        let w = host.window().clone();
        let db = host.db();
        let table = db.table_of(f.to).ok_or(error::FIELD_MISSING)?.id;
        let own = db.same_record(to, f.to);
        let rep = f.repetition.max(1).into();
        let key = engine::rep_key(f.field, rep);
        if choice.how == ReplaceHow::Calc {
            // Evaluated per record, with the script's variables.
            let c = choice.calc.as_ref().ok_or(error::NOT_GIVEN)?;
            let full = db.access.elevated;
            let (mut i, mut done) = (0, Ok(()));
            for &(parent, r) in records {
                // In the found set's order.
                while w.found.get(i).is_some_and(|&x| x != parent) {
                    i += 1;
                }
                host.window().current = i;
                if !own {
                    // 🔸 A related record is seen as the active portal row.
                    let id = host.db().table(table).and_then(|t| t.records.get(r));
                    let record = id.map_or(0, |x| x.id);
                    host.window().portal_row = 1;
                    host.window().portal_record = Some(PortalRecord {
                        to: f.to,
                        record,
                        portal: 0,
                        layout: w.layout,
                        parent,
                    });
                }
                host.db().access.elevated = full && !choice.typed;
                let v = self.eval(host, frame, c);
                host.db().access.elevated = full;
                let v = match v {
                    Ok(v) => v,
                    // An unreadable formula: on the first record.
                    Err(e) => {
                        done = Err(e);
                        break;
                    }
                };
                let with = ReplaceWith::Result(v);
                let _ = replace_field_contents(host.db(), table, &[r], key, &with, auto_enter);
            }
            let now = host.window();
            now.current = w.current;
            (now.portal_row, now.portal_record) = (w.portal_row, w.portal_record);
            return done;
        }
        if choice.how == ReplaceHow::Serial {
            if !engine::replace::takes_serials(db, table, f.field) {
                return Err(error::NOT_GIVEN);
            }
            // SCR-13 §2.2 through fmstore::runtime::fieldsteps.
            let (values, next) =
                fieldsteps::serials(&choice.initial, choice.increment, records.len());
            let mut n = 0;
            for (&(_, r), v) in records.iter().zip(values) {
                let with = ReplaceWith::Value(v);
                let db = host.db();
                n += replace_field_contents(db, table, &[r], key, &with, auto_enter)
                    .map_err(|_| error::FIELD_MISSING)?;
            }
            let db = host.db();
            if choice.update && n > 0 {
                db.set_next_serial(table, f.field, next);
            }
            return Ok(());
        }
        let with = ReplaceWith::Value(Self::current_contents(host, f)?);
        let records: Vec<usize> = records.iter().map(|x| x.1).collect();
        replace_field_contents(host.db(), table, &records, key, &with, auto_enter)
            .map_err(|_| error::FIELD_MISSING)?;
        Ok(())
    }

    /// « Current contents » of field `f`: the active portal row's, else the
    /// first related one's. As stored: a container's text is its file in
    /// the store.
    fn current_contents(host: &mut dyn Host, f: FieldRef) -> Result<String, u32> {
        let (table, r) = Self::field_record(host, f)?;
        let db = host.db();
        let seen = db.can_see(table, r, f.field);
        let text = db.stored_rep(table, r, f.field, f.repetition.max(1).into());
        Ok(text.filter(|_| seen).unwrap_or_default().to_string())
    }

    /// Commit Records; `skip` = "Skip data entry validation" (fields
    /// validated "always" are still checked).
    fn commit_with(&mut self, host: &mut dyn Host, skip: bool) -> Result<(), u32> {
        let me = host.window().id;
        let open = self.opened(me);
        if open.is_empty() {
            self.commit_foreign(host, skip)?;
            self.settle_removed(me);
            self.close_open(me);
            if let (t, _, Some(r)) = Self::context(host) {
                self.last_visited = Some((t, r));
            }
            return Ok(());
        }
        self.check_commit(host, &open, skip)?;
        self.commit_foreign(host, skip)?;
        for (table, r, old) in &open {
            let (shown, ..) = Self::context(host);
            let w = host.window();
            // Looked for only while the order holds.
            if shown == *table && w.sorted && !w.sort_stale {
                let (sort, kept) = (w.sort.clone(), w.sort_kept);
                let moves = match old {
                    Some(old) => sort_key_changed(host.db(), *table, *r, old, &sort),
                    // FND-04 §2.8 (M04): a new record goes to its sorted
                    // place when the order is kept.
                    None => kept,
                };
                if moves {
                    let w = host.window();
                    w.sort_stale = w.found.contains(r);
                }
            }
        }
        for o in &open {
            self.settle(host.db(), me, o);
        }
        self.settle_removed(me);
        self.close_open(me);
        // The application's own were committed with them.
        host.db().windows.made = self.related_made(host.db()).collect();
        self.edits.clear();
        Ok(())
    }

    /// The commit of an edit of window `me` that deleted portal rows.
    fn settle_removed(&mut self, me: u32) {
        let mine = self.removed.iter().filter(|x| x.0 == me);
        let mine: Vec<_> = mine.map(|x| (x.1, x.2.id)).collect();
        self.touched(me, mine, false);
    }

    /// What the commit of an open record leaves on it.
    fn settle(&mut self, db: &mut Database, me: u32, (table, r, old): &Opened) {
        let (table, r) = (*table, *r);
        // Counted when an existing record changed (`old` is `None` for
        // a record this edit created).
        // CAL-33 v1.2 §2.4: one per commit of a record a step wrote to,
        // even with the value it had.
        let wrote = self.written.iter().any(|w| (w.0, w.1) == (table, r));
        let now = db.table(table).and_then(|t| t.records.get(r));
        match old {
            Some(o) if wrote || now.is_some_and(|n| n.values != o.values) => {
                db.commit_record(table, r);
            }
            Some(_) => {}
            // A new record takes its on-commit serials (REC-06 §2.1),
            // unless auto-enter is skipped.
            None if self.auto_enter() => db.assign_serials(table, r, engine::When::Commit),
            None => {}
        }
        db.release(table, r);
        db.visit(table, r);
        self.last_visited = Some((table, r));
        let id = db.table(table).and_then(|t| t.records.get(r));
        let made = id.map(|x| (table, x.id));
        self.touched(me, made, old.is_none());
        db.windows.made.retain(|m| Some(*m) != made);
    }

    /// The validation a commit makes of the `open` records: the first
    /// failing rule's code.
    fn check_commit(&self, host: &mut dyn Host, open: &[Opened], skip: bool) -> Result<(), u32> {
        // They take their serials on commit, as in [`Self::settle`].
        let auto = self.auto_enter();
        let all: Vec<_> = (open.iter())
            .map(|(table, r, old)| (*table, *r, old.is_none() && auto))
            .collect();
        let skip = skip || self.transaction.as_ref().is_some_and(|t| t.skip_validation);
        let errs = host.db().validate_commits(&all, false);
        if let Some((.., e)) = errs.iter().find(|e| rs::validates(skip, e.2.always)) {
            return Err(e.rule.code());
        }
        // Fields Insert Text put in during a block: the data-entry rules
        // (REC-07 v1.3 §2.10, X44–X48).
        let entered = self.transaction.iter().flat_map(|t| &t.entered);
        let entered: Vec<_> = entered
            .filter(|e| all.iter().any(|x| (x.0, x.1) == (e.0, e.1)))
            .collect();
        if !entered.is_empty() {
            let errs = host.db().validate_commits(&all, true);
            let typed =
                |t: u32, r: usize, f: u32| entered.iter().any(|e| (e.0, e.1, e.2) == (t, r, f));
            if let Some((.., e)) = (errs.iter())
                .find(|(t, r, e)| typed(*t, *r, e.field) && rs::validates(skip, e.always))
            {
                return Err(e.rule.code());
            }
        }
        Ok(())
    }

    fn exec(
        &mut self,
        host: &mut dyn Host,
        code: &Code,
        pc: usize,
        frame: &mut Frame,
    ) -> Result<Flow, u32> {
        let (steps, l) = (&code.steps[..], &code.links);
        let s = &steps[pc];
        let after = |i: Option<usize>| Flow::Jump(i.map_or(usize::MAX, |e| e + 1));
        // The block steps (SCR-10); a condition that fails to evaluate, or
        // whose result is `?`, is true and leaves `Get ( LastError )`
        // (SCR-03 v1.2 §2.5).
        let test = |i: usize| match &steps[i].params {
            StepParams::Condition(c) => match self.eval_opt(host, frame, c) {
                Ok(Some(v)) => v.truth() || matches!(&v, Value::Text(t) if t == "?"),
                Ok(None) => false,
                Err(_) => true,
            },
            _ => false,
        };
        if let Some(next) = callstack::control(code, pc, test) {
            return Ok(Flow::Jump(next));
        }
        match (&s.params, s.id) {
            (_, id::COMMENT) => {}
            // 🔸 A script of another file: its number there means nothing
            // here (SCH-D6 R8). ponytail: that file's scripts are not run.
            (StepParams::PerformScript { .. }, _) if s.script_source().is_some() => {
                return Err(error::SCRIPT_MISSING);
            }
            (StepParams::PerformScript { script, parameter }, _) => {
                let p = self
                    .eval_opt(host, frame, parameter)?
                    .unwrap_or_else(Value::empty);
                // By name: the name's calculation at [130] (FORMAT.md §8).
                let script = match (script, s.raw_params.calc(2)) {
                    (None, Some(c)) => {
                        let name = self.eval(host, frame, &c)?.to_text();
                        self.script_named(&name)
                    }
                    (s, _) => *s,
                };
                let i = script
                    .and_then(|id| self.scripts.iter().position(|s| s.id == id))
                    .ok_or(error::SCRIPT_MISSING)?;
                // A script the account has no access to does not run.
                if host.db().script_access(self.scripts[i].id) == fmp12::security::NO_ACCESS {
                    return Err(engine::PRIVILEGES);
                }
                return Ok(Flow::Call(i, p));
            }
            (StepParams::ExitScript(c), _) => {
                let v = self.eval_opt(host, frame, c)?.unwrap_or_else(Value::empty);
                return Ok(Flow::Exit(v));
            }
            (_, id::HALT_SCRIPT) => return Ok(Flow::Halt),
            (StepParams::Switch(on), id::SET_ERROR_CAPTURE) => self.session.capture = *on,
            (StepParams::Switch(on), id::ALLOW_USER_ABORT) => self.session.user_abort = *on,
            (
                StepParams::SetVariable {
                    name,
                    value,
                    repetition,
                },
                _,
            ) => {
                // SCR-03 §2.5 (H03): a value that fails to evaluate is `?`,
                // with error 0.
                let v = match self.eval_opt(host, frame, value) {
                    Ok(v) => v.unwrap_or_else(Value::empty),
                    Err(_) => Value::text("?"),
                };
                let rep = self.repetition(host, frame, repetition)?.max(1);
                self.put_var(frame, name, rep, v);
            }
            (
                StepParams::SetField {
                    field,
                    value,
                    repetition,
                },
                _,
            ) => {
                let mut f = field.ok_or(error::FIELD_MISSING)?;
                // SCR-D2 R13, R15: the formula counts only when the step has
                // no fixed repetition; it comes before the value, cut to a
                // whole number. One the field has not: 111, nothing written.
                if f.repetition == 0
                    && let Some(c) = repetition
                {
                    let v = self.eval(host, frame, c).ok();
                    let n = v.and_then(|v| number(host.db(), &v)).unwrap_or(0.0);
                    f.repetition = match n.trunc() {
                        n if (1.0..=f64::from(u16::MAX)).contains(&n) => n as u16,
                        _ => return Err(error::REPETITION_MISSING),
                    };
                }
                // ERR-D1 R9: no calculation, nothing written.
                let v = self.eval_opt(host, frame, value)?;
                self.set_field(host, f, v.ok_or(error::COMMAND_INVALID)?)?;
            }
            (
                StepParams::InsertText {
                    target,
                    text,
                    select,
                },
                _,
            ) => match target {
                Target::Variable(name) => self.put_var(frame, name, 1, Value::text(text)),
                Target::Field(f) => {
                    // REC-07 v1.3 §2.10: in a block, Insert Text is data
                    // entry. « Always » rules are checked at the step, or
                    // at commit when the block skips validation; the
                    // others at commit.
                    self.entry_skip = self.transaction.as_ref().is_some_and(|t| t.skip_validation);
                    let r = self.insert_step(host, *f, text, *select);
                    self.entry_skip = false;
                    r?;
                    self.data_entry(host, *f);
                }
                Target::None => return Err(error::FIELD_MISSING),
            },
            (
                StepParams::Other,
                id::INSERT_CALCULATED_RESULT
                | id::INSERT_CURRENT_DATE
                | id::INSERT_CURRENT_TIME
                | id::INSERT_CURRENT_USER_NAME
                | id::PASTE,
            ) => {
                let v = match s.id {
                    id::INSERT_CALCULATED_RESULT => {
                        let c = calcs(s).into_iter().next().ok_or(error::UNAVAILABLE)?;
                        self.eval(host, frame, &c)?
                    }
                    id::INSERT_CURRENT_DATE => now(host, "CurrentDate"),
                    id::INSERT_CURRENT_TIME => now(host, "CurrentTime"),
                    id::INSERT_CURRENT_USER_NAME => now(host, "UserName"),
                    _ => Value::text(
                        host.clipboard()
                            .or_else(|| self.clipboard.clone())
                            // SCR-12 v1.2 F03: an empty one pastes nothing.
                            .filter(|c| !c.is_empty())
                            .ok_or(error::UNAVAILABLE)?,
                    ),
                };
                let select = s.options & fmp12::scripts::opt::SELECT != 0;
                let active = host.window().field;
                match (s.raw_params.text(32), s.inline_field().or(active)) {
                    (Some(name), _) => self.put_var(frame, &name, 1, v),
                    // SCR-12 §2.3: Paste at the selection.
                    (None, Some(f)) if s.id == id::PASTE => {
                        let text = engine::stored_text(&v, &host.db().locale);
                        self.clip_edit(host, f, s, editsteps::Edit::Paste(&text))?;
                        self.data_entry(host, f);
                    }
                    (None, Some(f)) => {
                        let text = engine::stored_text(&v, &host.db().locale);
                        self.insert_step(host, f, &text, select)?;
                        // CAL-11 §2.8. ponytail: kept only when the result is
                        // the whole value; one inserted within a text takes
                        // the formats around it.
                        if matches!(v.plain_ref(), Value::Styled { .. })
                            && let Some((t, r, key)) = Self::field_key(host, f)
                        {
                            host.db().store_styles(t, r, key, &v);
                        }
                        // 🔸 The date, time and user name steps.
                        if s.id == id::INSERT_CALCULATED_RESULT {
                            self.data_entry(host, f);
                        }
                    }
                    // SCR-12 §2.5: Paste with no active field is 3.
                    (None, None) if s.id == id::PASTE => return Err(error::UNAVAILABLE),
                    (None, None) => return Err(error::FIELD_MISSING),
                }
            }
            (StepParams::Other, id::SET_FIELD_BY_NAME) => {
                // ponytail: target name at position 0, value at 1, by
                // analogy with Set Variable; not checked in FileMaker.
                let mut c = calcs(s).into_iter();
                let name = c.next().ok_or(error::FIELD_MISSING)?;
                let value = c.next().ok_or(error::COMMAND_INVALID)?;
                let name = self.eval(host, frame, &name)?.to_text();
                let v = self.eval(host, frame, &value)?;
                let f = rs::field_named(&mut ByName { host }, &name)
                    .unwrap_or(Err(fmstore::runtime::FIELD_MISSING))
                    .map_err(u32::from)?;
                self.set_field(host, f, v)?;
            }
            (StepParams::Other, id::REPLACE_FIELD_CONTENTS) => {
                // Parameters (FORMAT.md §8): [129] k3 = with (1 current
                // contents, 2 serial numbers, 3 calculation),
                // [128] calculation, [130] increment, [131] initial value,
                // [132] update Entry Options, [133] use Entry Options,
                // [134] perform auto-enter.
                self.commit(host)?;
                let f = s.inline_field().ok_or(error::FIELD_MISSING)?;
                let to = Self::context(host).1;
                // 🔸 Find mode shows no record to replace in.
                if host.window().mode == Mode::Find {
                    return Err(error::RECORD_MISSING);
                }
                let db = host.db();
                if let Some(code) = db.write_error(f.to) {
                    return Err(code);
                }
                if !db.same_record(to, f.to) && !db.is_related(to, f.to) {
                    return Err(error::FIELD_MISSING);
                }
                let table = db.table_of(f.to).ok_or(error::FIELD_MISSING)?.id;
                // 🔸 A calculation or summary field: as Set Field (SCR-05).
                let field = db.table(table).and_then(|t| t.field(f.field)).cloned();
                let kind = field.as_ref().map(|x| x.kind);
                if kind.is_some_and(|k| k != fmp12::schema::FieldKind::Normal) {
                    return Err(fmstore::transactions::FIELD_NOT_MODIFIABLE.into());
                }
                let found = host.window().found.clone();
                let choice = self.chosen.take();
                // A step that does not say what to put there replaces
                // nothing without its dialog (SCR-D2 §2.6).
                let given = choice.is_some() || matches!(s.raw_params.byte(1), Some(1..=3));
                let choice = choice.unwrap_or_else(|| replace_choice(s, field.as_ref()));
                // SCR-13 v1.6: the menu command's dialog.
                let dialog = s.options & io::NO_DIALOG == 0;
                if dialog && !self.confirmed {
                    let ask = Ask::Replace {
                        field: (f.to, f.field),
                        current: Self::current_contents(host, f).unwrap_or_default(),
                        choice: choice.clone(),
                    };
                    let name = field.map_or(String::new(), |x| x.name);
                    let q = replace_question(&name, found.len());
                    if let Some(q) = self.confirm(dialog, &q, "Replace", ask) {
                        return Ok(q);
                    }
                }
                if !given {
                    return Err(error::NOT_GIVEN);
                }
                let records = engine::replace::replaced_records(host.db(), to, &found, f.to);
                if host.db().foreign(table).is_none() {
                    self.replace_contents(host, frame, &choice, f, &records)?;
                    return Ok(Flow::Next);
                }
                let changed: Vec<usize> = records.iter().map(|x| x.1).collect();
                self.bulk_foreign(host, table, &changed, false, |e, host| {
                    e.replace_contents(host, frame, &choice, f, &records)
                })?;
            }
            (StepParams::Other, id::PERFORM_FIND_REPLACE) => {
                // SCR-12 §2.7: [128] k3 = operation (0 Find Next, 1
                // Replace & Find, 2 Replace, 3 Replace All) and find
                // calculation; [129] k3 = direction (0 forward, 1
                // backward, 2 all) and replace calculation; [130] across
                // the current record, [131] within the current field,
                // [132] match case, [133] whole word. « Within: current
                // field » searches the active field only (905 without one,
                // APP-D2 R7).
                // R26: nothing in Preview mode. 🔸 In Find mode it works on
                // the requests; that is not done, and no record changes.
                if matches!(host.window().mode, Mode::Preview | Mode::Find) {
                    return Err(error::UNAVAILABLE);
                }
                let active = host.window().field;
                self.commit(host)?;
                let p = &s.raw_params;
                let find = match p.calc(0) {
                    Some(c) => self.eval(host, frame, &c)?.to_text(),
                    None => String::new(),
                };
                let replace = match p.calc(1) {
                    Some(c) => self.eval(host, frame, &c)?.to_text(),
                    None => String::new(),
                };
                let q = FindReplace {
                    find,
                    replace,
                    match_case: p.byte(4) == Some(1),
                    whole_word: p.byte(5) == Some(1),
                };
                let dir = match p.byte(1) {
                    Some(1) => Direction::Backward,
                    Some(2) => Direction::All,
                    _ => Direction::Forward,
                };
                let current_only = p.byte(2) == Some(1);
                let current_field = p.byte(3) == Some(1);
                let (table, to, _) = Self::context(host);
                let w = host.window().clone();
                let records: Vec<usize> = if current_only {
                    w.found.get(w.current).copied().into_iter().collect()
                } else {
                    w.found.to_vec()
                };
                let db = host.db();
                let mut fields: Vec<u32> = seen_layout(db, w.layout)
                    .map(|l| {
                        l.objects
                            .iter()
                            .filter(|o| o.kind == 1)
                            // The record's own fields: a related one has a
                            // number that means another field here.
                            // ponytail: related fields are not searched.
                            .filter_map(|o| o.field.filter(|x| (x.0 & 0xFFF) as u32 == to))
                            .map(|x| x.1 as u32)
                            .collect()
                    })
                    .unwrap_or_default();
                if current_field {
                    let f = active.ok_or(error::NO_ACTIVE_FIELD)?;
                    // 🔸 A related field: not searched, so refused.
                    if f.to != to {
                        return Err(error::UNAVAILABLE);
                    }
                    fields = vec![f.field];
                }
                let op = p.byte(0).unwrap_or(0);
                if op != 0 && db.foreign(table).is_some() {
                    return Err(engine::FIELD_DENIED);
                }
                if op == 3 {
                    // « With dialog » is for Replace All only (APP-D2 R25).
                    let ask = Ask::ReplaceAll {
                        q: q.clone(),
                        current_only,
                        current_field,
                        dir,
                    };
                    let dialog = s.options & io::NO_DIALOG == 0;
                    let question = replace_all_question(&q);
                    if let Some(x) = self.confirm(dialog, &question, "OK", ask) {
                        return Ok(x);
                    }
                    let (free, held): (Vec<usize>, Vec<usize>) =
                        (records.into_iter()).partition(|&r| self.free(host, table, &[r]).is_ok());
                    let db = host.db();
                    let left = engine::replace::prohibited_hits(db, table, &free, &fields, &q);
                    engine::replace::replace_all(db, table, &free, &fields, &q);
                    if !engine::replace::hits(db, table, &held, &fields, &q).is_empty() {
                        return Err(error::LOCKED_LEFT);
                    }
                    if left > 0 {
                        return Err(error::FIELDS_LEFT);
                    }
                } else {
                    let start = (w.current > 0 && !current_only).then(|| Hit {
                        pos: w.current - 1,
                        field: u32::MAX,
                        range: usize::MAX..usize::MAX,
                    });
                    let hit = find_next(db, table, &records, &fields, &q, start.as_ref(), dir)
                        .ok_or(error::RECORD_MISSING)?;
                    let mut go = hit.pos;
                    if op != 0 {
                        self.free(host, table, &records[hit.pos..=hit.pos])?;
                        engine::replace::replace_hit(host.db(), table, &records, &q, &hit);
                    }
                    let db = host.db();
                    if op == 1 {
                        let after = Hit {
                            range: hit.range.start..hit.range.start + q.replace.len(),
                            ..hit.clone()
                        };
                        if let Some(h) =
                            find_next(db, table, &records, &fields, &q, Some(&after), dir)
                        {
                            go = h.pos;
                        }
                    }
                    if !current_only {
                        host.window().current = go;
                    }
                }
            }
            (StepParams::Other, id::RELOOKUP) => {
                self.commit(host)?;
                let f = s.inline_field().ok_or(error::FIELD_MISSING)?;
                let (table, _, _) = Self::context(host);
                let found = host.window().found.clone();
                let db = host.db();
                if let Some(code) = db.write_error(f.to) {
                    return Err(code);
                }
                if db.table_of(f.to).map(|t| t.id) != Some(table) {
                    return Err(error::FIELD_MISSING);
                }
                // SCR-13 v1.6: the menu command's question.
                let records = found.len();
                let field = db.table(table).and_then(|t| t.field(f.field));
                let field = field.map_or(String::new(), |x| x.name.clone());
                let q = relookup_question(&field, records);
                let ask = Ask::Relookup { field, records };
                if let Some(q) = self.confirm(s.options & io::NO_DIALOG == 0, &q, "OK", ask) {
                    return Ok(q);
                }
                if host.db().foreign(table).is_none() {
                    host.db().relookup(table, &found, f.field);
                    return Ok(Flow::Next);
                }
                self.bulk_foreign(host, table, &found, false, |_, host| {
                    host.db().relookup(table, &found, f.field);
                    Ok(())
                })?;
            }
            (StepParams::GoToLayout { dest, .. }, _) => {
                let target = self.layout_dest(host, frame, dest)?;
                // FileMaker 26: the one chosen in the list, or the original
                // one, is entered without access too, and shows nothing.
                self.enter_layout(host, target)?;
            }
            (
                StepParams::GoToRecord {
                    dest,
                    exit_after_last,
                    ..
                },
                _,
            ) => {
                let n = self.eval_dest(host, frame, dest)?;
                // PRN-01 §2.2: the pages of what is shown now.
                if host.window().mode == Mode::Preview && host.window().pages == 0 {
                    let pages = host.preview_pages();
                    host.window().pages = pages;
                }
                let w = host.window();
                // LAY-07 §2.4: in Preview it moves by page and keeps the
                // record.
                let (len, cur) = match w.mode {
                    Mode::Find => (w.requests.len(), w.current_request),
                    Mode::Preview => (w.pages, w.page),
                    Mode::Browse => (w.found.len(), w.current),
                };
                let target = foundsteps::record_target(n, len, cur);
                let exit = *exit_after_last && matches!(n, Dest::Previous | Dest::Next);
                // A record that does not exist: 101, the open record stays
                // open (REC-07 v1.3 X26).
                if target.is_none() && !exit {
                    return Err(error::RECORD_MISSING);
                }
                self.commit(host)?;
                let Some(to) = target else {
                    return Ok(after(l.end_loop(steps, pc)));
                };
                let w = host.window();
                let row = w.portal_record.filter(|_| w.portal_row > 0);
                match w.mode {
                    Mode::Find => w.current_request = to,
                    Mode::Preview => w.page = to,
                    Mode::Browse => w.current = to,
                }
                // The insertion point stays in the portal, on the record
                // now shown (FileMaker 26; 🔸 its first row).
                if let Some(p) = row.filter(|_| to != cur) {
                    let rows = self.portal_where(host, |_, o| o.id == p.portal);
                    self.enter_related(host, rows);
                }
            }
            (StepParams::GoToField { field, select }, _) => {
                let layout = host.window().layout;
                if field.is_some() && !layout_seen(host.db(), layout) {
                    host.window().field = None;
                    return Err(engine::PRIVILEGES);
                }
                // SCR-11 v1.3 §2.2: the repetition given, or 1, provided
                // some object on the layout shows it; otherwise 102 and no
                // field active, as for a field not on the layout (N06).
                let mut field = *field;
                if let Some(f) = &mut field {
                    let count = host
                        .db()
                        .table_of(f.to)
                        .and_then(|t| t.field(f.field))
                        .map_or(1, |d| d.def.max_repetitions());
                    // SCR-11 §2.2: by calculation when the step has no
                    // fixed one, as Set Field; not a repetition: 102.
                    if f.repetition == 0
                        && let Some(c) = s.raw_params.calc(10)
                    {
                        let v = self.eval(host, frame, &c).ok();
                        let n = v.and_then(|v| number(host.db(), &v)).unwrap_or(0.0);
                        // Past the field's last one when below 1.
                        f.repetition = if n < 1.0 { u16::MAX } else { n as u16 };
                    }
                    let rep = (f.repetition > 0).then_some(f.repetition);
                    let objs = field_objects(host, f.to, f.field);
                    let shows = |r| objs.iter().any(|&(a, n)| object_shows(a, n, r));
                    let Some(rep) = navsteps::wanted_repetition(rep, count, shows) else {
                        host.window().field = None;
                        host.window().portal_row = 0;
                        return Err(error::FIELD_MISSING);
                    };
                    f.repetition = rep;
                }
                if !host.go_to_field(field, *select) {
                    return Err(error::FIELD_MISSING);
                }
                if let Some(f) = field {
                    triggers::show_panels(host, triggers::shows_field(f));
                }
                host.window().field = field;
                host.window().object.clear();
                steps::leave_portal(host);
                self.enter_portal(host);
                match field {
                    Some(f) => {
                        // SCR-11 §2.2: in a portal's row the object is named
                        // too (`pt`), as Go to Portal Row leaves it unnamed.
                        if host.window().portal_row > 0 {
                            let o = field_object(host, f);
                            host.window().object = o.unwrap_or_default();
                        }
                        self.place_cursor(host, f, *select);
                    }
                    None => host.window().selection = (0, 0),
                }
            }
            (StepParams::GoToObject { name, repetition }, _) => {
                let n = self
                    .eval_opt(host, frame, name)?
                    .map(|v| v.to_text())
                    .unwrap_or_default();
                let r = match repetition {
                    Some(_) => {
                        // 0 and below are no repetition shown: 102.
                        let r = self.repetition(host, frame, repetition)?;
                        Some(u16::try_from(r.max(0)).unwrap_or(u16::MAX))
                    }
                    None => None,
                };
                // SCR-11 §2.4: case ignored; 5 for no name, 116 for none.
                let layout = host.window().layout;
                let named =
                    seen_layout(host.db(), layout).map_or(Err(error::OBJECT_MISSING as u16), |l| {
                        let all = l.objects.iter().map(|o| (o, Some(&o.name)));
                        navsteps::object_named(all, &n)
                            .map(|o| (o.name.clone(), o.field, o.repetitions))
                    });
                let (n, field, shown) = named.map_err(u32::from)?;
                // SCR-11 v1.4 §2.9: the repetition given, or the object's
                // first shown one; otherwise 102 and no field, object or
                // portal row active (N24).
                let mut rep = r.unwrap_or(1);
                if let Some((t, f, first)) = field {
                    let count = host
                        .db()
                        .table_of((t & 0xFFF) as u32)
                        .and_then(|t| t.field(f as u32))
                        .map_or(1, |d| d.def.max_repetitions());
                    let first = u16::try_from(first.max(1)).unwrap_or(1);
                    let shown = shown_repetitions(shown).0;
                    let Some(r) = navsteps::object_repetition(r, count, first, shown) else {
                        let w = host.window();
                        w.field = None;
                        w.object.clear();
                        w.portal_row = 0;
                        return Err(error::FIELD_MISSING);
                    };
                    rep = r;
                }
                if !host.go_to_object(&n, u32::from(rep)) {
                    return Err(error::OBJECT_MISSING);
                }
                triggers::show_panels(host, |o| o.name == n);
                host.window().object.clone_from(&n);
                // A field object becomes the active field.
                if let Some((t, f, _)) = field {
                    let f = FieldRef {
                        to: (t & 0xFFF) as u32,
                        field: f as u32,
                        repetition: rep,
                    };
                    host.window().field = Some(f);
                    steps::leave_portal(host);
                    self.place_cursor(host, f, false);
                } else if let Some(p) = self.portal_where(host, |_, o| o.name == n) {
                    // SCR-11 §2.4: a portal: its first reachable row, no
                    // field; none when nothing is related.
                    host.window().field = None;
                    let creates = false;
                    Self::enter_first_row(host, &steps::PortalRows { creates, ..p });
                }
            }
            (
                StepParams::ShowCustomDialog {
                    title,
                    message,
                    buttons,
                    inputs,
                },
                _,
            ) => {
                let mut d = Dialog {
                    title: self.eval_shown(host, frame, title)?,
                    message: self.eval_shown(host, frame, message)?,
                    ..Default::default()
                };
                let (mut commits, mut numbers) = (Vec::new(), Vec::new());
                for (i, b) in buttons.iter().enumerate() {
                    let t = self.eval_shown(host, frame, &b.label)?;
                    if !t.is_empty() {
                        d.buttons.push(t);
                        commits.push(b.commit);
                        numbers.push(i as u8 + 1);
                    }
                }
                if d.buttons.is_empty() {
                    d.buttons.push("OK".into());
                    commits.push(true);
                    numbers.push(1);
                }
                // SCR-21 v1.1 §2.3.1: up to three, a field or a variable.
                // v1.2 §2.3.2: each shows its target's value (an unset
                // variable shows empty).
                let mut targets = Vec::new();
                for i in inputs.iter().filter(|i| i.target != Target::None) {
                    let label = self.eval_shown(host, frame, &i.label)?;
                    let (f, value) = match &i.target {
                        // As its edit box shows it.
                        Target::Field(f) => {
                            let v = self.shown_field_value(host, *f).unwrap_or_default();
                            (*f, Self::edit_text(host, *f, &v))
                        }
                        Target::Variable(n) => {
                            let v = datafiles::variable(&self.session.globals, frame, n);
                            let text = engine::stored_text(&v, &host.db().locale);
                            (FieldRef::default(), text)
                        }
                        Target::None => continue,
                    };
                    d.inputs.push((f, label, value));
                    d.password.push(i.password);
                    targets.push(i.target.clone());
                }
                let inputs = targets;
                let commits = std::array::from_fn(|i| commits.get(i) == Some(&true));
                let numbers = std::array::from_fn(|i| numbers.get(i).copied().unwrap_or(0));
                d.commits = commits;
                return Ok(Flow::Suspend(
                    Suspend::Dialog(d),
                    Pending::Dialog {
                        inputs,
                        commits,
                        numbers,
                    },
                ));
            }
            (StepParams::Pause(duration), id::PAUSE_RESUME) => {
                let secs = match self.eval_opt(host, frame, duration)? {
                    Some(v) => number(host.db(), &v),
                    None => None,
                };
                return Ok(Flow::Suspend(Suspend::Pause(secs), Pending::Pause));
            }
            (_, id::NEW_RECORD) => {
                if host.window().mode == Mode::Find {
                    self.commit(host)?;
                    let w = host.window();
                    w.requests.push(Request::default());
                    w.current_request = w.requests.len() - 1;
                } else {
                    let layout = host.window().layout;
                    if !layout_seen(host.db(), layout) {
                        return Err(engine::RECORD_DENIED);
                    }
                    recordsteps::code(rs::new_record(&mut Recs::new(self, host)))?;
                }
            }
            (_, id::DUPLICATE_RECORD) => {
                if host.window().mode == Mode::Find {
                    self.commit(host)?;
                    let w = host.window();
                    let q = w
                        .requests
                        .get(w.current_request)
                        .cloned()
                        .ok_or(error::RECORD_MISSING)?;
                    w.requests.push(q);
                    w.current_request = w.requests.len() - 1;
                } else if let Some((to, r)) = Self::related_row(host) {
                    self.duplicate_row(host, to, r)?;
                } else {
                    recordsteps::code(rs::duplicate_record(&mut Recs::new(self, host)))?;
                }
            }
            (StepParams::Records { dialog, .. }, id::DELETE_RECORD) => {
                if host.window().mode == Mode::Find {
                    self.close_open(host.window().id);
                    let w = host.window();
                    if w.current_request < w.requests.len() {
                        w.requests.remove(w.current_request);
                    }
                    if w.requests.is_empty() {
                        w.requests.push(Request::default());
                    }
                    w.current_request = w.current_request.min(w.requests.len() - 1);
                } else if *dialog {
                    Self::context(host).2.ok_or(error::RECORD_MISSING)?;
                    let d = Dialog {
                        message: "Permanently delete this ENTIRE record?".into(),
                        buttons: vec!["Delete".into(), "Cancel".into()],
                        ..Default::default()
                    };
                    return Ok(Flow::Suspend(Suspend::Dialog(d), Pending::DeleteRecord));
                } else {
                    self.delete_current(host)?;
                }
            }
            (StepParams::Records { dialog, .. }, id::DELETE_ALL_RECORDS) => {
                let (table, _, _) = Self::context(host);
                // DEL-D1 R13, before the question: in Find mode the window
                // still holds the found set of before the find.
                let w = host.window();
                if w.mode != Mode::Browse || w.found.is_empty() {
                    return Err(error::UNAVAILABLE);
                }
                let found = w.found.clone();
                if *dialog {
                    return Ok(confirm_delete(
                        "Permanently delete ALL records in the found set?",
                        Pending::Delete {
                            table,
                            records: found.into_inner(),
                            cascade: true,
                        },
                    ));
                }
                self.delete_records(host, table, &found, true)?;
            }
            (p, id::REVERT_RECORD) => {
                let me = host.window().id;
                // 🔸 Nothing to lose, nothing asked.
                let dirty = !self.opened(me).is_empty() || self.removed.iter().any(|x| x.0 == me);
                let dialog = matches!(p, StepParams::Records { dialog: true, .. });
                let ask = Ask::Revert;
                if let Some(q) = self.confirm(dialog && dirty, REVERT_QUESTION, "Revert", ask) {
                    return Ok(q);
                }
                let own = |t: u32| fmp12::graph::external_source(t).is_none();
                let back = self.removed.iter().filter(|x| x.0 == me && own(x.1));
                let back = back.cloned().collect();
                let foreign = foreign_ids(host.db());
                recordsteps::code(rs::revert_record(&mut Recs::new(self, host)))?;
                self.moved_foreign(host, &foreign);
                self.put_back(host, back);
                host.window().portal_row = 0;
                if dirty {
                    // SCR-04 §2.4, G04: the field is left, then the event,
                    // once the values are back.
                    self.reverted_events = triggers::reverted(host);
                    host.window().leave_field();
                }
            }
            (
                StepParams::Commit {
                    skip_validation, ..
                },
                id::COMMIT,
            ) => {
                self.commit_with(host, *skip_validation)?;
                // SCR-12 §2.5 (E09, N0): no field is active after it.
                host.window().leave_field();
            }
            (_, id::COMMIT) => {
                self.commit(host)?;
                host.window().leave_field();
            }
            (StepParams::Mode { pause }, id::ENTER_BROWSE_MODE) => {
                self.commit(host)?;
                let w = host.window();
                w.mode = Mode::Browse;
                w.requests.clear();
                if *pause {
                    return Ok(Flow::Suspend(Suspend::Pause(None), Pending::Pause));
                }
            }
            (StepParams::Mode { pause }, id::ENTER_PREVIEW_MODE) => {
                self.commit(host)?;
                // PRN-01 §2.2: on page 1, the current record unchanged.
                if host.window().mode != Mode::Preview {
                    let pages = host.preview_pages();
                    let w = host.window();
                    (w.page, w.pages) = (0, pages);
                }
                host.window().mode = Mode::Preview;
                if *pause {
                    return Ok(Flow::Suspend(Suspend::Pause(None), Pending::Pause));
                }
            }
            (
                StepParams::Find {
                    restore,
                    requests,
                    pause,
                },
                id::ENTER_FIND_MODE,
            ) => {
                self.commit(host)?;
                let (_, to, _) = Self::context(host);
                let stored = self.requests(host, frame, to, requests);
                let w = host.window();
                // 🔸 Not seen with stored finds, Modify Last Find,
                // Constrain, Extend or Quick Find: they do not count.
                if let Some(t) = self.transaction.as_mut().filter(|_| w.mode != Mode::Find) {
                    *t.finds.entry(w.id).or_default() += 1;
                }
                w.mode = Mode::Find;
                w.requests = if *restore && !stored.is_empty() {
                    stored
                } else {
                    vec![Request::default()]
                };
                w.current_request = 0;
                // SCR-04 §2.3, §2.6 (ME): the first field is active.
                let field = w.field.or_else(|| steps::first_find_field(host));
                host.window().field = field;
                if let Some(f) = field {
                    self.place_cursor(host, f, false);
                }
                if *pause {
                    return Ok(Flow::Suspend(Suspend::Pause(None), Pending::Pause));
                }
            }
            (
                StepParams::Find {
                    restore, requests, ..
                },
                id::PERFORM_FIND,
            ) => {
                self.commit(host)?;
                let (_, to, _) = Self::context(host);
                let reqs = if *restore {
                    self.requests(host, frame, to, requests)
                } else {
                    host.window().requests.clone()
                };
                if reqs.iter().all(|r| r.criteria.is_empty()) {
                    return Err(error::NO_CRITERIA);
                }
                let found = engine::find_from(host.db(), to, &reqs);
                if let Ok(f) = &found {
                    host.find_performed(to, &reqs, f.len());
                }
                self.found(host, found, reqs)?;
            }
            (_, id::SHOW_ALL) => {
                self.commit(host)?;
                let (table, _, _) = Self::context(host);
                let w = host.window();
                let (found, current) = (w.found.clone(), w.current);
                let (all, current) = engine::show_all(host.db(), table, &found, current);
                let w = host.window();
                w.mode = Mode::Browse;
                w.found = all.into();
                w.current = current;
                w.sorted = false;
                w.sort.clear();
            }
            (_, id::SHOW_OMITTED) => {
                self.commit(host)?;
                let (table, _, _) = Self::context(host);
                let found = host.window().found.clone();
                let found = engine::show_omitted(host.db(), table, &found);
                let w = host.window();
                w.found = found.into();
                w.current = 0;
                w.sorted = false;
                w.sort.clear();
            }
            (_, id::OMIT_RECORD) => {
                self.commit(host)?;
                let w = host.window();
                if w.mode == Mode::Find {
                    if let Some(q) = w.requests.get_mut(w.current_request) {
                        q.omit = !q.omit;
                    }
                } else {
                    if w.current >= w.found.len() {
                        return Err(error::RECORD_MISSING);
                    }
                    let _ = engine::omit(&mut w.found, &mut w.current, 1);
                    w.unsort_empty();
                }
            }
            (StepParams::Records { count, .. }, id::OMIT_MULTIPLE) => {
                self.commit(host)?;
                let n = match self.eval_opt(host, frame, count)? {
                    Some(v) => number(host.db(), &v),
                    None => Some(1.0),
                };
                let w = host.window();
                // A script omits what remains past n (no dialog to refuse it).
                let n = foundsteps::omit_count(n, w.found.len(), w.current);
                if n > 0 {
                    let _ = engine::omit(&mut w.found, &mut w.current, n);
                    w.unsort_empty();
                }
            }
            (
                StepParams::Sort {
                    keys,
                    dialog,
                    restore,
                },
                id::SORT,
            ) => {
                self.commit(host)?;
                // SCR-15 §2.1: the keys count with « Specify sort order » only.
                let keys = if *restore { &keys[..] } else { &[] };
                may_sort(host.db(), keys.iter().map(|k| k.at()))?;
                if !keys.is_empty() {
                    let (table, to, _) = Self::context(host);
                    let mut found = host.window().found.clone();
                    engine::sort_stored(host.db(), to, &mut found, keys, false);
                    let fields = sort_fields(host.db(), table, keys.iter().map(SortKey::at));
                    let w = host.window();
                    w.reorder(found);
                    w.sorted = true;
                    w.sort_stale = false;
                    w.sort_kept = false;
                    w.sorted_now = true;
                    w.sort = fields;
                }
                // With dialog: the Sort Records dialog, on the stored order.
                if *dialog {
                    return Ok(Flow::Suspend(
                        Suspend::Ui(UiRequest::Sort),
                        Pending::Ui(UiPending::Done),
                    ));
                }
            }
            (_, id::UNSORT) => {
                self.commit(host)?;
                let w = host.window();
                let mut found = w.found.clone();
                found.sort_unstable();
                w.reorder(found);
                w.sorted = false;
                w.sort.clear();
            }
            (_, id::FREEZE_WINDOW) => host.freeze(),
            (_, id::REFRESH_WINDOW) => host.refresh(),
            (_, id::BEEP) => host.beep(),
            (_, accounts::CHANGE_PASSWORD) if s.options & io::NO_DIALOG == 0 => {
                return self.change_password_dialog(host, frame, s);
            }
            (_, accounts::RE_LOGIN) if s.options & io::NO_DIALOG == 0 => {
                return self.relogin_dialog(host, frame, s);
            }
            (
                _,
                accounts::CHANGE_PASSWORD
                | accounts::ADD_ACCOUNT
                | accounts::DELETE_ACCOUNT
                | accounts::RESET_ACCOUNT_PASSWORD
                | accounts::ENABLE_ACCOUNT
                | accounts::RE_LOGIN,
            ) => self.account_step(host, frame, s)?,
            (_, id::GO_TO_PORTAL_ROW) => {
                if !self.go_to_portal_row(host, frame, s)?
                    && let Some(end) = l.end_loop(steps, pc)
                {
                    return Ok(after(Some(end)));
                }
            }
            // Export Field Contents goes through the host UI (`exec_more`).
            (_, INSERT_PICTURE | INSERT_FILE) => self.container_step(host, frame, s)?,
            (_, x) if datafiles::handles(x) => return self.exec_files(host, frame, s),
            (_, x) if net::handles(x) => return self.exec_net(host, frame, s),
            _ => {
                return match self.exec_more(host, frame, s) {
                    Some(r) => r,
                    None => Err(host.other(s)),
                };
            }
        }
        Ok(Flow::Next)
    }

    fn truth(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        c: &Option<Calc>,
    ) -> Result<bool, u32> {
        Ok(self.eval_opt(host, frame, c)?.is_some_and(|v| v.truth()))
    }

    pub(crate) fn repetition(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        c: &Option<Calc>,
    ) -> Result<i64, u32> {
        Ok(match self.eval_opt(host, frame, c)? {
            // 🔸 The code; never another repetition's value replaced.
            Some(Value::Text(t)) if t == "?" => return Err(error::FIELD_MISSING),
            Some(v) => number(host.db(), &v).map_or(1, |n| n as i64),
            None => 1,
        })
    }

    fn eval_dest(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        d: &RecordDest,
    ) -> Result<Dest, u32> {
        Ok(match d {
            RecordDest::First => Dest::First,
            RecordDest::Last => Dest::Last,
            RecordDest::Previous => Dest::Previous,
            RecordDest::Next => Dest::Next,
            RecordDest::ByCalc(c) => {
                let v = self.eval(host, frame, c)?;
                Dest::Nth(number(host.db(), &v).unwrap_or(0.0))
            }
        })
    }

    /// The layout Go to Layout goes to; 0 when none is meant.
    pub(crate) fn layout_dest(
        &mut self,
        host: &mut dyn Host,
        frame: &mut Frame,
        dest: &LayoutDest,
    ) -> Result<u32, u32> {
        Ok(match dest {
            LayoutDest::Current => host.window().layout,
            LayoutDest::Original => frame.body.original_layout,
            LayoutDest::Layout(id) => *id,
            LayoutDest::NameByCalc(c) => {
                let name = self.eval(host, frame, c)?.to_text();
                let db = host.db();
                // FileMaker 26: 105 for one with no access.
                let all = db
                    .layouts
                    .iter()
                    .filter(|l| layout_seen(db, l.id))
                    .map(|l| (l.id, &l.name, l.is_layout()));
                navsteps::layout_named(all, &name).unwrap_or(0)
            }
            LayoutDest::NumberByCalc(c) => {
                // SCR-11 §2.1: text is converted to a number.
                let v = self.eval(host, frame, c)?;
                let db = host.db();
                let n = number(db, &v);
                let all = host_gets::numbered_layouts(db);
                let all = all.map(|l| (l.id, l.is_layout()));
                navsteps::layout_numbered(all, n).unwrap_or(0)
            }
        })
    }

    /// The front window shows `layout`, whatever the account's access to it:
    /// the step looks at that first.
    pub(crate) fn enter_layout(&mut self, host: &mut dyn Host, layout: u32) -> Result<(), u32> {
        self.commit(host)?;
        let current = host.window().layout;
        let db = host.db();
        let (to, new) = layout_table(db, layout).ok_or(error::LAYOUT_MISSING)?;
        let new = (to, new.id, new.records.len());
        let old = layout_table(db, current).map(|(to, t)| (to, t.id));
        if layout == current {
            return Ok(());
        }
        let w = host.window();
        w.layout = layout;
        w.panels.clear();
        w.menu_set = None;
        // Its pages are counted when asked for (0); the first one shows.
        (w.page, w.pages) = (0, 0);
        w.leave_field();
        if old.map(|o| o.0) == Some(to) {
            return Ok(());
        }
        if let Some(l) = w.take_left(to)
            && !w.saved.contains_key(&to)
            && let Some(s) = FoundState::left(host.db(), to, &l)
        {
            host.window().saved.insert(to, Arc::new(s));
        }
        host.window().change_occurrence(old, new);
        Ok(())
    }

    /// Stored find requests as engine requests from the layout's
    /// occurrence `to` (criteria on other tables as [`engine::related_key`]).
    fn requests(
        &self,
        host: &mut dyn Host,
        frame: &Frame,
        to: u32,
        stored: &[fmp12::scripts::FindRequest],
    ) -> Vec<Request> {
        let db = host.db();
        // SCR-15 §2.3 through fmstore's stored requests
        // ([`foundsteps::requests`]); every field has a key here.
        let stored: Vec<fmstore::scripts::StoredRequest> = stored.iter().map(Into::into).collect();
        let key = |f: fmstore::scripts::FieldRef| {
            let f: FieldRef = f.into();
            Ok::<_, std::convert::Infallible>(Some(criterion_key(db, to, f.to, f.field)))
        };
        let reqs = match foundsteps::requests(&stored, key) {
            Ok(Ok(r)) => r,
            _ => Vec::new(),
        };
        // FND-08 §2.3.1: criteria may include variables.
        let value = |name: &str, rep: i64| {
            callstack::variable(&self.session.globals, Some(&frame.locals), name, rep)
                .map_or_else(String::new, |v| db.typed_text(v))
        };
        let fill = |(k, c): (u32, String)| (k, with_variables(&c, &value));
        reqs.into_iter()
            .map(|(omit, criteria)| Request {
                omit,
                criteria: criteria.into_iter().map(fill).collect(),
            })
            .collect()
    }

    /// Insert Picture, Insert File (a file from the host into the step's
    /// field) and Export Field Contents (the field's file to the host).
    /// A stored path is read with no dialog (stored as a reference with
    /// option `0x800`); otherwise the host asks for the file.
    fn container_step(&mut self, host: &mut dyn Host, frame: &Frame, s: &Step) -> Result<(), u32> {
        if s.id != EXPORT_FIELD_CONTENTS {
            let f = file_target(host, s)?;
            let file = match self.insert_stored(host, frame, s) {
                Some(r) => {
                    let file = r?;
                    // REC-08 v1.5 (R07-R11): by reference, a file that is no
                    // picture is stored as a file, with error 735.
                    let odd = s.id == INSERT_PICTURE
                        && !file.path.is_empty()
                        && !fmstore::folderimport::is_picture(&file.data);
                    self.set_field(host, f, Value::Container(file))?;
                    return if odd {
                        Err(error::NOT_A_PICTURE)
                    } else {
                        Ok(())
                    };
                }
                None => {
                    let (name, data) = host
                        .pick_file(s.id == INSERT_PICTURE)
                        .ok_or(error::USER_CANCELED)?;
                    calc::value::Container {
                        name,
                        data,
                        ..Default::default()
                    }
                }
            };
            return self.set_field(host, f, Value::Container(file));
        }
        let f = s.inline_field().ok_or(error::FIELD_MISSING)?;
        let (t, r) = Self::field_record(host, f)?;
        let db = host.db();
        match db.value_rep(t, r, f.field, f.repetition.max(1) as u32) {
            Value::Container(mut c) if !c.data.is_empty() || !c.path.is_empty() => {
                if c.data.is_empty() {
                    c.data = io::read_reference(host, &c.path)?;
                    c.name = fmp12::containers::ref_name(&c.path).to_string();
                }
                if host.save_file(&c.name, &c.data) {
                    Ok(())
                } else {
                    Err(error::USER_CANCELED)
                }
            }
            _ => Err(error::DATA_MISSING),
        }
    }

    /// Current text of a field's repetition on the current record
    /// ([`Self::field_record`]), in the file's formats: what a step may
    /// write back ([`Database::field_text`]).
    fn field_value(&mut self, host: &mut dyn Host, f: FieldRef) -> Option<String> {
        let (t, r) = Self::field_record(host, f).ok()?;
        let rep = f.repetition.max(1).into();
        Some(host.db().field_text(t, r, f.field, rep))
    }

    /// The characters in field `f`'s edit box ([`Self::edit_text`]), or in
    /// the current request's criterion: what a selection counts.
    pub(crate) fn edit_len(&mut self, host: &mut dyn Host, f: FieldRef) -> usize {
        if host.window().mode == Mode::Find {
            let to = Self::context(host).1;
            let key = criterion_key(host.db(), to, f.to, f.field);
            let w = host.window();
            let q = w.requests.get(w.current_request);
            let c = q.and_then(|q| q.criteria.iter().find(|c| c.0 == key));
            return c.map_or(0, |c| c.1.chars().count());
        }
        let v = self.field_value(host, f);
        v.map_or(0, |v| Self::edit_text(host, f, &v).chars().count())
    }

    /// Field `f`, just made active, takes its own selection: all of it, else
    /// the insertion point at its end (SCR-12 §2.2, CAL-34 §2.1).
    pub(crate) fn place_cursor(&mut self, host: &mut dyn Host, f: FieldRef, all: bool) {
        let len = self.edit_len(host, f);
        host.window().selection = if all { (0, len) } else { (len, 0) };
    }

    /// Whether the account may see field `f` of the current record (or
    /// of its first related record).
    fn sees(host: &mut dyn Host, f: FieldRef) -> bool {
        Self::field_key(host, f).is_none_or(|(t, r, key)| host.db().can_see(t, r, key))
    }

    /// [`Self::field_value`] to give out (clipboard, files): empty where
    /// the account may not see it.
    fn shown_field_value(&mut self, host: &mut dyn Host, f: FieldRef) -> Option<String> {
        let v = self.field_value(host, f)?;
        Some(if Self::sees(host, f) {
            v
        } else {
            String::new()
        })
    }

    /// `v`, stored in field `f`, as its edit box shows it
    /// ([`Database::edit_text`]).
    fn edit_text(host: &mut dyn Host, f: FieldRef, v: &str) -> String {
        let db = host.db();
        let t = db.table_of(f.to).map_or(0, |t| t.id);
        db.edit_text(t, f.field, v)
    }

    /// The text to store for `typed` in field `f`'s edit box
    /// ([`Database::retyped`]); a find request keeps what is typed.
    fn retyped(&mut self, host: &mut dyn Host, f: FieldRef, typed: &str) -> Result<String, u32> {
        if host.window().mode == Mode::Find {
            return Ok(typed.to_string());
        }
        let was = self.shown_field_value(host, f).unwrap_or_default();
        let db = host.db();
        let t = db.table_of(f.to).map_or(0, |t| t.id);
        db.retyped(t, f.field, &was, typed)
            .map_err(|_| error::NOT_A_DATE)
    }

    /// Insert Text, Insert Calculated Result, Insert Current Date, Time
    /// and User Name (SCR-13): into a field that is not active and that no
    /// object of the layout shows, 102 and nothing written (v1.2 §2.3,
    /// V13); otherwise [`Self::insert`].
    fn insert_step(
        &mut self,
        host: &mut dyn Host,
        f: FieldRef,
        text: &str,
        select: bool,
    ) -> Result<(), u32> {
        may_insert(host, f)?;
        self.insert(host, f, text, select)
    }

    /// Insert steps (SCR-13 v1.1 §2.3, through fmstore's `editsteps`):
    /// all of the field with « select »; else at the selection of the
    /// active field, or at the end of a field that was not active, which
    /// becomes the active one. The record stays open.
    fn insert(
        &mut self,
        host: &mut dyn Host,
        f: FieldRef,
        text: &str,
        select: bool,
    ) -> Result<(), u32> {
        let action = fmstore::undo::Action::Typing;
        // Never over a value the account may edit but not see.
        if !select && !Self::sees(host, f) {
            return Err(engine::RECORD_DENIED);
        }
        let stored = self.field_value(host, f).unwrap_or_default();
        // 🔸 A container's text is its file's name: no text joins it, which
        // would lose the file.
        if !select && !stored.is_empty() && is_container(host, f) {
            return Err(error::UNAVAILABLE);
        }
        // The selection counts the edit box's text.
        let old = Self::edit_text(host, f, &stored);
        let len = u32::try_from(old.chars().count()).unwrap_or(u32::MAX);
        let w = host.window();
        let active = (w.field == Some(f)).then(|| {
            let (at, n) = w.selection;
            (at as u32 + 1, n as u32)
        });
        let sel = editsteps::target(select, active, len);
        let (mut new, at) = editsteps::splice(&old, sel, text);
        if old != stored && sel.1 < len {
            new = self.retyped(host, f, &new)?;
        }
        let zero = |(at, n): (u32, u32)| (at as usize - 1, n as usize);
        let sels = Some((zero(sel), zero((at, 0))));
        self.edit_field(host, f, Value::text(new), action, sels)?;
        let w = host.window();
        if active.is_none() {
            w.object.clear();
        }
        w.field = Some(f);
        w.selection = zero((at, 0));
        Ok(())
    }

    /// Whether `text` is out of field `f`'s range validated « always »
    /// without override: 503 from a Set Field step itself, nothing written
    /// (REC-07 v1.1 X17, X18; fmstore's runtime does the same).
    fn out_of_range(host: &mut dyn Host, f: FieldRef, v: &Value) -> bool {
        let db = host.db();
        let t = db.table_of(f.to);
        let Some((t, fd)) = t.and_then(|t| Some((t.id, t.field(f.field)?.clone()))) else {
            return false;
        };
        let o = fd.def.store_options();
        if !(o.in_range() && o.validate_always() && o.no_override()) {
            return false;
        }
        let text = db.store_value(t, f.field, v);
        !text.trim().is_empty()
            && !db.in_range(&fd, &engine::typed_in(&text, fd.data_type, &db.locale))
    }

    /// Set Field: the value as a whole, so its formats are the result's and
    /// none of those before (CAL-11 §2.6, §2.8).
    fn set_field(&mut self, host: &mut dyn Host, f: FieldRef, v: Value) -> Result<(), u32> {
        if let Some((t, r, key)) = self.put_field(host, f, &v)? {
            host.db().store_styles(t, r, key, &v);
        }
        Ok(())
    }

    /// Stores `v` in field `f`, what the text keeps of the old one keeping
    /// its formats; the value's place, `None` for a criterion.
    fn put_field(
        &mut self,
        host: &mut dyn Host,
        f: FieldRef,
        v: &Value,
    ) -> Result<Option<FieldKey>, u32> {
        let (_, to, _) = Self::context(host);
        let mode = host.window().mode;
        // Insert Text in a block that skips validation: checked at commit.
        let out_of_range = !self.entry_skip && Self::out_of_range(host, f, v);
        let db = host.db();
        if mode != Mode::Find
            && let Some(code) = db.write_error(f.to)
        {
            return Err(code);
        }
        let t = db.table_of(f.to).ok_or(error::FIELD_MISSING)?;
        let fd = t.field(f.field).ok_or(error::FIELD_MISSING)?;
        let kind = fd.kind;
        let tid = t.id;
        if mode != Mode::Find
            && matches!(
                kind,
                fmp12::schema::FieldKind::Calculated | fmp12::schema::FieldKind::Summary
            )
        {
            // REC-07 X09: a calculation cannot be set.
            return Err(fmstore::transactions::FIELD_NOT_MODIFIABLE.into());
        }
        if mode != Mode::Find && u32::from(f.repetition) > engine::repetitions(fd) {
            return Err(error::REPETITION_MISSING);
        }
        if mode != Mode::Find && out_of_range {
            return Err(engine::Rule::Range.code());
        }
        if mode == Mode::Find {
            let (key, text) = (criterion_key(db, to, f.to, f.field), db.typed_text(v));
            let w = host.window();
            let q = w
                .requests
                .get_mut(w.current_request)
                .ok_or(error::RECORD_MISSING)?;
            q.criteria.retain(|(x, _)| *x != key);
            q.criteria.push((key, text));
            return Ok(None);
        }
        let key = engine::rep_key(f.field, f.repetition.max(1) as u32);
        let r = match Self::field_record(host, f) {
            Err(error::RECORD_MISSING) => self.create_related(host, f, key)?,
            r => r?.1,
        };
        let db = host.db();
        // Before the record opens: a refused change leaves nothing behind.
        if let Some(code) = db.edit_denied(tid, r, &[key]) {
            return Err(code);
        }
        // Containers join the table's store (Base64Decode, Insert File…).
        let text = db.store_value(tid, f.field, v);
        if db.foreign(tid).is_some() {
            self.set_foreign(host, (tid, r, f.field), key, text)?;
            return Ok(Some((tid, r, key)));
        }
        let ti = db
            .tables
            .iter()
            .position(|t| t.id == tid)
            .ok_or(error::FIELD_MISSING)?;
        // Setting a global opens no record (REC-02 v1.1 §2.3), nor needs
        // a lock; a record another window holds gives 301 (REC-07 §2.5).
        if !db.tables[ti].is_global(key) {
            self.lock(host, tid, r).map_err(u32::from)?;
            // The record it was reached from stays open with it.
            let was = host.db().tables[ti].records[r].clone();
            host.db().hold(tid, r);
            self.reopen(tid, r, was);
        } else {
            // REC-02 v1.2 J02–J06: relationships see it at once, even with
            // the cursor in the field.
            host.db().tables[ti].held_globals.remove(&key);
        }
        // Lookups matching on the field copy again, stamps update (not
        // in a transaction that skips auto-enter).
        let auto = self.auto_enter();
        host.db().set_values_with(tid, r, &[(key, text)], auto);
        if !host.db().tables[ti].is_global(key) && !self.written.contains(&(tid, r, f.field)) {
            self.written.push((tid, r, f.field));
        }
        Ok(Some((tid, r, key)))
    }

    /// Set Field `f` with no related record, or on a portal's creation
    /// row: the related record it makes, when the relationship allows it
    /// (else 101); the creation row is then its record's. It is open with
    /// the layout's record, and reverted with it.
    fn create_related(&mut self, host: &mut dyn Host, f: FieldRef, key: u32) -> Result<usize, u32> {
        let (_, to, rec) = Self::context(host);
        let rec = rec.ok_or(error::RECORD_MISSING)?;
        let db = host.db();
        let t = db.table_of(f.to).ok_or(error::FIELD_MISSING)?;
        // A global needs no record.
        if t.is_global(key) || !db.related_keys_settable(to, f.to) {
            return Err(error::RECORD_MISSING);
        }
        let table = t.id;
        if db.field_access(table, f.field) != fmp12::security::MODIFIABLE {
            return Err(engine::FIELD_DENIED);
        }
        if !db.can(engine::Action::Create, table, None) {
            return Err(engine::RECORD_DENIED);
        }
        let auto = self.auto_enter();
        let r = db.new_related_record(to, rec, f.to, auto);
        let r = r.ok_or(error::RECORD_MISSING)?;
        if let Some(code) = db.edit_denied(table, r, &[key]) {
            db.drop_new(table, r);
            return Err(code);
        }
        let id = db.table(table).and_then(|t| t.records.get(r)).map(|x| x.id);
        self.open.push((table, r, None));
        let row = host.window().portal_record.as_mut();
        if let (Some(p), Some(id)) = (row.filter(|p| p.to == f.to && p.record == 0), id) {
            p.record = id;
        }
        host.db().windows.made.extend(id.map(|id| (table, id)));
        Ok(r)
    }

    /// A step put a value into field `f` as data entry (Insert Text,
    /// Insert Calculated Result, Paste): in a transaction, the data-entry
    /// rules are checked at commit (REC-07 v1.4 §2.10).
    fn data_entry(&mut self, host: &mut dyn Host, f: FieldRef) {
        if let (Some(t), Some((tid, r, _))) = (self.transaction.as_mut(), Self::field_key(host, f))
        {
            t.entered.push((tid, r, f.field));
        }
    }

    /// Set Field on record `(table, record, field)` of another file. A
    /// record of this file already open stays the open one: a commit or a
    /// revert takes both.
    fn set_foreign(
        &mut self,
        host: &mut dyn Host,
        (table, r, field): (u32, usize, u32),
        key: u32,
        text: String,
    ) -> Result<(), u32> {
        self.lock(host, table, r).map_err(u32::from)?;
        let was = host.db().table(table).and_then(|t| t.records.get(r));
        let was = was.cloned().ok_or(error::RECORD_MISSING)?;
        self.reopen(table, r, was);
        let auto = self.auto_enter();
        host.db().set_values_with(table, r, &[(key, text)], auto);
        if !self.written.contains(&(table, r, field)) {
            self.written.push((table, r, field));
        }
        Ok(())
    }

    /// The history key of field `f` on the current record (APP-04).
    fn field_key(host: &mut dyn Host, f: FieldRef) -> Option<FieldKey> {
        let (tid, r) = Self::field_record(host, f).ok()?;
        Some((tid, r, engine::rep_key(f.field, f.repetition.max(1) as u32)))
    }

    /// An editing step's change of field `f` (Cut, Paste, Clear, Insert):
    /// the step goes to the field (as fmstore's SCR-12 runtime), and the
    /// change joins the active field's undo history (APP-04). `sels`: the
    /// selection before and after (0-based), else the active field's, or
    /// the end, before and the end after.
    fn edit_field(
        &mut self,
        host: &mut dyn Host,
        f: FieldRef,
        v: Value,
        action: fmstore::undo::Action,
        sels: Option<((usize, usize), (usize, usize))>,
    ) -> Result<(), u32> {
        let before = self.field_value(host, f);
        self.put_field(host, f, &v)?;
        // ponytail: what a container held is not undone: its text here is
        // its file's name. Keep the value itself to bring it back.
        if is_container(host, f) {
            return Ok(());
        }
        let (Some(before), Some(key)) = (before, Self::field_key(host, f)) else {
            return Ok(());
        };
        let after = self.field_value(host, f).unwrap_or_default();
        let w = host.window();
        let (sel, now) = sels.unwrap_or_else(|| {
            let sel = if w.field == Some(f) {
                w.selection
            } else {
                (before.chars().count(), 0)
            };
            (sel, (after.chars().count(), 0))
        });
        w.field = Some(f);
        w.selection = now;
        if self.edits.top_key() != Some(&key) {
            self.edits.clear();
        }
        self.edits
            .push(action, key, (before, sel), (after, w.selection));
        Ok(())
    }

    /// Whether the active field is the one the undo history is of.
    fn in_edited_field(&self, host: &mut dyn Host) -> bool {
        self.edits.top_key().is_some_and(|top| {
            let f = host.window().field;
            f.and_then(|f| Self::field_key(host, f)) == Some(*top)
        })
    }

    /// Undo/Redo (step 45, APP-04 §2.4): the last change of the active
    /// field, its text and selection; `arg` 1 undo, 2 redo, 3 toggle.
    /// Nothing to do is not an error.
    fn undo_redo(&mut self, host: &mut dyn Host, arg: u16) {
        let here = host.window().field.and_then(|f| Self::field_key(host, f));
        if here.is_none() || self.edits.top_key() != here.as_ref() {
            return;
        }
        use fmstore::editing::UndoAction;
        let redo = match UndoAction::of(arg) {
            UndoAction::Redo => true,
            UndoAction::Toggle => self.edits.toggle_redoes(),
            UndoAction::Undo => false,
        };
        let e = if redo {
            self.edits.redo()
        } else {
            self.edits.undo()
        };
        let Some(e) = e else { return };
        let (t, r, key) = e.key;
        let (text, sel) = if redo { &e.after } else { &e.before }.clone();
        host.db().set_values(t, r, &[(key, text)]);
        host.window().selection = sel;
    }
}

/// A record of another file that is gone, by its id alone.
fn id_alone((table, id): (u32, u32)) -> (u32, engine::Record) {
    let r = engine::Record {
        id,
        ..Default::default()
    };
    (table, r)
}

/// Criterion `c` with its variables (`$name`, `$$name`, `$name[2]`)
/// replaced by `value`. A `$` with no name after it stays (`$12`); `\$`
/// is a plain `$`. 🔸 An unset variable is empty; a value is put as it is, its operators
/// working as typed ones.
fn with_variables(c: &str, value: &dyn Fn(&str, i64) -> String) -> String {
    let mut out = String::new();
    let mut rest = c;
    while let Some(i) = rest.find('$') {
        let (before, at) = rest.split_at(i);
        out.push_str(before);
        let sigil = 1 + usize::from(at[1..].starts_with('$'));
        let mut name = at[sigil..].char_indices();
        let word = |c: char| c.is_alphanumeric() || c == '_';
        // A dot is in a name only between two of its characters: `$a...$b`.
        let next = |i: usize| at[sigil + i + 1..].chars().next().is_some_and(word);
        let end = name.find(|&(i, c)| !(word(c) || c == '.' && next(i)));
        let end = sigil + end.map_or(at.len() - sigil, |(i, _)| i);
        let first = at[sigil..].chars().next();
        let escaped = before.chars().rev().take_while(|c| *c == '\\').count() % 2 == 1;
        if escaped || !first.is_some_and(|c| c.is_alphabetic() || c == '_') {
            out.push_str(&at[..sigil]);
            rest = &at[sigil..];
            continue;
        }
        rest = &at[end..];
        let index = rest.strip_prefix('[').and_then(|r| r.split_once(']'));
        let rep = match index.and_then(|(n, r)| Some((n.trim().parse::<i64>().ok()?, r))) {
            Some((n, r)) => {
                rest = r;
                n
            }
            None => 1,
        };
        out.push_str(&value(&at[..end], rep));
    }
    out + rest
}

/// The key of a criterion on `field` of occurrence `of` in a request of a
/// layout on occurrence `to`: the field of its table, else
/// [`engine::related_key`], also for a related occurrence of the same table
/// (a self-join).
pub fn criterion_key(db: &Database, to: u32, of: u32, field: u32) -> u32 {
    let table = |to: u32| db.table_of(to).map(|t| t.id);
    if of == to || (table(of) == table(to) && !db.is_related(to, of)) {
        field
    } else {
        engine::related_key(of, field)
    }
}

/// The calculations of a step's parameters, in position order.
/// An auto-enter modification date, time, timestamp, name or account
/// field: not listed by `Get ( ModifiedFields )` before the commit of an
/// existing record (CAL-33 v1.2 §2.3).
fn modification_stamp(f: &engine::Field) -> bool {
    use fmp12::schema::AutoStamp as A;
    matches!(
        f.def.auto_stamp(),
        Some(
            A::ModificationDate
                | A::ModificationTime
                | A::ModificationTimestamp
                | A::ModificationName
                | A::ModificationAccountName
        )
    )
}

fn calcs(s: &Step) -> Vec<Calc> {
    (0..16).filter_map(|p| s.raw_params.calc(p)).collect()
}

/// What Replace Field Contents step `s` on `field` stores.
fn replace_choice(s: &Step, field: Option<&engine::Field>) -> ReplaceChoice {
    let p = &s.raw_params;
    let (initial, increment) = match field {
        // "Use Entry Options": the field's next serial and increment.
        Some(fd) if p.byte(5) == Some(1) => (fd.def.serial_next.clone(), fd.def.serial_increment()),
        _ => (
            p.text(3).unwrap_or_else(|| "1".into()),
            // Four bytes (SCR-13 §2.1, V05); 0 in the other modes, whose
            // dialog proposes 1.
            p.number(2)
                .filter(|n| *n != 0 || p.byte(1) == Some(2))
                .unwrap_or(1),
        ),
    };
    ReplaceChoice {
        how: match p.byte(1) {
            Some(3) => ReplaceHow::Calc,
            Some(2) => ReplaceHow::Serial,
            _ => ReplaceHow::Current,
        },
        initial,
        increment: increment.into(),
        update: p.byte(4) == Some(1),
        calc: calcs(s).into_iter().next(),
        typed: false,
        auto_enter: p.byte(6).is_none_or(|b| b != 0),
    }
}

/// `Get ( flag )` for the current record (Insert Current Date…).
fn now(host: &mut dyn Host, flag: &str) -> Value {
    let (table, to, rec) = Engine::context(host);
    host.db()
        .eval_source(&format!("Get ( {flag} )"), table, to, rec)
}

/// Set Field By Name's names ([`rs::Names`]): any occurrence of the
/// file (a related field too), else the layout's; names trimmed, ASCII
/// case ignored.
struct ByName<'a> {
    host: &'a mut dyn Host,
}

impl rs::Names for ByName<'_> {
    type Field = FieldRef;

    fn field(
        &mut self,
        occ: Option<&str>,
        field: &str,
    ) -> Result<Option<FieldRef>, fmstore::records::RecordError> {
        let (_, here, _) = Engine::context(self.host);
        let db = self.host.db();
        let to = db.occurrences.iter().find(|o| match occ {
            Some(n) => o.name.eq_ignore_ascii_case(n.trim()),
            None => o.id == here,
        });
        let f = to.and_then(|to| {
            Some((
                to.id,
                db.table(to.base_table)?.field_by_name(field.trim())?.id,
            ))
        });
        Ok(f.map(|(to, field)| FieldRef {
            to,
            field,
            repetition: 1,
        }))
    }
}

/// FileMaker's delete confirmation: Delete (button 1), which does `p`, or
/// Cancel.
fn confirm_delete(message: &str, p: Pending) -> Flow {
    let d = Dialog {
        message: message.into(),
        buttons: vec!["Delete".into(), "Cancel".into()],
        ..Default::default()
    };
    Flow::Suspend(Suspend::Dialog(d), p)
}

/// The record ids of each of the other files' tables.
pub fn foreign_ids(db: &Database) -> Vec<(u32, Vec<u32>)> {
    let ids = |t: &engine::Table| (t.id, t.records.iter().map(|r| r.id).collect());
    let files = db.external.values().flatten();
    files.flat_map(|d| d.tables.iter().map(ids)).collect()
}

/// Removed records ([`Database::remove_records`]) by table, their indexes
/// sorted.
pub fn by_table(gone: &[(u32, usize, u32)]) -> BTreeMap<u32, Vec<usize>> {
    let mut v: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for &(t, r, _) in gone {
        v.entry(t).or_default().push(r);
    }
    v.values_mut().for_each(|d| d.sort_unstable());
    v
}

/// The index of record `r` once the (sorted) records `del` are removed;
/// `None` for one of them.
pub fn after_removal(del: &[usize], r: usize) -> Option<usize> {
    del.binary_search(&r).err().map(|n| r - n)
}

/// Whether record `r` of `table`, `old` before it was edited, has another
/// value in one of the fields `sort`.
pub fn sort_key_changed(
    db: &Database,
    table: u32,
    r: usize,
    old: &engine::Record,
    sort: &[u32],
) -> bool {
    let Some((t, now)) = db.table(table).and_then(|t| Some((t, t.records.get(r)?))) else {
        return false;
    };
    let edited: std::collections::BTreeSet<u32> = (old.values.iter())
        .filter(|(k, v)| now.values.get(k) != Some(v))
        .chain(
            now.values
                .iter()
                .filter(|(k, _)| !old.values.contains_key(k)),
        )
        .map(|(k, _)| engine::split_rep_key(*k).0)
        .collect();
    if edited.is_empty() {
        return false;
    }
    let deps = db.stored_dependents(table, &edited.into_iter().collect::<Vec<_>>());
    sort.iter().any(|f| {
        let key = engine::rep_key(*f, 1);
        // ponytail: an unstored calculation counts as changed with any
        // edit of its record; its value before the edit is not known.
        old.values.get(&key) != now.values.get(&key)
            || deps.contains(f)
            // ponytail: a related key as an unstored calculation: any edit
            // may have changed the match field (FND-04 §2.5).
            || t.field(*f).is_none()
            || (t.field(*f)).is_some_and(|f| f.calc.is_some() && !f.def.stored())
    })
}

/// The fields of `table` among sort keys, for [`Window::sort`].
pub fn sort_fields(db: &Database, table: u32, keys: impl Iterator<Item = FieldRef>) -> Vec<u32> {
    keys.filter(|f| db.table_of(f.to).is_some_and(|t| t.id == table))
        .map(|f| f.field)
        .collect()
}

#[cfg(test)]
mod tests;
