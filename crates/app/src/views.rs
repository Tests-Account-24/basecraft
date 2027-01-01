//! Table view as in FileMaker: one column per field of the layout's body,
//! one row per record; columns moved by dragging their header, resized by
//! dragging its right edge, sorted by a click on it (again: descending),
//! fields added or hidden from the header's menu, an optional total row;
//! the current record highlighted. Rows off screen are not drawn. In Find
//! mode, one row per request.

use std::collections::{BTreeMap, BTreeSet};

use eframe::egui::{self, Stroke};
use engine::Order;
use fmp12::formats::Format;
use fmp12::layouts::{
    Bounds, Column, Layout, LayoutObject, Part, Table, field_flags, kind, part, setup,
};
use fmp12::schema::DataType;
use fmp12::theme::{self, Length, ObjectStyle, Rgba, Theme, Unit, Value, prop};

use crate::chrome::{self, rgb};
use crate::look::{self, Look};
use crate::menus::{Act, context};
use crate::modify_table::Modify;
use crate::{App, Doc, DrawCtx, Mode, View, container, controls, i18n, tr, wpf};

pub fn tv(key: &'static str) -> &'static str {
    if !i18n::french() {
        return tr(key);
    }
    match key {
        "Sort Ascending" => "Tri croissant",
        "Sort Descending" => "Tri décroissant",
        "Unsort" => "Annuler le tri",
        "Hide Field" => "Supprimer la rubrique",
        "Add Field" => "Ajouter une rubrique",
        "Show Total" => "Afficher le total",
        "Total" => "Total",
        "Table header" => "En-tête du tableau",
        "Create Field" => "Créer une rubrique",
        "Field Name" => "Nom de rubrique",
        "Field" => "Rubrique",
        "Manage Database" => "Gérer la base de données",
        "This table is in another file. Open that file to create or rename its fields." => {
            "Cette table est dans un autre fichier. Ouvrez-le pour créer ou renommer ses rubriques."
        }
        "Row margin" => "Marge gauche des rangées",
        "Modify Table View" => "Modifier la vue Tableau",
        "Add Fields" | "Add fields" => "Ajouter des rubriques",
        "Remove fields" => "Supprimer des rubriques",
        "New Record" => "Nouvel enregistrement",
        k => tr(k),
    }
}

/// Table view settings, per layout id: those the file does not keep
/// ([`App::keep_column`]), until it closes.
#[derive(Default)]
pub struct State {
    widths: BTreeMap<(u32, u32), f32>,
    hidden: BTreeSet<(u32, u32)>,
    pub(crate) added: BTreeMap<u32, Vec<u32>>,
    /// The columns, once one was moved.
    order: BTreeMap<u32, Vec<u32>>,
    /// *Modify Table View*, while it is open.
    pub(crate) modify: Option<Modify>,
    /// The name being typed in a heading.
    naming: Option<Naming>,
    totals: BTreeSet<(u32, u32)>,
    /// Column the found set is sorted by from its header, and the order.
    sorted_by: Option<(u32, Order)>,
}

/// A name typed in a heading ([`App::name_column`]).
struct Naming {
    /// The window ([`script::Window::id`]) and the layout.
    at: (u32, u32),
    table: u32,
    /// The column's field.
    field: u32,
    name: String,
    /// To be selected: on opening, and after a message.
    select: bool,
    /// The question about a name awkward in formulas is open.
    asks: bool,
}

/// The heights of the header row and of a row where the file keeps none, but
/// on a Mac ([`made_heights`]).
const HEIGHTS: (f64, f64) = (25.0, 22.0);
/// The rows' left margin and the « + » column.
const MARGIN: f32 = 23.0;
const PLUS: f32 = 16.0;

/// What a click in the header does, once the table is drawn.
type Action = Box<dyn FnOnce(&mut App)>;

/// FileMaker's default widths: 75 for a number on the form, 120 for the
/// rest, a number that only the table has too (FileMaker Pro 26.0.1).
fn default_width(d: &Doc, layout: &Layout, field: (u32, u32)) -> f32 {
    let x = d.db.table_of(field.0).and_then(|t| t.field(field.1));
    let num = x.is_some_and(|x| x.data_type == DataType::Number);
    if num && front(d, layout, field).is_some() {
        75.0
    } else {
        120.0
    }
}

impl State {
    /// The width of field `f`'s column on `layout`: as dragged, else the
    /// file's.
    fn width(&self, d: &Doc, layout: &Layout, f: u32) -> f32 {
        let dragged = self.widths.get(&(layout.id, f)).copied();
        dragged.unwrap_or_else(|| {
            let at = ((layout.table_occurrence & 0xFFF) as u32, f);
            let default = || default_width(d, layout, at);
            column(layout, at).map_or_else(default, |c| c.width as f32)
        })
    }
}

/// The value `at` (table, record, field) was typed in: its record is open
/// and stamped, but for a global's, which is the table's (REC-02 §2.2).
fn touch(db: &mut engine::Database, (t, rec, f): (u32, usize, u32)) {
    if db.table(t).is_some_and(|x| !x.is_global(f)) {
        db.touch(t, rec);
    }
}

/// The column the file keeps for `field` (occurrence, field) on `layout`.
fn column(layout: &Layout, field: (u32, u32)) -> Option<&Column> {
    layout.table.columns.iter().find(|c| c.field == field)
}

/// The fields of `layout`'s table (occurrence, field), the hidden ones too:
/// in the file's order, then the others of the form ([`form_fields`]).
fn table_fields(d: &Doc, layout: &Layout) -> Vec<(u32, u32)> {
    let form = form_fields(layout);
    let exists = |(to, f)| d.db.table_of(to).is_some_and(|t| t.field(f).is_some());
    let kept = layout.table.columns.iter();
    let kept = kept.filter(|c| form.contains(&c.field) || c.added && exists(c.field));
    let mut seen = BTreeSet::new();
    (kept.map(|c| c.field).chain(form.iter().copied()))
        .filter(|f| seen.insert(*f))
        .collect()
}

/// The fields of the form's body (occurrence, field) from top to bottom,
/// those equally high from left to right.
///
/// Measured in FileMaker Pro 26.0.1: a field at the bottom of the form had
/// the last column, and the first one once it stood above the others; one 2
/// points higher than its neighbour, but further right, came before it; with
/// every field in the top navigation, the table had no column.
fn form_fields(layout: &Layout) -> Vec<(u32, u32)> {
    let field = |o: &LayoutObject| o.field.map(|(to, f, _)| ((to & 0xFFF) as u32, f as u32));
    form_objects(layout).into_iter().filter_map(field).collect()
}

/// The objects of [`form_fields`].
fn form_objects(layout: &Layout) -> Vec<&LayoutObject> {
    let place = |o| {
        let b = layout.absolute(o);
        (b.top, b.left, o)
    };
    let fields =
        (layout.objects.iter()).filter(|o| o.kind == 1 && o.field.is_some() && in_body(layout, o));
    let mut form: Vec<_> = fields.map(place).collect();
    form.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    form.into_iter().map(|x| x.2).collect()
}

/// Whether `o` is in the body of `layout`'s form: an object is in the first
/// part that ends below its top edge.
fn in_body(layout: &Layout, o: &LayoutObject) -> bool {
    let top = layout.absolute(o).top;
    let part = layout.parts.iter().find(|p| top < p.top + p.height);
    (part.or(layout.parts.last())).is_none_or(|p| p.kind == part::BODY)
}

/// [`form_fields`], and those that texts of the body merge: FileMaker Pro
/// 26.0.1 has columns for these too.
fn body_fields(layout: &Layout) -> BTreeSet<(u32, u32)> {
    let mut all: BTreeSet<_> = form_fields(layout).into_iter().collect();
    for o in layout.objects.iter().filter(|o| in_body(layout, o)) {
        fmstore::merge::scan(o.text.as_deref().unwrap_or_default(), |open, inner| {
            all.extend(fmp12::layouts::merge_ref(inner).filter(|_| open == '<'));
            None
        });
    }
    all
}

/// Brings `now`'s table in step with its form, changed since `was`, as
/// FileMaker Pro 26.0.1 does when it saves a layout. A field that left the
/// body loses its column; those added in *Modify Table View* have no field
/// there, and stay. One that came has the last column when the table has an
/// order of its own, else its place in the form's.
pub(crate) fn follow_form(d: &Doc, was: &Layout, now: &mut Layout) {
    let (before, after) = (body_fields(was), body_fields(now));
    let left = |c: &Column| !c.added && before.contains(&c.field) && !after.contains(&c.field);
    now.table.columns.retain(|c| !left(c));
    if now.table.heights.is_none() {
        return;
    }
    let form = form_fields(now);
    let own_order = now.options & setup::TABLE_ORDER != 0;
    for (i, field) in form.iter().enumerate() {
        if before.contains(field) || column(now, *field).is_some() {
            continue;
        }
        let new = made_column(d, now, *field);
        let columns = &mut now.table.columns;
        let earlier = |c: &Column| own_order || form[..i].contains(&c.field);
        let at = columns.iter().rposition(earlier).map_or(0, |i| i + 1);
        columns.insert(at, new);
    }
}

/// Puts what `order` names in `all` in that order, in the places it has
/// there; the rest stays where it is.
fn reorder<T: Clone, K: PartialEq>(all: &mut [T], order: &[K], name: impl Fn(&T) -> K) {
    let place = |x: &T| order.iter().position(|k| *k == name(x));
    let mut named: Vec<T> = all.iter().filter(|x| place(x).is_some()).cloned().collect();
    named.sort_by_key(place);
    let places = all.iter_mut().filter(|x| place(x).is_some());
    places.zip(named).for_each(|(x, new)| *x = new);
}

/// A new column of `field` in `layout`'s table.
fn made_column(d: &Doc, layout: &Layout, field: (u32, u32)) -> Column {
    Column {
        field,
        width: default_width(d, layout, field).into(),
        hidden: false,
        added: front(d, layout, field).is_none(),
        style_raw: Vec::new(),
    }
}

/// How high FileMaker Pro 26.0.1 makes the headings and the rows of a table
/// whose `columns` are like these fields: six points more than a line of the
/// first one, three more than one of the largest.
fn made_heights<'a>(
    db: &engine::Database,
    layout: &Layout,
    columns: impl Iterator<Item = Option<&'a LayoutObject>>,
) -> (f64, f64) {
    let theme = theme::of_layout(&db.themes, layout);
    let line = |o: Option<&LayoutObject>| {
        let style = o.map(|o| ObjectStyle::parse(&o.style_raw));
        let look = look::resolve(theme.as_deref(), &style.unwrap_or_default());
        crate::display::line_height(&look)
    };
    let lines: Vec<f64> = columns.map(line).collect();
    let largest = lines.iter().copied().fold(0.0, f64::max);
    (lines.first().unwrap_or(&largest) + 6.0, largest + 3.0)
}

/// `layout`'s table as the file is to keep it, with a column of `field`: as
/// it is there, else a new one with all its columns, as high as FileMaker
/// makes them.
fn kept_table(d: &Doc, layout: &Layout, field: (u32, u32)) -> Table {
    let mut table = layout.table.clone();
    let all = if table.columns.is_empty() {
        table_fields(d, layout)
    } else {
        vec![]
    };
    for (to, f) in all.into_iter().chain([field]) {
        if table.columns.iter().all(|c| c.field != (to, f)) {
            table.columns.push(made_column(d, layout, (to, f)));
        }
    }
    table.heights = table.heights.or_else(|| {
        let like = table.columns.iter().map(|c| front(d, layout, c.field));
        Some(made_heights(&d.db, layout, like))
    });
    table
}

/// The heights of the header row and of a row of `layout`'s table.
fn heights(db: &engine::Database, layout: &Layout) -> (f32, f32) {
    let made = || match cfg!(target_os = "macos") {
        true => made_heights(db, layout, form_objects(layout).into_iter().map(Some)),
        false => HEIGHTS,
    };
    let (head, row) = layout.table.heights.unwrap_or_else(made);
    (head as f32, row as f32)
}

/// The `n`th row of the table, `size`d and empty, its margin marked where it is
/// the `current` one.
fn paint_row(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    (n, current): (usize, bool),
    frame: &Frame,
) -> egui::Rect {
    let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(row, 0.0, rgb(frame.rows[n % 2]));
    let line = Stroke::new(1.0, rgb(frame.line));
    p.hline(row.x_range(), row.bottom() - 0.5, line);
    paint_margin(p, row, frame.margins[usize::from(current)], frame);
    row
}

/// The margin beside `row`, its left and its right half filled.
fn paint_margin(p: &egui::Painter, row: egui::Rect, [left, right]: [u32; 2], frame: &Frame) {
    let margin = row.with_max_x(row.left() + MARGIN);
    p.rect_filled(margin, 0.0, rgb(right));
    if left != right {
        p.rect_filled(margin.with_max_x(margin.center().x), 0.0, rgb(left));
    }
    let [line, title_line] = [frame.line, frame.title_line].map(|c| Stroke::new(1.0, rgb(c)));
    let mac = cfg!(target_os = "macos");
    let under = if mac { title_line } else { line };
    p.hline(margin.x_range(), margin.bottom() - 0.5, under);
    if mac {
        p.vline(margin.right() - 0.5, margin.y_range(), title_line);
    }
    if frame.edged {
        p.vline(margin.right() + 0.5, margin.y_range(), line);
    }
}

/// The column under the titles' « + », beside `row`.
fn paint_last(p: &egui::Painter, row: egui::Rect, frame: &Frame) {
    let last = egui::Rect::from_min_size(row.right_top(), egui::vec2(PLUS, row.height()));
    let line = Stroke::new(1.0, rgb(frame.line));
    p.rect_filled(last, 0.0, rgb(frame.after));
    p.hline(last.x_range(), last.bottom() - 0.5, line);
    p.vline(last.right() - 0.5, last.y_range(), line);
}

/// Draws `text` in `cell`, as wide as the cell lets it: a line that starts
/// in the cell and ends below it is cut there.
fn cell_line(ui: &egui::Ui, cell: egui::Rect, text: &str, lk: &Look) {
    let clip = cell.intersect(ui.clip_rect());
    if text.is_empty() || !clip.is_positive() {
        return;
    }
    let below = match lk.valign {
        0 => crate::display::line_height(lk) as f32,
        _ => 0.0,
    };
    let at = cell.with_max_y(cell.bottom() + below);
    let p = ui.painter().with_clip_rect(clip);
    crate::display::draw(&p, &a_cell(), lk, at, Some(text), false);
}

/// The object a cell is drawn as.
fn a_cell() -> LayoutObject {
    LayoutObject {
        kind: kind::FIELD,
        ..Default::default()
    }
}

/// The name of `lk`'s font.
fn family(lk: &Look) -> &str {
    let named = lk.family.as_deref().and_then(|f| f.split(',').next());
    named.unwrap_or("Segoe UI")
}

/// The style of column `at` (occurrence, field): its field's on the form, or
/// its own where the field is only in the table.
fn column_style(layout: &Layout, at: (u32, u32)) -> ObjectStyle {
    let like = column_object(layout, Some(at.1)).and_then(|i| layout.objects.get(i));
    let apart = like
        .and_then(|o| o.field)
        .is_none_or(|x| x.1 as u32 != at.1);
    let own = kept_style(layout, at).filter(|_| apart);
    own.or_else(|| like.map(|o| ObjectStyle::parse(&o.style_raw)))
        .unwrap_or_default()
}

/// The style of column `at` in the table that the file keeps.
fn kept_style(layout: &Layout, at: (u32, u32)) -> Option<ObjectStyle> {
    let kept = layout.table.columns.iter().find(|c| c.field == at)?;
    (!kept.style_raw.is_empty()).then(|| ObjectStyle::parse(&kept.style_raw))
}

/// The box over heading `cell` where the name `n` is typed, and what ends
/// it ([`App::end_naming`]): Return, Tab, a shortcut or a click elsewhere;
/// Escape drops the name. `told`: a message is to be closed first.
fn name_box(ui: &mut egui::Ui, cell: egui::Rect, n: &mut Naming, told: bool) -> Option<Action> {
    use egui::{Key, Modifiers as M};
    // (Of its own, not to push the rows.)
    let own = egui::UiBuilder::new().id_salt("naming").max_rect(cell);
    let ui = &mut ui.new_child(own);
    // It has the focus again once nothing is over it.
    let over = !ui.is_enabled() || ui.memory(|m| m.top_modal_layer().is_some());
    let waits = told || n.asks || over;
    n.select |= waits;
    let label = tv("Field Name");
    if n.select && !waits {
        ui.scroll_to_rect(cell, None);
        wpf::select_all(ui, label);
    }
    let id = wpf::text_box(ui, cell, &mut n.name, label, !waits).id;
    let focused = !waits && ui.memory(|m| m.has_focus(id));
    n.select &= !focused;
    if focused {
        let filter = egui::EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        // A shortcut that leaves the record ends the name first.
        ui.data_mut(|d| d.insert_temp(crate::editing::cell_id(), id));
    }
    let key = |m, k| focused && ui.input_mut(|i| i.consume_key(m, k));
    if key(M::NONE, Key::Escape) {
        return Some(Box::new(|a: &mut App| a.views.naming = None));
    }
    let back = key(M::SHIFT, Key::Tab);
    let tab = back || key(M::NONE, Key::Tab);
    if !tab && (focused || n.select) {
        return None;
    }
    let (t, lid, field) = (n.table, n.at.1, n.field);
    // (Return has taken the focus away.)
    let key = tab || ui.input(|i| i.key_pressed(Key::Enter));
    Some(Box::new(move |a: &mut App| {
        if !a.end_naming(key, false) || !tab {
            return;
        }
        // Tab goes to the next heading, after the last to a new one, and
        // Shift+Tab to the one before.
        let l = a.doc.as_ref().and_then(|d| d.layouts.get(a.layout));
        let cols = l.map_or_else(Vec::new, |l| a.table_columns(t, l));
        let k = cols.iter().position(|c| *c == field);
        let k = k.unwrap_or(cols.len().saturating_sub(1));
        if let Some(to) = if back { k.checked_sub(1) } else { Some(k + 1) } {
            a.name_column(t, lid, cols.get(to).copied());
        }
    }))
}

/// The layout object, by its place, that gives a column its font: field
/// `f`'s, else the first field's.
fn column_object(layout: &Layout, f: Option<u32>) -> Option<usize> {
    let first = |f: Option<u32>| {
        layout
            .objects
            .iter()
            .position(|o| o.kind == 1 && f.is_none_or(|f| o.field.is_some_and(|x| x.1 as u32 == f)))
    };
    first(f).or_else(|| first(None))
}

/// Whether a layout's object shows `field` (occurrence, field): another
/// occurrence of the same table shows another record's.
fn shows(d: &Doc, field: (u32, u32)) -> impl Fn(&LayoutObject) -> bool {
    move |o| {
        let to = o.field.map(|x| (x.0 & 0xFFF) as u32);
        to.is_some_and(|to| d.db.same_record(field.0, to))
            && o.field.is_some_and(|x| x.1 as u32 == field.1)
    }
}

/// The object of `field` on `layout` its column looks and works like: of a
/// field there twice, the one in front (FileMaker Pro 26).
pub(crate) fn front<'a>(
    d: &Doc,
    layout: &'a Layout,
    field: (u32, u32),
) -> Option<&'a LayoutObject> {
    let shows = shows(d, field);
    layout.objects.iter().find(|o| shows(o))
}

/// How a table's cells show `field`, as its column on paper does too: in the
/// format `layout` gives it, or a new field's.
fn format_of(d: &Doc, layout: &Layout, field: (u32, u32)) -> Format {
    let own = front(d, layout, field).and_then(|o| o.format.clone());
    own.unwrap_or_else(Format::new_default)
}

/// What a cell with `room` for its text shows of a value of field `(to, f)`:
/// the text of its format, and the negative colour. A number wider than that
/// shows as "?" (FileMaker Pro 26.0.1): cut, it would look like another one.
/// `stored`: the record's own text of it.
fn cell_value(
    ui: &egui::Ui,
    d: &Doc,
    (format, to, f): (&Format, u32, u32),
    (v, stored): (&calc::Value, Option<&str>),
    (font, room): (egui::FontId, f32),
) -> (String, Option<egui::Color32>) {
    let data_type = d.db.shown_type(Some((to.into(), f.into(), 1)));
    let shown = print::format::apply_stored(format, v, data_type, stored, &d.db.locale);
    let (text, color) = shown.unwrap_or_else(|| (d.db.plain_text(v), None));
    let color = color.map(|c| egui::Color32::from_rgb(c[0], c[1], c[2]));
    let field = d.db.table_of(to).and_then(|t| t.field(f));
    let fits = || {
        let text = text.clone();
        let text = ui.painter().layout_no_wrap(text, font, rgb(0));
        text.size().x <= room
    };
    if field.is_some_and(|f| f.data_type == DataType::Number) && !fits() {
        return ("?".into(), color);
    }
    (text, color)
}

/// Whether `layout` conceals `field`: its column then shows bullets too.
fn concealed(d: &Doc, layout: &Layout, field: (u32, u32)) -> bool {
    front(d, layout, field).is_some_and(controls::concealed)
}

/// `field` on `layout` where it is a drop-down list, a pop-up menu,
/// checkboxes or radio buttons, as its column then is too (LAY-15): the
/// object, and its value list.
fn column_list<'a>(
    d: &Doc,
    layout: &'a Layout,
    field: (u32, u32),
) -> Option<(&'a LayoutObject, u32)> {
    let o = front(d, layout, field)?;
    matches!(o.display, 1..=4).then_some((o, o.value_list?))
}

/// The form's fields of other occurrences than the layout's, those of its
/// own table too: (occurrence, field, title), and the widths of their
/// columns.
fn related_columns(d: &Doc, layout: &Layout) -> (Vec<(u32, u32, String)>, Vec<f32>) {
    let mut related: Vec<(u32, u32, String)> = Vec::new();
    let mut widths = Vec::new();
    for (to, f) in table_fields(d, layout) {
        let own =
            d.db.same_record((layout.table_occurrence & 0xFFF) as u32, to);
        let Some(rt) = d.db.table_of(to).filter(|_| !own) else {
            continue;
        };
        let Some(field) = rt.fields.iter().find(|x| x.id == f) else {
            continue;
        };
        let kept = column(layout, (to, f));
        if kept.is_none_or(|c| !c.hidden) {
            related.push((to, f, format!("::{}", field.name)));
            let default = || default_width(d, layout, (to, f));
            widths.push(kept.map_or_else(default, |c| c.width as f32));
        }
    }
    (related, widths)
}

/// `layout` in Table view on paper, without its columns: the row of their
/// titles, on every page, and a row per record. 🔸 Not observed in
/// FileMaker: the titles on every page (a leading grand summary would print
/// them once), the columns past the paper's width cut like a wide layout's,
/// and the layout's own header and footer left out, as on screen.
pub(crate) fn paper_rows(db: &engine::Database, layout: &Layout) -> Layout {
    let look = PaperLook::of(layout);
    let edge = |side| paper_line(side, 0.5, look.title_line).to_vec();
    let fill = (theme::SELF, prop::BACKGROUND_COLOR, ink(look.title_fill));
    let row = |kind, top, height, rules: Vec<Rule>| Part {
        kind,
        top,
        height,
        style_raw: paper_style(&rules),
        ..Default::default()
    };
    let made = || made_heights(db, layout, form_objects(layout).into_iter().map(Some));
    let (head, high) = layout.table.heights.unwrap_or_else(made);
    let titles = [edge(0), edge(2), vec![fill]].concat();
    Layout {
        width: 0.0,
        parts: vec![
            row(part::HEADER, 0.0, head, titles),
            row(part::BODY, head, high, Vec::new()),
        ],
        objects: Vec::new(),
        // Its rows are as wide as the page, not in the layout's columns.
        options: layout.options & !setup::COLUMNS,
        ..layout.clone()
    }
}

/// A style's element, property and value.
type Rule = (u32, u32, Value);

/// A style of `rules` alone, whatever the theme.
fn paper_style(rules: &[Rule]) -> Vec<u8> {
    rules.iter().fold(Vec::new(), |s, (element, p, v)| {
        theme::with_local_prop(&s, *element, theme::NORMAL, *p, Some(v))
    })
}

/// The room inside an object's sides, as [`Look::padding`].
fn room(sides: [f64; 4]) -> [Rule; 4] {
    let mut side = 0..;
    sides.map(|w| {
        let side = side.next().unwrap_or_default();
        (theme::INNER_BORDER, prop::PADDING + side, points(w))
    })
}

/// How an object in [`paper_style`] looks.
fn printed(theme: Option<&Theme>, rules: &[Rule]) -> Look {
    look::resolve(theme, &ObjectStyle::parse(&paper_style(rules)))
}

/// A line on a side: 0 top, 1 right, 2 bottom, 3 left.
fn paper_line(side: u32, width: f64, hex: u32) -> [Rule; 2] {
    [
        (theme::SELF, prop::BORDER_WIDTH + side, points(width)),
        (theme::SELF, prop::BORDER_COLOR + side, ink(hex)),
    ]
}

/// How FileMaker Pro 26.0.1 prints a table on a Mac, by the layout's Table
/// View Properties. Without their System appearance a cell looks like its
/// field, but for the room around its text. 🔸 So does one on Windows, where
/// FileMaker has no such setting.
struct PaperLook {
    /// System appearance: no colours of the fields' own.
    system: bool,
    /// Comfortable formatting, a part of it: room around the texts, smaller
    /// large type, bold titles.
    roomy: bool,
    line: u32,
    title_line: u32,
    title_fill: u32,
}

/// What the cells stand in on the screen.
struct Frame {
    /// The fill of a row, and of the next one.
    rows: [u32; 2],
    line: u32,
    /// The titles' fill, above their middle and below it.
    titles: [u32; 2],
    title_line: u32,
    /// The margin's fill in its left and its right half, beside a row and
    /// beside the current one.
    margins: [[u32; 2]; 2],
    /// The fill of the row for a new record and of the column for a new field.
    after: u32,
    /// The first column has a line on its left too.
    edged: bool,
}

impl PaperLook {
    /// The same table on the screen. (Elsewhere than on a Mac as FileMaker
    /// Pro 26 draws it on Windows.)
    fn frame(&self, layout: &Layout) -> Frame {
        if !cfg!(target_os = "macos") {
            return Frame {
                rows: [0xF9F9F9; 2],
                line: 0xBABABA,
                titles: [0xE1E1E1; 2],
                title_line: 0xBFBFBF,
                margins: [[0xBFBFBF; 2], [0xE6E6E6; 2]],
                after: 0xABABAB,
                edged: false,
            };
        }
        let striped = self.system && layout.usual_options() & setup::STRIPES != 0;
        Frame {
            rows: [0xFFFFFF, if striped { 0xF6F4F5 } else { 0xFFFFFF }],
            line: self.line,
            titles: match self.system {
                true => [self.title_fill; 2],
                false => [self.title_fill, 0xD4D4D4],
            },
            title_line: self.title_line,
            margins: match self.system {
                true => [[self.title_fill; 2], [0xBFBFBF; 2]],
                false => [[0xE1E1E1, 0xD5D5D5], [0xBFBFBF, 0xB4B4B4]],
            },
            after: if self.system {
                self.title_fill
            } else {
                0xABABAB
            },
            edged: !self.system,
        }
    }

    fn of(layout: &Layout) -> Self {
        let on = |bit| cfg!(target_os = "macos") && layout.usual_options() & bit != 0;
        let system = on(setup::SYSTEM_APPEARANCE);
        let [line, title_line, title_fill] = match system {
            true => [0xDDDDDD, 0xDDDDDD, 0xF7F7F8],
            // (The fill is darker, #D4D4D4, in its lower half.)
            false => [0x808080, 0x9E9E9E, 0xE1E1E1],
        };
        Self {
            system,
            roomy: system && on(setup::COMFORTABLE),
            line,
            title_line,
            title_fill,
        }
    }

    /// A title in a row `head` high over a column like the field of `style`:
    /// the first column's type is the one of all titles.
    fn title(&self, theme: Option<&Theme>, style: &ObjectStyle, head: f64) -> Vec<Rule> {
        let mut rules = self.type_of(theme, style, &[prop::UNDERLINE]);
        if self.roomy {
            let bold = |element| (element, prop::FONT_WEIGHT, Value::Enum(2));
            rules.extend([theme::SELF, theme::TEXT].map(bold));
        }
        // In the middle, on one line.
        let line = crate::display::line_height(&printed(theme, &rules));
        rules.extend(room([((head - line) / 2.0).max(0.0), 0.0, 0.0, 0.0]));
        rules.push((theme::SELF, prop::VERTICAL_ALIGN, Value::Enum(0)));
        rules.push((theme::SELF, prop::TEXT_ALIGN, Value::Enum(2)));
        rules
    }

    /// What a cell takes of its field's `style` in a row `high`. Where its
    /// text stands there, the column `kept` in the file says: older versions
    /// of FileMaker put it in the middle, wherever it is in the field.
    fn cell(
        &self,
        theme: Option<&Theme>,
        style: &ObjectStyle,
        kept: Option<&ObjectStyle>,
        high: f64,
    ) -> Vec<Rule> {
        let own = [prop::UNDERLINE, prop::COLOR, prop::BACKGROUND_COLOR];
        let (more, above, beside) = match (self.roomy, self.system) {
            (true, _) => (&[][..], 3.0, 6.0),
            (_, true) => (&own[..1], 0.0, 0.0),
            _ => (&own[..], 0.0, 0.0),
        };
        let look = look::resolve(theme, style);
        let down = match kept {
            Some(kept) => look::resolve(theme, kept).valign,
            None if self.roomy => 0,
            None => look.valign,
        };
        let mut rules = self.type_of(theme, style, more);
        // (Less above in a low row: its letters stay whole.)
        let line = crate::display::line_height(&printed(theme, &rules));
        let above = f64::min(above, (high - 1.0 - line).max(0.0));
        let below = if down == 0 { 0.0 } else { above };
        rules.extend(room([above, beside, below, beside]));
        let across = Value::Enum(1 + i64::from(look.align));
        rules.push((theme::SELF, prop::TEXT_ALIGN, across));
        rules.push((theme::SELF, prop::VERTICAL_ALIGN, Value::Enum(down.into())));
        rules
    }

    /// The type of `style`, with its `more` properties.
    fn type_of(&self, theme: Option<&Theme>, style: &ObjectStyle, more: &[u32]) -> Vec<Rule> {
        let size = f64::from(look::resolve(theme, style).font_size);
        let size = match self.roomy && size > 14.0 {
            true => (size * 0.8).floor(),
            false => size,
        };
        let mut rules = vec![
            (theme::SELF, prop::FONT_SIZE, points(size)),
            (theme::SELF, prop::COLOR, ink(0)),
        ];
        let face = [
            prop::FONT_FAMILY,
            prop::FONT_WEIGHT,
            prop::FONT_STYLE,
            prop::STRIKETHROUGH,
        ];
        for element in [theme::SELF, theme::TEXT] {
            let all = theme
                .map(|t| t.resolve(style, element, theme::NORMAL))
                .unwrap_or_default();
            let kept = all
                .into_iter()
                .filter(|(p, _)| face.contains(p) || more.contains(p));
            rules.extend(kept.map(|(p, v)| (element, p, v)));
        }
        rules
    }
}

/// `text`, its end left out for « … » where it is wider than `width`, as
/// FileMaker Pro 26.0.1 prints a title.
fn shortened(text: &str, lk: &Look, width: f64) -> String {
    let fits = |s: &str| crate::display::one_line_width(lk, s) <= width;
    if fits(text) {
        return text.into();
    }
    let ends = text
        .char_indices()
        .rev()
        .map(|(i, _)| format!("{}…", text[..i].trim_end()));
    ends.into_iter().find(|s| fits(s)).unwrap_or_default()
}

fn points(value: f64) -> Value {
    let unit = Unit::Pt;
    Value::Length(Length { value, unit })
}

fn ink(hex: u32) -> Value {
    let [_, r, g, b] = hex.to_be_bytes().map(|c| f32::from(c) / 255.0);
    Value::Color(Rgba { r, g, b, a: 1.0 })
}

impl App {
    /// The table view's columns: those of [`Self::table_rows`] that show.
    pub fn table_columns(&self, t: u32, layout: &Layout) -> Vec<u32> {
        let rows = self.table_rows(t, layout).into_iter();
        rows.filter(|r| r.1).map(|r| r.0).collect()
    }

    /// The fields of table `t` with a column on `layout`, and whether it
    /// shows, here and in the file: the layout's, in the file's order, the
    /// others in the form's ([`table_fields`]), then the fields added. While
    /// *Modify Table View* is open, those it lists.
    pub(crate) fn table_rows(&self, t: u32, layout: &Layout) -> Vec<(u32, bool)> {
        if let Some(m) = self.views.modify.as_ref().filter(|m| m.layout == layout.id) {
            return m.rows.clone();
        }
        let Some(d) = self.doc.as_ref() else {
            return Vec::new();
        };
        let added = self.views.added.get(&layout.id);
        let added = added.map_or(&[][..], Vec::as_slice);
        // A field of another occurrence of this table is another record's.
        let lto = (layout.table_occurrence & 0xFFF) as u32;
        let table = |to| d.db.table_of(to).is_some_and(|x| x.id == t);
        let own = |to| d.db.same_record(lto, to) && table(to);
        let hidden = |f| column(layout, f).is_some_and(|c| c.hidden);
        let here = |f| !self.views.hidden.contains(&(layout.id, f));
        let mut rows: Vec<(u32, bool)> = Vec::new();
        let fields = table_fields(d, layout).into_iter().filter(|f| own(f.0));
        let fields = fields.map(|f| (f.1, !hidden(f)));
        for (f, shows) in fields.chain(added.iter().map(|f| (*f, true))) {
            match rows.iter_mut().find(|r| r.0 == f) {
                Some(r) => r.1 |= shows && here(f),
                None => rows.push((f, shows && here(f))),
            }
        }
        if let Some(order) = self.views.order.get(&layout.id) {
            reorder(&mut rows, order, |r| r.0);
        }
        rows
    }

    /// Whether the file keeps a column of `field` (occurrence, field) in the
    /// table of layout `lid`; `change` then changes it, by its place among
    /// the columns, and the file is saved. Not in a file, or by an account,
    /// that may not change the layout, nor in a table BaseCraft does not
    /// know ([`fmstore::layouts::table_columns`]): what changes there lasts
    /// until the file closes.
    fn keep_column(
        &mut self,
        lid: u32,
        field: (u32, u32),
        change: impl Fn(&mut Vec<Column>, usize),
    ) -> bool {
        let hosted = self.hosted();
        let Some(d) = self.doc.as_mut() else {
            return false;
        };
        let may = d.db.layout_access(lid) == fmp12::security::MODIFIABLE;
        let known = fmstore::layouts::table_columns(d.file.bytes(), lid);
        let own = d.layouts.iter().find(|l| l.id == lid);
        let own = own.filter(|_| known.is_ok_and(|k| k.is_some()));
        let Some(l) = own.filter(|_| !hosted && !d.db.access.read_only && may) else {
            return false;
        };
        let mut table = kept_table(d, l, field);
        let mut was = table.columns.clone();
        let i = was.iter().position(|c| c.field == field).unwrap_or(0);
        change(&mut table.columns, i);
        // (A column that goes moves none.)
        was.retain(|c| table.columns.iter().any(|x| x.field == c.field));
        let moved = |(a, b): (&Column, &Column)| a.field != b.field;
        let moved = table.columns.iter().zip(&was).any(moved);
        let all = d.layouts.iter_mut().chain(&mut d.db.layouts);
        for l in all.filter(|l| l.id == lid) {
            if moved {
                l.order_table();
            }
            // (No typing, though it comes while the layout is drawn.)
            *self.dirty_before.as_mut().unwrap_or(&mut self.dirty) |= l.table != table;
            l.table.clone_from(&table);
        }
        true
    }

    /// Keeps the width the column of `field` was dragged to.
    fn keep_width(&mut self, lid: u32, field: (u32, u32)) {
        let at = (lid, field.1);
        if let Some(w) = self.views.widths.get(&at).map(|w| w.round().into())
            && self.keep_column(lid, field, |columns, i| columns[i].width = w)
        {
            self.views.widths.remove(&at);
        }
    }

    /// Shows or hides the column of `field`.
    fn show_column(&mut self, lid: u32, field: (u32, u32), show: bool) {
        let at = (lid, field.1);
        let kept = self.keep_column(lid, field, |columns, i| columns[i].hidden = !show);
        let added = self.views.added.entry(lid).or_default();
        if kept {
            added.retain(|f| *f != field.1);
        } else if !added.contains(&field.1) {
            added.push(field.1);
        }
        if show || kept {
            self.views.hidden.remove(&at);
        } else {
            self.views.hidden.insert(at);
        }
    }

    /// Puts the column of `field` where it is in `order`, the columns of
    /// table `t` that show on layout `lid`.
    fn move_column(&mut self, t: u32, lid: u32, field: (u32, u32), order: Vec<u32>) {
        let i = order.iter().position(|f| *f == field.1).unwrap_or(0);
        self.keep_column(lid, field, |columns, from| {
            // In front of the next one the file has, else behind the last.
            let moved = columns.remove(from);
            let place = |f: &u32| columns.iter().position(|c| c.field == (field.0, *f));
            let next = order.iter().skip(i + 1).find_map(place);
            let last = || order[..i].iter().rev().find_map(place).map(|p| p + 1);
            let to = next.or_else(last).unwrap_or(from);
            columns.insert(to, moved);
        });
        self.views.order.remove(&lid);
        let layout = self
            .doc
            .as_ref()
            .and_then(|d| d.layouts.iter().find(|l| l.id == lid));
        if layout.is_some_and(|l| self.table_columns(t, l) != order) {
            self.views.order.insert(lid, order);
        }
    }

    /// *Modify Table View*'s OK: the columns of table `t` on layout `lid`
    /// go in the order of `rows` and show as it says. An added field that is
    /// not in it any more goes.
    pub(crate) fn set_columns(&mut self, t: u32, lid: u32, rows: &[(u32, bool)]) {
        let layout = |a: &Self| {
            let d = a.doc.as_ref()?;
            d.layouts.iter().find(|l| l.id == lid).cloned()
        };
        let Some(l) = layout(self) else { return };
        let to = (l.table_occurrence & 0xFFF) as u32;
        let was = self.table_rows(t, &l);
        for r in rows.iter().filter(|r| !was.contains(r)) {
            self.show_column(lid, (to, r.0), r.1);
        }
        for r in was.iter().filter(|w| rows.iter().all(|r| r.0 != w.0)) {
            self.keep_column(lid, (to, r.0), |columns, i| {
                columns.remove(i);
            });
            let added = self.views.added.entry(lid).or_default();
            added.retain(|f| *f != r.0);
        }
        let order: Vec<_> = rows.iter().map(|r| (to, r.0)).collect();
        let other = |a: &Self| layout(a).is_some_and(|l| a.table_rows(t, &l) != rows);
        if let Some(f) = order.first().filter(|_| other(self)) {
            let sort = |all: &mut Vec<Column>, _| reorder(all, &order, |c| c.field);
            self.keep_column(lid, *f, sort);
        }
        self.views.order.remove(&lid);
        if other(self) {
            let order = order.into_iter().map(|f| f.1).collect();
            self.views.order.insert(lid, order);
        }
    }

    /// A name is typed in the heading of `field` of table `t` on layout
    /// `lid`, or of a new one ([`Self::new_column`]). 🔸 Not observed: what
    /// an account that may not change the fields is told, and of a table of
    /// another file.
    fn name_column(&mut self, t: u32, lid: u32, field: Option<u32>) {
        if self.remote_refuses(tv("Manage Database")) {
            return;
        }
        let ok = self.commit_windows_unasked();
        if !self.or_later(ok, move |a| a.name_column(t, lid, field)) {
            return;
        }
        let Some(d) = self.doc.as_ref() else { return };
        let refused = if !d.db.full_access() {
            Some(crate::security_ui::denied())
        } else if d.db.tables.iter().all(|x| x.id != t) {
            Some(tv(
                "This table is in another file. Open that file to create or rename its fields.",
            ))
        } else {
            None
        };
        if let Some(why) = refused {
            self.messages.push((String::new(), why.into()));
            return;
        }
        let new = |a: &mut Self| a.between_frames(|a| a.new_column(t, lid));
        let field = field.or_else(|| new(self));
        let table = self.doc.as_ref().and_then(|d| d.db.table(t));
        let own = table.zip(field).and_then(|(x, f)| x.field(f));
        self.views.naming = own.map(|f| Naming {
            at: (self.win.id, lid),
            table: t,
            field: f.id,
            name: f.name.clone(),
            select: true,
            asks: false,
        });
    }

    /// « + »: a new text field of table `t`, in the last column of layout
    /// `lid`'s table. FileMaker Pro 26.0.1 makes it at the click, named
    /// « Field » and its number, or the next one that is free, and the
    /// columns then have an order of their own.
    fn new_column(&mut self, t: u32, lid: u32) -> Option<u32> {
        let d = self.doc.as_ref()?;
        let l = d.layouts.iter().find(|l| l.id == lid)?;
        let (mut rows, to) = (self.table_rows(t, l), l.table_occurrence & 0xFFF);
        let fields = &d.db.table(t)?.fields;
        let last = fmstore::fields::read_fields(d.file.bytes(), t)
            .ok()?
            .last_id;
        let mut names = (last.unwrap_or(0) + 1..).map(|n| format!("{} {n}", tv("Field")));
        let free = |n: &String| fields.iter().all(|f| !f.name.eq_ignore_ascii_case(n));
        let f = match self.name_field(t, None, &names.find(free)?, true) {
            Ok(f) => f?,
            Err(why) => {
                self.messages.extend(why.map(|m| (String::new(), m)));
                return None;
            }
        };
        let end = |columns: &mut Vec<Column>, i: usize| columns[i..].rotate_left(1);
        if self.keep_column(lid, (to as u32, f), end)
            && let Some(d) = self.doc.as_mut()
        {
            let all = d.layouts.iter_mut().chain(&mut d.db.layouts);
            all.filter(|l| l.id == lid).for_each(Layout::order_table);
        }
        rows.push((f, true));
        self.set_columns(t, lid, &rows);
        Some(f)
    }

    /// Gives the name typed in a heading to its field, by Manage Database's
    /// rules (`sure`: whether or not it is awkward in formulas). As in
    /// FileMaker Pro 26.0.1, one that is refused stays to be changed, its
    /// message shown, where a `key` ended it; else the field keeps the name
    /// it had. False when the name stays. 🔸 The labels on the form stay as
    /// they are: observed for a new field.
    pub(crate) fn end_naming(&mut self, key: bool, sure: bool) -> bool {
        let window = self.win.id;
        let Some(n) = self.views.naming.take_if(|n| n.at.0 == window) else {
            return true;
        };
        let shown = self.view == View::Table && self.mode() == Mode::Browse;
        let d = self.doc.as_ref().filter(|_| shown);
        let l = d.and_then(|d| d.layouts.get(self.layout));
        // (Out of sight, it holds nothing back.)
        let l = l.filter(|l| l.id == n.at.1 && self.table_columns(n.table, l).contains(&n.field));
        let field = l.and_then(|_| d?.db.table(n.table)?.field(n.field));
        let name = n.name.trim();
        if field.is_none_or(|f| f.name == name) {
            return true;
        }
        match self.between_frames(|a| a.name_field(n.table, Some(n.field), name, sure)) {
            Ok(f) => f.is_some(),
            Err(Some(_)) if !key => true,
            Err(why) => {
                // The shortcut that ended it is dropped.
                self.edits.held = None;
                let asks = why.is_none();
                self.messages.extend(why.map(|m| (String::new(), m)));
                let select = true;
                self.views.naming = Some(Naming { select, asks, ..n });
                false
            }
        }
    }

    /// `layout` as Preview, Print and PDF lay it out in Table view: the
    /// table's columns, in their widths and as [`PaperLook`] says, on
    /// [`paper_rows`].
    pub(crate) fn table_on_paper(&self, t: u32, layout: &Layout) -> Layout {
        let Some(d) = self.doc.as_ref() else {
            return layout.clone();
        };
        let mut paper = paper_rows(&d.db, layout);
        let as_printed = PaperLook::of(layout);
        let mut title_type = None;
        let own = self.table_columns(t, layout).into_iter().map(|f| {
            let field = d.db.table(t).and_then(|x| x.field(f));
            let title = field.map(|x| x.name.clone()).unwrap_or_default();
            let to = (layout.table_occurrence & 0xFFF) as u32;
            ((to, f, title), self.views.width(d, layout, f))
        });
        let (related, widths) = related_columns(d, layout);
        let theme = theme::of_layout(&d.db.themes, layout);
        let [head, high] = [0, 1].map(|p| paper.parts[p].height);
        for ((to, f, title), width) in own.chain(related.into_iter().zip(widths)) {
            let (style, kept) = (column_style(layout, (to, f)), kept_style(layout, (to, f)));
            let (left, right) = (paper.width, paper.width + f64::from(width));
            let first = paper.width == 0.0;
            paper.width = right;
            let mut cell = |p: usize, mut rules: Vec<Rule>, o: LayoutObject| {
                let (top, height) = (paper.parts[p].top, paper.parts[p].height);
                let hex = [as_printed.title_line, as_printed.line][p];
                rules.extend(paper_line(1, 1.0, hex));
                // (Over the cell's own fill.)
                if p == 1 {
                    rules.extend(paper_line(2, 1.0, hex));
                }
                if first {
                    rules.extend(paper_line(3, 1.0, hex));
                }
                paper.objects.push(LayoutObject {
                    id: paper.objects.len() as u64 + 1,
                    bounds: Bounds {
                        top,
                        left,
                        bottom: top + height,
                        right,
                    },
                    style_raw: paper_style(&rules),
                    ..o
                });
            };
            let in_type = || as_printed.title(theme.as_deref(), &style, head);
            let rules = title_type.get_or_insert_with(in_type).clone();
            let line = printed(theme.as_deref(), &rules);
            let title = LayoutObject {
                kind: kind::TEXT,
                text: Some(shortened(&title, &line, f64::from(width) - 2.0)),
                ..Default::default()
            };
            cell(0, rules, title);
            // (A portal's column has no list on the screen either.)
            let own = to == (layout.table_occurrence & 0xFFF) as u32;
            let list = column_list(d, layout, (to, f)).filter(|_| own);
            let value = LayoutObject {
                kind: kind::FIELD,
                field: Some((0x104000 | u64::from(to), u64::from(f), 1)),
                field_flags: match concealed(d, layout, (to, f)) {
                    true => field_flags::CONCEALED,
                    false => 0,
                },
                display: list.map_or(0, |(o, _)| o.display),
                value_list: list.map(|(_, vl)| vl),
                format: Some(format_of(d, layout, (to, f))),
                ..Default::default()
            };
            let rules = as_printed.cell(theme.as_deref(), &style, kept.as_ref(), high);
            cell(1, rules, value);
        }
        // Painted from the last to the first: read from left to right.
        paper.objects.reverse();
        paper
    }

    /// Records › Sort by a column header (ascending, then descending).
    pub fn sort_by(&mut self, f: u32, order: Order) {
        if !self.pause_allows(&Act::Sort) || !self.commit_then(move |a| a.sort_by(f, order)) {
            return;
        }
        let o = match order {
            Order::Ascending => fmp12::scripts::SortOrder::Ascending,
            Order::Descending => fmp12::scripts::SortOrder::Descending,
        };
        let kept = self.occ().and_then(|o| self.kept_sorts.get(&o));
        let keep = kept.is_some_and(|k| k.keep);
        self.sort_by_key(f, o, keep);
        self.views.sorted_by = Some((f, order));
    }

    fn sort_by_key(&mut self, f: u32, order: fmp12::scripts::SortOrder, keep: bool) {
        if let Some(o) = self.occ() {
            let key = crate::browse::sort_key(o.0, f, order);
            self.sort_records(vec![key], false, keep);
        }
    }

    /// APP-10 §2.1: *Trier par liste de valeurs* › `list`, on field `f`.
    pub(crate) fn sort_by_list(&mut self, f: u32, list: u32) {
        if !self.commit_then(move |a| a.sort_by_list(f, list)) {
            return;
        }
        let kept = self.occ().and_then(|o| self.kept_sorts.get(&o));
        let keep = kept.is_some_and(|k| k.keep);
        self.sort_by_key(f, fmp12::scripts::SortOrder::Custom(list), keep);
        self.views.sorted_by = None;
    }

    /// Find mode's rows (FileMaker Pro 26.0.1): one for each request, its
    /// `cells` (occurrence and field, width) typed in as in the other views.
    /// The row entered is the current request.
    fn request_rows(
        &mut self,
        ui: &mut egui::Ui,
        t: u32,
        layout: &Layout,
        frame: &Frame,
        cells: &[((u32, u32), f32, Look)],
    ) {
        let globals = self.engine.as_ref().map(|e| e.session.globals.clone());
        let globals = globals.unwrap_or_default();
        let Some(d) = self.doc.as_mut() else { return };
        // LAY-15 §2.4: after a pick, the next cell, as Tab goes.
        if controls::leaving(ui.ctx()).is_some() {
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::Next));
        }
        // Each column's field as the layout shows it, in a cell's look.
        let columns: Vec<(LayoutObject, Look, f32)> = (cells.iter())
            .map(|&((to, f), width, ref look)| {
                let own = LayoutObject {
                    kind: kind::FIELD,
                    field: Some((to.into(), f.into(), 1)),
                    field_flags: field_flags::FO_DEFAULT,
                    ..Default::default()
                };
                (
                    front(d, layout, (to, f)).cloned().unwrap_or(own),
                    look.clone(),
                    width,
                )
            })
            .collect();
        let layout_to = (layout.table_occurrence & 0xFFF) as u32;
        let c = DrawCtx {
            table: t,
            mode: Mode::Find,
            frames: false,
            plain: false,
            record: None,
            at: (t, layout_to, None),
            current: false,
            globals: &globals,
            drafts: &Default::default(),
            layout_to,
            found: engine::FoundSet {
                table: t,
                records: &[],
                sort: &[],
            },
            sort: &[],
            over: crate::SumOver::Record,
            cell: true,
            grow: None,
        };
        let wide = MARGIN + cells.iter().map(|x| x.1).sum::<f32>();
        let size = egui::vec2(wide, heights(&d.db, layout).1);
        // The insertion point asked for goes to the current request's row.
        let asked = crate::find_focus_id();
        let mut focus = ui.data_mut(|d| d.remove_temp::<u64>(asked));
        let mut entered = None;
        let mut rows = Vec::new();
        for i in 0..self.requests.len().max(self.req + 1) {
            let current = i == self.req;
            let request = match self.requests.get_mut(i) {
                Some(r) if !current => &mut r.0,
                _ => &mut self.request,
            };
            let row = paint_row(ui, size, (i, current), frame);
            if ui.input(|x| x.pointer.any_pressed()) && ui.rect_contains_pointer(row) {
                entered = Some(i);
            }
            if current && let Some(o) = focus.take() {
                ui.data_mut(|d| d.insert_temp(asked, o));
            }
            // (Of its own, not to push the next row.)
            let own = egui::UiBuilder::new().id_salt(("request", i)).max_rect(row);
            let own = &mut ui.new_child(own);
            let painter = own.painter().clone();
            let mut x = row.left() + MARGIN;
            for (o, look, width) in &columns {
                let cell =
                    egui::Rect::from_min_size(egui::pos2(x, row.top()), egui::vec2(*width, size.y));
                x += width;
                painter.vline(
                    cell.right() - 0.5,
                    cell.y_range(),
                    Stroke::new(1.0, rgb(frame.line)),
                );
                let Some((to, f, _)) = o.field else { continue };
                let (to, f) = ((to & 0xFFF) as u32, f as u32);
                let Some(table) = d.db.table_of(to).map(|x| x.id) else {
                    continue;
                };
                let key = script::criterion_key(&d.db, layout_to, to, f);
                let id = own.scope_id().with(("find", o.id, key));
                rows.push((i, [id, controls::pop_button(id)]));
                crate::draw_field(
                    own,
                    &painter,
                    d,
                    &c,
                    o,
                    look,
                    cell,
                    (table, None, f, 1),
                    request,
                    &mut self.dirty,
                    &mut Vec::new(),
                );
            }
            if current {
                focus = ui.data_mut(|d| d.remove_temp(asked));
            }
        }
        if let Some(o) = focus {
            ui.data_mut(|d| d.insert_temp(asked, o));
        }
        let focused = ui.memory(|m| m.focused());
        let has = |r: &&(usize, [egui::Id; 2])| focused.is_some_and(|f| r.1.contains(&f));
        let entered = entered.or(rows.iter().find(has).map(|r| r.0));
        if let Some(i) = entered.filter(|i| *i != self.req) {
            self.switch_request(i);
            self.find_focus = None;
        }
    }

    /// Table view (VIS-33): a header of the column titles, rows in the
    /// field's font after a 23 pt margin, both as high as the file says (25
    /// and 22 pt by default), a « + » to create a field, the related fields
    /// of the layout's portals (« ::Montant », the first related record's
    /// value) and a dark row that adds a record. In Find mode, the titles
    /// alone over [`App::request_rows`].
    pub fn table_view(
        &mut self,
        ui: &mut egui::Ui,
        t: u32,
        layout: &Layout,
        found: &[usize],
        looks: &[Look],
    ) {
        let lid = layout.id;
        let find = self.mode() == Mode::Find;
        let cols = self.table_columns(t, layout);
        let occ = self.occ();
        let cur = occ.and_then(|o| self.current.get(&o).copied()).unwrap_or(0);
        let sorted = occ.is_some_and(|o| self.sorted.get(&o) == Some(&true));
        let Some(d) = self.doc.as_ref() else { return };
        let Some(tbl) = d.db.table(t) else { return };
        let names: BTreeMap<u32, (String, bool, bool)> = tbl
            .fields
            .iter()
            .map(|f| {
                let num = f.data_type == fmp12::schema::DataType::Number;
                let read = f.calc.is_some() || f.kind == fmp12::schema::FieldKind::Summary;
                (f.id, (f.name.clone(), read, num))
            })
            .collect();
        let look = |f: Option<u32>| column_object(layout, f).and_then(|i| looks.get(i));
        let layout_to = (layout.table_occurrence & 0xFFF) as u32;
        let (related, rel_widths) = related_columns(d, layout);
        let hides = |to: u32, f: u32| concealed(d, layout, (to, f));
        let hidden: Vec<bool> = cols.iter().map(|f| hides(layout_to, *f)).collect();
        let rel_hidden: Vec<bool> = related.iter().map(|r| hides(r.0, r.1)).collect();
        let widths: Vec<f32> = (cols.iter())
            .map(|f| self.views.width(d, layout, *f))
            .collect();
        let total_w = widths.iter().sum::<f32>() + rel_widths.iter().sum::<f32>();
        let (head, high) = heights(&d.db, layout);
        // As on paper: the fields' own type, and FileMaker's frame.
        let as_printed = PaperLook::of(layout);
        let frame = as_printed.frame(layout);
        let theme = theme::of_layout(&d.db.themes, layout);
        let theme = theme.as_deref();
        let own = cols.iter().map(|f| (layout_to, *f));
        let of_other = related.iter().map(|r| (r.0, r.1));
        let in_cell = |at| {
            let (style, kept) = (column_style(layout, at), kept_style(layout, at));
            printed(
                theme,
                &as_printed.cell(theme, &style, kept.as_ref(), high.into()),
            )
        };
        let first = own.clone().chain(of_other.clone()).next();
        let cells: Vec<Look> = own.map(in_cell).collect();
        let rel_cells: Vec<Look> = of_other.map(in_cell).collect();
        let title_style = first.map(|at| column_style(layout, at)).unwrap_or_default();
        let title_look = printed(theme, &as_printed.title(theme, &title_style, head.into()));
        let mut action: Option<Action> = None;
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let full = ui.available_width().max(MARGIN + total_w + PLUS);
        // Header: titles, sort arrows, resize handles, the column menu.
        let (hdr, _) = ui.allocate_exact_size(egui::vec2(full, head), egui::Sense::hover());
        // It stays at the window's top while the rows scroll.
        let window = ui.clip_rect();
        let hdr = hdr.translate(egui::vec2(0.0, (window.top() - hdr.top()).max(0.0)));
        let painter = ui.painter_at(hdr);
        let mac = cfg!(target_os = "macos");
        let (strip, margin) = if frame.edged {
            let end = MARGIN + total_w + if find { 0.0 } else { PLUS };
            (hdr.with_max_x(hdr.left() + end), MARGIN / 2.0)
        } else {
            (hdr, MARGIN)
        };
        painter.rect_filled(strip, 0.0, rgb(frame.titles[0]));
        let low = strip.min + egui::vec2(margin, head / 2.0);
        let low = egui::Rect::from_min_max(low, strip.max);
        painter.rect_filled(low, 0.0, rgb(frame.titles[1]));
        let title_line = Stroke::new(1.0, rgb(frame.title_line));
        if mac {
            painter.vline(hdr.left() + MARGIN - 0.5, hdr.y_range(), title_line);
        }
        painter.hline(
            hdr.x_range(),
            hdr.bottom() - 0.5,
            Stroke::new(1.0, rgb(frame.line)),
        );
        chrome::region(
            ui,
            egui::Rect::from_min_max(hdr.min + egui::vec2(MARGIN, 0.0), hdr.max),
            tv("Table header"),
        );
        let title = |ui: &egui::Ui, cell: egui::Rect, s: &str, salt, sense| {
            // Named without its sort arrow.
            let label = s.trim_end_matches(['▲', '▼']).trim_end();
            let (lk, arrow) = (&title_look, &s[label.len()..]);
            let width = f64::from(cell.width()) - 2.0;
            let width = width - crate::display::one_line_width(lk, arrow);
            cell_line(ui, cell, &(shortened(label, lk, width) + arrow), lk);
            ui.painter()
                .vline(cell.right() - 0.5, cell.y_range(), title_line);
            let r = ui
                .interact(cell, ui.scope_id().with(("col", salt)), sense)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColumnHeader, true, label));
            crate::fonts::note(ui.ctx(), r.id, family(lk), lk.font_size);
            r
        };
        // The fields without a column, each to show one.
        let others = |ui: &mut egui::Ui, action: &mut Option<Action>| {
            for (id, (n, _, _)) in names.iter().filter(|(id, _)| !cols.contains(id)) {
                if ui.button(n).clicked() {
                    let id = *id;
                    *action = Some(Box::new(move |a: &mut App| {
                        a.show_column(lid, (layout_to, id), true);
                    }));
                    ui.close();
                }
            }
        };
        let still = egui::Sense::click();
        let own = if find {
            still
        } else {
            egui::Sense::click_and_drag()
        };
        let mut titles = Vec::new();
        let mut x = hdr.left() + MARGIN;
        for (k, &f) in cols.iter().enumerate() {
            let w = widths[k];
            let cell = egui::Rect::from_min_size(egui::pos2(x, hdr.top()), egui::vec2(w, head));
            x += w;
            let (name, _, _) = names.get(&f).cloned().unwrap_or_default();
            let arrow = match self.views.sorted_by {
                Some((sf, o)) if sf == f && sorted => {
                    if o == Order::Descending {
                        " ▼"
                    } else {
                        " ▲"
                    }
                }
                _ => "",
            };
            let r = title(ui, cell, &format!("{name}{arrow}"), (0, f), own);
            if find {
                continue;
            }
            if r.double_clicked() {
                action = Some(Box::new(move |a: &mut App| a.name_column(t, lid, Some(f))));
            } else if r.clicked() {
                let o = match self.views.sorted_by {
                    Some((sf, Order::Ascending)) if sf == f && sorted => Order::Descending,
                    _ => Order::Ascending,
                };
                action = Some(Box::new(move |a: &mut App| a.sort_by(f, o)));
            }
            r.context_menu(|ui| {
                if ui.button(tv("Sort Ascending")).clicked() {
                    action = Some(Box::new(move |a: &mut App| a.sort_by(f, Order::Ascending)));
                    ui.close();
                }
                if ui.button(tv("Sort Descending")).clicked() {
                    action = Some(Box::new(move |a: &mut App| a.sort_by(f, Order::Descending)));
                    ui.close();
                }
                if ui.button(tv("Unsort")).clicked() {
                    action = Some(Box::new(|a: &mut App| {
                        a.unsort();
                        a.views.sorted_by = None;
                    }));
                    ui.close();
                }
                ui.separator();
                let mut total = self.views.totals.contains(&(lid, f));
                if ui.checkbox(&mut total, tv("Show Total")).clicked() {
                    action = Some(Box::new(move |a: &mut App| {
                        if !a.views.totals.remove(&(lid, f)) {
                            a.views.totals.insert((lid, f));
                        }
                    }));
                    ui.close();
                }
                if ui.button(tv("Hide Field")).clicked() {
                    action = Some(Box::new(move |a: &mut App| {
                        a.show_column(lid, (layout_to, f), false);
                    }));
                    ui.close();
                }
                ui.menu_button(tv("Add Field"), |ui| others(ui, &mut action));
            });
            titles.push((cell, r));
        }
        for (k, (cell, r)) in titles.iter().enumerate() {
            let f = cols[k];
            // Move: drag the title, to in front of the first column whose
            // middle is past the pointer.
            let left = egui::PointerButton::Primary;
            let dropped = r.drag_stopped_by(left);
            let dragged = r.dragged_by(left) || dropped;
            if let Some(p) = r.interact_pointer_pos().filter(|_| dragged) {
                let n = titles.iter().filter(|t| t.0.center().x < p.x).count();
                let mut order = cols.clone();
                order.remove(k);
                order.insert(if n > k { n - 1 } else { n }, f);
                if !dropped {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                if order != cols && dropped {
                    action = Some(Box::new(move |a: &mut App| {
                        a.move_column(t, lid, (layout_to, f), order);
                    }));
                } else if order != cols {
                    let at = titles.get(n).map_or(x, |t| t.0.left());
                    painter.vline(at, hdr.y_range(), Stroke::new(3.0, rgb(0x6D6D6D)));
                }
            }
            // Resize: drag the right edge. (It is over the next title too.)
            let edge = egui::Rect::from_center_size(cell.right_center(), egui::vec2(6.0, head));
            let drag = ui
                .interact(edge, ui.scope_id().with(("resize", f)), egui::Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if drag.dragged() && drag.drag_delta().x != 0.0 {
                let nw = (widths[k] + drag.drag_delta().x).clamp(30.0, 10_000.0);
                self.views.widths.insert((lid, f), nw);
            }
            if drag.drag_stopped() {
                action = Some(Box::new(move |a: &mut App| {
                    a.keep_width(lid, (layout_to, f));
                }));
            }
        }
        // ponytail: related columns are read-only, not sortable nor
        // resizable; add when the table view keeps occurrence columns.
        for (k, (_, _, name)) in related.iter().enumerate() {
            let cell = egui::Rect::from_min_size(
                egui::pos2(x, hdr.top()),
                egui::vec2(rel_widths[k], head),
            );
            title(ui, cell, name, (1, k as u32), still);
            x += rel_widths[k];
        }
        // What the header covers is neither drawn nor clicked.
        let below = window.with_min_y(hdr.bottom().min(window.bottom()));
        if find {
            ui.set_clip_rect(below);
            let own = cols.iter().map(|f| (layout_to, *f)).zip(widths);
            let related = related.iter().map(|r| (r.0, r.1)).zip(rel_widths);
            let looks = cells.into_iter().chain(rel_cells);
            let cells: Vec<_> = (own.chain(related).zip(looks))
                .map(|((field, width), lk)| (field, width, lk))
                .collect();
            return self.request_rows(ui, t, layout, &frame, &cells);
        }
        let told = !self.messages.is_empty();
        let me = (self.win.id, lid);
        if let Some(n) = self.views.naming.as_mut().filter(|n| n.at == me) {
            if let Some(k) = cols.iter().position(|c| *c == n.field) {
                action = name_box(ui, titles[k].0, n, told).or(action);
            }
            if n.asks
                && let Some(sure) = crate::manage_db::ask_odd_name(ui.ctx())
            {
                n.asks = false;
                action = sure.then(|| -> Action {
                    Box::new(|a| {
                        a.end_naming(true, true);
                    })
                });
            }
        }
        // « + »: a new field; its menu shows a hidden one.
        let plus = egui::Rect::from_min_size(egui::pos2(x, hdr.top()), egui::vec2(PLUS, head));
        let p = ui.painter();
        if mac {
            p.vline(plus.right() - 0.5, plus.y_range(), title_line);
        } else {
            p.rect_filled(plus, 0.0, rgb(0xD4D4D4));
        }
        p.text(
            plus.center(),
            egui::Align2::CENTER_CENTER,
            "+",
            chrome::font(14.0),
            rgb(0x666666),
        );
        let r = ui.interact(
            plus,
            ui.scope_id().with("create_field"),
            egui::Sense::click(),
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tv("Create Field")));
        if r.clicked() {
            action = Some(Box::new(move |a: &mut App| a.name_column(t, lid, None)));
        }
        if names.keys().any(|f| !cols.contains(f)) {
            r.context_menu(|ui| others(ui, &mut action));
        }
        ui.set_clip_rect(below);
        let last_sort = self.current_sort().to_vec();
        let fixed = self.records_fixed();
        let Some(d) = self.doc.as_mut() else { return };
        let shown = d.shown(t, found, &last_sort);
        // Summary fields among the columns: worked out once.
        let sums: Vec<u32> = (d.db.table(t).iter())
            .flat_map(|x| &x.fields)
            .filter(|f| f.kind == fmp12::schema::FieldKind::Summary)
            .map(|f| f.id)
            .collect();
        let infos: Vec<_> = (cols.iter())
            .map(|f| context::field_info(&d.db, layout_to, *f))
            .collect();
        let lists: Vec<_> = (cols.iter())
            .map(|f| column_list(d, layout, (layout_to, *f)))
            .collect();
        let calendars: Vec<_> = (cols.iter())
            .map(|f| front(d, layout, (layout_to, *f)).filter(|o| o.display == 6))
            .collect();
        let holds_file = |f: &u32| {
            let field = d.db.table(t).and_then(|x| x.field(*f));
            field.is_some_and(|x| x.data_type == DataType::Container)
        };
        let files: Vec<bool> = cols.iter().map(holds_file).collect();
        let formats: Vec<_> = (cols.iter())
            .map(|f| format_of(d, layout, (layout_to, *f)))
            .collect();
        let rel_formats: Vec<_> = (related.iter())
            .map(|r| format_of(d, layout, (r.0, r.1)))
            .collect();
        let (lang, loc) = (crate::file_language(d), d.db.locale.clone());
        // LAY-15 §2.4: after a pick, the next cell, as Tab goes.
        if controls::leaving(ui.ctx()).is_some() {
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::Next));
        }
        let mut clicked_row = None;
        let mut pressed = false;
        let mut dirty = false;
        let row_w = MARGIN + total_w;
        let paint = |ui: &egui::Ui, cell: egui::Rect, v: &str, lk: &Look, color: Option<_>| {
            let own = color.map(|color| Look {
                color,
                ..lk.clone()
            });
            cell_line(ui, cell, v, own.as_ref().unwrap_or(lk));
        };
        // (Less the column's line.)
        let room = |lk: &Look, cell: egui::Rect| {
            let text = crate::display::text_box(lk, kind::FIELD, cell);
            (lk.font(), text.width() - 1.0)
        };
        // A cell's own fill, and the column's line.
        let behind = |ui: &egui::Ui, cell: egui::Rect, lk: &Look| {
            if let Some(fill) = lk.background {
                let inside = cell.with_max_y(cell.bottom() - 1.0);
                ui.painter().rect_filled(inside, 0.0, fill);
            }
            ui.painter().vline(
                cell.right() - 0.5,
                cell.y_range(),
                Stroke::new(1.0, rgb(frame.line)),
            );
        };
        let cell_text =
            |ui: &egui::Ui, cell: egui::Rect, v: &(String, _), title: &str, lk: &Look| {
                let (v, color) = (v.0.as_str(), v.1);
                let r = ui.interact(
                    cell,
                    ui.scope_id()
                        .with(("ro", cell.min.x as i32, cell.min.y as i32)),
                    egui::Sense::click(),
                );
                let empty = v.is_empty();
                r.widget_info(|| {
                    let mut info = egui::WidgetInfo::labeled(egui::Role::Cell, true, title);
                    // An empty related cell is named by its column (VIS-33).
                    if !(empty && title.starts_with("::")) {
                        info.label = None;
                        info.current_text_value = Some(v.to_owned());
                    }
                    info
                });
                // An empty cell has no text: the table's own font.
                if empty {
                    crate::fonts::note(ui.ctx(), r.id, "Segoe UI", 11.0);
                } else {
                    crate::fonts::note(ui.ctx(), r.id, family(lk), lk.font_size);
                }
                paint(ui, cell, v, lk, color);
                r
            };
        // The rows in sight, and the one whose cell has the focus (egui
        // takes the focus from an editor not shown).
        let (top, clip) = (ui.cursor().top(), ui.clip_rect());
        let at = |y: f32| (((y - top) / high).floor().max(0.0) as usize).min(found.len());
        let mut rows: Vec<usize> =
            (at(clip.top())..(at(clip.bottom()) + 1).min(found.len())).collect();
        let focus = ui.memory(|m| m.focused());
        let entered = {
            let cell = |rec: usize| {
                cols.iter().any(|f| {
                    let cell = ui.scope_id().with(("cell", rec, *f));
                    let file = container::id(ui, (t, rec, *f, 1));
                    let ids = [cell, controls::pop_button(cell), file];
                    // (An open menu has the focus itself.)
                    focus.is_some_and(|id| ids.contains(&id)) || controls::pop_open(ui.ctx(), cell)
                })
            };
            // The entered row is the current one, found without a search.
            (found.get(cur).is_some_and(|r| cell(*r))).then_some(cur)
        };
        // New Record enters the row's first cell that can be entered, a
        // picture's too (as FileMaker Pro 26).
        let first = ui.data_mut(|d| d.remove_temp::<u64>(crate::find_focus_id()));
        let mut enter = first == Some(0) && cur < found.len();
        if let Some(i) = entered
            .or(enter.then_some(cur))
            .filter(|i| !rows.contains(i))
        {
            rows.push(i);
            rows.sort_unstable();
        }
        if let Some(&rec) = found.get(cur) {
            let y = head + high * cur as f32;
            let row = crate::windows::Row {
                of: (self.layout, crate::View::Table, rec, cur),
                y: [y, y + high],
                covered: [head, 0.0],
            };
            row.drawn(ui.ctx());
        }
        let mut next = 0;
        let gap = |ui: &mut egui::Ui, n: usize| {
            if n > 0 {
                ui.allocate_exact_size(egui::vec2(row_w, high * n as f32), egui::Sense::hover());
            }
        };
        for i in rows {
            let rec = found[i];
            gap(ui, i - next);
            next = i + 1;
            let size = egui::vec2(row_w, high);
            let row = paint_row(ui, size, (i, i == cur), &frame);
            if mac {
                paint_last(ui.painter(), row, &frame);
            }
            if ui.input(|x| x.pointer.any_pressed()) && ui.rect_contains_pointer(row) {
                clicked_row = Some(i);
                pressed = true;
            }
            // Lists, menus and calendars show their arrow or icon in the row
            // being edited only (FileMaker Pro 26).
            let arrows = entered == Some(i);
            let mut x = row.left() + MARGIN;
            for (k, &f) in cols.iter().enumerate() {
                let (w, in_cell) = (widths[k], &cells[k]);
                let mut cell =
                    egui::Rect::from_min_size(egui::pos2(x, row.top()), egui::vec2(w, high));
                if k == 0 && frame.edged {
                    cell.min.x += 1.0;
                }
                behind(ui, cell, in_cell);
                x += w;
                let (name, is_calc, _) = names.get(&f).cloned().unwrap_or_default();
                if !d.db.can_see(t, rec, f) {
                    let text = (tr(engine::NO_ACCESS_TEXT).to_owned(), None);
                    cell_text(ui, cell, &text, &name, in_cell);
                    continue;
                }
                // A picture or a file is drawn, as in the other views: no
                // text goes into its cell.
                if files[k] {
                    let target = (t, rec, f, 1);
                    let folder = d.path.as_deref().and_then(std::path::Path::parent);
                    if !is_calc {
                        let open = i == cur && d.db.can_edit_field(t, rec, f);
                        if open && std::mem::take(&mut enter) {
                            let id = container::id(ui, target);
                            ui.memory_mut(|m| m.request_focus(id));
                        }
                        // The row is taken once, or a key that goes to
                        // another record would be undone.
                        container::enter(ui, target, |ev| {
                            if ev == fmp12::triggers::event::OBJECT_ENTER {
                                clicked_row = Some(i);
                            }
                        });
                    }
                    let (p, v) = (ui.painter().clone(), d.db.value_rep(t, rec, f, 1));
                    if let Some(lk) = look(Some(f))
                        && let Some(a) = container::draw(ui, &p, lk, cell, &v, target, folder)
                        && container::perform(ui.ctx(), &mut d.db, a, target, folder)
                    {
                        crate::typed(ui.ctx(), t, &mut dirty);
                    }
                    continue;
                }
                if is_calc || !d.db.can_edit_field(t, rec, f) {
                    // As the window sees it: summaries over the found set.
                    let fs = engine::FoundSet {
                        table: t,
                        records: found,
                        sort: &last_sort,
                    };
                    let v = if sums.contains(&f) {
                        shown.sums.at(&d.db, (t, f), rec, found, &last_sort)
                    } else {
                        let v = d.db.shown_value(t, rec, f, 1, Some(fs));
                        v.unwrap_or_else(calc::Value::empty)
                    };
                    let v = if hidden[k] {
                        (
                            crate::controls::bullets(&d.db.plain_text(&v)).to_owned(),
                            None,
                        )
                    } else {
                        let of = (&formats[k], layout_to, f);
                        let v = (&v, d.db.stored_rep(t, rec, f, 1));
                        cell_value(ui, d, of, v, room(in_cell, cell))
                    };
                    let r = cell_text(ui, cell, &v, &name, in_cell);
                    // APP-10 C15, as in the other views: a calculation has
                    // the field's menu, a summary none.
                    if is_calc && !sums.contains(&f) {
                        let focus = crate::toolbar::Focus {
                            id: r.id,
                            record: Some((t, rec, f)),
                            find: None,
                        };
                        let info = infos.get(k).and_then(Option::as_ref);
                        context::offer_calculation(&r, focus, f, info, in_cell.font_size);
                    }
                    continue;
                }
                // LAY-03 v1.13 V72: dates, times and timestamps are edited
                // and read as in a form (in the system's form under its
                // settings), and a refused entry shows the same alert.
                let sys_loc = crate::system_type(&d.db, t, f).map(|x| (x, d.db.locale.clone()));
                let edit_id = ui.scope_id().with(("cell", rec, f));
                let set = lists[k].is_some_and(|(o, _)| o.display > 2);
                if i == cur && !set && std::mem::take(&mut enter) {
                    let menu = lists[k].is_some_and(|(o, _)| o.display == 2);
                    let id = if menu {
                        controls::pop_button(edit_id)
                    } else {
                        edit_id
                    };
                    ui.memory_mut(|m| m.request_focus(id));
                }
                let refusing = crate::refusing(ui, edit_id);
                let prohibited = d.db.entry_refused(t, f);
                let more = lists[k].map(|(o, _)| {
                    let more = crate::list_more(ui.ctx(), d, o, edit_id, &mut dirty);
                    (more, o.field_flags)
                });
                let more = more.unwrap_or_default();
                // LAY-15 §2.7: a pop-up menu fills its cell, and so do
                // checkboxes and radio buttons.
                if let Some((o, vl)) = lists[k].filter(|(o, _)| o.display > 1)
                    && let Some(lk) = look(Some(f))
                {
                    let open = set || controls::pop_open(ui.ctx(), edit_id);
                    let seen_from = Some((layout_to, rec));
                    let items = if open {
                        d.list_items(vl, seen_from)
                    } else {
                        Default::default()
                    };
                    let texts = d.list_texts(vl, seen_from);
                    let was = d.db.field_text(t, rec, f, 1);
                    let (entered, pick) = if set {
                        let other = o.field_flags & field_flags::OTHER != 0;
                        let other = other.then_some(edit_id);
                        // (Of its own, not to push the next row.)
                        let own = egui::UiBuilder::new().id_salt(edit_id).max_rect(cell);
                        let own = &mut ui.new_child(own);
                        let set = (&items.0[..], &texts);
                        // (A cell doesn't follow the theme's places.)
                        let item = None;
                        let lk = &Look { item, ..lk.clone() };
                        let v = controls::value_set(own, lk, cell, o.display, set, &was, other);
                        (v.is_some(), v.map(controls::Pick::Value))
                    } else {
                        let arrow = arrows && o.field_flags & field_flags::ARROW != 0;
                        let at = (edit_id, cell, arrow, open);
                        let list = (&items, &texts, &was[..]);
                        let (r, pick) = controls::pop_up(ui, in_cell, at, list, &more.0);
                        (r.gained_focus(), pick)
                    };
                    if entered {
                        clicked_row = Some(i);
                        container::leave(ui.ctx());
                    }
                    let other = controls::dialog(ui.ctx(), edit_id, controls::Ask::Other, "");
                    let mut v = other.map(|v| controls::with_other(o.display, &was, &items.0, &v));
                    match pick {
                        Some(controls::Pick::Value(x)) => v = Some(x),
                        Some(controls::Pick::Ask(a)) => crate::ask(ui.ctx(), edit_id, a, &was),
                        None => {}
                    }
                    if v.is_some() && prohibited {
                        crate::editing::refuse(ui.ctx(), None);
                    } else if let Some(v) = v
                        && let Some(tb) = d.db.table_mut(t, rec)
                        && let Some(s) = tb.raw_edit(rec, f)
                    {
                        *s = v;
                        tb.changed_at(rec, f);
                        crate::typed(ui.ctx(), t, &mut dirty);
                        touch(&mut d.db, (t, rec, f));
                        let read = !calc::functions::use_system_formats().0;
                        let edit = (edit_id, None, Some(was), sys_loc.as_ref());
                        let state = (true, true, read, false);
                        crate::commit_entry(ui.ctx(), &mut d.db, (t, rec, f), state, edit);
                    }
                    continue;
                }
                // A drop-down list is typed in, its list under it.
                let drop = lists[k].filter(|(o, _)| o.display == 1).map(|(o, vl)| {
                    let list = (vl, Some((layout_to, rec)));
                    crate::drop_items(ui, d, o, edit_id, list)
                });
                let keys = controls::drop_keys(ui, edit_id);
                let focused = ui.memory(|m| m.has_focus(edit_id));
                // Not entered, a cell shows its field's format.
                let shown = (!focused && !hidden[k]).then(|| {
                    let v = d.db.value_rep(t, rec, f, 1);
                    let v = (&v, d.db.stored_rep(t, rec, f, 1));
                    let of = (&formats[k], layout_to, f);
                    cell_value(ui, d, of, v, room(in_cell, cell))
                });
                let Some(s) = d.db.table_mut(t, rec).and_then(|x| x.raw_edit(rec, f)) else {
                    continue;
                };
                let was = s.clone();
                let held = crate::system_edit(ui, edit_id, s, sys_loc.as_ref());
                if prohibited {
                    // Tab and Return go on from a cell.
                    crate::editing::refuse_entry(
                        ui,
                        edit_id,
                        fmp12::layouts::field_flags::FO_DEFAULT
                            | fmp12::layouts::field_flags::FO_NEXT_RETURN,
                    );
                }
                let before = context::before_editor(ui, edit_id);
                let typed_from = (s.clone(), crate::editing::selection(ui.ctx(), edit_id));
                // A cell not entered shows what it will hold once it is.
                let mut form = (held.is_none() && !focused)
                    .then_some(sys_loc.as_ref())
                    .flatten()
                    .map(|(ty, loc)| crate::system_form(s, *ty, loc));
                let copy = form.clone().unwrap_or_else(|| s.clone());
                let mut ro = copy.as_str();
                let buf: &mut dyn egui::TextBuffer = match &mut form {
                    _ if prohibited => &mut ro,
                    Some(x) => x,
                    None => s,
                };
                // Not entered, a concealed text does not tell its length.
                let dots = hidden[k] && !focused;
                let color = match focused {
                    true => in_cell.color,
                    false => egui::Color32::TRANSPARENT,
                };
                // What is typed stands where the text was drawn.
                let inside = crate::display::text_box(in_cell, kind::FIELD, cell);
                let mut margin = egui::Margin {
                    left: (inside.left() - cell.left()).round() as i8,
                    right: (cell.right() - inside.right()).round() as i8,
                    ..egui::Margin::ZERO
                };
                let mut down = egui::Align::Center;
                if focused && in_cell.valign != 1 {
                    let like = a_cell();
                    let (line, _) = crate::display::edit_place(&like, in_cell, cell, buf.as_str());
                    let half = ui.fonts_mut(|f| f.row_height(&in_cell.font())) / 2.0;
                    if in_cell.valign == 0 {
                        down = egui::Align::Min;
                        margin.top = (line.center().y - half - cell.top()).round() as i8;
                    } else {
                        down = egui::Align::Max;
                        margin.bottom = (cell.bottom() - half - line.center().y).round() as i8;
                    }
                }
                let across = [egui::Align::Min, egui::Align::Center, egui::Align::Max];
                // (An editor higher than its cell does not push the next row.)
                let r = ui.place(
                    cell,
                    in_cell
                        .edit(buf)
                        .id(edit_id)
                        .password(hidden[k])
                        .align(egui::Align2([across[in_cell.align as usize], down]))
                        .frame(egui::Frame::NONE.inner_margin(margin))
                        .text_color(color)
                        .min_size(cell.size()),
                );
                if dots {
                    paint(ui, cell, crate::controls::bullets(s), in_cell, None);
                } else if let Some((text, color)) = shown {
                    paint(ui, cell, &text, in_cell, color);
                }
                // APP-10 §2.1: the field's menu, as in the other views.
                context::after_editor(ui, &r, before);
                let focus = crate::toolbar::Focus {
                    id: edit_id,
                    record: Some((t, rec, f)),
                    find: None,
                };
                let info = infos.get(k).and_then(Option::as_ref);
                context::offer_field(&r, focus, f, info, in_cell.font_size);
                if r.has_focus() {
                    crate::toolbar::set_focus(ui.ctx(), focus);
                    if let Some(lk) = look(Some(f)) {
                        crate::textstyle::remember(ui.ctx(), edit_id, lk);
                    }
                }
                crate::fonts::note(ui.ctx(), r.id, family(in_cell), in_cell.font_size);
                // (egui says so of a read-only text too.)
                let mut changed = r.changed() && !prohibited;
                let typed = changed;
                let form = |v: &String| match &sys_loc {
                    Some((ty, loc)) if held.is_some() => crate::system_form(v, *ty, loc),
                    _ => v.clone(),
                };
                if let Some((list, auto)) = &drop {
                    let at = (edit_id, [cell; 2], more.1, arrows);
                    let (list, keys) = ((list, *auto && !prohibited), (&keys[..], lang));
                    let of = ((t, rec, f), &mut *s);
                    let (other, _) = crate::after_drop_down(
                        ui,
                        &r,
                        at,
                        list,
                        keys,
                        &more.0,
                        of,
                        typed_from.clone(),
                        form,
                        (prohibited, false),
                    );
                    changed |= other;
                }
                if typed {
                    let after = (s.clone(), crate::editing::selection(ui.ctx(), edit_id));
                    crate::editing::record(ui.ctx(), (t, rec, f), typed_from, after);
                }
                let mut left = r.lost_focus() && !refusing;
                let mut read = !calc::functions::use_system_formats().0;
                let mut day = None;
                if let Some(o) = calendars[k] {
                    let icon = arrows && o.field_flags & field_flags::ARROW != 0;
                    let icon = icon.then_some((ui.painter(), rgb(0x282828)));
                    let at = (edit_id, cell, r.has_focus());
                    let loc = (&loc, held.is_some());
                    day = crate::after_calendar(ui, at, icon, s, loc, form, prohibited);
                    left |= day.is_some();
                    changed |= day.is_some();
                }
                let edit = (edit_id, (t, rec, f), focused, refusing);
                let edit_before =
                    crate::system_edit_end(ui, edit, s, held, &mut left, &mut changed);
                if edit_before.is_some() {
                    read = day.is_none();
                    if let Some(v) = day {
                        *s = v;
                    }
                }
                if r.gained_focus() {
                    clicked_row = Some(i);
                    container::leave(ui.ctx());
                    ui.data_mut(|x| {
                        x.remove_temp::<bool>(edit_id.with("refocus"));
                        x.insert_temp(edit_id.with("before"), s.clone());
                    });
                }
                if *s != was
                    && let Some(tb) = d.db.table_mut(t, rec)
                {
                    tb.changed_at(rec, f);
                }
                if r.has_focus() {
                    ui.data_mut(|x| x.insert_temp(crate::editing::cell_id(), edit_id));
                }
                if changed {
                    crate::typed(ui.ctx(), t, &mut dirty);
                    touch(&mut d.db, (t, rec, f));
                }
                let state = (changed, left, read, refusing);
                let edit = (edit_id, edit_before, Some(was), sys_loc.as_ref());
                crate::commit_entry(ui.ctx(), &mut d.db, (t, rec, f), state, edit);
            }
            for (k, (to, f, name)) in related.iter().enumerate() {
                let w = rel_widths[k];
                let cell = egui::Rect::from_min_size(egui::pos2(x, row.top()), egui::vec2(w, high));
                behind(ui, cell, &rel_cells[k]);
                x += w;
                let v = d
                    .related(layout_to, rec, *to)
                    .first()
                    .and_then(|r| {
                        let at = d.db.table_of(*to)?.id;
                        let Some(v) = d.db.shown_value(at, *r, *f, 1, None) else {
                            return Some((tr(engine::NO_ACCESS_TEXT).to_owned(), None));
                        };
                        if rel_hidden[k] {
                            let v = crate::controls::bullets(&d.db.plain_text(&v));
                            return Some((v.to_owned(), None));
                        }
                        let of = (&rel_formats[k], *to, *f);
                        let v = (&v, d.db.stored_rep(at, *r, *f, 1));
                        Some(cell_value(ui, d, of, v, room(&rel_cells[k], cell)))
                    })
                    .unwrap_or_default();
                cell_text(ui, cell, &v, name, &rel_cells[k]);
            }
        }
        gap(ui, found.len() - next);
        chrome::region(
            ui,
            egui::Rect::from_min_max(
                egui::pos2(hdr.left(), hdr.bottom()),
                egui::pos2(hdr.left() + MARGIN, ui.clip_rect().bottom()),
            ),
            tv("Row margin"),
        );
        // The new-record row: dark, « + » in the margin; none in a file read-only
        // on disk (SCH-05 §2.12, X69).
        if !fixed {
            let (row, _) = ui.allocate_exact_size(egui::vec2(row_w, high), egui::Sense::click());
            let p = ui.painter();
            p.rect_filled(row, 0.0, rgb(frame.after));
            if mac {
                let line = Stroke::new(1.0, rgb(frame.line));
                p.hline(row.x_range(), row.bottom() - 0.5, line);
                let mut x = row.left() + MARGIN;
                for w in widths.iter().chain(&rel_widths) {
                    x += w;
                    p.vline(x - 0.5, row.y_range(), line);
                }
                paint_last(p, row, &frame);
                paint_margin(p, row, frame.margins[0], &frame);
            }
            p.text(
                egui::pos2(row.left() + MARGIN / 2.0, row.center().y),
                egui::Align2::CENTER_CENTER,
                "+",
                chrome::font(14.0),
                rgb(0x808080),
            );
            let r = ui.interact(
                row,
                ui.scope_id().with("new_record_row"),
                egui::Sense::click(),
            );
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tv("New Record")));
            if r.clicked() {
                action = Some(Box::new(|a: &mut App| a.new_record()));
            }
        }
        // On a Mac the margin goes on to the window's bottom.
        let end = egui::pos2(hdr.left(), ui.cursor().top());
        let rest = egui::Rect::from_min_max(end, egui::pos2(end.x + MARGIN, clip.bottom()));
        if mac && rest.is_positive() {
            let p = ui.painter();
            p.rect_filled(rest, 0.0, rgb(0xE5E5E5));
            p.vline(rest.right() - 0.5, rest.y_range(), title_line);
        }
        // Total row.
        let totals: Vec<(usize, u32)> = cols
            .iter()
            .enumerate()
            .filter(|(_, f)| self.views.totals.contains(&(lid, **f)))
            .map(|(k, f)| (k, *f))
            .collect();
        if !totals.is_empty() {
            let (row, _) = ui.allocate_exact_size(egui::vec2(row_w, high), egui::Sense::hover());
            ui.painter().rect_filled(row, 0.0, rgb(0xE1E1E1));
            for (k, f) in totals {
                let x = row.left() + MARGIN + widths[..k].iter().sum::<f32>();
                let num = names.get(&f).is_some_and(|n| n.2);
                let known = shown.totals.borrow().get(&f).cloned();
                let total = known.unwrap_or_else(|| {
                    // Only the values the account may see count.
                    let seen = |r: &usize| d.db.shown_value(t, *r, f, 1, None);
                    let values = found.iter().filter_map(seen);
                    let total = if num {
                        let number = |v: calc::Value| match v.plain() {
                            calc::Value::Number(n) => Some(n),
                            _ => None,
                        };
                        let all: Vec<_> = values.filter_map(number).collect();
                        // (Out of range, as a summary field.)
                        calc::num::sum(&all)
                            .map_or("?".into(), |n| d.db.plain_text(&calc::Value::Number(n)))
                    } else {
                        values
                            .filter(|v| !v.to_text().is_empty())
                            .count()
                            .to_string()
                    };
                    shown.totals.borrow_mut().insert(f, total.clone());
                    total
                });
                let what = tv(if num { "Total" } else { "Count" });
                let text = format!("{what} {total}");
                let cell = egui::Rect::from_min_size(
                    egui::pos2(x + 4.0, row.top()),
                    egui::vec2(widths[k] - 4.0, high),
                );
                ui.put(cell, egui::Label::new(egui::RichText::new(text).strong()));
            }
        }
        if dirty {
            self.dirty = true;
        }
        if let Some(i) = clicked_row.filter(|i| *i != cur) {
            if pressed {
                let of = (self.layout, crate::View::Table, found[i], i);
                self.row_clicked(ui.ctx(), of);
            }
            self.go_to(i);
        }
        if let Some(a) = action {
            a(self);
        }
    }
}
