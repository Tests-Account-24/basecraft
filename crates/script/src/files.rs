//! FileMaker paths (`file:`, `filewin:`, `filemac:`, `/C:/dir/x.txt`)
//! and a [`Disk`] that host implementations use for the data file steps.
//! Relative paths are relative to the database file's folder; a write
//! outside that folder answers [`CONFIRM`] until the user agreed.

use std::path::{Component, Path, PathBuf};

use fmstore::occurrences::{self, SourcePath};

/// Error code a host returns when a write leaves the file's folder and
/// the user has not confirmed it yet: the engine asks
/// ([`crate::UiRequest::ConfirmFile`]) and runs the step again.
pub const CONFIRM: u32 = u32::MAX;
/// FileMaker's "File is missing".
pub const FILE_MISSING: u32 = 100;
/// FileMaker's "File cannot be created on disk" / unable to write.
pub const FILE_WRITE: u32 = 800;
/// Rename File: something has the new name already.
pub const NAME_TAKEN: u32 = 300;

/// The platform path of a FileMaker path, and whether it stays inside
/// `folder`. `None` for a path of the other platform or an empty one.
/// Only the first line of a multi-line path list is used by callers
/// that write; readers try each line ([`candidates`]).
pub fn resolve(fm: &str, folder: Option<&Path>) -> Option<(PathBuf, bool)> {
    let fm = fm.trim();
    let rest = if let Some(r) = fm.strip_prefix("filewin:") {
        if !cfg!(windows) {
            return None;
        }
        r
    } else if let Some(r) = fm.strip_prefix("filemac:") {
        if cfg!(windows) {
            return None;
        }
        r
    } else {
        fm.strip_prefix("file:").unwrap_or(fm)
    };
    if rest.is_empty() {
        return None;
    }
    let p = if let Some(abs) = rest.strip_prefix('/') {
        if let Some(unc) = abs.strip_prefix('/') {
            PathBuf::from(format!("\\\\{}", unc.replace('/', "\\")))
        } else if cfg!(windows) || abs.get(1..2) == Some(":") {
            // `/C:/dir/x` → `C:/dir/x`.
            PathBuf::from(abs)
        } else {
            fmstore::runtime::on_disk(PathBuf::from(format!("/{abs}")))
        }
    } else {
        folder?.join(rest)
    };
    let p = normalize(&p);
    let inside = folder.is_some_and(|f| p.starts_with(normalize(f)));
    Some((p, inside))
}

/// A stored path list (parameter key 130, FORMAT.md §8), in the form of a
/// data source's (SCH-05 §2.2). Each path as FileMaker shows it
/// (`file:sub/out.txt`, `$path`).
pub fn decode_path_list(b: &[u8]) -> Vec<String> {
    let Some(list) = occurrences::parse_paths(b) else {
        return old_path_list(b);
    };
    let shown = |p: SourcePath| {
        // BaseCraft 0.1.4 or earlier wrote the whole path as a name in
        // UTF-8, which reads as Latin-1 here.
        let latin = |c: char| u8::try_from(u32::from(c)).ok();
        let old = (p.dir.is_empty() && !p.name.is_ascii())
            .then(|| p.name.chars().map(latin).collect::<Option<Vec<u8>>>())
            .flatten()
            .and_then(|b| String::from_utf8(b).ok());
        let name = old.unwrap_or(p.name);
        SourcePath { name, ..p }.display()
    };
    list.into_iter().map(shown).collect()
}

/// The form BaseCraft 0.1.4 or earlier wrote: per path its kind, then a
/// 2-byte count and all the rest in UTF-8.
fn old_path_list(b: &[u8]) -> Vec<String> {
    let s = |x: &[u8]| {
        String::from_utf8_lossy(&x.iter().map(|c| c ^ 0x5A).collect::<Vec<_>>()).into_owned()
    };
    let mut out = Vec::new();
    let n = b
        .get(..4)
        .map_or(0, |x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]));
    let mut i = 4;
    for _ in 0..n {
        let Some(&k) = b.get(i) else { break };
        let Some(kind) = b.get(i + 1..i + 1 + k as usize) else {
            break;
        };
        i += 1 + k as usize;
        let Some(m) = b.get(i..i + 2) else { break };
        let m = u16::from_be_bytes([m[0], m[1]]) as usize;
        let Some(path) = b.get(i + 2..i + 2 + m) else {
            break;
        };
        i += 2 + m;
        out.push(if kind.is_empty() {
            s(path)
        } else {
            format!("{}:{}", s(kind), s(path))
        });
    }
    out
}

/// The prefix of a FileMaker path and what follows its colon.
pub(crate) fn prefixed(p: &str) -> Option<(&'static str, &str)> {
    [
        "file", "filewin", "filemac", "image", "imagewin", "imagemac",
    ]
    .into_iter()
    .find_map(|k| Some((k, p.strip_prefix(k)?.strip_prefix(':')?)))
}

/// The inverse of [`decode_path_list`]: `file:sub/a.txt` is kind `file`,
/// folder `sub/`, name `a.txt`; a path without a known prefix has no kind.
/// Empty for a path of more than 65,535 characters, which no system has.
pub fn encode_path_list(paths: &[&str]) -> Vec<u8> {
    let line = |p: &&str| match prefixed(p) {
        Some(_) => SourcePath::parse(p),
        None => SourcePath {
            name: (*p).into(),
            ..Default::default()
        },
    };
    let list: Vec<SourcePath> = paths.iter().map(line).collect();
    occurrences::encode_paths(&list).unwrap_or_default()
}

/// Every non-empty line of a FileMaker path list.
pub fn candidates(list: &str) -> impl Iterator<Item = &str> {
    list.split(['\r', '\n'])
        .map(str::trim)
        .filter(|l| !l.is_empty())
}

/// The files a container stored by reference may be, as `file:` paths, in
/// the order to try (REC-08 §2.2: the path relative to the database's
/// folder, then the absolute one).
pub fn reference_files(reference: &str) -> impl Iterator<Item = String> {
    candidates(reference).filter_map(|l| match l.strip_prefix("image") {
        Some(rest) => Some(format!("file{rest}")),
        None => l.starts_with("file").then(|| l.to_string()),
    })
}

/// The largest file read only to draw it.
const MAX_DRAWN: u64 = 100 << 20;

/// `p` in full when it is on a drive. Nothing is read from another computer
/// just because a record is shown: that sends it the user's Windows
/// credentials.
pub fn on_this_computer(p: &Path) -> Option<PathBuf> {
    use std::path::Prefix;
    let p = std::path::absolute(p).ok()?;
    let drive = match p.components().next()? {
        Component::Prefix(x) => matches!(x.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)),
        _ => !cfg!(windows),
    };
    drive.then_some(p)
}

/// The file whose picture a container stored by reference shows, on screen
/// and printed: the first of its files there is. A file inserted with Insert
/// File (`file:`, not `image:`) has no picture (🔸).
pub fn reference_picture(
    reference: &str,
    folder: Option<&Path>,
) -> Option<(PathBuf, std::fs::Metadata)> {
    if !candidates(reference).any(|l| l.starts_with("image")) {
        return None;
    }
    reference_files(reference).find_map(|l| {
        let p = on_this_computer(&resolve(&l, folder)?.0)?;
        let m = std::fs::metadata(&p).ok()?;
        (m.is_file() && m.len() <= MAX_DRAWN).then_some((p, m))
    })
}

/// Removes `.` and `..` without touching the disk.
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// The local file system, seen from a database file in `folder` (`None`:
/// a file that was never saved; only absolute paths work then).
/// `confirmed` holds the paths the user agreed to write outside it.
#[derive(Debug, Default, Clone)]
pub struct Disk {
    pub folder: Option<PathBuf>,
    pub confirmed: Vec<PathBuf>,
    /// The databases open in windows: a script does not write over, delete
    /// or rename one.
    pub open: Vec<PathBuf>,
}

impl Disk {
    fn path(&self, fm: &str) -> Result<(PathBuf, bool), u32> {
        resolve(fm, self.folder.as_deref()).ok_or(FILE_MISSING)
    }

    /// A path the script may write: inside the folder or confirmed.
    fn writable(&self, fm: &str) -> Result<PathBuf, u32> {
        let (p, inside) = self.path(fm)?;
        if (self.open.iter()).any(|q| fmstore::session::same_file(q, &p)) {
            return Err(FILE_WRITE);
        }
        if inside || self.confirmed.contains(&p) {
            Ok(p)
        } else {
            Err(CONFIRM)
        }
    }

    /// Records the user's agreement to write `fm`.
    pub fn confirm(&mut self, fm: &str) {
        if let Ok((p, _)) = self.path(fm) {
            self.confirmed.push(p);
        }
    }

    pub fn stat(&self, fm: &str) -> Result<Option<crate::FileStat>, u32> {
        let (p, _) = self.path(fm)?;
        Ok(std::fs::metadata(&p).ok().map(|m| crate::FileStat {
            folder: m.is_dir(),
            size: m.len(),
        }))
    }

    pub fn read(&self, fm: &str) -> Result<Vec<u8>, u32> {
        let (p, _) = self.path(fm)?;
        fmstore::session::read_path(p).map_err(|_| FILE_MISSING)
    }

    /// A folder import's source (IO-06): 100 missing, 708 none of the kind.
    pub fn folder(
        &self,
        fm: &str,
        o: fmstore::textio::FolderOptions,
    ) -> Result<engine::import::FolderSource, u32> {
        let (p, _) = self.path(fm)?;
        engine::import::read_folder(&fmstore::runtime::RealFs, &p, o).map_err(u32::from)
    }

    /// The path a script may write ([`Self::writable`]), its folder there
    /// (made when `folders`).
    pub fn target(&self, fm: &str, folders: bool) -> Result<PathBuf, u32> {
        let p = self.writable(fm)?;
        if folders && let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|_| FILE_WRITE)?;
        }
        // A missing folder: "file missing", as FileMaker 26 answers.
        if p.parent().is_some_and(|d| !d.is_dir()) {
            return Err(FILE_MISSING);
        }
        Ok(p)
    }

    pub fn write(&self, fm: &str, data: &[u8], folders: bool) -> Result<(), u32> {
        let p = self.target(fm, folders)?;
        // A full disk leaves the file that was there.
        fmstore::session::write_atomic(&p, data).map_err(|_| FILE_WRITE)
    }

    /// Writes `data` at `pos` in the file there, in place (zeros up to a
    /// `pos` past its end), as Write to Data File does step after step: no
    /// flush, and another program may have the file open.
    pub fn write_at(&self, fm: &str, pos: usize, data: &[u8]) -> Result<(), u32> {
        use std::io::{Seek, SeekFrom, Write};
        let code = |e: std::io::Error| match e.kind() {
            std::io::ErrorKind::NotFound => FILE_MISSING,
            _ => FILE_WRITE,
        };
        let p = self.writable(fm)?;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .open(p)
            .map_err(code)?;
        let pos = pos as u64;
        if f.metadata().map_err(code)?.len() < pos {
            f.set_len(pos).map_err(code)?;
        }
        f.seek(SeekFrom::Start(pos)).map_err(code)?;
        f.write_all(data).map_err(code)
    }

    pub fn delete(&self, fm: &str) -> Result<(), u32> {
        let p = self.writable(fm)?;
        if !p.is_file() {
            return Err(FILE_MISSING);
        }
        std::fs::remove_file(p).map_err(|_| FILE_WRITE)
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<(), u32> {
        let a = self.writable(from)?;
        let b = self.writable(to)?;
        if !a.exists() {
            return Err(FILE_MISSING);
        }
        // SCR-D1 R32: never over another file or folder; on a disk that
        // ignores case, `a.txt` to `A.txt` is refused too.
        // ponytail: a file made between this look and the rename is still
        // replaced; std has no rename that refuses.
        if b.symlink_metadata().is_ok() {
            return Err(NAME_TAKEN);
        }
        std::fs::rename(a, b).map_err(|_| FILE_WRITE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        let dir = Path::new("/db");
        let r = |s| resolve(s, Some(dir));
        assert_eq!(r("file:a.txt"), Some((PathBuf::from("/db/a.txt"), true)));
        assert_eq!(r("a.txt"), Some((PathBuf::from("/db/a.txt"), true)));
        assert_eq!(
            r("file:sub/../b.txt"),
            Some((PathBuf::from("/db/b.txt"), true))
        );
        assert_eq!(r("file:../x.txt").map(|x| x.1), Some(false));
        assert_eq!(r("file:"), None);
        assert_eq!(resolve("file:a.txt", None), None);
        if cfg!(windows) {
            assert_eq!(r("filemac:/HD/x"), None);
            let (p, inside) = r("filewin:/C:/tmp/x.txt").unwrap();
            assert_eq!((p, inside), (PathBuf::from("C:/tmp/x.txt"), false));
            let (p, _) = r("/C:/tmp/x.txt").unwrap();
            assert_eq!(p, PathBuf::from("C:/tmp/x.txt"));
        } else {
            assert_eq!(r("filewin:/C:/x"), None);
            assert_eq!(r("file:/tmp/x").unwrap(), (PathBuf::from("/tmp/x"), false));
        }
        // Bytes FileMaker 26 wrote for `file:a.txt` and `$p`.
        let a = [
            0, 0, 0, 1, 4, 0x3c, 0x33, 0x36, 0x3f, 0, 5, 0x3b, 0x74, 0x2e, 0x22, 0x2e,
        ];
        assert_eq!(decode_path_list(&a), ["file:a.txt"]);
        assert_eq!(encode_path_list(&["file:a.txt"]), a);
        let v = [0, 0, 0, 1, 0, 0, 2, 0x7e, 0x2a];
        assert_eq!(decode_path_list(&v), ["$p"]);
        assert_eq!(encode_path_list(&["$p"]), v);
        assert_eq!(
            candidates("\r file:a \n\nfile:b").collect::<Vec<_>>(),
            ["file:a", "file:b"]
        );
    }

    /// Paths with folders, in FileMaker's form (SCH-05 §2.2, X06) and in
    /// the one BaseCraft 0.1.4 wrote.
    #[test]
    fn path_lists_with_folders() {
        let x = |v: &[u8]| v.iter().map(|c| c ^ 0x5A).collect::<Vec<u8>>();
        // Bytes FileMaker 26 wrote for `file:../ds/dsx.fmp12`.
        let seen = [
            0, 0, 0, 1, 4, 0x3C, 0x33, 0x36, 0x3F, 5, 0x41, 0x32, 0xDB, 0xDA, 0x3E, 0x29, 0xDA, 9,
            0x3E, 0x29, 0x22, 0x74, 0x3C, 0x37, 0x2A, 0x6B, 0x68,
        ];
        assert_eq!(decode_path_list(&seen), ["file:../ds/dsx.fmp12"]);
        assert_eq!(encode_path_list(&["file:../ds/dsx.fmp12"]), seen);
        let long = format!("filewin:/C:/{}/été.csv", "d".repeat(200));
        let list = [
            "file:sub/a.txt",
            "filewin:/C:/data/out.csv",
            "filewin://srv/part/x",
            "file:$dir/$name",
            "image:photos/é.png",
            "file:sub/",
            &long,
            "$p",
        ];
        assert_eq!(decode_path_list(&encode_path_list(&list)), list);

        let old = |path: &str| {
            let mut b = vec![0, 0, 0, 1, 4];
            b.extend(x(b"file"));
            b.extend((path.len() as u16).to_be_bytes());
            b.extend(x(path.as_bytes()));
            b
        };
        for p in ["sub/a.txt", "sub/été.csv", &"d/".repeat(200)] {
            assert_eq!(decode_path_list(&old(p)), [format!("file:{p}")]);
        }
    }

    /// `Get(DocumentsPath)` and its like, after `file:`, lead to the file
    /// they name: on a Mac they start with the disk's name. A data source's
    /// full path does too.
    #[test]
    fn a_full_path_finds_its_file() {
        let dir = std::env::temp_dir().join(format!("basecraft-full-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.fmp12"), "a").unwrap();
        let full = calc::functions::fm_path(&dir.join("a.fmp12"));
        let (p, _) = resolve(&format!("file:{full}"), None).unwrap();
        assert!(p.is_file(), "{full}: {p:?}");
        let kind = match std::env::consts::OS {
            "windows" => "filewin",
            "macos" => "filemac",
            _ => "file",
        };
        let line = fmstore::occurrences::SourcePath::parse(&format!("{kind}:{full}"));
        let p = fmstore::runtime::source_path(Path::new("db"), &line, true).unwrap();
        assert!(p.is_file(), "{full}: {p:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A database open in a window is not written over, deleted or renamed
    /// by a script; the files beside it are.
    #[test]
    fn an_open_database_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("basecraft-inuse-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["db.fmp12", "a.txt"] {
            std::fs::write(dir.join(f), f).unwrap();
        }
        let disk = Disk {
            folder: Some(dir.clone()),
            confirmed: Vec::new(),
            open: vec![dir.join("db.fmp12")],
        };
        let used = Err(FILE_WRITE);
        assert_eq!(disk.write("file:db.fmp12", b"x", false), used);
        assert_eq!(disk.write_at("file:db.fmp12", 0, b"x"), used);
        assert_eq!(disk.target("file:sub/../db.fmp12", false).err(), used.err());
        assert_eq!(disk.delete("file:db.fmp12"), used);
        assert_eq!(disk.rename("file:db.fmp12", "file:c"), used);
        assert_eq!(disk.rename("file:a.txt", "file:db.fmp12"), used);
        assert_eq!(std::fs::read(dir.join("db.fmp12")).unwrap(), b"db.fmp12");
        assert_eq!(disk.write("file:a.txt", b"x", false), Ok(()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
