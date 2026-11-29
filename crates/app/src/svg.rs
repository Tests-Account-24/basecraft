//! Button icons on screen (`docs/FORMAT.md` §10, "Buttons"): the icons
//! of buttons and popover buttons, rasterized by [`print::svg`] (which also
//! draws them in PDF) into textures tinted in the button's icon colour.

use eframe::egui::{self, Color32, Rect};

pub use print::svg::{ICONS, Pictures, button_icon, coverage, icon_svg};

/// Draws icon `svg` in `r` in `color` (a texture per content, size and
/// colour, made once).
pub fn paint(ctx: &egui::Context, painter: &egui::Painter, r: Rect, svg: &[u8], color: Color32) {
    let ppp = ctx.pixels_per_point();
    let (w, h) = (
        (r.width() * ppp).round() as usize,
        (r.height() * ppp).round() as usize,
    );
    let id = egui::Id::NULL.with(("basecraft-icon", svg, w, h, color));
    let tex = match ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        Some(t) => t,
        None => {
            let t = coverage(svg, w, h).map(|a| {
                let px: Vec<Color32> = a
                    .iter()
                    .map(|a| Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), *a))
                    .collect();
                let img = egui::ColorImage::new([w, h], px);
                ctx.load_texture("icon", img, egui::TextureOptions::LINEAR)
            });
            ctx.data_mut(|d| d.insert_temp(id, t.clone()));
            t
        }
    };
    if let Some(t) = tex {
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(t.id(), r, uv, Color32::WHITE);
    }
}

/// Icon and label rectangles of a button `r` whose icon is `size` points
/// (already scaled) at `position` ([`fmp12::layouts::icon_position`]).
pub fn layout(r: Rect, size: f32, position: u32) -> (Rect, Rect) {
    let rect = |a: [f32; 4]| Rect::from_min_size(egui::pos2(a[0], a[1]), egui::vec2(a[2], a[3]));
    let (i, l) = print::svg::layout((r.left(), r.top(), r.width(), r.height()), size, position);
    (rect(i), rect(l))
}

/// Draws button `o` in `r`: its icon, then `label` in the rest (none for
/// an icon-only button). `scale` = screen points per layout point.
#[allow(clippy::too_many_arguments)]
pub fn paint_button(
    ctx: &egui::Context,
    painter: &egui::Painter,
    lk: &crate::look::Look,
    o: &fmp12::layouts::LayoutObject,
    pictures: &Pictures<'_>,
    r: Rect,
    scale: f32,
    label: &str,
) {
    let Some((i, svg)) = button_icon(o, pictures) else {
        lk.paint_text(painter, r, label);
        return;
    };
    let (ir, lr) = layout(r, i.size as f32 * scale, i.position);
    paint(ctx, painter, ir, svg, lk.icon_color.unwrap_or(lk.color));
    if i.position != fmp12::layouts::icon_position::ICON_ONLY {
        lk.paint_text(painter, lr, label);
    }
}
