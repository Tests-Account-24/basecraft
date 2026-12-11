//! SCR-16 v1.2 §2.4 (W12–W16): New Window's style value as the options
//! dialog writes it, through [`fmstore::windows`]: the defaults of each
//! style, one option cleared at a time, and which boxes each style greys.

use fmstore::windows::{
    DEFAULTS, STYLE_CARD, STYLE_DIALOG, STYLE_DOCUMENT, STYLE_FLOATING, bits, option_enabled,
    set_option, step_style, style_bytes, style_of, value_of,
};

const CLEARED: [u32; 6] = [
    bits::CLOSE,
    bits::RESIZE,
    bits::MINIMIZE,
    bits::MAXIMIZE,
    bits::MENU_BAR,
    bits::TOOLBARS,
];

fn cleared(style: u8, opts: &[u32]) -> Vec<u32> {
    opts.iter()
        .map(|&b| set_option(DEFAULTS[usize::from(style)], b, false))
        .collect()
}

#[test]
fn w12_defaults() {
    assert_eq!(
        DEFAULTS.map(|v| v as u64),
        [1076299266, 3223783168, 3223651844, 3222339600]
    );
    for (s, v) in DEFAULTS.iter().enumerate() {
        assert_eq!(style_of(*v), s as u8);
        assert_eq!(style_bytes(s as u8), v.to_be_bytes());
    }
    // A step without a value, or a short one, is Document.
    assert_eq!(value_of(None), DEFAULTS[0]);
    assert_eq!(value_of(Some(&[1, 2])), DEFAULTS[0]);
    // v1.0's pasted value is a Document too.
    assert_eq!(style_of(0x0037_0602), STYLE_DOCUMENT);
    let s = fmstore::windows::new_window_styled(None, Default::default(), STYLE_CARD);
    assert_eq!(step_style(&s), STYLE_CARD);
}

#[test]
fn w13_w16_one_option_cleared() {
    assert_eq!(
        cleared(STYLE_DOCUMENT, &CLEARED),
        [
            0xC026_0602,
            0xC027_0402,
            0xC025_0602,
            0xC023_0602,
            0x4027_0202,
            0x4007_0602
        ]
    );
    assert_eq!(
        cleared(STYLE_FLOATING, &CLEARED),
        [
            0xC026_0700,
            0xC027_0500,
            0xC025_0700,
            0xC023_0700,
            0xC027_0300,
            0xC007_0700
        ]
    );
    let dialog = [
        bits::CLOSE,
        bits::RESIZE,
        bits::MENU_BAR,
        bits::MAXIMIZE,
        bits::TOOLBARS,
    ];
    assert_eq!(
        cleared(STYLE_DIALOG, &dialog),
        [
            0xC024_0604,
            0xC025_0404,
            0xC025_0204,
            0xC021_0604,
            0xC005_0604
        ]
    );
    assert_eq!(
        cleared(STYLE_CARD, &[bits::CLOSE, bits::DIM]),
        [0xC010_0010, 0xC001_0010]
    );
    // Document: the high bit stays once a frame option changed.
    let back = set_option(0xC026_0602, bits::CLOSE, true);
    assert_eq!(back, 0xC027_0602);
}

#[test]
fn options_by_style() {
    let boxes = [
        bits::CLOSE,
        bits::RESIZE,
        bits::MINIMIZE,
        bits::MAXIMIZE,
        bits::MENU_BAR,
        bits::TOOLBARS,
        bits::DIM,
    ];
    let enabled = |s: u8| boxes.map(|b| option_enabled(s, b));
    let t = true;
    let f = false;
    assert_eq!(enabled(STYLE_DOCUMENT), [t, t, t, t, t, t, f]);
    assert_eq!(enabled(STYLE_FLOATING), [t, t, t, t, t, t, f]);
    assert_eq!(enabled(STYLE_DIALOG), [t, t, f, t, t, t, f]);
    assert_eq!(enabled(STYLE_CARD), [t, f, f, f, f, f, t]);
    // The defaults' states: on where §2.4 says on, off where greyed off.
    let on = |s: u8| boxes.map(|b| DEFAULTS[usize::from(s)] & b != 0);
    assert_eq!(on(STYLE_DOCUMENT), [t, t, t, t, t, t, f]);
    assert_eq!(on(STYLE_FLOATING), [t, t, t, t, t, t, f]);
    assert_eq!(on(STYLE_DIALOG), [t, t, f, t, t, t, f]);
    assert_eq!(on(STYLE_CARD), [t, f, f, f, f, f, t]);
}
