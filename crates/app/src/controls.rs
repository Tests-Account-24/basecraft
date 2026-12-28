//! Browse/Find mode widgets of the field control styles that are not an
//! edit box or a list: checkbox sets, radio button sets and the drop-down
//! calendar (FORMAT.md §10, field 8.5).

use eframe::egui::{self, Rect, RichText, Vec2};

use crate::look::Look;

/// A concealed edit box: an edit box that shows bullets, not its text.
pub(crate) fn concealed(o: &fmp12::layouts::LayoutObject) -> bool {
    o.display == 0 && o.field_flags & fmp12::layouts::field_flags::CONCEALED != 0
}

pub fn t(key: &'static str) -> &'static str {
    if !crate::i18n::french() {
        return key;
    }
    match key {
        "Other…" => "Autre…",
        "Edit…" => "Modifier…",
        "Other" => "Autre",
        "Edit Value List" => "Modifier la liste de valeurs",
        "Cancel" => "Annuler",
        "Show List" => "Afficher la liste",
        k => k,
    }
}

/// An open list's row at hand and what was typed to reach it.
#[derive(Clone, Default)]
struct AtHand {
    /// The last pass it was drawn in: a gap means it was closed.
    pass: u64,
    row: Option<usize>,
    /// The pass to scroll to it at: a scroll shows two passes later, and
    /// one asked for meanwhile would start from the wrong place.
    scroll_at: Option<u64>,
    typed: String,
    typed_at: f64,
    /// What had the keyboard before, given back after a choice by keyboard.
    before: Option<egui::Id>,
}

/// The rows of an open drop-down list or pop-up menu, `label` giving what
/// each value shows; the value picked. Only the rows in sight are drawn.
/// The field's value `current` is at hand when the list opens; typing goes
/// to the first value starting with what is typed (from the start again
/// after a second), the arrow, page, Home and End keys move, Enter picks.
/// `typing`: under a text field that keeps the keyboard, the keys it left
/// to the list and its text when it was just typed in, whose first match is
/// then at hand. Also whether a row is at hand.
pub(crate) fn list_rows(
    ui: &mut egui::Ui,
    list: &crate::memo::Items,
    current: &str,
    typing: Option<(&[egui::Key], Option<&str>)>,
    label: impl Fn(&String) -> String,
) -> (Option<String>, bool) {
    let (values, _, longest) = &**list;
    let id = ui.scope_id().with("at_hand");
    let (pass, now) = (ui.ctx().cumulative_pass_nr(), ui.input(|i| i.time));
    let mut at: AtHand = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let opened = at.pass + 1 < pass;
    if opened {
        let before = ui.memory(|m| m.focused()).filter(|_| typing.is_none());
        at = AtHand {
            row: values.iter().position(|v| v == current),
            scroll_at: Some(pass),
            before,
            ..Default::default()
        };
        // Enter on the field's button would close the list instead.
        if let Some(f) = before {
            ui.memory_mut(|m| m.surrender_focus(f));
        }
    }
    at.pass = pass;

    let space = ui.spacing().item_spacing.y;
    let pad = ui.spacing().button_padding;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let line = ui.text_style_height(&egui::TextStyle::Button) + 2.0 * pad.y;
    let step = line.max(ui.spacing().interact_size.y) + space;
    let one_line = |s: &str| s.replace(['\r', '\n'], " ");
    let widest = (ui.painter()).layout_no_wrap(one_line(longest), font, egui::Color32::BLACK);
    let width = (widest.size().x + 2.0 * pad.x).max(ui.available_width());
    let clip = ui.clip_rect();

    let (mut picked, was) = (None, at.row);
    // Not while a widget of the list has the keyboard (Tab).
    if typing.is_some() || ui.memory(|m| m.focused()).is_none() {
        use egui::Key;
        // (egui gives a widget nearby the keyboard on an arrow.)
        let arrows = [
            Key::ArrowDown,
            Key::ArrowUp,
            Key::ArrowLeft,
            Key::ArrowRight,
        ];
        if typing.is_none() && ui.input(|i| arrows.iter().any(|k| i.key_pressed(*k))) {
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        let key = |k| match typing {
            Some((keys, _)) => keys.contains(&k),
            None => ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k)),
        };
        let last = values.len().saturating_sub(1);
        let page = (clip.height() / step).max(1.0) as usize;
        let row = at.row.unwrap_or(0);
        for (k, to) in [
            (Key::ArrowDown, at.row.map_or(0, |r| r + 1)),
            (Key::ArrowUp, row.saturating_sub(1)),
            (Key::PageDown, row + page),
            (Key::PageUp, row.saturating_sub(page)),
            (Key::Home, 0),
            (Key::End, last),
        ] {
            if key(k) && !values.is_empty() {
                at.row = Some(to.min(last));
            }
        }
        if key(Key::Enter) {
            picked = at.row.and_then(|r| values.get(r)).cloned();
        }
        if let Some((_, Some(s))) = typing {
            let s = s.to_lowercase();
            let is = |v: &String| label(v).to_lowercase() == s;
            let starts = |v: &String| label(v).to_lowercase().starts_with(&s);
            let row = values.iter().position(is);
            at.row = row
                .or_else(|| values.iter().position(starts))
                .filter(|_| !s.is_empty());
        }
        let mut text = String::new();
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Text(t) if typing.is_none() => {
                    text.push_str(t);
                    false
                }
                _ => true,
            })
        });
        if !text.is_empty() {
            if now - at.typed_at > 1.0 {
                at.typed.clear();
            }
            at.typed.push_str(&text.to_lowercase());
            at.typed_at = now;
            let starts = |v: &String| label(v).to_lowercase().starts_with(&at.typed);
            at.row = values.iter().position(starts).or(at.row);
        }
    }

    let n = values.len();
    let size = Vec2::new(width, (n as f32 * step - space).max(0.0));
    let (all, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let row_top = |i: usize| all.top() + i as f32 * step;
    if at.row != was {
        at.scroll_at = Some(pass + 2);
    }
    if at.scroll_at.is_some() {
        ui.ctx().request_repaint();
    }
    if at.scroll_at.take_if(|p| *p <= pass).is_some()
        && let Some(r) = at.row
    {
        let (top, bottom) = (row_top(r), row_top(r) + step - space);
        let by = if opened {
            clip.center().y - (top + bottom) / 2.0
        } else {
            (clip.top() - top).max(0.0) + (clip.bottom() - bottom).min(0.0)
        };
        let still = egui::style::ScrollAnimation::none();
        ui.scroll_with_delta_animation(Vec2::new(0.0, by), still);
    }
    let row_at = |y: f32| (((y - all.top()) / step).max(0.0) as usize).min(n);
    let first = row_at(clip.top());
    // (A clip not known yet does not draw them all.)
    let end = (row_at(clip.bottom()) + 1).min(n).min(first + 200);
    let seen = Rect::from_min_max(
        egui::pos2(all.left(), row_top(first)),
        egui::pos2(all.right(), row_top(end)),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(seen), |ui| {
        for (i, v) in values.iter().enumerate().take(end).skip(first) {
            let text = one_line(&label(v));
            // Named by its place: scrolling keeps a pressed row's id.
            let row = ui.push_id(i, |ui| ui.selectable_label(at.row == Some(i), text));
            if row.inner.clicked() {
                picked = Some(v.clone());
            }
        }
    });
    if typing.is_none() && (picked.is_some() || ui.input(|i| i.key_pressed(egui::Key::Escape))) {
        if let Some(f) = at.before {
            ui.memory_mut(|m| m.request_focus(f));
        }
        ui.close();
    }
    let on_row = at.row.is_some();
    ui.data_mut(|d| d.insert_temp(id, at));
    (picked, on_row)
}

/// The drop-down list open on the screen: its field's editor, and whether
/// a row is at hand.
type DropOpen = Option<(egui::Id, bool)>;

fn drop_key() -> egui::Id {
    egui::Id::NULL.with("bc_drop_list")
}

fn drop_now(ctx: &egui::Context) -> DropOpen {
    ctx.data(|d| d.get_temp::<DropOpen>(drop_key())).flatten()
}

fn set_drop(ctx: &egui::Context, open: DropOpen) {
    ctx.data_mut(|d| d.insert_temp(drop_key(), open));
}

/// The list of the drop-down list field edited by `edit` is open.
pub(crate) fn drop_open(ctx: &egui::Context, edit: egui::Id) -> bool {
    drop_now(ctx).is_some_and(|d| d.0 == edit)
}

/// A drop-down list is on the screen (one whose field is gone is not).
pub(crate) fn drop_shown(ctx: &egui::Context) -> bool {
    drop_now(ctx).is_some_and(|d| ctx.memory(|m| m.has_focus(d.0)))
}

/// Return picks the open list's row at hand: it does not leave the field.
pub(crate) fn drop_takes_return(ctx: &egui::Context) -> bool {
    drop_now(ctx).is_some_and(|d| d.1 && ctx.memory(|m| m.has_focus(d.0)))
}

/// `edit` has the keyboard without its list having to open.
pub(crate) fn drop_entered(ctx: &egui::Context, edit: egui::Id) {
    ctx.data_mut(|d| d.insert_temp(edit.with("drop_in"), true));
}

/// Before the editor `edit` of a drop-down list: the keys its list takes
/// from the text, only Escape while it is closed.
pub(crate) fn drop_keys(ui: &egui::Ui, edit: egui::Id) -> Vec<egui::Key> {
    use egui::{Key, Modifiers as M};
    if !ui.memory(|m| m.has_focus(edit)) || ui.input(|i| i.modifiers.any()) {
        return Vec::new();
    }
    let open = drop_open(ui.ctx(), edit);
    let keys = [
        Key::Escape,
        Key::ArrowDown,
        Key::ArrowUp,
        Key::PageDown,
        Key::PageUp,
        Key::Home,
        Key::End,
        Key::Enter,
    ];
    ui.input_mut(|i| {
        keys.into_iter()
            .filter(|k| (open || *k == Key::Escape) && i.consume_key(M::NONE, *k))
            .collect()
    })
}

/// After the editor `edit` of a drop-down list (its answer `r`, in `field`,
/// field flags `flags`): its list below, opened by entering the field, or
/// by the arrow of « Include arrow to show and hide list » (Escape does
/// both); a click in the entered field closes it. `list` is read only
/// while it is open. The field keeps the keyboard: `keys` ([`drop_keys`])
/// move in the list, and `typed` text puts its first match at hand. The
/// value picked. `more`: the items after the values, whether one was
/// chosen.
// 🔸 Whether FileMaker narrows the list or follows the typing in it was not
// observed: it follows.
pub(crate) fn drop_list(
    ui: &mut egui::Ui,
    r: &egui::Response,
    (edit, field, flags): (egui::Id, Rect, u64),
    (list, s): (&crate::memo::Items, &str),
    (keys, typed): (&[egui::Key], bool),
    more: impl FnOnce(&mut egui::Ui) -> bool,
) -> Option<String> {
    use fmp12::layouts::field_flags as ff;
    let ctx = ui.ctx().clone();
    let get = |k: &str| ctx.data(|d| d.get_temp::<bool>(edit.with(k)));
    let put = |k: &str, v: bool| {
        ctx.data_mut(|d| {
            d.insert_temp(edit.with(k), v);
        })
    };
    let has = || ctx.memory(|m| m.has_focus(edit));
    let (pressed, released) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.any_released()));
    let was = get("drop_in") == Some(true);
    let icon = (flags & ff::ARROW != 0).then(|| arrow_icon(ui.painter(), field));
    let on_icon = icon.is_some_and(|b| ctx.pointer_latest_pos().is_some_and(|p| b.contains(p)));
    // A press in the list or on the arrow leaves the field no more than its
    // keys do.
    if was && !has() && (pressed || released) && (on_icon || get("drop_over") == Some(true)) {
        ctx.memory_mut(|m| m.request_focus(edit));
    }
    let read = drop_open(&ctx, edit);
    let mut open = read;
    if has() {
        // Escape is the list's.
        let filter = egui::EventFilter {
            tab: flags & ff::FO_NEXT_TAB == 0,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        };
        ctx.memory_mut(|m| m.set_focus_lock_filter(edit, filter));
        // (Back after an alert: as it was.)
        open |= !was && icon.is_none() && get("refocus").is_none();
        // Auto-complete: the suggestions are the list's, one without arrow
        // nor second field.
        let auto = flags & ff::AUTO_COMPLETE != 0 && icon.is_none() && list.1.is_empty();
        open |= typed && auto;
        if keys.contains(&egui::Key::Escape) {
            open = !open;
        }
        if r.clicked() && get("drop_pressed_in") == Some(true) {
            open = false;
        }
    }
    if pressed && r.contains_pointer() {
        put("drop_pressed_in", was);
    }
    if let Some(b) = icon {
        let i = ui.interact(b, edit.with("drop_arrow"), egui::Sense::click());
        i.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Show List")));
        if i.clicked() {
            open = !open;
            ctx.memory_mut(|m| m.request_focus(edit));
        }
    }
    put("drop_in", has());
    if !(open && has()) {
        if read {
            set_drop(&ctx, None);
        }
        put("drop_over", false);
        return None;
    }
    if !read {
        // Its values are read, and it is shown, from the next frame on.
        set_drop(&ctx, Some((edit, false)));
        put("drop_typed", typed);
        ctx.request_repaint();
        return None;
    }
    let typed = typed || get("drop_typed") == Some(true);
    put("drop_typed", false);
    let at = crate::phone::to_global(ui) * field;
    let below = ctx.content_rect().bottom() - at.bottom();
    let (pivot, pos) = if below < 210.0 && at.top() > below {
        (egui::Align2::LEFT_BOTTOM, at.left_top())
    } else {
        (egui::Align2::LEFT_TOP, at.left_bottom())
    };
    let shown = egui::Area::new(edit.with("drop"))
        .order(egui::Order::Foreground)
        .pivot(pivot)
        .fixed_pos(pos)
        .show(&ctx, |ui| {
            let frame = egui::Frame::popup(ui.style());
            let width = field.width() - frame.total_margin().sum().x;
            frame
                .show(ui, |ui| {
                    ui.set_width(width.max(20.0));
                    // (An area keeps the height it had.)
                    ui.set_max_height(260.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                        let rows = egui::ScrollArea::vertical()
                            .max_height(200.0)
                            .show(ui, |ui| {
                                let label = |v: &String| list.1.get(v).unwrap_or(v).clone();
                                list_rows(ui, list, s, Some((keys, typed.then_some(s))), label)
                            });
                        (rows.inner, more(ui))
                    })
                    .inner
                })
                .inner
        });
    let ((picked, on_row), other) = shown.inner;
    put("drop_over", shown.response.contains_pointer());
    let done = other || picked.is_some() || keys.contains(&egui::Key::Enter);
    set_drop(&ctx, (!done).then_some((edit, on_row)));
    if done {
        put("drop_over", false);
        ctx.request_repaint();
    }
    picked
}

/// The arrow of « Include arrow to show and hide list », at the right of
/// field `r`; its place.
fn arrow_icon(painter: &egui::Painter, r: Rect) -> Rect {
    let b = Rect::from_center_size(r.right_center() - Vec2::new(8.0, 0.0), Vec2::new(8.0, 4.0));
    let s = egui::Stroke::new(1.5, egui::Color32::from_gray(100));
    painter.line_segment([b.left_top(), b.center_bottom()], s);
    painter.line_segment([b.center_bottom(), b.right_top()], s);
    b.expand(5.0)
}

/// The items « Other… » and « Edit… » after the `values` of the open list
/// of control `id` on value `s`; whether one was chosen (its dialog opens).
pub(crate) fn more_items(
    ui: &mut egui::Ui,
    id: egui::Id,
    (other, edit): (bool, bool),
    (values, s): (&[String], &str),
) -> bool {
    if other || edit {
        ui.separator();
    }
    let mut chosen = false;
    if other && ui.selectable_label(false, item(Ask::Other)).clicked() {
        let known = values.iter().any(|v| v == s);
        let cur = if known { String::new() } else { s.to_string() };
        open(ui.ctx(), id, Ask::Other, cur);
        chosen = true;
    }
    if edit && ui.selectable_label(false, item(Ask::EditValues)).clicked() {
        open(ui.ctx(), id, Ask::EditValues, values.join("\n"));
        chosen = true;
    }
    chosen
}

/// The two dialogs of "Other…" and "Edit…", keyed by the control's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Ask {
    /// "Allow entry of other values" (`field_flags::OTHER`).
    Other,
    /// "Allow editing of value list" (`field_flags::EDIT_VALUES`).
    EditValues,
}

/// The menu item that opens `ask`.
pub(crate) fn item(ask: Ask) -> &'static str {
    t(match ask {
        Ask::Other => "Other…",
        Ask::EditValues => "Edit…",
    })
}

/// Opens the dialog `ask` of control `id` on `text` (lines = values).
pub(crate) fn open(ctx: &egui::Context, id: egui::Id, ask: Ask, text: String) {
    ctx.data_mut(|d| d.insert_temp(id.with(ask), text));
}

/// Shows the dialog `ask` of control `id` while it is open; the typed
/// text, one value per line (`\r`-separated), once OK is clicked.
pub(crate) fn dialog(ctx: &egui::Context, id: egui::Id, ask: Ask) -> Option<String> {
    let key = id.with(ask);
    let mut text = ctx.data(|d| d.get_temp::<String>(key))?;
    let mut done = None;
    egui::Modal::new(key.with("modal")).show(ctx, |ui| {
        ui.set_min_width(260.0);
        ui.heading(t(match ask {
            Ask::Other => "Other",
            Ask::EditValues => "Edit Value List",
        }));
        let rows = if ask == Ask::Other { 3 } else { 8 };
        ui.add(egui::TextEdit::multiline(&mut text).desired_rows(rows));
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                done = Some(true);
            }
            if ui.button(t("Cancel")).clicked() {
                done = Some(false);
            }
        });
    });
    match done {
        None => {
            ctx.data_mut(|d| d.insert_temp(key, text));
            None
        }
        Some(ok) => {
            ctx.data_mut(|d| d.remove::<String>(key));
            let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
            ok.then(|| lines.join("\r"))
        }
    }
}

/// The field text after the "Other…" dialog of a checkbox set: the list
/// values checked, then the typed ones; of a radio set: the typed value.
pub(crate) fn with_other(display: u64, current: &str, values: &[String], typed: &str) -> String {
    if display != 3 {
        return typed.split('\r').next().unwrap_or_default().to_string();
    }
    let mut out: Vec<&str> = current
        .split('\r')
        .filter(|x| values.iter().any(|v| v == x))
        .collect();
    out.extend(typed.split('\r').filter(|x| !x.is_empty()));
    out.join("\r")
}

/// The field's values that are not in the value list (what "Other…" shows).
pub(crate) fn others(current: &str, values: &[String]) -> String {
    current
        .split('\r')
        .filter(|x| !x.is_empty() && !values.iter().any(|v| v == x))
        .collect::<Vec<_>>()
        .join("\n")
}

/// LAY-08 v1.2 §2.7: the places of a set's items in `r` (see
/// [`print::set_cells`]), each item's rect running from its box to the
/// end of its text; the caller clips them at `r`.
fn set_places(p: &egui::Painter, lk: &Look, r: Rect, items: &[&str]) -> Vec<(usize, Rect)> {
    let widths: Vec<f64> = items
        .iter()
        .map(|v| {
            let g = p.layout_no_wrap((*v).to_string(), lk.font(), lk.color);
            f64::from(g.size().x)
        })
        .collect();
    let pitch = print::set_pitch(f64::from(lk.font().size));
    print::set_cells(f64::from(r.width()), f64::from(r.height()), pitch, &widths)
        .into_iter()
        .map(|(i, x, y)| {
            let at = r.min + Vec2::new(x as f32, y as f32);
            let w = print::SET_BOX + widths[i];
            (
                i,
                Rect::from_min_size(at, Vec2::new(w as f32, pitch as f32)),
            )
        })
        .collect()
}

/// A child of `ui` clipped to `r` whose checkboxes and radio buttons put
/// their text [`print::SET_BOX`] after the box's left edge, on one line.
fn set_ui(ui: &mut egui::Ui, r: Rect) -> egui::Ui {
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r));
    c.set_clip_rect(r.intersect(ui.clip_rect()));
    c.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let s = c.spacing_mut();
    s.icon_spacing = print::SET_BOX as f32 - s.icon_width;
    c
}

/// A checkbox set (`display` 3) or radio button set (4) of `values` in
/// `r`, laid out as LAY-08 v1.2 §2.7 has it ([`set_places`]). Returns the
/// field's new text when the user clicks one. With `other`
/// (`field_flags::OTHER`) an "Other…" item comes last, on when the field
/// holds values that are not in the list; it opens the [`Ask::Other`]
/// dialog of `other`'s id.
pub(crate) fn value_set(
    ui: &mut egui::Ui,
    lk: &Look,
    r: Rect,
    display: u64,
    values: &[String],
    current: &str,
    other: Option<egui::Id>,
) -> Option<String> {
    if values.is_empty() && other.is_none() {
        return None;
    }
    let mut items: Vec<&str> = values.iter().map(String::as_str).collect();
    if other.is_some() {
        items.push(item(Ask::Other));
    }
    let places = set_places(ui.painter(), lk, r, &items);
    let mut c = set_ui(ui, r);
    let mut picked = None;
    for (i, cell) in places {
        let text = RichText::new(items[i]).font(lk.font()).color(lk.color);
        let (on, is_other) = match values.get(i) {
            Some(v) => (current.split('\r').any(|x| x == v), false),
            None => (!others(current, values).is_empty(), true),
        };
        let clicked = if display == 3 {
            let mut b = on;
            c.put(cell, egui::Checkbox::new(&mut b, text)).clicked()
        } else {
            c.put(cell, egui::RadioButton::new(on, text)).clicked()
        };
        if !clicked {
            continue;
        }
        if is_other {
            if let Some(id) = other {
                open(c.ctx(), id, Ask::Other, others(current, values));
            }
        } else {
            let v = &values[i];
            picked = Some(if display == 3 {
                toggle(current, values, v)
            } else {
                v.clone()
            });
        }
    }
    picked
}

/// LAY-08 v1.2 §2.7: a set drawn, not entered (Layout mode, Preview):
/// the boxes of `values` with those in `current` marked, clipped at `r`.
pub(crate) fn paint_set(
    painter: &egui::Painter,
    lk: &Look,
    r: Rect,
    display: u64,
    values: &[String],
    current: &str,
) {
    let items: Vec<&str> = values.iter().map(String::as_str).collect();
    let p = painter.with_clip_rect(r.intersect(painter.clip_rect()));
    let side = (lk.font().size * 0.75).round();
    let ink = egui::Stroke::new(1.0, lk.color);
    for (i, cell) in set_places(&p, lk, r, &items) {
        let on = current.split('\r').any(|x| x == items[i]);
        let b = Rect::from_min_size(
            cell.min + Vec2::new(2.0, ((cell.height() - side) / 2.0).round()),
            Vec2::splat(side),
        );
        if display == 3 {
            p.rect_stroke(b, 1.0, ink, egui::StrokeKind::Inside);
            if on {
                let q = side / 4.0;
                p.line(
                    vec![
                        b.left_center() + Vec2::new(q * 0.8, 0.0),
                        b.center_bottom() + Vec2::new(-side * 0.08, -q),
                        b.right_top() + Vec2::new(-q * 0.8, q),
                    ],
                    ink,
                );
            }
        } else {
            p.circle_stroke(b.center(), side / 2.0, ink);
            if on {
                p.circle_filled(b.center(), side / 4.0, lk.color);
            }
        }
        let g = p.layout_no_wrap(items[i].to_string(), lk.font(), lk.color);
        let at = egui::pos2(
            cell.min.x + print::SET_BOX as f32,
            cell.center().y - g.size().y / 2.0,
        );
        p.galley(at, g, lk.color);
    }
}

/// The checked values once `v` is toggled: value-list order first, then
/// the values that are not in the list, as they were.
pub(crate) fn toggle(current: &str, values: &[String], v: &str) -> String {
    let mut cur: Vec<&str> = current.split('\r').filter(|x| !x.is_empty()).collect();
    if cur.contains(&v) {
        cur.retain(|x| *x != v);
    } else {
        cur.push(v);
    }
    let mut out: Vec<&str> = Vec::new();
    for x in values.iter().map(String::as_str) {
        if cur.contains(&x) && !out.contains(&x) {
            out.push(x);
        }
    }
    out.extend(cur.iter().filter(|x| !values.iter().any(|v| v == *x)));
    out.join("\r")
}

/// The month grid of a drop-down calendar below `field`, on the month of
/// `day` (else today's). Returns the picked day number and whether the
/// pointer is over the calendar.
pub(crate) fn calendar(
    ui: &egui::Ui,
    id: egui::Id,
    field: Rect,
    day: Option<i64>,
) -> (Option<i64>, bool) {
    use calc::value::{civil, day_number, day_of_week};
    let today = calc::functions::builtin_get("CurrentDate").and_then(|v| v.to_date());
    let shown = id.with("month");
    let (mut y, mut m) = ui
        .data(|d| d.get_temp::<(i64, i64)>(shown))
        .unwrap_or_else(|| {
            let (y, m, _) = civil(day.or(today).unwrap_or_else(|| day_number(2026, 1, 1)));
            (y, m)
        });
    let mut picked = None;
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(crate::phone::to_global(ui) * field.left_bottom())
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button("<").clicked() {
                        (y, m) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
                    }
                    ui.label(format!("{} {y}", crate::tr(MONTHS[(m - 1) as usize])));
                    if ui.small_button(">").clicked() {
                        (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                    }
                });
                let first = day_number(y, m, 1);
                let next = if m == 12 {
                    day_number(y + 1, 1, 1)
                } else {
                    day_number(y, m + 1, 1)
                };
                // In the system's language (LAY-03 v1.13 V73): French weeks
                // start on Monday, `lun.` … `dim.`.
                let (heads, week_start) = if crate::i18n::french() {
                    (["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."], 2)
                } else {
                    (["S", "M", "T", "W", "T", "F", "S"], 1)
                };
                egui::Grid::new(id.with("grid"))
                    .spacing([2.0, 2.0])
                    .show(ui, |ui| {
                        for d in heads {
                            ui.label(d);
                        }
                        ui.end_row();
                        for _ in 0..(day_of_week(first) - week_start).rem_euclid(7) {
                            ui.label("");
                        }
                        for d in first..next {
                            let label = (d - first + 1).to_string();
                            if ui.selectable_label(Some(d) == day, label).clicked() {
                                picked = Some(d);
                            }
                            if day_of_week(d) == (week_start + 5) % 7 + 1 {
                                ui.end_row();
                            }
                        }
                    });
                // « Aujourd'hui : 06/12/2026 »: the system's words and date
                // form, under the file's settings too (LAY-03 v1.14 V77).
                if let Some(t) = today {
                    let system = calc::Context::system_locale(&calc::MemoryContext::default());
                    let date = calc::value::to_cal(&calc::Value::Date(t)).to_text(system);
                    ui.label(format!("{}{date}", crate::tr("Today: ")));
                }
            })
        });
    ui.data_mut(|d| d.insert_temp(shown, (y, m)));
    if picked.is_some() {
        ui.data_mut(|d| d.remove_temp::<(i64, i64)>(shown));
    }
    (picked, area.response.contains_pointer())
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The calendar icon at the right of a drop-down calendar's content area.
pub(crate) fn calendar_icon(painter: &egui::Painter, r: Rect, color: egui::Color32) -> Rect {
    let b = Rect::from_center_size(
        r.right_center() - Vec2::new(8.0, 0.0),
        Vec2::new(11.0, 10.0),
    );
    let s = egui::Stroke::new(1.0, color);
    painter.rect_stroke(b, 1.0, s, egui::StrokeKind::Inside);
    painter.line_segment(
        [
            b.left_top() + Vec2::new(0.0, 3.0),
            b.right_top() + Vec2::new(0.0, 3.0),
        ],
        s,
    );
    b.expand(3.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn toggle_keeps_value_list_order() {
        let vl: Vec<String> = ["Red", "Green", "Blue"].map(String::from).to_vec();
        assert_eq!(super::toggle("", &vl, "Blue"), "Blue");
        assert_eq!(super::toggle("Blue", &vl, "Red"), "Red\rBlue");
        assert_eq!(super::toggle("Red\rBlue", &vl, "Red"), "Blue");
        assert_eq!(super::toggle("x\rBlue", &vl, "Green"), "Green\rBlue\rx");
    }

    /// "Other…": the values outside the list are what the dialog edits.
    #[test]
    fn other_values() {
        let vl: Vec<String> = ["Red", "Green"].map(String::from).to_vec();
        assert_eq!(super::others("Red\rx\ry", &vl), "x\ny");
        assert_eq!(super::with_other(3, "Red\rx", &vl, "z\rw"), "Red\rz\rw");
        assert_eq!(super::with_other(4, "Red", &vl, "z\rw"), "z");
    }

    /// LAY-08 v1.2 §2.7 as Browse, Layout and Preview place a set's items:
    /// 24 pt rows at 16 pt (at least one), down the columns first, each
    /// column as wide as its widest item; a column past the edge left out.
    #[test]
    fn set_places_follow_lay08() {
        use eframe::egui::{self, Rect, pos2, vec2};
        let ctx = egui::Context::default();
        let lk = crate::look::Look {
            font_size: 16.0,
            ..Default::default()
        };
        let five = ["Un", "Deux", "Trois", "Quatre", "Cinq"];
        let mut out = Vec::new();
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            let p = ui.painter();
            for (w, h) in [(253.0, 60.0), (253.0, 21.0), (100.0, 120.0), (30.0, 21.0)] {
                let r = Rect::from_min_size(pos2(10.0, 10.0), vec2(w, h));
                out.push(super::set_places(p, &lk, r, &five));
            }
        });
        frame.textures_delta.clear();
        let at = |v: &Vec<(usize, Rect)>| -> Vec<(usize, f32, f32)> {
            v.iter()
                .map(|(i, r)| (*i, r.left() - 10.0, r.top() - 10.0))
                .collect()
        };
        // 253 × 60: two rows, `Un Trois Cinq` / `Deux Quatre`.
        let k04 = at(&out[0]);
        assert_eq!(
            k04.iter().map(|x| (x.0, x.2)).collect::<Vec<_>>(),
            [(0, 0.0), (1, 24.0), (2, 0.0), (3, 24.0), (4, 0.0)]
        );
        // The second column starts after the wider of `Un`, `Deux`.
        assert_eq!(k04[2].1, out[0][1].1.width() + print::SET_GAP as f32);
        // 253 × 21: one row (21 < 24 still gives one).
        assert!(at(&out[1]).iter().all(|x| x.2 == 0.0));
        // 100 × 120: one column of five.
        assert!(at(&out[2]).iter().all(|x| x.1 == 0.0));
        assert_eq!(out[2].len(), 5);
        // 30 × 21: the second column starts past the edge, left out.
        assert_eq!(at(&out[3]).iter().map(|x| x.0).collect::<Vec<_>>(), [0]);
    }
}
