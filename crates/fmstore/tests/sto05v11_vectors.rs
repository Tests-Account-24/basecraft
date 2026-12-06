//! STO-05 v1.1 vectors T01–T13 (§2.4.1, §2.4.2) on synthetic files,
//! through `fmstore::session` (in memory and on disk) and
//! `recover_at_open`. The app's open path is tested in `crates/app`.
#![allow(clippy::panic)]

mod common;

use std::path::Path;

use common::{PAGE, build, loc_de_order, set_u32};
use fmstore::header::{Header, max_page_stamp};
use fmstore::recover::{self, LogTime};
use fmstore::runtime::{FileSystem, RealFs};
use fmstore::session::{
    IoOp, MemIo, PageIo, Recovery, Session, SessionError, damaged_alert, recover_at_open,
};
use fmstore::tree::{Item, ItemKey, build_items, scan_items};
use fmstore::update::{Layout, put};

const AT: LogTime = LogTime {
    year: 2026,
    month: 12,
    day: 6,
    hour: 12,
    minute: 0,
    second: 0,
    millis: 0,
    offset_minutes: 60,
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn flag(f: &[u8]) -> u8 {
    f[0x800]
}

fn counter(f: &[u8]) -> u128 {
    ok(Header::parse(f)).counter()
}

/// A 100-page file closed cleanly, stamps rising to `0x2E674` on page 99.
fn clean() -> Vec<u8> {
    build(100, &loc_de_order(100), 0x2E674, None)
}

/// T09's file: [`clean`] with only the flag set to `00`.
fn t09() -> Vec<u8> {
    let mut f = clean();
    f[0x800] = 0;
    f
}

fn lines(r: &Recovery) -> Vec<(u16, String)> {
    r.log_lines()
        .into_iter()
        .map(|l| (l.code, l.message))
        .collect()
}

fn started(n: usize) -> (u16, String) {
    (
        0,
        format!(
            "*** Contrôle de cohérence démarré sur un fichier incorrectement fermé, {n} bloc(s) à contrôler au total"
        ),
    )
}

fn reset(m: u32) -> (u16, String) {
    (
        0,
        format!("Réinitialiser numéro de séquence de bloc maximum à {m}"),
    )
}

fn done(n: usize) -> (u16, String) {
    (
        0,
        format!("*** Contrôle de cohérence terminé, {n} bloc(s) contrôlé(s)"),
    )
}

fn failed() -> (u16, String) {
    (805, "ECHEC du contrôle de cohérence, erreur 805".into())
}

/// A folder where new files cannot be created (T13).
struct NoCreate;
impl FileSystem for NoCreate {
    fn is_file(&self, _: &Path) -> bool {
        false
    }
}

/// A file that stops taking writes after `left` of them: the process ends.
struct Ends {
    io: MemIo,
    left: usize,
}
impl PageIo for Ends {
    fn read_all(&mut self) -> std::io::Result<Vec<u8>> {
        self.io.read_all()
    }
    fn write_page(&mut self, n: u32, page: &[u8]) -> std::io::Result<()> {
        if self.left == 0 {
            return Err(std::io::Error::other("process ended"));
        }
        self.left -= 1;
        self.io.write_page(n, page)
    }
    fn set_page_count(&mut self, pages: usize) -> std::io::Result<()> {
        self.io.set_page_count(pages)
    }
    fn sync(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("fmstore-sto05v11-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    ok(std::fs::create_dir_all(&dir));
    dir
}

/// A file of 120 records, and an edit that adds a large one (the file
/// grows), as T01's 640 000-character commit.
fn records() -> Vec<u8> {
    let seg = |s: &[&[u8]]| s.iter().map(|k| k.to_vec()).collect::<Vec<_>>();
    let mut items: Vec<Item> = vec![(ItemKey::marker(seg(&[&[5]])), vec![])];
    for r in 0..120u16 {
        items.push((
            ItemKey::value(seg(&[&[5], &[1], &r.to_be_bytes(), &[1]])),
            vec![r as u8; 300],
        ));
    }
    ok(build_items(Header::new(0x2E674), &items, Layout::default()))
}

fn big(f: &mut Vec<u8>) -> Result<(), fmstore::update::UpdateError> {
    let seg = |s: &[&[u8]]| s.iter().map(|k| k.to_vec()).collect::<Vec<_>>();
    for k in 2..=6u8 {
        let key = ItemKey::value(seg(&[&[5], &[1], &60u16.to_be_bytes(), &[k]]));
        put(f, key, vec![k; 3000], Layout::default())?;
    }
    Ok(())
}

/// T01, T02: a commit that grows the file, then a clean close.
#[test]
fn t01_t02_large_commit() {
    let base = records();
    let dir = temp("t01");
    let path = dir.join("s6.fmp12");
    ok(std::fs::write(&path, &base));
    let mut s = ok(Session::open_path(&path));
    ok(s.commit(big));
    let mid = ok(std::fs::read(&path));
    // Flag 00 with the first page, header counter unchanged, old pages
    // in place (same numbers), new pages appended at the end.
    assert_eq!(flag(&mid), 0);
    assert_eq!(counter(&mid), counter(&base));
    assert!(mid.len() > base.len());
    assert_eq!(mid[..0x800], base[..0x800]);
    let names: Vec<_> = ok(std::fs::read_dir(&dir))
        .filter_map(|e| e.ok().map(|e| e.file_name()))
        .collect();
    assert_eq!(names, ["s6.fmp12"], "no other file during the commit");
    drop(ok(s.close()));
    let end = ok(std::fs::read(&path));
    assert_eq!(flag(&end), 0xAC);
    assert_eq!(counter(&end), u128::from(max_page_stamp(&end)));
    let _ = std::fs::remove_dir_all(&dir);

    // In memory: page 0 (the flag) is the first write.
    let mut s = ok(Session::open(MemIo::new(base)));
    ok(s.commit(big));
    assert_eq!(s.io().log.first(), Some(&IoOp::Write(0)));
}

/// T03–T06: the process ends after two pages of a commit; reopening.
#[test]
fn t03_t06_ended_mid_commit() {
    let base = clean();
    let mut s = ok(Session::open(Ends {
        io: MemIo::new(base.clone()),
        left: 3, // page 0, then two pages
    }));
    let edit = |f: &mut Vec<u8>| {
        for p in [56u32, 57, 58, 59] {
            f[p as usize * PAGE + 0x30] ^= 0x01;
        }
        Ok::<_, ()>(())
    };
    assert!(s.commit(edit).is_err());
    let t03 = s.abandon().io.bytes;
    // T03: flag 00, counter unchanged, two pages above it, no new pages.
    assert_eq!(flag(&t03), 0);
    assert_eq!(counter(&t03), 0x2E674);
    assert_eq!(t03.len(), base.len());
    let above: Vec<u32> = (1..100)
        .filter(|&p| common::get_u32(&t03, p, 0x10) > 0x2E674)
        .collect();
    assert_eq!(above.len(), 2);
    let m = max_page_stamp(&t03);

    // T04: no alert; the three lines, reset to the half-written page's stamp.
    let r = Recovery::of(&t03).unwrap_or_else(|| panic!("flag 00 is checked"));
    assert!(r.ok());
    assert_eq!(lines(&r), [started(99), reset(m), done(99)]);
    let s = ok(Session::open(MemIo::new(t03.clone())));
    assert_eq!(s.counter(), u128::from(m));
    assert!(scan_items(s.image()).is_ok(), "the file stays usable");
    // T05: opening and idling write nothing.
    assert!(s.io().log.is_empty());
    assert_eq!(s.io().bytes, t03);

    // T06: a commit goes on just above the reset value, then a clean close.
    let mut s = s;
    ok(s.commit(|f| {
        f[60 * PAGE + 0x30] ^= 0x02;
        Ok::<_, ()>(())
    }));
    assert_eq!(common::get_u32(s.image(), 60, 0x10), m + 1);
    let end = ok(s.close()).bytes;
    assert_eq!(flag(&end), 0xAC);
    assert_eq!(counter(&end), u128::from(max_page_stamp(&end)));
    assert!(Recovery::of(&end).is_none());
}

/// T07: the process ends before any write: unchanged, `AC`, no check.
#[test]
fn t07_ended_before_any_write() {
    let base = clean();
    let mut s = ok(Session::open(Ends {
        io: MemIo::new(base.clone()),
        left: 0,
    }));
    assert!(
        s.commit(|f| {
            f[56 * PAGE + 0x30] ^= 1;
            Ok::<_, ()>(())
        })
        .is_err()
    );
    let f = s.abandon().io.bytes;
    assert_eq!(f, base);
    let dir = temp("t07");
    let path = dir.join("t07.fmp12");
    assert!(recover_at_open(&mut RealFs, &path, &f, AT).is_none());
    assert!(!recover::log_path(&path).exists(), "no log");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T08: a clean file opened and closed with no commit: nothing written,
/// not even session data.
#[test]
fn t08_no_commit_writes_nothing() {
    let base = clean();
    let s = ok(Session::open(MemIo::new(base.clone())));
    let mut called = false;
    let io = ok(s.close_with(|f| {
        called = true;
        f[2 * PAGE + 0x30] ^= 1;
        Ok::<_, ()>(vec![60, 61])
    }));
    assert!(!called, "no session data");
    assert!(io.log.is_empty());
    assert_eq!(io.bytes, base);
}

/// T09: only the flag set to `00`, counter = largest stamp: the
/// « Réinitialiser » line is still written; the clean close writes `AC`.
#[test]
fn t09_reset_line_always() {
    let f = t09();
    let dir = temp("t09");
    let path = dir.join("t09.fmp12");
    ok(std::fs::write(&path, &f));
    let r = recover_at_open(&mut RealFs, &path, &f, AT).unwrap_or_else(|| panic!("checked"));
    assert_eq!(lines(&r), [started(99), reset(190068), done(99)]);
    let log = ok(std::fs::read_to_string(recover::log_path(&path)));
    assert!(
        log.contains("t09.fmp12\t0\tRéinitialiser numéro de séquence de bloc maximum à 190068\r\n")
    );
    let s = ok(Session::open_path(&path));
    assert_eq!(ok(std::fs::read(&path)), f, "the check writes nothing");
    drop(ok(s.close()));
    let end = ok(std::fs::read(&path));
    assert_eq!(flag(&end), 0xAC);
    assert!(counter(&end) >= 0x2E674);
    let _ = std::fs::remove_dir_all(&dir);
}

fn damaged(name: &str, f: &[u8], want: &[(u16, String)]) {
    let r = Recovery::of(f).unwrap_or_else(|| panic!("checked"));
    assert!(!r.ok());
    assert_eq!(lines(&r), want);
    // Not opened, not written.
    let mut io = MemIo::new(f.to_vec());
    let before = io.read_all().ok();
    match Session::open(io) {
        Err(SessionError::Damaged(d)) => assert_eq!(*d, r),
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("a damaged file opened"),
    }
    assert_eq!(before.as_deref(), Some(f));
    let dir = temp(name);
    let path = dir.join("s6.fmp12");
    ok(std::fs::write(&path, f));
    assert!(recover_at_open(&mut RealFs, &path, f, AT).is_some_and(|r| !r.ok()));
    assert!(Session::open_path(&path).is_err());
    assert_eq!(ok(std::fs::read(&path)), f, "file not written");
    let log = ok(std::fs::read_to_string(recover::log_path(&path)));
    assert!(log.ends_with("s6.fmp12\t805\tECHEC du contrôle de cohérence, erreur 805\r\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// T10: 400 data bytes overwritten on the page with the largest stamp.
#[test]
fn t10_structure_damage() {
    let mut f = t09();
    let o = 99 * PAGE + 0x14;
    f[o..o + 400].fill(0xFF);
    damaged(
        "t10",
        &f,
        &[
            started(99),
            (8440, "ERREUR : page 99, structure incorrecte".into()),
            reset(190067),
            failed(),
        ],
    );
    assert_eq!(
        damaged_alert("s6.fmp12"),
        "“s6.fmp12” ne peut être ouvert car il est endommagé. Utilisez la commande Récupérer pour récupérer le fichier."
    );
}

/// T11: page 57's next link set to a page that does not exist.
#[test]
fn t11_link_damage() {
    let mut f = t09();
    set_u32(&mut f, 57, 0x04, 9999);
    damaged(
        "t11",
        &f,
        &[
            started(99),
            reset(190068),
            (8436, "ERREUR : page 0, niveau physique 0 incorrect".into()),
            failed(),
        ],
    );
}

/// T12: a read-only file: the check runs and logs, nothing is written to
/// it at opening or at close.
#[test]
fn t12_read_only_file() {
    let f = t09();
    let dir = temp("t12");
    let path = dir.join("t12.fmp12");
    ok(std::fs::write(&path, &f));
    let mut perm = ok(std::fs::metadata(&path)).permissions();
    perm.set_readonly(true);
    ok(std::fs::set_permissions(&path, perm.clone()));
    let r = recover_at_open(&mut RealFs, &path, &f, AT);
    assert!(r.is_some_and(|r| r.ok()), "no alert");
    assert!(recover::log_path(&path).exists(), "log written");
    // No session opens for writing (root on Unix ignores the attribute).
    let opened = Session::open_path(&path).is_ok();
    assert!(
        !(opened && cfg!(windows)),
        "a read-only file opened for writing"
    );
    assert_eq!(ok(std::fs::read(&path)), f);
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    ok(std::fs::set_permissions(&path, perm));
    let _ = std::fs::remove_dir_all(&dir);
}

/// T13: a folder where the log cannot be created: the check runs with no
/// log; the clean close writes `AC` and a counter from the reset value.
#[test]
fn t13_no_log_folder() {
    let f = t09();
    let dir = temp("t13");
    let path = dir.join("t13.fmp12");
    ok(std::fs::write(&path, &f));
    assert!(recover_at_open(&mut NoCreate, &path, &f, AT).is_some_and(|r| r.ok()));
    assert!(!recover::log_path(&path).exists());
    let s = ok(Session::open_path(&path));
    drop(ok(s.close()));
    let end = ok(std::fs::read(&path));
    assert_eq!(flag(&end), 0xAC);
    assert!(counter(&end) >= 0x2E674);
    let _ = std::fs::remove_dir_all(&dir);
}
