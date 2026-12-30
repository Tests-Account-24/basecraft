//! What macOS asks an app and winit 0.30 does not pass on: to quit (⌘Q, the
//! app's menu, the Dock, a log-out) and to open files (a double click or
//! Open With in the Finder, a file dropped on the Dock's icon).
//!
//! AppKit asks the application's delegate, which is winit's own and has no
//! answer: the app ends without its window's close request, and opens
//! nothing. The missing methods are added to that delegate's class, just
//! before the app has launched: a file that starts BaseCraft comes before
//! its first window.

use block2::RcBlock;
use eframe::egui::{self, ViewportCommand, ViewportId};
use objc2::ffi::class_addMethod;
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationTerminateReply as Reply,
    NSApplicationWillFinishLaunchingNotification,
};
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSURL};
use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::NonNull;

/// What the delegate needs to know of the app, and the app of it.
#[derive(Default)]
struct Known {
    /// Files to open, asked for since the last frame.
    files: Vec<PathBuf>,
    /// The app's, once it runs.
    ctx: Option<egui::Context>,
    /// Something is not saved yet.
    unsaved: bool,
}

thread_local! {
    static KNOWN: RefCell<Known> = RefCell::default();
}

/// The app runs.
pub(crate) fn started(ctx: &egui::Context) {
    KNOWN.with_borrow_mut(|k| k.ctx = Some(ctx.clone()));
}

/// Whether something is not saved yet, at the end of a frame.
pub(crate) fn unsaved(yes: bool) {
    KNOWN.with_borrow_mut(|k| k.unsaved = yes);
}

/// The files macOS asked to open since the last call.
pub(crate) fn files() -> Vec<PathBuf> {
    KNOWN.with_borrow_mut(|k| std::mem::take(&mut k.files))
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
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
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

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::runtime::NSObject;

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
