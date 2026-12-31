//! *Modify Table View* (FileMaker Pro 26.0.1), from the toolbar's
//! *Modify...* in Table view: the fields of the layout's table, to show,
//! hide and move their columns and to add others. The table follows at
//! once; OK keeps the change ([`App::set_columns`]), Cancel drops it.

use eframe::egui::{self, Color32, Sense, Stroke, vec2};

use crate::chrome::rgb;
use crate::custom_menus_ui::{
    drag_handle, fill_selected, moved_by_key, ok_cancel, pick_cancel, scroll_rows,
};
use crate::design::parts_ui::padlock;
use crate::views::{self, tv};
use crate::wpf::{self, at};
use crate::{App, tr};

/// The window, open on the table of a layout.
pub(crate) struct Modify {
    pub(crate) layout: u32,
    /// The fields listed, in their columns' order, and whether each shows.
    pub(crate) rows: Vec<(u32, bool)>,
    /// The row selected.
    selected: Option<usize>,
    /// *Add Fields* is open over it, with the field picked there.
    add: Option<Option<u32>>,
}

/// Both windows' client area.
const SIZE: [f32; 2] = [280.0, 448.0];
/// Where OK is, *Cancel* beside it.
const OK: [f32; 2] = [114.0, 446.0];

/// The list of `n` fields between `top` and `bottom`: `row` draws each.
fn list(
    ui: &mut egui::Ui,
    [top, bottom]: [f32; 2],
    n: usize,
    row: impl FnMut(&mut egui::Ui, usize, egui::Rect),
) {
    let o = wpf::origin(ui);
    let r = at(o, [11.0, top, 260.0, bottom - top]);
    wpf::list_box(ui, r, rgb(0xB7D9ED));
    scroll_rows(ui, "table_fields", r.shrink(2.0), n, row);
}

/// A bin in the middle of `r`.
fn bin(p: &egui::Painter, r: egui::Rect, ink: Color32) {
    let (c, s) = (r.center().floor() + vec2(0.5, 0.5), Stroke::new(1.0, ink));
    p.hline(c.x - 2.0..=c.x + 2.0, c.y - 6.0, s);
    p.hline(c.x - 5.0..=c.x + 5.0, c.y - 4.0, s);
    let body = egui::Rect::from_min_max(c + vec2(-4.0, -4.0), c + vec2(4.0, 6.0));
    p.rect_stroke(body, 0.0, s, egui::StrokeKind::Middle);
    for x in [-1.5, 1.5] {
        p.vline(c.x + x, c.y - 1.5..=c.y + 3.5, s);
    }
}

impl App {
    /// Opens *Modify Table View* on the layout in sight. 🔸 Not observed:
    /// the record is left first, as for Sort, and an account that may not
    /// change the layout can open it too.
    pub(crate) fn modify_table(&mut self) {
        if !self.commit_then(Self::modify_table) {
            return;
        }
        let layout = self.doc.as_ref().and_then(|d| d.layouts.get(self.layout));
        if let Some((l, t)) = layout.zip(self.table()) {
            self.views.modify = Some(Modify {
                layout: l.id,
                rows: self.table_rows(t, l),
                selected: None,
                add: None,
            });
        }
    }

    /// The same for a new table, *Add Fields* open over it.
    pub(crate) fn choose_columns(&mut self) {
        self.modify_table();
        if let Some(m) = &mut self.views.modify {
            m.add = Some(None);
        }
    }

    /// *Modify Table View* and, over it, *Add Fields*.
    pub(crate) fn modify_table_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.views.modify.take() else {
            return;
        };
        let of = self.doc.as_ref().and_then(|d| {
            let l = d.layouts.iter().find(|l| l.id == m.layout)?;
            let to = (l.table_occurrence & 0xFFF) as u32;
            let occurrence = d.db.occurrences.iter().find(|o| o.id == to)?;
            Some((d, l, occurrence, d.db.table_of(to)?))
        });
        let Some((d, l, occurrence, table)) = of else {
            return;
        };
        let name = |f: u32| table.field(f).map_or("", |x| x.name.as_str());
        // A field of the form is hidden, not taken out of the list.
        let on_form = |f: u32| views::front(d, l, (occurrence.id, f)).is_some();
        let front = m.add.is_none();
        let mut ok = None;
        let shut = wpf::dialog(ctx, "modify_table", tv("Modify Table View"), SIZE, |ui| {
            let (o, n) = (wpf::origin(ui), m.rows.len());
            let mut to = moved_by_key(ui, front, m.selected, n);
            list(ui, [42.0, 406.0], n, |ui, i, rr| {
                let (f, shows) = &mut m.rows[i];
                if m.selected == Some(i) {
                    fill_selected(ui, rr);
                }
                let row = wpf::named_row(ui, rr, name(*f));
                let icon = |x: f32| at(rr.min, [x, 2.0, 16.0, 16.0]);
                wpf::check_bare(ui, icon(4.0), name(*f), shows, true);
                let top = rr.top() - 20.0 * i as f32;
                to = to.or(drag_handle(ui, icon(22.0), i, n, top));
                if on_form(*f) {
                    padlock(ui.painter(), icon(40.0));
                    let id = ui.scope_id().with(("lock", *f));
                    ui.interact(icon(40.0), id, Sense::hover())
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "🔒"));
                }
                let r = at(rr.min, [60.0, 3.0, 182.0, 15.0]);
                let text = wpf::cell(ui, r, 182.0, name(*f), wpf::ROW_INK);
                if row.clicked() || text.clicked() {
                    m.selected = Some(i);
                }
            });
            if let Some((from, to)) = to {
                let row = m.rows.remove(from);
                m.rows.insert(to, row);
                m.selected = Some(to);
            }
            let look = [rgb(0xDDDDDD), rgb(0x707070)];
            let r = |x: f32| at(o, [x, 407.0, 22.0, 22.0]);
            let add = wpf::tool_button(ui, r(11.0), tv("Add fields"), true, look, |p, r, c| {
                let font = crate::chrome::font(14.0);
                p.text(r.center(), egui::Align2::CENTER_CENTER, "+", font, c);
            });
            if add.on_hover_text(tv("Add fields")).clicked() {
                m.add = Some(None);
            }
            let added = m.selected.filter(|i| !on_form(m.rows[*i].0));
            let (what, on) = (tv("Remove fields"), added.is_some());
            let remove = wpf::tool_button(ui, r(34.0), what, on, look, bin);
            if remove.on_hover_text(what).clicked()
                && let Some(i) = added
            {
                m.rows.remove(i);
                m.selected = None;
            }
            ok = ok_cancel(ui, o, OK[0], OK[1]);
        });
        if let Some(mut pick) = m.add {
            let mut done = None;
            let shut = wpf::dialog(ctx, "table_add_fields", tv("Add Fields"), SIZE, |ui| {
                let o = wpf::origin(ui);
                // ponytail: this table's fields only; a pop-up of the others
                // when the table view has their columns.
                let of = format!("{} (“{}”)", tr("Current Table"), occurrence.name);
                wpf::text(ui, o, 11.0, 42.0, &of, wpf::INK);
                list(ui, [62.0, 429.0], table.fields.len(), |ui, i, rr| {
                    let f = &table.fields[i];
                    if pick == Some(f.id) {
                        fill_selected(ui, rr);
                    }
                    let row = wpf::named_row(ui, rr, &f.name);
                    let r = at(rr.min, [4.0, 3.0, 238.0, 15.0]);
                    let text = wpf::cell(ui, r, 238.0, &f.name, wpf::ROW_INK);
                    if row.clicked() || text.clicked() {
                        pick = Some(f.id);
                    }
                });
                done = pick_cancel(ui, o, OK, "OK", pick.is_some(), true);
            });
            m.add = Some(pick);
            if let Some(yes) = done.or(shut.then_some(false)) {
                m.add = None;
                if let Some(f) = pick.filter(|_| yes) {
                    // One in the list already shows again, in its place.
                    match m.rows.iter_mut().find(|r| r.0 == f) {
                        Some(r) => r.1 = true,
                        None => m.rows.push((f, true)),
                    }
                    m.selected = m.rows.iter().position(|r| r.0 == f);
                }
            }
        }
        let (t, layout) = (table.id, m.layout);
        match ok.or(shut.then_some(false)) {
            Some(true) => self.set_columns(t, layout, &m.rows),
            Some(false) => {}
            None => self.views.modify = Some(m),
        }
    }
}
