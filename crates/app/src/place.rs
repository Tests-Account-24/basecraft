//! The main window opens as it was left: its size, its place and whether it
//! filled the screen are the line `window=` of the settings file. A window
//! left on a monitor that has gone opens in the middle of the main one.
//!
//! eframe can do this itself with its `persistence` feature, which needs two
//! more packages and a second settings file.

use std::cell::RefCell;

use eframe::egui::{self, Pos2, Rect, Vec2, pos2, vec2};

use crate::prefs;

const KEY: &str = "window";
/// The content's size before the user chose one, and the smallest kept.
const FIRST: Vec2 = vec2(1060.0, 980.0);
const LEAST: Vec2 = vec2(320.0, 240.0);
/// What has to be on a screen to take the window by its title bar.
const GRIP: Vec2 = vec2(100.0, 20.0);
/// The seconds a window stays as it is before that is kept: not while it is
/// dragged, nor half way to full screen.
const REST: f64 = 0.5;

/// A window neither minimized nor full screen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    /// The content's size, in points.
    size: Vec2,
    /// The frame's top left corner: in points on a Mac, in pixels elsewhere,
    /// as the systems place windows. Wayland does not tell it.
    at: Option<Pos2>,
    /// `at`'s units per point.
    scale: f32,
    /// It fills the screen, and goes back to `size` and `at`. A Mac tells
    /// neither (egui): it opens as large as it was.
    maximized: bool,
}

impl Place {
    /// `width,height,maximized[,left,top,scale]`.
    fn to_text(self) -> String {
        let (w, h) = (self.size.x, self.size.y);
        let mut s = format!("{w},{h},{}", self.maximized);
        if let Some(at) = self.at {
            s += &format!(",{},{},{}", at.x, at.y, self.scale);
        }
        s
    }

    fn from_text(s: &str) -> Option<Place> {
        let v: Vec<&str> = s.split(',').collect();
        let n = |i: usize| v.get(i)?.parse().ok().filter(|n: &f32| n.is_finite());
        let at = n(3).zip(n(4)).zip(n(5)).filter(|(_, scale)| *scale > 0.0);
        Some(Place {
            size: vec2(n(0)?, n(1)?).max(LEAST),
            at: at.map(|((x, y), _)| pos2(x, y)),
            scale: at.map_or(1.0, |(_, scale)| scale),
            maximized: v.get(2) == Some(&"true"),
        })
    }

    /// Where the window goes: where it was, if one of the `screens` shows
    /// enough of its title bar, else the middle of the first.
    fn on(&self, screens: &[Rect]) -> Option<Pos2> {
        let at = self.at?;
        let bar = Rect::from_min_size(at, vec2(self.size.x, GRIP.y) * self.scale);
        let reached = |s: &Rect| {
            let seen = s.intersect(bar).size();
            // A hair less than all of it: these are rounded.
            seen.x >= GRIP.x * self.scale && seen.y >= bar.height() - 1.0
        };
        if screens.iter().any(reached) {
            return Some(at);
        }
        let first = screens.first()?;
        let room = (first.size() - self.size * self.scale).max(Vec2::ZERO);
        Some(first.min + room / 2.0)
    }
}

#[derive(Default)]
struct State {
    /// What the settings file says.
    kept: Option<Place>,
    /// How the window is, and since when, in egui's time.
    now: Option<(Place, f64)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// The main window's size and place, to open it with.
pub fn opened() -> egui::ViewportBuilder {
    let kept = Place::from_text(prefs::get().value(KEY));
    STATE.with_borrow_mut(|s| s.kept = kept);
    let b = egui::ViewportBuilder::default().with_inner_size(kept.map_or(FIRST, |p| p.size));
    // `restore` places it again: the screens are not known yet, nor how many
    // pixels a point has where it opens. X11 needs the place now.
    match kept.and_then(|p| Some(p.at? / p.scale)) {
        Some(at) => b.with_position(at),
        None => b,
    }
}

/// The main window is made, and not shown yet: it goes where it was left.
pub fn restore(cc: &eframe::CreationContext<'_>) {
    let (Some(window), Some(kept)) = (cc.winit_window(), STATE.with_borrow(|s| s.kept)) else {
        return;
    };
    // winit counts in pixels, of each monitor's own size on a Mac.
    let unit = |scale: f64| match cfg!(target_os = "macos") {
        true => scale as f32,
        false => 1.0,
    };
    let main = window.primary_monitor().into_iter();
    let screens = main.chain(window.available_monitors()).map(|m| {
        let (at, size) = (m.position(), m.size());
        let at = pos2(at.x as f32, at.y as f32);
        Rect::from_min_size(at, vec2(size.width as f32, size.height as f32))
            / unit(m.scale_factor())
    });
    if let Some(to) = kept.on(&screens.collect::<Vec<_>>())
        && let Ok(mut at) = window.outer_position()
    {
        let to = to * unit(window.scale_factor());
        (at.x, at.y) = (to.x.round() as i32, to.y.round() as i32);
        window.set_outer_position(at);
    }
    // After the first frame: X11 forgets it for a window not shown yet, and
    // on Windows it would show an empty one.
    if kept.maximized {
        let full = egui::ViewportCommand::Maximized(true);
        cc.egui_ctx.send_viewport_cmd(full);
    }
}

/// How the window that egui describes as `v` is, `size` points large at
/// `zoom`; as last `kept` where that does not tell.
fn seen(
    v: &egui::ViewportInfo,
    size: Vec2,
    zoom: f32,
    mac: bool,
    kept: Option<Place>,
) -> Option<Place> {
    let scale = match v.native_pixels_per_point {
        Some(scale) if !mac => scale,
        _ => 1.0,
    };
    let at = v.outer_rect.map(|r| (r.min * (zoom * scale)).round());
    // On a Mac egui only tells that a minimized window has no place.
    let minimized = if mac {
        at.is_none()
    } else {
        v.minimized == Some(true)
    };
    if minimized || v.fullscreen == Some(true) {
        return kept;
    }
    let maximized = !mac && v.maximized == Some(true);
    match kept {
        Some(k) if maximized => Some(Place { maximized, ..k }),
        _ => Some(Place {
            size: (size * zoom).round(),
            at,
            scale,
            maximized,
        }),
    }
}

/// Each frame of the main window: how it is, kept once it rests.
pub fn note(ctx: &egui::Context) {
    // The tests and the browser have no window of their own.
    if !ctx.embed_viewports() {
        STATE.with_borrow_mut(|s| s.note(ctx));
    }
}

/// BaseCraft ends.
pub fn ended() {
    STATE.with_borrow_mut(State::keep);
}

impl State {
    fn note(&mut self, ctx: &egui::Context) {
        let (v, time) = ctx.input(|i| (i.viewport().clone(), i.time));
        let (size, zoom) = (ctx.viewport_rect().size(), ctx.zoom_factor());
        let mac = cfg!(target_os = "macos");
        let Some(p) = seen(&v, size, zoom, mac, self.kept) else {
            return;
        };
        let since = match self.now {
            Some((was, since)) if was == p => since,
            _ => time,
        };
        self.now = Some((p, since));
        let rests = time - since;
        if self.kept == Some(p) {
            return;
        }
        if rests < REST {
            ctx.request_repaint_after_secs((REST - rests) as f32);
        } else {
            self.keep();
        }
    }

    fn keep(&mut self) {
        let Some((p, _)) = self.now else { return };
        self.kept = Some(p);
        let text = p.to_text();
        if prefs::get().value(KEY) != text {
            prefs::keep(KEY, &text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(size: [f32; 2], at: [f32; 2]) -> Place {
        Place {
            size: size.into(),
            at: Some(at.into()),
            scale: 1.0,
            maximized: false,
        }
    }

    fn screen(at: [f32; 2], size: [f32; 2]) -> Rect {
        Rect::from_min_size(at.into(), size.into())
    }

    /// What the settings file says of a window, and what it cannot say.
    #[test]
    fn a_place_reads_back() {
        let usual = place([1060.0, 980.0], [-1200.0, 24.0]);
        for p in [
            usual,
            Place {
                scale: 1.25,
                maximized: true,
                ..usual
            },
            Place { at: None, ..usual },
        ] {
            assert_eq!(Place::from_text(&p.to_text()), Some(p), "{}", p.to_text());
        }
        assert_eq!(usual.to_text(), "1060,980,false,-1200,24,1");
        for bad in ["", "large", "1060", "NaN,980,false", "1060,inf,false"] {
            assert_eq!(Place::from_text(bad), None, "{bad:?}");
        }
        // No place that can be used, and too small to be found.
        for bad in [
            "1060,980,false,-1200",
            "1060,980,false,NaN,24,1",
            "1060,980,false,1,2,0",
        ] {
            assert_eq!(
                Place::from_text(bad),
                Some(Place { at: None, ..usual }),
                "{bad:?}"
            );
        }
        assert_eq!(Place::from_text("3,-9,false").map(|p| p.size), Some(LEAST));
    }

    /// A window can always be taken by its title bar: where it was left, or
    /// in the middle of the main screen.
    #[test]
    fn a_window_opens_on_a_screen() {
        let main = screen([0.0, 0.0], [1470.0, 956.0]);
        let left = screen([-2560.0, -300.0], [2560.0, 1440.0]);
        let on = |at: [f32; 2], screens: &[Rect]| {
            let to = place([1000.0, 700.0], at).on(screens).unwrap();
            (to != at.into()).then_some([to.x, to.y])
        };
        let middle = Some([235.0, 128.0]);
        // On the other screen, until that one has gone.
        assert_eq!(on([-2000.0, 100.0], &[main, left]), None);
        assert_eq!(on([-2000.0, 100.0], &[main]), middle);
        // Half on each.
        assert_eq!(on([-500.0, 100.0], &[main, left]), None);
        // Partly outside, as the user left it.
        assert_eq!(on([1300.0, 900.0], &[main]), None);
        assert_eq!(on([-850.0, 30.0], &[main]), None);
        // Too little of the title bar, above the screen, below it.
        assert_eq!(on([1400.0, 100.0], &[main]), middle);
        assert_eq!(on([-950.0, 100.0], &[main]), middle);
        assert_eq!(on([100.0, -12.0], &[main]), middle);
        assert_eq!(on([100.0, 950.0], &[main]), middle);
        // Larger than the main screen: from its corner.
        let large = place([3000.0, 2000.0], [-3500.0, 0.0]);
        assert_eq!(large.on(&[main]), Some(pos2(0.0, 0.0)));
        // Two pixels a point: 200 of the title bar's have to be seen.
        let fine = |x| Place {
            scale: 2.0,
            ..place([1000.0, 700.0], [x, 0.0])
        };
        let main = screen([0.0, 0.0], [2940.0, 1912.0]);
        assert_eq!(fine(2730.0).on(&[main]), Some(pos2(2730.0, 0.0)));
        assert_eq!(fine(2750.0).on(&[main]), Some(pos2(470.0, 256.0)));
        // Nothing to say without a place or a screen.
        assert_eq!(fine(0.0).on(&[]), None);
        assert_eq!(
            Place {
                at: None,
                ..fine(0.0)
            }
            .on(&[main]),
            None
        );
    }

    /// What egui tells of a window, on a Mac and elsewhere.
    #[test]
    fn only_a_usual_window_has_a_place() {
        let kept = Some(place([900.0, 600.0], [10.0, 40.0]));
        let v = egui::ViewportInfo {
            native_pixels_per_point: Some(2.0),
            outer_rect: Some(screen([50.0, 60.0], [400.0, 320.0])),
            minimized: Some(false),
            maximized: Some(false),
            fullscreen: Some(false),
            ..Default::default()
        };
        // At a zoom of 150 %, 400 × 300 points are 600 × 450 of the system's.
        let see = |v: &egui::ViewportInfo, mac| seen(v, vec2(400.0, 300.0), 1.5, mac, kept);
        let usual = place([600.0, 450.0], [75.0, 90.0]);
        assert_eq!(see(&v, true), Some(usual));
        let pixels = Place {
            at: Some(pos2(150.0, 180.0)),
            scale: 2.0,
            ..usual
        };
        assert_eq!(see(&v, false), Some(pixels));
        // Full screen.
        let full = egui::ViewportInfo {
            fullscreen: Some(true),
            ..v.clone()
        };
        assert_eq!((see(&full, true), see(&full, false)), (kept, kept));
        // Maximized: with the size and place it goes back to.
        let max = egui::ViewportInfo {
            maximized: Some(true),
            ..v.clone()
        };
        assert_eq!(
            see(&max, false),
            kept.map(|k| Place {
                maximized: true,
                ..k
            })
        );
        // Minimized; on Wayland a window that is not has no place either.
        let gone = egui::ViewportInfo {
            outer_rect: None,
            ..v
        };
        assert_eq!(see(&gone, true), kept);
        assert_eq!(see(&gone, false), Some(Place { at: None, ..pixels }));
        let min = egui::ViewportInfo {
            minimized: Some(true),
            ..gone
        };
        assert_eq!(see(&min, false), kept);
    }

    /// The app itself: a window moved and resized opens like that again.
    #[test]
    fn the_main_window_opens_as_it_was_left() {
        use eframe::App as _;
        let said = |b: &egui::ViewportBuilder| (b.inner_size, b.position);
        assert_eq!(said(&opened()), (Some(FIRST), None));

        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = crate::App::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut shown = |app: &mut crate::App, time: f64, at: [f32; 2]| {
            let size = [700.0, 500.0];
            let mut input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(screen([0.0, 0.0], size)),
                ..Default::default()
            };
            let v = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            v.native_pixels_per_point = Some(1.0);
            v.outer_rect = Some(screen(at, size));
            let mut out = ctx.run_ui(input, |ui| app.logic(ui.ctx(), &mut frame));
            out.textures_delta.clear();
            let next = &out.viewport_output[&egui::ViewportId::ROOT];
            next.repaint_delay.as_secs_f64()
        };
        // Not kept while it moves; looked at again once it may rest.
        assert!(shown(&mut app, 1.0, [200.0, 60.0]) <= REST);
        assert_eq!(prefs::get().value(KEY), "");
        app.on_exit();
        let (size, at) = (vec2(700.0, 500.0), pos2(200.0, 60.0));
        assert_eq!(said(&opened()), (Some(size), Some(at)));

        // Kept by itself once it rests, for an app that is killed.
        shown(&mut app, 2.0, [200.0, 90.0]);
        shown(&mut app, 2.0 + REST, [200.0, 90.0]);
        assert_eq!(prefs::get().value(KEY), "700,500,false,200,90,1");
    }
}
