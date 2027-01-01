//! `src/mac/text.rs` on winit's own view, in a window that is never shown.
//! It fails when a new winit has changed what that file relies on.
//!
//! No test of libtest's: macOS makes windows only on the main thread.

#![allow(clippy::unwrap_used)]

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
#[path = "../src/mac/text.rs"]
mod text;

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::check();
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod mac {
    use super::text;
    use eframe::egui;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, msg_send};
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
    use objc2_foundation::{NSNotFound, NSPoint, NSRange, NSString, NSUserDefaults};
    use winit::application::ApplicationHandler;
    use winit::event::{Ime, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
    use winit::window::{Window, WindowId};

    /// What the app got of a window, in order.
    #[derive(Default)]
    struct Asked {
        ctx: egui::Context,
        window: Option<Window>,
        steps: usize,
        got: Vec<String>,
    }

    pub(super) fn check() {
        let events = EventLoop::builder()
            .with_activation_policy(ActivationPolicy::Prohibited)
            .with_activate_ignoring_other_apps(false)
            .build()
            .unwrap();
        let mut asked = Asked::default();
        events.run_app(&mut asked).unwrap();
        let held = NSEventModifierFlags::Control | NSEventModifierFlags::Command;
        assert!(text::opens_picker(&key(" ", held)));
        assert!(text::opens_picker(&key(
            "e",
            NSEventModifierFlags::Function
        )));
        assert!(!text::opens_picker(&key(
            " ",
            NSEventModifierFlags::Command
        )));
        assert!(!text::opens_picker(&key(
            "e",
            NSEventModifierFlags::empty()
        )));
        // As a real press of the globe key and E comes, also with Caps Lock.
        let globe = NSEventModifierFlags::from_bits_retain(0x80_0100);
        let caps = globe | NSEventModifierFlags::CapsLock;
        assert!(text::globe_e(&key("e", globe)) && text::globe_e(&key("E", caps)));
        for more in [
            NSEventModifierFlags::Command,
            NSEventModifierFlags::Control,
            NSEventModifierFlags::Option,
            NSEventModifierFlags::Shift,
        ] {
            assert!(!text::globe_e(&key("e", globe | more)));
        }
        assert!(!text::globe_e(&key("f", globe)) && !text::globe_e(&key("e", held)));
        assert_eq!(
            asked.got,
            [
                // An emoji from the picker, then a key press.
                "composed 😀",
                "typed 😀",
                "pressed a",
                // Two dictated words, the first one shown before its end.
                "composed Hel",
                "composed Hello",
                "typed Hello",
                "composed there",
                "typed there",
                "pressed b",
                // An emoji without a place to type it, then a key press.
                "pressed c",
            ]
        );
    }

    impl ApplicationHandler for Asked {
        fn resumed(&mut self, events: &ActiveEventLoop) {
            let window = events.create_window(Window::default_attributes().with_visible(false));
            let window = window.unwrap();
            assert!(
                text::watch(&self.ctx),
                "winit's view is not the one that src/mac/text.rs was written for"
            );
            let held = "ApplePressAndHoldEnabled";
            let settings = NSUserDefaults::standardUserDefaults();
            assert!(!settings.boolForKey(&NSString::from_str(held)));
            window.set_ime_allowed(true);
            self.window = Some(window);
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            self.got.extend(match event {
                WindowEvent::Ime(Ime::Preedit(t, _)) if !t.is_empty() => {
                    Some(format!("composed {t}"))
                }
                WindowEvent::Ime(Ime::Commit(t)) => Some(format!("typed {t}")),
                WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                    Some(format!("pressed {}", event.text.unwrap_or_default()))
                }
                _ => None,
            });
        }

        fn about_to_wait(&mut self, events: &ActiveEventLoop) {
            let view = view();
            self.steps += 1;
            match self.steps {
                1 => {
                    self.place_to_type(true);
                    assert_eq!(selected(&view), NSRange::new(0, 0));
                    insert(&view, "😀");
                    press(&view, "a");
                }
                2 => {
                    compose(&view, "Hel");
                    assert_eq!(selected(&view), NSRange::new(3, 0));
                    insert(&view, "Hello");
                    assert_eq!(selected(&view), NSRange::new(0, 0));
                    insert(&view, "there");
                    press(&view, "b");
                }
                3 => {
                    self.place_to_type(false);
                    assert_eq!(selected(&view), nowhere());
                    insert(&view, "😀");
                    press(&view, "c");
                }
                _ => events.exit(),
            }
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }

    impl Asked {
        /// A frame of the app, whose window is in front, with a field entered
        /// or not.
        fn place_to_type(&self, entered: bool) {
            let input = egui::RawInput {
                focused: true,
                ..Default::default()
            };
            for _ in 0..2 {
                let mut frame = self.ctx.run_ui(input.clone(), |ui| {
                    let field = ui.text_edit_singleline(&mut String::new());
                    if entered {
                        field.request_focus();
                    } else {
                        field.surrender_focus();
                    }
                });
                // Nothing is drawn.
                frame.textures_delta.clear();
            }
        }
    }

    /// The window's view, which AppKit speaks to.
    fn view() -> Retained<AnyObject> {
        let app = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
        let window = app.windows().firstObject().unwrap();
        // SAFETY: a window has a view, which is an object.
        unsafe { msg_send![&window, contentView] }
    }

    fn nowhere() -> NSRange {
        NSRange::new(NSNotFound as usize, 0)
    }

    fn selected(view: &AnyObject) -> NSRange {
        // SAFETY: the method takes nothing and returns a range.
        unsafe { msg_send![view, selectedRange] }
    }

    /// As the emoji picker and dictation give a text.
    fn insert(view: &AnyObject, text: &str) {
        let text = NSString::from_str(text);
        // SAFETY: the method takes a string and a range.
        unsafe { msg_send![view, insertText: &*text, replacementRange: nowhere()] }
    }

    /// As dictation shows a word that it is still hearing.
    fn compose(view: &AnyObject, text: &str) {
        let text = NSString::from_str(text);
        let at = NSRange::new(text.length(), 0);
        // SAFETY: the method takes a string and two ranges.
        unsafe {
            msg_send![view, setMarkedText: &*text, selectedRange: at, replacementRange: nowhere()]
        }
    }

    fn press(view: &AnyObject, letter: &str) {
        let key = key(letter, NSEventModifierFlags::empty());
        // SAFETY: the method takes an event.
        unsafe { msg_send![view, keyDown: &*key] }
    }

    fn key(letter: &str, held: NSEventModifierFlags) -> Retained<NSEvent> {
        let letter = NSString::from_str(letter);
        // `kVK_ANSI_A`: the letters say which one it is.
        NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::new(0.0, 0.0),
            held,
            0.0,
            0,
            None,
            &letter,
            &letter,
            false,
            0,
        )
        .unwrap()
    }
}
