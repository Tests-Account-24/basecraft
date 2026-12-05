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
/// `nav - 2`): the front window's name, less a ` - …` suffix, then ` - `
/// and the number of windows it makes (`open` + 1).
pub fn new_window_name(front: &str, open: usize) -> String {
    let base = front.rsplit_once(" - ").map_or(front, |b| b.0);
    format!("{base} - {}", open + 1)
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(new_window_name("nav", 1), "nav - 2");
        assert_eq!(new_window_name("nav - 2", 2), "nav - 3");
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
        assert_eq!(target(&w, Some("w2")), Err(112));
        let g = place([300, 400, 0, 0], [Some(10), None, Some(-5), None]);
        assert_eq!(g, [MIN_HEIGHT, 400, -5, 0]);
        assert!(dialog_commits(&[true, false], 1));
        assert!(!dialog_commits(&[true, false], 2));
        assert!(!dialog_commits(&[true], 0));
    }
}
