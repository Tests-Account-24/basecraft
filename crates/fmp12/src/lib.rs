//! Reader for the FileMaker `.fmp12` (HBAM7) file format.
//!
//! Layout: a 4096-byte header sector followed by 4096-byte body sectors that
//! form a B-tree. Leaf sectors hold a byte-code stream ([`chunk`]) that builds
//! a hierarchical key/value store addressed by paths. See `docs/FORMAT.md`.

pub mod calc;
pub mod chunk;
pub mod collate;
pub mod containers;
pub mod custom_functions;
pub mod formats;
pub mod graph;
pub mod layouts;
pub mod pb;
pub mod save;
pub mod schema;
pub mod schema_edit;
pub mod scripts;
pub mod scripts_save;
pub mod security;
pub mod theme;
pub mod triggers;
pub mod valuelists;
pub mod write;

pub use chunk::{Chunk, path_int};
/// SEC-03, encryption at rest: `fmstore::ear`. Passphrases go through
/// [`security::nfd`] first ([`File::from_encrypted_bytes`],
/// [`new_encryption`]).
pub use fmstore::ear;

pub const SECTOR: usize = 4096;
/// Most byte strings are obfuscated by XOR with this mask.
pub const XOR: u8 = 0x5A;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    NotFmp12,
    /// Refused by FileMaker's opening checks (STO-01 §2.3).
    Header(fmstore::header::HeaderError),
    /// The file uses encryption at rest: open it with
    /// [`File::open_encrypted`] and its encryption password.
    Encrypted,
    /// The encryption password does not open the file.
    EncryptionPassword,
    BadSize,
    Truncated(usize),
    UnknownOpcode {
        op: u8,
        at: usize,
    },
    /// A page's stream past `fmstore`'s limits.
    Stream(fmstore::stream::StreamError),
    Sector {
        id: u32,
        source: Box<Error>,
    },
    /// The file has accounts and does not log in by itself: open it with
    /// an account name and password.
    LoginRequired,
    /// The account name and password were refused.
    Login(security::LoginError),
    /// Accounts or privileges could not be written.
    Security(String),
    /// A page `fmstore` could not read (STO-02 / STO-03).
    Store(fmstore::stream::FileError),
    /// An index `fmstore` could not rebuild (REC-05).
    Index(fmstore::index::IndexError),
    /// A layout part `fmstore` refused to write (a chart, an icon).
    Layout(String),
    /// Record data `fmstore` could not read or write (REC-02 globals).
    Record(fmstore::records::RecordError),
    /// Sectors in use that the leaf chain does not reach
    /// ([`File::unreached_leaves`]): the file is not rewritten.
    Unreached(usize),
    /// An item the writer cannot place: it does not fit one page (STO-03c
    /// §2.3: no instruction crosses a page) or cannot be encoded.
    TooLarge {
        path: Vec<Vec<u8>>,
        len: usize,
    },
    /// A value past [`fmstore::record::LAST_REPETITION`] of a field, which
    /// no record key stores: nothing is written.
    Repetition {
        field: u32,
        rep: u32,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::NotFmp12 => f.write_str("not an .fmp12 file"),
            Error::Header(e) => e.fmt(f),
            Error::Encrypted => {
                f.write_str("this file is encrypted: open it with its encryption password")
            }
            Error::EncryptionPassword => f.write_str("the encryption password is incorrect"),
            Error::BadSize => f.write_str("file size does not match sector count"),
            Error::Truncated(at) => write!(f, "chunk truncated at payload offset {at}"),
            Error::UnknownOpcode { op, at } => {
                write!(f, "unknown opcode 0x{op:02X} at offset {at}")
            }
            Error::Stream(e) => e.fmt(f),
            Error::Sector { id, source } => write!(f, "sector {id}: {source}"),
            Error::LoginRequired => {
                f.write_str("this file is protected: open it with an account name and password")
            }
            Error::Login(e) => e.fmt(f),
            Error::Security(e) => f.write_str(e),
            Error::Store(e) => e.fmt(f),
            Error::Index(e) => e.fmt(f),
            Error::Layout(e) => f.write_str(e),
            Error::Record(e) => e.fmt(f),
            Error::TooLarge { path, len } => write!(
                f,
                "an item of {len} bytes at {path:02X?} does not fit a page: the file is not written"
            ),
            Error::Repetition { field, rep } => write!(
                f,
                "repetition {rep} of field {field} holds a value: only the first {} can be saved, the file is not written",
                fmstore::record::LAST_REPETITION
            ),
            Error::Unreached(n) => write!(
                f,
                "{n} sectors of this file cannot be read: it is not written, so that their data is kept"
            ),
        }?;
        match self.damage() {
            Some(d) if !matches!(self, Error::Header(_)) => write!(f, "; {d}"),
            _ => Ok(()),
        }
    }
}

impl std::error::Error for Error {}

impl Error {
    /// FileMaker's reading of an error met in the file's pages, at opening
    /// (STO-01 §2.3) or when a page is used (STO-02 §2.5: *damaged, needs
    /// recovery*); `None` for an error of another kind.
    pub fn damage(&self) -> Option<fmstore::header::HeaderError> {
        use fmstore::header::{Damage, HeaderError};
        use fmstore::{index::IndexError, records::RecordError};
        match self {
            Error::Header(e) => Some(*e),
            Error::Store(e)
            | Error::Index(IndexError::File(e))
            | Error::Record(RecordError::File(e) | RecordError::Index(IndexError::File(e))) => {
                Some((*e).into())
            }
            Error::Sector { source, .. } => match **source {
                Error::Truncated(_) | Error::UnknownOpcode { .. } | Error::Stream(_) => {
                    Some(HeaderError::Damaged(Damage::NeedsRecovery))
                }
                _ => source.damage(),
            },
            Error::Unreached(_) => Some(HeaderError::Damaged(Damage::NeedsRecovery)),
            _ => None,
        }
    }

    /// The alert FileMaker shows for such an error, in French
    /// ([`fmstore::english::shown`]); `file_name` with its extension.
    pub fn alert(&self, file_name: &str) -> Option<String> {
        self.damage().map(|e| e.alert(file_name))
    }
}

impl From<fmstore::stream::FileError> for Error {
    fn from(e: fmstore::stream::FileError) -> Self {
        Error::Store(e)
    }
}

impl From<fmstore::records::RecordError> for Error {
    fn from(e: fmstore::records::RecordError) -> Self {
        Error::Record(e)
    }
}

impl From<ear::EarError> for Error {
    fn from(e: ear::EarError) -> Self {
        use ear::EarError as E;
        match e {
            E::WrongPassphrase => Error::EncryptionPassword,
            E::NotEncrypted => Error::NotFmp12,
            E::Damaged { page } => Error::Sector {
                id: page,
                source: Box::new(Error::Security(
                    "damaged encrypted page (integrity check failed)".into(),
                )),
            },
            e => Error::Security(e.to_string()),
        }
    }
}

/// A new encryption (SEC-03 §2.6) for `password` in full NFD
/// ([`security::nfd`]), with its hint and shared ID.
pub fn new_encryption(
    password: &str,
    hint: &str,
    shared_id: &str,
) -> Result<ear::Encryption, Error> {
    Ok(ear::Encryption::new(
        &security::nfd(password),
        hint,
        shared_id,
    )?)
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Sector<'a> {
    pub id: u32,
    pub deleted: bool,
    pub level: u16,
    pub prev: u32,
    pub next: u32,
    pub payload: &'a [u8],
}

/// The first two path elements of a chunk ([`File::walk_where`]).
type Pair = (u32, Option<u32>);

pub struct File {
    bytes: Vec<u8>,
    /// Decrypted from an encrypted (HBAMe) file: how to encrypt it again
    /// when it is saved ([`File::to_disk`]).
    encryption: Option<ear::Encryption>,
    /// The leaves (in key order) with the first two path elements of
    /// their chunks, read once for [`File::walk_where`].
    tops: std::sync::OnceLock<Vec<(u32, Vec<Pair>)>>,
    /// [`schema::tables`], read once: the bytes never change, and a save
    /// reads the tables several times.
    tables: std::sync::OnceLock<Vec<schema::Table>>,
    /// The tables of the other files this file's occurrences show
    /// ([`File::set_external_tables`]); never written.
    external: std::sync::Arc<Vec<schema::Table>>,
}

impl File {
    /// The tables of this file's FileMaker data sources (SCH-04 §2.5),
    /// their ids made by [`graph::external_id`]: they name the fields of
    /// external occurrences in formulas and relationships. Kept by the
    /// images made from this file.
    pub fn set_external_tables(&mut self, tables: Vec<schema::Table>) {
        self.external = std::sync::Arc::new(tables);
    }

    pub fn external_tables(&self) -> &[schema::Table] {
        &self.external
    }

    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self, Error> {
        Self::from_bytes(fmstore::session::read_path(path)?)
    }

    /// Opens a file protected by encryption at rest (FORMAT.md, "Encryption
    /// at rest") with its encryption password; a plain file opens as usual.
    pub fn open_encrypted(
        path: impl AsRef<std::path::Path>,
        password: &str,
    ) -> Result<Self, Error> {
        Self::from_encrypted_bytes(fmstore::session::read_path(path)?, password)
    }

    /// [`File::from_bytes`] for an encrypted image: decrypts it in memory.
    pub fn from_encrypted_bytes(bytes: Vec<u8>, password: &str) -> Result<Self, Error> {
        if !ear::is_encrypted(&bytes) {
            return Self::from_bytes(bytes);
        }
        let enc = ear::Encryption::open(&bytes, &security::nfd(password))?;
        let mut f = Self::from_bytes(ear::decrypt(&bytes, &enc)?)?;
        f.encryption = Some(enc);
        Ok(f)
    }

    /// Decrypted from an encrypted file.
    pub fn is_encrypted(&self) -> bool {
        self.encryption.is_some()
    }

    /// How the file was encrypted, if it was.
    pub fn encryption(&self) -> Option<&ear::Encryption> {
        self.encryption.as_ref()
    }

    /// Sets (or, with `None`, removes) the encryption [`File::to_disk`]
    /// applies.
    pub fn set_encryption(&mut self, enc: Option<ear::Encryption>) {
        self.encryption = enc;
    }

    /// A new plain image of this file (an edit or a save), keeping its
    /// encryption.
    pub fn replaced(&self, bytes: Vec<u8>) -> Result<Self, Error> {
        let mut f = Self::from_bytes(bytes)?;
        f.encryption = self.encryption.clone();
        f.external = self.external.clone();
        Ok(f)
    }

    /// [`File::from_bytes`] for an image of this file with records,
    /// globals or containers written since: its [`schema::tables`] are
    /// this file's, not read again. Those writes never touch the field
    /// catalogs `[T].[3]` (names, next serial values, lookups …), except
    /// an index dropped for a value with no key, which clears the index
    /// flags of the field's definition (REC-03b §2.2): the definitions of
    /// indexed fields are read again from `bytes` (one lookup each).
    pub fn with_records(&self, bytes: Vec<u8>) -> Result<Self, Error> {
        let f = Self::from_bytes(bytes)?;
        let Some(tables) = self.tables.get() else {
            return Ok(f);
        };
        let mut tables = tables.clone();
        for t in &mut tables {
            let tp = save::path_elem(t.id);
            for (id, field) in &mut t.fields {
                if !field.store_options().indexed() && field.indexing() == schema::Indexing::None {
                    continue;
                }
                let at = [tp.clone(), vec![3], vec![5], save::path_elem(*id)];
                match fmstore::tree::lookup(&f.bytes, &at, &[2]) {
                    Ok(Some(v)) => {
                        field.options = fmstore::fields::Definition::parse(&v)
                            .map(|d| d.0.to_vec())
                            .unwrap_or_default();
                    }
                    // Not found where expected: read the tables afresh.
                    _ => return Ok(f),
                }
            }
        }
        let _ = f.tables.set(tables);
        Ok(f)
    }

    /// [`File::replaced`] for an image with this file's schema (records or
    /// their index entries left out): its [`schema::tables`] are carried as
    /// [`File::with_records`] carries them, not read again.
    pub fn same_schema(&self, bytes: Vec<u8>) -> Result<Self, Error> {
        let mut f = self.with_records(bytes)?;
        f.encryption = self.encryption.clone();
        f.external = self.external.clone();
        Ok(f)
    }

    /// The bytes to write for a plain image saved from this file:
    /// encrypted again when this file was ([`ear::encrypt`]), else as is.
    pub fn to_disk(&self, plain: Vec<u8>) -> Result<Vec<u8>, Error> {
        match &self.encryption {
            Some(e) => Ok(ear::encrypt(&plain, e)?),
            None => Ok(plain),
        }
    }

    /// Opens an image with FileMaker's opening checks (STO-01 §2.3,
    /// `fmstore::header::Header::open`). Bytes after the last full page
    /// are ignored (M07), and page 1's last-page field is not used (M10).
    pub fn from_bytes(mut bytes: Vec<u8>) -> Result<Self, Error> {
        use fmstore::header::{Header, SIGNATURE};
        if bytes
            .get(..SIGNATURE.len())
            .is_some_and(|h| h[..15] == SIGNATURE[..15] && h[15..] == *b"HBAMe")
        {
            return Err(Error::Encrypted);
        }
        Header::open(&bytes).map_err(Error::Header)?;
        // STO-D3 R2: a file of an older or a later format is not read.
        fmstore::header::check_format(&bytes).map_err(Error::Header)?;
        bytes.truncate(fmstore::pages::page_count(&bytes) * SECTOR);
        Ok(File {
            bytes,
            encryption: None,
            tops: std::sync::OnceLock::new(),
            tables: std::sync::OnceLock::new(),
            external: Default::default(),
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// File offset of a slice borrowed from this file (e.g. a chunk value).
    pub fn offset_of(&self, part: &[u8]) -> usize {
        part.as_ptr() as usize - self.bytes.as_ptr() as usize
    }

    /// Name of the creating application, e.g. "Pro 12.0".
    pub fn creator(&self) -> String {
        let n = self.bytes[541] as usize;
        String::from_utf8_lossy(&self.bytes[542..542 + n]).into_owned()
    }

    pub fn sector_count(&self) -> u32 {
        (self.bytes.len() / SECTOR) as u32 - 1
    }

    /// Body sector `id` (1-based; sector 0 is the file header), read
    /// through `fmstore::pages` (STO-02). `prev` / `next` are the links at
    /// header offsets 4 and 8 (`fmstore`'s next / previous). A sector
    /// outside the file reads as an empty, deleted one.
    pub fn sector(&self, id: u32) -> Sector<'_> {
        let empty = Sector {
            id,
            deleted: true,
            level: 0,
            prev: 0,
            next: 0,
            payload: &[],
        };
        fmstore::pages::Page::at(&self.bytes, id).map_or(empty, |p| Sector {
            id,
            deleted: p.bytes()[0] != 0,
            level: p.kind(),
            prev: p.next(),
            next: p.previous(),
            payload: p.data(),
        })
    }

    /// Leaf sectors in ascending key order, as the index names them
    /// (`fmstore::tree::leaf_starts`), each once: FileMaker opens a file
    /// whose links are wrong (STO-02 §2.5), and they are not followed. When
    /// the index cannot be read, the leaf chain walked from its other end.
    pub fn leaves(&self) -> Vec<Sector<'_>> {
        use fmstore::pages::{KIND_LEAF, chain};
        let pages: Vec<u32> = match fmstore::tree::leaf_starts(&self.bytes) {
            Ok(leaves) => {
                let mut seen = std::collections::HashSet::new();
                let ids = leaves.into_iter().map(|(_, p)| p);
                ids.filter(|p| seen.insert(*p)).collect()
            }
            Err(_) => {
                let mut up: Vec<u32> = chain(&self.bytes, KIND_LEAF).map(|p| p.number()).collect();
                up.reverse();
                up
            }
        };
        pages.into_iter().map(|p| self.sector(p)).collect()
    }

    /// Leaf sectors in use (not deleted) that [`File::leaves`] does not
    /// reach: every reader (and a rewrite from [`File::leaves`]) misses
    /// their data. FileMaker's own files have none (the 66 templates and
    /// `vis.fmp12`). An extra page full of zeros holds nothing (STO-01
    /// C10) and does not count.
    pub fn unreached_leaves(&self) -> usize {
        let reached: std::collections::BTreeSet<u32> = self.leaves().iter().map(|s| s.id).collect();
        (2..=self.sector_count())
            .filter(|id| !reached.contains(id))
            .filter_map(|id| fmstore::pages::Page::at(&self.bytes, id))
            .filter(fmstore::pages::Page::lost_leaf)
            .count()
    }

    /// The data of leaf `id`, checked as it is used (STO-02 §2.5,
    /// `fmstore::pages::Page::read`): a zeroed page, a wrong free-byte
    /// count or a page of another kind is an error, never less data.
    pub(crate) fn leaf_data(&self, id: u32) -> Result<&[u8], Error> {
        use fmstore::pages::{KIND_LEAF, Page};
        use fmstore::stream::FileError;
        let p = Page::read(&self.bytes, id).map_err(FileError::from)?;
        if p.kind() != KIND_LEAF {
            return Err(Error::Store(FileError::Level {
                page: id,
                kind: p.kind(),
                expected: KIND_LEAF,
            }));
        }
        Ok(p.data())
    }

    /// Calls `f(path, chunk)` for every non-path chunk of every leaf.
    pub fn walk<'a>(&'a self, f: impl FnMut(&[&'a [u8]], &Chunk<'a>)) -> Result<(), Error> {
        self.walk_leaves(self.leaves().iter().map(|s| s.id), f)
    }

    /// [`File::walk`] over the leaves holding chunks under the top-level
    /// node `t` (a table's `[T]`): the same chunks of that node.
    pub fn walk_table<'a>(
        &'a self,
        t: u32,
        f: impl FnMut(&[&'a [u8]], &Chunk<'a>),
    ) -> Result<(), Error> {
        self.walk_where(|a, _| a == t, f)
    }

    /// [`File::walk`] over the leaves holding a chunk whose path starts
    /// with elements (a, b) such that `under(a, b)` (as [`path_int`]s;
    /// `b` is `None` for a chunk right under `[a]`, `a` is `u32::MAX` for
    /// a chunk outside any node), in the same order. Each leaf restarts
    /// its path, so these leaves hold every such chunk: a reader of some
    /// nodes gets what [`File::walk`] gives it without parsing the rest
    /// of a large file (its records) again. The leaves are sorted out
    /// once, on the first call.
    pub fn walk_where<'a>(
        &'a self,
        under: impl Fn(u32, Option<u32>) -> bool,
        f: impl FnMut(&[&'a [u8]], &Chunk<'a>),
    ) -> Result<(), Error> {
        let leaves = self.leaves_where(under)?;
        self.walk_leaves(leaves, f)
    }

    /// The leaves [`File::walk_where`] walks, in key order (a pushed
    /// node `[a]` counts as (a, `None`) too, empty or not).
    pub fn leaves_where(
        &self,
        under: impl Fn(u32, Option<u32>) -> bool,
    ) -> Result<Vec<u32>, Error> {
        let tops = match self.tops.get() {
            Some(tops) => tops,
            None => {
                // The first key of each leaf, from the index (STO-03b
                // §2.3): a leaf between two keys under the same (a, b)
                // holds only chunks under it (every key between two keys
                // sharing a prefix shares it), so it is not read.
                let firsts: std::collections::HashMap<u32, Vec<Vec<u8>>> =
                    fmstore::tree::leaf_starts(&self.bytes)
                        .map(|l| l.into_iter().map(|(s, p)| (p, s.key().to_vec())).collect())
                        .unwrap_or_default();
                let under = |id: u32| firsts.get(&id).filter(|k| k.len() >= 3).map(|k| &k[..2]);
                let leaves = self.leaves();
                let mut tops = Vec::new();
                for (i, s) in leaves.iter().enumerate() {
                    let next = leaves.get(i + 1).and_then(|n| under(n.id));
                    if let Some(ab) = under(s.id).filter(|ab| Some(*ab) == next) {
                        let a = path_int(&ab[0]).unwrap_or(u32::MAX);
                        let b = path_int(&ab[1]).unwrap_or(u32::MAX);
                        tops.push((s.id, vec![(a, None), (a, Some(b))]));
                        continue;
                    }
                    let mut pairs: Vec<Pair> = Vec::new();
                    let mut path: Vec<u32> = Vec::new();
                    for c in &self.chunks(s.id)? {
                        let pair = match c {
                            Chunk::Push(p) => {
                                path.push(path_int(p).unwrap_or(u32::MAX));
                                match path[..] {
                                    [a] => (a, None),
                                    [a, b] => (a, Some(b)),
                                    _ => continue,
                                }
                            }
                            Chunk::Pop => {
                                path.pop();
                                continue;
                            }
                            _ => match path[..] {
                                [] => (u32::MAX, None),
                                [a] => (a, None),
                                _ => continue,
                            },
                        };
                        if !pairs.contains(&pair) {
                            pairs.push(pair);
                        }
                    }
                    tops.push((s.id, pairs));
                }
                self.tops.get_or_init(|| tops)
            }
        };
        Ok(tops
            .iter()
            .filter(|(_, pairs)| pairs.iter().any(|(a, b)| under(*a, *b)))
            .map(|(id, _)| *id)
            .collect())
    }

    /// A file of the leaves [`File::leaves_where`] gives (and the small
    /// `[2]`'s, so that it is never empty), rebuilt by [`write::build`]:
    /// for `fmstore`'s readers of a few nodes, which read every item of
    /// the image they are given.
    /// A file whose leaves cannot all be read here (`fmstore` may read
    /// more of a damaged file), or with nothing of these nodes: the whole
    /// file, as the readers had it before.
    pub fn subset(&self, under: impl Fn(u32, Option<u32>) -> bool) -> Result<File, Error> {
        let whole = || File::from_bytes(self.bytes.clone());
        match write::entries_where(self, |a, b| a == 2 || under(a, b)) {
            Ok(entries) if !entries.is_empty() => write::build(&self.bytes[..SECTOR], &entries)
                .and_then(File::from_bytes)
                .or_else(|_| whole()),
            _ => whole(),
        }
    }

    /// The chunks of leaf `id`.
    fn chunks(&self, id: u32) -> Result<Vec<Chunk<'_>>, Error> {
        chunk::parse(self.leaf_data(id)?).map_err(|e| Error::Sector {
            id,
            source: Box::new(e),
        })
    }

    fn walk_leaves<'a>(
        &'a self,
        leaves: impl IntoIterator<Item = u32>,
        mut f: impl FnMut(&[&'a [u8]], &Chunk<'a>),
    ) -> Result<(), Error> {
        let mut path: Vec<&[u8]> = Vec::new();
        for id in leaves {
            let chunks = self.chunks(id)?;
            // Each sector restarts its path from scratch.
            path.clear();
            for c in &chunks {
                match c {
                    Chunk::Push(p) => path.push(p),
                    Chunk::Pop => {
                        path.pop();
                    }
                    _ => f(&path, c),
                }
            }
        }
        Ok(())
    }
}

/// A FileMaker string: XOR, then SCSU (`fmstore::text::decode_text`,
/// STO-04 §2.3). Bytes that are no valid SCSU read as U+FFFD.
pub fn text(data: &[u8]) -> String {
    fmstore::text::decode_text(data).unwrap_or_else(|_| "\u{FFFD}".into())
}

/// fmp12's id of an `fmstore` key number: the [`path_int`] of the same
/// key (they differ for 3-byte keys, e.g. occurrences `D0 hi lo`).
pub(crate) fn store_id(n: u32) -> u32 {
    fmstore::tables::key_number(n)
        .and_then(|k| path_int(&k))
        .unwrap_or(n)
}

/// Path as integers, `None` for any non-integer element.
pub fn int_path(path: &[&[u8]]) -> Option<Vec<u32>> {
    path.iter().map(|p| path_int(p)).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// `with_records` carries the tables, with the definitions of indexed
    /// fields read again (an index dropped on save clears their flags).
    #[test]
    fn with_records_rereads_index_flags() {
        use schema::{DataType, Indexing};
        use schema_edit::{Editor, FieldSpec};
        let blank = File::from_bytes(schema_edit::new_file("T").unwrap()).unwrap();
        let mut ed = Editor::open(&blank).unwrap();
        let t = ed.table_id("T").unwrap();
        let mut spec = FieldSpec::new("K", DataType::Text);
        spec.storage.indexing = Indexing::All;
        // OK writes `0C` (SCH-03 §2.2): there from the start here.
        spec.auto_enter.serial = Some("1".into());
        let k = ed.add_field(t, &spec).unwrap();
        let a = File::from_bytes(ed.finish().unwrap()).unwrap();
        schema::tables(&a).unwrap();
        // The same file with the field's index flags cleared.
        let mut ed = Editor::open(&a).unwrap();
        spec.storage.indexing = Indexing::None;
        ed.set_field(t, k, &spec).unwrap();
        let b = ed.finish().unwrap();
        let fresh = schema::tables(&File::from_bytes(b.clone()).unwrap()).unwrap();
        let carried = a.with_records(b.clone()).unwrap();
        assert!(carried.tables.get().is_some(), "cache dropped");
        assert_eq!(schema::tables(&carried).unwrap(), fresh);
        let same = a.same_schema(b).unwrap();
        assert!(same.tables.get().is_some(), "cache dropped");
        assert_eq!(schema::tables(&same).unwrap(), fresh);
        assert_eq!(fresh[0].fields[&k].indexing(), Indexing::None);
    }

    /// STO-02 §2.5, K02, K04: links cut or leading elsewhere hide nothing,
    /// and a page the index names that cannot be used is an error (K10,
    /// K17), never a file with less in it.
    #[test]
    fn the_index_not_the_links_names_the_leaves() {
        let bytes = schema_edit::new_file("T").unwrap();
        let f = File::from_bytes(bytes.clone()).unwrap();
        let all = write::entries(&f).unwrap();
        let leaves: Vec<u32> = f.leaves().iter().map(|s| s.id).collect();
        assert!(leaves.len() > 3, "{leaves:?}");
        let at = |i: usize| leaves[i] as usize * SECTOR;
        for to in [0, 999, leaves[3]] {
            let mut cut = bytes.clone();
            cut[at(1) + 8..at(1) + 12].copy_from_slice(&to.to_be_bytes());
            let f = File::from_bytes(cut).unwrap();
            assert_eq!(f.unreached_leaves(), 0);
            assert!(write::entries_to_rewrite(&f).unwrap() == all, "{to}");
            let read = |b: &[u8]| fmstore::tree::scan_items(b).unwrap();
            assert!(read(f.bytes()) == read(&bytes), "{to}");
        }
        let mut zeroed = bytes.clone();
        zeroed[at(1)..at(1) + SECTOR].fill(0);
        let mut free = bytes;
        free[at(1) + 14..at(1) + 16].copy_from_slice(&4076u16.to_be_bytes());
        for bad in [zeroed, free] {
            let f = File::from_bytes(bad).unwrap();
            assert!(write::entries(&f).is_err() && schema_edit::Editor::open(&f).is_err());
            let e = f.walk(|_, _| {}).unwrap_err();
            assert!(e.to_string().ends_with("damaged; use Recover"), "{e}");
            assert!(
                e.alert("a.fmp12").unwrap().starts_with(
                    "\u{201C}a.fmp12\u{201D} ne peut être ouvert car il est endommagé."
                )
            );
        }
    }

    /// STO-01 C10: a page of zeros added at the end holds nothing; the
    /// file is still rewritten.
    #[test]
    fn an_extra_zero_page_refuses_no_edit() {
        let mut bytes = schema_edit::new_file("T").unwrap();
        bytes.resize(bytes.len() + SECTOR, 0);
        let f = File::from_bytes(bytes).unwrap();
        let mut ed = schema_edit::Editor::open(&f).unwrap();
        ed.add_table("U").unwrap();
        let f = File::from_bytes(ed.finish().unwrap()).unwrap();
        assert_eq!(schema::tables(&f).unwrap().len(), 2);
        assert!(fmstore::recover::check(f.bytes()).ok());
    }

    /// STO-03a: an item `00 00` (an Omit request) that ends a page is read
    /// and rewritten as one.
    #[test]
    fn an_empty_key_zero_ends_a_page() {
        use fmstore::tree::{ItemKey, build_items, leaf_items, leaf_starts};
        let k = |p: &[&[u8]]| p.iter().map(|k| k.to_vec()).collect::<Vec<_>>();
        let bytes = schema_edit::new_file("T").unwrap();
        let node = k(&[&[17], &[5], &[1], &[6], &[6], &[1]]);
        let full = |s: u8| [&node[..], &[vec![s]]].concat();
        let mut items = fmstore::tree::scan_items(&bytes).unwrap();
        items.push((ItemKey::marker(node.clone()), vec![]));
        items.push((ItemKey::value(full(0)), vec![]));
        items.push((ItemKey::value(full(1)), vec![7; 4000]));
        items.sort();
        items.dedup();
        fmstore::tree::declare_nodes(&mut items);
        let h = fmstore::header::Header::parse(&bytes).unwrap();
        let b = build_items(h, &items, Default::default()).unwrap();
        // The next item does not fit: the page ends in `80 00 00`.
        let ends = leaf_starts(&b).unwrap().iter().any(|(_, p)| {
            let p = fmstore::pages::Page::at(&b, *p).unwrap();
            let last = leaf_items(&p).unwrap().pop().unwrap();
            last.0 == ItemKey::value(full(0)) && p.data().ends_with(&[0x80, 0, 0])
        });
        assert!(ends);
        let f = File::from_bytes(b).unwrap();
        let has = |f: &File| {
            let mut n = 0;
            f.walk(|p, c| n += usize::from(*p == node[..] && *c == Chunk::Data(&[0])))
                .unwrap();
            n
        };
        assert_eq!(has(&f), 1);
        let es = write::entries_to_rewrite(&f).unwrap();
        let again = write::build(&f.bytes()[..SECTOR], &es).unwrap();
        assert_eq!(has(&File::from_bytes(again).unwrap()), 1);
    }

    /// Leaves with data that the index does not name are not dropped by a
    /// rewrite.
    #[test]
    fn unreached_leaves_found() {
        let bytes = schema_edit::new_file("T").unwrap();
        let f = File::from_bytes(bytes.clone()).unwrap();
        assert_eq!(f.unreached_leaves(), 0);
        let leaves: Vec<u32> = f.leaves().iter().map(|s| s.id).collect();
        assert!(leaves.len() > 1, "{leaves:?}");
        // A copy of a leaf at the end, in no index.
        let at = leaves[1] as usize * SECTOR;
        let more = [&bytes[..], &bytes[at..at + SECTOR]].concat();
        let f = File::from_bytes(more).unwrap();
        assert_eq!(f.unreached_leaves(), 1);
        // No rewrite then: it would drop them.
        assert!(matches!(
            write::entries_to_rewrite(&f),
            Err(Error::Unreached(_))
        ));
        assert!(write::entries(&f).is_ok());
        assert!(schema_edit::Editor::open(&f).is_err());
    }
}
