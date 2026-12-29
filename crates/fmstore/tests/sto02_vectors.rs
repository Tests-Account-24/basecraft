//! STO-02 v1.1 §3 test vectors, on synthetic buffers built from the spec.
//!
//! Base: a 54-page `loc_de.fmp12`-like file whose page 10 has next 9 and
//! previous 11 (§3 method), with a real page-1 index (`common::build`).
//! "Opens" means `Header::open` accepts it, finding the referenced pages
//! through that index; "when used" means
//! `Page::read`. Link damage is reported only by the optional
//! `check_links`. Run with `--nocapture` to see the summary.
#![allow(clippy::panic)]

mod common;

use common::{FREE, PAGE, Tally, base, build, get_u32, loc_de_order, set_u16, set_u32};
use fmstore::header::{Damage, Header, HeaderError, max_page_stamp};
use fmstore::pages::{ChainError, Page, Writer, chain, check_links, first_chain_page, page_count};
use fmstore::tree::build as build_tree;

const N: u32 = 54;

#[derive(Debug, PartialEq)]
enum Want {
    Opens,
    Refused(HeaderError),
}
use Want::*;
const RECOVER: Want = Refused(HeaderError::Damaged(Damage::NeedsRecovery));
const ACCESS: Want = Refused(HeaderError::Damaged(Damage::AccessPermissions));

type Alter = Box<dyn Fn(&mut Vec<u8>)>;

/// One §3.1 row: alteration, opening result, and what the optional link
/// check should say (`Some(true)` = links consistent, `Some(false)` =
/// reported, `None` = not asserted).
struct Row {
    id: &'static str,
    alter: Alter,
    open: Want,
    links_ok: Option<bool>,
    /// Page 10 when used: `Some(true)` = reads fine, `Some(false)` =
    /// *Récupérer*, `None` = not asserted.
    used_ok: Option<bool>,
}

fn row(id: &'static str, alter: Alter, open: Want, links_ok: Option<bool>) -> Row {
    Row {
        id,
        alter,
        open,
        links_ok,
        used_ok: None,
    }
}

fn u32_at(page: u32, at: usize, v: u32) -> Alter {
    Box::new(move |f| set_u32(f, page, at, v))
}

fn vectors() -> Vec<Row> {
    vec![
        row("K00", Box::new(|_| {}), Opens, Some(true)),
        // 10 → 9 → 8: skip 9.
        row("K01", u32_at(10, 4, 8), Opens, Some(false)),
        row("K02", u32_at(10, 8, 20), Opens, Some(false)),
        row("K03", u32_at(10, 4, 0), Opens, Some(false)),
        row("K04", u32_at(10, 4, 999), Opens, Some(false)),
        Row {
            used_ok: Some(false),
            ..row(
                "K05",
                Box::new(|f| set_u16(f, 10, 0x0E, FREE + 8)),
                Opens,
                Some(true),
            )
        },
        Row {
            used_ok: Some(true),
            ..row("K06", u32_at(10, 0x10, 0x00FF_FFFF), Opens, Some(true))
        },
        Row {
            used_ok: Some(true),
            ..row("K07", u32_at(10, 0, 1), Opens, Some(true))
        },
        row("K08", u32_at(1, 8, N - 2), Opens, Some(false)),
        row("K09", Box::new(|f| set_u16(f, 1, 0x0C, 0)), RECOVER, None),
        Row {
            used_ok: Some(false),
            ..row(
                "K10",
                Box::new(|f| f[10 * PAGE..11 * PAGE].fill(0)),
                Opens,
                Some(false),
            )
        },
        Row {
            used_ok: Some(true),
            ..row(
                "K11",
                Box::new(|f| f[10 * PAGE + 0x100] ^= 0xFF),
                Opens,
                Some(true),
            )
        },
        row(
            "K12",
            Box::new(|f| {
                let p12 = f[12 * PAGE..13 * PAGE].to_vec();
                f.copy_within(13 * PAGE..14 * PAGE, 12 * PAGE);
                f[13 * PAGE..14 * PAGE].copy_from_slice(&p12);
            }),
            Opens,
            Some(false),
        ),
        row(
            "K13",
            Box::new(|f| f.truncate(f.len() - PAGE)),
            ACCESS,
            None,
        ),
        row("K14", u32_at(3, 8, 2), Opens, Some(false)),
        row("K15", u32_at(2, 4, 3), Opens, Some(false)),
        row(
            "K16",
            Box::new(|f| set_u16(f, 10, 0x0E, 0)),
            Opens,
            Some(true),
        ),
        row(
            "K17",
            Box::new(|f| set_u16(f, 10, 0x0E, 4076)),
            Opens,
            Some(true),
        ),
        row(
            "K18",
            Box::new(|f| f[PAGE + 0x100] ^= 0xFF),
            Opens,
            Some(true),
        ),
        row(
            "M07",
            Box::new(|f| f.extend_from_slice(&[0; 100])),
            Opens,
            Some(true),
        ),
        row("M10", u32_at(1, 8, N + 5), Opens, Some(false)),
        // STO-01 vectors that §2.5 assigns to this milestone.
        row(
            "C16",
            Box::new(|f| f[PAGE..2 * PAGE].fill(0)),
            RECOVER,
            None,
        ),
        row(
            "C09",
            Box::new(|f| f.truncate(f.len() - 1000)),
            ACCESS,
            None,
        ),
        row(
            "M13",
            Box::new(|f| {
                f.truncate(f.len() - PAGE);
                f.extend_from_slice(&[0; 100]);
            }),
            ACCESS,
            None,
        ),
        row(
            "M09",
            Box::new(|f| {
                f[PAGE..2 * PAGE].fill(0);
                f.truncate(f.len() - 1000);
            }),
            RECOVER,
            None,
        ),
    ]
}

fn begin(f: &mut Vec<u8>) -> Writer<'_> {
    match Writer::begin(f) {
        Ok(w) => w,
        Err(e) => panic!("writer refused base: {e}"),
    }
}

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("{e:?}"),
    }
}

/// Pages whose bytes differ between two files of the same length prefix.
fn changed_pages(a: &[u8], b: &[u8], upto: usize) -> Vec<usize> {
    (1..upto)
        .filter(|&p| a[p * PAGE..(p + 1) * PAGE] != b[p * PAGE..(p + 1) * PAGE])
        .collect()
}

fn chain_ends_at_2(f: &[u8]) -> bool {
    chain(f, 0).last().map(|p| p.number()) == Some(2)
}

#[test]
fn sto02_vectors() {
    let mut t = Tally::default();

    // §3.1 openings, link check, and use.
    for r in vectors() {
        let mut f = base();
        (r.alter)(&mut f);
        let got = match Header::open(&f) {
            Ok(_) => Opens,
            Err(e) => Refused(e),
        };
        let mut ok = got == r.open;
        let mut detail = format!("open: want {:?}, got {got:?}", r.open);
        if let Some(want) = r.links_ok {
            let links = check_links(&f);
            ok &= links.is_ok() == want;
            detail += &format!("; links {links:?}");
        }
        if let Some(want) = r.used_ok {
            let used = Page::read(&f, 10).map(|_| ()).map_err(HeaderError::from);
            ok &= used.is_ok() == want;
            if !want {
                ok &= used == Err(HeaderError::Damaged(Damage::NeedsRecovery));
            }
            detail += &format!("; used {used:?}");
        }
        // Every walk terminates, however damaged the links.
        ok &= chain(&f, 0).count() <= page_count(&f);
        t.check(r.id, ok, || detail);
    }
    t.skip("K05 « Récupérer » while in use: FileMaker detects it by decoding the data area (STO-03, not specified); here it is caught by the zero-tail rule");
    t.skip("K11/K18: FileMaker showed no message on a simple open/close; whether a later use reports them depends on STO-03");

    // Chain walk on the base: one chain, 3 → … → 2, every page 2 … N−1.
    {
        let f = base();
        let walk: Vec<u32> = chain(&f, 0).map(|p| p.number()).collect();
        t.check(
            "§2.3/walk",
            walk == loc_de_order(N) && first_chain_page(&f, 0) == Some(3),
            || format!("{walk:?}"),
        );
    }
    // Walks stop at a cut (K03), beyond the file (K04), on a loop (K15).
    for (id, page, at, v, len) in [
        ("§2.3/walk-K03", 10u32, 4usize, 0u32, 48usize),
        ("§2.3/walk-K04", 10, 4, 999, 48),
        ("§2.3/walk-K15", 2, 4, 3, (N - 2) as usize),
    ] {
        let mut f = base();
        set_u32(&mut f, page, at, v);
        let n = chain(&f, 0).count();
        t.check(id, n == len, || format!("walked {n}"));
    }

    // §3.3 statistics, on the synthetic base.
    {
        let f = base();
        let all_read = (1..N).all(|p| Page::read(&f, p).is_ok());
        let kinds = (1..N).all(|p| {
            Page::at(&f, p).is_some_and(|pg| pg.kind() == u16::from(p == 1) && pg.reserved() == 0)
        });
        let root = Page::at(&f, 1).map(|p| (p.next(), p.last_page()));
        t.check(
            "S/pages",
            all_read && kinds && root == Some((0, N - 1)),
            || format!("read {all_read}, kinds {kinds}, root {root:?}"),
        );
        t.check(
            "S/chain",
            check_links(&f).is_ok() && chain_ends_at_2(&f),
            || "chain".into(),
        );
        let p = Page::at(&f, 10).map(|p| p.data().len());
        t.check("S/data-length", p == Some(4076 - FREE as usize), || {
            format!("{p:?}")
        });
        t.check(
            "S/counter=max-stamp",
            ok(Header::parse(&f)).counter() == u128::from(max_page_stamp(&f)),
            || "counter".into(),
        );
    }

    // X2: about 600 000 bytes appended: 69 → 271 pages, page 1 0x08 68 →
    // 270, still one chain ending at 2, few old pages changed.
    let x2_before = build(69, &loc_de_order(69), 0x2000, None);
    let mut f = x2_before.clone();
    {
        let mut w = begin(&mut f);
        let mut after = 10;
        for i in 0..202u32 {
            after = ok(w.append_page(0, after, &[(i % 251) as u8 + 1; 3000]));
        }
        let flag_during = w.header().flag();
        w.finish();
        let changed = changed_pages(&x2_before, &f, 69);
        let new_ok = (69..271).all(|p| Page::read(&f, p).is_ok_and(|pg| pg.data().len() == 3000));
        t.check(
            "X2",
            page_count(&f) == 271
                && Page::at(&f, 1).map(|p| p.last_page()) == Some(270)
                && check_links(&f).is_ok()
                && chain(&f, 0).count() == 269
                && chain_ends_at_2(&f)
                && new_ok
                && changed.contains(&1)
                && changed.len() <= 8
                && flag_during == 0x00
                && f[0x800] == 0xAC
                && ok(Header::open(&f)).counter() == u128::from(max_page_stamp(&f)),
            || format!("N {}, changed {changed:?}", page_count(&f)),
        );
    }

    // X2b: that content released: the file shrinks back, no free page.
    {
        let mut w = begin(&mut f);
        for _ in 0..202 {
            // Removing 69 each time exercises the move of the last page.
            ok(w.remove_page(69));
        }
        w.finish();
        let walk: Vec<u32> = chain(&f, 0).map(|p| p.number()).collect();
        t.check(
            "X2b",
            page_count(&f) == 69
                && f.len() == 69 * PAGE
                && Page::at(&f, 1).map(|p| p.last_page()) == Some(68)
                && check_links(&f).is_ok()
                && walk == loc_de_order(69)
                && ok(Header::open(&f)).counter() == u128::from(max_page_stamp(&f)),
            || format!("N {}, walk {walk:?}", page_count(&f)),
        );
    }
    t.skip("X2b exact size 71 (two pages more than before X2): those pages hold record content (STO-03); the rule tested is shrink-to-fit with no free page");

    // X3: a table deleted: 69 → 67 pages, 65 in the chain, first page
    // changes (here 62 → another page).
    {
        let mut order = vec![62];
        order.extend((3..69).filter(|&p| p != 62));
        order.push(2);
        let mut f = build(69, &order, 0x3000, None);
        let mut w = begin(&mut f);
        let moved_a = ok(w.remove_page(62));
        let moved_b = ok(w.remove_page(30));
        w.finish();
        let first = first_chain_page(&f, 0);
        t.check(
            "X3",
            page_count(&f) == 67
                && Page::at(&f, 1).map(|p| p.last_page()) == Some(66)
                && check_links(&f).is_ok()
                && chain(&f, 0).count() == 65
                && chain_ends_at_2(&f)
                && first.is_some_and(|p| p != 62)
                && moved_a == Some((68, 62))
                && moved_b == Some((67, 30)),
            || format!("N {}, first {first:?}", page_count(&f)),
        );
    }

    // F3: counter 0xFFFFFFFF, a record written: header 01 00000036;
    // rewritten pages carry 0x30, 0x35, 0x36 (low 32 bits), older pages
    // keep 0x08C4. Stamps are compared modulo 2^32.
    {
        let mut f = base();
        f[0x806..0x80A].copy_from_slice(&[0xFF; 4]);
        let mut h = ok(Header::parse(&f));
        h.begin_write();
        h.set_counter(0x01_0000_002F);
        let mut stamps = vec![];
        for (p, jump) in [(2u32, None), (3, Some(0x01_0000_0034u128)), (4, None)] {
            if let Some(c) = jump {
                h.set_counter(c);
            }
            let s = h.next_stamp();
            set_u32(&mut f, p, 0x10, s);
            stamps.push(s);
        }
        h.close();
        f[..PAGE].copy_from_slice(h.page());
        t.check(
            "F3",
            stamps == [0x30, 0x35, 0x36]
                && f[0x805..0x80A] == [1, 0, 0, 0, 0x36]
                && get_u32(&f, 10, 0x10) == 0x08C4 - (N - 1 - 10)
                && h.counter() as u32 == stamps[2]
                && Header::open(&f).is_ok(),
            || format!("{stamps:X?} {:02X?}", &f[0x801..0x80A]),
        );
    }

    // Writer details: write_page sets free bytes and stamp, keeps links;
    // refuses oversize data and non-chain pages; never leaves a free page.
    {
        let mut f = base();
        let before = check_links(&f);
        let mut w = begin(&mut f);
        ok(w.write_page(10, b"hello"));
        let too_long = w.write_page(10, &[1; 4077]).is_err();
        let bad = w.remove_page(1).is_err() && w.append_page(0, N + 3, b"").is_err();
        let c = w.header().counter();
        w.finish();
        let p = Page::read(&f, 10);
        t.check(
            "W/write-page",
            p.is_ok_and(|p| p.data() == b"hello" && p.free() == 4071 && u128::from(p.stamp()) == c)
                && too_long
                && bad
                && before.is_ok()
                && check_links(&f).is_ok(),
            || "write_page".into(),
        );
    }
    {
        // Append at the chain head on a file with an empty chain, then
        // remove it again: page 2 ends the chain, the file is back to 2
        // pages.
        let mut f = build(2, &[], 5, None);
        let mut w = begin(&mut f);
        let p2 = ok(w.append_page(0, 0, b"x"));
        let p3 = ok(w.append_page(0, 0, b"y"));
        w.finish();
        let walk: Vec<u32> = chain(&f, 0).map(|p| p.number()).collect();
        let grown = (p2, p3, walk.clone(), check_links(&f).is_ok());
        let mut w = begin(&mut f);
        ok(w.remove_page(3));
        ok(w.remove_page(2));
        w.finish();
        t.check(
            "W/head-insert",
            grown == (2, 3, vec![3, 2], true)
                && page_count(&f) == 2
                && Page::at(&f, 1).map(|p| p.last_page()) == Some(1)
                && check_links(&f).is_ok(),
            || format!("{grown:?}"),
        );
    }

    // v1.1 §2.3 amendment (STO-03b §2.5, O07): one chain per level. A
    // two-level file from the tree builder: 600 leaves, two level-1 index
    // pages, page 1 of kind 2.
    {
        let entries: Vec<_> = (0..600u16)
            .map(|i| (vec![vec![1], i.to_be_bytes().to_vec()], vec![0x55; 3000]))
            .collect();
        let mut f = ok(build_tree(Header::new(0x10), &entries));
        let n = page_count(&f) as u32;
        let leaves: Vec<u32> = chain(&f, 0).map(|p| p.number()).collect();
        let index: Vec<u32> = chain(&f, 1).map(|p| p.number()).collect();
        let root_kind = Page::at(&f, 1).map(|p| p.kind());
        t.check(
            "v1.1/levels",
            root_kind == Some(2)
                && check_links(&f).is_ok()
                && leaves.len() == 600
                && leaves.last() == Some(&2)
                && index == [n - 1, n - 2]
                && (2..n).all(|p| Page::read(&f, p).is_ok())
                && Header::open(&f).is_ok(),
            || format!("root kind {root_kind:?}, index chain {index:?}"),
        );
        // A broken index-level link is reported for that level only.
        let mut g = f.clone();
        set_u32(&mut g, n - 2, 8, 5);
        let e = check_links(&g);
        t.check(
            "v1.1/level-link",
            matches!(e, Err(ChainError::BackLink { page, .. }) if page == n - 2),
            || format!("{e:?}"),
        );
        // Writer: a page appended at the head of the index chain.
        let mut w = begin(&mut f);
        let p = ok(w.append_page(1, 0, b"x"));
        let wrong = w.append_page(1, 2, b"y");
        w.finish();
        let index: Vec<u32> = chain(&f, 1).map(|p| p.number()).collect();
        t.check(
            "v1.1/append-level",
            index == [p, n - 1, n - 2]
                && check_links(&f).is_ok()
                && Page::at(&f, p).map(|p| p.kind()) == Some(1)
                && wrong.is_err(),
            || format!("{index:?}"),
        );
        // The last index page missing: access permissions (K13 on an index).
        let mut g = ok(build_tree(Header::new(0x10), &entries));
        g.truncate(g.len() - PAGE);
        let e = Header::open(&g).err();
        t.check(
            "v1.1/missing-index-page",
            e == Some(HeaderError::Damaged(Damage::AccessPermissions)),
            || format!("{e:?}"),
        );
    }

    t.report("STO-02");
}
