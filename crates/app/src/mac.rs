//! What macOS asks an app and winit 0.30 does not pass on: to quit (⌘Q, the
//! app's menu, the Dock, a log-out) and to open files (a double click or
//! Open With in the Finder, a file dropped on the Dock's icon).
//!
//! AppKit asks the application's delegate, which is winit's own and has no
//! answer: the app ends without its window's close request, and opens
//! nothing. The missing methods are added to that delegate's class, just
//! before the app has launched: a file that starts BaseCraft comes before
//! its first window.
//!
//! And the menus, in the Mac's menu bar ([`menus`]), its spelling checker
//! ([`Spelling`]) and its print dialog ([`print`]), where the pointer is
//! while another app drags a file here ([`pointer`]), which of its two Enter
//! keys was pressed ([`keypad_enter`]), the text it gives a field without any
//! key ([`text`]), and the photos that only it can read ([`photo`]).

mod text;

use crate::menus::{Act, Menu, Node};

use block2::RcBlock;
use eframe::egui::{self, ViewportCommand, ViewportId};
use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Imp, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationTerminateReply as Reply,
    NSApplicationWillFinishLaunchingNotification, NSControlStateValueOn, NSEvent, NSEventMask,
    NSEventModifierFlags as Held, NSMenu, NSMenuDelegate, NSMenuItem, NSScreen, NSSpellChecker,
};
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSRange, NSString, NSURL};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::NonNull;

/// What the delegate needs to know of the app, and the app of it.
#[derive(Default)]
struct Known {
    /// Files to open, asked for since the last frame.
    files: Vec<PathBuf>,
    /// The app's, once it runs.
    ctx: Option<egui::Context>,
    /// What the tests' print dialog answers.
    printed: Option<bool>,
    /// Something is not saved yet.
    unsaved: bool,
    /// The Enter key last pressed was the keypad's.
    keypad: bool,
    /// The window in front and its menus, as of its last frame.
    front: Option<ViewportId>,
    bar: Vec<Menu>,
    /// What the items of each menu do, since it was last opened.
    acts: Vec<Vec<Act>>,
    /// The item picked since that window's last frame.
    picked: Option<Act>,
}

thread_local! {
    static KNOWN: RefCell<Known> = RefCell::default();
}

/// The app runs.
pub(crate) fn started(ctx: &egui::Context) {
    KNOWN.with_borrow_mut(|k| k.ctx = Some(ctx.clone()));
    watch_keys();
    text::watch(ctx);
    // Each photo's pixels go at once: a folder of them comes in one go.
    engine::set_previews(|data| objc2::rc::autoreleasepool(|_| photo(data)));
}

/// An upright JPEG in sRGB of the HEIC or TIFF `data`, which every system
/// can draw. `None`: macOS cannot read it either.
fn photo(data: &[u8]) -> Option<Vec<u8>> {
    use objc2_app_kit::{
        NSBitmapImageFileType, NSBitmapImageRep, NSColorRenderingIntent, NSColorSpace,
    };
    use objc2_foundation::{NSData, NSDictionary};
    let photo = NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(data))?;
    // An iPhone's colors are Display P3's, which look dull where no one reads
    // the profile that says so, as in BaseCraft.
    let photo = photo.bitmapImageRepByConvertingToColorSpace_renderingIntent(
        &NSColorSpace::sRGBColorSpace(),
        NSColorRenderingIntent::Default,
    )?;
    // SAFETY: there are no options, so none of them has a wrong type.
    let jpeg = unsafe {
        photo.representationUsingType_properties(NSBitmapImageFileType::JPEG, &NSDictionary::new())
    };
    Some(jpeg?.to_vec())
}

/// Whether the Enter key last pressed was the keypad's; Fn and Return are
/// that key on a keyboard without a keypad. winit tells it from Return, but
/// egui passes both on as Enter.
pub(crate) fn keypad_enter() -> bool {
    KNOWN.with_borrow(|k| k.keypad)
}

/// As if the keypad's Enter, or Return, were the one pressed next.
#[cfg(test)]
pub(crate) fn enter_is_keypads(yes: bool) {
    KNOWN.with_borrow_mut(|k| k.keypad = yes);
}

/// Has AppKit show each key pressed in the app here first, for
/// [`keypad_enter`]; the app then gets it as before. A real press of the
/// globe key and E comes no further than the field, which would write an e:
/// it opens the emoji picker here.
fn watch_keys() {
    // `kVK_Return` and `kVK_ANSI_KeypadEnter`.
    const RETURN: u16 = 0x24;
    const KEYPAD: u16 = 0x4C;
    let seen = RcBlock::new(|event: NonNull<NSEvent>| {
        // SAFETY: AppKit lends the block a valid event while it runs.
        let pressed = unsafe { event.as_ref() };
        let key = pressed.keyCode();
        if matches!(key, RETURN | KEYPAD) {
            KNOWN.with_borrow_mut(|k| k.keypad = key == KEYPAD);
        }
        if text::globe_e(pressed)
            && let Some(mtm) = MainThreadMarker::new()
        {
            if !pressed.isARepeat() {
                open_picker(mtm);
            }
            return std::ptr::null_mut();
        }
        event.as_ptr()
    });
    // SAFETY: the block returns the valid event it was given, or nothing for
    // one that goes no further.
    unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &seen) };
}

/// Whether something is not saved yet, at the end of a frame.
pub(crate) fn unsaved(yes: bool) {
    KNOWN.with_borrow_mut(|k| k.unsaved = yes);
}

// Where the class `PDFDocument` is.
#[link(name = "PDFKit", kind = "framework")]
unsafe extern "C" {}

/// Shows the Mac's own print dialog for the pages of `pdf`, on paper of their
/// size, for a job named `title`. True once the job is done, in print or as
/// the PDF that the dialog can save; false if it was canceled, or failed, as
/// macOS then says. `None`: there is no dialog.
///
/// The app waits in here until the dialog has gone, as it does for the Mac's
/// file dialogs: winit allows that, and keeps what happens meanwhile for later.
pub(crate) fn print(pdf: &[u8], title: &str) -> Option<bool> {
    use objc2::{class, msg_send, rc::Allocated};
    use objc2_app_kit::{NSPrintInfo, NSPrintOperation};
    use objc2_foundation::{NSCopying, NSData, NSRect};
    /// `kPDFDisplayBoxMediaBox`: the whole page.
    const PAGE: isize = 0;
    /// `kPDFPrintPageScaleNone`: at 100 %.
    const FULL_SIZE: isize = 0;
    if cfg!(test) {
        return KNOWN.with_borrow_mut(|k| k.printed.take());
    }
    MainThreadMarker::new()?;
    let data = NSData::with_bytes(pdf);
    // The user's printer, as the system has it.
    let info = NSPrintInfo::sharedPrintInfo().copy();
    // SAFETY: the class and its methods are PDFKit's, in every macOS that
    // BaseCraft runs on, and the types are those of its headers: an object
    // that may be nil is an `Option`, NSUInteger is `usize`, and both enums
    // are NSInteger. The page asked for exists. NSPrintOperation is for the
    // main thread, which this is.
    let print = unsafe {
        let doc: Allocated<AnyObject> = msg_send![class!(PDFDocument), alloc];
        let doc: Option<Retained<AnyObject>> = msg_send![doc, initWithData: &*data];
        let doc = doc?;
        let pages: usize = msg_send![&*doc, pageCount];
        if pages == 0 {
            return None;
        }
        let first: Option<Retained<AnyObject>> = msg_send![&*doc, pageAtIndex: 0_usize];
        let paper: NSRect = msg_send![&*first?, boundsForBox: PAGE];
        // (Wider than high, it turns the paper too.)
        info.setPaperSize(paper.size);
        let print: Option<Retained<NSPrintOperation>> = msg_send![
            &*doc,
            printOperationForPrintInfo: &*info,
            scalingMode: FULL_SIZE,
            autoRotate: false,
        ];
        print?
    };
    print.setJobTitle(Some(&NSString::from_str(title)));
    Some(print.runOperation())
}

/// What the next print dialog answers in the tests, which show none. What was
/// set before and not asked for.
#[cfg(test)]
pub(crate) fn answer_print(answer: Option<bool>) -> Option<bool> {
    KNOWN.with_borrow_mut(|k| std::mem::replace(&mut k.printed, answer))
}

/// Where the pointer is in the window being drawn, whichever app has it.
pub(crate) fn pointer(ctx: &egui::Context) -> Option<egui::Pos2> {
    let window = ctx.input(|i| i.viewport().inner_rect)?;
    let main = NSScreen::screens(MainThreadMarker::new()?).firstObject()?;
    let at = NSEvent::mouseLocation();
    // Counted from the main screen's bottom; the window's place, from its top.
    let y = main.frame().size.height - at.y;
    let at = egui::pos2(at.x as f32, y as f32) / ctx.zoom_factor();
    Some(at - window.min.to_vec2())
}

/// The files macOS asked to open since the last call.
pub(crate) fn files() -> Vec<PathBuf> {
    KNOWN.with_borrow_mut(|k| std::mem::take(&mut k.files))
}

/// Whether the menus are in the Mac's menu bar: in the app, but not in its
/// tests, which look at the window.
pub(crate) fn has_menus() -> bool {
    KNOWN.with_borrow(|k| k.ctx.is_some())
}

/// Shows `bar`, the menus of `ctx`'s window, in the menu bar if that window
/// is in front. What was picked there since its last frame.
///
/// AppKit asks for a menu's items when it opens ([`BarMenu`]), so only a
/// change of the titles is told here.
pub(crate) fn menus(ctx: &egui::Context, bar: Vec<Menu>) -> Option<Act> {
    let here = ctx.viewport_id();
    let focused = ctx.input(|i| i.viewport().focused) == Some(true);
    let (titles, picked) = KNOWN.with_borrow_mut(|k| {
        // Another file's or a tool's window: this one's menus stay.
        if (focused || k.front.is_none()) && k.front.replace(here) != Some(here) {
            k.picked = None;
        }
        if k.front != Some(here) {
            return None;
        }
        let of = |bar: &[Menu]| bar.iter().map(|m| m.label.clone()).collect::<Vec<_>>();
        let (old, new) = (of(&k.bar), of(&bar));
        k.bar = bar;
        Some(((old != new).then_some(new), k.picked.take()))
    })?;
    if let (Some(t), Some(mtm)) = (titles, MainThreadMarker::new()) {
        set_titles(&t, mtm);
    }
    picked
}

/// The menus of the menu bar, for the tests: AppKit makes a menu's items on
/// the main thread alone.
#[cfg(test)]
pub(crate) fn see_menus<R>(see: impl FnOnce(&[Menu]) -> R) -> R {
    KNOWN.with_borrow(|k| see(&k.bar))
}

/// As if the item that does `act` were picked in the menu bar.
#[cfg(test)]
pub(crate) fn pick(act: Act) {
    KNOWN.with_borrow_mut(|k| k.picked = Some(act));
}

/// Has the menu bar show menus of these titles, after winit's one of the app.
fn set_titles(titles: &[String], mtm: MainThreadMarker) {
    let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() else {
        return;
    };
    while bar.numberOfItems() > 1 {
        bar.removeItemAtIndex(bar.numberOfItems() - 1);
    }
    for t in titles {
        let item = NSMenuItem::new(mtm);
        item.setTitle(&NSString::from_str(t));
        item.setSubmenu(Some(&BarMenu::new(t, mtm)));
        bar.addItem(&item);
    }
}

/// An item's tag: its menu's place in the bar times this, and its own place
/// among that menu's items.
const TAG: usize = 1 << 16;

/// The tag of the one item that the window does not know: the emoji picker.
const PICKER: isize = -2;

define_class!(
    /// One of the menus in the menu bar: its own delegate, and its items'
    /// target.
    // SAFETY: NSMenu may be subclassed. This class starts as one and does not
    // implement `Drop`.
    #[unsafe(super(NSMenu))]
    #[thread_kind = MainThreadOnly]
    struct BarMenu;

    // SAFETY: NSMenu does what the protocol asks.
    unsafe impl NSObjectProtocol for BarMenu {}

    // SAFETY: the method has the protocol's name and types.
    unsafe impl NSMenuDelegate for BarMenu {
        #[unsafe(method(menuNeedsUpdate:))]
        fn needs_update(&self, _: &NSMenu) {
            self.fill();
        }
    }

    // SAFETY: the first method is NSMenu's of that name, with its types. The
    // second takes its sender, as an item's action does.
    impl BarMenu {
        /// It shows the shortcuts and takes none but the emoji picker's: the
        /// others go to the window, which knows them all, and what has the
        /// keyboard there. Its items would take them once it was opened, on
        /// or off as they were then.
        #[unsafe(method(performKeyEquivalent:))]
        fn takes_key(&self, key: &NSEvent) -> bool {
            let picker = text::opens_picker(key);
            if picker {
                open_picker(self.mtm());
            }
            picker
        }

        #[unsafe(method(pick:))]
        fn pick(&self, item: &NSMenuItem) {
            if item.tag() == PICKER {
                return open_picker(self.mtm());
            }
            KNOWN.with_borrow_mut(|k| {
                let tag = usize::try_from(item.tag()).unwrap_or(usize::MAX);
                let acts = k.acts.get(tag / TAG);
                k.picked = acts.and_then(|a| a.get(tag % TAG)).cloned();
                if let (Some(ctx), Some(window)) = (&k.ctx, k.front) {
                    ctx.request_repaint();
                    // It may be in the Dock, where nothing would happen.
                    ctx.send_viewport_cmd_to(window, ViewportCommand::Minimized(false));
                }
            });
        }
    }
);

/// macOS's own emoji picker.
fn open_picker(mtm: MainThreadMarker) {
    NSApplication::sharedApplication(mtm).orderFrontCharacterPalette(None);
}

impl BarMenu {
    fn new(title: &str, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        let title = NSString::from_str(title);
        // SAFETY: it is NSMenu's initializer, and takes a title.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithTitle: &*title] };
        this.setAutoenablesItems(false);
        this.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        this
    }

    /// Its items, as of the last frame.
    fn fill(&self) {
        let bar = NSApplication::sharedApplication(self.mtm()).mainMenu();
        let place = bar.map_or(-1, |b| b.indexOfItemWithSubmenu(Some(self)));
        // The first menu is the app's own.
        let Ok(n) = usize::try_from(place - 1) else {
            return;
        };
        let of_menu = |k: &mut Known| Some(std::mem::take(&mut k.bar.get_mut(n)?.items));
        let Some(nodes) = KNOWN.with_borrow_mut(of_menu) else {
            return;
        };
        let mut acts = Vec::new();
        self.removeAllItems();
        self.add(self, &nodes, n * TAG, &mut acts, (&mut false, &mut false));
        if acts.iter().any(|a| matches!(a, Act::Paste)) {
            self.add_picker();
        }
        KNOWN.with_borrow_mut(|k| {
            k.bar[n].items = nodes;
            k.acts.resize_with(k.acts.len().max(n + 1), Vec::new);
            k.acts[n] = acts;
        });
    }

    /// Adds `nodes` to `menu`, with separators where [`crate::menus`] draws
    /// them: `gap`, one is due; `any`, an item is before it.
    fn add(
        &self,
        menu: &NSMenu,
        nodes: &[Node],
        tag: usize,
        acts: &mut Vec<Act>,
        (gap, any): (&mut bool, &mut bool),
    ) {
        for n in nodes {
            let item = match n {
                Node::Sep => {
                    *gap = *any;
                    continue;
                }
                Node::Dyn(v) => {
                    self.add(menu, v, tag, acts, (&mut *gap, &mut *any));
                    continue;
                }
                // The text colours' swatches: *Other Color…* is under them.
                Node::Item(i) if i.label.is_empty() => continue,
                // The app's own menu has *Quit*.
                Node::Item(i) if matches!(i.act, Act::Exit) => continue,
                Node::Item(i) => {
                    let item = self.item(&i.label, i.on);
                    let (key, held) = key_equivalent(&i.keys);
                    item.setKeyEquivalent(&NSString::from_str(&key));
                    item.setKeyEquivalentModifierMask(held);
                    if i.checked {
                        item.setState(NSControlStateValueOn);
                    }
                    self.aim(&item, isize::try_from(tag + acts.len()).unwrap_or(-1));
                    acts.push(i.act.clone());
                    item
                }
                Node::Sub { label, on, items } => {
                    let item = self.item(label, *on);
                    let sub = NSMenu::initWithTitle(self.mtm().alloc(), &NSString::from_str(label));
                    sub.setAutoenablesItems(false);
                    self.add(&sub, items, tag, acts, (&mut false, &mut false));
                    item.setSubmenu(Some(&sub));
                    item
                }
            };
            if std::mem::take(gap) {
                menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
            }
            *any = true;
            menu.addItem(&item);
        }
    }

    /// *Edit*: the emoji picker, last, where every Mac app has it. macOS adds
    /// it to a menu that is named so, and [`Self::fill`] takes it out again.
    fn add_picker(&self) {
        let label = if crate::i18n::french() {
            "Emoji et symboles"
        } else {
            "Emoji & Symbols"
        };
        let item = self.item(label, true);
        item.setKeyEquivalent(&NSString::from_str(" "));
        item.setKeyEquivalentModifierMask(Held::Control | Held::Command);
        self.aim(&item, PICKER);
        self.addItem(&NSMenuItem::separatorItem(self.mtm()));
        self.addItem(&item);
    }

    /// Has `item` call [`Self::pick`].
    fn aim(&self, item: &NSMenuItem, tag: isize) {
        item.setTag(tag);
        // SAFETY: `pick:` is this class's, and takes the item.
        unsafe {
            item.setTarget(Some(self));
            item.setAction(Some(sel!(pick:)));
        }
    }

    /// An item, off while a dialog of the Mac's own is open, for a file or a
    /// folder: the app would only do it after that one.
    fn item(&self, label: &str, on: bool) -> Retained<NSMenuItem> {
        let dialog = NSApplication::sharedApplication(self.mtm()).modalWindow();
        let item = NSMenuItem::new(self.mtm());
        item.setTitle(&NSString::from_str(label));
        item.setEnabled(on && dialog.is_none());
        item
    }
}

/// A menu's shortcut in AppKit's terms: the key's character, and what is
/// held with it.
fn key_equivalent(keys: &str) -> (String, Held) {
    let shown = crate::menus::mac_keys(keys);
    let mut key = shown.as_str();
    let mut held = Held::empty();
    for (symbol, m) in [
        ("⌥", Held::Option),
        ("⇧", Held::Shift),
        ("⌃", Held::Control),
        ("⌘", Held::Command),
    ] {
        if let Some(rest) = key.strip_prefix(symbol) {
            key = rest;
            held |= m;
        }
    }
    let function = key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok());
    // NSUpArrowFunctionKey and the ones after it.
    let c = match key {
        "↑" => Some('\u{F700}'),
        "↓" => Some('\u{F701}'),
        "←" => Some('\u{F702}'),
        "→" => Some('\u{F703}'),
        "⌫" => Some('\u{8}'),
        "↩" => Some('\r'),
        _ => function.and_then(|n| char::from_u32(0xF703 + n)),
    };
    (c.map_or(key.to_lowercase(), String::from), held)
}

/// Has the delegate answer, from the app's launch on.
pub(crate) fn listen() {
    let launching = RcBlock::new(|_: NonNull<NSNotification>| add_answers());
    // SAFETY: the block captures nothing, so any thread may run it, and it
    // takes a notification, as the method gives. No object and no queue are
    // passed.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSApplicationWillFinishLaunchingNotification),
            None,
            None,
            &launching,
        );
    }
}

/// `applicationShouldTerminate:` as Rust calls it.
type ShouldTerminate = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> Reply;
/// `application:openURLs:` as Rust calls it.
type OpenUrls = extern "C-unwind" fn(&AnyObject, Sel, &AnyObject, &NSArray<NSURL>);

fn add_answers() {
    let app = MainThreadMarker::new().map(NSApplication::sharedApplication);
    let Some((app, delegate)) = app.and_then(|a| a.delegate().map(|d| (a, d))) else {
        return;
    };
    let object: &AnyObject = (*delegate).as_ref();
    let class = std::ptr::from_ref(object.class()).cast_mut();
    // SAFETY: `class` is a living object's, so it is registered and stays.
    // The runtime alone writes to it, under its own lock, and leaves a method
    // that the class has already as it is. It calls each function as the
    // method of its name, with the object, the selector and what that method
    // is given (`@:`, then `@` for each), for an NSUInteger (`Q`, as Reply
    // is) or nothing (`v`), as the function's type says.
    unsafe {
        let quit = std::mem::transmute::<ShouldTerminate, Imp>(should_terminate);
        class_addMethod(
            class,
            sel!(applicationShouldTerminate:),
            quit,
            c"Q@:@".as_ptr(),
        );
        let open = std::mem::transmute::<OpenUrls, Imp>(open_urls);
        class_addMethod(class, sel!(application:openURLs:), open, c"v@:@@".as_ptr());
    }
    // AppKit looks up a delegate's methods when it is set.
    app.setDelegate(None);
    app.setDelegate(Some(&delegate));
}

/// `applicationShouldTerminate:`. With something not saved the app stays,
/// and its window is asked to close: [`crate::App::quit`] saves or asks, and
/// ends the app after it.
extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: &AnyObject) -> Reply {
    let ctx = KNOWN.with_borrow(|k| k.ctx.clone().filter(|_| k.unsaved));
    let Some(ctx) = ctx else {
        return Reply::TerminateNow;
    };
    // In front, for what it may ask.
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
    crate::windows::ask_quit(&ctx);
    Reply::TerminateCancel
}

/// `application:openURLs:`. The app opens them in its next frame, its window
/// in front.
extern "C-unwind" fn open_urls(_: &AnyObject, _: Sel, _: &AnyObject, urls: &NSArray<NSURL>) {
    KNOWN.with_borrow_mut(|k| {
        k.files.extend(urls.iter().filter_map(|u| u.to_file_path()));
        if let Some(ctx) = &k.ctx {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
        }
    });
}

/// The Mac's spelling checker as a main dictionary, in the language the Mac
/// spells in. Given a language it checks one word against that one alone:
/// left to choose, it knows a word of any language the user reads.
pub(crate) struct Spelling {
    language: Retained<NSString>,
    /// The words asked about: a field being edited asks again each frame.
    known: RefCell<HashMap<String, bool>>,
}

impl Spelling {
    pub(crate) fn new() -> Self {
        Self::of(&NSSpellChecker::sharedSpellChecker().language())
    }

    fn of(language: &NSString) -> Self {
        Self {
            language: language.into(),
            known: RefCell::default(),
        }
    }
}

impl fmstore::spelling::Dictionary for Spelling {
    fn contains(&self, word: &str) -> bool {
        if let Some(known) = self.known.borrow().get(word) {
            return *known;
        }
        let checker = NSSpellChecker::sharedSpellChecker();
        // SAFETY: the last argument, where the number of words would go, may
        // be null.
        let wrong = unsafe {
            checker.checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                &NSString::from_str(word),
                0,
                Some(&self.language),
                false,
                0,
                std::ptr::null_mut(),
            )
        };
        let known = wrong.length == 0;
        self.known.borrow_mut().insert(word.to_string(), known);
        known
    }

    fn suggest(&self, word: &str) -> Vec<String> {
        let text = NSString::from_str(word);
        let all = NSRange::new(0, text.length());
        NSSpellChecker::sharedSpellChecker()
            .guessesForWordRange_inString_language_inSpellDocumentWithTag(
                all,
                &text,
                Some(&self.language),
                0,
            )
            .map(|g| g.iter().map(|w| w.to_string()).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use objc2::runtime::NSObject;

    /// A photo of 16 × 32 pixels as an iPhone writes it: lying on its side,
    /// with a note to turn it, in Display P3's colors. An orange (204, 102,
    /// 51) above a blue (51, 102, 204), encoded by macOS.
    pub(crate) fn heic() -> Vec<u8> {
        let hex = "000000246674797068656963000000006d6966314d6950726d6961664d69484268656963000001866d657461\
000000000000002168646c72000000000000000070696374000000000000000000000000000000002464696e\
660000001c6472656600000000000000010000000c75726c20000000010000000e7069746d00000000000100\
00002369696e6600000000000100000015696e666502000000000100006876633100000000e6697072700000\
00c56970636f00000013636f6c726e636c78000c000d0006800000000c636c6c6900cb004000000014697370\
650000000000000020000000100000000969726f740300000010706978690000000003080808000000716876\
6343010370000000b000000000001ef000fcfdf8f800000b03a00001001740010c01ffff037000000300b000\
0003000003001e7024a100010023420101037000000300b0000003000003001ea0142041c0830ce21ee45954\
dc08081802a2000100094401c06084b21014c90000001969706d610000000000000001000106810203058684\
0000001e696c6f630000000044000001000100000001000001ba00000045000000016d646174000000000000\
0055000000412801afa3533bd587a7fff631fa1ec883116f7c5f4bec667ffd06ee3fff9b750706fcfbffffcc\
9405f9e316ff3571fa476e753e19dd7e4a7ffeac07cb6dcb8465fc";
        let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        (0..hex.len()).step_by(2).map(byte).collect()
    }

    /// A TIFF of 8 × 4 grey pixels, in either order of its bytes.
    fn tiff(big: bool) -> Vec<u8> {
        let two = |n: u16| {
            if big {
                n.to_be_bytes()
            } else {
                n.to_le_bytes()
            }
        };
        let head: &[u8; 8] = if big {
            b"MM\0*\0\0\0\x08"
        } else {
            b"II*\0\x08\0\0\0"
        };
        // Its size, 8 bits a pixel, not compressed, black is 0, and where
        // the pixels are: in 4 rows of 32 bytes in all.
        let tags = [(256, 8), (257, 4), (258, 8), (259, 1), (262, 1)];
        let tags = [&tags[..], &[(273, 110), (278, 4), (279, 32)]].concat();
        let mut t = [&head[..], &two(8)].concat();
        for (tag, value) in tags {
            // One number of two bytes.
            let one = if big { [0, 0, 0, 1] } else { [1, 0, 0, 0] };
            t.extend([&two(tag)[..], &two(3), &one, &two(value), &[0; 2]].concat());
        }
        t.extend([&[0; 4][..], &[200; 32]].concat());
        t
    }

    /// What macOS makes of a photo every system can draw: upright, in the
    /// colors a screen without Display P3 has for them.
    #[test]
    fn a_photo_becomes_an_upright_jpeg() {
        let drawn = |photo: &[u8]| {
            let jpeg = super::photo(photo).unwrap();
            assert!(jpeg.starts_with(&[0xFF, 0xD8, 0xFF]), "a JPEG");
            print::picture::decode(&jpeg).unwrap()
        };
        let near = |p: &image::Rgba<u8>, want: [u8; 3]| {
            let far = p.0.iter().zip(want).map(|(a, b)| a.abs_diff(b)).max();
            assert!(far <= Some(4), "{p:?}, not {want:?}");
        };
        let photo = drawn(&heic());
        assert_eq!(photo.dimensions(), (16, 32));
        near(photo.get_pixel(8, 3), [221, 94, 31]);
        near(photo.get_pixel(8, 28), [24, 102, 208]);
        for big in [false, true] {
            let scan = drawn(&tiff(big));
            assert_eq!(scan.dimensions(), (8, 4), "{big}");
            near(scan.get_pixel(4, 2), [200, 200, 200]);
        }
        for broken in [&heic()[..200], b"II*\0 a scan", b"", b"text"] {
            assert_eq!(super::photo(broken), None);
        }
    }

    /// The Mac knows the words of the language asked for, and only those, and
    /// has others to offer for a misspelt one.
    #[test]
    fn the_macs_spelling_checker_as_a_dictionary() {
        use fmstore::spelling::Dictionary;
        let of = |language| Spelling::of(&NSString::from_str(language));
        let (en, fr) = (of("en"), of("fr"));
        let known = |d: &Spelling| ["address", "adress", "teh", "maison"].map(|w| d.contains(w));
        assert_eq!(known(&en), [true, false, false, false]);
        assert_eq!(known(&en), [true, false, false, false], "asked again");
        assert_eq!(known(&fr), [false, false, false, true]);
        assert!(en.suggest("adress").contains(&"address".to_string()));
    }

    /// Quit ends the app at once when all is saved. Otherwise the app stays
    /// and its window is asked to close.
    #[test]
    fn quit_asks_the_window_when_something_is_not_saved() {
        let app = NSObject::new();
        let quit = || should_terminate(&app, sel!(applicationShouldTerminate:), &app);
        let ctx = egui::Context::default();
        started(&ctx);
        assert_eq!(quit(), Reply::TerminateNow);
        unsaved(true);
        assert_eq!(quit(), Reply::TerminateCancel);
        let asked = ctx.run_logic(&egui::RawInput::default(), |_| {});
        assert_eq!(
            asked.viewport_commands[&ViewportId::ROOT],
            [ViewportCommand::Focus, ViewportCommand::Close]
        );
    }

    /// The menu bar has the menus of the window in front, which gets what is
    /// picked there, once. A tool's window has none and leaves them.
    #[test]
    fn the_window_in_front_has_the_menu_bar() {
        let ctx = egui::Context::default();
        let [first, other] = ["first", "other"].map(ViewportId::from_hash_of);
        let frame = |id: ViewportId, focused: bool, label: &str| {
            let mut input = egui::RawInput {
                viewport_id: id,
                ..Default::default()
            };
            input.viewports.entry(id).or_default().focused = Some(focused);
            ctx.begin_pass(input);
            let label = label.to_string();
            let items = Vec::new();
            let picked = menus(&ctx, vec![Menu { label, items }]);
            ctx.end_pass().drop_without_applying_deltas();
            picked.is_some()
        };
        let shown = || KNOWN.with_borrow(|k| k.bar[0].label.clone());
        let pick = || KNOWN.with_borrow_mut(|k| k.picked = Some(Act::None));
        // No window is in front yet: the first one drawn.
        assert!(!frame(first, false, "Records"));
        assert!(!frame(other, false, "Layouts"));
        assert_eq!(shown(), "Records");
        pick();
        assert!(!frame(other, false, "Layouts"));
        assert!(frame(first, false, "Requests"));
        assert!(!frame(first, false, "Requests"));
        assert_eq!(shown(), "Requests");
        // The other comes in front: what was picked before is not for it.
        pick();
        assert!(!frame(other, true, "Layouts"));
        assert!(!frame(first, false, "Records"));
        assert_eq!(shown(), "Layouts");
    }

    #[test]
    fn shortcuts_as_the_menu_bar_takes_them() {
        for (keys, key, held) in [
            ("Ctrl+N", "n", Held::Command),
            ("Ctrl+Shift+F", "f", Held::Command | Held::Shift),
            ("Ctrl+Alt+Left", "\u{F702}", Held::Command | Held::Option),
            ("Ctrl+Down", "\u{F701}", Held::Control),
            ("Shift+F5", "\u{F708}", Held::Shift),
            ("Ctrl+=", "=", Held::Command),
            ("", "", Held::empty()),
        ] {
            assert_eq!(key_equivalent(keys), (key.to_string(), held), "{keys}");
        }
    }

    /// Files wait for the app's next frame, given once.
    #[test]
    fn files_from_the_finder_wait_for_the_app() {
        let app = NSObject::new();
        let url = NSURL::from_file_path("/tmp/My bills.fmp12").unwrap();
        let urls = NSArray::from_retained_slice(&[url]);
        open_urls(&app, sel!(application:openURLs:), &app, &urls);
        assert_eq!(files(), [PathBuf::from("/tmp/My bills.fmp12")]);
        assert!(files().is_empty());
    }
}
