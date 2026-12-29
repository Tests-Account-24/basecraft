//! Phone mode: the web page on a narrow or touch-first screen. One ☰
//! menu, a one-column Launch Center, larger touch targets, the layout
//! zoomed to the screen width, pinch to zoom, and no Layout mode. The zoom
//! scales the layout only (a transformed layer), not the menus and bars,
//! as in the desktop app.
//! Long presses open context menus already (egui's `secondary_clicked`).

use eframe::egui::{self, emath::TSTransform};

use crate::{App, Mode};

/// Narrower than this, in points before zoom: the phone layout.
const NARROW: f32 = 600.0;

/// The phone layout decision: a narrow screen or a finger for a pointer.
pub fn is_phone(width: f32, touch_first: bool) -> bool {
    (width > 0.0 && width < NARROW) || touch_first
}

/// The browser's main pointer is coarse (a finger).
#[cfg(target_arch = "wasm32")]
fn touch_first() -> bool {
    static COARSE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *COARSE.get_or_init(|| {
        web_sys::window()
            .and_then(|w| w.match_media("(pointer: coarse)").ok().flatten())
            .is_some_and(|m| m.matches())
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn touch_first() -> bool {
    false
}

/// Width of the screen in points before zoom.
fn width(ctx: &egui::Context) -> f32 {
    ctx.content_rect().width() * ctx.zoom_factor()
}

impl App {
    /// Once per frame, before the zoom is applied: phone mode on or off,
    /// then pinch to zoom or the zoom that fits the layout's width.
    pub(crate) fn phone_frame(&mut self, ctx: &egui::Context) {
        // Only where viewports are embedded (the browser, the UI tests):
        // the desktop app keeps its layout at any window size.
        let phone = ctx.embed_viewports() && is_phone(width(ctx), touch_first());
        if phone != self.phone {
            self.phone = phone;
            // Wide again: back to 100 % unless the user chose a zoom.
            if !phone && self.fit_width {
                self.win.zoom = 100;
            }
            self.fit_width = phone;
            let d = egui::style::Spacing::default();
            ctx.all_styles_mut(|s| {
                let sp = &mut s.spacing;
                (sp.interact_size, sp.button_padding) = if phone {
                    (egui::vec2(48.0, 36.0), egui::vec2(10.0, 8.0))
                } else {
                    (d.interact_size, d.button_padding)
                };
            });
        }
        if !phone {
            return;
        }
        let pinch = ctx.input(|i| i.zoom_delta());
        let zoom = if self.win.zoom == 0 {
            100
        } else {
            self.win.zoom
        } as f32;
        if pinch != 1.0 {
            self.fit_width = false;
            // At least 1 % per frame, so that slow pinches still zoom.
            let z = zoom * pinch;
            let z = if pinch > 1.0 { z.ceil() } else { z.floor() };
            self.win.zoom = (z as u32).clamp(25, 400);
        } else if self.fit_width
            && self.mode() != Mode::Preview
            && let Some(l) = self.doc.as_ref().and_then(|d| d.layouts.get(self.layout))
            && l.width > 0.0
        {
            // The central panel's margins and the scroll bar.
            let room = width(ctx) - 24.0;
            self.win.zoom = ((room / l.width as f32 * 100.0) as u32).clamp(25, 400);
        }
    }

    /// The window's zoom, 1 for 100 %.
    pub(crate) fn zoom_scale(&self) -> f32 {
        match self.win.zoom {
            0 => 1.0,
            z => z.clamp(25, 400) as f32 / 100.0,
        }
    }

    /// The layout at the window's zoom, in a layer of its own scaled about
    /// the top left of `ui` (a scroll area's content): egui scales its
    /// painting and its input. `ui` gets the scaled size, for scrolling.
    pub(crate) fn zoomed_content(&mut self, ui: &mut egui::Ui) {
        let z = self.zoom_scale();
        let origin = ui.max_rect().min;
        let layer = egui::LayerId::new(ui.layer_id().order, ui.scope_id().with("bc_zoomed"));
        ui.ctx().set_sublayer(ui.layer_id(), layer);
        let t = TSTransform::new(origin.to_vec2() * (1.0 - z), z);
        ui.ctx().set_transform_layer(layer, t);
        let room = egui::Rect::from_min_size(origin, ui.available_size() / z);
        let mut inner = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(room));
        inner.set_clip_rect(t.inverse() * ui.clip_rect());
        self.content(&mut inner);
        let size = inner.min_rect().size() * z;
        ui.allocate_rect(
            egui::Rect::from_min_size(origin, size),
            egui::Sense::hover(),
        );
    }
}

/// From `ui`'s layer to the screen: the phone zoom's scaling, else none.
/// For what egui does not place itself (areas, web viewers, raw pointer).
pub fn to_global(ui: &egui::Ui) -> TSTransform {
    ui.ctx()
        .layer_transform_to_global(ui.layer_id())
        .unwrap_or(TSTransform::IDENTITY)
}

/// What `painter`'s layer is scaled by on the screen ([`to_global`]).
pub fn zoom(painter: &egui::Painter) -> f32 {
    (painter.ctx().layer_transform_to_global(painter.layer_id())).map_or(1.0, |t| t.scaling)
}

#[cfg(test)]
mod tests {
    use super::is_phone;

    #[test]
    fn phone_layout_decision() {
        assert!(is_phone(390.0, false));
        assert!(is_phone(1024.0, true));
        assert!(!is_phone(1060.0, false));
        // No size yet (first frame).
        assert!(!is_phone(0.0, false));
    }
}
