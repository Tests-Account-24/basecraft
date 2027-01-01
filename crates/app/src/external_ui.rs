//! Table occurrences of other FileMaker files in the app (SCH-04 §2.5,
//! SCH-05): the file of each data source an occurrence uses is opened
//! once and shared by its occurrences
//! ([`engine::Database::attach_external`]). Its own accounts decide: its
//! automatic login, else the current session's account where it is valid
//! there, else the login dialog (`security_ui.rs`), whose refusal leaves
//! the occurrences without data (212).
//!
//! Its records' changes wait in the open file's database for the commit,
//! which writes the other file before the current one ([`State::save`]):
//! whole, swapped in, and only over the bytes last read. A file being
//! edited in another window, open in another program, read-only, or
//! changed since is left as it is, the changes still pending: the alert
//! offers Revert Record.
//!
//! SCH-05 §2.7: it is opened hidden with the current file (Show Window
//! shows its window) and read again when it changed on disk while nothing
//! is being edited. That window and this file never write over each
//! other: the file on disk is what they share. A commit here is refused
//! unless that window has nothing to write ([`App::publish`]), and that
//! window reads the new bytes before it does anything else
//! ([`App::take_written`]).
//! A record open in one of them is not to be edited in the other
//! ([`App::open_in_other_files`], SCH-05 §2.8).
//!
//! SCH-05 §2.8 (X34): while it is in use here and in no window of its own,
//! other programs can read it, not write, replace or rename it ([`Lock`]).
//! One a crash left open is checked first, as any file opened
//! ([`readable`], STO-05 §2.4.2).
// ponytail: so that window shows a change made here once committed, not
// while it is pending (X21); one database for both would.
//!
//! SCH-05 §2.8, §2.9: a protected file ([`fmstore::fileaccess`]) is used
//! only after the user says yes, with full access in both files, at every
//! opening of the current one: the list of authorized files it holds is not
//! trusted, and nothing is written in either. [`State::reference`] is the
//! one way to another file's data by reference.
//!
//! SCH-05 §2.10: a deletion may lead on to files this one shows nothing
//! of ([`State::further`]). Each is opened for that deletion alone, as the
//! account its own window has, and dropped once written or reverted
//! ([`App::external_tables`]).
//!
//! 🔸 A file encrypted at rest is not asked for its password (802).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::rc::{Rc, Weak};
use std::sync::Arc;

use eframe::egui;
use engine::{Database, ExternalFiles};
use fmp12::security::Session;
use fmstore::fileaccess::NOT_AUTHORIZED;

use crate::sources_ui::{l, source_path};
use crate::{App, i18n};

thread_local! {
    /// The files open in a window with nothing to write, and no handle on
    /// them: another file's commit may write them.
    static IDLE: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    /// The files whose tables an open file shows.
    static SHOWN: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    /// The files open in a window that another file's commit just wrote.
    static WROTE: RefCell<Vec<(PathBuf, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
    /// The records open, uncommitted, in the windows of each open file: a
    /// record they share can be edited in one of them only (SCH-05 X33).
    static OPEN: RefCell<Vec<Open>> = const { RefCell::new(Vec::new()) };
    /// The accounts logged in to the files open in a window.
    static SESSIONS: RefCell<Vec<(PathBuf, Option<Session>)>> = const { RefCell::new(Vec::new()) };
    /// A file shown deletes records of files further on, which may be any
    /// of those open.
    static FURTHER: Cell<bool> = const { Cell::new(false) };
    /// The locks of the files in use, one for all that use a file.
    #[cfg(not(target_arch = "wasm32"))]
    static LOCKS: RefCell<Vec<(PathBuf, Weak<Lock>)>> = const { RefCell::new(Vec::new()) };
    /// The files left open by a crash that were checked, as they were then,
    /// and whether they are damaged.
    // ponytail: until BaseCraft is quit: opened again unchanged, such a file
    // is not checked, nor its check logged, a second time.
    #[cfg(not(target_arch = "wasm32"))]
    static CHECKED: RefCell<Vec<(PathBuf, Stamp, bool)>> = const { RefCell::new(Vec::new()) };
}

/// The handle that keeps other programs from writing a file (Windows: it
/// shares reading only; Unix: an advisory lock, which BaseCraft heeds). It
/// goes with the last [`Source`] of the file, and while BaseCraft itself
/// writes the file ([`let_go`]).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Lock(RefCell<Option<std::fs::File>>);

/// The lock of the file at `path`, not held yet.
#[cfg(not(target_arch = "wasm32"))]
fn lock_of(path: &Path) -> Rc<Lock> {
    let path = full(path);
    LOCKS.with_borrow_mut(|all| {
        all.retain(|l| l.1.strong_count() > 0);
        let known = all.iter().find(|l| l.0 == path);
        known.and_then(|l| l.1.upgrade()).unwrap_or_else(|| {
            let lock = Rc::new(Lock::default());
            all.push((path, Rc::downgrade(&lock)));
            lock
        })
    })
}

/// Opens the file at `path` to this program only. The handle is let go of
/// before anything is put in its place.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn alone(path: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 0);
    let f = o.open(path)?;
    #[cfg(unix)]
    if let Err(std::fs::TryLockError::WouldBlock) = f.try_lock() {
        return Err(std::io::ErrorKind::ResourceBusy.into());
    }
    Ok(f)
}

/// Locks `f` as FileMaker Pro 26.0.1 locks a file it opens on a Mac: for this
/// program alone, or along with others when nobody can write the file.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn lock(f: &std::fs::File) -> Result<(), std::fs::TryLockError> {
    match f.metadata().is_ok_and(|m| m.permissions().readonly()) {
        true => f.try_lock_shared(),
        false => f.try_lock(),
    }
}

/// Whether another program has the file at `path` open. FileMaker locks the
/// files it opens, and so does BaseCraft.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn in_use(path: &Path) -> bool {
    #[cfg(unix)]
    {
        let f = std::fs::File::open(path);
        f.is_ok_and(|f| matches!(lock(&f), Err(std::fs::TryLockError::WouldBlock)))
    }
    #[cfg(not(unix))]
    {
        let f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path);
        f.is_err_and(|e| held(&e))
    }
}

/// Whether `e` of [`alone`] says that another program holds the file:
/// Windows' sharing violation, Unix's lock.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn held(e: &std::io::Error) -> bool {
    cfg!(windows) && e.raw_os_error() == Some(32) || e.kind() == std::io::ErrorKind::ResourceBusy
}

/// Lets go of the lock on the file at `path`, for BaseCraft to write it; the
/// next frame takes it again while a file here uses it ([`share`]).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn let_go(path: &Path) {
    let path = full(path);
    LOCKS.with_borrow(|all| {
        for l in all.iter().filter(|l| l.0 == path) {
            if let Some(l) = l.1.upgrade() {
                l.0.take();
            }
        }
    });
}

/// Every lock, for a test that plays another program.
#[cfg(test)]
pub(crate) fn let_go_of_all() {
    let all = LOCKS.with_borrow(|all| all.iter().map(|l| l.0.clone()).collect::<Vec<_>>());
    all.iter().for_each(|p| let_go(p));
}

/// Opens the file at `path` to read it; on Windows, others can only read it
/// too while it is open.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_only_share(path: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 1); // FILE_SHARE_READ
    o.open(path)
}

/// Takes the locks of the files used by another file and open in none of
/// the windows of `open`, which hold theirs themselves.
#[cfg(not(target_arch = "wasm32"))]
fn take_locks(main: &App, open: &[PathBuf]) {
    for a in std::iter::once(main).chain(&main.others) {
        for s in a.external.sources.values() {
            let path = full(&s.path);
            if open.contains(&path) {
                s.lock.0.take();
                continue;
            }
            let mut lock = s.lock.0.borrow_mut();
            if lock.is_some() {
                continue;
            }
            let f = read_only_share(&path).ok();
            #[cfg(unix)]
            let f = f.filter(|f| f.try_lock_shared().is_ok());
            *lock = f;
        }
    }
}

/// A record of [`OPEN`]: where it is open ([`crate::windows::State::file`]),
/// its file, its table's id there and its own.
type Open = (u64, PathBuf, u32, u32);

/// For every open file, at the start of a frame.
pub(crate) fn share(main: &mut App, open: &[PathBuf]) {
    let apps = || std::iter::once(&*main).chain(&main.others);
    // (The password asked for was not given: its file is not open.)
    #[cfg(not(target_arch = "wasm32"))]
    (apps().filter(|a| !a.busy())).for_each(|a| a.disk.unlock());
    let shown = apps().flat_map(|a| a.external.sources.values().map(|s| full(&s.path)));
    SHOWN.set(shown.collect());
    let leads = |a: &App| a.external.sources.values().any(|s| s.leads);
    FURTHER.set(apps().any(leads));
    IDLE.with_borrow_mut(Vec::clear);
    SESSIONS.with_borrow_mut(Vec::clear);
    OPEN.with_borrow_mut(Vec::clear);
    // A file opened next may show one of these.
    if !main.others.is_empty() {
        let apps = std::iter::once(&*main).chain(&main.others);
        let sessions = apps.filter_map(|a| {
            let d = a.doc.as_ref()?;
            Some((full(d.path.as_deref()?), d.db.session().cloned()))
        });
        SESSIONS.set(sessions.collect());
    }
    // No file shows another one: the usual case.
    if SHOWN.with_borrow(Vec::is_empty) {
        #[cfg(not(target_arch = "wasm32"))]
        (apps().filter(|a| a.busy())).for_each(|a| a.disk.lock());
        return WROTE.with_borrow_mut(Vec::clear);
    }
    let open: Vec<PathBuf> = open.iter().map(|p| full(p)).collect();
    #[cfg(not(target_arch = "wasm32"))]
    take_locks(main, &open);
    WROTE.with_borrow_mut(|w| w.retain(|(p, _)| open.contains(p)));
    main.publish();
    main.others.iter_mut().for_each(App::publish);
}

#[derive(Default)]
pub(crate) struct State {
    /// The files opened, by data source, or why one is not.
    files: ExternalFiles,
    /// Those read again: their found sets follow the record ids.
    reread: BTreeSet<u32>,
    /// Changed since the open file and Manage Database were given them.
    changed: bool,
    /// The source whose missing file the user is asked for.
    locate: Option<u32>,
    /// Those opened since, whose found sets start again.
    fresh: BTreeSet<u32>,
    /// Those that can be written, as last read or written.
    sources: BTreeMap<u32, Source>,
    /// The file each source was allowed to use, or not, since the current
    /// file was opened.
    access: BTreeMap<u32, (PathBuf, Access)>,
    /// The protected files not answered for yet.
    ask: BTreeMap<u32, PathBuf>,
    /// The one the user is being asked about.
    pub question: Option<Question>,
    /// The account name and password typed to open the current file, in
    /// memory only, to try on the other files.
    pub login: Option<(String, String)>,
    /// The current file, as [`Self::further`] needs it.
    pub own: Own,
    /// The files the user let another file lead to ([`Self::further`]), as
    /// (that file, the file), and the account given for it.
    allowed: BTreeMap<(PathBuf, PathBuf), Option<Session>>,
    /// What [`Self::further`] could not open without asking.
    wanted: Option<Wanted>,
    /// The file the user is being asked about for [`Self::again`].
    asked: Option<(PathBuf, PathBuf)>,
    /// The deletion that waits for that answer.
    again: Option<Again>,
}

type Again = Box<dyn FnOnce(&mut App)>;

/// The current file and its session's account.
#[derive(Default)]
pub(crate) struct Own {
    path: Option<PathBuf>,
    login: Option<(String, String)>,
    /// [`crate::windows::State::file`].
    window: u64,
}

/// A file a deletion leads to, to be asked about first.
struct Wanted {
    from: PathBuf,
    path: PathBuf,
    file: fmp12::File,
    /// Protected: the name of the file that leads to it, and whether its
    /// account has full access.
    protected: Option<(String, bool)>,
}

/// The « source » of the dialogs about a [`Wanted`] file: no data source
/// has this id.
const WANTED: u32 = 0;

#[derive(Clone)]
enum Access {
    /// Not protected when first read (SEC-06 F3: not checked again).
    Open,
    /// Allowed by the user, for this full-access account of that file.
    Allowed(Option<Session>),
    /// No, or no answer yet.
    Refused,
}

pub(crate) struct Question {
    source: u32,
    path: PathBuf,
    /// The protected file's name.
    pub name: String,
    file: fmp12::File,
    /// For [`WANTED`]: the file that refers to it, when not the current
    /// one, and whether its account has full access.
    opener: Option<(String, bool)>,
}

/// Another file that may be read.
pub(crate) struct Reference {
    pub file: fmp12::File,
    /// The user allowed it: only full access opens it.
    full: bool,
    /// The account it was allowed for.
    pub session: Option<Session>,
}

/// Why [`State::reference`] gives no file.
enum Closed {
    /// 802, or 805 for a damaged file.
    Unreadable(u32),
    /// Protected, and the user was not asked yet.
    Ask(Box<fmp12::File>),
    Refused,
}

struct Source {
    #[cfg(not(target_arch = "wasm32"))]
    lock: Rc<Lock>,
    path: PathBuf,
    file: fmp12::File,
    /// The file's date and size on disk then; `None`: to read again.
    stamp: Option<Stamp>,
    /// Its relationships delete records of further files.
    leads: bool,
    /// Its account has full access.
    full_access: bool,
}

type Stamp = (std::time::SystemTime, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Why another file was not written: the script error 🔸 and the message.
pub(crate) struct Refusal {
    pub code: u32,
    pub text: String,
}

/// 🔸 The specs do not say what FileMaker answers for these; the codes are
/// those of its list that fit.
fn refusal(code: u32, name: &str, fr: &str, en: &str) -> Refusal {
    let text = format!(
        "{} “{name}” {}",
        l(
            "Les modifications ne sont pas enregistrées :",
            "The changes were not saved:"
        ),
        if i18n::french() { fr } else { en }
    );
    Refusal { code, text }
}

/// The file `name` is not saved: another program has it open ([`held`]).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn busy(name: &str) -> Refusal {
    let fr = "est utilisé par un autre programme.";
    refusal(300, name, fr, "is in use by another program.")
}

/// The open file, to be written with the others ([`State::save`]).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) struct OwnFile<'a> {
    #[cfg(not(target_arch = "wasm32"))]
    pub disk: &'a mut crate::OnDisk,
    pub file: &'a fmp12::File,
    /// Its records about to go ([`Database::doomed_records`]).
    pub gone: &'a [(u32, usize, u32)],
}

#[cfg(not(target_arch = "wasm32"))]
impl<'a> OwnFile<'a> {
    /// The write of `db`, without the records that go, as the file at
    /// `path`: all that can fail before it did not. The records alone; the
    /// next save writes the rest (layouts, scripts).
    fn ready(
        self,
        db: &Database,
        path: PathBuf,
    ) -> Result<impl FnOnce() -> Result<(), Refusal> + use<'a>, Refusal> {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let name = name.into_owned();
        let failed = move |e: String| refusal(800, &name, &e, &e);
        let OwnFile { disk, file, gone } = self;
        let mut after = db.clone();
        after.take_doomed(gone);
        let bytes = after.save(file).and_then(|b| file.to_disk(b));
        let bytes = bytes.map_err(|e| failed(e.to_string()))?;
        Ok(move || {
            let r = disk.write(&path, &bytes, file.is_encrypted());
            r.map_err(|e| failed(e.to_string()))
        })
    }
}

impl State {
    /// The file at `path` for data source `source`. Every use of another
    /// file's data by reference comes through here (but
    /// [`App::reread_external`], for a file in use already).
    fn reference(&mut self, source: u32, path: &Path) -> Result<Reference, Closed> {
        let file = readable(path).map_err(Closed::Unreadable)?;
        let path = full(path);
        let known = self.access.get(&source).filter(|(p, _)| *p == path);
        let (full, session) = match known.map(|(_, a)| a.clone()) {
            Some(Access::Open) => (false, None),
            Some(Access::Allowed(s)) => (true, s),
            Some(Access::Refused) => return Err(Closed::Refused),
            None if fmstore::fileaccess::is_protected(file.bytes()) => {
                return Err(Closed::Ask(Box::new(file)));
            }
            None => {
                self.access.insert(source, (path, Access::Open));
                (false, None)
            }
        };
        Ok(Reference {
            file,
            full,
            session,
        })
    }

    /// [`Self::reference`] for value lists: a protected file gives none
    /// until the user, asked at the next frame, allows it.
    pub(crate) fn lists_file(&mut self, source: u32, path: &Path) -> Option<Reference> {
        if self.asking(source) {
            return None;
        }
        let r = self.reference(source, path);
        if let Err(Closed::Ask(_)) = r {
            self.ask.insert(source, path.to_path_buf());
        }
        r.ok()
    }

    /// Whether the user is still to answer for `source`.
    pub(crate) fn asking(&self, source: u32) -> bool {
        self.ask.contains_key(&source)
    }

    /// The source `tmp` will not be in the file: what was asked about it goes.
    pub(crate) fn forget_asked(&mut self, tmp: u32) {
        self.access.remove(&tmp);
        self.ask.remove(&tmp);
    }

    /// The source asked about as `tmp` is now `source` of the file.
    pub(crate) fn answered_as(&mut self, tmp: u32, source: u32) {
        if let Some(a) = self.access.remove(&tmp) {
            self.access.insert(source, a);
        }
    }

    /// Writes the files of the changed records ([`Database::save_foreign`])
    /// unless they are among `busy` ([`App::busy_paths`]). None is
    /// written while one of them is seen not to be writable.
    /// A write that fails after those checks (disk full, a file opened
    /// meanwhile) has the files before it put back; the message names one
    /// that could not be. `own`, the open file, is written last, when
    /// records of it go too: its failure undoes the others.
    // ponytail: BaseCraft killed between two files leaves the first ones
    // written, each whole; undoing them would need a journal on disk.
    pub(crate) fn save(
        &mut self,
        db: &mut Database,
        busy: &[PathBuf],
        own: Option<OwnFile>,
    ) -> Result<(), Refusal> {
        let pending = db.pending_sources();
        if pending.is_empty() {
            return Ok(());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let own = match own.zip(self.own.path.clone()) {
            Some((own, path)) => Some(own.ready(db, path)?),
            None => None,
        };
        let mut paths = BTreeSet::new();
        for source in pending {
            if let Some(s) = self.sources.get_mut(&source) {
                s.check(busy)?;
                // The second would be written over the first.
                if !paths.insert(full(&s.path)) {
                    return Err(refusal(
                        300,
                        &s.name(),
                        "est modifié par deux sources de données à la fois.",
                        "is changed through two data sources at once.",
                    ));
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let was = db.external.clone();
        let mut saved: Vec<(u32, Before)> = Vec::new();
        let r = db.save_foreign(|source, other| {
            let r = match self.sources.get_mut(&source) {
                Some(s) => s.save(other),
                None => Err(refusal(
                    engine::FIELD_DENIED,
                    "",
                    "lecture seule.",
                    "read-only.",
                )),
            };
            saved.push((source, r?));
            Ok(())
        });
        #[cfg(not(target_arch = "wasm32"))]
        let r = r.and_then(|()| {
            let written = own.map_or(Ok(()), |write| write());
            // They stay pending, as when one of theirs fails.
            written.inspect_err(|_| db.external = was)?;
            // Nothing is undone any more.
            for (source, _) in &saved {
                if let Some(s) = self.sources.get(source) {
                    let path = full(&s.path);
                    let dir = path.parent().unwrap_or(&path);
                    // (A file it can't read keeps what lies beside it.)
                    let _ = db.delete_unused_foreign_files(*source, &s.file, dir);
                }
            }
            Ok(())
        });
        #[cfg(target_arch = "wasm32")]
        let _ = own;
        r.map_err(|mut e: Refusal| {
            let mut left = Vec::new();
            for (source, before) in saved.into_iter().rev() {
                if let Some(s) = self.sources.get_mut(&source)
                    && s.put_back(before).is_err()
                {
                    left.push(s.name());
                }
            }
            if !left.is_empty() {
                let done = l("Déjà enregistré :", "Already saved:");
                e.text = format!("{} {done} {}.", e.text, left.join(", "));
            }
            e
        })
    }

    /// The file data source `source` of `file`, one of the other files,
    /// leads a deletion to ([`Database::reach`]): the one in use already,
    /// else opened as `key`, for the account logged in to it in its window;
    /// closed, for its automatic login's or the current session's. Nothing
    /// is asked here: [`Self::wanted`] says what the user could answer.
    // 🔸 SCH-05 §2.10: a protected file is asked about whatever its list of
    // authorized files says, as for the current file's own sources.
    fn further(&mut self, file: u32, source: u32, key: u32) -> engine::Further {
        let s = self.sources.get(&file)?;
        let from = full(&s.path);
        let path = source_path(s.file.bytes(), s.path.parent(), source).ok()?;
        let at = full(&path);
        if at == from {
            return Some((file, None));
        }
        let own = self.own.path.as_deref().map(full);
        let known = match own.as_ref() == Some(&at) {
            true => Some(0),
            false => (self.sources.iter())
                .find(|(_, s)| full(&s.path) == at)
                .map(|(k, _)| *k),
        };
        let file = readable(&path).ok()?;
        let allowed = self.allowed.get(&(from.clone(), at.clone())).cloned();
        let protected = fmstore::fileaccess::is_protected(file.bytes());
        if protected && allowed.is_none() {
            self.wanted = Some(Wanted {
                from,
                path,
                file,
                protected: Some((s.name(), s.full_access)),
            });
            return None;
        }
        if known.is_some() {
            return known.map(|k| (k, None));
        }
        let enough = |db: &Database| !protected || db.own_full_access();
        let db = match window_session(&at) {
            // One file, one session: no other account is tried.
            Some(Some(s)) => Database::load_resumed(&file, &s).ok().filter(enough)?,
            _ => {
                let given = allowed.flatten();
                let given = given.and_then(|s| Database::load_resumed(&file, &s).ok());
                let login = self.own.login.as_ref();
                let db = given
                    .or_else(|| Database::load(&file).ok().filter(enough))
                    .or_else(|| Database::load_as(&file, &login?.0, &login?.1).ok())
                    .filter(enough);
                let Some(db) = db else {
                    self.wanted = Some(Wanted {
                        from,
                        path,
                        file,
                        protected: None,
                    });
                    return None;
                };
                db
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        let db = {
            let mut db = db;
            crate::containers_ui::read_outside(&mut db, &path);
            db
        };
        self.sources.insert(key, Source::new(path, file, &db));
        Some((key, Some(db)))
    }

    /// The records of the other files open in another open file's windows,
    /// by the table ids they have here.
    pub(crate) fn open_there(&self, me: u64) -> Vec<(u32, u32)> {
        let mut all = OPEN.with_borrow(Clone::clone);
        all.retain(|o| o.0 != me);
        if all.is_empty() {
            return Vec::new();
        }
        let sources = self.sources.iter().map(|(s, x)| (*s, full(&x.path)));
        let of = |(s, path): (u32, PathBuf)| {
            let here = all.iter().filter(move |o| o.1 == path);
            here.map(move |o| (fmp12::graph::external_id(s, o.2), o.3))
                .collect::<Vec<_>>()
        };
        sources.flat_map(of).collect()
    }

    /// [`Self::further`] for a script's deletion, which asks nothing.
    pub(crate) fn reach(&mut self, db: &mut Database, table: u32, records: &[usize]) {
        db.reach(table, records, &mut |f, s, key| self.further(f, s, key));
        self.wanted = None;
    }

    /// [`Self::open_there`] for the current file.
    pub(crate) fn open_records(&self) -> Vec<(u32, u32)> {
        self.open_there(self.own.window)
    }

    /// Whether the current file cannot be written: why.
    pub(crate) fn own_read_only(&self) -> Option<String> {
        let path = self.own.path.as_ref()?;
        let meta = std::fs::metadata(path).ok()?;
        let name = path.file_stem()?.to_string_lossy();
        let why = || refusal(300, &name, "est en lecture seule.", "is read-only.");
        meta.permissions().readonly().then(|| why().text)
    }
}

/// The account logged in to the file at `path` in its window, if any.
fn window_session(path: &Path) -> Option<Option<Session>> {
    SESSIONS.with_borrow(|all| all.iter().find(|x| x.0 == path).map(|x| x.1.clone()))
}

/// The file at `path`, when it can be read without a password of its own;
/// else 802, or 805 when it was left open by a crash and is damaged.
fn readable(path: &Path) -> Result<fmp12::File, u32> {
    let bytes = fmstore::session::read_path(path).map_err(|_| 802u32)?;
    if fmp12::ear::is_encrypted(&bytes) {
        return Err(802);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if damaged_by_a_crash(path, &bytes) {
        return Err(805);
    }
    fmp12::File::from_bytes(bytes).map_err(|_| 802)
}

/// STO-05 §2.4.2 for the file at `path`, read as `bytes`: checked as the
/// file of a window is ([`crate::unclean_check`]), unless a window here or
/// another program has it open now.
#[cfg(not(target_arch = "wasm32"))]
fn damaged_by_a_crash(path: &Path, bytes: &[u8]) -> bool {
    use fmstore::header::{FLAG_CLEAN, FLAG_OFFSET};
    if bytes.get(FLAG_OFFSET).is_none_or(|f| *f == FLAG_CLEAN) || crate::windows::listed(path) {
        return false;
    }
    let (at, stamp) = (full(path), stamp(path));
    let known = CHECKED.with_borrow(|all| {
        let same = |c: &&(PathBuf, Stamp, bool)| c.0 == at && Some(c.1) == stamp;
        all.iter().find(same).map(|c| c.2)
    });
    if let Some(damaged) = known {
        return damaged;
    }
    let_go(&at);
    if alone(&at).is_err_and(|e| held(&e)) {
        return false;
    }
    let damaged = crate::unclean_check(path, bytes).1.is_some();
    CHECKED.with_borrow_mut(|all| {
        all.retain(|c| c.0 != at);
        all.extend(stamp.map(|s| (at, s, damaged)));
    });
    damaged
}

/// SEC-06 §2.4; 🔸 our English words.
fn refused_text(opener: &str, protected: &str) -> String {
    if i18n::french() {
        return fmstore::fileaccess::refused_text(opener, protected);
    }
    format!("“{opener}.fmp12” is not authorized to open the protected file “{protected}.fmp12”.")
}

/// SCH-05 §2.10, the alerts of a deletion that leads to a missing file,
/// and to a record its file refuses to delete; 🔸 our English words.
pub(crate) fn missing_tables() -> &'static str {
    l(
        "Impossible d'effectuer cette opération car une ou plusieurs tables liées requises sont manquantes.",
        "This operation could not be completed because one or more required related tables are missing.",
    )
}

/// 🔸 Our words: a relationship that deletes related records and has no
/// match criterion.
pub(crate) fn no_criterion() -> &'static str {
    l(
        "Impossible d'effectuer cette opération car un lien qui supprime les enregistrements liés n'a aucun critère.",
        "This operation could not be completed because a relationship that deletes related records has no match criterion.",
    )
}

pub(crate) fn chain_denied() -> &'static str {
    l(
        "Cette opération n'a pu être effectuée car vous ne disposez pas des autorisations d'accès requises pour un ou plusieurs enregistrements.",
        "This operation could not be completed because you do not have the access privileges required for one or more records.",
    )
}

fn full(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// A file before it was written, and the files placed beside it.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
struct Before {
    file: fmp12::File,
    placed: engine::Placed,
}

impl Source {
    /// The file at `path`, just read as `db`.
    fn new(path: PathBuf, file: fmp12::File, db: &Database) -> Source {
        Source {
            #[cfg(not(target_arch = "wasm32"))]
            lock: lock_of(&path),
            stamp: stamp(&path),
            leads: db.deletes_further(),
            full_access: db.own_full_access(),
            path,
            file,
        }
    }

    fn name(&self) -> String {
        let name = self.path.file_stem();
        name.map_or(String::new(), |s| s.to_string_lossy().into_owned())
    }

    #[cfg(target_arch = "wasm32")]
    fn save(&mut self, _: &Database) -> Result<Before, Refusal> {
        self.check(&[])?;
        Err(self.failed(""))
    }

    #[cfg(target_arch = "wasm32")]
    fn put_back(&mut self, _: Before) -> Result<(), Refusal> {
        self.check(&[])
    }

    #[cfg(target_arch = "wasm32")]
    fn check(&mut self, _: &[PathBuf]) -> Result<(), Refusal> {
        Err(refusal(
            800,
            &self.name(),
            "est en lecture seule.",
            "is read-only.",
        ))
    }

    fn failed(&self, e: impl ToString) -> Refusal {
        let e = e.to_string();
        refusal(800, &self.name(), &e, &e)
    }

    /// Whether this file can be written now, over the bytes last read.
    #[cfg(not(target_arch = "wasm32"))]
    fn check(&mut self, busy: &[PathBuf]) -> Result<(), Refusal> {
        let name = self.name();
        let no = |code, fr, en| refusal(code, &name, fr, en);
        let path = full(&self.path);
        if busy.iter().any(|p| full(p) == path) {
            return Err(no(
                300,
                "a des modifications en cours dans une autre fenêtre.",
                "has changes in progress in another window.",
            ));
        }
        let meta = std::fs::metadata(&path).map_err(|e| self.failed(e))?;
        if meta.permissions().readonly() {
            return Err(no(300, "est en lecture seule.", "is read-only."));
        }
        // STO-05 §2.4.2: left open by another program, or by a crash. A
        // sound file is written as usual once [`Self::unchanged`] has seen
        // that nobody holds it.
        // ponytail: only Windows tells that of any program; elsewhere such
        // a file is not written until it was opened and closed on its own.
        let left = fmstore::session::Recovery::of(self.file.bytes());
        if left.is_some_and(|r| !(cfg!(windows) && r.ok())) {
            return Err(no(
                300,
                "est utilisé par un autre programme ou n'a pas été fermé correctement.",
                "is in use by another program or was not closed properly.",
            ));
        }
        self.unchanged()
    }

    /// Nobody holds this file, and it has the bytes last read.
    #[cfg(not(target_arch = "wasm32"))]
    fn unchanged(&mut self) -> Result<(), Refusal> {
        let name = self.name();
        let no = |code, fr, en| refusal(code, &name, fr, en);
        let_go(&self.path);
        let mut now = Vec::new();
        let r =
            alone(&full(&self.path)).and_then(|mut f| std::io::Read::read_to_end(&mut f, &mut now));
        match r {
            Err(e) if held(&e) => Err(busy(&name)),
            Err(e) => Err(self.failed(e)),
            Ok(_) if now != self.file.bytes() => {
                self.stamp = None;
                Err(no(
                    306,
                    "a été modifié par ailleurs. Rétablissez l'enregistrement pour voir son nouveau contenu.",
                    "was changed elsewhere. Revert the record to see its new contents.",
                ))
            }
            Ok(_) => Ok(()),
        }
    }

    /// Writes `db` as this file, [checked](Self::check), whole and in one
    /// swap whatever the in-place saves preference says: a failure leaves
    /// the file as it was.
    #[cfg(not(target_arch = "wasm32"))]
    fn save(&mut self, db: &Database) -> Result<Before, Refusal> {
        let bytes = db.save(&self.file).map_err(|e| self.failed(e))?;
        let file = self.file.replaced(bytes).map_err(|e| self.failed(e))?;
        // The files of its containers first: the records refer to them.
        let path = full(&self.path);
        let (dir, mut placed) = (path.parent().unwrap_or(&path), Vec::new());
        if let Err(e) = db.place_external_containers(dir, &mut placed) {
            engine::remove_placed(dir, placed);
            return Err(self.failed(e));
        }
        match self.write(file) {
            Ok(file) => Ok(Before { file, placed }),
            Err(e) => {
                engine::remove_placed(dir, placed);
                Err(e)
            }
        }
    }

    /// Undoes [`Self::save`], unless the file changed since.
    #[cfg(not(target_arch = "wasm32"))]
    fn put_back(&mut self, before: Before) -> Result<(), Refusal> {
        if let Err(e) = self.write(before.file) {
            // What it has now is read again.
            self.stamp = None;
            return Err(e);
        }
        let path = full(&self.path);
        engine::remove_placed(path.parent().unwrap_or(&path), before.placed);
        Ok(())
    }

    /// Puts `file` in the place of this one, which is returned.
    #[cfg(not(target_arch = "wasm32"))]
    fn write(&mut self, file: fmp12::File) -> Result<fmp12::File, Refusal> {
        // ponytail: a program that opens or writes the file between this
        // check and the rename just after it is not seen (std has no
        // conditional rename), nor is one that read it and keeps no handle
        // on it.
        let (path, mut why) = (full(&self.path), None);
        let written = fmstore::session::write_atomic_if(&path, file.bytes(), || {
            self.unchanged().map_err(|e| {
                why = Some(e);
                std::io::ErrorKind::Other.into()
            })
        });
        if let Err(e) = written {
            return Err(why.unwrap_or_else(|| self.failed(e)));
        }
        let before = std::mem::replace(&mut self.file, file);
        self.stamp = stamp(&self.path);
        // Open in a window, which reads it before anything else.
        let idle = IDLE.with_borrow(|i| i.contains(&path));
        if idle {
            WROTE.with_borrow_mut(|w| {
                w.retain(|(p, _)| *p != path);
                w.push((path, self.file.bytes().to_vec()));
            });
        }
        Ok(before)
    }
}

impl App {
    /// Each frame: opens the files of the data sources newly used by an
    /// occurrence of the open file or of Manage Database, one login dialog
    /// at a time, and gives them to both.
    pub(crate) fn external_tables(&mut self, ctx: &egui::Context) {
        if let Some(d) = self.doc.as_mut() {
            for key in d.db.forget_reached() {
                self.external.sources.remove(&key);
            }
        }
        self.reread_external(ctx);
        self.locate_external();
        self.external_question(ctx);
        let ask = self.external.ask.first_key_value();
        if let Some((source, path)) = ask.map(|(s, p)| (*s, p.clone()))
            && !self.asking_external()
        {
            self.open_external(source, &path);
        }
        let Some(d) = self.doc.as_ref() else { return };
        // A file never saved has no folder, a hosted one and the web
        // version no other file at hand: no data there.
        let Some(dir) = d.path.as_deref().and_then(Path::parent) else {
            return;
        };
        let mut used = self.table_sources();
        used.retain(|s| !self.external.files.contains_key(s));
        if used.is_empty() && !self.external.changed {
            return;
        }
        let (bytes, dir) = (d.file.bytes().to_vec(), dir.to_path_buf());
        for source in used {
            if self.asking_external() {
                break;
            }
            match source_path(&bytes, Some(&dir), source) {
                Ok(p) => self.open_external(source, &p),
                Err(code) => {
                    let s = fmstore::occurrences::read_sources(&bytes)
                        .ok()
                        .and_then(|mut s| s.remove(&source));
                    let file = s.as_ref().and_then(|s| s.paths.first());
                    let name = match (code, file, &s) {
                        (100, Some(p), _) => format!("{}.fmp12", p.name.trim_end_matches(".fmp12")),
                        (_, _, Some(s)) => s.name.clone(),
                        _ => String::new(),
                    };
                    self.external_failed(source, code, &name);
                    // Not for a file Manage Database alone looked for.
                    let shown =
                        |d: &crate::Doc| d.db.occurrences.iter().any(|o| o.source() == source);
                    if code == 100 && self.doc.as_ref().is_some_and(shown) {
                        self.external.locate = Some(source);
                    }
                }
            }
        }
        if std::mem::take(&mut self.external.changed) {
            self.attach_external();
        }
    }

    /// The data sources whose tables the open file or Manage Database use.
    fn table_sources(&self) -> BTreeSet<u32> {
        let own = self.doc.iter().flat_map(|d| &d.db.occurrences);
        let mut used: BTreeSet<u32> = own.map(|o| o.source()).collect();
        if let Some(m) = &self.manage_db {
            used.extend(m.external_sources());
        }
        used.remove(&0);
        used
    }

    /// A dialog about another file is open: the next one waits.
    fn asking_external(&self) -> bool {
        self.security.login.is_some()
            || self.external.locate.is_some()
            || self.external.question.is_some()
    }

    /// SCH-05 §2.8: whether the current file may use a protected one, after
    /// the alerts and before the logins it leads to.
    fn external_question(&mut self, ctx: &egui::Context) {
        if !self.messages.is_empty() || self.security.login.is_some() {
            return;
        }
        let (Some(q), Some(d)) = (self.external.question.as_ref(), self.doc.as_ref()) else {
            return;
        };
        // FileMaker's words but the last: it asks once and for all.
        let opener = q.opener.as_ref().map_or(&d.name, |o| &o.0);
        let text = format!(
            "{} {}",
            refused_text(opener, &q.name),
            l(
                "Voulez-vous l'autoriser pour cette session ? (Les privilèges d'accès intégral sont requis pour les deux fichiers)",
                "Do you want to authorize it for this session? (Full access privileges are required for both files)",
            )
        );
        let (mut yes, mut no) = (false, false);
        egui::Modal::new(egui::Id::NULL.with("external_question")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(text);
            no = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            ui.horizontal(|ui| {
                yes = ui.button(l("Oui", "Yes")).clicked();
                no |= ui.button(l("Non", "No")).clicked();
            });
        });
        if no || yes && q.opener.as_ref().is_some_and(|o| !o.1) {
            let (source, name) = (q.source, q.name.clone());
            self.external_failed(source, u32::from(NOT_AUTHORIZED), &name);
        } else if yes && (q.opener.is_some() || d.db.own_full_access()) {
            self.reference_allowed();
        } else if yes {
            // An account of the current file, only to verify it.
            let (source, name) = (q.source, d.name.clone());
            match d.file.replaced(d.file.bytes().to_vec()) {
                Ok(file) => self.ask_full_login(source, None, name, file),
                Err(_) => self.external_failed(source, 802, &name),
            }
        }
    }

    /// The question answered yes, with full access in the current file: the
    /// protected one's own login.
    pub(crate) fn reference_allowed(&mut self) {
        if let Some(q) = self.external.question.take() {
            let r = Reference {
                file: q.file,
                full: true,
                session: None,
            };
            self.log_in_external(q.source, &q.path, q.name, r);
        }
    }

    fn ask_full_login(
        &mut self,
        source: u32,
        path: Option<&Path>,
        name: String,
        file: fmp12::File,
    ) {
        self.ask_login(name, file);
        if let Some(l) = self.security.login.as_mut() {
            l.path = path.map(Path::to_path_buf);
            l.source = Some(source);
            l.full = true;
            l.error = Some(crate::security_ui::full_access_needed().to_string());
        }
    }

    /// SCH-05 §2.7: after the missing file's alert, « Ouvrir fichier » to
    /// find it; Cancel leaves its occurrences without data.
    // ponytail: the file found is used while this one is open; its path is
    // not written into the data source (the spec does not say).
    fn locate_external(&mut self) {
        if !self.messages.is_empty() {
            return;
        }
        let Some(source) = self.external.locate.take() else {
            return;
        };
        let d = self.doc.as_ref();
        let dir = d.and_then(|d| d.path.as_deref()).and_then(Path::parent);
        if let Some(p) = crate::value_lists_ui::open_file(dir) {
            self.open_external(source, &p);
        }
    }

    /// Whether this file's window has nothing to write and nothing open
    /// that other bytes on disk would upset.
    fn idle(&self) -> bool {
        !self.dirty
            && !self.write_failed
            && !self.workspace.dirty
            && self.editing.is_none()
            && self.created.is_none()
            && self.active.is_none()
            && self.held.is_empty()
            && self.m8.lines.is_empty()
            && self.m8.removed.is_empty()
            && self.manage_db.is_none()
            && self.security.login.is_none()
            && !self.designer.as_ref().is_some_and(|ds| ds.changed())
            && !self.foreign_pending()
    }

    /// Tells the other open files whether their commits may write this one
    /// ([`Self::idle`]); if they show it, its handle on the disk is let go.
    pub(crate) fn publish(&mut self) {
        // No file shows another one: the usual case.
        if SHOWN.with_borrow(Vec::is_empty) {
            return;
        }
        let d = self.doc.as_ref();
        let Some(path) = d.and_then(|d| d.path.as_deref()).map(full) else {
            return;
        };
        self.publish_open(&path);
        let session = d.and_then(|d| d.db.session().cloned());
        SESSIONS.with_borrow_mut(|s| {
            s.retain(|x| x.0 != path);
            s.push((path.clone(), session));
        });
        let shown = FURTHER.get() || SHOWN.with_borrow(|s| s.contains(&path));
        let idle = self.idle() && shown;
        // The other windows write an idle file, each with a lock of its own.
        #[cfg(not(target_arch = "wasm32"))]
        if idle {
            self.disk.close();
            self.disk.unlock();
        } else {
            self.disk.lock();
        }
        IDLE.with_borrow_mut(|i| {
            i.retain(|p| *p != path);
            if idle {
                i.push(path);
            }
        });
    }

    /// The part of [`Self::publish`] for [`OPEN`]; `path` is this file's.
    fn publish_open(&self, path: &Path) {
        let me = self.wins.file;
        let open = self.open_here().into_iter().filter_map(|(t, id)| {
            let path = match fmp12::graph::external_source(t) {
                Some(s) => full(&self.external.sources.get(&s)?.path),
                None => path.to_path_buf(),
            };
            Some((me, path, fmp12::graph::native_id(t), id))
        });
        OPEN.with_borrow_mut(|o| {
            o.retain(|x| x.0 != me);
            o.extend(open);
        });
    }

    /// The records open in the windows of the other open files, by the
    /// table ids they have here.
    pub(crate) fn open_in_other_files(&self) -> Vec<(u32, u32)> {
        let mut out = self.external.open_there(self.wins.file);
        let own = self.doc.as_ref().and_then(|d| d.path.as_deref());
        OPEN.with_borrow(|all| {
            let mut all = all.iter().filter(|o| o.0 != self.wins.file).peekable();
            if all.peek().is_some()
                && let Some(own) = own.map(full)
            {
                out.extend(all.filter(|o| o.1 == own).map(|o| (o.2, o.3)));
            }
        });
        out
    }

    /// The open files another file's commit must not write: this one, and
    /// those with something of their own to write.
    pub(crate) fn busy_paths(&self) -> Vec<PathBuf> {
        let mut all = self.open_paths();
        IDLE.with_borrow(|i| all.retain(|p| i.is_empty() || !i.contains(&full(p))));
        all.extend(self.doc.as_ref().and_then(|d| d.path.clone()));
        all
    }

    /// Reads this file again when another open file's commit wrote it: the
    /// found sets and windows follow the record ids, and a found set of
    /// every record takes the new ones (X24). True when it did.
    pub(crate) fn take_written(&mut self) -> bool {
        if WROTE.with_borrow(Vec::is_empty) {
            return false;
        }
        let d = self.doc.as_ref();
        let Some(path) = d.and_then(|d| d.path.clone()) else {
            return false;
        };
        let at = full(&path);
        let mine = WROTE.with_borrow_mut(|w| {
            let i = w.iter().position(|(p, _)| *p == at)?;
            Some(w.remove(i).1)
        });
        // Not idle: it changed since, so its own write will be refused
        // ([`crate::OnDisk`]), never the other's lost.
        let (Some(bytes), true) = (mine, self.idle()) else {
            return false;
        };
        let Some(d) = self.doc.as_mut() else {
            return false;
        };
        let Ok(file) = d.file.replaced(bytes) else {
            return false;
        };
        let Ok(mut fresh) = d.db.read_again(&file) else {
            return false;
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::containers_ui::read_outside(&mut fresh, &path);
            self.disk.close();
            self.disk.saw(&path, file.bytes());
        }
        #[cfg(target_arch = "wasm32")]
        let _ = &mut fresh;
        let ids = |db: &Database| -> Vec<(u32, Vec<u32>)> {
            let ids = |t: &engine::Table| (t.id, t.records.iter().map(|r| r.id).collect());
            db.tables.iter().map(ids).collect()
        };
        let was = ids(&d.db);
        d.db.take_data(fresh);
        let now = ids(&d.db);
        d.file = file;
        d.related_cache = Default::default();
        self.records_followed(was, now);
        self.edits.undo.clear();
        true
    }

    /// Every window's found sets follow the tables' record ids, `was`
    /// before and `now`.
    fn records_followed(&mut self, was: Vec<(u32, Vec<u32>)>, now: Vec<(u32, Vec<u32>)>) {
        let now: BTreeMap<u32, Vec<u32>> = now.into_iter().collect();
        for (t, was) in was {
            let Some(now) = now.get(&t).filter(|now| **now != was) else {
                continue;
            };
            let m = script::Moved::new(&was, now);
            self.back_windows_moved(t, &m);
            self.found_moved(t, &m);
        }
    }

    /// The files opened hidden (SCH-05 §2.4, §2.7), for Window › Show
    /// Window: those with no window.
    pub(crate) fn hidden_files(&self) -> Vec<String> {
        let files = self.engine.iter().flat_map(|e| &e.more.open_sources);
        let mut files = files.peekable();
        if files.peek().is_none() {
            return Vec::new();
        }
        let open: Vec<PathBuf> = self.open_paths().iter().map(|p| full(p)).collect();
        files
            .filter(|(_, p)| !open.contains(&full(p)))
            .filter_map(|(_, p)| Some(p.file_stem()?.to_string_lossy().into_owned()))
            .collect()
    }

    /// Window › Show Window › a file opened hidden: its window opens, for
    /// the account it was opened with here.
    pub(crate) fn show_hidden_file(&mut self, name: &str) {
        #[cfg(target_arch = "wasm32")]
        let _ = name;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut files = self.engine.iter().flat_map(|e| &e.more.open_sources);
            let named = |p: &Path| p.file_stem().is_some_and(|s| s.to_string_lossy() == name);
            let Some((source, path)) = files.find(|(_, p)| named(p)).cloned() else {
                return;
            };
            let mut a = App::default();
            a.load_path(&path);
            let view = (self.doc.as_ref())
                .and_then(|d| d.db.external.get(&source)?.as_deref().ok())
                .filter(|_| {
                    self.external
                        .sources
                        .get(&source)
                        .is_some_and(|s| s.path == path)
                });
            if let Some(view) = view
                && let Some(l) = a.security.login.as_ref()
                && let Ok(db) = view.read_again(&l.file)
            {
                a.opened_from_login(db);
                a.external.login.clone_from(&self.external.login);
                if let Some(d) = a.doc.as_mut() {
                    crate::containers_ui::read_outside(&mut d.db, &path);
                }
            }
            a.win.z = script::stack_stamp();
            self.others.push(a);
        }
    }

    /// Reads again the other files changed on disk, while nothing is being
    /// edited: their records move, so no field stays active.
    fn reread_external(&mut self, ctx: &egui::Context) {
        let idle = self.editing.is_none()
            && self.created.is_none()
            && self.active.is_none()
            && self.held.is_empty()
            && self.security.login.is_none()
            && self.manage_db.is_none();
        let Some(d) = self.doc.as_ref().filter(|_| idle) else {
            return;
        };
        let focus = ctx.memory(|m| m.focused());
        let open = self.open_paths();
        // At once when the change was made in this program's window.
        let now = |p: &Path| focus.is_none() || open.iter().any(|o| full(o) == full(p));
        let changed = |s: &Source| match s.stamp {
            None => true,
            Some(was) => stamp(&s.path).is_some_and(|x| x != was) && now(&s.path),
        };
        let sources: Vec<u32> = self
            .external
            .sources
            .iter()
            .filter(|(_, s)| changed(s))
            .map(|(s, _)| *s)
            .collect();
        if sources.is_empty() || d.db.foreign_pending() {
            return;
        }
        if let Some(f) = focus {
            ctx.memory_mut(|m| m.surrender_focus(f));
        }
        self.edits.undo.clear();
        for source in sources {
            let (Some(d), Some(s)) = (self.doc.as_ref(), self.external.sources.get_mut(&source))
            else {
                continue;
            };
            // Not readable now (being written, or gone): what was read
            // stays, and is not written over it.
            s.stamp = Some(stamp(&s.path).unwrap_or((std::time::UNIX_EPOCH, 0)));
            let Ok(file) = readable(&s.path) else {
                continue;
            };
            match d.db.reload_foreign(source, &file) {
                Ok(mut db) => {
                    #[cfg(not(target_arch = "wasm32"))]
                    crate::containers_ui::read_outside(&mut db, &s.path);
                    #[cfg(target_arch = "wasm32")]
                    let _ = &mut db;
                    (s.leads, s.full_access) = (db.deletes_further(), db.own_full_access());
                    let db = db.into_writable_external(source, &d.db.locale);
                    s.file = file;
                    self.external.files.insert(source, Ok(Arc::new(db)));
                    self.external.changed = true;
                    self.external.reread.insert(source);
                }
                // The account is gone, or its password changed.
                Err(fmp12::Error::LoginRequired) => self.close_external(source),
                Err(_) => {}
            }
        }
    }

    /// Commits the changed records of other files: their files' validation
    /// and the write. False, with an alert, when one is refused.
    pub(crate) fn commit_foreign(&mut self) -> bool {
        self.commit_files(None)
    }

    /// [`Self::commit_foreign`], with this file when its records `gone` go
    /// with those of the others.
    pub(crate) fn commit_files(&mut self, gone: Option<&[(u32, usize, u32)]>) -> bool {
        let Some(d) = self.doc.as_mut() else {
            return true;
        };
        let errs = d.db.validate_foreign(true);
        if !errs.is_empty() {
            self.invalid(&errs);
            return false;
        }
        self.save_files(gone)
    }

    /// [`Self::commit_foreign`], the validation overridden.
    pub(crate) fn save_foreign(&mut self) -> bool {
        self.save_files(None)
    }

    fn save_files(&mut self, gone: Option<&[(u32, usize, u32)]>) -> bool {
        match self.write_foreign(gone) {
            Ok(()) => true,
            Err(e) => {
                self.note_faults(&[]);
                self.alert = Some((e.text, false));
                false
            }
        }
    }

    /// Writes the other files' pending changes; while a paused script has a
    /// transaction open they wait for its end, as this file's do.
    fn write_foreign(&mut self, gone: Option<&[(u32, usize, u32)]>) -> Result<(), Refusal> {
        if self.engine.as_ref().is_some_and(|e| e.in_transaction()) {
            if let Some(d) = self.doc.as_mut() {
                d.db.settle_foreign();
            }
            return Ok(());
        }
        let busy = self.busy_paths();
        // Rows of this file deleted in this edit go with it.
        let rows = !self.m8.removed.is_empty();
        let gone = gone.or(rows.then_some(&[]));
        if gone.is_some() {
            self.external.own = self.own_file();
        }
        match self.doc.as_mut() {
            Some(d) => {
                let own = gone.map(|gone| OwnFile {
                    #[cfg(not(target_arch = "wasm32"))]
                    disk: &mut self.disk,
                    file: &d.file,
                    gone,
                });
                self.external.save(&mut d.db, &busy, own)
            }
            None => Ok(()),
        }
    }

    /// Drops the changes of other files' records not saved yet.
    pub(crate) fn revert_foreign(&mut self) {
        self.change_foreign(|db| db.revert_foreign());
        self.created
            .take_if(|c| fmp12::graph::external_source(c.0).is_some());
    }

    /// Runs `f`, which moves records of other files: every window's found
    /// sets and the open records follow.
    pub(crate) fn change_foreign(&mut self, f: impl FnOnce(&mut Database)) {
        let open = self.open_ids();
        let Some(d) = self.doc.as_mut() else { return };
        let was = script::foreign_ids(&d.db);
        f(&mut d.db);
        self.foreign_moved(was, open);
    }

    /// The other files' records were `was` ([`script::foreign_ids`]), and
    /// the open ones `open` ([`Self::open_ids`]).
    pub(crate) fn foreign_moved(
        &mut self,
        was: Vec<(u32, Vec<u32>)>,
        open: [Option<(u32, u32)>; 3],
    ) {
        let Some(d) = self.doc.as_ref() else { return };
        let now = script::foreign_ids(&d.db);
        for ((t, was), (_, now)) in was.into_iter().zip(now).filter(|(a, b)| a != b) {
            let m = script::Moved::new(&was, &now);
            self.back_windows_moved(t, &m);
            self.found_moved(t, &m);
        }
        self.find_open(open);
    }

    /// Runs `f`, which changes many of the `records` of another file's
    /// table `t`, then writes that file: with all of it, or nothing
    /// changes and a message says why. `entry`: each record passes the
    /// validation of data entry, no exception allowed. (Else only the
    /// fields validated « always », as [`engine::import::import`] did.)
    pub(crate) fn bulk_foreign(
        &mut self,
        t: u32,
        records: &[usize],
        entry: bool,
        f: impl FnOnce(&mut Database),
    ) -> bool {
        if self.any_elsewhere(t, records) || self.foreign_pending() && !self.commit_record() {
            return false;
        }
        let open = self.open_ids();
        let Some(d) = self.doc.as_mut() else {
            return false;
        };
        let (was, ids) = (d.db.external.clone(), script::foreign_ids(&d.db));
        d.db.foreign_batch(t, true);
        f(&mut d.db);
        d.db.foreign_batch(t, false);
        let mut errs = d.db.validate_foreign(true);
        errs.retain(|e| entry || e.2.always);
        let why = match errs.first() {
            Some(e) => Some(self.faults_text(std::slice::from_ref(e))),
            None => self.write_foreign(None).err().map(|e| e.text),
        };
        // No window's found set follows before that.
        let Some(why) = why else {
            self.foreign_moved(ids, open);
            return true;
        };
        if let Some(d) = self.doc.as_mut() {
            d.db.external = was;
        }
        self.messages.push((String::new(), why));
        false
    }

    /// Delete All Records on another file's table: its found set.
    pub(crate) fn delete_found_foreign(&mut self) {
        let ok = self.commit_record();
        if !self.or_later(ok, Self::delete_found_foreign) {
            return;
        }
        if let (Some(t), Some(o)) = (self.table(), self.occ()) {
            let all = self.found(o).clone();
            self.delete_from(t, &all);
        }
    }

    /// Delete Record on a portal row's record `r` of another file's table:
    /// part of the edit of the layout's record, as [`Self::delete_row`]'s.
    /// It is pending in that file, which the commit writes.
    pub(crate) fn delete_foreign_row(&mut self, t: u32, r: usize) {
        // A master-detail row's record may be the layout's own.
        match self.layout_record().is_none_or(|at| at == (t, r)) {
            true => self.delete_foreign(t, r),
            false => self.delete_row(t, r),
        }
    }

    /// Deletes record `r` of another file's table and writes that file;
    /// the record stays when it cannot be. What is being edited is
    /// committed first: the two go to the same file.
    pub(crate) fn delete_foreign(&mut self, t: u32, r: usize) {
        let ids = self.record_ids(t, &[r]);
        let ok = self.commit_record();
        let again = {
            let ids = ids.clone();
            move |a: &mut Self| {
                if let [r] = a.records_with(t, &ids)[..] {
                    a.delete_foreign(t, r);
                }
            }
        };
        if !self.or_later(ok, again) {
            return;
        }
        // OnRecordCommit's script may have deleted records, this one too.
        let r = self.records_with(t, &ids);
        if !r.is_empty() {
            self.delete_from(t, &r);
        }
    }

    /// The ids of `records` of table `t`, and back.
    pub(crate) fn record_ids(&self, t: u32, records: &[usize]) -> Vec<u32> {
        let rows = self.doc.as_ref().and_then(|d| d.db.table(t));
        let rows = rows.map_or(&[][..], |t| &t.records);
        let id = |r: &usize| rows.get(*r).map(|r| r.id);
        records.iter().filter_map(id).collect()
    }

    pub(crate) fn records_with(&self, t: u32, ids: &[u32]) -> Vec<usize> {
        let rows = self.doc.as_ref().and_then(|d| d.db.table(t));
        let rows = rows.map_or(&[][..], |t| &t.records);
        let at: std::collections::HashMap<u32, usize> =
            rows.iter().enumerate().map(|(i, r)| (r.id, i)).collect();
        ids.iter().filter_map(|id| at.get(id).copied()).collect()
    }

    /// The current file as [`State::further`] needs it.
    pub(crate) fn own_file(&self) -> Own {
        Own {
            path: self.doc.as_ref().and_then(|d| d.path.clone()),
            login: self.session_login(),
            window: self.wins.file,
        }
    }

    /// SCH-05 §2.10: before a deletion of `records` of `t`, opens the
    /// further files it leads to. False when the user is asked about one
    /// first (its login, a protected file): `again` is done once it is
    /// opened, and nothing when it is not.
    pub(crate) fn reach(
        &mut self,
        t: u32,
        records: &[usize],
        again: impl FnOnce(&mut App) + 'static,
    ) -> bool {
        self.external.own = self.own_file();
        let Some(d) = self.doc.as_mut() else {
            return true;
        };
        let external = &mut self.external;
        external.wanted = None;
        d.db.reach(t, records, &mut |f, s, key| external.further(f, s, key));
        let Some(w) = external.wanted.take() else {
            return true;
        };
        // Tried again once answered, not refused.
        d.db.forget_reached()
            .iter()
            .for_each(|k| drop(external.sources.remove(k)));
        external.asked = Some((w.from, full(&w.path)));
        external.again = Some(Box::new(again));
        let name = w.path.file_stem().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        match w.protected {
            Some(opener) => {
                external.question = Some(Question {
                    source: WANTED,
                    path: w.path,
                    name,
                    file: w.file,
                    opener: Some(opener),
                });
            }
            None => {
                self.ask_login(name, w.file);
                if let Some(l) = self.security.login.as_mut() {
                    l.path = Some(w.path);
                    l.source = Some(WANTED);
                }
            }
        }
        false
    }

    /// The user answered for a [`Wanted`] file: its account, or `None` when
    /// it stays closed, and then nothing is deleted.
    fn wanted_answered(&mut self, db: Option<&Database>) {
        self.external.question = None;
        let (asked, again) = (self.external.asked.take(), self.external.again.take());
        match (db, asked, again) {
            (Some(db), Some(asked), Some(again)) => {
                self.external.allowed.insert(asked, db.session().cloned());
                again(self);
            }
            _ => {
                let text = missing_tables().to_string();
                self.messages.push((String::new(), text));
            }
        }
    }

    /// The data of table `t` changed: this file is to be written, unless
    /// the table is another file's.
    pub(crate) fn changed(&mut self, t: u32) {
        self.dirty |= fmp12::graph::external_source(t).is_none();
    }

    /// The same for a commit, which a click may bring while the layout is
    /// drawn: it is no typing, so the record does not open again.
    pub(crate) fn committed(&mut self, t: u32) {
        match self.dirty_before.as_mut() {
            Some(d) => *d |= fmp12::graph::external_source(t).is_none(),
            None => self.changed(t),
        }
    }

    /// Does `f` with [`App::dirty`] as it is between frames, also while the
    /// layout is drawn, where it means typing in a field.
    pub(crate) fn between_frames<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let Some(was) = self.dirty_before.take() else {
            return f(self);
        };
        let typing = std::mem::replace(&mut self.dirty, was);
        let done = f(self);
        self.dirty_before = Some(std::mem::replace(&mut self.dirty, typing));
        done
    }

    fn open_external(&mut self, source: u32, path: &Path) {
        let name = path
            .file_stem()
            .map_or(String::new(), |s| s.to_string_lossy().into_owned());
        match self.external.reference(source, path) {
            Ok(r) => self.log_in_external(source, path, name, r),
            Err(Closed::Unreadable(code)) => self.external_failed(source, code, &name),
            Err(Closed::Refused) => self.external_closed(source, u32::from(NOT_AUTHORIZED)),
            Err(Closed::Ask(file)) => {
                let refused = (full(path), Access::Refused);
                self.external.access.insert(source, refused);
                self.external.ask.insert(source, path.to_path_buf());
                self.external.question = Some(Question {
                    source,
                    path: path.to_path_buf(),
                    name,
                    file: *file,
                    opener: None,
                });
            }
        }
    }

    /// Opens a file that may be read: for the account logged in to it in its
    /// window (one file, one session: SCH-05 X47); closed, its automatic
    /// login, else the current session's account, else the login dialog.
    fn log_in_external(&mut self, source: u32, path: &Path, name: String, r: Reference) {
        let Reference {
            file,
            full,
            session,
        } = r;
        let enough = |db: &Database| !full || db.own_full_access();
        let window = window_session(&self::full(path)).flatten();
        if let Some(db) = window.and_then(|s| Database::load_resumed(&file, &s).ok()) {
            return match enough(&db) {
                true => self.external_opened(source, Some(path), db, file),
                false => self.ask_full_login(source, Some(path), name, file),
            };
        }
        let resumed = session.and_then(|s| Database::load_resumed(&file, &s).ok());
        let opened = match resumed.map_or_else(|| Database::load(&file), Ok) {
            Ok(db) if enough(&db) => Some(db),
            Ok(_) | Err(fmp12::Error::LoginRequired) => self
                .session_login()
                .and_then(|(a, p)| Database::load_as(&file, &a, &p).ok())
                .filter(enough),
            Err(_) => return self.external_failed(source, 802, &name),
        };
        match opened {
            Some(db) => self.external_opened(source, Some(path), db, file),
            None if full => self.ask_full_login(source, Some(path), name, file),
            None => {
                self.ask_login(name, file);
                if let Some(l) = self.security.login.as_mut() {
                    l.path = Some(path.to_path_buf());
                    l.source = Some(source);
                }
            }
        }
    }

    /// The credentials of the current session's account: those typed, or
    /// the current file's automatic login.
    fn session_login(&self) -> Option<(String, String)> {
        let db = &self.doc.as_ref()?.db;
        let account = db.session()?.account_name();
        let auto = db.security().and_then(|s| s.auto_login.as_ref());
        [self.external.login.as_ref(), auto]
            .into_iter()
            .flatten()
            .find(|(a, _)| a.eq_ignore_ascii_case(account))
            .cloned()
    }

    /// The file of data source `source`, its account logged in.
    pub(crate) fn external_opened(
        &mut self,
        source: u32,
        path: Option<&Path>,
        mut db: Database,
        file: fmp12::File,
    ) {
        if source == WANTED {
            return self.wanted_answered(Some(&db));
        }
        // Refused until now: the user has just allowed it.
        if let Some((_, a @ Access::Refused)) = self.external.access.get_mut(&source) {
            *a = Access::Allowed(db.session().cloned());
        }
        if self.external.ask.remove(&source).is_some() {
            self.refresh_external_lists();
        }
        // Asked for its value lists alone.
        if !self.table_sources().contains(&source) {
            return;
        }
        let Some(d) = self.doc.as_ref() else { return };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = path {
            crate::containers_ui::read_outside(&mut db, path);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = &mut db;
        let made = |path, file| Source::new(path, file, &db);
        if let Some(path) = path {
            let path = path.to_path_buf();
            // SCH-05 §2.7 (X20): listed as Open File « masqué » does.
            if let Some(e) = self.engine.as_mut()
                && !e.more.open_sources.iter().any(|(_, p)| *p == path)
            {
                e.more.open_sources.push((source, path.clone()));
            }
            self.external.sources.insert(source, made(path, file));
        }
        let db = db.into_writable_external(source, &d.db.locale);
        self.external.files.insert(source, Ok(Arc::new(db)));
        self.external.fresh.insert(source);
        self.external.changed = true;
    }

    /// The file of data source `source` stays closed: 100 missing, 802 not
    /// readable, 805 damaged, 212 login refused (no alert after the login dialog), 825
    /// protected and not allowed (SEC-06 §2.4).
    pub(crate) fn external_failed(&mut self, source: u32, code: u32, name: &str) {
        if source == WANTED {
            return self.wanted_answered(None);
        }
        if code != 212 {
            // SCH-05 §2.7 (X26); 🔸 our English words.
            let opener = self.doc.as_ref().map_or("", |d| &d.name);
            let text = match (code, i18n::french()) {
                (825, _) => refused_text(opener, name),
                // STO-05 §2.4.2.
                (805, _) => fmstore::english::shown(&fmstore::session::damaged_alert(&format!(
                    "{name}.fmp12"
                ))),
                (100, true) => {
                    format!("Le fichier “{name}” n'a pas pu être ouvert. (Introuvable)")
                }
                (100, false) => format!("The file “{name}” could not be opened. (Not found)"),
                _ => format!("{} “{name}”.", l("Impossible d'ouvrir", "Could not open")),
            };
            self.messages.push((String::new(), text));
        }
        self.external_closed(source, code);
    }

    fn external_closed(&mut self, source: u32, code: u32) {
        self.external.ask.remove(&source);
        self.external.question.take_if(|q| q.source == source);
        if !self.table_sources().contains(&source) {
            return;
        }
        self.external.files.insert(source, Err(code));
        self.external.fresh.insert(source);
        self.external.changed = true;
    }

    /// Data source `source` was edited or deleted: its file is looked for
    /// again when an occurrence uses it, and asked about if protected.
    pub(crate) fn forget_external(&mut self, source: u32) {
        self.external.access.remove(&source);
        self.external.ask.remove(&source);
        self.external.question.take_if(|q| q.source == source);
        self.close_external(source);
    }

    fn close_external(&mut self, source: u32) {
        self.external.changed |= self.external.files.remove(&source).is_some();
        if let Some(s) = self.external.sources.remove(&source)
            && let Some(e) = self.engine.as_mut()
        {
            e.more.open_sources.retain(|(_, p)| *p != s.path);
        }
    }

    fn attach_external(&mut self) {
        let was = self.doc.as_ref().map(|d| script::foreign_ids(&d.db));
        let fresh = std::mem::take(&mut self.external.fresh);
        let reread = std::mem::take(&mut self.external.reread);
        let files = &mut self.external.files;
        // The open file's have the changes made since they were attached:
        // all but those just read.
        if let Some(d) = self.doc.as_ref() {
            let kept = |s: &u32| !fresh.contains(s) && !reread.contains(s);
            for (s, f) in files.iter_mut().filter(|(s, _)| kept(s)) {
                if let Some(now) = d.db.external.get(s) {
                    f.clone_from(now);
                }
            }
        }
        let files = &*files;
        let Some(d) = self.doc.as_mut() else { return };
        let mut r = d.db.attach_external(&mut d.file, files.clone());
        d.related_cache = Default::default();
        if let Some(m) = self.manage_db.as_mut() {
            r = r.and(m.attach_external(files));
        }
        if let Err(e) = r {
            self.error = Some(e.to_string());
        }
        // Found sets of the files' former records.
        let kept = |t: &u32| {
            fmp12::graph::external_source(*t)
                .is_none_or(|s| files.contains_key(&s) && !fresh.contains(&s))
        };
        let table = |o: &crate::Occ| Some(d.db.table_of(o.0)?.id);
        let gone: Vec<crate::Occ> = (self.found.keys().copied())
            .filter(|o| !table(o).is_some_and(|t| kept(&t)))
            .collect();
        for o in &gone {
            self.found.remove(o);
            self.current.remove(o);
            self.sorted.remove(o);
        }
        let now = self.doc.as_ref().map(|d| script::foreign_ids(&d.db));
        self.records_followed(was.unwrap_or_default(), now.unwrap_or_default());
    }
}
