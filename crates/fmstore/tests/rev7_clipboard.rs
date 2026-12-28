//! LAY-04 v1.7 §2.12: a pasted text whose `LocalCSS` and runs disagree.
#![allow(clippy::unwrap_used)]

use fmstore::clipboard::{Target, paste};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, create_layout, read_objects};
use fmstore::styled::{face, mask};
use fmstore::tables::Author;
use fmstore::tree::build_items;
use fmstore::update::Layout;

/// A style a run overrides (its mask) is the run's; `none` is no highlight.
#[test]
fn a_run_wins_over_the_object_s_style() {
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
    let mut faces = |css: &str, runs: &str| -> Vec<(u32, u16, u16)> {
        let xml = format!(
            "<fmxmlsnippet type=\"LayoutObjectList\"><Layout><Object type=\"Text\" key=\"1\" LabelKey=\"0\" flags=\"0\" rotation=\"0\"><Bounds top=\"10\" left=\"10\" bottom=\"40\" right=\"90\"/><TextObj flags=\"0\"><CharacterStyleVector>{runs}</CharacterStyleVector></TextObj><LocalCSS type=\"ObjectCustomStyle\" name=\"\" displayName=\"\"><![CDATA[self:normal .self\n{{\n\t{css};\n}}\n]]></LocalCSS></Object></Layout></fmxmlsnippet>"
        );
        let id = paste(&mut f, &xml, Target::Layout(l), None, who, st)
            .unwrap()
            .created[0]
            .1;
        let all = read_objects(&f, l).unwrap();
        let s = all.get(id).unwrap().styled.clone();
        let runs = s.map(|s| s.to_styled().chars).unwrap_or_default();
        runs.iter().map(|(a, c)| (*a, c.mask(), c.face())).collect()
    };
    let two = run("Alpha", 0, 0) + &run("Beta", mask::UPPER, face::UPPER);
    assert_eq!(
        faces("text-transform: lowercase", &two),
        [(0, mask::UPPER, face::LOWER), (5, mask::UPPER, face::UPPER)]
    );
    let two = run("Alpha", 0, 0) + &run("Beta", mask::HIGHLIGHT, 0);
    assert_eq!(
        faces("-fm-highlight-color: rgba(100%,100%,0%,1)", &two),
        [
            (0, mask::HIGHLIGHT, face::HIGHLIGHT),
            (5, mask::HIGHLIGHT, 0)
        ]
    );
    assert_eq!(faces("-fm-highlight-color: none", &two[..0]), []);
    let one = run("Alpha", 0, 0);
    assert_eq!(faces("-fm-highlight-color: none", &one), []);
}
