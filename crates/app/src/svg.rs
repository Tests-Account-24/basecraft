//! Button icons on screen (LAY-10): the icons of buttons and popover
//! buttons, their outlines from `fmstore::icons::svg_icon_paths`
//! rasterized by [`print::svg::raster`] (PDF draws the same outlines) into
//! textures in the button's icon colour.

use eframe::egui::{self, Color32, Rect};

pub use print::svg::{Pictures, button_icon, raster};

/// Draws icon `svg` in `r`, `color` inside its `fm_fill` group.
pub fn paint(painter: &egui::Painter, r: Rect, svg: &[u8], color: Color32) {
    let rgb = [color.r(), color.g(), color.b()];
    textured(painter, r, egui::Id::NULL.with((svg, color)), |w, h| {
        raster(svg, w, h, rgb)
    });
}

/// Draws an icon's outlines in `r`.
pub fn paint_paths(painter: &egui::Painter, r: Rect, paths: &[fmstore::pdf::IconPath]) {
    let id = egui::Id::NULL.with(format!("{paths:?}"));
    textured(painter, r, id, |w, h| print::svg::raster_paths(paths, w, h));
}

/// Draws in `r` the pixels `make` gives for its size on the screen, made
/// once per icon `id` and size.
fn textured(
    painter: &egui::Painter,
    r: Rect,
    id: egui::Id,
    make: impl FnOnce(usize, usize) -> Option<Vec<[u8; 4]>>,
) {
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point() * crate::phone::zoom(painter);
    let max = ctx.input(|i| i.max_texture_side);
    let side = |v: f32| ((v * ppp).round() as usize).min(max);
    let (w, h) = (side(r.width()), side(r.height()));
    let id = id.with(("basecraft-icon", w, h));
    let tex = match ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        Some(t) => t,
        None => {
            let t = make(w, h).map(|a| {
                let px: Vec<Color32> = a
                    .iter()
                    .map(|p| Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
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
    painter: &egui::Painter,
    lk: &crate::look::Look,
    o: &fmp12::layouts::LayoutObject,
    pictures: &Pictures<'_>,
    r: Rect,
    scale: f32,
    label: &str,
) {
    let Some((i, svg)) = button_icon(o, pictures) else {
        lk.paint_label(painter, r, label);
        return;
    };
    let (ir, lr) = layout(r, i.size as f32 * scale, i.position);
    paint(painter, ir, svg, lk.icon_color.unwrap_or(lk.color));
    if i.position != fmp12::layouts::icon_position::ICON_ONLY {
        lk.paint_label(painter, lr, label);
    }
}
