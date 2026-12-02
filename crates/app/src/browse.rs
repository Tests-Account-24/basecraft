//! Records and View menu commands added for M5: the Sort Records dialog
//! (field list; ascending, descending or custom order by value list;
//! keep records in sorted order), Unsort, Go to Record…, saved and recent
//! finds (FND-08, kept in the file by `fmstore::savedfinds`), Revert Record…, View as Form / List / Table,
//! Zoom In / Out and the status toolbar.

use std::collections::BTreeMap;

use eframe::egui;
use fmp12::scripts::{FieldRef, SortOrder};
use fmstore::savedfinds as sf;
use fmstore::scripts::StoredRequest;

use crate::{App, View, i18n, tr};

/// UI strings: English keys, French as FileMaker 26 shows them.
pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return tr(key);
    }
    match key {
        "Sort Records…" => "Trier les enregistrements…",
        "Sort Records" => "Trier les enregistrements",
        "Unsort Records" => "Annuler le tri",
        "Unsort" => "Annuler le tri",
        "Go to Record…" => "Atteindre l'enregistrement…",
        "Go to Record" => "Atteindre l'enregistrement",
        "Go to record number:" => "Atteindre l'enregistrement n° :",
        "Saved Finds" => "Recherches enregistrées",
        "Specify Options for the Saved Find" => sf::SAVE_TITLE,
        "Edit Saved Finds" => sf::MANAGER_TITLE,
        "View by:" => "Afficher par :",
        "name" => "nom",
        "creation order" => "ordre de création",
        "custom order" => "tri personnalisé",
        "Name" => "Nom",
        "Find Request Criteria (Summary)" => "Critères de requête de recherche (récapitulatif)",
        "New…" => "Nouveau…",
        "Edit…" => "Modifier…",
        "Duplicate" => "Dupliquer",
        "Delete" => "Supprimer",
        "Advanced…" => "Avancées…",
        "Name:" => "Nom :",
        "Revert Record…" => "Rétablir l'enregistrement…",
        "Revert record to last saved version?" => {
            "Rétablir l'enregistrement à la dernière version enregistrée ?"
        }
        "Revert" => "Rétablir",
        "Save changes to this record?" => "Enregistrer les modifications de cet enregistrement ?",
        "Save" => "Enregistrer",
        "Don't Save" => "Ne pas enregistrer",
        "Move" => "Ajouter",
        "Clear All" => "Tout effacer",
        "Sort" => "Trier",
        "OK" => "OK",
        "Cancel" => "Annuler",
        "Sort Order" => "Ordre de tri",
        "Ascending order" => "Tri croissant",
        "Descending order" => "Tri décroissant",
        "Custom order based on value list" => "Tri selon liste de valeurs",
        "Keep records in sorted order" => "Conserver l'ordre de tri",
        "Current Layout" => "Modèle actif",
        "Current Table" => "Table actuelle",
        "<unknown>" => "<inconnu>",
        "Reorder based on summary field" => "Retrier selon rubrique de type Statistique",
        "Specify..." => "Définir...",
        "Override field's language for sort" => "Ignorer la langue de la rubrique",
        "Sort empty records last in ascending order" => {
            "Par ordre croissant, trier les enregistrements vierges en dernier"
        }
        "View as Form" => "Afficher sous forme de formulaire",
        "View as List" => "Afficher sous forme de liste",
        "View as Table" => "Afficher sous forme de tableau",
        "Zoom In" => "Zoom avant",
        "Zoom Out" => "Zoom arrière",
        "Fit Width" => "Ajuster à la largeur",
        "Status Toolbar" => "Barre d'outils d'état",
        k => tr(k),
    }
}

/// Find requests as the app keeps them: criteria by field, omit.
type Requests = Vec<(BTreeMap<u32, String>, bool)>;

/// One sort key of the dialog: field and order.
type Key = (u32, SortOrder);

pub struct SortDialog {
    pub order: Vec<Key>,
    /// Field picked in the left list, key picked in the right one.
    pick: Option<u32>,
    sel: Option<usize>,
    /// Order given to moved fields (and to the selected key).
    kind: SortOrder,
    keep: bool,
    /// Opened by Sort Records [With dialog] in a script.
    for_script: bool,
    /// The field list shows the current table's fields (else the layout's).
    table_fields: bool,
    /// « Par ordre croissant, trier les enregistrements vierges en dernier ».
    /// ponytail: shown and kept by the dialog, not yet passed to the sort.
    blank_last: bool,
}

impl SortDialog {
    /// A dialog on `order`, outside Sort Records (no script, no keep box).
    pub(crate) fn new(order: Vec<Key>) -> Self {
        SortDialog {
            order,
            pick: None,
            sel: None,
            kind: SortOrder::Ascending,
            keep: false,
            for_script: false,
            table_fields: true,
            blank_last: false,
        }
    }
}

/// A sort order's 16 px icon: three bars rising, falling or mixed.
fn order_icon(p: &egui::Painter, r: egui::Rect, kind: usize) {
    let heights = match kind {
        0 => [3.0, 6.0, 9.0],
        1 => [9.0, 6.0, 3.0],
        _ => [9.0, 3.0, 6.0],
    };
    for (i, h) in heights.into_iter().enumerate() {
        let x = r.left() + 4.0 + i as f32 * 3.0;
        let bar = egui::Rect::from_min_max(
            egui::pos2(x, r.bottom() - 3.0 - h),
            egui::pos2(x + 2.0, r.bottom() - 3.0),
        );
        p.rect_filled(bar, 0.0, egui::Color32::BLACK);
    }
}

/// The saved-finds manager's state.
#[derive(Default)]
pub struct FindsManager {
    order: sf::ManagerOrder,
    sel: Option<u32>,
    /// Deleted with *Supprimer*, written on OK.
    deleted: Vec<u32>,
}

#[derive(Default)]
pub struct Dialogs {
    pub sort: Option<SortDialog>,
    goto: Option<String>,
    revert: bool,
    /// "Save record changes automatically" off: Save / Don't Save / Cancel.
    pub ask_save: bool,
    /// FND-08 « Spécifier les options de la recherche enregistrée »: the
    /// name being typed.
    pub save_name: Option<String>,
    /// FND-08 « Modifier les recherches enregistrées » (step 149, Records ›
    /// Saved Finds).
    pub finds_manager: Option<FindsManager>,
    /// *Effacer toutes les recherches récentes*: this session only.
    /// ponytail: one session for every file opened in this window.
    find_session: sf::FindSession,
    /// The finds of the open file, read once per version of its bytes
    /// (the menu bar is built every frame).
    finds_cache: std::cell::RefCell<Option<((usize, usize), sf::Finds)>>,
    /// Last sort (Sort Records dialog), re-applied when "keep records in
    /// sorted order" is on.
    sort_keys: Vec<Key>,
    keep_sorted: bool,
    /// Values of the current record before its first change (Revert).
    snapshot: Option<(u32, usize, engine::Record)>,
    was_editing: bool,
    /// The Sort dialog a script opened was closed: OK or not.
    pub script_sort: Option<bool>,
    /// Last text the engine copied, given to the OS clipboard.
    clip: Option<String>,
    zoom: u32,
    /// Install OnTimer Script: when the timer last fired (egui time).
    timer_at: Option<f64>,
}

/// The Sort dialog's body, without its buttons: the field list, *Déplacer*
/// / *Tout effacer*, the sort order and the order radios. Also used by
/// *Modifier le lien*'s « Tri » (APP-05 §2.4.1).
pub(crate) fn sort_order_ui(
    ui: &mut egui::Ui,
    st: &mut SortDialog,
    fields: &[(u32, String)],
    lists: &[(u32, String)],
) {
    let name = |id: u32| {
        fields
            .iter()
            .find(|f| f.0 == id)
            .map_or(String::new(), |f| f.1.clone())
    };
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            egui::ScrollArea::vertical()
                .id_salt("sort_fields")
                .max_height(220.0)
                // In a row as tall as one line, only three fields showed.
                .min_scrolled_height(220.0)
                .show(ui, |ui| {
                    ui.set_min_width(180.0);
                    for (id, n) in fields {
                        let r = ui.selectable_label(st.pick == Some(*id), n);
                        if r.clicked() {
                            st.pick = Some(*id);
                        }
                        if r.double_clicked() {
                            st.order.retain(|k| k.0 != *id);
                            st.order.push((*id, st.kind));
                        }
                    }
                });
        });
        ui.vertical(|ui| {
            if ui.button(t("Move")).clicked()
                && let Some(f) = st.pick
            {
                st.order.retain(|k| k.0 != f);
                st.order.push((f, st.kind));
                // As in FileMaker, the moved field is selected: the order
                // buttons then apply to it.
                st.sel = Some(st.order.len() - 1);
            }
            if ui.button(t("Clear All")).clicked() {
                st.order.clear();
                st.sel = None;
            }
        });
        ui.vertical(|ui| {
            ui.strong(t("Sort Order"));
            ui.set_min_width(200.0);
            for (i, (f, o)) in st.order.iter().enumerate() {
                let arrow = match o {
                    SortOrder::Ascending => "\u{2191}",
                    SortOrder::Descending => "\u{2193}",
                    SortOrder::Custom(_) => "\u{2195}",
                };
                if ui
                    .selectable_label(st.sel == Some(i), format!("{arrow} {}", name(*f)))
                    .clicked()
                {
                    st.sel = Some(i);
                    st.kind = *o;
                }
            }
        });
    });
    ui.separator();
    let before = st.kind;
    ui.radio_value(&mut st.kind, SortOrder::Ascending, t("Ascending order"));
    ui.radio_value(&mut st.kind, SortOrder::Descending, t("Descending order"));
    ui.horizontal(|ui| {
        let custom = matches!(st.kind, SortOrder::Custom(_));
        if ui
            .radio(custom, t("Custom order based on value list"))
            .clicked()
            && !custom
            && let Some(v) = lists.first()
        {
            st.kind = SortOrder::Custom(v.0);
        }
        if let SortOrder::Custom(cur) = st.kind {
            let label = lists
                .iter()
                .find(|v| v.0 == cur)
                .map_or("", |v| v.1.as_str());
            egui::ComboBox::from_id_salt("sort_vl")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for (id, n) in lists {
                        ui.selectable_value(&mut st.kind, SortOrder::Custom(*id), n);
                    }
                });
        }
    });
    if st.kind != before
        && let Some(k) = st.sel.and_then(|i| st.order.get_mut(i))
    {
        k.1 = st.kind;
    }
}

impl App {
    /// Records › Go to Record › Go to…
    pub(crate) fn ask_go_to(&mut self) {
        self.m5.goto = Some(String::new());
    }

    /// Records › Revert Record…
    pub(crate) fn ask_revert(&mut self) {
        self.m5.revert = true;
    }

    /// Saved Finds › Save Current Find…: there is a find to save.
    pub(crate) fn can_save_find(&self) -> bool {
        !self.requests.iter().all(|r| r.0.is_empty())
    }

    /// *Enregistrer la recherche active…*: the name proposed is the
    /// find's recent-find label (FND-08 §2.3).
    pub(crate) fn ask_save_find(&mut self) {
        let reqs = self.stored(&self.app_requests());
        self.m5.save_name = Some(sf::criteria_label(&sf::normalize(&reqs)));
    }

    /// FND-08: the finds stored in the open file (node `02/5d/10`).
    pub(crate) fn finds(&self) -> sf::Finds {
        let Some(d) = self.doc.as_ref() else {
            return sf::Finds::default();
        };
        let b = d.file.bytes();
        let key = (b.as_ptr() as usize, b.len());
        let mut c = self.m5.finds_cache.borrow_mut();
        match c.as_ref() {
            Some((k, f)) if *k == key => f.clone(),
            _ => {
                let f = sf::read_finds(b).unwrap_or_default();
                *c = Some((key, f.clone()));
                f
            }
        }
    }

    /// Changes the finds stored in the open file; `None` when the file
    /// refuses the change.
    fn edit_finds<T>(
        &mut self,
        f: impl FnOnce(&mut Vec<u8>) -> Result<T, fmstore::update::UpdateError>,
    ) -> Option<T> {
        let d = self.doc.as_mut()?;
        let mut b = d.file.bytes().to_vec();
        let out = f(&mut b).ok()?;
        d.file = d.file.replaced(b).ok()?;
        Some(out)
    }

    /// The current layout's occurrence, as the file stores it.
    fn layout_occurrence(&self) -> u32 {
        self.doc
            .as_ref()
            .and_then(|d| d.layouts.get(self.layout))
            .map_or(0, |l| l.table_occurrence as u32)
    }

    /// The app's requests as stored ones: a criterion's occurrence is the
    /// layout's, or the related one of its key ([`engine::related_key`]).
    fn stored(&self, reqs: &[engine::Request]) -> Vec<StoredRequest> {
        let occ = self.layout_occurrence();
        reqs.iter()
            .map(|r| StoredRequest {
                omit: r.omit,
                criteria: r
                    .criteria
                    .iter()
                    .map(|(k, text)| {
                        let to = k >> 16;
                        let occurrence = if to == 0 { occ } else { 0x104000 | to };
                        let field = k & 0xFFFF;
                        (
                            fmstore::scripts::FieldRef { occurrence, field },
                            text.clone(),
                        )
                    })
                    .collect(),
            })
            .collect()
    }

    /// Stored requests as the app's, on the current layout.
    fn unstored(&self, reqs: &[StoredRequest]) -> Requests {
        let occ = self.layout_occurrence();
        reqs.iter()
            .map(|r| {
                let c = r.criteria.iter().map(|(f, text)| {
                    let key = if f.occurrence == occ {
                        f.field
                    } else {
                        engine::related_key(f.occurrence & 0xFFF, f.field)
                    };
                    (key, text.clone())
                });
                (c.collect(), r.omit)
            })
            .collect()
    }

    /// The Find mode requests, as performed.
    fn app_requests(&self) -> Vec<engine::Request> {
        self.requests
            .iter()
            .map(|(c, omit)| engine::Request {
                criteria: c.iter().map(|(k, v)| (*k, v.clone())).collect(),
                omit: *omit,
            })
            .collect()
    }

    /// FND-08 §2.2: a find performed with `reqs` that found `found`
    /// records joins the recent finds at the top (an identical one moves
    /// there); saved find `saved` moves there itself.
    pub(crate) fn remember_find(
        &mut self,
        saved: Option<u32>,
        reqs: &[engine::Request],
        found: usize,
    ) {
        let stored = self.stored(reqs);
        if saved.is_none() && sf::normalize(&stored).is_empty() {
            return;
        }
        let n = u32::try_from(found).unwrap_or(u32::MAX);
        let lay = fmstore::update::Layout::default();
        let id = self.edit_finds(|b| match saved {
            Some(id) => sf::run_saved_find(b, id, n, lay).map(|_| id),
            None => sf::record_find(b, &stored, n, lay),
        });
        if let Some(id) = id {
            self.m5.find_session.shown(id);
        }
    }

    /// Records › Saved Finds › a saved or recent find: performed again.
    pub fn run_find(&mut self, id: u32) {
        let Some(f) = self.finds().finds.remove(&id) else {
            return;
        };
        let reqs = self.unstored(&f.requests);
        if reqs.is_empty() || !self.commit() {
            return;
        }
        self.requests = reqs;
        self.req = 0;
        (self.request, self.omit) = self.requests[0].clone();
        self.perform_find_as(f.name.is_some().then_some(id));
    }

    /// *Effacer toutes les recherches récentes* (the file is not changed).
    pub(crate) fn clear_recent_finds(&mut self) {
        let f = self.finds();
        self.m5.find_session.clear_recent(&f);
    }

    /// The Saved Finds menu (§2.1) in this session.
    pub(crate) fn finds_menu(&self) -> sf::Menu {
        sf::menu(&self.finds(), &self.m5.find_session)
    }

    /// *Modifier les recherches enregistrées…* and step 149.
    pub(crate) fn open_finds_manager(&mut self) {
        self.m5.finds_manager = Some(FindsManager::default());
    }

    /// Saves the current find under `name` (tests).
    #[cfg(test)]
    pub fn save_find(&mut self, name: &str) {
        let reqs = self.stored(&self.app_requests());
        let lay = fmstore::update::Layout::default();
        self.edit_finds(|b| sf::save_find(b, &reqs, 0, name, lay));
    }

    /// View › View as Form / List / Table.
    pub(crate) fn set_view(&mut self, v: View) {
        if self.view != v {
            self.view = v;
            self.fire(fmp12::triggers::event::VIEW_CHANGE);
        }
    }

    /// Called once per frame before the layout is drawn: dialogs, the
    /// Revert snapshot, "keep sorted", the clipboard, the zoom, the
    /// debugger.
    pub fn m5_frame(&mut self, ctx: &egui::Context) {
        // Revert Record: the record's values before its first change.
        let editing = self.editing.is_some();
        if !editing && let (Some(t), Some(r)) = (self.table(), self.current_record()) {
            let rec = self
                .doc
                .as_ref()
                .and_then(|d| d.db.table(t)?.records.get(r).cloned());
            self.m5.snapshot = rec.map(|x| (t, r, x));
        }
        // Keep records in sorted order: sorted again after each commit.
        if self.m5.was_editing && !editing && self.m5.keep_sorted {
            let keys = self.m5.sort_keys.clone();
            self.apply_sort(&keys);
        }
        self.m5.was_editing = editing;
        // Cut / Copy steps: to the OS clipboard.
        if let Some(c) = self.engine.as_ref().and_then(|e| e.clipboard.clone())
            && self.m5.clip.as_ref() != Some(&c)
        {
            ctx.copy_text(c.clone());
            self.m5.clip = Some(c);
        }
        // Install OnTimer Script: the script runs every interval while
        // no other script runs (as FileMaker, it waits for idle).
        match self.engine.as_ref().and_then(|e| e.timer.clone()) {
            Some(tm) => {
                let now = ctx.input(|i| i.time);
                let since = *self.m5.timer_at.get_or_insert(now);
                if now - since >= tm.interval {
                    if self.active.is_none() && self.trigger_queue.is_empty() {
                        self.trigger_queue.push_back((tm.script, tm.parameter));
                    }
                    self.m5.timer_at = Some(now);
                }
                let left = (since + tm.interval - now).max(0.05);
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            }
            None => self.m5.timer_at = None,
        }
        // Zoom (Set Zoom Level, View › Zoom).
        // ponytail: the whole UI zooms, menus included; zooming only the
        // layout needs a scaled painter in the drawing code.
        // Phone mode scales the layout alone (`phone.rs`).
        self.phone_frame(ctx);
        let zoom = if self.phone { 100 } else { self.win.zoom };
        if self.m5.zoom != zoom {
            self.m5.zoom = zoom;
            ctx.set_zoom_factor(zoom.clamp(25, 400) as f32 / 100.0);
        }
        self.sort_ui(ctx);
        self.goto_ui(ctx);
        self.saved_find_ui(ctx);
        self.finds_manager_ui(ctx);
        self.revert_ui(ctx);
        self.save_ui(ctx);
        self.debugger_window(ctx);
        self.script_ui_frame(ctx);
    }

    /// Opens the Sort Records dialog on the last sort order.
    pub fn open_sort(&mut self, for_script: bool) {
        if !for_script && !self.commit() {
            return;
        }
        self.m5.sort = Some(SortDialog {
            order: self.m5.sort_keys.clone(),
            pick: None,
            sel: None,
            kind: SortOrder::Ascending,
            // Checked until a sort says otherwise, as FileMaker opens it.
            keep: self.m5.keep_sorted || self.m5.sort_keys.is_empty(),
            for_script,
            table_fields: false,
            blank_last: false,
        });
    }

    /// Records › Unsort Records: creation order.
    pub fn unsort(&mut self) {
        if !self.commit() {
            return;
        }
        let Some(tb) = self.table() else { return };
        self.found(tb).sort_unstable();
        self.sorted.insert(tb, false);
        self.current.insert(tb, 0);
        self.last_sort.clear();
    }

    /// Sorts the found set by `keys` (fields of the current table).
    pub fn apply_sort(&mut self, keys: &[Key]) {
        let Some(tb) = self.table() else { return };
        let Some(to) = self
            .doc
            .as_ref()
            .and_then(|d| d.layouts.get(self.layout))
            .map(|l| (l.table_occurrence & 0xFFF) as u32)
        else {
            return;
        };
        let refs: Vec<(FieldRef, SortOrder)> = keys
            .iter()
            .map(|(f, o)| {
                // A related field's key: its occurrence above the field.
                let r = FieldRef {
                    to: if f >> 16 == 0 { to } else { f >> 16 },
                    field: f & 0xFFFF,
                    repetition: 1,
                };
                (r, *o)
            })
            .collect();
        let mut found = self.found(tb).clone();
        if let Some(d) = &self.doc {
            script::sort(&d.db, to, &mut found, &refs);
        }
        self.found.insert(tb, found);
        self.sorted.insert(tb, !keys.is_empty());
        self.current.insert(tb, 0);
        self.last_sort = keys
            .iter()
            .map(|(f, o)| {
                let o = match o {
                    SortOrder::Descending => engine::Order::Descending,
                    _ => engine::Order::Ascending,
                };
                (*f, o)
            })
            .collect();
    }

    /// The Sort dialog (« Tri »), drawn as FileMaker's WPF dialog as
    /// measured (VIS-08, `wpf.rs`).
    fn sort_ui(&mut self, ctx: &egui::Context) {
        use crate::chrome::rgb;
        use crate::wpf::{self, INK, ROW_INK, at};
        let Some(mut st) = self.m5.sort.take() else {
            return;
        };
        let Some(tb) = self.table() else { return };
        let Some(d) = self.doc.as_ref() else { return };
        let table: Vec<(u32, String)> =
            d.db.table(tb)
                .map(|x| x.fields.iter().map(|f| (f.id, f.name.clone())).collect())
                .unwrap_or_default();
        // « Modèle actif »: the layout's fields, local ones first, each
        // group by name; related ones as Occurrence::Field.
        let lay = d.layouts.get(self.layout);
        let lto = lay.map_or(0, |l| (l.table_occurrence & 0xFFF) as u32);
        let mut on_layout: Vec<(u32, String)> = Vec::new();
        for o in lay.iter().flat_map(|l| &l.objects) {
            let Some((to, f, _)) = o.field.filter(|_| o.kind == fmp12::layouts::kind::FIELD) else {
                continue;
            };
            let (to, f) = ((to & 0xFFF) as u32, f as u32);
            let item = if to == lto || to == 0 {
                table.iter().find(|x| x.0 == f).cloned()
            } else {
                let occ = d.db.occurrences.iter().find(|x| x.id == to);
                let field =
                    d.db.table_of(to)
                        .and_then(|t| t.fields.iter().find(|x| x.id == f));
                occ.zip(field).map(|(oc, fl)| {
                    let name = format!("{}::{}", oc.name, fl.name);
                    (engine::related_key(to, f), name)
                })
            };
            if let Some(i) = item
                && !on_layout.iter().any(|x| x.0 == i.0)
            {
                on_layout.push(i);
            }
        }
        on_layout.sort_by_key(|(k, n)| (*k >> 16 != 0, n.to_lowercase()));
        let lists: Vec<(u32, String)> =
            d.db.value_lists
                .iter()
                .map(|v| (v.id, v.name.clone()))
                .collect();
        let lay_name = lay.map_or("", |l| l.name.as_str());
        let to_name =
            d.db.occurrences
                .iter()
                .find(|x| x.id == lto)
                .map_or("", |x| x.name.as_str());
        let sources = [
            (false, format!("{} (“  {lay_name} ”)", t("Current Layout"))),
            (true, format!("{} (“  {to_name} ”)", t("Current Table"))),
        ];
        let from_table = st.table_fields || on_layout.is_empty();
        let fields = if from_table { &table } else { &on_layout };
        let name = |k: u32| {
            table
                .iter()
                .chain(&on_layout)
                .find(|f| f.0 == k)
                .map_or(String::new(), |f| f.1.clone())
        };
        // None: still open; Some(None): cancel; Some(Some(keys)): sort.
        let mut done: Option<Option<Vec<Key>>> = None;
        let mut unsort = false;
        let title = if i18n::french() {
            "Tri"
        } else {
            "Sort Records"
        };
        // VIS-08: a 586 × 439 px client area.
        let shut = wpf::dialog(ctx, "sort_records", title, [586.0, 439.0], |ui| {
            let o = wpf::origin(ui);
            let items: Vec<_> = sources
                .iter()
                .map(|(v, n)| (*v, n.as_str(), *v == from_table))
                .collect();
            let cur = &sources[usize::from(from_table)].1;
            let r = at(o, [13.0, 44.0, 231.0, 21.0]);
            if let Some(v) = wpf::combo(ui, r, "sort_source", cur, true, &items) {
                st.table_fields = v;
                st.pick = None;
            }
            wpf::text(ui, o, 344.0, 50.0, t("Sort Order"), INK);
            // The two lists: rows 20 px from y 70, text 12 px in.
            let lists_at = [13.0, 344.0];
            for x in lists_at {
                wpf::list_box(ui, at(o, [x, 68.0, 231.0, 187.0]), rgb(0x828790));
            }
            let named = if i18n::french() {
                "liste Ordre de tri"
            } else {
                "Sort Order list"
            };
            crate::chrome::region(ui, at(o, [344.0, 68.0, 231.0, 187.0]), named);
            let n_rows = [fields.len(), st.order.len()];
            let mut clicked: [Option<(usize, bool)>; 2] = [None, None];
            for (side, x) in lists_at.into_iter().enumerate() {
                let r = at(o, [x + 1.0, 69.0, 229.0, 185.0]);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                egui::ScrollArea::vertical()
                    .id_salt(("sort_list", side))
                    .auto_shrink(false)
                    .show(&mut child, |ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        ui.add_space(1.0);
                        for i in 0..n_rows[side] {
                            let size = egui::vec2(r.width(), 20.0);
                            let (rr, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            let o = rr.min - egui::vec2(x + 1.0, 70.0);
                            let (key, on) = match side {
                                0 => (fields[i].0, st.pick == Some(fields[i].0)),
                                _ => (st.order[i].0, st.sel == Some(i)),
                            };
                            if on {
                                ui.painter().rect_filled(rr, 0.0, rgb(0xCCE8FF));
                            }
                            let s = if side == 0 {
                                fields[i].1.clone()
                            } else {
                                name(key)
                            };
                            let w = wpf::width(ui, &s).min(190.0);
                            let tr = at(o, [x + 12.0, 72.0, w, 15.0]);
                            let hits = [
                                wpf::row(ui, rr, ("sort", side, i)),
                                wpf::text_in(ui, tr, &s, &s, ROW_INK),
                            ];
                            if side == 1 {
                                let kind = match st.order[i].1 {
                                    SortOrder::Ascending => 0,
                                    SortOrder::Descending => 1,
                                    SortOrder::Custom(_) => 2,
                                };
                                order_icon(
                                    ui.painter(),
                                    at(o, [x + 207.0, 71.0, 16.0, 16.0]),
                                    kind,
                                );
                            }
                            if hits.iter().any(|h| h.clicked()) {
                                clicked[side] = Some((i, false));
                            }
                            if hits.iter().any(|h| h.double_clicked()) {
                                clicked[side] = Some((i, true));
                            }
                        }
                    });
            }
            let add = |st: &mut SortDialog, f: u32| {
                st.order.retain(|k| k.0 != f);
                st.order.push((f, st.kind));
                // As in FileMaker, the moved field is selected: the order
                // buttons then apply to it.
                st.sel = Some(st.order.len() - 1);
            };
            if let Some((i, double)) = clicked[0] {
                st.pick = Some(fields[i].0);
                if double {
                    add(&mut st, fields[i].0);
                }
            }
            if let Some((i, double)) = clicked[1] {
                st.sel = Some(i);
                st.kind = st.order[i].1;
                if double {
                    st.order.remove(i);
                    st.sel = None;
                }
            }
            let r = at(o, [257.0, 68.0, 75.0, 22.0]);
            if wpf::button(ui, r, t("Clear All"), !st.order.is_empty(), false).clicked() {
                st.order.clear();
                st.sel = None;
            }
            let r = at(o, [257.0, 99.0, 75.0, 22.0]);
            if wpf::button(ui, r, t("Move"), st.pick.is_some(), false).clicked()
                && let Some(f) = st.pick
            {
                add(&mut st, f);
            }
            // The order: greyed until a field is picked.
            let active = st.pick.is_some() || st.sel.is_some();
            let before = st.kind;
            let custom = match st.kind {
                SortOrder::Custom(v) => Some(v),
                _ => None,
            };
            let orders = [
                (273.0, t("Ascending order"), SortOrder::Ascending),
                (293.0, t("Descending order"), SortOrder::Descending),
                (
                    312.0,
                    t("Custom order based on value list"),
                    SortOrder::Custom(custom.or(lists.first().map(|v| v.0)).unwrap_or(0)),
                ),
            ];
            for (i, (y, label, kind)) in orders.into_iter().enumerate() {
                order_icon(
                    ui.painter(),
                    at(o, [73.0, 269.0 + 20.0 * i as f32, 16.0, 16.0]),
                    i,
                );
                let on = match i {
                    2 => custom.is_some(),
                    _ => st.kind == kind,
                };
                let enabled = active && (i < 2 || !lists.is_empty());
                if wpf::radio(ui, o, 98.0, y, label, on, enabled) {
                    st.kind = kind;
                }
            }
            let cur = custom
                .and_then(|c| lists.iter().find(|v| v.0 == c))
                .map_or(t("<unknown>"), |v| v.1.as_str());
            let items: Vec<_> = lists
                .iter()
                .map(|(id, n)| (*id, n.as_str(), custom == Some(*id)))
                .collect();
            let r = at(o, [349.0, 308.0, 198.0, 21.0]);
            if let Some(v) = wpf::combo(ui, r, "sort_vl", cur, active && custom.is_some(), &items) {
                st.kind = SortOrder::Custom(v);
            }
            if st.kind != before
                && let Some(k) = st.sel.and_then(|i| st.order.get_mut(i))
            {
                k.1 = st.kind;
            }
            let line = at(o, [25.0, 341.0, 547.0, 1.0]);
            ui.painter().hline(
                line.x_range(),
                line.top() + 0.5,
                egui::Stroke::new(1.0, rgb(0xA0A0A0)),
            );
            // Not in BaseCraft: summary-field reorder, a sort language.
            let mut off = false;
            wpf::check(
                ui,
                o,
                98.0,
                357.0,
                t("Reorder based on summary field"),
                &mut off,
                false,
            );
            wpf::button(
                ui,
                at(o, [349.0, 353.0, 88.0, 22.0]),
                t("Specify..."),
                false,
                false,
            );
            let label = t("Override field's language for sort");
            wpf::check(ui, o, 98.0, 385.0, label, &mut off, false);
            let lang = if i18n::french() {
                "Français"
            } else {
                "English"
            };
            let r = at(o, [349.0, 382.0, 198.0, 21.0]);
            wpf::combo::<u8>(ui, r, "sort_language", lang, false, &[]);
            let r = at(o, [16.0, 421.0, 346.0, 15.0]);
            let label = t("Sort empty records last in ascending order");
            wpf::check_in(ui, r, label, true, &mut st.blank_last, true);
            let r = at(o, [16.0, 442.0, 346.0, 15.0]);
            let label = t("Keep records in sorted order");
            wpf::check_in(ui, r, label, true, &mut st.keep, true);
            let b = |x: f32| at(o, [x, 438.0, 75.0, 22.0]);
            let label = if i18n::french() {
                "Annuler tri"
            } else {
                "Unsort"
            };
            if wpf::button(ui, b(332.0), label, true, false).clicked() {
                unsort = true;
                done = Some(None);
            }
            if wpf::button(ui, b(415.0), t("Sort"), !st.order.is_empty(), false).clicked() {
                done = Some(Some(st.order.clone()));
            }
            if wpf::button(ui, b(497.0), t("Cancel"), true, true).clicked() {
                done = Some(None);
            }
        });
        if shut {
            done = Some(None);
        }
        let Some(result) = done else {
            self.m5.sort = Some(st);
            return;
        };
        if st.for_script {
            self.m5.script_sort = Some(result.is_some());
        }
        if unsort {
            self.unsort();
        }
        if let Some(keys) = result {
            self.m5.keep_sorted = st.keep;
            self.m5.sort_keys = keys.clone();
            self.apply_sort(&keys);
        }
    }

    fn goto_ui(&mut self, ctx: &egui::Context) {
        let Some(mut n) = self.m5.goto.take() else {
            return;
        };
        let Some(tb) = self.table() else { return };
        let count = self.found(tb).len();
        let mut done = None;
        egui::Modal::new(egui::Id::NULL.with("go_to_record")).show(ctx, |ui| {
            ui.heading(t("Go to Record"));
            ui.horizontal(|ui| {
                ui.label(t("Go to record number:"));
                let r = ui.text_edit_singleline(&mut n);
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = Some(true);
                }
            });
            ui.label(format!("1 – {count}"));
            ui.horizontal(|ui| {
                if ui.button(t("OK")).clicked() {
                    done = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        match done {
            None => self.m5.goto = Some(n),
            Some(true) => {
                if let Ok(k) = n.trim().parse::<usize>()
                    && (1..=count).contains(&k)
                    && self.commit()
                {
                    self.current.insert(tb, k - 1);
                    self.fire(fmp12::triggers::event::RECORD_LOAD);
                }
            }
            Some(false) => {}
        }
    }

    /// « Spécifier les options de la recherche enregistrée »: *Nom :*,
    /// *Avancées…* (greyed: no request editor), *Enregistrer*, *Annuler*.
    fn saved_find_ui(&mut self, ctx: &egui::Context) {
        let Some(mut name) = self.m5.save_name.take() else {
            return;
        };
        let mut done = None;
        egui::Modal::new(egui::Id::NULL.with("save_find")).show(ctx, |ui| {
            ui.heading(t("Specify Options for the Saved Find"));
            ui.horizontal(|ui| {
                ui.label(t("Name:"));
                ui.text_edit_singleline(&mut name);
            });
            ui.horizontal(|ui| {
                ui.add_enabled(false, egui::Button::new(t("Advanced…")));
                let ok = !name.trim().is_empty();
                if ui.add_enabled(ok, egui::Button::new(t("Save"))).clicked() {
                    done = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        match done {
            None => self.m5.save_name = Some(name),
            Some(true) => {
                let reqs = self.stored(&self.app_requests());
                let found = self.table().map_or(0, |t| self.found(t).len());
                let found = u32::try_from(found).unwrap_or(u32::MAX);
                let name = name.trim().to_string();
                let lay = fmstore::update::Layout::default();
                self.edit_finds(|b| sf::save_find(b, &reqs, found, &name, lay));
            }
            Some(false) => {}
        }
    }

    /// « Modifier les recherches enregistrées »: *Afficher par :*, the
    /// list (*Nom*, *Critères de requête de recherche (récapitulatif)*),
    /// *Supprimer* (written on OK), *OK* and *Annuler*. ponytail: no
    /// request editor, so *Nouveau…*, *Modifier…* and *Dupliquer* are
    /// greyed, and *tri personnalisé* keeps creation order (no dragging).
    fn finds_manager_ui(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.m5.finds_manager.take() else {
            return;
        };
        let rows = self
            .doc
            .as_ref()
            .and_then(|d| sf::manager(d.file.bytes(), &m.order).ok())
            .unwrap_or_default();
        let mut done = None;
        egui::Modal::new(egui::Id::NULL.with("saved_finds_manager")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.heading(t("Edit Saved Finds"));
            ui.horizontal(|ui| {
                ui.label(t("View by:"));
                let label = |o: &sf::ManagerOrder| match o {
                    sf::ManagerOrder::Name => t("name"),
                    sf::ManagerOrder::Creation => t("creation order"),
                    sf::ManagerOrder::Custom(_) => t("custom order"),
                };
                egui::ComboBox::from_id_salt("finds_order")
                    .selected_text(label(&m.order))
                    .show_ui(ui, |ui| {
                        for o in [
                            sf::ManagerOrder::Name,
                            sf::ManagerOrder::Creation,
                            sf::ManagerOrder::Custom(Vec::new()),
                        ] {
                            let l = label(&o);
                            ui.selectable_value(&mut m.order, o, l);
                        }
                    });
            });
            egui::Grid::new("finds_rows").striped(true).show(ui, |ui| {
                ui.strong(t("Name"));
                ui.strong(t("Find Request Criteria (Summary)"));
                ui.end_row();
                for r in rows.iter().filter(|r| !m.deleted.contains(&r.id)) {
                    if ui.selectable_label(m.sel == Some(r.id), &r.name).clicked() {
                        m.sel = Some(r.id);
                    }
                    ui.label(&r.summary);
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                for b in ["New…", "Edit…", "Duplicate"] {
                    ui.add_enabled(false, egui::Button::new(t(b)));
                }
                let sel = m.sel.filter(|s| !m.deleted.contains(s));
                if ui
                    .add_enabled(sel.is_some(), egui::Button::new(t("Delete")))
                    .clicked()
                {
                    m.deleted.extend(sel);
                }
            });
            ui.horizontal(|ui| {
                if ui.button(t("OK")).clicked() {
                    done = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        match done {
            None => self.m5.finds_manager = Some(m),
            Some(true) => {
                let lay = fmstore::update::Layout::default();
                for id in m.deleted {
                    self.edit_finds(|b| sf::delete_saved_find(b, id, lay));
                }
            }
            Some(false) => {}
        }
    }

    /// Layout Setup › "Save record changes automatically" (on unless the
    /// current layout turns it off).
    pub fn auto_save(&self) -> bool {
        self.doc
            .as_ref()
            .and_then(|d| d.layouts.get(self.layout))
            .is_none_or(|l| l.options & fmp12::layouts::setup::NO_AUTO_SAVE == 0)
    }

    pub fn ask_save(&mut self) {
        self.m5.ask_save = true;
    }

    /// Leaving a modified record with automatic saving off: Save commits
    /// it, Don't Save reverts it, Cancel stays in it.
    ///
    /// ponytail: the action that left the record is not done after the
    /// answer (FileMaker goes on with it); the user does it again.
    fn save_ui(&mut self, ctx: &egui::Context) {
        if !self.m5.ask_save {
            return;
        }
        let mut done = None;
        egui::Modal::new(egui::Id::NULL.with("save_record")).show(ctx, |ui| {
            ui.label(t("Save changes to this record?"));
            ui.horizontal(|ui| {
                for (i, b) in ["Save", "Don't Save", "Cancel"].into_iter().enumerate() {
                    if ui.button(t(b)).clicked() {
                        done = Some(i);
                    }
                }
            });
        });
        let Some(i) = done else { return };
        self.m5.ask_save = false;
        match i {
            0 => {
                self.commit_record();
            }
            1 => self.revert_record(),
            _ => {}
        }
    }

    fn revert_ui(&mut self, ctx: &egui::Context) {
        if !self.m5.revert {
            return;
        }
        let mut done = None;
        egui::Modal::new(egui::Id::NULL.with("revert_record")).show(ctx, |ui| {
            ui.label(t("Revert record to last saved version?"));
            ui.horizontal(|ui| {
                if ui.button(t("Revert")).clicked() {
                    done = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
                    done = Some(false);
                }
            });
        });
        if let Some(yes) = done {
            self.m5.revert = false;
            if yes {
                self.revert_record();
            }
        }
    }

    /// Puts back the values the record had before its first change.
    pub fn revert_record(&mut self) {
        let (Some((t, r)), Some((st, sr, rec))) = (self.editing, self.m5.snapshot.clone()) else {
            return;
        };
        if (t, r) != (st, sr) || !self.record_revert() {
            return;
        }
        if let Some(tb) = self
            .doc
            .as_mut()
            .and_then(|d| d.db.tables.iter_mut().find(|x| x.id == t))
            && let Some(x) = tb.records.get_mut(r)
        {
            *x = rec;
        }
        self.editing = None;
    }
}

/// FileMaker's zoom levels.
const LEVELS: [u32; 8] = [25, 50, 75, 100, 150, 200, 300, 400];

pub(crate) fn zoom_step(z: u32, up: bool) -> u32 {
    let z = if z == 0 { 100 } else { z };
    if up {
        LEVELS.iter().copied().find(|l| *l > z).unwrap_or(400)
    } else {
        LEVELS.iter().rev().copied().find(|l| *l < z).unwrap_or(25)
    }
}
