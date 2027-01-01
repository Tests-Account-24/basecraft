//! STO-07 v1.1: *Enregistrer une copie* (Save a Copy As), step 37.
//!
//! - [`save_copy`]: the bytes of the copy of an open file, for each
//!   [`CopyKind`]; [`self_contained_copy`] with external container data
//!   (§2.3.1);
//! - [`CopyKind::save_as_type`] / [`CopyKind::from_save_as_type`]: the
//!   step's `SaveAsType` in the clipboard XML (§2.3.1);
//! - [`save_copy_step`] / [`kind_of`]: the step's storage (flags `0222`,
//!   parameter = the kind, paths in part `0000` key `82`).
//!
//! Choices (spec silent or 🔸):
//! - **Copy / self-contained copy** (§2.3): the file's pages as they are,
//!   page 0 with flag `AC` and the counter at copy time (at least the
//!   largest page stamp, STO-05 §2.5). The byte before `02` keys `08` /
//!   `09` is copied as it stands (`0E` in the spec's copy): bumping it is
//!   the original's close, not the copy's. The plain copy keeps external
//!   and by-reference container data as references and copies no folder.
//! - **Self-contained copy** (§2.3.1): every table's store goes through
//!   [`crate::containers::embed_external`] on a working copy, external
//!   files read from the original's folder; then the plain copy of that.
//!   No folder is written. Pages are rewritten in place, so the size
//!   stays the original's when the contents fit in free space. Without
//!   external data it is the plain copy.
//! - **Compacted copy** (§2.4): the same items rebuilt by
//!   [`crate::tree::build_items`] with full pages (fill policy: each page
//!   filled greedily up to its 4 076 data bytes, the fewest pages for that
//!   order; the spec observed 96.6 % and gives no page-count rule, §2.6).
//!   Leaves in ascending key order from page 2, so a single-level file's
//!   chain is N − 1 → … → 2. Page 0 keeps the original's bytes (version
//!   block, `EAFI`) with the counter restarted at [`LOW_COUNTER`]: the
//!   first stamp is `0161`, as observed; each page then takes the next one.
//! - **Clone** (§2.5): the compacted copy of the items left after
//!   [`clone_items`]. Field definition byte 7 is set to `00` whatever it
//!   held (🔸 only `18` → `00` was observed). Global values (`t/08`) and
//!   serial numbers are kept (🔸 untested).
//! - The step: no path, or a path that cannot be written, is error 100;
//!   « Ouverture automatique » and « Créer un courrier » are not modelled
//!   (no windows of other files, no mail).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::containers::{ContainerError, Disk, embed_external};

use crate::header::{Header, PAGE_SIZE, max_page_stamp};
use crate::occurrences::SourcePath;
use crate::pages::page_count;
use crate::runtime::{COMMAND_INVALID, FILE_MISSING, FileSystem};
use crate::scripts::{Part, SAVE_A_COPY_AS, Step};
use crate::stream::Key;
use crate::tables::{
    Catalog, OCCURRENCES, TABLES, base, items, key_number, read_cat, read_catalog,
};
use crate::tree::{ItemKey, ItemKind, build_items, scan_items_if};
use crate::update::{Layout, UpdateError};

/// The kind of copy, the step's parameter (§2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyKind {
    /// *Copie conforme*.
    Copy = 1,
    /// *Copie compactée*.
    Compacted = 2,
    /// *Clone sans enregistrement*.
    Clone = 3,
    /// *Copie autonome (fichier unique)*.
    SelfContained = 4,
}

impl CopyKind {
    /// `SaveAsType` in the step's clipboard XML (§2.3.1); `None` for the
    /// compacted copy, whose name is unknown (🔸).
    pub fn save_as_type(self) -> Option<&'static str> {
        match self {
            Self::Copy => Some("Copy"),
            Self::Clone => Some("Clone"),
            Self::SelfContained => Some("SelfContainedCopy"),
            Self::Compacted => None,
        }
    }

    /// The kind a pasted `SaveAsType` gives: any other name is `Copy`
    /// (§2.3.1, observed for `Compacted`, `SelfContained`, `Compact`,
    /// `CloneNoRecords`).
    pub fn from_save_as_type(name: &str) -> Self {
        match name {
            "Clone" => Self::Clone,
            "SelfContainedCopy" => Self::SelfContained,
            _ => Self::Copy,
        }
    }

    pub fn from_param(p: u16) -> Option<Self> {
        Some(match p {
            1 => Self::Copy,
            2 => Self::Compacted,
            3 => Self::Clone,
            4 => Self::SelfContained,
            _ => return None,
        })
    }
}

/// The step record's flags (§2.1): `0200` « Créer des dossiers », `0020`
/// a path, `0002` 🔸.
pub const COPY_FLAGS: u16 = 0x0222;
/// The counter a compacted copy or clone starts from (§2.4: stamps from
/// `0161`).
pub const LOW_COUNTER: u128 = 0x0160;

/// Save a Copy As [`paths`; `kind`], « Créer des dossiers » on.
pub fn save_copy_step(kind: CopyKind, paths: Vec<SourcePath>) -> Step {
    let mut s = Step {
        code: SAVE_A_COPY_AS,
        enabled: true,
        param: kind as u16,
        flags: COPY_FLAGS,
        ..Step::default()
    };
    if !paths.is_empty() {
        let part = Part {
            paths: Some(paths),
            ..Part::default()
        };
        s.parts.insert(0, part);
    }
    s
}

/// The kind of a Save a Copy As step; `None` for another step or an
/// unknown parameter.
pub fn kind_of(step: &Step) -> Option<CopyKind> {
    (step.code == SAVE_A_COPY_AS)
        .then(|| CopyKind::from_param(step.param))
        .flatten()
}

/// The bytes of a `kind` copy of `file` (§2.3–2.5). A self-contained
/// copy here has no external files to read: see [`self_contained_copy`].
pub fn save_copy(file: &[u8], kind: CopyKind) -> Result<Vec<u8>, UpdateError> {
    match kind {
        CopyKind::Copy | CopyKind::SelfContained => plain_copy(file),
        CopyKind::Compacted => compact(file, items(file)?),
        CopyKind::Clone => {
            // The records are not read at all: they may be most of the file.
            let cats = (
                read_catalog(file, &TABLES)?,
                read_catalog(file, &OCCURRENCES)?,
            );
            let gone = not_in_clone(&cats.0, &cats.1);
            let kept = scan_items_if(file, |k| !is_under(&gone, k))?;
            let mut m = kept.into_iter().collect();
            clone_items(&mut m);
            compact(file, m)
        }
    }
}

/// §2.3.1: the self-contained copy of `file`, external and by-reference
/// container data read from `disk` (the original's folder) and embedded.
pub fn self_contained_copy(file: &[u8], disk: &dyn Disk) -> Result<Vec<u8>, ContainerError> {
    let mut f = file.to_vec();
    for &t in read_catalog(file, &TABLES)?.entries.keys() {
        embed_external(&mut f, t, disk, Layout::default())?;
    }
    Ok(plain_copy(&f)?)
}

/// A read-only [`Disk`] over the caller's file system, paths relative to
/// the original's folder.
struct FsDisk<'a> {
    fs: &'a dyn FileSystem,
    dir: &'a Path,
}

impl Disk for FsDisk<'_> {
    fn read(&self, path: &str) -> std::io::Result<Vec<u8>> {
        self.fs
            .read(&self.dir.join(path))
            .ok_or_else(|| std::io::ErrorKind::NotFound.into())
    }
    fn write(&mut self, _: &str, _: &[u8]) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
    fn remove(&mut self, _: &str) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

/// Runs Save a Copy As `step` on `file` (opened from `original`) to
/// `path` (the first resolved path line; `None` gives `code`): 0, 100
/// when it cannot be written, 5 for an unknown kind or a file that cannot
/// be copied. With « Créer des dossiers » the folder is created first. A
/// self-contained copy reads external files through `fs`, relative to
/// `original`'s folder.
pub fn run_step(
    file: &[u8],
    original: &Path,
    step: &Step,
    path: Option<&PathBuf>,
    code: u16,
    fs: &mut dyn FileSystem,
) -> u16 {
    let Some(path) = path else {
        return code;
    };
    let dir = original.parent().unwrap_or(Path::new(""));
    let bytes = match kind_of(step) {
        Some(CopyKind::SelfContained) => self_contained_copy(file, &FsDisk { fs: &*fs, dir }).ok(),
        Some(k) => save_copy(file, k).ok(),
        None => None,
    };
    let Some(bytes) = bytes else {
        return COMMAND_INVALID;
    };
    if step.flags & 0x0200 != 0
        && let Some(dir) = path.parent()
    {
        fs.create_dir_all(dir);
    }
    if fs.write(path, &bytes) {
        0
    } else {
        FILE_MISSING
    }
}

/// §2.3: the pages as they are, flag `AC`, the counter at copy time.
fn plain_copy(file: &[u8]) -> Result<Vec<u8>, UpdateError> {
    let mut h = Header::open(file)?;
    if h.counter() >> 32 == 0 {
        h.set_counter(h.counter().max(u128::from(max_page_stamp(file))));
    }
    h.close();
    let mut out = file[..page_count(file) * PAGE_SIZE].to_vec();
    out[..PAGE_SIZE].copy_from_slice(h.page());
    Ok(out)
}

/// §2.4: `m` rebuilt into full pages, the counter restarted low.
fn compact(file: &[u8], m: BTreeMap<ItemKey, Vec<u8>>) -> Result<Vec<u8>, UpdateError> {
    let mut h = Header::open(file)?;
    h.set_counter(LOW_COUNTER);
    let items: Vec<_> = m.into_iter().collect();
    Ok(build_items(h, &items, Layout::default())?)
}

/// The keys of the entries of a catalog.
fn keys(c: &Catalog) -> BTreeSet<Key> {
    let ids = c.entries.keys();
    ids.filter_map(|&id| key_number(id)).collect()
}

/// §2.5: what a clone leaves out, each with all that is under it: per table
/// the records (`t/05`), indexes (`t/01`), record set (`t/0D`) and record
/// counter (`t` key `00`); per occurrence keys `07`, `84`, `85`; `02/5D` and
/// `02` key `0D`.
fn not_in_clone(tables: &Catalog, occs: &Catalog) -> BTreeSet<[Key; 2]> {
    let mut gone = BTreeSet::from([0x5D, 0x0D].map(|sub| [vec![0x02], vec![sub]]));
    for (cat, subs) in [
        (tables, &[0x05, 0x01, 0x0D, 0x00][..]),
        (occs, &[0x07, 0x84, 0x85]),
    ] {
        for k in keys(cat) {
            gone.extend(subs.iter().map(|&sub| [k.clone(), vec![sub]]));
        }
    }
    gone
}

fn is_under(gone: &BTreeSet<[Key; 2]>, k: &ItemKey) -> bool {
    let top = k.full.first_chunk::<2>();
    top.is_some_and(|t| gone.contains(t))
}

/// §2.5: removes the data from the items `m` ([`not_in_clone`]), and clears
/// byte 7 of every field definition.
pub fn clone_items(m: &mut BTreeMap<ItemKey, Vec<u8>>) {
    let cat = read_cat(m, &base(&TABLES));
    let gone = not_in_clone(&cat, &read_cat(m, &base(&OCCURRENCES)));
    let tables = keys(&cat);
    let k = |b: u8| vec![b];
    m.retain(|key, _| !is_under(&gone, key));
    for (key, v) in m.iter_mut() {
        let f = &key.full;
        let def = key.kind == ItemKind::Value
            && f.len() == 5
            && tables.contains(&f[0])
            && f[1] == k(0x03)
            && f[2] == k(0x05)
            && f[4] == k(0x02);
        if def && let Some(b) = v.get_mut(7) {
            *b = 0;
        }
    }
}
