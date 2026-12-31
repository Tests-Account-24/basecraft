//! `basecraft-cli check` and `recover` (STO-06) on a synthetic file with
//! a zeroed leaf page in the middle of its chain (STO-02 K10): the check
//! reports it, the recovery leaves it out, the source stays byte for byte
//! the same, and the recovered file opens in the engine.
#![allow(clippy::unwrap_used)]

use std::process::Command;

use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::{Header, PAGE_SIZE};
use fmstore::pages::{KIND_LEAF, chain};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::recover::LogTime;
use fmstore::tables::{Author, create_table};
use fmstore::update::Layout;
use serde_json::Value as Json;

const LOOSE: Layout = Layout {
    leaf: 3000,
    index: 3000,
};

fn damaged() -> Vec<u8> {
    let who = Author {
        user: "user1ab",
        account: "Admin",
    };
    let mut f = fmstore::tree::build_items(Header::new(0x0400), &[], LOOSE).unwrap();
    let t = create_table(&mut f, "loc", who, LOOSE).unwrap().id;
    let spec = NewField::standard(DataType::Text);
    let a = create_field(&mut f, t, "a", &spec, who, LOOSE).unwrap().0;
    let info = FieldInfo::from_catalog(&f, t).unwrap();
    for i in 0..200 {
        let mut r = Record::default();
        r.fields
            .entry(u16::try_from(a).unwrap())
            .or_default()
            .insert(1, format!("enreg {i} {}", "y".repeat(20 + i % 25)));
        create_record(&mut f, t, &r, &info, LOOSE).unwrap();
    }
    let leaves: Vec<u32> = chain(&f, KIND_LEAF).map(|p| p.number()).collect();
    let mid = leaves[leaves.len() / 2] as usize;
    f[mid * PAGE_SIZE..(mid + 1) * PAGE_SIZE].fill(0);
    f
}

fn output(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_basecraft-cli"))
        .args(args)
        .output()
        .unwrap()
}

fn cli(args: &[&str]) -> (bool, Json) {
    let o = output(args);
    (
        o.status.success(),
        serde_json::from_slice(&o.stdout).unwrap(),
    )
}

#[test]
fn recover_never_writes_the_source() {
    let dir = std::env::temp_dir().join(format!("basecraft-recover-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("Damaged.fmp12");
    let bytes = damaged();
    std::fs::write(&src, &bytes).unwrap();
    let s = src.to_str().unwrap();

    let (ok, r) = cli(&["check", s]);
    assert!(
        ok && r["ok"] == false && r["bad_blocks"].as_u64() > Some(0),
        "{r}"
    );

    // STO-02 §2.5: the records of the page are not left out in silence.
    let e = engine::Database::open(&src).err().unwrap().to_string();
    assert!(e.contains("use Recover"), "{e}");

    // FileMaker's alert, for a file left open (as this one) or closed.
    let mut closed = fmp12::schema_edit::new_file("T").unwrap();
    let leaf = fmstore::tree::leaf_starts(&closed).unwrap()[1].1 as usize;
    closed[leaf * PAGE_SIZE..(leaf + 1) * PAGE_SIZE].fill(0);
    for f in [&closed, &bytes] {
        std::fs::write(&src, f).unwrap();
        let (ok, r) = cli(&["info", s]);
        let said = r["error"].as_str().unwrap();
        assert!(
            !ok && said.starts_with("“Damaged.fmp12” cannot be opened because it is damaged."),
            "{r}"
        );
    }

    // An output that cannot be written (its folder is not there) is not
    // logged as made.
    let nowhere = dir.join("none").join("x.fmp12");
    let (ok, r) = cli(&["recover", s, "-o", nowhere.to_str().unwrap()]);
    let log = std::fs::read_to_string(dir.join("Recuperer.log")).unwrap();
    assert!(!ok && !log.contains("x.fmp12"), "{r}");
    assert!(log.lines().last().unwrap().contains("	807	"), "{log}");

    let (ok, r) = cli(&["recover", s]);
    assert!(ok, "{r}");
    let out = dir.join("Damaged Recovered.fmp12");
    assert_eq!(r["saved"], out.to_str().unwrap());
    assert!(r["skipped"].as_u64() > Some(0), "{r}");
    assert!(
        r["alert"]
            .as_str()
            .unwrap()
            .starts_with("WARNING: problems were found")
    );
    assert_eq!(r["confirmation"], Json::Null);

    let log = std::fs::read_to_string(dir.join("Recuperer.log")).unwrap();
    assert!(log.contains("'Damaged Recovered.fmp12'"), "{log}");

    // Every box off: the confirmation text comes back.
    let other = dir.join("asis.fmp12");
    let o = other.to_str().unwrap();
    let args = [
        "recover",
        s,
        "-o",
        o,
        "--no-schema",
        "--no-structure",
        "--no-indexes",
        "--keep-cache",
    ];
    let (ok, r) = cli(&args);
    assert!(ok && r["confirmation"].as_str().is_some(), "{r}");

    // The source under another spelling, and an earlier recovery.
    let again = dir.join(".").join(if cfg!(windows) {
        "damaged.FMP12"
    } else {
        "Damaged.fmp12"
    });
    let (ok, r) = cli(&["recover", s, "-o", again.to_str().unwrap()]);
    assert!(!ok, "{r}");
    let (ok, r) = cli(&["recover", s]);
    assert!(!ok, "{r}");

    assert_eq!(std::fs::read(&src).unwrap(), bytes, "source changed");
    let rec = std::fs::read(&out).unwrap();
    assert!(fmstore::recover::check(&rec).ok());
    engine::Database::open(&out).unwrap();
    let log = std::fs::read_to_string(dir.join("Recuperer.log")).unwrap();
    assert!(log.starts_with('\u{FEFF}') && log.contains("\tDamaged.fmp12\t"));
    // In English, as the rest of the command line; the names in quotes are
    // the file's.
    let french = |c: char| "éèêàçùÉ«".contains(c);
    let words = |l: &str| l.split('\'').step_by(2).collect::<String>();
    let left: Vec<&str> = (log.lines())
        .filter(|l| words(l).contains(french) || l.contains("blocs"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    std::fs::remove_dir_all(&dir).ok();
}

/// Nodes left without their marker (BaseCraft 0.1.0 and 0.1.1): the check
/// reports them, the file opens, and any save in place declares them.
#[test]
fn a_save_declares_the_undeclared_nodes() {
    use fmstore::tree::{ItemKey, undeclared_nodes};
    let dir = std::env::temp_dir().join(format!("basecraft-undeclared-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = fmp12::schema_edit::new_file("T").unwrap();
    assert!(fmstore::recover::check(&good).ok());
    let mut bad = good.clone();
    // The table catalog's node and a deeper one.
    let nodes = [
        ItemKey::marker(vec![vec![3], vec![16]]),
        ItemKey::marker(vec![vec![3], vec![16], vec![5]]),
    ];
    for n in &nodes {
        fmstore::update::delete(&mut bad, n, LOOSE).unwrap();
    }
    let found: Vec<_> = undeclared_nodes(&bad).unwrap();
    assert_eq!(
        found.iter().map(|x| &x.1).collect::<Vec<_>>(),
        [&nodes[0], &nodes[1]]
    );
    // A save without a change, and a new record.
    for (name, cmd) in [("a", &["save"][..]), ("b", &["new", "T", "--in-place"])] {
        let p = dir.join(format!("{name}.fmp12"));
        std::fs::write(&p, &bad).unwrap();
        let s = p.to_str().unwrap();
        let (ok, r) = cli(&["check", s]);
        assert!(ok && r["ok"] == false && r["bad_blocks"] == 1, "{r}");
        let log = r["log"].to_string();
        assert!(log.contains("node 03.10.05 not declared"), "{log}");
        let args = [&[cmd[0], s], &cmd[1..]].concat();
        let (ok, r) = cli(&args);
        assert!(ok, "{r}");
        let (ok, r) = cli(&["check", s]);
        assert!(ok && r["ok"] == true, "{r}");
        assert!(
            fmstore::update::check_layout(&std::fs::read(&p).unwrap())
                .unwrap()
                .is_empty()
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// A last page that closes nothing (BaseCraft up to 0.1.5): any save in
/// place closes it, also one without a change.
#[test]
fn a_save_closes_the_end_of_the_file() {
    let dir = std::env::temp_dir().join(format!("basecraft-end-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut bytes = fmp12::schema_edit::new_file("T").unwrap();
    // The last leaf's place in the file, its free bytes and its pops.
    let end = |b: &[u8]| {
        let at = fmstore::tree::leaf_starts(b).unwrap().last().unwrap().1 as usize * 4096;
        let free = usize::from(u16::from_be_bytes([b[at + 14], b[at + 15]]));
        let data = &b[at + 20..at + 4096 - free];
        let pops = data.iter().rev().take_while(|x| **x == 0x40).count();
        (at, free, pops)
    };
    let (at, free, pops) = end(&bytes);
    assert!(pops > 1);
    bytes[at + 4096 - free - pops..at + 4096 - free].fill(0);
    bytes[at + 14..at + 16].copy_from_slice(&((free + pops) as u16).to_be_bytes());
    assert_eq!(end(&bytes).2, 0);
    for (name, cmd) in [("a", &["save"][..]), ("b", &["new", "T", "--in-place"])] {
        let p = dir.join(format!("{name}.fmp12"));
        std::fs::write(&p, &bytes).unwrap();
        let (ok, r) = cli(&[&[cmd[0], p.to_str().unwrap()], &cmd[1..]].concat());
        assert!(ok, "{r}");
        assert!(end(&std::fs::read(&p).unwrap()).2 > 1, "{name}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn log_time_from_unix() {
    let t = LogTime::from_unix_millis(1_764_597_478_592, 60);
    assert_eq!(t.to_string(), "2025-12-01 14:57:58.592 +0100");
    let t = LogTime::from_unix_millis(-1, 0);
    assert_eq!(t.to_string(), "1969-12-31 23:59:59.999 +0000");
}

/// A file whose container files go to a folder elsewhere on the disk:
/// named in a warning and left alone, unless given with
/// `--container-folder`.
#[test]
fn container_folders_elsewhere_are_given_on_the_command_line() {
    let root = std::env::temp_dir().join(format!("basecraft-cfolder-{}", std::process::id()));
    let (dir, elsewhere) = (root.join("db"), root.join("elsewhere"));
    std::fs::create_dir_all(&dir).unwrap();
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fmp12/tests/fixtures/secure/plain/sec.fmp12"
    );
    let mut b = std::fs::read(fixture).unwrap();
    let table = engine::Database::load(&fmp12::File::from_bytes(b.clone()).unwrap())
        .unwrap()
        .tables[0]
        .name
        .clone();
    let base = format!("{}/", elsewhere.display()).replace('\\', "/");
    fmstore::containers::set_base_folder(&mut b, Some(&base), Layout::default()).unwrap();
    let (db, new) = (dir.join("sec.fmp12"), dir.join("new.txt"));
    std::fs::write(&db, b).unwrap();
    std::fs::write(&new, "a new file").unwrap();
    let value = format!("Photo=@{}", new.display());
    let args = ["new", db.to_str().unwrap(), &table, &value, "--in-place"];
    let o = output(&args);
    let warned = |o: &std::process::Output| {
        String::from_utf8_lossy(&o.stderr).contains("--container-folder")
    };
    assert!(o.status.success() && warned(&o), "{o:?}");
    assert!(!elsewhere.exists());
    // Another content: the first one is in the database.
    std::fs::write(&new, "another file").unwrap();
    let flag = ["--container-folder", elsewhere.to_str().unwrap()];
    let o = output(&[&args[..], &flag].concat());
    assert!(o.status.success() && !warned(&o), "{o:?}");
    assert!(elsewhere.exists());
    std::fs::remove_dir_all(&root).unwrap();
}
