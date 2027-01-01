//! Browse/Find mode widgets of the field control styles that are not an
//! edit box or a list: checkbox sets, radio button sets and the drop-down
//! calendar (FORMAT.md §10, field 8.5).

use eframe::egui::{self, Rect, RichText, Vec2};

use calc::collate::{Language, primary};

use crate::look::Look;
use crate::memo::Texts;

pub(crate) use print::objects::{bullets, concealed};

pub fn t(key: &'static str) -> &'static str {
    if !crate::i18n::french() {
        return key;
    }
    match key {
        "Other…" => "Autre…",
        "Edit…" => "Modifier…",
        "Edit Value List" => "Modifier la liste de valeurs",
        "Cancel" => "Annuler",
        "Show List" => "Afficher la liste",
        "<no values defined>" => "<aucune valeur définie>",
        k => k,
    }
}

/// What an open list gives: a value, or one of the rows after the values.
pub(crate) enum Pick {
    Value(String),
    Ask(Ask),
}

type Sorted = Vec<(Vec<u8>, usize)>;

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
    /// The values' collation keys in order, with their rows: made at the
    /// first key typed.
    sorted: Option<std::sync::Arc<Sorted>>,
    /// What had the keyboard before, given back after a choice by keyboard.
    before: Option<egui::Id>,
}

/// The events an open list takes; under a text field (`field`), all that
/// would change its text too.
fn list_events(ui: &egui::Ui, field: bool) -> Vec<egui::Event> {
    use egui::{Event, Key};
    let mut out = Vec::new();
    ui.input_mut(|i| {
        i.events.retain(|e| {
            let mine = match e {
                Event::Text(_) | Event::Ime(_) => true,
                Event::Cut | Event::Paste(_) => field,
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => match key {
                    Key::Backspace | Key::Delete => field,
                    Key::Escape | Key::Tab => field && modifiers.is_none(),
                    Key::ArrowDown
                    | Key::ArrowUp
                    | Key::PageDown
                    | Key::PageUp
                    | Key::Home
                    | Key::End
                    | Key::Enter => modifiers.is_none(),
                    _ => false,
                },
                _ => false,
            };
            if mine {
                out.push(e.clone());
            }
            !mine
        });
    });
    out
}

/// The rows of an open drop-down list or pop-up menu, `label` giving what
/// each value shows, then the items `more`; the row picked. Only the rows
/// in sight are drawn. The field's value `current` is at hand when the list
/// opens; the arrow, page, Home and End keys move, Enter picks.
///
/// `typing`: a drop-down list, under a text field that keeps the keyboard:
/// the events it left to the list and the file's language. LAY-15 §2.3:
/// typing goes to the first value, in alphabetical order, at or after what
/// is typed, else to the last one. A pop-up menu checks its current value
/// and (🔸 its keyboard was not observed) goes to the first value starting
/// with what is typed. `longest`: the longest text `label` gives.
pub(crate) fn list_rows(
    ui: &mut egui::Ui,
    (values, longest): (&[String], &str),
    current: &str,
    typing: Option<(&[egui::Event], Language)>,
    more: &[Ask],
    label: impl Fn(&String) -> String,
) -> Option<Pick> {
    let n = values.len() + more.len();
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
    // Values gone while it is open (a script, another window).
    at.row = at.row.filter(|r| *r < n);
    at.sorted = at.sorted.filter(|s| s.len() == values.len());

    if typing.is_none() {
        // Room for the check mark.
        ui.spacing_mut().button_padding.x += 14.0;
    }
    let space = ui.spacing().item_spacing.y;
    let pad = ui.spacing().button_padding;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let line = ui.text_style_height(&egui::TextStyle::Button) + 2.0 * pad.y;
    let step = line.max(ui.spacing().interact_size.y) + space;
    let one_line = |s: &str| s.replace(['\r', '\n'], " ");
    let widest = std::iter::once(longest)
        .chain(more.iter().map(|a| item(*a)))
        .map(|s| {
            let p = ui.painter();
            let g = p.layout_no_wrap(one_line(s), font.clone(), egui::Color32::BLACK);
            g.size().x
        })
        .fold(0.0, f32::max);
    let width = (widest + 2.0 * pad.x).max(ui.available_width());
    let clip = ui.clip_rect();

    let (mut picked, was) = (None, at.row);
    let events = match typing {
        Some((events, _)) => events.to_vec(),
        // Not while a widget of the list has the keyboard (Tab).
        None if ui.memory(|m| m.focused()).is_none() => {
            let events = list_events(ui, false);
            if !events.is_empty() {
                // (egui gives a widget nearby the keyboard on an arrow.)
                ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            }
            events
        }
        None => Vec::new(),
    };
    for e in events {
        use egui::{Event, ImeEvent, Key};
        match e {
            Event::Text(t) | Event::Ime(ImeEvent::Commit(t)) => {
                // 🔸 The exact pause that starts a new search.
                if now - at.typed_at >= 1.0 {
                    at.typed.clear();
                }
                at.typed.push_str(&t);
                at.typed_at = now;
                if let Some((_, lang)) = typing {
                    let sorted = at.sorted.get_or_insert_with(|| {
                        let key = |(i, v)| (primary(lang, &label(v)), i);
                        let mut all: Sorted = values.iter().enumerate().map(key).collect();
                        all.sort();
                        all.into()
                    });
                    let want = primary(lang, &at.typed);
                    let to = sorted.partition_point(|k| k.0 < want);
                    let last = values.len().checked_sub(1);
                    at.row = sorted.get(to).map(|k| k.1).or(last);
                } else {
                    let typed = at.typed.to_lowercase();
                    let starts = |v: &String| label(v).to_lowercase().starts_with(&typed);
                    at.row = values.iter().position(starts).or(at.row);
                }
            }
            Event::Key {
                key: Key::Enter, ..
            } => {
                picked = at.row;
                break;
            }
            Event::Key { key, .. } if n > 0 => {
                let page = (clip.height() / step).max(1.0) as usize;
                let row = at.row.unwrap_or(0);
                let to = match key {
                    Key::ArrowDown => at.row.map_or(0, |r| r + 1),
                    Key::ArrowUp => row.saturating_sub(1),
                    Key::PageDown => row + page,
                    Key::PageUp => row.saturating_sub(page),
                    Key::Home => 0,
                    Key::End => n,
                    _ => continue,
                };
                at.row = Some(to.min(n - 1));
            }
            _ => {}
        }
    }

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
        for i in first..end {
            let value = values.get(i);
            let text = match value {
                Some(v) => one_line(&label(v)),
                None => item(more[i - values.len()]).to_string(),
            };
            // Named by its place: scrolling keeps a pressed row's id.
            let row = ui.push_id(i, |ui| ui.selectable_label(at.row == Some(i), text));
            if row.inner.clicked() {
                picked = Some(i);
            }
            if typing.is_none() && value.is_some_and(|v| v == current) {
                let c = row.inner.rect.left_center() + Vec2::new(9.0, 0.0);
                let points = [(-4.0, 0.0), (-1.0, 3.0), (4.0, -4.0)];
                let points = points.map(|(x, y)| c + Vec2::new(x, y)).to_vec();
                let s = egui::Stroke::new(1.5, ui.visuals().text_color());
                ui.painter().line(points, s);
            }
        }
    });
    if typing.is_none() && (picked.is_some() || ui.input(|i| i.key_pressed(egui::Key::Escape))) {
        if let Some(f) = at.before {
            ui.memory_mut(|m| m.request_focus(f));
        }
        ui.close();
    }
    ui.data_mut(|d| d.insert_temp(id, at));
    picked.map(|i| match values.get(i) {
        Some(v) => Pick::Value(v.clone()),
        None => Pick::Ask(more[i - values.len()]),
    })
}

/// Holds the editor of the drop-down list open on the screen.
fn drop_key() -> egui::Id {
    egui::Id::NULL.with("bc_drop_list")
}

/// The list of the drop-down list field edited by `edit` is open.
pub(crate) fn drop_open(ctx: &egui::Context, edit: egui::Id) -> bool {
    ctx.data(|d| d.get_temp(drop_key())) == Some(edit)
}

/// A drop-down list is on the screen (one whose field is gone is not):
/// Return is the list's.
pub(crate) fn drop_shown(ctx: &egui::Context) -> bool {
    let open = ctx.data(|d| d.get_temp::<egui::Id>(drop_key()));
    open.is_some_and(|e| ctx.memory(|m| m.has_focus(e)))
}

/// `edit` gets the keyboard from the creation row its value was picked in:
/// its list does not open, and it is left once it is entered.
pub(crate) fn drop_picked(ctx: &egui::Context, edit: egui::Id) {
    ctx.data_mut(|d| {
        d.insert_temp(edit.with("drop_in"), true);
        d.insert_temp(edit.with("drop_leave"), true);
    });
}

fn leave_key() -> egui::Id {
    egui::Id::NULL.with("bc_drop_leave")
}

/// LAY-15 §2.4: after a value picked in its list, the field edited by
/// `edit` is left on the next frame as Tab leaves it ([`leaving`]).
pub(crate) fn leave(ctx: &egui::Context, edit: egui::Id) {
    ctx.data_mut(|d| d.insert_temp(leave_key(), edit));
    ctx.request_repaint();
}

/// The editor to leave as Tab does, if it still has the keyboard.
pub(crate) fn leaving(ctx: &egui::Context) -> Option<egui::Id> {
    let edit = ctx.data(|d| d.get_temp::<egui::Id>(leave_key()))?;
    if !ctx.memory(|m| m.has_focus(edit)) {
        return None;
    }
    ctx.data_mut(|d| d.remove::<egui::Id>(leave_key()));
    Some(edit)
}

/// Before the editor `edit` of a drop-down list: what its open list takes
/// from the text. Closed, the field is an edit box.
pub(crate) fn drop_keys(ui: &egui::Ui, edit: egui::Id) -> Vec<egui::Event> {
    if ui.memory(|m| m.has_focus(edit)) && drop_open(ui.ctx(), edit) {
        list_events(ui, true)
    } else {
        Vec::new()
    }
}

/// After the editor `edit` of a drop-down list (its answer `r`, in `field`,
/// field flags `flags`): its list below, then the items `more` (LAY-15
/// §2.2). With « Include arrow to show and hide list » the arrow opens and
/// closes it, `drawn` or not; without, entering the field or a click in it.
/// The arrow is in `own`: `field`, before its box grew with its lines.
/// `list` is read only while it is open. The field keeps the keyboard and its
/// text: `keys` ([`drop_keys`]) are the list's. What was picked, the list
/// closed; the caller leaves the field ([`leave`]).
// 🔸 Clicks in the entered field were not observed: without the arrow they
// open and close the list, with it they close it.
// 🔸 Return with nothing at hand only closes the list, and so does Tab in a
// field where it types a tab.
pub(crate) fn drop_list(
    ui: &mut egui::Ui,
    r: &egui::Response,
    (edit, [field, own], flags, drawn): (egui::Id, [Rect; 2], u64, bool),
    (list, s): (&crate::memo::Items, &str),
    (keys, lang): (&[egui::Event], Language),
    more: &[Ask],
) -> Option<Pick> {
    use egui::{Event, Key};
    use fmp12::layouts::field_flags as ff;
    let ctx = ui.ctx().clone();
    let get = |k: &str| ctx.data(|d| d.get_temp::<bool>(edit.with(k)));
    let put = |k: &str, v: bool| {
        ctx.data_mut(|d| {
            d.insert_temp(edit.with(k), v);
        })
    };
    let has = || ctx.memory(|m| m.has_focus(edit));
    let close = || ctx.data_mut(|d| d.remove::<egui::Id>(drop_key()));
    let select = || crate::select_all_text(&ctx, edit, s.chars().count());
    let (pressed, released) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.any_released()));
    let was = get("drop_in") == Some(true);
    let icon = (flags & ff::ARROW != 0).then(|| arrow_icon(ui.painter(), own, drawn));
    let on_icon = icon.is_some_and(|b| ctx.pointer_latest_pos().is_some_and(|p| b.contains(p)));
    // A press in the list or on the arrow leaves the field no more than its
    // keys do.
    if was && !has() && (pressed || released) && (on_icon || get("drop_over") == Some(true)) {
        ctx.memory_mut(|m| m.request_focus(edit));
    }
    let read = drop_open(&ctx, edit);
    let mut open = read;
    if has() {
        if !was {
            // (One it was not left for, a trigger's script in the way.)
            ctx.data_mut(|d| d.remove::<egui::Id>(leave_key()));
        }
        if get("drop_leave") == Some(true) {
            put("drop_leave", false);
            leave(&ctx, edit);
        }
        // (Back after an alert: as it was.)
        open |= !was && icon.is_none() && get("refocus").is_none();
        let is = |e: &Event, k| matches!(e, Event::Key { key, .. } if *key == k);
        if (keys.iter()).any(|e| is(e, Key::Escape) || is(e, Key::Tab)) {
            open = false;
            select();
        }
        if r.clicked() {
            if get("drop_pressed_in") == Some(true) {
                open = icon.is_none() && !open;
            } else if open {
                select();
            }
        }
    }
    if pressed && r.contains_pointer() {
        put("drop_pressed_in", was);
    }
    if let Some(b) = icon {
        // (Not one of Tab's stops.)
        let i = ui.interact(b, edit.with("drop_arrow"), egui::Sense::CLICK);
        i.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Show List")));
        if i.clicked() {
            open = !open;
            ctx.memory_mut(|m| m.request_focus(edit));
        }
    }
    put("drop_in", has());
    if !(open && has()) {
        if read {
            close();
        }
        put("drop_over", false);
        return None;
    }
    // Escape is the list's.
    let filter = egui::EventFilter {
        tab: flags & ff::FO_NEXT_TAB == 0,
        horizontal_arrows: true,
        vertical_arrows: true,
        escape: true,
    };
    ctx.memory_mut(|m| m.set_focus_lock_filter(edit, filter));
    if !read {
        // Its values are read, and it is shown, from the next frame on.
        ctx.data_mut(|d| d.insert_temp(drop_key(), edit));
        select();
        ctx.request_repaint();
        return None;
    }
    let at = crate::phone::to_global(ui) * field;
    let screen = ctx.content_rect();
    let (above, below) = (at.top() - screen.top(), screen.bottom() - at.bottom());
    let (pivot, pos, room) = if below < 210.0 && above > below {
        (egui::Align2::LEFT_BOTTOM, at.left_top(), above)
    } else {
        (egui::Align2::LEFT_TOP, at.left_bottom(), below)
    };
    // 🔸 A list taller than the window scrolls.
    let room = (room - 16.0).max(60.0);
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
                    ui.set_max_height(room);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(room)
                            .show(ui, |ui| {
                                let label = |v: &String| list.1.get(v).unwrap_or(v).clone();
                                let rows = (&list.0[..], &*list.2);
                                list_rows(ui, rows, s, Some((keys, lang)), more, label)
                            })
                            .inner
                    })
                    .inner
                })
                .inner
        });
    let picked = shown.inner;
    put("drop_over", shown.response.contains_pointer());
    let enter = |e: &Event| {
        matches!(
            e,
            Event::Key {
                key: Key::Enter,
                ..
            }
        )
    };
    if picked.is_some() || keys.iter().any(enter) {
        close();
        put("drop_over", false);
        ctx.request_repaint();
    }
    picked
}

/// The arrow of « Include arrow to show and hide list », at the right of
/// field `r`, where it is `drawn`; its place.
pub(crate) fn arrow_icon(painter: &egui::Painter, r: Rect, drawn: bool) -> Rect {
    let b = Rect::from_center_size(r.right_center() - Vec2::new(8.0, 0.0), Vec2::new(8.0, 4.0));
    if drawn {
        let s = egui::Stroke::new(1.5, egui::Color32::from_gray(100));
        painter.line_segment([b.left_top(), b.center_bottom()], s);
        painter.line_segment([b.center_bottom(), b.right_top()], s);
    }
    b.expand(5.0)
}

/// What of `value` follows the text `typed`, case ignored; `None` when it
/// does not start with it.
fn rest_of<'a>(value: &'a str, typed: &str) -> Option<&'a str> {
    let mut rest = value.chars();
    for c in typed.chars() {
        let v = rest.next()?;
        if !v.to_lowercase().eq(c.to_lowercase()) {
            return None;
        }
    }
    Some(rest.as_str())
}

/// LAY-15 §2.5, *Auto-complete using value list*: the text `s` just typed
/// in the editor `edit` of a closed list, completed with the first value of
/// `list`, in its order, that starts with it, an exact one first: the text
/// to show, and that value. `form`: a value as the editor writes it.
pub(crate) fn completion(
    ui: &egui::Ui,
    edit: egui::Id,
    list: &crate::memo::Items,
    s: &str,
    form: impl Fn(&String) -> String,
) -> Option<(String, String)> {
    use egui::{Event, ImeEvent, Key};
    // Not what Backspace left.
    let typed = ui.input(|i| {
        let mut events = i.events.iter().rev();
        events.find_map(|e| match e {
            Event::Text(_) | Event::Ime(ImeEvent::Commit(_)) => Some(true),
            Event::Key {
                key: Key::Backspace | Key::Delete,
                pressed: true,
                ..
            } => Some(false),
            _ => None,
        })
    });
    let at_end = crate::editing::selection(ui.ctx(), edit) == (s.chars().count(), 0);
    if s.is_empty() || typed != Some(true) || !at_end {
        return None;
    }
    let mut first = None;
    for value in list.0.iter().map(form) {
        match rest_of(&value, s) {
            Some("") => return Some((s.to_string(), value)),
            Some(rest) if first.is_none() => first = Some((format!("{s}{rest}"), value)),
            _ => {}
        }
    }
    first
}

/// The text of `edit` is `done`'s ([`completion`]) after `typed` characters:
/// the rest is selected, for the next key to replace it.
pub(crate) fn completed(ctx: &egui::Context, edit: egui::Id, typed: usize, done: (String, String)) {
    use egui::text::{CCursor, CCursorRange};
    let mut st = egui::TextEdit::load_state(ctx, edit).unwrap_or_default();
    let end = CCursor::new(done.0.chars().count());
    let range = CCursorRange::two(CCursor::new(typed), end);
    st.cursor.set_char_range(Some(range));
    st.store(ctx, edit);
    ctx.data_mut(|d| d.insert_temp(edit.with("completed"), done));
}

/// The value the text `s` of `edit` was completed with, in its own case;
/// once.
pub(crate) fn take_completed(ctx: &egui::Context, edit: egui::Id, s: &str) -> Option<String> {
    let done: Option<(String, String)> = ctx.data_mut(|d| d.remove_temp(edit.with("completed")));
    done.filter(|d| d.0 == s).map(|d| d.1)
}

/// Before the editor `edit`: Return accepts the completion of its text `s`
/// and types no line break; the value.
// 🔸 Return after a text that completes nothing is an edit box's.
pub(crate) fn return_completes(ui: &egui::Ui, edit: egui::Id, s: &str) -> Option<String> {
    let none = egui::Modifiers::NONE;
    let done = ui.data(|d| d.get_temp::<(String, String)>(edit.with("completed")));
    let on = ui.memory(|m| m.has_focus(edit)) && done.is_some_and(|d| d.0 == s);
    (on && ui.input_mut(|i| i.consume_key(none, egui::Key::Enter)))
        .then(|| take_completed(ui.ctx(), edit, s))?
}

/// The button of the pop-up menu `id`.
pub(crate) fn pop_button(id: egui::Id) -> egui::Id {
    id.with("list_button")
}

/// The menu of the pop-up menu `id` is open, or its button was clicked.
pub(crate) fn pop_open(ctx: &egui::Context, id: egui::Id) -> bool {
    let b = pop_button(id);
    egui::Popup::is_id_open(ctx, b.with("popup"))
        || ctx.read_response(b).is_some_and(|r| r.clicked())
}

/// LAY-15 §2.7: the pop-up menu `id` in `r` on value `s`, with its arrow
/// (`arrow`): its button and its menu, which show the values as `texts` has
/// them, and what was picked in the menu, whose first row lies over the
/// field. `list` is read only while it is open ([`pop_open`], `open`).
pub(crate) fn pop_up(
    ui: &mut egui::Ui,
    lk: &Look,
    (id, r, arrow, open): (egui::Id, Rect, bool, bool),
    (list, texts, s): (&crate::memo::Items, &Texts, &str),
    more: &[Ask],
) -> (egui::Response, Option<Pick>) {
    let label = |v: &String| shown(texts, v).to_string();
    let shown = shown(texts, s);
    let b = pop_button(id);
    let back = b.with("back");
    if ui.data(|d| d.get_temp::<bool>(back)).is_some() {
        // (Not while its dialog is still the top layer.)
        if ui.memory(|m| m.top_modal_layer().is_none()) {
            ui.data_mut(|d| d.remove::<bool>(back));
            ui.memory_mut(|m| m.request_focus(b));
        }
        ui.ctx().request_repaint();
    }
    let resp = ui.interact(r, b, egui::Sense::click());
    let v = *ui.style().interact(&resp);
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let inside = egui::StrokeKind::Inside;
    p.rect(r, v.corner_radius, v.weak_bg_fill, v.bg_stroke, inside);
    let pad = ui.spacing().button_padding.x;
    let at = r.left_center() + Vec2::new(pad, 0.0);
    let line = shown.replace(['\r', '\n'], " ");
    p.text(
        at,
        egui::Align2::LEFT_CENTER,
        line,
        lk.font(),
        v.text_color(),
    );
    arrow_icon(&p, r, arrow);
    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::new(egui::Role::ComboBox);
        info.enabled = ui.is_enabled();
        info.current_text_value = Some(shown.to_string());
        info
    });
    let margin = egui::Frame::popup(ui.style()).total_margin();
    let over = r.left_top() - Vec2::new(0.0, margin.top);
    let over = Rect::from_min_size(over, Vec2::new(r.width(), 0.0));
    let picked = egui::Popup::menu(&resp)
        .id(b.with("popup"))
        .anchor(crate::phone::to_global(ui) * over)
        .gap(0.0)
        .width(r.width())
        .show(|ui| {
            // (Opened some other way.)
            if !open {
                ui.ctx().request_discard("the list's values");
            }
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .max_height(ui.spacing().combo_height)
                .show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    // SCH-06 v1.4 R22, in Find mode: an entry that cannot be
                    // chosen. 🔸 Any other empty list.
                    if list.0.is_empty() && open {
                        let none = egui::Button::new(t("<no values defined>"));
                        ui.add_enabled(false, none);
                    }
                    let all = list.0.iter().map(|v| texts.get(v).unwrap_or(v));
                    let longest = all.max_by_key(|t| t.chars().count());
                    let rows = (&list.0[..], longest.map_or("", String::as_str));
                    list_rows(ui, rows, s, None, more, label)
                })
                .inner
        });
    (resp, picked.and_then(|p| p.inner))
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
pub(crate) fn open(ctx: &egui::Context, id: egui::Id, ask: Ask, text: &str) {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    ctx.data_mut(|d| {
        d.insert_temp(id.with(ask), text);
        d.insert_temp(id.with(ask).with("new"), true);
    });
}

/// Shows the dialog `ask` of control `id` (« Edit… »: of the value list
/// `name`) while it is open; the typed text, its lines `\r`-separated, once
/// OK is clicked.
pub(crate) fn dialog(ctx: &egui::Context, id: egui::Id, ask: Ask, name: &str) -> Option<String> {
    let key = id.with(ask);
    let mut text = ctx.data(|d| d.get_temp::<String>(key))?;
    let mut done = None;
    egui::Modal::new(key.with("modal")).show(ctx, |ui| {
        ui.set_min_width(260.0);
        match ask {
            Ask::Other => ui.heading(t("Other…")),
            Ask::EditValues => {
                ui.heading(format!("{} \"{name}\"", t("Edit Value List")));
                ui.label(crate::tr("Value list"))
            }
        };
        let rows = if ask == Ask::Other { 3 } else { 8 };
        egui::ScrollArea::vertical()
            .max_height(200.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                let ed = egui::TextEdit::multiline(&mut text)
                    .id(key.with("text"))
                    .desired_rows(rows);
                let r = ui.add(ed);
                if (ctx.data_mut(|d| d.remove_temp::<bool>(key.with("new")))).is_some() {
                    crate::set_cursor(ctx, r.id, text.chars().count());
                    r.request_focus();
                }
            });
        ui.horizontal(|ui| {
            if ui.button("OK").clicked() {
                done = Some(true);
            }
            if ui.button(t("Cancel")).clicked() {
                done = Some(false);
            }
        });
    });
    let Some(ok) = done else {
        ctx.data_mut(|d| d.insert_temp(key, text));
        return None;
    };
    ctx.data_mut(|d| d.remove::<String>(key));
    if ask == Ask::Other {
        // LAY-15 §2.7: a pop-up menu keeps the focus.
        ctx.data_mut(|d| d.insert_temp(pop_button(id).with("back"), true));
        return ok.then(|| text.replace('\n', "\r"));
    }
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    ok.then(|| lines.join("\r"))
}

/// The field text after the "Other…" dialog of a checkbox set: the list
/// values checked, then the typed ones; of a radio set: the typed value; of
/// a pop-up menu: the typed text.
pub(crate) fn with_other(display: u64, current: &str, values: &[String], typed: &str) -> String {
    if display == 2 {
        return typed.to_string();
    }
    if display != 3 {
        let mut lines = typed.split('\r').filter(|x| !x.trim().is_empty());
        return lines.next().unwrap_or_default().to_string();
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

/// How the items of a set in `lk` stand.
fn set_item(lk: &Look) -> print::SetItem {
    let size = f64::from(lk.font().size);
    let line = crate::display::line(lk.family.as_deref(), lk.bold, lk.italic, size);
    print::SetItem::new(size, line, lk.item, lk.insets())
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
    let it = set_item(lk);
    print::set_cells(f64::from(r.width()), f64::from(r.height()), &it, &widths)
        .into_iter()
        .map(|(i, x, y)| {
            let at = r.min + Vec2::new(x as f32, y as f32);
            let size = Vec2::new((it.text + widths[i]) as f32, it.pitch as f32);
            (i, Rect::from_min_size(at, size))
        })
        .collect()
}

/// A child of `ui` clipped to `r` whose checkboxes and radio buttons put
/// their text where `it` has it, on one line, and fit into its rows. A box
/// whose side isn't measured leaves a point above and below it.
fn set_ui(ui: &mut egui::Ui, r: Rect, it: &print::SetItem) -> egui::Ui {
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r));
    c.set_clip_rect(r.intersect(ui.clip_rect()));
    c.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let s = c.spacing_mut();
    let inner = s.icon_width_inner / s.icon_width;
    let pitch = it.pitch as f32;
    let own = s.icon_width.min(pitch - 2.0);
    s.icon_width = it.side.map_or(own, |side| side as f32);
    s.icon_width_inner = s.icon_width * inner;
    s.interact_size.y = s.interact_size.y.min(pitch);
    s.icon_spacing = it.text as f32 - s.icon_width;
    c
}

/// A checkbox set (`display` 3) or radio button set (4) of `values`, shown
/// as `texts`, in `r`, laid out as LAY-08 v1.2 §2.7 has it ([`set_places`]).
/// Returns the field's new text when the user clicks one. With `other`
/// (`field_flags::OTHER`) an "Other…" item comes last, on when the field
/// holds values that are not in the list; it opens the [`Ask::Other`]
/// dialog of `other`'s id.
pub(crate) fn value_set(
    ui: &mut egui::Ui,
    lk: &Look,
    r: Rect,
    display: u64,
    (values, texts): (&[String], &Texts),
    current: &str,
    other: Option<egui::Id>,
) -> Option<String> {
    if values.is_empty() && other.is_none() {
        return None;
    }
    let mut items: Vec<&str> = values.iter().map(|v| shown(texts, v)).collect();
    if other.is_some() {
        items.push(item(Ask::Other));
    }
    let places = set_places(ui.painter(), lk, r, &items);
    let mut c = set_ui(ui, r, &set_item(lk));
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
                open(c.ctx(), id, Ask::Other, &others(current, values));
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

/// LAY-08 v1.2 §2.7: a set drawn, not entered (Layout mode, no entry):
/// the boxes of `values`, shown as `texts`, with those in `current` marked,
/// clipped at `r`.
pub(crate) fn paint_set(
    painter: &egui::Painter,
    lk: &Look,
    r: Rect,
    display: u64,
    (values, texts): (&[String], &Texts),
    current: &str,
) {
    let items: Vec<&str> = values.iter().map(|v| shown(texts, v)).collect();
    let p = painter.with_clip_rect(r.intersect(painter.clip_rect()));
    let it = set_item(lk);
    let (inset, side) = it.drawn(f64::from(lk.font().size));
    let (inset, side) = (inset as f32, side as f32);
    let ink = egui::Stroke::new(1.0, lk.color);
    for (i, cell) in set_places(&p, lk, r, &items) {
        let on = current.split('\r').any(|x| x == values[i]);
        let b = Rect::from_min_size(
            cell.min + Vec2::new(inset, ((cell.height() - side) / 2.0).round()),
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
            cell.min.x + it.text as f32,
            cell.center().y - g.size().y / 2.0,
        );
        p.galley(at, g, lk.color);
    }
}

/// What a pop-up menu or a set shows for the value `v`.
pub(crate) fn shown<'a>(texts: &'a Texts, v: &'a str) -> &'a str {
    texts.get(v).map_or(v, String::as_str)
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
    // The month turned to, as long as the field's day is the same.
    let kept = ui.data(|d| d.get_temp::<(Option<i64>, i64, i64)>(shown));
    let (mut y, mut m) = match kept {
        Some((of, y, m)) if of == day => (y, m),
        _ => {
            let (y, m, _) = civil(day.or(today).unwrap_or_else(|| day_number(2026, 1, 1)));
            (y, m)
        }
    };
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
    ui.data_mut(|d| d.insert_temp(shown, (day, y, m)));
    if picked.is_some() {
        ui.data_mut(|d| d.remove_temp::<(Option<i64>, i64, i64)>(shown));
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

    /// The boxes of a set and their texts stand in the middle of their rows,
    /// however low the rows are.
    #[test]
    fn a_sets_boxes_stand_in_their_rows() {
        use eframe::egui::{self, Rect, Shape, pos2, vec2};
        for item in [None, Some((6.0, 16.0))] {
            let lk = crate::look::Look {
                font_size: 12.0,
                item,
                ..Default::default()
            };
            let it = super::set_item(&lk);
            let pitch = it.pitch as f32;
            let r = Rect::from_min_size(pos2(10.0, 10.0), vec2(120.0, 3.0 * pitch));
            let values = ["Un", "Deux", "Trois"].map(String::from);
            let mut frame = egui::Context::default().run_ui(Default::default(), |ui| {
                let items = (&values[..], &Default::default());
                super::value_set(ui, &lk, r, 3, items, "", None);
            });
            frame.textures_delta.clear();
            let (mut boxes, mut texts) = (vec![], vec![]);
            for s in &frame.shapes {
                match &s.shape {
                    // (Not the frame around a box and its text.)
                    Shape::Rect(b) if b.rect.width() == b.rect.height() => boxes.push(b.rect),
                    Shape::Text(t) => texts.push(t.galley.rect.translate(t.pos.to_vec2())),
                    _ => {}
                }
            }
            assert_eq!((boxes.len(), texts.len()), (3, 3));
            if item.is_some() && cfg!(target_os = "macos") {
                // Where the theme has them, as large as the text, however low
                // the rows are.
                assert_eq!(boxes[0].height(), 12.0);
                assert_eq!((boxes[0].left(), texts[0].left()), (17.0, 33.0));
            } else {
                assert!(boxes[0].height() < pitch, "{boxes:?}");
            }
            for (i, (b, t)) in boxes.iter().zip(&texts).enumerate() {
                let middle = r.top() + it.at.1 as f32 + (i as f32 + 0.5) * pitch;
                for y in [b.center().y, t.center().y] {
                    assert!((y - middle).abs() <= 1.0, "row {i}: {y}, not {middle}");
                }
            }
        }
    }

    /// LAY-08 v1.2 §2.7 as Browse, Layout and Preview place a set's items:
    /// rows as far apart as the text's lines, or 24 pt at 16 pt (at least
    /// one), down the columns first, each column as wide as its widest item;
    /// a column past the edge left out.
    #[test]
    fn set_places_follow_lay08() {
        use eframe::egui::{self, Rect, pos2, vec2};
        let ctx = egui::Context::default();
        let lk = crate::look::Look {
            font_size: 16.0,
            ..Default::default()
        };
        let five = ["Un", "Deux", "Trois", "Quatre", "Cinq"];
        let it = super::set_item(&lk);
        let pitch = it.pitch as f32;
        if cfg!(target_os = "macos") {
            assert_eq!(f64::from(pitch), crate::display::line_height(&lk));
        } else {
            assert_eq!(pitch, 24.0);
        }
        let (two, low, all) = (2.5 * pitch, pitch - 3.0, 5.0 * pitch);
        let mut out = Vec::new();
        let mut frame = ctx.run_ui(Default::default(), |ui| {
            let p = ui.painter();
            for (w, h) in [(253.0, two), (253.0, low), (100.0, all), (30.0, low)] {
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
        // 253 × 2½ rows: two, `Un Trois Cinq` / `Deux Quatre`.
        let k04 = at(&out[0]);
        assert_eq!(
            k04.iter().map(|x| (x.0, x.2)).collect::<Vec<_>>(),
            [(0, 0.0), (1, pitch), (2, 0.0), (3, pitch), (4, 0.0)]
        );
        // The second column starts after the wider of `Un`, `Deux`.
        let second = out[0][1].1.width() + it.gap as f32;
        assert!((k04[2].1 - second).abs() < 0.01, "{k04:?}");
        // 253 × less than a row: still one.
        assert!(at(&out[1]).iter().all(|x| x.2 == 0.0));
        // 100 × five rows: one column of five.
        assert!(at(&out[2]).iter().all(|x| x.1 == 0.0));
        assert_eq!(out[2].len(), 5);
        // 30 wide: the second column starts past the edge, left out.
        assert_eq!(at(&out[3]).iter().map(|x| x.0).collect::<Vec<_>>(), [0]);
    }
}
