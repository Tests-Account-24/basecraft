//! Layout mode's Chart tool, button icons and object script triggers,
//! written on `assets/blank.fmp12` (no chart, picture store or trigger to
//! build on) and read back.
//! `BASECRAFT_TOOLS_DEMO=<out.fmp12>` keeps the file (checked with
//! `tools/oracle/fms_check.sh`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmp12::layouts::{Bounds, Icon, LayoutObject, icon_position, kind};
use fmp12::save::text_literal_tokens;
use fmp12::scripts::{Calc, Script, Step, id};
use fmp12::triggers::{Trigger, event, mode};
use fmstore::charts::{self as ch, Chart, ChartKind as Kind, Settings, Source};

/// A local style of object type `t`, as Layout mode writes it.
fn style(t: u8) -> Vec<u8> {
    let mut s = vec![
        0x0a, 0x0f, 0x0a, 0x0d, 0x08, 0x01, 0x10, 0x01, 0x1a, 0x07, 0x0a, 0x05, 0x08, 0xe5, 0x04,
        0x18, 0x00,
    ];
    s.extend([0x18, t]);
    s
}

fn b(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\">\
    <g class=\"fm_fill\"><path d=\"M10 3h4v7h7v4h-7v7h-4v-7H3v-4h7z\"/></g></svg>";

#[test]
fn new_chart_icon_button_and_object_triggers_read_back() {
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    let list = vec![Script {
        id: 1,
        name: "Hello".into(),
        options: 0,
        steps: vec![Step::new(id::BEEP)],
    }];
    let f =
        fmp12::File::from_bytes(fmp12::scripts_save::save_scripts(&blank, &list).unwrap()).unwrap();
    let mut layouts = fmp12::layouts::layouts(&f).unwrap();
    let l = &mut layouts[0];
    let mut s = Settings::default_block(&ch::ChartTheme::basecraft_default());
    s.set_kind(Kind::Bar).unwrap();
    s.set_source(Source::CurrentRecord).unwrap();
    let at = fmstore::layouts::Bounds {
        top: 0.0,
        left: 0.0,
        bottom: 200.0,
        right: 400.0,
    };
    let mut chart = Chart::new(at, s).unwrap();
    let calc = |s: &str| {
        let t = text_literal_tokens(s);
        let exec = fmp12::calc::compiled(&t).unwrap();
        Some(fmstore::scripts::Calc { source: t, exec })
    };
    chart.set_calc(ch::TITLE, calc("Sales"));
    chart.set_calc(ch::X_DATA, calc("a¶b"));
    chart.set_calc(ch::y_data(1), calc("1¶2"));
    chart.set_calc(ch::series_name(1), calc("Count"));
    let icon = Icon {
        picture: 1,
        size: 20,
        position: icon_position::LEFT,
    };
    let triggers = vec![
        Trigger {
            event: event::OBJECT_ENTER,
            script: 1,
            modes: mode::BROWSE,
            parameter: Some(Calc(text_literal_tokens("p"))),
        },
        Trigger {
            event: event::OBJECT_EXIT,
            script: 1,
            modes: mode::BROWSE | mode::FIND,
            parameter: None,
        },
    ];
    let top = l
        .parts
        .iter()
        .find(|p| p.kind == 4)
        .map_or(120.0, |p| p.top + 10.0);
    l.objects.insert(
        0,
        LayoutObject {
            id: 1,
            kind: kind::EXTERNAL,
            options: 0x3000_0000,
            bounds: b(top, 20.0, top + 240.0, 380.0),
            style_raw: style(85),
            external: Some((fmp12::layouts::CHART, 19)),
            chart: Some(Box::new(chart.clone())),
            ..Default::default()
        },
    );
    l.objects.insert(
        0,
        LayoutObject {
            id: 2,
            kind: kind::BUTTON,
            options: 0x3000_0000,
            bounds: b(top + 260.0, 20.0, top + 290.0, 140.0),
            style_raw: style(80),
            label: Some(text_literal_tokens("Hello")),
            text: Some("Hello".into()),
            button: Some(fmp12::scripts::targeted_step(id::PERFORM_SCRIPT, 1)),
            icon: Some(icon),
            triggers: triggers.clone(),
            ..Default::default()
        },
    );
    // A popover button with the same icon (field 17.4–6).
    l.objects.insert(
        0,
        LayoutObject {
            id: 3,
            kind: kind::POPOVER_BUTTON,
            options: 0x3000_0008,
            bounds: b(top + 300.0, 20.0, top + 330.0, 140.0),
            style_raw: style(80),
            text: Some("Pop".into()),
            icon: Some(Icon {
                position: icon_position::ICON_ONLY,
                ..icon
            }),
            ..Default::default()
        },
    );
    let mut pictures = std::collections::BTreeMap::new();
    pictures.insert(
        1,
        fmp12::containers::Stored::new_icon("plus.svg", SVG.as_bytes()),
    );
    // The icon goes into the library (LAY-10), then the layouts.
    let out = fmp12::save::save_layouts_with_icons(&f, &layouts, &pictures).unwrap();
    if let Ok(p) = std::env::var("BASECRAFT_TOOLS_DEMO") {
        std::fs::write(p, &out).unwrap();
    }
    let g = fmp12::File::from_bytes(out).unwrap();
    // The chart, as written.
    let back = ch::read_chart(g.bytes(), 1, 1).unwrap();
    let bytes = |c: &Chart| c.settings.as_ref().map(|s| s.bytes.clone());
    assert_eq!((&back.calcs, bytes(&back)), (&chart.calcs, bytes(&chart)));
    // The button's icon and its picture.
    let back = fmp12::layouts::layouts(&g).unwrap();
    let o = back[0].objects.iter().find(|o| o.id == 2).unwrap();
    assert_eq!(o.icon, Some(icon));
    assert_eq!(o.triggers, triggers);
    let lib = fmstore::icons::read_icons(g.bytes()).unwrap();
    assert_eq!(lib[&1].svg, fmstore::icons::import_svg(SVG));
    assert_eq!(lib[&1].name, "plus.svg");
    let seg = fmstore::layouts::read_objects(g.bytes(), back[0].id).unwrap();
    let b = seg.objects.iter().find(|o| o.id == 2).unwrap();
    assert_eq!(b.button_icon().unwrap().icon, Some(1));
    let pop = back[0].objects.iter().find(|o| o.id == 3).unwrap();
    assert_eq!(pop.icon.map(|i| (i.picture, i.position)), Some((1, 1)));
    let t = fmp12::triggers::triggers(&g).unwrap();
    assert_eq!(t.objects[&(back[0].id, 2)], triggers);
    // A second save with the triggers removed and the icon cleared.
    let mut again = back.clone();
    let o = again[0].objects.iter_mut().find(|o| o.id == 2).unwrap();
    o.triggers.clear();
    o.icon = None;
    let h = fmp12::File::from_bytes(fmp12::save::save_layouts(&g, &again).unwrap()).unwrap();
    // The icon stays in the library (LAY-10: nothing removes one).
    assert!(
        fmstore::icons::read_icons(h.bytes())
            .unwrap()
            .contains_key(&1)
    );
    let back = fmp12::layouts::layouts(&h).unwrap();
    let o = back[0].objects.iter().find(|o| o.id == 2).unwrap();
    assert!(o.triggers.is_empty() && o.icon.is_none());
    assert!(fmp12::triggers::triggers(&h).unwrap().objects.is_empty());
}
