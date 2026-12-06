//! STO-05 v1.0 vectors and observations (§2, §3) on synthetic files, in
//! memory ([`MemIo`], which records the write order) and once on disk.
//! Run with `--nocapture` to see the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use common::{PAGE, Tally, build, get_u32, loc_de_order};
use fmstore::header::{Header, max_page_stamp};
use fmstore::pages::check_links;
use fmstore::session::{IoOp, MemIo, Session, SessionError};
use fmstore::tree::{Item, ItemKey, build_items, scan_items};
use fmstore::update::{Layout, check_layout, put};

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
    f[0x801..0x80A]
        .iter()
        .fold(0, |a, &b| (a << 8) | u128::from(b))
}

fn stamp(f: &[u8], p: u32) -> u32 {
    get_u32(f, p, 0x10)
}

/// Changes one data byte of page `p` (the synthetic leaves hold 0xAA).
fn touch(f: &mut [u8], p: u32, b: u8) {
    f[p as usize * PAGE + 0x30] = b;
}

/// A 100-page file like `sto5` (§3): one level, chain in the STO-02 order
/// (ascending keys: 2, 7, 8 … 99, 6, 5, 4, 3), stamps up to `counter`.
fn sto5(counter: u32) -> Vec<u8> {
    build(100, &loc_de_order(100), counter, None)
}

fn open(f: &[u8]) -> Session<MemIo> {
    ok(Session::open(MemIo::new(f.to_vec())))
}

fn edit(pages: &[u32], b: u8) -> impl FnOnce(&mut Vec<u8>) -> Result<(), ()> + '_ {
    move |f| {
        for &p in pages {
            touch(f, p, b);
        }
        Ok(())
    }
}

/// Bytes that differ between two pages of equal length.
fn diff(a: &[u8], b: &[u8], p: u32) -> Vec<usize> {
    let o = p as usize * PAGE;
    (0..PAGE).filter(|&i| a[o + i] != b[o + i]).collect()
}

fn writes_after(io: &MemIo, from: usize) -> Vec<u32> {
    io.log[from..]
        .iter()
        .filter_map(|op| match op {
            IoOp::Write(p) => Some(*p),
            _ => None,
        })
        .collect()
}

#[test]
fn sto05_vectors() {
    let mut t = Tally::default();
    let s0 = sto5(0x38A6);

    // S0 = S1: opening writes nothing; closing an untouched file neither.
    let s = open(&s0);
    t.check(
        "S1-open",
        s.io().log.is_empty() && s.io().bytes == s0,
        || format!("{:?}", s.io().log),
    );
    t.check("S1-recovery-none", s.recovery().is_none(), String::new);
    let io = ok(s.close());
    t.check(
        "S1-close-untouched",
        io.log.is_empty() && io.bytes == s0,
        || format!("{:?}", io.log),
    );

    // S2: commit E1 changes pages 53–57: written at once, in place.
    let mut s = open(&s0);
    ok(s.commit(edit(&[57, 55, 53, 56, 54], 0x01)));
    let d = s.io().bytes.clone();
    t.check(
        "S2-log",
        s.io().log
            == [
                IoOp::Write(0),
                IoOp::Sync,
                IoOp::Write(53),
                IoOp::Write(54),
                IoOp::Write(55),
                IoOp::Write(56),
                IoOp::Write(57),
                IoOp::Sync,
            ],
        || format!("{:?}", s.io().log),
    );
    t.check(
        "S2-page0-flag-only",
        diff(&s0, &d, 0) == [0x800] && flag(&d) == 0 && counter(&d) == 0x38A6,
        || format!("{:?}", diff(&s0, &d, 0)),
    );
    let st: Vec<u32> = (53..=57).map(|p| stamp(&d, p)).collect();
    t.check(
        "S2-stamps",
        st.windows(2).all(|w| w[0] < w[1]) && st[0] > 0x38A6,
        || format!("{st:x?}"),
    );
    t.check(
        "S2-in-place",
        d.len() == s0.len()
            && (53..=57).all(|p| {
                diff(&s0, &d, p)
                    .iter()
                    .all(|&i| (0x10..0x14).contains(&i) || i == 0x30)
            })
            && (1..100)
                .filter(|p| !(53..=57).contains(p))
                .all(|p| diff(&s0, &d, p).is_empty()),
        String::new,
    );

    // S3, S4: nothing written later; a commit with no change writes nothing.
    let n = s.io().log.len();
    ok(s.commit(|_| Ok::<(), ()>(())));
    ok(s.commit(|f| {
        f[53 * PAGE + 0x10] ^= 0xFF; // a stamp alone is no change
        f[0x801] = 0x77; // page 0 of the copy is ignored
        Ok::<(), ()>(())
    }));
    t.check(
        "S3-S4-nothing-later",
        s.io().log.len() == n && s.io().bytes == d,
        || format!("{:?}", &s.io().log[n..]),
    );

    // S5: an edit that is not committed (fails) writes nothing.
    let r = s.commit(|f| {
        touch(f, 53, 0x02);
        Err::<(), _>("left open")
    });
    t.check(
        "S5-uncommitted",
        matches!(r, Err(SessionError::Edit("left open")))
            && s.io().log.len() == n
            && s.image() == d.as_slice(),
        String::new,
    );

    // S6: commit E4 rewrites 53–57 again, every stamp above all previous;
    // page 0 is not written again.
    let before = max_page_stamp(s.image());
    ok(s.commit(edit(&[53, 54, 55, 56, 57], 0x03)));
    let d6 = s.io().bytes.clone();
    t.check(
        "S6-stamps-above",
        writes_after(s.io(), n) == [53, 54, 55, 56, 57]
            && (53..=57).all(|p| stamp(&d6, p) > before)
            && flag(&d6) == 0
            && counter(&d6) == 0x38A6,
        || format!("{:?}", writes_after(s.io(), n)),
    );
    t.check(
        "S6-counter-in-memory",
        s.counter() == u128::from(max_page_stamp(&d6)),
        || format!("{:x}", s.counter()),
    );

    // §2.2: within one commit, stamps go from the lowest keys to the
    // highest, not by page number. Ascending keys: 2, 7, …, 99, 6, 5, 4, 3.
    let n = s.io().log.len();
    ok(s.commit(edit(&[3, 5, 7, 2, 99], 0x04)));
    let order = writes_after(s.io(), n);
    let d = s.io().bytes.clone();
    t.check(
        "S2-key-order",
        order == [2, 7, 99, 5, 3] && order.windows(2).all(|w| stamp(&d, w[0]) < stamp(&d, w[1])),
        || format!("{order:?}"),
    );

    // S8: close. Session data on page 2 (changed) and 60–64 (rewritten
    // unchanged); each gets old stamp + (new − old); page 0 last.
    let old: BTreeMap<u32, u32> = [2, 60, 61, 62, 63, 64]
        .iter()
        .map(|&p| (p, stamp(&d, p)))
        .collect();
    let used = s.counter();
    let n = s.io().log.len();
    let io = ok(s.close_with(|f| {
        touch(f, 2, 0x0A); // 🔸 the `02 09` byte +1 per session
        Ok::<_, ()>(vec![60, 61, 62, 63, 64])
    }));
    let d8 = io.bytes.clone();
    let delta = used + 1 - 0x38A6;
    t.check(
        "S8-order",
        io.log[n..]
            == [
                IoOp::Write(2),
                IoOp::Write(60),
                IoOp::Write(61),
                IoOp::Write(62),
                IoOp::Write(63),
                IoOp::Write(64),
                IoOp::Sync,
                IoOp::Write(0),
                IoOp::Sync,
            ],
        || format!("{:?}", &io.log[n..]),
    );
    t.check(
        "S8-restamp",
        old.iter()
            .all(|(&p, &s)| u128::from(stamp(&d8, p)) == u128::from(s) + delta),
        String::new,
    );
    t.check(
        "S8-header",
        flag(&d8) == 0xAC
            && counter(&d8) == u128::from(max_page_stamp(&d8))
            && diff(&s0, &d8, 0)
                .iter()
                .all(|&i| (0x800..0x80A).contains(&i)),
        || format!("{:x}", counter(&d8)),
    );
    t.check(
        "S8-opens",
        Header::open(&d8).is_ok() && check_links(&d8).is_ok(),
        String::new,
    );

    // C1: the process ends right after a commit (counter 39A3, stamps then
    // up to 39E4 = 14820).
    let c0 = sto5(0x39A3);
    let mut s = open(&c0);
    let pages: Vec<u32> = (2..=66).collect(); // 65 stamps: 39A4 … 39E4
    ok(s.commit(edit(&pages, 0xE2))); // `edit2`
    let c1 = s.abandon().bytes;
    t.check(
        "C1-state",
        flag(&c1) == 0 && counter(&c1) == 0x39A3 && max_page_stamp(&c1) == 0x39E4,
        || format!("{:x} {:x}", counter(&c1), max_page_stamp(&c1)),
    );

    // C3: reopening checks 99 blocks, restarts from 14820, writes nothing.
    let s = open(&c1);
    let lines = s.recovery().map(|r| {
        r.log_lines()
            .into_iter()
            .map(|l| (l.code, l.message))
            .collect::<Vec<_>>()
    });
    t.check(
        "C3-recovery",
        s.recovery()
            .is_some_and(|r| r.blocks == 99 && r.max_stamp == 14820 && r.check.ok())
            && s.counter() == 14820,
        || format!("{:?}", s.recovery()),
    );
    t.check(
        "C3-log-text",
        lines.as_ref().is_some_and(|l| {
            l.iter().map(|(c, m)| (*c, m.as_str())).collect::<Vec<_>>()
                == [
                    (0, "*** Contrôle de cohérence démarré sur un fichier incorrectement fermé, 99 bloc(s) à contrôler au total"),
                    (0, "Réinitialiser numéro de séquence de bloc maximum à 14820"),
                    (0, "*** Contrôle de cohérence terminé, 99 bloc(s) contrôlé(s)"),
                ]
        }),
        || format!("{lines:?}"),
    );
    t.check(
        "C3-writes-nothing",
        s.io().log.is_empty() && s.io().bytes == c1,
        String::new,
    );
    t.check(
        "C1-data-survived",
        (2..=66).all(|p| s.image()[p as usize * PAGE + 0x30] == 0xE2),
        String::new,
    );

    // C4: the next clean close goes on from the reset value.
    let io = ok(s.close_with(|f| {
        touch(f, 2, 0x0B);
        Ok::<_, ()>(vec![60, 61, 62, 63, 64])
    }));
    let c4 = io.bytes.clone();
    t.check(
        "C4-close",
        flag(&c4) == 0xAC
            && counter(&c4) > 0x39E4
            && counter(&c4) == u128::from(max_page_stamp(&c4))
            && io.log.last() == Some(&IoOp::Sync)
            && io.writes().last() == Some(&0),
        || format!("{:x}", counter(&c4)),
    );

    // Flag 00 and no session data: close still writes page 0 (AC), last.
    let io = ok(open(&c1).close());
    t.check(
        "C4-close-no-data",
        io.writes() == [0] && flag(&io.bytes) == 0xAC && counter(&io.bytes) == 0x39E4,
        || format!("{:?}", io.log),
    );

    // §2.5: a flag-00 file whose header counter is above every stamp keeps
    // it (spec silent; no stamp is reused).
    let mut z = sto5(0x500);
    z[0x800] = 0;
    z[0x806..0x80A].copy_from_slice(&0x900u32.to_be_bytes());
    let s = open(&z);
    t.check(
        "C3-counter-not-lowered",
        s.counter() == 0x900 && s.recovery().is_some_and(|r| r.max_stamp == 0x500),
        || format!("{:x}", s.counter()),
    );

    s7_new_record(&mut t);
    on_disk(&mut t);
    t.report("STO-05");
}

/// S7: a commit made with the crate's whole-file writer ([`put`]): a new
/// record, enough to grow the file. The session writes the same tree as
/// the offline path, in place, page 0 flag only.
fn s7_new_record(t: &mut Tally) {
    let seg = |s: &[&[u8]]| s.iter().map(|k| k.to_vec()).collect::<Vec<_>>();
    let mut items: Vec<Item> = vec![(ItemKey::marker(seg(&[&[5]])), vec![])];
    for r in 0..120u16 {
        items.push((
            ItemKey::value(seg(&[&[5], &[1], &r.to_be_bytes(), &[1]])),
            vec![r as u8; 300],
        ));
    }
    let base = ok(build_items(Header::new(0x38A6), &items, Layout::default()));
    // A new record of three 3000-byte fields among the others: splits.
    let rec = |f: &mut Vec<u8>| {
        for k in 2..=4u8 {
            let key = ItemKey::value(seg(&[&[5], &[1], &60u16.to_be_bytes(), &[k]]));
            put(f, key, vec![k; 3000], Layout::default())?;
        }
        Ok::<(), fmstore::update::UpdateError>(())
    };
    let mut offline = base.clone();
    ok(rec(&mut offline));
    // The pages the offline path changed, stamps aside.
    let expected: Vec<u32> = (1..(offline.len() / PAGE) as u32)
        .filter(|&p| {
            let o = p as usize * PAGE;
            base.get(o..o + PAGE).is_none_or(|b| {
                b[..0x10] != offline[o..o + 0x10] || b[0x14..] != offline[o + 0x14..o + PAGE]
            })
        })
        .collect();

    let mut s = open(&base);
    ok(s.commit(rec));
    let d = s.io().bytes.clone();
    let same_tree = ok(scan_items(&d)) == ok(scan_items(&offline));
    t.check(
        "S7-same-as-offline",
        same_tree && d.len() == offline.len() && d.len() > base.len(),
        || format!("{} {} {}", d.len(), offline.len(), base.len()),
    );
    let mut written = s.io().writes();
    written.retain(|&p| p != 0);
    t.check(
        "S7-pages",
        {
            let mut w = written.clone();
            w.sort_unstable();
            w == expected
        },
        || format!("{written:?} vs {expected:?}"),
    );
    t.check(
        "S7-page0-flag-only",
        diff(&base, &d, 0) == [0x800] && counter(&d) == counter(&base),
        || format!("{:?}", diff(&base, &d, 0)),
    );
    t.check(
        "S7-stamps-above",
        written
            .iter()
            .all(|&p| stamp(&d, p) > max_page_stamp(&base)),
        String::new,
    );
    let io = ok(s.close());
    t.check(
        "S7-closed-valid",
        Header::open(&io.bytes).is_ok()
            && check_layout(&io.bytes).is_ok_and(|v| v.is_empty())
            && flag(&io.bytes) == 0xAC
            && counter(&io.bytes) == u128::from(max_page_stamp(&io.bytes)),
        String::new,
    );
}

/// §2.3: no file other than the database is created, on a real file.
fn on_disk(t: &mut Tally) {
    let dir = std::env::temp_dir().join(format!("fmstore-sto05-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    ok(std::fs::create_dir_all(&dir));
    let path = dir.join("sto5.fmp12");
    ok(std::fs::write(&path, sto5(0x38A6)));

    let mut s = ok(Session::open_path(&path));
    ok(s.commit(edit(&[53], 0x05)));
    let mid = ok(std::fs::read(&path));
    let io = ok(s.close());
    drop(io);
    let end = ok(std::fs::read(&path));
    let names: Vec<_> = ok(std::fs::read_dir(&dir))
        .filter_map(|e| e.ok().map(|e| e.file_name()))
        .collect();
    t.check(
        "disk-commit-at-once",
        flag(&mid) == 0 && mid[53 * PAGE + 0x30] == 0x05,
        String::new,
    );
    t.check(
        "disk-close",
        flag(&end) == 0xAC && counter(&end) == u128::from(max_page_stamp(&end)),
        String::new,
    );
    t.check("disk-no-side-files", names == ["sto5.fmp12"], || {
        format!("{names:?}")
    });
    let s = ok(Session::open_path(&path));
    t.check("disk-reopen-clean", s.recovery().is_none(), String::new);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}
