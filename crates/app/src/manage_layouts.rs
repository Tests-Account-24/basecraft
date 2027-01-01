//! File › Manage › Layouts… (APP-08 §2.1): *Gérer les modèles*, a
//! resizable window without OK or Cancel, every action written to the
//! file at once: the list (layouts, folders, separators) in the catalog's
//! display order, the menu check box, the search, the folder filter,
//! *Nouveau* ▾ (Modèle/Rapport…, Dossier…, Séparateur, each after the
//! selected row), *Modifier*, *Dupliquer* (« P Copie » after P),
//! *Supprimer* (asks), *Ouvrir* (a new window) and the order (⬍ drag,
//! Ctrl+↑ ↓). Folders and separators are made by `fmstore::layouts`, the
//! order is `fmp12::schema_edit::Editor::set_layout_order`. Drawn as
//! FileMaker's WPF window as measured (VIS-06, `wpf.rs`).

use eframe::egui::{self, Color32, Sense, Stroke, StrokeKind::Inside, vec2};
use fmp12::layouts::{Layout, setup};

use crate::chrome::{self, rgb};
use crate::{App, design, i18n, wpf};

/// BaseCraft's own 16 px icons: a `fill` tile with `ink` strokes
/// (`[x0, y0, x1, y1]` in the tile).
fn tile(p: &egui::Painter, r: egui::Rect, fill: u32, ink: u32, marks: &[[f32; 4]]) {
    let r = r.shrink(1.0);
    p.rect_filled(r, 2.0, rgb(fill));
    let s = Stroke::new(2.0, rgb(ink));
    for m in marks {
        p.line_segment([r.min + vec2(m[0], m[1]), r.min + vec2(m[2], m[3])], s);
    }
}

pub(crate) fn magnifier(p: &egui::Painter, r: egui::Rect) {
    let s = Stroke::new(2.0, rgb(0x747474));
    let c = r.min + vec2(6.5, 6.5);
    p.circle_stroke(c, 4.5, s);
    p.line_segment([c + vec2(3.5, 3.5), r.min + vec2(14.5, 14.5)], s);
}

fn layout_icon(p: &egui::Painter, r: egui::Rect) {
    let b = egui::Rect::from_min_max(r.min + vec2(1.5, 3.5), r.min + vec2(14.5, 13.5));
    let s = Stroke::new(1.0, rgb(0x666666));
    p.rect_stroke(b, 0.0, s, Inside);
    p.hline(b.x_range(), b.top() + 3.0, s);
}

fn folder_icon(p: &egui::Painter, r: egui::Rect) {
    let b = egui::Rect::from_min_max(r.min + vec2(1.0, 4.0), r.min + vec2(15.0, 14.0));
    p.rect_filled(b, 1.0, rgb(0xE8C35A));
    let tab = egui::Rect::from_min_size(r.min + vec2(1.0, 2.0), vec2(6.0, 3.0));
    p.rect_filled(tab, 1.0, rgb(0xE8C35A));
}

/// UI strings: English keys, French as APP-08 quotes FileMaker 26.
pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Layouts…" => "Modèles…",
        "Manage Layouts" => "Gérer les modèles",
        "Show All" => "Afficher tout",
        "(no folders defined)" => "(aucun dossier défini)",
        "Layout Name" => "Nom du modèle",
        "Associated Table" => "Table associée",
        "Menu Set" => "Jeu de menus",
        "[File Default]" => "[Menus par défaut du fichier]",
        "[Standard menus]" => "[Menus standard]",
        "Include in layout menus" => "Afficher dans les menus de modèle",
        "New" => "Nouveau",
        "Layout/Report…" => "Modèle/Rapport…",
        "Folder…" => "Dossier…",
        "Separator" => "Séparateur",
        "Edit" => "Modifier",
        "Duplicate" => "Dupliquer",
        "Delete" => "Supprimer",
        "Open" => "Ouvrir",
        "Cancel" => "Annuler",
        "Copy" => "Copie",
        "Search" => "Recherche",
        "Edit Folder" => "Modifier le dossier",
        "Folder Name:" => "Nom du dossier :",
        "Layout list" => "Liste des modèles",
        "New Folder" => "Nouveau dossier",
        "You must specify a name of no more than 100 characters for this item." => {
            "Vous devez indiquer un nom ne comportant pas plus de 100 caractères pour cet élément."
        }
        "A file needs at least one layout." => "Un fichier doit contenir au moins un modèle.",
        _ => key,
    }
}

/// « Souhaitez-vous supprimer définitivement le ou les 1 modèles
/// sélectionnés ? (Cette action est irréversible.) »
pub fn delete_question(n: usize) -> String {
    if i18n::french() {
        format!(
            "Souhaitez-vous supprimer définitivement le ou les {n} modèles sélectionnés ? (Cette action est irréversible.)"
        )
    } else {
        format!(
            "Are you sure you want to permanently delete the {n} selected layout(s)? (This action cannot be undone.)"
        )
    }
}

/// What a row of the list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Layout,
    Folder,
    Separator,
}

fn kind(l: &Layout) -> Option<Kind> {
    if l.flags & setup::FOLDER != 0 {
        Some(Kind::Folder)
    } else if l.flags & setup::FOLDER_END != 0 {
        None
    } else if l.is_separator() {
        Some(Kind::Separator)
    } else {
        Some(Kind::Layout)
    }
}

/// A row: its entry, nesting depth and enclosing folders.
#[derive(Clone, Debug)]
struct Row {
    id: u32,
    kind: Kind,
    depth: usize,
    folders: Vec<u32>,
}

/// The rows in display order (folder ends left out).
fn rows(layouts: &[Layout]) -> Vec<Row> {
    let mut out = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    for l in layouts {
        match kind(l) {
            None => {
                stack.pop();
            }
            Some(k) => {
                out.push(Row {
                    id: l.id,
                    kind: k,
                    depth: stack.len(),
                    folders: stack.clone(),
                });
                if k == Kind::Folder {
                    stack.push(l.id);
                }
            }
        }
    }
    out
}

/// Positions `[start, end]` in `order` of entry `id` and, for a folder,
/// its contents and end.
fn block(layouts: &[Layout], id: u32) -> Option<(usize, usize)> {
    let start = layouts.iter().position(|l| l.id == id)?;
    if layouts[start].flags & setup::FOLDER == 0 {
        return Some((start, start));
    }
    let mut depth = 0;
    for (i, l) in layouts.iter().enumerate().skip(start) {
        match kind(l) {
            Some(Kind::Folder) => depth += 1,
            None => {
                depth -= 1;
                if depth == 0 {
                    return Some((start, i));
                }
            }
            _ => {}
        }
    }
    Some((start, layouts.len() - 1))
}

/// The display order with entry `id` (and its folder's contents) moved:
/// before entry `to` (`Some`), or one step up / down (`up`).
fn moved(layouts: &[Layout], id: u32, to: Option<u32>, up: bool) -> Option<Vec<u32>> {
    let mut ids: Vec<u32> = layouts.iter().map(|l| l.id).collect();
    let (a, b) = block(layouts, id)?;
    let part: Vec<u32> = ids.drain(a..=b).collect();
    let at = match to {
        Some(t) if part.contains(&t) => return None,
        Some(t) => ids.iter().position(|x| *x == t)?,
        None if up => a.checked_sub(1)?,
        None => {
            if a >= ids.len() {
                return None;
            }
            a + 1
        }
    };
    ids.splice(at..at, part);
    Some(ids)
}

/// Where a new entry goes: after the selected row (after a folder's end).
fn insert_at(layouts: &[Layout], after: Option<u32>) -> usize {
    after
        .and_then(|id| block(layouts, id))
        .map_or(layouts.len(), |(_, b)| b + 1)
}

/// An action of the window, written to the file at once.
#[derive(Clone, Debug)]
enum Op {
    Duplicate(u32),
    Delete(u32),
    Separator(Option<u32>),
    Folder(Option<u32>, String),
    Rename(u32, String),
    Hidden(u32, bool),
    Order(Vec<u32>),
}

/// The window's state between frames.
#[derive(Clone, Debug, Default)]
struct State {
    selected: Option<u32>,
    search: String,
    /// The top drop-down: one folder's rows, or all of them.
    folder: Option<u32>,
    /// « Modifier le dossier »: the folder renamed (`None`: a new one),
    /// the name, the 100-character message.
    folder_dialog: Option<(Option<u32>, String, bool)>,
    /// That dialog was drawn: its name was selected as it opened.
    folder_shown: bool,
    confirm_delete: bool,
    error: Option<String>,
    /// *Modèle/Rapport…*: the row the new layout goes after, and the ids
    /// present before it.
    adopt: Option<(Option<u32>, Vec<u32>)>,
}

pub(crate) fn state_id() -> egui::Id {
    egui::Id::NULL.with("manage_layouts")
}

impl App {
    /// Opens *Gérer les modèles*, the current layout selected.
    pub(crate) fn open_manage_layouts(&mut self, ctx: &egui::Context) {
        if self.remote_refuses(t("Manage Layouts")) {
            return;
        }
        let Some(d) = self.doc.as_ref() else { return };
        let st = State {
            selected: d.layouts.get(self.layout).map(|l| l.id),
            ..Default::default()
        };
        ctx.data_mut(|m| m.insert_temp(state_id(), st));
    }

    /// Runs `op` on the file; returns the entry to select. In Layout mode
    /// the layout being edited is kept (its edits go into the document
    /// first) and its designer is made again.
    fn manage_layouts_op(&mut self, op: Op) -> Result<Option<u32>, String> {
        let cur = self
            .doc
            .as_ref()
            .and_then(|d| d.layouts.get(self.layout))
            .map(|l| l.id);
        if let (Some(ds), Some(d)) = (self.designer.as_mut(), self.doc.as_mut()) {
            ds.apply(d);
        }
        let Some(d) = self.doc.as_mut() else {
            return Ok(None);
        };
        let order: Vec<u32> = d.db.layouts.iter().map(|l| l.id).collect();
        let e = |e: &dyn std::fmt::Display| e.to_string();
        let (user, account) = crate::author_names(d);
        let who = fmstore::tables::Author {
            user: &user,
            account: &account,
        };
        let st = fmstore::update::Layout::default();
        let select = match op {
            Op::Hidden(id, hide) => {
                for l in d.db.layouts.iter_mut().chain(d.layouts.iter_mut()) {
                    if l.id == id {
                        l.flags = if hide {
                            l.flags | setup::HIDDEN
                        } else {
                            l.flags & !setup::HIDDEN
                        };
                    }
                }
                Some(id)
            }
            Op::Duplicate(id) => {
                let base = d.db.layouts.iter().find(|l| l.id == id).ok_or("?")?;
                let base = format!("{} {}", base.name, t("Copy"));
                let name = std::iter::once(base.clone())
                    .chain((2..).map(|n| format!("{base} {n}")))
                    .find(|n| d.db.layouts.iter().all(|l| &l.name != n))
                    .unwrap_or_default();
                let at = insert_at(&d.db.layouts, Some(id));
                design::write_layouts(d)?;
                let n =
                    d.db.edit_schema(&mut d.file, |ed| {
                        let n = ed.duplicate_layout(id, &name)?;
                        let mut o = order.clone();
                        o.insert(at, n);
                        ed.set_layout_order(&o)?;
                        Ok(n)
                    })
                    .map_err(|x| e(&x))?;
                Some(n)
            }
            Op::Delete(id) => {
                let (a, b) = block(&d.db.layouts, id).ok_or("?")?;
                let is_layout = d.db.layouts[a].is_layout();
                if is_layout && d.db.layouts.iter().filter(|l| l.is_layout()).count() <= 1 {
                    return Err(t("A file needs at least one layout.").into());
                }
                // A folder goes with its end; what it held stays.
                let end = d.db.layouts[b].flags & setup::FOLDER_END != 0;
                let gone: Vec<u32> = if is_layout || a == b || !end {
                    vec![id]
                } else {
                    vec![id, d.db.layouts[b].id]
                };
                design::write_layouts(d)?;
                d.db.edit_schema(&mut d.file, |ed| {
                    for g in &gone {
                        ed.delete_layout(*g)?;
                    }
                    Ok(())
                })
                .map_err(|x| e(&x))?;
                let next = rows(&d.db.layouts);
                order
                    .iter()
                    .skip(a)
                    .chain(order.iter().take(a).rev())
                    .find(|x| next.iter().any(|r| r.id == **x))
                    .copied()
            }
            Op::Separator(after) => {
                let at = insert_at(&d.db.layouts, after);
                design::write_layouts(d)?;
                let mut b = d.file.bytes().to_vec();
                let id = fmstore::layouts::create_layout_separator(&mut b, None, who, st)
                    .map_err(|x| format!("{x:?}"))?;
                d.db.reload_schema(&mut d.file, b).map_err(|x| e(&x))?;
                let mut o = order.clone();
                o.insert(at, id);
                d.db.edit_schema(&mut d.file, |ed| ed.set_layout_order(&o))
                    .map_err(|x| e(&x))?;
                Some(id)
            }
            Op::Folder(after, name) => {
                let at = insert_at(&d.db.layouts, after);
                design::write_layouts(d)?;
                let mut b = d.file.bytes().to_vec();
                let (id, end) =
                    fmstore::layouts::create_layout_folder(&mut b, &name, None, who, st)
                        .map_err(|x| format!("{x:?}"))?;
                d.db.reload_schema(&mut d.file, b).map_err(|x| e(&x))?;
                let mut o = order.clone();
                o.splice(at..at, [id, end]);
                d.db.edit_schema(&mut d.file, |ed| ed.set_layout_order(&o))
                    .map_err(|x| e(&x))?;
                Some(id)
            }
            Op::Rename(id, name) => {
                design::write_layouts(d)?;
                d.db.edit_schema(&mut d.file, |ed| ed.rename_layout(id, &name))
                    .map_err(|x| e(&x))?;
                Some(id)
            }
            Op::Order(o) => {
                design::write_layouts(d)?;
                d.db.edit_schema(&mut d.file, |ed| ed.set_layout_order(&o))
                    .map_err(|x| e(&x))?;
                None
            }
        };
        design::reload_layouts(d);
        let n = d.layouts.len();
        self.layout = cur
            .and_then(|id| d.layouts.iter().position(|l| l.id == id))
            .unwrap_or(self.layout.min(n.saturating_sub(1)));
        if let Some(mut ds) = self.designer.take() {
            let (id, fronts) = (ds.layout.id, std::mem::take(&mut ds.fronts));
            let h = ds.into_history();
            let mut ds = design::Designer::new(d, self.layout).with_history(Some(h));
            if ds.layout.id == id {
                ds.fronts = fronts;
            }
            self.designer = Some(ds);
        }
        self.dirty = true;
        Ok(select)
    }

    /// Shows *Gérer les modèles* while it is open.
    pub(crate) fn manage_layouts_window(&mut self, ctx: &egui::Context) {
        let Some(mut st) = ctx.data(|m| m.get_temp::<State>(state_id())) else {
            return;
        };
        let Some(d) = self.doc.as_ref() else {
            ctx.data_mut(|m| m.remove::<State>(state_id()));
            return;
        };
        // A layout the wizard just made goes after the row selected then.
        let mut ops: Vec<Op> = Vec::new();
        if let Some((after, known)) = st.adopt.clone()
            && let Some(new) =
                (d.db.layouts.iter()).find(|l| l.is_layout() && !known.contains(&l.id))
        {
            let mut o: Vec<u32> = d.db.layouts.iter().map(|l| l.id).collect();
            o.retain(|x| *x != new.id);
            let at = after
                .and_then(|a| block(&d.db.layouts, a))
                .map_or(o.len(), |(_, b)| (b + 1).min(o.len()));
            o.insert(at, new.id);
            st.selected = Some(new.id);
            st.adopt = None;
            ops.push(Op::Order(o));
        }
        // The wizard was closed without making a layout.
        let wizard_open = |ds: &design::Designer| ds.asking() || ds.pending.is_some();
        if !self.designer.as_ref().is_some_and(wizard_open) {
            st.adopt = None;
        }
        let all = rows(&d.db.layouts);
        let by_id = |id: u32| d.db.layouts.iter().find(|l| l.id == id);
        let folders: Vec<&Row> = all.iter().filter(|r| r.kind == Kind::Folder).collect();
        // (The folder shown may have been deleted.)
        st.folder = st.folder.filter(|f| folders.iter().any(|r| r.id == *f));
        let q = st.search.to_lowercase();
        let shown: Vec<&Row> = all
            .iter()
            .filter(|r| st.folder.is_none_or(|f| r.folders.contains(&f)))
            .filter(|r| {
                q.is_empty()
                    || r.kind == Kind::Layout
                        && by_id(r.id).is_some_and(|l| l.name.to_lowercase().contains(&q))
            })
            .collect();
        let sel = st
            .selected
            .and_then(|id| all.iter().find(|r| r.id == id))
            .cloned();
        let sel_kind = sel.as_ref().map(|r| r.kind);
        let to_name = |l: &Layout| {
            let to = (l.table_occurrence & 0xFFF) as u32;
            d.db.occurrences
                .iter()
                .find(|o| o.id == to)
                .map_or(String::new(), |o| o.name.clone())
        };
        let mut open = true;
        let mut wizard = false;
        let mut edit_layout = None;
        let mut open_window = None;
        let title = format!("{} ({})", t("Manage Layouts"), d.name);
        let can_open = self.engine.is_some();
        // SCH-08: a custom set by its name (`fmstore::menus`, read by the
        // script engine at load).
        let sets = self.engine.as_ref().map(|e| &e.menu_sets);
        let menu_name = |l: &Layout| match l.menu_set {
            0 => t("[File Default]").to_string(),
            1 => t("[Standard menus]").to_string(),
            n => u32::try_from(n)
                .ok()
                .and_then(|n| sets?.get(&n).filter(|s| !s.is_empty()).cloned())
                .unwrap_or_else(|| format!("#{n}")),
        };
        // VIS-06: a 439 × 381 px client area at least; the list and the
        // right-hand controls follow the window's size.
        let shut = wpf::window(ctx, "manage_layouts", &title, [439.0, 381.0], |ui| {
            use wpf::{INK, ROW_INK, at};
            let o = wpf::origin(ui);
            // The client's right and bottom edges in capture pixels.
            let right = ui.max_rect().right() - o.x;
            let bottom = ui.max_rect().bottom() - o.y;
            let cur = st
                .folder
                .and_then(by_id)
                .map_or(t("Show All").to_string(), |l| l.name.clone());
            let r = at(o, [11.0, 41.0, 194.0, 21.0]);
            wpf::combo_menu(ui, r, "ml_folder", &cur, true, false, |ui| {
                let all = st.folder.is_none();
                if ui.selectable_label(all, t("Show All")).clicked() {
                    st.folder = None;
                }
                for f in &folders {
                    let name = by_id(f.id).map_or("", |l| l.name.as_str());
                    if ui.selectable_label(st.folder == Some(f.id), name).clicked() {
                        st.folder = Some(f.id);
                    }
                }
                if folders.is_empty() {
                    let none = egui::Button::selectable(false, t("(no folders defined)"));
                    ui.add_enabled(false, none);
                }
            });
            // The search box: its magnifier outside its frame.
            magnifier(ui.painter(), at(o, [right - 206.0, 44.0, 16.0, 16.0]));
            let frame = at(o, [right - 183.0, 41.0, 172.0, 22.0]);
            ui.painter().rect_filled(frame, 0.0, Color32::WHITE);
            ui.painter()
                .rect_stroke(frame, 0.0, Stroke::new(1.0, rgb(0xC0C0C0)), Inside);
            let r = at(o, [right - 181.0, 42.0, 151.0, 20.0]);
            let search = ui.put(
                r,
                egui::TextEdit::singleline(&mut st.search)
                    .id_salt("ml_search")
                    .font(chrome::font(wpf::PX))
                    .text_color(INK)
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(2, 2)))
                    .desired_width(r.width())
                    .min_size(r.size()),
            );
            let name = t("Search").to_owned();
            ui.ctx()
                .accesskit_node_builder(search.id, |n| n.set_label(name));
            // The list: three columns, the name's taking the slack.
            let list_bottom = bottom - 64.0;
            let r = at(o, [11.0, 71.0, right - 21.0, list_bottom - 71.0]);
            wpf::list_box(ui, r, rgb(0xB7D9ED));
            chrome::region(ui, r, t("Layout list"));
            let head = right - 29.0;
            chrome::region(ui, at(o, [15.0, 73.0, head, 20.0]), "en-tête de colonnes");
            let name_w = head - 201.0;
            let (tx, mx) = (15.0 + name_w, 115.0 + name_w);
            for (x, w, text_x, title) in [
                (15.0, name_w, 37.0, t("Layout Name")),
                (tx, 100.0, tx + 2.0, t("Associated Table")),
                (mx, 99.0, mx + 2.0, t("Menu Set")),
            ] {
                wpf::header_cell(ui, at(o, [x, 73.0, w, 20.0]), &format!("colonne {title}"));
                wpf::text(ui, o, text_x, 75.0, title, INK);
            }
            let rows_r = at(o, [13.0, 93.0, right - 25.0, list_bottom - 94.0]);
            let mut rows_ui = ui.new_child(egui::UiBuilder::new().max_rect(rows_r));
            egui::ScrollArea::vertical()
                .id_salt("ml_rows")
                .auto_shrink(false)
                .show(&mut rows_ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    for r in &shown {
                        let Some(l) = by_id(r.id) else { continue };
                        let size = vec2(rows_r.width(), 20.0);
                        let (rr, _) = ui.allocate_exact_size(size, Sense::hover());
                        let o = rr.min - vec2(13.0, 93.0);
                        if st.selected == Some(r.id) {
                            ui.painter().rect_filled(rr, 0.0, rgb(0xDFF5FF));
                            ui.painter().rect_stroke(
                                rr,
                                0.0,
                                Stroke::new(1.0, rgb(0x98DDFB)),
                                Inside,
                            );
                        }
                        let mut hits = vec![wpf::row(ui, rr, r.id)];
                        let mut menu = l.flags & setup::HIDDEN == 0;
                        let case = at(o, [21.0, 95.0, 16.0, 16.0]);
                        let name = match i18n::french() {
                            true => "Afficher dans les menus",
                            false => "Show in menus",
                        };
                        if wpf::check_in(ui, case, name, false, &mut menu, true).clicked() {
                            ops.push(Op::Hidden(r.id, !menu));
                        }
                        // The ⬍ handle drags the row onto another.
                        let hr = at(o, [37.0, 95.0, 16.0, 16.0]);
                        ui.interact(hr, ui.scope_id().with(("ml_drag", r.id)), Sense::drag())
                            .dnd_set_drag_payload(r.id);
                        wpf::handle(ui, hr, INK);
                        let dx = r.depth as f32 * 16.0;
                        let icon = at(o, [72.0 + dx, 95.0, 16.0, 16.0]);
                        match r.kind {
                            Kind::Layout => layout_icon(ui.painter(), icon),
                            Kind::Folder => folder_icon(ui.painter(), icon),
                            Kind::Separator => {
                                let x = icon.left()..=rr.left() + name_w - 4.0;
                                let s = Stroke::new(1.0, rgb(0x808080));
                                ui.painter().hline(x, rr.center().y.round() + 0.5, s);
                            }
                        }
                        if r.kind != Kind::Separator {
                            let w = wpf::width(ui, &l.name).min(name_w - 87.0 - dx);
                            let nr = at(o, [96.0 + dx, 96.0, w, 15.0]);
                            hits.push(wpf::text_in(ui, nr, &l.name, &l.name, ROW_INK));
                        }
                        if r.kind == Kind::Layout {
                            for (x, max, s) in [(tx, 88.0, to_name(l)), (mx, 85.0, menu_name(l))] {
                                let w = wpf::width(ui, &s).min(max);
                                let tr = at(o, [x + 6.0, 96.0, w, 15.0]);
                                hits.push(wpf::text_in(ui, tr, &s, &s, ROW_INK));
                            }
                        }
                        if hits.iter().any(|h| h.clicked()) {
                            st.selected = Some(r.id);
                        }
                        if hits.iter().any(|h| h.double_clicked()) && r.kind == Kind::Layout {
                            edit_layout = Some(r.id);
                        }
                        if let Some(from) = hits[0].dnd_release_payload::<u32>()
                            && *from != r.id
                            && let Some(ord) = moved(&d.db.layouts, *from, Some(r.id), false)
                        {
                            ops.push(Op::Order(ord));
                        }
                    }
                });
            // Ctrl+↑ / Ctrl+↓ move the selected row.
            let (up, down) = ui.input(|i| {
                let c = i.modifiers.command;
                (
                    c && i.key_pressed(egui::Key::ArrowUp),
                    c && i.key_pressed(egui::Key::ArrowDown),
                )
            });
            if (up || down)
                && let Some(r) = &sel
                && let Some(ord) = moved(&d.db.layouts, r.id, None, up)
            {
                ops.push(Op::Order(ord));
            }
            // The selected row's menu setting.
            let hidden = sel
                .as_ref()
                .and_then(|r| by_id(r.id))
                .map(|l| l.flags & setup::HIDDEN != 0);
            let mut on = hidden == Some(false);
            let label = t("Include in layout menus");
            if wpf::check(ui, o, 11.0, bottom - 58.0, label, &mut on, hidden.is_some()).clicked()
                && let Some(r) = &sel
            {
                ops.push(Op::Hidden(r.id, !on));
            }
            if let Some(e) = &st.error {
                ui.painter().text(
                    at(o, [240.0, bottom - 51.0, 0.0, 0.0]).min,
                    egui::Align2::LEFT_CENTER,
                    e,
                    chrome::font(wpf::PX),
                    Color32::RED,
                );
            }
            // The buttons: an icon each, their widths FileMaker's.
            let by = bottom - 32.0;
            let any = sel.is_some();
            let layout = sel_kind == Some(Kind::Layout);
            let editable = layout || sel_kind == Some(Kind::Folder);
            let nr = at(o, [11.0, by, 86.0, 22.0]);
            let new = wpf::icon_button(ui, nr, t("New"), true, [2.0, 14.0], |p, r| {
                tile(
                    p,
                    r,
                    0xB5D778,
                    0x003300,
                    &[[7.0, 3.0, 7.0, 11.0], [3.0, 7.0, 11.0, 7.0]],
                );
            });
            // Its ▾ part.
            let ar = at(o, [84.0, by + 2.0, 14.0, 18.0]);
            let p = ui.painter();
            p.vline(
                ar.left() + 0.5,
                ar.y_range(),
                Stroke::new(1.0, rgb(0x707070)),
            );
            let c = ar.center() + vec2(1.0, 0.0);
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(-4.0, -2.0),
                    c + vec2(4.0, -2.0),
                    c + vec2(0.0, 2.0),
                ],
                INK,
                Stroke::NONE,
            ));
            egui::Popup::menu(&new).show(|ui| {
                if ui.button(t("Layout/Report…")).clicked() {
                    wizard = true;
                    ui.close();
                }
                if ui.button(t("Folder…")).clicked() {
                    st.folder_dialog = Some((None, t("New Folder").into(), false));
                    st.folder_shown = false;
                    ui.close();
                }
                if ui.button(t("Separator")).clicked() {
                    ops.push(Op::Separator(st.selected));
                    ui.close();
                }
            });
            let r = at(o, [102.0, by, 67.0, 22.0]);
            if wpf::icon_button(ui, r, t("Edit"), editable, [3.0, 0.0], |p, r| {
                tile(p, r, 0x1F567D, 0xDDDDDD, &[[3.0, 11.0, 11.0, 3.0]]);
            })
            .clicked()
                && let Some(r) = &sel
            {
                if r.kind == Kind::Folder {
                    let name = by_id(r.id).map_or(String::new(), |l| l.name.clone());
                    st.folder_dialog = Some((Some(r.id), name, false));
                    st.folder_shown = false;
                } else {
                    edit_layout = Some(r.id);
                }
            }
            let r = at(o, [174.0, by, 80.0, 22.0]);
            if wpf::icon_button(ui, r, t("Duplicate"), layout, [6.0, 0.0], |p, r| {
                tile(
                    p,
                    r,
                    0x625701,
                    0xDDDDDD,
                    &[[3.0, 5.0, 11.0, 5.0], [3.0, 9.0, 11.0, 9.0]],
                );
            })
            .clicked()
                && let Some(r) = &sel
            {
                ops.push(Op::Duplicate(r.id));
            }
            let r = at(o, [259.0, by, 76.0, 22.0]);
            if wpf::icon_button(ui, r, t("Delete"), any, [3.0, 0.0], |p, r| {
                tile(
                    p,
                    r,
                    0xF2706C,
                    0x3C3131,
                    &[[4.0, 4.0, 10.0, 10.0], [10.0, 4.0, 4.0, 10.0]],
                );
            })
            .clicked()
            {
                st.confirm_delete = true;
            }
            // Ouvrir: a new Browse-mode window.
            let r = at(o, [right - 76.0, by, 66.0, 22.0]);
            if wpf::icon_button(ui, r, t("Open"), layout && can_open, [9.0, 0.0], |p, r| {
                let mark = [
                    [3.0, 7.0, 11.0, 7.0],
                    [7.0, 3.0, 11.0, 7.0],
                    [7.0, 11.0, 11.0, 7.0],
                ];
                tile(p, r, 0xB5D778, 0x003300, &mark);
            })
            .clicked()
                && let Some(r) = &sel
            {
                open_window = Some(r.id);
            }
            let ctx = ui.ctx().clone();
            if st.confirm_delete {
                // As Layouts › Delete Layout (VIS-59), its own question.
                let hit = crate::wpf::alert(
                    &ctx,
                    "manage_layouts_delete",
                    [367.0, 172.0],
                    (&delete_question(1), [61.0, 41.0]),
                    None,
                    &[
                        (t("Delete"), [218.0, 139.0, 70.0, 22.0]),
                        (t("Cancel"), [296.0, 139.0, 60.0, 22.0]),
                    ],
                );
                if let Some(i) = hit {
                    st.confirm_delete = false;
                    if let (0, Some(id)) = (i, st.selected) {
                        ops.push(Op::Delete(id));
                    }
                }
            }
            if let Some((rename, name, bad)) = st.folder_dialog.as_mut() {
                let mut close = None;
                // VIS-83: a 346 × 70 px WPF dialog.
                let shut = wpf::dialog(&ctx, "ml_folder", t("Edit Folder"), [346.0, 70.0], |ui| {
                    let o = wpf::origin(ui);
                    let label = t("Folder Name:");
                    wpf::text_right(ui, o, 103.0, 45.0, label);
                    if !std::mem::replace(&mut st.folder_shown, true) {
                        wpf::select_all(ui, label);
                    }
                    wpf::text_box(
                        ui,
                        wpf::at(o, [109.0, 41.0, 228.0, 22.0]),
                        name,
                        label,
                        true,
                    );
                    if wpf::button(ui, wpf::at(o, [211.0, 69.0, 60.0, 22.0]), "OK", true, true)
                        .clicked()
                    {
                        close = Some(true);
                    }
                    let r = wpf::at(o, [277.0, 69.0, 60.0, 22.0]);
                    if wpf::button(ui, r, t("Cancel"), true, false).clicked() {
                        close = Some(false);
                    }
                });
                if shut {
                    close = Some(false);
                }
                if *bad {
                    egui::Modal::new(state_id().with("folder_name")).show(&ctx, |ui| {
                        ui.set_max_width(420.0);
                        ui.label(t(
                            "You must specify a name of no more than 100 characters for this item.",
                        ));
                        if ui.button("OK").clicked() {
                            *bad = false;
                        }
                    });
                } else {
                    match close {
                        Some(true) if name.trim().is_empty() || name.chars().count() > 100 => {
                            *bad = true;
                        }
                        Some(true) => {
                            ops.push(match rename {
                                Some(id) => Op::Rename(*id, name.trim().to_string()),
                                None => Op::Folder(st.selected, name.trim().to_string()),
                            });
                            st.folder_dialog = None;
                        }
                        Some(false) => st.folder_dialog = None,
                        None => {}
                    }
                }
            }
        });
        if shut {
            open = false;
        }
        let known: Vec<u32> = d.db.layouts.iter().map(|l| l.id).collect();
        let index_of = |id: u32| d.layouts.iter().position(|l| l.id == id);
        let edit_at = edit_layout.and_then(index_of);
        let open_at = open_window.and_then(index_of);
        for op in ops {
            st.adopt = None;
            match self.manage_layouts_op(op) {
                Ok(Some(id)) => {
                    st.selected = Some(id);
                    st.error = None;
                }
                Ok(None) => st.error = None,
                Err(e) => st.error = Some(e),
            }
        }
        if wizard {
            st.adopt = Some((st.selected, known));
            if self.designer.is_none() {
                self.enter_layout();
            }
            if let (Some(ds), Some(d)) = (self.designer.as_mut(), self.doc.as_ref()) {
                ds.open_new_layout(d);
            }
        }
        if let Some(i) = edit_at {
            // *Modifier*: Format de modèle, in Layout mode on that layout.
            if self.designer.is_none() {
                self.show_layout(i);
                self.enter_layout();
            } else if self.layout != i {
                self.leave_layout(design::Then::Switch(i));
            }
            if let Some(ds) = self.designer.as_mut()
                && ds.index == i
            {
                ds.open_setup();
            }
        }
        if let Some(i) = open_at {
            let (from, editing) = (self.win.id, self.designer.is_some());
            self.new_window();
            // From Layout mode the new window is in Browse mode; the other
            // keeps its changes.
            if editing && self.win.id != from {
                self.designer = None;
                self.mode = Some(crate::Mode::Browse);
            }
            if self.designer.is_none() {
                self.go_to_layout(i);
            }
        }
        ctx.data_mut(|m| {
            if open {
                m.insert_temp(state_id(), st);
            } else {
                m.remove::<State>(state_id());
            }
        });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::ui_tests::harness_for;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use fmp12::layouts::part;
    use fmstore::undo::Action;

    /// `ml`: layouts fnd, P, LC on table fnd (with a field `t`), in French.
    pub(crate) fn ml() -> Harness<'static, App> {
        let mut file =
            fmp12::File::from_bytes(fmp12::schema_edit::new_file("fnd").unwrap()).unwrap();
        let mut db = engine::Database::load(&file).unwrap();
        let (t, to) = (db.tables[0].id, db.occurrences[0].id);
        let spec = fmp12::schema_edit::FieldSpec::new("t", fmp12::schema::DataType::Text);
        db.add_field(&mut file, t, &spec).unwrap();
        db.edit_schema(&mut file, |ed| {
            ed.new_layout(to, "P")?;
            ed.new_layout(to, "LC")
        })
        .unwrap();
        let mut app = App::default();
        app.open("ml".into(), file.bytes().to_vec());
        let mut h = harness_for(app);
        h.run_steps(3);
        crate::prefs::get();
        i18n::set_french(Some(true));
        h
    }

    fn state(h: &Harness<'_, App>) -> Option<State> {
        h.ctx.data(|m| m.get_temp::<State>(state_id()))
    }

    fn with_state(h: &mut Harness<'_, App>, f: impl FnOnce(&mut State)) {
        let mut st = state(h).unwrap();
        f(&mut st);
        h.ctx.data_mut(|m| m.insert_temp(state_id(), st));
        h.run_steps(2);
    }

    fn select(h: &mut Harness<'_, App>, name: &str) {
        let id = id_of(h, name);
        with_state(h, |s| s.selected = Some(id));
    }

    fn id_of(h: &Harness<'_, App>, name: &str) -> u32 {
        let d = h.state().doc.as_ref().unwrap();
        d.db.layouts.iter().find(|l| l.name == name).unwrap().id
    }

    pub(crate) fn click(h: &mut Harness<'_, App>, label: &str) {
        h.get_all_by_label(label).last().unwrap().click();
        h.run_steps(4);
    }

    /// The list as stored: names in display order, folder ends left out.
    fn names(h: &Harness<'_, App>) -> Vec<String> {
        let d = h.state().doc.as_ref().unwrap();
        d.db.layouts
            .iter()
            .filter(|l| l.flags & setup::FOLDER_END == 0)
            .map(|l| l.name.clone())
            .collect()
    }

    fn open(h: &mut Harness<'_, App>) {
        let ctx = h.ctx.clone();
        h.state_mut().open_manage_layouts(&ctx);
        h.run_steps(3);
    }

    /// APP-08 M01–M09, through the window's buttons.
    #[test]
    fn app08_manage_layouts() {
        let mut h = ml();
        // M01: the window, 3 layouts, all in the menus.
        open(&mut h);
        // The title is the OS window's (or the drawn strip's).
        assert!(state(&h).is_some());
        h.get_by_label("Nom du modèle");
        for n in ["fnd", "P", "LC"] {
            assert!(h.query_all_by_label(n).count() > 0, "{n}");
        }
        let d = h.state().doc.as_ref().unwrap();
        assert!(d.layouts.iter().all(|l| l.flags & setup::HIDDEN == 0));
        // M02: Dupliquer P gives « P Copie » after P.
        select(&mut h, "P");
        click(&mut h, "Dupliquer");
        assert_eq!(names(&h), ["fnd", "P", "P Copie", "LC"]);
        // M03: Supprimer asks, then deletes.
        select(&mut h, "P Copie");
        click(&mut h, "Supprimer");
        h.get_by_label(
            "Souhaitez-vous supprimer définitivement le ou les 1 modèles sélectionnés ? (Cette action est irréversible.)",
        );
        click(&mut h, "Supprimer");
        assert_eq!(names(&h), ["fnd", "P", "LC"]);
        // M04: Nouveau (its menu).
        click(&mut h, "Nouveau");
        for n in ["Modèle/Rapport…", "Dossier…", "Séparateur"] {
            h.get_by_label(n);
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        // M05: a separator after P, then a folder after the separator.
        select(&mut h, "P");
        click(&mut h, "Nouveau");
        click(&mut h, "Séparateur");
        assert_eq!(names(&h), ["fnd", "P", "-", "LC"]);
        click(&mut h, "Nouveau");
        click(&mut h, "Dossier…");
        let (_, name, _) = state(&h).unwrap().folder_dialog.unwrap();
        assert_eq!(name, "Nouveau dossier");
        with_state(&mut h, |s| s.folder_dialog.as_mut().unwrap().1.clear());
        click(&mut h, "OK");
        h.get_by_label(
            "Vous devez indiquer un nom ne comportant pas plus de 100 caractères pour cet élément.",
        );
        click(&mut h, "OK");
        with_state(&mut h, |s| {
            s.folder_dialog.as_mut().unwrap().1 = "D1".into()
        });
        click(&mut h, "OK");
        assert_eq!(names(&h), ["fnd", "P", "-", "D1", "LC"]);
        // M06: « Afficher dans les menus de modèle » off on P.
        select(&mut h, "P");
        click(&mut h, "Afficher dans les menus de modèle");
        let d = h.state().doc.as_ref().unwrap();
        let p = d.layouts.iter().find(|l| l.name == "P").unwrap();
        assert_ne!(p.flags & setup::HIDDEN, 0);
        // M07: the search.
        with_state(&mut h, |s| s.search = "L".into());
        h.get_by_label("LC");
        assert!(h.query_by_label("P").is_none());
        with_state(&mut h, |s| s.search.clear());
        // M09: LayoutNames (a separator is `-`, the folder is left out,
        // P is listed though not in the menus).
        let db = &h.state().doc.as_ref().unwrap().db;
        let ev = |s: &str| db.eval_source(s, db.tables[0].id, 0, None).to_text();
        assert_eq!(ev("LayoutNames ( \"\" )"), "fnd\rP\r-\rLC");
        // The order as the file holds it.
        let d = h.state().doc.as_ref().unwrap();
        let back = fmp12::layouts::layouts(&d.file).unwrap();
        let back: Vec<&str> = back.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(back, ["fnd", "P", "-", "D1", "--", "LC"]);
        // M08: Ouvrir LC: a new window « ml - 2 » on LC, in Browse mode.
        select(&mut h, "LC");
        click(&mut h, "Ouvrir");
        h.run_steps(4);
        assert_eq!(h.state().window_names(), ["ml - 2", "ml"]);
        let app = h.state();
        let d = app.doc.as_ref().unwrap();
        assert_eq!(d.layouts[app.layout].name, "LC");
        assert_eq!(app.mode(), crate::Mode::Browse);
        i18n::set_french(None);
    }

    /// Ctrl+↑ ↓ and Ctrl+Alt+T; the layouts the menus list follow the order.
    #[test]
    fn manage_layouts_reorders() {
        let mut h = ml();
        h.key_press_modifiers(
            egui::Modifiers::COMMAND | egui::Modifiers::ALT,
            egui::Key::T,
        );
        h.run_steps(3);
        assert!(state(&h).is_some());
        select(&mut h, "LC");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowUp);
        h.run_steps(4);
        assert_eq!(names(&h), ["fnd", "LC", "P"]);
        let d = h.state().doc.as_ref().unwrap();
        let shown: Vec<&str> = d.layouts.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(shown, ["fnd", "LC", "P"]);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowDown);
        h.run_steps(4);
        assert_eq!(names(&h), ["fnd", "P", "LC"]);
        i18n::set_french(None);
    }

    /// The labels of the layout's parts, top to bottom.
    fn part_labels(h: &Harness<'_, App>) -> Vec<String> {
        let ds = h.state().designer.as_ref().unwrap();
        let d = h.state().doc.as_ref().unwrap();
        (0..ds.layout.parts.len())
            .map(|i| ds.part_label(d, i))
            .collect()
    }

    /// APP-08 M10–M13: Part Setup on P (top navigation and body).
    #[test]
    fn app08_part_setup() {
        let mut h = ml();
        let i = {
            let d = h.state().doc.as_ref().unwrap();
            d.layouts.iter().position(|l| l.name == "P").unwrap()
        };
        h.state_mut().layout = i;
        h.state_mut().enter_layout();
        {
            let ds = h.state_mut().designer.as_mut().unwrap();
            ds.layout.parts = vec![
                fmp12::layouts::Part {
                    kind: part::TOP_NAVIGATION,
                    height: 40.0,
                    ..Default::default()
                },
                fmp12::layouts::Part {
                    kind: part::BODY,
                    top: 40.0,
                    height: 200.0,
                    ..Default::default()
                },
            ];
            ds.layout.objects.clear();
            ds.open_parts();
        }
        h.run_steps(3);
        // M10: the list, the top navigation locked, the body movable.
        assert!(h.state().designer.as_ref().unwrap().parts_ui.is_some());
        assert_eq!(part_labels(&h), ["Navigation de haut de page", "Corps"]);
        assert_eq!(h.query_all_by_label("🔒").count(), 1);
        assert_eq!(h.query_all_by_label("⬍").count(), 1);
        // M11: En-tête, then Pied de page; the first free kind is
        // preselected, the kinds the layout has are greyed.
        click(&mut h, "Créer...");
        // The layout toolbar's Element tool has the same name.
        assert!(h.query_all_by_label("Elément").count() >= 2);
        let first = h.get_by_label("En-tête initial");
        assert_eq!(
            first.accesskit_node().toggled(),
            Some(egui::accesskit::Toggled::True)
        );
        assert!(
            h.get_all_by_label("Navigation de haut de page")
                .any(|n| n.accesskit_node().is_disabled())
        );
        click(&mut h, "En-tête");
        click(&mut h, "OK");
        click(&mut h, "Créer...");
        click(&mut h, "Pied de page");
        click(&mut h, "OK");
        assert_eq!(
            part_labels(&h),
            [
                "Navigation de haut de page",
                "En-tête",
                "Corps",
                "Pied de page"
            ]
        );
        assert_eq!(h.query_all_by_label("🔒").count(), 3);
        // M12: a sub-summary on t: OK greyed until the field; below.
        click(&mut h, "Créer...");
        click(&mut h, "Sous-récapitulatif après tri sur");
        assert!(h.get_by_label("OK").accesskit_node().is_disabled());
        click(&mut h, "t");
        click(&mut h, "OK");
        h.get_by_label(
            "Ce récapitulatif peut être imprimé au-dessus ou au-dessous des enregistrements auxquels il s'applique.",
        );
        click(&mut h, "Au-dessous");
        assert_eq!(
            part_labels(&h),
            [
                "Navigation de haut de page",
                "En-tête",
                "Corps",
                "Sous-récapitulatif par t (pied de page)",
                "Pied de page"
            ]
        );
        // Each change is one Formatage step.
        let ds = h.state_mut().designer.as_mut().unwrap();
        assert_eq!(ds.undo_steps().0, Some(Action::Format));
        // M13: deleting the empty sub-summary asks nothing.
        ds.parts_ui.as_mut().unwrap().selected = Some(3);
        h.run_steps(2);
        click(&mut h, "Supprimer");
        assert_eq!(
            part_labels(&h),
            [
                "Navigation de haut de page",
                "En-tête",
                "Corps",
                "Pied de page"
            ]
        );
        // A part changed to a fixed kind goes to its place: the header
        // becomes a title footer, after the footer.
        let ds = h.state_mut().designer.as_mut().unwrap();
        ds.change_part(1, part::TITLE_FOOTER, None, None);
        assert_eq!(
            part_labels(&h),
            [
                "Navigation de haut de page",
                "Corps",
                "Pied de page",
                "Pied de page initial"
            ]
        );
        click(&mut h, "Fin");
        assert!(h.state().designer.as_ref().unwrap().parts_ui.is_none());
        i18n::set_french(None);
    }

    /// The ⬍ order: a sub-summary moved above the body leads; its
    /// objects go with it.
    #[test]
    fn parts_reorder() {
        let mut h = ml();
        h.state_mut().enter_layout();
        let ds = h.state_mut().designer.as_mut().unwrap();
        ds.layout.parts = vec![
            fmp12::layouts::Part {
                kind: part::BODY,
                height: 100.0,
                ..Default::default()
            },
            fmp12::layouts::Part {
                kind: part::TRAILING_SUB_SUMMARY,
                top: 100.0,
                height: 30.0,
                break_field: Some((1, 1)),
                ..Default::default()
            },
        ];
        ds.layout.objects = vec![fmp12::layouts::LayoutObject {
            id: 99,
            kind: 2,
            bounds: fmp12::layouts::Bounds {
                top: 105.0,
                left: 0.0,
                bottom: 120.0,
                right: 50.0,
            },
            ..Default::default()
        }];
        ds.move_part(1, 0);
        let kinds: Vec<u64> = ds.layout.parts.iter().map(|p| p.kind).collect();
        assert_eq!(kinds, [part::LEADING_SUB_SUMMARY, part::BODY]);
        assert_eq!(
            (ds.layout.parts[1].top, ds.layout.objects[0].bounds.top),
            (30.0, 5.0)
        );
        i18n::set_french(None);
    }

    /// A wizard cancelled is forgotten: what is made next goes after the
    /// row selected then, and a folder stays before its end.
    #[test]
    fn a_cancelled_wizard_moves_nothing() {
        let mut h = ml();
        open(&mut h);
        select(&mut h, "LC");
        click(&mut h, "Nouveau");
        click(&mut h, "Modèle/Rapport…");
        assert!(h.state().designer.as_ref().unwrap().asking());
        click(&mut h, "Annuler");
        assert!(!h.state().designer.as_ref().unwrap().asking());
        select(&mut h, "fnd");
        click(&mut h, "Nouveau");
        click(&mut h, "Dossier…");
        with_state(&mut h, |s| {
            s.folder_dialog.as_mut().unwrap().1 = "D1".into()
        });
        click(&mut h, "OK");
        h.run_steps(3);
        let d = h.state().doc.as_ref().unwrap();
        let back = fmp12::layouts::layouts(&d.file).unwrap();
        let back: Vec<&str> = back.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(back, ["fnd", "D1", "--", "P", "LC"]);
        i18n::set_french(None);
    }

    /// Deleting a folder whose end is missing deletes nothing else.
    #[test]
    fn a_folder_without_its_end_goes_alone() {
        let mut h = ml();
        let app = h.state_mut();
        let id = (app
            .manage_layouts_op(Op::Folder(None, "D1".into()))
            .unwrap())
        .unwrap();
        let d = app.doc.as_ref().unwrap();
        let mut o: Vec<u32> = d.db.layouts.iter().map(|l| l.id).collect();
        // Its end before it.
        let n = o.len();
        o.swap(n - 1, n - 2);
        o.rotate_right(2);
        app.manage_layouts_op(Op::Order(o)).unwrap();
        app.manage_layouts_op(Op::Delete(id)).unwrap();
        let left = names(&h);
        assert_eq!(left, ["fnd", "P", "LC"]);
        i18n::set_french(None);
    }

    /// Eléments: after *Modifier…*, the part changed is the one selected,
    /// where it is now, whatever was selected on the canvas.
    #[test]
    fn a_part_changed_stays_selected() {
        let mut h = ml();
        h.state_mut().enter_layout();
        let p = |kind, top, height| fmp12::layouts::Part {
            kind,
            top,
            height,
            ..Default::default()
        };
        let ds = h.state_mut().designer.as_mut().unwrap();
        ds.layout.objects.clear();
        ds.layout.parts = vec![p(part::HEADER, 0.0, 20.0), p(part::BODY, 20.0, 50.0)];
        ds.open_parts();
        h.run_steps(3);
        click(&mut h, "Créer...");
        click(&mut h, "Pied de page");
        click(&mut h, "OK");
        let list = |h: &Harness<'_, App>| {
            let ds = h.state().designer.as_ref().unwrap();
            ds.parts_ui.as_ref().unwrap().selected
        };
        assert_eq!(list(&h), Some(2));
        click(&mut h, "En-tête");
        let was = h.state().designer.as_ref().unwrap().layout.clone();
        click(&mut h, "Modifier...");
        click(&mut h, "OK");
        assert_eq!(list(&h), Some(0));
        let ds = h.state().designer.as_ref().unwrap();
        assert_eq!(ds.layout, was, "OK without a change");
        click(&mut h, "Modifier...");
        click(&mut h, "Pied de page initial");
        click(&mut h, "OK");
        assert_eq!(
            part_labels(&h),
            ["Corps", "Pied de page", "Pied de page initial"]
        );
        assert_eq!(list(&h), Some(2), "at its new place");
        i18n::set_french(None);
    }

    /// Layout mode: a step that keeps the whole layout (Lock), then the
    /// layout renamed in Manage Layouts; Undo takes the step back, not
    /// the name.
    #[test]
    fn undo_after_a_rename_keeps_the_new_name() {
        let mut h = ml();
        let app = h.state_mut();
        app.enter_layout();
        let ds = app.designer.as_mut().unwrap();
        let (id, t) = (ds.layout.id, ds.insert_new_text("x".into(), 0));
        ds.select([t]);
        ds.set_locked(true);
        app.manage_layouts_op(Op::Rename(id, "B".into())).unwrap();
        let ds = app.designer.as_mut().unwrap();
        assert_eq!(ds.layout.name, "B");
        ds.undo();
        let locked = |ds: &design::Designer| {
            let o = ds
                .layout
                .objects
                .iter()
                .find(|o| o.text.as_deref() == Some("x"));
            o.unwrap().options & fmp12::layouts::LOCKED != 0
        };
        assert!(!locked(ds), "the undo took the lock back");
        let shown = ds.layout.name.clone();
        ds.apply(app.doc.as_mut().unwrap());
        let d = app.doc.as_ref().unwrap();
        let saved =
            d.db.layouts
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .name
                .clone();
        i18n::set_french(None);
        assert_eq!((shown.as_str(), saved.as_str()), ("B", "B"));
    }

    /// The folder list without folders, a folder's name selected as its
    /// dialog opens, and the folder shown deleted.
    #[test]
    fn folder_list_and_dialog() {
        let mut h = ml();
        open(&mut h);
        let list = |h: &mut Harness<'_, App>| {
            h.get_all_by_role(egui::accesskit::Role::ComboBox)
                .find(|n| n.accesskit_node().value().as_deref() == Some("Afficher tout"))
                .unwrap()
                .click();
            h.run_steps(2);
        };
        list(&mut h);
        let none = h.get_by_label("(aucun dossier défini)");
        assert!(none.accesskit_node().is_disabled());
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        click(&mut h, "Nouveau");
        click(&mut h, "Dossier…");
        h.event(egui::Event::Text("D1".into()));
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert!(names(&h).contains(&"D1".to_string()), "{:?}", names(&h));
        list(&mut h);
        h.get_by_role_and_label(egui::accesskit::Role::Button, "D1")
            .click();
        h.run_steps(3);
        let d1 = id_of(&h, "D1");
        assert_eq!(state(&h).unwrap().folder, Some(d1));
        select(&mut h, "D1");
        click(&mut h, "Supprimer");
        click(&mut h, "Supprimer");
        assert_eq!(state(&h).unwrap().folder, None);
        h.run_steps(2);
        assert!(h.query_all_by_label("LC").count() > 0);
        i18n::set_french(None);
    }

    /// VIS-83s: Ouvrir from Layout mode: a Browse-mode window on the
    /// layout, the first window's changes kept.
    #[test]
    fn open_from_layout_mode() {
        let mut h = ml();
        h.state_mut().enter_layout();
        h.run_steps(2);
        let ds = h.state_mut().designer.as_mut().unwrap();
        ds.insert_new_text("Brouillon".into(), 0);
        open(&mut h);
        select(&mut h, "LC");
        click(&mut h, "Ouvrir");
        h.run_steps(4);
        let app = h.state();
        assert_eq!(app.window_names(), ["ml - 2", "ml"]);
        assert_eq!(app.doc.as_ref().unwrap().layouts[app.layout].name, "LC");
        assert_eq!(app.mode(), crate::Mode::Browse);
        h.state_mut().select_window("ml");
        let ds = h.state().designer.as_ref().unwrap();
        let kept = ds
            .layout
            .objects
            .iter()
            .any(|o| o.text.as_deref() == Some("Brouillon"));
        assert!(kept && ds.changed());
        i18n::set_french(None);
    }

    /// VIS-17: twelve parts scroll in the list.
    #[test]
    fn many_parts_scroll() {
        let mut h = ml();
        h.state_mut().enter_layout();
        let ds = h.state_mut().designer.as_mut().unwrap();
        let part = |n: u32| fmp12::layouts::Part {
            kind: if n == 0 {
                part::BODY
            } else {
                part::TRAILING_SUB_SUMMARY
            },
            top: f64::from(n) * 20.0,
            height: 20.0,
            break_field: (n > 0).then_some((1, n)),
            ..Default::default()
        };
        ds.layout.parts = (0..12).map(part).collect();
        ds.layout.objects.clear();
        ds.open_parts();
        h.run_steps(3);
        let rows = |h: &Harness<'_, App>| -> Vec<egui::Rect> {
            h.query_all_by_label("⬍").map(|n| n.rect()).collect()
        };
        let first = rows(&h)[0];
        // (The list's box: VIS-17, 189 px inside.)
        let end = first.top() - 3.0 + 189.0;
        let over = |h: &Harness<'_, App>| rows(h).iter().any(|r| r.bottom() > end);
        assert!(over(&h), "twelve rows do not fit");
        h.event(egui::Event::PointerMoved(first.center() + vec2(60.0, 0.0)));
        h.run_steps(2);
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -2000.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(20);
        assert!(!over(&h), "the last rows in view");
        i18n::set_french(None);
    }
}
