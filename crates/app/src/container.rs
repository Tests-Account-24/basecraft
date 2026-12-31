//! Container fields in Browse mode: pictures (PNG, JPEG, BMP), other files as an
//! icon and a name; Insert Picture/File and Export Field Contents.

use std::path::Path;

use calc::Value;
use eframe::egui::{self, Color32, Rect, Sense, Stroke, StrokeKind};
use engine::Database;

use crate::i18n::tr;
use crate::look::Look;

/// (table, record, field, repetition) of a container on screen.
pub type Target = (u32, usize, u32, u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Insert,
    Export,
}

/// Of the window being drawn.
fn active_id(ctx: &egui::Context) -> egui::Id {
    let id = egui::Id::NULL.with("basecraft-active-container");
    id.with(ctx.data(|d| d.get_temp::<egui::Id>(id)))
}

/// The container field last clicked in the window being drawn, in its
/// current record or one of its portal rows (Insert › Picture or File…
/// fills it).
pub fn active(ctx: &egui::Context) -> Option<Target> {
    let id = active_id(ctx);
    ctx.data(|d| d.get_temp(id))
}

fn activate(ctx: &egui::Context, target: Target) {
    let id = active_id(ctx);
    ctx.data_mut(|d| {
        d.insert_temp(id, target);
        d.insert_temp(id.with("clicked"), true);
    });
}

fn shown_id(ctx: &egui::Context) -> egui::Id {
    egui::Id::NULL.with(("basecraft-shown-containers", ctx.viewport_id()))
}

/// The containers drawn in the last pass, with their visible rectangles.
type Shown = (u64, Vec<(Rect, Target)>);

/// The container drawn at `pos` (screen points) in the last pass: where
/// a file dropped there goes.
pub fn at(ctx: &egui::Context, pos: egui::Pos2) -> Option<Target> {
    let pass = ctx.cumulative_pass_nr();
    let id = shown_id(ctx);
    let (drawn, shown) = ctx.data(|d| d.get_temp::<Shown>(id))?;
    if drawn + 1 < pass {
        return None;
    }
    shown
        .iter()
        .rev()
        .find(|(r, _)| r.contains(pos))
        .map(|x| x.1)
}

/// The containers drawn in the last pass (tests).
#[cfg(test)]
pub fn shown(ctx: &egui::Context) -> Vec<(Rect, Target)> {
    let id = shown_id(ctx);
    ctx.data(|d| d.get_temp::<Shown>(id))
        .map_or(Vec::new(), |s| s.1)
}

/// The container's widget.
pub fn id(ui: &egui::Ui, target: Target) -> egui::Id {
    id_in(ui.scope_id(), target)
}

/// [`id`] in the scope `scope`.
pub fn id_in(scope: egui::Id, target: Target) -> egui::Id {
    scope.with(("container", target))
}

/// Entering and leaving the container, by Tab or a click: `event` gets
/// OnObjectEnter and OnObjectExit. No text goes into it, so it is not the
/// toolbar's field.
pub fn enter(ui: &egui::Ui, target: Target, mut event: impl FnMut(u16)) {
    let id = id(ui, target);
    let (inside, pass) = (id.with("inside"), ui.ctx().cumulative_pass_nr());
    // The pass it last had the keyboard in; not drawn since, it was left
    // with its record.
    let was = ui.data(|d| d.get_temp::<u64>(inside));
    let was = was.is_some_and(|p| p + 2 >= pass);
    if ui.memory(|m| m.has_focus(id)) {
        if !was {
            activate(ui.ctx(), target);
        }
        ui.data_mut(|d| d.insert_temp(inside, pass));
        let back = ui.data_mut(|d| d.remove_temp::<bool>(id.with("refocus")));
        if !was && back.is_none() {
            event(fmp12::triggers::event::OBJECT_ENTER);
        }
    } else if was {
        ui.data_mut(|d| d.remove_temp::<u64>(inside));
        event(fmp12::triggers::event::OBJECT_EXIT);
    }
}

/// Tab leaves the container: no longer the one Insert fills.
pub fn leave(ctx: &egui::Context) {
    let id = active_id(ctx);
    ctx.data_mut(|d| d.remove_temp::<Target>(id));
}

/// Draws `window`, in Browse mode on layout and record `now`. Once another
/// record is current, its own container is the active one, as in FileMaker
/// 26, where the field stays active. One in a portal row no longer is, nor
/// is any in another layout or mode, until it is clicked.
pub fn follow(ctx: &egui::Context, window: egui::Id, now: Option<(usize, (u32, usize))>) {
    let id = egui::Id::NULL.with("basecraft-active-container");
    ctx.data_mut(|d| d.insert_temp(id, window));
    let id = active_id(ctx);
    let (was, clicked) = ctx.data_mut(|d| {
        let was = d.get_temp::<Option<(usize, (u32, usize))>>(id.with("place"));
        d.insert_temp(id.with("place"), now);
        let clicked = d.remove_temp::<bool>(id.with("clicked"));
        (was.flatten(), clicked.is_some())
    });
    if was == now {
        return;
    }
    let Some((t, r, field, rep)) = active(ctx) else {
        return;
    };
    match (was, now) {
        // Clicked just now, which made its row's record current, or in the
        // record that is current now.
        (Some((l, _)), Some((layout, record))) if l == layout && (clicked || record == (t, r)) => {}
        // Active in the record left.
        (Some((l, left)), Some((layout, (table, new))))
            if l == layout && left == (t, r) && table == t =>
        {
            ctx.data_mut(|d| d.insert_temp(id, (t, new, field, rep)));
        }
        _ => leave(ctx),
    }
}

/// The picture a container stored by reference shows
/// ([`script::files::reference_picture`]), read again when the file changes.
// ponytail: read on the UI thread; on its own thread if slow disks matter.
fn reference_texture(
    ctx: &egui::Context,
    reference: &str,
    folder: Option<&Path>,
) -> Option<egui::TextureHandle> {
    let (path, meta) = script::files::reference_picture(reference, folder)?;
    let id = egui::Id::NULL.with(("bc-reference", &path, meta.len(), meta.modified().ok()));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return t;
    }
    let tex = std::fs::read(&path).ok().and_then(|b| texture(ctx, &b));
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// The file a container holds or refers to, and its name; `Err`: the name
/// of the file it refers to, which is not there.
fn file_of(c: calc::value::Container, folder: Option<&Path>) -> Result<(String, Vec<u8>), String> {
    if c.path.is_empty() {
        return Ok((c.name, c.data));
    }
    let name = fmp12::containers::ref_name(&c.path).to_string();
    if !c.data.is_empty() {
        return Ok((name, c.data));
    }
    let data = script::files::reference_files(&c.path).find_map(|l| {
        let (p, _) = script::files::resolve(&l, folder)?;
        std::fs::read(p).ok()
    });
    data.map(|d| (name.clone(), d)).ok_or(name)
}

/// Draws a container; returns what its context menu asked for. `folder`:
/// the database's, for a file stored by reference.
pub fn draw(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    lk: &Look,
    r: Rect,
    v: &Value,
    target: Target,
    folder: Option<&Path>,
) -> Option<Action> {
    let resp = ui.interact(r, id(ui, target), Sense::click());
    let pass = ui.ctx().cumulative_pass_nr();
    let visible = crate::phone::to_global(ui) * painter.clip_rect().intersect(r);
    let id = shown_id(ui.ctx());
    ui.ctx().data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Shown>(id);
        if s.0 != pass {
            *s = (pass, Vec::new());
        }
        s.1.push((visible, target));
    });
    if resp.clicked() || resp.secondary_clicked() {
        activate(ui.ctx(), target);
        resp.request_focus();
    }
    content(painter, lk, r, v, folder);
    if active(ui.ctx()) == Some(target) {
        let blue = Stroke::new(1.5, Color32::from_rgb(80, 130, 220));
        painter.rect_stroke(r, 0.0, blue, StrokeKind::Inside);
    }
    let mut action = None;
    resp.context_menu(|ui| {
        if ui.button(tr("Insert Picture or File…")).clicked() {
            action = Some(Action::Insert);
            ui.close();
        }
        let export = egui::Button::new(tr("Export Field Contents…"));
        if ui.add_enabled(!v.is_empty(), export).clicked() {
            action = Some(Action::Export);
            ui.close();
        }
    });
    action
}

/// What a container holds, drawn only (its picture, else its file's name).
pub(crate) fn content(
    painter: &egui::Painter,
    lk: &Look,
    r: Rect,
    v: &Value,
    folder: Option<&Path>,
) {
    if let Value::Container(c) = v {
        let name = if c.path.is_empty() {
            c.name.as_str()
        } else {
            fmp12::containers::ref_name(&c.path)
        };
        let tex = match c.data.is_empty() && !c.path.is_empty() {
            true => reference_texture(painter.ctx(), &c.path, folder),
            false => texture(painter.ctx(), c.picture()),
        };
        match tex {
            Some(tex) => {
                // Reduced to fit inside the border, centred, never enlarged,
                // as printed (PRN-02 §2.8.2).
                let [t, ri, b, le] = lk.insets();
                let r = Rect::from_min_max(r.min + egui::vec2(le, t), r.max - egui::vec2(ri, b));
                let size = tex.size_vec2();
                let scale = (r.width() / size.x).min(r.height() / size.y);
                let scale = scale.clamp(0.0, 1.0);
                let img = Rect::from_center_size(r.center(), size * scale);
                painter.image(
                    tex.id(),
                    img,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None if !v.is_empty() => {
                let (w, h) = (r.width().into(), r.height().into());
                let ([x, y, side], n) = print::file_places(w, h, lk.font_size.into());
                let v = |x: f64, y: f64| egui::vec2(x as f32, y as f32);
                painter.text(
                    r.min + v(x + side / 2.0, y),
                    egui::Align2::CENTER_TOP,
                    "📄",
                    egui::FontId::proportional(side as f32),
                    Color32::from_gray(90),
                );
                let n = Rect::from_min_size(r.min + v(n.0, n.1), v(n.2, n.3));
                lk.paint_text(painter, n, name);
            }
            None => {}
        }
    }
}

/// Reads the picture of a container of `doc` stored by reference, to print
/// it ([`print::PrintOptions::references`]).
pub fn references(doc: &crate::Doc) -> impl Fn(&str) -> Option<Vec<u8>> + use<> {
    let folder = doc.path.as_deref().and_then(Path::parent);
    let folder = folder.map(Path::to_path_buf);
    move |paths| {
        let (p, _) = script::files::reference_picture(paths, folder.as_deref())?;
        std::fs::read(p).ok()
    }
}

/// A picture centred in `r`, as the PDF's: with `fit` as large as `r` allows
/// in its proportions (`fmstore::pdf::Shape::Picture`), else one point per
/// pixel (`Shape::Image`).
pub fn picture(painter: &egui::Painter, r: Rect, data: &[u8], fit: bool) {
    if let Some(tex) = texture(painter.ctx(), data) {
        let size = tex.size_vec2();
        let k = match fit {
            true => (r.width() / size.x).min(r.height() / size.y),
            false => 1.0,
        };
        let r = Rect::from_center_size(r.center(), size * k);
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(tex.id(), r, uv, Color32::WHITE);
    }
}

/// Picture data egui can show (PNG, JPEG, BMP), decoded once per content.
/// ponytail: no GIF decoder in the dependency tree.
fn texture(ctx: &egui::Context, data: &[u8]) -> Option<egui::TextureHandle> {
    if data.is_empty() {
        return None;
    }
    let id = egui::Id::NULL.with(("basecraft-container-image", data));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return t;
    }
    // Data that does not decode is remembered too, not retried each frame.
    let max = ctx.input(|i| i.max_texture_side) as u32;
    let tex = print::picture::decode(data).map(|img| {
        let img = print::picture::fit(img, max);
        let size = [img.width() as usize, img.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
        ctx.load_texture("container", color, egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// Runs Insert Picture/File (a file picked from disk goes into the
/// container) or Export Field Contents (the container's file saved to
/// disk). Returns whether the record changed.
pub fn perform(
    ctx: &egui::Context,
    db: &mut Database,
    action: Action,
    target: Target,
    folder: Option<&Path>,
) -> bool {
    let (t, rec, field, rep) = target;
    match action {
        Action::Insert => insert(ctx, db, target, || pick_file(false)),
        Action::Export if !db.can_export() => {
            db.access.denied = Some(engine::PRIVILEGES);
            false
        }
        Action::Export => {
            if let Value::Container(c) = db.value_rep(t, rec, field, rep) {
                match file_of(c, folder) {
                    Ok((_, data)) if data.is_empty() => {}
                    Ok((name, data)) => {
                        save_file(&name, &data);
                    }
                    Err(name) => {
                        let msg = tr("The file this field refers to cannot be found:");
                        crate::editing::tell(ctx, format!("{msg} {name}"));
                    }
                }
            }
            false
        }
    }
}

/// The user puts `file` into a container; not into one with « Prohibit
/// modification » (SCH-03 v1.4 §2.8; 🔸 the alert). Returns whether the
/// record changed.
pub fn insert(
    ctx: &egui::Context,
    db: &mut Database,
    (t, rec, field, rep): Target,
    file: impl FnOnce() -> Option<(String, Vec<u8>)>,
) -> bool {
    if db.entry_prohibited(t, field) {
        crate::editing::refuse(ctx, None);
        return false;
    }
    let Some((name, data)) = file() else {
        return false;
    };
    db.insert_file(t, rec, field, rep, &name, data);
    db.access.denied.is_none()
}

/// A file chosen by the user, as (name, bytes).
#[cfg(not(target_arch = "wasm32"))]
pub fn pick_file(picture: bool) -> Option<(String, Vec<u8>)> {
    let mut d = rfd::FileDialog::new();
    if picture {
        let mut kinds = vec!["png", "jpg", "jpeg", "gif", "bmp"];
        if cfg!(target_os = "macos") {
            // Shown by a JPEG that macOS makes (`mac::photo`).
            kinds.extend(["heic", "heif", "tif", "tiff"]);
        }
        d = d.add_filter(tr("Pictures"), &kinds);
    }
    let p = d.pick_file()?;
    let data = std::fs::read(&p).ok()?;
    let name = p.file_name()?.to_string_lossy().into_owned();
    Some((name, data))
}

/// The folder [`pick_layout_picture`] starts in: the application's. On a
/// Mac that is inside the app itself, so the panel keeps to its last one.
#[cfg(not(target_arch = "wasm32"))]
fn layout_pictures() -> Option<std::path::PathBuf> {
    let app = std::env::current_exe().ok()?;
    let dir = app.parent().filter(|_| !cfg!(target_os = "macos"))?;
    Some(dir.into())
}

/// LAY-13 §2.2: *Insertion › Image…* in Layout mode, « Insérer image »
/// opened in the application's folder, « Toutes les images ». ponytail:
/// the system dialog has no « Stocker uniquement la référence au
/// fichier » check box (storing by reference is 🔸 in the spec).
#[cfg(not(target_arch = "wasm32"))]
pub fn pick_layout_picture() -> Option<(String, Vec<u8>)> {
    let ext = [
        "jpg", "jpeg", "jfif", "jpe", "gif", "png", "bmp", "dib", "tif", "tiff", "wmf", "emf",
        "eps", "epsf", "webp",
    ];
    let mut d = rfd::FileDialog::new()
        .set_title(tr("Insert Picture"))
        .add_filter(tr("All Pictures"), &ext);
    if let Some(dir) = layout_pictures() {
        d = d.set_directory(dir);
    }
    let p = d.pick_file()?;
    let data = std::fs::read(&p).ok()?;
    let name = p.file_name()?.to_string_lossy().into_owned();
    Some((name, data))
}

#[cfg(target_arch = "wasm32")]
pub fn pick_layout_picture() -> Option<(String, Vec<u8>)> {
    None
}

/// Saves `data` where the user says, proposing `name`.
#[cfg(not(target_arch = "wasm32"))]
pub fn save_file(name: &str, data: &[u8]) -> bool {
    rfd::FileDialog::new()
        .set_file_name(name)
        .save_file()
        .is_some_and(|p| std::fs::write(p, data).is_ok())
}

// ponytail: the browser build has no synchronous file dialogs.
#[cfg(target_arch = "wasm32")]
pub fn pick_file(_: bool) -> Option<(String, Vec<u8>)> {
    None
}

#[cfg(target_arch = "wasm32")]
pub fn save_file(_: &str, _: &[u8]) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Insert › Picture in Layout mode starts in the application's folder,
    /// but not on a Mac, where that is inside BaseCraft.app.
    #[test]
    fn layout_pictures_are_not_looked_for_inside_a_macs_app() {
        assert_eq!(layout_pictures().is_none(), cfg!(target_os = "macos"));
    }

    /// Each window (viewport) keeps its own list: a container drawn in
    /// another open file's window is not a drop target of the main one.
    #[test]
    fn shown_containers_are_per_viewport() {
        let ctx = egui::Context::default();
        let r = Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(100.0, 50.0));
        let pass = |vp: egui::ViewportId, target: Option<Target>| {
            let mut input = egui::RawInput {
                viewport_id: vp,
                ..Default::default()
            };
            input.viewports.insert(vp, Default::default());
            let mut out = ctx.run_ui(input, |ui| {
                if let Some(t) = target {
                    let p = ui.painter().clone();
                    let v = Value::Text(String::new());
                    draw(ui, &p, &Look::default(), r, &v, t, None);
                }
            });
            out.textures_delta.clear();
        };
        let other = egui::ViewportId::from_hash_of("other file");
        pass(egui::ViewportId::ROOT, Some((1, 0, 2, 1)));
        pass(other, Some((7, 3, 8, 1)));
        // The main window sees its own container only.
        assert_eq!(at(&ctx, r.center()), Some((1, 0, 2, 1)));
        pass(egui::ViewportId::ROOT, None);
        pass(other, Some((7, 3, 8, 1)));
        assert_eq!(at(&ctx, r.center()), None);
    }

    /// Each window has its own active container, in its own current record.
    #[test]
    fn each_window_has_its_active_container() {
        let ctx = egui::Context::default();
        let [one, two] = [1, 2].map(|w| egui::Id::NULL.with(w));
        let at = |w, r| {
            follow(&ctx, w, Some((0, (129, r))));
            active(&ctx)
        };
        at(one, 4);
        activate(&ctx, (129, 4, 3, 1));
        assert_eq!(at(two, 4), None);
        assert_eq!(at(one, 4), Some((129, 4, 3, 1)));
        assert_eq!(at(one, 5), Some((129, 5, 3, 1)));
        assert_eq!(at(one, 6), Some((129, 6, 3, 1)));
        // One in a portal row: the click that activates it can make the
        // row's record current as well.
        activate(&ctx, (130, 9, 3, 1));
        assert_eq!(at(one, 7), Some((130, 9, 3, 1)));
        assert_eq!(at(two, 7), None);
        assert_eq!(at(one, 7), Some((130, 9, 3, 1)));
        assert_eq!(at(one, 8), None);
    }
}
