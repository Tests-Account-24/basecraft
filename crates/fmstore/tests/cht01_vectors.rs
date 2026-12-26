//! CHT-01 v1.1 vectors H01–H12, plus the writer's guarantees (only the
//! documented bytes change, `0004` and unknown keys are kept, no template
//! = CHT-02's default block) and the data series. The settings template
//! is a synthetic 1 110-byte block (the spec gives none); only its bytes
//! 0–3 are the observed `00000002`. `cht01_summary` prints them
//! (`--nocapture`).
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use fmstore::charts::{
    CHRT, ChartDef, ChartError, ChartKind, ChartTheme, SERIES_NAME, SUB_0004, SeriesCalcs,
    Settings, Source, TITLE, Typed, X_DATA, X_TITLE, Y_DATA, Y_TITLE, add_chart, bubble_labels,
    bubble_radius, bubble_x, insert_series, read_chart, read_charts, series, series_calcs,
    update_chart,
};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, NewKind, OBJ_FLAGS, OBJ_WEB_VIEWER, Place, add_web_viewer, create_layout, read_objects,
    text_calc,
};
use fmstore::scripts::Calc;
use fmstore::stream::FullKey;
use fmstore::tables::Author;
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

type R = Result<(), String>;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const D1: u32 = 1_065_089;

fn e<T, E: std::fmt::Debug>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| format!("{e:?}"))
}

fn hex(s: &str) -> Vec<u8> {
    let h: String = s.split_whitespace().collect();
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

fn p(s: &str) -> FullKey {
    s.split('/').map(hex).collect()
}

fn value(f: &[u8], path: &str) -> Result<Option<Vec<u8>>, String> {
    Ok(e(scan_items(f))?
        .into_iter()
        .collect::<BTreeMap<_, _>>()
        .get(&ItemKey::value(p(path)))
        .cloned())
}

fn is(f: &[u8], path: &str, want: &str) -> R {
    let got = value(f, path)?;
    match got == Some(hex(want)) {
        true => Ok(()),
        false => Err(format!("{path}: {:?}, want {want}", got.as_deref().map(x))),
    }
}

fn check(ok: bool, what: impl FnOnce() -> String) -> R {
    if ok { Ok(()) } else { Err(what()) }
}

/// The synthetic template: a one-series block with its own colours.
fn template() -> Settings {
    Settings::default_block(&ChartTheme {
        background: [0x91, 0x92, 0x93],
        text: [[0x81, 0x82, 0x83]; 9],
        ..ChartTheme::basecraft_default()
    })
}

/// CAL-42a field reference `D00001` field `f`, repetition 1.
fn field_ref(f: u8) -> Calc {
    let mut v = hex("16 00 04 03 D0 00 01 02 01");
    v.extend_from_slice(&[f, 0, 1]);
    Calc {
        source: v.clone(),
        exec: v,
    }
}

fn tc(s: &str) -> Result<Calc, String> {
    e(text_calc(s))
}

/// Layout `P` with a web viewer (object 1) and the chart (object 2) at
/// the spec's point (175, 236): title `Gr1`, axes `TX` / `TY`, X
/// `fnd::t`, Y `fnd::n`, series `Série 1`, Column, found set.
fn built() -> Result<(Vec<u8>, u32, u32), String> {
    let l = Layout::default();
    let mut f = e(build_items(Header::new(0x1000), &[], l))?;
    let id = e(create_layout(
        &mut f,
        "P",
        D1,
        NewKind::Form,
        true,
        None,
        WHO,
        l,
    ))?;
    let wb = Bounds {
        top: 10.0,
        left: 10.0,
        bottom: 100.0,
        right: 200.0,
    };
    e(add_web_viewer(
        &mut f,
        id,
        wb,
        tc("data:text/html,hi")?,
        Place::Auto,
        WHO,
        l,
    ))?;
    let def = ChartDef {
        kind: ChartKind::Column,
        source: Source::FoundSet,
        calcs: vec![
            (TITLE, tc("Gr1")?),
            (X_TITLE, tc("TX")?),
            (Y_TITLE, tc("TY")?),
            (X_DATA, field_ref(6)),
            (Y_DATA, field_ref(7)),
            (SERIES_NAME, tc("Série 1")?),
        ],
    };
    let t = template();
    let c = e(add_chart(
        &mut f,
        id,
        (175.0, 236.0),
        Some(&t),
        &def,
        Place::Auto,
        WHO,
        l,
    ))?;
    Ok((f, id, c))
}

fn node(id: u32, c: u32) -> String {
    format!("04/05/{id:02X}/05/{c:02X}")
}

fn h01_kind_and_code() -> R {
    let (f, id, c) = built()?;
    let o = e(read_objects(&f, id))?;
    let ch = o.get(c).ok_or("chart")?;
    check(ch.kind == 13 && ch.kind == OBJ_WEB_VIEWER, || {
        format!("kind {}", ch.kind)
    })?;
    check(ch.type_code() == Some(*b"CHRT"), || {
        format!("{:?}", ch.type_code())
    })?;
    check(ch.typed() == Some(Typed::Chart), || "typed".into())?;
    let f11 = ch.record.block(11).ok_or("11")?;
    check(
        f11.int(1) == Some(CHRT) && f11.int(2) == Some(0) && f11.int(3) == Some(19),
        || format!("field 11 {f11:?}"),
    )?;
    check(ch.flags == OBJ_FLAGS && OBJ_FLAGS == 0x3040_0000, || {
        "flags".into()
    })?;
    check(ch.address.is_none(), || "a chart has no address".into())?;
    let wv = o.get(1).ok_or("web viewer")?;
    check(
        wv.typed() == Some(Typed::WebViewer) && wv.address.is_some(),
        || "web viewer".into(),
    )?;
    check(e(read_charts(&f, id))?.len() == 1, || "read_charts".into())
}

fn h02_settings_length() -> R {
    let (f, id, c) = built()?;
    let s = format!("{}/8B/000A", node(id, c));
    is(&f, &format!("{s}/00"), "0456")?;
    let p1 = value(&f, &format!("{s}/01"))?.map(|v| v.len());
    let p2 = value(&f, &format!("{s}/02"))?.map(|v| v.len());
    check(p1 == Some(1000) && p2 == Some(110), || {
        format!("{p1:?} {p2:?}")
    })?;
    let ch = e(read_chart(&f, id, c))?;
    let st = ch.settings.ok_or("settings")?;
    check(
        st.bytes.len() == 1110 && st.bytes[..4] == [0, 0, 0, 2],
        || "1110 bytes".into(),
    )
}

/// §2.2 list order and its codes.
const TYPES: [(ChartKind, u8); 10] = [
    (ChartKind::Column, 0),
    (ChartKind::StackedColumn, 6),
    (ChartKind::PositiveNegativeColumn, 5),
    (ChartKind::Bar, 1),
    (ChartKind::StackedBar, 7),
    (ChartKind::Pie, 4),
    (ChartKind::Line, 2),
    (ChartKind::Area, 3),
    (ChartKind::Scatter, 9),
    (ChartKind::Bubble, 8),
];

fn h03_types() -> R {
    let (mut f, id, c) = built()?;
    let l = Layout::default();
    let calcs0 = e(read_chart(&f, id, c))?.calcs;
    for (k, code) in TYPES {
        let before = e(read_chart(&f, id, c))?.settings.ok_or("settings")?;
        let mut s = before.clone();
        e(s.set_kind(k))?;
        e(update_chart(&mut f, id, c, &[], Some(&s), WHO, l))?;
        let ch = e(read_chart(&f, id, c))?;
        let after = ch.settings.ok_or("settings")?;
        check(after.bytes[11] == code && after.kind() == Some(k), || {
            format!("{k:?}: {}", after.bytes[11])
        })?;
        let points = u8::from(matches!(k, ChartKind::Scatter | ChartKind::Bubble));
        check(after.bytes[448] == points, || format!("{k:?} byte 448"))?;
        let changed: Vec<usize> = (0..1110)
            .filter(|&i| before.bytes[i] != after.bytes[i])
            .collect();
        check(changed.iter().all(|i| [11, 448].contains(i)), || {
            format!("{k:?} changed {changed:?}")
        })?;
        check(ch.calcs == calcs0, || format!("{k:?} calcs kept"))?;
        check(ChartKind::from_code(code) == k, || "from_code".into())?;
    }
    Ok(())
}

fn h04_source() -> R {
    let (mut f, id, c) = built()?;
    let l = Layout::default();
    let st = |f: &[u8]| -> Result<Settings, String> {
        e(read_chart(f, id, c))?.settings.ok_or("settings".into())
    };
    check(
        st(&f)?.bytes[120] == 2 && st(&f)?.source() == Some(Source::FoundSet),
        || "found set = 2".into(),
    )?;
    let before = st(&f)?;
    let mut s = before.clone();
    e(s.set_source(Source::CurrentRecord))?;
    e(update_chart(&mut f, id, c, &[], Some(&s), WHO, l))?;
    let after = st(&f)?;
    check(
        after.bytes[120] == 1 && after.source() == Some(Source::CurrentRecord),
        || "current record = 1".into(),
    )?;
    let changed = (0..1110)
        .filter(|&i| before.bytes[i] != after.bytes[i])
        .count();
    check(changed == 1, || format!("{changed} bytes changed"))
}

fn h05_title() -> R {
    let (f, id, c) = built()?;
    is(
        &f,
        &format!("{}/0000/05/05", node(id, c)),
        "13 03 1D 28 6B 00",
    )?;
    is(
        &f,
        &format!("{}/0000/05/06", node(id, c)),
        "13 03 1D 28 6B 00",
    )?;
    is(&f, &format!("{}/0000/05/04", node(id, c)), "01 00")
}

fn h06_axis_titles() -> R {
    let (f, id, c) = built()?;
    is(&f, &format!("{}/0001/05/05", node(id, c)), "13 02 0E 02 00")?;
    is(&f, &format!("{}/0002/05/05", node(id, c)), "13 02 0E 03 00")
}

fn h07_data() -> R {
    let (f, id, c) = built()?;
    let n = node(id, c);
    is(
        &f,
        &format!("{n}/0003/05/05"),
        "16 00 04 03 D00001 02 01 06 00 01",
    )?;
    is(
        &f,
        &format!("{n}/0005/05/05"),
        "16 00 04 03 D00001 02 01 07 00 01",
    )?;
    let ch = e(read_chart(&f, id, c))?;
    check(ch.calc(X_DATA) == Some(&field_ref(6)), || "X".into())?;
    check(ch.calc(Y_DATA) == Some(&field_ref(7)), || "Y".into())?;
    check(ch.calc(SERIES_NAME) == Some(&tc("Série 1")?), || {
        "series".into()
    })
}

fn h08_default_size() -> R {
    let (f, id, c) = built()?;
    let b = e(read_objects(&f, id))?
        .get(c)
        .and_then(|o| o.bounds)
        .ok_or("bounds")?;
    check(
        (b.top, b.left, b.bottom, b.right) == (175.0, 236.0, 375.0, 636.0),
        || format!("{b:?}"),
    )
}

fn empty_title_and_0004() -> R {
    let (mut f, id, c) = built()?;
    let l = Layout::default();
    let n = node(id, c);
    let k = tc("k")?;
    e(update_chart(
        &mut f,
        id,
        c,
        &[(SUB_0004, Some(k.clone()))],
        None,
        WHO,
        l,
    ))?;
    // Clearing the title removes 0000; 0004 and the rest stay.
    e(update_chart(&mut f, id, c, &[(TITLE, None)], None, WHO, l))?;
    check(value(&f, &format!("{n}/0000/05/05"))?.is_none(), || {
        "0000 left".into()
    })?;
    let ch = e(read_chart(&f, id, c))?;
    check(
        ch.calc(TITLE).is_none() && ch.calc(SUB_0004) == Some(&k),
        || "0004 kept".into(),
    )?;
    check(ch.calcs.len() == 6, || format!("{} calcs", ch.calcs.len()))?;
    is(&f, &format!("{n}/0004/05/05"), "13 01 31 00")
}

/// CHT-02: no template = the default block with BaseCraft's theme.
fn no_template() -> R {
    let (mut f, id, _) = built()?;
    let def = ChartDef {
        kind: ChartKind::Pie,
        source: Source::FoundSet,
        calcs: vec![],
    };
    let r = add_chart(
        &mut f,
        id,
        (0.0, 0.0),
        None,
        &def,
        Place::Auto,
        WHO,
        Layout::default(),
    );
    let c = e(r)?;
    let mut want = Settings::default_block(&ChartTheme::basecraft_default());
    e(want.set_kind(ChartKind::Pie))?;
    let got = e(read_chart(&f, id, c))?.settings.ok_or("settings")?;
    check(got.bytes == want.bytes, || "default block".into())
}

fn data_series() -> R {
    let (mut f, id, c) = built()?;
    let recs = [("Jean Dupont", "1"), ("Marie", "2"), ("Paul", "3")];
    let ev = |calc: &Calc, r: &(&str, &str)| match calc.source.get(9) {
        Some(6) => r.0.to_owned(),
        Some(7) => r.1.to_owned(),
        _ => "Série 1".to_owned(),
    };
    let ch = e(read_chart(&f, id, c))?;
    let s = e(series(&ch, &recs, Some(0), ev))?;
    check(
        s.categories == ["Jean Dupont", "Marie", "Paul"]
            && s.ys[0].values == ["1", "2", "3"]
            && s.ys[0].name.as_deref() == Some("Série 1"),
        || format!("found set {s:?}"),
    )?;
    let mut st = ch.settings.clone().ok_or("settings")?;
    e(st.set_source(Source::CurrentRecord))?;
    e(update_chart(
        &mut f,
        id,
        c,
        &[],
        Some(&st),
        WHO,
        Layout::default(),
    ))?;
    let ch = e(read_chart(&f, id, c))?;
    let s = e(series(&ch, &recs, Some(0), ev))?;
    check(
        s.categories == ["Jean Dupont"] && s.ys[0].values == ["1"],
        || format!("current {s:?}"),
    )?;
    // Delimited data: one column per line.
    let list = [("a\rb\rc", "1\r2\r3")];
    let s = e(series(&ch, &list, Some(0), ev))?;
    check(
        s.categories == ["a", "b", "c"] && s.ys[0].values == ["1", "2", "3"],
        || format!("delimited {s:?}"),
    )?;
    e(st.set_source(Source::Related))?;
    e(st.set_related_table(Some(1_065_090)))?;
    let mut related = ch.clone();
    related.settings = Some(st);
    let r = series(&related, &recs, Some(0), ev);
    check(
        r == Err(ChartError::UnsupportedSource(Source::Related)),
        || format!("{r:?}"),
    )
}

fn round_trip() -> R {
    let (f, id, c) = built()?;
    let a = e(read_chart(&f, id, c))?;
    // Write what was read into a second chart, then read it back.
    let def = ChartDef {
        kind: a.settings.as_ref().and_then(Settings::kind).ok_or("kind")?,
        source: a
            .settings
            .as_ref()
            .and_then(Settings::source)
            .ok_or("src")?,
        calcs: a.calcs.clone(),
    };
    let mut g = f.clone();
    let l = Layout::default();
    let c2 = e(add_chart(
        &mut g,
        id,
        (400.0, 236.0),
        a.settings.as_ref(),
        &def,
        Place::Auto,
        WHO,
        l,
    ))?;
    let b = e(read_chart(&g, id, c2))?;
    check(a.calcs == b.calcs && a.settings == b.settings, || {
        "chart 2".into()
    })?;
    check(
        a.object.record.block(11) == b.object.record.block(11),
        || "11".into(),
    )?;
    // Rewriting the same values leaves the file's items unchanged.
    let mut h = f.clone();
    let same: Vec<_> = a.calcs.iter().map(|(k, c)| (*k, Some(c.clone()))).collect();
    e(update_chart(
        &mut h,
        id,
        c,
        &same,
        a.settings.as_ref(),
        WHO,
        l,
    ))?;
    let items = |f: &[u8]| -> Result<BTreeMap<ItemKey, Vec<u8>>, String> {
        Ok(e(scan_items(f))?
            .into_iter()
            .filter(|(k, _)| k.full.len() > 4 && k.full[3] == [0x05])
            .collect())
    };
    check(items(&f)? == items(&h)?, || {
        "rewrite changed objects".into()
    })
}

/// H09: `…/<object>/0000/05` holds keys 04 = 0100, 05, 06; nothing is
/// directly under `0000`. The pre-v1.1 flat form still reads, and is
/// rewritten nested.
fn h09_nested() -> R {
    let (f, id, c) = built()?;
    let n = node(id, c);
    for k in ["04", "05", "06"] {
        check(value(&f, &format!("{n}/0000/05/{k}"))?.is_some(), || {
            format!("0000/05/{k}")
        })?;
        check(value(&f, &format!("{n}/0000/{k}"))?.is_none(), || {
            format!("0000/{k} directly")
        })?;
    }
    is(&f, &format!("{n}/0000/05/04"), "0100")?;
    // The flat form BaseCraft wrote before v1.1.
    let title = p(&format!("{n}/0000"));
    let mut items: Vec<_> = e(scan_items(&f))?
        .into_iter()
        .filter(|(k, _)| !(k.full.starts_with(&title) && k.full.len() > title.len()))
        .collect();
    let t = tc("Gr1")?;
    for (k, v) in [
        ("04", hex("0100")),
        ("05", t.source.clone()),
        ("06", t.exec.clone()),
    ] {
        items.push((ItemKey::value(p(&format!("{n}/0000/{k}"))), v));
    }
    items.sort();
    let l = Layout::default();
    let mut g = e(build_items(Header::new(0x1000), &items, l))?;
    check(e(read_chart(&g, id, c))?.calc(TITLE) == Some(&t), || {
        "flat form read".into()
    })?;
    e(update_chart(
        &mut g,
        id,
        c,
        &[(TITLE, Some(t))],
        None,
        WHO,
        l,
    ))?;
    check(value(&g, &format!("{n}/0000/05"))?.is_none(), || {
        "flat 05 left".into()
    })?;
    is(&g, &format!("{n}/0000/05/05"), "13 03 1D 28 6B 00")
}

fn k(f: &[u8], at: &str, want: &Calc) -> R {
    check(
        value(f, &format!("{at}/05/05"))? == Some(want.source.clone()),
        || format!("{at}: {:?}", value(f, &format!("{at}/05/05"))),
    )
}

fn subs(f: &[u8], n: &str) -> Result<Vec<String>, String> {
    let at = p(n);
    let mut v: Vec<String> = e(scan_items(f))?
        .into_iter()
        .filter(|(k, _)| k.full.len() > at.len() && k.full.starts_with(&at))
        .map(|(k, _)| x(&k.full[at.len()]))
        .filter(|s| s.len() == 4)
        .collect();
    v.dedup();
    Ok(v)
}

/// H10: a *Bulles* chart with 2 series, from the default block.
fn h10_built() -> Result<(Vec<u8>, u32, u32), String> {
    let (mut f, id, _) = built()?;
    let l = Layout::default();
    let def = ChartDef {
        kind: ChartKind::Bubble,
        source: Source::FoundSet,
        calcs: vec![
            (X_TITLE, tc("TX")?),
            (Y_TITLE, tc("TY")?),
            (X_DATA, field_ref(6)),
        ],
    };
    let c = e(add_chart(
        &mut f,
        id,
        (400.0, 0.0),
        None,
        &def,
        Place::Auto,
        WHO,
        l,
    ))?;
    let s1 = SeriesCalcs {
        data: Some(field_ref(7)),
        name: Some(tc("Série 1")?),
        x: Some(tc("11")?),
        radius: Some(tc("22")?),
        labels: Some(tc("33")?),
        unseen: None,
    };
    let calcs: Vec<_> = series_calcs(&[s1])
        .into_iter()
        .map(|(k, c)| (k, Some(c)))
        .collect();
    e(update_chart(&mut f, id, c, &calcs, None, WHO, l))?;
    let s2 = SeriesCalcs {
        data: Some(field_ref(1)),
        name: Some(tc("Série 2")?),
        x: Some(tc("44")?),
        radius: Some(tc("55")?),
        labels: Some(tc("66")?),
        unseen: None,
    };
    let at = e(insert_series(&mut f, id, c, 1, s2, WHO, l))?;
    check(at == 2, || format!("position {at}"))?;
    Ok((f, id, c))
}

fn block_len(f: &[u8], id: u32, c: u32) -> Result<usize, String> {
    Ok(e(read_chart(f, id, c))?
        .settings
        .ok_or("settings")?
        .bytes
        .len())
}

fn h10_bubble() -> R {
    let (f, id, c) = h10_built()?;
    let n = node(id, c);
    let at = |s: &str| format!("{n}/{s}");
    k(&f, &at("0005"), &field_ref(7))?;
    k(&f, &at("0006"), &tc("Série 1")?)?;
    k(&f, &at("0007"), &field_ref(1))?;
    k(&f, &at("0008"), &tc("Série 2")?)?;
    for (s, v) in [
        ("0009", "11"),
        ("000B", "44"),
        ("000D", "22"),
        ("000E", "33"),
        ("000F", "55"),
        ("0010", "66"),
    ] {
        k(&f, &at(s), &tc(v)?)?;
    }
    let got = subs(&f, &n)?;
    let want = [
        "0001", "0002", "0003", "0005", "0006", "0007", "0008", "0009", "000B", "000D", "000E",
        "000F", "0010",
    ];
    check(got == want, || format!("sub-nodes {got:?}"))?;
    check(
        (bubble_x(2, 1), bubble_radius(2, 1), bubble_labels(2, 2)) == (0x09, 0x0D, 0x10)
            && bubble_radius(3, 1) == 0x11,
        || "numbering".into(),
    )?;
    let ch = e(read_chart(&f, id, c))?;
    let list = ch.series_list();
    check(list.len() == 2 && list[1].radius == Some(tc("55")?), || {
        format!("{list:?}")
    })?;
    let len = block_len(&f, id, c)?;
    check(len == 1185, || format!("block {len}"))
}

fn h11_insert() -> R {
    let (mut f, id, c) = h10_built()?;
    let s3 = SeriesCalcs {
        data: Some(tc("88")?),
        name: Some(tc("Série 3")?),
        x: Some(tc("77")?),
        radius: Some(tc("99")?),
        labels: Some(tc("111")?),
        unseen: None,
    };
    // « Série 1 » selected: the new one goes 2nd.
    let pos = e(insert_series(&mut f, id, c, 1, s3, WHO, Layout::default()))?;
    check(pos == 2, || format!("position {pos}"))?;
    let n = node(id, c);
    let at = |s: &str| format!("{n}/{s}");
    k(&f, &at("0005"), &field_ref(7))?;
    k(&f, &at("0006"), &tc("Série 1")?)?;
    k(&f, &at("0009"), &field_ref(1))?;
    k(&f, &at("000A"), &tc("Série 2")?)?;
    for (s, v) in [
        ("0007", "88"),
        ("0008", "Série 3"),
        ("000B", "11"),
        ("000D", "77"),
        ("000F", "44"),
        ("0011", "22"),
        ("0012", "33"),
        ("0013", "99"),
        ("0014", "111"),
        ("0015", "55"),
        ("0016", "66"),
    ] {
        k(&f, &at(s), &tc(v)?)?;
    }
    let got = subs(&f, &n)?;
    let want = [
        "0001", "0002", "0003", "0005", "0006", "0007", "0008", "0009", "000A", "000B", "000D",
        "000F", "0011", "0012", "0013", "0014", "0015", "0016",
    ];
    check(got == want, || format!("sub-nodes {got:?}"))?;
    let len = block_len(&f, id, c)?;
    check(len == 1260, || format!("block {len}"))
}

fn h12_no_0004() -> R {
    for (f, id, c) in [h10_built()?, {
        let (mut f, id, c) = h10_built()?;
        let s = SeriesCalcs {
            data: Some(tc("88")?),
            ..SeriesCalcs::default()
        };
        e(insert_series(&mut f, id, c, 1, s, WHO, Layout::default()))?;
        (f, id, c)
    }] {
        let n = node(id, c);
        check(value(&f, &format!("{n}/0004/05/05"))?.is_none(), || {
            "0004".into()
        })?;
        k(&f, &format!("{n}/0003"), &field_ref(6))?;
    }
    // Switching an existing chart to Bubble keeps 0003.
    let (mut f, id, c) = built()?;
    let mut s = e(read_chart(&f, id, c))?.settings.ok_or("settings")?;
    e(s.set_kind(ChartKind::Bubble))?;
    e(update_chart(
        &mut f,
        id,
        c,
        &[],
        Some(&s),
        WHO,
        Layout::default(),
    ))?;
    k(&f, &format!("{}/0003", node(id, c)), &field_ref(6))
}

type Vector = (&'static str, fn() -> R);

const CHT01: &[Vector] = &[
    ("H01 kind 13, CHRT", h01_kind_and_code),
    ("H02 settings 1 110 bytes", h02_settings_length),
    ("H03 byte 11 for the 10 types", h03_types),
    ("H04 byte 120 found set / current", h04_source),
    ("H05 title Gr1 in 0000", h05_title),
    ("H06 axis titles 0001 / 0002", h06_axis_titles),
    ("H07 X / Y data 0003 / 0005", h07_data),
    ("H08 400 × 200", h08_default_size),
    ("H09 calculations in <sub>/05", h09_nested),
    ("H10 Bubble, 2 series", h10_bubble),
    ("H11 + after Série 1 renumbers", h11_insert),
    ("H12 no 0004, 0003 kept", h12_no_0004),
    ("empty title, 0004 kept", empty_title_and_0004),
    ("no template: CHT-02 default block", no_template),
    ("data series", data_series),
    ("write → read round trip", round_trip),
];

#[test]
fn cht01_summary() {
    let mut t = common::Tally::default();
    for (id, f) in CHT01 {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("byte 872 (Bubble): 🔸 no values, never written");
    t.skip("several Y series, styles, related source: see cht02_vectors");
    t.report("CHT-01 v1.1");
}
