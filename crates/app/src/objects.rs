//! Browse mode for the layout objects that need more than a box and a text:
//! popover buttons and their popovers, slide controls (swipe, dots), web
//! viewers (their address in a box, opened in the browser after a
//! confirmation; no browser engine), button bar segments, data formats,
//! conditional formats, "hide object when", and Tab / Shift+Tab following
//! the layout's tab order.

use std::collections::BTreeMap;

use eframe::egui::{self, Color32, Rect, Sense, Stroke, Vec2};
use fmp12::layouts::{Layout, LayoutObject, WEB_VIEWER, kind, slide};

use crate::Doc;
use crate::i18n::tr;
use crate::look::{self, Look};

/// What Browse mode remembers between frames.
#[derive(Default)]
pub struct State {
    /// The open popover.
    pub popover: Option<u64>,
    /// Screen rectangle of the open popover and of its button (clicks
    /// outside both close it).
    popover_rects: Vec<Rect>,
    /// A web viewer address waiting for "open in the browser?".
    pub open_url: Option<String>,
    /// Field object holding the keyboard focus.
    pub focus: Option<u64>,
    /// The field Tab just left, until its events are done.
    pub(crate) left: Option<crate::leaving::Tabbed>,
}

/// Field object to focus this frame (Tab order), read by the field editor.
pub fn focus_id() -> egui::Id {
    egui::Id::NULL.with("basecraft_tab_focus")
}

/// With [`focus_id`], the record of the portal row the field is in: Tab
/// stays in its row. Without it, the first instance takes the focus.
pub fn focus_row_id() -> egui::Id {
    egui::Id::NULL.with("basecraft_tab_focus_row")
}

/// The focus asked for ([`focus_id`], [`focus_row_id`]), taken away while
/// a window behind is drawn, and [`give_focus`]n back.
pub fn take_focus(ctx: &egui::Context) -> (Option<u64>, Option<usize>) {
    ctx.data_mut(|d| (d.remove_temp(focus_id()), d.remove_temp(focus_row_id())))
}

pub fn give_focus(ctx: &egui::Context, (o, row): (Option<u64>, Option<usize>)) {
    ctx.data_mut(|d| {
        if let Some(o) = o {
            d.insert_temp(focus_id(), o);
        }
        if let Some(r) = row {
            d.insert_temp(focus_row_id(), r);
        }
    });
}

/// Field `o` takes (or loses) the focus asked for with [`focus_id`].
pub fn focus_taken(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<u64>(focus_id());
        d.remove::<usize>(focus_row_id());
    });
}

/// A match to select (APP-12 §2.3): (field object, record index, char
/// range start, end), read by the field editor, which takes the keyboard.
pub fn select_id() -> egui::Id {
    egui::Id::NULL.with("basecraft_select_match")
}

/// Where an object's calculations are evaluated.
pub fn context<'a>(
    table: u32,
    to: u32,
    record: Option<usize>,
    found: Option<engine::FoundSet<'a>>,
) -> print::objects::Context<'a> {
    print::objects::Context {
        table,
        to,
        record,
        found,
    }
}

fn by_id(l: &Layout, id: u64) -> Option<&LayoutObject> {
    l.objects.iter().find(|o| o.id == id)
}

/// The popover holding `o` (itself if it is one).
pub fn popover_of(l: &Layout, o: &LayoutObject) -> Option<u64> {
    let mut cur = Some(o);
    while let Some(x) = cur {
        if x.kind == kind::POPOVER {
            return Some(x.id);
        }
        cur = x.parent.and_then(|p| by_id(l, p));
    }
    None
}

/// Front panel of a slide control: the user's choice, else field 6, else
/// its first panel.
pub fn front_slide(l: &Layout, sc: &LayoutObject, chosen: &BTreeMap<u64, u64>) -> Option<u64> {
    chosen
        .get(&sc.id)
        .copied()
        .or(sc.active_child)
        .or_else(|| panels(l, sc.id).first().copied())
}

fn panels(l: &Layout, sc: u64) -> Vec<u64> {
    let mut v: Vec<u64> = l
        .objects
        .iter()
        .filter(|x| x.parent == Some(sc) && x.kind == kind::SLIDE_PANEL)
        .map(|x| x.id)
        .collect();
    v.sort_unstable();
    v
}

/// Not drawn in Browse mode: inside a closed popover, on a slide panel
/// behind the front one, a panel itself, or hidden by its "hide object
/// when" calculation (or an enclosing object's).
pub fn skipped(
    doc: &Doc,
    l: &Layout,
    o: &LayoutObject,
    st: &State,
    chosen: &BTreeMap<u64, u64>,
    c: print::objects::Context,
) -> bool {
    if o.kind == kind::SLIDE_PANEL {
        return true;
    }
    if popover_of(l, o).is_some_and(|p| st.popover != Some(p)) {
        return true;
    }
    let mut cur = Some(o);
    while let Some(x) = cur {
        if print::objects::hidden(&doc.db, x, c) {
            return true;
        }
        if x.kind == kind::SLIDE_PANEL
            && let Some(sc) = x.parent.and_then(|p| by_id(l, p))
            && front_slide(l, sc, chosen) != Some(x.id)
        {
            return true;
        }
        cur = x.parent.and_then(|p| by_id(l, p));
    }
    false
}

/// Find mode (LAY-05 v1.2 §2.5): hidden by a "hide object when"
/// calculation (on it or a container) only with « Apply in Find mode »
/// (`HIDE_IN_FIND`, flag bit `0x100`, LAY-05 v1.3 §2.6).
pub fn hidden_in_find(
    db: &engine::Database,
    l: &Layout,
    o: &LayoutObject,
    c: print::objects::Context,
) -> bool {
    let mut cur = Some(o);
    while let Some(x) = cur {
        if x.options & fmp12::layouts::HIDE_IN_FIND != 0 && print::objects::hidden(db, x, c) {
            return true;
        }
        cur = x.parent.and_then(|p| by_id(l, p));
    }
    false
}

/// Find mode (LAY-05 v1.2 §2.5): what a field object's conditional
/// formats test, the text typed in the request (`request`, keyed as the
/// find request keys it; `table` is the layout's).
pub fn request_value(
    db: &engine::Database,
    o: &LayoutObject,
    table: u32,
    request: &BTreeMap<u32, String>,
) -> calc::Value {
    let Some((to, f, _)) = o.field else {
        return calc::Value::text(o.text.clone().unwrap_or_default());
    };
    let (to, f) = ((to & 0xFFF) as u32, f as u32);
    let own = db.table_of(to).map(|x| x.id) == Some(table);
    let key = if own { f } else { engine::related_key(to, f) };
    calc::Value::text(request.get(&key).cloned().unwrap_or_default())
}

/// The object's look in `state` (LAY-04 §2.6) with its conditional
/// formats applied for `value`.
pub fn conditional_look(
    doc: &Doc,
    theme: Option<&fmp12::theme::Theme>,
    o: &LayoutObject,
    value: &calc::Value,
    c: print::objects::Context,
    state: u32,
) -> Look {
    let style = print::objects::conditional_style(&doc.db, o, value, c);
    look::resolve_in(theme, &fmp12::theme::ObjectStyle::parse(&style), state)
}

/// A field's value as its data formats show it, with the negative colour;
/// `stored`: the record's stored text of it, which « as entered » shows.
pub fn formatted(
    doc: &Doc,
    o: &LayoutObject,
    v: &calc::Value,
    stored: Option<&str>,
) -> Option<(String, Option<Color32>)> {
    let (s, c) = print::format::apply_stored(o.format.as_ref()?, v, stored, &doc.db.locale)?;
    Some((s, c.map(|c| Color32::from_rgb(c[0], c[1], c[2]))))
}

/// The value an object is tested against by its conditional formats.
pub fn object_value(
    doc: &Doc,
    o: &LayoutObject,
    owner: Option<(u32, Option<usize>)>,
    c: &crate::DrawCtx,
) -> calc::Value {
    match (o.field, owner) {
        (Some((_, f, rep)), Some((t, Some(r)))) => {
            let at = (t, r, f as u32, rep.max(1) as u32);
            let seen = doc.db.can_see(t, r, f as u32);
            let v = seen.then(|| crate::drawn_value(doc, c, o, at));
            v.unwrap_or_else(calc::Value::empty)
        }
        _ => calc::Value::text(o.text.clone().unwrap_or_default()),
    }
}

/// Order in which Browse mode paints objects: back to front, the open
/// popover and its objects last (on top), the popover under its objects
/// (its box would cover them and take their clicks).
pub fn paint_order(l: &Layout, st: &State) -> Vec<usize> {
    let mut v: Vec<usize> = (0..l.objects.len()).rev().collect();
    v.sort_by_key(|&i| {
        let o = &l.objects[i];
        let open = popover_of(l, o).is_some() && st.popover.is_some();
        (open, open && o.kind != kind::POPOVER)
    });
    v
}

fn label(doc: &Doc, o: &LayoutObject, c: print::objects::Context) -> String {
    match &o.label {
        Some(l) => doc.db.eval_tokens(l, c.table, c.to, c.record).to_text(),
        None => o.text.clone().unwrap_or_default(),
    }
}

/// The border of a popover whose style has none.
const POPOVER_LINE: Stroke = Stroke {
    width: 1.0,
    color: Color32::from_gray(170),
};

/// A popover button: its label; a click opens (or closes) its popover.
#[allow(clippy::too_many_arguments)]
pub fn popover_button(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    doc: &Doc,
    o: &LayoutObject,
    lk: &Look,
    r: Rect,
    st: &mut State,
    c: print::objects::Context,
) {
    lk.paint_box(painter, r);
    let ctx = ui.ctx().clone();
    let w = (o.bounds.right - o.bounds.left) as f32;
    let scale = if w > 0.0 { r.width() / w } else { 1.0 };
    let text = label(doc, o, c);
    crate::svg::paint_button(&ctx, painter, lk, o, &[&doc.db.pictures], r, scale, &text);
    let resp = ui
        .interact(
            r,
            ui.scope_id().with(("popover_button", o.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    // Screen readers (and UI tests) see it by its label, as buttons.
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
    if resp.clicked() {
        st.popover = if st.popover == o.popover {
            None
        } else {
            o.popover
        };
        st.popover_rects.clear();
    }
    if st.popover.is_some() && st.popover == o.popover {
        st.popover_rects.push(r);
    }
}

/// Where a popover of `size` opened by button `b` goes, on side `side`
/// ([`LayoutObject::popover_side`]), its arrow between them: its middle at
/// the button's, slid to stay 5 pt inside `room` (FileMaker 26). `room`'s
/// bottom is not used: what FileMaker does near it is not clear.
fn popover_place(b: Rect, size: Vec2, side: u64, room: Rect) -> Rect {
    const ARROW: f32 = 11.0;
    const IN: f32 = 5.0;
    let x = (b.center().x - size.x / 2.0)
        .min(room.right() - IN - size.x)
        .max(room.left() + IN);
    let y = (b.center().y - size.y / 2.0).max(room.top() + IN);
    let right = b.right() + ARROW;
    let at = match side {
        1 => egui::pos2(x, b.bottom() + ARROW),
        3 => egui::pos2(x, b.top() - ARROW - size.y),
        0 if right + size.x + IN <= room.right() => egui::pos2(right, y),
        _ => egui::pos2(b.left() - ARROW - size.x, y),
    };
    Rect::from_min_size(at, size)
}

/// Puts the open popover `id` of `l` where it shows ([`popover_place`]) in
/// `window`, the part of the layout in sight; its objects go with it.
/// A button in the body keeps it under the header.
pub fn place_popover(l: &mut Layout, id: u64, window: Rect) {
    let button = |b: &&LayoutObject| b.popover == Some(id) && b.id != id;
    let (Some(i), Some(b)) = (
        l.objects.iter().position(|o| o.id == id),
        l.objects.iter().find(button),
    ) else {
        return;
    };
    let rect = |b: fmp12::layouts::Bounds| {
        Rect::from_min_max(
            egui::pos2(b.left as f32, b.top as f32),
            egui::pos2(b.right as f32, b.bottom as f32),
        )
    };
    let (now, b) = (rect(l.absolute(&l.objects[i])), rect(l.absolute(b)));
    let body = l.parts.iter().find(|p| {
        p.kind == fmp12::layouts::part::BODY
            && f64::from(b.top()) >= p.top
            && f64::from(b.top()) < p.top + p.height
    });
    let top = body.map_or(window.top(), |p| window.top().max(p.top as f32));
    let o = &mut l.objects[i];
    let by = popover_place(b, now.size(), o.popover_side, window.with_min_y(top)).min - now.min;
    o.bounds.left += f64::from(by.x);
    o.bounds.right += f64::from(by.x);
    o.bounds.top += f64::from(by.y);
    o.bounds.bottom += f64::from(by.y);
}

/// The arrow of popover `r` toward its button `b`: base, tip, base. It is on
/// the side the button is on, level with the button's middle, or as near as
/// the side allows; none when nothing is between them.
/// FileMaker 26's is 11 pt long and 22 pt wide.
fn popover_arrow(r: Rect, b: Rect, scale: f32) -> Option<[egui::Pos2; 3]> {
    let half = 11.0 * scale;
    // The space on each side, and the way out of it.
    let (gap, out) = [
        (r.left() - b.right(), -Vec2::X),
        (b.left() - r.right(), Vec2::X),
        (r.top() - b.bottom(), -Vec2::Y),
        (b.top() - r.bottom(), Vec2::Y),
    ]
    .into_iter()
    .max_by(|x, y| x.0.total_cmp(&y.0))
    .filter(|s| s.0 > 0.0)?;
    // Clear of the corners.
    let side = r.shrink((half + 4.0 * scale).min(r.width().min(r.height()) / 2.0));
    let mid = side.clamp(b.center());
    let edge = r.center() + out * r.size() / 2.0;
    let base = match out.x == 0.0 {
        true => egui::pos2(mid.x, edge.y),
        false => egui::pos2(edge.x, mid.y),
    };
    let along = Vec2::new(out.y.abs(), out.x.abs()) * half;
    Some([base - along, base + out * gap.min(half), base + along])
}

/// An open popover: its box with the arrow toward its button, and its title
/// bar unless "Show title bar" is cleared
/// ([`fmp12::layouts::popover::NO_TITLE_BAR`]).
#[allow(clippy::too_many_arguments)]
pub fn popover(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    doc: &Doc,
    l: &Layout,
    o: &LayoutObject,
    lk: &Look,
    r: Rect,
    st: &mut State,
    c: print::objects::Context,
) {
    painter.rect_filled(
        r.translate(Vec2::splat(3.0)),
        4.0,
        Color32::from_black_alpha(40),
    );
    if lk.background.is_none() {
        painter.rect_filled(r, 4.0, Color32::WHITE);
    }
    lk.paint_box(painter, r);
    let line = lk.borders.iter().find(|b| b.0 > 0.0);
    let line = line.map(|b| Stroke::new(b.0, b.1));
    if line.is_none() {
        painter.rect_stroke(r, 4.0, POPOVER_LINE, egui::StrokeKind::Inside);
    }
    if o.flags & fmp12::layouts::popover::NO_TITLE_BAR == 0 {
        let title = label(doc, o, c);
        let bar = Rect::from_min_size(r.min, Vec2::new(r.width(), 26.0));
        painter.rect_filled(bar, 4.0, Color32::from_gray(238));
        painter.text(
            bar.center(),
            egui::Align2::CENTER_CENTER,
            title,
            lk.font(),
            lk.color,
        );
    }
    // The button as drawn: in a list, the one of the popover's own row.
    let ab = l.absolute(o);
    let scale = r.width() / ((ab.right - ab.left) as f32).max(1.0);
    let button = l
        .objects
        .iter()
        .find(|b| b.popover == Some(o.id) && b.id != o.id);
    let button = button.and_then(|b| {
        let b = l.absolute(b);
        let by = Vec2::new((b.left - ab.left) as f32, (b.top - ab.top) as f32);
        let at = r.min + by * scale;
        let far = |x: &Rect| x.min.distance_sq(at);
        let drawn = st.popover_rects.iter().copied();
        drawn.min_by(|x, y| far(x).total_cmp(&far(y)))
    });
    if let Some([a, tip, b]) = button.and_then(|b| popover_arrow(r, b, scale)) {
        let line = line.unwrap_or(POPOVER_LINE);
        // Its base covers the box's border.
        let mid = a + (b - a) / 2.0;
        let inside = (mid - tip).normalized() * line.width;
        painter.add(egui::Shape::convex_polygon(
            vec![a + inside, a, tip, b, b + inside],
            lk.background.unwrap_or(Color32::WHITE),
            Stroke::NONE,
        ));
        painter.line_segment([a, tip], line);
        painter.line_segment([tip, b], line);
    }
    // Clicks inside the popover do not reach what is under it.
    let _ = ui.interact(r, ui.scope_id().with(("popover", o.id)), Sense::click());
    st.popover_rects.push(r);
}

/// After painting: a click outside the open popover and its button closes it.
pub fn close_popover_on_click(ui: &egui::Ui, st: &mut State) {
    let Some(pos) = ui.input(|i| {
        i.pointer
            .any_click()
            .then(|| i.pointer.interact_pos())
            .flatten()
    }) else {
        st.popover_rects.clear();
        return;
    };
    let pos = crate::phone::to_global(ui).inverse() * pos;
    if st.popover.is_some() && !st.popover_rects.iter().any(|r| r.contains(pos)) {
        st.popover = None;
    }
    st.popover_rects.clear();
}

/// A slide control: its box, the navigation dots (unless hidden) and
/// swiping between panels (unless off). The front panel's objects are
/// drawn by the caller.
#[allow(clippy::too_many_arguments)]
pub fn slide_control(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    l: &Layout,
    o: &LayoutObject,
    lk: &Look,
    r: Rect,
    chosen: &mut BTreeMap<u64, u64>,
) {
    lk.paint_box(painter, r);
    let ps = panels(l, o.id);
    let front = front_slide(l, o, chosen);
    let at = ps.iter().position(|p| Some(*p) == front).unwrap_or(0);
    if o.flags & slide::NO_SWIPE == 0 {
        let resp = ui.interact(r, ui.scope_id().with(("slide", o.id)), Sense::drag());
        if resp.drag_stopped() {
            let dx = resp.drag_delta().x + ui.input(|i| i.pointer.delta().x);
            let total = ui.input(|i| {
                i.pointer
                    .press_origin()
                    .zip(i.pointer.interact_pos())
                    .map_or(dx, |(a, b)| b.x - a.x)
            });
            let next = if total < -30.0 {
                (at + 1).min(ps.len().saturating_sub(1))
            } else if total > 30.0 {
                at.saturating_sub(1)
            } else {
                at
            };
            if let Some(p) = ps.get(next) {
                chosen.insert(o.id, *p);
            }
        }
    }
    if o.flags & slide::NO_DOTS == 0 && ps.len() > 1 {
        let word = if crate::i18n::french() {
            "Panneau"
        } else {
            "Panel"
        };
        let dots = dots(painter, lk, r, ps.len(), at).into_iter().zip(&ps);
        for (i, (c, p)) in dots.enumerate() {
            let hit = Rect::from_center_size(c, Vec2::splat(lk.dot.max(12.0)));
            let dot = ui
                .interact(hit, ui.scope_id().with(("dot", o.id, *p)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            // Named (screen readers, UI tests): « Panel 2 ».
            let name = format!("{word} {}", i + 1);
            dot.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, i == at, &name)
            });
            if dot.clicked() {
                chosen.insert(o.id, *p);
            }
        }
    }
}

/// Draws a slide control's `n` navigation dots along the bottom of `r`
/// (the theme's or the Inspector's dot size, `.dot` width), `at` the
/// current one; returns their centres.
pub fn dots(painter: &egui::Painter, lk: &Look, r: Rect, n: usize, at: usize) -> Vec<egui::Pos2> {
    let size = lk.dot.clamp(2.0, 40.0);
    let gap = size * 1.6;
    let x0 = r.center().x - gap * (n as f32 - 1.0) / 2.0;
    (0..n)
        .map(|i| {
            let c = egui::pos2(x0 + gap * i as f32, r.bottom() - size.max(8.0));
            let grey = if i == at { 60 } else { 190 };
            painter.circle_filled(c, size / 2.0, Color32::from_gray(grey));
            c
        })
        .collect()
}

/// A web viewer: a placeholder box with its address and an "open in the
/// browser" button, under the live webview (`webview.rs`) where there is
/// one. `live`: the web viewer shows its page (Browse mode, or Find mode
/// with "Display content in Find mode"), keyed by layout and row.
#[allow(clippy::too_many_arguments)]
pub fn web_viewer(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    doc: &Doc,
    o: &LayoutObject,
    lk: &Look,
    r: Rect,
    st: &mut State,
    c: print::objects::Context,
    live: Option<crate::webview::Key>,
) -> bool {
    let Some((WEB_VIEWER, flags)) = o.external else {
        return false;
    };
    painter.rect_filled(r, 0.0, Color32::from_gray(246));
    painter.rect_stroke(
        r,
        0.0,
        Stroke::new(1.0, Color32::from_gray(190)),
        egui::StrokeKind::Inside,
    );
    let url = o
        .url
        .as_ref()
        .map(|u| doc.db.eval_tokens(u, c.table, c.to, c.record).to_text())
        .unwrap_or_default();
    // Live webviews: in the main OS window, and on Windows in the others
    // too, but not in a window asked to close (`webview::os_window`).
    let viewport = ui.ctx().viewport_id();
    let shown = viewport == egui::ViewportId::ROOT
        || cfg!(windows) && !ui.input(|i| i.viewport().close_requested());
    if let Some(key) = live.filter(|_| shown) {
        let ppp = ui.ctx().pixels_per_point();
        let vis = crate::phone::to_global(ui) * r.intersect(painter.clip_rect());
        let rect = vis.is_positive().then(|| {
            [vis.left(), vis.top(), vis.width(), vis.height()].map(|v| (v * ppp).round() as i32)
        });
        crate::webview::want(crate::webview::Want {
            key,
            viewport,
            name: o.name.clone(),
            url: crate::webview::resolve(&url, flags & fmp12::layouts::web::NO_ENCODE_URL == 0),
            flags,
            rect,
        });
    }
    painter.text(
        r.center() - Vec2::new(0.0, 10.0),
        egui::Align2::CENTER_CENTER,
        tr("Web Viewer"),
        egui::FontId::proportional(12.0),
        Color32::from_gray(120),
    );
    painter.with_clip_rect(r.shrink(4.0)).text(
        r.center() + Vec2::new(0.0, 8.0),
        egui::Align2::CENTER_CENTER,
        &url,
        lk.font(),
        Color32::from_rgb(30, 90, 170),
    );
    if !url.is_empty() {
        let b = Rect::from_min_size(
            r.right_top() + Vec2::new(-112.0, 4.0),
            Vec2::new(108.0, 20.0),
        );
        if ui
            .put(b, egui::Button::new(tr("Open in Browser…")).small())
            .clicked()
        {
            st.open_url = Some(url);
        }
    }
    true
}

/// The "open this address in the browser?" confirmation.
pub fn url_confirmation(ctx: &egui::Context, st: &mut State) {
    let Some(url) = st.open_url.clone() else {
        return;
    };
    let mut close = false;
    egui::Modal::new(egui::Id::NULL.with("open_url")).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.label(tr("Open this address in your web browser?"));
        ui.monospace(&url);
        ui.horizontal(|ui| {
            if ui.button(tr("Open")).clicked() {
                ctx.open_url(egui::OpenUrl::new_tab(&url));
                close = true;
            }
            if ui.button(tr("Cancel")).clicked() {
                close = true;
            }
        });
    });
    if close {
        st.open_url = None;
    }
}

/// Highlights the active segment of a button bar.
pub fn segment_highlight(painter: &egui::Painter, l: &Layout, o: &LayoutObject, r: Rect) {
    let active = o
        .parent
        .and_then(|p| by_id(l, p))
        .filter(|b| b.kind == kind::BUTTON_BAR)
        .and_then(|b| b.selected);
    if active == Some(o.id) {
        painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(40, 110, 200, 60));
    }
}

/// Tab / Shift+Tab: the next (previous) field of the tab order after the
/// focused one, to focus this frame, skipping a field `hidden` (its hide
/// calculation true, LAY-06 §2.2) or that cannot be entered, as
/// `fmstore::runtime::Runtime::user_tab` does.
/// LAY-02 v1.13 §2.11: only with the focused field's *Tabulation*; its
/// *Retour* moves on with Return too, while it has the keyboard focus.
/// egui has one Enter key: the keypad's *Entrée* (`FO_NEXT_ENTER`) is not
/// told apart, so that option has no effect here.
/// Whether a field was given the focus.
pub fn tab_navigation(
    ui: &egui::Ui,
    l: &Layout,
    st: &mut State,
    hidden: impl Fn(&LayoutObject) -> bool,
) -> bool {
    use fmp12::layouts::field_flags as ff;
    let (tab, ret, back) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::Tab),
            i.key_pressed(egui::Key::Enter) && !i.modifiers.any(),
            i.modifiers.shift,
        )
    });
    let flags = |id| by_id(l, id).map_or(ff::FO_DEFAULT, |o| o.field_flags);
    let editing = || {
        let ctx = ui.ctx();
        crate::toolbar::last_focus(ctx).is_some_and(|f| ctx.memory(|m| m.has_focus(f.id)))
    };
    let Some(cur) = st.focus.filter(|&c| {
        tab && flags(c) & ff::FO_NEXT_TAB != 0
            || ret
                && flags(c) & ff::FO_NEXT_RETURN != 0
                && editing()
                && !crate::controls::drop_takes_return(ui.ctx())
    }) else {
        return false;
    };
    // The editors drawn after this would take Return as their own.
    if ret {
        ui.ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    }
    let order: Vec<u64> = l
        .tab_order
        .iter()
        .copied()
        .filter(|&id| {
            id == cur || by_id(l, id).is_some_and(|o| o.kind == kind::FIELD && !hidden(o))
        })
        .collect();
    let Some(i) = order.iter().position(|x| *x == cur) else {
        return false;
    };
    let n = order.len();
    let next = if back {
        order[(i + n - 1) % n]
    } else {
        order[(i + 1) % n]
    };
    // The next field of the same portal: in the same row.
    let portal = |id| {
        let mut o = by_id(l, id)?;
        while o.kind != kind::PORTAL {
            o = by_id(l, o.parent?)?;
        }
        Some(o.id)
    };
    let container = crate::container::active(ui.ctx());
    let container = container.filter(|t| {
        let field = by_id(l, cur).and_then(|o| o.field);
        field.is_some_and(|f| f.1 as u32 == t.2) && !editing()
    });
    crate::container::leave(ui.ctx());
    let text = crate::toolbar::last_focus(ui.ctx()).and_then(|f| f.record);
    let row = (container.map(|t| t.1))
        .or(text.map(|r| r.1))
        .filter(|_| portal(cur).is_some() && portal(cur) == portal(next));
    ui.ctx().data_mut(|d| {
        d.insert_temp(focus_id(), next);
        match row {
            Some(r) => drop(d.insert_temp(focus_row_id(), r)),
            None => drop(d.remove_temp::<usize>(focus_row_id())),
        }
    });
    // The tab order's, not egui's widget order: its own move to the
    // next widget (pending for the focused editor, drawn after) dropped.
    ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    st.focus = Some(next);
    st.left = tab.then_some((cur, next, row));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popover_objects_paint_last() {
        let o = |id, kind, parent| LayoutObject {
            id,
            kind,
            parent,
            ..Default::default()
        };
        let l = Layout {
            objects: vec![
                o(1, kind::POPOVER, None),
                o(2, kind::FIELD, Some(1)),
                o(3, kind::FIELD, None),
            ],
            ..Default::default()
        };
        let mut st = State::default();
        assert_eq!(paint_order(&l, &st), [2, 1, 0]);
        st.popover = Some(1);
        assert_eq!(paint_order(&l, &st), [2, 0, 1]);
        assert_eq!(popover_of(&l, &l.objects[1]), Some(1));
        assert_eq!(popover_of(&l, &l.objects[2]), None);
    }

    /// The arrow is on the button's side, points at its middle, stays on
    /// the popover's edge when the button is past its end, and is not there
    /// when the two overlap.
    #[test]
    fn popover_arrow_points_at_the_button() {
        use egui::pos2;
        let r = Rect::from_min_max(pos2(100.0, 100.0), pos2(300.0, 400.0));
        let at = |x: f32, y: f32| {
            let b = Rect::from_center_size(pos2(x, y), Vec2::splat(20.0));
            popover_arrow(r, b, 1.0)
        };
        let v = |p: [(f32, f32); 3]| Some(p.map(|(x, y)| pos2(x, y)));
        let left = v([(100.0, 239.0), (89.0, 250.0), (100.0, 261.0)]);
        assert_eq!(at(60.0, 250.0), left);
        let right = v([(300.0, 239.0), (305.0, 250.0), (300.0, 261.0)]);
        assert_eq!(at(315.0, 250.0), right);
        let top = v([(189.0, 100.0), (200.0, 89.0), (211.0, 100.0)]);
        assert_eq!(at(200.0, 60.0), top);
        let bottom = v([(189.0, 400.0), (200.0, 411.0), (211.0, 400.0)]);
        assert_eq!(at(200.0, 440.0), bottom);
        let clamped = v([(100.0, 104.0), (89.0, 115.0), (100.0, 126.0)]);
        assert_eq!(at(60.0, 95.0), clamped);
        assert_eq!(at(110.0, 250.0), None);
    }

    /// FileMaker 26's places, measured: a 400 pt wide popover centred on
    /// its 60 pt button, slid to stay 5 pt inside the window; beside the
    /// button, right, else left; under the header of a button in the body.
    #[test]
    fn popover_places() {
        let room = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1000.0, 700.0));
        let b = |x: f32, y: f32| Rect::from_min_size(egui::pos2(x, y), Vec2::new(60.0, 30.0));
        let at = |x, y, side| {
            let r = popover_place(b(x, y), Vec2::new(400.0, 200.0), side, room);
            assert_eq!(r.size(), Vec2::new(400.0, 200.0));
            (r.left(), r.top())
        };
        assert_eq!(at(400.0, 300.0, 1), (230.0, 341.0), "below");
        assert_eq!(at(400.0, 300.0, 3), (230.0, 89.0), "above");
        assert_eq!(at(20.0, 300.0, 1), (5.0, 341.0), "near the left edge");
        assert_eq!(at(930.0, 300.0, 1), (595.0, 341.0), "near the right one");
        assert_eq!(at(400.0, 300.0, 0), (471.0, 215.0), "right");
        assert_eq!(at(600.0, 300.0, 0), (189.0, 215.0), "no room there");
        assert_eq!(at(600.0, 300.0, 2), (189.0, 215.0), "left");
        assert_eq!(at(400.0, 20.0, 0), (471.0, 5.0), "near the top");
        // On a layout with a 44 pt header, the button in it or in the body.
        for (kind, y, top) in [(1, 10.0, 5.0), (fmp12::layouts::part::BODY, 60.0, 49.0)] {
            let object = |id, k, x: f64, y: f64, w: f64, h: f64| LayoutObject {
                id,
                kind: k,
                popover: Some(1),
                bounds: fmp12::layouts::Bounds {
                    top: y,
                    left: x,
                    bottom: y + h,
                    right: x + w,
                },
                ..Default::default()
            };
            let part = |kind, top, height| fmp12::layouts::Part {
                kind,
                top,
                height,
                ..Default::default()
            };
            let mut l = Layout {
                objects: vec![
                    object(1, kind::POPOVER, 700.0, 500.0, 400.0, 200.0),
                    object(2, kind::POPOVER_BUTTON, 400.0, y, 60.0, 30.0),
                ],
                parts: vec![
                    part(1, 0.0, 44.0),
                    part(fmp12::layouts::part::BODY, 44.0, 600.0),
                ],
                ..Default::default()
            };
            l.objects[0].popover = Some(2);
            place_popover(&mut l, 1, room);
            let p = &l.objects[0].bounds;
            assert_eq!((p.left, p.top), (471.0, top), "{kind}");
        }
    }

    struct NoNames;
    impl fmp12::calc::Resolve for NoNames {
        fn occurrences(&self) -> Vec<(u32, String)> {
            Vec::new()
        }
        fn fields(&self, _: u32) -> Vec<(u32, String)> {
            Vec::new()
        }
    }

    /// A formula condition sees the object's value as `Self`: `Self > 10`
    /// formats a field showing 12, not one showing 5; a value condition
    /// (LAY-05) compares `Self` with its stored operand; same for "hide
    /// object when" on a text object.
    #[test]
    fn self_in_object_calculations() {
        use fmp12::layouts::{Condition, op};
        use fmp12::theme::{self, NORMAL, SELF};
        let file =
            fmp12::File::from_bytes(include_bytes!("../../fmp12/assets/blank.fmp12").to_vec())
                .unwrap();
        let db = engine::Database::load(&file).unwrap();
        let compile = |s: &str| fmp12::calc::compile(s, 0, &NoNames).unwrap().tokens;
        let bold = theme::Value::Enum(2);
        let style =
            theme::with_local_prop(&[], SELF, NORMAL, theme::prop::FONT_WEIGHT, Some(&bold));
        let c = print::objects::Context {
            table: 0,
            to: 0,
            record: None,
            found: None,
        };
        for (op, src) in [(op::FORMULA, "Self > 10"), (op::EQUAL, "12")] {
            let k = Condition {
                op,
                calc: Some(compile(src)),
                ..Default::default()
            };
            let o = LayoutObject {
                kind: kind::FIELD,
                conditions: vec![Condition {
                    format: k.with_style(&style, 1),
                    ..k
                }],
                ..Default::default()
            };
            let styled = |v: i64| {
                print::objects::conditional_style(&db, &o, &calc::Value::int(v), c) != o.style_raw
            };
            assert!(styled(12), "{src}");
            assert!(!styled(5), "{src}");
        }
        let text = |t: &str| LayoutObject {
            kind: kind::TEXT,
            text: Some(t.into()),
            hide: Some(compile("Self = \"secret\"")),
            ..Default::default()
        };
        assert!(print::objects::hidden(&db, &text("secret"), c));
        assert!(!print::objects::hidden(&db, &text("public"), c));
    }

    /// LAY-05 v1.2 M03: in Find mode a condition « La formule est `1` »
    /// (bold and underline) formats the typed request `123`; « hide object
    /// when » `1` hides only an object with « Apply in Find mode ».
    #[test]
    fn find_mode_formats_and_hides() {
        use fmp12::layouts::{Condition, HIDE_IN_FIND, op};
        use fmp12::theme::{self, NORMAL, SELF};
        let file =
            fmp12::File::from_bytes(include_bytes!("../../fmp12/assets/blank.fmp12").to_vec())
                .unwrap();
        let db = engine::Database::load(&file).unwrap();
        let one = fmp12::calc::compile("1", 0, &NoNames).unwrap().tokens;
        let c = print::objects::Context {
            table: 0,
            to: 0,
            record: None,
            found: None,
        };
        let mut style = Vec::new();
        for (id, v) in [(theme::prop::FONT_WEIGHT, 2), (theme::prop::UNDERLINE, 1)] {
            style = theme::with_local_prop(&style, SELF, NORMAL, id, Some(&theme::Value::Enum(v)));
        }
        let k = Condition {
            op: op::FORMULA,
            calc: Some(one.clone()),
            ..Default::default()
        };
        let n = LayoutObject {
            kind: kind::TEXT,
            conditions: vec![Condition {
                format: k.with_style(&style, 1),
                ..k
            }],
            ..Default::default()
        };
        let request: BTreeMap<u32, String> = BTreeMap::new();
        let v = request_value(&db, &n, 0, &request);
        let got =
            fmp12::theme::ObjectStyle::parse(&print::objects::conditional_style(&db, &n, &v, c));
        let want = fmp12::theme::ObjectStyle::parse(&style);
        assert_eq!(format!("{got:?}"), format!("{want:?}"));
        let hide = |options| LayoutObject {
            id: options + 1,
            kind: kind::FIELD,
            hide: Some(one.clone()),
            options,
            ..Default::default()
        };
        let (d, h) = (hide(0), hide(HIDE_IN_FIND));
        let l = Layout {
            objects: vec![d.clone(), h.clone()],
            ..Default::default()
        };
        assert!(!hidden_in_find(&db, &l, &d, c), "d shown in Find mode");
        assert!(hidden_in_find(&db, &l, &h, c), "h hidden in Find mode");
        assert!(
            print::objects::hidden(&db, &d, c),
            "both hidden in Browse mode"
        );
    }
}
