//! Charts in `fixtures/charts.fmp12`: a file made by `basecraft-cli` (Sales
//! and Regions tables) whose 14 charts were pasted into the Sales layout in
//! FileMaker Pro 26, read and written through `fmstore::charts` (CHT-01,
//! CHT-02) by `fmp12::layouts` and `fmp12::save`.
#![allow(clippy::unwrap_used)]

use fmstore::charts::{
    self as ch, Chart, ChartKind as Kind, Source, TITLE, X_TITLE, series_name, y_data,
};
use fmstore::scripts::Calc;

fn fixture() -> fmp12::File {
    fmp12::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/charts.fmp12"
    ))
    .unwrap()
}

fn chart(f: &fmp12::File, o: u64) -> Chart {
    let l = fmp12::layouts::layouts(f).unwrap();
    let o = l[0].objects.iter().find(|x| x.id == o).unwrap();
    *o.chart.clone().unwrap()
}

fn settings(c: &Chart) -> &ch::Settings {
    c.settings.as_ref().unwrap()
}

fn text(s: &str) -> Calc {
    let t = fmp12::save::text_literal_tokens(s);
    Calc {
        exec: fmp12::calc::compiled(&t).unwrap(),
        source: t,
    }
}

#[test]
fn charts_of_the_fixture() {
    let f = fixture();
    let l = fmp12::layouts::layouts(&f).unwrap();
    // In creation (id) order; the list itself is front to back.
    let mut objects: Vec<_> = l[0].objects.iter().collect();
    objects.sort_by_key(|o| o.id);
    let kinds: Vec<Kind> = objects
        .iter()
        .filter_map(|o| settings(o.chart.as_deref()?).kind())
        .collect();
    use Kind::*;
    assert_eq!(
        kinds,
        [
            Column,
            Column,
            StackedColumn,
            PositiveNegativeColumn,
            Bar,
            StackedBar,
            Line,
            Area,
            Pie,
            Scatter,
            Bubble,
            Column,
            Column,
            Column
        ]
    );
    // Two series, legend and data points, found set.
    let two = chart(&f, 2);
    let s = settings(&two);
    assert!(two.calc(y_data(2)).is_some() && two.calc(y_data(3)).is_none());
    assert_eq!((s.legend(), s.data_labels()), (Some(true), Some(true)));
    assert_eq!(s.source(), Some(Source::FoundSet));
    // Bubble: two series and a size.
    let bubble = chart(&f, 11);
    assert!(bubble.calc(series_name(2)).is_some());
    // Delimited data of the current record; colour themes.
    let earth = chart(&f, 12);
    assert_eq!(settings(&earth).source(), Some(Source::CurrentRecord));
    assert!(earth.calc(X_TITLE).is_some());
    assert_ne!(
        settings(&earth).colour_theme(),
        settings(&chart(&f, 13)).colour_theme()
    );
    // Related records of Regions.
    let rel = chart(&f, 14);
    assert_eq!(settings(&rel).source(), Some(Source::Related));
    assert!(settings(&rel).related_table().is_some());
    // FileMaker's own blocks are wholly understood, whatever their series:
    // the last bytes read are at their place.
    for o in &objects {
        let c = o.chart.as_deref().unwrap();
        let s = settings(c);
        let n = s.series_count().unwrap();
        assert_eq!(Some(n), s.y_series().map(u16::from), "chart {}", o.id);
        assert!(c.calc(y_data(n)).is_some() && c.calc(y_data(n + 1)).is_none() || n > 1);
        assert_eq!(s.text_styles().len(), 9, "chart {}", o.id);
        assert!(s.major_grid().is_some() && s.y_decimals().is_some());
    }
    let one = chart(&f, 1);
    let one = settings(&one);
    assert_eq!(
        (one.legend(), one.data_labels()),
        (Some(false), Some(false))
    );
}

/// Chart Setup edits written by `save_layouts` read back; the other charts
/// keep their bytes.
#[test]
fn chart_edits_are_saved() {
    let f = fixture();
    let mut layouts = fmp12::layouts::layouts(&f).unwrap();
    let before: Vec<Chart> = layouts[0]
        .objects
        .iter()
        .filter_map(|o| o.chart.as_deref().cloned())
        .collect();
    let l = layouts.iter_mut().find(|l| l.id == 1).unwrap();
    let o = l.objects.iter_mut().find(|o| o.id == 2).unwrap();
    let c = o.chart.as_mut().unwrap();
    c.set_calc(TITLE, Some(text("New title")));
    c.set_calc(series_name(2), Some(text("Costs")));
    c.set_calc(X_TITLE, Some(text("Months")));
    let s = c.settings.as_mut().unwrap();
    s.set_kind(Kind::Line).unwrap();
    s.set_legend(false).unwrap();
    s.set_source(Source::Related).unwrap();
    s.set_related_table(Some(130)).unwrap();
    let edited = (**c).clone();
    let out = fmp12::save::save_layouts(&f, &layouts).unwrap();
    // `BASECRAFT_CHART_DEMO=<out.fmp12>` keeps the file (checked with
    // `tools/oracle/fms_check.sh`).
    if let Ok(p) = std::env::var("BASECRAFT_CHART_DEMO") {
        std::fs::write(p, &out).unwrap();
    }
    let g = fmp12::File::from_bytes(out).unwrap();
    let c = chart(&g, 2);
    assert_eq!(c.calc(TITLE), Some(&text("New title")));
    assert_eq!(c.calc(series_name(2)), Some(&text("Costs")));
    let s = settings(&c);
    assert_eq!(
        (s.kind(), s.legend(), s.source(), s.related_table()),
        (
            Some(Kind::Line),
            Some(false),
            Some(Source::Related),
            Some(130)
        )
    );
    let bytes = |c: &Chart| c.settings.as_ref().map(|s| s.bytes.clone());
    assert_eq!((&c.calcs, bytes(&c)), (&edited.calcs, bytes(&edited)));
    for b in before.iter().filter(|b| b.object.id != 2) {
        let a = chart(&g, u64::from(b.object.id));
        assert_eq!((&a.calcs, bytes(&a)), (&b.calcs, bytes(b)));
    }
}

/// CHT-02 v1.7 §2.8: the Y axis' limits of a two-series chart (C68: `0014`,
/// `0015`) are kept by a save that changes another part of the chart.
#[test]
fn y_limits_stay_on_save() {
    let mut layouts = fmp12::layouts::layouts(&fixture()).unwrap();
    let mut edit = |f: &fmp12::File, set: &dyn Fn(&mut Chart)| {
        let l = layouts.iter_mut().find(|l| l.id == 1).unwrap();
        let o = l.objects.iter_mut().find(|o| o.id == 2).unwrap();
        set(o.chart.as_mut().unwrap());
        let out = fmp12::save::save_layouts(f, &layouts).unwrap();
        fmp12::File::from_bytes(out).unwrap()
    };
    let f = edit(&fixture(), &|c| {
        let s = c.settings.as_mut().unwrap();
        s.set_y_minimum(true).unwrap();
        s.set_y_maximum(true).unwrap();
        let [min, max] = c.y_limit_subs();
        assert_eq!((min, max), (0x14, 0x15));
        c.set_calc(min, Some(text("10")));
        c.set_calc(max, Some(text("200")));
    });
    let g = edit(&f, &|c| c.set_calc(TITLE, Some(text("New title"))));
    for f in [f, g] {
        let c = chart(&f, 2);
        assert_eq!(c.y_limits(), [Some(&text("10")), Some(&text("200"))]);
    }
}
