//! Windows, as FileMaker has them: several windows on the same file (Window
//! › New Window), each with its own layout, mode, found set and sort, and
//! several files open at once.
//!
//! The front window lives in the `App` fields; the file's other windows are
//! the script engine's background windows (`script::Engine::windows`), so
//! New / Select / Close Window in scripts and the Window menu act on the
//! same list. A background window is drawn by swapping it into the `App`
//! fields for the time of its frame. Each window is an OS window (an egui
//! viewport) on desktop, and an `egui::Window` where viewports are embedded
//! (the browser, the UI tests). Activating a window brings it to the front.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui;

use crate::{App, Mode, View, design};

/// A file's windows, front first, with their [`script::Window::z`].
type Stacked = Vec<(String, u64)>;

thread_local! {
    /// SCH-05 v1.2: every open file's `(file, windows)`, in opening order,
    /// listed by the main window each frame ([`list_files`]).
    static FILES: std::cell::RefCell<Vec<(String, Stacked)>> = Default::default();
    /// The paths of every open file ([`App::open_paths`]).
    static PATHS: std::cell::RefCell<Vec<PathBuf>> = Default::default();
    /// What scripts asked of other open files ([`App::do_asked`]).
    static ASKED: std::cell::RefCell<Asked> = Default::default();
    /// The present try at closing files or quitting: a new one runs the
    /// close triggers again ([`State::let_go`]).
    static ROUND: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

/// While the windows are drawn only the first file knows the others: what
/// a script of another file asks of them waits for the end of the frame.
#[derive(Default)]
struct Asked {
    raised: Vec<(String, String, u64)>,
    /// Open File on a data source whose file is open: its window in front.
    shown: Vec<PathBuf>,
    closed: Vec<PathBuf>,
}

/// Closing was refused or cancelled.
pub(crate) fn forget_closing() {
    ROUND.set(ROUND.get() + 1);
}

/// Whether `p` names one of the `open` files ([`App::open_paths`]).
#[cfg(not(target_arch = "wasm32"))]
pub fn is_open(open: &[PathBuf], p: &std::path::Path) -> bool {
    open.iter().any(|q| fmstore::session::same_file(q, p))
}

/// Whether the file at `p` is open in a window of this program, as listed
/// when the frame began.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn listed(p: &std::path::Path) -> bool {
    PATHS.with_borrow(|open| is_open(open, p))
}

/// Whether `p` may not be replaced: one of `open`, or open in another
/// program, which would go on writing into the file that was there.
/// FileMaker's Save a Copy as step gives error 800 for both.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn taken(open: &[PathBuf], p: &std::path::Path) -> bool {
    is_open(open, p) || crate::external_ui::in_use(p)
}

/// 🔸 Our wording: the specs do not give FileMaker's.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_already(p: &std::path::Path) -> String {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    if crate::i18n::french() {
        format!("« {name} » est ouvert et ne peut pas être remplacé. Choisissez un autre nom.")
    } else {
        format!("“{name}” is open and cannot be replaced. Choose another name.")
    }
}

/// Lists the main window's file and the other open files for
/// [`App::other_windows`], and gives each file's calculations every
/// file's windows (SCH-05 v1.4: `WindowNames` in a calculation field).
pub fn list_files(main: &mut App) {
    let all = std::iter::once(&*main)
        .chain(&main.others)
        .filter_map(App::file_windows)
        .collect();
    FILES.with_borrow_mut(|f| *f = all);
    let paths = main
        .own_paths()
        .chain(main.others.iter().flat_map(App::own_paths));
    PATHS.set(paths.collect());
    let open = PATHS.with_borrow(Clone::clone);
    crate::external_ui::share(main, &open);
    let lists: Vec<_> = std::iter::once(&*main)
        .chain(&main.others)
        .map(App::all_windows)
        .collect();
    let docs =
        std::iter::once(main.doc.as_mut()).chain(main.others.iter_mut().map(|a| a.doc.as_mut()));
    for (d, all) in docs.zip(lists) {
        if let Some(d) = d {
            d.db.windows.file = d.name.clone();
            d.db.windows.all = all;
        }
    }
}

impl App {
    /// The path of this window's file, open or waiting for its login; also
    /// where it is now, when it was renamed or moved since.
    fn own_paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        let login = self.security.login.as_ref().filter(|l| l.source.is_none());
        [
            self.doc.as_ref().and_then(|d| d.path.clone()),
            login.and_then(|l| l.path.clone()),
            self.security.ear.as_ref().and_then(|e| e.path.clone()),
            #[cfg(not(target_arch = "wasm32"))]
            self.disk.moved(),
        ]
        .into_iter()
        .flatten()
    }

    /// The paths of the files open in BaseCraft: those listed when the
    /// frame began and those opened here since.
    pub(crate) fn open_paths(&self) -> Vec<PathBuf> {
        let others = self.others.iter().flat_map(App::own_paths);
        let mut all: Vec<PathBuf> = self.own_paths().chain(others).collect();
        all.extend(PATHS.with_borrow(Clone::clone));
        all
    }

    fn file_windows(&self) -> Option<(String, Stacked)> {
        let front = std::iter::once((self.front_name(), self.win.z));
        let back = self.engine.iter().flat_map(|e| e.windows.iter().rev());
        let all = front.chain(back.map(|w| (w.name.clone(), w.z))).collect();
        Some((self.doc.as_ref()?.name.clone(), all))
    }

    /// SCH-05 v1.2 (`WindowNames`): the other open files' windows as
    /// `(file, window, z)`: those listed this frame, with this file's own
    /// other files as they are now (one a script just opened).
    pub fn other_windows(&self) -> Vec<(String, String, u64)> {
        let own = self.doc.as_ref().map(|d| d.name.as_str());
        let mut files = FILES.with_borrow(Clone::clone);
        for (name, wins) in self.others.iter().filter_map(App::file_windows) {
            match files.iter_mut().find(|(n, _)| *n == name) {
                Some(f) => f.1 = wins,
                None => files.push((name, wins)),
            }
        }
        files
            .into_iter()
            .filter(|(n, _)| Some(n.as_str()) != own)
            .flat_map(|(n, ws)| ws.into_iter().map(move |(w, z)| (n.clone(), w, z)))
            .collect()
    }

    /// SCH-05 v1.4 (X13): every open file's windows as `(file, window)`,
    /// in stacking order, front first.
    pub fn all_windows(&self) -> Vec<(String, String)> {
        let Some((own, mine)) = self.file_windows() else {
            return Vec::new();
        };
        let mine = mine.into_iter().map(|(w, z)| (own.clone(), w, z));
        let mut all: Vec<_> = mine.chain(self.other_windows()).collect();
        all.sort_by_key(|w| std::cmp::Reverse(w.2));
        all.into_iter().map(|(f, w, _)| (f, w)).collect()
    }

    /// After a script: the other files' windows Select Window brought
    /// forward, and the files Close File closed (SCH-05 v1.3 X12, v1.4).
    /// Files that are not in [`App::others`] now: at the end of the frame
    /// ([`Self::do_asked`]).
    pub fn other_files_changed(&mut self, raised: &[(String, String, u64)], closed: &[PathBuf]) {
        for r in raised {
            if !self.others.iter_mut().any(|a| a.raise(r)) {
                ASKED.with_borrow_mut(|x| x.raised.push(r.clone()));
            }
        }
        for p in closed {
            // Shown earlier in the script: not opened again after this.
            ASKED.with_borrow_mut(|x| x.shown.retain(|q| !fmstore::session::same_file(q, p)));
            if self.is_file(p) {
                continue;
            }
            match self.others.iter_mut().find(|a| a.is_file(p)) {
                Some(a) => a.close_as_asked(),
                None => ASKED.with_borrow_mut(|x| x.closed.push(p.clone())),
            }
        }
        self.others.retain(App::busy);
    }

    /// Window `r` (file, name, z) brought forward, when it is this file's.
    fn raise(&mut self, r: &(String, String, u64)) -> bool {
        if self.doc.as_ref().is_none_or(|d| d.name != r.0) {
            return false;
        }
        if r.1 == self.front_name() {
            self.win.z = r.2;
        } else if let Some(i) = self.bg_index(&r.1)
            && let Some(e) = self.engine.as_mut()
        {
            e.windows[i].z = r.2;
        }
        true
    }

    /// Close File, run by another file's script.
    fn close_as_asked(&mut self) {
        let mine = crate::Formats::now();
        // Its typed text is read in its own formats.
        self.formats.unwrap_or(mine).set();
        let name = self.doc.as_ref().map(|d| d.name.clone());
        self.close_all();
        mine.set();
        if self.doc.is_none() {
            FILES.with_borrow_mut(|f| f.retain(|(n, _)| Some(n) != name.as_ref()));
        }
    }

    /// SCH-05 v1.2 X10, §2.7: Open File shows the file's window in front;
    /// a file already open is not read again.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn show_file(&mut self, path: &std::path::Path) {
        if is_open(&self.open_paths(), path) {
            ASKED.with_borrow_mut(|x| x.shown.push(path.to_path_buf()));
            return;
        }
        let mut a = App::default();
        a.load_path(path);
        // SCH-05 v1.4: in front of every file's windows.
        a.win.z = script::stack_stamp();
        self.others.push(a);
    }

    /// Does what [`Asked`] holds; `self` is the first file, with every other
    /// open file in [`App::others`].
    fn do_asked(&mut self, ctx: &egui::Context) {
        let x = ASKED.take();
        if x.raised.is_empty() && x.shown.is_empty() && x.closed.is_empty() {
            return;
        }
        ctx.request_repaint();
        for r in &x.raised {
            let _ = self.raise(r) || self.others.iter_mut().any(|a| a.raise(r));
        }
        for p in &x.closed {
            if self.is_file(p) {
                // The formats now are its own; the next file sets its.
                self.close_all();
            } else if let Some(a) = self.others.iter_mut().find(|a| a.is_file(p)) {
                a.close_as_asked();
            }
            self.others.retain(App::busy);
        }
        #[cfg(not(target_arch = "wasm32"))]
        for p in &x.shown {
            // Its login may still be asked.
            let its = |a: &App| a.own_paths().any(|q| fmstore::session::same_file(&q, p));
            let first = its(self);
            let other = self.others.iter().position(its);
            if !first && other.is_none() {
                // Closed since.
                PATHS.with_borrow_mut(|all| all.retain(|q| !fmstore::session::same_file(q, p)));
                self.show_file(p);
                continue;
            }
            let (a, vp) = match other.filter(|_| !first) {
                Some(k) => {
                    let a = &mut self.others[k];
                    let vp = file_viewport(a.wins.file);
                    (a, vp)
                }
                None => (&mut *self, egui::ViewportId::ROOT),
            };
            a.win.z = script::stack_stamp();
            if !ctx.embed_viewports() {
                let vp = a.viewport_of(a.win.id, vp);
                ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Focus);
            }
        }
    }
}

/// The first OS window of open file `file` ([`State::file`]), when it is
/// not the application's first file.
fn file_viewport(file: u64) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("bc_file", file))
}

/// What a window keeps besides its `script::Window` (which has its found
/// sets): the find requests being edited, the sorts, Layout mode.
#[derive(Default)]
pub struct Extras {
    designer: Option<design::Designer>,
    request: BTreeMap<u32, String>,
    omit: bool,
    requests: Vec<(BTreeMap<u32, String>, bool)>,
    req: usize,
    req_was: Option<(usize, crate::FindRequest)>,
    tabs: BTreeMap<u64, u64>,
    /// Its open popover ([`crate::objects::State::swap_popover`]).
    objs: crate::objects::State,
    page: usize,
    last_sort: BTreeMap<crate::Occ, Vec<engine::SortedBy>>,
    kept_sorts: BTreeMap<crate::Occ, crate::browse::Kept>,
    snapshot: Option<(u32, usize, engine::Record)>,
}

/// The windows of one open file, known by [`script::Window::id`]: two may
/// have one name.
#[derive(Default)]
pub struct State {
    /// Identifies the file's OS windows (viewport ids).
    pub file: u64,
    /// Background windows' extras.
    extras: BTreeMap<u32, Extras>,
    /// The window the file's first OS window shows.
    root: Option<u32>,
    /// Window activated by the user this frame (brought to the front after).
    activate: Option<u32>,
    /// Window to close after this frame.
    close: Option<u32>,
    /// What waits for the answer to the question about a layout.
    closing: Option<Closing>,
    /// The windows whose close triggers ran and let them close, in the try
    /// `.0` ([`ROUND`]).
    let_go: (u64, BTreeSet<u32>),
    /// Front window of the last frame (its OS window gets the focus when
    /// a script or the Window menu changes it).
    last_front: Option<u32>,
    /// OS windows that had the focus last frame.
    focused: BTreeMap<u32, bool>,
    /// What a window draws around the layout (menu bar, toolbar, margins),
    /// as last measured.
    pub chrome: Option<egui::Vec2>,
    /// OS windows: their geometry.
    native: BTreeMap<u32, Native>,
    /// Embedded windows: the geometry last applied.
    placed: BTreeMap<u32, Placed>,
    /// Adjust Window asked by a script.
    pub adjust: Option<(u32, script::Adjust)>,
    /// Arrange All Windows: where embedded windows go.
    arranged: BTreeMap<u32, egui::Rect>,
    /// Scroll Window steps not yet done, in order.
    pub scroll: Vec<(u32, u16)>,
    /// APP-13 §2.1 Window › Hide Window: the windows hidden. They stay
    /// open, are not drawn, and are listed under Show Window.
    pub hidden: BTreeSet<u32>,
}

/// What is closing.
#[derive(Clone, Copy)]
enum Closing {
    File,
    Quit,
}

/// A window's [top, left, width, height] as scripts see it: the outer
/// size and place (CAL-32 §2.2).
type Geometry = [f64; 4];

fn geometry(w: &script::Window) -> Geometry {
    [w.top, w.left, w.width, w.height]
}

fn set_geometry(w: &mut script::Window, g: Geometry) {
    [w.top, w.left, w.width, w.height] = g;
}

/// An OS window's geometry.
struct Native {
    /// Its script geometry as last measured or applied: another one is
    /// asked by a script.
    known: Geometry,
    /// Asked and not seen yet: the rectangle before, and the frames left to
    /// wait for the new one.
    wait: Option<(egui::Rect, u8)>,
    /// What its [`egui::ViewportBuilder`] says, always the same: egui
    /// makes a command of each change.
    size: egui::Vec2,
    pos: Option<egui::Pos2>,
    maximized: bool,
    minimized: bool,
}

impl Native {
    fn new(known: Geometry) -> Native {
        Native {
            known,
            wait: None,
            size: egui::Vec2::ZERO,
            pos: None,
            maximized: false,
            minimized: false,
        }
    }
}

/// An embedded window's geometry (top, left, width, height) as last
/// applied, and its rectangle before Maximize.
struct Placed {
    geo: Option<Geometry>,
    restore: Option<egui::Rect>,
}

impl State {
    /// Whether the OS window of window `id` just got the focus.
    fn gained(&mut self, id: u32, now: bool) -> bool {
        let was = self.focused.insert(id, now).unwrap_or(false);
        now && !was
    }

    pub fn new() -> State {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        State {
            file: NEXT.fetch_add(1, Ordering::Relaxed),
            ..Default::default()
        }
    }

    /// The front panels of window `id`, behind.
    pub(crate) fn panels(&self, id: u32) -> BTreeMap<u64, u64> {
        let x = self.extras.get(&id);
        x.map_or_else(BTreeMap::new, |x| x.tabs.clone())
    }

    /// The windows behind with layout changes, unless they are saved
    /// without asking.
    pub(crate) fn unsaved_layouts(&self) -> Vec<u32> {
        let ask = !crate::prefs::get().flag(crate::SAVE_LAYOUTS_SILENTLY);
        let changed = |x: &Extras| x.designer.as_ref().is_some_and(|ds| ds.changed());
        let all = self.extras.iter().filter(|(_, x)| ask && changed(x));
        all.map(|(id, _)| *id).collect()
    }

    /// Layout Mode in the windows behind.
    pub(crate) fn designers(&mut self) -> impl Iterator<Item = &mut design::Designer> {
        self.extras.values_mut().filter_map(|x| x.designer.as_mut())
    }
}

/// One entry of the Window menu: file, window name, OS window.
#[derive(Clone)]
struct Listed {
    file: u64,
    id: u32,
    name: String,
    viewport: egui::ViewportId,
}

/// Where a window's body keeps its scroll offset, height and content
/// height of the last frame (Scroll Window).
pub(crate) fn body_scroll_id(file: u64, window: u32) -> egui::Id {
    egui::Id::NULL.with(("bc_body_scroll", file, window))
}

/// A row's layout, view, record and place in the found set.
pub(crate) type RowOf = (usize, View, usize, usize);

/// The current record's row, drawn in List or Table view.
#[derive(Clone, Copy, Default)]
pub(crate) struct Row {
    pub of: RowOf,
    /// Its top and bottom, from the top of what scrolls.
    pub y: [f32; 2],
    /// How high the window's top and bottom are covered (the navigation
    /// parts, a list's header and footer, a table's headings).
    pub covered: [f32; 2],
}

impl Row {
    fn id() -> egui::Id {
        egui::Id::NULL.with("bc_current_row")
    }

    /// The window that is drawn has this current row.
    pub fn drawn(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }

    /// The row the window just drawn has, once.
    pub fn take(ctx: &egui::Context) -> Option<Row> {
        ctx.data_mut(|d| d.remove_temp(Self::id()))
    }

    /// The offset that shows the row, from `offset`, in a window `page`
    /// high at a zoom of `z`: the same if it is in sight, else no further
    /// than it takes (FileMaker 26).
    pub fn in_sight(&self, offset: f32, page: f32, z: f32) -> f32 {
        let [top, bottom] = [self.y[0] - self.covered[0], self.y[1] + self.covered[1]];
        offset.max(bottom * z - page).min(top * z).max(0.0)
    }
}

fn listed_id(next: bool) -> egui::Id {
    egui::Id::NULL.with(("bc_windows", next))
}

/// Starts a frame of the whole app: the windows listed during the last
/// frame become the Window menu's list.
pub fn begin_frame(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let next: Vec<Listed> = d.get_temp(listed_id(true)).unwrap_or_default();
        d.insert_temp(listed_id(false), next);
        d.insert_temp(listed_id(true), Vec::<Listed>::new());
    });
}

fn list_window(ctx: &egui::Context, l: Listed) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Listed>>(listed_id(true))
            .push(l)
    });
}

/// Our wording.
/// Set while the application's window is asked to close to quit.
fn quit_id() -> egui::Id {
    egui::Id::NULL.with("bc_quit")
}

/// Asks the application to quit ([`App::quit`]), whatever is open: unlike
/// the close box of its first window ([`App::close_first`]).
pub(crate) fn ask_quit(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(quit_id(), true));
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
}

const LAYOUT_ELSEWHERE: &str = "This layout cannot be modified in this window because it has unsaved changes in a different window. Save or revert them there first.";

impl App {
    /// The front window's name.
    pub fn front_name(&self) -> String {
        match (&self.doc, self.win.name.is_empty()) {
            (Some(d), true) => d.name.clone(),
            _ => self.win.name.clone(),
        }
    }

    /// The file's windows, front first, then the most recently active.
    pub fn window_names(&self) -> Vec<String> {
        let mut v = vec![self.front_name()];
        if let Some(e) = &self.engine {
            v.extend(e.windows.iter().rev().map(|w| w.name.clone()));
        }
        v
    }

    /// [`Self::window_names`]' ids.
    fn window_ids(&self) -> Vec<u32> {
        let back = self.engine.iter().flat_map(|e| e.windows.iter().rev());
        std::iter::once(&self.win)
            .chain(back)
            .map(|w| w.id)
            .collect()
    }

    fn by_id(&self, id: u32) -> Option<&script::Window> {
        let back = self.engine.iter().flat_map(|e| &e.windows);
        std::iter::once(&self.win).chain(back).find(|w| w.id == id)
    }

    fn by_id_mut(&mut self, id: u32) -> Option<&mut script::Window> {
        let back = self.engine.iter_mut().flat_map(|e| &mut e.windows);
        std::iter::once(&mut self.win)
            .chain(back)
            .find(|w| w.id == id)
    }

    fn behind(&self, id: u32) -> Option<&script::Window> {
        self.engine.as_ref()?.windows.iter().find(|w| w.id == id)
    }

    /// Window `id`'s place among the background ones.
    fn bg_at(&self, id: u32) -> Option<usize> {
        self.engine
            .as_ref()?
            .windows
            .iter()
            .position(|w| w.id == id)
    }

    fn name_of(&self, id: u32) -> String {
        if id == self.win.id {
            return self.front_name();
        }
        self.by_id(id).map_or(String::new(), |w| w.name.clone())
    }

    fn bg_index(&self, name: &str) -> Option<usize> {
        self.engine
            .as_ref()?
            .windows
            .iter()
            .rposition(|w| w.name == name)
    }

    /// Takes a window's state as scripts see it, back into the app fields.
    pub fn apply_window(&mut self, window: script::Window) {
        self.view = window.view;
        self.win = window.clone();
        // Its front panels are already back with its extras.
        let tabs = std::mem::take(&mut self.tabs);
        self.show_layout_id(window.layout);
        self.tabs = tabs;
        self.mode = Some(match window.mode {
            script::Mode::Find => Mode::Find,
            script::Mode::Preview => Mode::Preview,
            script::Mode::Browse => Mode::Browse,
        });
        self.take_found(window);
    }

    /// Records `del` (sorted indexes) of table `t` are gone: the back
    /// windows' found sets and those the front one keeps follow.
    pub(crate) fn back_windows_forget(&mut self, t: u32, del: &[usize]) {
        if let (Some(e), Some(d)) = (self.engine.as_mut(), self.doc.as_ref()) {
            e.records_removed(&d.db, t, del);
            self.win.records_removed(&d.db, t, del);
        }
    }

    /// [`Self::back_windows_forget`] when records of `t` moved.
    pub(crate) fn back_windows_moved(&mut self, t: u32, m: &script::Moved) {
        if let (Some(e), Some(d)) = (self.engine.as_mut(), self.doc.as_ref()) {
            e.records_moved(&d.db, t, m);
            self.win.records_moved(&d.db, t, m);
        }
    }

    /// The front window's requests, front panels and sorts stay with it when
    /// a script brings another to the front.
    pub(crate) fn leave_front(&mut self) {
        let Some(now) = self.behind(self.win.id).map(|w| w.layout) else {
            return;
        };
        let mut x = self.copied_extras();
        // The script changed its layout before: the panels are not of this one.
        let layouts = self.doc.as_ref().map(|d| &d.layouts);
        if layouts.and_then(|l| l.get(self.layout)).map(|l| l.id) != Some(now) {
            x.tabs.clear();
        }
        self.objs.swap_popover(&mut x.objs);
        self.wins.extras.insert(self.win.id, x);
    }

    /// A script brought window `id` to the front: its panels (when it still
    /// shows the same layout) and its sorts come back, not those of the one
    /// left. Its Layout mode is [`Self::settle_extras`]'s.
    pub(crate) fn enter_front(&mut self, id: u32, same_layout: bool) {
        let x = self.wins.extras.entry(id).or_default();
        self.tabs = std::mem::take(&mut x.tabs);
        self.objs.swap_popover(&mut x.objs);
        if !same_layout {
            self.tabs.clear();
            self.objs.popover = None;
        }
        self.last_sort = std::mem::take(&mut x.last_sort);
        self.kept_sorts = std::mem::take(&mut x.kept_sorts);
    }

    /// The front panels a script leaves in each window.
    pub(crate) fn take_panels(&mut self, front: &script::Window) {
        self.tabs.clone_from(&front.panels);
        for w in self.engine.iter().flat_map(|e| &e.windows) {
            if let Some(x) = self.wins.extras.get_mut(&w.id) {
                x.tabs.clone_from(&w.panels);
            }
        }
    }

    /// What a copy of the front window starts with: not its Layout mode.
    fn copied_extras(&self) -> Extras {
        Extras {
            request: self.request.clone(),
            omit: self.omit,
            requests: self.requests.clone(),
            req: self.req,
            req_was: self.req_was.clone(),
            tabs: self.tabs.clone(),
            page: self.page,
            last_sort: self.last_sort.clone(),
            kept_sorts: self.kept_sorts.clone(),
            ..Extras::default()
        }
    }

    fn swap_extras(&mut self, x: &mut Extras) {
        use std::mem::swap;
        swap(&mut self.designer, &mut x.designer);
        swap(&mut self.request, &mut x.request);
        swap(&mut self.omit, &mut x.omit);
        swap(&mut self.requests, &mut x.requests);
        swap(&mut self.req, &mut x.req);
        swap(&mut self.req_was, &mut x.req_was);
        swap(&mut self.tabs, &mut x.tabs);
        self.objs.swap_popover(&mut x.objs);
        swap(&mut self.page, &mut x.page);
        swap(&mut self.last_sort, &mut x.last_sort);
        swap(&mut self.kept_sorts, &mut x.kept_sorts);
        swap(&mut self.m5.snapshot, &mut x.snapshot);
    }

    /// Exchanges the front window with background window `i`. Twice with
    /// the same `i` gives the windows back as they were.
    fn swap_with(&mut self, i: usize) -> bool {
        let Some(front) = self.whole_window() else {
            return false;
        };
        let front_id = front.id;
        if self.engine.as_ref().is_none_or(|e| i >= e.windows.len()) {
            return false;
        }
        self.park();
        let Some(bg) = self
            .engine
            .as_mut()
            .and_then(|e| e.windows.get_mut(i))
            .map(|w| std::mem::replace(w, front))
        else {
            return false;
        };
        let mut x = self.wins.extras.remove(&bg.id).unwrap_or_default();
        self.swap_extras(&mut x);
        self.wins.extras.insert(front_id, x);
        self.apply_window(bg);
        // Read again each frame while nothing is typed; its record may have
        // moved since.
        let d = self.doc.as_ref();
        self.m5.snapshot.take_if(|(t, r, x)| {
            d.and_then(|d| d.db.table(*t)?.records.get(*r))
                .is_none_or(|now| now.id != x.id)
        });
        // What the front one cannot leave behind (a new record typed in, other
        // files' records) is still open here, while the other is drawn: its
        // own edit stays aside, or it would be taken for the front one's.
        if !self.any_open() {
            self.unpark();
        }
        if self.designer.is_some() {
            self.mode = Some(Mode::Layout);
        }
        true
    }

    /// [`Self::select_id`] by name.
    #[cfg(test)]
    pub fn select_window(&mut self, name: &str) {
        let i = self.bg_index(name);
        let w = i.and_then(|i| self.engine.as_ref()?.windows.get(i));
        if let Some(id) = w.map(|w| w.id) {
            self.select_id(id);
        }
    }

    /// Brings window `id` to the front (Window menu, a click in it).
    pub(crate) fn select_id(&mut self, id: u32) {
        if self.bg_at(id).is_none() {
            return;
        }
        // The field typed in is left; FileMaker 26: the record stays open
        // in the window left.
        let left = self.leave_field();
        if !self.or_later(left, move |a| a.select_id(id))
            || !self.may_leave_window() && !self.commit_then(move |a| a.select_id(id))
        {
            return;
        }
        // The commit's trigger may have closed or renamed windows.
        let Some(i) = self.bg_at(id) else { return };
        if self.swap_with(i)
            && let Some(e) = self.engine.as_mut()
        {
            self.edits.undo.clear();
            self.dirty |= self.editing.is_some();
            // The window left behind is now the most recently active.
            let w = e.windows.remove(i);
            e.windows.push(w);
            self.win.z = script::stack_stamp();
        }
    }

    /// Window › New Window: a copy of the front window (layout, found set,
    /// sort, mode) named "<file> - 2", as FileMaker's. APP-13 §2.1 (W02):
    /// from Layout mode too, the new window in Layout mode on the same
    /// layout; the window left behind keeps its own Layout mode.
    pub fn new_window(&mut self) {
        if self.engine.is_none() || self.is_hidden_front() {
            return;
        }
        if self.designer.is_none() {
            let step = fmp12::scripts::Step::new(fmp12::scripts::id::NEW_WINDOW);
            self.start_run(move |e, h| e.start_step(h, &step));
            return;
        }
        // A script run leaves Layout mode, so the window is made here as
        // the New Window step makes it. ponytail: the new window's layout
        // is the one saved in the file, without the source window's
        // unsaved changes (🔸 in APP-13 §5); see [`Self::share_layouts`].
        let (Some(front), Some(d)) = (self.whole_window(), self.doc.as_ref()) else {
            return;
        };
        let mut fresh = design::Designer::new(d, self.layout);
        if let Some(ds) = &self.designer {
            fresh.fronts.clone_from(&ds.fronts);
        }
        let Some(e) = self.engine.as_mut() else {
            return;
        };
        let mut w = front.clone();
        w.id = 1 + e.windows.iter().map(|x| x.id).fold(w.id, u32::max);
        let mut names: Vec<&str> = e.windows.iter().map(|w| w.name.as_str()).collect();
        names.push(&front.name);
        let name = fmstore::runtime::windowsteps::new_window_name(&front.name, &names, &d.name);
        w.name = name;
        w.field = None;
        w.object.clear();
        w.portal_row = 0;
        w.hidden = false;
        w.z = script::stack_stamp();
        w.style = 0;
        w.parent = Some(front.id);
        w.menu_set = None;
        e.windows.push(front.clone());
        let mut x = self.copied_extras();
        self.swap_extras(&mut x);
        self.designer = Some(fresh);
        self.wins.extras.insert(front.id, x);
        // APP-13 v1.2 §2.5: it opens maximised, as the first window.
        self.wins.adjust = Some((w.id, script::Adjust::Maximize));
        self.win = w;
        self.mode = Some(Mode::Layout);
    }

    /// APP-D6 R9: one window at a time changes a layout. A change made in
    /// the front window while a window behind has unsaved changes of the same
    /// layout is refused, with an alert; the windows behind without changes
    /// show the layout as it was last saved. So no window saves over what
    /// another one did. ponytail: FileMaker (deduced) also refuses once the
    /// other window has saved, until it leaves the layout; here the change is
    /// then accepted, on the layout as saved.
    pub(crate) fn share_layouts(&mut self) {
        let Some(d) = self.doc.as_ref() else { return };
        let open: Vec<u32> = (self.engine.iter().flat_map(|e| &e.windows))
            .map(|w| w.id)
            .collect();
        let mut held = false;
        for (id, x) in &mut self.wins.extras {
            let Some(ds) = x.designer.as_mut().filter(|_| open.contains(id)) else {
                continue;
            };
            if ds.changed() {
                let id = ds.layout.id;
                held |= self.designer.as_ref().is_some_and(|f| f.layout.id == id);
            } else if ds.outdated(d) {
                ds.start_over(d);
            }
        }
        if let Some(ds) = self.designer.as_mut().filter(|ds| held && ds.changed()) {
            ds.start_over(d);
            let msg = crate::tr(LAYOUT_ELSEWHERE).to_string();
            self.messages.push((String::new(), msg));
        }
    }

    /// Whether the front window (the one whose menus are drawn) is hidden.
    pub fn is_hidden_front(&self) -> bool {
        self.wins.hidden.contains(&self.win.id)
    }

    /// The file's hidden windows, as Window › Show Window lists them.
    pub fn hidden_windows(&self) -> Vec<String> {
        self.window_ids()
            .into_iter()
            .filter(|id| self.wins.hidden.contains(id))
            .map(|id| self.name_of(id))
            .collect()
    }

    /// APP-13 §2.1 Window › Hide Window: the front window stays open but
    /// is no longer drawn (`Get ( WindowVisible )` 0); the most recent
    /// visible window comes to the front. With no other visible window
    /// the application window stays, empty, with the hidden window's
    /// menus (W05).
    pub fn hide_window(&mut self) {
        if self.doc.is_none() || self.is_hidden_front() {
            return;
        }
        self.wins.hidden.insert(self.win.id);
        self.win.hidden = true;
        let next = self.engine.as_ref().and_then(|e| {
            e.windows
                .iter()
                .rev()
                .find(|w| !self.wins.hidden.contains(&w.id))
                .map(|w| w.id)
        });
        if let Some(id) = next {
            self.select_id(id);
        }
    }

    /// Window › Show Window › entry: hidden window `name` drawn again, at
    /// the front, its mode and layout unchanged (W04).
    pub fn show_window(&mut self, name: &str) {
        let ids = self.window_ids();
        let mut named = ids.iter().filter(|id| self.name_of(**id) == name);
        let hidden = named.clone().find(|id| self.wins.hidden.contains(id));
        let Some(&id) = hidden.or_else(|| named.next()) else {
            return self.show_hidden_file(name);
        };
        self.wins.hidden.remove(&id);
        if let Some(w) = self.by_id_mut(id) {
            w.hidden = false;
        }
        self.select_id(id);
    }

    /// File › Close (Ctrl+W): closes the front window; the file's last
    /// window closes the file.
    pub fn close_window(&mut self) {
        self.close_id(self.win.id);
    }

    #[cfg(test)]
    pub(crate) fn close_named(&mut self, name: &str) {
        let ids = self.window_ids();
        if let Some(id) = ids.into_iter().find(|id| self.name_of(*id) == name) {
            self.close_id(id);
        }
    }

    fn close_id(&mut self, id: u32) {
        if self.by_id(id).is_none() {
            return;
        }
        // A record or a changed layout is open in it: its alerts show with
        // it in front.
        let changed = |x: &Extras| x.designer.as_ref().is_some_and(|ds| ds.changed());
        let asks = self.has_parked(id) || self.wins.extras.get(&id).is_some_and(changed);
        if id != self.win.id && asks {
            // The front one is left first, whose own alerts wait for their
            // answer: the window stays until then.
            let left = self.leave_field();
            if !self.or_later(left, move |a| a.close_id(id))
                || !self.may_leave_window() && !self.commit_then(move |a| a.close_id(id))
            {
                return;
            }
            self.select_id(id);
            if id != self.win.id {
                return;
            }
        }
        // FileMaker 26: a changed layout is asked about first.
        if self.designer.is_some() && id == self.win.id {
            self.leave_layout(design::Then::Close);
            return;
        }
        let again = move |a: &mut Self| a.close_id(id);
        if id == self.win.id && !self.commit_then(again) {
            return;
        }
        if !self.window_close(id, again) {
            return;
        }
        if id != self.win.id {
            if let Some(i) = self.bg_at(id)
                && let Some(e) = self.engine.as_mut()
            {
                e.windows.remove(i);
                self.wins.extras.remove(&id);
            }
            return;
        }
        self.close_front();
    }

    /// The question about a layout of the file that closes was answered: it
    /// closes, or stays (Cancel).
    fn close_after_layout(&mut self) {
        if self.designer.as_ref().is_some_and(|ds| ds.ask.is_some()) {
            return;
        }
        match self.wins.closing.take() {
            Some(_) if self.designer.is_some() => forget_closing(),
            Some(Closing::File) => self.close_all(),
            Some(Closing::Quit) => self.leaving.quit = true,
            None => {}
        }
    }

    /// The front window closes, its record committed and OnWindowClose
    /// done.
    fn close_front(&mut self) {
        // OnWindowClose's script may have opened a record.
        if !self.commit_then(Self::close_front) {
            return;
        }
        let next = self.engine.as_mut().and_then(|e| e.windows.pop());
        match next {
            Some(w) => {
                let mut x = self.wins.extras.remove(&w.id).unwrap_or_default();
                self.swap_extras(&mut x);
                self.apply_window(w);
                // The record it has open comes back.
                self.settle_parked();
                if self.designer.is_some() {
                    self.mode = Some(Mode::Layout);
                }
            }
            None => self.close_file(),
        }
    }

    /// Closes the file. Its changes are written first (FileMaker saves as
    /// it goes); a file that cannot be written asks before dropping them
    /// ([`App::close_question`]).
    pub fn close_file(&mut self) {
        if !self.settled_for(Closing::File) {
            return;
        }
        if self.any_open() || self.any_parked() {
            let ok = self.commit_windows();
            if !self.or_later(ok, Self::close_file) {
                return;
            }
        }
        // Unsaved scripts: the workspace's question first.
        if self.workspace.dirty {
            self.workspace.open = true;
            self.workspace.ask_close = true;
            return;
        }
        self.end_transaction();
        self.flush();
        self.remote_flush();
        if self.dirty && self.doc.is_some() {
            self.ask_close = true;
            return;
        }
        self.close_now();
    }

    /// Closes the file as it is. The next open file, if any, takes its place.
    pub fn close_now(&mut self) {
        let mut others = std::mem::take(&mut self.others);
        let incoming = self.incoming.clone();
        *self = if others.is_empty() {
            App::default()
        } else {
            others.remove(0)
        };
        if let Some(f) = self.formats {
            f.set();
        }
        self.incoming = incoming;
        self.others.append(&mut others);
    }

    /// Draws every window of the file: the one the first OS window shows
    /// in `ui`, the others in their own OS windows.
    pub fn windows_frame(&mut self, ui: &mut egui::Ui) {
        self.close_after_layout();
        let ctx = ui.ctx().clone();
        let ids = self.window_ids();
        let front = self.win.id;
        self.settle_extras(&ids);
        let root = match self.wins.root {
            Some(r) if ids.contains(&r) => r,
            _ => {
                // The first OS window takes that window's place and size.
                self.wins.native.remove(&front);
                self.wins.root = Some(front);
                front
            }
        };
        let embedded = ctx.embed_viewports();
        let root_vp = ctx.viewport_id();
        // The window a script or the menu just brought forward gets the focus.
        if let Some(last) = self.wins.last_front.replace(front)
            && last != front
        {
            let vp = self.viewport_of(front, root_vp);
            ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Focus);
        }
        // Hidden windows: closed ones, and those a script shows again, are
        // forgotten; a hidden one is not listed, and the first OS window
        // shows it as the empty application window.
        let mut hidden = std::mem::take(&mut self.wins.hidden);
        hidden.retain(|id| self.by_id(*id).is_some_and(|w| w.hidden));
        self.wins.hidden = hidden;
        if !self.wins.hidden.contains(&root) {
            list_window(
                &ctx,
                Listed {
                    file: self.wins.file,
                    id: root,
                    name: self.name_of(root),
                    viewport: root_vp,
                },
            );
        }
        let focused = ui.input(|i| i.viewport().focused == Some(true));
        let focused = self.wins.gained(root, focused);
        let blocked = self.modal_child(root).is_some();
        if self.doc.is_some() && !blocked && (focused || embedded && pressed_on_background(&ctx)) {
            self.wins.activate = Some(root);
        }
        let keys = !embedded || root == front;
        self.draw_window(ui, root, keys);
        // In the browser the page stays as it is.
        if !embedded {
            self.follow_script(&ctx, root, root_vp);
        }
        if root_vp == egui::ViewportId::ROOT || !embedded {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.title_of(root)));
        }
        let hidden = &self.wins.hidden;
        let shown = ids.iter().filter(|id| **id != root && !hidden.contains(id));
        let shown: Vec<u32> = shown.copied().collect();
        for id in shown {
            let vp = self.viewport_of(id, root_vp);
            list_window(
                &ctx,
                Listed {
                    file: self.wins.file,
                    id,
                    name: self.name_of(id),
                    viewport: vp,
                },
            );
            let size = self.size_of(id).unwrap_or(egui::vec2(1000.0, 760.0));
            let style = self.by_id(id).map_or(0, |w| w.style);
            let mut b = styled(
                egui::ViewportBuilder::default()
                    .with_title(self.title_of(id))
                    .with_inner_size(size)
                    .with_app_id("basecraft"),
                style,
            );
            // SCR-16 v1.2 §2.4: a Card is centred on its parent's content
            // area, no larger than it.
            let card_in = self.card_parent(&ctx, id, root_vp, embedded);
            if !embedded && let Some(pr) = card_in {
                let size = size.min(pr.size());
                b = b
                    .with_inner_size(size)
                    .with_position(pr.center() - size / 2.0);
            } else if !embedded {
                b = self.made(&ctx, id, root_vp, b);
            }
            if embedded && let Some(r) = self.place(&ctx, id, vp, card_in) {
                // An egui::Window takes its size only at creation: held at
                // the new size for this frame, resizable by hand after.
                b = b
                    .with_min_inner_size(r.size())
                    .with_max_inner_size(r.size());
            }
            let blocked = self.modal_child(id).is_some();
            let keys = !embedded || id == front;
            ctx.show_viewport_immediate(vp, b, |ui, _| {
                let (close, focused) = ui.input(|i| {
                    (
                        i.viewport().close_requested(),
                        i.viewport().focused == Some(true),
                    )
                });
                // (In the page, the request is the page's own.)
                if close && !blocked && !embedded {
                    self.wins.close = Some(id);
                }
                let focused = self.wins.gained(id, focused);
                let pressed =
                    embedded && ui.ui_contains_pointer() && ui.input(|i| i.pointer.any_pressed());
                if (focused || pressed) && !blocked {
                    self.wins.activate = Some(id);
                }
                self.draw_window(ui, id, keys);
            });
            if !embedded && card_in.is_none() {
                self.follow_script(&ctx, id, vp);
            }
        }
        if self
            .wins
            .adjust
            .as_ref()
            .is_some_and(|(id, _)| *id == root || !ids.contains(id))
        {
            self.wins.adjust = None;
        }
        self.wins.placed.retain(|id, _| ids.contains(id));
        // A window shown again gets a new OS window, made where it was.
        let hidden = &self.wins.hidden;
        let drawn = |id: &u32| ids.contains(id) && (*id == root || !hidden.contains(id));
        self.wins.native.retain(|id, _| drawn(id));
        self.wins.focused.retain(|id, _| ids.contains(id));
        if let Some(id) = self.wins.close.take() {
            self.close_id(id);
        }
        if let Some(id) = self.wins.activate.take() {
            if id != self.win.id {
                self.select_id(id);
                // The user chose it: no focus command back to it.
                self.wins.last_front = Some(self.win.id);
            } else {
                // SCH-05 v1.4: in front of every file's windows.
                self.win.z = script::stack_stamp();
            }
        }
    }

    /// The Layout mode of a window a script closed, or brought to the front
    /// (its state is not in the app's fields): its changes are kept, as
    /// when a script runs in it.
    fn settle_extras(&mut self, open: &[u32]) {
        let front = self.win.id;
        let stray = |id: &u32| *id == front || !open.contains(id);
        let strays: Vec<u32> = self.wins.extras.keys().copied().filter(stray).collect();
        for id in strays {
            let x = self.wins.extras.remove(&id);
            if let Some(mut ds) = x.and_then(|x| x.designer)
                && ds.changed()
                && let Some(d) = self.doc.as_mut()
            {
                ds.apply(d);
                self.dirty = true;
            }
        }
    }

    /// A script closes window `id`, behind, whose layout has unsaved
    /// changes (SCR-D7 R29, with error capture on too).
    pub(crate) fn ask_layout_of(&mut self, ctx: &egui::Context, id: u32) -> Option<script::Answer> {
        let save = crate::ask_save_layout(ctx)?;
        let Some(save) = save else {
            return Some(script::Answer::Cancel);
        };
        let ds = (self.wins.extras.get_mut(&id)).and_then(|x| x.designer.take());
        if let (true, Some(mut ds), Some(d)) = (save, ds, self.doc.as_mut()) {
            ds.apply(d);
            self.dirty = true;
        }
        Some(script::Answer::Continue)
    }

    /// Outer size a window's script state asks for.
    fn size_of(&self, id: u32) -> Option<egui::Vec2> {
        let w = self.by_id(id)?;
        let some = w.width > 0.0 && w.height > 0.0;
        some.then_some(egui::vec2(w.width as f32, w.height as f32))
    }

    /// What the frame of OS window `vp` adds to its content; before any
    /// measure, Windows'.
    fn frame_of(ctx: &egui::Context, vp: egui::ViewportId) -> egui::Vec2 {
        ctx.input(|i| {
            let v = i.raw.viewports.get(&vp)?;
            Some(v.outer_rect?.size() - v.inner_rect?.size())
        })
        .unwrap_or(egui::vec2(16.0, 39.0))
    }

    /// Before the scripts of a frame: each OS window's rectangle is its
    /// window's `Get ( WindowTop )`, `Left`, `Width` and `Height` (CAL-32
    /// §2.2), unless a script just asked for another one.
    pub(crate) fn measure_windows(&mut self, ctx: &egui::Context) {
        if ctx.embed_viewports() || self.doc.is_none() {
            return;
        }
        let root_vp = ctx.viewport_id();
        let root = self.wins.root.unwrap_or(self.win.id);
        for id in self.window_ids() {
            let vp = match id == root {
                true => root_vp,
                false => self.viewport_of(id, root_vp),
            };
            let seen = ctx.input(|i| {
                let v = i.raw.viewports.get(&vp)?;
                Some((v.outer_rect, v.minimized))
            });
            let Some((rect, minimized)) = seen else {
                continue;
            };
            let Some(state) = self.by_id(id).map(geometry) else {
                continue;
            };
            // The first window asks for no geometry of its own.
            let default = geometry(&script::Window::default());
            if id == root && state == default {
                let native = self.wins.native.entry(id);
                native.or_insert_with(|| Native::new(state));
            }
            let Some(n) = self.wins.native.get_mut(&id) else {
                continue;
            };
            // Minimised by a script, shown again by the user.
            let now = minimized.unwrap_or(n.minimized);
            let was = std::mem::replace(&mut n.minimized, now);
            let restored = was && !n.minimized;
            let rect = rect.filter(|_| n.known == state && !n.minimized);
            let now = rect.and_then(|rect| {
                n.wait = n.wait.filter(|w| w.0 == rect && w.1 > 0);
                if let Some(w) = &mut n.wait {
                    w.1 -= 1;
                    return None;
                }
                let r = |v: f32| f64::from(v.round());
                n.known = [
                    r(rect.top()),
                    r(rect.left()),
                    r(rect.width()),
                    r(rect.height()),
                ];
                Some(n.known)
            });
            let restored = restored && !self.wins.hidden.contains(&id);
            if let Some(w) = self.by_id_mut(id) {
                w.hidden &= !restored;
                if let Some(now) = now {
                    set_geometry(w, now);
                }
            }
        }
    }

    /// OS window `b` of window `id`, made at the size and place its script
    /// state has: those asked, else the active window's (SCR-16 §2.4), as
    /// it was: maximised too (APP-13 v1.2 §2.5).
    fn made(
        &mut self,
        ctx: &egui::Context,
        id: u32,
        root_vp: egui::ViewportId,
        b: egui::ViewportBuilder,
    ) -> egui::ViewportBuilder {
        let Some(w) = self.by_id(id) else { return b };
        if !self.wins.native.contains_key(&id) {
            let geo = geometry(w);
            let same = |p: &u32| self.by_id(*p).is_some_and(|p| geometry(p) == geo);
            let full = w.parent.filter(same).is_some_and(|p| {
                let vp = self.viewport_of(p, root_vp);
                ctx.input(|i| i.raw.viewports.get(&vp).and_then(|v| v.maximized)) == Some(true)
            });
            let ask = |x: &mut (u32, script::Adjust)| *x == (id, script::Adjust::Maximize);
            let full = self.wins.adjust.take_if(ask).is_some() || full;
            // Without any measure the state's place is no real one.
            let default = geometry(&script::Window::default());
            let measured = self.wins.native.values().any(|n| n.known != default);
            let at = egui::pos2(geo[1] as f32, geo[0] as f32);
            let size = self.size_of(id).unwrap_or(egui::vec2(1000.0, 760.0));
            let n = Native {
                size: (size - Self::frame_of(ctx, root_vp)).max(egui::Vec2::ZERO),
                pos: (measured || geo[..2] != default[..2]).then_some(at),
                maximized: full,
                ..Native::new(geo)
            };
            self.wins.native.insert(id, n);
        }
        let Some(n) = self.wins.native.get(&id) else {
            return b;
        };
        let b = b.with_inner_size(n.size);
        let b = match n.pos {
            Some(p) => b.with_position(p),
            None => b,
        };
        if n.maximized {
            b.with_maximized(true)
        } else {
            b
        }
    }

    /// Adjust Window, Move/Resize Window: OS window `vp` of window `id`
    /// takes the geometry a script asked for.
    fn follow_script(&mut self, ctx: &egui::Context, id: u32, vp: egui::ViewportId) {
        use egui::ViewportCommand as C;
        use script::Adjust;
        let info = ctx.input(|i| {
            let v = i.raw.viewports.get(&vp)?;
            Some((v.outer_rect, v.maximized == Some(true)))
        });
        let (rect, mut maximized) = info.unwrap_or_default();
        if let Some((_, a)) = self.wins.adjust.take_if(|x| x.0 == id) {
            maximized = false;
            ctx.send_viewport_cmd_to(
                vp,
                match a {
                    Adjust::Maximize => C::Maximized(true),
                    Adjust::Minimize | Adjust::Hide => C::Minimized(true),
                    Adjust::Restore | Adjust::ResizeToFit => C::Maximized(false),
                },
            );
        }
        let Some(asked) = self.by_id(id).map(geometry) else {
            return;
        };
        let default = geometry(&script::Window::default());
        let n = self.wins.native.entry(id);
        let n = n.or_insert_with(|| Native::new(default));
        if n.known == asked {
            return;
        }
        if maximized {
            ctx.send_viewport_cmd_to(vp, C::Maximized(false));
        }
        if n.known[..2] != asked[..2] {
            let at = egui::pos2(asked[1] as f32, asked[0] as f32);
            ctx.send_viewport_cmd_to(vp, C::OuterPosition(at));
        }
        if n.known[2..] != asked[2..] {
            let size = egui::vec2(asked[2] as f32, asked[3] as f32) - Self::frame_of(ctx, vp);
            ctx.send_viewport_cmd_to(vp, C::InnerSize(size.max(egui::Vec2::ZERO)));
        }
        n.known = asked;
        n.wait = rect.map(|r| (r, 10));
    }

    /// Adjust Window [Resize to Fit]: the engine gave the front window its
    /// layout's size; the outer size has the bars and the frame too
    /// (SCR-16 §2.3: 810 for a layout 777 wide).
    pub(crate) fn fit_window(&mut self, ctx: &egui::Context) {
        // Before any measure: the menu bar and the panel margins.
        let mut more = self.wins.chrome.unwrap_or(egui::vec2(16.0, 41.0));
        if !ctx.embed_viewports() {
            more += Self::frame_of(ctx, self.viewport_of(self.win.id, ctx.viewport_id()));
        }
        self.win.width += f64::from(more.x.round());
        self.win.height += f64::from(more.y.round());
    }

    /// Embedded window `n` (the `egui::Window` of viewport `vp`): moved
    /// and resized when its script geometry changed or Adjust Window asked
    /// for it since the last frame. Gives the rectangle it now takes.
    fn place(
        &mut self,
        ctx: &egui::Context,
        n: u32,
        vp: egui::ViewportId,
        card_in: Option<egui::Rect>,
    ) -> Option<egui::Rect> {
        // The id egui::Window::from_viewport gives the window's area.
        let id = egui::Id::unique(vp);
        let geo = self.by_id(n).map(geometry);
        let page = ctx.content_rect();
        let asked = geo.map(|[t, l, w, h]| {
            let at = page.min + egui::vec2(l as f32, t as f32);
            egui::Rect::from_min_size(at, egui::vec2(w as f32, h as f32))
        });
        // A new window: egui places it, at the size it asks for.
        let p = self.wins.placed.entry(n).or_insert(Placed {
            geo: geo.map(|[_, _, w, h]| [0.0, 0.0, w, h]),
            restore: None,
        });
        let mut state = egui::AreaState::load(ctx, id)?;
        let mut to = None;
        match self.wins.adjust.take_if(|x| x.0 == n).map(|a| a.1) {
            Some(script::Adjust::Maximize) => {
                p.restore.get_or_insert(state.rect());
                to = Some(page);
            }
            Some(script::Adjust::Restore) => to = p.restore.take(),
            Some(script::Adjust::ResizeToFit) => {
                p.restore = None;
                p.geo = None;
            }
            _ => {}
        }
        if let Some(r) = self.wins.arranged.remove(&n) {
            p.restore = None;
            to = Some(r);
        }
        if to.is_none() && p.geo != geo {
            p.geo = geo;
            to = asked;
        }
        // A Card: centred on its parent, every frame (it has no title bar
        // to be moved by).
        if let Some(pr) = card_in {
            let size = asked
                .map_or(state.rect().size(), |a| a.size())
                .min(pr.size());
            let r = egui::Rect::from_center_size(pr.center(), size);
            to = (state.rect() != r).then_some(r);
        }
        let to = to?;
        // The new size too, or the old one pushes it back inside the page.
        state.size = Some(to.size());
        state.set_left_top_pos(to.min);
        let layer = egui::LayerId::new(egui::Order::Middle, id);
        ctx.memory_mut(|m| m.areas_mut().set_state(layer, state));
        Some(to)
    }

    /// The window shown in OS window `vp`, the file's first OS window
    /// being `root` (when windows are embedded in it, the front window).
    pub fn window_at(
        &self,
        vp: egui::ViewportId,
        root: egui::ViewportId,
        embedded: bool,
    ) -> Option<u32> {
        if vp == root {
            self.doc.as_ref()?;
            return match embedded {
                true => Some(self.win.id),
                false => self.wins.root,
            };
        }
        self.window_ids()
            .into_iter()
            .find(|id| self.viewport_of(*id, root) == vp)
    }

    pub(crate) fn viewport_of(&self, id: u32, root: egui::ViewportId) -> egui::ViewportId {
        if Some(id) == self.wins.root {
            root
        } else {
            egui::ViewportId::from_hash_of(("bc_window", self.wins.file, id))
        }
    }

    fn title_of(&mut self, id: u32) -> String {
        if id == self.win.id {
            return self.window_title();
        }
        match self.bg_at(id) {
            Some(i) => {
                self.swap_with(i);
                let t = self.window_title();
                self.swap_with(i);
                t
            }
            None => String::new(),
        }
    }

    /// Draws window `id`, swapping it to the front for the time of its frame.
    /// Widget ids are scoped by window: the same field shown in two
    /// windows is two widgets, and keeps its focus when its window comes
    /// to the front.
    fn draw_window(&mut self, ui: &mut egui::Ui, id: u32, keys: bool) {
        // SCR-16 v1.2 §2.4: a Dialog or Card keeps its parent disabled; a
        // Card with « Estomper la fenêtre parente » dims its content area.
        let child = self.modal_child(id).map(|w| w.style);
        if child.is_some() {
            // ponytail: egui greys a disabled window; FileMaker's parent
            // keeps its look (only the Card's dim layer shows).
            ui.disable();
        }
        let keys = keys && child.is_none();
        self.draw_window_inner(ui, id, keys);
        if let Some(v) = child {
            use fmstore::windows::{STYLE_CARD, bits, style_of};
            if style_of(v) == STYLE_CARD && v & bits::DIM != 0 {
                let embedded_window = ui.ctx().embed_viewports() && Some(id) != self.wins.root;
                let area = if embedded_window {
                    ui.min_rect()
                } else {
                    ui.ctx().content_rect()
                };
                ui.ctx()
                    .layer_painter(ui.layer_id())
                    .rect_filled(area, 0.0, DIM);
            }
        }
    }

    fn draw_window_inner(&mut self, ui: &mut egui::Ui, id: u32, keys: bool) {
        if id == self.win.id {
            ui.push_id(("bc_window", id), |ui| {
                self.window_ui(ui, keys);
                self.context_menu(ui.ctx());
            });
            return;
        }
        let Some(i) = self.bg_at(id) else { return };
        if self.swap_with(i) {
            // The field asked to take the keyboard is the front window's.
            let first = self.find_focus.take();
            let asked = crate::objects::take_focus(ui.ctx());
            self.edits.behind = true;
            ui.push_id(("bc_window", id), |ui| {
                self.window_ui(ui, keys);
                self.context_menu(ui.ctx());
            });
            self.edits.behind = false;
            crate::objects::give_focus(ui.ctx(), asked);
            self.find_focus = first;
            self.swap_with(i);
        }
    }

    /// SCR-16 v1.2 §2.4: the Dialog or Card window opened from window
    /// `id`, which keeps it disabled while open.
    pub(crate) fn modal_child(&self, id: u32) -> Option<&script::Window> {
        let back = self.engine.iter().flat_map(|e| e.windows.iter());
        std::iter::once(&self.win)
            .chain(back)
            .find(|w| w.modal() && w.parent == Some(id))
    }

    /// The content area (in its OS window's or the page's coordinates)
    /// of the window Card `id` was opened from; `None` for another
    /// style.
    fn card_parent(
        &self,
        ctx: &egui::Context,
        id: u32,
        root: egui::ViewportId,
        embedded: bool,
    ) -> Option<egui::Rect> {
        let w = self.by_id(id)?;
        if w.style() != fmstore::windows::STYLE_CARD {
            return None;
        }
        let parent = w.parent.filter(|p| self.by_id(*p).is_some())?;
        let vp = self.viewport_of(parent, root);
        if !embedded {
            return ctx.input(|i| i.raw.viewports.get(&vp).and_then(|v| v.inner_rect));
        }
        if Some(parent) == self.wins.root {
            return Some(ctx.content_rect());
        }
        egui::AreaState::load(ctx, egui::Id::unique(vp)).map(|s| s.rect())
    }

    /// The other open files, each in its own OS window.
    pub fn others_frame(&mut self, ctx: &egui::Context) {
        let mine = crate::Formats::now();
        for a in &mut self.others {
            a.formats.unwrap_or(mine).set();
            let vp = file_viewport(a.wins.file);
            let b = egui::ViewportBuilder::default()
                .with_title(a.window_title())
                .with_inner_size([1000.0, 760.0])
                .with_app_id("basecraft");
            ctx.show_viewport_immediate(vp, b, |ui, _| {
                if ui.input(|i| i.viewport().close_requested()) && !ui.ctx().embed_viewports() {
                    a.close_all();
                }
                a.file_frame(ui);
            });
            a.formats = Some(crate::Formats::now());
        }
        mine.set();
        // Files closed in their window, and their own other files.
        let mut more = Vec::new();
        self.others.retain_mut(|a| {
            more.append(&mut a.others);
            a.busy()
        });
        self.others.append(&mut more);
    }

    /// Does `f` at the end of the frame, with every other open file in
    /// [`App::others`]: while the windows are drawn, only the first file
    /// has them.
    pub(crate) fn with_open_files(&mut self, f: impl FnOnce(&mut App) + 'static) {
        self.app15.with_files = Some(Box::new(f));
    }

    /// Does what the open files asked for in [`Self::with_open_files`];
    /// `self` is the first file. `f` must leave `others` as they are.
    pub(crate) fn run_with_open_files(&mut self, ctx: &egui::Context) {
        self.do_asked(ctx);
        if let Some(f) = self.app15.with_files.take() {
            f(self);
            ctx.request_repaint();
        }
        for i in 0..self.others.len() {
            let Some(f) = self.others[i].app15.with_files.take() else {
                continue;
            };
            // The file changes places with the first one, and back.
            let mut others = std::mem::take(&mut self.others);
            std::mem::swap(self, &mut others[i]);
            self.others = others;
            f(self);
            let mut others = std::mem::take(&mut self.others);
            std::mem::swap(self, &mut others[i]);
            self.others = others;
            ctx.request_repaint();
        }
    }

    /// "Save changes?" for [`App::close_file`]: Save (the first Save's
    /// file dialog for a new file), Don't Save, Cancel. After an answer the
    /// app goes on closing if it was quitting ([`App::quit`]).
    pub fn close_question(&mut self, ctx: &egui::Context) {
        if !self.ask_close {
            return;
        }
        let name = self.doc.as_ref().map_or(String::new(), |d| d.name.clone());
        let mut answer = None;
        egui::Modal::new(egui::Id::NULL.with(("bc_close_ask", self.wins.file))).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(crate::i18n::close_file_question(&name));
            ui.horizontal(|ui| {
                if ui.button(crate::tr("Save")).clicked() {
                    answer = Some(true);
                }
                if ui.button(crate::tr("Don't Save")).clicked() {
                    answer = Some(false);
                }
                if ui.button(crate::tr("Cancel")).clicked() {
                    self.ask_close = false;
                    self.quit_after = false;
                    forget_closing();
                }
            });
        });
        let Some(save) = answer else { return };
        self.ask_close = false;
        if save {
            self.save(ctx);
            if self.dirty {
                // The file dialog was cancelled or the write failed.
                self.quit_after = false;
                forget_closing();
                return;
            }
        }
        let quit = self.quit_after;
        self.close_now();
        if quit {
            ask_quit(ctx);
        }
    }

    /// The close box of the first OS window: with another window or file
    /// open, only the window it shows closes (FileMaker Pro 26.0.1), and
    /// the next one takes its place. False when the application quits:
    /// [`ask_quit`], or nothing else is open.
    pub(crate) fn close_first(&mut self, ctx: &egui::Context) -> bool {
        if ctx.data_mut(|d| d.remove_temp::<bool>(quit_id())).is_some() {
            return false;
        }
        let root = self.wins.root.unwrap_or(self.win.id);
        let mut ids = self.window_ids();
        ids.retain(|id| *id != root && self.by_id(*id).is_some_and(|w| !w.hidden));
        if self.doc.is_none() || ids.is_empty() && self.others.is_empty() {
            return false;
        }
        // Its Dialog or Card window keeps it disabled.
        if self.modal_child(root).is_some() {
            return true;
        }
        if ids.is_empty() {
            self.close_all();
        } else {
            self.close_id(root);
        }
        true
    }

    /// The app is closing (Ctrl+Q, the last window's close box): every open
    /// file commits its record and writes its changes. True when nothing
    /// is left to ask. Else the questions show (a modified layout, a
    /// record with automatic saving off, a file that cannot be written);
    /// after the last [`App::close_question`] answer the app closes.
    pub fn quit(&mut self) -> bool {
        let mut ok = self.quit_file();
        let mine = crate::Formats::now();
        for a in &mut self.others {
            // Its typed text is read in its own formats.
            a.formats.unwrap_or(mine).set();
            ok = a.quit_file() && ok;
        }
        mine.set();
        ok
    }

    /// Nothing of the file waits for [`App::quit`] to save it or to ask: no
    /// record open, no window in Layout mode, the scripts and the file saved,
    /// no script that runs as it closes.
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn saved(&self) -> bool {
        let layout = |d: &Option<design::Designer>| d.is_some();
        self.doc.is_none()
            || self.editing.is_none()
                && self.created.is_none()
                && self.m8.drafts.is_empty()
                && !self.any_parked()
                && !layout(&self.designer)
                && !self.wins.extras.values().any(|x| layout(&x.designer))
                && !self.workspace.dirty
                && !self.dirty
                && !self.closing_runs()
    }

    /// The layout changes not saved yet, of any window of the file: saved
    /// (without asking when it is the user's choice), or asked about with
    /// their window in front (false).
    fn layouts_settled(&mut self) -> bool {
        let changed = |ds: &Option<design::Designer>| ds.as_ref().is_some_and(|ds| ds.changed());
        self.settle_extras(&self.window_ids());
        loop {
            if !changed(&self.designer) {
                let mut left = self.wins.extras.iter().filter(|x| changed(&x.1.designer));
                let Some(id) = left.next().map(|x| *x.0) else {
                    return true;
                };
                self.select_id(id);
                if !changed(&self.designer) {
                    return false;
                }
            }
            self.leave_layout(design::Then::Exit);
            if self.designer.is_some() {
                return false;
            }
        }
    }

    /// [`Self::layouts_settled`]; `c` goes on once the question is answered.
    fn settled_for(&mut self, c: Closing) -> bool {
        self.wins.closing = Some(c);
        let ok = self.layouts_settled();
        if !self.designer.as_ref().is_some_and(|ds| ds.ask.is_some()) {
            self.wins.closing = None;
        }
        ok
    }

    /// A window leaves Layout mode because the file closes.
    pub(crate) fn leaves_to_close(&self) -> bool {
        self.wins.closing.is_some()
    }

    fn quit_file(&mut self) -> bool {
        if self.doc.is_none() {
            return true;
        }
        if !self.settled_for(Closing::Quit) {
            return false;
        }
        if self.workspace.dirty {
            self.workspace.open = true;
            self.workspace.ask_close = true;
            return false;
        }
        let ok = self.commit_windows();
        if !self.or_later(ok, |a| a.leaving.quit = true) {
            return false;
        }
        if !self.lets_go(Self::quit_again) {
            return false;
        }
        // Their scripts may have opened a record.
        let ok = self.commit_windows();
        if !self.or_later(ok, |a| a.leaving.quit = true) {
            return false;
        }
        self.end_transaction();
        self.flush();
        self.remote_flush();
        if self.dirty {
            self.ask_close = true;
            self.quit_after = true;
            return false;
        }
        true
    }

    /// The whole file closes: OnWindowClose for each window, the front one
    /// last, then OnLastWindowClose (APP-02 §2.3). False when a script
    /// refuses, or waits: `again` goes on after it.
    fn lets_go(&mut self, again: impl FnOnce(&mut App) + 'static) -> bool {
        let round = ROUND.get();
        if self.wins.let_go.0 != round {
            self.wins.let_go = (round, BTreeSet::new());
        }
        let mut ids = self.window_ids();
        ids.retain(|id| !self.wins.let_go.1.contains(id));
        while let Some(id) = ids.pop() {
            // A script may close windows, or bring another one forward.
            if self.by_id(id).is_none() {
                continue;
            }
            let last = !ids.iter().any(|x| self.by_id(*x).is_some());
            if !self.window_triggers(id, last) {
                if !self.pre_runs() {
                    forget_closing();
                }
                return self.or_later(false, again);
            }
            self.wins.let_go.1.insert(id);
        }
        true
    }

    fn quit_again(&mut self) {
        self.leaving.quit = self.lets_go(Self::quit_again);
    }

    /// Closes all the windows of the file: Close File, the close box of a
    /// file that is not the first one.
    pub(crate) fn close_all(&mut self) {
        if !self.settled_for(Closing::File) {
            return;
        }
        // As in `quit_file`: before the triggers.
        if self.workspace.dirty {
            self.workspace.open = true;
            self.workspace.ask_close = true;
            return;
        }
        let ok = self.commit_windows();
        if !self.or_later(ok, Self::close_all) || !self.lets_go(Self::close_all) {
            return;
        }
        // Their scripts may have opened a record.
        let ok = self.commit_windows();
        if !self.or_later(ok, Self::close_all) {
            return;
        }
        self.close_file();
    }

    /// The Window menu's list of open windows, front first: label and
    /// whether it is the front window of this file.
    pub fn window_entries(&self, ctx: &egui::Context) -> Vec<(String, bool)> {
        self.sorted_windows(ctx)
            .iter()
            .enumerate()
            .map(|(k, l)| {
                let me = l.file == self.wins.file;
                (format!("{} {}", k + 1, l.name), me && l.id == self.win.id)
            })
            .collect()
    }

    /// The listed windows, the front one first (as FileMaker lists them).
    fn sorted_windows(&self, ctx: &egui::Context) -> Vec<Listed> {
        let mut list: Vec<Listed> = ctx.data(|d| d.get_temp(listed_id(false)).unwrap_or_default());
        list.sort_by_key(|l| !(l.file == self.wins.file && l.id == self.win.id));
        list
    }

    /// Window › entry `k` of [`Self::window_entries`]: brings it forward.
    pub fn pick_window(&mut self, ctx: &egui::Context, k: usize) {
        let Some(l) = self.sorted_windows(ctx).get(k).cloned() else {
            return;
        };
        if l.file == self.wins.file {
            self.select_id(l.id);
        } else {
            ctx.send_viewport_cmd_to(l.viewport, egui::ViewportCommand::Focus);
        }
    }

    /// Window › Tile Horizontally, Tile Vertically, Cascade, and Arrange
    /// All Windows (SCR-16 v1.3 §2.5, `fmstore::scripts::ARRANGE_*`): the
    /// app's windows, the front one taken as the newest.
    // ponytail: the work area is the monitor (egui gives no taskbar), and
    // the windows are taken front first, other files' in the menu's order;
    // embedded, only this file's windows drawn in the page. Bring All to
    // Front does nothing (🔸).
    pub fn arrange_windows(&mut self, ctx: &egui::Context, how: u16) {
        use fmstore::runtime::windowsteps::arrange;
        let rect = |o: egui::Pos2, [x, y, w, h]: [f64; 4]| {
            egui::Rect::from_min_size(
                o + egui::vec2(x as f32, y as f32),
                egui::vec2(w as f32, h as f32),
            )
        };
        if ctx.embed_viewports() {
            let page = ctx.content_rect();
            let mut ids = self.window_ids();
            ids.retain(|id| Some(*id) != self.wins.root);
            let work = [page.width() as f64, page.height() as f64];
            for (id, a) in ids.iter().zip(arrange(how, ids.len(), work)) {
                self.wins.arranged.insert(*id, rect(page.min, a));
            }
            return;
        }
        let list = self.sorted_windows(ctx);
        let screen = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::vec2(1600.0, 900.0));
        let work = [screen.x as f64, screen.y as f64];
        for (l, a) in list.iter().zip(arrange(how, list.len(), work)) {
            let r = rect(egui::Pos2::ZERO, a);
            // The arranged size is the whole window's: less its frame.
            let inner = r.size() - Self::frame_of(ctx, l.viewport);
            ctx.send_viewport_cmd_to(l.viewport, egui::ViewportCommand::OuterPosition(r.min));
            ctx.send_viewport_cmd_to(l.viewport, egui::ViewportCommand::InnerSize(inner));
        }
    }
}

/// Embedded windows: a press on the main window's own background (not on
/// a window, menu or pop-up over it).
fn pressed_on_background(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()))
        .flatten()
        .and_then(|p| ctx.layer_id_at(p))
        .is_some_and(|l| l.order == egui::Order::Background)
}

/// The translucent layer over a Card's parent.
const DIM: egui::Color32 = egui::Color32::from_black_alpha(96);

/// SCR-16 v1.2 §2.4: OS window `b` as style value `v` asks (0: a window
/// no New Window opened, left as it is). The close, minimize, maximize
/// boxes and the frame follow their option bits; a Floating window is
/// always on top; a Card has no title bar or frame.
pub(crate) fn styled(b: egui::ViewportBuilder, v: u32) -> egui::ViewportBuilder {
    use fmstore::windows::{STYLE_CARD, STYLE_FLOATING, bits, style_of};
    if v == 0 {
        return b;
    }
    let b = b
        .with_close_button(v & bits::CLOSE != 0)
        .with_minimize_button(v & bits::MINIMIZE != 0)
        .with_maximize_button(v & bits::MAXIMIZE != 0)
        .with_resizable(v & bits::RESIZE != 0);
    match style_of(v) {
        // ponytail: on top of every application's windows, not only
        // BaseCraft's: winit has no level for that.
        STYLE_FLOATING => b.with_window_level(egui::WindowLevel::AlwaysOnTop),
        // ponytail: winit gives no owner window, so a Card does not move
        // with its parent (it is placed on it each frame instead) and is
        // kept off the taskbar.
        STYLE_CARD => b.with_decorations(false).with_taskbar(false),
        _ => b,
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
