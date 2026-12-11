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
//! - New Window's style is the SCR-16 v1.2 §2.4 style value, part `0000`
//!   key `03` ([`style_of`]); a step without one is Document;
//! - a new window copies its parent's bars, formatting-bar permission and
//!   menu set (the Document dialog: « the same options as the active
//!   window »); it is visible and was never previewed;
//! - the frame amounts are the spec's measurements on Windows 11 (§2.2):
//!   a Document-like frame takes 33 px of width and 56 of height, the menu
//!   bar 20, the toolbar 84 from 700 px wide and 103 below (179 − 20 − 56
//!   at 400 wide), the preview toolbar 17 less (357 vs 340); a Card frame
//!   17 × 17 with no bars;
//! - Adjust Window options (SCR-16 v1.1): 1 Resize to Fit, 2 Maximize,
//!   3 Minimize, 4 Restore, 5 Hide; 🔸 their effect: every option but
//!   Hide shows the window again;
//! - Install Menu Set always installs the standard set (custom sets are
//!   SCH-08; the step's set reference was not read).

/// `Get ( WindowStyle )` values (§2.1).
pub const STYLE_DOCUMENT: u8 = 0;
pub const STYLE_FLOATING: u8 = 1;
pub const STYLE_DIALOG: u8 = 2;
pub const STYLE_CARD: u8 = 3;

pub use crate::scripts::ADJUST_HIDE;

/// SCR-16 v1.2 §2.4: the bits of New Window's style value.
pub mod bits {
    pub const DOCUMENT: u32 = 0x0000_0002;
    pub const FLOATING: u32 = 0x0000_0100;
    pub const DIALOG: u32 = 0x0000_0004;
    pub const CARD: u32 = 0x0000_0010;
    pub const RESIZE: u32 = 0x0000_0200;
    pub const MENU_BAR: u32 = 0x0000_0400;
    pub const CLOSE: u32 = 0x0001_0000;
    pub const MINIMIZE: u32 = 0x0002_0000;
    pub const MAXIMIZE: u32 = 0x0004_0000;
    pub const DIM: u32 = 0x0010_0000;
    pub const TOOLBARS: u32 = 0x0020_0000;
    /// Set in every value the dialog wrote (🔸 meaning, kept as seen).
    pub const WRITTEN: u32 = 0x4000_0000;
    /// Every style but Document; Document once Close, Resize, Minimize or
    /// Maximize was changed (🔸 meaning, kept as seen).
    pub const OWN: u32 = 0x8000_0000;
}

/// The value the dialog writes on choosing each style (§2.4), by
/// `Get ( WindowStyle )`.
pub const DEFAULTS: [u32; 4] = [0x4027_0602, 0xC027_0700, 0xC025_0604, 0xC011_0010];

/// SCR-16 v1.4 §2.4.1: the `Styles` the clipboard XML shows for a Go to
/// Related Record step whose style was never set (no part `0000` key
/// `03`); a Document style.
pub const UNSET: u32 = 0x0037_0602;

/// `Get ( WindowStyle )` of style value `v`.
pub fn style_of(v: u32) -> u8 {
    if v & bits::CARD != 0 {
        STYLE_CARD
    } else if v & bits::DIALOG != 0 {
        STYLE_DIALOG
    } else if v & bits::FLOATING != 0 {
        STYLE_FLOATING
    } else {
        STYLE_DOCUMENT
    }
}

/// Whether the dialog lets option `bit` change in `style` (§2.4 table).
pub fn option_enabled(style: u8, bit: u32) -> bool {
    match style {
        STYLE_CARD => matches!(bit, bits::CLOSE | bits::DIM),
        STYLE_DIALOG => !matches!(bit, bits::MINIMIZE | bits::DIM),
        _ => bit != bits::DIM,
    }
}

/// `v` with option `bit` on or off, as the dialog writes it.
pub fn set_option(v: u32, bit: u32, on: bool) -> u32 {
    let v = if on { v | bit } else { v & !bit };
    let frame = bits::CLOSE | bits::RESIZE | bits::MINIMIZE | bits::MAXIMIZE;
    if bit & frame != 0 { v | bits::OWN } else { v }
}

/// New Window's part `0000` key `03` for `style`: its default value.
pub fn style_bytes(style: u8) -> Vec<u8> {
    DEFAULTS[usize::from(style.min(STYLE_CARD))]
        .to_be_bytes()
        .to_vec()
}

/// The style value in part `0000` key `03` bytes `b`: 4 bytes
/// big-endian, Document's default otherwise.
pub fn value_of(b: Option<&[u8]>) -> u32 {
    b.and_then(|b| <[u8; 4]>::try_from(b).ok())
        .map_or(DEFAULTS[0], u32::from_be_bytes)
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

/// The style a New Window step asks for ([`style_of`] its value).
pub fn step_style(step: &crate::scripts::Step) -> u8 {
    style_of(value_of(step.parts.get(&0).and_then(|p| p.k03.as_deref())))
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
