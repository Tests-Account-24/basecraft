//! Layouts are read through `fmstore::layouts` (LAY-01 / LAY-02) as the
//! earlier `fmp12` walker read them: the same layouts in the same order,
//! parts, objects in stored (stacking) order, bounds, kinds, fields, texts,
//! names, style references, containers, portals and tab order, on every
//! repository fixture and FileMaker's starter templates when installed.
//!
//! The earlier walker is kept here, test-only, as the reference.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use fmp12::layouts::{Bounds, Layout, LayoutObject, Part};
use fmp12::pb::{Msg, Value};
use fmp12::{Chunk, File, int_path, path_int, text};

/// The earlier reader (`layouts::layouts` before LAY-01 / LAY-02's
/// integration), reduced to what both readers produce.
mod old {
    use super::*;

    #[derive(Default)]
    struct Raw {
        name: String,
        header: Vec<u8>,
        theme: u32,
        options: u64,
        flags: u64,
        parts: BTreeMap<u32, Vec<u8>>,
        objects: BTreeMap<u32, Vec<u8>>,
        texts: BTreeMap<u32, String>,
        names: BTreeMap<u32, String>,
        calcs: BTreeMap<u32, BTreeMap<Vec<u32>, Vec<u8>>>,
        keys: BTreeMap<u32, BTreeMap<u32, Vec<u8>>>,
        tabs: BTreeMap<u32, u64>,
    }

    fn be_u64(b: &[u8]) -> u64 {
        b.iter().fold(0, |a, x| (a << 8) | *x as u64)
    }

    fn style_name(m: &Msg) -> String {
        m.str(2).unwrap_or_default().to_string()
    }

    fn to_ref(b: &[u8]) -> Option<u32> {
        match b {
            [3, 0xD0, hi, lo] => Some(128 + u16::from_be_bytes([*hi, *lo]) as u32),
            _ => None,
        }
    }

    fn break_field(b: &[u8]) -> Option<(u32, u32)> {
        let to = to_ref(b.get(3..7)?)?;
        let n = *b.get(7)? as usize;
        Some((to, path_int(b.get(8..8 + n)?)?))
    }

    fn index_ref(v: &[u8]) -> Option<u32> {
        let n = *v.get(1)? as usize;
        match v.get(2..2 + n)? {
            [1 | 2, rest @ ..] => path_int(rest),
            _ => None,
        }
    }

    fn read_id_ref(b: &[u8]) -> Option<u32> {
        let (n, rest) = b.split_first()?;
        path_int(rest.get(..*n as usize)?)
    }

    fn parse_sort(b: &[u8]) -> Option<Vec<fmp12::graph::SortKey>> {
        let n = u32::from_be_bytes(b.get(..4)?.try_into().ok()?);
        let mut rest = &b[4..];
        let mut keys = Vec::new();
        let item = |r: &[u8]| -> Option<usize> { Some(1 + *r.first()? as usize) };
        for _ in 0..n {
            let tl = item(rest)?;
            let to = to_ref(rest.get(1..tl)?)?;
            rest = rest.get(tl..)?;
            let fl = *rest.first()? as usize;
            let field = path_int(rest.get(1..1 + fl)?.get(1..)?)?;
            rest = rest.get(1 + fl..)?.get(2..)?;
            for _ in 0..2 {
                rest = rest.get(item(rest)?..)?;
            }
            rest = rest.get(2..)?;
            rest = rest.get(item(rest)?..)?;
            let descending = *rest.first()? == 1;
            rest = rest.get(5..)?;
            let order = match descending {
                true => fmp12::scripts::SortOrder::Descending,
                false => fmp12::scripts::SortOrder::Ascending,
            };
            keys.push(fmp12::graph::SortKey::new(to, field, order));
        }
        Some(keys)
    }

    fn object(m: &Msg, r: &Raw) -> LayoutObject {
        let b = m.msg(4).unwrap_or_default();
        let id = m.uint(2).unwrap_or(0);
        let i = u32::try_from(id).unwrap_or(u32::MAX);
        let calc = |sub: &[u32]| r.calcs.get(&i).and_then(|c| c.get(sub)).cloned();
        let kind = m.uint(1).unwrap_or(0);
        let portal = m.msg(15).map(|p| {
            (
                p.uint(2).unwrap_or(0),
                p.f64(6).unwrap_or(1.0) as u32,
                p.uint(5).unwrap_or(1) as u32,
            )
        });
        let external = m
            .msg(11)
            .map(|x| (x.uint(1).unwrap_or(0), x.uint(3).unwrap_or(0)));
        LayoutObject {
            id,
            kind,
            options: m.uint(3).unwrap_or(0),
            bounds: Bounds {
                top: b.f64(1).unwrap_or(0.0),
                left: b.f64(2).unwrap_or(0.0),
                bottom: b.f64(3).unwrap_or(0.0),
                right: b.f64(4).unwrap_or(0.0),
            },
            style: m.msg(5).map(|s| style_name(&s)).unwrap_or_default(),
            style_raw: m.bytes(5).unwrap_or_default().to_vec(),
            field: m.msg(8).and_then(|f| f.msg(2)).map(|r| {
                (
                    r.uint(1).unwrap_or(0),
                    r.uint(2).unwrap_or(0),
                    r.uint(3).unwrap_or(1),
                )
            }),
            text: r.texts.get(&i).cloned(),
            name: r.names.get(&i).cloned().unwrap_or_default(),
            display: m.msg(8).and_then(|f| f.uint(5)).unwrap_or(0),
            value_list: m.msg(8).and_then(|f| f.uint(6)).map(|v| v as u32),
            field_flags: m.msg(8).and_then(|f| f.uint(1)).unwrap_or(0),
            repetitions: m.msg(8).and_then(|f| f.uint(3)).unwrap_or(0),
            // LAY-02 §2.9: a tab control's default front tab is 13.5.
            active_child: (m.msg(13).filter(|_| kind == 11))
                .and_then(|t| t.uint(5))
                .or(m.uint(6)),
            portal,
            portal_flags: m.msg(15).map_or(0, |p| p.uint(3).unwrap_or(4)),
            portal_sort: if portal.is_some() {
                r.keys
                    .get(&i)
                    .and_then(|k| k.get(&10))
                    .and_then(|b| parse_sort(b))
                    .unwrap_or_default()
            } else {
                vec![]
            },
            portal_filter: portal.and_then(|_| calc(&[37])),
            tab: m
                .msg(14)
                .and_then(|t| Some((t.uint(2)? as u32, t.uint(3)? as u32))),
            label: (kind != 12).then(|| calc(&[2])).flatten(),
            hide: calc(&[141]),
            url: external
                .filter(|e| e.0 == fmp12::layouts::WEB_VIEWER)
                .and_then(|_| calc(&[128, 5])),
            external,
            label_key: m.uint(51),
            ..Default::default()
        }
    }

    fn link_parents(objects: &mut [LayoutObject], top: &std::collections::BTreeSet<u64>) {
        let contains = |s: &Bounds, o: &Bounds| {
            o.top >= s.top - 0.5
                && o.left >= s.left - 0.5
                && o.bottom <= s.bottom + 0.5
                && o.right <= s.right + 0.5
        };
        let mut order: Vec<usize> = (0..objects.len()).collect();
        order.sort_by_key(|&i| objects[i].id);
        let mut stack: Vec<usize> = Vec::new();
        for i in order {
            if top.contains(&objects[i].id) {
                stack.clear();
            }
            while let Some(&top) = stack.last() {
                let t = &objects[top];
                let started = objects[i].id > t.id;
                let relative = Bounds {
                    top: 0.0,
                    left: 0.0,
                    bottom: t.bounds.bottom - t.bounds.top,
                    right: t.bounds.right - t.bounds.left,
                };
                let allowed = match objects[i].kind {
                    12 => t.kind == 11,
                    9 => t.kind != 9,
                    _ => true,
                };
                if started && allowed && contains(&relative, &objects[i].bounds) {
                    break;
                }
                stack.pop();
            }
            objects[i].parent = stack.last().map(|&p| objects[p].id);
            if matches!(objects[i].kind, 8 | 9 | 11 | 12 | 18) {
                stack.push(i);
            }
        }
    }

    /// The layouts, and each one's object list field 1 (the stacking
    /// order) by layout id.
    pub fn layouts(file: &File) -> (Vec<Layout>, BTreeMap<u32, Vec<u64>>) {
        let mut stacking = BTreeMap::new();
        let mut raw: BTreeMap<u32, Raw> = BTreeMap::new();
        let mut order: BTreeMap<Vec<u8>, u32> = BTreeMap::new();
        file.walk_where(
            |a, _| a == 4,
            |path, c| {
                if let (Chunk::KvLong { key, data }, [a, b, c3]) = (c, path)
                    && (*a, *b, *c3) == (&[4][..], &[1][..], &[3][..])
                    && let Some(id) = read_id_ref(data)
                {
                    order.insert(key.to_vec(), id);
                    return;
                }
                let Some(p) = int_path(path) else { return };
                if let [4, 5, _, 5, _, 17, ..] = p.as_slice() {
                    return;
                }
                let Chunk::Kv { key, data } = c else { return };
                match p.as_slice() {
                    [4, 5, l] => {
                        let r = raw.entry(*l).or_default();
                        match key {
                            16 => r.name = text(data),
                            2 => r.header = data.to_vec(),
                            240 => r.flags = be_u64(data),
                            241 => r.options = be_u64(data),
                            11 => r.theme = data[1..].iter().fold(0, |a, b| (a << 8) | *b as u32),
                            7 => {
                                r.objects.insert(1, data.to_vec());
                            }
                            _ => {}
                        }
                    }
                    [4, 5, l, 3, part] if *key == 2 => {
                        raw.entry(*l)
                            .or_default()
                            .parts
                            .insert(*part, data.to_vec());
                    }
                    [4, 5, l, 7] if *key >= 1 => {
                        raw.entry(*l)
                            .or_default()
                            .objects
                            .insert(*key, data.to_vec());
                    }
                    [4, 5, _, 5, _, 138 | 139 | 141, ..] if path[5].len() == 2 => {}
                    [4, 5, l, 5, obj, sub @ ..] if *key == 5 && !sub.is_empty() => {
                        raw.entry(*l)
                            .or_default()
                            .calcs
                            .entry(*obj)
                            .or_default()
                            .entry(sub.to_vec())
                            .or_default()
                            .extend_from_slice(data);
                    }
                    [4, 5, l, 21] => {
                        if let Some(id) = index_ref(data) {
                            raw.entry(*l).or_default().tabs.insert(*key, id as u64);
                        }
                    }
                    [4, 5, l, 5, obj] if matches!(key, 7 | 10 | 13) => {
                        raw.entry(*l)
                            .or_default()
                            .keys
                            .entry(*obj)
                            .or_default()
                            .insert(*key, data.to_vec());
                    }
                    [4, 5, l, 5, obj] if *key == 1 => {
                        raw.entry(*l).or_default().texts.insert(*obj, text(data));
                    }
                    [4, 5, l, 5, obj, 1] if *key == 1 => {
                        raw.entry(*l).or_default().texts.insert(*obj, text(data));
                    }
                    [4, 5, l, 5, obj] if *key == 16 && !data.is_empty() => {
                        raw.entry(*l).or_default().names.insert(*obj, text(data));
                    }
                    _ => {}
                }
            },
        )
        .unwrap();
        let mut out: Vec<Layout> = raw
            .into_iter()
            .map(|(id, r)| {
                let header = Msg::parse(&r.header).unwrap_or_default();
                let margins = header.msg(12).unwrap_or_default();
                let parts = r
                    .parts
                    .iter()
                    .filter_map(|(id, b)| Some((*id, Msg::parse(b)?)))
                    .map(|(id, m)| Part {
                        id,
                        kind: m.uint(1).unwrap_or(0),
                        top: m.f64(4).unwrap_or(0.0),
                        height: m.f64(5).unwrap_or(0.0),
                        style: m.msg(10).map(|s| style_name(&s)).unwrap_or_default(),
                        style_raw: m.bytes(10).unwrap_or_default().to_vec(),
                        break_field: m.bytes(6).and_then(break_field),
                        options: m.uint(2).unwrap_or(0),
                        every: m.uint(3).unwrap_or(0),
                    })
                    .collect();
                let blob: Vec<u8> = r.objects.values().flatten().copied().collect();
                let list = Msg::parse(&blob).unwrap_or_default();
                let mut objects: Vec<LayoutObject> = list.msgs(2).map(|o| object(&o, &r)).collect();
                let top: Vec<u64> = list
                    .all(1)
                    .filter_map(|v| match v {
                        Value::Varint(id) => Some(*id),
                        _ => None,
                    })
                    .collect();
                stacking.insert(id, top.clone());
                let stacked = !top.is_empty();
                let top = top.into_iter().collect();
                let mut kids: BTreeMap<u64, u64> = BTreeMap::new();
                // Each child's place in its container's list (back to front).
                let mut place: BTreeMap<u64, usize> = BTreeMap::new();
                for o in list.msgs(2) {
                    let id = o.uint(2).unwrap_or(0);
                    let mut n = 0;
                    for v in o.all(6) {
                        if let Value::Varint(c) = v {
                            kids.insert(*c, id);
                            place.insert(*c, n);
                            n += 1;
                        }
                    }
                }
                // Siblings front first, as `fmp12::layouts::layouts` puts them;
                // panels and segments in their order (LAY-02 §2.8).
                if stacked {
                    let ordered: std::collections::BTreeSet<u64> = objects
                        .iter()
                        .filter(|o| matches!(o.kind, 11 | 16 | 18))
                        .map(|o| o.id)
                        .collect();
                    objects.sort_by_key(|o| {
                        let i = place.get(&o.id).map_or(0, |i| *i as i64 + 1);
                        let first = kids.get(&o.id).is_some_and(|p| ordered.contains(p));
                        if first { i } else { -i }
                    });
                }
                if kids.is_empty() {
                    link_parents(&mut objects, &top);
                } else {
                    for o in objects.iter_mut() {
                        o.parent = kids.get(&o.id).copied();
                    }
                }
                Layout {
                    id,
                    name: r.name,
                    table_occurrence: header.uint(2).unwrap_or(0),
                    width: header.f64(8).unwrap_or(0.0),
                    theme: r.theme,
                    style_raw: header.bytes(5).unwrap_or_default().to_vec(),
                    css_raw: header.bytes(7).unwrap_or_default().to_vec(),
                    parts,
                    objects,
                    tab_order: r.tabs.values().copied().collect(),
                    options: r.options,
                    flags: r.flags,
                    menu_set: header.uint(3).unwrap_or(0),
                    columns: header.uint(11).unwrap_or(2),
                    column_width: header.f64(10).unwrap_or(0.0),
                    margins: [1, 2, 3, 4].map(|f| margins.f64(f).unwrap_or(36.0)),
                    ..Default::default()
                }
            })
            .collect();
        let rank: BTreeMap<u32, usize> =
            order.values().enumerate().map(|(i, id)| (*id, i)).collect();
        out.sort_by_key(|l| (rank.get(&l.id).copied().unwrap_or(usize::MAX), l.id));
        (out, stacking)
    }
}

/// The earlier trigger walker (`triggers::triggers` before SCR-04's
/// integration), layouts and objects only: (owner path, event) → (event,
/// script, modes, parameter).
#[allow(clippy::type_complexity)]
fn old_triggers(file: &File) -> BTreeMap<Vec<u32>, Vec<(u16, u32, u32, Option<Vec<u8>>)>> {
    let mut found: BTreeMap<(Vec<u32>, u32), (Option<(u16, u32, u32)>, Option<Vec<u8>>)> =
        BTreeMap::new();
    let record = |b: &[u8]| -> Option<(u16, u32, u32)> {
        let event = u16::from_be_bytes([*b.first()?, *b.get(1)?]);
        let n = *b.get(2)? as usize;
        let s = b.get(3..3 + n)?;
        let script = match s {
            [1 | 2, rest @ ..] => path_int(rest)?,
            _ => return None,
        };
        let r = &b[3 + n..];
        let modes = match r.len() {
            11 => u32::from(r[4]),
            4 => u32::from_be_bytes([r[0], r[1], r[2], r[3]]),
            _ => return None,
        };
        Some((event, script, modes))
    };
    file.walk_where(
        |a, _| a == 4,
        |path, c| {
            let Some(p) = int_path(path) else { return };
            let Some(i) = p.windows(2).rposition(|w| w == [48, 5]) else {
                return;
            };
            let (owner, rest) = (p[..i].to_vec(), &p[i + 2..]);
            match (rest, c) {
                ([n], Chunk::Kv { key: 1, data }) => {
                    found.entry((owner, *n)).or_default().0 = record(data);
                }
                ([n, 49], Chunk::Kv { key: 5, data }) => {
                    found.entry((owner, *n)).or_default().1 = Some(data.to_vec());
                }
                _ => {}
            }
        },
    )
    .unwrap();
    let mut out: BTreeMap<Vec<u32>, Vec<_>> = BTreeMap::new();
    for ((owner, _), (t, param)) in found {
        if let Some((e, s, m)) = t {
            out.entry(owner).or_default().push((e, s, m, param));
        }
    }
    out
}

#[allow(clippy::type_complexity)]
fn new_triggers(file: &File) -> BTreeMap<Vec<u32>, Vec<(u16, u32, u32, Option<Vec<u8>>)>> {
    let t = fmp12::triggers::triggers(file).unwrap();
    let conv = |ts: &Vec<fmp12::triggers::Trigger>| {
        ts.iter()
            .map(|t| (t.event, t.script, t.modes, t.parameter.clone().map(|p| p.0)))
            .collect::<Vec<_>>()
    };
    let mut out: BTreeMap<Vec<u32>, Vec<_>> = BTreeMap::new();
    for (l, ts) in &t.layouts {
        out.insert(vec![4, 5, *l], conv(ts));
    }
    for ((l, o), ts) in &t.objects {
        out.insert(vec![4, 5, *l, 5, *o as u32], conv(ts));
    }
    out
}

/// The fields both readers fill; `Debug` text so a difference prints whole.
fn shown(l: &Layout) -> Vec<String> {
    let mut out = vec![format!(
        "layout {} {:?} to={} w={} theme={} opt={:x} flags={:x} menus={} cols={} margins={:?} style={:?} css={:?} tabs={:?}",
        l.id,
        l.name,
        l.table_occurrence,
        l.width,
        l.theme,
        l.options,
        l.flags,
        l.menu_set,
        l.columns,
        l.margins,
        l.style_raw,
        l.css_raw,
        l.tab_order
    )];
    for p in &l.parts {
        out.push(format!("  part {p:?}"));
    }
    for o in &l.objects {
        out.push(format!(
            "  obj {} kind={} opt={:x} {:?} style={:?} {:?} field={:?} reps={} disp={} vl={:?} ff={:x} text={:?} name={:?} parent={:?} child={:?} portal={:?} pf={:x} sort={:?} filter={:?} tab={:?} label={:?} hide={:?} url={:?} ext={:?} lk={:?}",
            o.id,
            o.kind,
            o.options,
            o.bounds,
            o.style,
            o.style_raw,
            o.field,
            o.repetitions,
            o.display,
            o.value_list,
            o.field_flags,
            o.text,
            o.name,
            o.parent,
            o.active_child,
            o.portal,
            o.portal_flags,
            o.portal_sort,
            o.portal_filter,
            o.tab,
            o.label,
            o.hide,
            o.url,
            o.external,
            o.label_key
        ));
    }
    out
}

fn files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut walk = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR"))];
    let t = std::env::var_os("FMP12_TEMPLATES")
        .map(PathBuf::from)
        .unwrap_or_else(|| r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates".into());
    if cfg!(windows) && t.is_dir() || std::env::var_os("FMP12_TEMPLATES").is_some() {
        walk.push(t);
    }
    while let Some(d) = walk.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd {
            let p = e.unwrap().path();
            if p.is_dir() {
                if !p.ends_with("target") {
                    walk.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "fmp12") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn layouts_read_as_the_earlier_walker() {
    let mut n = 0;
    let mut diffs = Vec::new();
    for p in files() {
        // Encrypted fixtures need their passphrase (ear.rs).
        let Ok(f) = File::open(&p) else { continue };
        n += 1;
        let new = fmp12::layouts::layouts(&f).unwrap();
        let (mut old, stacking) = old::layouts(&f);
        let cat = fmstore::layouts::read_layout_catalog(f.bytes()).unwrap();
        for (id, ids) in &stacking {
            let got: Vec<u64> = cat.objects[id].stacking.iter().map(|&i| i.into()).collect();
            if &got != ids {
                diffs.push(format!(
                    "{}: layout {id} stacking {got:?} vs {ids:?}",
                    p.display()
                ));
            }
        }
        // Where the earlier walker read nothing and LAY-01 / LAY-02 read
        // more: names stored as a text node (CJK names, read by
        // `fmstore`'s text reader) and, without key `15`, the tab order
        // from the objects' own ranks (LAY-06 §2.3).
        // Both stacked by field 1 (the earlier walker kept the stored order).
        for o in old.iter_mut() {
            let st = stacking.get(&o.id).cloned().unwrap_or_default();
            o.objects = fmp12::layouts::front_to_back(std::mem::take(&mut o.objects), &st);
        }
        for (o, n) in old.iter_mut().zip(&new) {
            if o.name.is_empty() {
                o.name.clone_from(&n.name);
            }
            if o.tab_order.is_empty() {
                o.tab_order.clone_from(&n.tab_order);
            }
            for (a, b) in o.objects.iter_mut().zip(&n.objects) {
                if a.name.is_empty() {
                    a.name.clone_from(&b.name);
                }
            }
        }
        let new: Vec<Vec<String>> = new.iter().map(shown).collect();
        let old: Vec<Vec<String>> = old.iter().map(shown).collect();
        let (nt, ot) = (new_triggers(&f), old_triggers(&f));
        if nt != ot {
            diffs.push(format!(
                "{}: triggers
 new {nt:?}
 old {ot:?}",
                p.display()
            ));
        }
        let (a, b) = (new.concat(), old.concat());
        if a.len() != b.len() {
            diffs.push(format!("{}: {} vs {} lines", p.display(), a.len(), b.len()));
        }
        for (x, y) in a.iter().zip(&b).filter(|(x, y)| x != y).take(3) {
            // The differing part, with the object or layout it is in.
            let at = x
                .char_indices()
                .zip(y.chars())
                .find(|((_, c), d)| c != d)
                .map_or(0, |((i, _), _)| i);
            let from = x[..at].char_indices().rev().nth(60).map_or(0, |c| c.0);
            let head: String = x.chars().take(40).collect();
            let cut = |s: &str| {
                s.get(from..)
                    .unwrap_or("")
                    .chars()
                    .take(160)
                    .collect::<String>()
            };
            diffs.push(format!(
                "{} [{head}]:
 new …{}
 old …{}",
                p.display(),
                cut(x),
                cut(y)
            ));
        }
    }
    assert!(
        diffs.is_empty(),
        "{n} files, differences:\n{}",
        diffs.join("\n")
    );
    assert!(n >= 3, "{n} files");
}

/// Layout mode's part, width, tab order and trigger edits are written by
/// `fmstore` (LAY-01 §2.3 / §2.5, LAY-06 §2.3, SCR-04 §2.5) and read back.
#[test]
fn layout_edits_written_through_fmstore() {
    use fmp12::triggers::Trigger;
    let f = File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/blank.fmp12")).unwrap();
    let mut ls = fmp12::layouts::layouts(&f).unwrap();
    let i = ls.iter().position(|l| l.is_layout()).unwrap();
    let l = &mut ls[i];
    let id = l.id;
    l.width = 777.0;
    let last = l.parts.len() - 1;
    l.parts[last].height += 10.0;
    l.parts[last].options = 2;
    l.parts[last].every = 3;
    l.triggers = vec![Trigger {
        event: fmp12::triggers::event::LAYOUT_ENTER,
        script: 1,
        modes: fmp12::triggers::mode::BROWSE | fmp12::triggers::mode::FIND,
        parameter: None,
    }];
    let want = l.clone();
    let g = File::from_bytes(fmp12::save::save_layouts(&f, &ls).unwrap()).unwrap();
    let back = fmp12::layouts::layouts(&g).unwrap();
    let b = back.iter().find(|l| l.id == id).unwrap();
    assert_eq!(b.width, 777.0);
    assert_eq!(b.parts.len(), want.parts.len());
    let (p, q) = (&b.parts[last], &want.parts[last]);
    assert_eq!(
        (p.kind, p.top, p.height, p.options, p.every),
        (q.kind, q.top, q.height, 2, 3)
    );
    assert_eq!(b.triggers, want.triggers);
    let store = fmstore::triggers::read_triggers(g.bytes()).unwrap();
    let t = &store[&(id, None)];
    assert_eq!((t[0].event, t[0].script, t[0].modes), (101, 1, 3));
    // Removing it removes the node.
    let mut again = back.clone();
    again
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .triggers
        .clear();
    let h = File::from_bytes(fmp12::save::save_layouts(&g, &again).unwrap()).unwrap();
    assert!(
        fmp12::layouts::layouts(&h)
            .unwrap()
            .iter()
            .all(|l| l.triggers.is_empty())
    );
}
