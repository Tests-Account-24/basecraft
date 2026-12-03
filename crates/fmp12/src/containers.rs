//! Container data (FORMAT.md §13, "Containers"). A container field's value
//! in a record is text: either a reference to the table's container store
//! (`"0A\u{E000}"`: the store id in hex, then U+E000) or the path of a
//! file stored by reference (`imagewin:/C:/photo.jpg`, `file:report.pdf`).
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
//! storage encrypts the files ([`Stored::decrypt_secure`], [`Stored::new_secure`]).

use std::collections::BTreeMap;

use md5::Digest;

use crate::{Chunk, Error, File, path_int};

/// Marker ending a store reference in a record value.
pub const REF_END: char = '\u{E000}';

/// Streams FileMaker stores next to the data, not the data itself.
/// (`FORK`: 8 bytes next to pictures pasted on layouts, not decoded.)
const META: [&[u8; 4]; 6] = [b"FNAM", b"SIZE", b"DPI_", b"REMO", b"ENCR", b"FORK"];

/// The IV of every secure-storage file (`080597FM`, 4 bytes, `aedr`).
const SECURE_IV: [u8; 16] = *b"080597FM\x49\xa6\xf2\x44aedr";

/// The files of secure storage under `dir` (a base directory's `Secure`
/// folder), by the MD5 of their bytes: the store's data stream holds that
/// MD5 (a file's own folder needs its content: [`Stored::secure_path`]).
pub fn secure_files(dir: &std::path::Path) -> BTreeMap<[u8; 16], std::path::PathBuf> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if let Ok(b) = std::fs::read(&p) {
                out.insert(md5::Md5::digest(&b).into(), p);
            }
        }
    }
    out
}

/// The external storage of `file` (base directory `base`) as text, one
/// line per container kept outside: table, store id, name, `REMO` flags,
/// the path of its file under `base` (as found: secure files by their MD5)
/// and the MD5 of its content, decrypted (`missing` when not found). Keys
/// are left out: they are random. Compares FMDeveloperTool's encrypted
/// copies with BaseCraft's (`examples/storedump.rs`, tests).
pub fn describe_external(file: &File, base: &std::path::Path) -> Result<Vec<String>, Error> {
    let secure = secure_files(&base.join("Secure"));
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
                    let p = secure.get(&x.md5).cloned();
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
                data.map_or("missing".into(), |d| hex(&md5::Md5::digest(&d)))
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

/// The base directories of external container storage (`[38].[5].[id]`
/// key 16, File › Manage › Containers): (id, path). A relative path is
/// relative to the database's folder (`Files/<file name>/` by default).
pub fn base_directories(file: &File) -> Result<Vec<(u32, String)>, Error> {
    let mut out = Vec::new();
    file.walk_where(
        |a, _| a == 38,
        |path, c| {
            if let ([cat, five, id], Chunk::Kv { key: 16, data }) = (path, c)
                && path_int(cat) == Some(38)
                && path_int(five) == Some(5)
                && let Ok(id) = <[u8; 4]>::try_from(*id)
            {
                out.push((u32::from_be_bytes(id), crate::text(data)));
            }
        },
    )?;
    Ok(out)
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
}

impl Stored {
    /// A new container from a file's bytes, as Insert File / Insert
    /// Picture or `Base64Decode` store it: PNG, JPEG and GIF data become
    /// pictures (with their pixel size and resolution), anything else a
    /// file.
    pub fn new(name: &str, data: Vec<u8>) -> Stored {
        let mut streams = BTreeMap::new();
        let image = image_tag(&data);
        let kind = if image.is_some() { "image" } else { "file" };
        if let Some(tag) = image {
            if let Some((w, h)) = image_size(&data) {
                let mut s = (w as u16).to_be_bytes().to_vec();
                s.extend((h as u16).to_be_bytes());
                streams.insert(*b"SIZE", s);
            }
            if let Some(dpi) = image_dpi(&data) {
                let mut s = dpi.to_be_bytes().to_vec();
                s.extend(dpi.to_be_bytes());
                streams.insert(*b"DPI_", s);
            }
            streams.insert(tag, data);
        } else {
            streams.insert(*b"FILE", data);
        }
        streams.insert(*b"FNAM", fnam(kind, name));
        Stored {
            kind: kind.into(),
            name: name.into(),
            streams,
            uses: 0,
            external_data: None,
        }
    }

    /// The content: the first stream that is not metadata.
    pub fn data(&self) -> &[u8] {
        if self.streams.contains_key(b"REMO") {
            return self.external_data.as_deref().unwrap_or(&[]);
        }
        self.streams
            .iter()
            .find(|(t, _)| !META.contains(t))
            .map_or(&[], |(_, d)| d.as_slice())
    }

    /// A new container of a field with open external storage: the file
    /// goes to `dir` (under the base directory, `Table/Field/`) as
    /// `file_name`; the store keeps a reference, as FileMaker Pro 26 writes
    /// it: `REMO` = 8 zero bytes then the folder and `00`; the data stream
    /// (the embedded tag with its case swapped: `pngF`, `jpeg`, `gifF`, `file`) = u64 LE size,
    /// the file's MD5, the file name and `00`.
    pub fn new_open(name: &str, file_name: &str, dir: &str, data: Vec<u8>) -> Stored {
        let mut s = Stored::new(name, Vec::new());
        let image = image_tag(&data);
        s.streams.clear();
        s.kind = if image.is_some() { "image" } else { "file" }.into();
        if image.is_some() {
            if let Some((w, h)) = image_size(&data) {
                let mut x = (w as u16).to_be_bytes().to_vec();
                x.extend((h as u16).to_be_bytes());
                s.streams.insert(*b"SIZE", x);
            }
            if let Some(dpi) = image_dpi(&data) {
                let mut x = dpi.to_be_bytes().to_vec();
                x.extend(dpi.to_be_bytes());
                s.streams.insert(*b"DPI_", x);
            }
        }
        let mut remo = vec![0; 8];
        remo.extend(dir.as_bytes());
        remo.push(0);
        s.streams.insert(*b"REMO", remo);
        let mut r = (data.len() as u64).to_le_bytes().to_vec();
        r.extend(md5::Md5::digest(&data));
        r.extend(file_name.as_bytes());
        r.push(0);
        // The tag of the embedded data with its case swapped: pngF, file.
        let tag = image.unwrap_or(*b"FILE").map(|c| c ^ 0x20);
        s.streams.insert(tag, r);
        s.streams.insert(*b"FNAM", fnam(&s.kind, name));
        s.external_data = Some(data);
        s
    }

    /// A new container of a field with secure external storage, as
    /// FileMaker Server 26 writes it (FORMAT.md §13): `REMO` = the flags
    /// (1, 2 in a file with encryption at rest, + 8 with fewer folders)
    /// and 7 zero bytes; `ENCR` = a fresh random 32-byte key; the data
    /// stream = u64 LE size, the MD5 of the encrypted file, `_<table>` and
    /// `00`. `None` without a random source.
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
        let size = self.external_data.as_ref()?.len() as u64;
        // 10 (fewer folders, encryption at rest) seen in --enableEncryption output.
        let flags = if at_rest { 2 } else { 1 } | if fewer_folders { 8 } else { 0 };
        let mut remo = vec![0; 8];
        remo[0] = flags;
        self.streams.insert(*b"REMO", remo);
        let mut key = vec![0; 32];
        crate::ear::random(&mut key).ok()?;
        self.streams.insert(*b"ENCR", key);
        let encrypted = self.encrypt_secure()?;
        let tag = self.tag()?;
        let mut d = size.to_le_bytes().to_vec();
        d.extend(md5::Md5::digest(&encrypted));
        d.extend(format!("_{table}\0").as_bytes());
        self.streams.insert(tag, d);
        Some(self)
    }

    /// The file of a secure-storage container as it lies on disk: its
    /// content in AES-CBC with PKCS #7 padding under the `ENCR` key, the
    /// inverse of [`Stored::decrypt_secure`].
    pub fn encrypt_secure(&self) -> Option<Vec<u8>> {
        use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
        let data = self.external_data.as_deref()?;
        let key = self.streams.get(b"ENCR")?;
        let mut buf = data.to_vec();
        buf.resize(data.len() / 16 * 16 + 16, 0);
        let n = match *self.streams.get(b"REMO")?.first()? & 3 {
            1 => cbc::Encryptor::<aes::Aes128>::new_from_slices(key.get(..16)?, &SECURE_IV)
                .ok()?
                .encrypt_padded::<Pkcs7>(&mut buf, data.len())
                .ok()?
                .len(),
            2 => cbc::Encryptor::<aes::Aes256>::new_from_slices(key.get(..32)?, &SECURE_IV)
                .ok()?
                .encrypt_padded::<Pkcs7>(&mut buf, data.len())
                .ok()?
                .len(),
            _ => return None,
        };
        buf.truncate(n);
        Some(buf)
    }

    /// Path of a secure-storage file under the base directory
    /// (FORMAT.md §13): the 32 hex digits of MD5(key 4, the embedded data
    /// tag in UTF-16BE) as `Secure/52/97/ABAB0061/B4723A60/0D3C544B/
    /// E855_<table>`, or with fewer folders `Secure/5/<digits 1–28>/
    /// <digits 28–31>_<table>`. Needs the file's content (key 4).
    pub fn secure_path(&self) -> Option<String> {
        let x = self.external()?;
        let Storage::Secure { fewer_folders } = x.storage else {
            return None;
        };
        self.external_data.as_ref()?;
        let mut h = md5::Md5::new();
        h.update(self.hash());
        for c in self.tag()?.map(|c| c ^ 0x20) {
            h.update([0, c]);
        }
        let id: String = h.finalize().iter().map(|b| format!("{b:02X}")).collect();
        let dir = if fewer_folders {
            format!("{}/{}", &id[..1], &id[1..29])
        } else {
            format!(
                "{}/{}/{}/{}/{}",
                &id[..2],
                &id[2..4],
                &id[4..12],
                &id[12..20],
                &id[20..28]
            )
        };
        Some(format!("Secure/{dir}/{}{}", &id[28..], x.file))
    }

    /// Where the file lies when it is stored outside the database.
    pub fn external(&self) -> Option<External> {
        let remo = self.streams.get(b"REMO")?;
        let flags = *remo.first()?;
        // 1: secure, 2: secure in a file with encryption at rest.
        let storage = if flags & 3 != 0 {
            Storage::Secure {
                fewer_folders: flags & 8 != 0,
            }
        } else {
            Storage::Open
        };
        let z = |b: &[u8]| {
            let end = b.iter().position(|x| *x == 0).unwrap_or(b.len());
            String::from_utf8_lossy(&b[..end]).into_owned()
        };
        let d = self
            .streams
            .iter()
            .find(|(t, _)| !META.contains(t))
            .map(|(_, d)| d)?;
        Some(External {
            storage,
            dir: z(remo.get(8..)?),
            file: z(d.get(24..)?),
            size: u64::from_le_bytes(d.get(..8)?.try_into().ok()?),
            md5: d.get(8..24)?.try_into().ok()?,
        })
    }

    /// The file of a container in secure storage, from its encrypted bytes
    /// (FORMAT.md §13): AES-CBC with PKCS #7 padding and FileMaker's fixed
    /// IV, the key in the `ENCR` stream: its first 16 bytes (AES-128,
    /// `REMO` flag 1) or all 32 (AES-256, flag 2: files with encryption at
    /// rest, whose store is itself encrypted). `None` for another store or
    /// bytes that do not decrypt.
    pub fn decrypt_secure(&self, file: &[u8]) -> Option<Vec<u8>> {
        use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
        let key = self.streams.get(b"ENCR")?;
        let mut buf = file.to_vec();
        let n = match *self.streams.get(b"REMO")?.first()? & 3 {
            1 => cbc::Decryptor::<aes::Aes128>::new_from_slices(key.get(..16)?, &SECURE_IV)
                .ok()?
                .decrypt_padded::<Pkcs7>(&mut buf)
                .ok()?
                .len(),
            2 => cbc::Decryptor::<aes::Aes256>::new_from_slices(key.get(..32)?, &SECURE_IV)
                .ok()?
                .decrypt_padded::<Pkcs7>(&mut buf)
                .ok()?
                .len(),
            _ => return None,
        };
        buf.truncate(n);
        Some(buf)
    }

    /// Tag of the content stream (`PNGf`, `JPEG`, `FILE`…).
    pub fn tag(&self) -> Option<[u8; 4]> {
        self.streams.keys().find(|t| !META.contains(t)).copied()
    }

    /// Key 4: MD5 over every stream's tag and bytes, in tag order.
    /// For a file stored outside, the reference stream counts as the
    /// embedded stream would (`PNGf` + the file's bytes), and the key of
    /// secure storage (`ENCR`) does not.
    pub fn hash(&self) -> [u8; 16] {
        let mut streams: BTreeMap<[u8; 4], &[u8]> = self
            .streams
            .iter()
            .filter(|(t, _)| *t != b"ENCR")
            .map(|(t, d)| (*t, d.as_slice()))
            .collect();
        if let (Some(data), Some(tag)) = (&self.external_data, self.tag()) {
            streams.remove(&tag);
            streams.insert(tag.map(|c| c ^ 0x20), data);
        }
        let mut h = md5::Md5::new();
        for (t, d) in streams {
            h.update(t);
            h.update(d);
        }
        h.finalize().into()
    }

    /// Key 2: u16 stream count, then each tag and u32 length.
    pub fn directory(&self) -> Vec<u8> {
        let mut out = (self.streams.len() as u16).to_be_bytes().to_vec();
        for (t, d) in &self.streams {
            out.extend(t);
            out.extend((d.len() as u32).to_be_bytes());
        }
        out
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

/// `FNAM`: u32 1, kind (length byte + XOR-ed text), u16 length + XOR-ed name.
fn fnam(kind: &str, name: &str) -> Vec<u8> {
    let (k, n) = (
        crate::save::encode_text(kind),
        crate::save::encode_text(name),
    );
    let mut out = 1u32.to_be_bytes().to_vec();
    out.push(k.len() as u8);
    out.extend(k);
    out.extend((n.len() as u16).to_be_bytes());
    out.extend(n);
    out
}

fn parse_fnam(b: &[u8]) -> Option<(String, String)> {
    let k = *b.get(4)? as usize;
    let kind = crate::text(b.get(5..5 + k)?);
    let n = u16::from_be_bytes([*b.get(5 + k)?, *b.get(6 + k)?]) as usize;
    let name = crate::text(b.get(7 + k..7 + k + n)?);
    Some((kind, name))
}

/// Stream tag of picture data FileMaker shows: PNG, JPEG, GIF.
pub fn image_tag(d: &[u8]) -> Option<[u8; 4]> {
    if d.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(*b"PNGf")
    } else if d.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(*b"JPEG")
    } else if d.starts_with(b"GIF8") {
        Some(*b"GIFf")
    } else {
        None
    }
}

/// Pixel size of PNG, GIF and JPEG data.
pub fn image_size(d: &[u8]) -> Option<(u32, u32)> {
    let be16 = |i: usize| Some(u16::from_be_bytes([*d.get(i)?, *d.get(i + 1)?]) as u32);
    let be32 = |i: usize| Some(u32::from_be_bytes(d.get(i..i + 4)?.try_into().ok()?));
    let le16 = |i: usize| Some(u16::from_le_bytes([*d.get(i)?, *d.get(i + 1)?]) as u32);
    match image_tag(d)? {
        [b'P', ..] => Some((be32(16)?, be32(20)?)),
        [b'G', ..] => Some((le16(6)?, le16(8)?)),
        _ => {
            let mut i = 2;
            while i + 9 < d.len() {
                let marker = *d.get(i + 1)?;
                // SOF0–SOF15, except DHT (C4), JPG (C8) and DAC (CC).
                if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
                    return Some((be16(i + 7)?, be16(i + 5)?));
                }
                i += 2 + be16(i + 2)? as usize;
            }
            None
        }
    }
}

/// Resolution of PNG (`pHYs`) and JPEG (JFIF density) data, `None` when
/// the data does not say (FileMaker then writes no `DPI_` stream).
pub fn image_dpi(d: &[u8]) -> Option<u16> {
    if d.starts_with(b"\x89PNG") {
        let at = d.windows(4).position(|w| w == b"pHYs")?;
        let ppm = u32::from_be_bytes(d.get(at + 4..at + 8)?.try_into().ok()?);
        (*d.get(at + 12)? == 1).then(|| (ppm as f64 * 0.0254).round() as u16)
    } else if d.starts_with(&[0xFF, 0xD8]) && d.get(6..11) == Some(b"JFIF\0") {
        let x = u16::from_be_bytes([*d.get(14)?, *d.get(15)?]);
        (*d.get(13)? == 1).then_some(x)
    } else {
        None
    }
}

/// Store id of a record value that refers to the container store.
pub fn ref_id(value: &str) -> Option<u32> {
    let hex = value.strip_suffix(REF_END)?;
    u32::from_str_radix(hex, 16).ok()
}

/// Record value referring to store id `id`.
// ponytail: ids above 255 not observed; assumed to grow in hex digits.
pub fn ref_text(id: u32) -> String {
    format!("{id:02X}{REF_END}")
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
        let Some(id) = path_int(id) else { return };
        let s = out.entry(id).or_default();
        match (rest, c) {
            ([], Chunk::Kv { key: 18, data }) if data.len() == 4 => {
                s.uses = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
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
            _ => {}
        }
    };
    match table {
        Some(t) => file.walk_where(|a, b| a == t && b == Some(31), visit)?,
        None => file.walk_where(|a, _| a == 31, visit)?,
    }
    for s in out.values_mut() {
        if let Some((kind, name)) = s.streams.get(b"FNAM").and_then(|f| parse_fnam(f)) {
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

/// Rebuilds `file`'s container stores so that they hold what its records
/// refer to: containers of `stores` (table id → store id → container) that
/// the file lacks are added, the use counts (key 18) are recounted from
/// the record values, and containers no record uses any more are removed.
/// Containers already in the file keep their bytes, unless `stores` gives
/// other streams for them (a re-keyed copy).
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
        let mut uses: BTreeMap<u32, u32> = BTreeMap::new();
        for values in crate::schema::records(file, table)?.values() {
            for v in values.values() {
                if let Some(id) = ref_id(v) {
                    *uses.entry(id).or_default() += 1;
                }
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
        let id_of = |e: &Entry| e.path.get(3).and_then(|x| path_int(x));
        let in_store = |e: &Entry| e.path.first() == Some(&tp) && e.path.get(1) == Some(&vec![31]);
        let mut header_uuid = None;
        let mut counter = 0;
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
        let last = live
            .keys()
            .copied()
            .chain(old.keys().copied())
            .max()
            .unwrap_or(0);
        add(at(&[1]), kv_raw(&[0], &len_int(last as u64)));
        add(at(&[1]), kv_raw(&[4], &(live.len() as u32).to_be_bytes()));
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
            hp.push(h.hash().to_vec());
            add(hp.clone(), vec![0x80]);
            add(hp, empty_item(&path_elem(*id)));
            let node = at(&[5, *id]);
            add(node.clone(), kv_raw(&[18], &uses[id].to_be_bytes()));
            if old.contains_key(id) && !replaced.contains(id) {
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
    Ok(write::build(&file.bytes()[..crate::SECTOR], &entries))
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
        streams.insert(*b"FNAM", fnam("image", name));
        streams.insert(*b"GLPH", vec![1]);
        streams.insert(*b"SVG ", svg.to_vec());
        Stored {
            kind: "image".into(),
            name: name.into(),
            streams,
            uses: 0,
            external_data: None,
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
        return Ok(write::build(&file.bytes()[..crate::SECTOR], &entries));
    }
    let (mut last, mut counter, mut uuid) = (0, 0, None);
    entries.retain(|e| {
        if e.path != at(&[1]) {
            return true;
        }
        let v = crate::save::entry_kv(e).map(|(_, v)| v);
        match item_raw_key(&e.item).and_then(path_int) {
            Some(0) => last = v.and_then(|v| crate::save::read_len_int(&v)).unwrap_or(0),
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
    let max = new.iter().map(|x| x.0 as u64).max().unwrap_or(0);
    let mut add = |path: Vec<Vec<u8>>, item: Vec<u8>| entries.push(Entry { path, item });
    add(at(&[1]), kv_raw(&[0], &len_int(last.max(max))));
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
        let node = at(&[5, id]);
        add(node.clone(), kv_raw(&[18], &count(&id).to_be_bytes()));
        for e in item_entries(&node, id, s) {
            add(e.path, e.item);
        }
    }
    write::sort(&mut entries);
    Ok(write::build(&file.bytes()[..crate::SECTOR], &entries))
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
    Ok(crate::write::build(
        &file.bytes()[..crate::SECTOR],
        &entries,
    ))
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
        assert_eq!(ref_id("0A\u{E000}"), Some(10));
        assert_eq!(ref_text(10), "0A\u{E000}");
        assert_eq!(ref_id("imagewin:/C:/x.jpg"), None);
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
