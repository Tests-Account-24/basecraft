//! LAY-12 §2.2–2.3: the Report assistant of *Nouveau modèle/rapport*
//! (*Ordinateur* › *Rapport*), its eight screens in the dialog's window,
//! the *Rubrique* field picker (*Définir…*), and what finishing creates:
//! a header with the column labels (and the date), one leading
//! sub-summary per category holding the category field, a body with
//! every chosen field, the parts of the subtotals and grand totals, the
//! layout opening in List view; and, if asked, the script *Mode
//! Utilisation* / *Activer le modèle* / *Trier les enregistrements*
//! (categories first, ascending, then the extra keys).
//!
//! A total is under the column it totals (observed in FileMaker 26, issue
//! 5). 🔸 not observed: where its label goes, and a total of a field that
//! is not a column.
//! 🔸 not built (LAY-12 §5): the footer, page number, layout name, custom
//! text and logo items (screen 7: only *Date du jour* in the header is
//! placed), what *Exécuter le script automatiquement* does, and *Ajouter*
//! (new summary field) in *Rubrique*.

use eframe::egui::{self, Color32, Rect, Sense, Ui};
use fmp12::layouts::{Bounds, Layout, LayoutObject, Part, anchor, field_flags, part};
use fmstore::scripts::{SortEntry, Step};

use super::kind;
use crate::Doc;
use crate::i18n;
use crate::wpf::{self, INK, INK_OFF, at};

/// UI strings: English keys, French as LAY-12 quotes FileMaker 26.
pub fn t(key: &'static str) -> &'static str {
    if !i18n::french() {
        return key;
    }
    match key {
        "Form" => "Formulaire",
        "List" => "Liste",
        "Table" => "Table",
        "Report" => "Rapport",
        "Labels" => "Etiquettes",
        "Vertical Labels" => "Etiqu. verticales",
        "Envelopes" => "Enveloppes",
        "Continue" => "Continuer",
        "Width:" => "Largeur :",
        "Height:" => "Hauteur :",
        "Width" => "Largeur",
        "Height" => "Hauteur",
        "points" => "points",
        "Include subtotals and grand totals" => "Inclure sous-totaux et totaux généraux",
        "Include subtotals" => "Inclure les sous-totaux",
        "Include grand totals" => "Inclure les totaux généraux",
        "Specify Fields" => "Rubriques",
        "Available fields" => "Rubriques disponibles",
        "Layout/report fields" => "Rubriques affichées sur le modèle/rapport",
        "Move" => "Ajouter",
        "Move All" => "Tout ajouter",
        "Clear All" => "Tout effacer",
        "Move Up" => "Monter",
        "Move Down" => "Descendre",
        "Organize Records by Category" => "Organisation des enregistrements par catégorie",
        "Report fields" => "Rubriques du rapport",
        "Report categories" => "Catégories du rapport",
        "The order of your choices determines the category hierarchy" => {
            "L'ordre de vos choix détermine la hiérarchie des catégories"
        }
        "Selected category fields are included in the report body" => {
            "Les rubriques de cat. sélectionnées sont incluses dans le corps du rapport"
        }
        "Sort Records" => "Tri",
        "Sort order" => "Ordre de tri",
        "Locked" => "Verrouillé",
        "Ascending order" => "Tri croissant",
        "Descending order" => "Tri décroissant",
        "Custom order based on value list" => "Tri selon liste de valeurs",
        "Reorder based on summary field" => "Retrier selon rubrique de type Statistique",
        "Specify…" => "Définir…",
        "Subtotals" => "Sous-totaux",
        "Summary field" => "Rubrique Statistique",
        "Category to summarize by" => "Statistiques de la catégorie",
        "Subtotal placement" => "Zone du sous-total",
        "Above record group" => "Avt groupe d'enreg.",
        "Below record group" => "Apr groupe d'enreg.",
        "Above and below" => "Avant et après",
        "Add Subtotal" => "Ajouter sous-total",
        "Remove Subtotal" => "Supprimer sous-total",
        "Summary by" => "Statistique établie par",
        "Grand Totals" => "Totaux généraux",
        "Grand total placement" => "Zone du total général",
        "Start of report" => "Au début du rapport",
        "End of report" => "A la fin du rapport",
        "Start and end of report" => "Au début et à la fin",
        "Add Grand Total" => "Ajouter total général",
        "Remove Grand Total" => "Supprimer total général",
        "Header and Footer Information" => "En-têtes et pieds de page",
        "Header" => "En-tête",
        "Footer" => "Pied de page",
        "Top left" => "En haut à gauche",
        "Top center" => "En haut au centre",
        "Top right" => "En haut à droite",
        "Bottom left" => "En bas à gauche",
        "Bottom center" => "En bas au centre",
        "Bottom right" => "En bas à droite",
        "None" => "Aucune",
        "Page Number" => "N° de page",
        "Current Date" => "Date du jour",
        "Layout Name" => "Nom du modèle",
        "Large Custom Text…" => "Texte personnalisé (grand)…",
        "Small Custom Text…" => "Texte personnalisé (petit)…",
        "Graphic…" => "Logo…",
        "Create a Script for this Report" => "Création d'un script pour le rapport",
        "Do not create a script" => "Ne pas créer de script",
        "Create a script" => "Créer un script",
        "Script name:" => "Nom du script :",
        "Script name" => "Nom du script",
        "Run script automatically" => "Exécuter le script automatiquement",
        "< Back" => "< Précédent",
        "Next >" => "Suivant >",
        "Finish" => "Terminer",
        "Cancel" => "Annuler",
        "Help" => "Aide",
        "Specify Field" => "Rubrique",
        "Current Table" => "Table active",
        "Create label" => "Adjoindre le titre",
        "Add…" => "Ajouter…",
        "Manage Database…" => "Gérer la base de données…",
        _ => key,
    }
}

/// Screen 7's items, in their menu's order.
pub const HEADER_ITEMS: [&str; 7] = [
    "None",
    "Page Number",
    "Current Date",
    "Layout Name",
    "Large Custom Text…",
    "Small Custom Text…",
    "Graphic…",
];
/// [`HEADER_ITEMS`]' *Date du jour*.
pub const DATE: u8 = 2;

/// A sort key after the categories (screen 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub field: u32,
    /// `fmfind`'s ASCENDING, DESCENDING or VALUE_LIST.
    pub dir: u8,
    pub value_list: Option<u32>,
    /// « Retrier selon rubrique de type Statistique ».
    pub summary: Option<u32>,
}

/// What the assistant creates (LAY-12 §2.3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReportDef {
    /// The layout's occurrence (the app's id).
    pub to: u32,
    pub fields: Vec<u32>,
    pub categories: Vec<u32>,
    /// The sort keys after the categories.
    pub sort: Vec<Key>,
    /// Screen 5: summary field, category, placement (0 above its records,
    /// 1 below, 2 both), with a label.
    pub subtotals: Vec<(u32, u32, u8, bool)>,
    /// Screen 6: summary field, placement (0 at the start, 1 at the end,
    /// 2 both), with a label.
    pub grand_totals: Vec<(u32, u8, bool)>,
    /// Screen 7, top left / center / right ([`HEADER_ITEMS`]).
    pub header: [u8; 3],
    /// The script to create, by name.
    pub script: Option<String>,
}

impl ReportDef {
    /// The totals (summary field, with a label) before the records of
    /// `category`, or of the whole report, or `after` them.
    fn totals(&self, category: Option<u32>, after: bool) -> Vec<(u32, bool)> {
        let here = |place: u8| place == 2 || (place == 1) == after;
        match category {
            Some(c) => self
                .subtotals
                .iter()
                .filter(|s| s.1 == c && here(s.2))
                .map(|s| (s.0, s.3))
                .collect(),
            None => self
                .grand_totals
                .iter()
                .filter(|g| here(g.1))
                .map(|g| (g.0, g.2))
                .collect(),
        }
    }
}

/// Column step and width: fields one point apart (§2.3: `t` at 141, `n`
/// at 262).
const COL: f64 = 121.0;
const COL_W: f64 = 120.0;
/// A total's width: its right edge is its column's (issue 5).
const TOTAL_W: f64 = 67.0;
const HEADER_H: f64 = 110.0;
const SUB_H: f64 = 48.0;
const BODY_H: f64 = 44.0;

/// Gives `l` the report's parts, objects and tab order, List view on
/// opening (§2.3). `name` gives a field's name, `totalled` the field that
/// a summary field summarizes, `format` a new field's data formats.
/// ponytail: with several categories the columns step by
/// one per category (§2.3 has one); 🔸 FileMaker's own placement.
pub fn build(
    l: &mut Layout,
    def: &ReportDef,
    name: impl Fn(u32) -> String,
    totalled: impl Fn(u32) -> Option<u32>,
    format: &fmp12::formats::Format,
) {
    let kept = |kind: u64| {
        l.parts
            .iter()
            .find(|p| p.kind == kind)
            .cloned()
            .unwrap_or(Part {
                kind,
                ..Default::default()
            })
    };
    let (header, body) = (kept(part::HEADER), kept(part::BODY));
    // The parts under the header, each with its category and its totals.
    // Claris's help (Specify Subtotals): a total below the records has a
    // part of its own holding the category field too, and the part above
    // them stays, with the category field alone.
    let summary = |kind: u64, category: Option<usize>, after: bool| {
        let c = category.map(|j| def.categories[j]);
        let p = Part {
            kind,
            height: SUB_H,
            break_field: c.map(|c| (def.to, c)),
            ..Default::default()
        };
        (p, category, def.totals(c, after))
    };
    let n = def.categories.len();
    let mut parts = vec![summary(part::LEADING_GRAND_SUMMARY, None, false)];
    parts.extend((0..n).map(|j| summary(part::LEADING_SUB_SUMMARY, Some(j), false)));
    let body = Part {
        height: BODY_H,
        ..body
    };
    parts.push((body, None, Vec::new()));
    let below = (0..n).rev();
    parts.extend(below.map(|j| summary(part::TRAILING_SUB_SUMMARY, Some(j), true)));
    parts.push(summary(part::TRAILING_GRAND_SUMMARY, None, true));
    parts.retain(|(p, _, totals)| {
        matches!(p.kind, part::LEADING_SUB_SUMMARY | part::BODY) || !totals.is_empty()
    });
    let mut top = HEADER_H;
    for (p, ..) in &mut parts {
        p.top = top;
        top += p.height;
    }
    l.parts = vec![Part {
        top: 0.0,
        height: HEADER_H,
        ..header
    }];
    l.parts.extend(parts.iter().map(|p| p.0.clone()));
    let mut objects: Vec<LayoutObject> = Vec::new();
    let mut add = |o: LayoutObject| {
        let id = objects.len() as u64 + 1;
        objects.push(LayoutObject {
            id,
            options: anchor::LEFT | anchor::TOP,
            ..o
        });
        id
    };
    let rect = |top: f64, left: f64, h: f64, w: f64| Bounds {
        top,
        left,
        bottom: top + h,
        right: left + w,
    };
    let text = |s: String, bounds: Bounds| LayoutObject {
        kind: kind::TEXT,
        bounds,
        style_raw: super::new_style(70),
        text: Some(s),
        ..Default::default()
    };
    let field = |f: u32, bounds: Bounds, class: u8| LayoutObject {
        kind: kind::FIELD,
        bounds,
        style_raw: super::new_style(class),
        field: Some((0x104000 | u64::from(def.to), u64::from(f), 1)),
        format: Some(format.clone()),
        field_flags: field_flags::FO_DEFAULT,
        ..Default::default()
    };
    // The header: the date (LAY-09 `{{1002}}`) at (20, 20)–(42, 170);
    // centre and right by symmetry.
    for (i, item) in def.header.iter().enumerate() {
        if *item == DATE {
            let left = [20.0, ((l.width - 150.0) / 2.0).round(), l.width - 170.0][i];
            let s = format!("{{{{{}}}}}", fmstore::merge::SYM_DATE);
            add(text(s, rect(20.0, left, 22.0, 150.0)));
        }
    }
    // The left edge of a column, the categories first.
    let x = |i: usize| 20.0 + COL * i as f64;
    for (i, f) in def.fields.iter().enumerate() {
        add(text(name(*f), rect(42.0, x(n + i), 22.0, COL_W)));
    }
    let mut tab = Vec::new();
    for (p, category, totals) in &parts {
        let top = p.top + 11.0;
        if let Some(j) = *category {
            let b = rect(top, x(j), 32.0, COL_W);
            tab.push(add(field(def.categories[j], b, 70)));
        }
        // Each total under its column. 🔸 One without a column to itself
        // comes after the last column, in the order they were added.
        let mut taken: Vec<usize> = category.iter().copied().collect();
        let mut places = Vec::new();
        for (f, _) in totals {
            let own = def.fields.iter().position(|c| totalled(*f) == Some(*c));
            let own = own.map(|i| n + i).filter(|i| !taken.contains(i));
            let after = n + def.fields.len();
            let i = own.or_else(|| (after..).find(|i| !taken.contains(i)));
            let i = i.unwrap_or(after);
            taken.push(i);
            places.push(i);
        }
        for ((f, label), i) in totals.iter().zip(places) {
            let left = x(i) + COL_W - TOTAL_W;
            if *label {
                // 🔸 In the column before or, if that one is taken, in what
                // the total leaves of its own.
                let (l, w) = match i.checked_sub(1) {
                    Some(b) if !taken.contains(&b) => (x(b), COL_W),
                    _ => (x(i), left - x(i) - 1.0),
                };
                add(text(name(*f), rect(top, l, SUB_H - 11.0, w)));
            }
            tab.push(add(field(*f, rect(top, left, 32.0, TOTAL_W), 70)));
        }
        if p.kind == part::BODY {
            for (i, f) in def.fields.iter().enumerate() {
                let b = rect(top, x(n + i), 22.0, COL_W);
                tab.push(add(field(*f, b, 61)));
            }
        }
    }
    // The list runs front to back: the last made in front.
    objects.reverse();
    l.objects = objects;
    l.tab_order = tab;
    l.set_default_view(1);
}

/// The report's script (§2.3): Enter Browse Mode, Go to Layout [`layout`]
/// (flags `0008`), Sort Records [restore; no dialog] by the categories
/// (ascending) then the extra keys.
pub fn steps(def: &ReportDef, layout: u32) -> Vec<Step> {
    use fmstore::scripts::{enter_browse_mode, go_to_layout, sort_records};
    let occ = 0x104000 | def.to;
    let mut keys: Vec<SortEntry> = def
        .categories
        .iter()
        .map(|c| SortEntry::new(occ, *c, false))
        .collect();
    for k in def
        .sort
        .iter()
        .filter(|k| !def.categories.contains(&k.field))
    {
        let mut e = SortEntry::new(occ, k.field, false);
        e.direction = k.dir;
        e.value_list = k.value_list;
        e.summary = k.summary.map(|s| (occ, s));
        keys.push(e);
    }
    vec![
        enter_browse_mode(false),
        Step {
            flags: 0x0008,
            ..go_to_layout(layout)
        },
        sort_records(Some(keys), false),
    ]
}

/// Builds new layout `id` (already in `d`) as `def` says, and its script.
pub fn create(d: &mut Doc, id: u32, def: &ReportDef) -> Result<(), String> {
    let e = |e: &dyn std::fmt::Display| e.to_string();
    let format = super::new_field_format(d);
    let fields = d.db.table_of(def.to).map(|t| t.fields.clone());
    let fields = fields.unwrap_or_default();
    let of = |f: u32| fields.iter().find(|x| x.id == f);
    let name = |f: u32| of(f).map_or(String::new(), |x| x.name.clone());
    let totalled = |f: u32| Some(of(f)?.def.summary()?.field);
    let l =
        d.db.layouts
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or("no layout")?;
    build(l, def, name, totalled, &format);
    super::write_layouts(d)?;
    // The parts as written get their node keys.
    d.db.layouts = fmp12::layouts::layouts(&d.file).map_err(|x| e(&x))?;
    if let Some(s) = &def.script {
        let (user, account) = crate::author_names(d);
        let who = fmstore::tables::Author {
            user: &user,
            account: &account,
        };
        let script = fmstore::scripts::ScriptDef {
            name: s.clone(),
            in_menu: true,
            full_access: false,
            steps: steps(def, id),
        };
        let mut b = d.file.bytes().to_vec();
        fmstore::scripts::create_script(&mut b, &script, None, who, Default::default())
            .map_err(|x| format!("{x:?}"))?;
        d.db.reload_schema(&mut d.file, b).map_err(|x| e(&x))?;
    }
    Ok(())
}

/// Where the *Rubrique* picker's field goes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Slot {
    Resort,
    Subtotal,
    GrandTotal,
}

/// The *Rubrique* dialog (*Définir…*).
struct Picker {
    slot: Slot,
    field: Option<u32>,
    label: bool,
}

/// The assistant's state.
pub struct Assistant {
    pub to: u32,
    /// 0 to 7.
    pub screen: usize,
    pub subtotals: bool,
    pub grand_totals: bool,
    pub fields: Vec<u32>,
    pub categories: Vec<u32>,
    pub sort: Vec<Key>,
    /// Screens 5 and 6: [`ReportDef::subtotals`] and
    /// [`ReportDef::grand_totals`], used when screen 1 asks for them.
    pub subtotal_list: Vec<(u32, u32, u8, bool)>,
    pub grand_list: Vec<(u32, u8, bool)>,
    /// Screen 7: top left … bottom right ([`HEADER_ITEMS`]).
    pub items: [u8; 6],
    pub script: bool,
    pub script_name: String,
    pub run: bool,
    /// The selected rows: left list (a field), right list (an index).
    left: Option<u32>,
    right: Option<usize>,
    dir: u8,
    value_list: Option<u32>,
    resort: Option<u32>,
    summary: Option<u32>,
    summary_label: bool,
    category: Option<u32>,
    place: u8,
    grand: Option<u32>,
    grand_label: bool,
    grand_place: u8,
    picker: Option<Picker>,
    /// Whether the account has Manage Database, and that it was asked for.
    pub can_manage: bool,
    pub manage: bool,
}

impl Assistant {
    /// Screen 1, every option at its default (§2.2).
    pub fn new(name: &str, to: u32) -> Self {
        Assistant {
            to,
            screen: 0,
            subtotals: true,
            grand_totals: true,
            fields: Vec::new(),
            categories: Vec::new(),
            sort: Vec::new(),
            subtotal_list: Vec::new(),
            grand_list: Vec::new(),
            items: [0; 6],
            script: false,
            script_name: name.to_string(),
            run: false,
            left: None,
            right: None,
            dir: fmstore::relations::ASCENDING,
            value_list: None,
            resort: None,
            summary: None,
            summary_label: true,
            category: None,
            place: 0,
            grand: None,
            grand_label: true,
            grand_place: 1,
            picker: None,
            can_manage: true,
            manage: false,
        }
    }

    /// What finishing creates.
    pub fn def(&self) -> ReportDef {
        ReportDef {
            to: self.to,
            fields: self.fields.clone(),
            categories: self.categories.clone(),
            sort: self.sort.clone(),
            subtotals: if self.subtotals {
                self.subtotal_list.clone()
            } else {
                Vec::new()
            },
            grand_totals: if self.grand_totals {
                self.grand_list.clone()
            } else {
                Vec::new()
            },
            header: [self.items[0], self.items[1], self.items[2]],
            script: (self.script && !self.script_name.trim().is_empty())
                .then(|| self.script_name.trim().to_string()),
        }
    }

    /// The assistant in the dialog's window (key `new_layout`, titled
    /// `title`), then *Rubrique* over it. `Some(true)` finishes,
    /// `Some(false)` cancels.
    pub fn show(&mut self, ctx: &egui::Context, doc: &Doc, title: &str) -> Option<bool> {
        let mut out = None;
        let shut = wpf::dialog(ctx, "new_layout", title, [651.0, 463.0], |ui| {
            out = out.or(self.screen_ui(ui, doc));
        });
        self.picker_ui(ctx, doc);
        if shut { Some(false) } else { out }
    }

    fn fields_of(&self, doc: &Doc) -> Vec<(u32, String)> {
        doc.db
            .table_of(self.to)
            .map(|t| t.fields.iter().map(|f| (f.id, f.name.clone())).collect())
            .unwrap_or_default()
    }

    fn screen_ui(&mut self, ui: &mut Ui, doc: &Doc) -> Option<bool> {
        let o = wpf::origin(ui);
        let all = self.fields_of(doc);
        let name = |f: u32| {
            all.iter()
                .find(|x| x.0 == f)
                .map_or("?".to_string(), |x| x.1.clone())
        };
        let titles = [
            "Include subtotals and grand totals",
            "Specify Fields",
            "Organize Records by Category",
            "Sort Records",
            "Subtotals",
            "Grand Totals",
            "Header and Footer Information",
            "Create a Script for this Report",
        ];
        let title = t(titles[self.screen]);
        ui.painter()
            .rect_filled(at(o, [1.0, 31.0, 651.0, 40.0]), 0.0, Color32::WHITE);
        wpf::styled(
            ui,
            at(o, [16.0, 42.0, 600.0, 18.0]),
            title,
            INK,
            [true, false],
        );
        let lists = |ui: &mut Ui, a: &str, b: &str| {
            wpf::text(ui, o, 16.0, 84.0, a, INK);
            wpf::text(ui, o, 380.0, 84.0, b, INK);
        };
        let (lr, rr) = (
            at(o, [16.0, 102.0, 250.0, 300.0]),
            at(o, [380.0, 102.0, 255.0, 300.0]),
        );
        let mid = |i: f32| at(o, [276.0, 130.0 + 32.0 * i, 96.0, 23.0]);
        match self.screen {
            0 => {
                wpf::check(
                    ui,
                    o,
                    24.0,
                    100.0,
                    t("Include subtotals"),
                    &mut self.subtotals,
                    true,
                );
                wpf::check(
                    ui,
                    o,
                    24.0,
                    126.0,
                    t("Include grand totals"),
                    &mut self.grand_totals,
                    true,
                );
            }
            1 => {
                let label = format!("{} (“{}”)", t("Current Table"), occurrence(doc, self.to));
                let r = at(o, [16.0, 78.0, 250.0, 22.0]);
                wpf::combo(
                    ui,
                    r,
                    "rp_table",
                    &label,
                    true,
                    &[(0u8, label.as_str(), true)],
                );
                let left: Vec<(u32, String)> = all
                    .iter()
                    .filter(|f| !self.fields.contains(&f.0))
                    .cloned()
                    .collect();
                let right: Vec<(u32, String)> =
                    self.fields.iter().map(|f| (*f, name(*f))).collect();
                wpf::text(ui, o, 16.0, 106.0, t("Available fields"), INK);
                wpf::text(ui, o, 380.0, 106.0, t("Layout/report fields"), INK);
                let lr = at(o, [16.0, 124.0, 250.0, 278.0]);
                let rr = at(o, [380.0, 124.0, 255.0, 278.0]);
                let add = list(ui, lr, "rp_avail", &left, &mut self.left);
                let mut ri = self.right.and_then(|i| right.get(i)).map(|x| x.0);
                list(ui, rr, "rp_shown", &right, &mut ri);
                self.right = ri.and_then(|f| self.fields.iter().position(|x| *x == f));
                if (wpf::button(ui, mid(0.0), t("Move"), self.left.is_some(), false).clicked()
                    || add)
                    && let Some(f) = self.left.take()
                {
                    self.fields.push(f);
                }
                if wpf::button(ui, mid(1.0), t("Move All"), !left.is_empty(), false).clicked() {
                    self.fields.extend(left.iter().map(|f| f.0));
                }
                if wpf::button(ui, mid(2.0), t("Clear All"), !self.fields.is_empty(), false)
                    .clicked()
                {
                    self.fields.clear();
                    self.categories.clear();
                    self.sort.clear();
                    self.right = None;
                }
                let n = self.fields.len();
                let up = self.right.is_some_and(|i| i > 0);
                if wpf::button(ui, mid(4.0), t("Move Up"), up, false).clicked()
                    && let Some(i) = self.right
                {
                    self.fields.swap(i, i - 1);
                    self.right = Some(i - 1);
                }
                let down = self.right.is_some_and(|i| i + 1 < n);
                if wpf::button(ui, mid(5.0), t("Move Down"), down, false).clicked()
                    && let Some(i) = self.right
                {
                    self.fields.swap(i, i + 1);
                    self.right = Some(i + 1);
                }
                // Categories and sort keys stay among the report's fields.
                let fields = self.fields.clone();
                self.categories.retain(|c| fields.contains(c));
                self.sort.retain(|k| fields.contains(&k.field));
            }
            2 => {
                lists(ui, t("Report fields"), t("Report categories"));
                let left: Vec<(u32, String)> = self
                    .fields
                    .iter()
                    .filter(|f| !self.categories.contains(f))
                    .map(|f| (*f, name(*f)))
                    .collect();
                let right: Vec<(u32, String)> =
                    self.categories.iter().map(|f| (*f, name(*f))).collect();
                let add = list(ui, lr, "rp_cat_from", &left, &mut self.left);
                list(ui, rr, "rp_cats", &right, &mut None);
                if (wpf::button(ui, mid(0.0), t("Move"), self.left.is_some(), false).clicked()
                    || add)
                    && let Some(f) = self.left.take()
                {
                    self.categories.push(f);
                }
                if wpf::button(ui, mid(1.0), t("Clear All"), !right.is_empty(), false).clicked() {
                    self.categories.clear();
                }
                let s = t("The order of your choices determines the category hierarchy");
                wpf::text(ui, o, 16.0, 408.0, s, INK);
                let s = t("Selected category fields are included in the report body");
                wpf::text(ui, o, 16.0, 426.0, s, INK);
            }
            3 => self.sort_screen(ui, doc, &all),
            4 => {
                let pick = |ui: &mut Ui, y: f32, f: Option<u32>| {
                    wpf::text(ui, o, 16.0, y + 4.0, t("Summary field"), INK);
                    let shown = f.map_or(String::new(), name);
                    wpf::text(ui, o, 160.0, y + 4.0, &shown, INK);
                    wpf::button(
                        ui,
                        at(o, [300.0, y, 96.0, 23.0]),
                        t("Specify…"),
                        true,
                        false,
                    )
                    .clicked()
                };
                if pick(ui, 84.0, self.summary) {
                    self.open_picker(Slot::Subtotal, self.summary);
                }
                wpf::text(ui, o, 16.0, 120.0, t("Category to summarize by"), INK);
                let cats: Vec<(u32, String)> =
                    self.categories.iter().map(|c| (*c, name(*c))).collect();
                let items: Vec<(u32, &str, bool)> = cats
                    .iter()
                    .map(|(c, n)| (*c, n.as_str(), self.category == Some(*c)))
                    .collect();
                let cur = self.category.map_or(String::new(), name);
                let r = at(o, [200.0, 116.0, 196.0, 22.0]);
                if let Some(c) = wpf::combo(ui, r, "rp_sub_cat", &cur, !cats.is_empty(), &items) {
                    self.category = Some(c);
                }
                wpf::text(ui, o, 16.0, 152.0, t("Subtotal placement"), INK);
                let places = [
                    "Above record group",
                    "Below record group",
                    "Above and below",
                ];
                let items: Vec<(u8, &str, bool)> = (0u8..3)
                    .map(|i| (i, t(places[i as usize]), self.place == i))
                    .collect();
                let r = at(o, [200.0, 148.0, 196.0, 22.0]);
                if let Some(p) = wpf::combo(
                    ui,
                    r,
                    "rp_sub_place",
                    t(places[self.place as usize]),
                    true,
                    &items,
                ) {
                    self.place = p;
                }
                let ok = self.summary.is_some() && self.category.is_some();
                if wpf::button(
                    ui,
                    at(o, [16.0, 184.0, 140.0, 23.0]),
                    t("Add Subtotal"),
                    ok,
                    false,
                )
                .clicked()
                    && let (Some(s), Some(c)) = (self.summary, self.category)
                {
                    self.subtotal_list
                        .push((s, c, self.place, self.summary_label));
                }
                let rows: Vec<(u32, String)> = self
                    .subtotal_list
                    .iter()
                    .enumerate()
                    .map(|(i, (s, c, p, _))| {
                        (
                            i as u32,
                            format!(
                                "{}  —  {}  —  {}",
                                name(*s),
                                name(*c),
                                t(places[*p as usize])
                            ),
                        )
                    })
                    .collect();
                let mut sel = self.right.map(|i| i as u32);
                wpf::text(
                    ui,
                    o,
                    16.0,
                    216.0,
                    &format!(
                        "{} / {} / {}",
                        t("Summary field"),
                        t("Summary by"),
                        t("Subtotal placement")
                    ),
                    INK,
                );
                list(
                    ui,
                    at(o, [16.0, 234.0, 619.0, 168.0]),
                    "rp_subs",
                    &rows,
                    &mut sel,
                );
                self.right = sel.map(|i| i as usize);
                let some = self.right.is_some_and(|i| i < self.subtotal_list.len());
                if wpf::button(
                    ui,
                    at(o, [166.0, 184.0, 140.0, 23.0]),
                    t("Remove Subtotal"),
                    some,
                    false,
                )
                .clicked()
                    && let Some(i) = self.right.take()
                {
                    self.subtotal_list.remove(i);
                }
            }
            5 => {
                wpf::text(ui, o, 16.0, 88.0, t("Summary field"), INK);
                let shown = self.grand.map_or(String::new(), name);
                wpf::text(ui, o, 160.0, 88.0, &shown, INK);
                if wpf::button(
                    ui,
                    at(o, [300.0, 84.0, 96.0, 23.0]),
                    t("Specify…"),
                    true,
                    false,
                )
                .clicked()
                {
                    self.open_picker(Slot::GrandTotal, self.grand);
                }
                wpf::text(ui, o, 16.0, 120.0, t("Grand total placement"), INK);
                let places = [
                    "Start of report",
                    "End of report",
                    "Start and end of report",
                ];
                let items: Vec<(u8, &str, bool)> = (0u8..3)
                    .map(|i| (i, t(places[i as usize]), self.grand_place == i))
                    .collect();
                let r = at(o, [200.0, 116.0, 196.0, 22.0]);
                let cur = t(places[self.grand_place as usize]);
                if let Some(p) = wpf::combo(ui, r, "rp_grand_place", cur, true, &items) {
                    self.grand_place = p;
                }
                let r = at(o, [16.0, 152.0, 140.0, 23.0]);
                if wpf::button(ui, r, t("Add Grand Total"), self.grand.is_some(), false).clicked()
                    && let Some(s) = self.grand
                {
                    self.grand_list
                        .push((s, self.grand_place, self.grand_label));
                }
                let rows: Vec<(u32, String)> = self
                    .grand_list
                    .iter()
                    .enumerate()
                    .map(|(i, (s, p, _))| {
                        (
                            i as u32,
                            format!("{}  —  {}", name(*s), t(places[*p as usize])),
                        )
                    })
                    .collect();
                let mut sel = self.right.map(|i| i as u32);
                list(
                    ui,
                    at(o, [16.0, 190.0, 619.0, 212.0]),
                    "rp_grands",
                    &rows,
                    &mut sel,
                );
                self.right = sel.map(|i| i as usize);
                let some = self.right.is_some_and(|i| i < self.grand_list.len());
                let r = at(o, [166.0, 152.0, 140.0, 23.0]);
                if wpf::button(ui, r, t("Remove Grand Total"), some, false).clicked()
                    && let Some(i) = self.right.take()
                {
                    self.grand_list.remove(i);
                }
            }
            6 => {
                let spots = [
                    "Top left",
                    "Top center",
                    "Top right",
                    "Bottom left",
                    "Bottom center",
                    "Bottom right",
                ];
                wpf::text(ui, o, 16.0, 84.0, t("Header"), INK);
                wpf::text(ui, o, 16.0, 220.0, t("Footer"), INK);
                for (i, s) in spots.iter().enumerate() {
                    let (x, y) = (
                        16.0 + 205.0 * (i % 3) as f32,
                        if i < 3 { 108.0 } else { 244.0 },
                    );
                    wpf::text(ui, o, x, y, t(s), INK);
                    let items: Vec<(u8, &str, bool)> = (0u8..7)
                        .map(|k| (k, t(HEADER_ITEMS[k as usize]), self.items[i] == k))
                        .collect();
                    let cur = t(HEADER_ITEMS[self.items[i] as usize]);
                    let r = at(o, [x, y + 20.0, 190.0, 22.0]);
                    if let Some(k) = wpf::combo(ui, r, s, cur, true, &items) {
                        self.items[i] = k;
                    }
                }
            }
            _ => {
                if wpf::radio(
                    ui,
                    o,
                    24.0,
                    96.0,
                    t("Do not create a script"),
                    !self.script,
                    true,
                ) {
                    self.script = false;
                }
                if wpf::radio(ui, o, 24.0, 122.0, t("Create a script"), self.script, true) {
                    self.script = true;
                }
                wpf::text(
                    ui,
                    o,
                    44.0,
                    152.0,
                    t("Script name:"),
                    if self.script { INK } else { INK_OFF },
                );
                let r = at(o, [160.0, 148.0, 250.0, 23.0]);
                wpf::text_box(ui, r, &mut self.script_name, t("Script name"), self.script);
                let mut run = self.run;
                wpf::check(
                    ui,
                    o,
                    44.0,
                    184.0,
                    t("Run script automatically"),
                    &mut run,
                    self.script,
                );
                self.run = run && self.script;
            }
        }
        // The buttons: Next on the last screen finishes, as Finish does.
        let mut out = None;
        let busy = self.picker.is_none();
        wpf::button(
            ui,
            at(o, [11.0, 455.0, 80.0, 23.0]),
            t("Help"),
            false,
            false,
        );
        if wpf::button(
            ui,
            at(o, [222.0, 455.0, 100.0, 23.0]),
            t("< Back"),
            self.screen > 0 && busy,
            false,
        )
        .clicked()
        {
            self.go(self.screen - 1);
        }
        if wpf::button(
            ui,
            at(o, [330.0, 455.0, 100.0, 23.0]),
            t("Next >"),
            busy,
            true,
        )
        .clicked()
        {
            if self.screen == 7 {
                out = Some(true);
            } else {
                self.go(self.screen + 1);
            }
        }
        if wpf::button(
            ui,
            at(o, [438.0, 455.0, 96.0, 23.0]),
            t("Finish"),
            busy,
            false,
        )
        .clicked()
        {
            out = Some(true);
        }
        if wpf::button(
            ui,
            at(o, [545.0, 455.0, 97.0, 23.0]),
            t("Cancel"),
            true,
            false,
        )
        .clicked()
        {
            out = Some(false);
        }
        out
    }

    /// Shows `screen`, or the next one that way when it is *Sous-totaux*
    /// or *Totaux généraux* and screen 1 does not ask for it.
    fn go(&mut self, mut screen: usize) {
        let back = screen < self.screen;
        while (screen == 4 && !self.subtotals) || (screen == 5 && !self.grand_totals) {
            screen = if back { screen - 1 } else { screen + 1 };
        }
        self.screen = screen;
        self.left = None;
        self.right = None;
    }

    fn open_picker(&mut self, slot: Slot, field: Option<u32>) {
        self.picker = Some(Picker {
            slot,
            field,
            label: true,
        });
    }

    /// Screen 4: the categories first, locked and ascending, then the
    /// keys added, each with its order.
    fn sort_screen(&mut self, ui: &mut Ui, doc: &Doc, all: &[(u32, String)]) {
        use fmstore::relations::{ASCENDING, DESCENDING, VALUE_LIST};
        let o = wpf::origin(ui);
        let name = |f: u32| {
            all.iter()
                .find(|x| x.0 == f)
                .map_or("?".to_string(), |x| x.1.clone())
        };
        wpf::text(ui, o, 16.0, 84.0, t("Report fields"), INK);
        wpf::text(ui, o, 380.0, 84.0, t("Sort order"), INK);
        let keyed: Vec<u32> = self
            .categories
            .iter()
            .copied()
            .chain(self.sort.iter().map(|k| k.field))
            .collect();
        let left: Vec<(u32, String)> = self
            .fields
            .iter()
            .filter(|f| !keyed.contains(f))
            .map(|f| (*f, name(*f)))
            .collect();
        let dir_name = |d: u8| match d {
            DESCENDING => "▼",
            VALUE_LIST => "≡",
            _ => "▲",
        };
        let mut right: Vec<(u32, String)> = self
            .categories
            .iter()
            .map(|c| {
                (
                    *c,
                    format!("{} {}  ({})", dir_name(ASCENDING), name(*c), t("Locked")),
                )
            })
            .collect();
        right.extend(
            self.sort
                .iter()
                .map(|k| (k.field, format!("{} {}", dir_name(k.dir), name(k.field)))),
        );
        let add = list(
            ui,
            at(o, [16.0, 102.0, 250.0, 220.0]),
            "rp_sort_from",
            &left,
            &mut self.left,
        );
        let mut sel = self
            .right
            .map(|i| i as u32)
            .and_then(|i| keyed.get(i as usize).copied());
        list(
            ui,
            at(o, [380.0, 102.0, 255.0, 220.0]),
            "rp_sort",
            &right,
            &mut sel,
        );
        self.right = sel.and_then(|f| keyed.iter().position(|x| *x == f));
        let mid = |i: f32| at(o, [276.0, 130.0 + 32.0 * i, 96.0, 23.0]);
        if (wpf::button(ui, mid(0.0), t("Move"), self.left.is_some(), false).clicked() || add)
            && let Some(f) = self.left.take()
        {
            self.sort.push(Key {
                field: f,
                dir: self.dir,
                value_list: self.value_list.filter(|_| self.dir == VALUE_LIST),
                summary: self.resort,
            });
        }
        if wpf::button(ui, mid(1.0), t("Clear All"), !self.sort.is_empty(), false).clicked() {
            self.sort.clear();
            self.right = None;
        }
        // The selected extra key, if any: the options apply to it.
        let k = self
            .right
            .and_then(|i| i.checked_sub(self.categories.len()))
            .filter(|i| *i < self.sort.len());
        if let Some(k) = k {
            let s = self.sort[k];
            (self.dir, self.value_list, self.resort) = (s.dir, s.value_list, s.summary);
        }
        let locked = self.right.is_some() && k.is_none();
        let on = !locked;
        if wpf::radio(
            ui,
            o,
            24.0,
            336.0,
            t("Ascending order"),
            self.dir == ASCENDING,
            on,
        ) {
            self.dir = ASCENDING;
        }
        if wpf::radio(
            ui,
            o,
            24.0,
            358.0,
            t("Descending order"),
            self.dir == DESCENDING,
            on,
        ) {
            self.dir = DESCENDING;
        }
        let lists = &doc.db.value_lists;
        if wpf::radio(
            ui,
            o,
            24.0,
            380.0,
            t("Custom order based on value list"),
            self.dir == VALUE_LIST,
            on && !lists.is_empty(),
        ) {
            self.dir = VALUE_LIST;
            self.value_list = self.value_list.or(lists.first().map(|v| v.id));
        }
        let items: Vec<(u32, &str, bool)> = lists
            .iter()
            .map(|v| (v.id, v.name.as_str(), self.value_list == Some(v.id)))
            .collect();
        let cur = lists
            .iter()
            .find(|v| Some(v.id) == self.value_list)
            .map_or("", |v| v.name.as_str());
        let r = at(o, [270.0, 376.0, 180.0, 22.0]);
        if let Some(v) = wpf::combo(ui, r, "rp_vl", cur, on && self.dir == VALUE_LIST, &items) {
            self.value_list = Some(v);
        }
        let mut resort = self.resort.is_some();
        let was = resort;
        wpf::check(
            ui,
            o,
            24.0,
            412.0,
            t("Reorder based on summary field"),
            &mut resort,
            on,
        );
        let r = at(o, [300.0, 408.0, 96.0, 23.0]);
        if wpf::button(ui, r, t("Specify…"), on, false).clicked() || (resort && !was) {
            self.open_picker(Slot::Resort, self.resort);
        }
        if !resort {
            self.resort = None;
        }
        if let Some(k) = k {
            let s = &mut self.sort[k];
            s.dir = self.dir;
            s.value_list = self.value_list.filter(|_| self.dir == VALUE_LIST);
            s.summary = self.resort;
        }
    }

    /// *Rubrique*'s OK: field `f` (with its label) for `slot`.
    fn picked(&mut self, slot: Slot, f: Option<u32>, label: bool) {
        match slot {
            Slot::Resort => {
                self.resort = f;
                // The key selected on the right shows its own.
                let k = (self.right).and_then(|i| i.checked_sub(self.categories.len()));
                if let Some(s) = k.and_then(|k| self.sort.get_mut(k)) {
                    s.summary = f;
                }
            }
            Slot::Subtotal => (self.summary, self.summary_label) = (f, label),
            Slot::GrandTotal => (self.grand, self.grand_label) = (f, label),
        }
    }

    /// *Rubrique*: the table menu, its fields, *Adjoindre le titre*,
    /// *Ajouter* (greyed: 🔸), *Gérer la base de données*, *OK* /
    /// *Annuler*.
    fn picker_ui(&mut self, ctx: &egui::Context, doc: &Doc) {
        let Some(mut p) = self.picker.take() else {
            return;
        };
        let all = self.fields_of(doc);
        let mut answer = None;
        let shut = wpf::dialog(
            ctx,
            "report_field",
            t("Specify Field"),
            [360.0, 400.0],
            |ui| {
                // Client coordinates (the title bar is above them).
                let o = ui.max_rect().min;
                let label = format!("{} (“{}”)", t("Current Table"), occurrence(doc, self.to));
                let r = at(o, [12.0, 12.0, 336.0, 22.0]);
                wpf::combo(
                    ui,
                    r,
                    "rp_pick_table",
                    &label,
                    true,
                    &[(0u8, label.as_str(), true)],
                );
                let ok = list(
                    ui,
                    at(o, [12.0, 44.0, 336.0, 250.0]),
                    "rp_pick",
                    &all,
                    &mut p.field,
                );
                wpf::check(ui, o, 12.0, 304.0, t("Create label"), &mut p.label, true);
                // ponytail: Ajouter (🔸) is not built: greyed.
                wpf::button(
                    ui,
                    at(o, [12.0, 330.0, 96.0, 23.0]),
                    t("Add…"),
                    false,
                    false,
                );
                let r = at(o, [116.0, 330.0, 160.0, 23.0]);
                let on = self.can_manage;
                self.manage |= wpf::button(ui, r, t("Manage Database…"), on, false).clicked();
                if wpf::button(
                    ui,
                    at(o, [170.0, 368.0, 86.0, 23.0]),
                    "OK",
                    p.field.is_some(),
                    true,
                )
                .clicked()
                    || ok
                {
                    answer = Some(true);
                }
                if wpf::button(
                    ui,
                    at(o, [262.0, 368.0, 86.0, 23.0]),
                    t("Cancel"),
                    true,
                    false,
                )
                .clicked()
                {
                    answer = Some(false);
                }
            },
        );
        match answer {
            Some(true) => {
                self.picked(p.slot, p.field, p.label);
            }
            Some(false) => {}
            None if !shut => self.picker = Some(p),
            None => {}
        }
    }
}

fn occurrence(doc: &Doc, to: u32) -> String {
    doc.db
        .occurrences
        .iter()
        .find(|o| o.id == to)
        .map_or("?".to_string(), |o| o.name.clone())
}

/// A list box over `r`: one row per item, the selected one highlighted
/// (`sel`, by value), scrolling when they do not all fit. Whether a row
/// was double-clicked.
fn list(ui: &mut Ui, r: Rect, salt: &str, items: &[(u32, String)], sel: &mut Option<u32>) -> bool {
    wpf::list_box(ui, r, crate::chrome::rgb(0xABADB3));
    let mut double = false;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(1.0)));
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink(false)
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            for (i, (v, s)) in items.iter().enumerate() {
                let size = egui::vec2(r.width() - 2.0, 18.0);
                let (row, _) = ui.allocate_exact_size(size, Sense::hover());
                let resp = ui.interact(row, ui.scope_id().with((salt, i)), Sense::click());
                let on = *sel == Some(*v);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, s));
                if resp.clicked() {
                    *sel = Some(*v);
                }
                double |= resp.double_clicked();
                if on {
                    ui.painter()
                        .rect_filled(row, 0.0, crate::chrome::rgb(0xCCE8FF));
                }
                let pos = row.left_center() + egui::vec2(4.0, 0.0);
                ui.painter().text(
                    pos,
                    egui::Align2::LEFT_CENTER,
                    s,
                    egui::FontId::proportional(wpf::PX),
                    INK,
                );
            }
        });
    double
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A summary field picked for a sort key already on the right is that
    /// key's.
    #[test]
    fn a_picked_resort_goes_to_the_selected_key() {
        let key = |field| Key {
            field,
            dir: fmstore::relations::ASCENDING,
            value_list: None,
            summary: None,
        };
        let mut a = Assistant::new("R", 1);
        a.categories = vec![9];
        a.sort = vec![key(3), key(4)];
        a.right = Some(2);
        a.picked(Slot::Resort, Some(7), false);
        assert_eq!(
            a.sort.iter().map(|k| k.summary).collect::<Vec<_>>(),
            [None, Some(7)]
        );
        assert_eq!(a.resort, Some(7));
    }
}
