//! SCH-05 §2.4, §4: a data source written without `.fmp12` finds its file
//! when the name holds a dot.

use std::path::{Path, PathBuf};

use fmstore::occurrences::SourcePath;
use fmstore::runtime::{MemFs, resolve_paths};

#[test]
fn a_dot_in_the_name_is_no_extension() {
    let dir = Path::new("/d");
    let find = |files: &[&str], source: &str| {
        let mut fs = MemFs::default();
        for f in files {
            fs.files.insert(dir.join(f), Vec::new());
        }
        resolve_paths(dir, &[SourcePath::parse(source)], &|_| String::new(), &fs)
    };
    let at = |n: &str| -> Result<PathBuf, u16> { Ok(dir.join(n)) };
    let files = ["Clients.2024.fmp12", "Plain.fmp12"];
    for name in ["Clients.2024", "Clients.2024.fmp12", "Plain"] {
        let full = format!("{}.fmp12", name.trim_end_matches(".fmp12"));
        assert_eq!(find(&files, &format!("file:{name}")), at(&full), "{name}");
    }
    // As written first; a name that is nowhere stays missing.
    assert_eq!(find(&["a.dat", "a.dat.fmp12"], "file:a.dat"), at("a.dat"));
    assert_eq!(find(&files, "file:Clients.2023"), Err(100));
}
