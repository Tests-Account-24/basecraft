//! std's clock panics on wasm32-unknown-unknown (the web build): what is
//! built there reads [`fmlocale::unix_now`] or web-time.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if p.is_dir() && name != "tests" {
            sources(&p, out);
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            out.push(p);
        }
    }
}

#[test]
fn nothing_in_the_web_build_reads_stds_clock() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for c in std::fs::read_dir(crates).unwrap() {
        let c = c.unwrap();
        // The command line and the HTTP client are not in the web build;
        // this crate holds the one read (native only).
        if !["cli", "remote", "locale"].contains(&&*c.file_name().to_string_lossy()) {
            sources(&c.path().join("src"), &mut files);
        }
    }
    assert!(files.len() > 100, "{}", files.len());
    let mut found = Vec::new();
    for f in files {
        // The script crate's HTTP client is native only too; calc's
        // `system.rs` imports web-time's `Instant`.
        if f.ends_with("net/curl.rs") || f.ends_with("functions/system.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        // Up to the file's unit tests, at its end.
        let mut code = String::new();
        let mut before = "";
        for line in text.lines() {
            if before.starts_with("#[cfg(") && before.contains("test") && line.ends_with('{') {
                break;
            }
            code.push_str(line);
            code.push('\n');
            before = line;
        }
        for clock in ["SystemTime::now", "Instant::now"] {
            let all = code.matches(clock).count();
            if all > code.matches(&format!("web_time::{clock}")).count() {
                found.push(format!("{}: {clock}", f.display()));
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn unix_now_is_the_time() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    assert!(fmlocale::unix_now().abs_diff(now).as_secs() < 60);
}
