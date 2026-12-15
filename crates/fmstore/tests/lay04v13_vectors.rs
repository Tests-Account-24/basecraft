//! LAY-04 v1.3 vectors T19–T23 (§2.8 *Gérer thèmes*: duplicate, rename,
//! default theme, delete, import), on a new file built through the API
//! (layouts `fnd`, `PP`, `CP` on theme 1). T18 (the button states) is the
//! app's (`manage_themes.rs`). `lay04v13_summary` prints the tally
//! (`--nocapture`).
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use fmstore::header::Header;
use fmstore::layouts::{NewKind, create_layout};
use fmstore::stream::FullKey;
use fmstore::tables::Author;
use fmstore::themes::{
    CUSTOM_FAMILY, default_theme, delete_theme, duplicate_theme, import_themes,
    read_theme_catalogue, rename_theme, set_default_theme,
};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

type R = Result<(), String>;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const D1: u32 = 1_065_089;

fn st() -> Layout {
    Layout::default()
}

fn e<T, E: std::fmt::Debug>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{e:?}"))
}

fn check(ok: bool, what: impl FnOnce() -> String) -> R {
    if ok { Ok(()) } else { Err(what()) }
}

fn all(f: &[u8]) -> Result<BTreeMap<ItemKey, Vec<u8>>, String> {
    Ok(e(scan_items(f))?.into_iter().collect())
}

fn val(f: &[u8], path: &[&[u8]]) -> Result<Option<Vec<u8>>, String> {
    let k: FullKey = path.iter().map(|s| s.to_vec()).collect();
    Ok(all(f)?.get(&ItemKey::value(k)).cloned())
}

/// `06/01/<k>`.
fn header(f: &[u8], k: u8) -> Result<Option<Vec<u8>>, String> {
    val(f, &[&[6], &[1], &[k]])
}

/// Each layout's `0B`.
fn layout_keys(f: &[u8], ids: [u32; 3]) -> Result<Vec<Option<Vec<u8>>>, String> {
    ids.iter()
        .map(|l| val(f, &[&[4], &[5], &[*l as u8], &[0x0B]]))
        .collect()
}

/// A new file with layouts `fnd`, `PP` and `CP` (all on theme 1).
fn file() -> Result<(Vec<u8>, [u32; 3]), String> {
    let mut f = e(build_items(Header::new(0x1000), &[], st()))?;
    let mut ids = [0; 3];
    for (i, n) in ["fnd", "PP", "CP"].iter().enumerate() {
        ids[i] = e(create_layout(
            &mut f,
            n,
            D1,
            NewKind::Form,
            true,
            None,
            WHO,
            st(),
        ))?;
    }
    Ok((f, ids))
}

/// T19: *Dupliquer* on theme 1: « <name> Copie », entry `06/05/02` with
/// `18` = theme 1's identifier, a fresh `10`, the custom family, the
/// style data copied; no layout uses it.
fn t19() -> R {
    let (mut f, ids) = file()?;
    let base = e(read_theme_catalogue(&f))?
        .remove(&1)
        .ok_or("no theme 1")?;
    let before = layout_keys(&f, ids)?;
    let id = e(duplicate_theme(&mut f, 1, "Copie", WHO, st()))?;
    let t = e(read_theme_catalogue(&f))?.remove(&id).ok_or("no copy")?;
    check(
        id == 2
            && t.name == format!("{} Copie", base.name)
            && t.previous_id.as_deref() == Some(base.internal_id.as_str())
            && t.internal_id != base.internal_id
            && t.family == CUSTOM_FAMILY
            && t.style == base.style
            && t.metadata == base.metadata,
        || format!("{t:?}"),
    )?;
    let after = layout_keys(&f, ids)?;
    check(after == before, || format!("{after:?}"))
}

/// T20: the copy renamed `ThZ`, *Définir par défaut*: `06/01/18` =
/// `0102`; the layouts keep `0101`.
fn t20() -> R {
    let (mut f, ids) = file()?;
    let id = e(duplicate_theme(&mut f, 1, "Copie", WHO, st()))?;
    e(rename_theme(&mut f, id, "ThZ", WHO, st()))?;
    check(e(default_theme(&f))? == Some(1), || "default before".into())?;
    e(set_default_theme(&mut f, id, st()))?;
    let h18 = header(&f, 0x18)?;
    check(h18 == Some(vec![1, 2]), || format!("18 {h18:?}"))?;
    check(e(default_theme(&f))? == Some(2), || "default after".into())?;
    let keys = layout_keys(&f, ids)?;
    check(keys.iter().all(|k| k.as_deref() == Some(&[1, 1])), || {
        format!("{keys:?}")
    })
}

/// T21: *Supprimer* on theme 1, used by the three layouts: refused,
/// naming the first layout `fnd`; the file is unchanged.
fn t21() -> R {
    let (mut f, _) = file()?;
    let before = f.clone();
    let r = e(delete_theme(&mut f, 1, st()))?;
    check(r.as_deref() == Some("fnd"), || format!("{r:?}"))?;
    check(f == before, || "file changed".into())
}

/// T22: a duplicate made default, then deleted: only theme 1 is left,
/// `00` stays `0102` (the id is not reused), the default goes back to
/// theme 1; the next theme gets id 3.
fn t22() -> R {
    let (mut f, _) = file()?;
    let id = e(duplicate_theme(&mut f, 1, "Copie", WHO, st()))?;
    e(set_default_theme(&mut f, id, st()))?;
    let r = e(delete_theme(&mut f, id, st()))?;
    check(r.is_none(), || format!("refused {r:?}"))?;
    let cat = e(read_theme_catalogue(&f))?;
    check(cat.keys().eq([&1]), || format!("{:?}", cat.keys()))?;
    let h00 = header(&f, 0)?;
    let h04 = header(&f, 4)?;
    let h18 = header(&f, 0x18)?;
    check(
        h00 == Some(vec![1, 2]) && h04 == Some(vec![0, 0, 0, 1]) && h18 == Some(vec![1, 1]),
        || format!("00 {h00:?} 04 {h04:?} 18 {h18:?}"),
    )?;
    let left = all(&f)?
        .keys()
        .filter(|k| k.full.len() >= 3 && k.full[..3] == [vec![6], vec![5], vec![2]])
        .count();
    check(left == 0, || format!("{left} keys left under 06/05/02"))?;
    let next = e(duplicate_theme(&mut f, 1, "Copie", WHO, st()))?;
    check(next == 3, || format!("next id {next}"))
}

/// T23: after one duplicate (`ThZ`, made default), *Importer…* `ThY` from
/// another file: entry `06/05/03`, `0A` = `ThY`, no layout; `00` =
/// `0103`, `04` = 3, `18` = `0102`.
fn t23() -> R {
    let (mut src, _) = file()?;
    let sid = e(duplicate_theme(&mut src, 1, "Copie", WHO, st()))?;
    e(rename_theme(&mut src, sid, "ThY", WHO, st()))?;
    let (mut f, ids) = file()?;
    let id = e(duplicate_theme(&mut f, 1, "Copie", WHO, st()))?;
    e(rename_theme(&mut f, id, "ThZ", WHO, st()))?;
    e(set_default_theme(&mut f, id, st()))?;
    let new = e(import_themes(&src, &mut f, &[sid], WHO, st()))?;
    check(new == [3], || format!("{new:?}"))?;
    let t = e(read_theme_catalogue(&f))?.remove(&3).ok_or("no ThY")?;
    check(t.name == "ThY", || format!("{t:?}"))?;
    let (h00, h04, h18) = (header(&f, 0)?, header(&f, 4)?, header(&f, 0x18)?);
    check(
        h00 == Some(vec![1, 3]) && h04 == Some(vec![0, 0, 0, 3]) && h18 == Some(vec![1, 2]),
        || format!("00 {h00:?} 04 {h04:?} 18 {h18:?}"),
    )?;
    let keys = layout_keys(&f, ids)?;
    check(keys.iter().all(|k| k.as_deref() == Some(&[1, 1])), || {
        format!("{keys:?}")
    })
}

type Vector = (&'static str, fn() -> R);

const LAY04V13: [Vector; 5] = [
    ("T19", t19),
    ("T20", t20),
    ("T21", t21),
    ("T22", t22),
    ("T23", t23),
];

#[test]
fn lay04v13_summary() {
    let mut t = common::Tally::default();
    for (id, f) in LAY04V13 {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("T18 the button states: the app's manage_themes tests");
    t.report("LAY-04 v1.3");
}

/// LAY-04 v1.5 §2.10: after *Définir par défaut* on a second theme, a new
/// layout takes it (not the lowest theme id).
#[test]
fn new_layout_takes_default_theme_v15() -> R {
    let (mut f, _) = file()?;
    let id = e(duplicate_theme(&mut f, 1, "Copie", WHO, st()))?;
    e(set_default_theme(&mut f, id, st()))?;
    let l = e(create_layout(
        &mut f,
        "M4",
        D1,
        NewKind::Form,
        true,
        None,
        WHO,
        st(),
    ))?;
    let k = val(&f, &[&[4], &[5], &[l as u8], &[0x0B]])?;
    check(k == Some(vec![1, id as u8]), || format!("0B {k:?}"))
}
