//! CHT-02 v1.0 vectors D01–D12 on the settings block, the default block
//! (annex A + a theme), the 2-series block of §2.3, the related source,
//! and a write → read round trip through a file. `cht02_summary` prints
//! them (`--nocapture`).
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use fmstore::charts::{
    Background, ChartDef, ChartKind, ChartTheme, LegendFrame, LegendPosition, SERIES_NAME,
    Settings, Source, TEXT_STYLES, TITLE, TextStyle, X_DATA, Y_DATA, add_chart, add_series,
    annex_a, read_chart, remove_series, series, series_name, update_chart, y_data,
};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, Place, create_layout, text_calc};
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

fn check(ok: bool, what: impl FnOnce() -> String) -> R {
    if ok { Ok(()) } else { Err(what()) }
}

fn hex(s: &str) -> Vec<u8> {
    let h: String = s.split_whitespace().collect();
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

/// §2.1: the 46 theme offsets, from the spec's prose (not from annex A).
fn masked_by_text() -> Vec<usize> {
    let mut v = vec![23, 44, 45, 46, 81, 82, 83, 105, 106, 107];
    for at in [63, 135, 175, 196, 236, 257, 282, 311, 431] {
        v.extend([at + 4, at + 9, at + 10, at + 11]);
    }
    v.sort_unstable();
    v
}

/// A theme with values unlike annex A's fixed bytes; colour theme 3 is
/// the « Terre » start of D05.
fn test_theme() -> ChartTheme {
    ChartTheme {
        colour_theme: 3,
        background: [0x11, 0x12, 0x13],
        frame: [0x21, 0x22, 0x23],
        legend_background: [0x31, 0x32, 0x33],
        text: std::array::from_fn(|i| [0x40 + i as u8, 0x50 + i as u8, 0x60 + i as u8]),
        fonts: std::array::from_fn(|i| 0x70 + i as u8),
    }
}

fn base() -> Settings {
    Settings::default_block(&test_theme())
}

/// (offset, before, after) for every byte that differs.
fn diff(a: &[u8], b: &[u8]) -> Vec<(usize, u8, u8)> {
    a.iter()
        .zip(b)
        .enumerate()
        .filter(|(_, (x, y))| x != y)
        .map(|(i, (x, y))| (i, *x, *y))
        .collect()
}

/// One change from `start`, whose diff must be exactly `want`.
fn vector(start: Settings, f: impl FnOnce(&mut Settings) -> R, want: &[(usize, u8, u8)]) -> R {
    let mut s = start.clone();
    f(&mut s)?;
    check(s.bytes.len() == start.bytes.len(), || "length".into())?;
    let d = diff(&start.bytes, &s.bytes);
    check(d == want, || format!("diff {d:?}, want {want:?}"))
}

fn d01() -> R {
    vector(base(), |s| e(s.set_legend(true)), &[(59, 0, 1)])
}

fn d02() -> R {
    vector(base(), |s| e(s.set_data_labels(true)), &[(7, 0, 1)])
}

fn d03() -> R {
    vector(base(), |s| e(s.set_x_label_angle(45)), &[(161, 0, 45)])
}

fn d04() -> R {
    vector(
        base(),
        |s| {
            e(s.set_shaded(true))?;
            e(s.set_three_d(true))
        },
        &[(15, 0, 1), (19, 0, 1)],
    )
}

fn d05() -> R {
    vector(base(), |s| e(s.set_colour_theme(5)), &[(23, 3, 5)])
}

fn d06() -> R {
    vector(
        base(),
        |s| e(s.set_background(Background::Transparent)),
        &[(27, 0, 2), (35, 1, 0)],
    )
}

fn d07() -> R {
    vector(base(), |s| e(s.set_major_grid(true)), &[(398, 0, 2)])
}

fn d08() -> R {
    vector(
        base(),
        |s| e(s.set_legend_position(LegendPosition::Bottom)),
        &[(55, 0, 1)],
    )
}

fn d09() -> R {
    vector(
        base(),
        |s| e(s.set_legend_frame(LegendFrame::None)),
        &[(80, 1, 0)],
    )
}

/// §2.3's 25-byte entry for series 2.
const ENTRY2: &str = "00 00 00 00 0D 00 00 00 00 00 00 00 0C 00 00 00 FF 00 00 00 00 02 00 00 00";

/// The 2-series block from §2.3's text: 25 bytes at 332, 50 at 358 (both
/// one-series offsets), byte 299 = 2.
fn two_series_by_spec(one: &[u8]) -> Vec<u8> {
    let e = hex(ENTRY2);
    let mut v = one.to_vec();
    v.splice(358..358, e.iter().chain(&e).copied());
    v.splice(332..332, e.iter().copied());
    v[299] = 2;
    v
}

fn d10_block() -> R {
    let one = base();
    let mut s = one.clone();
    check(e(s.add_y_series())? == 2, || "series number".into())?;
    check(s.bytes.len() == 1185 && s.y_series() == Some(2), || {
        format!("{} bytes, 299 = {:?}", s.bytes.len(), s.y_series())
    })?;
    check(s.bytes == two_series_by_spec(&one.bytes), || {
        "2-series block ≠ spec".into()
    })?;
    // The rest shifted by 75: 299 changed, the tail kept.
    check(s.bytes[433..] == one.bytes[358..], || "tail".into())?;
    // Every getter past 332 follows the shift.
    check(
        s.text_styles() == one.text_styles() && s.text_styles().len() == 9,
        || "text styles".into(),
    )?;
    check(
        (0..3).all(|i| s.number_format(i) == one.number_format(i))
            && s.grid_colours() == one.grid_colours(),
        || "formats / grid".into(),
    )?;
    let mut g = s.clone();
    e(g.set_major_grid(true))?;
    check(diff(&s.bytes, &g.bytes) == [(473, 0, 2)], || {
        format!("grid {:?}", diff(&s.bytes, &g.bytes))
    })?;
    // Removing it gives the one-series block back.
    check(e(s.remove_y_series())? == 2, || "removed number".into())?;
    check(s == one, || "1 → 2 → 1".into())?;
    check(s.remove_y_series().is_err(), || "series 1 removed".into())
}

fn d11() -> R {
    let mut start = base();
    e(start.set_source(Source::CurrentRecord))?;
    vector(
        start,
        |s| {
            e(s.set_source(Source::Related))?;
            check(s.source() == Some(Source::Related), || "getter".into())
        },
        &[(120, 1, 3)],
    )
}

fn d12() -> R {
    let a = base();
    let b = Settings::default_block(&ChartTheme::basecraft_default());
    let d: Vec<usize> = diff(&a.bytes, &b.bytes).iter().map(|x| x.0).collect();
    check(d == masked_by_text(), || {
        format!("{} bytes differ", d.len())
    })
}

fn default_block() -> R {
    let (annex, masked) = annex_a();
    check(annex.len() == 1110 && masked == masked_by_text(), || {
        format!("annex {} bytes, {} masked", annex.len(), masked.len())
    })?;
    for t in [test_theme(), ChartTheme::basecraft_default()] {
        let s = Settings::default_block(&t);
        check(s.bytes.len() == 1110, || "1110".into())?;
        let bad: Vec<usize> = (0..1110)
            .filter(|i| !masked.contains(i) && s.bytes[*i] != annex[*i])
            .collect();
        check(bad.is_empty(), || format!("unmasked bytes {bad:?}"))?;
        let tb = t.bytes();
        check(tb.len() == 46, || "46 theme bytes".into())?;
        for (at, v) in tb {
            check(masked.contains(&at) && s.bytes[at] == v, || {
                format!("theme byte {at}")
            })?;
        }
    }
    let d = Settings::default_block(&ChartTheme::basecraft_default());
    check(
        d.background_colour() == Some([0xFF; 4]) && d.colour_theme() == Some(0),
        || "basecraft white, theme 0".into(),
    )
}

/// The §2.2 map read back from annex A.
fn map_defaults() -> R {
    let s = base();
    check(s.bytes[..4] == [0, 0, 0, 2], || "version".into())?;
    check(
        s.kind() == Some(ChartKind::Column)
            && s.source() == Some(Source::FoundSet)
            && s.data_labels() == Some(false)
            && s.shaded() == Some(false)
            && s.three_d() == Some(false)
            && s.colour_theme() == Some(3)
            && s.background() == Some(Background::Solid)
            && s.background_colour() == Some([0x11, 0x12, 0x13, 0xFF])
            && s.legend_position() == Some(LegendPosition::Top)
            && s.legend() == Some(false)
            && s.legend_frame() == Some(LegendFrame::Rectangle)
            && s.legend_frame_colour() == Some([0x21, 0x22, 0x23, 0xFF])
            && s.legend_background() == Some([0x31, 0x32, 0x33, 0xFF])
            && s.x_label_angle() == Some(0)
            && s.y_series() == Some(1)
            && s.major_grid() == Some(false)
            && s.grid_colours()
                == Some([hex("AAAAAAFF"), hex("666666FF")].map(|v| [v[0], v[1], v[2], v[3]])),
        || "defaults".into(),
    )?;
    let sizes: Vec<u8> = s.text_styles().iter().map(|t| t.size).collect();
    check(sizes == [11, 19, 12, 15, 12, 15, 11, 11, 12], || {
        format!("sizes {sizes:?}")
    })?;
    check(
        s.text_style(8)
            == Some(TextStyle {
                font: 0x78,
                size: 12,
                rgba: [0x48, 0x58, 0x68, 0xFF],
            }),
        || "style 431".into(),
    )?;
    let lens: Vec<usize> = (0..3)
        .filter_map(|i| s.number_format(i))
        .map(<[u8]>::len)
        .collect();
    check(lens == [200, 222, 222], || format!("{lens:?}"))?;
    check(
        s.number_format(0).map(|f| &f[..5]) == Some(&hex("01 00 00 20 AC")[..]),
        || "450–454".into(),
    )
}

/// Every setter keeps all other bytes.
fn setters_local() -> R {
    let st = TextStyle {
        font: 9,
        size: 30,
        rgba: [1, 2, 3, 4],
    };
    let mut want: Vec<(usize, u8, u8)> =
        vec![(TEXT_STYLES[2] + 4, 0x72, 9), (TEXT_STYLES[2] + 8, 12, 30)];
    want.extend([
        (184, 0x42, 1),
        (185, 0x52, 2),
        (186, 0x62, 3),
        (187, 0xFF, 4),
    ]);
    vector(base(), |s| e(s.set_text_style(2, st)), &want)?;
    vector(
        base(),
        |s| e(s.set_grid_colours([[1, 2, 3, 4], hex("666666FF").try_into().unwrap_or_default()])),
        &[
            (403, 0xAA, 1),
            (404, 0xAA, 2),
            (405, 0xAA, 3),
            (406, 0xFF, 4),
        ],
    )?;
    vector(
        base(),
        |s| e(s.set_background_colour([0x11, 0x12, 0x99, 0xFF])),
        &[(46, 0x13, 0x99)],
    )?;
    let mut f = base().number_format(1).ok_or("format")?.to_vec();
    f[0] = 7;
    vector(base(), |s| e(s.set_number_format(1, &f)), &[(650, 0, 7)])?;
    check(base().set_number_format(1, &[0]).is_err(), || {
        "length".into()
    })
}

fn tc(s: &str) -> Result<Calc, String> {
    e(text_calc(s))
}

fn field_ref(f: u8) -> Calc {
    let mut v = hex("16 00 04 03 D0 00 01 02 01");
    v.extend_from_slice(&[f, 0, 1]);
    Calc {
        source: v.clone(),
        exec: v,
    }
}

/// Layout `P` with a chart inserted with no template: X `fnd::t`, Y
/// `fnd::n`, series `Série 1`.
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
    let def = ChartDef {
        kind: ChartKind::Column,
        source: Source::FoundSet,
        calcs: vec![
            (TITLE, tc("Gr1")?),
            (X_DATA, field_ref(6)),
            (Y_DATA, field_ref(7)),
            (SERIES_NAME, tc("Série 1")?),
        ],
    };
    let c = e(add_chart(
        &mut f,
        id,
        (175.0, 236.0),
        None,
        &def,
        Place::Auto,
        WHO,
        l,
    ))?;
    Ok((f, id, c))
}

fn value(f: &[u8], path: &str) -> Result<Option<Vec<u8>>, String> {
    let p: FullKey = path.split('/').map(hex).collect();
    Ok(e(scan_items(f))?
        .into_iter()
        .collect::<BTreeMap<_, _>>()
        .get(&ItemKey::value(p))
        .cloned())
}

fn d10_file() -> R {
    let (mut f, id, c) = built()?;
    let l = Layout::default();
    let k = e(add_series(
        &mut f,
        id,
        c,
        field_ref(1),
        Some(tc("Série 2")?),
        WHO,
        l,
    ))?;
    check(k == 2 && y_data(2) == 7 && series_name(2) == 8, || {
        "0007 / 0008".into()
    })?;
    let n = format!("04/05/{id:02X}/05/{c:02X}");
    check(
        value(&f, &format!("{n}/8B/000A/00"))? == Some(hex("04A1")),
        || "key 00 = 04A1".into(),
    )?;
    check(value(&f, &format!("{n}/0007/05"))?.is_some(), || {
        "0007".into()
    })?;
    check(
        value(&f, &format!("{n}/0008/05"))? == Some(tc("Série 2")?.source),
        || "0008".into(),
    )?;
    let ch = e(read_chart(&f, id, c))?;
    let s = ch.settings.clone().ok_or("settings")?;
    let mut one = Settings::default_block(&ChartTheme::basecraft_default());
    e(one.set_kind(ChartKind::Column))?;
    check(s.bytes == two_series_by_spec(&one.bytes), || {
        "file block".into()
    })?;
    check(ch.calc(y_data(2)) == Some(&field_ref(1)), || {
        "calc 0007 read".into()
    })?;
    // Data: one value list per Y series.
    let recs = [("a", "1", "10"), ("b", "2", "20")];
    let ev = |calc: &Calc, r: &(&str, &str, &str)| match calc.source.get(9) {
        Some(6) => r.0.to_owned(),
        Some(7) => r.1.to_owned(),
        Some(1) => r.2.to_owned(),
        _ => String::from_utf8_lossy(&calc.source).into_owned(),
    };
    let d = e(series(&ch, &recs, Some(0), ev))?;
    check(
        d.categories == ["a", "b"]
            && d.ys.len() == 2
            && d.ys[0].values == ["1", "2"]
            && d.ys[1].values == ["10", "20"]
            && d.ys.iter().all(|y| y.name.is_some()),
        || format!("{d:?}"),
    )?;
    // And back to one.
    check(e(remove_series(&mut f, id, c, WHO, l))? == 2, || {
        "remove".into()
    })?;
    let ch = e(read_chart(&f, id, c))?;
    check(
        ch.settings.as_ref().map(|s| &s.bytes) == Some(&one.bytes)
            && ch.calc(y_data(2)).is_none()
            && ch.calc(series_name(2)).is_none()
            && value(&f, &format!("{n}/8B/000A/00"))? == Some(hex("0456")),
        || "back to one series".into(),
    )
}

fn related() -> R {
    let (mut f, id, c) = built()?;
    let ch = e(read_chart(&f, id, c))?;
    let mut s = ch.settings.ok_or("settings")?;
    e(s.set_source(Source::Related))?;
    e(update_chart(
        &mut f,
        id,
        c,
        &[],
        Some(&s),
        WHO,
        Layout::default(),
    ))?;
    let ch = e(read_chart(&f, id, c))?;
    check(
        ch.settings.as_ref().and_then(Settings::source) == Some(Source::Related)
            && ch.settings.as_ref().map(|s| s.bytes[120]) == Some(3),
        || "byte 120 = 3".into(),
    )
}

fn round_trip() -> R {
    let (mut f, id, c) = built()?;
    let l = Layout::default();
    e(add_series(&mut f, id, c, field_ref(1), None, WHO, l))?;
    let mut s = e(read_chart(&f, id, c))?.settings.ok_or("settings")?;
    e(s.set_kind(ChartKind::Line))?;
    e(s.set_legend(true))?;
    e(s.set_legend_position(LegendPosition::Bottom))?;
    e(s.set_data_labels(true))?;
    e(s.set_major_grid(true))?;
    e(s.set_x_label_angle(45))?;
    e(s.set_colour_theme(5))?;
    e(s.set_background(Background::Transparent))?;
    e(update_chart(&mut f, id, c, &[], Some(&s), WHO, l))?;
    let back = e(read_chart(&f, id, c))?.settings.ok_or("settings")?;
    check(back.bytes == s.bytes, || "round trip".into())?;
    println!(
        "  round trip: {} bytes, {:?}, {} Y series, legend {:?} {:?}, grid {:?}, angle {:?}, \
         colour theme {:?}, {:?}, {} text styles",
        back.bytes.len(),
        back.kind(),
        back.y_series().unwrap_or(0),
        back.legend(),
        back.legend_position(),
        back.major_grid(),
        back.x_label_angle(),
        back.colour_theme(),
        back.background(),
        back.text_styles().len(),
    );
    Ok(())
}

type Vector = (&'static str, fn() -> R);

const CHT02: &[Vector] = &[
    ("D01 legend on: 59", d01),
    ("D02 data labels: 7", d02),
    ("D03 X label angle 45: 161", d03),
    ("D04 Ombré - 3D: 15, 19", d04),
    ("D05 colour theme Pastel: 23 3 → 5", d05),
    ("D06 background Transparent: 27, 35", d06),
    ("D07 major grid: 398", d07),
    ("D08 legend Bas: 55", d08),
    ("D09 Aucun cadre: 80", d09),
    ("D10 second Y series: +75 bytes (block)", d10_block),
    ("D10 second Y series: 0007 / 0008, 04A1 (file)", d10_file),
    ("D11 related records: 120 = 3", d11),
    ("D12 theme: 46 bytes", d12),
    ("annex A + theme: 1 110 bytes", default_block),
    ("§2.2 map on annex A", map_defaults),
    ("setters keep other bytes", setters_local),
    ("related source stored", related),
    ("write → read round trip", round_trip),
];

#[test]
fn cht02_summary() {
    let mut t = common::Tally::default();
    for (id, f) in CHT02 {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("3+ Y series: 🔸 extrapolated, not checked against the spec");
    t.skip("related table occurrence and sort: 🔸 not observed");
    t.skip("gradients, Gauche / Droite, Cadre arrondi, text roles: 🔸");
    t.report("CHT-02 v1.0");
}
