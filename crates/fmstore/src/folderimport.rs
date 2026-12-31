//! IO-06: Import Records from a folder (*Dossier…*).
//!
//! The options are [`FolderOptions`] in [`Format::Folder`] (key `86`
//! `BTCH`, 🔸); the folder is the step's path list (`file:imp/`). [`scan`]
//! lists the folder through [`FileSystem::list_dir`] and builds one source
//! row per file of the chosen kind; [`Runtime::import_folder`] maps the
//! rows positionally (source field *n* → the *n*-th target, one not
//! imported using up its source field) and creates the records.
//!
//! Source fields (§2.2): pictures [image, name, `file://` path,
//! thumbnail]; text [text, name, path].
//!
//! Choices, each 🔸 or silent in the spec:
//! - the kind is judged by extension only, [`PICTURE_EXT`] / [`TEXT_EXT`]
//!   (case-insensitive); a file of neither list counts as skipped (700);
//! - names sort by code point (byte order of UTF-8), the files of a
//!   folder first, then its subfolders in the same order, depth first;
//! - by reference the container text is `image:` + the absolute path with
//!   `/` (`image:/C:/…/imp/a.png`), written as the record's text and
//!   read back as [`crate::containers::Value::Picture`];
//! - embedded: a file whose bytes are not a known picture signature
//!   ([`is_picture`]) leaves the container empty; otherwise the content
//!   goes to the table's container store ([`crate::containers::insert`])
//!   when the target is a container field, its name when it is not; a
//!   store failure leaves the field empty;
//! - text files are given as their bytes ([`Cell::File`]), decoded by the
//!   reader ([`Runtime::import_folder`]: [`crate::textio::decode`]), CR LF
//!   and LF become CR as in text import;
//! - the thumbnail is always empty.

use std::path::Path;

use crate::containers::{MemDisk, insert};
use crate::fields::{DataType, read_fields};
use crate::record::Record;
use crate::records::RecordError;
use crate::runtime::{FILE_MISSING, FileSystem, Runtime, import_how};
use crate::textio::{FolderOptions, Format, ImportOptions, Map};

/// Files of another kind were skipped (the others imported).
pub const SKIPPED: u16 = 700;
/// No file of the kind in the folder.
pub const NONE_FOUND: u16 = 708;

/// The alert of [`NONE_FOUND`].
pub const NONE_FOUND_ALERT: &str = "Impossible de trouver des fichiers appartenant au type de fichier défini dans le dossier spécifié.";

/// The source fields of a picture import, in order (§2.2).
pub const PICTURE_SOURCES: [&str; 4] = [
    "Image",
    "Nom du fichier",
    "Chemin d'accès au fichier",
    "Miniature d'image",
];
/// The source fields of a text import; 🔸 the first name is ours (not seen).
pub const TEXT_SOURCES: [&str; 3] = ["Texte", "Nom du fichier", "Chemin d'accès au fichier"];

/// 🔸 The extensions of *Fichiers image et vidéo*.
pub const PICTURE_EXT: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "heic", "mov", "mp4", "avi",
];
/// 🔸 The extensions of *Fichiers texte*.
pub const TEXT_EXT: &[&str] = &["txt"];

/// The alert of [`SKIPPED`]: `n` files of folder `folder` (its last name).
pub fn skipped_alert(n: usize, folder: &str) -> String {
    format!(
        "{n} fichier(s) de “{folder}” n'ont pu être importés car ils ne sont pas du type spécifié."
    )
}

/// One source value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    Text(String),
    /// A text file's content, not decoded.
    File(Vec<u8>),
    /// An embedded picture: its name and bytes.
    Embed {
        name: String,
        bytes: Vec<u8>,
    },
}

/// The source rows of a folder and the number of files skipped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Scan {
    pub rows: Vec<Vec<Cell>>,
    pub skipped: usize,
}

/// 🔸 A picture by its signature: PNG, JPEG, GIF, BMP, TIFF, WMF, EMF, EPS,
/// or an ISO media `ftyp` box (HEIC, MOV, MP4); AVI's `RIFF`.
pub fn is_picture(b: &[u8]) -> bool {
    const SIGS: &[&[u8]] = &[
        b"\x89PNG\r\n\x1a\n",
        b"\xFF\xD8\xFF",
        b"GIF8",
        b"II*\0",
        b"MM\0*",
        b"RIFF",
        // WMF: placeable, plain; EPS: text, with a preview.
        b"\xD7\xCD\xC6\x9A",
        b"\x01\0\x09\0",
        b"%!PS",
        b"\xC5\xD0\xD3\xC6",
    ];
    SIGS.iter().any(|s| b.starts_with(s))
        || b.get(4..8) == Some(b"ftyp")
        // « BM » can start a text: the size of the header after it is small.
        || (b.starts_with(b"BM") && b.get(15..18) == Some(&[0; 3]))
        || (b.starts_with(&[1, 0, 0, 0]) && b.get(40..44) == Some(b" EMF"))
}

/// The path with `/` separators.
fn slashed(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// A text file's line ends as returns.
pub fn returns(text: &str) -> String {
    text.replace("\r\n", "\r").replace('\n', "\r")
}

/// The rows of folder `dir` (module notes); 100 when it is missing, 708
/// when no file is of the kind.
pub fn scan(fs: &dyn FileSystem, dir: &Path, o: FolderOptions) -> Result<Scan, u16> {
    let mut s = Scan::default();
    walk(fs, dir, o, &mut s).ok_or(FILE_MISSING)?;
    if s.rows.is_empty() {
        return Err(NONE_FOUND);
    }
    Ok(s)
}

fn walk(fs: &dyn FileSystem, dir: &Path, o: FolderOptions, s: &mut Scan) -> Option<()> {
    let mut entries = fs.list_dir(dir)?;
    entries.sort();
    let kinds = if o.pictures { PICTURE_EXT } else { TEXT_EXT };
    for (name, _) in entries.iter().filter(|e| !e.1) {
        let ext = Path::new(name)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase());
        if !ext.is_some_and(|e| kinds.contains(&e.as_str())) {
            s.skipped += 1;
            continue;
        }
        let path = dir.join(name);
        let p = slashed(&path);
        let url = format!("file://{}", p.trim_start_matches('/'));
        let read = || fs.read(&path).unwrap_or_default();
        let first = match (o.pictures, o.by_reference) {
            // A network folder keeps both its slashes (🔸 FileMaker's own
            // text for one was not seen): with one, the path is a relative one.
            (true, true) if p.starts_with("//") => Cell::Text(format!("image:{p}")),
            (true, true) => Cell::Text(format!("image:/{}", p.trim_start_matches('/'))),
            (true, false) => match read() {
                bytes if is_picture(&bytes) => Cell::Embed {
                    name: name.clone(),
                    bytes,
                },
                _ => Cell::Text(String::new()),
            },
            (false, _) => Cell::File(read()),
        };
        let mut row = vec![first, Cell::Text(name.clone()), Cell::Text(url)];
        if o.pictures {
            row.push(Cell::Text(String::new()));
        }
        s.rows.push(row);
    }
    if o.subfolders {
        for (name, _) in entries.iter().filter(|e| e.1) {
            // One that cannot be listed (no permission) is left out.
            let _ = walk(fs, &dir.join(name), o, s);
        }
    }
    Some(())
}

impl Runtime {
    /// IO-06 import of folder `dir` into the front window's table: one
    /// record per file of the kind, then the found set is the new
    /// records. 100 / 708 change nothing; 700 after importing the others.
    pub fn import_folder(&mut self, dir: &Path, o: &ImportOptions) -> Result<u16, RecordError> {
        let Format::Folder(fo) = o.format else {
            return Ok(crate::runtime::COMMAND_INVALID);
        };
        let scan = match scan(&*self.fs, dir, fo) {
            Ok(s) => s,
            Err(c) => {
                if c == NONE_FOUND {
                    self.set_alert(NONE_FOUND_ALERT.to_string());
                }
                return Ok(c);
            }
        };
        let c = self.commit_records()?;
        if c != 0 {
            return Ok(c);
        }
        let table = self.window().record.table;
        let fc = read_fields(&self.file, table)?;
        let container = |f: u32| {
            let def = fc.fields.get(&f).and_then(|f| f.definition);
            def.and_then(|d| d.data_type()) == Some(DataType::Container)
        };
        let how = import_how(o);
        let mut ids = vec![];
        for row in scan.rows {
            let mut rec = Record::default();
            for (cell, &(f, m)) in row.into_iter().zip(&o.mapping) {
                let (Ok(fid), Map::Import) = (u16::try_from(f), m) else {
                    continue;
                };
                let v = match cell {
                    Cell::Text(t) => t,
                    Cell::File(b) => returns(&crate::textio::decode(&b)),
                    Cell::Embed { name, .. } if !container(f) => name,
                    Cell::Embed { name, bytes } => {
                        let mut disk = MemDisk::default();
                        let (file, layout) = (&mut self.file, self.storage);
                        insert(file, table, &name, &bytes, None, &mut disk, layout)
                            .map_or(String::new(), |v| v.text())
                    }
                };
                if !v.is_empty() {
                    rec.fields.entry(fid).or_default().insert(1, v);
                }
            }
            ids.push(self.with_tx(|tx, f, _, l| tx.create_record(f, table, &rec, how, l))?);
        }
        self.found_as(table, ids);
        if scan.skipped == 0 {
            return Ok(0);
        }
        let folder = dir.file_name().unwrap_or_default().to_string_lossy();
        self.set_alert(skipped_alert(scan.skipped, &folder));
        Ok(SKIPPED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `d` holds `a.txt` and the folder `no`, which cannot be listed.
    struct Closed;

    impl FileSystem for Closed {
        fn is_file(&self, _: &Path) -> bool {
            true
        }
        fn read(&self, _: &Path) -> Option<Vec<u8>> {
            Some(b"text".to_vec())
        }
        fn list_dir(&self, p: &Path) -> Option<Vec<(String, bool)>> {
            (p == Path::new("d")).then(|| vec![("a.txt".into(), false), ("no".into(), true)])
        }
    }

    #[test]
    fn a_subfolder_that_cannot_be_listed_is_left_out() {
        let o = FolderOptions {
            pictures: false,
            subfolders: true,
            by_reference: false,
        };
        let rows = scan(&Closed, Path::new("d"), o).map(|s| s.rows.len());
        assert_eq!(rows.ok(), Some(1));
        assert_eq!(scan(&Closed, Path::new("no"), o).err(), Some(FILE_MISSING));
    }
}
