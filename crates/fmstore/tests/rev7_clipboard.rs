//! LAY-04 v1.8 §2.12.1: a pasted text's `LocalCSS` is its object's style,
//! its runs are its own.
#![allow(clippy::unwrap_used)]

use fmstore::clipboard::{Target, paste};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, Prop, create_layout, read_objects};
use fmstore::styled::{CharStyle, face, mask};
use fmstore::tables::Author;
use fmstore::themes::object_style;
use fmstore::tree::build_items;
use fmstore::update::Layout;

/// The object's property and the runs as pasted; `none` is no highlight.
#[test]
fn the_object_s_style_and_its_runs() {
    let who = Author {
        user: "user1ab",
        account: "Admin",
    };
    let st = Layout::default();
    let mut f = build_items(Header::new(0x1000), &[], st).unwrap();
    let l = create_layout(&mut f, "L", 1_065_089, NewKind::Form, true, None, who, st).unwrap();
    let run = |t: &str, m: u16, f: u16| {
        format!(
            "<Style><Data>{t}</Data><CharacterStyle mask=\"{m}\"><Font-size>12</Font-size><Face>{f}</Face><Color>#000000</Color></CharacterStyle></Style>"
        )
    };
    let mut faces = |css: &str, runs: &str, p: u64| -> (Option<Prop>, Vec<(u32, u16, u16)>) {
        let xml = format!(
            "<fmxmlsnippet type=\"LayoutObjectList\"><Layout><Object type=\"Text\" key=\"1\" LabelKey=\"0\" flags=\"0\" rotation=\"0\"><Bounds top=\"10\" left=\"10\" bottom=\"40\" right=\"90\"/><TextObj flags=\"0\"><CharacterStyleVector>{runs}</CharacterStyleVector></TextObj><LocalCSS type=\"ObjectCustomStyle\" name=\"\" displayName=\"\"><![CDATA[self:normal .self\n{{\n\t{css};\n}}\n]]></LocalCSS></Object></Layout></fmxmlsnippet>"
        );
        let id = paste(&mut f, &xml, Target::Layout(l), None, who, st)
            .unwrap()
            .created[0]
            .1;
        let all = read_objects(&f, l).unwrap();
        let o = all.get(id).unwrap();
        let own = object_style(o).unwrap().local.get(&p).cloned();
        let runs = o.styled.as_ref().map(|s| s.to_styled().chars);
        let runs = runs.unwrap_or_default();
        let run = |(a, c): &(u32, CharStyle)| (*a, c.mask(), c.face());
        (own, runs.iter().map(run).collect())
    };
    let two = run("Alpha", 0, 0) + &run("Beta", mask::UPPER, face::UPPER);
    let runs = vec![(0, 0, 0), (5, mask::UPPER, face::UPPER)];
    assert_eq!(
        faces("text-transform: lowercase", &two, 75),
        (Some(Prop::Int(4)), runs)
    );
    let two = run("Alpha", 0, 0) + &run("Beta", mask::HIGHLIGHT, 0);
    let runs = vec![(0, 0, 0), (5, mask::HIGHLIGHT, 0)];
    assert_eq!(
        faces("-fm-highlight-color: rgba(100%,50%,0%,1)", &two, 609),
        (Some(Prop::Color([1.0, 0.5, 0.0, 1.0])), runs)
    );
    let one = run("Alpha", 0, 0);
    assert_eq!(
        faces("-fm-highlight-color: none", &one, 609),
        (None, vec![])
    );
    // Pasted faces 2 and 4 with every mask bit are small caps and
    // superscript, not italic and underline.
    let two = run("Al", 0x7FB6, 2) + &run("pha", 0x7FB6, 4);
    let runs = faces("color: black", &two, 67).1;
    let drawn: Vec<u16> = runs
        .iter()
        .map(|r| CharStyle::new(r.1, 0, r.2, 12, [0; 4]).faces())
        .collect();
    assert_eq!(drawn, [face::SMALL_CAPS, face::SUPER]);
}
