//! File › Manage › Value Lists… (APP-06): *Gérer les listes de valeurs*
//! (the lists, their order, Create / Edit / Duplicate / Delete),
//! *Modifier la liste* (name, custom values kept as typed) and
//! *Rubriques pour la liste de valeurs* (first and second field, related
//! values, sort, « Trier de nouveau les valeurs en fonction de » and its
//! language, SCH-06 §2.2) and « Utiliser la liste d'un autre fichier »
//! (a FileMaker data source and a list of its file, SCH-06 §2.2 type
//! `02`). Nothing reaches the file before OK, which writes every change in
//! one schema edit (`fmp12::schema_edit`, then `Database::reload_schema`);
//! Cancel with changes asks first.

use eframe::egui;
use fmp12::valuelists::Source;

use crate::{App, chrome, i18n, wpf};

/// UI strings: English keys, French as APP-06 quotes FileMaker 26.
pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Value Lists…" => "Listes de valeurs…",
        "Manage Value Lists for" => "Gérer les listes de valeurs pour",
        "Value lists provide predefined values for entering, validating and organizing data. You can show them as checkboxes, drop-down lists and more." => {
            "Les listes de valeurs présentent des valeurs prédéfinies permettant d'entrer, de valider et de classer des données de façon personnalisée. Vous pouvez présenter ces valeurs sous forme de cases à cocher, de listes déroulantes, etc."
        }
        "item(s)" => "élément(s)",
        "View by:" => "Afficher par :",
        "Reorder" => "Réorganiser",
        "Value Lists" => "Listes de valeurs",
        "creation order" => "ordre de création",
        "value list name" => "nom de la liste",
        "source" => "provenance",
        "custom order" => "tri personnalisé",
        "Value List Name" => "Nom de la liste de valeurs",
        "Source" => "Provenance",
        "Values" => "Valeurs",
        "Custom Values" => "Valeurs personnalisées",
        "Field" => "Rubrique",
        "Fields:" => "Rubriques :",
        "Field:" => "Rubrique :",
        " (related values only)" => " (valeurs liées uniquement)",
        "and" => "et",
        "New…" => "Créer...",
        "Edit…" => "Modifier...",
        "Duplicate" => "Dupliquer",
        "Delete" => "Supprimer",
        "OK" => "OK",
        "Cancel" => "Annuler",
        "Copy" => "Copie",
        "Are you sure you want to discard all changes made in this window?" => {
            "Souhaitez-vous vraiment supprimer toutes les modifications effectuées dans cette fenêtre ?"
        }
        "Edit Value List" => "Modifier la liste",
        "Value List Name:" => "Nom de la liste :",
        "New Value List" => "Nouvelle liste de valeurs",
        "Use values from field:" => "Utiliser les valeurs de :",
        "Specify Fields…" => "Rubriques...",
        "Use value list from another file:" => "Utiliser la liste d'un autre fichier :",
        "Value List:" => "Liste de valeurs :",
        "<unknown>" => "<inconnu>",
        "<Undefined>" => "<Non définie>",
        "Use custom values" => "Utiliser les valeurs personnalisées",
        "Enter a return after each value." => "Entrez un retour à la fin de chaque valeur.",
        "Enter a dash \"-\" to create a divider in the list." => {
            "Entrez un tiret \"-\" pour créer une ligne de séparation dans la liste."
        }
        "You must specify a name of no more than 100 characters for this item." => {
            "Vous devez indiquer un nom ne comportant pas plus de 100 caractères pour cet élément."
        }
        "This name is already in use. Please specify a unique name." => {
            "Ce nom est déjà utilisé. Veuillez indiquer un nom unique."
        }
        "Specify Fields for Value List" => "Rubriques pour la liste de valeurs",
        // VIS-42's three lines.
        "Select the field containing the values to use. Show values from the first field," => {
            "Sélectionnez la rubrique contenant les valeurs à utiliser. Affichez des valeurs de la première rubrique,"
        }
        "the second field, or both (for example, ItemID ItemDescription). Only values from the" => {
            "de la seconde ou des deux (par exemple, IDElement DescriptionElement). Seules les valeurs de la"
        }
        "first field will be stored and applied." => {
            "première rubrique seront stockées et appliquées."
        }
        "Use values from first field" => "Utiliser les valeurs de la première rubr.",
        "Also display values from second field" => "Afficher aussi les valeurs de la 2e rubrique",
        "Include all values" => "Inclure toutes les valeurs",
        "Include only related values starting from:" => {
            "Inclure uniquement les valeurs liées à partir de :"
        }
        "Current Table" => "Table active",
        "Related Tables" => "Tables liées",
        "Unrelated Tables" => "Tables non liées",
        "<None>" => "<Aucune>",
        "Show values only from second field" => "Afficher uniq. les valeurs de la 2e rub.",
        "Sort values using:" => "Trier les valeurs à l'aide de :",
        "First field" => "Première rubrique",
        "Second field" => "Seconde rubrique",
        "Second field's table list" => "liste Table de la deuxième rubrique",
        "Related table list" => "liste Table liée",
        "Re-sort values based on:" => "Trier de nouveau les valeurs en fonction de :",
        // APP-06 v1.1 §2.4.
        "Add FileMaker Data Source…" => "Ajouter source de données FileMaker…",
        "Open File" => "Ouvrir fichier",
        "Other File" => "Autre fichier",
        "List:" => "Liste :",
        "file:" => "fichier :",
        _ => key,
    }
}

/// One list as the dialog holds it.
#[derive(Clone, Debug)]
struct Row {
    /// `None` for a list added in the dialog.
    id: Option<u32>,
    name: String,
    source: Source,
    changed: bool,
}

/// *Rubriques pour la liste de valeurs*.
#[derive(Clone, Debug, Default, PartialEq)]
struct Fields {
    to: u32,
    field: Option<u32>,
    second: Option<(u32, Option<u32>)>,
    second_only: bool,
    sort_by_second: bool,
    /// The starting occurrence; 0 until one is chosen.
    related_from: Option<u32>,
    /// « Trier de nouveau… »: the REC-03c language code.
    resort: Option<u32>,
}

impl Fields {
    fn source(&self) -> Option<Source> {
        let second = match self.second {
            Some((t, f)) => Some((t, f?)),
            None => None,
        };
        Some(Source::Field {
            to: self.to,
            field: self.field?,
            second,
            second_only: self.second_only && second.is_some(),
            sort_by_second: self.sort_by_second && second.is_some(),
            related_from: self.related_from,
            resort: self.resort,
        })
    }
}

/// *Modifier la liste* (`at`: its row, `None` for a new one).
#[derive(Clone, Debug)]
struct Edit {
    at: Option<usize>,
    name: String,
    custom: bool,
    /// Custom values, one per line, as typed.
    values: String,
    fields: Fields,
    /// « Utiliser la liste d'un autre fichier »: (data source, list id),
    /// 0 for none chosen yet.
    other: Option<(u32, u32)>,
    /// The lists of the chosen source's file: (source, [(id, name)]).
    other_lists: Option<(u32, Vec<(u32, String)>)>,
    /// The field dialog, open, with the choice it falls back to.
    choosing: Option<Fields>,
    alert: Option<String>,
    /// How many data sources the dialog had added when this opened: Cancel
    /// drops those added since.
    sources: usize,
    /// The name was selected (on open).
    named: bool,
}

impl Edit {
    fn of(at: Option<usize>, r: &Row) -> Edit {
        let mut e = Edit {
            at,
            name: r.name.clone(),
            custom: true,
            values: String::new(),
            fields: Fields::default(),
            other: None,
            other_lists: None,
            choosing: None,
            named: false,
            alert: None,
            sources: 0,
        };
        match &r.source {
            Source::Custom(v) => e.values = v.replace('\r', "\n"),
            Source::Field {
                to,
                field,
                second,
                second_only,
                sort_by_second,
                related_from,
                resort,
            } => {
                e.custom = false;
                e.fields = Fields {
                    to: *to,
                    field: Some(*field),
                    second: second.map(|(t, f)| (t, Some(f))),
                    second_only: *second_only,
                    sort_by_second: *sort_by_second,
                    related_from: *related_from,
                    resort: *resort,
                };
            }
            Source::External { source, list } => {
                e.custom = false;
                e.other = Some((*source, *list));
            }
            Source::Unknown(_) => {}
        }
        e
    }

    /// The source: custom values kept as typed (a final return dropped),
    /// also for « another file » with no file chosen (APP-06 §2.2).
    fn source(&self) -> Source {
        let other = self.other.filter(|_| !self.custom);
        if let Some((source, list)) = other.filter(|o| o.0 != 0) {
            return Source::External { source, list };
        }
        let by_field = !self.custom && other.is_none();
        match self.fields.source().filter(|_| by_field) {
            Some(s) => s,
            None => {
                let v = self.values.strip_suffix('\n').unwrap_or(&self.values);
                Source::Custom(v.replace('\n', "\r"))
            }
        }
    }
}

/// *Afficher par*.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum View {
    #[default]
    Creation,
    Name,
    Source,
    /// ponytail: as creation order (no ⬍ handle to reorder yet).
    Custom,
}

#[derive(Clone, Debug, Default)]
struct Dialog {
    rows: Vec<Row>,
    selected: Option<usize>,
    deleted: Vec<u32>,
    view: View,
    edit: Option<Edit>,
    /// Cancel with changes: « Souhaitez-vous vraiment … ».
    discard: bool,
    /// The layout's occurrence (« Table active »).
    active_to: u32,
    /// The file's FileMaker data sources (SCH-05): (id, name).
    sources: Vec<(u32, String)>,
    /// APP-06 v1.1 §2.4: sources made by « Ajouter source de données
    /// FileMaker… », written on OK: (id in the dialog, name, path line,
    /// the file chosen).
    new_sources: Vec<(u32, String, String, std::path::PathBuf)>,
    /// The lists of each source's file, read once: (id, name).
    lists_of: std::collections::BTreeMap<u32, Vec<(u32, String)>>,
    /// The current file's folder.
    dir: Option<std::path::PathBuf>,
    error: Option<String>,
    /// Manage Database… was chosen in a list of tables.
    manage: bool,
}

/// The file with the dialog's changes in it.
struct Changed {
    bytes: Vec<u8>,
    /// The ids there of the data sources added in the dialog.
    sources: std::collections::BTreeMap<u32, u32>,
}

impl Dialog {
    /// The editor on the row `at`, or on a new one.
    fn edit(&mut self, at: Option<usize>, r: &Row) {
        let sources = self.new_sources.len();
        self.edit = Some(Edit {
            sources,
            ..Edit::of(at, r)
        });
    }

    /// Drops the data sources added after the first `n`.
    fn drop_sources(&mut self, n: usize, external: &mut crate::external_ui::State) {
        for (id, ..) in self.new_sources.drain(n..) {
            self.sources.retain(|s| s.0 != id);
            self.lists_of.remove(&id);
            external.forget_asked(id);
        }
    }

    /// `d`'s file with the changes: the data sources added, the lists
    /// deleted, changed, then the new ones. `d` itself is not touched.
    fn written(&self, d: &crate::Doc) -> Result<Changed, String> {
        // APP-06 v1.1 §2.4: the sources added in the dialog first, in
        // catalog `20`; their lists then point at their ids.
        let mut sources = std::collections::BTreeMap::new();
        let mut bytes = d.file.bytes().to_vec();
        let (user, account) = crate::author_names(d);
        let who = fmstore::tables::Author {
            user: &user,
            account: &account,
        };
        for (tmp, name, line, _) in &self.new_sources {
            let lines = crate::sources_ui::path_lines(line);
            let lay = fmstore::update::Layout::default();
            let id = fmstore::occurrences::add_source(&mut bytes, name, &lines, who, lay)
                .map_err(|e| e.to_string())?;
            sources.insert(*tmp, id);
        }
        let file = d.file.replaced(bytes).map_err(|e| e.to_string())?;
        let mut ed = d.db.editor(&file).map_err(|e| e.to_string())?;
        for id in &self.deleted {
            ed.delete_value_list(*id).map_err(|e| e.to_string())?;
        }
        let mut rows: Vec<_> = self.rows.iter().filter(|r| r.changed).cloned().collect();
        for r in &mut rows {
            if let Source::External { source, .. } = &mut r.source
                && let Some(id) = sources.get(source)
            {
                *source = *id;
            }
        }
        // Together: two lists may swap their names.
        let changed: Vec<_> = rows
            .iter()
            .filter_map(|r| Some((r.id?, r.name.as_str(), &r.source)))
            .collect();
        ed.set_value_lists(&changed).map_err(|e| e.to_string())?;
        for r in rows.iter().filter(|r| r.id.is_none()) {
            ed.add_value_list(&r.name, &r.source)
                .map_err(|e| format!("{}: {e}", r.name))?;
        }
        let bytes = ed.finish().map_err(|e| e.to_string())?;
        Ok(Changed { bytes, sources })
    }

    fn changed(&self) -> bool {
        !self.deleted.is_empty()
            || !self.new_sources.is_empty()
            || self.rows.iter().any(|r| r.changed)
    }

    /// APP-06 v1.1 §2.4: a data source for the file at `path`, named after
    /// it (`W10.fmp12` → `W10`), its path line
    /// [`crate::sources_ui::path_line`].
    /// A source of that name already there is used instead. Its id.
    fn source_for(&mut self, path: &std::path::Path) -> u32 {
        let name = path
            .file_stem()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        if let Some(s) = self
            .sources
            .iter()
            .find(|s| s.1.eq_ignore_ascii_case(&name))
        {
            return s.0;
        }
        let line = crate::sources_ui::path_line(path, self.dir.as_deref());
        let id = NEW_SOURCE - self.new_sources.len() as u32;
        self.new_sources
            .push((id, name.clone(), line, path.to_path_buf()));
        self.sources.push((id, name));
        id
    }

    /// Row indexes in the *Afficher par* order.
    fn order(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.rows.len()).collect();
        match self.view {
            View::Name => v.sort_by_key(|&i| self.rows[i].name.to_lowercase()),
            View::Source => v.sort_by_key(|&i| matches!(self.rows[i].source, Source::Field { .. })),
            View::Creation | View::Custom => {}
        }
        v
    }
}

/// The file popup's « Ajouter source de données FileMaker… ».
const ADD_FILEMAKER: u32 = u32::MAX;
/// The ids of sources added in the dialog, downwards from here.
const NEW_SOURCE: u32 = u32::MAX - 1;

/// « Ouvrir fichier » on `dir` for a FileMaker file; `None` on Cancel. The
/// tests answer with [`OPEN_FILE`] instead of the OS dialog.
pub(crate) fn open_file(dir: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    #[cfg(test)]
    {
        let _ = dir;
        OPEN_FILE.with(|p| p.borrow_mut().take())
    }
    #[cfg(all(not(test), not(target_arch = "wasm32")))]
    {
        let mut d = rfd::FileDialog::new()
            .set_title(t("Open File"))
            .add_filter("FileMaker", &["fmp12"]);
        if let Some(dir) = dir {
            d = d.set_directory(dir);
        }
        d.pick_file()
    }
    // ponytail: the browser build has no synchronous file dialog.
    #[cfg(all(not(test), target_arch = "wasm32"))]
    {
        let _ = dir;
        None
    }
}

#[cfg(test)]
thread_local! {
    /// The tests' answer to the next « Ouvrir fichier » (`None`: Cancel).
    pub(crate) static OPEN_FILE: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// The dialog is open (SCR-25 §2.9: a script waits on it).
pub(crate) fn is_open(ctx: &egui::Context) -> bool {
    ctx.data(|m| m.get_temp::<Dialog>(dialog_id()).is_some())
}

pub(crate) fn dialog_id() -> egui::Id {
    egui::Id::NULL.with("manage_value_lists")
}

/// `base`, or `base 2`, `base 3`… when a row has it.
fn free_name(rows: &[Row], base: &str) -> String {
    let taken = |n: &str| rows.iter().any(|r| r.name.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// APP-06 v1.2 §2.5: `vl Copie`, then `vl Copie2` (no space).
fn copy_name(rows: &[Row], base: &str) -> String {
    let taken = |n: &str| rows.iter().any(|r| r.name.eq_ignore_ascii_case(n));
    std::iter::once(base.to_string())
        .chain((2..).map(|i| format!("{base}{i}")))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// `“b”, “a”` (`“”` for none), or `Rubriques : “T::a” et “T::b”`.
fn values_text(db: &engine::Database, s: &Source) -> String {
    match s {
        Source::Custom(v) => v
            .split('\r')
            .map(|x| format!("“{x}”"))
            .collect::<Vec<_>>()
            .join(", "),
        Source::Field {
            second,
            related_from,
            ..
        } => {
            let head = if second.is_some() {
                t("Fields:")
            } else {
                t("Field:")
            };
            let only = match related_from {
                Some(_) => t(" (related values only)"),
                None => "",
            };
            format!("{head} {}{only}", fields_text(db, s))
        }
        Source::External { .. } | Source::Unknown(_) => String::new(),
    }
}

/// The fields of a field list in quotes: `“T::a” et “T::b”`.
fn fields_text(db: &engine::Database, s: &Source) -> String {
    let field = |to: u32, f: u32| {
        let o = db.occurrences.iter().find(|o| o.id == to);
        let n = db.table_of(to).and_then(|t| t.field(f));
        format!(
            "“{}::{}”",
            o.map_or("?", |o| o.name.as_str()),
            n.map_or("?", |n| n.name.as_str())
        )
    };
    match s {
        Source::Field {
            to,
            field: f,
            second,
            ..
        } => match second {
            Some((t2, f2)) => format!("{} {} {}", field(*to, *f), t("and"), field(*t2, *f2)),
            None => field(*to, *f),
        },
        _ => String::new(),
    }
}

impl App {
    /// Opens Manage Value Lists for the open file.
    pub(crate) fn open_value_lists(&mut self, ctx: &egui::Context) {
        if self.remote_refuses(t("Value Lists")) {
            return;
        }
        let Some(d) = self.doc.as_ref() else { return };
        let rows: Vec<Row> =
            d.db.value_lists
                .iter()
                .map(|v| Row {
                    id: Some(v.id),
                    name: v.name.clone(),
                    source: v.source.clone(),
                    changed: false,
                })
                .collect();
        let active_to = d
            .layouts
            .get(self.layout)
            .map_or(0, |l| (l.table_occurrence & 0xFFF) as u32);
        let sources = fmstore::occurrences::read_sources(d.file.bytes())
            .unwrap_or_default()
            .into_values()
            .map(|s| (s.id, s.name))
            .collect();
        let dlg = Dialog {
            rows,
            active_to,
            sources,
            dir: d
                .path
                .as_deref()
                .and_then(std::path::Path::parent)
                .map(Into::into),
            ..Default::default()
        };
        ctx.data_mut(|m| m.insert_temp(dialog_id(), dlg));
    }

    /// Shows Manage Value Lists (and its dialogs) while it is open.
    pub(crate) fn value_lists_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = ctx.data(|m| m.get_temp::<Dialog>(dialog_id())) else {
            return;
        };
        let Some(d) = self.doc.as_ref() else {
            ctx.data_mut(|m| m.remove::<Dialog>(dialog_id()));
            return;
        };
        // Opened from a list of tables: this dialog waits under it, then
        // sees the data sources made there.
        if self.manage_db.is_some() {
            return;
        }
        if std::mem::take(&mut dlg.manage) {
            let all = fmstore::occurrences::read_sources(d.file.bytes()).unwrap_or_default();
            let new = &dlg.new_sources;
            dlg.sources.retain(|s| new.iter().any(|n| n.0 == s.0));
            let all = all.into_values().map(|s| (s.id, s.name));
            dlg.sources.splice(0..0, all);
        }
        let can_manage = self.may_do(&crate::menus::Act::ManageDatabase);
        let external = &mut self.external;
        let db = &d.db;
        let title = format!("{} \"{}\"", t("Manage Value Lists for"), d.name);
        let (mut close, mut keys) = (None, (false, None));
        // VIS-05: 650 × 300 px; buttons 72 × 22.
        let shut = wpf::dialog(ctx, "manage_value_lists", &title, [650.0, 300.0], |ui| {
            use wpf::{INK, ROW_INK, at};
            keys = crate::fmclip::keys(ui.ctx());
            let o = wpf::origin(ui);
            let intro = t(
                "Value lists provide predefined values for entering, validating and organizing data. You can show them as checkboxes, drop-down lists and more.",
            );
            let r = at(o, [11.0, 41.0, 598.0, 30.0]);
            wpf::para(ui, r, intro);
            // v2 sheets (VIS-104m) measure the count's and the list's own
            // boxes, and name the drop-down after its caption.
            let count = format!("{} {}", dlg.rows.len(), t("item(s)"));
            chrome::region(ui, at(o, [11.0, 81.0, 150.0, 21.0]), &count);
            wpf::text(ui, o, 11.0, 84.0, &count, INK);
            wpf::text_right(ui, o, 509.0, 84.0, t("View by:"));
            chrome::region(ui, at(o, [514.0, 81.0, 127.0, 21.0]), t("View by:"));
            chrome::region(ui, at(o, [11.0, 107.0, 630.0, 180.0]), t("Value Lists"));
            let views = [
                (View::Creation, t("creation order")),
                (View::Name, t("value list name")),
                (View::Source, t("source")),
                (View::Custom, t("custom order")),
            ];
            let cur = views.iter().find(|v| v.0 == dlg.view).map_or("", |v| v.1);
            let items: Vec<_> = views.iter().map(|&(v, n)| (v, n, v == dlg.view)).collect();
            let r = at(o, [514.0, 81.0, 127.0, 21.0]);
            if let Some(v) = wpf::combo(ui, r, "vl_view", cur, true, &items) {
                dlg.view = v;
            }
            wpf::list_box(
                ui,
                at(o, [11.0, 107.0, 630.0, 180.0]),
                chrome::rgb(0xB7D9ED),
            );
            chrome::region(ui, at(o, [15.0, 109.0, 622.0, 20.0]), "en-tête de colonnes");
            for (x, w, title) in [
                (15.0, 195.0, t("Value List Name")),
                (210.0, 120.0, t("Source")),
                (330.0, 305.0, t("Values")),
            ] {
                wpf::header_cell(ui, at(o, [x, 109.0, w, 20.0]), &format!("colonne {title}"));
                wpf::text(ui, o, x + 2.0, 111.0, title, INK);
            }
            let mut rows =
                ui.new_child(egui::UiBuilder::new().max_rect(at(o, [13.0, 129.0, 626.0, 156.0])));
            egui::ScrollArea::vertical()
                .id_salt("vl_rows")
                .auto_shrink(false)
                .show(&mut rows, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    for i in dlg.order() {
                        let (r, _) =
                            ui.allocate_exact_size(egui::vec2(626.0, 21.0), egui::Sense::hover());
                        let r = r.with_max_y(r.bottom() - 1.0);
                        let o = r.min - egui::vec2(13.0, 129.0);
                        if dlg.selected == Some(i) {
                            ui.painter().rect_filled(r, 0.0, chrome::rgb(0xCCE8FF));
                        }
                        let row = &dlg.rows[i];
                        let source = match row.source {
                            Source::Field { .. } => t("Field"),
                            Source::External { .. } => t("Other File"),
                            _ => t("Custom Values"),
                        };
                        // APP-06 v1.1 §2.4: `Liste : “vl”, fichier : “W10”`.
                        let values = match row.source {
                            Source::External { source, list } => {
                                let name = |v: Option<&Vec<(u32, String)>>, id| {
                                    v.and_then(|v| v.iter().find(|x| x.0 == id))
                                        .map_or(t("<unknown>"), |x| x.1.as_str())
                                        .to_string()
                                };
                                format!(
                                    "{} “{}”, {} “{}”",
                                    t("List:"),
                                    name(dlg.lists_of.get(&source), list),
                                    t("file:"),
                                    name(Some(&dlg.sources), source)
                                )
                            }
                            _ => values_text(db, &row.source),
                        };
                        let mut hits = vec![wpf::row(ui, r, i)];
                        // Named as WPF names it: the handle, then the cells.
                        let all = format!("{} {} {source} {values}", t("Reorder"), row.name);
                        hits[0].widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::accesskit::Role::ListItem,
                                true,
                                all.trim_end(),
                            )
                        });
                        wpf::handle(ui, at(o, [17.0, 131.0, 16.0, 16.0]), INK);
                        let w = wpf::width(ui, &row.name).min(171.0);
                        let r = at(o, [35.0, 131.0, w, 15.0]);
                        hits.push(wpf::text_in(ui, r, &row.name, &row.name, ROW_INK));
                        let w = wpf::width(ui, source).min(104.0);
                        hits.push(wpf::text_in(
                            ui,
                            at(o, [218.0, 131.0, w, 15.0]),
                            source,
                            source,
                            ROW_INK,
                        ));
                        if !values.is_empty() {
                            let w = wpf::width(ui, &values).min(295.0);
                            hits.push(wpf::text_in(
                                ui,
                                at(o, [338.0, 131.0, w, 15.0]),
                                &values,
                                &values,
                                ROW_INK,
                            ));
                        }
                        if hits.iter().any(|h| h.clicked()) {
                            dlg.selected = Some(i);
                        }
                        if hits.iter().any(|h| h.double_clicked()) {
                            let row = row.clone();
                            dlg.edit(Some(i), &row);
                        }
                    }
                });
            let sel = dlg.selected.filter(|i| *i < dlg.rows.len());
            let b = |x: f32| at(o, [x, 297.0, 72.0, 22.0]);
            if wpf::button(ui, b(11.0), t("New…"), true, true).clicked() {
                let r = Row {
                    id: None,
                    name: free_name(&dlg.rows, t("New Value List")),
                    source: Source::Custom(String::new()),
                    changed: true,
                };
                dlg.edit(None, &r);
            }
            if wpf::button(ui, b(88.0), t("Edit…"), sel.is_some(), false).clicked()
                && let Some(i) = sel
            {
                let row = dlg.rows[i].clone();
                dlg.edit(Some(i), &row);
            }
            if wpf::button(ui, b(164.0), t("Duplicate"), sel.is_some(), false).clicked()
                && let Some(i) = sel
            {
                let mut r = dlg.rows[i].clone();
                r.name = copy_name(&dlg.rows, &format!("{} {}", r.name, t("Copy")));
                r.id = None;
                r.changed = true;
                dlg.rows.push(r);
                dlg.selected = Some(dlg.rows.len() - 1);
            }
            // 🔸 a list in use is deleted without a question too.
            if wpf::button(ui, b(241.0), t("Delete"), sel.is_some(), false).clicked()
                && let Some(i) = sel
            {
                let r = dlg.rows.remove(i);
                dlg.deleted.extend(r.id);
                dlg.selected = (!dlg.rows.is_empty()).then(|| i.min(dlg.rows.len() - 1));
            }
            if let Some(e) = &dlg.error {
                ui.painter().text(
                    at(o, [320.0, 308.0, 0.0, 0.0]).min,
                    egui::Align2::LEFT_CENTER,
                    e,
                    chrome::font(wpf::PX),
                    egui::Color32::RED,
                );
            }
            if wpf::button(ui, b(492.0), t("OK"), true, false).clicked() {
                close = Some(true);
            }
            if wpf::button(ui, b(569.0), t("Cancel"), true, false).clicked() {
                if dlg.changed() {
                    dlg.discard = true;
                } else {
                    close = Some(false);
                }
            }
            // The other files' lists, read once per data source: the
            // one being chosen, those of the rows.
            let wanted: Vec<u32> = dlg
                .rows
                .iter()
                .filter_map(|r| match r.source {
                    Source::External { source, .. } => Some(source),
                    _ => None,
                })
                .chain(dlg.edit.as_ref().and_then(|e| e.other).map(|o| o.0))
                .filter(|s| *s != 0 && !dlg.lists_of.contains_key(s))
                .collect();
            for src in wanted {
                let dir = d.path.as_deref().and_then(std::path::Path::parent);
                let file = match dlg.new_sources.iter().find(|n| n.0 == src) {
                    Some(n) => external.lists_file(src, &n.3),
                    None => crate::sources_ui::source_file(external, d.file.bytes(), dir, src),
                };
                // Protected: read once the user has answered.
                if external.asking(src) {
                    continue;
                }
                let lists = file
                    .and_then(|r| fmp12::valuelists::value_lists(&r.file).ok())
                    .unwrap_or_default();
                let lists = lists.into_iter().map(|l| (l.id, l.name)).collect();
                dlg.lists_of.insert(src, lists);
            }
            if let Some(e) = dlg.edit.as_mut()
                && let Some((src, _)) = e.other.filter(|o| o.0 != 0)
                && e.other_lists.as_ref().is_none_or(|(s, _)| *s != src)
                && let Some(l) = dlg.lists_of.get(&src)
            {
                e.other_lists = Some((src, l.clone()));
            }
            if dlg.edit.is_some() {
                editor(ui.ctx(), db, &mut dlg, external, can_manage);
            }
            if dlg.discard {
                discard(ui.ctx(), &mut dlg, &mut close);
            }
        });
        if shut {
            close = Some(false);
        }
        fn discard(ctx: &egui::Context, dlg: &mut Dialog, close: &mut Option<bool>) {
            egui::Modal::new(dialog_id().with("discard")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(t(
                    "Are you sure you want to discard all changes made in this window?",
                ));
                ui.horizontal(|ui| {
                    if ui.button(t("Delete")).clicked() {
                        *close = Some(false);
                    }
                    if ui.button(t("Cancel")).clicked() {
                        dlg.discard = false;
                    }
                });
            });
        }
        if dlg.edit.is_none() && !dlg.discard && close.is_none() {
            self.value_list_clipboard(ctx, &mut dlg, keys);
        }
        let done = match close {
            Some(false) => {
                dlg.drop_sources(0, &mut self.external);
                true
            }
            Some(true) => match self.apply_value_lists(&dlg) {
                Ok(()) => true,
                Err(e) => {
                    dlg.error = Some(e);
                    false
                }
            },
            None => false,
        };
        ctx.data_mut(|m| {
            if done {
                m.remove::<Dialog>(dialog_id());
            } else {
                m.insert_temp(dialog_id(), dlg.clone());
            }
        });
        if !done && dlg.manage {
            self.open_manage_database();
        }
    }

    /// Ctrl+C copies the selected list as the dialog has it (IO-08 C7);
    /// Ctrl+V adds the lists on the clipboard to the dialog, a taken name
    /// with « 2 »: the file gets them on OK, as the other changes.
    fn value_list_clipboard(
        &self,
        ctx: &egui::Context,
        dlg: &mut Dialog,
        (copied, pasted): (bool, Option<Option<String>>),
    ) {
        let Some(d) = self.doc.as_ref() else { return };
        let row = dlg.selected.and_then(|i| dlg.rows.get(i)).cloned();
        if copied && let Some(row) = row {
            let copy = || {
                let (file, id) = match row.id.filter(|_| !row.changed) {
                    Some(id) => (None, id),
                    None => {
                        let bytes = dlg.written(d)?.bytes;
                        let file = d.file.replaced(bytes).map_err(|e| e.to_string())?;
                        let lists =
                            fmp12::valuelists::value_lists(&file).map_err(|e| e.to_string())?;
                        let id = lists.iter().find(|l| l.name == row.name).map(|l| l.id);
                        (Some(file), id.ok_or("value list")?)
                    }
                };
                let sel = fmstore::clipboard::Selection::ValueLists(&[id]);
                let file = file.as_ref().unwrap_or(&d.file);
                crate::fmclip::copy(Some(ctx), file, sel, d.db.active_locale())
            };
            if let Err(e) = copy() {
                dlg.error = Some(e);
            }
        }
        let Some(xml) = pasted.and_then(|t| crate::fmclip::snippet(t.as_deref())) else {
            return;
        };
        let paste = || {
            let Changed { mut bytes, sources } = dlg.written(d)?;
            let to = fmstore::clipboard::Target::File;
            let p = crate::fmclip::paste(&mut bytes, &xml, to, &d.db)?;
            let file = d.file.replaced(bytes).map_err(|e| e.to_string())?;
            let all = fmp12::valuelists::value_lists(&file).map_err(|e| e.to_string())?;
            let made = |id| p.created.iter().any(|c| c.0 == "ValueList" && c.1 == id);
            let mut rows: Vec<Row> = (all.into_iter().filter(|l| made(l.id)))
                .map(|l| Row {
                    id: None,
                    name: l.name,
                    source: l.source,
                    changed: true,
                })
                .collect();
            // A source of the dialog's keeps the id it has here.
            for r in &mut rows {
                if let Source::External { source, .. } = &mut r.source
                    && let Some((tmp, _)) = sources.iter().find(|(_, id)| *id == source)
                {
                    *source = *tmp;
                }
            }
            Ok::<_, String>((rows, p.skipped))
        };
        match paste() {
            Ok((rows, skipped)) => {
                dlg.error = crate::fmclip::left_out(&skipped);
                if !rows.is_empty() {
                    dlg.rows.extend(rows);
                    dlg.selected = Some(dlg.rows.len() - 1);
                }
            }
            Err(e) => dlg.error = Some(e),
        }
    }

    /// Writes the dialog's changes in one schema edit ([`Dialog::written`]);
    /// nothing is written when one fails.
    fn apply_value_lists(&mut self, dlg: &Dialog) -> Result<(), String> {
        let Some(d) = self.doc.as_mut().filter(|_| dlg.changed()) else {
            return Ok(());
        };
        crate::design::write_layouts(d)?;
        let Changed { bytes, sources } = dlg.written(d)?;
        d.db.reload_schema(&mut d.file, bytes)
            .map_err(|e| e.to_string())?;
        for (tmp, _, line, _) in &dlg.new_sources {
            let Some(&id) = sources.get(tmp) else {
                continue;
            };
            self.external.answered_as(*tmp, id);
            if let Some(e) = self.engine.as_mut() {
                let lines = crate::sources_ui::path_lines(line);
                e.more.sources.insert(id, lines);
            }
        }
        self.dirty = true;
        self.refresh_external_lists();
        Ok(())
    }
}

/// *Modifier la liste*, and *Rubriques pour la liste de valeurs* over it.
fn editor(
    ctx: &egui::Context,
    db: &engine::Database,
    dlg: &mut Dialog,
    external: &mut crate::external_ui::State,
    can_manage: bool,
) {
    use wpf::{INK, at};
    let active_to = dlg.active_to;
    let rows = dlg.rows.clone();
    let sources = dlg.sources.clone();
    let dir = dlg.dir.clone();
    let Some(e) = dlg.edit.as_mut() else { return };
    let mut close = None;
    let mut add = false;
    // VIS-14: a 463 × 349 px client area.
    let title = t("Edit Value List");
    let shut = wpf::dialog(ctx, "edit_value_list", title, [463.0, 349.0], |ui| {
        let o = wpf::origin(ui);
        let grey = chrome::rgb(0x6D6D6D);
        wpf::text_right(ui, o, 111.0, 46.0, t("Value List Name:"));
        // The name selected on open, focus there.
        ui.visuals_mut().selection.bg_fill = chrome::rgb(0x99C9EF);
        ui.visuals_mut().selection.stroke.color = INK;
        let name_r = at(o, [116.0, 42.0, 337.0, 22.0]);
        let name = wpf::text_box(ui, name_r, &mut e.name, t("Value List Name:"), true);
        // (Until the focus holds: the dialog is not on top in its first frame.)
        if !e.named {
            e.named = name.has_focus();
            name.request_focus();
            let mut st = egui::TextEdit::load_state(ui.ctx(), name.id).unwrap_or_default();
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(e.name.chars().count()),
            );
            st.cursor.set_char_range(Some(all));
            st.store(ui.ctx(), name.id);
        }
        // The group box itself, as v2 sheets measure it (VIS-104).
        chrome::region(ui, at(o, [11.0, 74.0, 442.0, 266.0]), t("Values"));
        wpf::group(ui, o, [11.0, 74.0, 442.0, 266.0], t("Values"), wpf::BG);
        let by_field = !e.custom && e.other.is_none();
        let r = at(o, [20.0, 94.0, 140.0, 16.0]);
        if wpf::radio_in(ui, r, t("Use values from field:"), by_field, true) && !by_field {
            e.choosing = Some(e.fields.clone());
            e.custom = false;
            e.other = None;
        }
        let r = at(o, [218.0, 90.0, 99.0, 22.0]);
        if wpf::button(ui, r, t("Specify Fields…"), by_field, false).clicked() {
            e.choosing = Some(e.fields.clone());
        }
        let shown = match e.fields.source() {
            Some(s) => fields_text(db, &s),
            None => format!("“{}”", t("<Undefined>")),
        };
        let ink = if by_field { INK } else { grey };
        wpf::text_in(ui, at(o, [40.0, 115.0, 402.0, 16.0]), &shown, &shown, ink);
        // SCH-06 §2.2 type `02`: a FileMaker data source, then a list of
        // its file.
        let other = t("Use value list from another file:");
        let on = !e.custom && e.other.is_some();
        if wpf::radio_in(ui, at(o, [20.0, 138.0, 198.0, 16.0]), other, on, true) && !on {
            e.custom = false;
            e.other = Some((0, 0));
        }
        let (src, list) = e.other.unwrap_or_default();
        let unknown = t("<unknown>");
        let named = |items: &[(u32, String)], id: u32| {
            items
                .iter()
                .find(|x| x.0 == id)
                .map_or(unknown.to_string(), |x| x.1.clone())
        };
        let mut items: Vec<_> = sources
            .iter()
            .map(|(id, n)| (*id, n.as_str(), *id == src))
            .collect();
        // APP-06 v1.1 §2.4 (V10): the add item; ODBC and *Gérer les
        // sources de données…* are left out (what they open is not given).
        items.push((ADD_FILEMAKER, t("Add FileMaker Data Source…"), false));
        let r = at(o, [218.0, 135.0, 224.0, 21.0]);
        let shown = named(&sources, src);
        // The drop-downs' text parts (VIS-104), each under its list.
        let _ = ui.push_id("vl_file_text", |ui| {
            chrome::region(ui, at(o, [221.0, 138.0, 201.0, 15.0]), &shown);
        });
        match wpf::combo_look(ui, r, "vl_file", &shown, on, &items, true) {
            Some(ADD_FILEMAKER) => add = true,
            Some(p) if p != src => e.other = Some((p, 0)),
            _ => {}
        }
        let lists = e
            .other_lists
            .as_ref()
            .filter(|(s, _)| *s == src && src != 0)
            .map_or(&[][..], |(_, l)| &l[..]);
        let items: Vec<_> = lists
            .iter()
            .map(|(id, n)| (*id, n.as_str(), *id == list))
            .collect();
        let r = at(o, [218.0, 161.0, 224.0, 21.0]);
        let shown = named(lists, list);
        chrome::region(ui, r, t("Value List:"));
        let _ = ui.push_id("vl_other_text", |ui| {
            chrome::region(ui, at(o, [221.0, 164.0, 201.0, 15.0]), &shown);
        });
        let pick = wpf::combo_look(ui, r, "vl_other", &shown, on && src != 0, &items, true);
        if let Some(p) = pick {
            e.other = Some((src, p));
        }
        let s = t("Value List:");
        let ink = if on { INK } else { grey };
        wpf::text(ui, o, 211.0 - wpf::width(ui, s), 165.0, s, ink);
        let r = at(o, [20.0, 190.0, 200.0, 16.0]);
        if wpf::radio_in(ui, r, t("Use custom values"), e.custom, true) {
            e.custom = true;
            e.other = None;
        }
        let r = at(o, [38.0, 210.0, 246.0, 115.0]);
        let values = wpf::text_box(ui, r, &mut e.values, t("Custom Values"), e.custom);
        // Its scroll bar, greyed while the values fit: the box has its own
        // when they do not.
        let fit = values.rect.height() <= r.height() + 0.5;
        let bar = at(o, [266.0, 211.0, 17.0, 113.0]);
        if fit {
            ui.painter().rect_filled(bar, 0.0, wpf::BG);
        }
        let arrows = [(bar.top() + 8.0, -1.0), (bar.bottom() - 8.0, 1.0)];
        for (y, d) in arrows.into_iter().filter(|_| fit) {
            let c = egui::pos2(bar.center().x, y);
            let s = egui::Stroke::new(1.0, chrome::rgb(0xBFBFBF));
            ui.painter().line_segment(
                [c + egui::vec2(-3.5, -1.5 * d), c + egui::vec2(0.0, 1.5 * d)],
                s,
            );
            ui.painter().line_segment(
                [c + egui::vec2(0.0, 1.5 * d), c + egui::vec2(3.5, -1.5 * d)],
                s,
            );
        }
        let (a, b) = (
            t("Enter a return after each value."),
            t("Enter a dash \"-\" to create a divider in the list."),
        );
        let r = at(o, [296.0, 200.0, 146.0, 124.0]);
        wpf::para_named(ui, r, &format!("{a} / {b}"), &format!("{a}\n\n{b}"));
        // Once a file is chosen, a list of it is needed (APP-06 §2.4; with
        // no file, §2.2, the list keeps its custom values).
        let ready = e.custom || e.other.is_none_or(|(s, l)| s == 0 || l != 0);
        if wpf::button(ui, at(o, [298.0, 346.0, 75.0, 22.0]), t("OK"), ready, true).clicked() {
            close = Some(true);
        }
        if wpf::button(
            ui,
            at(o, [379.0, 346.0, 75.0, 22.0]),
            t("Cancel"),
            true,
            false,
        )
        .clicked()
        {
            close = Some(false);
        }
    });
    if shut {
        close = Some(false);
    }
    if e.choosing.is_some() {
        dlg.manage |= fields_dialog(ctx, db, e, active_to, can_manage);
    }
    // V11–V12: « Ouvrir fichier »; the file chosen is the source at once,
    // its list `<inconnu>`.
    if add && let Some(path) = open_file(dir.as_deref()) {
        let id = dlg.source_for(&path);
        if let Some(e) = dlg.edit.as_mut() {
            e.other = Some((id, 0));
        }
    }
    let Some(e) = dlg.edit.as_mut() else { return };
    if let Some(msg) = &e.alert {
        let mut ok = false;
        egui::Modal::new(dialog_id().with("alert")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(msg);
            ok = ui.button(t("OK")).clicked();
        });
        if ok {
            e.alert = None;
        }
    }
    match close {
        Some(true) => {
            let name = e.name.clone();
            let taken = rows
                .iter()
                .enumerate()
                .any(|(i, r)| Some(i) != e.at && r.name.to_lowercase() == name.to_lowercase());
            if name.is_empty() || name.chars().count() > 100 {
                let text =
                    t("You must specify a name of no more than 100 characters for this item.");
                e.alert = Some(text.into());
                return;
            }
            if taken {
                let text = t("This name is already in use. Please specify a unique name.");
                e.alert = Some(text.into());
                return;
            }
            let was = e.at.and_then(|i| rows.get(i));
            // What was not touched stays as the file has it, whatever this
            // dialog can show of it.
            let source = match was {
                Some(r) if Edit::of(e.at, r).source() == e.source() => r.source.clone(),
                _ => e.source(),
            };
            let row = Row {
                id: was.and_then(|r| r.id),
                changed: was.is_none_or(|r| r.changed || r.name != name || r.source != source),
                name,
                source,
            };
            let at = e.at.filter(|i| *i < dlg.rows.len());
            dlg.edit = None;
            match at {
                Some(i) => dlg.rows[i] = row,
                None => {
                    dlg.rows.push(row);
                    dlg.selected = Some(dlg.rows.len() - 1);
                }
            }
        }
        Some(false) => {
            let n = e.sources;
            dlg.edit = None;
            dlg.drop_sources(n, external);
        }
        None => {}
    }
}

/// Why `f` cannot start its related values where it says; `None` when it
/// can.
// SCH-06 v1.5 §2.3.2: none may be chosen (`<unknown>`), one that is not
// related may not.
fn bad_start(db: &engine::Database, f: &Fields) -> Option<String> {
    let start = f.related_from.filter(|o| *o != 0)?;
    let name = |to: u32| {
        let o = db.occurrences.iter().find(|o| o.id == to);
        o.map(|o| o.name.clone())
    };
    let (Some(from), Some(to)) = (name(start), name(f.to)) else {
        return None;
    };
    if db.is_related(start, f.to) {
        return None;
    }
    Some(if i18n::french() {
        format!(
            "La table “{from}” n'est pas liée à “{to}”, la table de la première rubrique. Choisissez une table liée."
        )
    } else {
        format!(
            "The table “{from}” is not related to “{to}”, the table of the first field. Choose a related table."
        )
    })
}

/// *Rubriques pour la liste de valeurs*: OK keeps the fields; Cancel
/// goes back to what was chosen before (custom values when no field was).
/// Drawn as measured (VIS-42). True when Manage Database… was chosen.
fn fields_dialog(
    ctx: &egui::Context,
    db: &engine::Database,
    e: &mut Edit,
    active_to: u32,
    can_manage: bool,
) -> bool {
    use wpf::{INK, at};
    let name_of = |to: u32| {
        db.occurrences
            .iter()
            .find(|o| o.id == to)
            .map_or(t("<unknown>").to_string(), |o| o.name.clone())
    };
    let occurrences: Vec<(u32, String)> = db
        .occurrences
        .iter()
        .map(|o| (o.id, o.name.clone()))
        .collect();
    let manage = std::cell::Cell::new(false);
    // A table drop-down (the editable look) over `r`, Manage Database… last
    // (APP-06 §2.3); true when changed.
    let occurrence = |ui: &mut egui::Ui, r: egui::Rect, salt: &str, to: &mut u32, on: bool| {
        let mut picked = None;
        wpf::combo_menu(ui, r, salt, &name_of(*to), on, true, |ui| {
            for (id, n) in &occurrences {
                if ui.selectable_label(*id == *to, n).clicked() {
                    picked = Some(*id);
                }
            }
            ui.separator();
            let b = egui::Button::selectable(false, i18n::tr("Manage Database…"));
            if ui.add_enabled(can_manage, b).clicked() {
                manage.set(true);
            }
        });
        if let Some(p) = picked.filter(|p| p != to) {
            *to = p;
            return true;
        }
        false
    };
    // A field list over `r`: rows 20 px, names 12 px in.
    let fields =
        |ui: &mut egui::Ui, r: egui::Rect, line: u32, salt: &str, to: u32, f: &mut Option<u32>| {
            wpf::list_box(ui, r, chrome::rgb(line));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(1.0)));
            egui::ScrollArea::vertical()
                .id_salt(salt)
                .auto_shrink(false)
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    ui.add_space(1.0);
                    for x in db.table_of(to).map_or(&[][..], |t| &t.fields[..]) {
                        let size = egui::vec2(r.width() - 2.0, 20.0);
                        let (rr, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        if *f == Some(x.id) {
                            ui.painter().rect_filled(rr, 0.0, chrome::rgb(0xCCE8FF));
                        }
                        let tr = egui::Rect::from_min_size(
                            rr.min + egui::vec2(11.0, 2.0),
                            egui::vec2(r.width() - 30.0, 15.0),
                        );
                        let hits = [
                            wpf::row(ui, rr, (salt, x.id)),
                            wpf::cell(ui, tr, r.width() - 30.0, &x.name, wpf::ROW_INK),
                        ];
                        if hits.iter().any(|h| h.clicked()) {
                            *f = Some(x.id);
                        }
                    }
                });
        };
    let mut close = None;
    let list = e.name.clone();
    let Some(f) = e.choosing.as_mut() else {
        return false;
    };
    let title = format!("{} \"{list}\"", t("Specify Fields for Value List"));
    // VIS-42: a 560 × 492 px client area.
    let shut = wpf::dialog(ctx, "vl_fields", &title, [560.0, 492.0], |ui| {
        let o = wpf::origin(ui);
        let intro = [
            t("Select the field containing the values to use. Show values from the first field,"),
            t(
                "the second field, or both (for example, ItemID ItemDescription). Only values from the",
            ),
            t("first field will be stored and applied."),
        ];
        let r = at(o, [11.0, 41.0, 526.0, 45.0]);
        wpf::para_lines(ui, r, &intro.join(" "), &intro.join("\n"));
        wpf::text(ui, o, 11.0, 101.0, t("Use values from first field"), INK);
        let first = f.field.is_some();
        let mut two = f.second.is_some();
        let r = at(o, [296.0, 101.0, 255.0, 15.0]);
        let label = t("Also display values from second field");
        if wpf::check_in(ui, r, label, true, &mut two, first).clicked() {
            f.second = two.then_some((f.to, None));
        }
        if occurrence(
            ui,
            at(o, [11.0, 126.0, 270.0, 21.0]),
            "vl_to",
            &mut f.to,
            true,
        ) {
            f.field = None;
        }
        fields(
            ui,
            at(o, [11.0, 161.0, 270.0, 182.0]),
            0xC7E2F1,
            "vl_fields",
            f.to,
            &mut f.field,
        );
        let r = at(o, [295.0, 126.0, 256.0, 21.0]);
        let r2 = at(o, [295.0, 161.0, 256.0, 182.0]);
        match f.second.as_mut() {
            Some((to, sf)) => {
                if occurrence(ui, r, "vl_to2", to, true) {
                    *sf = None;
                }
                fields(ui, r2, 0x828790, "vl_fields2", *to, sf);
            }
            None => {
                let mut none = 0;
                occurrence(ui, r, "vl_to2", &mut none, false);
                wpf::region(ui, r, t("Second field's table list"));
                wpf::list_box(ui, r2, chrome::rgb(0x828790));
            }
        }
        let mut related = f.related_from.is_some();
        let r = at(o, [11.0, 347.0, 148.0, 21.0]);
        if wpf::radio_in(ui, r, t("Include all values"), !related, first) {
            related = false;
        }
        let r = at(o, [11.0, 372.0, 268.0, 21.0]);
        let label = t("Include only related values starting from:");
        if wpf::radio_in(ui, r, label, related, first) {
            related = true;
        }
        // `<unknown>` until one is chosen (APP-06 §2.3).
        let from = f.related_from.unwrap_or(0);
        // The first field's table, whatever the layout (SCH-06 §2.3.2): it
        // cannot start its own related values.
        let own = if f.to != 0 { f.to } else { active_to };
        let cur = format!("{} (“{}”)", t("Current Table"), name_of(own));
        let shown = match from {
            0 => t("<unknown>").to_string(),
            to if to == own => cur.clone(),
            to => name_of(to),
        };
        // The current table, then the related and the unrelated ones under
        // their greyed headings.
        let (rel, unrel): (Vec<_>, Vec<_>) = db
            .occurrences
            .iter()
            .filter(|x| x.id != own)
            .partition(|x| db.is_related(own, x.id));
        let r = at(o, [293.0, 372.0, 258.0, 21.0]);
        let mut pick = None;
        wpf::combo_menu(ui, r, "vl_from", &shown, related, true, |ui| {
            let head = |ui: &mut egui::Ui, s: &str| {
                ui.add_enabled(false, egui::Button::selectable(false, s));
            };
            head(ui, &cur);
            for (h, list, on) in [
                (t("Related Tables"), &rel, true),
                (t("Unrelated Tables"), &unrel, false),
            ] {
                ui.separator();
                head(ui, h);
                if list.is_empty() {
                    head(ui, t("<None>"));
                }
                for x in list {
                    let item = egui::Button::selectable(x.id == from, &x.name);
                    if ui.add_enabled(on, item).clicked() {
                        pick = Some(x.id);
                    }
                }
            }
        });
        if !related {
            wpf::region(ui, r, t("Related table list"));
        }
        f.related_from = related.then_some(pick.unwrap_or(from));
        let two = f.second.is_some();
        let r = at(o, [11.0, 406.0, 216.0, 15.0]);
        let label = t("Show values only from second field");
        let only = wpf::check_in(ui, r, label, true, &mut f.second_only, two);
        // FileMaker sorts by the field it shows, unless told otherwise after.
        f.sort_by_second |= only.clicked() && f.second_only;
        wpf::text(ui, o, 11.0, 429.0, t("Sort values using:"), INK);
        // Showing only the second field leaves no choice (SCH-06 §2.2).
        let free = !(two && f.second_only);
        let r = at(o, [166.0, 428.0, 114.0, 16.0]);
        let (label, on) = (t("First field"), !f.sort_by_second);
        // (VIS-42 §4: black although no field is chosen yet.)
        if !first {
            wpf::radio_bare(ui, r, label, on, false);
            ui.painter().text(
                r.min + egui::vec2(19.0, -1.0),
                egui::Align2::LEFT_TOP,
                label,
                chrome::font(wpf::PX),
                INK,
            );
        } else if wpf::radio_in(ui, r, label, on, free) {
            f.sort_by_second = false;
        }
        let r = at(o, [291.0, 428.0, 112.0, 16.0]);
        if wpf::radio_in(ui, r, t("Second field"), f.sort_by_second, two && free) {
            f.sort_by_second = true;
        }
        // SCH-06 §2.2: the re-sort language, a REC-03c code.
        let mut on = f.resort.is_some();
        let r = at(o, [11.0, 458.0, 251.0, 21.0]);
        if wpf::check_in(ui, r, t("Re-sort values based on:"), true, &mut on, first).clicked() {
            f.resort = on.then(default_language);
        }
        let langs = languages();
        let cur = f.resort.unwrap_or_else(default_language);
        let shown = langs.iter().find(|l| l.0 == cur).map_or("", |l| l.1);
        let items: Vec<_> = langs.iter().map(|&(c, n)| (c, n, c == cur)).collect();
        let r = at(o, [281.0, 458.0, 180.0, 21.0]);
        if let Some(c) = wpf::combo(ui, r, "vl_lang", shown, on && first, &items) {
            f.resort = Some(c);
        }
        let r = at(o, [393.0, 491.0, 75.0, 22.0]);
        if wpf::button(ui, r, t("OK"), f.source().is_some(), true).clicked() {
            close = Some(true);
        }
        let r = at(o, [474.0, 491.0, 75.0, 22.0]);
        if wpf::button(ui, r, t("Cancel"), true, false).clicked() {
            close = Some(false);
        }
    });
    if shut {
        close = Some(false);
    }
    match close {
        Some(true) => {
            // (The choice the list has already is not asked about again.)
            let same = e.choosing.as_ref() == Some(&e.fields);
            e.alert = (e.choosing.as_ref().filter(|_| !same)).and_then(|f| bad_start(db, f));
            if e.alert.is_none()
                && let Some(f) = e.choosing.take()
            {
                e.fields = f;
            }
        }
        Some(false) => {
            e.choosing = None;
            if e.fields.field.is_none() {
                e.custom = true;
            }
        }
        None => {}
    }
    manage.get()
}

/// The languages of « Trier de nouveau… » (REC-03c `languages.tsv`, the
/// menu's): (W3 code, name shown).
fn languages() -> Vec<(u32, &'static str)> {
    fmstore::index::Lang::ALL
        .into_iter()
        .filter_map(|l| {
            let i = l.info()?;
            let name = if i18n::french() { i.menu? } else { i.name };
            Some((u32::from(i.w3?), name))
        })
        .collect()
}

/// The language the re-sort starts on: the application's.
// ponytail: SCH-06 does not say which one FileMaker preselects.
fn default_language() -> u32 {
    let l = if i18n::french() {
        fmstore::index::Lang::French
    } else {
        fmstore::index::Lang::English
    };
    l.w3().map_or(0, u32::from)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::ui_tests::{harness_for, shop_app};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    fn dialog(h: &Harness<'_, App>) -> Option<Dialog> {
        h.ctx.data(|m| m.get_temp::<Dialog>(dialog_id()))
    }

    fn with_edit(h: &mut Harness<'_, App>, f: impl FnOnce(&mut Edit)) {
        let mut dlg = dialog(h).unwrap();
        f(dlg.edit.as_mut().unwrap());
        h.ctx.data_mut(|m| m.insert_temp(dialog_id(), dlg));
        h.run_steps(2);
    }

    /// Clicks `label` in the front dialog.
    fn click(h: &mut Harness<'_, App>, label: &str) {
        h.get_all_by_label(label).last().unwrap().click();
        h.run_steps(4);
    }

    fn enabled(h: &Harness<'_, App>, label: &str) -> bool {
        !h.get_by_label(label).accesskit_node().is_disabled()
    }

    /// An empty file (no value list), the dialog open, in French.
    fn empty() -> Harness<'static, App> {
        let mut app = App::default();
        app.open("vd".into(), fmp12::schema_edit::new_file("fnd").unwrap());
        let mut h = harness_for(app);
        h.run_steps(3);
        // After the preferences are read: they set the language.
        crate::prefs::get();
        i18n::set_french(Some(true));
        let ctx = h.ctx.clone();
        h.state_mut().open_value_lists(&ctx);
        h.run_steps(2);
        h
    }

    /// APP-06 V01–V06, V10–V13, driven through the buttons.
    #[test]
    fn app06_manage_value_lists() {
        let mut h = empty();
        // V01: no list, only Créer… enabled.
        assert!(h.query_all_by_label("0 élément(s)").next().is_some());
        assert!(enabled(&h, "Créer..."));
        for b in ["Modifier...", "Dupliquer", "Supprimer"] {
            assert!(!enabled(&h, b), "{b}");
        }
        // V02, V03: the default name and source; OK at once: `“”`.
        click(&mut h, "Créer...");
        let e = dialog(&h).unwrap().edit.unwrap();
        assert_eq!(
            (e.name.as_str(), e.custom),
            ("Nouvelle liste de valeurs", true)
        );
        click(&mut h, "OK");
        assert!(dialog(&h).unwrap().edit.is_none());
        h.get_by_label("“”");
        // V04: the next default name.
        click(&mut h, "Créer...");
        assert_eq!(
            dialog(&h).unwrap().edit.unwrap().name,
            "Nouvelle liste de valeurs 2"
        );
        // V05: an empty name, then a name taken in another case.
        with_edit(&mut h, |e| e.name.clear());
        click(&mut h, "OK");
        h.get_by_label(
            "Vous devez indiquer un nom ne comportant pas plus de 100 caractères pour cet élément.",
        );
        click(&mut h, "OK");
        with_edit(&mut h, |e| e.name = "nouvelle liste de valeurs".into());
        click(&mut h, "OK");
        h.get_by_label("Ce nom est déjà utilisé. Veuillez indiquer un nom unique.");
        click(&mut h, "OK");
        // V06: values kept as typed.
        with_edit(&mut h, |e| {
            e.name = "L1".into();
            e.values = "b\na\n-\na\n c ".into();
        });
        click(&mut h, "OK");
        h.get_by_label("“b”, “a”, “-”, “a”, “ c ”");
        // V10: Dupliquer.
        click(&mut h, "Dupliquer");
        h.get_by_label("L1 Copie");
        // APP-06 v1.2 §2.5: the next copy of L1 is « L1 Copie2 ».
        click(&mut h, "L1");
        click(&mut h, "Dupliquer");
        h.get_by_label("L1 Copie2");
        click(&mut h, "Supprimer");
        assert_eq!(dialog(&h).unwrap().selected, Some(2), "L1 Copie");
        // V11: Supprimer removes the selected list (the copy) at once.
        click(&mut h, "Supprimer");
        assert!(h.query_by_label("L1 Copie").is_none());
        assert_eq!(dialog(&h).unwrap().rows.len(), 2);
        // V13: OK writes; ValueListNames, ValueListItems.
        let mut dlg = dialog(&h).unwrap();
        dlg.rows[0].name = "L2".into();
        dlg.rows.swap(0, 1);
        h.ctx.data_mut(|m| m.insert_temp(dialog_id(), dlg));
        h.run_steps(2);
        h.get_all_by_label("OK").last().unwrap().click();
        h.run_steps(3);
        assert!(dialog(&h).is_none());
        let db = &h.state().doc.as_ref().unwrap().db;
        let ev = |s: &str| db.eval_source(s, db.tables[0].id, 0, None).to_text();
        assert_eq!(ev("ValueListNames ( \"\" )"), "L1\rL2");
        assert_eq!(ev("ValueListItems ( \"\" ; \"L1\" )"), "b\ra\r-\ra\r c ");
        i18n::set_french(None);
    }

    /// VIS-14 §4: the values' box keeps its 115 px and scrolls: the last of
    /// 30 values is brought into it and typed after, its bar not hidden.
    #[test]
    fn many_custom_values_scroll_in_their_box() {
        let mut h = empty();
        click(&mut h, "Créer...");
        let bar = |h: &Harness<'_, App>| {
            let n = h.query_all_by_role(egui::accesskit::Role::ScrollBar);
            n.map(|n| n.rect())
                .find(|r| r.width() > 10.0 && r.height() < 116.0)
        };
        assert!(bar(&h).is_none(), "one value fits");
        let values: Vec<_> = (1..=30).map(|i| format!("value {i}")).collect();
        with_edit(&mut h, |e| e.values = values.join("\n"));
        h.run_steps(3);
        // The text's box, and what it is cut to.
        let text = |h: &Harness<'_, App>| {
            let shapes = &h.output().shapes;
            let found = shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text().contains("value 30") => {
                    Some((t.galley.rect.translate(t.pos.to_vec2()), c.clip_rect))
                }
                _ => None,
            });
            found.unwrap()
        };
        let (all, cut) = text(&h);
        assert!(
            all.height() > 300.0 && cut.height() <= 115.0,
            "{all:?} {cut:?}"
        );
        // Nothing is painted over the real bar: no second pair of arrows.
        let r = bar(&h).expect("its scroll bar");
        let shapes = &h.output().shapes;
        let over = shapes.iter().any(|s| match &s.shape {
            egui::Shape::LineSegment { points, .. } => r.contains(points[0]),
            _ => false,
        });
        assert!(!over, "{r:?}");
        h.get_by_label(t("Custom Values")).focus();
        h.run_steps(2);
        for key in [egui::Key::Home, egui::Key::End] {
            h.key_press_modifiers(egui::Modifiers::COMMAND, key);
            h.run_steps(2);
        }
        h.run_steps(20);
        let (all, cut) = text(&h);
        assert!(all.bottom() <= cut.bottom(), "{all:?} {cut:?}");
        h.event(egui::Event::Text("!".into()));
        h.run_steps(2);
        let e = dialog(&h).unwrap().edit.unwrap();
        assert!(e.values.ends_with("value 30!"));
        i18n::set_french(None);
    }

    /// A layout saved in Layout mode stays saved when a value list is
    /// made afterwards, also in a file that is not written as it goes
    /// (one never saved here; the web build's files are all so).
    #[test]
    fn ok_keeps_the_layouts_saved_in_layout_mode() {
        let mut app = App::default();
        app.open("vd".into(), fmp12::schema_edit::new_file("fnd").unwrap());
        // Layout mode: the first part made taller, then Save Layout.
        let d = app.doc.as_mut().unwrap();
        let mut ds = crate::design::Designer::new(d, app.layout);
        let height = ds.layout.parts[0].height + 20.0;
        ds.layout.parts[0].height = height;
        ds.apply(d);
        app.dirty = true;
        let layout = app.layout;
        // What File › Save would write.
        let written = |h: &Harness<'_, App>| {
            let d = h.state().doc.as_ref().unwrap();
            let bytes = crate::saved_bytes(d, None).unwrap();
            let f = fmp12::File::from_bytes(bytes).unwrap();
            fmp12::layouts::layouts(&f).unwrap()[layout].parts[0].height
        };
        let mut h = harness_for(app);
        h.run_steps(3);
        crate::prefs::get();
        i18n::set_french(Some(true));
        let before = written(&h);
        let ctx = h.ctx.clone();
        h.state_mut().open_value_lists(&ctx);
        h.run_steps(2);
        click(&mut h, "Créer...");
        click(&mut h, "OK");
        h.get_all_by_label("OK").last().unwrap().click();
        h.run_steps(3);
        let closed = dialog(&h).is_none();
        let lists = h.state().doc.as_ref().unwrap().db.value_lists.len();
        let after = written(&h);
        let shown = h.state().doc.as_ref().unwrap().layouts[layout].parts[0].height;
        i18n::set_french(None);
        assert!(
            closed && lists == 1,
            "the value list is made: {closed}, {lists}"
        );
        assert_eq!(before, height, "written before the value list");
        assert_eq!(
            (after, shown),
            (height, height),
            "the part's height written after the value list, and the one on screen"
        );
    }

    /// V12: Annuler with changes asks; Supprimer drops them all.
    #[test]
    fn app06_cancel_discards() {
        let mut h = empty();
        click(&mut h, "Créer...");
        click(&mut h, "OK");
        click(&mut h, "Annuler");
        h.get_by_label(
            "Souhaitez-vous vraiment supprimer toutes les modifications effectuées dans cette fenêtre ?",
        );
        h.get_all_by_label("Supprimer").last().unwrap().click();
        h.run_steps(3);
        assert!(dialog(&h).is_none());
        let ctx = h.ctx.clone();
        h.state_mut().open_value_lists(&ctx);
        h.run_steps(2);
        assert!(h.query_all_by_label("0 élément(s)").next().is_some());
        i18n::set_french(None);
    }

    /// V07–V09: the field dialog opens at once with OK greyed; two fields
    /// sorted by the second; a cancelled field dialog keeps custom values.
    #[test]
    fn app06_field_source() {
        let mut h = empty();
        click(&mut h, "Créer...");
        click(&mut h, "Utiliser les valeurs de :");
        let e = dialog(&h).unwrap().edit.unwrap();
        assert!(e.choosing.is_some());
        let oks: Vec<bool> = h
            .get_all_by_label("OK")
            .map(|n| n.accesskit_node().is_disabled())
            .collect();
        assert!(oks.contains(&true));
        // V09: Annuler: back to custom values, OK saves an empty custom list.
        h.get_all_by_label("Annuler").last().unwrap().click();
        h.run_steps(4);
        assert!(dialog(&h).unwrap().edit.unwrap().custom);
        click(&mut h, "OK");
        let r = &dialog(&h).unwrap().rows[0];
        assert_eq!(r.source, Source::Custom(String::new()));
        // V08: fnd::t and fnd::n, sorted by the second.
        use fmp12::schema::DataType;
        use fmp12::schema_edit::FieldSpec;
        let d = h.state_mut().doc.as_mut().unwrap();
        let (to, tb) = (d.db.occurrences[0].id, d.db.tables[0].id);
        let ft = FieldSpec::new("t", DataType::Text);
        let ft = d.db.add_field(&mut d.file, tb, &ft).unwrap();
        let fnum = FieldSpec::new("n", DataType::Number);
        let fnum = d.db.add_field(&mut d.file, tb, &fnum).unwrap();
        h.run_steps(2);
        click(&mut h, "Créer...");
        click(&mut h, "Utiliser les valeurs de :");
        let mut dlg = dialog(&h).unwrap();
        let f = dlg.edit.as_mut().unwrap().choosing.as_mut().unwrap();
        *f = Fields {
            to,
            field: Some(ft),
            second: Some((to, Some(fnum))),
            ..Default::default()
        };
        h.ctx.data_mut(|m| m.insert_temp(dialog_id(), dlg));
        h.run_steps(2);
        // Showing only the second field sorts by it.
        for only in [true, false] {
            click(&mut h, "Afficher uniq. les valeurs de la 2e rub.");
            let f = dialog(&h).unwrap().edit.unwrap().choosing.unwrap();
            assert_eq!((f.second_only, f.sort_by_second), (only, true));
        }
        click(&mut h, "OK");
        h.get_by_label("“fnd::t” et “fnd::n”");
        click(&mut h, "OK");
        h.get_by_label("Rubriques : “fnd::t” et “fnd::n”");
        h.get_by_label("Rubrique");
        i18n::set_french(None);
    }

    /// The shop's dialog, in English, its lists' file unchanged so far.
    fn shop() -> Harness<'static, App> {
        let mut h = harness_for(shop_app());
        h.run_steps(3);
        let ctx = h.ctx.clone();
        h.state_mut().open_value_lists(&ctx);
        h.run_steps(2);
        h
    }

    fn set(h: &mut Harness<'_, App>, f: impl FnOnce(&mut Dialog)) {
        let mut dlg = dialog(h).unwrap();
        f(&mut dlg);
        h.ctx.data_mut(|m| m.insert_temp(dialog_id(), dlg));
        h.run_steps(2);
    }

    fn bytes(h: &Harness<'_, App>) -> Vec<u8> {
        h.state().doc.as_ref().unwrap().file.bytes().to_vec()
    }

    /// An OK that is refused leaves no data source behind, and the next one
    /// succeeds; a source added in an editor that is cancelled is not kept.
    #[test]
    fn a_refused_ok_writes_nothing() {
        let mut h = shop();
        click(&mut h, t("New…"));
        click(&mut h, t("Use value list from another file:"));
        let add = |h: &mut Harness<'_, App>| {
            h.get_all_by_role(egui::accesskit::Role::ComboBox)
                .find(|n| n.accesskit_node().value().as_deref() == Some(t("<unknown>")))
                .unwrap()
                .click();
            h.run_steps(3);
            let file = std::env::temp_dir().join("basecraft_l14_absent.fmp12");
            OPEN_FILE.with(|p| *p.borrow_mut() = Some(file));
            click(h, t("Add FileMaker Data Source…"));
        };
        add(&mut h);
        assert_eq!(dialog(&h).unwrap().new_sources.len(), 1);
        click(&mut h, t("Cancel"));
        let dlg = dialog(&h).unwrap();
        assert!(dlg.new_sources.is_empty() && !dlg.changed());

        click(&mut h, t("New…"));
        click(&mut h, t("Use value list from another file:"));
        add(&mut h);
        with_edit(&mut h, |e| e.other.as_mut().unwrap().1 = 1);
        click(&mut h, t("OK"));
        let bad = Row {
            id: None,
            name: "bad".into(),
            source: Source::Field {
                to: 9999,
                field: 1,
                second: None,
                second_only: false,
                sort_by_second: false,
                related_from: None,
                resort: None,
            },
            changed: true,
        };
        set(&mut h, |d| d.rows.push(bad));
        let sources = |h: &Harness<'_, App>| {
            let all = fmstore::occurrences::read_sources(&bytes(h)).unwrap();
            all.into_values().map(|s| s.name).collect::<Vec<_>>()
        };
        let before = sources(&h);
        click(&mut h, t("OK"));
        assert!(dialog(&h).unwrap().error.is_some());
        assert_eq!(sources(&h), before, "a source of a refused OK");
        set(&mut h, |d| drop(d.rows.pop()));
        click(&mut h, t("OK"));
        assert!(dialog(&h).is_none());
        assert_eq!(sources(&h).len(), before.len() + 1);
    }

    /// Edit Value List's OK with nothing changed writes nothing, also for a
    /// list this dialog cannot show.
    #[test]
    fn ok_without_a_change_keeps_the_list() {
        let mut h = shop();
        let source = Source::Unknown(9);
        let row = Row {
            id: Some(77),
            name: "odd".into(),
            source: source.clone(),
            changed: false,
        };
        set(&mut h, |d| {
            d.rows.push(row);
            d.selected = Some(d.rows.len() - 1);
        });
        let before = bytes(&h);
        click(&mut h, t("Edit…"));
        click(&mut h, t("OK"));
        let dlg = dialog(&h).unwrap();
        assert!(!dlg.changed());
        assert_eq!(dlg.rows.last().unwrap().source, source);
        click(&mut h, t("OK"));
        assert!(dialog(&h).is_none());
        assert_eq!(bytes(&h), before);
    }

    /// A long name is cut at its column's edge.
    #[test]
    fn a_long_name_is_cut() {
        let mut h = shop();
        let name = "A value list with a name much longer than its column";
        set(&mut h, |d| {
            let mut r = d.rows[0].clone();
            (r.id, r.name) = (None, name.into());
            d.rows.push(r);
        });
        let widths = h.get_all_by_label(name).map(|n| n.rect().width());
        assert!(widths.fold(0.0, f32::max) <= 171.0);
    }

    /// Ctrl+C and Ctrl+V: the copy waits for OK, its empty lines kept;
    /// Cancel drops it.
    #[test]
    fn a_list_copied_and_pasted() {
        let _one = crate::fmclip::tests::ONE.lock();
        let mut h = shop();
        set(&mut h, |d| {
            d.rows.push(Row {
                id: None,
                name: "gaps".into(),
                source: Source::Custom("\ra\r\rb".into()),
                changed: true,
            });
            d.selected = Some(d.rows.len() - 1);
        });
        let before = bytes(&h);
        h.event(egui::Event::Copy);
        h.run_steps(2);
        let xml = crate::fmclip::snippet(None).unwrap();
        assert!(xml.contains("name=\"gaps\""), "{xml}");
        h.event(egui::Event::Paste(xml));
        h.run_steps(2);
        let dlg = dialog(&h).unwrap();
        assert_eq!(dlg.error, None);
        let r = dlg.rows.last().unwrap();
        assert!(r.id.is_none() && r.name != "gaps", "{r:?}");
        assert_eq!(r.source, Source::Custom("\ra\r\rb".into()));
        assert_eq!(bytes(&h), before, "before OK");
        let name = r.name.clone();
        click(&mut h, t("OK"));
        let db = &h.state().doc.as_ref().unwrap().db;
        let v = db.value_lists.iter().find(|v| v.name == name).unwrap();
        assert_eq!(db.value_list_values(v.id), ["", "a", "", "b"]);
    }

    /// The fields' dialog: related values start from no table until one is
    /// chosen, and one that is not related is refused there; showing only
    /// the second field leaves no choice of the sort; Manage Database… opens
    /// over the dialogs, which wait.
    #[test]
    fn the_fields_dialogs_choices() {
        let mut h = shop();
        let db = &h.state().doc.as_ref().unwrap().db;
        let to = |n: &str| db.occurrences.iter().find(|o| o.name == n).unwrap().id;
        let (clients, invoices) = (to("Clients"), to("Invoices"));
        let field = db.table_of(clients).unwrap().fields[0].id;
        click(&mut h, t("New…"));
        click(&mut h, t("Use values from field:"));
        let choose = |h: &mut Harness<'_, App>, f: &dyn Fn(&mut Fields)| {
            with_edit(h, |e| f(e.choosing.as_mut().unwrap()));
        };
        choose(&mut h, &|f| (f.to, f.field) = (clients, Some(field)));
        click(&mut h, t("Include only related values starting from:"));
        let chosen = |h: &Harness<'_, App>| dialog(h).unwrap().edit.unwrap().choosing;
        assert_eq!(chosen(&h).unwrap().related_from, Some(0));
        click(&mut h, t("OK"));
        assert!(chosen(&h).is_none(), "no starting table: kept as it is");
        click(&mut h, t("Specify Fields…"));
        assert_eq!(chosen(&h).unwrap().related_from, Some(0));
        choose(&mut h, &|f| f.related_from = Some(clients));
        click(&mut h, t("OK"));
        assert!(chosen(&h).is_some(), "the list's own table is not related");
        h.get_by_label_contains("“Clients” is not related to “Clients”");
        click(&mut h, t("OK"));

        // The menu's headings; the related table is taken.
        h.get_all_by_role(egui::accesskit::Role::ComboBox)
            .rfind(|n| {
                n.accesskit_node()
                    .value()
                    .is_some_and(|v| v.contains("Clients"))
            })
            .unwrap()
            .click();
        h.run_steps(3);
        let own = format!("{} (“Clients”)", t("Current Table"));
        assert!(!enabled(&h, &own));
        assert!(!enabled(&h, t("Related Tables")) && !enabled(&h, t("Unrelated Tables")));
        h.key_press(egui::Key::Escape);
        h.run_steps(3);

        let first = |h: &Harness<'_, App>| {
            let all = h.get_all_by_label(t("First field"));
            !all.last().unwrap().accesskit_node().is_disabled()
        };
        choose(&mut h, &|f| {
            f.related_from = Some(invoices);
            f.second = Some((clients, Some(field)));
        });
        assert!(first(&h));
        click(&mut h, t("Show values only from second field"));
        assert!(!first(&h));

        h.get_all_by_role(egui::accesskit::Role::ComboBox)
            .find(|n| n.accesskit_node().value().as_deref() == Some("Clients"))
            .unwrap()
            .click();
        h.run_steps(3);
        click(&mut h, i18n::tr("Manage Database…"));
        assert!(h.state().manage_db.is_some());
        h.state_mut().manage_db = None;
        h.run_steps(3);
        click(&mut h, t("OK"));
        assert!(chosen(&h).is_none());
        assert_eq!(
            dialog(&h).unwrap().edit.unwrap().fields.related_from,
            Some(invoices)
        );
    }

    /// A new list attached to the Size field as a pop-up menu in the
    /// Inspector; Browse picks a value from it.
    #[test]
    fn custom_list_attached_and_picked() {
        let mut h = harness_for(shop_app());
        h.run_steps(3);
        let ctx = h.ctx.clone();
        h.state_mut().open_value_lists(&ctx);
        h.run_steps(2);
        click(&mut h, t("New…"));
        with_edit(&mut h, |e| {
            e.name = "Colors".into();
            e.values = "L\nXL".into();
        });
        click(&mut h, t("OK"));
        click(&mut h, t("OK"));
        assert!(dialog(&h).is_none());
        let db = &h.state().doc.as_ref().unwrap().db;
        let vl = db
            .value_lists
            .iter()
            .find(|v| v.name == "Colors")
            .unwrap()
            .id;
        assert_eq!(db.value_list_values(vl), ["L", "XL"]);
        assert!(h.state().dirty);

        // Layout mode: the Size field (object 102) as a pop-up menu on Colors.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
        h.run_steps(3);
        h.state_mut().designer.as_mut().unwrap().select([102]);
        h.run_steps(2);
        h.get_by_label(i18n::tr("Data")).click();
        h.run_steps(2);
        // The Field section opens (VIS-29 shows it closed).
        h.get_by_label(crate::design::panes::t("Field")).click();
        h.run_steps(2);
        let combo = |h: &Harness<'_, App>, value: &str| {
            h.get_all_by_role(egui::accesskit::Role::ComboBox)
                .find(|n| n.accesskit_node().value().as_deref() == Some(value))
                .unwrap()
                .click();
        };
        combo(&h, i18n::tr("Edit box"));
        h.run_steps(2);
        h.get_by_label(i18n::tr("Pop-up menu")).click();
        h.run_steps(2);
        combo(&h, i18n::tr("<None>"));
        h.run_steps(2);
        h.get_by_label("Colors").click();
        h.run_steps(2);
        let ds = h.state().designer.as_ref().unwrap();
        let o = ds.layout.objects.iter().find(|o| o.id == 102).unwrap();
        assert_eq!((o.display, o.value_list), (2, Some(vl)));

        // Browse (saving the layout), then pick L: Size validates S/M/L.
        h.state_mut().browse_mode();
        h.run_steps(3);
        if let Some(b) = h.query_by_label(i18n::tr("Save")) {
            b.click();
            h.run_steps(3);
        }
        combo(&h, "M");
        h.run_steps(2);
        h.get_by_label("L").click();
        h.run_steps(3);
        let d = h.state().doc.as_ref().unwrap();
        let i = d.db.tables.iter().find(|t| t.name == "Invoices").unwrap();
        let size = i.fields.iter().find(|f| f.name == "Size").unwrap().id;
        assert_eq!(d.db.value(i.id, 0, size).to_text(), "L");
    }

    /// A list of a field's values follows the records.
    #[test]
    fn field_list_follows_records() {
        let mut h = harness_for(shop_app());
        h.run_steps(3);
        let ctx = h.ctx.clone();
        h.state_mut().open_value_lists(&ctx);
        h.run_steps(2);
        click(&mut h, t("New…"));
        let db = &h.state().doc.as_ref().unwrap().db;
        let cto = db
            .occurrences
            .iter()
            .find(|o| o.name == "Clients")
            .unwrap()
            .id;
        let name = db
            .table_of(cto)
            .unwrap()
            .fields
            .iter()
            .find(|f| f.name == "Name");
        let name = name.unwrap().id;
        with_edit(&mut h, |e| {
            e.name = "Names".into();
            e.custom = false;
            e.fields.to = cto;
            e.fields.field = Some(name);
        });
        click(&mut h, t("OK"));
        click(&mut h, t("OK"));
        let d = h.state_mut().doc.as_mut().unwrap();
        let vl =
            d.db.value_lists
                .iter()
                .find(|v| v.name == "Names")
                .unwrap()
                .id;
        assert_eq!(d.db.value_list_values(vl), ["Ada", "Bob"]);
        let c = d.db.table_of(cto).unwrap().id;
        let r = d.db.new_record(c).unwrap();
        d.db.set_values(c, r, &[(name, "Ann".into())]);
        assert_eq!(d.db.value_list_values(vl), ["Ada", "Ann", "Bob"]);
    }

    /// SCH-06 §2.2, §2.3 (`e1`, `e2`, V14, V23) through the dialog: a
    /// data source `vlx` (SCH-05), « Utiliser la liste d'un autre fichier »
    /// lists the other file's lists; OK stores `02 00 00 … 020101 020102
    /// 017A` and the list shows the other file's values.
    #[test]
    fn sch06_list_of_another_file() {
        let dir = std::env::temp_dir().join(format!("basecraft_sch06e_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let vlx = fmp12::File::from_bytes(fmp12::schema_edit::new_file("vlx").unwrap()).unwrap();
        let mut ed = fmp12::schema_edit::Editor::open(&vlx).unwrap();
        let vl = "Marie\rjean\rx\r-\r10\rzzz\rabc123";
        ed.add_value_list("vl", &Source::Custom(vl.into())).unwrap();
        ed.add_value_list("vn", &Source::Custom("10\r1,5\r-3\rabc".into()))
            .unwrap();
        std::fs::write(dir.join("vlx.fmp12"), ed.finish().unwrap()).unwrap();
        let main = dir.join("vls.fmp12");
        std::fs::write(&main, fmp12::schema_edit::new_file("fnd").unwrap()).unwrap();
        let mut app = App::default();
        app.load_path(&main);
        let src = app.add_data_source("vlx", "file:vlx").unwrap();
        let mut h = harness_for(app);
        h.run_steps(3);
        crate::prefs::get();
        i18n::set_french(Some(true));
        let ctx = h.ctx.clone();
        h.state_mut().open_value_lists(&ctx);
        h.run_steps(2);
        click(&mut h, "Créer...");
        click(&mut h, "Utiliser la liste d'un autre fichier :");
        let ok = |h: &Harness<'_, App>| {
            let ok = h.get_all_by_label("OK").last().unwrap();
            !ok.accesskit_node().is_disabled()
        };
        // §2.2: with no file chosen, the list stays a custom one.
        with_edit(&mut h, |e| e.values = "typed".into());
        assert!(ok(&h));
        click(&mut h, "OK");
        let row = dialog(&h).unwrap().rows.pop().unwrap();
        assert_eq!(row.source, Source::Custom("typed".into()));
        click(&mut h, "Supprimer");
        click(&mut h, "Créer...");
        click(&mut h, "Utiliser la liste d'un autre fichier :");
        with_edit(&mut h, |e| e.other = Some((src, 0)));
        assert!(!ok(&h), "a list of the file chosen first");
        h.run_steps(4);
        // A new file is protected (SEC-06 §2.2): asked, in FileMaker's
        // words but for how long the answer holds.
        h.get_by_label("“vls.fmp12” n'est pas autorisé à ouvrir le fichier protégé “vlx.fmp12”. Voulez-vous l'autoriser pour cette session ? (Les privilèges d'accès intégral sont requis pour les deux fichiers)");
        assert!(dialog(&h).unwrap().edit.unwrap().other_lists.is_none());
        click(&mut h, "Oui");
        h.run_steps(2);
        let e = dialog(&h).unwrap().edit.unwrap();
        let names = e.other_lists.unwrap();
        assert_eq!(names.0, src);
        let names: Vec<&str> = names.1.iter().map(|l| l.1.as_str()).collect();
        assert_eq!(names, ["vl", "vn"]);
        for (name, list) in [("e1", 1), ("e2", 2)] {
            with_edit(&mut h, |e| {
                e.name = name.into();
                e.other = Some((src, list));
            });
            click(&mut h, "OK");
            if name == "e1" {
                click(&mut h, "Créer...");
                click(&mut h, "Utiliser la liste d'un autre fichier :");
            }
        }
        h.get_all_by_label("OK").last().unwrap().click();
        h.run_steps(3);
        assert!(dialog(&h).is_none());
        let d = h.state().doc.as_ref().unwrap();
        let lists = fmstore::valuelists::read_value_lists(d.file.bytes()).unwrap();
        let def = |n: &str| {
            let l = lists.values().find(|l| l.name == n).unwrap();
            l.def
                .as_ref()
                .and_then(fmstore::valuelists::VlDef::encode)
                .unwrap()
        };
        let hex = |b: Vec<u8>| b.iter().map(|x| format!("{x:02X}")).collect::<String>();
        let e = |list: &str| {
            format!("020000020100020100000102010002010000010201000201{src:02X}0201{list}017A")
        };
        assert_eq!(hex(def("e1")), e("01"), "e1");
        assert_eq!(hex(def("e2")), e("02"), "e2");
        let ev = |s: &str| d.db.eval_source(s, d.db.tables[0].id, 0, None).to_text();
        assert_eq!(ev("ValueListItems ( \"\" ; \"e1\" )"), vl, "V14");
        assert_eq!(
            ev("ValueListItems ( \"\" ; \"E2\" )"),
            "10\r1,5\r-3\rabc",
            "V26"
        );
        // The source is in use: Supprimer is refused.
        assert!(h.state_mut().delete_data_source(src).is_err());
        i18n::set_french(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// APP-06 v1.1 §2.4, V10–V13: « Ajouter source de données
    /// FileMaker… » opens « Ouvrir fichier »; `W10.fmp12` makes the source
    /// `W10` (`file:W10`) at once, its list `<inconnu>` and OK greyed; the
    /// list `vl` chosen, the row reads `ve | Autre fichier | Liste : “vl”,
    /// fichier : “W10”`; OK writes the source in catalog `20`.
    #[test]
    fn app06_add_filemaker_source() {
        let dir = std::env::temp_dir().join(format!("basecraft_app06s_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let w10 = fmp12::File::from_bytes(fmp12::schema_edit::new_file("W10").unwrap()).unwrap();
        let mut ed = fmp12::schema_edit::Editor::open(&w10).unwrap();
        ed.add_value_list("vl", &Source::Custom("b\rc\ra".into()))
            .unwrap();
        std::fs::write(dir.join("W10.fmp12"), ed.finish().unwrap()).unwrap();
        let main = dir.join("W9.fmp12");
        let before = fmp12::schema_edit::new_file("W9").unwrap();
        std::fs::write(&main, &before).unwrap();
        let mut app = App::default();
        app.load_path(&main);
        let mut h = harness_for(app);
        h.run_steps(3);
        crate::prefs::get();
        i18n::set_french(Some(true));
        let ctx = h.ctx.clone();
        h.state_mut().open_value_lists(&ctx);
        h.run_steps(2);
        click(&mut h, "Créer...");
        with_edit(&mut h, |e| e.name = "ve".into());
        click(&mut h, "Utiliser la liste d'un autre fichier :");
        // V10–V11: the file popup's add item; « Ouvrir fichier » answered.
        let combos = |h: &Harness<'_, App>| -> Vec<String> {
            h.get_all_by_role(egui::accesskit::Role::ComboBox)
                .filter_map(|n| n.accesskit_node().value().map(|v| v.to_string()))
                .collect()
        };
        h.get_all_by_role(egui::accesskit::Role::ComboBox)
            .find(|n| n.accesskit_node().value().as_deref() == Some("<inconnu>"))
            .unwrap()
            .click();
        h.run_steps(3);
        OPEN_FILE.with(|p| *p.borrow_mut() = Some(dir.join("W10.fmp12")));
        click(&mut h, "Ajouter source de données FileMaker…");
        h.run_steps(3);
        click(&mut h, "Oui");
        h.run_steps(2);
        // V12: the popup shows `W10`, the list `<inconnu>`, OK greyed.
        let dlg = dialog(&h).unwrap();
        let (src, list) = dlg.edit.as_ref().unwrap().other.unwrap();
        assert_eq!(list, 0);
        assert_eq!(dlg.new_sources.len(), 1);
        assert_eq!(
            (dlg.new_sources[0].1.as_str(), dlg.new_sources[0].2.as_str()),
            ("W10", "file:W10")
        );
        let shown = combos(&h);
        assert!(shown.contains(&"W10".to_string()), "{shown:?}");
        assert!(shown.contains(&"<inconnu>".to_string()), "{shown:?}");
        assert!(
            h.get_all_by_label("OK")
                .last()
                .unwrap()
                .accesskit_node()
                .is_disabled()
        );
        // V13: `vl` chosen (the other file's lists, by name), OK, OK.
        let lists = dlg.lists_of.get(&src).unwrap();
        assert_eq!(
            lists.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(),
            ["vl"]
        );
        let vl = lists[0].0;
        with_edit(&mut h, |e| e.other = Some((src, vl)));
        assert!(
            !h.get_all_by_label("OK")
                .last()
                .unwrap()
                .accesskit_node()
                .is_disabled()
        );
        click(&mut h, "OK");
        h.get_by_label("Autre fichier");
        h.get_by_label("Liste : “vl”, fichier : “W10”");
        h.get_all_by_label("OK").last().unwrap().click();
        h.run_steps(3);
        assert!(dialog(&h).is_none());
        let d = h.state().doc.as_ref().unwrap();
        let sources = fmstore::occurrences::read_sources(d.file.bytes()).unwrap();
        let s = sources.values().find(|s| s.name == "W10").unwrap();
        let paths: Vec<String> = s.paths.iter().map(|p| p.display()).collect();
        assert_eq!(paths, ["file:W10"]);
        let v = d.db.value_lists.iter().find(|v| v.name == "ve").unwrap();
        assert_eq!(
            v.source,
            Source::External {
                source: s.id,
                list: vl
            }
        );
        let ev = |s: &str| d.db.eval_source(s, d.db.tables[0].id, 0, None).to_text();
        assert_eq!(ev("ValueListItems ( \"\" ; \"ve\" )"), "b\rc\ra");
        i18n::set_french(None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
