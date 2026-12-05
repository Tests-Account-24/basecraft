//! The storage-independent rules of the window steps (SCR-16 §2, LAY-07
//! §2.3): what Show/Hide Toolbars, Menubar and Text Ruler, View As and
//! Set Zoom Level make of their parameter. The windows are the host's.

use crate::layouts::Views;
use crate::scripts::{HIDE, SHOW, TOGGLE, VIEW_CYCLE, ZOOM_LEVELS};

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
    }
}
