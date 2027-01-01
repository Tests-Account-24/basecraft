//! Browse mode for the layout objects that need more than a box and a text:
//! popover buttons and their popovers, slide controls (swipe, dots), web
//! viewers (their address in a box, opened in the browser after a
//! confirmation; no browser engine), button bar segments, data formats,
//! conditional formats, "hide object when", and Tab / Shift+Tab following
//! the layout's tab order.

use std::collections::BTreeMap;

use eframe::egui::{self, Color32, Rect, Sense, Stroke, Vec2};
pub use fmp12::layouts::front_panel;
use fmp12::layouts::{Layout, LayoutObject, WEB_VIEWER, kind, panels, slide};

use crate::Doc;
use crate::i18n::tr;
use crate::look::{self, Look};

/// What Browse mode remembers between frames.
#[derive(Default)]
pub struct State {
    /// The open popover.
    pub popover: Option<u64>,
    /// The instance of its button that opened it.
    popover_at: Option<Instance>,
    /// That button as drawn in this frame.
    pub(crate) opener: Option<Opener>,
    /// Where the open popover was last drawn.
    pub(crate) popover_box: Option<Rect>,
    /// How far the contents of a shrunk popover are scrolled.
    popover_scroll: f32,
    /// What the box of the field being edited covers below its place, as
    /// last drawn.
    pub(crate) grown: Option<Rect>,
    /// A web viewer address waiting for "open in the browser?".
    pub open_url: Option<String>,
    /// Field object holding the keyboard focus.
    pub focus: Option<u64>,
    /// The widget last seen with the keyboard, and [`Self::focus`] then.
    held: Option<(egui::Id, Option<u64>)>,
    /// The field Tab just left, until its events are done.
    pub(crate) left: Option<crate::leaving::Tabbed>,
}

impl State {
    /// LAY-D6 R22: each window has its own open popover.
    pub(crate) fn swap_popover(&mut self, x: &mut State) {
        use std::mem::swap;
        swap(&mut self.popover, &mut x.popover);
        swap(&mut self.popover_at, &mut x.popover_at);
        swap(&mut self.opener, &mut x.opener);
        swap(&mut self.popover_box, &mut x.popover_box);
        swap(&mut self.popover_scroll, &mut x.popover_scroll);
    }
}

/// The records an instance of an object is drawn for: the layout's, and
/// the one of its own row (a portal row's, else the same).
pub(crate) type Instance = (Option<usize>, Option<usize>);

/// The open popover's button, as drawn: one of a list's or a portal's.
#[derive(Clone, Copy)]
pub(crate) struct Opener {
    pub at: Instance,
    pub rect: Rect,
    /// The highest a popover may start beside it, without the margin.
    top: f32,
    /// How sure it is the one clicked: 2 it is, 1 the current record's.
    rank: u8,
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

/// A window behind is being drawn ([`take_focus`]).
fn behind_id() -> egui::Id {
    egui::Id::NULL.with("basecraft_drawn_behind")
}

/// The focus asked for ([`focus_id`], [`focus_row_id`]), taken away while
/// a window behind is drawn, and [`give_focus`]n back.
pub fn take_focus(ctx: &egui::Context) -> (Option<u64>, Option<usize>) {
    ctx.data_mut(|d| {
        d.insert_temp(behind_id(), true);
        (d.remove_temp(focus_id()), d.remove_temp(focus_row_id()))
    })
}

pub fn give_focus(ctx: &egui::Context, (o, row): (Option<u64>, Option<usize>)) {
    ctx.data_mut(|d| {
        d.remove::<bool>(behind_id());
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

/// Not drawn in Browse mode: inside a closed popover, on a slide panel
/// behind the front one, a panel itself, or hidden by its "hide object
/// when" calculation (or an enclosing object's), unless it `stays` for the
/// field being edited in it (LAY-D7 R19).
pub fn skipped(
    doc: &Doc,
    l: &Layout,
    o: &LayoutObject,
    st: &State,
    chosen: &BTreeMap<u64, u64>,
    c: print::objects::Context,
    stays: impl Fn(&LayoutObject) -> bool,
) -> bool {
    if o.kind == kind::SLIDE_PANEL {
        return true;
    }
    if popover_of(l, o).is_some_and(|p| st.popover != Some(p)) {
        return true;
    }
    let mut cur = Some(o);
    while let Some(x) = cur {
        if print::objects::hidden(&doc.db, x, c) && !stays(x) {
            return true;
        }
        if x.kind == kind::SLIDE_PANEL
            && let Some(sc) = x.parent.and_then(|p| by_id(l, p))
            && front_panel(l, sc, chosen) != Some(x.id)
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
/// find request keys it; `layout_to` is the layout's occurrence).
pub fn request_value(
    db: &engine::Database,
    o: &LayoutObject,
    layout_to: u32,
    request: &BTreeMap<u32, String>,
) -> calc::Value {
    let Some((to, f, _)) = o.field else {
        return calc::Value::text(o.text.clone().unwrap_or_default());
    };
    let (to, f) = ((to & 0xFFF) as u32, f as u32);
    let key = script::criterion_key(db, layout_to, to, f);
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
    let dt = doc.db.shown_type(o.field);
    let (s, c) = print::format::apply_stored(o.format.as_ref()?, v, dt, stored, &doc.db.locale)?;
    Some((s, c.map(|c| Color32::from_rgb(c[0], c[1], c[2]))))
}

/// What field `o` in `r` shows of its value: [`formatted`], and "?" for a
/// number with a line wider than the text box, as on paper (FileMaker Pro
/// 26.0.1). None: the value as it is typed.
pub fn fitted(
    doc: &Doc,
    (o, lk, r): (&LayoutObject, &Look, egui::Rect),
    v: &calc::Value,
    stored: Option<&str>,
) -> Option<(String, Option<Color32>)> {
    let shown = formatted(doc, o, v, stored);
    let listed = o.display == 2 && o.value_list.is_some();
    if listed || doc.db.shown_type(o.field) != fmp12::schema::DataType::Number {
        return shown;
    }
    let wide = |s: &str| {
        let mut lines = s.split(['\r', '\n']);
        lines.any(|line| crate::display::edit_place(o, lk, r, line).1)
    };
    match shown {
        Some((s, color)) if wide(&s) => Some(("?".into(), color)),
        None if wide(&doc.db.plain_text(v)) => Some(("?".into(), None)),
        shown => shown,
    }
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
/// `place`: the instance drawn, whether its record is the current one, and
/// the highest a popover of it may start.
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
    (at, current, top): (Instance, bool, f32),
) {
    lk.paint_box(painter, r);
    let w = (o.bounds.right - o.bounds.left) as f32;
    let scale = if w > 0.0 { r.width() / w } else { 1.0 };
    let text = label(doc, o, c);
    crate::svg::paint_button(painter, lk, o, &[&doc.db.pictures], r, scale, &text);
    let resp = ui
        .interact(
            r,
            ui.scope_id().with(("popover_button", o.id, at)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    // Screen readers (and UI tests) see it by its label, as buttons.
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
    if resp.clicked() {
        // In a list, another record's button opens it there.
        let shut = st.popover == o.popover && st.popover_at.is_none_or(|b| b == at);
        st.popover = o.popover.filter(|_| !shut);
        (st.popover_at, st.opener) = (Some(at), None);
        st.popover_scroll = 0.0;
    }
    if st.popover.is_some() && st.popover == o.popover {
        let rank = match st.popover_at == Some(at) {
            true => 2,
            false => u8::from(current),
        };
        if st.opener.is_none_or(|b| b.rank < rank) {
            st.opener = Some(Opener {
                at,
                rect: r,
                top,
                rank,
            });
        }
    }
}

/// Where a popover of `size` opened by button `b` goes (APP-09 v1.3 §2.7),
/// on side `side` ([`LayoutObject::popover_side`]): centred on the button,
/// 5 pt or more inside `room`. Beside the button it slides to fit; without
/// room above, below or beside, it goes to the other side; one taller than
/// the room shrinks to it. v1.4 (B28): with room on neither side of the
/// button, a right or left one goes above it.
/// 🔸 Not measured: one that fits neither above nor below: the roomier
/// side, over the button if need be.
fn popover_place(b: Rect, size: Vec2, side: u64, room: Rect) -> Rect {
    let room = room.shrink(5.0);
    let size = egui::vec2(size.x, size.y.min(room.height().max(40.0)));
    // Room left over on a side; the wanted one, else the other if better.
    let right = room.right() - b.right() - 11.0 - size.x;
    let left = b.left() - 11.0 - size.x - room.left();
    let below = room.bottom() - b.bottom() - 10.0 - size.y;
    let above = b.top() - 12.0 - size.y - room.top();
    let first = |a: f32, b: f32| a >= 0.0 || a >= b;
    let mid = b.center() - size / 2.0;
    let beside = matches!(side, 0 | 2 | 4..);
    let at = match if beside && right.max(left) < 0.0 {
        3
    } else {
        side
    } {
        0 | 2 | 4.. => {
            let on_right = match side {
                0 => first(right, left),
                _ => !first(left, right),
            };
            let x = match on_right {
                true => b.right() + 11.0,
                false => b.left() - 11.0 - size.x,
            };
            egui::pos2(x, mid.y)
        }
        _ => {
            let under = match side {
                1 => first(below, above),
                _ => !first(above, below),
            };
            let y = match under {
                true => b.bottom() + 10.0,
                false => b.top() - 12.0 - size.y,
            };
            egui::pos2(mid.x, y)
        }
    };
    let slide = |at: f32, size: f32, from: f32, to: f32| at.min(to - size).max(from);
    let at = egui::pos2(
        slide(at.x, size.x, room.left(), room.right()),
        slide(at.y, size.y, room.top(), room.bottom()),
    );
    Rect::from_min_size(at, size)
}

impl State {
    /// Places the open popover `o` beside its button in `window`; its box,
    /// none when no button of it was drawn. The wheel over one that shrank
    /// scrolls its contents.
    pub(crate) fn place_popover(
        &mut self,
        ui: &egui::Ui,
        o: &LayoutObject,
        window: Rect,
    ) -> Option<Rect> {
        let b = self.opener?;
        let size = Vec2::new(
            (o.bounds.right - o.bounds.left) as f32,
            (o.bounds.bottom - o.bounds.top) as f32,
        );
        let r = popover_place(b.rect, size, o.popover_side, window.with_min_y(b.top));
        let hidden = (size.y - r.height()).max(0.0);
        if hidden > 0.0 && ui.rect_contains_pointer(r) {
            self.popover_scroll -= ui.input(|i| i.smooth_scroll_delta().y);
            ui.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
        }
        self.popover_scroll = self.popover_scroll.clamp(0.0, hidden);
        self.popover_box = Some(r);
        Some(r)
    }

    /// Where the contents of the open popover `o` start, and what cuts
    /// them: the window, or a shrunk popover's box under its title.
    pub(crate) fn popover_inside(&self, o: &LayoutObject, window: Rect) -> Option<(Vec2, Rect)> {
        let r = self.popover_box?;
        let whole = (o.bounds.bottom - o.bounds.top) as f32 <= r.height();
        let clip = match whole {
            true => window,
            false => window.intersect(r.with_min_y(r.top() + title_height(o))),
        };
        Some((r.min.to_vec2() - Vec2::Y * self.popover_scroll, clip))
    }
}

/// The height of a popover's title bar, 0 without one ("Show title bar"
/// cleared, [`fmp12::layouts::popover::NO_TITLE_BAR`]).
fn title_height(o: &LayoutObject) -> f32 {
    match o.flags & fmp12::layouts::popover::NO_TITLE_BAR {
        0 => 26.0,
        _ => 0.0,
    }
}

/// The arrow of popover `r` toward its button `b`: base, tip, base. It is on
/// the side the button is on, level with the button's middle, or as near as
/// the side allows; none when nothing is between them.
/// FileMaker 26's is 11 pt long and 22 pt wide.
fn popover_arrow(r: Rect, b: Rect) -> Option<[egui::Pos2; 3]> {
    let half = 11.0;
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
    let side = r.shrink((half + 4.0_f32).min(r.width().min(r.height()) / 2.0));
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
/// bar ([`title_height`]).
#[allow(clippy::too_many_arguments)]
pub fn popover(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    doc: &Doc,
    o: &LayoutObject,
    lk: &Look,
    r: Rect,
    st: &State,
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
    if title_height(o) > 0.0 {
        let title = label(doc, o, c);
        let bar = r.with_max_y(r.top() + title_height(o));
        painter.rect_filled(bar, 4.0, Color32::from_gray(238));
        painter.text(
            bar.center(),
            egui::Align2::CENTER_CENTER,
            title,
            lk.font(),
            lk.color,
        );
    }
    if let Some([a, tip, b]) = st.opener.and_then(|b| popover_arrow(r, b.rect)) {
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
}

/// After painting: a click outside the open popover and its button closes
/// it (not one in a list or dialog over the layout), and so does its button
/// no longer being drawn (hidden, on another panel, of another layout).
pub fn close_popover_on_click(ui: &egui::Ui, st: &mut State) {
    let button = st.opener.take();
    let click = ui.input(|i| {
        let click = i.pointer.any_click().then(|| i.pointer.interact_pos());
        click.flatten()
    });
    let outside = click.is_some_and(|at| {
        let over = ui.ctx().layer_id_at(at);
        let pos = crate::phone::to_global(ui).inverse() * at;
        over.is_none_or(|l| l.order == ui.layer_id().order)
            && ![button.map(|b| b.rect), st.popover_box]
                .into_iter()
                .flatten()
                .any(|r| r.contains(pos))
    });
    // Escape closes it at once (APP-09 §2.10.1, B51).
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape))
        && ui.is_enabled()
        && ui.ctx().memory(|m| m.top_modal_layer()).is_none()
        && !ui.ctx().data(|d| d.get_temp(behind_id()).unwrap_or(false));
    if button.is_none() || outside || escape {
        st.popover = None;
    }
    st.popover_at = button.map(|b| b.at);
    if st.popover.is_none() {
        (st.popover_at, st.popover_box, st.popover_scroll) = (None, None, 0.0);
    }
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
    let front = front_panel(l, o, chosen);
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
    let (w, h) = (f64::from(r.width()), f64::from(r.height()));
    print::objects::dots(w, h, f64::from(size), n)
        .enumerate()
        .map(|(i, (x, y))| {
            let c = r.min + egui::vec2(x as f32, y as f32);
            let gray = print::objects::dot_gray(i == at);
            painter.circle_filled(c, size / 2.0, Color32::from_gray(gray));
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

/// No field, nor any other control, had the keyboard when the frame began,
/// and the layout may take it: no dialog or menu is open, and its window is
/// the front one. A field entered without the keyboard (a check box set, a
/// pop-up menu) is still the active one.
fn no_active_field(ui: &egui::Ui, st: &State) -> bool {
    let ctx = ui.ctx();
    // (A widget drawn before the layout may have taken Tab already.)
    let had = |id| ctx.memory(|m| m.had_focus_last_frame(id));
    let now = ctx.memory(|m| m.focused());
    let held = st.held.map(|h| h.0);
    st.focus
        .is_none_or(|f| st.held.is_some_and(|h| h.1 == Some(f)))
        && ![now, held].into_iter().flatten().any(had)
        && ui.is_enabled()
        && ctx.memory(|m| m.top_modal_layer()).is_none()
        && !egui::Popup::is_any_open(ctx)
        && !ctx.data(|d| d.get_temp(behind_id()).unwrap_or(false))
}

/// Tab / Shift+Tab: the next (previous) field of the tab order after the
/// focused one, or the first (last) with no active field (LAY-06 §2.2,
/// A04), to focus this frame, skipping a field `hidden` (its hide
/// calculation true, LAY-06 §2.2) or that cannot be entered, as
/// `fmstore::runtime::Runtime::user_tab` does.
/// LAY-02 v1.13 §2.11: only with the focused field's *Tabulation*; its
/// *Retour* moves on with Return too, while it has the keyboard focus, and
/// its *Entrée* with the keypad's Enter ([`crate::editing::keypad_enter`]).
/// LAY-15 §2.4: a value picked in the drop-down list of the editor `leave`
/// goes on as Tab does, whatever these options; out of the field when there
/// is no other one.
/// Whether a field was given the focus.
pub fn tab_navigation(
    ui: &egui::Ui,
    l: &Layout,
    st: &mut State,
    leave: Option<egui::Id>,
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
    let out = || {
        if let Some(e) = leave {
            ui.memory_mut(|m| m.surrender_focus(e));
        }
        false
    };
    let (tab, back) = (tab || leave.is_some(), back && leave.is_none());
    let flags = |id| by_id(l, id).map_or(ff::FO_DEFAULT, |o| o.field_flags);
    let go_on = if crate::editing::keypad_enter() {
        ff::FO_NEXT_ENTER
    } else {
        ff::FO_NEXT_RETURN
    };
    let editing = || {
        let ctx = ui.ctx();
        crate::toolbar::last_focus(ctx).is_some_and(|f| ctx.memory(|m| m.has_focus(f.id)))
    };
    let plain = ui.input(|i| !(i.modifiers.command || i.modifiers.ctrl || i.modifiers.alt));
    let fresh = tab && leave.is_none() && plain && no_active_field(ui, st);
    if let Some(id) = ui.memory(|m| m.focused()) {
        st.held = Some((id, st.focus));
    }
    let cur = st.focus.filter(|&c| {
        !fresh
            && (leave.is_some()
                || tab && flags(c) & ff::FO_NEXT_TAB != 0
                || ret
                    && flags(c) & go_on != 0
                    && editing()
                    && !crate::controls::drop_shown(ui.ctx()))
    });
    if cur.is_none() && !fresh {
        return out();
    }
    // The editors drawn after this would take Return as their own.
    if ret {
        ui.ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    }
    let mut order: Vec<u64> = l
        .tab_order
        .iter()
        .copied()
        .filter(|&id| {
            Some(id) == cur || by_id(l, id).is_some_and(|o| o.kind == kind::FIELD && !hidden(o))
        })
        .collect();
    // A repeating field is there once per repetition shown.
    // ponytail: one stop at its first one; LAY-D9 R9, R11 (deduced) stop at
    // each, to be observed first.
    let mut seen = std::collections::BTreeSet::new();
    order.retain(|id| seen.insert(*id));
    let n = order.len();
    let next = match cur {
        None if back => order.last().copied(),
        None => order.first().copied(),
        Some(cur) => order.iter().position(|x| *x == cur).map(|i| {
            let by = if back { n - 1 } else { 1 };
            order[(i + by) % n]
        }),
    };
    let Some(next) = next else {
        return out();
    };
    if leave.is_some() && Some(next) == cur {
        return out();
    }
    // The next field of the same portal: in the same row.
    let portal = |id| {
        let mut o = by_id(l, id)?;
        while o.kind != kind::PORTAL {
            o = by_id(l, o.parent?)?;
        }
        Some(o.id)
    };
    crate::container::leave(ui.ctx());
    let row = crate::focused_row(ui.ctx()).filter(|_| {
        cur.and_then(portal)
            .is_some_and(|p| portal(next) == Some(p))
    });
    ui.ctx().data_mut(|d| {
        d.insert_temp(focus_id(), next);
        match row {
            Some(r) => drop(d.insert_temp(focus_row_id(), r)),
            None => drop(d.remove_temp::<usize>(focus_row_id())),
        }
    });
    // The tab order's, not egui's widget order: its own move to the
    // next widget (pending for the focused editor, drawn after) dropped.
    ui.memory_mut(|m| {
        m.move_focus(egui::FocusDirection::None);
        // The widget drawn before the layout that took this Tab.
        if let Some(id) = m.focused().filter(|_| fresh) {
            m.surrender_focus(id);
        }
    });
    st.focus = Some(next);
    st.left = cur.filter(|_| tab).map(|cur| (cur, next, row));
    true
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::ui_tests::{click_input, harness_for, shop_app};
    use egui_kittest::Harness;

    /// Presses Tab (Shift+Tab: `back`); the layout object then edited.
    fn tab(h: &mut Harness<'_, crate::App>, back: bool) -> Option<u64> {
        let shift = egui::Modifiers {
            shift: back,
            ..Default::default()
        };
        h.key_press_modifiers(shift, egui::Key::Tab);
        h.run_steps(3);
        let f = crate::toolbar::last_focus(&h.ctx)?;
        let inside = h.ctx.memory(|m| m.has_focus(f.id));
        h.state().objs.focus.filter(|_| inside)
    }

    /// Clicks the empty layout area under the fields.
    fn click_background(h: &mut Harness<'_, crate::App>) {
        let pos = egui::pos2(700.0, 600.0);
        h.hover_at(pos);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.run_steps(3);
        assert!(h.ctx.memory(|m| m.focused()).is_none(), "left");
    }

    /// LAY-06 §2.2, A04: Tab with no active field enters the first field of
    /// the order, in a window just opened and once a field was left.
    #[test]
    fn a04_tab_with_no_active_field() {
        let mut h = harness_for(shop_app());
        h.run_steps(3);
        for want in [100, 101, 102, 100] {
            assert_eq!(tab(&mut h, false), Some(want));
        }
        click_input(&mut h, 1);
        assert_eq!(h.state().objs.focus, Some(101));
        click_background(&mut h);
        assert_eq!(tab(&mut h, false), Some(100));
        // The same with a change to commit.
        click_input(&mut h, 1);
        h.event(egui::Event::Text("x".into()));
        h.run_steps(2);
        click_background(&mut h);
        assert_eq!(tab(&mut h, false), Some(100));
        click_background(&mut h);
        assert_eq!(tab(&mut h, true), Some(102), "Shift+Tab: the last");
    }

    /// The same after a check box set, which is active without the keyboard.
    #[test]
    fn tab_after_a_check_box_set_was_left() {
        use egui_kittest::kittest::Queryable;
        let mut app = shop_app();
        let i = app.layout;
        let doc = app.doc.as_mut().unwrap();
        let sizes = doc.db.value_lists[0].id;
        let o = doc.layouts[i].objects.iter_mut().find(|o| o.id == 101);
        let o = o.unwrap();
        (o.display, o.value_list) = (3, Some(sizes));
        let mut h = harness_for(app);
        h.run_steps(3);
        let set = |h: &mut Harness<'_, crate::App>| {
            h.get_by_label("S").click();
            h.run_steps(3);
            assert_eq!(h.state().objs.focus, Some(101));
        };
        set(&mut h);
        assert_eq!(tab(&mut h, false), Some(102), "still active: the next");
        set(&mut h);
        click_background(&mut h);
        assert_eq!(tab(&mut h, false), Some(100));
    }

    /// Tab in a box of the status toolbar stays the toolbar's.
    #[test]
    fn tab_in_the_toolbar_does_not_enter_a_field() {
        use egui_kittest::kittest::Queryable;
        let mut h = harness_for(shop_app());
        h.run_steps(3);
        h.get_all_by_role(egui::accesskit::Role::TextInput)
            .find(|n| !crate::ui_tests::below_toolbar(n))
            .unwrap()
            .focus();
        h.run_steps(2);
        assert!(h.ctx.memory(|m| m.focused()).is_some());
        h.key_press(egui::Key::Tab);
        h.run_steps(3);
        assert_eq!(h.state().objs.focus, None);
    }

    /// APP-09 v1.3 §2.7, vectors B16–B23: button, side, size, the content
    /// area's limits (top, bottom), the popover's top–bottom and left–right.
    #[test]
    fn popover_places_of_the_vectors() {
        let r =
            |t: f32, b: f32, l: f32, r: f32| Rect::from_min_max(egui::pos2(l, t), egui::pos2(r, b));
        let low = |l: f32| r(658.0, 688.0, l, l + 20.0);
        for (name, b, side, h, (top, bottom), want) in [
            (
                "B16",
                r(279.0, 309.0, 777.0, 797.0),
                0,
                400.0,
                (109.0, 1264.0),
                r(114.0, 514.0, 808.0, 1098.0),
            ),
            (
                "B17",
                low(0.0),
                0,
                400.0,
                (109.0, 1264.0),
                r(472.0, 872.0, 31.0, 321.0),
            ),
            (
                "B18",
                low(400.0),
                1,
                400.0,
                (109.0, 1264.0),
                r(698.0, 1098.0, 265.0, 555.0),
            ),
            (
                "B19",
                low(800.0),
                2,
                400.0,
                (109.0, 1264.0),
                r(472.0, 872.0, 499.0, 789.0),
            ),
            (
                "B20 right",
                low(0.0),
                0,
                400.0,
                (109.0, 856.0),
                r(451.0, 851.0, 31.0, 321.0),
            ),
            (
                "B20 left",
                low(800.0),
                2,
                400.0,
                (109.0, 856.0),
                r(451.0, 851.0, 499.0, 789.0),
            ),
            (
                "B20 below",
                low(400.0),
                1,
                400.0,
                (109.0, 856.0),
                r(246.0, 646.0, 265.0, 555.0),
            ),
            (
                "B21",
                r(150.0, 180.0, 600.0, 620.0),
                0,
                1300.0,
                (109.0, 1264.0),
                r(114.0, 1259.0, 631.0, 921.0),
            ),
            (
                "B22",
                r(0.0, 30.0, 800.0, 820.0),
                3,
                400.0,
                (0.0, 1264.0),
                r(40.0, 440.0, 665.0, 955.0),
            ),
            (
                "B23",
                r(150.0, 180.0, 950.0, 970.0),
                3,
                400.0,
                (109.0, 1264.0),
                r(190.0, 590.0, 815.0, 1105.0),
            ),
        ] {
            let room = r(top, bottom, 0.0, 1900.0);
            let got = popover_place(b, egui::vec2(290.0, h), side, room);
            // Its middle is the button's; the spec's 472 of B17 and B19 is
            // 1 pt off, within what it calls the measure's error.
            let off = (got.min - want.min).abs() + (got.max - want.max).abs();
            assert!(off.x == 0.0 && off.y <= 2.0, "{name}: {got}");
            // The arrow, on the button's centre line.
            let [_, tip, _] = popover_arrow(got, b).expect(name);
            let on = match side {
                0 | 2 => tip.y == b.center().y,
                _ => tip.x == b.center().x,
            };
            assert!(on, "{name}: {tip}");
        }
        // No room at the right: at the left.
        let b = r(300.0, 330.0, 900.0, 920.0);
        let got = popover_place(b, egui::vec2(290.0, 100.0), 0, r(0.0, 800.0, 0.0, 1000.0));
        assert_eq!(got.right(), 889.0);
    }

    /// APP-09 v1.4 §2.7: B27 (a left popover with no room there) and B28
    /// (wider than the room on both sides: above, slid to the left limit).
    #[test]
    fn popover_places_with_no_room_beside() {
        let r =
            |t: f32, b: f32, l: f32, r: f32| Rect::from_min_max(egui::pos2(l, t), egui::pos2(r, b));
        let room = r(109.0, 1264.0, 0.0, 5130.0);
        let b = r(643.0, 673.0, 0.0, 20.0);
        let got = popover_place(b, egui::vec2(290.0, 300.0), 2, room);
        // The spec's 507–806 is 1 pt off, as B17 is.
        assert_eq!(got, r(508.0, 808.0, 31.0, 321.0), "B27");
        assert_eq!(popover_arrow(got, b).unwrap()[1], egui::pos2(20.0, 658.0));
        let b = r(691.0, 721.0, 400.0, 420.0);
        for side in [0, 2] {
            let got = popover_place(b, egui::vec2(4900.0, 300.0), side, room);
            assert_eq!(got, r(379.0, 679.0, 5.0, 4905.0), "B28");
            let tip = popover_arrow(got, b).unwrap()[1];
            assert_eq!(tip, egui::pos2(410.0, 690.0));
        }
    }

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
            popover_arrow(r, b)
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
    /// button, right, else left.
    #[test]
    fn popover_places() {
        let room = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1000.0, 700.0));
        let b = |x: f32, y: f32| Rect::from_min_size(egui::pos2(x, y), Vec2::new(60.0, 30.0));
        let at = |x, y, side| {
            let r = popover_place(b(x, y), Vec2::new(400.0, 200.0), side, room);
            assert_eq!(r.size(), Vec2::new(400.0, 200.0));
            (r.left(), r.top())
        };
        assert_eq!(at(400.0, 300.0, 1), (230.0, 340.0), "below");
        assert_eq!(at(400.0, 300.0, 3), (230.0, 88.0), "above");
        assert_eq!(at(20.0, 300.0, 1), (5.0, 340.0), "near the left edge");
        assert_eq!(at(930.0, 300.0, 1), (595.0, 340.0), "near the right one");
        assert_eq!(at(400.0, 300.0, 0), (471.0, 215.0), "right");
        assert_eq!(at(600.0, 300.0, 0), (189.0, 215.0), "no room there");
        assert_eq!(at(600.0, 300.0, 2), (189.0, 215.0), "left");
        assert_eq!(at(400.0, 20.0, 0), (471.0, 5.0), "near the top");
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
