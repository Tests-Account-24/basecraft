//! LAY-06 v1.7 §2.5: rotation geometry (V20, V26), the drawing turn and
//! the PDF transform matrix (V27).

use fmstore::layouts::{Block, Bounds, ROTATE_STEP, Value, clockwise_quarters};
use fmstore::paginate::PageSetup;
use fmstore::pdf::{Dash, Geometry, Group, PdfOptions, PdfPage, Shape, write_pdf};
use fmstore::themes::{ObjectStyle, style_rotation, with_rotation};

fn b(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

#[test]
fn v26_quarter_turn_about_the_centre() {
    // R1 120 × 30, centre (174, 87).
    let r1 = b(159.0, 27.0, 189.0, 147.0);
    let one = r1.quarter_turn();
    assert_eq!(one, b(114.0, 72.0, 234.0, 102.0));
    let four = one.quarter_turn().quarter_turn().quarter_turn();
    assert_eq!(four, r1);
    // The angle after each *Rotation*: 2700, 1800, 900, 0.
    let mut t = 0;
    let seen: Vec<u64> = (0..4)
        .map(|_| {
            t = (t + ROTATE_STEP) % 3600;
            t
        })
        .collect();
    assert_eq!(seen, [2700, 1800, 900, 0]);
}

#[test]
fn v20_turns_round_to_whole_points() {
    let vn = b(788.0, 1131.0, 811.0, 1191.0);
    let one = vn.quarter_turn();
    assert_eq!(one, b(770.0, 1150.0, 830.0, 1173.0));
    assert_eq!(one.quarter_turn(), b(789.0, 1132.0, 812.0, 1192.0));
}

#[test]
fn counter_clockwise_angles_draw_as_clockwise_quarters() {
    assert_eq!(clockwise_quarters(0), Some(0));
    assert_eq!(clockwise_quarters(2700), Some(1));
    assert_eq!(clockwise_quarters(1800), Some(2));
    assert_eq!(clockwise_quarters(900), Some(3));
    assert_eq!(clockwise_quarters(450), None);
    // The frame drawn before the turn: R1's unrotated rectangle.
    let stored = b(114.0, 72.0, 234.0, 102.0);
    assert_eq!(stored.unrotated(2700), b(159.0, 27.0, 189.0, 147.0));
    assert_eq!(stored.unrotated(1800), stored);
}

#[test]
fn rotation_in_style_bytes() {
    let raw = ObjectStyle::default_for(70).encode().encode();
    assert_eq!(style_rotation(&raw), 0);
    let r = with_rotation(&raw, 2700);
    assert_eq!(style_rotation(&r), 2700);
    let rec = Block(vec![(5, Value::Bytes(r))]);
    assert_eq!(ObjectStyle::of(&rec).and_then(|s| s.class), Some(70));
}

#[test]
fn v27_pdf_turns_a_rotated_object_with_a_matrix() {
    // R1 stored at 114, 72, 234, 102 (centre x 87, y 174), rotation 2700:
    // a quarter turn clockwise, (x, y) → (−y, x) about the centre.
    let frame = b(159.0, 27.0, 189.0, 147.0);
    let page = PdfPage {
        groups: vec![Group {
            bounds: b(0.0, 0.0, 842.0, 595.0),
            shapes: vec![Shape::Rotated {
                bounds: b(114.0, 72.0, 234.0, 102.0),
                tenths: 2700,
                shapes: vec![Shape::Path {
                    bounds: frame,
                    geometry: Geometry::Rect { radius: 0.0 },
                    fill: Some([0.0; 3]),
                    stroke: None,
                    dash: Dash::Solid,
                }],
            }],
            cut: None,
            starts: true,
        }],
    };
    let opts = PdfOptions {
        stored: true,
        ..PdfOptions::default()
    };
    let pdf = write_pdf(&[page], &PageSetup::default(), &[], &opts).unwrap();
    // The first stream is the page's content (zlib).
    let at = |pat: &[u8]| pdf.windows(pat.len()).position(|w| w == pat).unwrap();
    let start = at(b"stream") + 8;
    let raw = &pdf[start..at(b"endstream")];
    let text = String::from_utf8(fmstore::xlsx::inflate(&raw[2..]).unwrap()).unwrap();
    // e = cx + cy = 261, f = cy − cx = 87.
    assert!(text.contains("0 1 -1 0 261 87 cm"), "{text}");
}

/// LAY-06 v1.8 V28: `O1` 61 × 20, W − H odd: a half point rounded up each
/// turn, so four turns do not give the start back.
#[test]
fn v28_odd_sides_drift_half_a_point_a_turn() {
    let mut o1 = b(625.0, 327.0, 645.0, 388.0);
    let mut seen = Vec::new();
    for _ in 0..8 {
        o1 = o1.quarter_turn();
        seen.push(o1);
    }
    assert_eq!(
        seen[..4],
        [
            b(605.0, 348.0, 666.0, 368.0),
            b(626.0, 328.0, 646.0, 389.0),
            b(606.0, 349.0, 667.0, 369.0),
            b(627.0, 329.0, 647.0, 390.0),
        ]
    );
    assert_eq!(seen[7], b(629.0, 331.0, 649.0, 392.0));
}

/// LAY-06 v1.8: a turned rectangle starting above the layout is moved to
/// 0 (top −20.5 → 0), its size kept.
#[test]
fn v28_turned_bounds_stay_inside_the_layout() {
    assert_eq!(
        b(0.0, 0.0, 20.0, 61.0).quarter_turn(),
        b(0.0, 21.0, 61.0, 41.0)
    );
}

/// LAY-06 v1.8 V29: an angle that is not a multiple of 90° is kept (drawn
/// unrotated), *Rotation* adds 270° modulo 360° and turns the bounds.
#[test]
fn v29_other_angles_turn_by_270() {
    let mut t = 450;
    let mut r45 = b(625.0, 527.0, 655.0, 647.0);
    let mut seen = Vec::new();
    for _ in 0..4 {
        t = (t + ROTATE_STEP) % 3600;
        r45 = r45.quarter_turn();
        seen.push((t, r45));
    }
    let (a, c) = (b(580.0, 572.0, 700.0, 602.0), b(625.0, 527.0, 655.0, 647.0));
    assert_eq!(seen, [(3150, a), (2250, c), (1350, a), (450, c)]);
    for t in [450, 300, 1350, 3150] {
        assert_eq!(clockwise_quarters(t), None);
        assert_eq!(c.unrotated(t), c);
    }
    let raw = with_rotation(&ObjectStyle::default_for(70).encode().encode(), 450);
    assert_eq!(style_rotation(&raw), 450);
}
