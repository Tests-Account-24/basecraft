//! BaseCraft desktop application (egui).
//!
//! Browse, Find and Layout modes over a `.fmp12` file: layouts drawn at
//! their real coordinates, editable fields, new/delete record, find
//! requests, sort, and layout editing (`design.rs`). Scripts run
//! interactively (custom dialogs and pauses wait for the user), script
//! triggers fire on layout, record, mode and field events, and the Script
//! Workspace (`workspace.rs`) edits scripts. File › Save writes records,
//! layouts and scripts back to the `.fmp12`.

// No console window beside the released app; its messages go to `crash.log`
// ([`log_failure`]).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, Vec2};
#[cfg(test)]
use engine::Order;
use engine::{Database, SortedBy};
use fmp12::layouts::Layout;
use fmstore::copies::CopyKind;
use fmstore::runtime::navsteps;
#[cfg(not(target_arch = "wasm32"))]
use fmstore::session::{content_mark, same_file, write_atomic};

mod accessibility;
mod addons_remove;
#[cfg(test)]
mod addons_tests;
mod addons_ui;
#[cfg(test)]
mod app13_tests;
mod app15;
mod browse;
mod chart;
mod chrome;
mod clip_fields;
mod clip_names;
mod container;
mod containers_ui;
mod controls;
#[cfg(test)]
mod coverage_tests;
mod custom_functions;
mod custom_menus_ui;
mod ddr;
mod debugger;
mod design;
#[cfg(test)]
mod design_kittests;
mod display;
mod editing;
#[cfg(test)]
mod entry_tests;
#[cfg(test)]
mod external_tests;
mod external_ui;
mod fmclip;
mod fonts;
mod fr_names;
#[cfg(test)]
mod hostile_tests;
mod i18n;
#[cfg(test)]
mod journey2_tests;
#[cfg(test)]
mod journey3_tests;
#[cfg(test)]
mod journey_tests;
#[cfg(test)]
mod large_tests;
#[cfg(test)]
mod last_found_tests;
mod launch;
#[cfg(test)]
mod lay02_tests;
#[cfg(test)]
mod lay12_tests;
mod layout_setup;
mod layout_toolbar;
mod leaving;
mod lines;
#[cfg(test)]
mod lines_tests;
mod look;
#[cfg(test)]
mod m4_tests;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod mac;
mod manage_db;
mod manage_layouts;
mod manage_themes;
mod memo;
#[cfg(test)]
mod menu_tests;
mod menus;
mod modify_table;
mod objects;
#[cfg(test)]
mod perf_tests;
mod phone;
#[cfg(not(target_arch = "wasm32"))]
mod place;
mod prefs;
mod preview;
#[cfg(test)]
mod record_engine_tests;
mod records;
#[cfg(not(target_arch = "wasm32"))]
mod recover_ui;
mod remote_ui;
mod script_ui;
mod security_ui;
#[cfg(test)]
mod shell_tests;
#[cfg(test)]
mod sort_tests;
mod sources_ui;
mod spelling_ui;
mod svg;
mod textstyle;
mod toolbar;
#[cfg(test)]
mod trigger_tests;
mod triggers;
#[cfg(test)]
mod u01_tests;
#[cfg(test)]
mod ui_tests;
mod value_lists_ui;
mod views;
#[cfg(test)]
mod visual_tests;
mod webview;
mod windows;
mod workspace;
mod wpf;
mod xml_ui;
use fmp12::triggers::event;
use i18n::tr;
use look::Look;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Browse,
    Find,
    Layout,
    Preview,
}

struct Doc {
    /// File name shown in the title bar.
    name: String,
    db: Database,
    /// Layouts that have a table occurrence (folders excluded).
    layouts: Vec<Layout>,
    /// The file as last opened or saved; saving rebuilds from it.
    file: fmp12::File,
    /// Where the file came from (desktop only).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    path: Option<std::path::PathBuf>,
    /// Script triggers of layouts, objects and the file.
    triggers: fmp12::triggers::Triggers,
    /// What drawing keeps until the data changes ([`Doc::related`]…).
    related_cache: memo::Memo,
    /// File › Print Setup…: the paper and orientation (PRN-01 v1.9 §2.8).
    /// The file's own ([`fmstore::file_options::read_page_setup`]), set
    /// with [`App::set_page_setup`].
    page_setup: print::PageSetup,
}

/// A script run waiting for the user (custom dialog or pause).
struct Active {
    run: script::Run,
    wait: script::Suspend,
    /// Text typed in the dialog's input fields.
    inputs: Vec<String>,
    /// The dialog of a Replace Field Contents step.
    replace: Option<records::ReplaceContents>,
    /// When a timed pause started (seconds, `egui` input time).
    since: f64,
    /// The "pre" trigger whose event waits for the script's result.
    pre: Option<triggers::Fired>,
    /// The dialog was drawn once.
    opened: bool,
    /// The triggers already in the queue when it began to wait: they run
    /// after its end, those of what the user does meanwhile at once.
    queued: usize,
}

/// A paused run put aside while another one runs in its pause.
struct HeldRun {
    act: Active,
    /// It goes on once that one has ended (else it is paused again).
    go_on: bool,
    /// Its error capture and user abort, and what started it: a run has
    /// its own.
    capture: bool,
    user_abort: bool,
    trigger: script::TriggerInfo,
}

use script::View;

/// A table occurrence, the key of a window's found sets: each occurrence
/// has its own (FileMaker 26), with its current record and its sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Occ(u32);

/// A find request as the app keeps it: criteria by field, omit.
type FindRequest = (BTreeMap<u32, String>, bool);

/// A file picked asynchronously (browser), waiting to be opened.
type Incoming = Rc<RefCell<Option<(String, Vec<u8>)>>>;

/// The formats values are typed and shown in: an open file's own (LOC-01
/// §2.2), its *Use System Formats* state and the system's formats, which
/// may be guessed from the file ([`calc::functions::follow_file_locale`]).
/// The program has those of the file being drawn.
#[derive(Clone, Copy)]
struct Formats(bool, calc::Locale);

impl Formats {
    fn now() -> Self {
        Formats(
            calc::functions::use_system_formats().0,
            calc::functions::system_locale(),
        )
    }

    fn set(self) {
        calc::functions::set_use_system_formats(self.0);
        calc::functions::set_system_locale(self.1);
    }
}

#[derive(Default)]
struct App {
    /// Of a file in [`App::others`], while another one is drawn.
    formats: Option<Formats>,
    /// The open file's number in `Get ( CacheFileName )` (CAL-31 v1.2):
    /// taken when it opened, kept by its windows.
    cache_number: u32,
    /// Tools › Data Viewer: open flag, watched expressions, new expression.
    data_viewer: bool,
    watches: Vec<String>,
    watch_input: String,
    /// The watches' values, and what they were read on
    /// ([`App::watch_values`]).
    watched: Option<(u64, Vec<String>)>,
    incoming: Incoming,
    view: View,
    doc: Option<Doc>,
    error: Option<String>,
    layout: usize,
    /// Found set per table occurrence (record indexes), and the current
    /// position.
    found: BTreeMap<Occ, Vec<usize>>,
    current: BTreeMap<Occ, usize>,
    sorted: BTreeMap<Occ, bool>,
    mode: Option<Mode>,
    /// Find request being edited: field id → criterion.
    request: BTreeMap<u32, String>,
    /// Whether the request being edited omits records.
    omit: bool,
    /// Find mode was entered or a record made: the first field drawn (0)
    /// or this field object takes the insertion point.
    find_focus: Option<u64>,
    /// All find requests (the one being edited is copied in on change).
    requests: Vec<(BTreeMap<u32, String>, bool)>,
    /// Index of the request being edited.
    req: usize,
    /// APP-13 §2.3: the request being edited as it was when it became the
    /// current request (Revert Request), with its index.
    req_was: Option<(usize, FindRequest)>,
    /// Changes not written to disk yet (see [`App::flush`]).
    dirty: bool,
    /// `dirty` as it was before the layout being drawn, where it then means
    /// typing in a field; `None` between frames.
    dirty_before: Option<bool>,
    /// File › Close of a file that cannot be written with changes: the
    /// "save changes?" question is showing.
    ask_close: bool,
    /// The question was asked while the app was quitting.
    quit_after: bool,
    /// Writing to the file's own path failed (read-only): Save asks for
    /// a path, Close asks before dropping changes.
    write_failed: bool,
    /// A commit whose write failed for a cause that may pass (a file locked
    /// by a backup, a full disk): the data then, and when. Tried again at
    /// the next commit ([`App::flush`]).
    write_missed: Option<(u64, std::time::Duration)>,
    /// The file on disk while it is written to (STO-05).
    #[cfg(not(target_arch = "wasm32"))]
    disk: OnDisk,
    /// Record modified since its last commit (table, record index).
    editing: Option<(u32, usize)>,
    /// Record made by New Record and not committed yet: its first commit
    /// leaves Get ( RecordModificationCount ) at 0.
    created: Option<(u32, usize)>,
    /// Validation failure waiting for the user: message and whether it may be overridden.
    alert: Option<(String, bool)>,
    /// The action an alert holds back, and what is open in the background
    /// windows (`leaving.rs`).
    leaving: leaving::State,
    /// Script engine of the open file (keeps `$$globals` between runs).
    engine: Option<script::Engine>,
    /// Button action clicked this frame, run after drawing.
    pending_step: Option<fmp12::scripts::Step>,
    /// Script chosen in the Scripts menu, run after drawing.
    pending_script: Option<u32>,
    /// Messages for the user (title, message).
    messages: Vec<(String, String)>,
    /// Script run suspended on a dialog or a pause.
    active: Option<Active>,
    /// LAY-02 v1.14 §2.5: paused runs set aside while a button's script
    /// runs, and whether each goes on (`true`) or stays paused when it
    /// ends; the last is the most recent.
    held: Vec<HeldRun>,
    /// Scripts started by triggers, run one after the other: (script,
    /// parameter calculation).
    trigger_queue: VecDeque<(u32, Option<triggers::Param>, triggers::Fired)>,
    /// Field object events of this frame (object id, trigger event).
    obj_events: Vec<(u64, u16)>,
    /// Script Workspace window.
    workspace: workspace::Workspace,
    /// Sort last applied to each found set, read through
    /// [`App::current_sort`] (sub-summaries, exports).
    last_sort: BTreeMap<Occ, Vec<SortedBy>>,
    /// The user's last sort of each occurrence: the Sort dialog opens on it.
    kept_sorts: BTreeMap<Occ, browse::Kept>,
    /// Occurrences whose sorted found set had a sort key changed since
    /// ([`script::Window::sort_stale`]).
    stale_sorts: BTreeSet<Occ>,
    /// Preview mode: current page and page count.
    page: usize,
    pages: usize,
    /// Front panel chosen by the user, per tab control or slide control id.
    tabs: BTreeMap<u64, u64>,
    /// Popovers, web viewers and the tab order in Browse mode (`objects.rs`).
    objs: objects::State,
    /// Layout mode state (the layout being edited).
    designer: Option<design::Designer>,
    /// Records menu, Find/Replace, import and export dialogs (`records.rs`).
    m8: records::Dialogs,
    /// Sort, Go to Record, Saved Finds, Revert dialogs (`browse.rs`).
    m5: browse::Dialogs,
    /// Script steps done by the app (`script_ui.rs`).
    steps_ui: script_ui::State,
    /// Tools › Script Debugger (`debugger.rs`).
    debugger: debugger::Debugger,
    /// The window as scripts last left it: name, zoom, toolbar…
    win: script::Window,
    /// Login dialog and File › Manage › Security (`security_ui.rs`).
    security: security_ui::State,
    /// File › Open Remote… and the hosted file's session (`remote_ui.rs`).
    remote: remote_ui::State,
    /// The other files whose tables this one shows (`external_ui.rs`).
    external: external_ui::State,
    /// Background windows of this file (`windows.rs`).
    wins: windows::State,
    /// Other files open at once, each in its own OS window.
    others: Vec<App>,
    /// Status toolbar, Quick Find, find operators (`toolbar.rs`).
    bar: toolbar::State,
    /// Dialogs opened from the menu bar (`menus.rs`).
    menu_state: menus::State,
    /// APP-15: ruler, About box, colour, mail and report dialogs.
    app15: app15::State,
    /// Edit › Spelling, File Options (`spelling_ui.rs`).
    spell: spelling_ui::State,
    /// File › Manage › Database… (`manage_db.rs`).
    manage_db: Option<Box<manage_db::Dialog>>,
    /// APP-05 §2.6: the tab Manage Database was left on (OK or Annuler).
    manage_db_tab: Option<manage_db::Tab>,
    /// File › Manage › Containers… (`containers_ui.rs`).
    containers: Option<containers_ui::Dialog>,
    /// Folders outside the file's own to ask about (`containers_ui.rs`).
    container_ask: Option<Vec<std::path::PathBuf>>,
    /// File › Manage › Themes… (`manage_themes.rs`).
    manage_themes: Option<manage_themes::Dialog>,
    /// Tools › Add-ons… (`addons_ui.rs`).
    addons: addons_ui::State,
    /// Undo/Redo of field edits, auto-complete (`editing.rs`).
    edits: editing::State,
    /// Table view columns, widths, totals (`views.rs`).
    views: views::State,
    /// Layout Setup's default view, per window and layout (`layout_setup.rs`).
    layout_views: layout_setup::Views,
    /// Edit › Preferences… being edited (`prefs.rs`).
    prefs: Option<prefs::Prefs>,
    /// Launch Center (`launch.rs`).
    launch: launch::State,
    /// The window as last drawn: content size, screen, modifier keys
    /// (`Get ( WindowContentWidth )`, `Get ( ScreenWidth )`…).
    seen: script::HostInfo,
    /// CAL-34: the field the user is in ([`app_focus`]), read each frame.
    focus_seen: Option<(fmp12::scripts::FieldRef, String, (usize, usize))>,
    /// Content size of each window last frame (OnLayoutSizeChange).
    sizes: BTreeMap<String, egui::Vec2>,
    /// File › Recover… (`recover_ui.rs`).
    #[cfg(not(target_arch = "wasm32"))]
    recovery: recover_ui::State,
    /// Phone mode (`phone.rs`): narrow or touch-first web page.
    phone: bool,
    /// View › Fit Width: the zoom follows the screen width (phone mode).
    fit_width: bool,
}

/// Who makes a change through `fmstore` (`FC01`, `FC02`): the user name
/// of the preferences (else the system's) and the account.
pub(crate) fn author_names(d: &Doc) -> (String, String) {
    let user = Some(prefs::get().user)
        .filter(|u| !u.trim().is_empty())
        .or_else(|| std::env::var("USERNAME").ok())
        .or_else(|| std::env::var("USER").ok())
        .unwrap_or_default();
    let account = d.db.session().map_or("Admin", |s| s.account_name());
    (user, account.to_string())
}

/// The bytes File › Save writes for `d`: records, globals and containers
/// (`Database::save`), then layouts, then the scripts when given.
pub(crate) fn saved_bytes(
    d: &Doc,
    scripts: Option<&[fmp12::scripts::Script]>,
) -> Result<Vec<u8>, fmp12::Error> {
    let b = d.db.save(&d.file)?;
    // Button icons added in Layout mode go to the icon library first.
    let b = fmp12::save::save_layouts_with_icons(
        &fmp12::File::from_bytes(b)?,
        &d.db.layouts,
        &d.db.pictures,
    )?;
    // Graphics' pictures.
    let b = fmp12::containers::save_layout_pictures(
        &fmp12::File::from_bytes(b)?,
        &d.file,
        &d.db.pictures,
    )?;
    // Layout Setup › Printing (LAY-11 §2.4.1).
    let b = layout_setup::write_print_setups(b, &d.file, d);
    match scripts {
        Some(list) => fmp12::scripts_save::save_scripts(&fmp12::File::from_bytes(b)?, list),
        None => Ok(b),
    }
}

/// The open file as FileMaker writes it (STO-05, `fmstore::session`): a
/// session opened at the first write to the file's own path; each write
/// puts only the pages that changed, in place, each with a new stamp,
/// after the header flag went to `00`; closing the window closes the
/// session (counter, flag `AC`, page 0 last). A crash in between leaves
/// flag `00`: the next opening checks the file ([`unclean_check`]).
/// The default ([`prefs::in_place_saves`]); with it off, the file is
/// replaced whole ([`fmstore::session::write_atomic`]).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct OnDisk {
    held: Option<(
        std::path::PathBuf,
        fmstore::session::Session<fmstore::session::FileIo>,
    )>,
    seen: Option<Seen>,
}

/// The open file as last read or written here.
#[cfg(not(target_arch = "wasm32"))]
struct Seen {
    /// The name it was opened under: it keeps it here until it is closed.
    name: std::path::PathBuf,
    /// Where it is now: there, or renamed since ([`OnDisk::place`]).
    path: std::path::PathBuf,
    /// Its content ([`content_mark`]): a write is refused when another
    /// program changed it since.
    mark: u64,
    /// The file itself, to lock it ([`OnDisk::lock`]) and to find it under a
    /// new name ([`path_now`]; Unix).
    file: Option<std::fs::File>,
}

/// What FileMaker says of a file that is open elsewhere.
#[cfg(not(target_arch = "wasm32"))]
fn in_use_message(p: &std::path::Path) -> (String, String) {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let msg = tr("“{name}” is currently in use and could not be opened.");
    (String::new(), msg.replace("{name}", &name))
}

/// Where the open file `f` is now, renamed or moved. `None` when it is gone,
/// or in the trash, which would take what is written next with it.
#[cfg(not(target_arch = "wasm32"))]
fn path_now(f: &std::fs::File) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    let path = {
        use std::os::unix::ffi::OsStringExt;
        let path = rustix::fs::getpath(f).ok()?.into_bytes();
        std::path::PathBuf::from(std::ffi::OsString::from_vec(path))
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let path = {
        let n = std::os::fd::AsRawFd::as_raw_fd(f);
        std::fs::read_link(format!("/proc/self/fd/{n}")).ok()?
    };
    #[cfg(not(unix))]
    let path = std::path::PathBuf::new();
    let trash = |d: &str| d == "Trash" || d.starts_with(".Trash");
    let trashed = path.iter().any(|d| trash(&d.to_string_lossy()));
    (!trashed && fmstore::session::is_at(f, &path)).then_some(path)
}

/// 🔸 Our wording: the specs do not give FileMaker's.
#[cfg(not(target_arch = "wasm32"))]
fn changed_elsewhere() -> std::io::Error {
    std::io::Error::other(if i18n::french() {
        "Un autre programme a modifié ce fichier depuis son ouverture. Enregistrez-le sous un autre nom pour garder les deux versions."
    } else {
        "Another program changed this file since it was opened. Save it under another name to keep both versions."
    })
}

/// 🔸 Our wording, as above.
#[cfg(not(target_arch = "wasm32"))]
fn not_there() -> std::io::Error {
    std::io::Error::other(if i18n::french() {
        "BaseCraft ne trouve plus ce fichier là où il a été ouvert. Il a peut-être été renommé, déplacé ou supprimé. Enregistrez-le sous un autre nom pour garder vos dernières modifications."
    } else {
        "BaseCraft can't find this file where it was opened. It may have been renamed, moved or deleted. Save it under another name to keep your latest changes."
    })
}

#[cfg(not(target_arch = "wasm32"))]
impl OnDisk {
    /// Writes `bytes` (a plain image) as the file at `path`. `Ok(false)`
    /// when no session opens on it (no file there yet, or one damaged or not ours):
    /// the caller replaces it whole. A write that fails leaves the file as
    /// it was (`fmstore::session`).
    fn commit(&mut self, path: &std::path::Path, bytes: &[u8]) -> std::io::Result<bool> {
        use fmstore::session::{Session, SessionError};
        // A file replaced since: its session is left.
        if self
            .held
            .as_ref()
            .is_none_or(|(p, s)| p != path || !s.io().is_at(path))
        {
            self.close();
            external_ui::let_go(path);
            // No file there yet (a new path): written whole.
            match std::fs::metadata(path) {
                Ok(m) if m.permissions().readonly() => {
                    return Err(std::io::ErrorKind::PermissionDenied.into());
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                Err(e) => return Err(e),
            }
            self.unlock();
            match Session::open_path(path) {
                Ok(s) => {
                    self.check(path, s.image())?;
                    self.held = Some((path.to_path_buf(), s));
                }
                Err(SessionError::Io(e)) => return Err(e),
                Err(_) => return Ok(false),
            }
        }
        let Some((_, s)) = self.held.as_mut() else {
            return Ok(false);
        };
        let r = s.commit(|img| {
            img.clear();
            img.extend_from_slice(bytes);
            Ok::<_, std::convert::Infallible>(())
        });
        match r {
            Ok(()) => Ok(true),
            Err(e) => {
                self.close();
                Err(std::io::Error::other(e.to_string()))
            }
        }
    }

    /// Writes `bytes`, as they go to the disk, as the file at `path`: its
    /// own pages in place (STO-05, the default), or `whole`, a new file
    /// swapped in, as with in-place saves off.
    fn write(&mut self, path: &std::path::Path, bytes: &[u8], whole: bool) -> std::io::Result<()> {
        let path = &self.place(path)?;
        let mut done = Ok(false);
        if prefs::in_place_saves() && !whole {
            done = self.commit(path, bytes);
        }
        if let Ok(false) = done {
            done = self.replace(path, bytes).map(|()| true);
        }
        self.lock();
        done.map(drop)
    }

    /// Where to write the file called `path`: FileMaker goes on writing into
    /// a file renamed or moved while it is open, and calls it by its old
    /// name until it is closed. Not when something else has that name since.
    fn place(&mut self, path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
        let at = match &self.seen {
            Some(s) if s.name == path => s.path.clone(),
            _ => path.to_path_buf(),
        };
        if !self.gone(&at) {
            return Ok(at);
        }
        self.close();
        let seen = self.seen.as_ref().filter(|_| !at.exists());
        let new = seen.and_then(|s| path_now(s.file.as_ref()?));
        let (Some(s), Some(new)) = (&mut self.seen, new) else {
            return Err(not_there());
        };
        external_ui::let_go(path);
        s.path.clone_from(&new);
        Ok(new)
    }

    /// Where the open file is now, when it was renamed or moved since it was
    /// opened.
    fn moved(&self) -> Option<std::path::PathBuf> {
        let seen = self.seen.as_ref()?;
        let now = path_now(seen.file.as_ref()?)?;
        (!same_file(&now, &seen.name)).then_some(now)
    }

    /// Whether the file read or written here at `path` is no longer there:
    /// renamed, moved or deleted while open. A new one in its place would
    /// leave two versions without a word. A file held here that was renamed
    /// or moved is gone whatever took its place.
    fn gone(&self, path: &std::path::Path) -> bool {
        let held = self.held.as_ref().filter(|(p, _)| p == path);
        let ours = held.is_some() || self.seen.as_ref().is_some_and(|s| s.path == path);
        let none =
            || std::fs::metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        held.is_some_and(|(_, s)| s.io().has_left(path)) || ours && none()
    }

    /// Writes `bytes`, as they go to the disk, over the whole file at
    /// `path`; it is refused when it changed since [`Self::seen`].
    fn replace(&mut self, path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
        self.close();
        external_ui::let_go(path);
        if self.seen.as_ref().is_some_and(|s| s.path == path) {
            match std::fs::read(path) {
                Ok(now) => self.check(path, &now)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        // A program that has it open would go on writing into the old file,
        // which is gone then.
        self.unlock();
        if external_ui::in_use(path) {
            return Err(std::io::ErrorKind::ResourceBusy.into());
        }
        write_atomic(path, bytes)?;
        // Another file is there now.
        if let Some(s) = &mut self.seen {
            s.file = None;
        }
        self.saw(path, bytes);
        Ok(())
    }

    /// The file at `path` holds `bytes`, as read or written here.
    fn saw(&mut self, path: &std::path::Path, bytes: &[u8]) {
        let before = self.seen.take().filter(|s| s.path == path);
        let (name, file) = before.map_or((path.to_path_buf(), None), |s| (s.name, s.file));
        let open = || std::fs::File::open(path).ok().filter(|_| cfg!(unix));
        self.seen = Some(Seen {
            name,
            path: path.to_path_buf(),
            mark: content_mark(bytes),
            file: file.or_else(open),
        });
    }

    /// Refuses `now`, the content of `path`, when it is not what
    /// [`Self::saw`] was told.
    fn check(&self, path: &std::path::Path, now: &[u8]) -> std::io::Result<()> {
        match &self.seen {
            Some(s) if s.path == path && s.mark != content_mark(now) => Err(changed_elsewhere()),
            _ => Ok(()),
        }
    }

    /// Closes the session, if any: the file is consistent on disk again.
    fn close(&mut self) {
        if let Some((p, s)) = self.held.take() {
            self.saw(&p, s.image());
            let _ = s.close();
            self.lock();
        }
    }

    /// Locks the open file, unless a session does it: no other program opens
    /// it then. (Not on Windows, where no handle is kept.)
    fn lock(&self) {
        let seen = self.seen.as_ref().filter(|_| self.held.is_none());
        if let Some(f) = seen.and_then(|s| s.file.as_ref()) {
            let _ = external_ui::lock(f);
        }
    }

    /// Lets go of that lock, for a session or another handle to take it.
    fn unlock(&self) {
        if let Some(f) = self.seen.as_ref().and_then(|s| s.file.as_ref()) {
            let _ = f.unlock();
        }
    }

    /// Opens a session on `path` now, before any write (a file opened
    /// after a crash: closing the window then closes it cleanly, §2.4).
    fn hold(&mut self, path: &std::path::Path) {
        self.close();
        external_ui::let_go(path);
        self.unlock();
        if let Ok(s) = fmstore::session::Session::open_path(path)
            && self.check(path, s.image()).is_ok()
        {
            self.held = Some((path.to_path_buf(), s));
        }
        self.lock();
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for OnDisk {
    fn drop(&mut self) {
        self.close();
    }
}

/// The alert for `file`, a user's file named `file_name`, of a format that
/// is not opened (STO-D3 R2: older, later, or no format number, which
/// FileMaker calls damaged); `None` for the others, an encrypted file and
/// one refused for something else included.
fn format_alert(file_name: &str, file: &[u8]) -> Option<String> {
    use fmstore::header::{Header, check_format, format_number};
    if fmp12::ear::is_encrypted(file) || Header::open(file).is_err() {
        return None;
    }
    let alert = match check_format(file) {
        Err(e) => e.alert(file_name),
        Ok(()) if format_number(file).is_none() => fmstore::session::damaged_alert(file_name),
        Ok(()) => return None,
    };
    Some(fmstore::english::shown(&alert))
}

/// STO-05 v1.1 §2.4.2: a file left open (flag `00`, a crash) is checked
/// when it is opened again (`fmstore::session::recover_at_open`): every
/// page but page 0, nothing written to the file, the lines appended to
/// `Recuperer.log` next to it (also for a read-only file; none when the
/// folder takes no new file). Returns whether it was unclean, and the
/// alert when the check finds damage: the file is then not opened (else
/// nothing: FileMaker opens it without a message).
#[cfg(not(target_arch = "wasm32"))]
fn unclean_check(path: &std::path::Path, bytes: &[u8]) -> (bool, Option<String>) {
    let r = fmstore::session::recover_at_open(
        &mut fmstore::runtime::RealFs,
        path,
        bytes,
        recover_ui::now(),
    );
    let name = || {
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    match r {
        Some(r) => (
            true,
            (!r.ok()).then(|| fmstore::session::damaged_alert(&name())),
        ),
        None => (false, None),
    }
}

/// In the browser a file is written only by File › Save (a download):
/// closing or reloading the tab with changes asks the browser's own
/// "leave site?" question.
#[cfg(target_arch = "wasm32")]
fn web_unsaved_warning(dirty: bool) {
    use std::cell::Cell;
    use wasm_bindgen::{JsCast, closure::Closure};
    thread_local! {
        static DIRTY: Cell<bool> = const { Cell::new(false) };
        static INSTALLED: Cell<bool> = const { Cell::new(false) };
    }
    DIRTY.with(|d| d.set(dirty));
    if INSTALLED.with(|i| i.replace(true)) {
        return;
    }
    let Some(w) = web_sys::window() else { return };
    let f = Closure::<dyn FnMut(web_sys::Event)>::new(|e: web_sys::Event| {
        if DIRTY.with(Cell::get) {
            e.prevent_default();
        }
    });
    w.set_onbeforeunload(Some(f.as_ref().unchecked_ref()));
    f.forget();
}

/// The bytes of a Save a Copy as of `d` (`bytes`: the file as saved), and
/// the records it holds when they differ from `d.db`'s. The bytes are
/// `fmstore`'s copy of `kind` (STO-07): a clone has the schema and no
/// records. A copy with or without encryption at rest (the
/// file's encryption, set for the copy) carries the containers kept
/// outside over as FMDeveloperTool does (FORMAT.md §13): new keys, and
/// open storage, its fields included, into secure storage unless Keep
/// Open Storage.
fn copy_bytes(
    d: &Doc,
    bytes: &[u8],
    kind: CopyKind,
    keep_open: bool,
) -> Result<(Vec<u8>, Option<engine::Database>), String> {
    let clone = kind == CopyKind::Clone;
    use fmp12::containers::{Storage, set_field_storage};
    let at_rest = d.file.encryption().is_some();
    let mut db = d.db.clone();
    if clone {
        db.tables.iter_mut().for_each(|t| t.records.clear());
    }
    let rekeyed = db
        .rekey_external_containers(at_rest, keep_open)
        .map_err(|e| format!("{} {e}", security_ui::t("Container file not found:")))?;
    let mut out = bytes.to_vec();
    if rekeyed {
        out = fmp12::File::from_bytes(out)
            .and_then(|f| db.save(&f))
            .map_err(|e| e.to_string())?;
    }
    if at_rest && !keep_open {
        let secure = Storage::Secure {
            fewer_folders: false,
        };
        out = fmp12::File::from_bytes(out)
            .and_then(|f| set_field_storage(&f, Storage::Open, secure))
            .map_err(|e| e.to_string())?;
    }
    let out = fmstore::copies::save_copy(&out, kind).map_err(|e| e.to_string())?;
    Ok((out, (clone || rekeyed).then_some(db)))
}

impl App {
    fn mode(&self) -> Mode {
        self.mode.unwrap_or(Mode::Browse)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_dialog(&mut self, _ctx: &egui::Context) {
        // The tests answer with `value_lists_ui::OPEN_FILE`.
        #[cfg(test)]
        let picked = value_lists_ui::OPEN_FILE.with(|p| p.borrow_mut().take());
        #[cfg(not(test))]
        let picked = rfd::FileDialog::new()
            .add_filter("FileMaker", &["fmp12", "fmpsl"])
            .pick_file();
        if let Some(p) = picked {
            self.open_path(&p);
        }
    }

    /// In the browser the picker is asynchronous: the file lands in
    /// `incoming` and is opened on the next frame.
    #[cfg(target_arch = "wasm32")]
    fn open_dialog(&mut self, ctx: &egui::Context) {
        let slot = self.incoming.clone();
        let ctx = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(h) = rfd::AsyncFileDialog::new()
                .add_filter("FileMaker", &["fmp12"])
                .pick_file()
                .await
            {
                let data = h.read().await;
                *slot.borrow_mut() = Some((h.file_name(), data));
                ctx.request_repaint();
            }
        });
    }

    /// Whether a file is open (or waiting for its login) in this window.
    fn busy(&self) -> bool {
        self.doc.is_some() || self.security.login.is_some() || self.security.ear.is_some()
    }

    /// Files dropped onto a container field in Browse mode go into it
    /// (Insert › Picture / File…'s `insert_file`, the first file only);
    /// the others are returned, to be opened. The window does not know the
    /// pointer while the system drags (it gets no moves): `pointer` may.
    /// Otherwise the drop waits for it, a second at most, then opens.
    fn drop_on_container(
        &mut self,
        ctx: &egui::Context,
        new: Vec<egui::DroppedFileHandle>,
        pointer: impl FnOnce() -> Option<egui::Pos2>,
    ) -> Vec<egui::DroppedFileHandle> {
        type Pending = (Vec<egui::DroppedFileHandle>, f64);
        let id = egui::Id::NULL.with("basecraft-pending-drops");
        let now = ctx.input(|i| i.time);
        let (mut files, since) = ctx
            .data_mut(|d| d.remove_temp::<Pending>(id))
            .unwrap_or((Vec::new(), now));
        files.extend(new);
        if files.is_empty() || self.mode() != Mode::Browse || !prefs::get().drag_drop {
            return files;
        }
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()).or_else(pointer) else {
            if now - since < 1.0 {
                ctx.data_mut(|d| d.insert_temp::<Pending>(id, (files, since)));
                ctx.request_repaint();
                return Vec::new();
            }
            return files;
        };
        let Some((t, rec, field, rep)) = container::at(ctx, pos) else {
            return files;
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let f = &files[0];
            let name = f
                .path()
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned());
            match f.bytes() {
                Ok(data) => {
                    if let Some(d) = self.doc.as_mut() {
                        let target = (t, rec, field, rep);
                        if container::insert(ctx, &mut d.db, target, || Some((name, data))) {
                            typed(ctx, t, &mut self.dirty);
                        }
                    }
                }
                Err(e) => self.error = Some(e),
            }
            Vec::new()
        }
        // ponytail: the browser reads dropped files asynchronously; they
        // are opened as before.
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (t, rec, field, rep);
            files
        }
    }

    /// Opens a file; with a file already open, in a window of its own
    /// (FileMaker keeps several files open).
    fn open_more(&mut self, name: String, bytes: Vec<u8>) {
        if !self.busy() {
            return self.open_any(name, bytes);
        }
        self.open_other(|a| a.open_any(name, bytes));
    }

    /// Opens a file in a window of its own; the formats in use stay this
    /// file's.
    fn open_other(&mut self, open: impl FnOnce(&mut App)) {
        let mine = Formats::now();
        let mut a = App::default();
        open(&mut a);
        a.formats = Some(Formats::now());
        mine.set();
        self.others.push(a);
    }

    /// A `.fmp12` file, or a CSV, tab-separated or Excel file converted
    /// into a new one.
    fn open_any(&mut self, name: String, bytes: Vec<u8>) {
        if launch::convertible(&name) {
            self.convert(name, bytes);
        } else {
            self.open(name, bytes);
        }
    }

    /// File › Open, File › Open Recent, the command line, dropped files and
    /// those the Finder sends.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_path(&mut self, p: &std::path::Path) {
        // APP-15 §2.3.3: a Snapshot Link opens its file.
        if p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("fmpsl"))
        {
            return self.open_snapshot(p);
        }
        // Converted files get no path: saving must not overwrite the source.
        if launch::convertible(&p.to_string_lossy()) {
            match std::fs::read(p) {
                Ok(b) => {
                    let name = p
                        .file_name()
                        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
                    self.open_more(name, b);
                }
                Err(e) => self.error = Some(e.to_string()),
            }
            return;
        }
        if self.busy() {
            let all = || self.others.iter().chain([&*self]);
            if all().any(|a| a.is_file(p)) {
                return;
            }
            // Renamed or moved since a window opened it: FileMaker refuses
            // it, as any file in use.
            if all().any(|a| a.disk.moved().is_some_and(|q| same_file(&q, p))) {
                self.messages.push(in_use_message(p));
                return;
            }
            self.open_other(|a| a.load_path(p));
        } else {
            self.load_path(p);
        }
        prefs::add_recent(p);
    }

    /// Whether this window has the file at `p` open.
    fn is_file(&self, p: &std::path::Path) -> bool {
        self.doc
            .as_ref()
            .and_then(|d| d.path.as_ref())
            .is_some_and(|q| fmstore::session::same_file(q, p))
    }

    /// What a file just opened from its path takes from outside it, at once
    /// or after its login or encryption password.
    pub(crate) fn read_beside(&mut self) {
        // Container files kept in external storage.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(d) = self.doc.as_mut()
            && let Some(path) = d.path.as_deref()
        {
            containers_ui::read_outside(&mut d.db, path);
            let dir = path.parent().unwrap_or(path);
            let ask = d.db.outside_container_folders(dir);
            let ask: Vec<_> = ask.into_iter().take(10).collect();
            self.container_ask = (!ask.is_empty()).then_some(ask);
        }
        self.load_cleared_finds();
        // SCH-06: the lists of other files this file's lists show.
        self.refresh_external_lists();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_path(&mut self, p: &std::path::Path) {
        // Held by this window itself, which may open its file again.
        self.disk.close();
        external_ui::let_go(p);
        self.disk.unlock();
        self.read_in(p);
        self.disk.lock();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_in(&mut self, p: &std::path::Path) {
        if external_ui::in_use(p) {
            self.messages.push(in_use_message(p));
            return;
        }
        // A commit cut by a crash is undone first.
        fmstore::session::repair_path(p);
        match fmstore::session::read_path(p) {
            Ok(b) => {
                let name = p
                    .file_stem()
                    .map_or("BaseCraft".into(), |s| s.to_string_lossy().into_owned());
                // A file of another format is not read, nor held to be
                // written (STO-D3 R2): said by its name, the file open stays.
                let file_name = p.file_name().unwrap_or_default().to_string_lossy();
                if let Some(alert) = format_alert(&file_name, &b) {
                    self.messages.push((String::new(), alert));
                    return;
                }
                let writable = std::fs::metadata(p).is_ok_and(|m| !m.permissions().readonly());
                let (unclean, damaged) = unclean_check(p, &b);
                // §2.4.2: a damaged file is not opened; one OK button.
                if let Some(alert) = damaged {
                    self.messages.push((String::new(), alert));
                    return;
                }
                // In-place saves hold the file from now on, so that the
                // next clean close writes the counter and flag `AC` (§2.4,
                // T09, T13). A read-only file is never written (T12).
                let hold =
                    unclean && writable && prefs::in_place_saves() && !fmp12::ear::is_encrypted(&b);
                self.disk = OnDisk::default();
                self.disk.saw(p, &b);
                self.open(name, b);
                if let Some(d) = self.doc.as_mut() {
                    if hold {
                        self.disk.hold(p);
                    }
                    d.path = Some(p.to_path_buf());
                    // SEC-01 v1.2 L20: account steps give 6.
                    d.db.access.read_only = !writable;
                    self.read_beside();
                }
                if let Some(l) = self.security.login.as_mut() {
                    l.path = Some(p.to_path_buf());
                }
                if let Some(e) = self.security.ear.as_mut() {
                    e.path = Some(p.to_path_buf());
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn open(&mut self, name: String, bytes: Vec<u8>) {
        let name = name.trim_end_matches(".fmp12").to_string();
        if let Some(alert) = format_alert(&format!("{name}.fmp12"), &bytes) {
            self.messages.push((String::new(), alert));
            return;
        }
        // Encryption at rest: the password dialog decrypts it (`security_ui.rs`).
        if fmp12::ear::is_encrypted(&bytes) {
            return self.ask_encryption_password(name, bytes);
        }
        match fmp12::File::from_bytes(bytes) {
            Ok(f) => self.open_file(name, f),
            Err(e) => self.not_opened(&name, &e),
        }
    }

    /// Says why the file `name` (without its extension) is not opened: with
    /// FileMaker's alert when it is damaged (STO-01 §2.3).
    pub(crate) fn not_opened(&mut self, name: &str, e: &fmp12::Error) {
        match e.alert(&format!("{name}.fmp12")) {
            Some(a) => self.messages.push((String::new(), a)),
            None => self.error = Some(e.to_string()),
        }
    }

    /// Opens a parsed file: logs in, or asks for an account.
    fn open_file(&mut self, name: String, file: fmp12::File) {
        match Database::load(&file) {
            Ok(db) => self.opened(name, db, file),
            // A protected file: the login dialog opens it (`security_ui.rs`).
            Err(fmp12::Error::LoginRequired) => self.ask_login(name, file),
            Err(e) => self.not_opened(&name, &e),
        }
    }

    /// Shows a file once it is loaded (and its account logged in).
    fn opened(&mut self, name: String, db: Database, file: fmp12::File) {
        calc::functions::follow_file_locale(db.file_locale());
        // LOC-01 §2.3: the file's Data entry choice sets Use System Formats.
        calc::functions::set_use_system_formats(db.system_formats_on_open());
        {
            {
                // Layouts the account has no access to are not listed.
                let layouts = design::shown_layouts(&db);
                let engine = script::Engine::load(&file).ok();
                let triggers = fmp12::triggers::triggers(&file).unwrap_or_default();
                // APP-02 §2.2: « Masquer toutes les barres d'outils ».
                let hide = fmp12::triggers::file_options(file.bytes())
                    .ok()
                    .flatten()
                    .is_some_and(|o| o.flags.hide_toolbars);
                let of_mac = fmstore::file_options::has_mac_page_setup(file.bytes());
                let page_setup = fmstore::file_options::read_page_setup(file.bytes())
                    .map_or_else(print::PageSetup::usual, |c| {
                        print::PageSetup::stored(&c, of_mac)
                    });
                let win = script::Window {
                    name: name.clone(),
                    ..Default::default()
                };
                *self = App {
                    engine,
                    win: script::Window {
                        toolbar: win.toolbar && !hide,
                        ..win
                    },
                    doc: Some(Doc {
                        name,
                        db,
                        layouts,
                        file,
                        path: None,
                        triggers,
                        related_cache: Default::default(),
                        page_setup,
                    }),
                    incoming: self.incoming.clone(),
                    others: std::mem::take(&mut self.others),
                    wins: windows::State::new(),
                    // Read before a password was asked for.
                    #[cfg(not(target_arch = "wasm32"))]
                    disk: OnDisk {
                        held: None,
                        seen: self.disk.seen.take(),
                    },
                    cache_number: calc::functions::next_cache_number(),
                    ..Default::default()
                };
                calc::functions::set_cache_number(self.cache_number);
                // APP-15 v1.2 §2.6.1: the Browse ruler survives a restart.
                self.app15.ruler = prefs::get().flag(prefs::BROWSE_RULER);
                self.restore_lists();
                // The first window opens on File Options' "Switch to
                // layout" (else the first layout): its layout triggers,
                // then the file's OnFirstWindowOpen.
                if let Some(d) = self.doc.as_ref()
                    && let Some(i) = d
                        .triggers
                        .open_layout
                        .and_then(|id| d.layouts.iter().position(|l| l.id == id))
                {
                    self.layout = i;
                }
                self.fire(event::LAYOUT_ENTER);
                self.fire(event::MODE_ENTER);
                self.fire(event::RECORD_LOAD);
                self.fire_file(event::FIRST_WINDOW_OPEN);
                self.fire_file(event::WINDOW_OPEN);
            }
        }
    }

    /// Saves the records into a new `.fmp12` image.
    fn save(&mut self, ctx: &egui::Context) {
        self.save_to(ctx, false, None, CopyKind::Copy, true);
    }

    /// Save a Copy as with `enc` as the copy's encryption (`None`: plain);
    /// the open file keeps its own. `keep_open`: Keep Open Storage.
    pub(crate) fn save_copy_encrypted(
        &mut self,
        ctx: &egui::Context,
        enc: Option<fmp12::ear::Encryption>,
        keep_open: bool,
        target: Option<std::path::PathBuf>,
    ) {
        // Before the encryption is changed: it is the copy's alone.
        let (c, e, to) = (ctx.clone(), enc.clone(), target.clone());
        let ok = self.commit_record();
        if !self.or_later(ok, move |a| a.save_copy_encrypted(&c, e, keep_open, to)) {
            return;
        }
        let Some(d) = self.doc.as_mut() else { return };
        let own = d.file.encryption().cloned();
        d.file.set_encryption(enc);
        self.save_to(ctx, true, target, CopyKind::Copy, keep_open);
        if let Some(d) = self.doc.as_mut() {
            d.file.set_encryption(own);
        }
    }

    /// [`Self::save`]; a copy goes to `target` when given (Save a Copy as
    /// with a stored path), of `kind` ([`copy_bytes`]), and a copy
    /// with encryption at rest moves open storage into secure storage
    /// unless `keep_open` ([`copy_bytes`]).
    pub(crate) fn save_to(
        &mut self,
        ctx: &egui::Context,
        as_copy: bool,
        target: Option<std::path::PathBuf>,
        kind: CopyKind,
        keep_open: bool,
    ) {
        if self.remote_save() {
            // Nothing is copied from a hosted file.
            self.steps_ui.saved = as_copy.then_some(script::error::UNAVAILABLE);
            return;
        }
        let (c, to) = (ctx.clone(), target.clone());
        let ok = self.commit_record();
        if !self.or_later(ok, move |a| a.save_to(&c, as_copy, to, kind, keep_open)) {
            return;
        }
        // REC-07 §2.2: the block's records are saved by its commit.
        if !as_copy && self.in_transaction() {
            self.error = Some(i18n::transaction_open().into());
            return;
        }
        // REC-07 §2.1 (X14): nor by way of File › Save or a copy.
        if self.workspace.dirty && self.refused_scripts() {
            self.steps_ui.saved = Some(script::files::FILE_WRITE);
            return;
        }
        let Some(d) = self.doc.as_mut() else { return };
        // In Layout mode, saving the file saves the layout first; an open
        // Script Workspace saves its scripts.
        if let Some(ds) = self.designer.as_mut() {
            ds.apply(d);
        }
        if self.workspace.dirty
            && let Some(e) = self.engine.as_mut()
        {
            e.scripts = self.workspace.scripts.clone();
            d.db.set_scripts(&e.scripts);
            self.workspace.saved();
        }
        let _ = ctx;
        self.error = None;
        let done = self.write(as_copy, target, kind, keep_open);
        self.steps_ui.saved = Some(match (done, &self.error) {
            (true, _) => 0,
            (false, None) => script::error::USER_CANCELED,
            (false, Some(_)) => script::files::FILE_WRITE,
        });
        // A saved file is in Recent (a new one was not); not at each flush.
        #[cfg(not(target_arch = "wasm32"))]
        if !as_copy
            && !self.dirty
            && let Some(p) = self.doc.as_ref().and_then(|d| d.path.as_ref())
        {
            prefs::add_recent(p);
        }
    }

    /// Whether changes reach the disk by themselves: a file opened from
    /// (or saved to) a path that could be written, on desktop. A new
    /// file, a read-only one and the browser's need Save; a hosted file
    /// is sent to its host.
    fn writable(&self) -> bool {
        cfg!(not(target_arch = "wasm32"))
            && !self.write_failed
            && !self.hosted()
            && self.doc.as_ref().is_some_and(|d| d.path.is_some())
    }

    /// FileMaker saves as it goes (STO-05 §2.2: a commit is on disk before
    /// the next user action; an open record writes nothing). Called at the
    /// end of each frame, so a burst of commits in one frame (a script
    /// loop, an import) is written once. Layout mode's and the Script
    /// Workspace's unsaved edits stay out: they are written when saved.
    /// ponytail: rewrites the whole file per flush; write only the changed
    /// pages if large files make commits slow.
    fn flush(&mut self) {
        if !self.dirty
            || self.editing.is_some()
            || !self.writable()
            // REC-07 §2.2: nothing of an open transaction is in the file.
            || self.in_transaction()
            || self.designer.as_ref().is_some_and(|ds| ds.changed())
        {
            return;
        }
        let data = |a: &App| {
            let d = a.doc.as_ref();
            d.map_or(0, |d| d.related_cache.fingerprint(&d.db))
        };
        let now = data(self);
        // (std's own clock panics on the web.)
        let clock = calc::functions::unix_now();
        let soon = |(was, at)| was == now && clock.abs_diff(at) < WRITE_AGAIN;
        if self.write_missed.is_some_and(soon) {
            return;
        }
        let missed = self.write_missed.take().is_some();
        let error = self.error.take().filter(|_| !missed);
        self.write(false, None, CopyKind::Copy, true);
        if self.dirty {
            // Not written: Close will ask.
            self.write_missed = Some((now, clock));
        } else {
            self.error = error;
        }
    }

    /// A script's transaction is open: the script waits (a pause, a
    /// dialog, the debugger) between its steps.
    pub(crate) fn in_transaction(&self) -> bool {
        self.engine.as_ref().is_some_and(|e| e.in_transaction())
    }

    /// The file closes: the scripts that wait end, and their open
    /// transaction is reverted. What was committed before it can be saved.
    pub(crate) fn end_transaction(&mut self) {
        if !self.in_transaction() {
            return;
        }
        let held = std::mem::take(&mut self.held);
        let runs = held.into_iter().map(|x| x.act).chain(self.active.take());
        for mut act in runs.collect::<Vec<_>>().into_iter().rev() {
            self.with_host(|e, h| act.run.stop(e, h));
        }
    }

    /// REC-07 §2.1 (X14), SCR-10 §2.4: a script with unbalanced blocks, or a
    /// data file step without its options ([`workspace::Workspace::incomplete_step`]),
    /// is not saved: the alert, and the workspace stays open on the step.
    fn refused_scripts(&mut self) -> bool {
        let refused = self
            .workspace
            .scripts
            .iter()
            .filter_map(|s| Some((s, script::invalid_step(&s.steps)?)))
            // One the file already has so does not stop the others.
            .find(|(s, _)| self.engine.as_ref().is_none_or(|e| !e.scripts.contains(s)))
            .map(|(s, i)| (s.id, i, fmstore::transactions::INVALID_STEP.to_string()));
        let saved = self.engine.as_ref().map_or(&[][..], |e| &e.scripts);
        let refused = refused.or_else(|| self.workspace.incomplete_step(saved));
        let Some((id, step, msg)) = refused else {
            return false;
        };
        self.workspace.show_step(id, step);
        self.workspace.save = false;
        self.workspace.open = true;
        (self.workspace.run, self.workspace.debug) = (None, false);
        self.messages.push((String::new(), msg));
        true
    }

    /// Writes the file as it is (or a copy), atomically: a temporary file
    /// next to the target, then renamed over it. False: not written, `error`
    /// says why (`None`: the dialog was cancelled).
    fn write(
        &mut self,
        as_copy: bool,
        target: Option<std::path::PathBuf>,
        kind: CopyKind,
        keep_open: bool,
    ) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let (open, now) = (self.open_paths(), self.disk.moved());
        #[cfg(not(target_arch = "wasm32"))]
        let edits = self.any_open()
            || self.any_parked()
            || (self.engine.as_ref()).is_some_and(|e| e.in_transaction() || e.holds_open());
        let Some(d) = self.doc.as_mut() else {
            return false;
        };
        let scripts = self.engine.as_ref().map(|e| e.scripts.clone());
        let bytes = match saved_bytes(d, scripts.as_deref()) {
            Ok(b) => b,
            Err(e) => {
                self.error = Some(e.to_string());
                return false;
            }
        };
        // A clone (Save a Copy as) has the schema and no records. A copy
        // with or without encryption at rest carries the containers kept
        // outside over as FMDeveloperTool does (new keys, open storage
        // into secure storage unless Keep Open Storage).
        let (copy, copy_db) = if as_copy {
            match copy_bytes(d, &bytes, kind, keep_open) {
                Ok(c) => c,
                Err(e) => {
                    self.error = Some(e);
                    return false;
                }
            }
        } else {
            (bytes.clone(), None)
        };
        // An encrypted file is written encrypted again (FORMAT.md §17).
        let disk = d.file.to_disk(copy);
        match d.file.replaced(bytes) {
            Ok(f) => {
                // Scripts as written (steps get their parameter nodes).
                if let (Some(e), Ok(list)) = (self.engine.as_mut(), fmp12::scripts::scripts(&f)) {
                    e.scripts = list;
                    d.db.set_scripts(&e.scripts);
                    if !self.workspace.dirty {
                        self.workspace.scripts = e.scripts.clone();
                    }
                }
                d.file = f;
                d.db.accounts_saved();
                // Layouts as written (new parts get their node keys).
                if let Ok(ls) = fmp12::layouts::layouts(&d.file) {
                    d.db.layouts = ls;
                    design::reload_layouts(d);
                    // Unsaved Layout mode edits (a flush) stay.
                    if let Some(ds) = self.designer.as_mut() {
                        ds.note_file_ids(d);
                        if !ds.changed() {
                            ds.reloaded(d);
                        }
                    }
                }
            }
            Err(e) => {
                self.error = Some(e.to_string());
                return false;
            }
        }

        let bytes = match disk {
            Ok(b) => b,
            Err(e) => {
                self.error = Some(e.to_string());
                return false;
            }
        };
        let file_name = format!("{}.fmp12", d.name);
        #[cfg(target_arch = "wasm32")]
        let left_behind = None;
        #[cfg(not(target_arch = "wasm32"))]
        let left_behind;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let target = match (&d.path, as_copy, target) {
                (_, true, Some(t)) => Some(t),
                (Some(p), false, _) if !self.write_failed => Some(p.clone()),
                _ => {
                    let t = launch::save_file(
                        rfd::FileDialog::new()
                            .add_filter("FileMaker", &["fmp12"])
                            .set_file_name(&file_name),
                    );
                    // The dialog asked before replacing what is there.
                    if t.is_some() && !as_copy {
                        self.disk.close();
                        self.disk.seen = None;
                    }
                    t
                }
            };
            let Some(t) = target else { return false };
            // A copy over an open file (this one, another window's or another
            // program's), or this file over another open one, would lose
            // that file.
            let own = || d.path.iter().chain(&now).any(|p| same_file(p, &t));
            if (as_copy || !own()) && windows::taken(&open, &t) {
                self.error = Some(windows::open_already(&t));
                return false;
            }
            // What it keeps outside goes where it is now.
            let place = match as_copy {
                true => Ok(t.clone()),
                false => self.disk.place(&t),
            };
            let at = place.as_ref().unwrap_or(&t).clone();
            // Nor does another file take the place of a container's.
            let dir = at.parent().unwrap_or(&at);
            let way = copy_db.as_ref().unwrap_or(&d.db).container_in_the_way(dir);
            if !matches!(way, Ok(None)) {
                self.error = Some(match way {
                    Ok(p) => containers_ui::in_the_way(&p.unwrap_or_default()),
                    Err(e) => e.to_string(),
                });
                return false;
            }
            // A clone has no records, so no container to take along.
            let left = match as_copy && kind == CopyKind::Clone {
                true => Vec::new(),
                false => copy_db
                    .as_ref()
                    .unwrap_or(&d.db)
                    .containers_left_behind(dir),
            };
            // Copies, new and encrypted files are always written whole.
            let whole = d.path.as_ref() != Some(&t) || d.file.is_encrypted();
            let r = match as_copy {
                true => write_atomic(&t, &bytes),
                // (A file that is gone is let go of: asked again, a copy in
                // its place would pass for it.)
                false => place.and_then(|_| self.disk.write(&t, &bytes, whole)),
            };
            if let Err(e) = r {
                // These causes last: Save asks for another place. (A file
                // another program holds is refused for a moment only.)
                let locked = || std::fs::metadata(&t).is_ok_and(|m| m.permissions().readonly());
                let lasts = [changed_elsewhere(), not_there()]
                    .iter()
                    .any(|l| l.to_string() == e.to_string());
                let locked = !as_copy && locked();
                self.write_failed |= !as_copy && lasts || locked;
                self.error = Some(match locked {
                    true => tr(editing::FILE_NOT_MODIFIABLE).into(),
                    false if external_ui::held(&e) => external_ui::busy(&d.name).text,
                    false => e.to_string(),
                });
                return false;
            }
            if let Some(dir) = at.parent()
                && let Err(e) = copy_db
                    .as_ref()
                    .unwrap_or(&d.db)
                    .write_external_containers(dir)
            {
                self.error = Some(e.to_string());
                return false;
            }
            if !as_copy {
                d.db.containers_placed();
                // Not while a Revert could bring a container back, nor for a
                // file now saved elsewhere: the one it came from stays.
                if !edits
                    && d.path.as_ref() == Some(&t)
                    && let Some(dir) = at.parent()
                {
                    // (A file it can't read keeps what lies beside it.)
                    let _ = d.db.delete_unused_container_files(&d.file, dir);
                }
                // New files take their names from the folder it is in now.
                d.db.container_dir = at.parent().map(Into::into);
                d.path = Some(t);
                d.db.access.read_only = false;
                self.write_failed = false;
                self.write_missed = None;
            }
            left_behind = (!left.is_empty()).then(|| containers_ui::left_behind(&left));
        }
        // In the browser, saving downloads the file.
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (as_copy, target, copy_db);
            wasm_bindgen_futures::spawn_local(async move {
                if let Some(h) = rfd::AsyncFileDialog::new()
                    .set_file_name(&file_name)
                    .save_file()
                    .await
                {
                    let _ = h.write(&bytes).await;
                }
            });
        }
        // A copy leaves the file's own changes to write.
        self.dirty &= as_copy;
        self.error = left_behind;
        true
    }

    /// Leaves the record being edited: commits it, or with Layout Setup's
    /// "Save record changes automatically" off asks Save / Don't Save /
    /// Cancel first (`browse::save_ui`; false: the action is not done).
    fn commit(&mut self) -> bool {
        // An alert already waits for its answer.
        if self.asking() || !self.leave_field() {
            return false;
        }
        if self.editing.is_some() && !self.auto_save() {
            self.ask_save();
            return false;
        }
        self.commit_record()
    }

    /// Commits the record being edited: runs OnRecordCommit, then field
    /// validation like FileMaker. Returns false when the trigger returns
    /// False or validation fails (with a message).
    fn commit_record(&mut self) -> bool {
        // The script of a trigger on this very edit asks something first.
        if self.pre_asks() || !self.leave_field() {
            return false;
        }
        // A new record left without typing is open too (SCR-14 §2.2).
        self.editing = self.editing.or(self.created);
        if self.editing.is_none() {
            self.m8.drafts.clear();
            return self.commit_foreign();
        }
        // OnRecordCommit runs before the commit, the record still open: a
        // False result keeps it open and uncommitted, as in FileMaker.
        let trig = self.layout_trigger(event::RECORD_COMMIT);
        if !self.run_pre(trig, None, Default::default()) {
            return false;
        }
        self.commit_checked()
    }

    /// [`Self::commit_record`] once OnRecordCommit allowed it.
    fn commit_checked(&mut self) -> bool {
        // The trigger's script may have committed or reverted it.
        let Some((t, r)) = self.editing else {
            return self.commit_foreign();
        };
        let lines = self.open_lines();
        let Some(d) = self.doc.as_mut() else {
            return true;
        };
        let new = self.created == Some((t, r));
        // In the order [`Self::finish_commit`] numbers them; the alert
        // names the layout's record first.
        let all: Vec<_> = lines.into_iter().chain([(t, r, new)]).collect();
        let mut errs = d.db.validate_commits(&all, true);
        errs.sort_by_key(|e| (e.0, e.1) != (t, r));
        errs.extend(d.db.validate_foreign(true));
        if errs.is_empty() {
            return self.finish_commit(t, r);
        }
        self.invalid(&errs);
        false
    }

    /// The commit of records `own` takes the records scripts left open with
    /// them: a later script's Revert Record gives none of them back.
    fn scripts_committed(&mut self, own: &[(u32, usize)]) {
        let me = self.win.id;
        if let (Some(e), Some(d)) = (self.engine.as_mut(), self.doc.as_mut())
            && e.host_committed(&mut d.db, me, own)
            && let Some(&(t, _)) = own.first()
        {
            self.committed(t);
        }
    }

    /// The alert for fields (table, record) that fail validation.
    fn invalid(&mut self, errs: &[(u32, usize, engine::Invalid)]) {
        self.note_faults(errs);
        let msg = self.faults_text(errs);
        self.alert = Some((msg, errs.iter().all(|e| e.2.can_override)));
    }

    /// Why the fields (table, record) fail validation, a line for each.
    fn faults_text(&self, errs: &[(u32, usize, engine::Invalid)]) -> String {
        let Some(d) = self.doc.as_ref() else {
            return String::new();
        };
        let msg: Vec<String> = errs
            .iter()
            .map(|(t, r, e)| {
                let (t, r) = (*t, *r);
                let tbl = d.db.table(t);
                // A custom message replaces FileMaker's.
                if let Some(m) = d.db.validation_message(t, r, e.field) {
                    return m;
                }
                let f = tbl.and_then(|x| x.field(e.field));
                let name = f.map_or(String::new(), |f| f.name.clone());
                let rule = match e.rule {
                    // VIS-57: the question when the user may leave it empty.
                    engine::Rule::NotEmpty if e.can_override => format!(
                        "{} {}",
                        tr("must not be empty."),
                        tr("Do you want to leave this field empty?")
                    ),
                    engine::Rule::NotEmpty => tr("must not be empty.").to_string(),
                    engine::Rule::Unique => tr("must contain a unique value.").to_string(),
                    engine::Rule::Existing => tr("must contain an existing value.").to_string(),
                    engine::Rule::Numeric => tr("must contain a number.").to_string(),
                    engine::Rule::Date => {
                        tr("must contain a date with a four-digit year.").to_string()
                    }
                    engine::Rule::Time => tr("must contain a time of day.").to_string(),
                    engine::Rule::Range => {
                        let (lo, hi) = f.and_then(|f| f.range.clone()).unwrap_or_default();
                        format!("{} {lo} – {hi}", tr("must contain a value in the range"))
                    }
                    engine::Rule::Calculation => {
                        tr("does not pass its validation calculation.").to_string()
                    }
                    engine::Rule::ValueList => {
                        tr("must contain a value from the value list.").to_string()
                    }
                    engine::Rule::MaxChars => format!(
                        "{} {}",
                        tr("must contain at most this many characters:"),
                        f.and_then(|f| f.def.max_size()).unwrap_or(0)
                    ),
                };
                format!("\u{201C}{name}\u{201D} {rule}")
            })
            .collect();
        msg.join("\n")
    }

    /// Records of other files have changes not saved.
    pub(crate) fn foreign_pending(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.db.foreign_pending())
    }

    /// Record `r` of table `t`, being edited, and the related records
    /// changed with it are committed: their serial numbers on commit,
    /// modification counts and place in the kept sort. False, with an
    /// alert, when another file changed with them is refused: all stay open.
    fn finish_commit(&mut self, t: u32, r: usize) -> bool {
        // Only other files' records were typed into (a portal's rows).
        let elsewhere = self.foreign_pending() && !self.dirty;
        // The other files first: refused, the record stays open.
        if !self.save_foreign() {
            return false;
        }
        let mut all = self.open_lines();
        let new = self.created.take() == Some((t, r));
        all.push((t, r, new));
        self.m8.lines.clear();
        self.m8.removed.clear();
        self.m8.drafts.clear();
        for &(at, i, new) in &all {
            let Some(d) = self.doc.as_mut() else {
                return true;
            };
            if new {
                // REC-06 §2.1: a new record's serials on commit.
                d.db.assign_serials(at, i, engine::When::Commit);
                self.committed(at);
            } else if (at, i) != (t, r) || !elsewhere {
                d.db.commit_record(at, i);
            }
        }
        self.editing = None;
        let own: Vec<(u32, usize)> = all.iter().rev().map(|x| (x.0, x.1)).collect();
        self.scripts_committed(&own);
        // APP-04 §2.2: a commit empties the field's history.
        self.edits.undo.clear();
        self.window_transaction("Modified", t, &[r]);
        // A record just made leaves the sort state as it was.
        if !new {
            self.note_sort_key(t, r);
        }
        self.keep_sort();
        true
    }

    /// The window as scripts see it: layout, mode, found set, record.
    fn script_window(&mut self) -> Option<script::Window> {
        let o = self.window_occ()?;
        let t = self.table_in(o)?;
        let found = self.found(o).clone();
        let d = self.doc.as_ref()?;
        let mut window = script::Window {
            view: self.view,
            page: self.page,
            pages: self.pages,
            saved: BTreeMap::new(),
            ..self.win.clone()
        };
        window.layout = d.layouts.get(self.layout)?.id;
        if window.name.is_empty() {
            // Get ( WindowName ) of the file's window: the file name.
            window.name = d.name.clone();
        }
        window.found = found.into();
        window.current = *self.current.get(&o).unwrap_or(&0);
        window.sorted = self.sorted.get(&o).copied().unwrap_or(false);
        window.sort_stale = self.stale_sorts.contains(&o);
        window.sort_kept = self.kept_sort(o).is_some();
        window.sort = self.sort_of(o).to_vec();
        window.host = script::HostInfo {
            file_name: d.name.clone(),
            file_path: d.path.as_ref().map_or_else(String::new, |p| {
                format!("file:{}", calc::functions::fm_path(p))
            }),
            file_size: d
                .path
                .as_ref()
                .and_then(|p| std::fs::metadata(p).ok())
                .map(|m| m.len()),
            quick_find: self.bar.quick.clone(),
            // Get ( RecordOpenState ): the record being edited, if current.
            record_open: match self.editing {
                Some(e)
                    if e == (
                        t,
                        window
                            .found
                            .get(window.current)
                            .copied()
                            .unwrap_or(usize::MAX),
                    ) =>
                {
                    if self.created == Some(e) {
                        1
                    } else {
                        2
                    }
                }
                _ => 0,
            },
            web_pages: webview::pages(),
            ..self.seen.clone()
        };
        // CAL-34: the field the user is in is the active field.
        if let Some((f, name, sel)) = self.focus_seen.clone() {
            window.field = Some(f);
            window.object = name;
            window.selection = sel;
        }
        // The row the user or a script (Go to Portal Row) picked.
        let row = self.active_row();
        window.portal_row = row.map_or(0, |r| r.1);
        window.portal_record = row.map(|r| r.0);
        window.mode = match self.mode() {
            Mode::Find => script::Mode::Find,
            Mode::Browse | Mode::Layout => script::Mode::Browse,
            Mode::Preview => script::Mode::Preview,
        };
        // What the user typed in Find mode is what a script finds.
        window.requests.clear();
        window.current_request = 0;
        if window.mode == script::Mode::Find {
            window.requests = self.typed_requests();
            window.current_request = self.req;
        }
        Some(window)
    }

    /// [`App::script_window`] with the found sets of the other occurrences,
    /// for the layouts a script goes to (SCR-11 §2.1).
    fn whole_window(&mut self) -> Option<script::Window> {
        let mut w = self.script_window()?;
        let here = self.window_occ()?;
        for (&o, found) in self.found.iter().filter(|x| *x.0 != here) {
            let Some(table) = self.table_in(o) else {
                continue;
            };
            let set = script::FoundState {
                table,
                found: found.clone().into(),
                current: self.current.get(&o).copied().unwrap_or(0),
                sorted: self.sorted.get(&o) == Some(&true),
                sort_stale: self.stale_sorts.contains(&o),
                sort_kept: self.kept_sort(o).is_some(),
                sort: self.sort_of(o).to_vec(),
                sorted_now: false,
            };
            w.saved.insert(o.0, std::sync::Arc::new(set));
        }
        Some(w)
    }

    /// Takes a window's found sets back, all of them ([`Self::whole_window`]).
    fn take_found(&mut self, window: script::Window) {
        let Some(here) = self.window_occ() else {
            return;
        };
        self.found.clear();
        self.current.clear();
        self.sorted.clear();
        self.stale_sorts.clear();
        let shown = window.found_state(self.table_in(here).unwrap_or(0));
        let saved = window.saved.into_iter();
        let saved = saved.map(|(to, s)| (Occ(to), std::sync::Arc::unwrap_or_clone(s)));
        for (o, s) in saved.chain([(here, shown)]) {
            self.take_sort(o, s.sorted.then_some(s.sort), s.sorted_now);
            self.found.insert(o, s.found.into_inner());
            self.current.insert(o, s.current);
            self.sorted.insert(o, s.sorted);
            if s.sort_stale {
                self.stale_sorts.insert(o);
            }
        }
        // Read once: a sort the user makes later is his. The other found
        // sets are the app's now.
        self.win.sorted_now = false;
        self.win.saved.clear();
    }

    /// LAY-12 §2.4: the script's sort of occurrence `o` (none when unsorted)
    /// is the found set's (sub-summaries in List view and Preview). `now`:
    /// a script made it, so the order is not the one the user kept.
    fn take_sort(&mut self, o: Occ, sort: Option<Vec<SortedBy>>, now: bool) {
        if now {
            self.kept_sorts.remove(&o);
        }
        self.last_sort.insert(o, sort.unwrap_or_default());
    }

    /// The active portal row: its record and row number.
    fn active_row(&mut self) -> Option<(script::PortalRecord, usize)> {
        let (pto, _, id, portal) = self.m8.portal_row?;
        let ri = self.portal_row().map(|r| r.1);
        let rec = self.current_record()?;
        let d = self.doc.as_ref()?;
        let l = d.layouts.get(self.layout)?;
        let p = l.objects.iter().find(|o| o.id == portal)?;
        let lto = (l.table_occurrence & 0xFFF) as u32;
        let found = self.found.get(&Occ(lto)).cloned().unwrap_or_default();
        let row = script::PortalRecord {
            to: pto,
            record: id,
            portal,
            layout: l.id,
            parent: rec,
        };
        // A record its portal does not show (its filter): still the row the
        // script left.
        let left = (self.win.portal_record == Some(row)).then_some(self.win.portal_row);
        let rows = portal_rows(d, p, lto, rec, pto, &found);
        let n = (rows.iter().position(|&x| Some(x) == ri))
            .map(|n| n + 1)
            // 🔸 The cursor in the creation row: as Go to Portal Row there.
            .or((id == 0).then_some(rows.len() + 1))
            .or(left.filter(|n| *n > 0))?;
        Some((row, n))
    }

    /// Runs `f` with the app as script host: the window state (layout,
    /// mode, found set, record) goes in, and comes back out changed.
    fn with_host<R>(
        &mut self,
        f: impl FnOnce(&mut script::Engine, &mut AppHost) -> R,
    ) -> Option<R> {
        let mut window = self.whole_window()?;
        window.panels = match self.designer {
            None => self.tabs.clone(),
            Some(_) => BTreeMap::new(),
        };
        self.publish_made();
        let other_windows = self.other_windows();
        let open_files = self.busy_paths();
        let open_paths = self.open_paths();
        let open_records = self.open_in_other_files();
        self.external.own = self.own_file();
        let open = self.open_ids();
        let triggers_off = self.triggers_off();
        let unsaved = self.wins.unsaved_layouts();
        let d = self.doc.as_mut()?;
        let mut engine = self.engine.take()?;
        for w in &mut engine.windows {
            w.panels = self.wins.panels(w.id);
        }
        let before = d.related_cache.fingerprint(&d.db);
        let typed = self.edits.typed_text(&d.db);
        let mut disk = std::mem::take(&mut self.steps_ui.disk);
        disk.open = open_paths;
        disk.folder = d
            .path
            .as_ref()
            .and_then(|p| p.parent().map(|x| x.to_path_buf()));
        // Its index is the engine's to follow while the script runs.
        let lent = self.created.filter(|_| self.editing.is_none());
        let front = self.win.id;
        let behind: BTreeMap<u32, u32> = engine.windows.iter().map(|w| (w.id, w.layout)).collect();
        // Steps fire triggers (`script::triggers`).
        let mut host = AppHost {
            db: &mut d.db,
            file: &d.file,
            #[cfg(not(target_arch = "wasm32"))]
            own_disk: &mut self.disk,
            window,
            disk,
            finds: Vec::new(),
            triggers: (!triggers_off).then_some(&d.triggers),
            page_setup: d.page_setup,
            other_windows,
            raised: Vec::new(),
            closed: Vec::new(),
            external: std::mem::take(&mut self.external),
            open_files,
            open_records,
            lent: lent.and_then(|_| open[1]),
            refused: false,
            copied: None,
            unsaved,
        };
        // Step 45 works on the field history the user's typing fills.
        engine.edits = std::mem::take(&mut self.edits.undo);
        if let Some((t, r)) = lent {
            engine.lend_new(&mut host, t, r);
        }
        let out = f(&mut engine, &mut host);
        self.edits.undo = std::mem::take(&mut engine.edits);
        self.steps_ui.disk = host.disk;
        self.external = host.external;
        let finds = host.finds;
        let window = host.window;
        let (raised, closed) = (host.raised, host.closed);
        let refused = host.refused;
        // Else `m5_frame` gives it to the system, even the same text again.
        if let Some(done) = host.copied {
            self.m5.clip = engine.clipboard.clone().filter(|_| done);
        }
        d.db.windows.portal_row = None;
        let row = window.portal_record.filter(|_| window.portal_row > 0);
        self.m8.portal_row = row.and_then(|p| {
            let t = d.db.table_of(p.to)?;
            Some((p.to, t.id, p.record, p.portal))
        });
        self.engine = Some(engine);
        // New Window: the window left behind keeps its state.
        if window.id != self.win.id {
            self.leave_front();
        }
        // Another window came to the front, as it was behind.
        let other = Some(&window).filter(|w| w.id != front);
        let other = other.and_then(|w| Some((w.id, behind.get(&w.id)? == &w.layout)));
        self.view = window.view;
        (self.page, self.pages) = (window.page, window.pages);
        self.win = window.clone();
        self.show_layout_id(window.layout);
        self.mode = Some(match window.mode {
            script::Mode::Find => Mode::Find,
            script::Mode::Preview => Mode::Preview,
            script::Mode::Browse => Mode::Browse,
        });
        // A script run in Layout mode leaves it (LAY-12 N06: the report's
        // script from the Scripts menu). ponytail: FileMaker would ask
        // about unsaved layout changes; they are kept.
        if let Some(mut ds) = self.designer.take() {
            if ds.changed()
                && let Some(d) = self.doc.as_mut()
            {
                ds.apply(d);
            }
            self.edits.layout = Some(ds.into_history());
            self.tabs.clear();
        }
        if let Some((id, same_layout)) = other {
            self.enter_front(id, same_layout);
        }
        self.take_panels(&window);
        // The find form shows the script's requests; out of Find mode, they
        // are those of the last find.
        if window.mode == script::Mode::Find {
            self.show_requests(&window.requests, window.current_request);
        } else {
            self.show_requests(&window.last_find, 0);
        }
        self.take_found(window);
        self.find_open(open);
        // The new record is the app's again, unless a step committed it; it
        // stays with the window left behind.
        if lent.is_some()
            && let (Some((t, r)), Some(e)) = (self.created, self.engine.as_mut())
        {
            let open = e.take_new(t, r);
            if !open || self.win.id != front {
                self.created = None;
            }
            if open && self.win.id != front {
                self.park_new(front, t, r);
            }
        }
        // « Conserver l'ordre de tri »: a script changed a key of the
        // user's sort.
        self.keep_sorts();
        self.typing_after_script(typed);
        self.settle_parked();
        self.settle_lines();
        // FND-08: the script's Perform Finds join the recent finds (🔸
        // §5; fmstore's runtime records them too), each on the occurrence
        // it was made on.
        for (to, reqs, n) in finds {
            self.remember_find(None, to, &reqs, n);
        }
        // Only changes of data or accounts need saving; a sort or a find
        // does not.
        if self.doc.as_ref().is_some_and(|d| {
            d.db.accounts_unsaved() || d.related_cache.fingerprint(&d.db) != before
        }) {
            self.dirty = true;
        }
        self.other_files_changed(&raised, &closed);
        if refused && self.untouched() {
            self.editing = self.created;
            self.commit_checked();
        }
        Some(out)
    }

    /// A new record nobody typed in is open: a script starts with it open,
    /// and commits or reverts it (SCR-14 §2.2, state 1).
    fn untouched(&self) -> bool {
        self.created.is_some() && self.editing.is_none()
    }

    /// Starts a script or a button step and runs it until it ends or waits.
    fn start_run(
        &mut self,
        start: impl FnOnce(&mut script::Engine, &mut AppHost) -> script::Run + 'static,
    ) {
        if !self.may_run() {
            return;
        }
        if !self.untouched() && !self.commit_record() {
            self.or_later(false, move |a| a.start_run(start));
            return;
        }
        self.hold(false);
        // Tools › Script Debugger open: stop at the first step and at
        // the scripts' breakpoints.
        let debug = (self.debugger.open && self.may_debug()).then(|| self.breakpoints());
        let r = self.with_host(|e, h| {
            let mut run = start(e, h);
            if let Some(bps) = debug {
                run.set_debug(true);
                run.breakpoints = bps;
            }
            let st = run.resume(e, h, script::Answer::Start);
            (run, st)
        });
        match r {
            Some((run, st)) => self.after(run, st, 0.0, None),
            None => self.unhold(0.0),
        }
    }

    /// The script waits on a pause (Pause/Resume Script, or a mode step's).
    pub(crate) fn paused(&self) -> bool {
        let wait = self.active.as_ref().map(|a| &a.wait);
        matches!(wait, Some(script::Suspend::Pause(_)))
    }

    /// Whether a script can start now: none runs, or the one there is
    /// paused (SCR-D1 R8, R12, R16). Not while the event of a "pre" trigger
    /// waits for the paused one, nor once the block of a paused script was
    /// reverted (R14: no step runs until it goes on).
    pub(crate) fn may_run(&self) -> bool {
        !self.engine.as_ref().is_some_and(|e| e.block_reverted())
            && (self.active.is_none() || self.paused() && !self.pre_runs())
    }

    /// Whether a script is in progress, paused, for the event `key` of the
    /// layout shown: the same event starts none (SCR-D1 R18), or a trigger
    /// that pauses would nest for ever.
    pub(crate) fn runs_for(&self, key: triggers::Fired) -> bool {
        let d = self.doc.as_ref();
        let layout = d
            .and_then(|d| d.layouts.get(self.layout))
            .map_or(0, |l| l.id);
        let held = self.held.iter().map(|x| &x.act);
        let mut runs = held.chain(&self.active);
        runs.any(|a| a.run.runs_for(key.0, key.1, layout))
    }

    /// Puts the paused run aside, if there is one: another one runs, then
    /// [`Self::unhold`].
    fn hold(&mut self, go_on: bool) {
        if let (Some(act), Some(e)) = (self.active.take(), self.engine.as_mut()) {
            self.held.push(HeldRun {
                act,
                go_on,
                capture: e.session.capture,
                user_abort: e.session.user_abort,
                trigger: std::mem::take(&mut e.trigger),
            });
        }
    }

    /// The user's script `id` (Scripts menu, Script Workspace).
    fn run_script(&mut self, id: u32) {
        if self.may_run()
            && (self.settles_record(Some(id), None)
                || self.untouched()
                || self.commit_then(move |a| a.run_script(id)))
        {
            self.start_run(move |e, h| e.start(h, id, None));
        }
    }

    /// A button's step, clicked in Browse mode. While a script is paused,
    /// a Perform Script button's « current script » option (LAY-02 v1.14
    /// §2.5, 16.3.2) says what becomes of it: 1 halt it, 2 exit it (its
    /// callers go on afterwards), 3 resume it after the button's script,
    /// 4 leave it paused. Pause/Resume, Exit and Halt Script act on it;
    /// another step runs in its pause (SCR-D1 R11). While a dialog waits
    /// buttons do nothing.
    fn run_button(&mut self, step: fmp12::scripts::Step, now: f64) {
        use fmp12::scripts::id;
        match step.id {
            id::PAUSE_RESUME | id::EXIT_SCRIPT | id::HALT_SCRIPT if self.paused() => {
                // R14: nothing either once its block was reverted.
                if self.engine.as_ref().is_some_and(|e| e.block_reverted()) {
                    return;
                }
                if step.id == id::HALT_SCRIPT {
                    return self.answer(script::Answer::Cancel, now);
                }
                if step.id == id::EXIT_SCRIPT {
                    if !self.leave_field() {
                        return;
                    }
                    self.exit_paused();
                }
                return self.answer(script::Answer::Continue, now);
            }
            _ => {}
        }
        let again = step.clone();
        if self.may_run()
            && !self.settles_record(None, Some(&step))
            && !self.untouched()
            && !self.commit_then(move |a| a.run_button(again, now))
        {
            return;
        }
        let paused = self.paused();
        let option = (step.id == fmp12::scripts::id::PERFORM_SCRIPT).then_some(step.arg);
        match option.filter(|_| paused) {
            Some(1) => self.answer(script::Answer::Cancel, now),
            Some(o @ 2..=4) => {
                if o == 2 {
                    self.exit_paused();
                }
                self.hold(o != 4);
            }
            _ => {}
        }
        // One step, which the new record's validation refused: done after
        // the alert. ponytail: a script stops there and is not gone on with.
        let alone = self.untouched() && step.id != fmp12::scripts::id::PERFORM_SCRIPT;
        let again = step.clone();
        self.start_run(move |e, h| e.start_step(h, &step));
        if alone && self.created.is_some() {
            let ok = !self.asking();
            self.or_later(ok, move |a| a.run_button(again, now));
        }
        if self.active.is_none() {
            self.unhold(now);
        }
    }

    /// The paused script ends, as Exit Script would; it goes on, in its
    /// caller if any, once answered.
    fn exit_paused(&mut self) {
        if let Some(mut act) = self.active.take() {
            self.with_host(|e, h| act.run.exit_paused(e, h));
            self.active = Some(act);
        }
    }

    /// The last held run back once nothing else runs: continued, or
    /// paused again.
    fn unhold(&mut self, now: f64) {
        if self.active.is_some() {
            return;
        }
        let Some(held) = self.held.pop() else {
            return;
        };
        self.active = Some(held.act);
        if let Some(e) = self.engine.as_mut() {
            (e.session.capture, e.session.user_abort) = (held.capture, held.user_abort);
            e.trigger = held.trigger;
        }
        if held.go_on {
            self.answer(script::Answer::Continue, now);
        }
    }

    /// Answers the waiting run and continues it.
    fn answer(&mut self, a: script::Answer, now: f64) {
        // What was typed during a pause is there when the script goes on.
        if self.paused() && matches!(a, script::Answer::Continue) && !self.leave_field() {
            return;
        }
        let Some(mut act) = self.active.take() else {
            return;
        };
        if let Some(st) = self.with_host(|e, h| act.run.resume(e, h, a)) {
            self.after(act.run, st, now, act.pre);
        }
    }

    /// `pre`: the trigger whose event waited for the run's result.
    fn after(
        &mut self,
        run: script::Run,
        st: script::Status,
        now: f64,
        pre: Option<triggers::Fired>,
    ) {
        match st {
            script::Status::Finished(o) => {
                // A user's abort (Esc, Cancel: 1) is no error to show.
                if o.last_error > 1 && o.halted && self.alert.is_none() {
                    self.error = Some(format!("{} {}", tr("Script error"), o.last_error));
                }
                // Other files' records the script left uncommitted: saved,
                // or the alert says why not. Under a record still open
                // they go with its commit.
                if self.editing.is_none() && self.held.is_empty() && self.foreign_pending() {
                    self.commit_foreign();
                }
                if let Some(key) = pre {
                    self.pre_done(key, o.result.is_empty() || o.result.truth());
                }
                self.unhold(now);
            }
            script::Status::Suspended(wait) => {
                let inputs = match &wait {
                    script::Suspend::Dialog(d) => d.inputs.iter().map(|i| i.2.clone()).collect(),
                    _ => Vec::new(),
                };
                self.active = Some(Active {
                    run,
                    wait,
                    inputs,
                    replace: None,
                    since: now,
                    pre,
                    opened: false,
                    queued: self.trigger_queue.len(),
                });
            }
        }
    }

    /// Queues the current layout's trigger for `ev` (in the current mode).
    fn fire(&mut self, ev: u16) {
        if let Some(t) = self.layout_trigger(ev) {
            self.trigger_queue
                .push_back((t.script, t.parameter.map(Into::into), (ev, None)));
        }
    }

    /// Queues an object's trigger for `ev`.
    fn fire_object(&mut self, object: u64, ev: u16) {
        if let Some(t) = self.object_trigger(object, ev) {
            self.trigger_queue.push_back((
                t.script,
                t.parameter.map(Into::into),
                (ev, Some(object)),
            ));
        }
    }

    /// Runs the next `FileMaker.PerformScript` call of a web viewer's page
    /// in the file and window of its web viewer (the front window when
    /// windows are embedded). 🔸 PerformScriptWithOption's option is not
    /// used: every call waits for its file's running script (option 0).
    fn web_calls(&mut self, embedded: bool) {
        let Some((vp, name, parameter)) = webview::take_call() else {
            return;
        };
        let file_root = |a: &App| egui::ViewportId::from_hash_of(("bc_file", a.wins.file));
        let found = match self.window_at(vp, egui::ViewportId::ROOT, embedded) {
            Some(w) => Some((None, w)),
            None => self
                .others
                .iter()
                .enumerate()
                .find_map(|(i, a)| Some((Some(i), a.window_at(vp, file_root(a), embedded)?))),
        };
        let Some((i, window)) = found else { return };
        let app = match i {
            None => self,
            Some(i) => match self.others.get_mut(i) {
                Some(a) => a,
                None => return,
            },
        };
        app.take_written();
        if app.active.is_some() || app.asking() {
            webview::put_back((vp, name, parameter));
            return;
        }
        app.select_id(window);
        if let Some(id) = app.engine.as_ref().and_then(|e| e.script_named(&name)) {
            let p = calc::Value::text(parameter);
            app.start_run(move |e, h| e.start(h, id, Some(p)));
        }
    }

    /// Starts the next triggered script when nothing runs, or in the pause
    /// of the script that does (SCR-D1 R16).
    fn run_triggers(&mut self) {
        // An alert holds an action back: nothing starts before it.
        if !self.may_run() || self.asking() {
            return;
        }
        // What a transaction changes is not kept yet: OnWindowTransaction
        // waits for its end.
        let block = self.in_transaction();
        let before = self.active.as_ref().map_or(0, |a| a.queued);
        let mut queue = self.trigger_queue.iter().skip(before);
        let next = queue.position(|t| !(block && t.2.0 == event::WINDOW_TRANSACTION));
        let next = next.and_then(|i| self.trigger_queue.remove(before + i));
        let Some((script, param, (ev, object))) = next else {
            return;
        };
        if self.runs_for((ev, object)) {
            return;
        }
        let value = match param {
            Some(triggers::Param::Ready(v)) => Some(v),
            Some(triggers::Param::Calc(c)) => self.trigger_value(Some(c)),
            None => None,
        };
        // The user did not leave the field he types in.
        self.edits.stays = true;
        self.start_run(move |e, h| {
            e.trigger = Default::default();
            let mut run = e.start(h, script, value);
            run.fired_by(h, ev, object);
            run
        });
        self.edits.stays = false;
    }

    /// Does `f`, with [Full Access] when `full`: what a full-access
    /// script's step leaves to the application (CAL-30 §2.3).
    fn elevated<T>(&mut self, full: bool, f: impl FnOnce(&mut App) -> T) -> T {
        let set = |app: &mut App, on| {
            if let Some(d) = app.doc.as_mut() {
                d.db.access.elevated = on;
            }
        };
        set(self, full);
        let out = f(self);
        set(self, false);
        out
    }

    /// Whether [`App::elevated`] is on: kept by a dialog the step opens.
    fn is_elevated(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.db.access.elevated)
    }

    /// The dialog or the pause bar of the waiting script.
    fn script_wait_ui(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let mut answer = None;
        if let Some(script::Suspend::Ui(r)) = self.active.as_ref().map(|a| a.wait.clone()) {
            let full = (self.active.as_ref().zip(self.engine.as_ref()))
                .is_some_and(|(a, e)| a.run.elevates(e, &r));
            if let Some(a) = self.elevated(full, |app| app.ui_request(ctx, &r)) {
                self.answer(a, now);
            }
            return;
        }
        if let Some(script::Suspend::Dialog(d)) = self.active.as_ref().map(|a| &a.wait)
            && let Some(ask) = d.ask.clone()
        {
            if let Some(a) = self.step_question(ctx, &ask) {
                self.answer(a, now);
            }
            return;
        }
        let user_abort = self.engine.as_ref().is_some_and(|e| e.session.user_abort);
        let Some(act) = self.active.as_mut() else {
            return;
        };
        // Esc (and Ctrl+.) halts a paused or busy script that allows user
        // abort (Allow User Abort, on by default); off, the keys do nothing.
        if user_abort
            && matches!(act.wait, script::Suspend::Pause(_) | script::Suspend::Busy)
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Period)
            })
        {
            self.answer(script::Answer::Cancel, now);
            return;
        }
        let mut alert = None;
        // (A find request keeps what is typed.)
        let find = self.mode.unwrap_or(Mode::Browse) == Mode::Find;
        let db = self.doc.as_ref().filter(|_| !find).map(|d| &d.db);
        match &act.wait {
            script::Suspend::Dialog(d) if d.account.is_some() => {
                if let Some(a) = security_ui::change_password_step_ui(ctx, d, &mut act.inputs) {
                    match a {
                        Ok(a) => answer = Some(a),
                        Err(e) => alert = Some(e),
                    }
                }
            }
            script::Suspend::Dialog(d) => {
                let d = d.clone();
                // VIS-75: a 337 px wide WPF dialog titled by the step; the
                // message in a 322 × 62 px panel (taller when it wraps
                // longer), SCR-21 v1.2 §2.3.2's inputs 1→3 stacked under
                // it, each under its label, then the buttons, 100 × 22 px,
                // button 1 (the default) on the right.
                let msg_h = wpf::wrapped_height(ctx, &d.message, 322.0).max(62.0);
                let input_h = 45.0 * d.inputs.len() as f32;
                let size = [337.0, 41.0 + msg_h + input_h];
                wpf::dialog_no_close(ctx, "script_dialog", &d.title, size, |ui| {
                    use wpf::at;
                    let o = wpf::origin(ui);
                    let r = at(o, [8.0, 39.0, 322.0, msg_h]);
                    wpf::para(ui, r, &d.message);
                    let mut y = 39.0 + msg_h;
                    // SCR-21: it opens in its first input, the text selected.
                    let opened = !std::mem::replace(&mut act.opened, true);
                    for (i, (_, label, _)) in d.inputs.iter().enumerate() {
                        wpf::text(ui, o, 8.0, y + 4.0, label, wpf::INK);
                        let Some(v) = act.inputs.get_mut(i) else {
                            continue;
                        };
                        // « Use password character »: bullets, and no
                        // text for accessibility (read back as empty).
                        let pw = d.password.get(i).copied().unwrap_or(false);
                        let edit = egui::TextEdit::singleline(v)
                            .password(pw)
                            .font(chrome::font(wpf::PX))
                            .min_size(egui::vec2(322.0, 22.0));
                        let r = ui.put(at(o, [8.0, y + 20.0, 322.0, 22.0]), edit);
                        if opened && i == 0 {
                            r.request_focus();
                            select_all_text(ui.ctx(), r.id, v.chars().count());
                        }
                        if pw {
                            hide_password_text(ui.ctx(), r.id, v.chars().count());
                        }
                        let name = label.clone();
                        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
                        y += 45.0;
                    }
                    let enter = ui.input(|x| x.key_pressed(egui::Key::Enter));
                    for (i, b) in d.buttons.iter().enumerate() {
                        let x = 220.0 - 104.0 * i as f32;
                        let r = at(o, [x, y + 4.0, 100.0, 22.0]);
                        if wpf::button(ui, r, b, true, i == 0).clicked() || i == 0 && enter {
                            // As in its field, a date that is none is asked
                            // for again.
                            let ok = d.commits.get(i) == Some(&true);
                            if let Some(db) = db.filter(|_| ok) {
                                let refused = |(x, v): (&(_, _, String), &String)| {
                                    let x: &(fmp12::scripts::FieldRef, String, String) = x;
                                    let t = db.table_of(x.0.to)?.id;
                                    if *v == x.2 {
                                        return None;
                                    }
                                    db.entered_text(t, x.0.field, v).err()
                                };
                                let refused = d.inputs.iter().zip(&act.inputs).find_map(refused);
                                if let Some(r) = refused {
                                    alert = Some(refusal_text(&r));
                                    continue;
                                }
                            }
                            answer = Some(script::Answer::Dialog(script::DialogAnswer {
                                button: i + 1,
                                inputs: act.inputs.clone(),
                            }));
                        }
                    }
                });
            }
            script::Suspend::Pause(secs) => {
                if let Some(s) = secs {
                    if act.since == 0.0 {
                        act.since = now;
                    }
                    let left = act.since + s - now;
                    if left <= 0.0 {
                        answer = Some(script::Answer::Continue);
                    } else {
                        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
                    }
                }
            }
            // Keys were looked at above: the run goes on next frame.
            script::Suspend::Busy => {
                answer = Some(script::Answer::Continue);
                ctx.request_repaint();
            }
            // Driven by the debugger window; Ui requests are handled above.
            script::Suspend::Breakpoint | script::Suspend::Ui(_) => {}
        }
        if let Some(e) = alert {
            self.messages.push((String::new(), e));
        }
        if let Some(a) = answer {
            self.answer(a, now);
        }
    }

    /// What the watches' values depend on, but the time and the keys held:
    /// the data, the window and the `$$` variables.
    fn watch_key(&mut self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.watches.hash(&mut h);
        i18n::french().hash(&mut h);
        if let Some(mut w) = self.script_window() {
            w.found.hash(&mut h);
            w.found = Default::default();
            let host = std::mem::take(&mut w.host);
            format!("{w:?} {:?} {:?}", host.content, host.scale).hash(&mut h);
        }
        if let Some(e) = &self.engine {
            let s = &e.session;
            let mut g: Vec<_> = s.globals.iter().map(|x| format!("{x:?}")).collect();
            g.sort();
            (g, s.last_error, e.in_transaction()).hash(&mut h);
        }
        if let Some(d) = &self.doc {
            (d.db.data_stamp(), d.db.access.layout, self.layout).hash(&mut h);
            format!("{:?}", d.db.access.session).hash(&mut h);
        }
        h.finish()
    }

    /// Reads the watches again when what they depend on changed, not at
    /// each frame: `Let ( $$n = $$n + 1 ; … )` counts once.
    fn watch_values(&mut self) {
        let key = self.watch_key();
        if self.watched.as_ref().is_some_and(|w| w.0 == key) {
            return;
        }
        // Evaluated like FileMaker's: in the window's context (Get
        // functions see the found set and record) with the script globals.
        let window = self.script_window();
        let other_windows = self.other_windows();
        let (Some(d), Some(e), Some(window)) = (self.doc.as_mut(), self.engine.as_mut(), window)
        else {
            self.watched = None;
            return;
        };
        let mut host = AppHost {
            db: &mut d.db,
            file: &d.file,
            #[cfg(not(target_arch = "wasm32"))]
            own_disk: &mut self.disk,
            window,
            disk: Default::default(),
            finds: Vec::new(),
            triggers: None,
            page_setup: d.page_setup,
            other_windows,
            raised: Vec::new(),
            closed: Vec::new(),
            // Nothing is committed here.
            external: Default::default(),
            open_files: Vec::new(),
            open_records: Vec::new(),
            lent: None,
            refused: false,
            copied: None,
            unsaved: Vec::new(),
        };
        let values = (self.watches.iter())
            .map(|w| watch_value(e, &mut host, &fr_names::english(w)))
            .collect();
        // The watches' own variables are no change.
        let key = self.watch_key();
        self.watched = Some((key, values));
    }

    /// Tools › Data Viewer: watch expressions evaluated on the current record.
    fn data_viewer_window(&mut self, ctx: &egui::Context) {
        // Another account may have logged in since it was opened.
        self.data_viewer = self.data_viewer && self.may_debug();
        if !self.data_viewer {
            return;
        }
        // The expressions are the user's, kept across restarts.
        if self.watched.is_none() && self.watches.is_empty() {
            let kept = prefs::get().value(WATCHES).to_string();
            self.watches = (kept.split(WATCH_END).filter(|w| !w.is_empty()))
                .map(String::from)
                .collect();
        }
        let had = self.watches.clone();
        let refresh = egui::Id::NULL.with("dv_refresh");
        if ctx.data_mut(|d| d.remove_temp::<bool>(refresh)).is_some() {
            self.watched = None;
        }
        self.watch_values();
        let values = self.watched.as_ref().map_or(Vec::new(), |w| w.1.clone());
        use crate::chrome::rgb;
        use crate::debugger::t;
        use wpf::{INK, ROW_INK, at};
        let mut open = true;
        let sel_id = egui::Id::NULL.with("dv_selected");
        let edit_id = egui::Id::NULL.with("dv_edit");
        let mut sel = ctx
            .data(|d| d.get_temp::<usize>(sel_id))
            .filter(|i| *i < self.watches.len());
        // The expression being edited: `None` a new one.
        let mut edit = ctx.data(|d| d.get_temp::<Option<usize>>(edit_id));
        let mut op: Option<char> = None;
        // VIS-60: a 367 × 268 px client area, the Watch tab.
        wpf::tool_window(
            ctx,
            DATA_VIEWER,
            tr("Data Viewer"),
            [367.0, 268.0],
            &mut open,
            |ui| {
                let o = wpf::origin(ui);
                // Anchored to the client area's right and bottom edges.
                let (dw, dh) = (
                    ui.max_rect().width() - 367.0,
                    ui.max_rect().height() - 268.0,
                );
                let names = [t("Current"), t("Watch")];
                let tab = usize::from(!self.debugger.current_tab);
                let page = at(o, [11.0, 61.0, 347.0 + dw, 228.0 + dh]);
                wpf::tab_captions(ui, o, 13.0, 41.0, &names, tab);
                if let Some(i) = wpf::tabs(ui, o, 13.0, 41.0, &names, tab, page) {
                    self.debugger.current_tab = i == 0;
                }
                if self.debugger.current_tab {
                    let mut child =
                        ui.new_child(egui::UiBuilder::new().max_rect(page.shrink(12.0)));
                    egui::ScrollArea::vertical()
                        .id_salt("dv_current_rows")
                        .show(&mut child, |ui| self.data_viewer_current(ui));
                    return;
                }
                // ponytail: no authentication, so the padlock stays greyed.
                wpf::tool_button(
                    ui,
                    at(o, [324.0 + dw, 69.0, 21.0, 22.0]),
                    t("Authenticate"),
                    false,
                    [rgb(0xE3E3E3), rgb(0xADB2B5)],
                    |p, r, ink| {
                        let c = r.center();
                        let body = egui::Rect::from_center_size(
                            c + egui::vec2(0.0, 2.0),
                            egui::vec2(9.0, 7.0),
                        );
                        p.rect_filled(body, 0.0, ink);
                        p.circle_stroke(c + egui::vec2(0.0, -2.0), 3.0, (1.5, ink));
                    },
                );
                let intro = t("Watch the value of fields, variables and expressions.");
                let shown = if i18n::french() {
                    "Surveillez la valeur des rubriques, variables et\nexpressions."
                } else {
                    intro
                };
                wpf::para_lines(ui, at(o, [24.0, 70.0, 295.0, 34.0]), intro, shown);
                let frame = at(o, [24.0, 105.0, 321.0 + dw, 145.0 + dh]);
                wpf::list_box(ui, frame, rgb(0xB7D9ED));
                wpf::text(ui, o, 30.0, 109.0, t("Expression"), INK);
                wpf::text(ui, o, 120.0, 109.0, t("Value"), INK);
                let list = at(o, [25.0, 126.0, 319.0 + dw, 123.0 + dh]);
                let mut moved = None;
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
                let area = egui::ScrollArea::vertical()
                    .id_salt("dv_rows")
                    .auto_shrink(false);
                area.show(&mut child, |rows| {
                    let high = 1.0 + 21.0 * self.watches.len() as f32;
                    let size = egui::vec2(300.0, high);
                    let (all, _) = rows.allocate_exact_size(size, egui::Sense::hover());
                    // The rows' places are given from `o` as if not scrolled.
                    let o = all.min - egui::vec2(25.0, 126.0);
                    for (i, w) in self.watches.iter().enumerate() {
                        let y = 127.0 + 21.0 * i as f32;
                        let row = at(o, [26.0, y, 300.0 + dw, 20.0]);
                        if wpf::row(rows, row, ("dv_row", i)).clicked() {
                            sel = Some(i);
                        }
                        if sel == Some(i) {
                            rows.painter().rect_filled(row, 0.0, rgb(0xCBE8F6));
                        }
                        let grip = at(o, [30.0, y + 2.0, 16.0, 16.0]);
                        wpf::handle(rows, grip, INK);
                        // Dragged: the row goes where the handle is let go.
                        let id = rows.scope_id().with(("dv_handle", i));
                        let r = rows.interact(grip, id, egui::Sense::drag());
                        if let Some(p) = r.interact_pointer_pos().filter(|_| r.drag_stopped()) {
                            let to = ((p.y - all.top()) / 21.0).max(0.0) as usize;
                            moved = Some((i, to.min(self.watches.len() - 1)));
                        }
                        let r = at(o, [48.0, y + 2.0, 0.0, 15.0]);
                        wpf::column_cell(rows, r, 68.0, t("Expression"), w, ROW_INK);
                        // FileMaker shows paragraph returns as the pilcrow.
                        let v = values
                            .get(i)
                            .map_or(String::new(), |v| v.replace('\r', "\u{b6}"));
                        let r = at(o, [126.0, y + 2.0, 0.0, 15.0]);
                        wpf::column_cell(rows, r, 180.0 + dw, t("Value"), &v, ROW_INK);
                    }
                });
                if let Some((i, to)) = moved {
                    let w = self.watches.remove(i);
                    self.watches.insert(to, w);
                    sel = Some(to);
                }
                let r = at(o, [24.0, 256.0 + dh, 115.0, 22.0]);
                if wpf::button(ui, r, t("Refresh Values"), true, false).clicked() {
                    ui.data_mut(|d| d.insert_temp(refresh, true));
                    ui.ctx().request_repaint();
                }
                let face = [rgb(0xDDDDDD), rgb(0x707070)];
                for (x, k, name) in [
                    (247.0, '+', t("Add Expression")),
                    (273.0, 'd', t("Duplicate Expression")),
                    (298.0, 'e', t("Edit Expression")),
                    (324.0, 'x', t("Delete Expression")),
                ] {
                    let on = k == '+' || sel.is_some();
                    let r = at(o, [x + dw, 256.0 + dh, 21.0, 22.0]);
                    let icon = |p: &egui::Painter, r: egui::Rect, ink: egui::Color32| {
                        let ink = if k == '+' { rgb(0x2FA84F) } else { ink };
                        let c = r.center();
                        let s = egui::Stroke::new(3.0, ink);
                        match k {
                            '+' | 'd' => {
                                p.hline(c.x - 6.0..=c.x + 6.0, c.y, s);
                                p.vline(c.x, c.y - 6.0..=c.y + 6.0, s);
                            }
                            'e' => {
                                let d = egui::vec2(5.0, -5.0);
                                p.line_segment([c - d, c + d], s);
                            }
                            _ => {
                                let b = egui::Rect::from_center_size(c, egui::vec2(10.0, 12.0));
                                p.rect_stroke(b, 1.0, (1.5, ink), egui::StrokeKind::Inside);
                            }
                        }
                    };
                    if wpf::tool_button(ui, r, name, on, face, icon).clicked() {
                        op = Some(k);
                    }
                }
            },
        );
        match (op, sel) {
            (Some('+'), _) => {
                self.watch_input.clear();
                edit = Some(None);
            }
            (Some('d'), Some(i)) => self.watches.push(self.watches[i].clone()),
            (Some('e'), Some(i)) => {
                self.watch_input = self.watches[i].clone();
                edit = Some(Some(i));
            }
            (Some('x'), Some(i)) => {
                self.watches.remove(i);
                sel = None;
            }
            _ => {}
        }
        if let Some(which) = edit {
            let mut done = None;
            let shut = wpf::dialog(ctx, "dv_edit", t("Edit Expression"), [420.0, 110.0], |ui| {
                let o = wpf::origin(ui);
                wpf::text(ui, o, 12.0, 42.0, t("Expression:"), INK);
                let r = at(o, [12.0, 62.0, 397.0, 23.0]);
                let input = wpf::text_box(ui, r, &mut self.watch_input, t("Expression:"), true);
                let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if wpf::button(ui, at(o, [254.0, 104.0, 75.0, 22.0]), "OK", true, true).clicked()
                    || enter
                {
                    done = Some(true);
                }
                if wpf::button(
                    ui,
                    at(o, [335.0, 104.0, 75.0, 22.0]),
                    tr("Cancel"),
                    true,
                    false,
                )
                .clicked()
                {
                    done = Some(false);
                }
            });
            if shut {
                done = Some(false);
            }
            if let Some(ok) = done {
                edit = None;
                let w = std::mem::take(&mut self.watch_input);
                if ok && !w.trim().is_empty() {
                    match which {
                        Some(i) if i < self.watches.len() => self.watches[i] = w,
                        _ => self.watches.push(w),
                    }
                }
            }
        }
        if self.watches != had {
            let mut p = prefs::get();
            p.extra.insert(
                WATCHES.into(),
                self.watches.join(WATCH_END).replace(['\r', '\n'], " "),
            );
            prefs::set(p);
        }
        ctx.data_mut(|d| {
            match sel {
                Some(i) => {
                    d.insert_temp(sel_id, i);
                }
                None => {
                    d.remove_temp::<usize>(sel_id);
                }
            }
            match edit {
                Some(e) => {
                    d.insert_temp(edit_id, e);
                }
                None => {
                    d.remove_temp::<Option<usize>>(edit_id);
                }
            }
        });
        self.data_viewer = open;
    }

    /// Table occurrence of the current layout; none on one the account has
    /// no access to ([`Self::no_access`]).
    fn occ(&self) -> Option<Occ> {
        let d = self.doc.as_ref()?;
        let l = d.layouts.get(self.layout)?;
        let to = (l.table_occurrence & 0xFFF) as u32;
        d.db.table_of(to).map(|_| Occ(to))
    }

    /// [`Self::occ`], that of a layout without access too: what scripts
    /// work on.
    fn window_occ(&self) -> Option<Occ> {
        self.occ().or_else(|| {
            let d = self.doc.as_ref()?;
            let id = d.layouts.get(self.layout)?.id;
            let l = d.db.layouts.iter().find(|l| l.id == id)?;
            let to = (l.table_occurrence & 0xFFF) as u32;
            d.db.table_of(to).map(|_| Occ(to))
        })
    }

    /// Base table id of occurrence `o`.
    fn table_in(&self, o: Occ) -> Option<u32> {
        Some(self.doc.as_ref()?.db.table_of(o.0)?.id)
    }

    /// Occurrence whose found set a test on table `t` means: the current
    /// layout's, else the first layout's on `t`.
    #[cfg(test)]
    fn on(&self, t: u32) -> Occ {
        let ls = self.doc.iter().flat_map(|d| &d.layouts);
        let all = ls.map(|l| Occ((l.table_occurrence & 0xFFF) as u32));
        let mut all = self.occ().into_iter().chain(all);
        all.find(|o| self.table_in(*o) == Some(t)).unwrap()
    }

    /// Base table id of the current layout.
    fn table(&self) -> Option<u32> {
        self.table_in(self.occ()?)
    }

    /// The current layout shows a table of a file that could not be opened.
    fn file_missing(&self) -> bool {
        let d = self.doc.as_ref();
        d.zip(self.occ())
            .is_some_and(|(d, o)| d.db.file_missing(o.0))
    }

    /// The current layout is one the account has no access to: a script
    /// went there ([`Self::show_layout_id`]).
    fn no_access(&self) -> bool {
        let d = self.doc.as_ref();
        d.and_then(|d| d.layouts.get(self.layout))
            .is_some_and(|l| l.table_occurrence == 0)
    }

    /// Whether the records shown are in a file that is read-only on disk:
    /// FileMaker greys what makes or deletes one.
    pub(crate) fn records_fixed(&self) -> bool {
        let d = self.doc.as_ref();
        (d.zip(self.table())).is_some_and(|(d, t)| d.db.in_read_only_file(t))
    }

    /// Shows layout `id`, where a script went. One the account has no
    /// access to is not in the app's list: while it is shown, an empty one
    /// with no name, no table and no object stands for it at the end.
    fn show_layout_id(&mut self, id: u32) {
        let Some(d) = self.doc.as_mut() else { return };
        let was = d.layouts.get(self.layout).map(|l| l.id);
        d.layouts.retain(|l| l.table_occurrence != 0);
        let mut i = d.layouts.iter().position(|l| l.id == id);
        if i.is_none()
            && d.db.layout_access(id) == fmp12::security::NO_ACCESS
            && d.db.layouts.iter().any(|l| l.id == id && l.is_layout())
        {
            i = Some(d.layouts.len());
            d.layouts.push(Layout {
                id,
                flags: fmp12::layouts::setup::HIDDEN,
                ..Default::default()
            });
        }
        let last = d.layouts.len().saturating_sub(1);
        self.layout = i.unwrap_or(self.layout.min(last));
        // LAY-D6 R30: the front panels are those of the layout left (object
        // ids are not unique across layouts).
        if d.layouts.get(self.layout).map(|l| l.id) != was {
            self.tabs.clear();
        }
    }

    /// Shows layout `i`. SCR-11 §2.1, as the script engine: its occurrence's
    /// own found set comes back; one not shown yet shows every record,
    /// unsorted ([`Self::found`]).
    pub(crate) fn show_layout(&mut self, i: usize) {
        if let Some(o) = self.window_occ() {
            // Kept, with its current record, for the next script.
            self.found(o);
        }
        let l = self.doc.as_ref().and_then(|d| d.layouts.get(i));
        if let Some(id) = l.map(|l| l.id) {
            if i != self.layout {
                self.win.menu_set = None;
            }
            self.show_layout_id(id);
        }
        if let Some(o) = self.window_occ() {
            // With its current record, which what comes next may read first.
            self.found(o);
        }
    }

    /// Record `r` of table `t` was just made on occurrence `o`, whose found
    /// set takes it at `at`: current there, and last in the other sets that
    /// show every record, in every window (FileMaker 26).
    pub(crate) fn join_sets(&mut self, o: Occ, t: u32, r: usize, at: usize) {
        self.found(o).insert(at, r);
        self.current.insert(o, at);
        let Some(d) = self.doc.as_ref() else { return };
        let n = d.db.table(t).map_or(0, |t| t.records.len());
        for (x, f) in self.found.iter_mut().filter(|x| *x.0 != o) {
            if d.db.table_of(x.0).is_some_and(|x| x.id == t) {
                let sorted = self.sorted.get(x) == Some(&true);
                let current = self.current.entry(*x).or_default();
                navsteps::take_back(f, current, sorted, &[r], n);
            }
        }
        if let Some(e) = self.engine.as_mut() {
            e.record_made(&d.db, t, r);
        }
    }

    /// Occurrence `o`'s found set: what FileMaker left it on, else every
    /// record until something changes it.
    fn found(&mut self, o: Occ) -> &mut Vec<usize> {
        self.take_left(o);
        let n = self
            .doc
            .as_ref()
            .and_then(|d| d.db.table_of(o.0))
            .map_or(0, |t| t.records.len());
        self.found.entry(o).or_insert_with(|| (0..n).collect())
    }

    /// The sort the current found set is in; none when it is not sorted
    /// (any more).
    fn current_sort(&self) -> &[SortedBy] {
        self.occ().map_or(&[], |o| self.sort_of(o))
    }

    fn sort_of(&self, o: Occ) -> &[SortedBy] {
        let sorted = self.sorted.get(&o) == Some(&true);
        (self.last_sort.get(&o).filter(|_| sorted)).map_or(&[], Vec::as_slice)
    }

    fn current_record(&mut self) -> Option<usize> {
        let o = self.occ()?;
        // First: it may come with its current record.
        self.found(o);
        let pos = *self.current.get(&o).unwrap_or(&0);
        self.found(o).get(pos).copied()
    }

    /// The current layout's table and current record.
    fn layout_record(&mut self) -> Option<(u32, usize)> {
        Some((self.table()?, self.current_record()?))
    }

    fn new_record(&mut self) {
        let may = self.pause_allows(&menus::Act::NewRecord);
        if !may || !self.commit_then(Self::new_record) {
            return;
        }
        let (Some(o), Some(t)) = (self.occ(), self.table()) else {
            return;
        };
        // Before the record is made: a set not read yet would list it.
        let n = self.found(o).len();
        let Some(d) = self.doc.as_mut() else { return };
        let Some(r) = d.db.new_record(t) else {
            return;
        };
        let pos = self.current.get(&o).copied().unwrap_or(0);
        let sorted = self.sorted.get(&o) == Some(&true);
        let at = navsteps::new_place(n, pos, sorted);
        self.join_sets(o, t, r, at);
        self.created = Some((t, r));
        self.changed(t);
        // As FileMaker: typing goes into the new record's first field.
        self.find_focus = Some(0);
        self.leaving.was_in = None;
        self.fire(event::RECORD_LOAD);
    }

    fn show_all(&mut self) {
        if !self.commit_then(Self::show_all) {
            return;
        }
        let (Some(o), Some(t)) = (self.occ(), self.table()) else {
            return;
        };
        let pos = *self.current.get(&o).unwrap_or(&0);
        let found = self.found(o).clone();
        let Some(d) = self.doc.as_ref() else { return };
        let (_, pos) = engine::show_all(&d.db, t, &found, pos);
        // No entry is every record, in creation order.
        self.found.remove(&o);
        self.sorted.remove(&o);
        self.current.insert(o, pos);
    }

    fn enter_find(&mut self) {
        if !self.commit_then(Self::enter_find) || !self.mode_exit(Self::enter_find) {
            return;
        }
        self.start_find();
    }

    /// Find mode: one empty request, its first field entered.
    fn start_find(&mut self) {
        self.mode = Some(Mode::Find);
        // FileMaker 26: the field a shortcut left stays the active one.
        self.find_focus = Some(self.leaving.was_in.take().unwrap_or(0));
        self.request.clear();
        self.omit = false;
        self.requests = vec![(BTreeMap::new(), false)];
        self.req = 0;
        self.mark_request();
        self.fire(event::MODE_ENTER);
    }

    /// The requests of Find mode, the one being edited included.
    pub(crate) fn typed_requests(&self) -> Vec<engine::Request> {
        let mut all = self.requests.clone();
        let cur = (self.request.clone(), self.omit);
        match all.get_mut(self.req) {
            Some(r) => *r = cur,
            None => all.push(cur),
        }
        all.into_iter()
            .map(|(c, omit)| engine::Request {
                criteria: c
                    .into_iter()
                    .filter(|(_, v)| !v.trim().is_empty())
                    .collect(),
                omit,
            })
            .collect()
    }

    /// The find form shows `reqs`, request `at` being edited; as it is
    /// when it shows them already (Revert Request goes back to what it was).
    fn show_requests(&mut self, reqs: &[engine::Request], at: usize) {
        let plain = |r: &engine::Request| (r.criteria.clone(), r.omit);
        if self.req == at
            && self
                .typed_requests()
                .iter()
                .map(plain)
                .eq(reqs.iter().map(plain))
        {
            return;
        }
        self.requests = reqs
            .iter()
            .map(|r| (r.criteria.iter().cloned().collect(), r.omit))
            .collect();
        self.req = at.min(reqs.len().saturating_sub(1));
        (self.request, self.omit) = self.requests.get(self.req).cloned().unwrap_or_default();
        self.mark_request();
    }

    /// Find mode was left without a find: Modify Last Find and Save
    /// Current Find go on with the last one performed in this window.
    pub(crate) fn drop_requests(&mut self) {
        let last = std::mem::take(&mut self.win.last_find);
        self.show_requests(&last, 0);
        self.win.last_find = last;
    }

    /// Stores the edited request and switches to request `i` (a new one past the end).
    fn switch_request(&mut self, i: usize) {
        let cur = (std::mem::take(&mut self.request), self.omit);
        if self.req < self.requests.len() {
            self.requests[self.req] = cur;
        } else {
            self.requests.push(cur);
        }
        if i >= self.requests.len() {
            self.requests.push((BTreeMap::new(), false));
        }
        let i = i.min(self.requests.len() - 1);
        // Table view has a row for each: its first cell is entered.
        if i != self.req && self.view == View::Table {
            self.find_focus = Some(0);
        }
        self.req = i;
        (self.request, self.omit) = self.requests[self.req].clone();
        self.mark_request();
    }

    fn perform_find(&mut self) {
        self.perform_find_as(None);
    }

    /// Perform Find, recorded in the file's recent finds (FND-08 §2.2);
    /// `saved`: the saved find being run, which moves to the top.
    pub(crate) fn perform_find_as(&mut self, saved: Option<u32>) {
        if !self.commit_then(move |a| a.perform_find_as(saved)) {
            return;
        }
        let reqs = self.requests_now();
        // (A trigger of the find can go to another layout.)
        let to = self.layout_occurrence();
        if let Some(n) = self.find_combined(None) {
            self.remember_find(saved, to, &reqs, n);
        }
    }

    /// Records › Omit Record: removes the current record from the found set.
    fn omit_record(&mut self) {
        let Some(o) = self.occ() else { return };
        if !self.commit_then(Self::omit_record) {
            return;
        }
        let pos = *self.current.get(&o).unwrap_or(&0);
        let mut pos = pos;
        let _ = engine::omit(self.found(o), &mut pos, 1);
        self.current.insert(o, pos);
        self.unsort_empty(o);
    }

    /// FND-05 §2.2 (O23): an emptied found set is unsorted, as a script's.
    pub(crate) fn unsort_empty(&mut self, o: Occ) {
        if self.found(o).is_empty() {
            self.sorted.remove(&o);
        }
    }

    /// Records › Show Omitted Only: swaps the found set with its complement.
    fn show_omitted(&mut self) {
        let (Some(o), Some(t)) = (self.occ(), self.table()) else {
            return;
        };
        if !self.commit_then(Self::show_omitted) {
            return;
        }
        let f = self.found(o).clone();
        let Some(d) = self.doc.as_ref() else { return };
        let omitted = engine::show_omitted(&d.db, t, &f);
        self.found.insert(o, omitted);
        self.sorted.remove(&o);
        self.current.insert(o, 0);
    }

    /// View › Layout Mode: edits a copy of the current layout.
    fn enter_layout(&mut self) {
        if self.mode() != Mode::Layout && self.doc.is_some() && !self.may_edit_layout(self.layout) {
            return self.deny();
        }
        // Phone mode: no Layout mode (no room for the inspector).
        if self.phone
            || self.mode() == Mode::Layout
            || self.remote_refuses(tr("Layout Mode"))
            || !self.commit_then(Self::enter_layout)
            || !self.mode_exit(Self::enter_layout)
        {
            return;
        }
        let Some(d) = self.doc.as_ref() else { return };
        if self.layout >= d.layouts.len() {
            return;
        }
        let kept = self.edits.layout.take();
        let mut ds = design::Designer::new(d, self.layout).with_history(kept);
        // LAY-D6 R30: the front panels stay in front.
        ds.fronts.clone_from(&self.tabs);
        self.designer = Some(ds);
        if self.mode() == Mode::Find {
            self.drop_requests();
        }
        self.mode = Some(Mode::Layout);
    }

    /// Leaves the layout (exit, other layout, new layout): FileMaker asks
    /// whether to save the changes first.
    fn leave_layout(&mut self, then: design::Then) {
        let silent = prefs::get().flag(SAVE_LAYOUTS_SILENTLY);
        match (self.designer.as_mut(), self.doc.as_mut()) {
            // VIS-58's check box: saved without asking.
            (Some(ds), Some(d)) if ds.changed() && silent => {
                ds.apply(d);
                self.dirty = true;
                self.finish_layout(then);
            }
            (Some(ds), _) if ds.changed() => ds.ask = Some(then),
            _ => self.finish_layout(then),
        }
    }

    fn finish_layout(&mut self, then: design::Then) {
        // LAY-02 §2.9, LAY-D6 R30: Browse mode shows the default panels.
        self.tabs.clear();
        match then {
            design::Then::Exit | design::Then::Close => {
                self.edits.layout = self.designer.take().map(|ds| ds.into_history());
                self.mode = Some(Mode::Browse);
                if then == design::Then::Close {
                    self.close_window();
                } else if !self.leaves_to_close() {
                    self.back_to_browse();
                }
            }
            // APP-01 §2.3: the same layout and record; Preview at page 1.
            design::Then::Find | design::Then::Preview => {
                self.edits.layout = self.designer.take().map(|ds| ds.into_history());
                if then == design::Then::Find {
                    self.start_find();
                } else {
                    self.mode = Some(Mode::Preview);
                    self.page = 0;
                    self.fire(event::MODE_ENTER);
                }
            }
            design::Then::Switch(i) if !self.may_edit_layout(i) => self.deny(),
            design::Then::Switch(i) => {
                self.show_layout(i);
                self.designer = self.doc.as_ref().map(|d| design::Designer::new(d, i));
            }
            // The same layout, as it was last saved.
            design::Then::Revert => self.finish_layout(design::Then::Switch(self.layout)),
            // Layouts menu: written to the file (unsaved edits of the
            // current layout were saved or dropped by the question before).
            design::Then::Op(op) => {
                // The Report assistant's script is made with the layout,
                // or neither.
                if matches!(&op, design::LayoutOp::Report { def, .. } if def.script.is_some())
                    && !self.may_edit_scripts()
                {
                    return self.deny();
                }
                let Some(d) = self.doc.as_mut() else { return };
                // Layouts are made and deleted with « Tous modifiables »
                // (id 0: the set's choice for all of them), full access or not.
                d.db.access.elevated = d.db.layout_access(0) == fmp12::security::MODIFIABLE;
                let done = design::run_layout_op(d, self.layout, &op);
                d.db.access.elevated = false;
                match done {
                    Ok(i) => {
                        self.layout = i;
                        self.win.menu_set = None;
                        self.designer = Some(design::Designer::new(d, i));
                        self.dirty = true;
                        // LAY-12: the Report assistant's script joins the
                        // Scripts menu.
                        if let (Some(e), Ok(list)) =
                            (self.engine.as_mut(), fmp12::scripts::scripts(&d.file))
                            && list.len() != e.scripts.len()
                        {
                            e.scripts = list;
                            d.db.set_scripts(&e.scripts);
                            if !self.workspace.dirty {
                                self.workspace.scripts = e.scripts.clone();
                            }
                        }
                        // FileMaker Pro 26.0.1 shows a table at once, and
                        // asks for its columns.
                        if matches!(op, design::LayoutOp::Table { .. }) {
                            self.finish_layout(design::Then::Exit);
                            self.choose_columns();
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
    }

    /// Whether the menus are in the Mac's menu bar, not in the window.
    fn menus_above(&self) -> bool {
        #[cfg(target_os = "macos")]
        let above = mac::has_menus();
        #[cfg(not(target_os = "macos"))]
        let above = false;
        above
    }

    /// The menu bar; in phone mode one ☰ button with the menus inside. On a
    /// Mac nothing is drawn: the menus are above.
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        self.track_active_field(&ui.ctx().clone());
        if self.menus_above() {
            #[cfg(target_os = "macos")]
            self.mac_menus(ui);
        } else {
            egui::MenuBar::new().ui(ui, |ui| {
                if self.phone {
                    // ☰, drawn: egui's web fonts lack U+2630.
                    let r = ui.menu_button("     ", |ui| self.menus(ui)).response;
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Menu"));
                    let stroke = ui.style().interact(&r).fg_stroke;
                    let c = r.rect.center();
                    for dy in [-5.0, 0.0, 5.0] {
                        ui.painter().hline(c.x - 8.0..=c.x + 8.0, c.y + dy, stroke);
                    }
                } else {
                    self.menus(ui);
                }
            });
        }
        // Dialogs the menus open (also when the ☰ menu is closed).
        let ctx = ui.ctx().clone();
        self.copy_dialog(&ctx);
        self.customize_toolbar(&ctx);
    }

    /// The Script Workspace knows the ids scripts were given: the file's
    /// last one, and those of the scripts there are.
    fn note_script_ids(&mut self) {
        let last = (self.doc.as_ref()).and_then(|d| {
            fmstore::scripts::read_script_header(d.file.bytes())
                .ok()?
                .last_id
        });
        let all = self.engine.iter().flat_map(|e| &e.scripts).map(|s| s.id);
        self.workspace.note_id(all.chain(last).max().unwrap_or(0));
    }

    fn open_workspace(&mut self) {
        if self.engine.is_some() && !self.may_edit_scripts() {
            return self.deny();
        }
        self.note_script_ids();
        if let Some(e) = self.engine.as_ref() {
            self.workspace.show_scripts(&e.scripts);
        }
    }

    /// The Script Workspace on script `id` (the debugger's Edit Script).
    fn open_workspace_on(&mut self, id: u32) {
        self.open_workspace();
        if self.may_edit_scripts() {
            self.workspace.show_script(id);
        }
    }

    /// The window has the row `of` in sight ([`windows::Row`]), or drew
    /// none: gives the one it had.
    fn row_in_sight(
        &self,
        ctx: &egui::Context,
        of: Option<windows::RowOf>,
    ) -> Option<windows::RowOf> {
        let id = windows::body_scroll_id(self.wins.file, self.win.id).with("row");
        ctx.data_mut(|d| {
            let last = d.remove_temp(id);
            if let Some(of) = of {
                d.insert_temp(id, of);
            }
            last
        })
    }

    /// A click makes the row `of` the current one where it is, even cut by
    /// the window's edge. The row drawn in this frame was the one before.
    fn row_clicked(&self, ctx: &egui::Context, of: windows::RowOf) {
        self.row_in_sight(ctx, Some(of));
        let row = windows::Row {
            of,
            ..Default::default()
        };
        row.drawn(ctx);
    }

    /// The first field of the current layout's tab order, 0 without one.
    fn first_field(&self) -> Option<u64> {
        let l = self.doc.as_ref()?.layouts.get(self.layout)?;
        let field = |id: &&u64| l.objects.iter().any(|o| o.id == **id && o.kind == 1);
        Some(l.tab_order.iter().find(field).copied().unwrap_or(0))
    }

    /// Draws the current layout: form (current record), list (body part
    /// repeated per record) or table (one row per record).
    fn content(&mut self, ui: &mut egui::Ui) {
        if self.no_access() {
            return no_access_page(ui);
        }
        let (Some(o), Some(t)) = (self.occ(), self.table()) else {
            return;
        };
        // The tab order's first field; when it did not take the insertion
        // point (hidden, view only), the first drawn. A table goes by its
        // columns.
        let table = self.view == View::Table;
        let entry = match self.find_focus.take() {
            Some(0) if !table => self.first_field(),
            o => o,
        };
        ui.ctx().data_mut(|d| {
            if entry.is_some() || d.get_temp::<u64>(find_focus_id()).is_some() {
                d.insert_temp(find_focus_id(), entry.unwrap_or(0));
            }
        });
        let record = self.current_record();
        let found = self.found(o).clone();
        let pos = self.current.get(&o).copied().unwrap_or(0);
        let mode = self.mode();
        let view = self.view;
        // `$$` the last frame's calculations set are the file's.
        if let (Some(e), Some(d)) = (self.engine.as_mut(), self.doc.as_mut()) {
            e.take_globals(&mut d.db);
        }
        let globals = self
            .engine
            .as_ref()
            .map(|e| e.session.globals.clone())
            .unwrap_or_default();
        let sort = self.current_sort().to_vec();
        self.publish_made();
        // (Not the front window's, while one behind is drawn.)
        let edited = (edited_object(ui.ctx()).or_else(|| self.typed_in(ui.ctx())))
            .filter(|_| !self.edits.behind);
        let Some(doc) = self.doc.as_mut() else { return };
        // Layout calculations (hide, labels, portal filters) see `$$`.
        doc.db.windows.globals = globals.clone();
        doc.db.access.layout = doc.layouts.get(self.layout).map(|l| l.id);
        doc.related_cache.refresh(&doc.db);
        let Some(mut layout) = doc.layouts.get(self.layout).cloned() else {
            return;
        };
        // List view: a 3 pt margin on the left for the active record's
        // indicator (VIS-32).
        let margin = if view == View::List && mode == Mode::Browse {
            3.0
        } else {
            0.0
        };
        // LAY-06: autosizing, in Browse and Find mode; in List view across
        // only (v1.11 §2.6). What is drawn, clicked and edited below
        // follows the moved objects.
        let down = if view != View::Table && mode != Mode::Preview {
            let area = ui.clip_rect().size();
            let high = if view == View::Form { area.y } else { 0.0 };
            layout.resize((f64::from(area.x - margin), f64::from(high)))
        } else {
            Vec::new()
        };
        let layout = layout;
        if mode == Mode::Preview {
            let table = view == View::Table;
            let layout = if table {
                self.table_on_paper(t, &layout)
            } else {
                layout
            };
            let Some(doc) = self.doc.as_ref() else { return };
            self.pages = preview::draw(ui, doc, &layout, table, &found, &sort, self.page);
            self.page = self.page.min(self.pages.saturating_sub(1));
            return;
        }
        // With the style changes the layout holds.
        let theme = fmp12::theme::of_layout(&doc.db.themes, &layout).map(|t| t.into_owned());
        let looks: Vec<Look> = layout
            .objects
            .iter()
            .map(|o| {
                look::resolve(
                    theme.as_ref(),
                    &fmp12::theme::ObjectStyle::parse(&o.style_raw),
                )
            })
            .collect();
        let layout_look = look::resolve(
            theme.as_ref(),
            &fmp12::theme::ObjectStyle::of_layout(&layout),
        );
        if view == View::Table {
            self.table_view(ui, t, &layout, &found, &looks);
            return;
        }
        let (btop, bh) = layout
            .parts
            .iter()
            .find(|p| p.kind == 4)
            .map_or((0.0, 0.0), |p| (p.top, p.height));
        let list = view == View::List && mode == Mode::Browse;
        // LAY-12 §2.4: List view's body rows and sub-summary bands, from
        // `flow_top`; the flowed sub-summaries show only as bands.
        let sort_keys: &[SortedBy] = &sort;
        let found_set = engine::FoundSet {
            table: t,
            records: &found,
            sort: sort_keys,
        };
        let flow_kept = if list {
            let shown = doc.shown(t, &found, sort_keys);
            shown.flow(&doc.db, &layout)
        } else {
            std::rc::Rc::new((btop, Vec::new(), Vec::new()))
        };
        let (flow_top, flowed, flow) = (flow_kept.0, &flow_kept.1, &flow_kept.2);
        let part_h = |i: usize| layout.parts.get(i).map_or(0.0, |p| p.height);
        let body_y: Vec<f64> = flow
            .iter()
            .filter(|e| layout.parts.get(e.0).is_some_and(|p| p.kind == 4))
            .map(|e| e.2)
            .collect();
        // What the rows and bands take below the body and the trailing
        // sub-summaries as designed, which they stand for.
        let below = flowed.iter().filter(|&&i| layout.parts[i].top > btop);
        let below: f64 = below.map(|&i| part_h(i)).sum();
        let flow_end = flow.last().map(|e| e.2 + part_h(e.0));
        let extra = flow_end.map_or(0.0, |end| end - (btop + bh + below));
        use fmp12::layouts::part::{BOTTOM_NAVIGATION, FOOTER, HEADER, TOP_NAVIGATION};
        use fmp12::layouts::part::{TITLE_FOOTER, TITLE_HEADER};
        // List view leaves out the title header and footer, which are for
        // the first page: what follows moves up (FileMaker Pro 26.0.1).
        let title =
            |p: &&fmp12::layouts::Part| list && matches!(p.kind, TITLE_HEADER | TITLE_FOOTER);
        let titles: Vec<_> = layout.parts.iter().filter(title).collect();
        let title_h = |p: &&fmp12::layouts::Part| p.height;
        let above: f64 = titles.iter().filter(|p| p.top < btop).map(title_h).sum();
        let height = layout
            .parts
            .iter()
            .map(|p| p.top + p.height)
            .fold(0.0, f64::max)
            + extra
            - titles.iter().map(title_h).sum::<f64>();
        let resp = ui.allocate_response(
            Vec2::new(layout.width as f32 + margin, height as f32),
            egui::Sense::hover(),
        );
        // Not cut at the layout's edges: its objects move beyond them.
        let painter = ui.painter().clone();
        let origin = resp.rect.min + Vec2::new(margin, -above as f32);
        // The journeys find the fields' boxes from it.
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::NULL.with("bc_browse_origin"), origin));
        // APP-10: the empty area's menu (the objects are drawn over it).
        let area = ui.interact(
            resp.rect,
            ui.scope_id().with("bc_record_area"),
            egui::Sense::click(),
        );
        menus::context::offer(&area, || match mode {
            Mode::Browse => Some(menus::context::Target::Record),
            Mode::Find => Some(menus::context::Target::Request),
            _ => None,
        });
        // A click on the layout outside every object (drawn over it)
        // leaves the field and commits the record, as in FileMaker.
        let background_click = area.clicked() && mode == Mode::Browse;
        // Find mode keeps the layout's colours (VIS-09).
        let bg = layout_look.background.unwrap_or(Color32::WHITE);
        painter.rect_filled(resp.rect, 0.0, bg);
        // Beyond the layout's width: FileMaker's grey; the navigation
        // parts span the window (VIS-01 §5).
        let window = ui.clip_rect();
        let beyond = resp.rect.right()..=window.right().max(resp.rect.right());
        let live = matches!(mode, Mode::Browse | Mode::Find);
        if live && view != View::Table {
            ui.painter().rect_filled(
                Rect::from_x_y_ranges(beyond.clone(), resp.rect.y_range()),
                0.0,
                chrome::rgb(0xE6E6E6),
            );
        }
        // Parts below the body move down by the extra list rows.
        let shift = |y: f64| if y >= btop + bh { y + extra } else { y };
        // The navigation parts stay at the window's top and bottom while
        // the rest scrolls, and in List view the header and the footer
        // beside them (Claris, "Layout part types": at the top and at the
        // bottom of every screen): each one's (top, bottom, offset).
        let mut pins: Vec<(f64, f64, f32)> = Vec::new();
        // Everything else is cut at the pinned parts' edges.
        let mut free = window;
        let stays = |p: &fmp12::layouts::Part, navigation, beside| {
            live && (p.kind == navigation || list && p.kind == beside)
        };
        for p in &layout.parts {
            if stays(p, TOP_NAVIGATION, HEADER) {
                let y = origin.y + shift(p.top) as f32;
                let dy = (free.top() - y).max(0.0);
                free.min.y = y + dy + p.height as f32;
                pins.push((p.top, p.top + p.height, dy));
            }
        }
        for p in layout.parts.iter().rev() {
            if stays(p, BOTTOM_NAVIGATION, FOOTER) {
                let b = origin.y + shift(p.top + p.height) as f32;
                let dy = free.bottom() - b;
                free.max.y -= p.height as f32;
                pins.push((p.top, p.top + p.height, dy));
            }
        }
        let pin = |y: f64| pins.iter().find(|x| y >= x.0 && y < x.1).map(|x| x.2);
        let full = painter.with_clip_rect(window);
        let painter = painter.with_clip_rect(free);
        for (pi, p) in layout.parts.iter().enumerate() {
            if flowed.contains(&pi) || title(&p) {
                continue;
            }
            let pinned = pin(p.top);
            let (painter, dy) = match pinned {
                Some(dy) => (&full, dy),
                None => (&painter, 0.0),
            };
            if live {
                let pl = look::resolve(
                    theme.as_ref(),
                    &fmp12::theme::ObjectStyle::parse(&p.style_raw),
                );
                // A pinned part hides what scrolls under it.
                let gradient = pl.fx.gradient.is_some().then_some(Color32::TRANSPARENT);
                let (top, bottom) = if p.kind == 4 {
                    (p.top.min(flow_top), flow_end.unwrap_or(p.top + p.height))
                } else {
                    (shift(p.top), shift(p.top + p.height))
                };
                let r = Rect::from_min_max(
                    origin + Vec2::new(0.0, top as f32 + dy),
                    origin + Vec2::new(layout.width as f32, bottom as f32 + dy),
                );
                if let Some(c) = pl.background.or(pinned.map(|_| bg)).or(gradient) {
                    painter.rect_filled(r, 0.0, c);
                    pl.paint_under(painter, r, false);
                    let navigation = matches!(p.kind, TOP_NAVIGATION | BOTTOM_NAVIGATION);
                    if pinned.is_some() && navigation && pl.background.is_some() {
                        let r = Rect::from_x_y_ranges(beyond.clone(), r.y_range());
                        ui.painter().rect_filled(r, 0.0, c);
                    }
                }
                // (List view: around each body, below.)
                if p.kind != 4 || !list {
                    pl.paint_part_borders(painter, r);
                }
            }
            let y = origin.y + shift(p.top + p.height) as f32 + dy;
            painter.line_segment(
                [
                    Pos2::new(origin.x, y),
                    Pos2::new(origin.x + layout.width as f32, y),
                ],
                Stroke::new(0.5, Color32::from_gray(210)),
            );
        }
        // Only the rows in sight are drawn, with some around them: what
        // overflows its row (turned objects), the next row a Tab enters.
        let near = {
            let sizes = layout.objects.iter().map(|o| layout.absolute(o));
            let over = sizes
                .map(|b| (b.right - b.left).max(b.bottom - b.top))
                .fold(bh, f64::max)
                + bh;
            let y = |y: f32| f64::from(y - origin.y);
            let a = flow.partition_point(|e| e.2 + part_h(e.0) < y(free.top()) - over);
            let b = flow.partition_point(|e| e.2 <= y(free.bottom()) + over);
            a..b.max(a)
        };
        // The sub-summary bands' backgrounds.
        let bands = flow[near.clone()].iter();
        for &(pi, _, y) in bands.filter(|e| flowed.contains(&e.0)) {
            let p = &layout.parts[pi];
            let pl = look::resolve(
                theme.as_ref(),
                &fmp12::theme::ObjectStyle::parse(&p.style_raw),
            );
            let r = Rect::from_min_size(
                origin + Vec2::new(0.0, y as f32),
                Vec2::new(layout.width as f32, p.height as f32),
            );
            painter.rect_filled(r, 0.0, pl.background.unwrap_or(bg));
            pl.paint_under(&painter, r, false);
        }
        // List view: the current record's band highlighted, with
        // FileMaker's dark bar on its left; a click selects a record.
        let mut clicked_row = None;
        let mut pressed = None;
        if list && bh > 0.0 && !body_y.is_empty() {
            let band = |i: usize| {
                Rect::from_min_size(
                    origin + Vec2::new(0.0, body_y[i.min(body_y.len() - 1)] as f32),
                    Vec2::new(layout.width as f32, bh as f32),
                )
            };
            let cur = band(pos);
            if let Some(&rec) = found.get(pos) {
                let row = windows::Row {
                    of: (self.layout, view, rec, pos),
                    y: [cur.top(), cur.bottom()].map(|y| y - resp.rect.top()),
                    covered: [free.top() - window.top(), window.bottom() - free.bottom()],
                };
                row.drawn(ui.ctx());
            }
            painter.rect_filled(cur, 0.0, chrome::rgb(0xEBF2F9));
            // Layout Setup › "Show current record indicator in List view":
            // a black bar filling the left margin.
            let bar = Rect::from_min_size(
                cur.min - Vec2::new(margin, 0.0),
                Vec2::new(margin, cur.height()),
            );
            if layout_setup::record_indicator(&layout) {
                painter.rect_filled(bar, 0.0, Color32::BLACK);
            }
            chrome::region(ui, bar.intersect(window), tr("Left margin"));
            if let Some(g) =
                ui.input(|i| i.pointer.press_origin().filter(|_| i.pointer.any_pressed()))
                && ui.ctx().layer_id_at(g) == Some(ui.layer_id())
                && let p = phone::to_global(ui).inverse() * g
                && (resp.rect.contains(p)
                    // The row's objects moved by their anchors go beyond it.
                    || layout.objects.iter().any(|o| {
                        let b = layout.absolute(o);
                        let x = f64::from(p.x - origin.x);
                        let in_body = (btop..btop + bh).contains(&b.top);
                        in_body && x >= layout.width && (b.left..b.right).contains(&x)
                    }))
                && free.contains(p)
                // Not through the open popover, over other rows, nor the box
                // of the field being edited.
                && !(self.objs.popover.and(self.objs.popover_box)).is_some_and(|r| r.contains(p))
                && !self.objs.grown.is_some_and(|r| r.contains(p))
            {
                let y = (p.y - origin.y) as f64;
                clicked_row = body_y.iter().position(|t| y >= *t && y < t + bh);
                pressed = clicked_row.and_then(|i| Some((i, *found.get(i)?)));
            }
        }
        // The bodies' and the bands' borders, over the highlight.
        for &(pi, _, y) in &flow[near.clone()] {
            let p = &layout.parts[pi];
            let style = fmp12::theme::ObjectStyle::parse(&p.style_raw);
            let r = Rect::from_min_size(
                origin + Vec2::new(0.0, y as f32),
                Vec2::new(layout.width as f32, p.height as f32),
            );
            look::resolve(theme.as_ref(), &style).paint_part_borders(&painter, r);
        }
        let layout_to = (layout.table_occurrence & 0xFFF) as u32;
        // The active record: the one being edited or with a field entered.
        let active = self
            .editing
            .or_else(|| {
                toolbar::last_focus(ui.ctx())
                    .filter(|f| ui.memory(|m| m.has_focus(f.id)))
                    .and_then(|f| f.record)
                    .map(|r| (r.0, r.1))
            })
            .filter(|a| a.0 == t)
            .map(|a| a.1);
        // The rows drawn: the current record's and the active one's too,
        // wherever they are (egui takes the focus from an editor not shown).
        let drawn_rows: Vec<(usize, usize, f64)> = {
            let kept = |r: Option<usize>| {
                let i = r.and_then(|r| found.iter().position(|x| *x == r))?;
                let k = flow.partition_point(|e| e.1 < i);
                let body = |e: &(usize, usize, f64)| layout.parts[e.0].kind == 4;
                let k = k + flow[k..].iter().position(body)?;
                (!near.contains(&k)).then_some(flow[k])
            };
            let (cur, act) = (kept(record), kept(active.filter(|a| Some(*a) != record)));
            let mut v: Vec<_> = flow[near.clone()]
                .iter()
                .copied()
                .chain(cur)
                .chain(act)
                .collect();
            v.sort_by_key(|e| e.1);
            v
        };
        let drafts = std::cell::RefCell::new(std::mem::take(&mut self.m8.drafts));
        let row_ctx = |rec: Option<usize>| {
            let (frames, plain) = if mode == Mode::Browse {
                let list = view == View::List;
                layout_setup::field_marks(layout.usual_options(), list, rec, active, record)
            } else {
                (false, false)
            };
            DrawCtx {
                table: t,
                mode,
                frames,
                plain,
                record: rec,
                at: (t, layout_to, rec),
                current: rec == record,
                globals: &globals,
                drafts: &drafts,
                layout_to,
                found: found_set,
                sort: sort_keys,
                over: SumOver::Record,
                cell: false,
                grow: None,
            }
        };
        let by_id: BTreeMap<u64, usize> = layout
            .objects
            .iter()
            .enumerate()
            .map(|(i, o)| (o.id, i))
            .collect();
        let ancestors = |o: &fmp12::layouts::LayoutObject| {
            let mut v = Vec::new();
            let mut p = o.parent;
            while let Some(id) = p {
                let Some(&i) = by_id.get(&id) else { break };
                v.push(&layout.objects[i]);
                p = layout.objects[i].parent;
            }
            v
        };
        // Front panel of each tab control: the user's choice (a panel it
        // still has), else field 6, else the first panel.
        let front = |tc: &fmp12::layouts::LayoutObject, tabs: &BTreeMap<u64, u64>| {
            let has =
                |p: &u64| (by_id.get(p)).is_some_and(|&i| layout.objects[i].parent == Some(tc.id));
            let chosen = tabs.get(&tc.id).copied().filter(has);
            chosen.or(tc.active_child).or_else(|| {
                layout
                    .objects
                    .iter()
                    .find(|x| x.parent == Some(tc.id) && x.kind == 12)
                    .map(|x| x.id)
            })
        };
        // In a panel that is not the front one.
        let behind = |o: &fmp12::layouts::LayoutObject, tabs: &BTreeMap<u64, u64>| {
            ancestors(o).iter().any(|a| {
                a.kind == 12
                    && a.parent
                        .and_then(|tc| by_id.get(&tc))
                        .is_some_and(|&i| front(&layout.objects[i], tabs) != Some(a.id))
            })
        };
        let mut clicked_tab = None;
        let mut spoken: Vec<accessibility::Spoken> = Vec::new();
        // Portal rows drawn: (occurrence, table, record id).
        let mut rows_shown: Vec<(u32, u32, u32, u64)> = Vec::new();
        // A field of the layout's own record entered: no portal row is active.
        if toolbar::last_focus(ui.ctx())
            .filter(|f| ui.memory(|m| m.has_focus(f.id)))
            .and_then(|f| f.record)
            .is_some_and(|f| f.0 == t)
        {
            self.m8.portal_row = None;
        }
        let tabs_before = self.tabs.clone();
        let browse = mode == Mode::Browse;
        let mut tabbed = false;
        let leave = controls::leaving(ui.ctx());
        if browse {
            let oc = objects::context(t, layout_to, record, Some(found_set));
            let (tabs, open) = (&self.tabs, self.objs.popover);
            tabbed = objects::tab_navigation(ui, &layout, &mut self.objs, leave, |o| {
                use fmstore::layouts::FieldEntry;
                print::objects::hidden(&doc.db, o, oc)
                    || behind(o, tabs)
                    || objects::popover_of(&layout, o).is_some_and(|p| open != Some(p))
                    || o.button.is_some()
                    || FieldEntry::of(o.field_flags, false) == FieldEntry::ViewOnly
                    || !tab_stop(doc, o, ancestors(o), (t, layout_to, record), &found)
            });
        }
        // LAY-15 §2.4: a value picked in a list goes to the next field of the
        // request, in the tab order.
        if mode == Mode::Find && leave.is_some() {
            use fmstore::layouts::FieldEntry;
            self.objs.focus = focused_object(ui.ctx());
            let oc = objects::context(t, layout_to, None, None);
            let (tabs, open) = (&self.tabs, self.objs.popover);
            tabbed = objects::tab_navigation(ui, &layout, &mut self.objs, leave, |o| {
                // ponytail: checkbox and radio button sets are passed, they
                // take no focus asked for in Find mode.
                let set = matches!(o.display, 3 | 4) && o.value_list.is_some();
                set || behind(o, tabs)
                    || objects::popover_of(&layout, o).is_some_and(|p| open != Some(p))
                    || FieldEntry::of(o.field_flags, true) == FieldEntry::ViewOnly
                    || objects::hidden_in_find(&doc.db, &layout, o, oc)
            });
            self.objs.left = None;
            if let Some(o) = self.objs.focus.filter(|_| tabbed) {
                ui.data_mut(|d| d.insert_temp(find_focus_id(), o));
            }
        }
        // The object list runs front to back: paint it in reverse (the open
        // popover last). A portal queues its objects once per row, right
        // after itself, through the same steps.
        let order = objects::paint_order(&layout, &self.objs);
        // The flowed sub-summary `top` is in.
        let band = |top: f64| {
            flowed.iter().copied().find(|&i| {
                let p = &layout.parts[i];
                top >= p.top && top < p.top + p.height
            })
        };
        // Where an object was drawn, before autosizing: its part is there.
        let home = |o: &fmp12::layouts::LayoutObject| {
            let outer = ancestors(o).last().map_or(o.id, |a| a.id);
            let down = by_id.get(&outer).and_then(|&i| down.get(i));
            layout.absolute(o).top - down.unwrap_or(&0.0)
        };
        // What a summary field of object `o` summarises, by the part it is
        // in. (A popover is in none.)
        let sum_over = |o: &fmp12::layouts::LayoutObject| {
            if objects::popover_of(&layout, o).is_some() {
                return SumOver::Record;
            }
            let top = home(o);
            if let Some(i) = band(top) {
                let by = layout.parts[i].break_field;
                let level = by.and_then(|b| sort_keys.iter().position(|k| k.is(b.0, b.1)));
                return level.map_or(SumOver::Record, SumOver::Group);
            }
            use fmp12::layouts::part::*;
            let fixed = |p: &fmp12::layouts::Part| {
                let whole = [HEADER, TITLE_HEADER, FOOTER, TITLE_FOOTER];
                let whole = whole.contains(&p.kind)
                    || [LEADING_GRAND_SUMMARY, TRAILING_GRAND_SUMMARY].contains(&p.kind);
                whole && top >= p.top && top < p.top + p.height
            };
            match layout.parts.iter().any(fixed) {
                true => SumOver::Found,
                false => SumOver::Record,
            }
        };
        // The field being edited, which stays shown until it is left.
        let held = edited.filter(|_| browse).map(|f| {
            let o = by_id.get(&f.0).map(|&i| &layout.objects[i]);
            let chain = o.into_iter().chain(o.map(ancestors).unwrap_or_default());
            Held {
                row: f.1,
                chain: chain.map(|x| (x.id, x.kind)).collect(),
            }
        });
        let mut queue: std::collections::VecDeque<(usize, Option<PortalRow>)> =
            order.iter().map(|&i| (i, None)).collect();
        // The field being edited, when its box grows with its lines: drawn
        // last, over the objects below it, but under an open popover that
        // it isn't in.
        let tall = lines::height(ui.ctx());
        let pop = self.objs.popover.is_some();
        let pops = |x: &(usize, Option<PortalRow>)| {
            pop && objects::popover_of(&layout, &layout.objects[x.0]).is_some()
        };
        let mut last = None;
        self.objs.grown = None;
        loop {
            let under = last.as_ref().is_some_and(|x| !pops(x)) && queue.front().is_some_and(pops);
            let next = if under { None } else { queue.pop_front() };
            let late = next.is_none();
            let Some((i, prow)) = next.or_else(|| last.take()) else {
                break;
            };
            let (o, lk) = (&layout.objects[i], &looks[i]);
            let anc = ancestors(o);
            // Hidden behind another tab, or drawn by its portal.
            let hidden = behind(o, &self.tabs);
            // Panels are drawn by their tab control; portal rows by their portal.
            if hidden || o.kind == 12 || prow.is_none() && anc.iter().any(|a| a.kind == 9) {
                continue;
            }
            let ab = layout.absolute(o);
            let home = home(o);
            let pinned = pin(home);
            // APP-09 v1.3 §2.7: the open popover and its contents, over
            // everything, once, beside the button that opened it. `inner`:
            // a row's object of a portal in the popover, placed by it.
            let over = (self.objs.popover)
                .filter(|p| objects::popover_of(&layout, o) == Some(*p))
                .and_then(|p| by_id.get(&p))
                .map(|&i| &layout.objects[i]);
            let within = |p: &&fmp12::layouts::Part| (p.top..p.top + p.height).contains(&home);
            if over.is_none() && titles.iter().any(within) {
                continue;
            }
            let holder = anc.iter().find(|a| matches!(a.kind, 9 | 15));
            let inner = prow.is_some() && o.kind != 15 && holder.is_some_and(|a| a.kind == 9);
            let mut at = Vec2::ZERO;
            let mut placed = None;
            if let Some(p) = over {
                let Some(b) = self.objs.opener else {
                    continue;
                };
                // Its own portal's rows: the opener's only.
                if !inner && prow.is_some_and(|w| (w.outer, w.rec) != b.at) {
                    continue;
                }
                ui.set_clip_rect(window);
                if o.id == p.id {
                    placed = self.objs.place_popover(ui, o, window);
                }
                let Some((to, clip)) = self.objs.popover_inside(p, window) else {
                    continue;
                };
                let pb = layout.absolute(p);
                at = to - origin.to_vec2() - Vec2::new(pb.left as f32, pb.top as f32);
                if placed.is_none() {
                    ui.set_clip_rect(clip);
                }
            } else {
                // A pinned part's objects are not cut by its own edges.
                ui.set_clip_rect(if pinned.is_some() { window } else { free });
            }
            let in_body = home >= btop && home < btop + bh;
            // In List view an object of the body or of a flowed
            // sub-summary is drawn in each of its part's rows.
            let in_flow = band(ab.top);
            let sum = sum_over(o);
            let instances: Vec<(f64, Option<usize>)> = if over.is_some() && !inner {
                let b = self.objs.opener.map(|b| b.at);
                let rec = prow.map_or(b.and_then(|b| b.0), |w| w.rec);
                vec![(f64::from(at.y), rec)]
            } else if let Some(w) = prow {
                vec![(w.dy, w.rec)]
            } else if list && (in_body || in_flow.is_some()) {
                let (part, top) = match in_flow {
                    Some(i) => (i, layout.parts[i].top),
                    None => (usize::MAX, btop),
                };
                drawn_rows
                    .iter()
                    .filter(|e| e.0 == part || part == usize::MAX && layout.parts[e.0].kind == 4)
                    .map(|e| (e.2 - top, found.get(e.1).copied()))
                    .collect()
            } else if in_body {
                vec![(0.0, record)]
            } else {
                let dy = pinned.unwrap_or(0.0) as f64;
                vec![(shift(home) - home + dy, record)]
            };
            // A portal row's object: its calculations in the row's record.
            let (ct, cto) = prow.map_or((t, layout_to), |w| (w.table, w.to));
            let dx = match prow {
                Some(w) if over.is_none() || inner => w.dx,
                _ => at.x,
            };
            let painter = match (over, pinned) {
                (Some(_), _) => ui.painter(),
                (None, Some(_)) => &full,
                (None, None) => &painter,
            };
            // LAY-06: cut at the layout's edges, as far as its anchors move
            // the object; a portal row's object, by its portal.
            let mut cut = resp.rect;
            cut.max.y += pinned.unwrap_or(0.0).max(0.0);
            if (ab.right > layout.width || ab.bottom > height - extra)
                && let Some(l) = doc.layouts.get(self.layout)
                && let Some(was) = l.objects.get(i).map(|o| l.absolute(o))
            {
                cut.max.x += (ab.right - was.right) as f32;
                cut.max.y += (ab.bottom - was.bottom) as f32;
            }
            if late {
                cut.max.y = cut.max.y.max(window.bottom());
            }
            let clip = match prow {
                Some(w) => (over.is_none() || inner).then_some(w.clip),
                None => over.is_none().then_some(cut),
            };
            // How far down the box of a field being edited may go: to the
            // end of its portal, or to the window's or the layout's.
            let end = match clip {
                Some(c) if prow.is_none() => c.bottom().max(window.bottom()),
                Some(c) => c.bottom(),
                None => ui.clip_rect().bottom(),
            };
            let painter = clip.map_or_else(|| painter.clone(), |c| painter.with_clip_rect(c));
            // §2.7 (B26): a popover button beyond the layout's width, as
            // designed, is not shown.
            if o.kind == 14
                && let Some(l) = doc.layouts.get(self.layout)
                && (l.objects.get(i)).is_some_and(|o| l.absolute(o).left >= l.width)
            {
                continue;
            }
            for (dy, rec) in instances {
                let r = Rect::from_min_max(
                    origin + Vec2::new(ab.left as f32 + dx, (ab.top + dy) as f32),
                    origin + Vec2::new(ab.right as f32 + dx, (ab.bottom + dy) as f32),
                );
                let mut r = placed.unwrap_or(r);
                // The layout's record (a portal row's record is `rec`).
                let lrec = prow.map_or(rec, |w| w.outer);
                let mut grow = None;
                if browse && lines::grows(o) {
                    let at = (ct, cto, prow.map_or(rec, |w| w.rec));
                    let rep = o.field.map_or(1, |f| (f.2 as u32).max(1));
                    let row = row_key(lrec, layout_to, at);
                    let id = field_id(ui.scope_id(), o.id, row, rep);
                    let high = tall.filter(|x| x.0 == id).map_or(0.0, |x| x.1);
                    let most = (end - r.bottom()).max(0.0);
                    let more = (high - r.height()).clamp(0.0, most);
                    if (more > 0.0) != late {
                        last = last.or((more > 0.0).then_some((i, prow)));
                        continue;
                    }
                    let own = r;
                    r.max.y += more;
                    if late {
                        self.objs.grown = Some(r.with_min_y(own.bottom()));
                    }
                    let below = most - more;
                    grow = Some(lines::Grow { more, below });
                }
                // (In Find mode no record is behind the request.)
                let outer = lrec.filter(|_| browse);
                doc.db.windows.drawn.set((layout_to, outer), (cto, rec));
                let row_ctx = |rec| DrawCtx {
                    at: (ct, cto, prow.map_or(rec, |w| w.rec)),
                    over: sum,
                    ..row_ctx(rec)
                };
                let owner = |doc: &Doc| owner_of(doc, o, ct, cto, prow.map_or(rec, |w| w.rec));
                let seen = (cto == layout_to).then_some(found_set);
                let oc = objects::context(ct, cto, rec, seen);
                let find = mode == Mode::Find;
                // The conditions' context: in Find mode no record is
                // behind the request (LAY-05 v1.2).
                let cc = match find {
                    true => objects::context(ct, cto, None, None),
                    false => oc,
                };
                let skip = if browse {
                    let row = row_key(lrec, layout_to, (ct, cto, prow.map_or(rec, |w| w.rec)));
                    let stays = |x: &fmp12::layouts::LayoutObject| {
                        held.as_ref().is_some_and(|h| h.holds(x, lrec, row))
                    };
                    objects::skipped(doc, &layout, o, &self.objs, &self.tabs, oc, stays)
                } else {
                    o.kind == fmp12::layouts::kind::SLIDE_PANEL
                        || objects::popover_of(&layout, o)
                            .is_some_and(|p| self.objs.popover != Some(p))
                        || find && objects::hidden_in_find(&doc.db, &layout, o, cc)
                };
                if skip {
                    continue;
                }
                // LAY-06 v1.7: a rotated object is drawn turned, text
                // included. v1.8 (V30): a field turned by quarters takes
                // clicks in its rotated rectangle; while it is edited it is
                // drawn unrotated at that rectangle's top-left, the
                // rectangle outlined in dots.
                let rotated = r;
                let turned = (browse && prow.is_none())
                    .then(|| turned_field(ui, doc, &row_ctx(rec), o, r))
                    .flatten();
                let editing = turned
                    .as_ref()
                    .is_some_and(|(ids, ..)| ids.iter().any(|id| ui.memory(|m| m.has_focus(*id))));
                let (r, _turn) = match &turned {
                    Some((_, _, size)) if editing => {
                        let (a, b, c, d) = (
                            r.left_top(),
                            r.right_top(),
                            r.right_bottom(),
                            r.left_bottom(),
                        );
                        let dots = Stroke::new(1.0, Color32::from_gray(90));
                        painter.extend(egui::Shape::dotted_line(
                            &[a, b, c, d, a],
                            dots.color,
                            3.0,
                            0.5,
                        ));
                        (Rect::from_min_size(r.min, *size), None)
                    }
                    _ => display::Turn::start(&painter, o, r),
                };
                // LAY-04 v1.2 §2.6: the object's own hover, pressed and
                // focus rules (a button's from its theme and style too).
                let state = browse
                    .then(|| object_state(ui, doc, theme.as_ref(), &row_ctx(lrec), o, r))
                    .flatten();
                // LAY-05 v1.2 §2.5: conditional formatting applies in
                // Find mode too, `Self` being the typed request; it stays
                // on in the state (its rules are the object's own normal
                // ones, over the theme's and style's state rules).
                let cond_look;
                let lk = if (browse || find) && !o.conditions.is_empty() {
                    let v = if find {
                        objects::request_value(&doc.db, o, layout_to, &self.request)
                    } else {
                        objects::object_value(doc, o, owner(doc), &row_ctx(lrec))
                    };
                    let s = state.as_ref().map_or(fmp12::theme::NORMAL, |s| s.0);
                    cond_look = objects::conditional_look(doc, theme.as_ref(), o, &v, cc, s);
                    &cond_look
                } else if let Some((s, style)) = &state {
                    cond_look = look::resolve_in(theme.as_ref(), style, *s);
                    &cond_look
                } else {
                    lk
                };
                if (browse || find) && accessibility::speaks(o) {
                    spoken.push(accessibility::Spoken {
                        o,
                        rect: r,
                        calc: (ct, cto, rec),
                        outer: (t, layout_to, lrec),
                        owner: owner(doc),
                        widget: None,
                    });
                }
                match o.kind {
                    // Popovers, slide controls, web viewers, charts and
                    // buttons: the app's own painting (not in LAY-08's
                    // display list yet).
                    14 => {
                        // Under the navigation part, and the body's top for
                        // a button in the body.
                        let mut top = if pinned.is_some() { window } else { free }.top();
                        if in_body || in_flow.is_some() {
                            top = top.max(origin.y + btop.min(flow_top) as f32);
                        }
                        let at = ((lrec, rec), lrec == record, top);
                        objects::popover_button(ui, &painter, doc, o, lk, r, &mut self.objs, oc, at)
                    }
                    15 => objects::popover(ui, &painter, doc, o, lk, r, &self.objs, oc),
                    16 => objects::slide_control(ui, &painter, &layout, o, lk, r, &mut self.tabs),
                    13 if objects::web_viewer(
                        ui,
                        &painter,
                        doc,
                        o,
                        lk,
                        r,
                        &mut self.objs,
                        oc,
                        (browse
                            || mode == Mode::Find
                                && o.external
                                    .is_some_and(|e| e.1 & fmp12::layouts::web::FIND_MODE != 0))
                        .then(|| {
                            // The layout's record and the row's own; in Find
                            // mode the request.
                            let id = |t, r: Option<usize>| {
                                let r = doc.db.table(t)?.records.get(r.filter(|_| browse)?)?;
                                Some(r.id)
                            };
                            (layout.id, o.id, [id(t, lrec), id(ct, rec)])
                        }),
                    ) => {}
                    // Tab control: one clickable tab per panel. The app's own
                    // painting: tab panels are not in LAY-08's display list.
                    11 => {
                        lk.paint_box(&painter, r);
                        let active = front(o, &self.tabs);
                        for (p, left, w) in print::objects::tabs(&layout, o) {
                            let label = p.text.as_deref().unwrap_or_default();
                            let tab = Rect::from_min_size(
                                egui::pos2(r.left() + left as f32, r.top()),
                                Vec2::new(w as f32, print::objects::TAB_HEIGHT as f32),
                            );
                            let on = active == Some(p.id);
                            let grays = print::objects::tab_grays(on);
                            let [fill, edge, ink] = grays.map(Color32::from_gray);
                            painter.rect_filled(tab, 0.0, fill);
                            painter.rect_stroke(
                                tab,
                                0.0,
                                Stroke::new(1.0, edge),
                                StrokeKind::Inside,
                            );
                            painter.text(
                                tab.center(),
                                egui::Align2::CENTER_CENTER,
                                label,
                                lk.font(),
                                ink,
                            );
                            let id = ui.scope_id().with(("tab", o.id, p.id));
                            let hit = ui.interact(tab, id, egui::Sense::click());
                            // Named (screen readers, UI tests), as FileMaker's tabs.
                            hit.widget_info(|| {
                                egui::WidgetInfo::selected(egui::Role::Tab, true, on, label)
                            });
                            if hit.clicked() {
                                clicked_tab = Some((o.id, p.id));
                            }
                        }
                    }
                    // Portal (LAY-08 §2.6): its box and row bands from the
                    // display list, then one row per related record.
                    9 => {
                        use fmp12::layouts::portal_flags as pf;
                        chrome::object_node(ui, doc, o, lk, r);
                        display::draw(&painter, o, lk, r, None, true);
                        let Some((pto, nrows, first)) = o.portal else {
                            continue;
                        };
                        let pto = (pto & 0xFFF) as u32;
                        let Some(ptable) = doc.db.table_of(pto).map(|x| x.id) else {
                            continue;
                        };
                        let related = match (mode, rec) {
                            (Mode::Browse, Some(rr)) => {
                                portal_rows(doc, o, layout_to, rr, pto, &found)
                            }
                            _ => Vec::new(),
                        };
                        let mut nrows = nrows.max(1) as usize;
                        // Equal rows inside the border, as high as designed:
                        // a portal grown by its anchors shows more whole
                        // rows (LAY-06 v1.11 §2.6).
                        let [bt, br, bb, bl] = lk.insets().map(f64::from);
                        let inner = |o: &fmp12::layouts::LayoutObject| {
                            o.bounds.bottom - o.bounds.top - bt - bb
                        };
                        let designed = doc.layouts.get(self.layout);
                        let designed = designed.and_then(|l| l.objects.get(i)).unwrap_or(o);
                        let row_h = inner(designed) / nrows as f64;
                        if inner(o) > inner(designed) && row_h > 0.0 {
                            nrows = (inner(o) / row_h + 1e-6) as usize;
                        }
                        let mut skip = first.saturating_sub(1) as usize;
                        let creates = rec
                            .filter(|_| mode == Mode::Browse)
                            .filter(|_| doc.db.creates_related(layout_to, pto).is_some());
                        // The rows scrolled past, up to the last one.
                        let row = if list { rec.unwrap_or(0) } else { 0 };
                        let key = (layout.id, o.id, row);
                        let all = related.len() + usize::from(creates.is_some());
                        let max = all.saturating_sub(skip + nrows) as f32;
                        let past = self.m8.portal_scroll.get(&key).copied();
                        let (mut past, wanted) = past
                            .filter(|p| p.0 == rec || o.portal_flags & pf::NO_RESET != 0)
                            .map_or((0.0, None), |p| (p.1.min(max), p.2));
                        // The field edited in it was left for this scroll,
                        // unless its entry was refused or a trigger kept it.
                        let refused = entry_refused(ui.ctx());
                        let focus = objects::focus_id();
                        let kept = refused || ui.data(|d| d.get_temp::<u64>(focus)).is_some();
                        if let Some(to) = wanted.filter(|_| !kept) {
                            past = to.min(max);
                        }
                        let mut wanted = None;
                        // By a distance: the first row shown can be cut.
                        skip += past as usize;
                        let cut = f64::from(past.fract());
                        let nshown = nrows + usize::from(cut > 0.0);
                        // The empty last row of a relationship that creates
                        // records: typing in it creates one.
                        let new_row = creates
                            .map(|_| related.len().saturating_sub(skip))
                            .filter(|n| *n < nshown);
                        // Windows' scroll column; the rows' fields are cut
                        // at its edge (VIS-01 §6).
                        let rows_right = chrome::portal_bar(&painter, o, r, br as f32);
                        // Without the scroll bar option the wheel scrolls
                        // the layout (FileMaker 26).
                        if mode == Mode::Browse && o.portal_flags & pf::SCROLL_BAR != 0 {
                            let by = portal_scrolled(ui, o.id, r, rows_right, row_h as f32, max);
                            let to = (past + by).clamp(0.0, max);
                            if to != past && !refused {
                                // The field being edited in it is left first,
                                // this frame; its row goes on the next.
                                if let Some(f) = toolbar::last_focus(ui.ctx())
                                    && ui.memory(|m| m.has_focus(f.id))
                                    && focused_object(ui.ctx())
                                        .and_then(|id| layout.objects.get(*by_id.get(&id)?))
                                        .is_some_and(|x| ancestors(x).iter().any(|a| a.id == o.id))
                                {
                                    ui.memory_mut(|m| m.surrender_focus(f.id));
                                    wanted = Some(to);
                                } else {
                                    past = to;
                                }
                                ui.ctx().request_repaint();
                            }
                        }
                        self.m8.portal_scroll.insert(key, (rec, past, wanted));
                        let painter = painter.with_clip_rect(Rect::from_x_y_ranges(
                            r.left()..=rows_right,
                            r.y_range(),
                        ));
                        let children: Vec<usize> = layout
                            .objects
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| c.parent == Some(o.id))
                            .map(|(i, _)| i)
                            .collect();
                        let inside: Vec<usize> = order
                            .iter()
                            .copied()
                            .filter(|&j| ancestors(&layout.objects[j]).iter().any(|a| a.id == o.id))
                            .collect();
                        let style = fmp12::theme::ObjectStyle::parse(&o.style_raw);
                        let mut jobs = Vec::new();
                        for row in 0..nshown {
                            let from_top = bt + (row as f64 - cut) * row_h;
                            let related_rec = related.get(skip + row).copied();
                            let rid = related_rec
                                .and_then(|x| Some(doc.db.table(ptable)?.records.get(x)?.id));
                            let active = mode == Mode::Browse
                                && rid.is_some_and(|id| {
                                    self.m8.portal_row == Some((pto, ptable, id, o.id))
                                });
                            let row_look =
                                look::portal_row(theme.as_ref(), &style, skip + row, active);
                            if let Some(l) = &row_look {
                                let y = r.top() + from_top as f32;
                                let band = Rect::from_x_y_ranges(
                                    r.left() + bl as f32..=rows_right,
                                    y..=y + row_h as f32,
                                );
                                let inside = Rect::from_x_y_ranges(
                                    band.x_range(),
                                    r.top() + bt as f32..=r.bottom() - bb as f32,
                                );
                                let p =
                                    painter.with_clip_rect(painter.clip_rect().intersect(inside));
                                l.paint_box(&p, band);
                            }
                            // Rows start inside the border, their objects too.
                            let y0 = r.top() + from_top as f32;
                            let child_rect = |c: &fmp12::layouts::LayoutObject| {
                                Rect::from_min_size(
                                    egui::pos2(
                                        r.left() + (bl + c.bounds.left) as f32,
                                        y0 + c.bounds.top as f32,
                                    ),
                                    Vec2::new(
                                        (c.bounds.right - c.bounds.left) as f32,
                                        (c.bounds.bottom - c.bounds.top) as f32,
                                    ),
                                )
                            };
                            // Find mode: the first row takes criteria.
                            let rr = match (related_rec, rec) {
                                (Some(rr), _) => Some(rr),
                                (None, _) if mode == Mode::Find && row == 0 => None,
                                (None, Some(from)) if new_row == Some(row) => {
                                    let clip = ui.clip_rect();
                                    ui.set_clip_rect(clip.intersect(painter.clip_rect()));
                                    // The layout's own fields: as in any row.
                                    let own = |j: usize| {
                                        layout.objects[j].field.is_some_and(|f| {
                                            let to = (f.0 & 0xFFF) as u32;
                                            doc.db.row_shows_layout(layout_to, pto, to)
                                        })
                                    };
                                    let own: Vec<usize> =
                                        inside.iter().copied().filter(|&j| own(j)).collect();
                                    for &ci in children.iter().filter(|j| !own.contains(j)) {
                                        let c = &layout.objects[ci];
                                        if accessibility::speaks(c) {
                                            let id = ("portal_new", o.id, c.id);
                                            spoken.push(accessibility::Spoken {
                                                o: c,
                                                rect: child_rect(c),
                                                calc: (ptable, pto, None),
                                                outer: (t, layout_to, rec),
                                                owner: Some((ptable, None)),
                                                widget: Some(ui.scope_id().with(id)),
                                            });
                                        }
                                        let made = new_portal_row(
                                            ui,
                                            doc,
                                            c,
                                            &looks[ci],
                                            child_rect(c),
                                            (o.id, layout_to, from, pto),
                                            related.is_empty(),
                                            &mut self.dirty,
                                        );
                                        match made {
                                            Some(true) => typed(ui.ctx(), ptable, &mut self.dirty),
                                            Some(false) => self.messages.push((
                                                String::new(),
                                                tr("This operation could not be completed because the target field is not modifiable.")
                                                    .to_string(),
                                            )),
                                            None => {}
                                        }
                                    }
                                    ui.set_clip_rect(clip);
                                    let id = (pto, ptable, 0, o.id);
                                    let w = PortalRow {
                                        dx: dx + bl as f32,
                                        dy: dy + from_top,
                                        table: ptable,
                                        to: pto,
                                        rec: None,
                                        outer: rec,
                                        id: Some(id),
                                        clip: painter.clip_rect(),
                                    };
                                    jobs.extend(own.iter().map(|&j| (j, Some(w))));
                                    // With the cursor in it, it is the active
                                    // row: Set Field makes a record, and does
                                    // not write in the first one.
                                    let key = row_key(rec, layout_to, (ptable, pto, None));
                                    let typing = children.iter().any(|&j| {
                                        let c = ("portal_new", o.id, layout.objects[j].id);
                                        ui.memory(|m| m.has_focus(ui.scope_id().with(c)))
                                    });
                                    if typing || focus_in_row(ui, &layout, &own, key).is_some() {
                                        self.m8.portal_row = Some(id);
                                        rows_shown.push(id);
                                    }
                                    continue;
                                }
                                (None, _) => continue,
                            };
                            // APP-07 §2.2: a click outside the row's fields selects it.
                            if let Some(id) = rid.filter(|_| mode == Mode::Browse) {
                                let band = Rect::from_min_size(
                                    egui::pos2(r.left(), y0),
                                    Vec2::new(r.width(), row_h as f32),
                                )
                                .intersect(r);
                                // A theme without row looks: BaseCraft's tint.
                                if active && row_look.is_none() {
                                    let tint = Color32::from_rgba_unmultiplied(0, 90, 180, 40);
                                    painter.rect_filled(band, 0.0, tint);
                                }
                                let sense = egui::Sense::click();
                                let key = ui.scope_id().with(("portal_row", o.id, id));
                                if ui.interact(band, key, sense).clicked() {
                                    ui.memory_mut(|m| {
                                        if let Some(f) = m.focused() {
                                            m.surrender_focus(f);
                                        }
                                    });
                                    self.m8.portal_row = Some((pto, ptable, id, o.id));
                                    self.m8.entered_row = None;
                                    // A master-detail row makes its record the current one.
                                    if pto == layout_to {
                                        clicked_row = found.iter().position(|&x| Some(x) == rr);
                                    }
                                }
                            }
                            // Every object inside the portal, in this row's
                            // record, after the row bands (a button wins
                            // over the band's click).
                            let w = PortalRow {
                                dx: dx + bl as f32,
                                dy: dy + from_top,
                                table: ptable,
                                to: pto,
                                rec: rr,
                                outer: rec,
                                id: rid.map(|id| (pto, ptable, id, o.id)),
                                clip: painter.clip_rect(),
                            };
                            jobs.extend(inside.iter().map(|&j| (j, Some(w))));
                            // The row whose field has the focus is the active
                            // one, in the portal holding that field: another
                            // may show the same record.
                            let id = rid;
                            let key = row_key(rec, layout_to, (ptable, pto, rr));
                            let focus = focus_in_row(ui, &layout, &inside, key);
                            if let Some(id) = id {
                                if let Some(f) = focus {
                                    self.m8.portal_row = Some((pto, ptable, id, o.id));
                                    // A master-detail row's field just entered
                                    // (not merely still focused, or record
                                    // navigation would be undone): its record
                                    // is the current one.
                                    let entered = f.id.with("entered");
                                    if pto == layout_to
                                        && ui.data_mut(|d| d.remove_temp::<bool>(entered)).is_some()
                                    {
                                        clicked_row = found.iter().position(|&x| Some(x) == rr);
                                    }
                                }
                                rows_shown.push((pto, ptable, id, o.id));
                            }
                        }
                        // An open popover of the rows: over everything.
                        let (last, jobs): (Vec<_>, Vec<_>) = jobs.into_iter().partition(|j| {
                            let p = objects::popover_of(&layout, &layout.objects[j.0]);
                            over.is_none() && p.is_some() && p == self.objs.popover
                        });
                        queue.extend(last);
                        for j in jobs.into_iter().rev() {
                            queue.push_front(j);
                        }
                    }
                    13 if prow.is_none() && {
                        let under =
                            |p: &&fmp12::layouts::Part| home >= p.top && home < p.top + p.height;
                        let part = (objects::popover_of(&layout, o).is_none())
                            .then(|| layout.parts.iter().find(under))
                            .flatten();
                        chart::draw(ui.ctx(), &painter, doc, &layout, o, r, found_set, rec, part)
                    } => {}
                    _ => {
                        let text = o
                            .label
                            .as_ref()
                            .map(|l| doc.db.eval_tokens(l, ct, cto, rec).to_text());
                        if let Some(step) = o.button.as_ref().filter(|_| mode == Mode::Browse) {
                            let id = ui.scope_id().with(("button", o.id, rec));
                            let b = ui.interact(r, id, egui::Sense::click());
                            // Screen readers (and UI tests) see it by its
                            // label, else its text, else its name.
                            let label = text.as_deref().or(o.text.as_deref());
                            let label = label.filter(|s| !s.is_empty()).unwrap_or(&o.name);
                            b.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::Button, true, label)
                            });
                            let cursor = if o.arrow_cursor {
                                egui::CursorIcon::Default
                            } else {
                                egui::CursorIcon::PointingHand
                            };
                            if b.on_hover_cursor(cursor).clicked() {
                                // A button in a portal row makes the row active.
                                if let Some(id) = prow.and_then(|w| w.id) {
                                    self.m8.portal_row = Some(id);
                                    if id.0 == layout_to {
                                        clicked_row = found.iter().position(|&x| Some(x) == rec);
                                    }
                                }
                                self.pending_step = Some(step.clone());
                            }
                        }
                        let icon =
                            o.kind == 10 && svg::button_icon(o, &[&doc.db.pictures]).is_some();
                        if o.label.is_some() && matches!(o.kind, 10 | 18) || icon {
                            // An icon button's label is its text when it
                            // has no label calculation.
                            let text = text.or_else(|| o.text.clone()).unwrap_or_default();
                            lk.paint_box(&painter, r);
                            objects::segment_highlight(&painter, &layout, o, r);
                            let w = (o.bounds.right - o.bounds.left) as f32;
                            let scale = if w > 0.0 { r.width() / w } else { 1.0 };
                            svg::paint_button(
                                &painter,
                                lk,
                                o,
                                &[&doc.db.pictures],
                                r,
                                scale,
                                &text,
                            );
                            continue;
                        }
                        if o.text
                            .as_ref()
                            .is_some_and(|x| x.contains("<<") || x.contains("{{"))
                            || !o.text_runs.is_empty()
                        {
                            let live = o.live_text();
                            let rank = std::cell::Cell::new(0);
                            let words = |s: &str| {
                                if !live {
                                    return s.to_string();
                                }
                                let set = (found_set, sort_keys, sum);
                                live_words(doc, &globals, o, (s, &rank), cto, rec, set)
                            };
                            draw_text(&painter, o, lk, r, words);
                            if let Some(s) = o
                                .text
                                .as_deref()
                                .filter(|_| o.kind == fmp12::layouts::kind::TEXT)
                            {
                                rank.set(0);
                                let words = || fmp12::layouts::filled(s, words);
                                chrome::text_node(ui, o, lk, r, words);
                            }
                            continue;
                        }
                        let owner = owner(doc);
                        let events = self.obj_events.len();
                        draw_object(
                            ui,
                            &painter,
                            doc,
                            &DrawCtx {
                                grow: grow.filter(|_| turned.is_none()),
                                ..row_ctx(lrec)
                            },
                            o,
                            lk,
                            r,
                            owner,
                            &mut self.request,
                            &mut self.dirty,
                            &mut self.obj_events,
                        );
                        let mut new = self.obj_events[events..].iter();
                        if new.any(|e| e.1 == event::OBJECT_ENTER) {
                            self.m8.entered_row = prow.and_then(|w| w.id);
                        }
                    }
                }
                // V30: over the field's own widgets, a click in the
                // unrotated frame only does nothing, one in the rotated
                // rectangle enters the field.
                if let Some((_, click, _)) = turned.filter(|_| !editing) {
                    let id = ui.scope_id().with(("turned", o.id, rec));
                    ui.interact(r, id.with(0), egui::Sense::click());
                    let hit = ui.interact(rotated, id.with(1), egui::Sense::click());
                    if hit.clicked() {
                        ui.memory_mut(|m| m.request_focus(click));
                        // V32: where the insertion point goes (`draw_field`).
                        if let Some(p) = hit.interact_pointer_pos() {
                            ui.data_mut(|d| d.insert_temp(click.with("click_at"), p));
                        }
                    }
                }
            }
        }
        self.m8.drafts = drafts.into_inner();
        ui.set_clip_rect(window);
        // APP-13 §2.6: the objects' titles, helps and labels, once every
        // widget is drawn.
        let words = |o: &fmp12::layouts::LayoutObject, cto: u32, rec: Option<usize>| {
            let s = o.text.as_deref().unwrap_or_default();
            if o.live_text() {
                let whole = (s, &std::cell::Cell::new(0));
                let over = sum_over(o);
                let set = (found_set, sort_keys, over);
                live_words(doc, &globals, o, whole, cto, rec, set)
            } else {
                s.to_string()
            }
        };
        for s in &spoken {
            let find = mode == Mode::Find;
            let outer = (s.outer.1, s.outer.2.filter(|_| browse));
            doc.db.windows.drawn.set(outer, (s.calc.1, s.calc.2));
            accessibility::speak(ui, doc, &layout, s, find, &globals, found_set, &words);
        }
        doc.db.windows.drawn.clear();
        if let Some(i) = clicked_row.filter(|i| *i != pos) {
            if let Some((_, rec)) = pressed.filter(|p| p.0 == i) {
                self.row_clicked(ui.ctx(), (self.layout, view, rec, i));
            }
            self.go_to(i);
        }
        if let Some((tc, p)) = clicked_tab {
            self.tabs.insert(tc, p);
        }
        // A script waiting keeps its row, even of a portal not drawn (a
        // back tab panel): its next Go to Portal Row goes on from there.
        if self.active.is_none() && self.m8.portal_row.is_some_and(|p| !rows_shown.contains(&p)) {
            self.m8.portal_row = None;
        }
        self.panel_switches(&tabs_before);
        // The field left tells so on the next frame, before the commit.
        let me = self.win.id;
        if self.leaving.background.take_if(|w| *w == me).is_some() {
            self.obj_events.push((0, event::RECORD_COMMIT));
        }
        if background_click {
            // No field is active any more: Tab enters the first one.
            self.objs.focus = None;
        }
        if background_click && (self.editing.is_some() || !self.m8.drafts.is_empty()) {
            if let Some(id) = ui.memory(|m| m.focused()) {
                ui.memory_mut(|m| m.surrender_focus(id));
            }
            self.leaving.background = Some(me);
            ui.ctx().request_repaint();
        }
        // Tab's field did not take the focus: no later one has it.
        if tabbed {
            objects::focus_taken(ui.ctx());
            if mode == Mode::Find {
                ui.data_mut(|d| d.remove::<u64>(find_focus_id()));
            }
        }
        objects::close_popover_on_click(ui, &mut self.objs);
        if browse {
            // A pop-up menu with the keyboard: Tab goes on from it.
            let pop_up = ui.data_mut(|d| d.remove_temp::<u64>(pop_up_in_id()));
            if let Some(o) = pop_up.filter(|_| !tabbed) {
                self.objs.focus = Some(o);
            }
            for (id, ev) in &self.obj_events {
                if *ev == event::OBJECT_ENTER {
                    self.objs.focus = Some(*id);
                }
            }
        }
    }
}

impl App {
    /// Script changes from Layout mode (*Définir le script*'s + and −,
    /// « Convertir en script… »), on the engine's scripts and the Script
    /// Workspace's copy; a new script's id goes back to the designer.
    fn layout_script_ops(&mut self, ops: Vec<design::controls_ui::ScriptOp>) {
        use design::controls_ui::ScriptOp;
        // Beside a script with full access the file could not be saved any
        // more, its records included.
        let locked = !ops.is_empty()
            && self.doc.as_ref().is_some_and(|d| {
                fmstore::scripts::any_full_access(d.file.bytes()).unwrap_or(false)
            });
        if locked {
            let why = workspace::tw(fmstore::scripts::FULL_ACCESS_REFUSED);
            self.messages.push((String::new(), why.into()));
            return;
        }
        for op in ops {
            self.note_script_ids();
            let Some(e) = self.engine.as_mut() else {
                return;
            };
            let ws = &mut self.workspace;
            match op {
                ScriptOp::New { steps, button } => {
                    let id = ws.next_id();
                    let s = workspace::fresh_script(&e.scripts, id, steps);
                    e.scripts.push(s.clone());
                    if ws.dirty {
                        ws.scripts.push(s);
                    }
                    if let Some(ds) = self.designer.as_mut() {
                        ds.script_created(id, button);
                    }
                }
                ScriptOp::Delete(id) => {
                    e.scripts.retain(|s| s.id != id);
                    ws.scripts.retain(|s| s.id != id);
                }
            }
            if !self.workspace.dirty {
                self.workspace.scripts = e.scripts.clone();
            }
            self.dirty = true;
        }
    }

    /// Layout mode dialogs: the designer's own, and "save changes?".
    fn layout_dialogs(&mut self, ctx: &egui::Context) {
        let scripts: Vec<(u32, String)> = self
            .engine
            .as_ref()
            .map(|e| {
                e.scripts
                    .iter()
                    .filter(|s| !s.is_folder() && !s.is_separator())
                    .map(|s| (s.id, s.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let all = self.engine.as_ref().map_or(&[][..], |e| &e.scripts);
        let folders = design::script_folders(all);
        let manage = self.may_do(&menus::Act::ManageDatabase);
        let waits = self.manage_db.is_some() || self.managing_menus(ctx);
        let (Some(ds), Some(d)) = (self.designer.as_mut(), self.doc.as_mut()) else {
            return;
        };
        ds.can_manage = manage;
        // Manage Database or Custom Menus opened from a dialog: that one
        // waits under it.
        if !waits {
            ds.dialogs(ctx, d, &scripts, folders);
        }
        ds.keep_view();
        let ops = std::mem::take(&mut ds.controls.script_ops);
        self.layout_script_ops(ops);
        let (Some(ds), Some(d)) = (self.designer.as_mut(), self.doc.as_mut()) else {
            return;
        };
        self.dirty |= ds.theme_actions(d);
        if std::mem::take(&mut ds.open_addons) {
            self.open_addons();
            return;
        }
        if let Some(a) = ds.want.take() {
            self.run_menu(ctx, a);
            return;
        }
        if let Some(t) = ds.pending.take() {
            // Deleting the layout needs no "save changes?" first.
            if t == design::Then::Op(design::LayoutOp::Delete) {
                self.finish_layout(t);
            } else {
                self.leave_layout(t);
            }
            return;
        }
        let Some(then) = ds.ask.clone() else { return };
        if then == design::Then::Revert {
            // FileMaker 26's question. 🔸 Return presses No.
            let hit = wpf::alert(
                ctx,
                "revert_layout",
                [367.0, 131.0],
                (i18n::revert_layout_question(), [61.0, 41.0]),
                None,
                &[
                    (tr("No"), [218.0, 99.0, 70.0, 22.0]),
                    (tr("Yes"), [296.0, 99.0, 60.0, 22.0]),
                ],
            );
            if hit.is_some() {
                ds.ask = None;
            }
            if hit == Some(1) {
                self.finish_layout(then);
            }
            return;
        }
        let Some(save) = ask_save_layout(ctx) else {
            return;
        };
        ds.ask = None;
        match save {
            None => return,
            Some(true) => {
                ds.apply(d);
                self.dirty = true;
            }
            Some(false) => {}
        }
        self.finish_layout(then);
    }
}

/// The question about a layout's unsaved changes: whether to save them,
/// `None` inside for Cancel; `None` until it is answered.
pub(crate) fn ask_save_layout(ctx: &egui::Context) -> Option<Option<bool>> {
    // VIS-58: 511 × 131 px, Non on the left, the check box above.
    let silent = egui::Id::NULL.with("save_layout_silently");
    let mut on = ctx.data(|x| x.get_temp(silent)).unwrap_or(false);
    let hit = wpf::alert(
        ctx,
        "save_layout",
        [511.0, 131.0],
        (i18n::save_layout_question(), [61.0, 39.0]),
        Some((
            tr("Save layout changes automatically (do not ask)"),
            [62.0, 73.0, 447.0, 16.0],
            &mut on,
        )),
        &[
            (tr("No"), [59.0, 99.0, 75.0, 22.0]),
            (tr("Save"), [347.0, 99.0, 75.0, 22.0]),
            (tr("Cancel"), [428.0, 99.0, 75.0, 22.0]),
        ],
    );
    ctx.data_mut(|x| x.insert_temp(silent, on));
    let i = hit?;
    ctx.data_mut(|x| x.remove_temp::<bool>(silent));
    if i == 1 && on {
        let mut p = prefs::get();
        p.extra.insert(SAVE_LAYOUTS_SILENTLY.into(), "true".into());
        prefs::set(p);
    }
    Some((i < 2).then_some(i == 1))
}

/// A text object, its text passed through `f`: from LAY-08's display
/// list, or with the app's own painting when it has style runs or
/// paragraph alignments (not in the display list yet).
/// LAY-12 §2.4, §2.5: List view's flow. Sub-summaries are drawn as bands
/// for each group of `found` (sorted by `sort`, fields of the layout's
/// table), one per sub-summary whose break field is a sort key: the leading
/// ones above the body before the group's first record, outer categories
/// first; the trailing ones below it after its last record, inner ones
/// first (PRT-D2 R2); the body once per record between them. Returns the
/// flow's top, the flowed parts, and the entries (part index, found-set
/// index, top).
#[allow(clippy::type_complexity)]
pub(crate) fn list_flow(
    db: &Database,
    layout: &fmp12::layouts::Layout,
    found: &[usize],
    sort: &[SortedBy],
) -> (f64, Vec<usize>, Vec<(usize, usize, f64)>) {
    use fmp12::layouts::part;
    let Some(body) = layout.parts.iter().position(|p| p.kind == part::BODY) else {
        return (0.0, Vec::new(), Vec::new());
    };
    let btop = layout.parts[body].top;
    let flowed: Vec<usize> = (0..layout.parts.len())
        .filter(|&i| {
            let p = &layout.parts[i];
            p.kind == part::LEADING_SUB_SUMMARY && p.top < btop
                || p.kind == part::TRAILING_SUB_SUMMARY && p.top > btop
        })
        .collect();
    let top = flowed
        .iter()
        .map(|&i| layout.parts[i].top)
        .fold(btop, f64::min);
    let table = db
        .table_of((layout.table_occurrence & 0xFFF) as u32)
        .map_or(0, |t| t.id);
    // Each shown sub-summary: its level, and the records it is drawn at
    // (the first of each group, or the last).
    let mut leading: Vec<(usize, usize, BTreeSet<usize>)> = Vec::new();
    let mut trailing = Vec::new();
    for &i in &flowed {
        let by = layout.parts[i].break_field;
        let Some(level) = by.and_then(|b| sort.iter().position(|k| k.is(b.0, b.1))) else {
            continue;
        };
        let groups = engine::groups(db, table, found, &sort[..=level]).into_iter();
        if layout.parts[i].top < btop {
            leading.push((level, i, groups.map(|g| g.start).collect()));
        } else {
            trailing.push((level, i, groups.map(|g| g.end - 1).collect()));
        }
    }
    leading.sort_by_key(|b| b.0);
    trailing.sort_by_key(|b| std::cmp::Reverse(b.0));
    let at = |bands: &[(usize, usize, BTreeSet<usize>)], i: usize| -> Vec<usize> {
        let here = bands.iter().filter(|b| b.2.contains(&i));
        here.map(|b| b.1).collect()
    };
    let mut y = top;
    let mut out = Vec::new();
    for i in 0..found.len() {
        let parts = at(&leading, i).into_iter().chain([body]);
        for p in parts.chain(at(&trailing, i)) {
            out.push((p, i, y));
            y += layout.parts[p].height;
        }
    }
    (top, flowed, out)
}

fn draw_text(
    painter: &egui::Painter,
    o: &fmp12::layouts::LayoutObject,
    lk: &Look,
    r: Rect,
    f: impl Fn(&str) -> String,
) {
    if o.char_runs().is_empty() && o.paragraph_aligns().iter().all(|a| *a == 0) {
        let text = o.text.as_deref();
        let text = text.map(|t| fmp12::layouts::filled(t, f));
        display::draw(painter, o, lk, r, text.as_deref(), true);
    } else {
        lk.paint_box(painter, r);
        lk.paint_styled(painter, r, o, f);
    }
}

/// Text object `o`'s text `s` as Browse and Find mode show it. LAY-09
/// §2.2 (M02, M03), v1.11 §2.1.3–§2.1.4: symbols (the page number `?`)
/// and layout calculations (`rank`: [`print::layout_calcs`]), then merge
/// fields.
fn live_words(
    doc: &Doc,
    globals: &Globals,
    o: &fmp12::layouts::LayoutObject,
    (s, rank): (&str, &std::cell::Cell<usize>),
    cto: u32,
    rec: Option<usize>,
    set: Summed,
) -> String {
    let s = s.replace("{{1015}}", "?");
    let s = print::placeholders(&doc.db, o, (&s, rank), cto, rec, Some(set.0));
    let how = (o.merges_names(), o.format.as_ref());
    merge_fields(doc, globals, &s, how, cto, rec, set)
}

/// Replaces `<<Field>>` and `<<TO::Field>>` merge fields in layout text.
/// LAY-09 v1.6 §2.5 (P07): only the stored identifier form is merged
/// unless `by_name` ([`fmp12::layouts::LayoutObject::merges_names`]); a
/// name form is then drawn as text. `format`: the text object's own data
/// formats, which every value merged in it follows (LAY-D4 R23).
/// `found_set`: the window's found set, what a summary field summarises, or
/// in a sub-summary `rec`'s group in it.
fn merge_fields(
    doc: &Doc,
    globals: &Globals,
    text: &str,
    (by_name, format): (bool, Option<&fmp12::formats::Format>),
    layout_to: u32,
    rec: Option<usize>,
    (found_set, sort, over): Summed,
) -> String {
    let shown = |v: &calc::Value| print::merged_text(&doc.db, format, v);
    let mut out = String::new();
    let mut rest = text;
    while let Some(a) = rest.find("<<") {
        out.push_str(&rest[..a]);
        let Some(b) = rest[a..].find(">>") else {
            out.push_str(&rest[a..]);
            return out;
        };
        let name = &rest[a + 2..a + b];
        // Merge variable `<<$$name>>` (globals keep lower-case names).
        if name.starts_with("$$") {
            if let Some(v) = globals.get(&(name.to_lowercase(), 1)) {
                out.push_str(&shown(v));
            }
            rest = &rest[a + b + 2..];
            continue;
        }
        let found = if by_name {
            doc.db.merge_field(name, layout_to)
        } else {
            let Some(r) = fmp12::layouts::merge_ref(name) else {
                out.push_str(&rest[a..a + b + 2]);
                rest = &rest[a + b + 2..];
                continue;
            };
            Some(r)
        };
        if let Some(t) = found.and_then(|(to, f)| doc.db.missing_text(to, f)) {
            out.push_str(tr(t));
            rest = &rest[a + b + 2..];
            continue;
        }
        let value = found.and_then(|(to, f)| {
            let tbl = doc.db.table_of(to)?;
            // A related summary field: over the related records, those of
            // the layout's record for the table of a portal's row.
            let r = rec?;
            let row = doc.db.windows.drawn.get();
            let row = row.filter(|d| to == layout_to && (d.to, d.record) == (to, r));
            let related = match row {
                Some(d) => doc.related(d.layout.0, d.layout.1, to),
                None if to == layout_to => Vec::new(),
                None => doc.related(layout_to, r, to),
            };
            let set = engine::FoundSet {
                table: tbl.id,
                records: &related,
                sort: &[],
            };
            let (r, set) = match (to == layout_to, row) {
                (true, None) => (r, found_set),
                (true, Some(_)) => (r, set),
                (false, _) => (*related.first()?, set),
            };
            let def = tbl.field(f);
            let summary = def.is_some_and(|x| x.kind == fmp12::schema::FieldKind::Summary);
            let own = summary && to == layout_to && row.is_none();
            let v = match over {
                SumOver::Group(_) | SumOver::Found if own => {
                    let sums = &doc.shown(tbl.id, set.records, sort).sums;
                    let at = (tbl.id, f);
                    doc.db.can_see(tbl.id, r, f).then(|| match over {
                        SumOver::Group(level) => {
                            sums.of_group(&doc.db, at, level, r, set.records, set.sort)
                        }
                        _ => sums.total(&doc.db, at, set.records),
                    })
                }
                _ => doc.db.shown_value(tbl.id, r, f, 1, Some(set)),
            };
            Some(v.map_or(tr(engine::NO_ACCESS_TEXT).into(), |v| shown(&v)))
        });
        out.push_str(&value.unwrap_or_default());
        rest = &rest[a + b + 2..];
    }
    out.push_str(rest);
    out
}

/// `$$` variables of the script engine, by (lower-case name, repetition).
pub(crate) type Globals = std::collections::HashMap<(String, i64), calc::Value>;

/// Table and record whose value a field object shows, seen from record
/// `rec` of occurrence `layout_to` (table `t`), the layout's or the portal
/// row's: that record, or the first related one for a field of another
/// occurrence; the layout's record, from a portal row, for a field of its
/// occurrence ([`Database::drawn_from`]).
fn owner_of(
    doc: &Doc,
    o: &fmp12::layouts::LayoutObject,
    t: u32,
    layout_to: u32,
    rec: Option<usize>,
) -> Option<(u32, Option<usize>)> {
    let (to, _, _) = o.field?;
    let to = (to & 0xFFF) as u32;
    let ft = doc.db.table_of(to)?.id;
    // Another occurrence of the layout's table shows the layout's record
    // only when no relationship leads to it.
    let same = ft == t && doc.db.table_of(layout_to).map(|x| x.id) == Some(ft);
    if to == layout_to || same && !doc.db.is_related(layout_to, to) {
        return Some((t, rec));
    }
    let at = doc
        .db
        .drawn_from(layout_to, rec.unwrap_or(engine::CREATION_ROW), to);
    let first = Some(at).filter(|at| at.1 != engine::CREATION_ROW);
    let first = first.and_then(|(from, r)| doc.related(from, r, to).first().copied());
    Some((ft, first))
}

/// Hash of every record value, to tell whether a script changed data.
/// An empty value is no value: Set Field "" on an empty field (an
/// OnLayoutEnter clearing a filter) changes nothing to save.
fn data_fingerprint(db: &Database) -> u64 {
    use std::hash::{Hash, Hasher};
    #[cfg(test)]
    large_tests::HASHED.with(|n| n.set(n.get() + 1));
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let values = |m: &BTreeMap<u32, String>, h: &mut std::collections::hash_map::DefaultHasher| {
        for (k, v) in m.iter().filter(|(_, v)| !v.is_empty()) {
            k.hash(h);
            v.hash(h);
        }
    };
    for t in &db.tables {
        t.id.hash(&mut h);
        values(&t.globals, &mut h);
        for r in &t.records {
            r.id.hash(&mut h);
            values(&r.values, &mut h);
        }
    }
    h.finish()
}

/// A layout the account has no access to, as FileMaker 26 shows it: a grey
/// page with a boxed « <No Access> » at the top left.
fn no_access_page(ui: &mut egui::Ui) {
    ui.painter()
        .rect_filled(ui.max_rect(), 0.0, Color32::from_gray(192));
    egui::Frame::NONE
        .stroke(egui::Stroke::new(1.0, Color32::BLACK))
        .inner_margin(4.0)
        .show(ui, |ui| {
            ui.colored_label(Color32::BLACK, tr(engine::NO_ACCESS_TEXT))
        });
}

/// The app as a script host. Dialogs and pauses suspend the run (see
/// `App::start_run`), so `Host::dialog` is not used.
struct AppHost<'a> {
    db: &'a mut Database,
    /// The open file, for Save a Copy as XML ([`script::Host::file_bytes`]).
    file: &'a fmp12::File,
    /// Where it is written with the other files.
    #[cfg(not(target_arch = "wasm32"))]
    own_disk: &'a mut OnDisk,
    window: script::Window,
    /// Data file steps: the file's folder and the writes the user agreed to.
    disk: script::files::Disk,
    /// Perform Find steps that found records, for the recent finds
    /// (FND-08): occurrence, requests and found count.
    finds: Vec<(u32, Vec<engine::Request>, usize)>,
    /// The file's script triggers, fired by steps (`None` in a triggered
    /// script).
    triggers: Option<&'a fmp12::triggers::Triggers>,
    /// The file's Print Setup, for the page count.
    page_setup: print::PageSetup,
    /// SCH-05 v1.2: the other open files' windows ([`App::other_windows`]).
    other_windows: Vec<(String, String, u64)>,
    /// SCH-05 v1.4: other files' windows Select Window brought forward,
    /// and files Close File closed, for [`App::other_files_changed`].
    raised: Vec<(String, String, u64)>,
    closed: Vec<std::path::PathBuf>,
    /// The other files a commit writes, and those it may not
    /// ([`App::busy_paths`]).
    external: external_ui::State,
    open_files: Vec<std::path::PathBuf>,
    /// [`App::open_in_other_files`].
    open_records: Vec<(u32, u32)>,
    /// The untouched new record the run was lent (table, record id), and
    /// whether a step that commits it was refused by its validation.
    lent: Option<(u32, u32)>,
    refused: bool,
    /// The run copied a text: whether the system clipboard has it already.
    copied: Option<bool>,
    /// The windows behind with layout changes to ask about.
    unsaved: Vec<u32>,
}

#[cfg(test)]
thread_local! {
    /// The tests' system clipboard text; `None`: it cannot be read.
    pub(crate) static TEST_CLIPBOARD: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The system clipboard's text, its lines ended as in a value (empty: it
/// has none); `None` where it cannot be read now.
// ponytail: Windows only; elsewhere egui gives the text to a paste key
// alone, and reading it needs another crate.
fn os_clipboard() -> Option<String> {
    #[cfg(test)]
    let text = TEST_CLIPBOARD.with(|c| c.borrow().clone());
    #[cfg(all(windows, not(test)))]
    let text = clipboard_win::Clipboard::new_attempts(10)
        .ok()
        .map(|_open| {
            let mut b = Vec::new();
            let _ = clipboard_win::raw::get_string(&mut b);
            String::from_utf8(b).unwrap_or_default()
        });
    #[cfg(not(any(windows, test)))]
    let text = None::<String>;
    text.map(|t| t.replace("\r\n", "\r").replace('\n', "\r"))
}

/// Puts `text` on the system clipboard now; false where it is egui's to do.
fn set_os_clipboard(text: &str) -> bool {
    #[cfg(test)]
    return TEST_CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        c.as_mut().map(|c| *c = text.into()).is_some()
    });
    #[cfg(all(windows, not(test)))]
    return clipboard_win::set_clipboard_string(text).is_ok();
    #[cfg(not(any(windows, test)))]
    {
        let _ = text;
        false
    }
}

impl script::Host for AppHost<'_> {
    fn db(&mut self) -> &mut Database {
        self.db
    }
    /// SCR-12 §2.3: the system clipboard; the engine's own text where it
    /// cannot be read.
    fn clipboard(&mut self) -> Option<String> {
        os_clipboard()
    }
    fn set_clipboard(&mut self, text: String) {
        self.copied = Some(set_os_clipboard(&text));
    }
    fn save_external(&mut self) -> Result<(), (u32, String)> {
        let r = self.external.save(self.db, &self.open_files, None);
        r.map_err(|e| (e.code, e.text))
    }
    fn save_all(&mut self, gone: &[(u32, usize, u32)]) -> Result<(), (u32, String)> {
        let own = external_ui::OwnFile {
            #[cfg(not(target_arch = "wasm32"))]
            disk: self.own_disk,
            file: self.file,
            gone,
        };
        let r = self.external.save(self.db, &self.open_files, Some(own));
        r.map_err(|e| (e.code, e.text))
    }
    fn reach(&mut self, table: u32, records: &[usize]) {
        self.external.reach(self.db, table, records);
        self.open_records.extend(self.external.open_records());
    }
    fn read_only(&mut self) -> bool {
        self.external.own_read_only().is_some()
    }
    /// The user's new record fails its validation: the run stops, and the
    /// alert shows as for any other way of leaving it
    /// ([`App::with_host`]).
    // 🔸 FileMaker's own alert for a script's 504 was not observed
    // (SCR-05 §2.1), nor whether the script goes on.
    fn error(&mut self, _: &fmp12::scripts::Step, code: u32) -> bool {
        let db = &*self.db;
        let invalid = |(t, id)| {
            let r = records::index_of(db, t, id)?;
            Some(db.validate(t, r).iter().any(|e| e.rule.code() == code))
        };
        let refused = self.lent.and_then(invalid) == Some(true);
        self.refused |= refused;
        !refused
    }
    fn error_alerts(
        &mut self,
        s: &fmp12::scripts::Step,
        code: u32,
        text: Option<&str>,
    ) -> Vec<script::Dialog> {
        if let Some(text) = text {
            let text = fmstore::english::shown(text);
            return vec![script_ui::alert(&text, &["OK"])];
        }
        // 🔸 Print without its privilege.
        if s.id == script_ui::PRINT && code == engine::PRIVILEGES {
            return vec![script_ui::alert(security_ui::denied(), &["OK"])];
        }
        script_ui::step_alerts(s, code)
    }
    fn layout_unsaved(&self, window: u32) -> bool {
        self.unsaved.contains(&window)
    }
    fn other_windows(&mut self) -> Vec<(String, String, u64)> {
        self.other_windows.clone()
    }
    fn open_elsewhere(&mut self, table: u32, id: u32) -> bool {
        self.open_records.contains(&(table, id))
    }
    fn raise_window(&mut self, name: &str) -> bool {
        let w = self
            .other_windows
            .iter_mut()
            .filter(|w| w.1.to_lowercase() == name.to_lowercase())
            .max_by_key(|w| w.2);
        let Some(w) = w else { return false };
        w.2 = script::stack_stamp();
        self.raised.push(w.clone());
        true
    }
    fn close_source_file(&mut self, path: &std::path::Path) {
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        self.other_windows.retain(|w| Some(&w.0) != name.as_ref());
        self.closed.push(path.to_path_buf());
    }
    fn preview_pages(&mut self) -> usize {
        let w = &self.window;
        let Some(l) = self.db.layouts.iter().find(|l| l.id == w.layout) else {
            return 1;
        };
        // (The columns make no difference to the count.)
        let table = (w.view == View::Table).then(|| views::paper_rows(self.db, l));
        let l = table.as_ref().unwrap_or(l);
        print::paginate(
            self.db,
            l,
            &w.found,
            &w.sort,
            &preview::paper(self.page_setup, l),
        )
        .len()
    }
    fn window(&mut self) -> &mut script::Window {
        &mut self.window
    }
    fn file_bytes(&mut self) -> Option<Vec<u8>> {
        let b = fmp12::File::from_bytes(self.db.save(self.file).ok()?).ok()?;
        fmp12::save::save_layouts_with_icons(&b, &self.db.layouts, &self.db.pictures).ok()
    }
    /// Step 96 (ADD-01): into BaseCraft's own extensions folder.
    fn save_addon(&mut self, bytes: &[u8]) -> Result<(), (u32, Option<String>)> {
        // ADD-D1 R18: the package has the whole schema and the records.
        if !self.db.full_access() {
            return Err((engine::PRIVILEGES, None));
        }
        let name = match self.window.host.file_name.as_str() {
            "" => "Untitled",
            n => n,
        };
        let folder = self.disk.folder.clone().unwrap_or_default();
        let path = folder.join(format!("{name}.fmp12"));
        let dir = addons_ui::dir();
        let mut fs = fmstore::runtime::RealFs;
        let names = fmp12::File::from_bytes(bytes.to_vec()).and_then(|mut f| {
            f.set_external_tables(self.db.external_schema());
            fmp12::calc::FileNames::load(&f)
        });
        let Ok(names) = names else {
            return Err((script::error::UNAVAILABLE, None));
        };
        let text = |src: &[u8]| script::xmlcopy::calc_text(src, &names);
        fmstore::addons::run_step(bytes, &path, dir.as_deref(), Some(&text), &mut fs)
            .map_err(|(code, alert)| (code.into(), alert))
    }
    fn background_requests(&self) -> bool {
        true
    }
    fn find_performed(&mut self, to: u32, requests: &[engine::Request], found: usize) {
        self.finds.push((to, requests.to_vec(), found));
    }
    fn trigger(
        &mut self,
        ev: u16,
        object: Option<u64>,
    ) -> Option<(u32, Option<fmp12::scripts::Calc>)> {
        let t = self.triggers?;
        let l = self.window.layout;
        let bit = match self.window.mode {
            script::Mode::Browse => fmp12::triggers::mode::BROWSE,
            script::Mode::Find => fmp12::triggers::mode::FIND,
            script::Mode::Preview => fmp12::triggers::mode::PREVIEW,
        };
        let found = match object {
            Some(o) => t.object(l, o, ev, bit),
            None if ev >= 200 => t.file(ev),
            None => t.layout(l, ev, bit),
        };
        found.map(|t| (t.script, t.parameter.clone()))
    }
    fn pick_file(&mut self, picture: bool) -> Option<(String, Vec<u8>)> {
        container::pick_file(picture)
    }
    fn save_file(&mut self, name: &str, data: &[u8]) -> bool {
        container::save_file(name, data)
    }
    fn file_stat(&mut self, path: &str) -> Result<Option<script::FileStat>, u32> {
        self.disk.stat(path)
    }
    fn file_read(&mut self, path: &str) -> Result<Vec<u8>, u32> {
        self.disk.read(path)
    }
    fn database_folder(&mut self) -> Option<std::path::PathBuf> {
        self.disk.folder.clone()
    }
    fn folder_source(
        &mut self,
        path: &str,
        o: fmstore::textio::FolderOptions,
    ) -> Result<engine::import::FolderSource, u32> {
        self.disk.folder(path, o)
    }
    fn file_target(&mut self, path: &str, folders: bool) -> Result<std::path::PathBuf, u32> {
        self.disk.target(path, folders)
    }
    fn file_write(&mut self, path: &str, data: &[u8], folders: bool) -> Result<(), u32> {
        self.disk.write(path, data, folders)
    }
    fn file_write_at(&mut self, path: &str, pos: usize, data: &[u8]) -> Result<(), u32> {
        self.disk.write_at(path, pos, data)
    }
    fn file_delete(&mut self, path: &str) -> Result<(), u32> {
        self.disk.delete(path)
    }
    fn file_rename(&mut self, from: &str, to: &str) -> Result<(), u32> {
        self.disk.rename(from, to)
    }
    fn file_confirm(&mut self, path: &str) {
        self.disk.confirm(path);
    }
    fn web_viewer(&mut self, name: &str, action: script::WebAction) -> u32 {
        webview::command(self.window.layout, name, action)
    }
}

/// A portal row its objects are drawn in: their offset from where the
/// layout puts them, the row's table, occurrence and record, the layout's
/// record, the row's id for `m8.portal_row`, and the rows' area.
#[derive(Clone, Copy)]
struct PortalRow {
    dx: f32,
    dy: f64,
    table: u32,
    to: u32,
    rec: Option<usize>,
    outer: Option<usize>,
    id: Option<(u32, u32, u32, u64)>,
    clip: Rect,
}

struct DrawCtx<'a> {
    table: u32,
    mode: Mode,
    /// Field frames drawn (the active record, Layout Setup).
    frames: bool,
    /// Fields drawn without fill or border (a list row other than the
    /// current one, "Delineate fields on current row only").
    plain: bool,
    /// The layout's record behind this instance (a list row's).
    record: Option<usize>,
    /// Where the object's fields and calculations are seen from: the
    /// portal row's record, else the layout's.
    at: At,
    /// This instance is in the current record's row: a field given the
    /// focus by its object takes it here.
    current: bool,
    /// The script globals (`$$`), for LAY-02 v1.19's entry calculation.
    globals: &'a Globals,
    /// [`records::Dialogs::drafts`].
    drafts: &'a std::cell::RefCell<std::collections::HashMap<egui::Id, String>>,
    /// The layout's occurrence, the found set and its sort: with `record`,
    /// what summary fields summarise.
    layout_to: u32,
    found: engine::FoundSet<'a>,
    sort: &'a [SortedBy],
    over: SumOver,
    /// A cell of Table view.
    cell: bool,
    /// The field's box grows with its lines while it is edited.
    grow: Option<lines::Grow>,
}

/// The records a summary field shows the value of, by the part it is in
/// (PRT-D2 R19, R20).
#[derive(Clone, Copy, PartialEq)]
enum SumOver {
    /// The body: a running one, up to the record.
    Record,
    /// A sub-summary, by its break field's place in the sort: the record's
    /// group by it.
    Group(usize),
    /// Headers, footers and grand summaries: the whole found set.
    Found,
}

/// What a summary field summarises: [`DrawCtx`]'s `found`, `sort` and `over`.
type Summed<'a> = (engine::FoundSet<'a>, &'a [SortedBy], SumOver);

/// Table, occurrence and record.
type At = (u32, u32, Option<usize>);

/// What tells apart the instances of an object drawn on `at`, the layout
/// (on occurrence `layout_to`) being on record `outer`: the row's record,
/// not its field's (two rows can show one related record). Not `outer` in
/// a master-detail portal: entering its row changes it.
type RowKey = (Option<usize>, Option<usize>);

fn row_key(outer: Option<usize>, layout_to: u32, (_, to, rec): At) -> RowKey {
    (outer.filter(|_| to != layout_to), rec)
}

/// The editor with the focus when it is that of one of `objects` in portal
/// row `row`.
fn focus_in_row(
    ui: &egui::Ui,
    layout: &fmp12::layouts::Layout,
    objects: &[usize],
    row: RowKey,
) -> Option<toolbar::Focus> {
    let f = toolbar::last_focus(ui.ctx()).filter(|f| ui.memory(|m| m.has_focus(f.id)))?;
    let rep = engine::split_rep_key(f.record?.2).1;
    let id = |j: &usize| field_id(ui.scope_id(), layout.objects[*j].id, row, rep);
    objects.iter().any(|j| id(j) == f.id).then_some(f)
}

/// The editor of repetition `rep` of field object `o` in row `row`.
fn field_id(scope: egui::Id, o: u64, row: RowKey, rep: u32) -> egui::Id {
    scope.with(("field", o, row, rep))
}

impl DrawCtx<'_> {
    fn row(&self) -> RowKey {
        row_key(self.record, self.layout_to, self.at)
    }

    /// The portal row's record, to go back to its field (`keep_field`).
    fn left_row(&self) -> Option<usize> {
        let (t, _, rec) = self.at;
        rec.filter(|_| (t, rec) != (self.table, self.record))
    }
}

/// The script globals as a calculation's variables (read only), and
/// `Get ( LayoutName )` when it is known.
struct GlobalsEnv<'a>(&'a Globals, Option<&'a str>);

impl engine::Env for GlobalsEnv<'_> {
    fn variable(&mut self, name: &str, repetition: usize) -> calc::Value {
        fmstore::runtime::callstack::variable(self.0, None, name, repetition as i64)
            .cloned()
            .unwrap_or_else(calc::Value::empty)
    }
    fn set_variable(&mut self, _: &str, _: usize, _: calc::Value) {}
    fn get(&mut self, flag: &str) -> Option<calc::Value> {
        self.1
            .filter(|_| flag.eq_ignore_ascii_case("LayoutName"))
            .map(calc::Value::text)
    }
}

/// LAY-02 v1.19 §2.11: *Défini par calcul* in Browse mode: the field is
/// entered while its calculation is true for its row's record. Evaluated as
/// the user tries to enter it: an entered field (`editing`) stays
/// entered; without a calculation the field is editable. v1.21: the same
/// in Find mode (no record), an entry condition only.
fn entry_allowed(doc: &Doc, c: &DrawCtx, o: &fmp12::layouts::LayoutObject, editing: bool) -> bool {
    let Some(calc) = o.entry_calc.as_ref().filter(|_| !editing) else {
        return true;
    };
    let mut env = GlobalsEnv(c.globals, None);
    let (t, to, rec) = c.at;
    doc.db
        .eval_tokens_in(calc, t, to, rec, Some(&mut env))
        .is_ok_and(|v| v.truth())
}

#[allow(clippy::too_many_arguments)]
fn draw_object(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    doc: &mut Doc,
    c: &DrawCtx,
    o: &fmp12::layouts::LayoutObject,
    lk: &Look,
    r: Rect,
    owner: Option<(u32, Option<usize>)>,
    request: &mut BTreeMap<u32, String>,
    dirty: &mut bool,
    events: &mut Vec<(u64, u16)>,
) {
    match o
        .text
        .as_deref()
        .filter(|_| o.kind == fmp12::layouts::kind::TEXT)
    {
        Some(s) => chrome::text_node(ui, o, lk, r, || s.to_string()),
        None => chrome::object_node(ui, doc, o, lk, r),
    }
    // LAY-08: fields, text, rectangles, lines, ovals and pictures from
    // the display list.
    if o.kind != 1 {
        if o.text.is_some() {
            draw_text(painter, o, lk, r, str::to_string);
        } else {
            display::draw(painter, o, lk, r, None, true);
        }
    } else if !c.plain {
        display::draw(painter, o, lk, r, None, true);
    }
    if let Some(p) = o.picture.and_then(|id| doc.db.pictures.get(&id)) {
        container::picture(painter, r, p.picture(), true);
    }
    if o.kind != 1 {
        return;
    }
    // LAY-02 v1.13 §2.11 (X20): the vertical scroll bar; v1.15 §2.11.1:
    // an edit box's (other control styles keep the bit, not the style).
    if o.display == 0 && o.field_flags & fmp12::layouts::field_flags::FO_SCROLL_BAR != 0 {
        chrome::field_bar(painter, r);
    }
    // SCH-05 §2.7: a field of a file that could not be opened.
    if c.mode == Mode::Browse
        && let Some((to, ..)) = o.field
        && doc.db.file_missing((to & 0xFFF) as u32)
    {
        return display::draw(painter, o, lk, r, Some(tr("<File Missing>")), false);
    }
    // A field or table deleted since.
    if c.mode == Mode::Browse
        && let Some((to, f, _)) = o.field
        && let Some(t) = doc.db.missing_text((to & 0xFFF) as u32, f as u32)
    {
        return display::draw(painter, o, lk, r, Some(tr(t)), false);
    }
    let (Some((_, field, first)), Some((t, record))) = (o.field, owner) else {
        return;
    };
    let field = field as u32;
    let def = doc.db.table(t).and_then(|x| x.field(field));
    let reps = def.map_or(1, engine::repetitions);
    // As many of the field's repetitions as the object shows (field 8.3).
    let first = (first as u32).clamp(1, reps);
    // ponytail: stacked even when it says side by side (LAY-D10 R16).
    let shown = u32::from(fmstore::layouts::shown_repetitions(o.repetitions).0);
    let shown = shown.clamp(1, reps - first + 1);
    let h = r.height() / shown as f32;
    for rep in first..first + shown {
        let top = r.top() + (rep - first) as f32 * h;
        let rr = Rect::from_min_size(egui::pos2(r.left(), top), Vec2::new(r.width(), h));
        if shown > 1 && rep > first {
            let line = Stroke::new(0.5, Color32::from_gray(200));
            painter.line_segment([rr.left_top(), rr.right_top()], line);
        }
        let target = (t, record, field, rep);
        draw_field(
            ui, painter, doc, c, o, lk, rr, target, request, dirty, events,
        );
    }
    if c.frames {
        painter.rect_stroke(
            r,
            0.0,
            Stroke::new(1.0, Color32::from_gray(150)),
            StrokeKind::Inside,
        );
    }
}

/// LAY-04 v1.2 §2.6: the state Browse mode draws object `o` in (shown
/// at `r` in `c`'s row), with its style, when a rule of `theme`, its
/// named style or its own overrides changes its look in it: focus (one of
/// its editors, as [`draw_field`] names them, has the focus), pressed (the
/// mouse button down over it), hover (the pointer over it).
fn object_state(
    ui: &egui::Ui,
    doc: &Doc,
    theme: Option<&fmp12::theme::Theme>,
    c: &DrawCtx,
    o: &fmp12::layouts::LayoutObject,
    r: Rect,
) -> Option<(u32, fmp12::theme::ObjectStyle)> {
    let over = ui.rect_contains_pointer(r);
    if !over && o.kind != 1 {
        return None;
    }
    let style = fmp12::theme::ObjectStyle::parse(&o.style_raw);
    let has = |s| look::state_differs(theme, &style, s);
    let focus = || {
        let (_, field, _) = o.field?;
        let (t, to, rec) = c.at;
        let (ft, Some(_)) = owner_of(doc, o, t, to, rec)? else {
            return None;
        };
        let reps = (doc.db.table(ft))
            .and_then(|x| x.field(field as u32))
            .map_or(1, engine::repetitions);
        let id = |rep: u32| field_id(ui.scope_id(), o.id, c.row(), rep);
        (1..=reps)
            .any(|rep| ui.memory(|m| m.has_focus(id(rep))))
            .then_some(())
    };
    let state = if o.kind == 1 && focus().is_some() && has(look::FOCUS) {
        look::FOCUS
    } else if over && ui.input(|i| i.pointer.primary_down()) && has(look::PRESSED) {
        look::PRESSED
    } else if over && has(look::HOVER) {
        look::HOVER
    } else {
        return None;
    };
    Some((state, style))
}

/// LAY-06 v1.8 (V30): for field object `o` turned by quarters, shown at
/// `r` (its rotated rectangle) in `c`'s row: the ids of its
/// repetitions' editors (as [`draw_field`] names them), the one a click
/// enters (its first shown repetition), and its unrotated size.
fn turned_field(
    ui: &egui::Ui,
    doc: &Doc,
    c: &DrawCtx,
    o: &fmp12::layouts::LayoutObject,
    r: Rect,
) -> Option<(Vec<egui::Id>, egui::Id, Vec2)> {
    if o.kind != 1 {
        return None;
    }
    let tenths = fmstore::themes::style_rotation(&o.style_raw);
    let q = fmstore::layouts::clockwise_quarters(tenths).filter(|q| *q != 0)?;
    let (_, field, first) = o.field?;
    let (t, to, rec) = c.at;
    let (ft, Some(_)) = owner_of(doc, o, t, to, rec)? else {
        return None;
    };
    let reps = doc
        .db
        .table(ft)
        .and_then(|x| x.field(field as u32))
        .map_or(1, engine::repetitions);
    let id = |rep: u32| field_id(ui.scope_id(), o.id, c.row(), rep);
    let ids = (1..=reps).map(id).collect();
    let size = if q % 2 == 1 {
        Vec2::new(r.height(), r.width())
    } else {
        r.size()
    };
    Some((ids, id((first as u32).clamp(1, reps)), size))
}

/// A portal's rows: the related records, through its filter when it is
/// on, in its sort (else the relationship's). A portal on the layout's
/// own occurrence lists the found set (`found`), as FileMaker's
/// master-detail portals do. Kept until the data changes, unless its
/// filter may change by itself ([`steady`]).
fn portal_rows(
    doc: &Doc,
    o: &fmp12::layouts::LayoutObject,
    from: u32,
    record: usize,
    to: u32,
    found: &[usize],
) -> Vec<usize> {
    use fmp12::layouts::portal_flags;
    let filter = o
        .portal_filter
        .as_ref()
        .filter(|_| o.portal_flags & portal_flags::FILTER != 0)
        .map(|f| doc.db.calc_source(f, to));
    let all = || {
        if to == from {
            found.to_vec()
        } else {
            doc.related(from, record, to)
        }
    };
    let make = || {
        let mut v = all();
        doc.db.filter_portal(o, to, (from, Some(record)), &mut v);
        v
    };
    // A row not committed yet has its own place until it is.
    if let Some(t) = doc.db.table_of(to)
        && doc.db.any_uncommitted(t.id)
    {
        return make();
    }
    // A plain portal's rows are the cached related set.
    if filter.is_none() && o.portal_sort.is_empty() {
        return all();
    }
    let own: &[usize] = if to == from { found } else { &[] };
    if filter.iter().flatten().all(|src| steady(&doc.db, src)) {
        doc.portal(o, (from, record, to), own, make)
    } else {
        make()
    }
}

/// Whether calculation `src` gives the same until a record or a variable
/// changes: no Get function or other function of the moment (nor a custom
/// function, which may call one), no field evaluated when read.
fn steady(db: &Database, src: &str) -> bool {
    let s = src.to_lowercase();
    let moving = ["get", "random", "evaluate", "sql", "names", "layout"];
    if moving.iter().any(|w| s.contains(w))
        || (db.custom_functions.list.iter()).any(|f| s.contains(&f.name.to_lowercase()))
    {
        return false;
    }
    calc::parser::references(src, &|_| None)
        .iter()
        .all(|(_, f)| {
            let mut named = db
                .tables
                .iter()
                .filter_map(|t| t.field_by_name(f))
                .peekable();
            named.peek().is_some() && named.all(|f| f.kind == fmp12::schema::FieldKind::Normal)
        })
}

/// The rows portal `id` (at `r`, its rows `row_h` high up to
/// `rows_right`) is scrolled by this frame: the wheel over it (the layout
/// then stays, when the portal has `max` rows out of sight), and the
/// bar's arrows.
fn portal_scrolled(ui: &egui::Ui, id: u64, r: Rect, rows_right: f32, row_h: f32, max: f32) -> f32 {
    let mut by = 0.0;
    if max > 0.0 && ui.rect_contains_pointer(r) {
        // A notch, 40 pt for the layout, moves the rows by 18.8 (3/4 of a
        // 25 pt row in FileMaker 26).
        by -= ui.input(|i| i.smooth_scroll_delta().y) * 0.47 / row_h.max(1.0);
        ui.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
    }
    let bar = Rect::from_x_y_ranges(rows_right..=r.right(), r.y_range());
    if bar.width() >= 20.0 {
        let half = [
            (bar.with_max_y(bar.top() + 30.0), -1.0),
            (bar.with_min_y(bar.bottom() - 30.0), 1.0),
        ];
        for (n, (at, step)) in half.into_iter().enumerate() {
            let key = ui.scope_id().with(("portal_bar", id, n, r.top() as i32));
            if ui.interact(at, key, egui::Sense::click()).clicked() {
                by += step;
            }
        }
    }
    by
}

/// Whether Tab can give field `o` (its ancestors `anc`) the insertion
/// point: [`draw_field`] draws an editor for it. A portal's field is
/// judged on the first row showing a record of its table, or is in the row
/// that creates a record.
fn tab_stop(
    doc: &Doc,
    o: &fmp12::layouts::LayoutObject,
    anc: Vec<&fmp12::layouts::LayoutObject>,
    (t, layout_to, record): (u32, u32, Option<usize>),
    found: &[usize],
) -> bool {
    let Some((to, field, _)) = o.field else {
        return false;
    };
    let portal = anc.iter().find(|a| a.kind == 9);
    let owner = match (portal, portal.and_then(|p| p.portal), record) {
        (None, ..) => owner_of(doc, o, t, layout_to, record),
        (Some(p), Some((pto, ..)), Some(rec)) => {
            let pto = (pto & 0xFFF) as u32;
            let rows = portal_rows(doc, p, layout_to, rec, pto, found);
            if rows.is_empty() && doc.db.row_shows_layout(layout_to, pto, (to & 0xFFF) as u32) {
                // The creation row shows the layout's own fields.
                if doc.db.creates_related(layout_to, pto).is_none() {
                    return false;
                }
                owner_of(doc, o, t, layout_to, record)
            } else if rows.is_empty() {
                // As `new_portal_row`, which draws no editor otherwise.
                let modifiable = |t: &engine::Table| {
                    doc.db.field_access(t.id, field as u32) == fmp12::security::MODIFIABLE
                };
                return (to & 0xFFF) as u32 == pto
                    && doc.db.creates_related(layout_to, pto).is_some()
                    && doc.db.table_of(pto).is_some_and(modifiable);
            } else {
                doc.db.table_of(pto).and_then(|x| {
                    let drawn = &doc.db.windows.drawn;
                    let owner = |&r| {
                        drawn.set((layout_to, record), (pto, Some(r)));
                        owner_of(doc, o, x.id, pto, Some(r))
                    };
                    let w = rows.iter().filter_map(owner).find(|w| w.1.is_some());
                    drawn.clear();
                    w
                })
            }
        }
        _ => None,
    };
    let Some((t, Some(rec))) = owner else {
        return false;
    };
    let field = field as u32;
    let entered =
        |f: &engine::Field| f.calc.is_none() && f.kind != fmp12::schema::FieldKind::Summary;
    doc.db
        .table(t)
        .and_then(|x| x.field(field))
        .is_some_and(entered)
        && doc.db.can_see(t, rec, field)
        && doc.db.can_edit_field(t, rec, field)
}

/// Field `c` in a portal's empty last row: typing in it creates the
/// related record (its match fields set) holding the text, and moves the
/// cursor into that record's field. `Some(true)` when a record was
/// created, `Some(false)` when the relationship's match field cannot take
/// the key (APP-07 P10), `None` when nothing was typed. `only`: the
/// portal's only row, which Tab enters.
#[allow(clippy::too_many_arguments)]
fn new_portal_row(
    ui: &mut egui::Ui,
    doc: &mut Doc,
    c: &fmp12::layouts::LayoutObject,
    lk: &Look,
    r: Rect,
    (portal, from, record, to): (u64, u32, usize, u32),
    only: bool,
    dirty: &mut bool,
) -> Option<bool> {
    let (_, field, rep) = c.field.filter(|f| (f.0 & 0xFFF) as u32 == to)?;
    let field = field as u32;
    let table = doc.db.table_of(to)?.id;
    if doc.db.field_access(table, field) != fmp12::security::MODIFIABLE {
        return None;
    }
    let id = ui.scope_id().with(("portal_new", portal, c.id));
    if only && ui.data(|d| d.get_temp::<u64>(objects::focus_id())) == Some(c.id) {
        objects::focus_taken(ui.ctx());
        ui.memory_mut(|m| m.request_focus(id));
    }
    let mut s = String::new();
    let at = display::edit_rect(c, lk, r, &s);
    if doc.db.entry_refused(table, field) {
        editing::refuse_entry(ui, id, c.field_flags);
        display::put_editor(ui, (id, r), at, lk.edit(&mut "").id(id));
        return None;
    }
    let list = c.value_list.filter(|_| c.display == 1);
    let keys = controls::drop_keys(ui, id);
    let e = display::put_editor(ui, (id, r), at, lk.edit(&mut s).id(id));
    let mut picked = false;
    let mut completed = None;
    if let Some(vl) = list {
        let more = list_more(ui.ctx(), doc, c, id, dirty);
        // Its list may start from the layout's record.
        let row = (to, engine::CREATION_ROW);
        (doc.db.windows.drawn).set((from, Some(record)), (to, None));
        let (items, auto) = drop_items(ui, doc, c, id, (vl, Some(row)));
        if auto && e.changed() {
            completed = controls::completion(ui, id, &items, &s, String::clone);
        }
        let field = [display::text_box(lk, c.kind, r); 2];
        let field = (id, field, c.field_flags, true);
        let keys = (&keys[..], file_language(doc));
        match controls::drop_list(ui, &e, field, (&items, ""), keys, &more) {
            Some(controls::Pick::Ask(a)) => ask(ui.ctx(), id, a, ""),
            Some(controls::Pick::Value(v)) if s.is_empty() => (s, picked) = (v, true),
            _ => {}
        }
    }
    let typed = s.chars().count();
    if let Some((shown, _)) = &completed {
        s.clone_from(shown);
    }
    if s.is_empty() {
        return None;
    }
    if !doc.db.related_keys_settable(from, to) {
        return Some(false);
    }
    let nr = doc.db.new_related_record(from, record, to, true)?;
    let t = doc.db.table_of(to)?.id;
    doc.db.set_values(t, nr, &[(field, s.clone())]);
    records::note_line(ui.ctx(), &doc.db, (t, nr), None);
    // The new row's field (as `draw_field` names it), the cursor after the text.
    let row = row_key(Some(record), from, (t, to, Some(nr)));
    let to_id = field_id(ui.scope_id(), c.id, row, (rep as u32).max(1));
    let mut st = egui::TextEdit::load_state(ui.ctx(), to_id).unwrap_or_default();
    let end = egui::text::CCursor::new(s.chars().count());
    st.cursor
        .set_char_range(Some(egui::text::CCursorRange::one(end)));
    st.store(ui.ctx(), to_id);
    ui.memory_mut(|m| m.request_focus(to_id));
    // Before it is drawn: its first character may hide it.
    note_focus(ui.ctx(), to_id, c, (rep as u32).max(1), row);
    // What was typed (or pasted) is in the system's form: read when left.
    if !picked && completed.is_none() && system_type(&doc.db, t, field).is_some() {
        let form = to_id.with("system_form");
        ui.data_mut(|d| d.insert_temp(form, (String::new(), s.clone())));
        note_modified(ui.ctx(), &mut doc.db, (t, nr, field), String::new());
    }
    // Its text goes on: it is not selected.
    ui.data_mut(|d| d.insert_temp(to_id.with("made"), true));
    if picked {
        controls::drop_picked(ui.ctx(), to_id);
    }
    if let Some(done) = completed {
        controls::completed(ui.ctx(), to_id, typed, done);
    }
    Some(true)
}

/// The language the drop-down lists' typing is compared in.
fn file_language(doc: &Doc) -> calc::collate::Language {
    calc::collate::file_language(engine::format::elements(&doc.db.locale))
}

/// What the drop-down list `o` (editor `edit`, value list and record
/// `list`) needs of its values now ([`Doc::drop_items`]), and whether the
/// typing in it is completed with them (*Auto-complete using value list*).
fn drop_items(
    ui: &egui::Ui,
    doc: &Doc,
    o: &fmp12::layouts::LayoutObject,
    edit: egui::Id,
    list: (u32, Option<(u32, usize)>),
) -> (memo::Items, bool) {
    let auto = o.field_flags & fmp12::layouts::field_flags::AUTO_COMPLETE != 0
        && ui.memory(|m| m.has_focus(edit));
    let open = controls::drop_open(ui.ctx(), edit);
    (doc.drop_items(edit, list, open || auto), auto && !open)
}

/// After the editor `r` of a drop-down list in Browse mode (`at`, `keys` and
/// `more`: see [`controls::drop_list`]), on the text `s` of the value `of`:
/// the typing completed with `list` if `auto` (LAY-15 §2.5), and the value
/// picked in it, which leaves the field (§2.4), each as the editor writes it
/// (`form`). `was`: the text and the selection before. A pick is refused in
/// a field not modifiable (`prohibited`), and changes none that is only
/// selected (`fixed`). Whether the text changed, and whether by a pick.
#[allow(clippy::too_many_arguments)]
fn after_drop_down(
    ui: &mut egui::Ui,
    r: &egui::Response,
    at: (egui::Id, [Rect; 2], u64, bool),
    (list, auto): (&memo::Items, bool),
    keys: (&[egui::Event], calc::collate::Language),
    more: &[controls::Ask],
    (of, s): ((u32, usize, u32), &mut String),
    was: (String, (usize, usize)),
    form: impl Fn(&String) -> String,
    (prohibited, fixed): (bool, bool),
) -> (bool, bool) {
    let edit = at.0;
    let mut changed = false;
    // Left, it takes the completion too.
    if r.lost_focus()
        && let Some(v) = controls::take_completed(ui.ctx(), edit, s)
        && v != *s
    {
        *s = v;
        changed = true;
    }
    if auto
        && r.changed()
        && let Some(done) = controls::completion(ui, edit, list, s, &form)
    {
        let typed = s.chars().count();
        s.clone_from(&done.0);
        controls::completed(ui.ctx(), edit, typed, done);
    }
    let v = match controls::drop_list(ui, r, at, (list, s.as_str()), keys, more) {
        Some(controls::Pick::Value(v)) => form(&v),
        Some(controls::Pick::Ask(a)) => {
            ask(ui.ctx(), edit, a, s);
            return (changed, false);
        }
        None => return (changed, false),
    };
    if v != *s && prohibited {
        ui.data_mut(|d| d.insert_temp(edit.with("refocus"), true));
        editing::refuse(ui.ctx(), Some(edit));
        return (changed, false);
    }
    let picked = v != *s && !fixed;
    if picked {
        *s = v;
        set_cursor(ui.ctx(), edit, s.chars().count());
        let after = (s.clone(), editing::selection(ui.ctx(), edit));
        editing::record(ui.ctx(), of, was, after);
    }
    controls::leave(ui.ctx(), edit);
    (changed || picked, picked)
}

/// After the editor `edit` of a drop-down calendar over `field` (`entered`:
/// it has the keyboard), on the text `s`: its icon (Inspector "Include
/// icon…", in a colour), and the month below the field while it is active.
/// The day picked, in the file's form (`loc`): `s` holds it as the editor
/// writes it (`form`), in the system's form if `held`, and the field is
/// left. A pick is refused in a field not modifiable (`prohibited`).
fn after_calendar(
    ui: &egui::Ui,
    (edit, field, entered): (egui::Id, Rect, bool),
    icon: Option<(&egui::Painter, Color32)>,
    s: &mut String,
    (loc, held): (&fmp12::schema::Locale, bool),
    form: impl Fn(&String) -> String,
    prohibited: bool,
) -> Option<String> {
    let id = edit.with("calendar");
    if let Some((painter, color)) = icon {
        let at = controls::calendar_icon(painter, field, color);
        let r = ui.interact(at, id.with("icon"), egui::Sense::click());
        if r.clicked() {
            ui.memory_mut(|m| m.request_focus(edit));
        }
    }
    let (mut over, mut picked) = (false, None);
    if entered || ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        let day = if held {
            engine::system_day(s)
        } else {
            engine::typed_in(s, fmp12::schema::DataType::Date, loc).to_date()
        };
        let (pick, inside) = controls::calendar(ui, id, field, day);
        over = inside && pick.is_none();
        if let Some(d) = pick {
            if prohibited {
                editing::refuse(ui.ctx(), None);
            } else {
                let v = engine::stored_text(&calc::Value::Date(d), loc);
                *s = form(&v);
                picked = Some(v);
            }
            ui.memory_mut(|m| m.surrender_focus(edit));
        }
    }
    ui.data_mut(|d| d.insert_temp(id, over));
    picked
}

fn edit_values_id(id: egui::Id) -> egui::Id {
    id.with("edit_values")
}

/// Opens the dialog `a` of the list control `id` on text `s`: « Edit… »
/// from [`list_more`], which has the list.
fn ask(ctx: &egui::Context, id: egui::Id, a: controls::Ask, s: &str) {
    match a {
        controls::Ask::Other => controls::open(ctx, id, a, s),
        controls::Ask::EditValues => ctx.data_mut(|d| {
            d.insert_temp(edit_values_id(id), true);
        }),
    }
    ctx.request_repaint();
}

/// LAY-15 §2.6–§2.7: the rows after the values of the drop-down list or
/// pop-up menu `o`, control `id`: a pop-up menu's « Other… », and « Edit… »
/// of a custom value list the account may modify (🔸 not offered on other
/// lists), whose dialog is answered here.
fn list_more(
    ctx: &egui::Context,
    doc: &mut Doc,
    o: &fmp12::layouts::LayoutObject,
    id: egui::Id,
    dirty: &mut bool,
) -> Vec<controls::Ask> {
    use controls::Ask;
    use fmp12::layouts::field_flags as ff;
    use fmp12::valuelists::Source;
    let mut more = Vec::new();
    if o.display == 2 && o.field_flags & ff::OTHER != 0 {
        more.push(Ask::Other);
    }
    if !matches!(o.display, 1 | 2) || o.field_flags & ff::EDIT_VALUES == 0 {
        return more;
    }
    let list = doc
        .db
        .value_lists
        .iter()
        .find(|v| Some(v.id) == o.value_list);
    let Some((v, Source::Custom(values))) = list.map(|v| (v, &v.source)) else {
        return more;
    };
    if doc.db.value_list_access(v.id) != fmp12::security::MODIFIABLE {
        return more;
    }
    more.push(Ask::EditValues);
    if ctx
        .data_mut(|d| d.remove_temp::<bool>(edit_values_id(id)))
        .is_some()
    {
        controls::open(ctx, id, Ask::EditValues, values);
    }
    if let Some(text) = controls::dialog(ctx, id, Ask::EditValues, &v.name) {
        // The empty lines at the end are not kept (SCH-06 V32).
        if text.trim_end_matches('\r') == values.trim_end_matches('\r') {
            return more;
        }
        let (vl, name) = (v.id, v.name.clone());
        let source = Source::Custom(text);
        match doc.db.set_value_list(&mut doc.file, vl, &name, &source) {
            Ok(()) => {
                *dirty = true;
                doc.related_cache.refresh(&doc.db);
            }
            Err(e) => editing::tell(ctx, e.to_string()),
        }
    }
    more
}

/// Field object `o` in `c`'s row is the one to focus
/// ([`objects::focus_id`]): asked for once.
fn focus_wanted(ctx: &egui::Context, c: &DrawCtx, o: &fmp12::layouts::LayoutObject) -> bool {
    let (wanted, row) = ctx.data(|d| {
        (
            d.get_temp::<u64>(objects::focus_id()),
            d.get_temp::<usize>(objects::focus_row_id()),
        )
    });
    let mine = c.current && wanted == Some(o.id) && row.is_none_or(|r| Some(r) == c.at.2);
    if mine {
        objects::focus_taken(ctx);
    }
    mine
}

/// One repetition of a field object.
/// The field object being edited, as scripts see it (CAL-34): its text
/// edit, the field with its occurrence and repetition, the object's name;
/// the object and its row's record.
#[derive(Clone)]
struct FocusedField(egui::Id, fmp12::scripts::FieldRef, String, (u64, RowKey));

/// The object being edited in a layout, in its row, with the objects it is
/// in, nearest first: (id, kind).
struct Held {
    row: RowKey,
    chain: Vec<(u64, u64)>,
}

impl Held {
    /// Whether `x`, drawn in `row` on the layout's record `outer`, is the
    /// object or holds it. A portal and what it is in are drawn once for all
    /// its rows.
    fn holds(&self, x: &fmp12::layouts::LayoutObject, outer: Option<usize>, row: RowKey) -> bool {
        let Some(i) = self.chain.iter().position(|c| c.0 == x.id) else {
            return false;
        };
        match self.chain.iter().position(|c| c.1 == 9) {
            Some(portal) if i >= portal => self.row.0.is_none() || self.row.0 == outer,
            _ => self.row == row,
        }
    }
}

/// The object with the keyboard, and its row.
fn edited_object(ctx: &egui::Context) -> Option<(u64, RowKey)> {
    let f: FocusedField = ctx.data(|d| d.get_temp(focused_key()))?;
    ctx.memory(|m| m.has_focus(f.0)).then_some(f.3)
}

fn focused_key() -> egui::Id {
    egui::Id::NULL.with("bc_focused_field")
}

/// The field object last edited, and the record of the row it was in.
fn focused_object(ctx: &egui::Context) -> Option<u64> {
    ctx.data(|d| d.get_temp::<FocusedField>(focused_key()))
        .map(|f| f.3.0)
}

/// The repetition of that field, when it is object `o`'s.
fn focused_rep(ctx: &egui::Context, o: u64) -> u32 {
    ctx.data(|d| d.get_temp::<FocusedField>(focused_key()))
        .filter(|f| f.3.0 == o)
        .map_or(1, |f| f.1.repetition.into())
}

fn focused_row(ctx: &egui::Context) -> Option<usize> {
    ctx.data(|d| d.get_temp::<FocusedField>(focused_key()))?
        .3
        .1
        .1
}

/// Remembers field object `o` (repetition `rep`) as the one being edited,
/// in row `row`.
fn note_focus(
    ctx: &egui::Context,
    id: egui::Id,
    o: &fmp12::layouts::LayoutObject,
    rep: u32,
    row: RowKey,
) {
    let Some((to, field, _)) = o.field else {
        return;
    };
    let f = fmp12::scripts::FieldRef {
        to: (to & 0xFFF) as u32,
        field: field as u32,
        repetition: u16::try_from(rep).unwrap_or(1),
    };
    let f = FocusedField(id, f, o.name.clone(), (o.id, row));
    ctx.data_mut(|d| d.insert_temp(focused_key(), f));
}

/// The object of editor `edit`, the one being edited, and its row's record;
/// none in Table view.
pub(crate) fn object_of(ctx: &egui::Context, edit: egui::Id) -> Option<(u64, Option<usize>)> {
    let f: FocusedField = ctx.data(|d| d.get_temp(focused_key()))?;
    (f.0 == edit).then_some((f.3.0, f.3.1.1))
}

/// [`object_of`] with its whole row.
fn object_row(ctx: &egui::Context, edit: egui::Id) -> Option<(u64, RowKey)> {
    let f: FocusedField = ctx.data(|d| d.get_temp(focused_key()))?;
    (f.0 == edit).then_some(f.3)
}

/// CAL-34: the field the user is in (it still has the keyboard), with its
/// object's name and its selection (0-based start, size).
fn app_focus(ctx: &egui::Context) -> Option<(fmp12::scripts::FieldRef, String, (usize, usize))> {
    let f: FocusedField = ctx.data(|d| d.get_temp(focused_key()))?;
    ctx.memory(|m| m.has_focus(f.0))
        .then(|| (f.1, f.2, editing::selection(ctx, f.0)))
}

/// Whether field object `o`, without a record, is in a portal's row and of
/// an occurrence beyond the portal's that typing does not create records
/// of. 🔸 One whose relationship does is not entered.
fn takes_draft(doc: &Doc, c: &DrawCtx, o: &fmp12::layouts::LayoutObject) -> bool {
    let (_, pto, row) = c.at;
    let to = o.field.map_or(0, |f| (f.0 & 0xFFF) as u32);
    pto != c.layout_to
        && row.is_some()
        && !doc.db.row_shows_layout(c.layout_to, pto, to)
        && doc.db.creates_related(pto, to).is_none()
}

/// What summary field `field` shows: the found set's value (FND-06 §2.3;
/// a running one up to the record), in a sub-summary the value of the
/// record's group, or for a field of another occurrence,
/// that of the records related to the layout's. In a portal row, a field
/// of the row's table: that of all the related records; of another one:
/// that of the records related to the row's.
fn summary_value(
    doc: &Doc,
    c: &DrawCtx,
    o: &fmp12::layouts::LayoutObject,
    (t, rec, field): (u32, usize, u32),
) -> calc::Value {
    let to = o.field.map_or(0, |f| (f.0 & 0xFFF) as u32);
    let (at_t, at_to, at_rec) = c.at;
    let own = to == at_to || t == at_t && !doc.db.is_related(at_to, to);
    if to == c.layout_to || own && at_to == c.layout_to {
        let (found, sort) = (c.found.records, c.found.sort);
        let sums = &doc.shown(t, found, c.sort).sums;
        return match c.over {
            SumOver::Group(level) => sums.of_group(&doc.db, (t, field), level, rec, found, sort),
            SumOver::Found => sums.total(&doc.db, (t, field), found),
            SumOver::Record => sums.at(&doc.db, (t, field), rec, found, sort),
        };
    }
    let (from, rec, to) = if own {
        (c.layout_to, c.record, at_to)
    } else {
        (at_to, at_rec, to)
    };
    let set = rec.map_or_else(Vec::new, |r| doc.related(from, r, to));
    engine::summarize(&doc.db, t, field, &set, &set)
}

/// The value field object `o` shows for repetition `rep` of `field` of
/// record `rec`: a calculation of the layout's own record sees the found
/// set (GetSummary).
fn drawn_value(
    doc: &Doc,
    c: &DrawCtx,
    o: &fmp12::layouts::LayoutObject,
    (t, rec, field, rep): (u32, usize, u32, u32),
) -> calc::Value {
    let def = doc.db.table(t).and_then(|x| x.field(field));
    if def.is_some_and(|f| f.kind == fmp12::schema::FieldKind::Summary) {
        return summary_value(doc, c, o, (t, rec, field));
    }
    let own = o.field.is_some_and(|f| (f.0 & 0xFFF) as u32 == c.layout_to);
    let found = (own && c.at.1 == c.layout_to).then_some(c.found);
    let v = doc.db.shown_value(t, rec, field, rep, found);
    v.unwrap_or_else(calc::Value::empty)
}

#[allow(clippy::too_many_arguments)]
fn draw_field(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    doc: &mut Doc,
    c: &DrawCtx,
    o: &fmp12::layouts::LayoutObject,
    lk: &Look,
    r: Rect,
    (t, record, field, rep): (u32, Option<usize>, u32, u32),
    request: &mut BTreeMap<u32, String>,
    dirty: &mut bool,
    events: &mut Vec<(u64, u16)>,
) {
    let key = engine::rep_key(field, rep);
    let def = doc.db.table(t).and_then(|x| x.field(field));
    let summary = def.is_some_and(|f| f.kind == fmp12::schema::FieldKind::Summary);
    // Neither is typed in.
    let is_calc = summary || def.is_some_and(|f| f.calc.is_some());
    let is_container = def.is_some_and(|f| f.data_type == fmp12::schema::DataType::Container);
    // LAY-08 §2.6: the text box; field text is drawn from the display list.
    let inner = display::text_box(lk, o.kind, r);
    let text = |painter: &egui::Painter, s: &str, lk: &Look| {
        display::draw(painter, o, lk, r, Some(s), false);
    };
    // LAY-02 v1.13 §2.11: field entry in this mode, select all on entry.
    use fmp12::layouts::field_flags as ff;
    use fmstore::layouts::FieldEntry;
    let entry = match (
        FieldEntry::of(o.field_flags, c.mode == Mode::Find),
        c.mode,
        record,
    ) {
        // A field set up as a button runs its action instead (`content`).
        (_, Mode::Browse, _) if o.button.is_some() => FieldEntry::ViewOnly,
        (FieldEntry::Calculated, Mode::Browse, Some(_)) => {
            let id = field_id(ui.scope_id(), o.id, c.row(), rep);
            let editing = ui.memory(|m| m.has_focus(id));
            if entry_allowed(doc, c, o, editing) {
                FieldEntry::Editable
            } else {
                FieldEntry::ViewOnly
            }
        }
        (e, ..) => e,
    };
    // « Prohibit modification » (SCH-03 v1.4 §2.8): entered and read only;
    // what would change it raises an alert.
    let prohibited =
        c.mode == Mode::Browse && entry == FieldEntry::Editable && doc.db.entry_refused(t, field);
    let entry = match entry {
        FieldEntry::Editable if prohibited => FieldEntry::Selectable,
        e => e,
    };
    let select_all = o.field_flags & ff::FO_SELECT_ALL != 0;
    match (c.mode, record) {
        (Mode::Find, _) if rep == 1 => {
            let plain = field;
            // Related fields: criteria keyed by their occurrence.
            let to = o.field.map_or(c.layout_to, |f| (f.0 & 0xFFF) as u32);
            let field = script::criterion_key(&doc.db, c.layout_to, to, field);
            let s = request.entry(field).or_default();
            let id = ui.scope_id().with(("find", o.id, field));
            // LAY-02 v1.15 §2.11.1 (X46): a placeholder shown in Find mode
            // is drawn grey in an empty request field: after the magnifier
            // while the field is not entered, alone once it is.
            let entered = ui.memory(|m| m.has_focus(id));
            // LAY-02 v1.21 §2.11 (E02–E04): *Défini par calcul* in Find
            // mode is a condition on entering the field, evaluated as the
            // user tries to; false, the field is not entered and a click
            // reaches the object under it. Nothing goes into the request.
            let by_calc = entry == FieldEntry::Calculated;
            let placeholder = o
                .placeholder
                .as_ref()
                .filter(|_| o.placeholder_in_find() && s.is_empty())
                .map(|l| doc.db.eval_tokens(l, c.at.0, c.at.1, None).to_text());
            if let Some(ph) = &placeholder {
                let mut l2 = lk.clone();
                l2.color = lk.placeholder.unwrap_or(Color32::from_gray(170));
                let mut at = r;
                if !entered && !by_calc {
                    at.min.x += 28.0;
                }
                display::draw(painter, o, &l2, at, Some(ph), false);
            }
            // *Visualisable uniquement*: no entry.
            if entry == FieldEntry::ViewOnly || by_calc && !entry_allowed(doc, c, o, entered) {
                text(painter, s, lk);
                return;
            }
            // VIS-09: the field with the insertion point has a blue
            // border; an empty one shows a grey magnifier at (17, 8).
            if ui.memory(|m| m.has_focus(id)) {
                let radius = lk.radius;
                painter.rect_stroke(
                    r,
                    radius,
                    Stroke::new(1.0, chrome::rgb(0x0091CE)),
                    StrokeKind::Inside,
                );
            } else if s.is_empty()
                && !by_calc
                && !(c.cell && matches!(o.display, 3 | 4) && o.value_list.is_some())
            {
                // E04: no magnifier on a *Défini par calcul* field, nor under
                // a cell's checkboxes or radio buttons.
                let (at, size) = match c.cell {
                    true => (Vec2::splat(2.5), 9.0),
                    false => (Vec2::new(17.0, 8.0), 11.0),
                };
                let g = Rect::from_min_size(r.min + at, Vec2::splat(size));
                chrome::glass(painter, g, chrome::rgb(0x979797));
            }
            // Checkbox and radio button sets stay sets in a find request.
            if let (3 | 4, Some(vl)) = (o.display, o.value_list) {
                let values = typed_items(&doc.db, (t, plain), doc.list_items(vl, None));
                let texts = typed_texts(&doc.db, (t, plain), doc.list_texts(vl, None));
                let items = (&values.0[..], &texts);
                if let Some(v) = ui
                    .push_id(id, |ui| {
                        controls::value_set(ui, lk, inner, o.display, items, s, None)
                    })
                    .inner
                {
                    *s = v;
                    events.push((o.id, event::OBJECT_MODIFY));
                }
            } else if let (2, Some(vl)) = (o.display, o.value_list) {
                // LAY-15 §2.7: a pop-up menu stays one too.
                let more = list_more(ui.ctx(), doc, o, id, dirty);
                let open = controls::pop_open(ui.ctx(), id);
                let list = match open {
                    true => typed_items(&doc.db, (t, plain), doc.list_items(vl, None)),
                    false => Default::default(),
                };
                let texts = typed_texts(&doc.db, (t, plain), doc.list_texts(vl, None));
                if entry == FieldEntry::Selectable {
                    text(painter, controls::shown(&texts, s), lk);
                    return;
                }
                if take_find_focus(ui.ctx(), o.id) {
                    ui.memory_mut(|m| m.request_focus(controls::pop_button(id)));
                }
                let arrow = o.field_flags & ff::ARROW != 0;
                let at = (id, inner, arrow, open);
                let (_, pick) = controls::pop_up(ui, lk, at, (&list, &texts, s), &more);
                let picked = match pick {
                    Some(controls::Pick::Value(v)) => Some(v),
                    Some(controls::Pick::Ask(a)) => {
                        ask(ui.ctx(), id, a, s);
                        None
                    }
                    None => None,
                };
                let other = controls::dialog(ui.ctx(), id, controls::Ask::Other, "");
                if let Some(v) = other.or(picked) {
                    *s = v;
                    events.push((o.id, event::OBJECT_MODIFY));
                }
            } else {
                // A drop-down list: typed in, or picked from its list.
                let list = o.value_list.filter(|_| o.display == 1).map(|vl| {
                    let more = list_more(ui.ctx(), doc, o, id, dirty);
                    let (items, auto) = drop_items(ui, doc, o, id, (vl, None));
                    ((typed_items(&doc.db, (t, plain), items), auto), more)
                });
                let keys = controls::drop_keys(ui, id);
                let before = menus::context::before_editor(ui, id);
                let at = display::edit_rect(o, lk, r, s);
                // *Sélectionnable uniquement*: selected, not typed in.
                let shown = s.clone();
                let mut ro = shown.as_str();
                let buf: &mut dyn egui::TextBuffer = if entry == FieldEntry::Selectable {
                    &mut ro
                } else {
                    s
                };
                let ed = lk
                    .edit(buf)
                    .id(id)
                    .lock_focus(o.field_flags & ff::FO_NEXT_TAB == 0);
                let e = display::put_editor(ui, (id, inner), at, ed);
                if e.gained_focus() && select_all {
                    select_all_text(ui.ctx(), id, shown.chars().count());
                }
                // SCR-04 §2.3: the object triggers set for Find mode, as
                // Browse mode's below.
                let was = id.with("before");
                if take_find_focus(ui.ctx(), o.id) {
                    e.request_focus();
                }
                if e.gained_focus() {
                    ui.data_mut(|d| d.insert_temp(was, shown.clone()));
                    events.push((o.id, event::OBJECT_ENTER));
                }
                if e.changed() && entry != FieldEntry::Selectable {
                    events.push((o.id, event::OBJECT_MODIFY));
                }
                menus::context::after_editor(ui, &e, before);
                if let Some(((list, auto), more)) = &list {
                    let editable = entry != FieldEntry::Selectable;
                    if e.lost_focus()
                        && let Some(v) = controls::take_completed(ui.ctx(), id, s)
                    {
                        *s = v;
                    }
                    if *auto
                        && editable
                        && e.changed()
                        && let Some(done) = controls::completion(ui, id, list, s, String::clone)
                    {
                        let typed = s.chars().count();
                        s.clone_from(&done.0);
                        controls::completed(ui.ctx(), id, typed, done);
                    }
                    let at = (id, [inner; 2], o.field_flags, true);
                    let keys = (&keys[..], file_language(doc));
                    match controls::drop_list(ui, &e, at, (list, s.as_str()), keys, more) {
                        Some(controls::Pick::Ask(a)) => ask(ui.ctx(), id, a, s),
                        Some(controls::Pick::Value(v)) => {
                            if editable {
                                set_cursor(ui.ctx(), id, v.chars().count());
                                *s = v;
                                events.push((o.id, event::OBJECT_MODIFY));
                            }
                            controls::leave(ui.ctx(), id);
                        }
                        None => {}
                    }
                }
                let focus = toolbar::Focus {
                    id,
                    record: None,
                    find: Some(field),
                };
                let info = menus::context::object_field(&doc.db, o, plain);
                menus::context::offer_field(&e, focus, plain, info.as_ref(), lk.font().size);
                if e.has_focus() {
                    toolbar::set_focus(
                        ui.ctx(),
                        toolbar::Focus {
                            id,
                            record: None,
                            find: Some(field),
                        },
                    );
                    note_focus(ui.ctx(), id, o, rep, (None, None));
                }
                let left = (e.lost_focus())
                    .then(|| ui.data_mut(|d| d.remove_temp::<String>(was)))
                    .flatten();
                if let Some(was) = left {
                    let row = c.left_row();
                    if was != *s {
                        let v = egui::Id::NULL.with(("bc_validate", o.id));
                        let m = modified_id((t, usize::MAX, field));
                        ui.data_mut(|d| d.insert_temp(v, (id, m, row)));
                        events.push((o.id, event::OBJECT_VALIDATE));
                        events.push((o.id, event::OBJECT_SAVE));
                    }
                    let x = egui::Id::NULL.with(("bc_exit", o.id));
                    ui.data_mut(|d| d.insert_temp(x, (id, row)));
                    events.push((o.id, event::OBJECT_EXIT));
                }
            }
        }
        // LAY-02 §2.12: a portal row's field with no related record, that no
        // relationship makes, takes the typing and loses it at the commit,
        // without a message.
        (Mode::Browse, None)
            if entry == FieldEntry::Editable
                && matches!(o.display, 0 | 1)
                && !is_calc
                && !is_container
                && takes_draft(doc, c, o)
                && doc.db.field_access(t, field) == fmp12::security::MODIFIABLE =>
        {
            let id = field_id(ui.scope_id(), o.id, c.row(), rep);
            if focus_wanted(ui.ctx(), c, o) {
                ui.memory_mut(|m| m.request_focus(id));
            }
            let mut s = c.drafts.borrow().get(&id).cloned().unwrap_or_default();
            let at = display::edit_rect(o, lk, r, &s);
            let e = display::put_editor(ui, (id, r), at, lk.edit(&mut s).id(id));
            if e.changed() {
                c.drafts.borrow_mut().insert(id, s);
            }
            // Its row is the active one.
            if e.gained_focus() {
                events.push((o.id, event::OBJECT_ENTER));
            }
            if e.has_focus() {
                note_focus(ui.ctx(), id, o, rep, c.row());
            }
            if e.lost_focus() {
                let x = egui::Id::NULL.with(("bc_exit", o.id));
                ui.data_mut(|d| d.insert_temp(x, (id, c.left_row())));
                events.push((o.id, event::OBJECT_EXIT));
            }
        }
        (Mode::Find | Mode::Layout | Mode::Preview, _) | (Mode::Browse, None) => {}
        // FileMaker draws <No Access> for a field the account cannot see.
        (Mode::Browse, Some(rec)) if !doc.db.can_see(t, rec, field) => {
            text(painter, tr(engine::NO_ACCESS_TEXT), lk);
        }
        (Mode::Browse, Some(rec)) if is_container => {
            let v = doc.db.value_rep(t, rec, field, rep);
            let folder = doc.path.as_deref().and_then(std::path::Path::parent);
            // Scoped by object and row: a field shown twice is two widgets.
            let drawn = ui.push_id((o.id, c.row()), |ui| {
                let target = (t, rec, field, rep);
                if entry != FieldEntry::ViewOnly && !is_calc {
                    let id = container::id(ui, target);
                    // New Record: only if it is the tab order's first.
                    let first = ui.data(|d| d.get_temp(find_focus_id())) == Some(o.id);
                    let new = c.current && first && take_find_focus(ui.ctx(), o.id);
                    if focus_wanted(ui.ctx(), c, o) || new {
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                    let row = c.left_row();
                    container::enter(ui, target, |ev| {
                        let x = egui::Id::NULL.with(("bc_exit", o.id));
                        if ev == event::OBJECT_EXIT {
                            ui.data_mut(|d| d.insert_temp(x, (id, row)));
                        }
                        events.push((o.id, ev));
                    });
                    if ui.memory(|m| m.has_focus(id)) {
                        note_focus(ui.ctx(), id, o, rep, c.row());
                    }
                }
                container::draw(ui, painter, lk, r, &v, target, folder)
            });
            if let Some(a) = drawn.inner
                && let was = doc.db.table(t).and_then(|x| x.records.get(rec).cloned())
                && container::perform(ui.ctx(), &mut doc.db, a, (t, rec, field, rep), folder)
            {
                if (t, Some(rec)) != (c.table, c.record) {
                    records::note_line(ui.ctx(), &doc.db, (t, rec), was);
                }
                typed(ui.ctx(), t, dirty);
            }
        }
        // Calculations, and fields the privileges make read-only.
        (Mode::Browse, Some(rec))
            if is_calc
                || entry == FieldEntry::ViewOnly
                || !doc.db.can_edit_field(t, rec, field) =>
        {
            // APP-10 C15: a calculation has the field's menu.
            if is_calc && !summary && entry != FieldEntry::ViewOnly {
                let focus = toolbar::Focus {
                    id: ui.scope_id().with(("field", o.id, rec, rep)),
                    record: Some((t, rec, key)),
                    find: None,
                };
                let info = menus::context::object_field(&doc.db, o, field);
                menus::context::over_calculation(ui, r, focus, field, info, lk.font().size);
            }
            let value = drawn_value(doc, c, o, (t, rec, field, rep));
            if controls::concealed(o) {
                text(painter, controls::bullets(&value.to_text()), lk);
                return;
            }
            // Its list shows as in a field that can be entered (FileMaker
            // Pro 26).
            if let (2..=4, Some(vl)) = (o.display, o.value_list) {
                let seen_from = c.at.2.map(|r| (c.at.1, r));
                let (s, texts) = (doc.db.plain_text(&value), doc.list_texts(vl, seen_from));
                if o.display > 2 {
                    let set = (&doc.list_items(vl, seen_from).0[..], &texts);
                    return controls::paint_set(painter, lk, inner, o.display, set, &s);
                }
                if let Some(s) = texts.get(&*s) {
                    return text(painter, s, lk);
                }
            }
            match objects::formatted(doc, o, &value, doc.db.stored_rep(t, rec, field, rep)) {
                Some((s, color)) => {
                    let mut l2 = lk.clone();
                    l2.color = color.unwrap_or(lk.color);
                    text(painter, &s, &l2);
                }
                None => text(painter, &doc.db.plain_text(&value), lk),
            }
        }
        (Mode::Browse, Some(rec)) => {
            // Placeholder text (a calculation, usually a literal).
            let placeholder = o
                .placeholder
                .as_ref()
                .map(|l| doc.db.eval_tokens(l, c.at.0, c.at.1, c.at.2).to_text());
            let tip = o
                .tooltip
                .as_ref()
                .map(|l| doc.db.eval_tokens(l, c.at.0, c.at.1, c.at.2).to_text());
            // Data formats show while the field is not being edited.
            let edit_id = field_id(ui.scope_id(), o.id, c.row(), rep);
            // (Its editor is drawn once more after it: it tells the field is
            // left, which the formatted text does not.)
            let entered = ui.data(|d| d.get_temp::<String>(edit_id.with("before")));
            let shown = if ui.memory(|m| m.has_focus(edit_id))
                || controls::concealed(o)
                || entered.is_some()
            {
                None
            } else {
                let stored = doc.db.stored_rep(t, rec, field, rep);
                objects::formatted(doc, o, &doc.db.value_rep(t, rec, field, rep), stored)
            };
            if focus_wanted(ui.ctx(), c, o) {
                ui.memory_mut(|m| m.request_focus(edit_id));
            }
            // APP-12 §2.3: a Find/Replace match, selected in the field.
            type Sel = (u64, usize, usize, usize);
            if let Some((_, _, a, b)) = ui
                .ctx()
                .data(|d| d.get_temp::<Sel>(objects::select_id()))
                .filter(|s| s.0 == o.id && s.1 == rec && rep == 1)
            {
                ui.ctx().data_mut(|d| d.remove::<Sel>(objects::select_id()));
                use egui::text::{CCursor, CCursorRange};
                let mut st = egui::TextEdit::load_state(ui.ctx(), edit_id).unwrap_or_default();
                let range = CCursorRange::two(CCursor::new(a), CCursor::new(b));
                st.cursor.set_char_range(Some(range));
                st.store(ui.ctx(), edit_id);
                ui.memory_mut(|m| m.request_focus(edit_id));
            }
            // Pop-up menus and drop-down lists offer their value list.
            // So do checkbox sets and radio button sets.
            // A closed list does not need them: they are read again after
            // each change of the data.
            let button = controls::pop_button(edit_id);
            // LAY-15: a drop-down list is typed in, its list under it.
            let drops = o.display == 1 && o.value_list.is_some();
            let open = o.display == 2 && controls::pop_open(ui.ctx(), edit_id);
            let (mut auto, lang) = (false, file_language(doc));
            // A list of related values only: those of this record or row.
            let seen_from = c.at.2.map(|r| (c.at.1, r));
            let choices = match (o.display, o.value_list) {
                (1, Some(vl)) => {
                    let (list, on) = drop_items(ui, doc, o, edit_id, (vl, seen_from));
                    auto = on && entry != FieldEntry::Selectable;
                    Some(list)
                }
                (2, Some(_)) if !open => Some(Default::default()),
                (1..=4, Some(vl)) => Some(doc.list_items(vl, seen_from)),
                _ => None,
            };
            // Those with a second field show it. (FileMaker Pro 26: not a
            // drop-down list, which shows the value it holds.)
            let texts = match (o.display, o.value_list) {
                (2..=4, Some(vl)) => doc.list_texts(vl, seen_from),
                _ => Default::default(),
            };
            // A drop-down calendar writes the day in the file's date format.
            let calendar = (o.display == 6).then(|| doc.db.locale.clone());
            // Edit boxes set to auto-complete offer the values entered in
            // other records while the field is being edited (or the list
            // is under the pointer, so that a click can reach it).
            let list_id = edit_id.with("complete");
            let completions = if o.display == 0
                && !prohibited
                && o.field_flags & fmp12::layouts::field_flags::AUTO_COMPLETE != 0
                && (ui.memory(|m| m.has_focus(edit_id))
                    || ui.data(|d| d.get_temp::<bool>(list_id)).unwrap_or(false))
            {
                let typed = doc.db.field_text(t, rec, field, rep);
                doc.completions(t, field, &typed)
            } else {
                Vec::new()
            };
            // "Other…" (`field_flags::OTHER`), its dialog's answer, and
            // "Edit…" (`field_flags::EDIT_VALUES`).
            use fmp12::layouts::field_flags as ff;
            let ask_id = edit_id;
            let allow_other = o.field_flags & ff::OTHER != 0 && choices.is_some() && !drops;
            let typed = allow_other
                .then(|| controls::dialog(ui.ctx(), ask_id, controls::Ask::Other, ""))
                .flatten();
            let more = list_more(ui.ctx(), doc, o, ask_id, dirty);
            let (choices, dropped) = if drops {
                (None, choices)
            } else {
                (choices, None)
            };
            let mut changed = false;
            let mut left = false;
            // LAY-03 v1.12 V66: under the system's settings a date, time
            // or timestamp is edited in the system's form; the text typed
            // is read in it when the field is left. So is a number, where
            // the decimal separators differ (LOC-01 §3.4).
            let sys_loc = system_type(&doc.db, t, field).map(|d| (d, doc.db.locale.clone()));
            let mut read = !calc::functions::use_system_formats().0;
            // The day picked in the drop-down calendar, in the file's form.
            let mut day_picked = None;
            // While its refusal alert is open the field is not left.
            let refusing = refusing(ui, edit_id);
            let mut edit_before = None;
            let mut start = None;
            let info = menus::context::object_field(&doc.db, o, field);
            // APP-11: the value's style runs, drawn, and kept while typing.
            let styled = doc.db.styled_rep(t, rec, field, rep);
            // Nothing counts as changed unless the text is, below.
            let mut wrote = false;
            if let Some(s) = doc.db.table_mut(t, rec).and_then(|x| x.raw_edit(rec, key)) {
                let before = s.clone();
                start = Some(before.clone());
                match choices {
                    Some(list) => {
                        let list = &list;
                        let values = &list.0;
                        let texts = &texts;
                        let mut picked = typed
                            .as_deref()
                            .map(|v| controls::with_other(o.display, s, values, v));
                        if o.display >= 3 {
                            let other = allow_other.then_some(ask_id);
                            let items = (&values[..], texts);
                            if let Some(v) = ui
                                .push_id(edit_id, |ui| {
                                    controls::value_set(ui, lk, inner, o.display, items, s, other)
                                })
                                .inner
                            {
                                picked = Some(v);
                                // Tab goes on from it.
                                // ponytail: not in a portal, whose row Tab
                                // would take from the field before.
                                if c.row().0.is_none() {
                                    ui.data_mut(|d| d.insert_temp(pop_up_in_id(), o.id));
                                }
                            }
                        } else if entry == FieldEntry::Selectable && !prohibited {
                            // LAY-02 v1.17 §2.11.2: a selectable-only pop-up
                            // menu is entered by a click (focus ring), no
                            // menu opens.
                            text(painter, controls::shown(texts, s), lk);
                            let r = ui.interact(inner, edit_id, egui::Sense::click());
                            if r.clicked() {
                                r.request_focus();
                            }
                            // By Tab too.
                            if r.gained_focus() {
                                events.push((o.id, event::OBJECT_ENTER));
                            }
                            if r.has_focus() {
                                note_focus(ui.ctx(), edit_id, o, rep, c.row());
                                painter.rect_stroke(
                                    r.rect,
                                    lk.radius,
                                    Stroke::new(1.0, chrome::rgb(0x0091CE)),
                                    StrokeKind::Inside,
                                );
                            }
                        } else {
                            let arrow = o.field_flags & ff::ARROW != 0;
                            let at = (edit_id, inner, arrow, open);
                            let (r, pick) = controls::pop_up(ui, lk, at, (list, texts, s), &more);
                            match pick {
                                Some(controls::Pick::Value(v)) => picked = Some(v),
                                Some(controls::Pick::Ask(a)) => ask(ui.ctx(), ask_id, a, s),
                                None => {}
                            }
                            if ui.memory(|m| m.has_focus(button)) {
                                ui.data_mut(|d| d.insert_temp(pop_up_in_id(), o.id));
                            }
                            if entry == FieldEntry::Selectable && r.clicked() {
                                events.push((o.id, event::OBJECT_ENTER));
                            }
                        }
                        // v1.17 §2.11.2: selectable only, no list control
                        // changes the field (view only has no control).
                        if prohibited && picked.is_some() {
                            // 🔸 The controls were not observed.
                            editing::refuse(ui.ctx(), None);
                        }
                        if let Some(v) = picked.filter(|_| entry != FieldEntry::Selectable) {
                            *s = v;
                            changed = true;
                            left = true;
                            events.push((o.id, event::OBJECT_MODIFY));
                        }
                    }
                    None => {
                        let focused = ui.memory(|m| m.has_focus(edit_id));
                        let keys = controls::drop_keys(ui, edit_id);
                        let held = system_edit(ui, edit_id, s, sys_loc.as_ref());
                        // The edit box's text, before what is typed now.
                        let boxed = s.clone();
                        if let Some(ph) = placeholder.as_ref().filter(|_| s.is_empty()) {
                            let mut l2 = lk.clone();
                            // LAY-04 v1.2 §2.6: the placeholder state's colour.
                            l2.color = lk.placeholder.unwrap_or(Color32::from_gray(170));
                            text(painter, ph, &l2);
                        }
                        let sel = editing::selection(ui.ctx(), edit_id);
                        let r = match &shown {
                            Some((shown, color)) => {
                                let mut l2 = lk.clone();
                                l2.color = color.unwrap_or(lk.color);
                                // APP-11 §2.4: a styled number or date shows
                                // formatted, in the style of its first run.
                                match styled.as_ref().filter(|_| color.is_none()) {
                                    Some(st) => l2.paint_value(painter, r, &st.whole(shown)),
                                    None => text(painter, shown, &l2),
                                }
                                let click = ui.interact(
                                    inner,
                                    edit_id.with("formatted"),
                                    egui::Sense::click(),
                                );
                                if click.clicked() {
                                    ui.memory_mut(|m| m.request_focus(edit_id));
                                }
                                click
                            }
                            // The display list draws the text; the editor
                            // shows its own only while it has the focus.
                            None => {
                                let concealed = controls::concealed(o);
                                if !focused {
                                    match styled.as_ref().filter(|st| !concealed && st.text == *s) {
                                        Some(st) => lk.paint_value(painter, r, st),
                                        None if concealed => {
                                            text(painter, controls::bullets(s), lk)
                                        }
                                        None => text(painter, s, lk),
                                    }
                                }
                                // APP-11: while typing, the runs as they are.
                                let mut runs_lay = styled
                                    .clone()
                                    .filter(|_| !concealed)
                                    .map(|st| lk.value_layouter(st));
                                // LOC-03: questionable words underlined while typing.
                                let h = [egui::Align::Min, egui::Align::Center, egui::Align::Max];
                                let mut spell = spelling_ui::layouter(
                                    lk.font(),
                                    lk.color,
                                    h[lk.align as usize],
                                );
                                if prohibited {
                                    editing::refuse_entry(ui, edit_id, o.field_flags);
                                }
                                // LAY-15 §2.5: Return accepts a completion.
                                if let Some(v) = controls::return_completes(ui, edit_id, s) {
                                    if v != *s {
                                        *s = v;
                                        changed = true;
                                        events.push((o.id, event::OBJECT_MODIFY));
                                    }
                                    set_cursor(ui.ctx(), edit_id, s.chars().count());
                                }
                                // LAY-02 v1.15 §2.11.1 (X44, X45).
                                if entry != FieldEntry::Selectable
                                    && typed_breaks(ui, edit_id, o.field_flags, s)
                                {
                                    changed = true;
                                    events.push((o.id, event::OBJECT_MODIFY));
                                }
                                // LAY-08 §2.3: the lines of an edit box stay
                                // where they are drawn while it is edited.
                                let (line, breaks) = display::edit_place(o, lk, r, s);
                                let one_line =
                                    concealed || c.cell || o.display > 1 || c.mode != Mode::Browse;
                                let several = !one_line
                                    && match styled.as_ref().and_then(|st| st.fit(s)) {
                                        Some(st) => lines::several(ui.ctx(), lk, r, &st),
                                        None => breaks,
                                    };
                                let at = if several {
                                    lines::room(ui, (o, lk, r))
                                } else {
                                    line
                                };
                                let spells = focused
                                    && !concealed
                                    && spelling_ui::underline_on()
                                    && o.field_flags & ff::FO_NO_SPELL == 0;
                                let scrolled = lines::scrolled(ui, edit_id, focused);
                                let mut lines_lay = several.then(|| {
                                    let st = styled.clone();
                                    let on = (focused, spells);
                                    lines::layouter((o, lk, r), at, st, on, scrolled)
                                });
                                // LAY-02 v1.13 §2.11: *Sélectionnable
                                // uniquement* edits a copy (read only).
                                let shown = s.clone();
                                let mut ro = shown.as_str();
                                let buf: &mut dyn egui::TextBuffer =
                                    if entry == FieldEntry::Selectable {
                                        &mut ro
                                    } else {
                                        s
                                    };
                                let mut ed = lk
                                    .edit(buf)
                                    .id(edit_id)
                                    .password(concealed)
                                    .lock_focus(o.field_flags & ff::FO_NEXT_TAB == 0);
                                if let Some(lay) = lines_lay.as_mut() {
                                    ed = ed.align(egui::Align2::LEFT_TOP).layouter(lay);
                                } else if !focused {
                                    ed = ed.text_color(Color32::TRANSPARENT);
                                } else if let Some(lay) = runs_lay.as_mut() {
                                    ed = ed.layouter(lay);
                                } else if spells {
                                    ed = ed.layouter(&mut spell);
                                }
                                let before = menus::context::before_editor(ui, edit_id);
                                let higher = c.grow.is_some_and(|g| g.more > 0.0);
                                let hit = if higher { r } else { inner };
                                let resp = display::put_editor(ui, (edit_id, hit), at, ed);
                                menus::context::after_editor(ui, &resp, before);
                                // A press at the edge of a box that has grown
                                // is not one on what it covers: the field
                                // stays entered.
                                if higher
                                    && focused
                                    && ui.input(|i| i.pointer.any_pressed())
                                    && let Some(p) = resp.interact_pointer_pos()
                                    && !at.contains(p)
                                {
                                    resp.request_focus();
                                    ui.data_mut(|d| d.insert_temp(edit_id.with("click_at"), p));
                                }
                                // New Record: the first field takes the focus.
                                if (entry != FieldEntry::Selectable || prohibited)
                                    && c.current
                                    && take_find_focus(ui.ctx(), o.id)
                                {
                                    resp.request_focus();
                                }
                                // LAY-06 v1.9 V32: a rotated field entered by
                                // a click: as if the click were in this box,
                                // before the nearest character on its line,
                                // at the end below it.
                                let click = edit_id.with("click_at");
                                if let Some(p) = ui.data_mut(|d| d.remove_temp::<Pos2>(click)) {
                                    let n = s.chars().count();
                                    let i = if let Some(lay) = lines_lay.as_mut() {
                                        lay(ui, &*s, 0.0).cursor_from_pos(p - at.min).index.0
                                    } else if p.y <= at.bottom() {
                                        let g = ui.painter().layout_no_wrap(
                                            s.clone(),
                                            lk.font(),
                                            lk.color,
                                        );
                                        let w = g.size().x;
                                        let x0 =
                                            [at.left(), at.center().x - w / 2.0, at.right() - w]
                                                [lk.align as usize];
                                        let y = g.size().y / 2.0;
                                        g.cursor_from_pos(Vec2::new(p.x - x0, y)).index.0.min(n)
                                    } else {
                                        n
                                    };
                                    set_cursor(ui.ctx(), edit_id, i);
                                }
                                let g = (lines_lay.as_mut().filter(|_| focused))
                                    .map(|lay| lay(ui, &*s, 0.0));
                                let below = c.grow.map_or(0.0, |g| g.below);
                                if let Some(g) = &g {
                                    let at = at.with_max_y(at.bottom() + below);
                                    lines::follow(ui, edit_id, at, scrolled, g);
                                }
                                if focused && c.grow.is_some() {
                                    let around = r.height() - inner.height();
                                    lines::needs(ui.ctx(), edit_id, g.as_deref(), around);
                                }
                                resp
                            }
                        };
                        let focus = toolbar::Focus {
                            id: edit_id,
                            record: Some((t, rec, key)),
                            find: None,
                        };
                        let size = lk.font().size;
                        menus::context::offer_field(&r, focus, field, info.as_ref(), size);
                        // The edit box holds the system's form.
                        let form = |v: &String| match &sys_loc {
                            Some((d, loc)) if held.is_some() => system_form(v, *d, loc),
                            _ => v.clone(),
                        };
                        if let Some(list) = &dropped {
                            let higher = c.grow.map_or(0.0, |g| g.more);
                            let own = inner.with_max_y(inner.bottom() - higher);
                            let (other, picked) = after_drop_down(
                                ui,
                                &r,
                                (edit_id, [inner, own], o.field_flags, true),
                                (list, auto),
                                (&keys[..], lang),
                                &more,
                                ((t, rec, key), s),
                                (boxed.clone(), sel),
                                form,
                                (prohibited, entry == FieldEntry::Selectable),
                            );
                            changed |= other;
                            if picked {
                                events.push((o.id, event::OBJECT_MODIFY));
                            }
                        }
                        // Drop-down calendar (the icon: bit 0x400).
                        if let Some(loc) = &calendar {
                            let icon = o.field_flags & ff::ARROW != 0;
                            let icon = icon.then_some((painter, lk.color));
                            let at = (edit_id, inner, r.has_focus());
                            let loc = (loc, held.is_some());
                            day_picked = after_calendar(ui, at, icon, s, loc, form, prohibited);
                            if day_picked.is_some() {
                                changed = true;
                                left = true;
                                events.push((o.id, event::OBJECT_MODIFY));
                            }
                        }
                        if let Some(tip) = &tip {
                            r.clone().on_hover_text(tip.as_str());
                        }
                        let was = edit_id.with("before");
                        // Back after a cancelled OnObjectValidate: no OnObjectEnter.
                        let back = edit_id.with("refocus");
                        // (egui does not say so of a focus asked for in an
                        // earlier frame: a formatted value clicked, a line
                        // just made in a portal.)
                        let entering = r.gained_focus()
                            || r.has_focus() && ui.data(|d| d.get_temp::<String>(was)).is_none();
                        if entering {
                            ui.data_mut(|d| d.insert_temp(edit_id.with("entered"), true));
                            let made = edit_id.with("made");
                            let made = ui.data_mut(|d| d.remove_temp::<bool>(made)).is_some();
                            let returning = ui.data_mut(|d| d.remove_temp::<bool>(back)).is_some();
                            if select_all && (r.gained_focus() || !made && !returning) {
                                select_all_text(ui.ctx(), edit_id, s.chars().count());
                            }
                            if !returning {
                                events.push((o.id, event::OBJECT_ENTER));
                            }
                            ui.data_mut(|d| d.insert_temp(was, before.clone()));
                        }
                        if r.has_focus() {
                            toolbar::set_focus(
                                ui.ctx(),
                                toolbar::Focus {
                                    id: edit_id,
                                    record: Some((t, rec, key)),
                                    find: None,
                                },
                            );
                            note_focus(ui.ctx(), edit_id, o, rep, c.row());
                            // APP-11: the field's own style, the runs' context.
                            textstyle::remember(ui.ctx(), edit_id, lk);
                        }
                        // egui can report the loss twice: the field is left once.
                        let leaving = (r.lost_focus() && !refusing)
                            .then(|| ui.data_mut(|d| d.remove_temp::<String>(was)))
                            .flatten();
                        // Not drawn when it was left: the format is back.
                        if !(r.has_focus() || r.lost_focus() || refusing) {
                            ui.data_mut(|d| d.remove::<String>(was));
                        }
                        // (egui says so of a read-only text too.)
                        if r.changed() && entry != FieldEntry::Selectable {
                            changed = true;
                            events.push((o.id, event::OBJECT_MODIFY));
                            let after = (s.clone(), editing::selection(ui.ctx(), edit_id));
                            editing::record(ui.ctx(), (t, rec, key), (boxed.clone(), sel), after);
                        }
                        let mut over = false;
                        if !completions.is_empty() {
                            // ponytail: picked with the mouse only, no arrow keys.
                            let shown = egui::Area::new(list_id)
                                .order(egui::Order::Foreground)
                                .fixed_pos(phone::to_global(ui) * inner.left_bottom())
                                .show(ui.ctx(), |ui| {
                                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                                        ui.set_min_width(inner.width());
                                        completions
                                            .iter()
                                            .take(12)
                                            .find(|v| ui.selectable_label(false, *v).clicked())
                                            .cloned()
                                    })
                                });
                            over = shown.response.contains_pointer();
                            if let Some(v) = shown.inner.inner {
                                *s = form(&v);
                                changed = true;
                                left = true;
                                over = false;
                                events.push((o.id, event::OBJECT_MODIFY));
                            }
                        }
                        ui.data_mut(|d| d.insert_temp(list_id, over));
                        if r.lost_focus() {
                            left = true;
                        }
                        // Clicking the refusal alert leaves nothing.
                        left &= !refusing;
                        let edit = (edit_id, (t, rec, key), focused, refusing);
                        if let Some(b) = system_edit_end(ui, edit, s, held, &mut left, &mut changed)
                        {
                            edit_before = Some(b);
                            read = true;
                            if let Some(v) = day_picked {
                                *s = v;
                                read = false;
                            }
                        }
                        if leaving.is_some() {
                            // A portal's row, to go back to (`keep_field`).
                            let row = c.left_row();
                            // A modified field: OnObjectValidate (which can
                            // keep the focus in it), then OnObjectSave.
                            let m = modified_id((t, rec, key));
                            if changed || ui.data(|d| d.get_temp::<bool>(m)).is_some() {
                                let v = egui::Id::NULL.with(("bc_validate", o.id));
                                ui.data_mut(|d| d.insert_temp(v, (edit_id, m, row)));
                                events.push((o.id, event::OBJECT_VALIDATE));
                                events.push((o.id, event::OBJECT_SAVE));
                            }
                            let x = egui::Id::NULL.with(("bc_exit", o.id));
                            ui.data_mut(|d| d.insert_temp(x, (edit_id, row)));
                            events.push((o.id, event::OBJECT_EXIT));
                        }
                        edit_before = edit_before.or(leaving);
                    }
                }
                wrote = *s != before;
            }
            if wrote && let Some(tb) = doc.db.table_mut(t, rec) {
                tb.changed_at(rec, key);
            }
            if changed {
                self::typed(ui.ctx(), t, dirty);
                let global = doc.db.table(t).is_some_and(|x| x.is_global(key));
                // A related record: open with the layout's, as it was.
                if (t, Some(rec)) != (c.table, c.record) && !global {
                    let was = doc.db.table(t).and_then(|x| x.records.get(rec).cloned());
                    let was = was.map(|mut x| {
                        x.values.insert(key, start.clone().unwrap_or_default());
                        x
                    });
                    records::note_line(ui.ctx(), &doc.db, (t, rec), was);
                }
                // APP-11: the runs follow the text typed.
                if let Some(tb) = doc.db.table_mut(t, rec) {
                    let st = tb.styled(rec, key);
                    tb.set_styled(rec, key, st);
                }
                // A global's value is the table's: the record is neither
                // opened nor stamped (REC-02 §2.2; [`commit_field`]).
                if !global {
                    doc.db.touch(t, rec);
                }
            }
            let state = (changed, left, read, refusing);
            let edit = (edit_id, edit_before, start, sys_loc.as_ref());
            commit_entry(ui.ctx(), &mut doc.db, (t, rec, key), state, edit);
        }
    }
}

/// A record of table `t` was typed into: this file is to be written, or,
/// for another file's record, its commit writes that file.
pub(crate) fn typed(ctx: &egui::Context, t: u32, dirty: &mut bool) {
    if fmp12::graph::external_source(t).is_some() {
        ctx.data_mut(|d| d.insert_temp(foreign_typed_id(), true));
    } else {
        *dirty = true;
    }
}

fn foreign_typed_id() -> egui::Id {
    egui::Id::NULL.with("bc_foreign_typed")
}

/// Set by a pop-up menu drawn this frame that has the keyboard.
fn pop_up_in_id() -> egui::Id {
    egui::Id::NULL.with("bc_pop_up_in")
}

/// Set by a field drawn this frame when its typing went to a global.
fn global_typed_id() -> egui::Id {
    egui::Id::NULL.with("bc_global_typed")
}

pub(crate) use engine::format::edit_text as system_form;

/// The type of `field` of `table` when its values are typed and shown in
/// another form than they are stored in: under the system's settings a date,
/// a time or a timestamp, and a number whose decimal separator differs or,
/// the computer's formats not being known, may be either.
pub(crate) fn system_type(
    db: &Database,
    table: u32,
    field: u32,
) -> Option<fmp12::schema::DataType> {
    use fmp12::schema::DataType as Dt;
    let ty = db.table(table)?.field(field)?.data_type;
    let decimal = || {
        calc::functions::system_locale().decimal_sep != db.locale.decimal
            || calc::functions::computer_locale().is_none()
    };
    let other = match ty {
        Dt::Date | Dt::Time | Dt::Timestamp => true,
        Dt::Number => decimal(),
        _ => false,
    };
    (other && calc::functions::use_system_formats().0).then_some(ty)
}

/// The items of a value list as criteria on `field` of `table` are typed.
fn typed_items(db: &Database, (table, field): (u32, u32), items: memo::Items) -> memo::Items {
    let Some(ty) = system_type(db, table, field) else {
        return items;
    };
    let form = |v: &String| system_form(v, ty, &db.locale);
    // (A row without a text of its own shows its value.)
    let texts = |all: &[String]| {
        let rows = items.0.iter().zip(all);
        rows.map(|(v, l)| if v == l { form(v) } else { l.clone() })
            .collect()
    };
    let values = items.0.iter().map(form).collect();
    Rc::new((values, texts(&items.1), items.2.clone(), texts(&items.3)))
}

/// [`typed_items`] for what a field shows for them.
fn typed_texts(db: &Database, (table, field): (u32, u32), texts: memo::Texts) -> memo::Texts {
    let Some(ty) = system_type(db, table, field) else {
        return texts;
    };
    let form = |v: &String| system_form(v, ty, &db.locale);
    Rc::new(texts.iter().map(|(v, l)| (form(v), l.clone())).collect())
}

/// The record's date, time or timestamp being edited in the system's form
/// (LAY-03 v1.12 V66), `sys_loc` its type and the file's locale: before
/// the editor, `s` (the record's text) becomes the edit box's text, kept
/// with the form it started from while edited. Returns the record's text
/// and that form, for [`system_edit_end`].
pub(crate) fn system_edit(
    ui: &egui::Ui,
    edit_id: egui::Id,
    s: &mut String,
    sys_loc: Option<&(fmp12::schema::DataType, fmp12::schema::Locale)>,
) -> Option<(String, String)> {
    let (dt, loc) = sys_loc?;
    let focused = ui.memory(|m| m.has_focus(edit_id));
    let kept = ui.data(|d| d.get_temp::<(String, String)>(edit_id.with("system_form")));
    if !focused && kept.is_none() {
        return None;
    }
    let (init, buf) = kept.unwrap_or_else(|| {
        let f = system_form(s, *dt, loc);
        (f.clone(), f)
    });
    Some((std::mem::replace(s, buf), init))
}

/// After the editor of [`system_edit`]: the record's text back in `s`.
/// Left (also when the focus went elsewhere without the editor saying so,
/// `focused` its state before the editor) unchanged, nothing is written;
/// changed, `s` holds the typed text to read and the record's text is
/// returned.
pub(crate) fn system_edit_end(
    ui: &egui::Ui,
    (edit_id, (t, rec, key), focused, refusing): (egui::Id, (u32, usize, u32), bool, bool),
    s: &mut String,
    held: Option<(String, String)>,
    left: &mut bool,
    changed: &mut bool,
) -> Option<String> {
    let (raw, init) = held?;
    let sys_id = edit_id.with("system_form");
    let typed = std::mem::replace(s, raw);
    if !*left && (focused || refusing) {
        ui.data_mut(|d| d.insert_temp(sys_id, (init, typed)));
        return None;
    }
    *left = true;
    ui.data_mut(|d| d.remove_temp::<(String, String)>(sys_id));
    let m = modified_id((t, rec, key));
    if typed == init {
        // Unchanged: the stored text stays.
        *changed = false;
        ui.data_mut(|d| d.remove_temp::<bool>(m));
        return None;
    }
    // Now the record changes: a trigger's script may have committed it
    // since the last key.
    *changed = true;
    Some(std::mem::replace(s, typed))
}

/// [`commit_entry`]'s editor, its `edit_before` and `start`, and the type
/// and formats of a value edited in the system's form.
type Edit<'a> = (
    egui::Id,
    Option<String>,
    Option<String>,
    Option<&'a (fmp12::schema::DataType, fmp12::schema::Locale)>,
);

/// [`commit_field`] for an editor `edit_id` (form or Table view):
/// `state` is (changed, left, read, refusing), `edit_before` the
/// record's text before the edit when known, `start` at the start of this
/// frame. A refused entry (LAY-03 v1.12 §2.11.2, V64, V69, V72) keeps the
/// typed text in the active field, the insertion point after it, nothing
/// stored; the alert asks.
pub(crate) fn commit_entry(
    ctx: &egui::Context,
    db: &mut Database,
    (t, rec, key): (u32, usize, u32),
    (changed, left, read, refusing): (bool, bool, bool, bool),
    (edit_id, edit_before, start, sys_loc): Edit<'_>,
) {
    let first = edit_id.with("refused_was");
    let Some(msg) = commit_field(ctx, db, (t, rec, key), (changed, start), left, read) else {
        if left && !refusing {
            ctx.data_mut(|d| d.remove_temp::<String>(first));
        }
        return;
    };
    let was = ctx
        .data(|d| d.get_temp::<String>(first))
        .or(edit_before)
        .or_else(|| ctx.data(|d| d.get_temp::<String>(edit_id.with("before"))))
        .unwrap_or_default();
    let raw = db.table_mut(t, rec).and_then(|x| x.raw_mut(rec, key));
    let typed = raw.as_ref().map_or(0, |s| s.chars().count());
    if let (Some(s), Some((dt, loc))) = (raw, sys_loc) {
        // Under the system's settings the record keeps its text; the edit
        // box keeps the typed one.
        let typed = std::mem::replace(s, was.clone());
        let init = system_form(&was, *dt, loc);
        let sys_id = edit_id.with("system_form");
        ctx.data_mut(|d| d.insert_temp(sys_id, (init, typed)));
    }
    ctx.data_mut(|d| {
        d.insert_temp(first, was.clone());
        d.insert_temp(edit_id.with("refocus"), true);
        d.insert_temp(
            refused_id(),
            Refused {
                msg,
                edit: edit_id,
                at: (t, rec, key),
                was,
                typed,
            },
        );
    });
    ctx.memory_mut(|m| m.request_focus(edit_id));
    set_cursor(ctx, edit_id, typed);
}

/// Whether the refusal alert of editor `edit_id` is open, or was just
/// answered OK (it has the keyboard a frame later): the field is not left
/// meanwhile.
pub(crate) fn refusing(ui: &egui::Ui, edit_id: egui::Id) -> bool {
    ui.data(|d| d.get_temp::<Refused>(refused_id()))
        .is_some_and(|x| x.edit == edit_id)
        || editing::refused_in(ui) == Some(edit_id)
        || ui.data(|d| d.get_temp::<bool>(edit_id.with("refused_back")).is_some())
}

/// Set while the value `at` (table, record, key) is typed in, until its
/// field is left.
pub(crate) fn modified_id(at: (u32, usize, u32)) -> egui::Id {
    egui::Id::NULL.with(("modified", at.0, at.1, at.2))
}

/// The value `at` (table, record, key) is changed in place, to be set when
/// its field is left ([`commit_field`]); `was`: its text before. REC-02
/// v1.1 §2.2, v1.2 J07–J09: relationships keep a global's value from before
/// the typing (or paste) until the field is exited.
pub(crate) fn note_modified(
    ctx: &egui::Context,
    db: &mut Database,
    at: (u32, usize, u32),
    was: String,
) {
    let key = modified_id(at);
    let first = ctx.data_mut(|d| {
        let first = d.get_temp::<bool>(key).is_none();
        d.insert_temp(key, true);
        first
    });
    let (t, _, f) = at;
    if let Some(tb) = db.tables.iter_mut().find(|x| x.id == t)
        && tb.is_global(f)
    {
        tb.held_globals.entry(f).or_insert_with(|| was.clone());
    }
    db.typing(at, was, first);
}

/// Once a field changed and is left (or a value is picked), lookups
/// matching on it copy again, as in FileMaker. `read`: the text is the
/// typed one, read by [`Database::entered_text`] (LAY-03 v1.11–v1.12:
/// completed, refused, or read in the system's form under its settings).
/// A refusal stores nothing and gives FileMaker's message; the field
/// stays modified.
fn commit_field(
    ctx: &egui::Context,
    db: &mut Database,
    (t, rec, field): (u32, usize, u32),
    (changed, start): (bool, Option<String>),
    left: bool,
    read: bool,
) -> Option<String> {
    let key = modified_id((t, rec, field));
    if changed {
        note_modified(ctx, db, (t, rec, field), start.unwrap_or_default());
        // The field could be modified before; a global opens no record.
        if db.table(t).is_some_and(|x| !x.is_global(field)) {
            db.hold(t, rec);
        } else {
            ctx.data_mut(|d| d.insert_temp(global_typed_id(), true));
        }
    }
    if left && let Some(tb) = db.tables.iter_mut().find(|x| x.id == t) {
        tb.held_globals.remove(&field);
    }
    if !left
        || !ctx
            .data_mut(|d| d.remove_temp::<bool>(key))
            .unwrap_or(false)
    {
        return None;
    }
    let v = db
        .table(t)
        .and_then(|x| x.raw(rec, field).cloned())
        .unwrap_or_default();
    let v = if read {
        match db.entered_text(t, field, &v) {
            Ok(v) => v,
            Err(refusal) => {
                let msg = refusal_text(&refusal);
                ctx.data_mut(|d| d.insert_temp(key, true));
                return Some(msg);
            }
        }
    } else {
        v
    };
    db.set_typed((t, rec, field), v);
    None
}

/// The refusal alert's message in the interface's language, French as in
/// LAY-03 v1.12 §2.11.2 (🔸 FileMaker's English was not observed).
fn refusal_text(r: &engine::Refusal) -> String {
    use engine::Refusal::{Date, Time, Timestamp};
    match (r, i18n::french()) {
        // LAY-03 v1.14 V76, FND-01 alert T.
        (Time(x), true) => format!(
            "La valeur de cette rubrique doit être une heure valable (exprimée en heures, \
             heures et minutes ou heures, minutes et secondes) au format “{x}”."
        ),
        (Time(x), false) => format!(
            "The value in this field must be a valid time (in hours, hours and minutes, or \
             hours, minutes and seconds), in the format “{x}”."
        ),
        (Date(x), true) => format!(
            "La valeur de cette rubrique doit être une date valable comprise entre \
             l'an 1 et l'an 4000 au format “{x}”."
        ),
        (Timestamp(x), true) => format!(
            "La valeur de cette rubrique doit être un horodatage valable compris entre \
             1 et 4000 et inclure une heure correcte au format “{x}”."
        ),
        (Date(x), false) => format!(
            "The value in this field must be a valid date between the years 1 and 4000, \
             in the format “{x}”."
        ),
        (Timestamp(x), false) => format!(
            "The value in this field must be a valid timestamp between the years 1 and 4000 \
             and include a valid time, in the format “{x}”."
        ),
    }
}

/// A refused entry waiting for its alert (LAY-03 v1.12 §2.11.2): the
/// message, the field's editor, its value key, the value before the
/// edit, and the typed text's length in characters.
#[derive(Clone)]
struct Refused {
    msg: String,
    edit: egui::Id,
    at: (u32, usize, u32),
    was: String,
    typed: usize,
}

fn refused_id() -> egui::Id {
    egui::Id::NULL.with("bc_refused")
}

/// A refused entry waits for its alert's answer.
fn entry_refused(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Refused>(refused_id())).is_some()
}

/// The refused-entry alert's size, frame included (LAY-03 v1.13 V71,
/// v1.14 V76): 152 high; the message wrapped at word boundaries below
/// [`REFUSED_WRAP`], its box as wide as the widest line, the alert that
/// box plus 82 (68 left, 14 right); centred on the window.
fn refused_alert_size(ctx: &egui::Context, msg: &str) -> [f32; 2] {
    // FileMaker's box is the line plus 2–3 px; Segoe UI here draws these
    // lines 1–2 px wider (423 and 432 for its 421 and 431), so plus 1
    // gives its 424 and 433.
    let message_box = wpf::wrapped_width(ctx, msg, REFUSED_WRAP) + 1.0;
    [(message_box + 82.0).max(REFUSED_MIN_WIDTH), 152.0]
}

/// 🔸 The wrap limit lies between 432 and about 445 px (V76); 438, the
/// middle, wraps both measured messages where FileMaker does.
const REFUSED_WRAP: f32 = 438.0;
/// 🔸 Not measured (no short refusal message): wide enough for « Rétablir
/// la rubrique » (23 + 117) and « OK » (75, 16 from the edge) 6 px apart.
const REFUSED_MIN_WIDTH: f32 = 237.0;

/// LAY-02 v1.13 §2.11 *Sélectionner tout le contenu à la saisie*: the
/// `n` characters of editor `id` selected.
fn select_all_text(ctx: &egui::Context, id: egui::Id, n: usize) {
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let (a, b) = (egui::text::CCursor::new(0), egui::text::CCursor::new(n));
    st.cursor
        .set_char_range(Some(egui::text::CCursorRange::two(a, b)));
    st.store(ctx, id);
}

/// LAY-02 v1.15 §2.11.1, Browse mode, in the focused editor `id`: without
/// *Tabulation*, Tab types a tab character (X44); without *Retour* (the
/// default), Return types a new line, a CR as values keep it (X45). A paste
/// of several lines keeps them (egui's one-line editor would join them).
/// Typed over the selection of `s`; true when something was typed.
fn typed_breaks(ui: &egui::Ui, id: egui::Id, flags: u64, s: &mut String) -> bool {
    use fmp12::layouts::field_flags as ff;
    if !ui.memory(|m| m.has_focus(id)) {
        return false;
    }
    let mut typed = String::new();
    ui.input_mut(|i| {
        let none = egui::Modifiers::NONE;
        if flags & ff::FO_NEXT_TAB == 0 && i.consume_key(none, egui::Key::Tab) {
            typed.push('\t');
        }
        if flags & ff::FO_NEXT_RETURN == 0 && i.consume_key(none, egui::Key::Enter) {
            typed.push('\r');
        }
        i.events.retain(|e| match e {
            egui::Event::Paste(t) if t.contains(['\r', '\n']) => {
                typed += &t.replace("\r\n", "\r").replace('\n', "\r");
                false
            }
            _ => true,
        });
    });
    if typed.is_empty() {
        return false;
    }
    let (at, n) = editing::selection(ui.ctx(), id);
    let byte = |c: usize| s.char_indices().nth(c).map_or(s.len(), |(b, _)| b);
    let (a, b) = (byte(at), byte(at + n));
    s.replace_range(a..b, &typed);
    set_cursor(ui.ctx(), id, at + typed.chars().count());
    true
}

/// Puts the insertion point of editor `id` at character `at`.
fn set_cursor(ctx: &egui::Context, id: egui::Id, at: usize) {
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let c = egui::text::CCursor::new(at);
    st.cursor
        .set_char_range(Some(egui::text::CCursorRange::one(c)));
    st.store(ctx, id);
}

/// SCR-21 v1.2 §2.3.2: a password input gives accessibility no text (read
/// back as empty): no value, and egui's text runs (one row, chunks of 255
/// bullets) become empty hidden nodes, so no value is derived from them.
fn hide_password_text(ctx: &egui::Context, id: egui::Id, len: usize) {
    use egui::accesskit::{Node, Role};
    ctx.accesskit_node_builder(id, |n| {
        n.clear_value();
        n.clear_text_selection();
    });
    for chunk in 0..len.div_ceil(255).max(1) {
        ctx.accesskit_node_builder(id.with(0usize).with(chunk), |n| {
            *n = Node::new(Role::GenericContainer);
            n.set_hidden();
        });
    }
}
impl eframe::App for App {
    /// Quitting: everything is written first, or asked about. Not in
    /// [`Self::ui`], which does not run while the window is minimized.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        for p in mac::files() {
            self.open_path(&p);
        }
        #[cfg(not(target_arch = "wasm32"))]
        place::note(ctx);
        // egui is not told that a Mac's window is back from the Dock, and
        // would not draw it again. One that is in the Dock has no place.
        for (id, w) in ctx.input(|i| i.raw.viewports.clone()) {
            if w.minimized == Some(true) && w.inner_rect.is_some() {
                ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Minimized(false));
            }
        }
        let window = ctx.input(|i| i.viewport().clone());
        if !window.close_requested() || !self.close_first(ctx) && self.quit() {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        // What is asked has to be seen.
        if window.visible() == Some(false) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_exit(&mut self) {
        place::ended();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        windows::begin_frame(ui.ctx());
        windows::list_files(self);
        self.file_frame(ui);
        self.run_with_open_files(ui.ctx());
        // Quitting, an alert came first: what is left is asked about.
        let answered = |a: &mut App| std::mem::take(&mut a.leaving.quit);
        if answered(self) | self.others.iter_mut().any(answered) {
            windows::ask_quit(ui.ctx());
        }
        #[cfg(target_arch = "wasm32")]
        web_unsaved_warning(std::iter::once(&*self).chain(&self.others).any(|a| a.dirty));
        #[cfg(target_os = "macos")]
        mac::unsaved(!std::iter::once(&*self).chain(&self.others).all(App::saved));
        // Web viewers live in the main window, the first file's.
        webview::sync(ui.ctx(), frame);
        self.web_calls(ui.ctx().embed_viewports());
    }
}

impl App {
    /// One frame of an open file: its scripts and dialogs, then its windows
    /// (`windows.rs`), then the other open files in their own OS windows.
    fn file_frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let picked = self.incoming.borrow_mut().take();
        if let Some((name, bytes)) = picked {
            self.open_more(name, bytes);
        }
        if self.take_written()
            && let Some(f) = ctx.memory(|m| m.focused())
        {
            // The records moved: no field stays active.
            ctx.memory_mut(|m| m.surrender_focus(f));
        }
        self.external_tables(&ctx);
        // Get ( CacheFileName ) and Get ( EncryptionState ) of this file,
        // for every calculation.
        calc::functions::set_cache_number(self.cache_number.max(1));
        calc::functions::set_encryption_state(
            self.doc
                .as_ref()
                .and_then(|d| d.file.encryption())
                .map(|e| e.shared_id.clone()),
        );
        // Drag and drop (Preferences › Allow drag and drop): read
        // synchronously on desktop, asynchronously in the browser.
        let drops = ctx.input(|i| i.raw.dropped_files.clone());
        // The Finder stays in front on a Mac: no move would follow.
        #[cfg(target_os = "macos")]
        let pointer = || mac::pointer(&ctx);
        #[cfg(not(target_os = "macos"))]
        let pointer = || None;
        let drops = self.drop_on_container(&ctx, drops, pointer);
        for f in drops.into_iter().filter(|_| prefs::get().drag_drop) {
            let name = f
                .path()
                .file_name()
                .map_or("BaseCraft".into(), |n| n.to_string_lossy().into_owned());
            #[cfg(not(target_arch = "wasm32"))]
            if f.path().is_file() {
                self.open_path(f.path());
            } else {
                match f.bytes() {
                    Ok(b) => self.open_more(name, b),
                    Err(e) => self.error = Some(e),
                }
            }
            #[cfg(target_arch = "wasm32")]
            {
                let slot = self.incoming.clone();
                let ctx = ctx.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    if let Ok(b) = f.bytes_async().await {
                        *slot.borrow_mut() = Some((name, b));
                        ctx.request_repaint();
                    }
                });
            }
        }
        self.share_layouts();
        self.layout_dialogs(&ctx);
        objects::url_confirmation(&ctx, &mut self.objs);
        self.records_dialogs(&ctx);
        self.m5_frame(&ctx);
        self.security_dialogs(&ctx);
        self.custom_functions_dialog(&ctx);
        self.custom_menus_dialog(&ctx);
        self.data_sources_dialog(&ctx);
        self.manage_database_dialog(&ctx);
        self.value_lists_dialog(&ctx);
        self.manage_layouts_window(&ctx);
        self.modify_table_dialog(&ctx);
        self.spell_frame();
        self.spelling_dialogs(&ctx);
        self.containers_dialog(&ctx);
        self.container_question(&ctx);
        self.manage_themes_dialog(&ctx);
        self.print_dialog(&ctx);
        self.page_setup_dialog(&ctx);
        self.addons_dialog(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.recover_dialog(&ctx);
        self.prefs_dialog(&ctx);
        self.editing_frame(&ctx);
        // Those of a field entered while a "pre" trigger's script asks
        // something wait for its answer.
        if !self.pre_runs() {
            let events = std::mem::take(&mut self.obj_events);
            self.object_events(&ctx, events);
        }
        if let Some(step) = self.pending_step.take() {
            self.run_button(step, ctx.input(|i| i.time));
        }
        if let Some(id) = self.pending_script.take() {
            self.run_script(id);
        }
        self.run_triggers();
        self.script_wait_ui(&ctx);
        self.workspace.debugging = self.debugger.open;
        if let Some(d) = self.doc.as_ref() {
            self.workspace.ui(&ctx, d);
        }
        if self.workspace.save {
            self.refused_scripts();
        }
        if std::mem::take(&mut self.workspace.save)
            && let Some(e) = self.engine.as_mut()
        {
            e.scripts = self.workspace.scripts.clone();
            if let Some(d) = self.doc.as_mut() {
                d.db.set_scripts(&e.scripts);
            }
            self.workspace.saved();
            self.give_breakpoints();
            self.dirty = true;
        }
        if let Some(id) = self.workspace.run.take() {
            // Debug: the Script Debugger stops at the first step.
            if std::mem::take(&mut self.workspace.debug) {
                self.debugger.open = true;
            }
            self.pending_script = Some(id);
        }
        self.take_refusal(&ctx);
        if let Some((title, msg)) = self.messages.first().cloned() {
            // FND-01 §2.8, alerts A and R: *Annuler* goes back to the found
            // set before. ponytail: OK stands for *Continuer*, whose effect
            // (and *Autre requête*'s) is not described.
            let find = self.mode() == Mode::Find
                && [toolbar::NO_RECORDS, toolbar::EMPTY_REQUEST]
                    .iter()
                    .any(|m| toolbar::tx(m) == msg);
            egui::Modal::new(egui::Id::NULL.with("script_dialog")).show(&ctx, |ui| {
                ui.set_max_width(420.0);
                if !title.is_empty() {
                    ui.heading(title);
                }
                // ponytail: a validation message of another file that is
                // word for word one of FileMaker's is translated too.
                ui.label(i18n::shown(&msg));
                // Enter and Escape close it, as an alert's OK.
                let key = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
                let mut ok = key(egui::Key::Enter) | key(egui::Key::Escape);
                let mut cancel = false;
                ui.horizontal(|ui| {
                    ok |= ui.button("OK").clicked();
                    cancel = find && ui.button(tr("Cancel")).clicked();
                });
                if ok || cancel {
                    self.messages.remove(0);
                }
                if cancel {
                    self.cancel_find();
                }
            });
        }
        self.validation_alert(&ctx);
        self.back_in_field(&ctx);
        self.back_after_refusal(&ctx);
        self.refused_alert(&ctx);
        self.data_viewer_window(&ctx);
        self.launch_window(&ctx);
        self.windows_frame(ui);
        self.editing_end_frame(&ctx);
        self.flush();
        self.publish();
        self.close_question(&ctx);
        self.others_frame(&ctx);
    }

    /// A trigger's False: the focus goes back to field object `o` (its
    /// editor `edit`, in the portal row of record `row`), and the shortcut
    /// it was left for is dropped.
    fn keep_field(&mut self, ctx: &egui::Context, o: u64, edit: egui::Id, row: Option<usize>) {
        self.edits.held = None;
        // Tab goes on from it.
        self.objs.focus = Some(o);
        objects::focus_taken(ctx);
        ctx.data_mut(|d| {
            d.insert_temp(edit.with("refocus"), true);
            d.insert_temp(objects::focus_id(), o);
            if let Some(r) = row {
                d.insert_temp(objects::focus_row_id(), r);
            }
        });
    }

    /// A refused date, time or timestamp entry (LAY-03 v1.12 §2.11.2): the
    /// warning alert with « Rétablir la rubrique » on the left and « OK »
    /// (the default) on the right. OK goes back to the field, its typed
    /// text and the insertion point after it; Rétablir gives the field its
    /// value before the edit back and leaves it, nothing stored.
    fn refused_alert(&mut self, ctx: &egui::Context) {
        // egui gives a field no focus while the alert is the top layer.
        if let Some((edit, typed)) = self.edits.back
            && ctx.memory(|m| m.top_modal_layer().is_none())
        {
            self.edits.back = None;
            ctx.data_mut(|d| d.remove_temp::<bool>(edit.with("refused_back")));
            if !ctx.memory(|m| m.has_focus(edit)) {
                ctx.memory_mut(|m| m.request_focus(edit));
                set_cursor(ctx, edit, typed);
            }
        }
        let Some(rf) = ctx.data(|d| d.get_temp::<Refused>(refused_id())) else {
            return;
        };
        let size = refused_alert_size(ctx, &rf.msg);
        let buttons = [
            (tr("Revert Field"), [23.0, 115.0, 117.0, 22.0]),
            ("OK", [size[0] - 91.0, 115.0, 75.0, 22.0]),
        ];
        let Some(i) = wpf::centred_alert(
            ctx,
            "refused_entry",
            size,
            [18.0, 41.0],
            (&rf.msg, [68.0, 42.0]),
            &buttons,
        ) else {
            return;
        };
        ctx.data_mut(|d| d.remove::<Refused>(refused_id()));
        if i != 0 {
            ctx.data_mut(|d| {
                d.insert_temp(rf.edit.with("refocus"), true);
                d.insert_temp(rf.edit.with("refused_back"), true);
            });
            ctx.memory_mut(|m| m.request_focus(rf.edit));
            set_cursor(ctx, rf.edit, rf.typed);
            self.edits.back = Some((rf.edit, rf.typed));
            ctx.request_repaint();
            return;
        }
        let (t, rec, key) = rf.at;
        if let Some(s) = self
            .doc
            .as_mut()
            .and_then(|d| d.db.table_mut(t, rec))
            .and_then(|x| x.raw_mut(rec, key))
        {
            *s = rf.was;
        }
        editing::forget_typing(ctx, rf.edit, (t, rec, key));
        ctx.memory_mut(|m| m.surrender_focus(rf.edit));
    }

    /// Keyboard shortcuts of a window (FileMaker 26 on Windows).
    fn window_keys(&mut self, ctx: &egui::Context) {
        // SCH-08 v1.6 §2.10: a custom menu item's own shortcut first. Then
        // Layout mode's.
        if self.custom_menu_keys(ctx) || self.layout_menu_keys(ctx) {
            return;
        }
        self.drop_refused_keys(ctx);
        self.drop_unoffered_keys(ctx);
        if self.menu_keys(ctx) || self.doc.is_none() {
            return;
        }
        self.edit_keys(ctx);
        if self.mode() != Mode::Layout {
            self.mode_keys(ctx);
        }
    }

    /// One window of the file: menus, status toolbar, layout bar and the
    /// layout (or Layout mode). `keys`: this window takes the keyboard.
    fn window_ui(&mut self, ui: &mut egui::Ui, keys: bool) {
        let ctx = ui.ctx().clone();
        // A running script (Suspend::Busy) locks the window as in
        // FileMaker: only Esc and Ctrl+. reach it (`script_wait_ui`).
        let busy = matches!(
            self.active.as_ref().map(|a| &a.wait),
            Some(script::Suspend::Busy)
        );
        if busy {
            ui.disable();
        }
        // A modal dialog or alert open: the keys are its own.
        let modal = ctx.memory(|m| m.top_modal_layer().is_some());
        let keys = keys && !busy && !modal;
        let window = egui::Id::NULL.with(("bc_window", self.wins.file, self.win.id));
        let browse = self.mode() == Mode::Browse;
        let record = self.layout_record().filter(|_| browse);
        container::follow(&ctx, window, record.map(|r| (self.layout, r)));
        self.end_field_first(&ctx, keys);
        // Manage Database takes the keys (its type shortcuts) while open.
        // So does « Définir un Raccourci » (SCH-08 v1.6 §2.10).
        if keys && self.manage_db.is_none() && !self.capturing(&ctx) {
            self.window_keys(&ctx);
            self.keystrokes(&ctx);
            self.commit_key(&ctx);
        }
        if self.doc.is_some() && self.mode() != Mode::Layout {
            self.layout_size(ui.max_rect().size());
        }
        // In every mode (the content's size is known once it is drawn).
        let (screen, m) = ctx.input(|i| (i.viewport().monitor_size, i.modifiers));
        self.seen.screen = screen.map(|s| (s.x as f64, s.y as f64));
        self.seen.scale = Some(ctx.pixels_per_point() as f64);
        // Shift 1, Ctrl 4, Alt/Option 8, Command 16 (egui does not report
        // Caps Lock, 2).
        self.seen.modifier_keys = Some(
            m.shift as u32 | (m.ctrl as u32) << 2 | (m.alt as u32) << 3 | (m.mac_cmd as u32) << 4,
        );
        // SCR-16 v1.2 §2.4: a Card has neither menu bar nor toolbar.
        let card = self.win.style() == fmstore::windows::STYLE_CARD;
        let above = !card && self.menus_above();
        if above {
            self.menu_bar(ui);
        }
        // SCR-12: nor a window whose menu bar a script hid (a Mac's stays).
        // 🔸 It stays where the user has no other way on: Layout mode, a
        // hidden window's place, no file, phone mode's one button.
        let hidden = !above
            && !self.win.menubar
            && !self.phone
            && self.doc.is_some()
            && self.mode() != Mode::Layout
            && !self.is_hidden_front();
        self.edits.menu_bar = (!card && !above && !hidden).then(|| {
            let bar = egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
            bar.response.rect
        });
        if hidden {
            // Its shortcuts still work.
            self.track_active_field(&ctx);
            let _ = self.menu_bar_model(&ctx);
            self.copy_dialog(&ctx);
            self.customize_toolbar(&ctx);
        }
        // APP-13 §2.1 (W05): a hidden window shows as the empty
        // application window, with its menus (Show Window).
        if self.doc.is_some() && self.is_hidden_front() {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(chrome::rgb(0xD8D8D8)))
                .show(ui, |_| {});
            return;
        }
        self.remote_frame(ui);
        if self.doc.is_some() && self.win.toolbar && !card {
            let status = egui::Panel::top("status")
                .frame(egui::Frame::NONE)
                .exact_size(chrome::TOOLBAR + chrome::BAR + 2.0)
                .show_separator_line(false);
            status.show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.phone {
                    // Wider than a phone: scrolled sideways.
                    egui::ScrollArea::horizontal().show(ui, |ui| {
                        self.status_toolbar(ui);
                        self.layout_bar(ui);
                    });
                } else {
                    self.status_toolbar(ui);
                    self.layout_bar(ui);
                }
            });
        }
        // APP-11 §2.2: View › Formatting Bar, under the layout bar.
        if self.doc.is_some() && !card && self.menu_state.formatting_bar && self.formatting_bar_on()
        {
            egui::Panel::top("format_bar")
                .frame(
                    egui::Frame::NONE
                        .fill(chrome::rgb(0xE6E6E6))
                        .inner_margin(2.0),
                )
                .exact_size(26.0)
                .show(ui, |ui| self.formatting_bar(ui));
        }
        // APP-15 §2.6: View › Ruler, under the layout bar.
        if self.doc.is_some()
            && !card
            && self.app15.ruler
            && matches!(self.mode(), Mode::Browse | Mode::Find)
        {
            egui::Panel::top("app15_ruler")
                .frame(egui::Frame::NONE)
                .exact_size(16.0)
                .show(ui, |ui| app15::ruler(ui, self.zoom_scale()));
        }
        let view = self.layout_view();
        if let (Some(ds), Some(d)) = (self.designer.as_mut(), self.doc.as_mut()) {
            // View › Inspectors › Inspector.
            // The Objects pane and the Inspector at FileMaker's widths.
            let pane = |id: &str, left: bool, w: f32| {
                let p = if left {
                    egui::Panel::left(id.to_owned())
                } else {
                    egui::Panel::right(id.to_owned())
                };
                p.exact_size(w)
                    .resizable(false)
                    .frame(egui::Frame::NONE)
                    .show_separator_line(false)
            };
            if ds.show_objects {
                pane("objects", true, design::panes::OBJECTS_W)
                    .show(ui, |ui| ds.objects_pane(ui, d));
            }
            if ds.show_inspector {
                pane("inspector", false, design::panes::INSPECTOR_W)
                    .show(ui, |ui| ds.inspector_pane(ui, d));
            }
            ds.extra_inspectors(ui.ctx(), d);
            let canvas = egui::Frame::NONE.fill(chrome::rgb(0xD8D8D8));
            egui::CentralPanel::default().frame(canvas).show(ui, |ui| {
                chrome::region(ui, ui.max_rect(), toolbar::tx("Content"));
                if let Some(e) = &self.error {
                    ui.colored_label(Color32::RED, e);
                }
                ui.spacing_mut().scroll = egui::style::ScrollStyle {
                    bar_width: 17.0,
                    bar_inner_margin: 0.0,
                    bar_outer_margin: 0.0,
                    ..egui::style::ScrollStyle::solid()
                };
                egui::ScrollArea::both()
                    .auto_shrink(false)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| ds.canvas(ui, d, &view));
            });
            if keys {
                fmclip::layout_keys(ds, d, &ctx, &mut self.error);
                ds.keys(&ctx);
            }
            self.row_in_sight(&ctx, None);
            return;
        }
        if self.doc.is_none() {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    if let Some(e) = &self.error {
                        egui::Frame::NONE
                            .inner_margin(4.0)
                            .show(ui, |ui| ui.colored_label(Color32::RED, e));
                    }
                    self.launch_center(ui);
                });
            return;
        }
        let full = ui.max_rect().size();
        let page = egui::Frame::NONE.fill(Color32::WHITE);
        egui::CentralPanel::default().frame(page).show(ui, |ui| {
            chrome::region(ui, ui.max_rect(), toolbar::tx("Content"));
            let content = ui.max_rect().size();
            self.wins.chrome = Some(full - content);
            self.focus_seen = app_focus(ui.ctx());
            // CAL-21, CAL-34: layout calculations see this window.
            let front = self.script_window().map(|mut w| {
                w.found = Default::default();
                w.host.content = Some((content.x as f64, content.y as f64));
                engine::Front(Some(std::sync::Arc::new(script::FrontWindow(w))))
            });
            if let (Some(f), Some(d)) = (front, self.doc.as_mut()) {
                d.db.windows.front = f;
            }
            self.seen.content = Some((content.x as f64, content.y as f64));
            if let Some(e) = &self.error {
                ui.colored_label(Color32::RED, e);
            }
            self.dirty_before = Some(std::mem::take(&mut self.dirty));
            // Windows' scroll bar: 17 pt, always there (VIS-01 §3). No fade
            // at the page's edges: it would cover what stays there.
            ui.spacing_mut().scroll = egui::style::ScrollStyle {
                bar_width: 17.0,
                bar_inner_margin: 0.0,
                bar_outer_margin: 0.0,
                fade: egui::style::ScrollFadeStyle {
                    strength: 0.0,
                    ..Default::default()
                },
                ..egui::style::ScrollStyle::solid()
            };
            let zoom = self.zoom_scale();
            let wide = self
                .doc
                .as_ref()
                .and_then(|d| d.layouts.get(self.layout))
                .is_some_and(|l| l.width as f32 * zoom + 17.0 > ui.available_width());
            // (A table is as wide as its columns.)
            let table = self.view == View::Table && self.mode() == Mode::Browse;
            let area = if wide || table {
                egui::ScrollArea::both()
            } else {
                egui::ScrollArea::vertical()
            };
            // Table view's scroll bars come when needed (VIS-33).
            let bars = if table {
                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
            } else {
                egui::scroll_area::ScrollBarVisibility::AlwaysVisible
            };
            // Scroll Window (SCR-16 v1.3 §2.5), one step a frame: from the
            // offset, window and content heights of the last frame.
            let me = self.win.id;
            let seen = windows::body_scroll_id(self.wins.file, me);
            let mut area = area;
            let mut to = ctx.data_mut(|d| d.remove_temp::<f32>(seen.with("to")));
            let step = self.wins.scroll.iter().position(|(id, _)| *id == me);
            if let Some(i) = step {
                let op = self.wins.scroll.remove(i).1;
                let [o, p, c] = ctx.data(|d| d.get_temp(seen)).unwrap_or([0.0; 3]);
                let y = fmstore::runtime::windowsteps::scroll(op, o, p, c);
                to = y.map(|y| y as f32).or(to);
                ctx.request_repaint();
            }
            if let Some(to) = to {
                area = area.vertical_scroll_offset(to);
            }
            let out = area
                .auto_shrink(false)
                .scroll_bar_visibility(bars)
                .show(ui, |ui| {
                    if self.phone || self.zoom_scale() != 1.0 {
                        self.zoomed_content(ui);
                    } else {
                        self.content(ui);
                    }
                });
            let now = [
                out.state.clamped_offset().y,
                out.inner_rect.height(),
                out.content_size.y,
            ]
            .map(f64::from);
            ctx.data_mut(|d| d.insert_temp(seen, now));
            // List and Table view: a record made current comes into sight,
            // unless a script has just scrolled the window. So does the
            // current one, back from Form view, another mode or a layout
            // without rows.
            let row = windows::Row::take(&ctx);
            let last = self.row_in_sight(&ctx, row.map(|r| r.of));
            if let Some(row) = row {
                let [o, p, _] = now.map(|x| x as f32);
                let to = row.in_sight(o, p, self.zoom_scale());
                if last != Some(row.of) && step.is_none() && to != o {
                    ctx.data_mut(|d| d.insert_temp(seen.with("to"), to));
                    ctx.request_repaint();
                }
            }
            self.take_lines(ui.ctx());
            self.take_refusal(ui.ctx());
            // Typing into a global opens no record (REC-02 §2.2).
            let global = ui
                .ctx()
                .data_mut(|d| d.remove_temp::<bool>(global_typed_id()));
            let foreign = ui
                .ctx()
                .data_mut(|d| d.remove_temp::<bool>(foreign_typed_id()));
            if (self.dirty && global.is_none() || foreign.is_some())
                && self.mode() == Mode::Browse
                && let (Some(t), Some(r)) = (self.table(), self.current_record())
            {
                if self.undo_elsewhere(ui.ctx(), (t, r)) {
                    self.dirty = false;
                } else {
                    self.editing = Some((t, r));
                }
            }
            self.dirty |= self.dirty_before.take() == Some(true);
            self.note_typing(ui.ctx());
        });
    }

    /// Title of the front window: the window name (the file's name for
    /// its first window), and the mode in Layout mode.
    fn window_title(&self) -> String {
        let Some(d) = self.doc.as_ref().filter(|_| !self.is_hidden_front()) else {
            return "BaseCraft".into();
        };
        let name = if self.win.name.is_empty() {
            d.name.clone()
        } else {
            self.win.name.clone()
        };
        if self.designer.is_some() {
            format!("{name} — {}", tr("Layout Mode"))
        } else {
            name
        }
    }
}

/// The BaseCraft icon, for the main window and the tool windows.
#[cfg(not(target_arch = "wasm32"))]
fn icon() -> Option<std::sync::Arc<egui::IconData>> {
    static ICON: std::sync::OnceLock<Option<std::sync::Arc<egui::IconData>>> =
        std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon/basecraft-256.png"))
            .ok()
            .map(std::sync::Arc::new)
    })
    .clone()
}

/// Brings an open tool window's OS window to the front.
fn focus_tool_window(ctx: &egui::Context, key: &'static str) {
    if !ctx.embed_viewports() {
        ctx.send_viewport_cmd_to(
            egui::ViewportId::from_hash_of(key),
            egui::ViewportCommand::Focus,
        );
    }
}

/// Set on entering Find mode until a find field takes the focus.
fn find_focus_id() -> egui::Id {
    egui::Id::NULL.with("bc_find_focus")
}

/// Field object `o` is the one to enter ([`App::find_focus`]; 0: any).
fn take_find_focus(ctx: &egui::Context, o: u64) -> bool {
    ctx.data_mut(|d| {
        let mine = matches!(d.get_temp::<u64>(find_focus_id()), Some(x) if x == 0 || x == o);
        if mine {
            d.remove::<u64>(find_focus_id());
        }
        mine
    })
}

/// Preferences key of VIS-58's check box: layout changes saved unasked.
const SAVE_LAYOUTS_SILENTLY: &str = "save_layouts_silently";

/// How long a write that failed waits, when nothing changes meanwhile.
const WRITE_AGAIN: std::time::Duration = std::time::Duration::from_secs(30);

/// Viewport / window key of the Data Viewer.
const DATA_VIEWER: &str = "data_viewer";
/// The Data Viewer's expressions in the settings file, and what parts them.
const WATCHES: &str = "watches";
const WATCH_END: &str = "\u{1f}";

/// What the Data Viewer shows for `src` (CAL-01 §2.6, CAL-04 §3.3): a
/// refused formula blank, but a missing table's or field's text; that text
/// too for a result with error 102 or 106 anywhere in it; a number in the
/// active formats.
fn watch_value(e: &mut script::Engine, host: &mut AppHost<'_>, src: &str) -> String {
    let compile = |e: &script::Engine, host: &AppHost<'_>, src: &str| {
        let names = script::text::Names {
            db: host.db,
            scripts: &e.scripts,
        };
        names.compile_typed(src)
    };
    let c = match compile(e, host, src) {
        Ok(c) => c,
        Err(err) => {
            let why = fmstore::english::english(&err.message);
            return match why.as_str() {
                "The specified table cannot be found." => tr("<Table Missing>"),
                "The specified field cannot be found." => tr("<Field Missing>"),
                _ => "",
            }
            .into();
        }
    };
    let v = match e.evaluate(host, &c) {
        Ok(v) => host.db.typed_text(&v),
        Err(_) => "?".into(),
    };
    // ponytail: the engine gives no error code with a value, so the formula
    // is read once more for it, the variables it sets put back.
    let globals = e.session.globals.clone();
    let code = compile(e, host, &format!("EvaluationError (\n{src}\n)"))
        .ok()
        .and_then(|c| e.evaluate(host, &c).ok())
        .map(|v| v.to_text());
    e.take_globals(host.db);
    e.session.globals = globals;
    match code.as_deref() {
        Some("102") => tr("<Field Missing>").into(),
        Some("106") => tr("<Table Missing>").into(),
        _ => v,
    }
}

fn creator(app: App) -> eframe::AppCreator<'static> {
    Box::new(|cc| {
        // FileMaker's desktop UI is light (Preferences › Theme).
        prefs::visuals(&cc.egui_ctx);
        menus::mac_zoom(&cc.egui_ctx);
        fonts::install_ui_font(&cc.egui_ctx);
        fonts::install(&cc.egui_ctx);
        cc.egui_ctx
            .add_plugin(menus::context::ControlClick::default());
        #[cfg(target_os = "macos")]
        mac::started(&cc.egui_ctx);
        #[cfg(not(target_arch = "wasm32"))]
        place::restore(cc);
        Ok(Box::new(app))
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let log = prefs::dir().map(|d| d.join("crash.log"));
    let crash = log.clone();
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        if let Some(f) = &crash {
            log_failure(f, &why.to_string());
        }
        print(why);
    }));
    calc::functions::read_system_locale();
    print::set_region(calc::functions::computer_region().as_deref());
    let mut app = App::default();
    let start = prefs::get();
    script_ui::clear_old_prints(&std::env::temp_dir());
    if let Some(p) = std::env::args_os().nth(1) {
        app.open_path(std::path::Path::new(&p));
    } else if start.flag("open_at_start") && !start.value("start_file").is_empty() {
        // APP-03 §2.2: « Ouvrir fichier au démarrage ».
        app.open_path(std::path::Path::new(start.value("start_file")));
    }
    let mut viewport = place::opened().with_app_id("basecraft");
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    #[cfg(target_os = "macos")]
    mac::listen();
    let ran = eframe::run_native(
        "BaseCraft",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        creator(app),
    );
    calc::functions::remove_temporary_folder();
    if let Err(e) = &ran {
        if let Some(f) = &log {
            log_failure(f, &e.to_string());
        }
        // Started from the desktop, nothing else would tell the user.
        #[cfg(any(windows, target_os = "macos"))]
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("BaseCraft")
            .set_description(e.to_string())
            .show();
    }
    ran
}

/// Adds why BaseCraft stopped to `log`; what it prints is lost without a
/// console. A file past 1 MB starts again.
#[cfg(not(target_arch = "wasm32"))]
fn log_failure(log: &std::path::Path, why: &str) {
    use std::io::Write;
    if let Some(dir) = log.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let long = std::fs::metadata(log).is_ok_and(|m| m.len() > 1 << 20);
    let mut open = std::fs::OpenOptions::new();
    match long {
        true => open.write(true).truncate(true),
        false => open.append(true).create(true),
    };
    if let Ok(mut f) = open.open(log) {
        let (version, os) = (env!("CARGO_PKG_VERSION"), std::env::consts::OS);
        // UTC: the local offset asks another program, not from a panic.
        let ms = calc::functions::unix_now().as_millis() as i64;
        let at = fmstore::recover::LogTime::from_unix_millis(ms, 0);
        let _ = writeln!(f, "{at} BaseCraft {version} {os}: {why}");
    }
}

/// Browser entry point: runs in the `<canvas id="basecraft">` of index.html.
#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast;
    // Before anything reads a clock: std's panics here.
    calc::functions::set_clock(calc::functions::unix_now);
    calc::functions::read_system_locale();
    // index.html's "Loading BaseCraft…" line: removed once the app runs,
    // replaced by the reason when it cannot start.
    let loading = || {
        web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("loading"))
    };
    let fail = move |msg: &str| {
        web_sys::console::error_1(&msg.into());
        if let Some(e) = loading() {
            e.set_text_content(Some(&format!(
                "{msg}\nTry a hard refresh (Ctrl+F5), or a recent Chrome, Edge, Firefox \
                 or Safari with hardware acceleration on."
            )));
        }
    };
    wasm_bindgen_futures::spawn_local(async move {
        let Some(canvas) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("basecraft"))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        else {
            return fail("BaseCraft: no <canvas id=\"basecraft\"> in the page");
        };
        if let Err(e) = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                creator(App::default()),
            )
            .await
        {
            fail(&format!("BaseCraft could not start in this browser: {e:?}"));
        } else if let Some(e) = loading() {
            e.remove();
        }
    });
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use fmp12::scripts::{Calc, DialogButton, Script, Step, StepParams, id};

    pub(crate) fn template(name: &str) -> Option<App> {
        let p =
            std::path::PathBuf::from(r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates")
                .join(name)
                .join("en.fmp12");
        let bytes = std::fs::read(p).ok()?;
        let mut app = App::default();
        app.open(name.into(), bytes);
        Some(app)
    }

    /// What stops the program is kept in a file: the release for Windows has
    /// no console to print it to.
    #[test]
    fn a_failure_leaves_a_trace() {
        let dir = std::env::temp_dir().join(format!("basecraft_crash_{}", std::process::id()));
        let log = dir.join("BaseCraft").join("crash.log");
        log_failure(&log, "first");
        log_failure(&log, "second");
        let text = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(lines[0].starts_with("20") && lines[0].ends_with(": first"));
        assert!(lines[1].contains(env!("CARGO_PKG_VERSION")) && lines[1].ends_with(": second"));
        std::fs::write(&log, vec![b'x'; (1 << 20) + 1]).unwrap();
        log_failure(&log, "third");
        assert!(std::fs::metadata(&log).unwrap().len() < 200);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Contacts opens on the layout its file options name, Contact Details
    /// (APP-02 v1.1 §2.6: bit `0040` and layout 3; the old rule opened the
    /// first layout), which has no OnLayoutEnter. Going to the Contact
    /// List runs its OnLayoutEnter, "Sort by Name".
    #[test]
    fn layout_enter_trigger_on_open() {
        let Some(mut app) = template("Contacts") else {
            return;
        };
        let d = app.doc.as_ref().unwrap();
        assert_eq!(d.layouts[app.layout].name, "Contact Details");
        assert!(app.trigger_queue.is_empty());
        let list = d
            .layouts
            .iter()
            .position(|l| l.name == "Contact List")
            .unwrap();
        app.go_to_layout(list);
        assert_eq!(app.trigger_queue.front().map(|t| t.0), Some(3));
        app.run_triggers();
        assert_eq!(app.sorted.get(&app.occ().unwrap()), Some(&true));
        assert!(app.active.is_none());
    }

    /// A custom dialog waits for the user; the answer resumes the script.
    #[test]
    fn dialog_waits_for_the_user() {
        let Some(mut app) = template("Tasks") else {
            return;
        };
        app.trigger_queue.clear();
        let lit = |s: &str| Some(Calc(fmp12::save::text_literal_tokens(s)));
        let mut d = Step::new(id::SHOW_CUSTOM_DIALOG);
        d.params = StepParams::ShowCustomDialog {
            title: lit("Hello"),
            message: lit("Pick one"),
            buttons: vec![
                DialogButton {
                    label: lit("OK"),
                    commit: true,
                },
                DialogButton {
                    label: lit("Cancel"),
                    commit: false,
                },
            ],
            inputs: Default::default(),
        };
        let mut set = Step::new(id::SET_VARIABLE);
        set.params = StepParams::SetVariable {
            name: "$$choice".into(),
            // Get ( LastMessageChoice )
            value: Some(Calc(vec![0x9B, 0x04, 0x9C, 0x21, 0x05])),
            repetition: None,
        };
        let e = app.engine.as_mut().unwrap();
        e.scripts.push(Script {
            id: 99,
            name: "Ask".into(),
            options: 0,
            steps: vec![d, set],
        });
        app.start_run(move |e, h| e.start(h, 99, None));
        let Some(Active {
            wait: script::Suspend::Dialog(dlg),
            ..
        }) = app.active.as_ref()
        else {
            panic!("no dialog")
        };
        assert_eq!(dlg.buttons, ["OK", "Cancel"]);
        app.answer(
            script::Answer::Dialog(script::DialogAnswer {
                button: 2,
                inputs: Vec::new(),
            }),
            0.0,
        );
        assert!(app.active.is_none());
        let g = &app.engine.as_ref().unwrap().session.globals;
        assert_eq!(
            g.get(&("$$choice".into(), 1)).map(|v| v.to_text()),
            Some("2".into())
        );
    }

    /// Scripts edited in the workspace go through save_scripts.
    #[test]
    fn workspace_scripts_are_saved() {
        let Some(mut app) = template("Tasks") else {
            return;
        };
        app.open_workspace();
        let n = app.workspace.scripts.len();
        app.workspace.scripts.push(Script {
            id: 50,
            name: "From the workspace".into(),
            options: 0,
            steps: vec![Step::new(id::BEEP)],
        });
        app.workspace.save = true;
        let e = app.engine.as_mut().unwrap();
        e.scripts = app.workspace.scripts.clone();
        let d = app.doc.as_ref().unwrap();
        let b = fmp12::scripts_save::save_scripts(&d.file, &e.scripts).unwrap();
        let back = fmp12::scripts::scripts(&fmp12::File::from_bytes(b).unwrap()).unwrap();
        assert_eq!(back.len(), n + 1);
        assert_eq!(back.last().unwrap().steps[0].id, id::BEEP);
    }
}
