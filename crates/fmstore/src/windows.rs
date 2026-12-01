//! CAL-32 v1.0: what a window keeps beyond SCR-16's name, position, size
//! and zoom ([`crate::runtime::Window`]): its style, UUID, visibility, bars,
//! formatting-bar permission, menu set and the highest preview page
//! reached, and the content area derived from them.
//!
//! The window stack itself is the runtime's (front last): a new window
//! comes in front, closing one makes the one below current again, a
//! hidden window stays current, the first window has the file's name.
//!
//! Choices (🔸):
//! - New Window's style is byte 0 of part `0000` key `03` (Document's
//!   `00370602` starts with `00`); the other bytes are kept as Document's;
//! - a new window copies its parent's bars, formatting-bar permission and
//!   menu set (the Document dialog: « the same options as the active
//!   window »); it is visible and was never previewed;
//! - the frame amounts are the spec's measurements on Windows 11 (§2.2):
//!   a Document-like frame takes 33 px of width and 56 of height, the menu
//!   bar 20, the toolbar 84 from 700 px wide and 103 below (179 − 20 − 56
//!   at 400 wide), the preview toolbar 17 less (357 vs 340); a Card frame
//!   17 × 17 with no bars;
//! - Adjust Window options by the dialog's order: 1 Resize to Fit, 2 Hide,
//!   3 Maximize, 4 Minimize, 5 Restore; every option but Hide shows the
//!   window again;
//! - Install Menu Set always installs the standard set (custom sets are
//!   SCH-08; the step's set reference was not read).

/// `Get ( WindowStyle )` values (§2.1).
pub const STYLE_DOCUMENT: u8 = 0;
pub const STYLE_FLOATING: u8 = 1;
pub const STYLE_DIALOG: u8 = 2;
pub const STYLE_CARD: u8 = 3;

/// Adjust Window « Masquer » (🔸 by the dialog order).
pub const ADJUST_HIDE: u16 = 2;

/// New Window's part `0000` key `03` for `style` (🔸 byte 0).
pub fn style_bytes(style: u8) -> Vec<u8> {
    let mut b = crate::scripts::DOCUMENT_STYLE.to_vec();
    b[0] = style;
    b
}

/// New Window [`name`; `g`; `style`]: [`crate::scripts::new_window_with`]
/// with [`style_bytes`].
pub fn new_window_styled(
    name: Option<crate::scripts::Calc>,
    g: crate::scripts::Geometry,
    style: u8,
) -> crate::scripts::Step {
    let mut s = crate::scripts::new_window_with(name, g);
    s.parts.entry(0).or_default().k03 = Some(style_bytes(style));
    s
}

/// The style a New Window step asks for: byte 0 of part `0000` key `03`,
/// Document without it or out of range.
pub fn step_style(step: &crate::scripts::Step) -> u8 {
    step.parts
        .get(&0)
        .and_then(|p| p.k03.as_ref())
        .and_then(|b| b.first().copied())
        .filter(|&s| s <= STYLE_CARD)
        .unwrap_or(STYLE_DOCUMENT)
}

/// A window's CAL-32 state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chrome {
    /// `Get ( WindowStyle )`.
    pub style: u8,
    /// `Get ( WindowUUID )`: 32 upper-case hex digits, fixed for the
    /// window's life.
    pub uuid: String,
    /// `Get ( WindowVisible )`.
    pub visible: bool,
    /// Show/Hide Toolbars.
    pub toolbar: bool,
    /// Show/Hide Menubar.
    pub menubar: bool,
    /// Allow Formatting Bar.
    pub formatting_bar: bool,
    /// `Get ( CustomMenuSetName )`: empty for the standard set.
    pub menu_set: String,
    /// The highest preview page reached, 0 if never previewed.
    pub max_page: usize,
}

impl Default for Chrome {
    fn default() -> Self {
        Self {
            style: STYLE_DOCUMENT,
            uuid: new_uuid(),
            visible: true,
            toolbar: true,
            menubar: true,
            formatting_bar: true,
            menu_set: String::new(),
            max_page: 0,
        }
    }
}

/// A new window UUID.
fn new_uuid() -> String {
    crate::tables::new_uid()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect()
}

impl Chrome {
    /// A new window's state with `style`, from its parent's (module notes).
    pub fn child(&self, style: u8) -> Self {
        Self {
            style,
            toolbar: self.toolbar,
            menubar: self.menubar,
            formatting_bar: self.formatting_bar,
            menu_set: self.menu_set.clone(),
            ..Self::default()
        }
    }

    /// `Get ( StatusAreaState )`: 3 in a Card, else 1 / 0 (🔸 2, shown
    /// and locked, is not modelled).
    pub fn status_area_state(&self) -> u8 {
        if self.style == STYLE_CARD {
            3
        } else {
            u8::from(self.toolbar)
        }
    }

    /// `Get ( MenubarState )`: 0 in a Card.
    pub fn menubar_state(&self) -> u8 {
        u8::from(self.style != STYLE_CARD && self.menubar)
    }

    /// `Get ( WindowContentHeight )`, `Get ( WindowContentWidth )` of a
    /// `height` × `width` window (module notes).
    pub fn content_size(&self, height: i32, width: i32, preview: bool) -> (i32, i32) {
        if self.style == STYLE_CARD {
            return (height - 17, width - 17);
        }
        let mut h = height - 56;
        if self.menubar {
            h -= 20;
        }
        if self.toolbar {
            h -= if width >= 700 { 84 } else { 103 };
            if preview {
                h += 17;
            }
        }
        (h, width - 33)
    }

    /// `Get ( PageNumber )` outside preview: the highest page reached + 1,
    /// 0 if never previewed.
    pub fn page_after_preview(&self) -> usize {
        if self.max_page == 0 {
            0
        } else {
            self.max_page + 1
        }
    }

    /// Adjust Window `option`: Hide hides, the others show (module notes).
    pub fn adjust(&mut self, option: u16) {
        self.visible = option != ADJUST_HIDE;
    }
}

impl crate::runtime::Window {
    /// `Get ( WindowContentHeight )`, `Get ( WindowContentWidth )`.
    pub fn content_size(&self) -> (i32, i32) {
        self.chrome
            .content_size(self.height, self.width, self.preview.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_and_states() {
        let mut c = Chrome::default();
        assert_eq!(c.uuid.len(), 32);
        assert_eq!(c.content_size(500, 700, false), (340, 667));
        assert_eq!(c.content_size(500, 700, true), (357, 667));
        assert_eq!(c.content_size(300, 400, false), (121, 367));
        c.toolbar = false;
        assert_eq!(c.content_size(500, 700, false), (424, 667));
        c.toolbar = true;
        c.menubar = false;
        assert_eq!(c.content_size(500, 700, false), (360, 667));
        let card = c.child(STYLE_CARD);
        assert_eq!(card.content_size(300, 400, false), (283, 383));
        assert_eq!((card.status_area_state(), card.menubar_state()), (3, 0));
        assert_ne!(card.uuid, c.uuid);
    }
}
