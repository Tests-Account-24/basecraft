//! Container data (FORMAT.md §13, "Containers"). A container field's value
//! in a record is text: a reference to the table's container store or the
//! path of a file stored by reference, read and written by the clean
//! `fmstore::containers::Value` (REC-08 §2.2).
//!
//! REC-08 (`fmstore::containers`) gives the stream forms used here: `FNAM`,
//! `SIZE`, `FILE` / `PNGf`, `REMO` and the remote stream of open storage,
//! the directory (key 2) and MD5. What stays here, outside the spec:
//! JPEG / GIF pictures and `DPI_`, secure storage, key 4 as FileMaker
//! writes it ([`Stored::hash`]), the layout picture store `[31]`, and the
//! batch writer [`save_containers`] (recounts uses from the records).
//!
//! The store `[T].[31]` keeps each distinct content once:
//! `[T].[31].[5].[id]` holds the streams (`FNAM` name, `PNGf`/`JPEG`/
//! `GIFf`/`FILE`… data, `SIZE`, `DPI_`), their directory (key 2), the MD5
//! of the streams (key 4) and the number of record values using it
//! (key 18); `[T].[31].[1]` is the catalog header (last id, count, id set,
//! MD5 index).
//!
//! A field may store its files outside the database, in a folder next to
//! it ([`Storage`]): the store then keeps a reference (`REMO` and the data
//! stream, [`External`]) and the file lies at
//! `<database folder>/<base directory>/<REMO folder>/<file name>`. Secure
//! storage (SEC-04) encrypts the files: `fmstore::containers`
//! ([`Stored::decrypt_secure`], [`Stored::new_secure`]).

use std::collections::BTreeMap;

use fmstore::containers::{self as rec08, FILE, FNAM, REMO, encode_fnam, md5};

use crate::save::key_int;
use crate::{Chunk, Error, File, path_int};

/// Streams FileMaker stores next to the data, not the data itself.
/// (`FORK`: 8 bytes next to pictures pasted on layouts, not decoded.)
const META: [&[u8; 4]; 6] = [b"FNAM", b"SIZE", b"DPI_", b"REMO", b"ENCR", b"FORK"];

/// The external storage of `file` (base directory `base`) as text, one
/// line per container kept outside: table, store id, name, `REMO` flags,
/// the path of its file under `base` (secure files at
/// [`Stored::secure_path`]) and the MD5 of its content, decrypted
/// (`missing` when not found). Keys are left out: they are random.
/// Compares FMDeveloperTool's encrypted copies with BaseCraft's
/// (`examples/storedump.rs`, tests).
pub fn describe_external(file: &File, base: &std::path::Path) -> Result<Vec<String>, Error> {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let mut out = Vec::new();
    for t in crate::schema::tables(file)? {
        for f in t.fields.values() {
            if let Some(st) = f.external_storage() {
                out.push(format!("{} field {} {st:?}", t.id, f.name));
            }
        }
        for (id, s) in read(file, t.id)? {
            let Some(x) = s.external() else { continue };
            let flags = s.streams.get(b"REMO").and_then(|r| r.first()).copied();
            let (path, data) = match x.path() {
                Some(p) => (Some(base.join(&p)), std::fs::read(base.join(&p)).ok()),
                None => {
                    let p = s.secure_path().map(|p| base.join(p));
                    let d = p.as_ref().and_then(|p| std::fs::read(p).ok());
                    (p, d.and_then(|b| s.decrypt_secure(&b)))
                }
            };
            let rel = path
                .as_ref()
                .and_then(|p| p.strip_prefix(base).ok())
                .map(|p| p.to_string_lossy().replace('\\', "/"));
            out.push(format!(
                "{} {id} {} flags={} {} {}",
                t.id,
                s.name,
                flags.unwrap_or(0),
                rel.as_deref().unwrap_or("missing"),
                data.map_or("missing".into(), |d| hex(&md5(&d)))
            ));
        }
    }
    Ok(out)
}

/// How a container field stores its data outside the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    /// Encrypted, in folders named by an MD5 id: `Secure/52/97/
    /// ABAB0061/B4723A60/0D3C544B/E855_130` (`<n>/<28 hex>/<4 hex>_<table>`
    /// with fewer folders).
    Secure { fewer_folders: bool },
    /// The file as it is, in a folder given by a calculation
    /// (`"Table/Field/"` by default).
    Open,
}

/// Where a container stored outside the file lies (FORMAT.md §13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct External {
    pub storage: Storage,
    /// Identifier of its base folder (CNT-D1 R6).
    pub base: u32,
    /// Folder under the base directory (open storage), `Table/Field/`.
    pub dir: String,
    /// File name (open storage), or `_<table>` (secure storage).
    pub file: String,
    pub size: u64,
    /// MD5 of the file (open storage) or of the encrypted file (secure).
    pub md5: [u8; 16],
}

impl External {
    /// Path of an open-storage file relative to the base directory.
    pub fn path(&self) -> Option<String> {
        (self.storage == Storage::Open).then(|| format!("{}{}", self.dir, self.file))
    }
}

/// One stored container: its name and streams.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stored {
    /// `image` for pictures FileMaker shows, `file` for other files.
    pub kind: String,
    pub name: String,
    /// Streams by tag, `FNAM` included (sorted by tag, as stored).
    pub streams: BTreeMap<[u8; 4], Vec<u8>>,
    /// Number of record values using it (key 18), as read from the file.
    pub uses: u32,
    /// The file of a container stored outside the database, once read
    /// from its folder (or given when it was inserted).
    pub external_data: Option<Vec<u8>>,
    /// The files of its other outside streams, the previews of a PDF, a
    /// TIFF… (CNT-D2 R4), by their key, once read.
    pub external_previews: BTreeMap<[u8; 4], Vec<u8>>,
    /// Key 4 as read from the file (REC-08 §2.3): names a secure file's
    /// folder (SEC-04 §2.3) before its content is known.
    pub uid: Option<[u8; 16]>,
}

impl Stored {
    /// A new container from a file's bytes, as Insert File / Insert
    /// Picture or `Base64Decode` store it: PNG, JPEG and GIF data become
    /// pictures (with their pixel size and resolution), anything else a
    /// file.
    pub fn new(name: &str, data: Vec<u8>) -> Stored {
        Stored::build(name, data, None)
    }
    /// The content (CNT-D2 R5, [`Stored::tag`]), never its preview.
    pub fn data(&self) -> &[u8] {
        if self.streams.contains_key(b"REMO") {
            return self.external_data.as_deref().unwrap_or(&[]);
        }
        let data = self.tag().and_then(|t| self.streams.get(&t));
        data.map_or(&[], Vec::as_slice)
    }

    /// The preview kept with a content that may not be drawn itself (a PDF,
    /// a TIFF…, CNT-D2 R4); empty without one.
    pub fn preview(&self) -> &[u8] {
        let key = rec08::preview_key(&self.streams).filter(|_| !self.data().is_empty());
        let preview = key.and_then(|k| match rec08::is_outside(&self.streams, k) {
            true => self.external_previews.get(&k),
            false => self.streams.get(&k),
        });
        preview.map_or(&[], Vec::as_slice)
    }

    /// What to draw: the preview if there is one, else the content.
    pub fn picture(&self) -> &[u8] {
        match self.preview() {
            [] => self.data(),
            p => p,
        }
    }

    /// This container with the JPEG that shows its picture, a HEIC or a TIFF
    /// (`fmstore::containers::add_preview`); any other as it is.
    pub fn with_preview(mut self, jpeg: &[u8]) -> Stored {
        let data = self.data().to_vec();
        if rec08::add_preview(&mut self.streams, &self.name, &data, jpeg).is_some() {
            self.kind = "image".into();
        }
        self
    }

    /// The files of open storage other than the content's: its previews
    /// kept outside, by stream key (CNT-D2 R4, 🔸 never observed).
    pub fn outside_previews(&self) -> Vec<([u8; 4], External)> {
        let content = self.tag();
        let remo = self.streams.get(&REMO);
        let Some((base, dir)) = remo.and_then(|r| rec08::parse_remo(r)) else {
            return Vec::new();
        };
        if self.is_secure() {
            return Vec::new();
        }
        let others = self
            .streams
            .iter()
            .filter(|(k, _)| Some(**k) != content && rec08::is_outside(&self.streams, **k));
        others
            .filter_map(|(k, v)| {
                let (size, md5, file) = rec08::parse_remote(v)?;
                let x = External {
                    storage: Storage::Open,
                    base,
                    dir: dir.clone(),
                    file,
                    size,
                    md5,
                };
                Some((*k, x))
            })
            .collect()
    }

    fn is_secure(&self) -> bool {
        let flags = self.streams.get(&REMO).and_then(|r| r.first());
        flags.is_some_and(|f| f & (rec08::SECURE | rec08::SECURE_AT_REST) != 0)
    }

    /// A new container of a field with open external storage: the file
    /// goes to `dir` (under the base directory, `Table/Field/`) as
    /// `file_name`; the store keeps a reference (REC-08 §2.3): `REMO` and
    /// the data stream with its tag's case swapped (`pngF`, `file`; `jpeg`,
    /// `gifF` outside the spec) = size, MD5, file name.
    pub fn new_open(name: &str, file_name: &str, dir: &str, data: Vec<u8>) -> Stored {
        Stored::build(name, data, Some((dir, file_name)))
    }

    /// The streams of REC-08 §2.3 from `fmstore::containers::streams_of`:
    /// PNG, JPEG and GIF pictures with `SIZE` and, when the file states
    /// one, `DPI_`; other files; external under (folder, name on disk),
    /// which differs from `name` after a clash (`p_1.png`, v1.3 §2.5).
    fn build(name: &str, data: Vec<u8>, external: Option<(&str, &str)>) -> Stored {
        let kind = if rec08::image_info(&data).is_some() {
            "image"
        } else {
            "file"
        };
        // ponytail: a name `FNAM` cannot hold keeps the bytes alone.
        let streams = rec08::streams_of(name, &data, external)
            .unwrap_or_else(|| BTreeMap::from([(FILE, data.clone())]));
        Stored {
            kind: kind.into(),
            name: name.into(),
            streams,
            external_data: external.map(|_| data),
            ..Default::default()
        }
    }

    /// A new container of a field with secure external storage (SEC-04
    /// §2.6, `fmstore::containers::make_secure`): `REMO` = the flags (1,
    /// 2 in a file with encryption at rest, + 8 with fewer folders) and 7
    /// zero bytes; `ENCR` = a fresh random 32-byte key; the data stream =
    /// u64 LE size, the MD5 of the encrypted file, `_<table>` and `00`.
    /// `None` without a random source.
    pub fn new_secure(
        name: &str,
        table: u32,
        fewer_folders: bool,
        at_rest: bool,
        data: Vec<u8>,
    ) -> Option<Stored> {
        Stored::new_open(name, "", "", data).into_secure(table, fewer_folders, at_rest)
    }

    /// This container (its file read: [`Stored::external_data`]) moved
    /// into secure storage with a fresh key: what FileMaker Server 26's
    /// FMDeveloperTool `--enableEncryption` does to open storage and to
    /// secure storage of a plain file (`REMO` flag 1 → 2), and
    /// `--removeEncryption` to secure storage (2 → 1). The other streams
    /// stay; the file then lies at a new [`Stored::secure_path`].
    pub fn into_secure(mut self, table: u32, fewer_folders: bool, at_rest: bool) -> Option<Stored> {
        use rec08::{FEWER_FOLDERS, SECURE, SECURE_AT_REST};
        // 🔸 The secure form of a content with a preview or `MAIN` is in no
        // spec: not written, the caller says so.
        if !self.is_secure()
            && (self.streams.contains_key(b"MAIN") || rec08::preview_key(&self.streams).is_some())
        {
            return None;
        }
        let data = self.external_data.clone()?;
        // 10 (fewer folders, encryption at rest) seen in --enableEncryption output.
        let flags = if at_rest { SECURE_AT_REST } else { SECURE }
            | if fewer_folders { FEWER_FOLDERS } else { 0 };
        // Back to the embedded form, then SEC-04's streams.
        let tag = self.tag()?;
        self.streams.remove(&tag);
        self.streams.remove(&rec08::ENCR);
        let remo = self.streams.remove(&REMO);
        let embedded = match remo {
            Some(_) => rec08::swap_case(tag),
            None => tag,
        };
        self.streams.insert(embedded, data.clone());
        rec08::make_secure(
            &mut self.streams,
            &data,
            flags,
            &rec08::secure_suffix(table),
        )?;
        // It stays in its base folder.
        if let (Some(old), Some(new)) = (remo, self.streams.get_mut(&REMO)) {
            new[4..8].copy_from_slice(&rec08::remo_base(&old).to_le_bytes());
        }
        self.uid = None;
        Some(self)
    }

    /// The file of a secure-storage container as it lies on disk
    /// (`fmstore::containers::encrypt_secure`), the inverse of
    /// [`Stored::decrypt_secure`].
    pub fn encrypt_secure(&self) -> Option<Vec<u8>> {
        let s = rec08::secure_streams(&self.streams)?;
        rec08::encrypt_secure(&s.key, self.external_data.as_deref()?)
    }

    /// Path of a secure-storage file under the base directory
    /// (`fmstore::containers::secure_path`, SEC-04 §2.3): from key 4 as
    /// read from the file, else as computed from the content.
    pub fn secure_path(&self) -> Option<String> {
        let s = rec08::secure_streams(&self.streams)?;
        let uid = match (&self.external_data, self.uid) {
            (Some(_), _) => self.hash(),
            (None, Some(uid)) => uid,
            (None, None) => return None,
        };
        Some(s.path(&uid))
    }

    /// Where the file lies when it is stored outside the database: the
    /// remote stream read by `fmstore::containers::parse_remote`, the
    /// folder of open storage by `parse_remo` (REC-08 §2.3). Secure
    /// storage (`REMO` flags, not in the spec) has no folder.
    pub fn external(&self) -> Option<External> {
        let remo = self.streams.get(&REMO)?;
        let flags = *remo.first()?;
        // 1: secure, 2: secure in a file with encryption at rest.
        let (storage, dir) = if flags & (rec08::SECURE | rec08::SECURE_AT_REST) != 0 {
            let fewer_folders = flags & rec08::FEWER_FOLDERS != 0;
            (Storage::Secure { fewer_folders }, String::new())
        } else {
            (Storage::Open, rec08::parse_remo(remo)?.1)
        };
        let (size, md5, file) = rec08::parse_remote(self.streams.get(&self.tag()?)?)?;
        Some(External {
            storage,
            base: rec08::remo_base(remo),
            dir,
            file,
            size,
            md5,
        })
    }

    /// The file of a container in secure storage, from its encrypted bytes
    /// (`fmstore::containers::decrypt_secure`, SEC-04 §2.4): the plain size
    /// stated in the store. `None` for another store.
    pub fn decrypt_secure(&self, file: &[u8]) -> Option<Vec<u8>> {
        let s = rec08::secure_streams(&self.streams)?;
        rec08::decrypt_secure(&s.key, file, s.size)
    }

    /// Tag of the content stream (`PNGf`, `JPEG`, `FILE`…) as it is stored
    /// (CNT-D2 R5); in secure storage the first that is not metadata.
    pub fn tag(&self) -> Option<[u8; 4]> {
        if !self.is_secure() {
            return rec08::content_key(&self.streams);
        }
        self.streams.keys().find(|t| !META.contains(t)).copied()
    }

    /// Key 4, `fmstore::containers::entry_md5` (REC-08 v1.3 §2.3): the
    /// MD5 of every stream's tag and bytes in tag order, an external
    /// file's stream counted in its embedded form. The key of secure
    /// storage (`ENCR`, outside the spec) does not count; without the
    /// file's bytes the streams count as stored.
    pub fn hash(&self) -> [u8; 16] {
        let mut streams = self.streams.clone();
        streams.remove(b"ENCR");
        match &self.external_data {
            Some(data) if self.external_previews.is_empty() => rec08::entry_md5(&streams, data),
            Some(data) => {
                let previews = self.external_previews.iter();
                let content = self.tag().map(|t| (t, data));
                let files = previews.map(|(t, d)| (*t, d)).chain(content);
                let files = files.map(|(t, d)| (t, d.as_slice())).collect();
                rec08::entry_md5_of(&streams, &files)
            }
            None => md5(&streams
                .iter()
                .flat_map(|(t, d)| [t.as_slice(), d].concat())
                .collect::<Vec<u8>>()),
        }
    }

    /// Key 2, the stream directory (REC-08 §2.3).
    pub fn directory(&self) -> Vec<u8> {
        rec08::encode_directory(&self.streams)
    }

    /// Size FileMaker reports as "Internal Size": the streams plus 8 bytes each.
    pub fn internal_size(&self) -> usize {
        self.streams.values().map(|d| d.len() + 8).sum()
    }

    /// Resolution from the `DPI_` stream, 72 without one.
    pub fn dpi(&self) -> u16 {
        self.streams
            .get(b"DPI_")
            .and_then(|d| Some(u16::from_be_bytes([*d.first()?, *d.get(1)?])))
            .unwrap_or(72)
    }
}

/// Every stored container of table `table`, by store id.
pub fn read(file: &File, table: u32) -> Result<BTreeMap<u32, Stored>, Error> {
    read_store(file, Some(table))
}

/// The pictures placed on layouts (graphic objects), stored once for the
/// whole file in `[31].[5].[id]`, laid out like a table's store.
pub fn layout_pictures(file: &File) -> Result<BTreeMap<u32, Stored>, Error> {
    read_store(file, None)
}

fn read_store(file: &File, table: Option<u32>) -> Result<BTreeMap<u32, Stored>, Error> {
    let mut out: BTreeMap<u32, Stored> = BTreeMap::new();
    // Streams over 1000 bytes: [id].[tag] key 1… chunks.
    let visit = |path: &[&[u8]], c: &Chunk| {
        let path = match (table, path) {
            (None, p) => p,
            (Some(t), [tp, rest @ ..]) if tp.len() <= 2 && path_int(tp) == Some(t) => rest,
            _ => return,
        };
        let [store, five, id, rest @ ..] = path else {
            return;
        };
        if path_int(store) != Some(31) || path_int(five) != Some(5) {
            return;
        }
        let Some(id) = key_int(id) else { return };
        let s = out.entry(id).or_default();
        match (rest, c) {
            ([], Chunk::Kv { key: 18, data }) if data.len() == 4 => {
                s.uses = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
            }
            ([], Chunk::Kv { key: 4, data }) => {
                s.uid = <[u8; 16]>::try_from(*data).ok();
            }
            ([], Chunk::KvLong { key, data }) => {
                if let Ok(tag) = <[u8; 4]>::try_from(*key) {
                    s.streams.insert(tag, data.to_vec());
                }
            }
            ([tag], Chunk::Kv { key, data }) if *key >= 1 => {
                if let Ok(tag) = <[u8; 4]>::try_from(*tag) {
                    let e = s.streams.entry(tag).or_default();
                    if *key == 1 {
                        e.clear();
                    }
                    e.extend_from_slice(data);
                }
            }
            // Slices 16 512 and up: a 3-byte key (STO-04 §2.5), with the
            // value behind it in one run when that has a fixed size.
            ([tag], Chunk::KvLong { .. } | Chunk::Data(_)) => {
                let (key, data) = match c {
                    Chunk::KvLong { key, data } => (*key, *data),
                    Chunk::Data(d) => d.split_at_checked(3).unwrap_or_default(),
                    _ => return,
                };
                if key.len() == 3
                    && key[0] >= 0xC0
                    && let Ok(tag) = <[u8; 4]>::try_from(*tag)
                {
                    s.streams.entry(tag).or_default().extend_from_slice(data);
                }
            }
            _ => {}
        }
    };
    match table {
        Some(t) => file.walk_where(|a, b| a == t && b == Some(31), visit)?,
        None => file.walk_where(|a, _| a == 31, visit)?,
    }
    for s in out.values_mut() {
        if let Some((kind, name)) = s.streams.get(&FNAM).and_then(|f| rec08::parse_fnam(f)) {
            (s.kind, s.name) = (kind, name);
        }
    }
    out.retain(|_, s| !s.streams.is_empty());
    Ok(out)
}

/// File name at the end of a reference path (`imagewin:/C:/a/b.jpg` → `b.jpg`).
pub fn ref_name(path: &str) -> &str {
    path.rsplit(['/', '\\', ':']).next().unwrap_or(path)
}

/// Streams longer than this move to a sub-path `[id].[tag]` in chunks.
const INLINE_MAX: usize = 1000;

/// What the record and global values of a table name in its store, whose
/// entries are `store`.
struct Uses<'a> {
    table: &'a crate::schema::Table,
    store: std::collections::BTreeSet<u32>,
    count: BTreeMap<u32, u32>,
    /// Entries a value names in its other reading (`entry_ids`).
    maybe: std::collections::BTreeSet<u32>,
    /// A value names an entry that is not there, or is not understood: it
    /// may be any entry.
    doubt: bool,
}

impl Uses<'_> {
    /// Whether field `f` holds containers, or is not known.
    fn container(&self, f: u32) -> bool {
        let f = self.table.fields.get(&f);
        f.is_none_or(|f| f.data_type() == crate::schema::DataType::Container)
    }

    fn value(&mut self, field: u32, v: &str) {
        let ids = rec08::entry_ids(v);
        let mut ids = ids.into_iter().filter(|id| self.store.contains(id));
        if let Some(id) = ids.next() {
            *self.count.entry(id).or_default() += 1;
            self.maybe.extend(ids);
            return;
        }
        // Any field: one may have held containers before.
        let digits = v.strip_suffix(rec08::MARKER).unwrap_or_default();
        let private = |c: char| ('\u{E000}'..='\u{F8FF}').contains(&c);
        self.doubt |= !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_alphanumeric())
            || v.contains(private) && !v.contains(':') && self.container(field);
    }

    fn record(&mut self, rec: &fmstore::record::Record) {
        for (f, reps) in &rec.fields {
            reps.values().for_each(|v| self.value(u32::from(*f), v));
        }
        // Bytes that did not read as a text.
        let fields = rec.other.keys().filter_map(|k| k.first());
        let mut fields = fields.filter_map(|k| fmstore::record::parse_field_key(k));
        self.doubt |= fields.any(|(f, _)| self.container(u32::from(f)));
    }
}

/// Rebuilds `file`'s container stores so that they hold what its records
/// and global values refer to: containers of `stores` (table id → store id → container) that
/// the file lacks are added, the use counts (key 18) are recounted from
/// the record values, and containers no record uses any more are removed.
/// Containers already in the file keep their bytes, unless `stores` gives
/// other streams for them (a re-keyed copy). None is removed, nor its count
/// lowered, while a value of the table names one that is not there or is
/// not understood ([`Uses`]).
pub fn save_containers(
    file: &File,
    stores: &BTreeMap<u32, BTreeMap<u32, Stored>>,
) -> Result<Vec<u8>, Error> {
    use crate::save::{item_raw_key, kv_raw, len_int, path_elem, spelled};
    use crate::write::{self, Entry};
    let tables = crate::schema::tables(file)?;
    // Read once a table has changed: a large file's entries cost seconds.
    let mut entries = None;
    let mut changed = false;
    for table in &tables {
        let t = table.id;
        let old = read(file, t)?;
        let empty = BTreeMap::new();
        let given = stores.get(&t).unwrap_or(&empty);
        // No container stored nor given: nothing to write, whatever the
        // records hold.
        if old.is_empty() && given.is_empty() {
            continue;
        }
        let new_uses = || Uses {
            table,
            store: old.keys().chain(given.keys()).copied().collect(),
            count: BTreeMap::new(),
            maybe: Default::default(),
            doubt: false,
        };
        let mut found = new_uses();
        for values in crate::schema::records(file, table)?.values() {
            for (k, v) in values {
                found.value(crate::schema::split_rep_key(*k).0, v);
            }
        }
        // A global container's file is in the same store.
        let globals = fmstore::records::read_globals(file.bytes(), t).map_err(Error::Record)?;
        found.record(&globals);
        // One nothing shows goes, unless a repetition the field no longer
        // has still names it: its value stays in the record.
        // ponytail: read on one core, only when a count would go down.
        let fewer = |(id, s): (&u32, &Stored)| found.count.get(id).is_none_or(|n| *n < s.uses);
        if !found.doubt && old.iter().any(fewer) {
            found = new_uses();
            let items = fmstore::records::scan_records(file.bytes(), t).map_err(Error::Record)?;
            for (_, rec) in fmstore::records::group_records(items) {
                found.record(&rec);
            }
            found.record(&globals);
        }
        let (doubt, mut uses) = (found.doubt, found.count);
        for (id, s) in &old {
            if doubt {
                let n = uses.entry(*id).or_default();
                *n = s.uses.max(*n);
            } else if found.maybe.contains(id) {
                uses.entry(*id).or_insert(s.uses);
            }
        }
        // Containers whose streams changed (re-keyed for an encrypted
        // copy, [`Stored::into_secure`]) are written anew under their id.
        let replaced: std::collections::BTreeSet<u32> = given
            .iter()
            .filter(|(id, s)| old.get(id).is_some_and(|o| o.streams != s.streams))
            .map(|(id, _)| *id)
            .collect();
        let live: BTreeMap<u32, &Stored> = uses
            .keys()
            .filter_map(|id| {
                let s = if replaced.contains(id) {
                    given.get(id)
                } else {
                    old.get(id).or_else(|| given.get(id))
                };
                Some((*id, s?))
            })
            .collect();
        let same = replaced.is_empty()
            && live.len() == old.len()
            && live
                .iter()
                .all(|(id, _)| old.get(id).is_some_and(|o| o.uses == uses[id]));
        if same {
            continue;
        }
        changed = true;
        if entries.is_none() {
            entries = Some(write::entries_to_rewrite(file)?);
        }
        let Some(entries) = entries.as_mut() else {
            continue;
        };
        let tp = path_elem(t);
        let at = |rest: &[u32]| -> Vec<Vec<u8>> {
            let mut p = vec![tp.clone(), vec![31]];
            p.extend(spelled(rest));
            p
        };
        let id_of = |e: &Entry| e.path.get(3).and_then(|x| key_int(x));
        let in_store = |e: &Entry| e.path.first() == Some(&tp) && e.path.get(1) == Some(&vec![31]);
        let mut header_uuid = None;
        let mut counter = 0;
        // The last id given, not given again.
        let mut last = live.keys().chain(old.keys()).copied().max().unwrap_or(0);
        // Nodes with no stream, which `old` lacks.
        let mut unread = std::collections::BTreeSet::new();
        entries.retain(|e| {
            if !in_store(e) {
                return true;
            }
            let key = item_raw_key(&e.item).and_then(path_int);
            match e.path.get(2).and_then(|x| path_int(x)) {
                // Header: rewritten below (UUID and counter kept).
                Some(1) if e.path.len() == 3 => {
                    let v = crate::save::entry_kv(e).map(|(_, v)| v);
                    match key {
                        Some(0) => last = last.max(v.map_or(0, |v| last_id(&v))),
                        Some(216) => header_uuid = v,
                        Some(252) => {
                            counter = v.and_then(|v| crate::save::read_len_int(&v)).unwrap_or(0)
                        }
                        _ => {}
                    }
                    !matches!(key, Some(0 | 4 | 216 | 252))
                }
                // Id set and MD5 index: rewritten below.
                Some(1) => !matches!(e.path.get(3).and_then(|x| path_int(x)), Some(7 | 8)),
                // A container: kept while used, its use count rewritten.
                Some(5) => match id_of(e) {
                    Some(id)
                        if old.contains_key(&id)
                            && live.contains_key(&id)
                            && !replaced.contains(&id) =>
                    {
                        !(e.path.len() == 4 && key == Some(18))
                    }
                    Some(id) if doubt && !old.contains_key(&id) && !live.contains_key(&id) => {
                        unread.insert(id);
                        true
                    }
                    Some(_) => false,
                    None => true,
                },
                _ => true,
            }
        });
        for p in [&[][..], &[1], &[1, 6], &[1, 7], &[1, 8], &[5]] {
            let path = at(p);
            if !entries.iter().any(|e| e.path == path && e.item == [0x80]) {
                entries.push(Entry {
                    path,
                    item: vec![0x80],
                });
            }
        }
        let mut add = |path: Vec<Vec<u8>>, item: Vec<u8>| entries.push(Entry { path, item });
        add(at(&[1]), kv_raw(&[0], &crate::save::id_ref(last)));
        let n = live.len() + unread.len();
        add(at(&[1]), kv_raw(&[4], &(n as u32).to_be_bytes()));
        for id in &unread {
            add(at(&[1, 7]), empty_item(&path_elem(*id)));
        }
        let uuid = header_uuid.unwrap_or_else(|| crate::save::fresh_uuid(t as u64));
        add(at(&[1]), kv_raw(&[216], &uuid));
        add(at(&[1]), kv_raw(&[252], &len_int(counter + 1)));
        for (id, s) in &live {
            add(at(&[1, 7]), empty_item(&path_elem(*id)));
            let mut hp = at(&[1, 8]);
            // Key 4 of a file stored outside needs its content, which the
            // store read from the file lacks.
            let h = given
                .get(id)
                .filter(|g| g.external_data.is_some())
                .unwrap_or(s);
            // An entry kept as it is keeps its key 4, content read or not.
            let kept = old.contains_key(id) && !replaced.contains(id);
            let key = s.uid.filter(|_| kept).unwrap_or_else(|| h.hash());
            hp.push(key.to_vec());
            add(hp.clone(), vec![0x80]);
            add(hp, empty_item(&path_elem(*id)));
            let node = at(&[5, *id]);
            add(node.clone(), kv_raw(&[18], &uses[id].to_be_bytes()));
            if kept {
                continue;
            }
            for e in item_entries(&node, *id, s) {
                add(e.path, e.item);
            }
        }
    }
    let Some(mut entries) = entries.filter(|_| changed) else {
        return Ok(file.bytes().to_vec());
    };
    write::sort(&mut entries);
    write::build(&file.bytes()[..crate::SECTOR], &entries)
}

/// A store header's last id: its key behind a length ([`crate::save::id_ref`]),
/// the plain number from 128 on as BaseCraft wrote it up to 0.1.2.
fn last_id(v: &[u8]) -> u32 {
    let plain = || u32::try_from(crate::save::read_len_int(v)?).ok();
    let id = fmstore::tables::parse_id_value(v).or_else(plain);
    id.filter(|id| fmstore::tables::key_number(*id).is_some())
        .unwrap_or(0)
}

/// The node of a new stored file (without its use count): marker,
/// directory (key 2), MD5 (key 4), UUID (key 216) and the streams, inline
/// or in 1000-byte chunks under `[id].[tag]`.
fn item_entries(node: &[Vec<u8>], id: u32, s: &Stored) -> Vec<crate::write::Entry> {
    use crate::save::{kv_raw, path_elem};
    use crate::write::{self, Entry};
    let at = |path: Vec<Vec<u8>>, item: Vec<u8>| Entry { path, item };
    let mut out = vec![
        at(node.to_vec(), vec![0x80]),
        at(node.to_vec(), kv_raw(&[2], &s.directory())),
        at(node.to_vec(), kv_raw(&[4], &s.hash())),
        at(
            node.to_vec(),
            kv_raw(&[216], &crate::save::fresh_uuid(id as u64)),
        ),
    ];
    for (tag, d) in &s.streams {
        if d.len() <= INLINE_MAX {
            out.push(at(
                node.to_vec(),
                write::encode(&write::Item::KvLong {
                    key: tag.to_vec(),
                    data: d.clone(),
                }),
            ));
            continue;
        }
        let mut sp = node.to_vec();
        sp.push(tag.to_vec());
        out.push(at(sp.clone(), vec![0x80]));
        out.push(at(
            sp.clone(),
            kv_raw(&[0], &(d.len() as u32).to_be_bytes()),
        ));
        for (i, c) in d.chunks(INLINE_MAX).enumerate() {
            out.push(at(sp.clone(), kv_raw(&path_elem(i as u32 + 1), c)));
        }
    }
    out
}

impl Stored {
    /// A button icon as FileMaker stores one in the file-wide picture
    /// store: `FNAM` (`image`, the file name), `GLPH` = 1 (a glyph, drawn
    /// in the icon colour) and the `SVG ` stream.
    pub fn new_icon(name: &str, svg: &[u8]) -> Stored {
        let mut streams = BTreeMap::new();
        streams.insert(FNAM, encode_fnam("image", name).unwrap_or_default());
        streams.insert(*b"GLPH", vec![1]);
        streams.insert(*b"SVG ", svg.to_vec());
        Stored {
            kind: "image".into(),
            name: name.into(),
            streams,
            ..Default::default()
        }
    }
}

/// Adds the pictures of `pictures` (store id → picture) that the file's
/// layout picture store `[31]` lacks and some layout object uses (a
/// graphic's picture, a button's icon): their nodes `[31].[5].[id]` with
/// the use count (key 18), the ids in the header's sets `[31].[1].[6]` and
/// `.[7]` (both list every id in FileMaker's files), the last id (key 0)
/// and the count (key 4). Pictures already stored keep their bytes, but
/// their use count follows the layouts: it changes by as many uses as the
/// layouts of `file` have more or fewer than those of `original` (the file
/// as opened), so that a count FileMaker wrote stays as it was when no
/// object changed (77 of the 78 template counts are the layouts' uses;
/// Contacts' `a69_url.svg`, used twice, has 1), but never below 1 while
/// an object uses the picture. A count that falls to 0 stays 0: the
/// picture is kept. ponytail: FileMaker may drop unused
/// pictures; dropping one could lose a picture something else refers to.
pub fn save_layout_pictures(
    file: &File,
    original: &File,
    pictures: &BTreeMap<u32, Stored>,
) -> Result<Vec<u8>, Error> {
    use crate::save::{item_raw_key, kv_raw, len_int, path_elem};
    use crate::write::{self, Entry};
    let old = layout_pictures(file)?;
    let uses = layout_uses(file)?;
    let before = layout_uses(original)?;
    let new: Vec<(u32, &Stored)> = pictures
        .iter()
        .filter(|(id, _)| !old.contains_key(id) && uses.contains_key(id))
        .map(|(id, s)| (*id, s))
        .collect();
    let count = |id: &u32| uses.get(id).copied().unwrap_or(0);
    let recount: Vec<(u32, u32)> = old
        .iter()
        .map(|(id, s)| {
            let was = before.get(id).copied().unwrap_or(0);
            let n = (s.uses + count(id)).saturating_sub(was);
            // A picture still in use never counts 0.
            (*id, if count(id) > 0 { n.max(1) } else { n })
        })
        .filter(|(id, n)| old.get(id).is_some_and(|s| s.uses != *n))
        .collect();
    if new.is_empty() && recount.is_empty() {
        return Ok(file.bytes().to_vec());
    }
    let mut entries = write::entries_to_rewrite(file)?;
    let at = |rest: &[u32]| -> Vec<Vec<u8>> {
        std::iter::once(vec![31])
            .chain(rest.iter().map(|x| path_elem(*x)))
            .collect()
    };
    for (id, n) in &recount {
        let node = at(&[5, *id]);
        for e in entries.iter_mut().filter(|e| e.path == node) {
            if item_raw_key(&e.item).and_then(path_int) == Some(18) {
                e.item = kv_raw(&[18], &n.to_be_bytes());
            }
        }
    }
    if new.is_empty() {
        return write::build(&file.bytes()[..crate::SECTOR], &entries);
    }
    let (mut last, mut counter, mut uuid) = (0, 0, None);
    entries.retain(|e| {
        if e.path != at(&[1]) {
            return true;
        }
        let v = crate::save::entry_kv(e).map(|(_, v)| v);
        match item_raw_key(&e.item).and_then(path_int) {
            Some(0) => last = v.map_or(0, |v| last_id(&v)),
            Some(4) => {}
            Some(216) => uuid = v,
            Some(252) => counter = v.and_then(|v| crate::save::read_len_int(&v)).unwrap_or(0),
            _ => return true,
        }
        false
    });
    for p in [&[][..], &[1], &[1, 6], &[1, 7], &[1, 8], &[5]] {
        let path = at(p);
        if !entries.iter().any(|e| e.path == path && e.item == [0x80]) {
            entries.push(Entry {
                path,
                item: vec![0x80],
            });
        }
    }
    let max = new.iter().map(|x| x.0).max().unwrap_or(0);
    let mut add = |path: Vec<Vec<u8>>, item: Vec<u8>| entries.push(Entry { path, item });
    let last = crate::save::id_ref(last.max(max));
    add(at(&[1]), kv_raw(&[0], &last));
    add(
        at(&[1]),
        kv_raw(&[4], &((old.len() + new.len()) as u32).to_be_bytes()),
    );
    let uuid = uuid.unwrap_or_else(|| crate::save::fresh_uuid(31));
    add(at(&[1]), kv_raw(&[216], &uuid));
    add(at(&[1]), kv_raw(&[252], &len_int(counter + 1)));
    for (id, s) in new {
        for set in [6, 7] {
            add(at(&[1, set]), empty_item(&path_elem(id)));
        }
        // LAY-13 §2.2: the MD5 index `[1].[8].[md5]` points to the entry,
        // as in a table's store.
        let mut hp = at(&[1, 8]);
        hp.push(s.hash().to_vec());
        add(hp.clone(), vec![0x80]);
        add(hp, empty_item(&path_elem(id)));
        let node = at(&[5, id]);
        add(node.clone(), kv_raw(&[18], &count(&id).to_be_bytes()));
        for e in item_entries(&node, id, s) {
            add(e.path, e.item);
        }
    }
    write::sort(&mut entries);
    write::build(&file.bytes()[..crate::SECTOR], &entries)
}

/// Uses of each layout picture: graphics' pictures. Button icons have no
/// count (LAY-10: key `12` is always 1, [`save_icons`]).
fn layout_uses(file: &File) -> Result<BTreeMap<u32, u32>, Error> {
    let mut uses: BTreeMap<u32, u32> = BTreeMap::new();
    for l in crate::layouts::layouts(file)? {
        for id in l.objects.iter().filter_map(|o| o.picture) {
            *uses.entry(id).or_default() += 1;
        }
    }
    Ok(uses)
}

/// LAY-10: the button icons of `pictures` (store id → a picture with an
/// `SVG ` stream) that some object uses (`used`) and the file's icon
/// library lacks, added through `fmstore::icons::add_icon` (its import
/// rewrite, the next number, an icon of the same name and SVG reused).
/// Returns the bytes and every id the library numbered otherwise (id →
/// library number), for the objects to follow.
pub fn save_icons(
    mut bytes: Vec<u8>,
    pictures: &BTreeMap<u32, Stored>,
    used: &std::collections::BTreeSet<u32>,
) -> Result<(Vec<u8>, BTreeMap<u32, u32>), Error> {
    let err = |e: fmstore::tables::TableError| Error::Layout(format!("{e:?}"));
    // No icon used: the library is not read (every item of the file).
    if !pictures
        .iter()
        .any(|(id, p)| used.contains(id) && p.streams.contains_key(b"SVG "))
    {
        return Ok((bytes, BTreeMap::new()));
    }
    let have = fmstore::icons::read_icons(&bytes).map_err(err)?;
    let mut renumbered = BTreeMap::new();
    for (id, p) in pictures {
        let Some(svg) = p.streams.get(b"SVG ") else {
            continue;
        };
        if have.contains_key(id) || !used.contains(id) {
            continue;
        }
        let svg = String::from_utf8_lossy(svg);
        let storage = fmstore::update::Layout::default();
        let n = fmstore::icons::add_icon(&mut bytes, &svg, &p.name, crate::save::AUTHOR, storage)
            .map_err(err)?;
        if n != *id {
            renumbered.insert(*id, n);
        }
    }
    Ok((bytes, renumbered))
}

/// `file` with its container fields of external storage `from` set to
/// `to` (field options byte 10 bit `0x20`: open storage):
/// FMDeveloperTool `--enableEncryption` turns open storage into secure
/// storage unless Keep Open Storage.
pub fn set_field_storage(file: &File, from: Storage, to: Storage) -> Result<Vec<u8>, Error> {
    use crate::save::{entry_kv, kv_raw, path_elem};
    let mut fields = Vec::new();
    for t in crate::schema::tables(file)? {
        for (id, f) in &t.fields {
            if f.external_storage() == Some(from) {
                fields.push(vec![path_elem(t.id), vec![3], vec![5], path_elem(*id)]);
            }
        }
    }
    if fields.is_empty() {
        return Ok(file.bytes().to_vec());
    }
    let mut entries = crate::write::entries_to_rewrite(file)?;
    for e in entries.iter_mut().filter(|e| fields.contains(&e.path)) {
        if let Some((2, mut o)) = entry_kv(e)
            && o.len() > 10
        {
            o[10] = o[10] & !0x20 | if to == Storage::Open { 0x20 } else { 0 };
            if let Storage::Secure { fewer_folders } = to {
                o[8] = o[8] & !0x04 | if fewer_folders { 0x04 } else { 0 };
            }
            e.item = kv_raw(&[2], &o);
        }
    }
    crate::write::build(&file.bytes()[..crate::SECTOR], &entries)
}

/// Item of key `key` with an empty value: `00 k`, `08 k k`, `10 k k k`.
fn empty_item(key: &[u8]) -> Vec<u8> {
    let mut out = vec![[0x00, 0x08, 0x10][key.len().clamp(1, 3) - 1]];
    out.extend_from_slice(key);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs() {
        assert_eq!(ref_name("imagewin:/C:/x/blue.jpg"), "blue.jpg");
    }

    // red.png (4 × 3) and hello.txt set by Base64Decode in a field with
    // open external storage in FileMaker Pro 26 (Tasks, field ExtOpen).
    #[test]
    fn open_storage_matches_filemaker() {
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let red = (0..)
            .step_by(2)
            .take_while(|i| *i < 146)
            .map(|i| u8::from_str_radix(&"89504e470d0a1a0a0000000d49484452000000040000000308020000003b9639910000001049444154789c63f8cfc000470c383900f5310bf5357bfb820000000049454e44ae426082"[i..i + 2], 16).unwrap())
            .collect::<Vec<u8>>();
        let s = Stored::new_open("red.png", "red.png", "Tasks/ExtOpen/", red.clone());
        assert_eq!(
            hex(&s.directory()),
            "0004464e414d0000001352454d4f0000001753495a4500000004706e674600000020"
        );
        assert_eq!(hex(&s.hash()), "bdaa7438230af90639571f8b304e0d53");
        assert_eq!(s.data(), red.as_slice());
        let x = s.external().unwrap();
        assert_eq!(x.path().as_deref(), Some("Tasks/ExtOpen/red.png"));
        assert_eq!(x.size, 73);
        let t = Stored::new_open(
            "hello.txt",
            "hello.txt",
            "Tasks/ExtOpen/",
            b"Hello BaseCraft".to_vec(),
        );
        assert_eq!(
            hex(&t.directory()),
            "0003464e414d0000001452454d4f0000001766696c6500000022"
        );
        assert_eq!(hex(&t.hash()), "9adc3a3aa97ed944589b65bab0c5f920");
    }

    #[test]
    fn new_container_matches_filemaker() {
        // hello.txt as FileMaker 26 stored it from Base64Decode.
        let s = Stored::new("hello.txt", b"Hello container".to_vec());
        assert_eq!(s.kind, "file");
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(hex(&s.directory()), "000246494c450000000f464e414d00000014");
        assert_eq!(
            hex(&s.streams[b"FNAM"]),
            "00000001043c33363f0009323f363635742e222e"
        );
        assert_eq!(hex(&s.hash()), "99ff941bb8e4d3f0952310dd9a33f3b5");
        assert_eq!(s.internal_size(), 51);
    }
}
