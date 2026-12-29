//! The storage-independent rules of the window steps (SCR-16 §2, LAY-07
//! §2.3): what Show/Hide Toolbars, Menubar and Text Ruler, View As and
//! Set Zoom Level make of their parameter, which window Select, Close,
//! Move/Resize Window and Set Window Title act on and the geometry they
//! set, and when Show Custom Dialog (SCR-21 §2.3) writes its input. The
//! windows are the host's.

use super::{MIN_HEIGHT, MIN_WIDTH, WINDOW_MISSING};
use crate::layouts::Views;
use crate::scripts::{HIDE, SHOW, TOGGLE, VIEW_CYCLE, ZOOM_LEVELS};

/// The window a step acts on among `names` (back to front): the front one
/// without a name; else the front-most named `name`, without regard to
/// case and otherwise exactly: no trimming, no prefix (SCR-16 v1.1, W10);
/// 112 when none is.
pub fn target<S: AsRef<str>>(names: &[S], name: Option<&str>) -> Result<usize, u16> {
    match name {
        None => names.len().checked_sub(1).ok_or(WINDOW_MISSING),
        Some(n) => {
            let n = n.to_lowercase();
            names
                .iter()
                .rposition(|w| w.as_ref().to_lowercase() == n)
                .ok_or(WINDOW_MISSING)
        }
    }
}

/// New Window, Move/Resize Window: `[height, width, top, left]` with the
/// given values of `g` set; sizes raised to [`MIN_WIDTH`] × [`MIN_HEIGHT`],
/// positions may be negative.
pub fn place(cur: [i32; 4], g: [Option<i32>; 4]) -> [i32; 4] {
    let [h, w, t, l] = cur;
    [
        g[0].map_or(h, |h| h.max(MIN_HEIGHT)),
        g[1].map_or(w, |w| w.max(MIN_WIDTH)),
        g[2].unwrap_or(t),
        g[3].unwrap_or(l),
    ]
}

/// Adjust Window, Resize to Fit (SCR-16 §2.3): `[height, width, top,
/// left]` at (0, 0), sized to `size` (height, width) when the host gives
/// the layout's size in its own frame, else the size kept.
pub fn resize_to_fit(cur: [i32; 4], size: Option<(i32, i32)>) -> [i32; 4] {
    let (h, w) = size.unwrap_or((cur[0], cur[1]));
    [h, w, 0, 0]
}

/// The name of a window New Window opens without one (SCR-11 §2.5:
/// `nav - 2`): the front window's name, less the number New Window gave
/// it, then ` - ` and the number of windows it makes, `open` being the
/// names of all the open ones; the next free number when a window has that
/// name. A name that ends in a number of its own (`Orders - 2026`) keeps
/// it, unless it is the name of the file `file` or of a window, numbered.
pub fn new_window_name<S: AsRef<str>>(front: &str, open: &[S], file: &str) -> String {
    let taken = |n: &str| open.iter().any(|w| w.as_ref().eq_ignore_ascii_case(n));
    let base = front
        .rsplit_once(" - ")
        .filter(|(b, n)| n.parse::<u32>().is_ok() && (*b == file || taken(b)))
        .map_or(front, |b| b.0);
    (open.len() + 1..)
        .map(|n| format!("{base} - {n}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// Show Custom Dialog writes its input only for a button (pressed, from
/// 1) with « valider » (`commits`, by button).
pub fn dialog_commits(commits: &[bool], button: usize) -> bool {
    button
        .checked_sub(1)
        .and_then(|i| commits.get(i))
        .copied()
        .unwrap_or(false)
}

/// Show (1), Hide (2), Toggle (3); other values leave `on`.
pub fn show_hide(on: bool, param: u16) -> bool {
    match param {
        SHOW => true,
        HIDE => false,
        TOGGLE => !on,
        _ => on,
    }
}

/// View As: the view (0 Form, 1 List, 2 Table) `param` goes to from
/// `current`: any of the three, allowed or not; Cycle goes to the next
/// one `views` allows. `None` leaves the view.
pub fn view_as(param: u16, views: Views, current: u8) -> Option<u8> {
    match param {
        p @ 1..=3 => Some(p as u8 - 1),
        VIEW_CYCLE => (1..=3)
            .map(|d| (current + d) % 3)
            .find(|&v| views.allows(v)),
        _ => None,
    }
}

/// Set Zoom Level: the percent of level `param` (1 = 25 % … 8 = 400 %).
pub fn zoom(param: u16) -> Option<u16> {
    usize::from(param)
        .checked_sub(1)
        .and_then(|i| ZOOM_LEVELS.get(i))
        .copied()
}

/// Arrange All Windows' clipboard XML values, by param from 1 (SCR-16
/// v1.3 §2.5; an unknown value is Cascade).
pub const ARRANGEMENTS: [&str; 4] = [
    "TileHorizontally",
    "TileVertically",
    "Cascade",
    "BringAllToFront",
];
/// Scroll Window's, likewise (an unknown value is ToSelection).
pub const SCROLL_OPS: [&str; 5] = ["Home", "End", "PageUp", "PageDown", "ToSelection"];

/// The XML value of option `param` among `names` (from 1): `None` for a
/// new step (param 0), `fallback` (a param) for one out of the list.
pub fn option_name(names: &[&'static str], param: u16, fallback: u16) -> Option<&'static str> {
    let i = |p: u16| usize::from(p).checked_sub(1);
    (param != 0).then(|| {
        i(param)
            .and_then(|i| names.get(i))
            .or_else(|| names.get(i(fallback)?))
            .copied()
            .unwrap_or_default()
    })
}

/// The param of XML value `v` among `names`, `fallback` when unknown.
pub fn option_param(names: &[&str], v: &str, fallback: u16) -> u16 {
    names
        .iter()
        .position(|n| *n == v)
        .map_or(fallback, |i| i as u16 + 1)
}

/// Arrange All Windows (SCR-16 v1.3 §2.5): where `n` windows go in a work
/// area `[width, height]`, newest first, as `[left, top, width, height]`.
/// Tile Horizontally: full-width strips of 1/n the height, the newest on
/// top; Tile Vertically: columns of 1/n the width, the newest on the left;
/// anything else Cascade: one size for all, each 26 px down and right of
/// the one behind, the newest in front and furthest down. Bring All to
/// Front moves nothing (empty).
pub fn arrange(how: u16, n: usize, [w, h]: [f64; 2]) -> Vec<[f64; 4]> {
    use crate::scripts::{ARRANGE_TILE_H, ARRANGE_TILE_V, ARRANGE_TO_FRONT};
    if how == ARRANGE_TO_FRONT {
        return Vec::new();
    }
    let k = n.max(1) as f64;
    // ponytail: 4 678 × 950 in a 5 120 × 1 392 work area, taken as a
    // ratio of each side (it is also the area less 442 px both ways; one
    // measure cannot tell which). Measure another work area to know.
    let cascade = [(w * 4678.0 / 5120.0).floor(), (h * 950.0 / 1392.0).floor()];
    (0..n)
        .map(|i| {
            let f = i as f64;
            match how {
                ARRANGE_TILE_H => {
                    let s = (h / k).floor();
                    [0.0, f * s, w, s]
                }
                ARRANGE_TILE_V => {
                    let s = (w / k).floor();
                    [f * s, 0.0, s, h]
                }
                _ => {
                    let o = 26.0 * (k - 1.0 - f);
                    [o, o, cascade[0], cascade[1]]
                }
            }
        })
        .collect()
}

/// Scroll Window (SCR-16 v1.3 §2.5): the new vertical offset from
/// `offset` in content `content` high seen through a window `page` high.
/// Home the top, End the bottom, Page Up / Down one window height; `None`
/// for To Selection (🔸) and an unknown option.
pub fn scroll(op: u16, offset: f64, page: f64, content: f64) -> Option<f64> {
    use crate::scripts::{SCROLL_END, SCROLL_HOME, SCROLL_PAGE_DOWN, SCROLL_PAGE_UP};
    let end = (content - page).max(0.0);
    let to = match op {
        SCROLL_HOME => 0.0,
        SCROLL_END => end,
        SCROLL_PAGE_UP => offset - page,
        SCROLL_PAGE_DOWN => offset + page,
        _ => return None,
    };
    Some(to.clamp(0.0, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SCR-16 v1.3 §2.5: three windows in 5 120 × 1 392.
    #[test]
    fn arrange_three_windows() {
        use crate::scripts::*;
        let a = |how| arrange(how, 3, [5120.0, 1392.0]);
        assert_eq!(
            a(ARRANGE_TILE_H),
            [
                [0.0, 0.0, 5120.0, 464.0],
                [0.0, 464.0, 5120.0, 464.0],
                [0.0, 928.0, 5120.0, 464.0]
            ]
        );
        assert_eq!(
            a(ARRANGE_TILE_V),
            [
                [0.0, 0.0, 1706.0, 1392.0],
                [1706.0, 0.0, 1706.0, 1392.0],
                [3412.0, 0.0, 1706.0, 1392.0]
            ]
        );
        assert_eq!(
            a(ARRANGE_CASCADE),
            [
                [52.0, 52.0, 4678.0, 950.0],
                [26.0, 26.0, 4678.0, 950.0],
                [0.0, 0.0, 4678.0, 950.0]
            ]
        );
        assert!(a(ARRANGE_TO_FRONT).is_empty());
        assert_eq!(a(0), a(ARRANGE_CASCADE));
    }

    #[test]
    fn scroll_offsets() {
        use crate::scripts::*;
        let s = |op, o| scroll(op, o, 400.0, 1500.0);
        assert_eq!(s(SCROLL_HOME, 700.0), Some(0.0));
        assert_eq!(s(SCROLL_END, 0.0), Some(1100.0));
        assert_eq!(s(SCROLL_PAGE_DOWN, 0.0), Some(400.0));
        assert_eq!(s(SCROLL_PAGE_DOWN, 900.0), Some(1100.0));
        assert_eq!(s(SCROLL_PAGE_UP, 500.0), Some(100.0));
        assert_eq!(s(SCROLL_PAGE_UP, 100.0), Some(0.0));
        assert_eq!(s(SCROLL_TO_SELECTION, 100.0), None);
        assert_eq!(scroll(SCROLL_END, 0.0, 400.0, 100.0), Some(0.0));
    }

    #[test]
    fn option_names() {
        assert_eq!(option_name(&ARRANGEMENTS, 0, 3), None);
        assert_eq!(option_name(&ARRANGEMENTS, 2, 3), Some("TileVertically"));
        assert_eq!(option_name(&ARRANGEMENTS, 9, 3), Some("Cascade"));
        assert_eq!(option_param(&ARRANGEMENTS, "Bogus", 3), 3);
        assert_eq!(option_param(&SCROLL_OPS, "PageUp", 5), 3);
        assert_eq!(option_param(&SCROLL_OPS, "?", 5), 5);
    }

    /// SCR-16 v1.1 W10: windows `Abc` and `w` (front last).
    #[test]
    fn window_names_ignore_case() {
        let names = ["w", "Abc"];
        assert_eq!(target(&names, Some("W")), Ok(0));
        assert_eq!(target(&names, Some("abc")), Ok(1));
        assert_eq!(target(&names, Some("ABC ")), Err(112));
        assert_eq!(target(&names, Some("Ab")), Err(112));
        assert_eq!(target(&names, None), Ok(1));
    }

    #[test]
    fn new_windows_and_fit() {
        assert_eq!(new_window_name("nav", &["nav"], "nav"), "nav - 2");
        let two = ["nav", "nav - 2"];
        assert_eq!(new_window_name("nav - 2", &two, "nav"), "nav - 3");
        // `nav` was closed; then `nav - 2`, with `nav - 3` open.
        assert_eq!(new_window_name("nav - 2", &two[1..], "nav"), "nav - 3");
        let kept = ["nav", "nav - 3"];
        assert_eq!(new_window_name("nav", &kept, "nav"), "nav - 4");
        // A name's own number or words stay.
        let named = ["Orders - 2026"];
        assert_eq!(
            new_window_name("Orders - 2026", &named, "nav"),
            "Orders - 2026 - 2"
        );
        assert_eq!(resize_to_fit([984, 1400, 5, 7], None), [984, 1400, 0, 0]);
        assert_eq!(
            resize_to_fit([1, 2, 5, 7], Some((300, 400))),
            [300, 400, 0, 0]
        );
    }

    #[test]
    fn params() {
        // SCR-16 §3: Show Text Ruler; then Toggle.
        assert!(show_hide(false, SHOW));
        assert!(!show_hide(true, TOGGLE));
        assert!(show_hide(true, 0));
        // Set Zoom Level 150, 400, 25.
        assert_eq!([5, 8, 1].map(zoom), [Some(150), Some(400), Some(25)]);
        assert_eq!(zoom(0), None);
        // View As List, Table, Form; Cycle skips what is not allowed.
        let all = Views::decode(0);
        assert_eq!(
            [2, 3, 1].map(|p| view_as(p, all, 0)),
            [Some(1), Some(2), Some(0)]
        );
        assert_eq!(view_as(VIEW_CYCLE, all, 2), Some(0));
        // Windows: by name (front-most), the front one, 112.
        let w = ["nav", "W2", "nav"];
        assert_eq!(target(&w, None), Ok(2));
        assert_eq!(target(&w, Some("W2")), Ok(1));
        assert_eq!(target(&w, Some("w2")), Ok(1));
        let g = place([300, 400, 0, 0], [Some(10), None, Some(-5), None]);
        assert_eq!(g, [MIN_HEIGHT, 400, -5, 0]);
        assert!(dialog_commits(&[true, false], 1));
        assert!(!dialog_commits(&[true, false], 2));
        assert!(!dialog_commits(&[true], 0));
    }
}
