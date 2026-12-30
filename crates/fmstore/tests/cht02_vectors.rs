//! CHT-02 v1.5 vectors D01–D19, C40–C49 and C60–C64 on the settings block, the default block
//! (annex A + a theme), the 2-series block of §2.3, the related source,
//! its occurrence and sort (§2.4), the pie options (§2.5), and a write →
//! read round trip through a file. `cht02_summary` prints them
//! (`--nocapture`).
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use fmstore::charts::{
    Background, ChartDef, ChartError, ChartKind, ChartTheme, FormatType, Gradient, LegendFrame,
    LegendPosition, SERIES_NAME, Settings, Source, TEXT_STYLES, TITLE, TextRole, TextStyle, X_DATA,
    Y_DATA, add_chart, add_series, annex_a, read_chart, remove_series, series, series_name,
    series_related, update_chart, y_data,
};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, Place, create_layout, text_calc};
use fmstore::scripts::Calc;
use fmstore::scripts::SortEntry;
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

/// Annex B's bytes 324–457: from the end of the first series' style to the
/// end of the series part (383 in the one-series block).
const ANNEX_B_324: &str = "00 00 00 00 01 00 00 00 00 00 00 00 0D 00 00 00 00 00 00 00 0C 00 00 00 FF 00 00 00     00 02 00 00 00 01 00 00 00 00 00 00 00 0D 00 00 00 00 00 00 00 0C 00 00 00 FF 00 00 00 00 01 00     00 00 00 00 00 00 0D 00 00 00 00 00 00 00 0C 00 00 00 FF 00 00 00 00 02 00 00 00 01 00 00 00 00     00 00 00 0D 00 00 00 00 00 00 00 0C 00 00 00 FF 00 00 00 00 01 00 00 00 00 00 00 00 0D 00 00 00     00 00 00 00 0C 00 00 00 FF 00";

/// The 2-series block of annex B with `one`'s options, byte 299 = 2.
fn two_series_by_spec(one: &[u8]) -> Vec<u8> {
    let mut v = [&one[..324], &hex(ANNEX_B_324), &one[383..]].concat();
    v[299] = 2;
    v
}

/// `n` series as BaseCraft 0.1 wrote them: §2.3's entry for each at 332,
/// twice at 358 (both one-series offsets).
fn old_series(n: u8) -> Settings {
    let entry = |k: u8| {
        let mut v = hex(ENTRY2);
        v[21] = k;
        v
    };
    let mut b = base().bytes;
    let twice = (2..=n).flat_map(|k| [entry(k), entry(k)].concat());
    b.splice(358..358, twice);
    b.splice(332..332, (2..=n).flat_map(entry));
    b[299] = n;
    Settings::new(b)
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
    check(s.bytes[458..] == one.bytes[383..], || "tail".into())?;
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
                face: 0,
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
        face: 0,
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
    check(value(&f, &format!("{n}/0007/05/05"))?.is_some(), || {
        "0007".into()
    })?;
    check(
        value(&f, &format!("{n}/0008/05/05"))? == Some(tc("Série 2")?.source),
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

/// The c51-like start of the v1.2 vectors (`cx`, a copy of `ch53`): two
/// series (0x4A1 = 1 185 bytes), data labels on.
fn cx() -> Result<Settings, String> {
    let mut s = base();
    e(s.add_y_series())?;
    e(s.set_data_labels(true))?;
    Ok(s)
}

fn d13_pie() -> Result<Settings, String> {
    let mut s = cx()?;
    e(s.set_kind(ChartKind::Pie))?;
    Ok(s)
}

fn d13() -> R {
    vector(cx()?, |s| e(s.set_kind(ChartKind::Pie)), &[(11, 0, 4)])?;
    let s = d13_pie()?;
    check(
        s.data_labels() == Some(true)
            && s.percentages() == Some(false)
            && s.real_values() == Some(false)
            && s.decimals() == Some(2),
        || "pie defaults".into(),
    )
}

fn d14() -> R {
    vector(d13_pie()?, |s| e(s.set_percentages(true)), &[(7, 1, 5)])
}

fn d15() -> R {
    vector(d13_pie()?, |s| e(s.set_decimals(3)), &[(549, 2, 3)])?;
    // v1.3: 474 in a one-series block.
    vector(base(), |s| e(s.set_decimals(3)), &[(474, 2, 3)])
}

fn d16() -> R {
    let mut start = d13_pie()?;
    e(start.set_percentages(true))?;
    vector(
        start,
        |s| {
            e(s.set_real_values(true))?;
            check(s.real_values() == Some(true), || "getter".into())
        },
        &[(7, 5, 7)],
    )
}

fn d17() -> R {
    let mut start = d13_pie()?;
    e(start.set_percentages(true))?;
    e(start.set_real_values(true))?;
    vector(
        start,
        |s| {
            e(s.set_data_labels(false))?;
            check(
                s.data_labels() == Some(false) && s.percentages() == Some(true),
                || "bits kept".into(),
            )
        },
        &[(7, 7, 6)],
    )
}

const C: u32 = 1_065_090;
const REF_C: &str = "04 03 D0 00 02";
/// LAY-02 §2.6's `C::t` descending entry, 24 bytes.
const SORT_CT: &str = "04 03 D0 00 02 02 01 06 00 01 02 01 00 02 01 00 00 01 00 01 00 00 00 00";

fn d18_start() -> Result<Settings, String> {
    let mut s = cx()?;
    e(s.set_source(Source::Related))?;
    Ok(s)
}

/// `a` with `old` bytes at `at` replaced by `new`.
fn spliced(a: &[u8], at: usize, old: usize, new: &[u8]) -> Vec<u8> {
    let mut v = a.to_vec();
    v.splice(at..at + old, new.iter().copied());
    v
}

fn d18() -> R {
    let a = d18_start()?;
    check(
        a.bytes[121..128] == hex("02 01 00 00 00 00 00") && a.related_table().is_none(),
        || "default part".into(),
    )?;
    let mut b = a.clone();
    e(b.set_related_table(Some(C)))?;
    check(b.bytes.len() == 1187, || format!("{} bytes", b.bytes.len()))?;
    check(b.bytes == spliced(&a.bytes, 121, 3, &hex(REF_C)), || {
        "121–125 ≠ 04 03 D0 00 02, rest shifted by 2".into()
    })?;
    check(b.related_table() == Some(C), || "getter".into())?;
    let mut back = b.clone();
    e(back.set_related_table(None))?;
    check(back == a, || "back to <inconnu>".into())
}

fn d19_block() -> Result<(Settings, Settings), String> {
    let mut a = d18_start()?;
    e(a.set_related_table(Some(C)))?;
    let mut b = a.clone();
    e(b.set_related_sort(&[SortEntry::new(C, 6, true)]))?;
    Ok((a, b))
}

fn d19() -> R {
    let (a, b) = d19_block()?;
    check(b.bytes.len() == 1211, || format!("{} bytes", b.bytes.len()))?;
    let want = [hex("00 00 00 01"), hex(SORT_CT)].concat();
    check(b.bytes == spliced(&a.bytes, 126, 4, &want), || {
        "126–129 count 1, the entry, rest shifted by 24".into()
    })?;
    check(
        b.related_sort() == Some(vec![SortEntry::new(C, 6, true)]) && b.related_table() == Some(C),
        || "getters".into(),
    )?;
    let mut back = b.clone();
    e(back.set_related_sort(&[]))?;
    check(back == a, || "back to unsorted".into())
}

/// After the reference and sort every getter and setter follows the 26
/// bytes, with the series shift on top; series still add and remove.
fn related_shift() -> R {
    let one = d18_start()?;
    let (_, b) = d19_block()?;
    check(
        b.text_styles() == one.text_styles()
            && (0..3).all(|i| b.number_format(i) == one.number_format(i))
            && b.grid_colours() == one.grid_colours()
            && b.y_series() == Some(2)
            && b.decimals() == Some(2)
            && b.x_label_angle() == one.x_label_angle(),
        || "getters".into(),
    )?;
    let mut g = b.clone();
    e(g.set_major_grid(true))?;
    check(diff(&b.bytes, &g.bytes) == [(398 + 75 + 26, 0, 2)], || {
        format!("grid {:?}", diff(&b.bytes, &g.bytes))
    })?;
    let mut s = b.clone();
    check(e(s.remove_y_series())? == 2, || "remove".into())?;
    check(
        s.bytes.len() == 1110 + 26 && s.y_series() == Some(1),
        || "one series".into(),
    )?;
    check(s.related_sort() == b.related_sort(), || "sort kept".into())?;
    e(s.add_y_series())?;
    check(s == b, || "1 → 2 with related part".into())
}

fn d18_d19_file() -> R {
    let (mut f, id, c) = built()?;
    let l = Layout::default();
    e(add_series(&mut f, id, c, field_ref(1), None, WHO, l))?;
    let n = format!("04/05/{id:02X}/05/{c:02X}/8B/000A/00");
    let mut s = e(read_chart(&f, id, c))?.settings.ok_or("settings")?;
    e(s.set_source(Source::Related))?;
    e(s.set_related_table(Some(C)))?;
    e(update_chart(&mut f, id, c, &[], Some(&s), WHO, l))?;
    check(value(&f, &n)? == Some(hex("04A3")), || "04A3".into())?;
    e(s.set_related_sort(&[SortEntry::new(C, 6, true)]))?;
    e(update_chart(&mut f, id, c, &[], Some(&s), WHO, l))?;
    check(value(&f, &n)? == Some(hex("04BB")), || "04BB".into())?;
    let back = e(read_chart(&f, id, c))?.settings.ok_or("settings")?;
    check(back.bytes == s.bytes, || "round trip".into())?;
    check(
        back.related_table() == Some(C) && back.related_sort().map(|v| v.len()) == Some(1),
        || "read back".into(),
    )
}

/// v1.3 §2.4: the sort's field index key `8B/0000`, absent before any
/// sort, `C::t` + `00 01` with it, emptied without it; not under the
/// title's `0000/05`.
fn sort_index_file() -> R {
    let (mut f, id, c) = built()?;
    let l = Layout::default();
    let k = format!("04/05/{id:02X}/05/{c:02X}/8B/0000");
    let sort_index = |f: &[u8]| e(read_chart(f, id, c)).map(|ch| ch.sort_index);
    check(sort_index(&f)?.is_none(), || "absent before".into())?;
    let mut s = e(read_chart(&f, id, c))?.settings.ok_or("settings")?;
    let title = value(&f, &format!("04/05/{id:02X}/05/{c:02X}/0000/05/05"))?;
    e(s.set_source(Source::Related))?;
    e(s.set_related_table(Some(C)))?;
    e(s.set_related_sort(&[SortEntry::new(C, 6, true)]))?;
    e(update_chart(&mut f, id, c, &[], Some(&s), WHO, l))?;
    let want = hex("04 03 D0 00 02 02 01 06 00 01");
    check(value(&f, &k)? == Some(want.clone()), || {
        format!("{:02X?}", value(&f, &k))
    })?;
    check(sort_index(&f)? == Some(want), || "read back".into())?;
    check(
        value(&f, &format!("04/05/{id:02X}/05/{c:02X}/0000/05/05"))? == title,
        || "title untouched".into(),
    )?;
    e(s.set_related_sort(&[]))?;
    e(update_chart(&mut f, id, c, &[], Some(&s), WHO, l))?;
    check(sort_index(&f)? == Some(vec![]), || "emptied".into())
}

fn related_series() -> R {
    let (mut f, id, c) = built()?;
    let l = Layout::default();
    let mut s = e(read_chart(&f, id, c))?.settings.ok_or("settings")?;
    e(s.set_source(Source::Related))?;
    e(update_chart(&mut f, id, c, &[], Some(&s), WHO, l))?;
    // (x = field 6, y = field 7); record 0 is the parent.
    let recs = [("p", "0")];
    let kids = vec![("b", "2"), ("c", "3"), ("a", "1")];
    let ev = |calc: &Calc, r: &(&str, &str)| match calc.source.get(9) {
        Some(6) => r.0.to_owned(),
        Some(7) => r.1.to_owned(),
        _ => "name".to_owned(),
    };
    let cmp = |e: &SortEntry, a: &(&str, &str), b: &(&str, &str)| match e.field {
        6 => a.0.cmp(b.0),
        _ => a.1.cmp(b.1),
    };
    let ch = e(read_chart(&f, id, c))?;
    // No table chosen: nothing to show.
    let d = e(series_related(
        &ch,
        &recs,
        Some(0),
        |_, _| Some(kids.clone()),
        cmp,
        ev,
    ))?;
    check(d.categories.is_empty(), || format!("{d:?}"))?;
    e(s.set_related_table(Some(C)))?;
    e(update_chart(&mut f, id, c, &[], Some(&s), WHO, l))?;
    let ch = e(read_chart(&f, id, c))?;
    check(
        matches!(
            series(&ch, &recs, Some(0), ev),
            Err(ChartError::UnsupportedSource(Source::Related))
        ),
        || "series() refuses related records".into(),
    )?;
    let mut asked = 0;
    let rel = |o: u32, p: &(&str, &str)| {
        asked = o;
        (p.0 == "p").then(|| kids.clone())
    };
    let d = e(series_related(&ch, &recs, Some(0), rel, cmp, ev))?;
    check(
        asked == C && d.categories == ["b", "c", "a"] && d.ys[0].values == ["2", "3", "1"],
        || format!("unsorted {d:?}"),
    )?;
    e(s.set_related_sort(&[SortEntry::new(C, 6, true)]))?;
    e(update_chart(&mut f, id, c, &[], Some(&s), WHO, l))?;
    let ch = e(read_chart(&f, id, c))?;
    let d = e(series_related(
        &ch,
        &recs,
        Some(0),
        |_, _| Some(kids.clone()),
        cmp,
        ev,
    ))?;
    check(
        d.categories == ["c", "b", "a"]
            && d.ys[0].values == ["3", "2", "1"]
            && d.ys[0].name.as_deref() == Some("name"),
        || format!("C::t descending {d:?}"),
    )?;
    check(
        matches!(
            series_related(&ch, &recs, Some(0), |_, _| None, cmp, ev),
            Err(ChartError::UnsupportedSource(Source::Related))
        ),
        || "no records closure → unsupported".into(),
    )
}

fn c40() -> R {
    let mut on = base();
    e(on.set_legend(true))?;
    for (p, code) in [(LegendPosition::Left, 2), (LegendPosition::Right, 3)] {
        vector(
            on.clone(),
            |s| e(s.set_legend_position(p)),
            &[(55, 0, code)],
        )?;
    }
    check(on.bytes[59] == 1, || "59".into())
}

fn c41() -> R {
    let frame = |f| move |s: &mut Settings| e(s.set_legend_frame(f));
    vector(base(), frame(LegendFrame::Rounded), &[(80, 1, 2)])?;
    vector(base(), frame(LegendFrame::None), &[(80, 1, 0)])?;
    vector(base(), |s| e(s.set_legend_frame_width(3)), &[(54, 1, 3)])?;
    check(base().set_legend_frame_width(10).is_err(), || {
        "width 10".into()
    })
}

fn c42() -> R {
    let up = Background::Gradient(Gradient::UpDown);
    vector(
        base(),
        |s| e(s.set_background(up)),
        &[(27, 0, 1), (35, 1, 2)],
    )?;
    // The legend's own, bytes 88 and 96.
    vector(
        base(),
        |s| {
            e(s.set_legend_fill(up))?;
            check(s.legend_fill() == Some(up), || "legend".into())
        },
        &[(88, 0, 1), (96, 1, 2)],
    )
}

fn c60() -> R {
    for (g, centre) in [
        (Gradient::FromUpperRight, 3),
        (Gradient::FromUpperLeft, 2),
        (Gradient::FromLowerRight, 1),
        (Gradient::FromLowerLeft, 0),
    ] {
        let mut start = base();
        start.bytes[100] = 9;
        let g = Background::Gradient(g);
        vector(
            start,
            |s| {
                e(s.set_legend_fill(g))?;
                check(s.legend_fill() == Some(g), || format!("{g:?}"))
            },
            &[(88, 0, 1), (92, 0, 1), (100, 9, centre)],
        )?;
    }
    Ok(())
}

/// C61 and C62: the two colours of each background.
fn c61_c62() -> R {
    let (red, blue) = ([0xFF, 0, 0, 0xFF], [0, 0, 0xFF, 0xFF]);
    let mut s = base();
    check(
        s.background_colour_2() == Some([0xFF; 4]) && s.legend_background_2() == Some([0xFF; 4]),
        || "white by default".into(),
    )?;
    e(s.set_background_colour(red))?;
    check(s.bytes[44..52] == hex("FF0000FF FFFFFFFF"), || "C61".into())?;
    e(s.set_background_colour_2(blue))?;
    check(s.bytes[44..52] == hex("FF0000FF 0000FFFF"), || "C62".into())?;
    e(s.set_legend_background(blue))?;
    e(s.set_legend_background_2(red))?;
    check(
        s.bytes[105..113] == hex("0000FFFF FF0000FF")
            && s.background_colour_2() == Some(blue)
            && s.legend_background_2() == Some(red),
        || "legend".into(),
    )
}

/// C64, C66: the Y axis' limits in the file, after the series' numbers; they
/// move with them as series come and go.
fn c64() -> R {
    let (mut f, id, c) = built()?;
    let l = Layout::default();
    let mut s = e(read_chart(&f, id, c))?.settings.ok_or("settings")?;
    e(s.set_y_minimum(true))?;
    e(s.set_y_maximum(true))?;
    let calcs = [(0x0E, Some(tc("10")?)), (0x0F, Some(tc("200")?))];
    e(update_chart(&mut f, id, c, &calcs, Some(&s), WHO, l))?;
    let n = format!("04/05/{id:02X}/05/{c:02X}");
    for (sub, v) in [("000E", "10"), ("000F", "200")] {
        check(
            value(&f, &format!("{n}/{sub}/05/05"))? == Some(tc(v)?.source),
            || sub.into(),
        )?;
    }
    // Whether each limit is there, and the series with a name.
    let (min, max) = (tc("10")?, tc("200")?);
    let limits = |f: &[u8]| {
        let ch = e(read_chart(f, id, c))?;
        let list = ch.series_list();
        check(list.iter().all(|s| s.labels.is_none()), || {
            "a limit read as a series' calculation".into()
        })?;
        let named = list.iter().filter(|s| s.name.is_some()).count();
        let [a, b] = ch.y_limits();
        Ok::<_, String>((a == Some(&min), b == Some(&max), named))
    };
    let add = |f: &mut Vec<u8>, k: u8, name| {
        e(add_series(f, id, c, field_ref(k), name, WHO, l)).map(|_| ())
    };
    for k in 2..=6 {
        add(&mut f, k, None)?;
        let got = limits(&f)?;
        check(got == (true, true, 1), || format!("{k} series: {got:?}"))?;
    }
    e(remove_series(&mut f, id, c, WHO, l))?;
    let got = limits(&f)?;
    check(got == (true, true, 1), || format!("back to 5: {got:?}"))?;
    // C66: only the first list longer, as in the clipboard XML.
    let mut ch = e(read_chart(&f, id, c))?;
    for (n, want) in [(1u8, 0x0E), (2, 0x10), (6, 0x18)] {
        let mut s = base();
        let entry = s.bytes[300..325].to_vec();
        s.bytes[299] = n;
        for _ in 1..n {
            s.bytes.splice(325..325, entry.clone());
        }
        ch.settings = Some(s);
        check(ch.y_limit_subs() == [want, want + 1], || {
            format!("C66 {n}: {:?}", ch.y_limit_subs())
        })?;
    }
    Ok(())
}

/// v1.7 §2.8: a *Bulles* chart whose lists differ (2/1/1, two Y series given
/// in the clipboard XML) reads each series' data by the lists' own counts.
fn bubble_lists() -> R {
    let (f, id, c) = built()?;
    let mut ch = e(read_chart(&f, id, c))?;
    let mut s = base();
    e(s.set_kind(ChartKind::Bubble))?;
    let entry = s.bytes[300..325].to_vec();
    s.bytes[299] = 2;
    s.bytes.splice(325..325, entry);
    ch.settings = Some(s);
    // Y 0005 and 0007, X 0009, radius 000B, labels 000C; the X axis'
    // minimum is 000D.
    ch.calcs = (5..=0x0D)
        .map(|k| Ok((k, tc(&format!("c{k:X}"))?)))
        .collect::<Result<_, String>>()?;
    let name = |c: &Calc| ch.calcs.iter().find(|x| x.1 == *c).map(|x| x.0);
    let ev = |c: &Calc, _: &()| name(c).map_or(String::new(), |k| format!("{k:X}"));
    let d = e(series(&ch, &[()], Some(0), ev))?;
    let of =
        |y: &fmstore::charts::YSeries| [&y.values, &y.x, &y.radius, &y.labels].map(|v| v.join(","));
    check(
        d.ys.len() == 2
            && of(&d.ys[0]) == ["5", "9", "B", "C"]
            && of(&d.ys[1]) == ["7", "", "", ""],
        || format!("{d:?}"),
    )
}

fn c43() -> R {
    let g = Background::Gradient(Gradient::FromUpperRight);
    vector(
        base(),
        |s| e(s.set_background(g)),
        &[(27, 0, 1), (31, 0, 1), (39, 0, 3)],
    )?;
    for g in Gradient::ALL {
        let mut s = base();
        e(s.set_background(Background::Gradient(g)))?;
        check(s.background() == Some(Background::Gradient(g)), || {
            format!("{g:?}")
        })?;
    }
    Ok(())
}

fn c44() -> R {
    vector(base(), |s| e(s.set_major_grid(true)), &[(398, 0, 2)])?;
    vector(base(), |s| e(s.set_minor_grid(true)), &[(398, 0, 1)])?;
    let mut s = base();
    e(s.set_minor_grid(true))?;
    e(s.set_major_grid(true))?;
    e(s.set_major_grid(false))?;
    check(
        s.minor_grid() == Some(true) && s.major_grid() == Some(false),
        || "each grid keeps the other".into(),
    )
}

fn c45() -> R {
    vector(base(), |s| e(s.set_shaded(true)), &[(15, 0, 1)])?;
    vector(base(), |s| e(s.set_three_d(true)), &[(19, 0, 1)])
}

fn c46() -> R {
    vector(
        base(),
        |s| {
            let mut t = s.text(TextRole::Title).ok_or("title")?;
            t.size = 25;
            t.face = 1;
            t.rgba = [0xC0, 0x10, 0x20, 0xFF];
            e(s.set_text_style(TextRole::Title as usize, t))
        },
        &[
            (141, 0, 1),
            (143, 19, 0x19),
            (144, 0x41, 0xC0),
            (145, 0x51, 0x10),
            (146, 0x61, 0x20),
        ],
    )?;
    // §2.6's size bytes, role by role.
    let roles = [
        (TextRole::Legend, 71),
        (TextRole::XLabels, 183),
        (TextRole::XTitle, 204),
        (TextRole::YLabels, 244),
        (TextRole::YTitle, 265),
        (TextRole::XSeriesTitle, 290),
        (TextRole::SeriesTitle, 319),
        (TextRole::DataLabels, 439),
    ];
    for (role, at) in roles {
        let mut s = base();
        s.bytes[at] = 77;
        check(s.text(role).map(|t| t.size) == Some(77), || {
            format!("{role:?}")
        })?;
    }
    vector(base(), |s| e(s.set_y_label_angle(30)), &[(222, 0, 30)])
}

fn c47() -> R {
    vector(base(), |s| e(s.set_y_log(true)), &[(392, 0, 0x04)])?;
    vector(
        base(),
        |s| {
            e(s.set_y_minimum(true))?;
            e(s.set_y_maximum(true))?;
            check(
                s.y_minimum() == Some(true)
                    && s.y_maximum() == Some(true)
                    && s.y_log() == Some(false),
                || "getters".into(),
            )
        },
        &[(392, 0, 0x30)],
    )
}

fn c48() -> R {
    let types = [
        (FormatType::Text, 0),
        (FormatType::Date, 2),
        (FormatType::Time, 4),
        (FormatType::Timestamp, 8),
    ];
    // Annex A has *Nombre* there.
    check(base().y_format() == Some(FormatType::Number), || {
        "number".into()
    })?;
    for (f, code) in types {
        vector(base(), |s| e(s.set_y_format(f)), &[(660, 1, code)])?;
    }
    vector(
        base(),
        |s| e(s.set_x_format(FormatType::Number)),
        &[(448, 0, 1)],
    )?;
    vector(base(), |s| e(s.set_y_decimals(4)), &[(686, 2, 4)])?;
    // Changing the type keeps an X format chosen.
    let mut x = base();
    e(x.set_x_format(FormatType::Date))?;
    vector(x, |s| e(s.set_kind(ChartKind::Line)), &[(11, 0, 2)])
}

/// §2.6's record of a series made from XML.
const XML_RECORD: &str =
    "00 00 00 01 00 00 00 00 00 00 00 0D 3F B6 00 00 00 00 00 0B 28 28 28 FF 00";

/// A block of `n` series made from XML: 25 bytes each after the first
/// series' record, byte 299.
fn from_xml(n: u8) -> Settings {
    let mut b = base().bytes;
    for _ in 1..n {
        b.splice(325..325, hex(XML_RECORD));
    }
    b[299] = n;
    Settings::new(b)
}

/// 4 series from XML and 2 from the dialog are both 1 185 bytes: each is
/// read, edited and grown in its own form.
fn c49() -> R {
    let one = base();
    for (n, len) in [(3u8, 1160), (4, 1185)] {
        let s = from_xml(n);
        check(s.bytes.len() == len, || format!("{} bytes", s.bytes.len()))?;
        check(
            s.y_series() == Some(n) && s.series_count() == Some(u16::from(n)),
            || format!("{n}: {:?}", s.series_count()),
        )?;
        check(
            s.text_styles() == one.text_styles()
                && (0..3).all(|i| s.number_format(i) == one.number_format(i))
                && s.grid_colours() == one.grid_colours()
                && s.y_format() == one.y_format(),
            || "getters follow".into(),
        )?;
        let at = 398 + 25 * (usize::from(n) - 1);
        vector(s, |s| e(s.set_minor_grid(true)), &[(at, 0, 1)])?;
    }
    let mut s = from_xml(3);
    check(e(s.add_y_series())? == 4 && s.bytes.len() == 1185, || {
        "one record more".into()
    })?;
    check(s.text_styles() == one.text_styles(), || "after add".into())?;
    check(e(s.remove_y_series())? == 4 && s == from_xml(3), || {
        "and back".into()
    })?;
    // The dialog's form: three lists of three.
    let mut s = one.clone();
    e(s.add_y_series())?;
    let two = s.clone();
    check(two.series_count() == Some(2), || "dialog, 2".into())?;
    e(s.add_y_series())?;
    check(
        s.bytes.len() == 1260
            && s.series_count() == Some(3)
            && [296, 375, 454].iter().all(|&i| s.bytes[i + 3] == 3)
            && s.text_styles() == one.text_styles(),
        || "dialog, 3".into(),
    )?;
    e(s.remove_y_series())?;
    check(s == two, || "dialog, 3 → 2".into())
}

/// The blocks of 2 and more series BaseCraft 0.1 wrote: read as they are,
/// put right by the first edit.
fn old_blocks() -> R {
    let mut want = base();
    for n in 2..=4u8 {
        let mut fewer = want.clone();
        e(want.add_y_series())?;
        let old = old_series(n);
        check(
            old.series_count() == Some(u16::from(n))
                && old.text_styles() == base().text_styles()
                && old.y_format() == base().y_format(),
            || format!("read {n}"),
        )?;
        let mut s = old.clone();
        e(s.set_legend(false))?;
        check(s.bytes == want.bytes, || format!("{n} put right"))?;
        let mut s = old;
        check(e(s.remove_y_series())? == u16::from(n), || "remove".into())?;
        check(s.bytes == fewer.bytes, || format!("{n} less one"))?;
        e(fewer.add_y_series())?;
        check(fewer == want, || "add".into())?;
    }
    Ok(())
}

/// A tick increment's record, and other blocks not understood: what comes
/// before is read and set, what comes after is neither.
fn unknown_shapes() -> R {
    let mut b = base().bytes;
    b[392] = 1;
    b.splice(
        393..393,
        hex("02 00 01 00 10 00 00 00 14 00 00 00 00 00 00 00"),
    );
    let tick = Settings::new(b);
    check(tick.bytes.len() == 1126, || "1 126".into())?;
    // The same record without the flag: the length alone tells.
    let mut unflagged = tick.clone();
    unflagged.bytes[392] = 0;
    for t in [tick, unflagged] {
        check(
            t.series_count() == Some(1)
                && t.text(TextRole::YTitle).map(|s| s.size) == Some(15)
                && t.y_log() == Some(false)
                && t.major_grid().is_none()
                && t.grid_colours().is_none()
                && t.text(TextRole::DataLabels).is_none()
                && t.y_format().is_none(),
            || "getters".into(),
        )?;
        let mut s = t.clone();
        check(
            s.set_major_grid(true).is_err()
                && s.set_y_decimals(1).is_err()
                && s.set_kind(ChartKind::Scatter).is_err()
                && s.add_y_series().is_err()
                && s.remove_y_series().is_err()
                && s == t,
            || "refused, nothing changed".into(),
        )?;
        let kind = t.bytes[11];
        vector(t, |s| e(s.set_kind(ChartKind::Line)), &[(11, kind, 2)])?;
    }
    // Damaged: counts of 0 and 4 billion, every byte `FF`, every length.
    let mut zero = base().bytes;
    zero[299] = 0;
    let mut huge = base().bytes;
    huge[296..300].fill(0xFF);
    let cut = (0..1200).map(|n| base().bytes.into_iter().cycle().take(n).collect());
    for b in [zero, huge, vec![0xFF; 1110]].into_iter().chain(cut) {
        let whole = b == base().bytes;
        let t = Settings::new(b);
        check(whole || t.grid_colours().is_none(), || {
            format!("{} bytes", t.bytes.len())
        })?;
        let mut s = t.clone();
        check(whole || s.add_y_series().is_err() && s == t, || {
            "series added".into()
        })?;
        let _ = (s.text_styles(), s.background(), s.legend_fill());
        let _ = (s.number_format(2).is_some(), s.y_minimum());
        let _ = s.set_y_label_angle(3);
    }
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
    ("D13 type Secteurs: 11 0 → 4", d13),
    ("D14 Pourcentages: 7 1 → 5", d14),
    ("D15 decimals 2 → 3: 549 (two-series block)", d15),
    ("D16 Valeurs réelles: 7 5 → 7", d16),
    ("D17 values off: 7 7 → 6", d17),
    ("D18 Table liée C: 121–125, +2", d18),
    ("D19 sort C::t descending: 126–129 + entry, +24", d19),
    ("D18/D19 offsets after 121 and series follow", related_shift),
    ("D18/D19 key 00 04A3 / 04BB (file)", d18_d19_file),
    ("D19 sort field index 8B/0000 (file)", sort_index_file),
    ("related series: sort applied", related_series),
    ("C40 legend Gauche / Droite: 55", c40),
    ("C41 legend frame and width: 80, 54", c41),
    ("C42 linear gradient: 27, 35 (legend 88, 96)", c42),
    ("C43 radial gradient: 27, 31, 39", c43),
    ("C44 grids: 398", c44),
    ("C45 Ombré, 3D: 15, 19", c45),
    ("C46 title 141–146, sizes of the roles, Y angle", c46),
    ("C47 Y log, minimum, maximum: 392", c47),
    ("C48 format types: 660, 448; decimals 686", c48),
    ("C49 3 / 4 series from XML: 1 160 / 1 185", c49),
    ("C60 legend radial centre: 100", c60),
    ("C61, C62 second colours: 48–51, 109–112", c61_c62),
    ("C64 Y minimum and maximum: 000e, 000f (file)", c64),
    ("§2.8 Bulles, lists 2/1/1", bubble_lists),
    ("2 to 4 series as BaseCraft 0.1 wrote them", old_blocks),
    ("tick increments, damaged blocks", unknown_shapes),
];

#[test]
fn cht02_summary() {
    let mut t = common::Tally::default();
    for (id, f) in CHT02 {
        let r = f();
        t.check(id, r.is_ok(), || r.err().unwrap_or_default());
    }
    t.skip("3+ Y series: 🔸 extrapolated, not checked against the spec");
    t.skip("sort field index's trailing 00 01: 🔸 meaning");
    t.skip("pie Type de données / Format: 🔸 not observed");
    t.skip("tick increments' record: 🔸 not in the spec");
    t.report("CHT-02 v1.5");
}
