//! Layouts › Part Setup… (APP-08 §2.2): *Eléments*, the layout's parts
//! top to bottom (a lock on the parts whose place is fixed, a ⬍ handle on
//! the body and the sub-summaries), *Créer…*, *Modifier…*, *Supprimer*,
//! *Fin*; and *Elément* (Insert › Part… too): the ten kinds, a kind the
//! layout has greyed (sub-summaries aside), the first free one
//! preselected, the break field of a sub-summary, then above or below.
//! Every change is one `Formatage` step of the layout history (APP-04).
//!
//! 🔸 The part options (page breaks, page numbers, row states) are shown
//! greyed: `fmp12::layouts::Part` does not hold them.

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
        "Create…" => "Créer…",
        "Change…" => "Modifier…",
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
        "Delete this part and the objects in it?" => {
            "Supprimer cet élément et les objets qu'il contient ?"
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

fn is_sub(kind: u64) -> bool {
    matches!(kind, part::LEADING_SUB_SUMMARY | part::TRAILING_SUB_SUMMARY)
}

/// The body and the sub-summaries move (⬍); the others have a fixed place.
pub(super) fn movable(kind: u64) -> bool {
    kind == part::BODY || is_sub(kind)
}

/// *Elément* being edited: the part changed (`None`: a new one), kind,
/// occurrence and break field.
#[derive(Clone, Debug)]
pub(super) struct Edit {
    at: Option<usize>,
    kind: u64,
    to: u32,
    field: Option<u32>,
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

    /// Fixed kinds at their places (stable for the body and sub-summaries).
    fn sort_parts(&mut self) {
        let mut order: Vec<usize> = (0..self.layout.parts.len()).collect();
        order.sort_by_key(|&i| fmp12::layouts::part_rank(self.layout.parts[i].kind));
        self.arrange_parts(&order);
    }

    /// *Modifier…*: part `i` becomes `kind` (with its break field).
    pub(crate) fn change_part(&mut self, i: usize, kind: u64, break_field: Option<(u32, u32)>) {
        if i >= self.layout.parts.len() {
            return;
        }
        self.checkpoint_as(Action::Format);
        let p = &mut self.layout.parts[i];
        p.kind = kind;
        p.break_field = if is_sub(kind) { break_field } else { None };
        self.sort_parts();
    }

    /// The ⬍ handle: movable part `from` goes before movable part `to`; a
    /// sub-summary above the body leads, below it trails.
    pub(crate) fn move_part(&mut self, from: usize, to: usize) {
        let n = self.layout.parts.len();
        if from == to || from >= n || to >= n {
            return;
        }
        let kinds: Vec<u64> = self.layout.parts.iter().map(|p| p.kind).collect();
        if !movable(kinds[from]) || !movable(kinds[to]) {
            return;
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
        self.sort_parts();
    }

    /// Whether part `i` holds a top-level object.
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
                ui.label(t("Delete this part and the objects in it?"));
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
        match e.at {
            Some(i) => self.change_part(i, kind, bf),
            None => {
                self.add_part(kind, bf);
            }
        }
        st.selected = self.sel_part.or(st.selected);
    }

    fn parts_list(&mut self, ctx: &egui::Context, doc: &Doc, st: &mut Parts, done: &mut bool) {
        let n = self.layout.parts.len();
        let labels: Vec<String> = (0..n).map(|i| self.part_label(doc, i)).collect();
        let kinds: Vec<u64> = self.layout.parts.iter().map(|p| p.kind).collect();
        let mut drop = None;
        egui::Modal::new(egui::Id::NULL.with("parts_list")).show(ctx, |ui| {
            ui.set_min_width(420.0);
            ui.heading(t("Part Setup"));
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_min_width(300.0);
                    for i in 0..n {
                        let r = ui
                            .horizontal(|ui| {
                                if movable(kinds[i]) {
                                    ui.dnd_drag_source(
                                        egui::Id::NULL.with(("part_drag", i)),
                                        i,
                                        |ui| ui.label("⬍"),
                                    );
                                } else {
                                    ui.label("🔒");
                                }
                                ui.selectable_label(st.selected == Some(i), &labels[i])
                            })
                            .inner;
                        if r.clicked() {
                            st.selected = Some(i);
                        }
                        if r.double_clicked() {
                            st.edit = Some(Edit {
                                at: Some(i),
                                kind: kinds[i],
                                to: self.layout.parts[i]
                                    .break_field
                                    .map_or((self.layout.table_occurrence & 0xFFF) as u32, |b| b.0),
                                field: self.layout.parts[i].break_field.map(|b| b.1),
                            });
                        }
                        if let Some(from) = r.dnd_release_payload::<usize>() {
                            drop = Some((*from, i));
                        }
                    }
                });
                ui.vertical(|ui| {
                    if ui.button(t("Create…")).clicked() {
                        st.edit = Some(self.new_edit());
                    }
                    let sel = st.selected.filter(|i| *i < n);
                    if ui
                        .add_enabled(sel.is_some(), egui::Button::new(t("Change…")))
                        .clicked()
                        && let Some(i) = sel
                    {
                        let p = &self.layout.parts[i];
                        st.edit = Some(Edit {
                            at: Some(i),
                            kind: p.kind,
                            to: p
                                .break_field
                                .map_or((self.layout.table_occurrence & 0xFFF) as u32, |b| b.0),
                            field: p.break_field.map(|b| b.1),
                        });
                    }
                    if ui
                        .add_enabled(sel.is_some() && n > 1, egui::Button::new(t("Delete")))
                        .clicked()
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
                    ui.add_space(12.0);
                    if ui.button(t("Done")).clicked() {
                        *done = true;
                    }
                });
            });
        });
        if let Some((from, to)) = drop {
            self.move_part(from, to);
        }
    }

    /// *Elément*: `close` = Some(OK?) when a button was pressed.
    fn part_dialog(&self, ctx: &egui::Context, doc: &Doc, e: &mut Edit, close: &mut Option<bool>) {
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
        egui::Modal::new(egui::Id::NULL.with("part_definition")).show(ctx, |ui| {
            ui.set_min_width(560.0);
            ui.set_max_width(640.0);
            ui.heading(t("Part Definition"));
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    for (k, name) in KINDS {
                        let picked = if is_sub(k) {
                            is_sub(e.kind)
                        } else {
                            e.kind == k
                        };
                        let free = is_sub(k) || !have.contains(&k) || own == Some(k);
                        let r = ui.add_enabled(free, egui::RadioButton::new(picked, t(name)));
                        if r.clicked() {
                            e.kind = k;
                        }
                    }
                    ui.add_space(8.0);
                    // 🔸 not stored by `fmp12` yet: shown greyed.
                    ui.add_enabled_ui(false, |ui| {
                        let mut off = false;
                        for o in [
                            "Page break before each occurrence",
                            "Restart page numbers after each occurrence",
                            "Allow part to break across page boundaries",
                            "Discard remainder of part before new page",
                            "Use alternate row state",
                            "Use active row state",
                        ] {
                            ui.checkbox(&mut off, t(o));
                        }
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut off, t("Page break after every"));
                            ui.label("1");
                            ui.label(t("occurrence(s)"));
                        });
                    });
                });
                ui.vertical(|ui| {
                    let sub = is_sub(e.kind);
                    ui.add_enabled_ui(sub, |ui| {
                        let shown = |to: u32| {
                            if to == layout_to {
                                format!("{} (“{}”)", t("Current Table"), occ_name(to))
                            } else {
                                occ_name(to)
                            }
                        };
                        egui::ComboBox::from_id_salt("part_to")
                            .selected_text(shown(e.to))
                            .width(240.0)
                            .show_ui(ui, |ui| {
                                for o in &doc.db.occurrences {
                                    if ui.selectable_value(&mut e.to, o.id, shown(o.id)).changed() {
                                        e.field = None;
                                    }
                                }
                            });
                        egui::ScrollArea::vertical()
                            .id_salt("part_fields")
                            .max_height(220.0)
                            .show(ui, |ui| {
                                for f in doc
                                    .db
                                    .table_of(e.to)
                                    .map(|t| t.fields.as_slice())
                                    .unwrap_or_default()
                                {
                                    if ui
                                        .selectable_label(e.field == Some(f.id), &f.name)
                                        .clicked()
                                    {
                                        e.field = Some(f.id);
                                    }
                                }
                            });
                    });
                });
            });
            let ok = !is_sub(e.kind) || e.field.is_some();
            ui.horizontal(|ui| {
                if ui.add_enabled(ok, egui::Button::new("OK")).clicked() {
                    *close = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
                    *close = Some(false);
                }
            });
        });
    }
}
