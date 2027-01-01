//! Layouts › Part Setup… (APP-08 §2.2): *Eléments*, the layout's parts
//! top to bottom (a lock on the parts whose place is fixed, a ⬍ handle on
//! the body and the sub-summaries), *Créer…*, *Modifier…*, *Supprimer*,
//! *Fin*; and *Elément* (Insert › Part… too): the ten kinds, a kind the
//! layout has greyed (sub-summaries aside), the first free one
//! preselected, the break field of a sub-summary, then above or below.
//! Every change is one `Formatage` step of the layout history (APP-04).
//!
//! The part options are PRN-01 v1.3 §2.6's field 2 bits (page break
//! before, after *n* with *n* in field 3, restart page numbers, allow to
//! break and discard the remainder); 🔸 the row states have no known
//! storage and are shown greyed.

use eframe::egui;
use fmp12::layouts::part;
use fmstore::undo::Action;

use super::{Designer, shift};
use crate::Doc;
use crate::i18n;

/// UI strings: English keys, French as APP-08 quotes FileMaker 26.
pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Part Setup" => "Eléments",
        "Part Definition" => "Elément",
        "Create…" => "Créer...",
        "Change…" => "Modifier...",
        "Delete" => "Supprimer",
        "Done" => "Fin",
        "Cancel" => "Annuler",
        "Top Navigation" => "Navigation de haut de page",
        "Title Header" => "En-tête initial",
        "Header" => "En-tête",
        "Leading Grand Summary" => "Récapitulatif d'en-tête",
        "Body" => "Corps",
        "Sub-summary when sorted by" => "Sous-récapitulatif après tri sur",
        "Trailing Grand Summary" => "Récapitulatif de pied de page",
        "Footer" => "Pied de page",
        "Title Footer" => "Pied de page initial",
        "Bottom Navigation" => "Navigation de bas de page",
        "Sub-summary by" => "Sous-récapitulatif par",
        "(Leading)" => "(en-tête)",
        "(Trailing)" => "(pied de page)",
        "Current Table" => "Table active",
        "Page break before each occurrence" => "Saut de page avant chaque occurrence",
        "Page break after every" => "Saut de page après",
        "occurrence(s)" => "occurrence(s)",
        "Restart page numbers after each occurrence" => {
            "N° de page initial après chaque occurrence"
        }
        "Allow part to break across page boundaries" => "Autoriser le chevauchement sur deux pages",
        "Discard remainder of part before new page" => {
            "Ne pas placer le reste sur la page suivante"
        }
        "Use alternate row state" => "Utiliser l'état rangée alternée",
        "Use active row state" => "Utiliser l'état rangée active",
        "This summary can be printed above or below the records to which it applies." => {
            "Ce récapitulatif peut être imprimé au-dessus ou au-dessous des enregistrements auxquels il s'applique."
        }
        "Print Below" => "Au-dessous",
        "Print Above" => "Au-dessus",
        "Do you want to delete this part and everything in it?" => {
            "Souhaitez-vous supprimer cet élément et tout ce qu'il contient ?"
        }
        _ => key,
    }
}

/// The kinds of *Elément*, in its order. The sub-summary stands for both
/// of its kinds (the side is asked at OK).
pub(super) const KINDS: [(u64, &str); 10] = [
    (part::TOP_NAVIGATION, "Top Navigation"),
    (part::TITLE_HEADER, "Title Header"),
    (part::HEADER, "Header"),
    (part::LEADING_GRAND_SUMMARY, "Leading Grand Summary"),
    (part::BODY, "Body"),
    (part::TRAILING_SUB_SUMMARY, "Sub-summary when sorted by"),
    (part::TRAILING_GRAND_SUMMARY, "Trailing Grand Summary"),
    (part::FOOTER, "Footer"),
    (part::TITLE_FOOTER, "Title Footer"),
    (part::BOTTOM_NAVIGATION, "Bottom Navigation"),
];

/// A padlock in its 16 px square: a part with a fixed place.
pub(crate) fn padlock(p: &egui::Painter, r: egui::Rect) {
    use egui::{pos2, vec2};
    let ink = crate::chrome::rgb(0x6D6D6D);
    let body = egui::Rect::from_min_size(r.min + vec2(3.0, 7.0), vec2(10.0, 8.0));
    p.rect_filled(body, 1.0, ink);
    let s = egui::Stroke::new(1.5, ink);
    let (l, rr, top) = (r.left() + 5.5, r.left() + 10.5, r.top() + 2.5);
    p.add(egui::Shape::line(
        vec![
            pos2(l, body.top()),
            pos2(l, top + 1.5),
            pos2(l + 1.5, top),
            pos2(rr - 1.5, top),
            pos2(rr, top + 1.5),
            pos2(rr, body.top()),
        ],
        s,
    ));
}

fn is_sub(kind: u64) -> bool {
    matches!(kind, part::LEADING_SUB_SUMMARY | part::TRAILING_SUB_SUMMARY)
}

/// The body and the sub-summaries move (⬍); the others have a fixed place.
pub(super) fn movable(kind: u64) -> bool {
    kind == part::BODY || is_sub(kind)
}

/// *Elément* being edited: the part changed (`None`: a new one), kind,
/// occurrence, break field and options (field 2, and *n* as typed).
#[derive(Clone, Debug)]
pub(super) struct Edit {
    at: Option<usize>,
    kind: u64,
    to: u32,
    field: Option<u32>,
    options: u64,
    every: String,
}

/// The dialogs' state.
#[derive(Clone, Debug, Default)]
pub(crate) struct Parts {
    /// *Eléments* is open (Insert › Part… opens *Elément* alone).
    list: bool,
    pub(crate) selected: Option<usize>,
    edit: Option<Edit>,
    /// A sub-summary's question: above or below.
    side: Option<Edit>,
    /// A part holding objects: delete it and them?
    confirm: Option<usize>,
}

impl Designer {
    /// Layouts › Part Setup…
    pub fn open_parts(&mut self) {
        self.parts_ui = Some(Parts {
            list: true,
            ..Default::default()
        });
    }

    /// Insert › Part…: *Elément* for a new part.
    pub fn open_part_setup(&mut self) {
        let edit = self.new_edit();
        self.parts_ui = Some(Parts {
            edit: Some(edit),
            ..Default::default()
        });
    }

    /// APP-10 v1.1 §2.7: a part label's *Elément…*: *Elément* on part
    /// `i`, its kind picked, the kinds the layout has elsewhere greyed.
    pub fn open_part_edit(&mut self, i: usize) {
        if i >= self.layout.parts.len() {
            return;
        }
        self.parts_ui = Some(Parts {
            selected: Some(i),
            edit: Some(self.edit_of(i)),
            ..Default::default()
        });
    }

    /// A new part: the first kind the layout does not have.
    fn new_edit(&self) -> Edit {
        let have: Vec<u64> = self.layout.parts.iter().map(|p| p.kind).collect();
        let kind = KINDS
            .iter()
            .map(|k| k.0)
            .find(|k| is_sub(*k) || !have.contains(k))
            .unwrap_or(part::TRAILING_SUB_SUMMARY);
        Edit {
            at: None,
            kind,
            to: (self.layout.table_occurrence & 0xFFF) as u32,
            field: None,
            options: 0,
            every: "1".into(),
        }
    }

    /// The parts laid out again in `order` (indexes), each with the
    /// top-level objects that start in it.
    pub(super) fn arrange_parts(&mut self, order: &[usize]) {
        let old = self.layout.parts.clone();
        let mut top = old.iter().map(|p| p.top).fold(f64::MAX, f64::min);
        if !top.is_finite() {
            top = 0.0;
        }
        let mut parts = Vec::new();
        let mut moves = Vec::new();
        for &i in order {
            let mut p = old[i].clone();
            moves.push((p.top, p.top + p.height, top - p.top));
            p.top = top;
            top += p.height;
            parts.push(p);
        }
        for o in self
            .layout
            .objects
            .iter_mut()
            .filter(|o| o.parent.is_none())
        {
            let y = o.bounds.top;
            if let Some(m) = moves.iter().find(|m| y >= m.0 && y < m.1) {
                shift(&mut o.bounds, 0.0, m.2);
            }
        }
        self.layout.parts = parts;
    }

    /// Fixed kinds at their places (stable for the body and sub-summaries):
    /// where part `i` is then.
    fn sort_parts(&mut self, i: usize) -> usize {
        let mut order: Vec<usize> = (0..self.layout.parts.len()).collect();
        order.sort_by_key(|&i| fmp12::layouts::part_rank(self.layout.parts[i].kind));
        if !order.is_sorted() {
            self.arrange_parts(&order);
        }
        order.iter().position(|x| *x == i).unwrap_or(i)
    }

    /// *Modifier…*: part `i` becomes `kind` (with its break field, and
    /// with `options`: field 2 and *n*, PRN-01 v1.3 §2.6), and is the one
    /// selected at its new place.
    pub(crate) fn change_part(
        &mut self,
        i: usize,
        kind: u64,
        break_field: Option<(u32, u32)>,
        options: Option<(u64, u64)>,
    ) {
        if i >= self.layout.parts.len() {
            return;
        }
        self.checkpoint_as(Action::Format);
        let p = &mut self.layout.parts[i];
        p.kind = kind;
        p.break_field = if is_sub(kind) { break_field } else { None };
        if let Some((o, n)) = options {
            (p.options, p.every) = (o, n);
        }
        self.sel_part = Some(self.sort_parts(i));
        self.sel.clear();
    }

    /// The ⬍ handle: movable part `from` goes before movable part `to`; a
    /// sub-summary above the body leads, below it trails. Its new place.
    pub(crate) fn move_part(&mut self, from: usize, to: usize) -> Option<usize> {
        let n = self.layout.parts.len();
        if from == to || from >= n || to >= n {
            return None;
        }
        let kinds: Vec<u64> = self.layout.parts.iter().map(|p| p.kind).collect();
        if !movable(kinds[from]) || !movable(kinds[to]) {
            return None;
        }
        self.checkpoint_as(Action::Format);
        let mut order: Vec<usize> = (0..n).filter(|i| *i != from).collect();
        let at = order.iter().position(|i| *i == to).unwrap_or(order.len());
        let at = if from < to { at + 1 } else { at };
        order.insert(at, from);
        self.arrange_parts(&order);
        let body = self.layout.parts.iter().position(|p| p.kind == part::BODY);
        for (j, p) in self.layout.parts.iter_mut().enumerate() {
            if is_sub(p.kind)
                && let Some(b) = body
            {
                p.kind = if j < b {
                    part::LEADING_SUB_SUMMARY
                } else {
                    part::TRAILING_SUB_SUMMARY
                };
            }
        }
        self.sel_part = Some(self.sort_parts(at));
        self.sel.clear();
        self.sel_part
    }

    /// Whether part `i` holds a top-level object.
    /// APP-08 v1.1 §2.3: the Delete key on a selected part: a part with
    /// objects asks first (« Souhaitez-vous supprimer cet élément et tout
    /// ce qu'il contient ? »), an empty one goes at once.
    pub(super) fn delete_selected_part(&mut self, i: usize) {
        if self.part_has_objects(i) {
            let st = self.parts_ui.get_or_insert_with(Parts::default);
            st.confirm = Some(i);
        } else {
            self.delete_part(i);
        }
    }

    fn part_has_objects(&self, i: usize) -> bool {
        let Some(p) = self.layout.parts.get(i) else {
            return false;
        };
        self.layout
            .objects
            .iter()
            .any(|o| o.parent.is_none() && o.bounds.top >= p.top && o.bounds.top < p.top + p.height)
    }

    /// The list's name of part `i`: its kind, a sub-summary's field.
    pub(crate) fn part_label(&self, doc: &Doc, i: usize) -> String {
        let Some(p) = self.layout.parts.get(i) else {
            return String::new();
        };
        if !is_sub(p.kind) {
            return KINDS
                .iter()
                .find(|k| k.0 == p.kind)
                .map_or_else(|| super::part_name(p.kind).to_string(), |k| t(k.1).into());
        }
        let field = p
            .break_field
            .and_then(|(to, f)| doc.db.table_of(to)?.field(f))
            .map_or("?", |f| f.name.as_str());
        let side = if p.kind == part::LEADING_SUB_SUMMARY {
            t("(Leading)")
        } else {
            t("(Trailing)")
        };
        format!("{} {field} {side}", t("Sub-summary by"))
    }

    /// *Eléments*, *Elément* and their questions, while open.
    pub(super) fn parts_dialogs(&mut self, ctx: &egui::Context, doc: &Doc) {
        let Some(mut st) = self.parts_ui.take() else {
            return;
        };
        let mut done = false;
        // ponytail: one modal at a time (egui keeps the first one shown on
        // top); *Eléments* comes back when *Elément* or a question closes.
        if st.list && st.edit.is_none() && st.side.is_none() && st.confirm.is_none() {
            self.parts_list(ctx, doc, &mut st, &mut done);
        }
        if let Some(e) = st.edit.as_mut() {
            let mut close = None;
            self.part_dialog(ctx, doc, e, &mut close);
            match close {
                Some(true) => {
                    let e = st.edit.take().unwrap_or_else(|| self.new_edit());
                    if is_sub(e.kind)
                        && e.at.is_none_or(|i| {
                            self.layout.parts.get(i).is_none_or(|p| !is_sub(p.kind))
                        })
                    {
                        st.side = Some(e);
                    } else {
                        self.apply_edit(&e, e.kind, &mut st);
                    }
                }
                Some(false) => st.edit = None,
                None => {}
            }
        }
        if let Some(e) = st.side.clone() {
            let mut answer = None;
            egui::Modal::new(egui::Id::NULL.with("part_side")).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.label(t(
                    "This summary can be printed above or below the records to which it applies.",
                ));
                ui.horizontal(|ui| {
                    if ui.button(t("Print Below")).clicked() {
                        answer = Some(Some(part::TRAILING_SUB_SUMMARY));
                    }
                    if ui.button(t("Print Above")).clicked() {
                        answer = Some(Some(part::LEADING_SUB_SUMMARY));
                    }
                    if ui.button(t("Cancel")).clicked() {
                        answer = Some(None);
                    }
                });
            });
            match answer {
                Some(Some(kind)) => {
                    st.side = None;
                    self.apply_edit(&e, kind, &mut st);
                }
                Some(None) => st.side = None,
                None => {}
            }
        }
        if let Some(i) = st.confirm {
            let mut answer = None;
            egui::Modal::new(egui::Id::NULL.with("part_delete")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(t("Do you want to delete this part and everything in it?"));
                ui.horizontal(|ui| {
                    if ui.button(t("Delete")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(t("Cancel")).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                st.confirm = None;
                if yes {
                    self.delete_part(i);
                    st.selected = None;
                }
            }
        }
        let open = st.list || st.edit.is_some() || st.side.is_some() || st.confirm.is_some();
        if open && !done {
            self.parts_ui = Some(st);
        }
    }

    /// Creates or changes a part from *Elément*.
    fn apply_edit(&mut self, e: &Edit, kind: u64, st: &mut Parts) {
        let bf = e.field.map(|f| (e.to, f));
        // *n* as typed; kept as stored when not a number, and where nothing
        // changed (0 shows as 1).
        let was = e.at.and_then(|i| self.layout.parts.get(i));
        let (kept, old) = was.map_or((None, 0), |p| (Some((p.options, p.every.max(1))), p.every));
        let n = e.every.trim().parse().unwrap_or(old);
        let same = kept == Some((e.options, n));
        let options = (e.options, if same { old } else { n });
        match e.at {
            Some(i) => self.change_part(i, kind, bf, Some(options)),
            None => {
                self.add_part(kind, bf);
                // The new part is selected; the options join its step.
                if let Some(p) = self.sel_part.and_then(|i| self.layout.parts.get_mut(i)) {
                    (p.options, p.every) = options;
                }
            }
        }
        st.selected = self.sel_part.or(st.selected);
    }

    /// *Eléments* as VIS-17 measures it: a 336 × 214 px client area, the
    /// list (11, 42, 228 × 191), the buttons in a column at x 251.
    fn parts_list(&mut self, ctx: &egui::Context, doc: &Doc, st: &mut Parts, done: &mut bool) {
        use crate::wpf::{self, at};
        use egui::{Sense, Stroke};
        let n = self.layout.parts.len();
        let labels: Vec<String> = (0..n).map(|i| self.part_label(doc, i)).collect();
        let kinds: Vec<u64> = self.layout.parts.iter().map(|p| p.kind).collect();
        let mut drop = None;
        let shut = wpf::dialog(ctx, "parts_list", t("Part Setup"), [336.0, 214.0], |ui| {
            let o = wpf::origin(ui);
            wpf::list_box(
                ui,
                at(o, [11.0, 42.0, 228.0, 191.0]),
                crate::chrome::rgb(0xB7D9ED),
            );
            // More parts than it shows scroll in it.
            let inside = at(o, [12.0, 43.0, 226.0, 189.0]);
            let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(inside));
            let area = egui::ScrollArea::vertical()
                .id_salt("parts_rows")
                .auto_shrink(false);
            area.show(&mut rows, |ui| {
                let size = egui::vec2(226.0, 2.0 + 21.0 * n as f32);
                let o = ui.allocate_exact_size(size, Sense::hover()).0.min - egui::vec2(12.0, 43.0);
                for i in 0..n {
                    let y = 46.0 + 21.0 * i as f32;
                    let rr = at(o, [12.0, y - 2.0, 226.0, 20.0]);
                    if st.selected == Some(i) {
                        let p = ui.painter();
                        p.rect_filled(rr, 0.0, crate::chrome::rgb(0xDFF5FF));
                        p.rect_stroke(
                            rr,
                            0.0,
                            Stroke::new(1.0, crate::chrome::rgb(0x98DDFB)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let row = wpf::row(ui, rr, ("part", i));
                    let icon = at(o, [17.0, y, 16.0, 16.0]);
                    if movable(kinds[i]) {
                        ui.interact(icon, ui.scope_id().with(("part_drag", i)), Sense::drag())
                            .dnd_set_drag_payload(i);
                        wpf::handle(ui, icon, wpf::INK);
                    } else {
                        padlock(ui.painter(), icon);
                    }
                    // The icon named as what it means, one per row.
                    let mark = if movable(kinds[i]) { "⬍" } else { "🔒" };
                    ui.interact(icon, ui.scope_id().with(("part_icon", i)), Sense::hover())
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(egui::accesskit::Role::Image, true, mark)
                        });
                    let w = wpf::width(ui, &labels[i]).min(200.0);
                    let name = wpf::text_in(
                        ui,
                        at(o, [35.0, y, w, 15.0]),
                        &labels[i],
                        &labels[i],
                        wpf::ROW_INK,
                    );
                    if row.clicked() || name.clicked() {
                        st.selected = Some(i);
                    }
                    if row.double_clicked() || name.double_clicked() {
                        st.edit = Some(self.edit_of(i));
                    }
                    if let Some(from) = row.dnd_release_payload::<usize>() {
                        drop = Some((*from, i));
                    }
                }
            });
            let b = |y: f32| at(o, [251.0, y, 75.0, 22.0]);
            if wpf::button(ui, b(42.0), t("Create…"), true, false).clicked() {
                st.edit = Some(self.new_edit());
            }
            let sel = st.selected.filter(|i| *i < n);
            if wpf::button(ui, b(73.0), t("Change…"), sel.is_some(), false).clicked()
                && let Some(i) = sel
            {
                st.edit = Some(self.edit_of(i));
            }
            let can_delete = sel.is_some() && n > 1;
            if wpf::button(ui, b(104.0), t("Delete"), can_delete, false).clicked()
                && let Some(i) = sel
            {
                if self.part_has_objects(i) {
                    st.confirm = Some(i);
                } else {
                    // An empty part goes without a question.
                    self.delete_part(i);
                    st.selected = None;
                }
            }
            if wpf::button(ui, b(135.0), t("Done"), true, true).clicked() {
                *done = true;
            }
        });
        if shut {
            *done = true;
        }
        if let Some((from, to)) = drop {
            st.selected = self.move_part(from, to).or(st.selected);
        }
    }

    /// *Elément* for part `i` as it is.
    fn edit_of(&self, i: usize) -> Edit {
        let p = &self.layout.parts[i];
        Edit {
            at: Some(i),
            kind: p.kind,
            to: p
                .break_field
                .map_or((self.layout.table_occurrence & 0xFFF) as u32, |b| b.0),
            field: p.break_field.map(|b| b.1),
            options: p.options,
            every: p.every.max(1).to_string(),
        }
    }

    /// *Elément*: `close` = Some(OK?) when a button was pressed.
    fn part_dialog(&self, ctx: &egui::Context, doc: &Doc, e: &mut Edit, close: &mut Option<bool>) {
        use crate::wpf::{self, at};
        let own = e.at.and_then(|i| self.layout.parts.get(i)).map(|p| p.kind);
        let have: Vec<u64> = self.layout.parts.iter().map(|p| p.kind).collect();
        let layout_to = (self.layout.table_occurrence & 0xFFF) as u32;
        let occ_name = |id: u32| {
            doc.db
                .occurrences
                .iter()
                .find(|o| o.id == id)
                .map_or("?".to_string(), |o| o.name.clone())
        };
        // VIS-46: a 366 × 440 px client area.
        let shut = wpf::dialog(
            ctx,
            "part_definition",
            t("Part Definition"),
            [366.0, 440.0],
            |ui| {
                use crate::chrome::rgb;
                let o = wpf::origin(ui);
                let grey = rgb(0x6D6D6D);
                let widths = [
                    165.0, 89.0, 57.0, 136.0, 50.0, 176.0, 172.0, 87.0, 119.0, 159.0,
                ];
                for (i, (k, name)) in KINDS.into_iter().enumerate() {
                    let picked = if is_sub(k) {
                        is_sub(e.kind)
                    } else {
                        e.kind == k
                    };
                    let free = is_sub(k) || !have.contains(&k) || own == Some(k);
                    let r = at(o, [8.0, 47.0 + 22.0 * i as f32, widths[i], 14.0]);
                    if wpf::radio_in(ui, r, t(name), picked, free) {
                        e.kind = k;
                    }
                }
                let sub = is_sub(e.kind);
                let shown = |to: u32| {
                    if to == layout_to {
                        format!("{} (“{}”)", t("Current Table"), occ_name(to))
                    } else {
                        occ_name(to)
                    }
                };
                let names: Vec<(u32, String)> = doc
                    .db
                    .occurrences
                    .iter()
                    .map(|x| (x.id, shown(x.id)))
                    .collect();
                let items: Vec<_> = names
                    .iter()
                    .map(|(id, n)| (*id, n.as_str(), *id == e.to))
                    .collect();
                let r = at(o, [191.0, 40.0, 167.0, 21.0]);
                if let Some(to) = wpf::combo_look(ui, r, "part_to", &shown(e.to), sub, &items, true)
                    && to != e.to
                {
                    e.to = to;
                    e.field = None;
                }
                // The fields: rows 20 px from y 68, names 12 px in.
                let list = at(o, [191.0, 66.0, 167.0, 193.0]);
                wpf::list_box(ui, list, rgb(0x828790));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink(1.0)));
                egui::ScrollArea::vertical()
                    .id_salt("part_fields")
                    .auto_shrink(false)
                    .show(&mut child, |ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        ui.add_space(1.0);
                        let fields = doc.db.table_of(e.to).map(|t| t.fields.as_slice());
                        for f in fields.unwrap_or_default() {
                            let size = egui::vec2(list.width() - 2.0, 20.0);
                            let (rr, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            if e.field == Some(f.id) {
                                ui.painter().rect_filled(rr, 0.0, rgb(0xCCE8FF));
                            }
                            let tr = egui::Rect::from_min_size(
                                rr.min + egui::vec2(11.0, 2.0),
                                egui::vec2(list.width() - 30.0, 15.0),
                            );
                            let ink = if sub { wpf::ROW_INK } else { grey };
                            let hits = [
                                wpf::row(ui, rr, ("part_field", f.id)),
                                wpf::cell(ui, tr, list.width() - 30.0, &f.name, ink),
                            ];
                            if sub && hits.iter().any(|h| h.clicked()) {
                                e.field = Some(f.id);
                            }
                        }
                    });
                let line = at(o, [1.0, 268.0, 366.0, 1.0]);
                ui.painter()
                    .hline(line.x_range(), line.top() + 0.5, (1.0, rgb(0xA0A0A0)));
                // PRN-01 v1.3 §2.6: field 2's bits; « Discard… » only
                // with « Allow… » (stored together, 320).
                use fmstore::layouts::{
                    PART_ALLOW_BREAK, PART_DISCARD_REMAINDER, PART_PAGE_BREAK_AFTER,
                    PART_PAGE_BREAK_BEFORE, PART_RESTART_PAGE_NUMBERS,
                };
                let allow = e.options & PART_ALLOW_BREAK != 0;
                // VIS-46: a title header's page breaks and break across
                // pages greyed (🔸 the other parts' not measured).
                let flows = e.kind != part::TITLE_HEADER;
                for (x, y, w, label, bit, enabled) in [
                    (
                        25.0,
                        279.0,
                        224.0,
                        "Page break before each occurrence",
                        PART_PAGE_BREAK_BEFORE,
                        flows,
                    ),
                    (
                        25.0,
                        301.0,
                        119.0,
                        "Page break after every",
                        PART_PAGE_BREAK_AFTER,
                        flows,
                    ),
                    (
                        25.0,
                        324.0,
                        246.0,
                        "Restart page numbers after each occurrence",
                        PART_RESTART_PAGE_NUMBERS,
                        true,
                    ),
                    (
                        25.0,
                        347.0,
                        249.0,
                        "Allow part to break across page boundaries",
                        PART_ALLOW_BREAK,
                        flows,
                    ),
                    (
                        41.0,
                        370.0,
                        238.0,
                        "Discard remainder of part before new page",
                        PART_DISCARD_REMAINDER,
                        flows && allow,
                    ),
                ] {
                    let mut on = e.options & bit != 0;
                    if wpf::check_in(ui, at(o, [x, y, w, 15.0]), t(label), true, &mut on, enabled)
                        .changed()
                    {
                        e.options = if on {
                            e.options | bit
                        } else {
                            e.options & !bit
                        };
                        if e.options & PART_ALLOW_BREAK == 0 {
                            e.options &= !PART_DISCARD_REMAINDER;
                        }
                    }
                }
                // 🔸 the row states have no known storage: greyed.
                let mut off = false;
                for (y, w, label) in [
                    (392.0, 169.0, "Use alternate row state"),
                    (415.0, 158.0, "Use active row state"),
                ] {
                    wpf::check_in(
                        ui,
                        at(o, [25.0, y, w, 15.0]),
                        t(label),
                        true,
                        &mut off,
                        false,
                    );
                }
                let after = e.options & PART_PAGE_BREAK_AFTER != 0;
                wpf::text_box(
                    ui,
                    at(o, [173.0, 299.0, 30.0, 20.0]),
                    &mut e.every,
                    "occurrences",
                    after,
                );
                wpf::text(
                    ui,
                    o,
                    211.0,
                    301.0,
                    t("occurrence(s)"),
                    if after { wpf::ROW_INK } else { grey },
                );
                let ok = !sub || e.field.is_some();
                if wpf::button(ui, at(o, [202.0, 442.0, 75.0, 22.0]), "OK", ok, true).clicked() {
                    *close = Some(true);
                }
                if wpf::button(
                    ui,
                    at(o, [283.0, 442.0, 75.0, 22.0]),
                    t("Cancel"),
                    true,
                    false,
                )
                .clicked()
                {
                    *close = Some(false);
                }
            },
        );
        if shut {
            *close = Some(false);
        }
    }
}

#[cfg(test)]
mod app08_tests {
    use crate::ui_tests::{harness_for, shop_app};
    use eframe::egui;
    use egui_kittest::kittest::Queryable;

    /// APP-08 v1.1 §2.3: a part selected by its label; Edit › Cut and
    /// Clear do nothing to it; the Delete key asks for a part with
    /// objects (*Annuler* keeps it, *Supprimer* deletes it and them) and
    /// deletes an empty one at once.
    #[test]
    fn delete_key_on_a_part() {
        let mut h = harness_for(shop_app());
        h.run_steps(3);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
        h.run_steps(3);
        let ds = h.state().designer.as_ref().unwrap();
        let n = ds.layout.parts.len();
        let full = (0..n)
            .find(|&i| ds.part_has_objects(i))
            .expect("a part with objects");
        let objects = ds.layout.objects.len();
        let ds = h.state_mut().designer.as_mut().unwrap();
        ds.sel.clear();
        ds.sel_part = Some(full);
        assert!(!ds.has_selection(), "Cut and Clear greyed");
        h.key_press(egui::Key::Delete);
        h.run_steps(3);
        let ask =
            crate::design::parts_ui::t("Do you want to delete this part and everything in it?");
        h.get_by_label(ask);
        let cancel = crate::design::parts_ui::t("Cancel");
        h.get_all_by_label(cancel).last().unwrap().click();
        h.run_steps(3);
        let ds = h.state().designer.as_ref().unwrap();
        assert_eq!(
            (ds.layout.parts.len(), ds.layout.objects.len()),
            (n, objects)
        );
        h.state_mut().designer.as_mut().unwrap().sel_part = Some(full);
        h.key_press(egui::Key::Delete);
        h.run_steps(3);
        h.get_all_by_label(crate::design::parts_ui::t("Delete"))
            .last()
            .unwrap()
            .click();
        h.run_steps(3);
        let ds = h.state().designer.as_ref().unwrap();
        assert_eq!(ds.layout.parts.len(), n - 1);
        assert!(ds.layout.objects.len() < objects);
        // An empty part: no question.
        let ds = h.state_mut().designer.as_mut().unwrap();
        ds.add_part(fmp12::layouts::part::TRAILING_SUB_SUMMARY, None);
        let i = ds.sel_part.unwrap();
        assert!(!ds.part_has_objects(i));
        ds.delete_selection();
        assert!(ds.parts_ui.is_none());
        assert_eq!(ds.layout.parts.len(), n - 1);
    }
}
