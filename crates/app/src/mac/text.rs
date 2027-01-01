//! Text that macOS gives a field by itself, not for a key press: an emoji
//! from its picker, or dictated words. winit 0.30 drops that text, and says
//! that there is no place to type, so dictation does not start.
//!
//! AppKit speaks to winit's view. Three methods of that view come through
//! here first, and go on to winit's own; a view with other methods or types
//! stays as it is. `tests/mac_text.rs` fails when a new winit has such a
//! view. All of this can go once egui uses a winit that has
//! <https://github.com/rust-windowing/winit/pull/4749>.

use eframe::egui;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::sel;
use objc2_app_kit::{NSEvent, NSEventModifierFlags as Held};
use objc2_foundation::{
    NSDictionary, NSNotFound, NSNumber, NSRange, NSString, NSUserDefaults, ns_string,
};
use std::cell::Cell;
use std::mem::transmute;
use std::sync::OnceLock;

/// `keyDown:` as Rust calls it.
type KeyDown = extern "C-unwind" fn(&AnyObject, Sel, &NSEvent);
/// `insertText:replacementRange:`.
type Insert = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, NSRange);
/// `setMarkedText:selectedRange:replacementRange:`.
type Mark = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, NSRange, NSRange);
/// `selectedRange` and `markedRange`.
type Range = extern "C-unwind" fn(&AnyObject, Sel) -> NSRange;

/// winit's own methods.
struct Winits {
    key_down: KeyDown,
    insert: Insert,
    selected: Range,
    mark: Mark,
    marked: Range,
}

static WINITS: OnceLock<Winits> = OnceLock::new();

thread_local! {
    /// A key press is on its way through winit's view.
    static PRESSED: Cell<bool> = const { Cell::new(false) };
    /// The window in front has a place to type, as of its last frame.
    static TYPING: Cell<bool> = const { Cell::new(false) };
}

/// Puts the functions below in front of winit's, once there is a window.
/// False if its view is not the one they were written for.
pub(crate) fn watch(ctx: &egui::Context) -> bool {
    if WINITS.get().is_some() {
        return true;
    }
    let Some(view) = AnyClass::get(c"WinitView") else {
        return false;
    };
    // Its own ones: what it takes from NSView is every view's.
    let own = view.instance_methods();
    let find = |name| own.iter().find(|m| m.name() == name);
    let (Some(key_down_), Some(insert_), Some(selected_), Some(mark), Some(marked)) = (
        find(sel!(keyDown:)),
        find(sel!(insertText:replacementRange:)),
        find(sel!(selectedRange)),
        find(sel!(setMarkedText:selectedRange:replacementRange:)),
        find(sel!(markedRange)),
    ) else {
        return false;
    };
    let as_known = [
        view.verify_sel::<(&NSEvent,), ()>(key_down_.name()),
        view.verify_sel::<(&AnyObject, NSRange), ()>(insert_.name()),
        view.verify_sel::<(), NSRange>(selected_.name()),
        view.verify_sel::<(&AnyObject, NSRange, NSRange), ()>(mark.name()),
        view.verify_sel::<(), NSRange>(marked.name()),
    ];
    if as_known.iter().any(Result::is_err) {
        return false;
    }
    // SAFETY: `verify_sel` has just compared the types of each method with
    // those of its function here, and AppKit calls them on the main thread,
    // as before. winit's own ones stay in the program, and are known here
    // before the first call.
    unsafe {
        WINITS.get_or_init(|| Winits {
            key_down: transmute::<Imp, KeyDown>(key_down_.implementation()),
            insert: transmute::<Imp, Insert>(insert_.implementation()),
            selected: transmute::<Imp, Range>(selected_.implementation()),
            mark: transmute::<Imp, Mark>(mark.implementation()),
            marked: transmute::<Imp, Range>(marked.implementation()),
        });
        key_down_.set_implementation(transmute::<KeyDown, Imp>(key_down));
        insert_.set_implementation(transmute::<Insert, Imp>(insert));
        selected_.set_implementation(transmute::<Range, Imp>(selected));
    }
    ctx.add_plugin(Typing);
    // With a place to type, a held key opens macOS's menu of accents, whose
    // letter would come after the held one: "eé". Without that menu the key
    // repeats, as it does now.
    let menu = ns_string!("ApplePressAndHoldEnabled");
    let off =
        NSDictionary::<NSString, AnyObject>::from_slices(&[menu], &[&NSNumber::new_bool(false)]);
    // SAFETY: a dictionary of settings by name, as the method asks for.
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&off) };
    true
}

/// Whether `key` opens macOS's emoji picker, as in every app: ⌃⌘Space, or E
/// with the globe key ([`globe_e`]).
pub(crate) fn opens_picker(key: &NSEvent) -> bool {
    let picker = held(key) == Held::Control | Held::Command;
    picker && typed(key, " ") || globe_e(key)
}

/// Whether `key` is E with the globe key, which is Fn.
pub(crate) fn globe_e(key: &NSEvent) -> bool {
    held(key) == Held::Function && typed(key, "e")
}

/// The keys held with `key`, whatever Caps Lock is.
fn held(key: &NSEvent) -> Held {
    let keys = Held::Shift | Held::Control | Held::Option | Held::Command | Held::Function;
    key.modifierFlags() & keys
}

/// Whether `key` writes `letter`, whatever is held with it.
fn typed(key: &NSEvent, letter: &str) -> bool {
    let typed = key.charactersIgnoringModifiers();
    typed.is_some_and(|c| c.to_string().eq_ignore_ascii_case(letter))
}

/// Notes at the end of each frame whether there is a place to type.
struct Typing;

impl egui::Plugin for Typing {
    fn debug_name(&self) -> &'static str {
        "mac_text"
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        if ui.input(|i| i.focused) {
            TYPING.set(ui.output(|o| o.ime.is_some()));
        }
    }
}

extern "C-unwind" fn key_down(view: &AnyObject, name: Sel, event: &NSEvent) {
    let Some(winits) = WINITS.get() else { return };
    let before = PRESSED.replace(true);
    (winits.key_down)(view, name, event);
    PRESSED.set(before);
}

extern "C-unwind" fn insert(view: &AnyObject, name: Sel, text: &AnyObject, at: NSRange) {
    let Some(winits) = WINITS.get() else { return };
    if PRESSED.get() || !TYPING.get() {
        return (winits.insert)(view, name, text, at);
    }
    // winit passes on only what ends a composition, and then takes the next
    // key press for a part of it. So the text is composed, and after its end
    // the composition is emptied, which lets that key press through.
    let compose = |text: &AnyObject| {
        let name = sel!(setMarkedText:selectedRange:replacementRange:);
        (winits.mark)(view, name, text, NSRange::new(0, 0), nowhere());
    };
    compose(text);
    (winits.insert)(view, name, text, at);
    compose(&NSString::new());
}

extern "C-unwind" fn selected(view: &AnyObject, name: Sel) -> NSRange {
    let Some(winits) = WINITS.get() else {
        return nowhere();
    };
    if !TYPING.get() {
        return (winits.selected)(view, name);
    }
    // A cursor, after what is being composed.
    NSRange::new((winits.marked)(view, sel!(markedRange)).length, 0)
}

fn nowhere() -> NSRange {
    NSRange::new(NSNotFound as usize, 0)
}
