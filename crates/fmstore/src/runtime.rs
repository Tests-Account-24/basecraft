//! SCR-02 v1.0 (part 1), SCR-03 v1.1, SCR-05 v1.0, SCR-10 v1.0, SCR-13
//! v1.0, SCR-14 v1.0, SCR-15 v1.0 and REC-07 v1.2: a script interpreter
//! over the steps of SCR-01 v1.1.
//!
//! - [`Runtime`]: one file session. It owns the file, the global `$$`
//!   variables, `Get ( LastError )`, the error-capture flag, the
//!   transaction, the windows with their records and record locks, the
//!   alert and dialog logs and the call stack. [`Runtime::run`] performs a
//!   script.
//! - [`Calc`]: the caller's evaluator. The runtime never evaluates a
//!   formula; it hands [`crate::scripts::Calc`] parts to [`Calc::eval`]
//!   with itself, so the evaluator reads `Get ( ScriptParameter )`
//!   ([`Runtime::script_parameter`]), `Get ( ScriptResult )`,
//!   `Get ( ScriptName )`, `Get ( LastError )`,
//!   `Get ( TransactionOpenState )` and the `$` / `$$` variables
//!   ([`Runtime::variable`]). [`Calc::step`] runs the steps the runtime
//!   does not know (Enter Find Mode, Perform Find, …) through the public
//!   [`Runtime`] operations.
//!
//! The call stack, the variables, `Get ( LastError )`, error capture and
//! the block steps are [`callstack`]'s, which an engine on another
//! database shares; [`Runtime`] adds the file, windows and transactions.
//!
//! Call stack (SCR-02): an explicit frame stack, no recursion, so 100 000
//! nested *Exécuter script* need no native stack. Each frame has its
//! parameter, its own `$` locals and the last sub-script result. `$$` live
//! in the session. *Fin de script* pops one frame and hands its result to
//! the caller; *Interrompre script* clears the stack.
//!
//! Control (SCR-10): the block steps jump by their stored parameters
//! ([`crate::scripts::link_branches`]): a false If / Else If goes to the
//! next Else If (tested in turn), Else or End If; an Else If or Else
//! reached after a branch ran goes past the End If; a true Exit Loop If
//! goes past its End Loop; End Loop goes back after its Loop.
//!
//! Transactions (REC-07 v1.2): one per session, so a sub-script sees the
//! caller's block (§2.7). An error that reverts it in a sub-script drops
//! the frames above the one that opened the block, which goes on after
//! its *Valider la transaction*. A block whose script ends (*Fin de
//! script*, *Interrompre script*, or the last step) while open is
//! reverted. Revert on error is on at the start of every script, and the
//! caller's setting comes back when a sub-script returns.
//!
//! Errors (SCR-03): every step sets `Get ( LastError )`, 0 on success,
//! except the control steps. *Exécuter script* sets 0 and the sub-script's
//! steps then set it, so the caller reads the sub-script's last error. One
//! error-capture flag for the whole stack, off at every launch (v1.1). With
//! capture off, an error other than 101 is logged as an [`Alert`]
//! (answered *Continuer*).
//!
//! Choices, each 🔸 or silent in the specs:
//! - If / Else If / Else / End If / Loop / Exit Loop If / End Loop leave
//!   `Get ( LastError )` unchanged (only If was observed); a disabled step
//!   is skipped and leaves it too; a step the runtime and [`Calc::step`]
//!   do not know also leaves it;
//! - Pause/Resume Script and Install OnTimer Script do nothing (error 0);
//!   Allow User Abort only sets [`Runtime::user_abort`] (on at launch);
//! - a script that ends without *Fin de script* gives an empty result;
//! - a calculation error in a step is that step's error (the step does
//!   nothing else); *Fin de script* then returns an empty result;
//! - *Ouvrir une transaction* while a block is open (only possible across
//!   scripts) keeps the first block;
//! - an alert is logged for every error but 101 when capture is off; only
//!   400 and 401 have a known text;
//! - *Définir rubrique* / *Insérer résultat du calcul*: the field must
//!   belong to the current window's table (no related records), else
//!   [`FIELD_MISSING`]; calculation and summary fields give 201; a range
//!   validation is checked when it is « always » without override,
//!   numerically (`,` or `.`), an empty value passing; uniqueness likewise
//!   at *Valider enreg./requêtes*, by exact text against the table's other
//!   records, whatever its « skip validation » option;
//! - *Définir rubrique par nom*: `occurrence::field` (or a bare field of
//!   the current table), names compared without case;
//! - moving to another record (*Afficher enreg/requête/page*, *Nouvel*
//!   / *Dupliquer enreg./requête*) commits the open one first; its error
//!   is the step's;
//! - *Supprimer enreg./requête* goes to the record at the same position,
//!   or the new last one; its dialog, when asked, is logged in
//!   [`Runtime::dialogs`] and answered *Supprimer*;
//! - the windows are a stack: a new window is in front, closing the front
//!   one drops its uncommitted values and its locks.
//!
//! File triggers (APP-02 §2.3), from [`Runtime::file_options`] (key
//! `02 18`, read by [`Runtime::new`]). Every triggered script runs at once
//! with an empty parameter, nested: the running script's frames,
//! transaction, error capture and last error are put aside and come back
//! after it. [`Runtime::open_file`] applies the open layout (bit `0040` on or off)
//! and runs OnFirstWindowOpen then OnWindowOpen; [`Runtime::close_file`]
//! runs OnWindowClose for each window, front first, then
//! OnLastWindowClose before the last one goes; New Window runs
//! OnWindowOpen in the new window, Close Window runs OnWindowClose in the
//! closing one ([`Runtime::new_window_run`], [`Runtime::close_window_run`]
//! and the steps). OnWindowTransaction runs after each commit: a record
//! committed outside a block, or *Valider la transaction*. In a script it
//! runs after the committing step; [`Runtime::run_pending`] runs the ones
//! left by commits made outside a script. Commits made by its own script
//! do not run it again. Choices (🔸): its « Nom de rubrique » is kept
//! raw and its JSON parameter is not built (empty); Close Window on the
//! last window closes the file (SCR-16 v1.1: [`Runtime::close_file`],
//! then [`Runtime::file_closed`] and the script ends); deleting a record
//! is not a commit; OnFileAVPlayerChange never runs (no media).
//!
//! Layout and object triggers (SCR-04 v1.1), from [`Runtime::triggers`]
//! (read by [`Runtime::new`], [`crate::triggers`]). A trigger runs as a
//! file trigger does, nested, with its parameter evaluated first, when the
//! window's mode (browse 01, find 02) is in its modes; fired by a script
//! step it is a sub-script for errors (v1.2 §2.7): `Get ( LastError )` 0
//! at its start, error capture shared, nothing restored, and the step's
//! `Get ( LastError )` is its script's last error; an object trigger
//! belongs to the active object. `Get ( TriggerKeystroke )`
//! ([`Runtime::trigger_keystroke`]) is the key inside the keystroke
//! triggers only. A *Fin de script* result that is false cancels the
//! « before » events (keystrokes, validate, save, exit, commit, layout and
//! mode exit) and is ignored for the others (§2.4); a script ending
//! without a result goes on. The user's actions are the `user_*` methods
//! (for a UI layer) and [`Runtime::enter_browse_mode`]. Steps (§2.6): Go
//! to Field runs OnObjectExit for a field left then OnObjectEnter; Set
//! Field none; Go to Record, Commit Records, Go to Layout, Enter Find Mode,
//! Enter Browse Mode (55, SCR-11 v1.1) and Perform / Constrain / Extend Find (leaving find mode) as the user's
//! actions. Choices (🔸):
//! - OnObjectValidate and OnObjectSave run only for a field typed into
//!   ([`Active::modified`], set by [`Runtime::user_type`], never by a
//!   step), so a step leaving a field runs OnObjectExit only;
//! - Tab leaves the field, then enters the next one of the tab order
//!   (LAY-06, [`Runtime::user_tab`]); typing or Tab
//!   without an active field runs OnLayoutKeystroke only; in find mode the
//!   character is not stored;
//! - going to another record leaves the field, runs OnRecordCommit for an
//!   open record, then OnRecordLoad, and enters the field again
//!   (OnObjectEnter), from a step or the user; a layout change runs
//!   OnLayoutExit before leaving the field and the record;
//! - entering find mode makes the first field of the tab order active
//!   without OnObjectEnter; leaving it drops the active field before
//!   OnModeExit (so a refused OnModeExit leaves no field active); find
//!   mode entered again from find mode runs nothing;
//! - Revert runs its triggers only for an open record; a refused
//!   OnObjectExit there keeps the field active (the values are back);
//! - a refused trigger makes a step do nothing, with error 0;
//! - OnViewChange is never run (not seen, §2.2), nor are the events
//!   without a number; OnLayoutSizeChange's result is ignored;
//! - Go to Related Record and the open layout of [`Runtime::open_file`]
//!   change layout without triggers (not observed).
//!
//! Found sets (SCR-15, FND-05): each window has an [`fmfind::sort::FoundSet`]
//! (all records at the start, a new window copies its parent's) and,
//! in find mode, its requests ([`Window::find`]). Record steps move in it:
//! *Afficher enreg/requête/page* goes by position in the found set, a new
//! or duplicated record is added last (after the current one in a sorted
//! set, FileMaker 26), a deleted one leaves it.
//! `Get ( FoundCount )`, `Get ( RecordNumber )`, `Get ( RecordID )`,
//! `Get ( SortState )` and `Get ( WindowMode )` are [`Runtime::found_count`],
//! [`Runtime::record_number`], [`Runtime::record_id`],
//! [`Runtime::sort_state`] and [`Runtime::window_mode`]. Choices:
//! - the found-set steps commit the open record first;
//! - Perform Find / Constrain / Extend take the stored requests, else the
//!   find mode's; in browse mode without stored requests they go to
//!   [`Calc::step`]. They leave find mode, even when they fail; a failed
//!   find (400, 401) keeps the found set (FND-01 §2.8). The last find is
//!   the requests of the last of them, failed or not;
//! - *Mode Recherche* opens one empty request; *Modifier la recherche*
//!   opens the last find (one empty request when there is none). In find
//!   mode `Get ( FoundCount )` is the number of requests and
//!   `Get ( RecordNumber )` / `Get ( RecordID )` are 1 (SCR-15 F02, 🔸
//!   the current request); fields set in find mode are not criteria (not
//!   modelled);
//! - a criterion or sort key on an occurrence of another table: 102;
//!   other find alerts (V, T, N): 400 (🔸); a value-list sort key sorts
//!   ascending (its items are not read);
//! - Omit Record on an empty found set: 101; Omit Multiple's count is
//!   clamped to the records left (as its dialog does, FND-05 §2.2), a
//!   count below 1 omits nothing (🔸);
//! - Sort Records without a stored order sorts again by the last sort, or
//!   does nothing.
//!
//! Field steps (SCR-13): the insert steps replace the field's value
//! (« Sélectionner tout »; the insertion point is not modelled), then
//! commit the record (🔸 §2.2). Dates and times come from
//! [`Runtime::clock`], the user name from [`Runtime::user_name`].
//! *Remplacer contenu rubrique* goes through the found set in order,
//! committing each record, and comes back to the current record; « update
//! entry options » sets the field's next serial value after the last one
//! given. Insert From Index and Relookup go to [`Calc::step`].
//!
//! Navigation (SCR-11): each window keeps a found set per occurrence
//! ([`Window::saved`]) and an [`Active`] field, repetition, object and
//! portal row, read by `Get ( ActiveFieldName )` and the like. Choices,
//! each 🔸 or silent in the spec:
//! - an occurrence shown for the first time in a window shows all its
//!   table's records, unsorted (FileMaker 26); a record made joins, last,
//!   the other sets that hold all the others, in every window;
//!   changing layout commits the open record and leaves the active field;
//! - Go to Layout [chosen layout] whose entry is missing keeps the table
//!   and sets the layout (no error); [original layout] before any layout
//!   is 105; by name a separator never matches; by number a separator's
//!   position is 105;
//! - object names are read from the file (LAY-02 v1.4 §2.9, key `10`);
//!   [`Runtime::object_names`], filled by the caller, overrides them;
//! - Go to Field without a current layout accepts any field; with one, the
//!   field must have an object (LAY-02 field index), the first by object
//!   id; a repetition the object does not show becomes its first shown;
//! - a field inside a portal makes that portal active with row 0 (the
//!   portal whose field 6 is the object, else the first portal);
//! - portal rows are the related records sorted by the portal's sort
//!   (`05/<portal>/0A`); its filter is not applied (the runtime does not
//!   evaluate in another record's context); Go to Portal Row with no
//!   portal on the layout is 101; Next past the last row with « exit after
//!   last » leaves the portal, still 101;
//! - Go to Related Record onto a layout of another table than the related
//!   occurrence's is 414 and changes nothing (SCR-11 v1.2 §2.5; tables
//!   compared, 🔸 also for a chosen layout); without « show only », a
//!   chosen record outside the target's found set makes the related set
//!   its found set; window styles are not modelled; a missing
//!   relationship path is 101.
//!
//! Windows (SCR-16): each [`Window`] has a name (`None` = the file's),
//! a position and size, a zoom and a view. New Window comes in front;
//! `WindowNames` ([`Runtime::window_names`]) lists front first and leaves
//! out empty names. Sizes are raised to 136 × 144, positions may be
//! negative, an empty value leaves its value. A missing window by name is
//! 112. A name matches without regard to case, otherwise exactly, front-most
//! first (SCR-16 v1.1). Choices (🔸): « limit to
//! this file » changes nothing (one file); a new window copies its
//! parent's geometry and has no name of its own; Adjust Window « Resize
//! to Fit » only moves the window to 0, 0 (the layout's size is not
//! read); the text ruler is session-wide; CAL-32's per-window state
//! (style, UUID, bars, visibility, pages) is [`crate::windows::Chrome`];
//! Freeze / Refresh / Arrange / Scroll do nothing (error 0).
//!
//! SCR-20: the Open Menu Item steps log their name in
//! [`Runtime::dialogs`] (error 0, 🔸 not run in FileMaker). SCR-21:
//! Comment does nothing and leaves `Get ( LastError )`; Beep is logged in
//! [`Runtime::events`]; Show Custom Dialog asks [`Runtime::respond`] and
//! sets `Get ( LastMessageChoice )`, writing input 1 back only for a
//! button with « valider » (an answer without input text writes nothing);
//! codes 191–195 with empty options are refused with error 5.
//!
//! Data sources (SCH-05): Open File / Close File resolve the step's
//! source through [`Runtime::fs`] from [`Runtime::path`]'s folder
//! ([`Runtime::resolve_source`]). Choices (🔸): every open is hidden (no
//! window of another file is modelled); an empty variable gives 802 only
//! when no other line finds a file; Close File of a file not open is 0.
//!
//! Data files (SCR-17) go through [`Runtime::fs`] ([`MemFs`] for tests):
//! paths (part `0000`, key `82`) from this file's folder, no extension
//! added; the file id is part `0001`; the target variable part `0020`.
//! Ids count from 1 per session, a new one at each open; positions are
//! byte offsets from 0. Write is UTF-16 LE without BOM or UTF-8, LF for
//! the line feed; Read decodes lossily (U+FFFD, NUL kept). A format out of
//! range is refused with error 5 (FileMaker quits on it). Unknown id,
//! missing file: 100. Choices (🔸): the data to write, the amount to read
//! and Set Data File Position's new position are part `0002`, Rename's new
//! name part `0001`; Write writes at the position (overwriting, then
//! extending); a Read without amount returns the whole file from the start
//! and leaves the position at its end; a Read past the end returns what is
//! left (empty, error 0); « Octets » maps each byte to U+0000–U+00FF; Create
//! on an existing file keeps its content; Create without « create
//! folders » in a missing folder, Rename onto an existing name, Get File
//! Size of a missing file and a failed write: 100.
//!
//! Import / Export Records (IO-01, [`crate::textio`]): the file is the
//! step's path list (part `0000`, as SCR-17), the other options the
//! [`Transfer`] stored in the step node (v1.1 §2.6,
//! [`crate::textio::transfer_of`]). Both commit the open record
//! first. Export writes the front window's found set (the first path; a
//! failed write is 100); import adds one record per line to the front
//! window's table, with serials and auto-enter (as *Nouvel enreg.*),
//! without validation, and the imported records become the found set.
//! No file: 100, the found set unchanged. A step without options: 5 (🔸).
//! XML export (IO-03) names the file with its extension and, with
//! « Formater selon le modèle actif », the current layout.
//! Excel export (IO-02, [`crate::xlsx`]) evaluates the *Options Excel*
//! calculations (sheet, title, subject, author) and dates the file with
//! [`Runtime::clock`]; a key `86` type code not known: 800, no file.
//! XML import (IO-03 v1.2 §2.4, [`Runtime::import_xml`],
//! [`crate::xmlimport`]): FMPXMLRESULT only (else 717), a file that does
//! not parse 718 (the parser's message in the alert), both leaving the
//! found set. COL `n` goes to the `n`-th target (none when that one is not
//! imported, IO-01 v1.2 §2.6.1), or by name (case-insensitive, 🔸) with [`BY_NAME`], unknown names skipped.
//! The DATA text is stored as it is (CR LF and LF as ¶), typed fields
//! reading it with the file's locale; a plain field keeps the first DATA,
//! a repeating field one DATA per repetition (🔸 not observed).
//!
//! *Sauvegarder en Excel* (IO-02 v1.1 §2.5, step 143,
//! [`crate::textio::save_excel_step`]): the browsed records (or only the
//! current one) through the Excel writer, the *Options Excel* of parts
//! `0000` and (🔸) `0002`–`0004`. The columns are the current layout's
//! field objects (duplicates included) in the order of IO-02 v1.3
//! §2.5.1: by top edge, then left edge; creation order, stacking order
//! and `FieldNames` play no part, related and (v1.5 §2.5.2) portal fields
//! included (🔸 v1.3's layout `P` put its portal column lower, one before
//! the last `t`). Ties keep stored object order. The header is
//! the field name for the layout's occurrence, `occurrence::field`
//! otherwise. A related field outside a portal gives the first related
//! record's value; a field in a portal gives the portal's rows (its sort;
//! every related record with a scroll bar, else, from its first row, at
//! most its row count, 🔸 X13 and X26's first portal: v1.5.1 has others
//! cut otherwise, and the application's own export cuts none;
//! 🔸 its filter is not applied), the first on the record's row, the
//! others on extra rows with only portal cells, also when the field lies
//! outside the portal's frame. On each of them a field of the layout's
//! occurrence repeats the record's value and one of a further occurrence
//! gives the first record related to the row's. No layout: no columns. No
//! path: 100 (as export).
//!
//! `.xlsx` import (IO-02 v1.1 §2.6, [`Runtime::import_xlsx`]): the first
//! sheet; row 1 is the field names (*Noms de rubrique*) or data (source
//! fields `f1`, `f2`…). With *Noms correspondants* each column goes to the
//! target field of the same name (case ignored, 🔸) mapped *Importer*;
//! otherwise column j to mapping entry j. One record per row (an empty row
//! too, 🔸), an absent cell leaves the field empty, values by
//! [`crate::xlsx::import_text`]; then as the text import (auto-enter, found
//! set = the new records). A file that is not an `.xlsx`: 800 (🔸).
//!
//! FileMaker import (IO-04, [`Runtime::import_filemaker`]): the source is
//! the path list (`.fmp12` added to a bare name, as SCH-05) read through
//! [`Runtime::fs`]. *Ajouter* creates one record per source record;
//! *Mettre à jour* updates the imported fields of every found record whose
//! match fields equal a source record's, then, with *Ajouter données
//! restantes*, adds the unmatched source records; *Remplacer* overwrites
//! the found set in order. The found set becomes the records added or
//! updated (*Remplacer*: the found set itself). An empty source value
//! clears an updated field; a record added by *Ajouter données restantes*
//! gets the match fields too (🔸). Auto-enter has no clock here, so the source's
//! creation and modification values are always kept; the per-field switch
//! (`F0`, `02` = perform the field's auto-enter options) is stored only. Errors (the found set and the records unchanged): no source file
//! or source occurrence 100; *Remplacer* with a count other than the found
//! set's [`IMPORT_COUNT_MISMATCH`] (🔸); *Mettre à jour* without a match
//! field or no source in key `86`: 5 (🔸; the dialog refuses it with
//! [`crate::textio::NO_MATCH_ALERT`]).
//!
//! Editing (SCR-12, [`crate::editing`]): the active field has a selection
//! ([`Active::selection`], characters from 1), read by
//! `Get ( ActiveSelectionStart )` / `Get ( ActiveSelectionSize )`
//! ([`Runtime::active_selection_start`], [`Runtime::active_selection_size`]).
//! Go to Field puts the insertion point at the end, or selects all with
//! « select entire contents ». Cut, Copy and Paste use
//! [`Runtime::clipboard`] ([`MemClipboard`] by default; the caller plugs
//! the system clipboard). Cut, Paste and Clear are recorded for Undo/Redo,
//! which restore the text and the selection. Without an active field the
//! editing steps give 3 and Undo/Redo 0, and the selection reads empty.
//! Commit Records leaves the active field (SCR-12 §2.5). Choices (🔸):
//! - Undo/Redo « Inverser » (toggle) redoes when the last change of the
//!   active field was undone, else undoes;
//! - a step naming a field goes to it first (as Go to Field, with its
//!   « select entire contents »); only a field of the window's own table
//!   is edited (a related field gives 3);
//! - Set Selection: an empty start is 1, an empty end gives an insertion
//!   point; a start outside 1 … length + 1 gives the insertion point at
//!   the end; the end is clamped to the length;
//! - Copy or Cut of an empty selection leaves the clipboard; Paste of an
//!   empty clipboard changes nothing; Clear of an insertion point changes
//!   nothing;
//! - a field entered by Go to Object or Go to Portal Row has the insertion
//!   point at the end;
//! - the undo history (APP-04, [`crate::undo`]) is the active field's:
//!   typing (and Insert Text into the active field) is one `Frappe` step,
//!   Cut, Paste and Clear one each; it is emptied when the field is left
//!   (Tab, a click, Commit Records, a mode or record change), not by the
//!   insert steps' own commit nor by Set Field (🔸, APP-04 §2.4);
//!   [`Runtime::undo_labels`] gives the menu items;
//! - Perform Find/Replace and the spelling steps (SCR-19) are logged in
//!   [`Runtime::events`] by their English name (Set Dictionary with its
//!   dictionary), error 0.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use cal01::Value;

/// The call stack, variables and error state ([`Runtime`] runs on it).
#[path = "callstack.rs"]
pub mod callstack;
pub use callstack::KEEPS_LAST_ERROR;
use callstack::{Session, Stack};

/// The data file steps' formats and positions (SCR-17).
#[path = "datasteps.rs"]
pub mod datasteps;
/// The editing steps' selections (SCR-12).
#[path = "editsteps.rs"]
pub mod editsteps;
/// Replace Field Contents' serial numbers (SCR-13).
#[path = "fieldsteps.rs"]
pub mod fieldsteps;
/// Go to Record's destination, Omit Multiple's count, stored sort orders
/// and requests (SCR-11, SCR-15).
#[path = "foundsteps.rs"]
pub mod foundsteps;
/// Go to Layout, Field, Portal Row, Object and Related Record (SCR-11).
#[path = "navsteps.rs"]
pub mod navsteps;
use editsteps::{Edit, clamp_selection, splice};
/// Show/Hide, View As and Set Zoom Level's parameters (SCR-16).
#[path = "windowsteps.rs"]
pub mod windowsteps;
use windowsteps::show_hide;
/// The record steps' rules (SCR-14; [`Runtime`] runs on them).
#[path = "recordsteps.rs"]
pub mod recordsteps;

/// FND-07: Quick Find (step 150, the layout setting).
#[path = "quickfind.rs"]
pub mod quickfind;
use fmfind::sort::{FoundSet, Order, SortKey, SortSpec};
use fmfind::{FindError, Request, Scope};
use fmlocale::LocaleElements;

use crate::editing::{
    CLEAR, COMMAND_UNAVAILABLE, COPY, CUT, Clipboard, EVENT_STEPS, MemClipboard, PASTE,
    SELECT_ALL_STEP, SET_DICTIONARY, SET_SELECTION, UNDO_REDO, UndoAction, dictionary, selects_all,
    undo_action,
};
use crate::fields::{DataType, Field, Kind as FieldKind, read_fields};
use crate::file_options::{FileOptions, read_file_options};
use crate::found::StoreTable;
use crate::layouts::{LayoutObjects, Object, PORTAL_SCROLL_BAR, read_objects, shown_repetitions};
use crate::occurrences::{SourcePath, read_occurrences, read_sources};
use crate::record::{Record, read_record};
use crate::records::{
    AutoContext, Browse, FieldInfo, RecordError, WriteWith, read_global_rep, record_ids,
    record_path, set_next_serial_value,
};
use crate::relations::{TableData, read_relationships, related_to_any, routes, table_data};
use crate::scripts::{
    self, ADJUST_WINDOW, ALLOW_FORMATTING_BAR, ALLOW_USER_ABORT, ARRANGE_ALL_WINDOWS, BEEP,
    CLOSE_DATA_FILE, CLOSE_FILE, CLOSE_WINDOW, COMMENT, COMMIT_RECORDS, COMMIT_TRANSACTION,
    CONSTRAIN_FOUND_SET, CREATE_DATA_FILE, DELETE_FILE, DELETE_RECORD, DUPLICATE_RECORD, END_LOOP,
    ENTER_BROWSE_MODE, ENTER_FIND_MODE, ENTER_PREVIEW_MODE, EXIT_AFTER_LAST, EXIT_SCRIPT,
    EXPORT_RECORDS, EXTEND_FOUND_SET, FLUSH_CACHE_TO_DISK, FREEZE_WINDOW, GET_DATA_FILE_POSITION,
    GET_FILE_EXISTS, GET_FILE_SIZE, GO_TO_FIELD, GO_TO_LAYOUT, GO_TO_OBJECT, GO_TO_PORTAL_ROW,
    GO_TO_RECORD, GO_TO_RELATED_RECORD, HALT_SCRIPT, HAS_AMOUNT, HAS_CALC, IMPORT_RECORDS,
    INSERT_CALC_RESULT, INSERT_CURRENT_DATE, INSERT_CURRENT_TIME, INSERT_CURRENT_USER, INSERT_TEXT,
    INSTALL_ONTIMER, LOOP, MODIFY_LAST_FIND, MOVE_RESIZE_WINDOW, NEW_RECORD, NEW_WINDOW,
    NEWLINE_OR_FOLDERS, NO_DIALOG, OMIT_MULTIPLE, OMIT_RECORD, OPEN_DATA_FILE, OPEN_FILE,
    OPEN_RECORD, OPEN_TRANSACTION, ObjRef, PAUSE, PERFORM_FIND, PERFORM_SCRIPT,
    READ_FROM_DATA_FILE, REFRESH_OBJECT, REFRESH_PORTAL, REFRESH_WINDOW, RENAME_FILE,
    REPLACE_FIELD_CONTENTS, REVERT_RECORD, REVERT_TRANSACTION, Replace, SAVE_RECORDS_AS_EXCEL,
    SCROLL_WINDOW, SELECT_ALL, SELECT_WINDOW, SET_DATA_FILE_POSITION, SET_ERROR_CAPTURE, SET_FIELD,
    SET_FIELD_BY_NAME, SET_NEXT_SERIAL, SET_REVERT_ON_ERROR, SET_SESSION_IDENTIFIER, SET_VARIABLE,
    SET_WINDOW_TITLE, SET_ZOOM_LEVEL, SHOW_ALL, SHOW_CUSTOM_DIALOG, SHOW_HIDE_MENUBAR,
    SHOW_HIDE_TEXT_RULER, SHOW_HIDE_TOOLBARS, SHOW_OMITTED, SORT_RECORDS, ScriptError, Step,
    TARGET_PART, UNSORT, VIEW_AS, WRITE_TO_DATA_FILE, is_on, related_of, replace_mode,
};
pub use crate::scripts::{
    commit_transaction, open_transaction, revert_transaction, set_revert_on_error,
};
use crate::textio::{
    ADD_REMAINING, AUTO_ENTER, BY_NAME, ExportOptions, Format, ImportOptions, Map, Method,
    Transfer, XmlMeta, display, encode, excel_options_of, export_fields, export_order_of,
    export_xml, format_of, related_rows, save_excel_of, transfer_of, write_text,
};
pub use crate::transactions::{FIELD_NOT_MODIFIABLE, RECORD_LOCKED, RECORD_MISSING};
use crate::transactions::{Flow, Locks, Transaction};
use crate::triggers::{
    ON_LAYOUT_ENTER, ON_LAYOUT_EXIT, ON_LAYOUT_KEYSTROKE, ON_LAYOUT_SIZE_CHANGE, ON_MODE_ENTER,
    ON_MODE_EXIT, ON_OBJECT_ENTER, ON_OBJECT_EXIT, ON_OBJECT_KEYSTROKE, ON_OBJECT_MODIFY,
    ON_OBJECT_SAVE, ON_OBJECT_VALIDATE, ON_RECORD_COMMIT, ON_RECORD_LOAD, ON_RECORD_REVERT,
    Triggers, read_triggers,
};
use crate::undo::Action;
use crate::update::Layout;
use crate::xlsx::{XlsxMeta, export_xlsx, import_text, read_sheet, source_names, xlsx_file};

/// *Exécuter script* with an unknown script (SCR-05 E01).
pub const SCRIPT_MISSING: u16 = 104;
/// *Exécuter la recherche* with an empty request (SCR-05 E02).
pub const EMPTY_REQUEST: u16 = 400;
/// *Exécuter la recherche* that matches no record (SCR-05 E02).
pub const NO_RECORDS: u16 = 401;
/// *Définir rubrique* outside a range validated « always » (SCR-05 E01).
pub const OUT_OF_RANGE: u16 = 503;
/// *Valider enreg./requêtes* with a duplicate in a field validated
/// « always » unique (SCR-05 E01).
pub const NOT_UNIQUE: u16 = 504;
/// 🔸 Not observed: a step naming a field that is not in the current
/// table (CAL's « field missing » code).
pub const FIELD_MISSING: u16 = 102;

/// Go to Layout: no such layout (SCR-11 §2.1).
pub const LAYOUT_MISSING: u16 = 105;
/// Go to Object: no object of that name (SCR-11 §2.4).
pub const OBJECT_MISSING: u16 = 116;
/// Go to Object with an empty name (SCR-11 §2.4).
pub const COMMAND_INVALID: u16 = 5;
/// Export Records with a key `86` type code the application does not
/// know (IO-02 §2.1): nothing is written.
pub const UNKNOWN_FILE_TYPE: u16 = 800;

/// What is active in a window (SCR-11): the field and its repetition, the
/// layout object, the portal and its row (0 = none).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Active {
    pub field: Option<scripts::FieldRef>,
    pub repetition: u16,
    pub object: Option<u32>,
    pub portal: Option<u32>,
    pub row: u32,
    /// SCR-12: the selection in the active field, (start, size) in
    /// characters from 1; (0, 0) = not placed (the end of the text).
    pub selection: (u32, u32),
    /// SCR-04: typed into since it was entered (OnObjectValidate and
    /// OnObjectSave run when it is left).
    pub modified: bool,
}

/// Where an editing change was made, for Undo/Redo (SCR-12 §2.4, APP-04):
/// window, record (table, id), field and repetition.
type EditKey = (u32, (u32, u32), Option<scripts::FieldRef>, u16);
/// A field's text and selection, before or after a change.
type EditState = (String, (u32, u32));

/// The dialog of *Supprimer enreg./requête* with dialog (SCR-14 §2.2),
/// answered *Supprimer*.
pub const DELETE_DIALOG: &str =
    "Souhaitez-vous supprimer définitivement la TOTALITE de cet enregistrement ?";

/// A step's field when it can be set: (id, field), else 102 or 201.
fn writable(target: Option<(u32, Field)>) -> Result<(u16, Field), u16> {
    let (id, field) = target.ok_or(FIELD_MISSING)?;
    let fid = u16::try_from(id).map_err(|_| FIELD_MISSING)?;
    if field.definition.and_then(|d| d.kind()) != Some(FieldKind::Standard) {
        return Err(FIELD_NOT_MODIFIABLE);
    }
    Ok((fid, field))
}

/// The caller's evaluator (fmformula / cal01 at a higher layer).
pub trait Calc {
    /// Evaluates `f` in the current context; `Err(code)` is the step's
    /// error.
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16>;
    /// `GetAsText`, for *Définir rubrique*, *Afficher enreg/requête/page*
    /// and *Définir valeur en série suiv.*.
    fn text(&self, v: &Value) -> String;
    /// The value as an If test.
    fn truth(&self, v: &Value) -> bool;
    /// A step the runtime does not run itself: `Some(error)` when known.
    fn step(&mut self, _step: &Step, _rt: &mut Runtime) -> Result<Option<u16>, RecordError> {
        Ok(None)
    }
}

/// An alert shown because error capture was off (SCR-03 §2.3), answered
/// *Continuer*.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    /// The script whose step failed.
    pub script: u32,
    pub code: u16,
    /// The text, when observed.
    pub text: Option<String>,
}

/// The alert a step asks for in place of its code's [`alert_text`], read
/// by the runtime after the step (`finish`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StepAlert {
    /// No alert at all (SCR-23 *Fermer le PDF* with no PDF).
    Silent,
    Text(String),
}

/// The alert text of `code`, when known (FND-01 §2.8, SCR-03 §2.3).
pub fn alert_text(code: u16) -> Option<String> {
    match code {
        NO_RECORDS => Some(FindError::NoRecords.to_string()),
        EMPTY_REQUEST => Some(FindError::EmptyRequest.to_string()),
        _ => None,
    }
}

/// A window: its record (and table), its layout and its found set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub id: u32,
    /// The current record; id 0 when the table has none.
    pub record: Browse,
    /// *Activer modèle*: the layout id only.
    pub layout: Option<u32>,
    /// The found set (FND-05); its current record is [`Window::record`].
    pub found: FoundSet,
    /// Find mode: its requests. `None` in browse mode.
    pub find: Option<Vec<Request>>,
    /// SCR-11: the active field, object and portal row.
    pub active: Active,
    /// SCR-11 §2.1: occurrences left → their table and found set.
    pub saved: BTreeMap<u32, (u32, FoundSet)>,
    /// SCR-16: the window's name; `None` = the file's name (the caller's
    /// default). `Some("")` after an empty Set Window Title.
    pub name: Option<String>,
    /// SCR-16: position and size, in points.
    pub top: i32,
    pub left: i32,
    pub width: i32,
    pub height: i32,
    /// SCR-16: `Get ( WindowZoomLevel )`, in percent.
    pub zoom: u16,
    /// SCR-16: `Get ( LayoutViewState )`: 0 form, 1 list, 2 table. Not
    /// saved (LAY-07): entering a layout sets its default view.
    pub view: u8,
    /// PRN-01: preview mode, `None` otherwise.
    pub preview: Option<Preview>,
    /// CAL-32: style, UUID, visibility, bars, menu set, pages reached.
    pub chrome: crate::windows::Chrome,
    /// SCH-05 v1.4: its place in the stacking order across files, higher
    /// in front ([`Runtime::all_windows`]).
    pub z: u64,
}

/// PRN-01 §2.2: a window in preview mode: its current page (from 1) and
/// page count ([`Runtime::paginate`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preview {
    pub page: usize,
    pub pages: usize,
}

/// SCR-16: the smallest window, width × height.
pub const MIN_WIDTH: i32 = 136;
pub const MIN_HEIGHT: i32 = 144;
/// SCR-16: no window of that name.
pub const WINDOW_MISSING: u16 = 112;
/// SCH-05: no file found for a data source.
pub const FILE_MISSING: u16 = 100;
/// SCH-05: a variable path that is empty.
pub const PATH_EMPTY: u16 = 802;

impl Window {
    /// A window on `record` with `found`, in browse mode, at SCR-16's
    /// measured window (🔸 1400 × 984 at 0, 0), 100 %, form view.
    fn new(id: u32, record: Browse, found: FoundSet) -> Self {
        Self {
            id,
            record,
            layout: None,
            found,
            find: None,
            active: Active::default(),
            saved: BTreeMap::new(),
            name: None,
            top: 0,
            left: 0,
            width: 1400,
            height: 984,
            zoom: 100,
            view: 0,
            preview: None,
            chrome: crate::windows::Chrome::default(),
            z: 0,
        }
    }
}

/// What Show Custom Dialog shows (SCR-21 §2.3), evaluated.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShownDialog {
    pub title: String,
    pub message: String,
    /// Buttons 1–3 by number (button 1 is the default, at the right).
    pub buttons: [Option<String>; 3],
    /// Input field 1: its label and the field's current value.
    pub input: Option<(String, String)>,
}

impl ShownDialog {
    /// The buttons as laid out, left to right: 3, 2, 1.
    pub fn left_to_right(&self) -> Vec<&str> {
        self.buttons
            .iter()
            .rev()
            .flatten()
            .map(String::as_str)
            .collect()
    }
}

/// The user's answer to a [`ShownDialog`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DialogAnswer {
    /// The button clicked, 1–3.
    pub button: u8,
    /// The text in input field 1; `None` = left as shown.
    pub input: Option<String>,
}

/// SCH-05: the file system the data sources are resolved in; SCR-17:
/// the data files. The writing operations default to failing.
pub trait FileSystem {
    fn is_file(&self, path: &Path) -> bool;
    /// A file's bytes; `None` when it cannot be read.
    fn read(&self, _path: &Path) -> Option<Vec<u8>> {
        None
    }
    /// Writes a whole file, creating it; `false` on failure.
    fn write(&mut self, _path: &Path, _data: &[u8]) -> bool {
        false
    }
    fn remove(&mut self, _path: &Path) -> bool {
        false
    }
    fn rename(&mut self, _from: &Path, _to: &Path) -> bool {
        false
    }
    fn create_dir_all(&mut self, _path: &Path) -> bool {
        false
    }
    /// A folder's entries: (name, is a folder), in no given order;
    /// `None` when it is not a readable folder (IO-06).
    fn list_dir(&self, _path: &Path) -> Option<Vec<(String, bool)>> {
        None
    }
}

/// The real file system.
pub struct RealFs;

impl FileSystem for RealFs {
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }
    fn write(&mut self, path: &Path, data: &[u8]) -> bool {
        std::fs::write(path, data).is_ok()
    }
    fn remove(&mut self, path: &Path) -> bool {
        std::fs::remove_file(path).is_ok()
    }
    fn rename(&mut self, from: &Path, to: &Path) -> bool {
        std::fs::rename(from, to).is_ok()
    }
    fn create_dir_all(&mut self, path: &Path) -> bool {
        std::fs::create_dir_all(path).is_ok()
    }
    fn list_dir(&self, path: &Path) -> Option<Vec<(String, bool)>> {
        let entries = std::fs::read_dir(path).ok()?.flatten();
        let entry = |e: std::fs::DirEntry| {
            let name = e.file_name().into_string().ok()?;
            Some((name, e.file_type().ok()?.is_dir()))
        };
        Some(entries.filter_map(entry).collect())
    }
}

/// An in-memory file system: files by path, folders implied.
#[derive(Debug, Clone, Default)]
pub struct MemFs {
    pub files: BTreeMap<PathBuf, Vec<u8>>,
}

impl FileSystem for MemFs {
    fn is_file(&self, path: &Path) -> bool {
        self.files.contains_key(path)
    }
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        self.files.get(path).cloned()
    }
    fn write(&mut self, path: &Path, data: &[u8]) -> bool {
        self.files.insert(path.to_path_buf(), data.to_vec());
        true
    }
    fn remove(&mut self, path: &Path) -> bool {
        self.files.remove(path).is_some()
    }
    fn rename(&mut self, from: &Path, to: &Path) -> bool {
        match self.files.remove(from) {
            Some(d) => {
                self.files.insert(to.to_path_buf(), d);
                true
            }
            None => false,
        }
    }
    fn create_dir_all(&mut self, _path: &Path) -> bool {
        true
    }
    /// The folders are those of the files: a folder with no file under it
    /// does not exist.
    fn list_dir(&self, path: &Path) -> Option<Vec<(String, bool)>> {
        let mut out: Vec<(String, bool)> = vec![];
        for p in self.files.keys() {
            let Ok(rest) = p.strip_prefix(path) else {
                continue;
            };
            let mut c = rest.components();
            let Some(first) = c.next() else { continue };
            let e = (
                first.as_os_str().to_string_lossy().into_owned(),
                c.next().is_some(),
            );
            if !out.contains(&e) {
                out.push(e);
            }
        }
        (!out.is_empty()).then_some(out)
    }
}

/// An open data file (SCR-17): its path and byte position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataFile {
    pub path: PathBuf,
    pub pos: usize,
}

pub use datasteps::{
    READ_BYTES, READ_UTF8, READ_UTF16, WRITE_UTF8, WRITE_UTF16, decode_data, encode_data,
};

/// SEC-06: the check of [`Runtime::check_reference`].
pub type CheckReference = Box<dyn FnMut(&Path, bool) -> Result<(), u16>>;

/// A file opened through a data source (SCH-05 §2.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenFile {
    pub source: u32,
    pub path: PathBuf,
    /// Opened hidden: no window. Else one window, named after the file,
    /// in front of this file's (SCH-05 v1.2 X10), listed by
    /// [`Runtime::other_windows`]; the script stays in its own window.
    pub hidden: bool,
    /// SCH-05 v1.4: its window's place in the stacking order ([`Window::z`]).
    pub z: u64,
}

/// `p` with `.` and `..` resolved lexically.
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(out.components().next_back(), Some(Component::Normal(_))) =>
            {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// Where the full path `p` is on this computer. On a Mac, FileMaker's full
/// paths start with the disk's name (`/Macintosh HD/Users/…`), and macOS
/// has every disk in `/Volumes`. A path that names no disk stays as it is.
pub fn on_disk(p: PathBuf) -> PathBuf {
    let named = || {
        let mut rest = p.strip_prefix("/").ok()?.components();
        let disk = Path::new("/Volumes").join(rest.next()?);
        Some(std::fs::canonicalize(disk).ok()?.join(rest.as_path()))
    };
    let found = cfg!(target_os = "macos").then(named).flatten();
    found.unwrap_or(p)
}

/// SCH-05 §4: the local path of line `l`: `file:` from `dir`, the
/// current file's folder (`..` allowed), `filewin:` absolute, `filemac:`
/// on a Mac; `.fmp12` added when `ext` to a name that does not end so.
/// `fmnet:` and others: none.
pub fn source_path(dir: &Path, l: &SourcePath, ext: bool) -> Option<PathBuf> {
    let mut name = l.name.clone();
    if ext && !name.to_ascii_lowercase().ends_with(".fmp12") {
        name.push_str(".fmp12");
    }
    let folder = l.folder();
    let p = match l.scheme.to_ascii_lowercase().as_str() {
        "file" => dir.join(on_disk(folder.into())).join(name),
        "filemac" if cfg!(target_os = "macos") => dir.join(on_disk(folder.into())).join(name),
        "filewin" => {
            let f = folder.strip_prefix('/').unwrap_or(&folder);
            PathBuf::from(format!("{f}{name}"))
        }
        _ => return None,
    };
    Some(normalize(&p))
}

/// The local paths of `lines` in order ([`source_path`]), a variable
/// line read now through `var` (its value as text) as path lines, and
/// the error when none is found: 100, or 802 when a variable was empty.
pub fn source_candidates(
    dir: &Path,
    lines: &[SourcePath],
    ext: bool,
    var: &dyn Fn(&str) -> String,
) -> (Vec<PathBuf>, u16) {
    let mut code = FILE_MISSING;
    let mut out = vec![];
    for p in lines {
        let lines = if p.is_variable() {
            let v = var(&p.name);
            if v.trim().is_empty() {
                code = PATH_EMPTY;
                continue;
            }
            v.split(['\r', '\n'])
                .filter(|s| !s.trim().is_empty())
                .map(SourcePath::parse)
                .collect()
        } else {
            vec![p.clone()]
        };
        for l in lines.iter().filter(|l| !l.is_variable()) {
            // A dot is part of a name as well (`Clients.2024`): the name as
            // written first, then with the extension.
            if ext && Path::new(&l.name).extension().is_some() {
                out.extend(source_path(dir, l, false));
            }
            out.extend(source_path(dir, l, ext));
        }
        out.dedup();
    }
    (out, code)
}

/// The file of a data source's `lines` (SCH-05 §2.4): the first file
/// found in [`source_candidates`] order. None found: 100, or 802 when a
/// variable was empty (🔸 with other lines).
pub fn resolve_paths(
    dir: &Path,
    lines: &[SourcePath],
    var: &dyn Fn(&str) -> String,
    fs: &dyn FileSystem,
) -> Result<PathBuf, u16> {
    let (paths, code) = source_candidates(dir, lines, true, var);
    paths.into_iter().find(|p| fs.is_file(p)).ok_or(code)
}

/// Sets the given values of `g` (height, width, top, left) on `w`
/// ([`windowsteps::place`]).
fn place(w: &mut Window, g: [Option<i32>; 4]) {
    [w.height, w.width, w.top, w.left] = windowsteps::place([w.height, w.width, w.top, w.left], g);
}

/// A file name's stem.
fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What [`Runtime::clock`] gives: the date and time as text in the
/// file's locale, and the date as a CAL-15 day serial (finds' `//`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    pub date: String,
    pub time: String,
    pub today: i64,
}

/// The system clock in UTC, `dd/mm/yyyy` and `hh:mm:ss` (🔸 the time zone
/// and the locale's formats are not applied).
pub fn system_clock() -> Now {
    let secs = fmlocale::unix_now().as_secs();
    let today = cal15::cal::serial(1970, 1, 1) + i64::try_from(secs / 86_400).unwrap_or(0);
    let (y, m, d) = cal15::cal::ymd(today);
    let s = secs % 86_400;
    Now {
        date: format!("{d:02}/{m:02}/{y}"),
        time: format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
        today,
    }
}

/// A find alert as a step error.
fn find_code(e: &FindError) -> u16 {
    match e {
        FindError::NoRecords => NO_RECORDS,
        FindError::UnknownField(_) => FIELD_MISSING,
        _ => EMPTY_REQUEST,
    }
}

/// How deep trigger scripts may nest.
const MAX_FIRED: u32 = 64;

/// A call's own data: its steps, and the caller's revert on error, back
/// when the call goes.
struct Body {
    steps: Rc<[Step]>,
    caller_revert_on_error: bool,
}

type Frame = callstack::Frame<Value, Body>;

const NO_AUTO: AutoContext<'static> = AutoContext {
    user: "",
    account: "",
    date: "",
    time: "",
    timestamp: "",
};

/// IO-04: *Remplacer* with a source count other than the found set's
/// (🔸 the observed 727).
pub const IMPORT_COUNT_MISMATCH: u16 = 727;

/// How an import writes: auto-enter (no clock: a given value is kept)
/// with [`AUTO_ENTER`], none without.
pub(crate) fn import_how(o: &ImportOptions) -> WriteWith<'static> {
    WriteWith {
        auto: (o.options & AUTO_ENTER != 0).then_some(&NO_AUTO),
        ..WriteWith::default()
    }
}

/// A route between occurrences ([`Runtime::hops`]).
struct Hops {
    from: u32,
    path: Vec<crate::relations::RelDef>,
    owned: BTreeMap<u32, TableData>,
}

/// One file session.
pub struct Runtime {
    pub file: Vec<u8>,
    /// How the file is written.
    pub storage: Layout,
    scripts: BTreeMap<u32, (Rc<str>, Rc<[Step]>)>,
    /// `$$` variables, `Get ( LastError )`, error capture, user abort.
    session: Session<Value>,
    /// Alerts shown so far, oldest first.
    pub alerts: Vec<Alert>,
    /// Front window last; never empty.
    windows: Vec<Window>,
    pub locks: Locks,
    stack: Stack<Value, Body>,
    tx: Transaction,
    /// The stack depth of the frame that opened the block.
    tx_owner: usize,
    /// Dialogs shown so far (answered with their default), oldest first.
    pub dialogs: Vec<String>,
    /// The requests of the last Perform Find, Constrain or Extend.
    last_find: Vec<Request>,
    /// The file's locale, for finds and sorts (*fr_FR* by default).
    pub locale: &'static LocaleElements,
    /// Insert Current Date / Time and the finds' `//` ([`system_clock`]
    /// by default).
    pub clock: Box<dyn Fn() -> Now>,
    /// Insert Current User Name (`Get ( UserName )`).
    pub user_name: String,
    /// SCR-11 §2.4: (layout, object) → the object's name (*Nom* in the
    /// Position inspector), overriding the name stored in the file
    /// (LAY-02 v1.4 §2.9).
    pub object_names: BTreeMap<(u32, u32), String>,
    /// LAY-03: (layout, object) → a data format that overrides the
    /// object's stored key `0D` (§2.7); read by `GetLayoutObjectAttribute`.
    pub object_formats: BTreeMap<(u32, u32), cal01::display::FieldFormat>,
    /// NET-05: (layout, object) → the web viewer's page and history.
    pub web_viewers: BTreeMap<(u32, u32), crate::webviewer::Viewer>,
    /// NET-05: (layout, object) → the page's DOM after its scripts ran,
    /// from the host's browser engine (`content`); empty by default.
    pub web_content: Box<dyn Fn(u32, u32) -> String>,
    /// The front window's layout when [`Runtime::run`] started.
    start_layout: Option<u32>,
    /// APP-02: key `02 18`, `None` when absent (no trigger).
    pub file_options: Option<FileOptions>,
    /// Commits waiting for OnWindowTransaction.
    owt_pending: usize,
    /// OnWindowTransaction's script is running.
    in_owt: bool,
    /// Trigger scripts running inside one another.
    fired: u32,
    /// SCR-21: `Get ( LastMessageChoice )`.
    last_message_choice: u8,
    /// SCR-21: answers Show Custom Dialog (default: button 1, the input
    /// as shown).
    pub respond: Box<dyn FnMut(&ShownDialog) -> DialogAnswer>,
    /// SCR-21: Beep and other events with no visible effect, oldest first.
    pub events: Vec<String>,
    /// SCR-16 Show/Hide Text Ruler, Toolbars, Menubar; SCR-21 Allow
    /// Formatting Bar (🔸 application-wide).
    pub text_ruler: bool,
    /// SCR-21 Set Session Identifier.
    pub session_id: String,
    /// SCH-05: this file's path (its folder resolves `file:`; its stem is
    /// the first of `DatabaseNames`).
    pub path: PathBuf,
    /// SCH-05: where data sources are looked for ([`RealFs`] by default).
    pub fs: Box<dyn FileSystem>,
    /// SCH-05: files opened through data sources, in opening order.
    pub open_files: Vec<OpenFile>,
    /// SEC-06: checks a file about to be opened through a data source,
    /// given its path and *Gestion erreurs*; an error refuses the opening
    /// (see [`crate::fileaccess::check_stored`]). `None`: no check.
    pub check_reference: Option<CheckReference>,
    /// SCR-17: the open data files, by id.
    pub data_files: BTreeMap<u32, DataFile>,
    /// SCR-17: the last data file id given (a new one at each open).
    last_data_id: u32,
    /// SCR-12: the clipboard of Cut, Copy and Paste.
    pub clipboard: Box<dyn Clipboard>,
    /// SCR-12, APP-04: the field-editing undo history ([`crate::undo`]),
    /// of the active field only; emptied when the field is left.
    edits: crate::undo::History<EditKey, EditState>,
    /// SCR-04: layout (object `None`) and object triggers by (layout,
    /// object), read by [`Runtime::new`].
    pub triggers: Triggers,
    /// SCR-04: `Get ( TriggerKeystroke )`.
    keystroke: String,
    /// SCR-16 v1.1: a Close Window step closed the file's last window,
    /// which closed the file (the host closes it).
    pub file_closed: bool,
    /// SCR-04 v1.2 §2.7: a layout or object trigger fired by a script step
    /// runs as a sub-script for errors (no launch, `Get ( LastError )` 0).
    in_step_trigger: bool,
    /// The last error of such a trigger's script, which becomes the
    /// triggering step's `Get ( LastError )`.
    trigger_error: Option<u16>,
    /// The value of the *Fin de script* that ended the last script run at
    /// the top level, `None` without one (a trigger's result).
    exit_result: Option<Value>,
    /// SCR-23: the PDF in memory, kept across scripts.
    pub pdf: crate::pdfsteps::PdfSession,
    /// The current step's own alert ([`StepAlert`]), taken by `finish`.
    pub(crate) step_alert: Option<StepAlert>,
    /// SCR-18: the account catalogue the account steps act on (empty
    /// [`crate::accountsteps::MemAccounts`] by default).
    pub accounts: Box<dyn crate::accountsteps::AccountStore>,
    /// FND-08: the recent finds hidden for this session.
    pub find_session: crate::savedfinds::FindSession,
    /// FND-08 🔸: Perform Find steps set to a saved find, (script, step
    /// number) → find id; in memory only (the stored form is unknown).
    pub saved_find_steps: BTreeMap<(u32, u16), u32>,
    /// FND-08: the rows of the manager last opened by step 149.
    pub saved_finds_manager: Option<Vec<crate::savedfinds::ManagerRow>>,
    /// PLG-02: the plug-in setting, folder, loader and prompt answer.
    pub plugins: crate::plugins::PluginHost,
}

fn number(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse().ok()
}

impl Runtime {
    /// The scripts of `file` and one window on the first record of
    /// `table`.
    pub fn new(file: Vec<u8>, storage: Layout, table: u32) -> Result<Self, ScriptError> {
        let scripts = scripts::read_scripts(&file)?
            .into_values()
            .filter(|s| s.kind() == scripts::Kind::Script)
            .map(|s| (s.id, (Rc::from(s.name), Rc::from(s.steps))))
            .collect();
        let ids = record_ids(&file, table).map_err(|_| ScriptError::Malformed("table"))?;
        let first = ids.first().copied().unwrap_or(0);
        let file_options =
            read_file_options(&file).map_err(|_| ScriptError::Malformed("file options"))?;
        let triggers = read_triggers(&file).map_err(|_| ScriptError::Malformed("triggers"))?;
        Ok(Self {
            file,
            storage,
            scripts,
            session: Session::default(),
            alerts: vec![],
            windows: vec![Window::new(
                1,
                Browse::go(table, first),
                FoundSet::new(ids.into_iter().map(u64::from).collect()),
            )],
            locks: Locks::default(),
            stack: Stack::default(),
            tx: Transaction::new(),
            tx_owner: 0,
            dialogs: vec![],
            last_find: vec![],
            locale: fmlocale::fr_fr(),
            clock: Box::new(system_clock),
            user_name: String::new(),
            object_names: BTreeMap::new(),
            object_formats: BTreeMap::new(),
            web_viewers: BTreeMap::new(),
            web_content: Box::new(|_, _| String::new()),
            start_layout: None,
            file_options,
            owt_pending: 0,
            in_owt: false,
            fired: 0,
            last_message_choice: 0,
            respond: Box::new(|_| DialogAnswer {
                button: 1,
                input: None,
            }),
            events: vec![],
            text_ruler: false,
            session_id: String::new(),
            path: PathBuf::new(),
            fs: Box::new(RealFs),
            open_files: vec![],
            check_reference: None,
            data_files: BTreeMap::new(),
            last_data_id: 0,
            clipboard: Box::new(MemClipboard::default()),
            edits: crate::undo::History::default(),
            triggers,
            keystroke: String::new(),
            file_closed: false,
            in_step_trigger: false,
            trigger_error: None,
            exit_result: None,
            pdf: crate::pdfsteps::PdfSession::default(),
            step_alert: None,
            accounts: Box::new(crate::accountsteps::MemAccounts::default()),
            find_session: crate::savedfinds::FindSession::default(),
            saved_find_steps: BTreeMap::new(),
            saved_finds_manager: None,
            plugins: crate::plugins::PluginHost::default(),
        })
    }

    // ---- what calculations read ----

    /// `Get ( ScriptParameter )`; empty outside a script.
    pub fn script_parameter(&self) -> Value {
        self.stack.param().cloned().unwrap_or_else(Value::empty)
    }
    /// `Get ( ScriptResult )`: the last sub-script's result.
    pub fn script_result(&self) -> Value {
        self.stack.result().cloned().unwrap_or_else(Value::empty)
    }
    /// `Get ( ScriptName )`.
    pub fn script_name(&self) -> String {
        self.stack.name().to_string()
    }
    /// `Get ( LastError )`.
    pub fn last_error(&self) -> u16 {
        self.session.last_error
    }
    /// `Get ( AccountName )` (SEC-02 §2.3): as typed at login.
    pub fn account_name(&self) -> String {
        self.accounts.current_name()
    }
    /// `Get ( AccountPrivilegeSetName )` and `Get ( CurrentPrivilegeSetName )`:
    /// English for a standard set (SEC-02 §2.1); empty without an account.
    pub fn account_privilege_set_name(&self) -> String {
        self.accounts
            .current_privilege_set()
            .map_or_else(String::new, |p| p.get_name().to_string())
    }
    /// `Get ( AccountExtendedPrivileges )`.
    pub fn account_extended_privileges(&self) -> String {
        self.accounts
            .current_privilege_set()
            .map_or_else(String::new, |p| p.get_extended())
    }
    /// `Get ( TransactionOpenState )`.
    pub fn transaction_open_state(&self) -> u8 {
        self.tx.open_state()
    }
    pub fn error_capture(&self) -> bool {
        self.session.capture
    }
    /// *Autoriser l'annulation par l'utilisateur*.
    pub fn user_abort(&self) -> bool {
        self.session.user_abort
    }
    /// The call stack depth.
    pub fn depth(&self) -> usize {
        self.stack.depth()
    }
    /// A `$$` (session) or `$` (current script) variable; empty when unset.
    pub fn variable(&self, name: &str, rep: i64) -> Value {
        self.stack
            .variable(&self.session, name, rep)
            .cloned()
            .unwrap_or_else(Value::empty)
    }
    /// Sets a variable; a `$` outside a script is dropped.
    pub fn set_variable(&mut self, name: &str, rep: i64, v: Value) {
        self.stack.set_variable(&mut self.session, name, rep, v);
    }
    /// `Get ( FoundCount )`: the front window's found set, or its number
    /// of requests in find mode.
    pub fn found_count(&self) -> usize {
        let w = self.window();
        w.find.as_ref().map_or(w.found.records.len(), Vec::len)
    }
    /// `Get ( RecordNumber )`: the current record's position, 0 when the
    /// found set is empty; 1 in find mode.
    pub fn record_number(&self) -> usize {
        let w = self.window();
        if w.find.is_some() {
            1
        } else {
            w.found.record_number()
        }
    }
    /// `Get ( RecordID )`; 1 in find mode.
    pub fn record_id(&self) -> u32 {
        let w = self.window();
        if w.find.is_some() { 1 } else { w.record.id }
    }
    /// `Get ( SortState )`: 0 unsorted, 1 sorted, 2 partly sorted.
    pub fn sort_state(&self) -> u8 {
        self.window().found.state as u8
    }
    /// `Get ( WindowMode )`: 0 browse, 1 find, 2 preview (PRN-01).
    pub fn window_mode(&self) -> u8 {
        let w = self.window();
        if w.find.is_some() {
            1
        } else if w.preview.is_some() {
            2
        } else {
            0
        }
    }
    /// `Get ( PageNumber )` / `{{NuméroPage}}`: the current page in
    /// preview, `None` otherwise (PRN-01).
    pub fn page_number(&self) -> Option<usize> {
        self.window().preview.map(|p| p.page)
    }
    /// `Get ( PageNumber )` (CAL-32 §2.2): the preview page; outside
    /// preview the highest page reached + 1, 0 before any preview.
    /// last page shown is kept here.
    pub fn get_page_number(&self) -> usize {
        let w = self.window();
        w.preview
            .map_or_else(|| w.chrome.page_after_preview(), |p| p.page)
    }
    /// PRN-01: the front window's found set as pages, on its layout.
    pub fn paginate(&self) -> Result<Vec<crate::paginate::Page>, RecordError> {
        use crate::paginate::{PageSetup, paginate, report_parts};
        let st = StoreTable::read(&self.file, self.window().record.table, self.locale)?;
        let parts = self
            .current_layout()
            .and_then(|l| l.parts)
            .unwrap_or_default();
        let parts = report_parts(&parts, |f| {
            self.local_name(&st, f.occurrence, f.field).ok().flatten()
        });
        Ok(paginate(
            &parts,
            &st,
            &self.window().found,
            &PageSetup::default(),
        ))
    }
    /// *Mode Prévisualisation*: OnModeExit, the pages, OnModeEnter; on
    /// page 1, the current record unchanged. `false` when refused;
    /// nothing happens in preview mode.
    pub fn enter_preview_mode(&mut self, calc: &mut dyn Calc) -> Result<bool, RecordError> {
        if self.window().preview.is_some() {
            return Ok(true);
        }
        if !self.mode_exit(calc)? {
            return Ok(false);
        }
        self.front().find = None;
        let pages = self.paginate()?.len();
        self.front().preview = Some(Preview { page: 1, pages });
        self.mode_enter(calc)?;
        Ok(true)
    }
    /// The front window's found set, in order.
    pub fn found_ids(&self) -> Vec<u32> {
        let ids = &self.window().found.records;
        ids.iter().filter_map(|&r| u32::try_from(r).ok()).collect()
    }
    /// The front window.
    pub fn window(&self) -> &Window {
        &self.windows[self.windows.len() - 1]
    }
    /// The front window's layout entry (LAY-01): `None` without a layout
    /// or when the catalog `04` has no such layout.
    ///
    /// ponytail: reads the catalog on each call; cache it if Get-heavy
    /// scripts get slow.
    fn current_layout(&self) -> Option<crate::layouts::LayoutEntry> {
        let id = self.window().layout?;
        crate::layouts::read_layouts(&self.file)
            .ok()?
            .remove(&id)
            .filter(|l| l.kind() == crate::layouts::Kind::Layout)
    }
    /// `Get ( LayoutName )`.
    pub fn layout_name(&self) -> Option<String> {
        Some(self.current_layout()?.name)
    }
    /// `Get ( LayoutNumber )` (LAY-01 §2.4: separators counted, folders
    /// not).
    pub fn layout_number(&self) -> Option<u32> {
        crate::layouts::layout_number(&self.file, self.window().layout?)
            .ok()
            .flatten()
    }
    /// `Get ( LayoutTableName )`: the name of the layout's occurrence.
    pub fn layout_table_name(&self) -> Option<String> {
        let occ = self.current_layout()?.occurrence()?;
        Some(read_occurrences(&self.file).ok()?.remove(&occ)?.name)
    }
    /// `Get ( LayoutCount )`: layouts and separators.
    pub fn layout_count(&self) -> usize {
        crate::layouts::read_layout_list(&self.file).map_or(0, |l| l.len())
    }
    /// Every window, front last.
    pub fn windows(&self) -> &[Window] {
        &self.windows
    }
    fn front(&mut self) -> &mut Window {
        let n = self.windows.len() - 1;
        &mut self.windows[n]
    }

    // ---- running ----

    /// Performs script `id` with `param` until the stack is empty.
    /// Storage failures abort the run.
    pub fn run(&mut self, id: u32, param: Value, calc: &mut dyn Calc) -> Result<(), RecordError> {
        self.run_with_locals(id, param, &[], calc)
    }

    /// [`Runtime::run`] with `$` local variables (repetition 1) already
    /// set in the script's run (NET-06 `fmp://` URLs).
    pub fn run_with_locals(
        &mut self,
        id: u32,
        param: Value,
        locals: &[(String, Value)],
        calc: &mut dyn Calc,
    ) -> Result<(), RecordError> {
        if std::mem::take(&mut self.in_step_trigger) {
            self.session.last_error = 0;
        } else {
            self.session.launch();
        }
        self.tx = Transaction::new();
        self.start_layout = self.window().layout;
        self.exit_result = None;
        if !self.push(id, param) {
            self.session.last_error = SCRIPT_MISSING;
            return Ok(());
        }
        for (name, v) in locals {
            self.stack
                .set_variable(&mut self.session, name, 1, v.clone());
        }
        while let Some(f) = self.stack.top_mut() {
            let steps = Rc::clone(&f.body.steps);
            let Some(step) = steps.get(f.pc) else {
                self.ret(None)?;
                continue;
            };
            f.pc += 1;
            if !step.enabled {
                continue;
            }
            if let Some(code) = self.exec(step, calc)? {
                self.finish(code)?;
            }
            // SCR-04 v1.2 §2.7: after a step that fired a trigger, the
            // trigger script's last error (no alert: it is passed back).
            if let Some(e) = self.trigger_error.take() {
                self.session.last_error = e;
            }
            self.run_pending(calc)?;
        }
        Ok(())
    }

    // ---- APP-02: file triggers ----

    fn trigger(&self, which: fn(&FileOptions) -> Option<u32>) -> Option<u32> {
        self.file_options.as_ref().and_then(which)
    }

    /// Runs trigger script `id` (if any) now, nested: the running
    /// script's state is put aside and comes back after it.
    fn fire(&mut self, id: Option<u32>, calc: &mut dyn Calc) -> Result<(), RecordError> {
        self.fire_with(id, Value::empty(), calc).map(drop)
    }

    /// [`Runtime::fire`] with `param`; the script's *Fin de script*
    /// result, if any.
    fn fire_with(
        &mut self,
        id: Option<u32>,
        param: Value,
        calc: &mut dyn Calc,
    ) -> Result<Option<Value>, RecordError> {
        // ponytail: a fixed nesting cap (a trigger whose script opens a
        // window would recurse forever); FileMaker's own limit is unknown.
        let Some(id) = id.filter(|_| self.fired < MAX_FIRED) else {
            return Ok(None);
        };
        self.fired += 1;
        let sub = self.in_step_trigger;
        let stack = std::mem::take(&mut self.stack);
        let tx = std::mem::take(&mut self.tx);
        let saved = (self.tx_owner, self.session.save(), self.start_layout);
        let r = self.run(id, param, calc);
        self.fired -= 1;
        r?;
        let result = self.exit_result.take();
        self.stack = stack;
        self.tx = tx;
        let session;
        (self.tx_owner, session, self.start_layout) = saved;
        if sub {
            self.trigger_error = Some(self.session.last_error);
        } else {
            self.session.restore(session);
        }
        Ok(result)
    }

    /// A transaction was committed: OnWindowTransaction is due, unless its
    /// own script made the commit.
    fn committed(&mut self) {
        if !self.in_owt && self.trigger(|o| o.on_window_transaction).is_some() {
            self.owt_pending += 1;
        }
    }

    /// Runs OnWindowTransaction once per commit not yet followed by it.
    pub fn run_pending(&mut self, calc: &mut dyn Calc) -> Result<(), RecordError> {
        while self.owt_pending > 0 {
            self.owt_pending -= 1;
            self.in_owt = true;
            let r = self.fire(self.trigger(|o| o.on_window_transaction), calc);
            self.in_owt = false;
            r?;
        }
        Ok(())
    }

    /// Opening the file: the open layout, with « Activer le modèle » on or
    /// off (APP-02 v1.1 §2.6; its error is returned), then
    /// OnFirstWindowOpen and OnWindowOpen.
    pub fn open_file(&mut self, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let layout = self.file_options.as_ref().and_then(|o| o.open_layout);
        let code = match layout {
            Some(l) => self.enter_layout(l)?,
            None => 0,
        };
        self.run_pending(calc)?;
        self.fire(self.trigger(|o| o.on_first_window_open), calc)?;
        self.fire(self.trigger(|o| o.on_window_open), calc)?;
        Ok(code)
    }

    /// Closing the file: each window above the last runs OnWindowClose and
    /// closes; the last runs OnWindowClose then OnLastWindowClose (and
    /// stays, the session keeping one window).
    pub fn close_file(&mut self, calc: &mut dyn Calc) -> Result<(), RecordError> {
        while self.windows.len() > 1 {
            self.close_window_run(calc)?;
        }
        self.fire(self.trigger(|o| o.on_window_close), calc)?;
        self.fire(self.trigger(|o| o.on_last_window_close), calc)
    }

    /// [`Runtime::new_window`], then OnWindowOpen in the new window.
    pub fn new_window_run(&mut self, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let c = self.new_window();
        self.fire(self.trigger(|o| o.on_window_open), calc)?;
        Ok(c)
    }

    /// OnWindowClose in the front window, then [`Runtime::close_window`];
    /// nothing for the last window.
    pub fn close_window_run(&mut self, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        if self.windows.len() > 1 {
            self.fire(self.trigger(|o| o.on_window_close), calc)?;
        }
        Ok(self.close_window())
    }

    fn push(&mut self, id: u32, param: Value) -> bool {
        let Some((name, steps)) = self.scripts.get(&id) else {
            return false;
        };
        let body = Body {
            steps: Rc::clone(steps),
            caller_revert_on_error: self.tx.revert_on_error(),
        };
        self.stack
            .push(Frame::new(id, Rc::clone(name), body, param));
        self.tx.set_revert_on_error(true);
        true
    }

    /// Pops frames down to `depth`; a block whose script went is reverted.
    fn pop_to(&mut self, depth: usize) -> Result<(), RecordError> {
        while self.stack.depth() > depth {
            if let Some(f) = self.stack.pop() {
                self.tx.set_revert_on_error(f.body.caller_revert_on_error);
            }
        }
        if self.tx.open_state() == 1 && self.tx_owner > depth {
            self.release();
            self.with_tx(|tx, f, b, l| tx.revert(f, b, l))?;
            self.settle()?;
        }
        Ok(())
    }

    fn ret(&mut self, result: Option<Value>) -> Result<(), RecordError> {
        if let Some(f) = self.stack.ret(result) {
            self.tx.set_revert_on_error(f.body.caller_revert_on_error);
        }
        self.pop_to(self.stack.depth())
    }

    /// The alert text of the current step's error (shown when capture is
    /// off), in place of its code's [`alert_text`].
    pub(crate) fn set_alert(&mut self, text: String) {
        self.step_alert = Some(StepAlert::Text(text));
    }

    /// After a step: `Get ( LastError )`, the alert, revert on error.
    fn finish(&mut self, code: u16) -> Result<(), RecordError> {
        let own = self.step_alert.take();
        let silent = own == Some(StepAlert::Silent);
        if self.session.finish(Some(code)) && !silent {
            self.alerts.push(Alert {
                script: self.stack.top().map_or(0, |f| f.script),
                code,
                text: match own {
                    Some(StepAlert::Text(t)) => Some(t),
                    _ => alert_text(code),
                },
            });
        }
        let flow = self.with_tx(|tx, f, b, l| tx.error(code, f, b, l))?;
        self.after(flow)
    }

    pub(crate) fn with_tx<R>(
        &mut self,
        op: impl FnOnce(&mut Transaction, &mut Vec<u8>, &mut Browse, Layout) -> Result<R, RecordError>,
    ) -> Result<R, RecordError> {
        let n = self.windows.len() - 1;
        op(
            &mut self.tx,
            &mut self.file,
            &mut self.windows[n].record,
            self.storage,
        )
    }

    /// After a revert: the lock goes, records that went are left, the
    /// sub-scripts above the block's script go, and that script goes on
    /// after the matching *Valider la transaction* (which may be the
    /// failing step itself).
    fn after(&mut self, flow: Flow) -> Result<(), RecordError> {
        if flow == Flow::Continue {
            return Ok(());
        }
        self.release();
        self.settle()?;
        self.pop_to(self.tx_owner)?;
        if let Some(f) = self.stack.top_mut() {
            let from = f.pc.saturating_sub(1);
            let steps = &f.body.steps;
            f.pc = steps[from..]
                .iter()
                .position(|s| s.enabled && s.code == COMMIT_TRANSACTION)
                .map_or(steps.len(), |i| from + i + 1);
        }
        Ok(())
    }

    fn eval(&mut self, step: &Step, part: u16, calc: &mut dyn Calc) -> Option<Result<Value, u16>> {
        let f = step.parts.get(&part)?.calc.as_ref()?;
        Some(calc.eval(f, self))
    }

    /// The End Loop of the innermost loop around the current step.
    fn enclosing_end_loop(&self) -> Option<u16> {
        let f = self.stack.top()?;
        let mut depth = 0usize;
        for (i, s) in f.body.steps.iter().enumerate().skip(f.pc) {
            match s.code {
                LOOP => depth += 1,
                END_LOOP if depth == 0 => return u16::try_from(i).ok(),
                END_LOOP => depth -= 1,
                _ => {}
            }
        }
        None
    }

    /// Goes on after step `pos`.
    fn jump(&mut self, pos: u16) {
        if let Some(f) = self.stack.top_mut() {
            f.pc = usize::from(pos) + 1;
        }
    }

    /// A condition in part `0000`; an error is false.
    /// A condition that fails to evaluate is true, and leaves
    /// `Get ( LastError )` (SCR-03 v1.2 §2.5).
    fn test(&mut self, step: &Step, calc: &mut dyn Calc) -> bool {
        match self.eval(step, 0, calc) {
            Some(Ok(v)) => calc.truth(&v),
            Some(Err(_)) => true,
            None => false,
        }
    }

    /// One step: `Some(error)`, or `None` when `Get ( LastError )` stays.
    fn exec(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<Option<u16>, RecordError> {
        if scripts::options_missing(step) {
            return Ok(Some(COMMAND_INVALID));
        }
        if let Some(f) = self.stack.top() {
            let steps = Rc::clone(&f.body.steps);
            let next = callstack::control(&*steps, f.pc - 1, |i| self.test(&steps[i], calc));
            if let Some(next) = next {
                if let Some(f) = self.stack.top_mut() {
                    f.pc = next;
                }
                return Ok(None);
            }
        }
        let code = match step.code {
            PAUSE | INSTALL_ONTIMER => 0,
            ALLOW_USER_ABORT => {
                self.session.user_abort = is_on(step);
                0
            }
            SET_VARIABLE => self.set_var(step, calc),
            SET_FIELD => self.set_field(step, calc)?,
            SET_NEXT_SERIAL => self.set_next_serial(step, calc)?,
            GO_TO_RECORD => self.go_to_record(step, calc)?,
            ENTER_BROWSE_MODE => {
                self.enter_browse_mode(calc)?;
                0
            }
            ENTER_PREVIEW_MODE => {
                self.enter_preview_mode(calc)?;
                0
            }
            COMMIT_RECORDS => match self.leave_record(calc)? {
                None => 0,
                Some(c) => {
                    self.edits.clear();
                    c
                }
            },
            UNDO_REDO => self.undo_redo(undo_action(step))?,
            CUT | COPY | PASTE | CLEAR | SELECT_ALL_STEP | SET_SELECTION => {
                self.edit(step, calc)?
            }
            c if EVENT_STEPS.iter().any(|e| e.0 == c) => {
                let name = EVENT_STEPS.iter().find(|e| e.0 == c).map_or("", |e| e.1);
                self.events.push(if c == SET_DICTIONARY {
                    format!("{name}: {}", dictionary(step))
                } else {
                    name.into()
                });
                0
            }
            NEW_RECORD => self.new_record()?,
            DUPLICATE_RECORD => self.duplicate_record()?,
            DELETE_RECORD => {
                if step.flags & NO_DIALOG == 0 {
                    self.dialogs.push(DELETE_DIALOG.into());
                }
                self.delete_record()?
            }
            OPEN_RECORD => self.open_record()?,
            REVERT_RECORD => self.revert_with_triggers(calc)?,
            SET_FIELD_BY_NAME => self.set_field_by_name(step, calc)?,
            INSERT_CALC_RESULT => self.insert(step, calc)?,
            NEW_WINDOW => {
                let name = match self.text_part(step, 0, calc) {
                    Ok(n) => n.filter(|n| !n.is_empty()),
                    Err(c) => return Ok(Some(c)),
                };
                let g = match self.geometry(step, calc) {
                    Ok(g) => g,
                    Err(c) => return Ok(Some(c)),
                };
                let chrome = self.window().chrome.child(crate::windows::step_style(step));
                let name = name.unwrap_or_else(|| {
                    let open: Vec<String> = self.windows.iter().map(|w| self.name_of(w)).collect();
                    let front = self.name_of(self.window());
                    windowsteps::new_window_name(&front, &open, &self.file_name())
                });
                self.new_window();
                let w = self.front();
                w.chrome = chrome;
                w.name = Some(name);
                place(w, g);
                self.fire(self.trigger(|o| o.on_window_open), calc)?;
                0
            }
            CLOSE_WINDOW => match self.target(step, calc) {
                // SCR-16 v1.1 (W11): the file's last window closes the
                // file, and the running script with it.
                Ok(_) if self.windows.len() == 1 => {
                    self.close_file(calc)?;
                    self.file_closed = true;
                    self.pop_to(0)?;
                    0
                }
                Ok(i) => {
                    self.bring_front(i);
                    self.close_window_run(calc)?
                }
                Err(c) => c,
            },
            SELECT_WINDOW => match self.target_name(step, calc) {
                Ok(name) => self.select(name.as_deref()),
                Err(c) => c,
            },
            MOVE_RESIZE_WINDOW => match self.target(step, calc) {
                Ok(i) => match self.geometry(step, calc) {
                    Ok(g) => {
                        place(&mut self.windows[i], g);
                        0
                    }
                    Err(c) => c,
                },
                Err(c) => c,
            },
            SET_WINDOW_TITLE => match self.target(step, calc) {
                Ok(i) => match self.text_part(step, 1, calc) {
                    Ok(t) => {
                        self.windows[i].name = Some(t.unwrap_or_default());
                        0
                    }
                    Err(c) => c,
                },
                Err(c) => c,
            },
            SET_ZOOM_LEVEL => {
                if let Some(z) = windowsteps::zoom(step.param) {
                    self.front().zoom = z;
                }
                0
            }
            VIEW_AS => {
                // LAY-07 §2.3: any view, allowed or not, error 0; Cycle
                // goes to the next allowed one; in any mode.
                let (views, cur) = (self.layout_views(), self.window().view);
                let to = windowsteps::view_as(step.param, views, cur);
                if let Some(v) = to {
                    self.front().view = v;
                }
                0
            }
            SHOW_HIDE_TEXT_RULER => {
                self.text_ruler = show_hide(self.text_ruler, step.param);
                0
            }
            SHOW_HIDE_TOOLBARS => {
                let c = &mut self.front().chrome;
                c.toolbar = show_hide(c.toolbar, step.param);
                0
            }
            SHOW_HIDE_MENUBAR => {
                let c = &mut self.front().chrome;
                c.menubar = show_hide(c.menubar, step.param);
                0
            }
            ADJUST_WINDOW => {
                let w = self.front();
                if step.param == scripts::RESIZE_TO_FIT {
                    let cur = [w.height, w.width, w.top, w.left];
                    [w.height, w.width, w.top, w.left] = windowsteps::resize_to_fit(cur, None);
                }
                w.chrome.adjust(step.param);
                0
            }
            scripts::INSTALL_PLUGIN_FILE => {
                use crate::plugins::{NOT_ALLOWED, container, install};
                let target = self.field_of(step)?;
                let text = self.field_text(target.as_ref(), step.repetition.max(1))?;
                let dir = self.path.parent().unwrap_or(Path::new("")).to_path_buf();
                let table = self.window().record.table;
                let c = container(&self.file, table, &text, self.fs.as_ref(), &dir);
                let c = c.as_ref().map(|(n, b)| (n.as_str(), b.as_slice()));
                let r = install(&mut self.plugins, c, self.session.capture, self.fs.as_mut());
                self.dialogs.extend(r.prompt.map(|p| p.title));
                self.step_alert = match r.alert {
                    Some(t) => Some(StepAlert::Text(t)),
                    None if r.code == NOT_ALLOWED => Some(StepAlert::Silent),
                    None => None,
                };
                r.code
            }
            // SCH-08 v1.4 §2.7: `Get ( CustomMenuSetName )` becomes the
            // set's name (empty for the standard set or no set).
            scripts::INSTALL_MENU_SET => {
                let name = match step.reference {
                    Some(ObjRef::Object(set)) if set != 0 => {
                        crate::menus::custom_menu_set_name(&self.file, set).unwrap_or_default()
                    }
                    _ => String::new(),
                };
                self.front().chrome.menu_set = name;
                0
            }
            FREEZE_WINDOW | REFRESH_WINDOW | ARRANGE_ALL_WINDOWS | SCROLL_WINDOW
            | FLUSH_CACHE_TO_DISK => 0,
            COMMENT => return Ok(None),
            BEEP => {
                self.events.push("Beep".into());
                0
            }
            ALLOW_FORMATTING_BAR => {
                self.front().chrome.formatting_bar = step.param2 != 0;
                0
            }
            REFRESH_OBJECT | REFRESH_PORTAL => match self.text_part(step, 0, calc) {
                Ok(_) => 0,
                Err(c) => c,
            },
            SET_SESSION_IDENTIFIER => match self.text_part(step, 0, calc) {
                Ok(t) => {
                    self.session_id = t.unwrap_or_default();
                    0
                }
                Err(c) => c,
            },
            SHOW_CUSTOM_DIALOG => self.custom_dialog(step, calc)?,
            OPEN_FILE => match step.source {
                Some(s) => self.open_source(s, step.flags & scripts::OPEN_HIDDEN != 0),
                None => FILE_MISSING,
            },
            CLOSE_FILE => match step.source {
                Some(s) => self.close_source(s),
                None => FILE_MISSING,
            },
            GET_FILE_EXISTS
            | GET_FILE_SIZE
            | CREATE_DATA_FILE
            | OPEN_DATA_FILE
            | WRITE_TO_DATA_FILE
            | READ_FROM_DATA_FILE
            | GET_DATA_FILE_POSITION
            | SET_DATA_FILE_POSITION
            | CLOSE_DATA_FILE
            | DELETE_FILE
            | RENAME_FILE => match self.data_step(step, calc) {
                Ok(()) => 0,
                Err(c) => c,
            },
            c if scripts::OPEN_MENU_ITEMS.iter().any(|m| m.0 == c) => {
                let name = scripts::OPEN_MENU_ITEMS.iter().find(|m| m.0 == c);
                self.dialogs.push(name.map_or("", |m| m.1).into());
                if c == crate::savedfinds::OPEN_EDIT_SAVED_FINDS {
                    self.saved_finds_manager =
                        Some(crate::savedfinds::manager(&self.file, &Default::default())?);
                }
                0
            }
            // 🔸 A script of another file is not run, nor one of this file in
            // its place (SCH-D6 R8).
            PERFORM_SCRIPT if step.source.is_some_and(|s| s != 0) => SCRIPT_MISSING,
            PERFORM_SCRIPT => {
                let param = match self.eval(step, 0, calc) {
                    Some(Err(c)) => return Ok(Some(c)),
                    Some(Ok(v)) => v,
                    None => Value::empty(),
                };
                match step.reference {
                    Some(ObjRef::Object(id)) if self.push(id, param) => 0,
                    _ => SCRIPT_MISSING,
                }
            }
            EXIT_SCRIPT => {
                let (result, code) = match self.eval(step, 0, calc) {
                    Some(Ok(v)) => {
                        if self.stack.depth() == 1 {
                            self.exit_result = Some(v.clone());
                        }
                        (Some(v), 0)
                    }
                    Some(Err(c)) => (None, c),
                    None => (None, 0),
                };
                self.ret(Some(result.unwrap_or_else(Value::empty)))?;
                code
            }
            HALT_SCRIPT => {
                self.pop_to(0)?;
                0
            }
            GO_TO_LAYOUT => self.go_to_layout(step, calc)?,
            GO_TO_FIELD => self.go_to_field_step(step, calc)?,
            GO_TO_PORTAL_ROW => self.go_to_portal_row(step, calc),
            GO_TO_RELATED_RECORD => self.go_to_related(step)?,
            GO_TO_OBJECT => self.go_to_object(step, calc),
            scripts::SET_WEB_VIEWER => self.set_web_viewer_step(step, calc),
            SET_ERROR_CAPTURE => {
                self.session.capture = is_on(step);
                0
            }
            OPEN_TRANSACTION => {
                // REC-07 v1.3 §2.2 (X22): a record being edited is
                // committed first, outside the block.
                let c = if self.tx.open_state() == 0 && self.window().record.open_state() != 0 {
                    self.commit_records()?
                } else {
                    0
                };
                if c == 0 {
                    if self.tx.open_state() == 0 {
                        self.tx_owner = self.stack.depth();
                    }
                    self.tx.open();
                }
                c
            }
            // Outside a block: 3, no alert, the script goes on (v1.3 §2.8).
            REVERT_TRANSACTION if self.tx.open_state() == 0 => {
                self.step_alert = Some(StepAlert::Silent);
                crate::transactions::NO_TRANSACTION
            }
            COMMIT_TRANSACTION => match self.unique_violation()? {
                Some(c) => c,
                None => {
                    let any = self.tx.open_state() == 1 || self.window().record.can_revert();
                    self.with_tx(|tx, f, b, l| tx.commit(f, b, l))?;
                    self.release();
                    if any {
                        self.committed();
                    }
                    0
                }
            },
            REVERT_TRANSACTION => {
                let flow = self.with_tx(|tx, f, b, l| tx.revert(f, b, l))?;
                self.after(flow)?;
                0
            }
            SET_REVERT_ON_ERROR => {
                self.tx.set_revert_on_error(is_on(step));
                0
            }
            PERFORM_FIND | CONSTRAIN_FOUND_SET | EXTEND_FOUND_SET
                if step.requests.is_none() && self.window().find.is_none() =>
            {
                return calc.step(step, self);
            }
            ENTER_FIND_MODE | PERFORM_FIND | CONSTRAIN_FOUND_SET | EXTEND_FOUND_SET
                if (step.code == ENTER_FIND_MODE) != self.window().find.is_some() =>
            {
                if self.mode_exit(calc)? {
                    let c = self.found_step(step, calc)?;
                    self.mode_enter(calc)?;
                    c
                } else {
                    0
                }
            }
            SHOW_ALL | SHOW_OMITTED | OMIT_RECORD | OMIT_MULTIPLE | SORT_RECORDS | UNSORT
            | MODIFY_LAST_FIND | ENTER_FIND_MODE | PERFORM_FIND | CONSTRAIN_FOUND_SET
            | EXTEND_FOUND_SET => self.found_step(step, calc)?,
            quickfind::PERFORM_QUICK_FIND => self.quick_find(step, calc)?,
            INSERT_TEXT | INSERT_CURRENT_DATE | INSERT_CURRENT_TIME | INSERT_CURRENT_USER => {
                self.insert(step, calc)?
            }
            // SCR-13 v1.3 §2.4: 3 on Windows, before the field is looked at.
            scripts::INSERT_FROM_DEVICE => COMMAND_UNAVAILABLE,
            // A named field the layout does not show: 102, nothing written
            // (V14); otherwise it is entered and the caller runs the step.
            scripts::INSERT_FROM_URL | scripts::INSERT_FROM_LAST_VISITED => {
                if let Some(ObjRef::Field(fr)) = step.reference
                    && self.window().active.field != Some(fr)
                {
                    let go = scripts::go_to_field(Some((fr, step.repetition.max(1))), false, None);
                    let c = self.go_to_field_step(&go, calc)?;
                    if c != 0 {
                        return Ok(Some(c));
                    }
                }
                return calc.step(step, self);
            }
            REPLACE_FIELD_CONTENTS => self.replace(step, calc)?,
            IMPORT_RECORDS | EXPORT_RECORDS => self.transfer(step, calc)?,
            SAVE_RECORDS_AS_EXCEL => self.save_excel(step, calc)?,
            scripts::SAVE_A_COPY_AS => {
                let lines = step.parts.get(&0).and_then(|p| p.paths.clone());
                let (paths, code) = self.candidates(lines.as_deref().unwrap_or(&[]), true);
                crate::copies::run_step(
                    &self.file,
                    &self.path,
                    step,
                    paths.first(),
                    code,
                    self.fs.as_mut(),
                )
            }
            scripts::SAVE_AS_ADDON => crate::addons::run_step(
                &self.file,
                &self.path,
                crate::addons::default_dir().as_deref(),
                None,
                self.fs.as_mut(),
            )
            .map_or_else(|e| e.0, |()| 0),
            scripts::SAVE_A_COPY_AS_XML => {
                let lines = step.parts.get(&0).and_then(|p| p.paths.clone());
                let (paths, code) = self.candidates(lines.as_deref().unwrap_or(&[]), false);
                crate::xmlcopy::run_step(
                    &self.file,
                    &self.path,
                    paths.first(),
                    code,
                    self.fs.as_mut(),
                )
            }
            c if crate::pdfsteps::PDF_STEPS.contains(&c) => {
                // SCR-23: *Nom de fichier* in part `0001` (module notes).
                let name = match c {
                    crate::pdfsteps::CLOSE_PDF => match self.text_part(step, 1, calc) {
                        Ok(n) => n,
                        Err(e) => return Ok(Some(e)),
                    },
                    _ => None,
                };
                match crate::pdfsteps::PdfStep::from_step(step) {
                    Some(s) => self.pdf_step(&s, name.as_deref()),
                    None => COMMAND_INVALID,
                }
            }
            c if crate::accountsteps::ACCOUNT_STEPS.contains(&c) => {
                use crate::accountsteps::{AccountStep, CHANGE_PASSWORD, RE_LOGIN, relogin, run};
                // SCR-18: the name (part `0000`) only; passwords are never
                // evaluated: Re-Login hands its opaque calculation to the
                // store (SEC-02 §2.3); 83 evaluates nothing (🔸).
                let name = match c {
                    CHANGE_PASSWORD => None,
                    _ => match self.text_part(step, 0, calc) {
                        Ok(n) => n,
                        Err(e) => return Ok(Some(e)),
                    },
                };
                match AccountStep::from_step(step) {
                    Some(s) if c == RE_LOGIN => relogin(
                        name.as_deref().unwrap_or(""),
                        s.password.as_ref().map(|p| &p.0),
                        self.accounts.as_mut(),
                    ),
                    Some(s) => run(&s.action, name.as_deref(), self.accounts.as_mut()),
                    None => COMMAND_INVALID,
                }
            }
            _ => return calc.step(step, self),
        };
        Ok(Some(code))
    }

    fn set_var(&mut self, step: &Step, calc: &mut dyn Calc) -> u16 {
        let Some(name) = step.parts.get(&0).and_then(|p| p.name.clone()) else {
            return 0;
        };
        let v = match self.eval(step, 1, calc) {
            Some(Ok(v)) => v,
            Some(Err(c)) => return c,
            None => Value::empty(),
        };
        let rep = match self.eval(step, 2, calc) {
            Some(Ok(r)) => number(&calc.text(&r)).map_or(1, |n| n as i64),
            Some(Err(c)) => return c,
            None => 1,
        };
        self.set_variable(&name, rep, v);
        0
    }

    /// The step's field when it is in the front window's table.
    fn field_of(&self, step: &Step) -> Result<Option<(u32, Field)>, RecordError> {
        let Some(ObjRef::Field(fr)) = step.reference else {
            return Ok(None);
        };
        let table = self.window().record.table;
        let occ = read_occurrences(&self.file)?;
        if occ
            .get(&fr.occurrence)
            .and_then(|o| o.def.as_ref())
            .map(|d| d.table)
            != Some(table)
        {
            return Ok(None);
        }
        Ok(read_fields(&self.file, table)?
            .fields
            .remove(&fr.field)
            .map(|f| (fr.field, f)))
    }

    fn has_record(&self) -> Result<bool, RecordError> {
        let b = &self.window().record;
        Ok(record_ids(&self.file, b.table)?.contains(&b.id))
    }

    /// *Définir rubrique par nom* (SCR-14 W08): an unknown name is 102.
    fn set_field_by_name(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let name = match self.eval(step, 0, calc) {
            Some(Ok(v)) => calc.text(&v),
            Some(Err(c)) => return Ok(c),
            None => String::new(),
        };
        let target = recordsteps::field_named(self, &name)?.ok();
        self.set_value(target, step, 1, 1, calc)
    }

    /// *Définir rubrique* / *Insérer résultat du calcul* (SCR-05: 201,
    /// 301, 503).
    fn set_field(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let target = self.field_of(step)?;
        self.set_value(target, step, 0, step.repetition.max(1), calc)
    }

    /// Sets repetition `rep` of `target` to the value of `step`'s `part`.
    fn set_value(
        &mut self,
        target: Option<(u32, Field)>,
        step: &Step,
        part: u16,
        rep: u16,
        calc: &mut dyn Calc,
    ) -> Result<u16, RecordError> {
        let (fid, field) = match writable(target) {
            Ok(t) => t,
            Err(c) => return Ok(c),
        };
        let text = match self.eval(step, part, calc) {
            Some(Ok(v)) => calc.text(&v),
            Some(Err(c)) => return Ok(c),
            None => String::new(),
        };
        self.write_value(fid, &field, rep, &text)
    }

    /// Types `text` into repetition `rep` of field `fid` of the current
    /// record: the record must exist and be lockable, a range validated
    /// « always » must hold.
    fn write_value(
        &mut self,
        fid: u16,
        field: &Field,
        rep: u16,
        text: &str,
    ) -> Result<u16, RecordError> {
        let o = field.options();
        if !o.global() {
            if !self.has_record()? {
                return Ok(RECORD_MISSING);
            }
            if let Err(c) = self.lock() {
                return Ok(c);
            }
        }
        let range = o.in_range() && o.validate_always() && o.no_override();
        let within = |s: &Option<String>, f: fn(f64, f64) -> bool| {
            s.as_deref()
                .and_then(number)
                .is_none_or(|b| number(text).is_some_and(|v| f(v, b)))
        };
        if range
            && !text.is_empty()
            && !(within(&field.side.range_low, |v, b| v >= b)
                && within(&field.side.range_high, |v, b| v <= b))
        {
            return Ok(OUT_OF_RANGE);
        }
        let table = self.window().record.table;
        let info = FieldInfo::from_catalog(&self.file, table)?;
        let n = self.windows.len() - 1;
        self.windows[n]
            .record
            .type_value(&mut self.file, &info, fid, rep, text, self.storage)?;
        Ok(0)
    }

    // ---- SCR-15: found sets ----

    /// The front window goes to its found set's current record (id 0 when
    /// it is empty); nothing changes when it is already there.
    fn follow(&mut self) {
        let w = self.front();
        let id = w
            .found
            .current_record()
            .and_then(|r| u32::try_from(r).ok())
            .unwrap_or(0);
        if w.record.id != id {
            w.record = Browse::go(w.record.table, id);
        }
    }

    /// `requests` as fmfind's, by field name ([`foundsteps::requests`]):
    /// `Err(102)` for a field of another table.
    fn requests(
        &self,
        st: &StoreTable,
        requests: &[scripts::StoredRequest],
    ) -> Result<Result<Vec<Request>, u16>, RecordError> {
        let name = |f: scripts::FieldRef| self.local_name(st, f.occurrence, f.field);
        Ok(foundsteps::requests(requests, name)?.map(|qs| {
            qs.into_iter()
                .map(|(omit, criteria)| Request { omit, criteria })
                .collect()
        }))
    }

    /// FND-08 🔸: the saved find this Perform Find is set to.
    fn saved_find_ref(&self, step: &Step) -> Option<u32> {
        let script = self.stack.top()?.script;
        (step.code == PERFORM_FIND)
            .then(|| self.saved_find_steps.get(&(script, step.number)).copied())
            .flatten()
    }

    /// FND-08 §2.2: a performed find joins the recent finds (a saved find
    /// moves). 🔸 finds run by scripts are recorded (§5 leaves it open).
    fn remember_find(
        &mut self,
        saved: Option<u32>,
        stored: Option<&Vec<scripts::StoredRequest>>,
        reqs: &[Request],
        found: usize,
    ) -> Result<(), RecordError> {
        use crate::savedfinds as sf;
        let found = u32::try_from(found).unwrap_or(u32::MAX);
        let id = match saved {
            Some(id) if sf::run_saved_find(&mut self.file, id, found, self.storage)? => id,
            _ => {
                let stored = match (stored, self.context_occurrence()) {
                    (Some(s), _) => s.clone(),
                    (None, Some(occ)) => {
                        sf::by_name(&self.file, occ, self.window().record.table, reqs)?
                    }
                    (None, None) => return Ok(()),
                };
                if sf::normalize(&stored).is_empty() {
                    return Ok(());
                }
                sf::record_find(&mut self.file, &stored, found, self.storage)?
            }
        };
        self.find_session.shown(id);
        Ok(())
    }

    /// The name of field `field` of occurrence `occ` when `occ` is the
    /// front window's table.
    fn local_name(
        &self,
        st: &StoreTable,
        occ: u32,
        field: u32,
    ) -> Result<Option<String>, RecordError> {
        let table = self.window().record.table;
        let local = read_occurrences(&self.file)?
            .get(&occ)
            .and_then(|o| o.def.as_ref())
            .is_some_and(|d| d.table == table && d.source == 0);
        Ok(local.then(|| st.name(field).map(str::to_string)).flatten())
    }

    /// The SCR-15 steps (module notes).
    fn found_step(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let st = StoreTable::read(&self.file, self.window().record.table, self.locale)?;
        let n = self.windows.len() - 1;
        match step.code {
            SHOW_ALL => self.windows[n].found.show_all(&st),
            SHOW_OMITTED => self.windows[n].found.show_omitted(&st),
            UNSORT => self.windows[n].found.unsort(&st),
            OMIT_RECORD => {
                if self.windows[n].found.records.is_empty() {
                    return Ok(RECORD_MISSING);
                }
                self.windows[n].found.omit();
            }
            OMIT_MULTIPLE => {
                let count = match self.eval(step, 0, calc) {
                    Some(Ok(v)) => number(&calc.text(&v)),
                    Some(Err(c)) => return Ok(c),
                    None => Some(1.0),
                };
                let f = &mut self.windows[n].found;
                let k = foundsteps::omit_count(count, f.records.len(), f.current);
                if k > 0 {
                    let _ = f.omit_multiple(k);
                }
            }
            SORT_RECORDS => {
                let spec = match &step.sort {
                    Some(order) => {
                        let mut keys = vec![];
                        for e in order {
                            let Some(name) = self.local_name(&st, e.occ, e.field)? else {
                                return Ok(FIELD_MISSING);
                            };
                            // FND-04 v1.2 §2.9.1; a list's custom values only
                            // (🔸 a list of field values sorts as ascending).
                            let items = |v| {
                                crate::valuelists::read_value_lists(&self.file)
                                    .ok()
                                    .and_then(|mut l| l.remove(&v))
                                    .map(|l| l.values)
                                    .unwrap_or_default()
                            };
                            let dir = match foundsteps::sort_order(e) {
                                foundsteps::SortDir::Descending => Order::Descending,
                                foundsteps::SortDir::Ascending => Order::Ascending,
                                foundsteps::SortDir::ValueList(v) => Order::ValueList(items(v)),
                                foundsteps::SortDir::ReversedValueList(v) => {
                                    Order::ReversedValueList(items(v))
                                }
                            };
                            keys.push(SortKey {
                                language: e.lang(),
                                ..SortKey::new(&name, dir)
                            });
                        }
                        Some(SortSpec::new(keys))
                    }
                    None => self.windows[n].found.spec.clone(),
                };
                if let Some(spec) = spec
                    && self.windows[n].found.sort(&st, &(), spec).is_err()
                {
                    return Ok(FIELD_MISSING);
                }
            }
            ENTER_FIND_MODE => self.windows[n].find = Some(vec![Request::default()]),
            MODIFY_LAST_FIND => {
                self.windows[n].find = Some(foundsteps::modify_last_find(&self.last_find));
            }
            _ => {
                let mode = self.windows[n].find.take();
                let saved = self.saved_find_ref(step);
                let from_saved = match saved {
                    Some(id) => crate::savedfinds::read_finds(&self.file)?
                        .finds
                        .remove(&id)
                        .map(|f| f.requests),
                    None => None,
                };
                let reqs = match from_saved.as_ref().or(step.requests.as_ref()) {
                    Some(stored) => match self.requests(&st, stored)? {
                        Ok(r) => r,
                        Err(c) => return Ok(c),
                    },
                    None => mode.unwrap_or_default(),
                };
                self.last_find = reqs.clone();
                let today = (self.clock)().today;
                let f = &mut self.windows[n].found;
                let scope = match step.code {
                    CONSTRAIN_FOUND_SET => Scope::Constrain(&f.records),
                    EXTEND_FOUND_SET => Scope::Extend(&f.records),
                    _ => Scope::New,
                };
                let found = match fmfind::find(&st, &reqs, scope, today) {
                    Ok(ids) => {
                        let c = ids.len();
                        f.replace(ids);
                        c
                    }
                    Err(e) => return Ok(find_code(&e)),
                };
                if step.code == PERFORM_FIND {
                    self.remember_find(saved, step.requests.as_ref(), &reqs, found)?;
                }
            }
        }
        self.follow();
        Ok(0)
    }

    // ---- SCR-13: field steps ----

    /// Insert Text / Calculated Result / Current Date / Current Time /
    /// Current User Name (SCR-13 v1.1 §2.3): a named field that is not
    /// active is entered first (its triggers run), the insertion point at
    /// its end; the text goes at the active field's selection, all of it
    /// with « Sélectionner tout ». The record is not committed.
    fn insert(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let (fid, field) = match writable(self.field_of(step)?) {
            Ok(t) => t,
            Err(c) => return Ok(c),
        };
        let text = match step.code {
            INSERT_TEXT => step
                .parts
                .get(&0)
                .and_then(|p| p.name.clone())
                .unwrap_or_default(),
            INSERT_CALC_RESULT => match self.eval(step, 0, calc) {
                Some(Ok(v)) => calc.text(&v),
                Some(Err(c)) => return Ok(c),
                None => String::new(),
            },
            INSERT_CURRENT_DATE => (self.clock)().date,
            INSERT_CURRENT_TIME => (self.clock)().time,
            _ => self.user_name.clone(),
        };
        let rep = step.repetition.max(1);
        let active = |w: &Window| {
            matches!(step.reference, Some(ObjRef::Field(fr))
                if w.active.field == Some(fr) && w.active.repetition.max(1) == rep)
        };
        if !active(self.window())
            && let Some(ObjRef::Field(fr)) = step.reference
        {
            let go = scripts::go_to_field(Some((fr, rep)), false, None);
            // SCR-13 v1.2 §2.3, V13: a field the layout does not show is
            // 102, nothing written.
            let c = self.go_to_field_step(&go, calc)?;
            if c != 0 {
                return Ok(c);
            }
        }
        let into_active = active(self.window());
        let c = match self.edit_target()?.filter(|_| into_active) {
            // APP-04 §2.4: into the active field, at its selection (all of
            // it with « Sélectionner tout »), undoable as typing.
            Some(t) => {
                let len = t.text.chars().count() as u32;
                let active = Some(self.window().active.selection);
                let sel = editsteps::target(selects_all(step), active, len);
                let (new, at) = splice(&t.text, sel, &text);
                let c = self.write_value(t.fid, &t.field, t.rep, &new)?;
                if c == 0 {
                    self.record_edit(Action::Typing, (t.text, sel), (new, (at, 0)));
                    self.front().active.selection = (at, 0);
                }
                c
            }
            // A field active but not editable here (another table's):
            // appended (🔸).
            None => {
                let old = self.field_text(Some(&(u32::from(fid), field.clone())), rep)?;
                let sel = editsteps::target(selects_all(step), None, old.chars().count() as u32);
                self.write_value(fid, &field, rep, &splice(&old, sel, &text).0)?
            }
        };
        Ok(c)
    }

    /// *Remplacer contenu rubrique* over the found set (module notes).
    fn replace(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let (fid, field) = match writable(self.field_of(step)?) {
            Ok(t) => t,
            Err(c) => return Ok(c),
        };
        let Some(how) = replace_mode(step) else {
            return Ok(0);
        };
        let rep = step.repetition.max(1);
        let current = match how {
            Replace::Current if self.has_record()? => {
                let r = self.window().record.record(&self.file)?;
                r.fields.get(&fid).and_then(|v| v.get(&rep)).cloned()
            }
            _ => None,
        };
        let back = self.window().found.current;
        let n = self.window().found.records.len();
        let serial = match &how {
            Replace::Serial {
                start,
                increment,
                entry_options,
                ..
            } => Some(if *entry_options {
                let next = field.side.next_serial.clone().unwrap_or_default();
                fieldsteps::serials(&next, field.options().serial_increment(), n)
            } else {
                fieldsteps::serials(start, *increment, n)
            }),
            _ => None,
        };
        let mut code = 0;
        for i in 0..n {
            self.front().found.current = i;
            self.follow();
            let text = match (&how, &serial) {
                (Replace::Serial { .. }, Some((values, _))) => values[i].clone(),
                (Replace::Calc(_), _) => match self.eval(step, 0, calc) {
                    Some(Ok(v)) => calc.text(&v),
                    Some(Err(c)) => {
                        code = c;
                        break;
                    }
                    None => String::new(),
                },
                _ => current.clone().unwrap_or_default(),
            };
            code = self.write_value(fid, &field, rep, &text)?;
            if code == 0 {
                code = self.commit_records()?;
            }
            if code != 0 {
                break;
            }
        }
        if code == 0 {
            self.front().found.current = back;
            self.follow();
            if let (Replace::Serial { update: true, .. }, Some((_, next))) = (&how, serial) {
                let table = self.window().record.table;
                set_next_serial_value(&mut self.file, table, u32::from(fid), &next, self.storage)?;
            }
        }
        Ok(code)
    }

    /// *Définir valeur en série suiv.*
    fn set_next_serial(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let Some((id, _)) = self.field_of(step)? else {
            return Ok(FIELD_MISSING);
        };
        let text = match self.eval(step, 0, calc) {
            Some(Ok(v)) => calc.text(&v),
            Some(Err(c)) => return Ok(c),
            None => String::new(),
        };
        let table = self.window().record.table;
        set_next_serial_value(&mut self.file, table, id, &text, self.storage)?;
        Ok(0)
    }

    /// *Afficher enreg/requête/page* [First / Last / by calculation].
    /// In preview it goes by page and keeps the record (PRN-01 §2.2).
    fn go_to_record(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let preview = self.window().preview;
        let (len, cur) = match preview {
            Some(p) => (p.pages, p.page - 1),
            None => (
                self.window().found.records.len(),
                self.window().found.current,
            ),
        };
        use foundsteps::Dest;
        let to = match step.param {
            1 => Dest::First,
            2 => Dest::Last,
            3 => Dest::Previous,
            4 => Dest::Next,
            5 => match self.eval(step, 0, calc) {
                Some(Ok(v)) => Dest::Nth(number(&calc.text(&v)).unwrap_or(0.0)),
                Some(Err(c)) => return Ok(c),
                None => Dest::Nth(0.0),
            },
            _ => return Ok(0),
        };
        let target = foundsteps::record_target(to, len, cur);
        let Some(at) = target else {
            // SCR-11 v1.1 §2.8: « Sortie après dernière » at the end leaves
            // the innermost loop as Exit Loop If does (SCR-10); 🔸 error 0.
            if matches!(step.param, 3 | 4)
                && step.flags & EXIT_AFTER_LAST != 0
                && let Some(end) = self.enclosing_end_loop()
            {
                self.jump(end);
                return Ok(0);
            }
            let c = self.commit_records()?;
            return Ok(if c != 0 { c } else { RECORD_MISSING });
        };
        if let Some(p) = &mut self.front().preview {
            p.page = at + 1;
            let w = self.front();
            w.chrome.max_page = w.chrome.max_page.max(at + 1);
            return Ok(0);
        }
        Ok(self.move_to_record(at, calc)?.unwrap_or(0))
    }

    // ---- record and window operations, also for [`Calc::step`] ----

    /// SEC-02 §2.4: may the session's privilege set do `op` on a record?
    /// Err(200) when not; everything is allowed without a session account.
    /// 🔸 hook for the per-table / per-field custom permissions (§4).
    fn may(&self, op: crate::privileges::RecordOp) -> Result<(), u16> {
        match self.accounts.current_privilege_set() {
            Some(p) if !p.allows(op) => Err(crate::privileges::ACCESS_DENIED),
            _ => Ok(()),
        }
    }

    /// Opens the front record for editing: every write of a non-global
    /// field comes here, so the edit privilege is checked here (SEC-02).
    fn lock(&mut self) -> Result<(), u16> {
        self.may(crate::privileges::RecordOp::Edit)?;
        let w = self.window();
        let (win, t, id) = (w.id, w.record.table, w.record.id);
        self.locks.open(win, t, id)
    }

    fn release(&mut self) {
        let w = self.window();
        let (win, t, id) = (w.id, w.record.table, w.record.id);
        self.locks.release(win, t, id);
    }

    /// Records that are gone leave every found set; a window whose record
    /// went moves to the record now at its position, or the last one.
    fn settle(&mut self) -> Result<(), RecordError> {
        let read = |t: u32| -> Result<HashSet<u64>, RecordError> {
            let ids = record_ids(&self.file, t)?;
            Ok(ids.into_iter().map(u64::from).collect())
        };
        for w in &mut self.windows {
            for (t, f) in w.saved.values_mut() {
                let ids = read(*t)?;
                let before = f.records.iter().take(f.current);
                let at = before.filter(|r| ids.contains(r)).count();
                f.records.retain(|r| ids.contains(r));
                f.current = at.min(f.records.len().saturating_sub(1));
            }
            let ids = read(w.record.table)?;
            let f = &mut w.found;
            f.records.retain(|r| ids.contains(r));
            if ids.contains(&u64::from(w.record.id)) {
                if let Some(p) = f.records.iter().position(|&r| r == u64::from(w.record.id)) {
                    f.current = p;
                }
            } else {
                f.current = f.current.min(f.records.len().saturating_sub(1));
                let id = f.current_record().and_then(|r| u32::try_from(r).ok());
                w.record = Browse::go(w.record.table, id.unwrap_or(0));
            }
        }
        Ok(())
    }

    /// The front window's new record `id` (open) goes in its found set
    /// ([`navsteps::new_place`]) and joins the others that show every
    /// record ([`navsteps::take_back`]).
    fn add_found(&mut self, id: u32) -> Result<(), RecordError> {
        let table = self.window().record.table;
        let n = record_ids(&self.file, table)?.len();
        let id = u64::from(id);
        let front = self.windows.len() - 1;
        let sorted = |f: &FoundSet| f.state != fmfind::sort::SortState::Unsorted;
        for (i, w) in self.windows.iter_mut().enumerate() {
            let saved = w.saved.values_mut().filter(|s| s.0 == table);
            let shown = (i != front && w.record.table == table).then_some(&mut w.found);
            for f in saved.map(|s| &mut s.1).chain(shown) {
                let sorted = sorted(f);
                navsteps::take_back(&mut f.records, &mut f.current, sorted, &[id], n);
            }
        }
        let f = &mut self.front().found;
        f.current = navsteps::new_place(f.records.len(), f.current, sorted(f));
        f.records.insert(f.current, id);
        Ok(())
    }

    /// The error a commit of the open record gives for a duplicate in a
    /// field validated « always » unique without override (504).
    fn unique_violation(&self) -> Result<Option<u16>, RecordError> {
        let b = &self.window().record;
        if b.open_state() == 0 {
            return Ok(None);
        }
        let rec = b.record(&self.file)?;
        let value = |r: &Record, f: u16| r.fields.get(&f).and_then(|v| v.get(&1)).cloned();
        let fc = read_fields(&self.file, b.table)?;
        for (&id, f) in &fc.fields {
            let o = f.options();
            let Ok(fid) = u16::try_from(id) else { continue };
            if !(o.unique() && o.validate_always() && o.no_override()) {
                continue;
            }
            let Some(v) = value(&rec, fid).filter(|v| !v.is_empty()) else {
                continue;
            };
            for other in record_ids(&self.file, b.table)? {
                let path = record_path(b.table, other).ok_or(RecordError::NotFound(other))?;
                if other != b.id && value(&read_record(&self.file, &path)?, fid) == Some(v.clone())
                {
                    return Ok(Some(NOT_UNIQUE));
                }
            }
        }
        Ok(None)
    }

    /// *Valider enreg./requêtes*: 504 leaves the record open.
    pub fn commit_records(&mut self) -> Result<u16, RecordError> {
        if let Some(c) = self.unique_violation()? {
            return Ok(c);
        }
        let open = self.window().record.can_revert();
        self.with_tx(|tx, f, b, l| tx.commit_record(f, b, l))?;
        self.release();
        if open && self.tx.open_state() == 0 {
            self.committed();
        }
        Ok(0)
    }

    /// *Nouvel enreg./requête* ([`recordsteps::new_record`]).
    pub fn new_record(&mut self) -> Result<u16, RecordError> {
        recordsteps::new_record(self)
    }

    /// *Ouvrir enreg./requête* ([`recordsteps::open_record`]).
    pub fn open_record(&mut self) -> Result<u16, RecordError> {
        recordsteps::open_record(self)
    }

    /// *Dupliquer enreg./requête* ([`recordsteps::duplicate_record`]).
    pub fn duplicate_record(&mut self) -> Result<u16, RecordError> {
        recordsteps::duplicate_record(self)
    }

    /// *Supprimer enreg./requête* ([`recordsteps::delete_record`]).
    pub fn delete_record(&mut self) -> Result<u16, RecordError> {
        recordsteps::delete_record(self)
    }

    /// *Rétablir enreg./requête* ([`recordsteps::revert_record`]).
    pub fn revert_record(&mut self) -> Result<u16, RecordError> {
        recordsteps::revert_record(self)
    }

    /// *Nouvelle fenêtre*: a window in front on the same record and found
    /// set, nothing open, in browse mode.
    pub fn new_window(&mut self) -> u16 {
        let z = self.next_z();
        let w = self.window();
        let next = Window {
            z,
            layout: w.layout,
            saved: w.saved.clone(),
            top: w.top,
            left: w.left,
            width: w.width,
            height: w.height,
            zoom: w.zoom,
            view: w.view,
            ..Window::new(
                self.windows.iter().map(|w| w.id).max().unwrap_or(0) + 1,
                Browse::go(w.record.table, w.record.id),
                w.found.clone(),
            )
        };
        self.windows.push(next);
        0
    }

    /// *Fermer fenêtre* (front): its locks go. The last window stays.
    pub fn close_window(&mut self) -> u16 {
        if self.windows.len() > 1
            && let Some(w) = self.windows.pop()
        {
            self.locks.close_window(w.id);
        }
        0
    }

    // ---- SCR-16: windows ----

    /// This file's name (the stem of [`Runtime::path`]).
    pub fn file_name(&self) -> String {
        stem(&self.path)
    }

    /// Window `w`'s name: its own, else the file's.
    pub fn name_of(&self, w: &Window) -> String {
        w.name.clone().unwrap_or_else(|| self.file_name())
    }

    /// `WindowNames`: front first, windows with an empty name left out.
    pub fn window_names(&self) -> Vec<String> {
        self.windows
            .iter()
            .rev()
            .map(|w| self.name_of(w))
            .filter(|n| !n.is_empty())
            .collect()
    }

    /// `Get ( WindowTop )`, `Get ( WindowLeft )`, `Get ( WindowWidth )`,
    /// `Get ( WindowHeight )` of the front window.
    pub fn window_geometry(&self) -> (i32, i32, i32, i32) {
        let w = self.window();
        (w.top, w.left, w.width, w.height)
    }

    /// `Get ( WindowZoomLevel )`.
    pub fn window_zoom_level(&self) -> u16 {
        self.window().zoom
    }

    /// `Get ( LayoutViewState )`.
    pub fn layout_view_state(&self) -> u8 {
        self.window().view
    }
    /// LAY-07: the views of the front window's layout (all allowed, Form
    /// by default, without one).
    pub fn layout_views(&self) -> crate::layouts::Views {
        self.current_layout()
            .map_or(crate::layouts::Views::decode(0), |l| l.views())
    }

    /// `Get ( TextRulerVisible )`.
    pub fn text_ruler_visible(&self) -> bool {
        self.text_ruler
    }

    /// Part `part` as text: `Ok(None)` without the part.
    fn text_part(
        &mut self,
        step: &Step,
        part: u16,
        calc: &mut dyn Calc,
    ) -> Result<Option<String>, u16> {
        match self.eval(step, part, calc) {
            Some(Ok(v)) => Ok(Some(calc.text(&v))),
            Some(Err(c)) => Err(c),
            None => Ok(None),
        }
    }

    /// Parts `0001`–`0004` as numbers (height, width, top, left); an empty
    /// or non-numeric value is `None`, kept unchanged (🔸 non-numeric).
    fn geometry(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<[Option<i32>; 4], u16> {
        let mut g = [None; 4];
        for (i, part) in (1u16..=4).enumerate() {
            g[i] = self
                .text_part(step, part, calc)?
                .and_then(|t| number(&t))
                .map(|n| n.round() as i32);
        }
        Ok(g)
    }

    /// The step's window name: `None` for the front window.
    fn target_name(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<Option<String>, u16> {
        match scripts::target_of(step).name {
            Some(f) => {
                let v = calc.eval(&f, self)?;
                Ok(Some(calc.text(&v)))
            }
            None => Ok(None),
        }
    }

    /// The index of the step's window: the front one, or the front-most
    /// of that name (🔸 compared exactly); else 112.
    fn target(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<usize, u16> {
        let name = self.target_name(step, calc)?;
        let names: Vec<String> = self.windows.iter().map(|w| self.name_of(w)).collect();
        windowsteps::target(&names, name.as_deref())
    }

    /// The stamp of the next window brought to the front.
    fn next_z(&self) -> u64 {
        let w = self.windows.iter().map(|w| w.z);
        w.chain(self.open_files.iter().map(|f| f.z))
            .max()
            .unwrap_or(0)
            + 1
    }

    /// Window `i` comes to the front.
    fn bring_front(&mut self, i: usize) {
        let mut w = self.windows.remove(i);
        w.z = self.next_z();
        self.windows.push(w);
    }

    /// *Sélectionner fenêtre* by name, for callers: 112 when missing.
    pub fn select_window(&mut self, name: &str) -> u16 {
        self.select(Some(name))
    }

    /// *Sélectionner fenêtre*: this file's window comes to the front; else
    /// another file's window (SCH-05 v1.4 X13), the script staying in its
    /// own file's front window. Neither: 112.
    fn select(&mut self, name: Option<&str>) -> u16 {
        let names: Vec<String> = self.windows.iter().map(|w| self.name_of(w)).collect();
        match windowsteps::target(&names, name) {
            Ok(i) => {
                self.bring_front(i);
                0
            }
            Err(c) => {
                let z = self.next_z();
                let n = name.map(str::to_lowercase);
                let other = self.open_files.iter_mut().find(|f| {
                    !f.hidden && n.as_deref() == Some(stem(&f.path).to_lowercase().as_str())
                });
                match other {
                    Some(f) => {
                        f.z = z;
                        0
                    }
                    None => c,
                }
            }
        }
    }

    // ---- SCR-21: Show Custom Dialog ----

    /// `Get ( LastMessageChoice )`.
    pub fn last_message_choice(&self) -> u8 {
        self.last_message_choice
    }

    fn text_of(&mut self, f: Option<&scripts::Calc>, calc: &mut dyn Calc) -> Result<String, u16> {
        match f {
            Some(f) => {
                let v = calc.eval(f, self)?;
                Ok(calc.text(&v))
            }
            None => Ok(String::new()),
        }
    }

    /// The current value of repetition `rep` of the step's field.
    fn field_text(&self, target: Option<&(u32, Field)>, rep: u16) -> Result<String, RecordError> {
        let Some((id, field)) = target else {
            return Ok(String::new());
        };
        let fid = u16::try_from(*id).unwrap_or(0);
        let b = &self.window().record;
        if field.options().global() {
            return Ok(read_global_rep(&self.file, b.table, fid, rep)?.unwrap_or_default());
        }
        if !self.has_record()? {
            return Ok(String::new());
        }
        let r = b.record(&self.file)?;
        Ok(r.fields
            .get(&fid)
            .and_then(|f| f.get(&rep))
            .cloned()
            .unwrap_or_default())
    }

    /// Show Custom Dialog (SCR-21 §2.3): [`Runtime::respond`] answers;
    /// the button is `Get ( LastMessageChoice )`; the input is written to
    /// its field only for a button with « valider ».
    fn custom_dialog(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let d = scripts::custom_dialog_of(step);
        // ponytail: this runtime shows input field 1 with a field target
        // only; the script engine (`script` crate) runs all three, with
        // variable targets and the password character.
        let input = match &d.inputs[0] {
            Some(i) if matches!(i.target, scripts::InputTarget::Field(_)) => Some(&i.label),
            _ => None,
        };
        let mut shown = ShownDialog::default();
        let r = (|| -> Result<(), u16> {
            shown.title = self.text_of(d.title.as_ref(), calc)?;
            shown.message = self.text_of(d.message.as_ref(), calc)?;
            for (i, b) in d.buttons.iter().enumerate() {
                if let Some(b) = b {
                    let label = match &b.label {
                        Some(f) => self.text_of(Some(f), calc)?,
                        None => b.text.clone(),
                    };
                    shown.buttons[i] = Some(label);
                }
            }
            if let Some(l) = input {
                let label = self.text_of(l.as_ref(), calc)?;
                shown.input = Some((label, String::new()));
            }
            Ok(())
        })();
        if let Err(c) = r {
            return Ok(c);
        }
        let target = match input {
            Some(_) => self.field_of(step)?,
            None => None,
        };
        let rep = step.repetition.max(1);
        if let Some(i) = shown.input.as_mut() {
            i.1 = self.field_text(target.as_ref(), rep)?;
        }
        self.dialogs.push(shown.title.clone());
        let answer = (self.respond)(&shown);
        self.last_message_choice = answer.button;
        let commits: Vec<bool> = d
            .buttons
            .iter()
            .map(|b| b.as_ref().is_some_and(|b| b.commit))
            .collect();
        let commit = windowsteps::dialog_commits(&commits, usize::from(answer.button));
        match answer.input {
            Some(text) if commit && input.is_some() => {
                let (fid, field) = match writable(target) {
                    Ok(t) => t,
                    Err(c) => return Ok(c),
                };
                self.write_value(fid, &field, rep, &text)
            }
            _ => Ok(0),
        }
    }

    // ---- SCH-05: external data sources ----

    /// `DatabaseNames`: this file, then the files opened through sources.
    pub fn database_names(&self) -> Vec<String> {
        std::iter::once(self.file_name())
            .chain(self.open_files.iter().map(|f| stem(&f.path)))
            .collect()
    }

    /// SCH-05 v1.2: the windows of the other open files as `(file,
    /// window)`, in opening order: one per file not opened hidden.
    pub fn other_windows(&self) -> Vec<(String, String)> {
        self.open_files
            .iter()
            .filter(|f| !f.hidden)
            .map(|f| (stem(&f.path), stem(&f.path)))
            .collect()
    }

    /// SCH-05 v1.4 (X13): every open file's windows as `(file, window)`,
    /// in stacking order, front first; this file's windows without a name
    /// are named `own`, those with an empty name left out.
    pub fn all_windows(&self, own: &str) -> Vec<(String, String)> {
        let mine = self.windows.iter().rev().map(|w| {
            let n = w.name.clone().unwrap_or_else(|| own.to_string());
            (w.z, own.to_string(), n)
        });
        let others = self.open_files.iter().filter(|f| !f.hidden).map(|f| {
            let n = stem(&f.path);
            (f.z, n.clone(), n)
        });
        let mut v: Vec<_> = mine.filter(|w| !w.2.is_empty()).chain(others).collect();
        // Stable: this file's windows keep their order among equals.
        v.sort_by_key(|w| std::cmp::Reverse(w.0));
        v.into_iter().map(|(_, f, w)| (f, w)).collect()
    }

    /// The file of data source `id` (SCH-05 §2.4): [`resolve_paths`] on
    /// its lines from this file's folder. A missing source: 100.
    pub fn resolve_source(&self, id: u32) -> Result<PathBuf, u16> {
        let src = read_sources(&self.file)
            .ok()
            .and_then(|mut s| s.remove(&id))
            .ok_or(FILE_MISSING)?;
        let var = |n: &str| self.variable(n, 1).to_text(self.locale);
        resolve_paths(self.folder(), &src.paths, &var, &*self.fs)
    }

    /// This file's folder.
    fn folder(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new(""))
    }

    /// [`source_candidates`] from this file's folder, its variables read
    /// now.
    pub(crate) fn candidates(&self, lines: &[SourcePath], ext: bool) -> (Vec<PathBuf>, u16) {
        let var = |n: &str| self.variable(n, 1).to_text(self.locale);
        source_candidates(self.folder(), lines, ext, &var)
    }

    /// Open File on source `id`: the file joins `DatabaseNames`, and
    /// unless `hidden` gets a window ([`Runtime::other_windows`]); the
    /// script's window stays current. Already open: nothing.
    pub fn open_source(&mut self, id: u32, hidden: bool) -> u16 {
        match self.resolve_source(id) {
            Ok(path) => {
                if !self.open_files.iter().any(|f| f.path == path) {
                    if let Some(check) = self.check_reference.as_mut()
                        && let Err(c) = check(&path, self.session.capture)
                    {
                        return c;
                    }
                    let z = self.next_z();
                    self.open_files.push(OpenFile {
                        source: id,
                        path,
                        hidden,
                        z,
                    });
                }
                0
            }
            Err(c) => c,
        }
    }

    /// Close File on source `id`; not open: nothing (🔸 error 0).
    pub fn close_source(&mut self, id: u32) -> u16 {
        self.open_files.retain(|f| f.source != id);
        0
    }

    // ---- SCR-17: data files ----

    /// The step's path list (part `0000`) as local paths, with the error
    /// when none is found.
    fn step_paths(&self, step: &Step) -> (Vec<PathBuf>, u16) {
        match step.parts.get(&0).and_then(|p| p.paths.as_deref()) {
            Some(lines) => self.candidates(lines, false),
            None => (vec![], FILE_MISSING),
        }
    }

    /// Import / Export Records (module notes).
    fn transfer(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let Some(t) = transfer_of(step) else {
            let unknown = step.raw.get(&0x86).is_some_and(|k| format_of(k).is_none());
            return Ok(match step.code == EXPORT_RECORDS && unknown {
                true => UNKNOWN_FILE_TYPE,
                false => COMMAND_INVALID,
            });
        };
        let fm = matches!(&t, Transfer::Import(o) if o.format == Format::FileMaker);
        let (paths, code) = match step.parts.get(&0).and_then(|p| p.paths.as_deref()) {
            Some(lines) => self.candidates(lines, fm),
            None => (vec![], FILE_MISSING),
        };
        match t {
            Transfer::Export(o) => {
                let order = self.related_order(step);
                match (paths.first(), order) {
                    (Some(p), order) if o.format == Format::Excel => {
                        let names_row = excel_options_of(step).names_row;
                        let meta = self.excel_meta(step, calc, names_row, [0, 1, 2, 3]);
                        match order {
                            Some(order) => self.export_order_to(&p.clone(), &o, &order, &meta),
                            None => self.export_to(&p.clone(), &o, &meta),
                        }
                    }
                    (Some(p), Some(order)) => {
                        let meta = XlsxMeta {
                            utc: self.utc_now(),
                            ..XlsxMeta::default()
                        };
                        self.export_order_to(&p.clone(), &o, &order, &meta)
                    }
                    (Some(p), None) => self.export_records(&p.clone(), &o),
                    (None, _) => Ok(code),
                }
            }
            Transfer::Import(o) if matches!(o.format, Format::Folder(_)) => {
                match paths.into_iter().find(|p| self.fs.list_dir(p).is_some()) {
                    Some(p) => self.import_folder(&p, &o),
                    None => Ok(code),
                }
            }
            Transfer::Import(o) => match paths.into_iter().find(|p| self.fs.is_file(p)) {
                Some(p) if fm => self.import_filemaker(&p, &o),
                Some(p) if o.format == Format::Xlsx => self.import_xlsx(&p, &o),
                Some(p) if matches!(o.format, Format::Xml(_)) => self.import_xml(&p, &o),
                Some(p) => self.import_records(&p, &o),
                None => Ok(code),
            },
        }
    }

    /// IO-01 / IO-03 export of the front window's found set to `path`
    /// through [`Runtime::fs`]; 100 when it cannot be written. XML names
    /// this file and, with « Formater selon le modèle actif », the layout.
    /// Excel uses the dialog's defaults ([`Runtime::export_to`] takes the
    /// evaluated options).
    pub fn export_records(&mut self, path: &Path, o: &ExportOptions) -> Result<u16, RecordError> {
        let meta = XlsxMeta {
            utc: self.utc_now(),
            ..XlsxMeta::default()
        };
        self.export_to(path, o, &meta)
    }

    /// The export time from [`Runtime::clock`] (UTC): day serial, seconds.
    fn utc_now(&self) -> (i64, u32) {
        let now = (self.clock)();
        let s: Vec<u32> = now.time.split(':').filter_map(|p| p.parse().ok()).collect();
        let secs = match s[..] {
            [h, m, s] => h * 3600 + m * 60 + s,
            _ => 0,
        };
        (now.today, secs)
    }

    /// IO-02: the step's *Options Excel*, its calculations (sheet, title,
    /// subject, author in `parts`) evaluated (an error is empty, 🔸), at
    /// [`Runtime::clock`].
    fn excel_meta(
        &mut self,
        step: &Step,
        calc: &mut dyn Calc,
        names_row: bool,
        parts: [u16; 4],
    ) -> XlsxMeta {
        let mut text = |part: u16| match self.eval(step, part, calc) {
            Some(Ok(v)) => calc.text(&v),
            _ => String::new(),
        };
        XlsxMeta {
            names_row,
            sheet: text(parts[0]),
            title: text(parts[1]),
            subject: text(parts[2]),
            author: text(parts[3]),
            utc: self.utc_now(),
        }
    }

    /// IO-02 v1.1 §2.5 *Sauvegarder en Excel* (module notes).
    fn save_excel(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let (current, x) = save_excel_of(step);
        let (paths, code) = self.step_paths(step);
        let Some(path) = paths.first().cloned() else {
            return Ok(code);
        };
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let meta = self.excel_meta(step, calc, x.names_row, [0, 2, 3, 4]);
        let mut ids = self.found_ids();
        if current {
            let id = self.window().record.id;
            ids.retain(|&i| i == id);
        }
        let (fields, rows) = self.layout_rows(&ids)?;
        let data = xlsx_file(&fields, &rows, self.locale, &meta);
        Ok(if self.fs.write(&path, &data) {
            0
        } else {
            FILE_MISSING
        })
    }

    /// §2.5: the current layout's field objects as columns (header, type)
    /// and the rows of records `ids` (module notes).
    #[allow(clippy::type_complexity)]
    pub fn layout_rows(
        &self,
        ids: &[u32],
    ) -> Result<(Vec<(String, DataType)>, Vec<Vec<String>>), RecordError> {
        let table = self.window().record.table;
        let ctx = self.context_occurrence();
        let objs = self.layout_objects().unwrap_or_default();
        let occs = read_occurrences(&self.file).unwrap_or_default();
        // (occurrence, field, portal object) per column.
        let mut cols: Vec<(u32, u16, Option<&Object>)> = vec![];
        let mut heads = vec![];
        let mut keys: Vec<(f64, f64)> = vec![];
        for o in &objs.objects {
            let Some(r) = o.field.map(|f| f.field) else {
                continue;
            };
            let Some(t) = self.occurrence_table(r.occurrence) else {
                continue;
            };
            let Some((fid, name, ty)) = export_fields(&self.file, t, &[r.field])?.pop() else {
                continue;
            };
            let portal = Self::portal_of(&objs, o).and_then(|p| objs.get(p));
            let head = match Some(r.occurrence) == ctx {
                true => name,
                false => {
                    let occ = occs.get(&r.occurrence).map_or("", |o| o.name.as_str());
                    format!("{occ}::{name}")
                }
            };
            keys.push(o.bounds.map_or((0.0, 0.0), |b| (b.top, b.left)));
            cols.push((r.occurrence, fid, portal));
            heads.push((head, ty));
        }
        let mut order: Vec<usize> = (0..cols.len()).collect();
        order.sort_by(|&a, &b| {
            let ((ta, la), (tb, lb)) = (keys[a], keys[b]);
            ta.total_cmp(&tb).then(la.total_cmp(&lb))
        });
        let cols: Vec<_> = order.iter().map(|&i| cols[i]).collect();
        let heads: Vec<_> = order.iter().map(|&i| heads[i].clone()).collect();
        let value = |rec: &Record, fid: u16| {
            let v = rec.fields.get(&fid).and_then(|r| r.get(&1));
            v.cloned().unwrap_or_default()
        };
        // The routes to each related occurrence, read once: a portal's from
        // the layout's, a field's in a portal from the portal's (v1.5).
        let mut routes: HashMap<(u32, u32), Option<Hops>> = HashMap::new();
        for &(occ, _, portal) in &cols {
            let to = portal.and_then(|p| p.portal).map_or(occ, |p| p.occurrence);
            for (from, to) in ctx.map(|c| (c, to)).into_iter().chain([(to, occ)]) {
                if (portal.is_some() || from != to) && !routes.contains_key(&(from, to)) {
                    routes.insert((from, to), self.hops_from(from, to));
                }
            }
        }
        let route = |from: u32, to: u32| routes.get(&(from, to)).and_then(Option::as_ref);
        let mut rows = vec![];
        for &id in ids {
            let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
            let rec = read_record(&self.file, &path)?;
            let mut lines = vec![vec![String::new(); cols.len()]];
            // The value of `h`'s end for the first record related to `of`.
            let first = |h: Option<&Hops>, of: u32, occ: u32, fid: u16| {
                let h = h?;
                let rid = *self.follow_hops(h, &[of])?.first()?;
                let r = h.owned.get(&occ)?.records.iter().find(|r| r.0 == rid)?;
                Some(value(&r.1, fid))
            };
            for (k, &(occ, fid, portal)) in cols.iter().enumerate() {
                let Some((p, to)) = portal.and_then(|p| Some((p, p.portal?.occurrence))) else {
                    lines[0][k] = match Some(occ) == ctx {
                        true => value(&rec, fid),
                        false => ctx
                            .and_then(|c| first(route(c, occ), id, occ, fid))
                            .unwrap_or_default(),
                    };
                    continue;
                };
                let Some((h, data)) = ctx
                    .and_then(|c| route(c, to))
                    .and_then(|h| Some((h, h.owned.get(&to)?)))
                else {
                    continue;
                };
                let all = self.follow_hops(h, &[id]).unwrap_or_default();
                let mut all = self.portal_sort(p, all, data);
                if p.portal.is_some_and(|p| p.flags & PORTAL_SCROLL_BAR == 0) {
                    let (first, last) = Self::reachable(p, all.len());
                    all.truncate(last as usize);
                    all.drain(..(first as usize - 1).min(all.len()));
                }
                for (i, rid) in all.into_iter().enumerate() {
                    if lines.len() <= i {
                        lines.push(vec![String::new(); cols.len()]);
                    }
                    let own = || data.records.iter().find(|r| r.0 == rid);
                    lines[i][k] = match occ {
                        o if o == to => own().map(|r| value(&r.1, fid)),
                        o if Some(o) == ctx => Some(value(&rec, fid)),
                        _ => first(route(to, occ), rid, occ, fid),
                    }
                    .unwrap_or_default();
                }
            }
            rows.extend(lines);
        }
        Ok((heads, rows))
    }

    /// IO-02 v1.1 §2.6: the `.xlsx` import of `path` into the front
    /// window's table (module notes). Not an `.xlsx`: 800 (🔸).
    pub fn import_xlsx(&mut self, path: &Path, o: &ImportOptions) -> Result<u16, RecordError> {
        let Some(data) = self.fs.read(path) else {
            return Ok(FILE_MISSING);
        };
        let sheet = o.xlsx.as_ref().map(|x| x.sheet.as_str());
        let Some(wb) = read_sheet(&data, sheet.filter(|s| !s.is_empty())) else {
            return Ok(UNKNOWN_FILE_TYPE);
        };
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let table = self.window().record.table;
        let names_row = o.xlsx.as_ref().is_some_and(|x| x.names_row);
        let fc = read_fields(&self.file, table)?;
        let ty = |f: u32| {
            let def = fc.fields.get(&f).and_then(|f| f.definition);
            def.and_then(|d| d.data_type()).unwrap_or(DataType::Text)
        };
        let imported = |f: u32| o.mapping.iter().any(|&(m, s)| m == f && s == Map::Import);
        // Column j → target field.
        let targets: Vec<Option<u32>> = if o.options & BY_NAME != 0 {
            source_names(&wb, names_row)
                .iter()
                .map(|n| {
                    let n = n.to_lowercase();
                    let same =
                        |f: &&u32| fc.fields.get(f).is_some_and(|x| x.name.to_lowercase() == n);
                    fc.fields
                        .keys()
                        .find(same)
                        .copied()
                        .filter(|&f| imported(f))
                })
                .collect()
        } else {
            let n = wb.rows.iter().map(Vec::len).max().unwrap_or(0);
            (0..n)
                .map(|j| o.mapping.get(j).filter(|m| m.1 == Map::Import).map(|m| m.0))
                .collect()
        };
        let how = import_how(o);
        let mut ids = vec![];
        for row in wb.rows.iter().skip(usize::from(names_row)) {
            let mut rec = Record::default();
            for (cell, target) in row.iter().zip(&targets) {
                let (Some(cell), Some(f)) = (cell, target) else {
                    continue;
                };
                let Ok(fid) = u16::try_from(*f) else {
                    continue;
                };
                let v = import_text(cell, ty(*f), self.locale);
                if !v.is_empty() {
                    rec.fields.entry(fid).or_default().insert(1, v);
                }
            }
            ids.push(self.with_tx(|tx, f, _, l| tx.create_record(f, table, &rec, how, l))?);
        }
        self.found_as(table, ids);
        Ok(0)
    }

    /// [`Runtime::export_records`] with Excel's options `meta`.
    pub fn export_to(
        &mut self,
        path: &Path,
        o: &ExportOptions,
        meta: &XlsxMeta,
    ) -> Result<u16, RecordError> {
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let table = self.window().record.table;
        let ids = self.found_ids();
        let data = match o.format {
            Format::Xml(g) => {
                let name = self.path.file_name().unwrap_or_default().to_string_lossy();
                let layout = match o.layout_formats {
                    true => self.layout_name().unwrap_or_default(),
                    false => String::new(),
                };
                let meta = XmlMeta {
                    database: &name,
                    layout: &layout,
                };
                export_xml(&self.file, table, &ids, g, o, self.locale, &meta)?
            }
            Format::Excel => export_xlsx(&self.file, table, &ids, o, self.locale, meta)?,
            _ => crate::textio::export_text(&self.file, table, &ids, o, self.locale)?,
        };
        Ok(if self.fs.write(path, &data) {
            0
        } else {
            FILE_MISSING
        })
    }

    /// IO-02 v1.4 §2.3.1: `step`'s export order when one of its fields is
    /// related (an occurrence other than the window's, with a route to
    /// it); `None` otherwise, the order then read as plain field ids.
    fn related_order(&self, step: &Step) -> Option<Vec<(u32, u32)>> {
        let order = export_order_of(step)?;
        let ctx = self.context_occurrence();
        let related = |occ: u32| Some(occ) != ctx && self.hops(occ).is_some();
        order.iter().any(|e| related(e.0)).then_some(order)
    }

    /// IO-02 v1.4 §2.3.1: the columns (name, type) and rows of export order
    /// `order` (occurrence, field) over records `ids`: a related field is
    /// named `occurrence::field` and gives one row per related record
    /// ([`related_rows`]), in the order the relationship gives (🔸 its
    /// sort is not applied). An occurrence that is the window's or has no
    /// route to it reads the record's own field.
    #[allow(clippy::type_complexity)]
    fn order_rows(
        &self,
        ids: &[u32],
        order: &[(u32, u32)],
    ) -> Result<(Vec<(String, DataType)>, Vec<Vec<Option<String>>>), RecordError> {
        let table = self.window().record.table;
        let ctx = self.context_occurrence();
        let occs = read_occurrences(&self.file).unwrap_or_default();
        let mut routes: HashMap<u32, Hops> = HashMap::new();
        // (occurrence, field, related) per column.
        let mut cols: Vec<(u32, u16, bool)> = vec![];
        let mut heads = vec![];
        for &(occ, f) in order {
            if Some(occ) != ctx
                && !routes.contains_key(&occ)
                && let Some(h) = self.hops(occ)
            {
                routes.insert(occ, h);
            }
            let related = Some(occ) != ctx && routes.contains_key(&occ);
            let t = match related {
                true => self.occurrence_table(occ).ok_or(RecordError::NoField(f))?,
                false => table,
            };
            let (fid, name, ty) = export_fields(&self.file, t, &[f])?
                .pop()
                .ok_or(RecordError::NoField(f))?;
            let head = match related {
                true => {
                    let o = occs.get(&occ).map_or("", |o| o.name.as_str());
                    format!("{o}::{name}")
                }
                false => name,
            };
            cols.push((occ, fid, related));
            heads.push((head, ty));
        }
        let value = |rec: &Record, fid: u16| {
            let v = rec.fields.get(&fid).and_then(|r| r.get(&1));
            v.cloned().unwrap_or_default()
        };
        let mut rows = vec![];
        for &id in ids {
            let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
            let rec = read_record(&self.file, &path)?;
            let mut own = vec![String::new(); cols.len()];
            let mut rel = vec![];
            for (k, &(occ, fid, related)) in cols.iter().enumerate() {
                if !related {
                    own[k] = value(&rec, fid);
                    continue;
                }
                let Some(h) = routes.get(&occ) else {
                    continue;
                };
                let (Some(all), Some(data)) = (self.follow_hops(h, &[id]), h.owned.get(&occ))
                else {
                    continue;
                };
                let values = all
                    .iter()
                    .map(|rid| {
                        let r = data.records.iter().find(|r| r.0 == *rid);
                        r.map_or(String::new(), |r| value(&r.1, fid))
                    })
                    .collect();
                rel.push((k, values));
            }
            rows.extend(related_rows(own, rel));
        }
        Ok((heads, rows))
    }

    /// [`Runtime::export_to`] for an export order with related fields
    /// (IO-02 v1.4 §2.3.1): Excel and the text formats get the same rows
    /// ([`Runtime::order_rows`]); XML ignores the occurrences (🔸).
    pub fn export_order_to(
        &mut self,
        path: &Path,
        o: &ExportOptions,
        order: &[(u32, u32)],
        meta: &XlsxMeta,
    ) -> Result<u16, RecordError> {
        if matches!(o.format, Format::Xml(_)) {
            return self.export_to(path, o, meta);
        }
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let ids = self.found_ids();
        let (heads, rows) = self.order_rows(&ids, order)?;
        let data = match o.format {
            Format::Excel => {
                let rows: Vec<Vec<String>> = (rows.into_iter())
                    .map(|r| r.into_iter().map(Option::unwrap_or_default).collect())
                    .collect();
                xlsx_file(&heads, &rows, self.locale, meta)
            }
            _ => {
                let names: Vec<String> = heads.iter().map(|h| h.0.clone()).collect();
                let shown: Vec<Vec<Option<String>>> = rows
                    .iter()
                    .map(|r| {
                        r.iter()
                            .zip(&heads)
                            .map(|(v, h)| Some(display(v.as_deref()?, h.1, self.locale)))
                            .collect()
                    })
                    .collect();
                encode(&write_text(&names, &shown, o.format), o.charset)
            }
        };
        Ok(if self.fs.write(path, &data) {
            0
        } else {
            FILE_MISSING
        })
    }

    /// IO-01 import of `path` into the front window's table: one new
    /// record per line, then the found set is the new records. A missing
    /// file is 100 and changes nothing.
    pub fn import_records(&mut self, path: &Path, o: &ImportOptions) -> Result<u16, RecordError> {
        let Some(data) = self.fs.read(path) else {
            return Ok(FILE_MISSING);
        };
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let rows = crate::textio::parse(&crate::textio::decode(&data), o.format);
        let table = self.window().record.table;
        let how = import_how(o);
        let mut ids = vec![];
        for row in rows {
            let mut rec = Record::default();
            for (v, &(f, m)) in row.into_iter().zip(&o.mapping) {
                if let (Ok(f), Map::Import, false) = (u16::try_from(f), m, v.is_empty()) {
                    rec.fields.entry(f).or_default().insert(1, v);
                }
            }
            ids.push(self.with_tx(|tx, f, _, l| tx.create_record(f, table, &rec, how, l))?);
        }
        self.found_as(table, ids);
        Ok(0)
    }

    /// IO-03 v1.2 §2.4: the FMPXMLRESULT import of `path` into the front
    /// window's table (module notes). Missing: 100; not FMPXMLRESULT: 717;
    /// not parsed: 718; the found set unchanged on error.
    pub fn import_xml(&mut self, path: &Path, o: &ImportOptions) -> Result<u16, RecordError> {
        let Some(data) = self.fs.read(path) else {
            return Ok(FILE_MISSING);
        };
        let x = match crate::xmlimport::read_fmpxmlresult(&data) {
            Ok(x) => x,
            Err(e) => {
                self.set_alert(e.alert());
                return Ok(e.code());
            }
        };
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let table = self.window().record.table;
        let fc = read_fields(&self.file, table)?;
        let imported = |f: u32| o.mapping.iter().any(|&(m, s)| m == f && s == Map::Import);
        // COL j → target field.
        let targets: Vec<Option<u32>> = if o.options & BY_NAME != 0 {
            x.fields
                .iter()
                .map(|n| {
                    let n = n.to_lowercase();
                    let same =
                        |f: &&u32| fc.fields.get(f).is_some_and(|x| x.name.to_lowercase() == n);
                    fc.fields
                        .keys()
                        .find(same)
                        .copied()
                        .filter(|&f| imported(f))
                })
                .collect()
        } else {
            let target = |m: &(u32, Map)| (m.1 == Map::Import).then_some(m.0);
            o.mapping.iter().map(target).collect()
        };
        let reps = |f: u32| {
            let def = fc.fields.get(&f).and_then(|f| f.definition);
            def.map_or(1, |d| d.repetitions().max(1))
        };
        let how = import_how(o);
        let mut ids = vec![];
        for row in &x.rows {
            let mut rec = Record::default();
            for (values, target) in row.iter().zip(&targets) {
                let Some(f) = *target else { continue };
                let Ok(fid) = u16::try_from(f) else { continue };
                for (rep, v) in (1..=reps(f)).zip(values) {
                    let v = v.replace("\r\n", "\r").replace('\n', "\r");
                    if !v.is_empty() {
                        rec.fields.entry(fid).or_default().insert(rep, v);
                    }
                }
            }
            ids.push(self.with_tx(|tx, f, _, l| tx.create_record(f, table, &rec, how, l))?);
        }
        self.found_as(table, ids);
        Ok(0)
    }

    /// The front window's found set becomes `ids`, on its first record.
    pub(crate) fn found_as(&mut self, table: u32, ids: Vec<u32>) {
        let w = self.front();
        w.found = FoundSet::new(ids.into_iter().map(u64::from).collect());
        w.record = Browse::go(table, 0);
        self.follow();
    }

    /// IO-04 import from the FileMaker file `path` into the front window's
    /// table (module notes). The source table is the source occurrence's
    /// (missing: 100); its records are read in id order.
    pub fn import_filemaker(&mut self, path: &Path, o: &ImportOptions) -> Result<u16, RecordError> {
        let (Some(src), Ok(())) = (&o.source, o.check()) else {
            return Ok(COMMAND_INVALID);
        };
        let Some(sf) = self.fs.read(path) else {
            return Ok(FILE_MISSING);
        };
        let occ = read_occurrences(&sf)
            .ok()
            .and_then(|mut m| m.remove(&src.occurrence));
        let Some(src_table) = occ.and_then(|o| o.def).map(|d| d.table) else {
            return Ok(FILE_MISSING);
        };
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        // Each source record as the values of the mapping's entries.
        let mut rows = vec![];
        for id in record_ids(&sf, src_table)? {
            let path = record_path(src_table, id).ok_or(RecordError::NotFound(id))?;
            let rec = read_record(&sf, &path)?;
            let row: Vec<String> = (0..o.mapping.len())
                .map(|i| {
                    let f = src.fields.get(i).and_then(|&f| u16::try_from(f).ok());
                    let v = f.and_then(|f| rec.fields.get(&f)?.get(&1));
                    v.cloned().unwrap_or_default()
                })
                .collect();
            rows.push(row);
        }
        // A match field is written too: equal on an update, the key of a
        // record added (🔸 « Ajouter données restantes »).
        let fill = |rec: &mut Record, row: &[String]| {
            for (&(f, m), v) in o.mapping.iter().zip(row) {
                let Ok(f) = u16::try_from(f) else { continue };
                match (m, v.is_empty()) {
                    (Map::Skip, _) => {}
                    (_, false) => {
                        rec.fields.entry(f).or_default().insert(1, v.clone());
                    }
                    (_, true) => {
                        if let Some(r) = rec.fields.get_mut(&f) {
                            r.remove(&1);
                        }
                    }
                }
            }
        };
        let table = self.window().record.table;
        let how = import_how(o);
        let targets = self.found_ids();
        let read = |file: &[u8], id: u32| {
            let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
            read_record(file, &path).map_err(RecordError::from)
        };
        let mut ids = vec![];
        let mut add = vec![];
        match o.method {
            Method::Add => add = rows,
            Method::Replace => {
                if targets.len() != rows.len() {
                    return Ok(IMPORT_COUNT_MISMATCH);
                }
                for (&id, row) in targets.iter().zip(&rows) {
                    let mut rec = read(&self.file, id)?;
                    fill(&mut rec, row);
                    self.with_tx(|tx, f, _, l| tx.update_record(f, table, id, &rec, how, l))?;
                }
                ids = targets;
            }
            Method::Update => {
                let keys: Vec<(usize, u16)> = o
                    .mapping
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, m))| *m == Map::Match)
                    .filter_map(|(i, &(f, _))| Some((i, u16::try_from(f).ok()?)))
                    .collect();
                let mut by_key: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
                for (n, &id) in targets.iter().enumerate() {
                    let rec = read(&self.file, id)?;
                    let k = keys
                        .iter()
                        .map(|(_, f)| {
                            let v = rec.fields.get(f).and_then(|r| r.get(&1));
                            v.cloned().unwrap_or_default()
                        })
                        .collect();
                    by_key.entry(k).or_default().push(n);
                }
                let mut hit = vec![false; targets.len()];
                for row in rows {
                    let k: Vec<String> = keys.iter().map(|&(i, _)| row[i].clone()).collect();
                    let Some(ns) = by_key.get(&k) else {
                        if o.options & ADD_REMAINING != 0 {
                            add.push(row);
                        }
                        continue;
                    };
                    for &n in ns {
                        let id = targets[n];
                        let mut rec = read(&self.file, id)?;
                        fill(&mut rec, &row);
                        self.with_tx(|tx, f, _, l| tx.update_record(f, table, id, &rec, how, l))?;
                        hit[n] = true;
                    }
                }
                ids = targets
                    .iter()
                    .zip(hit)
                    .filter(|(_, h)| *h)
                    .map(|(&id, _)| id)
                    .collect();
            }
        }
        for row in add {
            let mut rec = Record::default();
            fill(&mut rec, &row);
            ids.push(self.with_tx(|tx, f, _, l| tx.create_record(f, table, &rec, how, l))?);
        }
        self.found_as(table, ids);
        Ok(0)
    }

    /// Sets the step's variable target (part `0020`), if any.
    fn put(&mut self, step: &Step, v: Value) {
        if let Some(name) = step.parts.get(&TARGET_PART).and_then(|p| p.name.clone()) {
            self.set_variable(&name, i64::from(step.repetition.max(1)), v);
        }
    }

    /// Part `part` as a whole number; `None` without the part or a number.
    fn number_part(
        &mut self,
        step: &Step,
        part: u16,
        calc: &mut dyn Calc,
    ) -> Result<Option<i64>, u16> {
        Ok(self
            .text_part(step, part, calc)?
            .and_then(|t| number(&t))
            .map(|n| n as i64))
    }

    /// The open data file named by part `0001`; unknown: 100.
    fn data_id(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u32, u16> {
        self.number_part(step, 1, calc)?
            .and_then(|n| u32::try_from(n).ok())
            .filter(|id| self.data_files.contains_key(id))
            .ok_or(FILE_MISSING)
    }

    /// One SCR-17 step (module notes).
    fn data_step(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<(), u16> {
        let num = |n: usize| Value::number(cal02::Number::from_i64(n as i64));
        // FileMaker quits on a format out of range: refused first.
        let bad_format = match step.code {
            WRITE_TO_DATA_FILE => !(WRITE_UTF16..=WRITE_UTF8).contains(&step.param),
            READ_FROM_DATA_FILE => !(READ_UTF16..=READ_BYTES).contains(&step.param),
            _ => false,
        };
        if bad_format {
            return Err(COMMAND_INVALID);
        }
        match step.code {
            GET_FILE_EXISTS => {
                let (paths, _) = self.step_paths(step);
                let e = paths.iter().any(|p| self.fs.is_file(p));
                self.put(step, num(usize::from(e)));
            }
            GET_FILE_SIZE | OPEN_DATA_FILE | DELETE_FILE | RENAME_FILE => {
                let (paths, code) = self.step_paths(step);
                let path = paths.into_iter().find(|p| self.fs.is_file(p)).ok_or(code)?;
                match step.code {
                    GET_FILE_SIZE => {
                        let n = self.fs.read(&path).ok_or(FILE_MISSING)?.len();
                        self.put(step, num(n));
                    }
                    OPEN_DATA_FILE => {
                        self.last_data_id += 1;
                        let id = self.last_data_id;
                        self.data_files.insert(id, DataFile { path, pos: 0 });
                        self.put(step, num(id as usize));
                    }
                    DELETE_FILE => {
                        if !self.fs.remove(&path) {
                            return Err(FILE_MISSING);
                        }
                    }
                    _ => {
                        let name = self.text_part(step, 1, calc)?.unwrap_or_default();
                        let name = name.trim();
                        let to = path.with_file_name(name);
                        if name.is_empty() || self.fs.is_file(&to) || !self.fs.rename(&path, &to) {
                            return Err(FILE_MISSING);
                        }
                    }
                }
            }
            CREATE_DATA_FILE => {
                let (paths, code) = self.step_paths(step);
                let path = paths.into_iter().next().ok_or(code)?;
                if !self.fs.is_file(&path) {
                    if step.flags & NEWLINE_OR_FOLDERS != 0
                        && let Some(dir) = path.parent()
                    {
                        self.fs.create_dir_all(dir);
                    }
                    if !self.fs.write(&path, &[]) {
                        return Err(FILE_MISSING);
                    }
                }
            }
            CLOSE_DATA_FILE => {
                let id = self.data_id(step, calc)?;
                self.data_files.remove(&id);
            }
            GET_DATA_FILE_POSITION => {
                let id = self.data_id(step, calc)?;
                let pos = self.data_files[&id].pos;
                self.put(step, num(pos));
            }
            SET_DATA_FILE_POSITION => {
                let id = self.data_id(step, calc)?;
                let pos = self.number_part(step, 2, calc)?.unwrap_or(0).max(0);
                if let Some(f) = self.data_files.get_mut(&id) {
                    f.pos = usize::try_from(pos).unwrap_or(usize::MAX);
                }
            }
            WRITE_TO_DATA_FILE => {
                let id = self.data_id(step, calc)?;
                let text = self.text_part(step, 2, calc)?.unwrap_or_default();
                let bytes = encode_data(&text, step.param, step.flags & NEWLINE_OR_FOLDERS != 0);
                let f = self.data_files[&id].clone();
                let mut data = self.fs.read(&f.path).ok_or(FILE_MISSING)?;
                // 🔸 a position past the end writes at the end.
                let pos = datasteps::write_at(&mut data, f.pos, &bytes);
                if !self.fs.write(&f.path, &data) {
                    return Err(FILE_MISSING);
                }
                if let Some(d) = self.data_files.get_mut(&id) {
                    d.pos = pos;
                }
            }
            _ => {
                // Read from Data File.
                let id = self.data_id(step, calc)?;
                let amount = if step.flags & HAS_AMOUNT != 0 {
                    let n = self.number_part(step, 2, calc)?.unwrap_or(0).max(0);
                    Some(usize::try_from(n).unwrap_or(usize::MAX))
                } else {
                    None
                };
                let f = self.data_files[&id].clone();
                let data = self.fs.read(&f.path).ok_or(FILE_MISSING)?;
                let (from, to) = datasteps::read_range(data.len(), f.pos, amount, step.param);
                if let Some(d) = self.data_files.get_mut(&id) {
                    d.pos = to;
                }
                let text = decode_data(&data[from..to], step.param);
                self.put(step, Value::Text(text));
                if datasteps::short_read((from, to), amount, step.param) {
                    return Err(datasteps::DATA_MISSING);
                }
            }
        }
        Ok(())
    }

    // ---- SCR-11: navigation ----

    /// The active field, object and portal row of the front window.
    pub fn active(&self) -> &Active {
        &self.window().active
    }

    /// `Get ( ActiveFieldName )`: empty without an active field.
    pub fn active_field_name(&self) -> String {
        let name = || {
            let f = self.window().active.field?;
            let table = self.occurrence_table(f.occurrence)?;
            Some(
                read_fields(&self.file, table)
                    .ok()?
                    .fields
                    .remove(&f.field)?
                    .name,
            )
        };
        name().unwrap_or_default()
    }

    /// `Get ( ActiveRepetitionNumber )`: 0 without an active field.
    pub fn active_repetition_number(&self) -> u16 {
        self.window().active.repetition
    }

    /// `Get ( ActivePortalRowNumber )`: 0 outside a portal row.
    pub fn active_portal_row_number(&self) -> u32 {
        self.window().active.row
    }

    /// `Get ( ActiveLayoutObjectName )`: empty for an unnamed object, and
    /// for the field of a portal row (CAL-34 §2.2 🔸).
    pub fn active_layout_object_name(&self) -> String {
        let w = self.window();
        if w.active.row > 0 && w.active.field.is_some() {
            return String::new();
        }
        w.layout
            .zip(w.active.object)
            .and_then(|(l, o)| self.object_name(l, o))
            .unwrap_or_default()
    }

    /// `Get ( ActiveFieldTableName )`: the active field's occurrence name
    /// (CAL-34 §2.2), empty without an active field.
    pub fn active_field_table_name(&self) -> String {
        self.window()
            .active
            .field
            .and_then(|f| read_occurrences(&self.file).ok()?.remove(&f.occurrence))
            .map(|o| o.name)
            .unwrap_or_default()
    }

    /// `Get ( ActiveFieldContents )` (CAL-34 §2.2): the active field's
    /// text, the first request's criterion in find mode; empty without an
    /// active field.
    pub fn active_field_contents(&self) -> String {
        self.active_text().unwrap_or_default()
    }

    /// The active field is a field of the window's table, outside a portal.
    fn local_active(&self) -> bool {
        let w = self.window();
        w.active.portal.is_none()
            && w.active
                .field
                .is_some_and(|f| self.occurrence_table(f.occurrence) == Some(w.record.table))
    }

    /// The active field's text (`None` without one): in find mode the
    /// criterion of the first request (🔸 the current request is not
    /// modelled); a related field's from the active portal row (its first
    /// row at row 0), else from the first related record.
    fn active_text(&self) -> Option<String> {
        let w = self.window();
        let f = w.active.field?;
        let local = self.local_active();
        if let Some(reqs) = &w.find {
            let name = self.active_field_name();
            let crit = reqs
                .first()
                .and_then(|r| r.criteria.iter().find(|c| local && c.0 == name));
            return Some(crit.map(|c| c.1.clone()).unwrap_or_default());
        }
        if local {
            return Some(
                self.edit_target()
                    .ok()
                    .flatten()
                    .map(|t| t.text)
                    .unwrap_or_default(),
            );
        }
        Some(self.related_text(f).unwrap_or_default())
    }

    fn related_text(&self, f: scripts::FieldRef) -> Option<String> {
        let a = &self.window().active;
        let portal = a
            .portal
            .zip(self.layout_objects())
            .and_then(|(id, o)| o.get(id).cloned())
            .filter(|p| p.portal.is_some_and(|p| p.occurrence == f.occurrence));
        let id = match portal {
            Some(p) => {
                let rows = self.portal_rows(&p);
                let first = Self::reachable(&p, rows.len()).0;
                *rows.get(a.row.max(first) as usize - 1)?
            }
            None => *self
                .related(f.occurrence, &[self.window().record.id])?
                .0
                .first()?,
        };
        let t = table_data(&self.file, self.occurrence_table(f.occurrence)?).ok()?;
        let fid = u16::try_from(f.field).ok()?;
        let rec = &t.records.iter().find(|r| r.0 == id)?.1;
        rec.fields.get(&fid)?.get(&a.repetition.max(1)).cloned()
    }

    /// The name of object `id` of layout `layout`: [`Runtime::object_names`],
    /// else the stored name (LAY-02 v1.4 §2.9).
    pub fn object_name(&self, layout: u32, id: u32) -> Option<String> {
        self.object_names
            .get(&(layout, id))
            .cloned()
            .or_else(|| read_objects(&self.file, layout).ok()?.get(id)?.name.clone())
    }

    /// The base table of local occurrence `occ`.
    fn occurrence_table(&self, occ: u32) -> Option<u32> {
        let o = read_occurrences(&self.file).ok()?.remove(&occ)?;
        o.def.filter(|d| d.source == 0).map(|d| d.table)
    }

    /// The occurrence the front window shows: its layout's, else the first
    /// of its table.
    pub fn context_occurrence(&self) -> Option<u32> {
        if let Some(o) = self.current_layout().and_then(|l| l.occurrence()) {
            return Some(o);
        }
        let table = self.window().record.table;
        read_occurrences(&self.file)
            .ok()?
            .into_values()
            .find(|o| o.def.is_some_and(|d| d.source == 0 && d.table == table))
            .map(|o| o.id)
    }

    fn layout_objects(&self) -> Option<LayoutObjects> {
        read_objects(&self.file, self.window().layout?).ok()
    }

    /// Makes layout `id` current in the front window (SCR-11 §2.1): the
    /// open record is committed, the layout left keeps its found set, the
    /// one entered gets back its own (module notes for a first visit).
    pub fn enter_layout(&mut self, id: u32) -> Result<u16, RecordError> {
        if self.window().layout == Some(id) {
            return Ok(0);
        }
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let entry = crate::layouts::read_layouts(&self.file)
            .ok()
            .and_then(|mut l| l.remove(&id));
        let here = self.window().record.table;
        let from = self.context_occurrence();
        let view = entry.as_ref().map_or(0, |l| l.views().default);
        let to = entry
            .and_then(|l| l.occurrence())
            .and_then(|o| Some((o, self.occurrence_table(o)?)));
        let table = to.map_or(here, |t| t.1);
        // Layouts of one occurrence share its found set.
        if let Some((to, _)) = to.filter(|t| Some(t.0) != from) {
            let all = record_ids(&self.file, table)?;
            let w = self.front();
            let saved = w.saved.remove(&to).filter(|s| s.0 == table);
            let set = match saved {
                Some((_, f)) => f,
                None => FoundSet::new(all.into_iter().map(u64::from).collect()),
            };
            let left = std::mem::replace(&mut w.found, set);
            if let Some(from) = from {
                w.saved.insert(from, (here, left));
            }
        }
        let w = self.front();
        let current = w.found.current_record().and_then(|r| u32::try_from(r).ok());
        w.record = Browse::go(table, current.unwrap_or(0));
        w.layout = Some(id);
        w.active = Active::default();
        // LAY-07 §2.1: the layout's default view (🔸 the spec saw it on
        // opening the file only; it is used on every layout change).
        w.view = view;
        self.settle()?;
        Ok(0)
    }

    /// A calculation part as a number (`"2x"` is 2); `Err` the step's
    /// error, `Ok(None)` when absent or not a number.
    fn number_of(
        &mut self,
        step: &Step,
        part: u16,
        calc: &mut dyn Calc,
    ) -> Result<Option<f64>, u16> {
        let text = match self.eval(step, part, calc) {
            Some(Ok(v)) => calc.text(&v),
            Some(Err(c)) => return Err(c),
            None => return Ok(None),
        };
        let l = cal02::Locale {
            decimal: self.locale.decimal_sep,
            month_first: false,
        };
        Ok(cal02::text_to_number(&text, &l)
            .ok()
            .flatten()
            .map(|n| n.to_f64()))
    }

    /// *Activer modèle* (SCR-11 §2.1).
    fn go_to_layout(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let layouts = |file: &[u8]| -> Vec<(u32, String, bool)> {
            let kinds = crate::layouts::read_layouts(file).unwrap_or_default();
            crate::layouts::read_layout_list(file)
                .unwrap_or_default()
                .into_iter()
                .map(|(id, name)| {
                    let is = kinds
                        .get(&id)
                        .is_some_and(|l| l.kind() == crate::layouts::Kind::Layout);
                    (id, name, is)
                })
                .collect()
        };
        let target = match step.param {
            1 => self.start_layout,
            3 => {
                let name = match self.eval(step, 5, calc) {
                    Some(Ok(v)) => calc.text(&v),
                    Some(Err(c)) => return Ok(c),
                    None => String::new(),
                };
                navsteps::layout_named(layouts(&self.file), &name)
            }
            4 => match self.number_of(step, 5, calc) {
                Err(c) => return Ok(c),
                Ok(n) => navsteps::layout_numbered(
                    layouts(&self.file).into_iter().map(|l| (l.0, l.2)),
                    n,
                ),
            },
            5 => match step.reference {
                Some(ObjRef::Object(id)) => Some(id),
                _ => None,
            },
            _ => return Ok(0),
        };
        match target {
            Some(id) => Ok(self.switch_layout(id, calc)?.unwrap_or(0)),
            None => Ok(LAYOUT_MISSING),
        }
    }

    /// The portal holding field object `o` (module notes).
    fn portal_of(objs: &LayoutObjects, o: &Object) -> Option<u32> {
        if !o.in_portal() {
            return None;
        }
        // The last portal whose objects start at or before `o` (as IO-07's
        // `ObjectList`), else the first one.
        let portals = || objs.objects.iter().filter(|p| p.portal.is_some());
        let first = |p: &&Object| p.portal.and_then(|p| p.first_object);
        portals()
            .filter(|p| first(p).is_some_and(|f| f <= o.id))
            .max_by_key(first)
            .or_else(|| portals().next())
            .map(|p| p.id)
    }

    /// Field object `o` becomes active at repetition `rep` (its first
    /// shown one when `None`); `false` when `o` does not show `rep`.
    fn enter_field(&mut self, objs: &LayoutObjects, o: &Object, rep: Option<u16>) -> bool {
        let Some(fo) = o.field else { return false };
        let first = u16::try_from(fo.repetition.max(1)).unwrap_or(1);
        let count = shown_repetitions(fo.repetitions.unwrap_or(1)).0;
        let Some(rep) = navsteps::shown_repetition(rep, first, count) else {
            return false;
        };
        self.front().active = Active {
            field: Some(fo.field),
            repetition: rep,
            object: Some(o.id),
            portal: Self::portal_of(objs, o),
            row: 0,
            selection: (0, 0),
            modified: false,
        };
        true
    }

    /// *Activer rubrique* (SCR-11 §2.2).
    fn go_to_field(&mut self, step: &Step, calc: &mut dyn Calc) -> u16 {
        let Some(ObjRef::Field(f)) = step.reference else {
            self.front().active = Active::default();
            return 0;
        };
        let rep = if step.flags & HAS_CALC != 0 {
            match self.number_of(step, 10, calc) {
                Err(c) => return c,
                Ok(n) => n.and_then(|n| u16::try_from(n.trunc() as i64).ok()),
            }
        } else {
            Some(step.repetition.max(1))
        };
        // SCR-11 v1.3 §2.2: the repetition given, or 1, provided some
        // object on the layout shows it; otherwise 102 and no field active.
        let count = self.field_repetitions(f);
        let all = step.flags & SELECT_ALL != 0;
        let Some(objs) = self.layout_objects() else {
            let Some(rep) = navsteps::wanted_repetition(rep, count, |_| true) else {
                self.front().active = Active::default();
                return FIELD_MISSING;
            };
            self.front().active = Active {
                field: Some(f),
                repetition: rep,
                ..Active::default()
            };
            self.place_cursor(all);
            return 0;
        };
        let shows = |o: &Object, r: u16| {
            o.field.is_some_and(|fo| {
                let first = u16::try_from(fo.repetition.max(1)).unwrap_or(1);
                let n = shown_repetitions(fo.repetitions.unwrap_or(1)).0;
                navsteps::shown_repetition(Some(r), first, n).is_some()
            })
        };
        let objects: Vec<Object> = objs
            .field_index
            .iter()
            .filter(|e| e.occurrence == f.occurrence && e.field == f.field && e.value != [9])
            .filter_map(|e| objs.get(e.object).filter(|o| o.field.is_some()))
            .cloned()
            .collect();
        if objects.is_empty() {
            return FIELD_MISSING;
        }
        let wanted =
            navsteps::wanted_repetition(rep, count, |r| objects.iter().any(|o| shows(o, r)));
        let Some((o, rep)) =
            wanted.and_then(|r| objects.iter().find(|o| shows(o, r)).map(|o| (o, r)))
        else {
            self.front().active = Active::default();
            return FIELD_MISSING;
        };
        self.enter_field(&objs, o, Some(rep));
        self.place_cursor(all);
        0
    }

    /// The number of repetitions of field `f` (1 when unknown).
    fn field_repetitions(&self, f: scripts::FieldRef) -> u16 {
        self.occurrence_table(f.occurrence)
            .and_then(|t| read_fields(&self.file, t).ok())
            .and_then(|fc| fc.fields.get(&f.field)?.definition)
            .map_or(1, |d| d.repetitions().max(1))
    }

    /// The route from the window's occurrence to `to` (SCH-04 §2.4), with
    /// the data of every occurrence on it.
    fn hops(&self, to: u32) -> Option<Hops> {
        self.hops_from(self.context_occurrence()?, to)
    }

    /// The route from occurrence `from` to `to`, with the data on it.
    fn hops_from(&self, from: u32, to: u32) -> Option<Hops> {
        let rels = read_relationships(&self.file).ok()?;
        let routes = routes(&rels);
        let mut path = vec![];
        let mut at = from;
        while at != to && path.len() <= rels.rels.len() {
            let rel = &rels.rels.get(routes.get(&at)?.get(&to)?)?.def;
            path.push(rel.clone());
            at = rel.other(at)?;
        }
        let mut owned = BTreeMap::new();
        for o in std::iter::once(from).chain(path.iter().flat_map(|d| [d.occ1, d.occ2])) {
            if let std::collections::btree_map::Entry::Vacant(e) = owned.entry(o) {
                e.insert(table_data(&self.file, self.occurrence_table(o)?).ok()?);
            }
        }
        Some(Hops { from, path, owned })
    }

    /// The records at the end of `h` related to records `sources`, hop by
    /// hop.
    fn follow_hops(&self, h: &Hops, sources: &[u32]) -> Option<Vec<u32>> {
        let l = cal02::Locale {
            decimal: self.locale.decimal_sep,
            month_first: false,
        };
        let mut ids = sources.to_vec();
        let mut occ = h.from;
        let data = h.owned.iter().map(|(&o, d)| (o, d)).collect();
        for rel in &h.path {
            let recs = &h.owned.get(&occ)?.records;
            let current: Vec<&Record> = ids
                .iter()
                .filter_map(|id| recs.iter().find(|r| r.0 == *id).map(|r| &r.1))
                .collect();
            ids = related_to_any(rel, occ, &current, &data, &l)?;
            occ = rel.other(occ)?;
        }
        Some(ids)
    }

    /// The records of occurrence `to` related to records `sources` of the
    /// window's occurrence, hop by hop (SCH-04 §2.4), with `to`'s data.
    fn related(&self, to: u32, sources: &[u32]) -> Option<(Vec<u32>, TableData)> {
        let mut h = self.hops(to)?;
        let ids = self.follow_hops(&h, sources)?;
        Some((ids, h.owned.remove(&to)?))
    }

    /// A portal's related records, in its sort (module notes).
    fn portal_rows(&self, portal: &Object) -> Vec<u32> {
        let Some(p) = portal.portal else {
            return vec![];
        };
        let id = self.window().record.id;
        let Some((ids, t)) = self.related(p.occurrence, &[id]) else {
            return vec![];
        };
        self.portal_sort(portal, ids, &t)
    }

    /// Related records `ids` (with their data `t`) in `portal`'s sort.
    fn portal_sort(&self, portal: &Object, ids: Vec<u32>, t: &TableData) -> Vec<u32> {
        let Some(sort) = &portal.sort else {
            return ids;
        };
        let mut recs: Vec<&(u32, Record)> = ids
            .iter()
            .filter_map(|i| t.records.iter().find(|r| r.0 == *i))
            .collect();
        let l = cal02::Locale {
            decimal: self.locale.decimal_sep,
            month_first: false,
        };
        crate::relations::sort_records(&mut recs, sort, t, &l);
        recs.into_iter().map(|r| r.0).collect()
    }

    /// The rows a portal shows: from its initial row to initial row +
    /// rows − 1, within its related records (SCR-11 §2.3).
    fn reachable(portal: &Object, related: usize) -> (u32, u32) {
        let p = portal.portal;
        let first = p
            .and_then(|p| p.first_row)
            .map_or(1, |r| u32::try_from(r).unwrap_or(1));
        let shown = p.and_then(|p| p.rows).map_or(1.0, |r| r.max(1.0)) as u32;
        navsteps::reachable(first, shown, related)
    }

    /// *Activer rangée externe* (SCR-11 §2.3).
    fn go_to_portal_row(&mut self, step: &Step, calc: &mut dyn Calc) -> u16 {
        let Some(objs) = self.layout_objects() else {
            return RECORD_MISSING;
        };
        let active = self.window().active.clone();
        let portal = active
            .portal
            .and_then(|id| objs.get(id))
            .filter(|o| o.portal.is_some())
            .or_else(|| objs.objects.iter().find(|o| o.portal.is_some()));
        let Some(portal) = portal.cloned() else {
            return RECORD_MISSING;
        };
        let rows = self.portal_rows(&portal);
        let (first, last) = Self::reachable(&portal, rows.len());
        let cur = if active.portal == Some(portal.id) {
            active.row
        } else {
            0
        };
        use foundsteps::Dest;
        let to = match step.param {
            1 => Dest::First,
            2 => Dest::Last,
            3 => Dest::Previous,
            4 => Dest::Next,
            5 => match self.number_of(step, 0, calc) {
                Err(c) => return c,
                Ok(n) => Dest::Nth(n.unwrap_or(0.0)),
            },
            _ => return 0,
        };
        let Some(row) = navsteps::portal_row(to, cur, (first, last)) else {
            if navsteps::leaves_portal(to, step.flags & EXIT_AFTER_LAST != 0, cur, last) {
                self.front().active = Active::default();
            }
            return RECORD_MISSING;
        };
        let inner = portal
            .portal
            .and_then(|p| p.first_object)
            .and_then(|id| objs.get(id))
            .cloned();
        if let Some(o) = &inner {
            self.enter_field(&objs, o, None);
        }
        let a = &mut self.front().active;
        if inner.is_none() {
            *a = Active::default();
        }
        a.portal = Some(portal.id);
        a.row = row;
        0
    }

    /// *Activer enregistrements liés* (SCR-11 §2.5).
    fn go_to_related(&mut self, step: &Step) -> Result<u16, RecordError> {
        let r = related_of(step);
        let here = self.window().record.table;
        let dest = match r.layout {
            Some(l) => crate::layouts::read_layouts(&self.file)
                .ok()
                .and_then(|mut m| m.remove(&l))
                .and_then(|l| l.occurrence())
                .and_then(|o| self.occurrence_table(o))
                .or(Some(here)),
            None => Some(here),
        };
        let fits = navsteps::related_layout(dest, self.occurrence_table(r.table));
        let own = self.context_occurrence() == Some(r.table);
        let active = self.window().active.clone();
        let from_row = self
            .layout_objects()
            .zip(active.portal)
            .and_then(|(o, id)| o.get(id).cloned())
            .filter(|p| active.row > 0 && p.portal.is_some_and(|p| p.occurrence == r.table));
        let (ids, chosen) = match from_row {
            Some(p) if !r.match_all => {
                let rows = self.portal_rows(&p);
                let at = rows.get(active.row as usize - 1).copied();
                (rows, at)
            }
            _ => {
                let sources = if r.match_all {
                    self.found_ids()
                } else {
                    vec![self.window().record.id]
                };
                let ids = self
                    .related(r.table, &sources)
                    .map(|x| x.0)
                    .unwrap_or_default();
                let first = ids.first().copied();
                (ids, first)
            }
        };
        let Some(chosen) = chosen else {
            return Ok(RECORD_MISSING);
        };
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        // FileMaker 26: no related record (101) comes first, and a chosen
        // layout of another table is shown all the same.
        if let Err(wrong) = fits {
            let c = r.layout.map_or(Ok(0), |l| self.enter_layout(l))?;
            return Ok(if c == 0 { wrong } else { c });
        }
        if r.new_window {
            // SCR-16 v1.4 §2.4.1: New Window's style value, in the same
            // place (🔸 never set: run as Document).
            let chrome = self.window().chrome.child(crate::windows::step_style(step));
            self.new_window();
            self.front().chrome = chrome;
        }
        if let Some(l) = r.layout.or(self.window().layout) {
            let c = self.enter_layout(l)?;
            if c != 0 {
                return Ok(c);
            }
        }
        // The layout's own occurrence: only the layout changes.
        if own {
            return Ok(0);
        }
        let all = record_ids(&self.file, self.window().record.table)?;
        let ids64 = |v: Vec<u32>| -> Vec<u64> { v.into_iter().map(u64::from).collect() };
        let w = self.front();
        let to = u64::from(chosen);
        let set = navsteps::related_set(
            &w.found.records,
            ids64(ids),
            || ids64(all),
            &to,
            r.show_only,
        );
        if let Some(set) = set {
            w.found = FoundSet::new(set);
        }
        w.found.current = w.found.records.iter().position(|&x| x == to).unwrap_or(0);
        w.active = Active::default();
        self.follow();
        Ok(0)
    }

    /// *Aller à l'objet* (SCR-11 §2.4).
    fn go_to_object(&mut self, step: &Step, calc: &mut dyn Calc) -> u16 {
        let name = match self.eval(step, 0, calc) {
            Some(Ok(v)) => calc.text(&v),
            Some(Err(c)) => return c,
            None => String::new(),
        };
        let layout = self.window().layout;
        let objs = self.layout_objects().unwrap_or_default();
        let named = navsteps::object_named(
            objs.objects.iter().map(|o| {
                let n = layout.and_then(|l| self.object_names.get(&(l, o.id)));
                (o.id, n.or(o.name.as_ref()))
            }),
            &name,
        );
        if named == Err(COMMAND_INVALID) {
            return COMMAND_INVALID;
        }
        let rep = match self.number_of(step, 1, calc) {
            Err(c) => return c,
            Ok(n) => n.map(|n| u16::try_from(n.trunc() as i64).unwrap_or(0)),
        };
        let Some(o) = named
            .ok()
            .filter(|_| layout.is_some())
            .and_then(|id| objs.get(id))
            .cloned()
        else {
            return OBJECT_MISSING;
        };
        if let Some(fo) = o.field {
            // SCR-11 v1.4 §2.9: the repetition given, or the object's
            // first shown one; otherwise 102 and nothing active (N24).
            let first = u16::try_from(fo.repetition.max(1)).unwrap_or(1);
            let n = shown_repetitions(fo.repetitions.unwrap_or(1)).0;
            let count = self.field_repetitions(fo.field);
            let Some(rep) = navsteps::object_repetition(rep, count, first, n) else {
                self.front().active = Active::default();
                return FIELD_MISSING;
            };
            self.enter_field(&objs, &o, Some(rep));
        } else if o.portal.is_some() {
            let n = self.portal_rows(&o).len();
            let row = if n == 0 { 0 } else { Self::reachable(&o, n).0 };
            self.front().active = Active {
                object: Some(o.id),
                portal: Some(o.id),
                row,
                ..Active::default()
            };
        } else {
            self.front().active = Active {
                object: Some(o.id),
                ..Active::default()
            };
        }
        0
    }
}

/// The active field when it can be edited (SCR-12).
struct Target {
    fid: u16,
    field: Field,
    rep: u16,
    text: String,
}

/// `ch` typed over selection `sel` of `text`: the new text and the
/// insertion point after `ch`.
fn type_into(text: &str, sel: (u32, u32), ch: char) -> (String, u32) {
    splice(text, sel, &ch.to_string())
}

/// The file's records, as the record steps see them (SCR-14).
/// Set Field By Name's names: an occurrence of the front window's table
/// and a field of that table, case ignored.
impl recordsteps::Names for Runtime {
    type Field = (u32, Field);

    fn field(
        &mut self,
        occ: Option<&str>,
        field: &str,
    ) -> Result<Option<(u32, Field)>, RecordError> {
        let table = self.window().record.table;
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        if let Some(occ) = occ {
            let here = read_occurrences(&self.file)?
                .values()
                .any(|o| same(&o.name, occ) && o.def.as_ref().map(|d| d.table) == Some(table));
            if !here {
                return Ok(None);
            }
        }
        Ok(read_fields(&self.file, table)?
            .fields
            .into_iter()
            .find(|(_, f)| same(&f.name, field)))
    }
}

impl recordsteps::Records for Runtime {
    fn may(&mut self, op: crate::privileges::RecordOp) -> Result<(), u16> {
        Runtime::may(self, op)
    }
    fn commit(&mut self) -> Result<u16, RecordError> {
        self.commit_records()
    }
    fn has_record(&mut self) -> Result<bool, RecordError> {
        Runtime::has_record(self)
    }
    fn open_state(&mut self) -> u8 {
        self.window().record.open_state()
    }
    fn lock(&mut self) -> Result<(), u16> {
        Runtime::lock(self)
    }
    fn release(&mut self) {
        Runtime::release(self)
    }
    fn open(&mut self) -> Result<u16, RecordError> {
        self.front().record.open();
        Ok(0)
    }
    fn create(&mut self, copy: bool) -> Result<u16, RecordError> {
        let (table, src) = (self.window().record.table, self.window().record.id);
        let how = WriteWith {
            auto: Some(&NO_AUTO),
            ..WriteWith::default()
        };
        let id = if copy {
            self.with_tx(|tx, f, _, l| tx.duplicate_record(f, table, src, how, l))?
        } else {
            self.with_tx(|tx, f, _, l| tx.create_record(f, table, &Record::default(), how, l))?
        };
        self.front().record = Browse::created(table, id);
        self.add_found(id)?;
        Ok(0)
    }
    fn discard(&mut self) {
        self.front().record.revert();
    }
    fn delete(&mut self) -> Result<(), RecordError> {
        let (t, id) = (self.window().record.table, self.window().record.id);
        self.with_tx(|tx, f, _, l| tx.delete_record(f, t, id, l))?;
        self.settle()
    }
}

// ---- SCR-12: editing ----
impl Runtime {
    /// `Get ( ActiveSelectionStart )`: empty (`None`) without an active
    /// field (SCR-12 annex A, N0).
    pub fn active_selection_start(&self) -> Option<u32> {
        self.selection_now().map(|s| s.0)
    }

    /// `Get ( ActiveSelectionSize )`: empty without an active field.
    pub fn active_selection_size(&self) -> Option<u32> {
        self.selection_now().map(|s| s.1)
    }

    fn selection_now(&self) -> Option<(u32, u32)> {
        let len = self.active_text()?.chars().count() as u32;
        Some(clamp_selection(self.window().active.selection, len))
    }

    /// The active field, when it is a field of the window's table.
    fn edit_target(&self) -> Result<Option<Target>, RecordError> {
        let w = self.window();
        let Some(fref) = w.active.field else {
            return Ok(None);
        };
        if self.occurrence_table(fref.occurrence) != Some(w.record.table) {
            return Ok(None);
        }
        let Some(field) = read_fields(&self.file, w.record.table)?
            .fields
            .remove(&fref.field)
        else {
            return Ok(None);
        };
        let Ok(fid) = u16::try_from(fref.field) else {
            return Ok(None);
        };
        let rep = w.active.repetition.max(1);
        let target = (fref.field, field);
        let text = self.field_text(Some(&target), rep)?;
        Ok(Some(Target {
            fid,
            field: target.1,
            rep,
            text,
        }))
    }

    /// Go to Field's selection: all, or the insertion point at the end.
    fn place_cursor(&mut self, all: bool) {
        let len = self.active_text().map_or(0, |t| t.chars().count() as u32);
        self.front().active.selection = if all { (1, len) } else { (len + 1, 0) };
    }

    /// Set Selection's start (part `0000`) and inclusive end (part `0001`)
    /// on a text of `len` characters (module notes).
    fn selection_of(
        &mut self,
        step: &Step,
        calc: &mut dyn Calc,
        len: u32,
    ) -> Result<(u32, u32), u16> {
        let start = self.number_of(step, 0, calc)?;
        let end = self.number_of(step, 1, calc)?;
        Ok(editsteps::selection(start, end, len))
    }

    /// Cut, Copy, Paste, Clear, Select All and Set Selection (SCR-12
    /// §2.2–§2.5).
    fn edit(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        // v1.2 §2.5.1: a named field that is not active is entered first,
        // the insertion point at its end.
        let entered = match step.reference {
            Some(ObjRef::Field(fr)) => self.window().active.field != Some(fr),
            _ => false,
        };
        if entered {
            let c = self.go_to_field(step, calc);
            if c != 0 {
                return Ok(c);
            }
        }
        let Some(t) = self.edit_target()? else {
            // v1.2 §2.5: Copy with « select entire contents » and no field
            // copies the record.
            if step.code == COPY && selects_all(step) && step.reference.is_none() {
                return self.copy_record();
            }
            return Ok(COMMAND_UNAVAILABLE);
        };
        let len = t.text.chars().count() as u32;
        let sel = editsteps::target(selects_all(step), Some(self.window().active.selection), len);
        let clip;
        let op = match step.code {
            SELECT_ALL_STEP => {
                self.front().active.selection = (1, len);
                return Ok(0);
            }
            SET_SELECTION => {
                match self.selection_of(step, calc, len) {
                    Ok(sel) => self.front().active.selection = sel,
                    Err(c) => return Ok(c),
                }
                return Ok(0);
            }
            COPY => Edit::Copy,
            CUT => Edit::Cut,
            CLEAR => Edit::Clear,
            _ => {
                // An empty clipboard has nothing to paste (v1.2 F03): 3.
                let Some(c) = self.clipboard.text().filter(|c| !c.is_empty()) else {
                    return Ok(COMMAND_UNAVAILABLE);
                };
                clip = c;
                Edit::Paste(&clip)
            }
        };
        // SCR-12 §2.3 through fmstore::runtime::editsteps.
        let e = editsteps::edit(&t.text, sel, op);
        if let Some(c) = &e.copied {
            self.clipboard.set_text(c);
        }
        let after = e.selection;
        let Some(text) = e.text else {
            self.front().active.selection = after;
            // v1.2 F05, v1.3 F11: Clear of an empty selection marks the
            // record modified, in a field it entered or one already active.
            if step.code == CLEAR {
                return self.write_value(t.fid, &t.field, t.rep, &t.text);
            }
            return Ok(0);
        };
        let c = self.write_value(t.fid, &t.field, t.rep, &text)?;
        if c != 0 {
            return Ok(c);
        }
        let action = match step.code {
            CUT => Action::Cut,
            CLEAR => Action::Clear,
            _ => Action::Paste,
        };
        self.record_edit(action, (t.text, sel), (text, after));
        self.front().active.selection = after;
        Ok(0)
    }

    /// Copy with no field (SCR-12 v1.2 §2.5): the current record through
    /// `editsteps::record_copy` (v1.3 F10, v1.4 §2.8): one value per field
    /// object, the repetitions it shows joined by U+001D (v1.5; empty
    /// ones keep their separators, v1.6 F18), top to bottom; a portal's
    /// field objects their shown rows, left to right (F19, F20); a
    /// related field outside a portal and each merge field of a text
    /// object its first related record's value (v1.5 F15), empty with no
    /// relationship (v1.6 F21); hidden tab panels included. With no layout, its table's fields in id order,
    /// repetition 1.
    fn copy_record(&mut self) -> Result<u16, RecordError> {
        if !self.has_record()? {
            return Ok(COMMAND_UNAVAILABLE);
        }
        let table = self.window().record.table;
        let fields = read_fields(&self.file, table)?.fields;
        let mut columns = vec![];
        let Some(objs) = self.layout_objects() else {
            for (i, (id, f)) in fields.iter().enumerate() {
                let v = self.field_text(Some(&(*id, f.clone())), 1)?;
                columns.push(((i as f64, 0.0), vec![v]));
            }
            self.clipboard.set_text(&editsteps::record_copy(columns));
            return Ok(0);
        };
        let own = self.context_occurrence();
        let at = |id| objs.absolute_bounds(id);
        for o in &objs.objects {
            if o.kind == crate::layouts::OBJ_TEXT
                && let (Some(text), Some(b)) = (&o.text, at(o.id))
            {
                for fr in editsteps::merge_fields(text, crate::merge::decode_ref) {
                    let v = self.copy_value(fr, own, &fields, 1)?;
                    columns.push(((b.top, 0.0), vec![v]));
                }
                continue;
            }
            let Some(fo) = o.field else { continue };
            let rep = u16::try_from(fo.repetition.max(1)).unwrap_or(1);
            let n = shown_repetitions(fo.repetitions.unwrap_or(1)).0;
            if let Some(p) = Self::portal_of(&objs, o).and_then(|p| objs.get(p)) {
                if let (Some(pb), Some(b)) = (at(p.id), at(o.id)) {
                    columns.push(((pb.top, b.left), self.portal_column(p, fo.field, rep, n)));
                }
            } else if let Some(b) = at(o.id) {
                let shown = (rep..rep.saturating_add(n))
                    .map(|r| self.copy_value(fo.field, own, &fields, r))
                    .collect::<Result<Vec<_>, _>>()?;
                columns.push(((b.top, 0.0), vec![editsteps::repetitions_value(&shown)]));
            }
        }
        self.clipboard.set_text(&editsteps::record_copy(columns));
        Ok(0)
    }

    /// Repetition `rep` of field `f` in a whole-record copy: the current
    /// record's when `f` is of the layout's occurrence `own`, else the
    /// first related record's (SCR-12 v1.5 F15), empty without one.
    fn copy_value(
        &self,
        f: scripts::FieldRef,
        own: Option<u32>,
        fields: &BTreeMap<u32, Field>,
        rep: u16,
    ) -> Result<String, RecordError> {
        if own == Some(f.occurrence) {
            return match fields.get(&f.field) {
                Some(d) => self.field_text(Some(&(f.field, d.clone())), rep),
                None => Ok(String::new()),
            };
        }
        let fid = u16::try_from(f.field).unwrap_or(0);
        let v = self
            .related(f.occurrence, &[self.window().record.id])
            .and_then(|(ids, t)| {
                let id = *ids.first()?;
                let r = &t.records.iter().find(|r| r.0 == id)?.1;
                r.fields.get(&fid)?.get(&rep).cloned()
            });
        Ok(v.unwrap_or_default())
    }

    /// What a field object in `portal` copies (SCR-12 v1.4 §2.8, F12):
    /// the `n` repetitions of field `f` it shows from `rep`, joined (v1.6
    /// F19), in each row the portal shows, one per related record (F20);
    /// one empty value when it shows none.
    fn portal_column(
        &self,
        portal: &Object,
        f: scripts::FieldRef,
        rep: u16,
        n: u16,
    ) -> Vec<String> {
        let rows = self.portal_rows(portal);
        let (first, last) = Self::reachable(portal, rows.len());
        let t = self
            .occurrence_table(f.occurrence)
            .and_then(|t| table_data(&self.file, t).ok());
        let fid = u16::try_from(f.field).unwrap_or(0);
        let value = |id: &u32, rep: u16| {
            let r = &t.as_ref()?.records.iter().find(|r| r.0 == *id)?.1;
            r.fields.get(&fid)?.get(&rep).cloned()
        };
        let mut out: Vec<String> = (first..=last)
            .filter_map(|r| rows.get(r as usize - 1))
            .map(|id| {
                let shown: Vec<String> = (rep..rep.saturating_add(n))
                    .map(|r| value(id, r).unwrap_or_default())
                    .collect();
                editsteps::repetitions_value(&shown)
            })
            .collect();
        if out.is_empty() {
            out.push(String::new());
        }
        out
    }

    /// The active field's key for the editing history.
    fn edit_key(&self) -> EditKey {
        let w = self.window();
        (
            w.id,
            (w.record.table, w.record.id),
            w.active.field,
            w.active.repetition,
        )
    }

    /// Records a change of the active field (APP-04): a history left by
    /// another field is dropped first.
    fn record_edit(&mut self, action: Action, before: EditState, after: EditState) {
        let here = self.edit_key();
        if self.edits.top_key() != Some(&here) {
            self.edits.clear();
        }
        self.edits.push(action, here, before, after);
    }

    /// The editing history when it belongs to the active field.
    fn edits_here(&self) -> Option<&crate::undo::History<EditKey, EditState>> {
        let here = self.edit_key();
        (here.2.is_some() && self.edits.top_key() == Some(&here)).then_some(&self.edits)
    }

    /// APP-04 §2.1: *Annuler* and *Rétablir* in browse mode, `(label,
    /// enabled)`: the active field's history, else « Impossible… ».
    /// Layout mode uses its own [`crate::undo::LayoutHistory`]'s labels.
    pub fn undo_labels(&self) -> [(String, bool); 2] {
        match self.edits_here() {
            Some(h) => h.labels(),
            None => crate::undo::labels(None, None),
        }
    }

    /// Undo/Redo (SCR-12 §2.4, APP-04 §2.4): the last change of the
    /// active field, its text and selection; nothing to do is 0. Toggle
    /// (🔸) redoes when the last operation was an undo, else undoes.
    fn undo_redo(&mut self, action: UndoAction) -> Result<u16, RecordError> {
        let Some(h) = self.edits_here() else {
            return Ok(0);
        };
        let redo = match action {
            UndoAction::Undo => false,
            UndoAction::Redo => true,
            UndoAction::Toggle => h.toggle_redoes(),
        };
        let Some(t) = self.edit_target()? else {
            return Ok(0);
        };
        let e = if redo {
            self.edits.redo()
        } else {
            self.edits.undo()
        };
        let Some(e) = e else {
            return Ok(0);
        };
        let (text, sel) = if redo {
            e.after.clone()
        } else {
            e.before.clone()
        };
        let c = self.write_value(t.fid, &t.field, t.rep, &text)?;
        if c != 0 {
            return Ok(c);
        }
        self.front().active.selection = sel;
        Ok(0)
    }
}

// ---- SCR-04: layout and object triggers ----
impl Runtime {
    /// `Get ( TriggerKeystroke )`: the key inside OnObjectKeystroke and
    /// OnLayoutKeystroke (a tab character for Tab), empty elsewhere.
    pub fn trigger_keystroke(&self) -> &str {
        &self.keystroke
    }

    /// Runs the trigger of `event` (an object event on the active object)
    /// when the current mode is in its modes; `false` when its script
    /// ended with a false *Fin de script* result.
    fn on(&mut self, event: u16, key: &str, calc: &mut dyn Calc) -> Result<bool, RecordError> {
        let w = self.window();
        let Some(layout) = w.layout else {
            return Ok(true);
        };
        let object = match (event < 100, w.active.object) {
            (false, _) => None,
            (true, Some(o)) => Some(o),
            (true, None) => return Ok(true),
        };
        let bit = 1u8 << self.window_mode();
        let Some(t) = self
            .triggers
            .get(&(layout, object))
            .and_then(|ts| ts.iter().find(|t| t.event == event && t.modes & bit != 0))
            .cloned()
        else {
            return Ok(true);
        };
        let old = std::mem::replace(&mut self.keystroke, key.to_string());
        let param = match &t.param {
            Some(p) => calc.eval(p, self).unwrap_or_else(|_| Value::empty()),
            None => Value::empty(),
        };
        // SCR-04 v1.2 §2.7: fired by a script step, nothing of the error
        // state is saved or restored around it.
        self.in_step_trigger = !self.stack.is_empty();
        let r = self.fire_with(Some(t.script), param, calc);
        self.in_step_trigger = false;
        self.keystroke = old;
        Ok(r?.is_none_or(|v| calc.truth(&v)))
    }

    /// No field is active any more.
    fn leave_field(&mut self) {
        // APP-04 §2.2: the field's undo history goes with it.
        self.edits.clear();
        let w = self.front();
        w.active = Active::default();
        w.record.field_exit();
    }

    /// Leaves the active field: OnObjectValidate and OnObjectSave when it
    /// was typed into, then OnObjectExit; `false` (the field stays active)
    /// when one of them refused.
    fn exit_field(&mut self, calc: &mut dyn Calc) -> Result<bool, RecordError> {
        if self.window().active.field.is_none() {
            return Ok(true);
        }
        if self.window().active.modified {
            for ev in [ON_OBJECT_VALIDATE, ON_OBJECT_SAVE] {
                if !self.on(ev, "", calc)? {
                    return Ok(false);
                }
            }
            self.front().active.modified = false;
        }
        if !self.on(ON_OBJECT_EXIT, "", calc)? {
            return Ok(false);
        }
        self.leave_field();
        Ok(true)
    }

    /// Leaves the field, then OnRecordCommit when the record is open, then
    /// the commit: `None` when a trigger refused, else the commit's error.
    fn leave_record(&mut self, calc: &mut dyn Calc) -> Result<Option<u16>, RecordError> {
        if !self.exit_field(calc)? {
            return Ok(None);
        }
        if self.window().record.can_revert() && !self.on(ON_RECORD_COMMIT, "", calc)? {
            return Ok(None);
        }
        Ok(Some(self.commit_records()?))
    }

    /// Goes to position `at` of the found set: the record is left
    /// ([`Runtime::leave_record`]), OnRecordLoad runs on the new one, and
    /// a field that was active is entered again (OnObjectEnter).
    fn move_to_record(
        &mut self,
        at: usize,
        calc: &mut dyn Calc,
    ) -> Result<Option<u16>, RecordError> {
        let active = self.window().active.clone();
        match self.leave_record(calc)? {
            Some(0) => {}
            other => return Ok(other),
        }
        self.front().found.current = at;
        self.follow();
        self.on(ON_RECORD_LOAD, "", calc)?;
        if active.field.is_some() {
            self.front().active = Active {
                modified: false,
                ..active
            };
            self.on(ON_OBJECT_ENTER, "", calc)?;
        }
        Ok(Some(0))
    }

    /// Changes layout: OnLayoutExit on the old one, the record left, then
    /// OnLayoutEnter and OnRecordLoad on the new one. `None` when a
    /// trigger refused (the layout stays).
    fn switch_layout(&mut self, id: u32, calc: &mut dyn Calc) -> Result<Option<u16>, RecordError> {
        if self.window().layout == Some(id) {
            return Ok(Some(0));
        }
        if !self.on(ON_LAYOUT_EXIT, "", calc)? {
            return Ok(None);
        }
        match self.leave_record(calc)? {
            Some(0) => {}
            other => return Ok(other),
        }
        let c = self.enter_layout(id)?;
        if c == 0 {
            self.on(ON_LAYOUT_ENTER, "", calc)?;
            self.on(ON_RECORD_LOAD, "", calc)?;
        }
        Ok(Some(c))
    }

    /// Before a mode change: leaving find mode drops the active field,
    /// then OnModeExit runs in the old mode; leaving browse mode leaves
    /// the record. `false` when refused.
    fn mode_exit(&mut self, calc: &mut dyn Calc) -> Result<bool, RecordError> {
        let find = self.window().find.is_some();
        if find {
            self.leave_field();
        }
        if !self.on(ON_MODE_EXIT, "", calc)? {
            return Ok(false);
        }
        let left = find || self.leave_record(calc)? == Some(0);
        if left {
            // PRN-01: any mode change leaves preview; CAL-32: the
            // highest page reached is kept for `Get ( PageNumber )`.
            let w = self.front();
            if let Some(p) = w.preview.take() {
                w.chrome.max_page = w.chrome.max_page.max(p.page);
            }
        }
        Ok(left)
    }

    /// After a mode change: find mode makes the first field of the tab
    /// order active (no OnObjectEnter); OnModeEnter runs in the new mode,
    /// then OnRecordLoad in browse mode.
    fn mode_enter(&mut self, calc: &mut dyn Calc) -> Result<(), RecordError> {
        let find = self.window().find.is_some();
        if find && let Some(objs) = self.layout_objects() {
            let first = objs
                .tab_order
                .iter()
                .filter_map(|&id| objs.get(id))
                .chain(&objs.objects)
                .find(|o| o.field.is_some())
                .cloned();
            if let Some(o) = first
                && self.enter_field(&objs, &o, None)
            {
                self.front().active.selection = (1, 0);
            }
        }
        self.on(ON_MODE_ENTER, "", calc)?;
        if !find {
            self.on(ON_RECORD_LOAD, "", calc)?;
        }
        Ok(())
    }

    /// *Activer rubrique* (§2.6): OnObjectExit for a field left, then
    /// OnObjectEnter for the field entered; nothing when it was already
    /// active.
    fn go_to_field_step(&mut self, step: &Step, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let before = self.window().active.clone();
        let c = self.go_to_field(step, calc);
        let after = self.window().active.clone();
        let same = (after.field, after.object, after.repetition)
            == (before.field, before.object, before.repetition);
        if c != 0 || same {
            return Ok(c);
        }
        if before.field.is_some() {
            self.front().active = before;
            if !self.exit_field(calc)? {
                return Ok(0);
            }
        }
        let entered = after.field.is_some();
        self.front().active = after;
        if entered {
            self.on(ON_OBJECT_ENTER, "", calc)?;
        }
        Ok(c)
    }

    /// *Rétablir enreg./requête* of an open record: the values go back,
    /// then OnObjectExit (the field stays active when it refuses) and
    /// OnRecordRevert; a refused OnRecordRevert leaves the record in open
    /// state 2 (🔸 §2.4).
    fn revert_with_triggers(&mut self, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let b = &self.window().record;
        let (open, new) = (b.can_revert(), b.open_state() == 1);
        let c = self.revert_record()?;
        if !open {
            return Ok(c);
        }
        if self.window().active.field.is_some() {
            self.front().active.modified = false;
            if self.on(ON_OBJECT_EXIT, "", calc)? {
                self.leave_field();
            }
        }
        if !self.on(ON_RECORD_REVERT, "", calc)? && !new {
            self.front().record.open();
        }
        Ok(c)
    }

    // ---- the user's actions (for a UI layer) ----

    /// A click into field object `object` of the current layout: the
    /// field left first (validate, save, exit), then OnObjectEnter.
    /// `false` when nothing changed.
    pub fn user_click_field(
        &mut self,
        object: u32,
        calc: &mut dyn Calc,
    ) -> Result<bool, RecordError> {
        if self.window().active.object == Some(object) {
            return Ok(true);
        }
        let Some(objs) = self.layout_objects() else {
            return Ok(false);
        };
        let Some(o) = objs.get(object).filter(|o| o.field.is_some()).cloned() else {
            return Ok(false);
        };
        if !self.exit_field(calc)? || !self.enter_field(&objs, &o, None) {
            return Ok(false);
        }
        self.place_cursor(false);
        self.on(ON_OBJECT_ENTER, "", calc)?;
        Ok(true)
    }

    /// Typing `ch`: OnObjectKeystroke, OnLayoutKeystroke, then the
    /// character replaces the selection and OnObjectModify runs. `false`
    /// when a keystroke trigger refused (nothing typed). Without an active
    /// field only OnLayoutKeystroke runs; in find mode the character is
    /// stored in the first request's criterion (CAL-34).
    pub fn user_type(&mut self, ch: char, calc: &mut dyn Calc) -> Result<bool, RecordError> {
        let key = ch.to_string();
        if self.window().active.field.is_none() {
            self.on(ON_LAYOUT_KEYSTROKE, &key, calc)?;
            return Ok(false);
        }
        if !self.on(ON_OBJECT_KEYSTROKE, &key, calc)?
            || !self.on(ON_LAYOUT_KEYSTROKE, &key, calc)?
        {
            return Ok(false);
        }
        if self.window().find.is_none() {
            let Some(t) = self.edit_target()? else {
                return Ok(false);
            };
            let sel = self.window().active.selection;
            let (text, at) = type_into(&t.text, sel, ch);
            if self.write_value(t.fid, &t.field, t.rep, &text)? != 0 {
                return Ok(false);
            }
            self.record_edit(Action::Typing, (t.text, sel), (text, (at, 0)));
            let a = &mut self.front().active;
            a.selection = (at, 0);
            a.modified = true;
        } else if self.local_active() {
            // CAL-34: typing in find mode writes the first request's
            // criterion.
            let name = self.active_field_name();
            let old = self.active_text().unwrap_or_default();
            let (text, at) = type_into(&old, self.window().active.selection, ch);
            let w = self.front();
            if let Some(r) = w.find.as_mut().and_then(|q| q.first_mut()) {
                match r.criteria.iter_mut().find(|c| c.0 == name) {
                    Some(c) => c.1 = text,
                    None => r.criteria.push((name, text)),
                }
            }
            w.active.selection = (at, 0);
        }
        self.on(ON_OBJECT_MODIFY, "", calc)?;
        Ok(true)
    }

    /// Backspace in browse mode: the selection, else the character before
    /// the insertion point, is deleted; part of the typing step (APP-04
    /// §2.2). `false` when nothing was deleted. Keystroke triggers are not
    /// run (🔸).
    pub fn user_backspace(&mut self) -> Result<bool, RecordError> {
        if self.window().find.is_some() {
            return Ok(false);
        }
        let Some(t) = self.edit_target()? else {
            return Ok(false);
        };
        let len = t.text.chars().count() as u32;
        let mut sel = clamp_selection(self.window().active.selection, len);
        if sel.1 == 0 {
            if sel.0 <= 1 {
                return Ok(false);
            }
            sel = (sel.0 - 1, 1);
        }
        let (text, at) = splice(&t.text, sel, "");
        if self.write_value(t.fid, &t.field, t.rep, &text)? != 0 {
            return Ok(false);
        }
        self.record_edit(Action::Typing, (t.text, sel), (text, (at, 0)));
        let a = &mut self.front().active;
        a.selection = (at, 0);
        a.modified = true;
        Ok(true)
    }

    /// Home (`end` false) or End: the insertion point at the start or the
    /// end of the active field; not recorded for Undo (APP-04 §2.1).
    pub fn user_home_end(&mut self, end: bool) {
        let len = self.active_text().map_or(0, |t| t.chars().count() as u32);
        if self.window().active.field.is_some() {
            self.front().active.selection = if end { (len + 1, 0) } else { (1, 0) };
        }
    }

    /// *Edition › Couper / Copier / Coller / Effacer / Tout sélectionner*
    /// on the active field: the SCR-12 step `code` ([`CUT`], [`COPY`],
    /// [`PASTE`], [`CLEAR`], [`SELECT_ALL_STEP`]) on the selection.
    pub fn user_edit(&mut self, code: u16, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        let step = Step {
            code,
            enabled: true,
            ..Step::default()
        };
        self.edit(&step, calc)
    }

    /// *Edition › Annuler / Rétablir* (Ctrl+Z / Ctrl+Y) in browse mode;
    /// the labels are [`Runtime::undo_labels`].
    pub fn user_undo_redo(&mut self, action: UndoAction) -> Result<u16, RecordError> {
        self.undo_redo(action)
    }

    /// Tab: the keystroke triggers with a tab character, the field is
    /// left, then (LAY-06 §2.2) the next field object of the tab order is
    /// entered (OnObjectEnter, its contents selected 🔸): after the field
    /// left, else the first; wrapping, skipping an object whose hide
    /// calculation is true (LAY-05). Coming back round to the field left
    /// enters nothing (SCR-04 G02 with one field). `false` when a trigger
    /// refused or nothing was left nor entered.
    pub fn user_tab(&mut self, calc: &mut dyn Calc) -> Result<bool, RecordError> {
        let from = self.window().active.object;
        if self.window().active.field.is_none() {
            self.on(ON_LAYOUT_KEYSTROKE, "\t", calc)?;
        } else if !self.on(ON_OBJECT_KEYSTROKE, "\t", calc)?
            || !self.on(ON_LAYOUT_KEYSTROKE, "\t", calc)?
            || !self.exit_field(calc)?
        {
            return Ok(false);
        }
        let left = from.is_some();
        let Some(objs) = self.layout_objects() else {
            return Ok(left);
        };
        let order = &objs.tab_order;
        let start = from
            .and_then(|f| order.iter().position(|&i| i == f))
            .map_or(0, |p| p + 1);
        for k in 0..order.len() {
            let id = order[(start + k) % order.len()];
            if Some(id) == from {
                break;
            }
            let Some(o) = objs.get(id).filter(|o| o.field.is_some()) else {
                continue;
            };
            let hidden = o
                .hide
                .as_ref()
                .is_some_and(|h| calc.eval(h, self).is_ok_and(|v| calc.truth(&v)));
            if hidden || !self.enter_field(&objs, o, None) {
                continue;
            }
            self.place_cursor(true);
            self.on(ON_OBJECT_ENTER, "", calc)?;
            return Ok(true);
        }
        Ok(left)
    }

    /// A click on the layout background: the field is left, then
    /// OnRecordCommit (an open record only) and the commit. `false` when a
    /// trigger refused or the commit failed.
    pub fn user_click_outside(&mut self, calc: &mut dyn Calc) -> Result<bool, RecordError> {
        Ok(self.leave_record(calc)? == Some(0))
    }

    /// Goes to record `n` (from 1) of the found set, as the book or the
    /// record menu does.
    pub fn user_go_to_record(
        &mut self,
        n: usize,
        calc: &mut dyn Calc,
    ) -> Result<bool, RecordError> {
        if n == 0 || n > self.window().found.records.len() {
            return Ok(false);
        }
        Ok(self.move_to_record(n - 1, calc)? == Some(0))
    }

    /// *Rétablir l'enregistrement* ([`Runtime::revert_with_triggers`]).
    pub fn user_revert_record(&mut self, calc: &mut dyn Calc) -> Result<u16, RecordError> {
        self.revert_with_triggers(calc)
    }

    /// Changes layout ([`Runtime::switch_layout`]): `None` when a trigger
    /// refused, else the error.
    pub fn user_go_to_layout(
        &mut self,
        id: u32,
        calc: &mut dyn Calc,
    ) -> Result<Option<u16>, RecordError> {
        self.switch_layout(id, calc)
    }

    /// Find mode (one empty request): OnModeExit, OnModeEnter. `false`
    /// when refused; nothing happens in find mode.
    pub fn user_enter_find_mode(&mut self, calc: &mut dyn Calc) -> Result<bool, RecordError> {
        if self.window().find.is_some() {
            return Ok(true);
        }
        if !self.mode_exit(calc)? {
            return Ok(false);
        }
        self.front().find = Some(vec![Request::default()]);
        self.mode_enter(calc)?;
        Ok(true)
    }

    /// Browse mode without a find: OnModeExit, OnModeEnter,
    /// OnRecordLoad. `false` when refused; nothing happens in browse
    /// mode. Also for an *Enter Browse Mode* step run by [`Calc::step`].
    pub fn enter_browse_mode(&mut self, calc: &mut dyn Calc) -> Result<bool, RecordError> {
        if self.window_mode() == 0 {
            return Ok(true);
        }
        if !self.mode_exit(calc)? {
            return Ok(false);
        }
        self.front().find = None;
        self.mode_enter(calc)?;
        Ok(true)
    }

    /// Leaving layout mode for browse mode: OnModeEnter, OnRecordLoad
    /// (layout mode itself is not modelled).
    pub fn user_leave_layout_mode(&mut self, calc: &mut dyn Calc) -> Result<(), RecordError> {
        self.on(ON_MODE_ENTER, "", calc)?;
        self.on(ON_RECORD_LOAD, "", calc)?;
        Ok(())
    }

    /// The user resizes the front window: OnLayoutSizeChange on every
    /// change (its result is ignored, 🔸).
    pub fn user_resize(
        &mut self,
        width: i32,
        height: i32,
        calc: &mut dyn Calc,
    ) -> Result<(), RecordError> {
        let w = self.front();
        if (w.width, w.height) == (width, height) {
            return Ok(());
        }
        (w.width, w.height) = (width, height);
        self.on(ON_LAYOUT_SIZE_CHANGE, "", calc)?;
        Ok(())
    }
}
